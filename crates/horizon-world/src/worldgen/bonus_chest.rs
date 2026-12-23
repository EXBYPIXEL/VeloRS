//! Spawn bonus chest search, loot-table assignment and surrounding torches.
use super::{
    DecodeError,
    block_feature::FeatureBlockBindings,
    feature::FeatureWorld,
    placement::{PlacementContext, PlacementQueryError},
};
use crate::{heightmap::HeightmapType, registry::BlockStateId};
use horizon_core::random::{InvalidBound, RandomSource};
#[derive(Clone, Debug)]
pub struct BonusChestFeature {
    air: [BlockStateId; 3],
    chest: BlockStateId,
    torch: BlockStateId,
}
#[derive(Debug)]
pub enum BonusChestError<E> {
    World(E),
    Query(PlacementQueryError),
    Random(InvalidBound),
}
impl<E: std::fmt::Display> std::fmt::Display for BonusChestError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::Query(e) => e.fmt(f),
            Self::Random(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for BonusChestError<E> {}
impl BonusChestFeature {
    pub fn new(bindings: &FeatureBlockBindings<'_>) -> Result<Self, DecodeError> {
        let get = |name| {
            bindings
                .registry()
                .default_state(name)
                .ok_or_else(|| DecodeError::Registry(format!("unknown bonus chest block {name}")))
        };
        Ok(Self {
            air: bindings.air,
            chest: get("minecraft:chest")?,
            torch: get("minecraft:torch")?,
        })
    }
    pub fn place<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> Result<bool, BonusChestError<W::Error>> {
        // Vanilla builds the 16x16 candidate list (x outer, z inner) and
        // shuffles all 256 positions with `Util.shuffle`. Shuffling the
        // x and z axes separately is not a uniform permutation of the
        // columns: every z of the first x is tried before the second x,
        // so on partially blocked ground the chest is biased into that
        // first column. It also desyncs the random stream (30 bounded
        // draws of 16..=2 instead of 255 of 256..=2), shifting the loot
        // seed and every later feature drawing from the same source.
        // Vanilla searches `origin..=origin + 15` on both axes; it does
        // not snap the origin down to its chunk corner. Snapping shifts
        // the whole search area west/north whenever the origin is not
        // chunk-aligned (a `/place feature` position, or an origin a
        // placement modifier moved): the chest could land up to 15
        // blocks outside the intended 16x16, and the eastern/southern
        // strip of that area was never searched at all. Columns past
        // the world edge are dropped instead of wrapping to the
        // opposite edge, so the shuffle only ever permutes real
        // candidates (still all 256 away from the edge, keeping the
        // vanilla draw sequence).
        // Build each axis once (at most 32 checked adds) instead of
        // re-checking every z offset for all 16 x columns (272).
        // Offsets only grow, so the first overflow ends that axis:
        // every larger offset would overflow too. The candidate list
        // keeps the exact x-outer/z-inner order and count, so the
        // shuffle below draws the identical bounds as before.
        let mut xs = [0; 16];
        let mut x_count = 0;
        for dx in 0..16 {
            let Some(x) = origin[0].checked_add(dx) else {
                break;
            };
            xs[x_count] = x;
            x_count += 1;
        }
        let mut zs = [0; 16];
        let mut z_count = 0;
        for dz in 0..16 {
            let Some(z) = origin[2].checked_add(dz) else {
                break;
            };
            zs[z_count] = z;
            z_count += 1;
        }
        let mut candidates = [(0, 0); 256];
        let mut count = 0;
        for &x in &xs[..x_count] {
            for &z in &zs[..z_count] {
                candidates[count] = (x, z);
                count += 1;
            }
        }
        random
            .shuffle(&mut candidates[..count])
            .map_err(BonusChestError::Random)?;
        // Build bounds, resolved once: a column filled to the build
        // limit reports `height == max_y + 1`, and the cell there
        // reads as void air -- which is in the air set below -- while
        // the decoration world's write there is silently dropped yet
        // still answers `Ok(true)` and its loot assignment is a
        // no-op on the void-air state. Without this check such a
        // column "placed" an invisible, loot-less chest, reported
        // success, and stopped the search before the remaining
        // columns that could really take it. Skipping it here also
        // saves the block query for a cell that can never hold the
        // chest. `i64` bounds cannot wrap for hand-built contexts
        // (zero/negative height then correctly rejects every `y`).
        let generation = world.generation();
        let min_y = i64::from(generation.min_y);
        let max_y = min_y + i64::from(generation.height) - 1;
        // A candidate column across the queryable/writable region edge
        // must not abort the whole search while other columns can still
        // take the chest (the same reason torch failures below only skip
        // that torch, and a rejected chest write only skips its column).
        // Keep the first such error, though: if no column places, it is
        // returned instead of a plain `false`, so a caller can still
        // tell "region unavailable, retry" from "searched, no room".
        let mut first_error = None;
        for (x, z) in candidates[..count].iter().copied() {
            let y = match world.height(HeightmapType::MotionBlockingNoLeaves, x, z) {
                Ok(y) => y,
                Err(e) => {
                    first_error.get_or_insert(BonusChestError::Query(e));
                    continue;
                }
            };
            if i64::from(y) < min_y || i64::from(y) > max_y {
                continue;
            }
            let p = [x, y, z];
            let state = match world.block(p) {
                Ok(state) => state,
                Err(e) => {
                    first_error.get_or_insert(BonusChestError::World(e));
                    continue;
                }
            };
            // Vanilla accepts only an empty (air) cell here
            // (`isEmptyBlock`), the same test the torches below use.
            // Accepting any collision-empty state instead let the
            // chest replace the tall grass, flower or snow layer
            // topping a column: on grassy spawn ground the first
            // shuffled column almost always took the chest, where
            // vanilla skips every plant-topped column and lands on
            // the first truly empty one (a different column, and the
            // plant survives). It also cost a collision-shape query
            // (registry hash lookups plus a shape clone in the
            // decoration world) for every non-air candidate, and a
            // query failure there could mask a plain "no room" as a
            // retryable region error.
            if !self.air.contains(&state) {
                continue;
            }
            // Bedrock harmonization: a rejected chest write (outside the
            // writable region / build height) is not a placement. Keep
            // searching instead of assigning loot and torches around a
            // chest that never landed and reporting success.
            match world.set_block(p, self.chest, 2) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(e) => {
                    first_error.get_or_insert(BonusChestError::World(e));
                    continue;
                }
            }
            // A loot assignment failure after the chest write must not
            // abort with `?`: the chest is already in the world, so an
            // error here leaves an empty, torch-less chest behind and a
            // caller retry would place a second one. Roll the column
            // back to its previous state and keep searching, keeping
            // the error like the candidate-stage failures above. Only
            // if the rollback itself is rejected does the chest stay
            // committed; then fall through to the torches and report
            // the placement, for the same no-duplicate reason a torch
            // failure below does not fail the feature.
            if let Err(e) =
                world.set_block_entity_loot_table(p, "minecraft:chests/spawn_bonus_chest", random)
            {
                if matches!(world.set_block(p, state, 2), Ok(true)) {
                    first_error.get_or_insert(BonusChestError::Query(e));
                    continue;
                }
            }
            for [dx, dz] in [[0, -1], [1, 0], [0, 1], [-1, 0]] {
                // Never wrap a torch to the opposite edge of the world.
                let (Some(tx), Some(tz)) = (x.checked_add(dx), z.checked_add(dz)) else {
                    continue;
                };
                let at = [tx, y, tz];
                // The chest and its loot are already committed, so a
                // torch is pure decoration: a neighbour across the chunk
                // edge may be outside the queryable/writable region, and
                // failing the whole feature here would report an error
                // for a placed chest (a retry would then duplicate it)
                // and skip the remaining torches. Skip only this torch.
                // Vanilla only torches an empty (air) cell: without this
                // check a torch overwrites any solid neighbour (trunk,
                // wall, terrain) whose ground below is sturdy. Checking
                // air first also skips the survival query for solids.
                let Ok(state) = world.block(at) else { continue };
                if !self.air.contains(&state) {
                    continue;
                }
                if !matches!(world.block_survives(self.torch, at), Ok(true)) {
                    continue;
                }
                let _ = world.set_block(at, self.torch, 2);
            }
            return Ok(true);
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::random::LegacyRandom;

    const AIR: BlockStateId = BlockStateId(0);
    const CHEST: BlockStateId = BlockStateId(1);
    const TORCH: BlockStateId = BlockStateId(2);
    const SOLID: BlockStateId = BlockStateId(3);

    #[derive(Default)]
    struct World {
        /// Chest writes to reject before accepting one.
        reject_chests: usize,
        /// Only columns at this x are air; `None` means every column is air.
        air_x: Option<i32>,
        writes: Vec<([i32; 3], BlockStateId, bool)>,
        block_calls: usize,
        /// Height every column reports; `None` means 64.
        height_override: Option<i32>,
        /// Columns to report above the build limit before normal ones.
        out_of_bounds_heights: usize,
        loot_calls: usize,
        survives_calls: usize,
        /// Torch-stage failures to inject once each, in loop order.
        fail_torch_queries: usize,
        fail_torch_survives: usize,
        fail_torch_writes: usize,
        /// Candidate-stage failures to inject, in search order.
        fail_heights: usize,
        fail_candidate_blocks: usize,
        /// Collision queries seen; the search must never make one.
        collision_calls: usize,
        fail_chest_write_errors: usize,
        /// Loot assignments to fail before accepting one.
        fail_loot: usize,
        /// Rollback (previous-state) writes to reject.
        reject_rollbacks: usize,
        /// Treat `SOLID` as collision-empty (e.g. tall grass).
        collision_empty_solid: bool,
    }

    impl FeatureWorld for World {
        type Error = String;
        fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, String> {
            self.block_calls += 1;
            if self.fail_candidate_blocks > 0 {
                self.fail_candidate_blocks -= 1;
                return Err("candidate column outside region".into());
            }
            // Candidate queries happen before any chest write; a query
            // after the accepted chest is a torch-neighbour query.
            if self.fail_torch_queries > 0
                && self
                    .writes
                    .iter()
                    .any(|&(_, state, accepted)| state == CHEST && accepted)
            {
                self.fail_torch_queries -= 1;
                return Err("torch neighbour outside region".into());
            }
            Ok(match self.air_x {
                Some(x) if position[0] != x => SOLID,
                _ => AIR,
            })
        }
        fn set_block(
            &mut self,
            position: [i32; 3],
            state: BlockStateId,
            _flags: i32,
        ) -> Result<bool, String> {
            if state == TORCH && self.fail_torch_writes > 0 {
                self.fail_torch_writes -= 1;
                return Err("torch write outside region".into());
            }
            if state == CHEST && self.fail_chest_write_errors > 0 {
                self.fail_chest_write_errors -= 1;
                return Err("chest write outside region".into());
            }
            // The only previous-state write is a loot-failure rollback
            // restoring air; every other non-chest write is a torch.
            let accepted = if state == AIR && self.reject_rollbacks > 0 {
                self.reject_rollbacks -= 1;
                false
            } else {
                state != CHEST || {
                    let accept = self.reject_chests == 0;
                    self.reject_chests = self.reject_chests.saturating_sub(1);
                    accept
                }
            };
            self.writes.push((position, state, accepted));
            Ok(accepted)
        }
    }

    impl PlacementContext for World {
        fn generation(&self) -> super::super::anchor::WorldGenerationContext {
            super::super::anchor::WorldGenerationContext::new(-64, 384, 63)
        }
        fn state_collision_empty(
            &mut self,
            state: BlockStateId,
            _position: [i32; 3],
        ) -> Result<bool, PlacementQueryError> {
            self.collision_calls += 1;
            Ok(state == AIR || (self.collision_empty_solid && state == SOLID))
        }
        fn set_block_entity_loot_table(
            &mut self,
            _position: [i32; 3],
            _table: &str,
            _random: &mut impl RandomSource,
        ) -> Result<(), PlacementQueryError> {
            self.loot_calls += 1;
            if self.fail_loot > 0 {
                self.fail_loot -= 1;
                return Err(PlacementQueryError::Unavailable);
            }
            Ok(())
        }
        fn block_survives(
            &mut self,
            _state: BlockStateId,
            _position: [i32; 3],
        ) -> Result<bool, PlacementQueryError> {
            self.survives_calls += 1;
            if self.fail_torch_survives > 0 {
                self.fail_torch_survives -= 1;
                return Err(PlacementQueryError::Unavailable);
            }
            Ok(true)
        }
        fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
            Ok(-64)
        }
        fn height(
            &mut self,
            _: HeightmapType,
            _: i32,
            _: i32,
        ) -> Result<i32, PlacementQueryError> {
            if self.fail_heights > 0 {
                self.fail_heights -= 1;
                return Err(PlacementQueryError::Unavailable);
            }
            if self.out_of_bounds_heights > 0 {
                self.out_of_bounds_heights -= 1;
                // One above this world's max_y (min_y -64, height 384).
                return Ok(320);
            }
            Ok(self.height_override.unwrap_or(64))
        }
    }

    fn feature() -> BonusChestFeature {
        BonusChestFeature {
            air: [AIR, BlockStateId(4), BlockStateId(5)],
            chest: CHEST,
            torch: TORCH,
        }
    }

    #[test]
    fn rejected_chest_write_is_not_a_placement() {
        let mut world = World {
            reject_chests: usize::MAX,
            ..Default::default()
        };
        let placed = feature()
            .place(&mut world, &mut LegacyRandom::new(1), [0, 64, 0])
            .unwrap();
        assert!(!placed);
        assert_eq!(world.loot_calls, 0);
        assert!(world.writes.iter().all(|&(_, state, _)| state == CHEST));

        // One rejection keeps searching and lands on a later column.
        let mut world = World {
            reject_chests: 1,
            ..Default::default()
        };
        let placed = feature()
            .place(&mut world, &mut LegacyRandom::new(1), [0, 64, 0])
            .unwrap();
        assert!(placed);
        assert_eq!(world.loot_calls, 1);
        assert_eq!(
            world
                .writes
                .iter()
                .filter(|&&(_, state, accepted)| state == CHEST && accepted)
                .count(),
            1
        );
    }

    #[test]
    fn column_outside_the_build_height_is_skipped_not_a_false_placement() {
        // This world's bounds are min_y -64, height 384, so
        // max_y is 319. A column filled to the limit reports
        // height 320 and its cell reads as void air (in the air
        // set), while the write there is dropped yet answered
        // `Ok(true)`: it must be skipped -- without even a block
        // query -- instead of reporting a chest that never landed.
        for height in [320, -65] {
            let mut world = World {
                height_override: Some(height),
                ..Default::default()
            };
            let placed = feature()
                .place(&mut world, &mut LegacyRandom::new(1), [0, 64, 0])
                .unwrap();
            assert!(!placed, "height {height}");
            assert_eq!(world.loot_calls, 0);
            assert!(world.writes.is_empty());
            assert_eq!(world.block_calls, 0);
        }

        // The inclusive bounds themselves still place.
        for height in [319, -64] {
            let mut world = World {
                height_override: Some(height),
                ..Default::default()
            };
            let placed = feature()
                .place(&mut world, &mut LegacyRandom::new(1), [0, 64, 0])
                .unwrap();
            assert!(placed, "height {height}");
            let chest = world
                .writes
                .iter()
                .find(|&&(_, state, accepted)| state == CHEST && accepted)
                .map(|&(p, _, _)| p)
                .unwrap();
            assert_eq!(chest[1], height);
            assert_eq!(world.loot_calls, 1);
        }

        // Out-of-bounds columns shuffled first do not stop the
        // search: the first in-bounds column takes the chest.
        // Block queries are that one candidate plus four torches;
        // the three skipped columns are never queried.
        let mut world = World {
            out_of_bounds_heights: 3,
            ..Default::default()
        };
        let placed = feature()
            .place(&mut world, &mut LegacyRandom::new(1), [0, 64, 0])
            .unwrap();
        assert!(placed);
        assert_eq!(world.loot_calls, 1);
        assert_eq!(world.block_calls, 5);
        let chest = world
            .writes
            .iter()
            .find(|&&(_, state, accepted)| state == CHEST && accepted)
            .map(|&(p, _, _)| p)
            .unwrap();
        assert_eq!(chest[1], 64);
    }

    #[test]
    fn loot_failure_rolls_the_chest_back_and_keeps_searching() {
        // The first chest lands but its loot assignment fails (e.g.
        // the block-entity write is outside the writable region):
        // the column must be restored and a later column must get
        // the looted chest, instead of an error leaving an empty
        // chest behind for a caller retry to duplicate.
        let mut world = World {
            fail_loot: 1,
            ..Default::default()
        };
        let placed = feature()
            .place(&mut world, &mut LegacyRandom::new(1), [0, 64, 0])
            .unwrap();
        assert!(placed);
        assert_eq!(world.loot_calls, 2);
        let chests: Vec<[i32; 3]> = world
            .writes
            .iter()
            .filter(|&&(_, state, accepted)| state == CHEST && accepted)
            .map(|&(p, _, _)| p)
            .collect();
        assert_eq!(chests.len(), 2);
        assert_ne!(chests[0], chests[1]);
        // Exactly one rollback, restoring air over the first chest.
        let rollbacks: Vec<[i32; 3]> = world
            .writes
            .iter()
            .filter(|&&(_, state, accepted)| state == AIR && accepted)
            .map(|&(p, _, _)| p)
            .collect();
        assert_eq!(rollbacks, vec![chests[0]]);
        // Torches only around the surviving, looted chest.
        assert_eq!(
            world
                .writes
                .iter()
                .filter(|&&(_, state, _)| state == TORCH)
                .count(),
            4
        );

        // If loot fails on every candidate column, each chest is
        // rolled back, no torch is placed, and the first loot error
        // is reported instead of a plain `false`.
        let mut world = World {
            air_x: Some(5),
            fail_loot: usize::MAX,
            ..Default::default()
        };
        let result = feature().place(&mut world, &mut LegacyRandom::new(1), [0, 64, 0]);
        assert!(matches!(result, Err(BonusChestError::Query(_))));
        assert_eq!(world.loot_calls, 16);
        assert_eq!(
            world
                .writes
                .iter()
                .filter(|&&(_, state, accepted)| state == AIR && accepted)
                .count(),
            16
        );
        assert!(world.writes.iter().all(|&(_, state, _)| state != TORCH));

        // If the rollback itself is rejected the chest is committed:
        // report the placement (with its torches) rather than an
        // error a retry would turn into a second chest.
        let mut world = World {
            fail_loot: 1,
            reject_rollbacks: 1,
            ..Default::default()
        };
        let placed = feature()
            .place(&mut world, &mut LegacyRandom::new(1), [0, 64, 0])
            .unwrap();
        assert!(placed);
        assert_eq!(world.loot_calls, 1);
        assert_eq!(
            world
                .writes
                .iter()
                .filter(|&&(_, state, accepted)| state == CHEST && accepted)
                .count(),
            1
        );
        assert_eq!(
            world
                .writes
                .iter()
                .filter(|&&(_, state, _)| state == TORCH)
                .count(),
            4
        );
    }

    #[test]
    fn search_area_starts_at_the_origin_not_the_chunk_corner() {
        // Unaligned origin (e.g. `/place feature` at x=5): vanilla
        // searches x=5..=20, so the only air column, at the eastern
        // edge x=20, must be found. Snapping the origin down to the
        // chunk corner searched x=0..=15 instead and placed nothing.
        let mut world = World {
            air_x: Some(20),
            ..Default::default()
        };
        let placed = feature()
            .place(&mut world, &mut LegacyRandom::new(1), [5, 64, 7])
            .unwrap();
        assert!(placed);
        let chest = world
            .writes
            .iter()
            .find(|&&(_, state, accepted)| state == CHEST && accepted)
            .map(|&(p, _, _)| p)
            .unwrap();
        assert_eq!(chest[0], 20);
        assert!((7..=22).contains(&chest[2]));

        // The mirror image: an air column just west of the origin is
        // inside the origin's chunk but outside the vanilla search
        // area, so it must not receive the chest.
        let mut world = World {
            air_x: Some(4),
            ..Default::default()
        };
        let placed = feature()
            .place(&mut world, &mut LegacyRandom::new(1), [5, 64, 7])
            .unwrap();
        assert!(!placed);
        assert_eq!(world.loot_calls, 0);
        assert!(world.writes.is_empty());
    }

    #[test]
    fn collision_empty_non_air_column_is_skipped_not_replaced() {
        // Every column but x=5 is topped by a collision-empty
        // non-air block (tall grass / flower / snow layer). Vanilla
        // `isEmptyBlock` skips those columns, so the chest must land
        // on the one air column instead of replacing the plant on
        // whichever column shuffled first, and the search must not
        // spend a collision query on any candidate.
        let mut world = World {
            air_x: Some(5),
            collision_empty_solid: true,
            ..Default::default()
        };
        let placed = feature()
            .place(&mut world, &mut LegacyRandom::new(1), [0, 64, 0])
            .unwrap();
        assert!(placed);
        let chest = world
            .writes
            .iter()
            .find(|&&(_, state, accepted)| state == CHEST && accepted)
            .map(|&(p, _, _)| p)
            .unwrap();
        assert_eq!(chest[0], 5);
        assert_eq!(world.collision_calls, 0);

        // If every column is plant-topped there is no placement at
        // all (and no error): the plants are left standing.
        let mut world = World {
            air_x: Some(-1),
            collision_empty_solid: true,
            ..Default::default()
        };
        let placed = feature()
            .place(&mut world, &mut LegacyRandom::new(1), [0, 64, 0])
            .unwrap();
        assert!(!placed);
        assert_eq!(world.loot_calls, 0);
        assert!(world.writes.is_empty());
        assert_eq!(world.collision_calls, 0);
    }

    #[test]
    fn torch_never_wraps_to_the_opposite_world_edge() {
        let mut world = World {
            air_x: Some(i32::MAX),
            ..Default::default()
        };
        let placed = feature()
            .place(
                &mut world,
                &mut LegacyRandom::new(1),
                [i32::MAX, 64, 0],
            )
            .unwrap();
        assert!(placed);
        assert!(world.writes.iter().all(|&(p, _, _)| p[0] != i32::MIN));
        // North and south torches land in the air column; west is solid
        // and east is out of range, so neither is queried or overwritten.
        assert_eq!(
            world
                .writes
                .iter()
                .filter(|&&(_, state, _)| state == TORCH)
                .count(),
            2
        );
        assert_eq!(world.survives_calls, 2);
    }

    #[test]
    fn torch_never_overwrites_a_solid_neighbour() {
        // Only the x=5 column is air, so the chest lands there and its
        // east/west neighbours are solid while north/south are air.
        let mut world = World {
            air_x: Some(5),
            ..Default::default()
        };
        let placed = feature()
            .place(&mut world, &mut LegacyRandom::new(1), [0, 64, 0])
            .unwrap();
        assert!(placed);
        let chest = world
            .writes
            .iter()
            .find(|&&(_, state, accepted)| state == CHEST && accepted)
            .map(|&(p, _, _)| p)
            .unwrap();
        assert_eq!(chest[0], 5);
        let torches: Vec<[i32; 3]> = world
            .writes
            .iter()
            .filter(|&&(_, state, _)| state == TORCH)
            .map(|&(p, _, _)| p)
            .collect();
        assert_eq!(
            torches,
            vec![[5, chest[1], chest[2] - 1], [5, chest[1], chest[2] + 1]]
        );
        // Solid neighbours are rejected by the air check alone.
        assert_eq!(world.survives_calls, 2);
    }

    #[test]
    fn torch_failure_after_placement_neither_fails_nor_stops_the_rest() {
        // North torch query, east survival query and south torch write
        // all fail (e.g. neighbours across the chunk edge, outside the
        // writable region); the west torch must still land and the
        // already-placed, already-looted chest must report success, so
        // a caller retry cannot duplicate it.
        let mut world = World {
            fail_torch_queries: 1,
            fail_torch_survives: 1,
            fail_torch_writes: 1,
            ..Default::default()
        };
        let placed = feature()
            .place(&mut world, &mut LegacyRandom::new(1), [0, 64, 0])
            .unwrap();
        assert!(placed);
        assert_eq!(world.loot_calls, 1);
        assert_eq!(
            world
                .writes
                .iter()
                .filter(|&&(_, state, accepted)| state == CHEST && accepted)
                .count(),
            1
        );
        assert_eq!(
            world
                .writes
                .iter()
                .filter(|&&(_, state, _)| state == TORCH)
                .count(),
            1
        );
        // East (failed), south and west survival queries ran; north was
        // skipped by its failed block query.
        assert_eq!(world.survives_calls, 3);
    }

    #[test]
    fn unavailable_candidate_column_does_not_abort_the_search() {
        // The first shuffled column is outside the queryable/writable
        // region at each candidate stage in turn; the chest must land
        // on a later column instead of the whole feature erroring out
        // with 255 columns unsearched.
        for mut world in [
            World {
                fail_heights: 1,
                ..Default::default()
            },
            World {
                fail_candidate_blocks: 1,
                ..Default::default()
            },
            World {
                fail_chest_write_errors: 1,
                ..Default::default()
            },
        ] {
            let placed = feature()
                .place(&mut world, &mut LegacyRandom::new(1), [0, 64, 0])
                .unwrap();
            assert!(placed);
            assert_eq!(world.loot_calls, 1);
            assert_eq!(
                world
                    .writes
                    .iter()
                    .filter(|&&(_, state, accepted)| state == CHEST && accepted)
                    .count(),
                1
            );
        }

        // If every column is unavailable, the first error is still
        // reported (not a plain `false`), so the caller can retry once
        // the region is queryable instead of losing the chest.
        let mut world = World {
            fail_heights: usize::MAX,
            ..Default::default()
        };
        let result = feature().place(&mut world, &mut LegacyRandom::new(1), [0, 64, 0]);
        assert!(matches!(result, Err(BonusChestError::Query(_))));
        assert_eq!(world.loot_calls, 0);
        assert!(world.writes.is_empty());
    }

    /// Records every bounded draw so the shuffle's draw sequence (the
    /// part that must match vanilla `Util.shuffle` over 256 candidates)
    /// can be asserted exactly.
    struct RecordingRandom {
        inner: LegacyRandom,
        bounds: Vec<i32>,
    }

    impl RandomSource for RecordingRandom {
        type Positional = <LegacyRandom as RandomSource>::Positional;
        fn set_seed(&mut self, seed: i64) {
            self.inner.set_seed(seed);
        }
        fn next_int(&mut self) -> i32 {
            self.inner.next_int()
        }
        fn next_int_bound(&mut self, bound: i32) -> Result<i32, InvalidBound> {
            self.bounds.push(bound);
            self.inner.next_int_bound(bound)
        }
        fn next_long(&mut self) -> i64 {
            self.inner.next_long()
        }
        fn next_boolean(&mut self) -> bool {
            self.inner.next_boolean()
        }
        fn next_float(&mut self) -> f32 {
            self.inner.next_float()
        }
        fn next_double(&mut self) -> f64 {
            self.inner.next_double()
        }
        fn next_gaussian(&mut self) -> f64 {
            self.inner.next_gaussian()
        }
        fn fork_positional(&mut self) -> Self::Positional {
            self.inner.fork_positional()
        }
        fn fork(&mut self) -> Self {
            Self {
                inner: self.inner.fork(),
                bounds: Vec::new(),
            }
        }
    }

    #[test]
    fn candidate_area_truncates_at_both_world_edges_without_wrapping() {
        // Origin one block from the edge on both axes: the axis
        // precomputation must stop at the first overflowing offset,
        // leaving a 2x2 candidate list (shuffle bounds 4, 3, 2)
        // instead of wrapping to `i32::MIN` or padding the list
        // back up to 256 with duplicate columns.
        let mut world = World::default();
        let mut random = RecordingRandom {
            inner: LegacyRandom::new(1),
            bounds: Vec::new(),
        };
        let placed = feature()
            .place(
                &mut world,
                &mut random,
                [i32::MAX - 1, 64, i32::MAX - 1],
            )
            .unwrap();
        assert!(placed);
        assert_eq!(random.bounds, vec![4, 3, 2]);
        let chest = world
            .writes
            .iter()
            .find(|&&(_, state, accepted)| state == CHEST && accepted)
            .map(|&(p, _, _)| p)
            .unwrap();
        assert!((i32::MAX - 1..=i32::MAX).contains(&chest[0]));
        assert!((i32::MAX - 1..=i32::MAX).contains(&chest[2]));
        // Torches may step one block west/north of the search area,
        // but nothing may wrap to the opposite edge.
        assert!(
            world
                .writes
                .iter()
                .all(|&(p, _, _)| p[0] >= i32::MAX - 2 && p[2] >= i32::MAX - 2)
        );
    }

    #[test]
    fn candidate_shuffle_is_one_vanilla_shuffle_of_all_256_columns() {
        let mut world = World::default();
        let mut random = RecordingRandom {
            inner: LegacyRandom::new(1),
            bounds: Vec::new(),
        };
        let placed = feature().place(&mut world, &mut random, [0, 64, 0]).unwrap();
        assert!(placed);
        // One Fisher-Yates pass over the whole 16x16 list: bounds
        // 256, 255, ..., 2. Shuffling each axis separately would draw
        // 16..=2 twice and try all z of one x before the next x.
        assert_eq!(random.bounds, (2..=256).rev().collect::<Vec<_>>());
    }
}
