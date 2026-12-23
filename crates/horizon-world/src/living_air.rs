//! LivingEntity walking, climbing and airborne velocity integration.
//!
//! Wiring (live-tree grep): the production caller is the Bedrock
//! player physics in `src/player.rs`, which calls only the two
//! `bedrock_*` helpers at the bottom; `modified_friction` is also
//! reached through `living_motion::bedrock_air_drag`. The Horizon
//! trait travel (`travel_in_air` and its steps) has no production
//! caller yet -- it is the copied Horizon surface retained for a
//! future full-travel wiring, not live behavior, so it is
//! crate-private rather than public API.
use crate::move_gate::MoveGate;
use horizon_core::{
    geometry::{Vec3, trig},
    position::BlockPos,
};

pub trait LivingAirWorld {
    type Error;
    fn movement_support_position(&mut self) -> Result<BlockPos, Self::Error>;
    fn on_ground(&mut self) -> Result<bool, Self::Error>;
    fn block_friction(&mut self, position: BlockPos) -> Result<f32, Self::Error>;
    fn friction_modifier(&mut self) -> Result<f64, Self::Error>;
    fn speed(&mut self) -> Result<f32, Self::Error>;
    /// Includes entity-type overrides (notably Player).
    fn flying_speed(&mut self) -> Result<f32, Self::Error>;
    fn yaw(&mut self) -> Result<f32, Self::Error>;
    fn velocity(&self) -> Vec3;
    fn set_velocity(&mut self, velocity: Vec3) -> Result<(), Self::Error>;
    fn on_climbable(&mut self) -> Result<bool, Self::Error>;
    fn reset_fall_distance(&mut self) -> Result<(), Self::Error>;
    fn in_scaffolding(&mut self) -> Result<bool, Self::Error>;
    fn suppressing_ladder_slide(&mut self) -> Result<bool, Self::Error>;
    fn is_player_class(&self) -> bool;
    /// Bind to Entity.move(SELF, movement), including collision and landing.
    /// The `gate` is the invocation's move gate (arismoko/horizon#2414): the caller received
    /// it armed with the decision, and the mover applies what it decided.
    fn move_self(&mut self, gate: &mut MoveGate, movement: Vec3) -> Result<(), Self::Error>;
    fn horizontal_collision(&self) -> bool;
    fn jumping(&self) -> bool;
    fn was_in_powder_snow(&self) -> bool;
    fn can_walk_powder_snow(&mut self) -> Result<bool, Self::Error>;
    fn levitation_amplifier(&mut self) -> Result<Option<i32>, Self::Error>;
    fn is_client_side(&mut self) -> Result<bool, Self::Error>;
    fn has_chunk_at(&mut self, position: BlockPos) -> Result<bool, Self::Error>;
    fn effective_gravity(&mut self) -> Result<f64, Self::Error>;
    fn y(&self) -> f64;
    fn minimum_y(&mut self) -> Result<i32, Self::Error>;
    fn discard_friction(&mut self) -> Result<bool, Self::Error>;
    fn air_drag_modifier(&mut self) -> Result<f64, Self::Error>;
    fn omnidirectional_air_mover(&mut self) -> Result<bool, Self::Error>;
}

pub(crate) fn modified_friction(friction: f32, modifier: f32) -> f32 {
    (1.0 - (1.0 - friction) * modifier).clamp(0.0, 1.0)
}
/// Entity.getInputVector: normalize only above unit length, then rotate using
/// the native float-angle sine table. Tiny input returns canonical positive zero.
pub(crate) fn input_vector(input: Vec3, speed: f32, yaw: f32) -> Vec3 {
    let length = input.length_squared();
    if length < 1.0e-7 {
        return Vec3::ZERO;
    }
    let input = if length > 1.0 {
        input.normalize()
    } else {
        input
    };
    let input = input.scale(f64::from(speed));
    let angle = f64::from(yaw * trig::DEG_TO_RAD);
    let sin = f64::from(trig::sin(angle));
    let cos = f64::from(trig::cos(angle));
    Vec3::new(
        input.x * cos - input.z * sin,
        input.y,
        input.z * cos + input.x * sin,
    )
}
pub(crate) fn move_relative<W: LivingAirWorld>(
    world: &mut W,
    input: Vec3,
    speed: f32,
) -> Result<(), W::Error> {
    let input = input_vector(input, speed, world.yaw()?);
    let old = world.velocity();
    world.set_velocity(Vec3::new(old.x + input.x, old.y + input.y, old.z + input.z))
}
/// Horizon `handleOnClimbable` clamp core, shared by the trait
/// travel above and the Bedrock boundary below so the 0.15
/// horizontal / slide limits exist exactly once. `limit` is the
/// widened float on the Horizon path and the plain Bedrock
/// literal on the Bedrock path. Math.max must propagate NaN, so
/// a NaN vertical velocity is never floored or slide-zeroed.
fn climbable_clamped_velocity(
    mut velocity: Vec3,
    limit: f64,
    suppress_slide: bool,
) -> Vec3 {
    velocity.x = velocity.x.clamp(-limit, limit);
    velocity.z = velocity.z.clamp(-limit, limit);
    if !velocity.y.is_nan() {
        velocity.y = velocity.y.max(-limit);
    }
    if velocity.y < 0.0 && suppress_slide {
        velocity.y = 0.0;
    }
    velocity
}

