//! Lists device sources, and what a PC folder already holds of them
//! (copyhare-docs: core/engines/transfers/scanner.md#scandevicesource).

use super::scanner::{ScanResult, seconds};
use super::verifier::chunked;
use crate::constants::transfers::STREAM_STALL_TIMEOUT;
use crate::enums::transfers::FileIssueKind;
use crate::errors::{AppResult, codes};
use crate::models::transfers::{
    DestinationListing, FileIssue, ListedFile, PlannedFile, PlannedFolder,
};
use crate::transports::adb::AdbRunner;
use crate::transports::disk::to_long_path;
use crate::utilities::common::paths::{quote_for_device_shell, safe_join};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

/// Threads asking Windows about files that may already be there.
const STAT_THREADS: usize = 8;

/// Lists `names`, all directly in `root` on the device, with everything below them. Links are not followed.
/// The second value holds the names that are not there.
pub fn scan_device_source(
    runner: &AdbRunner,
    serial: &str,
    root: &str,
    names: &[String],
    counted: &AtomicU64,
) -> AppResult<(ScanResult, Vec<String>)> {
    let quoted_root = quote_for_device_shell(root)?;
    let args = names
        .iter()
        // With "./" a name that starts with "-" is not read as an option.
        .map(|n| quote_for_device_shell(&format!("./{n}")))
        .collect::<AppResult<Vec<_>>>()?;
    // The messages are caught apart and come last: mixed in, one could land in the middle of a record.
    let prefix = format!("cd {quoted_root} && {{ E=$(find");
    let suffix = " -type d -printf 'd\\t0\\t%T@\\t%p\\0' -o -type f -printf 'f\\t%s\\t%T@\\t%p\\0' -o -printf 'l\\t0\\t0\\t%p\\0' 2>&1 1>&3); } 3>&1; printf 'e\\t%s\\0' \"$E\"";
    let mut scan = ScanResult::default();
    for command in chunked(&prefix, args.into_iter(), suffix) {
        let (output, _) = runner.shell_status_within(serial, &command, STREAM_STALL_TIMEOUT)?;
        let before = scan.files.len();
        parse_device_source(&output, root, &mut scan);
        counted.fetch_add((scan.files.len() - before) as u64, Ordering::Relaxed);
    }
    let missing = names
        .iter()
        .filter(|name| {
            !scan.files.iter().any(|f| f.relative == **name)
                && !scan.folders.iter().any(|f| f.relative == **name)
                && !scan.issues.iter().any(|i| i.path == **name)
        })
        .cloned()
        .collect();
    Ok((scan, missing))
}

