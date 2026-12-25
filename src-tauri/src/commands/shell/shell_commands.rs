//! Shell commands (copyhare-docs: core/services/shell/shell.md#commands).

use crate::commands::Failure;
use crate::state::AppState;
use crate::windows;
use copyhare_core::dtos::devices::LocationDto;
use copyhare_core::dtos::shell::{ExplorerPasteDto, OpenRequestDto, PasteDto};
use copyhare_core::enums::transfers::ConflictPolicy;
use tauri::{AppHandle, State};
use uuid::Uuid;

#[tauri::command(async)]
pub fn get_explorer_paste(state: State<'_, AppState>) -> Result<ExplorerPasteDto, Failure> {
    Ok(state.shell.get_explorer_paste()?)
}

#[tauri::command(async)]
pub fn set_explorer_paste(
    state: State<'_, AppState>,
    on: bool,
) -> Result<ExplorerPasteDto, Failure> {
    Ok(state.shell.set_explorer_paste(on)?)
}

#[tauri::command(async)]
pub fn paste_from_clipboard(
    state: State<'_, AppState>,
    target: LocationDto,
) -> Result<PasteDto, Failure> {
    Ok(state.shell.paste_from_clipboard(target)?)
}

/// Files dropped on a device or folder in the window.
#[tauri::command(async)]
pub fn send_files(
    state: State<'_, AppState>,
    sources: Vec<String>,
    target: LocationDto,
) -> Result<PasteDto, Failure> {
    Ok(state.shell.send_files(sources, target)?)
}

#[tauri::command(async)]
pub fn copy_to_clipboard(
    state: State<'_, AppState>,
    sources: Vec<LocationDto>,
) -> Result<(), Failure> {
    Ok(state.shell.copy_to_clipboard(&sources)?)
}

/// What Explorer's menu sent, once.
#[tauri::command(async)]
pub fn take_open_request(state: State<'_, AppState>) -> Result<Option<OpenRequestDto>, Failure> {
    Ok(state.shell.take_open_request())
}

/// Shows the PC folder a paste went to.
#[tauri::command(async)]
pub fn open_paste_folder(state: State<'_, AppState>, id: Uuid) -> Result<(), Failure> {
    Ok(state.shell.open_paste_folder(id)?)
}

/// Every paste the copy window shows.
#[tauri::command(async)]
pub fn list_pastes(state: State<'_, AppState>) -> Vec<PasteDto> {
    state.shell.list_pastes()
}

#[tauri::command(async)]
pub fn get_paste(state: State<'_, AppState>, id: Uuid) -> Result<PasteDto, Failure> {
    Ok(state.shell.get_paste(id)?)
}

#[tauri::command(async)]
pub fn answer_paste(
    state: State<'_, AppState>,
    id: Uuid,
    policy: ConflictPolicy,
) -> Result<PasteDto, Failure> {
    Ok(state.shell.answer_paste(id, policy)?)
}

#[tauri::command(async)]
pub fn close_paste(state: State<'_, AppState>, id: Uuid) {
    state.shell.close_paste(id);
}

/// Hands a paste that does not fit to the main window, where the user chooses what to copy.
#[tauri::command(async)]
pub fn choose_for_paste(
    app: AppHandle,
    state: State<'_, AppState>,
    id: Uuid,
) -> Result<(), Failure> {
    state.shell.choose_for_paste(id)?;
    windows::show_main(&app, None);
    Ok(())
}

/// Brings the main window to the front, at one transfer when `transfer_id` is given.
#[tauri::command(async)]
pub fn open_main_window(app: AppHandle, transfer_id: Option<Uuid>) {
    windows::show_main(&app, transfer_id);
}

/// Fits the calling copy window to its view: compact, detailed, or `lanes` high for several copies.
#[tauri::command(async)]
pub fn resize_copy_window(
    window: tauri::WebviewWindow,
    detailed: bool,
    pixel_ratio: f64,
    lanes: Option<windows::LanesDto>,
) {
    windows::resize_copy_window(&window, detailed, pixel_ratio, lanes);
}
