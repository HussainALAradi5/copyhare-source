//! What a transfer will do, kept in memory until it starts (copyhare-docs: core/models/transfers/transfer-plan/README.md,
//! lane, destination-listing).

use crate::dtos::devices::LocationDto;
use crate::enums::transfers::{
    ConflictPolicy, FileIssueKind, TransferDirection, TransferMode, TransferStrategy, VerifyMode,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Instant;
use uuid::Uuid;

/// One file to send: its path inside the archive (forward slashes, the source folder's name first),
/// where the original is (on the PC or the device), and what the scan saw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFile {
    pub relative: String,
    pub source: String,
    pub size: u64,
    /// Seconds since 1970, as the scan saw it.
    pub modified: i64,
}

/// A folder to create, so empty folders arrive too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFolder {
    pub relative: String,
    pub source: String,
    pub modified: i64,
}

/// A contiguous run of the plan's files sent by one stream. In a move, `batch_ends` holds the positions
/// (exclusive, inside `files`) where the stream ends and the batch is checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lane {
    pub index: usize,
    pub files: Vec<PlannedFile>,
    pub batch_ends: Vec<usize>,
}

impl Lane {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

/// A file listed in a report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileIssue {
    pub path: String,
    pub kind: FileIssueKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_name: Option<String>,
}

impl FileIssue {
    pub fn new(path: impl Into<String>, kind: FileIssueKind, code: Option<&str>) -> Self {
        Self {
            path: path.into(),
            kind,
            code: code.map(str::to_string),
            new_name: None,
        }
    }
}

/// A file found at the destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListedFile {
    pub size: u64,
    pub modified: i64,
}

/// What the destination already holds, by path relative to the listed root.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DestinationListing {
    pub exists: bool,
    pub files: HashMap<String, ListedFile>,
    /// Whether modified times survive a copy there; otherwise only sizes are compared.
    pub keeps_modified_time: bool,
}

/// How the files get to the target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CopyWay {
    pub workers: usize,
    /// A move inside one drive: the files are renamed, not copied.
    pub rename: bool,
    /// The target is a USB stick or an SD card: it loses much time when bigger files arrive together.
    pub to_stick: bool,
}

/// A folder or file the user can leave out when space is short.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FitItem {
    /// Its name at the source, as `exclude` takes it.
    pub path: String,
    /// What it needs on the target.
    pub bytes: u64,
    pub files: u64,
    pub is_folder: bool,
    /// False when the target's format takes none of its files.
    pub can_store: bool,
    /// Part of the proposal.
    pub fits: bool,
}

/// What a copy that is too big consists of (copyhare-docs: core/engines/transfers/what-fits.md).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WhatFits {
    pub room_bytes: u64,
    /// Biggest first.
    pub items: Vec<FitItem>,
    /// Items beyond the list, which are always copied, and what they and the folders around need.
    pub other_items: u64,
    pub other_bytes: u64,
}

/// The result of planning: everything `startTransfer` needs, and the summary the UI shows.
#[derive(Debug, Clone)]
pub struct TransferPlan {
    pub id: Uuid,
    pub made_at: Instant,
    pub direction: TransferDirection,
    pub strategy: TransferStrategy,
    pub mode: TransferMode,
    pub policy: ConflictPolicy,
    pub verify_mode: VerifyMode,
    pub skip_too_large: bool,
    pub sources: Vec<LocationDto>,
    pub destination: LocationDto,
    pub exclude: Vec<String>,
    pub preset_id: Option<Uuid>,
    /// The device's serial (the device key) and its known id.
    pub serial: String,
    pub device_id: Uuid,
    /// The device folder all sources are in, for a transfer from a device; empty otherwise.
    pub source_root: String,
    /// The folder the sources go into: a real device path (`/storage/emulated/0/...`), or a PC folder.
    pub target_root: String,
    /// Replace: the target folders of the sources are deleted before sending.
    pub delete_first: Vec<String>,
    pub scanned_files: u64,
    pub scanned_bytes: u64,
    pub files: Vec<PlannedFile>,
    pub folders: Vec<PlannedFolder>,
    pub already_there: Vec<PlannedFile>,
    pub lanes: Vec<Lane>,
    /// Only for a transfer between drives.
    pub way: CopyWay,
    pub destination_exists: bool,
    /// Replace removes the old folder first; false on a PC drive without a Recycle Bin, where it replaces
    /// file by file.
    pub replace_removes: bool,
    pub free_bytes: Option<u64>,
    pub shortfall_bytes: u64,
    pub too_large_files: Vec<String>,
    pub skipped: Vec<FileIssue>,
    /// Names Windows does not allow, with the names used instead.
    pub renamed: Vec<FileIssue>,
    pub target_bytes: Option<u64>,
    /// Only when space is short.
    pub what_fits: Option<WhatFits>,
    /// How many lanes the user asked for (the plan may use fewer).
    pub lanes_requested: u32,
    /// Keep both: (source name, name used on the destination).
    pub renames: Vec<(String, String)>,
}

impl TransferPlan {
    pub fn total_bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    pub fn already_there_bytes(&self) -> u64 {
        self.already_there.iter().map(|f| f.size).sum()
    }

    /// Needs a choice from the user before it can start.
    pub fn needs_choice(&self) -> bool {
        self.shortfall_bytes > 0 || (!self.too_large_files.is_empty() && !self.skip_too_large)
    }
}
