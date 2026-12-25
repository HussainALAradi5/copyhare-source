//! Names what limits a transfer right now (copyhare-docs: core/engines/transfers/bottleneck-detector.md).

use crate::constants::transfers::{BOTTLENECK_SHARE, BOTTLENECK_WINDOW};
use crate::enums::transfers::{Bottleneck, TransferDirection};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// The window must cover this much time before a verdict.
const MIN_COVERED: Duration = Duration::from_secs(3);
const USB2_PRACTICAL: u64 = 40 * 1024 * 1024;
const USB3_PRACTICAL: u64 = 400 * 1024 * 1024;

#[derive(Debug, Default)]
pub struct BottleneckDetector {
    samples: VecDeque<(Instant, Duration, Duration)>,
}

impl BottleneckDetector {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds one lane's read and write wait since its last sample, and drops samples older than the window.
    pub fn record(&mut self, read_wait: Duration, write_wait: Duration, at: Instant) {
        self.samples.push_back((at, read_wait, write_wait));
        while let Some((first, ..)) = self.samples.front() {
            if at.duration_since(*first) > BOTTLENECK_WINDOW {
                self.samples.pop_front();
            } else {
                break;
            }
        }
    }

    pub fn detect(
        &self,
        direction: TransferDirection,
        link_speed: Option<&str>,
        current_speed: u64,
    ) -> Bottleneck {
        let (Some(first), Some(last)) = (self.samples.front(), self.samples.back()) else {
            return Bottleneck::None;
        };
        if last.0.duration_since(first.0) < MIN_COVERED {
            return Bottleneck::None;
        }
        let read: Duration = self.samples.iter().map(|s| s.1).sum();
        let write: Duration = self.samples.iter().map(|s| s.2).sum();
        let total = (read + write).as_secs_f64();
        if total <= 0.0 {
            return Bottleneck::None;
        }
        let share = f64::from(BOTTLENECK_SHARE) / 100.0;
        let device_side = || link_or_storage(link_speed, current_speed);
        if read.as_secs_f64() / total >= share {
            return match direction {
                TransferDirection::DeviceToPc => device_side(),
                _ => Bottleneck::PcReads,
            };
        }
        if write.as_secs_f64() / total >= share {
            return match direction {
                TransferDirection::PcToDevice => device_side(),
                _ => Bottleneck::PcWrites,
            };
        }
        Bottleneck::None
    }
}

/// Link when the speed is at least 80% of what the link manages in practice, else the device's storage.
fn link_or_storage(link_speed: Option<&str>, current_speed: u64) -> Bottleneck {
    let limit = match link_speed.map(str::to_lowercase) {
        Some(text) if text.contains("480") || text.contains("2.0") => USB2_PRACTICAL,
        _ => USB3_PRACTICAL,
    };
    if current_speed * 10 >= limit * 8 {
        Bottleneck::Link
    } else {
        Bottleneck::DeviceStorage
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(detector: &mut BottleneckDetector, read_ms: u64, write_ms: u64) {
        let start = Instant::now();
        for i in 0..5 {
            detector.record(
                Duration::from_millis(read_ms),
                Duration::from_millis(write_ms),
                start + Duration::from_secs(i),
            );
        }
    }

    #[test]
    fn names_the_side_that_waits() {
        let mut slow_disk = BottleneckDetector::new();
        fill(&mut slow_disk, 900, 100);
        assert_eq!(
            slow_disk.detect(TransferDirection::PcToDevice, None, 10),
            Bottleneck::PcReads
        );

        let mut slow_device = BottleneckDetector::new();
        fill(&mut slow_device, 50, 950);
        assert_eq!(
            slow_device.detect(
                TransferDirection::PcToDevice,
                Some("USB 2.0 (480 Mb/s)"),
                35 << 20
            ),
            Bottleneck::Link
        );
        assert_eq!(
            slow_device.detect(TransferDirection::PcToDevice, Some("USB 3"), 35 << 20),
            Bottleneck::DeviceStorage
        );

        let mut even = BottleneckDetector::new();
        fill(&mut even, 500, 500);
        assert_eq!(
            even.detect(TransferDirection::PcToDevice, None, 10),
            Bottleneck::None
        );
    }

    #[test]
    fn waits_for_three_seconds_of_samples() {
        let mut detector = BottleneckDetector::new();
        detector.record(Duration::from_secs(1), Duration::ZERO, Instant::now());
        assert_eq!(
            detector.detect(TransferDirection::PcToDevice, None, 0),
            Bottleneck::None
        );
    }
}
