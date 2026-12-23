//! Horizon `net.minecraft.world.damagesource.CombatRules`, copied
//! then harmonized to Bedrock plain data.
//!
//! * [`after_armor`] = `getDamageAfterAbsorb(entity, damage, source,
//!   armor, toughness)`: protection is
//!   `Mth.clamp(armor - damage / (2 + toughness / 4), armor * 0.2, 20)`,
//!   effectiveness is `protection / 25`, and a nonnull weapon on a
//!   server level rewrites effectiveness through the enchantment
//!   armor-effectiveness component (Breach), re-clamped to `0..=1`.
//!   Query order and short-circuit match Horizon: the weapon is asked
//!   first, the level only when a weapon exists, and the modifier
//!   only when both exist.
//! * [`after_magic`] = `getDamageAfterMagicAbsorb(damage,
//!   protection)`: protection clamped to `0..=20`, 4% per point.
//!   Pure arithmetic with no world query, so it is
//!   `const`-evaluable for compile-time protection tables.
//!
//! Bedrock harmonization lives with the callers, not here: the live
//! player path (`server.rs` damage -> `gameplay::damage_after_armor`)
//! and mob path (`entities.rs` damage) both enter
//! `damage_reduction::plain_after_reduction`, which runs
//! `damage_reduction::{after_armor, after_magic}` over plain Bedrock
//! data and lands here. Breach exists in Bedrock since 1.21 (mace
//! enchantment, up to level IV), and it is additive, not
//! multiplicative -- the modifier returns
//! `effectiveness - 0.15 * level` (15 percentage points per
//! level, so 0.70 effectiveness under Breach IV becomes 0.10,
//! not `0.70 * (1 - 0.15 * 4) = 0.28`), re-clamped to `0..=1`
//! here. The plain adapter already encodes that delta: its
//! `armor_effectiveness_factor` field carries `1 - 0.15 * level`
//! and `PlainDamageWorld` decodes it back to the subtraction
//! `effectiveness - (1 - factor)`, presenting a weapon exactly
//! when the factor is non-neutral, so a supplied factor does
//! reach this branch. The remaining gap is caller plumbing, not
//! adapter encoding: no production caller supplies a non-neutral
//! factor yet (the player and mob plain callers take the neutral
//! 1.0 default, with armor points clamped to `0..=20` and EPF
//! totals), so Breach maces get no armor-effectiveness reduction
//! on the live path until a shared caller carries the attacker's
//! Breach level into that factor. This module is the sole owner
//! of the armor/toughness and protection arithmetic; no duplicate
//! formula remains in the server tree.
//!
//! Bedrock harmonization guard: armor/toughness/protection inputs
//! are bounded to their attribute ranges (armor `0..=30`,
//! toughness `0..=20`, protection `0..=20`, NaN and signed zero
//! read as +0) and a
//! non-finite or non-positive damage reads as 0 -- the same verdict
//! `plain_after_reduction` gives a corrupt amount, extended to the
//! direct crate callers (`damage_reduction`, `living_damage`,
//! `server_player_damage`) that do not all pre-guard it -- before
//! the copied formula runs, a NaN armor-effectiveness modifier
//! leaves effectiveness unmodified, and an infinite modifier
//! clamps to the Horizon `0..=1` bound (+inf negates fully,
//! -inf negates nothing) instead of leaking into the result.
//! The weapon/level/modifier
//! query order still runs exactly as Horizon even for a contained
//! damage. Every in-range value takes the Horizon path bit-for-bit;
//! only corrupt out-of-range state -- which previously amplified
//! damage (negative armor), negated punch-through (infinite
//! toughness), healed (negative damage), or poisoned the result
//! to NaN (NaN damage/toughness/protection/modifier, infinite
//! damage against a fully clamped modifier) -- is contained. No
//! re-export duplicates these functions.

/// `Mth.clamp(float, float, float)`: the one owner is
/// `horizon_core::jmath::clamp_f32`, in vanilla's own form
/// `value < min ? min : Math.min(value, max)`. That is NOT the
/// `Math.min(Math.max(value, min), max)` composition this module
/// previously carried as a local copy: the two differ for a NaN
/// lower bound (vanilla skips it, the composition propagates it),
/// for `min > max` (vanilla returns `min` whenever
/// `value < min`), and for a `-0.0` value at a `+0.0` lower bound
/// (vanilla keeps `-0.0` through `Math.min`, the composition
/// rewrites it to `+0.0` through `Math.max`) -- the last is
/// reachable here from a modifier returning `-0.0`. The local
/// copy is deleted; both call sites below run the copied form.
use horizon_core::jmath::clamp_f32 as clamp;

/// Contain a corrupt damage input: non-finite or non-positive
/// reads as no damage. Positive finite values pass through.
///
/// Spelled as the range `0 < damage <= f32::MAX`, which is the
/// same set: every positive finite `f32` is at most `f32::MAX`,
/// `+inf` fails the upper bound, and NaN (either sign, any
/// payload) and non-positive values -- `-0.0` included, so the
/// contained result is `+0.0` -- fail the lower one. The
/// `is_finite() && damage > 0.0` spelling compiled to an integer
/// bit-pattern test with several branches on the per-hit path
/// (both [`after_armor`] and [`after_magic`] run this); the
/// range form compiles to two branchless SSE compare-and-mask
/// pairs instead, with identical bits for every input.
const fn sane_damage(damage: f32) -> f32 {
    if damage > 0.0 && damage <= f32::MAX {
        damage
    } else {
        0.0
    }
}

/// Bound a corrupt attribute-style input to `0..=max`; NaN and
/// signed zero read as +0, so a `-0.0` armor cannot leak a `-0.0`
/// protection floor / effectiveness into the modifier callback
/// (where `signum` or a reciprocal would observe the sign) while
/// a `+0.0` armor yields `+0.0` effectiveness. Positive in-range
/// values pass through unchanged.
///
/// Spelled as two comparisons -- positive, then below `max` --
/// instead of `is_nan() || value <= 0.0` plus `value > max`:
/// NaN (either sign, any payload), signed zero, and negatives
/// all fail the first, `+inf` and values at or above `max` fail
/// the second and cap at `max` (a value exactly `max` returns
/// `max`, the same bits), and only a positive value below `max`
/// passes through. Same bits for every input, one fewer
/// comparison on the per-hit path (armor and toughness in
/// [`after_armor`], protection in [`after_magic`]), and still
/// const-evaluable.
const fn bounded(value: f32, max: f32) -> f32 {
    if value > 0.0 {
        if value < max {
            value
        } else {
            max
        }
    } else {
        0.0
    }
}

