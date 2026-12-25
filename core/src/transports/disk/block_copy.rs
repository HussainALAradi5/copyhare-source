//! One file written to a USB stick or SD card in large blocks, past the memory of Windows: about twice as fast
//! there as [`copy_file`] (copyhare-docs: core/engines/transfers/local-copier.md#copyfile).

use super::copy_file;
use std::path::Path;

/// Like [`copy_file`], for one bigger file at a time. Files that are more than plain bytes, such as encrypted
/// or compressed ones, are left to Windows.
pub fn copy_file_in_blocks(
    source: &Path,
    target: &Path,
    mut progress: impl FnMut(u64) -> bool,
) -> std::io::Result<()> {
    #[cfg(windows)]
    if let Some(plain) = platform::plain_file(source)? {
        let result = platform::copy(&plain, target, &mut progress);
        if result.is_err() {
            let _ = std::fs::remove_file(target);
        }
        return result;
    }
    copy_file(source, target, progress)
}

#[cfg(windows)]
mod platform {
    use crate::constants::transfers::{BLOCK_ALIGNMENT, STICK_BLOCK_BYTES};
    use std::ffi::c_void;
    use std::fs::{File, OpenOptions};
    use std::io::{Error, ErrorKind, Read, Write};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::os::windows::io::AsRawHandle;
    use std::path::{Path, PathBuf};
    use windows_sys::Win32::Foundation::{ERROR_HANDLE_EOF, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_ARCHIVE, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL,
        FILE_ATTRIBUTE_NOT_CONTENT_INDEXED, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_SYSTEM,
        FILE_BASIC_INFO, FILE_END_OF_FILE_INFO, FILE_FLAG_NO_BUFFERING, FileBasicInfo,
        FileEndOfFileInfo, FindClose, FindFirstStreamW, FindNextStreamW, FindStreamInfoStandard,
        SetFileInformationByHandle, WIN32_FIND_STREAM_DATA,
    };

    /// What a copy takes over. A file with any other attribute is not plain.
    const KEPT: u32 = FILE_ATTRIBUTE_READONLY
        | FILE_ATTRIBUTE_HIDDEN
        | FILE_ATTRIBUTE_SYSTEM
        | FILE_ATTRIBUTE_ARCHIVE
        | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED;
    /// The one extra stream that is copied here: "from the internet".
    const INTERNET_MARK: &str = ":Zone.Identifier";
    const MARK_MAX_BYTES: u64 = 64 * 1024;

    pub struct PlainFile {
        file: File,
        size: u64,
        written: u64,
        attributes: u32,
        mark: Option<Vec<u8>>,
    }

    /// `None` when Windows has to copy this file.
    pub fn plain_file(source: &Path) -> std::io::Result<Option<PlainFile>> {
        let file = File::open(source)?;
        let meta = file.metadata()?;
        let attributes = meta.file_attributes();
        if attributes & !(KEPT | FILE_ATTRIBUTE_NORMAL) != 0 {
            return Ok(None);
        }
        let mark = match extra_streams(source).as_deref() {
            Some([]) => None,
            Some([name]) if name.starts_with(INTERNET_MARK) => match read_mark(source) {
                Some(mark) => Some(mark),
                None => return Ok(None),
            },
            _ => return Ok(None),
        };
        Ok(Some(PlainFile {
            file,
            size: meta.len(),
            written: meta.last_write_time(),
            attributes,
            mark,
        }))
    }

    fn mark_path(path: &Path) -> PathBuf {
        let mut name = path.as_os_str().to_owned();
        name.push(INTERNET_MARK);
        name.into()
    }

    fn read_mark(source: &Path) -> Option<Vec<u8>> {
        let mut mark = Vec::new();
        let file = File::open(mark_path(source)).ok()?;
        file.take(MARK_MAX_BYTES + 1).read_to_end(&mut mark).ok()?;
        (mark.len() as u64 <= MARK_MAX_BYTES).then_some(mark)
    }

