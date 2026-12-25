use serde::Serialize;

/// One storage area: internal storage (`/sdcard`), an SD card (`/storage/XXXX-XXXX`), or a drive root (`E:\`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageRoot {
    pub path: String,
    pub label: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub is_removable: bool,
    /// Cannot be written: mounted read-only, or the drive is write-protected.
    pub is_restricted: bool,
    pub file_system: Option<String>,
}
