//! Builds a plan: scan and destination listing at once, then the planner's rules
//! (copyhare-docs: core/services/transfers/transfers.md#plantransfer).

use super::transfer_sides::no_recycle_bin;
use crate::constants::devices::ADB_LONG_COMMAND_TIMEOUT;
use crate::constants::transfers::{FAT32_MAX_FILE_BYTES, LANES_MAX, SPACE_MARGIN_BYTES};
use crate::dtos::browse::FreeSpaceDto;
use crate::dtos::devices::{LocationDto, LocationKind};
use crate::dtos::settings::Settings;
use crate::dtos::transfers::NewTransferDto;
use crate::engines::transfers::device_scanner::{list_local_targets, scan_device_source};
use crate::engines::transfers::local_copier::pick_worker_count;
use crate::engines::transfers::planner::{
    Decision, check_space, check_target, compare_with_listing, forgive_fat_times,
    keep_both_file_name, rename_top, split_lanes,
};
use crate::engines::transfers::scanner::{
    ScanResult, excluded, list_device_targets, probe_keeps_modified_time, scan_source,
};
use crate::engines::transfers::what_fits::{Need, size_on_target, what_fits};
use crate::engines::transfers::windows_names::map_windows_names;
use crate::enums::devices::connection::DriveMedia;
use crate::enums::transfers::{
    ConflictPolicy, FileIssueKind, TransferDirection, TransferMode, TransferStrategy, VerifyMode,
};
use crate::errors::{AppError, AppResult, codes};
use crate::models::transfers::{
    CopyWay, DestinationListing, FileIssue, PlannedFile, PlannedFolder, TransferJob, TransferPlan,
};
use crate::services::browse::{BrowseService, normalize_device_path};
use crate::services::devices::DeviceService;
use crate::transports::disk::{DRIVE_FOLDERS, has_recycle_bin, read_media, to_long_path};
use crate::utilities::common::paths::{quote_for_device_shell, to_windows_name};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::time::Instant;
use uuid::Uuid;

/// Everything a plan is made from: a new transfer's options, or a job being run again.
#[derive(Debug, Clone)]
pub(crate) struct PlanRequest {
    pub sources: Vec<LocationDto>,
    pub destination: LocationDto,
    pub mode: TransferMode,
    /// `None` when the user has not chosen yet: an existing destination is then reported, not resolved.
    pub policy: Option<ConflictPolicy>,
    pub verify_mode: VerifyMode,
    pub lanes: u32,
    pub exclude: Vec<String>,
    pub skip_too_large: bool,
    pub preset_id: Option<Uuid>,
    /// Keep-both names chosen on an earlier run.
    pub renames: Vec<(String, String)>,
    /// A later run of a job: in a move, originals already moved are gone from the PC.
    pub rerun: bool,
    /// Space other running transfers will still fill on the same storage.
    pub reserved_bytes: u64,
}

impl PlanRequest {
    /// What `dto` leaves open comes from the settings.
    pub fn from_dto(dto: NewTransferDto, settings: &Settings) -> AppResult<Self> {
        let lanes = dto.lanes.unwrap_or(settings.lanes);
        if !(1..=LANES_MAX).contains(&lanes) {
            return Err(AppError::validation(format!(
                "Lanes must be 1 to {LANES_MAX}"
            )));
        }
        Ok(Self {
            sources: dto.sources,
            destination: dto.destination,
            mode: dto.mode.unwrap_or(TransferMode::Copy),
            policy: dto.policy,
            verify_mode: dto.verify_mode.unwrap_or(settings.verify_mode),
            lanes,
            exclude: dto.exclude,
            skip_too_large: dto.skip_too_large.unwrap_or(false),
            preset_id: dto.preset_id,
            renames: Vec::new(),
            rerun: false,
            reserved_bytes: 0,
        })
    }

