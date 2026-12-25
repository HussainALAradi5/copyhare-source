//! Removes originals of a move once their copies are checked (copyhare-docs: core/engines/transfers/move-checker.md,
//! decision 0014).

use super::pull_lane::entry_path;
use super::scanner::seconds;
use super::verifier::{chunked, list_folders_of};
use crate::constants::devices::ADB_LONG_COMMAND_TIMEOUT;
use crate::enums::transfers::FileIssueKind;
use crate::errors::{AppResult, codes};
use crate::models::transfers::{DestinationListing, FileIssue, PlannedFile, PlannedFolder};
use crate::transports::adb::AdbRunner;
use crate::transports::disk::{flush_drive, to_long_path};
use crate::utilities::common::paths::{quote_for_device_shell, safe_join};

/// Flushing waits for the disk, so several files go at once.
const FLUSH_THREADS: usize = 8;

#[derive(Debug, Default, PartialEq)]
pub struct MoveBatchResult {
    pub removed: u64,
    pub issues: Vec<FileIssue>,
}

/// Deletes each checked original for good, unless it changed since the scan or cannot be removed.
/// The read-only attribute is never cleared: such originals stay and are listed.
pub fn remove_originals(checked: &[PlannedFile]) -> MoveBatchResult {
    let mut result = MoveBatchResult::default();
    for file in checked {
        let path = to_long_path(&file.source);
        let kept = |code| {
            FileIssue::new(
                &file.relative,
                FileIssueKind::OriginalNotRemoved,
                Some(code),
            )
        };
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.len() != file.size || seconds(&meta) != file.modified => {
                result.issues.push(FileIssue::new(
                    &file.relative,
                    FileIssueKind::OriginalChanged,
                    Some(codes::ORIGINAL_CHANGED),
                ));
            }
            Ok(meta) if meta.permissions().readonly() => {
                result.issues.push(kept(codes::ORIGINAL_NOT_REMOVED));
            }
            Ok(_) => match std::fs::remove_file(&path) {
                Ok(()) => result.removed += 1,
                Err(_) => result.issues.push(kept(codes::ORIGINAL_NOT_REMOVED)),
            },
            // Already gone: nothing to remove and nothing kept.
            Err(_) => {}
        }
    }
    result
}

/// The same on a device: looks at each original once more, removes the unchanged ones, and looks again,
/// because the device's answer to `rm` does not say which files stayed.
pub fn remove_device_originals(
    runner: &AdbRunner,
    serial: &str,
    source_root: &str,
    checked: &[PlannedFile],
) -> AppResult<MoveBatchResult> {
    if checked.is_empty() {
        return Ok(MoveBatchResult::default());
    }
    let on_device: Vec<PlannedFile> = checked
        .iter()
        .map(|f| PlannedFile {
            relative: entry_path(&f.source, source_root).to_string(),
            ..f.clone()
        })
        .collect();
    let now = list_folders_of(runner, serial, source_root, &on_device)?;
    let unchanged: Vec<String> = on_device
        .iter()
        .filter(|f| is_unchanged(f, &now) == Some(true))
        .map(|f| quote_for_device_shell(&format!("./{}", f.relative)))
        .collect::<AppResult<_>>()?;
    let root = quote_for_device_shell(source_root)?;
    for command in chunked(
        &format!("cd {root} && rm -f"),
        unchanged.into_iter(),
        " 2>/dev/null",
    ) {
        runner.shell_status_within(serial, &command, ADB_LONG_COMMAND_TIMEOUT)?;
    }
    let left = list_folders_of(runner, serial, source_root, &on_device)?;
    Ok(sum_up(checked, &on_device, &now, &left))
}

