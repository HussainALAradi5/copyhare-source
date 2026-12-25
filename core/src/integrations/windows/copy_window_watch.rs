//! Takes over copies that Windows has begun: finds its copy window, closes it, and starts the same copy
//! (copyhare-docs: core/integrations/windows/explorer-paste.md).
//!
//! On its own thread: while Windows writes to a slow stick, Explorer may not answer for many seconds, and the watch
//! for Ctrl+V asks Explorer all the time.

use super::clipboard::{self, ClipboardFiles};
use super::copy_windows::{CopyWindow, DRIVE_COPY_WINDOW, DriveCopy, read_copy_window, shown_name};
use super::device_files::{DeviceFiles, clipboard_version, read_device_files};
use super::explorer_folder::platform::{ExplorerTab, open_tabs};
use super::explorer_paste::platform::{
    class_of, desktop, full_paths, hook, request, request_from_device,
};
use super::explorer_paste::{PasteHandler, PasteRequest, PasteRoute};
use super::paste_rules::{
    all_new, ask, closes_within, copied_item, drive_paste, is_in, item_in_heading, moves_perhaps,
    pc_target, sources_with,
};
use crate::errors::{AppError, AppResult, codes};
use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EVENT_OBJECT_SHOW, FindWindowExW, GWL_EXSTYLE, GetLayeredWindowAttributes,
    GetMessageW, GetWindowLongPtrW, IDCANCEL, IsWindow, IsWindowVisible, KillTimer,
    LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, MSG, OBJID_WINDOW, PM_NOREMOVE, PeekMessageW,
    PostMessageW, PostThreadMessageW, SetLayeredWindowAttributes, SetTimer, SetWindowLongPtrW,
    WM_APP, WM_CLOSE, WM_COMMAND, WM_QUIT, WM_TIMER, WS_EX_LAYERED,
};
use windows::core::{HSTRING, PCWSTR};

const MSG_FOLLOW: u32 = WM_APP + 1;
const MSG_WINDOW_SHOWN: u32 = WM_APP + 2;
/// While a copy window is being read.
const TICK_MS: u32 = 150;
const ANSWER_WITHIN: Duration = Duration::from_secs(2);
/// While a Windows copy window is hidden, so that it is decided sooner.
const HIDDEN_TICK_MS: u32 = 25;
/// A Windows copy window that is not CopyHare's by then is shown again.
const HIDDEN_AT_MOST: Duration = Duration::from_millis(1_500);
/// A paste follows the last look at a folder on another drive; the menu may be open in between.
const PASTE_AFTER_LOOK: Duration = Duration::from_secs(60);
const READ_WINDOW_WITHIN: Duration = Duration::from_secs(4);
const CLOSE_WITHIN: Duration = Duration::from_secs(180);
/// After that the user sees that Windows is still ending its copy.
const CLOSE_UNSEEN: Duration = Duration::from_secs(3);
/// The folder is looked at a few times a second.
const BEFORE_LAST_LOOK: Duration = Duration::from_millis(500);
/// Windows counts first, so the first file can take a while.
const READ_DRIVE_WINDOW_WITHIN: Duration = Duration::from_secs(20);
/// A copy window opens a moment after its copy has started.
const STARTED_BEFORE_WINDOW: Duration = Duration::from_secs(10);
/// The same when only the copied files and the last folder are compared, so an earlier paste does not count.
const JUST_BEFORE_WINDOW: Duration = Duration::from_secs(2);
/// How long the files and the folder known already have to fit, before Explorer is asked.
const ASK_EXPLORER_AFTER: Duration = Duration::from_millis(300);
/// How long the first file may take to come, before the window is read, which can hang.
const FIRST_FILE_WITHIN: Duration = Duration::from_millis(500);
const TAKEN_KEPT: usize = 16;

/// What the watch for Ctrl+V saw last: a folder in front, and the copied files of another drive that can go there.
struct Expected {
    seen: Instant,
    folder: String,
    copied: (u32, Option<ClipboardFiles>),
}

/// Shared by both watches.
#[derive(Default)]
struct Known {
    expected: Option<Expected>,
    /// The last pastes CopyHare took: the sources and the folder.
    taken: VecDeque<(Vec<String>, String)>,
}

