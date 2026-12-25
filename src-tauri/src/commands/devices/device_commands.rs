//! Devices and ADB. `async` runs each on a worker thread, so ADB calls never block the window.

use crate::commands::Failure;
use crate::state::AppState;
use copyhare_core::dtos::devices::{AdbStatusDto, DeviceDetailsDto, DeviceDto};
use tauri::State;
use uuid::Uuid;

#[tauri::command(async)]
pub fn list_devices(state: State<'_, AppState>) -> Vec<DeviceDto> {
    state.devices.list_devices()
}

#[tauri::command(async)]
pub fn get_device_details(
    state: State<'_, AppState>,
    device_id: Uuid,
) -> Result<DeviceDetailsDto, Failure> {
    Ok(state.devices.get_device_details(device_id)?)
}

#[tauri::command(async)]
pub fn rename_device(
    state: State<'_, AppState>,
    device_id: Uuid,
    nickname: Option<String>,
) -> Result<DeviceDto, Failure> {
    Ok(state.devices.rename_device(device_id, nickname)?)
}

#[tauri::command(async)]
pub fn install_adb(state: State<'_, AppState>) -> Result<AdbStatusDto, Failure> {
    Ok(state.devices.install_adb()?)
}

#[tauri::command(async)]
pub fn get_adb_status(state: State<'_, AppState>) -> AdbStatusDto {
    state.devices.get_adb_status()
}

#[tauri::command(async)]
pub fn set_adb_path(state: State<'_, AppState>, path: String) -> Result<AdbStatusDto, Failure> {
    Ok(state.devices.set_adb_path(&path)?)
}

#[tauri::command(async)]
pub fn restart_adb_server(state: State<'_, AppState>) -> Result<AdbStatusDto, Failure> {
    Ok(state.devices.restart_adb_server()?)
}
