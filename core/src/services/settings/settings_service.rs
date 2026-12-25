//! Reads, changes, and resets the settings (copyhare-docs: core/services/settings/settings.md).

use super::saved_settings::{read_settings, remove_settings, save_setting};
use crate::dtos::settings::{Settings, SettingsDto};
use crate::errors::AppResult;
use crate::repositories::common::Database;
use crate::services::devices::DeviceService;
use crate::services::history::HistoryService;
use crate::services::transfers::TransferService;
use std::sync::Arc;

pub struct SettingsService {
    db: Arc<Database>,
    devices: Arc<DeviceService>,
    transfers: Arc<TransferService>,
    history: Arc<HistoryService>,
}

impl SettingsService {
    pub fn new(
        db: Arc<Database>,
        devices: Arc<DeviceService>,
        transfers: Arc<TransferService>,
        history: Arc<HistoryService>,
    ) -> Self {
        Self {
            db,
            devices,
            transfers,
            history,
        }
    }

    pub fn get_settings(&self) -> AppResult<SettingsDto> {
        Ok(read_settings(&self.db)?.into())
    }

    /// Checks and saves one setting; what it changes now changes at once.
    pub fn update_setting(&self, name: &str, value: &str) -> AppResult<SettingsDto> {
        let before = read_settings(&self.db)?;
        save_setting(&self.db, name, value)?;
        tracing::info!(name, value, "setting changed");
        self.apply(&before)
    }

    /// Every setting back to its default. "Replace Windows copy" and the chosen adb.exe are not settings here.
    pub fn reset_settings(&self) -> AppResult<SettingsDto> {
        let before = read_settings(&self.db)?;
        remove_settings(&self.db)?;
        tracing::info!("settings back to default");
        self.apply(&before)
    }

    fn apply(&self, before: &Settings) -> AppResult<SettingsDto> {
        let now = read_settings(&self.db)?;
        if now.show_emulators != before.show_emulators {
            self.devices.emit_if_changed();
        }
        if now.keep_awake != before.keep_awake {
            self.transfers.update_awake();
        }
        if now.copies_at_once > before.copies_at_once {
            self.transfers.start_waiting_copies();
        }
        if now.history_days != before.history_days {
            self.history.remove_old();
        }
        Ok(now.into())
    }
}
