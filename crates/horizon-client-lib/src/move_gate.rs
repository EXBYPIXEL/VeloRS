//! Adapted from upstream `horizon-client/src/move_gate.rs`; see PROVENANCE.md.
//! The client door of the move gate (arismoko/horizon#2414): the one function that arms a
//! physical entity move, and the only code allowed to reach the collide
//! entries. A family that resolves its own movement goes through a [`MoveGate`]
//! here; `clippy.toml` bans calling the `resolve*` entries anywhere else, so a
//! forgotten family cannot compile around the gate.
//!
//! Upstream [`arm`] is also where the `entity_move` hook fires; there is no
//! mod host in the Bedrock server shim, so the movement is always recorded
//! unchanged — the answer upstream gives with no listener subscribed.
use crate::collisions::{EntityCollisions, SceneCollisions};
use horizon_core::geometry::{Aabb, Vec3, border::BorderGeometry};
use horizon_world::block_collision_scan::BlockCollisionWorld;
use horizon_world::collision_context::CollisionContext;
use horizon_world::entity_move::MoverType;
use horizon_world::move_gate::MoveGate;
use horizon_world::native_load_context::LoopContext;
use horizon_world::world_movement::EntityMovementWorld;
use std::borrow::Cow;
use std::io;

/// Why a player move was refused (upstream `mod_api::MoveFail`); named only,
/// since no mod host answers `player_move_check` here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveFail {
    TooFast,
    MovedWrongly,
    Floating,
}

/// Whether a mod lets the player's move stand though the server's `reason` check refused it
/// (`player_move_check`). Only asked on the server's own tick and only while a mod listens: with
/// none it costs one branch and the check stands.
#[inline]
pub fn move_check_allowed(
    _context: &LoopContext,
    _player: u128,
    _name: &str,
    _reason: MoveFail,
) -> bool {
    false
}

/// Arm one physical `Entity.move` invocation (arismoko/horizon#2414): the entity `entity` is
/// about to move by `delta` for `cause`'s sake. The `entity_move` hook fires
/// here — in this one function — on the authoritative side, and only when a
/// listener subscribes; with none, or on a client's own prediction, the
/// movement is recorded unchanged and the tick cost is the subscriber branch.
/// A listener that cancels skips the invocation; a replacement outside ±64
/// blocks per axis, or not a finite number, is refused whole — the movement
/// stands as the requested delta would. A listener that unwinds keeps the
/// **requested** delta — the generated isolated dispatch rolls its writes
/// back, skips it from this hook's next dispatch for the session and leaves
/// its other hooks and Parts alone — and the move carries on.
///
/// `kind` names the entity's type (`minecraft:zombie`) only when called: a
/// listener needs it, a move nobody listens to must not pay for it. It runs
/// after the subscriber check, so with no listener a move costs one branch
/// and builds no string.
#[inline(never)]
pub fn arm_with<'k>(
    gate: &mut MoveGate,
    context: &LoopContext,
    entity: u32,
    kind: impl FnOnce() -> Cow<'k, str>,
    cause: MoverType,
    delta: Vec3,
) {
    // The requested delta is the floor every listener result falls back to:
    // armed first, the decision replaced only by a result that passes
    // validation — the request stays what `overridden` measures against.
    gate.arm(cause, delta);
    let _ = (context, entity, kind);
}

/// [`arm_with`] for a mover whose type name is already a borrowed `&str`.
#[inline]
pub fn arm(
    gate: &mut MoveGate,
    context: &LoopContext,
    entity: u32,
    kind: &str,
    cause: MoverType,
    delta: Vec3,
) {
    arm_with(gate, context, entity, || Cow::Borrowed(kind), cause, delta);
}

/// [`arm_with`] for a fresh gate, in one line at a move site whose type name
/// would cost a string to build (a boat's, a ridden vehicle's).
#[inline]
pub fn armed_with<'k>(
    context: &LoopContext,
    entity: u32,
    kind: impl FnOnce() -> Cow<'k, str>,
    cause: MoverType,
    delta: Vec3,
) -> MoveGate {
    let mut gate = MoveGate::new();
    arm_with(&mut gate, context, entity, kind, cause, delta);
    gate
}

