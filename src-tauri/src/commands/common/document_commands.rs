use crate::commands::Failure;
use copyhare_core::errors::{AppError, codes};
use serde::Deserialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_opener::OpenerExt;

/// A text the installer brings along; the UI never sends a path.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Document {
    Terms,
    Notices,
}

/// Shows CopyHare's terms, or the licenses of everything inside it, in the program for text files.
#[tauri::command(async)]
pub fn open_document(app: AppHandle, document: Document) -> Result<(), Failure> {
    let name = match document {
        Document::Terms => "terms.txt",
        Document::Notices => "third-party-notices.txt",
    };
    let missing = |error: String| AppError::new(codes::ENTRY_NOT_FOUND, error);
    let folder = app
        .path()
        .resource_dir()
        .map_err(|e| missing(e.to_string()))?;
    let path = folder.join(name).to_string_lossy().into_owned();
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|e| missing(e.to_string()))?;
    Ok(())
}
