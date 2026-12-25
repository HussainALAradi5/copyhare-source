//! The steps of a run that depend on where the files come from: the same questions asked to the device in one
//! direction and to the PC in the other (copyhare-docs: core/services/transfers/transfers.md#android-to-pc-phase-06).

use super::transfer_planning::delete_on_device;
use super::transfer_service::TransferService;
use crate::dtos::devices::LocationKind;
use crate::engines::transfers::device_scanner::list_local_targets;
use crate::engines::transfers::move_checker::{
    MoveBatchResult, flush_copies, remove_device_originals, remove_empty_device_folders,
    remove_empty_source_folders, remove_originals,
};
use crate::engines::transfers::pull_lane::create_folders;
use crate::engines::transfers::scanner::list_device_targets;
use crate::engines::transfers::verifier::{
    compare_sizes, hash_compare, hash_compare_local, hash_compare_pulled, list_folders_of,
};
use crate::enums::devices::connection::DeviceKind;
use crate::enums::transfers::{FileIssueKind, TransferDirection, VerifyMode};
use crate::errors::{AppError, AppResult, codes};
use crate::models::transfers::{FileIssue, PlannedFile, TransferPlan};
use crate::transports::disk::{move_to_recycle_bin, to_long_path};
use crate::utilities::common::paths::{quote_for_device_shell, safe_join};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

fn from_device(plan: &TransferPlan) -> bool {
    plan.direction == TransferDirection::DeviceToPc
}

/// Whether the copies are on this PC: from a device, or between drives.
fn to_pc(plan: &TransferPlan) -> bool {
    plan.direction != TransferDirection::PcToDevice
}

fn sources_by_path(files: &[PlannedFile]) -> HashMap<&str, &str> {
    files
        .iter()
        .map(|f| (f.relative.as_str(), f.source.as_str()))
        .collect()
}

fn is_there(source: &str) -> bool {
    std::fs::symlink_metadata(to_long_path(source)).is_ok_and(|m| m.is_file())
}

/// Whether every mismatched file still has its original, so it can be sent again. `handled` are the files a
/// move already checked: on a device their originals are taken as gone.
pub(super) fn all_originals_there(
    direction: TransferDirection,
    files: &[PlannedFile],
    mismatches: &[FileIssue],
    handled: &HashSet<String>,
) -> bool {
    if direction == TransferDirection::DeviceToPc {
        return mismatches.iter().all(|i| !handled.contains(&i.path));
    }
    let sources = sources_by_path(files);
    mismatches
        .iter()
        .all(|i| sources.get(i.path.as_str()).is_some_and(|s| is_there(s)))
}

impl TransferService {
    /// Before the first file: what Replace was confirmed for goes, and on the PC the folders are made.
    pub(super) fn prepare_target(&self, plan: &TransferPlan, first_run: bool) -> AppResult<()> {
        if !to_pc(plan) {
            return if first_run {
                delete_on_device(&self.devices, &plan.serial, &plan.delete_first)
            } else {
                Ok(())
            };
        }
        if first_run && let Some(failure) = move_to_recycle_bin(&plan.delete_first).first() {
            return Err(AppError::new(
                failure.code,
                format!("{} could not be moved to the Recycle Bin", failure.path),
            ));
        }
        create_folders(
            &plan.target_root,
            plan.folders.iter().map(|f| f.relative.as_str()),
        )
    }

    /// A move batch: the files whose copies are good at the destination (by content too in Hash mode).
    pub(super) fn check_batch(
        &self,
        plan: &TransferPlan,
        files: &[PlannedFile],
        verify_mode: VerifyMode,
    ) -> AppResult<Vec<PlannedFile>> {
        let listing = if to_pc(plan) {
            list_local_targets(&plan.target_root, files)
        } else {
            let runner = self.devices.adb_runner();
            list_folders_of(runner, &plan.serial, &plan.target_root, files)?
        };
        let (matched, _) = compare_sizes(files, &listing, &[]);
        if verify_mode != VerifyMode::Hash {
            return Ok(matched);
        }
        let bad = self.different_content(plan, &matched)?;
        Ok(without(&matched, &bad))
    }

