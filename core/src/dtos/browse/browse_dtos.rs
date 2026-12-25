//! What browse and bookmark commands return (copyhare-docs: core/services/browse/browse.md#dtos).

use crate::dtos::devices::LocationDto;
use crate::models::browse::FileEntry;
use crate::transports::disk::FreeSpace;
use serde::Serialize;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntryDto {
    pub name: String,
    pub path: String,
    pub is_folder: bool,
    pub size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified_at: Option<String>,
    pub is_hidden: bool,
    pub is_read_only: bool,
}

impl From<FileEntry> for FileEntryDto {
    fn from(entry: FileEntry) -> Self {
        Self {
            name: entry.name,
            path: entry.path,
            is_folder: entry.is_folder,
            size: entry.size,
            modified_at: entry.modified_at.map(|t| t.to_rfc3339()),
            is_hidden: entry.is_hidden,
            is_read_only: entry.is_read_only,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderListingDto {
    pub location: LocationDto,
    /// Nothing at a storage root.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent: Option<LocationDto>,
    pub entries: Vec<FileEntryDto>,
    pub is_restricted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteFailureDto {
    pub path: String,
    pub code: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteResultDto {
    pub deleted: u32,
    pub failed: Vec<DeleteFailureDto>,
    /// `DELETE_FAILED` when any item failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    /// True when the items went to the recycle bin and can be restored.
    pub recycled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FreeSpaceDto {
    pub total_bytes: u64,
    pub free_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_system: Option<String>,
    /// Space is given in pieces of this size.
    pub block_bytes: u64,
}

impl From<FreeSpace> for FreeSpaceDto {
    fn from(space: FreeSpace) -> Self {
        Self {
            total_bytes: space.total_bytes,
            free_bytes: space.free_bytes,
            file_system: space.file_system,
            block_bytes: space.block_bytes,
        }
    }
}

/// What takes up the space in a folder (copyhare-docs: core/services/browse/browse.md#biggestfolders).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderSizesDto {
    /// Biggest first.
    pub entries: Vec<SizedEntryDto>,
    /// Everything smaller, in one number.
    pub other_bytes: u64,
    /// Some folders could not be read.
    pub partial: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SizedEntryDto {
    pub name: String,
    pub location: LocationDto,
    pub bytes: u64,
    pub is_folder: bool,
    /// False for what Windows or Android itself needs.
    pub can_delete: bool,
}

/// A place browsing can start, with the location to open it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowseRootDto {
    pub location: LocationDto,
    pub label: String,
    /// Zero for PC folders, which share their drive's space.
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub is_removable: bool,
    pub is_restricted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_system: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BookmarkDto {
    pub id: Uuid,
    pub location: LocationDto,
    pub label: String,
    pub order: i64,
    pub is_available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_name: Option<String>,
}
