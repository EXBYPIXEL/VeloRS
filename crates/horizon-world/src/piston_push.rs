//! `PistonMovingBlockEntity.moveCollidedEntities`, `moveStuckEntities` and
//! `fixEntityWithinPistonBase` over immutable geometry.
//!
//! Entity storage, the moving entities themselves and the blocks they collide
//! with belong to the caller: these functions decide *how far* an entity is
//! pushed, which is the part that must match vanilla to the bit. The movement
//! they describe is an `Entity.move(MoverType.PISTON, …)`, so the caller still
//! applies it through its own collision resolution and per-tick piston limit.
//!
//! Live production callers (grepped 2026-12-17): `collided_amount`,
//! `sticky_area`, `sticky_entity_selected`, `fix_within_piston_base` and
//! `bounce_velocity` from the root crate's piston entity push, plus
//! `bedrock_ignores_push` from its mob loop. `movement_search_area` and
//! `uses_moved_state` have no caller outside this module's tests yet and
//! are not live; the remaining helpers are module-private.
use crate::{level::data::PushReaction, piston_shape::MovingPistonState};
use horizon_core::{
    geometry::{Aabb, Direction, Vec3},
    position::BlockPos,
};

/// `PistonMovingBlockEntity.PUSH_OFFSET`.
const PUSH_OFFSET: f64 = 0.01;

/// `PistonMovingBlockEntity.getExtendedProgress`: where along its travel the
/// moved block is, in blocks (negative before it starts, 0 when it arrives).
fn extended_progress(piston: MovingPistonState, progress: f32) -> f32 {
    if piston.extending {
        progress - 1.0
    } else {
        1.0 - progress
    }
}

/// `Direction.getAxisDirection().getStep()`.
fn step_along(direction: Direction) -> i32 {
    match direction {
        Direction::East | Direction::Up | Direction::South => 1,
        Direction::West | Direction::Down | Direction::North => -1,
    }
}

/// `Direction.getStepX/Y/Z` as a vector.
fn step_vector(direction: Direction) -> Vec3 {
    let [x, y, z] = direction.normal();
    Vec3::new(f64::from(x), f64::from(y), f64::from(z))
}

/// `PistonMath.getMovementArea`: the moved block's whole box widened by
/// `amount` of further travel along `direction`'s axis (`min + low` to
/// `max + high` on that axis), not just the slab ahead of its leading
/// face. The leading face is the same either way, so [`get_movement`]
/// amounts are unchanged for an entity reaching it, but the widened box
/// also intersects an entity embedded inside the moved block without
/// reaching that face, which vanilla still pushes by the full travel.
fn movement_area(aabb: Aabb, direction: Direction, amount: f64) -> Aabb {
    let delta = amount * f64::from(step_along(direction));
    let low = delta.min(0.0);
    let high = delta.max(0.0);
    let (min, max) = (aabb.min_position(), aabb.max_position());
    match direction {
        Direction::West | Direction::East => Aabb::new(
            Vec3::new(min.x + low, min.y, min.z),
            Vec3::new(max.x + high, max.y, max.z),
        ),
        Direction::Down | Direction::Up => Aabb::new(
            Vec3::new(min.x, min.y + low, min.z),
            Vec3::new(max.x, max.y + high, max.z),
        ),
        Direction::North | Direction::South => Aabb::new(
            Vec3::new(min.x, min.y, min.z + low),
            Vec3::new(max.x, max.y, max.z + high),
        ),
    }
}

/// `PistonMovingBlockEntity.moveByPositionAndProgress`: a box moved to the
/// block position and on to where the moved block currently is.
fn move_by_position_and_progress(pos: BlockPos, aabb: Aabb, piston: MovingPistonState) -> Aabb {
    let current = f64::from(extended_progress(piston, piston.progress));
    let step = step_vector(piston.direction);
    aabb.move_by(Vec3::new(
        f64::from(pos.x) + current * step.x,
        f64::from(pos.y) + current * step.y,
        f64::from(pos.z) + current * step.z,
    ))
}

/// `PistonMovingBlockEntity.getMovement`: how far `entity` stands inside the
/// block it must be pushed out of, measured along `movement`'s axis.
fn get_movement(block: Aabb, movement: Direction, entity: Aabb) -> f64 {
    let (bmin, bmax) = (block.min_position(), block.max_position());
    let (emin, emax) = (entity.min_position(), entity.max_position());
    match movement {
        Direction::East => bmax.x - emin.x,
        Direction::West => emax.x - bmin.x,
        Direction::Up => bmax.y - emin.y,
        Direction::Down => emax.y - bmin.y,
        Direction::South => bmax.z - emin.z,
        Direction::North => emax.z - bmin.z,
    }
}

