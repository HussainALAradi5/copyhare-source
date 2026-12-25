//! Checks what arrived (copyhare-docs: core/engines/transfers/verifier.md).

use super::pull_lane::entry_path;
use super::scanner::parse_device_tree;
use crate::constants::devices::ADB_LONG_COMMAND_TIMEOUT;
use crate::constants::transfers::STREAM_STALL_TIMEOUT;
use crate::enums::transfers::FileIssueKind;
use crate::errors::{AppResult, codes};
use crate::models::transfers::{DestinationListing, FileIssue, PlannedFile};
use crate::transports::adb::AdbRunner;
use crate::transports::disk::to_long_path;
use crate::utilities::common::paths::quote_for_device_shell;
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap};
use std::io::Read;

/// Longest shell command sent at once (the server request limit is 64 KB).
const COMMAND_BUDGET: usize = 48 * 1024;
const HASH_READERS: usize = 4;

/// Files present with their planned size, and a `Mismatch` issue for each one that is not.
/// Files the readers already marked (changed, locked, …) are left out of both.
pub fn compare_sizes(
    files: &[PlannedFile],
    listing: &DestinationListing,
    marked: &[FileIssue],
) -> (Vec<PlannedFile>, Vec<FileIssue>) {
    let marked: BTreeSet<&str> = marked.iter().map(|i| i.path.as_str()).collect();
    let mut matched = Vec::with_capacity(files.len());
    let mut mismatches = Vec::new();
    for file in files {
        if marked.contains(file.relative.as_str()) {
            continue;
        }
        match listing.files.get(&file.relative) {
            Some(there) if there.size == file.size => matched.push(file.clone()),
            _ => mismatches.push(FileIssue::new(
                &file.relative,
                FileIssueKind::Mismatch,
                Some(codes::VERIFY_FAILED),
            )),
        }
    }
    (matched, mismatches)
}

/// Splits quoted arguments into commands that stay under the budget.
pub(crate) fn chunked(
    prefix: &str,
    args: impl Iterator<Item = String>,
    suffix: &str,
) -> Vec<String> {
    let mut commands = Vec::new();
    let mut current = String::new();
    for arg in args {
        if !current.is_empty()
            && current.len() + arg.len() + prefix.len() + suffix.len() > COMMAND_BUDGET
        {
            commands.push(format!("{prefix}{current}{suffix}"));
            current.clear();
        }
        current.push(' ');
        current.push_str(&arg);
    }
    if !current.is_empty() {
        commands.push(format!("{prefix}{current}{suffix}"));
    }
    commands
}

/// Lists only the folders `files` sit in (one level each), relative to `root`: cheaper than the whole
/// tree for a move batch.
pub fn list_folders_of(
    runner: &AdbRunner,
    serial: &str,
    root: &str,
    files: &[PlannedFile],
) -> AppResult<DestinationListing> {
    let folders: BTreeSet<&str> = files
        .iter()
        .map(|f| {
            f.relative
                .rsplit_once('/')
                .map_or(".", |(parent, _)| parent)
        })
        .collect();
    let quoted_root = quote_for_device_shell(root)?;
    let args = folders
        .into_iter()
        .map(quote_for_device_shell)
        .collect::<AppResult<Vec<_>>>()?;
    let mut listing = DestinationListing {
        exists: true,
        ..DestinationListing::default()
    };
    let prefix = format!("cd {quoted_root} && find");
    let suffix = " -maxdepth 1 -type f -printf 'f\\t%s\\t%T@\\t%p\\0'";
    for command in chunked(&prefix, args.into_iter(), suffix) {
        // `find` prints steadily: silence this long means the device stopped answering.
        let (output, _) = runner.shell_status_within(serial, &command, STREAM_STALL_TIMEOUT)?;
        listing.files.extend(parse_device_tree(&output).files);
    }
    Ok(listing)
}

/// SHA-256 of each file on the PC and on the device; a `Mismatch` for each difference.
pub fn hash_compare(
    runner: &AdbRunner,
    serial: &str,
    root: &str,
    files: &[PlannedFile],
) -> AppResult<Vec<FileIssue>> {
    let local = hash_local(files);
    let device = hash_device(runner, serial, root, files)?;
    Ok(files
        .iter()
        .zip(local)
        .filter(|(file, mine)| mine.is_none() || device.get(&file.relative) != mine.as_ref())
        .map(|(file, _)| {
            FileIssue::new(
                &file.relative,
                FileIssueKind::Mismatch,
                Some(codes::VERIFY_FAILED),
            )
        })
        .collect())
}

/// The same between two folders of the PC.
pub fn hash_compare_local(target_root: &str, files: &[PlannedFile]) -> Vec<FileIssue> {
    let copies = hash_local(&copies_of(target_root, files, |f| f.relative.clone()));
    let originals = hash_local(files);
    files
        .iter()
        .zip(originals.into_iter().zip(copies))
        .filter(|(_, (original, copy))| original.is_none() || original != copy)
        .map(|(file, _)| {
            FileIssue::new(
                &file.relative,
                FileIssueKind::Mismatch,
                Some(codes::VERIFY_FAILED),
            )
        })
        .collect()
}

