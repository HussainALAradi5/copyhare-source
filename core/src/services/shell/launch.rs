//! What a start of CopyHare asks for (copyhare-docs: core/services/shell/shell.md#handlelauncharguments).

use crate::enums::transfers::{ConflictPolicy, TransferMode};
use crate::errors::{AppError, AppResult, codes};
use std::path::Path;
use uuid::Uuid;

pub const USAGE: &str = "Usage: copyhare-cli send <sources...> --to <device>:<path>|<drive>:\\<folder> [--policy resume|replace] [--yes]";

#[derive(Debug, Clone, PartialEq)]
pub enum Launch {
    /// Show the main window.
    Open,
    /// Started by Windows: only the tray icon.
    Tray,
    /// "Send with CopyHare" or "Move with CopyHare" in Explorer.
    Send {
        mode: TransferMode,
        paths: Vec<String>,
    },
    Cli(CliRequest),
}

#[derive(Debug, Clone, PartialEq)]
pub struct CliRequest {
    /// Absolute paths.
    pub sources: Vec<String>,
    pub target: CliTarget,
    pub policy: ConflictPolicy,
    /// `--yes`: no window and no questions.
    pub confirmed: bool,
    /// Names the file the answers go to; the command line program adds it.
    pub ticket: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliTarget {
    Device { name: String, path: String },
    Drive(String),
}

fn invalid(message: impl Into<String>) -> AppError {
    AppError::new(codes::INVALID_ARGUMENTS, message)
}

/// Reads the arguments after the program's name; relative paths start at `folder`.
pub fn parse_launch(args: &[String], folder: &Path) -> AppResult<Launch> {
    let absolute = |path: &String| {
        // Windows turns `"D:\"` into `D:"`.
        let path = path.strip_suffix('"').unwrap_or(path);
        folder.join(path).to_string_lossy().into_owned()
    };
    let Some((first, rest)) = args.split_first() else {
        return Ok(Launch::Open);
    };
    match first.as_str() {
        "--tray" => Ok(Launch::Tray),
        "--send" | "--move" if !rest.is_empty() => Ok(Launch::Send {
            mode: if first == "--move" {
                TransferMode::Move
            } else {
                TransferMode::Copy
            },
            paths: rest.iter().map(absolute).collect(),
        }),
        "send" => parse_send(rest, absolute).map(Launch::Cli),
        other => Err(invalid(format!("{other} is not valid"))),
    }
}

fn parse_send(args: &[String], absolute: impl Fn(&String) -> String) -> AppResult<CliRequest> {
    let mut sources = Vec::new();
    let (mut target, mut policy, mut confirmed, mut ticket) =
        (None, ConflictPolicy::Resume, false, None);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| invalid(format!("{arg} needs a value")))
        };
        match arg.as_str() {
            "--to" => target = Some(parse_target(value()?)?),
            "--policy" => {
                let text = value()?;
                policy = ConflictPolicy::parse(text)
                    .filter(|p| matches!(p, ConflictPolicy::Resume | ConflictPolicy::Replace))
                    .ok_or_else(|| invalid(format!("--policy {text} is not valid")))?;
            }
            "--yes" => confirmed = true,
            "--ticket" => {
                ticket =
                    Some(Uuid::parse_str(value()?).map_err(|_| invalid("--ticket is not valid"))?);
            }
            option if option.starts_with("--") => {
                return Err(invalid(format!("{option} is not valid")));
            }
            _ => sources.push(absolute(arg)),
        }
    }
    if sources.is_empty() {
        return Err(invalid("Name at least one file or folder to send"));
    }
    let target = target.ok_or_else(|| invalid("--to is missing"))?;
    if policy == ConflictPolicy::Replace && !confirmed {
        return Err(AppError::new(
            codes::CONFIRMATION_REQUIRED,
            "--policy replace deletes the folder on the device first, so it needs --yes",
        ));
    }
    Ok(CliRequest {
        sources,
        target,
        policy,
        confirmed,
        ticket,
    })
}

