//! Water-column floor scans and randomized magma replacement in occluded cells.
//!
//! Bedrock harmonization: Bedrock splits water into `minecraft:water` and
//! `minecraft:flowing_water` where Java has the single `minecraft:water`
//! block, so the water set is the union of both spellings when the
//! registry carries the flowing form (a Java-shaped registry without it
//! still binds; same union as `blue_ice`). Binding only
//! `minecraft:water` made a flowing-water origin fail the entry gate and
//! stopped both column scans at the first flowing cell, so magma never
//! placed under flowing water. The set is frozen as a sorted
//! `Arc<[BlockStateId]>` slice: membership binary-searches one contiguous
//! slice instead of chasing `BTreeSet` nodes on every scan cell and
//! candidate.
use super::{
    DecodeError, Object, block_feature::FeatureBlockBindings,
    block_predicate::PredicateBlockResolver, feature::FeatureWorld, int_range, number_text,
    required,
};
use crate::{block_properties::BoundOcclusionFaces, registry::BlockStateId};
use horizon_core::{geometry::Direction, random::RandomSource};
use std::sync::Arc;
#[derive(Clone, Debug)]
pub struct UnderwaterMagmaFeature {
    search: i32,
    radius: i32,
    probability: f32,
    water: Arc<[BlockStateId]>,
    air: [BlockStateId; 3],
    magma: BlockStateId,
    faces: BoundOcclusionFaces,
}
#[derive(Debug)]
pub enum UnderwaterMagmaError<E> {
    World(E),
    Registry(std::io::Error),
    InvalidColumn,
    WorkLimit,
}
impl<E: std::fmt::Display> std::fmt::Display for UnderwaterMagmaError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::Registry(e) => e.fmt(f),
            Self::InvalidColumn => f.write_str("negative scanned column height"),
            Self::WorkLimit => f.write_str("magma placement work limit exceeded"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for UnderwaterMagmaError<E> {}
impl UnderwaterMagmaFeature {
    pub fn from_json(json: &str, bindings: &FeatureBlockBindings<'_>) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        let probability = number_text(required(
            &object,
            "placement_probability_per_valid_position",
        )?)?
        .parse::<f64>()
        .map_err(|_| DecodeError::Field("magma probability"))?;
        // Validate before narrowing: `1.0000001_f64 as f32` rounds to 1.0
        // and would slip past the range check. `-0.0` is inside the range
        // (vanilla's float-range codec accepts it) and behaves as `0.0`;
        // rejecting it on its sign bit refused a valid datapack value.
        // The `+ 0.0` normalizes it to `+0.0` after narrowing.
        if !(0.0..=1.0).contains(&probability) {
            return Err(DecodeError::Field("magma probability"));
        }
        let probability = probability as f32 + 0.0;
        Ok(Self {
            search: int_range(
                required(&object, "floor_search_range")?,
                "magma floor range",
                0,
                512,
            )?,
            radius: int_range(
                required(&object, "placement_radius_around_floor")?,
                "magma radius",
                0,
                64,
            )?,
            probability,
            water: water_set(bindings)?,
            air: bindings.air,
            magma: bindings
                .registry()
                .default_state("minecraft:magma_block")
                .ok_or(DecodeError::Field("magma block"))?,
            faces: bindings
                .occlusion_faces
                .clone()
                .ok_or(DecodeError::Field("magma occlusion bindings"))?,
        })
    }
    pub fn place<W: FeatureWorld>(
        &self,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> Result<bool, UnderwaterMagmaError<W::Error>> {
        if !self.is_water(world.block(origin).map_err(UnderwaterMagmaError::World)?) {
            return Ok(false);
        }
        if self.search <= 0 {
            return Ok(false);
        }
        // Vanilla scans move up to `search` cells from the origin while the
        // current cell is water, ending on the first non-water cell or on
        // the capped cell `search` away when the column runs past the range.
        // `scan_column` is that walk (with the region fast path); the old
        // hand loop moved only `search - 1` cells and then dropped the
        // ceiling entirely when it was not found, so tall columns that
        // vanilla rejects still placed magma. The origin is already known
        // to be water, so each scan starts one cell out with one less
        // limit: the endpoints (and the capped-endpoint reads below) are
        // exactly the ones a scan from the origin would reach, without
        // re-reading the origin twice.
        let ceiling = world
            .scan_column(
                [origin[0], origin[1].wrapping_add(1), origin[2]],
                1,
                self.search - 1,
                |state| self.is_water(state),
            )
            .map_err(UnderwaterMagmaError::World)?;
        // A scan that stopped short of `search` ended on a non-water cell,
        // but a capped scan ends on a cell it never read: if that cell is
        // still water the column runs past the range. The height check
        // below cannot tell that apart from a column exactly `search`
        // tall (both give `height == search` when the other end is one
        // cell from the origin), so a too-tall column slipped through and
        // magma landed on a floor outside the search range. Only the
        // capped endpoints need the extra read. The ceiling endpoint is
        // checked before the floor scan: a capped ceiling still in water
        // rejects on its own (the floor is one or more cells below the
        // origin, so the height already exceeds `search`), and checking
        // it here skips the whole floor scan on that reject path — the
        // common one for an origin under deep water.
        if ceiling.wrapping_sub(origin[1]) == self.search
            && self.is_water(
                world
                    .block([origin[0], ceiling, origin[2]])
                    .map_err(UnderwaterMagmaError::World)?,
            )
        {
            return Ok(false);
        }
        let floor = world
            .scan_column(
                [origin[0], origin[1].wrapping_sub(1), origin[2]],
                -1,
                self.search - 1,
                |state| self.is_water(state),
            )
            .map_err(UnderwaterMagmaError::World)?;
        if origin[1].wrapping_sub(floor) == self.search
            && self.is_water(
                world
                    .block([origin[0], floor, origin[2]])
                    .map_err(UnderwaterMagmaError::World)?,
            )
        {
            return Ok(false);
        }
        let height = ceiling.wrapping_sub(floor).wrapping_sub(1);
        if height < 0 || height > self.search {
            return Ok(false);
        }
        let center = [origin[0], floor, origin[2]];
        // `radius` is validated to 0..=64 at decode, so every side is
        // exactly `2 * radius + 1` cells starting at `center - radius`,
        // even when the cube wraps past an i32 edge. Deriving the size
        // from wrapped min/max endpoints instead gave a negative size
        // there: the counters then ran until the work limit errored
        // after millions of wasted positions instead of placing.
        let min: [i32; 3] = std::array::from_fn(|i| center[i].wrapping_sub(self.radius));
        let size = self.radius * 2 + 1;
        // Nested counters instead of deriving each position from a flat
        // index: the old loop paid three i32 divisions per position (up
        // to 2,146,689 of them at radius 64). The visit order is exactly
        // the old one — x fastest, then y, then z — so the RNG stream
        // and the placement sequence are unchanged. No per-position work
        // counter either: `radius` is validated to 0..=64 at decode (the
        // only constructor; the fields are private), so the largest cube
        // is 129^3 = 2,146,689 positions and the old 8,388,608 limit
        // could never fire — it only cost a compare and an increment on
        // every position.
        let mut any = false;
        let mut z = 0;
        while z != size {
            let pz = min[2].wrapping_add(z);
            z += 1;
            let mut y = 0;
            while y != size {
                let py = min[1].wrapping_add(y);
                y += 1;
                let mut x = 0;
                while x != size {
                    let p = [min[0].wrapping_add(x), py, pz];
                    x += 1;
                    if random.next_float() < self.probability && self.valid(world, p)? {
                        // A refused write (outside the write zone /
                        // upgrade height at the Bedrock boundary) placed
                        // nothing; `place` must not report success for it.
                        any |= world
                            .set_block(p, self.magma, 2)
                            .map_err(UnderwaterMagmaError::World)?;
                    }
                }
            }
        }
        Ok(any)
    }
    fn is_water(&self, state: BlockStateId) -> bool {
        self.water.binary_search(&state).is_ok()
    }
    fn valid<W: FeatureWorld>(
        &self,
        world: &mut W,
        p: [i32; 3],
    ) -> Result<bool, UnderwaterMagmaError<W::Error>> {
        let state = world.block(p).map_err(UnderwaterMagmaError::World)?;
        if self.is_water(state) || self.air.contains(&state) {
            return Ok(false);
        }
        if !self.occluded(world, [p[0], p[1].wrapping_sub(1), p[2]], Direction::Up)? {
            return Ok(false);
        }
        for direction in [
            Direction::North,
            Direction::East,
            Direction::South,
            Direction::West,
        ] {
            let step = direction.normal();
            let at = std::array::from_fn(|i| p[i].wrapping_add(step[i]));
            if !self.occluded(world, at, direction.opposite())? {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn occluded<W: FeatureWorld>(
        &self,
        world: &mut W,
        p: [i32; 3],
        direction: Direction,
    ) -> Result<bool, UnderwaterMagmaError<W::Error>> {
        let state = world.block(p).map_err(UnderwaterMagmaError::World)?;
        self.faces
            .is_full(state, direction)
            .map_err(UnderwaterMagmaError::Registry)
    }
}

/// Every water state under both spellings (see the module docs), frozen
/// as a strictly sorted slice for binary-search membership; a state
/// reachable under both spellings collapses to one entry.
fn water_set(bindings: &FeatureBlockBindings<'_>) -> Result<Arc<[BlockStateId]>, DecodeError> {
    let mut ids: Vec<BlockStateId> = bindings
        .predicate_block_set(r#""minecraft:water""#)?
        .iter()
        .copied()
        .collect();
    if let Some(flowing) = bindings.blocks.get("minecraft:flowing_water") {
        ids.extend(flowing.iter().copied());
    }
    ids.sort_unstable();
    ids.dedup();
    Ok(ids.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::BlockRegistry;
    use horizon_core::{nbt::Tag, random::LegacyRandom};
    use std::collections::{BTreeMap, BTreeSet};

    const WATER: BlockStateId = BlockStateId(1);
    const AIR: BlockStateId = BlockStateId(2);
    const STONE: BlockStateId = BlockStateId(5);
    const MAGMA: BlockStateId = BlockStateId(6);

    struct World {
        blocks: BTreeMap<[i32; 3], BlockStateId>,
        placed: Vec<[i32; 3]>,
        reads: usize,
        refuse_writes: bool,
    }
    impl FeatureWorld for World {
        type Error = std::io::Error;
        fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, Self::Error> {
            self.reads += 1;
            Ok(self.blocks.get(&position).copied().unwrap_or(STONE))
        }
        fn set_block(
            &mut self,
            position: [i32; 3],
            state: BlockStateId,
            _flags: i32,
        ) -> Result<bool, Self::Error> {
            if self.refuse_writes {
                return Ok(false);
            }
            self.blocks.insert(position, state);
            self.placed.push(position);
            Ok(true)
        }
    }

    fn feature(search: i32) -> UnderwaterMagmaFeature {
        UnderwaterMagmaFeature {
            search,
            radius: 0,
            probability: 1.0,
            water: Arc::from(vec![WATER]),
            air: [AIR, BlockStateId(3), BlockStateId(4)],
            magma: MAGMA,
            faces: BoundOcclusionFaces {
                states: Arc::from(vec![0, 0, 0, 0, 0, 0xff, 0xff]),
            },
        }
    }

    fn world(water: std::ops::RangeInclusive<i32>) -> World {
        let mut blocks: BTreeMap<[i32; 3], BlockStateId> =
            water.clone().map(|y| ([0, y, 0], WATER)).collect();
        blocks.insert([0, water.end() + 1, 0], AIR);
        World {
            blocks,
            placed: Vec::new(),
            reads: 0,
            refuse_writes: false,
        }
    }

    #[test]
    fn floor_exactly_at_search_range_is_found() {
        // Water y=6..=10, stone floor at y=5: exactly `search` below the
        // origin. The old scan stopped one cell short and placed nothing.
        let mut world = world(6..=10);
        let placed = feature(5)
            .place(&mut world, &mut LegacyRandom::new(0), [0, 10, 0])
            .unwrap();
        assert!(placed);
        assert_eq!(world.placed, [[0, 5, 0]]);
    }

    #[test]
    fn capped_scan_endpoint_still_water_is_rejected() {
        // Floor side: water y=5..=10 (6 tall) with the origin at the top.
        // The floor scan caps at y=5, which is still water, yet the height
        // arithmetic gives exactly `search`, so the old code accepted and
        // radius 1 reached the real floor at y=4, outside the range.
        let mut world = world(5..=10);
        let mut wide = feature(5);
        wide.radius = 1;
        let placed = wide
            .place(&mut world, &mut LegacyRandom::new(0), [0, 10, 0])
            .unwrap();
        assert!(!placed);
        assert!(world.placed.is_empty());

        // Ceiling side: floor one below the origin, water running far
        // above it. The ceiling scan caps at y=15, still water, and the
        // height arithmetic again gives exactly `search`.
        let mut world = world(10..=30);
        let placed = feature(5)
            .place(&mut world, &mut LegacyRandom::new(0), [0, 10, 0])
            .unwrap();
        assert!(!placed);
        assert!(world.placed.is_empty());
    }

    #[test]
    fn capped_ceiling_rejects_without_floor_scan() {
        // Regression for checking the capped ceiling endpoint before the
        // floor scan: water y=10..=30 with the origin at the bottom and
        // `search` 5 caps the ceiling scan at y=15, still water, which
        // rejects on its own. Reads: origin 1, ceiling scan 4 (y=11..=14,
        // capped at the unread y=15), capped-endpoint read 1 — 6 total.
        // Checking both endpoints after both scans also ran the floor
        // scan (1 more read of the stone at y=9) before rejecting.
        let mut world = world(10..=30);
        let placed = feature(5)
            .place(&mut world, &mut LegacyRandom::new(0), [0, 10, 0])
            .unwrap();
        assert!(!placed);
        assert!(world.placed.is_empty());
        assert_eq!(world.reads, 6);
    }

    #[test]
    fn column_taller_than_search_range_is_rejected() {
        // Floor 2 below the origin but water running far above it: the
        // capped ceiling (y=15) makes the column height 6 > search 5, so
        // vanilla places nothing. The old code ignored the unfound ceiling.
        let mut world = world(9..=30);
        let placed = feature(5)
            .place(&mut world, &mut LegacyRandom::new(0), [0, 10, 0])
            .unwrap();
        assert!(!placed);
        assert!(world.placed.is_empty());
    }

    #[test]
    fn refused_writes_do_not_report_placement() {
        // Same valid floor as `floor_exactly_at_search_range_is_found`,
        // but every write is refused (write zone / upgrade height): the
        // old code ignored the `Ok(false)` and still reported success.
        let mut world = world(6..=10);
        world.refuse_writes = true;
        let placed = feature(5)
            .place(&mut world, &mut LegacyRandom::new(0), [0, 10, 0])
            .unwrap();
        assert!(!placed);
        assert!(world.placed.is_empty());
    }

    #[test]
    fn radius_cube_visit_order_is_x_then_y_then_z() {
        // Regression for the nested-counter cube walk that replaced the
        // flat-index division loop: positions must still be visited x
        // fastest, then y, then z, or the RNG stream and placement
        // sequence diverge from vanilla. Water y=6..=10, floor y=5,
        // radius 1: the water cell (0,6,0) and its four horizontal
        // neighbours (water is not occluding) are the only invalid
        // cells of the 27; the other 22 place in exactly this order.
        let mut world = world(6..=10);
        let mut wide = feature(5);
        wide.radius = 1;
        let placed = wide
            .place(&mut world, &mut LegacyRandom::new(0), [0, 10, 0])
            .unwrap();
        assert!(placed);
        assert_eq!(
            world.placed,
            [
                [-1, 4, -1],
                [0, 4, -1],
                [1, 4, -1],
                [-1, 5, -1],
                [0, 5, -1],
                [1, 5, -1],
                [-1, 6, -1],
                [1, 6, -1],
                [-1, 4, 0],
                [0, 4, 0],
                [1, 4, 0],
                [-1, 5, 0],
                [0, 5, 0],
                [1, 5, 0],
                [-1, 4, 1],
                [0, 4, 1],
                [1, 4, 1],
                [-1, 5, 1],
                [0, 5, 1],
                [1, 5, 1],
                [-1, 6, 1],
                [1, 6, 1],
            ]
        );
    }

    #[test]
    fn radius_cube_wrapping_past_i32_edge_still_places() {
        // Regression: the cube size used to be derived from the wrapped
        // min/max endpoints, so a center within `radius` of i32::MAX
        // produced a negative size and the walk burned positions until
        // the work limit errored instead of placing. The side is always
        // `2 * radius + 1` from `center - radius`, wrapping through
        // i32::MIN. Same column as the visit-order test, shifted to the
        // edge: x visits MAX-1, MAX, then MIN, and the same 22 cells
        // place (water cell plus its four horizontal neighbours invalid).
        let mut blocks: BTreeMap<[i32; 3], BlockStateId> =
            (6..=10).map(|y| ([i32::MAX, y, 0], WATER)).collect();
        blocks.insert([i32::MAX, 11, 0], AIR);
        let mut world = World {
            blocks,
            placed: Vec::new(),
            reads: 0,
            refuse_writes: false,
        };
        let mut wide = feature(5);
        wide.radius = 1;
        let placed = wide
            .place(&mut world, &mut LegacyRandom::new(0), [i32::MAX, 10, 0])
            .unwrap();
        assert!(placed);
        let (a, b, c) = (i32::MAX - 1, i32::MAX, i32::MIN);
        assert_eq!(
            world.placed,
            [
                [a, 4, -1],
                [b, 4, -1],
                [c, 4, -1],
                [a, 5, -1],
                [b, 5, -1],
                [c, 5, -1],
                [a, 6, -1],
                [c, 6, -1],
                [a, 4, 0],
                [b, 4, 0],
                [c, 4, 0],
                [a, 5, 0],
                [b, 5, 0],
                [c, 5, 0],
                [a, 4, 1],
                [b, 4, 1],
                [c, 4, 1],
                [a, 5, 1],
                [b, 5, 1],
                [c, 5, 1],
                [a, 6, 1],
                [c, 6, 1],
            ]
        );
    }

    #[test]
    fn known_water_origin_is_not_rescanned() {
        // Water y=6..=10, origin at the top, radius 0. Reads: origin 1,
        // ceiling scan 1 (air at y=11), floor scan 4 (y=9..=6, capped at
        // the unread floor y=5), capped-endpoint read 1, then `valid`
        // reads the candidate plus its five occluding neighbours: 13.
        // Scanning from the origin re-read it in both directions (15).
        let mut world = world(6..=10);
        let placed = feature(5)
            .place(&mut world, &mut LegacyRandom::new(0), [0, 10, 0])
            .unwrap();
        assert!(placed);
        assert_eq!(world.placed, [[0, 5, 0]]);
        assert_eq!(world.reads, 13);
    }

    fn registry(names: &[&str]) -> BlockRegistry {
        let states: Vec<Tag> = names
            .iter()
            .map(|name| Tag::compound([("id", Tag::String((*name).into()))]))
            .collect();
        let defaults: BTreeMap<_, _> = names
            .iter()
            .enumerate()
            .map(|(i, name)| ((*name).into(), Tag::Int(i as i32)))
            .collect();
        BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            ("states", Tag::List(states)),
            ("defaults", Tag::Compound(defaults)),
        ]))
        .unwrap()
    }

    #[test]
    fn bedrock_flowing_water_column_places_magma() {
        // Regression: Bedrock spells flowing water `minecraft:flowing_water`,
        // a separate block from `minecraft:water`. Binding only the latter
        // rejected a flowing origin at the entry gate and stopped both
        // column scans at the first flowing cell, so no magma ever placed
        // under flowing water. The bound set must carry both spellings,
        // strictly sorted for binary search, and a flowing column over a
        // stone floor must place exactly like a still-water one.
        let names = [
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:stone",
            "minecraft:water",
            "minecraft:flowing_water",
            "minecraft:magma_block",
        ];
        let registry = registry(&names);
        let bindings = FeatureBlockBindings::new(&registry, BTreeSet::new()).unwrap();
        let water = water_set(&bindings).unwrap();
        assert!(water.windows(2).all(|w| w[0] < w[1]), "not strictly sorted");
        let id = |name| registry.default_state(name).unwrap();
        assert!(water.binary_search(&id("minecraft:water")).is_ok());
        assert!(water.binary_search(&id("minecraft:flowing_water")).is_ok());
        assert!(water.binary_search(&id("minecraft:stone")).is_err());

        let feature = UnderwaterMagmaFeature {
            search: 5,
            radius: 0,
            probability: 1.0,
            water,
            air: [
                id("minecraft:air"),
                id("minecraft:cave_air"),
                id("minecraft:void_air"),
            ],
            magma: id("minecraft:magma_block"),
            faces: BoundOcclusionFaces {
                states: Arc::from(vec![0xff; names.len()]),
            },
        };
        // Flowing water y=6..=10 over a stone floor at y=5, air above.
        let mut blocks: BTreeMap<[i32; 3], BlockStateId> = (6..=10)
            .map(|y| ([0, y, 0], id("minecraft:flowing_water")))
            .collect();
        blocks.insert([0, 11, 0], id("minecraft:air"));
        blocks.insert([0, 5, 0], id("minecraft:stone"));
        let mut world = World {
            blocks,
            placed: Vec::new(),
            reads: 0,
            refuse_writes: false,
        };
        let placed = feature
            .place(&mut world, &mut LegacyRandom::new(0), [0, 10, 0])
            .unwrap();
        assert!(placed);
        assert_eq!(world.placed, [[0, 5, 0]]);
    }

    #[test]
    fn negative_zero_probability_decodes_as_zero() {
        // Regression: `-0.0` is inside vanilla's 0..=1 float range, but
        // the sign-bit check rejected it as a negative probability.
        let names = [
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:water",
            "minecraft:magma_block",
        ];
        let registry = registry(&names);
        let mut bindings = FeatureBlockBindings::new(&registry, BTreeSet::new()).unwrap();
        bindings.occlusion_faces = Some(BoundOcclusionFaces {
            states: Arc::from(vec![0xff; names.len()]),
        });
        let json = |probability: &str| {
            format!(
                r#"{{"floor_search_range":5,"placement_radius_around_floor":0,"placement_probability_per_valid_position":{probability}}}"#
            )
        };
        let feature = UnderwaterMagmaFeature::from_json(&json("-0.0"), &bindings).unwrap();
        assert_eq!(feature.probability, 0.0);
        assert!(!feature.probability.is_sign_negative());
        // A genuinely negative probability still fails the range check.
        assert!(matches!(
            UnderwaterMagmaFeature::from_json(&json("-0.5"), &bindings),
            Err(DecodeError::Field("magma probability"))
        ));
    }

    #[test]
    fn max_radius_cube_completes_without_work_limit() {
        // Regression for dropping the dead per-position work counter:
        // radius 64 is the decode maximum, so the full 129^3 cube must
        // walk to completion. Probability 0 keeps `valid` (and its world
        // reads) out of the walk: reads are origin 1, ceiling scan 1,
        // floor scan 4, capped-endpoint read 1.
        let mut world = world(6..=10);
        let mut wide = feature(5);
        wide.radius = 64;
        wide.probability = 0.0;
        let placed = wide
            .place(&mut world, &mut LegacyRandom::new(0), [0, 10, 0])
            .unwrap();
        assert!(!placed);
        assert!(world.placed.is_empty());
        assert_eq!(world.reads, 7);
    }

    #[test]
    fn java_shaped_registry_without_flowing_water_still_binds() {
        let names = [
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:water",
            "minecraft:magma_block",
        ];
        let registry = registry(&names);
        let bindings = FeatureBlockBindings::new(&registry, BTreeSet::new()).unwrap();
        let water = water_set(&bindings).unwrap();
        let still = registry.default_state("minecraft:water").unwrap();
        assert_eq!(&*water, [still]);
    }
}
