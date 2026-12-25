//! Pauses real transfers to and from a device, and runs several at once. Everything happens in a new test folder on the device, removed at
//! the end. Run with a device attached:
//! `COPYHARE_TEST_SERIAL=<serial> COPYHARE_ADB=<adb.exe> cargo test -p copyhare-core --test device_pause -- --ignored --nocapture --test-threads=1`

use copyhare_core::config::Config;
use copyhare_core::dtos::devices::{LocationDto, LocationKind};
use copyhare_core::dtos::transfers::{NewTransferDto, TransferDetailDto};
use copyhare_core::enums::transfers::{TransferMode, TransferStatus, VerifyMode};
use copyhare_core::repositories::common::Database;
use copyhare_core::services::devices::{DeviceService, SystemSources};
use copyhare_core::services::transfers::TransferService;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use uuid::Uuid;

struct Bench {
    serial: String,
    device_id: Uuid,
    devices: Arc<DeviceService>,
    transfers: Arc<TransferService>,
    folder: String,
    dir: tempfile::TempDir,
}

impl Bench {
    fn new() -> Self {
        let serial = std::env::var("COPYHARE_TEST_SERIAL").expect("COPYHARE_TEST_SERIAL");
        let adb = std::env::var("COPYHARE_ADB").expect("COPYHARE_ADB");
        let dir = tempfile::tempdir().unwrap();
        let config = Config {
            data_dir: dir.path().join("data"),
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
        Self {
            serial,
            device_id: device.id,
            transfers: TransferService::new(db, devices.clone()),
            devices,
            folder: format!("/sdcard/hd-pause-{}", Uuid::now_v7()),
            dir,
        }
    }

    fn on_pc(&self, path: &Path) -> LocationDto {
        LocationDto {
            kind: LocationKind::Pc,
            device_id: None,
            path: path.to_string_lossy().into_owned(),
        }
    }

    fn on_device(&self, path: String) -> LocationDto {
        LocationDto {
            kind: LocationKind::Device,
            device_id: Some(self.device_id),
            path,
        }
    }

    fn start(&self, from: LocationDto, to: LocationDto, mode: TransferMode) -> Uuid {
        let started = self
            .transfers
            .plan_and_start(NewTransferDto {
                sources: vec![from],
                destination: to,
                mode: Some(mode),
                policy: None,
                verify_mode: Some(VerifyMode::Hash),
                lanes: None,
                exclude: Vec::new(),
                skip_too_large: None,
                preset_id: None,
            })
            .unwrap();
        assert!(started.started, "{:?}", started.plan);
        started.job.unwrap().id
    }

    fn wait_for(&self, id: Uuid, wanted: impl Fn(&TransferDetailDto) -> bool) -> TransferDetailDto {
        let until = Instant::now() + Duration::from_secs(90);
        loop {
            let detail = self.transfers.get_transfer(id).unwrap();
            if wanted(&detail) {
                return detail;
            }
            assert!(Instant::now() < until, "still {:?}", detail.job);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Pauses `times` times while files are moving, then lets the job end.
    fn pause_often(&self, id: Uuid, times: u32) -> TransferDetailDto {
        let ended = |d: &TransferDetailDto| !d.job.status.is_active();
        let mut pauses = Vec::new();
        for _ in 0..times {
            let sent = |d: &TransferDetailDto| d.progress.as_ref().map_or(0, |p| p.sent_files);
            let before = sent(&self.wait_for(id, |d| {
                ended(d) || (d.job.status == TransferStatus::Running && d.progress.is_some())
            }));
            self.wait_for(id, |d| ended(d) || sent(d) > before + 100);
            let asked = Instant::now();
            if self.transfers.pause_transfer(id, false).is_err() {
                break;
            }
            let detail = self.wait_for(id, |d| ended(d) || d.job.status == TransferStatus::Paused);
            if ended(&detail) {
                break;
            }
            pauses.push(asked.elapsed());
            let asked = Instant::now();
            self.transfers.resume_transfer(id).unwrap();
            self.wait_for(id, |d| {
                !matches!(
                    d.job.status,
                    TransferStatus::Paused | TransferStatus::Preparing | TransferStatus::Queued
                )
            });
            println!(
                "  paused in {:?}, going again after {:?}",
                pauses.last(),
                asked.elapsed()
            );
        }
        assert!(!pauses.is_empty());
        self.wait_for(id, ended)
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        // Only the folder this test made: its name holds a new id.
        assert!(self.folder.starts_with("/sdcard/hd-pause-"));
        let command = format!("rm -rf {}", self.folder);
        if let Err(error) = self.devices.adb_runner().shell_status_within(
            &self.serial,
            &command,
            Duration::from_secs(120),
        ) {
            println!("{} stays on the device: {error}", self.folder);
        }
    }
}

fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let name = path.strip_prefix(root).unwrap();
                let bytes = std::fs::read(&path).unwrap();
                found.insert(name.to_string_lossy().into_owned(), bytes);
            }
        }
    }
    found
}

