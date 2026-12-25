//! Files and folders on the PC and drives (copyhare-docs: core/transports/disk/local-fs.md).

use crate::enums::devices::connection::DeviceKind;
use crate::errors::{AppError, AppResult, codes};
use crate::models::browse::FileEntry;
use crate::transports::disk::read_drive;
use chrono::{DateTime, Utc};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// An item a delete could not remove, with its code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteFailure {
    pub path: String,
    pub code: &'static str,
}

/// Total and free bytes and the file system of a drive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreeSpace {
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub file_system: Option<String>,
    /// The drive gives space in pieces of this size.
    pub block_bytes: u64,
}

/// Adds `\\?\` (or `\\?\UNC\`) so paths past 260 characters work.
pub fn to_long_path(path: &str) -> PathBuf {
    let clean = path.replace('/', "\\");
    if clean.starts_with(r"\\?\") {
        PathBuf::from(clean)
    } else if let Some(share) = clean.strip_prefix(r"\\") {
        PathBuf::from(format!(r"\\?\UNC\{share}"))
    } else {
        PathBuf::from(format!(r"\\?\{clean}"))
    }
}

/// The drive root of a path (`D:\Games` gives `D:\`).
pub fn drive_root(path: &str) -> Option<String> {
    let bytes = path.as_bytes();
    (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
        .then(|| format!("{}:\\", (bytes[0] as char).to_ascii_uppercase()))
}

fn io_error(error: std::io::Error, missing: &'static str) -> AppError {
    let code = match error.kind() {
        ErrorKind::NotFound => missing,
        ErrorKind::PermissionDenied => codes::FOLDER_ACCESS_DENIED,
        ErrorKind::AlreadyExists => codes::NAME_TAKEN,
        _ => codes::INTERNAL_ERROR,
    };
    AppError::new(code, error.to_string())
}

fn display_join(folder: &str, name: &str) -> String {
    format!("{}\\{name}", folder.trim_end_matches('\\'))
}

fn entry_from(path: String, name: String, meta: &std::fs::Metadata) -> FileEntry {
    let (hidden, read_only, link_dir) = attributes(meta);
    let is_folder = meta.is_dir() || link_dir;
    FileEntry {
        name,
        path,
        is_folder,
        size: if is_folder { 0 } else { meta.len() },
        modified_at: meta.modified().ok().map(DateTime::<Utc>::from),
        is_hidden: hidden,
        is_read_only: read_only,
    }
}

#[cfg(windows)]
fn attributes(meta: &std::fs::Metadata) -> (bool, bool, bool) {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_READONLY,
        FILE_ATTRIBUTE_SYSTEM,
    };
    let a = meta.file_attributes();
    (
        a & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0,
        a & FILE_ATTRIBUTE_READONLY != 0 && a & FILE_ATTRIBUTE_DIRECTORY == 0,
        a & FILE_ATTRIBUTE_DIRECTORY != 0,
    )
}

#[cfg(not(windows))]
fn attributes(meta: &std::fs::Metadata) -> (bool, bool, bool) {
    (false, meta.permissions().readonly(), false)
}

/// Every entry of one folder in one pass; links and junctions count as folders and are not followed.
pub fn list_folder(path: &str, show_hidden: bool) -> AppResult<Vec<FileEntry>> {
    let reader =
        std::fs::read_dir(to_long_path(path)).map_err(|e| io_error(e, codes::FOLDER_NOT_FOUND))?;
    let mut entries = Vec::new();
    for item in reader.flatten() {
        // On Windows this comes from the directory read itself, without another file open.
        let Ok(meta) = item.metadata() else { continue };
        let name = item.file_name().to_string_lossy().into_owned();
        let entry = entry_from(display_join(path, &name), name, &meta);
        if entry.is_hidden && !show_hidden {
            continue;
        }
        entries.push(entry);
    }
    Ok(entries)
}

/// One entry by its full path.
pub fn read_entry(path: &str) -> AppResult<FileEntry> {
    let meta = std::fs::symlink_metadata(to_long_path(path))
        .map_err(|e| io_error(e, codes::ENTRY_NOT_FOUND))?;
    let name = Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string());
    Ok(entry_from(path.to_string(), name, &meta))
}

/// Creates one folder; its parent must exist.
pub fn create_folder(path: &str) -> AppResult<FileEntry> {
    std::fs::create_dir(to_long_path(path)).map_err(|e| io_error(e, codes::FOLDER_NOT_FOUND))?;
    read_entry(path)
}

