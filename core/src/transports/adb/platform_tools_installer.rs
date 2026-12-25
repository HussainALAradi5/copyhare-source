//! Finds a working `adb.exe` or downloads Google's platform-tools
//! (copyhare-docs: core/transports/adb/platform-tools-installer.md).

use super::process::run_with_timeout;
use crate::constants::devices::{
    ADB_COMMAND_TIMEOUT, ADB_DOWNLOAD_TIMEOUT, PLATFORM_TOOLS_FILES, PLATFORM_TOOLS_URL,
};
use crate::errors::{AppError, AppResult, codes};
use serde::Serialize;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const ADB_FILE: &str = if cfg!(windows) { "adb.exe" } else { "adb" };
const ARCHIVE_ROOT: &str = "platform-tools";
/// platform-tools is about 15 MB; anything far larger is not the archive we expect.
/// Platform-tools unpacks to about 20 MB.
const UNPACKED_LIMIT_BYTES: u64 = 500 * 1024 * 1024;
const DOWNLOAD_LIMIT_BYTES: u64 = 200 * 1024 * 1024;
/// How long a rename waits for a virus scanner to let go of files just written.
const RENAME_PATIENCE: Duration = Duration::from_secs(15);
const RENAME_PAUSE: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AdbSource {
    /// CopyHare's own copy in its data folder.
    Own,
    /// `platform-tools` of an Android SDK (`ANDROID_SDK_ROOT`, `ANDROID_HOME`, or the default SDK folder).
    Sdk,
    /// `adb` on `PATH`.
    Path,
    /// Chosen by the user, or set with `COPYHARE_ADB_PATH`.
    User,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdbVersion {
    /// The bridge (and server) version: 41 for "Android Debug Bridge version 1.0.41".
    pub bridge: u32,
    /// The platform-tools version, such as "37.0.3-16887417", or "1.0.41" when missing.
    pub text: String,
}

/// What `find_existing` settled on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdbChoice {
    Found {
        path: PathBuf,
        source: AdbSource,
        version: AdbVersion,
    },
    /// A server of another version is running and no candidate matches it.
    Conflict {
        path: PathBuf,
        source: AdbSource,
        version: AdbVersion,
        server: u32,
    },
    NotFound,
}

pub struct PlatformToolsInstaller {
    own_dir: PathBuf,
    /// Only one install at a time; other callers wait for it.
    installing: Mutex<()>,
}

impl PlatformToolsInstaller {
    pub fn new(own_dir: PathBuf) -> Self {
        Self {
            own_dir,
            installing: Mutex::new(()),
        }
    }

    pub fn own_adb(&self) -> PathBuf {
        self.own_dir.join(ADB_FILE)
    }

    /// Finds a working adb, downloading platform-tools when none is found and `allow_download` is set.
    pub fn ensure_installed(
        &self,
        user_path: Option<&Path>,
        server: Option<u32>,
        allow_download: bool,
    ) -> AppResult<AdbChoice> {
        let _guard = self.installing.lock().unwrap_or_else(|e| e.into_inner());
        let found = self.find_existing(user_path, server);
        if !matches!(found, AdbChoice::NotFound) || !allow_download {
            return Ok(found);
        }
        let path = self.download()?;
        let version = validate(&path)?;
        Ok(match server {
            Some(running) if running != version.bridge => AdbChoice::Conflict {
                path,
                source: AdbSource::Own,
                version,
                server: running,
            },
            _ => AdbChoice::Found {
                path,
                source: AdbSource::Own,
                version,
            },
        })
    }

    /// The user's path, the own copy, an Android SDK, then `PATH`; a server already running picks
    /// the candidate of its own version, so Android Studio's server is reused, not restarted.
    pub fn find_existing(&self, user_path: Option<&Path>, server: Option<u32>) -> AdbChoice {
        let candidates = candidates(user_path, &self.own_dir, |name| std::env::var(name).ok());
        let working: Vec<(PathBuf, AdbSource, AdbVersion)> = candidates
            .into_iter()
            .filter_map(|(path, source)| validate(&path).ok().map(|v| (path, source, v)))
            .collect();
        choose(working, server)
    }

