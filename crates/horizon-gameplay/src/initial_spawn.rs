//! Geometry used by the initial spawn and player spawn column searches.
//!
//! Bedrock wiring: `World::spawn_point` in `src/server.rs` is the
//! production caller for the initial search -- `fixup_height` picks
//! the feet cell of the initial-spawn column (and nearby fallback
//! columns) from the real assembled chunk, and `full_support` gates
//! the ground block's real collision shape (entire upward face, and
//! no collision protruding into the feet cell above it). `Game::respawn_target`
//! is the production caller for respawn -- `respawn_feet` lifts a
//! bed/anchor/world spawnpoint out of blocks placed over it. The
//! former duplicate top-down ground scans and the duplicate
//! respawn-target selection in those callers are deleted; this
//! module is the single owner of the column geometry. Output
//! effect: the initial result becomes the `Vec3` world spawn
//! `World::spawn_point` returns, and the respawn result feeds
//! both respawn-handshake steps through `Game::respawn_target`,
//! so the ready-to-spawn and final positions agree. All three
//! `pub` items (`full_support`, `fixup_height`, `respawn_feet`)
//! have those production callers; none is unused surface to
//! demote. Not phone-proven; no PASS claim here.
use horizon_core::geometry::{
    Aabb, Axis, COLLISION_EPSILON, Direction, ShapeOp, VoxelShape,
};

