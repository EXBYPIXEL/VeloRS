//! Living damage-source bypass, armor and resistance/protection dispatch.
//!
//! Production entry is [`plain_after_reduction`] only: the player path
//! (`gameplay::damage_after_armor`, reached from `server.rs`
//! damage_player and `inventory::Inventory::damage_after_armor`) and
//! the mob path (`entities` damage) call it directly, and
//! `horizon_adapter::damage_after_reduction` is a facade over it. The
//! [`DamageReductionWorld`] trait chain ([`after_armor`]/[`after_magic`])
//! runs in production only through that plain adapter;
//! `server_player_damage` also implements the trait, but no `src/`
//! caller drives its full trait chain (production uses its
//! `bedrock_apply_player_damage` plain function), so that impl is
//! library surface, not a second live reduction owner. No
//! production caller supplies a non-neutral Breach factor yet
//! (both plain callers take the `1.0` default), so Breach is
//! implemented here but not live-wired from the attacker's mace.
use crate::{
    combat_rules::{self, ArmorWorld},
    living_damage::{MagicAbsorb, STAT_LIMIT, positive, stat_amount},
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bypass {
    Armor,
    Effects,
    Resistance,
    Enchantments,
}
pub trait DamageReductionWorld: ArmorWorld {
    fn bypasses(&mut self, kind: Bypass) -> Result<bool, Self::Error>;
    fn hurt_armor(&mut self, damage: f32) -> Result<(), Self::Error>;
    fn armor_value(&mut self) -> Result<i32, Self::Error>;
    fn toughness_attribute(&mut self) -> Result<f64, Self::Error>;
    fn has_resistance(&mut self) -> Result<bool, Self::Error>;
    fn resistance_amplifier(&mut self) -> Result<i32, Self::Error>;
    fn victim_is_server_player(&self) -> bool;
    fn award_resisted(&mut self, amount: i32) -> Result<(), Self::Error>;
    fn attacker_is_server_player(&mut self) -> Result<bool, Self::Error>;
    /// Performs the second native attacker lookup before awarding its stat.
    fn award_dealt_resisted(&mut self, amount: i32) -> Result<(), Self::Error>;
    fn damage_protection(&mut self, level: Self::ServerLevel) -> Result<f32, Self::Error>;
}
/// `getArmorValue`: floor of the armor attribute, whose registered
/// bound is `0..=30`; corrupt values clamp to that bound (NaN as 0)
/// instead of saturating the cast to `i32::MAX`/`MIN`.
pub fn armor_from_attribute(value: f64) -> i32 {
    if value.is_nan() {
        0
    } else {
        value.floor().clamp(0.0, 30.0) as i32
    }
}

/// Corrupt-hit guard shared by both dispatch steps, matching
/// `combat_rules`' sane-damage rule: a non-finite or non-positive hit
/// is no damage, so bypass arms and armor wear never see it raw.
fn sane_damage(damage: f32) -> f32 {
    if damage.is_finite() && damage > 0.0 {
        damage
    } else {
        0.0
    }
}
pub fn after_armor<W: DamageReductionWorld>(world: &mut W, damage: f32) -> Result<f32, W::Error> {
    let damage = sane_damage(damage);
    if world.bypasses(Bypass::Armor)? {
        return Ok(damage);
    }
    world.hurt_armor(damage)?;
    let armor = world.armor_value()? as f32;
    let toughness = world.toughness_attribute()? as f32;
    combat_rules::after_armor(world, damage, armor, toughness)
}
/// `getDamageAfterMagicAbsorb`: Resistance, then protection enchantments.
pub fn after_magic<W: DamageReductionWorld>(
    world: &mut W,
    damage: f32,
) -> Result<MagicAbsorb, W::Error> {
    let mut damage = sane_damage(damage);
    if world.bypasses(Bypass::Effects)? {
        return Ok(MagicAbsorb {
            damage,
            mob_effects: 0.0,
            resisted: false,
            after_effects: damage,
            protection: None,
        });
    }
    let mut mob_effects = 0.0;
    let mut resisted_step = false;
    if world.has_resistance()? && !world.bypasses(Bypass::Resistance)? {
        resisted_step = true;
        // Valid amplifiers (-1..=4) keep Horizon's exact arithmetic;
        // saturating math plus the remainder clamp stop a corrupt
        // amplifier from wrapping (near `i32::MAX`) or going negative
        // enough (below -1) to amplify the hit instead of reducing it.
        let reduction = world
            .resistance_amplifier()?
            .saturating_add(1)
            .saturating_mul(5);
        let remainder = 25i32.saturating_sub(reduction).clamp(0, 25);
        let original = damage;
        // Horizon's `(damage * remainder) / 25` overflows to
        // infinity for a finite hit above `f32::MAX / remainder`
        // (e.g. Resistance I on a near-MAX hit), leaving
        // `resisted = original - inf = -inf` and an infinite (or,
        // through the plain adapter's finite guard, zero) result
        // instead of the reduced hit. Scale first only in that
        // overflow range so every ordinary hit keeps Horizon's
        // exact arithmetic bit-for-bit. Remainder 25 (amplifier
        // at or below -1, clamped to no reduction) is the
        // identity there instead: even the scaled
        // `(MAX / 25) * 25` rounds up past `f32::MAX` to
        // infinity, so a no-reduction near-MAX hit returned
        // infinite damage and `-inf` mob effects.
        damage = positive(if remainder >= 25 && damage > f32::MAX / 25.0 {
            damage
        } else if remainder > 0 && damage > f32::MAX / remainder as f32 {
            (damage / 25.0) * remainder as f32
        } else {
            (damage * remainder as f32) / 25.0
        });
        let resisted = original - damage;
        mob_effects = resisted;
        if resisted > 0.0 && resisted < STAT_LIMIT {
            if world.victim_is_server_player() {
                world.award_resisted(stat_amount(resisted))?;
            } else if world.attacker_is_server_player()? {
                world.award_dealt_resisted(stat_amount(resisted))?;
            }
        }
    }
    let after_effects = damage;
    if damage <= 0.0 {
        return Ok(MagicAbsorb {
            damage: 0.0,
            mob_effects,
            resisted: resisted_step,
            after_effects,
            protection: None,
        });
    }
    if world.bypasses(Bypass::Enchantments)? {
        return Ok(MagicAbsorb {
            damage,
            mob_effects,
            resisted: resisted_step,
            after_effects,
            protection: None,
        });
    }
    let protection = if let Some(level) = world.server_level()? {
        world.damage_protection(level)?
    } else {
        0.0
    };
    // Same bound `combat_rules::after_magic` applies, applied here so
    // the reported total is never NaN/negative/over-cap for the
    // container redo path that reads `MagicAbsorb::protection`.
    // `<= 0.0`, not `< 0.0`: a `-0.0` total is not `< 0.0`, so it
    // used to leak through `min(20.0)` as `Some(-0.0)` -- a
    // negative-signed reported total whose sign `signum`, a
    // reciprocal, or `to_bits` observes, where `combat_rules`'
    // bound reads signed zero as `+0.0` and a `+0.0` total here
    // reports `Some(0.0)`.
    let protection = if protection.is_nan() || protection <= 0.0 {
        0.0
    } else {
        protection.min(20.0)
    };
    if protection > 0.0 {
        damage = combat_rules::after_magic(damage, protection);
    }
    Ok(MagicAbsorb {
        damage,
        mob_effects,
        resisted: resisted_step,
        after_effects,
        protection: Some(protection),
    })
}

// ---------------------------------------------------------------------------
// Bedrock harmonization: the single plain-data owner for the copied
// Horizon chain above. Bedrock callers hold armor points, toughness,
// an EPF total, a Resistance level and damage-source bypass flags --
// not Horizon entity/level objects -- so this adapter supplies those
// values through the copied traits and runs `after_armor` then
// `after_magic` unmodified. Armor durability and resisted-damage
// stats stay with the Bedrock inventory/server owners (the callbacks
// are inert here); every production reduction (player via
// `gameplay::damage_after_armor`, mob via `entities`) and the
// `horizon_adapter` facade delegate to `plain_after_reduction`, so no
// local armor/Resistance/EPF formula or second adapter remains.
// ---------------------------------------------------------------------------

/// Bedrock plain-data inputs for the Horizon reduction chain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlainDamageInputs {
    /// Bedrock armor points (clamped to `0..=20` at the owner).
    pub armor_points: i32,
    /// Armor toughness total (clamped to `0..=20`, the Horizon
    /// attribute bound; a full Bedrock set reaches 12).
    pub toughness: f64,
    /// Enchantment protection factor total (clamped to `0..=20`).
    pub epf: f32,
    /// Resistance effect level (0 = none); Horizon takes the
    /// amplifier, i.e. level - 1.
    pub resistance_level: i32,
    /// Breach encoding from the attacker's weapon:
    /// `1 - 0.15 * level`; 1.0 = no modification. Vanilla Breach
    /// does not multiply effectiveness by this value: it subtracts
    /// `0.15 * level` (15 percentage points per level) from the
    /// armor effectiveness, floored at 0, so the plain world below
    /// decodes it back to that subtraction.
    pub armor_effectiveness_factor: f32,
    pub bypass_armor: bool,
    pub bypass_effects: bool,
    pub bypass_resistance: bool,
    pub bypass_enchantments: bool,
}