    /// Lists the destination again and compares every planned file (sizes, and hashes in Hash mode).
    pub(super) fn verify(
        &self,
        plan: &TransferPlan,
        issues: &[FileIssue],
        checked: &HashSet<String>,
    ) -> AppResult<(Vec<PlannedFile>, Vec<FileIssue>)> {
        if plan.files.is_empty() {
            return Ok((Vec::new(), Vec::new()));
        }
        let listing = if to_pc(plan) {
            list_local_targets(&plan.target_root, &plan.files)
        } else {
            let names: Vec<String> = plan
                .files
                .iter()
                .chain(&plan.already_there)
                .filter_map(|f| f.relative.split('/').next().map(str::to_string))
                .collect::<HashSet<_>>()
                .into_iter()
                .collect();
            let runner = self.devices.adb_runner();
            list_device_targets(runner, &plan.serial, &plan.target_root, &names)?.0
        };
        let (matched, mut mismatches) = compare_sizes(&plan.files, &listing, issues);
        if plan.verify_mode != VerifyMode::Hash {
            return Ok((matched, mismatches));
        }
        let unchecked: Vec<PlannedFile> = matched
            .iter()
            .filter(|f| !checked.contains(&f.relative))
            .cloned()
            .collect();
        let bad = self.different_content(plan, &unchecked)?;
        let matched = without(&matched, &bad);
        mismatches.extend(bad);
        Ok((matched, mismatches))
    }

    fn different_content(
        &self,
        plan: &TransferPlan,
        files: &[PlannedFile],
    ) -> AppResult<Vec<FileIssue>> {
        let runner = self.devices.adb_runner();
        if plan.direction == TransferDirection::DriveToDrive {
            // A renamed file is still itself: there is no original to compare it with.
            let copied: Vec<PlannedFile> = files
                .iter()
                .filter(|f| !plan.way.rename || is_there(&f.source))
                .cloned()
                .collect();
            Ok(hash_compare_local(&plan.target_root, &copied))
        } else if from_device(plan) {
            hash_compare_pulled(
                runner,
                &plan.serial,
                &plan.source_root,
                &plan.target_root,
                files,
            )
        } else {
            hash_compare(runner, &plan.serial, &plan.target_root, files)
        }
    }

    /// Deletes mismatched copies, so the next run sends them again even when the size matched. Never a copy
    /// whose original is gone: it may be the only one left. The caller checked that on a device with
    /// `all_originals_there`.
    pub(super) fn remove_copies(&self, plan: &TransferPlan, mismatches: &[FileIssue]) {
        let sources = sources_by_path(&plan.files);
        for issue in mismatches {
            if !from_device(plan)
                && !sources
                    .get(issue.path.as_str())
                    .is_some_and(|s| is_there(s))
            {
                tracing::error!(path = %issue.path, "copy kept: its original is gone");
                continue;
            }
            if to_pc(plan) {
                if let Ok(path) = safe_join(&to_long_path(&plan.target_root), &issue.path) {
                    let _ = std::fs::remove_file(path);
                }
                continue;
            }
            let path = format!("{}/{}", plan.target_root.trim_end_matches('/'), issue.path);
            if let Ok(quoted) = quote_for_device_shell(&path) {
                let _ = self
                    .devices
                    .adb_runner()
                    .shell_status(&plan.serial, &format!("rm -f {quoted}"));
            }
        }
    }

    /// Removes the originals of files whose copies were checked.
    pub(super) fn remove_checked(
        &self,
        plan: &TransferPlan,
        checked: &[PlannedFile],
    ) -> AppResult<MoveBatchResult> {
        if checked.is_empty() {
            return Ok(MoveBatchResult::default());
        }
        if plan.direction == TransferDirection::DriveToDrive {
            // Renamed files left their folder already.
            let (left, renamed): (Vec<_>, Vec<_>) = checked
                .iter()
                .cloned()
                .partition(|f| !plan.way.rename || is_there(&f.source));
            let (own, mut aliases) = split_aliases(&plan.target_root, left);
            let (safe, unsafe_yet) = flush_copies(&plan.target_root, &own);
            self.require_ends(plan)?;
            let mut result = remove_originals(&safe);
            // An original on a drive that just left was not removed: it is still to be done.
            self.require_ends(plan)?;
            result.removed += renamed.len() as u64;
            result.issues.extend(unsafe_yet);
            result.issues.append(&mut aliases);
            return Ok(result);
        }
        if from_device(plan) {
            let (safe, unsafe_yet) = flush_copies(&plan.target_root, checked);
            self.require_ends(plan)?;
            let mut result = remove_device_originals(
                self.devices.adb_runner(),
                &plan.serial,
                &plan.source_root,
                &safe,
            )?;
            result.issues.extend(unsafe_yet);
            Ok(result)
        } else {
            Ok(remove_originals(checked))
        }
    }

