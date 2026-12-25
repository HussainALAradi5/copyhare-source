//! Reads a device's tar stream and writes its files on the PC with parallel writers
//! (copyhare-docs: core/engines/transfers/tar-reader.md).

use super::lane_runner::{LaneCounters, add_ns, cancelled, is_locked};
use super::speed_gate::Share;
use crate::constants::transfers::{
    BIG_FILE_BYTES, GATE_PIECE_BYTES, LOCKED_FILE_RETRIES, LOCKED_FILE_RETRY_DELAY,
    PART_FILE_SUFFIX, READ_AHEAD_BYTES, TAR_BLOCK_BYTES, TAR_READER_WRITERS, TOLD_FILE_BYTES,
};
use crate::enums::transfers::FileIssueKind;
use crate::errors::{AppError, AppResult, codes};
use crate::models::transfers::{FileIssue, PlannedFile};
use crate::transports::disk::to_long_path;
use crate::utilities::common::paths::safe_join;
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Longest long-name record accepted; Android paths stay far below it.
const LONG_NAME_MAX: u64 = 64 * 1024;
/// Longest file name on Windows, in UTF-16 units.
const WINDOWS_NAME_MAX: usize = 255;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TarKind {
    File,
    LongName,
    /// Folders, links, and everything else that is not copied.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TarEntry {
    pub path: String,
    pub size: u64,
    pub kind: TarKind,
}

/// Reads one header; `None` for a zero block.
pub fn parse_header(block: &[u8; TAR_BLOCK_BYTES]) -> AppResult<Option<TarEntry>> {
    if block.iter().all(|b| *b == 0) {
        return Ok(None);
    }
    let sum: u64 = block
        .iter()
        .enumerate()
        .map(|(i, b)| u64::from(if (148..156).contains(&i) { b' ' } else { *b }))
        .sum();
    if octal(&block[148..156]) != Some(sum) {
        return Err(broken("the archive is damaged"));
    }
    let size = number(&block[124..136])
        .filter(|size| i64::try_from(*size).is_ok())
        .ok_or_else(|| broken("an entry has no size"))?;
    let name = text(&block[..100]);
    // Only the POSIX format has a prefix; old GNU headers keep other fields there.
    let prefix = if &block[257..263] == b"ustar\0" {
        text(&block[345..500])
    } else {
        String::new()
    };
    let path = if prefix.is_empty() {
        name
    } else {
        format!("{prefix}/{name}")
    };
    let kind = match block[156] {
        0 | b'0' | b'7' => TarKind::File,
        b'L' => TarKind::LongName,
        _ => TarKind::Other,
    };
    Ok(Some(TarEntry { path, size, kind }))
}

fn text(field: &[u8]) -> String {
    let end = field.iter().position(|b| *b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).into_owned()
}

fn octal(field: &[u8]) -> Option<u64> {
    let digits = std::str::from_utf8(field)
        .ok()?
        .trim_matches(['\0', ' '].as_slice());
    u64::from_str_radix(digits, 8).ok()
}

/// Octal, or base-256 when the high bit is set (files of 8 GB and more).
fn number(field: &[u8]) -> Option<u64> {
    if field[0] & 0x80 == 0 {
        return octal(field);
    }
    field[1..]
        .iter()
        .try_fold(u64::from(field[0] & 0x7f), |value, byte| {
            value.checked_mul(256)?.checked_add(u64::from(*byte))
        })
}

fn broken(why: &str) -> AppError {
    AppError::new(codes::STREAM_FAILED, format!("The stream broke: {why}"))
}

/// The files of one archive that are now whole on the PC, and what went wrong with the others.
#[derive(Debug, Default)]
pub struct ArchiveResult {
    pub arrived: Vec<PlannedFile>,
    pub issues: Vec<FileIssue>,
    /// A pause ended it early: the archive was not read to its end.
    pub stopped: bool,
}

/// Where an archive goes.
pub struct ArchiveTarget<'a> {
    pub root: &'a Path,
    /// The planned files by their path in the archive.
    pub planned: &'a HashMap<&'a str, &'a PlannedFile>,
    pub cancel: &'a AtomicBool,
    pub pause: &'a AtomicBool,
    pub counters: &'a LaneCounters,
    /// Its transfer's part of the speed.
    pub share: &'a Share,
}