    /// A later run of a job: only what is missing or different goes. Replace deleted on the first run
    /// and keep-both picked its names then; what Overwrite has copied is the same now. All go on as Resume.
    pub fn for_rerun(job: &TransferJob) -> Self {
        let policy = match job.policy {
            ConflictPolicy::Replace | ConflictPolicy::Overwrite | ConflictPolicy::KeepBoth => {
                ConflictPolicy::Resume
            }
            other => other,
        };
        Self {
            sources: job.sources.clone(),
            destination: job.destination.clone(),
            mode: job.mode,
            policy: Some(policy),
            verify_mode: job.verify_mode,
            lanes: job.lanes,
            exclude: job.exclude.clone(),
            skip_too_large: job.skip_too_large,
            preset_id: job.preset_id,
            renames: job.renames.clone(),
            rerun: true,
            reserved_bytes: 0,
        }
    }
}

/// The name a source has inside the archive (its last path part).
pub(crate) fn top_name(path: &str) -> String {
    let trimmed = path.trim_end_matches(['\\', '/']);
    // A drive root (`E:\`) is named by its letter.
    trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed)
        .trim_end_matches(':')
        .to_string()
}

/// Takes out the sources an earlier run of a move may have removed: gone, while the folder they were in is
/// still there (a removed drive takes that too, and stays an error). The caller checks they are on the device.
fn take_moved_sources(paths: &mut Vec<String>) -> Vec<String> {
    let gone = |path: &String| {
        let path = std::path::Path::new(path.trim_end_matches(['\\', '/']));
        std::fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            && path.parent().is_some_and(std::path::Path::is_dir)
    };
    let (moved, left) = std::mem::take(paths).into_iter().partition(gone);
    *paths = left;
    moved
}

/// The FAT family limits files to 4 GB; exFAT does not.
fn is_fat32(file_system: Option<&str>) -> bool {
    file_system.is_some_and(|fs| {
        let fs = fs.to_lowercase();
        !fs.contains("exfat") && (fs.contains("vfat") || fs.contains("fat32") || fs == "msdos")
    })
}

/// What both ends hold, however it was found out: what is copied, and what is already at the destination.
struct Sides {
    serial: String,
    device_id: Uuid,
    source_root: String,
    target_root: String,
    scan: ScanResult,
    renamed: Vec<FileIssue>,
    listing: DestinationListing,
    renames: Vec<(String, String)>,
    destination_exists: bool,
    delete_first: Vec<String>,
    replaced_bytes: u64,
    way: CopyWay,
}

/// Remembers which drive each PC folder is on, and follows a drive that came back under another letter.
fn settle(devices: &DeviceService, request: &PlanRequest) -> AppResult<PlanRequest> {
    let mut request = request.clone();
    let ends = std::iter::once(&mut request.destination).chain(&mut request.sources);
    for end in ends.filter(|end| end.kind != LocationKind::Device) {
        match end.device_id {
            Some(id) => {
                let (_, root) = devices.require_drive(id)?;
                if let Some(rest) = end.path.get(root.len()..) {
                    end.path = format!("{root}{rest}");
                }
            }
            // A network folder has no drive of its own here.
            None => end.device_id = devices.drive_of(&end.path).map(|drive| drive.id),
        }
    }
    Ok(request)
}

/// Makes the plan. `counted` rises while the scan runs, for "Checking… 41,067 files".
pub(crate) fn build_plan(
    devices: &DeviceService,
    browse: &BrowseService,
    request: &PlanRequest,
    counted: &AtomicU64,
) -> AppResult<TransferPlan> {
    let mut policy = request.policy.unwrap_or(ConflictPolicy::Resume);
    if policy == ConflictPolicy::Replace && !replace_removes(&request.destination) {
        policy = ConflictPolicy::Overwrite;
    }
    let direction = check_target(&request.sources, &request.destination, request.mode, policy)?;
    let request = &settle(devices, request)?;
    let sides = match direction {
        TransferDirection::DeviceToPc => {
            look_from_device(devices, browse, request, policy, counted)?
        }
        TransferDirection::PcToDevice => look_from_pc(devices, browse, request, policy, counted)?,
        TransferDirection::DriveToDrive => {
            if check_places(request)? && !request.rerun {
                // A copy next to its original always gets another name.
                policy = ConflictPolicy::KeepBoth;
            }
            look_between_drives(devices, browse, request, policy, counted)?
        }
    };
    Ok(finish_plan(browse, request, direction, policy, sides))
}

