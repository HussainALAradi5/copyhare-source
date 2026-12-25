//! A report as a file: Markdown to read, JSON for programs (copyhare-docs: core/services/history/history.md#savereportfile).

use crate::constants::history::REPORT_FILE_ISSUES_MAX;
use crate::dtos::devices::LocationDto;
use crate::dtos::transfers::TransferJobDto;
use crate::enums::transfers::{Bottleneck, FileIssueKind, TransferMode, TransferStatus};
use crate::errors::{AppError, AppResult};
use crate::models::transfers::{FileIssue, TransferReport};
use crate::utilities::common::bytes::{format_rate, format_size};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;
use uuid::Uuid;

/// So Notepad and older programs show every language right.
const UTF8_MARK: &str = "\u{feff}";

pub fn to_json(job: &TransferJobDto, report: &TransferReport) -> AppResult<String> {
    let value = serde_json::json!({ "transfer": job, "report": report });
    serde_json::to_string_pretty(&value).map_err(|e| AppError::internal(e.to_string()))
}

pub fn to_markdown(job: &TransferJobDto, report: &TransferReport) -> String {
    let mut text = format!("{UTF8_MARK}# {} {}\n\n", mode_word(job.mode), job.code);
    let mut rows: Vec<(&str, String)> = vec![
        ("Result", status_words(report.status).into()),
        ("From", places(&job.sources)),
        ("To", code(&job.destination.path)),
    ];
    if let Some(name) = &job.device_name {
        rows.push(("Device", cell(name)));
    }
    if let Some(at) = &job.finished_at {
        rows.push((
            "Ended",
            at.chars().take(16).collect::<String>().replace('T', " ") + " UTC",
        ));
    }
    rows.push((
        "Sent",
        format!(
            "{} files, {}",
            report.sent_files,
            format_size(report.sent_bytes)
        ),
    ));
    let mut count = |name, number: u64| {
        if number > 0 {
            rows.push((name, number.to_string()));
        }
    };
    count("Already there", report.already_there_files);
    count("Skipped files", report.skipped_files);
    count("Failed files", report.failed_files);
    if report.mode == TransferMode::Move {
        rows.push(("Originals removed", report.removed_originals.to_string()));
        rows.push(("Originals kept", report.kept_originals.to_string()));
    }
    rows.push(("Time", duration(report.duration_ms / 1000)));
    rows.push(("Average speed", format_rate(report.average_speed as f64)));
    rows.push(("Fastest", format_rate(report.peak_speed as f64)));
    rows.push((
        "Files per second",
        format!("{:.1}", report.files_per_second),
    ));
    if let Some(limit) = limit_words(report.bottleneck) {
        rows.push(("What the limit was", limit.into()));
    }
    text.push_str("| | |\n| --- | --- |\n");
    for (name, value) in rows {
        let _ = writeln!(text, "| {name} | {value} |");
    }
    if !report.issues.is_empty() {
        text.push_str("\n## Problems\n\n| File | What happened |\n| --- | --- |\n");
        for issue in report.issues.iter().take(REPORT_FILE_ISSUES_MAX) {
            let _ = writeln!(text, "| {} | {} |", code(&issue.path), issue_words(issue));
        }
        let shown = report.issues.len().min(REPORT_FILE_ISSUES_MAX);
        let more = (report.issues.len() - shown) as u64 + report.more_issues;
        if more > 0 {
            let _ = writeln!(text, "\nAnd {more} more.");
        }
    }
    text
}

/// Writes beside the target and renames, so a failure never leaves half a report or loses the old one.
pub fn write(target: &Path, text: &str) -> std::io::Result<()> {
    let part = target.with_extension(format!("{}.hdpart", Uuid::now_v7()));
    let written = std::fs::File::create_new(&part).and_then(|mut file| {
        file.write_all(text.as_bytes())?;
        file.sync_all()
    });
    let result = written.and_then(|()| std::fs::rename(&part, target));
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

fn mode_word(mode: TransferMode) -> &'static str {
    match mode {
        TransferMode::Copy => "Copy",
        TransferMode::Move => "Move",
    }
}

fn status_words(status: TransferStatus) -> &'static str {
    match status {
        TransferStatus::Completed => "Finished",
        TransferStatus::CompletedWithIssues => "Finished with problems",
        TransferStatus::Cancelled => "Cancelled",
        _ => "Failed",
    }
}

fn limit_words(limit: Bottleneck) -> Option<&'static str> {
    match limit {
        Bottleneck::Link => Some("The cable"),
        Bottleneck::DeviceStorage => Some("The device's storage"),
        Bottleneck::PcReads => Some("The PC, while reading"),
        Bottleneck::PcWrites => Some("The PC, while writing"),
        Bottleneck::None => None,
    }
}

fn issue_words(issue: &FileIssue) -> String {
    if let (FileIssueKind::Renamed, Some(name)) = (issue.kind, &issue.new_name) {
        return format!("Now {}", code(name));
    }
    match issue.kind {
        FileIssueKind::Locked => "Skipped: another program had it open",
        FileIssueKind::Changed => "Skipped: it changed while it was sent",
        FileIssueKind::AccessDenied => "Skipped: no access",
        FileIssueKind::TooLarge => "Skipped: too large for the destination",
        FileIssueKind::SkippedLink => "Skipped: a link",
        FileIssueKind::SkippedHidden => "Skipped: hidden",
        FileIssueKind::Renamed => "Renamed",
        FileIssueKind::Mismatch => "The copy differs from the original",
        FileIssueKind::OriginalChanged => "Original kept: it changed",
        FileIssueKind::OriginalNotRemoved => "Original kept: it could not be removed",
    }
    .into()
}

fn places(sources: &[LocationDto]) -> String {
    let paths: Vec<String> = sources.iter().map(|s| code(&s.path)).collect();
    paths.join("<br>")
}

/// File names may hold anything: nothing in them may end the cell or start markup.
fn cell(text: &str) -> String {
    text.replace(['\r', '\n'], " ").replace('|', "\\|")
}

fn code(text: &str) -> String {
    format!("`{}`", cell(text).replace('`', "'"))
}

fn duration(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match (h, m) {
        (0, 0) => format!("{s} s"),
        (0, _) => format!("{m} min {s} s"),
        _ => format!("{h} h {m} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_name_cannot_break_the_table() {
        assert_eq!(code("a|b`c\nd"), "`a\\|b'c d`");
    }

    #[test]
    fn a_failed_write_keeps_the_old_file_and_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("a.md");
        write(&target, "one").unwrap();
        write(&target, "two").unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "two");
        // A folder in the way: the rename fails.
        let folder = dir.path().join("b.md");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("x"), "x").unwrap();
        assert!(write(&folder, "three").is_err());
        assert!(write(&dir.path().join("gone/c.md"), "four").is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn durations_read_well() {
        assert_eq!(duration(40), "40 s");
        assert_eq!(duration(738), "12 min 18 s");
        assert_eq!(duration(7_500), "2 h 5 min");
    }
}
