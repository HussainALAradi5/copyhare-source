//! Looks for a new version, downloads it, and hands it to the installer
//! (copyhare-docs: core/services/common/updates.md). When it may is decided in the core. The web page
//! has no permission for the updater itself, only for the commands that end here.

use crate::events::TauriSink;
use crate::state::AppState;
use crate::windows;
use copyhare_core::errors::{AppError, AppResult, codes};
use copyhare_core::events::common::emit;
use copyhare_core::models::common::to_db_time;
use copyhare_core::utilities::common::progress::ProgressThrottle;
use serde::Serialize;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Error, Update, Updater, UpdaterExt};

/// Not at once: a start should be quick, and Windows may still be connecting to the internet.
const FIRST_LOOK_AFTER: Duration = Duration::from_secs(60);
/// How often to ask whether a day has passed; also right after the PC slept.
const ASK_EVERY: Duration = Duration::from_secs(60 * 60);
const ANSWER_WITHIN: Duration = Duration::from_secs(30);

const EVENT_STATE: &str = "updates://state";
const EVENT_PROGRESS: &str = "updates://progress";

#[derive(Default)]
pub struct Updates {
    ready: Mutex<Option<Update>>,
    installing: AtomicBool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStateDto {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_look_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ready: Option<UpdateDto>,
    /// Came by itself, and the user has not closed the line about it yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed: Option<UpdateDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDto {
    pub version: String,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ProgressDto {
    received_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    total_bytes: Option<u64>,
}

/// Looks once a day and installs what it found, each as far as the settings allow it. Without internet
/// nothing happens.
pub fn look_daily(app: &AppHandle) {
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("update-look".into())
        .spawn(move || {
            std::thread::sleep(FIRST_LOOK_AFTER);
            loop {
                let state = app.state::<AppState>();
                if state.updates.should_look() {
                    // Also when it fails: tomorrow is early enough for the next try.
                    state.updates.note_try();
                    if let Err(error) = tauri::async_runtime::block_on(look(&app)) {
                        tracing::info!(%error, "no answer about updates");
                    }
                }
                tauri::async_runtime::block_on(install_by_itself(&app));
                std::thread::sleep(ASK_EVERY);
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "CopyHare does not look for updates by itself");
    }
}

pub fn state(app: &AppHandle) -> UpdateStateDto {
    let rules = &app.state::<AppState>().updates;
    UpdateStateDto {
        last_look_at: rules.last_answer().map(to_db_time),
        ready: ready(app).map(|update| UpdateDto {
            notes: update.body.unwrap_or_default(),
            version: update.version,
        }),
        installed: rules.self_update().map(|update| UpdateDto {
            version: update.version,
            notes: update.notes,
        }),
    }
}

/// The newer version found last.
fn ready(app: &AppHandle) -> Option<Update> {
    let updates = app.state::<Updates>();
    let ready = updates.ready.lock().unwrap_or_else(|e| e.into_inner());
    ready.clone()
}

/// The user has read that CopyHare updated itself.
pub fn close_installed(app: &AppHandle) -> UpdateStateDto {
    app.state::<AppState>().updates.forget_self_update();
    let state = state(app);
    emit(&sink(app), EVENT_STATE, "state", state.clone());
    state
}

/// With `quiet` the installer shows no window at all.
fn updater(app: &AppHandle, quiet: bool) -> Result<Updater, Error> {
    let builder = app
        .updater_builder()
        .timeout(ANSWER_WITHIN)
        // Also for the download: a connection that went silent ends it.
        .configure_client(|client| client.read_timeout(ANSWER_WITHIN));
    if quiet {
        return builder.installer_arg("/S").build();
    }
    builder.build()
}

/// Asks for a newer version and tells every window what came out.
pub async fn look(app: &AppHandle) -> AppResult<UpdateStateDto> {
    let failed = |error: Error| AppError::new(codes::UPDATE_CHECK_FAILED, error.to_string());
    let updater = updater(app, false).map_err(failed)?;
    let found = updater.check().await.map_err(failed)?;
    tracing::info!(
        version = found.as_ref().map(|u| &u.version),
        "looked for updates"
    );
    *app.state::<Updates>()
        .ready
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = found;
    app.state::<AppState>().updates.note_answer();
    let state = state(app);
    emit(&sink(app), EVENT_STATE, "state", state.clone());
    Ok(state)
}

/// Downloads the update found last, checks its signature, and starts the installer, which ends CopyHare
/// and opens it again. Returns only when that did not work.
pub async fn install(app: &AppHandle) -> AppResult<()> {
    let updates = app.state::<Updates>();
    if updates.installing.swap(true, Ordering::Relaxed) {
        return Ok(());
    }
    let result = download_and_install(app).await;
    updates.installing.store(false, Ordering::Relaxed);
    if let Err(error) = &result {
        tracing::warn!(%error, "update not installed");
    }
    result
}

/// Installs a version that was found, when nobody would notice. A failure is only written down: the line in
/// the main window still offers the version.
async fn install_by_itself(app: &AppHandle) {
    let rules = &app.state::<AppState>().updates;
    let free = |version: &str| rules.may_install_by_itself(version, windows::any_visible(app));
    let Some(found) = ready(app).filter(|update| free(&update.version)) else {
        return;
    };
    let updates = app.state::<Updates>();
    if updates.installing.swap(true, Ordering::Relaxed) {
        return;
    }
    let result = async {
        let failed = |error: Error| AppError::new(codes::UPDATE_CHECK_FAILED, error.to_string());
        let quiet = updater(app, true).map_err(failed)?;
        let Some(update) = quiet.check().await.map_err(failed)? else {
            return Ok(());
        };
        let bytes = download(app, update.clone()).await?;
        // The user may have come back meanwhile; the next try comes in an hour.
        if !free(&update.version) {
            return Ok(());
        }
        rules.note_installing(&update.version, update.body.as_deref().unwrap_or_default())?;
        hand_over(&update, bytes)
    }
    .await;
    updates.installing.store(false, Ordering::Relaxed);
    if let Err(error) = result {
        tracing::warn!(%error, version = found.version, "update not installed by itself");
        rules.note_failed(&found.version);
    }
}

async fn download_and_install(app: &AppHandle) -> AppResult<()> {
    let rules = &app.state::<AppState>().updates;
    rules.may_install()?;
    let Some(update) = ready(app) else {
        return Err(AppError::new(
            codes::UPDATE_CHECK_FAILED,
            "No update is known",
        ));
    };
    let bytes = download(app, update.clone()).await?;
    // A copy may have started meanwhile.
    rules.may_install()?;
    hand_over(&update, bytes)
}

/// The installer, with its signature checked.
async fn download(app: &AppHandle, mut update: Update) -> AppResult<Vec<u8>> {
    // The time to answer, not to download: a slow connection may take longer.
    update.timeout = None;
    let sink = sink(app);
    let mut received = 0;
    let mut throttle = ProgressThrottle::default();
    update
        .download(
            |chunk, total_bytes| {
                received += chunk as u64;
                let progress = ProgressDto {
                    received_bytes: received,
                    total_bytes,
                };
                if let Some(progress) = throttle.offer((), progress, Instant::now(), false) {
                    emit(&sink, EVENT_PROGRESS, "progress", progress);
                }
            },
            || {},
        )
        .await
        .map_err(|error| AppError::new(code_of(&error), error.to_string()))
}

/// Starts the installer, which ends CopyHare. Returns only when that did not work.
fn hand_over(update: &Update, bytes: Vec<u8>) -> AppResult<()> {
    tracing::info!(version = update.version, "installing the update");
    update
        .install(bytes)
        .map_err(|error| AppError::new(codes::UPDATE_NOT_INSTALLED, error.to_string()))
}

/// The download is checked before it is kept, so a wrong signature shows up as its error.
fn code_of(error: &Error) -> &'static str {
    match error {
        Error::Minisign(_)
        | Error::Base64(_)
        | Error::SignatureUtf8(_)
        | Error::SignedVersionMismatch { .. }
        | Error::MissingSignedVersion => codes::UPDATE_NOT_TRUSTED,
        _ => codes::UPDATE_DOWNLOAD_FAILED,
    }
}

fn sink(app: &AppHandle) -> TauriSink {
    TauriSink(app.clone())
}
