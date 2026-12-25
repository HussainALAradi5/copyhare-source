//! How a job ended (copyhare-docs: core/models/transfers/transfer-report/README.md). Kept on the job as JSON.

use super::{FileIssue, LimitTimes};
use crate::enums::transfers::{Bottleneck, TransferMode, TransferStatus, VerifyMode};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeedSample {
    /// Seconds of the time spent sending.
    pub second: u64,
    pub bytes_per_second: u64,
    /// 0 in reports from before history.
    #[serde(default)]
    pub files_per_second: f64,
    #[serde(default)]
    pub bottleneck: Bottleneck,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferReport {
    pub job_id: Uuid,
    pub status: TransferStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    pub mode: TransferMode,
    pub sent_files: u64,
    pub sent_bytes: u64,
    pub already_there_files: u64,
    pub already_there_bytes: u64,
    pub skipped_files: u64,
    pub failed_files: u64,
    pub removed_originals: u64,
    pub kept_originals: u64,
    pub removed_folders: u64,
    /// Milliseconds spent sending, without pauses and waits.
    pub duration_ms: u64,
    pub average_speed: u64,
    pub peak_speed: u64,
    pub files_per_second: f64,
    /// The limit that lasted longest.
    pub bottleneck: Bottleneck,
    #[serde(default)]
    pub limits: LimitTimes,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_speed: Option<String>,
    pub lanes: u32,
    pub resumes: u32,
    pub verify_mode: VerifyMode,
    pub issues: Vec<FileIssue>,
    /// Issues beyond the ones kept.
    pub more_issues: u64,
    pub speed_samples: Vec<SpeedSample>,
}
