//! Browse rules that need no device or disk: names, order, device listing output, restricted paths.

use crate::constants::browse::{
    DEVICE_INTERNAL_REAL, DEVICE_INTERNAL_ROOT, DEVICE_PROTECTED_PATHS, NAME_MAX_LENGTH,
    RESTRICTED_DEVICE_PATHS, RESTRICTED_FROM_ANDROID, WINDOWS_FORBIDDEN_CHARS,
    WINDOWS_RESERVED_NAMES,
};
use crate::errors::{AppError, AppResult, codes};
use crate::models::browse::FileEntry;
use chrono::{DateTime, Utc};
use std::cmp::Ordering;

/// The one shell command that lists a device folder: type, size, modified time, and name per entry,
/// each entry ended by NUL so names with spaces, quotes, tabs, or line breaks parse.
pub fn device_list_command(quoted_folder_with_slash: &str) -> String {
    format!(
        "find {quoted_folder_with_slash} -mindepth 1 -maxdepth 1 \\( -type d -printf 'd\\t0\\t%T@\\t%f\\0' \\) -o \\( ! -type d -printf 'f\\t%s\\t%T@\\t%f\\0' \\)"
    )
}

/// Trims a new file or folder name and checks it; `windows` adds the PC and drive rules.
pub fn validate_name(name: &str, windows: bool) -> AppResult<String> {
    let name = name.trim();
    let invalid = |why: &str| Err(AppError::new(codes::NAME_INVALID, why.to_string()));
    if name.is_empty() || name == "." || name == ".." {
        return invalid("The name is empty");
    }
    if name.contains(['/', '\0']) {
        return invalid("Names cannot hold / or NUL");
    }
    if name.chars().count() > NAME_MAX_LENGTH {
        return invalid("The name is longer than 255 characters");
    }
    if windows {
        if name.contains(WINDOWS_FORBIDDEN_CHARS) || name.chars().any(|c| (c as u32) < 32) {
            return invalid("Windows names cannot hold \\ : * ? \" < > |");
        }
        let stem = name.split('.').next().unwrap_or(name).trim_end();
        if WINDOWS_RESERVED_NAMES
            .iter()
            .any(|r| r.eq_ignore_ascii_case(stem))
        {
            return invalid("Windows reserves this name");
        }
        if name.ends_with('.') {
            return invalid("Windows names cannot end with a dot");
        }
    }
    Ok(name.to_string())
}

/// Natural order without case: `file2` before `file10`.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut digits = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        digits.push(c);
                        it.next();
                    }
                    digits
                };
                let (da, db) = (take(&mut a), take(&mut b));
                let (ta, tb) = (da.trim_start_matches('0'), db.trim_start_matches('0'));
                let order = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let order = x.to_lowercase().cmp(y.to_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
                a.next();
                b.next();
            }
        }
    }
}

/// Folders first, then names in natural order.
pub fn sort_entries(entries: &mut [FileEntry]) {
    entries.sort_by(|x, y| {
        y.is_folder
            .cmp(&x.is_folder)
            .then_with(|| natural_cmp(&x.name, &y.name))
            .then_with(|| x.name.cmp(&y.name))
    });
}

/// Parses `device_list_command` output for `folder`; leaves dot-names out unless `show_hidden`.
pub fn parse_device_listing(
    output: &str,
    folder: &str,
    show_hidden: bool,
    read_only: bool,
) -> Vec<FileEntry> {
    let mut entries: Vec<FileEntry> = output
        .split('\0')
        .filter_map(|record| {
            let mut fields = record.trim_start_matches('\n').splitn(4, '\t');
            let kind = fields.next()?;
            let size = fields.next()?.parse::<u64>().unwrap_or(0);
            let modified = fields.next()?;
            let name = fields.next()?;
            if name.is_empty() || !(kind == "d" || kind == "f") {
                return None;
            }
            let is_hidden = name.starts_with('.');
            if is_hidden && !show_hidden {
                return None;
            }
            Some(FileEntry {
                name: name.to_string(),
                path: device_join(folder, name),
                is_folder: kind == "d",
                size: if kind == "d" { 0 } else { size },
                modified_at: parse_epoch(modified),
                is_hidden,
                is_read_only: read_only,
            })
        })
        .collect();
    sort_entries(&mut entries);
    entries
}

