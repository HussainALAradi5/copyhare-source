//! One copy or move job, kept across restarts (copyhare-docs: core/models/transfers/transfer-job/README.md).

use crate::dtos::devices::{LocationDto, LocationKind};
use crate::engines::transfers::speed_gate::SpeedChoice;
use crate::enums::transfers::{
    ConflictPolicy, TransferDirection, TransferMode, TransferStatus, TransferStrategy, VerifyMode,
};
use crate::models::common::{BaseEntity, from_db_time, to_db_time};
use crate::repositories::common::Entity;
use crate::utilities::common::pagination::Field;
use chrono::{DateTime, Utc};
use rusqlite::types::Value;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq)]
pub struct TransferJob {
    pub base: BaseEntity,
    pub direction: TransferDirection,
    pub strategy: TransferStrategy,
    pub mode: TransferMode,
    pub sources: Vec<LocationDto>,
    pub destination: LocationDto,
    /// The device serial; one running job per key.
    pub device_key: String,
    /// Sources and destination normalized, for duplicate checks.
    pub request_key: String,
    pub exclude: Vec<String>,
    /// Keep both: (source name, name used on the destination), so a resume writes to the same folder.
    pub renames: Vec<(String, String)>,
    pub policy: ConflictPolicy,
    pub verify_mode: VerifyMode,
    pub lanes: u32,
    pub skip_too_large: bool,
    pub status: TransferStatus,
    pub error_code: Option<String>,
    pub counters: TransferCounters,
    /// The report as JSON once the job ends.
    pub report: Option<String>,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
    pub preset_id: Option<Uuid>,
    /// Goes first, and its limit.
    pub speed: SpeedChoice,
    /// The device's or drive's name when the job was made, for when it is not plugged in.
    pub device_name: Option<String>,
}

impl TransferJob {
    /// The device this job copies to or from; between drives, the target drive.
    pub fn device_id(&self) -> Option<Uuid> {
        let ends = || std::iter::once(&self.destination).chain(&self.sources);
        ends()
            .find(|end| end.kind == LocationKind::Device)
            .or_else(|| ends().find(|end| end.device_id.is_some()))
            .and_then(|end| end.device_id)
    }

    /// Every device and drive that must be there for this job to run.
    pub fn end_ids(&self) -> Vec<Uuid> {
        let mut ids: Vec<Uuid> = std::iter::once(&self.destination)
            .chain(&self.sources)
            .filter_map(|end| end.device_id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }
}

/// The numbers saved while a job runs. `total_*` are fixed by the first plan; `sent_*` never go back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TransferCounters {
    pub total_bytes: u64,
    pub total_files: u64,
    pub sent_bytes: u64,
    pub sent_files: u64,
    pub already_there_files: u64,
    pub already_there_bytes: u64,
    pub skipped_files: u64,
    pub failed_files: u64,
    pub removed_originals: u64,
    pub kept_originals: u64,
}

impl TransferCounters {
    pub fn bytes_left(&self) -> u64 {
        self.total_bytes
            .saturating_sub(self.already_there_bytes)
            .saturating_sub(self.sent_bytes)
    }
}

fn time_value(time: Option<DateTime<Utc>>) -> Value {
    time.map_or(Value::Null, |t| Value::Text(to_db_time(t)))
}

fn time_column(row: &rusqlite::Row<'_>, name: &str) -> rusqlite::Result<Option<DateTime<Utc>>> {
    let text: Option<String> = row.get(name)?;
    Ok(text.and_then(|t| from_db_time(&t).ok()))
}

fn json_column<T: serde::de::DeserializeOwned + Default>(
    row: &rusqlite::Row<'_>,
    name: &str,
) -> rusqlite::Result<T> {
    let text: String = row.get(name)?;
    Ok(serde_json::from_str(&text).unwrap_or_default())
}

fn count(row: &rusqlite::Row<'_>, name: &str) -> rusqlite::Result<u64> {
    Ok(row.get::<_, i64>(name)?.max(0) as u64)
}

