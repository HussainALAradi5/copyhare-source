//! Copies and moves from a device to the PC through `TransferService`. Everything happens in a new test folder
//! on the device, removed at the end. Run with a device attached:
//! `COPYHARE_TEST_SERIAL=<serial> COPYHARE_ADB=<adb.exe> cargo test -p copyhare-core --test device_pull -- --ignored --nocapture --test-threads=1`

use copyhare_core::config::Config;
use copyhare_core::constants::devices::ADB_POLL_INTERVAL;
use copyhare_core::dtos::devices::{LocationDto, LocationKind};
use copyhare_core::dtos::transfers::{NewTransferDto, TransferDetailDto};
use copyhare_core::enums::transfers::{
    ConflictPolicy, FileIssueKind, TransferMode, TransferStatus, VerifyMode,
};
use copyhare_core::errors::AppResult;
use copyhare_core::repositories::common::Database;
use copyhare_core::services::devices::{DeviceService, SystemSources};
use copyhare_core::services::transfers::TransferService;
use std::io::{Read, Write};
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
    _data: tempfile::TempDir,
}

impl Bench {
    fn new() -> Self {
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
        let bench = Self {
            serial,
            device_id: device.id,
            transfers: TransferService::new(db, devices.clone()),
            devices,
            folder: format!("/sdcard/hd-pull-{}", Uuid::now_v7()),
            _data: data,
        };
        bench.shell(&format!("mkdir -p {}", bench.folder));
        bench
    }

    fn try_shell(&self, command: &str) -> AppResult<String> {
        let (output, _) = self.devices.adb_runner().shell_status_within(
            &self.serial,
            command,
            Duration::from_secs(120),
        )?;
        Ok(output)
    }

    fn shell(&self, command: &str) -> String {
        self.try_shell(command).unwrap()
    }

    fn dto(&self, names: &[&str], target: &Path, mode: TransferMode) -> NewTransferDto {
        NewTransferDto {
            sources: names
                .iter()
                .map(|name| LocationDto {
                    kind: LocationKind::Device,
                    device_id: Some(self.device_id),
                    path: format!("{}/{name}", self.folder),
                })
                .collect(),
            destination: LocationDto {
                kind: LocationKind::Pc,
                device_id: None,
                path: target.to_string_lossy().into_owned(),
            },
            mode: Some(mode),
            policy: None,
            verify_mode: Some(VerifyMode::Hash),
            lanes: None,
            exclude: Vec::new(),
            skip_too_large: None,
            preset_id: None,
        }
    }

    fn run(&self, dto: NewTransferDto) -> TransferDetailDto {
        let started = self.transfers.plan_and_start(dto).unwrap();
        assert!(started.started, "{:?}", started.plan);
        self.wait(started.job.unwrap().id)
    }