/// Puts the copies on the PC's disk for good and splits the files: safe to remove the original of, and not.
/// Windows can keep a finished file in memory for a while, and the original must not go before that is written.
pub fn flush_copies(
    target_root: &str,
    files: &[PlannedFile],
) -> (Vec<PlannedFile>, Vec<FileIssue>) {
    // The drive as a whole is much quicker, but Windows allows it only for removable ones.
    if flush_drive(target_root) {
        return (files.to_vec(), Vec::new());
    }
    let root = to_long_path(target_root);
    let per_thread = files.len().div_ceil(FLUSH_THREADS).max(1);
    let flushed: Vec<bool> = std::thread::scope(|scope| {
        let threads: Vec<_> = files
            .chunks(per_thread)
            .map(|part| {
                let root = &root;
                let flush = move || part.iter().map(|f| flush_copy(root, f)).collect::<Vec<_>>();
                (part.len(), scope.spawn(flush))
            })
            .collect();
        threads
            .into_iter()
            .flat_map(|(count, thread)| thread.join().unwrap_or_else(|_| vec![false; count]))
            .collect()
    });
    let mut safe = Vec::with_capacity(files.len());
    let mut issues = Vec::new();
    for (file, flushed) in files.iter().zip(flushed) {
        if flushed {
            safe.push(file.clone());
        } else {
            issues.push(FileIssue::new(
                &file.relative,
                FileIssueKind::OriginalNotRemoved,
                Some(codes::ORIGINAL_NOT_REMOVED),
            ));
        }
    }
    (safe, issues)
}

fn flush_copy(root: &std::path::Path, file: &PlannedFile) -> bool {
    let flush = || {
        let path = safe_join(root, &file.relative).ok()?;
        // Windows flushes only a file opened for writing.
        let copy = std::fs::OpenOptions::new().write(true).open(path).ok()?;
        copy.sync_all().ok()
    };
    let flushed = flush().is_some();
    if !flushed {
        tracing::warn!(path = %file.relative, "copy not flushed; its original stays");
    }
    flushed
}

/// Whether the device still has the file as the scan saw it; `None` when it is gone.
fn is_unchanged(file: &PlannedFile, listing: &DestinationListing) -> Option<bool> {
    let there = listing.files.get(&file.relative)?;
    Some(there.size == file.size && there.modified == file.modified)
}

fn sum_up(
    checked: &[PlannedFile],
    on_device: &[PlannedFile],
    before: &DestinationListing,
    after: &DestinationListing,
) -> MoveBatchResult {
    let mut result = MoveBatchResult::default();
    for (file, device) in checked.iter().zip(on_device) {
        let (kind, code) = match is_unchanged(device, before) {
            // Already gone: nothing to remove and nothing kept.
            None => continue,
            Some(true) if !after.files.contains_key(&device.relative) => {
                result.removed += 1;
                continue;
            }
            Some(true) => (
                FileIssueKind::OriginalNotRemoved,
                codes::ORIGINAL_NOT_REMOVED,
            ),
            Some(false) => (FileIssueKind::OriginalChanged, codes::ORIGINAL_CHANGED),
        };
        result
            .issues
            .push(FileIssue::new(&file.relative, kind, Some(code)));
    }
    result
}

/// Removes the listed device folders that are now empty, deepest first. `rmdir` never removes a folder that
/// holds anything. Returns how many went.
pub fn remove_empty_device_folders(
    runner: &AdbRunner,
    serial: &str,
    folders: &[PlannedFolder],
) -> AppResult<u64> {
    let mut sources: Vec<&str> = folders.iter().map(|f| f.source.as_str()).collect();
    sources.sort_by_key(|s| std::cmp::Reverse(s.matches('/').count()));
    let args = sources
        .into_iter()
        .map(quote_for_device_shell)
        .collect::<AppResult<Vec<_>>>()?;
    let mut removed = 0;
    for command in chunked(
        "for d in",
        args.into_iter(),
        "; do rmdir \"$d\" 2>/dev/null && echo removed; done",
    ) {
        let (output, _) = runner.shell_status_within(serial, &command, ADB_LONG_COMMAND_TIMEOUT)?;
        removed += output.lines().filter(|l| *l == "removed").count() as u64;
    }
    Ok(removed)
}

