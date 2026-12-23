//! Scheduled block/fluid tick machinery for Java Edition 26.3. Type IDs identify
//! registry-owned types; each block/fluid registry uses its own LevelTicks.
//!
//! Bedrock status (not a phone-proven claim): the native
//! Bedrock block-tick engine (`src/block_tick.rs`,
//! `BlockTickEngine`) owns one `LevelTicks` per dimension as
//! its scheduled block/fluid tick container -- schedule,
//! first-wins dedup, due collection and drain all flow
//! through `ChunkTicks`/`LevelTicks`, and the old local
//! heap + dedup set there are deleted. `ScheduledTick`,
//! `TickPriority` and `TickTypeId` also serve the redstone
//! scheduler and feature_region; horizon-world's vendored
//! level drives the same containers (defer/wake, will-tick,
//! saved-tick pack/from_saved in chunk storage) and its
//! generation containers (`ProtoChunkTicks` schedule/pack/
//! count, `WorldGenTickAccess::schedule` in feature_region).
//! Surfaces with no production caller are compile-demoted:
//! `TickArea` area copy/clear, `LevelTicks::tick`/
//! `unpack_chunk`, `ChunkTicks::has_scheduled`/`unpack` and
//! the generation accessors below are `pub(crate)` in
//! production, public only under `test`/`test-support`;
//! heap-internal helpers are private. Parked honestly:
//! deferred-tick parking is not used by the native Bedrock
//! engine (only the vendored level defers), and area
//! copy/clear has no shipped caller (structure paste must
//! re-promote it deliberately).
mod generation;
pub use generation::{
    ProtoChunkTicks, TickContainerAccess, WorldGenTickAccess, WorldGenTickContainers,
};
mod heap;
mod index;
use crate::fast_hash::{FxHashMap, FxHashSet};
use crate::position::{BlockPos, ChunkPos};
use heap::Heap;
use index::DeadlineIndex;
use std::{cmp::Ordering, collections::VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TickTypeId(pub u32);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
#[repr(i8)]
pub enum TickPriority {
    ExtremelyHigh = -3,
    VeryHigh = -2,
    High = -1,
    #[default]
    Normal = 0,
    Low = 1,
    VeryLow = 2,
    ExtremelyLow = 3,
}
impl TickPriority {
    pub const fn by_value(value: i32) -> Self {
        match value {
            i32::MIN..=-3 => Self::ExtremelyHigh,
            -2 => Self::VeryHigh,
            -1 => Self::High,
            0 => Self::Normal,
            1 => Self::Low,
            2 => Self::VeryLow,
            3..=i32::MAX => Self::ExtremelyLow,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScheduledTick {
    pub kind: TickTypeId,
    pub pos: BlockPos,
    pub trigger_tick: i64,
    pub priority: TickPriority,
    pub sub_tick_order: i64,
}
impl ScheduledTick {
    pub fn drain_cmp(self, other: Self) -> Ordering {
        self.trigger_tick
            .cmp(&other.trigger_tick)
            .then_with(|| self.intra_cmp(other))
    }
    fn intra_cmp(self, other: Self) -> Ordering {
        self.intra_key().cmp(&other.intra_key())
    }
    fn intra_key(self) -> (TickPriority, i64) {
        (self.priority, self.sub_tick_order)
    }
    pub(crate) fn saved(self, game_time: i64) -> SavedTick {
        SavedTick {
            kind: self.kind,
            pos: self.pos,
            delay: self.trigger_tick.wrapping_sub(game_time) as i32,
            priority: self.priority,
        }
    }
    fn key(self) -> u128 {
        tick_key(self.kind, self.pos)
    }
}
/// Lossless dedup/membership key for a tick kind at a position: each
/// 32-bit field keeps its own slot, so full-range kinds and coordinates
/// never alias the way a Java 26/12/26-bit packed position would. The
/// tuple form hashed as three FxHasher steps (kind, x/z word, y) on
/// every schedule, poll, `has_scheduled` and will-tick lookup; the
/// packed `u128` hashes through `write_u128` in two steps, with the
/// x/z word first exactly as `BlockPos`'s own hash starts.
fn tick_key(kind: TickTypeId, pos: BlockPos) -> u128 {
    let xz = u64::from(pos.x as u32) | (u64::from(pos.z as u32) << 32);
    let kind_y = u64::from(kind.0) | (u64::from(pos.y as u32) << 32);
    (u128::from(kind_y) << 64) | u128::from(xz)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedTick {
    pub kind: TickTypeId,
    pub pos: BlockPos,
    pub delay: i32,
    pub priority: TickPriority,
}
impl SavedTick {
    fn unpack(self, game_time: i64, sub_tick_order: i64) -> ScheduledTick {
        ScheduledTick {
            kind: self.kind,
            pos: self.pos,
            trigger_tick: game_time.wrapping_add(i64::from(self.delay)),
            priority: self.priority,
            sub_tick_order,
        }
    }
}

/// Forget a tick key entirely: its membership entry and any duplicate
/// copy count. Area removal is position-based, so every copy of the
/// key leaves in the same pass and the count never outlives them.
/// `duplicate_keys` stays sorted by key (see `from_saved`), so the
/// count is found by binary search instead of scanning every entry
/// for every removed tick.
fn forget_key(
    positions: &mut FxHashSet<u128>,
    duplicate_keys: &mut Vec<(u128, usize)>,
    key: u128,
) {
    positions.remove(&key);
    if let Ok(index) = duplicate_keys.binary_search_by_key(&key, |&(duplicate, _)| duplicate) {
        duplicate_keys.remove(index);
    }
}

#[derive(Clone, Debug, Default)]
pub struct ChunkTicks {
    queue: Heap<ScheduledTick>,
    pending: Option<Vec<SavedTick>>,
    deferred: Vec<ScheduledTick>,
    positions: FxHashSet<u128>,
    /// Keys owned by more than one saved tick (saved lists unpack
    /// without deduplication), with their remaining copy count,
    /// sorted by key. `positions` holds each such key once, so
    /// without the count every poll had to scan the queue, deferred
    /// and pending lists to learn whether a polled key was still
    /// owned -- one duplicate pair made draining the whole chunk
    /// quadratic. The sort (once, in `from_saved`) lets poll and
    /// area removal binary-search the count instead of scanning
    /// every duplicate key for every tick. Empty in the common
    /// case, so a poll only pays an empty check; schedule and
    /// defer can never create a duplicate, only `from_saved` can.
    duplicate_keys: Vec<(u128, usize)>,
}
impl ChunkTicks {
    pub fn from_saved(ticks: Vec<SavedTick>) -> Self {
        let mut positions = FxHashSet::default();
        positions.reserve(ticks.len());
        let mut duplicates: FxHashMap<u128, usize> = FxHashMap::default();
        for tick in &ticks {
            let key = tick_key(tick.kind, tick.pos);
            if !positions.insert(key) {
                // First repeat is the second copy.
                *duplicates.entry(key).or_insert(1) += 1;
            }
        }
        // Hash-map iteration order is arbitrary; sorting the (usually
        // empty or tiny) duplicate list once here is what lets every
        // later poll binary-search it instead of scanning it whole.
        let mut duplicate_keys: Vec<(u128, usize)> = duplicates.into_iter().collect();
        duplicate_keys.sort_unstable_by_key(|&(key, _)| key);
        Self {
            positions,
            duplicate_keys,
            pending: Some(ticks),
            ..Self::default()
        }
    }
    fn peek(&self) -> Option<ScheduledTick> {
        self.queue.peek()
    }
    fn poll(&mut self) -> Option<ScheduledTick> {
        let tick = self.queue.pop(ScheduledTick::drain_cmp)?;
        let key = tick.key();
        // A duplicated saved key stays in `positions` until its last
        // copy polls: dropping it early made `has_scheduled` lie and
        // let a fresh schedule of the same kind/position in beside
        // the surviving duplicate. The sorted copy count answers
        // this in O(log duplicate keys) instead of scanning every
        // container -- or every duplicate key -- on each poll.
        // `remove` (not `swap_remove`) keeps the list sorted; it
        // runs once per duplicated key, when its last copy polls.
        let still_owned = match self
            .duplicate_keys
            .binary_search_by_key(&key, |&(duplicate, _)| duplicate)
        {
            Ok(index) if self.duplicate_keys[index].1 > 1 => {
                self.duplicate_keys[index].1 -= 1;
                true
            }
            Ok(index) => {
                self.duplicate_keys.remove(index);
                false
            }
            Err(_) => false,
        };
        if !still_owned {
            self.positions.remove(&key);
        }
        self.trim();
        Some(tick)
    }
    /// The queue and its position set give back what they no longer use: generation schedules thousands of
    /// ticks in a new chunk, and once they ran both kept their peak capacity for as long as the chunk stayed
    /// loaded. Shrinking keeps the queue's order. A small drained capacity is kept for reuse instead:
    /// freeing it made a chunk with a few recurring ticks deallocate and reallocate both containers on
    /// every schedule/poll cycle. The position set's usable capacity runs ahead of its entry count
    /// (hash-table load factor), so its retained bound is the larger of the two.
    fn trim(&mut self) {
        // The position set also holds the saved and deferred ticks not unpacked/woken yet.
        if self.pending.as_ref().is_some_and(|p| !p.is_empty()) || !self.deferred.is_empty() {
            return;
        }
        let len = self.queue.values.len();
        if len == 0 {
            // No queued, pending or deferred tick remains, so no
            // duplicate copy count may survive either; a burst-sized
            // count list gives its capacity back like the containers.
            self.duplicate_keys.clear();
            if self.duplicate_keys.capacity() > 64 {
                self.duplicate_keys.shrink_to_fit();
            }
            if self.queue.values.capacity() > 32 {
                self.queue.values = Vec::new();
            }
            if self.positions.capacity() > 64 {
                self.positions = FxHashSet::default();
            } else if !self.positions.is_empty() {
                // No queued, pending or deferred tick remains, so no key
                // may survive into the next schedule cycle.
                self.positions.clear();
            }
        } else if self.queue.values.capacity() >= 64 && len * 4 < self.queue.values.capacity() {
            self.queue.values.shrink_to(len * 2);
            self.positions.shrink_to(len * 2);
        }
    }
    /// First schedule wins for a type/position, irrespective of timing/priority.
    pub fn schedule(&mut self, tick: ScheduledTick) -> bool {
        if !self.positions.insert(tick.key()) {
            return false;
        }
        self.queue.push(tick, ScheduledTick::drain_cmp);
        true
    }
    /// Park a suppressed due tick without keeping it in the active heap.
    pub fn defer(&mut self, tick: ScheduledTick) -> bool {
        if !self.positions.insert(tick.key()) {
            return false;
        }
        self.deferred.push(tick);
        true
    }
    /// Move any parked deferred ticks back into the active heap.
    fn wake_deferred(&mut self) -> Option<ScheduledTick> {
        if self.deferred.is_empty() {
            return None;
        }
        self.queue.values.reserve(self.deferred.len());
        for tick in self.deferred.drain(..) {
            self.queue.push(tick, ScheduledTick::drain_cmp);
        }
        self.queue.peek()
    }
    fn has_scheduled_impl(&self, pos: BlockPos, kind: TickTypeId) -> bool {
        self.positions.contains(&tick_key(kind, pos))
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn has_scheduled(&self, pos: BlockPos, kind: TickTypeId) -> bool { self.has_scheduled_impl(pos, kind) }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn has_scheduled(&self, pos: BlockPos, kind: TickTypeId) -> bool { self.has_scheduled_impl(pos, kind) }
    pub fn count(&self) -> usize {
        self.queue.values.len() + self.pending.as_ref().map_or(0, Vec::len) + self.deferred.len()
    }
    /// Heap traversal order, as exposed by vanilla getAll, rather than sorted order.
    pub fn queued(&self) -> &[ScheduledTick] {
        &self.queue.values
    }
    /// Parked deferred ticks in this chunk.
    pub fn deferred(&self) -> &[ScheduledTick] {
        &self.deferred
    }
    /// Remove every tick at a matching position: queued, deferred and
    /// still-packed pending saved ticks alike. Skipping the pending list
    /// would let a cleared tick resurrect on unpack (or in the next pack).
    fn remove_if(&mut self, mut predicate: impl FnMut(BlockPos) -> bool) {
        self.queue.remove_if(
            |tick| {
                if !predicate(tick.pos) {
                    return false;
                }
                forget_key(&mut self.positions, &mut self.duplicate_keys, tick.key());
                true
            },
            ScheduledTick::drain_cmp,
        );
        self.deferred.retain(|&tick| {
            if predicate(tick.pos) {
                forget_key(&mut self.positions, &mut self.duplicate_keys, tick.key());
                false
            } else {
                true
            }
        });
        // A pending key cannot also be queued/deferred (schedule/defer
        // dedup through `positions`), so freeing it here is exact.
        let positions = &mut self.positions;
        let duplicate_keys = &mut self.duplicate_keys;
        if let Some(pending) = &mut self.pending {
            pending.retain(|tick| {
                if predicate(tick.pos) {
                    forget_key(positions, duplicate_keys, tick_key(tick.kind, tick.pos));
                    false
                } else {
                    true
                }
            });
        }
        self.trim();
    }
    pub fn pack(&self, game_time: i64) -> Vec<SavedTick> {
        let pending = self.pending.as_deref().unwrap_or_default();
        let mut saved = Vec::with_capacity(
            pending.len() + self.queue.values.len() + self.deferred.len(),
        );
        saved.extend_from_slice(pending);
        // Sort references instead of cloned ticks: the stable sort
        // keeps the same heap-then-deferred order for equal
        // sub-tick orders as sorting the clones did, while moving
        // only pointers and skipping the clone/extend reallocations
        // on every chunk save.
        let mut queued: Vec<&ScheduledTick> =
            Vec::with_capacity(self.queue.values.len() + self.deferred.len());
        queued.extend(self.queue.values.iter());
        queued.extend(self.deferred.iter());
        queued.sort_by_key(|t| t.sub_tick_order);
        saved.extend(queued.into_iter().map(|t| t.saved(game_time)));
        saved
    }
    fn unpack_impl(&mut self, game_time: i64) {
        if let Some(pending) = self.pending.take() {
            self.queue.values.reserve(pending.len());
            let mut order = (pending.len() as i32).wrapping_neg() as i64;
            for saved in pending {
                // Vanilla does not deduplicate a saved list during unpack.
                self.queue
                    .push(saved.unpack(game_time, order), ScheduledTick::drain_cmp);
                order = order.wrapping_add(1);
            }
        }
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn unpack(&mut self, game_time: i64) { self.unpack_impl(game_time) }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn unpack(&mut self, game_time: i64) { self.unpack_impl(game_time) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tick(kind: u32, x: i32, time: i64, priority: i32, order: i64) -> ScheduledTick {
        ScheduledTick {
            kind: TickTypeId(kind),
            pos: BlockPos::new(x, 64, 0),
            trigger_tick: time,
            priority: TickPriority::by_value(priority),
            sub_tick_order: order,
        }
    }
    fn level() -> LevelTicks {
        let mut level = LevelTicks::default();
        for x in -1..=2 {
            level
                .add_chunk(ChunkPos::new(x, 0), ChunkTicks::default())
                .unwrap();
        }
        level
    }
    /// A generation burst: thousands of ticks scheduled, some removed, then run. The trimmed queue keeps
    /// the heap order of an untrimmed one at every step (vanilla's getAll order), polls the same ticks, and
    /// gives its capacity back once drained.
    #[test]
    fn a_trimmed_queue_keeps_the_untrimmed_order_and_gives_memory_back() {
        let mut chunk = ChunkTicks::default();
        let mut plain: Heap<ScheduledTick> = Heap::default();
        let mut seed = 0x2545_f491_u32;
        let mut next = |n: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed % n
        };
        for order in 0..4000 {
            let t = tick(
                next(3),
                next(16) as i32 + 1000 * order as i32,
                next(40) as i64,
                next(7) as i32 - 3,
                order,
            );
            assert!(chunk.schedule(t));
            plain.push(t, ScheduledTick::drain_cmp);
        }
        let cut = |t: ScheduledTick| t.pos.x % 7 == 0;
        chunk.remove_if(|pos| pos.x % 7 == 0);
        plain.remove_if(cut, ScheduledTick::drain_cmp);
        assert_eq!(chunk.queued(), &plain.values[..]);
        while let Some(t) = chunk.poll() {
            assert_eq!(Some(t), plain.pop(ScheduledTick::drain_cmp));
            assert_eq!(chunk.queued(), &plain.values[..]);
            assert!(!chunk.has_scheduled(t.pos, t.kind));
        }
        assert!(plain.values.is_empty());
        assert_eq!(chunk.queue.values.capacity(), 0);
        assert_eq!(chunk.positions.capacity(), 0);
    }
    /// A chunk with a few recurring ticks reuses its drained containers
    /// instead of reallocating both on every schedule/poll cycle, while a
    /// generation-sized burst still gives all of its capacity back.
    #[test]
    fn a_small_drained_chunk_reuses_its_containers_but_a_burst_frees_them() {
        let mut chunk = ChunkTicks::default();
        for cycle in 0..2 {
            for x in 0..8 {
                assert!(chunk.schedule(tick(0, x, cycle, 0, i64::from(x))));
            }
            while chunk.poll().is_some() {}
            assert_eq!(chunk.count(), 0);
            // Retained for the next cycle, bounded, and with no stale
            // position keys: the same keys scheduled again above.
            assert!((1..=32).contains(&chunk.queue.values.capacity()));
            assert!((1..=64).contains(&chunk.positions.capacity()));
            assert!(chunk.positions.is_empty());
        }
        let queue_capacity = chunk.queue.values.capacity();
        let positions_capacity = chunk.positions.capacity();
        for x in 0..8 {
            assert!(chunk.schedule(tick(0, x, 2, 0, i64::from(x))));
        }
        assert_eq!(chunk.queue.values.capacity(), queue_capacity);
        assert_eq!(chunk.positions.capacity(), positions_capacity);

        let mut burst = ChunkTicks::default();
        for x in 0..2000 {
            assert!(burst.schedule(tick(0, x, 0, 0, i64::from(x))));
        }
        burst.remove_if(|_| true);
        assert_eq!(burst.count(), 0);
        assert_eq!(burst.queue.values.capacity(), 0);
        assert_eq!(burst.positions.capacity(), 0);
    }
    #[test]
    fn due_chunks_compete_by_priority_not_trigger_time() {
        let mut level = level();
        for tick in [
            tick(0, 0, 1, 3, 10),
            tick(1, 1, 2, -3, 11),
            tick(2, 16, 3, 0, 12),
        ] {
            assert_eq!(level.schedule(tick), ScheduleResult::Added);
        }
        assert_eq!(
            level.schedule(tick(0, 0, -100, -3, -10)),
            ScheduleResult::Duplicate
        );
        let mut ran = Vec::new();
        level
            .tick(10, 10, |_| true, |_, tick| ran.push(tick.kind.0))
            .unwrap();
        assert_eq!(ran, [2, 0, 1]);
        assert_eq!(level.count(), 0);
    }
    #[test]
    fn callback_scheduling_waits_until_the_next_collection() {
        let mut level = level();
        let original = tick(0, 0, 0, 0, 0);
        level.schedule(original);
        let mut ran = 0;
        level
            .tick(
                0,
                100,
                |_| true,
                |level, tick| {
                    ran += 1;
                    assert!(!level.will_tick_this_tick(tick.pos, tick.kind));
                    assert_eq!(level.schedule(tick), ScheduleResult::Added);
                    assert!(level.has_scheduled(tick.pos, tick.kind));
                },
            )
            .unwrap();
        assert_eq!(ran, 1);
        assert_eq!(level.count(), 1);
        level.tick(0, 100, |_| true, |_, _| ran += 1).unwrap();
        assert_eq!(ran, 2);
        assert_eq!(level.count(), 0);
    }
    #[test]
    fn dispatch_can_replace_the_head_of_a_deferred_chunk() {
        let mut level = level();
        let original = tick(0, 0, 0, 0, 0);
        let deferred = tick(1, 16, 0, 0, 1);
        let earlier = tick(2, 17, -1, -1, 2);
        assert_eq!(level.schedule(original), ScheduleResult::Added);
        assert_eq!(level.schedule(deferred), ScheduleResult::Added);

        level.begin_tick(0, 1, |_| true).unwrap();
        assert_eq!(level.next_tick().unwrap(), Some(original));
        assert_eq!(level.schedule(earlier), ScheduleResult::Added);
        assert!(!level.will_tick_this_tick(earlier.pos, earlier.kind));
        assert!(level.has_scheduled(earlier.pos, earlier.kind));
        assert_eq!(level.next_tick().unwrap(), None);
        level.finish_tick().unwrap();

        let mut ran = Vec::new();
        level
            .tick(0, 100, |_| true, |_, tick| ran.push(tick))
            .unwrap();
        assert_eq!(ran, [earlier, deferred]);
        assert_eq!(level.count(), 0);
    }
    /// Reference collection keeps only chunk IDs and looks up live heads
    /// for comparisons, as before caching. The deadline and JDK heap
    /// primitives are unchanged and shared between implementations.
    fn collect_with_live_heads(
        level: &mut LevelTicks,
        game_time: i64,
        maximum: i32,
        mut can_tick: impl FnMut(ChunkPos) -> bool,
    ) -> Vec<ScheduledTick> {
        let chunks = &mut level.chunks;
        let deadlines = &mut level.deadlines;
        let mut containers = Heap::<i64>::default();
        let compare = |chunks: &FxHashMap<i64, ChunkTicks>, a, b| {
            chunks[&a]
                .peek()
                .unwrap()
                .intra_cmp(chunks[&b].peek().unwrap())
        };
        deadlines.visit(|key, deadline| {
            if *deadline > game_time {
                return false;
            }
            let Some(head) = chunks.get(&key).and_then(ChunkTicks::peek) else {
                return true;
            };
            if head.trigger_tick > game_time {
                *deadline = head.trigger_tick;
                return false;
            }
            if !can_tick(ChunkPos::unpack(key)) {
                return false;
            }
            containers.push(key, |a, b| compare(chunks, a, b));
            true
        });
        let maximum = maximum.max(0) as usize;
        let mut to_run = Vec::new();
        while to_run.len() < maximum {
            let Some(key) = containers.pop(|a, b| compare(chunks, a, b)) else {
                break;
            };
            to_run.push(chunks.get_mut(&key).unwrap().poll().unwrap());
            let competing = containers.peek().and_then(|key| chunks[&key].peek());
            let chunk = chunks.get_mut(&key).unwrap();
            while to_run.len() < maximum {
                let Some(head) = chunk.peek() else {
                    break;
                };
                if head.trigger_tick > game_time
                    || competing.is_some_and(|other| head.intra_cmp(other) == Ordering::Greater)
                {
                    break;
                }
                to_run.push(chunk.poll().unwrap());
            }
            if let Some(head) = chunk.peek() {
                if head.trigger_tick <= game_time && to_run.len() < maximum {
                    containers.push(key, |a, b| compare(chunks, a, b));
                } else {
                    deadlines.put(key, head.trigger_tick);
                }
            }
        }
        for key in containers.values {
            deadlines.put(key, chunks[&key].peek().unwrap().trigger_tick);
        }
        to_run
    }
    #[test]
    fn cached_heads_match_live_head_collection_with_equal_keys() {
        for seed in 1..=16u32 {
            let mut state = seed;
            let mut next = |n: u32| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state % n
            };
            let mut actual = LevelTicks::default();
            for x in -20..=20 {
                let pos = ChunkPos::new(x, 0);
                // Each saved head unpacks with the same intra-order key.
                // Other ticks become due later and compete across chunks.
                let saved = tick(0, x * 16, -2, 0, 0).saved(0);
                actual
                    .add_chunk(pos, ChunkTicks::from_saved(vec![saved]))
                    .unwrap();
                actual.unpack_chunk(pos, 0);
                for slot in 1..=next(12) as i32 {
                    let scheduled = tick(
                        0,
                        x * 16 + slot,
                        i64::from(next(7)) - 1,
                        next(7) as i32 - 3,
                        i64::from(next(5)) - 2,
                    );
                    assert_eq!(actual.schedule(scheduled), ScheduleResult::Added);
                }
            }
            let mut reference = LevelTicks {
                chunks: actual.chunks.clone(),
                deadlines: actual.deadlines.clone(),
                total_ticks: actual.count(),
                ..LevelTicks::default()
            };

            for (step, time) in [-2, -2, -1, 0, 1, 2, 3, 4, 5, 6].into_iter().enumerate() {
                let (maximum, blocked) = match (step, time) {
                    (0, _) => (-((seed % 2) as i32), 10),
                    (_, 6) => (i32::MAX, 10),
                    _ => (1 + next(24) as i32, next(10) as i32),
                };
                let can_tick = |pos: ChunkPos| pos.x.rem_euclid(10) != blocked;
                let expected = collect_with_live_heads(&mut reference, time, maximum, can_tick);
                let mut ran = Vec::new();
                actual
                    .tick(time, maximum, can_tick, |_, tick| ran.push(tick))
                    .unwrap();
                assert_eq!(ran, expected, "seed {seed}, step {step}, time {time}");
            }
            assert_eq!(actual.count(), 0);
        }
    }
    #[test]
    fn pending_ticks_keep_list_order_and_java_time_overflow() {
        let a = tick(0, 0, i64::MAX, -9, 10).saved(i64::MIN);
        assert_eq!(a.delay, -1);
        let b = SavedTick {
            delay: 1,
            kind: TickTypeId(1),
            ..a
        };
        let mut chunk = ChunkTicks::from_saved(vec![a, b, a]);
        assert_eq!(chunk.count(), 3);
        assert!(chunk.peek().is_none());
        assert!(!chunk.schedule(tick(0, 0, 100, 0, 0)));
        chunk.unpack(i64::MAX);
        assert_eq!(chunk.count(), 3);
        assert_eq!(chunk.poll().unwrap().trigger_tick, i64::MIN);
        assert_eq!(chunk.poll().unwrap().sub_tick_order, -3);
        assert_eq!(chunk.poll().unwrap().sub_tick_order, -1);
        chunk.unpack(0);
        assert_eq!(chunk.count(), 0);
    }
    /// Saved duplicates share one dedup key: polling the first copy
    /// must not free the key while the second copy is still queued or
    /// pending, or `has_scheduled` lies and a fresh schedule of the
    /// same kind/position slips in beside the survivor. The same holds
    /// for the collection's will-tick set. A unique tick polled from a
    /// duplicate-holding chunk still frees its own key at once.
    #[test]
    fn duplicate_saved_ticks_keep_their_key_until_the_last_copy_polls() {
        let a = tick(0, 0, 5, 0, 0).saved(0);
        let b = tick(1, 1, 5, 0, 1).saved(0);
        let a_pos = BlockPos::new(0, 64, 0);
        let b_pos = BlockPos::new(1, 64, 0);

        let mut chunk = ChunkTicks::from_saved(vec![a, b, a]);
        chunk.unpack(0);
        assert_eq!(chunk.poll().unwrap().kind, TickTypeId(0));
        assert!(chunk.has_scheduled(a_pos, TickTypeId(0)));
        assert!(!chunk.schedule(tick(0, 0, 5, 0, 10)));
        assert_eq!(chunk.poll().unwrap().kind, TickTypeId(1));
        assert!(!chunk.has_scheduled(b_pos, TickTypeId(1)));
        assert!(chunk.has_scheduled(a_pos, TickTypeId(0)));
        assert_eq!(chunk.poll().unwrap().kind, TickTypeId(0));
        assert!(!chunk.has_scheduled(a_pos, TickTypeId(0)));
        assert!(chunk.schedule(tick(0, 0, 5, 0, 11)));
        assert_eq!(chunk.count(), 1);

        // Duplicates still pending: polling the queued unique tick
        // frees only its own key.
        let mut chunk = ChunkTicks::from_saved(vec![a, a]);
        assert!(chunk.schedule(tick(2, 2, 5, 0, 0)));
        assert_eq!(chunk.poll().unwrap().kind, TickTypeId(2));
        assert!(chunk.has_scheduled(a_pos, TickTypeId(0)));
        assert!(!chunk.schedule(tick(0, 0, 6, 0, 1)));
        assert!(chunk.schedule(tick(2, 2, 6, 0, 2)));

        let mut level = LevelTicks::default();
        level
            .add_chunk(ChunkPos::new(0, 0), ChunkTicks::from_saved(vec![a, b, a]))
            .unwrap();
        level.unpack_chunk(ChunkPos::new(0, 0), 0);
        level.begin_tick(5, 10, |_| true).unwrap();
        assert!(level.will_tick_this_tick(a_pos, TickTypeId(0)));
        assert_eq!(level.next_tick().unwrap().unwrap().kind, TickTypeId(0));
        assert!(level.will_tick_this_tick(a_pos, TickTypeId(0)));
        assert_eq!(level.next_tick().unwrap().unwrap().kind, TickTypeId(1));
        assert!(!level.will_tick_this_tick(b_pos, TickTypeId(1)));
        assert!(level.will_tick_this_tick(a_pos, TickTypeId(0)));
        assert_eq!(level.next_tick().unwrap().unwrap().kind, TickTypeId(0));
        assert!(!level.will_tick_this_tick(a_pos, TickTypeId(0)));
        assert_eq!(level.next_tick().unwrap(), None);
        level.finish_tick().unwrap();
    }
    /// The duplicate copy count, not a container scan, decides when a
    /// duplicated saved key is freed: polling unique ticks beside the
    /// duplicates leaves the count untouched, each duplicate copy
    /// decrements it, the last copy frees the key, and clearing the
    /// position forgets the count with every copy at once.
    #[test]
    fn duplicate_copy_count_tracks_poll_and_clear_until_the_last_copy() {
        let a = tick(0, 0, 5, 0, 0).saved(0);
        let b = tick(1, 1, 5, 0, 1).saved(0);
        let c = tick(2, 2, 5, 0, 2).saved(0);
        let a_key = tick_key(TickTypeId(0), BlockPos::new(0, 64, 0));

        let mut chunk = ChunkTicks::from_saved(vec![a, b, a, c, a]);
        assert_eq!(chunk.duplicate_keys, [(a_key, 3)]);
        // A unique queued tick polls without touching the count,
        // while the still-pending duplicates keep their key.
        assert!(chunk.schedule(tick(3, 3, 5, 0, 3)));
        assert_eq!(chunk.poll().unwrap().kind, TickTypeId(3));
        assert_eq!(chunk.duplicate_keys, [(a_key, 3)]);
        assert!(chunk.has_scheduled(BlockPos::new(0, 64, 0), TickTypeId(0)));

        chunk.unpack(0);
        // List order becomes sub-tick order: a, b, a, c, a.
        assert_eq!(chunk.poll().unwrap().kind, TickTypeId(0));
        assert_eq!(chunk.duplicate_keys, [(a_key, 2)]);
        assert!(!chunk.schedule(tick(0, 0, 5, 0, 10)));
        assert_eq!(chunk.poll().unwrap().kind, TickTypeId(1));
        assert_eq!(chunk.duplicate_keys, [(a_key, 2)]);
        assert_eq!(chunk.poll().unwrap().kind, TickTypeId(0));
        assert_eq!(chunk.duplicate_keys, [(a_key, 1)]);
        assert!(chunk.has_scheduled(BlockPos::new(0, 64, 0), TickTypeId(0)));
        assert_eq!(chunk.poll().unwrap().kind, TickTypeId(2));
        assert_eq!(chunk.poll().unwrap().kind, TickTypeId(0));
        assert!(chunk.duplicate_keys.is_empty());
        assert!(!chunk.has_scheduled(BlockPos::new(0, 64, 0), TickTypeId(0)));
        assert!(chunk.schedule(tick(0, 0, 5, 0, 11)));
        assert_eq!(chunk.count(), 1);

        // Clearing the duplicated position while still pending
        // forgets the count and frees the key for a fresh schedule,
        // leaving the unique tick beside it untouched.
        let mut chunk = ChunkTicks::from_saved(vec![a, a, b]);
        assert_eq!(chunk.duplicate_keys, [(a_key, 2)]);
        chunk.remove_if(|pos| pos.x == 0);
        assert!(chunk.duplicate_keys.is_empty());
        assert_eq!(chunk.count(), 1);
        assert!(chunk.has_scheduled(BlockPos::new(1, 64, 0), TickTypeId(1)));
        assert!(chunk.schedule(tick(0, 0, 5, 0, 12)));
        assert_eq!(chunk.count(), 2);
    }
    /// Many duplicated keys at once: the copy-count list is sorted
    /// by key from `from_saved` on, stays sorted as polls decrement
    /// and finally remove entries (the binary search in `poll` and
    /// `forget_key` depends on it), each key is freed only by its
    /// last copy, and area removal forgets exactly the cleared
    /// positions' counts.
    #[test]
    fn many_duplicate_keys_stay_sorted_and_free_on_the_last_copy() {
        fn sorted(chunk: &ChunkTicks) -> bool {
            chunk.duplicate_keys.windows(2).all(|w| w[0].0 < w[1].0)
        }
        let mut saved = Vec::new();
        let mut order = 0;
        for _ in 0..2 {
            for kind in (0..64u32).rev() {
                saved.push(tick(kind, kind as i32, 5, 0, order).saved(0));
                order += 1;
            }
        }
        let mut chunk = ChunkTicks::from_saved(saved.clone());
        assert_eq!(chunk.duplicate_keys.len(), 64);
        assert!(sorted(&chunk));
        assert!(chunk.duplicate_keys.iter().all(|&(_, count)| count == 2));

        chunk.unpack(0);
        // First copies poll in list order; every key stays owned.
        for kind in (0..64u32).rev() {
            assert_eq!(chunk.poll().unwrap().kind, TickTypeId(kind));
            assert!(chunk.has_scheduled(BlockPos::new(kind as i32, 64, 0), TickTypeId(kind)));
        }
        assert_eq!(chunk.duplicate_keys.len(), 64);
        assert!(sorted(&chunk));
        assert!(chunk.duplicate_keys.iter().all(|&(_, count)| count == 1));
        // Second copies free their keys one by one.
        for (polled, kind) in (0..64u32).rev().enumerate() {
            assert_eq!(chunk.poll().unwrap().kind, TickTypeId(kind));
            assert!(!chunk.has_scheduled(BlockPos::new(kind as i32, 64, 0), TickTypeId(kind)));
            assert_eq!(chunk.duplicate_keys.len(), 63 - polled);
            assert!(sorted(&chunk));
        }
        assert_eq!(chunk.count(), 0);
        assert!(chunk.schedule(tick(7, 7, 5, 0, 0)));

        // Clearing a band of still-pending duplicates forgets only
        // those counts and frees only those keys.
        let mut chunk = ChunkTicks::from_saved(saved);
        chunk.remove_if(|pos| (10..20).contains(&pos.x));
        assert_eq!(chunk.duplicate_keys.len(), 54);
        assert!(sorted(&chunk));
        assert_eq!(chunk.count(), 128 - 20);
        for kind in 0..64u32 {
            let pos = BlockPos::new(kind as i32, 64, 0);
            assert_eq!(
                chunk.has_scheduled(pos, TickTypeId(kind)),
                !(10..20).contains(&(kind as i32))
            );
        }
        assert!(chunk.schedule(tick(10, 10, 5, 0, 0)));
        assert!(!chunk.schedule(tick(30, 30, 5, 0, 0)));
    }
    /// Packing for chunk storage keeps still-pending saved ticks first
    /// in list order, then queued and deferred ticks by sub-tick
    /// order; equal sub-tick orders keep heap-then-deferred order
    /// (the stable sort over references must not reshuffle ties,
    /// because list position becomes the sub-tick order on reload).
    #[test]
    fn pack_keeps_pending_first_and_stable_sub_tick_order() {
        let pending = vec![
            tick(9, 9, 30, 0, 99).saved(10),
            tick(8, 8, 25, 0, 98).saved(10),
        ];
        let mut chunk = ChunkTicks::from_saved(pending.clone());
        // Heap order is [kind 1, kind 0, kind 2]: kind 1 (trigger 50)
        // sifts above kind 0 (trigger 100), both at sub-tick order 5.
        assert!(chunk.schedule(tick(0, 0, 100, 0, 5)));
        assert!(chunk.schedule(tick(1, 1, 50, 0, 5)));
        assert!(chunk.schedule(tick(2, 2, 60, 0, 3)));
        assert!(chunk.defer(tick(3, 3, 70, 0, 5)));
        assert!(chunk.defer(tick(4, 4, 80, 0, 4)));

        let packed = chunk.pack(10);
        assert_eq!(&packed[..2], &pending[..]);
        assert_eq!(
            packed[2..].iter().map(|t| t.kind.0).collect::<Vec<_>>(),
            [2, 4, 1, 0, 3]
        );
        assert_eq!(
            packed[2..].iter().map(|t| t.delay).collect::<Vec<_>>(),
            [50, 70, 40, 90, 60]
        );
        // Packing is read-only and repeatable.
        assert_eq!(chunk.count(), 7);
        assert_eq!(chunk.pack(10), packed);
    }
    /// The packed dedup key must stay lossless at every field extreme:
    /// a narrower pack (Java's 26/12/26-bit position) would alias
    /// distinct ticks into false duplicates. Each single-field change
    /// from the base key, including sign and width boundaries, is a
    /// different key, and the chunk dedup built on it rejects only the
    /// exact kind/position pair.
    #[test]
    fn packed_tick_keys_are_lossless_at_field_extremes() {
        let base = tick_key(TickTypeId(0), BlockPos::new(0, 0, 0));
        assert_eq!(base, 0);
        // Exact slot layout: x/z in the low word, kind/y in the high.
        assert_eq!(
            tick_key(TickTypeId(1), BlockPos::new(-1, 2, 3)),
            (u128::from(1u64 | (2u64 << 32)) << 64)
                | u128::from(0xffff_ffffu64 | (3u64 << 32))
        );
        let mut keys = FxHashSet::default();
        assert!(keys.insert(base));
        for kind in [1, u32::MAX] {
            assert!(keys.insert(tick_key(TickTypeId(kind), BlockPos::new(0, 0, 0))));
        }
        for value in [1, -1, i32::MIN, i32::MAX, 1 << 26, -(1 << 26), 1 << 12] {
            for pos in [
                BlockPos::new(value, 0, 0),
                BlockPos::new(0, value, 0),
                BlockPos::new(0, 0, value),
            ] {
                assert!(
                    keys.insert(tick_key(TickTypeId(0), pos)),
                    "key aliased for {pos:?}"
                );
            }
        }

        let extreme = ScheduledTick {
            kind: TickTypeId(u32::MAX),
            pos: BlockPos::new(i32::MIN, i32::MAX, -1),
            ..tick(0, 0, 5, 0, 0)
        };
        let mut chunk = ChunkTicks::default();
        assert!(chunk.schedule(extreme));
        assert!(!chunk.schedule(extreme));
        // Differing only in kind, only in y, or only in the sign of x
        // is a different tick, not a duplicate.
        assert!(chunk.schedule(ScheduledTick {
            kind: TickTypeId(0),
            ..extreme
        }));
        assert!(chunk.schedule(ScheduledTick {
            pos: BlockPos::new(i32::MIN, i32::MIN, -1),
            ..extreme
        }));
        assert!(chunk.has_scheduled(extreme.pos, extreme.kind));
        assert!(!chunk.has_scheduled(
            BlockPos::new(i32::MAX, i32::MAX, -1),
            extreme.kind
        ));
        assert_eq!(chunk.count(), 3);
    }
    #[test]
    fn add_chunk_rejects_a_deferred_tick_from_another_chunk() {
        // Deferred ticks are registered under the chunk key on wake, so a
        // foreign deferred tick must fail the same WrongChunk check the
        // queued and pending ticks already pass through.
        let mut foreign = ChunkTicks::default();
        assert!(foreign.defer(tick(0, 16, 5, 0, 0)));
        let mut level = LevelTicks::default();
        assert_eq!(
            level.add_chunk(ChunkPos::new(0, 0), foreign),
            Err(TickError::WrongChunk)
        );
        assert!(level.chunk(ChunkPos::new(0, 0)).is_none());

        // The same deferred tick is accepted in its own chunk and runs
        // after waking.
        let mut own = ChunkTicks::default();
        assert!(own.defer(tick(0, 16, 5, 0, 0)));
        level.add_chunk(ChunkPos::new(1, 0), own).unwrap();
        level.wake_deferred();
        let mut ran = Vec::new();
        level
            .tick(5, 10, |_| true, |_, tick| ran.push(tick.pos))
            .unwrap();
        assert_eq!(ran, [BlockPos::new(16, 64, 0)]);
    }
    #[test]
    fn disabled_and_removed_chunks_retain_their_queue() {
        let mut level = level();
        level.schedule(tick(0, 0, 0, 0, 0));
        level
            .tick(10, 10, |_| false, |_, _| panic!("disabled chunk ran"))
            .unwrap();
        let chunk = level.remove_chunk(ChunkPos::new(0, 0)).unwrap();
        assert_eq!(chunk.count(), 1);
        assert_eq!(
            level.schedule(tick(1, 0, 0, 0, 0)),
            ScheduleResult::MissingChunk
        );
        level.add_chunk(ChunkPos::new(0, 0), chunk).unwrap();
        let mut ran = Vec::new();
        level
            .tick(10, 1, |_| true, |_, tick| ran.push(tick))
            .unwrap();
        assert_eq!(ran, [tick(0, 0, 0, 0, 0)]);
    }
    #[test]
    fn collection_guards_and_membership_survive_area_mutation() {
        let mut level = level();
        level.schedule(tick(0, 0, 0, 0, 0));
        level.schedule(tick(1, 1, 0, 0, 1));
        level.begin_tick(0, 10, |_| true).unwrap();
        assert_eq!(
            level.begin_tick(0, 10, |_| true),
            Err(TickError::AlreadyCollecting)
        );
        assert_eq!(level.finish_tick(), Err(TickError::TicksRemain));
        assert_eq!(level.next_tick().unwrap().unwrap().kind, TickTypeId(0));
        let probe = BlockPos::new(1, 64, 0);
        assert!(level.will_tick_this_tick(probe, TickTypeId(1)));
        level.clear_area(TickArea::new(probe, probe));
        // Preserve vanilla's stale lazily built set until cleanup.
        assert!(level.will_tick_this_tick(probe, TickTypeId(1)));
        assert!(level.next_tick().unwrap().is_none());
        level.finish_tick().unwrap();
        assert!(!level.will_tick_this_tick(probe, TickTypeId(1)));
        assert_eq!(level.next_tick(), Err(TickError::NotCollecting));
    }
    #[test]
    fn copying_active_ticks_preserves_relative_order_and_wraps() {
        let mut level = level();
        level.schedule(tick(0, 0, 0, 0, i64::MAX - 1));
        level.schedule(tick(1, 1, 0, 0, i64::MAX));
        level.begin_tick(0, 10, |_| true).unwrap();
        level.next_tick().unwrap();
        level.copy_area(
            TickArea::new(BlockPos::new(0, 64, 0), BlockPos::new(1, 64, 0)),
            BlockPos::new(16, 0, 0),
        );
        let copied = level.chunk(ChunkPos::new(1, 0)).unwrap().queued();
        assert_eq!(copied.len(), 2);
        assert_eq!(copied[0].sub_tick_order, i64::MIN);
        assert_eq!(copied[1].sub_tick_order, i64::MIN + 1);
        while level.next_tick().unwrap().is_some() {}
        level.finish_tick().unwrap();
    }
    #[test]
    fn skipped_begin_tick_matches_unskipped_across_mixed_and_unloaded_ticks() {
        for seed in 1..=8u32 {
            let mut state = seed.wrapping_mul(0x9e37_79b9);
            let mut next = |n: u32| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state % n
            };
            let mut actual = LevelTicks::default();
            for x in -12..=12 {
                let pos = ChunkPos::new(x, 0);
                actual.add_chunk(pos, ChunkTicks::default()).unwrap();
                for slot in 0..next(5) as i32 {
                    // Spread deadlines across overdue, due, and far-future gaps.
                    let trigger = match next(4) {
                        0 => -5 + i64::from(next(3)),
                        1 => 10 + i64::from(next(3)),
                        2 => 30 + i64::from(next(3)),
                        _ => 60 + i64::from(next(3)),
                    };
                    let scheduled = tick(
                        next(2),
                        x * 16 + slot,
                        trigger,
                        next(7) as i32 - 3,
                        i64::from(x * 16 + slot),
                    );
                    assert_eq!(actual.schedule(scheduled), ScheduleResult::Added);
                }
            }
            let mut reference = LevelTicks {
                chunks: actual.chunks.clone(),
                deadlines: actual.deadlines.clone(),
                total_ticks: actual.count(),
                ..LevelTicks::default()
            };

            // Step through time including empty future-only gaps and flipping
            // can_tick from false to true on overdue ticks.
            for (step, time) in (-10..=70).enumerate() {
                let allow_all = step % 5 == 4 || time >= 65;
                let blocked_mod = (step as i32) % 4;
                let can_tick = |pos: ChunkPos| allow_all || pos.x.rem_euclid(4) != blocked_mod;
                let mut ref_can_tick_calls = 0usize;
                let expected = collect_with_live_heads(&mut reference, time, 12, |pos| {
                    ref_can_tick_calls += 1;
                    can_tick(pos)
                });
                let mut act_can_tick_calls = 0usize;
                let mut ran = Vec::new();
                actual
                    .tick(
                        time,
                        12,
                        |pos| {
                            act_can_tick_calls += 1;
                            can_tick(pos)
                        },
                        |_, tick| ran.push(tick),
                    )
                    .unwrap();
                assert_eq!(ran, expected, "seed {seed}, step {step}, time {time}");
                assert_eq!(
                    act_can_tick_calls, ref_can_tick_calls,
                    "can_tick call count mismatch at seed {seed}, time {time}"
                );
            }
            assert_eq!(actual.count(), 0);
            assert!(!actual.deadlines.has_due(i64::MAX));
        }
    }
    #[test]
    fn deadline_bound_tracks_mutations_and_resets_when_emptied() {
        let mut level = level();
        assert!(!level.deadlines.has_due(i64::MAX));

        // Fast-skip still enforces collecting state machine.
        level
            .begin_tick(0, 10, |_| panic!("can_tick called on empty"))
            .unwrap();
        assert_eq!(
            level.begin_tick(0, 10, |_| true),
            Err(TickError::AlreadyCollecting)
        );
        assert_eq!(level.next_tick().unwrap(), None);
        level.finish_tick().unwrap();

        // Scheduling an earlier tick lowers the due threshold (including chunk (0,0) whose key is 0).
        assert_eq!(
            level.schedule(tick(0, 16, 100, 0, 0)),
            ScheduleResult::Added
        );
        assert!(!level.deadlines.has_due(99));
        assert!(level.deadlines.has_due(100));

        assert_eq!(level.schedule(tick(0, 0, 50, 0, 1)), ScheduleResult::Added);
        assert!(!level.deadlines.has_due(49));
        assert!(level.deadlines.has_due(50));

        // Unpacking a chunk with an even earlier saved tick lowers the due threshold.
        let saved = SavedTick {
            kind: TickTypeId(1),
            pos: BlockPos::new(-16, 64, 0),
            delay: 20,
            priority: TickPriority::Normal,
        };
        level.remove_chunk(ChunkPos::new(-1, 0));
        level
            .add_chunk(ChunkPos::new(-1, 0), ChunkTicks::from_saved(vec![saved]))
            .unwrap();
        // Still packed, so future ticks before 50 remain skippable.
        assert!(!level.deadlines.has_due(49));
        level.unpack_chunk(ChunkPos::new(-1, 0), 10);
        assert!(!level.deadlines.has_due(29));
        assert!(level.deadlines.has_due(30));

        // Clearing all ticks empties the deadline index so even i64::MAX is skipped.
        level.clear_area(TickArea::new(
            BlockPos::new(-32, 64, 0),
            BlockPos::new(32, 64, 0),
        ));
        assert!(!level.deadlines.has_due(i64::MAX));
    }
    #[test]
    fn remove_recovers_fast_skip_within_at_most_one_scan() {
        let mut level = level();
        // Chunk (0, 0) (key 0) holds the earliest deadline at t=10; chunk (1, 0) at t=100.
        assert_eq!(level.schedule(tick(0, 0, 10, 0, 0)), ScheduleResult::Added);
        assert_eq!(
            level.schedule(tick(0, 16, 100, 0, 1)),
            ScheduleResult::Added
        );
        assert!(level.deadlines.has_due(10));

        // Removing the minimum-deadline chunk must never trigger future ticks or can_tick,
        // and after at most one future tick pass all remaining future ticks up to t=99 skip.
        level.remove_chunk(ChunkPos::new(0, 0)).unwrap();
        let mut ran = 0;
        level
            .tick(50, 10, |_| panic!("future chunk checked"), |_, _| ran += 1)
            .unwrap();
        assert_eq!(ran, 0);
        assert!(!level.deadlines.has_due(50));
        assert!(!level.deadlines.has_due(99));
        assert!(level.deadlines.has_due(100));

        // Same observable bound directly on DeadlineIndex, including removing a non-zero min key.
        let mut index = DeadlineIndex::default();
        index.put(1, 20);
        index.put(2, 200);
        index.put(3, 150);
        index.remove(1);
        let mut scans = 0usize;
        if index.has_due(50) {
            scans += 1;
            let mut visited = 0usize;
            index.visit(|_, deadline| {
                visited += 1;
                *deadline <= 50
            });
            assert_eq!(visited, 2);
        }
        assert!(scans <= 1);
        assert!(!index.has_due(149));
        assert!(index.has_due(150));
    }
    #[test]
    fn signed_i64_deadline_boundaries() {
        let mut level = level();
        assert!(!level.deadlines.has_due(i64::MIN));
        assert!(!level.deadlines.has_due(i64::MAX));

        // i64::MAX deadline is only due at i64::MAX.
        assert_eq!(
            level.schedule(tick(0, 0, i64::MAX, 0, 0)),
            ScheduleResult::Added
        );
        assert!(!level.deadlines.has_due(i64::MAX - 1));
        assert!(level.deadlines.has_due(i64::MAX));

        // Negative deadline and negative game_time.
        assert_eq!(
            level.schedule(tick(1, 16, -100, 0, 1)),
            ScheduleResult::Added
        );
        assert!(!level.deadlines.has_due(-101));
        assert!(level.deadlines.has_due(-100));

        // i64::MIN deadline is due at i64::MIN.
        assert_eq!(
            level.schedule(tick(2, 32, i64::MIN, 0, 2)),
            ScheduleResult::Added
        );
        assert!(level.deadlines.has_due(i64::MIN));

        let mut ran = Vec::new();
        level
            .tick(i64::MIN, 10, |_| true, |_, t| ran.push(t.kind.0))
            .unwrap();
        assert_eq!(ran, [2]);
        assert!(!level.deadlines.has_due(-101));
        assert!(level.deadlines.has_due(-100));

        ran.clear();
        level
            .tick(-100, 10, |_| true, |_, t| ran.push(t.kind.0))
            .unwrap();
        assert_eq!(ran, [1]);
        assert!(!level.deadlines.has_due(i64::MAX - 1));
        assert!(level.deadlines.has_due(i64::MAX));

        ran.clear();
        level
            .tick(i64::MAX, 10, |_| true, |_, t| ran.push(t.kind.0))
            .unwrap();
        assert_eq!(ran, [0]);
        assert!(!level.deadlines.has_due(i64::MAX));
    }
    #[test]
    #[ignore]
    fn benchmark_future_only_deadline_scans() {
        const WIDTH: i32 = 100;
        const CHUNKS: i32 = WIDTH * WIDTH;
        const GAME_TIME: i64 = 100;
        const STEPS_PER_SAMPLE: usize = 16_384;
        const REPEATS: usize = 7;

        let mut level = LevelTicks::default();
        for index in 0..CHUNKS {
            let pos = ChunkPos::new(index % WIDTH - WIDTH / 2, index / WIDTH - WIDTH / 2);
            level.add_chunk(pos, ChunkTicks::default()).unwrap();
            let future = ScheduledTick {
                kind: TickTypeId(0),
                pos: BlockPos::new(pos.x * 16, 64, pos.z * 16),
                trigger_tick: GAME_TIME + 100 + i64::from(index % 20),
                priority: TickPriority::Normal,
                sub_tick_order: i64::from(index),
            };
            assert_eq!(level.schedule(future), ScheduleResult::Added);
        }

        // Warmup
        for _ in 0..64 {
            level
                .tick(
                    GAME_TIME,
                    65_536,
                    |_| true,
                    |_, _| panic!("future tick ran"),
                )
                .unwrap();
        }

        let mut samples = Vec::with_capacity(REPEATS);
        for _ in 0..REPEATS {
            let mut can_tick_calls = 0usize;
            let start = std::time::Instant::now();
            for _ in 0..STEPS_PER_SAMPLE {
                level
                    .tick(
                        GAME_TIME,
                        65_536,
                        |_| {
                            can_tick_calls += 1;
                            true
                        },
                        |_, _| panic!("future tick ran"),
                    )
                    .unwrap();
            }
            let elapsed_ns = start.elapsed().as_secs_f64() * 1e9;
            assert_eq!(can_tick_calls, 0);
            assert_eq!(level.count(), CHUNKS as usize);
            samples.push(elapsed_ns / STEPS_PER_SAMPLE as f64);
        }

        let mut sorted = samples.clone();
        sorted.sort_unstable_by(f64::total_cmp);
        let median = sorted[REPEATS / 2];
        let mut deviations: Vec<f64> = samples.iter().map(|s| (s - median).abs()).collect();
        deviations.sort_unstable_by(f64::total_cmp);
        let mad = deviations[REPEATS / 2];
        let mad_pct = if median > 0.0 {
            (mad / median) * 100.0
        } else {
            0.0
        };
        println!(
            "future_only ({CHUNKS} chunks, {STEPS_PER_SAMPLE} steps/sample, {REPEATS} samples): median {median:.2} ns/step, MAD {mad:.2} ns/step, MAD/median {mad_pct:.2}%, samples={samples:?}"
        );
    }
    #[test]
    fn defer_marks_dequeue_dirty_removes_from_already_run_and_skips_due_budget() {
        let mut level = level();
        let mut t = tick(0, 0, 5, 0, 1);
        assert_eq!(level.schedule(t), ScheduleResult::Added);
        assert!(level.drain_dirty_chunks().any(|c| c == ChunkPos::new(0, 0)));
        // Polling marks the chunk dirty even when the tick is consumed without re-insert.
        level.begin_tick(5, 10, |_| true).unwrap();
        let polled = level.next_tick().unwrap().unwrap();
        assert_eq!(polled, t);
        assert!(level.drain_dirty_chunks().any(|c| c == ChunkPos::new(0, 0)));
        // Deferring removes the old copy from already_run and parks it without taking due slots.
        t.trigger_tick = 25;
        assert_eq!(level.defer(t), ScheduleResult::Added);
        assert!(level.drain_dirty_chunks().any(|c| c == ChunkPos::new(0, 0)));
        level.copy_area(TickArea::new(t.pos, t.pos), BlockPos::new(16, 0, 0));
        assert_eq!(
            level.chunk(ChunkPos::new(1, 0)).unwrap().queued(),
            &[ScheduledTick {
                pos: BlockPos::new(16, 64, 0),
                trigger_tick: 25,
                sub_tick_order: 2,
                ..t
            }]
        );
        level.finish_tick().unwrap();
        let _ = level.drain_dirty_chunks().count();
        // Parked ticks take 0 due slots and do not dirty chunks on subsequent ticks until woken;
        // only the cloned copy in chunk (1, 0) runs at tick 30.
        let mut ran = 0;
        level.tick(30, 10, |_| true, |_, _| ran += 1).unwrap();
        assert_eq!(ran, 1);
        assert_eq!(
            level.drain_dirty_chunks().collect::<Vec<_>>(),
            [ChunkPos::new(1, 0)]
        );
        level.wake_deferred();
        level.tick(30, 10, |_| true, |_, _| ran += 1).unwrap();
        assert_eq!(ran, 2);
    }
    #[test]
    fn clear_area_removes_pending_saved_ticks_before_unpack() {
        let mut level = LevelTicks::default();
        let saved = vec![tick(0, 0, 5, 0, 0).saved(0), tick(1, 1, 5, 0, 1).saved(0)];
        level
            .add_chunk(ChunkPos::new(0, 0), ChunkTicks::from_saved(saved))
            .unwrap();
        level.clear_area(TickArea::new(
            BlockPos::new(0, 64, 0),
            BlockPos::new(0, 64, 0),
        ));
        assert_eq!(level.count(), 1);
        assert!(!level.has_scheduled(BlockPos::new(0, 64, 0), TickTypeId(0)));
        assert_eq!(
            level.drain_dirty_chunks().collect::<Vec<_>>(),
            [ChunkPos::new(0, 0)]
        );
        // The cleared tick must not resurrect on unpack, and its
        // position is free to schedule again.
        level.unpack_chunk(ChunkPos::new(0, 0), 0);
        assert_eq!(
            level.schedule(tick(0, 0, 5, 0, 2)),
            ScheduleResult::Added
        );
        let mut ran = Vec::new();
        level
            .tick(5, 10, |_| true, |_, tick| ran.push(tick.kind.0))
            .unwrap();
        assert_eq!(ran, [1, 0]);
        assert_eq!(level.count(), 0);
    }
    #[test]
    fn wake_deferred_set_tracks_every_parked_transition() {
        let mut level = level();
        assert_eq!(level.deferred_chunk_keys.len(), 0);
        // Nothing parked: wake is a no-op and leaves queued ticks alone.
        assert_eq!(level.schedule(tick(0, 0, 5, 0, 0)), ScheduleResult::Added);
        level.wake_deferred();
        assert_eq!(level.count(), 1);

        // Two parked ticks in one chunk count once; a duplicate recounts nothing.
        assert_eq!(level.defer(tick(1, 1, 5, 0, 1)), ScheduleResult::Added);
        assert_eq!(level.defer(tick(2, 2, 5, 0, 2)), ScheduleResult::Added);
        assert_eq!(level.defer(tick(1, 1, 6, 0, 3)), ScheduleResult::Duplicate);
        assert_eq!(level.deferred_chunk_keys.len(), 1);
        level.wake_deferred();
        assert_eq!(level.deferred_chunk_keys.len(), 0);
        level.wake_deferred();
        let mut ran = Vec::new();
        level
            .tick(5, 10, |_| true, |_, t| ran.push(t.kind.0))
            .unwrap();
        assert_eq!(ran, [0, 1, 2]);

        // A chunk added already-parked counts; clearing its parked tick uncounts.
        let mut parked = ChunkTicks::default();
        assert!(parked.defer(tick(0, 80, 5, 0, 0)));
        level.add_chunk(ChunkPos::new(5, 0), parked).unwrap();
        assert_eq!(level.deferred_chunk_keys.len(), 1);
        level.clear_area(TickArea::new(
            BlockPos::new(80, 64, 0),
            BlockPos::new(80, 64, 0),
        ));
        assert_eq!(level.deferred_chunk_keys.len(), 0);
        assert_eq!(level.count(), 0);
        level.wake_deferred();

        // Removing a parked chunk uncounts it (wake must not resurrect it);
        // re-adding the same chunk counts and wakes it again.
        let mut parked = ChunkTicks::default();
        assert!(parked.defer(tick(1, 96, 7, 0, 0)));
        level.add_chunk(ChunkPos::new(6, 0), parked).unwrap();
        assert_eq!(level.deferred_chunk_keys.len(), 1);
        let removed = level.remove_chunk(ChunkPos::new(6, 0)).unwrap();
        assert_eq!(level.deferred_chunk_keys.len(), 0);
        level.wake_deferred();
        assert_eq!(level.count(), 0);
        level.add_chunk(ChunkPos::new(6, 0), removed).unwrap();
        assert_eq!(level.deferred_chunk_keys.len(), 1);
        level.wake_deferred();
        assert_eq!(level.deferred_chunk_keys.len(), 0);
        ran.clear();
        level
            .tick(7, 10, |_| true, |_, t| ran.push(t.kind.0))
            .unwrap();
        assert_eq!(ran, [1]);
        assert_eq!(level.count(), 0);
    }
    /// Waking visits only the parked chunks, however many chunks are
    /// loaded: exactly the parked ticks become due, a queued tick in
    /// an unparked chunk is untouched, and a chunk whose parked list
    /// is only partly cleared stays registered until its last parked
    /// tick is gone.
    #[test]
    fn wake_deferred_among_many_loaded_chunks_wakes_exactly_the_parked_ones() {
        let mut level = LevelTicks::default();
        for x in -60..=60 {
            level
                .add_chunk(ChunkPos::new(x, 0), ChunkTicks::default())
                .unwrap();
        }
        // A queued tick in an unparked chunk must survive the wake.
        assert_eq!(level.schedule(tick(0, 0, 5, 0, 0)), ScheduleResult::Added);
        // Parked ticks in two far-apart chunks; chunk (40, 0) holds two.
        assert_eq!(level.defer(tick(1, -640, 5, 0, 1)), ScheduleResult::Added);
        assert_eq!(level.defer(tick(2, 640, 5, 0, 2)), ScheduleResult::Added);
        assert_eq!(level.defer(tick(3, 641, 5, 0, 3)), ScheduleResult::Added);
        assert_eq!(level.defer(tick(2, 640, 6, 0, 4)), ScheduleResult::Duplicate);
        assert_eq!(level.deferred_chunk_keys.len(), 2);
        assert!(level
            .deferred_chunk_keys
            .contains(&ChunkPos::new(-40, 0).pack()));
        assert!(level
            .deferred_chunk_keys
            .contains(&ChunkPos::new(40, 0).pack()));
        // Clearing one of chunk (40, 0)'s two parked ticks keeps it
        // registered, so the wake still runs its remaining parked tick.
        level.clear_area(TickArea::new(
            BlockPos::new(641, 64, 0),
            BlockPos::new(641, 64, 0),
        ));
        assert_eq!(level.deferred_chunk_keys.len(), 2);
        level.wake_deferred();
        assert!(level.deferred_chunk_keys.is_empty());
        let mut ran = Vec::new();
        level
            .tick(5, 10, |_| true, |_, t| ran.push(t.kind.0))
            .unwrap();
        assert_eq!(ran, [0, 1, 2]);
        assert_eq!(level.count(), 0);
        // A second wake with nothing parked is a no-op, parking again
        // after a wake registers the chunk afresh, and clearing its
        // only parked tick unregisters it again.
        level.wake_deferred();
        assert_eq!(level.defer(tick(4, 640, 7, 0, 5)), ScheduleResult::Added);
        assert_eq!(level.deferred_chunk_keys.len(), 1);
        level.clear_area(TickArea::new(
            BlockPos::new(640, 64, 0),
            BlockPos::new(640, 64, 0),
        ));
        assert!(level.deferred_chunk_keys.is_empty());
        level.wake_deferred();
        assert_eq!(level.count(), 0);
    }
    #[test]
    fn maintained_count_matches_chunk_sum_across_every_transition() {
        // `count` is a maintained total, not a scan: after every path
        // that can create, move or destroy a chunk tick it must still
        // equal the brute-force sum over chunk containers.
        fn check(level: &LevelTicks, expected: usize) {
            assert_eq!(level.count(), expected);
            assert_eq!(
                level.count(),
                level.chunks.values().map(ChunkTicks::count).sum::<usize>()
            );
        }
        let mut level = level();
        check(&level, 0);
        let saved = vec![tick(0, 80, 5, 0, 0).saved(0), tick(1, 81, 5, 0, 1).saved(0)];
        level
            .add_chunk(ChunkPos::new(5, 0), ChunkTicks::from_saved(saved))
            .unwrap();
        check(&level, 2);
        // Failed adds (duplicate chunk, wrong chunk) count nothing.
        let mut stray = ChunkTicks::default();
        assert!(stray.schedule(tick(0, 80, 5, 0, 0)));
        assert_eq!(
            level.add_chunk(ChunkPos::new(5, 0), stray),
            Err(TickError::ChunkAlreadyAdded)
        );
        let mut foreign = ChunkTicks::default();
        assert!(foreign.schedule(tick(0, 0, 5, 0, 0)));
        assert_eq!(
            level.add_chunk(ChunkPos::new(7, 0), foreign),
            Err(TickError::WrongChunk)
        );
        check(&level, 2);
        // Defer and schedule count once; duplicates and missing chunks never.
        assert_eq!(level.defer(tick(2, 82, 5, 0, 2)), ScheduleResult::Added);
        assert_eq!(level.defer(tick(2, 82, 6, 0, 3)), ScheduleResult::Duplicate);
        assert_eq!(level.schedule(tick(3, 83, 5, 0, 3)), ScheduleResult::Added);
        assert_eq!(
            level.schedule(tick(3, 83, 6, 0, 4)),
            ScheduleResult::Duplicate
        );
        assert_eq!(
            level.schedule(tick(0, 160, 5, 0, 5)),
            ScheduleResult::MissingChunk
        );
        check(&level, 4);
        // Unpack and wake only move ticks between a chunk's own lists.
        level.unpack_chunk(ChunkPos::new(5, 0), 0);
        level.wake_deferred();
        check(&level, 4);
        // Clearing a deferred tick, then a queued one, each subtracts one.
        assert_eq!(level.defer(tick(4, 85, 5, 0, 6)), ScheduleResult::Added);
        check(&level, 5);
        level.clear_area(TickArea::new(
            BlockPos::new(85, 64, 0),
            BlockPos::new(85, 64, 0),
        ));
        check(&level, 4);
        level
            .add_chunk(ChunkPos::new(6, 0), ChunkTicks::default())
            .unwrap();
        level.clear_area(TickArea::new(
            BlockPos::new(80, 64, 0),
            BlockPos::new(80, 64, 0),
        ));
        check(&level, 3);
        // Area copy schedules three fresh ticks in chunk (6, 0).
        level.copy_area(
            TickArea::new(BlockPos::new(81, 64, 0), BlockPos::new(83, 64, 0)),
            BlockPos::new(16, 0, 0),
        );
        check(&level, 6);
        // Clearing a still-pending saved tick subtracts it too.
        level
            .add_chunk(
                ChunkPos::new(8, 0),
                ChunkTicks::from_saved(vec![tick(0, 128, 5, 0, 0).saved(0)]),
            )
            .unwrap();
        check(&level, 7);
        level.clear_area(TickArea::new(
            BlockPos::new(128, 64, 0),
            BlockPos::new(128, 64, 0),
        ));
        check(&level, 6);
        assert!(level.remove_chunk(ChunkPos::new(8, 0)).is_some());
        check(&level, 6);
        // Collection polls two ticks out of their chunks: they stop
        // counting while they sit in `to_run`, exactly as the old scan
        // over chunk containers reported.
        level.begin_tick(5, 2, |_| true).unwrap();
        check(&level, 4);
        assert!(level.next_tick().unwrap().is_some());
        check(&level, 4);
        assert_eq!(
            level.schedule(tick(9, 84, 5, 0, 9)),
            ScheduleResult::Added
        );
        check(&level, 5);
        level.clear_area(TickArea::new(
            BlockPos::new(97, 64, 0),
            BlockPos::new(97, 64, 0),
        ));
        check(&level, 4);
        assert!(level.next_tick().unwrap().is_some());
        level.finish_tick().unwrap();
        check(&level, 4);
        // Removing a chunk subtracts all of its remaining ticks at once;
        // removing it again subtracts nothing.
        assert!(level.remove_chunk(ChunkPos::new(5, 0)).is_some());
        check(&level, 2);
        assert!(level.remove_chunk(ChunkPos::new(5, 0)).is_none());
        check(&level, 2);
        level.tick(5, 10, |_| true, |_, _| {}).unwrap();
        check(&level, 0);
    }
    #[test]
    fn failed_defer_keeps_the_already_run_tick_for_area_copy() {
        let mut level = level();
        let original = tick(0, 0, 0, 0, 0);
        assert_eq!(level.schedule(original), ScheduleResult::Added);
        level.begin_tick(0, 10, |_| true).unwrap();
        assert_eq!(level.next_tick().unwrap(), Some(original));
        // A fresh schedule of the same key makes the defer a duplicate.
        assert_eq!(
            level.schedule(tick(0, 0, 10, 0, 1)),
            ScheduleResult::Added
        );
        assert_eq!(level.defer(original), ScheduleResult::Duplicate);
        // The failed defer left `original` in already_run, so the area
        // copy still sees it (trigger 0), not only the queued tick.
        level.copy_area(
            TickArea::new(original.pos, original.pos),
            BlockPos::new(16, 0, 0),
        );
        let copied = level.chunk(ChunkPos::new(1, 0)).unwrap().queued();
        assert_eq!(copied.len(), 1);
        assert_eq!(copied[0].trigger_tick, 0);
        level.finish_tick().unwrap();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(any(test, feature = "test-support"))]
pub struct TickArea {
    pub min: BlockPos,
    pub max: BlockPos,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(not(any(test, feature = "test-support")))]
pub(crate) struct TickArea {
    pub min: BlockPos,
    pub max: BlockPos,
}
impl TickArea {
    fn new_impl(a: BlockPos, b: BlockPos) -> Self {
        Self {
            min: BlockPos::new(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z)),
            max: BlockPos::new(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z)),
        }
    }
    fn contains_impl(self, pos: BlockPos) -> bool {
        (self.min.x..=self.max.x).contains(&pos.x)
            && (self.min.y..=self.max.y).contains(&pos.y)
            && (self.min.z..=self.max.z).contains(&pos.z)
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn new(a: BlockPos, b: BlockPos) -> Self { Self::new_impl(a, b) }
    #[cfg(not(any(test, feature = "test-support")))]
    #[allow(dead_code)] // parked: no shipped area caller yet (see header)
    pub(crate) fn new(a: BlockPos, b: BlockPos) -> Self { Self::new_impl(a, b) }
    #[cfg(any(test, feature = "test-support"))]
    pub fn contains(self, pos: BlockPos) -> bool { self.contains_impl(pos) }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn contains(self, pos: BlockPos) -> bool { self.contains_impl(pos) }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleResult {
    Added,
    Duplicate,
    MissingChunk,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TickError {
    AlreadyCollecting,
    NotCollecting,
    TicksRemain,
    ChunkAlreadyAdded,
    WrongChunk,
}
impl std::fmt::Display for TickError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "scheduled tick invariant: {self:?}")
    }
}
impl std::error::Error for TickError {}

/// The head's collection order and next deadline, without the block position
/// and tick kind that are needed only when we poll the chunk itself.
#[derive(Clone, Copy, PartialEq, Eq)]
struct DueChunk {
    key: i64,
    deadline: i64,
    order: (TickPriority, i64),
}
impl DueChunk {
    fn new(key: i64, head: ScheduledTick) -> Self {
        Self {
            key,
            deadline: head.trigger_tick,
            order: head.intra_key(),
        }
    }
}

#[derive(Default)]
pub struct LevelTicks {
    chunks: FxHashMap<i64, ChunkTicks>,
    deadlines: DeadlineIndex,
    dirty_chunks: FxHashSet<i64>,
    /// Keys of chunks holding at least one parked deferred tick.
    /// Lets `wake_deferred` visit only the parked chunks instead of
    /// scanning every loaded chunk (the empty set is the common
    /// nothing-parked case); maintained by add/remove chunk, defer,
    /// clear_area and wake_deferred (the only paths that can create
    /// or destroy a chunk's deferred list).
    deferred_chunk_keys: FxHashSet<i64>,
    /// Sum of every chunk's queued + pending + deferred ticks, kept
    /// incrementally so `count` is O(1): the native engine asks for it
    /// on every drain (`retain` over dimensions, pending check), and
    /// summing over all chunk containers made that O(loaded chunks)
    /// per tick. Maintained by add/remove chunk, schedule, defer,
    /// begin_tick collection and clear_area; unpack and wake only move
    /// ticks between a chunk's own lists, so they leave it unchanged.
    /// Ticks collected into `to_run` no longer count, as before.
    total_ticks: usize,
    // Cached heads are live only during the exclusive borrow in begin_tick.
    containers_to_tick: Heap<DueChunk>,
    to_run: VecDeque<ScheduledTick>,
    already_run: Vec<ScheduledTick>,
    to_run_set: FxHashSet<u128>,
    /// Whether the lazily built `to_run_set` collapsed duplicate
    /// kind/position ticks (saved ticks unpack without deduplication,
    /// so one collection can hold the same key twice). Recorded when
    /// the set is built, because a later `clear_area` shrinks `to_run`
    /// without touching the set and would mask the length difference.
    /// Lets `next_tick` keep the key while a duplicate remains queued
    /// instead of reporting it gone; distinct-key collections never
    /// pay the scan.
    to_run_has_duplicates: bool,
    collecting: bool,
}
impl LevelTicks {
    pub fn add_chunk(&mut self, pos: ChunkPos, ticks: ChunkTicks) -> Result<(), TickError> {
        let key = pos.pack();
        if self.chunks.contains_key(&key) {
            return Err(TickError::ChunkAlreadyAdded);
        }
        if ticks.queue.values.iter().any(|t| t.pos.chunk() != pos)
            || ticks
                .pending
                .as_ref()
                .is_some_and(|p| p.iter().any(|t| t.pos.chunk() != pos))
            || ticks.deferred.iter().any(|t| t.pos.chunk() != pos)
        {
            return Err(TickError::WrongChunk);
        }
        if let Some(tick) = ticks.peek() {
            self.deadlines.put(key, tick.trigger_tick);
        }
        if !ticks.deferred.is_empty() {
            self.deferred_chunk_keys.insert(key);
        }
        self.total_ticks += ticks.count();
        self.chunks.insert(key, ticks);
        Ok(())
    }
    pub fn remove_chunk(&mut self, pos: ChunkPos) -> Option<ChunkTicks> {
        let key = pos.pack();
        self.dirty_chunks.remove(&key);
        self.deadlines.remove(key);
        let removed = self.chunks.remove(&key);
        if let Some(chunk) = &removed {
            if !chunk.deferred.is_empty() {
                self.deferred_chunk_keys.remove(&key);
            }
            self.total_ticks -= chunk.count();
        }
        removed
    }
    pub fn chunk(&self, pos: ChunkPos) -> Option<&ChunkTicks> {
        self.chunks.get(&pos.pack())
    }
    fn unpack_chunk_impl(&mut self, pos: ChunkPos, game_time: i64) {
        if let Some(chunk) = self.chunks.get_mut(&pos.pack()) {
            chunk.unpack(game_time);
            if let Some(tick) = chunk.peek() {
                self.deadlines.put(pos.pack(), tick.trigger_tick);
            }
        }
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn unpack_chunk(&mut self, pos: ChunkPos, game_time: i64) { self.unpack_chunk_impl(pos, game_time) }
    #[cfg(not(any(test, feature = "test-support")))]
    #[allow(dead_code)] // parked: no shipped caller unpacks saved ticks yet
    pub(crate) fn unpack_chunk(&mut self, pos: ChunkPos, game_time: i64) { self.unpack_chunk_impl(pos, game_time) }
    pub fn schedule(&mut self, tick: ScheduledTick) -> ScheduleResult {
        let key = tick.pos.chunk().pack();
        let Some(chunk) = self.chunks.get_mut(&key) else {
            return ScheduleResult::MissingChunk;
        };
        if !chunk.schedule(tick) {
            return ScheduleResult::Duplicate;
        }
        if chunk.peek() == Some(tick) {
            self.deadlines.put(key, tick.trigger_tick);
        }
        self.total_ticks += 1;
        self.dirty_chunks.insert(key);
        ScheduleResult::Added
    }
    /// Park a suppressed due tick in its chunk without re-entering the active due queue,
    /// removing the consumed entry from `already_run` so same-tick area copies do not see
    /// the old deadline.
    pub fn defer(&mut self, tick: ScheduledTick) -> ScheduleResult {
        let key = tick.pos.chunk().pack();
        let (added, first_parked) = {
            let Some(chunk) = self.chunks.get_mut(&key) else {
                return ScheduleResult::MissingChunk;
            };
            let first_parked = chunk.deferred.is_empty();
            (chunk.defer(tick), first_parked)
        };
        if !added {
            return ScheduleResult::Duplicate;
        }
        if first_parked {
            self.deferred_chunk_keys.insert(key);
        }
        self.total_ticks += 1;
        // Only a successful defer supersedes the already-run copy; a
        // failed one must leave it visible to same-tick area copies.
        if self
            .already_run
            .last()
            .is_some_and(|t| t.key() == tick.key())
        {
            self.already_run.pop();
        } else if let Some(i) = self.already_run.iter().rposition(|t| t.key() == tick.key()) {
            self.already_run.swap_remove(i);
        }
        self.dirty_chunks.insert(key);
        ScheduleResult::Added
    }
    /// Wake all parked deferred ticks across loaded chunks so they run on the next due pass.
    pub fn wake_deferred(&mut self) {
        if self.deferred_chunk_keys.is_empty() {
            return;
        }
        // Take the set so waking can borrow the chunk map and the
        // deadline index freely; restoring it afterwards keeps its
        // capacity for the next parked burst instead of reallocating
        // on every wake cycle. A stale key (chunk gone or no longer
        // parked) is simply drained and skipped.
        let mut keys = std::mem::take(&mut self.deferred_chunk_keys);
        for key in keys.drain() {
            let head = self
                .chunks
                .get_mut(&key)
                .and_then(|chunk| chunk.wake_deferred());
            if let Some(head) = head {
                self.deadlines.put(key, head.trigger_tick);
            }
        }
        self.deferred_chunk_keys = keys;
    }
    /// Drain chunks whose tick queue changed via insert, dequeue, or clear.
    pub fn drain_dirty_chunks(&mut self) -> impl Iterator<Item = ChunkPos> + '_ {
        self.dirty_chunks.drain().map(ChunkPos::unpack)
    }
    pub fn has_scheduled(&self, pos: BlockPos, kind: TickTypeId) -> bool {
        self.chunk(pos.chunk())
            .is_some_and(|c| c.has_scheduled(pos, kind))
    }
    pub fn will_tick_this_tick(&mut self, pos: BlockPos, kind: TickTypeId) -> bool {
        if self.to_run_set.is_empty() && !self.to_run.is_empty() {
            self.to_run_set.extend(self.to_run.iter().map(|t| t.key()));
            self.to_run_has_duplicates = self.to_run_set.len() < self.to_run.len();
        }
        self.to_run_set.contains(&tick_key(kind, pos))
    }
    pub fn count(&self) -> usize {
        self.total_ticks
    }
    /// Every unpacked queued tick, in no particular order.
    pub fn all_queued(&self) -> impl Iterator<Item = &ScheduledTick> {
        self.chunks.values().flat_map(|c| c.queued())
    }
    /// Collect due ticks for dispatch by [`Self::next_tick`]. Scheduling
    /// during dispatch affects a later collection, not this batch.
    pub fn begin_tick(
        &mut self,
        game_time: i64,
        maximum: i32,
        mut can_tick: impl FnMut(ChunkPos) -> bool,
    ) -> Result<(), TickError> {
        if self.collecting {
            return Err(TickError::AlreadyCollecting);
        }
        self.collecting = true;
        if !self.deadlines.has_due(game_time) {
            return Ok(());
        }
        let mut containers = std::mem::take(&mut self.containers_to_tick);
        let chunks = &mut self.chunks;
        let compare = |a: DueChunk, b: DueChunk| a.order.cmp(&b.order);
        self.deadlines.visit(|key, deadline| {
            if *deadline > game_time {
                return false;
            }
            let Some(head) = chunks.get(&key).and_then(ChunkTicks::peek) else {
                return true;
            };
            if head.trigger_tick > game_time {
                *deadline = head.trigger_tick;
                return false;
            }
            if !can_tick(ChunkPos::unpack(key)) {
                return false;
            }
            containers.push(DueChunk::new(key, head), compare);
            true
        });
        let maximum = maximum.max(0) as usize;
        while self.to_run.len() < maximum {
            let Some(DueChunk { key, .. }) = containers.pop(compare) else {
                break;
            };
            let chunk = self.chunks.get_mut(&key).unwrap();
            self.to_run.push_back(chunk.poll().unwrap());
            self.dirty_chunks.insert(key);
            let competing = containers.peek().map(|head| head.order);
            while self.to_run.len() < maximum {
                let Some(head) = chunk.peek() else {
                    break;
                };
                if head.trigger_tick > game_time
                    || competing.is_some_and(|other| head.intra_key() > other)
                {
                    break;
                }
                self.to_run.push_back(chunk.poll().unwrap());
            }
            if let Some(head) = chunk.peek() {
                if head.trigger_tick <= game_time && self.to_run.len() < maximum {
                    containers.push(DueChunk::new(key, head), compare);
                } else {
                    self.deadlines.put(key, head.trigger_tick);
                }
            }
        }
        // `to_run` was empty on entry (finish_tick enforces it), so its
        // length is exactly what this collection polled out of chunks.
        self.total_ticks -= self.to_run.len();
        for head in &containers.values {
            self.deadlines.put(head.key, head.deadline);
        }
        containers.values.clear();
        self.containers_to_tick = containers;
        Ok(())
    }
    /// Pop immediately before invoking block/fluid behavior. The current tick is
    /// already-run, absent from will_tick, and available to area copying.
    pub fn next_tick(&mut self) -> Result<Option<ScheduledTick>, TickError> {
        if !self.collecting {
            return Err(TickError::NotCollecting);
        }
        let Some(tick) = self.to_run.pop_front() else {
            return Ok(None);
        };
        if !self.to_run_set.is_empty()
            && !(self.to_run_has_duplicates
                && self.to_run.iter().any(|t| t.key() == tick.key()))
        {
            self.to_run_set.remove(&tick.key());
        }
        self.already_run.push(tick);
        Ok(Some(tick))
    }
    pub fn finish_tick(&mut self) -> Result<(), TickError> {
        if !self.collecting {
            return Err(TickError::NotCollecting);
        }
        if !self.to_run.is_empty() {
            return Err(TickError::TicksRemain);
        }
        self.already_run.clear();
        self.to_run_set.clear();
        self.to_run_has_duplicates = false;
        self.collecting = false;
        Ok(())
    }
    fn tick_impl(
        &mut self,
        game_time: i64,
        maximum: i32,
        can_tick: impl FnMut(ChunkPos) -> bool,
        mut run: impl FnMut(&mut Self, ScheduledTick),
    ) -> Result<(), TickError> {
        self.begin_tick(game_time, maximum, can_tick)?;
        while let Some(tick) = self.next_tick()? {
            run(self, tick);
        }
        self.finish_tick()
    }
    fn chunks_in_area(&self, area: TickArea) -> Vec<i64> {
        let min = area.min.chunk();
        let max = area.max.chunk();
        if min.x > max.x || min.z > max.z {
            return Vec::new();
        }
        let width = (i64::from(max.x) - i64::from(min.x) + 1) as u64;
        let depth = (i64::from(max.z) - i64::from(min.z) + 1) as u64;
        // Small edits should probe their grid rather than scan every loaded chunk.
        // Large empty areas should visit loaded chunks rather than the empty grid.
        if width * depth <= self.chunks.len() as u64 {
            let mut keys = Vec::new();
            for x in min.x..=max.x {
                for z in min.z..=max.z {
                    let key = ChunkPos::new(x, z).pack();
                    if self.chunks.contains_key(&key) {
                        keys.push(key);
                    }
                }
            }
            return keys;
        }
        let mut keys: Vec<_> = self
            .chunks
            .keys()
            .copied()
            .filter(|key| {
                let pos = ChunkPos::unpack(*key);
                (min.x..=max.x).contains(&pos.x) && (min.z..=max.z).contains(&pos.z)
            })
            .collect();
        keys.sort_by_key(|key| {
            let p = ChunkPos::unpack(*key);
            (p.x, p.z)
        });
        keys
    }
    fn clear_area_impl(&mut self, area: TickArea) {
        for key in self.chunks_in_area(area) {
            let chunk = self.chunks.get_mut(&key).unwrap();
            let old = chunk.peek();
            let before = chunk.count();
            let was_parked = !chunk.deferred.is_empty();
            chunk.remove_if(|pos| area.contains(pos));
            if was_parked && chunk.deferred.is_empty() {
                self.deferred_chunk_keys.remove(&key);
            }
            let after = chunk.count();
            if after != before {
                self.dirty_chunks.insert(key);
                self.total_ticks -= before - after;
            }
            if chunk.peek() != old {
                if let Some(tick) = chunk.peek() {
                    self.deadlines.put(key, tick.trigger_tick);
                } else {
                    self.deadlines.remove(key);
                }
            }
        }
        self.already_run.retain(|tick| !area.contains(tick.pos));
        self.to_run.retain(|tick| !area.contains(tick.pos));
        // Vanilla clearArea leaves its lazily computed membership set intact.
    }
    fn area_ticks(&self, area: TickArea) -> Vec<ScheduledTick> {
        let mut ticks: Vec<_> = self
            .already_run
            .iter()
            .chain(self.to_run.iter())
            .copied()
            .filter(|t| area.contains(t.pos))
            .collect();
        for key in self.chunks_in_area(area) {
            let chunk = &self.chunks[&key];
            ticks.extend(
                chunk
                    .queued()
                    .iter()
                    .chain(chunk.deferred().iter())
                    .copied()
                    .filter(|t| area.contains(t.pos)),
            );
        }
        ticks
    }
    fn schedule_copy(&mut self, ticks: Vec<ScheduledTick>, offset: BlockPos) {
        let Some(min) = ticks.iter().map(|t| t.sub_tick_order).min() else {
            return;
        };
        let max = ticks.iter().map(|t| t.sub_tick_order).max().unwrap();
        for mut tick in ticks {
            tick.pos = tick.pos.offset(offset.x, offset.y, offset.z);
            tick.sub_tick_order = tick
                .sub_tick_order
                .wrapping_sub(min)
                .wrapping_add(max)
                .wrapping_add(1);
            self.schedule(tick);
        }
    }
    fn copy_area_impl(&mut self, area: TickArea, offset: BlockPos) {
        self.schedule_copy(self.area_ticks(area), offset);
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn tick(&mut self, game_time: i64, maximum: i32, can_tick: impl FnMut(ChunkPos) -> bool, run: impl FnMut(&mut Self, ScheduledTick)) -> Result<(), TickError> { self.tick_impl(game_time, maximum, can_tick, run) }
    #[cfg(not(any(test, feature = "test-support")))]
    #[allow(dead_code)] // parked: shipped paths drive begin/next/finish_tick
    pub(crate) fn tick(&mut self, game_time: i64, maximum: i32, can_tick: impl FnMut(ChunkPos) -> bool, run: impl FnMut(&mut Self, ScheduledTick)) -> Result<(), TickError> { self.tick_impl(game_time, maximum, can_tick, run) }
    #[cfg(any(test, feature = "test-support"))]
    pub fn clear_area(&mut self, area: TickArea) { self.clear_area_impl(area) }
    #[cfg(not(any(test, feature = "test-support")))]
    #[allow(dead_code)]
    pub(crate) fn clear_area(&mut self, area: TickArea) { self.clear_area_impl(area) }
    #[cfg(any(test, feature = "test-support"))]
    pub fn copy_area(&mut self, area: TickArea, offset: BlockPos) { self.copy_area_impl(area, offset) }
    #[cfg(not(any(test, feature = "test-support")))]
    #[allow(dead_code)]
    pub(crate) fn copy_area(&mut self, area: TickArea, offset: BlockPos) { self.copy_area_impl(area, offset) }
}
