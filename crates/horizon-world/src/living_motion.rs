//! Default living jump, gravity, flight-speed and air-drag calculations.
use crate::living_air::modified_friction;
use horizon_core::geometry::{Vec3, trig};

pub trait LivingMotionWorld {
    type Error;
    fn velocity(&self) -> Vec3;
    fn set_velocity(&mut self, velocity: Vec3) -> Result<(), Self::Error>;
    fn jump_strength(&mut self) -> Result<f64, Self::Error>;
    fn block_jump_factor(&mut self) -> Result<f32, Self::Error>;
    fn has_jump_boost(&mut self) -> Result<bool, Self::Error>;
    fn jump_boost_amplifier(&mut self) -> Result<i32, Self::Error>;
    fn sprinting(&mut self) -> Result<bool, Self::Error>;
    fn yaw(&mut self) -> Result<f32, Self::Error>;
    fn mark_needs_sync(&mut self);
    fn no_gravity(&mut self) -> Result<bool, Self::Error>;
    fn gravity_attribute(&mut self) -> Result<f64, Self::Error>;
    fn has_slow_falling(&mut self) -> Result<bool, Self::Error>;
    fn controlling_passenger_is_player(&mut self) -> Result<bool, Self::Error>;
    fn speed(&mut self) -> Result<f32, Self::Error>;
    fn omnidirectional_air_mover(&mut self) -> Result<bool, Self::Error>;
    fn air_drag_modifier(&mut self) -> Result<f64, Self::Error>;
    /// The last word on `LivingEntity.getJumpPower` before `jumpFromGround` uses it.
    fn adjust_jump_power(&mut self, power: f32) -> f32 {
        power
    }
}
pub fn jump_boost_power<W: LivingMotionWorld>(world: &mut W) -> Result<f32, W::Error> {
    Ok(if world.has_jump_boost()? {
        0.1f32 * (world.jump_boost_amplifier()? as f32 + 1.0)
    } else {
        0.0
    })
}
pub fn jump_power<W: LivingMotionWorld>(world: &mut W, scale: f32) -> Result<f32, W::Error> {
    let strength = world.jump_strength()? as f32 * scale;
    let strength = strength * world.block_jump_factor()?;
    let power = strength + jump_boost_power(world)?;
    Ok(world.adjust_jump_power(power))
}
/// Native addDeltaMovement ignores nonfinite additions, but does not reject
/// a nonfinite existing velocity or overflow in the resulting sum.
pub fn add_delta_movement<W: LivingMotionWorld>(
    world: &mut W,
    delta: Vec3,
) -> Result<(), W::Error> {
    if delta.x.is_finite() && delta.y.is_finite() && delta.z.is_finite() {
        let old = world.velocity();
        world.set_velocity(Vec3::new(old.x + delta.x, old.y + delta.y, old.z + delta.z))?;
    }
    Ok(())
}
pub fn jump_from_ground<W: LivingMotionWorld>(world: &mut W) -> Result<(), W::Error> {
    let power = jump_power(world, 1.0)?;
    if power <= 1.0e-5f32 {
        return Ok(());
    }
    let mut velocity = world.velocity();
    velocity.y = if power.is_nan() || velocity.y.is_nan() {
        f64::NAN
    } else {
        f64::from(power).max(velocity.y)
    };
    world.set_velocity(velocity)?;
    if world.sprinting()? {
        let angle = f64::from(world.yaw()? * trig::DEG_TO_RAD);
        add_delta_movement(
            world,
            Vec3::new(
                f64::from(-trig::sin(angle)) * 0.2,
                0.0,
                f64::from(trig::cos(angle)) * 0.2,
            ),
        )?;
    }
    world.mark_needs_sync();
    Ok(())
}
pub fn gravity<W: LivingMotionWorld>(world: &mut W) -> Result<f64, W::Error> {
    if world.no_gravity()? {
        Ok(0.0)
    } else {
        world.gravity_attribute()
    }
}
pub fn effective_gravity<W: LivingMotionWorld>(world: &mut W) -> Result<f64, W::Error> {
    if world.velocity().y <= 0.0 && world.has_slow_falling()? {
        let gravity = gravity(world)?;
        Ok(if gravity.is_nan() {
            gravity
        } else {
            gravity.min(0.01)
        })
    } else {
        gravity(world)
    }
}
pub fn apply_gravity<W: LivingMotionWorld>(world: &mut W) -> Result<(), W::Error> {
    // Vanilla `applyGravity` subtracts `getEffectiveGravity`, not
    // the raw attribute: falling with Slow Falling caps the pull
    // at 0.01 (see `effective_gravity` above).
    let gravity = effective_gravity(world)?;
    if gravity != 0.0 {
        // It goes through `addDeltaMovement`, which ignores a
        // non-finite addition: a NaN/infinite gravity attribute
        // (which `effective_gravity` deliberately preserves at
        // this trait level) must leave the velocity untouched,
        // not poison it via a direct set.
        add_delta_movement(world, Vec3::new(0.0, -gravity, 0.0))?;
    }
    Ok(())
}
pub fn swim_vertical<W: LivingMotionWorld>(world: &mut W, up: bool) -> Result<(), W::Error> {
    let old = world.velocity();
    let amount = f64::from(0.04f32);
    world.set_velocity(Vec3::new(
        old.x + 0.0,
        old.y + if up { amount } else { -amount },
        old.z + 0.0,
    ))
}
pub fn default_flying_speed<W: LivingMotionWorld>(world: &mut W) -> Result<f32, W::Error> {
    if world.controlling_passenger_is_player()? {
        Ok(world.speed()? * 0.1f32)
    } else {
        Ok(0.02)
    }
}
pub fn air_drag<W: LivingMotionWorld>(world: &mut W) -> Result<f32, W::Error> {
    let drag = if world.omnidirectional_air_mover()? {
        0.91
    } else {
        0.98
    };
    Ok(modified_friction(drag, world.air_drag_modifier()? as f32))
}

