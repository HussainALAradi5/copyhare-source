//! "Send with CopyHare" and "Move with CopyHare" in Explorer's classic right-click menu, for this user only
//! (copyhare-docs: core/integrations/windows/explorer-menu.md).

use crate::errors::AppResult;
use std::path::Path;

/// Name of the key, words in the menu, and the option the app is started with.
const ENTRIES: [(&str, &str, &str); 2] = [
    ("CopyHare.Send", "Send with CopyHare", "--send"),
    ("CopyHare.Move", "Move with CopyHare", "--move"),
];
/// Folders, and files of every type.
const SHOWN_ON: [&str; 2] = ["Directory", "*"];

fn command(app: &Path, option: &str) -> String {
    format!("\"{}\" {option} \"%1\"", app.display())
}

/// Adds or refreshes the entries for the app at `app`.
pub fn register_menu(app: &Path) -> AppResult<()> {
    platform::register(platform::CLASSES, app)
}

/// Removes the entries; missing ones are fine.
pub fn unregister_menu() -> AppResult<()> {
    platform::unregister(platform::CLASSES)
}

/// Whether every entry is there and starts the app at `app`.
pub fn is_menu_registered(app: &Path) -> bool {
    platform::is_registered(platform::CLASSES, app)
}

#[cfg(windows)]
mod platform {
    use super::{ENTRIES, SHOWN_ON, command};
    use crate::errors::{AppError, AppResult, codes};
    use std::path::Path;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW,
    };
    use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
    use windows::core::HSTRING;

    pub const CLASSES: &str = "Software\\Classes";

    fn check(result: WIN32_ERROR) -> AppResult<()> {
        result.ok().map_err(|error| {
            AppError::new(
                codes::MENU_REGISTRATION_FAILED,
                format!("The Explorer menu could not be changed: {error}"),
            )
        })
    }

    fn write(key: &str, name: &str, value: &str) -> AppResult<()> {
        let value = HSTRING::from(value);
        // SAFETY: HSTRING is NUL-terminated, so the length covers the text and its end.
        check(unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(key),
                &HSTRING::from(name),
                REG_SZ.0,
                Some(value.as_ptr().cast()),
                ((value.len() + 1) * 2) as u32,
            )
        })
    }

    fn read(key: &str) -> Option<String> {
        let mut buffer = vec![0u16; 1024];
        let mut bytes = (buffer.len() * 2) as u32;
        // SAFETY: `bytes` is the buffer's size; Windows writes no more and ends the text with NUL.
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(key),
                &HSTRING::new(),
                RRF_RT_REG_SZ,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        }
        .ok()
        .ok()?;
        buffer.truncate((bytes as usize / 2).saturating_sub(1));
        Some(String::from_utf16_lossy(&buffer))
    }

    fn keys(classes: &str) -> impl Iterator<Item = (String, &'static str, &'static str)> {
        SHOWN_ON.into_iter().flat_map(move |kind| {
            let classes = classes.to_string();
            ENTRIES.into_iter().map(move |(key, words, option)| {
                (format!("{classes}\\{kind}\\shell\\{key}"), words, option)
            })
        })
    }

    fn tell_explorer() {
        // SAFETY: this event takes no items.
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    }

    pub fn register(classes: &str, app: &Path) -> AppResult<()> {
        for (key, words, option) in keys(classes) {
            write(&key, "MUIVerb", words)?;
            write(&key, "Icon", &format!("\"{}\"", app.display()))?;
            // Shown for any number of selected items; Windows starts the app once for each.
            write(&key, "MultiSelectModel", "Player")?;
            write(&format!("{key}\\command"), "", &command(app, option))?;
        }
        tell_explorer();
        Ok(())
    }

    pub fn unregister(classes: &str) -> AppResult<()> {
        for (key, ..) in keys(classes) {
            // SAFETY: the name is NUL-terminated and always ends in one of CopyHare's own keys.
            let result = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key)) };
            if result != ERROR_FILE_NOT_FOUND {
                check(result)?;
            }
        }
        tell_explorer();
        Ok(())
    }

    pub fn is_registered(classes: &str, app: &Path) -> bool {
        keys(classes).all(|(key, _, option)| {
            read(&format!("{key}\\command")).as_deref() == Some(command(app, option).as_str())
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn entries_are_written_checked_against_the_path_and_removed() {
            // A place of its own, never the real menu.
            let root = format!("Software\\CopyHareTest-{}", uuid::Uuid::now_v7());
            let app = Path::new("C:\\Program Files\\CopyHare\\copyhare.exe");
            assert!(!is_registered(&root, app));
            register(&root, app).unwrap();
            assert!(is_registered(&root, app));
            assert_eq!(
                read(&format!("{root}\\*\\shell\\CopyHare.Move\\command")).unwrap(),
                "\"C:\\Program Files\\CopyHare\\copyhare.exe\" --move \"%1\""
            );
            // Moved or updated elsewhere: the entries are out of date.
            assert!(!is_registered(&root, Path::new("D:\\copyhare.exe")));
            unregister(&root).unwrap();
            assert!(!is_registered(&root, app));
            unregister(&root).unwrap();
            // SAFETY: this test's own key.
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&root)) }
                .ok()
                .unwrap();
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use crate::errors::AppResult;
    use std::path::Path;
    pub const CLASSES: &str = "";
    pub fn register(_: &str, _: &Path) -> AppResult<()> {
        Ok(())
    }
    pub fn unregister(_: &str) -> AppResult<()> {
        Ok(())
    }
    pub fn is_registered(_: &str, _: &Path) -> bool {
        false
    }
}
