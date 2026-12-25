//! Library presets (copyhare-docs: core/repositories/transfers/library-preset.md).

use crate::errors::{AppError, AppResult};
use crate::models::common::{db_now, to_db_time};
use crate::models::transfers::LibraryPreset;
use crate::repositories::common::{BaseRepository, Database, Entity};
use rusqlite::params;
use uuid::Uuid;

pub struct LibraryPresetRepository<'a> {
    db: &'a Database,
    base: BaseRepository<'a, LibraryPreset>,
}

impl<'a> LibraryPresetRepository<'a> {
    pub fn new(db: &'a Database) -> Self {
        Self {
            db,
            base: BaseRepository::new(db),
        }
    }

    pub fn find_by_id(&self, id: Uuid) -> AppResult<Option<LibraryPreset>> {
        self.base.find_by_id(id)
    }

    pub fn insert(&self, preset: LibraryPreset) -> AppResult<LibraryPreset> {
        self.base.insert(preset)
    }

    pub fn update(&self, preset: LibraryPreset) -> AppResult<LibraryPreset> {
        self.base.update(preset)
    }

    pub fn soft_delete(&self, id: Uuid) -> AppResult<()> {
        self.base.soft_delete(id)
    }

    /// A device's presets: most recently used first, never used last, then by label.
    pub fn list_by_device(&self, device_id: Uuid) -> AppResult<Vec<LibraryPreset>> {
        let sql = format!(
            "SELECT * FROM {} WHERE deleted_at IS NULL AND device_id = ?1 \
             ORDER BY last_used_at IS NULL, last_used_at DESC, label COLLATE NOCASE",
            LibraryPreset::TABLE
        );
        self.db.with_conn(|c| {
            let mut statement = c.prepare(&sql)?;
            let rows = statement
                .query_map([device_id.to_string()], LibraryPreset::from_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    /// Whether another live preset on the device has this label, compared without case.
    pub fn exists_label(
        &self,
        device_id: Uuid,
        label: &str,
        except: Option<Uuid>,
    ) -> AppResult<bool> {
        Ok(self
            .list_by_device(device_id)?
            .iter()
            .any(|p| Some(p.base.id) != except && p.label.to_lowercase() == label.to_lowercase()))
    }

    /// Sets the last use to now and counts one more use.
    pub fn mark_used(&self, id: Uuid) -> AppResult<()> {
        let sql = format!(
            "UPDATE {} SET last_used_at = ?1, use_count = use_count + 1, updated_at = ?1 \
             WHERE id = ?2 AND deleted_at IS NULL",
            LibraryPreset::TABLE
        );
        let changed = self
            .db
            .with_conn(|c| Ok(c.execute(&sql, params![to_db_time(db_now()), id.to_string()])?))?;
        if changed == 0 {
            return Err(AppError::not_found(LibraryPreset::TABLE));
        }
        Ok(())
    }
}
