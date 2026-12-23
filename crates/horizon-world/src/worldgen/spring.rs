//! Spring cavity checks, fluid block placement and immediate scheduled ticks.
use super::{
    DecodeError, Object,
    block_feature::{BlockFeatureError, FeatureBlockBindings},
    block_predicate::PredicateBlockResolver,
    feature::FeatureWorld,
    integer, optional,
    placement::PlacementContext,
    required,
};
use crate::{
    fluid::{FluidBlockBindings, FluidKind, FluidState},
    registry::BlockStateId,
};
use std::sync::Arc;
#[derive(Clone, Debug)]
pub struct SpringFeature {
    state: BlockStateId,
    fluid: FluidKind,
    requires_below: bool,
    rocks: i32,
    holes: i32,
    // Sorted, deduplicated valid blocks in one contiguous slice:
    // membership is tested up to seven times per placement attempt
    // (above, below, the other four neighbours, centre), and
    // scanning a small slice beats chasing BTreeSet nodes for
    // every one of them.
    // `Arc` keeps cloning the feature as cheap as before.
    valid: Arc<[BlockStateId]>,
    air: [BlockStateId; 3],
    // True when no air state is also a valid block, so one
    // neighbour can count as a rock or a hole but never both.
    // Only then do the rock+hole sum bounds in `place` hold; a
    // config listing air as valid can count one neighbour twice.
    disjoint_from_air: bool,
    // True when the configuration alone decides rejection (see
    // `from_json`): decided once at decode, so `place` pays one
    // bool test per attempt instead of re-deriving the bounds
    // from rocks/holes/requires_below/disjoint_from_air on
    // every attempt, most of which reject anyway.
    impossible: bool,
}
impl SpringFeature {
    pub fn from_json(json: &str, bindings: &FeatureBlockBindings<'_>) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        let fluid = FluidState::from_json(required(&object, "state")?.get())
            .map_err(|e| DecodeError::Registry(e.to_string()))?;
        let state = FluidBlockBindings::new(bindings.registry())
            .map_err(|e| DecodeError::Registry(e.to_string()))?
            .block(fluid);
        let requires_below = optional(&object, "requires_block_below")
            .map(|v| serde_json::from_str(v.get()))
            .transpose()?
            .unwrap_or(true);
        let rocks = optional(&object, "rock_count")
            .map(integer)
            .transpose()?
            .unwrap_or(4);
        let holes = optional(&object, "hole_count")
            .map(integer)
            .transpose()?
            .unwrap_or(1);
        // BTreeSet iteration is sorted and deduplicated, which
        // is exactly the layout `is_valid` relies on.
        let valid: Arc<[BlockStateId]> = bindings
            .predicate_block_set(required(&object, "valid_blocks")?.get())?
            .iter()
            .copied()
            .collect::<Vec<_>>()
            .into();
        let air = bindings.air;
        // Decided once here: re-testing the three air states
        // against `valid` on every placement attempt would cost
        // more than the sum bounds below save.
        let disjoint_from_air = !air.iter().any(|state| valid.contains(state));
        // Five neighbours bound both counts, and a required block
        // below is itself one of those neighbours and must be
        // valid, so it contributes at least one rock. When no air
        // state is valid, one neighbour counts as a rock or a
        // hole but never both, so the two targets together are
        // also bounded by five. An empty valid list can never
        // pass the block-above check either. Any of these makes
        // placement impossible whatever the world holds, so the
        // verdict is settled here instead of in `place`.
        let impossible = valid.is_empty()
            || !(0..=5).contains(&rocks)
            || !(0..=5).contains(&holes)
            || (requires_below && rocks == 0)
            || (disjoint_from_air && rocks + holes > 5);
        Ok(Self {
            state,
            fluid: fluid.kind(),
            requires_below,
            rocks,
            holes,
            valid,
            air,
            disjoint_from_air,
            impossible,
        })
    }
    fn is_valid(&self, state: BlockStateId) -> bool {
        // Spring valid-block lists are small, so a linear scan of
        // the contiguous slice wins; only a pathologically long
        // list pays for binary search over the sorted slice.
        if self.valid.len() <= 32 {
            self.valid.contains(&state)
        } else {
            self.valid.binary_search(&state).is_ok()
        }
    }
    pub fn place<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        p: [i32; 3],
    ) -> Result<bool, BlockFeatureError<W::Error>> {
        // Configuration-impossible springs (bounds settled at
        // decode) reject before any world query instead of
        // reading above/below/neighbours only to discover the
        // counts are unreachable.
        if self.impossible {
            return Ok(false);
        }
        let above = [p[0], p[1].wrapping_add(1), p[2]];
        let below = [p[0], p[1].wrapping_sub(1), p[2]];
        if !self.is_valid(world.block(above).map_err(BlockFeatureError::World)?) {
            return Ok(false);
        }
        // Kept for the neighbour count below: `below` is one of the
        // five neighbours, so re-reading it would repeat a world query.
        let mut below_state = None;
        if self.requires_below {
            let state = world.block(below).map_err(BlockFeatureError::World)?;
            if !self.is_valid(state) {
                return Ok(false);
            }
            below_state = Some(state);
        }
        let west = [p[0].wrapping_sub(1), p[1], p[2]];
        let east = [p[0].wrapping_add(1), p[1], p[2]];
        let north = [p[0], p[1], p[2].wrapping_sub(1)];
        let south = [p[0], p[1], p[2].wrapping_add(1)];
        // A cached `below` (requires_block_below) is counted here,
        // once, instead of inside the scan: it already passed
        // `is_valid` above, so its rock contribution is known
        // without rescanning `valid`, and no neighbour needs a
        // position comparison to locate the cached entry. Its hole
        // contribution still needs the air scan when an air state
        // may also be valid. The bounds are checked with the four
        // horizontal neighbours remaining, so a verdict the cached
        // block alone decides still stops before any of them is
        // read. Without the cache its state is unknown, so it
        // stays last in the scan.
        let mut rocks = 0;
        let mut holes = 0;
        let (neighbors, count) = if let Some(state) = below_state {
            rocks = 1;
            if !self.disjoint_from_air && self.air.contains(&state) {
                holes = 1;
            }
            // Only the hole bounds can newly decide here. The
            // decode-time verdict already settled the rest for a
            // required block below: rock target is 1..=5, so the
            // cached rock is neither over it nor out of reach of
            // the four remaining neighbours, and a disjoint
            // rock+hole target sums to at most five, which the
            // cached rock plus four slots always covers. The hole
            // count is the one the cached block may have pushed
            // over target (air itself valid) or left unreachable
            // (five holes wanted, four slots left).
            if holes > self.holes || holes + 4 < self.holes {
                return Ok(false);
            }
            ([west, east, north, south, below], 4)
        } else {
            ([west, east, north, south, below], 5)
        };
        // One pass, one world query per neighbour: counting rocks and
        // holes in separate loops read every neighbour twice. Bail out
        // as soon as the exact counts are decided either way — a count
        // already over target, or one the remaining neighbours (each
        // adds at most one to a count) can no longer reach — instead
        // of querying neighbours that cannot change the verdict. Most
        // spring attempts reject, so this skips the tail of the scan.
        // The sum check is the same idea for both counts at once:
        // when valid and air are disjoint, a neighbour that is
        // neither (dirt beside a stone spring) spends a slot
        // without filling either target, so rocks+holes+remaining
        // falling under the combined target decides the rejection
        // even while each count alone still looks reachable.
        //
        // Only the bounds this neighbour can newly break are tested.
        // Before the loop every bound holds (the decode-time verdict
        // for five unknown neighbours, the cached-below check above
        // for four), and each neighbour moves `remaining` down by
        // one: a count it increments keeps its reachability gap
        // (count and remaining move together) and can only newly go
        // over target, while a count it does not increment cannot
        // newly go over and can only newly become unreachable. The
        // combined sum likewise only falls for a neither neighbour.
        // Testing all five bounds per neighbour therefore re-proved
        // bounds the previous iteration already settled; the guards
        // below test at most two (three for neither, where the sum
        // check also applies) with the same verdict and read count.
        for (index, position) in neighbors[..count].iter().enumerate() {
            let state = world.block(*position).map_err(BlockFeatureError::World)?;
            let rock = self.is_valid(state);
            if rock {
                rocks += 1;
            }
            // When valid and air are disjoint, a rock cannot also
            // be a hole, so the air scan (up to three comparisons
            // per neighbour, most of them rocks in a real cavity)
            // is skipped for rocks. A non-rock may still be air,
            // and when an air state is itself valid a rock may
            // still count as a hole too, so both of those keep
            // the scan.
            let hole = (!rock || !self.disjoint_from_air) && self.air.contains(&state);
            if hole {
                holes += 1;
            }
            let remaining = (count - index - 1) as i32;
            if (rock && rocks > self.rocks)
                || (hole && holes > self.holes)
                || (!rock && rocks + remaining < self.rocks)
                || (!hole && holes + remaining < self.holes)
                || (!rock
                    && !hole
                    && self.disjoint_from_air
                    && rocks + holes + remaining < self.rocks + self.holes)
            {
                return Ok(false);
            }
        }
        if rocks != self.rocks || holes != self.holes {
            return Ok(false);
        }
        // Centre checked last: it is usually air or a valid rock, so
        // it rarely rejects, while the exact neighbour counts reject
        // most attempts. Reading the centre first wasted one world
        // query on every count-rejected attempt; deferring it keeps
        // the same verdict (still checked before any write) and the
        // same read count on success.
        let state = world.block(p).map_err(BlockFeatureError::World)?;
        if !self.air.contains(&state) && !self.is_valid(state) {
            return Ok(false);
        }
        // A rejected write (outside the writable region / build
        // height) placed no fluid: scheduling a tick would leave a
        // phantom fluid tick on a cell that never changed, and
        // reporting success would claim a spring that never landed.
        if !world
            .set_block(p, self.state, 2)
            .map_err(BlockFeatureError::World)?
        {
            return Ok(false);
        }
        world
            .schedule_fluid_tick(p, self.fluid, 0)
            .map_err(BlockFeatureError::Query)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::BlockRegistry;
    use horizon_core::nbt::Tag;
    use std::collections::{BTreeSet, HashMap};

    // air 0, cave_air 1, void_air 2, stone 3, bedrock 4,
    // water levels 5..=20 (source = 5), lava levels 21..=36.
    const AIR: BlockStateId = BlockStateId(0);
    const CAVE_AIR: BlockStateId = BlockStateId(1);
    const STONE: BlockStateId = BlockStateId(3);
    const BEDROCK: BlockStateId = BlockStateId(4);
    const WATER: BlockStateId = BlockStateId(5);

    fn feature(json: &str) -> SpringFeature {
        let plain = |id: &str| Tag::compound([("id", Tag::String(id.into()))]);
        let liquid = |id: &str, level: u32| {
            Tag::compound([
                ("id", Tag::String(id.into())),
                (
                    "properties",
                    Tag::compound([("level", Tag::String(level.to_string().into()))]),
                ),
            ])
        };
        let mut states = vec![
            plain("minecraft:air"),
            plain("minecraft:cave_air"),
            plain("minecraft:void_air"),
            plain("minecraft:stone"),
            plain("minecraft:bedrock"),
        ];
        for level in 0..16 {
            states.push(liquid("minecraft:water", level));
        }
        for level in 0..16 {
            states.push(liquid("minecraft:lava", level));
        }
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("states", Tag::List(states)),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:air", Tag::Int(0)),
                    ("minecraft:cave_air", Tag::Int(1)),
                    ("minecraft:void_air", Tag::Int(2)),
                    ("minecraft:stone", Tag::Int(3)),
                    ("minecraft:bedrock", Tag::Int(4)),
                    ("minecraft:water", Tag::Int(5)),
                    ("minecraft:lava", Tag::Int(21)),
                ]),
            ),
        ]))
        .unwrap();
        let bindings = FeatureBlockBindings::new(&registry, BTreeSet::new()).unwrap();
        SpringFeature::from_json(json, &bindings).unwrap()
    }

    #[derive(Default)]
    struct World {
        blocks: HashMap<[i32; 3], BlockStateId>,
        reads: usize,
        writes: Vec<([i32; 3], BlockStateId, i32)>,
        ticks: Vec<([i32; 3], FluidKind, i32)>,
        reject_writes: bool,
    }
    impl FeatureWorld for World {
        type Error = std::convert::Infallible;
        fn block(&mut self, p: [i32; 3]) -> Result<BlockStateId, Self::Error> {
            self.reads += 1;
            Ok(self.blocks.get(&p).copied().unwrap_or(AIR))
        }
        fn set_block(
            &mut self,
            p: [i32; 3],
            state: BlockStateId,
            flags: i32,
        ) -> Result<bool, Self::Error> {
            if self.reject_writes {
                return Ok(false);
            }
            self.blocks.insert(p, state);
            self.writes.push((p, state, flags));
            Ok(true)
        }
    }
    impl PlacementContext for World {
        fn generation(&self) -> super::super::anchor::WorldGenerationContext {
            super::super::anchor::WorldGenerationContext::new(-64, 384, 63)
        }
        fn min_y(&mut self) -> Result<i32, super::super::placement::PlacementQueryError> {
            Ok(-64)
        }
        fn height(
            &mut self,
            _: crate::heightmap::HeightmapType,
            _: i32,
            _: i32,
        ) -> Result<i32, super::super::placement::PlacementQueryError> {
            Err(super::super::placement::PlacementQueryError::Unavailable)
        }
        fn schedule_fluid_tick(
            &mut self,
            p: [i32; 3],
            fluid: FluidKind,
            delay: i32,
        ) -> Result<(), super::super::placement::PlacementQueryError> {
            self.ticks.push((p, fluid, delay));
            Ok(())
        }
    }

    /// Stone shell around origin: above/below + 3 sides stone,
    /// +x side air — 4 rocks, 1 hole among the 5 neighbours.
    fn shell() -> World {
        let mut world = World::default();
        for p in [[0, 1, 0], [0, -1, 0], [-1, 0, 0], [0, 0, -1], [0, 0, 1]] {
            world.blocks.insert(p, STONE);
        }
        world
    }

    #[test]
    fn defaults_place_water_and_schedule_tick_zero() {
        // Optional fields omitted: requires_block_below=true,
        // rock_count=4, hole_count=1 (vanilla defaults).
        let f = feature(
            r#"{"state":{"id":"minecraft:water"},"valid_blocks":["minecraft:stone"]}"#,
        );
        let mut world = shell();
        assert!(f.place(&mut world, [0, 0, 0]).unwrap());
        assert_eq!(world.writes, [([0, 0, 0], WATER, 2)]);
        assert_eq!(world.ticks, [([0, 0, 0], FluidKind::Water, 0)]);
    }

    #[test]
    fn place_reads_each_block_once() {
        // Above + below + centre + the other four neighbours = 7 world
        // queries; below is reused for the neighbour count and rocks/
        // holes share one pass (separate loops used to read 13).
        let f = feature(
            r#"{"state":{"id":"minecraft:water"},"valid_blocks":["minecraft:stone"]}"#,
        );
        let mut world = shell();
        assert!(f.place(&mut world, [0, 0, 0]).unwrap());
        assert_eq!(world.reads, 7);
    }

    #[test]
    fn decided_counts_stop_reading_neighbours() {
        // Over target: opening the west side too gives a second hole
        // (target 1) at the east neighbour, so north/south/below and
        // the centre (checked only after counts pass) are never
        // queried — above + below + west + east = 4 reads instead
        // of 7, and still no write or tick.
        let f = feature(
            r#"{"state":{"id":"minecraft:water"},"valid_blocks":["minecraft:stone"]}"#,
        );
        let mut world = shell();
        world.blocks.insert([-1, 0, 0], AIR);
        assert!(!f.place(&mut world, [0, 0, 0]).unwrap());
        assert_eq!(world.reads, 4);
        assert!(world.writes.is_empty() && world.ticks.is_empty());

        // Unreachable combined target: rock_count 5 + hole_count 5
        // needs ten neighbour slots when no air state is valid
        // (one neighbour is a rock or a hole, never both), so the
        // configuration alone decides it — not even above/below
        // are queried.
        let f = feature(
            r#"{"state":{"id":"minecraft:water"},"rock_count":5,"hole_count":5,
                "valid_blocks":["minecraft:stone"]}"#,
        );
        let mut world = shell();
        assert!(!f.place(&mut world, [0, 0, 0]).unwrap());
        assert_eq!(world.reads, 0);
        assert!(world.writes.is_empty() && world.ticks.is_empty());

        // Over target via the cached below block: rock_count 1 is
        // already met by below, so the first horizontal stone
        // (west) decides the rejection — east/north/south are never
        // queried. Counting below last read east and north first;
        // now above + below + west = 3 (centre not yet read).
        let f = feature(
            r#"{"state":{"id":"minecraft:water"},"rock_count":1,"hole_count":1,
                "valid_blocks":["minecraft:stone"]}"#,
        );
        let mut world = shell();
        assert!(!f.place(&mut world, [0, 0, 0]).unwrap());
        assert_eq!(world.reads, 3);
        assert!(world.writes.is_empty() && world.ticks.is_empty());
    }

    #[test]
    fn centre_checked_after_counts_but_before_write() {
        let f = feature(
            r#"{"state":{"id":"minecraft:water"},"valid_blocks":["minecraft:stone"]}"#,
        );
        // Counts pass (4 rocks, 1 hole) but centre is neither air
        // nor valid: still rejected, nothing written or scheduled.
        let mut world = shell();
        world.blocks.insert([0, 0, 0], BEDROCK);
        assert!(!f.place(&mut world, [0, 0, 0]).unwrap());
        assert_eq!(world.reads, 7);
        assert!(world.writes.is_empty() && world.ticks.is_empty());
        // Counts reject (second hole at east): centre never read,
        // even though it would also reject — above + below + west
        // + east = 4 reads, one fewer than checking centre first.
        let mut world = shell();
        world.blocks.insert([-1, 0, 0], AIR);
        world.blocks.insert([0, 0, 0], BEDROCK);
        assert!(!f.place(&mut world, [0, 0, 0]).unwrap());
        assert_eq!(world.reads, 4);
        assert!(world.writes.is_empty() && world.ticks.is_empty());
    }

    #[test]
    fn cavity_rejections_write_nothing() {
        let f = feature(
            r#"{"state":{"id":"minecraft:water"},"valid_blocks":["minecraft:stone"]}"#,
        );
        // Above not valid.
        let mut w = shell();
        w.blocks.insert([0, 1, 0], BEDROCK);
        assert!(!f.place(&mut w, [0, 0, 0]).unwrap() && w.writes.is_empty());
        // Below not valid while requires_block_below (default).
        let mut w = shell();
        w.blocks.insert([0, -1, 0], BEDROCK);
        assert!(!f.place(&mut w, [0, 0, 0]).unwrap() && w.writes.is_empty());
        // Centre neither air nor valid.
        let mut w = shell();
        w.blocks.insert([0, 0, 0], BEDROCK);
        assert!(!f.place(&mut w, [0, 0, 0]).unwrap() && w.writes.is_empty());
        // Rock/hole counts off: closing the hole gives 5 rocks, 0 holes.
        let mut w = shell();
        w.blocks.insert([1, 0, 0], STONE);
        assert!(!f.place(&mut w, [0, 0, 0]).unwrap() && w.writes.is_empty());
    }

    #[test]
    fn requires_below_false_and_explicit_counts() {
        let f = feature(
            r#"{"state":{"id":"minecraft:lava"},"requires_block_below":false,
                "rock_count":3,"hole_count":2,"valid_blocks":["minecraft:stone"]}"#,
        );
        let mut w = shell();
        // Below becomes the second hole; rocks drop to 3.
        w.blocks.insert([0, -1, 0], AIR);
        assert!(f.place(&mut w, [0, 0, 0]).unwrap());
        assert_eq!(w.writes.len(), 1);
        assert_eq!(w.ticks, [([0, 0, 0], FluidKind::Lava, 0)]);
    }

    #[test]
    fn rejected_write_schedules_no_tick_and_reports_no_placement() {
        // Cavity checks pass, but the world refuses the fluid write
        // (outside the writable region / build height): no phantom
        // fluid tick may be scheduled for a cell that never changed,
        // and the feature must not report a placement.
        let f = feature(
            r#"{"state":{"id":"minecraft:water"},"valid_blocks":["minecraft:stone"]}"#,
        );
        let mut world = shell();
        world.reject_writes = true;
        assert!(!f.place(&mut world, [0, 0, 0]).unwrap());
        assert!(world.writes.is_empty());
        assert!(world.ticks.is_empty());
        assert_eq!(world.blocks.get(&[0, 0, 0]), None);
    }

    #[test]
    fn impossible_counts_reject_before_any_world_read() {
        // More rocks/holes than the five neighbours can supply, or
        // zero rocks while a valid block below is required (that
        // block is a neighbour and counts as a rock): the verdict
        // is decided by the configuration alone, so not even the
        // above/below blocks may be queried.
        for json in [
            r#"{"state":{"id":"minecraft:water"},"rock_count":6,
                "valid_blocks":["minecraft:stone"]}"#,
            r#"{"state":{"id":"minecraft:water"},"hole_count":6,
                "valid_blocks":["minecraft:stone"]}"#,
            r#"{"state":{"id":"minecraft:water"},"rock_count":0,"hole_count":5,
                "valid_blocks":["minecraft:stone"]}"#,
            // Each count fits alone, but 3 + 3 needs six slots
            // when valid blocks and air are disjoint.
            r#"{"state":{"id":"minecraft:water"},"rock_count":3,"hole_count":3,
                "valid_blocks":["minecraft:stone"]}"#,
        ] {
            let f = feature(json);
            let mut world = shell();
            assert!(!f.place(&mut world, [0, 0, 0]).unwrap());
            assert_eq!(world.reads, 0);
            assert!(world.writes.is_empty() && world.ticks.is_empty());
        }
        // The zero-rock guard is not overbroad: without a required
        // block below, five air neighbours meet rock_count 0 /
        // hole_count 5 and the spring places.
        let f = feature(
            r#"{"state":{"id":"minecraft:water"},"requires_block_below":false,
                "rock_count":0,"hole_count":5,"valid_blocks":["minecraft:stone"]}"#,
        );
        let mut world = World::default();
        world.blocks.insert([0, 1, 0], STONE);
        assert!(f.place(&mut world, [0, 0, 0]).unwrap());
        assert_eq!(world.writes, [([0, 0, 0], WATER, 2)]);
        assert_eq!(world.ticks, [([0, 0, 0], FluidKind::Water, 0)]);
    }

    #[test]
    fn every_valid_block_matches_regardless_of_json_order() {
        // Valid blocks are stored as a sorted slice, not in JSON
        // order: both listed blocks must count as rocks (and pass
        // the above/below checks), an unlisted block must not.
        let f = feature(
            r#"{"state":{"id":"minecraft:water"},
                "valid_blocks":["minecraft:bedrock","minecraft:stone"]}"#,
        );
        let mut world = shell();
        world.blocks.insert([0, 1, 0], BEDROCK);
        world.blocks.insert([-1, 0, 0], BEDROCK);
        world.blocks.insert([0, 0, 1], BEDROCK);
        assert!(f.place(&mut world, [0, 0, 0]).unwrap());
        assert_eq!(world.writes, [([0, 0, 0], WATER, 2)]);

        let f = feature(
            r#"{"state":{"id":"minecraft:water"},
                "valid_blocks":["minecraft:bedrock"]}"#,
        );
        let mut world = shell();
        assert!(!f.place(&mut world, [0, 0, 0]).unwrap());
        assert!(world.writes.is_empty() && world.ticks.is_empty());
    }

    #[test]
    fn neither_neighbour_decides_combined_target_early() {
        // Default target 4 rocks + 1 hole fills all five slots.
        // West is bedrock — neither valid nor air — so after the
        // cached below rock the combined target is already
        // unreachable (1 counted + 3 slots left < 5), even though
        // each count alone still looks reachable. East/north/
        // south and the centre are never queried: above + below
        // + west = 3 reads instead of 6.
        let f = feature(
            r#"{"state":{"id":"minecraft:water"},"valid_blocks":["minecraft:stone"]}"#,
        );
        let mut world = shell();
        world.blocks.insert([-1, 0, 0], BEDROCK);
        assert!(!f.place(&mut world, [0, 0, 0]).unwrap());
        assert_eq!(world.reads, 3);
        assert!(world.writes.is_empty() && world.ticks.is_empty());
    }

    #[test]
    fn air_as_valid_block_counts_as_rock_and_hole() {
        // The sum bounds must not fire when an air state is also
        // valid: five air neighbours then count as 5 rocks and
        // 5 holes at once, and the spring places. Above is stone
        // (valid); below is air, which passes requires_block_below
        // only because air is in valid_blocks.
        let f = feature(
            r#"{"state":{"id":"minecraft:water"},"rock_count":5,"hole_count":5,
                "valid_blocks":["minecraft:stone","minecraft:air"]}"#,
        );
        let mut world = World::default();
        world.blocks.insert([0, 1, 0], STONE);
        assert!(f.place(&mut world, [0, 0, 0]).unwrap());
        assert_eq!(world.writes, [([0, 0, 0], WATER, 2)]);
        assert_eq!(world.ticks, [([0, 0, 0], FluidKind::Water, 0)]);
    }

    #[test]
    fn rock_air_scan_skip_keeps_both_counting_branches() {
        // Disjoint branch: five stone neighbours are 5 rocks and
        // 0 holes — skipping the air scan for rocks must not
        // turn them into holes or drop the placement.
        let f = feature(
            r#"{"state":{"id":"minecraft:water"},"rock_count":5,"hole_count":0,
                "valid_blocks":["minecraft:stone"]}"#,
        );
        let mut world = shell();
        world.blocks.insert([1, 0, 0], STONE);
        assert!(f.place(&mut world, [0, 0, 0]).unwrap());
        assert_eq!(world.writes, [([0, 0, 0], WATER, 2)]);

        // Non-disjoint branch: air is valid, so the air block
        // below counts as rock and hole, while cave_air (air but
        // not valid) counts as a hole only — 4 rocks, 2 holes.
        // Both must still get the air scan.
        let f = feature(
            r#"{"state":{"id":"minecraft:water"},"rock_count":4,"hole_count":2,
                "valid_blocks":["minecraft:stone","minecraft:air"]}"#,
        );
        let mut world = shell();
        world.blocks.insert([0, -1, 0], AIR);
        world.blocks.insert([1, 0, 0], STONE);
        world.blocks.insert([0, 0, 1], CAVE_AIR);
        assert!(f.place(&mut world, [0, 0, 0]).unwrap());
        assert_eq!(world.writes, [([0, 0, 0], WATER, 2)]);
        assert_eq!(world.ticks, [([0, 0, 0], FluidKind::Water, 0)]);
    }

    #[test]
    fn cached_below_alone_decides_before_horizontal_reads() {
        // The cached below block is pre-counted (rock, plus hole
        // when air is valid) and its bounds are checked before
        // the horizontal scan: a verdict it alone decides must
        // stop after above + below = 2 reads.
        // Over target: air is valid and below is air, so the
        // pre-counted hole already exceeds hole_count 0.
        let f = feature(
            r#"{"state":{"id":"minecraft:water"},"rock_count":5,"hole_count":0,
                "valid_blocks":["minecraft:stone","minecraft:air"]}"#,
        );
        let mut world = shell();
        world.blocks.insert([0, -1, 0], AIR);
        world.blocks.insert([1, 0, 0], STONE);
        assert!(!f.place(&mut world, [0, 0, 0]).unwrap());
        assert_eq!(world.reads, 2);
        assert!(world.writes.is_empty() && world.ticks.is_empty());

        // Unreachable: below is stone (rock, no hole) and
        // hole_count 5 cannot be met by the four horizontal
        // neighbours that remain.
        let f = feature(
            r#"{"state":{"id":"minecraft:water"},"rock_count":1,"hole_count":5,
                "valid_blocks":["minecraft:stone","minecraft:air"]}"#,
        );
        let mut world = shell();
        assert!(!f.place(&mut world, [0, 0, 0]).unwrap());
        assert_eq!(world.reads, 2);
        assert!(world.writes.is_empty() && world.ticks.is_empty());
    }

    #[test]
    fn impossible_decided_at_decode_reads_nothing() {
        // Empty valid_blocks: the block above can never be
        // valid, so the spring can never place. Settling that
        // at decode rejects before the above read the old
        // per-attempt guard still paid (1 read -> 0), even in a
        // shell that satisfies every other check.
        let f = feature(r#"{"state":{"id":"minecraft:water"},"valid_blocks":[]}"#);
        let mut world = shell();
        assert!(!f.place(&mut world, [0, 0, 0]).unwrap());
        assert_eq!(world.reads, 0);
        assert!(world.writes.is_empty() && world.ticks.is_empty());

        // Negative targets are outside the five-neighbour bound
        // just like targets over five: the decode-time verdict
        // must keep rejecting them with no world read, exactly
        // as the old per-attempt guard did.
        for json in [
            r#"{"state":{"id":"minecraft:water"},"rock_count":-1,
                "valid_blocks":["minecraft:stone"]}"#,
            r#"{"state":{"id":"minecraft:water"},"hole_count":-1,
                "valid_blocks":["minecraft:stone"]}"#,
        ] {
            let f = feature(json);
            let mut world = shell();
            assert!(!f.place(&mut world, [0, 0, 0]).unwrap());
            assert_eq!(world.reads, 0);
            assert!(world.writes.is_empty() && world.ticks.is_empty());
        }
    }

    #[test]
    fn each_neighbour_category_decides_via_its_own_bound() {
        // The scan tests only the bounds a neighbour can newly
        // break: a count it increments can only go over target,
        // a count it does not increment can only become
        // unreachable. Each category must still decide at the
        // same neighbour (same read count) as testing all bounds.
        // Air is valid in all cases so rock-only, hole-only and
        // both neighbours all occur; below is stone (cached rock).
        //
        // Rock-only neighbours starve the hole target: west and
        // east stone leave hole_count 2 exactly reachable, north
        // stone makes it unreachable (0 holes, 1 slot left) while
        // rocks (4 of 5) are still under target.
        let f = feature(
            r#"{"state":{"id":"minecraft:water"},"rock_count":5,"hole_count":2,
                "valid_blocks":["minecraft:stone","minecraft:air"]}"#,
        );
        let mut world = shell();
        world.blocks.insert([1, 0, 0], STONE);
        assert!(!f.place(&mut world, [0, 0, 0]).unwrap());
        assert_eq!(world.reads, 5);
        assert!(world.writes.is_empty() && world.ticks.is_empty());

        // Hole-only neighbour starves the rock target: cave_air
        // west is a hole but not valid, leaving rock_count 5
        // unreachable (1 cached rock, 3 slots left).
        let f = feature(
            r#"{"state":{"id":"minecraft:water"},"rock_count":5,"hole_count":4,
                "valid_blocks":["minecraft:stone","minecraft:air"]}"#,
        );
        let mut world = shell();
        world.blocks.insert([-1, 0, 0], CAVE_AIR);
        assert!(!f.place(&mut world, [0, 0, 0]).unwrap());
        assert_eq!(world.reads, 3);
        assert!(world.writes.is_empty() && world.ticks.is_empty());

        // Both-count neighbour goes over the hole target: air
        // west is valid and air, so its hole exceeds hole_count 0
        // while its rock stays under rock_count 5.
        let f = feature(
            r#"{"state":{"id":"minecraft:water"},"rock_count":5,"hole_count":0,
                "valid_blocks":["minecraft:stone","minecraft:air"]}"#,
        );
        let mut world = shell();
        world.blocks.insert([-1, 0, 0], AIR);
        assert!(!f.place(&mut world, [0, 0, 0]).unwrap());
        assert_eq!(world.reads, 3);
        assert!(world.writes.is_empty() && world.ticks.is_empty());

        // Both-count neighbours go over the rock target: air west
        // reaches rock_count 2 exactly, air east exceeds it while
        // holes (2 of 4) stay under target.
        let f = feature(
            r#"{"state":{"id":"minecraft:water"},"rock_count":2,"hole_count":4,
                "valid_blocks":["minecraft:stone","minecraft:air"]}"#,
        );
        let mut world = shell();
        world.blocks.insert([-1, 0, 0], AIR);
        assert!(!f.place(&mut world, [0, 0, 0]).unwrap());
        assert_eq!(world.reads, 4);
        assert!(world.writes.is_empty() && world.ticks.is_empty());
    }
}
