//! Runs real transfers through `TransferService` to a device: a copy, the same copy again (already there),
//! then a move that removes the originals. Run with a device attached:
//! `COPYHARE_TEST_SERIAL=<serial> COPYHARE_ADB=<adb.exe> cargo test -p copyhare-core --test device_transfer -- --ignored --nocapture`

use copyhare_core::config::Config;
use copyhare_core::constants::devices::ADB_POLL_INTERVAL;
use copyhare_core::dtos::devices::{LocationDto, LocationKind};
use copyhare_core::dtos::transfers::{NewTransferDto, TransferDetailDto};
use copyhare_core::enums::devices::connection::UsbMode;
use copyhare_core::enums::transfers::{TransferMode, TransferStatus, VerifyMode};
use copyhare_core::repositories::common::Database;
use copyhare_core::services::devices::{DeviceService, SystemSources};
use copyhare_core::services::transfers::TransferService;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use uuid::Uuid;

fn wait_until_done(transfers: &TransferService, id: Uuid) -> TransferDetailDto {
    let until = Instant::now() + Duration::from_secs(300);
    loop {
        let detail = transfers.get_transfer(id).unwrap();
        if !detail.job.status.is_active() {
            return detail;
        }
        assert!(Instant::now() < until, "still {:?}", detail.job.status);
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[test]
#[ignore = "needs a device"]
fn copies_resumes_and_moves_through_the_service() {
    let serial = std::env::var("COPYHARE_TEST_SERIAL").expect("COPYHARE_TEST_SERIAL");
    let adb = std::env::var("COPYHARE_ADB").expect("COPYHARE_ADB");
    let data = tempfile::tempdir().unwrap();
    let config = Config {
        data_dir: data.path().to_path_buf(),
        adb_path: Some(adb.clone().into()),
        log_level: "info".into(),
        max_lanes: 8,
    };
    let db = Arc::new(Database::open_in_memory().unwrap());
    let devices = Arc::new(DeviceService::new(
        &config,
        db.clone(),
        Box::new(SystemSources),
    ));
    devices.set_adb_path(&adb).unwrap();
    devices.poll();
    devices.poll();
    let device = devices
        .list_devices()
        .into_iter()
        .find(|d| d.serial == serial)
        .expect("the test device is listed");
    let transfers = TransferService::new(db, devices.clone());

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("HdService");
    for i in 0..2_200 {
        let sub = root.join(format!("part{}", i % 11)).join("deeper");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join(format!("{i}.dat")), vec![(i % 200) as u8; 100 + i]).unwrap();
    }
    std::fs::create_dir_all(root.join("Empty")).unwrap();
    std::fs::write(root.join("big.bin"), vec![1u8; 48 << 20]).unwrap();
    let files = 2_201u64;
    let target = format!("/sdcard/hd-svc-{}", Uuid::now_v7());
    let dto = |mode| NewTransferDto {
        sources: vec![LocationDto {
            kind: LocationKind::Pc,
            device_id: None,
            path: root.to_string_lossy().into_owned(),
        }],
        destination: LocationDto {
            kind: LocationKind::Device,
            device_id: Some(device.id),
            path: target.clone(),
        },
        mode: Some(mode),
        policy: None,
        verify_mode: None,
        lanes: None,
        exclude: Vec::new(),
        skip_too_large: None,
        preset_id: None,
    };

    // 1. Copy.
    let started = Instant::now();
    let first = transfers.plan_and_start(dto(TransferMode::Copy)).unwrap();
    assert!(first.started, "{:?}", first.plan);
    assert_eq!(first.plan.total_files, files);
    let done = wait_until_done(&transfers, first.job.unwrap().id);
    println!(
        "copy: {:?} in {:.1} s, report {:?}",
        done.job.status,
        started.elapsed().as_secs_f64(),
        done.report
            .as_ref()
            .map(|r| (r.sent_files, r.average_speed >> 20, r.lanes))
    );
    assert_eq!(
        done.job.status,
        TransferStatus::Completed,
        "{:?}",
        done.report
    );
    assert_eq!(done.job.sent_files, files);

    // 2. The same copy again: everything is already there.
    let again = transfers.plan_and_start(dto(TransferMode::Copy)).unwrap();
    assert_eq!(again.plan.total_files, 0);
    assert_eq!(again.plan.already_there_files, files);
    let done = wait_until_done(&transfers, again.job.unwrap().id);
    assert_eq!(done.job.status, TransferStatus::Completed);
    assert_eq!(done.job.sent_files, 0);

    // 3. Move after one change and one new file: only those two are sent; every original goes.
    std::fs::write(root.join("part0/deeper/0.dat"), b"changed").unwrap();
    std::fs::write(root.join("new.txt"), b"new").unwrap();
    let moved = transfers.plan_and_start(dto(TransferMode::Move)).unwrap();
    assert!(moved.started);
    assert_eq!(moved.plan.total_files, 2);
    let done = wait_until_done(&transfers, moved.job.unwrap().id);
    let report = done.report.unwrap();
    println!(
        "move: {:?}, removed {}, kept {}, folders {}",
        done.job.status, report.removed_originals, report.kept_originals, report.removed_folders
    );
    assert_eq!(
        done.job.status,
        TransferStatus::Completed,
        "{:?}",
        report.issues
    );
    assert_eq!(report.removed_originals, files + 1);
    assert!(!root.exists(), "the moved folder is gone from the PC");

    devices
        .adb_runner()
        .shell_status(&serial, &format!("rm -rf '{target}'"))
        .unwrap();
}

/// The phase 05 move check: 10,000 files with a read-only one, one held open, and an empty subfolder.
#[test]
#[ignore = "needs a device"]
#[cfg(windows)]
fn a_move_keeps_read_only_and_open_originals() {
    use std::os::windows::fs::OpenOptionsExt;
    let serial = std::env::var("COPYHARE_TEST_SERIAL").expect("COPYHARE_TEST_SERIAL");
    let adb = std::env::var("COPYHARE_ADB").expect("COPYHARE_ADB");
    let data = tempfile::tempdir().unwrap();
    let config = Config {
        data_dir: data.path().to_path_buf(),
        adb_path: Some(adb.clone().into()),
        log_level: "info".into(),
        max_lanes: 8,
    };
    let db = Arc::new(Database::open_in_memory().unwrap());
    let devices = Arc::new(DeviceService::new(
        &config,
        db.clone(),
        Box::new(SystemSources),
    ));
    devices.set_adb_path(&adb).unwrap();
    devices.poll();
    devices.poll();
    let device = devices
        .list_devices()
        .into_iter()
        .find(|d| d.serial == serial)
        .unwrap();
    let transfers = TransferService::new(db, devices.clone());

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("HdMove");
    for i in 0..10_000 {
        let sub = root.join(format!("g{}", i % 40));
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(
            sub.join(format!("{i}.bin")),
            vec![(i % 97) as u8; 64 + i % 500],
        )
        .unwrap();
    }
    std::fs::create_dir_all(root.join("EmptySub")).unwrap();
    let read_only = root.join("g0/0.bin");
    let mut permissions = std::fs::metadata(&read_only).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&read_only, permissions).unwrap();
    let held = root.join("g1/1.bin");
    let handle = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&held)
        .unwrap();

    let target = format!("/sdcard/hd-move-{}", Uuid::now_v7());
    let started = Instant::now();
    let result = transfers
        .plan_and_start(NewTransferDto {
            sources: vec![LocationDto {
                kind: LocationKind::Pc,
                device_id: None,
                path: root.to_string_lossy().into_owned(),
            }],
            destination: LocationDto {
                kind: LocationKind::Device,
                device_id: Some(device.id),
                path: target.clone(),
            },
            mode: Some(TransferMode::Move),
            policy: None,
            verify_mode: None,
            lanes: None,
            exclude: Vec::new(),
            skip_too_large: None,
            preset_id: None,
        })
        .unwrap();
    let done = wait_until_done(&transfers, result.job.unwrap().id);
    drop(handle);
    let report = done.report.unwrap();
    println!(
        "move of 10,000: {:?} in {:.1} s; removed {}, kept {}, folders {}, issues {:?}",
        done.job.status,
        started.elapsed().as_secs_f64(),
        report.removed_originals,
        report.kept_originals,
        report.removed_folders,
        report.issues
    );
    assert_eq!(done.job.status, TransferStatus::CompletedWithIssues);
    assert_eq!(report.removed_originals, 9_998);
    assert!(read_only.exists() && held.exists());
    assert!(!root.join("EmptySub").exists() && !root.join("g5").exists());
    let paths: Vec<&str> = report.issues.iter().map(|i| i.path.as_str()).collect();
    assert!(
        paths.contains(&"HdMove/g0/0.bin") && paths.contains(&"HdMove/g1/1.bin"),
        "{paths:?}"
    );

    let mut permissions = std::fs::metadata(&read_only).unwrap().permissions();
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    std::fs::set_permissions(&read_only, permissions).unwrap();
    devices
        .adb_runner()
        .shell_status_within(
            &serial,
            &format!("rm -rf '{target}'"),
            Duration::from_secs(600),
        )
        .unwrap();
}