    /// Every drive the plan uses is still there.
    fn require_ends(&self, plan: &TransferPlan) -> AppResult<()> {
        let there = std::iter::once(&plan.destination)
            .chain(&plan.sources)
            .filter(|end| end.kind != LocationKind::Device)
            .filter_map(|end| end.device_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .all(|id| self.devices.require_drive(id).is_ok());
        if there {
            return Ok(());
        }
        Err(AppError::new(codes::SOURCE_MISSING, "A drive is gone"))
    }

    /// Writes the copies on a drive that can be pulled out to it for good, so "Completed" means it may go.
    pub(super) fn settle_target(&self, plan: &TransferPlan) -> AppResult<()> {
        let removable = plan
            .destination
            .device_id
            .and_then(|id| self.devices.require_connected(id).ok())
            .is_some_and(|drive| drive.kind == DeviceKind::RemovableDrive);
        if !to_pc(plan) || !removable || plan.files.is_empty() {
            return Ok(());
        }
        let (_, unsafe_yet) = flush_copies(&plan.target_root, &plan.files);
        self.require_ends(plan)?;
        if !unsafe_yet.is_empty() {
            tracing::warn!(count = unsafe_yet.len(), "copies not flushed to the drive");
        }
        Ok(())
    }

    pub(super) fn remove_empty_folders(&self, plan: &TransferPlan) -> u64 {
        if !from_device(plan) {
            return remove_empty_source_folders(&plan.folders);
        }
        remove_empty_device_folders(self.devices.adb_runner(), &plan.serial, &plan.folders)
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "empty folders stay on the device");
                0
            })
    }
}

fn without(files: &[PlannedFile], bad: &[FileIssue]) -> Vec<PlannedFile> {
    let bad: HashSet<&str> = bad.iter().map(|i| i.path.as_str()).collect();
    files
        .iter()
        .filter(|f| !bad.contains(f.relative.as_str()))
        .cloned()
        .collect()
}

/// Takes out files whose copy is the original itself, reached through a link in the target: removing one
/// would remove both.
fn split_aliases(target_root: &str, files: Vec<PlannedFile>) -> (Vec<PlannedFile>, Vec<FileIssue>) {
    let root = to_long_path(target_root);
    let mut known: HashMap<(PathBuf, PathBuf), bool> = HashMap::new();
    let (own, aliases): (Vec<_>, Vec<_>) = files.into_iter().partition(|file| {
        let source = to_long_path(&file.source);
        let (Ok(copy), Some(from)) = (safe_join(&root, &file.relative), source.parent()) else {
            return false;
        };
        let Some(to) = copy.parent() else {
            return false;
        };
        let same_folder = *known
            .entry((from.to_path_buf(), to.to_path_buf()))
            .or_insert_with(|| {
                // Not readable counts as the same: the original then stays.
                match (std::fs::canonicalize(from), std::fs::canonicalize(to)) {
                    (Ok(from), Ok(to)) => from == to,
                    _ => true,
                }
            });
        !same_folder
    });
    let issues = aliases
        .iter()
        .map(|file| {
            FileIssue::new(
                &file.relative,
                FileIssueKind::OriginalNotRemoved,
                Some(codes::ORIGINAL_NOT_REMOVED),
            )
        })
        .collect();
    (own, issues)
}

/// The code for a Replace that cannot be undone on the PC.
pub(super) fn no_recycle_bin() -> AppError {
    AppError::new(
        codes::VALIDATION_FAILED,
        "This drive has no Recycle Bin: choose Resume or Keep both instead of Replace",
    )
}