pub(crate) fn handle_on_climbable<W: LivingAirWorld>(
    world: &mut W,
    velocity: Vec3,
) -> Result<Vec3, W::Error> {
    if world.on_climbable()? {
        world.reset_fall_distance()?;
        // Short-circuit order preserved: scaffolding, slide
        // suppression and player class are only read while
        // actually sliding down.
        let suppress_slide = velocity.y < 0.0
            && !world.in_scaffolding()?
            && world.suppressing_ladder_slide()?
            && world.is_player_class();
        return Ok(climbable_clamped_velocity(
            velocity,
            f64::from(0.15f32),
            suppress_slide,
        ));
    }
    Ok(velocity)
}
pub(crate) fn friction_influenced_speed<W: LivingAirWorld>(
    world: &mut W,
    friction: f32,
) -> Result<f32, W::Error> {
    if world.on_ground()? {
        let speed = world.speed()?;
        if f64::from(friction) > 0.6 {
            Ok(speed * (0.21600002f32 / (friction * friction * friction)))
        } else {
            Ok(speed)
        }
    } else {
        world.flying_speed()
    }
}
pub(crate) fn relative_friction_movement<W: LivingAirWorld>(
    world: &mut W,
    gate: &mut MoveGate,
    input: Vec3,
    friction: f32,
) -> Result<Vec3, W::Error> {
    let speed = friction_influenced_speed(world, friction)?;
    move_relative(world, input, speed)?;
    let velocity = handle_on_climbable(world, world.velocity())?;
    world.set_velocity(velocity)?;
    world.move_self(gate, world.velocity())?;
    let mut velocity = world.velocity();
    if (world.horizontal_collision() || world.jumping())
        && (world.on_climbable()?
            || (world.was_in_powder_snow() && world.can_walk_powder_snow()?))
    {
        // Horizon only returns the boosted vector here; it does
        // not store it. The caller's levitation / effective-
        // gravity queries still read the pre-boost stored
        // velocity (slow falling caps gravity only while the
        // stored vy is falling), and the caller stores the
        // final gravity/drag result itself.
        velocity.y = 0.2;
    }
    Ok(velocity)
}
/// Ground friction is captured before movement; drag and gravity are queried
/// afterwards. This distinction preserves movement callbacks' field changes.
/// No production caller yet (see module docs): retained Horizon
/// copy, crate-private until a full-travel caller is wired.
#[allow(dead_code)]
pub(crate) fn travel_in_air<W: LivingAirWorld>(
    world: &mut W,
    gate: &mut MoveGate,
    input: Vec3,
) -> Result<(), W::Error> {
    let support = world.movement_support_position()?;
    let friction = if world.on_ground()? {
        let friction = world.block_friction(support)?;
        modified_friction(friction, world.friction_modifier()? as f32)
    } else {
        1.0
    };
    let mut velocity = relative_friction_movement(world, gate, input, friction)?;
    if let Some(amplifier) = world.levitation_amplifier()? {
        velocity.y += (0.05 * f64::from(amplifier.wrapping_add(1)) - velocity.y) * 0.2;
    } else if !world.is_client_side()? || world.has_chunk_at(support)? {
        velocity.y -= world.effective_gravity()?;
    } else {
        let y = world.y();
        velocity.y = if y > f64::from(world.minimum_y()?) {
            -0.1
        } else {
            0.0
        };
    }
    if !world.discard_friction()? {
        let modifier = world.air_drag_modifier()? as f32;
        let drag = modified_friction(0.91, modifier);
        let horizontal = friction * drag;
        let vertical = if world.omnidirectional_air_mover()? {
            drag
        } else {
            modified_friction(0.98, modifier)
        };
        velocity = Vec3::new(
            velocity.x * f64::from(horizontal),
            velocity.y * f64::from(vertical),
            velocity.z * f64::from(horizontal),
        );
    }
    world.set_velocity(velocity)
}

/// Corrupt-magnitude bound for the Bedrock stored-state
/// boundary below, in blocks per tick. It sits far above
/// every vanilla player velocity (terminal fall is 3.92,
/// elytra/firework and explosion launches are single-digit),
/// so legitimate motion is untouched, while a corrupt finite
/// component such as 1e308 can no longer be stored back and
/// integrated into an overflowing position next tick.
const BEDROCK_MAX_VELOCITY_COMPONENT: f64 = 32.0;

