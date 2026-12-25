//! Saved folders.

use crate::commands::Failure;
use crate::state::AppState;
use copyhare_core::dtos::browse::BookmarkDto;
use copyhare_core::dtos::devices::LocationDto;
use tauri::State;
use uuid::Uuid;

#[tauri::command(async)]
pub fn list_bookmarks(state: State<'_, AppState>) -> Result<Vec<BookmarkDto>, Failure> {
    Ok(state.bookmarks.list_bookmarks()?)
}

#[tauri::command(async)]
pub fn add_bookmark(
    state: State<'_, AppState>,
    location: LocationDto,
    label: Option<String>,
) -> Result<BookmarkDto, Failure> {
    Ok(state.bookmarks.add_bookmark(&location, label.as_deref())?)
}

#[tauri::command(async)]
pub fn rename_bookmark(
    state: State<'_, AppState>,
    id: Uuid,
    label: String,
) -> Result<BookmarkDto, Failure> {
    Ok(state.bookmarks.rename_bookmark(id, &label)?)
}

#[tauri::command(async)]
pub fn reorder_bookmarks(
    state: State<'_, AppState>,
    ids: Vec<Uuid>,
) -> Result<Vec<BookmarkDto>, Failure> {
    Ok(state.bookmarks.reorder_bookmarks(&ids)?)
}

#[tauri::command(async)]
pub fn remove_bookmark(state: State<'_, AppState>, id: Uuid) -> Result<(), Failure> {
    Ok(state.bookmarks.remove_bookmark(id)?)
}
