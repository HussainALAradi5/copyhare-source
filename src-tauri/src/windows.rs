//! The main window and the copy windows.

use crate::state::AppState;
use std::collections::BTreeSet;
use std::sync::Mutex;
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, Webview, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, Window, WindowEvent,
};
use uuid::Uuid;

const MAIN: &str = "main";
const COPY: &str = "copy";
const COPY_WIDTH: f64 = 460.0;
const COPY_HEIGHT: f64 = 216.0;
const DETAILED_WIDTH: f64 = 540.0;
const DETAILED_HEIGHT: f64 = 448.0;
const LANES_WIDTH: f64 = 500.0;
/// The top line, the bar of shares, and the line for all copies together.
const LANES_FRAME: f64 = 120.0;
const LANE_HEIGHT: f64 = 94.0;
/// What a question or the buttons of an ended copy add to a lane.
const LANE_BUTTONS: f64 = 42.0;
/// CopyHare's largest text (150%) with Windows' largest (225%).
const TEXT_SCALE_MAX: f64 = 3.375;
/// More lanes than this scroll.
const LANES_SHOWN: u32 = 4;
/// Tells the main window which page to show.
const EVENT_OPEN_TRANSFER: &str = "shell://open-transfer";

/// Several copies in the copy window.
#[derive(Clone, Copy, serde::Deserialize)]
pub struct LanesDto {
    count: u32,
    /// Lanes with a row of buttons.
    asking: u32,
}

/// Windows whose page does not draw now, because nobody can see it.
static RESTING: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Tells the page whether it can be seen. Hiding or minimizing a window does not do that by itself: the page
/// went on with its animations in the tray and took over a third of a processor core.
fn set_seen(window: &WebviewWindow, seen: bool) {
    let mut resting = RESTING.lock().unwrap_or_else(|e| e.into_inner());
    let changed = if seen {
        resting.remove(window.label())
    } else {
        resting.insert(window.label().to_string())
    };
    if changed {
        let view: &Webview = window.as_ref();
        let done = if seen { view.show() } else { view.hide() };
        if let Err(error) = done {
            tracing::warn!(%error, seen, "the page was not told whether it is seen");
        }
    }
}

/// At the start: a main window that stays in the tray does not draw.
pub fn rest_hidden_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN)
        && !window.is_visible().unwrap_or(true)
    {
        set_seen(&window, false);
    }
}

/// Shows the main window in front, making it again when it was closed.
pub fn show_main(app: &AppHandle, transfer_id: Option<Uuid>) {
    let window = match app.get_webview_window(MAIN) {
        Some(window) => {
            if let Some(id) = transfer_id {
                window.emit(EVENT_OPEN_TRANSFER, id).ok();
            }
            window
        }
        None => {
            let Some(mut config) = app
                .config()
                .app
                .windows
                .iter()
                .find(|w| w.label == MAIN)
                .cloned()
            else {
                return;
            };
            if let Some(id) = transfer_id {
                config.url = WebviewUrl::App(format!("index.html#/transfers/{id}").into());
            }
            match WebviewWindowBuilder::from_config(app, &config).and_then(|b| b.build()) {
                Ok(window) => window,
                Err(error) => {
                    tracing::error!(%error, "main window could not open");
                    return;
                }
            }
        }
    };
    set_seen(&window, true);
    window.show().ok();
    window.unminimize().ok();
    window.set_focus().ok();
}

/// While Explorer pastes, an open main window waits in the taskbar. One in the tray stays there: only the user
/// opens it.
pub fn minimize_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN)
        && window.is_visible().unwrap_or(false)
    {
        window.minimize().ok();
    }
}

/// Whether the user can see any window of CopyHare.
pub fn any_visible(app: &AppHandle) -> bool {
    app.webview_windows()
        .values()
        .any(|window| window.is_visible().unwrap_or(false))
}

/// Windows may refuse the focus while Explorer has it. Going on top and then letting go puts the window above
/// Explorer once, and the user can still cover it later.
fn raise(window: &WebviewWindow) {
    window.set_always_on_top(true).ok();
    window.set_always_on_top(false).ok();
}