/// Allocation-free support decision for coarse multi-box
/// shapes: `Some(supported)` when the boxes decide the
/// protrusion gate and the upward-face coverage (the boxes
/// spanning the sample just below `y = 1`) exactly, `None`
/// when the general face/join path in `full_support` must
/// decide coverage.
///
/// The production caller builds at most five boxes per ground
/// candidate (cauldron; stairs/hopper/anvil/lectern fewer) with
/// coordinates on a 1/16 grid, yet the general path allocated
/// two transient shapes (face slice, AND clip) plus an XOR
/// emptiness walk for every candidate column in the
/// nearby-column search.
/// Answering coverage directly from the box decomposition
/// removes those allocations from the spawn search. Anything
/// the direct answer could disagree with the general path on
/// falls back instead of guessing: more than eight boxes,
/// non-finite coordinates, a box edge within
/// `MARGIN` of the sample plane without clearly spanning or
/// missing it (unless another spanning footprint already
/// covers the whole block, which such a box cannot uncover),
/// or distinct footprint edges within `MARGIN`
/// of each other (the join's epsilon coordinate merging could
/// collapse such a gap). Coarse edges are far above
/// `COLLISION_EPSILON`, so exact coverage and the general
/// path agree on every shape this answers.
///
/// The protrusion gate `full_support` documents is decided
/// in this same pass, from the coordinates already read for
/// coverage, instead of a separate scan re-reading every
/// box first: a protruding box answers `Some(false)`
/// wherever it sits in the decomposition. A box that forces
/// the general path only defers the coverage decision --
/// the scan continues over the remaining boxes so a later
/// protruding box still rejects, and `None` is returned
/// only once every box has cleared the protrusion gate, so
/// the general path needs no protrusion scan of its own.
/// Oversized shapes get that protrusion-only scan and then
/// fall back, exactly as the former separate scan behaved.
fn coarse_support(boxes: &[Aabb]) -> Option<bool> {
    const MARGIN: f64 = 1.0e-4;
    // Collision in the two-cell spawn space above the block
    // top, overlapping the block footprint.
    let protrudes = |min: [f64; 3], max: [f64; 3]| {
        max[1] > 1.0 + COLLISION_EPSILON
            && min[1] < 3.0 - COLLISION_EPSILON
            && min[0] < 1.0 - COLLISION_EPSILON
            && max[0] > COLLISION_EPSILON
            && min[2] < 1.0 - COLLISION_EPSILON
            && max[2] > COLLISION_EPSILON
    };
    // Protrusion-only scans -- oversized shapes here, and
    // the tail of the main pass once a non-finite
    // coordinate has already deferred coverage -- read the
    // y bounds first: most boxes end at or below the block
    // top, so their footprint coordinates are never read.
    // Same gate as `protrudes`; only the read order (and
    // therefore which coordinates a rejected-by-y box
    // pays for) changes.
    let protrudes_box = |part: &Aabb| {
        part.max(Axis::Y) > 1.0 + COLLISION_EPSILON
            && part.min(Axis::Y) < 3.0 - COLLISION_EPSILON
            && part.min(Axis::X) < 1.0 - COLLISION_EPSILON
            && part.max(Axis::X) > COLLISION_EPSILON
            && part.min(Axis::Z) < 1.0 - COLLISION_EPSILON
            && part.max(Axis::Z) > COLLISION_EPSILON
    };
    if boxes.len() > 8 {
        for part in boxes {
            if protrudes_box(part) {
                return Some(false);
            }
        }
        return None;
    }
    // Spanning footprints are not stored during this
    // pass: the shapes the production caller asks about
    // most are decided by the full/empty/area answers
    // below and never read a stored rect, yet storing
    // carried a zero-initialised 8-rect array and a
    // 32-byte store per spanning box on every multi-box
    // candidate. Only the undecided near-cover path
    // further down needs the rects themselves (edge
    // lists, cell walk), and it re-derives them there
    // with this same clip helper, so the two passes
    // cannot disagree on a footprint. This pass only
    // needs the accumulated area below: no spanning
    // footprint leaves it at zero, which the area
    // reject after the loop already decides, so no
    // separate any-rect flag is kept or written per
    // spanning box.
    // `max`/`min`, not `clamp`: both call sites reach here
    // only with finite coordinates (the main pass rejects
    // non-finite boxes into the fallback before clipping,
    // and the re-derivation below runs only after that
    // pass validated every box), so `clamp`'s NaN
    // preservation can never be observed -- while its
    // compiled form pays a compare-and-mask per coordinate
    // on top of the min/max pair this compiles to, for
    // every spanning box of every candidate column.
    let clipped_rect = |min: [f64; 3], max: [f64; 3]| {
        let rect = [
            min[0].max(0.0).min(1.0),
            max[0].max(0.0).min(1.0),
            min[2].max(0.0).min(1.0),
            max[2].max(0.0).min(1.0),
        ];
        (rect[0] < rect[1] && rect[2] < rect[3]).then_some(rect)
    };
    // Total footprint area of the non-full spanning rects,
    // accumulated as each rect is collected below instead of
    // re-walking `rects` in a separate sum pass after the
    // loop: the area-reject shapes the production caller
    // asks about most (stair step, cauldron walls, anvil
    // plate) paid that second pass over rects already in
    // hand. A full rect is excluded -- it returns `true`
    // above the area checks (unless a later box protrudes
    // or is non-finite, which also return before them), so
    // its area is never consulted and the full-top-layer
    // shapes (hopper, lectern) pay no multiply for it. The
    // only waste is a multiply per spanning rect on shapes
    // that later fall back (near-sample edge or non-finite
    // coordinate), which the production caller's 1/16-grid
    // coordinates never trigger.
    let mut area = 0.0;
    // Near-sample edges defer coverage to the general path,
    // but only while coverage is still undecided: a spanning
    // footprint that already covers the whole block (tracked
    // in `full` below) cannot be uncovered by a near-sample
    // box beside it, so that combination no longer pays for
    // the allocating general path. Non-finite coordinates
    // still always defer, full footprint or not, preserving
    // the general path's answer for invalid geometry.
    let mut fallback = false;
    let mut nonfinite = false;
    let mut full = false;
    for part in boxes {
        // Coverage is already deferred by an earlier
        // non-finite coordinate; only a protruding box can
        // still reject outright, so this tail pays the
        // y-first protrusion scan instead of reading every
        // coordinate of every remaining box.
        if nonfinite {
            if protrudes_box(part) {
                return Some(false);
            }
            continue;
        }
        // A box that clearly misses the sample from below
        // (the body pieces under the production caller's
        // top layers), starts at/above the block top while
        // ending no higher than the collision epsilon above
        // it, or starts at/above the head-cell ceiling
        // presents no upward face and cannot protrude into
        // the spawn space, so its footprint cannot affect
        // either answer -- the same principle that already
        // ignores geometry outside the footprint. Decide
        // that from the y bounds alone instead of reading
        // the footprint coordinates: previously a
        // non-finite footprint on such an irrelevant box
        // deferred the whole shape to the allocating
        // general path, whose error answer could reject
        // ground the remaining boxes prove entire. A
        // non-finite y bound still defers below, and
        // spanning, near-sample, and potential-protrusion
        // boxes fall through unchanged.
        let min_y = part.min(Axis::Y);
        let max_y = part.max(Axis::Y);
        // The finite check runs only for skip candidates,
        // so spanning boxes pay just the two comparisons
        // that rule them out.
        if (max_y < 1.0 - MARGIN
            || (min_y >= 1.0
                && (max_y <= 1.0 + COLLISION_EPSILON
                    || min_y >= 3.0 - COLLISION_EPSILON)))
            && min_y.is_finite()
            && max_y.is_finite()
        {
            continue;
        }
        let min = [part.min(Axis::X), min_y, part.min(Axis::Z)];
        let max = [part.max(Axis::X), max_y, part.max(Axis::Z)];
        // Protrusion rejects outright, before any fallback
        // this or an earlier box triggered: the former
        // separate scan also ran ahead of every coverage
        // fallback, so a non-finite or near-sample box must
        // not shield a protruding one behind it.
        if protrudes(min, max) {
            return Some(false);
        }
        if full {
            // Coverage is decided; remaining boxes only need
            // the protrusion gate above and this non-finite
            // check, not the span test or footprint clipping.
            if min.iter().chain(&max).any(|v| !v.is_finite()) {
                nonfinite = true;
            }
            continue;
        }
        // Only non-finite coordinates fall back. Finite
        // coordinates far outside the block decide exactly
        // here: the footprint is clipped to the block below,
        // the span test only compares against the sample
        // plane, and no arithmetic runs on the raw values,
        // so magnitude cannot overflow or blur an edge --
        // the near-edge and area guards below operate on
        // the clipped rects. The former `[-4, 4]` range
        // check sent a tall column rising from below the
        // block or a distant side box to the allocating
        // general path (and its answer then depended on
        // that path not erroring on unrelated geometry),
        // while the lone-box path in `full_support` already
        // accepted the same geometry at any magnitude.
        // Dropping it also removes two range comparisons
        // per coordinate from every candidate column.
        if min.iter().chain(&max).any(|v| !v.is_finite()) {
            nonfinite = true;
            continue;
        }
        // Clearly missing the sample just below y = 1
        // (below it, or starting at/above the block top
        // like a post in the adjacent column) is tested
        // first: the below-top body pieces in the
        // production caller's shapes exit on the first
        // comparison, instead of paying the span test's
        // comparisons ahead of the miss test. A box that
        // neither misses nor clearly spans the sample
        // has an edge near it and defers coverage to
        // the general path. Same three outcomes as
        // computing both booleans up front.
        if max[1] < 1.0 - MARGIN || min[1] >= 1.0 {
            continue;
        }
        if !(min[1] < 1.0 - MARGIN && max[1] >= 1.0) {
            fallback = true;
            continue;
        }
        let Some(rect) = clipped_rect(min, max) else {
            continue;
        };
        // Clipping bounds the rect to the unit square, so
        // exact equality is the whole-block footprint.
        full = rect == [0.0, 1.0, 0.0, 1.0];
        if !full {
            area += (rect[1] - rect[0]) * (rect[3] - rect[2]);
        }
    }
    if nonfinite {
        return None;
    }
    if full {
        return Some(true);
    }
    if fallback {
        return None;
    }
    // Clearly insufficient total footprint area cannot cover
    // the unit face, so decide it before building the edge
    // lists. This also decides the empty case: no spanning
    // footprint at all (brewing stand, grindstone) leaves
    // `area` at zero, and reaching here means no full
    // footprint returned `true` above and no near-sample
    // edge deferred above, so the former separate
    // any-rect check could only repeat this answer. The
    // edge lists' dedup scans, sorts, and the proximity
    // scan below are likewise skipped: the production
    // caller's stair
    // step (area 0.5), cauldron walls (0.4375), and anvil
    // plate (0.75) all took that path only for the area
    // check further down to reject them. The 0.01 deficit
    // threshold keeps this exact: every box has already
    // been validated above (non-finite coordinates
    // and near-sample edges still fall back), and the only
    // way the general path could cover a face the exact
    // footprints miss is its epsilon coordinate merging
    // collapsing a gap -- even expanding every edge of all
    // eight rects by the full `MARGIN` (1000x that epsilon)
    // grows the total area by at most about 0.0032, still
    // below the 0.01 deficit, so a covered face (union
    // area 1, at most the expanded sum) is impossible
    // here. The former 0.1 deficit sent every near-cover
    // reject in [0.9, 0.99) -- a 15/16-wide top plate, a
    // pair with a real gap -- through the edge lists and
    // sorts only for the area check further down to
    // reject it. Shapes at or above 0.99 keep the
    // edge-proximity fallback below, so a hair
    // gap/overlap still reaches the general path.
    if area < 0.99 {
        return Some(false);
    }
    // Only now -- undecided near-cover shapes, the cold
    // path -- are the spanning footprints materialised,
    // by re-running the same span test and clip helper
    // over the boxes. Reaching here means the first
    // pass found every coordinate finite, no
    // near-sample fallback, and no full footprint, so
    // this reproduces exactly the rects that pass
    // counted, in the same order, duplicates included;
    // pieces that miss the sample plane are skipped
    // again. At most eight boxes reach here, so the
    // rect array cannot overflow. The y bounds are read
    // first, as in the main pass: a below-top body piece,
    // an above-top side piece, or a ceiling interleaved
    // between the spanning pieces is skipped from its y
    // bounds alone instead of paying for footprint reads
    // the span test then discards.
    let mut rects = [[0.0; 4]; 8];
    let mut rect_count = 0;
    for part in boxes {
        let min_y = part.min(Axis::Y);
        let max_y = part.max(Axis::Y);
        if min_y < 1.0 - MARGIN && max_y >= 1.0 {
            let min = [part.min(Axis::X), min_y, part.min(Axis::Z)];
            let max = [part.max(Axis::X), max_y, part.max(Axis::Z)];
            if let Some(rect) = clipped_rect(min, max) {
                rects[rect_count] = rect;
                rect_count += 1;
            }
        }
    }
    // Only undecided shapes pay for the edge lists. Exact
    // duplicate edges are dropped while building them: coarse
    // pieces on a 1/16 grid share edges (the two halves of a
    // stepped top both carry x = 0.5, every piece carries the
    // block edges), and duplicates otherwise inflate both
    // sorts and the cell walk with zero-width windows that
    // can never decide coverage. Only exact duplicates go --
    // distinct edges within `MARGIN` of each other stay, so
    // the fallback below still sees them.
    let mut xs = [0.0; 18];
    xs[1] = 1.0;
    let mut x_count = 2;
    let mut zs = [0.0; 18];
    zs[1] = 1.0;
    let mut z_count = 2;
    let push_edge = |edges: &mut [f64; 18], count: &mut usize, edge: f64| {
        if !edges[..*count].contains(&edge) {
            edges[*count] = edge;
            *count += 1;
        }
    };
    for rect in &rects[..rect_count] {
        push_edge(&mut xs, &mut x_count, rect[0]);
        push_edge(&mut xs, &mut x_count, rect[1]);
        push_edge(&mut zs, &mut z_count, rect[2]);
        push_edge(&mut zs, &mut z_count, rect[3]);
    }
    // Edges are finite (validated and clipped above) and
    // distinct (exact duplicates removed when building), so
    // an unstable total-order sort is exact and every window
    // below has positive width. Sorting first -- the cell
    // walk below needs the edges sorted anyway -- turns the
    // near-edge fallback scan from a pairwise quadratic
    // pass over each axis into a linear adjacent-window
    // pass: two distinct edges within `MARGIN` of each
    // other always have a neighbouring pair in sorted
    // order at most that far apart, so checking neighbours
    // decides the same fallback the pairwise scan did.
    xs[..x_count].sort_unstable_by(f64::total_cmp);
    zs[..z_count].sort_unstable_by(f64::total_cmp);
    for edges in [&xs[..x_count], &zs[..z_count]] {
        if edges.windows(2).any(|pair| pair[1] - pair[0] <= MARGIN) {
            return None;
        }
    }
    // Near-cover insufficient area (0.99 to 1) cannot cover
    // the unit face either: the union's area is at most
    // the sum computed above, overlaps only inflate it.
    // This check runs after the edge-proximity fallback
    // above, so a near-epsilon gap the general path's
    // coordinate merging could close still falls back
    // instead of being decided here; in the remaining
    // exact regime a covered face has area sum at least
    // 1, and the 1e-9 slack is far above the f64 rounding
    // of at most eight unit-square areas.
    if area < 1.0 - 1.0e-9 {
        return Some(false);
    }
    // Every elementary cell between neighbouring edges must be
    // covered by some spanning footprint.
    for x in xs[..x_count].windows(2) {
        for z in zs[..z_count].windows(2) {
            let covered = rects[..rect_count].iter().any(|rect| {
                rect[0] <= x[0]
                    && rect[1] >= x[1]
                    && rect[2] <= z[0]
                    && rect[3] >= z[1]
            });
            if !covered {
                return Some(false);
            }
        }
    }
    Some(true)
}

