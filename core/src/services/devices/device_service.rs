//! Devices and drives, live (copyhare-docs: core/services/devices/devices.md).

use super::device_watch::{WatchState, drive_root, observe, parse_storage};
use super::usb_mode::{AdbPort, UsbModes, UsbPort};
use super::usb_watchers::UsbWatchers;
use crate::config::Config;
use crate::constants::devices::{ADB_POLL_INTERVAL, DRIVE_SERIAL_PREFIX, NICKNAME_MAX_LENGTH};
use crate::dtos::common::AdbCheckDto;
use crate::dtos::devices::{AdbStatusDto, DeviceDetailsDto, DeviceDto, ServerState};
use crate::enums::devices::connection::{DeviceKind, DeviceState, LinkSpeed};
use crate::errors::{AppError, AppResult, codes};
use crate::events::common::{EventSink, emit};
use crate::integrations::windows::{UsbAndroid, link_speed, list_usb_androids};
use crate::models::common::{db_now, to_db_time};
use crate::models::devices::Device;
use crate::repositories::common::{Database, KEY_ADB_PATH, MetaRepository};
use crate::repositories::devices::KnownDeviceRepository;
use crate::services::common::AdbHealth;
use crate::services::settings::settings_or_default;
use crate::transports::adb::{
    AdbChoice, AdbDeviceLine, AdbRunner, PlatformToolsInstaller, is_emulator, server_version,
    validate,
};
use crate::transports::disk::{self, DriveInfo, list_drives, read_drive};
use crate::utilities::common::guard::no_panic;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use uuid::Uuid;

pub const EVENT_DEVICES_CHANGED: &str = "devices://changed";
pub const EVENT_ADB_STATUS: &str = "devices://adb-status";

/// Model, maker, brand, and Android version in one call. The maker (`AYN`) is shown before the
/// brand, which is often the chip platform (`qti`).
const DEVICE_FACTS: &str = "getprop ro.product.model; getprop ro.product.manufacturer; getprop ro.product.brand; getprop ro.build.version.release";
/// Internal storage first, then every card; a pattern that matches nothing is ignored.
const STORAGE_FACTS: &str = "df -k /storage/emulated/0 /storage/????-???? 2>/dev/null; echo ---; grep ' /storage/' /proc/mounts; true";

/// What the watch reads from Windows; tests pass their own.
pub trait DeviceSources: Send + Sync {
    fn usb_androids(&self) -> Vec<UsbAndroid>;
    fn drives(&self) -> Vec<DriveInfo>;
    fn drive(&self, root: &str) -> Option<DriveInfo>;
    fn link_speed(&self, device: &UsbAndroid) -> LinkSpeed;
    fn server_version(&self) -> Option<u32>;
}

pub struct SystemSources;

impl DeviceSources for SystemSources {
    fn usb_androids(&self) -> Vec<UsbAndroid> {
        list_usb_androids()
    }
    fn drives(&self) -> Vec<DriveInfo> {
        list_drives()
    }
    fn drive(&self, root: &str) -> Option<DriveInfo> {
        read_drive(root)
    }
    fn link_speed(&self, device: &UsbAndroid) -> LinkSpeed {
        link_speed(device)
    }
    fn server_version(&self) -> Option<u32> {
        server_version()
    }
}

pub struct DeviceService {
    db: Arc<Database>,
    env_adb_path: Option<PathBuf>,
    runner: Arc<AdbRunner>,
    installer: PlatformToolsInstaller,
    sources: Box<dyn DeviceSources>,
    watch: Mutex<WatchState>,
    adb: Mutex<AdbStatusDto>,
    /// The bridge version of the adb in use, to notice another server taking port 5037.
    adb_bridge: Mutex<Option<u32>>,
    usb: Mutex<Vec<UsbAndroid>>,
    emulators: Mutex<HashMap<String, bool>>,
    sink: OnceLock<Arc<dyn EventSink>>,
    last_sent: Mutex<Option<Vec<DeviceDto>>>,
    stop: AtomicBool,
    ready_listeners: Mutex<Vec<ReadyListener>>,
    usb_modes: UsbModes,
    usb_watchers: UsbWatchers,
}

