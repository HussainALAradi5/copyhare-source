//! Ending CopyHare: asks first while copies run, and pauses them so nothing is lost
//! (copyhare-docs: use-cases/transfers/uc-trf-05-pause-and-resume.md).

use crate::state::AppState;
use crate::windows;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

/// One question at a time, however often Quit is pressed.
static ASKING: AtomicBool = AtomicBool::new(false);

fn count_running(app: &AppHandle) -> usize {
    app.try_state::<AppState>()
        .map_or(0, |state| state.transfers.count_running())
}

/// Quit from the tray.
pub fn quit(app: &AppHandle) {
    match count_running(app) {
        0 => app.exit(0),
        running => ask(app, running, false),
    }
}

/// The last window was closed. True when the app must stay for now, because copies run.
pub fn keep_for_transfers(app: &AppHandle) -> bool {
    let running = count_running(app);
    if running > 0 {
        ask(app, running, true);
    }
    running > 0
}

fn ask(app: &AppHandle, running: usize, reopen: bool) {
    if ASKING.swap(true, Ordering::Relaxed) {
        return;
    }
    let what = if running == 1 {
        "A copy is still running.".to_string()
    } else {
        format!("{running} copies are still running.")
    };
    let app = app.clone();
    app.dialog()
        .message(format!(
            "{what} CopyHare can pause and close now. Next time, press Resume to copy what is left."
        ))
        .title("Quit CopyHare?")
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Pause and quit".into(),
            "Keep copying".into(),
        ))
        .show(move |quit| {
            ASKING.store(false, Ordering::Relaxed);
            if quit {
                // Not on the thread that draws the windows: this can take six seconds.
                std::thread::spawn(move || {
                    if let Some(state) = app.try_state::<AppState>() {
                        state.transfers.pause_all();
                    }
                    app.exit(0);
                });
            } else if reopen {
                windows::show_main(&app, None);
            }
        });
}
