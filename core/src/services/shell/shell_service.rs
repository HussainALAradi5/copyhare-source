//! Starts transfers from where the user already is (copyhare-docs: core/services/shell/shell.md).

use super::explorer_pastes::Takeover;
use super::launches::Collected;
use crate::dtos::devices::{LocationDto, LocationKind};
use crate::dtos::settings::ShowCopiesIn;
use crate::dtos::shell::{
    ExplorerPasteDto, ExplorerPasteState, OpenRequestDto, PasteDto, PasteState,
};
use crate::dtos::transfers::{NewTransferDto, TransferJobDto, TransferPlanDto};
use crate::enums::transfers::{ConflictPolicy, TransferMode};
use crate::errors::{AppError, AppResult, codes};
use crate::events::common::{EventSink, emit};
use crate::integrations::windows::{
    ExplorerWatch, is_menu_registered, register_menu, set_start_with_windows, unregister_menu,
};
use crate::repositories::common::{Database, KEY_EXPLORER_PASTE, MetaRepository};
use crate::services::devices::DeviceService;
use crate::services::settings::settings_or_default;
use crate::services::transfers::TransferService;
use crate::transports::disk::{drive_root, read_media};
use crate::utilities::common::guard::no_panic;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use uuid::Uuid;

pub const EVENT_EXPLORER_PASTE: &str = "shell://explorer-paste";
pub const EVENT_PASTE: &str = "shell://paste";

/// Opens the copy window, which shows every paste.
/// Opens the copy window; true gives it the keyboard.
type OpenWindow = Box<dyn Fn(bool) + Send + Sync>;
/// Puts the main window out of the way, in the taskbar.
type MinimizeMain = Box<dyn Fn() + Send + Sync>;

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct ShellService {
    db: Arc<Database>,
    pub(super) devices: Arc<DeviceService>,
    pub(super) transfers: Arc<TransferService>,
    pub(super) data_dir: PathBuf,
    /// Starts with Windows and shows in Explorer's menu; off in development, where the app's path is temporary.
    installed: bool,
    pub(super) collected: Mutex<Collected>,
    pub(super) open_request: Mutex<Option<OpenRequestDto>>,
    pastes: Mutex<HashMap<Uuid, PasteDto>>,
    watch: Mutex<Option<ExplorerWatch>>,
    /// Why the watch could not start although the switch is on.
    watch_error: Mutex<Option<&'static str>>,
    sink: OnceLock<Arc<dyn EventSink>>,
    open_window: OnceLock<OpenWindow>,
    minimize_main: OnceLock<MinimizeMain>,
    me: Weak<ShellService>,
}

fn not_supported() -> AppError {
    AppError::new(
        codes::DIRECTION_NOT_SUPPORTED,
        "Pastes go between this PC and one Android device, or between drives of this PC",
    )
}

impl ShellService {
    pub fn new(
        db: Arc<Database>,
        devices: Arc<DeviceService>,
        transfers: Arc<TransferService>,
        data_dir: PathBuf,
        installed: bool,
    ) -> Arc<Self> {
        let service = Arc::new_cyclic(|me: &Weak<Self>| Self {
            db,
            devices,
            transfers,
            data_dir,
            installed,
            collected: Mutex::default(),
            open_request: Mutex::default(),
            pastes: Mutex::new(HashMap::new()),
            watch: Mutex::new(None),
            watch_error: Mutex::new(None),
            sink: OnceLock::new(),
            open_window: OnceLock::new(),
            minimize_main: OnceLock::new(),
            me: me.clone(),
        });
        let me = service.me.clone();
        service.transfers.on_ask(Box::new(move |job| {
            if let Some(shell) = me.upgrade() {
                shell.ask_to_resume(job);
            }
        }));
        service
    }

    /// A copy waits for the user's yes: the copy window asks, also for a copy it does not show now, as after
    /// a restart.
    fn ask_to_resume(&self, job: &TransferJobDto) {
        self.show_job(job);
    }

    /// A copy the user started in the main window shows where the settings say.
    pub fn show_started(&self, job: &TransferJobDto) {
        let place = settings_or_default(&self.db).show_copies_in;
        if place == ShowCopiesIn::MainWindow {
            return;
        }
        self.show_job(job);
        if place == ShowCopiesIn::SmallWindow {
            self.minimize_main_window();
        }
    }