/// The copies of `files` on the PC, as files to read.
fn copies_of(
    target_root: &str,
    files: &[PlannedFile],
    relative: impl Fn(&PlannedFile) -> String,
) -> Vec<PlannedFile> {
    let root = target_root.trim_end_matches(['\\', '/']);
    files
        .iter()
        .map(|f| PlannedFile {
            relative: relative(f),
            source: format!("{root}/{}", f.relative),
            ..f.clone()
        })
        .collect()
}

/// The same after a copy from a device: the originals are below `source_root` on it, the copies below
/// `target_root` on the PC.
pub fn hash_compare_pulled(
    runner: &AdbRunner,
    serial: &str,
    source_root: &str,
    target_root: &str,
    files: &[PlannedFile],
) -> AppResult<Vec<FileIssue>> {
    let pairs = copies_of(target_root, files, |f| {
        entry_path(&f.source, source_root).to_string()
    });
    let copies = hash_local(&pairs);
    let originals = hash_device(runner, serial, source_root, &pairs)?;
    Ok(files
        .iter()
        .zip(&pairs)
        .zip(copies)
        .filter(|((_, pair), copy)| {
            copy.is_none() || originals.get(&pair.relative) != copy.as_ref()
        })
        .map(|((file, _), _)| {
            FileIssue::new(
                &file.relative,
                FileIssueKind::Mismatch,
                Some(codes::VERIFY_FAILED),
            )
        })
        .collect())
}

fn hash_local(files: &[PlannedFile]) -> Vec<Option<String>> {
    let mut hashes = vec![None; files.len()];
    let chunk = files.len().div_ceil(HASH_READERS).max(1);
    std::thread::scope(|scope| {
        for (part, out) in files.chunks(chunk).zip(hashes.chunks_mut(chunk)) {
            scope.spawn(move || {
                for (file, slot) in part.iter().zip(out.iter_mut()) {
                    *slot = sha256_file(&file.source);
                }
            });
        }
    });
    hashes
}

pub fn sha256_file(source: &str) -> Option<String> {
    let mut handle = std::fs::File::open(to_long_path(source)).ok()?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        match handle.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => hasher.update(&buffer[..n]),
            Err(_) => return None,
        }
    }
    Some(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hash_device(
    runner: &AdbRunner,
    serial: &str,
    root: &str,
    files: &[PlannedFile],
) -> AppResult<HashMap<String, String>> {
    let quoted_root = quote_for_device_shell(root)?;
    let args = files
        .iter()
        .map(|f| quote_for_device_shell(&f.relative))
        .collect::<AppResult<Vec<_>>>()?;
    let mut hashes = HashMap::new();
    for command in chunked(
        &format!("cd {quoted_root} && sha256sum --"),
        args.into_iter(),
        "",
    ) {
        let (output, _) = runner.shell_status_within(serial, &command, ADB_LONG_COMMAND_TIMEOUT)?;
        hashes.extend(parse_sha256sum(&output));
    }
    Ok(hashes)
}

/// `<hash>  <path>` per line; lines `sha256sum` escaped (leading `\`) are left out and so mismatch.
pub fn parse_sha256sum(output: &str) -> HashMap<String, String> {
    output
        .lines()
        .filter(|line| !line.starts_with('\\'))
        .filter_map(|line| {
            let (hash, path) = line.split_once("  ")?;
            (hash.len() == 64).then(|| (path.to_string(), hash.to_lowercase()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::transfers::ListedFile;

    fn file(relative: &str, size: u64) -> PlannedFile {
        PlannedFile {
            relative: relative.into(),
            source: String::new(),
            size,
            modified: 0,
        }
    }

    #[test]
    fn sizes_decide_and_marked_files_stay_out() {
        let mut listing = DestinationListing::default();
        listing.files.insert(
            "G/a".into(),
            ListedFile {
                size: 3,
                modified: 0,
            },
        );
        listing.files.insert(
            "G/b".into(),
            ListedFile {
                size: 1,
                modified: 0,
            },
        );
        let marked = [FileIssue::new("G/c", FileIssueKind::Changed, None)];
        let (ok, bad) = compare_sizes(
            &[
                file("G/a", 3),
                file("G/b", 2),
                file("G/c", 1),
                file("G/d", 1),
            ],
            &listing,
            &marked,
        );
        assert_eq!(ok.len(), 1);
        let bad: Vec<&str> = bad.iter().map(|i| i.path.as_str()).collect();
        assert_eq!(bad, ["G/b", "G/d"]);
    }

    #[test]
    fn hashes_match_sha256sum() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.txt");
        std::fs::write(&path, b"abc").unwrap();
        assert_eq!(
            sha256_file(&path.to_string_lossy()).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let parsed = parse_sha256sum(
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  G/a b.txt\n\\abc  G/x\\ny\n",
        );
        assert_eq!(parsed.len(), 1);
        assert!(parsed.contains_key("G/a b.txt"));
    }

    #[test]
    fn long_argument_lists_split() {
        let args = (0..5_000).map(|i| format!("'G/file-number-{i}.bin'"));
        let commands = chunked("cd x && find", args, " -maxdepth 1");
        assert!(commands.len() > 1);
        assert!(
            commands
                .iter()
                .all(|c| c.len() <= COMMAND_BUDGET + 64 && c.ends_with(" -maxdepth 1"))
        );
    }
}
