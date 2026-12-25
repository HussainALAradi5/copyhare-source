//! How long a copy will take, from earlier ones (copyhare-docs: core/engines/transfers/time-estimate.md).

use crate::constants::transfers::ESTIMATE_ALIKE;

/// What an earlier copy to or from the same place sent, and in what time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PastCopy {
    pub bytes: u64,
    pub files: u64,
    pub millis: u64,
}

/// Seconds for `bytes` in `files`, at the speed of the past copy whose files were most alike in size: many
/// small files take much longer than one big file. Without one that is alike enough there is no answer. Of equally good ones, the first in `past` counts.
pub fn estimate_seconds(bytes: u64, files: u64, past: &[PastCopy]) -> Option<u64> {
    if bytes == 0 || files == 0 {
        return None;
    }
    let size = |bytes: u64, files: u64| (bytes as f64 / files as f64).ln();
    let wanted = size(bytes, files);
    let alike = past
        .iter()
        .filter(|copy| copy.bytes > 0 && copy.files > 0 && copy.millis > 0)
        .map(|copy| ((size(copy.bytes, copy.files) - wanted).abs(), copy))
        .filter(|(off, _)| *off <= ESTIMATE_ALIKE.ln())
        .min_by(|a, b| a.0.total_cmp(&b.0))?
        .1;
    let seconds = bytes as f64 * alike.millis as f64 / alike.bytes as f64 / 1000.0;
    Some((seconds.ceil() as u64).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1_000_000;

    fn copy(bytes: u64, files: u64, seconds: u64) -> PastCopy {
        PastCopy {
            bytes,
            files,
            millis: seconds * 1000,
        }
    }

    #[test]
    fn takes_the_speed_of_the_copy_most_alike() {
        let past = [copy(3_000 * MB, 3, 100), copy(100 * MB, 10_000, 50)];
        assert_eq!(estimate_seconds(6_000 * MB, 5, &past), Some(200));
        assert_eq!(estimate_seconds(200 * MB, 20_000, &past), Some(100));
    }

    #[test]
    fn the_newest_of_equal_ones_counts() {
        let past = [copy(100 * MB, 10, 10), copy(100 * MB, 10, 20)];
        assert_eq!(estimate_seconds(100 * MB, 10, &past), Some(10));
    }

    #[test]
    fn says_nothing_when_it_cannot_know() {
        assert_eq!(estimate_seconds(MB, 1, &[]), None);
        // Tiny files say nothing about big ones.
        assert_eq!(
            estimate_seconds(600 * MB, 3_000, &[copy(67 * MB, 9_000, 13)]),
            None
        );
        assert_eq!(estimate_seconds(0, 3, &[copy(MB, 1, 1)]), None);
        assert_eq!(
            estimate_seconds(MB, 1, &[copy(0, 5, 1), copy(MB, 1, 0)]),
            None
        );
    }
}
