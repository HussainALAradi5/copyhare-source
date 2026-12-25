//! Runs one job to its end: Preparing, Running, Verifying, and how each failure is handled
//! (copyhare-docs: core/services/transfers/transfers.md#starttransfer, steps 7 to 11).

use super::run_totals::Totals;
use super::run_totals::count_arrived;
use super::transfer_planning::{PlanRequest, build_plan};
use super::transfer_service::{RunHandle, TransferService, lock};
use super::transfer_sides::all_originals_there;
use crate::constants::transfers::VERIFY_RETRY_LIMIT;
use crate::engines::transfers::lane_runner::is_stop;
use crate::engines::transfers::planner::split_lanes;
use crate::enums::transfers::{FileIssueKind, TransferMode, TransferStatus, VerifyMode};
use crate::errors::{AppError, AppResult, codes};
use crate::models::transfers::{PlannedFile, SavedRun, TransferJob, TransferPlan, TransferReport};
use crate::services::history::search_text;
use crate::utilities::common::guard::no_panic;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

/// How one run ended.
pub(super) enum Outcome {
    /// Stop here; the status is already saved.
    Done,
    /// Plan again and send what is missing.
    Again,
}

impl TransferService {
    pub(crate) fn run_job(
        &self,
        job_id: uuid::Uuid,
        first_plan: Option<TransferPlan>,
        handle: &RunHandle,
    ) {
        // A job that waited or was paused goes on with what it had counted; after an app restart only the
        // saved counters are left.
        let parked = lock(&self.parked).remove(&job_id);
        let mut totals = parked.unwrap_or_else(|| self.saved_totals(job_id));
        if first_plan.is_none() && totals.run.run_ms > 0 {
            totals.run.resumes += 1;
        }
        lock(&handle.samples).clone_from(&totals.run.samples);
        let totals = Mutex::new(totals);
        let mut plan = first_plan;
        let mut stream_retries = 0;
        let mut verify_retries = 0;
        loop {
            let outcome = no_panic("a transfer", || {
                self.run_once(
                    job_id,
                    plan.take(),
                    handle,
                    &totals,
                    &mut stream_retries,
                    &mut verify_retries,
                )
            })
            .and_then(|outcome| outcome);
            match outcome {
                Ok(Outcome::Done) => {
                    let stopped = self.jobs().find_by_id(job_id).ok().flatten();
                    if stopped.is_some_and(|j| {
                        matches!(
                            j.status,
                            TransferStatus::WaitingForDevice | TransferStatus::Paused
                        )
                    }) {
                        let totals = totals.into_inner().unwrap_or_else(|e| e.into_inner());
                        self.save_run(job_id, &totals.to_saved());
                        lock(&self.parked).insert(job_id, totals);
                    }
                    return;
                }
                Ok(Outcome::Again) => {
                    lock(&totals).run.resumes += 1;
                }
                Err(error) => {
                    tracing::error!(%error, "transfer stopped by an unexpected error");
                    if let Ok(Some(job)) = self.jobs().find_by_id(job_id) {
                        let failed = TransferStatus::Failed;
                        let _ = self.finish(&job, failed, Some(error.code), &totals);
                    }
                    return;
                }
            }
        }
    }

    pub(super) fn saved_totals(&self, job_id: uuid::Uuid) -> Totals {
        let Ok(Some(job)) = self.jobs().find_by_id(job_id) else {
            return Totals::default();
        };
        let saved = self.jobs().run_so_far(job_id).unwrap_or_default();
        Totals::from_saved(&job, saved.unwrap_or_default())
    }

    pub(super) fn save_run(&self, job_id: uuid::Uuid, saved: &SavedRun) {
        if let Err(error) = self.jobs().save_run_so_far(job_id, saved) {
            tracing::warn!(%error, "what the run measured was not saved");
        }
    }

