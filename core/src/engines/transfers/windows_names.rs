//! Gives every device file a valid, unique name on the PC
//! (copyhare-docs: core/engines/transfers/planner.md#mapwindowsnames).

use super::planner::keep_both_file_name;
use super::scanner::ScanResult;
use crate::enums::transfers::{FileIssueKind, TransferMode};
use crate::errors::codes;
use crate::models::transfers::FileIssue;
use crate::utilities::common::paths::to_windows_name;
use std::collections::{HashMap, HashSet};

/// Changes the relative paths of `scan` to names Windows allows and returns one issue per changed name.
/// The same device folder always gives the same names.
///
/// Two items that would get the same name: in a copy the later one becomes `map (2).bin`. In a move both stay
/// on the device: once the first had been moved, a resumed move would no longer see the clash and would
/// write the second over the only copy of the first.
pub fn map_windows_names(scan: &mut ScanResult, mode: TransferMode) -> Vec<FileIssue> {
    scan.folders.sort_by(|a, b| a.relative.cmp(&b.relative));
    scan.files.sort_by(|a, b| a.relative.cmp(&b.relative));
    let mut issues = Vec::new();
    if mode == TransferMode::Move {
        issues.extend(leave_twins(scan));
    }
    // Device folder to PC folder; the top level maps to itself.
    let mut folders: HashMap<String, String> = HashMap::from([(String::new(), String::new())]);
    let mut used: HashSet<String> = HashSet::new();
    for folder in &mut scan.folders {
        let device = folder.relative.clone();
        folder.relative = place(&device, false, &folders, &mut used, &mut issues);
        folders.insert(device, folder.relative.clone());
    }
    for file in &mut scan.files {
        file.relative = place(&file.relative, true, &folders, &mut used, &mut issues);
    }
    scan.folders.sort_by(|a, b| a.relative.cmp(&b.relative));
    scan.files.sort_by(|a, b| a.relative.cmp(&b.relative));
    issues
}

fn split(relative: &str) -> (&str, &str) {
    relative.rsplit_once('/').unwrap_or(("", relative))
}

fn place(
    device: &str,
    is_file: bool,
    folders: &HashMap<String, String>,
    used: &mut HashSet<String>,
    issues: &mut Vec<FileIssue>,
) -> String {
    let (parent, name) = split(device);
    // A parent that was not listed (it could not be read) is mapped name by name.
    let parent = folders.get(parent).cloned().unwrap_or_else(|| {
        parent
            .split('/')
            .map(to_windows_name)
            .collect::<Vec<_>>()
            .join("/")
    });
    let join = |name: &str| {
        if parent.is_empty() {
            name.to_string()
        } else {
            format!("{parent}/{name}")
        }
    };
    let mut mapped = to_windows_name(name);
    if used.contains(&join(&mapped).to_lowercase()) {
        mapped = keep_both_file_name(&mapped, is_file, |candidate| {
            used.contains(&join(candidate).to_lowercase())
        });
    }
    let full = join(&mapped);
    used.insert(full.to_lowercase());
    if mapped != name {
        issues.push(FileIssue {
            new_name: Some(mapped),
            ..FileIssue::new(device, FileIssueKind::Renamed, None)
        });
    }
    full
}

/// Takes out every item that shares its Windows name with a neighbour, with everything below it.
fn leave_twins(scan: &mut ScanResult) -> Vec<FileIssue> {
    let mut by_name: HashMap<String, Vec<&str>> = HashMap::new();
    let all = scan
        .folders
        .iter()
        .map(|f| f.relative.as_str())
        .chain(scan.files.iter().map(|f| f.relative.as_str()));
    for path in all {
        let (parent, name) = split(path);
        by_name
            .entry(format!("{parent}/{}", to_windows_name(name).to_lowercase()))
            .or_default()
            .push(path);
    }
    let twins: HashSet<String> = by_name
        .into_values()
        .filter(|paths| paths.len() > 1)
        .flatten()
        .map(str::to_string)
        .collect();
    if twins.is_empty() {
        return Vec::new();
    }
    let stays = |path: &str| {
        path.match_indices('/')
            .map(|(at, _)| &path[..at])
            .chain([path])
            .any(|part| twins.contains(part))
    };
    scan.files.retain(|f| !stays(&f.relative));
    scan.folders.retain(|f| !stays(&f.relative));
    let mut paths: Vec<String> = twins.into_iter().collect();
    paths.sort();
    paths
        .into_iter()
        .map(|path| {
            FileIssue::new(
                path,
                FileIssueKind::OriginalNotRemoved,
                Some(codes::NAME_TAKEN),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::transfers::{PlannedFile, PlannedFolder};

    fn scan(folders: &[&str], files: &[&str]) -> ScanResult {
        ScanResult {
            folders: folders
                .iter()
                .map(|p| PlannedFolder {
                    relative: (*p).into(),
                    source: format!("/sdcard/{p}"),
                    modified: 0,
                })
                .collect(),
            files: files
                .iter()
                .map(|p| PlannedFile {
                    relative: (*p).into(),
                    source: format!("/sdcard/{p}"),
                    size: 1,
                    modified: 0,
                })
                .collect(),
            issues: Vec::new(),
        }
    }

    fn pc_name<'a>(scan: &'a ScanResult, device: &str) -> &'a str {
        let source = format!("/sdcard/{device}");
        &scan
            .files
            .iter()
            .find(|f| f.source == source)
            .unwrap()
            .relative
    }

    #[test]
    fn names_windows_refuses_are_changed_with_their_contents() {
        let mut found = scan(&["G", "G/a:b"], &["G/a:b/x.txt", "G/CON", "G/dot.", "G/ok"]);
        let issues = map_windows_names(&mut found, TransferMode::Move);
        assert_eq!(pc_name(&found, "G/a:b/x.txt"), "G/a_b/x.txt");
        assert_eq!(pc_name(&found, "G/CON"), "G/CON_");
        assert_eq!(pc_name(&found, "G/dot."), "G/dot");
        assert_eq!(pc_name(&found, "G/ok"), "G/ok");
        assert_eq!(issues.len(), 3);
        assert_eq!(issues[0].path, "G/a:b");
        assert_eq!(issues[0].new_name.as_deref(), Some("a_b"));
    }

    #[test]
    fn twins_get_a_number_in_a_copy() {
        let mut found = scan(
            &["G", "g"],
            &["G/Map.bin", "G/map.bin", "G/map (2).bin", "g/z"],
        );
        map_windows_names(&mut found, TransferMode::Copy);
        assert_eq!(pc_name(&found, "G/Map.bin"), "G/Map.bin");
        assert_eq!(pc_name(&found, "G/map (2).bin"), "G/map (2).bin");
        assert_eq!(pc_name(&found, "G/map.bin"), "G/map (3).bin");
        assert_eq!(pc_name(&found, "g/z"), "g (2)/z");
    }

    #[test]
    fn twins_stay_on_the_device_in_a_move() {
        let mut found = scan(
            &["G", "G/CON", "G/other"],
            &["G/CON/in.txt", "G/CON_", "G/other/fine"],
        );
        let issues = map_windows_names(&mut found, TransferMode::Move);
        let left: Vec<&str> = found.files.iter().map(|f| f.relative.as_str()).collect();
        assert_eq!(left, ["G/other/fine"]);
        assert_eq!(found.folders.len(), 2);
        let paths: Vec<&str> = issues.iter().map(|i| i.path.as_str()).collect();
        assert_eq!(paths, ["G/CON", "G/CON_"]);
        assert_eq!(issues[0].code.as_deref(), Some(codes::NAME_TAKEN));
    }
}
