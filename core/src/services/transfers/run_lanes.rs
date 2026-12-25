//! The lanes of one run, and the progress they show (copyhare-docs: core/services/transfers/transfers.md).

use super::run_totals::Totals;
use super::transfer_service::{EVENT_TRANSFER_PROGRESS, RunHandle, TransferService, lock};
use crate::constants::transfers::{
    COUNTERS_SAVE_INTERVAL, PROGRESS_INTERVAL, RUN_SAVE_INTERVAL, SILENT_ANSWER_TIME,
};
use crate::dtos::transfers::{LaneProgressDto, TransferProgressDto};
use crate::engines::transfers::bottleneck_detector::BottleneckDetector;
use crate::engines::transfers::lane_runner::{
    LaneContext, LaneCounters, LaneResult, LaneState, is_stop, run_push_lane,
};
use crate::engines::transfers::lane_work::LaneTeam;
use crate::engines::transfers::local_copier::run_copy_lane;
use crate::engines::transfers::pull_lane::run_pull_lane;
use crate::engines::transfers::silence::Silence;
use crate::engines::transfers::time_left::TimeLeft;
use crate::enums::transfers::{Bottleneck, TransferDirection, TransferMode};
use crate::errors::{AppError, AppResult, codes};
use crate::models::transfers::{PlannedFile, SpeedSample, TransferJob, TransferPlan};
use crate::utilities::common::bytes::RateMeter;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Waits until every lane ended or `ended` says so; true when no byte moves and `answers` stays false. A lane
/// that checks files sends nothing, so only sending ones count as silent.
fn watch_silence(
    counters: &[LaneCounters],
    ended: &dyn Fn() -> bool,
    answers: impl Fn() -> bool,
) -> bool {
    let mut silence = Silence::new(Instant::now());
    while !ended() {
        std::thread::sleep(PROGRESS_INTERVAL);
        let bytes = counters
            .iter()
            .map(|c| c.sent_bytes.load(Ordering::Relaxed))
            .sum();
        let sending = counters.iter().any(|c| c.state() == LaneState::Sending);
        if silence.should_ask(bytes, Instant::now()) && sending {
            let answered = answers();
            if silence.is_lost(answered, Instant::now()) && !ended() {
                return true;
            }
        }
    }
    false
}

