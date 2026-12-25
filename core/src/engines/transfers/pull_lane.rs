//! Fetches one lane's files from the device as tar streams (copyhare-docs: core/engines/transfers/lane-runner.md#runpulllane).
//!
//! The file list goes in and the archive comes out over one ADB server connection, so nothing is written on
//! the device.

use super::lane_runner::{
    BatchDone, LaneContext, LaneResult, LaneState, add_ns, cancelled, map_tar_ending,
};
use super::speed_gate::Share;
use super::tar_reader::{ArchiveTarget, read_archive};
use crate::constants::transfers::{GATE_PIECE_BYTES, STREAM_STALL_TIMEOUT};
use crate::enums::transfers::FileIssueKind;
use crate::errors::{AppError, AppResult, codes};
use crate::models::transfers::{FileIssue, PlannedFile};
use crate::transports::adb::split_exit_mark;
use crate::utilities::common::paths::quote_for_device_shell;
use std::collections::{HashMap, HashSet};
use std::io::{BufReader, ErrorKind, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// How often a silent stream looks whether it was stopped.
const POLL: Duration = Duration::from_millis(500);
const READ_BUFFER_BYTES: usize = 1 << 20;

/// A file's path in the archive: where it is on the device, below the folder all sources are in.
pub fn entry_path<'a>(source: &'a str, source_root: &str) -> &'a str {
    source
        .strip_prefix(source_root.trim_end_matches('/'))
        .unwrap_or(source)
        .trim_start_matches('/')
}

pub fn run_pull_lane(
    context: &LaneContext<'_>,
    files: &[PlannedFile],
    batch_ends: &[usize],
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
        let outcome = pull_batch(context, &files[start..end]).and_then(|batch| {
            result.issues.extend(batch.issues);
            context.counters.set_state(LaneState::Checking);
            on_batch(&batch.arrived, true)?;
            result.sent.extend(batch.arrived);
            result.paused = batch.stopped;
            Ok(())
        });
        if let Err(error) = outcome {
            result.error = Some(error);
            break;
        }
        if result.paused {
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

fn pull_batch(
    context: &LaneContext<'_>,
    files: &[PlannedFile],
) -> AppResult<super::tar_reader::ArchiveResult> {
    if context.cancel.load(Ordering::Relaxed) {
        return Err(cancelled());
    }
    let root = quote_for_device_shell(context.source_root)?;
    let planned: HashMap<&str, &PlannedFile> = files
        .iter()
        .map(|f| (entry_path(&f.source, context.source_root), f))
        .collect();
    let mut list = String::new();
    for file in files {
        list.push_str(entry_path(&file.source, context.source_root));
        list.push('\n');
    }
    let socket = context.runner.exec_duplex(
        context.serial,
        &format!(
            "cd {root} && head -c {} | tar -cf - -T - 2>/dev/null",
            list.len()
        ),
        STREAM_STALL_TIMEOUT,
    )?;
    socket.set_read_timeout(Some(POLL))?;
    let mut input = socket.try_clone()?;
    let (batch, ending) = std::thread::scope(|scope| {
        // The archive starts before the whole list is in, so both go at once.
        scope.spawn(move || {
            if let Err(error) = input.write_all(list.as_bytes()) {
                tracing::debug!(%error, "file list not sent whole");
            }
        });
        let mut stream = BufReader::with_capacity(
            READ_BUFFER_BYTES,
            Incoming {
                socket: &socket,
                cancel: context.cancel,
                wait_ns: &context.counters.read_wait_ns,
                share: context.share,
            },
        );
        let batch = read_archive(
            &mut stream,
            &ArchiveTarget {
                root: Path::new(context.target_root),
                planned: &planned,
                cancel: context.cancel,
                pause: context.pause,
                counters: context.counters,
                share: context.share,
            },
        );
        let mut ending = Vec::new();
        if batch.as_ref().is_ok_and(|b| !b.stopped) {
            let _ = stream.read_to_end(&mut ending);
        }
        // Also ends the list's thread when the device stopped reading.
        let _ = socket.shutdown(std::net::Shutdown::Both);
        (batch, ending)
    });
    let mut batch = batch?;
    if batch.stopped {
        // The device's tar cannot be told to end after a file: the closed connection ends it.
        return Ok(batch);
    }
    let (output, status) = split_exit_mark(&String::from_utf8_lossy(&ending));
    match status {
        Some(0) => {}
        None => return Err(map_tar_ending(&output, status)),
        Some(_) => list_unread(files, &mut batch),
    }
    Ok(batch)
}

/// Tar ended with errors: files that are neither here nor listed yet could not be read on the device.
fn list_unread(files: &[PlannedFile], batch: &mut super::tar_reader::ArchiveResult) {
    let known: HashSet<&str> = batch
        .arrived
        .iter()
        .map(|f| f.relative.as_str())
        .chain(batch.issues.iter().map(|i| i.path.as_str()))
        .collect();
    let unread: Vec<FileIssue> = files
        .iter()
        .filter(|f| !known.contains(f.relative.as_str()))
        .map(|f| {
            FileIssue::new(
                &f.relative,
                FileIssueKind::Changed,
                Some(codes::FILE_CHANGED),
            )
        })
        .collect();
    batch.issues.extend(unread);
}

/// The device's side of the connection: measures the wait for it, and stops soon after a cancel or when
/// nothing has come for `STREAM_STALL_TIMEOUT`.
struct Incoming<'a> {
    socket: &'a TcpStream,
    cancel: &'a AtomicBool,
    wait_ns: &'a AtomicU64,
    share: &'a Share,
}

impl Read for Incoming<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let piece = buffer.len().min(GATE_PIECE_BYTES);
        let buffer = &mut buffer[..piece];
        let started = Instant::now();
        let read = self.share.on_device(|| {
            loop {
                // Not `Interrupted`: that one is tried again by the standard library.
                if self.cancel.load(Ordering::Relaxed) {
                    return Err(ErrorKind::ConnectionAborted.into());
                }
                match (&mut &*self.socket).read(buffer) {
                    Err(error)
                        if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
                            && started.elapsed() < STREAM_STALL_TIMEOUT => {}
                    other => return other,
                }
            }
        })?;
        add_ns(self.wait_ns, started.elapsed());
        self.share.pass(read as u64, self.cancel);
        Ok(read)
    }
}