/// Spawn ground requires the entire upward face, not just a
/// nonempty shape -- and no part of the ground block's collision
/// may protrude above the block top into the feet cell. The
/// production caller's clear check reads only the block *names*
/// in the feet/head cells, so a protrusion belonging to the
/// ground block itself (the 1.5-tall fence/wall/gate family in
/// the caller's collision table proves such shapes are real)
/// is invisible to it: a shape presenting a full upward face
/// at y = 1 while also occupying part of the cell above (a
/// taller full-footprint box, or a full top layer with a post
/// on it) would otherwise be accepted as spawn ground and the
/// player would spawn intersecting that collision. Pure
/// `isFaceFull(shape, UP)` answers true for those shapes; spawn
/// support is the stricter question this module owns. The
/// disqualifying range is the two-cell spawn space the caller
/// clears, feet and head (`y` in `[1, 3)`): a disjoint part
/// wholly at or above `y = 3` is a ceiling over that space,
/// not an intersection with it, so it must not reject ground
/// whose upward face is entire.
#[must_use]
pub fn full_support(shape: &VoxelShape) -> bool {
    let boxes = shape.boxes();
    // Empty and lone-box shapes -- the full-cube ground
    // candidate the nearby-column search asks about most --
    // are decided here in one read of the coordinates. The
    // former separate protrusion scan re-read every box
    // ahead of both this path and the coarse multi-box
    // pass; the lone-box answer below folds that gate in,
    // and `coarse_support` folds it into its own pass.
    match boxes {
        [] => return false,
        [sole] => {
            // Answer a lone box directly instead of asking
            // `face_shape`: its single-box path only handles
            // cube-like footprints and errors
            // (debug-asserts) on the rest, which the
            // production caller reaches whenever the ground
            // candidate is a fence/wall. The question is
            // coverage, not an exactly block-sized
            // footprint: a box wider than the
            // block covers the entire upward face just as
            // the multi-box top layer with side geometry
            // below does, and requiring exactness made the
            // answer depend on how the same geometry
            // happened to be decomposed (one wide box
            // rejected, the equivalent top slab plus side
            // box accepted). The box must also span the
            // sample just below y = 1: a bottom slab (top
            // below the sample) or a layer floating at/above
            // it presents no face there.
            //
            // Inspect the sole box itself, not the shape
            // bounds: a complex shape's discrete bounds are
            // metadata that can retain a wider range than
            // its one occupied box, which would falsely
            // reject a box presenting the full face. For a
            // box covering the footprint and spanning the
            // sample, the protrusion gate's footprint
            // overlap and `min_y < 3 - epsilon` terms hold
            // automatically, so the gate reduces to the
            // `max_y <= 1 + epsilon` bound below; a box
            // failing coverage or the sample is rejected
            // either way, protruding or not.
            //
            // Y bounds first: fence/wall posts (top above
            // the block) and bottom slabs (top below the
            // sample) are common candidates and fail here
            // without reading the footprint coordinates at
            // all; the full-cube candidate passes the same
            // six reads as before. Same conjunction, only
            // the read order changes.
            let max_y = sole.max(Axis::Y);
            return max_y <= 1.0 + COLLISION_EPSILON
                && max_y >= 1.0 - COLLISION_EPSILON
                && sole.min(Axis::Y) < 1.0 - COLLISION_EPSILON
                && sole.min(Axis::X) <= COLLISION_EPSILON
                && sole.max(Axis::X) >= 1.0 - COLLISION_EPSILON
                && sole.min(Axis::Z) <= COLLISION_EPSILON
                && sole.max(Axis::Z) >= 1.0 - COLLISION_EPSILON;
        }
        _ => {}
    }
    // Coarse multi-box shapes are answered from the
    // decomposition directly, protrusion gate included;
    // only near-epsilon or oversized shapes pay for the
    // general face computation below, and they reach it
    // only after every box cleared that gate.
    if let Some(supported) = coarse_support(boxes) {
        return supported;
    }
    // Transient: the production caller builds a fresh shape per
    // candidate column and drops it, so caching the face on it
    // (plain `face_shape`) only allocates a face cache nobody reads.
    // Clip the face to the block footprint before comparing: the
    // face slice retains coordinates of geometry outside the
    // footprint (a side box below the top, or a post in the
    // adjacent column above it), so an unclipped XOR against the
    // unit block rejected ground whose upward face over the
    // footprint is entire -- even though the protrusion gate
    // deliberately only cares about overlap with the
    // footprint. Extra geometry outside the column neither
    // removes support nor intersects the feet cell.
    shape.face_shape_transient(Direction::Up).is_ok_and(|face| {
        let block = VoxelShape::block();
        face.join(&block, ShapeOp::AND).is_ok_and(|clipped| {
            block
                .join_is_not_empty(&clipped, ShapeOp::XOR)
                .is_ok_and(|differs| !differs)
        })
    })
}

/// Shared rise half of the spawn-column searches: clamp the start
/// into `[bottom, top)`, then rise to the first fitting cell or the
/// cap cell (`top - 1`), whichever comes first. Callers handle the
/// empty/inverted level (`top <= bottom`) before calling, so
/// `top - 1` and every step stay inside `i32` range at the extremes.
///
/// Clamping first matters: without it a start below `bottom` rose
/// through (and queried) sub-level positions, and a start at/above
/// `top` was queried above the level, risking an out-of-bounds
/// access in a caller's chunk-backed `fits`. Bound checks precede
/// `fits` queries, so the callback is never asked about a column
/// position outside `[bottom, top)`.
///
/// Returns the cell, whether the rise actually moved up from the
/// clamped start, and whether the returned cell is already proven
/// fitting. The proof matters: the production `fits` is a live
/// chunk lookup, so re-asking about a proven cell both wastes
/// that lookup and can flip the decision if the world is edited
/// between the two queries (a clear bed point spuriously falling
/// back to world spawn, or a descent into the cell the rise just
/// proved obstructed). Only the cap cell `top - 1` can come back
/// unproven, because the loop bound stops before querying it.
fn rise_to_fitting<F>(
    pos: [i32; 3],
    bottom: i32,
    top: i32,
    fits: &mut F,
) -> ([i32; 3], bool, bool)
where
    F: FnMut([i32; 3]) -> bool,
{
    let [x, mut y, z] = pos;
    y = y.clamp(bottom, top - 1);
    let start = y;
    while y < top - 1 {
        if fits([x, y, z]) {
            return ([x, y, z], y > start, true);
        }
        y += 1;
    }
    ([x, y, z], y > start, false)
}

/// `PlayerSpawnFinder.fixupSpawnHeight`: rise out of obstructions, then
/// descend to the first supporting block within the level.
#[must_use]
pub fn fixup_height(
    pos: [i32; 3],
    bottom: i32,
    top: i32,
    mut fits: impl FnMut([i32; 3]) -> bool,
) -> [i32; 3] {
    let [x, _, z] = pos;
    // An empty/inverted level has no column to search: anchor at `bottom`
    // without querying `fits` at all.
    if top <= bottom {
        return [x, bottom, z];
    }
    let ([x, mut y, z], rose, proven) =
        rise_to_fitting(pos, bottom, top, &mut fits);
    // Horizon `fixupSpawnHeight` rises to the level cap when the column
    // stays obstructed and its descent then stops immediately (the cell
    // below the cap is obstructed too); it never drops back into a
    // fitting pocket underneath the obstruction it just rose through.
    // Bedrock harmonization caps feet at `top - 1` instead of `top`, so
    // an obstructed cap cell returns as-is: the caller rejects that
    // column / spawns above the obstruction rather than under a canopy
    // or roof. Only a fitting cap cell may descend.
    if !proven && !fits([x, y, z]) {
        return [x, y, z];
    }
    // A rise that moved up stopped on the first fitting cell, so
    // the cell below it is the obstruction it just rose through:
    // descent would stop immediately. Returning here instead of
    // re-querying that proven-obstructed cell keeps the decision
    // on the rise's own snapshot of the column.
    if rose {
        return [x, y, z];
    }
    // Descend while the position below also fits, stopping on the first
    // fitting position above a non-fitting (supporting/obstructing) one.
    // Checking below instead of stepping under `y` and adding one back
    // fixes the bottom off-by-one: a column that fits all the way down
    // now lands on `bottom` itself, matching a start on `bottom`,
    // instead of `bottom + 1`; a non-fitting block at `bottom` still
    // spawns at `bottom + 1`, on top of it.
    while y > bottom && fits([x, y - 1, z]) {
        y -= 1;
    }
    [x, y, z]
}

