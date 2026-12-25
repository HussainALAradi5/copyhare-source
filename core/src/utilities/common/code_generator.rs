//! Readable codes such as `TRF-000123`, one counter per prefix, bumped inside the caller's transaction.

use crate::constants::common::CODE_DIGITS;
use crate::errors::{AppError, AppResult};
use rusqlite::Connection;

/// The next code for `prefix` (2 to 5 capital letters). Call it in the same transaction as the insert.
pub fn next_code(conn: &Connection, prefix: &str) -> AppResult<String> {
    if !(2..=5).contains(&prefix.len()) || !prefix.chars().all(|c| c.is_ascii_uppercase()) {
        return Err(AppError::validation(format!(
            "code prefix {prefix:?} must be 2 to 5 capital letters"
        )));
    }
    let value: i64 = conn.query_row(
        "INSERT INTO code_counters (prefix, last_value) VALUES (?1, 1)
         ON CONFLICT(prefix) DO UPDATE SET last_value = last_value + 1
         RETURNING last_value",
        [prefix],
        |row| row.get(0),
    )?;
    Ok(format!("{prefix}-{value:0CODE_DIGITS$}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repositories::common::Database;

    #[test]
    fn counts_per_prefix_with_six_digits() {
        let db = Database::open_in_memory().unwrap();
        let codes: Vec<String> = db
            .transaction(|tx| {
                Ok(vec![
                    next_code(tx, "TRF")?,
                    next_code(tx, "TRF")?,
                    next_code(tx, "DEV")?,
                ])
            })
            .unwrap();
        assert_eq!(codes, ["TRF-000001", "TRF-000002", "DEV-000001"]);
    }

    #[test]
    fn rolled_back_inserts_give_the_number_back() {
        let db = Database::open_in_memory().unwrap();
        let _ = db.transaction(|tx| -> AppResult<()> {
            next_code(tx, "TRF")?;
            Err(AppError::validation("insert failed"))
        });
        assert_eq!(
            db.transaction(|tx| next_code(tx, "TRF")).unwrap(),
            "TRF-000001"
        );
    }

    #[test]
    fn rejects_bad_prefixes() {
        let db = Database::open_in_memory().unwrap();
        for prefix in ["t", "trf", "TOOLONG", "T1"] {
            assert_eq!(
                db.transaction(|tx| next_code(tx, prefix)).unwrap_err().code,
                "VALIDATION_FAILED"
            );
        }
    }
}
