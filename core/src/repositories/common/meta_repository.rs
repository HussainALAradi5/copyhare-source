//! Key-value facts in `app_meta`: the settings, the chosen adb.exe, and "Replace Windows copy".

use super::Database;
use crate::errors::AppResult;
use rusqlite::OptionalExtension;

/// "true" or "false"; missing while the first-run question is open.
pub const KEY_EXPLORER_PASTE: &str = "settings.explorerPaste";
pub const KEY_ADB_PATH: &str = "settings.adbPath";
/// When CopyHare last asked for a new version by itself, answered or not.
pub const KEY_LAST_UPDATE_TRY: &str = "updates.lastTry";
/// When it last got an answer.
pub const KEY_LAST_UPDATE_ANSWER: &str = "updates.lastAnswer";
/// The version that could not be installed by itself, and when.
pub const KEY_FAILED_UPDATE: &str = "updates.lastFailed";
/// The version CopyHare installs or installed by itself, until the user has read about it.
pub const KEY_SELF_UPDATE: &str = "updates.byItself";

pub struct MetaRepository<'a> {
    db: &'a Database,
}

impl<'a> MetaRepository<'a> {
    pub fn new(db: &'a Database) -> Self {
        Self { db }
    }

    pub fn get(&self, key: &str) -> AppResult<Option<String>> {
        self.db.with_conn(|c| {
            Ok(
                c.query_row("SELECT value FROM app_meta WHERE key = ?1", [key], |r| {
                    r.get(0)
                })
                .optional()?,
            )
        })
    }

    /// Saves the value, or removes the key when `value` is `None`.
    pub fn set(&self, key: &str, value: Option<&str>) -> AppResult<()> {
        self.db.with_conn(|c| {
            match value {
                Some(v) => c.execute(
                    "INSERT INTO app_meta (key, value) VALUES (?1, ?2)
                     ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                    [key, v],
                )?,
                None => c.execute("DELETE FROM app_meta WHERE key = ?1", [key])?,
            };
            Ok(())
        })
    }

    /// Removes the keys, all or none.
    pub fn remove_all(&self, keys: &[String]) -> AppResult<()> {
        self.db.transaction(|tx| {
            for key in keys {
                tx.execute("DELETE FROM app_meta WHERE key = ?1", [key])?;
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_replaces_and_removes_values() {
        let db = Database::open_in_memory().unwrap();
        let meta = MetaRepository::new(&db);
        assert_eq!(meta.get(KEY_ADB_PATH).unwrap(), None);
        meta.set(KEY_ADB_PATH, Some("C:\\a\\adb.exe")).unwrap();
        meta.set(KEY_ADB_PATH, Some("C:\\b\\adb.exe")).unwrap();
        assert_eq!(
            meta.get(KEY_ADB_PATH).unwrap().as_deref(),
            Some("C:\\b\\adb.exe")
        );
        meta.set(KEY_ADB_PATH, None).unwrap();
        assert_eq!(meta.get(KEY_ADB_PATH).unwrap(), None);
        meta.set("a", Some("1")).unwrap();
        meta.set("b", Some("2")).unwrap();
        meta.remove_all(&["a".into(), "missing".into()]).unwrap();
        assert_eq!(meta.get("a").unwrap(), None);
        assert_eq!(meta.get("b").unwrap().as_deref(), Some("2"));
    }
}
