//! LivingEntity water/lava travel and fluid escape/buoyancy velocity updates.
//!
//! Horizon copy first: the trait travel steps below are the copied
//! `LivingEntity.travelInWater/travelInLava` ordering (acceleration,
//! move, drag, falling adjustment, extra gravity, jump-out, ridden
//! float). Bedrock harmonization is the `bedrock_*` boundary at the
//! bottom: the Bedrock server predicts from auth input with a swim
//! target speed (Depth Strider already folded in by the caller) and
//! resolves collision after velocity shaping, so that boundary reuses
//! the same Horizon drag / falling-adjustment / extra-gravity /
//! jump-out cores instead of a second local copy of those numbers.
use crate::living_air::{LivingAirWorld, move_relative};
use crate::move_gate::MoveGate;
use horizon_core::geometry::Vec3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TravelFluidTag {
    Lava,
    EntityFloatable,
}

/// The tunable inputs to the existing water and lava travel steps.
pub struct FluidTravelValues {
    pub acceleration: f32,
    pub horizontal_drag: f64,
    pub vertical_drag: f64,
    pub falling_adjustment: bool,
    pub extra_gravity_factor: f64,
    pub climb_impulse: Option<f64>,
}

pub trait LivingFluidWorld: LivingAirWorld {
    fn in_water(&mut self) -> Result<bool, Self::Error>;
    fn sprinting(&mut self) -> Result<bool, Self::Error>;
    fn water_slow_down(&mut self) -> Result<f32, Self::Error>;
    fn water_movement_efficiency(&mut self) -> Result<f64, Self::Error>;
    fn dolphins_grace(&mut self) -> Result<bool, Self::Error>;
    fn fluid_height(&mut self, tag: TravelFluidTag) -> Result<f64, Self::Error>;
    fn fluid_jump_threshold(&mut self) -> Result<f64, Self::Error>;
    fn is_free(&mut self, offset: Vec3) -> Result<bool, Self::Error>;
    fn is_vehicle(&mut self) -> Result<bool, Self::Error>;
    fn can_float_while_ridden(&mut self) -> Result<bool, Self::Error>;
    fn fluid_travel_listened(&self) -> bool {
        false
    }
    /// Water passes `None` for depth; an editor that needs it may read its water immersion.
    /// Lava passes `Some(deep)`, the depth used to choose its defaults.
    fn edit_fluid_travel(&mut self, _lava_deep: Option<bool>, _values: &mut FluidTravelValues) {}
}

/// Horizon `getFluidFallingAdjustedMovement` core, shared by the
/// trait travel steps and the Bedrock boundary below.
fn falling_adjusted_velocity(
    gravity: f64,
    sprinting: bool,
    falling: bool,
    mut velocity: Vec3,
) -> Vec3 {
    if gravity != 0.0 && !sprinting {
        velocity.y = if falling
            && (velocity.y - 0.005).abs() >= 0.003
            && (velocity.y - gravity / 16.0).abs() < 0.003
        {
            -0.003
        } else {
            velocity.y - gravity / 16.0
        };
    }
    velocity
}

pub fn fluid_falling_adjusted_movement<W: LivingFluidWorld>(
    world: &mut W,
    gravity: f64,
    falling: bool,
    velocity: Vec3,
) -> Result<Vec3, W::Error> {
    Ok(falling_adjusted_velocity(
        gravity,
        world.sprinting()?,
        falling,
        velocity,
    ))
}

