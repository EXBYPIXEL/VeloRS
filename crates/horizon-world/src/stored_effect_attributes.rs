//! Effect modifier dispatch bound to a captured attribute map and its instances.
use crate::{
    attribute_map::AttributeMap,
    attributes::Modifier,
    effect_attribute_modifiers::{self as effects, Definitions, ModifierWorld},
    object_open_set::ObjectKey,
};

pub trait AttributeAccess<H: ObjectKey + Clone, I: ObjectKey + Clone> {
    type Error;
    /// Supplier creation receives the actual map, including pending queues,
    /// before the new instance is inserted into its lookup collection.
    fn create_instance(
        &mut self,
        definitions: &mut Definitions<H>,
        map: &mut AttributeMap<H, I>,
        attribute: Option<H>,
    ) -> Result<Option<I>, Self::Error>;
    fn get_instance(
        &mut self,
        definitions: &mut Definitions<H>,
        map: &mut AttributeMap<H, I>,
        attribute: Option<H>,
    ) -> Result<Option<I>, Self::Error> {
        map.get_instance(attribute, |map, key| {
            self.create_instance(definitions, map, key)
        })
    }
    fn remove_modifier(
        &mut self,
        definitions: &mut Definitions<H>,
        map: &mut AttributeMap<H, I>,
        instance: &I,
        id: &str,
    ) -> Result<(), Self::Error>;
    fn add_permanent(
        &mut self,
        definitions: &mut Definitions<H>,
        map: &mut AttributeMap<H, I>,
        instance: &I,
        modifier: Modifier,
    ) -> Result<(), Self::Error>;
}
/// The caller captures this map before dispatching the effect's modifier body.
/// Instance methods continue to receive it after lookup membership changes.
pub struct StoredAttributes<'a, H, I, W> {
    pub map: &'a mut AttributeMap<H, I>,
    pub world: &'a mut W,
}
impl<H: ObjectKey + Clone, I: ObjectKey + Clone, W: AttributeAccess<H, I>> ModifierWorld<H>
    for StoredAttributes<'_, H, I, W>
{
    type Instance = I;
    type Error = W::Error;
    fn get_instance(
        &mut self,
        definitions: &mut Definitions<H>,
        attribute: Option<H>,
    ) -> Result<Option<I>, Self::Error> {
        self.world.get_instance(definitions, self.map, attribute)
    }
    fn remove_modifier(
        &mut self,
        definitions: &mut Definitions<H>,
        instance: &I,
        id: &str,
    ) -> Result<(), Self::Error> {
        self.world
            .remove_modifier(definitions, self.map, instance, id)
    }
    fn add_permanent(
        &mut self,
        definitions: &mut Definitions<H>,
        instance: &I,
        modifier: Modifier,
    ) -> Result<(), Self::Error> {
        self.world
            .add_permanent(definitions, self.map, instance, modifier)
    }
}
pub fn add<H: ObjectKey + Clone, I: ObjectKey + Clone, W: AttributeAccess<H, I>>(
    definitions: &mut Definitions<H>,
    map: &mut AttributeMap<H, I>,
    world: &mut W,
    amplifier: i32,
) -> Result<(), effects::Error<W::Error>> {
    effects::add_modifiers(definitions, &mut StoredAttributes { map, world }, amplifier)
}
pub fn remove<H: ObjectKey + Clone, I: ObjectKey + Clone, W: AttributeAccess<H, I>>(
    definitions: &mut Definitions<H>,
    map: &mut AttributeMap<H, I>,
    world: &mut W,
) -> Result<(), effects::Error<W::Error>> {
    effects::remove_modifiers(definitions, &mut StoredAttributes { map, world })
}

