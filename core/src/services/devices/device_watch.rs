//! The rules of the device watch, apart from any I/O: what ADB, USB, and the drives report becomes
//! one device list (copyhare-docs: core/services/devices/devices.md#watchdevices, device states).

use crate::constants::devices::{DEVICE_GONE_AFTER_POLLS, DRIVE_SERIAL_PREFIX};
use crate::enums::devices::connection::{DeviceKind, DeviceState, LinkSpeed};
use crate::errors::codes;
use crate::integrations::windows::{AdbInterface, UsbAndroid};
use crate::models::devices::{Device, StorageRoot};
use crate::transports::adb::AdbDeviceLine;
use crate::transports::disk::DriveInfo;
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use uuid::Uuid;

/// One device as seen in this poll, before it is matched with the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Observed {
    pub serial: String,
    pub kind: DeviceKind,
    pub state: DeviceState,
    pub problem: Option<&'static str>,
    pub model: String,
    pub brand: String,
    /// Known at once for drives; read later for Android devices.
    pub storage_roots: Option<Vec<StorageRoot>>,
}

/// Merges the three sources by serial. `adb` is `None` when ADB cannot be used; `adb_problem` says why.
pub fn observe(
    adb: Option<&[AdbDeviceLine]>,
    adb_problem: Option<&'static str>,
    usb: &[UsbAndroid],
    drives: &[DriveInfo],
    is_emulator: &dyn Fn(&str) -> bool,
) -> Vec<Observed> {
    let mut seen = Vec::new();
    for line in adb.unwrap_or_default() {
        let emulator = is_emulator(&line.serial);
        // Wireless ADB comes in phase 16; until then only emulators may have host:port serials.
        if line.serial.contains(':') && !emulator {
            continue;
        }
        let (state, problem) = match line.state.as_str() {
            "device" => (DeviceState::Connected, None),
            "unauthorized" => (DeviceState::Unauthorized, Some(codes::DEVICE_UNAUTHORIZED)),
            _ => (DeviceState::Offline, None),
        };
        seen.push(Observed {
            serial: line.serial.clone(),
            kind: if emulator {
                DeviceKind::Emulator
            } else {
                DeviceKind::AndroidDevice
            },
            state,
            problem,
            model: line.model.as_deref().unwrap_or_default().replace('_', " "),
            brand: String::new(),
            storage_roots: None,
        });
    }
    for device in usb {
        if seen
            .iter()
            .any(|s| s.serial.eq_ignore_ascii_case(&device.serial))
        {
            continue;
        }
        let (kind, state, problem) = match (adb.is_some(), device.adb) {
            (false, AdbInterface::Ready) => (
                DeviceKind::AndroidDevice,
                DeviceState::NeedsSetup,
                adb_problem,
            ),
            (_, AdbInterface::DriverMissing) => (
                DeviceKind::MtpOnly,
                DeviceState::NeedsSetup,
                Some(codes::DEVICE_DRIVER_MISSING),
            ),
            (_, AdbInterface::Missing) => (
                DeviceKind::MtpOnly,
                DeviceState::NeedsSetup,
                Some(codes::DEVICE_NEEDS_SETUP),
            ),
            // USB debugging is on but ADB has not listed it yet: it shows up on the next poll.
            (true, AdbInterface::Ready) => (DeviceKind::AndroidDevice, DeviceState::Offline, None),
        };
        seen.push(Observed {
            serial: device.serial.to_lowercase(),
            kind,
            state,
            problem,
            model: device.name.clone().unwrap_or_default(),
            brand: String::new(),
            storage_roots: None,
        });
    }
    for drive in drives {
        seen.push(Observed {
            serial: format!("{DRIVE_SERIAL_PREFIX}{}", drive.volume_serial),
            kind: drive.kind,
            state: DeviceState::Connected,
            problem: None,
            model: drive_name(drive),
            brand: String::new(),
            storage_roots: Some(vec![drive_root(drive)]),
        });
    }
    seen
}