/// `moveCollidedEntities`' inner loop: the furthest any of the moved block's
/// boxes reaches into `entity`, capped at the progress delta, plus
/// [`PUSH_OFFSET`]. `0.0` when the block does not touch the entity.
pub fn collided_amount(
    boxes: &[Aabb],
    pos: BlockPos,
    piston: MovingPistonState,
    new_progress: f32,
    movement: Direction,
    entity: Aabb,
) -> f64 {
    // Horizon never passes an independent movement direction:
    // `movementDirection` is the facing while extending and its
    // opposite while retracting (a sticky pull travels back
    // toward the base). A mismatched `movement` sweeps the slab
    // off the wrong face -- sideways, or back the way the block
    // came -- and the caller applies the returned amount along
    // that same wrong direction, shoving the entity along an
    // axis the block never travels. No vanilla state produces
    // it, so it pushes nothing.
    let expected_movement = if piston.extending {
        piston.direction
    } else {
        piston.direction.opposite()
    };
    if movement != expected_movement {
        return 0.0;
    }
    // Horizon's tick caps travel at arrival:
    // `newProgress = min(progress + 0.5, 1.0)` while progress < 1,
    // and a landed block (progress >= 1) pushes nothing more. An
    // overshooting `new_progress` must not widen the swept slab
    // past the destination cell or inflate the amount: an entity
    // standing beyond where the block lands would be caught and
    // shoved by travel the block never makes. The same cap bounds
    // one call to one tick's travel: `progress 0 -> new 1.0` is
    // two ticks, and sweeping it at once would catch entities a
    // full block ahead and return up to `1.0 + PUSH_OFFSET` in a
    // single tick. Progress itself lives in `[0, 1]`; a negative
    // progress would place the moved block behind its start cell
    // and sweep entities there. The finite check comes first so
    // the clamp cannot turn infinity into arrival (non-finite
    // travel pushes nothing, as before).
    if !new_progress.is_finite() || !piston.progress.is_finite() || piston.progress < 0.0 {
        return 0.0;
    }
    let delta_progress =
        f64::from(new_progress.min(piston.progress + 0.5).min(1.0) - piston.progress);
    // Horizon's tick only calls this with a strictly greater
    // `newProgress` (`min(progress + 0.5, 1.0)` while progress < 1).
    // With no travel the swept slab degenerates to the leading-face
    // plane and the maths below would still return `PUSH_OFFSET`
    // for an entity straddling that plane; with rewound progress it
    // returns a negative amount, which the caller would apply as a
    // backwards displacement. No travel, no push. Written as a
    // finite-and-positive test so non-finite travel is rejected
    // too: NaN slips past `delta <= 0.0`, and `f64::min`/`max`
    // then ignore it below, which would still push by the
    // penetration amount plus `PUSH_OFFSET`; an infinite delta
    // would return an infinite amount.
    if !delta_progress.is_finite() || delta_progress <= 0.0 {
        return 0.0;
    }
    let mut delta: f64 = 0.0;
    for block in boxes {
        let moving = movement_area(
            move_by_position_and_progress(pos, *block, piston),
            movement,
            delta_progress,
        );
        if moving.intersects(entity) {
            delta = delta.max(get_movement(moving, movement, entity));
            if delta >= delta_progress {
                break;
            }
        }
    }
    if delta <= 0.0 {
        return 0.0;
    }
    delta.min(delta_progress) + PUSH_OFFSET
}

/// The box `level.getEntities` searches for a push: the moved block's own box
/// widened by the slab it is about to sweep.
///
/// Same travel guards as [`collided_amount`]: Horizon's delta is one
/// tick's finite progress step (`min(progress + 0.5, 1.0) - progress`,
/// in `(0, 0.5]`). A negative delta sweeps the slab behind the
/// leading face, so the union would search entities behind the block
/// that it never travels toward; an infinite delta widens the search
/// without bound. No (or non-finite) travel searches the block's own
/// box only, and a larger finite delta is capped at one tick, so the
/// search never reaches past where this tick's sweep can push.
pub fn movement_search_area(block_box: Aabb, movement: Direction, delta_progress: f64) -> Aabb {
    if !delta_progress.is_finite() || delta_progress <= 0.0 {
        return block_box;
    }
    movement_area(block_box, movement, delta_progress.min(0.5)).union_bounds(block_box)
}

/// `moveStuckEntities`: the box of standing entities a moving honey block drags
/// with it. `sticky_top` is the moved state's top collision height.
///
/// Horizon guards the whole drag with `direction.getAxis() != Axis.Y`:
/// a vertically moving honey block carries standing entities through
/// `moveCollidedEntities` alone, never through this drag as well.
/// The production caller applies both phases per record, so without
/// the guard a vertical honey move displaced a standing entity
/// twice (collided amount plus the full progress delta, capped only
/// by the shared per-tick limiter). The axis is the same for the
/// facing and the movement direction (they differ only in sign on a
/// sticky pull), so the facing carried by `piston` decides it. A
/// vertical move therefore yields the empty area (both corners at
/// infinity, which [`Aabb::intersects`] and the x/z position test
/// never match), and [`sticky_entity_selected`] selects nothing
/// for it. A merely degenerate box at `pos` would not do: a point
/// strictly inside an entity box still intersects it.
///
/// The same empty area covers geometry Horizon never produces, as
/// in [`collided_amount`]'s progress guards: progress lives in
/// `[0, 1]`, so a value outside it (or non-finite) would shift the
/// drag area off the honey block's actual travel and select an
/// entity standing where the block never is; likewise `sticky_top`
/// is a collision-shape top inside the block, so a negative value
/// would stretch the area into a column reaching entities below
/// the block and a value past the area's own top would invert it.
pub fn sticky_area(pos: BlockPos, piston: MovingPistonState, sticky_top: f64) -> Aabb {
    if matches!(piston.direction, Direction::Up | Direction::Down)
        || !(0.0..=1.0).contains(&piston.progress)
        || !(0.0..=1.500_001_000_000_000_1).contains(&sticky_top)
    {
        let empty = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
        return Aabb::new(empty, empty);
    }
    let area = Aabb::new(
        Vec3::new(0.0, sticky_top, 0.0),
        Vec3::new(1.0, 1.500_001_000_000_000_1, 1.0),
    );
    move_by_position_and_progress(pos, area, piston)
}

/// `PistonMovingBlockEntity.matchesStickyCritera`.
fn matches_sticky_criteria(
    area: Aabb,
    reaction: PushReaction,
    on_ground: bool,
    supported_by_piston: bool,
    entity_position: Vec3,
) -> bool {
    if reaction != PushReaction::PushPull || !on_ground {
        return false;
    }
    // The empty area `sticky_area` returns for a vertical move (both
    // corners at infinity) selects nothing, supported or not: the
    // supported bypass below must not resurrect it. Every axis is
    // checked, not just x: an area finite in x but unbounded in z
    // passes the position test below for an entity arbitrarily far
    // along z, and one unbounded in y intersects (and so selects)
    // an entity nowhere near the honey block's height. No area
    // `sticky_area` produces is unbounded on only some axes, so
    // any non-finite corner is geometry Horizon never makes.
    let (min, max) = (area.min_position(), area.max_position());
    if !min.x.is_finite()
        || !min.y.is_finite()
        || !min.z.is_finite()
        || !max.x.is_finite()
        || !max.y.is_finite()
        || !max.z.is_finite()
    {
        return false;
    }
    if supported_by_piston {
        return true;
    }
    entity_position.x >= min.x
        && entity_position.x <= max.x
        && entity_position.z >= min.z
        && entity_position.z <= max.z
}