/// Told the serial of each device that became ready (transfers resume their waiting jobs).
pub type ReadyListener = Arc<dyn Fn(&str) + Send + Sync>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// The root folder of a listed drive (`E:\\`).
fn root_of(drive: &Device) -> Option<&str> {
    drive.storage_roots.first().map(|root| root.path.as_str())
}

impl DeviceService {
    pub fn new(config: &Config, db: Arc<Database>, sources: Box<dyn DeviceSources>) -> Self {
        Self {
            usb_modes: UsbModes::new(Arc::clone(&db)),
            db,
            env_adb_path: config.adb_path.clone(),
            runner: Arc::new(AdbRunner::new()),
            usb_watchers: UsbWatchers::default(),
            installer: PlatformToolsInstaller::new(config.platform_tools_dir()),
            sources,
            watch: Mutex::new(WatchState::default()),
            adb: Mutex::new(AdbStatusDto::default()),
            adb_bridge: Mutex::new(None),
            usb: Mutex::new(Vec::new()),
            emulators: Mutex::new(HashMap::new()),
            sink: OnceLock::new(),
            last_sent: Mutex::new(None),
            stop: AtomicBool::new(false),
            ready_listeners: Mutex::new(Vec::new()),
        }
    }

    /// Starts the watch once: sets up ADB (downloading it if needed), then polls every 2 s.
    pub fn start_watch(self: &Arc<Self>, sink: Arc<dyn EventSink>) {
        if self.sink.set(sink).is_err() {
            return;
        }
        let service = Arc::clone(self);
        thread::Builder::new()
            .name("device-watch".into())
            .spawn(move || {
                service.prepare_adb(true);
                while !service.stop.load(Ordering::Relaxed) {
                    let started = Instant::now();
                    let _ = no_panic("the device watch", || service.poll());
                    let rest = ADB_POLL_INTERVAL.saturating_sub(started.elapsed());
                    let until = Instant::now() + rest;
                    while Instant::now() < until && !service.stop.load(Ordering::Relaxed) {
                        thread::sleep(Duration::from_millis(100));
                    }
                }
            })
            .map(|_| ())
            .unwrap_or_else(|error| tracing::error!(%error, "device watch could not start"));
    }

