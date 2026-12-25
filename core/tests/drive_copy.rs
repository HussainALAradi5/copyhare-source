//! Copies and moves between folders and drives of this PC through `TransferService`, only in new test folders.
//! The tests inside one drive always run. Those between two drives need the folder of a second drive:
//! `COPYHARE_TEST_TARGET=D:\ cargo test -p copyhare-core --test drive_copy -- --ignored --nocapture --test-threads=1`
#![cfg(windows)]

use copyhare_core::config::Config;
use copyhare_core::dtos::devices::{LocationDto, LocationKind};
use copyhare_core::dtos::history::{HistoryQueryDto, HistoryResult, ReportFormat};
use copyhare_core::dtos::transfers::{NewTransferDto, TransferDetailDto};
use copyhare_core::engines::transfers::lane_runner::{LaneContext, LaneCounters};
use copyhare_core::engines::transfers::local_copier::run_copy_lane;
use copyhare_core::engines::transfers::pull_lane::create_folders;
use copyhare_core::engines::transfers::scanner::scan_source;
use copyhare_core::enums::devices::connection::LinkSpeed;
use copyhare_core::enums::transfers::{ConflictPolicy, TransferMode, TransferStatus, VerifyMode};
use copyhare_core::events::common::EventSink;
use copyhare_core::integrations::windows::UsbAndroid;
use copyhare_core::models::transfers::CopyWay;
use copyhare_core::repositories::common::Database;
use copyhare_core::services::devices::{DeviceService, DeviceSources};
use copyhare_core::services::history::HistoryService;
use copyhare_core::services::settings::SettingsService;
use copyhare_core::services::transfers::TransferService;
use copyhare_core::transports::adb::AdbRunner;
use copyhare_core::transports::disk::{DriveInfo, flush_drive, list_drives, read_drive};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};
use uuid::Uuid;

/// The PC's real drives without any device; `hidden` plays the drive that was pulled out.
#[derive(Clone, Default)]
struct Drives {
    hidden: Arc<Mutex<Option<String>>>,
    /// A second letter for a folder (`SecondLetter`); Windows does not list it as a drive of its own.
    lent: Option<String>,
}

impl DeviceSources for Drives {
    fn usb_androids(&self) -> Vec<UsbAndroid> {
        Vec::new()
    }
    fn drives(&self) -> Vec<DriveInfo> {
        let hidden = self.hidden.lock().unwrap().clone();
        list_drives()
            .into_iter()
            .chain(self.lent.iter().filter_map(|root| self.drive(root)))
            .filter(|d| Some(&d.root) != hidden.as_ref())
            .collect()
    }
    fn drive(&self, root: &str) -> Option<DriveInfo> {
        if self.lent.as_deref() != Some(root) {
            return read_drive(root);
        }
        let folder = std::env::temp_dir();
        let real = read_drive(folder.to_str()?.get(..3)?)?;
        Some(DriveInfo {
            root: root.to_string(),
            volume_serial: "0000TEST".into(),
            ..real
        })
    }
    fn link_speed(&self, _device: &UsbAndroid) -> LinkSpeed {
        LinkSpeed::Unknown
    }
    fn server_version(&self) -> Option<u32> {
        None
    }
}

struct Bench {
    devices: Arc<DeviceService>,
    transfers: Arc<TransferService>,
    drives: Drives,
    db: Arc<Database>,
    dir: tempfile::TempDir,
}

fn folder(path: &Path) -> LocationDto {
    LocationDto {
        kind: LocationKind::Pc,
        device_id: None,
        path: path.to_string_lossy().into_owned(),
    }
}

