//! Folder listings and file management on the PC, devices, and drives
//! (copyhare-docs: core/services/browse/browse.md).

use super::browse_rules::{
    android_major, device_error, device_join, device_list_command, device_parent, device_root_of,
    is_protected_device_path, is_restricted_device_path, normalize_device_path,
    parse_device_listing, sort_entries, validate_name,
};
use super::entry_guard::is_used_by;
use crate::constants::devices::ADB_LONG_COMMAND_TIMEOUT;
use crate::dtos::browse::{
    BrowseRootDto, DeleteFailureDto, DeleteResultDto, FileEntryDto, FolderListingDto, FreeSpaceDto,
};
use crate::dtos::devices::{LocationDto, LocationKind};
use crate::errors::{AppError, AppResult, codes};
use crate::models::devices::{Device, StorageRoot};
use crate::repositories::common::Database;
use crate::repositories::transfers::TransferJobRepository;
use crate::services::devices::DeviceService;
use crate::transports::disk::{self as local, DeleteFailure};
use crate::utilities::common::paths::quote_for_device_shell;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

/// Items per device delete command, so one command line stays short.
const DELETE_CHUNK: usize = 100;

/// Where a location lives, resolved once per call.
pub(super) enum Side {
    /// PC folders and drives; `read_only` for a write-protected drive.
    Local {
        root: Option<String>,
        read_only: bool,
    },
    Device(DeviceSide),
}

pub(super) struct DeviceSide {
    pub(super) serial: String,
    roots: Vec<String>,
    read_only_roots: Vec<String>,
    android: Option<u32>,
}

impl DeviceSide {
    fn from(device: &Device) -> Self {
        Self {
            serial: device.serial.clone(),
            roots: device
                .storage_roots
                .iter()
                .map(|r| r.path.clone())
                .collect(),
            read_only_roots: device
                .storage_roots
                .iter()
                .filter(|r| r.is_restricted)
                .map(|r| r.path.clone())
                .collect(),
            android: android_major(device.android_version.as_deref()),
        }
    }

    fn roots_or_default(&self) -> Vec<String> {
        if self.roots.is_empty() {
            vec![crate::constants::browse::DEVICE_INTERNAL_ROOT.into()]
        } else {
            self.roots.clone()
        }
    }

    /// Restricted folder, or a folder on a read-only root.
    fn is_restricted(&self, path: &str) -> bool {
        let roots = self.roots_or_default();
        is_restricted_device_path(path, &roots, self.android)
            || device_root_of(path, &roots).is_some_and(|r| self.read_only_roots.contains(r))
    }
}

pub struct BrowseService {
    pub(super) devices: Arc<DeviceService>,
    /// Where unfinished transfers are read from; `None` skips the check (the transfers' own use).
    transfers: Option<Arc<Database>>,
    /// The stop signals of the folders being measured, by the id the caller gave.
    pub(super) measuring: Mutex<HashMap<Uuid, Arc<AtomicBool>>>,
}

impl BrowseService {
    pub fn new(devices: Arc<DeviceService>) -> Self {
        Self {
            devices,
            transfers: None,
            measuring: Mutex::default(),
        }
    }

    /// Refuses to rename or delete what an unfinished transfer uses.
    pub fn guarding_transfers(devices: Arc<DeviceService>, db: Arc<Database>) -> Self {
        Self {
            devices,
            transfers: Some(db),
            measuring: Mutex::default(),
        }
    }

    fn require_unused(&self, side: &Side, locations: &[LocationDto]) -> AppResult<()> {
        let Some(db) = &self.transfers else {
            return Ok(());
        };
        let serial = match side {
            Side::Device(device) => Some(device.serial.as_str()),
            Side::Local { .. } => None,
        };
        let jobs = TransferJobRepository::new(db).find_active()?;
        let used = locations
            .iter()
            .find(|l| jobs.iter().any(|job| is_used_by(job, l, serial)));
        match used {
            Some(location) => Err(AppError::new(
                codes::ENTRY_IN_USE,
                "An unfinished transfer uses this item",
            )
            .with_details(serde_json::json!({ "path": location.path }))),
            None => Ok(()),
        }
    }