/// Removes the plan's source folders that are now empty, deepest first; a folder that still holds
/// anything (a kept original, an excluded or new file) stays. Returns how many went.
pub fn remove_empty_source_folders(folders: &[PlannedFolder]) -> u64 {
    let mut ordered: Vec<&PlannedFolder> = folders.iter().collect();
    ordered.sort_by_key(|f| std::cmp::Reverse(f.relative.matches('/').count()));
    ordered
        .into_iter()
        .filter(|folder| std::fs::remove_dir(to_long_path(&folder.source)).is_ok())
        .count() as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::transfers::ListedFile;

    #[test]
    fn device_originals_are_counted_by_what_is_left() {
        let file = |name: &str| PlannedFile {
            relative: name.into(),
            source: format!("/sdcard/{name}"),
            size: 4,
            modified: 10,
        };
        let listing = |files: &[(&str, u64, i64)]| DestinationListing {
            exists: true,
            files: files
                .iter()
                .map(|(name, size, modified)| {
                    let (size, modified) = (*size, *modified);
                    ((*name).to_string(), ListedFile { size, modified })
                })
                .collect(),
            keeps_modified_time: false,
        };
        let files = ["went", "stuck", "newer", "gone"].map(file);
        let before = listing(&[("went", 4, 10), ("stuck", 4, 10), ("newer", 4, 11)]);
        let after = listing(&[("stuck", 4, 10), ("newer", 4, 11)]);
        let result = sum_up(&files, &files, &before, &after);
        assert_eq!(result.removed, 1);
        let issues: Vec<(&str, FileIssueKind)> = result
            .issues
            .iter()
            .map(|i| (i.path.as_str(), i.kind))
            .collect();
        assert_eq!(
            issues,
            [
                ("stuck", FileIssueKind::OriginalNotRemoved),
                ("newer", FileIssueKind::OriginalChanged),
            ]
        );
    }

    fn planned(dir: &std::path::Path, name: &str, data: &[u8]) -> PlannedFile {
        let path = dir.join(name);
        std::fs::write(&path, data).unwrap();
        let meta = std::fs::metadata(&path).unwrap();
        PlannedFile {
            relative: format!("G/{name}"),
            source: path.to_string_lossy().into_owned(),
            size: data.len() as u64,
            modified: seconds(&meta),
        }
    }

    #[test]
    fn an_original_goes_only_when_its_copy_is_on_the_disk() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("G")).unwrap();
        let there = planned(&dir.path().join("G"), "there.bin", b"1234");
        let missing = PlannedFile {
            relative: "G/missing.bin".into(),
            ..there.clone()
        };
        let root = dir.path().to_string_lossy();
        let (safe, issues) = flush_copies(&root, &[there.clone(), missing]);
        assert_eq!(safe, vec![there.clone()]);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].path, "G/missing.bin");
        assert_eq!(issues[0].kind, FileIssueKind::OriginalNotRemoved);
        let kept = std::fs::metadata(dir.path().join("G/there.bin")).unwrap();
        assert_eq!(seconds(&kept), there.modified);
        assert_eq!(flush_copies(&root, &[]), (Vec::new(), Vec::new()));
    }

    #[test]
    fn removes_checked_originals_and_keeps_changed_or_read_only_ones() {
        let dir = tempfile::tempdir().unwrap();
        let fine = planned(dir.path(), "fine.bin", b"1234");
        let mut changed = planned(dir.path(), "changed.bin", b"1234");
        changed.size = 3;
        let locked = planned(dir.path(), "ro.bin", b"1");
        let mut permissions = std::fs::metadata(&locked.source).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&locked.source, permissions).unwrap();

        let result = remove_originals(&[fine.clone(), changed.clone(), locked.clone()]);
        assert_eq!(result.removed, 1);
        assert!(!std::path::Path::new(&fine.source).exists());
        assert!(std::path::Path::new(&changed.source).exists());
        assert!(std::path::Path::new(&locked.source).exists());
        let kinds: Vec<FileIssueKind> = result.issues.iter().map(|i| i.kind).collect();
        assert_eq!(
            kinds,
            [
                FileIssueKind::OriginalChanged,
                FileIssueKind::OriginalNotRemoved
            ]
        );

        let mut permissions = std::fs::metadata(&locked.source).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        std::fs::set_permissions(&locked.source, permissions).unwrap();
    }

    #[test]
    fn removes_only_empty_folders_deepest_first() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("Game");
        std::fs::create_dir_all(game.join("A/B")).unwrap();
        std::fs::create_dir_all(game.join("Kept")).unwrap();
        std::fs::write(game.join("Kept/x"), b"1").unwrap();
        let folder = |rel: &str, path: std::path::PathBuf| PlannedFolder {
            relative: rel.into(),
            source: path.to_string_lossy().into_owned(),
            modified: 0,
        };
        let folders = [
            folder("Game", game.clone()),
            folder("Game/A", game.join("A")),
            folder("Game/A/B", game.join("A/B")),
            folder("Game/Kept", game.join("Kept")),
        ];
        assert_eq!(remove_empty_source_folders(&folders), 2);
        assert!(game.join("Kept/x").exists());
        assert!(!game.join("A").exists());
    }
}
