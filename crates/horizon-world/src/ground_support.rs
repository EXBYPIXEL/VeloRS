//! Supporting-block selection and Entity ground-state transitions.
//!
//! Horizon copy of `Entity.setOnGroundWithMovement` /
//! `Entity.checkSupportingBlock` and the `Level.findSupportingBlock`
//! reduction, harmonized to Bedrock: callers whose shapes are
//! already collected (the Bedrock player physics step) feed the
//! selection core through `select_supporting_block` instead of
//! re-deriving the closest-support rule locally.
//!
//! Live: `src/player.rs` physics holds a `GroundState`, calls
//! `set_with_movement` with `select_supporting_block` over
//! `supporting_candidate` shapes each step, mirrors `on_ground`
//! to the Bedrock wire flag and reads `supporting_block` for
//! fall-landing/support naming. `horizontal_collision` and
//! `on_ground_no_blocks` stay crate-private (record-internal).
use horizon_core::{
    geometry::{Aabb, Axis, Vec3, VoxelShape},
    position::BlockPos,
};

/// `Vec3i.compareTo`: signed wrapping subtraction in Y/Z/X order.
fn compare_positions(left: BlockPos, right: BlockPos) -> i32 {
    if left.y != right.y {
        left.y.wrapping_sub(right.y)
    } else if left.z != right.z {
        left.z.wrapping_sub(right.z)
    } else {
        left.x.wrapping_sub(right.x)
    }
}

/// The candidate a collision shape contributes to
/// `findSupportingBlock`: `BlockPos.containing(shape.bounds()
/// .getCenter())`, not the shape's own block cell — a shape two
/// or more blocks tall centres in the cell above its base, while
/// a 1.5-tall fence shape (centre at base + 0.75) and a top slab
/// centre in their own cell. Empty shapes
/// contribute nothing (native filters `!shape.isEmpty()`).
pub fn supporting_candidate(shape: &VoxelShape) -> Option<BlockPos> {
    shape.bounds().map(|bounds| BlockPos::containing(bounds.center()))
}

