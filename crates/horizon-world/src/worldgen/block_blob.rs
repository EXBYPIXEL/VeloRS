//! Descending support search and three overlapping randomized block blobs.
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    block_predicate::BlockPredicate,
    feature::FeatureWorld,
    optional,
    placement::{PlacementContext, PlacementQueryError},
    required,
};
use crate::registry::BlockStateId;
use horizon_core::random::{InvalidBound, RandomSource};
#[derive(Clone, Debug)]
pub struct BlockBlobFeature {
    state: BlockStateId,
    can_place_on: BlockPredicate,
    /// Target-cell predicate (Horizon `can_replace`): a blob cell is
    /// written only where this holds for the block already there.
    /// Absent in older configs, where it defaults to always-true
    /// (unconditional `setBlock`, half-buried boulder included).
    can_replace: BlockPredicate,
}
#[derive(Debug)]
pub enum BlockBlobError<E> {
    Random(InvalidBound),
    Query(PlacementQueryError),
    World(E),
    WorkLimit,
}
impl<E: std::fmt::Display> std::fmt::Display for BlockBlobError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Random(e) => e.fmt(f),
            Self::Query(e) => e.fmt(f),
            Self::World(e) => e.fmt(f),
            Self::WorkLimit => f.write_str("block blob work limit exceeded"),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for BlockBlobError<E> {}
