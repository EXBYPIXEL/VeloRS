//! LivingEntity's fluid refresh and landing effects around base fall handling.
use crate::fall_damage::{FallDamageWorld, check_fall_damage};
use horizon_core::{geometry::Vec3, position::BlockPos};

pub trait LivingLandingWorld: FallDamageWorld {
    fn update_fluid_interaction(&mut self) -> Result<bool, Self::Error>;
    /// Native level type identity, independent of its client-side flag.
    fn is_server_level(&self) -> bool;
    fn on_changed_block(&mut self, position: BlockPos) -> Result<(), Self::Error>;
    fn safe_fall_distance(&mut self) -> Result<f64, Self::Error>;
    fn state_is_air(&mut self, state: Self::State) -> Result<bool, Self::Error>;
    fn block_position(&mut self) -> Result<BlockPos, Self::Error>;
    /// Dispatch BLOCK particles with zero axis spread and the supplied speed.
    fn landing_particles(
        &mut self,
        state: Self::State,
        position: Vec3,
        count: i32,
        speed: f64,
    ) -> Result<(), Self::Error>;
    fn clear_last_climbable_position(&mut self);
}

/// Preserve callbacks' field mutations and partial state on failure. The
/// landing position and state are the original movement phase's arguments.
pub fn check_living_fall_damage<W: LivingLandingWorld>(
    world: &mut W,
    dy: f64,
    on_ground: bool,
    state: W::State,
    landing: BlockPos,
) -> Result<(), W::Error> {
    if !world.is_in_water()? {
        world.update_fluid_interaction()?;
    }
    if world.is_server_level() && on_ground && world.fall_distance() > 0.0 {
        world.on_changed_block(landing)?;
        let power = world.fall_distance() + 1.0e-6 - world.safe_fall_distance()?;
        let power = f64::from((power.floor() as i32).max(0));
        if power > 0.0 && !world.state_is_air(state)? {
            let mut position = world.position();
            let current = world.block_position()?;
            if landing.x != current.x || landing.z != current.z {
                let dx = position.x - f64::from(landing.x) - 0.5;
                let dz = position.z - f64::from(landing.z) - 0.5;
                // Math.max propagates NaN; Rust's max selects the other operand.
                let scale = if dx.is_nan() || dz.is_nan() {
                    f64::NAN
                } else {
                    dx.abs().max(dz.abs())
                };
                position.x = f64::from(landing.x) + 0.5 + dx / scale * 0.5;
                position.z = f64::from(landing.z) + 0.5 + dz / scale * 0.5;
            }
            let magnitude = (f64::from(0.2f32) + power / 15.0).min(2.5);
            world.landing_particles(
                state,
                position,
                (150.0 * magnitude) as i32,
                f64::from(0.15f32),
            )?;
        }
    }
    check_fall_damage(world, dy, on_ground, state, landing)?;
    if on_ground {
        world.clear_last_climbable_position();
    }
    Ok(())
}

/// Bedrock harmonization: the live server keeps fall state as stored
/// fields (stored `fall_distance`, safe-fall attribute, landing
/// block name) instead of a `LivingEntity` object, so the copied
/// `check_living_fall_damage` runs over this stored-state world and
/// its callbacks come back as a plan the caller applies: the
/// changed-block notification, the landing-particle burst (Java
/// `BLOCK` particles; Bedrock has no count/speed particle packet for
/// this, so the caller maps a present burst onto the actor dust
/// event and the client renders it), the distance handed to
/// `fall_on` (the fall-damage input), and the climbable clear.
/// `fall_distance` is the distance stored *before* this move and
/// `dy` is the move's actual vertical displacement: Horizon's
/// wrap reads the stored distance for the changed-block gate and
/// the particle power, and only the base `check_fall_damage` it
/// then calls accumulates `dy` before handing the total to
/// `fall_on`. Feeding an already-accumulated distance with
/// `dy = 0` (the old split) fired the burst one tick early --
/// a landing tick that crossed the safe distance produced
/// particles Horizon never sends, at a count one tick too
/// large. Water/reset-block contact stays the caller's gate,
/// exactly as on the existing damage paths: a reset contact
/// passes a zeroed stored distance and `dy = 0`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BedrockLanding {
    pub changed_block: Option<BlockPos>,
    pub particles: Option<BedrockLandingParticles>,
    pub fall_on_distance: Option<f64>,
    pub cleared_climbable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BedrockLandingParticles {
    pub position: Vec3,
    pub count: i32,
    pub speed: f64,
}

