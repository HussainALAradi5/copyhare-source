//! History commands (copyhare-docs: core/services/history/history.md#commands).

use crate::commands::Failure;
use crate::state::AppState;
use copyhare_core::dtos::common::Page;
use copyhare_core::dtos::history::{HistoryItemDto, HistoryQueryDto, ReportFormat};
use tauri::State;
use uuid::Uuid;

#[tauri::command(async)]
pub fn list_history(
    state: State<'_, AppState>,
    query: HistoryQueryDto,
) -> Result<Page<HistoryItemDto>, Failure> {
    Ok(state.history.list_history(&query)?)
}

#[tauri::command(async)]
pub fn save_report_file(
    state: State<'_, AppState>,
    id: Uuid,
    format: ReportFormat,
    path: String,
) -> Result<String, Failure> {
    Ok(state.history.save_report_file(id, format, &path)?)
}

#[tauri::command(async)]
pub fn remove_from_history(state: State<'_, AppState>, id: Uuid) -> Result<(), Failure> {
    Ok(state.history.remove_from_history(id)?)
}

#[tauri::command(async)]
pub fn clear_history(state: State<'_, AppState>) -> Result<usize, Failure> {
    Ok(state.history.clear_history()?)
}

/// How many copies a history of `days` would remove now.
#[tauri::command(async)]
pub fn count_old_history(state: State<'_, AppState>, days: u32) -> Result<usize, Failure> {
    Ok(state.history.count_old(days)?)
}
