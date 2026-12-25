//! Settings commands (copyhare-docs: core/services/settings/settings.md#commands).

use crate::commands::Failure;
use crate::state::AppState;
use copyhare_core::dtos::common::AppFolder;
use copyhare_core::dtos::settings::SettingsDto;
use tauri::State;

#[tauri::command(async)]
pub fn get_settings(state: State<'_, AppState>) -> Result<SettingsDto, Failure> {
    Ok(state.settings.get_settings()?)
}

#[tauri::command(async)]
pub fn update_setting(
    state: State<'_, AppState>,
    key: String,
    value: String,
) -> Result<SettingsDto, Failure> {
    Ok(state.settings.update_setting(&key, &value)?)
}

#[tauri::command(async)]
pub fn reset_settings(state: State<'_, AppState>) -> Result<SettingsDto, Failure> {
    Ok(state.settings.reset_settings()?)
}

#[tauri::command(async)]
pub fn open_app_folder(state: State<'_, AppState>, folder: AppFolder) -> Result<(), Failure> {
    Ok(state.app.open_folder(folder)?)
}
