//! Notices a device that stopped answering in the middle of a copy (copyhare-docs: core/engines/transfers/silence.md).

use crate::constants::transfers::{SILENT_AFTER, SILENT_QUESTIONS};
use std::time::Instant;

/// Counts how long no byte moved. A device busy with its storage is quiet too, so quiet alone means
/// nothing: only a device that does not answer a question either is lost.
#[derive(Debug)]
pub struct Silence {
    bytes: u64,
    since: Instant,
    unanswered: u32,
}

impl Silence {
    pub fn new(now: Instant) -> Self {
        Self {
            bytes: 0,
            since: now,
            unanswered: 0,
        }
    }

    /// Whether to ask the device now. `bytes` is what has been sent or received so far.
    pub fn should_ask(&mut self, bytes: u64, now: Instant) -> bool {
        if bytes != self.bytes {
            *self = Self {
                bytes,
                ..Self::new(now)
            };
        }
        self.unanswered > 0 || now.duration_since(self.since) >= SILENT_AFTER
    }

    /// Takes the device's answer; true when it is lost.
    pub fn is_lost(&mut self, answered: bool, now: Instant) -> bool {
        if answered {
            self.since = now;
            self.unanswered = 0;
        } else {
            self.unanswered += 1;
        }
        self.unanswered >= SILENT_QUESTIONS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quiet_device_that_answers_is_not_lost() {
        let start = Instant::now();
        let mut silence = Silence::new(start);
        assert!(!silence.should_ask(0, start + SILENT_AFTER / 2));
        let mut now = start;
        for _ in 0..5 {
            now += SILENT_AFTER;
            assert!(silence.should_ask(0, now));
            assert!(!silence.is_lost(true, now));
            assert!(!silence.should_ask(0, now));
        }
    }

    #[test]
    fn a_device_without_an_answer_is_lost_after_the_last_question() {
        let start = Instant::now();
        let mut silence = Silence::new(start);
        let now = start + SILENT_AFTER;
        for question in 1..=SILENT_QUESTIONS {
            assert!(silence.should_ask(0, now));
            assert_eq!(silence.is_lost(false, now), question == SILENT_QUESTIONS);
        }
    }

    #[test]
    fn moving_bytes_start_the_count_again() {
        let start = Instant::now();
        let mut silence = Silence::new(start);
        let now = start + SILENT_AFTER;
        assert!(silence.should_ask(0, now));
        assert!(!silence.is_lost(false, now));
        assert!(!silence.should_ask(1, now));
        assert!(!silence.should_ask(1, now + SILENT_AFTER / 2));
    }
}