/// `1797562102.106997805` (toybox prints the fraction without leading zeros; only seconds are kept).
fn parse_epoch(text: &str) -> Option<DateTime<Utc>> {
    let seconds = text.split('.').next()?.parse::<i64>().ok()?;
    DateTime::from_timestamp(seconds, 0)
}

/// Joins a device folder and a name with one slash.
pub fn device_join(folder: &str, name: &str) -> String {
    format!("{}/{name}", folder.trim_end_matches('/'))
}

/// The folder above a device path, or `None` at a storage root.
pub fn device_parent(path: &str, roots: &[String]) -> Option<String> {
    let path = normalize_device_path(path);
    if roots.iter().any(|r| normalize_device_path(r) == path) {
        return None;
    }
    let (parent, _) = path.rsplit_once('/')?;
    (!parent.is_empty()).then(|| parent.to_string())
}

/// No trailing slash, and `/storage/emulated/0` shown as `/sdcard`.
pub fn normalize_device_path(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    let trimmed = if trimmed.is_empty() { "/" } else { trimmed };
    match trimmed.strip_prefix(DEVICE_INTERNAL_REAL) {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            format!("{DEVICE_INTERNAL_ROOT}{rest}")
        }
        _ => trimmed.to_string(),
    }
}

/// The storage root a device path lives under, the longest match first.
pub fn device_root_of<'a>(path: &str, roots: &'a [String]) -> Option<&'a String> {
    let path = normalize_device_path(path);
    roots
        .iter()
        .filter(|root| {
            let root = normalize_device_path(root);
            path == root || path.starts_with(&format!("{root}/"))
        })
        .max_by_key(|root| root.len())
}

/// Under `Android/data` or `Android/obb` of a storage root on Android 11 and later.
pub fn is_restricted_device_path(path: &str, roots: &[String], android_major: Option<u32>) -> bool {
    if android_major.is_none_or(|v| v < RESTRICTED_FROM_ANDROID) {
        return false;
    }
    let path = normalize_device_path(path);
    let Some(root) = device_root_of(&path, roots) else {
        return false;
    };
    let root = normalize_device_path(root);
    let rest = path[root.len()..].trim_start_matches('/');
    RESTRICTED_DEVICE_PATHS.iter().any(|restricted| {
        rest.eq_ignore_ascii_case(restricted)
            || rest
                .to_ascii_lowercase()
                .starts_with(&format!("{}/", restricted.to_ascii_lowercase()))
    })
}

/// A device path a delete or rename may never target: `/`, `/storage`, or a storage root.
pub fn is_protected_device_path(path: &str, roots: &[String]) -> bool {
    let path = normalize_device_path(path);
    DEVICE_PROTECTED_PATHS.contains(&path.as_str())
        || roots.iter().any(|r| normalize_device_path(r) == path)
}

/// The major Android version from `ro.build.version.release` (`14`, `8.1.0`).
pub fn android_major(version: Option<&str>) -> Option<u32> {
    version?.split('.').next()?.trim().parse().ok()
}