/// Feet cell for a fixed respawn point (bed/anchor/world spawn):
/// the rise half of `fixup_height`, without its descent.
///
/// A clear spawnpoint is returned unchanged -- the exact point the
/// player set is preserved, including a point with air below it
/// (bed removed, `/spawnpoint` in the sky): descending to the
/// ground would silently move a respawn the player chose, and
/// vanilla's obstructed/missing-bed fallback is a caller decision,
/// not a column search. An obstructed spawnpoint (blocks placed
/// over the bed, terrain edited over world spawn) rises to the
/// first fitting cell above the obstruction, so respawn never
/// lands inside a solid block (BH136 respawn-sticking). `None`
/// when the column stays obstructed to the level cap, or the
/// level is empty: the caller falls back (bed/anchor -> world
/// spawn, world spawn -> the exact point as last resort).
///
/// Unlike `fixup_height` (a search, whose start clamps into
/// the level), a fixed respawn point outside `[bottom, top)`
/// is preserved exactly and `fits` is never queried outside
/// the level: the bounds are the dimension's build limits,
/// so no block can obstruct a point above the cap or below
/// the floor. Clamping such a point into the level was a
/// real defect: a bed/anchor on the top build layer sets a
/// feet point at `top` itself, which clamped back onto the
/// solid bed/anchor cell, read as obstructed-to-cap, and
/// fell back to world spawn; a `/spawnpoint` above the cap
/// was likewise dragged down to `top - 1` and dropped from
/// there instead of respawning at the point set.
pub fn respawn_feet(
    pos: [i32; 3],
    bottom: i32,
    top: i32,
    mut fits: impl FnMut([i32; 3]) -> bool,
) -> Option<[i32; 3]> {
    if top <= bottom {
        return None;
    }
    if pos[1] < bottom || pos[1] >= top {
        return Some(pos);
    }
    let (cell, _rose, proven) =
        rise_to_fitting(pos, bottom, top, &mut fits);
    // A proven cell is not re-queried: the rise already found it
    // clear, and a second live lookup could only flip a clear
    // bed/anchor point into the world-spawn fallback. Only the
    // unproven cap cell needs its one query.
    (proven || fits(cell)).then_some(cell)
}

#[cfg(test)]
mod tests {
    use super::{coarse_support, fixup_height, full_support, respawn_feet};
    use horizon_core::geometry::{Aabb, Vec3, VoxelShape};

    fn boxed(min: [f64; 3], max: [f64; 3]) -> VoxelShape {
        VoxelShape::from_box(Aabb::new(
            Vec3::new(min[0], min[1], min[2]),
            Vec3::new(max[0], max[1], max[2]),
        ))
        .expect("valid test box")
    }

    fn grid(coords: [Vec<f64>; 3], occupied: &[bool]) -> VoxelShape {
        VoxelShape::from_grid(coords, occupied).expect("valid test grid")
    }

