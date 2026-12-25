//! What history commands take and return (copyhare-docs: core/services/history/history.md#commands).

use crate::dtos::transfers::TransferJobDto;
use crate::enums::transfers::TransferStatus;
use serde::{Deserialize, Serialize};

/// Which ended jobs to list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HistoryResult {
    #[default]
    All,
    Finished,
    Problems,
    Cancelled,
}

impl HistoryResult {
    /// Empty for every ended status.
    pub fn statuses(self) -> &'static [TransferStatus] {
        match self {
            Self::All => &[],
            Self::Finished => &[TransferStatus::Completed],
            Self::Problems => &[TransferStatus::CompletedWithIssues, TransferStatus::Failed],
            Self::Cancelled => &[TransferStatus::Cancelled],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HistoryQueryDto {
    pub page: Option<u32>,
    pub page_size: Option<u32>,
    pub search: String,
    pub result: HistoryResult,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItemDto {
    #[serde(flatten)]
    pub job: TransferJobDto,
    pub duration_ms: u64,
    pub average_speed: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReportFormat {
    Markdown,
    Json,
}