/// Bedrock harmonization boundary: the live Bedrock server stores
/// velocity/attributes/effects as plain fields, not a Java
/// `LivingEntity`, so this adapter feeds those stored values into
/// the copied Horizon calculations above — this module stays the
/// single owner of jump power, sprint-jump impulse, effective
/// gravity (incl. the slow-falling cap), swim-vertical step and
/// air drag. Yaw is Bedrock degrees with yaw 0 = +Z, matching the
/// `-sin(yaw), cos(yaw)` sprint impulse Horizon computes.
struct BedrockLivingMotion {
    velocity: Vec3,
    jump_strength: f64,
    block_jump_factor: f32,
    jump_boost_amplifier: Option<i32>,
    sprinting: bool,
    yaw: f32,
    needs_sync: bool,
    no_gravity: bool,
    gravity: f64,
    slow_falling: bool,
    controlling_passenger_is_player: bool,
    speed: f32,
    omnidirectional_air_mover: bool,
    air_drag_modifier: f64,
}
impl BedrockLivingMotion {
    #[inline]
    fn new(velocity: Vec3) -> Self {
        Self {
            velocity,
            jump_strength: 0.42,
            block_jump_factor: 1.0,
            jump_boost_amplifier: None,
            sprinting: false,
            yaw: 0.0,
            needs_sync: false,
            no_gravity: false,
            gravity: 0.08,
            slow_falling: false,
            controlling_passenger_is_player: false,
            speed: 0.0,
            omnidirectional_air_mover: false,
            air_drag_modifier: 1.0,
        }
    }
}
impl LivingMotionWorld for BedrockLivingMotion {
    type Error = std::convert::Infallible;
    #[inline]
    fn velocity(&self) -> Vec3 {
        self.velocity
    }
    #[inline]
    fn set_velocity(&mut self, velocity: Vec3) -> Result<(), Self::Error> {
        self.velocity = velocity;
        Ok(())
    }
    #[inline]
    fn jump_strength(&mut self) -> Result<f64, Self::Error> {
        Ok(self.jump_strength)
    }
    #[inline]
    fn block_jump_factor(&mut self) -> Result<f32, Self::Error> {
        Ok(self.block_jump_factor)
    }
    #[inline]
    fn has_jump_boost(&mut self) -> Result<bool, Self::Error> {
        Ok(self.jump_boost_amplifier.is_some())
    }
    #[inline]
    fn jump_boost_amplifier(&mut self) -> Result<i32, Self::Error> {
        Ok(self.jump_boost_amplifier.unwrap_or(0))
    }
    #[inline]
    fn sprinting(&mut self) -> Result<bool, Self::Error> {
        Ok(self.sprinting)
    }
    #[inline]
    fn yaw(&mut self) -> Result<f32, Self::Error> {
        Ok(self.yaw)
    }
    #[inline]
    fn mark_needs_sync(&mut self) {
        self.needs_sync = true;
    }
    #[inline]
    fn no_gravity(&mut self) -> Result<bool, Self::Error> {
        Ok(self.no_gravity)
    }
    #[inline]
    fn gravity_attribute(&mut self) -> Result<f64, Self::Error> {
        Ok(self.gravity)
    }
    #[inline]
    fn has_slow_falling(&mut self) -> Result<bool, Self::Error> {
        Ok(self.slow_falling)
    }
    #[inline]
    fn controlling_passenger_is_player(&mut self) -> Result<bool, Self::Error> {
        Ok(self.controlling_passenger_is_player)
    }
    #[inline]
    fn speed(&mut self) -> Result<f32, Self::Error> {
        Ok(self.speed)
    }
    #[inline]
    fn omnidirectional_air_mover(&mut self) -> Result<bool, Self::Error> {
        Ok(self.omnidirectional_air_mover)
    }
    #[inline]
    fn air_drag_modifier(&mut self) -> Result<f64, Self::Error> {
        Ok(self.air_drag_modifier)
    }
}