    /// Downloads platform-tools, checks it, and swaps it into place; a failure never breaks a working copy.
    pub fn download(&self) -> AppResult<PathBuf> {
        tracing::info!(url = PLATFORM_TOOLS_URL, "downloading platform-tools");
        let bytes = fetch(PLATFORM_TOOLS_URL)?;
        let parent = self
            .own_dir
            .parent()
            .ok_or_else(|| AppError::internal("platform-tools folder has no parent"))?;
        std::fs::create_dir_all(parent)?;
        let staging = parent.join(format!("{ARCHIVE_ROOT}.new"));
        let _ = std::fs::remove_dir_all(&staging);
        unpack(&bytes, &staging).inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&staging);
        })?;
        validate(&staging.join(ADB_FILE)).inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&staging);
        })?;
        let old = parent.join(format!("{ARCHIVE_ROOT}.old"));
        let _ = std::fs::remove_dir_all(&old);
        if self.own_dir.exists() {
            rename_when_free(&self.own_dir, &old, RENAME_PATIENCE)?;
        }
        rename_when_free(&staging, &self.own_dir, RENAME_PATIENCE)?;
        let _ = std::fs::remove_dir_all(&old);
        tracing::info!(path = %self.own_dir.display(), "platform-tools installed");
        Ok(self.own_adb())
    }
}

/// Renames a folder, trying again while Windows refuses because a file in it is still open.
fn rename_when_free(from: &Path, to: &Path, patience: Duration) -> AppResult<()> {
    let started = Instant::now();
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(error)
                if error.kind() == std::io::ErrorKind::PermissionDenied
                    && started.elapsed() < patience =>
            {
                std::thread::sleep(RENAME_PAUSE);
            }
            Err(error) => {
                tracing::warn!(%error, from = %from.display(), "platform-tools not put in place");
                return Err(AppError::new(
                    codes::ADB_NOT_AVAILABLE,
                    "The platform-tools folder could not be put in place",
                ));
            }
        }
    }
}

/// Runs `adb version` with that file and reads its versions.
pub fn validate(path: &Path) -> AppResult<AdbVersion> {
    let not_adb = || {
        AppError::new(
            codes::ADB_NOT_AVAILABLE,
            format!("{} is not a working adb", path.display()),
        )
    };
    if !path.is_file() {
        return Err(not_adb());
    }
    let mut command = Command::new(path);
    command.arg("version");
    let result = run_with_timeout(command, ADB_COMMAND_TIMEOUT).map_err(|_| not_adb())?;
    if !result.success() {
        return Err(not_adb());
    }
    parse_version(&result.stdout_text()).ok_or_else(not_adb)
}

/// Reads "Android Debug Bridge version 1.0.41" and "Version 37.0.3-16887417".
pub fn parse_version(output: &str) -> Option<AdbVersion> {
    let line = |prefix: &str| {
        output
            .lines()
            .find_map(|l| l.trim().strip_prefix(prefix).map(|v| v.trim().to_string()))
    };
    let bridge_text = line("Android Debug Bridge version ")?;
    let bridge = bridge_text.rsplit('.').next()?.parse().ok()?;
    Some(AdbVersion {
        bridge,
        text: line("Version ").unwrap_or(bridge_text),
    })
}

/// Every place an adb may be, in the order they are tried. A user path may be a file or a folder.
pub fn candidates(
    user_path: Option<&Path>,
    own_dir: &Path,
    env: impl Fn(&str) -> Option<String>,
) -> Vec<(PathBuf, AdbSource)> {
    let mut list = Vec::new();
    if let Some(user) = user_path {
        let file = if user.is_dir() {
            user.join(ADB_FILE)
        } else {
            user.to_path_buf()
        };
        list.push((file, AdbSource::User));
    }
    list.push((own_dir.join(ADB_FILE), AdbSource::Own));
    let sdk_roots = ["ANDROID_SDK_ROOT", "ANDROID_HOME"]
        .iter()
        .filter_map(|name| {
            env(name)
                .filter(|v| !v.trim().is_empty())
                .map(PathBuf::from)
        })
        .chain(env("LOCALAPPDATA").map(|d| Path::new(&d).join("Android").join("Sdk")));
    for root in sdk_roots {
        list.push((root.join("platform-tools").join(ADB_FILE), AdbSource::Sdk));
    }
    if let Some(path_var) = env("PATH") {
        for dir in std::env::split_paths(&path_var) {
            list.push((dir.join(ADB_FILE), AdbSource::Path));
        }
    }
    let mut seen = std::collections::HashSet::new();
    list.retain(|(path, _)| seen.insert(path.to_string_lossy().to_lowercase()));
    list
}

