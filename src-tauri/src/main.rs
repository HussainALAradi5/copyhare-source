//! CopyHare's Tauri shell: opens the core at start and exposes thin commands. No rules live here;
//! they are in `copyhare-core` and tested there.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod events;
mod launch;
mod quit;
mod state;
mod tray;
mod updates;
mod windows;

use copyhare_core::config::Config;
use copyhare_core::integrations::windows::show_message;
use copyhare_core::repositories::common::Database;
use copyhare_core::services::browse::{BookmarkService, BrowseService};
use copyhare_core::services::common::{AppService, UpdateRules};
use copyhare_core::services::devices::{DeviceService, SystemSources};
use copyhare_core::services::history::HistoryService;
use copyhare_core::services::settings::SettingsService;
use copyhare_core::services::shell::ShellService;
use copyhare_core::services::transfers::TransferService;
use copyhare_core::utilities::common::logging;
use state::AppState;
use std::sync::Arc;
use tauri::Manager;

fn main() {
    let builder = tauri::Builder::default()
        // A second start hands its request to the running CopyHare.
        .plugin(tauri_plugin_single_instance::init(|app, args, folder| {
            launch::handle(app, &args, folder.as_ref(), false);
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updates::Updates::default())
        .setup(|app| {
        let config = Config::from_env()?;
        let log_guard = logging::init(&config.log_dir(), &config.log_level)?;
        tracing::info!(version = %app.package_info().version, data_dir = %config.data_dir.display(), "CopyHare starting");
        let (db, damaged) = Database::open_or_start_new(&config.database_path())?;
        if let Some(kept) = damaged {
            std::thread::spawn(move || show_message(&format!("CopyHare's own data was damaged, so it starts with new data. History, presets, bookmarks, and settings are empty. Your files are not affected.\n\nThe damaged data is kept in {}", kept.display())));
        }
        let db = Arc::new(db);
        let devices = Arc::new(DeviceService::new(&config, db.clone(), Box::new(SystemSources)));
        let sink = Arc::new(events::TauriSink(app.handle().clone()));
        // Transfers listen for devices coming back, so they exist before the watch starts; jobs a crash
        // left running are paused first.
        let transfers = TransferService::new(db.clone(), devices.clone());
        transfers.set_sink(sink.clone());
        transfers.recover_interrupted()?;
        devices.start_watch(sink.clone());
        // A development build's path is temporary, so only the installed app starts with Windows.
        let shell = ShellService::new(
            db.clone(),
            devices.clone(),
            transfers.clone(),
            config.data_dir.clone(),
            !cfg!(debug_assertions),
        );
        let handle = app.handle().clone();
        let main = app.handle().clone();
        shell.connect(
            sink,
            Box::new(move |focus| windows::open_copy_window(&handle, focus)),
            Box::new(move || windows::minimize_main(&main)),
        );
        shell.resume_watching();
        tray::create(app.handle(), shell.is_watching())?;
        let history = Arc::new(HistoryService::new(transfers.clone()));
        history.keep_tidy();
        app.manage(AppState {
            app: AppService::new(config, db.clone(), devices.clone()),
            browse: BrowseService::guarding_transfers(devices.clone(), db.clone()),
            bookmarks: BookmarkService::new(db.clone(), devices.clone()),
            settings: SettingsService::new(
                db.clone(),
                devices.clone(),
                transfers.clone(),
                history.clone(),
            ),
            history,
            transfers,
            shell,
            devices,
            updates: UpdateRules::new(db),
            _log_guard: log_guard,
        });
        let mut args: Vec<String> = std::env::args().collect();
        let version = app.package_info().version.to_string();
        if app.state::<AppState>().updates.started(&version) && args.len() == 1 {
            args.push("--tray".into());
        }
        launch::handle(app.handle(), &args, &std::env::current_dir()?, true);
        windows::rest_hidden_main(app.handle());
        // A development build must not be replaced by the published one.
        if !cfg!(debug_assertions) {
            updates::look_daily(app.handle());
        }
        Ok(())
    })
    .on_window_event(windows::on_event);

    #[cfg(debug_assertions)]
    let builder = builder.invoke_handler(tauri::generate_handler![
        commands::common::get_app_info,
        commands::common::check_health,
        commands::common::get_update_state,
        commands::common::check_for_update,
        commands::common::install_update,
        commands::common::close_installed_update,
        commands::common::open_document,
        commands::common::debug_fail,
        commands::devices::list_devices,
        commands::devices::get_device_details,
        commands::devices::rename_device,
        commands::devices::install_adb,
        commands::devices::get_adb_status,
        commands::devices::set_adb_path,
        commands::devices::restart_adb_server,
        commands::browse::list_folder,
        commands::browse::list_storage_roots,
        commands::browse::create_folder,
        commands::browse::rename_entry,
        commands::browse::delete_entries,
        commands::browse::get_free_space,
        commands::browse::measure_folder,
        commands::browse::stop_measuring,
        commands::browse::list_bookmarks,
        commands::browse::add_bookmark,
        commands::browse::rename_bookmark,
        commands::browse::reorder_bookmarks,
        commands::browse::remove_bookmark,
        commands::transfers::plan_transfer,
        commands::transfers::start_transfer,
        commands::transfers::plan_and_start_transfer,
        commands::transfers::resume_transfer,
        commands::transfers::pause_transfer,
        commands::transfers::set_transfer_first,
        commands::transfers::set_transfer_speed_limit,
        commands::transfers::set_equal_speed,
        commands::transfers::cancel_transfer,
        commands::transfers::get_queue,
        commands::transfers::get_transfer,
        commands::transfers::list_presets,
        commands::transfers::save_preset,
        commands::transfers::delete_preset,
        commands::history::list_history,
        commands::history::save_report_file,
        commands::history::remove_from_history,
        commands::history::clear_history,
        commands::history::count_old_history,
        commands::settings::get_settings,
        commands::settings::update_setting,
        commands::settings::reset_settings,
        commands::settings::open_app_folder,
        commands::shell::get_explorer_paste,
        commands::shell::set_explorer_paste,
        commands::shell::paste_from_clipboard,
        commands::shell::send_files,
        commands::shell::copy_to_clipboard,
        commands::shell::take_open_request,
        commands::shell::list_pastes,
        commands::shell::get_paste,
        commands::shell::answer_paste,
        commands::shell::close_paste,
        commands::shell::choose_for_paste,
        commands::shell::open_paste_folder,
        commands::shell::open_main_window,
        commands::shell::resize_copy_window,
    ]);
    #[cfg(not(debug_assertions))]
    let builder = builder.invoke_handler(tauri::generate_handler![
        commands::common::get_app_info,
        commands::common::check_health,
        commands::common::get_update_state,
        commands::common::check_for_update,
        commands::common::install_update,
        commands::common::close_installed_update,
        commands::common::open_document,
        commands::devices::list_devices,
        commands::devices::get_device_details,
        commands::devices::rename_device,
        commands::devices::install_adb,
        commands::devices::get_adb_status,
        commands::devices::set_adb_path,
        commands::devices::restart_adb_server,
        commands::browse::list_folder,
        commands::browse::list_storage_roots,
        commands::browse::create_folder,
        commands::browse::rename_entry,
        commands::browse::delete_entries,
        commands::browse::get_free_space,
        commands::browse::measure_folder,
        commands::browse::stop_measuring,
        commands::browse::list_bookmarks,
        commands::browse::add_bookmark,
        commands::browse::rename_bookmark,
        commands::browse::reorder_bookmarks,
        commands::browse::remove_bookmark,
        commands::transfers::plan_transfer,
        commands::transfers::start_transfer,
        commands::transfers::plan_and_start_transfer,
        commands::transfers::resume_transfer,
        commands::transfers::pause_transfer,
        commands::transfers::set_transfer_first,
        commands::transfers::set_transfer_speed_limit,
        commands::transfers::set_equal_speed,
        commands::transfers::cancel_transfer,
        commands::transfers::get_queue,
        commands::transfers::get_transfer,
        commands::transfers::list_presets,
        commands::transfers::save_preset,
        commands::transfers::delete_preset,
        commands::history::list_history,
        commands::history::save_report_file,
        commands::history::remove_from_history,
        commands::history::clear_history,
        commands::history::count_old_history,
        commands::settings::get_settings,
        commands::settings::update_setting,
        commands::settings::reset_settings,
        commands::settings::open_app_folder,
        commands::shell::get_explorer_paste,
        commands::shell::set_explorer_paste,
        commands::shell::paste_from_clipboard,
        commands::shell::send_files,
        commands::shell::copy_to_clipboard,
        commands::shell::take_open_request,
        commands::shell::list_pastes,
        commands::shell::get_paste,
        commands::shell::answer_paste,
        commands::shell::close_paste,
        commands::shell::choose_for_paste,
        commands::shell::open_paste_folder,
        commands::shell::open_main_window,
        commands::shell::resize_copy_window,
    ]);

    builder
        .build(tauri::generate_context!())
        .expect("CopyHare failed to start")
        .run(|app, event| {
            // Without a code the last window was closed; with one, CopyHare itself decided to end.
            if let tauri::RunEvent::ExitRequested {
                code: None, api, ..
            } = event
                && quit::keep_for_transfers(app)
            {
                api.prevent_exit();
            }
        });
}