    #[allow(clippy::too_many_lines)]
    fn run_once(
        &self,
        job_id: uuid::Uuid,
        first_plan: Option<TransferPlan>,
        handle: &RunHandle,
        totals: &Mutex<Totals>,
        stream_retries: &mut u32,
        verify_retries: &mut u32,
    ) -> AppResult<Outcome> {
        let mut job = self.require(job_id)?;
        if job.status != TransferStatus::Preparing {
            job = self.change_status(&job, TransferStatus::Preparing, None)?;
        }
        if handle.cancel.load(Ordering::Relaxed) {
            self.finish(&job, TransferStatus::Cancelled, None, totals)?;
            return Ok(Outcome::Done);
        }

        // ----- Preparing -----
        let first_run = first_plan.is_some();
        if handle.is_pausing() && !first_run {
            return self.pause_job(&job, handle);
        }
        let mut plan = match first_plan {
            Some(plan) => plan,
            None => match build_plan(
                &self.devices,
                &self.browse,
                &PlanRequest {
                    reserved_bytes: self.reserved_bytes(&job.destination, Some(job_id)),
                    ..PlanRequest::for_rerun(&job)
                },
                &AtomicU64::new(0),
            ) {
                Ok(plan) => plan,
                Err(error) => return self.stop_for(&job, &error, totals, stream_retries, handle),
            },
        };
        let max_lanes = handle.max_lanes.load(Ordering::Relaxed);
        if max_lanes > 0 && plan.lanes.len() > max_lanes as usize {
            plan.lanes = split_lanes(&plan.files, max_lanes, plan.mode);
        }
        handle
            .bytes_left
            .store(plan.total_bytes(), Ordering::Relaxed);
        if (&job.destination, &job.sources) != (&plan.destination, &plan.sources) {
            // A drive came back under another letter.
            job.destination = plan.destination.clone();
            job.sources = plan.sources.clone();
            job = self.save_whole(job)?;
        }
        if !first_run {
            // A move has already removed some originals, so the plan does not know those files.
            let there = match plan.mode {
                TransferMode::Move => (0, 0),
                TransferMode::Copy => (
                    plan.already_there.len() as u64,
                    plan.already_there.iter().map(|f| f.size).sum(),
                ),
            };
            count_arrived(
                &mut job.counters,
                plan.files.len() as u64,
                plan.total_bytes(),
                there,
            );
            if plan.mode == TransferMode::Move {
                // After a crash the saved count can miss the last originals removed: they are the ones the
                // scan no longer finds.
                let gone = job.counters.total_files.saturating_sub(plan.scanned_files);
                let mut t = lock(totals);
                t.removed_originals = t.removed_originals.max(gone);
                job.counters.removed_originals = t.removed_originals;
            }
            self.save_counters(&job);
        }
        if plan.shortfall_bytes > 0 {
            self.change_status(&job, TransferStatus::Paused, Some(codes::NOT_ENOUGH_SPACE))?;
            return Ok(Outcome::Done);
        }
        if !plan.too_large_files.is_empty() && !plan.skip_too_large {
            self.change_status(
                &job,
                TransferStatus::Paused,
                Some(codes::FILE_TOO_LARGE_FOR_TARGET),
            )?;
            return Ok(Outcome::Done);
        }
        if first_run {
            lock(totals).add_issues(plan.skipped.iter().chain(&plan.renamed).cloned());
        }
        if let Err(error) = self.prepare_target(&plan, first_run) {
            return self.stop_for(&job, &error, totals, stream_retries, handle);
        }
        // Not earlier: Replace clears the target only on the first run.
        if handle.is_pausing() && !plan.files.is_empty() {
            return self.pause_job(&job, handle);
        }
        if plan.mode == TransferMode::Move {
            // Files already there: the listing checked their size and time. With the hash check their
            // content is compared too before the originals go.
            let checked = match plan.verify_mode {
                VerifyMode::Hash if !plan.already_there.is_empty() => {
                    match self.check_batch(&plan, &plan.already_there, VerifyMode::Hash) {
                        Ok(checked) => checked,
                        Err(error) => {
                            return self.stop_for(&job, &error, totals, stream_retries, handle);
                        }
                    }
                }
                _ => plan.already_there.clone(),
            };
            lock(totals).keep_different(&plan.already_there, &checked);
            if let Err(error) = self.move_checked(&plan, &checked, totals) {
                return self.stop_for(&job, &error, totals, stream_retries, handle);
            }
        }
        self.devices.set_busy(&plan.serial, true);
        self.enter_photo_mode(&plan, handle);
        self.watch_connection(&plan, handle);

        // ----- Running -----
        let mut issues = Vec::new();
        if !plan.files.is_empty() {
            job = self.change_status(&job, TransferStatus::Running, None)?;
            let sent_before = job.counters.sent_files;
            let results = self.run_lanes(&mut job, &plan, handle, totals);
            if job.counters.sent_files > sent_before {
                // The limit is for a connection that cannot get going, not for a long copy's rare breaks.
                *stream_retries = 0;
            }
            let left = results.iter().any(|r| r.paused || r.error.is_some());
            let mut first_error = None;
            for result in results {
                issues.extend(result.issues);
                if let Some(error) = result.error
                    && !is_stop(&error)
                    && first_error.is_none()
                {
                    first_error = Some(error);
                }
            }
            self.save_counters(&job);
            if handle.cancel.load(Ordering::Relaxed) {
                lock(totals).add_issues(issues);
                self.finish(&job, TransferStatus::Cancelled, None, totals)?;
                return Ok(Outcome::Done);
            }
            if let Some(error) = first_error {
                lock(totals).add_issues(issues);
                return self.stop_for(&job, &error, totals, stream_retries, handle);
            }
            if left && handle.is_pausing() {
                // The skipped files are tried again on resume, and listed then if they still fail.
                return self.pause_job(&job, handle);
            }
        }

        // ----- Verifying -----
        job = self.change_status(&job, TransferStatus::Verifying, None)?;
        // Checked per batch, and their originals may be gone: there is nothing left to hash them against.
        let checked = lock(totals).handled.clone();
        let verified = self.verify(&plan, &issues, &checked);
        let (matched, mismatches) = match verified {
            Ok(result) => result,
            Err(error) => return self.stop_for(&job, &error, totals, stream_retries, handle),
        };
        if !mismatches.is_empty() {
            // Without its original a file cannot be sent again: whatever is on the device stays, and the
            // job says so instead of trying again.
            let can_resend =
                all_originals_there(plan.direction, &plan.files, &mismatches, &checked);
            if can_resend && *verify_retries < VERIFY_RETRY_LIMIT {
                *verify_retries += 1;
                self.remove_copies(&plan, &mismatches);
                lock(totals).add_issues(issues);
                tracing::warn!(count = mismatches.len(), "mismatched files are sent again");
                self.change_status(&job, TransferStatus::Preparing, None)?;
                return Ok(Outcome::Again);
            }
            let mut totals_guard = lock(totals);
            totals_guard.add_issues(issues);
            job.counters.failed_files = mismatches.len() as u64;
            totals_guard.add_issues(mismatches);
            drop(totals_guard);
            self.finish(
                &job,
                TransferStatus::Failed,
                Some(codes::VERIFY_FAILED),
                totals,
            )?;
            return Ok(Outcome::Done);
        }
        if let Err(error) = self.settle_target(&plan) {
            return self.stop_for(&job, &error, totals, stream_retries, handle);
        }
        lock(totals).add_issues(issues);
        if plan.mode == TransferMode::Move {
            // Files the batches did not check (fallback stream, or a lost status) are checked here.
            if let Err(error) = self.move_checked(&plan, &matched, totals) {
                return self.stop_for(&job, &error, totals, stream_retries, handle);
            }
            let removed = self.remove_empty_folders(&plan);
            lock(totals).removed_folders += removed;
        }
        let guard = lock(totals);
        let has_issues = !guard.issues.is_empty() || guard.kept_originals > 0;
        drop(guard);
        let status = if has_issues {
            TransferStatus::CompletedWithIssues
        } else {
            TransferStatus::Completed
        };
        self.finish(&job, status, None, totals)?;
        Ok(Outcome::Done)
    }

