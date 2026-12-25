//! The files Explorer copied or cut (copyhare-docs: core/integrations/windows/clipboard.md).

use crate::errors::{AppError, AppResult, codes};
use std::time::Duration;

const TRIES: u32 = 3;
const RETRY_AFTER: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClipboardFiles {
    pub paths: Vec<String>,
    /// Cut, not copied: the paste is a move.
    pub cut: bool,
}

/// Whether the clipboard holds files, without opening it.
pub fn has_files() -> bool {
    platform::has_files()
}

/// The copied paths; empty when the clipboard holds anything else.
pub fn read_file_list() -> AppResult<ClipboardFiles> {
    read_with_retries(platform::read)
}

fn read_with_retries<T>(read: impl Fn() -> Option<T>) -> AppResult<T> {
    for attempt in 0..TRIES {
        if attempt > 0 {
            std::thread::sleep(RETRY_AFTER);
        }
        if let Some(found) = read() {
            return Ok(found);
        }
    }
    Err(AppError::new(
        codes::CLIPBOARD_BUSY,
        "Another program keeps the clipboard open",
    ))
}

/// Puts files of this PC on the clipboard, as Explorer's Copy does.
pub fn write_file_list<'a>(paths: impl Iterator<Item = &'a str>) -> AppResult<()> {
    let data = drop_files(paths);
    write_with_retries(|| platform::write(&data))
}

fn write_with_retries(write: impl Fn() -> bool) -> AppResult<()> {
    for attempt in 0..TRIES {
        if attempt > 0 {
            std::thread::sleep(RETRY_AFTER);
        }
        if write() {
            return Ok(());
        }
    }
    Err(AppError::new(
        codes::CLIPBOARD_BUSY,
        "The files could not be put on the clipboard",
    ))
}

/// CopyHare's own entry, as bytes; nothing when the clipboard holds none.
pub(super) fn read_own_list() -> AppResult<Option<Vec<u8>>> {
    read_with_retries(platform::read_own)
}

pub(super) fn write_own_list(data: &[u8]) -> AppResult<()> {
    write_with_retries(|| platform::write_own(data))
}

#[cfg(windows)]
pub(super) use platform::{is_cut_now, own_format};

/// Windows' `DROPFILES`: a 20-byte header, then the paths in UTF-16, each ending in NUL, and one more NUL.
fn drop_files<'a>(paths: impl Iterator<Item = &'a str>) -> Vec<u8> {
    const HEADER: u32 = 20;
    let mut data = HEADER.to_le_bytes().to_vec();
    // Point (8 bytes) and "not in the client area" are not used; the last field says UTF-16.
    data.extend([0; 12]);
    data.extend(1u32.to_le_bytes());
    for unit in paths.flat_map(|p| p.encode_utf16().chain([0])).chain([0]) {
        data.extend(unit.to_le_bytes());
    }
    data
}

/// Explorer writes 2 (move) for Cut and 5 (copy or link) for Copy.
fn is_cut(drop_effect: u32) -> bool {
    const COPY: u32 = 1;
    const MOVE: u32 = 2;
    drop_effect & MOVE != 0 && drop_effect & COPY == 0
}

