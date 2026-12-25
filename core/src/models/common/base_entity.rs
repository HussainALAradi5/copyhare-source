//! The fields every persisted model shares. No `createdBy`: one local user (decision 0008).

use chrono::{DateTime, SecondsFormat, SubsecRound, Utc};
use serde::Serialize;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BaseEntity {
    /// UUID v7: unique and sortable by creation time.
    pub id: Uuid,
    /// Readable code such as `TRF-000123`; empty until the repository inserts the row.
    pub code: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub deleted_at: Option<DateTime<Utc>>,
}

impl BaseEntity {
    /// A new, unsaved entity; the repository sets the code and times on insert.
    pub fn new() -> Self {
        let now = db_now();
        Self {
            id: Uuid::now_v7(),
            code: String::new(),
            created_at: now,
            updated_at: now,
            deleted_at: None,
        }
    }

    /// Reads the base columns (`id`, `code`, `created_at`, `updated_at`, `deleted_at`) by name.
    pub fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        let id: String = row.get("id")?;
        let deleted: Option<String> = row.get("deleted_at")?;
        Ok(Self {
            id: Uuid::parse_str(&id).map_err(|e| conversion_error(0, e))?,
            code: row.get("code")?,
            created_at: from_db_time(&row.get::<_, String>("created_at")?)
                .map_err(|e| conversion_error(2, e))?,
            updated_at: from_db_time(&row.get::<_, String>("updated_at")?)
                .map_err(|e| conversion_error(3, e))?,
            deleted_at: deleted
                .map(|t| from_db_time(&t))
                .transpose()
                .map_err(|e| conversion_error(4, e))?,
        })
    }
}

impl Default for BaseEntity {
    fn default() -> Self {
        Self::new()
    }
}

/// Now, at the millisecond precision the database stores, so saved and returned values are equal.
pub fn db_now() -> DateTime<Utc> {
    Utc::now().trunc_subsecs(3)
}

/// One text format for every stored time, so they sort and compare as text: `2026-12-18T09:30:00.000Z`.
pub fn to_db_time(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn from_db_time(text: &str) -> Result<DateTime<Utc>, chrono::ParseError> {
    DateTime::parse_from_rfc3339(text).map(|t| t.with_timezone(&Utc))
}

fn conversion_error(
    column: usize,
    error: impl std::error::Error + Send + Sync + 'static,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, Box::new(error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_ids_sort_by_creation() {
        let first = BaseEntity::new();
        let second = BaseEntity::new();
        assert!(first.id < second.id);
        assert!(first.code.is_empty() && first.deleted_at.is_none());
    }

    #[test]
    fn times_round_trip_as_sortable_text() {
        let now = Utc::now();
        let text = to_db_time(now);
        assert!(text.ends_with('Z') && text.len() == 24);
        assert_eq!(to_db_time(from_db_time(&text).unwrap()), text);
    }
}
