//! What each start of CopyHare leads to: the send sheet, or a copy for the command line.

use super::cli::{Answers, EXIT_CANCELLED, EXIT_FAILED, EXIT_OK, exit_code_for};
use super::launch::{CliRequest, CliTarget};
use super::shell_service::{ShellService, existing, lock, pc_locations};
use crate::dtos::devices::{DeviceDto, LocationDto, LocationKind};
use crate::dtos::shell::{OpenRequestDto, PasteState};
use crate::dtos::transfers::{NewTransferDto, TransferDetailDto, TransferPlanDto};
use crate::enums::transfers::{TransferMode, TransferStatus};
use crate::errors::{AppError, AppResult, codes};
use crate::utilities::common::bytes::{format_rate, format_size};
use std::time::{Duration, Instant};
use uuid::Uuid;

pub const EVENT_OPEN_REQUEST: &str = "shell://open-request";

/// Explorer starts CopyHare once per selected item; starts this close together are one request.
const MERGE_WITHIN: Duration = Duration::from_millis(500);
/// CopyHare may have just started, and finds devices a moment later.
const DEVICE_WAIT: Duration = Duration::from_secs(8);
const LOOK_EVERY: Duration = Duration::from_millis(200);
const PROGRESS_EVERY: Duration = Duration::from_secs(1);
const ISSUES_PRINTED: usize = 20;

/// Paths from Explorer's menu, until no more arrive.
#[derive(Default)]
pub(super) struct Collected {
    mode: Option<TransferMode>,
    paths: Vec<String>,
    last: Option<Instant>,
}

impl ShellService {
    /// Adds what one start brought. True for the first of a group: its caller then runs
    /// [`finish_send`](Self::finish_send) and shows the window.
    pub fn add_send(&self, mode: TransferMode, paths: Vec<String>) -> bool {
        let mut collected = lock(&self.collected);
        let first = collected.last.is_none();
        collected.last = Some(Instant::now());
        // Send and Move at the same moment: the one that removes nothing wins.
        collected.mode = match collected.mode {
            Some(other) if other != mode => Some(TransferMode::Copy),
            _ => Some(mode),
        };
        collected.paths.extend(paths);
        first
    }

    /// Waits for the rest of the selection, then hands all of it to the window as one request.
    pub fn finish_send(&self) {
        let collected = loop {
            let wait = {
                let mut collected = lock(&self.collected);
                let passed = collected.last.map_or(MERGE_WITHIN, |t| t.elapsed());
                match MERGE_WITHIN.checked_sub(passed) {
                    None | Some(Duration::ZERO) => break std::mem::take(&mut *collected),
                    Some(left) => left,
                }
            };
            std::thread::sleep(wait);
        };
        let asked = collected.paths.len();
        let sources = existing(collected.paths);
        *lock(&self.open_request) = Some(OpenRequestDto {
            mode: collected.mode.unwrap_or(TransferMode::Copy),
            missing: asked - sources.len(),
            sources: pc_locations(sources),
            destination: None,
        });
        self.emit(EVENT_OPEN_REQUEST, "added", ());
    }

    /// Ends a paste that waits for an answer; the main window's sheet goes on with its files and target.
    pub fn choose_for_paste(&self, id: Uuid) -> AppResult<()> {
        let paste = self.get_paste(id)?;
        if paste.state != PasteState::NeedsChoice {
            return Err(AppError::validation("This paste asks nothing"));
        }
        *lock(&self.open_request) = Some(OpenRequestDto {
            mode: paste.mode,
            sources: paste.sources,
            missing: 0,
            destination: Some(paste.destination),
        });
        self.close_paste(id);
        self.emit(EVENT_OPEN_REQUEST, "added", ());
        Ok(())
    }

    /// The request waiting for the window; it is handed over once.
    pub fn take_open_request(&self) -> Option<OpenRequestDto> {
        lock(&self.open_request).take()
    }

    /// Runs `copyhare-cli send` and answers it; returns when the copy has ended.
    pub fn run_cli(&self, request: CliRequest) {
        let mut answers = Answers::open(&self.data_dir, request.ticket);
        let exit = self
            .serve_cli(request, &mut answers)
            .unwrap_or_else(|error| {
                answers.say(&error.message);
                exit_code_for(&error)
            });
        answers.finish(exit);
    }

