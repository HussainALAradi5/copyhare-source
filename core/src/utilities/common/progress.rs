//! Throttled progress: at most one emit per key every 100 ms, always the latest value, and an immediate
//! emit when forced (a status change), so the UI never misses the final state.

use crate::constants::common::PROGRESS_INTERVAL_MS;
use std::collections::HashMap;
use std::hash::Hash;
use std::time::{Duration, Instant};

pub struct ProgressThrottle<K, V> {
    interval: Duration,
    last_emit: HashMap<K, Instant>,
    pending: HashMap<K, V>,
}

impl<K: Eq + Hash + Clone, V> Default for ProgressThrottle<K, V> {
    fn default() -> Self {
        Self::new(Duration::from_millis(PROGRESS_INTERVAL_MS))
    }
}

impl<K: Eq + Hash + Clone, V> ProgressThrottle<K, V> {
    pub fn new(interval: Duration) -> Self {
        Self {
            interval,
            last_emit: HashMap::new(),
            pending: HashMap::new(),
        }
    }

    /// Offers the latest value; returns it when it should be emitted now, otherwise keeps it pending.
    pub fn offer(&mut self, key: K, value: V, now: Instant, force: bool) -> Option<V> {
        let due = force
            || self
                .last_emit
                .get(&key)
                .is_none_or(|last| now.duration_since(*last) >= self.interval);
        if due {
            self.pending.remove(&key);
            self.last_emit.insert(key, now);
            Some(value)
        } else {
            self.pending.insert(key, value);
            None
        }
    }

    /// The value held back since the last emit, if any (for a timer flush or the end of a run).
    pub fn take_pending(&mut self, key: &K, now: Instant) -> Option<V> {
        let value = self.pending.remove(key)?;
        self.last_emit.insert(key.clone(), now);
        Some(value)
    }

    /// Forgets a finished key.
    pub fn clear(&mut self, key: &K) {
        self.last_emit.remove(key);
        self.pending.remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_at_most_every_interval_and_keeps_the_latest() {
        let start = Instant::now();
        let mut throttle = ProgressThrottle::default();
        assert_eq!(throttle.offer("job", 1, start, false), Some(1));
        assert_eq!(
            throttle.offer("job", 2, start + Duration::from_millis(40), false),
            None
        );
        assert_eq!(
            throttle.offer("job", 3, start + Duration::from_millis(80), false),
            None
        );
        assert_eq!(
            throttle.take_pending(&"job", start + Duration::from_millis(90)),
            Some(3)
        );
        assert_eq!(
            throttle.offer("job", 4, start + Duration::from_millis(150), false),
            None
        );
        assert_eq!(
            throttle.offer("job", 5, start + Duration::from_millis(190), false),
            Some(5)
        );
    }

    #[test]
    fn forced_values_go_out_at_once_and_keys_are_separate() {
        let start = Instant::now();
        let mut throttle = ProgressThrottle::default();
        throttle.offer("a", 1, start, false);
        assert_eq!(throttle.offer("a", 2, start, true), Some(2));
        assert_eq!(throttle.offer("b", 9, start, false), Some(9));
        throttle.clear(&"a");
        assert_eq!(throttle.take_pending(&"a", start), None);
    }
}
