//! When a transfer starts: now, in its turn, or when its device is back (copyhare-docs: core/services/transfers/transfers.md).

use super::side_by_side::{Active, Needs, lanes_beside, may_start};
use super::transfer_service::{RunHandle, TransferService, lock};
use crate::constants::transfers::{
    PHOTO_MODE_LINGER, PHOTO_MODE_MIN_FILES, RECONNECT_RESUME_DELAY,
};
use crate::dtos::devices::{LocationDto, LocationKind};
use crate::dtos::settings::DeviceReturn;
use crate::enums::devices::connection::DeviceKind;
use crate::enums::transfers::{TransferDirection, TransferStatus};
use crate::errors::{AppError, AppResult, codes};
use crate::integrations::windows::power::hold_awake;
use crate::models::transfers::{TransferJob, TransferPlan};
use crate::transports::disk::drive_root;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use uuid::Uuid;

/// The drive, or the device's internal storage or card, a place is on.
pub(super) fn volume_of(place: &LocationDto) -> (Option<Uuid>, String) {
    if place.kind != LocationKind::Device {
        return (None, drive_root(&place.path).unwrap_or_default());
    }
    let mut parts = place.path.trim_start_matches('/').split('/');
    let card = (parts.next() == Some("storage"))
        .then(|| parts.next())
        .flatten()
        .filter(|name| !matches!(*name, "emulated" | "self"));
    (place.device_id, card.unwrap_or_default().to_lowercase())
}

impl TransferService {
    /// What a running job keeps for itself: its device, and the drive it writes to.
    pub(super) fn keys_of(&self, job: &TransferJob) -> Vec<String> {
        let target = job
            .destination
            .device_id
            .and_then(|id| self.devices.serial_of(id));
        let mut keys = vec![job.device_key.clone()];
        keys.extend(target.filter(|serial| !serial.eq_ignore_ascii_case(&job.device_key)));
        keys
    }

    /// What the other running jobs will still write to the storage `destination` is on.
    pub(super) fn reserved_bytes(&self, destination: &LocationDto, but: Option<Uuid>) -> u64 {
        let volume = volume_of(destination);
        lock(&self.running)
            .iter()
            .filter(|a| Some(a.handle.job_id) != but && volume_of(&a.job.destination) == volume)
            .map(|a| a.handle.bytes_left.load(Ordering::Relaxed))
            .sum()
    }

    pub(super) fn is_ready(&self, job: &TransferJob) -> bool {
        let ends = job.end_ids();
        !ends.is_empty()
            && ends
                .into_iter()
                .all(|id| self.devices.require_connected(id).is_ok())
    }

    /// Runs the job now when everything it needs is free, else leaves it Queued.
    pub(super) fn launch(
        &self,
        job: TransferJob,
        plan: Option<TransferPlan>,
    ) -> AppResult<TransferJob> {
        let needs = Needs::new(self.keys_of(&job), &job);
        let handle = {
            let mut running = lock(&self.running);
            // Read again under the lock: the user may have paused or cancelled it since it was listed, and
            // both the device watch and `ask_until_it_answers` resume a job.
            if matches!(
                job.status,
                TransferStatus::Queued | TransferStatus::WaitingForDevice
            ) {
                let stored = self.require_job(job.base.id)?;
                let runs = running.iter().any(|a| a.handle.job_id == job.base.id);
                if stored.status != job.status || runs {
                    return Ok(stored);
                }
            }
            let most = self.settings().copies_at_once;
            if self.closing.load(Ordering::Relaxed) || !may_start(&job, &needs, &running, most) {
                None
            } else {
                let left = plan
                    .as_ref()
                    .map_or(job.counters.bytes_left(), TransferPlan::total_bytes);
                let handle = Arc::new(RunHandle {
                    job_id: job.base.id,
                    max_lanes: AtomicU32::new(lanes_beside(&needs, &running).unwrap_or(0)),
                    bytes_left: AtomicU64::new(left),
                    ..RunHandle::default()
                });
                running.push(Active {
                    handle: Arc::clone(&handle),
                    job: job.clone(),
                    needs: needs.clone(),
                });
                Some(handle)
            }
        };
        let job_id = job.base.id;
        let job = match handle {
            None => {
                let job = self.change_status(&job, TransferStatus::Queued, None)?;
                self.emit_queue();
                return Ok(job);
            }
            Some(handle) => match self.change_status(&job, TransferStatus::Preparing, None) {
                Ok(job) => {
                    let service = self.me();
                    let id = job.base.id;
                    let started = std::thread::Builder::new()
                        .name(format!("transfer-{}", job.base.code))
                        .spawn(move || {
                            service.update_awake();
                            service.run_job(id, plan, &handle);
                            handle.finished.store(true, Ordering::Relaxed);
                            service.release(&needs.keys, &handle);
                        })
                        .map_err(|e| AppError::internal(format!("transfer thread: {e}")));
                    if let Err(error) = started {
                        lock(&self.running).retain(|a| a.job.base.id != job_id);
                        self.change_status(&job, TransferStatus::Failed, Some(error.code))?;
                        return Err(error);
                    }
                    job
                }
                Err(error) => {
                    lock(&self.running).retain(|a| a.job.base.id != job_id);
                    return Err(error);
                }
            },
        };
        self.emit_queue();
        Ok(job)
    }

