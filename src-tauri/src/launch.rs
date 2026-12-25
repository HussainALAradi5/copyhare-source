//! What a start of CopyHare does: the first one, and every later one the running CopyHare is told about.

use crate::state::AppState;
use crate::windows;
use copyhare_core::services::shell::{Launch, parse_launch};
use std::path::Path;
use tauri::{AppHandle, Manager};

/// `args` start with the program's own name. `first` is false when CopyHare was already running.
pub fn handle(app: &AppHandle, args: &[String], folder: &Path, first: bool) {
    let launch = parse_launch(args.get(1..).unwrap_or_default(), folder).unwrap_or_else(|error| {
        tracing::warn!(%error, "unknown start");
        Launch::Open
    });
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let shell = state.shell.clone();
    let app = app.clone();
    match launch {
        Launch::Open => windows::show_main(&app, None),
        Launch::Tray => {}
        Launch::Send { mode, paths } => {
            if shell.add_send(mode, paths) {
                std::thread::spawn(move || {
                    shell.finish_send();
                    windows::show_main(&app, None);
                });
            }
        }
        Launch::Cli(request) => {
            std::thread::spawn(move || {
                shell.run_cli(request);
                // Started only for this command: nothing stays behind.
                if first && !shell.is_needed() && !windows::any_visible(&app) {
                    app.exit(0);
                }
            });
        }
    }
}
