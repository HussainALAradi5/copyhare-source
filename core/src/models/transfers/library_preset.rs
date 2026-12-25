//! A one-click destination on a device for a kind of content (copyhare-docs: core/models/transfers/library-preset/README.md).

use crate::enums::transfers::{ConflictPolicy, ContentHint};
use crate::models::common::{BaseEntity, from_db_time, to_db_time};
use crate::repositories::common::Entity;
use crate::utilities::common::pagination::Field;
use chrono::{DateTime, Utc};
use rusqlite::types::Value;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq)]
pub struct LibraryPreset {
    pub base: BaseEntity,
    pub device_id: Uuid,
    pub label: String,
    pub destination_path: String,
    pub content_hint: ContentHint,
    pub policy: Option<ConflictPolicy>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub use_count: u64,
}

impl Entity for LibraryPreset {
    const TABLE: &'static str = "library_presets";
    const CODE_PREFIX: &'static str = "PRS";
    const COLUMNS: &'static [&'static str] = &[
        "device_id",
        "label",
        "destination_path",
        "content_hint",
        "policy",
        "last_used_at",
        "use_count",
    ];
    const SORTS: &'static [Field] = &[Field {
        name: "label",
        column: "label",
    }];
    const DATES: &'static [Field] = &[];

    fn base(&self) -> &BaseEntity {
        &self.base
    }

    fn base_mut(&mut self) -> &mut BaseEntity {
        &mut self.base
    }

    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        let device: String = row.get("device_id")?;
        let hint: String = row.get("content_hint")?;
        let policy: Option<String> = row.get("policy")?;
        let used: Option<String> = row.get("last_used_at")?;
        Ok(Self {
            base: BaseEntity::from_row(row)?,
            device_id: Uuid::parse_str(&device).unwrap_or_default(),
            label: row.get("label")?,
            destination_path: row.get("destination_path")?,
            content_hint: ContentHint::parse(&hint).unwrap_or(ContentHint::Other),
            policy: policy.as_deref().and_then(ConflictPolicy::parse),
            last_used_at: used.and_then(|t| from_db_time(&t).ok()),
            use_count: row.get::<_, i64>("use_count")?.max(0) as u64,
        })
    }

    fn values(&self) -> Vec<Value> {
        vec![
            Value::Text(self.device_id.to_string()),
            Value::Text(self.label.clone()),
            Value::Text(self.destination_path.clone()),
            Value::Text(self.content_hint.as_str().into()),
            self.policy
                .map_or(Value::Null, |p| Value::Text(p.as_str().into())),
            self.last_used_at
                .map_or(Value::Null, |t| Value::Text(to_db_time(t))),
            Value::Integer(self.use_count.min(i64::MAX as u64) as i64),
        ]
    }
}
