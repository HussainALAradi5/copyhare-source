//! The transfer queue and its commands (copyhare-docs: core/services/transfers/transfers.md).
//! Up to three jobs run at once per device, side by side when they do not touch the same files (`side_by_side`).
//! The run itself is in `transfer_run`.

use super::run_totals::Totals;
use super::side_by_side::Active;
use super::transfer_planning::{PlanRequest, build_plan};
use crate::constants::transfers::{PAUSE_ALL_CUT_WAIT, PAUSE_ALL_WAIT, PLAN_TTL};
use crate::dtos::devices::LocationKind;
use crate::dtos::settings::Settings;
use crate::dtos::transfers::{
    NewTransferDto, PlanAndStartDto, TransferDetailDto, TransferJobDto, TransferPlanDto,
    TransferProgressDto, TransferStatusEventDto,
};
use crate::engines::transfers::speed_gate::{SpeedChoice, SpeedGate};
use crate::engines::transfers::time_estimate::estimate_seconds;
use crate::enums::transfers::{ConflictPolicy, TransferStatus};
use crate::errors::{AppError, AppResult, codes};
use crate::events::common::{EventSink, emit};
use crate::integrations::windows::power::Awake;
use crate::models::common::BaseEntity;
use crate::models::transfers::{SpeedSample, TransferCounters, TransferJob, TransferPlan};
use crate::repositories::common::Database;
use crate::repositories::transfers::{LibraryPresetRepository, TransferJobRepository};
use crate::services::browse::BrowseService;
use crate::services::browse::normalize_device_path;
use crate::services::devices::DeviceService;
use crate::services::settings::settings_or_default;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::{Duration, Instant};
use uuid::Uuid;

pub const EVENT_TRANSFER_PROGRESS: &str = "transfers://progress";
pub const EVENT_TRANSFER_STATUS: &str = "transfers://status";
pub const EVENT_TRANSFER_QUEUE: &str = "transfers://queue";

/// How long `cancel` waits for a running job to stop before answering.
const CANCEL_WAIT: Duration = Duration::from_secs(5);

/// The run of one job: its switches, and whether it is still going.
#[derive(Default)]
pub(crate) struct RunHandle {
    pub job_id: Uuid,
    pub cancel: AtomicBool,
    /// Stop after the files on their way.
    pub pause: AtomicBool,
    /// Do not wait for them either.
    pub pause_now: AtomicBool,
    /// The pause comes from the app ending, not from the user.
    pub interrupted: AtomicBool,
    pub finished: AtomicBool,
    /// Most lanes it may open; 0 for as many as it asks for.
    pub max_lanes: AtomicU32,
    /// Its device is in photo mode.
    pub photo_mode: AtomicBool,
    /// Bytes it has still to write.
    pub bytes_left: AtomicU64,
    /// The speed graph so far.
    pub samples: Mutex<Vec<SpeedSample>>,
}

impl RunHandle {
    pub fn is_pausing(&self) -> bool {
        self.pause.load(Ordering::Relaxed)
    }

