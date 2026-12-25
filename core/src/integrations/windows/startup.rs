//! Starting with Windows, for this user only: one value under the `Run` key, no administrator rights.

use crate::errors::AppResult;
#[cfg(windows)]
use crate::errors::{AppError, codes};

/// Adds CopyHare to the programs that start with Windows (in the tray), or takes it out.
#[cfg(windows)]
pub fn set_start_with_windows(on: bool) -> AppResult<()> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW,
    };
    use windows::core::{HSTRING, w};

    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let name = w!("CopyHare");
    let result = if on {
        let exe = std::env::current_exe()?;
        let command = HSTRING::from(format!("\"{}\" --tray", exe.display()));
        let bytes = (command.len() + 1) * 2;
        // SAFETY: HSTRING is NUL-terminated, so `bytes` covers the text and its end.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key,
                name,
                REG_SZ.0,
                Some(command.as_ptr().cast()),
                bytes as u32,
            )
        }
    } else {
        // SAFETY: both names are constant NUL-terminated strings.
        let result = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name) };
        if result == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        result
    };
    result.ok().map_err(|error| {
        AppError::new(
            codes::EXPLORER_WATCH_FAILED,
            format!("Starting with Windows could not be changed: {error}"),
        )
    })
}

#[cfg(not(windows))]
pub fn set_start_with_windows(_on: bool) -> AppResult<()> {
    Ok(())
}
