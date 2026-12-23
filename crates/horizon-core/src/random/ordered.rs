//! One [`LegacyRandom`] stream shared by several threads that each run their part of a list in list
//! order (the server's parallel mob tick, `game/mob_islands.rs`): every draw comes out exactly as if
//! the whole list had run on one thread.
//!
//! Each thread (a lane) runs a subset of the list's items, in ascending item order, and says which
//! item it is on ([`LegacyRandom::begin_item`]). The first draw or reseed waits until every other
//! lane has passed that item, then takes the stream's state; the item's end gives it back
//! ([`LegacyRandom::end_item`]). So the items before it have made all their draws and the items after
//! it none. The lane on the smallest item never waits, so the lanes can't deadlock, as long as every
//! lane has its own thread. An item that never draws or reseeds never waits.
//!
//! Bedrock harmonization: a lane that moves on or is dropped without
//! [`LegacyRandom::end_item`] still publishes the stream it held (and a dropped lane is
//! marked finished), so a panic mid-item cannot make the next lane redraw from the
//! pre-item state. The production caller is the parallel mob tick's lane split
//! (Horizon `mob_islands`/`mob_group`); a work-stealing pool whose items are not
//! dedicated lanes must not drive this directly, or a waiting item can starve the
//! earlier item it waits for.
use super::LegacyRandom;
use std::sync::{
    Arc, Condvar, Mutex, PoisonError,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

/// The shared stream and where each lane is.
#[derive(Debug)]
pub struct OrderedDraws {
    /// The stream's state between holders: the generator state and the gaussian cache.
    state: Mutex<(u64, Option<f64>)>,
    /// The item each lane is on; `usize::MAX` once it has finished.
    lanes: Box<[AtomicUsize]>,
    /// Whether each lane has been handed out: a lane index is one lane's
    /// identity, so it can be claimed only once (see [`Self::lane`]).
    claimed: Box<[AtomicBool]>,
    /// Lanes asleep in `wait_until`.
    sleepers: AtomicUsize,
    parked: Mutex<()>,
    wake_up: Condvar,
}

/// Spins a wait makes before it yields its core.
const SPINS: u32 = 200;
/// How long a wait yields its core before it sleeps.
const YIELD_FOR: std::time::Duration = std::time::Duration::from_micros(20);

/// A lane's hold on the shared stream, inside its [`LegacyRandom`].
#[derive(Debug)]
pub(super) struct Gate {
    draws: Arc<OrderedDraws>,
    lane: usize,
    item: usize,
    held: bool,
}

impl OrderedDraws {
    /// `random`'s stream shared by `lanes` lanes, none of them started.
    pub fn new(random: &LegacyRandom, lanes: usize) -> Arc<Self> {
        // A gated lane that has not drawn yet only holds a placeholder state;
        // seeding the shared stream from it would silently restart the stream.
        assert!(
            random.gate.is_none(),
            "OrderedDraws::new takes the ungated stream, not a lane of another OrderedDraws"
        );
        Arc::new(Self {
            state: Mutex::new((random.state, random.gaussian)),
            lanes: (0..lanes).map(|_| AtomicUsize::new(0)).collect(),
            claimed: (0..lanes).map(|_| AtomicBool::new(false)).collect(),
            sleepers: AtomicUsize::new(0),
            parked: Mutex::new(()),
            wake_up: Condvar::new(),
        })
    }
    /// The random lane `lane` draws from: its draws wait for their turn.
    /// Each lane index may be claimed only once: two gates sharing an index
    /// are invisible to each other's `wait_for_turn` (it excludes the caller's
    /// own index), so both would take the same shared state, draw identical
    /// values, and overwrite each other's publish; re-claiming a finished
    /// lane would also leave its `usize::MAX` sentinel in place, so no other
    /// lane would ever wait for it.
    pub fn lane(self: &Arc<Self>, lane: usize) -> LegacyRandom {
        assert!(
            lane < self.lanes.len(),
            "lane {lane} out of range for {} lanes",
            self.lanes.len()
        );
        assert!(
            !self.claimed[lane].swap(true, Ordering::SeqCst),
            "lane {lane} of {} lanes was already claimed",
            self.lanes.len()
        );
        let mut random = LegacyRandom::from_state(0);
        random.gate = Some(Box::new(Gate {
            draws: Arc::clone(self),
            lane,
            item: 0,
            held: false,
        }));
        random
    }
    /// The stream as the lanes left it, once they have all finished.
    pub fn finish(&self) -> LegacyRandom {
        let (state, gaussian) = *self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let mut random = LegacyRandom::from_state(state);
        random.gaussian = gaussian;
        random
    }
    /// Wait until lane `lane` has finished item `item` (it is on a later one, or done).
    pub fn wait_past(&self, lane: usize, item: usize) {
        self.wait_until(|| self.lanes[lane].load(Ordering::Acquire) > item);
    }
    fn wait_for_turn(&self, lane: usize, item: usize) {
        self.wait_until(|| {
            self.lanes
                .iter()
                .enumerate()
                .all(|(k, at)| k == lane || at.load(Ordering::Acquire) > item)
        });
    }
    /// Returns once `ready` holds. A wait is mostly short, so it spins first. The lane waited on
    /// may be a thread the machine has not given a core (the helpers compete with the server's
    /// other threads), and a waiter that keeps its core then holds that lane up: after a moment
    /// the waiter sleeps until a lane moves on ([`Self::wake`]).
    fn wait_until(&self, ready: impl Fn() -> bool) {
        if ready() {
            return;
        }
        for _ in 0..SPINS {
            std::hint::spin_loop();
            if ready() {
                return;
            }
        }
        let until = std::time::Instant::now() + YIELD_FOR;
        while std::time::Instant::now() < until {
            std::thread::yield_now();
            if ready() {
                return;
            }
        }
        self.sleepers.fetch_add(1, Ordering::SeqCst);
        // The `ready` loads are Acquire: this fence pairs with the waker's SeqCst store and
        // `sleepers` load, so a weakly ordered CPU cannot see a stale lane and no sleeper.
        std::sync::atomic::fence(Ordering::SeqCst);
        let mut guard = self.parked.lock().unwrap_or_else(PoisonError::into_inner);
        while !ready() {
            // The timeout only guards against a wake that was missed; `wake` takes this lock.
            guard = self
                .wake_up
                .wait_timeout(guard, std::time::Duration::from_millis(1))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        drop(guard);
        self.sleepers.fetch_sub(1, Ordering::SeqCst);
    }
    /// A lane has moved on (or finished): wakes the lanes that sleep. Cheap while none does.
    fn wake(&self) {
        if self.sleepers.load(Ordering::SeqCst) > 0 {
            drop(self.parked.lock().unwrap_or_else(PoisonError::into_inner));
            self.wake_up.notify_all();
        }
    }
}

impl Gate {
    /// The shared state for this item's first draw, after the items before it.
    pub(super) fn take(&mut self) -> (u64, Option<f64>) {
        self.draws.wait_for_turn(self.lane, self.item);
        self.held = true;
        *self
            .draws
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
    pub(super) fn held(&self) -> bool {
        self.held
    }
}

impl LegacyRandom {
    /// A gated random's lane starts item `item` (ascending within the lane). Nothing for an
    /// ungated one.
    pub fn begin_item(&mut self, item: usize) {
        // Moving on without `end_item` must still publish the held stream
        // before this lane's position advances: otherwise the next lane to
        // draw takes the pre-item state and both lanes draw from it.
        self.end_item();
        if let Some(gate) = self.gate.as_deref_mut() {
            gate.item = item;
            gate.draws.lanes[gate.lane].store(item, Ordering::SeqCst);
            gate.draws.wake();
        }
    }
    /// The item's draws are done: the shared stream goes on from where it left it.
    pub fn end_item(&mut self) {
        if let Some(gate) = self.gate.as_deref_mut()
            && gate.held
        {
            *gate
                .draws
                .state
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = (self.state, self.gaussian);
            gate.held = false;
        }
    }
    /// The lane has run all its items: no other lane waits for it any more.
    pub fn finish_lane(&mut self) {
        self.end_item();
        if let Some(gate) = self.gate.as_deref_mut() {
            gate.draws.lanes[gate.lane].store(usize::MAX, Ordering::SeqCst);
            gate.draws.wake();
        }
    }
    /// A gated random's [`LaneDone`], for its lane's thread to hold while it runs; None for an
    /// ungated one.
    pub fn lane_done(&self) -> Option<LaneDone> {
        self.gate.as_deref().map(|gate| LaneDone {
            draws: Arc::clone(&gate.draws),
            lane: gate.lane,
        })
    }
}

/// Marks a lane finished when dropped, also while a panic unwinds its thread: the other lanes
/// then run to their end instead of waiting for a lane that stopped, and the panic reaches the
/// caller when it joins the threads.
#[must_use = "the lane is marked finished when this is dropped"]
pub struct LaneDone {
    draws: Arc<OrderedDraws>,
    lane: usize,
}

/// A gated lane dropped mid-item (including while its thread unwinds a
/// panic, when the lane owns its random) publishes the stream it held and
/// marks the lane finished, so the other lanes continue from exactly where
/// this lane's draws left the serial stream instead of redrawing them.
/// Ungated randoms — every ordinary stream — drop as before.
impl Drop for LegacyRandom {
    fn drop(&mut self) {
        if self.gate.is_some() {
            self.finish_lane();
        }
    }
}

impl Drop for LaneDone {
    fn drop(&mut self) {
        self.draws.lanes[self.lane].store(usize::MAX, Ordering::SeqCst);
        self.draws.wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::random::RandomSource;

    /// The timeout lives outside the scoped joins: a broken gate must fail, not hang the test suite.
    fn bounded<T: Send + 'static>(run: impl FnOnce() -> T + Send + 'static) -> T {
        let (sent, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
            let _ = sent.send(result);
        });
        match finished
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("ordered lanes must finish within the timeout")
        {
            Ok(value) => value,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }

    /// A lane that waits long enough to sleep (the lane before it is slow) still draws after it
    /// and gets the serial stream, and wakes when that lane moves on or finishes.
    #[test]
    fn a_long_wait_sleeps_and_wakes_in_order() {
        let mut serial = LegacyRandom::new(5);
        let expected = [serial.next_int() as u64, serial.next_int() as u64];
        let got = bounded(|| {
            let shared = OrderedDraws::new(&LegacyRandom::new(5), 2);
            std::thread::scope(|s| {
                let slow = {
                    let shared = Arc::clone(&shared);
                    s.spawn(move || {
                        let mut random = shared.lane(0);
                        random.begin_item(0);
                        std::thread::sleep(std::time::Duration::from_millis(50));
                        let first = random.next_int() as u64;
                        random.end_item();
                        random.finish_lane();
                        first
                    })
                };
                let fast = {
                    let shared = Arc::clone(&shared);
                    s.spawn(move || {
                        let mut random = shared.lane(1);
                        random.begin_item(1);
                        let second = random.next_int() as u64;
                        random.end_item();
                        random.finish_lane();
                        second
                    })
                };
                [slow.join().unwrap(), fast.join().unwrap()]
            })
        });
        assert_eq!(got, expected);
    }

    #[test]
    fn reseeding_lanes_preserve_the_serial_stream() {
        let mut initial = LegacyRandom::new(42);
        initial.next_gaussian(); // A reseed before the first draw must also clear this cache.
        // Independent serial expectation: replace an ungated generator, without calling set_seed.
        let mut serial = LegacyRandom::new(11);
        let mut expected = vec![vec![serial.next_gaussian().to_bits()]];
        let before_reseed = serial.next_gaussian().to_bits();
        serial = LegacyRandom::new(-7);
        expected.push(vec![before_reseed, serial.next_gaussian().to_bits()]);
        serial = LegacyRandom::new(i64::MIN);
        expected.push(vec![]); // Reseed-only item must publish the state and clear the cache.
        expected.push(vec![serial.next_gaussian().to_bits()]);
        expected.push(vec![
            serial.next_gaussian().to_bits(),
            serial.next_int() as u64,
        ]);
        let before_reseed = serial.next_int() as u64;
        serial = LegacyRandom::new(0);
        expected.push(vec![
            before_reseed,
            serial.next_long() as u64,
            serial.next_gaussian().to_bits(),
        ]);

        let (got, mut final_random) = bounded(move || {
            let shared = OrderedDraws::new(&initial, 3);
            let mut got: Vec<_> = std::thread::scope(|s| {
                let handles: Vec<_> = (0..3)
                    .map(|lane| {
                        let shared = Arc::clone(&shared);
                        s.spawn(move || {
                            let mut random = shared.lane(lane);
                            let mut out = Vec::new();
                            // Intentionally no LaneDone: finish_lane itself must survive reseeding.
                            for item in (lane..6).step_by(3) {
                                random.begin_item(item);
                                let values = match item {
                                    0 => {
                                        random.set_seed(11);
                                        vec![random.next_gaussian().to_bits()]
                                    }
                                    1 => {
                                        let before = random.next_gaussian().to_bits();
                                        random.set_seed(-7);
                                        vec![before, random.next_gaussian().to_bits()]
                                    }
                                    2 => {
                                        random.set_seed(i64::MIN);
                                        vec![]
                                    }
                                    3 => vec![random.next_gaussian().to_bits()],
                                    4 => vec![
                                        random.next_gaussian().to_bits(),
                                        random.next_int() as u64,
                                    ],
                                    5 => {
                                        let before = random.next_int() as u64;
                                        random.set_seed(0);
                                        vec![
                                            before,
                                            random.next_long() as u64,
                                            random.next_gaussian().to_bits(),
                                        ]
                                    }
                                    _ => unreachable!(),
                                };
                                random.end_item();
                                out.push((item, values));
                            }
                            random.finish_lane();
                            out
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .flat_map(|h| h.join().unwrap())
                    .collect()
            });
            got.sort_by_key(|(item, _)| *item);
            (
                got.into_iter().map(|(_, v)| v).collect::<Vec<_>>(),
                shared.finish(),
            )
        });
        assert_eq!(got, expected);
        assert_eq!(final_random.state(), serial.state());
        // finish() must keep the cached gaussian as well as the LCG state.
        assert_eq!(
            final_random.next_gaussian().to_bits(),
            serial.next_gaussian().to_bits()
        );
        assert_eq!(final_random.next_long(), serial.next_long());
    }

    #[test]
    fn a_reseeded_lane_keeps_its_panic_guard_and_published_stream() {
        bounded(|| {
            let shared = OrderedDraws::new(&LegacyRandom::new(42), 2);
            std::thread::scope(|s| {
                let panicking = Arc::clone(&shared);
                let handle = s.spawn(move || {
                    let mut random = panicking.lane(0);
                    random.begin_item(0);
                    random.set_seed(7);
                    let _done = random.lane_done().expect("reseed must keep the lane guard");
                    random.next_gaussian();
                    random.end_item();
                    panic!("after publishing the reseeded item");
                });
                let mut random = shared.lane(1);
                random.begin_item(1);
                let mut serial = LegacyRandom::new(7);
                serial.next_gaussian();
                assert_eq!(
                    random.next_gaussian().to_bits(),
                    serial.next_gaussian().to_bits()
                );
                random.finish_lane();
                assert!(handle.join().is_err(), "the panic must reach the caller");
                assert_eq!(shared.finish().next_long(), serial.next_long());
            });
        });
    }

    /// Items 0..40 over three lanes, each drawing on some items: the same values as one thread.
    #[test]
    fn lanes_draw_in_list_order() {
        let draws_on = |item: usize| match item % 5 {
            0 => 0,
            1 => 1,
            2 => 3,
            _ => (item % 3) as i32,
        };
        let mut serial = LegacyRandom::new(42);
        let expected: Vec<Vec<i32>> = (0..40)
            .map(|i| {
                (0..draws_on(i))
                    .map(|_| serial.next_int_bound(1000).unwrap())
                    .collect()
            })
            .collect();
        let shared = OrderedDraws::new(&LegacyRandom::new(42), 3);
        let got: Vec<(usize, Vec<i32>)> = std::thread::scope(|s| {
            let handles: Vec<_> = (0..3)
                .map(|lane| {
                    let shared = Arc::clone(&shared);
                    s.spawn(move || {
                        let mut random = shared.lane(lane);
                        let mut out = Vec::new();
                        for item in (0..40).filter(|i| (i * 7 + 3) % 3 == lane) {
                            random.begin_item(item);
                            let values = (0..draws_on(item))
                                .map(|_| random.next_int_bound(1000).unwrap())
                                .collect();
                            random.end_item();
                            out.push((item, values));
                        }
                        random.finish_lane();
                        out
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().unwrap())
                .collect()
        });
        let mut got = got;
        got.sort_by_key(|(i, _)| *i);
        assert_eq!(
            got.into_iter().map(|(_, v)| v).collect::<Vec<_>>(),
            expected
        );
        assert_eq!(shared.finish().state(), serial.state());
    }

    /// A lane that panics part way, holding its [`LaneDone`], doesn't hold up a lane whose later
    /// items wait for it: that lane finishes, and the panic reaches the caller.
    #[test]
    fn a_panicking_lane_lets_the_others_finish() {
        let (sent, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let shared = OrderedDraws::new(&LegacyRandom::new(7), 2);
            let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                std::thread::scope(|s| {
                    let panicking = Arc::clone(&shared);
                    s.spawn(move || {
                        let mut random = panicking.lane(0);
                        let _done = random.lane_done();
                        for item in [0, 2, 4] {
                            random.begin_item(item);
                            random.next_int_bound(10).unwrap();
                            assert_ne!(item, 2, "item 2");
                            random.end_item();
                        }
                        random.finish_lane();
                    });
                    let mut random = shared.lane(1);
                    let _done = random.lane_done();
                    for item in [1, 3, 5] {
                        random.begin_item(item);
                        random.next_int_bound(10).unwrap();
                        random.end_item();
                    }
                    random.finish_lane();
                });
            }));
            let _ = sent.send(caught.is_err());
        });
        let panicked = finished
            .recv_timeout(std::time::Duration::from_secs(20))
            .expect("the lanes finished instead of waiting for the one that panicked");
        assert!(panicked, "the panic reached the caller");
    }

    /// A lane that panics while holding the stream (no `end_item`, no
    /// `LaneDone`, the thread owns its random) publishes its draws on drop:
    /// the next lane continues the serial stream instead of redrawing them.
    #[test]
    fn a_lane_panicking_while_holding_publishes_its_draws() {
        let mut serial = LegacyRandom::new(7);
        let expected = [serial.next_int(), serial.next_int(), serial.next_int()];
        let got = bounded(move || {
            let shared = OrderedDraws::new(&LegacyRandom::new(7), 2);
            std::thread::scope(|s| {
                let panicking = Arc::clone(&shared);
                let handle = s.spawn(move || {
                    let mut random = panicking.lane(0);
                    random.begin_item(0);
                    let first = random.next_int();
                    assert_eq!(first, expected[0]);
                    panic!("mid-item, still holding the stream");
                });
                let mut random = shared.lane(1);
                random.begin_item(1);
                let second = random.next_int();
                random.end_item();
                random.finish_lane();
                assert!(handle.join().is_err(), "the panic must reach the caller");
                [second, shared.finish().next_int()]
            })
        });
        assert_eq!(got, [expected[1], expected[2]]);
    }

    /// Moving to the next item without `end_item` publishes the held stream
    /// before the lane's position advances, so the item in between draws
    /// from where this lane left it, not from before it.
    #[test]
    fn begin_item_without_end_item_publishes_first() {
        let mut serial = LegacyRandom::new(11);
        let expected = [serial.next_int(), serial.next_int(), serial.next_int()];
        let got = bounded(|| {
            let shared = OrderedDraws::new(&LegacyRandom::new(11), 2);
            std::thread::scope(|s| {
                let first_lane = Arc::clone(&shared);
                let handle = s.spawn(move || {
                    let mut random = first_lane.lane(0);
                    random.begin_item(0);
                    let first = random.next_int();
                    // No end_item: begin_item(2) must publish item 0 first.
                    random.begin_item(2);
                    let third = random.next_int();
                    random.finish_lane();
                    [first, third]
                });
                let mut random = shared.lane(1);
                random.begin_item(1);
                let second = random.next_int();
                random.finish_lane();
                let [first, third] = handle.join().unwrap();
                [first, second, third]
            })
        });
        assert_eq!(got, expected);
    }

    /// A lane index claimed twice would give two gates one identity: each is
    /// excluded from the other's turn wait, so both take the same shared
    /// state and draw identical values. The second claim is refused, and the
    /// lanes that were claimed still draw the serial stream.
    #[test]
    fn a_lane_index_can_be_claimed_only_once() {
        let mut serial = LegacyRandom::new(3);
        let expected = [serial.next_int(), serial.next_int()];
        let shared = OrderedDraws::new(&LegacyRandom::new(3), 2);
        let mut first_lane = shared.lane(0);
        let duplicate = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| shared.lane(0)));
        assert!(duplicate.is_err(), "the second claim of lane 0 is refused");
        let mut second_lane = shared.lane(1);
        second_lane.begin_item(1);
        first_lane.begin_item(0);
        let first = first_lane.next_int();
        first_lane.finish_lane();
        let second = second_lane.next_int();
        second_lane.finish_lane();
        assert_eq!([first, second], expected);
        assert_eq!(shared.finish().next_int(), serial.next_int());
    }
}
