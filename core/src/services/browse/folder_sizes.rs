//! What takes up the space in a folder (copyhare-docs: core/services/browse/browse.md#biggestfolders).

use super::browse_rules::{device_error, device_join, normalize_device_path};
use super::browse_service::{BrowseService, Side};
use crate::constants::devices::ADB_LONG_COMMAND_TIMEOUT;
use crate::dtos::browse::{FolderSizesDto, SizedEntryDto};
use crate::dtos::devices::LocationDto;
use crate::errors::{AppResult, codes};
use crate::transports::disk::{FolderSizes, SizedEntry, USUAL_BLOCK_BYTES, measure_folder};
use crate::utilities::common::paths::quote_for_device_shell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, MutexGuard};
use uuid::Uuid;

/// The biggest entries that are listed one by one.
const LISTED_ENTRIES: usize = 200;
/// The biggest block exFAT knows; anything above is a misread answer.
const LARGEST_BLOCK_BYTES: u64 = 32 * 1024 * 1024;

/// Never offered for deleting in the root of a drive.
const WINDOWS_OWN: [&str; 12] = [
    "Windows",
    "Program Files",
    "Program Files (x86)",
    "ProgramData",
    "Users",
    "Recovery",
    "Boot",
    "EFI",
    "bootmgr",
    "pagefile.sys",
    "hiberfil.sys",
    "swapfile.sys",
];

impl BrowseService {
    /// Sizes of everything directly inside a folder, biggest first. `id` is what `stop_measuring` ends it by.
    pub fn biggest_folders(&self, location: &LocationDto, id: Uuid) -> AppResult<FolderSizesDto> {
        let side = self.resolve(location)?;
        let stop = Arc::new(AtomicBool::new(false));
        self.signals().insert(id, stop.clone());
        let found = match side {
            Side::Local { .. } => measure_folder(&location.path, &stop),
            Side::Device(side) => self.measure_on_device(&side.serial, &location.path, &stop),
        };
        self.signals().remove(&id);
        let mut found = found?;
        found.partial |= stop.load(Ordering::Relaxed);
        Ok(biggest_first(found, location))
    }

    pub fn stop_measuring(&self, id: Uuid) {
        if let Some(stop) = self.signals().get(&id) {
            stop.store(true, Ordering::Relaxed);
        }
    }

    fn signals(&self) -> MutexGuard<'_, HashMap<Uuid, Arc<AtomicBool>>> {
        self.measuring.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn measure_on_device(
        &self,
        serial: &str,
        path: &str,
        stop: &AtomicBool,
    ) -> AppResult<FolderSizes> {
        let quoted = quote_for_device_shell(&normalize_device_path(path))?;
        // `du` tells no folders from files, so `find` names the folders first.
        let command = format!(
            "cd {quoted} && find . -mindepth 1 -maxdepth 1 -type d 2>/dev/null; echo __HD_SIZES__; du -a -k -d 1 . 2>/dev/null"
        );
        let (output, status) = self
            .devices
            .adb_runner()
            .exec_stream(serial, &command, ADB_LONG_COMMAND_TIMEOUT)?
            .finish(stop)?;
        read_device_sizes(&output, status != Some(0))
            .ok_or_else(|| device_error(&output, codes::FOLDER_NOT_FOUND))
    }

    /// The pieces a storage of the device gives space in.
    pub(super) fn device_block_bytes(&self, serial: &str, root: &str) -> u64 {
        quote_for_device_shell(root)
            .and_then(|root| {
                self.devices
                    .adb_runner()
                    .shell(serial, &format!("stat -f -c %S {root}"))
            })
            .ok()
            .and_then(|text| text.trim().parse().ok())
            .filter(|size: &u64| size.is_power_of_two() && *size <= LARGEST_BLOCK_BYTES)
            .unwrap_or(USUAL_BLOCK_BYTES)
    }
}