    /// Puts a started copy into the copy window and opens it; nothing when the window already shows it.
    fn show_job(&self, job: &TransferJobDto) {
        let paste = {
            let mut pastes = lock(&self.pastes);
            let shows = |paste: &PasteDto| paste.job.as_ref().is_some_and(|j| j.id == job.id);
            if pastes.values().any(shows) {
                return;
            }
            let paste = paste_of(job);
            pastes.insert(paste.id, paste.clone());
            paste
        };
        self.emit(EVENT_PASTE, "added", paste);
        if let Some(open) = self.open_window.get() {
            open(true);
        }
    }

    /// Where events go and how windows are handled; set once by the shell.
    pub fn connect(
        &self,
        sink: Arc<dyn EventSink>,
        open_window: OpenWindow,
        minimize_main: MinimizeMain,
    ) {
        self.minimize_main.set(minimize_main).ok();
        self.sink.set(sink).ok();
        self.open_window.set(open_window).ok();
    }

    pub(super) fn emit<T: serde::Serialize>(&self, event: &str, kind: &str, data: T) {
        if let Some(sink) = self.sink.get() {
            emit(sink.as_ref(), event, kind, data);
        }
    }

    // ----- The switch "Replace Windows copy" -----

    pub fn get_explorer_paste(&self) -> AppResult<ExplorerPasteDto> {
        let saved = MetaRepository::new(&self.db).get(KEY_EXPLORER_PASTE)?;
        let failed = *lock(&self.watch_error);
        let (state, error_code) = match saved.as_deref() {
            None => (ExplorerPasteState::NotAsked, None),
            Some("true") if failed.is_some() => (ExplorerPasteState::Off, failed),
            Some("true") => (ExplorerPasteState::On, None),
            Some(_) => (ExplorerPasteState::Off, None),
        };
        Ok(ExplorerPasteDto { state, error_code })
    }

    /// Whether pastes are being taken over right now.
    pub fn is_watching(&self) -> bool {
        lock(&self.watch).is_some()
    }

    pub fn set_explorer_paste(&self, on: bool) -> AppResult<ExplorerPasteDto> {
        if on {
            self.start_watching()?;
        } else {
            let stopped = lock(&self.watch).take();
            // Waits for the watch's thread, so it must not hold the lock.
            drop(stopped);
            *lock(&self.watch_error) = None;
        }
        self.integrate(on);
        MetaRepository::new(&self.db)
            .set(KEY_EXPLORER_PASTE, Some(if on { "true" } else { "false" }))?;
        let now = self.get_explorer_paste()?;
        self.emit(EVENT_EXPLORER_PASTE, "changed", now);
        Ok(now)
    }

    /// Starting with Windows and the entries in Explorer's menu follow the switch.
    fn integrate(&self, on: bool) {
        if !self.installed {
            return;
        }
        let menu = match std::env::current_exe() {
            Ok(app) if on && is_menu_registered(&app) => Ok(()),
            Ok(app) if on => register_menu(&app),
            Ok(_) => unregister_menu(),
            Err(error) => Err(error.into()),
        };
        // The switch itself still works while CopyHare runs.
        for error in [set_start_with_windows(on).err(), menu.err()]
            .into_iter()
            .flatten()
        {
            tracing::warn!(%error, "Windows integration not changed");
        }
    }

    /// At start: watches again when the user had turned it on, and corrects entries an update or a move left.
    pub fn resume_watching(&self) {
        match self.get_explorer_paste() {
            Ok(saved) if saved.state == ExplorerPasteState::On => {
                self.note_start(self.start_watching());
                self.integrate(true);
            }
            Ok(_) => {}
            Err(error) => tracing::error!(%error, "the switch could not be read"),
        }
    }

    /// A start that failed keeps the user's choice, so the next start tries again; until then the switch
    /// shows the truth.
    fn note_start(&self, started: AppResult<()>) {
        if let Err(error) = started {
            tracing::error!(%error, "Explorer pastes stay with Windows");
            *lock(&self.watch_error) = Some(error.code);
        }
    }

    fn start_watching(&self) -> AppResult<()> {
        let mut watch = lock(&self.watch);
        if watch.is_none() {
            *watch = Some(ExplorerWatch::start(Arc::new(Takeover(self.me.clone())))?);
        }
        *lock(&self.watch_error) = None;
        Ok(())
    }

