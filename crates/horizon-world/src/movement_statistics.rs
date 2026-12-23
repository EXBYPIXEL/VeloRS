//! ServerPlayer.checkMovementStatistics. Called for accepted movement, separately
//! from Entity.move/travel: the packet listener owns that boundary in vanilla.
//!
//! Bedrock harmonization: the live server samples one accepted segment per
//! survival tick (previous-position anchor in `src/player.rs`) instead of
//! per movement packet, and feeds the stored pose flags through
//! [`BedrockMovement`]; the caller (`src/player.rs`) lands awards via
//! `stats.add("custom", stat.name(), amount)` and charges exhaustion via
//! gameplay's `exhaustion_after`. Segment-size and difficulty guards on
//! the exhaustion charge stay caller-owned, as live before this module
//! was wired. [`check_bedrock`] is the only production entry point; the
//! Horizon-shaped `check`/`MovementStatisticsWorld` pair below has no
//! caller outside this module and stays module-private.
use horizon_core::geometry::Vec3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovementStat {
    Swim,
    WalkUnderWater,
    WalkOnWater,
    Climb,
    Sprint,
    Crouch,
    Walk,
    Aviate,
    Fly,
}
impl MovementStat {
    pub fn name(self) -> &'static str {
        match self {
            Self::Swim => "swim_one_cm",
            Self::WalkUnderWater => "walk_under_water_one_cm",
            Self::WalkOnWater => "walk_on_water_one_cm",
            Self::Climb => "climb_one_cm",
            Self::Sprint => "sprint_one_cm",
            Self::Crouch => "crouch_one_cm",
            Self::Walk => "walk_one_cm",
            Self::Aviate => "aviate_one_cm",
            Self::Fly => "fly_one_cm",
        }
    }
}
trait MovementStatisticsWorld {
    type Error;
    fn passenger(&mut self) -> Result<bool, Self::Error>;
    fn swimming(&mut self) -> Result<bool, Self::Error>;
    fn eyes_in_water(&mut self) -> Result<bool, Self::Error>;
    fn in_water(&mut self) -> Result<bool, Self::Error>;
    fn on_climbable(&mut self) -> Result<bool, Self::Error>;
    fn on_ground(&mut self) -> Result<bool, Self::Error>;
    fn sprinting(&mut self) -> Result<bool, Self::Error>;
    fn crouching(&mut self) -> Result<bool, Self::Error>;
    fn fall_flying(&mut self) -> Result<bool, Self::Error>;
    fn award(&mut self, stat: MovementStat, amount: i32) -> Result<(), Self::Error>;
    fn exhaust(&mut self, amount: f32) -> Result<(), Self::Error>;
}
fn round_float(value: f32) -> i32 {
    let bits = value.to_bits() as i32;
    let shift = 149 - ((bits >> 23) & 0xff);
    if (0..32).contains(&shift) {
        let mut significand = (bits & 0x7f_ffff) | 0x80_0000;
        if bits < 0 {
            significand = -significand;
        }
        ((significand >> shift) + 1) >> 1
    } else {
        value as i32
    }
}
fn round_double(value: f64) -> i64 {
    let bits = value.to_bits() as i64;
    let shift = 1074 - ((bits >> 52) & 0x7ff);
    if (0..64).contains(&shift) {
        let mut significand = (bits & 0xf_ffff_ffff_ffff) | 0x10_0000_0000_0000;
        if bits < 0 {
            significand = -significand;
        }
        ((significand >> shift) + 1) >> 1
    } else {
        value as i64
    }
}
fn centimeters(squared: f64) -> i32 {
    // Java narrows the square root BEFORE multiplying by 100f and rounding.
    let cm = squared.sqrt() as f32 * 100.0;
    // Math.round saturates past i32::MAX cm, so a teleport-sized or
    // infinite segment (the Bedrock caller samples position anchors,
    // exhaustion guard aside the stat still records) awarded a bogus
    // i32::MAX cm in every branch through here — the climb branch
    // already drops its overflowing segment instead of wrapping.
    // Drop these the same way: 0 cm earns no award and no exhaustion
    // in any caller branch. NaN also lands here, as before (round 0).
    // The cap is `cm < 2^31`, not `cm <= i32::MAX as f32`: the
    // latter constant rounds UP to 2^31, so it let cm == 2^31
    // through to saturate to a bogus i32::MAX award. No f32 lies
    // strictly between i32::MAX and 2^31 (spacing there is 128),
    // so the strict f32 bound is exactly `cm <= i32::MAX` without
    // widening cm to f64 on every movement segment.
    if cm < 2_147_483_648.0 {
        round_float(cm)
    } else {
        0
    }
}
fn distance_with_exhaustion<W: MovementStatisticsWorld>(
    world: &mut W,
    stat: MovementStat,
    cm: i32,
    rate: f32,
) -> Result<(), W::Error> {
    if cm > 0 {
        world.award(stat, cm)?;
        world.exhaust(rate * cm as f32 * 0.01)?;
    }
    Ok(())
}
fn check<W: MovementStatisticsWorld>(world: &mut W, delta: Vec3) -> Result<(), W::Error> {
    if world.passenger()? || (delta.x == 0.0 && delta.y == 0.0 && delta.z == 0.0) {
        return Ok(());
    }
    let distance_3d = || centimeters(delta.x * delta.x + delta.y * delta.y + delta.z * delta.z);
    let horizontal = || centimeters(delta.x * delta.x + delta.z * delta.z);
    if world.swimming()? {
        distance_with_exhaustion(world, MovementStat::Swim, distance_3d(), 0.01)
    } else if world.eyes_in_water()? {
        distance_with_exhaustion(world, MovementStat::WalkUnderWater, distance_3d(), 0.01)
    } else if world.in_water()? {
        distance_with_exhaustion(world, MovementStat::WalkOnWater, horizontal(), 0.01)
    } else if world.on_climbable()? {
        if delta.y > 0.0 {
            // The native double round returns long; l2i then wraps, not
            // saturates. The Bedrock outcome drops non-positive awards,
            // but a wrap can also land positive (dy = 50M wraps to
            // +705,032,704 cm; dy just past 2^32 cm wraps to a few cm),
            // so an overflowing climb segment awards nothing instead
            // of a bogus wrapped amount.
            let cm = round_double(delta.y * 100.0);
            if cm <= i32::MAX as i64 {
                world.award(MovementStat::Climb, cm as i32)?;
            }
        }
        Ok(())
    } else if world.on_ground()? {
        let cm = horizontal();
        if cm > 0 {
            let (stat, rate) = if world.sprinting()? {
                (MovementStat::Sprint, 0.1)
            } else if world.crouching()? {
                (MovementStat::Crouch, 0.0)
            } else {
                (MovementStat::Walk, 0.0)
            };
            distance_with_exhaustion(world, stat, cm, rate)?;
        }
        Ok(())
    } else if world.fall_flying()? {
        world.award(MovementStat::Aviate, distance_3d())
    } else {
        let cm = horizontal();
        if cm > 25 {
            world.award(MovementStat::Fly, cm)?;
        }
        Ok(())
    }
}