/// The slice of Horizon state `getDamageAfterAbsorb` touches:
/// `source.getWeaponItem()`, `entity.level() instanceof ServerLevel`,
/// and `EnchantmentHelper.modifyArmorEffectiveness`.
///
/// `Weapon`/`ServerLevel` carry no `Copy` bound: Horizon passes an
/// `ItemStack`/`ServerLevel` object, so a Bedrock caller holding an
/// owned (non-`Copy`) stack/level handle implements this without
/// cloning it first. The handles are consumed, not lent, though:
/// Horizon keeps its shared `ItemStack` whatever happens, but here
/// a `Some` weapon is moved into the modifier only when
/// `server_level` also yields `Some`; on the no-level and
/// level-error paths the weapon handle is dropped before
/// [`after_armor`] returns, never handed back, and the modifier
/// call itself consumes both handles whatever it returns. A caller
/// that needs its weapon handle afterwards must share or clone it
/// before `weapon` yields it.
///
/// The method defaults are Horizon's no-weapon path, which is the
/// common case (environmental damage: fall, fire, drowning, ...):
/// no weapon, so the level is never queried and effectiveness is
/// unmodified. Without defaults every such world had to stub all
/// three methods, including a `modify_armor_effectiveness` that
/// its own `weapon` made unreachable -- typically an
/// `unreachable!()` panic stub that turns live if `weapon` later
/// starts returning `Some`. A world opts into the modifier chain
/// by overriding `weapon` (and `server_level`/`modify_...` for
/// the enchantment itself); existing full implementations are
/// unaffected.
pub trait ArmorWorld {
    type Error;
    type Weapon;
    type ServerLevel;
    fn weapon(&mut self) -> Result<Option<Self::Weapon>, Self::Error> {
        Ok(None)
    }
    fn server_level(&mut self) -> Result<Option<Self::ServerLevel>, Self::Error> {
        Ok(None)
    }
    /// Called only with a nonnull weapon and a server level. Implementations
    /// apply the weapon's actual armor-effectiveness enchantment components.
    /// The default leaves effectiveness unmodified (no such component).
    fn modify_armor_effectiveness(
        &mut self,
        _level: Self::ServerLevel,
        _weapon: Self::Weapon,
        effectiveness: f32,
    ) -> Result<f32, Self::Error> {
        Ok(effectiveness)
    }
}

/// Forwarding through indirection: a caller holding the world as a
/// `&mut W` field (the shape the surrounding damage traits use for
/// their environments) or a boxed `Box<W>` can hand `&mut` that
/// handle straight to [`after_armor`]; without these impls such a
/// caller cannot name the world type at all and must manually
/// reborrow (`&mut *field`) at every call site. Delegation is
/// exact: same query order, same short-circuit, same error.
impl<W: ArmorWorld + ?Sized> ArmorWorld for &mut W {
    type Error = W::Error;
    type Weapon = W::Weapon;
    type ServerLevel = W::ServerLevel;
    fn weapon(&mut self) -> Result<Option<Self::Weapon>, Self::Error> {
        (**self).weapon()
    }
    fn server_level(&mut self) -> Result<Option<Self::ServerLevel>, Self::Error> {
        (**self).server_level()
    }
    fn modify_armor_effectiveness(
        &mut self,
        level: Self::ServerLevel,
        weapon: Self::Weapon,
        effectiveness: f32,
    ) -> Result<f32, Self::Error> {
        (**self).modify_armor_effectiveness(level, weapon, effectiveness)
    }
}

impl<W: ArmorWorld + ?Sized> ArmorWorld for Box<W> {
    type Error = W::Error;
    type Weapon = W::Weapon;
    type ServerLevel = W::ServerLevel;
    fn weapon(&mut self) -> Result<Option<Self::Weapon>, Self::Error> {
        (**self).weapon()
    }
    fn server_level(&mut self) -> Result<Option<Self::ServerLevel>, Self::Error> {
        (**self).server_level()
    }
    fn modify_armor_effectiveness(
        &mut self,
        level: Self::ServerLevel,
        weapon: Self::Weapon,
        effectiveness: f32,
    ) -> Result<f32, Self::Error> {
        (**self).modify_armor_effectiveness(level, weapon, effectiveness)
    }
}

/// `CombatRules.getDamageAfterAbsorb`.
///
/// `W: ?Sized`: a caller holding the runtime-chosen world as a
/// plain `&mut dyn ArmorWorld<..>` (the shape the forwarding
/// impls above exist to support) can hand that reference straight
/// in; with the implicit `Sized` bound it had to double-reference
/// (`&mut &mut dyn ..`) or box the world first, unlike every
/// concrete world.
///
/// `inline`: this runs on every landed hit; the generic body is
/// already codegenned per world type, and the hint keeps the
/// small arithmetic in the caller's damage path instead of a
/// call boundary the optimizer may or may not cross.
#[inline]
pub fn after_armor<W: ArmorWorld + ?Sized>(
    world: &mut W,
    damage: f32,
    armor: f32,
    toughness: f32,
) -> Result<f32, W::Error> {
    let damage = sane_damage(damage);
    let armor = bounded(armor, 30.0);
    // Zero armor (the common unarmored-mob hit, and every
    // corrupt armor `bounded` read as 0) needs no punch-through
    // division: `clamp(0 - damage / divisor, 0, 20)` is exactly
    // +0 for the contained damage and positive divisor, so
    // effectiveness is exactly +0 whatever the toughness. Only
    // the arithmetic is skipped -- the weapon/level/modifier
    // chain below still runs in Horizon order and may still
    // raise effectiveness from +0.
    let effectiveness = if armor == 0.0 {
        0.0
    } else {
        let divisor = 2.0 + bounded(toughness, 20.0) / 4.0;
        let protection = clamp(armor - damage / divisor, armor * 0.2, 20.0);
        protection / 25.0
    };
    if let Some(weapon) = world.weapon()?
        && let Some(level) = world.server_level()?
    {
        let modified = world.modify_armor_effectiveness(level, weapon, effectiveness)?;
        if !modified.is_nan() {
            // Zero effectiveness from the modifier (`0.0`/`-0.0`)
            // returns the contained hit untouched: vanilla
            // `Mth.clamp` keeps both signed zeros as-is (see
            // clamp_is_vanilla_mth_form), so the factor is
            // exactly `1.0 - 0.0 == 1.0` (likewise for `-0.0`)
            // and `damage * 1.0` is exactly `damage` for the
            // contained damage -- `+0.0`, subnormal, and
            // `f32::MAX` included.
            if modified == 0.0 {
                return Ok(damage);
            }
            // Horizon re-clamps the modified effectiveness to
            // `0..=1`; the modifier result is arbitrary (negative,
            // above 1, infinite), so the copied clamp runs here,
            // the one path that can leave the range.
            return Ok(damage * (1.0 - clamp(modified, 0.0, 1.0)));
        }
        // A NaN modifier leaves effectiveness unmodified and
        // falls through to the unmodified path below.
    }
    // Unmodified effectiveness needs no re-clamp: protection
    // above clamps to `0..=20` (the floor `armor * 0.2` lies in
    // `0..=6` for the bounded armor, and the ceiling is 20), so
    // effectiveness lies in `0..=0.8` and is never `-0.0`
    // (protection is `+0.0` at its lowest), making Horizon's
    // unconditional `clamp(effectiveness, 0, 1)` the identity
    // bit-for-bit on this path. Skipping it removes the
    // branchy Java `Math.min` form from the common hit -- no
    // weapon, no server level, or a NaN modifier, which is
    // every live plain-adapter hit while its factor stays
    // neutral -- and only that arithmetic is skipped: the
    // weapon/level/modifier chain above has already run in
    // Horizon order. If the protection ceiling ever moves past
    // 25 this proof breaks; the ceiling test below pins the
    // 0.8 maximum so that change fails loudly here first.
    // Zero effectiveness (the common unarmored hit, and every
    // corrupt armor `bounded` read as 0 that no modifier
    // raised) likewise returns the contained hit untouched,
    // mirroring the zero-protection path in [`after_magic`].
    if effectiveness == 0.0 {
        return Ok(damage);
    }
    Ok(damage * (1.0 - effectiveness))
}