impl BlockBlobFeature {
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
            return Err(DecodeError::Field("block blob depth or work"));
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
            can_replace: match optional(&object, "can_replace") {
                Some(raw) => BlockPredicate::decode_with_blocks(
                    raw.get(),
                    depth + 1,
                    remaining,
                    Some(bindings),
                )?,
                None => BlockPredicate::True,
            },
        })
    }
    pub fn place<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        random: &mut impl RandomSource,
        origin: [i32; 3],
    ) -> Result<bool, BlockBlobError<W::Error>> {
        // The descent is the only unbounded part (the origin height
        // is caller-controlled), so it alone draws on the large
        // budget. The blob loop is bounded by construction -- three
        // blobs of at most 3x3x3 cells -- and gets its own exact
        // budget: sharing one pool let a long descent starve the
        // blob loop, which then failed with WorkLimit after already
        // writing part of the blob.
        let mut descent_remaining = 1_048_576;
        let mut blob_remaining = 3 * 27;
        // Horizon compares against `minY + 3` on every descent step.
        // The bound cannot change during one placement, so read it once;
        // a minimum too large for that bound has no placeable origin.
        let Some(floor) = world
            .min_y()
            .map_err(BlockBlobError::Query)?
            .checked_add(3)
        else {
            return Ok(false);
        };
        // Keep the centre in i64: Horizon's between-blob shift can move
        // it one cell past an i32 edge, and the next blob must clip
        // against that shifted centre. Saturating the centre back to
        // the edge would widen the clipped sphere and rewrite cells
        // the shifted blob no longer reaches.
        let mut origin = origin.map(i64::from);
        // Prune constant subtrees out of the support predicate
        // once, before the descent tests it per step. A
        // constant-false support (`any_of: []`, `not: true`, ...)
        // can never break the descent, so the outcome is the same
        // `false` the loop reaches at the floor -- without
        // scanning up to the descent budget and reporting
        // WorkLimit instead when the origin starts more than a
        // budget above the floor. `min_y` was still queried
        // above, so query-error precedence is unchanged, and the
        // descent draws no randomness either way. A constant-true
        // support breaks the descent on its first test with the
        // origin unmoved, so the loop is skipped outright instead
        // of re-traversing the tree the prune just walked (a tree
        // wider than the evaluator's per-test budget would even
        // error there despite its known outcome); the floor check
        // below still decides origins at or under it. A mixed
        // tree keeps its querying children in order, minus the
        // constant siblings whose re-evaluation could exhaust
        // the per-test budget before the querying child is ever
        // reached (see `prune`).
        let support = prune(&self.can_place_on, 0);
        if matches!(support, Pruned::Constant(false)) {
            return Ok(false);
        }
        let descend = match &support {
            Pruned::Constant(_) => None,
            Pruned::Borrowed(predicate) => Some(*predicate),
            Pruned::Owned(predicate) => Some(predicate),
        };
        while let Some(predicate) = descend {
            if origin[1] <= i64::from(floor) {
                break;
            }
            spend(&mut descent_remaining)?;
            // x/z are still the caller's i32s and `origin[1] - 1 >=
            // floor`, so the cell below is representable.
            let below = [
                origin[0] as i32,
                (origin[1] - 1) as i32,
                origin[2] as i32,
            ];
            if predicate
                .test(world, below)
                .map_err(BlockBlobError::Query)?
            {
                break;
            }
            origin = below.map(i64::from);
        }
        if origin[1] <= i64::from(floor) {
            return Ok(false);
        }
        // Prune constant subtrees out of `can_replace` once,
        // here where placement is certain, instead of
        // re-traversing its tree for every blob cell (up to 57
        // within-radius cells across the three blobs): a wide
        // constant tree cost that many full walks, and one wider
        // than the evaluator's per-test budget errored with
        // WorkLimit on the first cell despite its known outcome.
        // A mixed tree keeps its querying children in order,
        // minus constant siblings that could exhaust that budget
        // before a querying child is reached. The draws, cell
        // order, and work-limit spends below are untouched either
        // way.
        let replace = prune(&self.can_replace, 0);
        for _ in 0..3 {
            // Horizon draws one nextInt(2) per axis, in x/y/z order.
            let mut offset = [0; 3];
            for axis in &mut offset {
                *axis = random.next_int_bound(2).map_err(BlockBlobError::Random)?;
            }
            let [rx, ry, rz] = offset;
            let radius = offset.iter().sum::<i32>() as f32 * 0.333 + 0.5;
            let radius_sq = radius * radius;
            // Horizon: BlockPos.betweenClosed(origin.offset(-rx, -ry, -rz),
            // origin.offset(rx, ry, rz)), keeping only positions whose
            // distSqr(origin) <= radius * radius (x fastest, as betweenClosed).
            // Checked arithmetic clips cells outside the i32 coordinate
            // range: wrapping would teleport the blob to the opposite
            // side, and saturating would collapse distinct blob cells
            // onto one edge cell and write it repeatedly.
            for dz in -rz..=rz {
                for dy in -ry..=ry {
                    for dx in -rx..=rx {
                        spend(&mut blob_remaining)?;
                        // Sphere test first: corner cells (8 of 27 at
                        // full radii) never reach coordinate conversion
                        // or the predicate query. Distances are 0..=3,
                        // exact in f32, so this matches the f64 compare.
                        if !within_radius(dx, dy, dz, radius_sq) {
                            continue;
                        }
                        let (Ok(x), Ok(y), Ok(z)) = (
                            i32::try_from(origin[0] + i64::from(dx)),
                            i32::try_from(origin[1] + i64::from(dy)),
                            i32::try_from(origin[2] + i64::from(dz)),
                        ) else {
                            continue;
                        };
                        let target = [x, y, z];
                        let allowed = match &replace {
                            Pruned::Constant(value) => *value,
                            Pruned::Borrowed(predicate) => predicate
                                .test(world, target)
                                .map_err(BlockBlobError::Query)?,
                            Pruned::Owned(predicate) => predicate
                                .test(world, target)
                                .map_err(BlockBlobError::Query)?,
                        };
                        if allowed {
                            world
                                .set_block(target, self.state, 3)
                                .map_err(BlockBlobError::World)?;
                        }
                    }
                }
            }
            // Horizon then shifts the origin by (-1+nextInt(2),
            // -nextInt(2), -1+nextInt(2)), drawing in x/y/z order.
            for (axis, slot) in origin.iter_mut().enumerate() {
                let draw = random.next_int_bound(2).map_err(BlockBlobError::Random)?;
                let delta = if axis == 1 { -draw } else { draw - 1 };
                *slot += i64::from(delta);
            }
        }
        Ok(true)
    }
}
/// A predicate with its constant subtrees pruned out: either a
/// known value, the original tree untouched, or a rebuilt tree
/// holding only the children that can query (or error), in their
/// original order.
enum Pruned<'a> {
    Constant(bool),
    Borrowed(&'a BlockPredicate),
    Owned(BlockPredicate),
}

