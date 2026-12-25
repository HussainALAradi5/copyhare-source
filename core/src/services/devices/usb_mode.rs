//! Photo mode while a big copy runs, then the old mode back (copyhare-docs: core/services/devices/usb-mode.md).

use super::usb_watchers::UsbWatchers;
use crate::constants::transfers::{PHOTO_MODE_PER_JOB, PHOTO_MODE_SETTLE, PHOTO_MODE_WAIT};
use crate::enums::devices::connection::UsbMode;
use crate::errors::AppResult;
use crate::repositories::common::{Database, MetaRepository};
use crate::transports::adb::AdbRunner;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, RwLockWriteGuard};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// What the switch needs from a device; tests pass their own.
pub(super) trait UsbPort {
    fn usb_mode(&self, serial: &str) -> AppResult<Option<UsbMode>>;
    fn set_usb_mode(&self, serial: &str, mode: UsbMode) -> AppResult<()>;
    /// Keeps other commands off the connection while it breaks; `None` while one is running.
    fn hold_commands(&self) -> Option<RwLockWriteGuard<'_, ()>>;
    /// The device is about to be gone for a moment, until `until` at most; `None` when that is over.
    fn expect_gap(&self, serial: &str, until: Option<Instant>);
    /// From now on the device, in the mode `now`, starts its USB connection anew in the mode `before` when
    /// it hangs.
    fn watch(&self, serial: &str, now: UsbMode, before: UsbMode);
    fn is_watched(&self, serial: &str) -> bool;
    fn unwatch(&self, serial: &str);
}

/// How long the switch waits; shorter in tests.
#[derive(Clone, Copy)]
struct Times {
    wait: Duration,
    settle: Duration,
    look_again: Duration,
}

const TIMES: Times = Times {
    wait: PHOTO_MODE_WAIT,
    settle: PHOTO_MODE_SETTLE,
    look_again: Duration::from_millis(250),
};

/// How a switch ended.
#[derive(Debug, PartialEq, Eq)]
enum Switched {
    Done,
    /// The device answers, but in this mode.
    Refused(Option<UsbMode>),
    /// It did not come back in time.
    Gone,
}