impl Bench {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("from")).unwrap();
        std::fs::create_dir(dir.path().join("to")).unwrap();
        let bench = Self::open(dir, Arc::new(Database::open_in_memory().unwrap()));
        bench.devices.poll();
        bench
    }

    /// The app started again; the drives are not listed yet.
    fn restart(self) -> Self {
        let Self { db, dir, .. } = self;
        let bench = Self::open(dir, db);
        bench.transfers.recover_interrupted().unwrap();
        bench
    }

    fn open(dir: tempfile::TempDir, db: Arc<Database>) -> Self {
        let config = Config {
            data_dir: dir.path().join("data"),
            adb_path: None,
            log_level: "info".into(),
            max_lanes: 8,
        };
        let drives = Drives {
            lent: std::env::var(LENT_LETTER).ok(),
            ..Drives::default()
        };
        let devices = Arc::new(DeviceService::new(
            &config,
            db.clone(),
            Box::new(drives.clone()),
        ));
        Self {
            transfers: TransferService::new(db.clone(), devices.clone()),
            devices,
            drives,
            db,
            dir,
        }
    }

    fn dto(&self, sources: &[&Path], target: &Path, mode: TransferMode) -> NewTransferDto {
        NewTransferDto {
            sources: sources.iter().map(|s| folder(s)).collect(),
            destination: folder(target),
            mode: Some(mode),
            policy: None,
            verify_mode: Some(VerifyMode::Hash),
            lanes: None,
            exclude: Vec::new(),
            skip_too_large: None,
            preset_id: None,
        }
    }

    fn settings(&self) -> SettingsService {
        SettingsService::new(
            self.db.clone(),
            self.devices.clone(),
            self.transfers.clone(),
            Arc::new(HistoryService::new(self.transfers.clone())),
        )
    }

    /// Pulls the drive out, or plugs it in again.
    fn pull(&self, drive: Option<&Path>) {
        let root = drive.map(|path| path.to_string_lossy()[..3].to_ascii_uppercase());
        *self.drives.hidden.lock().unwrap() = root;
        for _ in 0..5 {
            self.devices.poll();
        }
    }

    fn run(&self, dto: NewTransferDto) -> TransferDetailDto {
        let started = self.transfers.plan_and_start(dto).unwrap();
        assert!(started.started, "{:?}", started.plan);
        self.wait(started.job.unwrap().id)
    }

    fn status(&self, id: Uuid) -> TransferStatus {
        self.transfers.get_transfer(id).unwrap().job.status
    }

    fn wait_for(&self, id: Uuid, wanted: impl Fn(TransferStatus) -> bool) -> TransferStatus {
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            let status = self.status(id);
            if wanted(status) {
                return status;
            }
            assert!(Instant::now() < until, "still {status:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Pauses and resumes until the job ends or was paused ten times; how often, and the longest wait.
    fn pause_often(&self, id: Uuid, now: bool) -> (u32, Duration) {
        let (mut pauses, mut longest) = (0, Duration::ZERO);
        while pauses < 10 {
            let status = self.wait_for(id, |s| s == TransferStatus::Running || !s.is_active());
            if !status.is_active() {
                break;
            }
            std::thread::sleep(Duration::from_millis(60));
            let asked = Instant::now();
            // Refused when it is checking or done by now.
            if self.transfers.pause_transfer(id, now).is_err() {
                break;
            }
            let status = self.wait_for(id, |s| s == TransferStatus::Paused || !s.is_active());
            if status != TransferStatus::Paused {
                break;
            }
            longest = longest.max(asked.elapsed());
            pauses += 1;
            self.transfers.resume_transfer(id).unwrap();
        }
        (pauses, longest)
    }

    fn wait(&self, id: Uuid) -> TransferDetailDto {
        let until = Instant::now() + Duration::from_secs(120);
        loop {
            let detail = self.transfers.get_transfer(id).unwrap();
            if !detail.job.status.is_active() {
                return detail;
            }
            assert!(Instant::now() < until, "still {:?}", detail.job.status);
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

const LENT_LETTER: &str = "COPYHARE_TEST_LENT_LETTER";

/// A drive letter that leads to a folder, so a move goes "to another drive" on a PC with one: it copies,
/// checks, and then removes the originals.
struct SecondLetter {
    letter: String,
    _turn: std::sync::MutexGuard<'static, ()>,
}

/// One test at a time looks for a free letter and uses it.
static ONE_LETTER: Mutex<()> = Mutex::new(());

impl SecondLetter {
    fn new(folder: &Path) -> Self {
        let turn = ONE_LETTER.lock().unwrap_or_else(|e| e.into_inner());
        let free = ('G'..='Z').rev().map(|letter| format!("{letter}:"));
        let letter = free
            .into_iter()
            .find(|l| !Path::new(&format!("{l}\\")).exists());
        let letter = Self {
            letter: letter.unwrap(),
            _turn: turn,
        };
        letter.subst(folder.as_os_str());
        letter
    }

    fn subst(&self, what: &std::ffi::OsStr) {
        let done = std::process::Command::new("subst")
            .arg(&self.letter)
            .arg(what)
            .status();
        assert!(done.unwrap().success());
    }

    fn root(&self) -> String {
        format!("{}\\", self.letter)
    }
}

impl Drop for SecondLetter {
    fn drop(&mut self) {
        self.subst("/D".as_ref());
    }
}

#[test]
fn a_letter_that_leads_to_a_folder_is_not_a_drive() {
    let folder = tempfile::tempdir().unwrap();
    let letter = SecondLetter::new(folder.path());
    assert!(Path::new(&letter.root()).exists());
    assert!(list_drives().iter().all(|d| d.root != letter.root()));
}

const KILLED_FOLDER: &str = "COPYHARE_TEST_KILLED";
const KILLED_TARGET: &str = "COPYHARE_TEST_KILLED_TARGET";
const KILLED_MODE: &str = "COPYHARE_TEST_KILLED_MODE";

/// Not a test of its own: the program `kill_until_done` starts and kills.
#[test]
#[ignore = "started by the tests that kill it"]
fn one_run_of_a_killed_copy() {
    let Ok(folder) = std::env::var(KILLED_FOLDER) else {
        return;
    };
    let folder = Path::new(&folder);
    let target = std::env::var(KILLED_TARGET).unwrap();
    let mode = match std::env::var(KILLED_MODE).unwrap().as_str() {
        "move" => TransferMode::Move,
        _ => TransferMode::Copy,
    };
    let (db, damaged) = Database::open_or_start_new(&folder.join("copyhare.db")).unwrap();
    assert!(damaged.is_none(), "the database survives");
    let own = tempfile::tempdir_in(folder).unwrap();
    let bench = Bench::open(own, Arc::new(db));
    bench.transfers.recover_interrupted().unwrap();
    bench.devices.poll();
    let id = match bench.transfers.get_queue().unwrap().first() {
        None => {
            let dto = bench.dto(&[&folder.join("from/G")], Path::new(&target), mode);
            let job = bench.transfers.plan_and_start(dto).unwrap().job.unwrap();
            // Slow enough to be killed in every step.
            let _ = bench.transfers.set_speed_limit(job.id, 12_000_000);
            job.id
        }
        Some(job) => {
            assert_eq!(job.status, TransferStatus::Paused);
            bench.transfers.resume_transfer(job.id).unwrap().id
        }
    };
    println!("running");
    let done = bench.wait(id);
    assert_eq!(done.job.status, TransferStatus::Completed, "{done:?}");
}

/// Kills CopyHare in the middle again and again, each time a little later, until one run ends by itself.
/// After every kill each file is whole at the source or at the target.
fn kill_until_done(target: &Path, mode: &str) {
    use std::io::{BufRead, BufReader};
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("from/G");
    make_tree(&from, 900, 24 << 20);
    let original = tree(&from);
    let to = target.join("G");
    let mut kills = 0;
    loop {
        assert!(kills < 60, "it never ends");
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "one_run_of_a_killed_copy",
                "--ignored",
                "--nocapture",
            ])
            .env(KILLED_FOLDER, dir.path())
            .env(KILLED_TARGET, target)
            .env(KILLED_MODE, mode)
            .env(LENT_LETTER, target)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let running = lines.any(|line| line.unwrap().ends_with("running"));
        if running {
            std::thread::sleep(Duration::from_millis(kills * kills * 4));
        }
        if child.try_wait().unwrap().is_some() {
            assert!(child.wait().unwrap().success());
            break;
        }
        child.kill().unwrap();
        child.wait().unwrap();
        kills += 1;
        let here = if from.exists() {
            tree(&from)
        } else {
            BTreeMap::new()
        };
        let there = if to.exists() {
            tree(&to)
        } else {
            BTreeMap::new()
        };
        for (name, file) in &original {
            let whole = |place: &BTreeMap<_, _>| place.get(name).map(|found| found == file);
            assert_ne!(
                whole(&here),
                Some(false),
                "{name} was changed at the source"
            );
            assert_ne!(whole(&there), Some(false), "{name} is half at the target");
            assert!(
                here.contains_key(name) || there.contains_key(name),
                "{name} is lost"
            );
        }
        assert!(mode == "move" || here.len() == original.len());
    }
    assert!(
        tree(&to) == original,
        "everything arrived, and no part file stayed"
    );
    assert_eq!(from.exists(), mode != "move");
    println!("{mode}: killed {kills} times");
    assert!(kills > 3, "only {kills} kills");
}

#[test]
fn a_killed_copy_loses_nothing_and_goes_on() {
    let to = tempfile::tempdir().unwrap();
    kill_until_done(to.path(), "copy");
}

#[test]
fn a_killed_move_loses_nothing_and_goes_on() {
    let to = tempfile::tempdir().unwrap();
    kill_until_done(to.path(), "move");
}

#[test]
fn a_killed_move_between_drives_loses_nothing_and_goes_on() {
    let folder = tempfile::tempdir().unwrap();
    let letter = SecondLetter::new(folder.path());
    kill_until_done(Path::new(&letter.root()), "move");
}

/// Panics once, at the first progress: a mistake in the middle of a copy.
struct PanicsOnce(AtomicBool);

impl EventSink for PanicsOnce {
    fn emit(&self, event: &str, _envelope: serde_json::Value) {
        if event == "transfers://progress" && !self.0.swap(true, Ordering::Relaxed) {
            panic!("on purpose");
        }
    }
}

#[test]
fn a_mistake_in_one_copy_ends_only_that_copy_and_retry_finishes_it() {
    let bench = Bench::new();
    bench
        .transfers
        .set_sink(Arc::new(PanicsOnce(AtomicBool::new(false))));
    let from = bench.dir.path().join("from").join("G");
    for i in 0..20 {
        write(&from.join(format!("{i}")), &[i; 5000]);
    }
    let to = bench.dir.path().join("to");
    let start = |mode| {
        let dto = bench.dto(&[&from], &to, mode);
        bench.transfers.plan_and_start(dto).unwrap().job.unwrap().id
    };
    let id = start(TransferMode::Move);
    let ended = bench.wait(id);
    assert_eq!(ended.job.status, TransferStatus::Failed);
    assert_eq!(ended.job.error_code.as_deref(), Some("INTERNAL_ERROR"));
    bench.transfers.resume_transfer(id).unwrap();
    assert_eq!(bench.wait(id).job.status, TransferStatus::Completed);
    for i in 0..20u8 {
        assert_eq!(
            std::fs::read(to.join("G").join(format!("{i}"))).unwrap(),
            [i; 5000]
        );
    }
}

fn write(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
    let time = UNIX_EPOCH + Duration::from_secs(1_577_934_245 + bytes.len() as u64);
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(time).unwrap();
}

/// `count` small files in folders of 100, an empty folder, a marked download, and one big file.
fn make_tree(root: &Path, count: usize, big: usize) {
    for i in 0..count {
        let bytes: Vec<u8> = (0..1_000 + (i * 7_919) % 47_000)
            .map(|b| ((b * 31) ^ (i * 17)) as u8)
            .collect();
        write(&root.join(format!("d{}/f{i}.bin", i / 100)), &bytes);
    }
    std::fs::create_dir_all(root.join("empty")).unwrap();
    write(&root.join("صور/setup.exe"), b"MZ");
    std::fs::write(root.join("صور/setup.exe:Zone.Identifier"), MARK).unwrap();
    if big > 0 {
        write(&root.join("big.bin"), &vec![5u8; big]);
    }
}

const MARK: &str = "[ZoneTransfer]\r\nZoneId=3\r\n";

/// Every file below `root`: its contents and time.
fn tree(root: &Path) -> BTreeMap<String, (Vec<u8>, u64)> {
    let mut found = BTreeMap::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let time = entry.metadata().unwrap().modified().unwrap();
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let seconds = time.duration_since(UNIX_EPOCH).unwrap().as_secs();
            found.insert(name, (std::fs::read(&path).unwrap(), seconds));
        }
    }
    found
}