struct Job<'a> {
    file: &'a PlannedFile,
    path: PathBuf,
    data: Vec<u8>,
}

/// Small files on their way from the reading thread to the writers.
#[derive(Default)]
struct Queue<'a> {
    jobs: VecDeque<Job<'a>>,
    /// Bytes read and not yet written, those being written included.
    bytes: u64,
    closed: bool,
    failure: Option<AppError>,
    result: ArchiveResult,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads entries until the two zero blocks that end the archive; what follows is left in the stream.
/// Entries that were not planned are never written.
pub fn read_archive(
    stream: &mut impl Read,
    target: &ArchiveTarget<'_>,
) -> AppResult<ArchiveResult> {
    let queue = Mutex::new(Queue::default());
    let wake = Condvar::new();
    let read = std::thread::scope(|scope| {
        let writers = TAR_READER_WRITERS.min(target.planned.len()).max(1);
        for _ in 0..writers {
            scope.spawn(|| write_queued(&queue, &wake, target));
        }
        let read = read_entries(stream, target, &queue, &wake);
        let mut state = lock(&queue);
        state.closed = true;
        if read.is_err() {
            // Whole files already read are still written; nothing half-read ever got into the queue.
            tracing::debug!(left = state.jobs.len(), "archive ended early");
        }
        wake.notify_all();
        read
    });
    let state = queue.into_inner().unwrap_or_else(|e| e.into_inner());
    match state.failure {
        Some(failure) => Err(failure),
        None => read.map(|()| state.result),
    }
}

fn read_entries<'a>(
    stream: &mut impl Read,
    target: &ArchiveTarget<'a>,
    queue: &Mutex<Queue<'a>>,
    wake: &Condvar,
) -> AppResult<()> {
    let mut block = [0u8; TAR_BLOCK_BYTES];
    let mut long_name: Option<String> = None;
    let mut ended = false;
    loop {
        if target.cancel.load(Ordering::Relaxed) {
            return Err(cancelled());
        }
        read_all(stream, &mut block, target.cancel)?;
        let Some(entry) = parse_header(&block)? else {
            if ended {
                return Ok(());
            }
            ended = true;
            continue;
        };
        ended = false;
        if target.pause.load(Ordering::Relaxed) {
            lock(queue).result.stopped = true;
            return Ok(());
        }
        if entry.kind == TarKind::LongName {
            if entry.size > LONG_NAME_MAX {
                return Err(broken("a name is too long"));
            }
            let mut name = vec![0u8; entry.size as usize];
            read_all(stream, &mut name, target.cancel)?;
            skip(stream, padding(entry.size), target.cancel)?;
            long_name = Some(text(&name));
            continue;
        }
        let path = long_name.take().unwrap_or(entry.path);
        let path = path.strip_prefix("./").unwrap_or(&path);
        let placed = (entry.kind == TarKind::File)
            .then(|| target.planned.get(path).copied())
            .flatten();
        let Some(file) = placed else {
            if entry.kind == TarKind::File {
                tracing::warn!(path, "the device sent a file that was not planned; skipped");
            }
            skip(stream, entry.size + padding(entry.size), target.cancel)?;
            continue;
        };
        let full = match safe_join(
            &to_long_path(&target.root.to_string_lossy()),
            &file.relative,
        ) {
            Ok(full) => full,
            Err(error) => {
                lock(queue).result.issues.push(FileIssue::new(
                    &file.relative,
                    FileIssueKind::AccessDenied,
                    Some(error.code),
                ));
                skip(stream, entry.size + padding(entry.size), target.cancel)?;
                continue;
            }
        };
        if let Ok(mut current) = target.counters.current.lock() {
            current.clone_from(&file.relative);
        }
        target.share.file();
        let slowly = entry.size > TOLD_FILE_BYTES && target.share.is_limited();
        if entry.size > BIG_FILE_BYTES || slowly {
            let written = write_big(stream, entry.size, file, &full, target)?;
            settle(&mut lock(queue), file, entry.size, written);
        } else {
            let mut data = vec![0u8; entry.size as usize];
            read_all(stream, &mut data, target.cancel)?;
            enqueue(
                queue,
                wake,
                Job {
                    file,
                    path: full,
                    data,
                },
                target,
            )?;
        }
        skip(stream, padding(entry.size), target.cancel)?;
    }
}