    // ----- Pastes -----

    /// Files dropped on a folder in CopyHare: a copy, as a paste.
    pub fn send_files(&self, sources: Vec<String>, target: LocationDto) -> AppResult<PasteDto> {
        let sources = existing(sources);
        if sources.is_empty() {
            return Err(AppError::new(
                codes::SOURCE_MISSING,
                "None of the dropped files exist",
            ));
        }
        self.begin_paste(pc_locations(sources), target, false, None)
    }

    /// Opens the copy window and plans in the background; starts by itself when nothing needs a choice.
    /// `policy` is given when there is nothing to ask, as after Windows had started the copy.
    pub(super) fn begin_paste(
        &self,
        sources: Vec<LocationDto>,
        destination: LocationDto,
        cut: bool,
        policy: Option<ConflictPolicy>,
    ) -> AppResult<PasteDto> {
        let device_of =
            |end: &LocationDto| end.device_id.filter(|_| end.kind == LocationKind::Device);
        let device_id = match (sources.first().and_then(device_of), device_of(&destination)) {
            (Some(id), None) | (None, Some(id)) => id,
            (None, None) => {
                let drive = self.devices.drive_of(&destination.path);
                drive.ok_or_else(not_supported)?.id
            }
            _ => return Err(not_supported()),
        };
        let device = self.devices.require_connected(device_id)?;
        let drive_media = drive_root(&destination.path)
            .filter(|_| device.kind.is_drive())
            .map(|root| read_media(&root));
        let paste = PasteDto {
            id: Uuid::now_v7(),
            state: PasteState::Planning,
            mode: if cut {
                TransferMode::Move
            } else {
                TransferMode::Copy
            },
            sources,
            destination,
            device_name: device.display_name(),
            drive_media,
            plan: None,
            job: None,
            error_code: None,
        };
        lock(&self.pastes).insert(paste.id, paste.clone());
        // Heard by a window that is already open; a new one reads the list.
        self.emit(EVENT_PASTE, "added", paste.clone());
        // Explorer keeps the keyboard, so the next Ctrl+V there works; a question takes it.
        if let Some(open) = self.open_window.get() {
            open(false);
        }
        self.plan_in_background(paste.clone(), policy);
        Ok(paste)
    }

    /// The pastes in the copy window, oldest first.
    pub fn list_pastes(&self) -> Vec<PasteDto> {
        let mut pastes: Vec<PasteDto> = lock(&self.pastes).values().cloned().collect();
        pastes.sort_by_key(|paste| paste.id);
        pastes
    }

    pub fn get_paste(&self, id: Uuid) -> AppResult<PasteDto> {
        lock(&self.pastes)
            .get(&id)
            .cloned()
            .ok_or_else(|| AppError::not_found("The paste"))
    }

    /// The user's choice for a paste that needed one.
    pub fn answer_paste(&self, id: Uuid, policy: ConflictPolicy) -> AppResult<PasteDto> {
        let paste = {
            let mut pastes = lock(&self.pastes);
            let paste = pastes
                .get_mut(&id)
                .ok_or_else(|| AppError::not_found("The paste"))?;
            // A second click must not start a second copy.
            if !matches!(paste.state, PasteState::NeedsChoice | PasteState::Failed) {
                return Ok(paste.clone());
            }
            paste.state = PasteState::Planning;
            paste.plan = None;
            paste.error_code = None;
            paste.clone()
        };
        self.emit(EVENT_PASTE, "changed", paste.clone());
        self.plan_in_background(paste.clone(), Some(policy));
        Ok(paste)
    }

    /// Cancels a paste that has not started. A transfer it started goes on.
    pub fn close_paste(&self, id: Uuid) {
        lock(&self.pastes).remove(&id);
    }

    /// The copy window was closed: pastes still being planned go on and ask again if they must; the others
    /// are done with, and their transfers go on.
    pub fn window_closed(&self) {
        lock(&self.pastes).retain(|_, paste| paste.state == PasteState::Planning);
    }

    fn plan_in_background(&self, paste: PasteDto, policy: Option<ConflictPolicy>) {
        let Some(me) = self.me.upgrade() else { return };
        let id = paste.id;
        let spawned = std::thread::Builder::new()
            .name("paste".into())
            .spawn(move || {
                let outcome = no_panic("a paste", || me.plan_or_start(&paste, policy))
                    .and_then(|outcome| outcome);
                me.finish_planning(id, outcome);
            });
        if let Err(error) = spawned {
            self.finish_planning(id, Err(AppError::internal(error.to_string())));
        }
    }

