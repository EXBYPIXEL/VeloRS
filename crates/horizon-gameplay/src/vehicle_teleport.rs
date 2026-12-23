//! Dismounting a passenger during a vehicle transition.
//!
//! Bedrock wiring: production caller `Game::dismount_vehicle` in
//! `src/server.rs` (voluntary/hop dismounts of minecarts) feeds this
//! rule the cart position/yaw, state-aware block collision shapes
//! (`Game::bedrock_collision_shape` over the world) and a
//! standing-bounds freedom probe
//! (`player::aabb_collides_state_aware`), then applies the result
//! as the rider's position, sneaking pose when standing does not
//! fit, and zero velocity, synced with a move packet. The former
//! local duplicate placement for carts (side-step by rider yaw,
//! +0.6 up, 1.2 out, hop velocity) was deleted in the same change;
//! boats use `boats::dismount_position`, as this is the minecart
//! rule. Non-voluntary dismounts (death/teleport/removal) do not
//! relocate the rider. Not snapshot/phone verified here.
//!
//! Harmonization note: Horizon reads the whole cart entity, but only
//! its position, yaw and `FlippedRotation` feed this rule, so — like
//! `minecarts::cart_seat`/`cart_push_from` — the Bedrock-facing
//! signature takes those three facts directly; the Bedrock server
//! holds no Horizon `Minecart` instance to pass. Its vehicle state
//! also carries no flipped flag yet, so a caller passes `false`
//! until that state exists.
use crate::minecarts::HEIGHT;
use horizon_core::geometry::{Aabb, Axis, Vec3, VoxelShape};

/// The only facts this rule reads from a cell's collision shape:
/// whether it is empty, its Y extrema, and whether it fills the
/// whole cell. Caching these instead of the shape itself keeps
/// every cache hit a plain copy — a cloned `VoxelShape` is an
/// inline-box copy or an atomic `Arc` refcount bump, paid again
/// on each of the overlapping rounds below. The maximum is
/// captured even for an empty shape: the floor rule reads the
/// cell-below maximum whether or not that cell is empty, and an
/// empty shape can retain a bounded axis range whose maximum
/// reaches into the cell above. The minimum is captured only
/// for a non-empty shape, with infinity standing in otherwise:
/// the ceiling scan reads `min_y` only after checking the shape
/// is non-empty, and the `full` gate below short-circuits on
/// empty, so an empty shape's retained minimum is unobservable
/// here. Skipping it saves the discrete-index and
/// coordinate-slice lookup `min` does for a complex shape (an
/// empty shape is always complex) on every probed empty cell,
/// the common case in open air. `full` is deliberately
/// conservative — the shared unit cube, or a
/// single unit-cube box; a shape that fills the cell some other
/// way reads as not full, which only forfeits the below-round
/// prune that reads it.
#[derive(Clone, Copy)]
struct CellShape {
    empty: bool,
    min_y: f64,
    max_y: f64,
    full: bool,
}

impl CellShape {
    fn of(shape: &VoxelShape) -> Self {
        let empty = shape.is_empty();
        // Unobservable for an empty shape (see the type comment):
        // only the ceiling scan reads `min_y`, and only for a
        // non-empty shape.
        let min_y = if empty {
            f64::INFINITY
        } else {
            shape.min(Axis::Y)
        };
        let max_y = shape.max(Axis::Y);
        Self {
            empty,
            min_y,
            max_y,
            // Gate the identity/box checks on the facts already
            // read: only a non-empty shape spanning the whole cell
            // height can be the unit cube, so empty cells (the
            // common case in open air) and slabs skip the
            // `is_block` shared-shape lookup and the box-slice
            // comparison. A full-height partial shape (a pillar)
            // passes the gate and is still refused by the checks
            // behind it, exactly as before.
            full: !empty
                && min_y == 0.0
                && max_y == 1.0
                && (shape.is_block()
                    || shape.boxes() == [Aabb::new(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0))]),
        }
    }
}

