//! Copies between folders and drives of this PC with several workers
//! (copyhare-docs: core/engines/transfers/local-copier.md).

use super::lane_runner::{BatchDone, LaneContext, LaneResult, LaneState, cancelled, is_locked};
use super::scanner::seconds;
use super::tar_reader::{WriteFailure, classify, part_path, put_in_place};
use crate::constants::transfers::{
    BIG_FILE_BYTES, LOCKED_FILE_RETRIES, LOCKED_FILE_RETRY_DELAY, STICK_BIG_FILE_BYTES,
    TOLD_FILE_BYTES,
};
use crate::enums::devices::connection::DriveMedia;
use crate::enums::transfers::FileIssueKind;
use crate::errors::{AppError, AppResult, codes};
use crate::models::transfers::{CopyWay, FileIssue, PlannedFile};
use crate::transports::disk::{copy_file, copy_file_in_blocks, to_long_path};
use crate::utilities::common::paths::safe_join;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Files copied at once between two drives.
pub fn pick_worker_count(source: DriveMedia, target: DriveMedia, same_drive: bool) -> usize {
    let of = |media| match media {
        DriveMedia::Ssd => 8,
        DriveMedia::UsbStick | DriveMedia::SdCard | DriveMedia::Unknown => 4,
        DriveMedia::Hdd => 2,
    };
    if same_drive && source == DriveMedia::Hdd {
        return 1;
    }
    of(source).min(of(target))
}

/// Copies the files batch by batch; `on_batch` gets the files of each batch that are whole.
pub fn run_copy_lane(
    context: &LaneContext<'_>,
    files: &[PlannedFile],
    batch_ends: &[usize],
    way: CopyWay,
    on_batch: &mut BatchDone<'_>,
) -> LaneResult {
    let mut result = LaneResult {
        status_known: true,
        ..LaneResult::default()
    };
    let mut start = 0;
    for &end in batch_ends {
        if context.pause.load(Ordering::Relaxed) {
            result.paused = true;
            break;
        }
        context.counters.set_state(LaneState::Sending);
        let (copied, issues, error) = copy_batch(context, &files[start..end], way);
        let reached = copied.len() + issues.len();
        result.issues.extend(issues);
        let done = match error {
            Some(error) => Err(error),
            None => {
                context.counters.set_state(LaneState::Checking);
                on_batch(&copied, true)
            }
        };
        result.sent.extend(copied);
        if let Err(error) = done {
            result.error = Some(error);
            break;
        }
        if reached < end - start {
            result.paused = true;
            break;
        }
        start = end;
    }
    context
        .counters
        .set_state(if result.error.is_some() || result.paused {
            LaneState::Stopped
        } else {
            LaneState::Done
        });
    result
}

#[derive(Default)]
struct Batch {
    copied: Vec<PlannedFile>,
    issues: Vec<FileIssue>,
    error: Option<AppError>,
}

fn copy_batch(
    context: &LaneContext<'_>,
    files: &[PlannedFile],
    way: CopyWay,
) -> (Vec<PlannedFile>, Vec<FileIssue>, Option<AppError>) {
    // One worker takes the big files, one after the other, so they do not compete for the drive. A stick
    // also gets no small ones beside them.
    let big_over = if way.to_stick {
        STICK_BIG_FILE_BYTES
    } else {
        BIG_FILE_BYTES
    };
    let (big, small): (Vec<_>, Vec<_>) = files.iter().partition(|f| f.size > big_over);
    let (next_big, next_small) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let stop = AtomicBool::new(false);
    let batch = Mutex::new(Batch::default());
    let take = |list: &[&PlannedFile], next: &AtomicUsize| {
        list.get(next.fetch_add(1, Ordering::Relaxed))
            .map(|f| (*f).clone())
    };
    let work = |takes_big: bool| {
        let stops = [&stop, context.cancel, context.pause];
        while !stops.iter().any(|s| s.load(Ordering::Relaxed)) {
            let file = (if takes_big {
                take(&big, &next_big)
            } else {
                None
            })
            .or_else(|| take(&small, &next_small));
            let Some(file) = file else { return };
            if let Ok(mut current) = context.counters.current.lock() {
                current.clone_from(&file.relative);
            }
            let outcome = copy_one(context, &file, way);
            let mut batch = batch.lock().unwrap_or_else(|e| e.into_inner());
            match outcome {
                Ok(None) => batch.copied.push(file),
                Ok(Some(issue)) => batch.issues.push(issue),
                Err(error) => {
                    stop.store(true, Ordering::Relaxed);
                    batch.error.get_or_insert(error);
                }
            }
        }
    };
    std::thread::scope(|scope| {
        for index in 0..way.workers.clamp(1, files.len().max(1)) {
            let work = &work;
            scope.spawn(move || work(index == 0 && !way.to_stick));
        }
    });
    if way.to_stick {
        work(true);
    }
    let mut batch = batch.into_inner().unwrap_or_else(|e| e.into_inner());
    if context.cancel.load(Ordering::Relaxed) {
        batch.error.get_or_insert_with(cancelled);
    }
    (batch.copied, batch.issues, batch.error)
}

