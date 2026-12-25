//! What transfer commands take and return (copyhare-docs: core/services/transfers/transfers.md#dtos).

use crate::dtos::devices::LocationDto;
use crate::enums::transfers::{
    Bottleneck, ConflictPolicy, ContentHint, TransferDirection, TransferMode, TransferStatus,
    TransferStrategy, VerifyMode,
};
use crate::models::transfers::{
    FileIssue, LibraryPreset, SpeedSample, TransferJob, TransferPlan, TransferReport, WhatFits,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewTransferDto {
    pub sources: Vec<LocationDto>,
    pub destination: LocationDto,
    #[serde(default)]
    pub mode: Option<TransferMode>,
    #[serde(default)]
    pub policy: Option<ConflictPolicy>,
    #[serde(default)]
    pub verify_mode: Option<VerifyMode>,
    #[serde(default)]
    pub lanes: Option<u32>,
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default)]
    pub skip_too_large: Option<bool>,
    #[serde(default)]
    pub preset_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferPlanDto {
    pub plan_id: Uuid,
    pub direction: TransferDirection,
    pub strategy: TransferStrategy,
    pub mode: TransferMode,
    pub policy: ConflictPolicy,
    pub target_root: String,
    pub scanned_files: u64,
    pub scanned_bytes: u64,
    pub already_there_files: u64,
    pub already_there_bytes: u64,
    pub total_files: u64,
    pub total_bytes: u64,
    pub folders: u64,
    pub destination_exists: bool,
    /// False on a PC drive without a Recycle Bin: Replace then goes file by file.
    pub replace_removes: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub free_bytes: Option<u64>,
    pub shortfall_bytes: u64,
    pub too_large_files: Vec<String>,
    pub skipped: Vec<FileIssue>,
    /// How many names change because Windows does not allow them.
    pub renamed_count: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_bytes: Option<u64>,
    /// Only when space is short.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub what_fits: Option<WhatFits>,
    pub lanes: u32,
    /// Expected time, from earlier copies to or from the same device or drive; none without such a copy.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_seconds: Option<u64>,
}