/// Copy, resume, change, conflict choices, and move from `from` to `to`.
fn copies_and_moves(bench: &Bench, from: &Path, to: &Path) {
    let source = from.join("G");
    make_tree(&source, 300, 40 << 20);
    let original = tree(&source);
    let dto = |mode| bench.dto(&[&source], to, mode);

    let done = bench.run(dto(TransferMode::Copy));
    assert_eq!(
        done.job.status,
        TransferStatus::Completed,
        "{:?}",
        done.report
    );
    assert_eq!(done.report.unwrap().sent_files, original.len() as u64);
    assert!(tree(&to.join("G")) == original);
    assert!(to.join("G/empty").is_dir());
    let mark = std::fs::read_to_string(to.join("G/صور/setup.exe:Zone.Identifier")).unwrap();
    assert_eq!(mark, MARK);

    // Existing files ask first; Resume sends only what changed.
    let planned = bench
        .transfers
        .plan_and_start(dto(TransferMode::Copy))
        .unwrap();
    let detail = bench.wait(planned.job.unwrap().id);
    assert_eq!(detail.report.unwrap().sent_files, 0);
    write(&source.join("d0/f1.bin"), b"changed");
    let resumed = bench.run(NewTransferDto {
        policy: Some(ConflictPolicy::Resume),
        ..dto(TransferMode::Copy)
    });
    assert_eq!(resumed.report.unwrap().sent_files, 1);
    let original = tree(&source);
    assert!(tree(&to.join("G")) == original);

    bench.run(NewTransferDto {
        policy: Some(ConflictPolicy::KeepBoth),
        ..dto(TransferMode::Copy)
    });
    assert!(tree(&to.join("G (2)")) == original);

    // The move finds most files there already, checks them, and removes the originals.
    std::fs::remove_file(to.join("G/d0/f2.bin")).unwrap();
    let moved = bench.run(NewTransferDto {
        policy: Some(ConflictPolicy::Resume),
        ..dto(TransferMode::Move)
    });
    let report = moved.report.unwrap();
    assert_eq!(moved.job.status, TransferStatus::Completed, "{report:?}");
    assert_eq!(report.removed_originals, original.len() as u64);
    assert_eq!(report.kept_originals, 0);
    assert!(!source.exists());
    assert!(tree(&to.join("G")) == original);
}

#[test]
fn copies_and_moves_inside_one_drive() {
    let bench = Bench::new();
    copies_and_moves(
        &bench,
        &bench.dir.path().join("from"),
        &bench.dir.path().join("to"),
    );
}

#[test]
fn a_copy_paused_again_and_again_sends_every_file_once() {
    let bench = Bench::new();
    let (from, to) = (bench.dir.path().join("from"), bench.dir.path().join("to"));
    make_tree(&from.join("G"), 3_000, 0);
    let original = tree(&from.join("G"));
    let started = bench
        .transfers
        .plan_and_start(bench.dto(&[&from.join("G")], &to, TransferMode::Copy))
        .unwrap();
    let id = started.job.unwrap().id;
    let (pauses, longest) = bench.pause_often(id, false);
    let done = bench.wait(id);
    let report = done.report.unwrap();
    println!("{pauses} pauses, the longest took {longest:?}");
    assert!(pauses > 0);
    assert!(longest < Duration::from_secs(2), "{longest:?}");
    assert_eq!(done.job.status, TransferStatus::Completed, "{report:?}");
    assert_eq!(report.sent_files, original.len() as u64);
    assert!(tree(&to.join("G")) == original);
}