pub fn bedrock_landing(
    fall_distance: f64,
    dy: f64,
    safe_fall_distance: f64,
    landing_is_air: bool,
    position: Vec3,
    landing: BlockPos,
) -> BedrockLanding {
    struct Stored {
        fall_distance: f64,
        safe_fall_distance: f64,
        position: Vec3,
        plan: BedrockLanding,
    }
    impl FallDamageWorld for Stored {
        type Error = std::convert::Infallible;
        type State = bool;
        fn is_in_water(&mut self) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn fall_distance(&self) -> f64 {
            self.fall_distance
        }
        fn set_fall_distance(&mut self, distance: f64) {
            self.fall_distance = distance;
        }
        fn fall_on(
            &mut self,
            _state: bool,
            _position: BlockPos,
            distance: f64,
        ) -> Result<(), Self::Error> {
            // Inputs are guarded finite below, so a non-finite
            // total here is accumulation overflow (Horizon's
            // `(float) dy` cast saturates past `f32::MAX`), not
            // corrupt stored state: saturate to `f64::MAX`,
            // exactly as `bedrock_fall_distance_after_move` does
            // for the stored distance. Dropping it made the
            // largest falls deal no damage at all. NaN cannot
            // arise from the guarded inputs and stays no fall.
            if distance == f64::INFINITY {
                self.plan.fall_on_distance = Some(f64::MAX);
            } else if distance.is_finite() && distance > 0.0 {
                self.plan.fall_on_distance = Some(distance);
            }
            Ok(())
        }
        fn position(&self) -> Vec3 {
            self.position
        }
        fn supporting_block(&self) -> Option<BlockPos> {
            None
        }
        fn block_state(
            &mut self,
            _position: BlockPos,
        ) -> Result<bool, Self::Error> {
            Ok(true)
        }
        fn hit_ground(
            &mut self,
            _position: Vec3,
            _state: bool,
        ) -> Result<(), Self::Error> {
            Ok(())
        }
        fn reset_fall_distance(&mut self) -> Result<(), Self::Error> {
            self.fall_distance = 0.0;
            Ok(())
        }
    }
    impl LivingLandingWorld for Stored {
        fn update_fluid_interaction(&mut self) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn is_server_level(&self) -> bool {
            true
        }
        fn on_changed_block(
            &mut self,
            position: BlockPos,
        ) -> Result<(), Self::Error> {
            self.plan.changed_block = Some(position);
            Ok(())
        }
        fn safe_fall_distance(&mut self) -> Result<f64, Self::Error> {
            Ok(self.safe_fall_distance)
        }
        fn state_is_air(&mut self, state: bool) -> Result<bool, Self::Error> {
            Ok(state)
        }
        fn block_position(&mut self) -> Result<BlockPos, Self::Error> {
            Ok(BlockPos::new(
                self.position.x.floor() as i32,
                self.position.y.floor() as i32,
                self.position.z.floor() as i32,
            ))
        }
        fn landing_particles(
            &mut self,
            _state: bool,
            position: Vec3,
            count: i32,
            speed: f64,
        ) -> Result<(), Self::Error> {
            self.plan.particles = Some(BedrockLandingParticles {
                position,
                count,
                speed,
            });
            Ok(())
        }
        fn clear_last_climbable_position(&mut self) {
            self.plan.cleared_climbable = true;
        }
    }
    // Corrupt stored state reads as no fall, matching
    // `bedrock_fall_distance_after_move`'s guard, so it cannot
    // resurrect into a burst or a damage input. A non-finite
    // displacement is corrupt movement, not a landing: like
    // `check_fall_damage` and the accumulation wrapper, it
    // preserves the stored fall (zeroing both erased a real
    // fall's burst and damage on the landing tick, even though
    // the same tick's accumulation wrapper kept the distance).
    let (fall_distance, dy) = if !fall_distance.is_finite() {
        (0.0, 0.0)
    } else if dy.is_finite() {
        (fall_distance.max(0.0), dy)
    } else {
        (fall_distance.max(0.0), 0.0)
    };
    // The safe distance is an attribute value (default base 3,
    // never negative in vanilla), so guard it like the stored
    // fall state above: unguarded, a negative or -inf safe value
    // inflated `power` into a maximum burst on a trivial fall,
    // and NaN/+inf silently suppressed the burst on a hard one.
    // A non-finite value reads as the attribute default, matching
    // `bedrock_fall_damage`'s guard on its safe bonus.
    let safe_fall_distance = if safe_fall_distance.is_finite() {
        safe_fall_distance.max(0.0)
    } else {
        3.0
    };
    let mut world = Stored {
        fall_distance,
        safe_fall_distance,
        position,
        plan: BedrockLanding::default(),
    };
    let _ = check_living_fall_damage(
        &mut world,
        dy,
        true,
        landing_is_air,
        landing,
    );
    // The guards above cover the stored fall, `dy` and the safe
    // distance, but not the entity position: a corrupt position
    // still planned a burst -- NaN when it sat in the landing
    // column, NaN again when the edge clamp divided infinity by
    // infinity, or a `y` past `f32` range that the Bedrock wire
    // cast turns into infinity -- and the caller maps any
    // planned burst onto the actor dust event. Suppress only
    // the burst, as `bedrock_water_splash` does for its
    // particles: the changed-block notification, the `fall_on`
    // distance and the climbable clear do not read the position
    // and stay. Filtering the planned position rather than the
    // input keeps the burst the edge clamp legitimately rescues
    // from a huge finite x/z in another column. The clamp also
    // bounds a kept burst to the landing column -- within half
    // a block of its center on x/z, since a same-column
    // position sits inside it and a clamped one lands on its
    // edge -- so a burst outside it means the column comparison
    // was fooled: `block_position`'s `as i32` saturates past
    // the i32 block range, so a position at x = 3e9 read as
    // the i32::MAX column, skipped the clamp and burst
    // ~8.5e8 blocks from the landing block, still inside f32
    // wire range. Suppress that burst too. The same saturation
    // applies on y, which no clamp bounds: the caller derives
    // `landing.y` as `floor(position.y) - 1` through the same
    // saturating `as i32`, so a position at y = 3e9 (or 1e30,
    // still inside f32 wire range) paired with the i32::MAX
    // landing row burst that far above the landing block. A
    // real landing's feet sit in `[landing.y + 1, landing.y + 2)`
    // by that derivation; allow a full block either side of
    // `landing.y + 1` so a supporting block's top (slab, fence)
    // still bursts, and suppress only the far-off burst.
    if let Some(particles) = world.plan.particles {
        let p = particles.position;
        let wire = f64::from(f32::MAX);
        let center_x = f64::from(landing.x) + 0.5;
        let center_z = f64::from(landing.z) + 0.5;
        if !p.is_finite()
            || p.x.abs() > wire
            || p.y.abs() > wire
            || p.z.abs() > wire
            || (p.x - center_x).abs() > 0.5
            || (p.z - center_z).abs() > 0.5
            || (p.y - (f64::from(landing.y) + 1.0)).abs() > 1.0
        {
            world.plan.particles = None;
        }
    }
    world.plan
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    #[test]
    fn hard_landing_plans_particles_and_fall_on() {
        // fall 10, safe 3: power = floor(10 + 1e-6 - 3) = 7,
        // magnitude = min(0.2 + 7/15, 2.5), count = 150 * that.
        let plan = bedrock_landing(
            10.0,
            0.0,
            3.0,
            false,
            Vec3::new(0.5, 64.0, 0.5),
            BlockPos::new(0, 63, 0),
        );
        assert_eq!(plan.changed_block, Some(BlockPos::new(0, 63, 0)));
        assert_eq!(plan.fall_on_distance, Some(10.0));
        assert!(plan.cleared_climbable);
        let particles = plan.particles.expect("hard landing bursts");
        assert_eq!(particles.count, 100);
        assert_eq!(particles.speed, f64::from(0.15f32));
        assert_eq!(particles.position, Vec3::new(0.5, 64.0, 0.5));
    }

    #[test]
    fn soft_or_air_landing_has_no_particles() {
        // Within the safe distance: changed-block still fires
        // (fall > 0) and fall_on still runs, but power floors to 0.
        let soft = bedrock_landing(
            3.5,
            0.0,
            3.0,
            false,
            Vec3::new(0.5, 64.0, 0.5),
            BlockPos::new(0, 63, 0),
        );
        assert_eq!(soft.changed_block, Some(BlockPos::new(0, 63, 0)));
        assert_eq!(soft.fall_on_distance, Some(3.5));
        assert_eq!(soft.particles, None);
        // Air landing state suppresses the burst at any height.
        let air = bedrock_landing(
            30.0,
            0.0,
            3.0,
            true,
            Vec3::new(0.5, 64.0, 0.5),
            BlockPos::new(0, 63, 0),
        );
        assert_eq!(air.particles, None);
        assert_eq!(air.fall_on_distance, Some(30.0));
        // No fall at all: no changed-block, no fall_on, climbable
        // still cleared on ground.
        let none = bedrock_landing(
            0.0,
            0.0,
            3.0,
            false,
            Vec3::new(0.5, 64.0, 0.5),
            BlockPos::new(0, 63, 0),
        );
        assert_eq!(none.changed_block, None);
        assert_eq!(none.fall_on_distance, None);
        assert!(none.cleared_climbable);
    }

    #[test]
    fn offset_landing_clamps_particle_position_to_block() {
        // Landing block in a different column than the entity: the
        // burst position is pulled to that block's edge, as Horizon.
        let plan = bedrock_landing(
            10.0,
            0.0,
            3.0,
            false,
            Vec3::new(2.5, 64.0, 0.5),
            BlockPos::new(0, 63, 0),
        );
        let particles = plan.particles.expect("hard landing bursts");
        assert_eq!(particles.position.x, 1.0);
        assert_eq!(particles.position.z, 0.5);
    }

    #[test]
    fn landing_tick_accumulates_after_particles_not_before() {
        // Horizon order: the wrap reads the pre-move distance for
        // changed-block/particles, then the base check accumulates
        // this tick's dy for fall_on. Stored 3.5 landing with
        // dy -1: power floors from 3.5 (no burst), damage sees 4.5.
        // The old already-accumulated split burst here.
        let plan = bedrock_landing(
            3.5,
            -1.0,
            3.0,
            false,
            Vec3::new(0.5, 64.0, 0.5),
            BlockPos::new(0, 63, 0),
        );
        assert_eq!(plan.changed_block, Some(BlockPos::new(0, 63, 0)));
        assert_eq!(plan.particles, None);
        assert_eq!(plan.fall_on_distance, Some(4.5));
        // A fall that only starts on the landing tick: no
        // changed-block or burst at all, fall_on still gets it.
        let fresh = bedrock_landing(
            0.0,
            -5.0,
            3.0,
            false,
            Vec3::new(0.5, 64.0, 0.5),
            BlockPos::new(0, 63, 0),
        );
        assert_eq!(fresh.changed_block, None);
        assert_eq!(fresh.particles, None);
        assert_eq!(fresh.fall_on_distance, Some(5.0));
        // Corrupt stored state is no fall, as in the accumulation
        // wrapper; a corrupt dy adds nothing.
        let corrupt = bedrock_landing(
            f64::NAN,
            f64::NEG_INFINITY,
            3.0,
            false,
            Vec3::new(0.5, 64.0, 0.5),
            BlockPos::new(0, 63, 0),
        );
        assert_eq!(corrupt.changed_block, None);
        assert_eq!(corrupt.particles, None);
        assert_eq!(corrupt.fall_on_distance, None);
        // A corrupt displacement alone preserves a real stored
        // fall, as in `check_fall_damage` and the accumulation
        // wrapper: the 10-block landing still bursts (count 100)
        // and hands 10 to fall_on, instead of reading as no fall.
        for dy in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let plan = bedrock_landing(
                10.0,
                dy,
                3.0,
                false,
                Vec3::new(0.5, 64.0, 0.5),
                BlockPos::new(0, 63, 0),
            );
            assert_eq!(
                plan.changed_block,
                Some(BlockPos::new(0, 63, 0)),
                "dy={dy}"
            );
            assert_eq!(
                plan.particles.expect("hard landing bursts").count,
                100,
                "dy={dy}"
            );
            assert_eq!(plan.fall_on_distance, Some(10.0), "dy={dy}");
        }
        // Finite inputs whose accumulation overflows saturate
        // instead of reading as no fall, matching the stored
        // distance wrapper: the burst still caps at 375 and the
        // damage input is the largest finite distance.
        let huge = bedrock_landing(
            3.0,
            -1.0e39,
            3.0,
            false,
            Vec3::new(0.5, 64.0, 0.5),
            BlockPos::new(0, 63, 0),
        );
        assert_eq!(huge.fall_on_distance, Some(f64::MAX));
        let stored_huge = bedrock_landing(
            f64::MAX,
            -1.0e39,
            3.0,
            false,
            Vec3::new(0.5, 64.0, 0.5),
            BlockPos::new(0, 63, 0),
        );
        assert_eq!(stored_huge.fall_on_distance, Some(f64::MAX));
        assert_eq!(
            stored_huge.particles.expect("hard landing bursts").count,
            375
        );
    }

    #[test]
    fn corrupt_safe_distance_neither_inflates_nor_suppresses_burst() {
        // Negative safe clamps to 0: a half-block fall floors to
        // power 0, no burst (unguarded it burst at the 375 cap),
        // while changed-block and fall_on still run.
        let negative = bedrock_landing(
            0.5,
            0.0,
            -100.0,
            false,
            Vec3::new(0.5, 64.0, 0.5),
            BlockPos::new(0, 63, 0),
        );
        assert_eq!(negative.particles, None);
        assert_eq!(negative.changed_block, Some(BlockPos::new(0, 63, 0)));
        assert_eq!(negative.fall_on_distance, Some(0.5));
        // Non-finite safe reads as the attribute default 3, so a
        // 10-block fall bursts exactly as with safe = 3 (count
        // 100) instead of NaN/+inf suppressing it or -inf
        // inflating it to the cap.
        for safe in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let plan = bedrock_landing(
                10.0,
                0.0,
                safe,
                false,
                Vec3::new(0.5, 64.0, 0.5),
                BlockPos::new(0, 63, 0),
            );
            assert_eq!(
                plan.particles.expect("hard landing bursts").count,
                100,
                "safe={safe}"
            );
            assert_eq!(plan.fall_on_distance, Some(10.0));
        }
    }

    #[test]
    fn corrupt_position_suppresses_burst_but_keeps_landing() {
        // Regression: the fall/dy/safe guards never covered the
        // entity position, so a corrupt position still planned a
        // burst (NaN in the landing column, NaN from the edge
        // clamp's inf/inf, or a y past f32 range) and the caller
        // turned it into the actor dust event. Only the burst
        // goes: changed-block, fall_on and the climbable clear
        // are position-independent and stay.
        for position in [
            Vec3::new(f64::NAN, 64.0, 0.5),
            Vec3::new(f64::INFINITY, 64.0, 0.5),
            Vec3::new(0.5, 64.0, f64::NEG_INFINITY),
            Vec3::new(0.5, f64::NAN, 0.5),
            Vec3::new(0.5, f64::INFINITY, 0.5),
            Vec3::new(0.5, 1.0e300, 0.5),
        ] {
            let plan = bedrock_landing(
                10.0,
                0.0,
                3.0,
                false,
                position,
                BlockPos::new(0, 63, 0),
            );
            assert_eq!(plan.particles, None, "position={position:?}");
            assert_eq!(
                plan.changed_block,
                Some(BlockPos::new(0, 63, 0)),
                "position={position:?}"
            );
            assert_eq!(plan.fall_on_distance, Some(10.0));
            assert!(plan.cleared_climbable);
        }
        // A huge finite x in another column is not corrupt: the
        // edge clamp pulls the burst onto the landing block, so
        // it stays, exactly as the offset-landing case above.
        let rescued = bedrock_landing(
            10.0,
            0.0,
            3.0,
            false,
            Vec3::new(1.0e300, 64.0, 0.5),
            BlockPos::new(0, 63, 0),
        );
        let particles = rescued.particles.expect("clamped burst stays");
        assert_eq!(particles.count, 100);
        assert_eq!(particles.position, Vec3::new(1.0, 64.0, 0.5));
        // Regression: past the i32 block range, `block_position`
        // saturates, so x = 3e9 read as the i32::MAX landing
        // column (z = -3e9 as i32::MIN), skipped the edge clamp
        // and burst at the raw position, ~8.5e8 blocks from the
        // landing block yet inside f32 wire range. Only the
        // burst goes, as above. The y axis had the same hole
        // with no clamp at all: the caller derives `landing.y`
        // as `floor(position.y) - 1` through the same saturating
        // cast, so y = 3e9 / -3e9 / 1e30 burst that far from the
        // i32::MAX / i32::MIN landing row.
        for (position, landing) in [
            (
                Vec3::new(3.0e9, 64.0, 0.5),
                BlockPos::new(i32::MAX, 63, 0),
            ),
            (
                Vec3::new(0.5, 64.0, -3.0e9),
                BlockPos::new(0, 63, i32::MIN),
            ),
            (
                Vec3::new(0.5, 3.0e9, 0.5),
                BlockPos::new(0, i32::MAX, 0),
            ),
            (
                Vec3::new(0.5, -3.0e9, 0.5),
                BlockPos::new(0, i32::MIN, 0),
            ),
            (
                Vec3::new(0.5, 1.0e30, 0.5),
                BlockPos::new(0, i32::MAX, 0),
            ),
        ] {
            let plan = bedrock_landing(
                10.0,
                0.0,
                3.0,
                false,
                position,
                landing,
            );
            assert_eq!(plan.particles, None, "position={position:?}");
            assert_eq!(plan.changed_block, Some(landing));
            assert_eq!(plan.fall_on_distance, Some(10.0));
            assert!(plan.cleared_climbable);
        }
        // The extreme column itself is not corrupt: centered in
        // the i32::MAX column, the burst stays at that center.
        let extreme = bedrock_landing(
            10.0,
            0.0,
            3.0,
            false,
            Vec3::new(f64::from(i32::MAX) + 0.5, 64.0, 0.5),
            BlockPos::new(i32::MAX, 63, 0),
        );
        let particles = extreme.particles.expect("extreme column bursts");
        assert_eq!(particles.count, 100);
        assert_eq!(
            particles.position,
            Vec3::new(f64::from(i32::MAX) + 0.5, 64.0, 0.5)
        );
        // Likewise the extreme row: feet just above the
        // i32::MAX landing row burst, as do feet on a supporting
        // block's top within a block of `landing.y + 1`.
        for (position, landing) in [
            (
                Vec3::new(0.5, f64::from(i32::MAX) + 1.5, 0.5),
                BlockPos::new(0, i32::MAX, 0),
            ),
            (Vec3::new(0.5, 63.5, 0.5), BlockPos::new(0, 63, 0)),
        ] {
            let plan = bedrock_landing(
                10.0,
                0.0,
                3.0,
                false,
                position,
                landing,
            );
            let particles = plan.particles.expect("nearby feet burst");
            assert_eq!(particles.count, 100);
            assert_eq!(particles.position, position);
        }
    }
}
