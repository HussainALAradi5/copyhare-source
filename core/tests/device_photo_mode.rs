//! Photo mode during big copies, on a real device in file transfer mode: a copy, a pause, a second copy
//! meanwhile, the app ending, a mode left over from a crash, and the setting switched off. About 2 minutes:
//! `COPYHARE_TEST_SERIAL=<serial> COPYHARE_ADB=<adb.exe> cargo test --release -p copyhare-core --test device_photo_mode -- --ignored --nocapture --test-threads=1`

use copyhare_core::config::Config;
use copyhare_core::constants::devices::ADB_POLL_INTERVAL;
use copyhare_core::dtos::devices::{LocationDto, LocationKind};
use copyhare_core::dtos::transfers::{NewTransferDto, TransferJobDto};
use copyhare_core::enums::devices::connection::UsbMode;
use copyhare_core::enums::transfers::{TransferMode, TransferStatus};
use copyhare_core::repositories::common::{Database, MetaRepository};
use copyhare_core::services::devices::{DeviceService, SystemSources};
use copyhare_core::services::transfers::TransferService;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// CopyHare's services on their own database, with a watch as in the app.
struct App {
    db: Arc<Database>,
    devices: Arc<DeviceService>,
    transfers: Arc<TransferService>,
    serial: String,
    device_id: Uuid,
    stop: Arc<AtomicBool>,
}