/// Renames within the same folder; a change of case only goes through a temporary name.
pub fn rename(path: &str, new_name: &str) -> AppResult<FileEntry> {
    let parent = Path::new(path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .ok_or_else(|| AppError::path_unsafe("A drive root cannot be renamed"))?;
    let target = display_join(&parent, new_name);
    let source = to_long_path(path);
    if !source.exists() {
        return Err(AppError::new(codes::ENTRY_NOT_FOUND, "The item is gone"));
    }
    let case_only = target.to_lowercase() == path.to_lowercase();
    if case_only {
        let temp = to_long_path(&format!("{target}.copyhare-rename"));
        std::fs::rename(&source, &temp).map_err(|e| io_error(e, codes::ENTRY_NOT_FOUND))?;
        std::fs::rename(&temp, to_long_path(&target))
            .map_err(|e| io_error(e, codes::ENTRY_NOT_FOUND))?;
    } else {
        if to_long_path(&target).exists() {
            return Err(AppError::new(codes::NAME_TAKEN, "That name is taken"));
        }
        std::fs::rename(&source, to_long_path(&target))
            .map_err(|e| io_error(e, codes::ENTRY_NOT_FOUND))?;
    }
    read_entry(&target)
}

/// Deletes each item for good, folders with their contents.
pub fn delete_permanently(paths: &[String]) -> Vec<DeleteFailure> {
    paths
        .iter()
        .filter_map(|path| {
            let long = to_long_path(path);
            let result = match std::fs::symlink_metadata(&long) {
                Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(&long),
                Ok(_) => std::fs::remove_file(&long),
                Err(error) => Err(error),
            };
            result.err().map(|e| DeleteFailure {
                path: path.clone(),
                code: match e.kind() {
                    ErrorKind::NotFound => codes::ENTRY_NOT_FOUND,
                    _ => codes::DELETE_FAILED,
                },
            })
        })
        .collect()
}

/// True for fixed NTFS drives; removable drives and FAT32 or exFAT volumes delete for good.
pub fn has_recycle_bin(path: &str) -> bool {
    drive_root(path)
        .and_then(|root| read_drive(&root))
        .is_some_and(|d| {
            d.kind == DeviceKind::LocalDrive && d.file_system.eq_ignore_ascii_case("NTFS")
        })
}

/// Total and free bytes for the user, and the file system, of the drive holding `path`.
pub fn free_space(path: &str) -> AppResult<FreeSpace> {
    let drive = drive_root(path)
        .and_then(|root| read_drive(&root))
        .ok_or_else(|| AppError::new(codes::FOLDER_NOT_FOUND, "The drive is not ready"))?;
    Ok(FreeSpace {
        total_bytes: drive.total_bytes,
        free_bytes: drive.free_bytes,
        block_bytes: super::block_size(&drive.root),
        file_system: (!drive.file_system.is_empty()).then_some(drive.file_system),
    })
}

/// Sends items to the recycle bin with no Windows dialogs; returns the ones that failed.
pub fn move_to_recycle_bin(paths: &[String]) -> Vec<DeleteFailure> {
    paths
        .iter()
        .filter_map(|path| {
            if !to_long_path(path).exists() {
                return Some(DeleteFailure {
                    path: path.clone(),
                    code: codes::ENTRY_NOT_FOUND,
                });
            }
            (!platform::recycle(path)).then(|| DeleteFailure {
                path: path.clone(),
                code: codes::DELETE_FAILED,
            })
        })
        .collect()
}

/// The user's Desktop, Documents, Downloads, Pictures, and Videos, with their names.
pub fn user_folders() -> Vec<(String, String)> {
    platform::user_folders()
}

#[cfg(windows)]
mod platform {
    use std::ptr::null_mut;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOLDERID_Desktop,
        FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures, FOLDERID_Videos,
        SHFILEOPSTRUCTW, SHFileOperationW, SHGetKnownFolderPath,
    };
    use windows_sys::core::{GUID, PWSTR};

    /// One item to the recycle bin; the shell API wants a plain path ended by two NULs.
    pub fn recycle(path: &str) -> bool {
        let mut from: Vec<u16> = path.replace('/', "\\").encode_utf16().collect();
        from.extend([0, 0]);
        let mut operation = SHFILEOPSTRUCTW {
            wFunc: FO_DELETE,
            pFrom: from.as_ptr(),
            fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16,
            ..Default::default()
        };
        // SAFETY: `from` is a double-NUL-ended UTF-16 list that outlives the call.
        let result = unsafe { SHFileOperationW(&mut operation) };
        result == 0 && operation.fAnyOperationsAborted == 0
    }

    fn known(id: &GUID) -> Option<String> {
        let mut raw: PWSTR = null_mut();
        // SAFETY: the shell writes a CoTaskMem string we free below.
        let hr = unsafe { SHGetKnownFolderPath(id, 0, null_mut(), &mut raw) };
        if hr < 0 || raw.is_null() {
            return None;
        }
        // SAFETY: `raw` is a NUL-ended UTF-16 string from the shell.
        let text = unsafe {
            let len = (0..).take_while(|&i| *raw.add(i) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(raw, len))
        };
        // SAFETY: freeing the string the shell allocated.
        unsafe { CoTaskMemFree(raw as *const _) };
        Some(text)
    }

    pub fn user_folders() -> Vec<(String, String)> {
        [
            (&FOLDERID_Desktop, "Desktop"),
            (&FOLDERID_Documents, "Documents"),
            (&FOLDERID_Downloads, "Downloads"),
            (&FOLDERID_Pictures, "Pictures"),
            (&FOLDERID_Videos, "Videos"),
        ]
        .into_iter()
        .filter_map(|(id, label)| known(id).map(|path| (path, label.to_string())))
        .collect()
    }
}

