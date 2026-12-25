//! Rolling log files in the data folder: one file a day, the last 14 kept. Keep the returned guard alive
//! for the app's lifetime so buffered lines are written on exit.

use crate::constants::common::{LOG_FILE_PREFIX, LOG_FILES_KEPT};
use crate::errors::{AppError, AppResult};
use std::path::Path;
use tracing::level_filters::LevelFilter;
use tracing_appender::non_blocking::WorkerGuard;

/// Keeps the background log writer alive; dropping it flushes the last lines.
pub type LogGuard = WorkerGuard;
use tracing_appender::rolling::{Builder, Rotation};

pub fn init(log_dir: &Path, level: &str) -> AppResult<WorkerGuard> {
    std::fs::create_dir_all(log_dir)?;
    let appender = Builder::new()
        .rotation(Rotation::DAILY)
        .filename_prefix(LOG_FILE_PREFIX)
        .filename_suffix("log")
        .max_log_files(LOG_FILES_KEPT)
        .build(log_dir)
        .map_err(|e| AppError::internal(format!("cannot open the log folder: {e}")))?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let filter: LevelFilter = level
        .parse()
        .map_err(|_| AppError::validation(format!("unknown log level {level}")))?;
    // A second init (tests, a restarted shell) keeps the first subscriber; that is fine.
    let _ = tracing_subscriber::fmt()
        .with_writer(writer)
        .with_ansi(false)
        .with_max_level(filter)
        .try_init();
    log_panics();
    Ok(guard)
}

/// A panic goes to the log with its place; the usual message on the console stays.
fn log_panics() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let usual = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic| {
            let place = panic.location().map(ToString::to_string);
            let message = panic.payload_as_str().unwrap_or("no message");
            tracing::error!(place, message, "panic");
            usual(panic);
        }));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_a_dated_log_file() {
        let dir = tempfile::tempdir().unwrap();
        let guard = init(dir.path(), "info").unwrap();
        tracing::info!("hello from the test");
        drop(guard);
        let names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            names
                .iter()
                .any(|n| n.starts_with("copyhare") && n.ends_with(".log")),
            "{names:?}"
        );
    }

    #[test]
    fn rejects_unknown_levels() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            init(dir.path(), "loud").unwrap_err().code,
            "VALIDATION_FAILED"
        );
    }
}
