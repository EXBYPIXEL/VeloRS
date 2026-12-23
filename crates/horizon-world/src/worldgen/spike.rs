//! Randomized tapered spikes, mirrored lower layers and discontinuous roots.
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    block_predicate::BlockPredicate,
    feature::FeatureWorld,
    placement::{PlacementContext, PlacementQueryError},
    required,
};
use crate::registry::BlockStateId;
use horizon_core::random::{InvalidBound, RandomSource};
#[derive(Clone, Debug)]
pub struct SpikeFeature {
    state: BlockStateId,
    can_place_on: BlockPredicate,
    can_replace: BlockPredicate,
    air: [BlockStateId; 3],
}
#[derive(Debug)]
pub enum SpikeError<E> {
    World(E),
    Query(PlacementQueryError),
    Random(InvalidBound),
    WorkLimit,
}
impl<E: std::fmt::Display> std::fmt::Display for SpikeError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::Query(e) => e.fmt(f),
            Self::Random(e) => e.fmt(f),
            Self::WorkLimit => f.write_str("spike work limit exceeded"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for SpikeError<E> {}
impl SpikeFeature {
    pub fn from_json(json: &str, bindings: &FeatureBlockBindings<'_>) -> Result<Self, DecodeError> {
        Self::decode(json, bindings, 0, &mut 65536)
    }
    pub(crate) fn decode(
        json: &str,
        bindings: &FeatureBlockBindings<'_>,
        depth: usize,
        remaining: &mut usize,
    ) -> Result<Self, DecodeError> {
        if depth > 128 || *remaining == 0 {
            return Err(DecodeError::Field("spike depth or work"));
        }
        *remaining -= 1;
        let object: Object = serde_json::from_str(json)?;
        Ok(Self {
            state: bindings
                .codec
                .decode(required(&object, "state")?.get(), false)
                .map_err(|e| DecodeError::Registry(e.to_string()))?,
            can_place_on: BlockPredicate::decode_with_blocks(
                required(&object, "can_place_on")?.get(),
                depth + 1,
                remaining,
                Some(bindings),
            )?,
            can_replace: BlockPredicate::decode_with_blocks(
                required(&object, "can_replace")?.get(),
                depth + 1,
                remaining,
                Some(bindings),
            )?,
            air: bindings.air,
        })
    }
    pub fn place<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        random: &mut impl RandomSource,
        mut origin: [i32; 3],
    ) -> Result<bool, SpikeError<W::Error>> {
        let mut budget = 1_048_576;
        // Descend through air to the first non-air block, stopping at
        // min_y + 2. The origin read comes first so a non-air origin
        // never queries min_y; the rest is one column scan (worlds skip
        // all-air sections) instead of a block read plus a min_y query
        // per step. Budget accounting matches the old per-step loop
        // exactly: one unit per block read, WorkLimit if air outlasts
        // the budget. saturating_add also keeps a min_y near i32::MAX
        // from wrapping the floor to a huge negative descent.
        spend(&mut budget)?;
        if self
            .air
            .contains(&world.block(origin).map_err(SpikeError::World)?)
        {
            let floor = world
                .min_y()
                .map_err(SpikeError::Query)?
                .saturating_add(2);
            if origin[1] > floor {
                let span = i64::from(origin[1]) - i64::from(floor);
                let limit = span.min(budget as i64) as i32;
                let start = [origin[0], origin[1] - 1, origin[2]];
                let y = world
                    .scan_column(start, -1, limit, |s| self.air.contains(&s))
                    .map_err(SpikeError::World)?;
                if y == start[1] - limit {
                    // Every scanned block was air.
                    budget -= limit as usize;
                    if i64::from(limit) < span {
                        return Err(SpikeError::WorkLimit);
                    }
                    origin[1] = floor;
                } else {
                    budget -= (origin[1] - y).clamp(0, limit) as usize;
                    origin[1] = y;
                }
            }
        }
        if !self
            .can_place_on
            .test(world, origin)
            .map_err(SpikeError::Query)?
        {
            return Ok(false);
        }
        origin[1] = origin[1].wrapping_add(random.next_int_bound(4).map_err(SpikeError::Random)?);
        let height = random.next_int_bound(4).map_err(SpikeError::Random)? + 7;
        let base = height / 4 + random.next_int_bound(2).map_err(SpikeError::Random)?;
        if base > 1 && random.next_int_bound(60).map_err(SpikeError::Random)? == 0 {
            origin[1] =
                origin[1].wrapping_add(10 + random.next_int_bound(30).map_err(SpikeError::Random)?);
        }
        let roots = (base - 1).clamp(0, 1);
        // Mirrored-layer cells inside the root footprint that are
        // known to hold the spike state once the layer pass ends,
        // indexed [x + 1][z + 1][layer]. The roots below start at
        // origin - 1 and descend through exactly these cells; without
        // this record each root re-reads them from the world only to
        // learn they are the spike's own blocks and move on. Only
        // cells confirmed spike (already spike, or the write was
        // accepted) are recorded: a cell `place_part` left untouched
        // is re-read by the root as before, so a `can_replace`
        // predicate whose answer changed with the neighbouring
        // writes is still honoured. Layer < height <= 10 bounds the
        // depth index.
        let mut mirrored_spike = [[[false; 10]; 3]; 3];
        for layer in 0..height {
            let radius = (1.0 - layer as f32 / height as f32) * base as f32;
            let ceil = radius.ceil() as i32;
            for x in -ceil..=ceil {
                let fx = x.abs() as f32 - 0.25;
                for z in -ceil..=ceil {
                    let fz = z.abs() as f32 - 0.25;
                    if (x != 0 || z != 0) && fx * fx + fz * fz > radius * radius {
                        continue;
                    }
                    if (x == -ceil || x == ceil || z == -ceil || z == ceil)
                        && random.next_float() > 0.75
                    {
                        continue;
                    }
                    self.place_part(world, offset(origin, [x, layer, z]))?;
                    if layer != 0 && ceil > 1 {
                        let spike =
                            self.place_part(world, offset(origin, [x, -layer, z]))?;
                        if spike && x.abs() <= roots && z.abs() <= roots {
                            mirrored_spike[(x + 1) as usize][(z + 1) as usize]
                                [layer as usize] = true;
                        }
                    }
                }
            }
        }
        for x in -roots..=roots {
            for z in -roots..=roots {
                let mut p = offset(origin, [x, -1, z]);
                let mut remaining = 50;
                if x.abs() == 1 && z.abs() == 1 {
                    remaining = random.next_int_bound(5).map_err(SpikeError::Random)?;
                }
                while p[1] > 50 {
                    spend(&mut budget)?;
                    // A mirrored cell recorded above is known spike:
                    // descending through it needs no world read (the
                    // budget spend, descent and random sequence below
                    // are unchanged, so work-limit and root shape are
                    // exactly as when it was re-read).
                    let depth = i64::from(origin[1]) - i64::from(p[1]);
                    let known_spike = (1..10).contains(&depth)
                        && mirrored_spike[(x + 1) as usize][(z + 1) as usize]
                            [depth as usize];
                    if !known_spike {
                        let state = world.block(p).map_err(SpikeError::World)?;
                        // The spike's own blocks never stop a root, so
                        // test that before `can_replace`: roots commonly
                        // descend through the mirrored layers just
                        // placed, and the predicate query there cannot
                        // change the outcome — it only costs a world
                        // query per cell and can abort the whole
                        // placement with a spurious query error.
                        if !self.air.contains(&state)
                            && state != self.state
                            && !self.can_replace.test(world, p).map_err(SpikeError::Query)?
                        {
                            break;
                        }
                        // As in `place_part`, a cell already holding
                        // the spike state (the mirrored layers just
                        // placed, or an earlier spike) needs no write:
                        // rewriting it only costs a world write per
                        // such cell and fires update side effects for
                        // a no-op.
                        if state != self.state {
                            world
                                .set_block(p, self.state, 3)
                                .map_err(SpikeError::World)?;
                        }
                    }
                    p[1] = p[1].wrapping_sub(1);
                    remaining -= 1;
                    if remaining <= 0 {
                        p[1] = p[1].wrapping_sub(
                            random.next_int_bound(5).map_err(SpikeError::Random)? + 1,
                        );
                        remaining = random.next_int_bound(5).map_err(SpikeError::Random)?;
                    }
                }
            }
        }
        Ok(true)
    }
    /// Place one spike cell; returns whether the cell holds the
    /// spike state afterwards (it already did, or the write was
    /// accepted), so callers can avoid re-reading it from the world.
    fn place_part<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        p: [i32; 3],
    ) -> Result<bool, SpikeError<W::Error>> {
        let state = world.block(p).map_err(SpikeError::World)?;
        // A cell already holding the spike state needs no write, so
        // `can_replace` must not be queried for it either: the answer
        // cannot change the outcome, the query only costs a world
        // lookup per overlapping cell (spikes commonly overlap an
        // earlier spike) and can abort the whole placement with a
        // spurious query error. Skipping the redundant `set_block`
        // also avoids its update side effects for a no-op write.
        if state == self.state {
            return Ok(true);
        }
        if self.air.contains(&state)
            || self.can_replace.test(world, p).map_err(SpikeError::Query)?
        {
            return world
                .set_block(p, self.state, 3)
                .map_err(SpikeError::World);
        }
        Ok(false)
    }
}
fn offset(p: [i32; 3], d: [i32; 3]) -> [i32; 3] {
    std::array::from_fn(|i| p[i].wrapping_add(d[i]))
}
fn spend<E>(remaining: &mut usize) -> Result<(), SpikeError<E>> {
    if *remaining == 0 {
        return Err(SpikeError::WorkLimit);
    }
    *remaining -= 1;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heightmap::HeightmapType;
    use horizon_core::random::LegacyRandom;

    const AIR: BlockStateId = BlockStateId(0);
    const SPIKE: BlockStateId = BlockStateId(10);
    const GROUND: BlockStateId = BlockStateId(20);

    fn feature(can_place_on: bool) -> SpikeFeature {
        SpikeFeature {
            state: SPIKE,
            can_place_on: if can_place_on {
                BlockPredicate::True
            } else {
                BlockPredicate::Not(Box::new(BlockPredicate::True))
            },
            can_replace: BlockPredicate::Not(Box::new(BlockPredicate::True)),
            air: [AIR, BlockStateId(1), BlockStateId(2)],
        }
    }

    /// Air above an optional ground plane (`y <= ground` is solid).
    /// `scan_column` answers from the plane directly, like a world
    /// skipping all-air sections: it performs no per-block reads.
    #[derive(Default)]
    struct World {
        ground: Option<i32>,
        reads: usize,
        read_positions: Vec<[i32; 3]>,
        min_y_calls: usize,
        scans: Vec<([i32; 3], i32, i32)>,
        writes: Vec<[i32; 3]>,
    }
    impl FeatureWorld for World {
        type Error = String;
        fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, String> {
            self.reads += 1;
            self.read_positions.push(position);
            // Every write this feature makes is the spike state, so a
            // written cell reads back as spike (mirrored layers are
            // visible to the roots descending through them).
            if self.writes.contains(&position) {
                return Ok(SPIKE);
            }
            Ok(match self.ground {
                Some(ground) if position[1] <= ground => GROUND,
                _ => AIR,
            })
        }
        fn scan_column(
            &mut self,
            position: [i32; 3],
            step: i32,
            limit: i32,
            _keep: impl FnMut(BlockStateId) -> bool,
        ) -> Result<i32, String> {
            self.scans.push((position, step, limit));
            let start = position[1];
            Ok(match self.ground {
                Some(ground) if ground >= start => start,
                Some(ground) if ground >= start - limit + 1 => ground,
                _ => start - limit,
            })
        }
        fn set_block(
            &mut self,
            position: [i32; 3],
            _state: BlockStateId,
            _flags: i32,
        ) -> Result<bool, String> {
            self.writes.push(position);
            Ok(true)
        }
    }
    impl PlacementContext for World {
        fn generation(&self) -> super::super::anchor::WorldGenerationContext {
            super::super::anchor::WorldGenerationContext::new(-64, 384, 63)
        }
        fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
            self.min_y_calls += 1;
            Ok(-64)
        }
        fn height(&mut self, _: HeightmapType, _: i32, _: i32) -> Result<i32, PlacementQueryError> {
            Ok(0)
        }
    }

    #[test]
    fn descent_is_one_scan_and_one_min_y_query() {
        // Ground at 60, origin 40 blocks above it in air; refusal by
        // can_place_on isolates the descent from placement writes.
        let mut world = World {
            ground: Some(60),
            ..Default::default()
        };
        let mut rng = LegacyRandom::new(1);
        assert!(!feature(false)
            .place(&mut world, &mut rng, [0, 100, 0])
            .unwrap());
        assert_eq!(world.reads, 1, "only the origin block is read directly");
        assert_eq!(world.min_y_calls, 1);
        assert_eq!(world.scans, vec![([0, 99, 0], -1, 162)]);
        assert!(world.writes.is_empty());
    }

    #[test]
    fn spike_lands_on_the_ground_the_scan_found() {
        let mut world = World {
            ground: Some(60),
            ..Default::default()
        };
        let mut rng = LegacyRandom::new(42);
        assert!(feature(true)
            .place(&mut world, &mut rng, [0, 100, 0])
            .unwrap());
        assert!(!world.writes.is_empty());
        assert!(
            world.writes.iter().all(|p| p[1] > 60),
            "no write at or below the ground plane: {:?}",
            world.writes
        );
    }

    #[test]
    fn all_air_descent_stops_at_min_y_plus_two() {
        let mut world = World::default();
        let mut rng = LegacyRandom::new(1);
        assert!(!feature(false)
            .place(&mut world, &mut rng, [0, 0, 0])
            .unwrap());
        assert_eq!(world.reads, 1);
        assert_eq!(world.min_y_calls, 1);
        // Span from y=0 down to the floor at -64 + 2.
        assert_eq!(world.scans, vec![([0, -1, 0], -1, 62)]);
    }

    #[test]
    fn non_air_origin_never_queries_min_y_or_scans() {
        let mut world = World {
            ground: Some(100),
            ..Default::default()
        };
        let mut rng = LegacyRandom::new(1);
        assert!(!feature(false)
            .place(&mut world, &mut rng, [0, 100, 0])
            .unwrap());
        assert_eq!(world.reads, 1);
        assert_eq!(world.min_y_calls, 0);
        assert!(world.scans.is_empty());
    }

    #[test]
    fn air_outlasting_the_budget_is_work_limit_without_block_reads() {
        let mut world = World::default();
        let mut rng = LegacyRandom::new(1);
        let result = feature(true).place(&mut world, &mut rng, [0, 2_000_000, 0]);
        assert!(matches!(result, Err(SpikeError::WorkLimit)));
        assert_eq!(world.reads, 1);
        assert_eq!(world.min_y_calls, 1);
        // One budget unit spent on the origin read, the rest bounds
        // the scan exactly as the old per-step loop was bounded.
        assert_eq!(world.scans, vec![([0, 1_999_999, 0], -1, 1_048_575)]);
        assert!(world.writes.is_empty());
    }

    #[test]
    fn roots_descend_through_own_spike_without_querying_can_replace() {
        // Seed 256: raise 3, height 10, base 3, no tall jump, so the
        // spike lands on the ground at 50, its origin rises to 53 and
        // the mirrored layers write spike at y 52 and 51 in the center
        // column — exactly the cells the center root then descends
        // through. `can_replace` errors if it is ever queried at those
        // heights (MatchingBlocks needs `block_state`, which this
        // world leaves unavailable); outside them it is plain false.
        // The root must not query it for the spike's own blocks.
        use super::super::anchor::VerticalAnchor;
        let mut spike = feature(true);
        spike.can_replace = BlockPredicate::All(vec![
            BlockPredicate::HeightRange {
                min: VerticalAnchor::Absolute(51),
                max: VerticalAnchor::Absolute(52),
            },
            BlockPredicate::MatchingBlocks {
                states: std::sync::Arc::new(std::collections::BTreeSet::new()),
                offset: [0, 0, 0],
            },
        ]);
        let mut world = World {
            ground: Some(50),
            ..Default::default()
        };
        let mut rng = LegacyRandom::new(256);
        assert!(spike.place(&mut world, &mut rng, [0, 100, 0]).unwrap());
        assert!(world.writes.contains(&[0, 52, 0]), "{:?}", world.writes);
        assert!(world.writes.contains(&[0, 51, 0]), "{:?}", world.writes);
    }

    #[test]
    fn roots_do_not_rewrite_own_spike_cells() {
        // Same seed/ground as the root test above: the mirrored
        // layers write spike at [0, 52, 0] and [0, 51, 0], and the
        // center root then descends through exactly those cells.
        // Descending through them must not write them a second time:
        // each stays in `writes` exactly once, from the layer pass.
        let mut world = World {
            ground: Some(50),
            ..Default::default()
        };
        let mut rng = LegacyRandom::new(256);
        assert!(feature(true)
            .place(&mut world, &mut rng, [0, 100, 0])
            .unwrap());
        for mirrored in [[0, 52, 0], [0, 51, 0]] {
            assert_eq!(
                world.writes.iter().filter(|p| **p == mirrored).count(),
                1,
                "{mirrored:?} rewritten by a root: {:?}",
                world.writes
            );
        }
    }

    #[test]
    fn layers_skip_cells_already_holding_the_spike_state() {
        // Same seed/ground as the root test above: origin rises to
        // 53, so the center column of layers 0 and 1 is [0, 53, 0]
        // and [0, 54, 0]. Seed those cells as an earlier spike left
        // them (the test world reads written cells back as spike).
        // `can_replace` errors if queried at those heights, as in
        // the root test; every other cell the layers or roots query
        // it for is air (short-circuited), own spike, or outside the
        // height range. Placement must succeed without querying it
        // for the pre-existing spike cells, and must not rewrite
        // them: each seeded cell stays in `writes` exactly once.
        use super::super::anchor::VerticalAnchor;
        let mut spike = feature(true);
        spike.can_replace = BlockPredicate::All(vec![
            BlockPredicate::HeightRange {
                min: VerticalAnchor::Absolute(53),
                max: VerticalAnchor::Absolute(54),
            },
            BlockPredicate::MatchingBlocks {
                states: std::sync::Arc::new(std::collections::BTreeSet::new()),
                offset: [0, 0, 0],
            },
        ]);
        let mut world = World {
            ground: Some(50),
            writes: vec![[0, 53, 0], [0, 54, 0]],
            ..Default::default()
        };
        let mut rng = LegacyRandom::new(256);
        assert!(spike.place(&mut world, &mut rng, [0, 100, 0]).unwrap());
        for seeded in [[0, 53, 0], [0, 54, 0]] {
            assert_eq!(
                world.writes.iter().filter(|p| **p == seeded).count(),
                1,
                "{seeded:?} rewritten: {:?}",
                world.writes
            );
        }
    }

    #[test]
    fn roots_do_not_reread_mirrored_spike_cells() {
        // Same seed/ground as the root tests above: origin rises to
        // 53, height 10, base 3, so mirrored layers 1 and 2 write
        // spike at y 52 and 51 for the whole root footprint
        // (x, z in -1..=1: inside the circle, never on the random
        // edge, air above the ground at 50). The roots then descend
        // through exactly those cells. Each such cell must be read
        // exactly once — by the mirrored layer placing it — and
        // written exactly once; a root re-reading it to discover it
        // is the spike's own block is the wasted world query this
        // guards against.
        let mut world = World {
            ground: Some(50),
            ..Default::default()
        };
        let mut rng = LegacyRandom::new(256);
        assert!(feature(true)
            .place(&mut world, &mut rng, [0, 100, 0])
            .unwrap());
        for x in -1..=1 {
            for z in -1..=1 {
                for y in [51, 52] {
                    let cell = [x, y, z];
                    assert_eq!(
                        world.read_positions.iter().filter(|p| **p == cell).count(),
                        1,
                        "{cell:?} re-read by a root: {:?}",
                        world.read_positions
                    );
                    assert_eq!(
                        world.writes.iter().filter(|p| **p == cell).count(),
                        1,
                        "{cell:?} rewritten: {:?}",
                        world.writes
                    );
                }
            }
        }
    }
}