impl Default for PlainDamageInputs {
    fn default() -> Self {
        Self {
            armor_points: 0,
            toughness: 0.0,
            epf: 0.0,
            resistance_level: 0,
            armor_effectiveness_factor: 1.0,
            bypass_armor: false,
            bypass_effects: false,
            bypass_resistance: false,
            bypass_enchantments: false,
        }
    }
}

struct PlainDamageWorld {
    inputs: PlainDamageInputs,
}

impl ArmorWorld for PlainDamageWorld {
    type Error = std::convert::Infallible;
    type Weapon = ();
    type ServerLevel = ();
    fn weapon(&mut self) -> Result<Option<()>, Self::Error> {
        // Only consulted to decide whether to modify effectiveness;
        // present exactly when a factor was supplied.
        Ok((self.inputs.armor_effectiveness_factor != 1.0).then_some(()))
    }
    fn server_level(&mut self) -> Result<Option<()>, Self::Error> {
        Ok(Some(()))
    }
    fn modify_armor_effectiveness(
        &mut self,
        _level: (),
        _weapon: (),
        effectiveness: f32,
    ) -> Result<f32, Self::Error> {
        // Vanilla Breach subtracts percentage points, it does not
        // scale: effectiveness 0.7 under Breach III is 0.25, not
        // 0.7 * 0.55. `combat_rules` re-clamps the result to
        // `0..=1`, which is vanilla's floor at zero effectiveness.
        Ok(effectiveness - (1.0 - self.inputs.armor_effectiveness_factor))
    }
}