#[test]
fn quitting_keeps_running_and_queued_copies_for_the_next_start() {
    let bench = Bench::new();
    let (from, to) = (bench.dir.path().join("from"), bench.dir.path().join("to"));
    let mut ids = Vec::new();
    for name in ["A", "B", "C"] {
        make_tree(&from.join(name), 1_500, 0);
    }
    for name in ["A", "B", "C"] {
        let dto = bench.dto(&[&from.join(name)], &to, TransferMode::Copy);
        ids.push(bench.transfers.plan_and_start(dto).unwrap().job.unwrap().id);
    }
    // The user pauses A, so B starts.
    bench.wait_for(ids[0], |s| s == TransferStatus::Running);
    bench.transfers.pause_transfer(ids[0], false).unwrap();
    bench.wait_for(ids[1], |s| s == TransferStatus::Running);
    assert_eq!(bench.transfers.count_running(), 1);
    bench.transfers.pause_all();
    assert_eq!(bench.transfers.count_running(), 0);
    assert_eq!(bench.status(ids[1]), TransferStatus::Paused);
    assert_eq!(bench.status(ids[2]), TransferStatus::Queued);

    let bench = bench.restart();
    let reason = |id| bench.transfers.get_transfer(id).unwrap().job.error_code;
    assert_eq!(reason(ids[0]), None);
    assert_eq!(reason(ids[1]).as_deref(), Some("INTERRUPTED"));
    bench.devices.poll();
    assert_eq!(bench.wait(ids[2]).job.status, TransferStatus::Completed);
    for id in &ids[..2] {
        assert_eq!(bench.status(*id), TransferStatus::Paused);
        bench.transfers.resume_transfer(*id).unwrap();
    }
    for (id, name) in ids.iter().zip(["A", "B", "C"]) {
        assert_eq!(bench.wait(*id).job.status, TransferStatus::Completed);
        assert!(tree(&to.join(name)) == tree(&from.join(name)), "{name}");
    }
}

#[test]
fn copies_into_different_folders_run_at_once_and_survive_quitting() {
    let bench = Bench::new();
    let (from, to) = (bench.dir.path().join("from"), bench.dir.path().join("to"));
    let names = ["A", "B", "C", "D"];
    for name in names {
        make_tree(&from.join(name), 1_500, 0);
        std::fs::create_dir_all(to.join(name)).unwrap();
    }
    let start = |name: &str, folder: &str| {
        let dto = bench.dto(&[&from.join(name)], &to.join(folder), TransferMode::Copy);
        bench.transfers.plan_and_start(dto).unwrap().job.unwrap().id
    };
    // D goes where A goes, so it waits although there is room for a third copy.
    let ids = [
        start("A", "A"),
        start("B", "B"),
        start("D", "A"),
        start("C", "C"),
    ];
    assert_eq!(bench.transfers.count_running(), 3);
    assert_eq!(bench.status(ids[2]), TransferStatus::Queued);
    for id in [ids[0], ids[1], ids[3]] {
        bench.wait_for(id, |s| s != TransferStatus::Preparing);
    }
    // Paused while it waits, D does not start when A ends its place, only when it is resumed.
    bench.transfers.pause_transfer(ids[2], false).unwrap();
    assert_eq!(bench.status(ids[2]), TransferStatus::Paused);
    bench.transfers.pause_transfer(ids[0], false).unwrap();
    bench.wait_for(ids[0], |s| s == TransferStatus::Paused);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(bench.status(ids[2]), TransferStatus::Paused);
    let asked = Instant::now();
    bench.transfers.pause_all();
    assert!(asked.elapsed() < Duration::from_secs(6));
    assert_eq!(bench.transfers.count_running(), 0);

    let bench = bench.restart();
    bench.devices.poll();
    for id in ids {
        if bench.status(id) == TransferStatus::Paused {
            bench.transfers.resume_transfer(id).unwrap();
        }
    }
    for (id, (name, folder)) in ids
        .iter()
        .zip([("A", "A"), ("B", "B"), ("D", "A"), ("C", "C")])
    {
        assert_eq!(bench.wait(*id).job.status, TransferStatus::Completed);
        assert!(
            tree(&to.join(folder).join(name)) == tree(&from.join(name)),
            "{name}"
        );
    }
}

#[test]
fn one_copy_goes_first_and_limits_hold_and_are_kept() {
    let bench = Bench::new();
    let (from, to) = (bench.dir.path().join("from"), bench.dir.path().join("to"));
    let ids = ["A", "B"].map(|name| {
        make_tree(&from.join(name), 0, 40 << 20);
        // The file on its way ends before a pause; these are left for the resume.
        for i in 0..5 {
            write(
                &from.join(format!("{name}/more{i}.bin")),
                &vec![i; 40 << 20],
            );
        }
        std::fs::create_dir_all(to.join(name)).unwrap();
        let dto = bench.dto(&[&from.join(name)], &to.join(name), TransferMode::Copy);
        let id = bench.transfers.plan_and_start(dto).unwrap().job.unwrap().id;
        // Slow enough to be there for the whole test.
        bench.transfers.set_speed_limit(id, 5_000_000).unwrap();
        id
    });
    let job = |id| bench.transfers.get_transfer(id).unwrap().job;
    let wrong = bench.transfers.set_speed_limit(ids[0], 1_000).unwrap_err();
    assert_eq!(wrong.code, "VALIDATION_FAILED");

    bench.transfers.set_first(ids[0], true).unwrap();
    assert!(job(ids[0]).goes_first);
    // Only one goes first.
    bench.transfers.set_first(ids[1], true).unwrap();
    assert!(!job(ids[0]).goes_first && job(ids[1]).goes_first);

    let sent = |id| {
        bench
            .transfers
            .get_transfer(id)
            .unwrap()
            .progress
            .map_or(0, |p| p.sent_bytes)
    };
    std::thread::sleep(Duration::from_millis(500));
    let (before, since) = (sent(ids[0]), Instant::now());
    std::thread::sleep(Duration::from_secs(2));
    let speed = (sent(ids[0]) - before) as f64 / since.elapsed().as_secs_f64();
    assert!((3e6..7e6).contains(&speed), "{speed} bytes a second");

    // The choice stays through a pause and a restart.
    bench.transfers.pause_all();
    let bench = bench.restart();
    let job = |id| bench.transfers.get_transfer(id).unwrap().job;
    assert!(job(ids[1]).goes_first);
    assert_eq!(job(ids[0]).speed_limit, 5_000_000);
    bench.transfers.set_equal_speed().unwrap();
    bench.devices.poll();
    for (id, name) in ids.iter().zip(["A", "B"]) {
        assert!(!job(*id).goes_first && job(*id).speed_limit == 0);
        bench.transfers.resume_transfer(*id).unwrap();
        assert_eq!(bench.wait(*id).job.status, TransferStatus::Completed);
        assert!(
            tree(&to.join(name).join(name)) == tree(&from.join(name)),
            "{name}"
        );
    }
    assert!(bench.transfers.set_first(ids[0], true).is_err());
}