/// The names Keep both uses at the destination (earlier choices, or new ones now), applied to the scan.
fn keep_both(
    request: &PlanRequest,
    policy: ConflictPolicy,
    names: &[String],
    scan: &mut ScanResult,
    taken: impl Fn(&str) -> bool,
) -> Vec<(String, String)> {
    let mut renames = request.renames.clone();
    if policy == ConflictPolicy::KeepBoth && renames.is_empty() {
        let mut chosen: HashSet<String> = HashSet::new();
        for name in names.iter().filter(|n| taken(n)) {
            let is_file = scan.files.iter().any(|f| f.relative == **name);
            let new = keep_both_file_name(name, is_file, |c| {
                taken(c) || chosen.contains(c) || names.iter().any(|n| n == c)
            });
            chosen.insert(new.clone());
            renames.push((name.clone(), new));
        }
    }
    for (from, to) in &renames {
        for file in &mut scan.files {
            file.relative = rename_top(&file.relative, from, to);
        }
        for folder in &mut scan.folders {
            folder.relative = rename_top(&folder.relative, from, to);
        }
    }
    renames
}

/// PC files going to a device: the walk and the device's listing run at once.
fn look_from_pc(
    devices: &DeviceService,
    browse: &BrowseService,
    request: &PlanRequest,
    policy: ConflictPolicy,
    counted: &AtomicU64,
) -> AppResult<Sides> {
    let device_id = request
        .destination
        .device_id
        .ok_or_else(|| AppError::validation("The destination has no device"))?;
    let device = devices.require_connected(device_id)?;
    browse.require_writable(&request.destination)?;
    let target_root = match request.destination.path.trim_end_matches('/') {
        "" => "/".to_string(),
        path => path.to_string(),
    };
    quote_for_device_shell(&target_root)?;
    let runner = devices.adb_runner();
    let mut source_paths: Vec<String> = request.sources.iter().map(|s| s.path.clone()).collect();
    let names: Vec<String> = source_paths.iter().map(|p| top_name(p)).collect();
    let renamed = |name: &str| {
        request
            .renames
            .iter()
            .find(|(from, _)| from == name)
            .map_or_else(|| name.to_string(), |(_, to)| to.clone())
    };
    let device_names: Vec<String> = names.iter().map(|n| renamed(n)).collect();
    for name in &device_names {
        quote_for_device_shell(name)?;
    }

    let moved = if request.rerun && request.mode == TransferMode::Move {
        take_moved_sources(&mut source_paths)
    } else {
        Vec::new()
    };

    let (scan, listing) = std::thread::scope(|scope| {
        let scan = scope.spawn(|| scan_source(&source_paths, &request.exclude, false, counted));
        let listing = list_device_targets(runner, &device.serial, &target_root, &device_names);
        let scan = scan
            .join()
            .unwrap_or_else(|_| Err(AppError::internal("The scan stopped")));
        (scan, listing)
    });
    let mut scan = scan?;
    let (mut listing, tops) = listing?;
    if let Some(lost) = moved
        .iter()
        .find(|path| !tops.contains(&renamed(&top_name(path))))
    {
        return Err(AppError::new(
            codes::SOURCE_MISSING,
            format!("{lost} is not there any more"),
        ));
    }

    let renames = keep_both(request, policy, &names, &mut scan, |name| {
        tops.contains(name)
    });

    let destination_exists = device_names.iter().any(|n| tops.contains(n));
    let mut delete_first = Vec::new();
    let mut replaced_bytes = 0;
    if policy == ConflictPolicy::Replace {
        for name in device_names.iter().filter(|n| tops.contains(*n)) {
            delete_first.push(format!("{}/{name}", target_root.trim_end_matches('/')));
        }
        replaced_bytes = listing.files.values().map(|f| f.size).sum();
    }
    if policy == ConflictPolicy::Resume && !listing.files.is_empty() {
        listing.keeps_modified_time =
            probe_keeps_modified_time(runner, &device.serial, &target_root);
    }

    Ok(Sides {
        serial: device.serial,
        device_id,
        source_root: String::new(),
        target_root,
        scan,
        renamed: Vec::new(),
        listing,
        renames,
        destination_exists,
        delete_first,
        replaced_bytes,
        way: CopyWay::default(),
    })
}