impl Entity for TransferJob {
    const TABLE: &'static str = "transfer_jobs";
    const CODE_PREFIX: &'static str = "TRF";
    const COLUMNS: &'static [&'static str] = &[
        "direction",
        "strategy",
        "mode",
        "sources",
        "destination",
        "device_key",
        "request_key",
        "exclude",
        "renames",
        "policy",
        "verify_mode",
        "lanes",
        "skip_too_large",
        "status",
        "error_code",
        "total_bytes",
        "total_files",
        "sent_bytes",
        "sent_files",
        "already_there_files",
        "already_there_bytes",
        "skipped_files",
        "failed_files",
        "removed_originals",
        "kept_originals",
        "report",
        "started_at",
        "finished_at",
        "preset_id",
        "goes_first",
        "speed_limit",
        "device_name",
    ];
    const SORTS: &'static [Field] = &[Field {
        name: "createdAt",
        column: "created_at",
    }];
    const DATES: &'static [Field] = &[Field {
        name: "createdAt",
        column: "created_at",
    }];

    fn base(&self) -> &BaseEntity {
        &self.base
    }

    fn base_mut(&mut self) -> &mut BaseEntity {
        &mut self.base
    }

    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        let text = |name: &str| -> rusqlite::Result<String> { row.get(name) };
        let destination: String = row.get("destination")?;
        let preset: Option<String> = row.get("preset_id")?;
        Ok(Self {
            base: BaseEntity::from_row(row)?,
            direction: TransferDirection::parse(&text("direction")?)
                .unwrap_or(TransferDirection::PcToDevice),
            strategy: TransferStrategy::parse(&text("strategy")?)
                .unwrap_or(TransferStrategy::TarStream),
            mode: TransferMode::parse(&text("mode")?).unwrap_or(TransferMode::Copy),
            sources: json_column(row, "sources")?,
            destination: serde_json::from_str(&destination).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, e.into())
            })?,
            device_key: text("device_key")?,
            request_key: text("request_key")?,
            exclude: json_column(row, "exclude")?,
            renames: json_column(row, "renames")?,
            policy: ConflictPolicy::parse(&text("policy")?).unwrap_or(ConflictPolicy::Resume),
            verify_mode: VerifyMode::parse(&text("verify_mode")?).unwrap_or(VerifyMode::Size),
            lanes: row.get::<_, i64>("lanes")?.clamp(1, 8) as u32,
            skip_too_large: row.get("skip_too_large")?,
            status: TransferStatus::parse(&text("status")?).unwrap_or(TransferStatus::Paused),
            error_code: row.get("error_code")?,
            counters: TransferCounters {
                total_bytes: count(row, "total_bytes")?,
                total_files: count(row, "total_files")?,
                sent_bytes: count(row, "sent_bytes")?,
                sent_files: count(row, "sent_files")?,
                already_there_files: count(row, "already_there_files")?,
                already_there_bytes: count(row, "already_there_bytes")?,
                skipped_files: count(row, "skipped_files")?,
                failed_files: count(row, "failed_files")?,
                removed_originals: count(row, "removed_originals")?,
                kept_originals: count(row, "kept_originals")?,
            },
            report: row.get("report")?,
            started_at: time_column(row, "started_at")?,
            finished_at: time_column(row, "finished_at")?,
            preset_id: preset.and_then(|p| Uuid::parse_str(&p).ok()),
            speed: SpeedChoice {
                first: row.get("goes_first")?,
                limit: count(row, "speed_limit")?,
            },
            device_name: row.get("device_name")?,
        })
    }

    fn values(&self) -> Vec<Value> {
        let c = &self.counters;
        let int = |n: u64| Value::Integer(n.min(i64::MAX as u64) as i64);
        vec![
            Value::Text(self.direction.as_str().into()),
            Value::Text(self.strategy.as_str().into()),
            Value::Text(self.mode.as_str().into()),
            Value::Text(serde_json::to_string(&self.sources).unwrap_or_else(|_| "[]".into())),
            Value::Text(serde_json::to_string(&self.destination).unwrap_or_default()),
            Value::Text(self.device_key.clone()),
            Value::Text(self.request_key.clone()),
            Value::Text(serde_json::to_string(&self.exclude).unwrap_or_else(|_| "[]".into())),
            Value::Text(serde_json::to_string(&self.renames).unwrap_or_else(|_| "[]".into())),
            Value::Text(self.policy.as_str().into()),
            Value::Text(self.verify_mode.as_str().into()),
            Value::Integer(i64::from(self.lanes)),
            Value::Integer(i64::from(self.skip_too_large)),
            Value::Text(self.status.as_str().into()),
            self.error_code.clone().map_or(Value::Null, Value::Text),
            int(c.total_bytes),
            int(c.total_files),
            int(c.sent_bytes),
            int(c.sent_files),
            int(c.already_there_files),
            int(c.already_there_bytes),
            int(c.skipped_files),
            int(c.failed_files),
            int(c.removed_originals),
            int(c.kept_originals),
            self.report.clone().map_or(Value::Null, Value::Text),
            time_value(self.started_at),
            time_value(self.finished_at),
            self.preset_id
                .map_or(Value::Null, |id| Value::Text(id.to_string())),
            Value::Integer(i64::from(self.speed.first)),
            int(self.speed.limit),
            self.device_name.clone().map_or(Value::Null, Value::Text),
        ]
    }
}
