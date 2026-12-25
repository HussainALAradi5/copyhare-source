//! The time left while a copy runs (copyhare-docs: core/engines/transfers/time-estimate.md#timeleft).

use super::time_estimate::PastCopy;
use crate::constants::transfers::{
    ESTIMATE_ALIKE, TIME_LEFT_KNOWN_AFTER, TIME_LEFT_STEP, TIME_LEFT_UNKNOWN_SHARE,
};
use std::time::Instant;

/// Where the costs begin when nothing is known; the copy corrects them within seconds.
const FIRST_FILE_SECONDS: f64 = 0.01;
const FIRST_BYTE_SECONDS: f64 = 1.0 / 30e6;
/// How strongly one second, and one earlier copy, corrects the costs.
const RUN_PULL: f64 = 0.2;
const PAST_PULL: f64 = 0.3;
const PAST_ROUNDS: usize = 20;
/// One odd second, such as a pause of the drive, may not turn everything around.
const MOST_OFF: f64 = 5.0;

/// What one file and one byte cost, in seconds.
#[derive(Debug, Clone, Copy)]
struct Cost {
    seconds: f64,
    /// How long it was the bigger part of the time.
    seen: f64,
}

impl Cost {
    fn known(&self) -> bool {
        self.seen >= TIME_LEFT_KNOWN_AFTER.as_secs_f64()
    }

    fn correct(&mut self, off: f64, share: f64, pull: f64, seconds: f64) {
        self.seconds *= off.powf(pull * share);
        if share >= 0.5 {
            self.seen += seconds;
        }
    }
}

#[derive(Debug)]
struct Costs {
    file: Cost,
    byte: Cost,
}

impl Costs {
    fn from_past(past: &[PastCopy]) -> Self {
        let first = |seconds| Cost { seconds, seen: 0.0 };
        let mut costs = Self {
            file: first(FIRST_FILE_SECONDS),
            byte: first(FIRST_BYTE_SECONDS),
        };
        for round in 0..PAST_ROUNDS {
            if round + 1 == PAST_ROUNDS {
                // What was the bigger part shows only once the costs fit.
                (costs.file.seen, costs.byte.seen) = (0.0, 0.0);
            }
            // The newest comes first in `past` and has the last word.
            for copy in past.iter().rev() {
                let seconds = copy.millis as f64 / 1000.0;
                costs.learn(copy.files as f64, copy.bytes as f64, seconds, PAST_PULL);
            }
        }
        costs
    }

    fn learn(&mut self, files: f64, bytes: f64, seconds: f64, pull: f64) {
        let for_files = files * self.file.seconds;
        let expected = for_files + bytes * self.byte.seconds;
        if expected <= 0.0 || seconds <= 0.0 {
            return;
        }
        let off = (seconds / expected).clamp(1.0 / MOST_OFF, MOST_OFF);
        let share = for_files / expected;
        self.file.correct(off, share, pull, seconds);
        self.byte.correct(off, 1.0 - share, pull, seconds);
    }
}

pub struct TimeLeft {
    files: u64,
    bytes: u64,
    sent_files: u64,
    sent_bytes: u64,
    /// What arrived since `since` and has not taught anything yet.
    new_files: u64,
    new_bytes: u64,
    since: Instant,
    costs: Costs,
}

impl TimeLeft {
    pub fn new(files: u64, bytes: u64, past: &[PastCopy], started: Instant) -> Self {
        Self {
            files,
            bytes,
            sent_files: 0,
            sent_bytes: 0,
            new_files: 0,
            new_bytes: 0,
            since: started,
            costs: Costs::from_past(past),
        }
    }

    /// Adds what arrived since the last call; whole seconds left, or nothing while it cannot be known.
    pub fn add(&mut self, files: u64, bytes: u64, at: Instant) -> Option<u64> {
        self.sent_files += files;
        self.sent_bytes += bytes;
        self.new_files += files;
        self.new_bytes += bytes;
        let passed = at.duration_since(self.since);
        if passed >= TIME_LEFT_STEP && (self.new_files > 0 || self.new_bytes > 0) {
            let (files, bytes) = (self.new_files as f64, self.new_bytes as f64);
            self.costs
                .learn(files, bytes, passed.as_secs_f64(), RUN_PULL);
            (self.new_files, self.new_bytes, self.since) = (0, 0, at);
        }
        self.seconds_left()
    }

    fn seconds_left(&self) -> Option<u64> {
        let files = self.files.saturating_sub(self.sent_files);
        let bytes = self.bytes.saturating_sub(self.sent_bytes);
        let for_files = files as f64 * self.costs.file.seconds;
        let for_bytes = bytes as f64 * self.costs.byte.seconds;
        let all = for_files + for_bytes;
        let unknown = |cost: &Cost, part: f64| if cost.known() { 0.0 } else { part };
        let unsure = unknown(&self.costs.file, for_files) + unknown(&self.costs.byte, for_bytes);
        if unsure > all * TIME_LEFT_UNKNOWN_SHARE && !self.goes_on_alike(files, bytes) {
            return None;
        }
        Some(all.ceil() as u64)
    }