/// Closest-support selection for callers with pre-collected
/// shapes, so the rule has exactly one owner. This is the
/// Horizon `findSupportingBlock` reduction verbatim: the seed
/// is `Double.MAX_VALUE`, so a candidate at NaN or infinite
/// centre distance never replaces it (a non-empty candidate
/// set can still yield nothing), a candidate at exactly
/// `Double.MAX_VALUE` does, and equal distances resolve to
/// the larger position under `Vec3i.compareTo`, so the result
/// does not depend on the order candidates were collected in
/// (scan cursor order vs a caller's cell loop).
///
/// Two speed guards on top of the verbatim reduction, both
/// outcome-identical to evaluating every candidate through
/// `dist_to_center_sqr`:
///
/// A candidate identical to the immediately previous one is
/// skipped without recomputing its centre distance. The live
/// Bedrock caller collects one shape per collision box, so a
/// connected block (fence/wall/stairs arms and post, powder
/// snow layers) contributes several consecutive shapes whose
/// bounds centres land in the same cell. Re-evaluating such a
/// duplicate is provably a no-op: if the first copy won, the
/// second ties its own distance and `compareTo` against
/// itself is 0, never `< 0`; if it lost, `(selected, closest)`
/// is unchanged since, so it loses again identically — NaN,
/// infinite and exactly-`MAX` distances included, as the same
/// deterministic distance is compared against the same state.
/// The equality check compares Z first because the caller's
/// scan order (X outer, Z inner) makes consecutive distinct
/// candidates differ in Z first, so the common no-duplicate
/// path pays one integer compare instead of the full
/// three-axis distance only when a duplicate actually occurs.
///
/// The distance itself is computed in `dist_to_center_sqr`'s
/// exact summation order (`dx*dx + dy*dy + dz*dz`, centre at
/// `+ 0.5` per axis) so winners and ties stay bit-identical,
/// but split after the Y term: the caller's scan (X outer, Y
/// middle, Z inner, foot-filtered to one floor layer) feeds
/// consecutive candidates that share X and Y and differ only
/// in Z, so the `dx*dx + dy*dy` partial is cached from the
/// previous candidate and reused whenever X and Y repeat —
/// the same deterministic value the full computation would
/// produce, NaN and infinite partials included. A partial
/// strictly above `closest` then prunes the Z term entirely:
/// the full distance is the partial plus a square, so it is
/// either at least the partial (finite or infinite square;
/// IEEE addition of a non-negative term never rounds below
/// its left operand) and so strictly above `closest`, or NaN
/// (a NaN square), which is neither below nor equal to the
/// finite `closest` — either way the candidate cannot
/// replace the selection, exactly as the unpruned comparison
/// decides. A partial exactly equal to `closest` is never
/// pruned, because a zero Z term still ties and the
/// `compareTo` tie-break must run.
///
/// When X changes at a constant Y between consecutive
/// candidates — the live scan's X step at the foot layer's
/// constant Y — only the X square is recomputed and the Y
/// square is reused from alongside the cached partial. The
/// invariant after every non-duplicate candidate is that the
/// cached Y square is exactly
/// `(prev.y + 0.5 - entity.y)^2` for the remembered previous
/// candidate; the entity position is fixed for the whole
/// call, so the reused square is bit-identical to
/// recomputing it, NaN and infinite squares included, and
/// the partial keeps the `dx*dx + dy*dy` summation order.
/// The guard for this case sits after the duplicate and
/// X/Y-repeat guards, so the hot path (X/Y repeat while Z
/// varies) evaluates exactly the same comparisons as before
/// and touches no extra state.
pub fn select_supporting_block(
    entity_position: Vec3,
    candidates: impl IntoIterator<Item = BlockPos>,
) -> Option<BlockPos> {
    let mut selected = None;
    let mut closest = f64::MAX;
    let mut previous: Option<BlockPos> = None;
    let mut previous_partial = 0.0;
    let mut previous_dy_sqr = 0.0;
    for candidate in candidates {
        let partial = match previous {
            Some(prev)
                if candidate.z == prev.z && candidate.x == prev.x && candidate.y == prev.y =>
            {
                continue;
            }
            Some(prev) if candidate.x == prev.x && candidate.y == prev.y => previous_partial,
            Some(prev) if candidate.y == prev.y => {
                let dx = f64::from(candidate.x) + 0.5 - entity_position.x;
                dx * dx + previous_dy_sqr
            }
            _ => {
                let dx = f64::from(candidate.x) + 0.5 - entity_position.x;
                let dy = f64::from(candidate.y) + 0.5 - entity_position.y;
                previous_dy_sqr = dy * dy;
                dx * dx + previous_dy_sqr
            }
        };
        previous = Some(candidate);
        previous_partial = partial;
        if partial > closest {
            continue;
        }
        let dz = f64::from(candidate.z) + 0.5 - entity_position.z;
        let distance = partial + dz * dz;
        if distance < closest
            || distance == closest
                && selected.is_none_or(|old| compare_positions(old, candidate) < 0)
        {
            selected = Some(candidate);
            closest = distance;
        }
    }
    selected
}