impl DamageReductionWorld for PlainDamageWorld {
    fn bypasses(&mut self, kind: Bypass) -> Result<bool, Self::Error> {
        Ok(match kind {
            Bypass::Armor => self.inputs.bypass_armor,
            Bypass::Effects => self.inputs.bypass_effects,
            Bypass::Resistance => self.inputs.bypass_resistance,
            Bypass::Enchantments => self.inputs.bypass_enchantments,
        })
    }
    fn hurt_armor(&mut self, _damage: f32) -> Result<(), Self::Error> {
        // Armor durability loss stays with the inventory owner.
        Ok(())
    }
    fn armor_value(&mut self) -> Result<i32, Self::Error> {
        Ok(self.inputs.armor_points)
    }
    fn toughness_attribute(&mut self) -> Result<f64, Self::Error> {
        Ok(self.inputs.toughness)
    }
    fn has_resistance(&mut self) -> Result<bool, Self::Error> {
        Ok(self.inputs.resistance_level > 0)
    }
    fn resistance_amplifier(&mut self) -> Result<i32, Self::Error> {
        Ok(self.inputs.resistance_level - 1)
    }
    fn victim_is_server_player(&self) -> bool {
        false
    }
    fn award_resisted(&mut self, _amount: i32) -> Result<(), Self::Error> {
        Ok(())
    }
    fn attacker_is_server_player(&mut self) -> Result<bool, Self::Error> {
        Ok(false)
    }
    fn award_dealt_resisted(&mut self, _amount: i32) -> Result<(), Self::Error> {
        Ok(())
    }
    fn damage_protection(&mut self, _level: ()) -> Result<f32, Self::Error> {
        Ok(self.inputs.epf)
    }
}

/// Full reduction chain (armor+toughness, then Resistance, then
/// protection EPF) for Bedrock plain data, computed by the copied
/// Horizon `after_armor` + `after_magic` above.
///
/// Corrupt inputs sanitize here, at the single owner, before the
/// Horizon call, identical for every valid hit: a non-finite or
/// non-positive `amount` reads as no damage, a finite amount
/// outside Horizon's `f32` range (above `f32::MAX`, or below the
/// smallest normal `f32`, where the cast underflows toward zero)
/// runs the chain on an in-range representative and applies the
/// chain's reduction ratio to the real amount, so even an
/// unreduced hit keeps its magnitude instead of capping at
/// `f32::MAX` or vanishing to zero, armor points clamp to
/// the Bedrock `0..=20` here at the owner (Horizon's protection
/// clamp alone would let >20 points raise the `armor * 0.2`
/// floor, so the player/mob callers used to duplicate this clamp
/// while the adapter facade did not), toughness clamps to the
/// Horizon attribute bound `0..=20` with NaN/negative as 0 and
/// `+inf` capping at 20 like `combat_rules`' bound (an unbounded
/// finite toughness cast to `f32` infinity and negated armor
/// punch-through entirely, while `+inf` itself read as 0, so a
/// larger toughness gave less protection than `f64::MAX`), EPF clamps to
/// `0..=20` with NaN as 0, Resistance clamps to `0..=5` (5 already
/// negates fully; a wrapping-huge level would wrap Horizon's
/// `(amplifier + 1) * 5`), and the Breach factor encoding clamps
/// to `0..=1` with NaN as the neutral 1.0 before it is decoded
/// to vanilla's percentage-point subtraction. The result
/// finally clamps to `0..=amount`, so no corrupt arm can amplify
/// or go negative. When every step is identity after sanitizing
/// (no armor, armor bypassed, or a Breach subtraction covering
/// the armor's maximum effectiveness, and no Resistance/EPF or
/// those bypassed), the chain is skipped and `amount` returns exact:
/// routing an unreduced hit through the `f32` chain rounded it
/// to `f32` precision, so a hit nothing reduced still came back
/// changed. When only one step is identity, that step alone is
/// skipped and the live step runs on the same `f32`
/// representative it would have received through it.
pub fn plain_after_reduction(amount: f64, mut inputs: PlainDamageInputs) -> f64 {
    if !amount.is_finite() || amount <= 0.0 {
        return 0.0;
    }
    inputs.armor_points = inputs.armor_points.clamp(0, 20);
    inputs.epf = if inputs.epf.is_nan() {
        0.0
    } else {
        inputs.epf.clamp(0.0, 20.0)
    };
    inputs.resistance_level = inputs.resistance_level.clamp(0, 5);
    inputs.armor_effectiveness_factor = if inputs.armor_effectiveness_factor.is_nan() {
        1.0
    } else {
        inputs.armor_effectiveness_factor.clamp(0.0, 1.0)
    };
    // Identity fast path, judged on the sanitized inputs: armor
    // 0 (or bypassed) yields effectiveness 0 even under Breach,
    // and a Breach factor at or below 0.2 subtracts at least
    // 0.8 from any armor's effectiveness (never above 0.8 at
    // the 20-point armor cap), flooring it at 0 in
    // `combat_rules`. Weaker armor needs far less subtraction:
    // its effectiveness never exceeds `armor_points / 25`, so a
    // subtraction clearing that maximum (by an epsilon, so an
    // `f32` boundary rounding in either computation cannot
    // claim identity for a hit the chain would still shave)
    // is identity too -- armor 4 under factor 0.5 blocks
    // nothing, yet only the 0.2 arm recognized it, so the
    // unreduced hit still routed through the `f32` chain and
    // came back rounded. Resistance level 0 / bypassed and
    // EPF 0 / bypassed leave `after_magic` untouched, and the
    // plain world's callbacks are inert, so skipping the chain
    // changes no side effect. Returning `amount` itself keeps
    // an unreduced hit bit-exact instead of `f32`-rounded, and
    // skips the trait dispatch entirely.
    let armor_identity = inputs.bypass_armor
        || inputs.armor_points == 0
        || inputs.armor_effectiveness_factor <= 0.2
        || (1.0 - inputs.armor_effectiveness_factor)
            >= inputs.armor_points as f32 / 25.0 + f32::EPSILON;
    let magic_identity = inputs.bypass_effects
        || ((inputs.resistance_level == 0 || inputs.bypass_resistance)
            && (inputs.epf == 0.0 || inputs.bypass_enchantments));
    if armor_identity && magic_identity {
        return amount;
    }
    // Deferred past the identity return: an unreduced hit needs
    // neither the `f32` representative nor toughness sanitizing,
    // and a magic-only hit never reads toughness (the armor step
    // is skipped), so both run only when a live step uses them.
    if !armor_identity {
        inputs.toughness = if inputs.toughness.is_nan() || inputs.toughness < 0.0 {
            0.0
        } else {
            // `+inf` caps at the bound here, matching `f64::MAX`
            // below it and `combat_rules::bounded` for the direct
            // chain.
            inputs.toughness.min(20.0)
        };
    }
    // Representative for the `f32` chain plus whether the result
    // must be rescaled by ratio: above `f32::MAX` the armor
    // punch-through term is already saturated at the
    // `armor * 0.2` floor, and at `1e-30` it is still negligible
    // against any nonzero armor value, so both representatives
    // yield the same reduction ratio the real amount would.
    let (amount_f32, rescale) = if amount > f64::from(f32::MAX) {
        (f32::MAX, true)
    } else if amount < f64::from(f32::MIN_POSITIVE) {
        (1e-30, true)
    } else {
        (amount as f32, false)
    };
    let mut world = PlainDamageWorld { inputs };
    // Skip a lone identity step instead of dispatching it: the
    // plain world's callbacks are inert, so the identity step
    // returned its input unchanged and had no side effect to
    // lose. The common armored hit with no Resistance/EPF (and
    // the unarmored hit with only Resistance/EPF) now runs one
    // trait chain instead of both. A corrupt live-armor output
    // still lands on the same result the skipped `after_magic`
    // sane guard produced: the finite check and clamp below map
    // NaN/infinite/negative to 0, exactly as `sane_damage` did.
    let after_armor = if armor_identity {
        amount_f32
    } else {
        after_armor(&mut world, amount_f32).unwrap_or(amount_f32)
    };
    let after_magic = if magic_identity {
        after_armor
    } else {
        after_magic(&mut world, after_armor)
            .map(|absorb| absorb.damage)
            .unwrap_or(after_armor)
    };
    let result = if rescale {
        amount * (f64::from(after_magic) / f64::from(amount_f32))
    } else {
        f64::from(after_magic)
    };
    if result.is_finite() {
        result.clamp(0.0, amount)
    } else {
        0.0
    }
}