#[test]
#[ignore = "needs a device"]
fn a_folder_moves_there_and_back_with_pauses() {
    there_and_back(TransferMode::Move);
}

#[test]
#[ignore = "needs a device"]
fn a_folder_is_copied_there_and_back_with_pauses() {
    there_and_back(TransferMode::Copy);
}

fn there_and_back(mode: TransferMode) {
    let bench = Bench::new();
    let source = bench.dir.path().join("G");
    for i in 0..5_000usize {
        let folder = source.join(format!("d{}", i / 250));
        std::fs::create_dir_all(&folder).unwrap();
        let bytes: Vec<u8> = (0..500 + (i * 7_919) % 30_000)
            .map(|b| ((b * 31) ^ (i * 17)) as u8)
            .collect();
        std::fs::write(folder.join(format!("f{i}.bin")), bytes).unwrap();
    }
    std::fs::write(source.join("big.bin"), vec![3u8; 40 << 20]).unwrap();
    let original = tree(&source);
    let check = |done: TransferDetailDto, way: &str| {
        let report = done.report.unwrap();
        assert_eq!(
            done.job.status,
            TransferStatus::Completed,
            "{way}: {:?}",
            report.issues
        );
        let removed = if mode == TransferMode::Move {
            original.len() as u64
        } else {
            0
        };
        assert_eq!(report.removed_originals, removed, "{way}");
        assert_eq!(report.sent_files, original.len() as u64, "{way}");
    };

    println!("to the device");
    let id = bench.start(
        bench.on_pc(&source),
        bench.on_device(bench.folder.clone()),
        mode,
    );
    check(bench.pause_often(id, 4), "to the device");
    assert_eq!(source.exists(), mode == TransferMode::Copy);

    println!("back to the PC");
    let back = bench.dir.path().join("back");
    std::fs::create_dir(&back).unwrap();
    let id = bench.start(
        bench.on_device(format!("{}/G", bench.folder)),
        bench.on_pc(&back),
        mode,
    );
    check(bench.pause_often(id, 4), "back to the PC");
    assert!(tree(&back.join("G")) == original);
}

#[test]
#[ignore = "needs a device"]
fn pause_now_cuts_a_big_file_off_and_resume_sends_it_again() {
    let bench = Bench::new();
    let source = bench.dir.path().join("big.bin");
    let bytes: Vec<u8> = (0..300usize << 20).map(|i| (i ^ (i >> 9)) as u8).collect();
    std::fs::write(&source, &bytes).unwrap();
    let back = bench.dir.path().join("back");
    std::fs::create_dir(&back).unwrap();
    let cut = |id| {
        bench.wait_for(id, |d| {
            d.progress.as_ref().is_some_and(|p| p.sent_bytes > 20 << 20)
        });
        bench.transfers.pause_transfer(id, false).unwrap();
        let pausing = bench.wait_for(id, |d| {
            d.progress
                .as_ref()
                .is_some_and(|p| p.pausing && p.pause_seconds.is_some())
        });
        assert_eq!(pausing.job.status, TransferStatus::Running);
        assert!(pausing.job.pausing);
        println!(
            "  the file says {:?} s",
            pausing.progress.unwrap().pause_seconds
        );
        let asked = Instant::now();
        bench.transfers.pause_transfer(id, true).unwrap();
        bench.wait_for(id, |d| d.job.status == TransferStatus::Paused);
        println!("  cut off in {:?}", asked.elapsed());
        assert!(asked.elapsed() < Duration::from_secs(2));
        bench.transfers.resume_transfer(id).unwrap();
        let done = bench.wait_for(id, |d| !d.job.status.is_active());
        assert_eq!(
            done.job.status,
            TransferStatus::Completed,
            "{:?}",
            done.report
        );
    };
    let there = bench.on_device(bench.folder.clone());
    println!("to the device");
    cut(bench.start(bench.on_pc(&source), there, TransferMode::Copy));
    println!("back to the PC");
    let there = bench.on_device(format!("{}/big.bin", bench.folder));
    cut(bench.start(there, bench.on_pc(&back), TransferMode::Copy));
    assert!(std::fs::read(back.join("big.bin")).unwrap() == bytes);
}