/// The entity ground record: `onGround`, `horizontalCollision`,
/// `onGroundNoBlocks` and `supportingBlockPos` as one state, so
/// the retry flag can never be updated apart from the support it
/// describes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GroundState {
    pub on_ground: bool,
    pub(crate) horizontal_collision: bool,
    pub(crate) on_ground_no_blocks: bool,
    pub supporting_block: Option<BlockPos>,
}
impl GroundState {
    /// `Entity.setOnGroundWithMovement` writes these flags before
    /// the support query. A failed query preserves any earlier
    /// writes, as in the native method.
    pub fn set_with_movement<E>(
        &mut self,
        on_ground: bool,
        horizontal_collision: bool,
        bounds: Aabb,
        movement: Option<Vec3>,
        find: impl FnMut(Aabb) -> Result<Option<BlockPos>, E>,
    ) -> Result<(), E> {
        self.on_ground = on_ground;
        self.horizontal_collision = horizontal_collision;
        self.check_support(on_ground, bounds, movement, find)
    }
    /// `Entity.checkSupportingBlock`. The optional movement is
    /// native's nullable movement argument: native substitutes
    /// `Vec3.ZERO` for a null movement, so a first-query miss
    /// still retries once at the unshifted footprint rather than
    /// not retrying at all. When the first query
    /// misses and the previous grounded step also found no blocks,
    /// the empty result stands; otherwise it retries at the
    /// pre-horizontal-movement footprint. Airborne clears both
    /// the support and the no-blocks flag. Native's method is
    /// private and only reached after `setOnGround` /
    /// `setOnGroundWithMovement` wrote the same `onGround` value;
    /// writing it here too keeps the record coherent (support
    /// present exactly under the grounded flag the caller mirrors
    /// to the wire) instead of trusting every caller to pre-sync.
    fn check_support<E>(
        &mut self,
        on_ground: bool,
        bounds: Aabb,
        movement: Option<Vec3>,
        mut find: impl FnMut(Aabb) -> Result<Option<BlockPos>, E>,
    ) -> Result<(), E> {
        self.on_ground = on_ground;
        if on_ground {
            let min = bounds.min_position();
            let max = bounds.max_position();
            let foot = Aabb::new(
                Vec3::new(min.x, min.y - 1.0e-6, min.z),
                Vec3::new(max.x, bounds.min(Axis::Y), max.z),
            );
            let mut found = find(foot)?;
            if found.is_none() && !self.on_ground_no_blocks {
                // Native: `movement != null ? movement : Vec3.ZERO`
                // — the retry always runs, unshifted when the
                // movement argument was null.
                let movement = movement.unwrap_or(Vec3::new(0.0, 0.0, 0.0));
                found = find(foot.move_by(Vec3::new(-movement.x, 0.0, -movement.z)))?;
            }
            // Native assigns the (possibly empty) result
            // unconditionally: a grounded miss after the retry
            // must clear a stale support, not keep it
            // under `on_ground_no_blocks = true`.
            self.supporting_block = found;
            self.on_ground_no_blocks = found.is_none();
        } else {
            self.on_ground_no_blocks = false;
            self.supporting_block = None;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds() -> Aabb {
        Aabb::new(Vec3::new(0.2, 64.0, 0.2), Vec3::new(0.8, 65.8, 0.8))
    }

    #[test]
    fn selection_is_closest_centre_with_natural_tie_break() {
        let entity = Vec3::new(0.5, 64.0, 0.5);
        // Equidistant in X: the larger Vec3i position wins
        // whichever order the candidates arrive in (native
        // replaces on `compareTo(old) < 0`, it does not keep
        // the first or the smaller candidate).
        let west = BlockPos::new(-1, 63, 0);
        let east = BlockPos::new(1, 63, 0);
        assert_eq!(select_supporting_block(entity, [west, east]), Some(east));
        assert_eq!(select_supporting_block(entity, [east, west]), Some(east));
        // A strictly closer centre beats the tie-break.
        let under = BlockPos::new(0, 63, 0);
        assert_eq!(
            select_supporting_block(entity, [west, under, east]),
            Some(under)
        );
        assert_eq!(select_supporting_block(entity, []), None);
        // Y dominates the Vec3i order, then Z, then X.
        assert!(compare_positions(BlockPos::new(9, 62, 9), BlockPos::new(-9, 63, -9)) < 0);
        assert!(compare_positions(BlockPos::new(9, 63, -1), BlockPos::new(-9, 63, 1)) < 0);
    }

    #[test]
    fn candidate_is_the_shape_bounds_centre_cell() {
        // Fence-like shape 1.5 tall: centre (base + 0.75) sits in
        // the same cell as the block that owns the shape.
        let fence = VoxelShape::from_box(Aabb::new(
            Vec3::new(0.375, 63.0, 0.375),
            Vec3::new(0.625, 64.5, 0.625),
        ))
        .unwrap();
        assert_eq!(supporting_candidate(&fence), Some(BlockPos::new(0, 63, 0)));
        let tall = VoxelShape::from_box(Aabb::new(
            Vec3::new(0.375, 63.0, 0.375),
            Vec3::new(0.625, 65.0, 0.625),
        ))
        .unwrap();
        assert_eq!(supporting_candidate(&tall), Some(BlockPos::new(0, 64, 0)));
        assert_eq!(supporting_candidate(&VoxelShape::empty()), None);
    }

    #[test]
    fn grounded_miss_retries_at_pre_movement_footprint_once() {
        let mut ground = GroundState::default();
        let support = BlockPos::new(0, 63, 0);
        let mut queries = Vec::new();
        ground
            .set_with_movement(
                true,
                true,
                bounds(),
                Some(Vec3::new(0.4, -0.1, -0.2)),
                |foot| {
                    queries.push(foot);
                    Ok::<_, ()>(if queries.len() == 1 { None } else { Some(support) })
                },
            )
            .unwrap();
        assert_eq!(queries.len(), 2);
        // Retry footprint is shifted back by the horizontal
        // movement only; Y is untouched.
        let (first, second) = (queries[0].min_position(), queries[1].min_position());
        assert!((second.x - (first.x - 0.4)).abs() < 1.0e-12);
        assert!((second.z - (first.z + 0.2)).abs() < 1.0e-12);
        assert_eq!(second.y, first.y);
        assert_eq!(ground.supporting_block, Some(support));
        assert!(ground.on_ground && ground.horizontal_collision);
        assert!(!ground.on_ground_no_blocks);
    }

    #[test]
    fn repeated_no_blocks_miss_does_not_retry_and_airborne_clears() {
        let mut ground = GroundState {
            on_ground: true,
            horizontal_collision: false,
            on_ground_no_blocks: true,
            supporting_block: Some(BlockPos::new(0, 63, 0)),
        };
        let mut queries = 0;
        ground
            .set_with_movement(true, false, bounds(), Some(Vec3::new(1.0, 0.0, 0.0)), |_| {
                queries += 1;
                Ok::<_, ()>(None)
            })
            .unwrap();
        // Previous step already had no blocks: one query, the
        // empty result replaces the stale support.
        assert_eq!(queries, 1);
        assert_eq!(ground.supporting_block, None);
        assert!(ground.on_ground_no_blocks);

        ground.supporting_block = Some(BlockPos::new(0, 63, 0));
        ground
            .set_with_movement(false, true, bounds(), None, |_| {
                panic!("airborne must not query")
            })
            .unwrap();
        assert_eq!(ground.supporting_block, None);
        assert!(!ground.on_ground_no_blocks);
        assert!(!ground.on_ground && ground.horizontal_collision);
    }

    #[test]
    fn check_support_keeps_record_coherent_with_grounded_flag() {
        // A grounded check on a record last written airborne must
        // not leave support set under a stale `on_ground = false`
        // (the caller mirrors that flag to the Bedrock wire), and
        // an airborne check on a grounded record clears both.
        let support = BlockPos::new(0, 63, 0);
        let mut ground = GroundState::default();
        ground
            .check_support(true, bounds(), None, |_| Ok::<_, ()>(Some(support)))
            .unwrap();
        assert!(ground.on_ground);
        assert_eq!(ground.supporting_block, Some(support));

        ground
            .check_support(false, bounds(), None, |_| {
                panic!("airborne must not query")
            })
            .unwrap();
        assert!(!ground.on_ground);
        assert_eq!(ground.supporting_block, None);
        assert!(!ground.on_ground_no_blocks);
    }

    #[test]
    fn failed_query_preserves_flag_writes_and_old_support() {
        let support = BlockPos::new(0, 63, 0);
        let mut ground = GroundState {
            supporting_block: Some(support),
            ..GroundState::default()
        };
        let result = ground.set_with_movement(true, true, bounds(), None, |_| Err::<_, ()>(()));
        assert_eq!(result, Err(()));
        assert!(ground.on_ground && ground.horizontal_collision);
        assert_eq!(ground.supporting_block, Some(support));
    }

    #[test]
    fn grounded_miss_without_movement_clears_stale_support() {
        // Regression: the miss path used to leave the previous
        // support in place while flagging no-blocks. Native also
        // retries a null movement as Vec3.ZERO, so the unshifted
        // footprint is queried a second time before the empty
        // result stands.
        let mut ground = GroundState {
            on_ground: true,
            on_ground_no_blocks: false,
            supporting_block: Some(BlockPos::new(0, 63, 0)),
            ..GroundState::default()
        };
        let mut queries = Vec::new();
        ground
            .set_with_movement(true, false, bounds(), None, |foot| {
                queries.push(foot);
                // Foot query slab: [minY - 1e-6, minY], full XZ.
                assert_eq!(foot.min_position(), Vec3::new(0.2, 64.0 - 1.0e-6, 0.2));
                assert_eq!(foot.max_position(), Vec3::new(0.8, 64.0, 0.8));
                Ok::<_, ()>(None)
            })
            .unwrap();
        assert_eq!(queries.len(), 2);
        assert_eq!(queries[0].min_position(), queries[1].min_position());
        assert_eq!(queries[0].max_position(), queries[1].max_position());
        assert_eq!(ground.supporting_block, None);
        assert!(ground.on_ground_no_blocks);
    }

    #[test]
    fn selection_drops_nan_or_infinite_distance_candidates() {
        let west = BlockPos::new(-1, 63, 0);
        let east = BlockPos::new(1, 63, 0);
        // NaN entity position: every distance is NaN, which is
        // neither below nor equal to the Double.MAX_VALUE seed,
        // so native selects nothing despite candidates existing.
        let nan = Vec3::new(f64::NAN, 64.0, 0.5);
        assert_eq!(select_supporting_block(nan, [east, west]), None);
        assert_eq!(select_supporting_block(nan, [west, east]), None);
        // Infinite distance likewise never beats the seed.
        let far = Vec3::new(f64::INFINITY, 64.0, 0.5);
        assert_eq!(select_supporting_block(far, [east, east]), None);
        // A finite candidate still wins beside a NaN-distance
        // one only when its own distance is finite: here the
        // entity is finite and both candidates are reachable.
        let entity = Vec3::new(0.5, 64.0, 0.5);
        assert_eq!(
            select_supporting_block(entity, [west, BlockPos::new(0, 63, 0)]),
            Some(BlockPos::new(0, 63, 0))
        );
    }

    #[test]
    fn failed_retry_preserves_old_support_and_no_blocks_flag() {
        let support = BlockPos::new(0, 63, 0);
        let mut ground = GroundState {
            supporting_block: Some(support),
            ..GroundState::default()
        };
        let mut queries = 0;
        let result = ground.set_with_movement(
            true,
            false,
            bounds(),
            Some(Vec3::new(0.4, 0.0, 0.0)),
            |_| {
                queries += 1;
                if queries == 1 { Ok(None) } else { Err(()) }
            },
        );
        assert_eq!(result, Err(()));
        assert_eq!(queries, 2);
        assert_eq!(ground.supporting_block, Some(support));
        assert!(!ground.on_ground_no_blocks);
    }

    #[test]
    fn consecutive_duplicate_candidates_do_not_change_selection() {
        // The live caller feeds one candidate per collision box,
        // so a connected block's post and arms arrive as the
        // same centre cell several times in a row. Skipping
        // those consecutive duplicates must be outcome-identical
        // to evaluating every copy: the tie-break winner, a
        // strictly closer centre, and the NaN/infinite
        // no-selection cases all stand.
        let entity = Vec3::new(0.5, 64.0, 0.5);
        let west = BlockPos::new(-1, 63, 0);
        let east = BlockPos::new(1, 63, 0);
        let under = BlockPos::new(0, 63, 0);
        assert_eq!(
            select_supporting_block(entity, [west, west, west, east, east]),
            Some(east)
        );
        assert_eq!(
            select_supporting_block(entity, [east, east, west, west]),
            Some(east)
        );
        assert_eq!(
            select_supporting_block(entity, [west, under, under, under, east, east]),
            Some(under)
        );
        // A duplicate of the current winner followed by an
        // equidistant larger position still yields to the
        // tie-break, and a later non-consecutive repeat of the
        // loser cannot reclaim the selection.
        assert_eq!(
            select_supporting_block(entity, [west, west, east, west]),
            Some(east)
        );
        // Duplicates at NaN or infinite distance still select
        // nothing, exactly as single copies do.
        let nan = Vec3::new(f64::NAN, 64.0, 0.5);
        assert_eq!(select_supporting_block(nan, [east, east, west, west]), None);
        let far = Vec3::new(f64::INFINITY, 64.0, 0.5);
        assert_eq!(select_supporting_block(far, [east, east]), None);
        // Same X/Y but different Z is not a duplicate: the
        // closer of the two must still be evaluated.
        let north = BlockPos::new(0, 63, -1);
        assert_eq!(
            select_supporting_block(entity, [north, north, under]),
            Some(under)
        );
    }

    #[test]
    fn cached_partial_and_pruning_do_not_change_selection() {
        // The caller's scan feeds consecutive candidates that
        // share X/Y and differ in Z, so the dx/dy partial is
        // cached across them and a partial above the current
        // closest prunes the Z term. Both must stay
        // outcome-identical to the full three-axis distance.
        let entity = Vec3::new(0.5, 64.0, 0.5);
        let under = BlockPos::new(0, 63, 0);
        // One X/Y column, Z varying: the centre cell wins in
        // either scan direction.
        let column = [
            BlockPos::new(0, 63, -1),
            under,
            BlockPos::new(0, 63, 1),
        ];
        assert_eq!(select_supporting_block(entity, column), Some(under));
        assert_eq!(
            select_supporting_block(entity, [column[2], column[1], column[0]]),
            Some(under)
        );
        // A whole column whose partial (4.25) already exceeds
        // the winner's distance (0.25) is pruned candidate by
        // candidate; its larger positions must not win.
        assert_eq!(
            select_supporting_block(
                entity,
                [
                    under,
                    BlockPos::new(2, 63, 0),
                    BlockPos::new(2, 63, 1),
                    BlockPos::new(2, 63, 2),
                ]
            ),
            Some(under)
        );
        // A partial exactly equal to the closest distance is
        // not pruned: with a zero Z term the candidate ties
        // and the larger position takes the tie-break.
        let west = BlockPos::new(-1, 63, 0);
        let east = BlockPos::new(1, 63, 0);
        assert_eq!(select_supporting_block(entity, [west, east]), Some(east));
        // The cached partial must not leak across an X change:
        // reusing the far column's partial would tie the under
        // cell at 4.25 and keep the far (larger) position.
        assert_eq!(
            select_supporting_block(entity, [BlockPos::new(2, 63, 0), under]),
            Some(under)
        );
        // Nor across a Y change at the same X: reusing the
        // high cell's partial would tie at 6.25 and keep it
        // under the Y-first compareTo order.
        assert_eq!(
            select_supporting_block(entity, [BlockPos::new(0, 66, 0), under]),
            Some(under)
        );
        // NaN and infinite partials select nothing, cached or
        // not, exactly as the full distance does.
        let nan = Vec3::new(0.5, f64::NAN, 0.5);
        assert_eq!(
            select_supporting_block(nan, [under, BlockPos::new(0, 63, 1), east]),
            None
        );
        let far = Vec3::new(f64::INFINITY, 64.0, 0.5);
        assert_eq!(
            select_supporting_block(far, [under, BlockPos::new(0, 63, 1)]),
            None
        );
    }

    #[test]
    fn x_step_at_constant_y_reuses_the_dy_square() {
        // When X changes at a constant Y between consecutive
        // candidates, the cached dy square is reused. Each
        // sequence below refreshes that square at a new Y and
        // then steps in X, so a square left stale by the Y
        // change would flip the winner at the X step.
        let entity = Vec3::new(0.5, 64.0, 0.5);
        let west = BlockPos::new(-1, 63, 0);
        let east = BlockPos::new(1, 63, 0);
        let under = BlockPos::new(0, 63, 0);
        // The Y change refreshes the dy square (6.25 -> 0.25)
        // for west; the following X step at fixed Y reuses
        // it, so east ties west at 1.25 and takes the
        // tie-break. A stale 6.25 would leave west selected.
        assert_eq!(
            select_supporting_block(entity, [BlockPos::new(-1, 66, 0), west, east]),
            Some(east)
        );
        // Same chain with an X step at the high Y first, which
        // reuses the 6.25 square there before the Y change
        // refreshes it for west and east's tie.
        assert_eq!(
            select_supporting_block(
                entity,
                [BlockPos::new(-1, 66, 0), BlockPos::new(1, 66, 0), west, east]
            ),
            Some(east)
        );
        // Revisiting an earlier candidate after leaving it
        // still loses to the under cell, whether the return
        // step reuses the dy square (same Y) or refreshes it
        // (Y changed in between).
        assert_eq!(
            select_supporting_block(entity, [east, under, east, under]),
            Some(under)
        );
        assert_eq!(
            select_supporting_block(
                entity,
                [BlockPos::new(0, 66, 0), under, BlockPos::new(0, 66, 0), under]
            ),
            Some(under)
        );
        // A NaN dy square reused across an X step at fixed Y
        // still selects nothing, as the full distance does.
        let nan = Vec3::new(0.5, f64::NAN, 0.5);
        assert_eq!(
            select_supporting_block(nan, [west, east, under]),
            None
        );
    }
}
