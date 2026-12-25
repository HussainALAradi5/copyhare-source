//! What a failure in the middle of a transfer means: wait for the device, try again, pause, or fail
//! (copyhare-docs: core/services/transfers/transfers.md#starttransfer, steps 7 to 11).

use super::run_totals::Totals;
use super::transfer_run::Outcome;
use super::transfer_service::{RunHandle, TransferService};
use crate::constants::devices::{ADB_POLL_INTERVAL, DRIVE_SERIAL_PREFIX};
use crate::constants::transfers::{SILENT_ANSWER_TIME, SILENT_ASK_AGAIN, STREAM_RETRY_LIMIT};
use crate::enums::devices::connection::DeviceKind;
use crate::enums::transfers::TransferStatus;
use crate::errors::{AppError, AppResult, codes};
use crate::models::transfers::TransferJob;
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const DEVICE_CHECK_INTERVAL: Duration = Duration::from_millis(250);

pub(super) fn is_device_gone(code: &str) -> bool {
    matches!(
        code,
        codes::DEVICE_DISCONNECTED | codes::DEVICE_NOT_FOUND | codes::DEVICE_UNAUTHORIZED
    )
}

/// Failures of the connection, not of the files: sending again can work while the device is ready.
/// `retries` counts the failures since the last run that sent something.
pub(super) fn may_retry(code: &str, retries: u32) -> bool {
    retries < STREAM_RETRY_LIMIT
        && (is_device_gone(code)
            || matches!(code, codes::STREAM_FAILED | codes::ADB_COMMAND_FAILED))
}

impl TransferService {
    /// Decides what a failure means: wait for the device, pause, retry, or fail.
    pub(super) fn stop_for(
        &self,
        job: &TransferJob,
        error: &AppError,
        totals: &Mutex<Totals>,
        stream_retries: &mut u32,
        handle: &RunHandle,
    ) -> AppResult<Outcome> {
        let job = self.require(job.base.id)?;
        if error.code == codes::SOURCE_MISSING && self.uses_removable_drive(&job) {
            if let Some(gone) = self.device_gone_within(&job, ADB_POLL_INTERVAL * 2) {
                return self.wait_for_device(&job, gone, handle);
            }
            // Out and in again before the watch noticed, or a loose contact.
            if *stream_retries < STREAM_RETRY_LIMIT {
                *stream_retries += 1;
                return self.try_again(&job, handle);
            }
        }
        if matches!(
            error.code,
            codes::DESTINATION_FULL | codes::SOURCE_MISSING | codes::NOT_ENOUGH_SPACE
        ) {
            self.change_status(&job, TransferStatus::Paused, Some(error.code))?;
            return Ok(Outcome::Done);
        }
        // A pulled cable often shows first as a broken stream, and a restarted ADB server as a lost
        // device: the device watch decides, so give it time to notice.
        if let Some(gone) = self.device_gone_within(&job, ADB_POLL_INTERVAL * 2) {
            return self.wait_for_device(&job, gone, handle);
        }
        if error.code == codes::DEVICE_NOT_ANSWERING {
            let outcome = self.wait_for_device(&job, codes::DEVICE_NOT_ANSWERING, handle)?;
            self.ask_until_it_answers(&job);
            return Ok(outcome);
        }
        if may_retry(error.code, *stream_retries) {
            *stream_retries += 1;
            tracing::warn!(%error, attempt = *stream_retries, "connection failed; trying again");
            return self.try_again(&job, handle);
        }
        self.finish(&job, TransferStatus::Failed, Some(error.code), totals)?;
        Ok(Outcome::Done)
    }

    pub(super) fn pause_job(&self, job: &TransferJob, handle: &RunHandle) -> AppResult<Outcome> {
        let reason = handle
            .interrupted
            .load(Ordering::Relaxed)
            .then_some(codes::INTERRUPTED);
        self.change_status(job, TransferStatus::Paused, reason)?;
        Ok(Outcome::Done)
    }

    /// The device watch still lists a device that hangs, so nothing would tell when it is back. Once it is
    /// unplugged the watch takes over, and it resumes the job when the device returns.
    fn ask_until_it_answers(&self, job: &TransferJob) {
        let (service, job_id, serial) = (self.me(), job.base.id, job.device_key.clone());
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(SILENT_ASK_AGAIN);
                let still_waiting = service
                    .jobs()
                    .find_by_id(job_id)
                    .ok()
                    .flatten()
                    .is_some_and(|j| {
                        j.status == TransferStatus::WaitingForDevice
                            && j.error_code.as_deref() == Some(codes::DEVICE_NOT_ANSWERING)
                    });
                if !still_waiting || service.closing.load(Ordering::Relaxed) {
                    return;
                }
                if service
                    .devices
                    .adb_runner()
                    .answers(&serial, SILENT_ANSWER_TIME)
                {
                    service.resume_waiting(&serial);
                    return;
                }
            }
        });
    }

    /// A pause wins: the job must not go on by itself when the device returns.
    pub(super) fn wait_for_device(
        &self,
        job: &TransferJob,
        gone: &'static str,
        handle: &RunHandle,
    ) -> AppResult<Outcome> {
        if handle.is_pausing() {
            return self.pause_job(job, handle);
        }
        self.change_status(job, TransferStatus::WaitingForDevice, Some(gone))?;
        Ok(Outcome::Done)
    }

    pub(super) fn try_again(&self, job: &TransferJob, handle: &RunHandle) -> AppResult<Outcome> {
        if handle.is_pausing() {
            return self.pause_job(job, handle);
        }
        self.change_status(job, TransferStatus::Preparing, None)?;
        Ok(Outcome::Again)
    }

    /// The code that says why the job's device is away, as soon as the watch notices; `None` when it is
    /// still ready after `wait`.
    pub(super) fn device_gone_within(
        &self,
        job: &TransferJob,
        wait: Duration,
    ) -> Option<&'static str> {
        let ends = job.end_ids();
        let until = Instant::now() + wait;
        loop {
            for id in &ends {
                if let Err(error) = self.devices.require_connected(*id)
                    && is_device_gone(error.code)
                {
                    let is_drive = self
                        .devices
                        .serial_of(*id)
                        .is_some_and(|s| s.starts_with(DRIVE_SERIAL_PREFIX));
                    return Some(if is_drive {
                        codes::SOURCE_MISSING
                    } else {
                        error.code
                    });
                }
            }
            if Instant::now() >= until {
                return None;
            }
            std::thread::sleep(DEVICE_CHECK_INTERVAL);
        }
    }

    /// Whether one of the job's drives can be pulled out, or was.
    pub(super) fn uses_removable_drive(&self, job: &TransferJob) -> bool {
        job.end_ids()
            .into_iter()
            .any(|id| match self.devices.require_connected(id) {
                Ok(device) => device.kind == DeviceKind::RemovableDrive,
                Err(_) => true,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_failures_are_retried_up_to_the_limit() {
        for code in [
            codes::STREAM_FAILED,
            codes::ADB_COMMAND_FAILED,
            codes::DEVICE_DISCONNECTED,
        ] {
            assert!(may_retry(code, 0), "{code}");
            assert!(may_retry(code, STREAM_RETRY_LIMIT - 1), "{code}");
            assert!(!may_retry(code, STREAM_RETRY_LIMIT), "{code}");
        }
        assert!(!may_retry(codes::VERIFY_FAILED, 0));
        assert!(!may_retry(codes::ADB_NOT_AVAILABLE, 0));
    }
}