/// The one folder all device sources are in, and their names.
fn split_device_sources(sources: &[LocationDto]) -> AppResult<(String, Vec<String>)> {
    let mut root: Option<String> = None;
    let mut names = Vec::with_capacity(sources.len());
    for source in sources {
        let path = normalize_device_path(&source.path);
        let (parent, name) = path
            .rsplit_once('/')
            .filter(|(_, name)| !name.is_empty())
            .ok_or_else(|| AppError::validation("Choose files or folders below the root"))?;
        let parent = if parent.is_empty() { "/" } else { parent };
        if root.get_or_insert_with(|| parent.to_string()) != parent {
            return Err(AppError::validation(
                "Files from a device must all be in the same folder",
            ));
        }
        names.push(name.to_string());
    }
    let root = root.ok_or_else(|| AppError::validation("Pick at least one file or folder"))?;
    Ok((root, names))
}

/// Device files coming to a PC folder: the device is listed first, since the PC names depend on it.
fn look_from_device(
    devices: &DeviceService,
    browse: &BrowseService,
    request: &PlanRequest,
    policy: ConflictPolicy,
    counted: &AtomicU64,
) -> AppResult<Sides> {
    let device_id = request.sources[0]
        .device_id
        .ok_or_else(|| AppError::validation("The sources have no device"))?;
    let device = devices.require_connected(device_id)?;
    browse.require_writable(&request.destination)?;
    let target_root = request.destination.path.clone();
    let (source_root, names) = split_device_sources(&request.sources)?;
    let (mut scan, missing) = scan_device_source(
        devices.adb_runner(),
        &device.serial,
        &source_root,
        &names,
        counted,
    )?;
    let renamed = map_windows_names(&mut scan, request.mode);
    scan.files
        .retain(|f| !excluded(&f.relative, &request.exclude));
    scan.folders
        .retain(|f| !excluded(&f.relative, &request.exclude));

    let mut tops: Vec<String> = scan
        .files
        .iter()
        .map(|f| &f.relative)
        .chain(scan.folders.iter().map(|f| &f.relative))
        .filter_map(|r| r.split('/').next().map(str::to_string))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    tops.sort();
    let target = to_long_path(&target_root);
    let taken = |name: &str| target.join(name).symlink_metadata().is_ok();
    let used_name = |name: &str| {
        request
            .renames
            .iter()
            .find(|(from, _)| from == name)
            .map_or_else(|| name.to_string(), |(_, to)| to.clone())
    };
    // A resumed move no longer finds what it already moved: that is on the PC now.
    if let Some(lost) = missing.iter().find(|name| {
        !(request.rerun
            && request.mode == TransferMode::Move
            && taken(&used_name(&to_windows_name(name))))
    }) {
        return Err(AppError::new(
            codes::SOURCE_MISSING,
            format!("{lost} is not on the device any more"),
        ));
    }
    let destination_exists = tops.iter().any(|name| taken(&used_name(name)));
    let renames = keep_both(request, policy, &tops, &mut scan, taken);
    let listing = list_pc_target(browse, request, &scan);
    let delete_first = replaced_on_pc(&target_root, &tops, policy, taken)?;
    Ok(Sides {
        serial: device.serial,
        device_id,
        source_root,
        target_root,
        scan,
        renamed,
        listing,
        renames,
        destination_exists,
        delete_first,
        replaced_bytes: 0,
        way: CopyWay::default(),
    })
}

/// What the PC folder holds of the scanned files.
fn list_pc_target(
    browse: &BrowseService,
    request: &PlanRequest,
    scan: &ScanResult,
) -> DestinationListing {
    let mut listing = list_local_targets(&request.destination.path, &scan.files);
    let file_system = browse
        .get_free_space(&request.destination)
        .ok()
        .and_then(|space| space.file_system);
    listing.keeps_modified_time = file_system.is_some();
    if file_system.is_some_and(|fs| fs.to_lowercase().contains("fat")) {
        forgive_fat_times(&scan.files, &mut listing);
    }
    listing
}

/// Whether Replace removes the old folder first. On a PC drive without a Recycle Bin, such as a USB stick, it
/// would be gone for good, so there the files are replaced one by one and nothing else is touched.
fn replace_removes(destination: &LocationDto) -> bool {
    destination.kind == LocationKind::Device || has_recycle_bin(&destination.path)
}