// ---------------------------------------------------------------------------
// Bedrock harmonization.
//
// The copied dispatch above binds to a captured `AttributeMap` whose
// instances persist for the entity's lifetime (Java `LivingEntity`). The
// Bedrock server stores effects plainly (name -> level) and has no
// persistent attribute map, so the boundary form below rebuilds the stored
// dispatch for the effects it is handed and runs the same copied
// `add`/`remove` ordering (remove-then-add per definition, amplifier
// scaling in `Template::create`) over a plain modifier store. This module
// is the single owner of the Bedrock effect -> attribute modifier table;
// callers must not open-code the amounts again.
// ---------------------------------------------------------------------------

use crate::attributes::Operation;
use std::convert::Infallible;

/// Plain modifier store standing in for Bedrock's absent attribute
/// instances: the instance handle is the attribute name itself, and
/// permanent modifiers are kept per attribute in insertion order.
#[derive(Default)]
struct BedrockStoredWorld {
    modifiers: Vec<(String, Modifier)>,
}
impl AttributeAccess<String, String> for BedrockStoredWorld {
    type Error = Infallible;
    fn create_instance(
        &mut self,
        _definitions: &mut Definitions<String>,
        _map: &mut AttributeMap<String, String>,
        attribute: Option<String>,
    ) -> Result<Option<String>, Self::Error> {
        Ok(attribute)
    }
    fn remove_modifier(
        &mut self,
        _definitions: &mut Definitions<String>,
        _map: &mut AttributeMap<String, String>,
        instance: &String,
        id: &str,
    ) -> Result<(), Self::Error> {
        self.modifiers
            .retain(|(attribute, modifier)| attribute != instance || modifier.id() != id);
        Ok(())
    }
    fn add_permanent(
        &mut self,
        _definitions: &mut Definitions<String>,
        _map: &mut AttributeMap<String, String>,
        instance: &String,
        modifier: Modifier,
    ) -> Result<(), Self::Error> {
        // `addPermanentModifier` replaces a same-id modifier on the
        // instance; the copied dispatch already removed it, this keeps the
        // store single-owner even for a direct add.
        self.modifiers.retain(|(attribute, existing)| {
            attribute != instance || existing.id() != modifier.id()
        });
        self.modifiers.push((instance.clone(), modifier));
        Ok(())
    }
}

/// Horizon `MobEffect` attribute definitions for the effects that carry
/// one (`MobEffect.addAttributeModifier`), keyed by attribute. Amounts
/// are the amplifier-0 values; the copied dispatch scales them by
/// `amplifier + 1`. Vanilla's fractional amounts are `float` literals
/// widened to the modifier's `double`. Unknown and foreign-namespace
/// effects have no definitions. Like the sibling Bedrock effect
/// tables (`effect_notifications::bedrock_effect_id`), production
/// spellings resolve: bare, `minecraft:`-prefixed, mob-store
/// `effect_<name>`, either prefix order, any case, and the `jump` /
/// `fatigue` aliases -- restored names are not canonicalized upstream,
/// so exact-match-only lookup silently dropped their modifiers while
/// the sync/notification paths still resolved the same effect. At
/// most one namespace and one mob-store prefix are stripped, so
/// repeated prefixes and foreign namespaces never alias a vanilla
/// effect.
type BedrockRow = (&'static str, &'static str, f64, Operation);

/// The two attack-damage rows, named so the melee/packet hot path
/// (`bedrock_attack_damage_modifier`) reads its amounts from the same
/// table instead of open-coding them or re-resolving the names.
const STRENGTH_ROW: BedrockRow = (
    "minecraft:attack_damage",
    "minecraft:effect.strength",
    3.0,
    Operation::AddValue,
);
const WEAKNESS_ROW: BedrockRow = (
    "minecraft:attack_damage",
    "minecraft:effect.weakness",
    -4.0,
    Operation::AddValue,
);