impl App {
    fn start(db: Arc<Database>) -> Self {
        let serial = std::env::var("COPYHARE_TEST_SERIAL").expect("COPYHARE_TEST_SERIAL");
        let adb = std::env::var("COPYHARE_ADB").expect("COPYHARE_ADB");
        let config = Config {
            data_dir: std::env::temp_dir(),
            adb_path: Some(adb.clone().into()),
            log_level: "info".into(),
            max_lanes: 8,
        };
        let sources = Box::new(SystemSources);
        let devices = Arc::new(DeviceService::new(&config, db.clone(), sources));
        devices.set_adb_path(&adb).unwrap();
        let transfers = TransferService::new(db.clone(), devices.clone());
        devices.poll();
        let listed = devices.list_devices();
        let device = listed.iter().find(|d| d.serial == serial).expect("listed");
        let device_id = device.id;
        let stop = Arc::new(AtomicBool::new(false));
        let (watched, stopped) = (devices.clone(), stop.clone());
        std::thread::spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                std::thread::sleep(ADB_POLL_INTERVAL);
                watched.poll();
            }
        });
        Self {
            db,
            devices,
            transfers,
            serial,
            device_id,
            stop,
        }
    }

    fn mode(&self) -> Option<UsbMode> {
        self.devices.adb_runner().usb_mode(&self.serial).ok()?
    }

    /// Waits until the device is in `mode`.
    fn wait_for(&self, mode: UsbMode) -> f64 {
        let started = Instant::now();
        while self.mode() != Some(mode) {
            assert!(started.elapsed() < Duration::from_secs(40), "not {mode:?}");
            std::thread::sleep(Duration::from_millis(250));
        }
        started.elapsed().as_secs_f64()
    }

    fn copy(&self, folder: &Path, target: &str) -> Uuid {
        let started = self.transfers.plan_and_start(NewTransferDto {
            sources: vec![LocationDto {
                kind: LocationKind::Pc,
                device_id: None,
                path: folder.to_string_lossy().into_owned(),
            }],
            destination: LocationDto {
                kind: LocationKind::Device,
                device_id: Some(self.device_id),
                path: target.into(),
            },
            mode: Some(TransferMode::Copy),
            policy: None,
            verify_mode: None,
            lanes: None,
            exclude: Vec::new(),
            skip_too_large: None,
            preset_id: None,
        });
        started.unwrap().job.expect("needs no choice").id
    }

    /// Waits for the job to be as `wanted` says. It must never wait for its device.
    fn until(&self, id: Uuid, wanted: impl Fn(&TransferJobDto, bool) -> bool) -> TransferJobDto {
        let started = Instant::now();
        loop {
            let detail = self.transfers.get_transfer(id).unwrap();
            let photo = detail.progress.is_some_and(|p| p.photo_mode);
            if wanted(&detail.job, photo) {
                return detail.job;
            }
            let status = detail.job.status;
            assert_ne!(status, TransferStatus::WaitingForDevice);
            assert_ne!(status, TransferStatus::Failed);
            assert!(started.elapsed() < Duration::from_secs(120), "{status:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn done(&self, id: Uuid, files: u64) {
        let job = self.until(id, |job, _| job.status == TransferStatus::Completed);
        assert_eq!(job.sent_files + job.already_there_files, files);
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn make_files(folder: &Path, files: usize, size: usize) {
    for i in 0..files {
        let sub = folder.join(format!("s{}", i / 40));
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join(format!("{i}.bin")), vec![i as u8; size]).unwrap();
    }
}

#[test]
#[ignore = "needs a device"]
fn a_big_copy_runs_in_photo_mode_and_the_old_mode_comes_back() {
    const BIG: u64 = 3_000;
    let dir = tempfile::tempdir().unwrap();
    let (big, small) = (dir.path().join("HdBig"), dir.path().join("HdSmall"));
    make_files(&big, BIG as usize, 90_000);
    make_files(&small, 50, 20_000);
    let app = App::start(Arc::new(Database::open_in_memory().unwrap()));
    assert_eq!(app.mode(), Some(UsbMode::FileTransfer), "start in MTP");
    let base = format!("/sdcard/hd-photo-{}", Uuid::now_v7());
    let sending =
        |job: &TransferJobDto, photo: bool| photo && job.status == TransferStatus::Running;

    let id = app.copy(&small, &format!("{base}/0"));
    app.done(id, 50);
    assert_eq!(app.mode(), Some(UsbMode::FileTransfer));
    println!("a small copy does not switch");

    let started = Instant::now();
    let id = app.copy(&big, &format!("{base}/1"));
    app.until(id, sending);
    let switched = started.elapsed().as_secs_f64();
    assert_eq!(app.mode(), Some(UsbMode::Photo));
    let second = app.copy(&small, &format!("{base}/2"));
    app.done(second, 50);
    app.done(id, BIG);
    let copied = started.elapsed().as_secs_f64();
    assert_eq!(app.mode(), Some(UsbMode::Photo), "not back at once");
    let back = app.wait_for(UsbMode::FileTransfer);
    println!(
        "a big copy: sending after {switched:.1} s, done after {copied:.1} s, mode back {back:.1} s later; a small one beside it"
    );

    let id = app.copy(&big, &format!("{base}/3"));
    app.until(id, sending);
    app.transfers.pause_transfer(id, false).unwrap();
    let paused = app.until(id, |job, _| job.status == TransferStatus::Paused);
    assert!(paused.sent_files < BIG);
    app.wait_for(UsbMode::FileTransfer);
    app.transfers.resume_transfer(id).unwrap();
    app.done(id, BIG);
    app.wait_for(UsbMode::FileTransfer);
    println!(
        "paused at {} files: mode back; resumed: complete, mode back",
        paused.sent_files
    );

    let id = app.copy(&big, &format!("{base}/4"));
    app.until(id, sending);
    app.transfers.pause_all();
    let back = app.wait_for(UsbMode::FileTransfer);
    println!("the app ends in the middle: mode back in {back:.1} s");
    let db = app.db.clone();
    drop(app);

    // As after a crash: the mode is saved, and the device is still in photo mode.
    let app = App::start(db);
    let key = format!("usbModeBefore:{}", app.serial.to_lowercase());
    MetaRepository::new(&app.db).set(&key, Some("mtp")).unwrap();
    let runner = app.devices.adb_runner();
    runner.set_usb_mode(&app.serial, UsbMode::Photo).unwrap();
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(app.mode(), Some(UsbMode::Photo));
    let after_crash = App::start(app.db.clone());
    let back = after_crash.wait_for(UsbMode::FileTransfer);
    println!("started after a crash: mode back in {back:.1} s");
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(MetaRepository::new(&app.db).get(&key).unwrap(), None);

    MetaRepository::new(&app.db)
        .set("settings.photoMode", Some("false"))
        .unwrap();
    let id = after_crash.copy(&small, &format!("{base}/5"));
    after_crash.done(id, 50);
    let id = after_crash.copy(&big, &format!("{base}/6"));
    after_crash.until(id, |job, photo| {
        assert!(!photo);
        job.sent_files > 100
    });
    assert_eq!(after_crash.mode(), Some(UsbMode::FileTransfer));
    after_crash.transfers.pause_transfer(id, true).unwrap();
    after_crash.until(id, |job, _| job.status == TransferStatus::Paused);
    println!("switched off in the settings: no switch");

    let clean = format!("rm -rf '{base}'");
    app.devices
        .adb_runner()
        .shell_status_within(&app.serial, &clean, Duration::from_secs(200))
        .unwrap();
}

/// The connection cannot be made to hang on purpose, so the signs of life are held back instead.
#[test]
#[ignore = "needs a device"]
fn a_silent_connection_starts_anew_and_the_copy_goes_on() {
    hold_back_the_signs(9_000, 90_000, true);
}

/// Few files, so the device stays in file transfer mode.
#[test]
#[ignore = "needs a device"]
fn a_silent_connection_starts_anew_in_file_transfer_mode_too() {
    hold_back_the_signs(200, 4_000_000, false);
}

fn hold_back_the_signs(files: u64, size: usize, in_photo_mode: bool) {
    tracing_subscriber::fmt().with_ansi(false).try_init().ok();
    const WATCHER: &str = "/data/local/tmp/copyhare-watcher";
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("HdSilent");
    make_files(&folder, files as usize, size);
    let app = App::start(Arc::new(Database::open_in_memory().unwrap()));
    assert_eq!(app.mode(), Some(UsbMode::FileTransfer), "start in MTP");
    MetaRepository::new(&app.db)
        .set("settings.speedLimit", Some("10000000"))
        .unwrap();
    let on_device = |command: &str| {
        let runner = app.devices.adb_runner();
        let time = Duration::from_secs(200);
        runner
            .shell_status_within(&app.serial, command, time)
            .unwrap()
    };
    let target = format!("/sdcard/hd-silent-{}", Uuid::now_v7());
    let id = app.copy(&folder, &target);
    app.until(id, |job, photo| {
        photo == in_photo_mode && job.status == TransferStatus::Running
    });
    std::thread::sleep(Duration::from_secs(9));
    assert!(
        on_device(&format!("cat {WATCHER}")).0.contains(" 1"),
        "a sign"
    );

    // A folder in the way of the new file: no sign gets through any more.
    on_device(&format!("mkdir {WATCHER}.new"));
    let silent = Instant::now();
    let (mut broke, mut again) = (None, None);
    let job = loop {
        let job = app.transfers.get_transfer(id).unwrap().job;
        let now = silent.elapsed().as_secs_f64();
        match job.status {
            TransferStatus::Running if broke.is_some() && again.is_none() => {
                again = Some(now);
                on_device(&format!("rmdir {WATCHER}.new"));
            }
            TransferStatus::Running | TransferStatus::Verifying => {}
            TransferStatus::Completed => break job,
            // Sending has begun, so it prepares only after a break.
            TransferStatus::WaitingForDevice | TransferStatus::Preparing => {
                broke = broke.or(Some(now));
            }
            other => panic!("{other:?} {:?}", job.error_code),
        }
        assert!(now < 240.0, "{:?}", job.status);
        std::thread::sleep(Duration::from_millis(50));
    };
    println!("no sign: USB anew after {broke:.1?} s, sending again after {again:.1?} s");
    assert!(again.is_some(), "it went on by itself");
    assert_eq!(job.sent_files, files);
    let there = on_device(&format!("find {target} -type f -size {size}c | wc -l"));
    assert_eq!(there.0.trim(), files.to_string());
    app.wait_for(UsbMode::FileTransfer);
    assert!(
        on_device(&format!("ls {WATCHER}*")).1 != Some(0),
        "nothing is left"
    );
    on_device(&format!("rm -rf {target}"));
}
