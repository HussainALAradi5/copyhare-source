//! Which transfers may run at the same time (copyhare-docs: core/services/transfers/transfers.md,
//! decisions/product/0019-several-copies-at-once.md).

use super::transfer_service::RunHandle;
use crate::constants::transfers::SHARED_LANES;
use crate::dtos::devices::{LocationDto, LocationKind};
use crate::enums::devices::connection::DriveMedia;
use crate::enums::transfers::{TransferDirection, TransferMode};
use crate::models::transfers::TransferJob;
use crate::services::browse::{is_same, overlap, written_by};
use crate::transports::disk::{drive_root, read_media};
use std::collections::HashSet;
use std::sync::Arc;

/// A transfer that is running, and what it uses.
pub(super) struct Active {
    pub handle: Arc<RunHandle>,
    pub job: TransferJob,
    pub needs: Needs,
}

/// What a transfer uses while it runs.
#[derive(Clone, Default)]
pub(super) struct Needs {
    /// Its device, and the drive it writes to.
    pub keys: Vec<String>,
    /// Spinning disks: two copies on one make the head jump, and both crawl.
    pub spinning: HashSet<String>,
}

impl Needs {
    pub fn new(keys: Vec<String>, job: &TransferJob) -> Self {
        // A disk that only feeds a device keeps up: the cable is slower.
        let sources = job
            .sources
            .iter()
            .filter(|_| job.direction == TransferDirection::DriveToDrive);
        let spinning = std::iter::once(&job.destination)
            .chain(sources)
            .filter(|end| end.kind != LocationKind::Device)
            .filter_map(|end| drive_root(&end.path))
            .collect::<HashSet<String>>()
            .into_iter()
            .filter(|root| read_media(root) == DriveMedia::Hdd)
            .collect();
        Self { keys, spinning }
    }

    pub fn shares_key(&self, other: &Self) -> bool {
        self.keys.iter().any(|key| other.keys.contains(key))
    }
}

/// Whether `job` may start beside the running ones, with `most` of them at once on one device.
pub(super) fn may_start(job: &TransferJob, needs: &Needs, running: &[Active], most: usize) -> bool {
    let crowded = needs.keys.iter().any(|key| {
        let on_it = running.iter().filter(|a| a.needs.keys.contains(key));
        on_it.count() >= most
    });
    !crowded
        && running
            .iter()
            .all(|a| a.needs.spinning.is_disjoint(&needs.spinning) && !touch(&a.job, job))
}

/// The streams a transfer may open: all it wants alone, fewer beside others on the same device.
pub(super) fn lanes_beside(needs: &Needs, running: &[Active]) -> Option<u32> {
    running
        .iter()
        .any(|a| a.needs.shares_key(needs))
        .then_some(SHARED_LANES)
}

/// Whether both write into the same folder, or one changes what the other reads or writes.
fn touch(a: &TransferJob, b: &TransferJob) -> bool {
    let (on_a, on_b) = (Some(a.device_key.as_str()), Some(b.device_key.as_str()));
    let any = |of_a: &[LocationDto], of_b: &[LocationDto]| {
        of_a.iter()
            .any(|x| of_b.iter().any(|y| overlap(x, on_a, y, on_b)))
    };
    let (writes_a, writes_b) = (written_by(a), written_by(b));
    let moves = a.mode == TransferMode::Move || b.mode == TransferMode::Move;
    is_same(&a.destination, on_a, &b.destination, on_b)
        || any(&writes_a, &writes_b)
        || any(&writes_a, &b.sources)
        || any(&a.sources, &writes_b)
        || (moves && any(&a.sources, &b.sources))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enums::transfers::TransferStatus;
    use crate::services::browse::job_for_test;

    fn at(kind: LocationKind, path: &str) -> LocationDto {
        LocationDto {
            kind,
            device_id: None,
            path: path.into(),
        }
    }

    /// A copy to the test device "thor".
    fn copy(source: &str, folder: &str) -> TransferJob {
        let mut job = job_for_test(source, TransferStatus::Running);
        job.destination = at(LocationKind::Device, folder);
        job
    }

    fn needs(key: &str) -> Needs {
        Needs {
            keys: vec![key.into()],
            ..Needs::default()
        }
    }

    fn running(jobs: &[&TransferJob]) -> Vec<Active> {
        jobs.iter()
            .map(|job| Active {
                handle: Arc::default(),
                job: (*job).clone(),
                needs: needs(&job.device_key),
            })
            .collect()
    }

    #[test]
    fn different_folders_of_one_device_run_together_up_to_the_limit() {
        let jobs = [
            copy(r"D:\A", "/sdcard/1"),
            copy(r"D:\B", "/sdcard/2"),
            copy(r"D:\C", "/sdcard/3"),
        ];
        let next = copy(r"D:\D", "/sdcard/4");
        assert!(may_start(
            &next,
            &needs("thor"),
            &running(&[&jobs[0], &jobs[1]]),
            3
        ));
        let full = running(&[&jobs[0], &jobs[1], &jobs[2]]);
        assert!(!may_start(&next, &needs("thor"), &full, 3));
        assert!(may_start(&next, &needs("other"), &full, 3));
        let one = running(&[&jobs[0]]);
        assert!(!may_start(&next, &needs("thor"), &one, 1), "one at a time");
    }

    #[test]
    fn copies_that_touch_the_same_files_wait() {
        let first = copy(r"D:\Games\Island", "/sdcard/Library");
        let waits = |job: &TransferJob| !may_start(job, &needs("thor"), &running(&[&first]), 3);
        assert!(
            waits(&copy(r"D:\Desert", "/sdcard/library/")),
            "same folder"
        );
        assert!(waits(&copy(r"D:\mods", "/sdcard/Library/Island")), "inside");
        assert!(
            !waits(&copy(r"D:\Games\Island", "/sdcard/Backup")),
            "read twice"
        );
        let mut other = copy(r"D:\Games\Island", "/sdcard/Library");
        other.device_key = "other".into();
        assert!(!waits(&other), "same path on another device");
        let mut taken = copy(r"D:\Games", "/sdcard/Backup");
        taken.mode = TransferMode::Move;
        assert!(
            waits(&taken),
            "a move takes away what the first still reads"
        );
        let mut back = copy("", "");
        back.sources = vec![at(LocationKind::Device, "/sdcard/Library/Island")];
        back.destination = at(LocationKind::Pc, r"E:\Back");
        assert!(waits(&back), "reads what is still being written");
    }

    #[test]
    fn a_spinning_disk_gets_one_copy_at_a_time() {
        let mut first = running(&[&copy(r"D:\A", "/sdcard/1")]);
        let mut second = needs("thor");
        second.spinning.insert(r"E:\".into());
        let job = copy(r"D:\B", "/sdcard/2");
        assert!(may_start(&job, &second, &first, 3));
        first[0].needs.spinning.insert(r"E:\".into());
        assert!(!may_start(&job, &second, &first, 3));
    }

    #[test]
    fn a_copy_beside_another_opens_fewer_streams() {
        let first = running(&[&copy(r"D:\A", "/sdcard/1")]);
        assert_eq!(lanes_beside(&needs("thor"), &[]), None);
        assert_eq!(lanes_beside(&needs("other"), &first), None);
        assert_eq!(lanes_beside(&needs("thor"), &first), Some(SHARED_LANES));
    }
}