impl Known {
    fn take(&mut self, request: &PasteRequest) {
        if let PasteRoute::OnThisPc { sources, target } = &request.route {
            if self.taken.len() == TAKEN_KEPT {
                self.taken.pop_front();
            }
            self.taken.push_back((sources.clone(), target.clone()));
        }
    }

    fn has_taken(&self, sources: &[String], target: &str) -> bool {
        self.taken
            .iter()
            .any(|(files, folder)| files == sources && folder == target)
    }
}

/// What the expected folder tells about an open copy window.
enum Arrival {
    Paste(PasteRequest),
    /// Nothing has come yet.
    NotYet,
    /// Only the window can tell.
    AskWindow,
}

/// For the watch of Ctrl+V, to pass on what it sees.
pub(super) struct CopyWindowLink {
    thread_id: u32,
    expected: Arc<Mutex<Known>>,
}

impl CopyWindowLink {
    /// Another process of Explorer, whose windows count too.
    pub(super) fn follow(&self, process: u32) {
        // SAFETY: a message to a thread that has a queue; one that has ended is ignored.
        unsafe {
            PostThreadMessageW(
                self.thread_id,
                MSG_FOLLOW,
                WPARAM(process as usize),
                LPARAM(0),
            )
            .ok()
        };
    }

    pub(super) fn expect(&self, folder: &str, copied: &(u32, Option<ClipboardFiles>)) {
        let expected = Expected {
            seen: Instant::now(),
            folder: folder.to_string(),
            copied: copied.clone(),
        };
        self.known().expected = Some(expected);
    }

    /// CopyHare does this paste, so its files do not come from Windows.
    pub(super) fn taken(&self, request: &PasteRequest) {
        self.known().take(request);
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.expected.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Runs until dropped.
pub(super) struct CopyWindowWatch {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
    expected: Arc<Mutex<Known>>,
}

impl CopyWindowWatch {
    pub(super) fn start(handler: Arc<dyn PasteHandler>) -> AppResult<Self> {
        let expected = Arc::new(Mutex::new(Known::default()));
        let (ready, started) = mpsc::channel();
        let failed = |reason: String| AppError::new(codes::EXPLORER_WATCH_FAILED, reason);
        let seen = Arc::clone(&expected);
        let thread = thread::Builder::new()
            .name("copy-window-watch".into())
            .spawn(move || run(handler, seen, &ready))
            .map_err(|e| failed(e.to_string()))?;
        let thread_id = started
            .recv()
            .map_err(|_| failed("The watch for copy windows stopped".into()))?;
        Ok(Self {
            thread_id,
            thread: Some(thread),
            expected,
        })
    }

    pub(super) fn link(&self) -> CopyWindowLink {
        CopyWindowLink {
            thread_id: self.thread_id,
            expected: Arc::clone(&self.expected),
        }
    }
}

impl Drop for CopyWindowWatch {
    fn drop(&mut self) {
        // SAFETY: a message to our own thread, which has a queue since it reported ready.
        unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)).ok() };
        if let Some(thread) = self.thread.take() {
            thread.join().ok();
        }
    }
}

/// Called by Windows on the watch's thread while it waits for messages; only posts, so it is quick.
unsafe extern "system" fn on_shown(
    _hook: HWINEVENTHOOK,
    _event: u32,
    window: HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    time: u32,
) {
    if object == OBJID_WINDOW.0 && matches!(class_of(window).as_str(), "#32770" | DRIVE_COPY_WINDOW)
    {
        let window = WPARAM(window.0 as usize);
        // SAFETY: posts to this very thread.
        unsafe {
            PostThreadMessageW(
                GetCurrentThreadId(),
                MSG_WINDOW_SHOWN,
                window,
                LPARAM(time as isize),
            )
            .ok()
        };
    }
}

