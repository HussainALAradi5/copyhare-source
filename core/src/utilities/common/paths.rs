//! Path safety: joins that cannot escape their root, names Windows accepts, quoting for the device's `sh`,
//! and tar header paths.

use crate::errors::{AppError, AppResult};
use std::path::{Component, Path, PathBuf};

const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Joins `relative` under `root`; refuses absolute paths, `..` (also as `.. `, which Windows reads the same),
/// NUL characters, and `:` (a drive letter, or a hidden stream of another file).
pub fn safe_join(root: &Path, relative: &str) -> AppResult<PathBuf> {
    if relative.contains('\0') {
        return Err(AppError::path_unsafe("the path holds a NUL character"));
    }
    if relative.starts_with(['/', '\\']) || relative.contains(':') {
        return Err(AppError::path_unsafe(format!(
            "{relative:?} is not a plain relative path"
        )));
    }
    let mut joined = root.to_path_buf();
    for part in relative
        .split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != ".")
    {
        if part.trim_end_matches(['.', ' ']).is_empty() {
            return Err(AppError::path_unsafe(format!(
                "{relative:?} leaves its folder"
            )));
        }
        joined.push(part);
    }
    if !joined.starts_with(root)
        || joined
            .components()
            .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(AppError::path_unsafe(format!(
            "{relative:?} leaves its folder"
        )));
    }
    Ok(joined)
}

/// Maps a device file name to one Windows accepts; valid names come back unchanged.
pub fn to_windows_name(name: &str) -> String {
    let mut clean: String = name
        .chars()
        .map(|c| {
            if c < ' ' || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '/' | '\\') {
                '_'
            } else {
                c
            }
        })
        .collect();
    while clean.ends_with(['.', ' ']) {
        clean.pop();
    }
    if clean.is_empty() {
        return "_".into();
    }
    let (stem, rest) = clean
        .split_once('.')
        .map_or((clean.as_str(), ""), |(s, r)| (s, r));
    if RESERVED
        .iter()
        .any(|r| r.eq_ignore_ascii_case(stem.trim_end()))
    {
        return if rest.is_empty() {
            format!("{stem}_")
        } else {
            format!("{stem}_.{rest}")
        };
    }
    clean
}

/// Single-quotes a path for the device's `sh`, escaping inner quotes as `'\''`.
pub fn quote_for_device_shell(path: &str) -> AppResult<String> {
    if path.contains(['\n', '\r', '\0']) {
        return Err(AppError::path_unsafe(
            "device paths cannot hold line breaks or NUL",
        ));
    }
    Ok(format!("'{}'", path.replace('\'', r"'\''")))
}

