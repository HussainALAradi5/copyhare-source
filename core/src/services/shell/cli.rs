//! The command line (copyhare-docs: core/services/shell/shell.md#runcli). `copyhare-cli` hands its request
//! to the one running CopyHare and prints the answers, which arrive line by line in a file only the two know.

use super::launch::{CliRequest, Launch, USAGE, parse_launch};
use crate::errors::{AppError, AppResult, codes};
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use uuid::Uuid;

pub const EXIT_OK: i32 = 0;
pub const EXIT_FAILED: i32 = 1;
pub const EXIT_ARGUMENTS: i32 = 2;
pub const EXIT_DEVICE: i32 = 3;
pub const EXIT_CANCELLED: i32 = 4;

/// CopyHare writes at least once a second, so this long without a line means it is gone.
const SILENCE_LIMIT: Duration = Duration::from_secs(20);
const READ_EVERY: Duration = Duration::from_millis(100);

/// One answer: something to print, the end, or neither (still busy).
#[derive(Debug, Default, Serialize, Deserialize)]
struct Answer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exit: Option<i32>,
}

fn answer_file(data_dir: &Path, ticket: Uuid) -> PathBuf {
    data_dir.join("cli").join(format!("{ticket}.jsonl"))
}

/// Where the running app writes its answers; without a ticket they go nowhere.
pub struct Answers(Option<File>);

impl Answers {
    pub fn open(data_dir: &Path, ticket: Option<Uuid>) -> Self {
        // Only the command line program makes the file, so an old ticket cannot leave files behind.
        Self(ticket.and_then(|t| {
            OpenOptions::new()
                .append(true)
                .open(answer_file(data_dir, t))
                .ok()
        }))
    }

    fn write(&mut self, answer: &Answer) {
        if let (Some(file), Ok(mut line)) = (&mut self.0, serde_json::to_string(answer)) {
            line.push('\n');
            file.write_all(line.as_bytes()).ok();
        }
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.write(&Answer {
            text: Some(text.into()),
            exit: None,
        });
    }

    /// Nothing new, still working.
    pub fn still_here(&mut self) {
        self.write(&Answer::default());
    }

    pub fn finish(&mut self, exit: i32) {
        self.write(&Answer {
            text: None,
            exit: Some(exit),
        });
    }
}

pub fn exit_code_for(error: &AppError) -> i32 {
    match error.code {
        codes::INVALID_ARGUMENTS => EXIT_ARGUMENTS,
        codes::CONFIRMATION_REQUIRED => EXIT_CANCELLED,
        codes::CLI_DEVICE_NOT_FOUND
        | codes::DEVICE_NEEDS_SETUP
        | codes::DEVICE_DRIVER_MISSING
        | codes::DEVICE_UNAUTHORIZED => EXIT_DEVICE,
        _ => EXIT_FAILED,
    }
}

/// The whole of `copyhare-cli`: checks the command, starts or reaches `app`, prints, and returns the exit code.
pub fn run_client(
    args: &[String],
    folder: &Path,
    app: &Path,
    data_dir: &Path,
    mut print: impl FnMut(&str),
) -> i32 {
    let request = match parse_launch(args, folder) {
        Ok(Launch::Cli(request)) => request,
        Ok(_) => {
            print(USAGE);
            return EXIT_ARGUMENTS;
        }
        Err(error) => {
            print(&error.message);
            if error.code == codes::INVALID_ARGUMENTS {
                print(USAGE);
            }
            return exit_code_for(&error);
        }
    };
    let ticket = Uuid::now_v7();
    let file = answer_file(data_dir, ticket);
    let result = ask(&request, args, folder, app, &file, ticket, &mut print);
    std::fs::remove_file(&file).ok();
    result.unwrap_or_else(|error| {
        print(&error.message);
        exit_code_for(&error)
    })
}

