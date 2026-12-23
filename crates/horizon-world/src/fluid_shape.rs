//! Persistent pinned-fluid collision/ray shapes, including first-query caching.
//!
//! Horizon copy: `FlowingFluid.shapes` is a per-registered-fluid map keyed by
//! the full fluid state; `getShape(state, level, pos)` computes
//! `Shapes.box(0, 0, 0, 1, state.getHeight(level, pos), 1)` on the first
//! query of that state and keeps it for the process, so a later query of the
//! same state returns the first query's height even where the fluid above
//! differs. Bedrock harmonization: Bedrock splits the Java `level` byte
//! across `water`/`flowing_water` (and lava) names with `liquid_depth`
//! 0..=7, +8 when falling, which `FluidState::from_block` already folds into
//! the same (kind, amount 1..=8, falling) state; the shape is therefore the
//! same unit-column box, keyed by registry entry (`tick_id`, distinct for
//! source and flowing and for each mod fluid) × falling × amount.
//!
//! Caller status (honest, checked in the live tree): the only callers are
//! `registry_fall_ray::Bound::fluid_shape` and horizon-client-lib's
//! `water_clip`, and neither chain reaches a live tick yet
//! (`fall_reset_ray` / `fall_reset_hit` have no production caller), so this
//! cache does not yet affect server output. `shape` stays `pub` only
//! because those callers (and `FluidResources::shapes`) name the type.
use crate::fluid::{FluidHeightWorld, FluidKind, FluidState};
use horizon_core::{
    fast_hash::FxHashMap,
    geometry::{Aabb, Vec3, VoxelShape},
    position::BlockPos,
};