/// `Ok(None)` when the file is whole at the target, an issue when only this file has a problem, and an error
/// when the whole copy must stop.
fn copy_one(
    context: &LaneContext<'_>,
    file: &PlannedFile,
    way: CopyWay,
) -> AppResult<Option<FileIssue>> {
    let issue = |kind, code| Ok(Some(FileIssue::new(&file.relative, kind, Some(code))));
    let source = to_long_path(&file.source);
    let Ok(target) = safe_join(&to_long_path(context.target_root), &file.relative) else {
        return issue(FileIssueKind::AccessDenied, codes::PATH_UNSAFE);
    };
    let counters = context.counters;
    let mut counted = 0u64;
    let result = if way.rename {
        rename_over(&source, &target, file)
    } else {
        Err(ErrorKind::CrossesDevices.into())
    };
    // A folder of the target can lie on another drive (a mount point): then the file is copied.
    let crosses = |e: &std::io::Error| e.kind() == ErrorKind::CrossesDevices;
    let result = if !result.as_ref().is_err_and(crosses) {
        result
    } else {
        context.share.file();
        let part = part_path(&target);
        let in_blocks = way.to_stick && file.size > STICK_BIG_FILE_BYTES;
        let copied = copy_with_retries(&source, &part, in_blocks, |bytes| {
            // A retry starts again from zero; the bytes count once.
            let bytes = bytes.min(file.size);
            let more = bytes.saturating_sub(counted);
            counters.sent_bytes.fetch_add(more, Ordering::Relaxed);
            counted = counted.max(bytes);
            context.share.pass(more, context.cancel);
            if file.size > TOLD_FILE_BYTES {
                counters
                    .big_left
                    .store(file.size - counted, Ordering::Relaxed);
            }
            !context.cancel.load(Ordering::Relaxed)
        })
        .and_then(|()| {
            if std::fs::metadata(&part)?.len() != file.size {
                return Err(ErrorKind::InvalidData.into());
            }
            put_in_place(&part, &target)
        });
        if file.size > TOLD_FILE_BYTES {
            counters.big_left.store(0, Ordering::Relaxed);
        }
        if copied.is_err() {
            remove_part(&part);
        }
        copied
    };
    let Err(error) = result else {
        counters
            .sent_bytes
            .fetch_add(file.size.saturating_sub(counted), Ordering::Relaxed);
        counters.sent_files.fetch_add(1, Ordering::Relaxed);
        return Ok(None);
    };
    counters.sent_bytes.fetch_sub(counted, Ordering::Relaxed);
    if context.cancel.load(Ordering::Relaxed) {
        return Err(cancelled());
    }
    if !drive_is_there(&source) {
        return Err(AppError::new(
            codes::SOURCE_MISSING,
            "The drive the files are on is gone",
        ));
    }
    if error.kind() == ErrorKind::InvalidData || !source.exists() {
        return issue(FileIssueKind::Changed, codes::FILE_CHANGED);
    }
    match classify(&error, &target) {
        WriteFailure::Drive(error) => Err(error),
        WriteFailure::File(kind, code) => issue(kind, code),
    }
}

fn drive_is_there(path: &Path) -> bool {
    path.ancestors().last().is_some_and(Path::exists)
}