/// Stored-state Bedrock input for one accepted movement segment: the
/// caller snapshots its pose flags, [`check`] decides the stat and the
/// exhaustion charge, and the caller applies both outputs. `exhaust`
/// is dropped when `exhaustion_enabled` is false (the caller's
/// difficulty / segment-length guard); awards are always recorded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BedrockMovement {
    pub passenger: bool,
    pub swimming: bool,
    pub eyes_in_water: bool,
    pub in_water: bool,
    pub on_climbable: bool,
    pub on_ground: bool,
    pub sprinting: bool,
    pub crouching: bool,
    pub fall_flying: bool,
    pub exhaustion_enabled: bool,
}

/// What one segment earned: at most one stat award (Horizon's branch
/// order) plus the exhaustion amount to charge.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BedrockMovementOutcome {
    pub award: Option<(MovementStat, i32)>,
    pub exhaustion: f32,
}

struct BedrockWorld {
    input: BedrockMovement,
    outcome: BedrockMovementOutcome,
}
impl MovementStatisticsWorld for BedrockWorld {
    type Error = std::convert::Infallible;
    fn passenger(&mut self) -> Result<bool, Self::Error> {
        Ok(self.input.passenger)
    }
    fn swimming(&mut self) -> Result<bool, Self::Error> {
        Ok(self.input.swimming)
    }
    fn eyes_in_water(&mut self) -> Result<bool, Self::Error> {
        Ok(self.input.eyes_in_water)
    }
    fn in_water(&mut self) -> Result<bool, Self::Error> {
        Ok(self.input.in_water)
    }
    fn on_climbable(&mut self) -> Result<bool, Self::Error> {
        Ok(self.input.on_climbable)
    }
    fn on_ground(&mut self) -> Result<bool, Self::Error> {
        Ok(self.input.on_ground)
    }
    fn sprinting(&mut self) -> Result<bool, Self::Error> {
        Ok(self.input.sprinting)
    }
    fn crouching(&mut self) -> Result<bool, Self::Error> {
        Ok(self.input.crouching)
    }
    fn fall_flying(&mut self) -> Result<bool, Self::Error> {
        Ok(self.input.fall_flying)
    }
    fn award(&mut self, stat: MovementStat, amount: i32) -> Result<(), Self::Error> {
        // Horizon's aviate/climb branches award unconditionally, so a
        // sub-centimetre glide or climb rounds to 0 here (an
        // overflowing climb segment is dropped in `check` before it
        // can wrap). Vanilla's awardStat(0) changes nothing and
        // dirties nothing, but the Bedrock `Stats::add` owner creates
        // the counter and queues a dirty event even for 0 — every
        // slow-gliding tick churned a scoreboard sync. Only positive
        // awards leave.
        if amount > 0 {
            self.outcome.award = Some((stat, amount));
        }
        Ok(())
    }
    fn exhaust(&mut self, amount: f32) -> Result<(), Self::Error> {
        if self.input.exhaustion_enabled {
            self.outcome.exhaustion += amount;
        }
        Ok(())
    }
}

