//! Notices a paste to or from an Android device, or between two drives, in Explorer and hands it to CopyHare, from outside Explorer
//! (copyhare-docs: core/integrations/windows/explorer-paste.md, decisions 0015 and 0017).

use super::device_files::DeviceFiles;
use super::explorer_folder::StorageRef;
use crate::errors::AppResult;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// A paste Explorer was about to do, or had just started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PasteRequest {
    pub route: PasteRoute,
    pub cut: bool,
    /// Windows had started it, so part of it may have arrived already.
    pub started_by_windows: bool,
    /// Windows was asking about files that are there already, so CopyHare asks instead.
    pub asked: bool,
}

/// What goes where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasteRoute {
    ToDevice {
        serial: String,
        storage: StorageRef,
        folders: Vec<String>,
        sources: Vec<String>,
    },
    /// `target` is a folder on this PC.
    FromDevice { files: DeviceFiles, target: String },
    /// Files and a folder of this PC, on one drive or two.
    OnThisPc {
        sources: Vec<String>,
        target: String,
    },
}

impl PasteRequest {
    pub(super) fn count(&self) -> usize {
        match &self.route {
            PasteRoute::ToDevice { sources, .. } | PasteRoute::OnThisPc { sources, .. } => {
                sources.len()
            }
            PasteRoute::FromDevice { files, .. } => files.names.len(),
        }
    }
}

/// Decides about pastes and starts them. Called from the watch's threads.
pub trait PasteHandler: Send + Sync {
    /// Whether the device can take a copy now; asked often, so it must be quick.
    fn is_ready(&self, serial: &str) -> bool;
    /// Whether CopyHare can copy, or with `cut` move, a file of this PC into a folder of this PC; asked often too.
    fn can_paste(&self, source: &str, target: &str, cut: bool) -> bool;
    /// Whether CopyHare can do this paste; Windows does it when this is false or takes over 2 s.
    fn accepts(&self, request: &PasteRequest) -> bool;
    fn start(&self, request: PasteRequest);
}

#[cfg(windows)]
pub use platform::ExplorerWatch;

#[cfg(not(windows))]
pub struct ExplorerWatch;

#[cfg(not(windows))]
impl ExplorerWatch {
    pub fn start(_handler: Arc<dyn PasteHandler>) -> AppResult<Self> {
        Ok(Self)
    }
}