    pub fn stop_watch(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// One poll: read every source, update the list, read new devices, tell the UI if it changed.
    pub fn poll(&self) {
        let adb = self.adb_lines();
        let problem = lock(&self.adb).error_code;
        let usb = self.sources.usb_androids();
        let drives = self.sources.drives();
        let observed = observe(adb.as_deref(), problem, &usb, &drives, &|s| {
            self.is_emulator(s)
        });
        *lock(&self.usb) = usb;
        let ready_now = {
            let repo = KnownDeviceRepository::new(&self.db);
            lock(&self.watch).apply(observed, |serial| {
                match repo.upsert_seen(serial, db_now()) {
                    Ok(known) => (known.base.id, known.nickname),
                    Err(error) => {
                        tracing::warn!(%error, serial, "known device not saved");
                        (Uuid::now_v7(), None)
                    }
                }
            })
        };
        for serial in ready_now
            .iter()
            .filter(|s| !s.starts_with(DRIVE_SERIAL_PREFIX))
        {
            self.read_new_device(serial);
        }
        self.emit_if_changed();
        let listeners = lock(&self.ready_listeners).clone();
        for serial in &ready_now {
            for listener in &listeners {
                listener(serial);
            }
        }
    }

    /// Adds a listener for devices that become ready (after their facts are read).
    pub fn on_ready(&self, listener: ReadyListener) {
        lock(&self.ready_listeners).push(listener);
    }

    /// The ready Android device with this serial (USB and ADB write it in different cases).
    pub fn ready_android(&self, serial: &str) -> Option<Device> {
        lock(&self.watch).devices().into_iter().find(|d| {
            d.kind.is_android() && d.state.is_ready() && d.serial.eq_ignore_ascii_case(serial)
        })
    }

    /// The listed drive that holds a path of this PC.
    pub fn drive_of(&self, path: &str) -> Option<Device> {
        let root = disk::drive_root(path)?;
        lock(&self.watch).devices().into_iter().find(|d| {
            d.kind.is_drive() && root_of(d).is_some_and(|r| r.eq_ignore_ascii_case(&root))
        })
    }

    /// The drive with this id and its root now (`E:\\`). Asks the drive itself, so another one that took its
    /// letter is never used.
    pub fn require_drive(&self, drive_id: Uuid) -> AppResult<(Device, String)> {
        let device = self.require_connected(drive_id)?;
        let root = root_of(&device).unwrap_or_default().to_string();
        let same = self
            .sources
            .drive(&root)
            .is_some_and(|d| device.serial == format!("{DRIVE_SERIAL_PREFIX}{}", d.volume_serial));
        if !same {
            return Err(AppError::new(
                codes::DEVICE_DISCONNECTED,
                format!("{} is gone", device.display_name()),
            ));
        }
        Ok((device, root))
    }

    /// The serial of a device or drive seen before, listed or not.
    pub fn serial_of(&self, device_id: Uuid) -> Option<String> {
        KnownDeviceRepository::new(&self.db)
            .find_by_id(device_id)
            .ok()
            .flatten()
            .map(|known| known.serial)
    }

    /// A listed device's name, ready or not.
    pub fn device_name(&self, device_id: Uuid) -> Option<String> {
        lock(&self.watch).find(device_id).map(Device::display_name)
    }

    pub fn list_devices(&self) -> Vec<DeviceDto> {
        let show_emulators = settings_or_default(&self.db).show_emulators;
        let mut devices: Vec<Device> = lock(&self.watch)
            .devices()
            .into_iter()
            .filter(|d| show_emulators || d.kind != DeviceKind::Emulator)
            .collect();
        devices.sort_by_key(|d| {
            let group = match d.kind {
                DeviceKind::RemovableDrive => 1,
                DeviceKind::LocalDrive => 2,
                _ => 0,
            };
            (group, !d.state.is_ready(), d.display_name().to_lowercase())
        });
        devices.iter().map(DeviceDto::from).collect()
    }

    /// The device when it can be used, or the error that says why not. Emulators count even when hidden.
    pub fn require_connected(&self, device_id: Uuid) -> AppResult<Device> {
        let device = lock(&self.watch).find(device_id).cloned().ok_or_else(|| {
            AppError::new(codes::DEVICE_NOT_FOUND, "No listed device has this id")
        })?;
        let code = match device.state {
            DeviceState::Connected | DeviceState::Busy => return Ok(device),
            DeviceState::NeedsSetup => device.problem.unwrap_or(codes::DEVICE_NEEDS_SETUP),
            DeviceState::Unauthorized => codes::DEVICE_UNAUTHORIZED,
            DeviceState::Offline => codes::DEVICE_DISCONNECTED,
        };
        Err(AppError::new(
            code,
            format!("{} is not ready", device.display_name()),
        ))
    }

    pub fn get_device_details(&self, device_id: Uuid) -> AppResult<DeviceDetailsDto> {
        let device = lock(&self.watch).find(device_id).cloned().ok_or_else(|| {
            AppError::new(codes::DEVICE_NOT_FOUND, "No listed device has this id")
        })?;
        if device.kind.is_android() && device.state.is_ready() {
            let roots = self.read_storage(&device.serial);
            lock(&self.watch).enrich(&device.serial, |d| {
                if !roots.is_empty() {
                    d.storage_roots = roots;
                }
            });
        } else if device.kind.is_drive()
            && let Some(root) = device.storage_roots.first().map(|r| r.path.clone())
            && let Some(info) = self.sources.drive(&root)
        {
            lock(&self.watch).enrich(&device.serial, |d| {
                d.storage_roots = vec![drive_root(&info)]
            });
        }
        let device = lock(&self.watch).find(device_id).cloned().unwrap_or(device);
        let known = KnownDeviceRepository::new(&self.db).find_by_id(device.id)?;
        Ok(DeviceDetailsDto {
            android_version: device.android_version.clone(),
            link_speed_note: device.link_speed.note(),
            last_destinations: known
                .as_ref()
                .map(|k| k.last_destinations.clone())
                .unwrap_or_default(),
            last_seen_at: to_db_time(known.map_or_else(db_now, |k| k.last_seen_at)),
            device: DeviceDto::from(&device),
        })
    }

    /// Saves a nickname (trimmed; empty clears it) for a known device, connected or not.
    pub fn rename_device(&self, device_id: Uuid, nickname: Option<String>) -> AppResult<DeviceDto> {
        let nickname = nickname
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty());
        if let Some(name) = &nickname
            && (name.chars().count() > NICKNAME_MAX_LENGTH || name.chars().any(char::is_control))
        {
            return Err(AppError::validation(format!(
                "A nickname has at most {NICKNAME_MAX_LENGTH} characters and no control characters"
            )));
        }
        let repo = KnownDeviceRepository::new(&self.db);
        let known = repo
            .find_by_id(device_id)?
            .ok_or_else(|| AppError::new(codes::DEVICE_NOT_FOUND, "No known device has this id"))?;
        let known = repo.set_nickname(known.base.id, nickname.clone())?;
        let listed = {
            let mut watch = lock(&self.watch);
            watch.find_mut(device_id).map(|d| {
                d.nickname = nickname;
                DeviceDto::from(&*d)
            })
        };
        self.emit_if_changed();
        Ok(listed.unwrap_or_else(|| offline_dto(&known.serial, known.base.id, known.nickname)))
    }