fn bedrock_definition_row(effect: &str) -> Option<BedrockRow> {
    fn strip_prefixes(mut name: &str) -> &str {
        let mut stripped_namespace = false;
        let mut stripped_effect = false;
        loop {
            if !stripped_namespace {
                if let Some(rest) = name.strip_prefix("minecraft:") {
                    name = rest;
                    stripped_namespace = true;
                    continue;
                }
            }
            if !stripped_effect {
                if let Some(rest) = name.strip_prefix("effect_") {
                    name = rest;
                    stripped_effect = true;
                    continue;
                }
            }
            return name;
        }
    }
    let lowered;
    let effect = if effect.bytes().any(|b| b.is_ascii_uppercase()) {
        lowered = effect.to_ascii_lowercase();
        strip_prefixes(&lowered)
    } else {
        strip_prefixes(effect)
    };
    let effect = match effect {
        "jump" => "jump_boost",
        "fatigue" => "mining_fatigue",
        other => other,
    };
    Some(match effect {
        "speed" => (
            "minecraft:movement_speed",
            "minecraft:effect.speed",
            f64::from(0.2f32),
            Operation::AddMultipliedTotal,
        ),
        "slowness" => (
            "minecraft:movement_speed",
            "minecraft:effect.slowness",
            f64::from(-0.15f32),
            Operation::AddMultipliedTotal,
        ),
        "haste" => (
            "minecraft:attack_speed",
            "minecraft:effect.haste",
            f64::from(0.1f32),
            Operation::AddMultipliedTotal,
        ),
        "mining_fatigue" => (
            "minecraft:attack_speed",
            "minecraft:effect.mining_fatigue",
            f64::from(-0.1f32),
            Operation::AddMultipliedTotal,
        ),
        "strength" => STRENGTH_ROW,
        "weakness" => WEAKNESS_ROW,
        "jump_boost" => (
            "minecraft:safe_fall_distance",
            "minecraft:effect.jump_boost",
            1.0,
            Operation::AddValue,
        ),
        "health_boost" => (
            "minecraft:max_health",
            "minecraft:effect.health_boost",
            4.0,
            Operation::AddValue,
        ),
        "absorption" => (
            "minecraft:max_absorption",
            "minecraft:effect.absorption",
            4.0,
            Operation::AddValue,
        ),
        "luck" => (
            "minecraft:luck",
            "minecraft:effect.luck",
            1.0,
            Operation::AddValue,
        ),
        "unluck" => (
            "minecraft:luck",
            "minecraft:effect.unluck",
            -1.0,
            Operation::AddValue,
        ),
        "invisibility" => (
            "minecraft:waypoint_transmit_range",
            "minecraft:effect.waypoint_transmit_range_hide",
            -1.0,
            Operation::AddMultipliedTotal,
        ),
        _ => return None,
    })
}

fn definitions_from_row((attribute, id, amount, operation): BedrockRow) -> Definitions<String> {
    let mut definitions = Definitions::default();
    effects::add_definition(
        &mut definitions,
        Some(attribute.to_owned()),
        effects::Template::new(id, amount, operation).expect("static modifier id is valid"),
    );
    definitions
}

fn bedrock_definitions(effect: &str) -> Definitions<String> {
    bedrock_definition_row(effect).map_or_else(Definitions::default, definitions_from_row)
}

/// The strongest definition row per modifier id for plain Bedrock
/// effect levels (0 = absent), in the order the stored dispatch
/// leaves them in the modifier store. The same effect can arrive
/// under two spellings (restored `effect_strength` beside canonical
/// `strength`); vanilla keeps one instance at the stronger amplifier,
/// so a later weaker spelling must not overwrite it -- without this
/// the result depended on list order. A stronger later spelling
/// removes then re-adds, so its row moves to the end; keeping that
/// order here makes float sums/products below bit-identical to
/// aggregating `bedrock_stored_modifiers` in store order.
fn strongest_bedrock_rows(effects: &[(&str, i32)]) -> Vec<(BedrockRow, i32)> {
    let mut applied: Vec<(BedrockRow, i32)> = Vec::new();
    for &(effect, level) in effects {
        // A non-positive level is an absent effect. Dispatching it would
        // scale the amount by a negative `amplifier + 1` and invert the
        // modifier (corrupt restored Strength draining attack damage).
        if level <= 0 {
            continue;
        }
        let Some(row) = bedrock_definition_row(effect) else {
            continue;
        };
        // The Bedrock amplifier is an unsigned byte (0..=255, so levels
        // 1..=256; `effect_level` clamps to exactly that). Clamp absurd
        // restored levels to it instead of overflowing `level - 1` --
        // a signed-byte cap would halve a valid Strength 200.
        let level = level.min(256);
        if let Some(position) =
            applied.iter().position(|(applied_row, _)| applied_row.1 == row.1)
        {
            if applied[position].1 >= level {
                continue;
            }
            applied.remove(position);
        }
        applied.push((row, level));
    }
    applied
}

