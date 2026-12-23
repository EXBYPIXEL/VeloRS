//! 26.3 projection-style features: `minecraft:projected_random_patchy_square`
//! and `minecraft:stepped_column_cluster` (basalt columns).
//!
//! Honesty (both halves production-live, re-verified
//! 2026-12-18): neither body is test-only. The patchy
//! square runs through the `feature_graph.rs` dispatch
//! arm into `src/live48/projected.rs`
//! (`ice_patch_attempt_stamps`) and its production
//! caller `Gen::decorate_ice_patch` in
//! `src/worldgen.rs` (ice-spikes biome gate, BDS
//! attempt rule, target-block stamp guard), stamping
//! `minecraft:packed_ice` cells. The stepped cluster
//! runs through `nether_basalt_columns_attempt_stamps`
//! and its production caller
//! `stamp_nether_basalt_column_attempts` in
//! `src/dimensions.rs` (nether decor, basalt-deltas
//! guard, BDS attempt rule), stamping
//! `minecraft:basalt` cells into the chunk overlay;
//! the old single-column substitute is deleted.
//! Parameter provenance and honest limits (sourced
//! Java-bundle harmonization, Bedrock engine values
//! unproven, no BDS harvest diff or phone proof yet)
//! live in the `src/live48/projected.rs` header; no
//! number there or here is an iceberg size or a
//! vanilla claim.
use super::{
    DecodeError, Object,
    block_feature::FeatureBlockBindings,
    block_predicate::BlockPredicate,
    feature::FeatureWorld,
    feature_graph::FeatureExecutionError,
    int_range,
    placement::{PlacementContext, PlacementQueryError},
    required,
    state_provider::BlockStateProvider,
    tree::{TreeDecoder, TreeResult, kind, read, sample_optional, sample_state, write},
    tree_blocks::TreeBlocks,
    value_provider::IntProvider,
};
use crate::registry::BlockStateId;
use horizon_core::random::RandomSource;
use std::{collections::BTreeSet, sync::Arc};

fn query<E>(error: PlacementQueryError) -> FeatureExecutionError<E> {
    FeatureExecutionError::Query(error)
}

/// Inclusive build-height gate for a patchy-square
/// landing. Both ends are checked: the drop walk only
/// moves down, so an origin above the build height
/// (a heightmap origin can be `max_y + 1`) whose
/// predicate stops immediately would otherwise write
/// above the world, while a projection that descends
/// back into range still lands. Inverted bounds
/// contain nothing, so the gate fails closed.
fn landing_in_build_height(y: i32, min_y: i32, max_y: i32) -> bool {
    (min_y..=max_y).contains(&y)
}

/// Cell directly below `cursor`, or `None` at
/// `i32::MIN`: there is no cell below it, and the
/// wrapping offset used elsewhere would silently
/// teleport the drop walk / surface search / support
/// read to `i32::MAX` and could land or support a
/// write based on the opposite end of the world.
/// Callers fail closed on `None` (stop the walk,
/// no landing, no support).
fn cursor_below(cursor: [i32; 3]) -> Option<[i32; 3]> {
    Some([cursor[0], cursor[1].checked_sub(1)?, cursor[2]])
}

/// Cell directly above `cursor`, or `None` at
/// `i32::MAX`, for the same reason as
/// [`cursor_below`]: the air search and the column
/// walk must end at the top instead of wrapping to
/// `i32::MIN` and sampling/placing there.
fn cursor_above(cursor: [i32; 3]) -> Option<[i32; 3]> {
    Some([cursor[0], cursor[1].checked_add(1)?, cursor[2]])
}

/// Exclusive floor of the surface search: it only
/// checks cells strictly above `min_y + 1`.
/// Saturating, so an absurd `min_y == i32::MAX`
/// keeps the floor at the top (search finds
/// nothing, fail closed) instead of wrapping to
/// `i32::MIN` and searching the whole column.
fn surface_floor_exclusive(min_y: i32) -> i32 {
    min_y.saturating_add(1)
}

/// Blocks a stepped-column cell may still place, or
/// `None` when its Manhattan step already exhausts the
/// column height. Such a cell can never write, sample,
/// or mark the cluster placed, so the caller skips its
/// predicate and surface/air searches entirely instead
/// of running them only to enter a dead write loop.
/// `step_limit` is a Manhattan distance, hence
/// non-negative; the subtraction is checked so an
/// extreme height fails closed rather than wrapping.
fn column_cell_blocks(column_height: i32, step_limit: i32) -> Option<i32> {
    let blocks_y = column_height.checked_sub(step_limit / 2)?;
    (blocks_y >= 0).then_some(blocks_y)
}