    /// Finds or downloads ADB and returns its status; `ADB_NOT_AVAILABLE` when that fails.
    pub fn install_adb(&self) -> AppResult<AdbStatusDto> {
        let status = self.prepare_adb(true);
        match status.error_code {
            Some(code) if code == codes::ADB_NOT_AVAILABLE => {
                Err(AppError::new(code, "ADB could not be set up"))
            }
            _ => Ok(status),
        }
    }

    pub fn get_adb_status(&self) -> AdbStatusDto {
        lock(&self.adb).clone()
    }

    /// Uses an `adb.exe` the user picked (the file, or a folder holding it).
    pub fn set_adb_path(&self, path: &str) -> AppResult<AdbStatusDto> {
        let chosen = PathBuf::from(path.trim());
        if !chosen.is_absolute() || chosen.components().any(|c| c.as_os_str() == "..") {
            return Err(AppError::path_unsafe(
                "Choose a full path to adb.exe or its folder",
            ));
        }
        let file = if chosen.is_dir() {
            chosen.join("adb.exe")
        } else {
            chosen
        };
        validate(&file)?;
        MetaRepository::new(&self.db).set(KEY_ADB_PATH, Some(&file.to_string_lossy()))?;
        Ok(self.prepare_adb(false))
    }

    /// Restarts a conflicting ADB server after the user agreed; refused while a transfer runs.
    pub fn restart_adb_server(&self) -> AppResult<AdbStatusDto> {
        if lock(&self.watch).any_busy() {
            return Err(AppError::validation(
                "ADB cannot restart while a transfer runs",
            ));
        }
        if self.runner.path().is_none() {
            self.prepare_adb(true);
        }
        self.runner.restart_server()?;
        Ok(self.prepare_adb(false))
    }

    /// Marks a device Busy while a transfer runs on it (transfer service, phase 05).
    pub fn set_busy(&self, serial: &str, busy: bool) {
        lock(&self.watch).set_busy(serial, busy);
        self.emit_if_changed();
    }

    fn usb_port(&self) -> impl UsbPort {
        AdbPort {
            runner: &self.runner,
            watchers: &self.usb_watchers,
            expect: |serial: &str, until| lock(&self.watch).expect_gap(serial, until),
        }
    }

    /// Photo mode for a big copy to this device; false when the copy goes on without it. No stream may be
    /// open: the connection breaks for about 2 s.
    pub(crate) fn enter_photo_mode(&self, serial: &str, job_id: Uuid) -> bool {
        self.usb_modes.enter(&self.usb_port(), serial, job_id)
    }

    /// Has the device renew its USB connection when it hangs, in whatever mode it is.
    pub(crate) fn watch_connection(&self, serial: &str, still_used: impl Fn() -> bool) {
        self.usb_modes.watch(&self.usb_port(), serial, still_used);
    }