fn ask(search: &str, result: HistoryResult) -> HistoryQueryDto {
    HistoryQueryDto {
        search: search.into(),
        result,
        ..HistoryQueryDto::default()
    }
}

#[test]
fn a_copy_keeps_its_graph_through_a_restart_and_is_found_in_history() {
    let bench = Bench::new();
    let (from, to) = (
        bench.dir.path().join("Island Ä"),
        bench.dir.path().join("to"),
    );
    for i in 0..40 {
        write(&from.join(format!("{i}.bin")), &vec![i; 3 << 20]);
    }
    let dto = bench.dto(&[&from], &to, TransferMode::Copy);
    let id = bench.transfers.plan_and_start(dto).unwrap().job.unwrap().id;
    bench.transfers.set_speed_limit(id, 10_000_000).unwrap();
    let history = HistoryService::new(bench.transfers.clone());
    let all = HistoryResult::All;
    std::thread::sleep(Duration::from_millis(2_600));
    // Not ended: not in history, and it cannot be removed.
    assert_eq!(history.list_history(&ask("", all)).unwrap().total_items, 0);
    let refused = history.remove_from_history(id).unwrap_err();
    assert_eq!(refused.code, "INVALID_STATUS_TRANSITION");
    assert_eq!(history.clear_history().unwrap(), 0);
    bench.transfers.pause_all();

    let bench = bench.restart();
    bench.devices.poll();
    let before = bench.transfers.get_transfer(id).unwrap().samples;
    assert!(before.len() >= 2, "{before:?}");
    bench.transfers.set_speed_limit(id, 20_000_000).unwrap();
    bench.transfers.resume_transfer(id).unwrap();
    let ended = bench.wait(id);
    let report = ended.report.unwrap();
    assert!(ended.samples.is_empty());
    assert_eq!(report.speed_samples[..before.len()], before[..]);
    assert!(report.speed_samples.len() > before.len());
    assert!(
        report
            .speed_samples
            .windows(2)
            .all(|w| w[0].second < w[1].second)
    );
    assert_eq!((report.resumes, report.sent_bytes), (1, 120 << 20));
    let average = report.sent_bytes * 1_000 / report.duration_ms;
    assert!(report.average_speed.abs_diff(average) <= average / 100);
    let fastest = report
        .speed_samples
        .iter()
        .map(|s| s.bytes_per_second)
        .max();
    assert_eq!(Some(report.peak_speed), fastest);
    // The first run's time counts too.
    let last = report.speed_samples.last().unwrap().second;
    assert!(report.duration_ms >= last * 1_000 && last > before.last().unwrap().second + 1);

    let history = HistoryService::new(bench.transfers.clone());
    let found = history.list_history(&ask("island ä trf-", all)).unwrap();
    assert_eq!(found.total_items, 1);
    assert_eq!(found.items[0].average_speed, report.average_speed);
    assert_eq!(found.items[0].duration_ms, report.duration_ms);
    let count = |search: &str, result| {
        history
            .list_history(&ask(search, result))
            .unwrap()
            .total_items
    };
    assert_eq!(count("desert", all), 0);
    assert_eq!(count("100%", all), 0);
    assert_eq!(count("", HistoryResult::Finished), 1);
    assert_eq!(count("", HistoryResult::Problems), 0);

    let file = bench.dir.path().join("report.md");
    let save = |format, path: &Path| history.save_report_file(id, format, &path.to_string_lossy());
    save(ReportFormat::Markdown, &file).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("Island Ä") && text.contains("| Sent | 40 files"),
        "{text}"
    );
    let json = bench.dir.path().join("report.json");
    save(ReportFormat::Json, &json).unwrap();
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(json).unwrap()).unwrap();
    assert_eq!(json["report"]["sentFiles"], 40);
    assert_eq!(
        save(ReportFormat::Json, &file).unwrap_err().code,
        "VALIDATION_FAILED"
    );
    let gone = bench.dir.path().join("gone/report.md");
    assert_eq!(
        save(ReportFormat::Markdown, &gone).unwrap_err().code,
        "REPORT_NOT_SAVED"
    );

    history.remove_from_history(id).unwrap();
    assert_eq!(
        history.remove_from_history(id).unwrap_err().code,
        "RECORD_NOT_FOUND"
    );
    assert!(bench.transfers.get_transfer(id).is_err());
    assert!(
        tree(&to.join("Island Ä")) == tree(&from),
        "the copied files stay"
    );
}

/// A copy cancelled after a restart still says how long it ran.
#[test]
fn a_cancelled_copy_keeps_its_numbers() {
    let bench = Bench::new();
    let (from, to) = (bench.dir.path().join("A"), bench.dir.path().join("to"));
    for i in 0..40 {
        write(&from.join(format!("{i}.bin")), &vec![i; 3 << 20]);
    }
    let dto = bench.dto(&[&from], &to, TransferMode::Copy);
    let id = bench.transfers.plan_and_start(dto).unwrap().job.unwrap().id;
    bench.transfers.set_speed_limit(id, 10_000_000).unwrap();
    std::thread::sleep(Duration::from_millis(2_200));
    bench.transfers.pause_all();
    let bench = bench.restart();
    bench.transfers.cancel_transfer(id).unwrap();
    let detail = bench.transfers.get_transfer(id).unwrap();
    let report = detail.report.unwrap();
    assert_eq!(report.status, TransferStatus::Cancelled);
    assert!(report.duration_ms > 1_500 && report.speed_samples.len() >= 2);
    let history = HistoryService::new(bench.transfers.clone());
    let cancelled = history
        .list_history(&ask("", HistoryResult::Cancelled))
        .unwrap();
    assert_eq!(cancelled.items[0].job.id, id);
    assert_eq!(history.clear_history().unwrap(), 1);
}