fn padding(size: u64) -> u64 {
    let rest = size % TAR_BLOCK_BYTES as u64;
    if rest == 0 {
        0
    } else {
        TAR_BLOCK_BYTES as u64 - rest
    }
}

fn read_all(stream: &mut impl Read, buffer: &mut [u8], cancel: &AtomicBool) -> AppResult<()> {
    stream.read_exact(buffer).map_err(|error| {
        if cancel.load(Ordering::Relaxed) {
            cancelled()
        } else {
            broken(&error.to_string())
        }
    })
}

fn skip(stream: &mut impl Read, bytes: u64, cancel: &AtomicBool) -> AppResult<()> {
    let skipped = std::io::copy(&mut stream.take(bytes), &mut std::io::sink());
    match skipped {
        Ok(n) if n == bytes => Ok(()),
        _ if cancel.load(Ordering::Relaxed) => Err(cancelled()),
        Ok(_) => Err(broken("it ended inside a file")),
        Err(error) => Err(broken(&error.to_string())),
    }
}

/// Waits while the writers are behind, then hands the file over.
fn enqueue<'a>(
    queue: &Mutex<Queue<'a>>,
    wake: &Condvar,
    job: Job<'a>,
    target: &ArchiveTarget<'_>,
) -> AppResult<()> {
    let waited = Instant::now();
    let mut state = lock(queue);
    loop {
        if state.failure.is_some() || target.cancel.load(Ordering::Relaxed) {
            return Err(cancelled());
        }
        if state.bytes == 0 || state.bytes + job.data.len() as u64 <= READ_AHEAD_BYTES {
            break;
        }
        state = wake
            .wait_timeout(state, Duration::from_millis(200))
            .unwrap_or_else(|e| e.into_inner())
            .0;
    }
    add_ns(&target.counters.write_wait_ns, waited.elapsed());
    state.bytes += job.data.len() as u64;
    state.jobs.push_back(job);
    wake.notify_all();
    Ok(())
}