    /// Puts the device's own USB mode back when CopyHare changed it and `still_free` says yes. False when
    /// another command uses the device: try again later.
    pub(crate) fn leave_photo_mode(
        &self,
        serial: &str,
        wait: bool,
        still_free: impl Fn() -> bool,
    ) -> bool {
        self.usb_modes
            .leave(&self.usb_port(), serial, wait, still_free)
    }

    /// Whether CopyHare changed the device's USB mode or watches over it, and has not ended that.
    pub(crate) fn has_photo_mode_to_leave(&self, serial: &str) -> bool {
        self.usb_modes.saved(serial).is_some() || self.usb_watchers.is_on(serial)
    }

    /// The serials of the Android devices that are ready.
    pub(crate) fn ready_androids(&self) -> Vec<String> {
        lock(&self.watch)
            .devices()
            .into_iter()
            .filter(|d| d.kind.is_android() && d.state.is_ready())
            .map(|d| d.serial)
            .collect()
    }

    pub fn adb_runner(&self) -> &AdbRunner {
        &self.runner
    }

    /// Finds (and may download) ADB, updates the status, and tells the UI.
    pub(crate) fn prepare_adb(&self, allow_download: bool) -> AdbStatusDto {
        self.set_adb(|s| {
            s.installing = true;
            s.error_code = None;
        });
        let user = self.user_adb_path();
        let server = self.sources.server_version();
        let choice = self
            .installer
            .ensure_installed(user.as_deref(), server, allow_download);
        let mut status = AdbStatusDto::default();
        match choice {
            Ok(AdbChoice::Found {
                path,
                source,
                version,
            }) => {
                self.runner.set_path(Some(path.clone()));
                *lock(&self.adb_bridge) = Some(version.bridge);
                status = AdbStatusDto {
                    ready: true,
                    path: Some(path.display().to_string()),
                    version: Some(version.text),
                    source,
                    server_state: if server.is_some() {
                        ServerState::Running
                    } else {
                        ServerState::Stopped
                    },
                    ..status
                };
            }
            Ok(AdbChoice::Conflict {
                path,
                source,
                version,
                server,
            }) => {
                tracing::warn!(
                    server,
                    ours = version.bridge,
                    "another ADB server version is running"
                );
                self.runner.set_path(Some(path.clone()));
                *lock(&self.adb_bridge) = Some(version.bridge);
                status = AdbStatusDto {
                    path: Some(path.display().to_string()),
                    version: Some(version.text),
                    source,
                    server_state: ServerState::Conflict,
                    error_code: Some(codes::ADB_SERVER_CONFLICT),
                    ..status
                };
            }
            Ok(AdbChoice::NotFound) => status.error_code = Some(codes::ADB_NOT_AVAILABLE),
            Err(error) => status.error_code = Some(error.code),
        }
        self.set_adb(|s| *s = status.clone());
        status
    }

    fn user_adb_path(&self) -> Option<PathBuf> {
        self.env_adb_path.clone().or_else(|| {
            MetaRepository::new(&self.db)
                .get(KEY_ADB_PATH)
                .ok()
                .flatten()
                .map(PathBuf::from)
        })
    }

    /// `adb devices -l`, or `None` when ADB cannot be used now (missing, or another server version).
    fn adb_lines(&self) -> Option<Vec<AdbDeviceLine>> {
        if !lock(&self.adb).ready {
            return None;
        }
        let ours = *lock(&self.adb_bridge);
        if let (Some(running), Some(ours)) = (self.sources.server_version(), ours)
            && running != ours
        {
            // Listing now would make adb kill the other program's server; ask the user first.
            self.set_adb(|s| {
                s.ready = false;
                s.server_state = ServerState::Conflict;
                s.error_code = Some(codes::ADB_SERVER_CONFLICT);
            });
            return None;
        }
        match self.runner.list_devices() {
            Ok(lines) => {
                self.set_adb(|s| s.server_state = ServerState::Running);
                Some(lines)
            }
            Err(error) if error.code == codes::ADB_NOT_AVAILABLE => {
                self.set_adb(|s| {
                    s.ready = false;
                    s.error_code = Some(codes::ADB_NOT_AVAILABLE);
                });
                None
            }
            Err(error) => {
                tracing::warn!(%error, "adb devices failed");
                Some(Vec::new())
            }
        }
    }

