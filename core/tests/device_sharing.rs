//! Compares copies whose lanes help each other with ones whose lanes keep their files: old, new, new, old.
//! Sends made-up files with the names and sizes of every 50th file of a real folder, which is only listed:
//! `COPYHARE_TEST_SERIAL=<serial> COPYHARE_ADB=<adb.exe> COPYHARE_LIKE=<folder> cargo test --release -p copyhare-core --test device_sharing -- --ignored --nocapture`

use copyhare_core::engines::transfers::lane_runner::{LaneContext, LaneCounters, run_push_lane};
use copyhare_core::engines::transfers::lane_work::LaneTeam;
use copyhare_core::engines::transfers::planner::split_lanes;
use copyhare_core::engines::transfers::scanner::{list_device_targets, scan_source};
use copyhare_core::engines::transfers::verifier::compare_sizes;
use copyhare_core::enums::transfers::TransferMode;
use copyhare_core::transports::adb::AdbRunner;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

const EVERY: usize = 50;
const LANES: u32 = 3;

/// Made-up files at `root` like every 50th of `like`.
fn stand_in(like: &str, root: &Path) {
    let scan = scan_source(&[like.to_string()], &[], false, &AtomicU64::new(0)).unwrap();
    for (i, file) in scan.files.iter().step_by(EVERY).enumerate() {
        let (_, inside) = file.relative.split_once('/').unwrap();
        let path = root.join(inside);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let data: Vec<u8> = (0..file.size)
            .map(|b| ((b + i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56) as u8)
            .collect();
        std::fs::write(path, data).unwrap();
    }
}

#[test]
#[ignore = "needs a device; measures"]
fn lanes_that_help_each_other_are_faster() {
    let env = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
    let serial = env("COPYHARE_TEST_SERIAL");
    let runner = AdbRunner::new();
    runner.set_path(Some(env("COPYHARE_ADB").into()));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("HdLike");
    stand_in(&env("COPYHARE_LIKE"), &root);
    let source = [root.to_string_lossy().into_owned()];
    let scan = scan_source(&source, &[], false, &AtomicU64::new(0)).unwrap();
    println!("{} files, {} MB", scan.files.len(), scan.bytes() >> 20);

    for shares in [false, true, true, false] {
        let target = format!("/sdcard/hd-share-{}", uuid::Uuid::now_v7());
        let lanes = split_lanes(&scan.files, LANES, TransferMode::Copy);
        let counters: Vec<LaneCounters> = lanes.iter().map(LaneCounters::for_lane).collect();
        let team = LaneTeam::new(&lanes, &counters, shares);
        let cancel = AtomicBool::new(false);
        let started = Instant::now();
        let ends: Vec<f64> = std::thread::scope(|scope| {
            let workers: Vec<_> = lanes
                .iter()
                .zip(&counters)
                .map(|(lane, counters)| {
                    let (runner, serial, target) = (&runner, &serial, &target);
                    let (cancel, team, folders) = (&cancel, &team, &scan.folders);
                    scope.spawn(move || {
                        let context = LaneContext {
                            runner,
                            serial,
                            source_root: "",
                            target_root: target,
                            folders: if lane.index == 0 { folders } else { &[] },
                            cancel,
                            pause: &AtomicBool::new(false),
                            counters,
                            share: &Default::default(),
                        };
                        let result = run_push_lane(&context, lane, team, &mut |_, _| Ok(()));
                        assert!(result.error.is_none(), "{:?}", result.error);
                        assert!(result.issues.is_empty(), "{:?}", result.issues);
                        started.elapsed().as_secs_f64()
                    })
                })
                .collect();
            workers.into_iter().map(|w| w.join().unwrap()).collect()
        });
        let seconds = started.elapsed().as_secs_f64();
        let sent: Vec<u64> = counters
            .iter()
            .map(|c| c.sent_bytes.load(Ordering::Relaxed) >> 20)
            .collect();
        println!(
            "{} {seconds:>5.1} s {:>5.1} MB/s; lanes ended at {ends:.1?} s with {sent:?} MB",
            if shares { "new" } else { "old" },
            scan.bytes() as f64 / 1e6 / seconds
        );
        let (listing, _) =
            list_device_targets(&runner, &serial, &target, &["HdLike".into()]).unwrap();
        let (matched, wrong) = compare_sizes(&scan.files, &listing, &[]);
        runner
            .shell_status_within(
                &serial,
                &format!("rm -rf '{target}'; sync"),
                Duration::from_secs(300),
            )
            .unwrap();
        assert!(wrong.is_empty(), "{wrong:?}");
        assert_eq!(matched.len(), scan.files.len());
    }
}