    /// Removes the originals of checked files. The totals are not locked meanwhile: a device takes its time,
    /// and the progress goes on.
    pub(super) fn move_checked(
        &self,
        plan: &TransferPlan,
        checked: &[PlannedFile],
        totals: &Mutex<Totals>,
    ) -> AppResult<()> {
        let fresh = lock(totals).fresh(checked);
        let result = self.remove_checked(plan, &fresh)?;
        lock(totals).add_move(fresh, result);
        Ok(())
    }

    pub(super) fn save_counters(&self, job: &TransferJob) {
        if let Err(error) = self.jobs().save_counters(job.base.id, &job.counters) {
            tracing::warn!(%error, "transfer counters not saved");
        }
    }

    /// Ends the job: final counters, status, report, and a last progress event.
    pub(super) fn finish(
        &self,
        job: &TransferJob,
        status: TransferStatus,
        error_code: Option<&'static str>,
        totals: &Mutex<Totals>,
    ) -> AppResult<()> {
        let mut job = job.clone();
        job.status = self.require(job.base.id)?.status;
        let t = lock(totals);
        let skipped = t
            .issues
            .iter()
            .filter(|i| {
                !matches!(
                    i.kind,
                    FileIssueKind::Mismatch
                        | FileIssueKind::OriginalChanged
                        | FileIssueKind::OriginalNotRemoved
                        | FileIssueKind::Renamed
                )
            })
            .count() as u64;
        job.counters.skipped_files = skipped;
        job.counters.removed_originals = t.removed_originals;
        job.counters.kept_originals = t.kept_originals;
        self.save_counters(&job);
        let seconds = (t.run.run_ms as f64 / 1000.0).max(0.001);
        let average_speed = (job.counters.sent_bytes as f64 / seconds) as u64;
        let report = TransferReport {
            job_id: job.base.id,
            status,
            error_code: error_code.map(str::to_string),
            mode: job.mode,
            sent_files: job.counters.sent_files,
            sent_bytes: job.counters.sent_bytes,
            already_there_files: job.counters.already_there_files,
            already_there_bytes: job.counters.already_there_bytes,
            skipped_files: skipped,
            failed_files: job.counters.failed_files,
            removed_originals: t.removed_originals,
            kept_originals: t.kept_originals,
            removed_folders: t.removed_folders,
            duration_ms: t.run.run_ms,
            average_speed,
            peak_speed: t.run.peak_speed().max(average_speed),
            files_per_second: job.counters.sent_files as f64 / seconds,
            bottleneck: t.run.limits.longest(),
            limits: t.run.limits,
            link_speed: job
                .device_id()
                .and_then(|d| self.devices.require_connected(d).ok())
                .map(|d| format!("{:?}", d.link_speed)),
            lanes: job.lanes,
            resumes: t.run.resumes,
            verify_mode: job.verify_mode,
            issues: t.issues.clone(),
            more_issues: t.more_issues,
            speed_samples: t.run.samples.clone(),
        };
        // A failed job can be resumed: the time goes on, and its problems are found anew.
        let kept = (status == TransferStatus::Failed).then(|| SavedRun {
            run: t.run.clone(),
            ..SavedRun::default()
        });
        drop(t);
        let search = search_text(&job, self.job_dto(&job).device_name.as_deref());
        self.jobs()
            .save_report(job.base.id, &report, &search, kept.as_ref())?;
        let saved = self.change_status(&job, status, error_code)?;
        tracing::info!(
            job = %saved.base.code,
            ?status,
            sent_files = report.sent_files,
            sent_bytes = report.sent_bytes,
            seconds = report.duration_ms / 1000,
            removed = report.removed_originals,
            kept = report.kept_originals,
            "transfer ended"
        );
        Ok(())
    }

    pub(super) fn require(&self, id: uuid::Uuid) -> AppResult<TransferJob> {
        self.jobs()
            .find_by_id(id)?
            .ok_or_else(|| AppError::new(codes::TRANSFER_NOT_FOUND, "No transfer has this id"))
    }
}
