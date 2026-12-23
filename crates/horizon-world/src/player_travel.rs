//! Player-specific swimming and ability-flight behavior around living travel.
use horizon_core::{geometry::Vec3, position::BlockPos};
pub trait PlayerTravelWorld {
    type Error;
    fn is_passenger(&mut self) -> Result<bool, Self::Error>;
    fn is_swimming(&mut self) -> Result<bool, Self::Error>;
    fn look_angle(&mut self) -> Result<Vec3, Self::Error>;
    fn jumping(&self) -> bool;
    fn position(&self) -> Vec3;
    fn fluid_is_empty(&mut self, position: BlockPos) -> Result<bool, Self::Error>;
    fn velocity(&self) -> Vec3;
    fn set_velocity(&mut self, velocity: Vec3) -> Result<(), Self::Error>;
    /// Virtual getAbilities(), as distinct from direct abilities-field reads.
    fn query_flying_ability(&mut self) -> Result<bool, Self::Error>;
    fn flying_ability(&self) -> bool;
    fn ability_flying_speed(&mut self) -> Result<f32, Self::Error>;
    fn sprinting(&mut self) -> Result<bool, Self::Error>;
    fn living_travel(&mut self, input: Vec3) -> Result<(), Self::Error>;
}
pub fn travel<W: PlayerTravelWorld>(world: &mut W, input: Vec3) -> Result<(), W::Error> {
    if world.is_passenger()? {
        return world.living_travel(input);
    }
    if world.is_swimming()? {
        let look_y = world.look_angle()?.y;
        let scale = if look_y < -0.2 { 0.085 } else { 0.06 };
        let apply = if look_y <= 0.0 || world.jumping() {
            true
        } else {
            let p = world.position();
            !world.fluid_is_empty(BlockPos::new(
                p.x.floor() as i32,
                (p.y + 1.0 - 0.1).floor() as i32,
                p.z.floor() as i32,
            ))?
        };
        if apply {
            let v = world.velocity();
            world.set_velocity(Vec3::new(
                v.x + 0.0,
                v.y + (look_y - v.y) * scale,
                v.z + 0.0,
            ))?;
        }
    }
    // Horizon/Vanilla `getAbilities().flying && !isPassenger()`:
    // the passenger state is re-read here, not reused from the
    // entry check, so mounting during the swim adjustment (or
    // any query above) still skips the flight damp below.
    if world.query_flying_ability()? && !world.is_passenger()? {
        let y = world.velocity().y;
        world.living_travel(input)?;
        let v = world.velocity();
        world.set_velocity(Vec3::new(v.x, y * 0.6, v.z))?;
    } else {
        world.living_travel(input)?;
    }
    Ok(())
}
pub fn flying_speed<W: PlayerTravelWorld>(world: &mut W) -> Result<f32, W::Error> {
    if world.flying_ability() && !world.is_passenger()? {
        // Horizon `abilities.getFlyingSpeed() * (isSprinting()
        // ? 2 : 1)` evaluates the ability speed before the
        // sprint query (left-to-right multiplication).
        let speed = world.ability_flying_speed()?;
        Ok(if world.sprinting()? {
            speed * 2.0
        } else {
            speed
        })
    } else {
        Ok(if world.sprinting()? {
            0.025999999f32
        } else {
            0.02
        })
    }
}
pub fn affected_by_fluids<W: PlayerTravelWorld>(world: &W) -> bool {
    !world.flying_ability()
}

