//! Generation-stage tick storage and routing, before level tick execution.
//!
//! Production wiring (live tree, not a PASS claim): horizon-world's
//! `TerrainRegion::schedule_tick` routes through `WorldGenTickAccess`
//! into the per-chunk `ProtoChunkTicks` held by `TerrainChunk`, and the
//! native bridge's fresh-chunk check reads `ProtoChunkTicks::count`.
//! No production caller drains `pack`/`scheduled_ticks` into level
//! ticks or persistence yet (tests and the differential fixture only),
//! so those accessors are demoted below; the integrator must wire the
//! drain (and re-promote deliberately) before generation-scheduled
//! ticks can fire after chunk promotion.
use super::{ChunkTicks, SavedTick, ScheduledTick, TickTypeId};
use crate::fast_hash::FxHashSet;
use crate::position::BlockPos;

/// Proto chunks retain the first request for a type/position in insertion order.
///
/// Horizon `ProtoChunkTicks.schedule` stores `SavedTick.fromTick(tick, 0)`:
/// the saved delay is `trigger_tick - 0`, wrapping to `i32` like the Java
/// cast. The production caller (`TerrainRegion::request_tick`, mirroring
/// `WorldGenRegion.scheduleBlockTick`) puts an absolute trigger
/// (`game_time + delay`) in `ScheduledTick::trigger_tick`, so the stored
/// delay is that absolute value until a drain re-bases it against game
/// time; a caller passing a bare delay stores the bare delay instead.
#[derive(Clone, Debug, Default)]
pub struct ProtoChunkTicks {
    ticks: Vec<SavedTick>,
    positions: FxHashSet<(TickTypeId, BlockPos)>,
}
impl ProtoChunkTicks {
    /// Horizon `ProtoChunkTicks.load(List<SavedTick>)` loads into the
    /// same type/position set `schedule` dedups against, so a saved
    /// list naming one type/position twice keeps only the first entry
    /// (unlike `ChunkTicks::from_saved`, whose pending list is kept
    /// whole). Keeping duplicates here would inflate `count`/`pack`
    /// and, on promotion, unpack into duplicate level ticks for a
    /// type/position that `has_scheduled` reports once.
    fn from_saved_impl(ticks: impl IntoIterator<Item = SavedTick>) -> Self {
        let mut result = Self::default();
        for tick in ticks {
            if result.positions.insert((tick.kind, tick.pos)) {
                result.ticks.push(tick);
            }
        }
        result
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn from_saved(ticks: impl IntoIterator<Item = SavedTick>) -> Self { Self::from_saved_impl(ticks) }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn from_saved(ticks: impl IntoIterator<Item = SavedTick>) -> Self { Self::from_saved_impl(ticks) }
    pub fn schedule(&mut self, tick: ScheduledTick) -> bool {
        if !self.positions.insert((tick.kind, tick.pos)) {
            return false;
        }
        // `SavedTick.fromTick(tick, 0)`: the single conversion owner in
        // `ticks::ScheduledTick::saved`, not a local re-derivation.
        self.ticks.push(tick.saved(0));
        true
    }
    fn has_scheduled_impl(&self, pos: BlockPos, kind: TickTypeId) -> bool {
        self.positions.contains(&(kind, pos))
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn has_scheduled(&self, pos: BlockPos, kind: TickTypeId) -> bool { self.has_scheduled_impl(pos, kind) }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn has_scheduled(&self, pos: BlockPos, kind: TickTypeId) -> bool { self.has_scheduled_impl(pos, kind) }
    pub fn count(&self) -> usize {
        self.ticks.len()
    }
    /// Borrow the current saved list. Game time does not affect proto delays.
    fn pack_impl(&self, _game_time: i64) -> &[SavedTick] {
        &self.ticks
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn pack(&self, game_time: i64) -> &[SavedTick] { self.pack_impl(game_time) }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn pack(&self, game_time: i64) -> &[SavedTick] { self.pack_impl(game_time) }
    /// An independent snapshot, matching scheduledTicks rather than pack's view.
    fn scheduled_ticks_impl(&self) -> Vec<SavedTick> {
        self.ticks.clone()
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn scheduled_ticks(&self) -> Vec<SavedTick> { self.scheduled_ticks_impl() }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn scheduled_ticks(&self) -> Vec<SavedTick> { self.scheduled_ticks_impl() }
}

pub trait TickContainerAccess {
    fn schedule(&mut self, tick: ScheduledTick) -> bool;
    fn has_scheduled(&self, pos: BlockPos, kind: TickTypeId) -> bool;
}
impl TickContainerAccess for ProtoChunkTicks {
    fn schedule(&mut self, tick: ScheduledTick) -> bool {
        Self::schedule(self, tick)
    }
    fn has_scheduled(&self, pos: BlockPos, kind: TickTypeId) -> bool {
        Self::has_scheduled(self, pos, kind)
    }
}
impl TickContainerAccess for ChunkTicks {
    fn schedule(&mut self, tick: ScheduledTick) -> bool {
        Self::schedule(self, tick)
    }
    fn has_scheduled(&self, pos: BlockPos, kind: TickTypeId) -> bool {
        Self::has_scheduled(self, pos, kind)
    }
}

/// World-owned selection of the receiving chunk/container. This receives the
/// original block position, so lookup policy and its errors remain observable.
pub trait WorldGenTickContainers {
    type Container: TickContainerAccess;
    type Error;
    fn container_at(&mut self, pos: BlockPos) -> Result<&mut Self::Container, Self::Error>;
}

pub struct WorldGenTickAccess<C> {
    containers: C,
}
impl<C: WorldGenTickContainers> WorldGenTickAccess<C> {
    pub fn new(containers: C) -> Self {
        Self { containers }
    }
    fn containers_impl(&self) -> &C {
        &self.containers
    }
    fn containers_mut_impl(&mut self) -> &mut C {
        &mut self.containers
    }
    pub fn schedule(&mut self, tick: ScheduledTick) -> Result<bool, C::Error> {
        Ok(self.containers.container_at(tick.pos)?.schedule(tick))
    }
    fn has_scheduled_impl(&mut self, pos: BlockPos, kind: TickTypeId) -> Result<bool, C::Error> {
        Ok(self.containers.container_at(pos)?.has_scheduled(pos, kind))
    }
    /// Generation access never reports a currently executing tick or a level count.
    fn will_tick_this_tick_impl(&self, _pos: BlockPos, _kind: TickTypeId) -> bool {
        false
    }
    fn count_impl(&self) -> usize {
        0
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn containers(&self) -> &C { self.containers_impl() }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn containers(&self) -> &C { self.containers_impl() }
    #[cfg(any(test, feature = "test-support"))]
    pub fn containers_mut(&mut self) -> &mut C { self.containers_mut_impl() }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn containers_mut(&mut self) -> &mut C { self.containers_mut_impl() }
    #[cfg(any(test, feature = "test-support"))]
    pub fn has_scheduled(&mut self, pos: BlockPos, kind: TickTypeId) -> Result<bool, C::Error> { self.has_scheduled_impl(pos, kind) }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn has_scheduled(&mut self, pos: BlockPos, kind: TickTypeId) -> Result<bool, C::Error> { self.has_scheduled_impl(pos, kind) }
    #[cfg(any(test, feature = "test-support"))]
    pub fn will_tick_this_tick(&self, pos: BlockPos, kind: TickTypeId) -> bool { self.will_tick_this_tick_impl(pos, kind) }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn will_tick_this_tick(&self, pos: BlockPos, kind: TickTypeId) -> bool { self.will_tick_this_tick_impl(pos, kind) }
    #[cfg(any(test, feature = "test-support"))]
    pub fn count(&self) -> usize { self.count_impl() }
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) fn count(&self) -> usize { self.count_impl() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ticks::TickPriority;

    fn tick(kind: u32, pos: BlockPos, trigger_tick: i64, priority: TickPriority) -> ScheduledTick {
        ScheduledTick {
            kind: TickTypeId(kind),
            pos,
            trigger_tick,
            priority,
            sub_tick_order: 7,
        }
    }

    #[test]
    fn first_request_wins_and_delay_is_the_trigger_verbatim() {
        let pos = BlockPos::new(3, 64, -5);
        let mut proto = ProtoChunkTicks::default();
        assert!(proto.schedule(tick(1, pos, 1, TickPriority::Normal)));
        // Same type/position: rejected whatever the later delay/priority.
        assert!(!proto.schedule(tick(1, pos, 99, TickPriority::ExtremelyHigh)));
        // A different type at the same position is a separate tick.
        assert!(proto.schedule(tick(2, pos, 4, TickPriority::Low)));
        assert!(proto.has_scheduled(pos, TickTypeId(1)));
        assert!(!proto.has_scheduled(pos, TickTypeId(3)));
        assert_eq!(proto.count(), 2);
        // Generation has no game time: pack ignores it, delay stays raw.
        let packed = proto.pack(1_000_000);
        assert_eq!(packed[0].delay, 1);
        assert_eq!(packed[0].priority, TickPriority::Normal);
        assert_eq!(packed[1].delay, 4);
    }

    #[test]
    fn delay_wraps_to_i32_like_the_java_cast() {
        let mut proto = ProtoChunkTicks::default();
        assert!(proto.schedule(tick(
            1,
            BlockPos::ZERO,
            i64::from(i32::MAX) + 1,
            TickPriority::Normal
        )));
        assert_eq!(proto.pack(0)[0].delay, i32::MIN);
    }

    #[test]
    fn from_saved_dedups_first_wins_and_blocks_rescheduling() {
        let pos = BlockPos::new(0, 64, 0);
        let first = SavedTick {
            kind: TickTypeId(1),
            pos,
            delay: 5,
            priority: TickPriority::High,
        };
        // Same type/position, different delay/priority: the load set
        // keeps the first entry only, as `schedule` would.
        let duplicate = SavedTick {
            delay: 9,
            priority: TickPriority::Low,
            ..first
        };
        // A different type at the same position still loads.
        let other_type = SavedTick {
            kind: TickTypeId(2),
            ..duplicate
        };
        let mut proto = ProtoChunkTicks::from_saved([first, duplicate, other_type]);
        assert_eq!(proto.count(), 2);
        assert_eq!(proto.pack(0), &[first, other_type][..]);
        assert_eq!(proto.scheduled_ticks(), [first, other_type]);
        assert!(!proto.schedule(tick(1, pos, 1, TickPriority::Normal)));
        assert_eq!(proto.count(), 2);
    }

    #[test]
    fn scheduled_ticks_snapshot_is_independent_of_later_schedules() {
        let mut proto = ProtoChunkTicks::default();
        assert!(proto.schedule(tick(1, BlockPos::ZERO, 2, TickPriority::Normal)));
        let snapshot = proto.scheduled_ticks();
        assert!(proto.schedule(tick(
            1,
            BlockPos::new(1, 0, 0),
            3,
            TickPriority::Normal
        )));
        assert_eq!(snapshot.len(), 1);
        assert_eq!(proto.pack(0).len(), 2);
    }

    struct TwoChunks {
        neg: ProtoChunkTicks,
        pos: ProtoChunkTicks,
    }
    impl WorldGenTickContainers for TwoChunks {
        type Container = ProtoChunkTicks;
        type Error = &'static str;
        fn container_at(&mut self, pos: BlockPos) -> Result<&mut ProtoChunkTicks, &'static str> {
            if pos.x > 100 {
                Err("outside region")
            } else if pos.x < 0 {
                Ok(&mut self.neg)
            } else {
                Ok(&mut self.pos)
            }
        }
    }

    #[test]
    fn worldgen_access_routes_by_original_position_and_propagates_errors() {
        let mut access = WorldGenTickAccess::new(TwoChunks {
            neg: ProtoChunkTicks::default(),
            pos: ProtoChunkTicks::default(),
        });
        let west = BlockPos::new(-1, 64, 0);
        let east = BlockPos::new(16, 64, 0);
        assert_eq!(
            access.schedule(tick(1, west, 1, TickPriority::Normal)),
            Ok(true)
        );
        assert_eq!(
            access.schedule(tick(1, east, 1, TickPriority::Normal)),
            Ok(true)
        );
        // Each chunk dedups only its own positions.
        assert_eq!(
            access.schedule(tick(1, west, 2, TickPriority::Normal)),
            Ok(false)
        );
        assert_eq!(access.has_scheduled(west, TickTypeId(1)), Ok(true));
        assert_eq!(access.has_scheduled(east, TickTypeId(2)), Ok(false));
        assert_eq!(access.containers().neg.count(), 1);
        assert_eq!(access.containers().pos.count(), 1);
        // Lookup errors stay observable instead of being swallowed.
        assert_eq!(
            access.schedule(tick(
                1,
                BlockPos::new(101, 64, 0),
                1,
                TickPriority::Normal
            )),
            Err("outside region")
        );
        // Generation access never reports an executing tick or level count.
        assert!(!access.will_tick_this_tick(west, TickTypeId(1)));
        assert_eq!(access.count(), 0);
    }

    #[test]
    fn chunk_ticks_share_the_container_access_face() {
        let pos = BlockPos::new(8, 64, 8);
        let mut chunk = ChunkTicks::default();
        assert!(TickContainerAccess::schedule(
            &mut chunk,
            tick(1, pos, 10, TickPriority::Normal)
        ));
        assert!(!TickContainerAccess::schedule(
            &mut chunk,
            tick(1, pos, 11, TickPriority::Normal)
        ));
        assert!(TickContainerAccess::has_scheduled(
            &chunk,
            pos,
            TickTypeId(1)
        ));
    }
}