/// Surface/air search budget of a stepped-column
/// cell, or `None` when the cell can never land.
/// The search limit is the Manhattan step itself, so
/// the centre cell (step 0, exactly one per column)
/// enters `find_surface`/`find_air` with a zero
/// limit and always comes back `None`: it can never
/// write, sample, or mark the cluster placed. The
/// caller therefore skips it before its `can_replace`
/// predicate test instead of paying that world query
/// for a search that checks no cell. The predicate
/// is a pure query and the searches consume no
/// randomness, so skipping changes no sample, write,
/// or placed outcome. A negative step cannot occur
/// (`offset_manhattan_step` is non-negative) and
/// likewise fails closed.
fn column_cell_search_limit(step_limit: i32) -> Option<i32> {
    (step_limit > 0).then_some(step_limit)
}

/// Manhattan step of a stepped-column offset whose y
/// component is always zero (cluster columns sample
/// `next_int_bound(1)` for y; column cells offset only
/// x/z). Both callers already know `dx`/`dz`, so the
/// step is `|dx| + |dz|` directly instead of rebuilding
/// it from the wrapped absolute position with a
/// `dist_manhattan` call per column/cell attempt.
/// Checked so an extreme offset fails closed (`None`,
/// cell skipped) rather than wrapping into a small
/// step that would place.
fn offset_manhattan_step(dx: i32, dz: i32) -> Option<i32> {
    dx.checked_abs()?.checked_add(dz.checked_abs()?)
}

/// Horizontal offset of `origin`, or `None` when it
/// would leave the i32 world. The step gating above
/// is computed from the offsets themselves, so a
/// wrapping offset (the old `tb::offset` /
/// `wrapping_add` construction) near `i32::MAX` /
/// `i32::MIN` kept its small step and could test,
/// sample, and write at the opposite end of the
/// world; the pre-optimisation distance from the
/// wrapped absolute position rejected those cells.
/// Production callers already validate the feature
/// radius inside i32, so this only fails closed for
/// a generic-dispatch origin at the edge; no sourced
/// size/reach/height number changes.
fn checked_offset_xz(origin: [i32; 3], dx: i32, dz: i32) -> Option<[i32; 3]> {
    Some([
        origin[0].checked_add(dx)?,
        origin[1],
        origin[2].checked_add(dz)?,
    ])
}

fn predicate(
    object: &Object,
    name: &'static str,
    bindings: &FeatureBlockBindings<'_>,
    depth: usize,
    remaining: &mut usize,
) -> Result<BlockPredicate, DecodeError> {
    BlockPredicate::decode_with_blocks(
        required(object, name)?.get(),
        depth + 1,
        remaining,
        Some(bindings),
    )
}

/// Production-live via `ice_patch_attempt_stamps` /
/// `Gen::decorate_ice_patch` (see module doc); parameter
/// provenance and limits are in the
/// `src/live48/projected.rs` header.
#[derive(Clone, Debug)]
pub struct ProjectedPatchySquareFeature {
    block: BlockStateProvider,
    project_through: BlockPredicate,
    size: IntProvider,
    max_projection_height: i32,
}
impl ProjectedPatchySquareFeature {
    pub(crate) fn decode(
        json: &str,
        bindings: &FeatureBlockBindings<'_>,
        depth: usize,
        remaining: &mut usize,
    ) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        if kind(&object)? != "minecraft:projected_random_patchy_square" {
            return Err(DecodeError::Field("projected patchy square type"));
        }
        let mut decoder = TreeDecoder {
            bindings,
            depth,
            remaining,
        };
        let block = decoder.provider(required(&object, "block")?)?;
        let size = decoder.int_provider(required(&object, "size")?, 1, 16)?;
        Ok(Self {
            block,
            size,
            project_through: predicate(&object, "project_through", bindings, depth, remaining)?,
            max_projection_height: int_range(
                required(&object, "max_projection_height")?,
                "max_projection_height",
                0,
                i32::MAX,
            )?,
        })
    }
    pub(crate) fn place<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        let size = self.size.sample(random)?;
        let bound = size.wrapping_mul(size).wrapping_add(1);
        let min_y = world.min_y().map_err(query)?;
        let max_y = world.max_y().map_err(query)?;
        for dx in -size..=size {
            for dz in -size..=size {
                let probability = dx.abs().wrapping_mul(dz.abs());
                if random.next_int_bound(bound)? < bound.wrapping_sub(probability) {
                    // Edge origin: never drop/write at the
                    // wrapped opposite end (see
                    // `checked_offset_xz`). The probability
                    // draw above is unchanged.
                    let Some(mut base) = checked_offset_xz(origin, dx, dz) else {
                        continue;
                    };
                    // The decoded cap may be i32::MAX and the
                    // predicate can keep matching void air below
                    // the floor, so bound the walk to one step
                    // past min_y: every in-world landing (and the
                    // cap-0 one-step quirk above the floor) is
                    // unchanged, and a walk that would leave the
                    // world ends below min_y, where no write
                    // happens below.
                    let mut drop = self.max_projection_height.max(1).min(
                        base[1]
                            .saturating_sub(min_y)
                            .saturating_add(1)
                            .max(1),
                    );
                    // Same predicate-test/move order and
                    // count as a test-then-move loop; a
                    // base at i32::MIN has no cell below
                    // to test, so the walk stops there
                    // instead of testing i32::MAX.
                    while drop > 0 {
                        let Some(below) = cursor_below(base) else {
                            break;
                        };
                        if !self.project_through.test(world, below).map_err(query)? {
                            break;
                        }
                        base = below;
                        drop -= 1;
                    }
                    if let Some(state) = sample_optional(&self.block, world, random, base)? {
                        if landing_in_build_height(base[1], min_y, max_y) {
                            write(world, base, state, 2)?;
                        }
                    }
                }
            }
        }
        Ok(true)
    }
}