    pub(super) fn resolve(&self, location: &LocationDto) -> AppResult<Side> {
        match location.kind {
            LocationKind::Pc => {
                local::drive_root(&location.path)
                    .ok_or_else(|| AppError::path_unsafe("PC paths start with a drive letter"))?;
                Ok(Side::Local {
                    root: None,
                    read_only: false,
                })
            }
            LocationKind::Drive => {
                let device = self.device_of(location)?;
                let root = device.storage_roots.first().ok_or_else(|| {
                    AppError::new(codes::DEVICE_DISCONNECTED, "The drive is gone")
                })?;
                if !location
                    .path
                    .to_lowercase()
                    .starts_with(&root.path.to_lowercase())
                {
                    return Err(AppError::path_unsafe("The path is not on this drive"));
                }
                Ok(Side::Local {
                    root: Some(root.path.clone()),
                    read_only: root.is_restricted,
                })
            }
            LocationKind::Device => {
                let device = self.device_of(location)?;
                if device.kind.is_drive() {
                    return Err(AppError::validation("This device is a drive"));
                }
                if !location.path.starts_with('/') {
                    return Err(AppError::path_unsafe("Device paths start with /"));
                }
                Ok(Side::Device(DeviceSide::from(&device)))
            }
        }
    }

    fn device_of(&self, location: &LocationDto) -> AppResult<Device> {
        let id = location
            .device_id
            .ok_or_else(|| AppError::validation("A device or drive location needs its device"))?;
        self.devices.require_connected(id)
    }

    /// Entries of one folder, folders first, then names in natural order.
    pub fn list_folder(
        &self,
        location: &LocationDto,
        show_hidden: bool,
    ) -> AppResult<FolderListingDto> {
        match self.resolve(location)? {
            Side::Local { root, read_only } => {
                let mut entries = local::list_folder(&location.path, show_hidden)?;
                if read_only {
                    entries.iter_mut().for_each(|e| e.is_read_only = true);
                }
                sort_entries(&mut entries);
                let parent =
                    local_parent(&location.path, root.as_deref()).map(|path| LocationDto {
                        path,
                        ..location.clone()
                    });
                Ok(FolderListingDto {
                    location: location.clone(),
                    parent,
                    entries: entries.into_iter().map(FileEntryDto::from).collect(),
                    is_restricted: read_only,
                })
            }
            Side::Device(side) => {
                let path = normalize_device_path(&location.path);
                let restricted = side.is_restricted(&path);
                let quoted = quote_for_device_shell(&format!("{}/", path.trim_end_matches('/')))?;
                let (output, status) = self
                    .devices
                    .adb_runner()
                    .shell_status(&side.serial, &device_list_command(&quoted))?;
                let entries = match status {
                    Some(0) => parse_device_listing(&output, &path, show_hidden, restricted),
                    _ if restricted => Vec::new(),
                    _ => return Err(device_error(&output, codes::FOLDER_NOT_FOUND)),
                };
                let parent = device_parent(&path, &side.roots_or_default()).map(|p| LocationDto {
                    path: p,
                    ..location.clone()
                });
                Ok(FolderListingDto {
                    location: LocationDto {
                        path,
                        ..location.clone()
                    },
                    parent,
                    entries: entries.into_iter().map(FileEntryDto::from).collect(),
                    is_restricted: restricted,
                })
            }
        }
    }

    /// Where browsing can start: PC folders and drives, or one device's storages.
    pub fn list_storage_roots(&self, device_id: Option<Uuid>) -> AppResult<Vec<BrowseRootDto>> {
        let Some(id) = device_id else {
            let mut roots: Vec<BrowseRootDto> = local::user_folders()
                .into_iter()
                .map(|(path, label)| BrowseRootDto {
                    location: LocationDto {
                        kind: LocationKind::Pc,
                        device_id: None,
                        path,
                    },
                    label,
                    total_bytes: 0,
                    free_bytes: 0,
                    is_removable: false,
                    is_restricted: false,
                    file_system: None,
                })
                .collect();
            for drive in self.devices.list_devices() {
                if drive.kind.is_drive() {
                    roots.extend(
                        drive.storage_roots.iter().map(|r| {
                            root_dto(r, LocationKind::Drive, drive.id, &drive.display_name)
                        }),
                    );
                }
            }
            return Ok(roots);
        };
        let device = self.devices.require_connected(id)?;
        if device.kind.is_drive() {
            let name = device.display_name();
            return Ok(device
                .storage_roots
                .iter()
                .map(|r| root_dto(r, LocationKind::Drive, id, &name))
                .collect());
        }
        let mut roots = self.devices.read_storage(&device.serial);
        if roots.is_empty() {
            roots = device.storage_roots.clone();
        }
        Ok(roots
            .iter()
            .map(|r| BrowseRootDto {
                location: LocationDto {
                    kind: LocationKind::Device,
                    device_id: Some(id),
                    path: r.path.clone(),
                },
                label: r.label.clone(),
                total_bytes: r.total_bytes,
                free_bytes: r.free_bytes,
                is_removable: r.is_removable,
                is_restricted: r.is_restricted,
                file_system: r.file_system.clone(),
            })
            .collect())
    }

