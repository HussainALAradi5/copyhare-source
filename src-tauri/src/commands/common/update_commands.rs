//! Commands for new versions (copyhare-docs: core/services/common/updates.md#commands).

use crate::commands::Failure;
use crate::updates::{self, UpdateStateDto};
use tauri::AppHandle;

#[tauri::command]
pub fn get_update_state(app: AppHandle) -> UpdateStateDto {
    updates::state(&app)
}

/// Closes the line that says CopyHare updated itself.
#[tauri::command]
pub fn close_installed_update(app: AppHandle) -> UpdateStateDto {
    updates::close_installed(&app)
}

#[tauri::command]
pub async fn check_for_update(app: AppHandle) -> Result<UpdateStateDto, Failure> {
    Ok(updates::look(&app).await?)
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), Failure> {
    Ok(updates::install(&app).await?)
}
