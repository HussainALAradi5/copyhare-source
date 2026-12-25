//! A plain Windows message for the moment before CopyHare's own window can say anything
//! (copyhare-docs: core/integrations/windows/message.md).

use windows::Win32::UI::WindowsAndMessaging::{
    MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MessageBoxW,
};
use windows::core::HSTRING;

/// Shows `text` and waits until the user closes it.
pub fn show_message(text: &str) {
    // SAFETY: both strings live until the call returns; no owner window is given.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from("CopyHare"),
            MB_OK | MB_ICONWARNING | MB_SETFOREGROUND,
        );
    }
}