#[cfg(windows)]
mod platform {
    use super::{ClipboardFiles, is_cut};
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable,
        OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
    };
    use windows::Win32::System::Ole::CF_HDROP;
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
    use windows::core::w;

    /// Closes the clipboard on every way out.
    struct Opened;
    impl Drop for Opened {
        fn drop(&mut self) {
            // SAFETY: this thread opened the clipboard.
            unsafe { CloseClipboard().ok() };
        }
    }

    pub fn has_files() -> bool {
        // SAFETY: no pointers.
        unsafe { IsClipboardFormatAvailable(CF_HDROP.0 as u32) }.is_ok()
    }

    /// `None` when another program holds the clipboard.
    pub fn read() -> Option<ClipboardFiles> {
        if !has_files() {
            return Some(ClipboardFiles::default());
        }
        // SAFETY: the clipboard stays open while its handles are read, and they are not freed here.
        unsafe {
            OpenClipboard(None).ok()?;
            let _opened = Opened;
            let Ok(handle) = GetClipboardData(CF_HDROP.0 as u32) else {
                return Some(ClipboardFiles::default());
            };
            let drop = HDROP(handle.0);
            let count = DragQueryFileW(drop, u32::MAX, None);
            let paths = (0..count)
                .filter_map(|index| {
                    let length = DragQueryFileW(drop, index, None) as usize;
                    let mut buffer = vec![0u16; length + 1];
                    let read = DragQueryFileW(drop, index, Some(&mut buffer)) as usize;
                    (read > 0).then(|| String::from_utf16_lossy(&buffer[..read]))
                })
                .collect();
            Some(ClipboardFiles {
                paths,
                cut: drop_effect().is_some_and(is_cut),
            })
        }
    }

    /// False when another program holds the clipboard.
    pub fn write(drop_files: &[u8]) -> bool {
        const DROPEFFECT_COPY: u32 = 1;
        // SAFETY: the clipboard is open and emptied by this thread before it is given memory.
        unsafe {
            if OpenClipboard(None).is_err() {
                return false;
            }
            let _opened = Opened;
            let effect = RegisterClipboardFormatW(w!("Preferred DropEffect"));
            EmptyClipboard().is_ok()
                && put(CF_HDROP.0 as u32, drop_files)
                && put(effect, &DROPEFFECT_COPY.to_le_bytes())
        }
    }

    pub fn own_format() -> u32 {
        // SAFETY: a constant name.
        unsafe { RegisterClipboardFormatW(w!("CopyHare Device Files")) }
    }

    /// `None` when another program holds the clipboard.
    pub fn read_own() -> Option<Option<Vec<u8>>> {
        // SAFETY: the clipboard stays open while its memory is read, within the size Windows tells.
        unsafe {
            if IsClipboardFormatAvailable(own_format()).is_err() {
                return Some(None);
            }
            OpenClipboard(None).ok()?;
            let _opened = Opened;
            let Ok(handle) = GetClipboardData(own_format()) else {
                return Some(None);
            };
            let memory = HGLOBAL(handle.0);
            let pointer = GlobalLock(memory).cast::<u8>();
            if pointer.is_null() {
                return Some(None);
            }
            let data = std::slice::from_raw_parts(pointer, GlobalSize(memory)).to_vec();
            GlobalUnlock(memory).ok();
            Some(Some(data))
        }
    }

    pub fn write_own(data: &[u8]) -> bool {
        // SAFETY: the clipboard is open and emptied by this thread before it is given memory.
        unsafe {
            if OpenClipboard(None).is_err() {
                return false;
            }
            let _opened = Opened;
            EmptyClipboard().is_ok() && put(own_format(), data)
        }
    }

    /// Whether what is on the clipboard was cut; false when it cannot be read, so nothing is removed.
    pub fn is_cut_now() -> bool {
        // SAFETY: the clipboard is open while it is read.
        unsafe {
            if OpenClipboard(None).is_err() {
                return false;
            }
            let _opened = Opened;
            drop_effect().is_some_and(is_cut)
        }
    }

    /// # Safety
    /// The clipboard must be open on this thread, after `EmptyClipboard`.
    unsafe fn put(format: u32, data: &[u8]) -> bool {
        // SAFETY: the memory is `data.len()` bytes and locked while written; it is freed unless Windows took it.
        unsafe {
            let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, data.len()) else {
                return false;
            };
            let pointer = GlobalLock(memory).cast::<u8>();
            if !pointer.is_null() {
                pointer.copy_from_nonoverlapping(data.as_ptr(), data.len());
                GlobalUnlock(memory).ok();
                if SetClipboardData(format, Some(HANDLE(memory.0))).is_ok() {
                    // Windows owns the memory now.
                    return true;
                }
            }
            GlobalFree(Some(memory)).ok();
            false
        }
    }

    /// # Safety
    /// The clipboard must be open on this thread.
    unsafe fn drop_effect() -> Option<u32> {
        // SAFETY: the clipboard keeps the memory while it is open; its size is checked before it is read.
        unsafe {
            let format = RegisterClipboardFormatW(w!("Preferred DropEffect"));
            let memory = HGLOBAL(GetClipboardData(format).ok()?.0);
            if GlobalSize(memory) < 4 {
                return None;
            }
            let pointer = GlobalLock(memory).cast::<u32>();
            if pointer.is_null() {
                return None;
            }
            let effect = pointer.read_unaligned();
            GlobalUnlock(memory).ok();
            Some(effect)
        }
    }
}

#[cfg(not(windows))]
mod platform {
    pub fn has_files() -> bool {
        false
    }
    pub fn read() -> Option<super::ClipboardFiles> {
        Some(Default::default())
    }
    pub fn write(_: &[u8]) -> bool {
        false
    }
    pub fn read_own() -> Option<Option<Vec<u8>>> {
        Some(None)
    }
    pub fn write_own(_: &[u8]) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{drop_files, is_cut};

    #[test]
    fn lays_out_the_file_list_as_windows_reads_it() {
        let data = drop_files(["D:\\a", "é"].into_iter());
        assert_eq!(data[..4], 20u32.to_le_bytes());
        assert_eq!(data[16..20], 1u32.to_le_bytes());
        let text: Vec<u16> = data[20..]
            .chunks(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        assert_eq!(String::from_utf16(&text).unwrap(), "D:\\a\0é\0\0");
    }

    #[test]
    fn tells_a_cut_from_a_copy() {
        assert!(is_cut(2));
        assert!(!is_cut(5));
        assert!(!is_cut(1));
        assert!(!is_cut(0));
    }
}