/// Run the copied stored dispatch for plain Bedrock effect levels
/// (0 = absent) and return the resulting permanent modifiers as
/// `(attribute, modifier)` pairs. Only the strongest row per modifier
/// id is dispatched: weaker spellings of the same effect were
/// remove-then-replaced (or skipped) by the dispatch anyway, and the
/// map/world are local, so the returned store is unchanged.
pub fn bedrock_stored_modifiers(effects: &[(&str, i32)]) -> Vec<(String, Modifier)> {
    let mut map = AttributeMap::<String, String>::default();
    let mut world = BedrockStoredWorld::default();
    for (row, level) in strongest_bedrock_rows(effects) {
        let mut definitions = definitions_from_row(row);
        let _ = add(&mut definitions, &mut map, &mut world, level - 1);
    }
    world.modifiers
}

/// Summed `AddValue` modifiers the stored dispatch puts on `attribute`
/// for plain Bedrock effect levels (0 = absent). Computed directly
/// from the same strongest rows the dispatch would store -- amount
/// `base * level` is exactly `Template::create`'s
/// `base * (amplifier + 1)` for the clamped level -- instead of
/// rebuilding a definitions map, attribute map, and owned
/// `Modifier`s (identifier parse + `Arc` + strings per effect) on
/// every packet/melee call just to sum one `f64`. The equivalence
/// test below pins this to `bedrock_stored_modifiers` bit for bit.
pub fn bedrock_add_value_modifier(attribute: &str, effects: &[(&str, i32)]) -> f64 {
    strongest_bedrock_rows(effects)
        .iter()
        .filter(|(row, _)| row.0 == attribute && row.3 == Operation::AddValue)
        .map(|(row, level)| row.2 * f64::from(*level))
        .sum()
}

/// Combined `AddMultipliedTotal` factor the stored dispatch puts on
/// `attribute`: Horizon multiplies `(1 + amount)` per modifier, so
/// Speed and Slowness compound rather than netting their amounts.
/// Floored at zero: every attribute these effects touch
/// (movement/attack speed, waypoint transmit range) has a vanilla
/// minimum of 0, and `AttributeInstance` clamps the calculated value
/// to that range -- a high Slowness/Mining Fatigue/Invisibility level
/// stops the entity, it never inverts it (negative speed/range).
/// Like `bedrock_add_value_modifier`, this aggregates the strongest
/// rows directly rather than rebuilding the whole dispatch.
pub fn bedrock_multiplied_total_factor(attribute: &str, effects: &[(&str, i32)]) -> f64 {
    let factor: f64 = strongest_bedrock_rows(effects)
        .iter()
        .filter(|(row, _)| row.0 == attribute && row.3 == Operation::AddMultipliedTotal)
        .map(|(row, level)| 1.0 + row.2 * f64::from(*level))
        .product();
    factor.max(0.0)
}