/// What Replace moves to the Recycle Bin first. The old files stay on the drive there: nothing is freed.
fn replaced_on_pc(
    target_root: &str,
    tops: &[String],
    policy: ConflictPolicy,
    taken: impl Fn(&str) -> bool,
) -> AppResult<Vec<String>> {
    if policy != ConflictPolicy::Replace {
        return Ok(Vec::new());
    }
    let replaced: Vec<String> = tops
        .iter()
        .filter(|name| taken(name))
        .map(|name| format!("{}\\{name}", target_root.trim_end_matches(['\\', '/'])))
        .collect();
    if !replaced.is_empty() && !has_recycle_bin(target_root) {
        return Err(no_recycle_bin());
    }
    Ok(replaced)
}

/// The real folder behind links and other names for it.
fn real(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok()
}

/// Refuses a folder copied into itself and a move that would replace files by themselves. True when the
/// sources are already in the destination folder, so a copy goes next to them.
fn check_places(request: &PlanRequest) -> AppResult<bool> {
    let target = to_long_path(&request.destination.path);
    let mut beside = false;
    for source in &request.sources {
        let path = to_long_path(source.path.trim_end_matches(['\\', '/']));
        let path = if path.parent().is_none() || source.path.trim_end_matches('\\').ends_with(':') {
            to_long_path(&source.path)
        } else {
            path
        };
        let Some(original) = real(&path) else {
            continue;
        };
        if original.is_dir() && real(&target).is_some_and(|t| t.starts_with(&original)) {
            return Err(AppError::validation(
                "A folder cannot be copied into itself",
            ));
        }
        let there = real(&target.join(top_name(&source.path)));
        beside |= there.is_some_and(|there| there == original);
    }
    if beside && request.mode == TransferMode::Move {
        return Err(AppError::validation("The files are already in this folder"));
    }
    Ok(beside)
}

/// Files going from one folder or drive of the PC to another.
fn look_between_drives(
    devices: &DeviceService,
    browse: &BrowseService,
    request: &PlanRequest,
    policy: ConflictPolicy,
    counted: &AtomicU64,
) -> AppResult<Sides> {
    let mut drives = Vec::new();
    for end in std::iter::once(&request.destination).chain(&request.sources) {
        let id = end.device_id.ok_or_else(|| {
            AppError::new(
                codes::DIRECTION_NOT_SUPPORTED,
                format!("{} is not on a drive of this PC", end.path),
            )
        })?;
        drives.push(devices.require_drive(id)?);
    }
    let (target_drive, target_drive_root) = drives.remove(0);
    browse.require_writable(&request.destination)?;
    let target_root = request.destination.path.clone();
    let target = to_long_path(&target_root);
    let taken = |name: &str| target.join(name).symlink_metadata().is_ok();
    let mut source_paths: Vec<String> = request.sources.iter().map(|s| s.path.clone()).collect();
    let names: Vec<String> = source_paths.iter().map(|p| top_name(p)).collect();
    let used_name = |name: &str| {
        request
            .renames
            .iter()
            .find(|(from, _)| from == name)
            .map_or_else(|| name.to_string(), |(_, to)| to.clone())
    };
    if request.rerun && request.mode == TransferMode::Move {
        let moved = take_moved_sources(&mut source_paths);
        if let Some(lost) = moved
            .iter()
            .find(|path| !taken(&used_name(&top_name(path))))
        {
            return Err(AppError::new(
                codes::SOURCE_MISSING,
                format!("{lost} is not there any more"),
            ));
        }
    }
    let mut exclude = request.exclude.clone();
    for (_, root) in &drives {
        let top = top_name(root);
        exclude.extend(DRIVE_FOLDERS.map(|folder| format!("{top}/{folder}")));
    }
    let mut scan = scan_source(&source_paths, &exclude, false, counted)?;
    let destination_exists = names.iter().any(|name| taken(&used_name(name)));
    let renames = keep_both(request, policy, &names, &mut scan, taken);
    let listing = list_pc_target(browse, request, &scan);
    let delete_first = replaced_on_pc(&target_root, &names, policy, taken)?;

    let one_drive = drives.iter().all(|(drive, _)| drive.id == target_drive.id);
    let to = read_media(&target_drive_root);
    let workers = drives
        .iter()
        .map(|(drive, root)| pick_worker_count(read_media(root), to, drive.id == target_drive.id))
        .min()
        .unwrap_or(1);
    Ok(Sides {
        serial: target_drive.serial,
        device_id: target_drive.id,
        source_root: String::new(),
        target_root,
        scan,
        renamed: Vec::new(),
        listing,
        renames,
        destination_exists,
        delete_first,
        replaced_bytes: 0,
        way: CopyWay {
            workers,
            rename: one_drive && request.mode == TransferMode::Move,
            to_stick: matches!(to, DriveMedia::UsbStick | DriveMedia::SdCard),
        },
    })
}

