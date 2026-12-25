//! Saved folders (copyhare-docs: core/repositories/browse/README.md).

use crate::dtos::devices::{LocationDto, LocationKind};
use crate::errors::{AppError, AppResult, codes};
use crate::models::browse::Bookmark;
use crate::models::common::db_now;
use crate::repositories::common::{BaseRepository, Database, Entity};
use uuid::Uuid;

pub struct BookmarkRepository<'a> {
    db: &'a Database,
    base: BaseRepository<'a, Bookmark>,
}

impl<'a> BookmarkRepository<'a> {
    pub fn new(db: &'a Database) -> Self {
        Self {
            db,
            base: BaseRepository::new(db),
        }
    }

    pub fn find_by_id(&self, id: Uuid) -> AppResult<Option<Bookmark>> {
        self.base.find_by_id(id)
    }

    pub fn insert(&self, bookmark: Bookmark) -> AppResult<Bookmark> {
        self.base.insert(bookmark)
    }

    pub fn update(&self, bookmark: Bookmark) -> AppResult<Bookmark> {
        self.base.update(bookmark)
    }

    pub fn soft_delete(&self, id: Uuid) -> AppResult<()> {
        self.base.soft_delete(id)
    }

    /// Bookmarks that are not deleted, in the user's order.
    pub fn list_ordered(&self) -> AppResult<Vec<Bookmark>> {
        let sql = format!(
            "SELECT * FROM {} WHERE deleted_at IS NULL ORDER BY sort_order, created_at",
            Bookmark::TABLE
        );
        self.db.with_conn(|c| {
            let mut statement = c.prepare(&sql)?;
            let rows = statement
                .query_map([], Bookmark::from_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    /// The bookmark for a location: PC and drive paths compared without case, device paths with case.
    pub fn find_by_location(&self, location: &LocationDto) -> AppResult<Option<Bookmark>> {
        let same = |b: &Bookmark| {
            b.location.kind == location.kind
                && b.location.device_id == location.device_id
                && match location.kind {
                    LocationKind::Device => b.location.path == location.path,
                    LocationKind::Pc | LocationKind::Drive => {
                        b.location.path.to_lowercase() == location.path.to_lowercase()
                    }
                }
        };
        Ok(self.list_ordered()?.into_iter().find(same))
    }

    /// The highest order plus one, or 0.
    pub fn next_order(&self) -> AppResult<i64> {
        let sql = format!(
            "SELECT COALESCE(MAX(sort_order) + 1, 0) FROM {} WHERE deleted_at IS NULL",
            Bookmark::TABLE
        );
        self.db
            .with_conn(|c| Ok(c.query_row(&sql, [], |row| row.get(0))?))
    }

    /// Sets each bookmark's order to its position in `ids`, in one transaction.
    pub fn reorder(&self, ids: &[Uuid]) -> AppResult<()> {
        let sql = format!(
            "UPDATE {} SET sort_order = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL",
            Bookmark::TABLE
        );
        let now = crate::models::common::to_db_time(db_now());
        self.db.transaction(|tx| {
            for (position, id) in ids.iter().enumerate() {
                let changed = tx.execute(
                    &sql,
                    rusqlite::params![position as i64, now, id.to_string()],
                )?;
                if changed == 0 {
                    return Err(AppError::new(codes::NOT_FOUND, "No bookmark has this id"));
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pc(path: &str) -> LocationDto {
        LocationDto {
            kind: LocationKind::Pc,
            device_id: None,
            path: path.into(),
        }
    }

    #[test]
    fn orders_finds_by_location_and_reorders() {
        let db = Database::open_in_memory().unwrap();
        let repo = BookmarkRepository::new(&db);
        assert_eq!(repo.next_order().unwrap(), 0);
        let games = repo
            .insert(Bookmark::new(pc(r"D:\Games"), "Games".into(), 0))
            .unwrap();
        assert!(games.base.code.starts_with("BMK-"));
        let device = LocationDto {
            kind: LocationKind::Device,
            device_id: Some(Uuid::now_v7()),
            path: "/sdcard/Library".into(),
        };
        let library = repo
            .insert(Bookmark::new(device.clone(), "Library".into(), 1))
            .unwrap();
        assert_eq!(repo.next_order().unwrap(), 2);

        assert_eq!(
            repo.find_by_location(&pc(r"d:\games"))
                .unwrap()
                .unwrap()
                .base
                .id,
            games.base.id
        );
        let other_case = LocationDto {
            path: "/sdcard/library".into(),
            ..device.clone()
        };
        assert!(repo.find_by_location(&other_case).unwrap().is_none());
        assert!(repo.find_by_location(&device).unwrap().is_some());

        repo.reorder(&[library.base.id, games.base.id]).unwrap();
        let labels: Vec<_> = repo
            .list_ordered()
            .unwrap()
            .into_iter()
            .map(|b| b.label)
            .collect();
        assert_eq!(labels, ["Library", "Games"]);
        assert_eq!(
            repo.reorder(&[Uuid::now_v7()]).unwrap_err().code,
            codes::NOT_FOUND
        );

        repo.soft_delete(games.base.id).unwrap();
        assert!(repo.find_by_location(&pc(r"D:\Games")).unwrap().is_none());
    }
}