/// Reads folder names, the mark, then `du` lines (`1234\t./name`); `None` when the folder could not be opened.
fn read_device_sizes(output: &str, partial: bool) -> Option<FolderSizes> {
    let (folders, sizes) = output.split_once("__HD_SIZES__\n")?;
    let folders: HashSet<&str> = folders.lines().collect();
    let entries: Vec<SizedEntry> = sizes
        .lines()
        .filter_map(|line| {
            let (kilobytes, path) = line.split_once('\t')?;
            Some(SizedEntry {
                name: path.strip_prefix("./")?.to_string(),
                bytes: kilobytes.trim().parse::<u64>().ok()? * 1024,
                is_folder: folders.contains(path),
            })
        })
        .collect();
    // Without even the line of the folder itself, `cd` failed.
    (!sizes.trim().is_empty()).then_some(FolderSizes { entries, partial })
}

fn biggest_first(mut found: FolderSizes, location: &LocationDto) -> FolderSizesDto {
    found
        .entries
        .sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    let listed = LISTED_ENTRIES.min(found.entries.len());
    let other_bytes = found.entries.drain(listed..).map(|e| e.bytes).sum();
    let entries = found.entries.into_iter().map(|entry| SizedEntryDto {
        location: LocationDto {
            path: match location.path.starts_with('/') {
                true => device_join(&location.path, &entry.name),
                false => format!("{}\\{}", location.path.trim_end_matches('\\'), entry.name),
            },
            ..location.clone()
        },
        can_delete: can_delete(&location.path, &entry.name),
        name: entry.name,
        bytes: entry.bytes,
        is_folder: entry.is_folder,
    });
    FolderSizesDto {
        entries: entries.collect(),
        other_bytes,
        partial: found.partial,
    }
}

fn can_delete(folder: &str, name: &str) -> bool {
    if folder.starts_with('/') {
        return name != "Android";
    }
    let in_root = folder.trim_end_matches('\\').len() == 2;
    !(in_root && WINDOWS_OWN.iter().any(|own| own.eq_ignore_ascii_case(name)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dtos::devices::LocationKind;

    #[test]
    fn reads_what_a_device_answers() {
        let output = "./DCIM\n./My Games\n__HD_SIZES__\n4\t./a.txt\n2048\t./DCIM\n9000\t./My Games\n11056\t.\n";
        let found = read_device_sizes(output, false).unwrap();
        let location = LocationDto {
            kind: LocationKind::Device,
            device_id: None,
            path: "/sdcard".into(),
        };
        let sizes = biggest_first(found, &location);
        let paths: Vec<_> = sizes
            .entries
            .iter()
            .map(|e| (e.location.path.as_str(), e.bytes / 1024, e.is_folder))
            .collect();
        assert_eq!(
            paths,
            [
                ("/sdcard/My Games", 9000, true),
                ("/sdcard/DCIM", 2048, true),
                ("/sdcard/a.txt", 4, false)
            ]
        );
        assert!(
            read_device_sizes("sh: cd: /sdcard/x: No such file\n__HD_SIZES__\n", true).is_none()
        );
        // An empty folder answers with itself.
        let empty = read_device_sizes("__HD_SIZES__\n4\t.\n", false).unwrap();
        assert!(empty.entries.is_empty());
    }

    #[test]
    fn what_the_system_needs_is_not_offered_for_deleting() {
        assert!(!can_delete("C:\\", "windows"));
        assert!(!can_delete("C:", "Users"));
        assert!(can_delete("C:\\", "Games"));
        assert!(can_delete("D:\\Old PC", "Windows"));
        assert!(!can_delete("/sdcard", "Android"));
        assert!(can_delete("/sdcard", "DCIM"));
    }

    #[test]
    fn lists_the_biggest_and_adds_up_the_rest() {
        let found = FolderSizes {
            entries: (0..250)
                .map(|n| SizedEntry {
                    name: n.to_string(),
                    bytes: n,
                    is_folder: false,
                })
                .collect(),
            partial: true,
        };
        let location = LocationDto {
            kind: LocationKind::Pc,
            device_id: None,
            path: "D:\\".into(),
        };
        let sizes = biggest_first(found, &location);
        assert_eq!((sizes.entries.len(), sizes.other_bytes), (200, 49 * 50 / 2));
        assert_eq!(sizes.entries[0].location.path, r"D:\249");
        assert!(sizes.partial);
    }
}
