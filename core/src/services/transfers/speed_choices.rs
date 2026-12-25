//! Which transfer goes first, and how fast each may go (copyhare-docs: core/services/transfers/transfers.md).

use super::transfer_service::{TransferService, lock};
use crate::constants::transfers::SPEED_LIMIT_MIN;
use crate::dtos::transfers::TransferJobDto;
use crate::engines::transfers::speed_gate::{Share, Shared, SpeedChoice};
use crate::errors::{AppError, AppResult};
use crate::models::transfers::TransferJob;
use std::sync::atomic::Ordering;
use uuid::Uuid;

impl TransferService {
    /// This job gets most of its device's speed, and the one that went first before shares again.
    pub fn set_first(&self, id: Uuid, first: bool) -> AppResult<TransferJobDto> {
        let saving = lock(&self.choosing);
        let job = self.require_active(id)?;
        if first {
            let keys = self.keys_of(&job);
            for other in self.jobs().find_active()? {
                if other.speed.first
                    && other.base.id != id
                    && self.keys_of(&other).iter().any(|key| keys.contains(key))
                {
                    self.choose(&other, false, other.speed.limit)?;
                }
            }
        }
        self.choose(&job, first, job.speed.limit)?;
        drop(saving);
        self.emit_queue();
        Ok(self.job_dto(&self.require_job(id)?))
    }

    /// Most bytes per second this job may send; 0 for no limit.
    pub fn set_speed_limit(&self, id: Uuid, limit: u64) -> AppResult<TransferJobDto> {
        if limit > 0 && limit < SPEED_LIMIT_MIN {
            return Err(AppError::validation("The lowest speed limit is 1 MB/s"));
        }
        let saving = lock(&self.choosing);
        let job = self.require_active(id)?;
        self.choose(&job, job.speed.first, limit)?;
        drop(saving);
        self.emit_queue();
        Ok(self.job_dto(&self.require_job(id)?))
    }

    /// Clears every choice: all jobs share equally again, without limits.
    pub fn set_equal_speed(&self) -> AppResult<()> {
        let saving = lock(&self.choosing);
        for job in self.jobs().find_active()? {
            if job.speed != SpeedChoice::default() {
                self.choose(&job, false, 0)?;
            }
        }
        drop(saving);
        self.emit_queue();
        Ok(())
    }

    pub(super) fn choose(&self, job: &TransferJob, first: bool, limit: u64) -> AppResult<()> {
        let speed = SpeedChoice { first, limit };
        self.jobs().save_speed(job.base.id, speed)?;
        // One that is pausing ends its files without a limit.
        if !self
            .handle_of(job.base.id)
            .is_some_and(|h| h.pause.load(Ordering::Relaxed))
        {
            self.gate.set(job.base.id, speed);
        }
        tracing::info!(job = %job.base.code, first, limit, "transfer speed");
        Ok(())
    }

    /// A pause waits for the files on their way: without a limit they end soon. The saved limit stays, and
    /// holds again after a resume.
    pub(super) fn end_files_fast(&self, id: Uuid) {
        let choice = SpeedChoice {
            first: true,
            limit: 0,
        };
        self.gate.set(id, choice);
    }

    /// The job's place at the speed gate, for as long as its lanes run.
    pub(super) fn join_gate(&self, job: &TransferJob) -> Share {
        let _saving = lock(&self.choosing);
        let speed = self.require_job(job.base.id).map_or(job.speed, |j| j.speed);
        let on = Shared {
            keys: self.keys_of(job),
            between_drives: job.strategy
                == crate::enums::transfers::TransferStrategy::LocalParallel,
        };
        self.gate.join(job.base.id, on, speed)
    }
}