    fn plan_or_start(
        &self,
        paste: &PasteDto,
        policy: Option<ConflictPolicy>,
    ) -> AppResult<Outcome> {
        let plan = self.transfers.plan_transfer(NewTransferDto {
            sources: paste.sources.clone(),
            destination: paste.destination.clone(),
            mode: Some(paste.mode),
            policy,
            verify_mode: None,
            lanes: None,
            exclude: Vec::new(),
            skip_too_large: None,
            preset_id: None,
        })?;
        // Closed while it was being planned: nothing starts any more.
        if !lock(&self.pastes).contains_key(&paste.id) {
            return Ok(Outcome::Choice(plan));
        }
        if needs_choice(&plan) {
            return Ok(Outcome::Choice(plan));
        }
        self.start_or_join(plan.plan_id).map(Outcome::Started)
    }

    pub(super) fn start_or_join(&self, plan_id: Uuid) -> AppResult<TransferJobDto> {
        match self.transfers.start_transfer(plan_id) {
            // Asked twice: the copy that is already on its way.
            Err(error) if error.code == codes::TRANSFER_ALREADY_QUEUED => {
                match error.details.as_ref().and_then(|d| d["id"].as_str()) {
                    Some(id) if Uuid::parse_str(id).is_ok() => {
                        let id = Uuid::parse_str(id).unwrap_or_default();
                        Ok(self.transfers.get_transfer(id)?.job)
                    }
                    _ => Err(error),
                }
            }
            other => other,
        }
    }

    fn finish_planning(&self, id: Uuid, outcome: AppResult<Outcome>) {
        let paste = {
            let mut pastes = lock(&self.pastes);
            let Some(paste) = pastes.get_mut(&id) else {
                return;
            };
            match outcome {
                Ok(Outcome::Choice(plan)) => {
                    paste.state = PasteState::NeedsChoice;
                    paste.plan = Some(plan);
                }
                Ok(Outcome::Started(job)) => {
                    paste.state = PasteState::Started;
                    paste.job = Some(job);
                }
                Err(error) => {
                    tracing::warn!(%error, "paste could not start");
                    paste.state = PasteState::Failed;
                    paste.error_code = Some(error.code.to_string());
                }
            }
            paste.clone()
        };
        // The user may have hidden the window while it was planning.
        if paste.state != PasteState::Started
            && let Some(open) = self.open_window.get()
        {
            open(true);
        }
        self.emit(EVENT_PASTE, "changed", paste);
    }

    /// Out of the way, in the taskbar.
    pub(super) fn minimize_main_window(&self) {
        if let Some(minimize) = self.minimize_main.get() {
            minimize();
        }
    }
}

/// A copy that was started earlier, as the copy window shows it.
fn paste_of(job: &TransferJobDto) -> PasteDto {
    let on_device = job
        .sources
        .iter()
        .chain(std::iter::once(&job.destination))
        .any(|end| end.kind == LocationKind::Device);
    let drive_media = drive_root(&job.destination.path)
        .filter(|_| !on_device)
        .map(|root| read_media(&root));
    PasteDto {
        id: Uuid::now_v7(),
        state: PasteState::Started,
        mode: job.mode,
        sources: job.sources.clone(),
        destination: job.destination.clone(),
        device_name: job.device_name.clone().unwrap_or_default(),
        drive_media,
        plan: None,
        job: Some(job.clone()),
        error_code: None,
    }
}

enum Outcome {
    Choice(TransferPlanDto),
    Started(TransferJobDto),
}

fn needs_choice(plan: &TransferPlanDto) -> bool {
    plan.destination_exists || plan.shortfall_bytes > 0 || !plan.too_large_files.is_empty()
}

pub(super) fn pc_locations(paths: Vec<String>) -> Vec<LocationDto> {
    paths
        .into_iter()
        .map(|path| LocationDto {
            kind: LocationKind::Pc,
            device_id: None,
            path,
        })
        .collect()
}