/// Tries again while another program holds the source.
fn copy_with_retries(
    source: &Path,
    part: &Path,
    in_blocks: bool,
    mut progress: impl FnMut(u64) -> bool,
) -> std::io::Result<()> {
    let mut attempt = 0;
    loop {
        let copied = if in_blocks {
            copy_file_in_blocks(source, part, &mut progress)
        } else {
            copy_file(source, part, &mut progress)
        };
        match copied {
            // Left behind by a run that was killed, with the original's read-only mark.
            Err(error)
                if error.kind() == ErrorKind::PermissionDenied && attempt == 0 && part.exists() =>
            {
                attempt += 1;
                remove_part(part);
            }
            Err(error) if is_locked(&error) && attempt < LOCKED_FILE_RETRIES => {
                attempt += 1;
                std::thread::sleep(LOCKED_FILE_RETRY_DELAY);
            }
            other => return other,
        }
    }
}

/// A part file is ours, so its read-only mark (copied from the original) does not protect it.
fn remove_part(part: &Path) {
    if let Ok(meta) = std::fs::metadata(part)
        && meta.permissions().readonly()
    {
        let mut permissions = meta.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        let _ = std::fs::set_permissions(part, permissions);
    }
    let _ = std::fs::remove_file(part);
}

/// Moves a file inside its drive, unless it changed since the scan.
fn rename_over(source: &Path, target: &Path, file: &PlannedFile) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(source)?;
    if meta.len() != file.size || seconds(&meta) != file.modified {
        return Err(ErrorKind::InvalidData.into());
    }
    put_in_place(source, target)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::engines::transfers::lane_runner::LaneCounters;
    use crate::engines::transfers::pull_lane::create_folders;
    use crate::engines::transfers::scanner::scan_source;
    use crate::engines::transfers::speed_gate::{Share, Shared, SpeedChoice, SpeedGate};
    use crate::transports::adb::AdbRunner;
    use std::sync::Arc;
    use std::sync::atomic::AtomicU64;

    fn run(
        root: &Path,
        files: &[PlannedFile],
        ends: &[usize],
        way: CopyWay,
        cancel: &AtomicBool,
        batches: &mut Vec<usize>,
    ) -> (LaneResult, LaneCounters) {
        let counters = LaneCounters::default();
        let result = run_copy_lane(
            &LaneContext {
                runner: &AdbRunner::default(),
                serial: "",
                source_root: "",
                target_root: &root.to_string_lossy(),
                folders: &[],
                cancel,
                pause: &AtomicBool::new(false),
                counters: &counters,
                share: &Share::default(),
            },
            files,
            ends,
            way,
            &mut |files, _| {
                batches.push(files.len());
                Ok(())
            },
        );
        (result, counters)
    }

    fn sample(dir: &Path) -> Vec<PlannedFile> {
        let folder = dir.join("from/G");
        std::fs::create_dir_all(folder.join("sub")).unwrap();
        for i in 0..50 {
            std::fs::write(folder.join(format!("sub/f{i}.bin")), vec![i as u8; i * 31]).unwrap();
        }
        std::fs::write(folder.join("big.bin"), vec![9u8; 33 << 20]).unwrap();
        let source = folder.to_string_lossy().into_owned();
        let scan = scan_source(&[source], &[], false, &AtomicU64::new(0)).unwrap();
        create_folders(
            &dir.join("to").to_string_lossy(),
            scan.folders.iter().map(|f| f.relative.as_str()),
        )
        .unwrap();
        scan.files
    }

    /// A file larger than the drive has room for, which itself takes no room.
    fn larger_than_the_drive(path: &Path) -> u64 {
        std::fs::write(path, b"").unwrap();
        let sparse = std::process::Command::new("fsutil")
            .args(["sparse", "setflag"])
            .arg(path)
            .output()
            .unwrap();
        assert!(sparse.status.success(), "{sparse:?}");
        let size = 8 << 40;
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_len(size).unwrap();
        size
    }

    #[test]
    fn a_full_drive_stops_the_copy_and_keeps_what_arrived() {
        let dir = tempfile::tempdir().unwrap();
        let mut files = sample(dir.path());
        let huge = dir.path().join("from/G/huge.bin");
        let size = larger_than_the_drive(&huge);
        // Windows takes the room at the start; if it ever does not, end before the drive is really full.
        let alone = copy_file(&huge, &dir.path().join("alone"), |bytes| bytes < 4 << 20);
        assert_eq!(alone.unwrap_err().kind(), ErrorKind::StorageFull);

        files.push(PlannedFile {
            relative: "G/huge.bin".into(),
            source: huge.to_string_lossy().into_owned(),
            size,
            ..files[0].clone()
        });
        let to = dir.path().join("to");
        let way = CopyWay {
            workers: 1,
            rename: false,
            to_stick: false,
        };
        let ends = [files.len() - 1, files.len()];
        let cancel = AtomicBool::new(false);
        let mut batches = Vec::new();
        let (result, _) = run(&to, &files, &ends, way, &cancel, &mut batches);
        assert_eq!(result.error.unwrap().code, codes::DESTINATION_FULL);
        assert_eq!(batches[0], files.len() - 1, "the first batch is kept");
        assert!(huge.exists());
        let left: Vec<_> = std::fs::read_dir(to.join("G")).unwrap().flatten().collect();
        assert_eq!(
            left.len(),
            2,
            "big.bin and sub, no huge.bin and no part of it"
        );
    }

    #[test]
    fn copies_every_file_in_batches_and_counts_it() {
        let dir = tempfile::tempdir().unwrap();
        let files = sample(dir.path());
        let to = dir.path().join("to");
        let way = CopyWay {
            workers: 4,
            rename: false,
            to_stick: false,
        };
        let mut batches = Vec::new();
        let (result, counters) = run(
            &to,
            &files,
            &[20, 51],
            way,
            &AtomicBool::new(false),
            &mut batches,
        );
        assert!(result.error.is_none() && result.issues.is_empty());
        assert_eq!(batches, [20, 31]);
        for file in &files {
            let copy = to.join(&file.relative);
            assert_eq!(
                std::fs::read(&copy).unwrap(),
                std::fs::read(&file.source).unwrap()
            );
            assert_eq!(seconds(&std::fs::metadata(copy).unwrap()), file.modified);
        }
        let total: u64 = files.iter().map(|f| f.size).sum();
        assert_eq!(counters.sent_bytes.load(Ordering::Relaxed), total);
        assert_eq!(counters.sent_files.load(Ordering::Relaxed), 51);
    }

    #[test]
    fn lists_changed_and_missing_files_and_leaves_no_part_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut files = sample(dir.path());
        files.truncate(4);
        files[1].size += 1;
        std::fs::remove_file(&files[2].source).unwrap();
        let to = dir.path().join("to");
        let way = CopyWay {
            workers: 2,
            rename: false,
            to_stick: false,
        };
        let (result, counters) = run(
            &to,
            &files,
            &[4],
            way,
            &AtomicBool::new(false),
            &mut Vec::new(),
        );
        assert!(result.error.is_none());
        let mut paths: Vec<&str> = result.issues.iter().map(|i| i.path.as_str()).collect();
        paths.sort_unstable();
        let mut expected = [files[1].relative.as_str(), files[2].relative.as_str()];
        expected.sort_unstable();
        assert_eq!(paths, expected);
        assert!(
            result
                .issues
                .iter()
                .all(|i| i.kind == FileIssueKind::Changed)
        );
        assert_eq!(result.sent.len(), 2);
        assert_eq!(
            counters.sent_bytes.load(Ordering::Relaxed),
            files[0].size + files[3].size
        );
        assert!(!to.join(&files[1].relative).exists());
        assert!(!part_path(&to.join(&files[1].relative)).exists());
    }

    #[test]
    fn a_pause_ends_the_files_on_their_way_and_checks_them() {
        let dir = tempfile::tempdir().unwrap();
        let files = sample(dir.path());
        let to = dir.path().join("to");
        let root = to.to_string_lossy().into_owned();
        let (pause, counters) = (AtomicBool::new(false), LaneCounters::default());
        // Slow enough that the pause surely comes while the big file is on its way.
        let slow = SpeedChoice {
            first: false,
            limit: 20_000_000,
        };
        let on = Shared {
            keys: Vec::new(),
            between_drives: true,
        };
        let share = Arc::new(SpeedGate::default()).join(uuid::Uuid::now_v7(), on, slow);
        let context = LaneContext {
            runner: &AdbRunner::default(),
            serial: "",
            source_root: "",
            target_root: &root,
            folders: &[],
            cancel: &AtomicBool::new(false),
            pause: &pause,
            counters: &counters,
            share: &share,
        };
        let way = CopyWay {
            // It takes the big file first, so the pause always comes before the small ones.
            workers: 1,
            rename: false,
            to_stick: false,
        };
        let mut checked = Vec::new();
        let result = std::thread::scope(|scope| {
            scope.spawn(|| {
                while counters.big_left.load(Ordering::Relaxed) == 0 {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                pause.store(true, Ordering::Relaxed);
            });
            run_copy_lane(&context, &files, &[51], way, &mut |files, _| {
                checked.extend(files.iter().map(|f| f.relative.clone()));
                Ok(())
            })
        });
        assert!(result.paused && result.error.is_none() && result.issues.is_empty());
        assert!(!result.sent.is_empty() && result.sent.len() < 51);
        assert_eq!(checked.len(), result.sent.len());
        assert!(checked.iter().any(|path| path.ends_with("big.bin")));
        for file in &files {
            let copy = to.join(&file.relative);
            assert_eq!(copy.exists(), checked.contains(&file.relative));
            assert!(!part_path(&copy).exists());
        }

        let mut nothing = |_: &[PlannedFile], _| panic!("a paused lane starts no batch");
        let result = run_copy_lane(&context, &files, &[51], way, &mut nothing);
        assert!(result.paused && result.sent.is_empty());
    }

    #[test]
    fn a_move_inside_a_drive_renames() {
        let dir = tempfile::tempdir().unwrap();
        let files = sample(dir.path());
        let to = dir.path().join("to");
        let way = CopyWay {
            workers: 4,
            rename: true,
            to_stick: false,
        };
        let (result, _) = run(
            &to,
            &files,
            &[51],
            way,
            &AtomicBool::new(false),
            &mut Vec::new(),
        );
        assert_eq!(result.sent.len(), 51);
        assert!(files.iter().all(|f| !Path::new(&f.source).exists()));
        assert!(files.iter().all(|f| to.join(&f.relative).is_file()));
    }

    #[test]
    fn a_stick_gets_the_small_files_first_and_then_one_big_one_after_the_other() {
        let dir = tempfile::tempdir().unwrap();
        let mut files = sample(dir.path());
        for name in ["a.bin", "z.bin"] {
            let path = dir.path().join("from/G").join(name);
            std::fs::write(&path, vec![3u8; 2 << 20]).unwrap();
            files.insert(
                0,
                PlannedFile {
                    relative: format!("G/{name}"),
                    source: path.to_string_lossy().into_owned(),
                    size: 2 << 20,
                    modified: seconds(&std::fs::metadata(&path).unwrap()),
                },
            );
        }
        let way = CopyWay {
            workers: 4,
            rename: false,
            to_stick: true,
        };
        let to = dir.path().join("to");
        let cancel = AtomicBool::new(false);
        let (result, _) = run(&to, &files, &[53], way, &cancel, &mut Vec::new());
        assert!(result.error.is_none() && result.issues.is_empty());
        let order: Vec<&str> = result.sent.iter().map(|f| f.relative.as_str()).collect();
        assert_eq!(order.len(), 53);
        let big: Vec<_> = files.iter().filter(|f| f.size > 1 << 20).collect();
        let last: Vec<_> = big.iter().map(|f| f.relative.as_str()).collect();
        assert_eq!(order[50..], last, "after the small ones, in their order");
        for file in &files {
            let copy = std::fs::read(to.join(&file.relative)).unwrap();
            assert_eq!(copy, std::fs::read(&file.source).unwrap());
        }
    }

    #[test]
    fn stops_on_cancel() {
        let dir = tempfile::tempdir().unwrap();
        let files = sample(dir.path());
        let way = CopyWay {
            workers: 4,
            rename: false,
            to_stick: false,
        };
        let to = dir.path().join("to");
        let (result, _) = run(
            &to,
            &files,
            &[51],
            way,
            &AtomicBool::new(true),
            &mut Vec::new(),
        );
        assert!(result.error.is_some() && result.sent.is_empty());
    }

    #[test]
    fn workers_follow_the_slower_drive() {
        use DriveMedia::{Hdd, Ssd, Unknown, UsbStick};
        assert_eq!(pick_worker_count(Ssd, Ssd, false), 8);
        assert_eq!(pick_worker_count(Ssd, UsbStick, false), 4);
        assert_eq!(pick_worker_count(Hdd, Ssd, false), 2);
        assert_eq!(pick_worker_count(Hdd, Hdd, true), 1);
        assert_eq!(pick_worker_count(Unknown, Ssd, false), 4);
    }
}