    /// A new folder in `parent`.
    pub fn create_folder(&self, parent: &LocationDto, name: &str) -> AppResult<FileEntryDto> {
        let side = self.resolve(parent)?;
        let name = validate_name(name, matches!(side, Side::Local { .. }))?;
        self.require_writable_side(&side, parent)?;
        match side {
            Side::Local { .. } => {
                let path = local_join(&parent.path, &name);
                if local::to_long_path(&path).exists() {
                    return Err(AppError::new(codes::NAME_TAKEN, "That name is taken"));
                }
                Ok(local::create_folder(&path)?.into())
            }
            Side::Device(side) => {
                let path = device_join(&normalize_device_path(&parent.path), &name);
                let quoted = quote_for_device_shell(&path)?;
                let command = format!("mkdir {quoted} && {}", stat_command(&quoted));
                let (output, status) = self
                    .devices
                    .adb_runner()
                    .shell_status(&side.serial, &command)?;
                if status != Some(0) {
                    return Err(device_error(&output, codes::FOLDER_NOT_FOUND));
                }
                one_entry(&output, &normalize_device_path(&parent.path))
            }
        }
    }

    /// Renames a file or folder in its own folder.
    pub fn rename_entry(&self, location: &LocationDto, new_name: &str) -> AppResult<FileEntryDto> {
        let side = self.resolve(location)?;
        let name = validate_name(new_name, matches!(side, Side::Local { .. }))?;
        self.require_unused(&side, std::slice::from_ref(location))?;
        match side {
            Side::Local { root, read_only } => {
                if read_only {
                    return Err(restricted());
                }
                if local_parent(&location.path, root.as_deref()).is_none() {
                    return Err(AppError::path_unsafe("A drive root cannot be renamed"));
                }
                Ok(local::rename(&location.path, &name)?.into())
            }
            Side::Device(side) => {
                let path = normalize_device_path(&location.path);
                if is_protected_device_path(&path, &side.roots_or_default()) {
                    return Err(AppError::path_unsafe("A storage root cannot be renamed"));
                }
                if side.is_restricted(&path) {
                    return Err(restricted());
                }
                let folder = path.rsplit_once('/').map_or("/", |(p, _)| p).to_string();
                let target = device_join(&folder, &name);
                let (from, to) = (
                    quote_for_device_shell(&path)?,
                    quote_for_device_shell(&target)?,
                );
                // Internal storage ignores case, so a change of case goes through a temporary name.
                let command = if target.to_lowercase() == path.to_lowercase() {
                    let temp = quote_for_device_shell(&format!("{target}.copyhare-rename"))?;
                    format!(
                        "mv {from} {temp} && mv {temp} {to} && {}",
                        stat_command(&to)
                    )
                } else {
                    format!(
                        "if [ ! -e {from} ] && [ ! -L {from} ]; then echo 'No such file' >&2; false; \
                         elif [ -e {to} ] || [ -L {to} ]; then echo 'File exists' >&2; false; \
                         else mv {from} {to} && {}; fi",
                        stat_command(&to)
                    )
                };
                let (output, status) = self
                    .devices
                    .adb_runner()
                    .shell_status(&side.serial, &command)?;
                if status != Some(0) {
                    return Err(device_error(&output, codes::ENTRY_NOT_FOUND));
                }
                one_entry(&output, &folder)
            }
        }
    }