/// Without duplicates and paths that are gone.
pub(super) fn existing(paths: Vec<String>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::with_capacity(paths.len());
    for path in paths {
        if std::fs::symlink_metadata(&path).is_ok()
            && !kept.iter().any(|k| k.eq_ignore_ascii_case(&path))
        {
            kept.push(path);
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enums::transfers::{TransferDirection, TransferStatus, TransferStrategy};
    use crate::services::browse::job_for_test;
    use crate::services::devices::tests::service as devices;
    use serde_json::Value;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct Recorder(Mutex<Vec<(String, Value)>>);
    impl EventSink for Recorder {
        fn emit(&self, event: &str, envelope: Value) {
            lock(&self.0).push((event.to_string(), envelope["data"].clone()));
        }
    }

    fn shell() -> (Arc<ShellService>, Arc<Recorder>) {
        shell_with(Box::new(|_| {}), Box::new(|| {}))
    }

    fn shell_with(open: OpenWindow, minimize: MinimizeMain) -> (Arc<ShellService>, Arc<Recorder>) {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let devices = Arc::new(devices());
        let transfers = TransferService::new(db.clone(), devices.clone());
        let shell = ShellService::new(db, devices, transfers, std::env::temp_dir(), false);
        let sink = Arc::new(Recorder::default());
        shell.connect(sink.clone(), open, minimize);
        (shell, sink)
    }

    fn paste(state: PasteState) -> PasteDto {
        PasteDto {
            id: Uuid::now_v7(),
            state,
            mode: TransferMode::Copy,
            sources: vec![],
            destination: LocationDto {
                kind: LocationKind::Device,
                device_id: Some(Uuid::now_v7()),
                path: "/sdcard/Library".into(),
            },
            device_name: "AYN Thor".into(),
            drive_media: None,
            plan: None,
            job: None,
            error_code: None,
        }
    }

    fn plan() -> TransferPlanDto {
        TransferPlanDto {
            plan_id: Uuid::now_v7(),
            direction: TransferDirection::PcToDevice,
            strategy: TransferStrategy::TarStream,
            mode: TransferMode::Copy,
            policy: ConflictPolicy::Resume,
            target_root: "/sdcard/Library".into(),
            scanned_files: 1,
            scanned_bytes: 1,
            already_there_files: 0,
            already_there_bytes: 0,
            total_files: 1,
            total_bytes: 1,
            folders: 0,
            destination_exists: false,
            replace_removes: true,
            free_bytes: None,
            shortfall_bytes: 0,
            too_large_files: vec![],
            skipped: vec![],
            renamed_count: 0,
            target_bytes: None,
            what_fits: None,
            lanes: 1,
            estimated_seconds: None,
        }
    }

    #[test]
    fn the_switch_is_open_until_answered_and_tells_everyone() {
        let (shell, sink) = shell();
        assert_eq!(
            shell.get_explorer_paste().unwrap().state,
            ExplorerPasteState::NotAsked
        );
        shell.resume_watching();
        assert!(!shell.is_watching());
        let off = shell.set_explorer_paste(false).unwrap();
        assert_eq!(off.state, ExplorerPasteState::Off);
        let sent = lock(&sink.0);
        assert_eq!(sent[0].0, EVENT_EXPLORER_PASTE);
        assert_eq!(sent[0].1["state"], "off");
    }

    #[test]
    fn a_watch_that_cannot_start_shows_as_off_with_the_reason() {
        let (shell, _) = shell();
        let meta = MetaRepository::new(&shell.db);
        meta.set(KEY_EXPLORER_PASTE, Some("true")).unwrap();
        assert_eq!(
            shell.get_explorer_paste().unwrap().state,
            ExplorerPasteState::On
        );
        shell.note_start(Err(AppError::new(codes::EXPLORER_WATCH_FAILED, "taken")));
        let failed = shell.get_explorer_paste().unwrap();
        assert_eq!(failed.state, ExplorerPasteState::Off);
        assert_eq!(failed.error_code, Some(codes::EXPLORER_WATCH_FAILED));
        // The choice is kept for the next start.
        assert_eq!(
            meta.get(KEY_EXPLORER_PASTE).unwrap().as_deref(),
            Some("true")
        );
        // Turning it off is an answer, not a failure.
        assert_eq!(shell.set_explorer_paste(false).unwrap().error_code, None);
    }

    #[test]
    fn asks_only_when_something_is_in_the_way() {
        assert!(!needs_choice(&plan()));
        for blocked in [
            TransferPlanDto {
                destination_exists: true,
                ..plan()
            },
            TransferPlanDto {
                shortfall_bytes: 1,
                ..plan()
            },
            TransferPlanDto {
                too_large_files: vec!["a.iso".into()],
                ..plan()
            },
        ] {
            assert!(needs_choice(&blocked));
        }
    }

    #[test]
    fn an_answer_counts_once_and_a_failure_shows_in_the_window() {
        let (shell, sink) = shell();
        let running = paste(PasteState::Started);
        lock(&shell.pastes).insert(running.id, running.clone());
        // A second click on a paste that already started changes nothing.
        assert_eq!(
            shell
                .answer_paste(running.id, ConflictPolicy::Replace)
                .unwrap(),
            running
        );
        assert!(lock(&sink.0).is_empty());

        let asked = paste(PasteState::NeedsChoice);
        lock(&shell.pastes).insert(asked.id, asked.clone());
        shell.finish_planning(
            asked.id,
            Err(AppError::new(codes::DEVICE_NOT_FOUND, "gone")),
        );
        let failed = shell.get_paste(asked.id).unwrap();
        assert_eq!(failed.state, PasteState::Failed);
        assert_eq!(failed.error_code.as_deref(), Some(codes::DEVICE_NOT_FOUND));
        shell.window_closed();
        assert_eq!(
            shell.get_paste(asked.id).unwrap_err().code,
            codes::NOT_FOUND
        );
        // Hidden while planning: it stays, so its window can come back with a question.
        let planning = paste(PasteState::Planning);
        lock(&shell.pastes).insert(planning.id, planning.clone());
        let started = paste(PasteState::Started);
        lock(&shell.pastes).insert(started.id, started.clone());
        let ids = |shell: &ShellService| -> Vec<Uuid> {
            shell.list_pastes().iter().map(|p| p.id).collect()
        };
        assert_eq!(ids(&shell), [planning.id, started.id], "oldest first");
        shell.window_closed();
        assert_eq!(ids(&shell), [planning.id]);
        shell.close_paste(planning.id);
        assert!(shell.get_paste(planning.id).is_err());
    }

    #[test]
    fn a_copy_that_asks_shows_in_the_copy_window_once() {
        let (shell, sink) = shell();
        let job = job_for_test("D:\\Games", TransferStatus::Paused);
        let job = TransferJobDto::from_job(&job, Some("AYN Thor".into()), false);
        shell.ask_to_resume(&job);
        shell.ask_to_resume(&job);
        let pastes = shell.list_pastes();
        assert_eq!(pastes.len(), 1);
        assert_eq!(pastes[0].state, PasteState::Started);
        assert_eq!(pastes[0].device_name, "AYN Thor");
        assert_eq!(pastes[0].job.as_ref().map(|j| j.id), Some(job.id));
        assert_eq!(lock(&sink.0).len(), 1);
    }

    #[test]
    fn only_a_question_takes_the_keyboard() {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let seen = asked.clone();
        let open = Box::new(move |focus| lock(&seen).push(focus));
        let (shell, _) = shell_with(open, Box::new(|| {}));
        let waiting = paste(PasteState::Planning);
        lock(&shell.pastes).insert(waiting.id, waiting.clone());
        shell.finish_planning(waiting.id, Err(AppError::validation("no")));
        assert_eq!(*lock(&asked), [true]);
    }

    #[test]
    fn a_copy_from_the_main_window_shows_where_the_settings_say() {
        for (place, shown, minimized) in [
            (None, 1, 1),
            (Some("both"), 1, 0),
            (Some("mainWindow"), 0, 0),
        ] {
            let counter = || {
                let count = Arc::new(AtomicUsize::new(0));
                let add = count.clone();
                (
                    count,
                    Box::new(move || {
                        add.fetch_add(1, Ordering::Relaxed);
                    }),
                )
            };
            let ((opened, open), (small, minimize)) = (counter(), counter());
            let (shell, _) = shell_with(Box::new(move |_| open()), minimize);
            if let Some(place) = place {
                MetaRepository::new(&shell.db)
                    .set("settings.showCopiesIn", Some(place))
                    .unwrap();
            }
            let job = job_for_test("D:\\Games", TransferStatus::Running);
            shell.show_started(&TransferJobDto::from_job(&job, None, false));
            assert_eq!(shell.list_pastes().len(), shown, "{place:?}");
            assert_eq!(opened.load(Ordering::Relaxed), shown);
            assert_eq!(small.load(Ordering::Relaxed), minimized);
        }
    }

    #[test]
    fn a_paste_that_does_not_fit_goes_on_in_the_main_window_once() {
        let (shell, _) = shell();
        let asking = paste(PasteState::NeedsChoice);
        let running = paste(PasteState::Started);
        for paste in [&asking, &running] {
            lock(&shell.pastes).insert(paste.id, paste.clone());
        }
        shell.choose_for_paste(asking.id).unwrap();
        let request = shell.take_open_request().unwrap();
        assert_eq!(request.destination, Some(asking.destination));
        assert!(shell.take_open_request().is_none());
        assert!(shell.get_paste(asking.id).is_err());
        assert_eq!(
            shell.choose_for_paste(running.id).unwrap_err().code,
            codes::VALIDATION_FAILED
        );
    }

    #[test]
    fn a_paste_needs_one_ready_device_at_one_end() {
        let (shell, _) = shell();
        let mut target = paste(PasteState::Planning).destination;
        let begin = |target| {
            shell
                .begin_paste(pc_locations(vec!["D:\\a".into()]), target, false, None)
                .unwrap_err()
                .code
        };
        assert_eq!(begin(target.clone()), codes::DEVICE_NOT_FOUND);
        let pc = pc_locations(vec!["D:\\a".into()]).swap_remove(0);
        let from_device = |to| {
            let begun = shell.begin_paste(vec![target.clone()], to, false, None);
            begun.unwrap_err().code
        };
        assert_eq!(from_device(pc), codes::DEVICE_NOT_FOUND);
        assert_eq!(from_device(target.clone()), codes::DIRECTION_NOT_SUPPORTED);
        target.kind = LocationKind::Pc;
        assert_eq!(begin(target), codes::DIRECTION_NOT_SUPPORTED);
        assert!(lock(&shell.pastes).is_empty());
    }

    #[test]
    fn a_selection_in_explorer_becomes_one_request() {
        let (shell, sink) = shell();
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, b"1").unwrap();
            path.to_string_lossy().into_owned()
        };
        assert!(shell.add_send(TransferMode::Move, vec![file("a")]));
        // The rest of the selection arrives while the first is waiting.
        assert!(!shell.add_send(TransferMode::Move, vec![file("b"), "Z:\\gone".into()]));
        shell.finish_send();
        assert_eq!(lock(&sink.0)[0].0, "shell://open-request");
        let request = shell.take_open_request().unwrap();
        assert_eq!(request.mode, TransferMode::Move);
        assert_eq!((request.sources.len(), request.missing), (2, 1));
        assert!(shell.take_open_request().is_none());
        // The next one starts a new group, and mixing Send with Move never removes originals.
        assert!(shell.add_send(TransferMode::Move, vec![file("a")]));
        assert!(!shell.add_send(TransferMode::Copy, vec![file("b")]));
        shell.finish_send();
        assert_eq!(shell.take_open_request().unwrap().mode, TransferMode::Copy);
    }

    #[test]
    fn only_files_of_one_folder_are_put_on_the_clipboard() {
        let (shell, _) = shell();
        let on_device = paste(PasteState::Planning).destination;
        let copy = |sources: &[LocationDto]| shell.copy_to_clipboard(sources).unwrap_err().code;
        assert_eq!(copy(&[]), codes::VALIDATION_FAILED);
        let elsewhere = LocationDto {
            path: "/sdcard/DCIM/a".into(),
            ..on_device.clone()
        };
        assert_eq!(
            copy(&[on_device.clone(), elsewhere]),
            codes::VALIDATION_FAILED
        );
        let pc = pc_locations(vec!["D:\\a".into()]).swap_remove(0);
        assert_eq!(copy(&[on_device.clone(), pc]), codes::VALIDATION_FAILED);
        assert_eq!(copy(&[on_device]), codes::DEVICE_NOT_FOUND);
    }

    #[test]
    fn missing_and_repeated_paths_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let here = dir.path().join("a.bin");
        std::fs::write(&here, b"1").unwrap();
        let here = here.to_string_lossy().into_owned();
        let gone = dir.path().join("b.bin").to_string_lossy().into_owned();
        assert_eq!(
            existing(vec![here.clone(), gone, here.to_uppercase()]),
            [here]
        );
    }
}
