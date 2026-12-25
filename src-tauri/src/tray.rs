//! The tray icon: Open, the switch "Replace Windows copy", and Quit.

use crate::state::AppState;
use crate::{quit, windows};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

const OPEN: &str = "open";
const SWITCH: &str = "replace-copy";
const QUIT: &str = "quit";

struct TraySwitch(CheckMenuItem<Wry>);

pub fn create(app: &AppHandle, on: bool) -> tauri::Result<()> {
    let switch =
        CheckMenuItem::with_id(app, SWITCH, "Replace Windows copy", true, on, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, OPEN, "Open CopyHare", true, None::<&str>)?,
            &switch,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, QUIT, "Quit", true, None::<&str>)?,
        ],
    )?;
    app.manage(TraySwitch(switch));
    let mut tray = TrayIconBuilder::with_id("main")
        .tooltip("CopyHare")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            OPEN => windows::show_main(app, None),
            SWITCH => toggle(app),
            QUIT => quit::quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                windows::show_main(tray.app_handle(), None);
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Stopping waits for the watch's thread, so it runs beside the menu's.
fn toggle(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        let on = !state.shell.is_watching();
        if let Err(error) = state.shell.set_explorer_paste(on) {
            tracing::error!(%error, "the switch could not be changed");
            show_switch(&app, state.shell.is_watching());
            // The main window explains what is wrong.
            windows::show_main(&app, None);
        }
    });
}

/// Keeps the tick the same as the switch in the window.
pub fn show_switch(app: &AppHandle, on: bool) {
    if let Some(switch) = app.try_state::<TraySwitch>() {
        switch.0.set_checked(on).ok();
    }
}