/// [`arm`] for a fresh gate, in one line at a move site.
#[inline]
pub fn armed(
    context: &LoopContext,
    entity: u32,
    kind: &str,
    cause: MoverType,
    delta: Vec3,
) -> MoveGate {
    armed_with(context, entity, || Cow::Borrowed(kind), cause, delta)
}

/// The movement a collide entry may resolve, or `None` when it must not
/// run at all. A pending or skipped gate (never armed, cancelled, or armed
/// with a non-finite movement — see `MoveGate::arm`) is not a zero move the
/// caller can override by passing its own `movement`: resolving it anyway
/// would run the physics the gate refused, with exactly the delta the gate
/// zeroed. A non-finite caller movement (e.g. a stuck multiplier scaling
/// the armed delta to ±∞/NaN after arming) is refused whole for the same
/// reason. A running gate passes `movement` through unchanged — it may
/// legitimately differ from `gate.delta()` by post-arm scaling (stuck
/// multipliers), so the gate's delta must not be substituted here.
fn gated_movement(gate: &MoveGate, movement: Vec3) -> Option<Vec3> {
    if gate.skipped()
        || ![movement.x, movement.y, movement.z]
            .iter()
            .all(|axis| axis.is_finite())
    {
        None
    } else {
        Some(movement)
    }
}

/// The step height a collide entry may use. A corrupt `max_step` (a step
/// attribute scaled to ±∞/NaN, or driven negative) must not reach the
/// resolve: `entity_collision_bounds` expands the entity-selection box by
/// it unclamped, so +∞ raises that box (and the step query) to infinity —
/// the scan burns its whole candidate budget and the move errors out
/// frozen — while a negative value lowers the box under the feet and
/// selects colliders the sweep's own `max(0.0)` clamp never budgeted for.
/// The step-up decision already reads a non-positive or NaN height as "no
/// step", so a corrupt height degrades to exactly that: the move itself
/// stands, only the step-up is lost. A finite positive height passes
/// through unchanged, however large.
#[inline]
fn gated_step(max_step: f32) -> f32 {
    if max_step.is_finite() && max_step > 0.0 {
        max_step
    } else {
        0.0
    }
}