    #[test]
    fn full_support_requires_entire_upward_face_at_block_top() {
        // Full cube: upward face is the whole block face.
        assert!(full_support(&VoxelShape::block()));
        // Empty shape supports nothing.
        assert!(!full_support(&VoxelShape::empty()));
        // Top slab (y in [0.5, 1], full x/z): its top is flush with the
        // block top and covers it entirely.
        assert!(full_support(&grid(
            [vec![0.0, 1.0], vec![0.5, 1.0], vec![0.0, 1.0]],
            &[true],
        )));
        // Bottom slab (y in [0, 0.5]): full x/z footprint, but nothing at
        // the block top, so the upward face is empty — not full support
        // (vanilla `isFaceFull(shape, UP)` samples just below y = 1).
        assert!(!full_support(&grid(
            [vec![0.0, 1.0], vec![0.0, 0.5], vec![0.0, 1.0]],
            &[true],
        )));
        // Half-width column reaching the top: nonempty upward face, but
        // only half of it — the XOR against a full block must catch it.
        assert!(!full_support(&grid(
            [vec![0.0, 0.5], vec![0.0, 1.0], vec![0.0, 1.0]],
            &[true],
        )));
        // Three of four top quadrants occupied: still not the entire face.
        assert!(!full_support(
            &VoxelShape::from_cube([2, 1, 2], &[true, true, true, false])
                .expect("valid test cube"),
        ));
        // Full top layer over a hollow bottom half: the upward face is
        // entire even though the shape is not a full cube.
        assert!(full_support(
            &VoxelShape::from_cube([1, 2, 1], &[false, true]).expect("valid test cube"),
        ));
        // Fence/wall post (partial footprint, 1.5 tall) as the caller
        // builds it from `block_collision_boxes`: not full support, and
        // must not reach `face_shape`'s single-box path, which errors
        // (debug-asserts) on a non-cube-like footprint.
        assert!(!full_support(&boxed(
            [0.375, 0.0, 0.375],
            [0.625, 1.5, 0.625],
        )));
        // Taller than the block but full footprint: the face sampled
        // just below y = 1 is entire, yet the box protrudes 0.5
        // into the feet cell, where the caller's name-only clear
        // check cannot see it -- not spawn ground.
        assert!(!full_support(&boxed([0.0, 0.0, 0.0], [1.0, 1.5, 1.0])));
        // Full-width but offset footprint: half the face is
        // uncovered, so it is not full support.
        assert!(!full_support(&boxed([-0.5, 0.0, 0.0], [0.5, 1.5, 1.0])));
        // Wider than the block: the box covers the entire upward
        // face, so it counts -- the same answer the multi-box
        // top-layer-plus-side-geometry shapes below get, instead
        // of depending on the decomposition. Both the full-height
        // box and the wide top slab (whose non-cube-like footprint
        // `face_shape`'s single-box path cannot answer) count,
        // while a wide bottom slab still presents nothing at the
        // block top.
        assert!(full_support(&boxed([-0.5, 0.0, 0.0], [1.5, 1.0, 1.0])));
        assert!(full_support(&boxed(
            [-0.5, 0.5, -0.5],
            [1.5, 1.0, 1.5],
        )));
        assert!(!full_support(&boxed(
            [-0.5, 0.0, -0.5],
            [1.5, 0.5, 1.5],
        )));
        // The production caller builds shapes with `from_box` + OR-fold
        // (not grids): a boxed bottom slab must not count, a boxed top
        // slab must, and two boxed half-width top pieces whose union
        // covers the face must count together.
        assert!(!full_support(&boxed([0.0, 0.0, 0.0], [1.0, 0.5, 1.0])));
        assert!(full_support(&boxed([0.0, 0.5, 0.0], [1.0, 1.0, 1.0])));
        let halves = boxed([0.0, 0.5, 0.0], [0.5, 1.0, 1.0])
            .join(
                &boxed([0.5, 0.5, 0.0], [1.0, 1.0, 1.0]),
                horizon_core::geometry::ShapeOp::OR,
            )
            .expect("valid test join");
        assert!(full_support(&halves));
        // Caller-realistic multi-box shapes, built the same
        // `from_box` + OR-fold way: a stair (full base, half
        // top step) and a fence post with an arm (both taller
        // than the block) present only a partial upward face.
        let or_fold = |boxes: &[([f64; 3], [f64; 3])]| {
            boxes.iter().fold(VoxelShape::empty(), |acc, (min, max)| {
                acc.join(
                    &boxed(*min, *max),
                    horizon_core::geometry::ShapeOp::OR,
                )
                .expect("valid test join")
            })
        };
        assert!(!full_support(&or_fold(&[
            ([0.0, 0.0, 0.0], [1.0, 0.5, 1.0]),
            ([0.0, 0.5, 0.5], [1.0, 1.0, 1.0]),
        ])));
        assert!(!full_support(&or_fold(&[
            ([0.375, 0.0, 0.375], [0.625, 1.5, 0.625]),
            ([0.0, 0.75, 0.4375], [0.375, 1.5, 0.5625]),
        ])));
        // Full top layer with a post standing on it: the upward
        // face at y = 1 is entire, but the post occupies the
        // feet cell -- rejected for the protrusion, not the face.
        assert!(!full_support(&or_fold(&[
            ([0.0, 0.5, 0.0], [1.0, 1.0, 1.0]),
            ([0.375, 1.0, 0.375], [0.625, 1.5, 0.625]),
        ])));
        // Extra geometry outside the block footprint does not
        // remove support: a side box below the top, or a post
        // in the adjacent column above it, leaves the upward
        // face over the footprint entire and does not intersect
        // the feet cell. The unclipped face slice retains the
        // outside coordinates, so this used to be rejected by
        // the XOR against the unit block.
        assert!(full_support(&or_fold(&[
            ([0.0, 0.5, 0.0], [1.0, 1.0, 1.0]),
            ([1.0, 0.0, 0.0], [2.0, 0.5, 1.0]),
        ])));
        assert!(full_support(&or_fold(&[
            ([0.0, 0.5, 0.0], [1.0, 1.0, 1.0]),
            ([1.0, 1.0, 0.0], [2.0, 2.0, 1.0]),
        ])));
        // A disjoint part over the footprint inside the head
        // cell (y in [2, 3)), or crossing into it from above,
        // still rejects: the caller's name-only clear check
        // cannot see geometry belonging to the ground block
        // there either. A part wholly at/above y = 3 is a
        // ceiling over the two-cell spawn space and does not
        // intersect it, so the entire upward face counts.
        assert!(!full_support(&or_fold(&[
            ([0.0, 0.5, 0.0], [1.0, 1.0, 1.0]),
            ([0.375, 2.0, 0.375], [0.625, 2.5, 0.625]),
        ])));
        assert!(!full_support(&or_fold(&[
            ([0.0, 0.5, 0.0], [1.0, 1.0, 1.0]),
            ([0.375, 2.5, 0.375], [0.625, 3.5, 0.625]),
        ])));
        assert!(full_support(&or_fold(&[
            ([0.0, 0.5, 0.0], [1.0, 1.0, 1.0]),
            ([0.375, 3.0, 0.375], [0.625, 4.0, 0.625]),
        ])));
        // Caller-realistic coarse multi-box shapes, answered
        // by the allocation-free coverage path: a hopper and
        // a lectern present an entire upward face over a
        // narrower body, a cauldron's walls and an anvil's
        // top plate do not, and overlapping top pieces cover
        // jointly while a missing corner does not.
        assert!(full_support(&or_fold(&[
            ([0.0, 0.625, 0.0], [1.0, 1.0, 1.0]),
            ([0.25, 0.0, 0.25], [0.75, 0.625, 0.75]),
        ])));
        assert!(full_support(&or_fold(&[
            ([0.0, 0.0, 0.0], [1.0, 0.125, 1.0]),
            ([0.25, 0.125, 0.25], [0.75, 0.875, 0.75]),
            ([0.0, 0.875, 0.0], [1.0, 1.0, 1.0]),
        ])));
        assert!(!full_support(&or_fold(&[
            ([0.0, 0.0, 0.0], [1.0, 0.3125, 1.0]),
            ([0.0, 0.3125, 0.0], [0.125, 1.0, 1.0]),
            ([0.875, 0.3125, 0.0], [1.0, 1.0, 1.0]),
            ([0.125, 0.3125, 0.0], [0.875, 1.0, 0.125]),
            ([0.125, 0.3125, 0.875], [0.875, 1.0, 1.0]),
        ])));
        assert!(!full_support(&or_fold(&[
            ([0.125, 0.0, 0.125], [0.875, 0.25, 0.875]),
            ([0.1875, 0.25, 0.1875], [0.8125, 0.625, 0.8125]),
            ([0.0, 0.625, 0.125], [1.0, 1.0, 0.875]),
        ])));
        assert!(full_support(&or_fold(&[
            ([0.0, 0.5, 0.0], [0.75, 1.0, 1.0]),
            ([0.25, 0.5, 0.0], [1.0, 1.0, 1.0]),
            ([0.375, 0.0, 0.375], [0.625, 0.5, 0.625]),
        ])));
        assert!(!full_support(&or_fold(&[
            ([0.0, 0.5, 0.0], [1.0, 1.0, 0.75]),
            ([0.0, 0.5, 0.75], [0.75, 1.0, 1.0]),
            ([0.375, 0.0, 0.375], [0.625, 0.5, 0.625]),
        ])));
        // Decided-case shortcuts in the coarse coverage path
        // must not change answers: a full top layer still
        // counts when a spanning sliver beside it carries an
        // edge within the coarse margin of the block edge
        // (that edge used to force the general path, which
        // also answers true), overlapping top pieces whose
        // total footprint area is below the unit face do not
        // count even though they overlap, and stacked pieces
        // that never reach the sample plane present no
        // upward face at all.
        assert!(full_support(&or_fold(&[
            ([0.0, 0.5, 0.0], [1.0, 1.0, 1.0]),
            ([0.0, 0.5, 0.0], [0.00005, 1.0, 1.0]),
        ])));
        assert!(!full_support(&or_fold(&[
            ([0.0, 0.5, 0.0], [0.75, 1.0, 1.0]),
            ([0.25, 0.5, 0.0], [0.5, 1.0, 0.5]),
        ])));
        assert!(!full_support(&or_fold(&[
            ([0.0, 0.0, 0.0], [1.0, 0.5, 1.0]),
            ([0.25, 0.5, 0.25], [0.75, 0.875, 0.75]),
        ])));
        // A near-sample edge beside a full top layer no
        // longer forces the general path: the spanning
        // footprint already covers the whole face and the
        // disjoint side box (top a hair below y = 1) cannot
        // uncover it, in either box order.
        // Without the full layer the same near-sample
        // geometry still defers to the general path, whose
        // answers match the lone-box ones: a top a hair
        // below the sample presents no face, and a thin
        // layer spanning the sample presents the whole face.
        assert!(full_support(&or_fold(&[
            ([0.0, 0.5, 0.0], [1.0, 1.0, 1.0]),
            ([2.0, 0.5, 2.0], [2.5, 0.99995, 3.0]),
        ])));
        assert!(full_support(&or_fold(&[
            ([2.0, 0.5, 2.0], [2.5, 0.99995, 3.0]),
            ([0.0, 0.5, 0.0], [1.0, 1.0, 1.0]),
        ])));
        assert!(!full_support(&or_fold(&[
            ([0.0, 0.5, 0.0], [1.0, 0.99995, 1.0]),
            ([1.0, 0.0, 0.0], [2.0, 0.5, 1.0]),
        ])));
        assert!(full_support(&or_fold(&[
            ([0.0, 0.99995, 0.0], [1.0, 1.0, 1.0]),
            ([1.0, 0.0, 0.0], [2.0, 0.5, 1.0]),
        ])));
        // The early clearly-insufficient-area shortcut must
        // not change answers: a spanning piece whose edge
        // sits within the coarse margin of the block edge
        // but whose footprint area is far below the unit
        // face still does not count (it used to reach the
        // general path through the edge-proximity fallback,
        // which also answers false), while a near-cover
        // pair above the early threshold with a real gap
        // between the pieces still does not count either.
        assert!(!full_support(&or_fold(&[
            ([0.00005, 0.5, 0.0], [0.5, 1.0, 1.0]),
            ([0.375, 0.0, 0.375], [0.625, 0.5, 0.625]),
        ])));
        assert!(!full_support(&or_fold(&[
            ([0.0, 0.5, 0.0], [0.5, 1.0, 1.0]),
            ([0.505, 0.5, 0.0], [1.0, 1.0, 1.0]),
        ])));
        // Stepped halves at different heights whose footprints
        // jointly cover the face count together (the shared
        // x = 0.5 edge is an exact duplicate in the coarse
        // edge lists). A hair of overlap past that edge still
        // counts -- distinct near edges are not collapsed --
        // while a hair of gap does not, and neither does a
        // stepped pair with a missing corner.
        assert!(full_support(&or_fold(&[
            ([0.0, 0.0, 0.0], [0.5, 1.0, 1.0]),
            ([0.5, 0.5, 0.0], [1.0, 1.0, 1.0]),
        ])));
        assert!(full_support(&or_fold(&[
            ([0.0, 0.0, 0.0], [0.50005, 1.0, 1.0]),
            ([0.5, 0.5, 0.0], [1.0, 1.0, 1.0]),
        ])));
        assert!(!full_support(&or_fold(&[
            ([0.0, 0.0, 0.0], [0.5, 1.0, 1.0]),
            ([0.50005, 0.5, 0.0], [1.0, 1.0, 1.0]),
        ])));
        assert!(!full_support(&or_fold(&[
            ([0.0, 0.0, 0.0], [0.5, 1.0, 1.0]),
            ([0.5, 0.5, 0.0], [1.0, 1.0, 0.75]),
        ])));
        // Three stepped pieces at different heights whose
        // footprints jointly cover the face count together:
        // the coarse pass sorts the footprint edges before
        // its near-edge fallback scan and checks only
        // neighbouring edges, so distinct edges far apart
        // (0, 0.25, 0.75, 1) must not fall back or reject.
        // Shifting the middle piece a hair right opens a
        // hair gap the sorted neighbours still catch (the
        // general path then answers false), and a hair left
        // overlaps its neighbour and still counts.
        assert!(full_support(&or_fold(&[
            ([0.0, 0.0, 0.0], [0.25, 1.0, 1.0]),
            ([0.25, 0.5, 0.0], [0.75, 1.0, 1.0]),
            ([0.75, 0.25, 0.0], [1.0, 1.0, 1.0]),
        ])));
        assert!(!full_support(&or_fold(&[
            ([0.0, 0.0, 0.0], [0.25, 1.0, 1.0]),
            ([0.25005, 0.5, 0.0], [0.75, 1.0, 1.0]),
            ([0.75, 0.25, 0.0], [1.0, 1.0, 1.0]),
        ])));
        assert!(full_support(&or_fold(&[
            ([0.0, 0.0, 0.0], [0.25, 1.0, 1.0]),
            ([0.24995, 0.5, 0.0], [0.75, 1.0, 1.0]),
            ([0.75, 0.25, 0.0], [1.0, 1.0, 1.0]),
        ])));
        // The lone-box path folds the protrusion gate into
        // its `max_y` bound: a full-footprint box ending a
        // hair above the block top (within the collision
        // epsilon) still counts, one ending clearly above
        // it protrudes into the feet cell and does not, and
        // full-footprint boxes floating at/above the top --
        // including a ceiling over the spawn space, which
        // the gate alone would pass -- present no upward
        // face at the sample and do not count.
        assert!(full_support(&boxed(
            [0.0, 0.0, 0.0],
            [1.0, 1.00000005, 1.0],
        )));
        assert!(!full_support(&boxed(
            [0.0, 0.0, 0.0],
            [1.0, 1.000001, 1.0],
        )));
        assert!(!full_support(&boxed([0.0, 1.0, 0.0], [1.0, 2.0, 1.0])));
        assert!(!full_support(&boxed([0.0, 3.0, 0.0], [1.0, 4.0, 1.0])));
        // A protruding box behind a fallback-triggering box
        // still rejects: the coarse pass defers its coverage
        // decision on a near-sample top (within the coarse
        // margin below y = 1), but keeps scanning, so the
        // post standing in the feet cell is not shielded
        // into the general path, whose face answer alone
        // would accept the ground. A far-out side box no
        // longer triggers that fallback at all (below), and
        // the post behind it still rejects.
        assert!(!full_support(&or_fold(&[
            ([0.0, 0.5, 0.0], [1.0, 0.99995, 1.0]),
            ([0.375, 1.0, 0.375], [0.625, 1.5, 0.625]),
        ])));
        assert!(!full_support(&or_fold(&[
            ([-4.5, 0.0, 0.0], [4.5, 0.5, 1.0]),
            ([0.0, 0.5, 0.0], [1.0, 1.0, 1.0]),
            ([0.375, 1.0, 0.375], [0.625, 1.5, 0.625]),
        ])));
        // Finite coordinates far outside the block are
        // decided by the coarse pass, not sent to the
        // general path: a tall full-footprint column rising
        // from well below the block supports spawn (the
        // lone-box path already accepted it; adding a small
        // box below the top must not change the answer), a
        // distant side box or tall side post neither removes
        // support nor protrudes into the feet cell, and a
        // far-rising half-footprint column still presents
        // only half the upward face.
        assert!(full_support(&or_fold(&[
            ([0.0, -5.0, 0.0], [1.0, 1.0, 1.0]),
            ([0.375, 0.0, 0.375], [0.625, 0.5, 0.625]),
        ])));
        assert!(full_support(&or_fold(&[
            ([0.0, 0.5, 0.0], [1.0, 1.0, 1.0]),
            ([5.0, 0.0, 5.0], [6.0, 0.5, 6.0]),
        ])));
        assert!(full_support(&or_fold(&[
            ([0.0, 0.5, 0.0], [1.0, 1.0, 1.0]),
            ([5.0, 1.0, 5.0], [6.0, 3.0, 6.0]),
        ])));
        assert!(!full_support(&or_fold(&[
            ([0.0, -5.0, 0.0], [0.5, 1.0, 1.0]),
            ([0.375, 0.0, 0.375], [0.625, 0.5, 0.625]),
        ])));
    }