impl TransferService {
    /// Runs every lane at once and reports progress until they end.
    pub(super) fn run_lanes(
        &self,
        job: &mut TransferJob,
        plan: &TransferPlan,
        handle: &RunHandle,
        totals: &Mutex<Totals>,
    ) -> Vec<LaneResult> {
        let abort = AtomicBool::new(false);
        let counters: Vec<LaneCounters> = plan.lanes.iter().map(LaneCounters::for_lane).collect();
        // A move checks its files batch by batch, so its lanes keep what they were given.
        let team = LaneTeam::new(&plan.lanes, &counters, plan.mode == TransferMode::Copy);
        let lost = AtomicBool::new(false);
        let link = self
            .devices
            .require_connected(plan.device_id)
            .ok()
            .map(|d| format!("{:?}", d.link_speed));
        let runner = self.devices.adb_runner();
        let base_sent_bytes = job.counters.sent_bytes;
        let base_sent_files = job.counters.sent_files;
        let lane_done = AtomicU64::new(0);
        let to_send = plan.total_bytes();
        let share = self.join_gate(job);
        let mut results: Vec<LaneResult> = std::thread::scope(|scope| {
            let workers: Vec<_> = plan
                .lanes
                .iter()
                .zip(&counters)
                .map(|(lane, lane_counters)| {
                    let (abort, share, team) = (&abort, &share, &team);
                    let (lane_done, code) = (&lane_done, &job.base.code);
                    let lane_started = Instant::now();
                    scope.spawn(move || {
                        let context = LaneContext {
                            runner,
                            serial: &plan.serial,
                            source_root: &plan.source_root,
                            target_root: &plan.target_root,
                            folders: if lane.index == 0 { &plan.folders } else { &[] },
                            cancel: abort,
                            pause: &handle.pause,
                            counters: lane_counters,
                            share,
                        };
                        let verify_mode = plan.verify_mode;
                        let mut on_batch = |files: &[PlannedFile], known: bool| -> AppResult<()> {
                            if plan.mode != TransferMode::Move || !known {
                                return Ok(());
                            }
                            let checked = self.check_batch(plan, files, verify_mode)?;
                            self.move_checked(plan, &checked, totals)
                        };
                        let (files, ends) = (&lane.files, &lane.batch_ends);
                        let result = match plan.direction {
                            TransferDirection::DeviceToPc => {
                                run_pull_lane(&context, files, ends, &mut on_batch)
                            }
                            TransferDirection::PcToDevice => {
                                run_push_lane(&context, lane, team, &mut on_batch)
                            }
                            TransferDirection::DriveToDrive => {
                                run_copy_lane(&context, files, ends, plan.way, &mut on_batch)
                            }
                        };
                        if result.error.as_ref().is_some_and(|e| !is_stop(e)) {
                            abort.store(true, Ordering::Relaxed);
                        }
                        tracing::info!(
                            job = %code,
                            lane = lane.index,
                            seconds = lane_started.elapsed().as_secs(),
                            files = lane_counters.sent_files.load(Ordering::Relaxed),
                            bytes = lane_counters.sent_bytes.load(Ordering::Relaxed),
                            "lane ended"
                        );
                        lane_done.fetch_add(1, Ordering::Relaxed);
                        result
                    })
                })
                .collect();

            if plan.direction != TransferDirection::DriveToDrive {
                let (counters, abort, lost) = (&counters, &abort, &lost);
                let (lane_done, lanes) = (&lane_done, workers.len());
                scope.spawn(move || {
                    let ended = || {
                        abort.load(Ordering::Relaxed)
                            || lane_done.load(Ordering::Relaxed) as usize >= lanes
                    };
                    if watch_silence(counters, &ended, || {
                        runner.answers(&plan.serial, SILENT_ANSWER_TIME)
                    }) {
                        tracing::warn!("the device stopped answering; its streams are ended");
                        lost.store(true, Ordering::Relaxed);
                        abort.store(true, Ordering::Relaxed);
                    }
                });
            }

            let started = Instant::now();
            let mut meter = RateMeter::new(started);
            let past = self
                .jobs()
                .find_past_copies(&plan.serial, plan.direction)
                .unwrap_or_default();
            let mut time_left = TimeLeft::new(plan.files.len() as u64, to_send, &past, started);
            let mut detector = BottleneckDetector::new();
            let (mut last_bytes, mut last_files) = (0u64, 0u64);
            let mut last_save = Instant::now();
            let mut last_run_save = Instant::now();
            let mut last_tick = started;
            loop {
                let finished = lane_done.load(Ordering::Relaxed) as usize >= workers.len();
                if handle.cancel.load(Ordering::Relaxed) || handle.pause_now.load(Ordering::Relaxed)
                {
                    abort.store(true, Ordering::Relaxed);
                }
                let now = Instant::now();
                let bytes: u64 = counters
                    .iter()
                    .map(|c| c.sent_bytes.load(Ordering::Relaxed))
                    .sum();
                let files: u64 = counters
                    .iter()
                    .map(|c| c.sent_files.load(Ordering::Relaxed))
                    .sum();
                let new_bytes = bytes - last_bytes.min(bytes);
                let new_files = files - last_files.min(files);
                let rate = meter.add(new_bytes, new_files, now);
                let seconds_left = time_left.add(new_files, new_bytes, now);
                (last_bytes, last_files) = (bytes, files);
                for lane in &counters {
                    let (read, write) = lane.take_waits();
                    detector.record(read, write, now);
                }
                let speed = rate.current_bytes_per_second as u64;
                let bottleneck = detector.detect(plan.direction, link.as_deref(), speed);
                handle
                    .bytes_left
                    .store(to_send.saturating_sub(bytes), Ordering::Relaxed);
                job.counters.sent_bytes = base_sent_bytes + bytes;
                job.counters.sent_files = base_sent_files + files;
                {
                    let mut t = lock(totals);
                    // Whole milliseconds; the rest counts in the next round.
                    let tick =
                        Duration::from_millis(now.duration_since(last_tick).as_millis() as u64);
                    last_tick += tick;
                    t.run.run_ms += tick.as_millis() as u64;
                    t.run.limits.add(bottleneck, tick);
                    let sample = SpeedSample {
                        second: t.run.run_ms / 1000,
                        bytes_per_second: speed,
                        files_per_second: rate.files_per_second,
                        bottleneck,
                    };
                    if t.run.record(sample) {
                        lock(&handle.samples).clone_from(&t.run.samples);
                    }
                    job.counters.removed_originals = t.removed_originals;
                    job.counters.kept_originals = t.kept_originals;
                }
                let mut progress = self.progress(
                    job,
                    plan,
                    &counters,
                    rate.current_bytes_per_second,
                    rate.average_bytes_per_second,
                    rate.files_per_second,
                    seconds_left,
                    bottleneck,
                );
                progress.pausing = handle.is_pausing();
                progress.photo_mode = handle.photo_mode.load(Ordering::Relaxed);
                progress.sample = lock(&handle.samples).last().copied();
                let left: u64 = counters
                    .iter()
                    .map(|c| c.big_left.load(Ordering::Relaxed))
                    .sum();
                // The other lanes have ended by then, so the whole speed goes to these files.
                progress.pause_seconds =
                    (progress.pausing && left > 0 && speed > 0).then(|| left.div_ceil(speed));
                lock(&self.live).insert(job.base.id, progress.clone());
                self.emit(EVENT_TRANSFER_PROGRESS, "progress", progress);
                if now.duration_since(last_save) >= COUNTERS_SAVE_INTERVAL {
                    last_save = now;
                    self.save_counters(job);
                }
                if now.duration_since(last_run_save) >= RUN_SAVE_INTERVAL {
                    last_run_save = now;
                    let saved = lock(totals).to_saved();
                    self.save_run(job.base.id, &saved);
                }
                if finished {
                    break;
                }
                std::thread::sleep(PROGRESS_INTERVAL);
            }
            workers
                .into_iter()
                .map(|w| {
                    w.join().unwrap_or_else(|_| LaneResult {
                        error: Some(AppError::internal("A lane stopped unexpectedly")),
                        ..LaneResult::default()
                    })
                })
                .collect()
        });
        if lost.load(Ordering::Relaxed) {
            results.push(LaneResult {
                error: Some(AppError::new(
                    codes::DEVICE_NOT_ANSWERING,
                    "The device stopped answering",
                )),
                ..LaneResult::default()
            });
        }
        results
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn progress(
        &self,
        job: &TransferJob,
        plan: &TransferPlan,
        counters: &[LaneCounters],
        current: f64,
        average: f64,
        files_per_second: f64,
        eta: Option<u64>,
        bottleneck: Bottleneck,
    ) -> TransferProgressDto {
        let c = &job.counters;
        let current_item = counters
            .iter()
            .find(|l| l.state() == LaneState::Sending)
            .and_then(|l| l.current.lock().ok().map(|s| s.clone()))
            .filter(|s| !s.is_empty());
        TransferProgressDto {
            id: job.base.id,
            status: job.status,
            mode: job.mode,
            scanned_files: plan.scanned_files,
            sent_bytes: (c.already_there_bytes + c.sent_bytes).min(c.total_bytes),
            total_bytes: c.total_bytes,
            sent_files: (c.already_there_files + c.sent_files).min(c.total_files),
            total_files: c.total_files,
            already_there_files: c.already_there_files,
            already_there_bytes: c.already_there_bytes,
            current_speed: current as u64,
            average_speed: average as u64,
            files_per_second,
            eta,
            current_item,
            removed_originals: c.removed_originals,
            kept_originals: c.kept_originals,
            pausing: false,
            photo_mode: false,
            pause_seconds: None,
            sample: None,
            error_code: job.error_code.clone(),
            bottleneck,
            lanes: counters
                .iter()
                .enumerate()
                .map(|(index, l)| LaneProgressDto {
                    index,
                    sent_bytes: l.sent_bytes.load(Ordering::Relaxed),
                    bytes: l.bytes.load(Ordering::Relaxed),
                    sent_files: l.sent_files.load(Ordering::Relaxed),
                    files: l.files.load(Ordering::Relaxed),
                    state: l.state().word(),
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_silent_device_ends_the_run_and_a_checking_lane_does_not() {
        let counters = [LaneCounters::default()];
        let started = Instant::now();
        let over = || started.elapsed() > Duration::from_secs(9);
        counters[0].set_state(LaneState::Checking);
        std::thread::scope(|scope| {
            let checking = scope.spawn(|| watch_silence(&counters, &over, || false));
            let sending = [LaneCounters::default()];
            sending[0].set_state(LaneState::Sending);
            assert!(watch_silence(&sending, &|| false, || false));
            assert!(!checking.join().unwrap());
        });
    }
}