/// `Odin 2:/sdcard/Library` is a device; `D:\Backup` is a drive, never a device called "D".
fn parse_target(text: &str) -> AppResult<CliTarget> {
    let mut start = text.chars();
    if start.next().is_some_and(|c| c.is_ascii_alphabetic())
        && start.next() == Some(':')
        && start.next() == Some('\\')
    {
        return Ok(CliTarget::Drive(text.to_string()));
    }
    // The first ":/", so a wireless serial such as `192.168.0.2:5555` keeps its port.
    match text.find(":/") {
        Some(at) if !text[..at].trim().is_empty() => Ok(CliTarget::Device {
            name: text[..at].trim().to_string(),
            path: text[at + 1..].to_string(),
        }),
        _ => Err(invalid(format!(
            "--to {text} is not <device>:<path> or <drive>:\\<folder>"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utilities::common::noise::for_each_case;

    fn parse(args: &[&str]) -> AppResult<Launch> {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        parse_launch(&args, Path::new("D:\\Games"))
    }

    fn cli(args: &[&str]) -> CliRequest {
        match parse(args).unwrap() {
            Launch::Cli(request) => request,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn plain_starts_the_tray_and_the_explorer_menu() {
        assert_eq!(parse(&[]).unwrap(), Launch::Open);
        assert_eq!(parse(&["--tray"]).unwrap(), Launch::Tray);
        assert_eq!(
            parse(&["--move", "E:\\a b"]).unwrap(),
            Launch::Send {
                mode: TransferMode::Move,
                paths: vec!["E:\\a b".into()]
            }
        );
        assert_eq!(
            parse(&["--send"]).unwrap_err().code,
            codes::INVALID_ARGUMENTS
        );
        assert_eq!(
            parse(&["--nope"]).unwrap_err().code,
            codes::INVALID_ARGUMENTS
        );
    }

    #[cfg(windows)]
    #[test]
    fn the_command_line() {
        let request = cli(&[
            "send",
            "Switch",
            "E:\\x.iso",
            "--to",
            "Odin 2:/sdcard/Library",
        ]);
        assert_eq!(request.sources, ["D:\\Games\\Switch", "E:\\x.iso"]);
        assert_eq!(
            request.target,
            CliTarget::Device {
                name: "Odin 2".into(),
                path: "/sdcard/Library".into()
            }
        );
        assert_eq!(request.policy, ConflictPolicy::Resume);
        assert!(!request.confirmed);
        assert_eq!(
            cli(&["send", "a", "--to", "D:\\Backup", "--yes"]).target,
            CliTarget::Drive("D:\\Backup".into())
        );
        assert_eq!(
            cli(&["send", "a", "--to", "10.0.0.2:5555:/sdcard"]).target,
            CliTarget::Device {
                name: "10.0.0.2:5555".into(),
                path: "/sdcard".into()
            }
        );
    }

    #[test]
    fn wrong_commands_say_why() {
        for args in [
            &["send", "--to", "Thor:/sdcard"][..],
            &["send", "a"],
            &["send", "a", "--to"],
            &["send", "a", "--to", "Thor"],
            &["send", "a", "--to", ":/sdcard"],
            &["send", "a", "--to", "Thor:/sdcard", "--policy", "skip"],
            &["send", "a", "--to", "Thor:/sdcard", "--fast"],
            &["send", "a", "--to", "Thor:/sdcard", "--ticket", "..\\x"],
        ] {
            assert_eq!(
                parse(args).unwrap_err().code,
                codes::INVALID_ARGUMENTS,
                "{args:?}"
            );
        }
        // Replace deletes first, so it is never started by accident.
        let replace = ["send", "a", "--to", "Thor:/sdcard", "--policy", "replace"];
        assert_eq!(
            parse(&replace).unwrap_err().code,
            codes::CONFIRMATION_REQUIRED
        );
        assert!(parse(&[&replace[..], &["--yes"]].concat()).is_ok());
    }

    #[test]
    fn any_command_line_is_read_or_refused() {
        let words = [
            "send",
            "--to",
            "--send",
            "--move",
            "--policy",
            "replace",
            "--yes",
            "--ticket",
            "--tray",
            "Thor:/sdcard",
            "D:\\Games",
            "D:\\\"",
            "",
        ];
        for_each_case(20_000, |noise| {
            let args: Vec<String> = (0..noise.below(8))
                .map(|_| match noise.below(3) {
                    0 => noise.name(),
                    _ => noise.pick(&words).to_string(),
                })
                .collect();
            if let Ok(Launch::Cli(request)) = parse_launch(&args, Path::new("D:\\")) {
                let replace = request.policy == ConflictPolicy::Replace;
                assert!(!replace || request.confirmed, "{args:?}");
            }
        });
    }
}