/// The first working candidate, or with a server running, the first of the server's version.
pub fn choose(working: Vec<(PathBuf, AdbSource, AdbVersion)>, server: Option<u32>) -> AdbChoice {
    let matching = server.and_then(|s| working.iter().find(|(_, _, v)| v.bridge == s).cloned());
    if let Some((path, source, version)) = matching {
        return AdbChoice::Found {
            path,
            source,
            version,
        };
    }
    match (working.into_iter().next(), server) {
        (None, _) => AdbChoice::NotFound,
        (Some((path, source, version)), Some(server)) => AdbChoice::Conflict {
            path,
            source,
            version,
            server,
        },
        (Some((path, source, version)), None) => AdbChoice::Found {
            path,
            source,
            version,
        },
    }
}

fn fetch(url: &str) -> AppResult<Vec<u8>> {
    let offline = |error: &dyn std::fmt::Display| {
        tracing::warn!(%error, "platform-tools download failed");
        AppError::new(
            codes::ADB_NOT_AVAILABLE,
            "The platform-tools download failed",
        )
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(ADB_DOWNLOAD_TIMEOUT))
        // Also after a redirect: over plain HTTP anyone in between could hand us their own adb.exe.
        .https_only(true)
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(|e| offline(&e))?;
    response
        .body_mut()
        .with_config()
        .limit(DOWNLOAD_LIMIT_BYTES)
        .read_to_vec()
        .map_err(|e| offline(&e))
}