/// Horizon `jumpOutOfFluid` probe offset: the box the entity would
/// occupy stepped up 0.6 from its pre-move height. Only the
/// horizontal velocity enters the offset; Horizon probes
/// `(velocity.x, 0.6 - y + old_y, velocity.z)`, so a rising or
/// sinking swimmer still probes exactly the 0.6 step, not a step
/// shifted by its vertical velocity.
fn jump_out_probe(velocity: Vec3, y: f64, old_y: f64) -> Vec3 {
    Vec3::new(
        velocity.x,
        f64::from(0.6f32) - y + old_y,
        velocity.z,
    )
}
pub fn jump_out_of_fluid<W: LivingFluidWorld>(world: &mut W, old_y: f64) -> Result<(), W::Error> {
    let mut velocity = world.velocity();
    if world.horizontal_collision() {
        let probe = jump_out_probe(velocity, world.y(), old_y);
        if world.is_free(probe)? {
            velocity.y = f64::from(0.3f32);
            world.set_velocity(velocity)?;
        }
    }
    Ok(())
}
pub fn travel_in_water<W: LivingFluidWorld>(
    world: &mut W,
    gate: &mut MoveGate,
    input: Vec3,
    gravity: f64,
    falling: bool,
    old_y: f64,
) -> Result<(), W::Error> {
    let mut slowdown = if world.sprinting()? {
        0.9f32
    } else {
        world.water_slow_down()?
    };
    let mut speed = 0.02f32;
    let mut efficiency = world.water_movement_efficiency()? as f32;
    if !world.on_ground()? {
        efficiency *= 0.5;
    }
    if efficiency > 0.0 {
        slowdown += (0.54600006f32 - slowdown) * efficiency;
        speed += (world.speed()? - speed) * efficiency;
    }
    if world.dolphins_grace()? {
        slowdown = 0.96;
    }
    let mut values = water_travel_values(speed, slowdown);
    if world.fluid_travel_listened() {
        world.edit_fluid_travel(None, &mut values);
    }
    move_relative(world, input, values.acceleration)?;
    world.move_self(gate, world.velocity())?;
    let velocity = dragged_velocity(world, &values)?;
    let velocity = if values.falling_adjustment {
        fluid_falling_adjusted_movement(world, gravity, falling, velocity)?
    } else {
        velocity
    };
    world.set_velocity(velocity)?;
    add_extra_gravity(world, gravity, values.extra_gravity_factor)?;
    jump_out_of_fluid(world, old_y)
}
pub fn travel_in_lava<W: LivingFluidWorld>(
    world: &mut W,
    gate: &mut MoveGate,
    input: Vec3,
    gravity: f64,
    falling: bool,
    old_y: f64,
) -> Result<(), W::Error> {
    let defaults = lava_travel_values;
    let mut edited = None;
    if world.fluid_travel_listened() {
        // The policy needs the tracked depth before acceleration. Without a
        // listener keep vanilla's depth read after the move.
        let shallow = world.fluid_height(TravelFluidTag::Lava)? <= world.fluid_jump_threshold()?;
        let deep = !shallow;
        let mut values = defaults(deep);
        world.edit_fluid_travel(Some(deep), &mut values);
        edited = Some(values);
    }
    move_relative(
        world,
        input,
        edited.as_ref().map_or(0.02, |values| values.acceleration),
    )?;
    world.move_self(gate, world.velocity())?;
    let values = match edited {
        Some(values) => values,
        None => {
            let shallow =
                world.fluid_height(TravelFluidTag::Lava)? <= world.fluid_jump_threshold()?;
            defaults(!shallow)
        }
    };
    let velocity = dragged_velocity(world, &values)?;
    world.set_velocity(velocity)?;
    if values.falling_adjustment {
        let velocity = fluid_falling_adjusted_movement(world, gravity, falling, world.velocity())?;
        world.set_velocity(velocity)?;
    }
    add_extra_gravity(world, gravity, values.extra_gravity_factor)?;
    jump_out_of_fluid(world, old_y)
}

/// Horizon lava travel defaults: deep lava drags harder and skips
/// the falling adjustment; shallow lava keeps the water-like 0.8
/// vertical drag plus adjustment. Extra gravity is a quarter of
/// gravity either way.
fn lava_travel_values(deep: bool) -> FluidTravelValues {
    FluidTravelValues {
        acceleration: 0.02,
        horizontal_drag: 0.5,
        vertical_drag: if deep { 0.5 } else { f64::from(0.8f32) },
        falling_adjustment: !deep,
        extra_gravity_factor: 0.25,
        climb_impulse: None,
    }
}

