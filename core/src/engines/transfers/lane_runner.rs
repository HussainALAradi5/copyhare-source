//! Sends one lane's files to the device as a tar stream (copyhare-docs: core/engines/transfers/lane-runner.md).
//!
//! Readers load files ahead of the writer into an ordered window, so opening many small files overlaps
//! with sending. The writer feeds the tar writer in plan order.

use super::lane_work::{LaneTeam, LaneWork, Loaded, Taken};
use super::speed_gate::Share;
use super::tar_writer::{StreamedFile, TarWriter};
use crate::constants::transfers::{
    BIG_FILE_BYTES, GATE_PIECE_BYTES, LOCKED_FILE_RETRIES, LOCKED_FILE_RETRY_DELAY,
    READERS_PER_LANE, STREAM_STALL_TIMEOUT, TOLD_FILE_BYTES,
};
use crate::enums::transfers::FileIssueKind;
use crate::errors::{AppError, AppResult, codes};
use crate::models::transfers::{FileIssue, Lane, PlannedFile, PlannedFolder};
use crate::transports::adb::{AdbRunner, ExecStream};
use crate::transports::disk::to_long_path;
use crate::utilities::common::paths::quote_for_device_shell;
use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::ops::Range;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// What a lane is doing, for the progress lanes list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum LaneState {
    Waiting = 0,
    Sending = 1,
    Checking = 2,
    Done = 3,
    Stopped = 4,
}

impl LaneState {
    pub fn word(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Sending => "sending",
            Self::Checking => "checking",
            Self::Done => "done",
            Self::Stopped => "stopped",
        }
    }

    fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::Sending,
            2 => Self::Checking,
            3 => Self::Done,
            4 => Self::Stopped,
            _ => Self::Waiting,
        }
    }
}

/// Live numbers of one lane, read by the progress loop while the lane runs.
#[derive(Debug, Default)]
pub struct LaneCounters {
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    pub sent_files: AtomicU64,
    pub sent_bytes: AtomicU64,
    pub read_wait_ns: AtomicU64,
    pub write_wait_ns: AtomicU64,
    /// What is left of the big file on its way; 0 without one.
    pub big_left: AtomicU64,
    state: AtomicU8,
    pub current: Mutex<String>,
}

impl LaneCounters {
    pub fn for_lane(lane: &Lane) -> Self {
        let counters = Self::default();
        counters
            .files
            .store(lane.files.len() as u64, Ordering::Relaxed);
        counters.bytes.store(lane.bytes(), Ordering::Relaxed);
        counters
    }

    pub fn state(&self) -> LaneState {
        LaneState::from_u8(self.state.load(Ordering::Relaxed))
    }

    pub fn set_state(&self, state: LaneState) {
        self.state.store(state as u8, Ordering::Relaxed);
    }

    /// Read and write wait since the last call, for the bottleneck detector.
    pub fn take_waits(&self) -> (Duration, Duration) {
        (
            Duration::from_nanos(self.read_wait_ns.swap(0, Ordering::Relaxed)),
            Duration::from_nanos(self.write_wait_ns.swap(0, Ordering::Relaxed)),
        )
    }
}

/// Everything a lane needs besides its files.
pub struct LaneContext<'a> {
    pub runner: &'a AdbRunner,
    pub serial: &'a str,
    /// The device folder all sources are in, when the files come from a device; empty otherwise.
    pub source_root: &'a str,
    /// The real folder the archive unpacks into.
    pub target_root: &'a str,
    /// Folders to create (lane 0 carries every planned folder, so empty ones arrive too).
    pub folders: &'a [PlannedFolder],
    /// Stops at once, also inside a file.
    pub cancel: &'a AtomicBool,
    /// Stops after the current file; what is whole is still checked.
    pub pause: &'a AtomicBool,
    pub counters: &'a LaneCounters,
    /// Its transfer's part of the speed.
    pub share: &'a Share,
}

/// How a lane ended. `error` is the first failure; the service decides whether it means waiting for the
/// device. `sent` are the files written whole whose stream ended with status 0 (or unknown on the fallback).
#[derive(Debug, Default)]
pub struct LaneResult {
    pub sent: Vec<PlannedFile>,
    pub issues: Vec<FileIssue>,
    pub error: Option<AppError>,
    /// Stopped by a pause with files left to send.
    pub paused: bool,
    /// False when the stream went through `adb.exe exec-in`, which cannot report tar's status.
    pub status_known: bool,
}

