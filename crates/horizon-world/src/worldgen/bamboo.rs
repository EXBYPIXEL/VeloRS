//! Bamboo stalks, podzol patches and ordered cap overwrites.
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    feature::FeatureWorld,
    number_text,
    placement::{PlacementContext, PlacementQueryError},
    required,
};
use crate::{heightmap::HeightmapType, registry::BlockStateId};
use horizon_core::random::{InvalidBound, RandomSource};
use std::sync::Arc;
#[derive(Clone, Debug)]
pub struct BambooFeature {
    probability: f32,
    air: [BlockStateId; 3],
    trunk: BlockStateId,
    caps: [BlockStateId; 3],
    podzol: BlockStateId,
    // Sorted ascending, deduplicated (flattened from the
    // bound tag set at decode): membership scans this one
    // contiguous slice instead of walking a BTreeSet on
    // every podzol-disc cell (up to 49 lookups per
    // placement). The vanilla tag holds six states, so
    // the slice stays in one cache line and a short
    // linear scan beats binary search's dependent,
    // hard-to-predict branches at that size; a modded
    // tag with many states still binary-searches in log
    // time on the sorted invariant. Clone stays an Arc
    // bump.
    replaceable: Arc<[BlockStateId]>,
}
#[derive(Debug)]
pub enum BambooError<E> {
    World(E),
    Query(PlacementQueryError),
    Random(InvalidBound),
    WorkLimit,
}
impl<E: std::fmt::Display> std::fmt::Display for BambooError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::Query(e) => e.fmt(f),
            Self::Random(e) => e.fmt(f),
            Self::WorkLimit => f.write_str("bamboo work limit exceeded"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for BambooError<E> {}
// Single leaves/stage owner for every stalk segment
// Horizon writes (all age 1): trunk, then the ordered
// caps top-to-bottom. Bedrock spelling of the same
// states: age 1 = bamboo_stalk_thickness "thick",
// leaves none/small/large = bamboo_leaf_size
// "no_leaves"/"small_leaves"/"large_leaves", and
// stage = age_bit. No second mapping of these
// segments may be spelled out at the use sites below.
// The decode JSON is a literal per segment instead of
// a format! allocation per segment at decode; the
// leaves/stage fields beside it stay the values the
// exact-state check verifies, and a test pins each
// literal to its fields so the two cannot drift.
const STALK: [(&str, u8, &str); 4] = [
    (
        "none",
        0,
        r#"{"id":"bamboo","properties":{"age":"1","leaves":"none","stage":"0"}}"#,
    ),
    (
        "large",
        1,
        r#"{"id":"bamboo","properties":{"age":"1","leaves":"large","stage":"1"}}"#,
    ),
    (
        "large",
        0,
        r#"{"id":"bamboo","properties":{"age":"1","leaves":"large","stage":"0"}}"#,
    ),
    (
        "small",
        0,
        r#"{"id":"bamboo","properties":{"age":"1","leaves":"small","stage":"0"}}"#,
    ),
];
fn parse_probability(text: &str) -> Result<f32, DecodeError> {
    // Horizon's floatRange(0, 1) codec reads the JSON
    // number as a float in a single rounding. Parsing
    // through f64 first rounds twice: a value a hair
    // above the midpoint between two f32s collapses onto
    // that midpoint in f64, then ties-to-even onto the
    // lower f32, so the podzol-disc gate would compare
    // nextFloat() against a probability 1 ulp below the
    // configured one. Parse straight to f32; the range
    // check below then also rejects overflow to infinity
    // (e.g. 1e999) alongside plain out-of-range values.
    let probability = text
        .parse::<f32>()
        .map_err(|_| DecodeError::Field("bamboo probability"))?;
    if !(0.0..=1.0).contains(&probability) {
        return Err(DecodeError::Field("bamboo probability"));
    }
    // Jungle density owner: Horizon's floatRange(0, 1)
    // codec admits -0.0 (sparse jungle's bare-bamboo
    // 0.0 arm); normalize it to +0.0 here so no caller
    // needs a second sign fix-up before encoding, and
    // the podzol-disc gate below stays the single
    // nextFloat() < probability comparison (0.2 in
    // bamboo jungle, never firing at 0.0).
    Ok(probability + 0.0)
}
fn flatten_replaceable(
    probability: f32,
    tag: Option<impl Iterator<Item = BlockStateId>>,
) -> Result<Arc<[BlockStateId]>, DecodeError> {
    // Dirt-support owner for the podzol disc:
    // #minecraft:beneath_bamboo_podzol_replaceable
    // (grass_block/dirt/podzol/coarse_dirt/
    // rooted_dirt/moss_block) is the only ground
    // the disc may convert. At probability 0.0 the
    // disc never fires (nextFloat() is never below
    // 0.0) and the origin known-air shortcut
    // short-circuits before any membership lookup,
    // so the bare-jungle arm needs no tag at all:
    // return the empty slice without consuming the
    // iterator, instead of allocating and copying
    // the whole bound set per decode only to drop
    // it unread. (A missing tag at probability 0.0
    // already decoded to this same empty slice.)
    // Above 0.0 a missing/empty binding would
    // silently spend the disc RNG and convert
    // nothing in bamboo jungle, so name it at
    // decode. The caller passes the bound set's
    // iterator borrowed, not cloned: flattening
    // only reads it, and BTreeSet iteration is
    // ascending, so the collected slice keeps the
    // sorted invariant `is_replaceable`
    // binary-searches on for large tags.
    if probability == 0.0 {
        return Ok(Arc::from([]));
    }
    let replaceable: Arc<[BlockStateId]> = match tag {
        Some(tag) => tag.collect(),
        None => Arc::from([]),
    };
    if replaceable.is_empty() {
        return Err(DecodeError::Registry(
            "missing/empty #minecraft:beneath_bamboo_podzol_replaceable for bamboo podzol disc"
                .into(),
        ));
    }
    Ok(replaceable)
}
impl BambooFeature {
    pub fn from_json(json: &str, bindings: &FeatureBlockBindings<'_>) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        let probability = parse_probability(number_text(required(&object, "probability")?)?)?;
        let mut stalk = [None; 4];
        for (slot, (leaves, stage, json)) in stalk.iter_mut().zip(STALK) {
            let id = bindings
                .codec
                .decode(json, false)
                .map_err(|e| DecodeError::Registry(e.to_string()))?;
            // The state codec is tolerant: a registry whose
            // bamboo states lack age/leaves/stage (or a value)
            // silently keeps the default for that property, so
            // every segment would collapse to the default stalk
            // and generation would place wrong caps instead of
            // failing decode. Verify the decoded state is the
            // exact segment STALK asked for; STALK stays the
            // single owner of the segment table.
            let exact = bindings.registry().state(id).is_some_and(|state| {
                state.name == "minecraft:bamboo"
                    && state.properties.get("age").map(String::as_str) == Some("1")
                    && state.properties.get("leaves").map(String::as_str) == Some(leaves)
                    && state.properties.get("stage").map(String::as_str)
                        == Some(if stage == 1 { "1" } else { "0" })
            });
            if !exact {
                return Err(DecodeError::Registry(format!(
                    "bamboo stalk state age=1 leaves={leaves} stage={stage} absent from registry"
                )));
            }
            *slot = Some(id);
        }
        let [trunk, cap_top, cap_mid, cap_low] = stalk.map(Option::unwrap);
        let get = |name| {
            bindings
                .registry()
                .default_state(name)
                .ok_or_else(|| DecodeError::Registry(format!("unknown bamboo block {name}")))
        };
        Ok(Self {
            probability,
            air: bindings.air,
            trunk,
            caps: [cap_top, cap_mid, cap_low],
            podzol: get("minecraft:podzol")?,
            replaceable: flatten_replaceable(
                probability,
                bindings
                    .tags
                    .get("minecraft:beneath_bamboo_podzol_replaceable")
                    .map(|replaceable| replaceable.iter().copied()),
            )?,
        })
    }
    fn is_air(&self, state: BlockStateId) -> bool {
        self.air.contains(&state)
    }
    fn is_replaceable(&self, state: BlockStateId) -> bool {
        // Vanilla-size tag (six states): a linear scan of
        // the contiguous slice is sequential and its
        // branches predict well, where binary search pays
        // dependent loads and mispredicts for the same
        // handful of comparisons, up to 49 times per
        // disc. Larger (modded) tags keep the log-time
        // binary search on the sorted invariant.
        if self.replaceable.len() <= 8 {
            self.replaceable.contains(&state)
        } else {
            self.replaceable.binary_search(&state).is_ok()
        }
    }
    pub fn place<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> Result<bool, BambooError<W::Error>> {
        let origin_state = world.block(origin).map_err(BambooError::World)?;
        if !self.is_air(origin_state) {
            return Ok(false);
        }
        // Horizon's place gate is a single conjunction: empty
        // origin AND canSurvive. Either half failing returns
        // false with no writes and no RNG draws, so callers
        // counting feature success never record an empty
        // placement. canSurvive for BambooStalkBlock reads
        // only the block below (supports_bamboo tag / sapling
        // / stalk), never the candidate's age/leaves/stage,
        // so the trunk state is the single stalk owner for
        // both survival and placement; no separate
        // default-state copy is kept beside it.
        if !world
            .block_survives(self.trunk, origin)
            .map_err(BambooError::Query)?
        {
            return Ok(false);
        }
        let height = random.next_int_bound(12).map_err(BambooError::Random)? + 5;
        let mut disc_fired = false;
        if random.next_float() < self.probability {
            disc_fired = true;
            let radius = random.next_int_bound(4).map_err(BambooError::Random)? + 1;
            // Horizon loops over dx/dz offsets, not absolute
            // coordinates: an absolute x..=x+radius range
            // silently skips the whole disc when the origin
            // sits within `radius` of an i32 edge (the wrapped
            // end falls below the start). Offset rows keep the
            // same x-then-z visit order and the same world
            // calls, while the precomputed half-width per row
            // (floor(sqrt(radius^2 - dx^2)) for radius 1..=4)
            // visits only disc cells: at most 49 iterations
            // instead of scanning the 81-cell square and
            // testing every cell against the circle.
            const HALF_WIDTH: [&[i32]; 4] = [
                &[0, 1, 0],
                &[0, 1, 2, 1, 0],
                &[0, 2, 2, 3, 2, 2, 0],
                &[0, 2, 3, 3, 4, 3, 3, 2, 0],
            ];
            // Jungle floor is usually homogeneous, so the
            // same ground state repeats across most disc
            // cells: cache the last membership verdict
            // keyed by that state instead of rescanning
            // the replaceable slice (and its length
            // branch) for every cell. A hit costs one
            // equality compare; alternating ground misses
            // and rescans exactly as before. The sentinel
            // is podzol itself, safe because podzol cells
            // short-circuit below before the cache is
            // consulted, so a lookup state is never
            // podzol and the first cell always misses.
            let mut last_ground = self.podzol;
            let mut last_replaceable = false;
            for (row, &half) in HALF_WIDTH[(radius - 1) as usize].iter().enumerate() {
                let x = origin[0].wrapping_add(row as i32 - radius);
                for dz in -half..=half {
                    let z = origin[2].wrapping_add(dz);
                    let y = world
                        .height(HeightmapType::WorldSurface, x, z)
                        .map_err(BambooError::Query)?
                        .wrapping_sub(1);
                    let p = [x, y, z];
                    let state = world.block(p).map_err(BambooError::World)?;
                    // The replaceable tag contains podzol
                    // itself, so ground an earlier disc (or
                    // generation) already converted would be
                    // rewritten with the identical state on
                    // every overlapping disc. A same-state
                    // set changes nothing in the world, so
                    // skip both the tag lookup and the write
                    // for it; final state, RNG stream and
                    // the order of the remaining writes are
                    // unchanged.
                    if state != self.podzol {
                        if state != last_ground {
                            last_ground = state;
                            last_replaceable = self.is_replaceable(state);
                        }
                        if last_replaceable {
                            world
                                .set_block(p, self.podzol, 2)
                                .map_err(BambooError::World)?;
                        }
                    }
                }
            }
        }
        // Horizon growth, copied: walk up from the origin
        // writing age-1/no-leaves/stage-0 trunk while the
        // cell is empty, at most `height` (nextInt(12)+5)
        // cells; the walk stops on the first non-empty
        // cell. `grown` is the single count of trunk cells
        // written (Horizon's stopping-Y minus origin-Y);
        // no second height derivation may gate the caps.
        let mut p = origin;
        let mut grown = 0;
        // The gate above already read the origin cell and
        // found it air; re-reading it as the walk's first
        // cell is a second world lookup for a known answer
        // on every placement. The only write that could
        // have changed it since is the podzol disc, and
        // the disc converts a cell only when its state is
        // replaceable ground — never an air state outside
        // that set — so the first cell is known air exactly
        // when the origin state is not replaceable. (If a
        // binding ever put an air state in the tag and the
        // surface sat one above the origin, the disc would
        // convert the origin itself and the walk must see
        // the podzol, so that case keeps the re-read.) When
        // the disc never fired, nothing could have written
        // the origin at all, so skip the membership lookup
        // too — at probability 0.0 that is every placement.
        let mut origin_known_air = !disc_fired || !self.is_replaceable(origin_state);
        for _ in 0..height {
            if origin_known_air {
                origin_known_air = false;
            } else if !self.is_air(world.block(p).map_err(BambooError::World)?) {
                break;
            }
            world
                .set_block(p, self.trunk, 2)
                .map_err(BambooError::World)?;
            p[1] = p[1].wrapping_add(1);
            grown += 1;
        }
        if grown >= 3 {
            // The first cap occupies the stopping position, including an obstacle.
            for state in self.caps {
                world.set_block(p, state, 2).map_err(BambooError::World)?;
                p[1] = p[1].wrapping_sub(1);
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::random::LegacyRandom;
    use std::collections::{BTreeMap, BTreeSet};

    const AIR: BlockStateId = BlockStateId(0);
    const TRUNK: BlockStateId = BlockStateId(10);
    const CAPS: [BlockStateId; 3] = [BlockStateId(11), BlockStateId(12), BlockStateId(13)];
    const PODZOL: BlockStateId = BlockStateId(20);
    const DIRT: BlockStateId = BlockStateId(21);

    fn feature(probability: f32) -> BambooFeature {
        BambooFeature {
            probability,
            air: [AIR, BlockStateId(1), BlockStateId(2)],
            trunk: TRUNK,
            caps: CAPS,
            podzol: PODZOL,
            replaceable: Arc::from([DIRT]),
        }
    }

    #[derive(Default)]
    struct World {
        cells: BTreeMap<[i32; 3], BlockStateId>,
        writes: Vec<([i32; 3], BlockStateId)>,
        survives: bool,
        reads: usize,
        surface_offset: i32,
    }
    impl FeatureWorld for World {
        type Error = String;
        fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, String> {
            self.reads += 1;
            Ok(self.cells.get(&position).copied().unwrap_or(AIR))
        }
        fn set_block(
            &mut self,
            position: [i32; 3],
            state: BlockStateId,
            _flags: i32,
        ) -> Result<bool, String> {
            self.cells.insert(position, state);
            self.writes.push((position, state));
            Ok(true)
        }
    }
    impl PlacementContext for World {
        fn generation(&self) -> super::super::anchor::WorldGenerationContext {
            super::super::anchor::WorldGenerationContext::new(-64, 384, 63)
        }
        fn block_survives(
            &mut self,
            _state: BlockStateId,
            _position: [i32; 3],
        ) -> Result<bool, PlacementQueryError> {
            Ok(self.survives)
        }
        fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
            Ok(-64)
        }
        fn height(&mut self, _: HeightmapType, _: i32, _: i32) -> Result<i32, PlacementQueryError> {
            Ok(64 + self.surface_offset)
        }
    }

    #[test]
    fn non_air_origin_and_failed_survival_both_refuse_empty() {
        let mut world = World {
            survives: true,
            ..Default::default()
        };
        world.cells.insert([0, 64, 0], DIRT);
        let mut rng = LegacyRandom::new(1);
        assert!(!feature(0.0).place(&mut world, &mut rng, [0, 64, 0]).unwrap());
        assert!(world.writes.is_empty());

        let mut world = World::default(); // survives = false
        assert!(!feature(0.0).place(&mut world, &mut rng, [0, 64, 0]).unwrap());
        assert!(world.writes.is_empty());
    }

    #[test]
    fn stalk_grows_then_caps_overwrite_top_down() {
        let mut world = World {
            survives: true,
            ..Default::default()
        };
        let mut rng = LegacyRandom::new(42);
        assert!(feature(0.0).place(&mut world, &mut rng, [3, 64, -2]).unwrap());
        // No podzol at probability 0; trunk column contiguous from origin.
        assert!(world.writes.iter().all(|&(_, s)| s != PODZOL));
        let trunk: Vec<i32> = world
            .writes
            .iter()
            .filter(|&&(_, s)| s == TRUNK)
            .map(|&(p, _)| p[1])
            .collect();
        assert!((5..=16).contains(&trunk.len()));
        assert_eq!(trunk, (64..64 + trunk.len() as i32).collect::<Vec<_>>());
        // Caps are the last three writes, top-to-bottom at stopping Y.
        let top = 64 + trunk.len() as i32;
        assert_eq!(
            &world.writes[world.writes.len() - 3..],
            &[
                ([3, top, -2], CAPS[0]),
                ([3, top - 1, -2], CAPS[1]),
                ([3, top - 2, -2], CAPS[2]),
            ]
        );
    }

    #[test]
    fn podzol_disc_converts_only_replaceable_ground() {
        let mut world = World {
            survives: true,
            ..Default::default()
        };
        for x in -4..=4 {
            for z in -4..=4 {
                world.cells.insert([x, 63, z], DIRT);
            }
        }
        world.cells.insert([0, 63, 0], TRUNK); // not replaceable: untouched
        let mut rng = LegacyRandom::new(7);
        assert!(feature(1.0).place(&mut world, &mut rng, [0, 64, 0]).unwrap());
        let podzol: Vec<[i32; 3]> = world
            .writes
            .iter()
            .filter(|&&(_, s)| s == PODZOL)
            .map(|&(p, _)| p)
            .collect();
        assert!(!podzol.is_empty());
        assert!(podzol.iter().all(|p| p[1] == 63 && *p != [0, 63, 0]));
        assert!(podzol
            .iter()
            .all(|p| p[0] * p[0] + p[2] * p[2] <= 16));
    }

    #[test]
    fn podzol_disc_does_not_rewrite_already_podzol_ground() {
        // Regression (speed): the replaceable tag contains
        // podzol itself, so already-converted ground inside
        // the disc must not be rewritten with the identical
        // state. Dirt cells in the same disc still convert,
        // in the same order, and the stalk still grows.
        let mut bamboo = feature(1.0);
        // Sorted ascending, as decode's flattening yields.
        bamboo.replaceable = Arc::from([PODZOL, DIRT]);
        let mut world = World {
            survives: true,
            ..Default::default()
        };
        for x in -4..=4 {
            for z in -4..=4 {
                // Checkerboard: half the ground is already
                // podzol, half still dirt.
                let ground = if (x + z) % 2 == 0 { PODZOL } else { DIRT };
                world.cells.insert([x, 63, z], ground);
            }
        }
        let mut rng = LegacyRandom::new(7);
        assert!(bamboo.place(&mut world, &mut rng, [0, 64, 0]).unwrap());
        let podzol_writes: Vec<[i32; 3]> = world
            .writes
            .iter()
            .filter(|&&(_, s)| s == PODZOL)
            .map(|&(p, _)| p)
            .collect();
        assert!(!podzol_writes.is_empty());
        assert!(
            podzol_writes.iter().all(|p| (p[0] + p[2]) % 2 != 0),
            "already-podzol cells rewritten: {podzol_writes:?}"
        );
        assert!(world.writes.iter().any(|&(_, s)| s == TRUNK));
    }

    #[test]
    fn podzol_disc_ground_cache_exact_when_states_cycle() {
        // Regression (speed): the disc caches the last
        // ground state's membership verdict. Cycling
        // member dirt / non-member / already-podzol
        // through the disc in visit order must still
        // convert exactly the dirt cells, in order: a
        // cache that leaked a verdict across states
        // would convert non-members after dirt or skip
        // dirt after a non-member.
        let mut bamboo = feature(1.0);
        // Sorted ascending, as decode's flattening yields;
        // podzol is itself a member of the vanilla tag.
        bamboo.replaceable = Arc::from([PODZOL, DIRT]);
        let ground = |x: i32, z: i32| match (x + z).rem_euclid(3) {
            0 => DIRT,
            1 => BlockStateId(9999),
            _ => PODZOL,
        };
        let mut world = World {
            survives: true,
            ..Default::default()
        };
        for x in -4..=4 {
            for z in -4..=4 {
                world.cells.insert([x, 63, z], ground(x, z));
            }
        }
        let radius = rolled_radius(7);
        let disc = expected_disc([0, 64, 0], radius);
        // Even a radius-1 disc holds all three kinds, so
        // the cycle really thrashes the one-entry cache.
        for kind in [DIRT, BlockStateId(9999), PODZOL] {
            assert!(disc.iter().any(|p| ground(p[0], p[2]) == kind));
        }
        let expected: Vec<[i32; 3]> = disc
            .into_iter()
            .filter(|p| ground(p[0], p[2]) == DIRT)
            .collect();
        assert!(!expected.is_empty());
        let mut rng = LegacyRandom::new(7);
        assert!(bamboo.place(&mut world, &mut rng, [0, 64, 0]).unwrap());
        let podzol_writes: Vec<[i32; 3]> = world
            .writes
            .iter()
            .filter(|&&(_, s)| s == PODZOL)
            .map(|&(p, _)| p)
            .collect();
        assert_eq!(podzol_writes, expected);
        assert!(world.writes.iter().any(|&(_, s)| s == TRUNK));
    }

    fn rolled_radius(seed: i64) -> i32 {
        // Replay place()'s draws before the radius roll:
        // height nextInt(12), then the probability float.
        let mut rng = LegacyRandom::new(seed);
        rng.next_int_bound(12).unwrap();
        let _ = rng.next_float();
        rng.next_int_bound(4).unwrap() + 1
    }

    fn expected_disc(origin: [i32; 3], radius: i32) -> Vec<[i32; 3]> {
        let mut cells = Vec::new();
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx * dx + dz * dz <= radius * radius {
                    cells.push([
                        origin[0].wrapping_add(dx),
                        63,
                        origin[2].wrapping_add(dz),
                    ]);
                }
            }
        }
        cells
    }

    #[test]
    fn podzol_disc_visits_exact_circle_for_every_radius() {
        // The half-width table must reproduce the exact
        // dx*dx + dz*dz <= radius*radius disc, in the same
        // x-then-z order, for all four radii.
        let mut seen = BTreeSet::new();
        for seed in 0..256 {
            let radius = rolled_radius(seed);
            if !seen.insert(radius) {
                continue;
            }
            let mut world = World {
                survives: true,
                ..Default::default()
            };
            for x in -4..=4 {
                for z in -4..=4 {
                    world.cells.insert([x, 63, z], DIRT);
                }
            }
            let mut rng = LegacyRandom::new(seed);
            assert!(feature(1.0).place(&mut world, &mut rng, [0, 64, 0]).unwrap());
            let podzol: Vec<[i32; 3]> = world
                .writes
                .iter()
                .filter(|&&(_, s)| s == PODZOL)
                .map(|&(p, _)| p)
                .collect();
            assert_eq!(podzol, expected_disc([0, 64, 0], radius), "radius {radius}");
            if seen.len() == 4 {
                break;
            }
        }
        assert_eq!(seen, BTreeSet::from([1, 2, 3, 4]));
    }

    #[test]
    fn podzol_disc_not_skipped_at_coordinate_edge() {
        // Origin on both i32 edges: offset arithmetic wraps
        // like Horizon's, so the disc still converts its
        // ground instead of the absolute-range loop seeing
        // end < start and skipping every cell.
        let origin = [i32::MAX, 64, i32::MIN];
        let radius = rolled_radius(7);
        let expected = expected_disc(origin, radius);
        let mut world = World {
            survives: true,
            ..Default::default()
        };
        for &cell in &expected {
            world.cells.insert(cell, DIRT);
        }
        let mut rng = LegacyRandom::new(7);
        assert!(feature(1.0).place(&mut world, &mut rng, origin).unwrap());
        let podzol: Vec<[i32; 3]> = world
            .writes
            .iter()
            .filter(|&&(_, s)| s == PODZOL)
            .map(|&(p, _)| p)
            .collect();
        assert_eq!(podzol, expected);
    }

    #[test]
    fn obstacle_below_three_grown_writes_no_caps() {
        // Height is at least 5, so an obstacle two cells
        // above the origin always stops growth at
        // grown == 2 (< 3): exactly the two trunk cells
        // below it are written and no cap overwrites the
        // obstacle or the trunk.
        let mut world = World {
            survives: true,
            ..Default::default()
        };
        world.cells.insert([0, 66, 0], DIRT);
        let mut rng = LegacyRandom::new(3);
        assert!(feature(0.0).place(&mut world, &mut rng, [0, 64, 0]).unwrap());
        assert_eq!(
            world.writes,
            vec![([0, 64, 0], TRUNK), ([0, 65, 0], TRUNK)]
        );
        assert_eq!(world.cells.get(&[0, 66, 0]), Some(&DIRT));
    }

    #[test]
    fn caps_overwrite_obstacle_at_stopping_position() {
        // An obstacle five cells up: growth writes five
        // trunk cells whether the rolled height is
        // exactly 5 (stopping position is the obstacle
        // cell) or more (the walk breaks on it), so the
        // stopping Y is 69 either way and the ordered
        // caps overwrite 69, 68, 67 top-to-bottom.
        let mut world = World {
            survives: true,
            ..Default::default()
        };
        world.cells.insert([0, 69, 0], DIRT);
        let mut rng = LegacyRandom::new(3);
        assert!(feature(0.0).place(&mut world, &mut rng, [0, 64, 0]).unwrap());
        assert_eq!(
            world.writes,
            vec![
                ([0, 64, 0], TRUNK),
                ([0, 65, 0], TRUNK),
                ([0, 66, 0], TRUNK),
                ([0, 67, 0], TRUNK),
                ([0, 68, 0], TRUNK),
                ([0, 69, 0], CAPS[0]),
                ([0, 68, 0], CAPS[1]),
                ([0, 67, 0], CAPS[2]),
            ]
        );
    }

    #[test]
    fn early_refusals_draw_no_random() {
        // Non-air origin and failed survival both refuse
        // (false) before the height roll, so the RNG
        // stream is untouched: the next draw matches a
        // fresh generator with the seed.
        for survives in [true, false] {
            let mut world = World {
                survives,
                ..Default::default()
            };
            if survives {
                world.cells.insert([0, 64, 0], DIRT);
            }
            let mut rng = LegacyRandom::new(99);
            let placed = feature(1.0).place(&mut world, &mut rng, [0, 64, 0]).unwrap();
            assert!(!placed);
            assert!(world.writes.is_empty());
            let mut fresh = LegacyRandom::new(99);
            assert_eq!(
                rng.next_int_bound(12).unwrap(),
                fresh.next_int_bound(12).unwrap()
            );
        }
    }

    #[test]
    fn failed_survival_reports_failure_not_empty_success() {
        // Regression: an air origin whose stalk cannot
        // survive is a failed placement, not a successful
        // empty one. Even at probability 1.0 with
        // replaceable ground in disc range, nothing is
        // written (no podzol disc, no trunk) and the RNG
        // stream stays untouched.
        let mut world = World::default(); // survives = false
        for x in -4..=4 {
            for z in -4..=4 {
                world.cells.insert([x, 63, z], DIRT);
            }
        }
        let mut rng = LegacyRandom::new(5);
        assert!(!feature(1.0).place(&mut world, &mut rng, [0, 64, 0]).unwrap());
        assert!(world.writes.is_empty());
        let mut fresh = LegacyRandom::new(5);
        assert_eq!(
            rng.next_int_bound(12).unwrap(),
            fresh.next_int_bound(12).unwrap()
        );
    }

    #[test]
    fn growth_walk_does_not_reread_origin_cell() {
        // Regression (speed): the gate already read the
        // origin and found it air, so the walk must not
        // spend a second world lookup on that same cell.
        // At probability 0 there is no disc, so the only
        // reads are the gate's origin read plus one per
        // trunk cell above the origin: `height` in total,
        // not `height + 1`.
        let mut replay = LegacyRandom::new(42);
        let height = replay.next_int_bound(12).unwrap() + 5;
        let mut world = World {
            survives: true,
            ..Default::default()
        };
        let mut rng = LegacyRandom::new(42);
        assert!(feature(0.0).place(&mut world, &mut rng, [3, 64, -2]).unwrap());
        let trunk = world.writes.iter().filter(|&&(_, s)| s == TRUNK).count();
        assert_eq!(trunk, height as usize);
        assert_eq!(world.reads, height as usize);
    }

    #[test]
    fn disc_converted_origin_is_seen_by_growth_walk() {
        // The known-air shortcut must not hide a disc
        // conversion of the origin itself: if an air state
        // were in the replaceable set and the surface sat
        // one above the origin, the disc converts the
        // origin to podzol and the walk sees a non-empty
        // first cell — no trunk, no caps, still a
        // successful placement, exactly as the re-reading
        // walk behaved.
        let mut bamboo = feature(1.0);
        bamboo.replaceable = Arc::from([AIR]);
        let mut world = World {
            survives: true,
            surface_offset: 1, // disc row lands on origin Y
            ..Default::default()
        };
        let mut rng = LegacyRandom::new(7);
        assert!(bamboo.place(&mut world, &mut rng, [0, 64, 0]).unwrap());
        assert!(world.writes.contains(&([0, 64, 0], PODZOL)));
        assert!(world.writes.iter().all(|&(_, s)| s == PODZOL));
    }

    #[test]
    fn flattened_replaceable_slice_keeps_exact_membership() {
        // Regression (speed): the tag is flattened from its
        // BTreeSet into a sorted slice searched by binary
        // search. Membership must stay exact at the slice
        // ends and for a large (modded-size) tag, and the
        // disc must convert member ground only.
        let mut bamboo = feature(1.0);
        bamboo.replaceable = BTreeSet::from_iter(
            std::iter::once(DIRT).chain((1000..1512).map(BlockStateId)),
        )
        .iter()
        .copied()
        .collect();
        assert!(bamboo.is_replaceable(DIRT));
        assert!(bamboo.is_replaceable(BlockStateId(1000)));
        assert!(bamboo.is_replaceable(BlockStateId(1511)));
        assert!(!bamboo.is_replaceable(BlockStateId(999)));
        assert!(!bamboo.is_replaceable(BlockStateId(1512)));
        assert!(!bamboo.is_replaceable(PODZOL));
        assert!(!bamboo.is_replaceable(AIR));

        let mut world = World {
            survives: true,
            ..Default::default()
        };
        for x in -4..=4 {
            for z in -4..=4 {
                // Checkerboard: member dirt vs non-member.
                let ground = if (x + z) % 2 == 0 {
                    DIRT
                } else {
                    BlockStateId(9999)
                };
                world.cells.insert([x, 63, z], ground);
            }
        }
        let mut rng = LegacyRandom::new(7);
        assert!(bamboo.place(&mut world, &mut rng, [0, 64, 0]).unwrap());
        let podzol_writes: Vec<[i32; 3]> = world
            .writes
            .iter()
            .filter(|&&(_, s)| s == PODZOL)
            .map(|&(p, _)| p)
            .collect();
        assert!(!podzol_writes.is_empty());
        assert!(
            podzol_writes.iter().all(|p| (p[0] + p[2]) % 2 == 0),
            "non-member ground converted: {podzol_writes:?}"
        );
        assert!(world.writes.iter().any(|&(_, s)| s == TRUNK));
    }

    #[test]
    fn unfired_disc_needs_no_origin_membership_lookup() {
        // Regression (speed): when the probability roll
        // keeps the disc from firing, nothing could have
        // converted the origin, so the walk treats it as
        // known air without a membership lookup or a
        // re-read — even if an air state sits in the
        // replaceable slice. Reads stay at `height`
        // (gate + one per cell above the origin).
        let mut bamboo = feature(0.0);
        bamboo.replaceable = Arc::from([AIR]);
        let mut replay = LegacyRandom::new(42);
        let height = replay.next_int_bound(12).unwrap() + 5;
        let mut world = World {
            survives: true,
            ..Default::default()
        };
        let mut rng = LegacyRandom::new(42);
        assert!(bamboo.place(&mut world, &mut rng, [3, 64, -2]).unwrap());
        assert!(world.writes.iter().all(|&(_, s)| s != PODZOL));
        let trunk = world.writes.iter().filter(|&&(_, s)| s == TRUNK).count();
        assert_eq!(trunk, height as usize);
        assert_eq!(world.reads, height as usize);
    }

    #[test]
    fn replaceable_membership_exact_across_search_threshold() {
        // Regression (speed): membership is a linear scan
        // at vanilla tag size (<= 8 states) and a binary
        // search above it. Both arms must stay exact at
        // the slice ends and just outside them, and the
        // linear arm must drive the disc conversion.
        for len in [8usize, 9] {
            let mut bamboo = feature(1.0);
            bamboo.replaceable = (0..len).map(|i| BlockStateId(100 + i as u32)).collect();
            assert!(bamboo.is_replaceable(BlockStateId(100)), "len {len}");
            assert!(
                bamboo.is_replaceable(BlockStateId(99 + len as u32)),
                "len {len}"
            );
            assert!(!bamboo.is_replaceable(BlockStateId(99)), "len {len}");
            assert!(
                !bamboo.is_replaceable(BlockStateId(100 + len as u32)),
                "len {len}"
            );
            assert!(!bamboo.is_replaceable(AIR), "len {len}");
            assert!(!bamboo.is_replaceable(PODZOL), "len {len}");
        }

        let mut bamboo = feature(1.0);
        // Eight sorted members: the linear-scan arm.
        bamboo.replaceable = Arc::from([
            DIRT,
            BlockStateId(100),
            BlockStateId(101),
            BlockStateId(102),
            BlockStateId(103),
            BlockStateId(104),
            BlockStateId(105),
            BlockStateId(106),
        ]);
        let mut world = World {
            survives: true,
            ..Default::default()
        };
        for x in -4..=4 {
            for z in -4..=4 {
                let ground = if (x + z) % 2 == 0 {
                    DIRT
                } else {
                    BlockStateId(9999)
                };
                world.cells.insert([x, 63, z], ground);
            }
        }
        let mut rng = LegacyRandom::new(7);
        assert!(bamboo.place(&mut world, &mut rng, [0, 64, 0]).unwrap());
        let podzol_writes: Vec<[i32; 3]> = world
            .writes
            .iter()
            .filter(|&&(_, s)| s == PODZOL)
            .map(|&(p, _)| p)
            .collect();
        assert!(!podzol_writes.is_empty());
        assert!(
            podzol_writes.iter().all(|p| (p[0] + p[2]) % 2 == 0),
            "non-member ground converted: {podzol_writes:?}"
        );
        assert!(world.writes.iter().any(|&(_, s)| s == TRUNK));
    }

    #[test]
    fn probability_parses_as_single_rounded_float() {
        // Regression: the configured probability is an
        // f32 read in one rounding, as Horizon's
        // floatRange codec reads it. This value sits a
        // hair above the midpoint between 0.5 and the
        // next f32, so it must round up to that next
        // f32; parsing through f64 first collapsed it
        // onto the midpoint and then ties-to-even back
        // down to 0.5, 1 ulp below the configured gate.
        let probability = parse_probability("0.5000000298023223876953125000000001").unwrap();
        assert_eq!(probability, f32::from_bits(0.5f32.to_bits() + 1));
        // Vanilla arms and the -0.0 normalization are
        // unchanged, and out-of-range or overflowing
        // values still fail decode.
        assert_eq!(parse_probability("0.2").unwrap(), 0.2f32);
        assert_eq!(parse_probability("0.0").unwrap().to_bits(), 0.0f32.to_bits());
        assert_eq!(parse_probability("-0.0").unwrap().to_bits(), 0.0f32.to_bits());
        assert!(parse_probability("1.1").is_err());
        assert!(parse_probability("-0.1").is_err());
        assert!(parse_probability("1e999").is_err());
    }

    #[test]
    fn stalk_decode_literals_match_segment_fields() {
        // Regression (speed): decode uses a literal JSON
        // per segment instead of a format! allocation.
        // Each literal must spell exactly the age/leaves/
        // stage its segment fields claim (the exact-state
        // check verifies those fields against the decoded
        // state), in trunk then ordered-caps order, or
        // decode would silently request a different
        // segment than it verifies.
        let segments: Vec<(&str, u8)> = STALK
            .iter()
            .map(|&(leaves, stage, _)| (leaves, stage))
            .collect();
        assert_eq!(
            segments,
            vec![("none", 0), ("large", 1), ("large", 0), ("small", 0)]
        );
        for (leaves, stage, json) in STALK {
            assert_eq!(
                json,
                format!(
                    r#"{{"id":"bamboo","properties":{{"age":"1","leaves":"{leaves}","stage":"{stage}"}}}}"#
                )
            );
        }
    }

    #[test]
    fn zero_probability_skips_replaceable_flattening() {
        // Regression (speed): at probability 0.0 the
        // podzol disc never fires and no membership
        // lookup runs, so decode must not allocate and
        // copy the bound replaceable set into a slice
        // nothing reads — the flattened slice stays
        // empty even when the tag is bound, exactly as
        // a missing tag already decoded. Above 0.0 the
        // tag still flattens in the caller's ascending
        // order, and a missing or empty tag still
        // fails decode instead of converting nothing.
        let skipped = flatten_replaceable(0.0, Some([PODZOL, DIRT].into_iter()))
            .ok()
            .expect("zero probability needs no tag");
        assert!(skipped.is_empty());
        let missing = flatten_replaceable(0.0, None::<std::iter::Empty<BlockStateId>>)
            .ok()
            .expect("zero probability needs no tag");
        assert!(missing.is_empty());

        let flattened = flatten_replaceable(0.2, Some([PODZOL, DIRT].into_iter()))
            .ok()
            .expect("bound tag flattens above zero");
        assert_eq!(&*flattened, &[PODZOL, DIRT]);
        assert!(flatten_replaceable(0.2, None::<std::iter::Empty<BlockStateId>>).is_err());
        assert!(flatten_replaceable(0.2, Some(std::iter::empty())).is_err());
    }
}
