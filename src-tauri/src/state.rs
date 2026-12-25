use copyhare_core::services::browse::{BookmarkService, BrowseService};
use copyhare_core::services::common::{AppService, UpdateRules};
use copyhare_core::services::devices::DeviceService;
use copyhare_core::services::history::HistoryService;
use copyhare_core::services::settings::SettingsService;
use copyhare_core::services::shell::ShellService;
use copyhare_core::services::transfers::TransferService;
use copyhare_core::utilities::common::logging::LogGuard;
use std::sync::Arc;

/// Everything the commands share, created once in `setup`.
pub struct AppState {
    pub app: AppService,
    pub devices: Arc<DeviceService>,
    pub browse: BrowseService,
    pub bookmarks: BookmarkService,
    pub transfers: Arc<TransferService>,
    pub history: Arc<HistoryService>,
    pub settings: SettingsService,
    pub shell: Arc<ShellService>,
    pub updates: UpdateRules,
    /// Keeps the log writer alive until the app exits.
    pub _log_guard: LogGuard,
}
