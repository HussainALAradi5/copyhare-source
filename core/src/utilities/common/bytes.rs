//! Sizes and speeds for people, and a moving-average rate meter for progress.

use crate::constants::common::RATE_WINDOW_SECS;
use serde::Serialize;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB", "PB"];

/// Decimal units, as the window shows them (`formatBytes`): `512 B`, `47.3 GB`, `512 MB`.
pub fn format_size(bytes: u64) -> String {
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    let decimals = usize::from(unit > 0 && value < 100.0);
    format!("{value:.decimals$} {}", UNITS[unit])
}

pub fn format_rate(bytes_per_second: f64) -> String {
    format!("{}/s", format_size(bytes_per_second.max(0.0) as u64))
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RateSample {
    /// Over the last five seconds, `(at - 5 s, at]`: what the user sees as "now".
    pub current_bytes_per_second: f64,
    /// Over the whole run: steadier.
    pub average_bytes_per_second: f64,
    pub files_per_second: f64,
}

pub struct RateMeter {
    started: Instant,
    total_bytes: u64,
    window: VecDeque<(Instant, u64, u64)>,
}

impl RateMeter {
    pub fn new(started: Instant) -> Self {
        Self {
            started,
            total_bytes: 0,
            window: VecDeque::new(),
        }
    }

    /// Adds what moved since the last call and returns the current figures.
    pub fn add(&mut self, bytes: u64, files: u64, at: Instant) -> RateSample {
        self.total_bytes += bytes;
        self.window.push_back((at, bytes, files));
        let window = Duration::from_secs(RATE_WINDOW_SECS);
        while self
            .window
            .front()
            .is_some_and(|(t, ..)| at.duration_since(*t) >= window)
        {
            self.window.pop_front();
        }
        let span = at
            .duration_since(self.started)
            .min(window)
            .as_secs_f64()
            .max(0.001);
        let (window_bytes, window_files) = self
            .window
            .iter()
            .fold((0, 0), |(b, f), (_, wb, wf)| (b + wb, f + wf));
        let elapsed = at.duration_since(self.started).as_secs_f64().max(0.001);
        let average = self.total_bytes as f64 / elapsed;
        RateSample {
            current_bytes_per_second: window_bytes as f64 / span,
            average_bytes_per_second: average,
            files_per_second: window_files as f64 / span,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_sizes_in_binary_units() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(999), "999 B");
        assert_eq!(format_size(1500), "1.5 KB");
        assert_eq!(format_size(512_000_000), "512 MB");
        assert_eq!(format_size(47_300_000_000), "47.3 GB");
        assert_eq!(format_rate(31.4e6), "31.4 MB/s");
    }

    #[test]
    fn current_speed_uses_the_window_and_the_average_all_of_it() {
        let start = Instant::now();
        let mut meter = RateMeter::new(start);
        let mb = 1024 * 1024;
        let mut sample = meter.add(0, 0, start);
        for second in 1..=10 {
            let speed = if second <= 5 { 2 * mb } else { 8 * mb };
            sample = meter.add(speed, 100, start + Duration::from_secs(second));
        }
        assert!(
            (sample.current_bytes_per_second - 8.0 * mb as f64).abs() < 1.0,
            "{sample:?}"
        );
        assert!((sample.average_bytes_per_second - 5.0 * mb as f64).abs() < 1.0);
        assert!((sample.files_per_second - 100.0).abs() < 0.01);
    }
}
