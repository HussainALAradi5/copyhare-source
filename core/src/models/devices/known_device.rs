//! A device or drive seen before: its nickname and the folders last copied to it.

use crate::models::common::{BaseEntity, from_db_time, to_db_time};
use crate::repositories::common::Entity;
use crate::utilities::common::pagination::Field;
use chrono::{DateTime, Utc};
use rusqlite::types::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct KnownDevice {
    pub base: BaseEntity,
    pub serial: String,
    pub nickname: Option<String>,
    pub last_seen_at: DateTime<Utc>,
    /// Newest first, at most `LAST_DESTINATIONS_KEPT`.
    pub last_destinations: Vec<String>,
}

impl KnownDevice {
    pub fn new(serial: &str, seen_at: DateTime<Utc>) -> Self {
        Self {
            base: BaseEntity::new(),
            serial: serial.to_string(),
            nickname: None,
            last_seen_at: seen_at,
            last_destinations: Vec::new(),
        }
    }
}

impl Entity for KnownDevice {
    const TABLE: &'static str = "known_devices";
    const CODE_PREFIX: &'static str = "DEV";
    const COLUMNS: &'static [&'static str] =
        &["serial", "nickname", "last_seen_at", "last_destinations"];
    const SORTS: &'static [Field] = &[Field {
        name: "lastSeenAt",
        column: "last_seen_at",
    }];
    const DATES: &'static [Field] = &[Field {
        name: "lastSeenAt",
        column: "last_seen_at",
    }];

    fn base(&self) -> &BaseEntity {
        &self.base
    }

    fn base_mut(&mut self) -> &mut BaseEntity {
        &mut self.base
    }

    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        let seen: String = row.get("last_seen_at")?;
        let destinations: String = row.get("last_destinations")?;
        Ok(Self {
            base: BaseEntity::from_row(row)?,
            serial: row.get("serial")?,
            nickname: row.get("nickname")?,
            last_seen_at: from_db_time(&seen).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            })?,
            last_destinations: serde_json::from_str(&destinations).unwrap_or_default(),
        })
    }

    fn values(&self) -> Vec<Value> {
        vec![
            Value::Text(self.serial.clone()),
            self.nickname.clone().map_or(Value::Null, Value::Text),
            Value::Text(to_db_time(self.last_seen_at)),
            Value::Text(
                serde_json::to_string(&self.last_destinations).unwrap_or_else(|_| "[]".into()),
            ),
        ]
    }
}
