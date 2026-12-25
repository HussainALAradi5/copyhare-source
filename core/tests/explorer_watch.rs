//! Watches the real Explorer for a minute and prints each paste it takes over. By hand, or driven by a script:
//! `COPYHARE_ADB=<adb.exe> cargo test -p copyhare-core --test explorer_watch -- --ignored --nocapture`.
//! Only `COPYHARE_WATCH_SECONDS` (60) long, with its own database; the installed app is not touched.

use copyhare_core::config::Config;
use copyhare_core::constants::devices::ADB_POLL_INTERVAL;
use copyhare_core::events::common::EventSink;
use copyhare_core::repositories::common::Database;
use copyhare_core::services::devices::{DeviceService, SystemSources};
use copyhare_core::services::shell::ShellService;
use copyhare_core::services::transfers::TransferService;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Printer;
impl EventSink for Printer {
    fn emit(&self, event: &str, envelope: serde_json::Value) {
        let data = &envelope["data"];
        if event == "shell://paste" {
            println!(
                "paste {} {} {} -> {} error={}",
                data["state"],
                data["mode"],
                data["sources"],
                data["destination"],
                data["errorCode"]
            );
        } else if event == "transfers://status" {
            println!("transfer {} {}", data["status"], data["errorCode"]);
        }
    }
}

#[test]
#[ignore = "needs a device and somebody pasting in Explorer"]
fn prints_the_pastes_it_takes_over() {
    // The watch says when it reserves and gives back Ctrl+V.
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .with_ansi(false)
        .try_init();
    let seconds = std::env::var("COPYHARE_WATCH_SECONDS").map_or(60, |n| n.parse().unwrap());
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
    let transfers = TransferService::new(db.clone(), devices.clone());
    transfers.set_sink(Arc::new(Printer));
    let shell = ShellService::new(
        db,
        devices.clone(),
        transfers,
        data.path().to_path_buf(),
        false,
    );
    shell.connect(
        Arc::new(Printer),
        Box::new(|_| println!("copy window opens")),
        Box::new(|| {}),
    );
    shell.set_explorer_paste(true).unwrap();
    println!("watching");
    let until = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < until {
        devices.poll();
        std::thread::sleep(ADB_POLL_INTERVAL);
    }
    shell.set_explorer_paste(false).unwrap();
}