/// Bedrock harmonization of the slices of `travel` /
/// `flying_speed` / `affected_by_fluids` the Bedrock server
/// prediction actually integrates. The full Horizon `travel`
/// wraps `LivingEntity.travel` (input acceleration, fluid/air
/// travel, `Entity.move`); Bedrock player physics already
/// accelerates from the authoritative input vector and resolves
/// collision itself, so wiring the whole travel would
/// double-count input. The snapshot below therefore answers
/// only the player-specific queries and makes `living_travel`
/// a no-op: the gate, scale, sprint doubling and fluid guard
/// are decided by the copied Horizon core above, not
/// re-derived here (the previous boundary duplicated all
/// three and eased swim velocity toward an invented
/// `look_y * 0.2` target, diving roughly four times slower
/// than Horizon's unit-look target once the caller's fluid
/// drag is accounted for).
///
/// Bedrock ability flight speed in blocks per second (the
/// creative/spectator fly pace the Bedrock client predicts);
/// Horizon `flying_speed` doubles the ability speed while
/// sprinting.
pub const BEDROCK_ABILITY_FLYING_SPEED: f64 = 10.89;

#[derive(Clone, Copy, Debug, Default)]
struct BedrockTravelWorld {
    passenger: bool,
    swimming: bool,
    look_y: f64,
    jumping: bool,
    fluid_at_probe: bool,
    velocity_y: f64,
    flying: bool,
    sprinting: bool,
}

impl PlayerTravelWorld for BedrockTravelWorld {
    type Error = ();
    fn is_passenger(&mut self) -> Result<bool, ()> {
        Ok(self.passenger)
    }
    fn is_swimming(&mut self) -> Result<bool, ()> {
        Ok(self.swimming)
    }
    fn look_angle(&mut self) -> Result<Vec3, ()> {
        Ok(Vec3::new(0.0, self.look_y, 0.0))
    }
    fn jumping(&self) -> bool {
        self.jumping
    }
    fn position(&self) -> Vec3 {
        // The caller already sampled the probe cell at
        // `position.y + 0.9`; its answer is `fluid_at_probe`,
        // so the position itself is never consulted for a
        // different cell.
        Vec3::new(0.0, 0.0, 0.0)
    }
    fn fluid_is_empty(&mut self, _position: BlockPos) -> Result<bool, ()> {
        Ok(!self.fluid_at_probe)
    }
    fn velocity(&self) -> Vec3 {
        Vec3::new(0.0, self.velocity_y, 0.0)
    }
    fn set_velocity(&mut self, velocity: Vec3) -> Result<(), ()> {
        self.velocity_y = velocity.y;
        Ok(())
    }
    fn query_flying_ability(&mut self) -> Result<bool, ()> {
        Ok(self.flying)
    }
    fn flying_ability(&self) -> bool {
        self.flying
    }
    fn ability_flying_speed(&mut self) -> Result<f32, ()> {
        Ok(BEDROCK_ABILITY_FLYING_SPEED as f32)
    }
    fn sprinting(&mut self) -> Result<bool, ()> {
        Ok(self.sprinting)
    }
    fn living_travel(&mut self, _input: Vec3) -> Result<(), ()> {
        // Bedrock boundary: input acceleration, fluid/air
        // travel and collision stay with the caller's physics
        // step; only the player-specific slices run here.
        Ok(())
    }
}

#[inline]
pub fn bedrock_ability_flying_speed(sprinting: bool) -> f64 {
    let mut world = BedrockTravelWorld {
        flying: true,
        sprinting,
        ..Default::default()
    };
    // The snapshot world is infallible.
    f64::from(flying_speed(&mut world).unwrap_or(0.0))
}

/// `affected_by_fluids`: ability flight is never fluid-affected.
#[inline]
pub fn bedrock_affected_by_fluids(flying: bool) -> bool {
    affected_by_fluids(&BedrockTravelWorld {
        flying,
        ..Default::default()
    })
}