/// Total attack-damage modifier from stored Strength/Weakness levels
/// (+3 / -4 per level), from the stored dispatch table above.
/// This replaces the open-coded copies that lived in the melee and
/// attribute-packet paths. Computed directly from the two table rows:
/// Strength and Weakness have distinct modifier ids, so the
/// strongest-row dedupe/reorder in `bedrock_add_value_modifier` could
/// never change this sum -- it only allocated a `Vec` and re-resolved
/// both names on every melee hit and attribute packet. The
/// equivalence test below pins this to the aggregator bit for bit,
/// including the `-0.0` an empty `f64` sum yields when both effects
/// are absent.
pub fn bedrock_attack_damage_modifier(strength_level: i32, weakness_level: i32) -> f64 {
    if strength_level <= 0 && weakness_level <= 0 {
        return -0.0;
    }
    let amount = |row: BedrockRow, level: i32| {
        if level <= 0 {
            0.0
        } else {
            row.2 * f64::from(level.min(256))
        }
    };
    amount(STRENGTH_ROW, strength_level) + amount(WEAKNESS_ROW, weakness_level)
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    #[test]
    fn attack_damage_levels_dispatch_through_stored_modifiers() {
        assert_eq!(bedrock_attack_damage_modifier(0, 0), 0.0);
        assert_eq!(bedrock_attack_damage_modifier(1, 0), 3.0);
        assert_eq!(bedrock_attack_damage_modifier(2, 1), 2.0);
        assert_eq!(bedrock_attack_damage_modifier(0, 3), -12.0);
        // Valid high amplifiers (unsigned byte, up to level 256) are
        // not halved by a signed-byte cap, and absurd stored levels
        // clamp to that cap instead of overflowing.
        assert_eq!(bedrock_attack_damage_modifier(200, 0), 600.0);
        assert_eq!(bedrock_attack_damage_modifier(256, 0), 768.0);
        assert_eq!(bedrock_attack_damage_modifier(i32::MAX, 0), 768.0);
        // A corrupt non-positive level is absent, never an inverted
        // modifier.
        assert_eq!(bedrock_attack_damage_modifier(-4, -1), 0.0);
    }

    #[test]
    fn direct_attack_damage_matches_aggregator_bit_for_bit() {
        // The direct hot path skips the strongest-row machinery; pin
        // it to the aggregator it replaced across absent/corrupt,
        // ordinary, exact-cancel, and clamped levels, sign of zero
        // included.
        for strength in [-1, 0, 1, 2, 4, 200, 256, 257, i32::MAX] {
            for weakness in [-1, 0, 1, 3, 200, 256, 257, i32::MAX] {
                let expected = bedrock_add_value_modifier(
                    "minecraft:attack_damage",
                    &[("strength", strength), ("weakness", weakness)],
                );
                assert_eq!(
                    bedrock_attack_damage_modifier(strength, weakness).to_bits(),
                    expected.to_bits(),
                    "strength {strength} weakness {weakness}"
                );
            }
        }
    }

    #[test]
    fn full_effect_table_dispatches_by_attribute_and_operation() {
        // Speed/Slowness compound as multiplied-total factors.
        let factor = bedrock_multiplied_total_factor(
            "minecraft:movement_speed",
            &[("speed", 2), ("slowness", 1)],
        );
        let expected = (1.0 + f64::from(0.2f32) * 2.0) * (1.0 + f64::from(-0.15f32));
        assert_eq!(factor, expected);
        // Health Boost / Absorption are add-value on their attributes.
        assert_eq!(
            bedrock_add_value_modifier("minecraft:max_health", &[("health_boost", 3)]),
            12.0
        );
        assert_eq!(
            bedrock_add_value_modifier("minecraft:max_absorption", &[("absorption", 2)]),
            8.0
        );
        // Namespaced vanilla names resolve; foreign namespaces do not
        // borrow the vanilla table.
        assert_eq!(
            bedrock_add_value_modifier("minecraft:luck", &[("minecraft:luck", 2)]),
            2.0
        );
        assert!(bedrock_stored_modifiers(&[("custom:strength", 1)]).is_empty());
        assert!(bedrock_stored_modifiers(&[("speed", -2)]).is_empty());
    }

    #[test]
    fn multiplied_total_factor_floors_at_zero_never_inverts() {
        // Slowness VII: 1 - 0.15*7 < 0 raw; vanilla clamps movement
        // speed to its 0 minimum instead of reversing movement.
        assert_eq!(
            bedrock_multiplied_total_factor("minecraft:movement_speed", &[("slowness", 7)]),
            0.0
        );
        // Speed does not resurrect a floored Slowness factor.
        assert_eq!(
            bedrock_multiplied_total_factor(
                "minecraft:movement_speed",
                &[("speed", 2), ("slowness", 10)],
            ),
            0.0
        );
        // Mining Fatigue XI and Invisibility II likewise stop at 0.
        assert_eq!(
            bedrock_multiplied_total_factor(
                "minecraft:attack_speed",
                &[("mining_fatigue", 11)],
            ),
            0.0
        );
        assert_eq!(
            bedrock_multiplied_total_factor(
                "minecraft:waypoint_transmit_range",
                &[("invisibility", 2)],
            ),
            0.0
        );
        // Just above the floor the exact factor is preserved.
        let factor =
            bedrock_multiplied_total_factor("minecraft:movement_speed", &[("slowness", 6)]);
        assert_eq!(factor, 1.0 + f64::from(-0.15f32) * 6.0);
        assert!(factor > 0.0);
    }

    #[test]
    fn readd_replaces_and_remove_clears_the_stored_modifier() {
        let mut map = AttributeMap::<String, String>::default();
        let mut world = BedrockStoredWorld::default();
        let mut definitions = bedrock_definitions("strength");
        add(&mut definitions, &mut map, &mut world, 0).unwrap();
        // Re-adding at a higher amplifier removes then re-adds: one
        // modifier at the new amount, never a stack of both.
        add(&mut definitions, &mut map, &mut world, 1).unwrap();
        assert_eq!(world.modifiers.len(), 1);
        assert_eq!(world.modifiers[0].1.amount(), 6.0);
        remove(&mut definitions, &mut map, &mut world).unwrap();
        assert!(world.modifiers.is_empty());
    }

    #[test]
    fn production_spellings_resolve_like_the_sibling_effect_tables() {
        // Mob-store `effect_<name>`, either prefix order, and any case
        // denote the same effect the sync/notification tables resolve;
        // exact-match-only lookup dropped these modifiers entirely.
        for name in [
            "effect_speed",
            "minecraft:effect_speed",
            "effect_minecraft:speed",
            "Minecraft:Speed",
            "SPEED",
        ] {
            let factor =
                bedrock_multiplied_total_factor("minecraft:movement_speed", &[(name, 1)]);
            assert_eq!(factor, 1.0 + f64::from(0.2f32), "{name}");
        }
        // The `jump` / `fatigue` aliases carry their effects' modifiers.
        assert_eq!(
            bedrock_add_value_modifier("minecraft:safe_fall_distance", &[("effect_jump", 2)]),
            2.0
        );
        let factor =
            bedrock_multiplied_total_factor("minecraft:attack_speed", &[("fatigue", 1)]);
        assert_eq!(factor, 1.0 + f64::from(-0.1f32));
        // Repeated prefixes and foreign namespaces still do not alias
        // a vanilla effect.
        for name in [
            "effect_effect_speed",
            "minecraft:minecraft:speed",
            "custom:speed",
            "effect_custom:speed",
        ] {
            assert!(bedrock_stored_modifiers(&[(name, 1)]).is_empty(), "{name}");
        }
    }

    #[test]
    fn duplicate_spellings_keep_the_strongest_level_regardless_of_order() {
        // One vanilla effect instance at the stronger amplifier: a later
        // weaker spelling of the same effect must not overwrite it.
        for effects in [
            [("strength", 3), ("effect_strength", 1)],
            [("effect_strength", 1), ("strength", 3)],
        ] {
            assert_eq!(
                bedrock_add_value_modifier("minecraft:attack_damage", &effects),
                9.0
            );
            assert_eq!(bedrock_stored_modifiers(&effects).len(), 1);
        }
        assert_eq!(
            bedrock_add_value_modifier(
                "minecraft:safe_fall_distance",
                &[("jump", 2), ("minecraft:jump_boost", 1)],
            ),
            2.0
        );
        // The stronger (more negative) Slowness wins too, not the last.
        let factor = bedrock_multiplied_total_factor(
            "minecraft:movement_speed",
            &[("slowness", 2), ("effect_slowness", 1)],
        );
        assert_eq!(factor, 1.0 + f64::from(-0.15f32) * 2.0);
        // A stronger later spelling removes then re-adds, so it moves
        // behind modifiers dispatched in between.
        let stored = bedrock_stored_modifiers(&[
            ("strength", 1),
            ("weakness", 1),
            ("effect_strength", 2),
        ]);
        let ids: Vec<&str> = stored.iter().map(|(_, modifier)| modifier.id()).collect();
        assert_eq!(
            ids,
            ["minecraft:effect.weakness", "minecraft:effect.strength"]
        );
    }

    #[test]
    fn direct_aggregators_match_stored_dispatch_bit_for_bit() {
        // The aggregators skip rebuilding the dispatch; pin them to it
        // exactly (same rows, same store order, same float rounding)
        // across duplicates, aliases, clamping, and absent/foreign
        // effects, for every attribute the table touches and one it
        // does not.
        let cases: &[&[(&str, i32)]] = &[
            &[],
            &[("speed", 2), ("slowness", 1)],
            &[("speed", 1), ("slowness", 3), ("effect_speed", 4)],
            &[("slowness", 2), ("effect_slowness", 1), ("SPEED", 1)],
            &[("haste", 3), ("fatigue", 2), ("mining_fatigue", 5)],
            &[("strength", 1), ("weakness", 2), ("effect_strength", 3)],
            &[("strength", i32::MAX), ("weakness", 200)],
            &[("jump", 2), ("minecraft:jump_boost", 1), ("health_boost", 3)],
            &[("absorption", 2), ("luck", 1), ("unluck", 4)],
            &[("invisibility", 2), ("speed", 10), ("slowness", 10)],
            &[("speed", 0), ("strength", -3), ("custom:strength", 5)],
            &[("effect_effect_speed", 2), ("nope", 1), ("haste", 1)],
        ];
        for effects in cases {
            let stored = bedrock_stored_modifiers(effects);
            for attribute in [
                "minecraft:movement_speed",
                "minecraft:attack_speed",
                "minecraft:attack_damage",
                "minecraft:safe_fall_distance",
                "minecraft:max_health",
                "minecraft:max_absorption",
                "minecraft:luck",
                "minecraft:waypoint_transmit_range",
                "minecraft:armor",
            ] {
                let expected_add: f64 = stored
                    .iter()
                    .filter(|(owner, modifier)| {
                        owner == attribute && modifier.operation() == Operation::AddValue
                    })
                    .map(|(_, modifier)| modifier.amount())
                    .sum();
                assert_eq!(
                    bedrock_add_value_modifier(attribute, effects).to_bits(),
                    expected_add.to_bits(),
                    "add {attribute} {effects:?}"
                );
                let expected_factor: f64 = stored
                    .iter()
                    .filter(|(owner, modifier)| {
                        owner == attribute
                            && modifier.operation() == Operation::AddMultipliedTotal
                    })
                    .map(|(_, modifier)| 1.0 + modifier.amount())
                    .product::<f64>()
                    .max(0.0);
                assert_eq!(
                    bedrock_multiplied_total_factor(attribute, effects).to_bits(),
                    expected_factor.to_bits(),
                    "factor {attribute} {effects:?}"
                );
            }
        }
    }
}