/// The tar header path of `full` copied from `root`: the root folder's own name leads, with forward slashes.
pub fn to_tar_path(root: &Path, full: &Path) -> AppResult<String> {
    let relative = full.strip_prefix(root).map_err(|_| {
        AppError::path_unsafe(format!("{} is outside {}", full.display(), root.display()))
    })?;
    let mut parts: Vec<String> = Vec::new();
    if let Some(name) = root.file_name() {
        parts.push(name.to_string_lossy().into_owned());
    }
    for component in relative.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            Component::CurDir => {}
            _ => {
                return Err(AppError::path_unsafe(format!(
                    "{} is not a plain path",
                    full.display()
                )));
            }
        }
    }
    Ok(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utilities::common::noise::for_each_case;

    #[test]
    fn safe_join_keeps_paths_inside_the_root() {
        let root = Path::new("D:\\games");
        assert_eq!(
            safe_join(root, "switch/island\\content").unwrap(),
            root.join("switch").join("island").join("content")
        );
        assert_eq!(safe_join(root, "./a//b").unwrap(), root.join("a").join("b"));
        for bad in ["../x", "a/../../x", "/etc", "\\x", "C:\\Windows", "a\0b"] {
            assert_eq!(
                safe_join(root, bad).unwrap_err().code,
                "PATH_UNSAFE",
                "{bad}"
            );
        }
    }

    #[test]
    fn windows_names_are_cleaned_only_when_needed() {
        assert_eq!(to_windows_name("Island Two.zip"), "Island Two.zip");
        assert_eq!(to_windows_name("a:b?c*.txt"), "a_b_c_.txt");
        assert_eq!(to_windows_name("back\\slash|pipe"), "back_slash_pipe");
        assert_eq!(to_windows_name("trailing. . "), "trailing");
        assert_eq!(to_windows_name("con"), "con_");
        assert_eq!(to_windows_name("NUL.tar.gz"), "NUL_.tar.gz");
        assert_eq!(to_windows_name("COM10"), "COM10");
        assert_eq!(to_windows_name("..."), "_");
        assert_eq!(to_windows_name("tab\there"), "tab_here");
    }

    #[test]
    fn device_shell_quoting_survives_quotes_and_spaces() {
        assert_eq!(
            quote_for_device_shell("/sdcard/Library/the files").unwrap(),
            "'/sdcard/Library/the files'"
        );
        assert_eq!(
            quote_for_device_shell("/sdcard/Link's").unwrap(),
            r"'/sdcard/Link'\''s'"
        );
        assert_eq!(
            quote_for_device_shell("/a\nrm -rf /").unwrap_err().code,
            "PATH_UNSAFE"
        );
    }

    #[test]
    fn tar_paths_lead_with_the_root_name() {
        let root = Path::new("D:\\games\\island");
        assert_eq!(
            to_tar_path(root, &root.join("dlc").join("0001.bin")).unwrap(),
            "island/dlc/0001.bin"
        );
        assert_eq!(to_tar_path(root, root).unwrap(), "island");
        assert_eq!(
            to_tar_path(root, Path::new("D:\\other\\x"))
                .unwrap_err()
                .code,
            "PATH_UNSAFE"
        );
    }

    #[test]
    fn names_that_mean_something_else_to_windows_are_refused() {
        let root = Path::new("D:\\games");
        // A hidden stream of a.txt, "..", and names Windows would shorten to another one.
        for bad in ["a.txt:hidden", "x/.. ", "x/. ./y", "a/C:", "..."] {
            assert!(safe_join(root, bad).is_err(), "{bad}");
        }
        for good in [".nomedia", "a.b/..c", "x/ y", "x./y"] {
            assert!(safe_join(root, good).is_ok(), "{good}");
        }
    }

    #[test]
    fn any_device_name_becomes_one_safe_name() {
        let root = Path::new("D:\\games");
        for_each_case(20_000, |noise| {
            let name = noise.name();
            let clean = to_windows_name(&name);
            assert_eq!(to_windows_name(&clean), clean, "{name:?} is clean at once");
            let path = safe_join(root, &clean).unwrap_or_else(|e| panic!("{name:?}: {e}"));
            assert_eq!(path.parent(), Some(root), "{name:?}");
        });
    }

    #[test]
    fn no_joined_path_leaves_its_folder() {
        let root = Path::new("D:\\games");
        for_each_case(20_000, |noise| {
            let parts = [noise.name(), noise.name()];
            let path = parts.join(noise.pick(&["/", "\\", "/../", "/./"]));
            if let Ok(joined) = safe_join(root, &path) {
                assert!(joined.starts_with(root), "{path:?}");
                let climbs =
                    |part: &str| !part.is_empty() && part.trim_end_matches(['.', ' ']).is_empty();
                assert!(
                    !joined.to_string_lossy().split('\\').any(climbs),
                    "{path:?} gave {joined:?}"
                );
            }
        });
    }

    /// Reads one word the way `sh` does: single quotes, and `\` outside them.
    fn shell_word(text: &str) -> Option<String> {
        let (mut word, mut quoted, mut chars) = (String::new(), false, text.chars());
        while let Some(c) = chars.next() {
            match c {
                '\'' => quoted = !quoted,
                '\\' if !quoted => word.push(chars.next()?),
                c if quoted => word.push(c),
                _ => return None,
            }
        }
        (!quoted).then_some(word)
    }

    #[test]
    fn the_device_shell_reads_any_name_as_that_name() {
        for_each_case(20_000, |noise| {
            let name = noise.name();
            match quote_for_device_shell(&name) {
                Ok(quoted) => assert_eq!(shell_word(&quoted), Some(name)),
                Err(_) => assert!(name.contains(['\n', '\r', '\0'])),
            }
        });
    }
}