#[test]
fn a_pause_does_not_wait_for_the_limit() {
    let bench = Bench::new();
    let (from, to) = (bench.dir.path().join("A"), bench.dir.path().join("to"));
    make_tree(&from, 0, 40 << 20);
    for i in 0..5 {
        write(&from.join(format!("more{i}.bin")), &vec![i; 40 << 20]);
    }
    std::fs::create_dir_all(&to).unwrap();
    let dto = bench.dto(&[&from], &to, TransferMode::Copy);
    let id = bench.transfers.plan_and_start(dto).unwrap().job.unwrap().id;
    bench.transfers.set_speed_limit(id, 1_000_000).unwrap();
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(bench.status(id), TransferStatus::Running);
    // The file on its way would take 40 s more.
    let asked = Instant::now();
    bench.transfers.pause_transfer(id, false).unwrap();
    bench.wait_for(id, |status| status == TransferStatus::Paused);
    assert!(
        asked.elapsed() < Duration::from_secs(10),
        "{:?}",
        asked.elapsed()
    );
}

#[test]
fn three_moves_wait_for_their_drive_and_all_go_on() {
    let bench = Bench::new();
    let (from, to) = (bench.dir.path().join("from"), bench.dir.path().join("to"));
    let names = ["A", "B", "C"];
    let originals = names.map(|name| {
        make_tree(&from.join(name), 1_000, 0);
        std::fs::create_dir_all(to.join(name)).unwrap();
        tree(&from.join(name))
    });
    let ids = names.map(|name| {
        let dto = bench.dto(&[&from.join(name)], &to.join(name), TransferMode::Move);
        bench.transfers.plan_and_start(dto).unwrap().job.unwrap().id
    });
    let root = to.to_string_lossy()[..3].to_ascii_uppercase();
    *bench.drives.hidden.lock().unwrap() = Some(root);
    for _ in 0..5 {
        bench.devices.poll();
    }
    for id in ids {
        bench.wait_for(id, |s| s == TransferStatus::WaitingForDevice);
    }
    *bench.drives.hidden.lock().unwrap() = None;
    bench.devices.poll();
    for ((id, name), original) in ids.iter().zip(names).zip(&originals) {
        assert_eq!(bench.wait(*id).job.status, TransferStatus::Completed);
        assert!(tree(&to.join(name).join(name)) == *original, "{name}");
        assert!(!from.join(name).exists());
    }
}

#[test]
fn a_paused_copy_stays_paused_when_its_drive_comes_back() {
    let bench = Bench::new();
    let (from, to) = (bench.dir.path().join("from"), bench.dir.path().join("to"));
    make_tree(&from.join("G"), 2_500, 0);
    let root = to.to_string_lossy()[..3].to_ascii_uppercase();
    let started = bench
        .transfers
        .plan_and_start(bench.dto(&[&from.join("G")], &to, TransferMode::Copy))
        .unwrap();
    let id = started.job.unwrap().id;
    bench.wait_for(id, |s| s == TransferStatus::Running);
    bench.transfers.pause_transfer(id, false).unwrap();
    *bench.drives.hidden.lock().unwrap() = Some(root);
    for _ in 0..5 {
        bench.devices.poll();
    }
    bench.wait_for(id, |s| s == TransferStatus::Paused);
    *bench.drives.hidden.lock().unwrap() = None;
    bench.devices.poll();
    std::thread::sleep(Duration::from_millis(1_500));
    assert_eq!(bench.status(id), TransferStatus::Paused);

    // Resume without the drive waits for it, and a pause ends the waiting.
    let hidden = Some(to.to_string_lossy()[..3].to_ascii_uppercase());
    *bench.drives.hidden.lock().unwrap() = hidden;
    for _ in 0..5 {
        bench.devices.poll();
    }
    let waiting = bench.transfers.resume_transfer(id).unwrap();
    assert_eq!(waiting.status, TransferStatus::WaitingForDevice);
    let paused = bench.transfers.pause_transfer(id, false).unwrap();
    assert_eq!(paused.status, TransferStatus::Paused);
    // Paused, then cancelled at once.
    bench.transfers.cancel_transfer(id).unwrap();
    assert_eq!(bench.status(id), TransferStatus::Cancelled);
}

#[test]
fn a_move_to_an_empty_place_on_the_same_drive_renames() {
    let bench = Bench::new();
    let (from, to) = (bench.dir.path().join("from"), bench.dir.path().join("to"));
    make_tree(&from.join("G"), 50, 0);
    let original = tree(&from.join("G"));
    let done = bench.run(bench.dto(&[&from.join("G")], &to, TransferMode::Move));
    let report = done.report.unwrap();
    assert_eq!(done.job.status, TransferStatus::Completed, "{report:?}");
    assert_eq!(report.removed_originals, original.len() as u64);
    assert!(!from.join("G").exists());
    assert!(tree(&to.join("G")) == original);
}

#[test]
fn never_replaces_or_removes_a_file_by_itself() {
    let bench = Bench::new();
    let (from, to) = (bench.dir.path().join("from"), bench.dir.path().join("to"));
    let source = from.join("G");
    make_tree(&source, 5, 0);
    let original = tree(&source);
    let refused = |target: &Path, mode| {
        bench
            .transfers
            .plan_and_start(bench.dto(&[&source], target, mode))
            .unwrap_err()
    };
    assert_eq!(
        refused(&source, TransferMode::Copy).code,
        "VALIDATION_FAILED"
    );
    assert_eq!(
        refused(&source.join("d0"), TransferMode::Move).code,
        "VALIDATION_FAILED"
    );
    assert_eq!(refused(&from, TransferMode::Move).code, "VALIDATION_FAILED");

    // A copy in the same folder goes next to the original, whatever was chosen.
    bench.run(NewTransferDto {
        policy: Some(ConflictPolicy::Overwrite),
        ..bench.dto(&[&source], &from, TransferMode::Copy)
    });
    assert!(tree(&source) == original);
    assert!(tree(&from.join("G (2)")) == original);

    // A folder of the target is a link to the source: its files are the originals.
    std::fs::create_dir(to.join("G")).unwrap();
    let link = to.join("G/d0");
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .args([&link, &source.join("d0")].map(|p| p.to_string_lossy().replace('/', "\\")))
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    let done = bench.run(NewTransferDto {
        policy: Some(ConflictPolicy::Resume),
        ..bench.dto(&[&source], &to, TransferMode::Move)
    });
    let report = done.report.unwrap();
    assert_eq!(report.kept_originals, 5, "{report:?}");
    assert_eq!(tree(&source.join("d0")).len(), 5);
    std::fs::remove_dir(link).unwrap();
}

