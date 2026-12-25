//! The device files somebody copied: Explorer's own list, or the one CopyHare puts on the clipboard
//! (copyhare-docs: core/integrations/windows/clipboard.md#readdevicefiles).

use super::explorer_folder::StorageRef;
use crate::errors::{AppError, AppResult};
use serde::{Deserialize, Serialize};

/// The folder device files were copied from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceFolder {
    /// A path on the device, as CopyHare knows it.
    Path(String),
    /// A storage and the folders below it, as Explorer names them.
    Explorer {
        storage: StorageRef,
        folders: Vec<String>,
    },
}

/// Files of one folder of one device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceFiles {
    pub serial: String,
    pub folder: DeviceFolder,
    pub names: Vec<String>,
    /// Cut, not copied: the paste is a move.
    pub cut: bool,
}

/// CopyHare's own clipboard entry. Other programs do not know it, so their Paste stays grey.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct OwnList {
    serial: String,
    folder: String,
    names: Vec<String>,
}

/// Whether device files are on the clipboard, without opening it.
pub fn has_device_files() -> bool {
    platform::has_device_files()
}

/// Rises with every change of the clipboard, so a list is read once.
pub fn clipboard_version() -> u32 {
    platform::version()
}

/// The copied device files; nothing for other files, or for files of more than one folder.
pub fn read_device_files() -> AppResult<Option<DeviceFiles>> {
    if !has_device_files() {
        return Ok(None);
    }
    if let Some(data) = super::clipboard::read_own_list()? {
        return Ok(from_own_list(&data));
    }
    // The clipboard's COM objects need a thread of their own kind, whoever asks.
    std::thread::scope(|scope| scope.spawn(platform::read_explorer_list).join())
        .map_err(|_| AppError::internal("Explorer's file list could not be read"))
}

/// Puts files of one device folder on the clipboard. Nothing is read from the device until the paste.
pub fn write_device_files(serial: &str, folder: &str, names: &[String]) -> AppResult<()> {
    let list = OwnList {
        serial: serial.into(),
        folder: folder.into(),
        names: names.to_vec(),
    };
    let data = serde_json::to_vec(&list).map_err(|e| AppError::internal(e.to_string()))?;
    super::clipboard::write_own_list(&data)
}

fn from_own_list(data: &[u8]) -> Option<DeviceFiles> {
    // Windows may hand back more memory than was given to it.
    let end = data.iter().position(|b| *b == 0).unwrap_or(data.len());
    let list: OwnList = serde_json::from_slice(&data[..end]).ok()?;
    let sound = |n: &String| !n.is_empty() && n != "." && n != ".." && !n.contains('/');
    (!list.names.is_empty() && list.names.iter().all(sound)).then_some(DeviceFiles {
        serial: list.serial,
        folder: DeviceFolder::Path(list.folder),
        names: list.names,
        cut: false,
    })
}

#[cfg(windows)]
mod platform {
    use super::DeviceFiles;
    use crate::integrations::windows::clipboard;
    use crate::integrations::windows::explorer_folder::platform::device_items;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::System::DataExchange::{
        GetClipboardSequenceNumber, IsClipboardFormatAvailable, RegisterClipboardFormatW,
    };
    use windows::Win32::System::Ole::OleGetClipboard;
    use windows::Win32::UI::Shell::{IShellItemArray, SHCreateShellItemArrayFromDataObject};
    use windows::core::w;

    pub fn has_device_files() -> bool {
        // SAFETY: constant names, and no memory is handed over.
        unsafe {
            // Explorer adds this to every list of portable-device files.
            let explorer = RegisterClipboardFormatW(w!("WPD NSE PnPDevicePath"));
            [clipboard::own_format(), explorer]
                .into_iter()
                .any(|format| IsClipboardFormatAvailable(format).is_ok())
        }
    }

    pub fn version() -> u32 {
        // SAFETY: no arguments.
        unsafe { GetClipboardSequenceNumber() }
    }

    pub fn read_explorer_list() -> Option<DeviceFiles> {
        // SAFETY: COM belongs to this new thread; every interface is released before it ends.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
            let items = OleGetClipboard()
                .and_then(|data| SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(&data));
            let files = items.ok().and_then(|items| device_items(&items));
            CoUninitialize();
            files.map(|files| DeviceFiles {
                cut: clipboard::is_cut_now(),
                ..files
            })
        }
    }
}

#[cfg(not(windows))]
mod platform {
    pub fn has_device_files() -> bool {
        false
    }
    pub fn version() -> u32 {
        0
    }
    pub fn read_explorer_list() -> Option<super::DeviceFiles> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_its_own_list_back_and_refuses_odd_names() {
        let data = |names: &[&str]| {
            serde_json::to_vec(&OwnList {
                serial: "SERIAL01".into(),
                folder: "/sdcard/DCIM".into(),
                names: names.iter().map(|n| n.to_string()).collect(),
            })
            .unwrap()
        };
        let mut padded = data(&["صور", "it's.jpg"]);
        padded.extend([0; 9]);
        let files = from_own_list(&padded).unwrap();
        assert_eq!(files.folder, DeviceFolder::Path("/sdcard/DCIM".into()));
        assert_eq!(files.names, ["صور", "it's.jpg"]);
        assert!(!files.cut);
        for wrong in [&[][..], &[".."], &["a/b"], &[""]] {
            assert_eq!(from_own_list(&data(wrong)), None);
        }
        assert_eq!(from_own_list(b"{}"), None);
    }

    /// Prints what Explorer's Copy or Cut put there: copy files of a device in Explorer first.
    #[test]
    #[ignore = "needs device files on the clipboard"]
    fn shows_the_device_files_on_the_clipboard() {
        println!("{:?}", read_device_files().unwrap());
    }
}
