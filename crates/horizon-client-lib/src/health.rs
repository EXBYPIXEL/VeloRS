//! Bedrock adaptation shim for Horizon `horizon_client::health` test level.
//! Upstream `DamageLevel` borrows the whole Java-client level/hooks; the
//! shim damage pipeline needs none of it, so this only carries the test
//! world/random. See PROVENANCE.md.
use crate::world::World;
use horizon_core::random::LevelRandom;
use horizon_items::items::Items;
use horizon_world::registry::BlockStateId;
use std::marker::PhantomData;

/// A seed snapshot, not a borrow of the level: it carries no world or
/// random access, so it must not claim any access to the `TestLevel`
/// it came from. `level()` therefore returns `DamageLevel<'static>`;
/// the marker (kept only for the upstream-shaped `DamageLevel<'_>`
/// in the damage signature) stays covariant, and a snapshot coexists
/// with `&mut` world/random access and outlives the `TestLevel`.
pub struct DamageLevel<'a> {
    pub seed: i64,
    _marker: PhantomData<&'a ()>,
}
pub struct TestLevel {
    pub world: World,
    seed: i64,
}
impl TestLevel {
    pub fn new(seed: i64) -> Self {
        Self { world: World::new(BlockStateId(0), seed), seed }
    }
    pub fn level(&self) -> DamageLevel<'static> {
        DamageLevel { seed: self.seed, _marker: PhantomData }
    }
    pub fn level_with(&self, _items: &Items) -> DamageLevel<'static> { self.level() }
    pub fn random(&mut self) -> &mut LevelRandom { &mut self.world.random }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression: `level()` only copies the seed, yet it used to take
    /// `&mut self` and return an invariant `PhantomData<&mut ()>`
    /// snapshot, so holding one `DamageLevel` excluded every other
    /// access to the `TestLevel` — a second snapshot, or reading the
    /// test world the damage is being checked against — even though
    /// the snapshot borrows nothing. Note `level` is not `mut` here.
    #[test]
    fn level_snapshot_does_not_exclude_world_reads_or_second_snapshot() {
        let level = TestLevel::new(-42);
        let first = level.level();
        let second = level.level();
        assert_eq!(first.seed, -42);
        assert_eq!(second.seed, -42);
        assert_eq!(level.world.air, BlockStateId(0));
        assert!(level.world.is_air(BlockStateId(0)));
    }

    /// Regression: the snapshot copies only the seed, yet `level()`
    /// used to tie its lifetime to `&self`, so holding one blocked
    /// every `&mut` use of the `TestLevel` (mutating the world,
    /// drawing from its random) and the snapshot could not outlive
    /// it — despite borrowing nothing.
    #[test]
    fn level_snapshot_allows_mutation_and_outlives_test_level() {
        let snapshot = {
            let mut level = TestLevel::new(7);
            let snapshot = level.level();
            level.world.game_time = 99;
            let _random = level.random();
            assert_eq!(snapshot.seed, 7);
            snapshot
        };
        assert_eq!(snapshot.seed, 7);
    }
}