    #[test]
    fn descends_onto_first_supporting_block() {
        // Everything above y=63 fits; spawn lands on top of it.
        assert_eq!(fixup_height([5, 80, -3], 0, 320, |p| p[1] > 63), [5, 64, -3]);
    }

    #[test]
    fn rises_out_of_obstruction() {
        assert_eq!(
            fixup_height([0, 64, 0], 0, 320, |p| !(64..70).contains(&p[1])),
            [0, 70, 0]
        );
    }

    #[test]
    fn fits_is_never_queried_outside_level_bounds() {
        let mut seen = Vec::new();
        let out = fixup_height([0, 0, 0], 0, 320, |p| {
            seen.push(p[1]);
            true
        });
        assert_eq!(out, [0, 0, 0]);
        assert!(seen.iter().all(|&y| (0..320).contains(&y)), "{seen:?}");

        seen.clear();
        fixup_height([0, 318, 0], 0, 320, |p| {
            seen.push(p[1]);
            false
        });
        // The cap check may query the top cell itself, never above it.
        assert!(seen.iter().all(|&y| y < 320), "{seen:?}");
    }

    #[test]
    fn bottom_of_column_is_not_off_by_one() {
        // Column fits all the way down: land on `bottom` itself, whether
        // the search starts above it or on it (previously `bottom + 1`
        // from above, `bottom` from on it).
        assert_eq!(fixup_height([0, 80, 0], 0, 320, |_| true), [0, 0, 0]);
        assert_eq!(fixup_height([0, 0, 0], 0, 320, |_| true), [0, 0, 0]);
        assert_eq!(fixup_height([0, -20, 0], -64, 320, |_| true), [0, -64, 0]);
        // A non-fitting (supporting) block at `bottom` still spawns on
        // top of it, from above and from on it.
        assert_eq!(fixup_height([0, 80, 0], 0, 320, |p| p[1] > 0), [0, 1, 0]);
        assert_eq!(fixup_height([0, 0, 0], 0, 320, |p| p[1] > 0), [0, 1, 0]);
    }

    #[test]
    fn i32_extremes_do_not_overflow() {
        assert_eq!(
            fixup_height([0, i32::MIN, 0], i32::MIN, 0, |_| true),
            [0, i32::MIN, 0]
        );
        // Start == top is out of level: clamped to top - 1, fully
        // obstructed column stays there instead of returning above-level.
        assert_eq!(
            fixup_height([0, i32::MAX, 0], 0, i32::MAX, |_| false),
            [0, i32::MAX - 1, 0]
        );
    }

    #[test]
    fn out_of_level_start_is_clamped_and_never_queried_outside() {
        let mut seen = Vec::new();
        // Below bottom, obstructed up to y=10: rises from bottom, not -50.
        let out = fixup_height([1, -50, 2], 0, 320, |p| {
            seen.push(p[1]);
            p[1] >= 10
        });
        assert_eq!(out, [1, 10, 2]);
        assert!(seen.iter().all(|&y| (0..320).contains(&y)), "{seen:?}");

        seen.clear();
        // Above top, support at y=63: descends from top - 1, not 400.
        let out = fixup_height([1, 400, 2], 0, 320, |p| {
            seen.push(p[1]);
            p[1] > 63
        });
        assert_eq!(out, [1, 64, 2]);
        assert!(seen.iter().all(|&y| (0..320).contains(&y)), "{seen:?}");
    }

    #[test]
    fn single_cell_level_and_obstructed_top_cell() {
        // One-cell level: start clamped into it, no rise possible.
        assert_eq!(fixup_height([0, 100, 0], 64, 65, |_| true), [0, 64, 0]);
        assert_eq!(fixup_height([0, 64, 0], 64, 65, |_| false), [0, 64, 0]);
        // Top cell obstructed but a fitting pocket below it: Horizon
        // `fixupSpawnHeight` stays at the cap instead of dropping back
        // under the obstruction, whether the search starts on the cap
        // cell or rises to it through the obstruction.
        assert_eq!(
            fixup_height([0, 319, 0], 0, 320, |p| p[1] == 318),
            [0, 319, 0]
        );
        assert_eq!(
            fixup_height([0, 310, 0], 0, 320, |p| p[1] < 310),
            [0, 319, 0]
        );
        // A fitting top cell still descends onto its support.
        assert_eq!(
            fixup_height([0, 319, 0], 0, 320, |p| p[1] >= 315),
            [0, 315, 0]
        );
    }

    #[test]
    fn respawn_feet_preserves_clear_point_and_rises_out_of_obstruction() {
        // Clear bed spawnpoint (feet above the bed): unchanged,
        // even with air all the way below -- no descent.
        assert_eq!(
            respawn_feet([5, 65, -3], -64, 320, |_| true),
            Some([5, 65, -3])
        );
        // Blocks placed over the bed up to y=67: rise to the
        // first clear feet cell above them, never inside one.
        assert_eq!(
            respawn_feet([5, 65, -3], -64, 320, |p| p[1] >= 68),
            Some([5, 68, -3])
        );
        // A fitting pocket below the spawnpoint is not used:
        // respawn never descends, it rises past the obstruction.
        assert_eq!(
            respawn_feet([0, 64, 0], 0, 320, |p| p[1] == 60 || p[1] >= 70),
            Some([0, 70, 0])
        );
        // Obstructed to the cap: no feet cell, caller falls back.
        assert_eq!(respawn_feet([0, 64, 0], 0, 320, |_| false), None);
        assert_eq!(
            respawn_feet([0, 319, 0], 0, 320, |p| p[1] == 318),
            None
        );
        // Fitting cap cell is usable.
        assert_eq!(
            respawn_feet([0, 310, 0], 0, 320, |p| p[1] == 319),
            Some([0, 319, 0])
        );
    }

