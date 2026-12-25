//! Shares the speed between transfers on the same device (copyhare-docs: core/engines/transfers/speed-gate.md).
//!
//! Every stream asks before each piece. A transfer that got more than its share waits for the others, but
//! only for those that are held up by the device: one that waits for its own disk could not use more.

use crate::constants::transfers::{
    FIRST_WEIGHT, GATE_ACTIVE, GATE_BURST, GATE_LEAD_BYTES, GATE_LOOK_AGAIN, GATE_STUCK,
    PER_FILE_COST_BYTES,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// What the user chose for a transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SpeedChoice {
    pub first: bool,
    /// Bytes per second; 0 for no limit.
    pub limit: u64,
}

/// What a transfer shares with others.
pub struct Shared {
    /// Its device and target drive.
    pub keys: Vec<String>,
    pub between_drives: bool,
}

struct Flow {
    id: Uuid,
    /// Its device and target drive; it shares with every flow that has one of them.
    keys: Vec<String>,
    choice: SpeedChoice,
    /// Bytes sent, counted less for a transfer that goes first; equal numbers mean fair shares.
    used: u64,
    asked: Option<Instant>,
    /// Its streams that the device holds up right now, and since when there is one.
    held_now: u32,
    held_since: Instant,
    /// When its limit allows the next piece.
    free_at: Instant,
    /// Between drives nothing tells whether the shared drive or the other one is slow.
    between_drives: bool,
    /// Since when `busy` is added up.
    window: Instant,
    /// Time its streams were held up by the device, or waited here for the others.
    busy: Duration,
    /// It was held up three quarters of the last window, so it could use more.
    eager: bool,
}

impl Flow {
    fn active(&self, now: Instant) -> bool {
        let held = self.held_now > 0 && now - self.held_since < GATE_STUCK;
        held || self.asked.is_some_and(|at| now - at < GATE_ACTIVE)
    }

    /// Whether the others wait for it. A limited one only when it has fallen behind its limit: until then
    /// the limit holds it, or its thread is just waking up.
    fn wants_more(&self, now: Instant) -> bool {
        let limited = self.choice.limit > 0 && self.free_at + GATE_BURST / 2 > now;
        let known = if self.between_drives {
            self.choice.first
        } else {
            self.eager
        };
        self.active(now) && known && !limited
    }

    fn hold(&mut self, now: Instant) {
        if self.held_now == 0 {
            self.held_since = now;
        }
        self.held_now += 1;
    }

    /// The device took or gave a stream's piece after `time`.
    fn let_go(&mut self, time: Duration, now: Instant) {
        self.held_now = self.held_now.saturating_sub(1);
        self.held_since = now;
        self.held_up(time, now);
    }

    fn held_up(&mut self, time: Duration, now: Instant) {
        self.busy += time;
        let window = now - self.window;
        if window >= GATE_ACTIVE {
            self.eager = self.busy * 4 >= window * 3;
            self.busy = Duration::ZERO;
            self.window = now;
        }
    }

    /// How long its limit still holds a piece; none when it may go, and then the piece is counted.
    fn wait_for_limit(&mut self, bytes: u64, now: Instant) -> Option<Duration> {
        if self.choice.limit == 0 {
            self.free_at = now;
            return None;
        }
        if self.free_at > now {
            return Some(self.free_at - now);
        }
        let from = now.checked_sub(GATE_BURST).unwrap_or(now).max(self.free_at);
        self.free_at = from + Duration::from_secs_f64(bytes as f64 / self.choice.limit as f64);
        None
    }

    fn cost(&self, bytes: u64) -> u64 {
        if self.choice.first {
            bytes
        } else {
            bytes * FIRST_WEIGHT
        }
    }
}

/// How one piece has waited so far.
#[derive(Default)]
struct Waiting {
    /// Its own limit has let it through.
    allowed: bool,
    slowed: bool,
    /// Since when it waits for the others.
    since: Option<Instant>,
}

