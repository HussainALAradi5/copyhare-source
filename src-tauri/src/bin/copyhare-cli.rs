//! `copyhare-cli send ...`: a console program beside CopyHare, so scripts can wait for it and read its exit
//! code. The rules are in `copyhare-core`; the copy runs in CopyHare itself.

use copyhare_core::config::Config;
use copyhare_core::services::shell::run_client;
use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let run = || -> Result<i32, Box<dyn std::error::Error>> {
        let config = Config::from_env()?;
        let app = std::env::current_exe()?.with_file_name("copyhare.exe");
        let folder = std::env::current_dir()?;
        Ok(run_client(&args, &folder, &app, &config.data_dir, |line| {
            // A closed pipe must not stop the copy's exit code from arriving.
            writeln!(std::io::stdout(), "{line}").ok();
        }))
    };
    std::process::exit(run().unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }));
}
