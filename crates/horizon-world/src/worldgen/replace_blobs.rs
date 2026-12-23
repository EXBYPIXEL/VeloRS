//! Block-identity replacement in clipped Manhattan shells around a ground target.
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    feature::FeatureWorld,
    placement::{PlacementContext, PlacementQueryError},
    required,
    value_provider::IntProvider,
};
use crate::registry::BlockStateId;
use horizon_core::random::{InvalidBound, RandomSource};
use std::sync::Arc;
#[derive(Clone, Debug)]
pub struct ReplaceBlobsFeature {
    // Sorted, deduplicated target states as a flat slice: membership is
    // tested for every scanned section and every shell cell, and binary
    // search over one cache-resident slice beats chasing B-tree nodes
    // (the set is built once at decode, probed on every placement).
    targets: Arc<[BlockStateId]>,
    // Air-family states (air/cave_air/void_air) bound at decode: the
    // descent passes through air only, so it needs them beside targets.
    air: [BlockStateId; 3],
    state: BlockStateId,
    radius: IntProvider,
}
#[derive(Debug)]
pub enum ReplaceBlobsError<E> {
    World(E),
    Query(PlacementQueryError),
    Random(InvalidBound),
    WorkLimit,
}
impl<E: std::fmt::Display> std::fmt::Display for ReplaceBlobsError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::Query(e) => e.fmt(f),
            Self::Random(e) => e.fmt(f),
            Self::WorkLimit => f.write_str("replace blobs work limit exceeded"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for ReplaceBlobsError<E> {}
impl ReplaceBlobsFeature {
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
            return Err(DecodeError::Field("replace blobs depth or work"));
        }
        *remaining -= 1;
        let object: Object = serde_json::from_str(json)?;
        let state = |name| {
            required(&object, name).and_then(|v| {
                bindings
                    .codec
                    .decode(v.get(), false)
                    .map_err(|e| DecodeError::Registry(e.to_string()))
            })
        };
        let target = state("target")?;
        let name = &bindings
            .registry()
            .state(target)
            .ok_or(DecodeError::Field("replace blobs target"))?
            .name;
        // BTreeSet iteration is sorted and unique, which is exactly the
        // invariant `is_target`'s binary search relies on.
        let targets: Arc<[BlockStateId]> = bindings
            .blocks
            .get(name)
            .ok_or(DecodeError::Field("replace blobs target block"))?
            .iter()
            .copied()
            .collect::<Vec<_>>()
            .into();
        let radius = IntProvider::decode(required(&object, "radius")?, depth + 1, remaining)?;
        if !radius_bounds_ok(radius.bounds()) {
            return Err(DecodeError::Field("replace blobs radius bounds"));
        }
        Ok(Self {
            targets,
            air: bindings.air,
            state: state("state")?,
            radius,
        })
    }
    pub fn place<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        random: &mut impl RandomSource,
        mut origin: [i32; 3],
    ) -> Result<bool, ReplaceBlobsError<W::Error>> {
        // An empty target set can never match, but decode accepts one
        // (a target block with no bound states). Without this guard the
        // descent predicate is always true, so placement scans the whole
        // column up to the work limit -- a spurious WorkLimit error in a
        // deep world -- then draws radii and reads every shell cell, all
        // for a feature that cannot replace anything.
        if self.targets.is_empty() {
            return Ok(false);
        }
        // Cache the floor: re-querying min_y on every descent step was a
        // placement query per block, and the bounds cannot move mid-place.
        // Checked, not wrapping: at min_y == i32::MAX there is no y above
        // the floor, but wrapping teleported the floor to i32::MIN and the
        // descent then scanned (and could place) from the top of the range.
        let floor = world
            .min_y()
            .map_err(ReplaceBlobsError::Query)?
            .checked_add(1);
        let max = world.max_y().map_err(ReplaceBlobsError::Query)?;
        let Some(floor) = floor else {
            return Ok(false);
        };
        // Match Mth.clamp, including inverted world bounds. An origin
        // exactly at the floor still gets its target check below (the
        // native loop simply does not descend); only inverted bounds,
        // which clamp below the floor, place nothing.
        origin[1] = origin[1].max(floor).min(max);
        if origin[1] < floor {
            return Ok(false);
        }
        // Descend through the bulk column scan (whole uniform sections are
        // tested once) instead of one block read per step. The native
        // descent passes through air only and stops at the first non-air
        // block, which must be the target: descending through any
        // non-target instead tunnelled through solid ground (an origin
        // inside an earlier basalt/blackstone blob, say) to a target far
        // below and placed a blob the native feature never places, after
        // scanning up to the work limit to find it. Reads are the
        // positions floor+1..=origin, capped at the old work limit: air
        // beyond that many reads is a WorkLimit, exactly as the loop was.
        const WORK_LIMIT: i64 = 1_048_576;
        let descent = i64::from(origin[1]) - i64::from(floor);
        let air = self.air;
        let found_y = world
            .scan_column(origin, -1, descent.min(WORK_LIMIT) as i32, |state| {
                air.contains(&state)
            })
            .map_err(ReplaceBlobsError::World)?;
        if descent > WORK_LIMIT && i64::from(origin[1]) - i64::from(found_y) >= WORK_LIMIT {
            return Err(ReplaceBlobsError::WorkLimit);
        }
        if found_y < floor {
            return Ok(false);
        }
        // The cell the descent stopped at -- first non-air, the floor
        // itself after an all-air column, or an origin already at the
        // floor -- must be the target, as in the native check after its
        // loop. One read; the scan already paid for the column.
        let stopped = world
            .block([origin[0], found_y, origin[2]])
            .map_err(ReplaceBlobsError::World)?;
        if !is_target(&self.targets, stopped) {
            return Ok(false);
        }
        origin[1] = found_y;
        let rx = self
            .radius
            .sample(random)
            .map_err(ReplaceBlobsError::Random)?;
        let ry = self
            .radius
            .sample(random)
            .map_err(ReplaceBlobsError::Random)?;
        let rz = self
            .radius
            .sample(random)
            .map_err(ReplaceBlobsError::Random)?;
        // The decode-time bounds check cannot see every sample: a weighted
        // provider folds its entries' bounds with min/max, so an inverted
        // clamped entry (bounds [100, 0], samples 100) beside a zero-weight
        // constant 0 reports aggregate bounds [0, 0] and passes, then places
        // a radius-100 blob. Guard the actual samples before any write; all
        // three are drawn first so draw order and consumption are unchanged.
        if ![rx, ry, rz].iter().all(|r| (0..=12).contains(r)) {
            return Err(ReplaceBlobsError::Random(InvalidBound));
        }
        let mut any = false;
        // Native order is depth, ascending X, ascending Y, positive Z then its
        // mirror. The feature stops before the first shell beyond max radius.
        for depth in 0..=rx.max(ry).max(rz) {
            let max_x = rx.min(depth);
            for x in -max_x..=max_x {
                // Only the y ranges whose z fits rz: scanning the whole
                // y span and skipping z > rz wasted most iterations
                // whenever rz was the small radius (rx = ry = 12,
                // rz = 0: 1469 iterations for 313 cells).
                for (lo, hi) in shell_y_ranges(depth, x, ry, rz) {
                    for y in lo..=hi {
                        let z = depth - x.abs() - y.abs();
                        debug_assert!((0..=rz).contains(&z));
                        // Cells past an i32 edge are clipped, not wrapped:
                        // wrapping teleported the blob to the opposite side
                        // of the coordinate range and replaced blocks there.
                        if let Some(p) = offset(origin, [x, y, z]) {
                            self.replace(world, p, &mut any)?;
                        }
                        if z != 0 {
                            if let Some(p) = offset(origin, [x, y, -z]) {
                                self.replace(world, p, &mut any)?;
                            }
                        }
                    }
                }
            }
        }
        Ok(any)
    }
    fn replace<W: FeatureWorld>(
        &self,
        world: &mut W,
        p: [i32; 3],
        any: &mut bool,
    ) -> Result<(), ReplaceBlobsError<W::Error>> {
        if is_target(&self.targets, world.block(p).map_err(ReplaceBlobsError::World)?) {
            world
                .set_block(p, self.state, 3)
                .map_err(ReplaceBlobsError::World)?;
            *any = true;
        }
        Ok(())
    }
}
/// Membership in the sorted target slice. The single-state case (a
/// target block with one state) is one equality check instead of a
/// search; larger sets binary-search the flat slice. `targets` must be
/// sorted ascending with no duplicates, as built in `decode`.
fn is_target(targets: &[BlockStateId], state: BlockStateId) -> bool {
    match targets {
        [only] => *only == state,
        _ => targets.binary_search(&state).is_ok(),
    }
}
/// A radius provider is usable only when every sample lands in 0..=12.
/// Bounds can be inverted (a clamped provider whose clamp window misses its
/// source reports e.g. [100, 0] yet samples 100), so `min <= max` is part of
/// the check; without it such a provider slipped past both range tests and
/// placed a blob far beyond the radius cap.
fn radius_bounds_ok([min, max]: [i32; 2]) -> bool {
    0 <= min && min <= max && max <= 12
}
/// Ascending y offsets on shell `depth` at `x` whose
/// `z = depth - |x| - |y|` fits `rz`, as up to two inclusive ranges
/// (the second is empty when one range covers everything). `z <= rz`
/// is `|y| >= depth - |x| - rz`, so the middle of the y span drops out
/// exactly when `rz` is smaller than the remaining depth; when that
/// lower bound exceeds `ry` both ranges are empty. Order matches the
/// plain ascending y scan, so write order is unchanged.
fn shell_y_ranges(depth: i32, x: i32, ry: i32, rz: i32) -> [(i32, i32); 2] {
    let max_y = ry.min(depth - x.abs());
    let need = (depth - x.abs() - rz).max(0);
    if need == 0 {
        [(-max_y, max_y), (1, 0)]
    } else {
        [(-max_y, -need), (need, max_y)]
    }
}
fn offset(p: [i32; 3], d: [i32; 3]) -> Option<[i32; 3]> {
    Some([
        p[0].checked_add(d[0])?,
        p[1].checked_add(d[1])?,
        p[2].checked_add(d[2])?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worldgen::anchor::WorldGenerationContext;
    use crate::worldgen::weighted::WeightedList;
    use horizon_core::random::LegacyRandom;
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn inverted_clamped_radius_bounds_are_rejected() {
        // Clamp window entirely above the source: bounds invert to [100, 0]
        // while every sample is 100, past the 12 cap.
        let radius = IntProvider::Clamped {
            source: Box::new(IntProvider::Constant(0)),
            min: 100,
            max: 200,
        };
        assert_eq!(radius.bounds(), [100, 0]);
        assert_eq!(radius.sample(&mut LegacyRandom::new(1)).unwrap(), 100);
        assert!(!radius_bounds_ok(radius.bounds()));
        assert!(radius_bounds_ok([0, 12]));
        assert!(!radius_bounds_ok([-1, 0]));
        assert!(!radius_bounds_ok([0, 13]));
        assert!(!radius_bounds_ok([5, 4]));
    }

    #[test]
    fn weighted_radius_masking_inverted_clamp_is_rejected_at_place() {
        // The weighted fold masks the inverted clamped entry: aggregate
        // bounds are [0, 0] and pass decode, but the only positive-weight
        // entry samples 100, far past the radius cap. Placement must
        // reject the sampled radii before writing anything.
        let radius = IntProvider::Weighted(
            WeightedList::new(vec![
                (
                    IntProvider::Clamped {
                        source: Box::new(IntProvider::Constant(0)),
                        min: 100,
                        max: 200,
                    },
                    1,
                ),
                (IntProvider::Constant(0), 0),
            ])
            .unwrap(),
        );
        assert_eq!(radius.bounds(), [0, 0]);
        assert!(radius_bounds_ok(radius.bounds()));
        assert_eq!(radius.sample(&mut LegacyRandom::new(1)).unwrap(), 100);
        let mut world = mock(-64, 319);
        world.blocks.insert([0, 10, 0], BlockStateId(7));
        let mut feature = feature();
        feature.radius = radius;
        let result = feature.place(&mut world, &mut LegacyRandom::new(1), [0, 10, 0]);
        assert!(matches!(result, Err(ReplaceBlobsError::Random(_))));
        assert!(world.writes.is_empty());
    }

    #[test]
    fn is_target_matches_btree_set_membership() {
        // Regression for the BTreeSet -> sorted-slice conversion: the
        // slice built the way `decode` builds it (BTreeSet iteration)
        // must answer membership exactly like the set did, for empty,
        // single-state (fast path), and multi-state targets, probing
        // hits, gaps, and both ends.
        for set in [
            BTreeSet::new(),
            BTreeSet::from([BlockStateId(7)]),
            BTreeSet::from([BlockStateId(0), BlockStateId(1)]),
            BTreeSet::from([
                BlockStateId(3),
                BlockStateId(7),
                BlockStateId(8),
                BlockStateId(64),
                BlockStateId(4096),
            ]),
        ] {
            let targets: Vec<BlockStateId> = set.iter().copied().collect();
            assert!(targets.windows(2).all(|w| w[0] < w[1]));
            for probe in 0..=4100 {
                let state = BlockStateId(probe);
                assert_eq!(
                    is_target(&targets, state),
                    set.contains(&state),
                    "targets={targets:?} probe={probe}"
                );
            }
        }
    }

    #[test]
    fn shell_y_ranges_match_full_y_scan_for_every_radius() {
        // Exhaustive over the decoded radius cap: the ranged scan must
        // visit exactly the y offsets the old full scan kept
        // (z = depth - |x| - |y| <= rz), in the same ascending order,
        // including rz = 0 and lower bounds beyond ry.
        for depth in 0..=12 {
            for x in -depth..=depth {
                for ry in 0..=12 {
                    for rz in 0..=12 {
                        let max_y = ry.min(depth - x.abs());
                        let expected: Vec<i32> = (-max_y..=max_y)
                            .filter(|y| depth - x.abs() - y.abs() <= rz)
                            .collect();
                        let actual: Vec<i32> = shell_y_ranges(depth, x, ry, rz)
                            .into_iter()
                            .flat_map(|(lo, hi)| lo..=hi)
                            .collect();
                        assert_eq!(actual, expected, "depth={depth} x={x} ry={ry} rz={rz}");
                    }
                }
            }
        }
    }

    struct Mock {
        blocks: BTreeMap<[i32; 3], BlockStateId>,
        min_y: i32,
        max_y: i32,
        min_y_calls: usize,
        writes: Vec<([i32; 3], BlockStateId)>,
    }
    impl FeatureWorld for Mock {
        type Error = String;
        fn block(&mut self, p: [i32; 3]) -> Result<BlockStateId, String> {
            Ok(self.blocks.get(&p).copied().unwrap_or(BlockStateId(0)))
        }
        fn set_block(
            &mut self,
            p: [i32; 3],
            state: BlockStateId,
            _flags: i32,
        ) -> Result<bool, String> {
            self.writes.push((p, state));
            self.blocks.insert(p, state);
            Ok(true)
        }
    }
    impl PlacementContext for Mock {
        fn generation(&self) -> WorldGenerationContext {
            WorldGenerationContext::new(self.min_y, 384, 63)
        }
        fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
            self.min_y_calls += 1;
            Ok(self.min_y)
        }
        fn max_y(&mut self) -> Result<i32, PlacementQueryError> {
            Ok(self.max_y)
        }
        fn height(
            &mut self,
            _kind: crate::heightmap::HeightmapType,
            _x: i32,
            _z: i32,
        ) -> Result<i32, PlacementQueryError> {
            Err(PlacementQueryError::Unavailable)
        }
    }
    fn feature() -> ReplaceBlobsFeature {
        ReplaceBlobsFeature {
            targets: Arc::new([BlockStateId(7)]),
            // The mock's default state 0 is air; 1/2 stand in for the
            // cave/void variants.
            air: [BlockStateId(0), BlockStateId(1), BlockStateId(2)],
            state: BlockStateId(9),
            radius: IntProvider::Constant(0),
        }
    }
    fn mock(min_y: i32, max_y: i32) -> Mock {
        Mock {
            blocks: BTreeMap::new(),
            min_y,
            max_y,
            min_y_calls: 0,
            writes: Vec::new(),
        }
    }

    #[test]
    fn descent_finds_target_and_queries_min_y_once() {
        let mut world = mock(-64, 319);
        world.blocks.insert([0, 3, 0], BlockStateId(7));
        let placed = feature()
            .place(&mut world, &mut LegacyRandom::new(1), [0, 10, 0])
            .unwrap();
        assert!(placed);
        assert_eq!(world.writes, vec![([0, 3, 0], BlockStateId(9))]);
        assert_eq!(world.min_y_calls, 1);
    }

    #[test]
    fn descent_stops_at_first_non_air_non_target() {
        // Regression: the descent used to pass through any non-target,
        // so a solid block above the target was tunnelled through and
        // the blob placed underground. The native descent passes
        // through air only; the first non-air block here (state 8) is
        // not the target, so nothing places and the target below it is
        // untouched, however much air sits above the solid block.
        let mut world = mock(-64, 319);
        // Cave air is still air for the descent; the solid below it is not.
        world.blocks.insert([0, 9, 0], BlockStateId(1));
        world.blocks.insert([0, 5, 0], BlockStateId(8));
        world.blocks.insert([0, 3, 0], BlockStateId(7));
        let placed = feature()
            .place(&mut world, &mut LegacyRandom::new(1), [0, 10, 0])
            .unwrap();
        assert!(!placed);
        assert!(world.writes.is_empty());
        assert_eq!(world.blocks[&[0, 3, 0]], BlockStateId(7));
    }

    #[test]
    fn target_at_floor_is_replaced() {
        // The native loop stops descending at min_y + 1 and then checks
        // that cell for the target, so an all-air column onto a target
        // at the floor places there. The old descent never read the
        // floor cell and returned false instead.
        let mut world = mock(-64, 319);
        world.blocks.insert([0, -63, 0], BlockStateId(7));
        let placed = feature()
            .place(&mut world, &mut LegacyRandom::new(1), [0, 10, 0])
            .unwrap();
        assert!(placed);
        assert_eq!(world.writes, vec![([0, -63, 0], BlockStateId(9))]);
    }

    #[test]
    fn blob_cells_past_i32_edge_are_clipped_not_wrapped() {
        let mut world = mock(-64, 319);
        // Origin on the +x edge: the +1 shell cell is out of range and
        // must be skipped, not wrapped onto i32::MIN.
        world.blocks.insert([i32::MAX, 10, 0], BlockStateId(7));
        world.blocks.insert([i32::MAX - 1, 10, 0], BlockStateId(7));
        world.blocks.insert([i32::MIN, 10, 0], BlockStateId(7));
        let mut feature = feature();
        feature.radius = IntProvider::Constant(1);
        let placed = feature
            .place(&mut world, &mut LegacyRandom::new(1), [i32::MAX, 10, 0])
            .unwrap();
        assert!(placed);
        assert_eq!(
            world.writes,
            vec![
                ([i32::MAX, 10, 0], BlockStateId(9)),
                ([i32::MAX - 1, 10, 0], BlockStateId(9)),
            ]
        );
        assert_eq!(world.blocks[&[i32::MIN, 10, 0]], BlockStateId(7));
    }

    #[test]
    fn descent_past_work_limit_errors() {
        let mut world = mock(-2_000_000, 319);
        let result = feature().place(&mut world, &mut LegacyRandom::new(1), [0, 10, 0]);
        assert!(matches!(result, Err(ReplaceBlobsError::WorkLimit)));
        assert!(world.writes.is_empty());
    }

    #[test]
    fn empty_targets_place_nothing_without_scanning() {
        // Regression: an empty target set (accepted by decode when the
        // target block has no bound states) made the descent predicate
        // always true, so a deep world returned WorkLimit instead of
        // Ok(false) after scanning to the cap. It must now short-circuit
        // before any world query, even with a would-be target at origin.
        let mut world = mock(-2_000_000, 319);
        world.blocks.insert([0, 10, 0], BlockStateId(7));
        let mut feature = feature();
        feature.targets = Arc::new([]);
        feature.radius = IntProvider::Constant(12);
        let placed = feature
            .place(&mut world, &mut LegacyRandom::new(1), [0, 10, 0])
            .unwrap();
        assert!(!placed);
        assert!(world.writes.is_empty());
        assert_eq!(world.min_y_calls, 0);
    }

    #[test]
    fn min_y_at_i32_max_places_nothing() {
        // Regression: floor = min_y + 1 wrapped to i32::MIN at
        // min_y == i32::MAX, so the descent scanned from the top of the
        // range and replaced the target there, even though no y exists
        // above the floor. It must place nothing and write nothing.
        let mut world = mock(i32::MAX, i32::MAX);
        world.blocks.insert([0, i32::MAX, 0], BlockStateId(7));
        let placed = feature()
            .place(&mut world, &mut LegacyRandom::new(1), [0, i32::MAX, 0])
            .unwrap();
        assert!(!placed);
        assert!(world.writes.is_empty());
        assert_eq!(world.blocks[&[0, i32::MAX, 0]], BlockStateId(7));
    }
}