#[derive(Debug, PartialEq, Eq)]
enum Answer {
    Go,
    /// Its own limit allows it after this time.
    Limited(Duration),
    /// Others have to catch up first.
    TooFarAhead,
}

/// The rules, without any waiting, so they can be tested in made-up time.
#[derive(Default)]
struct Flows(Vec<Flow>);

impl Flows {
    fn find(&mut self, id: Uuid) -> Option<&mut Flow> {
        self.0.iter_mut().find(|f| f.id == id)
    }

    fn join(&mut self, id: Uuid, on: Shared, choice: SpeedChoice, now: Instant) {
        self.0.retain(|f| f.id != id);
        self.0.push(Flow {
            id,
            keys: on.keys,
            between_drives: on.between_drives,
            choice,
            used: 0,
            asked: None,
            held_now: 0,
            held_since: now,
            free_at: now,
            window: now,
            busy: Duration::ZERO,
            eager: true,
        });
    }

    /// The sharing starts anew from here.
    fn set(&mut self, id: Uuid, choice: SpeedChoice) {
        let Some(me) = self.find(id) else { return };
        me.choice = choice;
        let keys = me.keys.clone();
        let shares = |f: &Flow| f.keys.iter().any(|key| keys.contains(key));
        let most = self.0.iter().filter(|f| shares(f)).map(|f| f.used).max();
        for flow in self.0.iter_mut().filter(|f| shares(f)) {
            flow.used = most.unwrap_or(0);
        }
    }

    fn ask(&mut self, id: Uuid, bytes: u64, now: Instant, waiting: &mut Waiting) -> Answer {
        let Some(at) = self.0.iter().position(|f| f.id == id) else {
            return Answer::Go;
        };
        if !waiting.allowed {
            if let Some(wait) = self.0[at].wait_for_limit(bytes, now) {
                waiting.slowed = true;
                return Answer::Limited(wait);
            }
            waiting.allowed = true;
        }
        let me = &self.0[at];
        let others: Vec<usize> = (0..self.0.len())
            .filter(|&i| {
                let other = &self.0[i];
                i != at && other.wants_more(now) && other.keys.iter().any(|k| me.keys.contains(k))
            })
            .collect();
        let used = |i: &usize| self.0[*i].used;
        // It may not save up a share it did not use: while limited, away, or new.
        let least = if waiting.slowed {
            others.iter().map(used).max()
        } else if me.active(now) && (me.eager || me.between_drives) {
            None
        } else {
            others.iter().map(used).min()
        };
        let mine = me.used.max(least.unwrap_or(0));
        let behind = others.iter().any(|i| mine > used(i) + GATE_LEAD_BYTES);
        // It still wants its share while it waits: the others must not take it for gone.
        let me = &mut self.0[at];
        me.asked = Some(now);
        me.used = mine;
        if behind {
            waiting.since.get_or_insert(now);
            return Answer::TooFarAhead;
        }
        me.used += me.cost(bytes);
        if let Some(since) = waiting.since {
            me.held_up(now - since, now);
        }
        Answer::Go
    }
}

#[derive(Default)]
pub struct SpeedGate {
    flows: Mutex<Flows>,
    /// Another transfer moved on.
    turn: Condvar,
    /// A choice changed.
    changed: Condvar,
}

impl SpeedGate {
    /// Adds a transfer; it leaves when the share is dropped.
    pub fn join(self: &Arc<Self>, id: Uuid, on: Shared, choice: SpeedChoice) -> Share {
        self.lock().join(id, on, choice, Instant::now());
        Share(Some((Arc::clone(self), id)))
    }

    /// Changes a running transfer at once.
    pub fn set(&self, id: Uuid, choice: SpeedChoice) {
        self.lock().set(id, choice);
        self.changed.notify_all();
        self.turn.notify_all();
    }