/// Creates the planned folders on the PC, so empty ones arrive too.
pub fn create_folders<'a>(root: &str, folders: impl Iterator<Item = &'a str>) -> AppResult<()> {
    let root = crate::transports::disk::to_long_path(root);
    for relative in folders {
        let path = crate::utilities::common::paths::safe_join(&root, relative)?;
        std::fs::create_dir_all(&path).map_err(|error| {
            let code = if super::tar_reader::is_full(&error) {
                codes::DESTINATION_FULL
            } else if error.kind() == ErrorKind::AlreadyExists {
                codes::NAME_TAKEN
            } else if !root.exists() {
                codes::SOURCE_MISSING
            } else {
                codes::ACCESS_DENIED
            };
            AppError::new(code, format!("{relative} could not be created: {error}"))
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_paths_start_below_the_common_folder() {
        assert_eq!(
            entry_path("/sdcard/Library/a/b.bin", "/sdcard/Library"),
            "a/b.bin"
        );
        assert_eq!(entry_path("/sdcard/Library/a", "/sdcard/Library/"), "a");
        assert_eq!(entry_path("/data", "/"), "data");
    }

    #[test]
    fn unread_files_are_listed_once() {
        let file = |name: &str| PlannedFile {
            relative: name.into(),
            source: name.into(),
            size: 1,
            modified: 0,
        };
        let mut batch = super::super::tar_reader::ArchiveResult {
            arrived: vec![file("a")],
            issues: vec![FileIssue::new("b", FileIssueKind::Locked, None)],
            stopped: false,
        };
        list_unread(&[file("a"), file("b"), file("c")], &mut batch);
        assert_eq!(batch.issues.len(), 2);
        assert_eq!(batch.issues[1].path, "c");
    }

    #[test]
    fn folders_are_created_inside_the_target_only() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_string_lossy();
        create_folders(&root, ["G", "G/Empty/deep"].into_iter()).unwrap();
        assert!(dir.path().join("G/Empty/deep").is_dir());
        let refused = create_folders(&root, ["../out"].into_iter()).unwrap_err();
        assert_eq!(refused.code, codes::PATH_UNSAFE);
        std::fs::write(dir.path().join("file"), b"").unwrap();
        let taken = create_folders(&root, ["file"].into_iter()).unwrap_err();
        assert_eq!(taken.code, codes::NAME_TAKEN);
    }
}
