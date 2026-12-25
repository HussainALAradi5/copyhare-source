//! Gives the scripts that watch over a device's USB connection their signs of life
//! (copyhare-docs: core/services/devices/usb-mode.md#watcher).

use crate::constants::transfers::USB_WATCHER_BEAT;
use crate::enums::devices::connection::UsbMode;
use crate::errors::AppResult;
use crate::transports::adb::AdbRunner;
use std::collections::HashMap;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use uuid::Uuid;

/// The thread that gives one device its signs of life; dropping `_stop` ends it.
struct Beats {
    _stop: Sender<()>,
    thread: JoinHandle<()>,
}

/// The watched devices.
#[derive(Default)]
pub(super) struct UsbWatchers {
    on: Mutex<HashMap<String, Beats>>,
}

impl UsbWatchers {
    fn on(&self) -> MutexGuard<'_, HashMap<String, Beats>> {
        self.on.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether the script on the device still gets its signs of life; false once it has ended by itself.
    pub fn is_on(&self, serial: &str) -> bool {
        (self.on().get(&serial.to_lowercase())).is_some_and(|beats| !beats.thread.is_finished())
    }

    /// Watches over the device, which is in the mode `now`, until `stop`. When it cannot, the copy goes on without.
    pub fn start(&self, runner: &Arc<AdbRunner>, serial: &str, now: UsbMode, before: UsbMode) {
        let token = Uuid::now_v7().simple().to_string();
        if let Err(error) = runner.start_usb_watcher(serial, &token, now, before) {
            tracing::warn!(%error, "nothing watches over the USB connection of the device");
            // It may have started without the answer arriving, and nobody would give it signs.
            runner.stop_usb_watcher(serial).ok();
            return;
        }
        let (sender, stopped) = channel();
        let key = serial.to_lowercase();
        let (runner, serial) = (Arc::clone(runner), serial.to_string());
        let thread = std::thread::spawn(move || {
            let wait = || stopped.recv_timeout(USB_WATCHER_BEAT) == Err(RecvTimeoutError::Timeout);
            if !give_beats(wait, |n| runner.beat_usb_watcher(&serial, &token, n)) {
                tracing::info!(serial, "the device started its USB connection anew");
            }
        });
        self.on().insert(
            key,
            Beats {
                _stop: sender,
                thread,
            },
        );
    }

    pub fn stop(&self, runner: &AdbRunner, serial: &str) {
        if self.on().remove(&serial.to_lowercase()).is_some()
            && let Err(error) = runner.stop_usb_watcher(serial)
        {
            tracing::info!(%error, "the watcher on the device ends by itself");
        }
    }
}

/// One sign after each `wait`, until that says no: true. False when the script has ended before. A device
/// that does not answer is asked again: that is what the script is for.
fn give_beats(wait: impl Fn() -> bool, beat: impl Fn(u64) -> AppResult<bool>) -> bool {
    let mut count = 0;
    while wait() {
        count += 1;
        if matches!(beat(count), Ok(false)) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constants::transfers::{
        SILENT_AFTER, SILENT_ANSWER_TIME, SILENT_ASK_AGAIN, SILENT_QUESTIONS,
        USB_WATCHER_MISSED_BEATS,
    };
    use crate::errors::{AppError, codes};
    use std::cell::{Cell, RefCell};

    #[test]
    fn beats_go_on_until_stopped_or_until_the_script_has_ended() {
        let left = Cell::new(4);
        let wait = || left.replace(left.get() - 1) > 0;
        let seen = RefCell::new(Vec::new());
        assert!(give_beats(wait, |n| {
            seen.borrow_mut().push(n);
            match n {
                2 => Err(AppError::new(codes::DEVICE_NOT_FOUND, "gone")),
                _ => Ok(true),
            }
        }));
        assert_eq!(*seen.borrow(), [1, 2, 3, 4], "an error does not end it");
        assert!(!give_beats(|| true, |n| Ok(n < 3)));
    }

    #[test]
    fn the_job_waits_before_the_connection_starts_anew() {
        let silent = USB_WATCHER_BEAT * USB_WATCHER_MISSED_BEATS;
        let noticed = SILENT_AFTER + (SILENT_ANSWER_TIME + SILENT_ASK_AGAIN) * SILENT_QUESTIONS;
        assert!(silent > noticed, "{silent:?} {noticed:?}");
    }
}