fn small_files(folder: &Path, count: usize, seed: usize) {
    for i in 0..count {
        let sub = folder.join(format!("d{}", i / 250));
        std::fs::create_dir_all(&sub).unwrap();
        let bytes: Vec<u8> = (0..500 + (i * 7_919) % 30_000)
            .map(|b| ((b * 31) ^ ((i + seed) * 17)) as u8)
            .collect();
        std::fs::write(sub.join(format!("f{i}.bin")), bytes).unwrap();
    }
}

#[test]
#[ignore = "needs a device"]
fn times_three_copies_at_once() {
    let bench = Bench::new();
    let root = bench.dir.path();
    for (i, name) in ["S1", "S2", "S3"].into_iter().enumerate() {
        small_files(&root.join(name), 2_100, i);
    }
    for name in ["L1", "L2", "L3"] {
        std::fs::create_dir(root.join(name)).unwrap();
        std::fs::write(root.join(name).join("big.bin"), vec![7u8; 100 << 20]).unwrap();
    }
    let ended = |d: &TransferDetailDto| !d.job.status.is_active();
    // One set for each run, so none takes many minutes: small, large, or mixed.
    let names = match std::env::var("COPYHARE_TEST_SET").as_deref() {
        Ok("large") => ["L1", "L2", "L3"],
        Ok("mixed") => ["L1", "S1", "S2"],
        _ => ["S1", "S2", "S3"],
    };
    let copy = |name: &str, way: &str| {
        let folder = format!("{}/{}{way}/{name}", bench.folder, names.concat());
        bench.start(
            bench.on_pc(&root.join(name)),
            bench.on_device(folder),
            TransferMode::Copy,
        )
    };
    let started = Instant::now();
    for name in names {
        bench.wait_for(copy(name, "-one"), ended);
        println!("  {name} done after {:.1?}", started.elapsed());
    }
    let one_by_one = started.elapsed();
    let started = Instant::now();
    let ids = names.map(|name| copy(name, "-all"));
    for id in ids {
        let done = bench.wait_for(id, ended);
        assert_eq!(
            done.job.status,
            TransferStatus::Completed,
            "{:?}",
            done.report
        );
        println!("  at once: one more done after {:.1?}", started.elapsed());
    }
    println!(
        "{names:?}: one by one {one_by_one:.1?}, at once {:.1?}",
        started.elapsed()
    );
}

#[test]
#[ignore = "needs a device"]
fn copies_at_once_do_not_disturb_each_other() {
    let bench = Bench::new();
    let root = bench.dir.path();
    let names = ["A", "B", "C", "D"];
    for (i, name) in names.into_iter().enumerate() {
        small_files(&root.join(name), 1_200, i);
    }
    let status = |id: Uuid| bench.transfers.get_transfer(id).unwrap().job.status;
    let running = |d: &TransferDetailDto| d.job.status == TransferStatus::Running;
    let ids = names.map(|name| {
        bench.start(
            bench.on_pc(&root.join(name)),
            bench.on_device(format!("{}/{name}", bench.folder)),
            TransferMode::Copy,
        )
    });
    assert_eq!(status(ids[3]), TransferStatus::Queued, "three at once");
    for id in &ids[..3] {
        bench.wait_for(*id, running);
    }
    bench.transfers.pause_transfer(ids[0], false).unwrap();
    bench.wait_for(ids[0], |d| d.job.status == TransferStatus::Paused);
    bench.wait_for(ids[3], |d| d.job.status != TransferStatus::Queued);
    bench.transfers.cancel_transfer(ids[1]).unwrap();
    assert_eq!(status(ids[1]), TransferStatus::Cancelled);
    assert_eq!(status(ids[2]), TransferStatus::Running);
    bench.transfers.resume_transfer(ids[0]).unwrap();
    let done = |id: Uuid| {
        let done = bench.wait_for(id, |d| !d.job.status.is_active());
        assert_eq!(
            done.job.status,
            TransferStatus::Completed,
            "{:?}",
            done.report
        );
    };
    [ids[0], ids[2], ids[3]].into_iter().for_each(done);

    let back = root.join("back");
    let whole = ["A", "C", "D"];
    let ids = whole.map(|name| {
        std::fs::create_dir_all(back.join(name)).unwrap();
        bench.start(
            bench.on_device(format!("{0}/{name}/{name}", bench.folder)),
            bench.on_pc(&back.join(name)),
            TransferMode::Copy,
        )
    });
    ids.into_iter().for_each(done);
    for name in whole {
        assert!(
            tree(&back.join(name).join(name)) == tree(&root.join(name)),
            "{name}"
        );
    }
}

