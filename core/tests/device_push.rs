//! Sends a test folder to a real device through the transfer engines, checks it, and removes it.
//! Run with a device attached and the ADB server started:
//! `COPYHARE_TEST_SERIAL=<serial> COPYHARE_ADB=<adb.exe> cargo test -p copyhare-core --test device_push -- --ignored --nocapture`

use copyhare_core::engines::transfers::lane_runner::{LaneContext, LaneCounters, run_push_lane};
use copyhare_core::engines::transfers::lane_work::LaneTeam;
use copyhare_core::engines::transfers::planner::split_lanes;
use copyhare_core::engines::transfers::scanner::{list_device_targets, scan_source};
use copyhare_core::engines::transfers::verifier::{compare_sizes, hash_compare};
use copyhare_core::enums::transfers::TransferMode;
use copyhare_core::transports::adb::AdbRunner;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::time::Instant;

#[test]
#[ignore = "needs a device"]
fn pushes_a_folder_and_it_checks_out() {
    let serial = std::env::var("COPYHARE_TEST_SERIAL").expect("COPYHARE_TEST_SERIAL");
    let runner = AdbRunner::new();
    runner.set_path(std::env::var("COPYHARE_ADB").ok().map(Into::into));

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("HdGame");
    let deep = root.join(format!("{}/{}", "d".repeat(120), "e".repeat(110)));
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::create_dir_all(root.join("Empty")).unwrap();
    for i in 0..2_500 {
        let sub = root.join(format!("s{}", i % 25));
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join(format!("f{i}.bin")), vec![(i % 251) as u8; i * 7]).unwrap();
    }
    std::fs::write(root.join("Ünïcødé 名前.txt"), "hello").unwrap();
    std::fs::write(deep.join("long.txt"), "deep").unwrap();
    std::fs::write(root.join("it's big.bin"), vec![7u8; 40 << 20]).unwrap();

    let scan = scan_source(
        &[root.to_string_lossy().into_owned()],
        &[],
        false,
        &AtomicU64::new(0),
    )
    .unwrap();
    let target = format!("/sdcard/hd-test-{}", uuid::Uuid::now_v7());
    let lanes = split_lanes(&scan.files, 3, TransferMode::Move);
    assert_eq!(lanes.len(), 3);
    let counters: Vec<LaneCounters> = lanes.iter().map(LaneCounters::for_lane).collect();
    let team = LaneTeam::new(&lanes, &counters, false);
    let cancel = AtomicBool::new(false);
    let started = Instant::now();
    std::thread::scope(|scope| {
        for (lane, counters) in lanes.iter().zip(&counters) {
            let team = &team;
            let (runner, serial, target, cancel, folders) =
                (&runner, &serial, &target, &cancel, &scan.folders);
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
                let mut batches = 0;
                let result = run_push_lane(&context, lane, team, &mut |_, known| {
                    assert!(known, "the socket path reports tar's status");
                    batches += 1;
                    Ok(())
                });
                assert!(result.error.is_none(), "{:?}", result.error);
                assert!(result.issues.is_empty(), "{:?}", result.issues);
                assert_eq!(batches, lane.batch_ends.len());
            });
        }
    });
    let bytes = scan.bytes();
    println!(
        "sent {} files, {} MB in {:.1} s",
        scan.files.len(),
        bytes >> 20,
        started.elapsed().as_secs_f64()
    );

    let (listing, tops) =
        list_device_targets(&runner, &serial, &target, &["HdGame".into()]).unwrap();
    assert!(tops.contains("HdGame"));
    let (matched, mismatches) = compare_sizes(&scan.files, &listing, &[]);
    assert!(mismatches.is_empty(), "{mismatches:?}");
    assert_eq!(matched.len(), scan.files.len());
    let sample: Vec<_> = matched
        .iter()
        .filter(|f| !f.relative.contains("/s"))
        .cloned()
        .collect();
    assert!(
        hash_compare(&runner, &serial, &target, &sample)
            .unwrap()
            .is_empty()
    );
    let (empty, _) = runner
        .shell_status(
            &serial,
            &format!("[ -d '{target}/HdGame/Empty' ] && echo yes"),
        )
        .unwrap();
    assert_eq!(empty.trim(), "yes", "empty folders arrive");

    runner
        .shell_status_within(
            &serial,
            &format!("rm -rf '{target}'"),
            std::time::Duration::from_secs(120),
        )
        .unwrap();
}
