//! Items an unfinished transfer reads or writes are not renamed or deleted
//! (copyhare-docs: core/services/browse/browse.md).

use super::browse_rules::{device_join, normalize_device_path};
use crate::dtos::devices::{LocationDto, LocationKind};
use crate::models::transfers::TransferJob;
use crate::services::transfers::top_name;
use crate::utilities::common::paths::to_windows_name;

/// Whether `location` is, holds, or lies inside a source of `job` or a folder it writes.
/// `serial` is the device `location` is on.
pub(super) fn is_used_by(job: &TransferJob, location: &LocationDto, serial: Option<&str>) -> bool {
    let key = Some(job.device_key.as_str());
    job.sources
        .iter()
        .chain(&written_by(job))
        .any(|place| overlap(location, serial, place, key))
}

/// The items `job` writes: its sources' names in the destination.
pub(crate) fn written_by(job: &TransferJob) -> Vec<LocationDto> {
    let on_device = job.destination.kind == LocationKind::Device;
    let names = job.sources.iter().map(|source| {
        let name = top_name(&source.path);
        let name = if on_device {
            name
        } else {
            to_windows_name(&name)
        };
        let renamed = job.renames.iter().find(|(from, _)| *from == name);
        renamed.map_or(name, |(_, to)| to.clone())
    });
    let folder = job.destination.path.replace('\\', "/");
    names
        .map(|name| LocationDto {
            path: device_join(&folder, &name),
            ..job.destination.clone()
        })
        .collect()
}

/// Whether one of two places is or holds the other. Paths on devices only compare on the same device.
pub(crate) fn overlap(
    a: &LocationDto,
    a_serial: Option<&str>,
    b: &LocationDto,
    b_serial: Option<&str>,
) -> bool {
    let holds = |outer: &str, inner: &str| {
        inner
            .strip_prefix(outer)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    let (x, y) = (comparable(a.kind, &a.path), comparable(b.kind, &b.path));
    same_side(a, a_serial, b, b_serial) && (holds(&x, &y) || holds(&y, &x))
}

pub(crate) fn is_same(
    a: &LocationDto,
    a_serial: Option<&str>,
    b: &LocationDto,
    b_serial: Option<&str>,
) -> bool {
    same_side(a, a_serial, b, b_serial)
        && comparable(a.kind, &a.path) == comparable(b.kind, &b.path)
}

fn same_side(
    a: &LocationDto,
    a_serial: Option<&str>,
    b: &LocationDto,
    b_serial: Option<&str>,
) -> bool {
    match (
        a.kind == LocationKind::Device,
        b.kind == LocationKind::Device,
    ) {
        (true, true) => a_serial == b_serial,
        (false, false) => true,
        _ => false,
    }
}

/// One spelling per item: Windows and Android's shared storage both ignore case.
fn comparable(kind: LocationKind, path: &str) -> String {
    let path = match kind {
        LocationKind::Device => normalize_device_path(path),
        _ => path.replace('\\', "/").trim_end_matches('/').to_string(),
    };
    path.to_lowercase()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::enums::transfers::{
        ConflictPolicy, TransferDirection, TransferMode, TransferStatus, TransferStrategy,
        VerifyMode,
    };
    use crate::models::common::BaseEntity;
    use crate::models::transfers::TransferCounters;
    use uuid::Uuid;

    fn at(kind: LocationKind, path: &str) -> LocationDto {
        LocationDto {
            kind,
            device_id: None,
            path: path.into(),
        }
    }

    /// `source` on the PC going to `/sdcard/Library` on the device "thor".
    pub fn job(source: &str, status: TransferStatus) -> TransferJob {
        TransferJob {
            base: BaseEntity::default(),
            direction: TransferDirection::PcToDevice,
            strategy: TransferStrategy::TarStream,
            mode: TransferMode::Copy,
            sources: vec![at(LocationKind::Pc, source)],
            destination: LocationDto {
                kind: LocationKind::Device,
                device_id: Some(Uuid::now_v7()),
                path: "/storage/emulated/0/Library/".into(),
            },
            device_key: "thor".into(),
            request_key: source.into(),
            exclude: vec![],
            renames: vec![],
            policy: ConflictPolicy::Resume,
            verify_mode: VerifyMode::Size,
            lanes: 3,
            skip_too_large: false,
            status,
            error_code: None,
            counters: TransferCounters::default(),
            report: None,
            started_at: None,
            finished_at: None,
            preset_id: None,
            speed: Default::default(),
            device_name: None,
        }
    }

    #[test]
    fn protects_the_source_with_its_parents_and_contents() {
        let job = job(r"D:\Games\Island", TransferStatus::Running);
        let used = |path: &str| is_used_by(&job, &at(LocationKind::Pc, path), None);
        assert!(used(r"D:\Games\Island"));
        assert!(used(r"d:\games\island\"));
        assert!(used(r"D:\Games\Island\game\a.bin"));
        assert!(used(r"D:\Games"));
        assert!(!used(r"D:\Games\Island 2"));
        assert!(!used(r"D:\Games\Desert"));
        assert!(is_used_by(
            &job,
            &at(LocationKind::Drive, r"D:\Games\Island"),
            None
        ));
    }

    #[test]
    fn protects_both_ends_of_a_copy_from_a_device() {
        let mut job = job("", TransferStatus::Running);
        job.sources = vec![at(LocationKind::Device, "/sdcard/DCIM/CON")];
        job.destination = at(LocationKind::Pc, r"D:\Photos");
        let device = |path: &str| is_used_by(&job, &at(LocationKind::Device, path), Some("thor"));
        let pc = |path: &str| is_used_by(&job, &at(LocationKind::Pc, path), None);
        assert!(device("/sdcard/DCIM"));
        assert!(!device("/sdcard/Library"));
        assert!(pc(r"D:\Photos\CON_"));
        assert!(!pc(r"D:\Photos\Other"));
    }

    #[test]
    fn protects_the_folder_written_on_that_device_only() {
        let mut job = job(r"D:\Games\Island", TransferStatus::Running);
        let used = |job: &TransferJob, path: &str, serial: &str| {
            is_used_by(job, &at(LocationKind::Device, path), Some(serial))
        };
        assert!(used(&job, "/sdcard/Library/Island", "thor"));
        assert!(used(&job, "/sdcard/library/island/game", "thor"));
        assert!(used(&job, "/sdcard/Library", "thor"));
        assert!(!used(&job, "/sdcard/Library/Desert", "thor"));
        assert!(!used(&job, "/sdcard/Library/Island", "other"));

        job.renames = vec![("Island".into(), "Island (2)".into())];
        assert!(used(&job, "/sdcard/Library/Island (2)", "thor"));
        assert!(!used(&job, "/sdcard/Library/Island", "thor"));
    }
}
