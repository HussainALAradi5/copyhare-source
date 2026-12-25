//! The SQLite connection: opened once in the data folder, migrated at open, shared behind a mutex.

use crate::errors::{AppError, AppResult, codes};
use crate::migrations;
use rusqlite::{Connection, Transaction};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

pub struct Database {
    conn: Mutex<Connection>,
}

impl Database {
    /// Opens (or creates) the database file, sets safe pragmas, and applies migrations.
    pub fn open(path: &Path) -> AppResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Self::prepare(Connection::open(path)?)
    }

    /// Like `open`, but a damaged file is set aside and a new one started: CopyHare's own data is worth less
    /// than CopyHare starting. The second value is where the damaged one is kept.
    pub fn open_or_start_new(path: &Path) -> AppResult<(Self, Option<PathBuf>)> {
        let error = match Self::open(path).and_then(|db| db.check().map(|()| db)) {
            Ok(db) => return Ok((db, None)),
            Err(error) if error.code == codes::DATABASE_DAMAGED => error,
            Err(error) => return Err(error),
        };
        tracing::error!(%error, "the database is damaged; starting a new one");
        let kept = set_aside(path)?;
        Ok((Self::open(path)?, Some(kept)))
    }

    /// Reads the whole file once; a few milliseconds even after thousands of copies.
    fn check(&self) -> AppResult<()> {
        let answer: String =
            self.with_conn(|c| Ok(c.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?))?;
        if answer == "ok" {
            return Ok(());
        }
        Err(AppError::new(codes::DATABASE_DAMAGED, answer))
    }

    pub fn open_in_memory() -> AppResult<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(mut conn: Connection) -> AppResult<Self> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        migrations::run(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// After a panic elsewhere the connection is still good: its transaction was rolled back.
    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn with_conn<T>(&self, work: impl FnOnce(&Connection) -> AppResult<T>) -> AppResult<T> {
        let guard = self.lock();
        work(&guard)
    }

    /// Runs `work` in one transaction: committed when it returns `Ok`, rolled back otherwise.
    pub fn transaction<T>(
        &self,
        work: impl FnOnce(&Transaction<'_>) -> AppResult<T>,
    ) -> AppResult<T> {
        let mut conn = self.lock();
        let tx = conn.transaction()?;
        let result = work(&tx)?;
        tx.commit()?;
        Ok(result)
    }

    /// `SELECT 1`: the health check.
    pub fn ping(&self) -> AppResult<()> {
        self.with_conn(|c| {
            Ok(c.query_row("SELECT 1", [], |row| row.get::<_, i64>(0))
                .map(|_| ())?)
        })
    }

    pub fn schema_version(&self) -> AppResult<i64> {
        self.with_conn(|c| Ok(c.query_row("PRAGMA user_version", [], |row| row.get(0))?))
    }
}

/// Renames the file, with the two SQLite keeps beside it, to `copyhare-damaged-<time>.db`.
fn set_aside(path: &Path) -> AppResult<PathBuf> {
    let time = chrono::Local::now().format("%Y-%m-%d-%H%M%S");
    let kept = path.with_file_name(format!("copyhare-damaged-{time}.db"));
    std::fs::rename(path, &kept)?;
    for ending in ["-wal", "-shm"] {
        let beside = |file: &Path| PathBuf::from(format!("{}{ending}", file.display()));
        if beside(path).exists() {
            std::fs::rename(beside(path), beside(&kept))?;
        }
    }
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_file_is_set_aside_and_a_good_one_stays() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("copyhare.db");
        let add = |db: &Database| {
            db.with_conn(|c| {
                c.execute("INSERT INTO app_meta (key, value) VALUES ('a', '1')", [])?;
                Ok(c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")?)
            })
        };
        add(&Database::open_or_start_new(&path).unwrap().0).unwrap();
        let (db, kept) = Database::open_or_start_new(&path).unwrap();
        assert!(kept.is_none(), "a good file stays");
        assert!(add(&db).is_err(), "and so does what is in it");
        drop(db);

        let good = std::fs::read(&path).unwrap();
        let mut middle = good.clone();
        middle[4096..12_288].fill(0xa5);
        for (case, bad) in [
            (
                "not a database",
                b"not a database at all, just some text".repeat(9),
            ),
            ("pages overwritten", middle),
            ("cut off", good[..good.len() / 2].to_vec()),
        ] {
            std::fs::write(&path, &bad).unwrap();
            let (db, kept) = Database::open_or_start_new(&path).unwrap();
            let kept = kept.unwrap_or_else(|| panic!("{case} was not noticed"));
            assert_eq!(std::fs::read(&kept).unwrap().len(), bad.len(), "{case}");
            add(&db).unwrap();
            drop(db);
            std::fs::remove_file(kept).unwrap();
        }
    }

    #[test]
    fn a_panic_while_it_is_used_does_not_block_it() {
        let db = Database::open_in_memory().unwrap();
        let work = || db.transaction(|_| -> AppResult<()> { panic!("on purpose") });
        assert!(crate::utilities::common::guard::no_panic("the test", work).is_err());
        db.ping().unwrap();
    }

    #[test]
    fn opens_a_file_creates_folders_and_migrates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("copyhare.db");
        let db = Database::open(&path).unwrap();
        db.ping().unwrap();
        assert_eq!(db.schema_version().unwrap(), migrations::latest_version());
        assert!(path.exists());
        drop(db);
        assert_eq!(
            Database::open(&path).unwrap().schema_version().unwrap(),
            migrations::latest_version()
        );
    }

    #[test]
    fn another_program_holding_the_file_gives_an_error_and_later_it_works() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("copyhare.db");
        let db = Database::open(&path).unwrap();
        let other = Connection::open(&path).unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        let add = || {
            db.transaction(|tx| {
                tx.execute("INSERT INTO app_meta (key, value) VALUES ('a', '1')", [])?;
                Ok(())
            })
        };
        assert_eq!(add().unwrap_err().code, codes::DATABASE_ERROR);
        // It is busy, not damaged: nothing is set aside.
        assert!(Database::open_or_start_new(&path).unwrap().1.is_none());
        other.execute_batch("ROLLBACK").unwrap();
        add().unwrap();
    }

    #[test]
    fn failed_work_rolls_back() {
        let db = Database::open_in_memory().unwrap();
        let result: AppResult<()> = db.transaction(|tx| {
            tx.execute("INSERT INTO app_meta (key, value) VALUES ('a', '1')", [])?;
            Err(AppError::validation("stop"))
        });
        assert!(result.is_err());
        let count: i64 = db
            .with_conn(|c| Ok(c.query_row("SELECT count(*) FROM app_meta", [], |r| r.get(0))?))
            .unwrap();
        assert_eq!(count, 0);
    }
}