/// "Data (D:)" like Explorer, with a plain name when the drive has no label.
pub fn drive_name(drive: &DriveInfo) -> String {
    let letter = drive.root.trim_end_matches('\\');
    let label = if drive.label.trim().is_empty() {
        match drive.kind {
            DeviceKind::RemovableDrive => "USB drive",
            _ => "Local disk",
        }
    } else {
        drive.label.trim()
    };
    format!("{label} ({letter})")
}

pub fn drive_root(drive: &DriveInfo) -> StorageRoot {
    StorageRoot {
        path: drive.root.clone(),
        label: drive_name(drive),
        total_bytes: drive.total_bytes,
        free_bytes: drive.free_bytes,
        is_removable: drive.kind == DeviceKind::RemovableDrive,
        is_restricted: drive.read_only,
        file_system: (!drive.file_system.is_empty()).then(|| drive.file_system.clone()),
    }
}

struct Tracked {
    device: Device,
    missing: u32,
    /// Model, storage, and link speed were read since it became ready.
    enriched: bool,
}

/// The device list between polls.
#[derive(Default)]
pub struct WatchState {
    tracked: Vec<Tracked>,
    busy: HashSet<String>,
    /// Devices CopyHare itself disconnects for a moment, and until when at most.
    gaps: HashMap<String, Instant>,
}

fn key(serial: &str) -> String {
    serial.to_lowercase()
}

impl WatchState {
    /// Applies one poll and returns the serials of devices that just became ready and drives that
    /// just came. `known` gives the KnownDevice id and nickname of a serial.
    pub fn apply(
        &mut self,
        observed: Vec<Observed>,
        mut known: impl FnMut(&str) -> (Uuid, Option<String>),
    ) -> Vec<String> {
        let mut ready_now = Vec::new();
        let mut present = HashSet::new();
        let now = Instant::now();
        self.gaps.retain(|_, until| now < *until);
        for seen in observed {
            let serial = key(&seen.serial);
            if !present.insert(serial.clone()) {
                continue;
            }
            if !seen.state.is_ready() && self.in_gap(&serial) {
                continue;
            }
            let state = if seen.state == DeviceState::Connected && self.busy.contains(&serial) {
                DeviceState::Busy
            } else {
                seen.state
            };
            match self
                .tracked
                .iter_mut()
                .find(|t| key(&t.device.serial) == serial)
            {
                Some(tracked) => {
                    let device = &mut tracked.device;
                    tracked.missing = 0;
                    if state.is_ready() {
                        // Before that it may come from Windows, which writes it with other letters; ADB
                        // only takes its own.
                        device.serial.clone_from(&seen.serial);
                    } else {
                        tracked.enriched = false;
                    }
                    if !tracked.enriched && !seen.model.is_empty() {
                        device.model = seen.model;
                    }
                    if let Some(roots) = seen.storage_roots {
                        device.storage_roots = roots;
                    }
                    device.kind = seen.kind;
                    device.state = state;
                    device.problem = seen.problem;
                    if state.is_ready() && !tracked.enriched && seen.kind.is_android() {
                        ready_now.push(device.serial.clone());
                    }
                }
                None => {
                    let (id, nickname) = known(&seen.serial);
                    if state.is_ready() {
                        ready_now.push(seen.serial.clone());
                    }
                    self.tracked.push(Tracked {
                        device: Device {
                            id,
                            serial: seen.serial,
                            kind: seen.kind,
                            state,
                            problem: seen.problem,
                            model: seen.model,
                            brand: seen.brand,
                            nickname,
                            link_speed: LinkSpeed::Unknown,
                            storage_roots: seen.storage_roots.unwrap_or_default(),
                            android_version: None,
                        },
                        missing: 0,
                        enriched: false,
                    });
                }
            }
        }
        for tracked in &mut self.tracked {
            let serial = key(&tracked.device.serial);
            if !present.contains(&serial) && !self.gaps.contains_key(&serial) {
                tracked.missing += 1;
            }
        }
        self.tracked.retain(|t| t.missing < DEVICE_GONE_AFTER_POLLS);
        ready_now
    }