    /// The names of all streams but the contents, such as `:Zone.Identifier:$DATA`. `None` when Windows does
    /// not say.
    fn extra_streams(path: &Path) -> Option<Vec<String>> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut data = WIN32_FIND_STREAM_DATA::default();
        let place = (&raw mut data).cast::<c_void>();
        // SAFETY: the path ends in NUL and `data` is the structure this call fills.
        let find = unsafe { FindFirstStreamW(wide.as_ptr(), FindStreamInfoStandard, place, 0) };
        if find == INVALID_HANDLE_VALUE {
            // A drive without streams (FAT32, exFAT) says so with an error; an empty list says "end".
            return (!knows_streams(&Error::last_os_error())).then(Vec::new);
        }
        let mut names = Vec::new();
        loop {
            let end = data.cStreamName.iter().position(|c| *c == 0);
            let name = &data.cStreamName[..end.unwrap_or(data.cStreamName.len())];
            let name = std::ffi::OsString::from_wide(name);
            if name != "::$DATA" {
                names.push(name.to_string_lossy().into_owned());
            }
            // SAFETY: `find` is open and `data` is the structure this call fills.
            if unsafe { FindNextStreamW(find, (&raw mut data).cast::<c_void>()) } == 0 {
                break;
            }
        }
        // SAFETY: `find` came from FindFirstStreamW and is closed once.
        unsafe { FindClose(find) };
        Some(names)
    }

    fn knows_streams(error: &Error) -> bool {
        const ERROR_INVALID_PARAMETER: i32 = 87;
        let code = error.raw_os_error();
        code != Some(ERROR_HANDLE_EOF as i32) && code != Some(ERROR_INVALID_PARAMETER)
    }

    pub fn copy(
        plain: &PlainFile,
        target: &Path,
        progress: &mut dyn FnMut(u64) -> bool,
    ) -> std::io::Result<()> {
        let mut to = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .custom_flags(FILE_FLAG_NO_BUFFERING)
            .open(target)?;
        // Takes the room at the start, in one piece where the drive has one; a full drive answers here.
        to.set_len(plain.size.next_multiple_of(BLOCK_ALIGNMENT as u64))?;
        // Windows writes past its memory only from an aligned place and only whole sectors.
        let mut room = vec![0u8; STICK_BLOCK_BYTES + BLOCK_ALIGNMENT];
        let start = room.as_ptr().align_offset(BLOCK_ALIGNMENT);
        let block = &mut room[start..start + STICK_BLOCK_BYTES];
        let mut done = 0u64;
        while done < plain.size {
            let bytes = (plain.size - done).min(STICK_BLOCK_BYTES as u64) as usize;
            (&plain.file)
                .read_exact(&mut block[..bytes])
                .map_err(|error| match error.kind() {
                    // It became shorter while it was read.
                    ErrorKind::UnexpectedEof => ErrorKind::InvalidData.into(),
                    _ => error,
                })?;
            let whole = bytes.next_multiple_of(BLOCK_ALIGNMENT);
            block[bytes..whole].fill(0);
            to.write_all(&block[..whole])?;
            done += bytes as u64;
            if !progress(done) {
                return Err(ErrorKind::Interrupted.into());
            }
        }
        let end = FILE_END_OF_FILE_INFO {
            EndOfFile: plain.size as i64,
        };
        set_info(&to, FileEndOfFileInfo, &end)?;
        if let Some(mark) = &plain.mark {
            // FAT32 and exFAT cannot hold it; Windows leaves it out there, too.
            let _ = std::fs::write(mark_path(target), mark);
        }
        // Last, because writing the mark changes the time.
        let basic = FILE_BASIC_INFO {
            LastWriteTime: plain.written as i64,
            FileAttributes: plain.attributes & KEPT | FILE_ATTRIBUTE_ARCHIVE,
            ..Default::default()
        };
        set_info(&to, FileBasicInfo, &basic)
    }

    fn set_info<T>(file: &File, class: i32, info: &T) -> std::io::Result<()> {
        let place = std::ptr::from_ref(info).cast::<c_void>();
        // SAFETY: `info` is the structure that belongs to `class`, and the file is open for writing.
        let ok = unsafe {
            SetFileInformationByHandle(file.as_raw_handle(), class, place, size_of::<T>() as u32)
        };
        if ok == 0 {
            return Err(Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::constants::transfers::STICK_BLOCK_BYTES;
    use std::io::ErrorKind;
    use std::os::windows::fs::MetadataExt;
    use std::process::Command;
    use std::time::{Duration, UNIX_EPOCH};

    const MARK: &str = "[ZoneTransfer]\r\nZoneId=3\r\n";

    fn bytes(size: usize) -> Vec<u8> {
        (0..size).map(|i| (i % 251) as u8).collect()
    }

    #[test]
    fn every_size_arrives_whole() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("a"), dir.path().join("b"));
        let block = STICK_BLOCK_BYTES;
        for size in [0, 1, 4_095, 4_096, 4_097, block, block + 5, 2 * block] {
            std::fs::write(&from, bytes(size)).unwrap();
            let mut told = Vec::new();
            copy_file_in_blocks(&from, &to, |bytes| {
                told.push(bytes);
                true
            })
            .unwrap();
            assert!(std::fs::read(&to).unwrap() == bytes(size), "{size}");
            assert!(told.is_sorted() && told.last().is_none_or(|b| *b == size as u64));
        }
    }

    /// The same file copied by Windows is the measure.
    #[test]
    fn keeps_what_windows_keeps() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        std::fs::write(at("a.exe"), bytes(700_000)).unwrap();
        std::fs::write(at("a.exe:Zone.Identifier"), MARK).unwrap();
        let time = UNIX_EPOCH + Duration::from_secs(1_600_000_000);
        let file = std::fs::File::options().write(true).open(at("a.exe"));
        file.unwrap().set_modified(time).unwrap();
        let hide = Command::new("attrib")
            .args(["+h", "+r"])
            .arg(at("a.exe"))
            .status();
        assert!(hide.unwrap().success());

        copy_file(&at("a.exe"), &at("windows.exe"), |_| true).unwrap();
        copy_file_in_blocks(&at("a.exe"), &at("blocks.exe"), |_| true).unwrap();
        let [windows, blocks] =
            ["windows.exe", "blocks.exe"].map(|n| std::fs::metadata(at(n)).unwrap());
        assert_eq!(blocks.modified().unwrap(), time);
        assert_eq!(blocks.last_write_time(), windows.last_write_time());
        assert_eq!(blocks.file_attributes(), windows.file_attributes());
        assert_eq!(blocks.len(), windows.len());
        let mark = std::fs::read_to_string(at("blocks.exe:Zone.Identifier")).unwrap();
        assert_eq!(mark, MARK);
    }

    #[test]
    fn leaves_other_files_to_windows() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("from.txt"), dir.path().join("to.txt"));
        std::fs::write(&from, bytes(700_000)).unwrap();
        std::fs::write(dir.path().join("from.txt:notes"), "kept").unwrap();
        copy_file_in_blocks(&from, &to, |_| true).unwrap();
        let notes = std::fs::read_to_string(dir.path().join("to.txt:notes")).unwrap();
        assert_eq!(notes, "kept");
        assert!(std::fs::read(&to).unwrap() == bytes(700_000));
    }

    #[test]
    fn stops_when_told_and_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("a"), dir.path().join("b"));
        std::fs::write(&from, bytes(5 << 20)).unwrap();
        let error = copy_file_in_blocks(&from, &to, |_| false).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Interrupted);
        assert!(!to.exists());
        let missing = copy_file_in_blocks(&dir.path().join("no"), &to, |_| true).unwrap_err();
        assert_eq!(missing.kind(), ErrorKind::NotFound);
        assert!(!to.exists());
    }
}
