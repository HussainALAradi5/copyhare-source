//! Compares the scan with the destination, checks space and targets, splits lanes
//! (copyhare-docs: core/engines/transfers/planner.md). Pure: the service does the I/O.

use crate::constants::transfers::{
    MOVE_BATCH_BYTES, MOVE_BATCH_FILES, PER_FILE_COST_BYTES, SINGLE_LANE_FILE_THRESHOLD,
    SPACE_MARGIN_BYTES,
};
use crate::dtos::devices::{LocationDto, LocationKind};
use crate::enums::transfers::{ConflictPolicy, TransferDirection, TransferMode};
use crate::errors::{AppError, AppResult, codes};
use crate::models::transfers::{DestinationListing, Lane, PlannedFile};
use std::collections::HashSet;

/// PC to device, one device to a PC folder, or between folders and drives of the PC; a move cannot use Skip.
pub fn check_target(
    sources: &[LocationDto],
    destination: &LocationDto,
    mode: TransferMode,
    policy: ConflictPolicy,
) -> AppResult<TransferDirection> {
    if sources.is_empty() {
        return Err(AppError::validation(
            "Pick at least one file or folder to send",
        ));
    }
    if sources.iter().any(|s| s.path.trim().is_empty()) || destination.path.trim().is_empty() {
        return Err(AppError::validation("A path is empty"));
    }
    let mut names = HashSet::new();
    if !sources
        .iter()
        .all(|s| names.insert(last_part(&s.path).to_lowercase()))
    {
        return Err(AppError::validation(
            "Two of the chosen items have the same name: one would replace the other",
        ));
    }
    let from_pc = sources
        .iter()
        .all(|s| matches!(s.kind, LocationKind::Pc | LocationKind::Drive));
    let from_device = sources
        .iter()
        .all(|s| s.kind == LocationKind::Device && s.device_id == sources[0].device_id);
    let direction = match destination.kind {
        LocationKind::Device if from_pc => TransferDirection::PcToDevice,
        LocationKind::Pc | LocationKind::Drive if from_device => TransferDirection::DeviceToPc,
        LocationKind::Pc | LocationKind::Drive if from_pc => TransferDirection::DriveToDrive,
        _ => {
            return Err(AppError::new(
                codes::DIRECTION_NOT_SUPPORTED,
                "CopyHare copies between the PC and one device, or between drives of the PC",
            ));
        }
    };
    if direction != TransferDirection::DriveToDrive
        && destination.device_id.or(sources[0].device_id).is_none()
    {
        return Err(AppError::validation("No device is given"));
    }
    if mode == TransferMode::Move && policy == ConflictPolicy::Skip {
        return Err(AppError::validation(
            "A move cannot skip files that differ: their originals would stay in two places",
        ));
    }
    Ok(direction)
}

fn last_part(path: &str) -> &str {
    path.trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(path)
}

/// Send, or already there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Send,
    AlreadyThere,
}

/// Decides one file against what the destination holds.
pub fn compare_with_listing(
    file: &PlannedFile,
    listing: &DestinationListing,
    policy: ConflictPolicy,
) -> Decision {
    let Some(there) = listing.files.get(&file.relative) else {
        return Decision::Send;
    };
    match policy {
        ConflictPolicy::Overwrite | ConflictPolicy::Replace | ConflictPolicy::KeepBoth => {
            Decision::Send
        }
        ConflictPolicy::Skip => Decision::AlreadyThere,
        ConflictPolicy::Resume => {
            let time_differs =
                listing.keeps_modified_time && (there.modified - file.modified).abs() > 2;
            if there.size != file.size || time_differs {
                Decision::Send
            } else {
                Decision::AlreadyThere
            }
        }
    }
}

/// FAT drives keep times in steps of 2 s and as local time, so all of them are an hour off after a clock
/// change. Such a time counts as the file's own.
pub fn forgive_fat_times(files: &[PlannedFile], listing: &mut DestinationListing) {
    for file in files {
        if let Some(there) = listing.files.get_mut(&file.relative)
            && ((there.modified - file.modified).abs() - 3600).abs() <= 2
        {
            there.modified = file.modified;
        }
    }
}