/// Bedrock stored-state boundary: a non-finite component
/// restarts from rest, the same policy as
/// `living_motion::bedrock_effective_gravity` /
/// `bedrock_swim_vertical`, and a finite component is clamped
/// to `BEDROCK_MAX_VELOCITY_COMPONENT`. The caller stores
/// these helpers' results straight back into player velocity
/// and integrates them next tick, so a NaN/inf component --
/// or a finite but corrupt 1e308, which retention at most 1
/// would otherwise pass through nearly unchanged -- would
/// poison the position permanently instead of recovering.
/// The Horizon trait path above keeps Java NaN-propagating
/// semantics; only this Bedrock boundary sanitizes.
fn bedrock_bounded_velocity(velocity: Vec3) -> Vec3 {
    // Fast path for the overwhelmingly common in-range tick:
    // one abs+compare per component instead of is_finite plus
    // clamp's bound checks. Exact identity in range (clamp
    // would return each component unchanged, -0.0 included),
    // and NaN/inf fail the compare, so corrupt components
    // still fall through to the sanitizing path below.
    if velocity.x.abs() <= BEDROCK_MAX_VELOCITY_COMPONENT
        && velocity.y.abs() <= BEDROCK_MAX_VELOCITY_COMPONENT
        && velocity.z.abs() <= BEDROCK_MAX_VELOCITY_COMPONENT
    {
        return velocity;
    }
    let bounded = |component: f64| {
        if component.is_finite() {
            component.clamp(
                -BEDROCK_MAX_VELOCITY_COMPONENT,
                BEDROCK_MAX_VELOCITY_COMPONENT,
            )
        } else {
            0.0
        }
    };
    Vec3::new(
        bounded(velocity.x),
        bounded(velocity.y),
        bounded(velocity.z),
    )
}

/// Retention sanitization shared by drag and ground friction:
/// the in-range fast path is two compares, with no `is_finite`
/// bit test or `min` on the common tick. Exactness at the
/// edges is the point: a finite value above 1 saturates at
/// no drag, while inf/NaN/negative fall back to the vanilla
/// default instead of saturating or reversing velocity.
fn bedrock_sanitized_retention(value: f64, fallback: f64) -> f64 {
    if (0.0..=1.0).contains(&value) {
        value
    } else if value > 1.0 && value.is_finite() {
        1.0
    } else {
        fallback
    }
}

/// Bedrock harmonization of the slices of `travel_in_air` /
/// `handle_on_climbable` the Bedrock server prediction actually
/// integrates. The full Horizon `travel_in_air` also owns input
/// acceleration (`move_relative`) and the `Entity.move` call;
/// Bedrock player physics already accelerates from the
/// authoritative input vector and resolves collision itself, so
/// wiring the whole travel would double-count input. These two
/// helpers own the remaining duplicated math exactly once, with
/// Bedrock numbers: air drag retention is 0.98 (not Java's
/// `modified_friction(0.91, ..)`), gravity is applied before the
/// vertical drag, and the terminal / slow-falling caps are the
/// Bedrock server's. `travel_in_air` above stays the Horizon
/// copy for callers that own the full travel (living_fluid).
/// `ground_friction` is the supporting block's own coefficient
/// (movement_properties: ice 0.98, blue ice 0.989, slime/honey
/// 0.8, default 0.6) — passing the default unconditionally
/// would damp ice/slime stored velocity like plain ground.
pub fn bedrock_post_move_velocity(
    velocity: Vec3,
    on_ground: bool,
    ground_friction: f64,
    gravity: f64,
    drag_retention: f64,
    terminal_velocity: f64,
    slow_falling: bool,
) -> Vec3 {
    let mut velocity = bedrock_bounded_velocity(velocity);
    // Same boundary policy for the coefficients: non-finite
    // values fall back to the vanilla defaults instead of
    // re-poisoning the sanitized velocity, gravity stays in
    // its attribute range [-1, 1] (a huge negative gravity
    // would otherwise launch vy to +inf through the uncapped
    // rising side), and retentions stay in [0, 1] so corrupt
    // coefficients cannot amplify or reverse stored velocity.
    // Sign-corrupt values fall back too, rather than clamping
    // to the freeze values: a negative drag retention clamped
    // to 0 or a non-negative terminal velocity clamped to 0
    // cancels gravity every tick and leaves the player
    // hovering in mid-air forever, and a negative ground
    // friction clamped to 0 stops grounded movement dead.
    // Legitimate extremes keep their meaning: retention 0 is
    // full damping and retention above 1 saturates at no drag.
    let drag_retention = bedrock_sanitized_retention(drag_retention, 0.98);
    // Only the coefficients the taken branch actually uses are
    // sanitized: gravity/terminal cannot affect a grounded tick
    // and ground friction cannot affect an airborne one, so
    // their (pure) fallbacks are skipped rather than computed
    // and discarded every tick. Airborne retention is the drag
    // itself, without the exact-identity multiply by 1.0.
    // The range checks are exact fast paths, not approximations:
    // finite gravity beyond [-1, 1] still clamps to the bound
    // while inf/NaN fall back, and the `-f64::MAX` terminal
    // bound keeps every finite negative terminal velocity
    // while rejecting -inf/NaN/non-negative in two compares.
    let retention = if on_ground {
        drag_retention * bedrock_sanitized_retention(ground_friction, 0.6)
    } else {
        let gravity = if (-1.0..=1.0).contains(&gravity) {
            gravity
        } else if gravity > 1.0 && gravity.is_finite() {
            1.0
        } else if gravity < -1.0 && gravity.is_finite() {
            -1.0
        } else {
            0.08
        };
        let terminal_velocity = if (-f64::MAX..0.0).contains(&terminal_velocity) {
            terminal_velocity
        } else {
            -3.92
        };
        velocity.y = terminal_velocity
            .max((velocity.y - gravity) * drag_retention);
        if slow_falling {
            // Slow Falling terminal velocity 0.125 b/t.
            velocity.y = velocity.y.max(-0.125);
        }
        drag_retention
    };
    velocity.x *= retention;
    velocity.z *= retention;
    velocity
}