    fn serve_cli(&self, request: CliRequest, answers: &mut Answers) -> AppResult<i32> {
        let sources = existing(request.sources);
        if sources.is_empty() {
            return Err(AppError::new(
                codes::INVALID_ARGUMENTS,
                "None of the files or folders to send exist",
            ));
        }
        let destination = match request.target {
            CliTarget::Drive(path) => {
                self.wait_for_drive(&path, answers);
                LocationDto {
                    kind: LocationKind::Pc,
                    device_id: None,
                    path,
                }
            }
            CliTarget::Device { name, path } => LocationDto {
                kind: LocationKind::Device,
                device_id: Some(self.device_named(&name, answers)?.id),
                path,
            },
        };
        let job = if request.confirmed {
            let plan = self.transfers.plan_transfer(NewTransferDto {
                sources: pc_locations(sources),
                destination,
                mode: Some(TransferMode::Copy),
                policy: Some(request.policy),
                verify_mode: None,
                lanes: None,
                exclude: Vec::new(),
                skip_too_large: None,
                preset_id: None,
            })?;
            refuse_what_cannot_fit(&plan)?;
            self.start_or_join(plan.plan_id)?.id
        } else {
            // The copy window asks what it must, as after a paste.
            let paste = self
                .begin_paste(pc_locations(sources), destination, false, None)?
                .id;
            match self.wait_for_answer(paste, answers)? {
                Some(job) => job,
                None => {
                    answers.say("Cancelled");
                    return Ok(EXIT_CANCELLED);
                }
            }
        };
        self.report_until_done(job, answers)
    }

    /// The drives are listed a moment after the start; a drive that never comes is refused by the plan.
    fn wait_for_drive(&self, path: &str, answers: &mut Answers) {
        let give_up = Instant::now()
            + if cfg!(test) {
                Duration::ZERO
            } else {
                DEVICE_WAIT
            };
        while self.devices.drive_of(path).is_none() && Instant::now() < give_up {
            answers.still_here();
            std::thread::sleep(LOOK_EVERY);
        }
    }

    fn device_named(&self, name: &str, answers: &mut Answers) -> AppResult<DeviceDto> {
        let give_up = Instant::now()
            + if cfg!(test) {
                Duration::ZERO
            } else {
                DEVICE_WAIT
            };
        loop {
            let found = match_device(self.devices.list_devices(), name);
            if found.is_ok() || Instant::now() >= give_up {
                let device = found?;
                self.devices.require_connected(device.id)?;
                return Ok(device);
            }
            answers.still_here();
            std::thread::sleep(LOOK_EVERY);
        }
    }

    /// The transfer the copy window started, or nothing when the user closed it.
    fn wait_for_answer(&self, paste: Uuid, answers: &mut Answers) -> AppResult<Option<Uuid>> {
        let mut told = false;
        loop {
            let Ok(paste) = self.get_paste(paste) else {
                return Ok(None);
            };
            match (paste.state, paste.job) {
                (PasteState::Started, Some(job)) => return Ok(Some(job.id)),
                (PasteState::NeedsChoice, _) if !told => {
                    answers.say("Answer in the CopyHare window.");
                    told = true;
                }
                _ => answers.still_here(),
            }
            std::thread::sleep(LOOK_EVERY);
        }
    }

    fn report_until_done(&self, job: Uuid, answers: &mut Answers) -> AppResult<i32> {
        let mut last = String::new();
        loop {
            let detail = self.transfers.get_transfer(job)?;
            if !detail.job.status.is_active() {
                for line in summary(&detail) {
                    answers.say(line);
                }
                return Ok(match detail.job.status {
                    TransferStatus::Completed => EXIT_OK,
                    TransferStatus::Cancelled => EXIT_CANCELLED,
                    _ => EXIT_FAILED,
                });
            }
            let line = progress_line(&detail);
            if line == last {
                answers.still_here();
            } else {
                answers.say(&line);
                last = line;
            }
            std::thread::sleep(PROGRESS_EVERY);
        }
    }
}

/// By serial, nickname, model, or the name CopyHare shows; only one may match.
fn match_device(devices: Vec<DeviceDto>, name: &str) -> AppResult<DeviceDto> {
    let mut found: Vec<DeviceDto> = devices
        .into_iter()
        .filter(|d| d.kind.is_android())
        .filter(|d| {
            [&d.serial, &d.model, &d.display_name]
                .into_iter()
                .chain(d.nickname.as_ref())
                .any(|n| n.eq_ignore_ascii_case(name))
        })
        .collect();
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => Err(AppError::new(
            codes::CLI_DEVICE_NOT_FOUND,
            format!("No connected device matches \"{name}\""),
        )),
        _ => {
            let serials: Vec<&str> = found.iter().map(|d| d.serial.as_str()).collect();
            Err(AppError::new(
                codes::CLI_DEVICE_NOT_FOUND,
                format!(
                    "Several devices match \"{name}\". Use a serial instead: {}",
                    serials.join(", ")
                ),
            ))
        }
    }
}