/// Decides per file, checks the space, and splits the lanes.
fn finish_plan(
    browse: &BrowseService,
    request: &PlanRequest,
    direction: TransferDirection,
    policy: ConflictPolicy,
    sides: Sides,
) -> TransferPlan {
    let Sides {
        serial,
        device_id,
        source_root,
        target_root,
        scan,
        renamed,
        listing,
        renames,
        destination_exists,
        delete_first,
        replaced_bytes,
        way,
    } = sides;
    let scanned_files = scan.files.len() as u64;
    let scanned_bytes = scan.bytes();
    let mut files = Vec::with_capacity(scan.files.len());
    let mut already_there = Vec::new();
    for file in scan.files {
        let decision = if policy == ConflictPolicy::KeepBoth && request.renames.is_empty() {
            Decision::Send
        } else {
            compare_with_listing(&file, &listing, policy)
        };
        match decision {
            Decision::AlreadyThere => already_there.push(file),
            Decision::Send => files.push(file),
        }
    }

    let space = browse.get_free_space(&request.destination).ok();
    let mut skipped: Vec<FileIssue> = scan.issues;
    let mut too_large_files = Vec::new();
    if is_fat32(space.as_ref().and_then(|s| s.file_system.as_deref())) {
        too_large_files = files
            .iter()
            .filter(|f| f.size > FAT32_MAX_FILE_BYTES)
            .map(|f| f.relative.clone())
            .collect();
        if request.skip_too_large && !too_large_files.is_empty() {
            files.retain(|f| f.size <= FAT32_MAX_FILE_BYTES);
            skipped.extend(too_large_files.drain(..).map(|path| {
                FileIssue::new(
                    path,
                    FileIssueKind::TooLarge,
                    Some(codes::FILE_TOO_LARGE_FOR_TARGET),
                )
            }));
        }
    }
    let free_bytes = space
        .as_ref()
        .map(|s| s.free_bytes.saturating_sub(request.reserved_bytes));
    let (shortfall_bytes, what_fits) = match (&space, free_bytes) {
        (Some(space), Some(free)) if !way.rename => {
            let needs = space_needs(&files, &scan.folders, &listing, policy, space);
            let needed = needs.iter().filter(|n| n.can_store).map(|n| n.bytes).sum();
            match check_space(needed, replaced_bytes, free) {
                0 => (0, None),
                short => {
                    let room = (free + replaced_bytes).saturating_sub(SPACE_MARGIN_BYTES);
                    let mut fit = what_fits(&needs, room);
                    // The user leaves out names of the source, not the names Keep both gave.
                    for item in &mut fit.items {
                        item.path = source_name(&item.path, &renames);
                    }
                    (short, Some(fit))
                }
            }
        }
        _ => (0, None),
    };
    let between_drives = direction == TransferDirection::DriveToDrive;
    // Between drives the workers share one lane.
    let lanes = if between_drives { 1 } else { request.lanes };
    let lanes = split_lanes(&files, lanes, request.mode);

    TransferPlan {
        id: Uuid::now_v7(),
        made_at: Instant::now(),
        direction,
        strategy: if between_drives {
            TransferStrategy::LocalParallel
        } else {
            TransferStrategy::TarStream
        },
        mode: request.mode,
        policy,
        verify_mode: request.verify_mode,
        skip_too_large: request.skip_too_large,
        sources: request.sources.clone(),
        destination: request.destination.clone(),
        exclude: request.exclude.clone(),
        preset_id: request.preset_id,
        serial,
        device_id,
        source_root,
        target_root,
        delete_first,
        scanned_files,
        scanned_bytes,
        target_bytes: space.as_ref().map(|s| s.total_bytes),
        what_fits,
        files,
        folders: scan.folders,
        already_there,
        lanes,
        way,
        destination_exists: destination_exists
            && request.policy.is_none()
            && policy != ConflictPolicy::KeepBoth,
        replace_removes: replace_removes(&request.destination),
        free_bytes,
        shortfall_bytes,
        too_large_files,
        skipped,
        renamed,
        lanes_requested: request.lanes,
        renames,
    }
}

