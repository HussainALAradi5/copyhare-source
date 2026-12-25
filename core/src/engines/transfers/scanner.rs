//! Walks the sources and lists the destination (copyhare-docs: core/engines/transfers/scanner.md).

use crate::constants::transfers::STREAM_STALL_TIMEOUT;
use crate::enums::transfers::FileIssueKind;
use crate::errors::{AppError, AppResult, codes};
use crate::models::transfers::{
    DestinationListing, FileIssue, ListedFile, PlannedFile, PlannedFolder,
};
use crate::transports::adb::AdbRunner;
use crate::transports::disk::to_long_path;
use crate::utilities::common::paths::quote_for_device_shell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::UNIX_EPOCH;

/// Directory readers walking the sources at once; parallel opens hide antivirus and disk latency.
const WALKERS: usize = 8;

/// Everything the source walk found.
#[derive(Debug, Default)]
pub struct ScanResult {
    pub files: Vec<PlannedFile>,
    pub folders: Vec<PlannedFolder>,
    pub issues: Vec<FileIssue>,
}

impl ScanResult {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

/// One folder waiting to be read: its full path and its path inside the archive.
struct Pending {
    full: String,
    relative: String,
}

#[derive(Default)]
struct Shared {
    queue: VecDeque<Pending>,
    busy: usize,
    result: ScanResult,
}

/// Walks PC sources with parallel readers. Each source's own name leads its paths. Links are not followed;
/// hidden files are copied unless `skip_hidden`. `counted` goes up as files are found ("Checking… 41,067").
pub fn scan_source(
    sources: &[String],
    exclude: &[String],
    skip_hidden: bool,
    counted: &AtomicU64,
) -> AppResult<ScanResult> {
    let state = Mutex::new(Shared::default());
    let wake = Condvar::new();
    {
        let mut shared = state.lock().unwrap_or_else(|e| e.into_inner());
        for source in sources {
            let source = source.trim_end_matches(['\\', '/']);
            let long = to_long_path(source);
            let meta = std::fs::symlink_metadata(&long).map_err(|_| {
                AppError::new(
                    codes::SOURCE_MISSING,
                    format!("{source} is not there any more"),
                )
            })?;
            let name = Path::new(source)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| source.replace([':', '\\'], ""));
            if excluded(&name, exclude) {
                continue;
            }
            if meta.is_dir() {
                shared.result.folders.push(PlannedFolder {
                    relative: name.clone(),
                    source: source.to_string(),
                    modified: seconds(&meta),
                });
                shared.queue.push_back(Pending {
                    full: source.to_string(),
                    relative: name,
                });
            } else {
                shared.result.files.push(PlannedFile {
                    relative: name,
                    source: source.to_string(),
                    size: meta.len(),
                    modified: seconds(&meta),
                });
                counted.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    std::thread::scope(|scope| {
        for _ in 0..WALKERS {
            scope.spawn(|| walk(&state, &wake, exclude, skip_hidden, counted));
        }
    });
    let mut result = state.into_inner().unwrap_or_else(|e| e.into_inner()).result;
    result.files.sort_by(|a, b| a.relative.cmp(&b.relative));
    result.folders.sort_by(|a, b| a.relative.cmp(&b.relative));
    Ok(result)
}

fn walk(
    state: &Mutex<Shared>,
    wake: &Condvar,
    exclude: &[String],
    skip_hidden: bool,
    counted: &AtomicU64,
) {
    loop {
        let job = {
            let mut shared = state.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(job) = shared.queue.pop_front() {
                    shared.busy += 1;
                    break job;
                }
                if shared.busy == 0 {
                    wake.notify_all();
                    return;
                }
                shared = wake.wait(shared).unwrap_or_else(|e| e.into_inner());
            }
        };
        let mut found = ScanResult::default();
        let mut more = Vec::new();
        read_folder(&job, exclude, skip_hidden, &mut found, &mut more);
        counted.fetch_add(found.files.len() as u64, Ordering::Relaxed);
        let mut shared = state.lock().unwrap_or_else(|e| e.into_inner());
        shared.result.files.append(&mut found.files);
        shared.result.folders.append(&mut found.folders);
        shared.result.issues.append(&mut found.issues);
        shared.queue.extend(more);
        shared.busy -= 1;
        wake.notify_all();
    }
}

fn read_folder(
    job: &Pending,
    exclude: &[String],
    skip_hidden: bool,
    found: &mut ScanResult,
    more: &mut Vec<Pending>,
) {
    let entries = match std::fs::read_dir(to_long_path(&job.full)) {
        Ok(entries) => entries,
        Err(_) => {
            found.issues.push(FileIssue::new(
                &job.relative,
                FileIssueKind::AccessDenied,
                Some(codes::ACCESS_DENIED),
            ));
            return;
        }
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let relative = format!("{}/{name}", job.relative);
        if excluded(&relative, exclude) {
            continue;
        }
        let full = format!("{}\\{name}", job.full.trim_end_matches('\\'));
        let Ok(meta) = entry.metadata() else {
            found.issues.push(FileIssue::new(
                &relative,
                FileIssueKind::AccessDenied,
                Some(codes::ACCESS_DENIED),
            ));
            continue;
        };
        if meta.file_type().is_symlink() || is_reparse_point(&meta) {
            found
                .issues
                .push(FileIssue::new(&relative, FileIssueKind::SkippedLink, None));
            continue;
        }
        if skip_hidden && is_hidden(&meta) {
            found.issues.push(FileIssue::new(
                &relative,
                FileIssueKind::SkippedHidden,
                None,
            ));
            continue;
        }
        if meta.is_dir() {
            found.folders.push(PlannedFolder {
                relative: relative.clone(),
                source: full.clone(),
                modified: seconds(&meta),
            });
            more.push(Pending { full, relative });
        } else {
            found.files.push(PlannedFile {
                relative,
                source: full,
                size: meta.len(),
                modified: seconds(&meta),
            });
        }
    }
}

/// True when `relative` or a folder above it was deselected.
pub(crate) fn excluded(relative: &str, exclude: &[String]) -> bool {
    exclude.iter().any(|x| {
        let x = x.trim_matches('/');
        relative == x || relative.starts_with(&format!("{x}/"))
    })
}

pub(crate) fn seconds(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

#[cfg(windows)]
fn is_hidden(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    meta.file_attributes() & (HIDDEN | SYSTEM) != 0
}

#[cfg(not(windows))]
fn is_hidden(_meta: &std::fs::Metadata) -> bool {
    false
}

#[cfg(windows)]
fn is_reparse_point(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const REPARSE_POINT: u32 = 0x400;
    meta.file_attributes() & REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse_point(_meta: &std::fs::Metadata) -> bool {
    false
}

/// Lists every file under a device folder in one command, NUL-separated, relative to the folder.
pub fn device_tree_command(quoted_root: &str) -> String {
    format!(
        "if [ -d {quoted_root} ]; then cd {quoted_root} && find . -type f -printf 'f\\t%s\\t%T@\\t%p\\0'; echo __HD_EXISTS__; fi"
    )
}

/// Parses `device_tree_command` output.
pub fn parse_device_tree(output: &str) -> DestinationListing {
    let exists = output.contains("__HD_EXISTS__");
    let files = output
        .split('\0')
        .filter_map(|record| {
            let mut fields = record.trim_start_matches('\n').splitn(4, '\t');
            if fields.next()? != "f" {
                return None;
            }
            let size = fields.next()?.parse::<u64>().ok()?;
            let modified = fields
                .next()?
                .split('.')
                .next()?
                .parse::<i64>()
                .unwrap_or(0);
            let path = fields.next()?;
            let path = path.strip_prefix("./").unwrap_or(path);
            (!path.is_empty()).then(|| (path.to_string(), ListedFile { size, modified }))
        })
        .collect::<HashMap<_, _>>();
    DestinationListing {
        exists,
        files,
        keeps_modified_time: false,
    }
}

/// Lists the files under each top-level name inside `root`, and the names already in `root`
/// (`t` records), so Keep both can pick a free name. Missing paths are silent.
pub fn device_targets_command(quoted_root: &str, quoted_names: &[String]) -> String {
    format!(
        "if [ -d {quoted_root} ]; then cd {quoted_root} && printf '__HD_EXISTS__\\0' && find . -mindepth 1 -maxdepth 1 -printf 't\\t0\\t0\\t%f\\0' && find {} -type f -printf 'f\\t%s\\t%T@\\t%p\\0' 2>/dev/null; fi",
        quoted_names.join(" ")
    )
}

/// The names `device_targets_command` found directly in the root.
pub fn parse_top_names(output: &str) -> HashSet<String> {
    output
        .split('\0')
        .filter_map(|record| {
            let mut fields = record.trim_start_matches('\n').splitn(4, '\t');
            (fields.next()? == "t").then_some(())?;
            fields.nth(2).map(str::to_string)
        })
        .collect()
}

/// What the device holds for a transfer into `root`: the files under each source's name, and the
/// names already in `root`. `keeps_modified_time` is set by the caller.
pub fn list_device_targets(
    runner: &AdbRunner,
    serial: &str,
    root: &str,
    names: &[String],
) -> AppResult<(DestinationListing, HashSet<String>)> {
    let quoted_root = quote_for_device_shell(root)?;
    let quoted = names
        .iter()
        .map(|n| quote_for_device_shell(n))
        .collect::<AppResult<Vec<_>>>()?;
    let (output, _) = runner.shell_status_within(
        serial,
        &device_targets_command(&quoted_root, &quoted),
        STREAM_STALL_TIMEOUT,
    )?;
    Ok((parse_device_tree(&output), parse_top_names(&output)))
}

/// What the device holds under `root` (a real device path). `keeps_modified_time` is set by the caller.
pub fn list_device_destination(
    runner: &AdbRunner,
    serial: &str,
    root: &str,
) -> AppResult<DestinationListing> {
    let quoted = quote_for_device_shell(root)?;
    let (output, status) =
        runner.shell_status_within(serial, &device_tree_command(&quoted), STREAM_STALL_TIMEOUT)?;
    if status != Some(0) && !output.contains("__HD_EXISTS__") && !output.is_empty() {
        tracing::warn!(root, status, "device listing ended badly");
    }
    Ok(parse_device_tree(&output))
}

/// Whether files written under `folder` keep a modified time we set: touches a hidden probe to a
/// known time, reads it back next to the device's own reading of that time, and removes it.
pub fn probe_keeps_modified_time(runner: &AdbRunner, serial: &str, folder: &str) -> bool {
    let Ok(quoted) =
        quote_for_device_shell(&format!("{}/.copyhare-probe", folder.trim_end_matches('/')))
    else {
        return false;
    };
    let command = format!(
        "touch {quoted} && touch -m -d '2001-02-03 04:05:06' {quoted} && find {quoted} -printf '%T@ ' && date -d '2001-02-03 04:05:06' +%s; rm -f {quoted}"
    );
    match runner.shell_status(serial, &command) {
        Ok((output, Some(0))) => {
            let numbers: Vec<i64> = output
                .split_whitespace()
                .filter_map(|n| n.split('.').next()?.parse().ok())
                .collect();
            matches!(numbers.as_slice(), [read, expected] if (read - expected).abs() <= 2)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utilities::common::noise::for_each_case;

    #[test]
    fn walks_folders_with_the_source_name_first() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("Game");
        std::fs::create_dir_all(game.join("Sub/Empty")).unwrap();
        std::fs::write(game.join("a.bin"), b"12345").unwrap();
        std::fs::write(game.join("Sub/b.bin"), b"1").unwrap();
        std::fs::create_dir_all(game.join("Skip")).unwrap();
        std::fs::write(game.join("Skip/c.bin"), b"1").unwrap();
        let counted = AtomicU64::new(0);
        let result = scan_source(
            &[game.to_string_lossy().into_owned()],
            &["Game/Skip".into()],
            false,
            &counted,
        )
        .unwrap();
        let files: Vec<&str> = result.files.iter().map(|f| f.relative.as_str()).collect();
        assert_eq!(files, ["Game/Sub/b.bin", "Game/a.bin"]);
        let folders: Vec<&str> = result.folders.iter().map(|f| f.relative.as_str()).collect();
        assert_eq!(folders, ["Game", "Game/Sub", "Game/Sub/Empty"]);
        assert_eq!(result.bytes(), 6);
        assert_eq!(counted.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn a_missing_source_is_an_error() {
        let counted = AtomicU64::new(0);
        let error = scan_source(&["Z:\\nope\\gone".into()], &[], false, &counted).unwrap_err();
        assert_eq!(error.code, codes::SOURCE_MISSING);
    }

    #[test]
    fn parses_the_device_tree() {
        let output = "f\t5\t1700000000.5\t./Game/a.bin\0f\t0\t1700000001.0\t./Game/with\ttab\0\n__HD_EXISTS__\n";
        let listing = parse_device_tree(output);
        assert!(listing.exists);
        assert_eq!(
            listing.files["Game/a.bin"],
            ListedFile {
                size: 5,
                modified: 1_700_000_000
            }
        );
        assert_eq!(listing.files["Game/with\ttab"].size, 0);
        assert!(!parse_device_tree("").exists);
    }

    #[test]
    fn parses_targets_and_top_names() {
        let output = "__HD_EXISTS__\0t\t0\t0\tGame\0t\t0\t0\tGame (2)\0f\t3\t1.0\tGame/a\0";
        let listing = parse_device_tree(output);
        assert!(listing.exists);
        assert_eq!(listing.files.len(), 1);
        let tops = parse_top_names(output);
        assert!(tops.contains("Game") && tops.contains("Game (2)") && tops.len() == 2);
    }

    #[test]
    fn a_damaged_target_listing_never_breaks_the_plan() {
        let good = "__HD_EXISTS__\0t\t0\t0\tswitch\0f\t120\t1797562102.106\tswitch/a b\0f\t7\t0\tswitch/c\0";
        for_each_case(20_000, |noise| {
            let bad = noise.damage_text(good);
            assert!(!parse_device_tree(&bad).files.contains_key(""));
            let _ = parse_top_names(&bad);
        });
    }
}