    #[test]
    fn respawn_feet_bounds_and_empty_level() {
        // Empty/inverted level: None without querying.
        for (bottom, top) in [(64, 64), (64, 0)] {
            assert_eq!(
                respawn_feet([3, 100, -1], bottom, top, |_| {
                    panic!("fits must not be queried for an empty level")
                }),
                None
            );
        }
        // Out-of-level fixed points are preserved exactly
        // (never clamped into the level) and `fits` is never
        // queried outside `[bottom, top)`: the bounds are
        // build limits, so nothing can obstruct there. In
        // particular a bed on the top build layer (feet at
        // `top` = 320 overworld) respawns on the bed instead
        // of clamping onto the solid bed cell and falling
        // back to world spawn, and a `/spawnpoint` above the
        // cap keeps its exact height.
        for pos in [[1, -50, 2], [5, 320, -3], [1, 400, 2]] {
            assert_eq!(
                respawn_feet(pos, 0, 320, |_| {
                    panic!("fits must not be queried outside the level")
                }),
                Some(pos)
            );
        }
        // i32 extremes do not overflow: a point at/above the
        // cap is preserved, a point on the floor is searched.
        assert_eq!(
            respawn_feet([0, i32::MAX, 0], 0, i32::MAX, |_| {
                panic!("fits must not be queried outside the level")
            }),
            Some([0, i32::MAX, 0])
        );
        assert_eq!(
            respawn_feet([0, i32::MIN, 0], i32::MIN, 0, |_| true),
            Some([0, i32::MIN, 0])
        );
    }

    #[test]
    fn proven_cells_are_never_requeried() {
        // Respawn rise: each cell from the obstructed bed point
        // to the first clear cell is asked about exactly once;
        // the clear cell the rise stopped on is not re-asked
        // (a second live lookup could flip it to the fallback).
        let mut seen = Vec::new();
        let out = respawn_feet([5, 65, -3], -64, 320, |p| {
            seen.push(p[1]);
            p[1] >= 68
        });
        assert_eq!(out, Some([5, 68, -3]));
        assert_eq!(seen, vec![65, 66, 67, 68]);
        // Clear respawn point: one query total.
        seen.clear();
        let out = respawn_feet([5, 65, -3], -64, 320, |p| {
            seen.push(p[1]);
            true
        });
        assert_eq!(out, Some([5, 65, -3]));
        assert_eq!(seen, vec![65]);
        // Fixup rise: the descent must not re-ask about the
        // obstructed cell below the risen-to cell.
        seen.clear();
        let out = fixup_height([0, 64, 0], 0, 320, |p| {
            seen.push(p[1]);
            !(64..70).contains(&p[1])
        });
        assert_eq!(out, [0, 70, 0]);
        assert_eq!(seen, vec![64, 65, 66, 67, 68, 69, 70]);
        // Fixup descent from a fitting start: the start cell
        // and each cell below it down to the support, once each.
        seen.clear();
        let out = fixup_height([0, 67, 0], 0, 320, |p| {
            seen.push(p[1]);
            p[1] > 63
        });
        assert_eq!(out, [0, 64, 0]);
        assert_eq!(seen, vec![67, 66, 65, 64, 63]);
        // Unproven cap cell still gets its one query, in both
        // searches, whether it fits or not.
        seen.clear();
        let out = respawn_feet([0, 318, 0], 0, 320, |p| {
            seen.push(p[1]);
            p[1] == 319
        });
        assert_eq!(out, Some([0, 319, 0]));
        assert_eq!(seen, vec![318, 319]);
        seen.clear();
        let out = fixup_height([0, 318, 0], 0, 320, |p| {
            seen.push(p[1]);
            false
        });
        assert_eq!(out, [0, 319, 0]);
        assert_eq!(seen, vec![318, 319]);
    }

    #[test]
    fn coarse_area_accumulated_during_collection_decides_same_as_sum() {
        // Regression for accumulating footprint area while
        // collecting spanning rects instead of summing them
        // in a second pass: the accumulated total must drive
        // the same decisions the sum did. Two halves reach
        // area 1 only if both rects are counted, and then
        // cover jointly; overlapping pieces whose total area
        // exceeds 1 but leave a corner uncovered still do
        // not count (area is not coverage); a near-cover
        // total between the early-reject threshold and 1
        // still rejects; three quarter pieces stay under
        // the early threshold; and a full rect beside a
        // partial one still counts even though its area is
        // excluded from the accumulation. The early-reject
        // threshold is 0.99, not the former 0.9: a pair
        // with a real 0.02 gap (area 0.98) is decided here
        // without the edge lists, while a hair gap (area
        // 0.99995) still defers to the general path --
        // raising the threshold past that would decide a
        // gap the general path's epsilon merging owns.
        let aabb = |min: [f64; 3], max: [f64; 3]| {
            Aabb::new(
                Vec3::new(min[0], min[1], min[2]),
                Vec3::new(max[0], max[1], max[2]),
            )
        };
        assert_eq!(
            coarse_support(&[
                aabb([0.0, 0.5, 0.0], [0.5, 1.0, 1.0]),
                aabb([0.5, 0.5, 0.0], [1.0, 1.0, 1.0]),
            ]),
            Some(true)
        );
        assert_eq!(
            coarse_support(&[
                aabb([0.0, 0.5, 0.0], [0.75, 1.0, 1.0]),
                aabb([0.0, 0.5, 0.0], [1.0, 1.0, 0.75]),
            ]),
            Some(false)
        );
        assert_eq!(
            coarse_support(&[
                aabb([0.0, 0.5, 0.0], [0.95, 1.0, 1.0]),
                aabb([0.375, 0.0, 0.375], [0.625, 0.5, 0.625]),
            ]),
            Some(false)
        );
        assert_eq!(
            coarse_support(&[
                aabb([0.0, 0.5, 0.0], [0.5, 1.0, 0.5]),
                aabb([0.5, 0.5, 0.0], [1.0, 1.0, 0.5]),
                aabb([0.0, 0.5, 0.5], [0.5, 1.0, 1.0]),
            ]),
            Some(false)
        );
        assert_eq!(
            coarse_support(&[
                aabb([0.0, 0.5, 0.0], [0.5, 1.0, 1.0]),
                aabb([0.0, 0.5, 0.0], [1.0, 1.0, 1.0]),
            ]),
            Some(true)
        );
        assert_eq!(
            coarse_support(&[
                aabb([0.0, 0.5, 0.0], [0.49, 1.0, 1.0]),
                aabb([0.51, 0.5, 0.0], [1.0, 1.0, 1.0]),
            ]),
            Some(false)
        );
        assert_eq!(
            coarse_support(&[
                aabb([0.0, 0.5, 0.0], [0.5, 1.0, 1.0]),
                aabb([0.50005, 0.5, 0.0], [1.0, 1.0, 1.0]),
            ]),
            None
        );
    }

    #[test]
    fn coarse_rects_rederived_on_undecided_path_match_first_pass() {
        // Regression for not storing spanning footprints
        // during the first coarse pass: the undecided
        // near-cover path re-derives them from the boxes,
        // so it must skip pieces that miss the sample
        // plane interleaved between spanning pieces,
        // keep duplicate spanning pieces, and still find
        // a missing corner the total area alone (above
        // the unit face through overlap) cannot rule out.
        let aabb = |min: [f64; 3], max: [f64; 3]| {
            Aabb::new(
                Vec3::new(min[0], min[1], min[2]),
                Vec3::new(max[0], max[1], max[2]),
            )
        };
        // Halves covering jointly, with a below-top piece
        // between them in the decomposition.
        assert_eq!(
            coarse_support(&[
                aabb([0.0, 0.5, 0.0], [0.5, 1.0, 1.0]),
                aabb([0.375, 0.0, 0.375], [0.625, 0.5, 0.625]),
                aabb([0.5, 0.5, 0.0], [1.0, 1.0, 1.0]),
            ]),
            Some(true)
        );
        // A duplicate spanning piece beside its twin and
        // the other half still covers jointly.
        assert_eq!(
            coarse_support(&[
                aabb([0.0, 0.5, 0.0], [0.5, 1.0, 1.0]),
                aabb([0.0, 0.5, 0.0], [0.5, 1.0, 1.0]),
                aabb([0.5, 0.5, 0.0], [1.0, 1.0, 1.0]),
            ]),
            Some(true)
        );
        // Overlapping pieces with total area 1.5 missing
        // the x > 0.75, z > 0.75 corner, with a
        // below-top piece interleaved.
        assert_eq!(
            coarse_support(&[
                aabb([0.0, 0.5, 0.0], [0.75, 1.0, 1.0]),
                aabb([0.375, 0.0, 0.375], [0.625, 0.5, 0.625]),
                aabb([0.0, 0.5, 0.0], [1.0, 1.0, 0.75]),
            ]),
            Some(false)
        );
        // The re-derivation reads y bounds first, so
        // non-spanning pieces above the sample plane are
        // skipped there too: an above-top side piece and
        // a ceiling interleaved between covering halves
        // neither add a rect nor break the joint cover,
        // and the same pieces beside the missing-corner
        // overlap do not fill the corner.
        assert_eq!(
            coarse_support(&[
                aabb([0.0, 0.5, 0.0], [0.5, 1.0, 1.0]),
                aabb([1.0, 1.0, 0.0], [2.0, 2.0, 1.0]),
                aabb([0.375, 3.0, 0.375], [0.625, 4.0, 0.625]),
                aabb([0.5, 0.5, 0.0], [1.0, 1.0, 1.0]),
            ]),
            Some(true)
        );
        assert_eq!(
            coarse_support(&[
                aabb([0.0, 0.5, 0.0], [0.75, 1.0, 1.0]),
                aabb([1.0, 1.0, 0.0], [2.0, 2.0, 1.0]),
                aabb([0.0, 0.5, 0.0], [1.0, 1.0, 0.75]),
                aabb([0.375, 3.0, 0.375], [0.625, 4.0, 0.625]),
            ]),
            Some(false)
        );
    }