/// Run Horizon's `check` over one Bedrock segment (`delta` in blocks).
pub fn check_bedrock(input: BedrockMovement, delta: Vec3) -> BedrockMovementOutcome {
    let mut world = BedrockWorld {
        input,
        outcome: BedrockMovementOutcome::default(),
    };
    let _ = check(&mut world, delta);
    let mut outcome = world.outcome;
    // `exhaustion_enabled` encodes the caller's guard that the
    // sampled segment is at most 2 m (teleport-sized jumps are not
    // exertion; the stat still records), but the caller measures
    // that segment horizontally unless the body is in water. A
    // swimming pose out of water (crawling) therefore passed the
    // guard on its horizontal part alone while the swim branch
    // charged exhaustion on the full 3D distance — a vertical
    // teleport or long fall while crawling drained food as if it
    // were swimming exertion. Enforce the same 2 m bound here on
    // the exact distance the charging branch used (3D for swim /
    // eyes-in-water, horizontal for the rest; non-charging
    // branches have no exhaustion to drop). The bound must not go
    // through the rounded centimetres: a 2.004 m drop rounds to
    // 200 cm and slipped past a `cm > 200` check, charging 0.02
    // exhaustion for a segment the caller's exact guard rejects.
    // Most segments charge nothing (walk/crouch/climb/fly/aviate,
    // passenger, zero delta, or the caller's guard already off), so
    // only pay the squares when there is a charge to bound.
    // Compare the squared distance against 2^2 instead of taking
    // the sqrt: cheaper, and exact at the bound — a squared sum
    // one ulp past 4.0 (e.g. 2 m plus a 3e-8 m sideways part) has
    // a true length past 2 m, but its f64 sqrt rounds back down
    // to exactly 2.0, so the sqrt form leaked the charge for a
    // segment the exact guard rejects. NaN/infinite sums behave
    // as before (`> 4.0` is false/true exactly as `sqrt > 2.0`).
    if outcome.exhaustion != 0.0 {
        let charged_squared = if input.swimming || input.eyes_in_water {
            delta.x * delta.x + delta.y * delta.y + delta.z * delta.z
        } else {
            delta.x * delta.x + delta.z * delta.z
        };
        if charged_squared > 4.0 {
            outcome.exhaustion = 0.0;
        }
    }
    outcome
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    fn ground() -> BedrockMovement {
        BedrockMovement {
            on_ground: true,
            exhaustion_enabled: true,
            ..Default::default()
        }
    }

    #[test]
    fn sprint_walk_crouch_and_passenger() {
        let sprint = check_bedrock(
            BedrockMovement { sprinting: true, ..ground() },
            Vec3::new(1.0, 0.0, 0.0),
        );
        assert_eq!(sprint.award, Some((MovementStat::Sprint, 100)));
        assert!((sprint.exhaustion - 0.1).abs() < 1e-6);
        let walk = check_bedrock(ground(), Vec3::new(0.0, 5.0, 0.5));
        assert_eq!(walk.award, Some((MovementStat::Walk, 50)));
        assert_eq!(walk.exhaustion, 0.0);
        let crouch = check_bedrock(
            BedrockMovement { crouching: true, ..ground() },
            Vec3::new(0.25, 0.0, 0.0),
        );
        assert_eq!(crouch.award, Some((MovementStat::Crouch, 25)));
        assert_eq!(crouch.exhaustion, 0.0);
        let riding = check_bedrock(
            BedrockMovement { passenger: true, sprinting: true, ..ground() },
            Vec3::new(1.0, 0.0, 0.0),
        );
        assert_eq!(riding, BedrockMovementOutcome::default());
    }

    #[test]
    fn water_climb_fly_and_exhaustion_guard() {
        let swim = check_bedrock(
            BedrockMovement {
                swimming: true,
                eyes_in_water: true,
                in_water: true,
                exhaustion_enabled: true,
                ..Default::default()
            },
            Vec3::new(0.0, 1.0, 0.0),
        );
        assert_eq!(swim.award, Some((MovementStat::Swim, 100)));
        assert!((swim.exhaustion - 0.01).abs() < 1e-6);
        // Guard off: the stat still lands, exhaustion does not.
        let guarded = check_bedrock(
            BedrockMovement {
                in_water: true,
                exhaustion_enabled: false,
                ..Default::default()
            },
            Vec3::new(1.0, 0.0, 0.0),
        );
        assert_eq!(guarded.award, Some((MovementStat::WalkOnWater, 100)));
        assert_eq!(guarded.exhaustion, 0.0);
        let climb = check_bedrock(
            BedrockMovement {
                on_climbable: true,
                exhaustion_enabled: true,
                ..Default::default()
            },
            Vec3::new(0.0, 0.5, 0.0),
        );
        assert_eq!(climb.award, Some((MovementStat::Climb, 50)));
        // Airborne non-elytra: only segments over 25 cm count as fly.
        let fly = check_bedrock(
            BedrockMovement { exhaustion_enabled: true, ..Default::default() },
            Vec3::new(0.2, -3.0, 0.0),
        );
        assert_eq!(fly.award, None);
        let aviate = check_bedrock(
            BedrockMovement {
                fall_flying: true,
                exhaustion_enabled: true,
                ..Default::default()
            },
            Vec3::new(3.0, -4.0, 0.0),
        );
        assert_eq!(aviate.award, Some((MovementStat::Aviate, 500)));
    }

    #[test]
    fn zero_and_wrapped_awards_do_not_leave() {
        // Sub-centimetre glide/climb round to 0 cm: no award, so the
        // caller never dirties the stats counter for a no-op.
        let glide = check_bedrock(
            BedrockMovement {
                fall_flying: true,
                exhaustion_enabled: true,
                ..Default::default()
            },
            Vec3::new(0.001, 0.0, 0.0),
        );
        assert_eq!(glide.award, None);
        let creep = check_bedrock(
            BedrockMovement {
                on_climbable: true,
                exhaustion_enabled: true,
                ..Default::default()
            },
            Vec3::new(0.0, 0.001, 0.0),
        );
        assert_eq!(creep.award, None);
        // Teleport-sized climb segment: dy*100 wraps the l2i cast
        // negative; it must not decrement climb_one_cm.
        let wrapped = check_bedrock(
            BedrockMovement {
                on_climbable: true,
                exhaustion_enabled: false,
                ..Default::default()
            },
            Vec3::new(0.0, 30_000_000.0, 0.0),
        );
        assert_eq!(wrapped.award, None);
        // A larger climb segment wraps l2i back to positive
        // (50M blocks -> +705,032,704 cm; just past 2^32 cm -> a
        // few cm): the non-positive filter alone let both through
        // as bogus climb awards.
        for dy in [50_000_000.0, 42_949_673.0] {
            let wrapped_positive = check_bedrock(
                BedrockMovement {
                    on_climbable: true,
                    exhaustion_enabled: false,
                    ..Default::default()
                },
                Vec3::new(0.0, dy, 0.0),
            );
            assert_eq!(wrapped_positive.award, None, "dy={dy}");
        }
        // A NaN segment (corrupt position anchor) rounds to 0 cm like
        // Java's Math.round(NaN): no award, no exhaustion charge.
        let nan = check_bedrock(
            BedrockMovement {
                swimming: true,
                exhaustion_enabled: true,
                ..Default::default()
            },
            Vec3::new(f64::NAN, 0.0, 0.0),
        );
        assert_eq!(nan, BedrockMovementOutcome::default());
        // Teleport-sized / infinite segments through `centimeters`
        // saturated Math.round to i32::MAX cm and awarded that in
        // the swim/ground/fly/aviate branches (climb already drops
        // its overflow): they must earn nothing, exhaustion included.
        let teleport_sprint = check_bedrock(
            BedrockMovement { sprinting: true, ..ground() },
            Vec3::new(30_000_000.0, 0.0, 0.0),
        );
        assert_eq!(teleport_sprint, BedrockMovementOutcome::default());
        let infinite_swim = check_bedrock(
            BedrockMovement {
                swimming: true,
                exhaustion_enabled: true,
                ..Default::default()
            },
            Vec3::new(f64::INFINITY, 0.0, 0.0),
        );
        assert_eq!(infinite_swim, BedrockMovementOutcome::default());
        // Just under the cap still records normally.
        let large = check_bedrock(
            BedrockMovement { sprinting: true, ..ground() },
            Vec3::new(21_000_000.0, 0.0, 0.0),
        );
        assert_eq!(large.award, Some((MovementStat::Sprint, 2_100_000_000)));
    }

    #[test]
    fn centimetre_cap_boundary_drops_like_climb() {
        // dx = 21,474,836 blocks narrows to cm == 2^31 in f32
        // (2,147,483,648), one past i32::MAX. `i32::MAX as f32` is
        // also 2^31, so the old f32 cap comparison let it through
        // and saturation awarded i32::MAX cm plus sprint
        // exhaustion; the climb branch drops the same segment.
        let boundary = check_bedrock(
            BedrockMovement { sprinting: true, ..ground() },
            Vec3::new(21_474_836.0, 0.0, 0.0),
        );
        assert_eq!(boundary, BedrockMovementOutcome::default());
        // Just under the cap still records (f32 narrowing included).
        let under = check_bedrock(
            BedrockMovement { sprinting: true, ..ground() },
            Vec3::new(21_474_800.0, 0.0, 0.0),
        );
        assert_eq!(under.award, Some((MovementStat::Sprint, 2_147_480_064)));
    }

    #[test]
    fn exhaustion_guard_bounds_branch_distance() {
        // Swimming pose out of water (crawling): the caller's 2 m
        // segment guard measures horizontally, so a purely vertical
        // teleport passed it with exhaustion enabled and the swim
        // branch charged 3D exhaustion for the whole drop. The stat
        // still records; the exertion charge must not leak.
        let drop = check_bedrock(
            BedrockMovement {
                swimming: true,
                exhaustion_enabled: true,
                ..Default::default()
            },
            Vec3::new(0.0, -100.0, 0.0),
        );
        assert_eq!(drop.award, Some((MovementStat::Swim, 10_000)));
        assert_eq!(drop.exhaustion, 0.0);
        // Just past the bound but rounding down to 200 cm: the
        // exact 2 m guard must still drop the charge (a cm-based
        // check let 2.004 m through at 0.02 exhaustion), for both
        // 3D charging branches.
        for (input, stat) in [
            (
                BedrockMovement {
                    swimming: true,
                    exhaustion_enabled: true,
                    ..Default::default()
                },
                MovementStat::Swim,
            ),
            (
                BedrockMovement {
                    eyes_in_water: true,
                    exhaustion_enabled: true,
                    ..Default::default()
                },
                MovementStat::WalkUnderWater,
            ),
        ] {
            let past = check_bedrock(input, Vec3::new(0.0, -2.004, 0.0));
            assert_eq!(past.award, Some((stat, 200)));
            assert_eq!(past.exhaustion, 0.0);
        }
        // A segment at the guard bound still charges normally.
        let bound = check_bedrock(
            BedrockMovement {
                swimming: true,
                exhaustion_enabled: true,
                ..Default::default()
            },
            Vec3::new(0.0, -2.0, 0.0),
        );
        assert_eq!(bound.award, Some((MovementStat::Swim, 200)));
        assert!((bound.exhaustion - 0.02).abs() < 1e-6);
    }
    #[test]
    fn exhaustion_guard_bounds_horizontal_branches() {
        // Sprint / walk-on-water charge on horizontal distance: just
        // past 2 m (rounding to 200 cm) drops the charge, exactly
        // 2 m keeps it, and a vertical drop alone does not bound a
        // horizontal charge. Guards the squared-distance bound in
        // `check_bedrock` against changing any of these outcomes.
        let past = check_bedrock(
            BedrockMovement { sprinting: true, ..ground() },
            Vec3::new(2.004, 0.0, 0.0),
        );
        assert_eq!(past.award, Some((MovementStat::Sprint, 200)));
        assert_eq!(past.exhaustion, 0.0);
        let bound = check_bedrock(
            BedrockMovement { sprinting: true, ..ground() },
            Vec3::new(2.0, 0.0, 0.0),
        );
        assert_eq!(bound.award, Some((MovementStat::Sprint, 200)));
        assert!((bound.exhaustion - 0.2).abs() < 1e-6);
        let vertical = check_bedrock(
            BedrockMovement { sprinting: true, ..ground() },
            Vec3::new(1.0, -100.0, 0.0),
        );
        assert_eq!(vertical.award, Some((MovementStat::Sprint, 100)));
        assert!((vertical.exhaustion - 0.1).abs() < 1e-6);
        let water = |dz: f64| {
            check_bedrock(
                BedrockMovement {
                    in_water: true,
                    exhaustion_enabled: true,
                    ..Default::default()
                },
                Vec3::new(0.0, 0.0, dz),
            )
        };
        assert_eq!(water(2.004).award, Some((MovementStat::WalkOnWater, 200)));
        assert_eq!(water(2.004).exhaustion, 0.0);
        assert!((water(2.0).exhaustion - 0.02).abs() < 1e-6);
        // No-charge branch stays no-charge on the fast path.
        let walk = check_bedrock(ground(), Vec3::new(100.0, 0.0, 0.0));
        assert_eq!(walk.award, Some((MovementStat::Walk, 10_000)));
        assert_eq!(walk.exhaustion, 0.0);
    }

    #[test]
    fn exhaustion_guard_exact_at_squared_ulp_past_bound() {
        // 2 m plus a 3e-8 m sideways part: the squared sum is one
        // ulp past 4.0, so the true length is past the 2 m guard,
        // but the f64 sqrt of that sum rounds back to exactly 2.0.
        // The old sqrt comparison therefore kept the charge; the
        // squared comparison must drop it, for both the horizontal
        // (sprint) and 3D (swim) charging branches. The 200 cm
        // award still records either way.
        let sprint = check_bedrock(
            BedrockMovement { sprinting: true, ..ground() },
            Vec3::new(2.0, 0.0, 3e-8),
        );
        assert_eq!(sprint.award, Some((MovementStat::Sprint, 200)));
        assert_eq!(sprint.exhaustion, 0.0);
        let swim = check_bedrock(
            BedrockMovement {
                swimming: true,
                exhaustion_enabled: true,
                ..Default::default()
            },
            Vec3::new(0.0, -2.0, 3e-8),
        );
        assert_eq!(swim.award, Some((MovementStat::Swim, 200)));
        assert_eq!(swim.exhaustion, 0.0);
    }
    #[test]
    fn centimetres_round_half_up_exactly_at_large_cm() {
        // Odd cm past 2^23: an f32 `cm + 0.5` ties-to-even and
        // would award one centimetre too many; the exact f64
        // widening must not. Sub-half centimetres still round to
        // no award, just over half to 1 cm.
        let large = check_bedrock(
            BedrockMovement { sprinting: true, ..ground() },
            Vec3::new(100_000.01, 0.0, 0.0),
        );
        assert_eq!(large.award, Some((MovementStat::Sprint, 10_000_001)));
        let under_half = check_bedrock(ground(), Vec3::new(0.0049, 0.0, 0.0));
        assert_eq!(under_half.award, None);
        let over_half = check_bedrock(ground(), Vec3::new(0.0051, 0.0, 0.0));
        assert_eq!(over_half.award, Some((MovementStat::Walk, 1)));
    }

}
