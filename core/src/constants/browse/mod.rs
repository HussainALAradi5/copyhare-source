//! Browse limits and rules (copyhare-docs: core/services/browse/browse.md).

/// Longest bookmark label, in characters.
pub const BOOKMARK_LABEL_MAX_LENGTH: usize = 60;

/// Longest file or folder name, in characters (Windows and Android both stop at 255).
pub const NAME_MAX_LENGTH: usize = 255;

/// Folders under each device storage root that Android 11 and later keep for apps: read-only here.
pub const RESTRICTED_DEVICE_PATHS: &[&str] = &["Android/data", "Android/obb"];

/// The first Android version (major release) with scoped storage.
pub const RESTRICTED_FROM_ANDROID: u32 = 11;

/// Characters Windows forbids in names; device names may hold them and are kept as they are.
pub const WINDOWS_FORBIDDEN_CHARS: &[char] = &['\\', ':', '*', '?', '"', '<', '>', '|'];

/// Names Windows reserves, with or without an extension.
pub const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// The device's internal storage as the user knows it, and the real path behind it.
pub const DEVICE_INTERNAL_ROOT: &str = "/sdcard";
pub const DEVICE_INTERNAL_REAL: &str = "/storage/emulated/0";

/// Paths a delete may never target on a device.
pub const DEVICE_PROTECTED_PATHS: &[&str] = &[
    "/",
    "/storage",
    "/sdcard",
    "/storage/emulated",
    "/storage/emulated/0",
];