    fn wait(&self, id: Uuid) -> TransferDetailDto {
        let until = Instant::now() + Duration::from_secs(300);
        loop {
            let detail = self.transfers.get_transfer(id).unwrap();
            if !detail.job.status.is_active() {
                return detail;
            }
            assert!(Instant::now() < until, "still {:?}", detail.job.status);
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        // Only the folder this test made: its name holds a new id.
        assert!(self.folder.starts_with("/sdcard/hd-pull-"));
        if let Err(error) = self.try_shell(&format!("rm -rf {}", self.folder)) {
            println!("{} stays on the device: {error}", self.folder);
        }
    }
}

fn count_files(folder: &Path) -> usize {
    std::fs::read_dir(folder)
        .unwrap()
        .flatten()
        .map(|e| {
            if e.path().is_dir() {
                count_files(&e.path())
            } else {
                1
            }
        })
        .sum()
}

#[test]
#[ignore = "needs a device"]
fn copies_names_folders_and_conflicts() {
    let bench = Bench::new();
    bench.shell(&format!(
        "cd {} && mkdir -p G/sub/empty 'G/صور 🎮' && for i in $(seq 1 600); do echo \"file $i\" > G/sub/$i.txt; done && echo q > \"G/it's\" && echo c > G/CON && echo d > G/dot. && echo m > G/-dash && : > G/zero && echo s > 'G/صور 🎮/a b.txt' && dd if=/dev/urandom of=G/big.bin bs=1048576 count=40 2>/dev/null && echo one > photo.jpg && touch -m -d '2020-01-02 03:04:05' G/zero",
        bench.folder
    ));
    let dir = tempfile::tempdir().unwrap();
    let done = bench.run(bench.dto(&["G", "photo.jpg"], dir.path(), TransferMode::Copy));
    let report = done.report.unwrap();
    println!("copy: {:?}, {} files", done.job.status, report.sent_files);
    assert_eq!(
        done.job.status,
        TransferStatus::CompletedWithIssues,
        "{:?}",
        report.issues
    );
    let mut renamed: Vec<(String, Option<String>)> = report
        .issues
        .iter()
        .inspect(|i| assert_eq!(i.kind, FileIssueKind::Renamed, "{i:?}"))
        .map(|i| (i.path.clone(), i.new_name.clone()))
        .collect();
    renamed.sort();
    assert_eq!(
        renamed,
        [
            ("G/CON".into(), Some("CON_".into())),
            ("G/dot.".into(), Some("dot".into()))
        ]
    );
    let root = dir.path().join("G");
    assert_eq!(count_files(&root), 607);
    assert!(root.join("sub/empty").is_dir());
    assert_eq!(std::fs::read(root.join("صور 🎮/a b.txt")).unwrap(), b"s\n");
    assert_eq!(
        std::fs::read(root.join("sub/77.txt")).unwrap(),
        b"file 77\n"
    );
    let on_device: u64 = bench
        .shell(&format!("find {}/G/zero -printf %T@", bench.folder))
        .split('.')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let here = std::fs::metadata(root.join("zero"))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(
        here.duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs(),
        on_device
    );

    // Again: nothing to fetch. After one change on each side, only those two.
    let again = bench.run(bench.dto(&["G", "photo.jpg"], dir.path(), TransferMode::Copy));
    assert_eq!(again.job.sent_files, 0);
    assert_eq!(again.job.already_there_files, 608);
    std::fs::remove_file(root.join("sub/1.txt")).unwrap();
    bench.shell(&format!("echo longer > {}/G/sub/2.txt", bench.folder));
    let some = bench.run(bench.dto(&["G", "photo.jpg"], dir.path(), TransferMode::Copy));
    assert_eq!(some.job.sent_files, 2);
    assert_eq!(std::fs::read(root.join("sub/2.txt")).unwrap(), b"longer\n");

    let keep = NewTransferDto {
        policy: Some(ConflictPolicy::KeepBoth),
        ..bench.dto(&["G", "photo.jpg"], dir.path(), TransferMode::Copy)
    };
    bench.run(keep);
    assert_eq!(count_files(&dir.path().join("G (2)")), 607);
    assert!(dir.path().join("photo (2).jpg").is_file());
}

#[test]
#[ignore = "needs a device"]
fn moves_only_what_was_checked() {
    let bench = Bench::new();
    bench.shell(&format!(
        "cd {} && mkdir -p M/a/deep M/empty T && for i in $(seq 1 2300); do echo \"file $i\" > M/a/deep/$i.txt; done && echo x > T/CON && echo y > T/CON_ && echo z > T/z",
        bench.folder
    ));
    let dir = tempfile::tempdir().unwrap();
    let done = bench.run(bench.dto(&["M"], dir.path(), TransferMode::Move));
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
    assert_eq!(report.removed_originals, 2_300);
    assert_eq!(report.removed_folders, 4);
    assert_eq!(count_files(&dir.path().join("M")), 2_300);
    assert!(dir.path().join("M/empty").is_dir());
    let left = bench.shell(&format!("ls {}", bench.folder));
    assert_eq!(left.trim(), "T");

    // Two names that are the same on Windows both stay on the device.
    let done = bench.run(bench.dto(&["T"], dir.path(), TransferMode::Move));
    assert_eq!(done.job.status, TransferStatus::CompletedWithIssues);
    let left = bench.shell(&format!("ls {}/T", bench.folder));
    assert_eq!(left.split_whitespace().collect::<Vec<_>>(), ["CON", "CON_"]);
    assert_eq!(count_files(&dir.path().join("T")), 1);
}

/// The stream is broken by ending tar on the device in the middle. Not with `adb reconnect`: on the AYN Thor
/// that stops ADB until the cable is pulled.
#[test]
#[ignore = "needs a device"]
fn a_move_goes_on_after_a_broken_stream() {
    let bench = Bench::new();
    bench.shell(&format!(
        "cd {} && mkdir L && dd if=/dev/urandom of=L/0 bs=1048576 count=3 2>/dev/null && for i in $(seq 1 149); do cp L/0 L/$i && echo $i >> L/$i; done; mkdir S; for i in $(seq 1 60); do echo $i > S/$i; done",
        bench.folder
    ));
    let sums = bench.shell(&format!("cd {}/L && sha256sum *", bench.folder));
    let dir = tempfile::tempdir().unwrap();
    let started = bench
        .transfers
        .plan_and_start(bench.dto(&["L", "S"], dir.path(), TransferMode::Move))
        .unwrap();
    let id = started.job.unwrap().id;
    let devices = bench.devices.clone();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let watch = {
        let stop = stop.clone();
        std::thread::spawn(move || {
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                devices.poll();
                std::thread::sleep(ADB_POLL_INTERVAL);
            }
        })
    };
    let until = Instant::now() + Duration::from_secs(60);
    while bench.transfers.get_transfer(id).unwrap().job.sent_files < 40 {
        assert!(Instant::now() < until, "nothing arrives");
        std::thread::sleep(Duration::from_millis(50));
    }
    bench.shell("pkill -9 -x tar");
    let done = bench.wait(id);
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    watch.join().unwrap();
    let report = done.report.unwrap();
    println!(
        "cut: {:?}, resumes {}, removed {}, issues {:?}",
        done.job.status, report.resumes, report.removed_originals, report.issues
    );
    assert_eq!(done.job.status, TransferStatus::Completed);
    assert!(report.resumes >= 1, "the stream was not broken");
    assert_eq!(count_files(dir.path()), 210, "no part file stays");
    for line in sums.lines() {
        let (sum, name) = line.split_once("  ").unwrap();
        let path = dir.path().join("L").join(name);
        assert_eq!(
            copyhare_core::engines::transfers::verifier::sha256_file(&path.to_string_lossy())
                .as_deref(),
            Some(sum),
            "{name}"
        );
    }
    assert_eq!(bench.shell(&format!("ls {}", bench.folder)).trim(), "");
}