fn ask(
    request: &CliRequest,
    args: &[String],
    folder: &Path,
    app: &Path,
    file: &Path,
    ticket: Uuid,
    print: &mut impl FnMut(&str),
) -> AppResult<i32> {
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    File::create_new(file)?;
    let mut args: Vec<&str> = args.iter().map(String::as_str).collect();
    let ticket = ticket.to_string();
    if request.ticket.is_none() {
        args.extend(["--ticket", &ticket]);
    }
    Command::new(app)
        .args(args)
        .current_dir(folder)
        .spawn()
        .map_err(|error| AppError::internal(format!("CopyHare could not start: {error}")))?;
    follow(file, SILENCE_LIMIT, print)
}

fn follow(file: &Path, limit: Duration, print: &mut impl FnMut(&str)) -> AppResult<i32> {
    let mut reader = File::open(file)?;
    let mut read = 0u64;
    let mut heard = Instant::now();
    loop {
        reader.seek(SeekFrom::Start(read))?;
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes)?;
        // The last line may be half written; it is read again with the rest.
        let whole = bytes
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |at| at + 1);
        read += whole as u64;
        if whole > 0 {
            heard = Instant::now();
        }
        for line in bytes[..whole]
            .split(|b| *b == b'\n')
            .filter(|l| !l.is_empty())
        {
            let answer: Answer = serde_json::from_slice(line).unwrap_or_default();
            if let Some(text) = answer.text {
                print(&text);
            }
            if let Some(exit) = answer.exit {
                return Ok(exit);
            }
        }
        if heard.elapsed() > limit {
            return Err(AppError::new(
                codes::INTERNAL_ERROR,
                "CopyHare does not answer. A copy it had started is saved and goes on when CopyHare opens.",
            ));
        }
        std::thread::sleep(READ_EVERY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prints_the_answers_in_order_and_returns_the_exit_code() {
        let dir = tempfile::tempdir().unwrap();
        let ticket = Uuid::now_v7();
        let file = answer_file(dir.path(), ticket);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        // Without the command line program's file nothing is written.
        Answers::open(dir.path(), Some(ticket)).say("lost");
        assert!(!file.exists());
        File::create_new(&file).unwrap();

        let data_dir = dir.path().to_path_buf();
        let writer = std::thread::spawn(move || {
            let mut answers = Answers::open(&data_dir, Some(ticket));
            answers.say("10%");
            std::thread::sleep(Duration::from_millis(150));
            answers.still_here();
            answers.say("Done: \"é\"");
            answers.finish(EXIT_OK);
        });
        let mut printed = Vec::new();
        let exit = follow(&file, Duration::from_secs(5), &mut |t: &str| {
            printed.push(t.to_string())
        });
        writer.join().unwrap();
        assert_eq!(exit.unwrap(), EXIT_OK);
        assert_eq!(printed, ["10%", "Done: \"é\""]);
    }

    #[test]
    fn gives_up_when_the_app_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("silent");
        std::fs::write(&file, b"{\"text\":\"half").unwrap();
        assert!(
            follow(&file, Duration::from_millis(50), &mut |_: &str| panic!(
                "half a line"
            ))
            .is_err()
        );
    }

    #[test]
    fn a_wrong_command_never_starts_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let mut printed = Vec::new();
        let mut run = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            run_client(
                &args,
                dir.path(),
                Path::new("missing.exe"),
                dir.path(),
                |t| printed.push(t.to_string()),
            )
        };
        assert_eq!(run(&[]), EXIT_ARGUMENTS);
        assert_eq!(run(&["send", "a"]), EXIT_ARGUMENTS);
        assert_eq!(
            run(&["send", "a", "--to", "T:/sdcard", "--policy", "replace"]),
            EXIT_CANCELLED
        );
        assert!(!dir.path().join("cli").exists());
        // Right command, no app: said, and nothing left behind.
        assert_eq!(run(&["send", "a", "--to", "T:/sdcard"]), EXIT_FAILED);
        assert_eq!(
            std::fs::read_dir(dir.path().join("cli")).unwrap().count(),
            0
        );
        assert!(printed.iter().any(|t| t == USAGE));
    }
}
