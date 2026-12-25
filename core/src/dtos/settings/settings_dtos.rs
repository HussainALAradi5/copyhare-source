//! Settings DTOs (copyhare-docs: core/services/settings/settings.md).

use crate::constants::transfers::{COPIES_PER_DEVICE, LANES_DEFAULT};
use crate::enums::transfers::VerifyMode;
use serde::Serialize;

/// What a waiting copy does when its device is plugged in again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DeviceReturn {
    Resume,
    Ask,
}

/// Where a copy started in the main window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ShowCopiesIn {
    /// The copy window opens and the main window goes to the taskbar.
    SmallWindow,
    Both,
    MainWindow,
}

/// Every setting the core keeps.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub show_copies_in: ShowCopiesIn,
    pub when_device_returns: DeviceReturn,
    pub keep_awake: bool,
    /// Android devices go into photo mode while a big copy to them runs.
    pub photo_mode: bool,
    /// Bytes per second for new copies; 0 for no limit.
    pub speed_limit: u64,
    /// Days an ended copy stays in history; 0 for always.
    pub history_days: u32,
    pub show_emulators: bool,
    pub verify_mode: VerifyMode,
    pub copies_at_once: usize,
    pub lanes: u32,
    /// Once a day.
    pub look_for_updates: bool,
    /// Installs what was found while CopyHare waits in the tray; otherwise it is only offered.
    pub install_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            show_copies_in: ShowCopiesIn::SmallWindow,
            when_device_returns: DeviceReturn::Resume,
            keep_awake: true,
            photo_mode: true,
            speed_limit: 0,
            history_days: 0,
            show_emulators: false,
            verify_mode: VerifyMode::Size,
            copies_at_once: COPIES_PER_DEVICE,
            lanes: LANES_DEFAULT,
            look_for_updates: true,
            install_updates: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SettingsDto {
    #[serde(flatten)]
    pub settings: Settings,
    pub defaults: Settings,
}

impl From<Settings> for SettingsDto {
    fn from(settings: Settings) -> Self {
        Self {
            settings,
            defaults: Settings::default(),
        }
    }
}
