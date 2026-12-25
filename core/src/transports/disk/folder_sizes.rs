//! Adds up what is inside each folder of a folder (copyhare-docs: core/services/browse/browse.md#biggestfolders).

use super::local_fs::to_long_path;
use crate::errors::{AppError, AppResult, codes};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};

const READERS: usize = 8;

/// Folders Windows keeps on every drive, which only the system may read.
pub const DRIVE_FOLDERS: [&str; 2] = ["$RECYCLE.BIN", "System Volume Information"];

/// A file or folder and everything below it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SizedEntry {
    pub name: String,
    pub bytes: u64,
    pub is_folder: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FolderSizes {
    pub entries: Vec<SizedEntry>,
    /// Some folders could not be read.
    pub partial: bool,
}

#[derive(Default)]
struct Waiting {
    /// A folder and the entry it counts for.
    folders: Vec<(PathBuf, usize)>,
    busy: usize,
}

/// Sizes of everything directly inside `path`. Links are not followed. Ends early, with what it has, on `stop`.
pub fn measure_folder(path: &str, stop: &AtomicBool) -> AppResult<FolderSizes> {
    let folder = to_long_path(path);
    let listing = std::fs::read_dir(&folder)
        .map_err(|error| AppError::new(codes::FOLDER_NOT_FOUND, error.to_string()))?;
    let mut entries = Vec::new();
    let mut waiting = Waiting::default();
    for entry in listing.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(meta) = entry.metadata() else { continue };
        if is_link(&meta) || DRIVE_FOLDERS.iter().any(|f| f.eq_ignore_ascii_case(&name)) {
            continue;
        }
        if meta.is_dir() {
            waiting.folders.push((entry.path(), entries.len()));
        }
        entries.push(SizedEntry {
            name,
            bytes: if meta.is_dir() { 0 } else { meta.len() },
            is_folder: meta.is_dir(),
        });
    }

    let sums: Vec<AtomicU64> = entries.iter().map(|e| AtomicU64::new(e.bytes)).collect();
    let partial = AtomicBool::new(false);
    let waiting = Mutex::new(waiting);
    let wake = Condvar::new();
    std::thread::scope(|scope| {
        for _ in 0..READERS {
            scope.spawn(|| read_folders(&waiting, &wake, &sums, &partial, stop));
        }
    });
    for (entry, sum) in entries.iter_mut().zip(sums) {
        entry.bytes = sum.into_inner();
    }
    Ok(FolderSizes {
        entries,
        partial: partial.into_inner(),
    })
}

fn read_folders(
    waiting: &Mutex<Waiting>,
    wake: &Condvar,
    sums: &[AtomicU64],
    partial: &AtomicBool,
    stop: &AtomicBool,
) {
    let lock = || waiting.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        let (folder, index) = {
            let mut state = lock();
            loop {
                if stop.load(Ordering::Relaxed) {
                    state.folders.clear();
                }
                if let Some(next) = state.folders.pop() {
                    state.busy += 1;
                    break next;
                }
                if state.busy == 0 {
                    wake.notify_all();
                    return;
                }
                state = wake.wait(state).unwrap_or_else(|e| e.into_inner());
            }
        };
        let mut below = Vec::new();
        let mut bytes = 0;
        match std::fs::read_dir(&folder) {
            Ok(listing) => {
                for entry in listing.flatten() {
                    match entry.metadata() {
                        Ok(meta) if is_link(&meta) => {}
                        Ok(meta) if meta.is_dir() => below.push((entry.path(), index)),
                        Ok(meta) => bytes += meta.len(),
                        Err(_) => partial.store(true, Ordering::Relaxed),
                    }
                }
            }
            Err(_) => partial.store(true, Ordering::Relaxed),
        }
        sums[index].fetch_add(bytes, Ordering::Relaxed);
        let mut state = lock();
        state.folders.append(&mut below);
        state.busy -= 1;
        wake.notify_all();
    }
}

/// Junctions count as links too; files kept online do not.
fn is_link(meta: &std::fs::Metadata) -> bool {
    meta.file_type().is_symlink()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_up_everything_below() {
        let dir = tempfile::tempdir().unwrap();
        let at = |path: &str| dir.path().join(path);
        std::fs::create_dir_all(at("big/deep/er")).unwrap();
        std::fs::create_dir_all(at("empty")).unwrap();
        std::fs::write(at("big/a"), [0; 10]).unwrap();
        std::fs::write(at("big/deep/er/b"), [0; 500]).unwrap();
        std::fs::write(at("file"), [0; 7]).unwrap();
        let path = dir.path().to_str().unwrap();
        let mut found = measure_folder(path, &AtomicBool::new(false)).unwrap();
        found.entries.sort_by(|a, b| a.name.cmp(&b.name));
        let sizes: Vec<_> = found
            .entries
            .iter()
            .map(|e| (e.name.as_str(), e.bytes, e.is_folder))
            .collect();
        assert_eq!(
            sizes,
            [("big", 510, true), ("empty", 0, true), ("file", 7, false)]
        );
        assert!(!found.partial);
        // Stopped before it began: the readers end at once.
        assert_eq!(
            measure_folder(path, &AtomicBool::new(true))
                .unwrap()
                .entries
                .iter()
                .map(|e| e.bytes)
                .sum::<u64>(),
            7
        );
        assert!(measure_folder(&format!("{path}\\gone"), &AtomicBool::new(false)).is_err());
    }
}