impl From<&TransferPlan> for TransferPlanDto {
    fn from(plan: &TransferPlan) -> Self {
        Self {
            plan_id: plan.id,
            direction: plan.direction,
            strategy: plan.strategy,
            mode: plan.mode,
            policy: plan.policy,
            target_root: plan.target_root.clone(),
            scanned_files: plan.scanned_files,
            scanned_bytes: plan.scanned_bytes,
            already_there_files: plan.already_there.len() as u64,
            already_there_bytes: plan.already_there_bytes(),
            total_files: plan.files.len() as u64,
            total_bytes: plan.total_bytes(),
            folders: plan.folders.len() as u64,
            destination_exists: plan.destination_exists,
            replace_removes: plan.replace_removes,
            free_bytes: plan.free_bytes,
            shortfall_bytes: plan.shortfall_bytes,
            too_large_files: plan.too_large_files.clone(),
            skipped: plan.skipped.iter().take(200).cloned().collect(),
            renamed_count: plan.renamed.len() as u64,
            target_bytes: plan.target_bytes,
            what_fits: plan.what_fits.clone(),
            lanes: plan.lanes.len() as u32,
            estimated_seconds: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferJobDto {
    pub id: Uuid,
    pub code: String,
    pub direction: TransferDirection,
    pub mode: TransferMode,
    pub sources: Vec<LocationDto>,
    pub destination: LocationDto,
    pub policy: ConflictPolicy,
    pub verify_mode: VerifyMode,
    pub status: TransferStatus,
    /// Pause was pressed and the current files are ending.
    pub pausing: bool,
    /// Gets most of the speed of its device.
    pub goes_first: bool,
    /// Bytes per second; 0 for no limit.
    pub speed_limit: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    pub total_bytes: u64,
    pub total_files: u64,
    pub sent_bytes: u64,
    pub sent_files: u64,
    pub already_there_files: u64,
    pub skipped_files: u64,
    pub failed_files: u64,
    pub removed_originals: u64,
    pub kept_originals: u64,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_name: Option<String>,
    /// What the user chose not to copy.
    pub left_out: Vec<String>,
}

impl TransferJobDto {
    pub fn from_job(job: &TransferJob, device_name: Option<String>, pausing: bool) -> Self {
        let c = &job.counters;
        Self {
            id: job.base.id,
            code: job.base.code.clone(),
            direction: job.direction,
            mode: job.mode,
            sources: job.sources.clone(),
            destination: job.destination.clone(),
            policy: job.policy,
            verify_mode: job.verify_mode,
            status: job.status,
            pausing,
            goes_first: job.speed.first,
            speed_limit: job.speed.limit,
            error_code: job.error_code.clone(),
            total_bytes: c.total_bytes,
            total_files: c.total_files,
            sent_bytes: c.sent_bytes,
            sent_files: c.sent_files,
            already_there_files: c.already_there_files,
            skipped_files: c.skipped_files,
            failed_files: c.failed_files,
            removed_originals: c.removed_originals,
            kept_originals: c.kept_originals,
            created_at: job.base.created_at.to_rfc3339(),
            started_at: job.started_at.map(|t| t.to_rfc3339()),
            finished_at: job.finished_at.map(|t| t.to_rfc3339()),
            preset_id: job.preset_id,
            device_name,
            left_out: job.exclude.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaneProgressDto {
    pub index: usize,
    pub sent_bytes: u64,
    pub bytes: u64,
    pub sent_files: u64,
    pub files: u64,
    /// `waiting`, `sending`, `checking`, `done`, or `stopped`.
    pub state: &'static str,
}

/// The live state of a job (copyhare-docs: core/models/transfers/transfer-progress/README.md).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferProgressDto {
    pub id: Uuid,
    pub status: TransferStatus,
    pub mode: TransferMode,
    pub scanned_files: u64,
    pub sent_bytes: u64,
    pub total_bytes: u64,
    pub sent_files: u64,
    pub total_files: u64,
    pub already_there_files: u64,
    pub already_there_bytes: u64,
    pub current_speed: u64,
    pub average_speed: u64,
    pub files_per_second: f64,
    /// Seconds left.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eta: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_item: Option<String>,
    pub removed_originals: u64,
    pub kept_originals: u64,
    /// Pause was pressed and the current files are ending.
    pub pausing: bool,
    /// The device is in photo mode, so Explorer does not show it.
    pub photo_mode: bool,
    /// While pausing, the seconds the big files on their way still need.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pause_seconds: Option<u64>,
    /// The newest point of the speed graph.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample: Option<SpeedSample>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    pub bottleneck: Bottleneck,
    pub lanes: Vec<LaneProgressDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferStatusEventDto {
    pub id: Uuid,
    pub status: TransferStatus,
    pub mode: TransferMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanAndStartDto {
    pub started: bool,
    pub plan: TransferPlanDto,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job: Option<TransferJobDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferDetailDto {
    pub job: TransferJobDto,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<TransferProgressDto>,
    /// The speed graph so far; empty once the job ended, when the report has it.
    pub samples: Vec<SpeedSample>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report: Option<TransferReport>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryPresetDto {
    pub id: Uuid,
    pub device_id: Uuid,
    pub label: String,
    pub destination_path: String,
    pub content_hint: ContentHint,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub policy: Option<ConflictPolicy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_used_at: Option<String>,
    pub use_count: u64,
}

impl From<LibraryPreset> for LibraryPresetDto {
    fn from(preset: LibraryPreset) -> Self {
        Self {
            id: preset.base.id,
            device_id: preset.device_id,
            label: preset.label,
            destination_path: preset.destination_path,
            content_hint: preset.content_hint,
            policy: preset.policy,
            last_used_at: preset.last_used_at.map(|t| t.to_rfc3339()),
            use_count: preset.use_count,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavePresetDto {
    #[serde(default)]
    pub id: Option<Uuid>,
    pub device_id: Uuid,
    pub label: String,
    pub destination_path: String,
    pub content_hint: ContentHint,
    #[serde(default)]
    pub policy: Option<ConflictPolicy>,
}