    #[test]
    fn protrusion_only_scan_still_rejects_oversized_shapes() {
        // Regression for the y-first protrusion-only scan:
        // an oversized shape (>8 boxes) defers coverage to
        // the general path, but a box protruding into the
        // spawn space still rejects outright wherever it
        // sits in the tail, while a ceiling wholly at/above
        // y = 3 does not protrude and still defers.
        let aabb = |min: [f64; 3], max: [f64; 3]| {
            Aabb::new(
                Vec3::new(min[0], min[1], min[2]),
                Vec3::new(max[0], max[1], max[2]),
            )
        };
        let below = || aabb([0.0, 0.0, 0.0], [1.0, 0.5, 1.0]);
        let post = || aabb([0.375, 1.0, 0.375], [0.625, 1.5, 0.625]);
        let ceiling = || aabb([0.375, 3.0, 0.375], [0.625, 4.0, 0.625]);
        assert_eq!(
            coarse_support(&[
                below(),
                below(),
                below(),
                below(),
                below(),
                below(),
                below(),
                below(),
                below(),
            ]),
            None
        );
        assert_eq!(
            coarse_support(&[
                below(),
                below(),
                below(),
                below(),
                below(),
                below(),
                below(),
                below(),
                post(),
            ]),
            Some(false)
        );
        assert_eq!(
            coarse_support(&[
                below(),
                below(),
                below(),
                below(),
                below(),
                below(),
                below(),
                below(),
                ceiling(),
            ]),
            None
        );
    }

    #[test]
    fn coarse_clipped_rect_handles_wide_and_outside_pieces() {
        // Regression for clipping spanning footprints with
        // `max`/`min` instead of `clamp` (both call sites
        // only pass finite coordinates): pieces wider than
        // the block on every side clip to the same rects
        // `clamp` produced, pieces wholly outside the
        // footprint clip to nothing, and a wide piece
        // missing a strip still does not cover.
        let aabb = |min: [f64; 3], max: [f64; 3]| {
            Aabb::new(
                Vec3::new(min[0], min[1], min[2]),
                Vec3::new(max[0], max[1], max[2]),
            )
        };
        let below = || aabb([0.375, 0.0, 0.375], [0.625, 0.5, 0.625]);
        // Two wide halves, each overhanging the block in
        // x and z, jointly cover the clipped face.
        assert_eq!(
            coarse_support(&[
                aabb([-0.5, 0.5, -0.5], [0.5, 1.0, 1.5]),
                aabb([0.5, 0.5, -0.5], [1.5, 1.0, 1.5]),
            ]),
            Some(true)
        );
        // One piece overhanging every side clips to the
        // whole-block footprint.
        assert_eq!(
            coarse_support(&[aabb([-2.0, 0.5, -3.0], [3.0, 1.0, 4.0]), below()]),
            Some(true)
        );
        // Spanning pieces wholly outside the footprint
        // (touching its edge from either side) contribute
        // no rect, so the inside half alone cannot cover.
        assert_eq!(
            coarse_support(&[
                aabb([0.0, 0.5, 0.0], [0.5, 1.0, 1.0]),
                aabb([1.0, 0.5, 0.0], [2.0, 1.0, 1.0]),
                aabb([-1.0, 0.5, 0.0], [0.0, 1.0, 1.0]),
            ]),
            Some(false)
        );
        // A wide piece clipped to a three-quarter strip
        // still leaves the remaining strip uncovered.
        assert_eq!(
            coarse_support(&[aabb([-0.5, 0.5, -0.5], [1.5, 1.0, 0.75]), below()]),
            Some(false)
        );
    }

    #[test]
    fn coarse_miss_first_and_area_zero_decide_same_as_before() {
        // Regression for testing the miss case before the
        // span case and dropping the separate any-rect
        // flag: below-top and above-top pieces interleaved
        // with spanning pieces must not change the answer,
        // a shape with no spanning footprint at all is
        // decided by its zero accumulated area, and a
        // near-sample edge still defers even when no
        // spanning footprint was counted.
        let aabb = |min: [f64; 3], max: [f64; 3]| {
            Aabb::new(
                Vec3::new(min[0], min[1], min[2]),
                Vec3::new(max[0], max[1], max[2]),
            )
        };
        let below = || aabb([0.0, 0.0, 0.0], [1.0, 0.5, 1.0]);
        let above = || aabb([1.0, 1.0, 0.0], [2.0, 2.0, 1.0]);
        // No spanning footprint: stacked below-top pieces
        // and a side post above the top present no face.
        assert_eq!(coarse_support(&[below(), below(), above()]), Some(false));
        // Halves covering jointly, with miss-below and
        // miss-above pieces interleaved between them.
        assert_eq!(
            coarse_support(&[
                below(),
                aabb([0.0, 0.5, 0.0], [0.5, 1.0, 1.0]),
                above(),
                aabb([0.5, 0.5, 0.0], [1.0, 1.0, 1.0]),
                below(),
            ]),
            Some(true)
        );
        // A near-sample top beside below-top pieces still
        // defers to the general path instead of being
        // decided by the zero area.
        assert_eq!(
            coarse_support(&[
                below(),
                aabb([0.0, 0.5, 0.0], [1.0, 0.99995, 1.0]),
                below(),
            ]),
            None
        );
        // A full top layer over below-top pieces still
        // counts, and a lone half beside them still does
        // not.
        assert_eq!(
            coarse_support(&[below(), aabb([0.0, 0.5, 0.0], [1.0, 1.0, 1.0])]),
            Some(true)
        );
        assert_eq!(
            coarse_support(&[below(), aabb([0.0, 0.5, 0.0], [0.5, 1.0, 1.0])]),
            Some(false)
        );
    }

    #[test]
    fn coarse_irrelevant_geometry_footprint_does_not_decide() {
        // Regression for deciding irrelevant boxes from
        // their y bounds alone: a box clearly below the
        // sample, a ceiling over the spawn space, or a
        // layer starting at the block top and ending
        // within the collision epsilon above it presents
        // no upward face and cannot protrude, so even a
        // footprint far wider than the block must not
        // change the answer the remaining boxes decide --
        // in either order. Boxes that can still matter
        // are not skipped: a wide potential protrusion
        // still rejects, and a near-sample top still
        // defers to the general path.
        let aabb = |min: [f64; 3], max: [f64; 3]| {
            Aabb::new(
                Vec3::new(min[0], min[1], min[2]),
                Vec3::new(max[0], max[1], max[2]),
            )
        };
        let below_wide = || aabb([-10.0, 0.0, -10.0], [10.0, 0.5, 10.0]);
        let ceiling_wide = || aabb([-10.0, 3.0, -10.0], [10.0, 4.0, 10.0]);
        let half = |x0: f64, x1: f64| aabb([x0, 0.5, 0.0], [x1, 1.0, 1.0]);
        // Halves covering jointly, irrelevant boxes around
        // and between them.
        assert_eq!(
            coarse_support(&[below_wide(), half(0.0, 0.5), half(0.5, 1.0)]),
            Some(true)
        );
        assert_eq!(
            coarse_support(&[half(0.0, 0.5), ceiling_wide(), half(0.5, 1.0)]),
            Some(true)
        );
        assert_eq!(
            coarse_support(&[
                half(0.0, 1.0),
                aabb([-10.0, 1.0, -10.0], [10.0, 1.00000001, 10.0]),
            ]),
            Some(true)
        );
        // A lone half beside irrelevant geometry still
        // does not cover, and irrelevant geometry alone
        // presents no face.
        assert_eq!(
            coarse_support(&[below_wide(), half(0.0, 0.5), ceiling_wide()]),
            Some(false)
        );
        assert_eq!(
            coarse_support(&[below_wide(), ceiling_wide()]),
            Some(false)
        );
        // Not skipped: a wide box standing in the feet
        // cell protrudes, and a near-sample top beside a
        // half still defers instead of being decided by
        // the half's area.
        assert_eq!(
            coarse_support(&[
                half(0.0, 1.0),
                aabb([-10.0, 1.0, -10.0], [10.0, 1.5, 10.0]),
            ]),
            Some(false)
        );
        assert_eq!(
            coarse_support(&[
                half(0.0, 0.5),
                aabb([0.5, 0.5, 0.0], [1.0, 0.99995, 1.0]),
            ]),
            None
        );
    }

    #[test]
    fn empty_or_inverted_level_anchors_at_bottom_without_querying() {
        for (bottom, top) in [(64, 64), (64, 0)] {
            let out = fixup_height([3, 100, -1], bottom, top, |_| {
                panic!("fits must not be queried for an empty level")
            });
            assert_eq!(out, [3, bottom, -1]);
        }
    }
}