/// Horizon `jumpFromGround` on stored Bedrock state. `None` when
/// the jump power is at/below Horizon's `1.0e-5` gate (no jump,
/// no sync mark); otherwise the new velocity, with vertical
/// velocity raised to at least the jump power and the sprint
/// impulse added along yaw.
pub fn bedrock_jump_from_ground(
    velocity: Vec3,
    jump_strength: f64,
    block_jump_factor: f32,
    jump_boost_amplifier: Option<i32>,
    sprinting: bool,
    yaw: f32,
) -> Option<Vec3> {
    // Stored Bedrock state can be corrupt/restored non-finite
    // (the caller filters the attribute, but this adapter is the
    // boundary): NaN power slips past Horizon's `<= 1.0e-5` gate
    // (`NaN <= x` is false) and would mark a phantom jump with
    // NaN velocity, and a non-finite sprint yaw poisons the
    // horizontal impulse the same way. No jump instead.
    if !jump_strength.is_finite()
        || !block_jump_factor.is_finite()
        || !velocity.x.is_finite()
        || !velocity.y.is_finite()
        || !velocity.z.is_finite()
        || (sprinting && !yaw.is_finite())
    {
        return None;
    }
    // Same stored-state boundary for the velocity itself, the
    // one input above that was only checked finite: a corrupt
    // finite component (1e308) passed straight through (`max`
    // keeps a huge vy, the sprint impulse barely dents a huge
    // vx/vz) and was stored back to be integrated next tick.
    // Clamp each component to the 32 blocks/tick bound the
    // post-move velocity boundary uses — far above terminal
    // fall (3.92) and explosion launches, so legitimate motion
    // is untouched.
    let velocity = Vec3::new(
        velocity.x.clamp(-32.0, 32.0),
        velocity.y.clamp(-32.0, 32.0),
        velocity.z.clamp(-32.0, 32.0),
    );
    let mut world = BedrockLivingMotion::new(velocity);
    // Same stored-state boundary as the amplifier/gravity clamps:
    // the caller passes the raw attribute override, whose storage
    // does not range-check, so a finite-but-huge override (1e30)
    // launched vy to that value and a negative one cancelled Jump
    // Boost below Horizon's gate. The vanilla jump-strength
    // attribute range is [0, 32] (default 0.42), as gravity's is
    // [-1, 1] below.
    world.jump_strength = jump_strength.clamp(0.0, 32.0);
    // Same boundary for the block factor: its bundle loader only
    // rejects non-finite coefficients, so a finite-but-out-of-range
    // jumpFactor reached here raw — 100.0 launched vy to 42 and
    // -100.0 cancelled Jump Boost below Horizon's gate (the same
    // suppression the negative-strength clamp above fixes), while
    // f32::MAX rejected the jump outright instead of clamping like
    // strength/gravity do. Vanilla block jump factors live in
    // [0, 1] (1.0 default, 0.5 honey).
    world.block_jump_factor = block_jump_factor.clamp(0.0, 1.0);
    // The caller passes the raw stored amplifier, and restored
    // state can bypass apply_effect's clamp (the same reason
    // `effect_level` clamps to 0..=255): unclamped, a corrupt
    // i32::MAX amplifier launches the player at vy ~= 2.1e8 and
    // a negative one silently suppresses the jump entirely.
    world.jump_boost_amplifier =
        jump_boost_amplifier.map(|amplifier| amplifier.clamp(0, 255));
    world.sprinting = sprinting;
    // Wrap a finite-but-huge stored yaw into one turn: the
    // caller only filters non-finite yaw, and past ~5e16
    // degrees the sine table's `angle * SCALE as i64` index
    // saturates, so sin and cos read the same table entry and
    // the 0.2 sprint impulse collapses to ~2.7e-5 in an
    // arbitrary direction. Wrapping is direction-identical;
    // yaw inside one turn is left bit-exact. Only a sprint
    // jump reads yaw (`jump_from_ground` queries it inside
    // the sprint branch alone), so skip the `rem_euclid`
    // fmod entirely when not sprinting — the raw stored yaw,
    // finite or not, is then never read.
    world.yaw = if sprinting && yaw.abs() >= 360.0 {
        yaw.rem_euclid(360.0)
    } else {
        yaw
    };
    jump_from_ground(&mut world).ok()?;
    // A finite-but-huge strength narrows to f32 infinity in
    // `jump_power`; never hand the caller a non-finite velocity
    // to store.
    (world.needs_sync
        && world.velocity.x.is_finite()
        && world.velocity.y.is_finite()
        && world.velocity.z.is_finite())
    .then_some(world.velocity)
}

