//! Typed configuration read once at start. Every value has a default; the variables exist for development
//! and tests (copyhare-docs: setup/app/configuration.md). User preferences live in settings.

use crate::constants::common::{
    DATA_DIR_NAME, DATABASE_FILE, LOG_DIR_NAME, LOG_LEVEL_DEFAULT, MAX_LANES_DEFAULT,
    MAX_LANES_LIMIT, PLATFORM_TOOLS_DIR_NAME,
};
use crate::errors::{AppError, AppResult};
use std::path::PathBuf;

pub const ENV_DATA_DIR: &str = "COPYHARE_DATA_DIR";
pub const ENV_ADB_PATH: &str = "COPYHARE_ADB_PATH";
pub const ENV_LOG_LEVEL: &str = "COPYHARE_LOG_LEVEL";
pub const ENV_MAX_LANES: &str = "COPYHARE_MAX_LANES";

const LOG_LEVELS: &[&str] = &["error", "warn", "info", "debug", "trace"];

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub data_dir: PathBuf,
    pub adb_path: Option<PathBuf>,
    pub log_level: String,
    pub max_lanes: u8,
}

impl Config {
    pub fn from_env() -> AppResult<Self> {
        Self::from_vars(|name| std::env::var(name).ok())
    }

    /// Reads values through `get`, so tests pass their own; empty values count as unset.
    pub fn from_vars(get: impl Fn(&str) -> Option<String>) -> AppResult<Self> {
        let value = |name: &str| {
            get(name)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };

        let data_dir = match value(ENV_DATA_DIR) {
            Some(dir) => PathBuf::from(dir),
            None => dirs::data_local_dir()
                .ok_or_else(|| AppError::internal("The local app data folder is unknown"))?
                .join(DATA_DIR_NAME),
        };

        let log_level = value(ENV_LOG_LEVEL)
            .unwrap_or_else(|| LOG_LEVEL_DEFAULT.to_string())
            .to_lowercase();
        if !LOG_LEVELS.contains(&log_level.as_str()) {
            return Err(AppError::validation(format!(
                "{ENV_LOG_LEVEL} must be one of {}",
                LOG_LEVELS.join(", ")
            )));
        }

        let max_lanes = match value(ENV_MAX_LANES) {
            None => MAX_LANES_DEFAULT,
            Some(text) => match text.parse::<u8>() {
                Ok(n) if (1..=MAX_LANES_LIMIT).contains(&n) => n,
                _ => {
                    return Err(AppError::validation(format!(
                        "{ENV_MAX_LANES} must be 1 to {MAX_LANES_LIMIT}"
                    )));
                }
            },
        };

        Ok(Self {
            data_dir,
            adb_path: value(ENV_ADB_PATH).map(PathBuf::from),
            log_level,
            max_lanes,
        })
    }

    pub fn database_path(&self) -> PathBuf {
        self.data_dir.join(DATABASE_FILE)
    }

    pub fn log_dir(&self) -> PathBuf {
        self.data_dir.join(LOG_DIR_NAME)
    }

    pub fn platform_tools_dir(&self) -> PathBuf {
        self.data_dir.join(PLATFORM_TOOLS_DIR_NAME)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn config(pairs: &[(&str, &str)]) -> AppResult<Config> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        Config::from_vars(|name| map.get(name).cloned())
    }

    #[test]
    fn defaults_when_nothing_is_set() {
        let c = config(&[]).unwrap();
        assert!(c.data_dir.ends_with("CopyHare"));
        assert_eq!(
            (c.log_level.as_str(), c.max_lanes, c.adb_path),
            ("info", 8, None)
        );
    }

    #[test]
    fn reads_every_variable_and_derives_folders() {
        let c = config(&[
            (ENV_DATA_DIR, "D:\\tmp\\hd"),
            (ENV_ADB_PATH, "C:\\adb\\adb.exe"),
            (ENV_LOG_LEVEL, "DEBUG"),
            (ENV_MAX_LANES, "4"),
        ])
        .unwrap();
        assert_eq!(c.log_level, "debug");
        assert_eq!(c.max_lanes, 4);
        assert_eq!(
            c.database_path(),
            PathBuf::from("D:\\tmp\\hd").join("copyhare.db")
        );
        assert_eq!(c.log_dir(), PathBuf::from("D:\\tmp\\hd").join("logs"));
        assert_eq!(c.adb_path, Some(PathBuf::from("C:\\adb\\adb.exe")));
    }

    #[test]
    fn empty_values_count_as_unset() {
        assert_eq!(config(&[(ENV_MAX_LANES, "  ")]).unwrap().max_lanes, 8);
    }

    #[test]
    fn rejects_bad_values() {
        assert_eq!(
            config(&[(ENV_LOG_LEVEL, "loud")]).unwrap_err().code,
            "VALIDATION_FAILED"
        );
        assert_eq!(
            config(&[(ENV_MAX_LANES, "0")]).unwrap_err().code,
            "VALIDATION_FAILED"
        );
        assert_eq!(
            config(&[(ENV_MAX_LANES, "17")]).unwrap_err().code,
            "VALIDATION_FAILED"
        );
        assert_eq!(
            config(&[(ENV_MAX_LANES, "many")]).unwrap_err().code,
            "VALIDATION_FAILED"
        );
    }
}