/// `handle_on_climbable`'s clamp slice, Bedrock-shaped: the
/// caller has already decided climbable (horizon `climbing`
/// module), sneak-hold (Bedrock shift key suppressing the
/// ladder slide) and jump; Horizon clamps horizontal velocity
/// to 0.15 and the slide to -0.15, jump climbs at 0.2. The
/// caller treats climbable as a medium and skips
/// `bedrock_post_move_velocity`, so this helper also owns the
/// one gravity/drag step Horizon's `travel_in_air` applies
/// after the climbable move: without it the stored vertical
/// velocity froze on the ladder (idle hang at vy = 0 after a
/// sneak release, a slide that never accelerates to the
/// -0.15 cap, a launched rise that never decays).
pub fn bedrock_climb_velocity(
    velocity: Vec3,
    sneak_hold: bool,
    jump: bool,
) -> Vec3 {
    // Same Horizon clamp core as `handle_on_climbable`; sneak
    // hold is the slide suppression, and it wins over jump.
    // The clamp core only zeroes a downward slide (Java
    // semantics), so a Bedrock sneak hold must also stop a
    // rising velocity or the player keeps climbing while
    // holding sneak. Non-finite components restart from rest
    // and corrupt magnitudes are bounded at this Bedrock
    // boundary (see `bedrock_bounded_velocity`).
    let mut velocity = climbable_clamped_velocity(
        bedrock_bounded_velocity(velocity),
        0.15,
        sneak_hold,
    );
    if sneak_hold {
        velocity.y = 0.0;
    } else if jump {
        velocity.y = 0.2;
    } else {
        // Gravity before the 0.98 vertical drag, the same
        // order as `bedrock_post_move_velocity`, then the
        // slide floor again: the gravity step must not push
        // the stored velocity past the -0.15 clamp the next
        // tick's move would use. Jump keeps the flat Bedrock
        // 0.2 climb and sneak the flat hold, so neither takes
        // this step.
        velocity.y = ((velocity.y - 0.08) * 0.98).max(-0.15);
    }
    velocity
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    fn decay(v: Vec3, on_ground: bool, slow: bool) -> Vec3 {
        bedrock_post_move_velocity(v, on_ground, 0.6, 0.08, 0.98, -3.92, slow)
    }

    #[test]
    fn post_move_decay_matches_bedrock_prediction() {
        // Airborne: gravity first, then 0.98 drag on every axis.
        let v = decay(Vec3::new(1.0, 0.0, -1.0), false, false);
        assert_eq!(v.x, 0.98);
        assert_eq!(v.z, -0.98);
        assert!((v.y - -0.0784).abs() < 1e-12);
        // Grounded: vertical untouched, horizontal 0.98 * 0.6.
        let v = decay(Vec3::new(1.0, 0.0, 1.0), true, false);
        assert!((v.x - 0.588).abs() < 1e-12);
        assert_eq!(v.y, 0.0);
        // Terminal velocity and the slow-falling cap.
        assert_eq!(decay(Vec3::new(0.0, -10.0, 0.0), false, false).y, -3.92);
        assert_eq!(decay(Vec3::new(0.0, -10.0, 0.0), false, true).y, -0.125);
        // Ice ground friction (0.98) retains far more stored
        // horizontal velocity than the 0.6 default: 0.98 * 0.98.
        let v = bedrock_post_move_velocity(
            Vec3::new(1.0, 0.0, 1.0),
            true,
            0.98,
            0.08,
            0.98,
            -3.92,
            false,
        );
        assert!((v.x - 0.9604).abs() < 1e-12);
        assert!((v.z - 0.9604).abs() < 1e-12);
    }

    #[test]
    fn climb_velocity_clamps_like_horizon() {
        let v = bedrock_climb_velocity(Vec3::new(1.0, -1.0, -1.0), false, false);
        assert_eq!((v.x, v.y, v.z), (0.15, -0.15, -0.15));
        assert_eq!(
            bedrock_climb_velocity(Vec3::new(0.0, -1.0, 0.0), true, false).y,
            0.0
        );
        assert_eq!(
            bedrock_climb_velocity(Vec3::new(0.0, -1.0, 0.0), false, true).y,
            0.2
        );
        // Rising velocity is not clamped down by the slide
        // floor, but gravity/drag still decay it: (0.1 - 0.08)
        // * 0.98, not a frozen 0.1 stored back every tick.
        assert!(
            (bedrock_climb_velocity(Vec3::new(0.0, 0.1, 0.0), false, false).y
                - 0.0196)
                .abs()
                < 1e-12
        );
        // Sneak hold wins over jump. Non-finite components
        // restart from rest at the Bedrock boundary instead of
        // being stored back into player velocity forever.
        assert_eq!(
            bedrock_climb_velocity(Vec3::new(0.0, -1.0, 0.0), true, true).y,
            0.0
        );
        assert_eq!(
            bedrock_climb_velocity(Vec3::new(0.0, f64::NAN, 0.0), true, false).y,
            0.0
        );
        assert_eq!(
            bedrock_climb_velocity(Vec3::new(0.0, f64::INFINITY, 0.0), false, true).y,
            0.2
        );
        let v = bedrock_climb_velocity(
            Vec3::new(f64::NAN, 0.0, f64::NEG_INFINITY),
            false,
            false,
        );
        assert_eq!((v.x, v.z), (0.0, 0.0));
    }

    #[test]
    fn climb_sneak_hold_stops_rising_velocity() {
        // Sneak hold holds position: a rising climb velocity
        // must not pass through just because the Horizon clamp
        // core only zeroes a downward slide.
        assert_eq!(
            bedrock_climb_velocity(Vec3::new(0.0, 0.2, 0.0), true, false).y,
            0.0
        );
        // And it still wins over jump from a rising velocity.
        assert_eq!(
            bedrock_climb_velocity(Vec3::new(0.0, 0.2, 0.0), true, true).y,
            0.0
        );
        // Without sneak, rising velocity decays under
        // gravity/drag instead of being preserved; a NaN
        // vertical velocity restarts from rest and sneak holds it.
        assert!(
            (bedrock_climb_velocity(Vec3::new(0.0, 0.2, 0.0), false, false).y
                - 0.1176)
                .abs()
                < 1e-12
        );
        assert_eq!(
            bedrock_climb_velocity(Vec3::new(0.0, f64::NAN, 0.0), true, true).y,
            0.0
        );
    }

    #[test]
    fn climb_gravity_starts_and_caps_the_slide() {
        // The caller skips post-move decay on a climbable
        // (medium), so the climb helper owns gravity: idle at
        // vy = 0 (e.g. sneak just released) starts sliding at
        // (0 - 0.08) * 0.98 instead of hanging forever, and
        // the next tick reaches the -0.15 slide cap without
        // the gravity step pushing past it.
        let vy = bedrock_climb_velocity(Vec3::ZERO, false, false).y;
        assert!((vy - -0.0784).abs() < 1e-12);
        assert_eq!(
            bedrock_climb_velocity(Vec3::new(0.0, vy, 0.0), false, false).y,
            -0.15
        );
        // A launched rise decays tick over tick instead of
        // storing the same vy back: (0.42 - 0.08) * 0.98.
        let vy = bedrock_climb_velocity(Vec3::new(0.0, 0.42, 0.0), false, false).y;
        assert!((vy - 0.3332).abs() < 1e-12);
        assert!(
            bedrock_climb_velocity(Vec3::new(0.0, vy, 0.0), false, false).y < vy
        );
        // Jump and sneak stay flat: no gravity step on either.
        assert_eq!(
            bedrock_climb_velocity(Vec3::ZERO, false, true).y,
            0.2
        );
        assert_eq!(
            bedrock_climb_velocity(Vec3::ZERO, true, false).y,
            0.0
        );
    }

    #[test]
    fn post_move_non_finite_velocity_restarts_from_rest() {
        // Bedrock boundary: non-finite components restart from
        // rest instead of being stored back and integrated
        // forever. Airborne rest falls at (0 - 0.08) * 0.98,
        // above both the terminal and slow-falling caps.
        for vy in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert!((decay(Vec3::new(0.0, vy, 0.0), false, false).y - -0.0784).abs() < 1e-12);
            assert!((decay(Vec3::new(0.0, vy, 0.0), false, true).y - -0.0784).abs() < 1e-12);
            assert_eq!(decay(Vec3::new(0.0, vy, 0.0), true, false).y, 0.0);
        }
        // Horizontal non-finite components restart from rest;
        // finite axes still decay normally around them.
        let v = decay(Vec3::new(f64::NAN, 0.0, 1.0), false, false);
        assert_eq!(v.x, 0.0);
        assert_eq!(v.z, 0.98);
        // Non-finite coefficients fall back to vanilla defaults
        // instead of re-poisoning the sanitized velocity, and a
        // huge negative gravity clamps to the attribute range
        // instead of launching vy to +inf.
        let v = bedrock_post_move_velocity(
            Vec3::new(1.0, 0.0, 1.0),
            true,
            f64::NAN,
            f64::NAN,
            f64::NAN,
            f64::NAN,
            false,
        );
        assert!((v.x - 0.588).abs() < 1e-12);
        let v = bedrock_post_move_velocity(
            Vec3::new(0.0, 0.0, 0.0),
            false,
            0.6,
            -1.0e308,
            0.98,
            -3.92,
            false,
        );
        assert!((v.y - 0.98).abs() < 1e-12);
    }

    #[test]
    fn corrupt_finite_velocity_magnitude_is_bounded() {
        // A finite but corrupt component (1e308) used to pass
        // the non-finite check and, with retention at most 1,
        // be stored back nearly unchanged for the caller to
        // integrate into an overflowing position. It now
        // clamps to the 32 b/t boundary bound first: airborne
        // horizontal 32 * 0.98, vertical (32 - 0.08) * 0.98.
        let v = decay(Vec3::new(1.0e308, 1.0e308, -1.0e308), false, false);
        assert!((v.x - 31.36).abs() < 1e-12);
        assert!((v.y - 31.2816).abs() < 1e-12);
        assert!((v.z - -31.36).abs() < 1e-12);
        // Grounded vertical velocity is otherwise untouched by
        // post-move decay, so the bound is the only thing
        // stopping a corrupt grounded vy from being stored.
        assert_eq!(decay(Vec3::new(0.0, -1.0e308, 0.0), true, false).y, -32.0);
        assert_eq!(decay(Vec3::new(0.0, 1.0e308, 0.0), true, false).y, 32.0);
        // The climb helper's rising side is likewise unbounded
        // by the 0.15 slide clamp; gravity/drag now decay the
        // bounded 32 instead of a corrupt magnitude.
        let vy = bedrock_climb_velocity(Vec3::new(0.0, 1.0e308, 0.0), false, false).y;
        assert!((vy - 31.2816).abs() < 1e-12);
        // Legitimate fast motion below the bound (elytra /
        // explosion scale, and the bound itself) is untouched:
        // horizontal 10 * 0.98, vertical (10 - 0.08) * 0.98.
        let v = decay(Vec3::new(10.0, 10.0, -10.0), false, false);
        assert!((v.x - 9.8).abs() < 1e-12);
        assert!((v.y - 9.7216).abs() < 1e-12);
        assert!((v.z - -9.8).abs() < 1e-12);
        assert_eq!(decay(Vec3::new(0.0, 32.0, 0.0), true, false).y, 32.0);
    }

    #[test]
    fn bounded_velocity_fast_path_is_exact_identity_in_range() {
        // In-range components (boundary and -0.0 included)
        // pass through bit-exact, as clamp returned them.
        let v = bedrock_bounded_velocity(Vec3::new(-32.0, -0.0, 32.0));
        assert_eq!(v.x.to_bits(), (-32.0f64).to_bits());
        assert_eq!(v.y.to_bits(), (-0.0f64).to_bits());
        assert_eq!(v.z.to_bits(), 32.0f64.to_bits());
        // One corrupt component drops to the sanitizing path
        // without disturbing the valid axes around it: NaN
        // and inf restart from rest, just-over-bound clamps.
        let v = bedrock_bounded_velocity(Vec3::new(10.0, f64::NAN, -10.0));
        assert_eq!((v.x, v.y, v.z), (10.0, 0.0, -10.0));
        let v = bedrock_bounded_velocity(Vec3::new(f64::INFINITY, 1.0, -33.0));
        assert_eq!((v.x, v.y, v.z), (0.0, 1.0, -32.0));
    }

    #[test]
    fn post_move_sign_corrupt_coefficients_fall_back() {
        // A negative drag retention clamped to 0 would cancel
        // gravity every tick (vy stored back as 0) and hover
        // forever; it falls back to the 0.98 default instead,
        // so rest still falls at (0 - 0.08) * 0.98.
        let v = bedrock_post_move_velocity(
            Vec3::new(1.0, 0.0, 1.0),
            false,
            0.6,
            0.08,
            -0.5,
            -3.92,
            false,
        );
        assert_eq!(v.x, 0.98);
        assert!((v.y - -0.0784).abs() < 1e-12);
        // A non-negative terminal velocity clamped to 0 would
        // likewise hover; it falls back to -3.92, so rest
        // falls and a fast fall still caps at the default.
        for terminal in [0.0, 1.0] {
            let v = bedrock_post_move_velocity(
                Vec3::ZERO,
                false,
                0.6,
                0.08,
                0.98,
                terminal,
                false,
            );
            assert!((v.y - -0.0784).abs() < 1e-12);
            assert_eq!(
                bedrock_post_move_velocity(
                    Vec3::new(0.0, -10.0, 0.0),
                    false,
                    0.6,
                    0.08,
                    0.98,
                    terminal,
                    false,
                )
                .y,
                -3.92
            );
        }
        // Negative ground friction falls back to the 0.6
        // default instead of stopping grounded movement dead.
        let v = bedrock_post_move_velocity(
            Vec3::new(1.0, 0.0, 1.0),
            true,
            -1.0,
            0.08,
            0.98,
            -3.92,
            false,
        );
        assert!((v.x - 0.588).abs() < 1e-12);
        // Legitimate extremes keep their meaning: retention 0
        // is full damping, retention above 1 saturates at no
        // drag instead of amplifying stored velocity.
        let v = bedrock_post_move_velocity(
            Vec3::new(1.0, 0.0, 1.0),
            false,
            0.6,
            0.08,
            0.0,
            -3.92,
            false,
        );
        assert_eq!((v.x, v.y, v.z), (0.0, 0.0, 0.0));
        let v = bedrock_post_move_velocity(
            Vec3::new(1.0, 0.0, 1.0),
            false,
            0.6,
            0.08,
            2.0,
            -3.92,
            false,
        );
        assert_eq!(v.x, 1.0);
        assert!((v.y - -0.08).abs() < 1e-12);
    }

    #[test]
    fn post_move_ignores_coefficients_outside_its_branch() {
        // Grounded ticks never read gravity/terminal and
        // airborne ticks never read ground friction; corrupt
        // values there must not leak into the result (the
        // branch-local sanitization skips them entirely).
        let grounded = decay(Vec3::new(1.0, 0.5, -1.0), true, false);
        let v = bedrock_post_move_velocity(
            Vec3::new(1.0, 0.5, -1.0),
            true,
            0.6,
            f64::NAN,
            0.98,
            1.0,
            false,
        );
        assert_eq!((v.x, v.y, v.z), (grounded.x, grounded.y, grounded.z));
        let airborne = decay(Vec3::new(1.0, 0.5, -1.0), false, false);
        for ground_friction in [f64::NAN, -100.0, f64::INFINITY] {
            let v = bedrock_post_move_velocity(
                Vec3::new(1.0, 0.5, -1.0),
                false,
                ground_friction,
                0.08,
                0.98,
                -3.92,
                false,
            );
            assert_eq!((v.x, v.y, v.z), (airborne.x, airborne.y, airborne.z));
        }
    }

    #[test]
    fn post_move_sanitization_range_edges_match_fallbacks() {
        // The range-check fast paths must keep the exact edge
        // semantics: inf coefficients fall back to the vanilla
        // defaults, finite overshoot saturates/clamps, and
        // boundary values pass through unchanged.
        // Drag inf falls back to 0.98 instead of saturating
        // at 1: horizontal 0.98, rest falls (0 - 0.08) * 0.98.
        let v = bedrock_post_move_velocity(
            Vec3::new(1.0, 0.0, 1.0),
            false,
            0.6,
            0.08,
            f64::INFINITY,
            -3.92,
            false,
        );
        assert_eq!(v.x, 0.98);
        assert!((v.y - -0.0784).abs() < 1e-12);
        // Ground friction inf falls back to 0.6 grounded
        // (0.98 * 0.6), while finite overshoot saturates at
        // 1 (0.98 * 1), and the 1.0 boundary is exact.
        let v = bedrock_post_move_velocity(
            Vec3::new(1.0, 0.0, 1.0),
            true,
            f64::INFINITY,
            0.08,
            0.98,
            -3.92,
            false,
        );
        assert!((v.x - 0.588).abs() < 1e-12);
        let v = bedrock_post_move_velocity(
            Vec3::new(1.0, 0.0, 1.0),
            true,
            2.0,
            0.08,
            0.98,
            -3.92,
            false,
        );
        assert_eq!(v.x, 0.98);
        let v = bedrock_post_move_velocity(
            Vec3::new(1.0, 0.0, 1.0),
            true,
            1.0,
            0.08,
            1.0,
            -3.92,
            false,
        );
        assert_eq!(v.x, 1.0);
        // Gravity inf/-inf fall back to 0.08 instead of
        // clamping to +/-1; finite overshoot and the +/-1
        // boundaries clamp/pass at (0 -/+ 1) * 0.98.
        for gravity in [f64::INFINITY, f64::NEG_INFINITY] {
            let v = bedrock_post_move_velocity(
                Vec3::ZERO,
                false,
                0.6,
                gravity,
                0.98,
                -3.92,
                false,
            );
            assert!((v.y - -0.0784).abs() < 1e-12);
        }
        for gravity in [1.0, 2.0] {
            let v = bedrock_post_move_velocity(
                Vec3::ZERO,
                false,
                0.6,
                gravity,
                0.98,
                -3.92,
                false,
            );
            assert_eq!(v.y, -0.98);
        }
        for gravity in [-1.0, -2.0] {
            let v = bedrock_post_move_velocity(
                Vec3::ZERO,
                false,
                0.6,
                gravity,
                0.98,
                -3.92,
                false,
            );
            assert_eq!(v.y, 0.98);
        }
        // Terminal -inf falls back to the -3.92 cap, while
        // the smallest finite terminal (-f64::MAX) is kept:
        // a fast fall decays to (-10 - 0.08) * 0.98 uncapped.
        let v = bedrock_post_move_velocity(
            Vec3::new(0.0, -10.0, 0.0),
            false,
            0.6,
            0.08,
            0.98,
            f64::NEG_INFINITY,
            false,
        );
        assert_eq!(v.y, -3.92);
        let v = bedrock_post_move_velocity(
            Vec3::new(0.0, -10.0, 0.0),
            false,
            0.6,
            0.08,
            0.98,
            -f64::MAX,
            false,
        );
        assert!((v.y - -9.8784).abs() < 1e-12);
        // -0.0 retention is in range and passes through with
        // its sign, as the previous min-based check returned.
        let v = bedrock_post_move_velocity(
            Vec3::new(1.0, 0.0, 1.0),
            true,
            0.6,
            0.08,
            -0.0,
            -3.92,
            false,
        );
        assert_eq!(v.x.to_bits(), (-0.0f64).to_bits());
    }

    #[test]
    fn modified_friction_bounds() {
        // Wired via living_motion::bedrock_air_drag: modifier 1
        // keeps the base drag, 0 removes friction entirely, and
        // overshoot clamps into [0, 1] instead of reversing.
        assert!((modified_friction(0.91, 1.0) - 0.91).abs() < 1e-6);
        assert_eq!(modified_friction(0.6, 0.0), 1.0);
        assert!((modified_friction(0.6, 2.0) - 0.2).abs() < 1e-6);
        assert_eq!(modified_friction(0.6, 100.0), 0.0);
        assert!(modified_friction(0.91, f32::NAN).is_nan());
    }

    /// Minimal `LivingAirWorld` for the climb-boost ordering
    /// test: airborne on a climbable, jumping, with effective
    /// gravity reading the stored vy the way Horizon's slow-
    /// falling cap does (0.01 while falling, else 0.08).
    struct ClimbBoostWorld {
        velocity: Vec3,
    }
    impl LivingAirWorld for ClimbBoostWorld {
        type Error = std::convert::Infallible;
        fn movement_support_position(&mut self) -> Result<BlockPos, Self::Error> {
            Ok(BlockPos::default())
        }
        fn on_ground(&mut self) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn block_friction(&mut self, _position: BlockPos) -> Result<f32, Self::Error> {
            Ok(0.6)
        }
        fn friction_modifier(&mut self) -> Result<f64, Self::Error> {
            Ok(1.0)
        }
        fn speed(&mut self) -> Result<f32, Self::Error> {
            Ok(0.1)
        }
        fn flying_speed(&mut self) -> Result<f32, Self::Error> {
            Ok(0.02)
        }
        fn yaw(&mut self) -> Result<f32, Self::Error> {
            Ok(0.0)
        }
        fn velocity(&self) -> Vec3 {
            self.velocity
        }
        fn set_velocity(&mut self, velocity: Vec3) -> Result<(), Self::Error> {
            self.velocity = velocity;
            Ok(())
        }
        fn on_climbable(&mut self) -> Result<bool, Self::Error> {
            Ok(true)
        }
        fn reset_fall_distance(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
        fn in_scaffolding(&mut self) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn suppressing_ladder_slide(&mut self) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn is_player_class(&self) -> bool {
            true
        }
        fn move_self(
            &mut self,
            _gate: &mut MoveGate,
            _movement: Vec3,
        ) -> Result<(), Self::Error> {
            Ok(())
        }
        fn horizontal_collision(&self) -> bool {
            false
        }
        fn jumping(&self) -> bool {
            true
        }
        fn was_in_powder_snow(&self) -> bool {
            false
        }
        fn can_walk_powder_snow(&mut self) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn levitation_amplifier(&mut self) -> Result<Option<i32>, Self::Error> {
            Ok(None)
        }
        fn is_client_side(&mut self) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn has_chunk_at(&mut self, _position: BlockPos) -> Result<bool, Self::Error> {
            Ok(true)
        }
        fn effective_gravity(&mut self) -> Result<f64, Self::Error> {
            Ok(if self.velocity.y <= 0.0 { 0.01 } else { 0.08 })
        }
        fn y(&self) -> f64 {
            64.0
        }
        fn minimum_y(&mut self) -> Result<i32, Self::Error> {
            Ok(-64)
        }
        fn discard_friction(&mut self) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn air_drag_modifier(&mut self) -> Result<f64, Self::Error> {
            Ok(1.0)
        }
        fn omnidirectional_air_mover(&mut self) -> Result<bool, Self::Error> {
            Ok(false)
        }
    }

    #[test]
    fn climb_boost_is_returned_not_stored_before_gravity() {
        // Falling at -1 on a climbable while jumping: the slide
        // clamp stores -0.15, the boost returns vy = 0.2 without
        // storing it, so effective gravity still sees the
        // falling stored vy and applies the slow-falling 0.01.
        // Final stored vy is (0.2 - 0.01) * 0.98, not the
        // (0.2 - 0.08) * 0.98 a prematurely stored boost gives.
        let mut world = ClimbBoostWorld {
            velocity: Vec3::new(0.0, -1.0, 0.0),
        };
        let mut gate = MoveGate::new();
        travel_in_air(&mut world, &mut gate, Vec3::ZERO).unwrap();
        assert!((world.velocity.y - 0.1862).abs() < 1e-6);
    }
}
