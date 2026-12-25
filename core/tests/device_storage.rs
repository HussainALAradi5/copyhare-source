//! Where the time of a copy to a device goes: the same archives sent to nowhere (the cable), to the device's
//! own temporary folder (its storage), and to `/sdcard` (all of it), small and big files apart, on three
//! streams at once. The archives are ready before, so the PC's files play no part. About 2 minutes, 6 GB:
//! `COPYHARE_TEST_SERIAL=<serial> COPYHARE_ADB=<adb.exe> cargo test --release -p copyhare-core --test device_storage -- --ignored --nocapture`

use copyhare_core::engines::transfers::tar_writer::TarWriter;
use copyhare_core::transports::adb::AdbRunner;
use std::io::Write as _;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};
use uuid::Uuid;

const STREAMS: usize = 3;
const STALL: Duration = Duration::from_secs(60);

/// One archive per stream: `files` files of `size` bytes, 40 to a folder.
fn archives(files: usize, size: usize) -> Vec<Vec<u8>> {
    // Not all zeros: a device may keep empty blocks for free.
    let data: Vec<u8> = (0..size as u64)
        .map(|i| (i.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56) as u8)
        .collect();
    (0..STREAMS)
        .map(|stream| {
            let mut tar = TarWriter::new(Vec::new());
            for file in 0..files / STREAMS {
                let folder = format!("s{stream}/d{}", file / 40);
                if file % 40 == 0 {
                    tar.write_directory(&folder, 1_700_000_000).unwrap();
                }
                tar.write_file(&format!("{folder}/{file}.bin"), &data, 1_700_000_000)
                    .unwrap();
            }
            tar.finish().unwrap();
            tar.into_inner()
        })
        .collect()
}

/// Seconds until every stream's command has ended.
fn send(adb: &AdbRunner, serial: &str, archives: &[Vec<u8>], command: &str) -> f64 {
    let started = Instant::now();
    std::thread::scope(|scope| {
        for archive in archives {
            scope.spawn(move || {
                let mut stream = adb.exec_stream(serial, command, STALL).unwrap();
                stream.write_all(archive).unwrap();
                let (output, status) = stream.finish(&AtomicBool::new(false)).unwrap();
                assert_eq!(status, Some(0), "{command}: {output}");
            });
        }
    });
    started.elapsed().as_secs_f64()
}

/// `COPYHARE_TEST_SERIAL=<serial> COPYHARE_ADB=<adb.exe> cargo test -p copyhare-core --test device_storage ends_soon -- --ignored --nocapture`
#[test]
#[ignore = "needs a device"]
fn a_small_archive_ends_soon_and_a_failure_is_told() {
    let serial = std::env::var("COPYHARE_TEST_SERIAL").expect("COPYHARE_TEST_SERIAL");
    let adb = AdbRunner::new();
    adb.set_path(Some(
        std::env::var("COPYHARE_ADB").expect("COPYHARE_ADB").into(),
    ));
    let archive = &archives(STREAMS, 1024)[..1];
    let first = send(&adb, &serial, archive, "tar -tf - > /dev/null");
    let second = send(&adb, &serial, archive, "tar -tf - > /dev/null");
    println!("first {first:.2} s with the question, then {second:.2} s");
    assert!(first < 10.0 && second < 5.0);

    let missing = "tar -xf - -C /data/local/tmp/no-such-folder";
    let mut stream = adb.exec_stream(&serial, missing, STALL).unwrap();
    // The device may be gone before all is written; what counts is what it says.
    let _ = stream.write_all(&archive[0]);
    let (output, status) = stream.finish(&AtomicBool::new(false)).unwrap();
    assert!(status.is_some_and(|status| status != 0), "{output}");
    assert!(output.contains("no-such-folder"), "{output}");
}

#[test]
#[ignore = "needs a device; measures"]
fn times_the_parts_of_a_copy() {
    let serial = std::env::var("COPYHARE_TEST_SERIAL").expect("COPYHARE_TEST_SERIAL");
    let adb = AdbRunner::new();
    adb.set_path(Some(
        std::env::var("COPYHARE_ADB").expect("COPYHARE_ADB").into(),
    ));
    let name = format!("hd-parts-{}", Uuid::now_v7());
    let (inside, card) = (format!("/data/local/tmp/{name}"), format!("/sdcard/{name}"));
    let run = |command: &str| adb.shell(&serial, command).unwrap();
    let remove = || {
        let command = format!("rm -rf {inside} {card}");
        adb.shell_status_within(&serial, &command, Duration::from_secs(300))
            .unwrap();
    };
    for (what, files, size) in [("small", 3_000, 32 * 1024), ("big", 24, 16 << 20)] {
        let archives = archives(files, size);
        let bytes: usize = archives.iter().map(Vec::len).sum();
        for (place, command) in [
            ("nowhere", "tar -tf - > /dev/null".to_string()),
            ("storage", format!("tar -xf - -C {inside}")),
            ("sdcard", format!("tar -xf - -C {card}")),
            ("sdcard, no owner", format!("tar -xof - -C {card}")),
        ] {
            remove();
            run(&format!("mkdir -p {inside} {card} && sync"));
            // Said before: a device that hangs shows in which step.
            println!("{what} files to {place} …");
            let seconds = send(&adb, &serial, &archives, &command);
            let started = Instant::now();
            run("sync");
            println!(
                "{what:<6} {place:<17} {seconds:>6.1} s {:>6.1} MB/s {:>6.2} ms a file; then sync {:.1} s",
                bytes as f64 / 1e6 / seconds,
                seconds * 1000.0 / files as f64,
                started.elapsed().as_secs_f64()
            );
        }
    }
    remove();
}