fn write_queued(queue: &Mutex<Queue<'_>>, wake: &Condvar, target: &ArchiveTarget<'_>) {
    loop {
        let job = {
            let mut state = lock(queue);
            loop {
                if state.failure.is_some() || target.cancel.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(job) = state.jobs.pop_front() {
                    break job;
                }
                if state.closed {
                    return;
                }
                state = wake
                    .wait_timeout(state, Duration::from_millis(200))
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
        };
        let size = job.data.len() as u64;
        let written = write_entry(&job.path, job.file.modified, |out| out.write_all(&job.data));
        if written.is_ok() {
            target
                .counters
                .sent_bytes
                .fetch_add(size, Ordering::Relaxed);
            target.counters.sent_files.fetch_add(1, Ordering::Relaxed);
        }
        let mut state = lock(queue);
        state.bytes -= size;
        settle(&mut state, job.file, size, written);
        wake.notify_all();
    }
}

/// Notes a file as arrived, changed, or not written; a problem with the drive ends the archive.
fn settle(state: &mut Queue<'_>, file: &PlannedFile, size: u64, written: Result<(), WriteFailure>) {
    let issue = |kind, code| FileIssue::new(&file.relative, kind, Some(code));
    match written {
        Ok(()) if size == file.size => state.result.arrived.push(file.clone()),
        Ok(()) => state
            .result
            .issues
            .push(issue(FileIssueKind::Changed, codes::FILE_CHANGED)),
        Err(WriteFailure::File(kind, code)) => state.result.issues.push(issue(kind, code)),
        Err(WriteFailure::Drive(error)) => {
            state.failure.get_or_insert(error);
        }
    }
}

/// Streams a big file straight to disk. The entry is always read to its end, so the archive goes on after a
/// file that could not be written.
fn write_big(
    stream: &mut impl Read,
    size: u64,
    file: &PlannedFile,
    path: &Path,
    target: &ArchiveTarget<'_>,
) -> AppResult<Result<(), WriteFailure>> {
    let mut left = size;
    let mut stream_error = None;
    let mut buffer = vec![0u8; GATE_PIECE_BYTES * 4];
    let big_left = &target.counters.big_left;
    let written = write_entry(path, file.modified, |out| {
        while left > 0 {
            let part = left.min(buffer.len() as u64) as usize;
            if let Err(error) = read_all(stream, &mut buffer[..part], target.cancel) {
                stream_error = Some(error);
                return Err(ErrorKind::UnexpectedEof.into());
            }
            left -= part as u64;
            big_left.store(left, Ordering::Relaxed);
            let waited = Instant::now();
            out.write_all(&buffer[..part])?;
            add_ns(&target.counters.write_wait_ns, waited.elapsed());
            target
                .counters
                .sent_bytes
                .fetch_add(part as u64, Ordering::Relaxed);
        }
        Ok(())
    });
    big_left.store(0, Ordering::Relaxed);
    if let Some(error) = stream_error {
        return Err(error);
    }
    if written.is_ok() {
        target.counters.sent_files.fetch_add(1, Ordering::Relaxed);
    } else if !matches!(written, Err(WriteFailure::Drive(_))) {
        skip(stream, left, target.cancel)?;
    }
    Ok(written)
}

/// Why a file was not written: only this file, or the whole drive.
#[derive(Debug)]
pub(super) enum WriteFailure {
    File(FileIssueKind, &'static str),
    Drive(AppError),
}

/// Writes through a part file that takes the real name only when it is whole. Nothing half-written stays.
fn write_entry(
    path: &Path,
    modified: i64,
    mut fill: impl FnMut(&mut File) -> std::io::Result<()>,
) -> Result<(), WriteFailure> {
    let part = part_path(path);
    let result = create(&part).and_then(|mut out| {
        fill(&mut out)?;
        out.set_modified(time(modified))
    });
    let result = result.and_then(|()| put_in_place(&part, path));
    result.map_err(|error| {
        let _ = std::fs::remove_file(&part);
        classify(&error, path)
    })
}

/// The name a file has until it is whole.
pub(super) fn part_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if name.encode_utf16().count() + PART_FILE_SUFFIX.len() <= WINDOWS_NAME_MAX {
        return path.with_file_name(format!("{name}{PART_FILE_SUFFIX}"));
    }
    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    path.with_file_name(format!("{:016x}{PART_FILE_SUFFIX}", hasher.finish()))
}

fn create(part: &Path) -> std::io::Result<File> {
    match File::create(part) {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            // Another lane may not have made the folder yet.
            if let Some(parent) = part.parent() {
                std::fs::create_dir_all(parent)?;
            }
            File::create(part)
        }
        other => other,
    }
}

/// A date no file can have, as a damaged card may give, becomes 1970.
fn time(seconds: i64) -> SystemTime {
    let since = Duration::from_secs(seconds.max(0) as u64);
    UNIX_EPOCH.checked_add(since).unwrap_or(UNIX_EPOCH)
}

/// Replaces the target, trying again while another program holds it. A read-only target is never replaced.
pub(super) fn put_in_place(part: &Path, path: &Path) -> std::io::Result<()> {
    let mut attempt = 0;
    loop {
        match std::fs::rename(part, path) {
            Err(error)
                if attempt < LOCKED_FILE_RETRIES && may_be_held(&error) && !is_read_only(path) =>
            {
                attempt += 1;
                std::thread::sleep(LOCKED_FILE_RETRY_DELAY);
            }
            other => return other,
        }
    }
}

/// Windows answers "access denied" when the target of a rename is open.
fn may_be_held(error: &std::io::Error) -> bool {
    is_locked(error) || error.kind() == ErrorKind::PermissionDenied
}

fn is_read_only(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.permissions().readonly())
}

