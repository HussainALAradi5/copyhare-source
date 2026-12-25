//! App facts and the health of its parts: database, ADB, data folder.

use crate::config::Config;
use crate::constants::common::APP_NAME;
use crate::dtos::common::{AdbCheckDto, AppFolder, AppInfoDto, CheckDto, HealthDto};
use crate::errors::{AppError, AppResult, codes};
use crate::repositories::common::Database;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The ADB part of the health check; the device service answers it.
pub trait AdbHealth: Send + Sync {
    fn adb_check(&self) -> AdbCheckDto;
}

pub struct AppService {
    config: Config,
    db: Arc<Database>,
    adb: Arc<dyn AdbHealth>,
}

impl AppService {
    pub fn new(config: Config, db: Arc<Database>, adb: Arc<dyn AdbHealth>) -> Self {
        Self { config, db, adb }
    }

    pub fn get_app_info(&self) -> AppInfoDto {
        AppInfoDto {
            name: APP_NAME.into(),
            version: env!("CARGO_PKG_VERSION").into(),
            data_dir: self.config.data_dir.display().to_string(),
            log_dir: self.config.log_dir().display().to_string(),
        }
    }

    /// Shows the data or the log folder in Explorer.
    pub fn open_folder(&self, folder: AppFolder) -> AppResult<()> {
        let path = self.folder_of(folder)?;
        std::process::Command::new("explorer.exe")
            .arg(path)
            .spawn()?;
        Ok(())
    }

    fn folder_of(&self, folder: AppFolder) -> AppResult<PathBuf> {
        let path = match folder {
            AppFolder::Data => self.config.data_dir.clone(),
            AppFolder::Logs => self.config.log_dir(),
        };
        if path.is_dir() {
            return Ok(path);
        }
        Err(AppError::new(codes::FOLDER_NOT_FOUND, "The folder is gone"))
    }

    /// Each check reports ok or the code that explains it; the health check itself never fails.
    pub fn check_health(&self) -> HealthDto {
        HealthDto {
            database: match self.db.ping() {
                Ok(()) => CheckDto::ok(),
                Err(error) => CheckDto::failed(error.code),
            },
            adb: self.adb.adb_check(),
            data_dir: if is_writable(&self.config.data_dir) {
                CheckDto::ok()
            } else {
                CheckDto::failed(codes::DATA_DIR_NOT_WRITABLE)
            },
        }
    }
}

fn is_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".write-test-{}", uuid::Uuid::now_v7()));
    let written = std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::write(&probe, b"ok"))
        .is_ok();
    let _ = std::fs::remove_file(&probe);
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoAdb;
    impl AdbHealth for NoAdb {
        fn adb_check(&self) -> AdbCheckDto {
            AdbCheckDto {
                ok: false,
                code: Some(codes::ADB_NOT_AVAILABLE),
                version: None,
            }
        }
    }

    fn service(dir: &Path, adb: Option<std::path::PathBuf>) -> AppService {
        let config = Config {
            data_dir: dir.to_path_buf(),
            adb_path: adb,
            log_level: "info".into(),
            max_lanes: 8,
        };
        AppService::new(
            config,
            Arc::new(Database::open_in_memory().unwrap()),
            Arc::new(NoAdb),
        )
    }

    #[test]
    fn app_info_names_the_folders() {
        let dir = tempfile::tempdir().unwrap();
        let info = service(dir.path(), None).get_app_info();
        assert_eq!(
            (info.name.as_str(), info.version.as_str()),
            ("CopyHare", env!("CARGO_PKG_VERSION"))
        );
        assert!(info.log_dir.ends_with("logs"));
    }

    #[test]
    fn only_folders_that_exist_open() {
        let dir = tempfile::tempdir().unwrap();
        let app = service(dir.path(), None);
        assert_eq!(app.folder_of(AppFolder::Data).unwrap(), dir.path());
        let missing = app.folder_of(AppFolder::Logs).unwrap_err();
        assert_eq!(missing.code, codes::FOLDER_NOT_FOUND);
    }

    #[test]
    fn health_reports_each_part() {
        let dir = tempfile::tempdir().unwrap();
        let health = service(dir.path(), Some(dir.path().join("missing-adb.exe"))).check_health();
        assert_eq!(health.database, CheckDto::ok());
        assert_eq!(health.data_dir, CheckDto::ok());
        assert_eq!(
            (health.adb.ok, health.adb.code),
            (false, Some("ADB_NOT_AVAILABLE"))
        );
        assert_eq!(
            std::fs::read_dir(dir.path()).unwrap().count(),
            0,
            "the write probe is removed"
        );
    }

    #[test]
    fn health_serializes_in_camel_case() {
        let dir = tempfile::tempdir().unwrap();
        let json = serde_json::to_value(service(dir.path(), None).check_health()).unwrap();
        assert_eq!(json["dataDir"]["ok"], true);
        assert!(json["database"].get("code").is_none());
    }
}
