//! One file copied by Windows itself, so its time, attributes, and alternate streams (the "from the internet"
//! mark) come along where the target can hold them (copyhare-docs: core/transports/disk/local-fs.md#copyfile).

use std::path::Path;

/// Copies `source` over `target`. `progress` gets the bytes copied so far and answers whether to go on; when
/// it says no, the target is removed and the error is `Interrupted`.
pub fn copy_file(
    source: &Path,
    target: &Path,
    mut progress: impl FnMut(u64) -> bool,
) -> std::io::Result<()> {
    platform::copy(source, target, &mut progress)
}

/// Writes everything Windows still holds in memory for the drive of `path` to it. False when Windows does not
/// allow it: a fixed drive needs administrator rights.
pub fn flush_drive(path: &str) -> bool {
    let Some(root) = super::drive_root(path) else {
        return false;
    };
    let volume = format!(r"\\.\{}", root.trim_end_matches('\\'));
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(volume)
        .and_then(|drive| drive.sync_all())
        .is_ok()
}

/// Whether the user may add files and folders to `folder` without administrator rights. Changes nothing.
#[cfg(windows)]
pub fn can_add_to(folder: &str) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY, FILE_FLAG_BACKUP_SEMANTICS,
    };
    std::fs::OpenOptions::new()
        .access_mode(FILE_ADD_FILE | FILE_ADD_SUBDIRECTORY)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(super::to_long_path(folder))
        .is_ok()
}

#[cfg(not(windows))]
pub fn can_add_to(folder: &str) -> bool {
    std::fs::metadata(folder).is_ok_and(|m| !m.permissions().readonly())
}

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::io::{Error, ErrorKind};
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{ERROR_REQUEST_ABORTED, HANDLE};
    use windows_sys::Win32::Storage::FileSystem::CopyFileExW;

    const PROGRESS_CONTINUE: u32 = 0;
    const PROGRESS_CANCEL: u32 = 1;

    type Progress<'a> = &'a mut dyn FnMut(u64) -> bool;

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain(Some(0)).collect()
    }

    unsafe extern "system" fn report(
        _total: i64,
        copied: i64,
        _stream_size: i64,
        _stream_copied: i64,
        _stream: u32,
        _reason: u32,
        _source: HANDLE,
        _target: HANDLE,
        data: *const c_void,
    ) -> u32 {
        // SAFETY: `data` is the `Progress` that `copy` keeps alive until CopyFileExW returns, and Windows
        // calls this only on the thread that called it.
        let progress = unsafe { &mut *data.cast_mut().cast::<Progress<'_>>() };
        if progress(copied.max(0) as u64) {
            PROGRESS_CONTINUE
        } else {
            PROGRESS_CANCEL
        }
    }

    pub fn copy(source: &Path, target: &Path, progress: Progress<'_>) -> std::io::Result<()> {
        let (source, target) = (wide(source), wide(target));
        let mut progress = progress;
        // SAFETY: both paths end in NUL; `progress` outlives the call.
        let ok = unsafe {
            CopyFileExW(
                source.as_ptr(),
                target.as_ptr(),
                Some(report),
                (&raw mut progress).cast::<c_void>().cast_const(),
                null_mut(),
                0,
            )
        };
        if ok != 0 {
            return Ok(());
        }
        let error = Error::last_os_error();
        if error.raw_os_error() == Some(ERROR_REQUEST_ABORTED as i32) {
            return Err(ErrorKind::Interrupted.into());
        }
        Err(error)
    }
}

#[cfg(not(windows))]
mod platform {
    use std::path::Path;

    pub fn copy(
        source: &Path,
        target: &Path,
        progress: &mut dyn FnMut(u64) -> bool,
    ) -> std::io::Result<()> {
        let copied = std::fs::copy(source, target)?;
        progress(copied);
        Ok(())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::io::ErrorKind;

    #[test]
    fn keeps_the_time_and_the_internet_mark() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("a.exe"), dir.path().join("b.exe"));
        std::fs::write(&from, vec![7u8; 100_000]).unwrap();
        let mark = "[ZoneTransfer]\r\nZoneId=3\r\n";
        std::fs::write(dir.path().join("a.exe:Zone.Identifier"), mark).unwrap();
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
        let file = std::fs::File::options().write(true).open(&from).unwrap();
        file.set_modified(time).unwrap();
        drop(file);
        let mut last = 0;
        copy_file(&from, &to, |bytes| {
            last = bytes;
            true
        })
        .unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), vec![7u8; 100_000]);
        assert_eq!(std::fs::metadata(&to).unwrap().modified().unwrap(), time);
        let copied = std::fs::read_to_string(dir.path().join("b.exe:Zone.Identifier")).unwrap();
        assert_eq!(copied, mark);
        assert!(last >= 100_000);
    }

    #[test]
    fn knows_where_the_user_may_write() {
        let dir = tempfile::tempdir().unwrap();
        assert!(can_add_to(&dir.path().to_string_lossy()));
        assert!(!can_add_to(&dir.path().join("no").to_string_lossy()));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn stops_when_told_and_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::write(&from, vec![1u8; 5 << 20]).unwrap();
        let error = copy_file(&from, &to, |_| false).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Interrupted);
        assert!(!to.exists());
        let missing = copy_file(&dir.path().join("no"), &to, |_| true).unwrap_err();
        assert_eq!(missing.kind(), ErrorKind::NotFound);
    }
}