#[test]
fn a_move_waits_for_its_drive_and_goes_on_by_itself() {
    let bench = Bench::new();
    let (from, to) = (bench.dir.path().join("from"), bench.dir.path().join("to"));
    make_tree(&from.join("G"), 2_500, 0);
    let original = tree(&from.join("G"));
    let root = to.to_string_lossy()[..3].to_ascii_uppercase();
    let started = bench
        .transfers
        .plan_and_start(bench.dto(&[&from.join("G")], &to, TransferMode::Move))
        .unwrap();
    let id = started.job.unwrap().id;
    *bench.drives.hidden.lock().unwrap() = Some(root);
    for _ in 0..5 {
        bench.devices.poll();
    }
    let until = Instant::now() + Duration::from_secs(60);
    let job = loop {
        let job = bench.transfers.get_transfer(id).unwrap().job;
        if job.status == TransferStatus::WaitingForDevice {
            break job;
        }
        assert!(job.status.is_active(), "{:?} ended", job.status);
        assert!(Instant::now() < until, "still {:?}", job.status);
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(job.error_code.as_deref(), Some("SOURCE_MISSING"));

    *bench.drives.hidden.lock().unwrap() = None;
    bench.devices.poll();
    let done = bench.wait(id);
    let report = done.report.unwrap();
    assert_eq!(done.job.status, TransferStatus::Completed, "{report:?}");
    assert_eq!(report.removed_originals, original.len() as u64);
    assert!(!from.join("G").exists());
    assert!(tree(&to.join("G")) == original);
}

#[test]
fn a_copy_asks_before_it_goes_on_also_after_a_restart() {
    let bench = Bench::new();
    let (from, to) = (bench.dir.path().join("from"), bench.dir.path().join("to"));
    make_tree(&from.join("G"), 2_500, 0);
    let original = tree(&from.join("G"));
    bench
        .settings()
        .update_setting("whenDeviceReturns", "ask")
        .unwrap();
    // A copy would end: the drive only looks gone. A move checks that it is there.
    let dto = bench.dto(&[&from.join("G")], &to, TransferMode::Move);
    let id = bench.transfers.plan_and_start(dto).unwrap().job.unwrap().id;
    bench.pull(Some(&to));
    bench.wait_for(id, |s| s == TransferStatus::WaitingForDevice);

    // Closed while it waits: the question comes after the next start.
    let bench = bench.restart();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let heard = asked.clone();
    bench
        .transfers
        .on_ask(Box::new(move |job| heard.lock().unwrap().push(job.id)));
    bench.pull(None);
    bench.wait_for(id, |s| s == TransferStatus::Paused);
    let job = bench.transfers.get_transfer(id).unwrap().job;
    assert_eq!(job.error_code.as_deref(), Some("DEVICE_RETURNED"));
    std::thread::sleep(Duration::from_millis(1_500));
    assert_eq!(bench.status(id), TransferStatus::Paused);
    assert_eq!(*asked.lock().unwrap(), [id]);

    // The yes goes on, and a drive that is pulled out again is asked about again.
    bench.pull(Some(&to));
    bench.transfers.resume_transfer(id).unwrap();
    assert_eq!(bench.status(id), TransferStatus::WaitingForDevice);
    bench.pull(None);
    bench.wait_for(id, |s| s == TransferStatus::Paused);
    bench.transfers.resume_transfer(id).unwrap();
    assert_eq!(bench.wait(id).job.status, TransferStatus::Completed);
    assert_eq!(asked.lock().unwrap().len(), 2);
    assert!(tree(&to.join("G")) == original);
}

#[test]
fn new_copies_use_the_settings_and_running_ones_keep_theirs() {
    let bench = Bench::new();
    let (from, to) = (bench.dir.path().join("from"), bench.dir.path().join("to"));
    let names = ["A", "B"];
    for name in names {
        make_tree(&from.join(name), 20, 30 << 20);
        std::fs::create_dir(to.join(name)).unwrap();
    }
    let settings = bench.settings();
    settings.update_setting("speedLimit", "1000000").unwrap();
    settings.update_setting("copiesAtOnce", "1").unwrap();
    let start = |name: &str| {
        let dto = NewTransferDto {
            verify_mode: None,
            ..bench.dto(&[&from.join(name)], &to.join(name), TransferMode::Copy)
        };
        bench.transfers.plan_and_start(dto).unwrap().job.unwrap()
    };
    let first = start("A");
    assert_eq!(first.speed_limit, 1_000_000);
    assert_eq!(first.verify_mode, VerifyMode::Size);
    settings.update_setting("speedLimit", "0").unwrap();
    settings.update_setting("verifyMode", "hash").unwrap();
    let second = start("B");
    assert_eq!(second.speed_limit, 0);
    assert_eq!(second.verify_mode, VerifyMode::Hash);
    assert_eq!(second.status, TransferStatus::Queued, "one at a time");
    let kept = bench.transfers.get_transfer(first.id).unwrap().job;
    assert_eq!(kept.speed_limit, 1_000_000);

    // More at once: the waiting copy starts now, beside the limited one.
    let back = settings.reset_settings().unwrap();
    assert_eq!(back.settings, back.defaults);
    assert_eq!(bench.wait(second.id).job.status, TransferStatus::Completed);
    assert!(bench.status(first.id).is_active());
    bench.transfers.set_speed_limit(first.id, 0).unwrap();
    assert_eq!(bench.wait(first.id).job.status, TransferStatus::Completed);
}

fn second_drive() -> tempfile::TempDir {
    let root = std::env::var("COPYHARE_TEST_TARGET").expect("COPYHARE_TEST_TARGET");
    tempfile::Builder::new()
        .prefix("hd-test-")
        .tempdir_in(root)
        .unwrap()
}

#[test]
#[ignore = "needs a second drive"]
fn copies_and_moves_between_drives() {
    let bench = Bench::new();
    let target = second_drive();
    copies_and_moves(&bench, &bench.dir.path().join("from"), target.path());
}

/// Windows' own copy without its window, timed inside PowerShell.
fn windows_copy(from: &Path, to: &Path) -> f64 {
    let script = format!(
        "Add-Type -AssemblyName Microsoft.VisualBasic; $t=[Diagnostics.Stopwatch]::StartNew(); \
         [Microsoft.VisualBasic.FileIO.FileSystem]::CopyDirectory('{}','{}','OnlyErrorDialogs'); \
         $t.ElapsedMilliseconds",
        from.display(),
        to.display()
    );
    let output = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout);
    text.trim()
        .parse::<f64>()
        .unwrap_or_else(|_| panic!("{output:?}"))
        / 1000.0
}