/// Unpacks `platform-tools/*` into `target`, refusing an archive without the ADB files or with an
/// entry that leaves the folder.
pub fn unpack(archive: &[u8], target: &Path) -> AppResult<()> {
    let broken = |why: &str| {
        AppError::new(
            codes::ADB_NOT_AVAILABLE,
            format!("The platform-tools archive is broken: {why}"),
        )
    };
    let mut zip = zip::ZipArchive::new(Cursor::new(archive)).map_err(|_| broken("not a zip"))?;
    for required in PLATFORM_TOOLS_FILES {
        let name = format!("{ARCHIVE_ROOT}/{required}");
        if zip.by_name(&name).is_err() {
            return Err(broken(&format!("{name} is missing")));
        }
    }
    let mut left = UNPACKED_LIMIT_BYTES;
    for index in 0..zip.len() {
        let mut entry = zip
            .by_index(index)
            .map_err(|_| broken("unreadable entry"))?;
        let name = entry
            .enclosed_name()
            .ok_or_else(|| broken("an entry leaves the folder"))?;
        let Ok(relative) = name.strip_prefix(ARCHIVE_ROOT) else {
            return Err(broken("an entry is outside platform-tools"));
        };
        let out = target.join(relative);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // The size in the archive is only what it claims, so what really comes out is counted.
        let mut bytes = Vec::new();
        left -= entry.by_ref().take(left).read_to_end(&mut bytes)? as u64;
        if left == 0 {
            return Err(broken("it unpacks to far too much"));
        }
        std::fs::write(&out, bytes)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn plain_http_is_refused_before_anything_is_sent() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        server.set_nonblocking(true).unwrap();
        let url = format!("http://{}/tools.zip", server.local_addr().unwrap());
        assert_eq!(fetch(&url).unwrap_err().code, codes::ADB_NOT_AVAILABLE);
        assert!(server.accept().is_err(), "nobody was asked");
    }

    fn version(bridge: u32) -> AdbVersion {
        AdbVersion {
            bridge,
            text: format!("1.0.{bridge}"),
        }
    }

    #[test]
    fn reads_both_version_lines() {
        let out = "Android Debug Bridge version 1.0.41\r\nVersion 37.0.3-16887417\r\nInstalled as D:\\adb.exe\r\n";
        assert_eq!(
            parse_version(out),
            Some(AdbVersion {
                bridge: 41,
                text: "37.0.3-16887417".into()
            })
        );
        assert_eq!(
            parse_version("Android Debug Bridge version 1.0.39\n")
                .unwrap()
                .text,
            "1.0.39"
        );
        assert_eq!(parse_version("not adb"), None);
    }

    #[test]
    fn candidates_follow_the_documented_order_without_duplicates() {
        let own = Path::new("C:\\data\\platform-tools");
        let env = |name: &str| match name {
            "ANDROID_HOME" => Some("C:\\sdk".to_string()),
            "LOCALAPPDATA" => Some("C:\\local".to_string()),
            "PATH" => Some("C:\\sdk\\platform-tools;C:\\tools".to_string()),
            _ => None,
        };
        let list = candidates(Some(Path::new("D:\\mine\\adb.exe")), own, env);
        let sources: Vec<AdbSource> = list.iter().map(|(_, s)| *s).collect();
        assert_eq!(
            sources,
            [
                AdbSource::User,
                AdbSource::Own,
                AdbSource::Sdk,
                AdbSource::Sdk,
                AdbSource::Path
            ]
        );
        assert!(list[4].0.ends_with(Path::new("C:\\tools").join(ADB_FILE)));
    }

    #[test]
    fn a_running_server_picks_its_own_version_or_reports_a_conflict() {
        let found = vec![
            (PathBuf::from("own"), AdbSource::Own, version(41)),
            (PathBuf::from("sdk"), AdbSource::Sdk, version(40)),
        ];
        assert!(matches!(
            choose(found.clone(), None),
            AdbChoice::Found {
                source: AdbSource::Own,
                ..
            }
        ));
        assert!(matches!(
            choose(found.clone(), Some(40)),
            AdbChoice::Found {
                source: AdbSource::Sdk,
                ..
            }
        ));
        assert!(matches!(
            choose(found, Some(39)),
            AdbChoice::Conflict { server: 39, .. }
        ));
        assert_eq!(choose(vec![], Some(41)), AdbChoice::NotFound);
    }

    fn archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buffer = Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(&mut buffer);
        for (name, bytes) in entries {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
        buffer.into_inner()
    }

    #[test]
    fn unpacks_only_a_complete_contained_archive() {
        let dir = tempfile::tempdir().unwrap();
        let good = archive(&[
            ("platform-tools/adb.exe", b"exe"),
            ("platform-tools/AdbWinApi.dll", b"dll"),
            ("platform-tools/AdbWinUsbApi.dll", b"dll"),
            ("platform-tools/lib64/x.so", b"so"),
        ]);
        unpack(&good, &dir.path().join("out")).unwrap();
        assert_eq!(
            std::fs::read(dir.path().join("out").join("adb.exe")).unwrap(),
            b"exe"
        );
        assert!(dir.path().join("out").join("lib64").join("x.so").is_file());

        let missing = archive(&[("platform-tools/adb.exe", b"exe")]);
        assert_eq!(
            unpack(&missing, &dir.path().join("m")).unwrap_err().code,
            codes::ADB_NOT_AVAILABLE
        );
        assert_eq!(
            unpack(b"not a zip", &dir.path().join("n"))
                .unwrap_err()
                .code,
            codes::ADB_NOT_AVAILABLE
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_rename_waits_until_the_files_are_free() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("new"), dir.path().join("tools"));
        std::fs::create_dir(&from).unwrap();
        std::fs::write(from.join("adb.exe"), b"exe").unwrap();
        let held = std::fs::File::open(from.join("adb.exe")).unwrap();
        let refused = rename_when_free(&from, &to, Duration::ZERO).unwrap_err();
        assert_eq!(refused.code, codes::ADB_NOT_AVAILABLE);

        let scanner = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            drop(held);
        });
        rename_when_free(&from, &to, Duration::from_secs(10)).unwrap();
        scanner.join().unwrap();
        assert!(to.join("adb.exe").is_file() && !from.exists());
    }

    #[test]
    fn validate_refuses_what_is_not_adb() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            validate(&dir.path().join("adb.exe")).unwrap_err().code,
            codes::ADB_NOT_AVAILABLE
        );
    }
}