/// The first safe standing spot around a cart at `position` facing
/// `yaw` (degrees, Horizon convention). Otherwise return its top and
/// whether there is headroom to change the rider's pose to standing
/// there.
///
/// `collision` returns the block-local collision shape of the cell
/// (not moved to world coordinates: floor/ceiling heights are read
/// within the cell). `can_dismount` receives the rider's world-space
/// standing bounds and answers whether that box is free to occupy.
pub fn cart_dismount(
    position: Vec3,
    yaw: f32,
    flipped: bool,
    stand_width: f64,
    stand_height: f64,
    collision: impl Fn([i32; 3]) -> VoxelShape,
    can_dismount: impl Fn(Aabb) -> bool,
) -> (Vec3, bool) {
    // Corrupt-state guard (the `boats` harmonization pattern): the
    // Bedrock caller guards the cart position finite but not its
    // yaw, and a stored yaw can be NaN or huge-finite (NBT/plugin).
    // Horizon's cart yaw is always normalized, so wrapping here
    // changes nothing for a real cart; without it a huge yaw
    // saturates the quadrant cast to `i32::MAX` and the `+ 1`
    // overflows (panic in debug), and NaN picks an arbitrary face.
    let yaw = if yaw.is_finite() { yaw % 360.0 } else { 0.0 };
    // Same guard for the position, one step further: a huge-finite
    // component (1e308) saturates its cell cast to the i32 edge, so
    // the candidate search runs around that edge cell — but the
    // cart-top fallback returned the raw component, which the
    // caller casts to `f32` for the rider position, turning it
    // into infinity. Clamping to the i32 cell range keeps the
    // fallback on the same edge the search already used; no real
    // cart is anywhere near it.
    let clamp_cell = |v: f64| {
        if v.is_finite() {
            v.clamp(f64::from(i32::MIN), f64::from(i32::MAX))
        } else {
            0.0
        }
    };
    let position = Vec3::new(
        clamp_cell(position.x),
        clamp_cell(position.y),
        clamp_cell(position.z),
    );
    // Corrupt-dimension guard, same pattern: a non-finite or
    // non-positive standing width/height must fail closed. Without
    // it a NaN width capped to 1.0 and was probed as a real box,
    // and a negative height emptied the ceiling scan below so the
    // cart-top fallback reported the standing pose as fitting.
    // The caller's dimensions are fixed positive today, so this
    // changes nothing for a real rider.
    let dims_valid = stand_width.is_finite()
        && stand_width > 0.0
        && stand_height.is_finite()
        && stand_height > 0.0;
    if !dims_valid {
        // The outcome is already decided: no candidate spot may be
        // accepted and the cart-top fallback may not report the
        // standing pose. Return it directly instead of running the
        // candidate search and the (capped) ceiling scan anyway —
        // every `collision` probe is a world block lookup in the
        // caller, and a corrupt height used to burn the full
        // 1024-cell ceiling scan for a result that could not change.
        return (
            Vec3::new(position.x, position.y + HEIGHT, position.z),
            false,
        );
    }
    // Bound the ceiling scan below: a corrupt standing height
    // saturates `blocks` to `i32::MAX` and the scan would probe
    // collision cells effectively forever in open sky. No real
    // rider is anywhere near the cap (scale-16 player: 28.8), and
    // past it headroom is unverified, so the standing pose is
    // refused (fail closed, like the caller's collision probe).
    // Decide that here, before the candidate search: past the cap
    // the outcome is already the cart top in the non-standing
    // pose, yet the search still probed up to 32 distinct
    // collision cells (each a world block lookup plus shape
    // construction in the caller) and could still accept a spot
    // by handing `can_dismount` standing bounds taller than the
    // cap itself (a finite height of 1e9), contradicting the
    // refusal. A cart top past the i32 cell range saturates
    // `blocks` to either edge; the high edge lands here too.
    const MAX_CEILING_BLOCKS: i32 = 1024;
    let top = position.y + HEIGHT;
    let ty = top.floor() as i32;
    let blocks = (top - f64::from(ty) + stand_height).ceil() as i32;
    if blocks > MAX_CEILING_BLOCKS {
        return (Vec3::new(position.x, top, position.z), false);
    }
    let direction =
        (f64::from(yaw) / 90.0 + 0.5).floor() as i32 + if flipped { 3 } else { 1 };
    let (fx, fz) = [(0, 1), (-1, 0), (0, -1), (1, 0)][(direction & 3) as usize];
    let (rx, rz) = (-fz, fx);
    let offsets = [
        (rx, rz),
        (-rx, -rz),
        (rx - fx, rz - fz),
        (-rx - fx, -rz - fz),
        (fx + rx, fz + rz),
        (fx - rx, fz - rz),
        (-fx, -fz),
        (fx, fz),
    ];
    let [bx, by, bz] =
        [position.x, position.y, position.z].map(|v| v.floor() as i32);
    let half = stand_width.min(1.0) / 2.0;
    // Probe each cell once: the cell below a candidate in one
    // height round is a candidate cell in another round (below the
    // level round is the one-below round, below the one-above
    // round is the level round), so an uncached search re-reads up
    // to 16 of its 32 distinct cells. Every probe is a world block
    // lookup plus shape construction in the caller, while a cached
    // cell is just the `CellShape` facts above. Every cell the
    // search can touch sits in the 3x4x3 box around the cart cell
    // (three candidate levels plus the level under the lowest
    // round), so the cache is indexed directly by the cell's
    // offset from the cart cell instead of scanned linearly for a
    // matching cell on every access. The offset is taken from the
    // actual (saturated) cell, so saturation at the i32 cell edge
    // still merges cells onto one slot and probes them once. The
    // cart-top ceiling column below also reads through this cache:
    // its first cells fall in the same box, and at the i32 top
    // edge every ceiling step saturates onto the same cell, which
    // an uncached scan re-probed once per step. Cells outside the
    // box (the rest of a tall ceiling column) bypass the cache.
    let mut probed: [Option<CellShape>; 36] = [None; 36];
    // One-cell memo for cells outside the box: the ceiling scan
    // walks its column in order, and near (not just at) the i32 top
    // edge every step past the edge saturates onto the same cell,
    // whose offset from the cart cell is outside the box — without
    // this, that one cell was re-probed on every remaining step,
    // each a world block lookup in the caller. Distinct outside
    // cells still probe once each, as before.
    let mut last_outside: Option<([i32; 3], CellShape)> = None;
    let mut shape_at = |cell: [i32; 3]| -> CellShape {
        let dx = i64::from(cell[0]) - i64::from(bx);
        let dy = i64::from(cell[1]) - i64::from(by);
        let dz = i64::from(cell[2]) - i64::from(bz);
        if !(-1..=1).contains(&dx) || !(-2..=1).contains(&dy) || !(-1..=1).contains(&dz) {
            if let Some((memo_cell, shape)) = last_outside {
                if memo_cell == cell {
                    return shape;
                }
            }
            let shape = CellShape::of(&collision(cell));
            last_outside = Some((cell, shape));
            return shape;
        }
        let slot = (((dy + 2) * 3 + (dz + 1)) * 3 + (dx + 1)) as usize;
        if let Some(shape) = probed[slot] {
            return shape;
        }
        let shape = CellShape::of(&collision(cell));
        probed[slot] = Some(shape);
        shape
    };
    // Horizon tries every offset at the cart's level first, then
    // every offset one above, then every offset one below: height
    // priority outranks offset, so a level spot on the far side
    // beats a side spot one up or down.
    // At an i32 cell edge the saturating offset adds below merge
    // distinct offsets (and, vertically, whole height rounds) onto
    // the same candidate cell: the shape probe was already cached,
    // but a refused spot was still re-derived and handed to
    // `can_dismount` again with identical bounds, and that probe
    // is a standing-bounds collision scan over the world in the
    // caller. Remember tried cells and skip repeats; duplicates
    // are only possible when a cart coordinate sits on an edge, so
    // the in-range search pays only the precomputed flag check.
    let may_saturate = matches!(bx, i32::MIN | i32::MAX)
        || matches!(by, i32::MIN | i32::MAX)
        || matches!(bz, i32::MIN | i32::MAX);
    let mut tried: [Option<[i32; 3]>; 24] = [None; 24];
    let mut tried_len = 0;
    for dy in [0, 1, -1] {
        for (dx, dz) in offsets {
            // Saturating: a finite cart position past the i32 cell
            // range saturates `bx`/`by`/`bz` to the edge, and the
            // offset add must not overflow there.
            let p = [
                bx.saturating_add(dx),
                by.saturating_add(dy),
                bz.saturating_add(dz),
            ];
            if may_saturate {
                if tried[..tried_len].contains(&Some(p)) {
                    continue;
                }
                tried[tried_len] = Some(p);
                tried_len += 1;
            }
            let shape = shape_at(p);
            // `BlockGetter`'s floor height, on the cached facts:
            // a non-empty cell floors at its own top; an empty one
            // at the top of the cell below (read only then), when
            // that top reaches into this cell.
            let floor = if !shape.empty {
                shape.max_y
            } else {
                let below_top = shape_at([p[0], p[1].saturating_sub(1), p[2]]).max_y;
                if below_top >= 1.0 {
                    below_top - 1.0
                } else {
                    f64::NEG_INFINITY
                }
            };
            if !floor.is_infinite() && floor < 1.0 {
                let at = Vec3::new(
                    f64::from(p[0]) + 0.5,
                    f64::from(p[1]) + floor,
                    f64::from(p[2]) + 0.5,
                );
                let bounds = Aabb::new(
                    Vec3::new(at.x - half, at.y, at.z - half),
                    Vec3::new(at.x + half, at.y + stand_height, at.z + half),
                );
                // Below-round prune: the bounds stand in this
                // column (`half <= 0.5` keeps them inside it) with
                // their feet below the cart level (`floor < 1.0`),
                // so when they reach past the bottom of the level
                // or one-above cell and that cell is a full block,
                // they overlap it and the freedom probe — a
                // standing-bounds collision scan over the world in
                // the caller — can only refuse. Both cells were
                // probed in the earlier rounds at this same offset,
                // so reading them here is a cache hit, never a new
                // collision probe; the level and one-above rounds
                // get no such prune, because the cells their bounds
                // reach into have not been probed yet. A tall
                // rider's bounds reach higher still, past the
                // bottoms of the cells two and three above the
                // cart level: those cells were not probed in an
                // earlier round, so each is read only when the
                // bounds actually reach it and no cell below it
                // already pruned — at most two extra cell probes
                // against a freedom scan over bounds that tall,
                // and a rider of ordinary height never reaches
                // either and pays nothing. A merely
                // tall shape above does not prune: its Y extrema
                // say nothing about whether it overlaps the bounds
                // in X/Z, so only a full cell is proof. Touching
                // the full cell's bottom exactly (`==`) is not an
                // overlap and still asks, as does a zero-width
                // bound (`half == 0.0` from a subnormal width).
                let blocked_above = dy == -1
                    && half > 0.0
                    && ((at.y + stand_height > f64::from(by)
                        && shape_at([p[0], by, p[2]]).full)
                        || (at.y + stand_height > f64::from(by) + 1.0
                            && shape_at([p[0], by.saturating_add(1), p[2]]).full)
                        || (at.y + stand_height > f64::from(by) + 2.0
                            && shape_at([p[0], by.saturating_add(2), p[2]]).full)
                        || (at.y + stand_height > f64::from(by) + 3.0
                            && shape_at([p[0], by.saturating_add(3), p[2]]).full));
                if !blocked_above && can_dismount(bounds) {
                    return (at, true);
                }
            }
        }
    }
    // On top of the cart, in the standing pose when it fits under the
    // ceiling there (`DismountHelper.findCeilingFrom`). `top`, `ty`
    // and `blocks` were computed before the candidate search, and
    // `blocks` past the ceiling cap already returned there; the
    // lower bound stays so a saturated-negative `blocks` (cart top
    // past the low i32 edge) still fails closed instead of an
    // empty scan reading as infinite headroom. In-range tops
    // always give `blocks >= 1` (fractional part plus a positive
    // height), so no real rider is refused by the guard.
    let standing = blocks >= 1 && {
        let ceiling = (0..blocks)
            .find_map(|y| {
                let cell_y = ty.saturating_add(y);
                let shape = shape_at([bx, cell_y, bz]);
                (!shape.empty).then(|| f64::from(cell_y) + shape.min_y)
            })
            .unwrap_or(f64::INFINITY);
        top + stand_height <= ceiling
    };
    (Vec3::new(position.x, top, position.z), standing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    // Cart in cell (10, 64, 10) on flat ground whose top is y = 64.
    const CART: Vec3 = Vec3 {
        x: 10.5,
        y: 64.0,
        z: 10.5,
    };

    fn flat(p: [i32; 3]) -> VoxelShape {
        if p[1] < 64 {
            VoxelShape::block()
        } else {
            VoxelShape::empty()
        }
    }

    fn slab() -> VoxelShape {
        VoxelShape::from_box(Aabb::new(Vec3::ZERO, Vec3::new(1.0, 0.5, 1.0))).unwrap()
    }

    #[test]
    fn first_offset_is_the_right_side_and_flipped_mirrors_it() {
        // Yaw 0, unflipped: motion face is west, so `right` is north.
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 1.8, flat, |_| true);
        assert_eq!(at, Vec3::new(10.5, 64.0, 9.5));
        assert!(standing);
        // Flipped turns the motion face east, so `right` is south.
        let (at, standing) = cart_dismount(CART, 0.0, true, 0.6, 1.8, flat, |_| true);
        assert_eq!(at, Vec3::new(10.5, 64.0, 11.5));
        assert!(standing);
    }

    #[test]
    fn height_priority_outranks_offset() {
        // The right-side cell is solid at cart level, so spots exist
        // one above it (on its top) and one below it (open, floored
        // by the cell under that); the level left-side spot must win
        // over both, because every level offset is tried first.
        let collision = |p: [i32; 3]| {
            if p == [10, 64, 9] || (p[1] < 64 && p != [10, 63, 9]) {
                VoxelShape::block()
            } else {
                VoxelShape::empty()
            }
        };
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 1.8, collision, |_| true);
        assert_eq!(at, Vec3::new(10.5, 64.0, 11.5));
        assert!(standing);
    }

    #[test]
    fn above_is_tried_before_below() {
        // Level spots are all refused by the probe. A spot one above
        // exists on the solid right-side cell, and a spot one below
        // exists under the left side (its level cell has no floor);
        // the above spot must win.
        let collision = |p: [i32; 3]| {
            if p == [10, 64, 9] || (p[1] < 64 && p != [10, 63, 11]) {
                VoxelShape::block()
            } else {
                VoxelShape::empty()
            }
        };
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 1.8, collision, |bounds| {
            bounds.min_position().y != 64.0
        });
        assert_eq!(at, Vec3::new(10.5, 65.0, 9.5));
        assert!(standing);
    }

    #[test]
    fn a_slab_cell_stands_the_rider_on_its_top() {
        let collision = |p: [i32; 3]| if p == [10, 64, 9] { slab() } else { flat(p) };
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 1.8, collision, |_| true);
        assert_eq!(at, Vec3::new(10.5, 64.5, 9.5));
        assert!(standing);
    }

    #[test]
    fn rejected_spots_cap_the_standing_width_and_fall_back_to_the_top() {
        let seen = RefCell::new(Vec::new());
        let (at, standing) = cart_dismount(CART, 0.0, false, 2.0, 1.8, flat, |bounds| {
            seen.borrow_mut().push(bounds);
            false
        });
        let seen = seen.into_inner();
        // Only the eight level spots have a floor; the cells one below
        // are solid (floor 1.0) and the cells one above have no floor.
        assert_eq!(seen.len(), 8);
        // Width 2.0 is capped at 1.0, so the first (north) bounds span
        // the whole cell width, not two blocks.
        assert_eq!(seen[0].min_position(), Vec3::new(10.0, 64.0, 9.0));
        assert_eq!(seen[0].max_position(), Vec3::new(11.0, 65.8, 10.0));
        assert_eq!(at, Vec3::new(10.5, 64.0 + HEIGHT, 10.5));
        assert!(standing);
    }

    #[test]
    fn no_floor_anywhere_never_asks_and_lands_on_top() {
        let asked = Cell::new(0);
        let (at, standing) = cart_dismount(
            CART,
            0.0,
            false,
            0.6,
            1.8,
            |_| VoxelShape::empty(),
            |_| {
                asked.set(asked.get() + 1);
                true
            },
        );
        assert_eq!(asked.get(), 0);
        assert_eq!(at, Vec3::new(10.5, 64.0 + HEIGHT, 10.5));
        assert!(standing);
    }

    #[test]
    fn a_low_ceiling_over_the_cart_refuses_the_standing_pose() {
        // Solid cell at y = 66 over the cart: ceiling 66.0, while the
        // cart top plus a 1.8 standing height reaches past it.
        let collision = |p: [i32; 3]| {
            if p == [10, 66, 10] {
                VoxelShape::block()
            } else {
                flat(p)
            }
        };
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 1.8, collision, |_| false);
        assert_eq!(at, Vec3::new(10.5, 64.0 + HEIGHT, 10.5));
        assert!(!standing);
        // A 1.2-tall rider fits under the same ceiling.
        let (_, standing) = cart_dismount(CART, 0.0, false, 0.6, 1.2, collision, |_| false);
        assert!(standing);
    }

    #[test]
    fn a_shape_in_the_cart_cell_counts_as_ceiling() {
        // Horizon takes the first non-empty shape in the scanned
        // column at its lowest point, even a bottom slab in the
        // cart's own cell below the cart top (64.7): ceiling 64.0
        // refuses the standing pose.
        let collision = |p: [i32; 3]| if p == [10, 64, 10] { slab() } else { flat(p) };
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 1.8, collision, |_| false);
        assert_eq!(at, Vec3::new(10.5, 64.0 + HEIGHT, 10.5));
        assert!(!standing);
    }

    #[test]
    fn every_offset_is_tried_in_horizon_order() {
        // Yaw 0 faces west, right is north: right, left, back-right,
        // back-left, front-right, front-left, back, front. Only the
        // eight level spots have a floor on flat ground.
        let seen = RefCell::new(Vec::new());
        let _ = cart_dismount(CART, 0.0, false, 0.6, 1.8, flat, |bounds| {
            let (min, max) = (bounds.min_position(), bounds.max_position());
            seen.borrow_mut()
                .push(((min.x + max.x) / 2.0, min.y, (min.z + max.z) / 2.0));
            false
        });
        assert_eq!(
            seen.into_inner(),
            vec![
                (10.5, 64.0, 9.5),
                (10.5, 64.0, 11.5),
                (11.5, 64.0, 9.5),
                (11.5, 64.0, 11.5),
                (9.5, 64.0, 9.5),
                (9.5, 64.0, 11.5),
                (11.5, 64.0, 10.5),
                (9.5, 64.0, 10.5),
            ]
        );
    }

    #[test]
    fn a_spot_one_above_is_used_when_no_level_spot_fits() {
        // The right-side cell is solid at cart level (and below) and
        // every level spot is refused, so the rider steps up onto
        // that cell at y = 65 in the one-above round.
        let collision = |p: [i32; 3]| {
            if p == [10, 64, 9] {
                VoxelShape::block()
            } else {
                flat(p)
            }
        };
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 1.8, collision, |bounds| {
            bounds.min_position().y != 64.0
        });
        assert_eq!(at, Vec3::new(10.5, 65.0, 9.5));
        assert!(standing);
    }

    #[test]
    fn yaw_quadrants_round_at_forty_five_degrees_and_wrap() {
        let first = |yaw: f32| cart_dismount(CART, yaw, false, 0.6, 1.8, flat, |_| true).0;
        // Just under the boundary still faces west (right = north);
        // at 45 degrees the motion face turns north (right = east).
        assert_eq!(first(44.0), Vec3::new(10.5, 64.0, 9.5));
        assert_eq!(first(45.0), Vec3::new(11.5, 64.0, 10.5));
        assert_eq!(first(90.0), Vec3::new(11.5, 64.0, 10.5));
        // Negative yaw faces south (right = west); a full turn wraps.
        assert_eq!(first(-90.0), Vec3::new(9.5, 64.0, 10.5));
        assert_eq!(first(360.0), Vec3::new(10.5, 64.0, 9.5));
    }

    #[test]
    fn a_spot_one_below_is_used_when_level_and_above_have_no_floor() {
        // Ground top is y = 63, one under the cart: level and
        // one-above cells are empty over empty cells (no floor), so
        // only the one-below round finds a floor (the ground top),
        // at its first (right/north) offset.
        let collision = |p: [i32; 3]| {
            if p[1] < 63 {
                VoxelShape::block()
            } else {
                VoxelShape::empty()
            }
        };
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 1.8, collision, |_| true);
        assert_eq!(at, Vec3::new(10.5, 63.0, 9.5));
        assert!(standing);
    }

    #[test]
    fn negative_coordinates_floor_into_their_cell() {
        // Cart centre (-0.5, 64, -0.5) is cell (-1, 64, -1), not
        // cell (0, 64, 0): the first (right/north) spot is the
        // centre of cell (-1, 64, -2).
        let cart = Vec3::new(-0.5, 64.0, -0.5);
        let (at, standing) = cart_dismount(cart, 0.0, false, 0.6, 1.8, flat, |_| true);
        assert_eq!(at, Vec3::new(-0.5, 64.0, -1.5));
        assert!(standing);
    }

    #[test]
    fn the_cell_below_a_nonempty_shape_is_never_read() {
        // The floor rule only asks for the cell below when the
        // candidate cell is empty, so the slab cell's underside cell
        // must not be probed.
        let read = RefCell::new(Vec::new());
        let collision = |p: [i32; 3]| {
            read.borrow_mut().push(p);
            if p == [10, 64, 9] { slab() } else { flat(p) }
        };
        let (at, _) = cart_dismount(CART, 0.0, false, 0.6, 1.8, collision, |_| true);
        assert_eq!(at, Vec3::new(10.5, 64.5, 9.5));
        assert!(!read.into_inner().contains(&[10, 63, 9]));
    }

    #[test]
    fn candidate_search_probes_each_cell_once() {
        // Empty everywhere: no candidate has a floor, so all three
        // height rounds run in full. The rounds overlap — the cell
        // below a level candidate is a one-below candidate, and the
        // cell below a one-above candidate is a level candidate —
        // so the search touches 32 distinct cells, not the 48
        // probes an uncached search makes. The cart-top fallback
        // then reads its own three-cell ceiling column.
        let read = RefCell::new(Vec::new());
        let collision = |p: [i32; 3]| {
            read.borrow_mut().push(p);
            VoxelShape::empty()
        };
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 1.8, collision, |_| true);
        assert_eq!(at, Vec3::new(10.5, 64.0 + HEIGHT, 10.5));
        assert!(standing);
        let mut read = read.into_inner();
        assert_eq!(read.len(), 35, "probes {read:?}");
        read.sort_unstable();
        read.dedup();
        assert_eq!(read.len(), 35, "a cell was probed twice");
    }

    #[test]
    fn headroom_exactly_reaching_the_ceiling_still_stands() {
        // Top slab in the cell above the cart: ceiling at 65.5.
        let top_slab =
            VoxelShape::from_box(Aabb::new(Vec3::new(0.0, 0.5, 0.0), Vec3::new(1.0, 1.0, 1.0)))
                .unwrap();
        let collision = |p: [i32; 3]| {
            if p == [10, 65, 10] {
                top_slab.clone()
            } else {
                flat(p)
            }
        };
        let exact = 65.5 - (64.0 + HEIGHT);
        let (_, standing) = cart_dismount(CART, 0.0, false, 0.6, exact, collision, |_| false);
        assert!(standing);
        let (_, standing) =
            cart_dismount(CART, 0.0, false, 0.6, exact + 0.001, collision, |_| false);
        assert!(!standing);
    }

    #[test]
    fn corrupt_yaw_and_position_do_not_overflow_or_poison_the_spot() {
        // NaN yaw reads as yaw 0 (right = north), a huge finite yaw
        // wraps instead of saturating the quadrant cast into an
        // overflowing `+ 1`, and 725 degrees is the 5-degree face.
        for yaw in [f32::NAN, f32::INFINITY, 725.0] {
            let (at, standing) = cart_dismount(CART, yaw, false, 0.6, 1.8, flat, |_| true);
            assert_eq!(at, Vec3::new(10.5, 64.0, 9.5), "yaw {yaw}");
            assert!(standing);
        }
        let (at, _) = cart_dismount(CART, 1.0e30, false, 0.6, 1.8, flat, |_| true);
        assert!(at.x.is_finite() && at.y.is_finite() && at.z.is_finite());
        // A non-finite cart position falls back to the origin cell
        // instead of probing around a saturated cast and returning
        // a NaN top for the caller to store.
        let cart = Vec3::new(f64::NAN, f64::INFINITY, 10.5);
        let (at, _) = cart_dismount(cart, 0.0, false, 0.6, 1.8, flat, |_| false);
        assert_eq!(at, Vec3::new(0.0, HEIGHT, 10.5));
        // A finite position past the i32 cell range saturates the
        // candidate cells instead of overflowing the offset adds.
        let cart = Vec3::new(3.0e9, 64.0, -3.0e9);
        let (at, standing) = cart_dismount(cart, 0.0, false, 0.6, 1.8, flat, |_| true);
        assert!(at.x.is_finite() && at.z.is_finite());
        assert!(standing);
    }

    #[test]
    fn a_corrupt_standing_height_bounds_the_ceiling_scan() {
        // Infinite/huge height: the ceiling scan is capped and the
        // standing pose refused, instead of probing cells forever
        // in open sky.
        let probes = Cell::new(0);
        let collision = |p: [i32; 3]| {
            probes.set(probes.get() + 1);
            flat(p)
        };
        let (at, standing) =
            cart_dismount(CART, 0.0, false, 0.6, f64::INFINITY, collision, |_| false);
        assert_eq!(at, Vec3::new(10.5, 64.0 + HEIGHT, 10.5));
        assert!(!standing);
        assert!(probes.get() <= 40 + 1024, "probes {}", probes.get());
        let (_, standing) = cart_dismount(CART, 0.0, false, 0.6, 1.0e9, flat, |_| false);
        assert!(!standing);
        // A merely tall rider (scale 16: 28.8) still stands on top
        // under open sky.
        let (_, standing) = cart_dismount(CART, 0.0, false, 0.6, 28.8, flat, |_| false);
        assert!(standing);
    }

    #[test]
    fn corrupt_standing_dimensions_fail_closed() {
        // Non-finite/non-positive width or height: no spot is
        // probed (a NaN width must not cap to a real 1.0 box) and
        // the cart-top fallback never reports standing (a negative
        // height must not empty the ceiling scan into a fit).
        for (width, height) in [
            (f64::NAN, 1.8),
            (f64::INFINITY, 1.8),
            (-0.6, 1.8),
            (0.0, 1.8),
            (0.6, f64::NAN),
            (0.6, -1.8),
            (0.6, 0.0),
        ] {
            let asked = Cell::new(0);
            let (at, standing) = cart_dismount(CART, 0.0, false, width, height, flat, |_| {
                asked.set(asked.get() + 1);
                true
            });
            assert_eq!(asked.get(), 0, "width {width} height {height}");
            assert_eq!(at, Vec3::new(10.5, 64.0 + HEIGHT, 10.5));
            assert!(!standing, "width {width} height {height}");
        }
    }

    #[test]
    fn corrupt_standing_dimensions_probe_no_collision_cells() {
        // The result for corrupt dimensions is predetermined (cart
        // top, not standing), so neither the candidate search nor
        // the ceiling scan may run: each collision probe is a world
        // block lookup in the caller, and an infinite height used
        // to burn the full 1024-cell ceiling scan on top of the
        // candidate probes before returning that same result.
        for (width, height) in [
            (f64::NAN, 1.8),
            (0.6, f64::INFINITY),
            (0.6, -1.8),
            (0.0, 0.0),
        ] {
            let probes = Cell::new(0);
            let asked = Cell::new(0);
            let (at, standing) = cart_dismount(
                CART,
                0.0,
                false,
                width,
                height,
                |p| {
                    probes.set(probes.get() + 1);
                    flat(p)
                },
                |_| {
                    asked.set(asked.get() + 1);
                    true
                },
            );
            assert_eq!(probes.get(), 0, "width {width} height {height}");
            assert_eq!(asked.get(), 0, "width {width} height {height}");
            assert_eq!(at, Vec3::new(10.5, 64.0 + HEIGHT, 10.5));
            assert!(!standing, "width {width} height {height}");
        }
    }

    #[test]
    fn a_height_past_the_ceiling_cap_skips_the_ceiling_scan() {
        // A finite-but-huge height saturates `blocks` past the
        // 1024 cap, so the standing pose is refused regardless of
        // the ceiling: neither the ceiling scan nor the candidate
        // search may probe for that decided result (on flat
        // ground the search alone used to probe 24 distinct
        // cells, each a world lookup in the caller).
        let probes = Cell::new(0);
        let collision = |p: [i32; 3]| {
            probes.set(probes.get() + 1);
            flat(p)
        };
        let (at, standing) =
            cart_dismount(CART, 0.0, false, 0.6, 1.0e9, collision, |_| false);
        assert_eq!(at, Vec3::new(10.5, 64.0 + HEIGHT, 10.5));
        assert!(!standing);
        assert_eq!(probes.get(), 0, "past-cap height probed cells");
        // A cart top past the i32 cell range saturates `blocks`
        // to the negative edge; that must fail closed too instead
        // of an empty scan reading as infinite headroom.
        let cart = Vec3::new(10.5, -1.0e308, 10.5);
        let (_, standing) = cart_dismount(cart, 0.0, false, 0.6, 1.8, flat, |_| false);
        assert!(!standing);
    }

    #[test]
    fn a_height_at_the_ceiling_cap_searches_but_past_it_never_asks() {
        // Cart top is 64.7, so a 1023.0 standing height needs
        // `ceil(0.7 + 1023.0) = 1024` ceiling blocks, exactly the
        // cap: the candidate search still runs and accepts the
        // first (right/north) level spot.
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 1023.0, flat, |_| true);
        assert_eq!(at, Vec3::new(10.5, 64.0, 9.5));
        assert!(standing);
        // One block taller needs 1025 ceiling blocks, past the
        // cap: fail closed before any probe, even though the
        // freedom probe would accept the spot. Before the cap was
        // decided up front, this accepted a spot on standing
        // bounds 1024 blocks tall while the cart-top fallback
        // refused the same height as unverified headroom.
        let probes = Cell::new(0);
        let asked = Cell::new(0);
        let (at, standing) = cart_dismount(
            CART,
            0.0,
            false,
            0.6,
            1024.0,
            |p| {
                probes.set(probes.get() + 1);
                flat(p)
            },
            |_| {
                asked.set(asked.get() + 1);
                true
            },
        );
        assert_eq!(probes.get(), 0, "past-cap height probed cells");
        assert_eq!(asked.get(), 0, "past-cap height asked the probe");
        assert_eq!(at, Vec3::new(10.5, 64.0 + HEIGHT, 10.5));
        assert!(!standing);
    }

    #[test]
    fn a_huge_finite_position_clamps_the_cart_top_fallback() {
        // The candidate search saturates a huge-finite cart
        // position to the i32 edge cell; the cart-top fallback
        // must land on that same edge, not return the raw 1e308
        // component for the caller to cast to an infinite `f32`
        // rider position. Every spot is refused, so both axes
        // take the fallback.
        let cart = Vec3::new(1.0e308, 64.0, -1.0e308);
        let (at, standing) = cart_dismount(cart, 0.0, false, 0.6, 1.8, flat, |_| false);
        assert_eq!(
            at,
            Vec3::new(
                f64::from(i32::MAX),
                64.0 + HEIGHT,
                f64::from(i32::MIN)
            )
        );
        assert!(standing);
        assert!((at.x as f32).is_finite() && (at.z as f32).is_finite());
        // Same on the vertical axis: no candidate has a floor at
        // the saturated top cell, so the fallback is the clamped
        // cart top, still finite as `f32`.
        let cart = Vec3::new(10.5, 1.0e308, 10.5);
        let (at, _) = cart_dismount(cart, 0.0, false, 0.6, 1.8, flat, |_| false);
        assert_eq!(at, Vec3::new(10.5, f64::from(i32::MAX) + HEIGHT, 10.5));
        assert!((at.y as f32).is_finite());
    }

    #[test]
    fn the_ceiling_scan_probes_the_saturated_top_cell_once() {
        // Cart at the i32 top edge with a tall rider: the ceiling
        // scan runs `ceil(0.7 + 28.8) = 30` steps, but every step
        // saturates onto the same cell `[10, i32::MAX, 10]`. Read
        // through the candidate cache, that cell is probed once;
        // the uncached scan re-probed it on all 30 steps, each a
        // world block lookup in the caller. The candidate search
        // itself touches 24 distinct cells here (eight offsets at
        // each of `i32::MAX`, `i32::MAX - 1` and `i32::MAX - 2`,
        // the height rounds merging at the edge), none of them the
        // centre column, so the total is 24 + 1.
        let probes = Cell::new(0);
        let collision = |p: [i32; 3]| {
            probes.set(probes.get() + 1);
            flat(p)
        };
        let cart = Vec3::new(10.5, f64::from(i32::MAX), 10.5);
        let (at, standing) = cart_dismount(cart, 0.0, false, 0.6, 28.8, collision, |_| false);
        assert_eq!(
            at,
            Vec3::new(10.5, f64::from(i32::MAX) + HEIGHT, 10.5)
        );
        assert!(standing);
        assert_eq!(probes.get(), 25, "saturated ceiling cell re-probed");
    }

    #[test]
    fn the_ceiling_scan_probes_a_near_edge_saturated_cell_once() {
        // Cart five cells under the i32 top edge with a tall rider:
        // the ceiling scan runs 30 steps from `i32::MAX - 5`, so
        // its last 25 steps all saturate onto `[10, i32::MAX, 10]`.
        // That cell sits five above the cart cell — outside the
        // candidate cache box — so it used to be re-probed on every
        // saturated step. The candidate search touches 32 distinct
        // cells (eight offsets at each of `i32::MAX - 4` down to
        // `i32::MAX - 7`, empty cells reading the cell below), and
        // the ceiling column adds its six distinct cells
        // (`i32::MAX - 5` up to `i32::MAX`), none of them a
        // candidate cell, so the total is 32 + 6.
        let probes = Cell::new(0);
        let collision = |p: [i32; 3]| {
            probes.set(probes.get() + 1);
            flat(p)
        };
        let cart = Vec3::new(10.5, f64::from(i32::MAX - 5), 10.5);
        let (at, standing) = cart_dismount(cart, 0.0, false, 0.6, 28.8, collision, |_| false);
        assert_eq!(
            at,
            Vec3::new(10.5, f64::from(i32::MAX - 5) + HEIGHT, 10.5)
        );
        assert!(standing);
        assert_eq!(probes.get(), 38, "near-edge saturated cell re-probed");
    }

    #[test]
    fn saturated_offsets_do_not_reask_the_freedom_probe() {
        // Cart on the i32 east edge, yaw 0 (right = north): the
        // level offsets with dx = 1 saturate onto the dx = 0 cells,
        // so the eight level spots are only six distinct cells —
        // `(MAX, 9)` and `(MAX, 11)` each arise twice. Every level
        // spot has a floor on flat ground and the freedom probe
        // refuses them all; it must be asked once per distinct
        // spot, in first-occurrence order, not re-asked with
        // identical bounds (that probe is a world collision scan
        // in the caller). The one-above round has no floor and the
        // one-below cells are solid, so neither asks.
        let seen = RefCell::new(Vec::new());
        let edge = f64::from(i32::MAX);
        let inner = f64::from(i32::MAX - 1);
        let cart = Vec3::new(edge, 64.0, 10.5);
        let (at, standing) = cart_dismount(cart, 0.0, false, 0.6, 1.8, flat, |bounds| {
            seen.borrow_mut().push(bounds.min_position());
            false
        });
        assert_eq!(
            seen.into_inner(),
            vec![
                Vec3::new(edge + 0.5 - 0.3, 64.0, 9.5 - 0.3),
                Vec3::new(edge + 0.5 - 0.3, 64.0, 11.5 - 0.3),
                Vec3::new(inner + 0.5 - 0.3, 64.0, 9.5 - 0.3),
                Vec3::new(inner + 0.5 - 0.3, 64.0, 11.5 - 0.3),
                Vec3::new(edge + 0.5 - 0.3, 64.0, 10.5 - 0.3),
                Vec3::new(inner + 0.5 - 0.3, 64.0, 10.5 - 0.3),
            ]
        );
        assert_eq!(at, Vec3::new(edge, 64.0 + HEIGHT, 10.5));
        assert!(standing);
    }

    #[test]
    fn cached_cell_facts_keep_tall_floor_and_raised_ceiling() {
        // The cache stores only emptiness and the Y extrema, so
        // pin both extrema paths: a shape in the cell below whose
        // top reaches 1.5 floors the empty candidate above it at
        // 0.5 (not at the cell base), and a ceiling shape starting
        // at 0.25 within its cell ceilings at that raised point.
        let tall = VoxelShape::from_box(Aabb::new(Vec3::ZERO, Vec3::new(1.0, 1.5, 1.0))).unwrap();
        let collision = |p: [i32; 3]| if p == [10, 63, 9] { tall.clone() } else { flat(p) };
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 1.8, collision, |_| true);
        assert_eq!(at, Vec3::new(10.5, 64.5, 9.5));
        assert!(standing);

        let raised =
            VoxelShape::from_box(Aabb::new(Vec3::new(0.0, 0.25, 0.0), Vec3::new(1.0, 1.0, 1.0)))
                .unwrap();
        let collision = |p: [i32; 3]| {
            if p == [10, 65, 10] {
                raised.clone()
            } else {
                flat(p)
            }
        };
        let exact = 65.25 - (64.0 + HEIGHT);
        let (_, standing) = cart_dismount(CART, 0.0, false, 0.6, exact, collision, |_| false);
        assert!(standing);
        let (_, standing) =
            cart_dismount(CART, 0.0, false, 0.6, exact + 0.001, collision, |_| false);
        assert!(!standing);
    }

    #[test]
    fn a_below_spot_under_a_full_block_never_asks_the_freedom_probe() {
        // Right/north column: a slab one below the cart (floor
        // 63.5 for the below round) under a full block at cart
        // level. A 1.8-tall rider's bounds there reach 65.3,
        // overlapping that full block, so the freedom probe can
        // only refuse and must not be asked — it is a world
        // collision scan in the caller. The asks that remain are
        // the seven other level spots and the spot on top of the
        // full block in the one-above round, all refused, so the
        // rider still lands on the cart top.
        let collision = |p: [i32; 3]| {
            if p == [10, 63, 9] {
                slab()
            } else if p == [10, 64, 9] {
                VoxelShape::block()
            } else {
                flat(p)
            }
        };
        let seen = RefCell::new(Vec::new());
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 1.8, collision, |bounds| {
            seen.borrow_mut().push(bounds.min_position().y);
            false
        });
        let seen = seen.into_inner();
        assert_eq!(seen.len(), 8, "asks {seen:?}");
        assert!(!seen.contains(&63.5), "below spot asked: {seen:?}");
        assert_eq!(at, Vec3::new(10.5, 64.0 + HEIGHT, 10.5));
        assert!(standing);
        // The same column with the full block one cell higher
        // (empty at cart level, so the level spot has no floor
        // over the slab and the one-above spot's floor is the
        // block's own top): the below bounds still reach into
        // it, so the below spot is pruned by that cell instead,
        // leaving only the seven other level asks.
        let collision = |p: [i32; 3]| {
            if p == [10, 63, 9] {
                slab()
            } else if p == [10, 65, 9] {
                VoxelShape::block()
            } else {
                flat(p)
            }
        };
        let seen = RefCell::new(Vec::new());
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 1.8, collision, |bounds| {
            seen.borrow_mut().push(bounds.min_position().y);
            false
        });
        let seen = seen.into_inner();
        assert_eq!(seen.len(), 7, "asks {seen:?}");
        assert!(!seen.contains(&63.5), "below spot asked: {seen:?}");
        assert_eq!(at, Vec3::new(10.5, 64.0 + HEIGHT, 10.5));
        assert!(standing);
    }

    #[test]
    fn a_below_spot_under_a_partial_shape_still_asks() {
        // A top slab at cart level (Y extrema 0.5..1.0) over the
        // below slab: the below bounds reach into its Y range,
        // but a partial shape's extrema do not prove an X/Z
        // overlap, so the prune must not fire and the freedom
        // probe is still asked about the below spot (and refuses
        // it here, as it refuses every spot).
        let top_slab =
            VoxelShape::from_box(Aabb::new(Vec3::new(0.0, 0.5, 0.0), Vec3::new(1.0, 1.0, 1.0)))
                .unwrap();
        let collision = |p: [i32; 3]| {
            if p == [10, 63, 9] {
                slab()
            } else if p == [10, 64, 9] {
                top_slab.clone()
            } else {
                flat(p)
            }
        };
        let seen = RefCell::new(Vec::new());
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 1.8, collision, |bounds| {
            seen.borrow_mut().push(bounds.min_position().y);
            false
        });
        assert!(seen.into_inner().contains(&63.5), "below spot not asked");
        assert_eq!(at, Vec3::new(10.5, 64.0 + HEIGHT, 10.5));
        assert!(standing);
    }

    #[test]
    fn a_below_spot_under_a_full_height_pillar_still_asks() {
        // A half-width pillar at cart level spans the whole cell
        // height (Y extrema exactly 0..1, like a full block) but
        // does not fill the cell in X, so it is not `full` and
        // the below-round prune must not fire on the extrema
        // alone: the freedom probe is still asked about the
        // below spot (and refuses it here, as it refuses every
        // spot).
        let pillar =
            VoxelShape::from_box(Aabb::new(Vec3::ZERO, Vec3::new(0.5, 1.0, 1.0))).unwrap();
        let collision = |p: [i32; 3]| {
            if p == [10, 63, 9] {
                slab()
            } else if p == [10, 64, 9] {
                pillar.clone()
            } else {
                flat(p)
            }
        };
        let seen = RefCell::new(Vec::new());
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 1.8, collision, |bounds| {
            seen.borrow_mut().push(bounds.min_position().y);
            false
        });
        assert!(seen.into_inner().contains(&63.5), "below spot not asked");
        assert_eq!(at, Vec3::new(10.5, 64.0 + HEIGHT, 10.5));
        assert!(standing);
    }

    #[test]
    fn a_below_spot_exactly_touching_the_full_block_still_asks() {
        // Slab below, full block at cart level, but a 0.5-tall
        // rider on the slab top reaches exactly 64.0 — touching
        // the full block's bottom, not overlapping it — so the
        // below spot must still be asked, and accepted here.
        let collision = |p: [i32; 3]| {
            if p == [10, 63, 9] {
                slab()
            } else if p == [10, 64, 9] {
                VoxelShape::block()
            } else {
                flat(p)
            }
        };
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 0.5, collision, |bounds| {
            bounds.min_position().y == 63.5
        });
        assert_eq!(at, Vec3::new(10.5, 63.5, 9.5));
        assert!(standing);
    }

    #[test]
    fn a_below_spot_under_a_full_block_two_up_never_asks_the_freedom_probe() {
        // Right/north column: a slab one below the cart (floor
        // 63.5 for the below round), empty cells at cart level
        // and one above it, and a full block two above it. A
        // 3.8-tall rider's below bounds reach 67.3, overlapping
        // that full block, so the freedom probe can only refuse
        // and must not be asked — the prune used to stop at the
        // one-above cell and asked anyway. The asks that remain
        // are the seven other level spots (the north level spot
        // has no floor over the slab), all refused, so the rider
        // still lands on the cart top, and the two-up cell is
        // probed exactly once to prove the overlap.
        let probes_two_up = Cell::new(0);
        let collision = |p: [i32; 3]| {
            if p == [10, 66, 9] {
                probes_two_up.set(probes_two_up.get() + 1);
                VoxelShape::block()
            } else if p == [10, 63, 9] {
                slab()
            } else {
                flat(p)
            }
        };
        let seen = RefCell::new(Vec::new());
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 3.8, collision, |bounds| {
            seen.borrow_mut().push(bounds.min_position().y);
            false
        });
        let seen = seen.into_inner();
        assert_eq!(seen.len(), 7, "asks {seen:?}");
        assert!(!seen.contains(&63.5), "below spot asked: {seen:?}");
        assert_eq!(probes_two_up.get(), 1, "two-up cell probes");
        assert_eq!(at, Vec3::new(10.5, 64.0 + HEIGHT, 10.5));
        assert!(standing);
        // Exactly touching the two-up block's bottom (a 2.5-tall
        // rider on the slab top reaches exactly 66.0) is not an
        // overlap: the below spot must still be asked and
        // accepted here, and the two-up cell is not even probed,
        // so an ordinary-height rider pays nothing for the prune.
        let probes_two_up = Cell::new(0);
        let collision = |p: [i32; 3]| {
            if p == [10, 66, 9] {
                probes_two_up.set(probes_two_up.get() + 1);
                VoxelShape::block()
            } else if p == [10, 63, 9] {
                slab()
            } else {
                flat(p)
            }
        };
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 2.5, collision, |bounds| {
            bounds.min_position().y == 63.5
        });
        assert_eq!(at, Vec3::new(10.5, 63.5, 9.5));
        assert!(standing);
        assert_eq!(probes_two_up.get(), 0, "touching rider probed two-up");
    }

    #[test]
    fn a_below_spot_under_a_full_block_three_up_never_asks_the_freedom_probe() {
        // Right/north column: a slab one below the cart (floor
        // 63.5 for the below round), empty cells at cart level
        // through two above it, and a full block three above it.
        // A 4.8-tall rider's below bounds reach 68.3, overlapping
        // that full block, so the freedom probe can only refuse
        // and must not be asked — the prune used to stop at the
        // two-above cell and asked anyway. The asks that remain
        // are the seven other level spots (the north level spot
        // has no floor over the slab), all refused, so the rider
        // still lands on the cart top, and the three-up cell is
        // probed exactly once to prove the overlap.
        let probes_three_up = Cell::new(0);
        let collision = |p: [i32; 3]| {
            if p == [10, 67, 9] {
                probes_three_up.set(probes_three_up.get() + 1);
                VoxelShape::block()
            } else if p == [10, 63, 9] {
                slab()
            } else {
                flat(p)
            }
        };
        let seen = RefCell::new(Vec::new());
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 4.8, collision, |bounds| {
            seen.borrow_mut().push(bounds.min_position().y);
            false
        });
        let seen = seen.into_inner();
        assert_eq!(seen.len(), 7, "asks {seen:?}");
        assert!(!seen.contains(&63.5), "below spot asked: {seen:?}");
        assert_eq!(probes_three_up.get(), 1, "three-up cell probes");
        assert_eq!(at, Vec3::new(10.5, 64.0 + HEIGHT, 10.5));
        assert!(standing);
        // Exactly touching the three-up block's bottom (a 3.5-tall
        // rider on the slab top reaches exactly 67.0) is not an
        // overlap: the below spot must still be asked and
        // accepted here, and the three-up cell is not even
        // probed, so a shorter rider pays nothing for the prune.
        let probes_three_up = Cell::new(0);
        let collision = |p: [i32; 3]| {
            if p == [10, 67, 9] {
                probes_three_up.set(probes_three_up.get() + 1);
                VoxelShape::block()
            } else if p == [10, 63, 9] {
                slab()
            } else {
                flat(p)
            }
        };
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 3.5, collision, |bounds| {
            bounds.min_position().y == 63.5
        });
        assert_eq!(at, Vec3::new(10.5, 63.5, 9.5));
        assert!(standing);
        assert_eq!(probes_three_up.get(), 0, "touching rider probed three-up");
    }

    #[test]
    fn an_empty_shape_with_retained_extrema_floors_but_never_ceilings() {
        // An empty shape can retain a bounded axis range: this one
        // occupies nothing, yet its Y extrema are 0.0..1.5. The
        // cached facts must keep that maximum (the floor rule
        // reads it for the cell below a candidate) while the
        // minimum stays unobservable (the ceiling scan skips
        // empty shapes), which is what lets `CellShape::of` skip
        // reading the minimum for empty cells.
        let retained = VoxelShape::from_grid(
            [vec![0.0, 1.0], vec![0.0, 1.5], vec![0.0, 1.0]],
            &[false],
        )
        .unwrap()
        .with_discrete_bounds([0, 0, 0], [1, 1, 1])
        .unwrap();
        assert!(retained.is_empty());
        assert_eq!(retained.min(Axis::Y), 0.0);
        assert_eq!(retained.max(Axis::Y), 1.5);
        // Under the first (right/north) candidate: the candidate
        // cell is empty, so its floor is the retained maximum
        // reaching 0.5 into it, exactly like a tall shape's top.
        let collision = |p: [i32; 3]| {
            if p == [10, 63, 9] {
                retained.clone()
            } else {
                flat(p)
            }
        };
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 1.8, collision, |_| true);
        assert_eq!(at, Vec3::new(10.5, 64.5, 9.5));
        assert!(standing);
        // In the ceiling column under a full block: the retained
        // minimum (65.0 in world terms) must not ceiling the
        // rider, and the scan must not stop at the empty cell
        // either — the block above it ceilings at 66.0, so a
        // 1.2-tall rider stands (64.7 + 1.2 <= 66.0) and a
        // 1.8-tall rider does not.
        let collision = |p: [i32; 3]| {
            if p == [10, 65, 10] {
                retained.clone()
            } else if p == [10, 66, 10] {
                VoxelShape::block()
            } else {
                flat(p)
            }
        };
        let (at, standing) = cart_dismount(CART, 0.0, false, 0.6, 1.2, collision, |_| false);
        assert_eq!(at, Vec3::new(10.5, 64.0 + HEIGHT, 10.5));
        assert!(standing);
        let (_, standing) = cart_dismount(CART, 0.0, false, 0.6, 1.8, collision, |_| false);
        assert!(!standing);
    }
}