    fn lock(&self) -> MutexGuard<'_, Flows> {
        self.flows.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn pass(&self, id: Uuid, bytes: u64, stop: &AtomicBool) {
        let mut waiting = Waiting::default();
        let mut flows = self.lock();
        while !stop.load(Ordering::Relaxed) {
            let (wakes, longest) = match flows.ask(id, bytes, Instant::now(), &mut waiting) {
                Answer::Go => break,
                Answer::Limited(wait) => (&self.changed, wait.min(GATE_LOOK_AGAIN)),
                Answer::TooFarAhead => (&self.turn, GATE_LOOK_AGAIN),
            };
            flows = wakes
                .wait_timeout(flows, longest)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        drop(flows);
        self.turn.notify_all();
    }

    fn charge(&self, id: Uuid, bytes: u64) {
        if let Some(me) = self.lock().find(id) {
            me.used += me.cost(bytes);
        }
    }
}

/// One transfer's place at the gate, used by all its lanes. The default one lets everything through.
#[derive(Default)]
pub struct Share(Option<(Arc<SpeedGate>, Uuid)>);

impl Share {
    /// Waits until the next `bytes` may go; returns at once when `stop` is set.
    pub fn pass(&self, bytes: u64, stop: &AtomicBool) {
        if let Some((gate, id)) = &self.0 {
            gate.pass(*id, bytes, stop);
        }
    }

    /// Runs a write to the device or a read from it, and notes how long the device held it up.
    pub fn on_device<T>(&self, action: impl FnOnce() -> T) -> T {
        let Some((gate, id)) = &self.0 else {
            return action();
        };
        let started = Instant::now();
        if let Some(me) = gate.lock().find(*id) {
            me.hold(started);
        }
        let result = action();
        if let Some(me) = gate.lock().find(*id) {
            me.let_go(started.elapsed(), Instant::now());
        }
        result
    }

    /// Whether the user limited its speed.
    pub fn is_limited(&self) -> bool {
        self.0.as_ref().is_some_and(|(gate, id)| {
            let flows = gate.lock();
            flows.0.iter().any(|f| f.id == *id && f.choice.limit > 0)
        })
    }

