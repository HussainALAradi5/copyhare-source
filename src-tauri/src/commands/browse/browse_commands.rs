//! Folder listings and file management. `async` runs each on a worker thread.

use crate::commands::Failure;
use crate::state::AppState;
use copyhare_core::dtos::browse::{
    BrowseRootDto, DeleteResultDto, FileEntryDto, FolderListingDto, FolderSizesDto, FreeSpaceDto,
};
use copyhare_core::dtos::devices::LocationDto;
use tauri::State;
use uuid::Uuid;

#[tauri::command(async)]
pub fn list_folder(
    state: State<'_, AppState>,
    location: LocationDto,
    show_hidden: bool,
) -> Result<FolderListingDto, Failure> {
    Ok(state.browse.list_folder(&location, show_hidden)?)
}

#[tauri::command(async)]
pub fn list_storage_roots(
    state: State<'_, AppState>,
    device_id: Option<Uuid>,
) -> Result<Vec<BrowseRootDto>, Failure> {
    Ok(state.browse.list_storage_roots(device_id)?)
}

#[tauri::command(async)]
pub fn create_folder(
    state: State<'_, AppState>,
    parent: LocationDto,
    name: String,
) -> Result<FileEntryDto, Failure> {
    Ok(state.browse.create_folder(&parent, &name)?)
}

#[tauri::command(async)]
pub fn rename_entry(
    state: State<'_, AppState>,
    location: LocationDto,
    new_name: String,
) -> Result<FileEntryDto, Failure> {
    Ok(state.browse.rename_entry(&location, &new_name)?)
}

#[tauri::command(async)]
pub fn delete_entries(
    state: State<'_, AppState>,
    locations: Vec<LocationDto>,
    confirmed: bool,
) -> Result<DeleteResultDto, Failure> {
    Ok(state.browse.delete_entries(&locations, confirmed)?)
}

#[tauri::command(async)]
pub fn get_free_space(
    state: State<'_, AppState>,
    location: LocationDto,
) -> Result<FreeSpaceDto, Failure> {
    Ok(state.browse.get_free_space(&location)?)
}

/// What takes up the space in a folder. `id` is what `stop_measuring` ends it by.
#[tauri::command(async)]
pub fn measure_folder(
    state: State<'_, AppState>,
    location: LocationDto,
    id: Uuid,
) -> Result<FolderSizesDto, Failure> {
    Ok(state.browse.biggest_folders(&location, id)?)
}

#[tauri::command]
pub fn stop_measuring(state: State<'_, AppState>, id: Uuid) {
    state.browse.stop_measuring(id);
}