/// Horizon effective gravity on stored Bedrock state: zero under
/// no-gravity, capped at `0.01` while falling with slow falling.
/// `#[inline]`: non-generic `pub` fns are not inlined across the
/// crate boundary without it, and this runs per entity per tick;
/// inlining also lets the caller drop the adapter fields this
/// path never reads. (The generic trait fns above need no hint —
/// they already codegen in the caller crate.)
#[inline]
pub fn bedrock_effective_gravity(
    velocity_y: f64,
    gravity_attribute: f64,
    slow_falling: bool,
    no_gravity: bool,
) -> f64 {
    // Non-finite stored vy restarts from rest, as in
    // `bedrock_swim_vertical`: NaN compares false against
    // `<= 0.0`, so it would bypass the slow-falling cap below
    // and apply full gravity to a corrupt velocity.
    let velocity_y = if velocity_y.is_finite() { velocity_y } else { 0.0 };
    let mut world = BedrockLivingMotion::new(Vec3::new(0.0, velocity_y, 0.0));
    // Non-finite stored attribute: fall back to the vanilla
    // default instead of propagating NaN/infinity into the
    // post-move velocity (the trait calculation above keeps
    // Horizon's NaN-preserving semantics; this is the Bedrock
    // stored-state boundary, like the amplifier clamp). A
    // finite-but-huge stored value is clamped to the vanilla
    // gravity attribute's [-1, 1] range the same way: the
    // caller only filters non-finite overrides, and post-move
    // decay caps falling speed but not rising, so an unclamped
    // gravity of -3e38 would launch vy to +infinity when the
    // caller stores it back as f32.
    world.gravity = if gravity_attribute.is_finite() {
        gravity_attribute.clamp(-1.0, 1.0)
    } else {
        0.08
    };
    world.slow_falling = slow_falling;
    world.no_gravity = no_gravity;
    effective_gravity(&mut world).unwrap_or(0.08)
}

/// Horizon air-drag retention (`0.98`, or `0.91` for
/// omnidirectional air movers, through the air-drag modifier;
/// modifier `1.0` is the vanilla identity).
#[inline]
pub fn bedrock_air_drag(omnidirectional_air_mover: bool, air_drag_modifier: f64) -> f64 {
    let mut world = BedrockLivingMotion::new(Vec3::new(0.0, 0.0, 0.0));
    world.omnidirectional_air_mover = omnidirectional_air_mover;
    // NaN modifier survives `modified_friction`'s clamp as NaN
    // drag and poisons acceleration/decay; the vanilla identity
    // modifier is 1.0. (Infinite modifiers already clamp to the
    // 0/1 retention bounds there.)
    world.air_drag_modifier = if air_drag_modifier.is_nan() {
        1.0
    } else {
        air_drag_modifier
    };
    f64::from(air_drag(&mut world).unwrap_or(0.98))
}

