//! What builds up over every run of a transfer, for its report.

use crate::constants::transfers::REPORT_ISSUES_MAX;
use crate::engines::transfers::move_checker::MoveBatchResult;
use crate::enums::transfers::{FileIssueKind, TransferMode};
use crate::errors::codes;
use crate::models::transfers::{
    FileIssue, PlannedFile, RunSoFar, SavedRun, TransferCounters, TransferJob,
};
use std::collections::HashSet;

/// After a break, files that were on their way did not arrive and are sent again: what is still to send
/// cannot count as sent. `there` is what the destination has now (files, bytes): after a crash the saved
/// count can miss the last files that arrived.
pub(super) fn count_arrived(
    counters: &mut TransferCounters,
    files_left: u64,
    bytes_left: u64,
    there: (u64, u64),
) {
    let arrived =
        |total: u64, already: u64, left: u64| total.saturating_sub(already).saturating_sub(left);
    counters.sent_files = counters
        .sent_files
        .max(there.0.saturating_sub(counters.already_there_files))
        .min(arrived(
            counters.total_files,
            counters.already_there_files,
            files_left,
        ));
    counters.sent_bytes = counters
        .sent_bytes
        .max(there.1.saturating_sub(counters.already_there_bytes))
        .min(arrived(
            counters.total_bytes,
            counters.already_there_bytes,
            bytes_left,
        ));
}

/// What builds up over every run of a job, for the report.
#[derive(Default)]
pub(super) struct Totals {
    pub(super) issues: Vec<FileIssue>,
    pub(super) more_issues: u64,
    pub(super) removed_originals: u64,
    pub(super) kept_originals: u64,
    pub(super) removed_folders: u64,
    /// Relative paths whose originals were removed or deliberately kept.
    pub(super) handled: HashSet<String>,
    pub(super) run: RunSoFar,
}

impl Totals {
    /// What a job had counted when the app ended. The counters are saved more often than the rest.
    pub(super) fn from_saved(job: &TransferJob, saved: SavedRun) -> Self {
        // In a move, files whose originals were kept for a reason are left alone, as after a pause.
        let kept = saved.issues.iter().filter(|issue| {
            job.mode == TransferMode::Move
                && matches!(
                    issue.kind,
                    FileIssueKind::Mismatch
                        | FileIssueKind::OriginalChanged
                        | FileIssueKind::OriginalNotRemoved
                )
        });
        Self {
            handled: kept.map(|issue| issue.path.clone()).collect(),
            issues: saved.issues,
            more_issues: saved.more_issues,
            removed_originals: job.counters.removed_originals,
            kept_originals: job.counters.kept_originals,
            removed_folders: saved.removed_folders,
            run: saved.run,
        }
    }

    pub(super) fn to_saved(&self) -> SavedRun {
        SavedRun {
            run: self.run.clone(),
            issues: self.issues.clone(),
            more_issues: self.more_issues,
            removed_folders: self.removed_folders,
        }
    }

    pub(super) fn add_issues(&mut self, issues: impl IntoIterator<Item = FileIssue>) {
        for issue in issues {
            if self.issues.len() < REPORT_ISSUES_MAX {
                self.issues.push(issue);
            } else {
                self.more_issues += 1;
            }
        }
    }

    /// Files on the device under the same name, size, and time whose content differs: neither side is
    /// touched, and the report names them once.
    pub(super) fn keep_different(&mut self, there: &[PlannedFile], same: &[PlannedFile]) {
        let same: HashSet<&str> = same.iter().map(|f| f.relative.as_str()).collect();
        let different: Vec<String> = there
            .iter()
            .filter(|f| !same.contains(f.relative.as_str()) && !self.handled.contains(&f.relative))
            .map(|f| f.relative.clone())
            .collect();
        self.kept_originals += different.len() as u64;
        self.add_issues(
            different.iter().map(|path| {
                FileIssue::new(path, FileIssueKind::Mismatch, Some(codes::VERIFY_FAILED))
            }),
        );
        self.handled.extend(different);
    }

