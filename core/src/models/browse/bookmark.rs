//! A folder the user saved for quick access, on the PC, a device, or a drive.

use crate::dtos::devices::{LocationDto, LocationKind};
use crate::models::common::BaseEntity;
use crate::repositories::common::Entity;
use crate::utilities::common::pagination::Field;
use rusqlite::types::Value;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq)]
pub struct Bookmark {
    pub base: BaseEntity,
    pub location: LocationDto,
    /// At most `BOOKMARK_LABEL_MAX_LENGTH` characters; defaults to the folder name.
    pub label: String,
    /// Position in the list, from 0.
    pub order: i64,
}

impl Bookmark {
    pub fn new(location: LocationDto, label: String, order: i64) -> Self {
        Self {
            base: BaseEntity::new(),
            location,
            label,
            order,
        }
    }
}

pub(crate) fn kind_to_db(kind: LocationKind) -> &'static str {
    match kind {
        LocationKind::Pc => "pc",
        LocationKind::Device => "device",
        LocationKind::Drive => "drive",
    }
}

fn kind_from_db(text: &str) -> LocationKind {
    match text {
        "device" => LocationKind::Device,
        "drive" => LocationKind::Drive,
        _ => LocationKind::Pc,
    }
}

impl Entity for Bookmark {
    const TABLE: &'static str = "bookmarks";
    const CODE_PREFIX: &'static str = "BMK";
    const COLUMNS: &'static [&'static str] =
        &["location_kind", "device_id", "path", "label", "sort_order"];
    const SORTS: &'static [Field] = &[Field {
        name: "order",
        column: "sort_order",
    }];
    const DATES: &'static [Field] = &[];

    fn base(&self) -> &BaseEntity {
        &self.base
    }

    fn base_mut(&mut self) -> &mut BaseEntity {
        &mut self.base
    }

    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        let kind: String = row.get("location_kind")?;
        let device: Option<String> = row.get("device_id")?;
        Ok(Self {
            base: BaseEntity::from_row(row)?,
            location: LocationDto {
                kind: kind_from_db(&kind),
                device_id: device.and_then(|id| Uuid::parse_str(&id).ok()),
                path: row.get("path")?,
            },
            label: row.get("label")?,
            order: row.get("sort_order")?,
        })
    }

    fn values(&self) -> Vec<Value> {
        vec![
            Value::Text(kind_to_db(self.location.kind).into()),
            self.location
                .device_id
                .map_or(Value::Null, |id| Value::Text(id.to_string())),
            Value::Text(self.location.path.clone()),
            Value::Text(self.label.clone()),
            Value::Integer(self.order),
        ]
    }
}
