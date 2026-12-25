//! Measures the budgets that need a device: time to the first byte, processor use, and comparing with a
//! folder that is already there. About 4 minutes:
//! `COPYHARE_TEST_SERIAL=<serial> COPYHARE_ADB=<adb.exe> cargo test --release -p copyhare-core --test device_budgets -- --ignored --nocapture`
#![cfg(windows)]

use copyhare_core::config::Config;
use copyhare_core::constants::devices::ADB_POLL_INTERVAL;
use copyhare_core::dtos::devices::{LocationDto, LocationKind};
use copyhare_core::dtos::transfers::NewTransferDto;
use copyhare_core::enums::transfers::{TransferMode, TransferStatus};
use copyhare_core::repositories::common::Database;
use copyhare_core::services::devices::{DeviceService, SystemSources};
use copyhare_core::services::transfers::TransferService;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

/// Processor seconds this process has used.
fn processor_seconds() -> f64 {
    let mut times = [FILETIME::default(); 4];
    let [created, ended, kernel, user] = &mut times;
    // SAFETY: the pseudo handle is always valid, and the four times outlive the call.
    let ok = unsafe { GetProcessTimes(GetCurrentProcess(), created, ended, kernel, user) };
    assert_ne!(ok, 0);
    let seconds =
        |t: &FILETIME| ((u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)) as f64;
    (seconds(&times[2]) + seconds(&times[3])) / 1e7
}

fn make_files(folder: &Path, files: usize, size: usize) {
    let content = vec![7; size];
    for i in 0..files {
        let sub = folder.join(format!("s{}", i / 100));
        if i % 100 == 0 {
            std::fs::create_dir_all(&sub).unwrap();
        }
        std::fs::write(sub.join(format!("{i}.bin")), &content).unwrap();
    }
}

#[test]
#[ignore = "needs a device"]
fn measures_the_budgets() {
    let serial = std::env::var("COPYHARE_TEST_SERIAL").expect("COPYHARE_TEST_SERIAL");
    let adb = std::env::var("COPYHARE_ADB").expect("COPYHARE_ADB");
    let config = Config {
        data_dir: std::env::temp_dir(),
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
    let transfers = TransferService::new(db, devices.clone());
    devices.poll();
    let watched = devices.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(ADB_POLL_INTERVAL);
            watched.poll();
        }
    });
    let listed = devices.list_devices();
    let device_id = listed.iter().find(|d| d.serial == serial).unwrap().id;

    let dir = tempfile::tempdir().unwrap();
    let base = format!("/sdcard/hd-budget-{}", Uuid::now_v7());
    let processors = std::thread::available_parallelism().unwrap().get() as f64;
    for (name, files, size) in [("Small", 40_000, 1_000), ("Big", 60, 20_000_000)] {
        let source = dir.path().join(name);
        make_files(&source, files, size);
        let dto = || NewTransferDto {
            sources: vec![LocationDto {
                kind: LocationKind::Pc,
                device_id: None,
                path: source.to_string_lossy().into_owned(),
            }],
            destination: LocationDto {
                kind: LocationKind::Device,
                device_id: Some(device_id),
                path: base.clone(),
            },
            mode: Some(TransferMode::Copy),
            policy: None,
            verify_mode: None,
            lanes: None,
            exclude: Vec::new(),
            skip_too_large: None,
            preset_id: None,
        };
        let plan = Instant::now();
        transfers.plan_transfer(dto()).unwrap();
        println!("{name}: plan {:.2} s", plan.elapsed().as_secs_f64());

        let started = Instant::now();
        let id = transfers.plan_and_start(dto()).unwrap().job.unwrap().id;
        println!("{name}: started {:.2} s", started.elapsed().as_secs_f64());
        let (mut first, mut last_status, mut used) = (None, None, 0.0);
        let job = loop {
            let detail = transfers.get_transfer(id).unwrap();
            let now = started.elapsed().as_secs_f64();
            if last_status != Some(detail.job.status) {
                println!("{name}: {:?} {now:.2} s", detail.job.status);
                last_status = Some(detail.job.status);
            }
            if first.is_none() && detail.progress.is_some_and(|p| p.sent_bytes > 0) {
                first = Some(now);
                used = processor_seconds();
            }
            if !detail.job.status.is_active() {
                break detail.job;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let time = started.elapsed().as_secs_f64();
        let share = (processor_seconds() - used) / (time - first.unwrap()) / processors;
        println!(
            "{name}: first byte {:.2} s, done {time:.1} s, processor {:.1} % of the machine",
            first.unwrap(),
            share * 100.0
        );
        assert_eq!(job.status, TransferStatus::Completed);

        let compared = Instant::now();
        let plan = transfers.plan_transfer(dto()).unwrap();
        assert_eq!(plan.already_there_files, files as u64);
        println!(
            "{name}: compared {files} files in {:.2} s",
            compared.elapsed().as_secs_f64()
        );
    }
    devices
        .adb_runner()
        .shell_status_within(
            &serial,
            &format!("rm -rf '{base}'"),
            Duration::from_secs(300),
        )
        .unwrap();
}