/// 10,000 files of 24 KB, with one, three, and four lanes in turn and back.
#[test]
#[ignore = "needs a device; measures"]
fn times_many_small_files() {
    let bench = Bench::new();
    bench.shell(&format!(
        "cd {} && mkdir N && dd if=/dev/urandom bs=1048576 count=235 2>/dev/null | head -c 245760000 | (cd N && split -b 24576 -a 4 - f)",
        bench.folder
    ));
    let names = bench.shell(&format!("cd {}/N && ls -1", bench.folder));
    let names: Vec<&str> = names.lines().collect();
    // The same connections and lists as a copy with three lanes, with the archive thrown away.
    let only_read = || {
        let started = Instant::now();
        std::thread::scope(|scope| {
            for part in names.chunks(names.len().div_ceil(3)) {
                let bench = &bench;
                scope.spawn(move || {
                    let list = part.join("\n") + "\n";
                    let command = format!(
                        "cd {}/N && head -c {} | tar -cf - -T -",
                        bench.folder,
                        list.len()
                    );
                    let runner = bench.devices.adb_runner();
                    let wait = Duration::from_secs(60);
                    let socket = runner.exec_duplex(&bench.serial, &command, wait).unwrap();
                    (&socket).write_all(list.as_bytes()).unwrap();
                    let mut buffer = vec![0u8; 1 << 20];
                    let mut total = 0;
                    loop {
                        let count = (&socket).read(&mut buffer).unwrap();
                        if count == 0 {
                            break;
                        }
                        total += count;
                    }
                    let answer = String::from_utf8_lossy(&buffer[..200.min(total)]);
                    assert!(total > list.len() * 1000, "{total} bytes: {answer}");
                });
            }
        });
        let seconds = started.elapsed().as_secs_f64();
        println!(
            "only reading, 3 streams: {seconds:.1} s, {:.1} MB/s",
            245.76 / seconds
        );
    };
    for lanes in [3, 1, 4, 3] {
        only_read();
        let asked = Instant::now();
        let dir = tempfile::tempdir().unwrap();
        let done = bench.run(NewTransferDto {
            lanes: Some(lanes),
            verify_mode: Some(VerifyMode::Size),
            ..bench.dto(&["N"], dir.path(), TransferMode::Copy)
        });
        let report = done.report.unwrap();
        println!(
            "{lanes} lanes: {} files, {:.1} s with planning, {:.1} s, {:.1} MB/s, {:?}",
            report.sent_files,
            asked.elapsed().as_secs_f64(),
            report.duration_ms as f64 / 1000.0,
            report.average_speed as f64 / 1e6,
            report.bottleneck
        );
        assert_eq!(done.job.status, TransferStatus::Completed);
        assert_eq!(count_files(dir.path()), 10_000);
    }
}

/// One file over 1 GB, checked by content.
#[test]
#[ignore = "needs a device; measures"]
fn times_one_big_file() {
    let bench = Bench::new();
    bench.shell(&format!(
        "dd if=/dev/urandom of={}/big.iso bs=1048576 count=1100 2>/dev/null",
        bench.folder
    ));
    let dir = tempfile::tempdir().unwrap();
    let done = bench.run(bench.dto(&["big.iso"], dir.path(), TransferMode::Copy));
    let report = done.report.unwrap();
    println!(
        "big file: {:.1} s with SHA-256, {:.1} MB/s",
        report.duration_ms as f64 / 1000.0,
        report.average_speed as f64 / 1e6
    );
    assert_eq!(done.job.status, TransferStatus::Completed);
}