    /// The files whose originals were not dealt with yet.
    pub(super) fn fresh(&self, checked: &[PlannedFile]) -> Vec<PlannedFile> {
        checked
            .iter()
            .filter(|f| !self.handled.contains(&f.relative))
            .cloned()
            .collect()
    }

    pub(super) fn add_move(&mut self, moved: Vec<PlannedFile>, result: MoveBatchResult) {
        self.handled.extend(moved.into_iter().map(|f| f.relative));
        self.removed_originals += result.removed;
        self.kept_originals += result.issues.len() as u64;
        self.add_issues(result.issues);
    }
}

#[cfg(test)]
mod tests {
    use super::super::transfer_sides::all_originals_there;
    use super::*;
    use crate::enums::transfers::TransferDirection;

    #[test]
    fn files_lost_in_a_break_do_not_count_as_sent() {
        let mut counters = TransferCounters {
            total_files: 100,
            total_bytes: 1_000,
            already_there_files: 10,
            already_there_bytes: 100,
            sent_files: 50,
            sent_bytes: 505,
            ..TransferCounters::default()
        };
        // 45 of the 50 arrived, so 45 are still to send.
        count_arrived(&mut counters, 45, 450, (0, 0));
        assert_eq!((counters.sent_files, counters.sent_bytes), (45, 450));
        // Files that changed or vanished on the PC never raise the count.
        count_arrived(&mut counters, 0, 0, (55, 550));
        assert_eq!((counters.sent_files, counters.sent_bytes), (45, 450));
        // A crash came before the last three files were counted: they are at the destination.
        count_arrived(&mut counters, 42, 420, (58, 580));
        assert_eq!((counters.sent_files, counters.sent_bytes), (48, 480));
    }

    #[test]
    fn a_different_copy_already_there_keeps_its_original() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str| {
            let source = dir.path().join(name);
            std::fs::write(&source, b"1").unwrap();
            let modified = crate::engines::transfers::scanner::seconds(&source.metadata().unwrap());
            PlannedFile {
                relative: format!("G/{name}"),
                source: source.to_string_lossy().into_owned(),
                size: 1,
                modified,
            }
        };
        let there = [file("same.bin"), file("different.bin")];
        let mut totals = Totals::default();
        for _ in 0..2 {
            // A second run finds the same file again and does not count it twice.
            totals.keep_different(&there, &there[..1]);
            let fresh = totals.fresh(&there[..1]);
            let result = crate::engines::transfers::move_checker::remove_originals(&fresh);
            totals.add_move(fresh, result);
        }
        assert!(!dir.path().join("same.bin").exists());
        assert!(dir.path().join("different.bin").exists());
        assert_eq!((totals.removed_originals, totals.kept_originals), (1, 1));
        assert_eq!(totals.issues.len(), 1);
        assert_eq!(totals.issues[0].path, "G/different.bin");
    }

    #[test]
    fn a_copy_is_only_replaceable_while_its_original_exists() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str| PlannedFile {
            relative: format!("G/{name}"),
            source: dir.path().join(name).to_string_lossy().into_owned(),
            size: 1,
            modified: 0,
        };
        std::fs::write(dir.path().join("here.bin"), b"1").unwrap();
        let files = [file("here.bin"), file("moved.bin")];
        let mismatch =
            |path: &str| FileIssue::new(path, FileIssueKind::Mismatch, Some(codes::VERIFY_FAILED));
        let back = |files: &[PlannedFile], mismatches: &[FileIssue]| {
            all_originals_there(
                TransferDirection::PcToDevice,
                files,
                mismatches,
                &HashSet::new(),
            )
        };
        assert!(back(&files, &[mismatch("G/here.bin")]));
        assert!(!back(
            &files,
            &[mismatch("G/here.bin"), mismatch("G/moved.bin")]
        ));
        assert!(!back(&files, &[mismatch("G/unknown.bin")]));
    }
}