/// Horizon swim vertical step (`±0.04`); any tighter Bedrock-side
/// cap on the result stays with the caller.
#[inline]
pub fn bedrock_swim_vertical(velocity_y: f64, up: bool) -> f64 {
    // Non-finite stored vy restarts from rest rather than
    // propagating NaN through the swim step. A corrupt
    // finite-but-huge vy clamps to the same 32 blocks/tick
    // component bound `bedrock_jump_from_ground` uses instead
    // of passing through (1e308 + 0.04 is still 1e308) to be
    // stored back and integrated next tick; legitimate swim
    // speeds are far inside the bound, so they are untouched.
    let velocity_y = if velocity_y.is_finite() {
        velocity_y.clamp(-32.0, 32.0)
    } else {
        0.0
    };
    let mut world = BedrockLivingMotion::new(Vec3::new(0.0, velocity_y, 0.0));
    let _ = swim_vertical(&mut world, up);
    world.velocity.y
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::geometry::{Vec3, trig};

    struct Jumper {
        velocity: Vec3,
        sprinting: bool,
        yaw: f32,
        synced: bool,
    }
    impl LivingMotionWorld for Jumper {
        type Error = ();
        fn velocity(&self) -> Vec3 {
            self.velocity
        }
        fn set_velocity(&mut self, velocity: Vec3) -> Result<(), ()> {
            self.velocity = velocity;
            Ok(())
        }
        fn jump_strength(&mut self) -> Result<f64, ()> {
            Ok(0.42)
        }
        fn block_jump_factor(&mut self) -> Result<f32, ()> {
            Ok(1.0)
        }
        fn has_jump_boost(&mut self) -> Result<bool, ()> {
            Ok(false)
        }
        fn jump_boost_amplifier(&mut self) -> Result<i32, ()> {
            Ok(0)
        }
        fn sprinting(&mut self) -> Result<bool, ()> {
            Ok(self.sprinting)
        }
        fn yaw(&mut self) -> Result<f32, ()> {
            Ok(self.yaw)
        }
        fn mark_needs_sync(&mut self) {
            self.synced = true;
        }
        fn no_gravity(&mut self) -> Result<bool, ()> {
            Ok(false)
        }
        fn gravity_attribute(&mut self) -> Result<f64, ()> {
            Ok(0.08)
        }
        fn has_slow_falling(&mut self) -> Result<bool, ()> {
            Ok(false)
        }
        fn controlling_passenger_is_player(&mut self) -> Result<bool, ()> {
            Ok(false)
        }
        fn speed(&mut self) -> Result<f32, ()> {
            Ok(0.1)
        }
        fn omnidirectional_air_mover(&mut self) -> Result<bool, ()> {
            Ok(false)
        }
        fn air_drag_modifier(&mut self) -> Result<f64, ()> {
            Ok(0.0)
        }
    }

    fn impulse(yaw: f32) -> (f64, f64) {
        let angle = f64::from(yaw * trig::DEG_TO_RAD);
        (
            f64::from(-trig::sin(angle)) * 0.2,
            f64::from(trig::cos(angle)) * 0.2,
        )
    }

    /// LivingEntity.jumpFromGround: a sprint adds ~0.2 along look; a walk does not.
    #[test]
    fn sprint_jump_adds_look_direction_impulse() {
        for yaw in [0.0, 45.0, 90.0, 180.0, 270.0, 300.0] {
            let before = Vec3::new(0.13, -0.08, -0.05);
            let mut sprinting = Jumper {
                velocity: before,
                sprinting: true,
                yaw,
                synced: false,
            };
            jump_from_ground(&mut sprinting).unwrap();
            let (dx, dz) = impulse(yaw);
            let horizontal = ((dx * dx) + (dz * dz)).sqrt();
            assert!(
                (horizontal - 0.2).abs() < 1.0e-4,
                "yaw {yaw}: impulse length {horizontal}"
            );
            assert!(
                (sprinting.velocity.x - (before.x + dx)).abs() < 1.0e-9,
                "yaw {yaw}: x {:?} expected {}",
                sprinting.velocity,
                before.x + dx
            );
            assert!((sprinting.velocity.z - (before.z + dz)).abs() < 1.0e-9);
            // jump_power narrows the 0.42 strength through float, as vanilla does.
            let jump_y = f64::from(0.42_f32);
            assert!((sprinting.velocity.y - jump_y).abs() < 1.0e-9);
            assert!(sprinting.synced);

            let mut walking = Jumper {
                velocity: before,
                sprinting: false,
                yaw,
                synced: false,
            };
            jump_from_ground(&mut walking).unwrap();
            assert_eq!(walking.velocity.x, before.x);
            assert_eq!(walking.velocity.z, before.z);
            assert!((walking.velocity.y - jump_y).abs() < 1.0e-9);
        }
    }

    /// `applyGravity` adds `(0, -gravity, 0)` through
    /// `addDeltaMovement`, so a non-finite gravity attribute is
    /// ignored entirely instead of poisoning the velocity.
    #[test]
    fn apply_gravity_ignores_nonfinite_gravity() {
        let before = Vec3::new(0.13, -0.5, -0.05);
        for gravity in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut world = BedrockLivingMotion::new(before);
            world.gravity = gravity;
            apply_gravity(&mut world).unwrap();
            assert_eq!(world.velocity, before, "gravity {gravity}");
        }
        // Finite gravity still subtracts exactly, and no-gravity
        // still suppresses it.
        let mut world = BedrockLivingMotion::new(before);
        apply_gravity(&mut world).unwrap();
        assert_eq!(world.velocity, Vec3::new(before.x, before.y - 0.08, before.z));
        let mut world = BedrockLivingMotion::new(before);
        world.no_gravity = true;
        apply_gravity(&mut world).unwrap();
        assert_eq!(world.velocity, before);
    }

    /// Regression: `applyGravity` subtracts the *effective*
    /// gravity, so falling with Slow Falling pulls at the 0.01
    /// cap, not the raw 0.08 attribute; rising (or no effect)
    /// keeps the full pull, and a NaN attribute under Slow
    /// Falling is still ignored via `addDeltaMovement`.
    #[test]
    fn apply_gravity_uses_slow_falling_cap() {
        for (vy, slow_falling, expected) in [
            (-0.5, true, -0.5 - 0.01),
            (0.0, true, -0.01),
            (0.5, true, 0.5 - 0.08),
            (-0.5, false, -0.5 - 0.08),
        ] {
            let mut world = BedrockLivingMotion::new(Vec3::new(0.13, vy, -0.05));
            world.slow_falling = slow_falling;
            apply_gravity(&mut world).unwrap();
            assert_eq!(
                world.velocity,
                Vec3::new(0.13, expected, -0.05),
                "vy {vy} slow_falling {slow_falling}"
            );
        }
        let before = Vec3::new(0.13, -0.5, -0.05);
        let mut world = BedrockLivingMotion::new(before);
        world.slow_falling = true;
        world.gravity = f64::NAN;
        apply_gravity(&mut world).unwrap();
        assert_eq!(world.velocity, before);
    }

    #[test]
    fn bedrock_adapter_owns_jump_gravity_drag_and_swim() {
        // Jump Boost I adds 0.1*(amplifier+1) over the 0.42
        // strength; sprint impulse is 0.2 along yaw (90 = -X).
        let v = bedrock_jump_from_ground(
            Vec3::new(0.0, -0.1, 0.0),
            0.42,
            1.0,
            Some(0),
            true,
            90.0,
        )
        .expect("jump power above the gate");
        assert!((v.y - f64::from(0.42_f32 + 0.1)).abs() < 1.0e-9);
        assert!((v.x + 0.2).abs() < 1.0e-4, "x {}", v.x);
        assert!(v.z.abs() < 1.0e-4, "z {}", v.z);
        // Zero strength and no boost: Horizon's gate, no jump.
        assert!(bedrock_jump_from_ground(
            Vec3::new(0.0, 0.0, 0.0),
            0.0,
            1.0,
            None,
            false,
            0.0,
        )
        .is_none());
        // Corrupt restored amplifier is clamped to the stored
        // 0..=255 range effect_level uses: i32::MAX must not
        // launch at vy ~= 2.1e8, and a negative amplifier must
        // not suppress the jump below the plain 0.42 strength.
        let clamped = bedrock_jump_from_ground(
            Vec3::new(0.0, 0.0, 0.0),
            0.42,
            1.0,
            Some(i32::MAX),
            false,
            0.0,
        )
        .expect("clamped amplifier still jumps");
        assert!(
            (clamped.y - f64::from(0.42_f32 + 0.1f32 * 256.0)).abs() < 1.0e-4,
            "vy {}",
            clamped.y
        );
        let negative = bedrock_jump_from_ground(
            Vec3::new(0.0, 0.0, 0.0),
            0.42,
            1.0,
            Some(-10),
            false,
            0.0,
        )
        .expect("negative amplifier clamps to Jump Boost I");
        assert!((negative.y - f64::from(0.42_f32 + 0.1)).abs() < 1.0e-9);
        // Finite-but-huge stored jump strength clamps to the
        // vanilla attribute range [0, 32]: 1e30 must not launch
        // vy to 1e30, and a negative override must not cancel
        // Jump Boost (clamped to 0, the boost alone still jumps).
        let huge = bedrock_jump_from_ground(
            Vec3::new(0.0, 0.0, 0.0),
            1.0e30,
            1.0,
            None,
            false,
            0.0,
        )
        .expect("clamped jump strength still jumps");
        assert!((huge.y - 32.0).abs() < 1.0e-9, "vy {}", huge.y);
        let negative_strength = bedrock_jump_from_ground(
            Vec3::new(0.0, 0.0, 0.0),
            -100.0,
            1.0,
            Some(0),
            false,
            0.0,
        )
        .expect("negative strength clamps to 0, boost still jumps");
        assert!((negative_strength.y - f64::from(0.1_f32)).abs() < 1.0e-9);
        // Out-of-range finite block jump factor clamps to the
        // vanilla [0, 1] range (1.0 default, 0.5 honey): 100.0
        // must not launch vy to 42, f32::MAX clamps like huge
        // strength/gravity instead of rejecting the jump, and
        // -100.0 clamps to 0 so Jump Boost alone still jumps
        // instead of being cancelled below the gate.
        for factor in [100.0, f32::MAX] {
            let clamped_factor = bedrock_jump_from_ground(
                Vec3::new(0.0, 0.0, 0.0),
                0.42,
                factor,
                None,
                false,
                0.0,
            )
            .expect("clamped block factor still jumps");
            assert!(
                (clamped_factor.y - f64::from(0.42_f32)).abs() < 1.0e-9,
                "factor {factor}: vy {}",
                clamped_factor.y
            );
        }
        let negative_factor = bedrock_jump_from_ground(
            Vec3::new(0.0, 0.0, 0.0),
            0.42,
            -100.0,
            Some(0),
            false,
            0.0,
        )
        .expect("negative factor clamps to 0, boost still jumps");
        assert!((negative_factor.y - f64::from(0.1_f32)).abs() < 1.0e-9);
        // Honey's in-range 0.5 factor is untouched by the clamp.
        let honey = bedrock_jump_from_ground(
            Vec3::new(0.0, 0.0, 0.0),
            0.42,
            0.5,
            None,
            false,
            0.0,
        )
        .expect("honey factor still jumps");
        assert!((honey.y - f64::from(0.42_f32 * 0.5)).abs() < 1.0e-9);
        // Finite-but-huge stored yaw wraps into one turn instead
        // of saturating the sine-table index (sin and cos would
        // read the same entry and the sprint impulse would
        // collapse from 0.2 to ~2.7e-5); a whole extra turn is
        // direction-identical to the unwrapped yaw.
        for yaw in [f32::MAX, -f32::MAX] {
            let huge_yaw = bedrock_jump_from_ground(
                Vec3::new(0.0, 0.0, 0.0),
                0.42,
                1.0,
                None,
                true,
                yaw,
            )
            .expect("huge finite yaw still sprint-jumps");
            let horizontal = (huge_yaw.x * huge_yaw.x + huge_yaw.z * huge_yaw.z).sqrt();
            assert!(
                (horizontal - 0.2).abs() < 1.0e-4,
                "yaw {yaw}: impulse length {horizontal}"
            );
            assert!((huge_yaw.y - f64::from(0.42_f32)).abs() < 1.0e-9);
        }
        let extra_turn = bedrock_jump_from_ground(
            Vec3::new(0.0, 0.0, 0.0),
            0.42,
            1.0,
            None,
            true,
            450.0,
        )
        .expect("450 degree yaw sprint-jumps like 90");
        assert!((extra_turn.x + 0.2).abs() < 1.0e-4, "x {}", extra_turn.x);
        assert!(extra_turn.z.abs() < 1.0e-4, "z {}", extra_turn.z);
        // Yaw is read only by the sprint impulse, so a
        // non-sprinting jump ignores the stored yaw entirely:
        // corrupt non-finite or huge yaw must neither reject
        // the jump nor move it horizontally (and the wrap
        // fmod is skipped on this path).
        for yaw in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, -450.0] {
            let walk = bedrock_jump_from_ground(
                Vec3::new(0.13, -0.08, -0.05),
                0.42,
                1.0,
                None,
                false,
                yaw,
            )
            .expect("non-sprinting jump ignores stored yaw");
            assert_eq!(walk.x, 0.13, "yaw {yaw}");
            assert_eq!(walk.z, -0.05, "yaw {yaw}");
            assert!((walk.y - f64::from(0.42_f32)).abs() < 1.0e-9, "yaw {yaw}");
        }
        // Corrupt finite-but-huge stored velocity clamps to the
        // 32 blocks/tick component bound instead of passing
        // through to be stored back and integrated: vy stays at
        // the bound (not 1e308), and the sprint impulse still
        // lands on the clamped horizontal components.
        let huge_velocity = bedrock_jump_from_ground(
            Vec3::new(1.0e308, 1.0e308, -1.0e308),
            0.42,
            1.0,
            None,
            true,
            0.0,
        )
        .expect("clamped velocity still jumps");
        assert_eq!(huge_velocity.x, 32.0);
        assert_eq!(huge_velocity.y, 32.0);
        assert!((huge_velocity.z - (-32.0 + 0.2)).abs() < 1.0e-4, "z {}", huge_velocity.z);
        // A legitimate launch velocity inside the bound is
        // untouched: vy above the jump power is kept, not
        // lowered to it.
        let launched = bedrock_jump_from_ground(
            Vec3::new(5.0, 10.0, -5.0),
            0.42,
            1.0,
            None,
            false,
            0.0,
        )
        .expect("in-range launch velocity still jumps");
        assert_eq!(launched, Vec3::new(5.0, 10.0, -5.0));
        // Effective gravity: slow falling caps only while falling.
        assert_eq!(bedrock_effective_gravity(-0.5, 0.08, true, false), 0.01);
        assert_eq!(bedrock_effective_gravity(0.5, 0.08, true, false), 0.08);
        assert_eq!(bedrock_effective_gravity(-0.5, 0.08, false, false), 0.08);
        assert_eq!(bedrock_effective_gravity(-0.5, 0.08, true, true), 0.0);
        // Air drag retention and the swim step.
        assert!((bedrock_air_drag(false, 1.0) - f64::from(0.98_f32)).abs() < 1.0e-12);
        assert!((bedrock_air_drag(true, 1.0) - f64::from(0.91_f32)).abs() < 1.0e-12);
        assert!((bedrock_swim_vertical(0.1, true) - (0.1 + f64::from(0.04_f32))).abs() < 1.0e-12);
        assert!((bedrock_swim_vertical(0.1, false) - (0.1 - f64::from(0.04_f32))).abs() < 1.0e-12);
        // Corrupt non-finite stored state at the adapter boundary:
        // NaN jump power must not slip past the <= 1.0e-5 gate as
        // a phantom jump, and NaN yaw must not poison a sprint.
        // (Huge finite strength/factor are clamped above.)
        for (strength, factor, vel, sprinting, yaw) in [
            (f64::NAN, 1.0, Vec3::new(0.0, 0.0, 0.0), false, 0.0),
            (f64::INFINITY, 1.0, Vec3::new(0.0, 0.0, 0.0), false, 0.0),
            (0.42, f32::NAN, Vec3::new(0.0, 0.0, 0.0), false, 0.0),
            (0.42, 1.0, Vec3::new(f64::NAN, 0.0, 0.0), false, 0.0),
            (0.42, 1.0, Vec3::new(0.0, 0.0, 0.0), true, f32::NAN),
        ] {
            assert!(
                bedrock_jump_from_ground(vel, strength, factor, None, sprinting, yaw).is_none(),
                "strength {strength} factor {factor} vel {vel:?} yaw {yaw}"
            );
        }
        // Non-finite gravity attribute falls back to vanilla 0.08
        // (still slow-falling capped while falling); NaN air-drag
        // modifier is the identity; NaN swim vy restarts from rest.
        assert_eq!(bedrock_effective_gravity(-0.5, f64::NAN, false, false), 0.08);
        assert_eq!(bedrock_effective_gravity(-0.5, f64::INFINITY, true, false), 0.01);
        // Finite-but-huge stored gravity clamps to the vanilla
        // attribute range [-1, 1] (slow-falling cap still wins
        // while falling); unclamped, -3e38 would launch vy to
        // +infinity through the uncapped rising side of decay.
        assert_eq!(bedrock_effective_gravity(-0.5, 100.0, false, false), 1.0);
        assert_eq!(bedrock_effective_gravity(0.5, -100.0, false, false), -1.0);
        assert_eq!(bedrock_effective_gravity(-0.5, -3.0e38, true, false), -1.0);
        assert_eq!(bedrock_effective_gravity(-0.5, 100.0, true, false), 0.01);
        // Non-finite stored vy restarts from rest: NaN must not
        // bypass the slow-falling cap (`NaN <= 0.0` is false),
        // and without slow falling gravity is unchanged.
        for vy in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(bedrock_effective_gravity(vy, 0.08, true, false), 0.01);
            assert_eq!(bedrock_effective_gravity(vy, 0.08, false, false), 0.08);
        }
        assert!((bedrock_air_drag(false, f64::NAN) - f64::from(0.98_f32)).abs() < 1.0e-12);
        assert!((bedrock_swim_vertical(f64::NAN, true) - f64::from(0.04_f32)).abs() < 1.0e-12);
        // Corrupt finite-but-huge stored swim vy clamps to the
        // 32 blocks/tick bound (the step still lands on top, as
        // the sprint impulse lands on the clamped jump
        // velocity); boundary and in-bound speeds are untouched,
        // and infinite vy still restarts from rest, not the bound.
        assert!(
            (bedrock_swim_vertical(1.0e308, true) - (32.0 + f64::from(0.04_f32))).abs() < 1.0e-12
        );
        assert!(
            (bedrock_swim_vertical(-1.0e308, false) - (-32.0 - f64::from(0.04_f32))).abs()
                < 1.0e-12
        );
        assert!(
            (bedrock_swim_vertical(32.0, false) - (32.0 - f64::from(0.04_f32))).abs() < 1.0e-12
        );
        assert!(
            (bedrock_swim_vertical(-10.0, true) - (-10.0 + f64::from(0.04_f32))).abs() < 1.0e-12
        );
        for vy in [f64::INFINITY, f64::NEG_INFINITY] {
            assert!((bedrock_swim_vertical(vy, false) + f64::from(0.04_f32)).abs() < 1.0e-12);
        }
    }
}