    /// A listed device that is expected to be gone for a moment stays as it is.
    fn in_gap(&self, serial: &str) -> bool {
        self.gaps.contains_key(serial)
            && self
                .tracked
                .iter()
                .any(|t| key(&t.device.serial) == serial && t.device.state.is_ready())
    }

    /// CopyHare is about to disconnect the device, until `until` at most; `None` when that is over.
    pub fn expect_gap(&mut self, serial: &str, until: Option<Instant>) {
        match until {
            Some(until) => self.gaps.insert(key(serial), until),
            None => self.gaps.remove(&key(serial)),
        };
    }

    /// Saves what was read about a device that became ready; ignored if it left meanwhile.
    pub fn enrich(&mut self, serial: &str, update: impl FnOnce(&mut Device)) {
        if let Some(tracked) = self
            .tracked
            .iter_mut()
            .find(|t| key(&t.device.serial) == key(serial))
            && tracked.device.state.is_ready()
        {
            update(&mut tracked.device);
            tracked.enriched = true;
        }
    }

    pub fn devices(&self) -> Vec<Device> {
        self.tracked.iter().map(|t| t.device.clone()).collect()
    }

    pub fn find(&self, id: Uuid) -> Option<&Device> {
        self.tracked.iter().map(|t| &t.device).find(|d| d.id == id)
    }

    pub fn find_mut(&mut self, id: Uuid) -> Option<&mut Device> {
        self.tracked
            .iter_mut()
            .map(|t| &mut t.device)
            .find(|d| d.id == id)
    }

    /// Set by the transfer service: a ready device shows Busy while a transfer runs on it.
    pub fn set_busy(&mut self, serial: &str, busy: bool) {
        let serial = key(serial);
        if busy {
            self.busy.insert(serial.clone());
        } else {
            self.busy.remove(&serial);
        }
        if let Some(t) = self
            .tracked
            .iter_mut()
            .find(|t| key(&t.device.serial) == serial)
        {
            t.device.state = match (busy, t.device.state) {
                (true, DeviceState::Connected) => DeviceState::Busy,
                (false, DeviceState::Busy) => DeviceState::Connected,
                (_, state) => state,
            };
        }
    }

    pub fn any_busy(&self) -> bool {
        !self.busy.is_empty()
    }
}

/// Storage roots from `df -k <internal> <cards...>` and the `/storage/` lines of `/proc/mounts`.
/// The first `df` row is internal storage; later rows under `/storage/XXXX-XXXX` are cards.
pub fn parse_storage(df: &str, mounts: &str) -> Vec<StorageRoot> {
    let mount_info = |point: &str| {
        mounts.lines().find_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            (fields.get(1) == Some(&point)).then(|| {
                let fs = fields.get(2).map(|s| s.to_string());
                let read_only = fields
                    .get(3)
                    .is_some_and(|o| o.split(',').any(|f| f == "ro"));
                (fs, read_only)
            })
        })
    };
    let mut roots = Vec::new();
    for (index, line) in df
        .lines()
        .filter(|l| !l.starts_with("Filesystem"))
        .enumerate()
    {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 6 {
            continue;
        }
        let (Ok(total), Ok(free)) = (fields[1].parse::<u64>(), fields[3].parse::<u64>()) else {
            continue;
        };
        let mounted = fields[fields.len() - 1];
        let (file_system, read_only) = mount_info(mounted).unwrap_or((None, false));
        let root = if index == 0 {
            StorageRoot {
                path: "/sdcard".into(),
                label: "Internal storage".into(),
                total_bytes: total.saturating_mul(1024),
                free_bytes: free.saturating_mul(1024),
                is_removable: false,
                is_restricted: read_only,
                file_system,
            }
        } else if is_volume_path(mounted) {
            StorageRoot {
                path: mounted.to_string(),
                label: "SD card".into(),
                total_bytes: total.saturating_mul(1024),
                free_bytes: free.saturating_mul(1024),
                is_removable: true,
                is_restricted: read_only,
                file_system,
            }
        } else {
            continue;
        };
        if !roots.iter().any(|r: &StorageRoot| r.path == root.path) {
            roots.push(root);
        }
    }
    roots
}

