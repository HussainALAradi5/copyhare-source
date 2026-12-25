//! SQLite schema, flat and numbered. `PRAGMA user_version` holds the last applied number; each migration
//! runs in its own transaction, so a failed one leaves the database at the previous version.

use crate::errors::AppResult;
use rusqlite::Connection;

pub struct Migration {
    pub version: i64,
    pub name: &'static str,
    pub sql: &'static str,
}

pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "init",
        sql: include_str!("sql/0001_init.sql"),
    },
    Migration {
        version: 2,
        name: "known_devices",
        sql: include_str!("sql/0002_known_devices.sql"),
    },
    Migration {
        version: 3,
        name: "bookmarks",
        sql: include_str!("sql/0003_bookmarks.sql"),
    },
    Migration {
        version: 4,
        name: "transfers",
        sql: include_str!("sql/0004_transfers.sql"),
    },
    Migration {
        version: 5,
        name: "transfer_speed",
        sql: include_str!("sql/0005_transfer_speed.sql"),
    },
    Migration {
        version: 6,
        name: "history",
        sql: include_str!("sql/0006_history.sql"),
    },
    Migration {
        version: 7,
        name: "no_compression",
        sql: include_str!("sql/0007_no_compression.sql"),
    },
];

/// Applies every migration newer than the database; returns the version it ends at.
pub fn run(conn: &mut Connection) -> AppResult<i64> {
    let mut current: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let start = current;
    for migration in MIGRATIONS.iter().filter(|m| m.version > start) {
        let tx = conn.transaction()?;
        tx.execute_batch(migration.sql)?;
        tx.pragma_update(None, "user_version", migration.version)?;
        tx.commit()?;
        tracing::info!(
            version = migration.version,
            name = migration.name,
            "migration applied"
        );
        current = migration.version;
    }
    Ok(current)
}

pub fn latest_version() -> i64 {
    MIGRATIONS.last().map_or(0, |m| m.version)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_numbered_from_one_without_gaps() {
        for (index, migration) in MIGRATIONS.iter().enumerate() {
            assert_eq!(migration.version, index as i64 + 1, "{}", migration.name);
        }
    }

    #[test]
    fn runs_once_and_is_idempotent() {
        let mut conn = Connection::open_in_memory().unwrap();
        assert_eq!(run(&mut conn).unwrap(), latest_version());
        assert_eq!(run(&mut conn).unwrap(), latest_version());
        let tables: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name IN ('code_counters','app_meta')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(tables, 2);
    }

    /// Transfers that ended before history keep their numbers, also when a report cannot be read.
    #[test]
    fn history_takes_over_earlier_transfers() {
        let mut conn = Connection::open_in_memory().unwrap();
        for migration in &MIGRATIONS[..5] {
            conn.execute_batch(migration.sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 5).unwrap();
        let reports = [
            Some(r#"{"durationMs":738465,"averageSpeed":22408534}"#),
            Some("{broken"),
            None,
        ];
        for (index, report) in reports.iter().enumerate() {
            let columns = "id, code, created_at, updated_at, direction, strategy, mode, sources, \
                destination, device_key, request_key, exclude, policy, verify_mode, status";
            let counts = "lanes, compression, skip_too_large, total_bytes, total_files, sent_bytes, \
                sent_files, already_there_files, already_there_bytes, skipped_files, failed_files, \
                removed_originals, kept_originals";
            let sql = format!(
                "INSERT INTO transfer_jobs ({columns}, {counts}, report) \
                 VALUES (?1, ?1{}{}, ?2)",
                ", ''".repeat(13),
                ", 0".repeat(13)
            );
            conn.execute(&sql, rusqlite::params![index.to_string(), report])
                .unwrap();
        }
        run(&mut conn).unwrap();
        assert!(
            conn.prepare("SELECT compression FROM transfer_jobs")
                .is_err()
        );
        let mut statement = conn
            .prepare("SELECT duration_ms, average_speed FROM transfer_jobs ORDER BY id")
            .unwrap();
        let rows: Vec<(i64, i64)> = statement
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(rows, [(738_465, 22_408_534), (0, 0), (0, 0)]);
    }
}