pub(super) fn classify(error: &std::io::Error, path: &Path) -> WriteFailure {
    if is_full(error) {
        return WriteFailure::Drive(AppError::new(
            codes::DESTINATION_FULL,
            "The drive on this PC is full",
        ));
    }
    let drive_there = path.ancestors().last().is_some_and(Path::exists);
    if !drive_there {
        return WriteFailure::Drive(AppError::new(
            codes::SOURCE_MISSING,
            "The drive on this PC is gone",
        ));
    }
    let open_elsewhere = path.is_file() && !is_read_only(path);
    if is_locked(error) || (error.kind() == ErrorKind::PermissionDenied && open_elsewhere) {
        return WriteFailure::File(FileIssueKind::Locked, codes::FILE_LOCKED);
    }
    WriteFailure::File(FileIssueKind::AccessDenied, codes::ACCESS_DENIED)
}

/// ERROR_HANDLE_DISK_FULL (39) and ERROR_DISK_FULL (112).
pub(super) fn is_full(error: &std::io::Error) -> bool {
    error.kind() == ErrorKind::StorageFull || matches!(error.raw_os_error(), Some(39 | 112))
}

#[cfg(test)]
mod tests {
    use super::super::tar_writer::{EntryKind, TarWriter, encode_header};
    use super::*;
    use crate::utilities::common::noise::for_each_case;

    fn planned(relative: &str, size: usize) -> PlannedFile {
        PlannedFile {
            relative: relative.into(),
            source: format!("/sdcard/{relative}"),
            size: size as u64,
            modified: 1_700_000_000,
        }
    }

    fn unpack(
        archive: &[u8],
        root: &Path,
        files: &[(&str, PlannedFile)],
    ) -> (AppResult<ArchiveResult>, Vec<u8>) {
        let planned = files.iter().map(|(path, file)| (*path, file)).collect();
        let mut stream = archive;
        let result = read_archive(
            &mut stream,
            &ArchiveTarget {
                root,
                planned: &planned,
                cancel: &AtomicBool::new(false),
                pause: &AtomicBool::new(false),
                counters: &LaneCounters::default(),
                share: &Share::default(),
            },
        );
        (result, stream.to_vec())
    }

    fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut tar = TarWriter::new(Vec::new());
        for (path, data) in entries {
            tar.write_file(path, data, 1_700_000_000).unwrap();
        }
        tar.finish().unwrap();
        tar.into_inner()
    }

    fn names_in(root: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(root)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// Asks for a pause once `after` bytes were read.
    struct PauseAfter<'a> {
        bytes: &'a [u8],
        after: usize,
        pause: &'a AtomicBool,
    }

    impl Read for PauseAfter<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let n = self.bytes.read(buffer)?;
            self.after = self.after.saturating_sub(n);
            self.pause.fetch_or(self.after == 0, Ordering::Relaxed);
            Ok(n)
        }
    }

    #[test]
    fn a_pause_keeps_the_whole_files_and_starts_no_other() {
        let dir = tempfile::tempdir().unwrap();
        let big = vec![7u8; BIG_FILE_BYTES as usize + 700];
        let bytes = archive(&[("a", b"one"), ("big", &big), ("c", b"three")]);
        let files = [
            ("a", planned("a", 3)),
            ("big", planned("big", big.len())),
            ("c", planned("c", 5)),
        ];
        let planned = files.iter().map(|(path, file)| (*path, file)).collect();
        let pause = AtomicBool::new(false);
        let mut stream = PauseAfter {
            bytes: &bytes,
            after: 1 << 20,
            pause: &pause,
        };
        let result = read_archive(
            &mut stream,
            &ArchiveTarget {
                root: dir.path(),
                planned: &planned,
                cancel: &AtomicBool::new(false),
                pause: &pause,
                counters: &LaneCounters::default(),
                share: &Share::default(),
            },
        )
        .unwrap();
        assert!(result.stopped && result.issues.is_empty());
        assert_eq!(names_in(dir.path()), ["a", "big"]);
        assert_eq!(std::fs::read(dir.path().join("big")).unwrap(), big);
    }

    #[test]
    fn writes_planned_files_with_their_pc_name_and_time() {
        let dir = tempfile::tempdir().unwrap();
        let long = format!("G/{}/زلدا 🎮.txt", "n".repeat(150));
        let big = vec![7u8; BIG_FILE_BYTES as usize + 700];
        let mut bytes = archive(&[
            ("G/CON", b"one"),
            (&long, b"long"),
            ("G/empty", b""),
            ("G/big.bin", &big),
        ]);
        bytes.extend(b"after");
        let files = [
            ("G/CON", planned("G/CON_", 3)),
            (long.as_str(), planned(&long, 4)),
            ("G/empty", planned("G/empty", 0)),
            ("G/big.bin", planned("G/big.bin", big.len())),
        ];
        let (result, rest) = unpack(&bytes, dir.path(), &files);
        let result = result.unwrap();
        assert_eq!(result.arrived.len(), 4, "{:?}", result.issues);
        // The exit status behind the archive stays in the stream.
        assert!(rest.ends_with(b"after"));
        let file = dir.path().join("G/CON_");
        assert_eq!(std::fs::read(&file).unwrap(), b"one");
        assert_eq!(
            std::fs::metadata(&file).unwrap().modified().unwrap(),
            time(1_700_000_000)
        );
        assert_eq!(
            std::fs::read(to_long_path(&dir.path().join(&long).to_string_lossy())).unwrap(),
            b"long"
        );
        assert_eq!(std::fs::read(dir.path().join("G/big.bin")).unwrap(), big);
    }

    #[test]
    fn never_writes_what_was_not_planned() {
        let outer = tempfile::tempdir().unwrap();
        let root = outer.path().join("in");
        std::fs::create_dir(&root).unwrap();
        let bytes = archive(&[("../evil", b"x"), ("other", b"y"), ("ok", b"z")]);
        let files = [("../evil", planned("../evil", 1)), ("ok", planned("ok", 1))];
        let (result, _) = unpack(&bytes, &root, &files);
        let result = result.unwrap();
        assert_eq!(result.arrived.len(), 1);
        assert_eq!(result.issues[0].code.as_deref(), Some(codes::PATH_UNSAFE));
        assert_eq!(names_in(&root), ["ok"]);
        assert_eq!(names_in(outer.path()), ["in"]);
    }

    #[test]
    fn a_cut_off_stream_leaves_no_half_file() {
        let dir = tempfile::tempdir().unwrap();
        let big = vec![1u8; BIG_FILE_BYTES as usize + 9];
        let bytes = archive(&[("a", b"whole"), ("b", &big)]);
        let files = [("a", planned("a", 5)), ("b", planned("b", big.len()))];
        let (result, _) = unpack(&bytes[..bytes.len() / 2], dir.path(), &files);
        assert_eq!(result.unwrap_err().code, codes::STREAM_FAILED);
        assert_eq!(names_in(dir.path()), ["a"]);
    }

    #[test]
    fn a_changed_file_is_listed_and_an_older_one_replaced() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a"), b"older and longer").unwrap();
        let bytes = archive(&[("a", b"new"), ("b", b"grown")]);
        let files = [("a", planned("a", 3)), ("b", planned("b", 2))];
        let (result, _) = unpack(&bytes, dir.path(), &files);
        let result = result.unwrap();
        assert_eq!(std::fs::read(dir.path().join("a")).unwrap(), b"new");
        assert_eq!(result.arrived.len(), 1);
        assert_eq!(result.issues[0].kind, FileIssueKind::Changed);
    }

    #[test]
    fn a_target_open_elsewhere_or_read_only_keeps_its_content() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["open", "ro"] {
            std::fs::write(dir.path().join(name), b"old").unwrap();
        }
        let ro = dir.path().join("ro");
        let mut permissions = std::fs::metadata(&ro).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&ro, permissions).unwrap();
        #[cfg(windows)]
        let _held = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(dir.path().join("open"))
                .unwrap()
        };
        let bytes = archive(&[("open", b"new"), ("ro", b"new")]);
        let files = [("open", planned("open", 3)), ("ro", planned("ro", 3))];
        let (result, _) = unpack(&bytes, dir.path(), &files);
        let mut issues = result.unwrap().issues;
        issues.sort_by(|a, b| a.path.cmp(&b.path));
        if cfg!(windows) {
            assert_eq!(issues[0].kind, FileIssueKind::Locked);
            assert_eq!(issues[1].kind, FileIssueKind::AccessDenied);
            assert_eq!(std::fs::read(&ro).unwrap(), b"old");
            assert_eq!(names_in(dir.path()), ["open", "ro"]);
        }
    }

    #[test]
    fn reads_big_sizes_and_refuses_damage() {
        let size = 20u64 << 30;
        let bytes = encode_header("a/b.bin", size, 5, EntryKind::File);
        let mut block: [u8; TAR_BLOCK_BYTES] = bytes.try_into().unwrap();
        let entry = parse_header(&block).unwrap().unwrap();
        assert_eq!((entry.path.as_str(), entry.size), ("a/b.bin", size));
        block[0] = b'z';
        assert_eq!(parse_header(&block).unwrap_err().code, codes::STREAM_FAILED);
        assert_eq!(parse_header(&[0; TAR_BLOCK_BYTES]).unwrap(), None);
    }

    #[test]
    fn a_very_long_name_gets_a_short_part_file() {
        let part = part_path(Path::new(&format!("d/{}", "x".repeat(254))));
        assert!(part.file_name().unwrap().len() < 40);
        assert_eq!(part_path(Path::new("d/a.txt")), Path::new("d/a.txt.hdpart"));
    }

    #[test]
    fn a_file_with_an_impossible_date_still_arrives() {
        let dir = tempfile::tempdir().unwrap();
        for modified in [i64::MAX, i64::MIN, 1 << 40] {
            let file = PlannedFile {
                modified,
                ..planned("a", 3)
            };
            let bytes = archive(&[("a", b"one")]);
            let (result, _) = unpack(&bytes, dir.path(), &[("a", file)]);
            assert_eq!(result.unwrap().arrived.len(), 1, "{modified}");
            assert_eq!(std::fs::read(dir.path().join("a")).unwrap(), b"one");
        }
    }

    #[test]
    fn a_size_no_file_can_have_ends_the_archive() {
        let mut header = [0u8; TAR_BLOCK_BYTES];
        header[..4].copy_from_slice(b"huge");
        header[156] = b'0';
        header[124..136].copy_from_slice(&[0x80, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255]);
        put_checksum(&mut header);
        assert_eq!(
            parse_header(&header).unwrap_err().code,
            codes::STREAM_FAILED
        );
    }

    fn put_checksum(block: &mut [u8]) {
        block[148..156].fill(b' ');
        let sum: u64 = block.iter().map(|b| u64::from(*b)).sum();
        block[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    }

    #[test]
    fn a_damaged_archive_never_writes_elsewhere_or_leaves_half_a_file() {
        let long = format!("{}/deep.bin", "folder-with-a-long-name/".repeat(6));
        let good = archive(&[
            ("a", b"one"),
            ("sub/b", &[7; 1500]),
            ("../out", b"evil"),
            (&long, b"far away"),
            ("empty", b""),
        ]);
        for_each_case(400, |noise| {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("root");
            std::fs::create_dir(&root).unwrap();
            let mut bad = noise.damage(&good);
            // Without this nearly every case would stop at the first checksum.
            for block in bad.as_chunks_mut::<TAR_BLOCK_BYTES>().0 {
                if block[257..262] == *b"ustar" && noise.below(4) > 0 {
                    put_checksum(block);
                }
            }
            let files = [
                ("a", planned("a", 3)),
                ("sub/b", planned("sub/b", 1500)),
                ("../out", planned("../out", 4)),
                (long.as_str(), planned(&long, 8)),
                ("empty", planned("empty", 0)),
            ];
            let (result, _) = unpack(&bad, &root, &files);
            assert_eq!(names_in(dir.path()), ["root"], "nothing beside the folder");
            for file in result.map(|r| r.arrived).unwrap_or_default() {
                let size = std::fs::metadata(root.join(&file.relative)).unwrap().len();
                assert_eq!(size, file.size, "{}", file.relative);
            }
            let half = |folder: &Path| {
                names_in(folder)
                    .iter()
                    .any(|n| n.ends_with(PART_FILE_SUFFIX))
            };
            assert!(!half(&root));
            assert!(!root.join("sub").is_dir() || !half(&root.join("sub")));
        });
    }
}