/// Horizon water travel defaults (slowdown/speed already resolved
/// from sprinting, Depth Strider efficiency and Dolphin's Grace).
fn water_travel_values(acceleration: f32, slowdown: f32) -> FluidTravelValues {
    FluidTravelValues {
        acceleration,
        horizontal_drag: f64::from(slowdown),
        vertical_drag: f64::from(0.8f32),
        falling_adjustment: true,
        extra_gravity_factor: 0.0,
        climb_impulse: Some(0.2),
    }
}

fn dragged_velocity_values(
    mut velocity: Vec3,
    values: &FluidTravelValues,
    horizontal_collision: bool,
    on_climbable: bool,
) -> Vec3 {
    if let Some(impulse) = values.climb_impulse
        && horizontal_collision
        && on_climbable
    {
        velocity.y = impulse;
    }
    Vec3::new(
        velocity.x * values.horizontal_drag,
        velocity.y * values.vertical_drag,
        velocity.z * values.horizontal_drag,
    )
}

fn dragged_velocity<W: LivingFluidWorld>(
    world: &mut W,
    values: &FluidTravelValues,
) -> Result<Vec3, W::Error> {
    let horizontal_collision = world.horizontal_collision();
    // Horizon short-circuits: onClimbable is only read when the
    // climb impulse exists and the entity hit horizontally.
    let on_climbable = values.climb_impulse.is_some()
        && horizontal_collision
        && world.on_climbable()?;
    Ok(dragged_velocity_values(
        world.velocity(),
        values,
        horizontal_collision,
        on_climbable,
    ))
}

fn extra_gravity_velocity(velocity: Vec3, gravity: f64, factor: f64) -> Vec3 {
    if factor != 0.0 && gravity != 0.0 {
        Vec3::new(
            velocity.x + 0.0,
            velocity.y + -gravity * factor,
            velocity.z + 0.0,
        )
    } else {
        velocity
    }
}

fn add_extra_gravity<W: LivingFluidWorld>(
    world: &mut W,
    gravity: f64,
    factor: f64,
) -> Result<(), W::Error> {
    if factor != 0.0 && gravity != 0.0 {
        let velocity = extra_gravity_velocity(world.velocity(), gravity, factor);
        world.set_velocity(velocity)?;
    }
    Ok(())
}

pub fn float_in_liquid_while_ridden<W: LivingFluidWorld>(
    world: &mut W,
    tag: TravelFluidTag,
) -> Result<(), W::Error> {
    if world.is_vehicle()? && world.can_float_while_ridden()? {
        let threshold = world.fluid_jump_threshold()?;
        if world.fluid_height(tag)? > threshold {
            let velocity = world.velocity();
            world.set_velocity(Vec3::new(
                velocity.x + 0.0,
                velocity.y + f64::from(0.04f32),
                velocity.z + 0.0,
            ))?;
        }
    }
    Ok(())
}
/// Horizon travel dispatch for an entity already known to be in
/// fluid: water when `in_water`, lava otherwise. The air branch
/// of Horizon `travel` is `living_air`'s; calling this dry would
/// wrongly apply lava travel, so the caller owns the in-fluid
/// gate (the Bedrock caller gates on sampled water/lava cells
/// and uses the `bedrock_*` boundary below).
pub fn travel_in_fluid<W: LivingFluidWorld>(
    world: &mut W,
    gate: &mut MoveGate,
    input: Vec3,
) -> Result<(), W::Error> {
    let falling = world.velocity().y <= 0.0;
    let old_y = world.y();
    let gravity = world.effective_gravity()?;
    if world.in_water()? {
        travel_in_water(world, gate, input, gravity, falling, old_y)?;
    } else {
        travel_in_lava(world, gate, input, gravity, falling, old_y)?;
    }
    float_in_liquid_while_ridden(world, TravelFluidTag::EntityFloatable)
}