    /// Deletes items on one side: the recycle bin on the PC, for good (after confirmation) elsewhere.
    pub fn delete_entries(
        &self,
        locations: &[LocationDto],
        confirmed: bool,
    ) -> AppResult<DeleteResultDto> {
        let first = locations
            .first()
            .ok_or_else(|| AppError::validation("Nothing to delete"))?;
        if locations
            .iter()
            .any(|l| l.kind != first.kind || l.device_id != first.device_id)
        {
            return Err(AppError::validation("Every item must be on the same side"));
        }
        let paths: Vec<String> = locations.iter().map(|l| l.path.clone()).collect();
        let side = self.resolve(first)?;
        self.require_unused(&side, locations)?;
        let (failures, recycled) = match side {
            Side::Local { root, read_only } => {
                if paths
                    .iter()
                    .any(|p| local_parent(p, root.as_deref()).is_none())
                {
                    return Err(AppError::path_unsafe("A drive root cannot be deleted"));
                }
                if read_only {
                    return Err(restricted());
                }
                if paths.iter().all(|p| local::has_recycle_bin(p)) {
                    (local::move_to_recycle_bin(&paths), true)
                } else if !confirmed {
                    return Err(confirmation());
                } else {
                    (local::delete_permanently(&paths), false)
                }
            }
            Side::Device(side) => {
                let roots = side.roots_or_default();
                let paths: Vec<String> = paths.iter().map(|p| normalize_device_path(p)).collect();
                if paths.iter().any(|p| is_protected_device_path(p, &roots)) {
                    return Err(AppError::path_unsafe("A storage root cannot be deleted"));
                }
                if paths.iter().any(|p| side.is_restricted(p)) {
                    return Err(restricted());
                }
                if !confirmed {
                    return Err(confirmation());
                }
                (self.delete_on_device(&side.serial, &paths)?, false)
            }
        };
        let deleted = (locations.len() - failures.len()) as u32;
        tracing::info!(deleted, failed = failures.len(), recycled, "items deleted");
        Ok(DeleteResultDto {
            deleted,
            error_code: (!failures.is_empty()).then(|| codes::DELETE_FAILED.to_string()),
            failed: failures
                .into_iter()
                .map(|f| DeleteFailureDto {
                    path: f.path,
                    code: f.code.to_string(),
                })
                .collect(),
            recycled,
        })
    }

    /// One command per chunk; each item prints `M<i>` when missing or `F<i>` when it stayed.
    fn delete_on_device(&self, serial: &str, paths: &[String]) -> AppResult<Vec<DeleteFailure>> {
        let mut failures = Vec::new();
        for (chunk_index, chunk) in paths.chunks(DELETE_CHUNK).enumerate() {
            let mut script = Vec::with_capacity(chunk.len());
            for (i, path) in chunk.iter().enumerate() {
                let q = quote_for_device_shell(path)?;
                script.push(format!(
                    "if [ -e {q} ] || [ -L {q} ]; then rm -rf {q} 2>/dev/null; \
                     if [ -e {q} ] || [ -L {q} ]; then echo F{i}; fi; else echo M{i}; fi"
                ));
            }
            let (output, _) = self.devices.adb_runner().shell_status_within(
                serial,
                &script.join("\n"),
                ADB_LONG_COMMAND_TIMEOUT,
            )?;
            for line in output.lines() {
                let line = line.trim();
                let (code, index) = match line.split_at_checked(1) {
                    Some(("M", n)) => (codes::ENTRY_NOT_FOUND, n),
                    Some(("F", n)) => (codes::DELETE_FAILED, n),
                    _ => continue,
                };
                if let Some(path) = index.parse::<usize>().ok().and_then(|n| chunk.get(n)) {
                    failures.push(DeleteFailure {
                        path: path.clone(),
                        code,
                    });
                }
            }
            tracing::debug!(chunk_index, "device delete chunk done");
        }
        Ok(failures)
    }