/// Without a window there is nobody to ask.
fn refuse_what_cannot_fit(plan: &TransferPlanDto) -> AppResult<()> {
    if plan.shortfall_bytes > 0 {
        return Err(AppError::new(
            codes::NOT_ENOUGH_SPACE,
            format!("{} more space is needed", format_size(plan.shortfall_bytes)),
        ));
    }
    if let Some(file) = plan.too_large_files.first() {
        return Err(AppError::new(
            codes::FILE_TOO_LARGE_FOR_TARGET,
            format!("{file} is too large for this storage"),
        ));
    }
    Ok(())
}

fn progress_line(detail: &TransferDetailDto) -> String {
    let job = &detail.job;
    match (job.status, &detail.progress) {
        (TransferStatus::WaitingForDevice, _) => format!(
            "Waiting for {}: plug it back in",
            job.device_name.as_deref().unwrap_or("the device")
        ),
        (TransferStatus::Paused, _)
            if job.error_code.as_deref() == Some(codes::DEVICE_RETURNED) =>
        {
            "The device is back: resume the copy in CopyHare".into()
        }
        (TransferStatus::Paused, _) => "Paused".into(),
        (TransferStatus::Queued, _) => "Waiting for its turn".into(),
        (TransferStatus::Running, Some(p)) => {
            let percent = (p.sent_bytes * 100).checked_div(p.total_bytes).unwrap_or(0);
            let left = p.eta.map_or(", working out the time".into(), |s| {
                format!(", {}:{:02} left", s / 60, s % 60)
            });
            format!(
                "{percent}%  {}  {} of {} files{left}",
                format_rate(p.current_speed as f64),
                p.sent_files,
                p.total_files
            )
        }
        (TransferStatus::Verifying, _) => "Checking the copies".into(),
        _ => "Getting ready".into(),
    }
}

fn summary(detail: &TransferDetailDto) -> Vec<String> {
    let job = &detail.job;
    let mut lines = vec![match job.status {
        TransferStatus::Completed => "Done, every file checked".into(),
        TransferStatus::CompletedWithIssues => "Done, but some files have problems".into(),
        TransferStatus::Cancelled => "Cancelled".into(),
        _ => format!(
            "Failed: {}",
            job.error_code.as_deref().unwrap_or(codes::INTERNAL_ERROR)
        ),
    }];
    if let Some(report) = &detail.report {
        lines.push(format!(
            "{} files, {} in {} s ({}); {} were already there",
            report.sent_files,
            format_size(report.sent_bytes),
            report.duration_ms / 1000,
            format_rate(report.average_speed as f64),
            report.already_there_files
        ));
        for issue in report.issues.iter().take(ISSUES_PRINTED) {
            lines.push(format!(
                "  {}: {}",
                issue.path,
                issue.code.as_deref().unwrap_or(issue.kind.as_str())
            ));
        }
        let more = report.issues.len().saturating_sub(ISSUES_PRINTED) as u64 + report.more_issues;
        if more > 0 {
            lines.push(format!("  and {more} more"));
        }
    }
    lines
}

impl ShellService {
    /// Whether an app started only for the command line still has work to do.
    pub fn is_needed(&self) -> bool {
        self.is_watching()
            || self
                .transfers
                .get_queue()
                .is_ok_and(|q| q.iter().any(|j| j.status.is_running()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enums::devices::connection::{DeviceKind, DeviceState, LinkSpeed};

    fn device(serial: &str, model: &str, nickname: Option<&str>) -> DeviceDto {
        DeviceDto {
            id: Uuid::now_v7(),
            serial: serial.into(),
            kind: DeviceKind::AndroidDevice,
            state: DeviceState::Connected,
            problem: None,
            model: model.into(),
            brand: "AYN".into(),
            nickname: nickname.map(str::to_string),
            display_name: nickname.map_or_else(|| format!("AYN {model}"), str::to_string),
            link_speed: LinkSpeed::Unknown,
            storage_roots: vec![],
        }
    }

    #[test]
    fn a_device_is_found_by_any_of_its_names_but_only_one() {
        let all = || {
            vec![
                device("A1", "Thor", None),
                device("B2", "Odin", Some("Couch")),
            ]
        };
        for (name, serial) in [
            ("a1", "A1"),
            ("AYN Thor", "A1"),
            ("odin", "B2"),
            ("couch", "B2"),
        ] {
            assert_eq!(match_device(all(), name).unwrap().serial, serial);
        }
        assert_eq!(
            match_device(all(), "Tho").unwrap_err().code,
            codes::CLI_DEVICE_NOT_FOUND
        );
        let twins = vec![device("A1", "Thor", None), device("C3", "Thor", None)];
        let error = match_device(twins, "Thor").unwrap_err();
        assert_eq!(error.code, codes::CLI_DEVICE_NOT_FOUND);
        assert!(error.message.contains("A1, C3"));
        // A drive is not a device.
        let mut drive = device("volume:1", "Thor", None);
        drive.kind = DeviceKind::LocalDrive;
        assert!(match_device(vec![drive], "Thor").is_err());
    }
}