/// What each file and each folder that is not there yet takes on the target.
fn space_needs<'a>(
    files: &'a [PlannedFile],
    folders: &'a [PlannedFolder],
    listing: &DestinationListing,
    policy: ConflictPolicy,
    space: &FreeSpaceDto,
) -> Vec<Need<'a>> {
    let on_target = |size| size_on_target(size, space.block_bytes);
    let fat32 = is_fat32(space.file_system.as_deref());
    // Replace clears the target first, so nothing is there any more.
    let there = |path: &str| {
        listing
            .files
            .get(path)
            .filter(|_| policy == ConflictPolicy::Overwrite)
    };
    let known: HashSet<&str> = listing
        .files
        .keys()
        .filter(|_| policy != ConflictPolicy::Replace)
        .flat_map(|path| path.match_indices('/').map(|(end, _)| &path[..end]))
        .collect();
    let files = files.iter().map(|file| Need {
        path: &file.relative,
        bytes: on_target(file.size)
            .saturating_sub(there(&file.relative).map_or(0, |old| on_target(old.size))),
        is_folder: false,
        can_store: !fat32 || file.size <= FAT32_MAX_FILE_BYTES,
    });
    let folders = folders
        .iter()
        .filter(|folder| !known.contains(folder.relative.as_str()))
        .map(|folder| Need {
            path: &folder.relative,
            bytes: space.block_bytes,
            is_folder: true,
            can_store: true,
        });
    files.chain(folders).collect()
}

/// Turns the name Keep both gave back into the name at the source.
fn source_name(path: &str, renames: &[(String, String)]) -> String {
    let (top, rest) = path.split_once('/').unwrap_or((path, ""));
    match renames.iter().find(|(_, used)| used == top) {
        Some((name, _)) if rest.is_empty() => name.clone(),
        Some((name, _)) => format!("{name}/{rest}"),
        None => path.to_string(),
    }
}