    fn is_emulator(&self, serial: &str) -> bool {
        if let Some(&known) = lock(&self.emulators).get(serial) {
            return known;
        }
        let answer = is_emulator(serial, |name| self.runner.getprop(serial, name));
        lock(&self.emulators).insert(serial.to_string(), answer);
        answer
    }

    /// Model, brand, Android version, storage, and link speed of a device that just became ready.
    fn read_new_device(&self, serial: &str) {
        let facts = self.runner.shell(serial, DEVICE_FACTS).unwrap_or_default();
        let mut lines = facts.lines().map(str::trim);
        let model = lines.next().unwrap_or_default().to_string();
        let maker = lines.next().unwrap_or_default();
        let brand = lines.next().unwrap_or_default();
        let brand = if maker.is_empty() { brand } else { maker }.to_string();
        let version = lines.next().filter(|v| !v.is_empty()).map(str::to_string);
        let roots = self.read_storage(serial);
        let speed = lock(&self.usb)
            .iter()
            .find(|u| u.serial.eq_ignore_ascii_case(serial))
            .cloned()
            .map_or(LinkSpeed::Unknown, |usb| self.sources.link_speed(&usb));
        lock(&self.watch).enrich(serial, |device| {
            if !model.is_empty() {
                device.model = model;
            }
            device.brand = brand;
            device.android_version = version;
            device.storage_roots = roots;
            device.link_speed = speed;
        });
        tracing::info!(serial, ?speed, "device ready");
    }

    /// Reads a device's storage roots again, with fresh free space.
    pub fn read_storage(&self, serial: &str) -> Vec<crate::models::devices::StorageRoot> {
        match self.runner.shell(serial, STORAGE_FACTS) {
            Ok(output) => {
                let (df, mounts) = output.split_once("---").unwrap_or((&output, ""));
                parse_storage(df, mounts)
            }
            Err(error) => {
                tracing::warn!(%error, serial, "storage not read");
                Vec::new()
            }
        }
    }

    fn set_adb(&self, change: impl FnOnce(&mut AdbStatusDto)) {
        let status = {
            let mut status = lock(&self.adb);
            let before = status.clone();
            change(&mut status);
            (*status != before).then(|| status.clone())
        };
        if let (Some(status), Some(sink)) = (status, self.sink.get()) {
            emit(sink.as_ref(), EVENT_ADB_STATUS, "adbStatus", status);
        }
    }

    pub(crate) fn emit_if_changed(&self) {
        let devices = self.list_devices();
        let mut last = lock(&self.last_sent);
        if last.as_ref() == Some(&devices) {
            return;
        }
        *last = Some(devices.clone());
        if let Some(sink) = self.sink.get() {
            emit(sink.as_ref(), EVENT_DEVICES_CHANGED, "changed", devices);
        }
    }

    #[cfg(test)]
    pub(crate) fn apply_for_test(&self, observed: Vec<super::Observed>) {
        let repo = KnownDeviceRepository::new(&self.db);
        lock(&self.watch).apply(observed, |serial| {
            let known = repo.upsert_seen(serial, db_now()).unwrap();
            (known.base.id, known.nickname)
        });
    }
}

impl AdbHealth for DeviceService {
    fn adb_check(&self) -> AdbCheckDto {
        let status = self.get_adb_status();
        AdbCheckDto {
            ok: status.ready,
            code: if status.ready {
                None
            } else {
                Some(status.error_code.unwrap_or(codes::ADB_NOT_AVAILABLE))
            },
            version: status.version,
        }
    }
}