    /// Frees the devices and starts the queued jobs that waited for them.
    pub(super) fn release(&self, keys: &[String], handle: &Arc<RunHandle>) {
        {
            let mut running = lock(&self.running);
            running.retain(|a| !Arc::ptr_eq(&a.handle, handle));
            for key in keys {
                if !running.iter().any(|a| a.needs.keys.contains(key)) {
                    self.devices.set_busy(key, false);
                }
            }
        }
        for key in keys {
            self.leave_photo_mode_later(key);
        }
        lock(&self.live).remove(&handle.job_id);
        self.start_queued(false);
        self.update_awake();
        self.emit_queue();
    }

    /// Photo mode for a run that sends many small files to a device nothing else uses: switching breaks
    /// every connection to it for a moment.
    pub(super) fn enter_photo_mode(&self, plan: &TransferPlan, handle: &RunHandle) {
        let worth_it = plan.direction == TransferDirection::PcToDevice
            && plan.files.len() >= PHOTO_MODE_MIN_FILES
            && self.settings().photo_mode;
        let alone = || {
            !lock(&self.running)
                .iter()
                .any(|a| a.handle.job_id != handle.job_id && a.needs.keys.contains(&plan.serial))
        };
        let on = worth_it
            && self.is_real_android(plan.device_id)
            && alone()
            && self.devices.enter_photo_mode(&plan.serial, handle.job_id);
        handle.photo_mode.store(on, Ordering::Relaxed);
    }

    fn is_real_android(&self, id: Uuid) -> bool {
        let device = self.devices.require_connected(id);
        device.is_ok_and(|d| d.kind == DeviceKind::AndroidDevice)
    }

    fn uses_device(&self, serial: &str) -> bool {
        let running = lock(&self.running);
        running
            .iter()
            .any(|a| a.needs.keys.iter().any(|k| k == serial))
    }

    /// Has the device of a run renew its USB connection when that hangs, also outside photo mode. In the
    /// background: reading the mode takes a moment, and small copies should not wait for it.
    pub(super) fn watch_connection(&self, plan: &TransferPlan, handle: &RunHandle) {
        // Entering photo mode has started it.
        if handle.photo_mode.load(Ordering::Relaxed) || !self.is_real_android(plan.device_id) {
            return;
        }
        let (service, serial) = (self.me(), plan.serial.clone());
        std::thread::spawn(move || {
            let used = || !service.closing.load(Ordering::Relaxed) && service.uses_device(&serial);
            service.devices.watch_connection(&serial, used);
            // The copy ended while the script was starting: `release` did not see it yet.
            if !used() {
                service.leave_photo_mode_later(&serial);
            }
        });
    }

    /// Puts the device's own USB mode back once no job has used it for a while. Also called when a device
    /// becomes ready, for a mode left over from a crash or a pulled cable.
    pub(super) fn leave_photo_mode_later(&self, serial: &str) {
        if !self.devices.has_photo_mode_to_leave(serial) {
            return;
        }
        let (service, serial) = (self.me(), serial.to_string());
        std::thread::spawn(move || {
            let free = || !service.closing.load(Ordering::Relaxed) && !service.uses_device(&serial);
            loop {
                std::thread::sleep(PHOTO_MODE_LINGER);
                if service.devices.leave_photo_mode(&serial, true, free) {
                    return;
                }
            }
        });
    }