/// Sprint-swim look adjustment from `travel`: while swimming,
/// vertical velocity eases toward the look direction with
/// Horizon's scale (0.085 diving below look_y -0.2, else 0.06)
/// and Horizon's gate — apply when looking level/down, when
/// jumping, or when the fluid probe cell at `position.y + 0.9`
/// is still fluid (`fluid_at_probe`); looking up out of the
/// surface does not pull the player up. Passengers skip it,
/// as `travel` returns straight to living travel for them.
#[inline]
pub fn bedrock_swim_velocity_y(
    velocity_y: f64,
    look_y: f64,
    passenger: bool,
    jumping: bool,
    fluid_at_probe: bool,
) -> f64 {
    // Bedrock boundary sanitization (the copied Horizon core
    // above keeps its exact semantics): a non-finite velocity
    // would otherwise poison `vy` for every later tick, a NaN
    // look would slip past every gate comparison and still
    // reach the easing arithmetic, and a look component
    // outside the unit range would ease velocity toward a
    // target no look direction can have. Finite, in-range
    // inputs pass through unchanged; an infinite look clamps
    // to the unit bound like a finite out-of-range look,
    // preserving its direction instead of reading as level.
    let velocity_y = if velocity_y.is_finite() {
        velocity_y
    } else {
        0.0
    };
    let look_y = if look_y.is_nan() {
        0.0
    } else {
        look_y.clamp(-1.0, 1.0)
    };
    let mut world = BedrockTravelWorld {
        passenger,
        swimming: true,
        look_y,
        jumping,
        fluid_at_probe,
        velocity_y,
        ..Default::default()
    };
    // The snapshot world is infallible; `flying` stays false
    // so the copied core does not apply its post-travel
    // flight damp to a swimmer.
    let _ = travel(&mut world, Vec3::new(0.0, 0.0, 0.0));
    world.velocity_y
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    #[test]
    fn ability_flying_speed_doubles_while_sprinting() {
        // Horizon's `flying_speed` works in f32 ability speed.
        assert_eq!(
            bedrock_ability_flying_speed(false),
            f64::from(10.89f32)
        );
        assert_eq!(
            bedrock_ability_flying_speed(true),
            f64::from(10.89f32 * 2.0)
        );
        assert!(bedrock_affected_by_fluids(false));
        assert!(!bedrock_affected_by_fluids(true));
    }

    #[test]
    fn swim_look_adjustment_keeps_horizon_gate_and_scale() {
        // Diving (look_y < -0.2): 0.085 toward Horizon's
        // unit look target -1, not a scaled-down substitute.
        let vy = bedrock_swim_velocity_y(0.0, -1.0, false, false, false);
        assert!((vy - -0.085).abs() < 1e-12);
        // Level look: 0.06 toward 0.
        let vy = bedrock_swim_velocity_y(0.1, 0.0, false, false, false);
        assert!((vy - 0.094).abs() < 1e-12);
        // Looking up at the surface (probe dry, not jumping):
        // no adjustment.
        assert_eq!(
            bedrock_swim_velocity_y(0.1, 0.5, false, false, false),
            0.1
        );
        // Looking up while jumping or still submerged: applies.
        let vy = bedrock_swim_velocity_y(0.0, 0.5, false, true, false);
        assert!((vy - 0.03).abs() < 1e-12);
        let vy = bedrock_swim_velocity_y(0.0, 0.5, false, false, true);
        assert!((vy - 0.03).abs() < 1e-12);
        // Passenger: travel skips the adjustment entirely.
        assert_eq!(
            bedrock_swim_velocity_y(0.1, -1.0, true, true, true),
            0.1
        );
        // Boundary: look_y exactly -0.2 is not `< -0.2`, so
        // the 0.06 scale applies, not the diving 0.085.
        let vy = bedrock_swim_velocity_y(0.0, -0.2, false, false, false);
        assert!((vy - -0.012).abs() < 1e-12);
    }

    #[test]
    fn swim_velocity_matches_horizon_formula_over_grid() {
        // Pins the wrapper (incl. its #[inline] cross-crate
        // form) to Horizon's gate/scale arithmetic exactly,
        // for every gate combination, not just spot values.
        for passenger in [false, true] {
            for jumping in [false, true] {
                for fluid in [false, true] {
                    for look_y in [-1.0, -0.21, -0.2, 0.0, 0.5, 1.0] {
                        for vy in [-0.5, 0.0, 0.1] {
                            let expected = if passenger
                                || !(look_y <= 0.0 || jumping || fluid)
                            {
                                vy
                            } else {
                                let scale = if look_y < -0.2 {
                                    0.085
                                } else {
                                    0.06
                                };
                                vy + (look_y - vy) * scale
                            };
                            assert_eq!(
                                bedrock_swim_velocity_y(
                                    vy, look_y, passenger, jumping, fluid
                                ),
                                expected,
                                "passenger={passenger} jumping={jumping}                                  fluid={fluid} look_y={look_y} vy={vy}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn swim_boundary_sanitizes_non_finite_and_clamps_look() {
        // Non-finite velocity recovers from rest instead of
        // poisoning every later tick; non-finite look reads
        // as level.
        let vy = bedrock_swim_velocity_y(f64::NAN, -1.0, false, false, false);
        assert!((vy - -0.085).abs() < 1e-12);
        let vy =
            bedrock_swim_velocity_y(f64::INFINITY, f64::NAN, false, false, false);
        assert_eq!(vy, 0.0);
        // Out-of-unit-range look clamps to the unit target.
        let vy = bedrock_swim_velocity_y(0.0, -2.0, false, false, false);
        assert!((vy - -0.085).abs() < 1e-12);
        let vy = bedrock_swim_velocity_y(0.0, 2.0, false, true, false);
        assert!((vy - 0.06).abs() < 1e-12);
        // Infinite look clamps the same way, preserving
        // direction: +inf at a dry surface keeps the gate
        // closed (reading it as level would ease vy to
        // 0.094), and -inf dives at the 0.085 scale.
        assert_eq!(
            bedrock_swim_velocity_y(
                0.1,
                f64::INFINITY,
                false,
                false,
                false
            ),
            0.1
        );
        let vy = bedrock_swim_velocity_y(
            0.0,
            f64::NEG_INFINITY,
            false,
            false,
            false,
        );
        assert!((vy - -0.085).abs() < 1e-12);
        let vy = bedrock_swim_velocity_y(
            0.0,
            f64::INFINITY,
            false,
            true,
            false,
        );
        assert!((vy - 0.06).abs() < 1e-12);
    }

    #[test]
    fn core_flying_damp_and_passenger_speed_fallthrough() {
        // Horizon `travel` flying branch: post-travel vertical
        // velocity is the pre-travel value damped by 0.6.
        let mut world = BedrockTravelWorld {
            flying: true,
            velocity_y: 1.0,
            ..Default::default()
        };
        travel(&mut world, Vec3::new(0.0, 0.0, 0.0)).unwrap();
        assert!((world.velocity_y - 0.6).abs() < 1e-12);
        // Horizon `flying_speed`: a flying passenger falls
        // through to the non-ability sprint pace.
        let mut world = BedrockTravelWorld {
            flying: true,
            passenger: true,
            sprinting: true,
            ..Default::default()
        };
        assert_eq!(flying_speed(&mut world).unwrap(), 0.025999999f32);
    }

    #[test]
    fn travel_rechecks_passenger_before_flight_damp() {
        // Vanilla's flying branch is
        // `getAbilities().flying && !isPassenger()`, evaluated
        // after the swim adjustment: a player who becomes a
        // passenger in between takes plain living travel, with
        // no 0.6 vertical damp of the pre-travel velocity.
        struct MountingWorld {
            passenger_queries: u32,
            velocity_y: f64,
        }
        impl PlayerTravelWorld for MountingWorld {
            type Error = ();
            fn is_passenger(&mut self) -> Result<bool, ()> {
                self.passenger_queries += 1;
                // Not a passenger at entry; mounted by the time
                // the flying branch re-reads the state.
                Ok(self.passenger_queries > 1)
            }
            fn is_swimming(&mut self) -> Result<bool, ()> {
                Ok(false)
            }
            fn look_angle(&mut self) -> Result<Vec3, ()> {
                Ok(Vec3::new(0.0, 0.0, 0.0))
            }
            fn jumping(&self) -> bool {
                false
            }
            fn position(&self) -> Vec3 {
                Vec3::new(0.0, 0.0, 0.0)
            }
            fn fluid_is_empty(
                &mut self,
                _position: BlockPos,
            ) -> Result<bool, ()> {
                Ok(true)
            }
            fn velocity(&self) -> Vec3 {
                Vec3::new(0.0, self.velocity_y, 0.0)
            }
            fn set_velocity(
                &mut self,
                velocity: Vec3,
            ) -> Result<(), ()> {
                self.velocity_y = velocity.y;
                Ok(())
            }
            fn query_flying_ability(&mut self) -> Result<bool, ()> {
                Ok(true)
            }
            fn flying_ability(&self) -> bool {
                true
            }
            fn ability_flying_speed(&mut self) -> Result<f32, ()> {
                Ok(0.05)
            }
            fn sprinting(&mut self) -> Result<bool, ()> {
                Ok(false)
            }
            fn living_travel(
                &mut self,
                _input: Vec3,
            ) -> Result<(), ()> {
                self.velocity_y = 2.0;
                Ok(())
            }
        }
        let mut world = MountingWorld {
            passenger_queries: 0,
            velocity_y: 1.0,
        };
        travel(&mut world, Vec3::new(0.0, 0.0, 0.0)).unwrap();
        // Living travel's velocity stands; the flight damp
        // would have overwritten it with 1.0 * 0.6.
        assert_eq!(world.velocity_y, 2.0);
        assert_eq!(world.passenger_queries, 2);
    }

    #[test]
    fn flying_speed_queries_ability_speed_before_sprinting() {
        // Horizon evaluates `abilities.getFlyingSpeed()` before
        // `isSprinting()` in the ability branch; a world whose
        // queries have side effects (or fail) observes that
        // order, so the copy must not swap them.
        struct RecordingWorld {
            log: Vec<&'static str>,
        }
        impl PlayerTravelWorld for RecordingWorld {
            type Error = ();
            fn is_passenger(&mut self) -> Result<bool, ()> {
                Ok(false)
            }
            fn is_swimming(&mut self) -> Result<bool, ()> {
                Ok(false)
            }
            fn look_angle(&mut self) -> Result<Vec3, ()> {
                Ok(Vec3::new(0.0, 0.0, 0.0))
            }
            fn jumping(&self) -> bool {
                false
            }
            fn position(&self) -> Vec3 {
                Vec3::new(0.0, 0.0, 0.0)
            }
            fn fluid_is_empty(
                &mut self,
                _position: BlockPos,
            ) -> Result<bool, ()> {
                Ok(true)
            }
            fn velocity(&self) -> Vec3 {
                Vec3::new(0.0, 0.0, 0.0)
            }
            fn set_velocity(
                &mut self,
                _velocity: Vec3,
            ) -> Result<(), ()> {
                Ok(())
            }
            fn query_flying_ability(&mut self) -> Result<bool, ()> {
                Ok(true)
            }
            fn flying_ability(&self) -> bool {
                true
            }
            fn ability_flying_speed(&mut self) -> Result<f32, ()> {
                self.log.push("ability_flying_speed");
                Ok(0.05)
            }
            fn sprinting(&mut self) -> Result<bool, ()> {
                self.log.push("sprinting");
                Ok(true)
            }
            fn living_travel(
                &mut self,
                _input: Vec3,
            ) -> Result<(), ()> {
                Ok(())
            }
        }
        let mut world = RecordingWorld { log: Vec::new() };
        assert_eq!(flying_speed(&mut world).unwrap(), 0.1f32);
        assert_eq!(world.log, ["ability_flying_speed", "sprinting"]);
    }
}