/// A known device that is not plugged in, as the rename command returns it.
fn offline_dto(serial: &str, id: Uuid, nickname: Option<String>) -> DeviceDto {
    let drive = serial.starts_with(crate::constants::devices::DRIVE_SERIAL_PREFIX);
    DeviceDto::from(&Device {
        id,
        serial: serial.to_string(),
        kind: if drive {
            DeviceKind::RemovableDrive
        } else {
            DeviceKind::AndroidDevice
        },
        state: DeviceState::Offline,
        problem: None,
        model: String::new(),
        brand: String::new(),
        nickname,
        link_speed: LinkSpeed::Unknown,
        storage_roots: vec![],
        android_version: None,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::Observed;
    use super::*;
    use crate::events::common::EventSink;
    use serde_json::Value;

    pub(crate) fn show_emulators(devices: &DeviceService) {
        MetaRepository::new(&devices.db)
            .set("settings.showEmulators", Some("true"))
            .unwrap();
    }

    pub(crate) struct NoSources;
    impl DeviceSources for NoSources {
        fn usb_androids(&self) -> Vec<UsbAndroid> {
            vec![]
        }
        fn drives(&self) -> Vec<DriveInfo> {
            vec![]
        }
        fn drive(&self, _: &str) -> Option<DriveInfo> {
            None
        }
        fn link_speed(&self, _: &UsbAndroid) -> LinkSpeed {
            LinkSpeed::Unknown
        }
        fn server_version(&self) -> Option<u32> {
            None
        }
    }

    #[derive(Default)]
    struct Recorder(Mutex<Vec<(String, Value)>>);
    impl EventSink for Recorder {
        fn emit(&self, event: &str, envelope: Value) {
            lock(&self.0).push((event.to_string(), envelope));
        }
    }

    pub(crate) fn service() -> DeviceService {
        let dir = std::env::temp_dir().join("copyhare-tests-unused");
        let config = Config {
            data_dir: dir,
            adb_path: None,
            log_level: "info".into(),
            max_lanes: 8,
        };
        DeviceService::new(
            &config,
            Arc::new(Database::open_in_memory().unwrap()),
            Box::new(NoSources),
        )
    }

    fn seen(
        serial: &str,
        kind: DeviceKind,
        state: DeviceState,
        problem: Option<&'static str>,
    ) -> Observed {
        Observed {
            serial: serial.into(),
            kind,
            state,
            problem,
            model: serial.to_uppercase(),
            brand: String::new(),
            storage_roots: None,
        }
    }

    fn sample() -> Vec<Observed> {
        vec![
            seen(
                "volume:c",
                DeviceKind::LocalDrive,
                DeviceState::Connected,
                None,
            ),
            seen(
                "emulator-5554",
                DeviceKind::Emulator,
                DeviceState::Connected,
                None,
            ),
            seen(
                "zz",
                DeviceKind::MtpOnly,
                DeviceState::NeedsSetup,
                Some(codes::DEVICE_NEEDS_SETUP),
            ),
            seen(
                "volume:e",
                DeviceKind::RemovableDrive,
                DeviceState::Connected,
                None,
            ),
            seen(
                "aa",
                DeviceKind::AndroidDevice,
                DeviceState::Connected,
                None,
            ),
        ]
    }

    #[test]
    fn lists_android_ready_first_then_drives_and_hides_emulators() {
        let devices = service();
        devices.apply_for_test(sample());
        let serials: Vec<String> = devices
            .list_devices()
            .into_iter()
            .map(|d| d.serial)
            .collect();
        assert_eq!(serials, ["aa", "zz", "volume:e", "volume:c"]);
        show_emulators(&devices);
        assert!(
            devices
                .list_devices()
                .iter()
                .any(|d| d.serial == "emulator-5554")
        );
    }

    #[test]
    fn require_connected_explains_each_state() {
        let devices = service();
        devices.apply_for_test(sample());
        let id = |serial: &str| {
            devices
                .watch
                .lock()
                .unwrap()
                .devices()
                .into_iter()
                .find(|d| d.serial == serial)
                .unwrap()
                .id
        };
        assert!(devices.require_connected(id("aa")).is_ok());
        assert!(
            devices.require_connected(id("emulator-5554")).is_ok(),
            "hidden emulators still count"
        );
        assert_eq!(
            devices.require_connected(id("zz")).unwrap_err().code,
            codes::DEVICE_NEEDS_SETUP
        );
        assert_eq!(
            devices.require_connected(Uuid::now_v7()).unwrap_err().code,
            codes::DEVICE_NOT_FOUND
        );
    }

    #[test]
    fn rename_checks_and_announces_the_nickname() {
        let devices = Arc::new(service());
        let recorder = Arc::new(Recorder::default());
        devices.sink.set(recorder.clone()).ok();
        devices.apply_for_test(sample());
        let id = devices.list_devices()[0].id;
        let renamed = devices
            .rename_device(id, Some("  Handheld ".into()))
            .unwrap();
        assert_eq!(
            (renamed.nickname.as_deref(), renamed.display_name.as_str()),
            (Some("Handheld"), "Handheld")
        );
        assert_eq!(
            devices
                .rename_device(id, Some("x".repeat(41)))
                .unwrap_err()
                .code,
            codes::VALIDATION_FAILED
        );
        assert_eq!(
            devices
                .rename_device(id, Some("a\u{7}b".into()))
                .unwrap_err()
                .code,
            codes::VALIDATION_FAILED
        );
        assert_eq!(
            devices
                .rename_device(Uuid::now_v7(), None)
                .unwrap_err()
                .code,
            codes::DEVICE_NOT_FOUND
        );
        assert!(
            devices
                .rename_device(id, Some("".into()))
                .unwrap()
                .nickname
                .is_none()
        );
        let events = lock(&recorder.0);
        assert!(events.iter().all(|(name, _)| name == EVENT_DEVICES_CHANGED));
        assert!(events.len() >= 2);
    }

    #[test]
    fn details_of_a_drive_and_an_unknown_id() {
        let devices = service();
        devices.apply_for_test(sample());
        let drive = devices
            .list_devices()
            .into_iter()
            .find(|d| d.serial == "volume:c")
            .unwrap();
        let details = devices.get_device_details(drive.id).unwrap();
        assert_eq!(details.device.id, drive.id);
        assert!(details.last_destinations.is_empty());
        assert_eq!(
            devices.get_device_details(Uuid::now_v7()).unwrap_err().code,
            codes::DEVICE_NOT_FOUND
        );
    }

    #[test]
    fn adb_path_must_be_a_full_path_to_adb() {
        let devices = service();
        assert_eq!(
            devices.set_adb_path("adb.exe").unwrap_err().code,
            codes::PATH_UNSAFE
        );
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            devices
                .set_adb_path(&dir.path().display().to_string())
                .unwrap_err()
                .code,
            codes::ADB_NOT_AVAILABLE
        );
    }

    #[test]
    fn restart_is_refused_while_a_transfer_runs() {
        let devices = service();
        devices.apply_for_test(sample());
        devices.set_busy("aa", true);
        assert_eq!(
            devices.restart_adb_server().unwrap_err().code,
            codes::VALIDATION_FAILED
        );
    }

    #[test]
    fn adb_status_starts_not_ready() {
        let check = service().adb_check();
        assert_eq!(
            (check.ok, check.code),
            (false, Some(codes::ADB_NOT_AVAILABLE))
        );
    }
}

/// Runs against the real PC: `COPYHARE_ADB_PATH=<adb.exe> cargo test -p copyhare-core live_ -- --ignored --nocapture`.
#[cfg(test)]
mod live {
    use super::*;

    #[test]
    #[ignore = "needs this PC's devices"]
    fn live_lists_this_pcs_devices() {
        let config = Config::from_env().unwrap();
        let devices = DeviceService::new(
            &config,
            Arc::new(Database::open_in_memory().unwrap()),
            Box::new(SystemSources),
        );
        let started = Instant::now();
        println!("adb: {:?}", devices.prepare_adb(false));
        devices.poll();
        println!("first poll: {} ms", started.elapsed().as_millis());
        for device in devices.list_devices() {
            println!("{}", serde_json::to_string(&device).unwrap());
        }
        super::tests::show_emulators(&devices);
        println!("with emulators: {}", devices.list_devices().len());
        if let Some(android) = devices
            .list_devices()
            .into_iter()
            .find(|d| d.kind == DeviceKind::AndroidDevice)
        {
            println!(
                "details: {}",
                serde_json::to_string(&devices.get_device_details(android.id).unwrap()).unwrap()
            );
        }
    }
}