#[cfg(not(windows))]
mod platform {
    pub fn recycle(_path: &str) -> bool {
        false
    }
    pub fn user_folders() -> Vec<(String, String)> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hd-localfs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn long_paths_get_the_prefix() {
        assert_eq!(to_long_path(r"D:\a").to_string_lossy(), r"\\?\D:\a");
        assert_eq!(
            to_long_path(r"\\srv\share\a").to_string_lossy(),
            r"\\?\UNC\srv\share\a"
        );
        assert_eq!(to_long_path(r"\\?\D:\a").to_string_lossy(), r"\\?\D:\a");
        assert_eq!(drive_root(r"d:\Games").unwrap(), r"D:\");
        assert_eq!(drive_root("/sdcard"), None);
    }

    #[test]
    fn creates_lists_renames_and_deletes() {
        let dir = temp_dir("ops");
        let root = dir.to_string_lossy().into_owned();
        let folder = create_folder(&format!("{root}\\Games")).unwrap();
        assert!(folder.is_folder);
        std::fs::write(dir.join("map.bin"), b"12345").unwrap();
        assert_eq!(
            create_folder(&format!("{root}\\Games")).unwrap_err().code,
            codes::NAME_TAKEN
        );
        assert_eq!(
            create_folder(&format!("{root}\\nope\\x")).unwrap_err().code,
            codes::FOLDER_NOT_FOUND
        );

        let entries = list_folder(&root, false).unwrap();
        assert_eq!(entries.len(), 2);
        let file = entries.iter().find(|e| e.name == "map.bin").unwrap();
        assert_eq!(file.size, 5);
        assert!(file.modified_at.is_some());

        let renamed = rename(&format!("{root}\\map.bin"), "Map.bin").unwrap();
        assert_eq!(renamed.name, "Map.bin");
        assert_eq!(
            rename(&format!("{root}\\Map.bin"), "Games")
                .unwrap_err()
                .code,
            codes::NAME_TAKEN
        );
        assert_eq!(
            list_folder(&format!("{root}\\gone"), false)
                .unwrap_err()
                .code,
            codes::FOLDER_NOT_FOUND
        );

        let failures = delete_permanently(&[
            format!("{root}\\Games"),
            format!("{root}\\Map.bin"),
            format!("{root}\\missing"),
        ]);
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].code, codes::ENTRY_NOT_FOUND);
        assert!(list_folder(&root, true).unwrap().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn long_paths_work() {
        let dir = temp_dir("long");
        let mut path = dir.to_string_lossy().into_owned();
        for _ in 0..6 {
            path = format!("{path}\\{}", "x".repeat(60));
            create_folder(&path).unwrap();
        }
        assert!(path.len() > 260);
        assert!(list_folder(&path, false).unwrap().is_empty());
        std::fs::remove_dir_all(to_long_path(&dir.to_string_lossy())).unwrap();
    }
}