    /// More copies may run at once now.
    pub fn start_waiting_copies(&self) {
        self.start_queued(true);
        self.emit_queue();
    }

    /// The PC stays awake while a job runs, unless the user switched that off.
    pub fn update_awake(&self) {
        let mut awake = lock(&self.awake);
        let wanted = !lock(&self.running).is_empty() && self.settings().keep_awake;
        if wanted != awake.is_some() {
            *awake = wanted.then(hold_awake);
        }
    }

    /// Starts every queued job whose devices are free; with `only_ready`, only those whose devices are there.
    pub(super) fn start_queued(&self, only_ready: bool) {
        let mut queued = self
            .jobs()
            .find_by_statuses(&[TransferStatus::Queued], None)
            .unwrap_or_default();
        queued.sort_by_key(|job| !job.speed.first);
        let most = self.settings().copies_at_once;
        for job in queued {
            let needs = Needs::new(self.keys_of(&job), &job);
            let free = may_start(&job, &needs, &lock(&self.running), most);
            if free
                && (!only_ready || self.is_ready(&job))
                && let Err(error) = self.launch(job, None)
            {
                tracing::warn!(%error, "next queued transfer did not start");
            }
        }
    }

    /// A device is ready again: after a short settle, its waiting jobs continue (as many as may run at
    /// once, the rest queue) or ask first, as the user chose; then jobs that were still queued when the
    /// app ended.
    pub fn resume_waiting(&self, device_key: &str) {
        let waiting = match self
            .jobs()
            .find_by_statuses(&[TransferStatus::WaitingForDevice], None)
        {
            Ok(jobs) => jobs,
            Err(_) => return,
        };
        let uses = |job: &TransferJob| {
            job.device_key.eq_ignore_ascii_case(device_key)
                || job
                    .end_ids()
                    .into_iter()
                    .filter_map(|id| self.devices.serial_of(id))
                    .any(|serial| serial.eq_ignore_ascii_case(device_key))
        };
        let waiting: Vec<TransferJob> = waiting.into_iter().filter(uses).collect();
        let queued = self
            .jobs()
            .find_by_statuses(&[TransferStatus::Queued], None)
            .is_ok_and(|jobs| jobs.iter().any(uses));
        if waiting.is_empty() && !queued {
            return;
        }
        let service = self.me();
        std::thread::spawn(move || {
            std::thread::sleep(RECONNECT_RESUME_DELAY);
            let ask = service.settings().when_device_returns == DeviceReturn::Ask;
            for job in waiting {
                if !service.is_ready(&job) {
                    continue;
                }
                let resumed = if ask {
                    service.ask_to_resume(&job)
                } else {
                    service.launch(job, None).map(drop)
                };
                if let Err(error) = resumed {
                    tracing::warn!(%error, "waiting transfer did not resume");
                }
            }
            service.start_queued(true);
        });
    }

    /// Paused until the user says yes. One that was cancelled or resumed meanwhile is not asked about.
    pub(super) fn ask_to_resume(&self, job: &TransferJob) -> AppResult<()> {
        let job = self.require_job(job.base.id)?;
        if job.status != TransferStatus::WaitingForDevice {
            return Ok(());
        }
        let code = Some(codes::DEVICE_RETURNED);
        let job = self.change_status(&job, TransferStatus::Paused, code)?;
        self.emit_queue();
        if let Some(ask) = self.ask.get() {
            ask(&self.job_dto(&job));
        }
        Ok(())
    }

    /// At app start: jobs left running (closed, crashed, restarted) become Paused with the reason, so they show Resume.
    pub fn recover_interrupted(&self) -> AppResult<()> {
        let left = self.jobs().find_by_statuses(
            &[
                TransferStatus::Preparing,
                TransferStatus::Running,
                TransferStatus::Verifying,
            ],
            None,
        )?;
        for job in left {
            self.jobs().update_status(
                job.base.id,
                TransferStatus::Paused,
                Some(codes::INTERRUPTED),
            )?;
            tracing::info!(job = %job.base.code, "interrupted transfer paused");
        }
        Ok(())
    }
}