pub(super) struct UsbModes {
    db: Arc<Database>,
    times: Times,
    /// One switch at a time.
    switching: Mutex<()>,
    /// Devices whose switch failed since CopyHare started.
    refused: Mutex<HashSet<String>>,
    switches: Mutex<HashMap<Uuid, u32>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn key_of(serial: &str) -> String {
    format!("usbModeBefore:{}", serial.to_lowercase())
}

impl UsbModes {
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            db,
            times: TIMES,
            switching: Mutex::default(),
            refused: Mutex::default(),
            switches: Mutex::default(),
        }
    }

    /// The mode to put back, when CopyHare changed it. A database that cannot answer means none.
    pub fn saved(&self, serial: &str) -> Option<UsbMode> {
        let word = MetaRepository::new(&self.db).get(&key_of(serial)).ok()??;
        UsbMode::parse(&word)
    }

    fn save(&self, serial: &str, mode: Option<UsbMode>) -> AppResult<()> {
        MetaRepository::new(&self.db).set(&key_of(serial), mode.map(UsbMode::word))
    }

    /// Switches to photo mode; true when the device is in it now. Every failure means "copy without it".
    pub fn enter(&self, port: &dyn UsbPort, serial: &str, job: Uuid) -> bool {
        if lock(&self.refused).contains(&serial.to_lowercase()) {
            return false;
        }
        let _one = lock(&self.switching);
        let before = match port.usb_mode(serial) {
            Ok(Some(UsbMode::Photo)) => {
                let before = self.saved(serial).unwrap_or(UsbMode::Photo);
                port.watch(serial, UsbMode::Photo, before);
                return true;
            }
            Ok(Some(mode @ (UsbMode::FileTransfer | UsbMode::NoData))) => mode,
            _ => return false,
        };
        let Some(_held) = self.hold(port) else {
            return false;
        };
        // A pulled cable and a user who changes the mode look the same: after a few times the device's
        // mode stays.
        {
            let mut switches = lock(&self.switches);
            let count = switches.entry(job).or_default();
            if *count >= PHOTO_MODE_PER_JOB {
                return false;
            }
            *count += 1;
        }
        // Saved first: whatever happens from here on, the mode can be put back.
        if let Err(error) = self.save(serial, Some(before)) {
            tracing::warn!(%error, "photo mode not used: the old mode could not be saved");
            return false;
        }
        let ended = self.switch(port, serial, UsbMode::Photo);
        tracing::info!(serial, ?before, ?ended, "switched to photo mode");
        if ended == Switched::Done {
            port.watch(serial, UsbMode::Photo, before);
            return true;
        }
        lock(&self.refused).insert(serial.to_lowercase());
        if matches!(ended, Switched::Refused(_)) {
            self.forget(serial);
        }
        false
    }

    /// Watches over the connection in the mode the device is in, once for all copies with it. `still_used`
    /// is asked when it is this call's turn.
    pub fn watch(&self, port: &dyn UsbPort, serial: &str, still_used: impl Fn() -> bool) {
        let _one = lock(&self.switching);
        if !still_used() || port.is_watched(serial) {
            return;
        }
        match port.usb_mode(serial) {
            Ok(Some(UsbMode::Photo)) => {
                let before = self.saved(serial).unwrap_or(UsbMode::Photo);
                port.watch(serial, UsbMode::Photo, before);
            }
            Ok(Some(mode @ (UsbMode::FileTransfer | UsbMode::NoData))) => {
                port.watch(serial, mode, mode);
            }
            _ => {}
        }
    }

    /// Puts the saved mode back, unless the device is in another mode than CopyHare's by now. `still_free`
    /// is asked when it is this call's turn. With `wait` off it does not look whether it worked; the saved
    /// mode then goes the next time. False when another command uses the device: try again later.
    pub fn leave(
        &self,
        port: &dyn UsbPort,
        serial: &str,
        wait: bool,
        still_free: impl Fn() -> bool,
    ) -> bool {
        let _one = lock(&self.switching);
        if !still_free() {
            return true;
        }
        port.unwatch(serial);
        let Some(before) = self.saved(serial) else {
            return true;
        };
        match port.usb_mode(serial) {
            Ok(Some(UsbMode::Photo)) => {}
            // The user or the device chose this one.
            Ok(Some(_)) => {
                self.forget(serial);
                return true;
            }
            _ => return true,
        }
        if !wait {
            port.set_usb_mode(serial, before).ok();
            return true;
        }
        let Some(_held) = self.hold(port) else {
            return false;
        };
        let ended = self.switch(port, serial, before);
        tracing::info!(serial, ?before, ?ended, "photo mode ended");
        match ended {
            Switched::Done => self.forget(serial),
            Switched::Refused(mode) if mode != Some(UsbMode::Photo) => self.forget(serial),
            _ => {}
        }
        true
    }

    /// Waits a moment for short commands to end; a long one, such as deleting a big folder, is not waited for.
    fn hold<'p>(&self, port: &'p dyn UsbPort) -> Option<RwLockWriteGuard<'p, ()>> {
        let until = Instant::now() + self.times.settle;
        loop {
            let held = port.hold_commands();
            if held.is_some() || Instant::now() >= until {
                return held;
            }
            std::thread::sleep(self.times.look_again);
        }
    }

    fn forget(&self, serial: &str) {
        if let Err(error) = self.save(serial, None) {
            tracing::warn!(%error, "the saved USB mode was not removed");
        }
    }

    /// Sets the mode and waits until the device is back in it. Its connection breaks for about 2 s, and the
    /// device may still answer just before.
    fn switch(&self, port: &dyn UsbPort, serial: &str, to: UsbMode) -> Switched {
        let started = Instant::now();
        port.expect_gap(serial, Some(started + self.times.wait));
        let mut was_gone = port.set_usb_mode(serial, to).is_err();
        let ended = loop {
            std::thread::sleep(self.times.look_again);
            let settled = started.elapsed() >= self.times.settle;
            match port.usb_mode(serial) {
                Ok(Some(mode)) if mode == to && (was_gone || settled) => break Switched::Done,
                Ok(mode) if settled => break Switched::Refused(mode),
                Ok(_) => {}
                Err(_) => was_gone = true,
            }
            if started.elapsed() >= self.times.wait {
                break Switched::Gone;
            }
        };
        port.expect_gap(serial, None);
        ended
    }
}