/// Bedrock player fluid-velocity boundary inputs. The caller owns
/// auth-input decoding, the swim target speed (wade / sprint-swim /
/// lava targets with Depth Strider already applied, blocks per tick)
/// and collision resolution after shaping; this module owns the
/// velocity numbers so no local duplicate remains in the caller.
#[derive(Clone, Copy, Debug)]
pub struct BedrockFluidTravel {
    pub velocity: Vec3,
    /// Unit-ish desired horizontal direction from auth input.
    pub direction_x: f64,
    pub direction_z: f64,
    /// Target horizontal speed in blocks per tick.
    pub swim_target: f64,
    pub in_lava: bool,
    /// Head submerged in lava: Horizon deep-lava defaults apply.
    /// Feet-only lava is shallow (0.8 vertical drag + adjustment).
    pub lava_deep: bool,
    pub sprinting: bool,
    pub gravity: f64,
}

/// Shape one tick of Bedrock player fluid velocity.
///
/// Horizontal motion lerps toward the caller's swim target (Bedrock
/// auth-input prediction; Horizon's acceleration/slowdown pair is
/// the Java-client form of the same travel step and stays in
/// `travel_in_water` above). The lerp's retention is Horizon's
/// horizontal drag for the medium -- water slowdown 0.8, sprinting
/// 0.9, lava 0.5 -- so the approach factor is its complement and
/// the terminal speed stays the caller's target; a fixed 0.2
/// approach wrongly gave lava water's glide and sprint-swim
/// wading's retention. (Depth Strider / Dolphin's Grace stay
/// folded into the caller's target, so their slowdown shift is
/// not re-derived here.) Vertical motion is Horizon's: the
/// water/lava travel values' vertical drag, the falling adjustment
/// (skipped while sprinting, as Horizon does), and lava's quarter
/// extra gravity. Swim-up jump impulse and the sprint-swim look
/// bend stay with their existing owners (`living_motion` /
/// `player_travel`) in the caller, applied after this shaping.
pub fn bedrock_fluid_velocity(input: BedrockFluidTravel) -> Vec3 {
    // Bedrock boundary hardening, same contract as the sibling
    // `bedrock_*` boundaries: non-finite inputs read as zero
    // instead of poisoning the shaped velocity, a negative swim
    // target is no target, gravity stays in its attribute range
    // [-1, 1] (a finite-but-huge gravity would otherwise launch
    // vy through the falling adjustment / lava extra gravity,
    // as in `bedrock_water_climb_velocity` below), and the
    // direction is clamped to the unit disc (Horizon
    // `getInputVector` normalizes input longer than 1; partial
    // analog input below 1 is kept), so `swim_target` stays the
    // terminal horizontal speed even for a diagonal direction.
    let finite = |value: f64| if value.is_finite() { value } else { 0.0 };
    let mut velocity = Vec3::new(
        finite(input.velocity.x),
        finite(input.velocity.y),
        finite(input.velocity.z),
    );
    let (mut direction_x, mut direction_z) =
        (finite(input.direction_x), finite(input.direction_z));
    // Scale by the largest component before the length check: the
    // true length of a finite huge diagonal (e.g. 1.5e308, 1.5e308)
    // overflows to infinity, and dividing by infinity would zero
    // the direction instead of normalizing it to the unit disc.
    let direction_scale = direction_x.abs().max(direction_z.abs());
    if direction_scale > 1.0 {
        let scaled_x = direction_x / direction_scale;
        let scaled_z = direction_z / direction_scale;
        let scaled_len = scaled_x.hypot(scaled_z);
        direction_x = scaled_x / scaled_len;
        direction_z = scaled_z / scaled_len;
    } else {
        let direction_len = direction_x.hypot(direction_z);
        if direction_len > 1.0 {
            direction_x /= direction_len;
            direction_z /= direction_len;
        }
    }
    let swim_target = finite(input.swim_target).max(0.0);
    let gravity = finite(input.gravity).clamp(-1.0, 1.0);
    let values = if input.in_lava {
        lava_travel_values(input.lava_deep)
    } else {
        water_travel_values(0.02, if input.sprinting { 0.9 } else { 0.8 })
    };
    let approach = 1.0 - values.horizontal_drag;
    // Retention form of the same lerp: forming
    // `target - velocity` first overflows to infinity for
    // finite-but-huge opposite-sign velocity/target pairs,
    // poisoning the shaped velocity the hardening above exists
    // to prevent; the convex combination stays finite.
    velocity.x = velocity.x * values.horizontal_drag
        + direction_x * swim_target * approach;
    velocity.z = velocity.z * values.horizontal_drag
        + direction_z * swim_target * approach;
    velocity.y *= values.vertical_drag;
    if values.falling_adjustment {
        velocity = falling_adjusted_velocity(
            gravity,
            input.sprinting,
            velocity.y <= 0.0,
            velocity,
        );
    }
    velocity = extra_gravity_velocity(
        velocity,
        gravity,
        values.extra_gravity_factor,
    );
    velocity
}

