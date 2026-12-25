//! What a lane still has to send, and how lanes help each other (copyhare-docs: core/engines/transfers/lane-work.md).

use super::lane_runner::LaneCounters;
use crate::constants::transfers::{
    BIG_FILE_BYTES, PER_FILE_COST_BYTES, READ_AHEAD_BYTES, READ_AHEAD_FILES, TAKE_OVER_MIN_BYTES,
};
use crate::models::transfers::{FileIssue, Lane, PlannedFile};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

/// How long a wait lasts before it looks for a stop again.
const LOOK_AGAIN: Duration = Duration::from_millis(200);

/// One loaded file waiting in the window.
pub(super) enum Loaded {
    Data(Vec<u8>),
    /// Streamed from disk by the writer.
    Big,
    Issue(FileIssue),
}

/// What the writer gets when it asks for a file.
pub(super) enum Taken {
    File(Loaded),
    /// Another lane took over from here on.
    End,
    Stopped,
}

struct Window {
    slots: HashMap<usize, Loaded>,
    next_take: usize,
    next_claim: usize,
    /// Where this lane's part ends; another lane may move it forward.
    end: usize,
    bytes: u64,
    stop: bool,
}

/// A run of files one stream sends, with the ordered window its readers fill ahead of the writer.
pub(super) struct LaneWork<'a> {
    pub files: &'a [PlannedFile],
    window: Mutex<Window>,
    wake: Condvar,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// The part of the window a file fills; a big one is streamed and fills none.
fn window_bytes(file: &PlannedFile) -> u64 {
    if file.size <= BIG_FILE_BYTES {
        file.size
    } else {
        0
    }
}

impl<'a> LaneWork<'a> {
    pub fn new(files: &'a [PlannedFile]) -> Self {
        Self {
            files,
            window: Mutex::new(Window {
                slots: HashMap::new(),
                next_take: 0,
                next_claim: 0,
                end: files.len(),
                bytes: 0,
                stop: false,
            }),
            wake: Condvar::new(),
        }
    }

    fn wait<'w>(&self, window: MutexGuard<'w, Window>) -> MutexGuard<'w, Window> {
        self.wake
            .wait_timeout(window, LOOK_AGAIN)
            .unwrap_or_else(|e| e.into_inner())
            .0
    }

    /// The next file for a reader, once the window has room; `None` when there is nothing more to read.
    pub fn claim(&self, cancel: &AtomicBool) -> Option<usize> {
        let mut window = lock(&self.window);
        loop {
            if window.stop || window.next_claim >= window.end || cancel.load(Ordering::Relaxed) {
                return None;
            }
            let ahead = window.next_claim - window.next_take;
            if ahead < READ_AHEAD_FILES && (window.bytes < READ_AHEAD_BYTES || ahead == 0) {
                break;
            }
            window = self.wait(window);
        }
        let index = window.next_claim;
        window.next_claim += 1;
        window.bytes += window_bytes(&self.files[index]);
        Some(index)
    }

    /// Puts a claimed file into the window, unless another lane took it over meanwhile.
    pub fn put(&self, index: usize, loaded: Loaded) {
        let mut window = lock(&self.window);
        // The reservation becomes the real size (0 for an issue).
        window.bytes -= window_bytes(&self.files[index]);
        if index < window.end {
            if let Loaded::Data(data) = &loaded {
                window.bytes += data.len() as u64;
            }
            window.slots.insert(index, loaded);
        }
        self.wake.notify_all();
    }

    /// Waits for the file at `index`. A file taken is this lane's for good.
    pub fn take(&self, index: usize, cancel: &AtomicBool) -> Taken {
        let mut window = lock(&self.window);
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Taken::Stopped;
            }
            if index >= window.end {
                return Taken::End;
            }
            if let Some(loaded) = window.slots.remove(&index) {
                if let Loaded::Data(data) = &loaded {
                    window.bytes -= data.len() as u64;
                }
                window.next_take = index + 1;
                self.wake.notify_all();
                return Taken::File(loaded);
            }
            window = self.wait(window);
        }
    }

    /// Lets the readers end.
    pub fn stop(&self) {
        lock(&self.window).stop = true;
        self.wake.notify_all();
    }

    /// The work of the files the writer has not taken.
    fn left(&self) -> u64 {
        let window = lock(&self.window);
        self.files[window.next_take.min(window.end)..window.end]
            .iter()
            .map(cost)
            .sum()
    }

    /// Cuts off the back half of what is left; `on_its_way` is the rest of the file being sent.
    fn give_half(&self, on_its_way: u64) -> Option<&'a [PlannedFile]> {
        let mut window = lock(&self.window);
        let (from, end) = (window.next_take.min(window.end), window.end);
        let left: u64 = self.files[from..end].iter().map(cost).sum();
        if left < TAKE_OVER_MIN_BYTES {
            return None;
        }
        let half = (left + on_its_way) / 2;
        let (mut start, mut given) = (end, 0);
        while start > from && given < half {
            start -= 1;
            given += cost(&self.files[start]);
        }
        window.end = start;
        window.next_claim = window.next_claim.min(start);
        for index in start..end {
            if let Some(Loaded::Data(data)) = window.slots.remove(&index) {
                window.bytes -= data.len() as u64;
            }
        }
        self.wake.notify_all();
        Some(&self.files[start..end])
    }
}

