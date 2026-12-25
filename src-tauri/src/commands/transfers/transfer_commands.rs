//! Transfer commands (copyhare-docs: core/services/transfers/transfers.md#commands). Planning scans and
//! lists, so every command runs on a worker thread.

use crate::commands::Failure;
use crate::state::AppState;
use copyhare_core::dtos::transfers::{
    LibraryPresetDto, NewTransferDto, PlanAndStartDto, SavePresetDto, TransferDetailDto,
    TransferJobDto, TransferPlanDto,
};
use tauri::State;
use uuid::Uuid;

#[tauri::command(async)]
pub fn plan_transfer(
    state: State<'_, AppState>,
    dto: NewTransferDto,
) -> Result<TransferPlanDto, Failure> {
    Ok(state.transfers.plan_transfer(dto)?)
}

#[tauri::command(async)]
pub fn start_transfer(
    state: State<'_, AppState>,
    plan_id: Uuid,
) -> Result<TransferJobDto, Failure> {
    let job = state.transfers.start_transfer(plan_id)?;
    state.shell.show_started(&job);
    Ok(job)
}

#[tauri::command(async)]
pub fn plan_and_start_transfer(
    state: State<'_, AppState>,
    dto: NewTransferDto,
) -> Result<PlanAndStartDto, Failure> {
    let answer = state.transfers.plan_and_start(dto)?;
    if let Some(job) = &answer.job {
        state.shell.show_started(job);
    }
    Ok(answer)
}

#[tauri::command(async)]
pub fn resume_transfer(state: State<'_, AppState>, id: Uuid) -> Result<TransferJobDto, Failure> {
    Ok(state.transfers.resume_transfer(id)?)
}

#[tauri::command(async)]
pub fn pause_transfer(
    state: State<'_, AppState>,
    id: Uuid,
    now: bool,
) -> Result<TransferJobDto, Failure> {
    Ok(state.transfers.pause_transfer(id, now)?)
}

#[tauri::command(async)]
pub fn set_transfer_first(
    state: State<'_, AppState>,
    id: Uuid,
    first: bool,
) -> Result<TransferJobDto, Failure> {
    Ok(state.transfers.set_first(id, first)?)
}

#[tauri::command(async)]
pub fn set_transfer_speed_limit(
    state: State<'_, AppState>,
    id: Uuid,
    limit: u64,
) -> Result<TransferJobDto, Failure> {
    Ok(state.transfers.set_speed_limit(id, limit)?)
}

#[tauri::command(async)]
pub fn set_equal_speed(state: State<'_, AppState>) -> Result<(), Failure> {
    Ok(state.transfers.set_equal_speed()?)
}

#[tauri::command(async)]
pub fn cancel_transfer(state: State<'_, AppState>, id: Uuid) -> Result<TransferJobDto, Failure> {
    Ok(state.transfers.cancel_transfer(id)?)
}

#[tauri::command(async)]
pub fn get_queue(state: State<'_, AppState>) -> Result<Vec<TransferJobDto>, Failure> {
    Ok(state.transfers.get_queue()?)
}

#[tauri::command(async)]
pub fn get_transfer(state: State<'_, AppState>, id: Uuid) -> Result<TransferDetailDto, Failure> {
    Ok(state.transfers.get_transfer(id)?)
}

#[tauri::command(async)]
pub fn list_presets(
    state: State<'_, AppState>,
    device_id: Uuid,
) -> Result<Vec<LibraryPresetDto>, Failure> {
    Ok(state.transfers.list_presets(device_id)?)
}

#[tauri::command(async)]
pub fn save_preset(
    state: State<'_, AppState>,
    dto: SavePresetDto,
) -> Result<LibraryPresetDto, Failure> {
    Ok(state.transfers.save_preset(dto)?)
}

#[tauri::command(async)]
pub fn delete_preset(state: State<'_, AppState>, id: Uuid) -> Result<(), Failure> {
    Ok(state.transfers.delete_preset(id)?)
}