/// The level query intersects the sticky box before applying the predicate.
pub fn sticky_entity_selected(
    area: Aabb,
    bounds: Aabb,
    reaction: PushReaction,
    on_ground: bool,
    supported_by_piston: bool,
    position: Vec3,
) -> bool {
    area.intersects(bounds)
        && matches_sticky_criteria(area, reaction, on_ground, supported_by_piston, position)
}

/// `fixEntityWithinPistonBase`: a retracting source piston drags an entity that
/// is still inside the piston's own block out along the opposite of `movement`.
/// The returned distance is measured along that opposite direction.
pub fn fix_within_piston_base(
    pos: BlockPos,
    entity: Aabb,
    movement: Direction,
    delta_progress: f64,
) -> Option<f64> {
    // Same no-travel guard as `collided_amount`: without retraction
    // progress there is nothing to drag the entity out with, and a
    // negative delta would drag it the wrong way. Non-finite travel
    // is rejected too: a NaN delta slips past `delta <= 0.0`, and
    // `f64::min` then ignores it below, which would drag the entity
    // by the full penetration amount; an infinite delta passes
    // `delta > 0.0` and `delta.min(infinity)` likewise drags by the
    // full penetration plus the offset in one tick, where Horizon's
    // delta is the finite progress step (`newProgress - progress`).
    if !delta_progress.is_finite() || delta_progress <= 0.0 {
        return None;
    }
    // One tick's retraction is at most the same 0.5 progress step
    // as in `collided_amount`: a larger finite delta (which the
    // guard above lets through, unlike infinity) would otherwise
    // drag a deeply stuck entity out by its full penetration
    // plus the offset in a single tick.
    let delta_progress = delta_progress.min(0.5);
    let block = Aabb::unit_cube(Vec3::from_block(pos));
    if !entity.intersects(block) {
        return None;
    }
    let opposite = movement.opposite();
    let delta = get_movement(block, opposite, entity) + PUSH_OFFSET;
    let intersected = entity.intersect(block);
    let delta_intersected = get_movement(block, opposite, intersected) + PUSH_OFFSET;
    // As deep inside as the block allows: it is stuck in the base itself, so it
    // leaves along with the retraction.
    if (delta - delta_intersected).abs() < PUSH_OFFSET {
        Some(delta.min(delta_progress) + PUSH_OFFSET)
    } else {
        None
    }
}

/// `PistonMovingBlockEntity.getCollisionRelatedBlockState` uses the moved state
/// unless a source piston is retracting, where it shows a piston head instead.
/// The state itself comes from [`PistonBlockBindings::collision_related_state`].
///
/// [`PistonBlockBindings::collision_related_state`]:
///     crate::piston_shape::PistonBlockBindings::collision_related_state
pub fn uses_moved_state(piston: MovingPistonState) -> bool {
    piston.extending || !piston.source
}

/// `moveCollidedEntities`' slime bounce: a slime block sets the velocity along
/// the movement axis to that direction's step, leaving the other axes.
pub fn bounce_velocity(movement: Direction, velocity: Vec3) -> Vec3 {
    let mut velocity = velocity;
    match movement {
        Direction::East => velocity.x = 1.0,
        Direction::West => velocity.x = -1.0,
        Direction::Up => velocity.y = 1.0,
        Direction::Down => velocity.y = -1.0,
        Direction::South => velocity.z = 1.0,
        Direction::North => velocity.z = -1.0,
    }
    velocity
}

/// `Entity.getPistonPushReaction() == PushReaction.IGNORE_ENTITY`.
///
/// `Marker`, `Interaction`, `Display`, `AreaEffectCloud` and
/// `OminousItemSpawner` return `IGNORE_ENTITY`, and an armor stand does when it
/// is a marker. Horizon gives those kinds no pushed body, so a caller that has
/// no box to push never reaches the maths above; this names the predicate for
/// the kinds that do have one.
fn ignores_push(marker: bool) -> bool {
    marker
}