#[derive(Clone, Debug)]
pub struct SteppedColumnClusterFeature {
    block: BlockStateProvider,
    continue_through: BlockPredicate,
    can_replace: BlockPredicate,
    cannot_place_on: Arc<BTreeSet<BlockStateId>>,
    cluster_reach: IntProvider,
    column_count: IntProvider,
    column_reach: IntProvider,
    height: IntProvider,
    blocks: Arc<TreeBlocks>,
}
impl SteppedColumnClusterFeature {
    pub(crate) fn decode(
        json: &str,
        bindings: &FeatureBlockBindings<'_>,
        depth: usize,
        remaining: &mut usize,
    ) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        if kind(&object)? != "minecraft:stepped_column_cluster" {
            return Err(DecodeError::Field("stepped column cluster type"));
        }
        let blocks = bindings.tree_blocks()?;
        let mut decoder = TreeDecoder {
            bindings,
            depth,
            remaining,
        };
        let block = decoder.provider(required(&object, "block")?)?;
        let cannot_place_on = decoder.block_set(required(&object, "cannot_place_on")?)?;
        let cluster_reach = decoder.int_provider(required(&object, "cluster_reach")?, 0, 13)?;
        let column_count = decoder.int_provider(required(&object, "column_count")?, 1, 150)?;
        let column_reach = decoder.int_provider(required(&object, "column_reach")?, 0, 3)?;
        let height = decoder.int_provider(required(&object, "height")?, 1, 10)?;
        Ok(Self {
            block,
            continue_through: predicate(&object, "continue_through", bindings, depth, remaining)?,
            can_replace: predicate(&object, "can_replace", bindings, depth, remaining)?,
            cannot_place_on,
            cluster_reach,
            column_count,
            column_reach,
            height,
            blocks,
        })
    }
    fn can_place_at<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        p: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        if !self.can_replace.test(world, p).map_err(query)? {
            return Ok(false);
        }
        self.can_place_on_below(world, p)
    }
    /// The support half of `can_place_at`, for a cell whose
    /// `can_replace` half the caller has already verified on
    /// the unchanged world (the predicate is a pure query, so
    /// retesting it would only repeat the same world read).
    fn can_place_on_below<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        p: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        // No cell below i32::MIN can support a
        // placement; never read the wrapped i32::MAX.
        let Some(below_pos) = cursor_below(p) else {
            return Ok(false);
        };
        let below = read(world, below_pos)?;
        Ok(!self.blocks.is_air(below) && !self.cannot_place_on.contains(&below))
    }
    pub(crate) fn place<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
    ) -> TreeResult<bool, W::Error> {
        if !self.can_place_at(world, origin)? {
            return Ok(false);
        }
        let column_height = self.height.sample(random)?;
        let reach = column_height.min(self.cluster_reach.sample(random)?);
        let count = self.column_count.sample(random)?;
        let width = reach.wrapping_mul(2).wrapping_add(1);
        let mut placed = false;
        // Build bounds are fixed for the whole cluster;
        // query them on the first column that needs them
        // (preserving the old first-column query point,
        // after its reach sample) and reuse them for the
        // remaining columns instead of re-querying the
        // world twice per column attempt.
        let mut bounds: Option<(i32, i32)> = None;
        for _ in 0..count {
            // Same x/y/z sample order as before; the
            // offsets are kept so the Manhattan step
            // comes from them (y offset is always the
            // `next_int_bound(1)` zero) instead of a
            // `dist_manhattan` over the wrapped pos.
            let dx = random.next_int_bound(width)?.wrapping_sub(reach);
            let y = origin[1].wrapping_add(random.next_int_bound(1)?);
            let dz = random.next_int_bound(width)?.wrapping_sub(reach);
            // `None` at the i32 edge: the column is
            // skipped below, after its reach sample and
            // bounds query, so the RNG stream and error
            // order are unchanged and only the wrapped
            // placement at the opposite end is removed.
            let pos = checked_offset_xz([origin[0], y, origin[2]], dx, dz);
            let blocks_y = offset_manhattan_step(dx, dz)
                .and_then(|step| column_height.checked_sub(step))
                .filter(|blocks_y| *blocks_y >= 0);
            if let Some(blocks_y) = blocks_y {
                let column_reach = self.column_reach.sample(random)?;
                let (min_y, max_y) = match bounds {
                    Some(bounds) => bounds,
                    None => {
                        let queried = (
                            world.min_y().map_err(query)?,
                            world.max_y().map_err(query)?,
                        );
                        bounds = Some(queried);
                        queried
                    }
                };
                if let Some(pos) = pos {
                    placed |= self.place_column(
                        world,
                        random,
                        pos,
                        blocks_y,
                        column_reach,
                        min_y,
                        max_y,
                    )?;
                }
            }
        }
        Ok(placed)
    }
    fn place_column<W: FeatureWorld + PlacementContext, R: RandomSource>(
        &self,
        world: &mut W,
        random: &mut R,
        origin: [i32; 3],
        column_height: i32,
        reach: i32,
        min_y: i32,
        max_y: i32,
    ) -> TreeResult<bool, W::Error> {
        let mut placed = false;
        // BlockPos.betweenClosed over a single layer: x fastest, then z.
        for dz in -reach..=reach {
            for dx in -reach..=reach {
                // Step from the known offsets (y offset
                // is zero); a step-exhausted cell is
                // skipped before its position is even
                // built. Such a cell can never write,
                // sample, or mark the cluster placed, so
                // its predicate and surface/air searches
                // are skipped instead of running into a
                // dead write loop.
                let Some(step_limit) = offset_manhattan_step(dx, dz) else {
                    continue;
                };
                // The centre cell's zero search limit
                // can never land (see
                // `column_cell_search_limit`), so skip
                // it before its predicate test.
                let Some(search_limit) = column_cell_search_limit(step_limit) else {
                    continue;
                };
                let Some(mut blocks_y) = column_cell_blocks(column_height, step_limit) else {
                    continue;
                };
                // Edge origin: skip instead of searching
                // / writing at the wrapped opposite end.
                let Some(pos) = checked_offset_xz(origin, dx, dz) else {
                    continue;
                };
                // A surface landing is `can_place_at`-verified,
                // so its first cell is known replaceable; an air
                // landing is not. Carrying that fact avoids one
                // duplicate predicate query per surface cell.
                let (column, mut cursor_replaceable) =
                    if self.can_replace.test(world, pos).map_err(query)? {
                        (self.find_surface(world, pos, search_limit, min_y)?, true)
                    } else {
                        (self.find_air(world, pos, search_limit, max_y)?, false)
                    };
                let Some(mut cursor) = column else {
                    continue;
                };
                while blocks_y >= 0 {
                    let replaceable = if cursor_replaceable {
                        cursor_replaceable = false;
                        true
                    } else {
                        self.can_replace.test(world, cursor).map_err(query)?
                    };
                    if replaceable {
                        let state = sample_state(&self.block, world, random, cursor)?;
                        // The upward walk can leave the build
                        // height (a landing at `max_y`, or a
                        // search starting outside the range);
                        // sample and count the placement as
                        // before, but never write outside it.
                        if landing_in_build_height(cursor[1], min_y, max_y) {
                            write(world, cursor, state, 3)?;
                        }
                        placed = true;
                    } else if !self.continue_through.test(world, cursor).map_err(query)? {
                        break;
                    }
                    // No cell above i32::MAX: end the
                    // column instead of wrapping to
                    // i32::MIN and sampling/placing
                    // there. Sample/write/placed order
                    // for the current cell is unchanged.
                    let Some(next) = cursor_above(cursor) else {
                        break;
                    };
                    cursor = next;
                    blocks_y -= 1;
                }
            }
        }
        Ok(placed)
    }
    /// Caller contract: the starting cell is already verified
    /// `can_replace`, so the first checked cell only needs its
    /// support half; cells below it get the full check.
    fn find_surface<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        mut cursor: [i32; 3],
        mut limit: i32,
        min_y: i32,
    ) -> TreeResult<Option<[i32; 3]>, W::Error> {
        let mut first = true;
        // Hoisted out of the loop (was recomputed per
        // step) and saturating: see
        // `surface_floor_exclusive`.
        let floor = surface_floor_exclusive(min_y);
        while cursor[1] > floor && limit > 0 {
            limit -= 1;
            let placeable = if first {
                first = false;
                self.can_place_on_below(world, cursor)?
            } else {
                self.can_place_at(world, cursor)?
            };
            if placeable {
                return Ok(Some(cursor));
            }
            let Some(next) = cursor_below(cursor) else {
                return Ok(None);
            };
            cursor = next;
        }
        Ok(None)
    }
    fn find_air<W: FeatureWorld + PlacementContext>(
        &self,
        world: &mut W,
        mut cursor: [i32; 3],
        mut limit: i32,
        max_y: i32,
    ) -> TreeResult<Option<[i32; 3]>, W::Error> {
        while cursor[1] <= max_y && limit > 0 {
            limit -= 1;
            let state = read(world, cursor)?;
            if self.cannot_place_on.contains(&state) {
                return Ok(None);
            }
            if self.blocks.is_air(state) {
                return Ok(Some(cursor));
            }
            // At i32::MAX (only reachable when
            // max_y == i32::MAX) there is no cell
            // above to search; do not wrap to
            // i32::MIN and keep searching there.
            let Some(next) = cursor_above(cursor) else {
                return Ok(None);
            };
            cursor = next;
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        checked_offset_xz, column_cell_blocks, column_cell_search_limit, cursor_above,
        cursor_below, landing_in_build_height, offset_manhattan_step, surface_floor_exclusive,
    };

    /// Horizontal offsets never wrap to the opposite
    /// end of the world: a patchy cell, cluster
    /// column, or column cell whose x/z would leave
    /// i32 is skipped instead of testing/sampling/
    /// writing there with its small offset step. The
    /// y coordinate is carried through unchanged, even
    /// at the extremes (the vertical walks fail closed
    /// separately).
    #[test]
    fn checked_offset_xz_fails_closed_at_world_edge() {
        assert_eq!(checked_offset_xz([10, 64, -5], 3, -2), Some([13, 64, -7]));
        assert_eq!(checked_offset_xz([10, 64, -5], 0, 0), Some([10, 64, -5]));
        assert_eq!(
            checked_offset_xz([i32::MAX, i32::MAX, 0], 0, 0),
            Some([i32::MAX, i32::MAX, 0])
        );
        assert_eq!(checked_offset_xz([i32::MAX, 64, 0], 1, 0), None);
        assert_eq!(checked_offset_xz([0, 64, i32::MAX], 0, 1), None);
        assert_eq!(checked_offset_xz([i32::MIN, 64, 0], -1, 0), None);
        assert_eq!(checked_offset_xz([0, 64, i32::MIN], 0, -1), None);
        assert_eq!(
            checked_offset_xz([i32::MAX - 3, 64, i32::MIN + 3], 3, -3),
            Some([i32::MAX, 64, i32::MIN])
        );
    }

    /// The offset step is plain `|dx| + |dz|` (the y
    /// offset is always zero at both call sites),
    /// symmetric in sign and axis, so cluster/column
    /// gating is unchanged without recomputing the
    /// distance from the absolute position. Extreme
    /// offsets fail closed instead of wrapping into a
    /// small step that would place.
    #[test]
    fn offset_manhattan_step_is_abs_sum_and_fails_closed() {
        assert_eq!(offset_manhattan_step(0, 0), Some(0));
        assert_eq!(offset_manhattan_step(-3, 2), Some(5));
        assert_eq!(offset_manhattan_step(3, -2), Some(5));
        assert_eq!(offset_manhattan_step(-2, -3), Some(5));
        assert_eq!(offset_manhattan_step(10, -10), Some(20));
        assert_eq!(offset_manhattan_step(i32::MIN, 0), None);
        assert_eq!(offset_manhattan_step(0, i32::MIN), None);
        assert_eq!(offset_manhattan_step(i32::MAX, 1), None);
        assert_eq!(offset_manhattan_step(i32::MAX, 0), Some(i32::MAX));
    }

    /// A stepped-column cell keeps placing while its
    /// halved Manhattan step fits the column height
    /// (odd steps round down, so step 1 still places at
    /// height 0), and is skipped once the step exhausts
    /// it: those cells previously still paid a predicate
    /// test plus a surface/air search into a dead loop.
    #[test]
    fn column_cell_blocks_skips_step_exhausted_cells() {
        assert_eq!(column_cell_blocks(0, 0), Some(0));
        assert_eq!(column_cell_blocks(0, 1), Some(0));
        assert_eq!(column_cell_blocks(0, 2), None);
        assert_eq!(column_cell_blocks(1, 3), Some(0));
        assert_eq!(column_cell_blocks(1, 4), None);
        assert_eq!(column_cell_blocks(10, 6), Some(7));
        // Negative or extreme heights fail closed
        // instead of wrapping into a live cell.
        assert_eq!(column_cell_blocks(-1, 0), None);
        assert_eq!(column_cell_blocks(i32::MIN, 2), None);
        assert_eq!(column_cell_blocks(i32::MAX, 0), Some(i32::MAX));
    }

    /// The centre cell of a column (Manhattan step 0)
    /// has a zero surface/air search limit and can
    /// never land, so it is skipped before its
    /// `can_replace` predicate test; every off-centre
    /// cell keeps its full step as the search budget,
    /// unchanged. Negative steps (unreachable from
    /// `offset_manhattan_step`) fail closed too.
    #[test]
    fn column_cell_search_limit_skips_centre_cell() {
        assert_eq!(column_cell_search_limit(0), None);
        assert_eq!(column_cell_search_limit(1), Some(1));
        assert_eq!(column_cell_search_limit(2), Some(2));
        assert_eq!(column_cell_search_limit(6), Some(6));
        assert_eq!(column_cell_search_limit(-1), None);
        assert_eq!(column_cell_search_limit(i32::MAX), Some(i32::MAX));
    }

    /// Both build-height ends are inclusive landings;
    /// one step past either end is refused, including
    /// the heightmap-origin case `max_y + 1`.
    #[test]
    fn landing_gate_is_inclusive_at_both_ends() {
        assert!(!landing_in_build_height(-65, -64, 319));
        assert!(landing_in_build_height(-64, -64, 319));
        assert!(landing_in_build_height(319, -64, 319));
        assert!(!landing_in_build_height(320, -64, 319));
    }

    /// Vertical cursor moves never wrap to the
    /// opposite end of the world: the drop walk,
    /// surface/air searches, column walk, and support
    /// read all stop at i32::MIN / i32::MAX instead
    /// of testing, sampling, or placing there. The
    /// surface floor likewise saturates instead of
    /// wrapping an absurd min_y to i32::MIN.
    #[test]
    fn vertical_cursor_moves_fail_closed_at_extremes() {
        assert_eq!(cursor_below([5, 0, -2]), Some([5, -1, -2]));
        assert_eq!(cursor_below([5, -64, -2]), Some([5, -65, -2]));
        assert_eq!(cursor_below([5, i32::MIN, -2]), None);
        assert_eq!(cursor_above([5, 0, -2]), Some([5, 1, -2]));
        assert_eq!(cursor_above([5, 319, -2]), Some([5, 320, -2]));
        assert_eq!(cursor_above([5, i32::MAX, -2]), None);
        assert_eq!(surface_floor_exclusive(-64), -63);
        assert_eq!(surface_floor_exclusive(319), 320);
        assert_eq!(surface_floor_exclusive(i32::MIN), i32::MIN + 1);
        assert_eq!(surface_floor_exclusive(i32::MAX), i32::MAX);
    }

    /// Inverted bounds contain no landing at all: the
    /// gate fails closed instead of writing anywhere.
    #[test]
    fn landing_gate_fails_closed_on_inverted_bounds() {
        assert!(!landing_in_build_height(0, 319, -64));
        assert!(!landing_in_build_height(-64, 319, -64));
        assert!(!landing_in_build_height(319, 319, -64));
    }
}