/// `CombatRules.getDamageAfterMagicAbsorb`.
///
/// `must_use`: unlike [`after_armor`], whose `Result` already
/// forces handling, a discarded return here would silently apply
/// the unreduced hit, so the compiler now flags that caller bug.
///
/// `const`: unlike [`after_armor`], this queries no world state,
/// so a caller precomputing a protection table can evaluate it
/// at compile time instead of duplicating the formula in a
/// `const` initializer (which the non-`const` form forced).
#[must_use = "after_magic returns the reduced damage; discarding it applies the unreduced hit"]
#[inline]
pub const fn after_magic(damage: f32, protection: f32) -> f32 {
    let damage = sane_damage(damage);
    let protection = bounded(protection, 20.0);
    // Zero protection (no Protection enchantments, and every
    // corrupt protection `bounded` read as 0) returns the hit
    // untouched: `damage * (1 - 0 / 25)` is exactly `damage`,
    // subnormal and `f32::MAX` included, so skip the division
    // and multiplication on that path.
    if protection == 0.0 {
        damage
    } else {
        damage * (1.0 - protection / 25.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::convert::Infallible;

    #[derive(Default)]
    struct World {
        weapon: Option<()>,
        level: Option<()>,
        modified: Option<f32>,
        level_queries: u32,
        modify_calls: u32,
        seen_effectiveness: f32,
    }
    impl ArmorWorld for World {
        type Error = Infallible;
        type Weapon = ();
        type ServerLevel = ();
        fn weapon(&mut self) -> Result<Option<()>, Infallible> {
            Ok(self.weapon)
        }
        fn server_level(&mut self) -> Result<Option<()>, Infallible> {
            self.level_queries += 1;
            Ok(self.level)
        }
        fn modify_armor_effectiveness(
            &mut self,
            (): (),
            (): (),
            effectiveness: f32,
        ) -> Result<f32, Infallible> {
            self.modify_calls += 1;
            self.seen_effectiveness = effectiveness;
            Ok(self.modified.unwrap_or(effectiveness))
        }
    }

    #[test]
    fn armor_and_toughness_match_vanilla() {
        let mut w = World::default();
        // Full diamond (toughness 8): clamp(20 - 10/4, 4, 20) =
        // 17.5, effectiveness 0.7, so 10 -> 3. Full netherite
        // toughness is 12, not 8: clamp(20 - 10/5, 4, 20) = 18,
        // effectiveness 0.72, so 10 -> 2.8.
        assert_eq!(after_armor(&mut w, 10.0, 20.0, 8.0).unwrap(), 3.0);
        assert!((after_armor(&mut w, 10.0, 20.0, 12.0).unwrap() - 2.8).abs() < 1e-6);
        // No armor, no reduction.
        assert_eq!(after_armor(&mut w, 10.0, 0.0, 0.0).unwrap(), 10.0);
        // Huge hit punches through to the armor * 0.2 floor:
        // clamp(20 - 50, 4, 20) = 4, effectiveness 0.16, 100 -> 84.
        assert_eq!(after_armor(&mut w, 100.0, 20.0, 0.0).unwrap(), 84.0);
        // No weapon: level is never queried (Horizon short-circuit).
        assert_eq!(w.level_queries, 0);
        assert_eq!(w.modify_calls, 0);
    }

    #[test]
    fn weapon_modifier_only_on_server_level_and_clamped() {
        // Weapon but no server level: modifier untouched.
        let mut w = World { weapon: Some(()), ..Default::default() };
        assert_eq!(after_armor(&mut w, 10.0, 20.0, 8.0).unwrap(), 3.0);
        assert_eq!(w.modify_calls, 0);

        // Breach-style modifier receives protection / 25 and its
        // result is clamped to 0..=1.
        let mut w = World {
            weapon: Some(()),
            level: Some(()),
            modified: Some(0.0),
            ..Default::default()
        };
        assert_eq!(after_armor(&mut w, 10.0, 20.0, 8.0).unwrap(), 10.0);
        assert_eq!(w.seen_effectiveness, 0.7);
        w.modified = Some(2.0);
        assert_eq!(after_armor(&mut w, 10.0, 20.0, 8.0).unwrap(), 0.0);
        // A corrupt NaN modifier leaves effectiveness unmodified
        // instead of poisoning the damage to NaN.
        w.modified = Some(f32::NAN);
        assert_eq!(after_armor(&mut w, 10.0, 20.0, 8.0).unwrap(), 3.0);
        // Infinite modifiers clamp to the Horizon 0..=1 bound:
        // +inf negates fully, -inf negates nothing, neither
        // leaks a non-finite result.
        w.modified = Some(f32::INFINITY);
        assert_eq!(after_armor(&mut w, 10.0, 20.0, 8.0).unwrap(), 0.0);
        w.modified = Some(f32::NEG_INFINITY);
        assert_eq!(after_armor(&mut w, 10.0, 20.0, 8.0).unwrap(), 10.0);
    }

    #[test]
    fn corrupt_attribute_inputs_are_bounded() {
        let mut w = World::default();
        // Negative/NaN armor reads as no armor, never amplification.
        assert_eq!(after_armor(&mut w, 10.0, -20.0, 0.0).unwrap(), 10.0);
        assert_eq!(after_armor(&mut w, 10.0, f32::NAN, 0.0).unwrap(), 10.0);
        // Armor above the attribute bound caps at 30: a 100 hit
        // punches through to the 30 * 0.2 = 6 floor, 100 -> 76.
        assert!((after_armor(&mut w, 100.0, 1000.0, 0.0).unwrap() - 76.0).abs() < 1e-4);
        // NaN/negative toughness reads as 0: clamp(20 - 5, 4, 20)
        // = 15, effectiveness 0.6, so 10 -> 4.
        assert!((after_armor(&mut w, 10.0, 20.0, f32::NAN).unwrap() - 4.0).abs() < 1e-6);
        assert!((after_armor(&mut w, 10.0, 20.0, -8.0).unwrap() - 4.0).abs() < 1e-6);
        // Infinite toughness caps at the attribute bound 20, the
        // same result as toughness 20 (not full punch-through
        // negation).
        assert_eq!(
            after_armor(&mut w, 10.0, 20.0, f32::INFINITY).unwrap(),
            after_armor(&mut w, 10.0, 20.0, 20.0).unwrap()
        );
        // Infinite armor caps at the attribute bound 30 (same
        // 100 -> 76 punch-through as armor 1000 above); negative
        // infinite armor/toughness read as 0, never amplification.
        assert!((after_armor(&mut w, 100.0, f32::INFINITY, 0.0).unwrap() - 76.0).abs() < 1e-4);
        assert_eq!(
            after_armor(&mut w, 10.0, f32::NEG_INFINITY, f32::NEG_INFINITY).unwrap(),
            10.0
        );
    }

    #[test]
    fn negative_zero_inputs_read_as_positive_zero() {
        // -0.0 armor/toughness must not hand the modifier a -0.0
        // effectiveness: +0.0 armor yields +0.0, and the sign of
        // zero is observable (signum, reciprocal, to_bits).
        let mut w = World {
            weapon: Some(()),
            level: Some(()),
            ..Default::default()
        };
        assert_eq!(after_armor(&mut w, 10.0, -0.0, -0.0).unwrap(), 10.0);
        assert_eq!(w.seen_effectiveness.to_bits(), 0.0f32.to_bits());
        assert_eq!(after_magic(10.0, -0.0), 10.0);
    }

    #[test]
    fn clamp_is_vanilla_mth_form() {
        // Vanilla Mth.clamp is `value < min ? min :
        // Math.min(value, max)`, not min(max(value, min), max):
        // with min > max a value below min returns min itself,
        // and only a value at/above min reaches Math.min.
        assert_eq!(clamp(0.0, 10.0, 5.0), 10.0);
        assert_eq!(clamp(7.0, 10.0, 5.0), 10.0);
        assert_eq!(clamp(12.0, 10.0, 5.0), 5.0);
        // A NaN lower bound is skipped by the false comparison;
        // a NaN upper bound or value still propagates through
        // Math.min.
        assert_eq!(clamp(1.0, f32::NAN, 5.0), 1.0);
        assert!(clamp(1.0, 0.0, f32::NAN).is_nan());
        assert!(clamp(f32::NAN, 0.0, 5.0).is_nan());
        // Signed zero: -0 < +0 is false, so Math.min(-0, +0)
        // keeps -0; Math.min(+0, -0) is likewise -0. (The old
        // min(max(..)) composition returned +0 for the first.)
        assert_eq!(clamp(-0.0, 0.0, 0.0).to_bits(), (-0.0f32).to_bits());
        assert_eq!(clamp(0.0, -0.0, -0.0).to_bits(), (-0.0f32).to_bits());
        assert_eq!(clamp(3.0, 0.0, 5.0), 3.0);
        assert_eq!(clamp(-1.0, 0.0, 5.0), 0.0);
        assert_eq!(clamp(9.0, 0.0, 5.0), 5.0);
    }

    #[test]
    fn corrupt_damage_reads_as_no_damage() {
        // Query order is preserved: the weapon/level/modifier chain
        // still runs for a contained damage.
        let mut w = World {
            weapon: Some(()),
            level: Some(()),
            modified: Some(1.0),
            ..Default::default()
        };
        for damage in [f32::NAN, -10.0, f32::INFINITY, f32::NEG_INFINITY, -0.0] {
            // Contained damage reads as +0, never -0: the sign is
            // observable downstream (reciprocal, signum, to_bits).
            assert_eq!(
                after_armor(&mut w, damage, 20.0, 8.0).unwrap().to_bits(),
                0.0f32.to_bits()
            );
            assert_eq!(after_magic(damage, 20.0).to_bits(), 0.0f32.to_bits());
        }
        assert_eq!(w.modify_calls, 5);
    }

    #[test]
    fn sane_damage_range_form_keeps_exact_boundaries() {
        // Regression for the branchless range spelling
        // `0 < damage <= f32::MAX` replacing
        // `is_finite() && damage > 0.0`: the upper bound must
        // admit `f32::MAX` itself (and the value just below it)
        // while still rejecting `+inf`, whose bit pattern is the
        // very next one, and the lower bound must admit the
        // smallest subnormal while rejecting signed zero and
        // negative subnormals. NaN payloads of either sign --
        // quiet and signaling patterns included -- fail both
        // comparisons and read as +0, never leaking a payload.
        for damage in [
            f32::MAX,
            f32::from_bits(f32::MAX.to_bits() - 1),
            f32::from_bits(1),
            f32::MIN_POSITIVE,
            1.0,
        ] {
            assert_eq!(sane_damage(damage).to_bits(), damage.to_bits(), "{damage}");
        }
        for damage in [
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::from_bits(0x7fc0_0001),
            f32::from_bits(0xffc0_0001),
            f32::from_bits(0x7f80_0001),
            f32::from_bits(0x8000_0001),
            -0.0,
            0.0,
            -1.0,
        ] {
            assert_eq!(
                sane_damage(damage).to_bits(),
                0.0f32.to_bits(),
                "{damage} {:#x}",
                damage.to_bits()
            );
        }
        // The guard stays const-evaluable for after_magic tables.
        const MAX_DAMAGE: f32 = sane_damage(f32::MAX);
        const INF_DAMAGE: f32 = sane_damage(f32::INFINITY);
        assert_eq!(MAX_DAMAGE.to_bits(), f32::MAX.to_bits());
        assert_eq!(INF_DAMAGE.to_bits(), 0.0f32.to_bits());
    }

    #[test]
    fn bounded_range_form_keeps_exact_boundaries() {
        // Regression for the two-comparison spelling of
        // `bounded` replacing `is_nan() || value <= 0.0` plus
        // `value > max`: dropping the explicit NaN test is only
        // sound because NaN fails `value > 0.0`, and the cap
        // branch now also takes a value exactly at `max`. Pin
        // every boundary bit-for-bit at both caps in use
        // (protection/toughness 20, armor 30): just below the
        // cap and the smallest subnormal pass through, at/above
        // the cap and `+inf` cap, and NaN payloads of either
        // sign -- quiet and signaling patterns included --
        // signed zero, and negative values read as +0.
        for max in [20.0f32, 30.0] {
            for value in [
                f32::from_bits(max.to_bits() - 1),
                f32::from_bits(1),
                f32::MIN_POSITIVE,
                1.0,
            ] {
                assert_eq!(bounded(value, max).to_bits(), value.to_bits(), "{value} {max}");
            }
            for value in [
                max,
                f32::from_bits(max.to_bits() + 1),
                f32::INFINITY,
                f32::MAX,
            ] {
                assert_eq!(bounded(value, max).to_bits(), max.to_bits(), "{value} {max}");
            }
            for value in [
                0.0,
                -0.0,
                -1.0,
                f32::NEG_INFINITY,
                f32::from_bits(0x7fc0_0001),
                f32::from_bits(0xffc0_0001),
                f32::from_bits(0x7f80_0001),
                f32::from_bits(0x8000_0001),
            ] {
                assert_eq!(
                    bounded(value, max).to_bits(),
                    0.0f32.to_bits(),
                    "{value} {:#x} {max}",
                    value.to_bits()
                );
            }
        }
        // The guard stays const-evaluable for after_magic tables.
        const CAPPED: f32 = bounded(f32::INFINITY, 20.0);
        const NAN_VALUE: f32 = bounded(f32::NAN, 30.0);
        const IN_RANGE: f32 = bounded(7.5, 20.0);
        assert_eq!(CAPPED.to_bits(), 20.0f32.to_bits());
        assert_eq!(NAN_VALUE.to_bits(), 0.0f32.to_bits());
        assert_eq!(IN_RANGE.to_bits(), 7.5f32.to_bits());
    }

    #[test]
    fn magic_absorb_caps_at_twenty() {
        // 10 * (1 - 20/25) in f32 is 1.9999999, like Java float.
        assert!((after_magic(10.0, 20.0) - 2.0).abs() < 1e-6);
        assert_eq!(after_magic(10.0, 99.0), after_magic(10.0, 20.0));
        assert_eq!(after_magic(10.0, -5.0), 10.0);
        assert_eq!(after_magic(10.0, 0.0), 10.0);
        // Corrupt NaN protection reads as no protection.
        assert_eq!(after_magic(10.0, f32::NAN), 10.0);
        // Infinite protection caps at 20; negative infinite
        // protection reads as none.
        assert_eq!(after_magic(10.0, f32::INFINITY), after_magic(10.0, 20.0));
        assert_eq!(after_magic(10.0, f32::NEG_INFINITY), 10.0);
    }

    #[test]
    fn magic_absorb_is_const_evaluable() {
        // Pure arithmetic: a protection table can be built at
        // compile time, corrupt-input guards included, with the
        // same bits the runtime call produces.
        const FULL: f32 = after_magic(10.0, 20.0);
        const CAPPED: f32 = after_magic(10.0, 99.0);
        const INFINITE_PROTECTION: f32 = after_magic(10.0, f32::INFINITY);
        const NAN_PROTECTION: f32 = after_magic(10.0, f32::NAN);
        const NAN_DAMAGE: f32 = after_magic(f32::NAN, 20.0);
        const NEGATIVE_DAMAGE: f32 = after_magic(-10.0, 20.0);
        assert!((FULL - 2.0).abs() < 1e-6);
        assert_eq!(CAPPED.to_bits(), FULL.to_bits());
        assert_eq!(INFINITE_PROTECTION.to_bits(), FULL.to_bits());
        assert_eq!(NAN_PROTECTION, 10.0);
        assert_eq!(NAN_DAMAGE.to_bits(), 0.0f32.to_bits());
        assert_eq!(NEGATIVE_DAMAGE.to_bits(), 0.0f32.to_bits());
        assert_eq!(FULL.to_bits(), after_magic(10.0, 20.0).to_bits());
    }

    #[test]
    fn owned_weapon_and_level_handles_need_no_copy() {
        // Horizon hands over an ItemStack/ServerLevel object; the
        // Bedrock equivalents may be owned non-Copy handles. Each is
        // moved once into the modifier, so no Copy bound is needed.
        struct OwnedWorld;
        impl ArmorWorld for OwnedWorld {
            type Error = Infallible;
            type Weapon = Box<str>;
            type ServerLevel = Vec<u8>;
            fn weapon(&mut self) -> Result<Option<Box<str>>, Infallible> {
                Ok(Some("mace".into()))
            }
            fn server_level(&mut self) -> Result<Option<Vec<u8>>, Infallible> {
                Ok(Some(vec![1, 2, 3]))
            }
            fn modify_armor_effectiveness(
                &mut self,
                level: Vec<u8>,
                weapon: Box<str>,
                effectiveness: f32,
            ) -> Result<f32, Infallible> {
                assert_eq!(&*weapon, "mace");
                assert_eq!(level, [1, 2, 3]);
                Ok(effectiveness * 0.5)
            }
        }
        // Effectiveness 0.7 halved to 0.35, so 10 -> 6.5.
        let reduced = after_armor(&mut OwnedWorld, 10.0, 20.0, 8.0).unwrap();
        assert!((reduced - 6.5).abs() < 1e-6, "{reduced}");
    }

    #[test]
    fn error_paths_short_circuit_like_horizon() {
        // A failing query stops the chain exactly where Horizon
        // would: no level query after a weapon error, no modifier
        // call after a level error, and the error itself propagates
        // unchanged instead of falling back to unmodified damage.
        #[derive(PartialEq)]
        enum Stage {
            Weapon,
            Level,
            Modify,
        }
        struct FailWorld {
            fail: Stage,
            level_queries: u32,
            modify_calls: u32,
        }
        impl ArmorWorld for FailWorld {
            type Error = &'static str;
            type Weapon = ();
            type ServerLevel = ();
            fn weapon(&mut self) -> Result<Option<()>, &'static str> {
                if self.fail == Stage::Weapon {
                    Err("weapon")
                } else {
                    Ok(Some(()))
                }
            }
            fn server_level(&mut self) -> Result<Option<()>, &'static str> {
                self.level_queries += 1;
                if self.fail == Stage::Level {
                    Err("level")
                } else {
                    Ok(Some(()))
                }
            }
            fn modify_armor_effectiveness(
                &mut self,
                (): (),
                (): (),
                _effectiveness: f32,
            ) -> Result<f32, &'static str> {
                self.modify_calls += 1;
                Err("modify")
            }
        }
        let mut w = FailWorld { fail: Stage::Weapon, level_queries: 0, modify_calls: 0 };
        assert_eq!(after_armor(&mut w, 10.0, 20.0, 8.0), Err("weapon"));
        assert_eq!((w.level_queries, w.modify_calls), (0, 0));
        let mut w = FailWorld { fail: Stage::Level, level_queries: 0, modify_calls: 0 };
        assert_eq!(after_armor(&mut w, 10.0, 20.0, 8.0), Err("level"));
        assert_eq!((w.level_queries, w.modify_calls), (1, 0));
        let mut w = FailWorld { fail: Stage::Modify, level_queries: 0, modify_calls: 0 };
        assert_eq!(after_armor(&mut w, 10.0, 20.0, 8.0), Err("modify"));
        assert_eq!((w.level_queries, w.modify_calls), (1, 1));
    }

    #[test]
    fn modifier_signed_zero_bounds_and_seen_effectiveness() {
        let mut w = World {
            weapon: Some(()),
            level: Some(()),
            ..Default::default()
        };
        // Armor at the 30 cap against a small hit: protection
        // clamps to 20, so the modifier sees the 0.8 ceiling; a
        // huge hit punches through to the 30 * 0.2 = 6 floor and
        // the modifier sees 6 / 25, never a value outside 0..=0.8.
        assert!(after_armor(&mut w, 1.0, 30.0, 0.0).unwrap() > 0.0);
        assert_eq!(w.seen_effectiveness, 0.8);
        assert!(after_armor(&mut w, 1000.0, 30.0, 0.0).unwrap() > 0.0);
        assert_eq!(w.seen_effectiveness, 6.0 / 25.0);
        // A -0.0 modifier result stays -0 effectiveness under
        // vanilla Mth.clamp (see clamp_is_vanilla_mth_form), so
        // the factor 1 - (-0) is exactly 1 and full damage passes
        // through; a subnormal one rounds the factor to exactly
        // 1, and exactly 1.0 negates to +0, never -0.
        w.modified = Some(-0.0);
        assert_eq!(after_armor(&mut w, 10.0, 20.0, 8.0).unwrap(), 10.0);
        w.modified = Some(f32::from_bits(1));
        assert_eq!(after_armor(&mut w, 10.0, 20.0, 8.0).unwrap(), 10.0);
        w.modified = Some(1.0);
        assert_eq!(
            after_armor(&mut w, 10.0, 20.0, 8.0).unwrap().to_bits(),
            0.0f32.to_bits()
        );
    }

    #[test]
    fn extreme_finite_damage_stays_finite_and_bounded() {
        let mut w = World::default();
        // No armor/protection: even f32::MAX passes through exact.
        assert_eq!(after_armor(&mut w, f32::MAX, 0.0, 0.0).unwrap(), f32::MAX);
        assert_eq!(after_magic(f32::MAX, 0.0), f32::MAX);
        // Max armor/toughness against f32::MAX punches through to
        // the 6-point floor: finite, strictly reduced, no overflow
        // to infinity from the punch-through subtraction.
        let reduced = after_armor(&mut w, f32::MAX, 30.0, 20.0).unwrap();
        assert_eq!(reduced, f32::MAX * (1.0 - 6.0 / 25.0));
        assert!(reduced.is_finite() && reduced > 0.0 && reduced < f32::MAX);
        let magic = after_magic(f32::MAX, 20.0);
        assert!(magic.is_finite() && magic > 0.0 && magic < f32::MAX);
        // Smallest subnormal hit: preserved with no armor, and
        // reduced to +0 (not -0, not NaN) under armor/protection.
        let tiny = f32::from_bits(1);
        assert_eq!(after_armor(&mut w, tiny, 0.0, 0.0).unwrap().to_bits(), 1);
        assert_eq!(
            after_armor(&mut w, tiny, 20.0, 8.0).unwrap().to_bits(),
            0.0f32.to_bits()
        );
        assert_eq!(after_magic(tiny, 20.0).to_bits(), 0.0f32.to_bits());
    }

    #[test]
    fn breach_subtracts_percentage_points() {
        // Breach (Bedrock 1.21+, mace) is additive, not
        // multiplicative: the modifier subtracts 0.15 per level
        // from armor effectiveness (15 percentage points), it
        // does not scale effectiveness by `1 - 0.15 * level`.
        // Full diamond effectiveness 0.7 under Breach IV becomes
        // 0.7 - 0.6 = 0.1, so a 10 hit lands 9.0 instead of 3
        // (the multiplicative reading would give 0.28 and 7.2);
        // Breach I gives 0.55, so the hit lands 4.5. The plain
        // adapter reaches this same subtraction by decoding its
        // `1 - 0.15 * level` factor; only the production callers
        // supplying that factor from the attacker's mace are
        // still missing (they take the neutral 1.0 default).
        struct BreachWorld(f32);
        impl ArmorWorld for BreachWorld {
            type Error = Infallible;
            type Weapon = ();
            type ServerLevel = ();
            fn weapon(&mut self) -> Result<Option<()>, Infallible> {
                Ok(Some(()))
            }
            fn server_level(&mut self) -> Result<Option<()>, Infallible> {
                Ok(Some(()))
            }
            fn modify_armor_effectiveness(
                &mut self,
                (): (),
                (): (),
                effectiveness: f32,
            ) -> Result<f32, Infallible> {
                Ok(effectiveness - 0.15 * self.0)
            }
        }
        let reduced = after_armor(&mut BreachWorld(4.0), 10.0, 20.0, 8.0).unwrap();
        assert!((reduced - 9.0).abs() < 1e-5, "{reduced}");
        let reduced = after_armor(&mut BreachWorld(1.0), 10.0, 20.0, 8.0).unwrap();
        assert!((reduced - 4.5).abs() < 1e-5, "{reduced}");
        // Effectiveness below the Breach delta floors at zero
        // through the Horizon 0..=1 re-clamp, never negative:
        // armor 7 against 10 gives effectiveness 0.08, and
        // Breach IV takes the whole hit through.
        let reduced = after_armor(&mut BreachWorld(4.0), 10.0, 7.0, 0.0).unwrap();
        assert_eq!(reduced, 10.0);
    }

    #[test]
    fn trait_defaults_are_the_no_weapon_path() {
        // The documented defaults had no coverage: every other
        // world in this module overrides all three methods, so
        // dropping a default would break downstream environmental
        // worlds (fall, fire, drowning) without failing a test
        // here. A bare world -- associated types only -- is
        // Horizon's no-weapon path: unmodified effectiveness.
        struct BareWorld;
        impl ArmorWorld for BareWorld {
            type Error = Infallible;
            type Weapon = ();
            type ServerLevel = ();
        }
        assert_eq!(after_armor(&mut BareWorld, 10.0, 20.0, 8.0).unwrap(), 3.0);
        assert_eq!(after_armor(&mut BareWorld, 10.0, 0.0, 0.0).unwrap(), 10.0);

        // Overriding only the weapon/level queries opts into the
        // chain, and the default modifier is the identity (no
        // armor-effectiveness component), not a panic stub.
        struct WeaponOnlyWorld;
        impl ArmorWorld for WeaponOnlyWorld {
            type Error = Infallible;
            type Weapon = ();
            type ServerLevel = ();
            fn weapon(&mut self) -> Result<Option<()>, Infallible> {
                Ok(Some(()))
            }
            fn server_level(&mut self) -> Result<Option<()>, Infallible> {
                Ok(Some(()))
            }
        }
        assert_eq!(
            after_armor(&mut WeaponOnlyWorld, 10.0, 20.0, 8.0).unwrap(),
            3.0
        );
    }

    #[test]
    fn world_forwards_through_mut_ref_and_box() {
        // A caller holding the world behind a `&mut` field or a
        // `Box` hands `&mut` that handle to `after_armor` directly;
        // delegation must preserve the result, the modifier call,
        // and the no-weapon short-circuit on the inner world.
        let mut inner = World {
            weapon: Some(()),
            level: Some(()),
            modified: Some(0.0),
            ..Default::default()
        };
        let mut held: &mut World = &mut inner;
        assert_eq!(after_armor(&mut held, 10.0, 20.0, 8.0).unwrap(), 10.0);
        assert_eq!(held.modify_calls, 1);
        assert_eq!(held.seen_effectiveness, 0.7);

        let mut boxed = Box::new(World::default());
        assert_eq!(after_armor(&mut boxed, 10.0, 20.0, 8.0).unwrap(), 3.0);
        // No weapon inside the box: the level is never queried.
        assert_eq!(boxed.level_queries, 0);
        assert_eq!(boxed.modify_calls, 0);
    }

    #[test]
    fn weapon_handle_is_consumed_without_server_level() {
        // The consumption contract above had no coverage: every
        // other world here yields `()` handles, whose drop is
        // invisible, so a caller could read the old doc ("moves
        // each handle exactly once into the modifier") and hand
        // over its only owned weapon handle expecting it back.
        // It is dropped on the no-level and level-error paths,
        // and both handles are consumed by the modifier call.
        use std::cell::Cell;
        use std::rc::Rc;

        struct DropHandle(Rc<Cell<u32>>);
        impl Drop for DropHandle {
            fn drop(&mut self) {
                self.0.set(self.0.get() + 1);
            }
        }
        struct HandleWorld {
            drops: Rc<Cell<u32>>,
            level: Option<Result<(), &'static str>>,
            modify_calls: u32,
        }
        impl ArmorWorld for HandleWorld {
            type Error = &'static str;
            type Weapon = DropHandle;
            type ServerLevel = DropHandle;
            fn weapon(&mut self) -> Result<Option<DropHandle>, &'static str> {
                Ok(Some(DropHandle(Rc::clone(&self.drops))))
            }
            fn server_level(&mut self) -> Result<Option<DropHandle>, &'static str> {
                match self.level {
                    None => Ok(None),
                    Some(Ok(())) => Ok(Some(DropHandle(Rc::clone(&self.drops)))),
                    Some(Err(e)) => Err(e),
                }
            }
            fn modify_armor_effectiveness(
                &mut self,
                _level: DropHandle,
                _weapon: DropHandle,
                effectiveness: f32,
            ) -> Result<f32, &'static str> {
                self.modify_calls += 1;
                Ok(effectiveness)
            }
        }

        // No server level: modifier untouched, weapon still dropped.
        let drops = Rc::new(Cell::new(0));
        let mut w = HandleWorld { drops: Rc::clone(&drops), level: None, modify_calls: 0 };
        assert_eq!(after_armor(&mut w, 10.0, 20.0, 8.0), Ok(3.0));
        assert_eq!(w.modify_calls, 0);
        assert_eq!(drops.get(), 1);

        // Level error: error propagates, weapon still dropped.
        let drops = Rc::new(Cell::new(0));
        let mut w = HandleWorld {
            drops: Rc::clone(&drops),
            level: Some(Err("level")),
            modify_calls: 0,
        };
        assert_eq!(after_armor(&mut w, 10.0, 20.0, 8.0), Err("level"));
        assert_eq!(w.modify_calls, 0);
        assert_eq!(drops.get(), 1);

        // Both present: the modifier consumes both handles.
        let drops = Rc::new(Cell::new(0));
        let mut w = HandleWorld {
            drops: Rc::clone(&drops),
            level: Some(Ok(())),
            modify_calls: 0,
        };
        assert_eq!(after_armor(&mut w, 10.0, 20.0, 8.0), Ok(3.0));
        assert_eq!(w.modify_calls, 1);
        assert_eq!(drops.get(), 2);
    }

    #[test]
    fn boxed_dyn_world_forwards_the_modifier() {
        // With every associated type bound, `ArmorWorld` is object
        // safe, and the `Box<W: ?Sized>` forwarding impl is what
        // lets a caller store a runtime-chosen world as
        // `Box<dyn ArmorWorld<..>>` and hand `&mut` it to
        // `after_armor`. The concrete-Box test above never runs
        // the modifier through the box; here a zeroing modifier
        // proves weapon, level, and modifier all forward via dyn.
        let mut boxed: Box<dyn ArmorWorld<Error = Infallible, Weapon = (), ServerLevel = ()>> =
            Box::new(World {
                weapon: Some(()),
                level: Some(()),
                modified: Some(0.0),
                ..Default::default()
            });
        assert_eq!(after_armor(&mut boxed, 10.0, 20.0, 8.0).unwrap(), 10.0);

        // No weapon behind the dyn box: unmodified effectiveness.
        let mut boxed: Box<dyn ArmorWorld<Error = Infallible, Weapon = (), ServerLevel = ()>> =
            Box::new(World::default());
        assert_eq!(after_armor(&mut boxed, 10.0, 20.0, 8.0).unwrap(), 3.0);
    }

    #[test]
    fn dyn_world_reference_passes_directly() {
        // Regression: `after_armor`'s implicit `Sized` bound
        // rejected a plain `&mut dyn ArmorWorld<..>` -- the
        // runtime-chosen world shape the forwarding impls exist
        // for -- forcing a double reference or a box. The direct
        // reference must dispatch weapon, level, and modifier
        // exactly like the boxed form above.
        let mut inner = World {
            weapon: Some(()),
            level: Some(()),
            modified: Some(0.0),
            ..Default::default()
        };
        let world: &mut dyn ArmorWorld<Error = Infallible, Weapon = (), ServerLevel = ()> =
            &mut inner;
        assert_eq!(after_armor(world, 10.0, 20.0, 8.0).unwrap(), 10.0);
        assert_eq!(inner.modify_calls, 1);
        assert_eq!(inner.seen_effectiveness, 0.7);

        // No weapon behind the dyn reference: unmodified
        // effectiveness, and the level is never queried.
        let mut inner = World::default();
        let world: &mut dyn ArmorWorld<Error = Infallible, Weapon = (), ServerLevel = ()> =
            &mut inner;
        assert_eq!(after_armor(world, 10.0, 20.0, 8.0).unwrap(), 3.0);
        assert_eq!(inner.level_queries, 0);
        assert_eq!(inner.modify_calls, 0);
    }

    #[test]
    fn zero_armor_skips_arithmetic_not_modifier_chain() {
        // Regression for the zero-armor fast path: skipping the
        // punch-through division must not skip the Horizon
        // weapon/level/modifier chain, and the modifier must
        // still see exactly +0 effectiveness (never -0) and be
        // able to raise it from there. Toughness is irrelevant
        // at zero armor, corrupt values included.
        let mut w = World {
            weapon: Some(()),
            level: Some(()),
            modified: Some(0.5),
            ..Default::default()
        };
        for (armor, toughness) in
            [(0.0, 0.0), (0.0, f32::INFINITY), (-5.0, f32::NAN), (f32::NAN, 20.0)]
        {
            assert_eq!(after_armor(&mut w, 10.0, armor, toughness).unwrap(), 5.0);
            assert_eq!(w.seen_effectiveness.to_bits(), 0.0f32.to_bits());
        }
        assert_eq!(w.level_queries, 4);
        assert_eq!(w.modify_calls, 4);

        // No weapon at zero armor: full damage, level unqueried,
        // exactly as the un-shortcut formula produced.
        let mut w = World::default();
        assert_eq!(after_armor(&mut w, 10.0, 0.0, 20.0).unwrap(), 10.0);
        assert_eq!(w.level_queries, 0);

        // The matching zero-protection path in after_magic
        // returns the contained hit bit-for-bit, extremes
        // included, for every protection that reads as 0.
        for protection in [0.0, -0.0, -5.0, f32::NAN, f32::NEG_INFINITY] {
            assert_eq!(after_magic(f32::MAX, protection), f32::MAX);
            assert_eq!(after_magic(f32::from_bits(1), protection).to_bits(), 1);
            assert_eq!(after_magic(10.0, protection), 10.0);
        }
    }

    #[test]
    fn zero_effectiveness_returns_contained_damage_bit_for_bit() {
        // Regression for the zero-effectiveness fast path: it
        // must return the contained hit bit-for-bit (the skipped
        // `damage * (1.0 - 0.0)` is exactly `damage`), for the
        // unarmored no-weapon hit and for a modifier returning
        // either signed zero against real armor, extremes
        // included. A nonzero modifier still takes the clamp
        // path, and the chain still runs before the shortcut.
        let mut w = World::default();
        for damage in [f32::from_bits(1), 10.0, f32::MAX] {
            assert_eq!(
                after_armor(&mut w, damage, 0.0, 20.0).unwrap().to_bits(),
                damage.to_bits()
            );
        }
        assert_eq!(w.level_queries, 0);

        let mut w = World {
            weapon: Some(()),
            level: Some(()),
            ..Default::default()
        };
        for modified in [0.0, -0.0] {
            w.modified = Some(modified);
            for damage in [f32::from_bits(1), 10.0, f32::MAX] {
                assert_eq!(
                    after_armor(&mut w, damage, 20.0, 8.0).unwrap().to_bits(),
                    damage.to_bits(),
                    "{modified} {damage}"
                );
            }
        }
        assert_eq!(w.modify_calls, 6);
        // Contained damage stays +0 through the shortcut, never
        // the -0 the raw input carried.
        w.modified = Some(-0.0);
        assert_eq!(
            after_armor(&mut w, -0.0, 20.0, 8.0).unwrap().to_bits(),
            0.0f32.to_bits()
        );
        // A negative nonzero modifier is not the shortcut: it
        // still clamps to 0 effectiveness and passes full damage.
        w.modified = Some(-0.5);
        assert_eq!(after_armor(&mut w, 10.0, 20.0, 8.0).unwrap(), 10.0);
    }

    #[test]
    fn unmodified_effectiveness_skips_clamp_bit_for_bit() {
        // Regression for skipping Horizon's unconditional
        // `clamp(effectiveness, 0, 1)` on the unmodified path:
        // protection clamps to `0..=20`, so unmodified
        // effectiveness lies in `0..=0.8` and the clamp is the
        // identity there. Pin the ceiling itself -- armor at
        // the 30 cap against a small hit gives protection 20
        // and effectiveness exactly 0.8 -- so raising the
        // protection ceiling past 25 (which would break the
        // proof) fails here, and pin the whole grid bit-for-bit
        // against the clamped formula the skip replaces.
        let mut w = World::default();
        assert_eq!(
            after_armor(&mut w, 1.0, 30.0, 0.0).unwrap().to_bits(),
            (1.0f32 * (1.0 - 0.8)).to_bits()
        );
        for damage in [f32::from_bits(1), 0.5, 1.0, 7.3, 20.0, 100.0, 1.0e6, f32::MAX] {
            for armor in [0.0, f32::from_bits(1), 1.0, 7.0, 20.0, 30.0, f32::INFINITY] {
                for toughness in [0.0, 2.0, 8.0, 20.0, f32::NAN] {
                    let bounded_armor = bounded(armor, 30.0);
                    let effectiveness = if bounded_armor == 0.0 {
                        0.0
                    } else {
                        let divisor = 2.0 + bounded(toughness, 20.0) / 4.0;
                        clamp(
                            bounded_armor - sane_damage(damage) / divisor,
                            bounded_armor * 0.2,
                            20.0,
                        ) / 25.0
                    };
                    assert!((0.0..=0.8).contains(&effectiveness), "{effectiveness}");
                    assert!(!effectiveness.is_sign_negative(), "{effectiveness}");
                    let expected = if effectiveness == 0.0 {
                        sane_damage(damage)
                    } else {
                        sane_damage(damage) * (1.0 - clamp(effectiveness, 0.0, 1.0))
                    };
                    assert_eq!(
                        after_armor(&mut w, damage, armor, toughness)
                            .unwrap()
                            .to_bits(),
                        expected.to_bits(),
                        "{damage} {armor} {toughness}"
                    );
                }
            }
        }
        // The fall-through paths take the same skip: a weapon
        // with no server level, and a NaN modifier, both land
        // the ceiling hit exactly as the no-weapon path does,
        // while a real modifier result still re-clamps.
        let mut w = World { weapon: Some(()), ..Default::default() };
        assert_eq!(
            after_armor(&mut w, 1.0, 30.0, 0.0).unwrap().to_bits(),
            (1.0f32 * (1.0 - 0.8)).to_bits()
        );
        assert_eq!(w.modify_calls, 0);
        let mut w = World {
            weapon: Some(()),
            level: Some(()),
            modified: Some(f32::NAN),
            ..Default::default()
        };
        assert_eq!(
            after_armor(&mut w, 1.0, 30.0, 0.0).unwrap().to_bits(),
            (1.0f32 * (1.0 - 0.8)).to_bits()
        );
        assert_eq!(w.seen_effectiveness, 0.8);
        w.modified = Some(2.0);
        assert_eq!(after_armor(&mut w, 1.0, 30.0, 0.0).unwrap(), 0.0);
        w.modified = Some(-0.5);
        assert_eq!(after_armor(&mut w, 1.0, 30.0, 0.0).unwrap(), 1.0);
    }

    #[test]
    fn output_invariants_over_grid() {
        // Every in-range combination: finite, never negative (not
        // even -0), never amplified past the incoming hit, and
        // monotone -- more armor/toughness/protection never raises
        // the output, a bigger hit never lowers it.
        let damages = [f32::from_bits(1), 0.5, 1.0, 7.3, 20.0, 100.0, 1.0e6, f32::MAX];
        let armors = [0.0, 1.0, 7.0, 20.0, 30.0];
        let toughnesses = [0.0, 2.0, 8.0, 20.0];
        let mut w = World::default();
        for &toughness in &toughnesses {
            for &armor in &armors {
                let mut prev_damage_out = 0.0;
                for &damage in &damages {
                    let out = after_armor(&mut w, damage, armor, toughness).unwrap();
                    assert!(out.is_finite() && !out.is_sign_negative(), "{out}");
                    assert!(out <= damage, "{out} > {damage}");
                    assert!(out >= prev_damage_out, "{out} < {prev_damage_out}");
                    prev_damage_out = out;
                }
            }
        }
        for &damage in &damages {
            let mut prev_armor_out = f32::INFINITY;
            for &armor in &armors {
                let mut prev_tough_out = f32::INFINITY;
                for &toughness in &toughnesses {
                    let out = after_armor(&mut w, damage, armor, toughness).unwrap();
                    assert!(out <= prev_tough_out, "{out} > {prev_tough_out}");
                    prev_tough_out = out;
                }
                let out = after_armor(&mut w, damage, armor, 0.0).unwrap();
                assert!(out <= prev_armor_out, "{out} > {prev_armor_out}");
                prev_armor_out = out;
            }
            let mut prev_protection_out = f32::INFINITY;
            for protection in [0.0, 1.0, 5.0, 12.5, 20.0] {
                let out = after_magic(damage, protection);
                assert!(out.is_finite() && !out.is_sign_negative(), "{out}");
                assert!(out <= damage && out <= prev_protection_out, "{out}");
                prev_protection_out = out;
            }
        }
    }
}
