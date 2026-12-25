//! One file or folder in a folder listing, on the PC, a device, or a drive. Built per listing; never saved.

use chrono::{DateTime, Utc};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    /// Exactly as stored, even when Windows forbids it.
    pub name: String,
    /// Full path on its side (`D:\Games\x.bin` or `/sdcard/Games/x.bin`).
    pub path: String,
    pub is_folder: bool,
    /// Bytes; 0 for folders.
    pub size: u64,
    pub modified_at: Option<DateTime<Utc>>,
    pub is_hidden: bool,
    pub is_read_only: bool,
}