fn run(handler: Arc<dyn PasteHandler>, expected: Arc<Mutex<Known>>, ready: &mpsc::Sender<u32>) {
    // SAFETY: COM, hooks, and the timer all belong to this thread and are released below.
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut message = MSG::default();
        // Makes the message queue, so posts work from now on.
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        show_forgotten();
        ready.send(GetCurrentThreadId()).ok();
        let mut watch = Watch {
            handler,
            expected,
            hooks: Vec::new(),
            shown: Vec::new(),
            taken_at: Cell::new(None),
            timer: 0,
            timer_ms: 0,
        };
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            match message.message {
                MSG_FOLLOW => watch.follow(message.wParam.0 as u32),
                MSG_WINDOW_SHOWN => {
                    watch.window_shown(HWND(message.wParam.0 as *mut _), message.lParam.0 as u32)
                }
                WM_TIMER if message.hwnd.is_invalid() => {
                    watch.read_shown();
                    watch.set_timer();
                }
                _ => {
                    DispatchMessageW(&message);
                }
            }
        }
        for (_, hook) in &watch.hooks {
            let _ = UnhookWinEvent(*hook);
        }
        drop(watch);
        if com.is_ok() {
            CoUninitialize();
        }
    }
}

struct Watch {
    handler: Arc<dyn PasteHandler>,
    expected: Arc<Mutex<Known>>,
    hooks: Vec<(u32, HWINEVENTHOOK)>,
    /// Dialogs of Explorer that may be copy windows.
    shown: Vec<Shown>,
    /// The window taken over last, and Windows' clock then.
    taken_at: Cell<Option<(HWND, u32)>>,
    timer: usize,
    timer_ms: u32,
}

/// A new window that may be a copy window of Windows.
struct Shown {
    window: HWND,
    since: Instant,
    /// Windows announces the window of a long copy up to a second before it is on screen.
    on_screen: Option<Instant>,
    hidden: Option<Hidden>,
}

/// A window of Windows made fully transparent; dropping this shows it as before.
struct Hidden {
    window: usize,
    state: Arc<AtomicU8>,
}

const UNDECIDED: u8 = 0;
/// CopyHare took the copy: hidden until the window has closed.
const OURS: u8 = 1;
const SHOWN_AGAIN: u8 = 2;

impl Hidden {
    /// Nothing when Windows refuses, or when the window has a transparency of its own.
    fn new(window: HWND) -> Option<Self> {
        // SAFETY: changes only how the window is drawn.
        unsafe {
            let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
            // Explorer uses one window for all its copies, and it can still be marked from an earlier time.
            if style & WS_EX_LAYERED.0 as isize != 0 && !can_hide(transparency(window)) {
                return None;
            }
            SetWindowLongPtrW(window, GWL_EXSTYLE, style | WS_EX_LAYERED.0 as isize);
            let hidden = Self {
                window: window.0 as usize,
                state: Arc::new(AtomicU8::new(UNDECIDED)),
            };
            SetLayeredWindowAttributes(window, COLORREF(0), 0, LWA_ALPHA).ok()?;
            hidden.show_in_time();
            Some(hidden)
        }
    }

    /// Shows the window when nothing is decided in time. On its own thread, because the watch can be held up
    /// by a program that does not answer.
    fn show_in_time(&self) {
        let (window, state) = (self.window, Arc::clone(&self.state));
        thread::spawn(move || {
            let since = Instant::now();
            while !is_on_screen(HWND(window as *mut _)) {
                if state.load(Ordering::SeqCst) != UNDECIDED
                    || since.elapsed() > READ_DRIVE_WINDOW_WITHIN
                {
                    break;
                }
                thread::sleep(Duration::from_millis(u64::from(HIDDEN_TICK_MS)));
            }
            thread::sleep(HIDDEN_AT_MOST);
            if state
                .compare_exchange(UNDECIDED, SHOWN_AGAIN, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                show_again(window);
            }
        });
    }

    fn is_undecided(&self) -> bool {
        self.state.load(Ordering::SeqCst) == UNDECIDED
    }

    fn keep(&self) {
        self.state
            .compare_exchange(UNDECIDED, OURS, Ordering::SeqCst, Ordering::SeqCst)
            .ok();
    }
}

impl Drop for Hidden {
    fn drop(&mut self) {
        if self.state.swap(SHOWN_AGAIN, Ordering::SeqCst) != SHOWN_AGAIN {
            show_again(self.window);
        }
    }
}