/// Two copies share the cable equally, one can go first, and a limit holds, while the files go on.
#[test]
#[ignore = "needs COPYHARE_TEST_SERIAL"]
fn speeds_follow_the_choice() {
    let bench = Bench::new();
    let root = bench.dir.path();
    let ids = ["P1", "P2"].map(|name| {
        std::fs::create_dir(root.join(name)).unwrap();
        for i in 0..90 {
            std::fs::write(
                root.join(name).join(format!("{i}.bin")),
                vec![i as u8; 20 << 20],
            )
            .unwrap();
        }
        name
    });
    let ids = ids.map(|name| {
        let to = bench.on_device(format!("{}/{name}", bench.folder));
        bench.start(bench.on_pc(&root.join(name)), to, TransferMode::Copy)
    });
    let sent = |id| {
        let detail = bench.transfers.get_transfer(id).unwrap();
        assert!(detail.job.status.is_active(), "ended too soon");
        detail.progress.map_or(0, |p| p.sent_bytes)
    };
    // Two seconds for a choice to take hold, then the speeds of the next six in MB/s.
    let measure = |what: &str| {
        std::thread::sleep(Duration::from_secs(2));
        let (before, started) = (ids.map(sent), Instant::now());
        std::thread::sleep(Duration::from_secs(6));
        let seconds = started.elapsed().as_secs_f64();
        let after = ids.map(sent);
        let speeds = [0, 1].map(|i| (after[i] - before[i]) as f64 / 1e6 / seconds);
        println!(
            "  {what}: {:.1} and {:.1}, together {:.1}",
            speeds[0],
            speeds[1],
            speeds[0] + speeds[1]
        );
        speeds
    };
    let equal = measure("equal");
    bench.transfers.set_first(ids[1], true).unwrap();
    let second = measure("second goes first");
    bench.transfers.set_first(ids[0], true).unwrap();
    let first = measure("first goes first");
    bench.transfers.set_equal_speed().unwrap();
    bench.transfers.set_speed_limit(ids[0], 10_000_000).unwrap();
    let limited = measure("first limited to 10");
    bench.transfers.set_speed_limit(ids[0], 1_000_000).unwrap();
    let crawling = measure("first limited to 1");
    bench.transfers.set_equal_speed().unwrap();
    let again = measure("equal again");
    bench.transfers.set_speed_limit(ids[0], 1_000_000).unwrap();
    std::thread::sleep(Duration::from_secs(1));
    for id in ids {
        let asked = Instant::now();
        bench.transfers.cancel_transfer(id).unwrap();
        bench.wait_for(id, |d| !d.job.status.is_active());
        println!("  cancelled after {:.1?}", asked.elapsed());
        assert!(asked.elapsed() < Duration::from_secs(5));
    }
    let total = |s: [f64; 2]| s[0] + s[1];
    assert!((0.8..1.25).contains(&(equal[0] / equal[1])), "{equal:?}");
    // The device itself gets slower and faster, so equal is measured before and after.
    let usual = (total(equal) + total(again)) / 2.0;
    for (what, speeds) in [
        ("second", second),
        ("first", first),
        ("limited", limited),
        ("crawling", crawling),
    ] {
        println!(
            "  {what}: {:.0}% of the equal total",
            total(speeds) / usual * 100.0
        );
    }
    assert!(second[1] / total(second) > 0.7, "{second:?}");
    assert!(first[0] / total(first) > 0.7, "{first:?}");
    assert!((8.0..11.0).contains(&limited[0]), "{limited:?}");
    assert!(crawling[0] < 1.5, "{crawling:?}");
}