/// Deletes the destination folders Replace was confirmed for.
pub(crate) fn delete_on_device(
    devices: &DeviceService,
    serial: &str,
    paths: &[String],
) -> AppResult<()> {
    for path in paths {
        let quoted = quote_for_device_shell(path)?;
        let (output, status) = devices.adb_runner().shell_status_within(
            serial,
            &format!("rm -rf {quoted}"),
            ADB_LONG_COMMAND_TIMEOUT,
        )?;
        if status != Some(0) {
            return Err(AppError::new(
                codes::DELETE_FAILED,
                format!("{path} could not be replaced: {}", output.trim()),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dtos::devices::LocationKind;
    use crate::models::transfers::ListedFile;
    use std::collections::HashMap;

    #[test]
    fn device_sources_share_one_folder() {
        let at = |path: &str| LocationDto {
            kind: LocationKind::Device,
            device_id: None,
            path: path.into(),
        };
        let (root, names) =
            split_device_sources(&[at("/storage/emulated/0/DCIM/a/"), at("/sdcard/DCIM/b.jpg")])
                .unwrap();
        assert_eq!((root.as_str(), names.len()), ("/sdcard/DCIM", 2));
        for wrong in [vec![at("/sdcard/a"), at("/sdcard/b/c")], vec![at("/")]] {
            assert_eq!(
                split_device_sources(&wrong).unwrap_err().code,
                codes::VALIDATION_FAILED
            );
        }
    }

    #[test]
    fn a_resumed_move_passes_over_originals_it_already_moved() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
        std::fs::write(path("left.bin"), b"1").unwrap();
        let mut paths = vec![path("left.bin"), path("moved.bin"), path("NoDrive/x.bin")];
        assert_eq!(take_moved_sources(&mut paths), [path("moved.bin")]);
        // A missing parent folder (a removed drive) stays in the list, so the scan reports it.
        assert_eq!(paths, [path("left.bin"), path("NoDrive/x.bin")]);
    }

    #[test]
    fn top_names_and_fat32() {
        assert_eq!(top_name("D:\\games\\Island\\"), "Island");
        assert_eq!(top_name("D:\\games\\a.bin"), "a.bin");
        assert_eq!(top_name("E:\\"), "E");
        assert!(is_fat32(Some("vfat")));
        assert!(!is_fat32(Some("exfat")));
        assert!(!is_fat32(Some("f2fs")));
        assert!(!is_fat32(None));
    }

    #[test]
    fn what_is_proposed_fits_to_the_last_block() {
        let file = |relative: &str, size| PlannedFile {
            relative: relative.into(),
            source: String::new(),
            size,
            modified: 0,
        };
        let folder = |relative: &str| PlannedFolder {
            relative: relative.into(),
            source: String::new(),
            modified: 0,
        };
        let space = FreeSpaceDto {
            total_bytes: 0,
            free_bytes: 0,
            file_system: Some("FAT32".into()),
            block_bytes: 32_768,
        };
        let mut files: Vec<PlannedFile> = (0..100)
            .map(|i| file(&format!("mods/{}/{i}.txt", i % 7), 1 + i * 997))
            .collect();
        files.push(file("mods/huge.iso", FAT32_MAX_FILE_BYTES + 1));
        let mut folders: Vec<PlannedFolder> =
            (0..7).map(|i| folder(&format!("mods/{i}"))).collect();
        folders.push(folder("mods"));
        let nothing = DestinationListing::default();
        let needs = |files: &[PlannedFile], folders: &[PlannedFolder], listing: &_, policy| {
            space_needs(files, folders, listing, policy, &space)
                .iter()
                .filter(|n| n.can_store)
                .map(|n| n.bytes)
                .sum::<u64>()
        };
        let all = needs(&files, &folders, &nothing, ConflictPolicy::Resume);
        // One byte less than everything needs.
        let free = SPACE_MARGIN_BYTES + all - 1;
        assert_eq!(check_space(all, 0, free), 1);
        let listed = space_needs(&files, &folders, &nothing, ConflictPolicy::Resume, &space);
        let fit = what_fits(&listed, free - SPACE_MARGIN_BYTES);
        let left_out: Vec<String> = fit
            .items
            .iter()
            .filter(|i| !i.fits)
            .map(|i| i.path.clone())
            .collect();
        assert_eq!(
            left_out.len(),
            2,
            "the huge file and one folder: {left_out:?}"
        );
        drop(listed);
        files.retain(|f| !excluded(&f.relative, &left_out));
        folders.retain(|f| !excluded(&f.relative, &left_out));
        let rest = needs(&files, &folders, &nothing, ConflictPolicy::Resume);
        assert_eq!(check_space(rest, 0, free), 0);

        // Overwriting needs only what the new file has beyond the old one, and no folder again.
        let old = DestinationListing {
            exists: true,
            files: HashMap::from([(
                "mods/1/1.txt".to_string(),
                ListedFile {
                    size: 1,
                    modified: 0,
                },
            )]),
            keeps_modified_time: true,
        };
        let one = [file("mods/1/1.txt", 40_000)];
        let around = [folder("mods"), folder("mods/1")];
        assert_eq!(
            needs(&one, &around, &old, ConflictPolicy::Overwrite),
            32_768
        );
        assert_eq!(
            needs(&one, &around, &nothing, ConflictPolicy::Overwrite),
            4 * 32_768
        );
    }

    #[test]
    fn keep_both_names_are_turned_back() {
        let renames = [("mods".to_string(), "mods (2)".to_string())];
        assert_eq!(source_name("mods (2)/a", &renames), "mods/a");
        assert_eq!(source_name("mods (2)", &renames), "mods");
        assert_eq!(source_name("other/a", &renames), "other/a");
    }
}