/// The color key, the opacity, and which of them count; nothing when the window has none.
fn transparency(window: HWND) -> Option<(u32, u8, u32)> {
    let (mut key, mut alpha, mut used) = (COLORREF(0), 0, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    // SAFETY: writes the three values.
    unsafe {
        GetLayeredWindowAttributes(window, Some(&mut key), Some(&mut alpha), Some(&mut used))
    }
    .ok()?;
    Some((key.0, alpha, used.0))
}

/// Whether a window with this transparency looks like one without: all of it is drawn, or CopyHare hid it.
fn can_hide(transparency: Option<(u32, u8, u32)>) -> bool {
    matches!(transparency, Some((_, 0 | 255, used)) if used == LWA_ALPHA.0)
}

/// A CopyHare that was ended while it hid the window left it invisible for every later copy of Windows.
fn show_forgotten() {
    let class = HSTRING::from(DRIVE_COPY_WINDOW);
    let mut last = None;
    // SAFETY: only looks for windows.
    while let Ok(window) = unsafe { FindWindowExW(None, last, &class, PCWSTR::null()) } {
        if matches!(transparency(window), Some((_, 0, used)) if used == LWA_ALPHA.0) {
            show_again(window.0 as usize);
        }
        last = Some(window);
    }
}

fn show_again(window: usize) {
    let window = HWND(window as *mut _);
    // SAFETY: changes only how the window is drawn; a window that is gone is ignored.
    unsafe {
        SetLayeredWindowAttributes(window, COLORREF(0), 255, LWA_ALPHA).ok();
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
        SetWindowLongPtrW(window, GWL_EXSTYLE, style & !(WS_EX_LAYERED.0 as isize));
    }
}

fn is_on_screen(window: HWND) -> bool {
    // SAFETY: checks a handle.
    unsafe { IsWindowVisible(window) }.as_bool()
}

impl Watch {
    fn follow(&mut self, process: u32) {
        if !self.hooks.iter().any(|(p, _)| *p == process) {
            self.hooks
                .push((process, hook(EVENT_OBJECT_SHOW, process, on_shown)));
        }
    }

    /// Runs only while a window is being read.
    fn set_timer(&mut self) {
        let wanted = if self.is_hiding() {
            HIDDEN_TICK_MS
        } else if self.shown.is_empty() {
            0
        } else {
            TICK_MS
        };
        if wanted == self.timer_ms {
            return;
        }
        self.timer_ms = wanted;
        // SAFETY: a timer of this thread, without a callback.
        unsafe {
            if self.timer != 0 {
                KillTimer(None, self.timer).ok();
                self.timer = 0;
            }
            if wanted != 0 {
                self.timer = SetTimer(None, 0, wanted, None);
            }
        }
    }

    fn is_hiding(&self) -> bool {
        self.shown
            .iter()
            .any(|shown| shown.hidden.as_ref().is_some_and(Hidden::is_undecided))
    }

    fn window_shown(&mut self, window: HWND, time: u32) {
        // Windows announces a window several times, and the news can wait while another program is asked.
        if self
            .taken_at
            .get()
            .is_some_and(|(taken, at)| taken == window && at.wrapping_sub(time) < u32::MAX / 2)
        {
            return;
        }
        // Windows opens its window before CopyHare can know whose copy it is. When it is most likely ours, it
        // stays invisible until that is known.
        let likely = class_of(window) == DRIVE_COPY_WINDOW && self.expected().is_some();
        // Explorer uses the same window for the next copy.
        self.shown.retain(|shown| shown.window != window);
        self.shown.push(Shown {
            window,
            since: Instant::now(),
            on_screen: None,
            hidden: likely.then(|| Hidden::new(window)).flatten(),
        });
        self.read_shown();
        self.set_timer();
    }

    /// The copied files and the folder that a paste most likely goes to, and when that folder was last seen in front.
    fn expected(&self) -> Option<(ClipboardFiles, String, Instant)> {
        let mut known = self.expected.lock().unwrap_or_else(PoisonError::into_inner);
        let expected = known
            .expected
            .as_mut()
            .filter(|expected| expected.seen.elapsed() < PASTE_AFTER_LOOK)?;
        let version = clipboard_version();
        if expected.copied.0 != version {
            // Copied since then, while Explorer did not answer the watch for Ctrl+V.
            let files = clipboard::read_file_list().ok()?;
            let can_paste =
                |path: &String| self.handler.can_paste(path, &expected.folder, files.cut);
            let ours = !files.paths.is_empty() && files.paths.iter().all(can_paste);
            expected.copied = (version, ours.then_some(files));
        }
        let files = expected.copied.1.clone()?;
        Some((files, expected.folder.clone(), expected.seen))
    }

    /// Tells by the copied files that came into the expected folder since it was last seen whether the open copy
    /// window belongs to their paste. During a big copy to a slow stick the window itself gives no answer.
    fn arrival(&self) -> Arrival {
        // Files that were cut can also be dragged, which copies them, and only the window says which it is.
        let usable = |(files, folder, _): &(ClipboardFiles, String, Instant)| {
            // In their own folder the originals would look like files that have come.
            !files.cut && !files.paths.iter().any(|path| is_in(path, folder))
        };
        let Some((files, folder, seen)) = self.expected().filter(usable) else {
            return Arrival::AskWindow;
        };
        let known = self.expected.lock().unwrap_or_else(PoisonError::into_inner);
        if known.has_taken(&files.paths, &folder) {
            // CopyHare may be writing these very files.
            return Arrival::AskWindow;
        }
        drop(known);
        let Some(since) = SystemTime::now().checked_sub(seen.elapsed() + BEFORE_LAST_LOOK) else {
            return Arrival::AskWindow;
        };
        // Reads only the folder: the file being written may not answer either.
        let Ok(entries) = std::fs::read_dir(&folder) else {
            return Arrival::AskWindow;
        };
        let there = entries.flatten().map(|entry| {
            let made = entry.metadata().and_then(|meta| meta.created());
            (
                entry.file_name().to_string_lossy().into_owned(),
                made.is_ok_and(|made| made >= since),
            )
        });
        match all_new(&files.paths, there) {
            None => Arrival::NotYet,
            // Windows asks about the older one, and its question can be read.
            Some(false) => Arrival::AskWindow,
            Some(true) => Arrival::Paste(PasteRequest {
                route: PasteRoute::OnThisPc {
                    sources: files.paths,
                    target: folder,
                },
                cut: false,
                started_by_windows: true,
                asked: false,
            }),
        }
    }

    /// Reads new Explorer dialogs until they name their target, and takes over the ones that copy to a
    /// ready device.
    fn read_shown(&mut self) {
        for mut shown in std::mem::take(&mut self.shown) {
            let Shown { window, since, .. } = shown;
            // SAFETY: checks a handle.
            let gone = !unsafe { IsWindow(Some(window)) }.as_bool();
            if class_of(window) == DRIVE_COPY_WINDOW {
                if shown.on_screen.is_none() && is_on_screen(window) {
                    shown.on_screen = Some(Instant::now());
                }
                if !gone && shown.on_screen.is_none() && since.elapsed() <= READ_DRIVE_WINDOW_WITHIN
                {
                    // Read too early, it would look empty to CopyHare from then on.
                    self.shown.push(shown);
                    continue;
                }
                if !gone
                    && since.elapsed() <= READ_DRIVE_WINDOW_WITHIN
                    && !self.take_over_drive_copy(&mut shown)
                {
                    self.shown.push(shown);
                }
                continue;
            }
            if gone || since.elapsed() > READ_WINDOW_WITHIN {
                continue;
            }
            match read_copy_window(window) {
                Some(copy) => self.take_over(window, &copy),
                None => self.shown.push(shown),
            }
        }
    }

    fn take_over(&self, window: HWND, copy: &CopyWindow) {
        let Some(request) = self.request_of(copy) else {
            return;
        };
        if !ask(&self.handler, &request, ANSWER_WITHIN) {
            return;
        }
        // SAFETY: the same message its Cancel button sends.
        let sent = unsafe {
            PostMessageW(
                Some(window),
                WM_COMMAND,
                WPARAM(IDCANCEL.0 as usize),
                LPARAM(0),
            )
        };
        if sent.is_ok() {
            self.start_when_closed(window, None, request);
        }
    }

    /// A copy between two drives; true when it is decided, false when the window must be read again.
    fn take_over_drive_copy(&self, shown: &mut Shown) -> bool {
        let (window, since) = (shown.window, shown.since);
        match self.arrival() {
            Arrival::Paste(request) => {
                // SAFETY: closes the window as its X does, which ends the copy.
                let close =
                    || unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                if ask(&self.handler, &request, ANSWER_WITHIN) && close().is_ok() {
                    if let Some(hidden) = &shown.hidden {
                        hidden.keep();
                    }
                    self.start_when_closed(window, shown.hidden.take(), request);
                }
                return true;
            }
            Arrival::NotYet if since.elapsed() < FIRST_FILE_WITHIN => return false,
            Arrival::NotYet | Arrival::AskWindow => {}
        }
        let Some(copy) = DriveCopy::read(window) else {
            return false;
        };
        let is_new = |within: Duration| {
            let started = SystemTime::now()
                .checked_sub(since.elapsed() + within)
                .unwrap_or(SystemTime::UNIX_EPOCH);
            move |path: &str| {
                let meta = std::fs::symlink_metadata(path).ok()?;
                Some(meta.created().is_ok_and(|made| made >= started))
            }
        };
        // Explorer may not answer for as long as Windows writes to a slow stick, so first what is known already.
        // A question can be about other files, and Windows waits for its answer: then Explorer is asked.
        let expected = self.expected().filter(|_| copy.question.is_none());
        let known = expected.and_then(|(files, folder, _)| {
            let lists = vec![files.paths];
            let folders = std::slice::from_ref(&folder);
            let just_now = is_new(JUST_BEFORE_WINDOW);
            let (index, target) = drive_paste(&copy, &lists, folders, shown_name, just_now)?;
            Some((lists, files.cut, index, target))
        });
        let ask_explorer = copy.question.is_some()
            || shown
                .on_screen
                .is_some_and(|at| at.elapsed() >= ASK_EXPLORER_AFTER);
        let asked = || {
            let files = clipboard::read_file_list().unwrap_or_default();
            let tabs = open_tabs();
            let mut lists = vec![files.paths];
            lists.extend(tabs.iter().map(ExplorerTab::selected_files));
            let mut folders: Vec<String> = tabs.iter().filter_map(ExplorerTab::pc_folder).collect();
            folders.extend(desktop());
            let lately = is_new(STARTED_BEFORE_WINDOW);
            let (index, target) = drive_paste(&copy, &lists, &folders, shown_name, lately)?;
            Some((lists, files.cut, index, target))
        };
        let found = known.or_else(|| ask_explorer.then(asked).flatten());
        let Some((mut lists, files_cut, index, target)) = found else {
            return false;
        };
        let title = copy.title.to_lowercase();
        let cut = index == 0 && files_cut && !title.starts_with("copying");
        if !cut && title.starts_with("moving") {
            // Dropped with Shift held: only Windows knows that in every language.
            return true;
        }
        let sources = lists.swap_remove(index);
        let maybe_moves = moves_perhaps(index == 0, cut, &title);
        let can_paste = |source: &String| self.handler.can_paste(source, &target, maybe_moves);
        if !sources.iter().all(can_paste) {
            return true;
        }
        let request = PasteRequest {
            route: PasteRoute::OnThisPc { sources, target },
            cut,
            started_by_windows: true,
            asked: copy.question.is_some(),
        };
        if ask(&self.handler, &request, ANSWER_WITHIN) && copy.cancel(window) {
            if let Some(hidden) = &shown.hidden {
                hidden.keep();
            }
            self.start_when_closed(window, shown.hidden.take(), request);
        }
        true
    }

    fn start_when_closed(&self, window: HWND, hidden: Option<Hidden>, request: PasteRequest) {
        tracing::info!(
            files = request.count(),
            cut = request.cut,
            "Windows copy taken over"
        );
        // SAFETY: reads the clock that window events use too.
        self.taken_at.set(Some((window, unsafe { GetTickCount() })));
        self.expected
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take(&request);
        let handler = Arc::clone(&self.handler);
        let window = window.0 as usize;
        // Two programs must not write the same files, so CopyHare waits until Windows has ended.
        thread::spawn(move || {
            // Explorer keeps the window of PC copies for the next one and only hides it.
            let is_open = || is_on_screen(HWND(window as *mut _));
            let closed = closes_within(CLOSE_UNSEEN, is_open);
            // Explorer uses the window again, so it must not stay invisible.
            drop(hidden);
            let closed = closed || closes_within(CLOSE_WITHIN, is_open);
            if !closed {
                tracing::warn!("The Windows copy window stayed open; left to Windows");
                return;
            }
            let mut request = request;
            // A cut may have moved some of them already; files on a device are checked at the start.
            if let PasteRoute::ToDevice { sources, .. } | PasteRoute::OnThisPc { sources, .. } =
                &mut request.route
            {
                sources.retain(|path| std::fs::symlink_metadata(path).is_ok());
            }
            if request.count() > 0 {
                handler.start(request);
            }
        });
    }

    fn request_of(&self, copy: &CopyWindow) -> Option<PasteRequest> {
        let tabs = open_tabs();
        if let Some(target) = pc_target(&copy.target) {
            return self.request_from(copy, target, &tabs);
        }
        let (folder, item) = tabs
            .iter()
            .filter_map(ExplorerTab::device_folder)
            .find_map(|folder| {
                let item = copied_item(&copy.target, &folder.display_path(), &copy.heading)?;
                Some((folder, item.to_string()))
            })?;
        if !self.handler.is_ready(&folder.serial) {
            return None;
        }
        let files = clipboard::read_file_list().unwrap_or_default();
        let mut lists = vec![files.paths];
        lists.extend(tabs.iter().map(ExplorerTab::selected_files));
        let index = sources_with(&item, &lists)?;
        // A drag of files that were cut earlier is still a copy, and its window says so.
        let cut = index == 0 && files.cut && !copy.title.to_lowercase().starts_with("copying");
        Some(request(&folder, lists.swap_remove(index), cut, true))
    }

    /// A copy window that writes to a PC folder: ours when its item is among a ready device's files.
    fn request_from(
        &self,
        copy: &CopyWindow,
        target: &str,
        tabs: &[ExplorerTab],
    ) -> Option<PasteRequest> {
        let copied = read_device_files().ok().flatten();
        let from_clipboard = copied.is_some();
        let mut found: Vec<DeviceFiles> = copied
            .into_iter()
            .chain(tabs.iter().filter_map(ExplorerTab::selected_device_files))
            .collect();
        let lists: Vec<Vec<String>> = found.iter().map(full_paths).collect();
        let index = sources_with(item_in_heading(&copy.heading)?, &lists)?;
        let mut files = found.swap_remove(index);
        if !self.handler.is_ready(&files.serial) {
            return None;
        }
        files.cut &=
            from_clipboard && index == 0 && !copy.title.to_lowercase().starts_with("copying");
        Some(request_from_device(files, target.to_string(), true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_POPUP,
    };
    use windows::core::w;

    #[test]
    fn a_window_marked_from_an_earlier_time_is_hidden_again() {
        // SAFETY: a window of this test, never shown, and gone at the end.
        unsafe {
            let none = WINDOW_EX_STYLE(0);
            let window = CreateWindowExW(
                none,
                w!("Static"),
                None,
                WS_POPUP,
                0,
                0,
                9,
                9,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let alpha = || transparency(window).map(|(_, alpha, _)| alpha);
            for _ in 0..2 {
                let hidden = Hidden::new(window).expect("hidden");
                assert_eq!(alpha(), Some(0));
                drop(hidden);
                assert_eq!(alpha(), None);
            }
            // The mark stayed, the window is drawn whole.
            let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
            SetWindowLongPtrW(window, GWL_EXSTYLE, style | WS_EX_LAYERED.0 as isize);
            SetLayeredWindowAttributes(window, COLORREF(0), 255, LWA_ALPHA).unwrap();
            assert!(Hidden::new(window).is_some());
            // A window that is half transparent by itself stays as it is.
            SetWindowLongPtrW(window, GWL_EXSTYLE, style | WS_EX_LAYERED.0 as isize);
            SetLayeredWindowAttributes(window, COLORREF(0), 128, LWA_ALPHA).unwrap();
            assert!(Hidden::new(window).is_none());
            DestroyWindow(window).ok();
        }
    }
}