    /// The files left are like those that arrived, so together the costs are right for them.
    fn goes_on_alike(&self, files: u64, bytes: u64) -> bool {
        if self.costs.file.seen + self.costs.byte.seen < TIME_LEFT_KNOWN_AFTER.as_secs_f64() {
            return false;
        }
        let size = |bytes: u64, files: u64| bytes.max(1) as f64 / files.max(1) as f64;
        let times = size(bytes, files) / size(self.sent_bytes, self.sent_files);
        (1.0 / ESTIMATE_ALIKE..=ESTIMATE_ALIKE).contains(&times)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const KB: u64 = 1_000;
    const MB: u64 = 1_000_000;

    /// Copies `parts` (files, bytes of each, seconds for all of them) one after the other, ten looks a
    /// second. Returns what was said and what was really left.
    fn run(parts: &[(u64, u64, u64)], past: &[PastCopy]) -> Vec<(f64, Option<u64>)> {
        let files = parts.iter().map(|p| p.0).sum();
        let bytes = parts.iter().map(|p| p.0 * p.1).sum();
        let whole: u64 = parts.iter().map(|p| p.2).sum();
        let start = Instant::now();
        let mut left = TimeLeft::new(files, bytes, past, start);
        let (mut said, mut before) = (Vec::new(), 0);
        for (count, size, seconds) in parts {
            let (mut sent_files, mut sent_bytes) = (0, 0);
            for look in 1..=seconds * 10 {
                let all_bytes = count * size * look / (seconds * 10);
                let all_files = all_bytes / size;
                let ms = before * 1000 + look * 100;
                let at = start + Duration::from_millis(ms);
                let answer = left.add(all_files - sent_files, all_bytes - sent_bytes, at);
                (sent_files, sent_bytes) = (all_files, all_bytes);
                said.push((whole as f64 - ms as f64 / 1000.0, answer));
            }
            before += seconds;
        }
        said
    }

    fn at_most_off(said: &[(f64, Option<u64>)], times: f64) {
        for (really, answer) in said {
            let answer = answer.unwrap_or_else(|| panic!("nothing said with {really} s left"));
            let most = really * times + 2.0;
            let least = really / times - 2.0;
            assert!(
                (least..=most).contains(&(answer as f64)),
                "{answer} s, really {really}"
            );
        }
    }

    /// The measured copy to a stick: 400 small files in 24 s, then 37 big ones in 36 s.
    const STICK: [(u64, u64, u64); 2] = [(400, 30 * KB, 24), (37, 15 * MB, 36)];

    fn past(bytes: u64, files: u64, seconds: u64) -> PastCopy {
        PastCopy {
            bytes,
            files,
            millis: seconds * 1000,
        }
    }

    #[test]
    fn small_files_first_do_not_make_the_big_ones_look_slow() {
        let said = run(&STICK, &[past(400 * MB, 1, 27)]);
        at_most_off(&said[60..], 1.5);
    }

    #[test]
    fn says_nothing_about_big_files_before_it_has_seen_one() {
        let said = run(&STICK, &[]);
        assert!(said[..230].iter().all(|(_, answer)| answer.is_none()));
        at_most_off(&said[340..], 1.5);
    }

    #[test]
    fn files_of_one_kind_need_no_earlier_copy() {
        for parts in [
            (2_000, 32 * KB, 30),
            (1, 4_700 * MB, 300),
            (300, 300 * KB, 20),
        ] {
            at_most_off(&run(&[parts], &[])[100..], 1.3);
        }
    }

    #[test]
    fn follows_a_drive_that_gets_slower() {
        let said = run(&[(50, 20 * MB, 20), (50, 20 * MB, 80)], &[]);
        at_most_off(&said[350..], 1.3);
    }

    #[test]
    fn earlier_copies_teach_both_costs() {
        let costs = Costs::from_past(&[
            past(300 * MB, 10_100, 60),
            past(1_000 * MB, 1, 50),
            past(20 * MB, 9_800, 49),
        ]);
        assert!(costs.file.known() && costs.byte.known(), "{costs:?}");
        assert!((costs.file.seconds * 1000.0 - 5.0).abs() < 1.0, "{costs:?}");
        assert!((costs.byte.seconds * 20e6 - 1.0).abs() < 0.2, "{costs:?}");
    }

    #[test]
    fn a_standstill_counts_and_the_end_is_zero() {
        let start = Instant::now();
        let mut left = TimeLeft::new(1, 100 * MB, &[], start);
        let at = |seconds| start + Duration::from_secs(seconds);
        for second in 1..=5 {
            left.add(0, 10 * MB, at(second));
        }
        let before = left.add(0, 0, at(5)).unwrap();
        left.add(0, 0, at(20));
        assert!(left.add(0, 10 * MB, at(21)).unwrap() >= before);
        assert_eq!(left.add(1, 40 * MB, at(25)), Some(0));
    }
}
