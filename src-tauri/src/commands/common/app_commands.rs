use crate::state::AppState;
use copyhare_core::dtos::common::{AppInfoDto, HealthDto};
use tauri::{AppHandle, State};

#[tauri::command]
pub fn get_app_info(app: AppHandle, state: State<'_, AppState>) -> AppInfoDto {
    AppInfoDto {
        // The version an update is compared with.
        version: app.package_info().version.to_string(),
        ..state.app.get_app_info()
    }
}

#[tauri::command]
pub fn check_health(state: State<'_, AppState>) -> HealthDto {
    state.app.check_health()
}

/// Development builds only: fails with the given code, to check the UI's error messages end to end.
#[cfg(debug_assertions)]
#[tauri::command]
pub fn debug_fail(code: String) -> Result<(), crate::commands::Failure> {
    let code = copyhare_core::errors::codes::ALL
        .iter()
        .copied()
        .find(|c| *c == code)
        .unwrap_or("INTERNAL_ERROR");
    Err(copyhare_core::errors::AppError::new(code, format!("debug_fail asked for {code}")).into())
}