#[cfg(test)]
mod plain_tests {
    use super::*;

    fn close(actual: f64, expected: f64) {
        assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
    }

    #[test]
    fn plain_chain_runs_armor_resistance_then_epf() {
        // Full diamond/netherite: 10 -> 3 through armor+toughness.
        close(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    armor_points: 20,
                    toughness: 8.0,
                    ..Default::default()
                },
            ),
            3.0,
        );
        // Resistance I takes 20% off before EPF: 10 -> 8 -> 2.88.
        close(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    epf: 16.0,
                    resistance_level: 1,
                    ..Default::default()
                },
            ),
            2.88,
        );
        // Resistance V negates fully; bypasses skip their own step.
        close(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    resistance_level: 5,
                    ..Default::default()
                },
            ),
            0.0,
        );
        close(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    armor_points: 20,
                    toughness: 8.0,
                    bypass_armor: true,
                    ..Default::default()
                },
            ),
            10.0,
        );
    }

    #[test]
    fn plain_bypasses_skip_only_their_own_step() {
        // The mob caller sets bypass_armor/bypass_resistance per
        // cause; each flag must leave the other steps live.
        // Resistance bypassed, EPF still applies: 10 -> 3.6.
        close(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    epf: 16.0,
                    resistance_level: 5,
                    bypass_resistance: true,
                    ..Default::default()
                },
            ),
            3.6,
        );
        // Enchantments bypassed, Resistance still applies: 10 -> 8.
        close(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    epf: 16.0,
                    resistance_level: 1,
                    bypass_enchantments: true,
                    ..Default::default()
                },
            ),
            8.0,
        );
        // Effects bypassed skips Resistance and EPF together.
        close(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    epf: 16.0,
                    resistance_level: 5,
                    bypass_effects: true,
                    ..Default::default()
                },
            ),
            10.0,
        );
    }

    #[test]
    fn plain_breach_subtracts_percentage_points_not_a_scale() {
        let armored = PlainDamageInputs {
            armor_points: 20,
            toughness: 8.0,
            ..Default::default()
        };
        // Vanilla Breach subtracts 15 percentage points of armor
        // effectiveness per level; it does not multiply. Armor
        // effectiveness here is 0.7, so Breach I (encoded 0.85)
        // leaves 0.55 (10 -> 4.5) and Breach III (encoded 0.55)
        // leaves 0.25 (10 -> 7.5), not 0.7 * 0.55 = 0.385 (6.15).
        close(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    armor_effectiveness_factor: 0.85,
                    ..armored
                },
            ),
            4.5,
        );
        close(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    armor_effectiveness_factor: 0.55,
                    ..armored
                },
            ),
            7.5,
        );
        // The subtraction floors at zero effectiveness: weak armor
        // (effectiveness 0.032 against this hit) under Breach I
        // blocks nothing, where scaling would still block some.
        close(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    armor_points: 4,
                    armor_effectiveness_factor: 0.85,
                    ..Default::default()
                },
            ),
            10.0,
        );
        // Factor 0 negates armor entirely; factor past 1 clamps to
        // the unmodified chain instead of amplifying protection.
        close(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    armor_effectiveness_factor: 0.0,
                    ..armored
                },
            ),
            10.0,
        );
        assert_eq!(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    armor_effectiveness_factor: 2.0,
                    ..armored
                },
            ),
            plain_after_reduction(10.0, armored),
        );
    }

    #[test]
    fn plain_unreduced_hit_returns_amount_exactly() {
        // Nothing reduces this hit, but routing it through the
        // `f32` chain rounded it to `f32` precision: an amount
        // with no exact `f32` form came back changed. The
        // identity fast path returns it bit-exact, for the plain
        // no-reduction case, for full bypass with reduction
        // inputs present, and for corrupt inputs that sanitize
        // to neutral (Breach factor 0 with no armor to breach).
        let amount = 10.123456789012345;
        assert_ne!(f64::from(amount as f32), amount);
        assert_eq!(
            plain_after_reduction(amount, PlainDamageInputs::default()),
            amount
        );
        assert_eq!(
            plain_after_reduction(
                amount,
                PlainDamageInputs {
                    armor_points: 20,
                    toughness: 8.0,
                    epf: 16.0,
                    resistance_level: 5,
                    bypass_armor: true,
                    bypass_effects: true,
                    ..Default::default()
                },
            ),
            amount
        );
        assert_eq!(
            plain_after_reduction(
                amount,
                PlainDamageInputs {
                    armor_points: -5,
                    epf: f32::NAN,
                    resistance_level: -3,
                    armor_effectiveness_factor: 0.0,
                    ..Default::default()
                },
            ),
            amount
        );
        // One live step still runs the chain: armor bypassed but
        // Resistance live, and effects bypassed but armor live.
        close(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    armor_points: 20,
                    toughness: 8.0,
                    resistance_level: 1,
                    bypass_armor: true,
                    ..Default::default()
                },
            ),
            8.0,
        );
        close(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    armor_points: 20,
                    toughness: 8.0,
                    resistance_level: 5,
                    bypass_effects: true,
                    ..Default::default()
                },
            ),
            3.0,
        );
    }

    #[test]
    fn plain_breach_factor_zero_unreduced_hit_returns_amount_exactly() {
        // A Breach factor of 0 subtracts the full 1.0 from armor
        // effectiveness, so the armor step is identity even with
        // armor present; the identity fast path only recognized
        // no-armor/bypassed armor, so this unreduced hit still
        // routed through the `f32` chain and came back rounded
        // (7.777777671813965) instead of exact. The amount's `f32`
        // form rounds down, so the final clamp to `amount` cannot
        // mask the rounding. A corrupt negative factor clamps to
        // 0 and is the same identity.
        let amount = 7.777777777;
        assert!(f64::from(amount as f32) < amount);
        for factor in [0.0, -2.0] {
            assert_eq!(
                plain_after_reduction(
                    amount,
                    PlainDamageInputs {
                        armor_points: 20,
                        toughness: 8.0,
                        armor_effectiveness_factor: factor,
                        ..Default::default()
                    },
                ),
                amount
            );
        }
        // A live magic step still runs under factor 0: Resistance
        // I takes its 20% (10 -> 8) with armor negated.
        close(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    armor_points: 20,
                    toughness: 8.0,
                    armor_effectiveness_factor: 0.0,
                    resistance_level: 1,
                    ..Default::default()
                },
            ),
            8.0,
        );
    }

    #[test]
    fn plain_breach_factor_up_to_point_two_unreduced_hit_returns_amount_exactly() {
        // Armor effectiveness never exceeds 0.8 at the 20-point
        // armor cap, and Breach subtracts `1 - factor` from it,
        // so every factor at or below 0.2 floors any armor's
        // effectiveness at 0: the armor step is identity, not
        // only at factor 0. The identity fast path recognized
        // only factor 0, so an unreduced hit under factor 0.1 or
        // 0.2 still routed through the `f32` chain and came back
        // rounded (7.777777671813965) instead of exact. The
        // amount's `f32` form rounds down, so the final clamp to
        // `amount` cannot mask the rounding.
        let amount = 7.777777777;
        assert!(f64::from(amount as f32) < amount);
        for factor in [0.1, 0.2] {
            assert_eq!(
                plain_after_reduction(
                    amount,
                    PlainDamageInputs {
                        armor_points: 20,
                        toughness: 8.0,
                        armor_effectiveness_factor: factor,
                        ..Default::default()
                    },
                ),
                amount
            );
        }
        // Just above the threshold armor is still live against a
        // small hit: factor 0.21 subtracts 0.79 from the 0.795
        // effectiveness of full armor against 0.5 damage,
        // leaving 0.005 (0.5 -> 0.4975).
        close(
            plain_after_reduction(
                0.5,
                PlainDamageInputs {
                    armor_points: 20,
                    toughness: 8.0,
                    armor_effectiveness_factor: 0.21,
                    ..Default::default()
                },
            ),
            0.4975,
        );
        // A live magic step still runs under factor 0.1:
        // Resistance I takes its 20% (10 -> 8) with armor negated.
        close(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    armor_points: 20,
                    toughness: 8.0,
                    armor_effectiveness_factor: 0.1,
                    resistance_level: 1,
                    ..Default::default()
                },
            ),
            8.0,
        );
    }

    #[test]
    fn plain_breach_negating_weak_armor_unreduced_hit_returns_amount_exactly() {
        // Armor effectiveness never exceeds `armor_points / 25`,
        // so a Breach subtraction clearing that maximum negates
        // weak armor at factors far above 0.2: armor 4 (max
        // effectiveness 0.16) under factor 0.5 or 0.83, and
        // armor 10 (max 0.4) under factor 0.59, block nothing.
        // The identity fast path recognized only factor at or
        // below 0.2, so these unreduced hits still routed
        // through the `f32` chain and came back rounded
        // (7.777777671813965) instead of exact. The amount's
        // `f32` form rounds down, so the final clamp to
        // `amount` cannot mask the rounding.
        let amount = 7.777777777;
        assert!(f64::from(amount as f32) < amount);
        for (armor_points, factor) in [(4, 0.5), (4, 0.83), (10, 0.59)] {
            assert_eq!(
                plain_after_reduction(
                    amount,
                    PlainDamageInputs {
                        armor_points,
                        toughness: 8.0,
                        armor_effectiveness_factor: factor,
                        ..Default::default()
                    },
                ),
                amount
            );
        }
        // Just short of negating, armor is still live against a
        // small hit: factor 0.85 subtracts 0.15 from armor 4's
        // 0.155 effectiveness against 0.5 damage at toughness 8,
        // leaving 0.005 (0.5 -> 0.4975).
        close(
            plain_after_reduction(
                0.5,
                PlainDamageInputs {
                    armor_points: 4,
                    toughness: 8.0,
                    armor_effectiveness_factor: 0.85,
                    ..Default::default()
                },
            ),
            0.4975,
        );
        // A live magic step still runs with weak armor negated:
        // Resistance I takes its 20% (10 -> 8).
        close(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    armor_points: 4,
                    toughness: 8.0,
                    armor_effectiveness_factor: 0.5,
                    resistance_level: 1,
                    ..Default::default()
                },
            ),
            8.0,
        );
    }

    #[test]
    fn plain_single_live_step_matches_canonical_step_exactly() {
        // A lone identity step is skipped instead of dispatched;
        // every way of making the other step identity (absent,
        // bypassed, or corrupt inputs sanitizing to neutral)
        // must land bit-exact on the canonical single-step
        // result, for an amount with no exact `f32` form so the
        // live step's rounding is part of the comparison.
        let amount = 10.123456789012345;
        let armor_only = PlainDamageInputs {
            armor_points: 20,
            toughness: 8.0,
            ..Default::default()
        };
        let expected = plain_after_reduction(amount, armor_only);
        for inputs in [
            PlainDamageInputs {
                epf: f32::NAN,
                resistance_level: -3,
                ..armor_only
            },
            PlainDamageInputs {
                epf: 16.0,
                resistance_level: 5,
                bypass_effects: true,
                ..armor_only
            },
            PlainDamageInputs {
                epf: 16.0,
                resistance_level: 5,
                bypass_resistance: true,
                bypass_enchantments: true,
                ..armor_only
            },
        ] {
            assert_eq!(plain_after_reduction(amount, inputs), expected);
        }
        let magic_only = PlainDamageInputs {
            epf: 16.0,
            resistance_level: 1,
            ..Default::default()
        };
        let expected = plain_after_reduction(amount, magic_only);
        for inputs in [
            PlainDamageInputs {
                armor_points: 20,
                toughness: 8.0,
                bypass_armor: true,
                ..magic_only
            },
            PlainDamageInputs {
                armor_points: 20,
                toughness: 8.0,
                armor_effectiveness_factor: 0.0,
                ..magic_only
            },
            PlainDamageInputs {
                armor_points: -5,
                toughness: f64::NAN,
                armor_effectiveness_factor: f32::NAN,
                ..magic_only
            },
        ] {
            assert_eq!(plain_after_reduction(amount, inputs), expected);
        }
    }

    #[test]
    fn plain_deferred_sanitizing_keeps_identity_and_magic_only_exact() {
        // The `f32` representative and toughness sanitizing now
        // run only past the identity return (toughness only when
        // armor is live): unreduced hits outside the `f32` range
        // still return the amount bit-exact, a magic-only hit
        // ignores corrupt toughness exactly like the canonical
        // magic-only inputs, and a live armor step still gets
        // toughness capped at the bound.
        assert_eq!(
            plain_after_reduction(1e39, PlainDamageInputs::default()),
            1e39
        );
        assert_eq!(
            plain_after_reduction(1e-50, PlainDamageInputs::default()),
            1e-50
        );
        let magic_only = PlainDamageInputs {
            epf: 16.0,
            resistance_level: 1,
            ..Default::default()
        };
        let expected = plain_after_reduction(10.0, magic_only);
        for toughness in [f64::INFINITY, f64::NAN, -5.0] {
            assert_eq!(
                plain_after_reduction(
                    10.0,
                    PlainDamageInputs {
                        armor_points: 20,
                        toughness,
                        bypass_armor: true,
                        ..magic_only
                    },
                ),
                expected
            );
        }
        assert_eq!(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    armor_points: 20,
                    toughness: f64::INFINITY,
                    ..Default::default()
                },
            ),
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    armor_points: 20,
                    toughness: 20.0,
                    ..Default::default()
                },
            ),
        );
    }

    #[test]
    fn plain_chain_sanitizes_corrupt_inputs() {
        let corrupt = PlainDamageInputs {
            armor_points: -5,
            toughness: f64::NAN,
            epf: f32::NAN,
            resistance_level: i32::MAX,
            armor_effectiveness_factor: f32::NAN,
            ..Default::default()
        };
        close(plain_after_reduction(10.0, corrupt), 0.0);
        close(plain_after_reduction(f64::INFINITY, corrupt), 0.0);
        close(plain_after_reduction(-1.0, corrupt), 0.0);
    }

    #[test]
    fn plain_chain_preserves_amount_outside_f32_range() {
        // Above f32::MAX the old cast capped the hit itself: an
        // unreduced 1e39 came back as f32::MAX. The reduction
        // ratio now applies to the real amount (armor floor
        // effectiveness 4/25 at that magnitude: 1e39 -> 0.84e39).
        let huge = plain_after_reduction(1e39, PlainDamageInputs::default());
        assert!((huge - 1e39).abs() / 1e39 < 1e-6, "{huge}");
        let huge_armored = plain_after_reduction(
            1e39,
            PlainDamageInputs {
                armor_points: 20,
                toughness: 8.0,
                ..Default::default()
            },
        );
        assert!((huge_armored - 0.84e39).abs() / 0.84e39 < 1e-6, "{huge_armored}");
        // Below the smallest normal f32 the old cast underflowed
        // to zero: an unreduced 1e-50 vanished. Armor at that
        // magnitude still takes its full 20/25 share.
        let tiny = plain_after_reduction(1e-50, PlainDamageInputs::default());
        assert!((tiny - 1e-50).abs() / 1e-50 < 1e-6, "{tiny}");
        let tiny_armored = plain_after_reduction(
            1e-50,
            PlainDamageInputs {
                armor_points: 20,
                toughness: 8.0,
                ..Default::default()
            },
        );
        assert!((tiny_armored - 0.2e-50).abs() / 0.2e-50 < 1e-6, "{tiny_armored}");
    }

    #[test]
    fn plain_chain_clamps_armor_and_toughness_at_owner() {
        // Armor past the Bedrock 20 cap must not raise Horizon's
        // `armor * 0.2` protection floor: 99 points reduce exactly
        // like 20 (10 -> 3 at toughness 8), not to 2.0.
        let capped = PlainDamageInputs {
            armor_points: 20,
            toughness: 8.0,
            ..Default::default()
        };
        assert_eq!(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    armor_points: 99,
                    ..capped
                },
            ),
            plain_after_reduction(10.0, capped),
        );
        // Toughness past the attribute bound 20 must not negate
        // punch-through: a finite-huge toughness used to cast to
        // f32 infinity in the chain and pin protection at the 20
        // cap (10 -> 2.0); clamped to 20 it leaves
        // 10 * (1 - (20 - 10/7) / 25) = 2.5714286.
        let tough = PlainDamageInputs {
            armor_points: 20,
            toughness: 20.0,
            ..Default::default()
        };
        close(plain_after_reduction(10.0, tough), 2.5714286);
        assert_eq!(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    toughness: f64::MAX,
                    ..tough
                },
            ),
            plain_after_reduction(10.0, tough),
        );
    }

    #[test]
    fn plain_infinite_toughness_caps_at_bound_not_zero() {
        // `+inf` toughness used to read as 0 through the non-finite
        // guard, so it protected less (10 -> 4.0, the toughness-0
        // result) than `f64::MAX`, which clamps to the 20 bound
        // (10 -> 2.5714286). It now caps at 20 like every other
        // plain input; NaN still reads as no toughness.
        let tough = PlainDamageInputs {
            armor_points: 20,
            toughness: 20.0,
            ..Default::default()
        };
        assert_eq!(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    toughness: f64::INFINITY,
                    ..tough
                },
            ),
            plain_after_reduction(10.0, tough),
        );
        close(
            plain_after_reduction(
                10.0,
                PlainDamageInputs {
                    toughness: f64::NAN,
                    ..tough
                },
            ),
            4.0,
        );
    }

    /// Minimal direct trait world: the chain `plain_after_reduction`
    /// and `server_player_damage` both dispatch through.
    #[derive(Default)]
    struct DirectWorld {
        bypass_all: bool,
        amplifier: i32,
        protection: f32,
        hurt_armor_damage: Option<f32>,
    }

    impl ArmorWorld for DirectWorld {
        type Error = std::convert::Infallible;
        type Weapon = ();
        type ServerLevel = ();
        fn weapon(&mut self) -> Result<Option<()>, Self::Error> {
            Ok(None)
        }
        fn server_level(&mut self) -> Result<Option<()>, Self::Error> {
            Ok(Some(()))
        }
        fn modify_armor_effectiveness(
            &mut self,
            _level: (),
            _weapon: (),
            effectiveness: f32,
        ) -> Result<f32, Self::Error> {
            Ok(effectiveness)
        }
    }

    impl DamageReductionWorld for DirectWorld {
        fn bypasses(&mut self, _kind: Bypass) -> Result<bool, Self::Error> {
            Ok(self.bypass_all)
        }
        fn hurt_armor(&mut self, damage: f32) -> Result<(), Self::Error> {
            self.hurt_armor_damage = Some(damage);
            Ok(())
        }
        fn armor_value(&mut self) -> Result<i32, Self::Error> {
            Ok(0)
        }
        fn toughness_attribute(&mut self) -> Result<f64, Self::Error> {
            Ok(0.0)
        }
        fn has_resistance(&mut self) -> Result<bool, Self::Error> {
            Ok(true)
        }
        fn resistance_amplifier(&mut self) -> Result<i32, Self::Error> {
            Ok(self.amplifier)
        }
        fn victim_is_server_player(&self) -> bool {
            false
        }
        fn award_resisted(&mut self, _amount: i32) -> Result<(), Self::Error> {
            Ok(())
        }
        fn attacker_is_server_player(&mut self) -> Result<bool, Self::Error> {
            Ok(false)
        }
        fn award_dealt_resisted(&mut self, _amount: i32) -> Result<(), Self::Error> {
            Ok(())
        }
        fn damage_protection(&mut self, _level: ()) -> Result<f32, Self::Error> {
            Ok(self.protection)
        }
    }

    #[test]
    fn direct_chain_corrupt_amplifier_never_amplifies() {
        // Below -1 the old wrapping remainder exceeded 25 and grew
        // the hit; near i32::MAX it wrapped outright. Both now clamp
        // to no reduction / full negation respectively.
        let mut world = DirectWorld {
            amplifier: -6,
            ..Default::default()
        };
        let absorb = after_magic(&mut world, 10.0).unwrap();
        assert_eq!(absorb.damage, 10.0);
        assert_eq!(absorb.mob_effects, 0.0);
        let mut world = DirectWorld {
            amplifier: i32::MAX,
            ..Default::default()
        };
        let absorb = after_magic(&mut world, 10.0).unwrap();
        assert_eq!(absorb.damage, 0.0);
        assert_eq!(absorb.mob_effects, 10.0);
    }

    #[test]
    fn direct_chain_resistance_near_max_does_not_overflow() {
        // Resistance I (amplifier 0, remainder 20) on a near-MAX
        // hit: `(MAX * 20) / 25` overflowed to infinity, so the
        // absorb reported infinite damage and `-inf` mob effects
        // (and the plain adapter then zeroed the whole hit).
        let mut world = DirectWorld {
            amplifier: 0,
            ..Default::default()
        };
        let absorb = after_magic(&mut world, f32::MAX).unwrap();
        assert!(absorb.damage.is_finite(), "{}", absorb.damage);
        assert!(absorb.mob_effects.is_finite(), "{}", absorb.mob_effects);
        let expected = f64::from(f32::MAX) * 0.8;
        assert!((f64::from(absorb.damage) - expected).abs() / expected < 1e-6);
        let expected_resisted = f64::from(f32::MAX) * 0.2;
        assert!(
            (f64::from(absorb.mob_effects) - expected_resisted).abs() / expected_resisted < 1e-6
        );
        // The plain production path keeps 80% of a MAX hit under
        // Resistance I instead of collapsing it to zero.
        let plain = plain_after_reduction(
            f64::from(f32::MAX),
            PlainDamageInputs {
                resistance_level: 1,
                ..Default::default()
            },
        );
        assert!((plain - expected).abs() / expected < 1e-6, "{plain}");
        // Ordinary hits keep Horizon's exact arithmetic.
        let mut world = DirectWorld {
            amplifier: 0,
            ..Default::default()
        };
        assert_eq!(after_magic(&mut world, 10.0).unwrap().damage, 8.0);
    }

    #[test]
    fn direct_chain_no_reduction_remainder_near_max_stays_finite() {
        // Amplifier at or below -1 clamps the remainder to 25 (no
        // reduction), but the scaled overflow branch computed
        // `(MAX / 25) * 25`, which rounds up past `f32::MAX` to
        // infinity: infinite damage, `-inf` mob effects, for a hit
        // Resistance was not reducing at all.
        for amplifier in [-1, -6] {
            let mut world = DirectWorld {
                amplifier,
                ..Default::default()
            };
            let absorb = after_magic(&mut world, f32::MAX).unwrap();
            assert_eq!(absorb.damage, f32::MAX);
            assert_eq!(absorb.mob_effects, 0.0);
            assert_eq!(absorb.after_effects, f32::MAX);
        }
        // Ordinary no-reduction hits keep Horizon's arithmetic.
        let mut world = DirectWorld {
            amplifier: -1,
            ..Default::default()
        };
        assert_eq!(after_magic(&mut world, 10.0).unwrap().damage, 10.0);
    }

    #[test]
    fn direct_chain_corrupt_hit_and_protection_sanitize() {
        // Bypass arms return no-damage, not the raw corrupt hit, and
        // armor wear is never fed it.
        let mut world = DirectWorld {
            bypass_all: true,
            ..Default::default()
        };
        assert_eq!(after_armor(&mut world, f32::NAN).unwrap(), 0.0);
        assert_eq!(world.hurt_armor_damage, None);
        let absorb = after_magic(&mut world, -5.0).unwrap();
        assert_eq!(absorb.damage, 0.0);
        assert_eq!(absorb.after_effects, 0.0);
        assert_eq!(absorb.mob_effects, 0.0);
        let mut world = DirectWorld {
            amplifier: -1,
            protection: f32::NAN,
            hurt_armor_damage: None,
            ..Default::default()
        };
        assert_eq!(after_armor(&mut world, f32::INFINITY).unwrap(), 0.0);
        assert_eq!(world.hurt_armor_damage, Some(0.0));
        let absorb = after_magic(&mut world, 10.0).unwrap();
        assert_eq!(absorb.damage, 10.0);
        assert_eq!(absorb.protection, Some(0.0));
    }

    #[test]
    fn direct_chain_negative_zero_protection_reports_positive_zero() {
        // A `-0.0` protection total used to survive the bound
        // (`-0.0 < 0.0` is false, `(-0.0).min(20.0)` is `-0.0`) and
        // report as `Some(-0.0)`, while `+0.0` reported `Some(0.0)`:
        // the same no-protection step with an observable sign
        // difference in the total the container redo path reads.
        // It now reads as `+0.0`, like `combat_rules`' bound, and
        // the hit itself is unchanged either way.
        let mut world = DirectWorld {
            amplifier: -1,
            protection: -0.0,
            ..Default::default()
        };
        let absorb = after_magic(&mut world, 10.0).unwrap();
        assert_eq!(absorb.damage, 10.0);
        assert_eq!(
            absorb.protection.map(f32::to_bits),
            Some(0.0f32.to_bits())
        );
    }

    #[test]
    fn armor_from_attribute_floors_and_clamps_to_attribute_bound() {
        assert_eq!(armor_from_attribute(7.9), 7);
        assert_eq!(armor_from_attribute(0.0), 0);
        assert_eq!(armor_from_attribute(-3.0), 0);
        assert_eq!(armor_from_attribute(f64::NAN), 0);
        assert_eq!(armor_from_attribute(f64::INFINITY), 30);
        assert_eq!(armor_from_attribute(99.0), 30);
    }
}