/// What a file costs, as when the lanes were split: its bytes, and the time every file takes.
fn cost(file: &PlannedFile) -> u64 {
    file.size + PER_FILE_COST_BYTES
}

/// The lanes of one run.
pub struct LaneTeam<'a> {
    works: Mutex<Vec<Arc<LaneWork<'a>>>>,
    counters: &'a [LaneCounters],
    shares: bool,
}

impl<'a> LaneTeam<'a> {
    /// `counters` in the order of the lanes. Without `shares` every lane keeps what it was given.
    pub fn new(lanes: &'a [Lane], counters: &'a [LaneCounters], shares: bool) -> Self {
        let works = lanes
            .iter()
            .map(|lane| Arc::new(LaneWork::new(&lane.files)))
            .collect();
        Self {
            works: Mutex::new(works),
            counters,
            shares,
        }
    }

    pub(super) fn work_of(&self, lane: usize) -> Arc<LaneWork<'a>> {
        lock(&self.works)[lane].clone()
    }

    /// New work for a lane that is done: half of what the slowest one has left, or `None`.
    pub(super) fn take_over(&self, lane: usize) -> Option<Arc<LaneWork<'a>>> {
        if !self.shares {
            return None;
        }
        // Held to the end, so two lanes that are done do not halve the same rest.
        let mut works = lock(&self.works);
        let on_its_way = |i: usize| self.counters[i].big_left.load(Ordering::Relaxed);
        let slowest = (0..works.len())
            .filter(|i| *i != lane)
            .max_by_key(|i| works[*i].left() + on_its_way(*i))?;
        let files = works[slowest].give_half(on_its_way(slowest))?;
        let bytes: u64 = files.iter().map(|f| f.size).sum();
        let (from, to) = (&self.counters[slowest], &self.counters[lane]);
        from.files.fetch_sub(files.len() as u64, Ordering::Relaxed);
        from.bytes.fetch_sub(bytes, Ordering::Relaxed);
        to.files.fetch_add(files.len() as u64, Ordering::Relaxed);
        to.bytes.fetch_add(bytes, Ordering::Relaxed);
        tracing::info!(lane, slowest, files = files.len(), bytes, "work taken over");
        works[lane] = Arc::new(LaneWork::new(files));
        Some(works[lane].clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(sizes: &[u64]) -> Vec<PlannedFile> {
        sizes
            .iter()
            .enumerate()
            .map(|(i, size)| PlannedFile {
                relative: format!("G/{i}"),
                source: String::new(),
                size: *size,
                modified: 0,
            })
            .collect()
    }

    fn lane(index: usize, sizes: &[u64]) -> Lane {
        Lane {
            index,
            files: files(sizes),
            batch_ends: vec![sizes.len()],
        }
    }

    const MB: u64 = 1 << 20;

    #[test]
    fn half_of_the_slowest_rest_changes_lanes() {
        let lanes = [lane(0, &[1]), lane(1, &[MB; 40]), lane(2, &[MB; 100])];
        let counters: Vec<LaneCounters> = lanes.iter().map(LaneCounters::for_lane).collect();
        let team = LaneTeam::new(&lanes, &counters, true);
        let cancel = AtomicBool::new(false);
        let slow = team.work_of(2);
        for i in 0..20 {
            assert_eq!(slow.claim(&cancel), Some(i));
            slow.put(i, Loaded::Data(vec![0; MB as usize]));
        }
        for i in 0..10 {
            assert!(matches!(slow.take(i, &cancel), Taken::File(_)));
        }
        let got = team.take_over(0).unwrap();
        assert_eq!(got.files, &lanes[2].files[55..]);
        assert_eq!(lock(&slow.window).end, 55);
        assert_eq!(counters[2].files.load(Ordering::Relaxed), 55);
        assert_eq!(counters[0].files.load(Ordering::Relaxed), 46);
        // What was taken over can be shared again.
        let again = team.take_over(1).unwrap();
        assert!(!again.files.is_empty());
    }

    #[test]
    fn a_rest_already_loaded_is_given_away_cleanly() {
        let lanes = [lane(0, &[1]), lane(1, &[MB; 40])];
        let counters: Vec<LaneCounters> = lanes.iter().map(LaneCounters::for_lane).collect();
        let team = LaneTeam::new(&lanes, &counters, true);
        let cancel = AtomicBool::new(false);
        let slow = team.work_of(1);
        for i in 0..40 {
            assert_eq!(slow.claim(&cancel), Some(i));
            if i != 39 {
                slow.put(i, Loaded::Data(vec![0; MB as usize]));
            }
        }
        team.take_over(0).unwrap();
        // Its reader was still loading it.
        slow.put(39, Loaded::Data(vec![0; MB as usize]));
        for i in 0..20 {
            assert!(matches!(slow.take(i, &cancel), Taken::File(_)));
        }
        assert!(matches!(slow.take(20, &cancel), Taken::End));
        assert_eq!(slow.claim(&cancel), None);
        let window = lock(&slow.window);
        assert_eq!((window.bytes, window.slots.len()), (0, 0));
    }

    #[test]
    fn a_big_file_on_its_way_counts_and_little_work_stays() {
        let lanes = [lane(0, &[1]), lane(1, &[MB; 40])];
        let counters: Vec<LaneCounters> = lanes.iter().map(LaneCounters::for_lane).collect();
        counters[1].big_left.store(500 * MB, Ordering::Relaxed);
        let team = LaneTeam::new(&lanes, &counters, true);
        assert_eq!(team.take_over(0).unwrap().files.len(), 40);

        let small = [lane(0, &[1]), lane(1, &[MB; 5])];
        assert!(
            LaneTeam::new(&small, &counters, true)
                .take_over(0)
                .is_none()
        );
        assert!(
            LaneTeam::new(&lanes, &counters, false)
                .take_over(0)
                .is_none()
        );
    }

    #[test]
    fn every_file_is_sent_once_however_often_work_changes_lanes() {
        let lanes = [
            lane(0, &[MB; 10]),
            lane(1, &[MB; 900]),
            lane(2, &[2 * MB; 300]),
        ];
        let total: usize = lanes.iter().map(|l| l.files.len()).sum();
        let counters: Vec<LaneCounters> = lanes.iter().map(LaneCounters::for_lane).collect();
        let team = LaneTeam::new(&lanes, &counters, true);
        let cancel = AtomicBool::new(false);
        let sent = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for index in 0..lanes.len() {
                let (team, cancel, sent) = (&team, &cancel, &sent);
                scope.spawn(move || {
                    let mut work = Some(team.work_of(index));
                    while let Some(now) = work {
                        std::thread::scope(|readers| {
                            for _ in 0..4 {
                                readers.spawn(|| {
                                    while let Some(i) = now.claim(cancel) {
                                        now.put(i, Loaded::Big);
                                    }
                                });
                            }
                            for i in 0..now.files.len() {
                                match now.take(i, cancel) {
                                    Taken::File(_) => lock(sent).push(now.files[i].source_id()),
                                    _ => break,
                                }
                                std::thread::sleep(Duration::from_micros(50 * index as u64));
                            }
                            now.stop();
                        });
                        work = team.take_over(index);
                    }
                });
            }
        });
        let mut sent = sent.into_inner().unwrap();
        assert_eq!(sent.len(), total);
        sent.sort_unstable();
        sent.dedup();
        assert_eq!(sent.len(), total, "no file twice");
        let shown: u64 = counters
            .iter()
            .map(|c| c.files.load(Ordering::Relaxed))
            .sum();
        assert_eq!(shown as usize, total);
    }

    impl PlannedFile {
        /// Tells files of different lanes apart by where they lie in memory.
        fn source_id(&self) -> usize {
            std::ptr::from_ref(self) as usize
        }
    }
}