/// Polls the devices like the app's watch does, until dropped: a job can then see the device leave and return.
struct Watch {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Watch {
    fn start(devices: Arc<DeviceService>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::spawn(move || {
            while !stopped.load(Ordering::Relaxed) {
                devices.poll();
                std::thread::sleep(ADB_POLL_INTERVAL);
            }
        });
        Self {
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.thread.take().map(|t| t.join());
    }
}

/// Times real copies: `COPYHARE_TEST_SOURCE` (PC folders, `;` between them) into a new folder on the device,
/// removed after each run. `COPYHARE_TEST_LANES` lists one lane count per run, such as `3,4,6,6,4,3`.
#[test]
#[ignore = "needs a device and a big folder"]
fn times_a_big_copy() {
    // The log tells when each lane ended, and what changed lanes.
    tracing_subscriber::fmt().with_ansi(false).try_init().ok();
    let serial = std::env::var("COPYHARE_TEST_SERIAL").expect("COPYHARE_TEST_SERIAL");
    let adb = std::env::var("COPYHARE_ADB").expect("COPYHARE_ADB");
    let sources = std::env::var("COPYHARE_TEST_SOURCE").expect("COPYHARE_TEST_SOURCE");
    let runs: Vec<Option<u32>> = match std::env::var("COPYHARE_TEST_LANES") {
        Ok(list) => list
            .split(',')
            .map(|l| Some(l.trim().parse().unwrap()))
            .collect(),
        Err(_) => vec![None],
    };
    let data = tempfile::tempdir().unwrap();
    let config = Config {
        data_dir: data.path().to_path_buf(),
        adb_path: Some(adb.clone().into()),
        log_level: "info".into(),
        max_lanes: 8,
    };
    let db = Arc::new(Database::open_in_memory().unwrap());
    let devices = Arc::new(DeviceService::new(
        &config,
        db.clone(),
        Box::new(SystemSources),
    ));
    devices.set_adb_path(&adb).unwrap();
    devices.poll();
    devices.poll();
    let device = devices
        .list_devices()
        .into_iter()
        .find(|d| d.serial == serial)
        .unwrap();
    let transfers = TransferService::new(db, devices.clone());
    let _watch = Watch::start(devices.clone());

    for lanes in runs {
        let target = format!("/sdcard/hd-time-{}", Uuid::now_v7());
        let started = Instant::now();
        let result = transfers
            .plan_and_start(NewTransferDto {
                sources: sources
                    .split(';')
                    .map(|path| LocationDto {
                        kind: LocationKind::Pc,
                        device_id: None,
                        path: path.into(),
                    })
                    .collect(),
                destination: LocationDto {
                    kind: LocationKind::Device,
                    device_id: Some(device.id),
                    path: target.clone(),
                },
                mode: Some(TransferMode::Copy),
                policy: None,
                verify_mode: None,
                lanes,
                exclude: Vec::new(),
                skip_too_large: None,
                preset_id: None,
            })
            .unwrap();
        let id = result.job.expect("a plan that needs no choice").id;
        let mut last_print = Instant::now();
        let mut last_status = None;
        let done = loop {
            let detail = transfers.get_transfer(id).unwrap();
            let job = &detail.job;
            if last_status != Some(job.status) || last_print.elapsed() > Duration::from_secs(30) {
                println!(
                    "{:>5.0} s {:?} {:?}: {} of {} files, {} of {} MB",
                    started.elapsed().as_secs_f64(),
                    job.status,
                    job.error_code,
                    job.sent_files,
                    job.total_files,
                    job.sent_bytes / 1_000_000,
                    job.total_bytes / 1_000_000
                );
                last_status = Some(job.status);
                last_print = Instant::now();
            }
            if !job.status.is_active() {
                break detail;
            }
            assert!(
                started.elapsed() < Duration::from_secs(3 * 3600),
                "still {:?}",
                job.status
            );
            std::thread::sleep(Duration::from_millis(100));
        };
        let total = started.elapsed();
        let report = done.report.unwrap();
        println!(
            "TIMING: {:?} {:?}; {} lanes; total {:.1} s; {} files, {} MB sent; average {:.1} MB/s, peak {:.1} MB/s; {:.0} files/s; bottleneck {:?}; link {:?}; resumes {}; issues {}",
            done.job.status,
            done.job.error_code,
            report.lanes,
            total.as_secs_f64(),
            report.sent_files,
            report.sent_bytes / 1_000_000,
            report.average_speed as f64 / 1e6,
            report.peak_speed as f64 / 1e6,
            report.files_per_second,
            report.bottleneck,
            report.link_speed,
            report.resumes,
            report.issues.len() as u64 + report.more_issues
        );
        devices
            .adb_runner()
            .shell_status_within(
                &serial,
                &format!("rm -rf '{target}'"),
                Duration::from_secs(1800),
            )
            .unwrap();
        assert_eq!(done.job.status, TransferStatus::Completed);
        assert_eq!(
            (report.sent_files, report.sent_bytes),
            (done.job.total_files, done.job.total_bytes),
            "every file counts once, also after a break"
        );
    }
}

/// UC-TRF-06 by hand: moves `COPYHARE_TEST_FILES` made-up files of 1 MB (default 5,000); unplug and replug the cable while it runs. It starts in file
/// transfer mode. Every file must end up on the device with the right content (hash check), every original must be gone, and each counts once.
#[test]
#[ignore = "needs a device and someone to pull the cable"]
fn a_move_survives_an_unplugged_cable() {
    const SIZE: u64 = 1_000_000;
    let count: u64 = std::env::var("COPYHARE_TEST_FILES").map_or(5_000, |n| n.parse().unwrap());
    let serial = std::env::var("COPYHARE_TEST_SERIAL").expect("COPYHARE_TEST_SERIAL");
    let adb = std::env::var("COPYHARE_ADB").expect("COPYHARE_ADB");
    let data = tempfile::tempdir().unwrap();
    let config = Config {
        data_dir: data.path().to_path_buf(),
        adb_path: Some(adb.clone().into()),
        log_level: "info".into(),
        max_lanes: 8,
    };
    let db = Arc::new(Database::open_in_memory().unwrap());
    let devices = Arc::new(DeviceService::new(
        &config,
        db.clone(),
        Box::new(SystemSources),
    ));
    devices.set_adb_path(&adb).unwrap();
    devices.poll();
    devices.poll();
    let device = devices
        .list_devices()
        .into_iter()
        .find(|d| d.serial == serial)
        .unwrap();
    let transfers = TransferService::new(db, devices.clone());
    let _watch = Watch::start(devices.clone());

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("HdUnplug");
    let mut content = vec![0u8; SIZE as usize];
    for i in 0..count {
        let folder = root.join(format!("g{}", i / 100));
        std::fs::create_dir_all(&folder).unwrap();
        content[..8].copy_from_slice(&i.to_le_bytes());
        std::fs::write(folder.join(format!("{i}.bin")), &content).unwrap();
    }
    let target = format!("/sdcard/hd-unplug-{}", Uuid::now_v7());
    println!("made {count} files; the move starts now");
    let started = Instant::now();
    let result = transfers
        .plan_and_start(NewTransferDto {
            sources: vec![LocationDto {
                kind: LocationKind::Pc,
                device_id: None,
                path: root.to_string_lossy().into_owned(),
            }],
            destination: LocationDto {
                kind: LocationKind::Device,
                device_id: Some(device.id),
                path: target.clone(),
            },
            mode: Some(TransferMode::Move),
            policy: None,
            verify_mode: Some(VerifyMode::Hash),
            lanes: None,
            exclude: Vec::new(),
            skip_too_large: None,
            preset_id: None,
        })
        .unwrap();
    let id = result.job.unwrap().id;
    let mut last = (None, Instant::now());
    let mut in_photo_mode = false;
    let done = loop {
        let detail = transfers.get_transfer(id).unwrap();
        let job = &detail.job;
        if job.status == TransferStatus::Running {
            in_photo_mode = detail.progress.as_ref().is_some_and(|p| p.photo_mode);
        }
        if last.0 != Some(job.status) || last.1.elapsed() > Duration::from_secs(15) {
            println!(
                "{:>5.0} s {:?} {:?}: {} of {} files sent, {} originals removed, photo mode {in_photo_mode}",
                started.elapsed().as_secs_f64(),
                job.status,
                job.error_code,
                job.sent_files,
                job.total_files,
                job.removed_originals
            );
            last = (Some(job.status), Instant::now());
        }
        if !job.status.is_active() {
            break detail;
        }
        assert!(
            started.elapsed() < Duration::from_secs(3600),
            "still {:?}",
            job.status
        );
        std::thread::sleep(Duration::from_millis(100));
    };
    let report = done.report.unwrap();
    println!(
        "MOVE: {:?} {:?}; sent {}, already there {}, removed {}, kept {}, folders {}, resumes {}, issues {:?}",
        done.job.status,
        done.job.error_code,
        report.sent_files,
        report.already_there_files,
        report.removed_originals,
        report.kept_originals,
        report.removed_folders,
        report.resumes,
        report.issues.iter().take(5).collect::<Vec<_>>()
    );
    let (there, _) = devices
        .adb_runner()
        .shell_status_within(
            &serial,
            &format!("find '{target}' -type f -size {SIZE}c | wc -l"),
            Duration::from_secs(120),
        )
        .unwrap();
    println!("on the device with the right size: {}", there.trim());
    // Checked before the cleanup, so a failure leaves the files to look at.
    assert_eq!(done.job.status, TransferStatus::Completed);
    assert_eq!(there.trim(), count.to_string());
    assert!(!root.exists(), "originals and their folders are gone");
    assert_eq!(
        (report.sent_files, report.removed_originals),
        (count, count)
    );
    assert!(in_photo_mode, "also after the replug");
    let back = Instant::now();
    let mode = || devices.adb_runner().usb_mode(&serial);
    while !matches!(mode(), Ok(Some(UsbMode::FileTransfer))) {
        assert!(back.elapsed() < Duration::from_secs(60), "{:?}", mode());
        std::thread::sleep(Duration::from_millis(500));
    }
    println!("file transfer mode is back");
    devices
        .adb_runner()
        .shell_status_within(
            &serial,
            &format!("rm -rf '{target}'"),
            Duration::from_secs(600),
        )
        .unwrap();
}

/// The app ends without warning during a move: this test starts itself again as another process, ends that one
/// after the first originals are gone, then goes on like the next app start (recover, then Resume).
#[test]
#[ignore = "needs a device"]
fn a_move_goes_on_after_the_app_is_killed() {
    const FILES: usize = 6_000;
    const SIZE: usize = 200_000;
    let serial = std::env::var("COPYHARE_TEST_SERIAL").expect("COPYHARE_TEST_SERIAL");
    let adb = std::env::var("COPYHARE_ADB").expect("COPYHARE_ADB");
    let child_folder = std::env::var("COPYHARE_TEST_CHILD").ok();
    let own = tempfile::tempdir().unwrap();
    let folder = child_folder
        .as_ref()
        .map_or_else(|| own.path().to_path_buf(), Into::into);
    let root = folder.join("HdKill");
    let db_file = folder.join("test.db");
    let left_on_pc = || {
        (0..FILES)
            .filter(|i| root.join(format!("g{}/{i}.bin", i / 100)).exists())
            .count()
    };

    let mut child = None;
    if child_folder.is_none() {
        let mut content = vec![0u8; SIZE];
        for i in 0..FILES {
            let sub = root.join(format!("g{}", i / 100));
            std::fs::create_dir_all(&sub).unwrap();
            content[..8].copy_from_slice(&(i as u64).to_le_bytes());
            std::fs::write(sub.join(format!("{i}.bin")), &content).unwrap();
        }
        let mut started = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "a_move_goes_on_after_the_app_is_killed",
                "--ignored",
                "--nocapture",
            ])
            .env("COPYHARE_TEST_CHILD", &folder)
            .spawn()
            .unwrap();
        let since = Instant::now();
        while left_on_pc() == FILES {
            assert!(
                started.try_wait().unwrap().is_none(),
                "the first run ended early"
            );
            assert!(
                since.elapsed() < Duration::from_secs(180),
                "nothing was moved"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
        started.kill().unwrap();
        started.wait().unwrap();
        println!(
            "killed after {:.0} s; {} originals left",
            since.elapsed().as_secs_f64(),
            left_on_pc()
        );
        child = Some(left_on_pc());
    }

    let config = Config {
        data_dir: folder.clone(),
        adb_path: Some(adb.clone().into()),
        log_level: "info".into(),
        max_lanes: 8,
    };
    let db = Arc::new(Database::open(&db_file).unwrap());
    let devices = Arc::new(DeviceService::new(
        &config,
        db.clone(),
        Box::new(SystemSources),
    ));
    devices.set_adb_path(&adb).unwrap();
    devices.poll();
    devices.poll();
    let device = devices
        .list_devices()
        .into_iter()
        .find(|d| d.serial == serial)
        .unwrap();
    let transfers = TransferService::new(db, devices.clone());
    let _watch = Watch::start(devices.clone());

    let Some(left) = child else {
        // The first run: starts the move and works until it is killed.
        let result = transfers
            .plan_and_start(NewTransferDto {
                sources: vec![LocationDto {
                    kind: LocationKind::Pc,
                    device_id: None,
                    path: root.to_string_lossy().into_owned(),
                }],
                destination: LocationDto {
                    kind: LocationKind::Device,
                    device_id: Some(device.id),
                    path: format!("/sdcard/hd-kill-{}", Uuid::now_v7()),
                },
                mode: Some(TransferMode::Move),
                policy: None,
                verify_mode: Some(VerifyMode::Hash),
                lanes: None,
                exclude: Vec::new(),
                skip_too_large: None,
                preset_id: None,
            })
            .unwrap();
        wait_until_done(&transfers, result.job.unwrap().id);
        return;
    };

    assert!(left > 0 && left < FILES, "killed partway");
    transfers.recover_interrupted().unwrap();
    let job = transfers.get_queue().unwrap().remove(0);
    assert_eq!(job.status, TransferStatus::Paused);
    let target = job.destination.path.clone();
    transfers.resume_transfer(job.id).unwrap();
    let done = wait_until_done(&transfers, job.id);
    let report = done.report.unwrap();
    let (there, _) = devices
        .adb_runner()
        .shell_status_within(
            &serial,
            &format!("find '{target}' -type f -size {SIZE}c | wc -l"),
            Duration::from_secs(120),
        )
        .unwrap();
    println!(
        "RESUMED: {:?} {:?}; sent {}, removed {}, kept {}, issues {}; on the device {}, left on the PC {}",
        done.job.status,
        done.job.error_code,
        report.sent_files,
        report.removed_originals,
        report.kept_originals,
        report.issues.len(),
        there.trim(),
        left_on_pc()
    );
    assert_eq!(done.job.status, TransferStatus::Completed);
    assert_eq!(there.trim(), FILES.to_string());
    assert!(!root.exists(), "originals and their folders are gone");
    assert_eq!(report.removed_originals, FILES as u64);
    // The device leaves photo mode now and is away for about 2 s; ending earlier would leave it there.
    let since = Instant::now();
    let file_transfer = || devices.adb_runner().usb_mode(&serial).ok().flatten();
    while file_transfer() != Some(UsbMode::FileTransfer) {
        assert!(
            since.elapsed() < Duration::from_secs(30),
            "still in photo mode"
        );
        std::thread::sleep(Duration::from_millis(500));
    }
    devices
        .adb_runner()
        .shell_status_within(
            &serial,
            &format!("rm -rf '{target}'"),
            Duration::from_secs(600),
        )
        .unwrap();
}
