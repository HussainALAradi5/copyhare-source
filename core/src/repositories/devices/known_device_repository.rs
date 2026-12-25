//! Devices and drives seen before (copyhare-docs: core/repositories/devices/README.md).

use crate::constants::devices::{LAST_DESTINATIONS_KEPT, LAST_SEEN_WRITE_SECS};
use crate::errors::{AppError, AppResult};
use crate::models::devices::KnownDevice;
use crate::repositories::common::{BaseRepository, Database, Entity};
use chrono::{DateTime, Utc};
use rusqlite::OptionalExtension;
use uuid::Uuid;

pub struct KnownDeviceRepository<'a> {
    db: &'a Database,
    base: BaseRepository<'a, KnownDevice>,
}

impl<'a> KnownDeviceRepository<'a> {
    pub fn new(db: &'a Database) -> Self {
        Self {
            db,
            base: BaseRepository::new(db),
        }
    }

    pub fn find_by_id(&self, id: Uuid) -> AppResult<Option<KnownDevice>> {
        self.base.find_by_id(id)
    }

    /// Upper and lower case are the same: Windows and ADB write some serials differently.
    pub fn find_by_serial(&self, serial: &str) -> AppResult<Option<KnownDevice>> {
        let sql = format!(
            "SELECT * FROM {} WHERE serial = ?1 COLLATE NOCASE AND deleted_at IS NULL \
             ORDER BY last_seen_at DESC LIMIT 1",
            KnownDevice::TABLE
        );
        self.db.with_conn(|c| {
            Ok(c.query_row(&sql, [serial], KnownDevice::from_row)
                .optional()?)
        })
    }

    /// Saves a device the first time it is seen; otherwise moves `lastSeenAt`, at most once a minute.
    pub fn upsert_seen(&self, serial: &str, seen_at: DateTime<Utc>) -> AppResult<KnownDevice> {
        match self.find_by_serial(serial)? {
            None => self.base.insert(KnownDevice::new(serial, seen_at)),
            Some(mut known)
                if (seen_at - known.last_seen_at).num_seconds() >= LAST_SEEN_WRITE_SECS =>
            {
                known.last_seen_at = seen_at;
                self.base.update(known)
            }
            Some(known) => Ok(known),
        }
    }

    /// Saves the nickname, or clears it with `None`.
    pub fn set_nickname(&self, id: Uuid, nickname: Option<String>) -> AppResult<KnownDevice> {
        let mut known = self.require(id)?;
        known.nickname = nickname;
        self.base.update(known)
    }

    /// Puts `path` first, without a duplicate, and keeps the newest few.
    pub fn add_last_destination(&self, id: Uuid, path: &str) -> AppResult<()> {
        let mut known = self.require(id)?;
        known.last_destinations.retain(|p| p != path);
        known.last_destinations.insert(0, path.to_string());
        known.last_destinations.truncate(LAST_DESTINATIONS_KEPT);
        self.base.update(known).map(|_| ())
    }

    pub fn list_all(&self) -> AppResult<Vec<KnownDevice>> {
        let sql = format!(
            "SELECT * FROM {} WHERE deleted_at IS NULL ORDER BY last_seen_at DESC",
            KnownDevice::TABLE
        );
        self.db.with_conn(|c| {
            let mut statement = c.prepare(&sql)?;
            let rows = statement
                .query_map([], KnownDevice::from_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    fn require(&self, id: Uuid) -> AppResult<KnownDevice> {
        self.find_by_id(id)?
            .ok_or_else(|| AppError::not_found("The known device"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::common::db_now;
    use chrono::Duration;

    #[test]
    fn upsert_saves_once_and_writes_last_seen_at_most_once_a_minute() {
        let db = Database::open_in_memory().unwrap();
        let repo = KnownDeviceRepository::new(&db);
        let t0 = db_now();
        let first = repo.upsert_seen("SERIAL01", t0).unwrap();
        assert!(first.base.code.starts_with("DEV-"));
        let soon = repo
            .upsert_seen("SERIAL01", t0 + Duration::seconds(2))
            .unwrap();
        assert_eq!((soon.base.id, soon.last_seen_at), (first.base.id, t0));
        let later = repo
            .upsert_seen("SERIAL01", t0 + Duration::seconds(61))
            .unwrap();
        assert_eq!(later.last_seen_at, t0 + Duration::seconds(61));
        assert_eq!(repo.list_all().unwrap().len(), 1);
    }

    #[test]
    fn nickname_and_last_destinations() {
        let db = Database::open_in_memory().unwrap();
        let repo = KnownDeviceRepository::new(&db);
        let id = repo.upsert_seen("abc", db_now()).unwrap().base.id;
        let other_letters = repo.upsert_seen("ABC", db_now()).unwrap();
        assert_eq!(
            other_letters.base.id, id,
            "one device, however it is written"
        );
        assert_eq!(
            repo.set_nickname(id, Some("Thor".into()))
                .unwrap()
                .nickname
                .as_deref(),
            Some("Thor")
        );
        for path in [
            "/sdcard/a",
            "/sdcard/b",
            "/sdcard/c",
            "/sdcard/d",
            "/sdcard/e",
            "/sdcard/f",
            "/sdcard/b",
        ] {
            repo.add_last_destination(id, path).unwrap();
        }
        let known = repo.find_by_id(id).unwrap().unwrap();
        assert_eq!(
            known.last_destinations,
            [
                "/sdcard/b",
                "/sdcard/f",
                "/sdcard/e",
                "/sdcard/d",
                "/sdcard/c"
            ]
        );
        assert_eq!(
            repo.set_nickname(Uuid::now_v7(), None).unwrap_err().code,
            "NOT_FOUND"
        );
    }
}