/// The real device: ADB, and the watch that must not take the gap for a pulled cable.
pub(super) struct AdbPort<'a, F: Fn(&str, Option<Instant>)> {
    pub runner: &'a Arc<AdbRunner>,
    pub watchers: &'a UsbWatchers,
    pub expect: F,
}

impl<F: Fn(&str, Option<Instant>)> UsbPort for AdbPort<'_, F> {
    fn usb_mode(&self, serial: &str) -> AppResult<Option<UsbMode>> {
        self.runner.usb_mode(serial)
    }
    fn set_usb_mode(&self, serial: &str, mode: UsbMode) -> AppResult<()> {
        self.runner.set_usb_mode(serial, mode)
    }
    fn hold_commands(&self) -> Option<RwLockWriteGuard<'_, ()>> {
        self.runner.hold_commands()
    }
    fn expect_gap(&self, serial: &str, until: Option<Instant>) {
        (self.expect)(serial, until);
    }
    fn watch(&self, serial: &str, now: UsbMode, before: UsbMode) {
        self.watchers.start(self.runner, serial, now, before);
    }
    fn is_watched(&self, serial: &str) -> bool {
        self.watchers.is_on(serial)
    }
    fn unwatch(&self, serial: &str) {
        self.watchers.stop(self.runner, serial);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::errors::{AppError, codes};
    use std::cell::{Cell, RefCell};
    use std::sync::RwLock;

    /// A made-up device that is gone for a few questions after each switch.
    struct Fake {
        mode: Cell<UsbMode>,
        /// Questions it leaves without an answer after a switch.
        gap: u32,
        left: Cell<u32>,
        obeys: bool,
        knows: bool,
        set: RefCell<Vec<UsbMode>>,
        expected: RefCell<Vec<bool>>,
        in_use: RwLock<()>,
        /// The modes `now` and `before` it is watched with.
        watched: Cell<Option<(UsbMode, UsbMode)>>,
    }

    impl Fake {
        fn new(mode: UsbMode) -> Self {
            Self {
                mode: Cell::new(mode),
                gap: 2,
                left: Cell::new(0),
                obeys: true,
                knows: true,
                set: RefCell::default(),
                expected: RefCell::default(),
                in_use: RwLock::default(),
                watched: Cell::new(None),
            }
        }
    }

    impl UsbPort for Fake {
        fn usb_mode(&self, _: &str) -> AppResult<Option<UsbMode>> {
            if self.left.get() > 0 {
                self.left.set(self.left.get() - 1);
                return Err(AppError::new(codes::DEVICE_NOT_FOUND, "gone"));
            }
            Ok(self.knows.then(|| self.mode.get()))
        }
        fn set_usb_mode(&self, _: &str, mode: UsbMode) -> AppResult<()> {
            self.set.borrow_mut().push(mode);
            if self.obeys {
                self.mode.set(mode);
                self.left.set(self.gap);
            }
            Ok(())
        }
        fn hold_commands(&self) -> Option<RwLockWriteGuard<'_, ()>> {
            self.in_use.try_write().ok()
        }
        fn expect_gap(&self, _: &str, until: Option<Instant>) {
            self.expected.borrow_mut().push(until.is_some());
        }
        fn watch(&self, _: &str, now: UsbMode, before: UsbMode) {
            self.watched.set(Some((now, before)));
        }
        fn is_watched(&self, _: &str) -> bool {
            self.watched.get().is_some()
        }
        fn unwatch(&self, _: &str) {
            self.watched.set(None);
        }
    }

    fn modes() -> UsbModes {
        let mut modes = UsbModes::new(Arc::new(Database::open_in_memory().unwrap()));
        modes.times = Times {
            wait: Duration::from_millis(120),
            settle: Duration::from_millis(40),
            look_again: Duration::from_millis(2),
        };
        modes
    }

    const THOR: &str = "SERIAL01";

    #[test]
    fn switches_and_puts_the_mode_back() {
        for before in [UsbMode::FileTransfer, UsbMode::NoData] {
            let (modes, device) = (modes(), Fake::new(before));
            assert!(modes.enter(&device, THOR, Uuid::now_v7()));
            assert_eq!(device.mode.get(), UsbMode::Photo);
            assert_eq!(modes.saved("serial01"), Some(before), "case of the serial");
            assert_eq!(device.watched.get(), Some((UsbMode::Photo, before)));
            modes.leave(&device, THOR, true, || false);
            assert!(device.watched.get().is_some(), "still in use");
            modes.leave(&device, THOR, true, || true);
            assert_eq!(device.mode.get(), before);
            assert_eq!(device.watched.get(), None);
            assert_eq!(modes.saved(THOR), None);
            assert_eq!(*device.expected.borrow(), [true, false, true, false]);
        }
    }

    #[test]
    fn other_modes_and_devices_that_do_not_know_are_left_alone() {
        let modes = modes();
        let photo = Fake::new(UsbMode::Photo);
        assert!(modes.enter(&photo, THOR, Uuid::now_v7()));
        assert!(!modes.enter(&Fake::new(UsbMode::Other), THOR, Uuid::now_v7()));
        let old = Fake {
            knows: false,
            ..Fake::new(UsbMode::FileTransfer)
        };
        assert!(!modes.enter(&old, THOR, Uuid::now_v7()));
        assert!(photo.set.borrow().is_empty() && old.set.borrow().is_empty());
        assert_eq!(modes.saved(THOR), None, "nothing to put back");
        assert_eq!(photo.watched.get(), Some((UsbMode::Photo, UsbMode::Photo)));
        assert_eq!(old.watched.get(), None);
        modes.leave(&photo, THOR, true, || true);
        assert_eq!(photo.watched.get(), None);
    }

    #[test]
    fn a_copy_without_photo_mode_is_watched_too() {
        let modes = modes();
        for mode in [UsbMode::FileTransfer, UsbMode::NoData, UsbMode::Photo] {
            let device = Fake::new(mode);
            modes.watch(&device, THOR, || false);
            assert_eq!(device.watched.get(), None, "the copy has ended");
            modes.watch(&device, THOR, || true);
            assert_eq!(device.watched.get(), Some((mode, mode)));
            modes.leave(&device, THOR, true, || false);
            assert!(device.watched.get().is_some(), "another copy runs");
            modes.leave(&device, THOR, true, || true);
            assert_eq!(device.watched.get(), None);
            assert!(device.set.borrow().is_empty(), "the mode stays");
        }
        let other = Fake::new(UsbMode::Other);
        modes.watch(&other, THOR, || true);
        assert_eq!(other.watched.get(), None);
    }

    #[test]
    fn photo_mode_takes_over_the_watch_and_a_small_copy_keeps_it() {
        let (modes, device) = (modes(), Fake::new(UsbMode::FileTransfer));
        modes.watch(&device, THOR, || true);
        assert!(modes.enter(&device, THOR, Uuid::now_v7()));
        let photo = Some((UsbMode::Photo, UsbMode::FileTransfer));
        assert_eq!(device.watched.get(), photo);
        modes.watch(&device, THOR, || true);
        assert_eq!(device.watched.get(), photo);
        // The script ended and the job has not switched again: the saved mode still comes back.
        device.watched.set(None);
        device.left.set(0);
        modes.watch(&device, THOR, || true);
        assert_eq!(device.watched.get(), photo);
    }

    #[test]
    fn a_device_that_does_not_switch_is_asked_once() {
        let modes = modes();
        let stubborn = Fake {
            obeys: false,
            ..Fake::new(UsbMode::FileTransfer)
        };
        assert!(!modes.enter(&stubborn, THOR, Uuid::now_v7()));
        assert!(!modes.enter(&stubborn, THOR, Uuid::now_v7()));
        assert_eq!(stubborn.set.borrow().len(), 1);
        assert_eq!(modes.saved(THOR), None);
    }

    #[test]
    fn a_device_that_stays_away_keeps_its_saved_mode() {
        let modes = modes();
        let lost = Fake {
            gap: u32::MAX,
            ..Fake::new(UsbMode::FileTransfer)
        };
        assert!(!modes.enter(&lost, THOR, Uuid::now_v7()));
        assert_eq!(modes.saved(THOR), Some(UsbMode::FileTransfer));
        assert_eq!(lost.expected.borrow().last(), Some(&false));
        // Back again, still in photo mode.
        lost.left.set(0);
        let back = Fake::new(UsbMode::Photo);
        modes.leave(&back, THOR, true, || true);
        assert_eq!(back.mode.get(), UsbMode::FileTransfer);
        assert_eq!(modes.saved(THOR), None);
    }

    #[test]
    fn a_running_command_is_never_cut_off() {
        let (modes, device) = (modes(), Fake::new(UsbMode::FileTransfer));
        let deleting = device.in_use.read().unwrap();
        assert!(!modes.enter(&device, THOR, Uuid::now_v7()));
        assert!(device.set.borrow().is_empty());
        drop(deleting);
        assert!(
            modes.enter(&device, THOR, Uuid::now_v7()),
            "not refused for good"
        );
        let deleting = device.in_use.read().unwrap();
        assert!(
            !modes.leave(&device, THOR, true, || true),
            "asks to come again"
        );
        assert_eq!(device.mode.get(), UsbMode::Photo);
        drop(deleting);
        assert!(modes.leave(&device, THOR, true, || true));
        assert_eq!(device.mode.get(), UsbMode::FileTransfer);
    }

    #[test]
    fn a_crash_after_saving_loses_nothing() {
        let modes = modes();
        // Saved, and ended before the switch: the device is still in its own mode.
        modes.save(THOR, Some(UsbMode::NoData)).unwrap();
        let device = Fake::new(UsbMode::NoData);
        modes.leave(&device, THOR, true, || true);
        assert!(device.set.borrow().is_empty());
        assert_eq!(modes.saved(THOR), None);
    }

    #[test]
    fn a_mode_chosen_meanwhile_wins() {
        let (modes, device) = (modes(), Fake::new(UsbMode::FileTransfer));
        assert!(modes.enter(&device, THOR, Uuid::now_v7()));
        device.mode.set(UsbMode::Other);
        modes.leave(&device, THOR, true, || true);
        assert_eq!(device.mode.get(), UsbMode::Other);
        assert_eq!(modes.saved(THOR), None);
    }

    #[test]
    fn a_job_does_not_fight_the_user_for_ever() {
        let (modes, device, job) = (modes(), Fake::new(UsbMode::FileTransfer), Uuid::now_v7());
        for _ in 0..PHOTO_MODE_PER_JOB {
            assert!(modes.enter(&device, THOR, job));
            device.mode.set(UsbMode::FileTransfer);
        }
        assert!(!modes.enter(&device, THOR, job));
        assert!(
            modes.enter(&device, THOR, Uuid::now_v7()),
            "another job may"
        );
    }

    #[test]
    fn waits_for_a_job_that_started_and_the_app_that_ends_does_not_wait() {
        let (modes, device) = (modes(), Fake::new(UsbMode::FileTransfer));
        assert!(modes.enter(&device, THOR, Uuid::now_v7()));
        modes.leave(&device, THOR, true, || false);
        assert_eq!(device.mode.get(), UsbMode::Photo);
        modes.leave(&device, THOR, false, || true);
        assert_eq!(device.mode.get(), UsbMode::FileTransfer);
        // The next start finds it done and forgets it.
        device.left.set(0);
        modes.leave(&device, THOR, true, || true);
        assert_eq!(modes.saved(THOR), None);
    }
}