/// Bedrock-boundary form of Horizon's `IGNORE_ENTITY` predicate.
///
/// The Bedrock server stores entity kinds as bare short names (occasionally
/// carrying the `minecraft:` namespace), rather than as Horizon entity
/// classes.  This is therefore the single name-to-reaction owner for the
/// production piston loop: `Marker`, `Interaction`, the three `Display`
/// kinds, `AreaEffectCloud` and `OminousItemSpawner` always ignore piston
/// pushes, while an armor stand does so only in its marker form.  A foreign
/// namespace is deliberately not treated as a vanilla kind.
pub fn bedrock_ignores_push(short: &str, armor_stand_marker: bool) -> bool {
    // One match on the whole name instead of stripping the
    // namespace and then scanning the remainder for a second
    // colon: the accepted set is exactly the bare names and
    // their `minecraft:` forms, so a foreign namespace
    // (`example:marker`) or a doubled one
    // (`minecraft:minecraft:marker`) matches no arm. This runs
    // per entity in the production piston loop, so it should
    // not walk the string twice before deciding.
    match short {
        "marker"
        | "minecraft:marker"
        | "interaction"
        | "minecraft:interaction"
        | "text_display"
        | "minecraft:text_display"
        | "block_display"
        | "minecraft:block_display"
        | "item_display"
        | "minecraft:item_display"
        | "area_effect_cloud"
        | "minecraft:area_effect_cloud"
        | "ominous_item_spawner"
        | "minecraft:ominous_item_spawner" => true,
        "armor_stand" | "minecraft:armor_stand" => ignores_push(armor_stand_marker),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit() -> Aabb {
        Aabb::new(Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 1.0, 1.0))
    }

    fn moving(direction: Direction, extending: bool, progress: f32) -> MovingPistonState {
        MovingPistonState {
            moved_state: crate::registry::BlockStateId(0),
            direction,
            extending,
            source: false,
            progress,
            previous_progress: progress,
        }
    }

    /// `getMovementArea` widens the whole box by the travel along the
    /// movement axis: the trailing face stays where the block is and
    /// only the leading face advances.
    #[test]
    fn movement_area_widens_the_whole_box() {
        let east = movement_area(unit(), Direction::East, 0.5);
        assert_eq!(east.min_position(), Vec3::new(0.0, 0.0, 0.0));
        assert_eq!(east.max_position(), Vec3::new(1.5, 1.0, 1.0));

        let west = movement_area(unit(), Direction::West, 0.5);
        assert_eq!(west.min_position(), Vec3::new(-0.5, 0.0, 0.0));
        assert_eq!(west.max_position(), Vec3::new(1.0, 1.0, 1.0));

        let up = movement_area(unit(), Direction::Up, 0.5);
        assert_eq!(up.min_position(), Vec3::new(0.0, 0.0, 0.0));
        assert_eq!(up.max_position(), Vec3::new(1.0, 1.5, 1.0));

        let north = movement_area(unit(), Direction::North, 0.5);
        assert_eq!(north.min_position(), Vec3::new(0.0, 0.0, -0.5));
        assert_eq!(north.max_position(), Vec3::new(1.0, 1.0, 1.0));
    }

    /// A negative amount widens the trailing side instead.
    #[test]
    fn movement_area_follows_a_negative_amount() {
        let area = movement_area(unit(), Direction::East, -0.5);
        assert_eq!(area.min_position(), Vec3::new(-0.5, 0.0, 0.0));
        assert_eq!(area.max_position(), Vec3::new(1.0, 1.0, 1.0));
    }

    /// The arm of a piston at the origin: the block entity sits in the block it
    /// pushes into, and at progress 0 its shape is still a block back.
    const ARM: BlockPos = BlockPos::new(1, 0, 0);

    /// An entity in the way is pushed the progress delta, plus the push offset;
    /// here it hangs 0.6 into the slab and the delta caps it at 0.5.
    #[test]
    fn a_collided_entity_moves_the_progress_delta() {
        let piston = moving(Direction::East, true, 0.0);
        let entity = Aabb::new(Vec3::new(0.9, 0.0, 0.2), Vec3::new(1.5, 1.8, 0.8));
        let amount = collided_amount(&[unit()], ARM, piston, 0.5, Direction::East, entity);
        assert!((amount - (0.5 + PUSH_OFFSET)).abs() < 1.0e-12, "{amount}");
    }

    /// The delta is not a floor: an entity barely nicking the slab moves by only
    /// what it is owed, plus the offset.
    #[test]
    fn a_grazed_entity_moves_only_what_it_overlaps() {
        let piston = moving(Direction::East, true, 0.0);
        let entity = Aabb::new(Vec3::new(1.4, 0.0, 0.2), Vec3::new(2.0, 1.8, 0.8));
        let amount = collided_amount(&[unit()], ARM, piston, 0.5, Direction::East, entity);
        assert!((amount - (0.1 + PUSH_OFFSET)).abs() < 1.0e-12, "{amount}");
    }

    /// An entity embedded inside the moved block, never reaching its
    /// leading face, is still pushed the full travel: vanilla's
    /// movement area is the whole widened box, so it intersects the
    /// entity where a leading-face slab (x 1.0..1.5 here) would miss
    /// it entirely and return `0.0`. Same on a sticky pull west.
    #[test]
    fn an_entity_embedded_in_the_moved_block_is_pushed() {
        let extending = moving(Direction::East, true, 0.0);
        // Moved block spans x 0..1 at progress 0; entity inside it.
        let embedded = Aabb::new(Vec3::new(0.2, 0.0, 0.2), Vec3::new(0.8, 1.8, 0.8));
        let amount = collided_amount(&[unit()], ARM, extending, 0.5, Direction::East, embedded);
        assert!((amount - (0.5 + PUSH_OFFSET)).abs() < 1.0e-12, "{amount}");
        // Retracting east-facing at progress 0: block spans x 2..3,
        // travel is west, entity embedded in it.
        let retracting = moving(Direction::East, false, 0.0);
        let embedded = Aabb::new(Vec3::new(2.2, 0.0, 0.2), Vec3::new(2.8, 1.8, 0.8));
        let amount = collided_amount(&[unit()], ARM, retracting, 0.5, Direction::West, embedded);
        assert!((amount - (0.5 + PUSH_OFFSET)).abs() < 1.0e-12, "{amount}");
    }

    /// No travel, no push: equal progress must not yield the push
    /// offset for an entity straddling the leading face, and rewound
    /// progress must not yield a backwards (negative) amount. The
    /// retracting-base drag likewise needs actual retraction.
    #[test]
    fn no_travel_pushes_nothing() {
        let entity = Aabb::new(Vec3::new(0.9, 0.0, 0.2), Vec3::new(1.5, 1.8, 0.8));
        let still = moving(Direction::East, true, 0.5);
        assert_eq!(
            collided_amount(&[unit()], ARM, still, 0.5, Direction::East, entity),
            0.0
        );
        assert_eq!(
            collided_amount(&[unit()], ARM, still, 0.0, Direction::East, entity),
            0.0
        );
        let stuck = Aabb::new(Vec3::new(0.75, 0.0, 0.2), Vec3::new(1.35, 1.8, 0.8));
        assert_eq!(
            fix_within_piston_base(BlockPos::new(0, 0, 0), stuck, Direction::West, 0.0),
            None
        );
        assert_eq!(
            fix_within_piston_base(BlockPos::new(0, 0, 0), stuck, Direction::West, -0.5),
            None
        );
        // A NaN delta is no travel either: it must not fall through
        // to `f64::min` (which ignores NaN) and drag by penetration.
        assert_eq!(
            fix_within_piston_base(BlockPos::new(0, 0, 0), stuck, Direction::West, f64::NAN),
            None
        );
        // Nor is an infinite delta: it passes `delta > 0.0`, and
        // `delta.min(infinity)` would drag by the full penetration
        // plus the offset instead of one tick's progress step.
        assert_eq!(
            fix_within_piston_base(
                BlockPos::new(0, 0, 0),
                stuck,
                Direction::West,
                f64::INFINITY
            ),
            None
        );
    }

    /// Non-finite travel pushes nothing: a NaN progress (on either
    /// side of the delta) must not fall through to `f64::min`/`max`
    /// (which ignore NaN) and push by penetration plus the offset,
    /// and an infinite delta must not return an infinite amount.
    #[test]
    fn non_finite_travel_pushes_nothing() {
        let entity = Aabb::new(Vec3::new(0.9, 0.0, 0.2), Vec3::new(1.5, 1.8, 0.8));
        let piston = moving(Direction::East, true, 0.0);
        assert_eq!(
            collided_amount(&[unit()], ARM, piston, f32::NAN, Direction::East, entity),
            0.0
        );
        assert_eq!(
            collided_amount(&[unit()], ARM, piston, f32::INFINITY, Direction::East, entity),
            0.0
        );
        let nan_progress = moving(Direction::East, true, f32::NAN);
        assert_eq!(
            collided_amount(&[unit()], ARM, nan_progress, 0.5, Direction::East, entity),
            0.0
        );
        // Control: the same setup with finite travel still pushes.
        assert!(
            collided_amount(&[unit()], ARM, piston, 0.5, Direction::East, entity) > 0.0
        );
    }

    /// Travel caps at arrival (`min(progress + 0.5, 1.0)`): an
    /// overshooting `new_progress` sweeps only to the destination
    /// cell, so it neither inflates the amount nor catches an
    /// entity standing beyond where the block lands, and a block
    /// already landed pushes nothing however far past 1.0 the
    /// caller reports.
    #[test]
    fn overshooting_progress_stops_at_arrival() {
        // Halfway east into ARM: the block spans x 0.5..1.5 and
        // the remaining travel sweeps the slab x 1.5..2.0.
        let piston = moving(Direction::East, true, 0.5);
        let grazed = Aabb::new(Vec3::new(1.9, 0.0, 0.2), Vec3::new(2.5, 1.8, 0.8));
        let at_arrival = collided_amount(&[unit()], ARM, piston, 1.0, Direction::East, grazed);
        assert!((at_arrival - (0.1 + PUSH_OFFSET)).abs() < 1.0e-12, "{at_arrival}");
        assert_eq!(
            collided_amount(&[unit()], ARM, piston, 1.5, Direction::East, grazed),
            at_arrival
        );
        // Beyond the landing cell: only the unclamped slab
        // (x 1.5..2.5) would reach this entity.
        let beyond = Aabb::new(Vec3::new(2.1, 0.0, 0.2), Vec3::new(2.7, 1.8, 0.8));
        assert_eq!(
            collided_amount(&[unit()], ARM, piston, 1.5, Direction::East, beyond),
            0.0
        );
        // Already landed: no further travel, no push.
        let landed = moving(Direction::East, true, 1.0);
        assert_eq!(
            collided_amount(&[unit()], ARM, landed, 1.5, Direction::East, grazed),
            0.0
        );
    }

    /// One call is one tick (`min(progress + 0.5, 1.0)`): reporting
    /// the whole move at once neither sweeps a full block nor
    /// returns more than one tick's travel plus the offset, and a
    /// negative progress (block behind its start cell) pushes
    /// nothing. The retracting-base drag is likewise capped at
    /// one tick's 0.5 step however large a finite delta is given.
    #[test]
    fn one_call_travels_at_most_one_tick() {
        let piston = moving(Direction::East, true, 0.0);
        let entity = Aabb::new(Vec3::new(0.9, 0.0, 0.2), Vec3::new(1.5, 1.8, 0.8));
        let one_tick = collided_amount(&[unit()], ARM, piston, 0.5, Direction::East, entity);
        assert_eq!(
            collided_amount(&[unit()], ARM, piston, 1.0, Direction::East, entity),
            one_tick
        );
        // Beyond the half-block slab (x 1.0..1.5): only an uncapped
        // full-block sweep would reach this entity.
        let ahead = Aabb::new(Vec3::new(1.6, 0.0, 0.2), Vec3::new(2.2, 1.8, 0.8));
        assert_eq!(
            collided_amount(&[unit()], ARM, piston, 1.0, Direction::East, ahead),
            0.0
        );
        let negative = moving(Direction::East, true, -0.5);
        assert_eq!(
            collided_amount(&[unit()], ARM, negative, 0.0, Direction::East, entity),
            0.0
        );
        // Deeply stuck in the base: penetration alone would allow
        // 0.91, one tick allows 0.51.
        let stuck = Aabb::new(Vec3::new(0.1, 0.0, 0.2), Vec3::new(0.7, 1.8, 0.8));
        let capped = fix_within_piston_base(BlockPos::new(0, 0, 0), stuck, Direction::West, 0.5)
            .expect("stuck in the base");
        assert!((capped - (0.5 + PUSH_OFFSET)).abs() < 1.0e-12, "{capped}");
        assert_eq!(
            fix_within_piston_base(BlockPos::new(0, 0, 0), stuck, Direction::West, 10.0),
            Some(capped)
        );
    }

    /// The movement direction is not free: it is the facing while
    /// extending and its opposite while retracting. A mismatched
    /// direction must not sweep a slab off another face and shove
    /// the entity along an axis the block never travels (an
    /// eastward-extending piston reporting `Up` used to return
    /// 0.31 for the entity above it, and reporting `West` pushed
    /// the entity behind it further west).
    #[test]
    fn a_mismatched_movement_direction_pushes_nothing() {
        let extending = moving(Direction::East, true, 0.0);
        // Above the moved block (which spans x 0..1 at progress 0):
        // only the wrong-axis `Up` slab (y 1..1.5) reaches it.
        let above = Aabb::new(Vec3::new(0.2, 1.2, 0.2), Vec3::new(0.8, 2.0, 0.8));
        assert_eq!(
            collided_amount(&[unit()], ARM, extending, 0.5, Direction::Up, above),
            0.0
        );
        // Behind the moved block: only the backwards `West` slab
        // (x -0.5..0) reaches it.
        let behind = Aabb::new(Vec3::new(-0.4, 0.0, 0.2), Vec3::new(0.2, 1.8, 0.8));
        assert_eq!(
            collided_amount(&[unit()], ARM, extending, 0.5, Direction::West, behind),
            0.0
        );
        // Retracting east-facing (sticky pull): travel is `West`,
        // so reporting the facing itself must not push east. The
        // block spans x 2..3 at progress 0; only the wrong `East`
        // slab (x 3..3.5) reaches this entity.
        let retracting = moving(Direction::East, false, 0.0);
        let east = Aabb::new(Vec3::new(2.9, 0.0, 0.2), Vec3::new(3.5, 1.8, 0.8));
        assert_eq!(
            collided_amount(&[unit()], ARM, retracting, 0.5, Direction::East, east),
            0.0
        );
        // Controls: the derived directions still push -- east
        // while extending, west on the pull (slab x 1.5..2).
        let ahead = Aabb::new(Vec3::new(0.9, 0.0, 0.2), Vec3::new(1.5, 1.8, 0.8));
        assert!(
            collided_amount(&[unit()], ARM, extending, 0.5, Direction::East, ahead) > 0.0
        );
        let pulled_into = Aabb::new(Vec3::new(1.6, 0.0, 0.2), Vec3::new(2.2, 1.8, 0.8));
        assert!(
            collided_amount(&[unit()], ARM, retracting, 0.5, Direction::West, pulled_into)
                > 0.0
        );
    }

    /// Clear of the block, nothing moves.
    #[test]
    fn an_entity_out_of_the_way_is_left_alone() {
        let piston = moving(Direction::East, true, 0.0);
        let entity = Aabb::new(Vec3::new(3.0, 0.0, 0.2), Vec3::new(3.6, 1.8, 0.8));
        let amount = collided_amount(&[unit()], ARM, piston, 0.5, Direction::East, entity);
        assert_eq!(amount, 0.0);
    }

    /// A retracting base drags an entity stuck inside its own block, limited by
    /// the progress delta.
    #[test]
    fn a_retracting_base_drags_a_stuck_entity() {
        let entity = Aabb::new(Vec3::new(0.75, 0.0, 0.2), Vec3::new(1.35, 1.8, 0.8));
        let amount = fix_within_piston_base(BlockPos::new(0, 0, 0), entity, Direction::West, 0.5)
            .expect("stuck in the base");
        assert!(amount > 0.0 && amount <= 0.5 + PUSH_OFFSET, "{amount}");
    }

    /// An entity outside the base's block is not dragged by it.
    #[test]
    fn a_free_entity_is_not_dragged_by_the_base() {
        let entity = Aabb::new(Vec3::new(2.0, 0.0, 0.2), Vec3::new(2.6, 1.8, 0.8));
        assert_eq!(
            fix_within_piston_base(BlockPos::new(0, 0, 0), entity, Direction::West, 0.5),
            None
        );
    }

    /// Honey drags only entities that stand on it and that blocks may push.
    #[test]
    fn honey_drags_standing_entities() {
        let area = Aabb::new(Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 1.5, 1.0));
        let on_top = Vec3::new(0.5, 0.0, 0.5);
        assert!(matches_sticky_criteria(
            area,
            PushReaction::PushPull,
            true,
            false,
            on_top
        ));
        assert!(!matches_sticky_criteria(
            area,
            PushReaction::PushPull,
            false,
            false,
            on_top
        ));
        assert!(!matches_sticky_criteria(
            area,
            PushReaction::Immoveable,
            true,
            false,
            on_top
        ));
        // Beside it: only standing on the piston's own block holds it.
        let beside = Vec3::new(2.0, 0.0, 0.5);
        assert!(!matches_sticky_criteria(
            area,
            PushReaction::PushPull,
            true,
            false,
            beside
        ));
        assert!(matches_sticky_criteria(
            area,
            PushReaction::PushPull,
            true,
            true,
            beside
        ));
    }

    #[test]
    fn honey_selection_uses_entity_position_and_intersection() {
        let area = Aabb::new(Vec3::new(0.0, 1.0, 0.0), Vec3::new(1.0, 1.5, 1.0));
        let position = Vec3::new(0.1, 1.0, 0.5);
        let bounds = Aabb::new(Vec3::new(-0.2, 1.0, 0.2), Vec3::new(0.4, 2.8, 0.8));
        assert!(sticky_entity_selected(
            area,
            bounds,
            PushReaction::PushPull,
            true,
            false,
            position
        ));
        let above = bounds.move_by(Vec3::new(0.0, 3.0, 0.0));
        assert!(!sticky_entity_selected(
            area,
            above,
            PushReaction::PushPull,
            true,
            true,
            position
        ));
    }

    /// The non-finite-area guard covers every axis, not just x: an
    /// area finite in x but unbounded in z used to select an entity
    /// arbitrarily far along z (its position passes the z range
    /// test), and one unbounded in y selected an entity far above
    /// the honey block, supported or not.
    #[test]
    fn partially_unbounded_sticky_area_selects_nothing() {
        // Far along z, centred in x: only the unbounded z range
        // lets this entity's position pass.
        let z_unbounded = Aabb::new(
            Vec3::new(0.0, 0.0, f64::NEG_INFINITY),
            Vec3::new(1.0, 1.5, f64::INFINITY),
        );
        let far_z_bounds = Aabb::new(Vec3::new(0.2, 0.0, 999.7), Vec3::new(0.8, 1.8, 1000.3));
        for supported in [false, true] {
            assert!(!sticky_entity_selected(
                z_unbounded,
                far_z_bounds,
                PushReaction::PushPull,
                true,
                supported,
                Vec3::new(0.5, 0.0, 1000.0),
            ));
        }
        // Far above the block: only the unbounded y range lets the
        // bounds intersect the area at all.
        let y_unbounded = Aabb::new(
            Vec3::new(0.0, f64::NEG_INFINITY, 0.0),
            Vec3::new(1.0, f64::INFINITY, 1.0),
        );
        let high_bounds = Aabb::new(Vec3::new(0.2, 100.0, 0.2), Vec3::new(0.8, 101.8, 0.8));
        for supported in [false, true] {
            assert!(!sticky_entity_selected(
                y_unbounded,
                high_bounds,
                PushReaction::PushPull,
                true,
                supported,
                Vec3::new(0.5, 100.0, 0.5),
            ));
        }
        // Control: the same entity over the finite area a real
        // honey block produces is still selected.
        let finite = Aabb::new(Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 1.5, 1.0));
        let on_top_bounds = Aabb::new(Vec3::new(0.2, 0.0, 0.2), Vec3::new(0.8, 1.8, 0.8));
        assert!(sticky_entity_selected(
            finite,
            on_top_bounds,
            PushReaction::PushPull,
            true,
            false,
            Vec3::new(0.5, 0.0, 0.5),
        ));
    }

    /// Horizon's `moveStuckEntities` runs only off the Y axis: a honey
    /// block travelling vertically selects no stuck entity (the
    /// collided sweep alone carries it), while the same setup moving
    /// horizontally still drags. Regression: the caller applies both
    /// phases, so a vertical drag double-displaced standing entities.
    #[test]
    fn vertical_honey_drag_selects_nothing() {
        let pos = BlockPos::new(0, 64, 0);
        // Standing on the honey top at progress 0 (block still in the
        // cell below its destination when extending up).
        let bounds = Aabb::new(
            Vec3::new(0.2, 64.9375, 0.2),
            Vec3::new(0.8, 66.7375, 0.8),
        );
        let position = Vec3::new(0.5, 64.9375, 0.5);
        for direction in [Direction::Up, Direction::Down] {
            for extending in [true, false] {
                let area = sticky_area(pos, moving(direction, extending, 0.0), 15.0 / 16.0);
                assert!(
                    !sticky_entity_selected(
                        area,
                        bounds,
                        PushReaction::PushPull,
                        true,
                        true,
                        position,
                    ),
                    "{direction:?} extending={extending} must not drag"
                );
                // Even an entity box strictly containing the cell
                // corner, centred exactly on it, is not selected:
                // the empty area is not a degenerate point box.
                let covering = Aabb::new(
                    Vec3::new(-0.3, 63.5, -0.3),
                    Vec3::new(0.3, 65.3, 0.3),
                );
                assert!(!matches_sticky_criteria(
                    area,
                    PushReaction::PushPull,
                    true,
                    true,
                    position,
                ));
                assert!(!sticky_entity_selected(
                    area,
                    covering,
                    PushReaction::PushPull,
                    true,
                    true,
                    Vec3::new(0.0, 63.5, 0.0),
                ));
            }
        }
        // Horizontal control: identical entity over an eastbound honey
        // block at progress 0 is selected.
        let area = sticky_area(
            BlockPos::new(1, 64, 0),
            moving(Direction::East, true, 0.0),
            15.0 / 16.0,
        );
        assert!(sticky_entity_selected(
            area,
            bounds,
            PushReaction::PushPull,
            true,
            false,
            position,
        ));
    }

    /// Geometry Horizon never produces selects nothing, like the
    /// vertical move: progress outside `[0, 1]` used to shift the
    /// drag area off the honey block's travel (progress 1.5 put it
    /// half a block past the destination), and a negative
    /// `sticky_top` stretched it into a column below the block.
    /// Both dragged entities that were never standing on the honey.
    #[test]
    fn invalid_sticky_geometry_selects_nothing() {
        let pos = BlockPos::new(1, 64, 0);
        let empty = Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY);
        // Wide enough to intersect wherever an unguarded area lands.
        let bounds = Aabb::new(
            Vec3::new(-10.0, 0.0, -10.0),
            Vec3::new(10.0, 128.0, 10.0),
        );
        let position = Vec3::new(0.5, 64.9375, 0.5);
        for progress in [-0.5, 1.5, f32::NAN, f32::INFINITY] {
            let area = sticky_area(pos, moving(Direction::East, true, progress), 15.0 / 16.0);
            assert_eq!(area.min_position(), empty, "progress {progress}");
            assert_eq!(area.max_position(), empty, "progress {progress}");
            assert!(!sticky_entity_selected(
                area,
                bounds,
                PushReaction::PushPull,
                true,
                true,
                position,
            ));
        }
        for sticky_top in [-1.0, 2.0, f64::NAN, f64::INFINITY] {
            let area = sticky_area(pos, moving(Direction::East, true, 0.0), sticky_top);
            assert_eq!(area.min_position(), empty, "sticky_top {sticky_top}");
            assert_eq!(area.max_position(), empty, "sticky_top {sticky_top}");
            assert!(!sticky_entity_selected(
                area,
                bounds,
                PushReaction::PushPull,
                true,
                true,
                position,
            ));
        }
        // Controls: both progress endpoints and a real honey top
        // still yield the area on the block's travel.
        let start = sticky_area(pos, moving(Direction::East, true, 0.0), 15.0 / 16.0);
        assert_eq!(start.min_position(), Vec3::new(0.0, 64.9375, 0.0));
        let landed = sticky_area(pos, moving(Direction::East, true, 1.0), 15.0 / 16.0);
        assert_eq!(landed.min_position(), Vec3::new(1.0, 64.9375, 0.0));
    }

    /// The slime bounce rewrites only the movement axis.
    #[test]
    fn a_slime_block_bounces_along_its_axis() {
        let v = Vec3::new(0.2, -0.5, 0.3);
        assert_eq!(
            bounce_velocity(Direction::East, v),
            Vec3::new(1.0, -0.5, 0.3)
        );
        assert_eq!(bounce_velocity(Direction::Up, v), Vec3::new(0.2, 1.0, 0.3));
        assert_eq!(
            bounce_velocity(Direction::North, v),
            Vec3::new(0.2, -0.5, -1.0)
        );
    }

    /// Horizon's `IGNORE_ENTITY` kinds keep that reaction at the Bedrock
    /// name boundary; only a marker armor stand joins them.
    #[test]
    fn bedrock_ignore_entity_kinds_are_not_pushed() {
        for short in [
            "marker",
            "interaction",
            "text_display",
            "block_display",
            "item_display",
            "area_effect_cloud",
            "ominous_item_spawner",
            "minecraft:marker",
            "minecraft:text_display",
        ] {
            assert!(bedrock_ignores_push(short, false), "{short}");
        }
        assert!(!bedrock_ignores_push("armor_stand", false));
        assert!(bedrock_ignores_push("minecraft:armor_stand", true));
        assert!(!bedrock_ignores_push("zombie", true));
        assert!(!bedrock_ignores_push("example:marker", false));
        // The single-match form accepts exactly the bare name or
        // its one `minecraft:` prefix: every kind keeps working
        // namespaced, while a doubled namespace, a trailing
        // segment, an empty name and a bare namespace do not
        // slip through, and a namespaced armor stand still
        // needs its marker form.
        for short in [
            "minecraft:interaction",
            "minecraft:block_display",
            "minecraft:item_display",
            "minecraft:area_effect_cloud",
            "minecraft:ominous_item_spawner",
        ] {
            assert!(bedrock_ignores_push(short, false), "{short}");
        }
        assert!(!bedrock_ignores_push("minecraft:minecraft:marker", false));
        assert!(!bedrock_ignores_push("marker:extra", false));
        assert!(!bedrock_ignores_push("", false));
        assert!(!bedrock_ignores_push("minecraft:", false));
        assert!(!bedrock_ignores_push("minecraft:armor_stand", false));
    }

    /// An item sitting on a slime block that a piston is pushing up is inside
    /// the bounce search area and is pushed (`moveCollidedEntities`).
    #[test]
    fn an_item_on_slime_is_caught_by_an_upward_piston() {
        let piston = moving(Direction::Up, true, 0.0);
        let dest = BlockPos::new(0, 2, 0);
        let visual = move_by_position_and_progress(dest, unit(), piston);
        assert_eq!(visual.min_position(), Vec3::new(0.0, 1.0, 0.0));
        let search = movement_search_area(visual, Direction::Up, 0.5);
        let item = Aabb::new(Vec3::new(0.375, 2.0, 0.375), Vec3::new(0.625, 2.25, 0.625));
        assert!(
            search.intersects(item),
            "item sitting on slime must be in the bounce search"
        );
        let amount = collided_amount(&[unit()], dest, piston, 0.5, Direction::Up, item);
        assert!(
            amount > 0.0,
            "item sitting on slime must be pushed, got {amount}"
        );
        assert_eq!(bounce_velocity(Direction::Up, Vec3::ZERO).y, 1.0);
    }

    /// The moved block sits along the piston's own direction, half a block short
    /// at mid-travel and in place once landed.
    #[test]
    fn the_moved_block_sits_along_the_piston_direction() {
        let half = moving(Direction::East, true, 0.5);
        let moved = move_by_position_and_progress(BlockPos::new(2, 3, 4), unit(), half);
        assert_eq!(moved.min_position(), Vec3::new(1.5, 3.0, 4.0));

        let landed = moving(Direction::East, true, 1.0);
        assert_eq!(
            move_by_position_and_progress(BlockPos::new(2, 3, 4), unit(), landed).min_position(),
            Vec3::new(2.0, 3.0, 4.0)
        );

        // Retracting runs the other way: two thirds out at progress 1/3.
        let pulling = moving(Direction::East, false, 0.5);
        assert_eq!(
            move_by_position_and_progress(BlockPos::new(2, 3, 4), unit(), pulling).min_position(),
            Vec3::new(2.5, 3.0, 4.0)
        );
    }

    /// The search area covers the block and the slab in front of it.
    #[test]
    fn the_search_area_covers_block_and_sweep() {
        let area = movement_search_area(unit(), Direction::East, 0.5);
        assert_eq!(area.min_position(), Vec3::new(0.0, 0.0, 0.0));
        assert_eq!(area.max_position(), Vec3::new(1.5, 1.0, 1.0));
    }

    /// Travel Horizon never makes must not widen the search: a
    /// negative delta used to sweep behind the leading face and
    /// search entities behind the block, an infinite delta widened
    /// the box without bound, and a multi-tick delta searched past
    /// where this tick's sweep can push. No travel searches the
    /// block's own box; one tick is the cap.
    #[test]
    fn invalid_travel_does_not_widen_the_search_area() {
        for delta in [0.0, -0.5, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let area = movement_search_area(unit(), Direction::East, delta);
            assert_eq!(area.min_position(), Vec3::new(0.0, 0.0, 0.0), "{delta}");
            assert_eq!(area.max_position(), Vec3::new(1.0, 1.0, 1.0), "{delta}");
        }
        // Capped at one tick, in either direction of travel.
        let east = movement_search_area(unit(), Direction::East, 10.0);
        assert_eq!(east.max_position(), Vec3::new(1.5, 1.0, 1.0));
        let west = movement_search_area(unit(), Direction::West, 10.0);
        assert_eq!(west.min_position(), Vec3::new(-0.5, 0.0, 0.0));
        assert_eq!(west.max_position(), Vec3::new(1.0, 1.0, 1.0));
        // Control: a real partial tick still widens by exactly it.
        let partial = movement_search_area(unit(), Direction::East, 0.25);
        assert_eq!(partial.max_position(), Vec3::new(1.25, 1.0, 1.0));
    }
}