/// Prune subtrees built only from `true`/`not`/`all_of`/
/// `any_of`/`volume_match`, whose evaluation never queries the
/// world. Evaluating such a subtree is not free in the
/// predicate evaluator's node budget: a volume multiplies its
/// child by its cell count, so a large volume over a modest
/// constant child (33^3 cells over 100 `true`s, both well
/// inside the decode limits) overflowed that budget and errored
/// despite its known outcome -- and as a sibling ahead of a
/// querying child (`all_of: [large constant volume,
/// matching_blocks]`) it errored before the querying child was
/// ever reached, failing the whole placement. An empty volume
/// never evaluates its child at all, and a non-empty one is
/// decided by its first cell when the child is constant.
/// Mirrors `test_inner`'s short-circuit order, so query and
/// error precedence are unchanged: identity children (`true`
/// in `all_of`, `false` in `any_of`) drop out wherever they
/// sit, since reaching one never queries or errors; a deciding
/// constant (`false` in `all_of`, `true` in `any_of`) decides
/// the whole tree only when no querying child precedes it, and
/// otherwise stays in place as a placeholder with every later
/// child dropped, since evaluation stops there at the latest
/// and never reaches them. Each node is visited once. Depth is
/// capped like the predicate evaluator's, so an absurd
/// hand-built tree falls through unchanged and errors there
/// exactly as before.
fn prune<'a>(predicate: &'a BlockPredicate, depth: usize) -> Pruned<'a> {
    if depth > 256 {
        return Pruned::Borrowed(predicate);
    }
    match predicate {
        BlockPredicate::True => Pruned::Constant(true),
        BlockPredicate::Not(inner) => match prune(inner, depth + 1) {
            Pruned::Constant(value) => Pruned::Constant(!value),
            Pruned::Borrowed(_) => Pruned::Borrowed(predicate),
            Pruned::Owned(inner) => Pruned::Owned(BlockPredicate::Not(Box::new(inner))),
        },
        BlockPredicate::All(values) => prune_list(predicate, values, true, depth),
        BlockPredicate::Any(values) => prune_list(predicate, values, false, depth),
        BlockPredicate::Volume {
            min,
            max,
            predicate: inner,
        } => {
            if (0..3).any(|axis| min[axis] > max[axis]) {
                Pruned::Constant(true)
            } else {
                match prune(inner, depth + 1) {
                    Pruned::Constant(value) => Pruned::Constant(value),
                    Pruned::Borrowed(_) => Pruned::Borrowed(predicate),
                    Pruned::Owned(inner) => Pruned::Owned(BlockPredicate::Volume {
                        min: *min,
                        max: *max,
                        predicate: Box::new(inner),
                    }),
                }
            }
        }
        _ => Pruned::Borrowed(predicate),
    }
}
fn prune_list<'a>(
    predicate: &'a BlockPredicate,
    values: &'a [BlockPredicate],
    all: bool,
    depth: usize,
) -> Pruned<'a> {
    // `identity` is the constant that never decides the list
    // (`true` for `all_of`, `false` for `any_of`); the opposite
    // constant decides it.
    let identity = all;
    let mut kept: Vec<Pruned<'a>> = Vec::new();
    let mut changed = false;
    for value in values {
        match prune(value, depth + 1) {
            Pruned::Constant(constant) if constant == identity => changed = true,
            Pruned::Constant(constant) => {
                if kept.is_empty() {
                    return Pruned::Constant(constant);
                }
                kept.push(Pruned::Constant(constant));
                changed = true;
                break;
            }
            child @ Pruned::Owned(_) => {
                changed = true;
                kept.push(child);
            }
            child => kept.push(child),
        }
    }
    if kept.is_empty() {
        return Pruned::Constant(identity);
    }
    if !changed {
        return Pruned::Borrowed(predicate);
    }
    let children = kept
        .into_iter()
        .map(|child| match child {
            Pruned::Constant(true) => BlockPredicate::True,
            Pruned::Constant(false) => BlockPredicate::Any(Vec::new()),
            Pruned::Borrowed(child) => child.clone(),
            Pruned::Owned(child) => child,
        })
        .collect();
    Pruned::Owned(if all {
        BlockPredicate::All(children)
    } else {
        BlockPredicate::Any(children)
    })
}
fn within_radius(dx: i32, dy: i32, dz: i32, radius_sq: f32) -> bool {
    (dx * dx + dy * dy + dz * dz) as f32 <= radius_sq
}
fn spend<E>(remaining: &mut usize) -> Result<(), BlockBlobError<E>> {
    if *remaining == 0 {
        return Err(BlockBlobError::WorkLimit);
    }
    *remaining -= 1;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::random::LegacyRandom;
    use std::{collections::BTreeSet, sync::Arc};

    #[derive(Default)]
    struct World {
        writes: Vec<[i32; 3]>,
    }
    impl FeatureWorld for World {
        type Error = std::convert::Infallible;
        fn block(&mut self, _position: [i32; 3]) -> Result<BlockStateId, Self::Error> {
            Ok(BlockStateId(0))
        }
        fn set_block(
            &mut self,
            position: [i32; 3],
            _state: BlockStateId,
            _flags: i32,
        ) -> Result<bool, Self::Error> {
            self.writes.push(position);
            Ok(true)
        }
    }
    impl PlacementContext for World {
        fn generation(&self) -> super::super::anchor::WorldGenerationContext {
            super::super::anchor::WorldGenerationContext::new(-64, 384, 63)
        }
        fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
            Ok(-64)
        }
        fn height(
            &mut self,
            _kind: crate::heightmap::HeightmapType,
            _x: i32,
            _z: i32,
        ) -> Result<i32, PlacementQueryError> {
            Err(PlacementQueryError::Unavailable)
        }
        fn block_state(
            &mut self,
            _position: [i32; 3],
        ) -> Result<BlockStateId, PlacementQueryError> {
            Ok(BlockStateId(0))
        }
    }
    fn matching(state: u32) -> BlockPredicate {
        BlockPredicate::MatchingBlocks {
            states: Arc::new(BTreeSet::from([BlockStateId(state)])),
            offset: [0; 3],
        }
    }
    fn feature(can_place_on: BlockPredicate, can_replace: BlockPredicate) -> BlockBlobFeature {
        BlockBlobFeature {
            state: BlockStateId(1),
            can_place_on,
            can_replace,
        }
    }
    fn constant_value(predicate: &BlockPredicate) -> Option<bool> {
        match prune(predicate, 0) {
            Pruned::Constant(value) => Some(value),
            Pruned::Borrowed(_) | Pruned::Owned(_) => None,
        }
    }

    #[test]
    fn sphere_test_excludes_corners_keeps_faces_and_edges() {
        // Full radii (1,1,1): radius 1.499, squared ~2.247.
        let full = 1.499_f32 * 1.499;
        assert!(within_radius(0, 0, 0, full));
        assert!(within_radius(1, 0, 0, full));
        assert!(within_radius(1, 1, 0, full));
        assert!(!within_radius(1, 1, 1, full));
        assert!(!within_radius(-1, -1, -1, full));
        // Zero radii: radius 0.5, only the centre cell.
        assert!(within_radius(0, 0, 0, 0.25));
        assert!(!within_radius(1, 0, 0, 0.25));
    }

    #[test]
    fn edge_cells_are_clipped_not_collapsed_onto_the_bound() {
        let mut world = World::default();
        let mut random = LegacyRandom::new(5);
        assert!(
            feature(BlockPredicate::True, BlockPredicate::True)
                .place(&mut world, &mut random, [i32::MAX, 64, i32::MIN])
                .unwrap()
        );
        let unique: BTreeSet<_> = world.writes.iter().copied().collect();
        assert_eq!(unique.len(), world.writes.len(), "{:?}", world.writes);
    }

    #[test]
    fn centre_shifted_past_the_edge_stays_shifted() {
        // Seed 2 draws radii (1,0,1), then an x shift of -1, then
        // radii (1,0,1) again: from x = i32::MIN the second centre is
        // MIN - 1, whose sphere reaches MIN but not MIN + 1. A centre
        // saturated back to MIN would rewrite MIN + 1 in later blobs.
        let mut world = World::default();
        let mut random = LegacyRandom::new(2);
        assert!(
            feature(BlockPredicate::True, BlockPredicate::True)
                .place(&mut world, &mut random, [i32::MIN, 64, 10])
                .unwrap()
        );
        assert_eq!(
            world
                .writes
                .iter()
                .filter(|cell| cell[0] == i32::MIN + 1)
                .count(),
            1,
            "{:?}",
            world.writes
        );
    }

    #[test]
    fn unsupported_descent_places_nothing_and_draws_nothing() {
        let mut world = World::default();
        let mut random = LegacyRandom::new(5);
        assert!(
            !feature(matching(99), BlockPredicate::True)
                .place(&mut world, &mut random, [10, 64, 10])
                .unwrap()
        );
        assert!(world.writes.is_empty());
        assert_eq!(random.next_long(), LegacyRandom::new(5).next_long());
    }

    #[test]
    fn can_replace_gates_every_write_but_not_the_draws() {
        let mut world = World::default();
        let mut random = LegacyRandom::new(5);
        assert!(
            feature(BlockPredicate::True, matching(99))
                .place(&mut world, &mut random, [10, 64, 10])
                .unwrap()
        );
        assert!(world.writes.is_empty());
        assert_ne!(random.next_long(), LegacyRandom::new(5).next_long());
    }

    #[test]
    fn long_descent_does_not_starve_the_blob_loop() {
        // Support only at y <= 0 with the origin 1_048_575 cells
        // above it: the descent spends all but one unit of its
        // budget. With a shared pool the blob loop (at least one
        // cell per blob, three blobs) then hit WorkLimit part-way
        // through writing; its own bounded budget must let the
        // placement finish.
        let support = BlockPredicate::HeightRange {
            min: super::super::anchor::VerticalAnchor::Absolute(-64),
            max: super::super::anchor::VerticalAnchor::Absolute(0),
        };
        let mut world = World::default();
        let mut random = LegacyRandom::new(5);
        assert!(
            feature(support, BlockPredicate::True)
                .place(&mut world, &mut random, [10, 1_048_575, 10])
                .unwrap()
        );
        assert!(!world.writes.is_empty());
    }

    #[test]
    fn constant_false_support_returns_false_not_work_limit() {
        // Origin more than the 1_048_576 descent budget above the
        // floor: a support predicate that is constant-false used to
        // scan the whole budget and fail with WorkLimit, where the
        // descent it models simply reaches the floor and places
        // nothing. No writes, no random draws, plain `false`.
        for can_place_on in [
            BlockPredicate::Any(Vec::new()),
            BlockPredicate::Not(Box::new(BlockPredicate::True)),
            BlockPredicate::All(vec![BlockPredicate::Any(Vec::new()), matching(99)]),
        ] {
            let mut world = World::default();
            let mut random = LegacyRandom::new(5);
            assert!(
                !feature(can_place_on, BlockPredicate::True)
                    .place(&mut world, &mut random, [10, 2_000_000, 10])
                    .unwrap()
            );
            assert!(world.writes.is_empty());
            assert_eq!(random.next_long(), LegacyRandom::new(5).next_long());
        }
    }

    #[test]
    fn constant_fold_respects_short_circuit_order() {
        // A querying child ahead of the deciding constant is
        // evaluated first by `test_inner`, so the tree is not
        // constant and the descent must still run (and query).
        assert_eq!(
            constant_value(&BlockPredicate::All(vec![
                matching(99),
                BlockPredicate::Any(Vec::new())
            ])),
            None
        );
        assert_eq!(
            constant_value(&BlockPredicate::Any(vec![
                matching(99),
                BlockPredicate::True
            ])),
            None
        );
        assert_eq!(constant_value(&matching(99)), None);
        assert_eq!(
            constant_value(&BlockPredicate::All(Vec::new())),
            Some(true)
        );
        assert_eq!(
            constant_value(&BlockPredicate::Any(vec![
                BlockPredicate::True,
                matching(99)
            ])),
            Some(true)
        );
    }

    #[test]
    fn wide_constant_can_replace_is_folded_once_not_per_cell() {
        // 70_000 constant children exceed the predicate evaluator's
        // 65_536-node per-test budget, so testing this tree per
        // cell errored with WorkLimit on the first cell even though
        // its outcome is known without querying the world. Folded
        // once, the true tree writes exactly what plain `True`
        // writes for the same seed, and the false tree writes
        // nothing while consuming the identical draws.
        let wide_true = BlockPredicate::All(vec![BlockPredicate::True; 70_000]);
        let mut wide_false_children = vec![BlockPredicate::True; 70_000];
        wide_false_children.push(BlockPredicate::Any(Vec::new()));
        let wide_false = BlockPredicate::All(wide_false_children);

        let mut plain_world = World::default();
        let mut plain_random = LegacyRandom::new(5);
        assert!(
            feature(BlockPredicate::True, BlockPredicate::True)
                .place(&mut plain_world, &mut plain_random, [10, 64, 10])
                .unwrap()
        );

        let mut true_world = World::default();
        let mut true_random = LegacyRandom::new(5);
        assert!(
            feature(BlockPredicate::True, wide_true)
                .place(&mut true_world, &mut true_random, [10, 64, 10])
                .unwrap()
        );
        assert_eq!(true_world.writes, plain_world.writes);
        assert_eq!(true_random.next_long(), plain_random.next_long());

        let mut false_world = World::default();
        let mut false_random = LegacyRandom::new(5);
        assert!(
            feature(BlockPredicate::True, wide_false)
                .place(&mut false_world, &mut false_random, [10, 64, 10])
                .unwrap()
        );
        assert!(false_world.writes.is_empty());
        // Identical draws to the plain placement: replaying its seed
        // through a plain feature must land on the same next value.
        let mut replay_random = LegacyRandom::new(5);
        let mut replay_world = World::default();
        feature(BlockPredicate::True, BlockPredicate::True)
            .place(&mut replay_world, &mut replay_random, [10, 64, 10])
            .unwrap();
        assert_eq!(false_random.next_long(), replay_random.next_long());
    }

    #[test]
    fn wide_constant_true_support_skips_the_descent_test() {
        // Same budget overflow on the support side: the descent's
        // first test of this tree errored with WorkLimit, where the
        // fold knows the descent breaks immediately with the origin
        // unmoved -- writes identical to plain `True` support. An
        // origin at the floor still places nothing and draws
        // nothing.
        let wide_true = || BlockPredicate::All(vec![BlockPredicate::True; 70_000]);

        let mut plain_world = World::default();
        assert!(
            feature(BlockPredicate::True, BlockPredicate::True)
                .place(&mut plain_world, &mut LegacyRandom::new(5), [10, 64, 10])
                .unwrap()
        );
        let mut world = World::default();
        assert!(
            feature(wide_true(), BlockPredicate::True)
                .place(&mut world, &mut LegacyRandom::new(5), [10, 64, 10])
                .unwrap()
        );
        assert_eq!(world.writes, plain_world.writes);

        let mut floor_world = World::default();
        let mut floor_random = LegacyRandom::new(5);
        assert!(
            !feature(wide_true(), BlockPredicate::True)
                .place(&mut floor_world, &mut floor_random, [10, -61, 10])
                .unwrap()
        );
        assert!(floor_world.writes.is_empty());
        assert_eq!(floor_random.next_long(), LegacyRandom::new(5).next_long());
    }

    #[test]
    fn large_constant_volume_is_folded_not_budget_multiplied() {
        // A 33^3-cell volume over 100 constant `true`s is small to
        // decode, but one evaluator test visits the child per
        // cell: ~3.6M nodes against the 65_536 budget, so both
        // the descent test and the first blob cell errored with
        // WorkLimit despite the known outcome. Folded, placement
        // through either predicate writes exactly what plain
        // `True` writes for the same seed, draws included.
        let volume = |predicate: BlockPredicate| BlockPredicate::Volume {
            min: [-16; 3],
            max: [16; 3],
            predicate: Box::new(predicate),
        };
        let large_true = || volume(BlockPredicate::All(vec![BlockPredicate::True; 100]));

        let mut plain_world = World::default();
        let mut plain_random = LegacyRandom::new(5);
        assert!(
            feature(BlockPredicate::True, BlockPredicate::True)
                .place(&mut plain_world, &mut plain_random, [10, 64, 10])
                .unwrap()
        );
        let plain_next = plain_random.next_long();

        for (can_place_on, can_replace) in [
            (large_true(), BlockPredicate::True),
            (BlockPredicate::True, large_true()),
        ] {
            let mut world = World::default();
            let mut random = LegacyRandom::new(5);
            assert!(
                feature(can_place_on, can_replace)
                    .place(&mut world, &mut random, [10, 64, 10])
                    .unwrap()
            );
            assert_eq!(world.writes, plain_world.writes);
            assert_eq!(random.next_long(), plain_next);
        }

        // A constant-false child decides a non-empty volume at
        // its first cell: no writes, identical draws. A querying
        // child keeps a non-empty volume non-constant, while an
        // empty volume never evaluates its child and is true.
        let mut false_children = vec![BlockPredicate::True; 100];
        false_children.push(BlockPredicate::Any(Vec::new()));
        let mut false_world = World::default();
        let mut false_random = LegacyRandom::new(5);
        assert!(
            feature(BlockPredicate::True, volume(BlockPredicate::All(false_children)))
                .place(&mut false_world, &mut false_random, [10, 64, 10])
                .unwrap()
        );
        assert!(false_world.writes.is_empty());
        assert_eq!(false_random.next_long(), plain_next);
        assert_eq!(constant_value(&volume(matching(99))), None);
        let empty = BlockPredicate::Volume {
            min: [1, 0, 0],
            max: [0, 0, 0],
            predicate: Box::new(matching(99)),
        };
        assert_eq!(constant_value(&empty), Some(true));
    }

    #[test]
    fn large_constant_sibling_does_not_block_the_querying_child() {
        // The large constant volume above, as a sibling ahead of
        // a querying child instead of the whole predicate: the
        // tree is not constant, so it used to fall through to
        // `test`, where evaluating the volume alone (~3.6M
        // budget nodes) errored with WorkLimit before the
        // querying child was reached and failed the placement.
        // Pruned, the querying child decides: `matching(0)`
        // holds in this world, so every case writes exactly
        // what plain `True` writes for the same seed, draws
        // included. The third case is the `any_of` mirror: a
        // constant-false subtree that is itself expensive to
        // evaluate ahead of the querying child.
        let volume = |predicate: BlockPredicate| BlockPredicate::Volume {
            min: [-16; 3],
            max: [16; 3],
            predicate: Box::new(predicate),
        };
        let large_true = || volume(BlockPredicate::All(vec![BlockPredicate::True; 100]));

        let mut plain_world = World::default();
        let mut plain_random = LegacyRandom::new(5);
        assert!(
            feature(BlockPredicate::True, BlockPredicate::True)
                .place(&mut plain_world, &mut plain_random, [10, 64, 10])
                .unwrap()
        );
        let plain_next = plain_random.next_long();

        for (can_place_on, can_replace) in [
            (
                BlockPredicate::All(vec![large_true(), matching(0)]),
                BlockPredicate::True,
            ),
            (
                BlockPredicate::True,
                BlockPredicate::All(vec![large_true(), matching(0)]),
            ),
            (
                BlockPredicate::True,
                BlockPredicate::Any(vec![
                    BlockPredicate::All(vec![large_true(), BlockPredicate::Any(Vec::new())]),
                    matching(0),
                ]),
            ),
        ] {
            let mut world = World::default();
            let mut random = LegacyRandom::new(5);
            assert!(
                feature(can_place_on, can_replace)
                    .place(&mut world, &mut random, [10, 64, 10])
                    .unwrap()
            );
            assert_eq!(world.writes, plain_world.writes);
            assert_eq!(random.next_long(), plain_next);
        }
    }
}
