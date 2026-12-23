//! Living-entity fall damage calculation, impulse exemption and callback order.
//!
//! Wired surface: only [`bedrock_fall_damage`] has production callers
//! (the player landing path in `src/player.rs` and the mob landing
//! path in `src/entities.rs`, both feeding queued/applied fall
//! damage). [`ImpulseContext`], [`LivingFallWorld`] and
//! [`cause_living_fall_damage`] are caller-less in the live tree
//! today -- only this file's tests (and `bedrock_fall_damage`'s
//! internal use of [`calculate_fall_damage`]) exercise them -- so
//! they must not be read as wired impulse/passenger/sound behavior.
use horizon_core::geometry::Vec3;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ImpulseContext {
    pub reset_grace_time: i32,
    pub impact_position: Option<Vec3>,
}
impl ImpulseContext {
    pub fn set_ignore_fall_damage(&mut self, ignore: bool, position: Option<Vec3>) {
        if ignore {
            self.apply_grace_time(40);
            self.impact_position = position;
        } else {
            self.reset_grace_time = 0;
            self.impact_position = None;
        }
    }
    pub fn apply_grace_time(&mut self, ticks: i32) {
        self.reset_grace_time = self.reset_grace_time.max(ticks);
    }
    pub fn reset(&mut self) {
        self.reset_grace_time = 0;
        self.impact_position = None;
    }
    pub fn try_reset(&mut self) {
        if self.reset_grace_time == 0 {
            self.reset();
        }
    }
    /// `LivingEntity.hasLandedInLiquid`: a move into a liquid with no upward
    /// movement ends the impulse context, still deferred by the grace time.
    pub fn landed_in_liquid(&mut self, delta_y: f64, in_liquid: bool) {
        if in_liquid && delta_y < 9.9999997e-6 {
            self.try_reset();
        }
    }
    /// `ServerGamePacketListenerImpl.handlePlayerPositionChange`: after an
    /// accepted move, standing on the ground, a liquid landing, a climbable,
    /// a spectator, gliding or a spin attack tries to end the context.
    pub fn after_move(&mut self, reset: bool) {
        if reset {
            self.try_reset();
        }
    }
    pub fn is_in_grace_time(&self) -> bool {
        self.reset_grace_time > 0
    }
    /// The end of `LivingEntity.tick`: `currentImpulseContextResetGraceTime--`
    /// while above 0.
    pub fn tick_grace_time(&mut self) {
        if self.reset_grace_time > 0 {
            self.reset_grace_time -= 1;
        }
    }
    pub fn ignores_fall_damage(&self) -> bool {
        self.impact_position.is_some()
    }
}
pub trait LivingFallWorld {
    type Error;
    type Sound: Copy;
    fn impact_position(&self) -> Option<Vec3>;
    fn y(&self) -> f64;
    fn reset_impulse(&mut self) -> Result<(), Self::Error>;
    fn try_reset_impulse(&mut self) -> Result<(), Self::Error>;
    fn immune_to_fall_damage(&mut self) -> Result<bool, Self::Error>;
    fn propagate_fall_to_passengers(
        &mut self,
        distance: f64,
        multiplier: f32,
    ) -> Result<(), Self::Error>;
    fn safe_fall_distance(&mut self) -> Result<f64, Self::Error>;
    fn fall_damage_multiplier(&mut self) -> Result<f64, Self::Error>;
    /// A host may adjust a mod block's landing damage before sounds and hurt.
    fn modify_fall_damage(&mut self, _distance: f64, damage: f32) -> Result<f32, Self::Error> {
        Ok(damage)
    }
    /// Select the entity type's small/big fall sound. Big applies above four.
    fn fall_sound(&mut self, big: bool) -> Result<Self::Sound, Self::Error>;
    fn play_fall_sound(&mut self, sound: Self::Sound) -> Result<(), Self::Error>;
    fn play_block_fall_sound(&mut self) -> Result<(), Self::Error>;
    /// Dispatch native Entity.hurt semantics (server-only), preserving its source.
    fn hurt(&mut self, damage: f32) -> Result<(), Self::Error>;
}
pub fn calculate_fall_damage<W: LivingFallWorld>(
    world: &mut W,
    distance: f64,
    multiplier: f32,
) -> Result<i32, W::Error> {
    if world.immune_to_fall_damage()? {
        return Ok(0);
    }
    let power = distance + 1.0e-6 - world.safe_fall_distance()?;
    Ok((power * f64::from(multiplier) * world.fall_damage_multiplier()?).floor() as i32)
}
fn java_min(a: f64, b: f64) -> f64 {
    if a.is_nan() {
        a
    } else if b.is_nan() {
        b
    } else if a == 0.0 && b == 0.0 {
        f64::from_bits(a.to_bits() | b.to_bits())
    } else {
        a.min(b)
    }
}
/// Default LivingEntity and Entity fall behavior. Entity-type overrides of the
/// calculation/parent method are a separate dispatch layer. The same damage
/// source must be retained by the provider for riders and the final hurt call.
pub fn cause_living_fall_damage<W: LivingFallWorld>(
    world: &mut W,
    distance: f64,
    multiplier: f32,
) -> Result<bool, W::Error> {
    let distance = if let Some(impact) = world.impact_position() {
        let distance = java_min(distance, impact.y - world.y());
        if distance <= 0.0 {
            world.reset_impulse()?;
        } else {
            world.try_reset_impulse()?;
        }
        distance
    } else {
        distance
    };
    // Base Entity.causeFallDamage returns false, even after notifying riders.
    if !world.immune_to_fall_damage()? {
        world.propagate_fall_to_passengers(distance, multiplier)?;
    }
    let damage = calculate_fall_damage(world, distance, multiplier)?;
    let damage = world.modify_fall_damage(distance, damage as f32)?;
    if damage > 0.0 {
        world.reset_impulse()?;
        let sound = world.fall_sound(damage > 4.0)?;
        world.play_fall_sound(sound)?;
        world.play_block_fall_sound()?;
        world.hurt(damage)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

/// Whether embedded Bedrock/Java state names an upward dripstone tip
/// (the stalagmite that hurts, Horizon's `PointedDripstoneBlock.fallOn`
/// gate). No state at all (the player path hands over the short name)
/// keeps the bare-name default: an upward tip. A partial state takes
/// the same defaults per absent property (`hanging=0`, thickness
/// `tip`, as in `block_landing`), so `[hanging=0]` and
/// `[dripstone_thickness=tip]` are still stalagmites; a property that
/// is present but contrary or invalid still makes it an ordinary
/// landing block.
fn stalagmite_state(props: Option<&str>) -> bool {
    let Some(props) = props else { return true };
    // One pass over the state: absent properties keep their upward-tip
    // defaults, but every recognized property that is present -- in
    // either spelling, however often repeated -- must agree with an
    // upward tip. A contrary or invalid present property (including a
    // recognized key with no value) makes it an ordinary landing
    // block, regardless of property order.
    for pair in props.split(',') {
        let pair = pair.trim();
        if pair.is_empty() {
            continue;
        }
        let (key, value) = match pair.split_once('=') {
            Some((key, value)) => (key.trim(), Some(value.trim())),
            None => (pair, None),
        };
        let agrees = match key {
            "vertical_direction" => value == Some("up"),
            "hanging" => matches!(value, Some("false" | "0")),
            "thickness" | "dripstone_thickness" => value == Some("tip"),
            _ => continue,
        };
        if !agrees {
            return false;
        }
    }
    true
}

/// Bedrock harmonization of Horizon's `calculate_fall_damage`: the single
/// owner of landing-block fall arithmetic for both the player and mob
/// landing paths. `landing` may be the short block name or the live
/// server's full name with embedded state (`minecraft:bed[..]`,
/// `pointed_dripstone[dripstone_thickness=tip,hanging=0]`); identity is
/// read from the name and, for dripstone, its state. `safe_bonus` is
/// added to the safe distance (jump boost for players, the goat's +10
/// for mobs), and `immune`/`reset` are the caller's entity/block facts
/// (fall-immune species, slow falling, water/cobweb/climbable contact).
/// Horizon/Java floors `dist + 1e-6 - safe`; Bedrock ceils, so the
/// distance handed to the copied calculation is shifted by
/// `(1 - 1e-4) / multiplier`, landing its floor exactly on Bedrock's
/// `ceil(raw - 1e-4)` (the 1e-4 keeps an exact 4.0-block fall at 1, not
/// 2 from float dust on peak/landing Y values).
pub fn bedrock_fall_damage(
    distance: f64,
    landing: &str,
    safe_bonus: f64,
    immune: bool,
    reset: bool,
) -> i32 {
    if immune || reset || !distance.is_finite() || distance <= 0.0 {
        return 0;
    }
    // Formatting whitespace is not identity (as in `block_landing`):
    // around the name, before `[`, or after `]` it must not lose the
    // landing reaction. The state trim must run before stripping
    // `]`, or a space after the bracket glues it onto the last value
    // (`tip]`) and an upward stalagmite reads as an ordinary block.
    let (base, props, state_well_formed) = match landing.split_once('[') {
        Some((base, rest)) => match rest
            .trim()
            .strip_suffix(']')
            .filter(|inner| !inner.contains(['[', ']']))
        {
            Some(inner) => (base, Some(inner), true),
            // A malformed state (missing or doubled `]`, trailing
            // garbage after it, a nested `[`) is not an upward tip:
            // trimming every trailing `]` used to read
            // `[hanging=0`, `[hanging=0]]` and `[]xyz` as a valid
            // stalagmite and deal its bonus damage. Other landing
            // blocks match on the name alone, as before.
            None => (base, None, false),
        },
        None => (landing, None, true),
    };
    // Only the vanilla namespace (or the empty one, `:hay_block`)
    // names a vanilla landing block, as in `block_landing`: a
    // foreign namespace (`mod:hay_block`) is an ordinary landing
    // block, not hay/bed/stalagmite by short name alone.
    let base = base.trim();
    let landing = match base.split_once(':') {
        Some((namespace, short)) if matches!(namespace.trim(), "" | "minecraft") => short.trim(),
        Some(_) => base,
        None => base,
    };
    let (mut dist, mut multiplier, mut safe) = (distance, 1.0f32, 3.0f64);
    match landing {
        "hay_block" | "honey_block" => multiplier = 0.2,
        // Bedrock `bed` plus the Java coloured beds the world also
        // stores (`red_bed`, ...), and Horizon's shelf mushroom:
        // all carry `fallDistanceReduction` 0.5, halving the fall
        // distance, as in `block_landing`/`movement_properties`.
        "bed" | "white_bed" | "orange_bed" | "magenta_bed" | "light_blue_bed"
        | "yellow_bed" | "lime_bed" | "pink_bed" | "gray_bed" | "light_gray_bed"
        | "cyan_bed" | "purple_bed" | "blue_bed" | "brown_bed" | "green_bed"
        | "red_bed" | "black_bed" | "shelf_mushroom" => dist *= 0.5,
        // Stalagmite: Horizon's `PointedDripstoneBlock.fallOn`
        // calls `causeFallDamage(distance + 2.5, 2.0)` against the
        // 3-block safe distance, i.e. an effective safe distance
        // of 0.5 at twice the damage (`floor(2 * dist - 1)` in
        // Java, `ceil(2 * dist - 1 - 1e-4)` after this file's
        // Bedrock shift) -- not safe 0, which dealt exactly one
        // extra damage at every distance and hurt on any drop
        // over ~0.25 blocks. A hanging or non-tip state is an
        // ordinary landing block.
        "pointed_dripstone" if state_well_formed && stalagmite_state(props) => {
            multiplier = 2.0;
            safe = 0.5;
        }
        _ => {}
    }
    struct FallWorld {
        safe_fall_distance: f64,
    }
    impl LivingFallWorld for FallWorld {
        type Error = std::convert::Infallible;
        type Sound = ();
        fn impact_position(&self) -> Option<Vec3> {
            None
        }
        fn y(&self) -> f64 {
            0.0
        }
        fn reset_impulse(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
        fn try_reset_impulse(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
        fn immune_to_fall_damage(&mut self) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn propagate_fall_to_passengers(
            &mut self,
            _distance: f64,
            _multiplier: f32,
        ) -> Result<(), Self::Error> {
            Ok(())
        }
        fn safe_fall_distance(&mut self) -> Result<f64, Self::Error> {
            Ok(self.safe_fall_distance)
        }
        fn fall_damage_multiplier(&mut self) -> Result<f64, Self::Error> {
            Ok(1.0)
        }
        fn fall_sound(&mut self, _big: bool) -> Result<(), Self::Error> {
            Ok(())
        }
        fn play_fall_sound(&mut self, _sound: ()) -> Result<(), Self::Error> {
            Ok(())
        }
        fn play_block_fall_sound(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
        fn hurt(&mut self, _damage: f32) -> Result<(), Self::Error> {
            Ok(())
        }
    }
    let safe_bonus = if safe_bonus.is_finite() {
        safe_bonus.max(0.0)
    } else {
        0.0
    };
    let mut world = FallWorld {
        safe_fall_distance: safe + safe_bonus,
    };
    let shifted = dist + (1.0 - 1e-4) / f64::from(multiplier);
    calculate_fall_damage(&mut world, shifted, multiplier)
        .unwrap_or(0)
        .max(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::geometry::Vec3;

    struct Landing {
        replacement: Option<f32>,
        damage: f32,
        sounds: usize,
    }
    impl LivingFallWorld for Landing {
        type Error = ();
        type Sound = bool;
        fn impact_position(&self) -> Option<Vec3> {
            None
        }
        fn y(&self) -> f64 {
            0.0
        }
        fn reset_impulse(&mut self) -> Result<(), ()> {
            Ok(())
        }
        fn try_reset_impulse(&mut self) -> Result<(), ()> {
            Ok(())
        }
        fn immune_to_fall_damage(&mut self) -> Result<bool, ()> {
            Ok(false)
        }
        fn propagate_fall_to_passengers(&mut self, _: f64, _: f32) -> Result<(), ()> {
            Ok(())
        }
        fn safe_fall_distance(&mut self) -> Result<f64, ()> {
            Ok(3.0)
        }
        fn fall_damage_multiplier(&mut self) -> Result<f64, ()> {
            Ok(1.0)
        }
        fn modify_fall_damage(&mut self, distance: f64, damage: f32) -> Result<f32, ()> {
            assert_eq!((distance, damage), (13.0, 10.0));
            assert_eq!((self.sounds, self.damage), (0, 0.0));
            Ok(self.replacement.unwrap_or(damage))
        }
        fn fall_sound(&mut self, big: bool) -> Result<bool, ()> {
            Ok(big)
        }
        fn play_fall_sound(&mut self, _: bool) -> Result<(), ()> {
            self.sounds += 1;
            Ok(())
        }
        fn play_block_fall_sound(&mut self) -> Result<(), ()> {
            self.sounds += 1;
            Ok(())
        }
        fn hurt(&mut self, damage: f32) -> Result<(), ()> {
            self.damage = damage;
            Ok(())
        }
    }
    #[test]
    fn landing_damage_is_changed_before_sounds_and_hurt() {
        for (replacement, expected) in [(None, 10.0), (Some(2.0), 2.0), (Some(0.0), 0.0)] {
            let mut w = Landing {
                replacement,
                damage: 0.0,
                sounds: 0,
            };
            assert_eq!(
                cause_living_fall_damage(&mut w, 13.0, 1.0),
                Ok(expected > 0.0)
            );
            assert_eq!(w.damage, expected);
            assert_eq!(w.sounds, if expected > 0.0 { 2 } else { 0 });
        }
    }

    /// A wind charge's or mace's impact position with no grace time left.
    fn impact() -> ImpulseContext {
        ImpulseContext {
            reset_grace_time: 0,
            impact_position: Some(Vec3::new(0.5, 64.0, 0.5)),
        }
    }

    #[test]
    fn a_ground_move_keeps_the_context_for_forty_ticks_then_ends_it() {
        let mut c = impact();
        c.set_ignore_fall_damage(true, Some(Vec3::new(0.0, 64.0, 0.0)));
        for _ in 0..40 {
            c.after_move(true);
            assert!(c.ignores_fall_damage());
            c.tick_grace_time();
        }
        c.after_move(true);
        assert!(!c.ignores_fall_damage());
    }
    #[test]
    fn a_move_that_lands_in_a_liquid_ends_the_impulse_context() {
        let mut impulse = impact();
        impulse.landed_in_liquid(-0.08, true);
        assert!(impulse.impact_position.is_none());
    }

    #[test]
    fn a_move_that_lands_on_dry_ground_keeps_it() {
        let mut impulse = impact();
        impulse.landed_in_liquid(-0.08, false);
        assert_eq!(impulse.impact_position, Some(Vec3::new(0.5, 64.0, 0.5)));
    }

    #[test]
    fn a_rise_through_a_liquid_keeps_it() {
        let mut impulse = impact();
        impulse.landed_in_liquid(0.2, true);
        assert!(impulse.ignores_fall_damage());
    }

    #[test]
    fn bedrock_landing_arithmetic_matches_both_live_paths() {
        // Player path values (jump-boost bonus, dripstone, hay).
        assert_eq!(bedrock_fall_damage(4.0, "stone", 0.0, false, false), 1);
        assert_eq!(bedrock_fall_damage(4.5, "stone", 0.0, false, false), 2);
        assert_eq!(bedrock_fall_damage(10.0, "stone", 2.0, false, false), 5);
        assert_eq!(bedrock_fall_damage(23.0, "hay_block", 0.0, false, false), 4);
        assert_eq!(bedrock_fall_damage(4.0, "pointed_dripstone", 0.0, false, false), 7);
        assert_eq!(bedrock_fall_damage(2.0, "pointed_dripstone", 0.0, false, false), 3);
        // A half-block drop onto the tip is safe; 1.25 (a jump
        // onto it) and 3 blocks follow ceil(2 * dist - 1).
        assert_eq!(bedrock_fall_damage(0.5, "pointed_dripstone", 0.0, false, false), 0);
        assert_eq!(bedrock_fall_damage(1.25, "pointed_dripstone", 0.0, false, false), 2);
        assert_eq!(bedrock_fall_damage(3.0, "pointed_dripstone", 0.0, false, false), 5);
        // Mob path values (goat +10 bonus, bed halving, hay 20%).
        assert_eq!(bedrock_fall_damage(3.0, "stone", 0.0, false, false), 0);
        assert_eq!(bedrock_fall_damage(10.0, "stone", 0.0, false, false), 7);
        assert_eq!(bedrock_fall_damage(10.0, "hay_block", 0.0, false, false), 2);
        assert_eq!(bedrock_fall_damage(20.0, "bed", 0.0, false, false), 7);
        assert_eq!(bedrock_fall_damage(13.0, "stone", 10.0, false, false), 0);
        assert_eq!(bedrock_fall_damage(14.0, "stone", 10.0, false, false), 1);
        // Gates: immune species / slow falling, reset contact, corrupt state.
        assert_eq!(bedrock_fall_damage(50.0, "stone", 0.0, true, false), 0);
        assert_eq!(bedrock_fall_damage(23.0, "water", 0.0, false, true), 0);
        assert_eq!(bedrock_fall_damage(f64::NAN, "stone", 0.0, false, false), 0);
        assert_eq!(bedrock_fall_damage(f64::INFINITY, "stone", 0.0, false, false), 0);
    }

    #[test]
    fn bedrock_landing_names_with_state_still_match() {
        // The mob path hands over the live block name, state included:
        // bed halving, hay 20% and the stalagmite bonus must survive it.
        assert_eq!(
            bedrock_fall_damage(20.0, "bed[direction=0,head_piece_bit=0]", 0.0, false, false),
            7
        );
        assert_eq!(
            bedrock_fall_damage(23.0, "minecraft:hay_block[axis=y]", 0.0, false, false),
            4
        );
        assert_eq!(
            bedrock_fall_damage(
                4.0,
                "pointed_dripstone[dripstone_thickness=tip,hanging=0]",
                0.0,
                false,
                false
            ),
            7
        );
        // Hanging / non-tip dripstone is an ordinary landing block.
        assert_eq!(
            bedrock_fall_damage(
                4.0,
                "pointed_dripstone[dripstone_thickness=tip,hanging=1]",
                0.0,
                false,
                false
            ),
            1
        );
        assert_eq!(
            bedrock_fall_damage(
                4.0,
                "pointed_dripstone[dripstone_thickness=base,hanging=0]",
                0.0,
                false,
                false
            ),
            1
        );
    }

    #[test]
    fn bedrock_whitespace_around_name_and_state_still_matches() {
        // Formatting spaces are not identity: around the name,
        // before `[`, or after `]` they must not lose the landing
        // reaction (hay read as ordinary 20, bed as 17, the upward
        // stalagmite as 1), matching `block_landing`'s parsing.
        assert_eq!(
            bedrock_fall_damage(23.0, " minecraft:hay_block ", 0.0, false, false),
            4
        );
        assert_eq!(
            bedrock_fall_damage(20.0, " minecraft:bed [direction=0] ", 0.0, false, false),
            7
        );
        assert_eq!(
            bedrock_fall_damage(
                4.0,
                "minecraft:pointed_dripstone[hanging=0,dripstone_thickness=tip] ",
                0.0,
                false,
                false
            ),
            7
        );
        // Whitespace never rescues a contrary state: a hanging
        // dripstone stays an ordinary landing block.
        assert_eq!(
            bedrock_fall_damage(4.0, " pointed_dripstone [hanging=1] ", 0.0, false, false),
            1
        );
    }

    #[test]
    fn bedrock_partial_dripstone_state_takes_the_default_tip() {
        // Absent properties are the Bedrock defaults (hanging=0,
        // thickness=tip), in either spelling: a partial state is
        // still the upward tip, not an ordinary landing block.
        for landing in [
            "pointed_dripstone[hanging=0]",
            "pointed_dripstone[dripstone_thickness=tip]",
            "pointed_dripstone[vertical_direction=up]",
            "pointed_dripstone[thickness=tip]",
        ] {
            assert_eq!(bedrock_fall_damage(4.0, landing, 0.0, false, false), 7, "{landing}");
        }
        // The defaults never override a present property: contrary
        // or invalid values stay an ordinary landing block.
        for landing in [
            "pointed_dripstone[vertical_direction=down]",
            "pointed_dripstone[thickness=base]",
            "pointed_dripstone[hanging=sideways,dripstone_thickness=tip]",
            "pointed_dripstone[hanging=0,dripstone_thickness=banana]",
        ] {
            assert_eq!(bedrock_fall_damage(4.0, landing, 0.0, false, false), 1, "{landing}");
        }
    }

    #[test]
    fn bedrock_conflicting_dripstone_state_is_ordinary_in_any_order() {
        // Both spellings of one property present and disagreeing, a
        // repeated key, or a recognized key with no value: a contrary
        // or invalid present property wins over the defaults, so the
        // landing is ordinary (4 -> 1), never the stalagmite 7 --
        // whichever property happens to be written first.
        for landing in [
            "pointed_dripstone[vertical_direction=up,hanging=1]",
            "pointed_dripstone[hanging=1,vertical_direction=up]",
            "pointed_dripstone[thickness=tip,dripstone_thickness=base]",
            "pointed_dripstone[dripstone_thickness=base,thickness=tip]",
            "pointed_dripstone[hanging=0,hanging=1]",
            "pointed_dripstone[hanging]",
            "pointed_dripstone[thickness]",
        ] {
            assert_eq!(bedrock_fall_damage(4.0, landing, 0.0, false, false), 1, "{landing}");
        }
        // Agreeing spellings together still name the upward tip.
        assert_eq!(
            bedrock_fall_damage(
                4.0,
                "pointed_dripstone[vertical_direction=up,hanging=0,thickness=tip,dripstone_thickness=tip]",
                0.0,
                false,
                false
            ),
            7
        );
    }

    #[test]
    fn bedrock_malformed_dripstone_state_is_ordinary_not_a_stalagmite() {
        // A state that is not exactly one `[...]` group -- missing
        // or doubled closing bracket, trailing garbage, a nested
        // bracket -- is malformed, not an upward tip: at 4 blocks
        // it lands ordinary (1), never the stalagmite 7 that
        // trimming every trailing `]` used to produce.
        for landing in [
            "pointed_dripstone[hanging=0",
            "pointed_dripstone[hanging=0]]",
            "pointed_dripstone[]xyz",
            "pointed_dripstone[[hanging=0]]",
            "pointed_dripstone[hanging=0]xyz",
        ] {
            assert_eq!(bedrock_fall_damage(4.0, landing, 0.0, false, false), 1, "{landing}");
        }
        // The well-formed group, formatting whitespace included,
        // still names the upward tip.
        assert_eq!(
            bedrock_fall_damage(4.0, "pointed_dripstone[hanging=0] ", 0.0, false, false),
            7
        );
    }

    #[test]
    fn bedrock_wired_path_corrupt_bonus_and_state_spelling() {
        // Corrupt safe bonus is ignored, not immunity; negative too.
        assert_eq!(bedrock_fall_damage(10.0, "stone", f64::INFINITY, false, false), 7);
        assert_eq!(bedrock_fall_damage(10.0, "stone", f64::NAN, false, false), 7);
        assert_eq!(bedrock_fall_damage(10.0, "stone", -5.0, false, false), 7);
        // Honey shares hay's 20%; exact-integer landings stay exact.
        assert_eq!(bedrock_fall_damage(23.0, "minecraft:honey_block", 0.0, false, false), 4);
        assert_eq!(bedrock_fall_damage(8.0, "hay_block", 0.0, false, false), 1);
        assert_eq!(bedrock_fall_damage(3.0, "hay_block", 0.0, false, false), 0);
        assert_eq!(bedrock_fall_damage(6.0, "bed", 0.0, false, false), 0);
        assert_eq!(bedrock_fall_damage(8.0, "bed", 0.0, false, false), 1);
        // Java-spelled dripstone state, whitespace and all, and an
        // empty state behaving like the bare name.
        assert_eq!(
            bedrock_fall_damage(
                4.0,
                "pointed_dripstone[vertical_direction=up, thickness=tip]",
                0.0,
                false,
                false
            ),
            7
        );
        assert_eq!(
            bedrock_fall_damage(
                4.0,
                "pointed_dripstone[vertical_direction=down, thickness=tip]",
                0.0,
                false,
                false
            ),
            1
        );
        assert_eq!(bedrock_fall_damage(4.0, "pointed_dripstone[]", 0.0, false, false), 7);
        // A huge finite fall saturates instead of wrapping negative.
        assert_eq!(
            bedrock_fall_damage(1.0e18, "stone", 0.0, false, false),
            i32::MAX
        );
    }

    #[test]
    fn bedrock_coloured_beds_halve_the_fall_like_bed() {
        // The world stores Java coloured beds; landing on one must
        // halve the distance exactly like Bedrock `bed` (20 -> 7),
        // not take the full ordinary damage (20 -> 17).
        for landing in [
            "red_bed",
            "minecraft:white_bed[part=head,facing=north]",
            "light_blue_bed",
            "black_bed[direction=2,head_piece_bit=1]",
        ] {
            assert_eq!(bedrock_fall_damage(20.0, landing, 0.0, false, false), 7, "{landing}");
        }
        // Lookalike names are ordinary landing blocks.
        assert_eq!(bedrock_fall_damage(20.0, "bedrock", 0.0, false, false), 17);
        assert_eq!(bedrock_fall_damage(20.0, "red_bedding", 0.0, false, false), 17);
    }

    #[test]
    fn bedrock_shelf_mushroom_halves_the_fall_like_a_bed() {
        // Horizon shelf mushroom: fallDistanceReduction 0.5 (bounce
        // 0.75), so a 20-block fall lands as 10 -> 7, not the full 17;
        // the embedded facing/waterlogged state the world stores
        // must not hide the identity.
        assert_eq!(bedrock_fall_damage(20.0, "shelf_mushroom", 0.0, false, false), 7);
        assert_eq!(
            bedrock_fall_damage(
                20.0,
                "minecraft:shelf_mushroom[facing=north,waterlogged=false]",
                0.0,
                false,
                false
            ),
            7
        );
        assert_eq!(bedrock_fall_damage(6.0, "shelf_mushroom", 0.0, false, false), 0);
    }

    #[test]
    fn bedrock_foreign_namespace_is_an_ordinary_landing_block() {
        // A foreign namespace never names the vanilla block, as in
        // `block_landing`: no hay 20%, bed halving or stalagmite
        // bonus by short name alone (ordinary 20 / 17 / 1).
        assert_eq!(bedrock_fall_damage(23.0, "mod:hay_block", 0.0, false, false), 20);
        assert_eq!(bedrock_fall_damage(20.0, "mod:red_bed", 0.0, false, false), 17);
        assert_eq!(
            bedrock_fall_damage(4.0, "mod:pointed_dripstone[hanging=0]", 0.0, false, false),
            1
        );
        // The vanilla and empty namespaces keep their reactions.
        assert_eq!(bedrock_fall_damage(23.0, "minecraft:hay_block", 0.0, false, false), 4);
        assert_eq!(bedrock_fall_damage(23.0, ":hay_block", 0.0, false, false), 4);
        assert_eq!(
            bedrock_fall_damage(4.0, ":pointed_dripstone[hanging=0]", 0.0, false, false),
            7
        );
    }

    #[test]
    fn clearing_ignore_fall_damage_stops_ignoring_at_once() {
        let mut c = impact();
        c.set_ignore_fall_damage(true, Some(Vec3::new(0.0, 64.0, 0.0)));
        assert!(c.ignores_fall_damage());
        c.set_ignore_fall_damage(false, None);
        assert!(!c.ignores_fall_damage());
        assert_eq!(c.reset_grace_time, 0);
    }

    #[test]
    fn the_grace_time_defers_the_liquid_reset() {
        let mut impulse = ImpulseContext::default();
        impulse.set_ignore_fall_damage(true, Some(Vec3::new(0.5, 64.0, 0.5)));
        impulse.landed_in_liquid(-0.08, true);
        assert!(impulse.ignores_fall_damage());
    }
}