#[cfg(windows)]
pub(super) mod platform {
    use super::*;
    use crate::errors::{AppError, codes};
    use crate::integrations::windows::clipboard::{self, ClipboardFiles};
    use crate::integrations::windows::copy_window_watch::{CopyWindowLink, CopyWindowWatch};
    use crate::integrations::windows::copy_windows::{focused_name, shown_name};
    use crate::integrations::windows::device_files::{
        DeviceFolder, clipboard_version, has_device_files, read_device_files,
    };
    use crate::integrations::windows::explorer_asker::{ExplorerAsker, Question, Shows};
    use crate::integrations::windows::explorer_folder::ExplorerFolder;
    use crate::integrations::windows::paste_rules::{ask, file_name};
    use std::cell::Cell;
    use std::thread::JoinHandle;
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    };
    use windows::Win32::System::Threading::GetCurrentThreadId;

    use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, MOD_CONTROL,
        MOD_NOREPEAT, RegisterHotKey, SendInput, UnregisterHotKey, VIRTUAL_KEY, VK_CONTROL, VK_V,
    };
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, EVENT_OBJECT_FOCUS, EVENT_OBJECT_NAMECHANGE, EVENT_SYSTEM_FOREGROUND,
        GUITHREADINFO, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetMessageW,
        GetParent, GetShellWindow, GetWindowThreadProcessId, KillTimer, MSG, OBJID_WINDOW,
        PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetTimer, WINEVENT_OUTOFCONTEXT,
        WINEVENT_SKIPOWNPROCESS, WM_APP, WM_HOTKEY, WM_QUIT, WM_TIMER,
    };

    const HOTKEY: i32 = 1;
    const MSG_LOOK: u32 = WM_APP + 1;
    /// The timer runs only while Explorer is in front.
    const TICK_MS: u32 = 150;
    /// Looks after which an unreadable list of copied files is left with Windows.
    const EMPTY_ANSWERS: u32 = 10;
    /// On Ctrl+V, how often a busy clipboard is asked again, and how soon.
    const READ_AGAIN: u32 = 6;
    const READ_AGAIN_AFTER: Duration = Duration::from_millis(50);
    const ANSWER_WITHIN: Duration = Duration::from_secs(2);
    /// How long Ctrl+V stays with Explorer after a paste was passed on.
    const PASSED_ON: Duration = Duration::from_millis(700);

    /// Runs until dropped. Windows frees Ctrl+V and the listeners by itself when the process ends.
    pub struct ExplorerWatch {
        /// Beside the thread for Ctrl+V, which can wait for Explorer.
        _copy_windows: CopyWindowWatch,
        thread_id: u32,
        thread: Option<JoinHandle<()>>,
    }

    impl ExplorerWatch {
        pub fn start(handler: Arc<dyn PasteHandler>) -> AppResult<Self> {
            let copy_windows = CopyWindowWatch::start(Arc::clone(&handler))?;
            let link = copy_windows.link();
            let (ready, started) = mpsc::channel();
            let failed = |reason: String| AppError::new(codes::EXPLORER_WATCH_FAILED, reason);
            let thread = thread::Builder::new()
                .name("explorer-watch".into())
                .spawn(move || run(handler, link, &ready))
                .map_err(|e| failed(e.to_string()))?;
            let thread_id = started
                .recv()
                .map_err(|_| failed("The watch stopped".into()))?
                .map_err(failed)?;
            Ok(Self {
                _copy_windows: copy_windows,
                thread_id,
                thread: Some(thread),
            })
        }
    }

    impl Drop for ExplorerWatch {
        fn drop(&mut self) {
            // SAFETY: a message to our own thread, which has a queue since it reported ready.
            unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)).ok() };
            if let Some(thread) = self.thread.take() {
                thread.join().ok();
            }
        }
    }

    thread_local! {
        /// A look is already waiting in the queue.
        static LOOK_WAITING: Cell<bool> = const { Cell::new(false) };
    }

    /// Called by Windows on the watch's thread while it waits for messages; only posts, so it is quick.
    unsafe extern "system" fn on_event(
        _hook: HWINEVENTHOOK,
        event: u32,
        _window: HWND,
        object: i32,
        _child: i32,
        _thread: u32,
        _time: u32,
    ) {
        // SAFETY: posts to this very thread.
        unsafe {
            let me = GetCurrentThreadId();
            if event == EVENT_OBJECT_NAMECHANGE && object != OBJID_WINDOW.0 {
                return;
            }
            if !LOOK_WAITING.replace(true) {
                PostThreadMessageW(me, MSG_LOOK, WPARAM(0), LPARAM(0)).ok();
            }
        }
    }

    pub(in crate::integrations::windows) fn hook(
        event: u32,
        process: u32,
        on_event: unsafe extern "system" fn(HWINEVENTHOOK, u32, HWND, i32, i32, u32, u32),
    ) -> HWINEVENTHOOK {
        // SAFETY: the function lives as long as the program, and the hook is removed before the thread ends.
        unsafe {
            SetWinEventHook(
                event,
                event,
                None,
                Some(on_event),
                process,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        }
    }

    fn run(
        handler: Arc<dyn PasteHandler>,
        copy_windows: CopyWindowLink,
        ready: &mpsc::Sender<Result<u32, String>>,
    ) {
        // SAFETY: COM, hooks, the key, and the timer all belong to this thread and are released below.
        unsafe {
            let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let mut message = MSG::default();
            // Makes the message queue, so posts work from now on.
            let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
            // Another program holding Ctrl+V is told now, not at the first paste.
            if let Err(error) =
                RegisterHotKey(None, HOTKEY, MOD_CONTROL | MOD_NOREPEAT, VK_V.0.into())
            {
                ready
                    .send(Err(format!("Ctrl+V could not be reserved: {error}")))
                    .ok();
                return;
            }
            UnregisterHotKey(None, HOTKEY).ok();
            let foreground = hook(EVENT_SYSTEM_FOREGROUND, 0, on_event);
            if foreground.is_invalid() {
                ready
                    .send(Err("Windows refused the window events".into()))
                    .ok();
                return;
            }
            let watch_thread = GetCurrentThreadId();
            let explorer = match ExplorerAsker::start(move || {
                PostThreadMessageW(watch_thread, MSG_LOOK, WPARAM(0), LPARAM(0)).ok();
            }) {
                Ok(explorer) => explorer,
                Err(error) => {
                    let _ = UnhookWinEvent(foreground);
                    ready.send(Err(error.message)).ok();
                    return;
                }
            };
            ready.send(Ok(watch_thread)).ok();
            let mut watch = Watch {
                handler,
                hooks: vec![(0, foreground)],
                reserved: false,
                front: None,
                unread: false,
                looked_at: (0, 0),
                in_explorer: false,
                asked: (0, 0),
                seen: 0,
                copied: (0, None),
                copied_here: (0, None),
                timer: 0,
                copy_windows,
                explorer,
                free_until: None,
            };
            watch.look();
            while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                match message.message {
                    WM_HOTKEY => watch.pasted(),
                    MSG_LOOK => {
                        LOOK_WAITING.set(false);
                        watch.look();
                    }
                    WM_TIMER if message.hwnd.is_invalid() => watch.tick(),
                    _ => {
                        DispatchMessageW(&message);
                    }
                }
            }
            watch.release();
            for (_, hook) in &watch.hooks {
                let _ = UnhookWinEvent(*hook);
            }
            drop(watch);
            if com.is_ok() {
                CoUninitialize();
            }
        }
    }

    /// The folder in front.
    enum Front {
        /// With Explorer's own path of it, so it is read once.
        Device(String, ExplorerFolder),
        Pc(String),
        /// A PC folder that CopyHare can paste the copied files of this PC into.
        PcPaste(String),
    }

    struct Watch {
        handler: Arc<dyn PasteHandler>,
        /// Process id (0 for all) and hook.
        hooks: Vec<(u32, HWINEVENTHOOK)>,
        reserved: bool,
        front: Option<Front>,
        /// The clipboard or the folder could not be read just now, so the next tick looks again.
        unread: bool,
        /// The window in front and the clipboard's version at the last look.
        looked_at: (usize, u32),
        in_explorer: bool,
        /// How often this version of the clipboard was read.
        asked: (u32, u32),
        /// The clipboard's version at the last look.
        seen: u32,
        /// The device files on the clipboard, and the clipboard's version they were read from.
        copied: (u32, Option<DeviceFiles>),
        /// The same for files of this PC.
        copied_here: (u32, Option<ClipboardFiles>),
        timer: usize,
        copy_windows: CopyWindowLink,
        explorer: ExplorerAsker,
        free_until: Option<Instant>,
    }

    impl Watch {
        /// Follows focus, folder changes, and new windows of an Explorer process.
        fn follow(&mut self, window: HWND) {
            let mut process = 0;
            // SAFETY: writes the process id.
            unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
            if process == 0 || self.hooks.iter().any(|(p, _)| *p == process) {
                return;
            }
            for event in [EVENT_OBJECT_FOCUS, EVENT_OBJECT_NAMECHANGE] {
                self.hooks.push((process, hook(event, process, on_event)));
            }
            self.copy_windows.follow(process);
        }

        /// Reserves Ctrl+V exactly while CopyHare would do the paste, and also while
        /// Explorer has not said yet which folder it shows.
        fn look(&mut self) {
            let started = Instant::now();
            // SAFETY: reads window state only.
            let front = unsafe { GetForegroundWindow() };
            // Explorer may have been restarted since the last look.
            // SAFETY: as above.
            self.follow(unsafe { GetShellWindow() });
            self.seen = clipboard_version();
            self.unread = false;
            let class = class_of(front);
            self.in_explorer = matches!(class.as_str(), "CabinetWClass" | "Progman" | "WorkerW");
            let free = self.free_until.is_some_and(|until| Instant::now() < until);
            let may_paste = !free
                && self.in_explorer
                && (clipboard::has_files() || has_device_files())
                && file_list_has_focus(front);
            // Before Explorer is asked for its folder, so that no key is missed until it answers.
            let place = (front.0 as usize, self.seen);
            if may_paste && self.looked_at != place {
                self.reserve();
            }
            self.looked_at = place;
            self.front = match class.as_str() {
                "CabinetWClass" => {
                    self.follow(front);
                    self.folder_in(front)
                }
                "Progman" | "WorkerW" if has_device_files() => desktop().map(Front::Pc),
                "Progman" | "WorkerW" => desktop().and_then(|folder| self.pc_paste(folder)),
                _ => None,
            };
            if let Some(Front::PcPaste(folder)) = &self.front {
                self.copy_windows.expect(folder, &self.copied_here);
            }
            let serial = match &self.front {
                Some(Front::Device(_, folder)) if clipboard::has_files() => {
                    Some(folder.serial.clone())
                }
                Some(Front::Pc(_)) => self.copied_device_files().map(|files| files.serial),
                _ => None,
            };
            let ours = matches!(self.front, Some(Front::PcPaste(_)))
                || serial.is_some_and(|serial| self.handler.is_ready(&serial));
            let wanted = !free
                && (ours && (may_paste || self.shown_folder_has_focus(front))
                    || self.unread && may_paste);
            if wanted != self.reserved {
                tracing::debug!(
                    wanted,
                    folder = self.front.is_some(),
                    files = clipboard::has_files(),
                    ms = started.elapsed().as_millis() as u64,
                    "Ctrl+V"
                );
            }
            if wanted {
                self.reserve();
            } else if !(self.unread && self.in_explorer && !free) {
                // While another program holds the clipboard the key stays as it was.
                self.release();
            }
            self.set_timer();
        }

        /// A click on a folder in the tree shows that folder and leaves the keyboard in the tree.
        fn shown_folder_has_focus(&self, front: HWND) -> bool {
            let shown = match &self.front {
                Some(Front::Pc(folder) | Front::PcPaste(folder)) => shown_name(folder),
                Some(Front::Device(_, folder)) => file_name(&folder.display_path()).to_string(),
                None => return false,
            };
            focused_window(front).is_some_and(|window| class_of(window) == "SysTreeView32")
                && focused_name().is_some_and(|name| name.eq_ignore_ascii_case(&shown))
        }

        fn folder_in(&mut self, front: HWND) -> Option<Front> {
            let before = self.front.take();
            let shows = self.explorer.ask(Question {
                window: front,
                known: match &before {
                    Some(Front::Device(path, _)) => Some(path.clone()),
                    _ => None,
                },
                // Asked only when it can matter: most of the time no files are copied.
                wants_pc_folder: has_device_files() || clipboard::has_files(),
            });
            match shows {
                Shows::Known => before,
                Shows::Device(path, folder) => Some(Front::Device(path, folder)),
                Shows::Pc(folder) if has_device_files() => Some(Front::Pc(folder)),
                Shows::Pc(folder) => self.pc_paste(folder),
                Shows::Other => None,
                Shows::Unknown => {
                    self.unread = clipboard::has_files() || has_device_files();
                    None
                }
            }
        }

        /// The folder, when CopyHare can paste all copied files of this PC into it.
        fn pc_paste(&mut self, folder: String) -> Option<Front> {
            let files = self.copied_files()?;
            files
                .paths
                .iter()
                .all(|path| self.handler.can_paste(path, &folder, files.cut))
                .then_some(Front::PcPaste(folder))
        }

        /// The files of this PC on the clipboard.
        fn copied_files(&mut self) -> Option<ClipboardFiles> {
            if !clipboard::has_files() || has_device_files() {
                return None;
            }
            let version = clipboard_version();
            if self.copied_here.0 != version {
                let Ok(files) = clipboard::read_file_list() else {
                    self.unread = true;
                    return None;
                };
                self.copied_here = (version, (!files.paths.is_empty()).then_some(files));
            }
            self.copied_here.1.clone()
        }

        fn copied_device_files(&mut self) -> Option<DeviceFiles> {
            if !has_device_files() {
                return None;
            }
            let version = clipboard_version();
            if self.copied.0 == version {
                return self.copied.1.clone();
            }
            // A busy clipboard is asked again at the next look.
            let files = read_device_files().ok()?;
            // Reading can itself raise the version, and so can a copy made meanwhile: then it is read again.
            if clipboard_version() != version {
                return None;
            }
            // Explorer can fail to answer right after a copy, so "none" counts only when it stays so.
            if self.asked.0 != version {
                self.asked = (version, 0);
            }
            self.asked.1 += 1;
            if files.is_some() || self.asked.1 >= EMPTY_ANSWERS {
                self.copied = (version, files.clone());
            }
            files
        }

        fn reserve(&mut self) {
            if !self.reserved {
                // SAFETY: the key belongs to this thread's queue.
                self.reserved = unsafe {
                    RegisterHotKey(None, HOTKEY, MOD_CONTROL | MOD_NOREPEAT, VK_V.0.into())
                }
                .is_ok();
            }
        }

        fn release(&mut self) {
            if self.reserved {
                // SAFETY: reserved by this thread.
                unsafe { UnregisterHotKey(None, HOTKEY).ok() };
                self.reserved = false;
            }
        }

        /// The clipboard can change without a window event, so the timer runs while Explorer is in front.
        fn set_timer(&mut self) {
            // SAFETY: a timer of this thread, without a callback.
            unsafe {
                if self.in_explorer && self.timer == 0 {
                    self.timer = SetTimer(None, 0, TICK_MS, None);
                } else if !self.in_explorer && self.timer != 0 {
                    KillTimer(None, self.timer).ok();
                    self.timer = 0;
                }
            }
        }

        fn tick(&mut self) {
            // A folder that no paste of ours can go to costs one number per tick.
            if self.front.is_some() || self.unread || self.seen != clipboard_version() {
                self.look();
            } else {
                self.set_timer();
            }
        }

        /// Ctrl+V on a device folder, or on a PC folder with device files copied.
        fn pasted(&mut self) {
            // The key may have waited in the queue while the user went elsewhere.
            self.look();
            for _ in 0..READ_AGAIN {
                if !self.unread {
                    break;
                }
                thread::sleep(READ_AGAIN_AFTER);
                self.look();
            }
            let request = match &self.front {
                Some(Front::Device(_, folder)) => clipboard::read_file_list()
                    .ok()
                    .filter(|files| !files.paths.is_empty())
                    .map(|files| request(folder, files.paths, files.cut, false)),
                Some(Front::Pc(target)) => {
                    let target = target.clone();
                    self.copied_device_files()
                        .map(|files| request_from_device(files, target, false))
                }
                Some(Front::PcPaste(target)) => {
                    let target = target.clone();
                    self.copied_files().map(|files| PasteRequest {
                        cut: files.cut,
                        route: PasteRoute::OnThisPc {
                            sources: files.paths,
                            target,
                        },
                        started_by_windows: false,
                        asked: false,
                    })
                }
                None => None,
            };
            match request {
                Some(request) if ask(&self.handler, &request, ANSWER_WITHIN) => {
                    tracing::info!(
                        files = request.count(),
                        cut = request.cut,
                        "Ctrl+V taken over"
                    );
                    self.copy_windows.taken(&request);
                    self.handler.start(request);
                }
                _ => self.pass_on(),
            }
        }

        /// Gives this Ctrl+V to the program in front.
        fn pass_on(&mut self) {
            tracing::info!("Ctrl+V left to Windows");
            self.release();
            self.free_until = Some(Instant::now() + PASSED_ON);
            // SAFETY: reads a key and sends key presses built here.
            unsafe {
                let held = GetAsyncKeyState(VK_CONTROL.0.into()) < 0;
                let mut keys = vec![key(VK_V, true), key(VK_V, false), key(VK_V, true)];
                if !held {
                    keys.insert(1, key(VK_CONTROL, false));
                    keys.push(key(VK_CONTROL, true));
                }
                SendInput(&keys, size_of::<INPUT>() as i32);
            }
        }
    }

    pub(in crate::integrations::windows) fn request(
        folder: &ExplorerFolder,
        sources: Vec<String>,
        cut: bool,
        started_by_windows: bool,
    ) -> PasteRequest {
        PasteRequest {
            route: PasteRoute::ToDevice {
                serial: folder.serial.clone(),
                storage: folder.storage.clone(),
                folders: folder.folders().to_vec(),
                sources,
            },
            cut,
            started_by_windows,
            asked: false,
        }
    }

    pub(in crate::integrations::windows) fn request_from_device(
        files: DeviceFiles,
        target: String,
        started_by_windows: bool,
    ) -> PasteRequest {
        PasteRequest {
            cut: files.cut,
            route: PasteRoute::FromDevice { files, target },
            started_by_windows,
            asked: false,
        }
    }

    /// One text per file that differs between devices and folders and ends in the file's name.
    pub(in crate::integrations::windows) fn full_paths(files: &DeviceFiles) -> Vec<String> {
        let folder = match &files.folder {
            DeviceFolder::Path(path) => path.clone(),
            DeviceFolder::Explorer { storage, folders } => {
                format!("{}\\{}", storage.id, folders.join("\\"))
            }
        };
        files
            .names
            .iter()
            .map(|name| format!("{}\\{folder}\\{name}", files.serial))
            .collect()
    }

    pub(in crate::integrations::windows) fn desktop() -> Option<String> {
        // SAFETY: the returned text is freed after it is copied.
        unsafe {
            let text = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok()?;
            let path = text.to_string().ok();
            CoTaskMemFree(Some(text.0.cast_const().cast()));
            path
        }
    }

    fn key(code: VIRTUAL_KEY, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: code,
                    dwFlags: if up {
                        KEYEVENTF_KEYUP
                    } else {
                        Default::default()
                    },
                    ..Default::default()
                },
            },
        }
    }

    pub(in crate::integrations::windows) fn class_of(window: HWND) -> String {
        let mut name = [0u16; 64];
        // SAFETY: the buffer's length is passed with it.
        let length = unsafe { GetClassNameW(window, &mut name) } as usize;
        String::from_utf16_lossy(&name[..length])
    }

    /// The part of the window in front that has the keyboard.
    fn focused_window(front: HWND) -> Option<HWND> {
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `info` says its size.
        unsafe { GetGUIThreadInfo(GetWindowThreadProcessId(front, None), &mut info) }.ok()?;
        Some(info.hwndFocus)
    }

    /// The keyboard goes to the file list: not the address bar, the search box, the folder tree, or a name
    /// being edited (each is another kind of window, or not inside the list's).
    fn file_list_has_focus(front: HWND) -> bool {
        let Some(focused) = focused_window(front) else {
            return false;
        };
        if !matches!(class_of(focused).as_str(), "DirectUIHWND" | "SysListView32") {
            return false;
        }
        // SAFETY: reads window relations.
        unsafe {
            let mut parent = GetParent(focused);
            while let Ok(window) = parent {
                if class_of(window) == "SHELLDLL_DefView" {
                    return true;
                }
                parent = GetParent(window);
            }
        }
        false
    }
}