/// Bytes missing on the target: what the files need there, plus the margin, minus what will be replaced. 0 when
/// it fits.
pub fn check_space(needed_bytes: u64, replaced_bytes: u64, free_bytes: u64) -> u64 {
    let needed = needed_bytes + SPACE_MARGIN_BYTES;
    needed.saturating_sub(free_bytes + replaced_bytes)
}

/// Splits sorted files into contiguous lanes of similar cost (bytes plus a per-file cost). In a move,
/// marks batch ends every `MOVE_BATCH_FILES` files or `MOVE_BATCH_BYTES` bytes.
pub fn split_lanes(files: &[PlannedFile], requested: u32, mode: TransferMode) -> Vec<Lane> {
    if files.is_empty() {
        return Vec::new();
    }
    let lanes = if files.len() < SINGLE_LANE_FILE_THRESHOLD {
        1
    } else {
        (requested.max(1) as usize).min(files.len())
    };
    let cost = |f: &PlannedFile| f.size + PER_FILE_COST_BYTES;
    let mut remaining: u64 = files.iter().map(cost).sum();
    let mut result = Vec::with_capacity(lanes);
    let mut current = Vec::new();
    let mut current_cost = 0u64;
    for (i, file) in files.iter().enumerate() {
        let lanes_left = (lanes - result.len()) as u64;
        current.push(file.clone());
        current_cost += cost(file);
        let files_left = files.len() - i - 1;
        let target = remaining / lanes_left;
        let must_leave = lanes - result.len() - 1;
        if lanes_left > 1
            && (current_cost >= target || files_left == must_leave)
            && files_left >= must_leave
        {
            remaining -= current_cost;
            result.push(std::mem::take(&mut current));
            current_cost = 0;
        }
    }
    if !current.is_empty() {
        result.push(current);
    }
    result
        .into_iter()
        .enumerate()
        .map(|(index, files)| {
            let batch_ends = if mode == TransferMode::Move {
                batch_ends(&files)
            } else {
                vec![files.len()]
            };
            Lane {
                index,
                files,
                batch_ends,
            }
        })
        .collect()
}

/// Exclusive end positions of each move batch; the last one is the lane's end.
pub fn batch_ends(files: &[PlannedFile]) -> Vec<usize> {
    let mut ends = Vec::new();
    let (mut count, mut bytes) = (0usize, 0u64);
    for (i, file) in files.iter().enumerate() {
        if count > 0 && bytes + file.size > MOVE_BATCH_BYTES {
            ends.push(i);
            count = 0;
            bytes = 0;
        }
        count += 1;
        bytes += file.size;
        if count >= MOVE_BATCH_FILES {
            ends.push(i + 1);
            count = 0;
            bytes = 0;
        }
    }
    if ends.last() != Some(&files.len()) {
        ends.push(files.len());
    }
    ends
}

/// The first free `name (2)`, `name (3)`, … among `taken`.
pub fn keep_both_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    (2..)
        .map(|n| format!("{name} ({n})"))
        .find(|candidate| !taken(candidate))
        .unwrap_or_else(|| name.to_string())
}

/// As `keep_both_name`, but a file keeps its ending: `photo (2).jpg`.
pub fn keep_both_file_name(name: &str, is_file: bool, taken: impl Fn(&str) -> bool) -> String {
    match name.rsplit_once('.') {
        Some((stem, ending)) if is_file && !stem.is_empty() => {
            let with_ending = |numbered: &str| format!("{numbered}.{ending}");
            with_ending(&keep_both_name(stem, |c| taken(&with_ending(c))))
        }
        _ => keep_both_name(name, taken),
    }
}