/// Called after each finished stream with the files it carried; a move checks and removes originals here.
pub type BatchDone<'a> = dyn FnMut(&[PlannedFile], bool) -> AppResult<()> + 'a;

/// Sends the files of `lane`, then helps the slowest lane of the `team` until little is left.
pub fn run_push_lane(
    context: &LaneContext<'_>,
    lane: &Lane,
    team: &LaneTeam<'_>,
    on_batch: &mut BatchDone<'_>,
) -> LaneResult {
    let mut result = LaneResult {
        status_known: true,
        ..LaneResult::default()
    };
    context.counters.set_state(LaneState::Sending);
    if let Err(error) = make_target(context) {
        result.error = Some(error);
        context.counters.set_state(LaneState::Stopped);
        return result;
    }
    send_work(
        context,
        &team.work_of(lane.index),
        &lane.batch_ends,
        context.folders,
        on_batch,
        &mut result,
    );
    while result.error.is_none()
        && !result.paused
        && !context.pause.load(Ordering::Relaxed)
        && !context.cancel.load(Ordering::Relaxed)
        && let Some(work) = team.take_over(lane.index)
    {
        let ends = [work.files.len()];
        send_work(context, &work, &ends, &[], on_batch, &mut result);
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

/// Runs the readers and the writer of one part.
fn send_work(
    context: &LaneContext<'_>,
    work: &LaneWork<'_>,
    batch_ends: &[usize],
    folders: &[PlannedFolder],
    on_batch: &mut BatchDone<'_>,
    result: &mut LaneResult,
) {
    std::thread::scope(|scope| {
        let readers = READERS_PER_LANE.min(work.files.len()).max(1);
        for _ in 0..readers {
            scope.spawn(|| read_ahead(work, context.cancel));
        }
        write_batches(context, work, batch_ends, folders, on_batch, result);
        work.stop();
    });
}

fn make_target(context: &LaneContext<'_>) -> AppResult<()> {
    let quoted = quote_for_device_shell(context.target_root)?;
    let (output, status) = context
        .runner
        .shell_status(context.serial, &format!("mkdir -p {quoted}"))?;
    match status {
        Some(0) => Ok(()),
        _ => Err(map_tar_ending(&output, status)),
    }
}

fn write_batches(
    context: &LaneContext<'_>,
    work: &LaneWork<'_>,
    batch_ends: &[usize],
    folders: &[PlannedFolder],
    on_batch: &mut BatchDone<'_>,
    result: &mut LaneResult,
) {
    let mut start = 0;
    let mut first = true;
    for &end in batch_ends {
        if context.cancel.load(Ordering::Relaxed) {
            result.error = Some(cancelled());
            return;
        }
        if context.pause.load(Ordering::Relaxed) {
            result.paused = true;
            return;
        }
        let folders = if first { folders } else { &[] };
        first = false;
        match write_one_stream(context, work, start..end, folders, result) {
            Ok(StreamDone {
                sent,
                known,
                stopped,
            }) => {
                result.status_known &= known;
                context.counters.set_state(LaneState::Checking);
                if let Err(error) = on_batch(&sent, known) {
                    result.error = Some(error);
                    return;
                }
                context.counters.set_state(LaneState::Sending);
                result.sent.extend(sent);
                if stopped {
                    result.paused = true;
                    return;
                }
            }
            Err(error) => {
                // A stream broken by a stop is not a failure of the connection.
                let stopped = context.cancel.load(Ordering::Relaxed);
                result.error = Some(if stopped { cancelled() } else { error });
                return;
            }
        }
        start = end;
    }
}

/// One stream that ended with a whole archive.
struct StreamDone {
    /// The files written whole.
    sent: Vec<PlannedFile>,
    /// Whether the device said how its tar ended.
    known: bool,
    /// A pause ended it before its last file.
    stopped: bool,
}

/// Sends the files of `range` in one stream; it ends earlier when another lane takes over the rest.
fn write_one_stream(
    context: &LaneContext<'_>,
    work: &LaneWork<'_>,
    range: Range<usize>,
    folders: &[PlannedFolder],
    result: &mut LaneResult,
) -> AppResult<StreamDone> {
    let quoted = quote_for_device_shell(context.target_root)?;
    let stream = context.runner.exec_stream(
        context.serial,
        &format!("tar -xf - -C {quoted}"),
        STREAM_STALL_TIMEOUT,
    )?;
    let known = !matches!(stream, ExecStream::Process(_));
    let mut tar = TarWriter::new(Timed {
        inner: stream,
        cancel: context.cancel,
        wait_ns: &context.counters.write_wait_ns,
        share: context.share,
    });
    for folder in folders {
        tar.write_directory(&folder.relative, folder.modified)?;
    }
    let mut sent = Vec::with_capacity(range.len());
    let mut cut_off = Vec::new();
    let mut stopped = false;
    for index in range {
        let file = &work.files[index];
        if context.cancel.load(Ordering::Relaxed) {
            return Err(cancelled());
        }
        if context.pause.load(Ordering::Relaxed) {
            stopped = true;
            break;
        }
        context.share.file();
        let waited = Instant::now();
        let loaded = match work.take(index, context.cancel) {
            Taken::File(loaded) => loaded,
            Taken::End => break,
            Taken::Stopped => return Err(cancelled()),
        };
        add_ns(&context.counters.read_wait_ns, waited.elapsed());
        if let Ok(mut current) = context.counters.current.lock() {
            current.clone_from(&file.relative);
        }
        match loaded {
            Loaded::Issue(issue) => result.issues.push(issue),
            Loaded::Data(data) if data.len() as u64 > TOLD_FILE_BYTES => {
                let counters = context.counters;
                let size = data.len() as u64;
                let mut left = size;
                tar.write_file_from(
                    &file.relative,
                    size,
                    file.modified,
                    &mut data.as_slice(),
                    |n| {
                        counters.sent_bytes.fetch_add(n, Ordering::Relaxed);
                        left -= n;
                        counters.big_left.store(left, Ordering::Relaxed);
                    },
                )?;
                counters.sent_files.fetch_add(1, Ordering::Relaxed);
                sent.push(file.clone());
            }
            Loaded::Data(data) => {
                tar.write_file(&file.relative, &data, file.modified)?;
                count_file(context.counters, data.len() as u64);
                sent.push(file.clone());
            }
            Loaded::Big => match open_with_retries(&file.source) {
                Err(issue) => result.issues.push(issue.at(&file.relative)),
                Ok(mut handle) => {
                    let counters = context.counters;
                    let mut left = file.size;
                    counters.big_left.store(left, Ordering::Relaxed);
                    let ending = tar.write_file_from(
                        &file.relative,
                        file.size,
                        file.modified,
                        &mut handle,
                        |n| {
                            counters.sent_bytes.fetch_add(n, Ordering::Relaxed);
                            left = left.saturating_sub(n);
                            counters.big_left.store(left, Ordering::Relaxed);
                        },
                    )?;
                    counters.big_left.store(0, Ordering::Relaxed);
                    counters.sent_files.fetch_add(1, Ordering::Relaxed);
                    match ending {
                        StreamedFile::Complete => sent.push(file.clone()),
                        StreamedFile::Shortened => {
                            result.issues.push(FileIssue::new(
                                &file.relative,
                                FileIssueKind::Changed,
                                Some(codes::FILE_CHANGED),
                            ));
                            cut_off.push(file.relative.clone());
                        }
                    }
                }
            },
        }
    }
    tar.finish()?;
    let (output, status) = tar.into_inner().inner.finish(context.cancel)?;
    if known && status != Some(0) {
        return Err(map_tar_ending(&output, status));
    }
    remove_cut_off(context, &cut_off);
    Ok(StreamDone {
        sent,
        known,
        stopped,
    })
}

fn count_file(counters: &LaneCounters, bytes: u64) {
    counters.sent_bytes.fetch_add(bytes, Ordering::Relaxed);
    counters.sent_files.fetch_add(1, Ordering::Relaxed);
}

/// A file padded with zeros has the right size on the device but wrong bytes: remove it so a resume
/// sends it again.
fn remove_cut_off(context: &LaneContext<'_>, relatives: &[String]) {
    for relative in relatives {
        let path = format!("{}/{relative}", context.target_root.trim_end_matches('/'));
        if let Ok(quoted) = quote_for_device_shell(&path) {
            let _ = context
                .runner
                .shell_status(context.serial, &format!("rm -f {quoted}"));
        }
    }
}

/// Status 0 is success; a full device says so in tar's output; anything else is a stream failure
/// the service checks against the device's state.
pub fn map_tar_ending(output: &str, status: Option<i32>) -> AppError {
    let text = output.to_lowercase();
    if text.contains("no space left") {
        AppError::new(codes::DESTINATION_FULL, "The device storage is full")
    } else {
        AppError::new(
            codes::STREAM_FAILED,
            format!("The device's tar ended with {status:?}: {}", output.trim()),
        )
    }
}

pub(super) fn cancelled() -> AppError {
    AppError::new(codes::STREAM_FAILED, "Stopped")
        .with_details(serde_json::json!({ "stopped": true }))
}

/// True for the error a stop produces, so the service does not treat it as a failure.
pub fn is_stop(error: &AppError) -> bool {
    error
        .details
        .as_ref()
        .and_then(|d| d.get("stopped"))
        .and_then(serde_json::Value::as_bool)
        == Some(true)
}

pub(super) fn add_ns(counter: &AtomicU64, elapsed: Duration) {
    counter.fetch_add(
        elapsed.as_nanos().min(u128::from(u64::MAX)) as u64,
        Ordering::Relaxed,
    );
}

/// A reader: loads the next file in order while the window has room.
fn read_ahead(work: &LaneWork<'_>, cancel: &AtomicBool) {
    while let Some(index) = work.claim(cancel) {
        work.put(index, load(&work.files[index]));
    }
}

/// Reads a small file whole; a big one is only checked (the writer streams it).
fn load(file: &PlannedFile) -> Loaded {
    let issue = |kind, code| Loaded::Issue(FileIssue::new(&file.relative, kind, Some(code)));
    let mut handle = match open_with_retries(&file.source) {
        Ok(handle) => handle,
        Err(issue) => return Loaded::Issue(issue.at(&file.relative)),
    };
    let size = handle.metadata().map(|m| m.len()).unwrap_or(u64::MAX);
    if size != file.size {
        return issue(FileIssueKind::Changed, codes::FILE_CHANGED);
    }
    if file.size > BIG_FILE_BYTES {
        return Loaded::Big;
    }
    let mut data = Vec::with_capacity(file.size as usize);
    match handle.read_to_end(&mut data) {
        Ok(_) if data.len() as u64 == file.size => Loaded::Data(data),
        Ok(_) => issue(FileIssueKind::Changed, codes::FILE_CHANGED),
        Err(_) => issue(FileIssueKind::Locked, codes::FILE_LOCKED),
    }
}

/// Why a file could not be opened; the path is filled in by the caller.
struct OpenIssue(FileIssueKind, &'static str);

impl OpenIssue {
    fn at(self, relative: &str) -> FileIssue {
        FileIssue::new(relative, self.0, Some(self.1))
    }
}

/// Opens for reading, retrying a few times while another program holds the file.
fn open_with_retries(source: &str) -> Result<File, OpenIssue> {
    let path = to_long_path(source);
    let mut attempt = 0;
    loop {
        match File::open(&path) {
            Ok(handle) => return Ok(handle),
            Err(error) if is_locked(&error) && attempt < LOCKED_FILE_RETRIES => {
                attempt += 1;
                std::thread::sleep(LOCKED_FILE_RETRY_DELAY);
            }
            Err(error) if is_locked(&error) => {
                return Err(OpenIssue(FileIssueKind::Locked, codes::FILE_LOCKED));
            }
            Err(error) if error.kind() == ErrorKind::PermissionDenied => {
                return Err(OpenIssue(FileIssueKind::AccessDenied, codes::ACCESS_DENIED));
            }
            Err(_) => return Err(OpenIssue(FileIssueKind::Changed, codes::FILE_CHANGED)),
        }
    }
}

/// ERROR_SHARING_VIOLATION (32) and ERROR_LOCK_VIOLATION (33).
pub(super) fn is_locked(error: &std::io::Error) -> bool {
    matches!(error.raw_os_error(), Some(32 | 33))
}

/// Measures the time spent writing (waiting on the device) and stops at once on cancel.
struct Timed<'a> {
    inner: ExecStream,
    cancel: &'a AtomicBool,
    wait_ns: &'a AtomicU64,
    share: &'a Share,
}

impl Write for Timed<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.cancel.load(Ordering::Relaxed) {
            // Not `Interrupted`: `write_all` would try that one again for ever.
            return Err(ErrorKind::ConnectionAborted.into());
        }
        let piece = &buf[..buf.len().min(GATE_PIECE_BYTES)];
        self.share.pass(piece.len() as u64, self.cancel);
        let started = Instant::now();
        let written = self
            .share
            .on_device(|| self.inner.write_unless(piece, self.cancel));
        add_ns(self.wait_ns, started.elapsed());
        written
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stop_ends_a_write_that_is_stuck() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let stream = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        // Taken but never read, as by a device that hangs: the writes fill the buffers, then nothing moves.
        let (_silent, _) = listener.accept().unwrap();
        let (cancel, wait_ns) = (AtomicBool::new(false), AtomicU64::new(0));
        let mut out = Timed {
            inner: ExecStream::over(stream, Duration::from_secs(60)).unwrap(),
            cancel: &cancel,
            wait_ns: &wait_ns,
            share: &Share::default(),
        };
        let started = Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(500));
                cancel.store(true, Ordering::Relaxed);
            });
            let block = vec![0u8; 1 << 20];
            while out.write_all(&block).is_ok() {}
        });
        assert!(started.elapsed() >= Duration::from_millis(500));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(out.inner.finish(&cancel).is_err());
    }

    #[test]
    fn readers_fill_the_window_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let files: Vec<PlannedFile> = (0..300)
            .map(|i| {
                let path = dir.path().join(format!("{i}.bin"));
                std::fs::write(&path, vec![i as u8; i]).unwrap();
                PlannedFile {
                    relative: format!("G/{i}.bin"),
                    source: path.to_string_lossy().into_owned(),
                    size: i as u64,
                    modified: 0,
                }
            })
            .collect();
        let work = LaneWork::new(&files);
        let cancel = AtomicBool::new(false);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| read_ahead(&work, &cancel));
            }
            for (i, _) in files.iter().enumerate() {
                match work.take(i, &cancel) {
                    Taken::File(Loaded::Data(data)) => assert_eq!(data.len(), i),
                    _ => panic!("file {i} not loaded"),
                }
            }
        });
    }

    #[test]
    fn a_file_that_changed_size_is_an_issue() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.bin");
        std::fs::write(&path, b"12345").unwrap();
        let file = PlannedFile {
            relative: "G/a.bin".into(),
            source: path.to_string_lossy().into_owned(),
            size: 4,
            modified: 0,
        };
        match load(&file) {
            Loaded::Issue(issue) => assert_eq!(issue.kind, FileIssueKind::Changed),
            _ => panic!("expected an issue"),
        }
    }

    #[test]
    fn maps_tar_endings() {
        assert_eq!(
            map_tar_ending("tar: write: No space left on device", Some(1)).code,
            codes::DESTINATION_FULL
        );
        assert_eq!(map_tar_ending("", None).code, codes::STREAM_FAILED);
        assert!(is_stop(&cancelled()));
    }

    /// The PC's side alone: read ahead and packed as for one lane, sent nowhere. The files were just
    /// written, so they are in the cache.
    #[test]
    #[ignore = "measures"]
    fn times_packing_small_files() {
        const COUNT: usize = 40_000;
        let dir = tempfile::tempdir().unwrap();
        let files: Vec<PlannedFile> = (0..COUNT)
            .map(|i| {
                let folder = dir.path().join(format!("s{}", i / 200));
                if i % 200 == 0 {
                    std::fs::create_dir(&folder).unwrap();
                }
                let path = folder.join(format!("{i}.bin"));
                std::fs::write(&path, [7; 4_000]).unwrap();
                PlannedFile {
                    relative: format!("G/s{}/{i}.bin", i / 200),
                    source: path.to_string_lossy().into_owned(),
                    size: 4_000,
                    modified: 0,
                }
            })
            .collect();
        for round in 1..=3 {
            let work = LaneWork::new(&files);
            let cancel = AtomicBool::new(false);
            let mut tar = TarWriter::new(std::io::sink());
            let started = std::time::Instant::now();
            std::thread::scope(|scope| {
                for _ in 0..READERS_PER_LANE {
                    scope.spawn(|| read_ahead(&work, &cancel));
                }
                for (i, file) in files.iter().enumerate() {
                    let Taken::File(Loaded::Data(data)) = work.take(i, &cancel) else {
                        panic!("{}", file.relative);
                    };
                    tar.write_file(&file.relative, &data, file.modified)
                        .unwrap();
                }
            });
            let time = started.elapsed().as_secs_f64();
            println!("round {round}: {:.0} files/s", COUNT as f64 / time);
        }
    }
}