/// `/storage/1A2B-3C4D`: a card, adopted storage, or USB storage on the device.
fn is_volume_path(path: &str) -> bool {
    path.strip_prefix("/storage/").is_some_and(|id| {
        let parts: Vec<&str> = id.split('-').collect();
        parts.len() == 2
            && parts
                .iter()
                .all(|p| p.len() == 4 && p.chars().all(|c| c.is_ascii_hexdigit()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utilities::common::noise::for_each_case;

    fn line(serial: &str, state: &str, model: &str) -> AdbDeviceLine {
        AdbDeviceLine {
            serial: serial.into(),
            state: state.into(),
            model: Some(model.into()),
            ..Default::default()
        }
    }

    fn usb(serial: &str, adb: AdbInterface) -> UsbAndroid {
        UsbAndroid {
            serial: serial.into(),
            name: Some("AYN Thor".into()),
            adb,
            has_mtp: true,
            location_paths: vec![],
            hub: None,
            port: None,
        }
    }

    fn drive() -> DriveInfo {
        DriveInfo {
            root: "D:\\".into(),
            kind: DeviceKind::LocalDrive,
            volume_serial: "1A2B3C4D".into(),
            label: "".into(),
            file_system: "NTFS".into(),
            total_bytes: 100,
            free_bytes: 40,
            read_only: false,
        }
    }

    fn emulator(serial: &str) -> bool {
        serial.starts_with("emulator-")
    }

    #[test]
    fn a_gap_copyhare_makes_itself_is_no_pulled_cable() {
        let mut watch = WatchState::default();
        let id = Uuid::now_v7();
        let poll = |watch: &mut WatchState, state: Option<&str>| {
            let adb: Vec<_> = state
                .map(|s| line("SERIAL01", s, "AYN_Thor"))
                .into_iter()
                .collect();
            let seen = observe(Some(&adb), None, &[], &[], &emulator);
            watch.apply(seen, |_| (id, None))
        };
        assert_eq!(poll(&mut watch, Some("device")), ["SERIAL01"]);
        watch.enrich("SERIAL01", |_| {});
        watch.set_busy("SERIAL01", true);

        let soon = Instant::now() + std::time::Duration::from_secs(60);
        watch.expect_gap("serial01", Some(soon));
        for state in [None, None, None, Some("offline"), Some("device")] {
            assert!(poll(&mut watch, state).is_empty(), "nothing is resumed");
            assert_eq!(watch.find(id).unwrap().state, DeviceState::Busy);
        }

        // Over, or over its time: a missing device counts again.
        watch.expect_gap("SERIAL01", None);
        poll(&mut watch, Some("offline"));
        assert_eq!(watch.find(id).unwrap().state, DeviceState::Offline);
        watch.expect_gap("SERIAL01", Some(Instant::now()));
        for _ in 0..DEVICE_GONE_AFTER_POLLS {
            poll(&mut watch, None);
        }
        assert!(watch.find(id).is_none());
    }

    #[test]
    fn merges_adb_usb_and_drives() {
        let adb = [
            line("SERIAL01", "device", "AYN_Thor"),
            line("emulator-5554", "device", "sdk_gphone64"),
            line("R58N", "unauthorized", "SM_S918"),
        ];
        let seen = observe(
            Some(&adb),
            None,
            &[
                usb("SERIAL01", AdbInterface::Ready),
                usb("ABC123", AdbInterface::Missing),
            ],
            &[drive()],
            &emulator,
        );
        let summary: Vec<(&str, DeviceKind, DeviceState, Option<&str>)> = seen
            .iter()
            .map(|o| (o.serial.as_str(), o.kind, o.state, o.problem))
            .collect();
        assert_eq!(
            summary,
            [
                (
                    "SERIAL01",
                    DeviceKind::AndroidDevice,
                    DeviceState::Connected,
                    None
                ),
                (
                    "emulator-5554",
                    DeviceKind::Emulator,
                    DeviceState::Connected,
                    None
                ),
                (
                    "R58N",
                    DeviceKind::AndroidDevice,
                    DeviceState::Unauthorized,
                    Some("DEVICE_UNAUTHORIZED")
                ),
                (
                    "abc123",
                    DeviceKind::MtpOnly,
                    DeviceState::NeedsSetup,
                    Some("DEVICE_NEEDS_SETUP")
                ),
                (
                    "volume:1A2B3C4D",
                    DeviceKind::LocalDrive,
                    DeviceState::Connected,
                    None
                ),
            ]
        );
        assert_eq!(seen[0].model, "AYN Thor");
        assert_eq!(seen[4].model, "Local disk (D:)");
    }

    #[test]
    fn explains_devices_adb_cannot_reach() {
        let seen = observe(
            None,
            Some("ADB_NOT_AVAILABLE"),
            &[usb("SERIAL01", AdbInterface::Ready)],
            &[],
            &emulator,
        );
        assert_eq!(
            (seen[0].state, seen[0].problem),
            (DeviceState::NeedsSetup, Some("ADB_NOT_AVAILABLE"))
        );
        let seen = observe(
            Some(&[]),
            None,
            &[usb("SERIAL01", AdbInterface::DriverMissing)],
            &[],
            &emulator,
        );
        assert_eq!(seen[0].problem, Some("DEVICE_DRIVER_MISSING"));
    }

    /// Windows and ADB can write the same serial with other letters, and ADB only takes its own.
    #[test]
    fn a_device_first_seen_over_usb_gets_the_serial_adb_uses() {
        let mut watch = WatchState::default();
        let id = Uuid::now_v7();
        let phone = [usb("AbC16X", AdbInterface::Ready)];
        let seen = observe(Some(&[]), None, &phone, &[], &emulator);
        assert!(watch.apply(seen, |_| (id, None)).is_empty());

        let adb = [line("AbC16X", "device", "Magic7")];
        let seen = observe(Some(&adb), None, &phone, &[], &emulator);
        assert_eq!(watch.apply(seen, |_| (id, None)), ["AbC16X"]);
        assert_eq!(watch.devices().len(), 1);
        assert_eq!(watch.find(id).unwrap().serial, "AbC16X");
    }

    #[test]
    fn wireless_devices_wait_for_phase_16() {
        let adb = [line("192.168.1.5:5555", "device", "Pixel")];
        assert!(observe(Some(&adb), None, &[], &[], &emulator).is_empty());
    }

    fn observed(serial: &str, state: DeviceState) -> Observed {
        Observed {
            serial: serial.into(),
            kind: DeviceKind::AndroidDevice,
            state,
            problem: None,
            model: "AYN Thor".into(),
            brand: String::new(),
            storage_roots: None,
        }
    }

    #[test]
    fn a_device_moves_through_its_states_and_is_read_once_ready() {
        let mut state = WatchState::default();
        let id = Uuid::now_v7();
        let known = |_: &str| (id, Some("Thor".to_string()));
        assert!(
            state
                .apply(vec![observed("abc", DeviceState::NeedsSetup)], known)
                .is_empty()
        );
        assert!(
            state
                .apply(vec![observed("abc", DeviceState::Unauthorized)], known)
                .is_empty()
        );
        assert_eq!(
            state.apply(vec![observed("ABC", DeviceState::Connected)], known),
            ["ABC"]
        );
        state.enrich("abc", |d| d.brand = "AYN".into());
        assert!(
            state
                .apply(vec![observed("abc", DeviceState::Connected)], known)
                .is_empty(),
            "read once"
        );
        let device = state.find(id).unwrap();
        assert_eq!(
            (
                device.state,
                device.brand.as_str(),
                device.nickname.as_deref()
            ),
            (DeviceState::Connected, "AYN", Some("Thor"))
        );
    }

    #[test]
    fn a_short_usb_reset_does_not_remove_the_device() {
        let mut state = WatchState::default();
        let known = |_: &str| (Uuid::now_v7(), None);
        state.apply(vec![observed("abc", DeviceState::Connected)], known);
        state.apply(vec![], known);
        assert_eq!(state.devices().len(), 1, "missing once: still listed");
        state.apply(vec![observed("abc", DeviceState::Connected)], known);
        state.apply(vec![], known);
        state.apply(vec![], known);
        assert!(
            state.devices().is_empty(),
            "missing twice in a row: removed"
        );
    }

    #[test]
    fn busy_holds_while_a_transfer_runs() {
        let mut state = WatchState::default();
        let id = Uuid::now_v7();
        state.apply(vec![observed("abc", DeviceState::Connected)], |_| {
            (id, None)
        });
        state.set_busy("abc", true);
        assert_eq!(state.find(id).unwrap().state, DeviceState::Busy);
        state.apply(vec![observed("abc", DeviceState::Connected)], |_| {
            (id, None)
        });
        assert_eq!(state.find(id).unwrap().state, DeviceState::Busy);
        assert!(state.any_busy());
        state.apply(vec![observed("abc", DeviceState::Offline)], |_| (id, None));
        assert_eq!(
            state.find(id).unwrap().state,
            DeviceState::Offline,
            "the link drops mid-transfer"
        );
        state.set_busy("abc", false);
        state.apply(vec![observed("abc", DeviceState::Connected)], |_| {
            (id, None)
        });
        assert_eq!(state.find(id).unwrap().state, DeviceState::Connected);
    }

    #[test]
    fn reads_internal_storage_and_cards() {
        let df = "Filesystem      1K-blocks      Used Available Use% Mounted on\n\
            /dev/fuse       906221856 112345678 793876178  13% /storage/emulated\n\
            /dev/fuse       124703744  60000000  64703744  49% /storage/1A2B-3C4D\n";
        let mounts = "/dev/fuse /storage/emulated fuse rw,lazytime,nosuid 0 0\n/dev/fuse /storage/1A2B-3C4D fuse ro,nosuid 0 0\n";
        let roots = parse_storage(df, mounts);
        assert_eq!(roots.len(), 2);
        assert_eq!(
            (roots[0].path.as_str(), roots[0].free_bytes),
            ("/sdcard", 793_876_178 * 1024)
        );
        assert_eq!(roots[0].file_system.as_deref(), Some("fuse"));
        assert!(!roots[0].is_restricted);
        assert_eq!(
            (
                roots[1].path.as_str(),
                roots[1].is_removable,
                roots[1].is_restricted
            ),
            ("/storage/1A2B-3C4D", true, true)
        );
        assert!(parse_storage("", "").is_empty());
    }

    #[test]
    fn a_damaged_storage_answer_never_breaks_the_list() {
        let df = "Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/fuse 793876178 1 700000000 1% /storage/emulated\n/dev/fuse 100 1 99 1% /storage/1A2B-3C4D\n";
        let mounts = "/dev/fuse /storage/1A2B-3C4D fuse rw,nosuid 0 0\n";
        for_each_case(20_000, |noise| {
            for root in parse_storage(&noise.damage_text(df), &noise.damage_text(mounts)) {
                assert!(root.path == "/sdcard" || is_volume_path(&root.path));
            }
        });
    }
}
