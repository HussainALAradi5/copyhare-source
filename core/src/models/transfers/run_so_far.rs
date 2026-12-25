//! What a job's runs measured: time, speeds, and what held them back. Saved while the job runs, so a pause
//! or a restart loses nothing (copyhare-docs: core/models/transfers/transfer-report/README.md).

use super::{FileIssue, SpeedSample};
use crate::constants::transfers::SPEED_SAMPLES_MAX;
use crate::enums::transfers::Bottleneck;
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Milliseconds each side was the limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LimitTimes {
    pub link: u64,
    pub device_storage: u64,
    pub pc_reads: u64,
    pub pc_writes: u64,
}

impl LimitTimes {
    pub fn add(&mut self, limit: Bottleneck, time: Duration) {
        let ms = time.as_millis() as u64;
        match limit {
            Bottleneck::Link => self.link += ms,
            Bottleneck::DeviceStorage => self.device_storage += ms,
            Bottleneck::PcReads => self.pc_reads += ms,
            Bottleneck::PcWrites => self.pc_writes += ms,
            Bottleneck::None => {}
        }
    }

    /// The one that lasted longest.
    pub fn longest(&self) -> Bottleneck {
        [
            (self.link, Bottleneck::Link),
            (self.device_storage, Bottleneck::DeviceStorage),
            (self.pc_reads, Bottleneck::PcReads),
            (self.pc_writes, Bottleneck::PcWrites),
        ]
        .into_iter()
        .filter(|(ms, _)| *ms > 0)
        .max_by_key(|(ms, _)| *ms)
        .map_or(Bottleneck::None, |(_, limit)| limit)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RunSoFar {
    /// Time spent sending, without pauses and waits.
    pub run_ms: u64,
    pub resumes: u32,
    pub limits: LimitTimes,
    pub samples: Vec<SpeedSample>,
    /// Seconds between two samples; doubles whenever the list is full.
    pub every: u64,
}

impl Default for RunSoFar {
    fn default() -> Self {
        Self {
            run_ms: 0,
            resumes: 0,
            limits: LimitTimes::default(),
            samples: Vec::new(),
            every: 1,
        }
    }
}

impl RunSoFar {
    /// The fastest point of the graph, so the report and the graph name the same speed.
    pub fn peak_speed(&self) -> u64 {
        let speeds = self.samples.iter().map(|s| s.bytes_per_second);
        speeds.max().unwrap_or(0)
    }

    /// Keeps the sample when it is time for one.
    pub fn record(&mut self, sample: SpeedSample) -> bool {
        let due = self.samples.last().map_or(0, |last| last.second) + self.every;
        if sample.second < due {
            return false;
        }
        self.samples.push(sample);
        if self.samples.len() > SPEED_SAMPLES_MAX {
            self.samples = self.samples.chunks(2).map(merge).collect();
            self.every *= 2;
        }
        true
    }
}

/// Two neighbours as one: the later time, the average speeds, and the later limit.
fn merge(pair: &[SpeedSample]) -> SpeedSample {
    let last = pair[pair.len() - 1];
    SpeedSample {
        bytes_per_second: pair.iter().map(|s| s.bytes_per_second).sum::<u64>() / pair.len() as u64,
        files_per_second: pair.iter().map(|s| s.files_per_second).sum::<f64>() / pair.len() as f64,
        ..last
    }
}

/// What is saved with a job that has not ended: the measurements and the problems so far.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SavedRun {
    pub run: RunSoFar,
    pub issues: Vec<FileIssue>,
    pub more_issues: u64,
    pub removed_folders: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(second: u64, speed: u64) -> SpeedSample {
        SpeedSample {
            second,
            bytes_per_second: speed,
            files_per_second: 2.0,
            bottleneck: Bottleneck::Link,
        }
    }

    #[test]
    fn a_long_copy_keeps_an_even_graph_of_limited_size() {
        let mut run = RunSoFar::default();
        for second in 1..=36_000 {
            run.record(sample(second, 1_000));
        }
        assert!(run.samples.len() <= SPEED_SAMPLES_MAX);
        assert!(run.samples.len() > SPEED_SAMPLES_MAX / 3);
        assert!(run.samples.iter().all(|s| s.bytes_per_second == 1_000));
        let gaps: Vec<u64> = run
            .samples
            .windows(2)
            .map(|w| w[1].second - w[0].second)
            .collect();
        assert!(gaps.iter().all(|gap| *gap <= run.every * 2), "{gaps:?}");
        assert!(run.samples.last().unwrap().second > 36_000 - run.every * 2);
    }

    #[test]
    fn one_sample_a_second() {
        let mut run = RunSoFar::default();
        assert!(!run.record(sample(0, 1)));
        assert!(run.record(sample(1, 1)));
        assert!(!run.record(sample(1, 1)));
        assert!(run.record(sample(2, 1)));
        assert_eq!(run.samples.len(), 2);
    }

    #[test]
    fn the_limit_is_the_one_that_lasted_longest() {
        let mut limits = LimitTimes::default();
        assert_eq!(limits.longest(), Bottleneck::None);
        limits.add(Bottleneck::DeviceStorage, Duration::from_secs(8));
        limits.add(Bottleneck::Link, Duration::from_secs(2));
        limits.add(Bottleneck::None, Duration::from_secs(60));
        assert_eq!(limits.longest(), Bottleneck::DeviceStorage);
    }

    #[test]
    fn an_older_or_broken_save_still_reads() {
        let run: SavedRun = serde_json::from_str(r#"{"run":{"runMs":5}}"#).unwrap();
        assert_eq!((run.run.run_ms, run.run.every), (5, 1));
    }
}