/// Replaces the leading folder name of a relative path.
pub fn rename_top(relative: &str, from: &str, to: &str) -> String {
    match relative.strip_prefix(from) {
        Some("") => to.to_string(),
        Some(rest) if rest.starts_with('/') => format!("{to}{rest}"),
        _ => relative.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::transfers::ListedFile;
    use std::collections::HashMap;
    use uuid::Uuid;

    fn file(relative: &str, size: u64) -> PlannedFile {
        PlannedFile {
            relative: relative.into(),
            source: format!("D:\\{relative}"),
            size,
            modified: 1_000,
        }
    }

    fn listing(entries: &[(&str, u64, i64)], keeps_time: bool) -> DestinationListing {
        DestinationListing {
            exists: true,
            files: entries
                .iter()
                .map(|(p, size, modified)| {
                    (
                        p.to_string(),
                        ListedFile {
                            size: *size,
                            modified: *modified,
                        },
                    )
                })
                .collect(),
            keeps_modified_time: keeps_time,
        }
    }

    #[test]
    fn resume_sends_only_missing_or_different_files() {
        let there = listing(
            &[("G/a", 10, 1_000), ("G/b", 9, 1_000), ("G/c", 10, 5_000)],
            true,
        );
        assert_eq!(
            compare_with_listing(&file("G/a", 10), &there, ConflictPolicy::Resume),
            Decision::AlreadyThere
        );
        assert_eq!(
            compare_with_listing(&file("G/b", 10), &there, ConflictPolicy::Resume),
            Decision::Send
        );
        assert_eq!(
            compare_with_listing(&file("G/c", 10), &there, ConflictPolicy::Resume),
            Decision::Send
        );
        assert_eq!(
            compare_with_listing(&file("G/new", 1), &there, ConflictPolicy::Resume),
            Decision::Send
        );
        let no_times = listing(&[("G/c", 10, 5_000)], false);
        assert_eq!(
            compare_with_listing(&file("G/c", 10), &no_times, ConflictPolicy::Resume),
            Decision::AlreadyThere
        );
        assert_eq!(
            compare_with_listing(&file("G/b", 10), &there, ConflictPolicy::Skip),
            Decision::AlreadyThere
        );
        assert_eq!(
            compare_with_listing(&file("G/a", 10), &there, ConflictPolicy::Overwrite),
            Decision::Send
        );
    }

    #[test]
    fn fat_times_an_hour_off_count_as_the_same() {
        let file = |name: &str| PlannedFile {
            relative: name.into(),
            source: name.into(),
            size: 5,
            modified: 1_700_000_001,
        };
        let there = |modified| ListedFile { size: 5, modified };
        let files = [file("hour"), file("steps"), file("newer")];
        let mut listing = DestinationListing {
            exists: true,
            keeps_modified_time: true,
            files: HashMap::from([
                ("hour".into(), there(1_700_003_602)),
                ("steps".into(), there(1_700_000_002)),
                ("newer".into(), there(1_700_000_500)),
            ]),
        };
        forgive_fat_times(&files, &mut listing);
        let decide = |f| compare_with_listing(f, &listing, ConflictPolicy::Resume);
        assert_eq!(decide(&files[0]), Decision::AlreadyThere);
        assert_eq!(decide(&files[1]), Decision::AlreadyThere);
        assert_eq!(decide(&files[2]), Decision::Send);
    }

    #[test]
    fn between_the_pc_and_one_device_and_no_skip_in_a_move() {
        let pc = LocationDto {
            kind: LocationKind::Pc,
            device_id: None,
            path: "D:\\G".into(),
        };
        let device = LocationDto {
            kind: LocationKind::Device,
            device_id: Some(Uuid::now_v7()),
            path: "/sdcard".into(),
        };
        assert!(
            check_target(
                std::slice::from_ref(&pc),
                &device,
                TransferMode::Copy,
                ConflictPolicy::Skip
            )
            .is_ok()
        );
        assert_eq!(
            check_target(
                std::slice::from_ref(&device),
                &device,
                TransferMode::Copy,
                ConflictPolicy::Resume
            )
            .unwrap_err()
            .code,
            codes::DIRECTION_NOT_SUPPORTED
        );
        assert_eq!(
            check_target(
                std::slice::from_ref(&device),
                &pc,
                TransferMode::Move,
                ConflictPolicy::Resume
            )
            .unwrap(),
            TransferDirection::DeviceToPc
        );
        let other = LocationDto {
            device_id: Some(Uuid::now_v7()),
            path: "/sdcard/other".into(),
            ..device.clone()
        };
        assert_eq!(
            check_target(
                &[device.clone(), other],
                &pc,
                TransferMode::Copy,
                ConflictPolicy::Resume
            )
            .unwrap_err()
            .code,
            codes::DIRECTION_NOT_SUPPORTED
        );
        let drive = LocationDto {
            kind: LocationKind::Drive,
            device_id: Some(Uuid::now_v7()),
            path: "E:\\".into(),
        };
        for (from, to, direction) in [
            (&pc, &drive, TransferDirection::DriveToDrive),
            (&pc, &pc, TransferDirection::DriveToDrive),
            (&device, &drive, TransferDirection::DeviceToPc),
        ] {
            let found = check_target(
                std::slice::from_ref(from),
                to,
                TransferMode::Copy,
                ConflictPolicy::Resume,
            );
            assert_eq!(found.unwrap(), direction);
        }
        let same_name = LocationDto {
            path: "C:\\other\\g\\".into(),
            ..pc.clone()
        };
        assert_eq!(
            check_target(
                &[pc.clone(), same_name],
                &drive,
                TransferMode::Move,
                ConflictPolicy::Resume
            )
            .unwrap_err()
            .code,
            codes::VALIDATION_FAILED
        );
        assert_eq!(
            check_target(&[pc], &device, TransferMode::Move, ConflictPolicy::Skip)
                .unwrap_err()
                .code,
            codes::VALIDATION_FAILED
        );
    }

    #[test]
    fn lanes_are_balanced_contiguous_and_never_empty() {
        let files: Vec<PlannedFile> = (0..3_000)
            .map(|i| file(&format!("G/{i:05}"), (i % 7) * 50_000))
            .collect();
        let lanes = split_lanes(&files, 3, TransferMode::Copy);
        assert_eq!(lanes.len(), 3);
        assert_eq!(lanes.iter().map(|l| l.files.len()).sum::<usize>(), 3_000);
        let costs: Vec<u64> = lanes
            .iter()
            .map(|l| l.bytes() + l.files.len() as u64 * PER_FILE_COST_BYTES)
            .collect();
        let (min, max) = (*costs.iter().min().unwrap(), *costs.iter().max().unwrap());
        assert!(max - min < max / 10, "costs {costs:?}");
        assert_eq!(
            lanes[0].files.last().unwrap().relative,
            "G/00999".replace("00999", &lanes[0].files.last().unwrap().relative[2..])
        );
        assert_eq!(
            split_lanes(&files[..10], 3, TransferMode::Copy).len(),
            1,
            "few files use one lane"
        );
        let two = split_lanes(&files[..2_000], 8, TransferMode::Copy);
        assert!(two.iter().all(|l| !l.files.is_empty()));
    }

    #[test]
    fn move_batches_end_by_count_or_bytes() {
        let small: Vec<PlannedFile> = (0..4_500).map(|i| file(&format!("G/{i}"), 10)).collect();
        assert_eq!(batch_ends(&small), vec![2_000, 4_000, 4_500]);
        let big = vec![
            file("G/a", 700 << 20),
            file("G/b", 700 << 20),
            file("G/c", 2 << 30),
            file("G/d", 1),
        ];
        assert_eq!(batch_ends(&big), vec![1, 2, 3, 4]);
        let lanes = split_lanes(&small, 1, TransferMode::Move);
        assert_eq!(lanes[0].batch_ends, vec![2_000, 4_000, 4_500]);
    }

    #[test]
    fn space_counts_the_margin_and_replaced_bytes() {
        assert_eq!(check_space(100, 0, SPACE_MARGIN_BYTES + 100), 0);
        assert_eq!(check_space(100, 0, SPACE_MARGIN_BYTES), 100);
        assert_eq!(check_space(100, 60, SPACE_MARGIN_BYTES), 40);
    }

    #[test]
    fn names_for_keep_both_and_renamed_tops() {
        let taken = ["Game (2)".to_string()];
        assert_eq!(
            keep_both_name("Game", |n| taken.contains(&n.to_string())),
            "Game (3)"
        );
        assert_eq!(rename_top("Game/a/b", "Game", "Game (3)"), "Game (3)/a/b");
        assert_eq!(rename_top("Gamer/a", "Game", "X"), "Gamer/a");
    }
}