    /// Total and free space where a location lives.
    pub fn get_free_space(&self, location: &LocationDto) -> AppResult<FreeSpaceDto> {
        match self.resolve(location)? {
            Side::Local { .. } => Ok(local::free_space(&location.path)?.into()),
            Side::Device(side) => {
                let roots = self.devices.read_storage(&side.serial);
                let paths: Vec<String> = roots.iter().map(|r| r.path.clone()).collect();
                let root = device_root_of(&location.path, &paths)
                    .and_then(|p| roots.iter().find(|r| &r.path == p))
                    .ok_or_else(|| {
                        AppError::new(codes::FOLDER_NOT_FOUND, "No storage holds this folder")
                    })?;
                Ok(FreeSpaceDto {
                    total_bytes: root.total_bytes,
                    free_bytes: root.free_bytes,
                    file_system: root.file_system.clone(),
                    block_bytes: self.device_block_bytes(&side.serial, &root.path),
                })
            }
        }
    }

    /// Refuses restricted or read-only destinations before any write.
    pub fn require_writable(&self, location: &LocationDto) -> AppResult<()> {
        let side = self.resolve(location)?;
        self.require_writable_side(&side, location)
    }

    fn require_writable_side(&self, side: &Side, location: &LocationDto) -> AppResult<()> {
        match side {
            Side::Local {
                read_only: true, ..
            } => Err(restricted()),
            Side::Local { .. } => {
                if local::to_long_path(&location.path).is_dir() {
                    Ok(())
                } else {
                    Err(AppError::new(codes::FOLDER_NOT_FOUND, "The folder is gone"))
                }
            }
            Side::Device(device) if device.is_restricted(&location.path) => Err(restricted()),
            Side::Device(_) => Ok(()),
        }
    }
}

/// `find` on one path, printing it like a listing entry.
fn stat_command(quoted: &str) -> String {
    device_list_command(quoted).replace("-mindepth 1 -maxdepth 1", "-maxdepth 0")
}

/// Reads back the one item `stat_command` printed. At depth 0 `find` prints the whole path for `%f`,
/// so the name is the part after the last slash.
fn one_entry(output: &str, folder: &str) -> AppResult<FileEntryDto> {
    let mut entry = parse_device_listing(output, folder, true, false)
        .into_iter()
        .next()
        .ok_or_else(|| AppError::new(codes::ENTRY_NOT_FOUND, "The item could not be read back"))?;
    let short = entry
        .name
        .trim_end_matches('/')
        .rsplit_once('/')
        .map(|(_, name)| name.to_string());
    if let Some(name) = short {
        entry.path = device_join(folder, &name);
        entry.name = name;
    }
    Ok(entry.into())
}

fn local_join(folder: &str, name: &str) -> String {
    format!("{}\\{name}", folder.trim_end_matches(['\\', '/']))
}