    /// Counts what a file costs besides its bytes, so many small files weigh like their real time.
    pub fn file(&self) {
        if let Some((gate, id)) = &self.0 {
            gate.charge(*id, PER_FILE_COST_BYTES);
        }
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        if let Some((gate, id)) = &self.0 {
            gate.lock().0.retain(|f| f.id != *id);
            gate.turn.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIECE: u64 = 256 * 1024;
    const MS: Duration = Duration::from_millis(1);
    /// Measured on the AYN Thor: 42 MB/s for two streams together, and a piece each 8.7 ms (30 MB/s) at most
    /// for one stream, also beside another.
    const CABLE: f64 = 42e6;
    const OWN: Duration = Duration::from_micros(8_700);
    const EQUAL: SpeedChoice = SpeedChoice {
        first: false,
        limit: 0,
    };
    const FIRST: SpeedChoice = SpeedChoice {
        first: true,
        limit: 0,
    };

    fn limit(mb: f64) -> SpeedChoice {
        SpeedChoice {
            first: false,
            limit: (mb * 1e6) as u64,
        }
    }

    struct Stream {
        flow: usize,
        /// When it looks again.
        at: Instant,
        waiting: Waiting,
        /// Waits for the others, so any piece that goes wakes it.
        behind: bool,
        /// How long the device held up its last piece.
        held_up: Option<Duration>,
        /// When the piece before is on the device; the next one may already follow it.
        arrived: Instant,
    }

    /// Copies on one cable, in made-up time: the same result on every computer, however busy.
    struct Bench {
        flows: Flows,
        ids: Vec<Uuid>,
        own: Vec<Duration>,
        streams: Vec<Stream>,
        now: Instant,
        cable_free: Instant,
        /// How late a thread wakes up after a timed wait.
        late: Duration,
    }

    impl Bench {
        /// Each copy: its choice, its number of streams, and the shortest time between two of their pieces:
        /// `OWN` for the device's own limit, more for a slow disk on the PC.
        fn new(late: Duration, copies: &[(SpeedChoice, usize, Duration)]) -> Self {
            let now = Instant::now();
            let mut bench = Self {
                flows: Flows::default(),
                ids: Vec::new(),
                own: Vec::new(),
                streams: Vec::new(),
                now,
                cable_free: now,
                late,
            };
            for (flow, &(choice, lanes, own)) in copies.iter().enumerate() {
                let id = Uuid::now_v7();
                let on = Shared {
                    keys: vec!["thor".into()],
                    between_drives: false,
                };
                bench.flows.join(id, on, choice, now);
                bench.ids.push(id);
                bench.own.push(own);
                bench.streams.extend((0..lanes).map(|_| Stream {
                    flow,
                    at: now,
                    waiting: Waiting::default(),
                    behind: false,
                    held_up: None,
                    arrived: now,
                }));
            }
            bench
        }

        /// MB per second of each copy over the next `seconds`.
        fn run(&mut self, seconds: u64) -> Vec<f64> {
            let end = self.now + Duration::from_secs(seconds);
            let mut sent = vec![0; self.ids.len()];
            loop {
                let next = (0..self.streams.len()).min_by_key(|&i| self.streams[i].at);
                let next = next.unwrap();
                if self.streams[next].at >= end {
                    break;
                }
                self.now = self.streams[next].at;
                let flow = self.streams[next].flow;
                if let Some(held_up) = self.streams[next].held_up.take() {
                    let me = self.flows.find(self.ids[flow]).unwrap();
                    me.let_go(held_up, self.now);
                }
                let waiting = &mut self.streams[next].waiting;
                let answer = self.flows.ask(self.ids[flow], PIECE, self.now, waiting);
                self.streams[next].behind = answer == Answer::TooFarAhead;
                self.streams[next].at = match answer {
                    Answer::Limited(wait) => self.now + wait.min(GATE_LOOK_AGAIN) + self.late,
                    Answer::TooFarAhead => self.now + GATE_LOOK_AGAIN + self.late,
                    Answer::Go => {
                        sent[flow] += PIECE;
                        let on_cable = Duration::from_secs_f64(PIECE as f64 / CABLE);
                        self.cable_free = self.cable_free.max(self.now) + on_cable;
                        let woken = self.now + MS / 10;
                        for stream in self.streams.iter_mut().filter(|s| s.behind) {
                            stream.at = stream.at.min(woken);
                        }
                        self.streams[next].waiting = Waiting::default();
                        self.flows.find(self.ids[flow]).unwrap().hold(self.now);
                        let own = self.own[flow];
                        let arrived =
                            std::mem::replace(&mut self.streams[next].arrived, self.cable_free);
                        let again = arrived.max(self.now + own);
                        self.streams[next].held_up = Some(if own == OWN {
                            again - self.now
                        } else {
                            arrived.saturating_duration_since(self.now)
                        });
                        again
                    }
                };
            }
            self.now = end;
            let speed = |bytes: u64| bytes as f64 / 1e6 / seconds as f64;
            sent.into_iter().map(speed).collect()
        }
    }

    /// Threads that wake at once, and as late as Windows may wake them.
    const LATE: [Duration; 2] = [Duration::ZERO, Duration::from_millis(16)];

    #[test]
    fn copies_are_equal_whatever_their_streams_and_one_can_go_first() {
        for late in LATE {
            let mut bench = Bench::new(late, &[(EQUAL, 3, OWN), (EQUAL, 1, OWN)]);
            let equal = bench.run(10);
            assert!((0.9..1.1).contains(&(equal[0] / equal[1])), "{equal:?}");
            bench.flows.set(bench.ids[1], FIRST);
            let first = bench.run(10);
            let total = first[0] + first[1];
            assert!((0.7..0.8).contains(&(first[1] / total)), "{first:?}");
            assert!(total > (equal[0] + equal[1]) * 0.95, "{first:?} {equal:?}");
        }
    }

    #[test]
    fn a_share_that_is_not_used_goes_to_the_others() {
        for late in LATE {
            // The first one is held up by its own disk: a piece every so many milliseconds.
            for own in [200, 80, 40, 20] {
                let copies = [(FIRST, 1, MS * own), (EQUAL, 3, OWN)];
                let speeds = Bench::new(late, &copies).run(5);
                assert!(speeds[0] + speeds[1] > 42.0 * 0.8, "{own}: {speeds:?}");
            }
        }
    }

    #[test]
    fn a_copy_stuck_in_a_long_write_keeps_its_share_but_not_for_ever() {
        let mut bench = Bench::new(Duration::ZERO, &[(EQUAL, 1, OWN), (EQUAL, 1, OWN)]);
        let (stuck, other) = (bench.ids[0], bench.ids[1]);
        let start = bench.now;
        bench.flows.find(stuck).unwrap().hold(start);
        let mut goes = |after: Duration| {
            let pieces = GATE_LEAD_BYTES / PIECE;
            let mut ask = |_| {
                bench
                    .flows
                    .ask(other, PIECE, start + after, &mut Waiting::default())
            };
            (0..pieces).map(&mut ask).last() == Some(Answer::Go)
        };
        assert!(!goes(MS * 600));
        assert!(goes(GATE_STUCK));
    }

    #[test]
    fn between_drives_only_one_that_goes_first_is_waited_for() {
        let mut bench = Bench::new(Duration::ZERO, &[(EQUAL, 1, MS * 20), (EQUAL, 1, OWN)]);
        bench
            .flows
            .0
            .iter_mut()
            .for_each(|f| f.between_drives = true);
        let equal = bench.run(5);
        assert!(equal[1] > equal[0] * 2.0, "{equal:?}");
        bench.flows.set(bench.ids[0], FIRST);
        let first = bench.run(5);
        assert!(first[0] > first[1] * 2.0, "{first:?}");
    }

    #[test]
    fn limits_hold_and_nobody_waits_for_a_limited_one() {
        for late in LATE {
            for (mb, lanes) in [(1.0, 1), (5.0, 3), (10.0, 1), (20.0, 3)] {
                let alone = Bench::new(late, &[(EQUAL, 1, OWN)]).run(5)[0];
                let mut bench = Bench::new(late, &[(limit(mb), lanes, OWN), (EQUAL, 1, OWN)]);
                let speeds = bench.run(10);
                assert!(speeds[0] < mb * 1.1 + 0.1, "{mb}: {speeds:?}");
                assert!(speeds[0] > mb * 0.85, "{mb}: {speeds:?}");
                let left = (42.0 - speeds[0]).min(alone);
                assert!(speeds[1] > left * 0.9, "{mb}: {speeds:?}, alone {alone}");
                bench.flows.set(bench.ids[0], EQUAL);
                let equal = bench.run(10);
                assert!((0.9..1.1).contains(&(equal[0] / equal[1])), "{equal:?}");
            }
        }
    }

    #[test]
    fn a_limit_above_its_share_gives_it_no_more_than_that() {
        for late in LATE {
            let copies = [(limit(20.0), 3, OWN), (FIRST, 1, OWN)];
            let speeds = Bench::new(late, &copies).run(10);
            assert!(speeds[1] / (speeds[0] + speeds[1]) > 0.7, "{speeds:?}");
        }
    }

    #[test]
    fn a_stop_ends_the_waiting() {
        let gate = Arc::new(SpeedGate::default());
        let crawl = SpeedChoice {
            first: false,
            limit: 1,
        };
        let share = gate.join(
            Uuid::now_v7(),
            Shared {
                keys: vec![],
                between_drives: false,
            },
            crawl,
        );
        let stop = AtomicBool::new(false);
        share.pass(PIECE, &stop);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(MS * 100);
                stop.store(true, Ordering::Relaxed);
            });
            let started = Instant::now();
            share.pass(PIECE, &stop);
            assert!(started.elapsed() < Duration::from_secs(5));
        });
    }
}
