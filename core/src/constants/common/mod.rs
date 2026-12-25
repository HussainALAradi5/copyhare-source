//! Named limits and defaults shared by every domain.

pub const APP_NAME: &str = "CopyHare";
pub const DATA_DIR_NAME: &str = "CopyHare";
pub const DATABASE_FILE: &str = "copyhare.db";
pub const LOG_DIR_NAME: &str = "logs";
pub const LOG_FILE_PREFIX: &str = "copyhare";
pub const LOG_FILES_KEPT: usize = 14;
pub const PLATFORM_TOOLS_DIR_NAME: &str = "platform-tools";

/// Between two looks for a new version that nobody asked for.
pub const UPDATE_LOOK_EVERY_HOURS: i64 = 24;
/// A start this soon after an installation by itself is the installer opening CopyHare again.
pub const UPDATE_RESTART_WITHIN_MINUTES: i64 = 10;

pub const PAGE_SIZE_DEFAULT: u32 = 50;
pub const PAGE_SIZE_MAX: u32 = 200;
pub const DATE_RANGE_MAX_DAYS: i64 = 366;

pub const CODE_DIGITS: usize = 6;
pub const PROGRESS_INTERVAL_MS: u64 = 100;
pub const RATE_WINDOW_SECS: u64 = 5;

pub const MAX_LANES_DEFAULT: u8 = 8;
pub const MAX_LANES_LIMIT: u8 = 16;
pub const LOG_LEVEL_DEFAULT: &str = "info";