/// The folder above a PC or drive path, or `None` at a drive root.
fn local_parent(path: &str, root: Option<&str>) -> Option<String> {
    let trimmed = path.trim_end_matches(['\\', '/']);
    if root.is_some_and(|r| r.trim_end_matches('\\').eq_ignore_ascii_case(trimmed)) {
        return None;
    }
    Path::new(path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .filter(|p| !p.is_empty())
}

fn root_dto(root: &StorageRoot, kind: LocationKind, id: Uuid, name: &str) -> BrowseRootDto {
    BrowseRootDto {
        location: LocationDto {
            kind,
            device_id: Some(id),
            path: root.path.clone(),
        },
        label: name.to_string(),
        total_bytes: root.total_bytes,
        free_bytes: root.free_bytes,
        is_removable: root.is_removable,
        is_restricted: root.is_restricted,
        file_system: root.file_system.clone(),
    }
}

fn restricted() -> AppError {
    AppError::new(
        codes::DEVICE_PATH_RESTRICTED,
        "Changes are not allowed in this folder",
    )
}

fn confirmation() -> AppError {
    AppError::new(codes::CONFIRMATION_REQUIRED, "Confirm to delete for good")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::devices::tests as device_tests;

    fn service() -> BrowseService {
        BrowseService::new(Arc::new(device_tests::service()))
    }

    fn pc(path: &str) -> LocationDto {
        LocationDto {
            kind: LocationKind::Pc,
            device_id: None,
            path: path.into(),
        }
    }

    #[test]
    fn manages_pc_folders() {
        let dir = std::env::temp_dir().join(format!("hd-browse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let root = dir.to_string_lossy().into_owned();
        let browse = service();

        let made = browse.create_folder(&pc(&root), " file10 ").unwrap();
        assert_eq!(made.name, "file10");
        browse.create_folder(&pc(&root), "file2").unwrap();
        std::fs::write(dir.join("a.txt"), b"x").unwrap();
        assert_eq!(
            browse.create_folder(&pc(&root), "FILE2").unwrap_err().code,
            codes::NAME_TAKEN
        );
        assert_eq!(
            browse.create_folder(&pc(&root), "a:b").unwrap_err().code,
            codes::NAME_INVALID
        );

        let listing = browse.list_folder(&pc(&root), false).unwrap();
        let names: Vec<_> = listing.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["file2", "file10", "a.txt"]);
        assert_eq!(
            listing.parent.unwrap().path,
            dir.parent().unwrap().to_string_lossy()
        );

        let renamed = browse
            .rename_entry(&pc(&format!("{root}\\a.txt")), "b.txt")
            .unwrap();
        assert_eq!(renamed.name, "b.txt");

        let gone = browse
            .delete_entries(
                &[pc(&format!("{root}\\file2")), pc(&format!("{root}\\nope"))],
                true,
            )
            .unwrap();
        assert_eq!(gone.deleted, 1);
        assert_eq!(gone.failed[0].code, codes::ENTRY_NOT_FOUND);
        assert_eq!(gone.error_code.as_deref(), Some(codes::DELETE_FAILED));

        assert_eq!(
            browse.delete_entries(&[pc(r"C:\")], true).unwrap_err().code,
            codes::PATH_UNSAFE
        );
        assert_eq!(
            browse
                .list_folder(&pc(&format!("{root}\\missing")), false)
                .unwrap_err()
                .code,
            codes::FOLDER_NOT_FOUND
        );
        assert!(browse.get_free_space(&pc(&root)).unwrap().total_bytes > 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn items_of_unfinished_transfers_stay() {
        use super::super::entry_guard::tests::job;
        use crate::enums::transfers::TransferStatus;
        let dir = std::env::temp_dir().join(format!("hd-in-use-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Island")).unwrap();
        std::fs::create_dir_all(dir.join("Desert")).unwrap();
        let path = |name: &str| pc(&dir.join(name).to_string_lossy());
        let db = Arc::new(Database::open_in_memory().unwrap());
        let jobs = TransferJobRepository::new(&db);
        let waiting = jobs
            .insert(job(&path("Island").path, TransferStatus::WaitingForDevice))
            .unwrap();
        let browse =
            BrowseService::guarding_transfers(Arc::new(device_tests::service()), Arc::clone(&db));

        let refused = browse.rename_entry(&path("Island"), "New").unwrap_err();
        assert_eq!(refused.code, codes::ENTRY_IN_USE);
        // One used item stops the whole delete, before anything is gone.
        let refused = browse
            .delete_entries(&[path("Desert"), path("Island")], true)
            .unwrap_err();
        assert_eq!(refused.code, codes::ENTRY_IN_USE);
        assert!(dir.join("Desert").exists() && dir.join("Island").exists());
        assert!(browse.rename_entry(&path("Desert"), "Luigi").is_ok());

        jobs.update_status(waiting.base.id, TransferStatus::Cancelled, None)
            .unwrap();
        assert!(browse.rename_entry(&path("Island"), "New").is_ok());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn device_locations_need_a_connected_device() {
        let browse = service();
        let location = LocationDto {
            kind: LocationKind::Device,
            device_id: Some(Uuid::now_v7()),
            path: "/sdcard".into(),
        };
        assert_eq!(
            browse.list_folder(&location, false).unwrap_err().code,
            codes::DEVICE_NOT_FOUND
        );
        let no_device = LocationDto {
            device_id: None,
            ..location
        };
        assert_eq!(
            browse.list_folder(&no_device, false).unwrap_err().code,
            codes::VALIDATION_FAILED
        );
        assert_eq!(
            browse.list_folder(&pc("relative"), false).unwrap_err().code,
            codes::PATH_UNSAFE
        );
    }

    #[test]
    fn single_device_entries_keep_only_their_name() {
        let entry = one_entry(
            "d\t0\t1797562102.1\t/sdcard/hd-live-test/File2\0",
            "/sdcard/hd-live-test",
        )
        .unwrap();
        assert_eq!(entry.name, "File2");
        assert_eq!(entry.path, "/sdcard/hd-live-test/File2");
        let plain = one_entry("f\t5\t1\tit's.txt\0", "/sdcard").unwrap();
        assert_eq!(
            (plain.name.as_str(), plain.path.as_str()),
            ("it's.txt", "/sdcard/it's.txt")
        );
    }

    #[test]
    fn local_parents_stop_at_roots() {
        assert_eq!(local_parent(r"D:\Games\x", None).unwrap(), r"D:\Games");
        assert_eq!(local_parent(r"D:\Games", None).unwrap(), r"D:\");
        assert_eq!(local_parent(r"D:\", None), None);
        assert_eq!(local_parent(r"E:\", Some(r"E:\")), None);
        assert_eq!(local_join(r"D:\", "a"), r"D:\a");
    }

    #[test]
    #[ignore = "needs a connected Android device; writes /sdcard/hd-live-test and removes it"]
    fn live_manages_files_on_the_device() {
        use crate::config::Config;
        use crate::enums::devices::connection::DeviceKind;
        use crate::repositories::common::Database;
        use crate::services::devices::SystemSources;

        let devices = Arc::new(DeviceService::new(
            &Config::from_env().unwrap(),
            Arc::new(Database::open_in_memory().unwrap()),
            Box::new(SystemSources),
        ));
        assert!(devices.prepare_adb(false).ready, "adb is not ready");
        devices.poll();
        let phone = devices
            .list_devices()
            .into_iter()
            .find(|d| d.kind == DeviceKind::AndroidDevice)
            .expect("no Android device");
        let browse = BrowseService::new(devices);
        let at = |path: &str| LocationDto {
            kind: LocationKind::Device,
            device_id: Some(phone.id),
            path: path.into(),
        };
        let base = "/sdcard/hd-live-test";
        let inside = |name: &str| at(&format!("{base}/{name}"));

        browse
            .create_folder(&at("/sdcard"), "hd-live-test")
            .unwrap();
        assert_eq!(
            browse
                .create_folder(&at("/sdcard"), "hd-live-test")
                .unwrap_err()
                .code,
            codes::NAME_TAKEN
        );
        for name in ["it's a test", "file10", "file2", ".hidden", "a:b?"] {
            browse.create_folder(&at(base), name).unwrap();
        }
        let listing = browse.list_folder(&at(base), false).unwrap();
        let names: Vec<_> = listing.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["a:b?", "file2", "file10", "it's a test"]);
        assert_eq!(listing.parent.unwrap().path, "/sdcard");
        assert_eq!(
            browse.list_folder(&at(base), true).unwrap().entries.len(),
            5
        );

        assert_eq!(
            browse.rename_entry(&inside("file2"), "File2").unwrap().name,
            "File2"
        );
        assert_eq!(
            browse
                .rename_entry(&inside("File2"), "file10")
                .unwrap_err()
                .code,
            codes::NAME_TAKEN
        );
        assert_eq!(
            browse.rename_entry(&inside("gone"), "x").unwrap_err().code,
            codes::ENTRY_NOT_FOUND
        );
        assert_eq!(
            browse.delete_entries(&[at(base)], false).unwrap_err().code,
            codes::CONFIRMATION_REQUIRED
        );
        assert_eq!(
            browse
                .delete_entries(&[at("/sdcard")], true)
                .unwrap_err()
                .code,
            codes::PATH_UNSAFE
        );
        assert_eq!(
            browse
                .create_folder(&at("/sdcard/Android/data"), "x")
                .unwrap_err()
                .code,
            codes::DEVICE_PATH_RESTRICTED
        );
        let result = browse
            .delete_entries(&[inside("file10"), inside("nope")], true)
            .unwrap();
        assert_eq!(result.deleted, 1);
        assert_eq!(result.failed[0].code, codes::ENTRY_NOT_FOUND);
        assert!(browse.get_free_space(&at(base)).unwrap().free_bytes > 0);
        assert_eq!(browse.delete_entries(&[at(base)], true).unwrap().deleted, 1);
        assert_eq!(
            browse.list_folder(&at(base), false).unwrap_err().code,
            codes::FOLDER_NOT_FOUND
        );
    }
}