/// Share this cache across world views using the same fluid registry, as native
/// registered Fluid instances retain their shape maps across world queries.
/// The pinned registry has no amount-nine state; canonical amounts are one through eight.
///
/// Horizon copy: `FlowingFluid.shapes` is a sparse identity map, so storage
/// here is a sparse map keyed by (registry entry, falling, amount) too --
/// never a dense array indexed by `tick_id`. A mod fluid's `tick_id` grows
/// with every registration (up to ~131k), so dense indexing allocated
/// millions of empty `VoxelShape` slots on the first query of a late
/// registered fluid; the map holds only states actually queried. The key
/// is trusted small integers (a registry id, a flag, a canonical amount),
/// never attacker-controlled text, so the tree's `FxHashMap` is the right
/// hasher here: the default SipHash map paid a cryptographic hash on every
/// ray-visited fluid cell for a key space of a few dozen states, where
/// Horizon's identity map is a pointer hash. The three fields are packed
/// into one `u32` (see `shape`) so each lookup feeds the hasher a single
/// word instead of hashing a `(u32, bool, u8)` tuple field by field --
/// three rotate-xor-multiply steps on every ray-visited fluid cell.
///
/// A ray through a fluid column visits the same state cell after cell, so
/// the last returned state is also kept beside the map: a consecutive
/// repeat is one `u32` comparison instead of a hash and map probe. The
/// map stays the authority -- the memo only ever holds a shape already
/// inserted there (set on a map hit or a successful miss, never on a
/// world error or the empty fluid), so it cannot resurrect a failed
/// first query or alias another state's first height.
#[derive(Default)]
pub struct FluidShapeCache {
    shapes: FxHashMap<u32, VoxelShape>,
    last: Option<(u32, VoxelShape)>,
}
impl FluidShapeCache {
    /// Test-only introspection: no production caller reads the cache size.
    #[cfg(test)]
    fn cached_states(&self) -> usize {
        self.shapes.len()
    }
    pub fn shape<W: FluidHeightWorld>(
        &mut self,
        world: &mut W,
        state: FluidState,
        position: BlockPos,
    ) -> Result<VoxelShape, W::Error> {
        if state.kind() == FluidKind::Empty {
            return Ok(VoxelShape::empty());
        }
        // `FluidState::new`/serde do not validate amount, but no registered
        // Horizon or Bedrock state leaves the canonical range (Java LEVEL
        // 1..=8, Bedrock liquid_depth folds to amount 1..=8, and every
        // source or falling depth decodes to amount eight). Canonicalize
        // before keying and before the height query, as `fluid_flow`'s
        // own-height and `FluidState::depth` already do: otherwise a
        // hand-built source/falling state below eight, or a flowing zero,
        // splits its registered state across cache keys and shapes as a
        // shallower (or empty) column than the block it binds to.
        let amount = if state.is_source() || state.falling() {
            8
        } else {
            state.amount().clamp(1, 8)
        };
        let state = FluidState::new(state.kind(), amount, state.falling());
        // tick_id is distinct for every source and flowing registry entry.
        // Read-only `get` on the hit path, which is unbounded (every
        // ray-visited fluid cell of a known state), instead of `entry`'s
        // find-or-insert-slot probe; the miss path below pays a second
        // hash in `insert`, but a miss happens at most once per distinct
        // state. A world error below returns before that insert, so a
        // failed first query still cannot poison the state.
        // Packed key: tick_id above the falling bit above the three bits
        // of (canonical amount - 1). Canonical amount is 1..=8 here, so
        // the low three bits hold it exactly, and tick_id stays far from
        // the top of the word (vanilla 1..=4, mod fluids
        // 5 + 2 * u16 index), so no field can carry into its neighbour.
        let key = (state.kind().tick_id() << 4)
            | (u32::from(state.falling()) << 3)
            | u32::from(state.amount() - 1);
        if let Some((last_key, shape)) = &self.last
            && *last_key == key
        {
            return Ok(shape.clone());
        }
        if let Some(shape) = self.shapes.get(&key) {
            let shape = shape.clone();
            self.last = Some((key, shape.clone()));
            return Ok(shape);
        }
        // At the top of the coordinate range there is no cell above:
        // `height_at` would wrap `y + 1` to `i32::MIN` and read that
        // unrelated cell, and because the first query's height is kept
        // for the state, a same-family fluid there would poison every
        // later query with full height. The surface is the state's own.
        let height = if position.y == i32::MAX {
            f64::from(state.own_height())
        } else {
            f64::from(state.height_at(world, [position.x, position.y, position.z])?)
        };
        // Amount is clamped to eight above, so height_at returns [0, 1]
        // (amount/9, or 1.0 under the same fluid family).
        let shape = VoxelShape::from_box(Aabb::new(Vec3::ZERO, Vec3::new(1.0, height, 1.0)))
            .expect("clamped pinned fluid height");
        self.shapes.insert(key, shape.clone());
        self.last = Some((key, shape.clone()));
        Ok(shape)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::geometry::Axis;
    use std::convert::Infallible;

    struct Above(FluidState);
    impl FluidHeightWorld for Above {
        type Error = Infallible;
        fn fluid(&mut self, _: [i32; 3]) -> Result<FluidState, Infallible> {
            Ok(self.0)
        }
        fn sturdy_down(&mut self, _: [i32; 3]) -> Result<bool, Infallible> {
            Ok(false)
        }
    }
    fn top(shape: &VoxelShape) -> f64 {
        shape.bounds().map_or(0.0, |b| b.max(Axis::Y))
    }

    #[test]
    fn first_query_height_is_kept_per_state() {
        let mut cache = FluidShapeCache::default();
        let source = FluidState::WATER;
        // First query under water above: full height, cached for the state.
        let full = cache
            .shape(&mut Above(FluidState::WATER), source, BlockPos::new(0, 0, 0))
            .unwrap();
        assert_eq!(top(&full), 1.0);
        // Later query of the same state with air above keeps the first height.
        let again = cache
            .shape(&mut Above(FluidState::EMPTY), source, BlockPos::new(9, 9, 9))
            .unwrap();
        assert_eq!(top(&again), 1.0);
        assert_eq!(cache.cached_states(), 1);
        // Falling is a different state with its own first query.
        let falling = FluidState::new(FluidKind::Water, 8, true);
        let shape = cache
            .shape(&mut Above(FluidState::EMPTY), falling, BlockPos::new(0, 0, 0))
            .unwrap();
        assert_eq!(top(&shape), f64::from(8.0_f32 / 9.0));
        assert_eq!(cache.cached_states(), 2);
    }

    #[test]
    fn every_canonical_level_and_source_falling_keep_their_own_first_height() {
        // The key is (registry entry, falling, canonical amount): each
        // flowing level 1..=8 is its own state, and a falling source is
        // not the non-falling source, so none may alias another's cached
        // first height however the map hashes the key.
        let mut cache = FluidShapeCache::default();
        for amount in 1..=8_u8 {
            let state = FluidState::new(FluidKind::FlowingWater, amount, false);
            let shape = cache
                .shape(&mut Above(FluidState::EMPTY), state, BlockPos::new(0, 0, 0))
                .unwrap();
            assert_eq!(top(&shape), f64::from(f32::from(amount) / 9.0), "{state:?}");
        }
        // Re-querying every level under water above keeps its own first
        // height instead of the full height a fresh query would compute.
        for amount in 1..=8_u8 {
            let state = FluidState::new(FluidKind::FlowingWater, amount, false);
            let shape = cache
                .shape(&mut Above(FluidState::WATER), state, BlockPos::new(1, 1, 1))
                .unwrap();
            assert_eq!(top(&shape), f64::from(f32::from(amount) / 9.0), "{state:?}");
        }
        assert_eq!(cache.cached_states(), 8);
        let falling_source = FluidState::new(FluidKind::Water, 8, true);
        let shape = cache
            .shape(&mut Above(FluidState::EMPTY), falling_source, BlockPos::new(0, 0, 0))
            .unwrap();
        assert_eq!(top(&shape), f64::from(8.0_f32 / 9.0));
        let shape = cache
            .shape(&mut Above(FluidState::WATER), FluidState::WATER, BlockPos::new(0, 0, 0))
            .unwrap();
        assert_eq!(top(&shape), 1.0);
        assert_eq!(cache.cached_states(), 10);
    }

    #[test]
    fn query_at_coordinate_top_does_not_read_the_wrapped_cell() {
        // `y + 1` wraps to `i32::MIN` in `height_at`; a same-family fluid
        // read there must not make this surface full height, especially
        // as the first query's height is cached for the state.
        let mut cache = FluidShapeCache::default();
        let shape = cache
            .shape(
                &mut Above(FluidState::WATER),
                FluidState::WATER,
                BlockPos::new(0, i32::MAX, 0),
            )
            .unwrap();
        assert_eq!(top(&shape), f64::from(8.0_f32 / 9.0));
        assert_eq!(cache.cached_states(), 1);
    }

    #[test]
    fn empty_is_empty_and_uncached() {
        let mut cache = FluidShapeCache::default();
        let shape = cache
            .shape(&mut Above(FluidState::WATER), FluidState::EMPTY, BlockPos::new(0, 0, 0))
            .unwrap();
        assert!(shape.is_empty());
        assert_eq!(cache.cached_states(), 0);
    }

    #[test]
    fn amount_above_eight_clamps_without_aliasing_rows() {
        let mut cache = FluidShapeCache::default();
        // Amount 9 and 255 are not registered states; unclamped they would
        // key separately from amount eight and exceed full height.
        for amount in [9_u8, 255] {
            let state = FluidState::new(FluidKind::FlowingWater, amount, false);
            let shape = cache
                .shape(&mut Above(FluidState::EMPTY), state, BlockPos::new(0, 0, 0))
                .unwrap();
            assert_eq!(top(&shape), f64::from(8.0_f32 / 9.0));
        }
        // Both clamped onto the amount-eight key: one cached state.
        assert_eq!(cache.cached_states(), 1);
    }

    #[test]
    fn noncanonical_amounts_shape_as_their_registered_state() {
        // Every source/falling depth decodes to amount eight and flowing
        // amounts saturate into 1..=8 (`FluidState::depth`, `fluid_flow`),
        // so hand-built amounts outside that must neither shape shallower
        // nor split the registered state's cache entry.
        let mut cache = FluidShapeCache::default();
        for state in [
            FluidState::new(FluidKind::Water, 0, false),
            FluidState::new(FluidKind::Water, 3, false),
            FluidState::WATER,
        ] {
            let shape = cache
                .shape(&mut Above(FluidState::EMPTY), state, BlockPos::new(0, 0, 0))
                .unwrap();
            assert_eq!(top(&shape), f64::from(8.0_f32 / 9.0), "{state:?}");
        }
        assert_eq!(cache.cached_states(), 1);
        for state in [
            FluidState::new(FluidKind::FlowingWater, 0, true),
            FluidState::new(FluidKind::FlowingWater, 4, true),
            FluidState::new(FluidKind::FlowingWater, 8, true),
        ] {
            let shape = cache
                .shape(&mut Above(FluidState::EMPTY), state, BlockPos::new(0, 0, 0))
                .unwrap();
            assert_eq!(top(&shape), f64::from(8.0_f32 / 9.0), "{state:?}");
        }
        assert_eq!(cache.cached_states(), 2);
        // A non-falling flowing zero saturates to the shallowest level,
        // not an empty shape.
        let shape = cache
            .shape(
                &mut Above(FluidState::EMPTY),
                FluidState::new(FluidKind::FlowingWater, 0, false),
                BlockPos::new(0, 0, 0),
            )
            .unwrap();
        assert_eq!(top(&shape), f64::from(1.0_f32 / 9.0));
        assert_eq!(cache.cached_states(), 3);
    }

    struct Flaky {
        fail: bool,
        above: FluidState,
    }
    impl FluidHeightWorld for Flaky {
        type Error = ();
        fn fluid(&mut self, _: [i32; 3]) -> Result<FluidState, ()> {
            if self.fail {
                Err(())
            } else {
                Ok(self.above)
            }
        }
        fn sturdy_down(&mut self, _: [i32; 3]) -> Result<bool, ()> {
            Ok(false)
        }
    }

    #[test]
    fn failed_first_query_is_not_cached_and_hits_skip_the_world() {
        let mut cache = FluidShapeCache::default();
        // A world error on the first query must not poison the state:
        // nothing is inserted, so a later query still computes the shape.
        assert!(cache
            .shape(
                &mut Flaky { fail: true, above: FluidState::WATER },
                FluidState::WATER,
                BlockPos::new(0, 0, 0),
            )
            .is_err());
        assert_eq!(cache.cached_states(), 0);
        let shape = cache
            .shape(
                &mut Flaky { fail: false, above: FluidState::EMPTY },
                FluidState::WATER,
                BlockPos::new(0, 0, 0),
            )
            .unwrap();
        assert_eq!(top(&shape), f64::from(8.0_f32 / 9.0));
        // A cache hit returns the first height without querying the world
        // at all, so a now-failing world cannot break a known state.
        let hit = cache
            .shape(
                &mut Flaky { fail: true, above: FluidState::WATER },
                FluidState::WATER,
                BlockPos::new(5, 5, 5),
            )
            .unwrap();
        assert_eq!(top(&hit), f64::from(8.0_f32 / 9.0));
        assert_eq!(cache.cached_states(), 1);
    }

    #[test]
    fn alternating_hits_skip_the_world_and_a_later_miss_inserts_once() {
        // The hit path is a plain read and only a miss inserts: repeated
        // alternating hits must neither query the world nor overwrite a
        // first height, and a miss after those hits still inserts exactly
        // its own state (an errored miss inserts nothing).
        let mut cache = FluidShapeCache::default();
        let flowing = FluidState::new(FluidKind::FlowingWater, 3, false);
        for (state, expected) in [
            (FluidState::WATER, f64::from(8.0_f32 / 9.0)),
            (flowing, f64::from(3.0_f32 / 9.0)),
        ] {
            let shape = cache
                .shape(&mut Above(FluidState::EMPTY), state, BlockPos::new(0, 0, 0))
                .unwrap();
            assert_eq!(top(&shape), expected, "{state:?}");
        }
        assert_eq!(cache.cached_states(), 2);
        for _ in 0..3 {
            for (state, expected) in [
                (FluidState::WATER, f64::from(8.0_f32 / 9.0)),
                (flowing, f64::from(3.0_f32 / 9.0)),
            ] {
                let hit = cache
                    .shape(
                        &mut Flaky { fail: true, above: FluidState::WATER },
                        state,
                        BlockPos::new(4, 4, 4),
                    )
                    .unwrap();
                assert_eq!(top(&hit), expected, "{state:?}");
            }
        }
        assert_eq!(cache.cached_states(), 2);
        let lava = FluidState::new(FluidKind::Lava, 8, false);
        assert!(cache
            .shape(
                &mut Flaky { fail: true, above: FluidState::EMPTY },
                lava,
                BlockPos::new(0, 0, 0),
            )
            .is_err());
        assert_eq!(cache.cached_states(), 2);
        let shape = cache
            .shape(&mut Above(FluidState::EMPTY), lava, BlockPos::new(0, 0, 0))
            .unwrap();
        assert_eq!(top(&shape), f64::from(8.0_f32 / 9.0));
        assert_eq!(cache.cached_states(), 3);
        // The new entry did not disturb the earlier first heights.
        let hit = cache
            .shape(
                &mut Flaky { fail: true, above: FluidState::WATER },
                FluidState::WATER,
                BlockPos::new(5, 5, 5),
            )
            .unwrap();
        assert_eq!(top(&hit), f64::from(8.0_f32 / 9.0));
        assert_eq!(cache.cached_states(), 3);
    }

    #[test]
    fn source_flowing_and_lava_keep_separate_first_heights() {
        // Source and flowing are distinct registry entries (distinct
        // `FlowingFluid` instances upstream, each with its own shape map),
        // and lava is its own family: four amount-eight states, four keys.
        let mut cache = FluidShapeCache::default();
        let lava = FluidState::new(FluidKind::Lava, 8, false);
        let cases = [
            (FluidState::WATER, FluidState::WATER, 1.0),
            (
                FluidState::new(FluidKind::FlowingWater, 8, false),
                FluidState::EMPTY,
                f64::from(8.0_f32 / 9.0),
            ),
            (lava, FluidState::EMPTY, f64::from(8.0_f32 / 9.0)),
            (
                FluidState::new(FluidKind::FlowingLava, 8, false),
                lava,
                1.0,
            ),
        ];
        for (state, above, expected) in cases {
            let shape = cache
                .shape(&mut Above(above), state, BlockPos::new(0, 0, 0))
                .unwrap();
            assert_eq!(top(&shape), expected, "{state:?}");
        }
        assert_eq!(cache.cached_states(), 4);
        // Re-querying with the opposite above keeps each first height.
        for (state, _, expected) in cases {
            let shape = cache
                .shape(&mut Above(FluidState::EMPTY), state, BlockPos::new(1, 1, 1))
                .unwrap();
            assert_eq!(top(&shape), expected, "{state:?}");
        }
    }

    #[test]
    fn packed_key_keeps_every_vanilla_canonical_state_apart() {
        // The cache key packs tick_id, falling and (amount - 1) into one
        // word; a field bleeding into its neighbour would alias two
        // registered states onto one first height. Sweep every vanilla
        // kind x falling x amount combination: canonicalization folds
        // source/falling amounts to eight, leaving exactly 22 distinct
        // states (per family: flowing 1..=8, flowing falling, source,
        // source falling), each keeping its own height.
        let mut cache = FluidShapeCache::default();
        for kind in [
            FluidKind::FlowingWater,
            FluidKind::Water,
            FluidKind::FlowingLava,
            FluidKind::Lava,
        ] {
            for falling in [false, true] {
                for amount in 1..=8_u8 {
                    let state = FluidState::new(kind, amount, falling);
                    let shape = cache
                        .shape(&mut Above(FluidState::EMPTY), state, BlockPos::new(0, 0, 0))
                        .unwrap();
                    let canonical = if state.is_source() || falling { 8 } else { amount };
                    assert_eq!(
                        top(&shape),
                        f64::from(f32::from(canonical) / 9.0),
                        "{state:?}"
                    );
                }
            }
        }
        assert_eq!(cache.cached_states(), 22);
        // No state was aliased onto a neighbour's entry: re-querying
        // under same-family fluid above still returns each first height
        // instead of the full height a fresh query would compute, and
        // adds no new entries.
        for (kind, above) in [
            (FluidKind::FlowingWater, FluidState::WATER),
            (FluidKind::Water, FluidState::WATER),
            (
                FluidKind::FlowingLava,
                FluidState::new(FluidKind::Lava, 8, false),
            ),
            (FluidKind::Lava, FluidState::new(FluidKind::Lava, 8, false)),
        ] {
            for falling in [false, true] {
                for amount in 1..=8_u8 {
                    let state = FluidState::new(kind, amount, falling);
                    let shape = cache
                        .shape(&mut Above(above), state, BlockPos::new(1, 1, 1))
                        .unwrap();
                    let canonical = if state.is_source() || falling { 8 } else { amount };
                    assert_eq!(
                        top(&shape),
                        f64::from(f32::from(canonical) / 9.0),
                        "{state:?}"
                    );
                }
            }
        }
        assert_eq!(cache.cached_states(), 22);
    }

    #[test]
    fn consecutive_repeats_keep_each_states_first_height() {
        // The last-state memo must key on the whole packed state, not
        // just the amount: source water and source lava are both amount
        // eight, yet consecutive repeats of each keep their own first
        // height without querying the world, and switching back still
        // finds water's height in the map.
        let mut cache = FluidShapeCache::default();
        let lava = FluidState::new(FluidKind::Lava, 8, false);
        let shape = cache
            .shape(&mut Above(FluidState::EMPTY), FluidState::WATER, BlockPos::new(0, 0, 0))
            .unwrap();
        assert_eq!(top(&shape), f64::from(8.0_f32 / 9.0));
        for _ in 0..2 {
            let hit = cache
                .shape(
                    &mut Flaky { fail: true, above: lava },
                    FluidState::WATER,
                    BlockPos::new(0, 1, 0),
                )
                .unwrap();
            assert_eq!(top(&hit), f64::from(8.0_f32 / 9.0));
        }
        let shape = cache
            .shape(&mut Above(lava), lava, BlockPos::new(0, 0, 0))
            .unwrap();
        assert_eq!(top(&shape), 1.0);
        let hit = cache
            .shape(
                &mut Flaky { fail: true, above: FluidState::EMPTY },
                lava,
                BlockPos::new(0, 1, 0),
            )
            .unwrap();
        assert_eq!(top(&hit), 1.0);
        // Back to water: a map hit, then consecutive repeats again.
        for _ in 0..2 {
            let hit = cache
                .shape(
                    &mut Flaky { fail: true, above: FluidState::WATER },
                    FluidState::WATER,
                    BlockPos::new(0, 2, 0),
                )
                .unwrap();
            assert_eq!(top(&hit), f64::from(8.0_f32 / 9.0));
        }
        assert_eq!(cache.cached_states(), 2);
        // The empty fluid inserts nothing and disturbs no repeat.
        let shape = cache
            .shape(&mut Above(FluidState::WATER), FluidState::EMPTY, BlockPos::new(0, 0, 0))
            .unwrap();
        assert!(shape.is_empty());
        let hit = cache
            .shape(
                &mut Flaky { fail: true, above: FluidState::WATER },
                FluidState::WATER,
                BlockPos::new(0, 3, 0),
            )
            .unwrap();
        assert_eq!(top(&hit), f64::from(8.0_f32 / 9.0));
        // A failed miss neither poisons the memo nor the map: water
        // still repeats, and the failed state computes on its next query.
        let flowing_lava = FluidState::new(FluidKind::FlowingLava, 3, false);
        assert!(cache
            .shape(
                &mut Flaky { fail: true, above: FluidState::EMPTY },
                flowing_lava,
                BlockPos::new(0, 0, 0),
            )
            .is_err());
        assert_eq!(cache.cached_states(), 2);
        let hit = cache
            .shape(
                &mut Flaky { fail: true, above: FluidState::WATER },
                FluidState::WATER,
                BlockPos::new(0, 4, 0),
            )
            .unwrap();
        assert_eq!(top(&hit), f64::from(8.0_f32 / 9.0));
        let shape = cache
            .shape(&mut Above(FluidState::EMPTY), flowing_lava, BlockPos::new(0, 0, 0))
            .unwrap();
        assert_eq!(top(&shape), f64::from(3.0_f32 / 9.0));
        let hit = cache
            .shape(
                &mut Flaky { fail: true, above: lava },
                flowing_lava,
                BlockPos::new(0, 1, 0),
            )
            .unwrap();
        assert_eq!(top(&hit), f64::from(3.0_f32 / 9.0));
        // A noncanonical source amount canonicalizes onto water's key,
        // and its repeat then hits the memo like the canonical state.
        for state in [
            FluidState::new(FluidKind::Water, 3, false),
            FluidState::WATER,
        ] {
            let hit = cache
                .shape(
                    &mut Flaky { fail: true, above: FluidState::WATER },
                    state,
                    BlockPos::new(0, 5, 0),
                )
                .unwrap();
            assert_eq!(top(&hit), f64::from(8.0_f32 / 9.0), "{state:?}");
        }
        assert_eq!(cache.cached_states(), 3);
    }
}
