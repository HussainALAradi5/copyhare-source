//! Asks Explorer which folder a window shows, on a thread of its own: while Windows writes to a slow stick,
//! Explorer may not answer for many seconds (copyhare-docs: core/integrations/windows/explorer-paste.md).

use super::explorer_folder::ExplorerFolder;
use super::explorer_folder::platform::open_tabs;
use crate::errors::{AppError, AppResult, codes};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

/// Explorer answers in under 100 ms, even on a busy PC, unless it hangs.
const ANSWER_WITHIN: Duration = Duration::from_millis(500);

pub(super) struct Question {
    pub(super) window: HWND,
    /// Explorer's path of a device folder that was read before, so it is not read again.
    pub(super) known: Option<String>,
    /// Whether the path of a PC folder matters now.
    pub(super) wants_pc_folder: bool,
}

pub(super) enum Shows {
    /// The device folder that was known already.
    Known,
    Device(String, ExplorerFolder),
    Pc(String),
    /// Something else, or a PC folder that nobody asked for.
    Other,
    /// Explorer is still opening the folder, or gives no answer at the moment.
    Unknown,
}

/// The window as a number, so the question can go to the other thread.
type Sent = (usize, Option<String>, bool);

pub(super) struct ExplorerAsker {
    questions: Sender<Sent>,
    answers: Receiver<Shows>,
    /// An answer is still on its way; it is too old by then and only tells that Explorer is back.
    late: bool,
}

impl ExplorerAsker {
    /// `answered_late` is called on the other thread when a late answer has come.
    pub(super) fn start(answered_late: impl Fn() + Send + 'static) -> AppResult<Self> {
        let (questions, asked) = mpsc::channel::<Sent>();
        let (answer, answers) = mpsc::channel();
        // Ends by itself when this is dropped; nobody waits for it, since Explorer may hang.
        thread::Builder::new()
            .name("explorer-asker".into())
            .spawn(move || {
                // SAFETY: COM belongs to this thread and is released below.
                let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                for (window, known, wants_pc_folder) in asked {
                    let since = Instant::now();
                    let shows = read(HWND(window as *mut _), known.as_deref(), wants_pc_folder);
                    if answer.send(shows).is_err() {
                        break;
                    }
                    // Somewhat early, so an answer right at the limit is not missed.
                    if since.elapsed() > ANSWER_WITHIN / 2 {
                        answered_late();
                    }
                }
                if com.is_ok() {
                    // SAFETY: as above.
                    unsafe { CoUninitialize() };
                }
            })
            .map_err(|e| AppError::new(codes::EXPLORER_WATCH_FAILED, e.to_string()))?;
        Ok(Self {
            questions,
            answers,
            late: false,
        })
    }

    pub(super) fn ask(&mut self, question: Question) -> Shows {
        if self.late && self.answers.try_recv().is_err() {
            return Shows::Unknown;
        }
        self.late = false;
        let sent = (
            question.window.0 as usize,
            question.known,
            question.wants_pc_folder,
        );
        if self.questions.send(sent).is_err() {
            return Shows::Unknown;
        }
        self.answers
            .recv_timeout(ANSWER_WITHIN)
            .unwrap_or_else(|_| {
                self.late = true;
                Shows::Unknown
            })
    }
}

fn read(window: HWND, known: Option<&str>, wants_pc_folder: bool) -> Shows {
    let tab = open_tabs()
        .into_iter()
        .find(|tab| tab.window == window && tab.is_in_front());
    let Some((tab, path)) = tab.and_then(|tab| tab.shell_path().map(|path| (tab, path))) else {
        return Shows::Unknown;
    };
    if known == Some(path.as_str()) {
        return Shows::Known;
    }
    match tab.device_folder() {
        Some(folder) => Shows::Device(path, folder),
        None if wants_pc_folder => tab.pc_folder().map_or(Shows::Other, Shows::Pc),
        None => Shows::Other,
    }
}