/// Bedrock boundary for Horizon `jumpOutOfFluid`, called after the
/// caller's collision resolve: a horizontally blocked swimmer whose
/// stepped-up probe box is free gets the 0.3 upward velocity that
/// climbs onto the bank. `is_free` receives Horizon's probe offset
/// and answers whether the entity box moved by it is collision-free;
/// it is only consulted on horizontal collision, as in Horizon.
pub fn bedrock_jump_out_of_fluid(
    velocity: Vec3,
    horizontal_collision: bool,
    y: f64,
    old_y: f64,
    is_free: impl FnOnce(Vec3) -> bool,
) -> Vec3 {
    let finite = |value: f64| if value.is_finite() { value } else { 0.0 };
    let velocity = Vec3::new(
        finite(velocity.x),
        finite(velocity.y),
        finite(velocity.z),
    );
    // A non-finite height makes the probe offset meaningless;
    // Horizon never probes with one, and the caller's is_free
    // must not be asked to judge a NaN box. Finite heights can
    // still overflow the offset itself (opposite-sign extremes
    // near f64::MAX), so the probe is checked before is_free
    // sees it, not just its inputs.
    if horizontal_collision && y.is_finite() && old_y.is_finite() {
        let probe = jump_out_probe(velocity, y, old_y);
        if probe.y.is_finite() && is_free(probe) {
            return Vec3::new(velocity.x, f64::from(0.3f32), velocity.z);
        }
    }
    velocity
}