    /// Waits until the run has ended; false when it still goes on after `limit`.
    fn wait(&self, limit: Duration) -> bool {
        let until = Instant::now() + limit;
        while !self.finished.load(Ordering::Relaxed) {
            if Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        true
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Told about each job that now waits for the user's yes.
pub type AskToResume = Box<dyn Fn(&TransferJobDto) + Send + Sync>;

pub struct TransferService {
    pub(crate) db: Arc<Database>,
    pub(crate) devices: Arc<DeviceService>,
    pub(crate) browse: BrowseService,
    pub(super) plans: Mutex<HashMap<Uuid, TransferPlan>>,
    pub(super) running: Mutex<Vec<Active>>,
    /// Latest progress of each running job.
    pub(crate) live: Mutex<HashMap<Uuid, TransferProgressDto>>,
    /// What waiting and paused jobs had counted so far, for their report.
    pub(super) parked: Mutex<HashMap<Uuid, Totals>>,
    /// The app is ending: nothing starts any more.
    pub(super) closing: AtomicBool,
    /// Shares the speed of a device between its jobs.
    pub(super) gate: Arc<SpeedGate>,
    /// Held while a speed choice is saved, so no other save writes over it.
    pub(super) choosing: Mutex<()>,
    /// Keeps the PC from sleeping while any job runs.
    pub(super) awake: Mutex<Option<Awake>>,
    pub(super) sink: OnceLock<Arc<dyn EventSink>>,
    /// Shows the question for a job whose device came back.
    pub(super) ask: OnceLock<AskToResume>,
    pub(super) me: OnceLock<Weak<TransferService>>,
}

impl TransferService {
    pub fn new(db: Arc<Database>, devices: Arc<DeviceService>) -> Arc<Self> {
        let service = Arc::new(Self {
            db,
            browse: BrowseService::new(Arc::clone(&devices)),
            devices,
            plans: Mutex::new(HashMap::new()),
            running: Mutex::new(Vec::new()),
            live: Mutex::new(HashMap::new()),
            parked: Mutex::new(HashMap::new()),
            closing: AtomicBool::new(false),
            gate: Arc::default(),
            choosing: Mutex::new(()),
            awake: Mutex::new(None),
            sink: OnceLock::new(),
            ask: OnceLock::new(),
            me: OnceLock::new(),
        });
        service.me.set(Arc::downgrade(&service)).ok();
        let weak = Arc::downgrade(&service);
        service.devices.on_ready(Arc::new(move |serial: &str| {
            if let Some(service) = weak.upgrade() {
                service.resume_waiting(serial);
                service.leave_photo_mode_later(serial);
            }
        }));
        service
    }

    /// Where events go; set once by the shell.
    pub fn set_sink(&self, sink: Arc<dyn EventSink>) {
        self.sink.set(sink).ok();
    }

    /// Who asks when a device comes back; set once by the shell service.
    pub fn on_ask(&self, ask: AskToResume) {
        self.ask.set(ask).ok();
    }

    pub(super) fn me(&self) -> Arc<Self> {
        self.me
            .get()
            .and_then(Weak::upgrade)
            .expect("the transfer service lives in an Arc")
    }

    pub(crate) fn jobs(&self) -> TransferJobRepository<'_> {
        TransferJobRepository::new(&self.db)
    }

    pub(crate) fn emit<T: serde::Serialize>(&self, event: &str, kind: &str, data: T) {
        if let Some(sink) = self.sink.get() {
            emit(sink.as_ref(), event, kind, data);
        }
    }

    // ----- Planning and starting -----

    pub fn plan_transfer(&self, dto: NewTransferDto) -> AppResult<TransferPlanDto> {
        let mut request = PlanRequest::from_dto(dto, &self.settings())?;
        request.reserved_bytes = self.reserved_bytes(&request.destination, None);
        let plan = build_plan(&self.devices, &self.browse, &request, &AtomicU64::new(0))?;
        let mut summary = TransferPlanDto::from(&plan);
        summary.estimated_seconds = self.estimate(&plan);
        let mut plans = lock(&self.plans);
        plans.retain(|_, p| p.made_at.elapsed() < PLAN_TTL);
        plans.insert(plan.id, plan);
        Ok(summary)
    }

    /// A rename inside one drive takes no time worth telling. A database that cannot answer costs only the hint.
    fn estimate(&self, plan: &TransferPlan) -> Option<u64> {
        if plan.way.rename {
            return None;
        }
        let past = self
            .jobs()
            .find_past_copies(&plan.serial, plan.direction)
            .unwrap_or_default();
        estimate_seconds(plan.total_bytes(), plan.files.len() as u64, &past)
    }

    pub fn start_transfer(&self, plan_id: Uuid) -> AppResult<TransferJobDto> {
        let plan = lock(&self.plans)
            .remove(&plan_id)
            .filter(|p| p.made_at.elapsed() < PLAN_TTL)
            .ok_or_else(|| AppError::new(codes::PLAN_NOT_FOUND, "The plan expired; plan again"))?;
        self.start_plan(plan)
    }

    pub fn plan_and_start(&self, dto: NewTransferDto) -> AppResult<PlanAndStartDto> {
        let mut request = PlanRequest::from_dto(dto, &self.settings())?;
        request.reserved_bytes = self.reserved_bytes(&request.destination, None);
        let request = PlanRequest {
            policy: Some(request.policy.unwrap_or(ConflictPolicy::Resume)),
            ..request
        };
        let plan = build_plan(&self.devices, &self.browse, &request, &AtomicU64::new(0))?;
        let summary = TransferPlanDto::from(&plan);
        if plan.needs_choice() {
            lock(&self.plans).insert(plan.id, plan);
            return Ok(PlanAndStartDto {
                started: false,
                plan: summary,
                job: None,
            });
        }
        match self.start_plan(plan) {
            Ok(job) => Ok(PlanAndStartDto {
                started: true,
                plan: summary,
                job: Some(job),
            }),
            Err(error) if error.code == codes::TRANSFER_ALREADY_QUEUED => {
                let job = error
                    .details
                    .as_ref()
                    .and_then(|d| d.get("id"))
                    .and_then(|id| id.as_str())
                    .and_then(|id| Uuid::parse_str(id).ok())
                    .and_then(|id| self.jobs().find_by_id(id).ok().flatten())
                    .map(|job| self.job_dto(&job));
                Ok(PlanAndStartDto {
                    started: false,
                    plan: summary,
                    job,
                })
            }
            Err(error) => Err(error),
        }
    }

    fn start_plan(&self, plan: TransferPlan) -> AppResult<TransferJobDto> {
        if plan.shortfall_bytes > 0 {
            return Err(AppError::new(
                codes::NOT_ENOUGH_SPACE,
                "The files do not fit on the destination",
            )
            .with_details(serde_json::json!({ "shortfallBytes": plan.shortfall_bytes })));
        }
        if !plan.too_large_files.is_empty() && !plan.skip_too_large {
            return Err(AppError::new(
                codes::FILE_TOO_LARGE_FOR_TARGET,
                "Some files are over 4 GB and the target is FAT32",
            ));
        }
        let request_key = request_key(&plan);
        if let Some(existing) = self.jobs().find_duplicate(&request_key)? {
            return Err(AppError::new(
                codes::TRANSFER_ALREADY_QUEUED,
                "This transfer is already in the queue",
            )
            .with_details(serde_json::json!({ "id": existing.base.id })));
        }
        let job = self.jobs().insert(TransferJob {
            base: BaseEntity::default(),
            direction: plan.direction,
            strategy: plan.strategy,
            mode: plan.mode,
            sources: plan.sources.clone(),
            destination: plan.destination.clone(),
            device_key: plan.serial.clone(),
            request_key,
            exclude: plan.exclude.clone(),
            renames: plan.renames.clone(),
            policy: plan.policy,
            verify_mode: plan.verify_mode,
            lanes: plan.lanes_requested,
            skip_too_large: plan.skip_too_large,
            status: TransferStatus::Queued,
            error_code: None,
            counters: TransferCounters {
                total_bytes: plan.scanned_bytes,
                total_files: plan.scanned_files,
                already_there_files: plan.already_there.len() as u64,
                already_there_bytes: plan.already_there_bytes(),
                ..TransferCounters::default()
            },
            report: None,
            started_at: None,
            finished_at: None,
            preset_id: plan.preset_id,
            speed: SpeedChoice {
                first: false,
                limit: self.settings().speed_limit,
            },
            device_name: self.devices.device_name(plan.device_id),
        })?;
        if let Some(preset) = plan.preset_id
            && let Err(error) = LibraryPresetRepository::new(&self.db).mark_used(preset)
        {
            tracing::warn!(%error, "preset use not recorded");
        }
        let job = self.launch(job, Some(plan))?;
        Ok(self.job_dto(&job))
    }

    /// Pauses a job that waits its turn; `None` when it does not wait or is just starting.
    fn pause_queued(&self, id: Uuid) -> AppResult<Option<TransferJob>> {
        let running = lock(&self.running);
        let job = self.require_job(id)?;
        if job.status != TransferStatus::Queued || running.iter().any(|a| a.job.base.id == id) {
            return Ok(None);
        }
        self.change_status(&job, TransferStatus::Paused, None)
            .map(Some)
    }

    pub(super) fn settings(&self) -> Settings {
        settings_or_default(&self.db)
    }

    /// Saves a status change after checking the states page allows it, and tells the UI.
    pub(crate) fn change_status(
        &self,
        job: &TransferJob,
        to: TransferStatus,
        error_code: Option<&str>,
    ) -> AppResult<TransferJob> {
        if job.status != to && !job.status.can_change_to(to) {
            return Err(AppError::new(
                codes::INVALID_STATUS_TRANSITION,
                format!(
                    "{} cannot go from {:?} to {to:?}",
                    job.base.code, job.status
                ),
            ));
        }
        let saved = self.jobs().update_status(job.base.id, to, error_code)?;
        tracing::info!(job = %saved.base.code, from = ?job.status, to = ?to, error_code, "transfer status");
        self.emit(
            EVENT_TRANSFER_STATUS,
            "status",
            TransferStatusEventDto {
                id: saved.base.id,
                status: to,
                mode: saved.mode,
                error_code: saved.error_code.clone(),
            },
        );
        if let Some(progress) = lock(&self.live).get_mut(&saved.base.id) {
            progress.status = to;
            progress.pausing &= matches!(to, TransferStatus::Preparing | TransferStatus::Running);
            progress.error_code = saved.error_code.clone();
            self.emit(EVENT_TRANSFER_PROGRESS, "progress", progress.clone());
        }
        Ok(saved)
    }

    pub(super) fn emit_queue(&self) {
        match self.get_queue() {
            Ok(queue) => self.emit(EVENT_TRANSFER_QUEUE, "queue", queue),
            Err(error) => tracing::warn!(%error, "queue not read"),
        }
    }

    /// Saves every field of a running job, but keeps the speed the user chose meanwhile.
    pub(super) fn save_whole(&self, mut job: TransferJob) -> AppResult<TransferJob> {
        let _saving = lock(&self.choosing);
        job.speed = self.require_job(job.base.id)?.speed;
        self.jobs().update(job)
    }

    pub(super) fn require_active(&self, id: Uuid) -> AppResult<TransferJob> {
        let job = self.require_job(id)?;
        if job.status.is_active() {
            return Ok(job);
        }
        Err(AppError::new(
            codes::INVALID_STATUS_TRANSITION,
            "The transfer has already ended",
        ))
    }

    // ----- Control -----

    pub fn resume_transfer(&self, id: Uuid) -> AppResult<TransferJobDto> {
        let job = self.require_job(id)?;
        if !matches!(job.status, TransferStatus::Paused | TransferStatus::Failed) {
            return Err(AppError::new(
                codes::INVALID_STATUS_TRANSITION,
                "Only a paused or failed transfer can be resumed",
            ));
        }
        let job = if self.is_ready(&job) {
            self.launch(job, None)?
        } else {
            let saved = self
                .jobs()
                .update_status(id, TransferStatus::WaitingForDevice, None)?;
            self.emit(
                EVENT_TRANSFER_STATUS,
                "status",
                TransferStatusEventDto {
                    id,
                    status: saved.status,
                    mode: saved.mode,
                    error_code: None,
                },
            );
            self.emit_queue();
            saved
        };
        Ok(self.job_dto(&job))
    }

    pub fn cancel_transfer(&self, id: Uuid) -> AppResult<TransferJobDto> {
        let job = self.require_job(id)?;
        if !job.status.is_active() {
            return Err(AppError::new(
                codes::INVALID_STATUS_TRANSITION,
                "The transfer has already ended",
            ));
        }
        let mut job = job;
        if let Some(handle) = self.handle_of(id) {
            handle.cancel.store(true, Ordering::Relaxed);
            let ended = handle.wait(CANCEL_WAIT);
            job = self.require_job(id)?;
            // A run that was just pausing can end as Paused before it saw the cancel.
            if !ended || !job.status.is_active() {
                return Ok(self.job_dto(&job));
            }
        }
        let parked = lock(&self.parked).remove(&id);
        let totals = parked.unwrap_or_else(|| self.saved_totals(id));
        self.finish(&job, TransferStatus::Cancelled, None, &Mutex::new(totals))?;
        self.emit_queue();
        Ok(self.job_dto(&self.require_job(id)?))
    }

    /// Stops after the files on their way; `now` cuts them off, also in a second call. Answers at once: the
    /// status event says when the job is Paused.
    pub fn pause_transfer(&self, id: Uuid, now: bool) -> AppResult<TransferJobDto> {
        if let Some(job) = self.pause_queued(id)? {
            self.emit_queue();
            return Ok(self.job_dto(&job));
        }
        let job = self.require_job(id)?;
        match (job.status, self.handle_of(id)) {
            (TransferStatus::WaitingForDevice, _) => {
                let job = self.change_status(&job, TransferStatus::Paused, None)?;
                self.emit_queue();
                Ok(self.job_dto(&job))
            }
            // Queued with a handle: it is starting at this moment.
            (
                TransferStatus::Queued | TransferStatus::Preparing | TransferStatus::Running,
                Some(handle),
            ) => {
                handle.pause.store(true, Ordering::Relaxed);
                if now {
                    handle.pause_now.store(true, Ordering::Relaxed);
                }
                self.end_files_fast(id);
                self.emit_queue();
                Ok(self.job_dto(&job))
            }
            _ => Err(AppError::new(
                codes::INVALID_STATUS_TRANSITION,
                "Only a running, queued, or waiting transfer can be paused",
            )),
        }
    }

    /// Transfers that would be cut short if the app ended now.
    pub fn count_running(&self) -> usize {
        self.running_handles().len()
    }

    /// The app is ending: pauses every running job, and nothing starts any more. Takes 6 s at most.
    pub fn pause_all(&self) {
        {
            // Under the lock, so a job that is just starting is either seen below or stays queued.
            let _running = lock(&self.running);
            self.closing.store(true, Ordering::Relaxed);
        }
        let handles = self.running_handles();
        for handle in &handles {
            if !handle.pause.swap(true, Ordering::Relaxed) {
                handle.interrupted.store(true, Ordering::Relaxed);
            }
            self.end_files_fast(handle.job_id);
        }
        let until = Instant::now() + PAUSE_ALL_WAIT;
        for handle in &handles {
            handle.wait(until.saturating_duration_since(Instant::now()));
        }
        for handle in &handles {
            handle.pause_now.store(true, Ordering::Relaxed);
        }
        let until = Instant::now() + PAUSE_ALL_CUT_WAIT;
        for handle in &handles {
            if !handle.wait(until.saturating_duration_since(Instant::now())) {
                tracing::warn!("a transfer was still running when the app ended");
            }
        }
        for serial in self.devices.ready_androids() {
            self.devices.leave_photo_mode(&serial, false, || true);
        }
    }

    fn running_handles(&self) -> Vec<Arc<RunHandle>> {
        let running = lock(&self.running);
        running.iter().map(|a| Arc::clone(&a.handle)).collect()
    }

    pub(super) fn handle_of(&self, id: Uuid) -> Option<Arc<RunHandle>> {
        lock(&self.running)
            .iter()
            .find(|a| a.handle.job_id == id)
            .map(|a| Arc::clone(&a.handle))
    }

    pub fn get_queue(&self) -> AppResult<Vec<TransferJobDto>> {
        let mut jobs = self.jobs().find_active()?;
        // Grouped by device key, each group in queue order.
        let mut order: Vec<String> = Vec::new();
        for job in &jobs {
            if !order.contains(&job.device_key) {
                order.push(job.device_key.clone());
            }
        }
        jobs.sort_by_key(|j| order.iter().position(|k| *k == j.device_key));
        Ok(jobs.iter().map(|j| self.job_dto(j)).collect())
    }

    pub fn get_transfer(&self, id: Uuid) -> AppResult<TransferDetailDto> {
        let job = self.require_job(id)?;
        let samples = if job.status.is_active() {
            self.samples_of(id)
        } else {
            Vec::new()
        };
        Ok(TransferDetailDto {
            job: self.job_dto(&job),
            samples,
            progress: lock(&self.live).get(&id).cloned(),
            report: job
                .report
                .as_deref()
                .and_then(|r| serde_json::from_str(r).ok()),
        })
    }

    /// The speed graph of a job that has not ended.
    fn samples_of(&self, id: Uuid) -> Vec<SpeedSample> {
        if let Some(handle) = self.handle_of(id) {
            return lock(&handle.samples).clone();
        }
        let saved = self.jobs().run_so_far(id).ok().flatten();
        saved.map_or_else(Vec::new, |saved| saved.run.samples)
    }

    pub(super) fn require_job(&self, id: Uuid) -> AppResult<TransferJob> {
        self.jobs()
            .find_by_id(id)?
            .ok_or_else(|| AppError::new(codes::TRANSFER_NOT_FOUND, "No transfer has this id"))
    }

    pub(crate) fn job_dto(&self, job: &TransferJob) -> TransferJobDto {
        let name = job
            .device_id()
            .and_then(|d| self.devices.device_name(d))
            .or_else(|| job.device_name.clone());
        let pausing = matches!(
            job.status,
            TransferStatus::Preparing | TransferStatus::Running
        ) && self.handle_of(job.base.id).is_some_and(|h| h.is_pausing());
        TransferJobDto::from_job(job, name, pausing)
    }
}

/// Sources and destination normalized, so the same transfer is noticed whether it is a copy or a move.
pub(crate) fn request_key(plan: &TransferPlan) -> String {
    let mut sources: Vec<String> = plan
        .sources
        .iter()
        .map(|s| match s.kind {
            LocationKind::Device => normalize_device_path(&s.path),
            _ => s.path.trim_end_matches(['\\', '/']).to_lowercase(),
        })
        .collect();
    sources.sort();
    let target = match plan.destination.kind {
        LocationKind::Device => normalize_device_path(&plan.target_root),
        _ => plan
            .target_root
            .trim_end_matches(['\\', '/'])
            .to_lowercase(),
    };
    format!("{}|{}|{target}", sources.join("|"), plan.device_id)
}