/// MB per second of two running copies over `seconds`, after a second for a choice to take hold.
fn speeds_of(bench: &Bench, ids: [Uuid; 2], seconds: u64) -> [f64; 2] {
    let sent = |id| {
        let detail = bench.transfers.get_transfer(id).unwrap();
        assert!(detail.job.status.is_active(), "ended too soon");
        detail.progress.map_or(0, |p| p.sent_bytes)
    };
    std::thread::sleep(Duration::from_secs(1));
    let (before, started) = (ids.map(sent), Instant::now());
    std::thread::sleep(Duration::from_secs(seconds));
    let seconds = started.elapsed().as_secs_f64();
    let after = ids.map(sent);
    [0, 1].map(|i| (after[i] - before[i]) as f64 / 1e6 / seconds)
}

#[test]
#[ignore = "needs COPYHARE_TEST_SERIAL"]
fn speeds_follow_the_choice_from_the_device() {
    let bench = Bench::new();
    let root = bench.dir.path();
    let names = ["Q1", "Q2"];
    for name in names {
        std::fs::create_dir(root.join(name)).unwrap();
        for i in 0..22 {
            let bytes = vec![i as u8; 20 << 20];
            std::fs::write(root.join(name).join(format!("{i}.bin")), bytes).unwrap();
        }
    }
    let there = names.map(|name| bench.on_device(format!("{}/{name}", bench.folder)));
    let ended = |d: &TransferDetailDto| !d.job.status.is_active();
    let sent = [0, 1].map(|i| {
        let from = bench.on_pc(&root.join(names[i]));
        bench.start(from, there[i].clone(), TransferMode::Copy)
    });
    for id in sent {
        bench.wait_for(id, ended);
    }
    let ids = names.map(|name| {
        let to = root.join("back").join(name);
        std::fs::create_dir_all(&to).unwrap();
        let from = bench.on_device(format!("{0}/{name}/{name}", bench.folder));
        bench.start(from, bench.on_pc(&to), TransferMode::Copy)
    });
    bench.transfers.set_first(ids[1], true).unwrap();
    let first = speeds_of(&bench, ids, 5);
    println!("  second goes first: {first:.1?}");
    bench.transfers.set_first(ids[1], false).unwrap();
    bench.transfers.set_speed_limit(ids[1], 5_000_000).unwrap();
    let limited = speeds_of(&bench, ids, 5);
    println!("  second limited to 5: {limited:.1?}");
    let later = speeds_of(&bench, ids, 5);
    println!("  and later: {later:.1?}");
    bench.transfers.set_equal_speed().unwrap();
    for (id, name) in ids.into_iter().zip(names) {
        let done = bench.wait_for(id, ended);
        assert_eq!(done.job.status, TransferStatus::Completed);
        assert!(tree(&root.join("back").join(name).join(name)) == tree(&root.join(name)));
    }
    assert!(first[1] / (first[0] + first[1]) > 0.65, "{first:?}");
    // What was already on the way still arrives at the old speed for a moment.
    assert!((3.5..6.5).contains(&later[1]), "{limited:?} {later:?}");
}

/// Prints the shares: with small files the device's storage decides, and going first changes little.
#[test]
#[ignore = "needs COPYHARE_TEST_SERIAL"]
fn small_files_arrive_whatever_the_choice() {
    let bench = Bench::new();
    let root = bench.dir.path();
    let ids = [("T1", 1), ("T2", 2)].map(|(name, seed)| {
        small_files(&root.join(name), 3_000, seed);
        let to = bench.on_device(format!("{}/{name}", bench.folder));
        bench.start(bench.on_pc(&root.join(name)), to, TransferMode::Copy)
    });
    let equal = speeds_of(&bench, ids, 3);
    println!("  equal: {equal:.2?}");
    bench.transfers.set_first(ids[1], true).unwrap();
    let first = speeds_of(&bench, ids, 3);
    println!("  second goes first: {first:.2?}");
    for id in ids {
        let done = bench.wait_for(id, |d| !d.job.status.is_active());
        assert_eq!(done.job.status, TransferStatus::Completed);
    }
}