/// Maps a device command's own message to a code.
pub fn device_error(output: &str, missing: &'static str) -> AppError {
    let text = output.to_lowercase();
    let code = if text.contains("no such file") {
        missing
    } else if text.contains("permission denied") || text.contains("operation not permitted") {
        codes::FOLDER_ACCESS_DENIED
    } else if text.contains("file exists") {
        codes::NAME_TAKEN
    } else if text.contains("read-only") {
        codes::DEVICE_PATH_RESTRICTED
    } else {
        codes::ADB_COMMAND_FAILED
    };
    AppError::new(code, output.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utilities::common::noise::for_each_case;

    fn roots() -> Vec<String> {
        vec!["/sdcard".into(), "/storage/1A2B-3C4D".into()]
    }

    #[test]
    fn names_are_checked_for_each_side() {
        assert_eq!(validate_name("  Games ", true).unwrap(), "Games");
        for bad in [
            "", " ", ".", "..", "a/b", "CON", "nul.txt", "a:b", "what?", "dot.",
        ] {
            assert_eq!(
                validate_name(bad, true).unwrap_err().code,
                codes::NAME_INVALID,
                "{bad}"
            );
        }
        assert!(validate_name("a:b", false).is_ok());
        assert!(validate_name("CON", false).is_ok());
        assert!(validate_name(&"x".repeat(256), false).is_err());
    }

    #[test]
    fn natural_order_ignores_case_and_reads_numbers() {
        let mut names = vec!["file10", "File2", "file1", "a", "B", "file02b"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, ["a", "B", "file1", "File2", "file02b", "file10"]);
    }

    #[test]
    fn parses_device_listing_with_awkward_names() {
        let output = "f\t3452\t1797562102.106997805\ta b.txt\0d\t0\t1797562126.6\tdir one\0\
                      f\t0\t1797562102.9\tit's\ttab.txt\0f\t0\t1\t.hidden\0f\t9\t5\tline\nbreak\0";
        let entries = parse_device_listing(output, "/sdcard/x/", false, false);
        let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            ["dir one", "a b.txt", "it's\ttab.txt", "line\nbreak"]
        );
        assert!(entries[0].is_folder && entries[0].size == 0);
        assert_eq!(entries[1].path, "/sdcard/x/a b.txt");
        assert_eq!(entries[1].size, 3452);
        assert_eq!(entries[1].modified_at.unwrap().timestamp(), 1_797_562_102);
        assert_eq!(
            parse_device_listing(output, "/sdcard/x", true, true).len(),
            5
        );
        assert!(parse_device_listing(output, "/x", true, true)[0].is_read_only);
    }

    #[test]
    fn restricted_paths_follow_android_version() {
        let r = roots();
        assert!(is_restricted_device_path(
            "/sdcard/Android/data",
            &r,
            Some(14)
        ));
        assert!(is_restricted_device_path(
            "/storage/emulated/0/Android/obb/x",
            &r,
            Some(11)
        ));
        assert!(is_restricted_device_path(
            "/storage/1A2B-3C4D/Android/data/a",
            &r,
            Some(13)
        ));
        assert!(!is_restricted_device_path(
            "/sdcard/Android/media",
            &r,
            Some(14)
        ));
        assert!(!is_restricted_device_path(
            "/sdcard/Android/data",
            &r,
            Some(10)
        ));
        assert!(!is_restricted_device_path(
            "/sdcard/Android/database",
            &r,
            Some(14)
        ));
    }

    #[test]
    fn device_paths_have_parents_and_protected_roots() {
        let r = roots();
        assert_eq!(
            device_parent("/sdcard/Library/games/", &r).unwrap(),
            "/sdcard/Library"
        );
        assert_eq!(device_parent("/sdcard", &r), None);
        assert_eq!(device_parent("/storage/emulated/0", &r), None);
        assert_eq!(
            device_root_of("/storage/1A2B-3C4D/a", &r).unwrap(),
            "/storage/1A2B-3C4D"
        );
        assert!(is_protected_device_path("/storage/emulated/0/", &r));
        assert!(is_protected_device_path("/", &r));
        assert!(!is_protected_device_path("/sdcard/Library", &r));
        assert_eq!(android_major(Some("8.1.0")), Some(8));
    }

    #[test]
    fn device_messages_map_to_codes() {
        assert_eq!(
            device_error(
                "find: '/x': No such file or directory",
                codes::FOLDER_NOT_FOUND
            )
            .code,
            codes::FOLDER_NOT_FOUND
        );
        assert_eq!(
            device_error("mkdir: 'a': File exists", codes::FOLDER_NOT_FOUND).code,
            codes::NAME_TAKEN
        );
        assert_eq!(
            device_error("Permission denied", codes::FOLDER_NOT_FOUND).code,
            codes::FOLDER_ACCESS_DENIED
        );
    }

    #[test]
    fn a_damaged_folder_listing_never_gives_an_empty_name() {
        let good = "d\t0\t1797562102.1\tDCIM\0f\t120\t1797562102.106\ta b.jpg\0f\t7\t9\t.nomedia\0";
        for_each_case(20_000, |noise| {
            for entry in parse_device_listing(&noise.damage_text(good), "/sdcard", true, false) {
                assert!(!entry.name.is_empty());
                assert!(entry.path.starts_with("/sdcard/"));
            }
        });
    }
}