/// Bedrock boundary for the climb step of Horizon
/// `travelInWater`: a swimmer who hit horizontally while on a
/// climbable (ladder/vine in or beside the water) gets the 0.2
/// climb impulse, dragged by water's 0.8 vertical drag and then
/// falling-adjusted like the rest of water travel, so the stored
/// vertical velocity for the next tick is 0.155 (0.16 sprinting,
/// when Horizon skips the adjustment). Lava travel has no such
/// step, so the caller gates this on water, not lava.
///
/// This was missing from the Bedrock boundary: the caller's fluid
/// branch preempts its climbable branch, and `jumpOutOfFluid`
/// cannot substitute -- its stepped-up probe box still holds
/// water against a submerged ladder, so `is_free` answers false
/// and the swimmer sinks while pressing into the ladder instead
/// of climbing it. The impulse replaces `velocity_y` rather than
/// adding to it, so calling this after the caller's collision
/// resolve (where it already computes `horizontal_collision` for
/// `bedrock_jump_out_of_fluid`, with its sampled climbable fact)
/// does not double-apply the drag/adjustment
/// `bedrock_fluid_velocity` already shaped into `velocity_y`;
/// call it before the jump-out so Horizon's 0.3 can still
/// override when the probe box is free, as in `travelInWater`'s
/// ordering. `gravity` is the effective gravity; it is clamped
/// to the vanilla gravity attribute range [-1, 1] like the
/// sibling `bedrock_*` boundaries, and non-finite inputs read as
/// zero instead of poisoning the stored velocity.
///
/// Caller wiring is owed by the integrator (shared caller): no
/// production caller yet, so this is not live behavior.
pub fn bedrock_water_climb_velocity(
    velocity_y: f64,
    horizontal_collision: bool,
    on_climbable: bool,
    sprinting: bool,
    gravity: f64,
) -> f64 {
    let velocity_y = if velocity_y.is_finite() {
        velocity_y
    } else {
        0.0
    };
    if !(horizontal_collision && on_climbable) {
        return velocity_y;
    }
    // Only the climb impulse and vertical drag of the water
    // values are read here; acceleration/slowdown shape the
    // horizontal travel in `bedrock_fluid_velocity`.
    let values = water_travel_values(0.02, 0.8);
    let dragged = dragged_velocity_values(
        Vec3::new(0.0, velocity_y, 0.0),
        &values,
        horizontal_collision,
        on_climbable,
    );
    let gravity = if gravity.is_finite() {
        gravity.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    falling_adjusted_velocity(gravity, sprinting, velocity_y <= 0.0, dragged).y
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    fn travel() -> BedrockFluidTravel {
        BedrockFluidTravel {
            velocity: Vec3::ZERO,
            direction_x: 0.0,
            direction_z: 1.0,
            swim_target: 1.4 / 20.0,
            in_lava: false,
            lava_deep: false,
            sprinting: false,
            gravity: 0.08,
        }
    }

    #[test]
    fn water_wade_lerps_to_target_and_sinks_by_horizon_adjustment() {
        let v = bedrock_fluid_velocity(travel());
        assert!((v.z - (1.4 / 20.0) * (1.0 - f64::from(0.8f32))).abs() < 1e-12);
        // 0 * 0.8 - gravity/16.
        assert!((v.y - -0.005).abs() < 1e-12);
        let mut sinking = travel();
        sinking.velocity = Vec3::new(0.0, -0.1, 0.07);
        let v = bedrock_fluid_velocity(sinking);
        assert!((v.z - 0.07).abs() < 1e-12);
        assert!((v.y - (-0.1 * f64::from(0.8f32) - 0.005)).abs() < 1e-12);
    }

    #[test]
    fn sprinting_skips_falling_adjustment() {
        let mut input = travel();
        input.sprinting = true;
        input.swim_target = 2.2 / 20.0;
        input.velocity = Vec3::new(0.0, -0.1, 0.0);
        let v = bedrock_fluid_velocity(input);
        // Sprint slowdown 0.9 retention: approach is 0.1, not the
        // wading 0.2, toward the higher sprint target.
        assert!((v.z - (2.2 / 20.0) * (1.0 - f64::from(0.9f32))).abs() < 1e-12);
        // Drag only: no -0.005 falling adjustment while sprinting.
        assert!((v.y - -0.1 * f64::from(0.8f32)).abs() < 1e-12);
    }

    #[test]
    fn lava_deep_and_shallow_use_horizon_travel_values() {
        let mut deep = travel();
        deep.in_lava = true;
        deep.lava_deep = true;
        deep.swim_target = 0.9 / 20.0;
        deep.velocity = Vec3::new(0.0, -0.1, 0.09);
        let v = bedrock_fluid_velocity(deep);
        // Deep: *0.5, no falling adjustment, -gravity/4.
        assert!((v.y - (-0.05 - 0.02)).abs() < 1e-12);
        // Lava horizontal drag 0.5: halfway from 0.09 to the
        // 0.045 target in one tick, not water's 0.8 retention.
        assert!((v.z - 0.0675).abs() < 1e-12);

        let mut shallow = deep;
        shallow.lava_deep = false;
        let v = bedrock_fluid_velocity(shallow);
        // Shallow: *0.8, falling adjustment, then extra gravity;
        // horizontal drag is lava's 0.5 either way.
        assert!((v.y - (-0.1 * f64::from(0.8f32) - 0.005 - 0.02)).abs() < 1e-12);
        assert!((v.z - 0.0675).abs() < 1e-12);
    }

    #[test]
    fn jump_out_needs_free_probe() {
        let velocity = Vec3::new(0.05, -0.01, 0.0);
        let out = bedrock_jump_out_of_fluid(velocity, true, 64.0, 64.0, |probe| {
            assert!((probe.x - 0.05).abs() < 1e-12);
            // Horizon probes the 0.6 step from the pre-move
            // height; vertical velocity must not shift it, or a
            // rising swimmer probes above the bank it cannot
            // step onto and a sinking one probes into it.
            assert!((probe.y - f64::from(0.6f32)).abs() < 1e-12);
            true
        });
        for vy in [0.3, -0.3] {
            let _ = bedrock_jump_out_of_fluid(
                Vec3::new(0.05, vy, 0.0),
                true,
                63.9,
                64.0,
                |probe| {
                    assert!(
                        (probe.y - (f64::from(0.6f32) - 63.9 + 64.0)).abs()
                            < 1e-12
                    );
                    false
                },
            );
        }
        assert!((out.y - f64::from(0.3f32)).abs() < 1e-12);
        let blocked =
            bedrock_jump_out_of_fluid(velocity, true, 64.0, 64.0, |_| false);
        assert_eq!(blocked.y, -0.01);
        let unblocked = bedrock_jump_out_of_fluid(velocity, false, 64.0, 64.0, |_| {
            panic!("probe must not run without horizontal collision")
        });
        assert_eq!(unblocked.y, -0.01);
        let nan_height = bedrock_jump_out_of_fluid(
            Vec3::new(f64::NAN, -0.01, 0.0),
            true,
            f64::NAN,
            64.0,
            |_| panic!("probe must not run with non-finite height"),
        );
        assert_eq!(nan_height.x, 0.0);
        assert_eq!(nan_height.y, -0.01);
        // Finite but opposite-sign extreme heights overflow the
        // probe offset to infinity; is_free must not be asked to
        // judge that box either, and no jump impulse is granted.
        for (y, old_y) in [(-1.7e308, 1.7e308), (1.7e308, -1.7e308)] {
            let out = bedrock_jump_out_of_fluid(velocity, true, y, old_y, |_| {
                panic!("probe must not run when its offset overflows")
            });
            assert_eq!(out.y, -0.01);
        }
    }

    #[test]
    fn water_climb_impulse_needs_collision_and_climbable() {
        // Horizon travelInWater: vy = 0.2, * 0.8 vertical drag,
        // then the falling adjustment (-gravity/16 = -0.005).
        let vy = bedrock_water_climb_velocity(-0.1, true, true, false, 0.08);
        assert!((vy - (0.2 * f64::from(0.8f32) - 0.005)).abs() < 1e-12);
        // Sprinting skips the falling adjustment, as in Horizon.
        let vy = bedrock_water_climb_velocity(-0.1, true, true, true, 0.08);
        assert!((vy - 0.2 * f64::from(0.8f32)).abs() < 1e-12);
        // No horizontal hit or nothing climbable: stored vy is
        // returned unchanged (already shaped by the fluid step).
        assert_eq!(
            bedrock_water_climb_velocity(-0.1, false, true, false, 0.08),
            -0.1
        );
        assert_eq!(
            bedrock_water_climb_velocity(-0.1, true, false, false, 0.08),
            -0.1
        );
        // Non-finite stored vy restarts from rest; a huge gravity
        // clamps to the attribute range instead of launching the
        // stored velocity, and non-finite gravity adjusts nothing.
        assert_eq!(
            bedrock_water_climb_velocity(f64::NAN, false, true, false, 0.08),
            0.0
        );
        let vy = bedrock_water_climb_velocity(-0.1, true, true, false, 1e30);
        assert!((vy - (0.2 * f64::from(0.8f32) - 1.0 / 16.0)).abs() < 1e-12);
        let vy =
            bedrock_water_climb_velocity(-0.1, true, true, false, f64::NAN);
        assert!((vy - 0.2 * f64::from(0.8f32)).abs() < 1e-12);
    }

    #[test]
    fn diagonal_direction_clamps_to_unit_disc() {
        let mut input = travel();
        input.direction_x = 1.0;
        input.direction_z = 1.0;
        let v = bedrock_fluid_velocity(input);
        let each = (1.4 / 20.0) / std::f64::consts::SQRT_2
            * (1.0 - f64::from(0.8f32));
        assert!((v.x - each).abs() < 1e-12);
        assert!((v.z - each).abs() < 1e-12);
        // Partial analog input below unit length is preserved.
        input.direction_x = 0.0;
        input.direction_z = 0.5;
        let v = bedrock_fluid_velocity(input);
        assert!((v.z - each / std::f64::consts::SQRT_2).abs() < 1e-12);
    }

    #[test]
    fn huge_finite_diagonal_direction_still_normalizes() {
        // The true length of (1.5e308, 1.5e308) overflows f64; the
        // clamp must still yield the unit diagonal, not zero.
        let mut input = travel();
        input.direction_x = 1.5e308;
        input.direction_z = 1.5e308;
        let v = bedrock_fluid_velocity(input);
        let each = (1.4 / 20.0) / std::f64::consts::SQRT_2
            * (1.0 - f64::from(0.8f32));
        assert!((v.x - each).abs() < 1e-12);
        assert!((v.z - each).abs() < 1e-12);
    }

    #[test]
    fn huge_opposite_velocity_and_target_stay_finite() {
        // `target - velocity` would overflow to infinity here;
        // the retention-form lerp is the convex combination of
        // velocity (water drag retention) and target (approach).
        let mut input = travel();
        input.velocity = Vec3::new(0.0, 0.0, -1.7e308);
        input.swim_target = 1.7e308;
        let v = bedrock_fluid_velocity(input);
        let drag = f64::from(0.8f32);
        let expected = -1.7e308 * drag + 1.7e308 * (1.0 - drag);
        assert!(v.z.is_finite());
        assert!((v.z / expected - 1.0).abs() < 1e-12);
    }

    #[test]
    fn huge_gravity_clamps_to_attribute_range() {
        // Gravity stays in the vanilla attribute range [-1, 1]
        // like the sibling `bedrock_*` boundaries: a finite but
        // huge gravity must not launch vy through the falling
        // adjustment (water) or the quarter extra gravity
        // (deep lava), where the stored f32 would overflow.
        let mut input = travel();
        input.gravity = 1e30;
        let v = bedrock_fluid_velocity(input);
        // 0 * 0.8 - 1/16, not -1e30/16.
        assert!((v.y - -1.0 / 16.0).abs() < 1e-12);
        input.gravity = -1e30;
        let v = bedrock_fluid_velocity(input);
        assert!((v.y - 1.0 / 16.0).abs() < 1e-12);

        let mut deep = travel();
        deep.in_lava = true;
        deep.lava_deep = true;
        deep.velocity = Vec3::new(0.0, -0.1, 0.0);
        deep.gravity = -1e30;
        let v = bedrock_fluid_velocity(deep);
        // Deep: -0.1 * 0.5, no falling adjustment, -(-1)/4.
        assert!((v.y - (-0.05 + 0.25)).abs() < 1e-12);
        // In-range gravity is untouched.
        let v = bedrock_fluid_velocity(travel());
        assert!((v.y - -0.005).abs() < 1e-12);
    }

    #[test]
    fn non_finite_inputs_do_not_poison_velocity() {
        let mut input = travel();
        input.velocity = Vec3::new(f64::NAN, f64::INFINITY, 0.0);
        input.direction_x = f64::NAN;
        input.swim_target = f64::NAN;
        input.gravity = f64::INFINITY;
        assert_eq!(bedrock_fluid_velocity(input), Vec3::ZERO);
        input.swim_target = -1.0;
        input.gravity = 0.08;
        let v = bedrock_fluid_velocity(input);
        assert_eq!(v.x, 0.0);
        assert_eq!(v.z, 0.0);
    }
}