/// Opens the copy window above the others, or brings it there: a new paste joins the ones it shows. Only with
/// `focus` it asks for the keyboard.
pub fn open_copy_window(app: &AppHandle, focus: bool) {
    if let Some(window) = app.get_webview_window(COPY) {
        if window.is_minimized().unwrap_or(false) {
            window.unminimize().ok();
        }
        raise(&window);
        if focus {
            window.set_focus().ok();
        }
        return;
    }
    let url = WebviewUrl::App("index.html#/copy".into());
    let built = WebviewWindowBuilder::new(app, COPY, url)
        .title("CopyHare")
        .inner_size(COPY_WIDTH, COPY_HEIGHT)
        .resizable(false)
        .maximizable(false)
        .decorations(false)
        .center()
        .focused(focus)
        .always_on_top(true)
        .build();
    match built {
        Ok(window) => raise(&window),
        // The copy itself goes on and shows in the queue.
        Err(error) => tracing::error!(%error, "copy window could not open"),
    }
}

/// How much larger than usual the page draws: the text size of CopyHare and of Windows. The screen's own
/// scale is left to Windows.
fn text_scale(pixel_ratio: f64, screen_scale: f64) -> f64 {
    let scale = pixel_ratio / screen_scale;
    if scale.is_finite() {
        scale.clamp(1.0, TEXT_SCALE_MAX)
    } else {
        1.0
    }
}

/// Between the views of the copy window. It grows from its middle and stays on the screen.
pub fn resize_copy_window(
    window: &WebviewWindow,
    detailed: bool,
    pixel_ratio: f64,
    lanes: Option<LanesDto>,
) {
    if window.label() != COPY {
        return;
    }
    let (width, height) = match lanes {
        Some(lanes) => {
            let shown = lanes.count.clamp(1, LANES_SHOWN);
            let buttons = LANE_BUTTONS * f64::from(lanes.asking.min(shown));
            let height = LANES_FRAME + LANE_HEIGHT * f64::from(shown) + buttons;
            (LANES_WIDTH, height)
        }
        None if detailed => (DETAILED_WIDTH, DETAILED_HEIGHT),
        None => (COPY_WIDTH, COPY_HEIGHT),
    };
    let (before, position, monitor) = (
        window.inner_size(),
        window.outer_position(),
        window.current_monitor(),
    );
    let scale = text_scale(pixel_ratio, window.scale_factor().unwrap_or(1.0));
    let wanted = LogicalSize::new(width * scale, height * scale);
    let (Ok(before), Ok(position), Ok(Some(monitor))) = (before, position, monitor) else {
        window.set_size(wanted).ok();
        return;
    };
    let area = monitor.work_area();
    let mut size = wanted.to_physical::<i32>(monitor.scale_factor());
    size.width = size.width.min(area.size.width as i32);
    size.height = size.height.min(area.size.height as i32);
    window.set_size(size).ok();
    let fit = |wanted: i32, start: i32, room: u32, size: i32| {
        wanted.clamp(start, start + (room as i32 - size).max(0))
    };
    let wider = size.width - before.width as i32;
    let next = tauri::PhysicalPosition::new(
        fit(
            position.x - wider / 2,
            area.position.x,
            area.size.width,
            size.width,
        ),
        fit(position.y, area.position.y, area.size.height, size.height),
    );
    window.set_position(next).ok();
}

/// With "Replace Windows copy" on, closing the main window keeps CopyHare in the tray.
pub fn on_event(window: &Window, event: &WindowEvent) {
    let Some(state) = window.try_state::<AppState>() else {
        return;
    };
    match event {
        WindowEvent::CloseRequested { api, .. }
            if window.label() == MAIN && state.shell.is_watching() =>
        {
            api.prevent_close();
            window.hide().ok();
            if let Some(main) = window.app_handle().get_webview_window(MAIN) {
                set_seen(&main, false);
            }
        }
        // Minimizing and restoring come as this event too, but its size does not tell.
        WindowEvent::Resized(_) => {
            if let Some(page) = window.app_handle().get_webview_window(window.label())
                && window.is_visible().unwrap_or(false)
            {
                set_seen(&page, !window.is_minimized().unwrap_or(false));
            }
        }
        WindowEvent::Destroyed => {
            RESTING
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(window.label());
            if window.label() == COPY {
                state.shell.window_closed();
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_copy_window_grows_with_the_text_not_with_the_screen() {
        assert_eq!(text_scale(1.25, 1.25), 1.0);
        assert_eq!(text_scale(1.875, 1.25), 1.5);
        assert_eq!(text_scale(0.5, 1.0), 1.0);
        assert_eq!(text_scale(99.0, 1.0), TEXT_SCALE_MAX);
        assert_eq!(text_scale(f64::NAN, 1.0), 1.0);
    }
}