#[test]
#[ignore = "needs a second drive"]
fn a_move_between_drives_survives_pauses() {
    let bench = Bench::new();
    let target = second_drive();
    let source = bench.dir.path().join("from/G");
    make_tree(&source, 3_000, 64 << 20);
    let original = tree(&source);
    let started = bench
        .transfers
        .plan_and_start(bench.dto(&[&source], target.path(), TransferMode::Move))
        .unwrap();
    let id = started.job.unwrap().id;
    let (pauses, longest) = bench.pause_often(id, true);
    let done = bench.wait(id);
    let report = done.report.unwrap();
    println!("{pauses} pauses, the longest took {longest:?}");
    // Longer than for a copy: what arrived is checked and flushed before its originals go.
    assert!(
        pauses > 0 && longest < Duration::from_secs(10),
        "{longest:?}"
    );
    assert_eq!(done.job.status, TransferStatus::Completed, "{report:?}");
    assert_eq!(report.removed_originals, original.len() as u64);
    assert!(!source.exists());
    assert!(tree(&target.path().join("G")) == original);
}

#[test]
#[ignore = "needs a second drive"]
fn is_faster_than_windows() {
    let count = std::env::var("COPYHARE_TEST_FILES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(10_000);
    let bench = Bench::new();
    let target = second_drive();
    let source = bench.dir.path().join("from/G");
    make_tree(&source, count, 0);
    let stopped = AtomicBool::new(false);
    for round in 1..=2 {
        let ours_to = target.path().join(format!("ours{round}"));
        std::fs::create_dir(&ours_to).unwrap();
        let started = Instant::now();
        let done = bench.run(NewTransferDto {
            verify_mode: Some(VerifyMode::Size),
            ..bench.dto(&[&source], &ours_to, TransferMode::Copy)
        });
        let ours = started.elapsed().as_secs_f64();
        stopped.fetch_or(
            done.job.status != TransferStatus::Completed,
            Ordering::Relaxed,
        );
        let windows = windows_copy(&source, &target.path().join(format!("windows{round}")));
        println!(
            "round {round}: CopyHare {ours:.1} s, Windows {windows:.1} s, {:.1}x",
            windows / ours
        );
    }
    assert!(!stopped.load(Ordering::Relaxed));
}

/// The copier alone with other numbers of workers, for `pick_worker_count`, and Windows beside it. Each time
/// ends when everything is on the drive. `COPYHARE_TEST_SOURCE`: a folder to copy; else 4,000 small files.
/// `COPYHARE_TEST_WORKERS`: such as `1,2,4s`; 0 is Windows, `s` the way for a stick. `COPYHARE_TEST_ROUNDS`: every second one goes
/// backwards, so a drive that gets slower does not favor anybody.
#[test]
#[ignore = "needs a second drive; measures"]
fn times_the_number_of_workers() {
    let dir = tempfile::tempdir().unwrap();
    let target = second_drive();
    let source = match std::env::var("COPYHARE_TEST_SOURCE") {
        Ok(folder) => PathBuf::from(folder),
        Err(_) => {
            make_tree(&dir.path().join("G"), 4_000, 0);
            dir.path().join("G")
        }
    };
    let list = std::env::var("COPYHARE_TEST_WORKERS").unwrap_or("0,1,4,8,16".into());
    let mut ways: Vec<&str> = list.split(',').collect();
    let rounds = std::env::var("COPYHARE_TEST_ROUNDS").map_or(2, |n| n.parse().unwrap());
    let sources = [source.to_string_lossy().into_owned()];
    let scan = scan_source(&sources, &[], false, &AtomicU64::new(0)).unwrap();
    for round in 1..=rounds {
        for &way in &ways {
            let to_stick = way.ends_with('s');
            let workers: usize = way.trim_end_matches('s').parse().unwrap();
            let to = target.path().join(format!("{round}-{way}"));
            let root = to.to_string_lossy().into_owned();
            if workers == 0 {
                let copying = windows_copy(&source, &to);
                let started = Instant::now();
                flush_drive(&root);
                let all = copying + started.elapsed().as_secs_f64();
                println!("round {round}: Windows {all:.2} s");
                continue;
            }
            create_folders(&root, scan.folders.iter().map(|f| f.relative.as_str())).unwrap();
            let started = Instant::now();
            let result = run_copy_lane(
                &LaneContext {
                    runner: &AdbRunner::default(),
                    serial: "",
                    source_root: "",
                    target_root: &root,
                    folders: &[],
                    cancel: &AtomicBool::new(false),
                    pause: &AtomicBool::new(false),
                    counters: &LaneCounters::default(),
                    share: &Default::default(),
                },
                &scan.files,
                &[scan.files.len()],
                CopyWay {
                    workers,
                    rename: false,
                    to_stick,
                },
                &mut |_, _| Ok(()),
            );
            assert_eq!(result.sent.len(), scan.files.len());
            flush_drive(&root);
            println!(
                "round {round}: {way} workers {:.2} s",
                started.elapsed().as_secs_f64()
            );
        }
        ways.reverse();
    }
}

/// Only plans and measures; nothing is written. Needs `COPYHARE_BIG_SOURCE`, a folder too big for
/// `COPYHARE_TEST_TARGET`.
#[test]
#[ignore = "needs a folder that is too big for the target"]
fn proposes_what_fits_on_a_real_drive() {
    let source = std::env::var("COPYHARE_BIG_SOURCE").expect("COPYHARE_BIG_SOURCE");
    let target = std::env::var("COPYHARE_TEST_TARGET").expect("COPYHARE_TEST_TARGET");
    let bench = Bench::new();
    let plan = |exclude: Vec<String>| {
        let started = Instant::now();
        let plan = bench
            .transfers
            .plan_transfer(NewTransferDto {
                exclude,
                ..bench.dto(
                    &[Path::new(&source)],
                    Path::new(&target),
                    TransferMode::Copy,
                )
            })
            .unwrap();
        println!(
            "planned {} files, {} bytes in {:?}: {} missing",
            plan.total_files,
            plan.total_bytes,
            started.elapsed(),
            plan.shortfall_bytes
        );
        plan
    };
    let all = plan(vec![]);
    let fit = all.what_fits.expect("the folder is too big");
    let left_out: Vec<String> = fit
        .items
        .iter()
        .filter(|i| !i.fits)
        .map(|i| i.path.clone())
        .collect();
    println!("{} items, {} left out", fit.items.len(), left_out.len());
    assert!(!left_out.is_empty());
    assert_eq!(plan(left_out).shortfall_bytes, 0);

    let started = Instant::now();
    let browse = copyhare_core::services::browse::BrowseService::new(bench.devices.clone());
    let sizes = browse
        .biggest_folders(&folder(Path::new(&source)), Uuid::now_v7())
        .unwrap();
    let sum = sizes.other_bytes + sizes.entries.iter().map(|e| e.bytes).sum::<u64>();
    println!("measured {sum} bytes in {:?}", started.elapsed());
    assert!(sum >= all.scanned_bytes);
}