fn parse_device_source(output: &str, root: &str, scan: &mut ScanResult) {
    let root = root.trim_end_matches('/');
    for record in output.split('\0') {
        if let Some(messages) = record.strip_prefix("e\t") {
            scan.issues.extend(unreadable(messages));
            continue;
        }
        let mut fields = record.splitn(4, '\t');
        let (Some(kind), Some(size), Some(time), Some(path)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let relative = path.strip_prefix("./").unwrap_or(path).to_string();
        if relative.is_empty() {
            continue;
        }
        let source = format!("{root}/{relative}");
        let modified = time
            .split('.')
            .next()
            .and_then(|t| t.parse().ok())
            .unwrap_or(0);
        if relative.contains(['\n', '\r']) {
            // Tar's list holds one name per line.
            scan.issues.push(FileIssue::new(
                relative,
                FileIssueKind::AccessDenied,
                Some(codes::PATH_UNSAFE),
            ));
            continue;
        }
        match kind {
            "d" => scan.folders.push(PlannedFolder {
                relative,
                source,
                modified,
            }),
            "f" => {
                if let Ok(size) = size.parse() {
                    scan.files.push(PlannedFile {
                        relative,
                        source,
                        size,
                        modified,
                    });
                }
            }
            "l" => scan
                .issues
                .push(FileIssue::new(relative, FileIssueKind::SkippedLink, None)),
            _ => {}
        }
    }
}

/// `find: './DCIM/x': Permission denied` as an issue; the quotes depend on the Android version.
fn unreadable(messages: &str) -> Vec<FileIssue> {
    messages
        .lines()
        .filter_map(|line| {
            let path = line
                .strip_prefix("find: ")?
                .strip_suffix(": Permission denied")?
                .trim_matches(['\'', '"'].as_slice());
            let path = path.strip_prefix("./").unwrap_or(path);
            Some(FileIssue::new(
                path,
                FileIssueKind::AccessDenied,
                Some(codes::ACCESS_DENIED),
            ))
        })
        .collect()
}

/// What `root` on the PC holds of `files`, keyed by their relative path. Asking Windows for each file
/// follows its own rules for upper and lower case.
pub fn list_local_targets(root: &str, files: &[PlannedFile]) -> DestinationListing {
    let base = to_long_path(root);
    let chunk = files.len().div_ceil(STAT_THREADS).max(1);
    let found = std::thread::scope(|scope| {
        let workers: Vec<_> = files
            .chunks(chunk)
            .map(|part| {
                let base = &base;
                scope.spawn(move || {
                    part.iter()
                        .filter_map(|file| {
                            let path = safe_join(base, &file.relative).ok()?;
                            // A link is not the file itself: its original may be what is copied.
                            let meta = std::fs::symlink_metadata(path)
                                .ok()
                                .filter(|m| m.is_file())?;
                            Some((
                                file.relative.clone(),
                                ListedFile {
                                    size: meta.len(),
                                    modified: seconds(&meta),
                                },
                            ))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap_or_default())
            .collect::<HashMap<_, _>>()
    });
    DestinationListing {
        exists: base.is_dir(),
        files: found,
        keeps_modified_time: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utilities::common::noise::for_each_case;

    #[test]
    fn reads_files_folders_links_and_messages() {
        let output = "d\t0\t5.5\t./G\0f\t12\t7.25\t./G/a\tb.txt\0l\t0\t0\t./G/link\0f\t1\t1\t./G/two\nlines\0e\tfind: './G/no': Permission denied\nfind: ./x: No such file or directory\0";
        let mut scan = ScanResult::default();
        parse_device_source(output, "/sdcard/", &mut scan);
        assert_eq!(scan.folders[0].source, "/sdcard/G");
        assert_eq!(scan.files.len(), 1);
        assert_eq!(scan.files[0].relative, "G/a\tb.txt");
        assert_eq!((scan.files[0].size, scan.files[0].modified), (12, 7));
        let issues: Vec<(&str, FileIssueKind)> = scan
            .issues
            .iter()
            .map(|i| (i.path.as_str(), i.kind))
            .collect();
        assert_eq!(
            issues,
            [
                ("G/link", FileIssueKind::SkippedLink),
                ("G/two\nlines", FileIssueKind::AccessDenied),
                ("G/no", FileIssueKind::AccessDenied),
            ]
        );
    }

    #[test]
    fn finds_local_files_under_the_planned_name() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("G")).unwrap();
        std::fs::write(dir.path().join("G/map.bin"), b"123").unwrap();
        let file = |relative: &str| PlannedFile {
            relative: relative.into(),
            source: String::new(),
            size: 3,
            modified: 0,
        };
        let name = if cfg!(windows) {
            "G/Map.bin"
        } else {
            "G/map.bin"
        };
        let files = [file(name), file("G"), file("G/none"), file("../x")];
        let listing = list_local_targets(&dir.path().to_string_lossy(), &files);
        assert!(listing.exists);
        assert_eq!(listing.files.len(), 1);
        assert_eq!(listing.files[name].size, 3);
    }

    #[test]
    fn a_damaged_listing_never_gives_an_empty_or_broken_name() {
        let good = "d\t0\t1797562102.1\t./DCIM\0f\t120\t1797562102.106\t./DCIM/a b.jpg\0l\t0\t0\t./DCIM/link\0f\t7\t0\t./DCIM/\u{633}.txt\0e\tfind: './DCIM/x': Permission denied\0";
        for_each_case(20_000, |noise| {
            let mut scan = ScanResult::default();
            parse_device_source(&noise.damage_text(good), "/sdcard", &mut scan);
            for file in &scan.files {
                assert!(!file.relative.contains(['\n', '\r', '\0']));
                assert!(!file.relative.is_empty());
            }
        });
    }
}