/// The collide entries: the move gate's own (arismoko/horizon#2414). The `clippy.toml` ban
/// targets their callers; these wrappers are the one caller-side exception,
/// and everything else resolves through them.
#[allow(clippy::disallowed_methods)]
mod collide {
    use super::*;
    /// `SceneCollisions::resolve` through the gate: the armed move's
    /// collision, stopped by the blocks (and powder snow by the scene's
    /// `subject`).
    pub fn scene(
        gate: &mut MoveGate,
        scene: &mut SceneCollisions<'_, '_>,
        bounds: Aabb,
        movement: Vec3,
        max_step: f32,
        on_ground: bool,
    ) -> crate::Result<Vec3> {
        let Some(movement) = gated_movement(gate, movement) else {
            return Ok(Vec3::ZERO);
        };
        scene.resolve(bounds, movement, gated_step(max_step), on_ground)
    }
    /// `SceneCollisions::resolve_with_context` through the gate.
    pub fn scene_with_context(
        gate: &mut MoveGate,
        scene: &mut SceneCollisions<'_, '_>,
        bounds: Aabb,
        movement: Vec3,
        max_step: f32,
        on_ground: bool,
        context: CollisionContext<'_>,
    ) -> crate::Result<Vec3> {
        let Some(movement) = gated_movement(gate, movement) else {
            return Ok(Vec3::ZERO);
        };
        scene.resolve_with_context(bounds, movement, gated_step(max_step), on_ground, context)
    }
    /// `SceneCollisions::resolve_in_border_with` through the gate: also
    /// stopped by the world border's walls and the selected `entities` boxes.
    /// The scene is consumed, as the entry it wraps consumes it.
    pub fn scene_in_border_with(
        gate: &mut MoveGate,
        scene: SceneCollisions<'_, '_>,
        bounds: Aabb,
        movement: Vec3,
        max_step: f32,
        on_ground: bool,
        border: Option<(&BorderGeometry, [f64; 2])>,
        entities: &[Aabb],
    ) -> crate::Result<Vec3> {
        let Some(movement) = gated_movement(gate, movement) else {
            return Ok(Vec3::ZERO);
        };
        scene.resolve_in_border_with(
            bounds,
            movement,
            gated_step(max_step),
            on_ground,
            border,
            entities,
        )
    }
    /// `EntityCollisions::resolve` through the gate.
    pub fn entities<W>(
        gate: &mut MoveGate,
        collisions: &mut EntityCollisions<'_, W>,
        bounds: Aabb,
        movement: Vec3,
        max_step: f32,
        on_ground: bool,
    ) -> crate::Result<Vec3>
    where
        W: BlockCollisionWorld<Error = io::Error> + EntityMovementWorld<Error = io::Error>,
    {
        let Some(movement) = gated_movement(gate, movement) else {
            return Ok(Vec3::ZERO);
        };
        collisions.resolve(bounds, movement, gated_step(max_step), on_ground)
    }
    /// `EntityCollisions::resolve_with_context` through the gate.
    pub fn entities_with_context<W>(
        gate: &mut MoveGate,
        collisions: &mut EntityCollisions<'_, W>,
        bounds: Aabb,
        movement: Vec3,
        max_step: f32,
        on_ground: bool,
        context: CollisionContext<'_>,
    ) -> crate::Result<Vec3>
    where
        W: BlockCollisionWorld<Error = io::Error> + EntityMovementWorld<Error = io::Error>,
    {
        let Some(movement) = gated_movement(gate, movement) else {
            return Ok(Vec3::ZERO);
        };
        collisions.resolve_with_context(bounds, movement, gated_step(max_step), on_ground, context)
    }
}
pub use collide::{
    entities as entities_resolve, entities_with_context as entities_resolve_with_context,
    scene as scene_resolve, scene_in_border_with as scene_resolve_in_border_with,
    scene_with_context as scene_resolve_with_context,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collide_entries_refuse_pending_skipped_and_non_finite_moves() {
        let movement = Vec3::new(0.25, -0.5, 1.0);
        // Pending: never armed, so the caller's movement must not resolve.
        let gate = MoveGate::new();
        assert_eq!(gated_movement(&gate, movement), None);
        // Cancelled after arming: the refusal stands however the caller
        // re-presents the movement.
        let mut gate = MoveGate::new();
        gate.arm(MoverType::SelfMovement, movement);
        gate.skip();
        assert_eq!(gated_movement(&gate, movement), None);
        // Armed non-finite (gate skipped by `arm`): passing the original
        // finite-looking request back in must not resurrect it.
        let mut gate = MoveGate::new();
        gate.arm(MoverType::SelfMovement, Vec3::new(f64::NAN, 0.0, 0.0));
        assert_eq!(gated_movement(&gate, movement), None);
        // Running gate, but the caller movement went non-finite after
        // arming (stuck-scaling overflow): refused whole.
        let mut gate = MoveGate::new();
        gate.arm(MoverType::SelfMovement, movement);
        for bad in [
            Vec3::new(f64::INFINITY, 0.0, 0.0),
            Vec3::new(0.0, f64::NAN, 0.0),
            Vec3::new(0.0, 0.0, f64::NEG_INFINITY),
        ] {
            assert_eq!(gated_movement(&gate, bad), None);
        }
        // Running gate: the caller movement passes through unchanged, even
        // when post-arm stuck scaling made it differ from `gate.delta()`.
        let scaled = Vec3::new(0.125, -0.25, 0.5);
        assert_eq!(gated_movement(&gate, scaled), Some(scaled));
        assert_eq!(gated_movement(&gate, movement), Some(movement));
    }

    #[test]
    fn collide_entries_sanitize_corrupt_step_height_to_no_step() {
        // Corrupt heights degrade to no step-up instead of expanding the
        // entity-selection/step boxes to infinity or under the feet.
        for bad in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN, -0.6, -1.0] {
            assert_eq!(gated_step(bad).to_bits(), 0.0_f32.to_bits(), "{bad}");
        }
        // Zero (either sign) already means no step and stays zero.
        assert_eq!(gated_step(0.0).to_bits(), 0.0_f32.to_bits());
        assert_eq!(gated_step(-0.0).to_bits(), 0.0_f32.to_bits());
        // A finite positive height passes through unchanged, from the
        // smallest positive step to a large custom one.
        for good in [f32::MIN_POSITIVE, 0.6, 1.0, 10.0] {
            assert_eq!(gated_step(good), good);
        }
    }
}
