//! Vanilla item/system tables + pure interaction logic (Bedrock
//! 1.21.50, protocol 766), audit 2026-12-14. See docs/VANILLA_GAPS.md
//! for what is wired in server.rs today vs. what only lives here as
//! integrator-ready logic (server/entities/packets were busy in
//! parallel, so nothing here touches the network or world state).
//!
//! Included from `inventory.rs` as `inventory::items`, same pattern as
//! `inventory::gameplay`, so lib.rs needs no edit.
//!
//! Attribution: table *shape* (food nutrition/saturation, potion
//! durations, tool tiers) follows the component model in Horizon
//! (horizon-rust/horizon @ 9fdce81, crates/horizon-items), used under
//! LGPL-3.0-or-later; values are the Bedrock 1.21.50 wiki values,
//! which differ from Java/Horizon in places (noted inline).

use crate::inventory::gameplay::short_name;

// ---------------------------------------------------------------------------
// Food & drink
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FoodEffect {
    pub effect: &'static str,
    /// 0 = level I.
    pub amplifier: i32,
    pub duration_ticks: i64,
    /// 0.0..=1.0 probability on eat.
    pub chance: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FoodDef {
    pub hunger: f32,
    pub saturation: f32,
    /// 32 ticks (1.6s) normal, 16 for dried kelp.
    pub eat_ticks: i64,
    /// Golden apples / chorus fruit / honey / milk: edible at full hunger.
    pub always_edible: bool,
    /// Item left behind (bowl / glass bottle / bucket).
    pub returns: Option<&'static str>,
    pub effects: &'static [FoodEffect],
    /// Chorus fruit random teleport (<=8 blocks).
    pub teleports: bool,
    /// Honey bottle removes poison; milk bucket clears all effects.
    pub clears_poison: bool,
    pub clears_all_effects: bool,
}

const fn fe(effect: &'static str, amplifier: i32, secs: i64, chance: f64) -> FoodEffect {
    FoodEffect { effect, amplifier, duration_ticks: secs * 20, chance }
}
const fn food(hunger: f32, saturation: f32) -> FoodDef {
    FoodDef {
        hunger, saturation, eat_ticks: 32, always_edible: false,
        returns: None, effects: &[], teleports: false,
        clears_poison: false, clears_all_effects: false,
    }
}


const FX_HUNGER30: &[FoodEffect] = &[fe("hunger", 0, 30, 0.30)];
const FX_HUNGER30_80: &[FoodEffect] = &[fe("hunger", 0, 30, 0.80)];
const FX_POISON5_60: &[FoodEffect] = &[fe("poison", 0, 5, 0.60)];
const FX_POISON5: &[FoodEffect] = &[fe("poison", 0, 5, 1.0)];
const FX_PUFFER: &[FoodEffect] = &[fe("poison", 1, 60, 1.0),
    fe("hunger", 2, 15, 1.0), fe("nausea", 1, 15, 1.0)];
const FX_GOLDEN: &[FoodEffect] = &[fe("absorption", 0, 120, 1.0),
    fe("regeneration", 1, 5, 1.0)];
const FX_ENCHANTED: &[FoodEffect] = &[fe("absorption", 3, 120, 1.0),
    fe("regeneration", 4, 30, 1.0), fe("resistance", 0, 300, 1.0),
    fe("fire_resistance", 0, 300, 1.0)];
// Bedrock totem: Regen II 40 s (Java is 45 s — wiki W51).
const FX_TOTEM: &[FoodEffect] = &[fe("regeneration", 1, 40, 1.0),
    fe("absorption", 1, 5, 1.0), fe("fire_resistance", 0, 40, 1.0)];

/// Complete Bedrock food table. server.rs `food_value` duplicates the
/// (hunger, saturation) pairs; this is the canonical superset with
/// effects/containers/eat-time the server does not apply yet.
pub fn food_def(item_name: &str) -> Option<FoodDef> {
    let mut d = match short_name(item_name) {
        "apple" => food(4.0, 2.4),
        "baked_potato" => food(5.0, 6.0),
        "beef" => food(3.0, 1.8),
        "beetroot" => food(1.0, 1.2),
        "beetroot_soup" => food(6.0, 7.2),
        "bread" => food(5.0, 6.0),
        "carrot" => food(3.0, 3.6),
        "chicken" => { let mut f = food(2.0, 1.2);
            f.effects = FX_HUNGER30; f }
        "chorus_fruit" => { let mut f = food(4.0, 2.4);
            f.always_edible = true; f.teleports = true; f }
        "cod" => food(2.0, 0.4),
        "cooked_beef" | "steak" => food(8.0, 12.8),
        "cooked_chicken" => food(6.0, 7.2),
        "cooked_cod" => food(5.0, 6.0),
        "cooked_mutton" => food(6.0, 9.6),
        "cooked_porkchop" => food(8.0, 12.8),
        "cooked_rabbit" => food(5.0, 6.0),
        "cooked_salmon" => food(6.0, 9.6),
        "cookie" => food(2.0, 0.4),
        "dried_kelp" => { let mut f = food(1.0, 0.6); f.eat_ticks = 16; f }
        "enchanted_golden_apple" => { let mut f = food(4.0, 9.6);
            f.always_edible = true;
            // Bedrock: Absorption IV 2:00, Regeneration V 0:30,
            // Resistance I 5:00, Fire Resistance 5:00 (Java differs).
            f.effects = FX_ENCHANTED; f }
        "glow_berries" => food(2.0, 0.4),
        "golden_apple" => { let mut f = food(4.0, 9.6);
            f.always_edible = true;
            f.effects = FX_GOLDEN; f }
        "golden_carrot" => food(6.0, 14.4),
        "honey_bottle" => { let mut f = food(6.0, 1.2);
            f.always_edible = true; f.clears_poison = true; f }
        "melon_slice" => food(2.0, 1.2),
        "mushroom_stew" => food(6.0, 7.2),
        "mutton" => food(2.0, 1.2),
        "poisonous_potato" => { let mut f = food(2.0, 1.2);
            f.effects = FX_POISON5_60; f }
        "porkchop" => food(3.0, 1.8),
        "potato" => food(1.0, 0.6),
        "pufferfish" => { let mut f = food(1.0, 0.2);
            f.effects = FX_PUFFER; f }
        "pumpkin_pie" => food(8.0, 4.8),
        "rabbit" => food(3.0, 1.8),
        "rabbit_stew" => food(10.0, 12.0),
        "rotten_flesh" => { let mut f = food(4.0, 0.8);
            f.effects = FX_HUNGER30_80; f }
        "salmon" => food(2.0, 0.4),
        "spider_eye" => { let mut f = food(2.0, 3.2);
            f.effects = FX_POISON5; f }
        // Effect depends on the flower used (item NBT); base values here.
        "suspicious_stew" => food(6.0, 7.2),
        "sweet_berries" => food(2.0, 0.4),
        "tropical_fish" => food(1.0, 0.2),
        // Not hunger food, but drunk the same way (32 ticks).
        "milk_bucket" => { let mut f = food(0.0, 0.0);
            f.always_edible = true; f.clears_all_effects = true; f }
        _ => return None,
    };
    d.returns = match short_name(item_name) {
        "beetroot_soup" | "mushroom_stew" | "rabbit_stew"
        | "suspicious_stew" => Some("minecraft:bowl"),
        "honey_bottle" => Some("minecraft:glass_bottle"),
        "milk_bucket" => Some("minecraft:bucket"),
        _ => None,
    };
    Some(d)
}

/// Can this be eaten now? (Survival, not full unless always-edible.)
pub fn can_eat(item_name: &str, hunger: f32, gamemode: i32) -> bool {
    match food_def(item_name) {
        Some(d) => gamemode != 3 && (d.always_edible || hunger < 20.0),
        None => false,
    }
}

/// Apply food to (hunger, saturation): vanilla caps saturation at the
/// new hunger level.
pub fn apply_food(hunger: f32, saturation: f32, d: &FoodDef) -> (f32, f32) {
    let h = (hunger + d.hunger).min(20.0);
    (h, (saturation + d.saturation).min(h))
}

// ---------------------------------------------------------------------------
// Potions (drink / splash / lingering / tipped arrow)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PotionForm { Drink, Splash, Lingering, TippedArrow }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PotionDef {
    /// Canonical kind key, e.g. "swiftness", "strong_swiftness",
    /// "long_swiftness". Bedrock wire form is potion/splash_potion/
    /// lingering_potion item + potion_type aux (meta); the aux table
    /// is NOT yet mapped in packets (see VANILLA_GAPS.md), and
    /// containers::brew_transform uses its own internal meta numbers
    /// that do not match Bedrock aux values.
    pub kind: &'static str,
    pub effect: Option<&'static str>,
    pub amplifier: i32,
    /// Drink duration; instant effects have 0.
    pub duration_ticks: i64,
}

const fn pot(kind: &'static str, effect: &'static str, amp: i32, secs: i64) -> PotionDef {
    PotionDef { kind, effect: Some(effect), amplifier: amp, duration_ticks: secs * 20 }
}

/// All vanilla potion kinds (base / long=redstone / strong=glowstone).
pub const POTIONS: &[PotionDef] = &[
    PotionDef { kind: "water", effect: None, amplifier: 0, duration_ticks: 0 },
    PotionDef { kind: "mundane", effect: None, amplifier: 0, duration_ticks: 0 },
    PotionDef { kind: "long_mundane", effect: None, amplifier: 0, duration_ticks: 0 },
    PotionDef { kind: "thick", effect: None, amplifier: 0, duration_ticks: 0 },
    PotionDef { kind: "awkward", effect: None, amplifier: 0, duration_ticks: 0 },
    pot("night_vision", "night_vision", 0, 180),
    pot("long_night_vision", "night_vision", 0, 480),
    pot("invisibility", "invisibility", 0, 180),
    pot("long_invisibility", "invisibility", 0, 480),
    pot("leaping", "jump_boost", 0, 180),
    pot("long_leaping", "jump_boost", 0, 480),
    pot("strong_leaping", "jump_boost", 1, 90),
    pot("fire_resistance", "fire_resistance", 0, 180),
    pot("long_fire_resistance", "fire_resistance", 0, 480),
    pot("swiftness", "speed", 0, 180),
    pot("long_swiftness", "speed", 0, 480),
    pot("strong_swiftness", "speed", 1, 90),
    pot("slowness", "slowness", 0, 90),
    pot("long_slowness", "slowness", 0, 240),
    pot("strong_slowness", "slowness", 3, 20),
    pot("water_breathing", "water_breathing", 0, 180),
    pot("long_water_breathing", "water_breathing", 0, 480),
    pot("healing", "instant_health", 0, 0),
    pot("strong_healing", "instant_health", 1, 0),
    pot("harming", "instant_damage", 0, 0),
    pot("strong_harming", "instant_damage", 1, 0),
    pot("poison", "poison", 0, 45),
    pot("long_poison", "poison", 0, 120),
    pot("strong_poison", "poison", 1, 22),
    pot("regeneration", "regeneration", 0, 45),
    pot("long_regeneration", "regeneration", 0, 120),
    pot("strong_regeneration", "regeneration", 1, 22),
    pot("strength", "strength", 0, 180),
    pot("long_strength", "strength", 0, 480),
    pot("strong_strength", "strength", 1, 90),
    pot("weakness", "weakness", 0, 90),
    pot("long_weakness", "weakness", 0, 240),
    pot("wither", "wither", 0, 40),
    // Turtle master: Resistance III + Slowness IV (second effect via
    // potion_secondary_effect).
    pot("turtle_master", "resistance", 2, 20),
    pot("long_turtle_master", "resistance", 2, 40),
    pot("strong_turtle_master", "resistance", 3, 20),
    pot("slow_falling", "slow_falling", 0, 90),
    pot("long_slow_falling", "slow_falling", 0, 240),
    pot("wind_charged", "wind_charged", 0, 180),
    pot("weaving", "weaving", 0, 180),
    pot("oozing", "oozing", 0, 180),
    pot("infested", "infested", 0, 180),
];

pub fn potion_def(kind: &str) -> Option<PotionDef> {
    POTIONS.iter().find(|p| p.kind == kind).copied()
}

/// Bedrock `potion_type` aux (item meta) <-> kind. Values are the
/// PocketMine BedrockData PotionTypeIds table (verified 2026-12-14
/// against pmmp apidoc): water 0 .. infested 46, with strong
/// slowness out of sequence at 42. This is the wire form the client
/// renders; containers::brew_transform and potion drinking use it.
pub const POTION_AUX: &[(u32, &str)] = &[
    (0, "water"), (1, "mundane"), (2, "long_mundane"), (3, "thick"),
    (4, "awkward"), (5, "night_vision"), (6, "long_night_vision"),
    (7, "invisibility"), (8, "long_invisibility"), (9, "leaping"),
    (10, "long_leaping"), (11, "strong_leaping"),
    (12, "fire_resistance"), (13, "long_fire_resistance"),
    (14, "swiftness"), (15, "long_swiftness"), (16, "strong_swiftness"),
    (17, "slowness"), (18, "long_slowness"), (19, "water_breathing"),
    (20, "long_water_breathing"), (21, "healing"),
    (22, "strong_healing"), (23, "harming"), (24, "strong_harming"),
    (25, "poison"), (26, "long_poison"), (27, "strong_poison"),
    (28, "regeneration"), (29, "long_regeneration"),
    (30, "strong_regeneration"), (31, "strength"),
    (32, "long_strength"), (33, "strong_strength"), (34, "weakness"),
    (35, "long_weakness"), (36, "wither"), (37, "turtle_master"),
    (38, "long_turtle_master"), (39, "strong_turtle_master"),
    (40, "slow_falling"), (41, "long_slow_falling"),
    (42, "strong_slowness"), (43, "wind_charged"), (44, "weaving"),
    (45, "oozing"), (46, "infested"),
];
pub fn potion_kind_from_aux(aux: u32) -> Option<&'static str> {
    POTION_AUX.iter().find(|(a, _)| *a == aux).map(|(_, k)| *k)
}
pub fn potion_aux_from_kind(kind: &str) -> Option<u32> {
    POTION_AUX.iter().find(|(_, k)| *k == kind).map(|(a, _)| *a)
}

/// Second simultaneous effect (turtle master slowness), if any.
pub fn potion_secondary_effect(kind: &str) -> Option<(&'static str, i32, i64)> {
    match kind {
        "turtle_master" => Some(("slowness", 3, 20 * 20)),
        "long_turtle_master" => Some(("slowness", 3, 40 * 20)),
        "strong_turtle_master" => Some(("slowness", 5, 20 * 20)),
        _ => None,
    }
}

/// Effective duration by form: splash = drink, lingering = 1/4,
/// tipped arrow = 1/8 (vanilla).
pub fn potion_duration_ticks(def: &PotionDef, form: PotionForm) -> i64 {
    match form {
        PotionForm::Drink | PotionForm::Splash => def.duration_ticks,
        PotionForm::Lingering => def.duration_ticks / 4,
        PotionForm::TippedArrow => def.duration_ticks / 8,
    }
}

/// Splash falloff: full at centre, linear to 0 at 4 blocks; instant
/// effects scale the same way. Lingering cloud radius 3, 30s.
pub fn splash_factor(distance: f64) -> f64 {
    (1.0 - distance / 4.0).clamp(0.0, 1.0)
}
pub const LINGERING_RADIUS: f64 = 3.0;
pub const LINGERING_TICKS: i64 = 30 * 20;

/// Brewing modifier on a potion kind: redstone extends, glowstone
/// strengthens, fermented spider eye corrupts. (Base brewing from
/// awkward/water is in containers::brew_transform; this covers the
/// modifier step it lacks, at kind-name level.)
pub fn brew_modifier(kind: &str, ingredient: &str) -> Option<&'static str> {
    let ing = short_name(ingredient);
    let base = kind.strip_prefix("long_").or(kind.strip_prefix("strong_"))
        .unwrap_or(kind);
    match ing {
        // Redstone/glowstone are mutually exclusive (W100): a
        // strong potion cannot be extended, a long one cannot be
        // strengthened. Wave-2 fix: strong+redstone used to
        // silently convert to the long variant.
        "redstone" if kind.starts_with("strong_") => None,
        "glowstone_dust" if kind.starts_with("long_") => None,
        "redstone" if !kind.starts_with("long_") => {
            POTIONS.iter().map(|p| p.kind)
                .find(|k| k.strip_prefix("long_") == Some(base))
        }
        "glowstone_dust" if !kind.starts_with("strong_") => {
            POTIONS.iter().map(|p| p.kind)
                .find(|k| k.strip_prefix("strong_") == Some(base))
        }
        "fermented_spider_eye" => Some(match base {
            "night_vision" => "invisibility",
            "swiftness" | "leaping" => "slowness",
            "healing" | "poison" => "harming",
            "water" | "awkward" | "mundane" | "thick" => "weakness",
            _ => return None,
        }),
        "gunpowder" | "dragon_breath" => None, // form change, see below
        _ => None,
    }
}

/// Form change ingredient: gunpowder -> splash, dragon's breath ->
/// lingering (only from splash in vanilla).
pub fn brew_form_change(form: PotionForm, ingredient: &str) -> Option<PotionForm> {
    match (form, short_name(ingredient)) {
        (PotionForm::Drink, "gunpowder") => Some(PotionForm::Splash),
        (PotionForm::Splash, "dragon_breath") => Some(PotionForm::Lingering),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Buckets & bottles
// ---------------------------------------------------------------------------

/// Empty bucket used on a source block / mob -> filled bucket item.
pub fn bucket_fill(target_block_or_mob: &str) -> Option<&'static str> {
    Some(match short_name(target_block_or_mob) {
        "water" | "flowing_water" => "minecraft:water_bucket",
        "lava" | "flowing_lava" => "minecraft:lava_bucket",
        "powder_snow" => "minecraft:powder_snow_bucket",
        "cow" | "mooshroom" | "goat" => "minecraft:milk_bucket",
        "cod" => "minecraft:cod_bucket",
        "salmon" => "minecraft:salmon_bucket",
        "tropical_fish" => "minecraft:tropical_fish_bucket",
        "pufferfish" => "minecraft:pufferfish_bucket",
        "axolotl" => "minecraft:axolotl_bucket",
        "tadpole" => "minecraft:tadpole_bucket",
        _ => return None,
    })
}

/// Filled bucket emptied: (block placed, mob spawned). Fish buckets
/// place water + the fish; milk bucket is drunk, not placed.
pub fn bucket_empty(item_name: &str) -> Option<(Option<&'static str>, Option<&'static str>)> {
    Some(match short_name(item_name) {
        "water_bucket" => (Some("minecraft:water"), None),
        "lava_bucket" => (Some("minecraft:lava"), None),
        "powder_snow_bucket" => (Some("minecraft:powder_snow"), None),
        "cod_bucket" => (Some("minecraft:water"), Some("cod")),
        "salmon_bucket" => (Some("minecraft:water"), Some("salmon")),
        "tropical_fish_bucket" => (Some("minecraft:water"), Some("tropical_fish")),
        "pufferfish_bucket" => (Some("minecraft:water"), Some("pufferfish")),
        "axolotl_bucket" => (Some("minecraft:water"), Some("axolotl")),
        "tadpole_bucket" => (Some("minecraft:water"), Some("tadpole")),
        _ => return None,
    })
}

/// Glass bottle used on water / beehive / dragon breath.
pub fn bottle_fill(target: &str) -> Option<&'static str> {
    Some(match short_name(target) {
        "water" | "flowing_water" | "cauldron" => "minecraft:potion", // water bottle
        "beehive" | "bee_nest" => "minecraft:honey_bottle",
        "dragon_breath" | "area_effect_cloud" => "minecraft:dragon_breath",
        _ => return None,
    })
}

/// Furnace fuel burn ticks for bucket-class fuels (lava bucket 20000,
/// empty bucket returns). Full fuel table lives in crafting.rs.
pub fn is_bucket(item_name: &str) -> bool {
    short_name(item_name) == "bucket" || short_name(item_name).ends_with("_bucket")
}

// ---------------------------------------------------------------------------
// Tools & weapons
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind { Pickaxe, Axe, Shovel, Hoe, Sword, Shears, Other }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ToolDef {
    pub kind: ToolKind,
    /// Vanilla harvest tier: wood/gold 0, stone 1, iron 2, diamond 3,
    /// netherite 4. (server.rs held_tool_info uses a shifted 1..6
    /// scale internally; do not mix the two.)
    pub harvest_level: i32,
    /// Mining speed multiplier on correct blocks (wood 2 .. gold 12).
    pub mining_speed: f64,
    pub melee_damage: f64,
}

pub fn tool_def(item_name: &str) -> Option<ToolDef> {
    let short = short_name(item_name);
    if short == "shears" {
        return Some(ToolDef { kind: ToolKind::Shears, harvest_level: 0,
            mining_speed: 15.0, melee_damage: 1.0 });
    }
    if short == "trident" {
        return Some(ToolDef { kind: ToolKind::Other, harvest_level: 0,
            mining_speed: 1.0, melee_damage: 9.0 });
    }
    if short == "mace" {
        // Base 6; +fall-distance bonus in mace_fall_bonus.
        return Some(ToolDef { kind: ToolKind::Other, harvest_level: 0,
            mining_speed: 1.0, melee_damage: 6.0 });
    }
    let (mat, kind) = short.split_once('_')?;
    let (harvest_level, mining_speed) = match mat {
        "wooden" => (0, 2.0),
        "golden" => (0, 12.0),
        "stone" => (1, 4.0),
        "iron" => (2, 6.0),
        "diamond" => (3, 8.0),
        "netherite" => (4, 9.0),
        _ => return None,
    };
    let kind = match kind {
        "pickaxe" => ToolKind::Pickaxe,
        "axe" => ToolKind::Axe,
        "shovel" => ToolKind::Shovel,
        "hoe" => ToolKind::Hoe,
        "sword" => ToolKind::Sword,
        _ => return None,
    };
    Some(ToolDef {
        kind, harvest_level, mining_speed,
        melee_damage: crate::inventory::gameplay::weapon_damage(item_name)
            .unwrap_or(1.0),
    })
}

/// Mace smash bonus: +4/block for first 3, +2/block next 5, +1 after;
/// only when falling >1.5 blocks (and negates fall damage on hit).
pub fn mace_fall_bonus(fall_distance: f64) -> f64 {
    if fall_distance <= 1.5 { return 0.0; }
    let d = fall_distance;
    let first = d.min(3.0) * 4.0;
    let second = (d - 3.0).clamp(0.0, 5.0) * 2.0;
    let rest = (d - 8.0).max(0.0);
    first + second + rest
}

/// Bow power from draw ticks (vanilla curve, full at 20 ticks).
pub fn bow_power(draw_ticks: i64) -> f64 {
    if draw_ticks < 3 { return 0.0; }
    let p = (draw_ticks as f64 / 20.0).min(1.0);
    (p * p + p * 2.0) / 3.0
}

/// Arrow damage at full draw is 9 (crit) / ~6 normal in Bedrock terms
/// of velocity*base; server currently uses 2+8*power. Kept explicit:
pub fn arrow_damage(power: f64, power_enchant: i32, critical: bool) -> f64 {
    let mut dmg = 2.0 + 8.0 * power.clamp(0.0, 1.0);
    if power_enchant > 0 {
        dmg *= 1.0 + 0.25 * (power_enchant as f64 + 1.0);
    }
    if critical { dmg *= 1.5; }
    dmg
}

/// Crossbow: 25-tick charge (Quick Charge -5/level, min 10 in
/// Bedrock terms of 1.25s base), arrow speed/damage above bow.
pub fn crossbow_charge_ticks(quick_charge: i32) -> i64 {
    (25 - 5 * quick_charge.max(0) as i64).max(10)
}

/// Trident throw damage 8, riptide needs water/rain, loyalty returns.
pub const TRIDENT_THROW_DAMAGE: f64 = 8.0;
pub fn riptide_allowed(riptide_level: i32, in_water_or_rain: bool) -> bool {
    riptide_level > 0 && in_water_or_rain
}

/// Shield: blocks frontal damage fully (except axe disable 5s,
/// piercing arrows); 336 durability (inventory::max_durability).
pub const SHIELD_DISABLE_TICKS: i64 = 100;
pub fn shield_blocks(attacker_in_front: bool, piercing: bool) -> bool {
    attacker_in_front && !piercing
}

// ---------------------------------------------------------------------------
// Block interaction classification (doors, beds, redstone basics, ...)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockInteract {
    /// Door/trapdoor/fence gate: toggle open_bit (iron needs redstone).
    ToggleOpen,
    /// Lever/button/pressure plate/repeater/comparator/daylight
    /// detector/note block: redstone source or setting.
    Redstone,
    /// Bed: sleep + set respawn (explodes in Nether/End).
    Bed,
    /// Container/UI block (chest, furnace, crafting, ...).
    Container,
    /// Cake/composter/cauldron/beehive/jukebox/lectern/decorated pot/
    /// chiseled bookshelf/flower pot/campfire: hand interaction.
    HandUse,
    None,
}

pub fn block_interact(block_name: &str) -> BlockInteract {
    let s = short_name(block_name);
    if s == "bed" { return BlockInteract::Bed; }
    if s.ends_with("_door") || s.ends_with("_trapdoor")
        || s == "trapdoor" || s.ends_with("_fence_gate")
        || s == "fence_gate" {
        return BlockInteract::ToggleOpen;
    }
    if s == "lever" || s.ends_with("_button")
        || s.ends_with("_pressure_plate") || s == "stone_pressure_plate"
        || s.contains("repeater") || s.contains("comparator")
        || s == "daylight_detector" || s == "daylight_detector_inverted"
        || s == "note_block" || s == "tripwire_hook" || s == "target"
        || s == "lightning_rod" || s == "sculk_sensor"
        || s == "calibrated_sculk_sensor" || s == "redstone_lamp"
        || s == "tnt" || s.ends_with("_rail") && s.contains("detector") {
        return BlockInteract::Redstone;
    }
    if matches!(s, "chest" | "trapped_chest" | "ender_chest" | "barrel"
        | "furnace" | "lit_furnace" | "blast_furnace" | "smoker"
        | "crafting_table" | "anvil" | "chipped_anvil" | "damaged_anvil"
        | "enchanting_table" | "brewing_stand" | "grindstone"
        | "stonecutter_block" | "loom" | "cartography_table"
        | "smithing_table" | "fletching_table" | "crafter" | "hopper"
        | "dispenser" | "dropper") || s.ends_with("_shulker_box") {
        return BlockInteract::Container;
    }
    if matches!(s, "cake" | "composter" | "cauldron" | "beehive"
        | "bee_nest" | "jukebox" | "lectern" | "decorated_pot"
        | "chiseled_bookshelf" | "flower_pot" | "campfire"
        | "soul_campfire" | "respawn_anchor" | "bell" | "conduit"
        | "beacon" | "end_portal_frame" | "dragon_egg" | "sweet_berry_bush"
        | "cave_vines" | "cocoa") {
        return BlockInteract::HandUse;
    }
    BlockInteract::None
}

/// Iron door/trapdoor cannot be hand-toggled; copper ones can
/// (vanilla: only iron needs redstone).
pub fn hand_toggleable(block_name: &str) -> bool {
    block_interact(block_name) == BlockInteract::ToggleOpen
        && !short_name(block_name).starts_with("iron_")
}

/// Bed use outcome by dimension/time (vanilla rules).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedUse { Sleep, SetRespawnOnly, Explode, TooFar, Occupied, MonstersNearby }
pub fn bed_use(dimension: i32, is_night_or_thunder: bool, occupied: bool,
               monsters_nearby: bool) -> BedUse {
    if dimension != 0 { return BedUse::Explode; } // Nether/End
    if occupied { return BedUse::Occupied; }
    if !is_night_or_thunder { return BedUse::SetRespawnOnly; }
    if monsters_nearby { return BedUse::MonstersNearby; }
    BedUse::Sleep
}

/// Redstone basics: signal decays 1/block over wire (max 15),
/// repeater delay 1-4 ticks*2, comparator subtract/compare, button
/// pulse lengths (stone 20t, wood 30t), pressure plate 20t.
pub fn wire_signal(source: i32, distance: i32) -> i32 {
    (source - distance).clamp(0, 15)
}
pub fn repeater_delay_ticks(setting: i32) -> i64 {
    2 * setting.clamp(1, 4) as i64
}
pub fn comparator_output(main: i32, side: i32, subtract_mode: bool) -> i32 {
    if subtract_mode {
        (main - side).clamp(0, 15)
    } else if side > main { 0 } else { main.clamp(0, 15) }
}
pub fn button_pulse_ticks(block_name: &str) -> i64 {
    if short_name(block_name) == "stone_button"
        || short_name(block_name) == "polished_blackstone_button" { 20 } else { 30 }
}
pub const PRESSURE_PLATE_TICKS: i64 = 20;
/// Weighted pressure plate: signal = ceil(count / max) scaled to 15
/// (light: max 15 entities, heavy: max 150 in Java; Bedrock same).
pub fn weighted_plate_signal(block_name: &str, entities: i32) -> i32 {
    if entities <= 0 { return 0; }
    let max = if short_name(block_name).contains("light") { 15 } else { 150 };
    ((entities as f64 / max as f64) * 15.0).ceil().clamp(1.0, 15.0) as i32
}
/// Daylight detector signal from time of day (0..24000, noon=6000).
pub fn daylight_signal(time_of_day: i64, inverted: bool) -> i32 {
    let t = time_of_day.rem_euclid(24000) as f64;
    // Smooth triangle peaking at noon, 0 at night.
    let day = (1.0 - ((t - 6000.0).abs() / 6000.0)).clamp(0.0, 1.0);
    let s = (day * 15.0).round() as i32;
    if inverted { 15 - s } else { s }
}

// ---------------------------------------------------------------------------
// Item-on-block / item-on-entity use (hoe, shovel, axe, shears, ...)
// ---------------------------------------------------------------------------

/// Result of using a held item on a clicked block, pure decision for
/// server::interact_block to execute.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemOnBlock {
    Till,            // hoe on dirt/grass -> farmland
    Path,            // shovel on grass/dirt -> dirt path
    StripLog,        // axe on log/wood -> stripped
    Scrape,          // axe on copper (wax/oxidation)
    ShearsUse,       // shears on leaves/vine/web/pumpkin...
    BoneMeal,        // fertilize crop/sapling/grass...
    FlintSteel,      // ignite (already wired in server)
    FireCharge,      // ignite like flint & steel, consumed
    BucketFill,
    BucketEmpty,
    BottleFill,
    DyeUse,          // dye on sheep/sign/banner/water cauldron...
    SignEdit,        // dye/glow ink sac on sign
    NameTag,         // entity only, not block
    LeadUse,         // entity / fence
    SaddleUse,       // entity only
    BrushUse,        // suspicious sand/gravel
    GoatHorn,        // air use, sound
    Spyglass,        // air use, zoom
    WindCharge,      // projectile knockback
    Firework,        // rocket: elytra boost / launch
    EnderEye,        // throw toward stronghold / fill portal frame
    TrialKey,        // vault unlock
    OminousBottle,   // drink -> bad omen
    BundleUse,
    MapUse,          // empty map -> filled map
    None,
}

pub fn item_on_block(item_name: &str, block_name: &str) -> ItemOnBlock {
    let i = short_name(item_name);
    let b = short_name(block_name);
    if i.ends_with("_hoe") && matches!(b, "dirt" | "grass_block" | "dirt_path") {
        return ItemOnBlock::Till;
    }
    if i.ends_with("_shovel") && matches!(b, "grass_block" | "dirt" | "mycelium" | "podzol") {
        return ItemOnBlock::Path;
    }
    if i.ends_with("_axe") {
        if b.ends_with("_log") || b.ends_with("_wood") || b.ends_with("_stem")
            || b.ends_with("_hyphae") || b == "bamboo_block" {
            if !b.starts_with("stripped_") { return ItemOnBlock::StripLog; }
        }
        if b.contains("copper") { return ItemOnBlock::Scrape; }
    }
    match i {
        "shears" => return ItemOnBlock::ShearsUse,
        "bone_meal" => return ItemOnBlock::BoneMeal,
        "flint_and_steel" => return ItemOnBlock::FlintSteel,
        "fire_charge" => return ItemOnBlock::FireCharge,
        "bucket" if bucket_fill(block_name).is_some() => return ItemOnBlock::BucketFill,
        "glass_bottle" if bottle_fill(block_name).is_some() => return ItemOnBlock::BottleFill,
        "brush" => return ItemOnBlock::BrushUse,
        "ender_eye" => return ItemOnBlock::EnderEye,
        "trial_key" | "ominous_trial_key" => return ItemOnBlock::TrialKey,
        "empty_map" => return ItemOnBlock::MapUse,
        "lead" => return ItemOnBlock::LeadUse,
        _ => {}
    }
    if is_bucket(item_name) && bucket_empty(item_name).is_some() {
        return ItemOnBlock::BucketEmpty;
    }
    if i.ends_with("_dye") || matches!(i, "dye" | "ink_sac" | "glow_ink_sac") {
        if b.contains("sign") { return ItemOnBlock::SignEdit; }
        return ItemOnBlock::DyeUse;
    }
    ItemOnBlock::None
}

/// Air-use (right-click nothing) classification.
pub fn item_air_use(item_name: &str) -> ItemOnBlock {
    match short_name(item_name) {
        "goat_horn" => ItemOnBlock::GoatHorn,
        "spyglass" => ItemOnBlock::Spyglass,
        "wind_charge" => ItemOnBlock::WindCharge,
        "firework_rocket" => ItemOnBlock::Firework,
        "ender_eye" => ItemOnBlock::EnderEye,
        "ominous_bottle" => ItemOnBlock::OminousBottle,
        "empty_map" => ItemOnBlock::MapUse,
        s if s == "bundle" || s.ends_with("_bundle") => ItemOnBlock::BundleUse,
        _ => ItemOnBlock::None,
    }
}

/// Stripped variant name for a log/wood/stem block, if any.
pub fn stripped_variant(block_name: &str) -> Option<String> {
    let b = short_name(block_name);
    if b.starts_with("stripped_") { return None; }
    if b.ends_with("_log") || b.ends_with("_wood") || b.ends_with("_stem")
        || b.ends_with("_hyphae") || b == "bamboo_block" {
        Some(format!("minecraft:stripped_{}", b))
    } else { None }
}

/// Bone-meal targets that actually grow/fertilize in vanilla.
pub fn bone_meal_works(block_name: &str) -> bool {
    let b = short_name(block_name);
    matches!(b, "wheat" | "carrots" | "potatoes" | "beetroot" | "melon_stem"
        | "pumpkin_stem" | "grass_block" | "short_grass" | "tall_grass"
        | "fern" | "sweet_berry_bush" | "cocoa" | "kelp" | "seagrass"
        | "bamboo" | "sugar_cane" | "cactus" | "vine" | "glow_lichen"
        | "moss_block" | "azalea" | "flowering_azalea" | "mangrove_propagule"
        | "torchflower_crop" | "pitcher_crop" | "nether_wart")
        || b.ends_with("_sapling") || b.ends_with("_flower")
        || b.contains("mushroom") || b.contains("coral")
}

/// Cooldowns (ticks) for spammable use items, Bedrock values.
pub fn use_cooldown_ticks(item_name: &str) -> i64 {
    match short_name(item_name) {
        "ender_pearl" => 20,
        "chorus_fruit" => 20,
        "goat_horn" => 140,
        "wind_charge" => 10,
        "shield" => 5,
        _ => 0,
    }
}

/// Totem of undying rescue: health set to 1, Regen II 40s,
/// Absorption II 5s, Fire Resistance 40s (Bedrock).
pub fn totem_effects() -> &'static [FoodEffect] {
    FX_TOTEM
}

/// Axe-scrape result for copper: waxed -> unwaxed, else one
/// oxidation stage down (oxidized -> weathered -> exposed -> plain).
pub fn scraped_variant(block_name: &str) -> Option<String> {
    let b = short_name(block_name);
    if !b.contains("copper") { return None; }
    if let Some(rest) = b.strip_prefix("waxed_") {
        return Some(format!("minecraft:{}", rest));
    }
    for (from, to) in [("oxidized_", "weathered_"),
                       ("weathered_", "exposed_"), ("exposed_", "")] {
        if let Some(rest) = b.strip_prefix(from) {
            return Some(format!("minecraft:{}{}", to, rest));
        }
    }
    None
}

/// Composter fill chance (vanilla tiers 30/50/65/85/100%).
pub fn compost_chance(item_name: &str) -> Option<f64> {
    let s = short_name(item_name);
    Some(match s {
        "beetroot_seeds" | "dried_kelp" | "glow_berries" | "grass"
        | "short_grass" | "kelp" | "melon_seeds" | "pumpkin_seeds"
        | "seagrass" | "sweet_berries" | "wheat_seeds" | "moss_carpet"
        | "hanging_roots" | "leaf_litter" => 0.30,
        "cactus" | "dried_kelp_block" | "flowering_azalea_leaves"
        | "melon_slice" | "nether_sprouts" | "sugar_cane" | "tall_grass"
        | "twisting_vines" | "vine" | "weeping_vines" => 0.50,
        "apple" | "azalea" | "beetroot" | "big_dripleaf" | "carrot"
        | "cocoa_beans" | "fern" | "large_fern" | "lily_pad" | "melon"
        | "moss_block" | "mushroom_stem" | "nether_wart" | "potato"
        | "pumpkin" | "carved_pumpkin" | "sea_pickle" | "shroomlight"
        | "spore_blossom" | "wheat" => 0.65,
        "baked_potato" | "bread" | "cookie" | "flowering_azalea"
        | "hay_block" | "nether_wart_block" | "warped_wart_block"
        | "brown_mushroom_block" | "red_mushroom_block" => 0.85,
        "cake" | "pumpkin_pie" => 1.0,
        _ if s.ends_with("_leaves") || s.ends_with("_sapling")
            || s.ends_with("_flower") || s.contains("mushroom") => 0.30,
        _ => return None,
    })
}

/// Bedrock dye colour index (sheep/collar/shulker): white 0 .. black 15
/// in the wool order used by entities::SHEEP_COLORS.
pub fn dye_color_index(item_name: &str) -> Option<i32> {
    let s = short_name(item_name);
    let color = s.strip_suffix("_dye").unwrap_or(s);
    Some(match color {
        "white" => 0, "orange" => 1, "magenta" => 2,
        "light_blue" => 3, "yellow" => 4, "lime" => 5, "pink" => 6,
        "gray" => 7, "light_gray" => 8, "cyan" => 9, "purple" => 10,
        "blue" => 11, "brown" => 12, "green" => 13, "red" => 14,
        "black" => 15, "ink_sac" => 15, "bone_meal" => 0,
        _ => return None,
    })
}

/// Armor set summary for a full set check / HUD.
pub fn armor_set_points(pieces: &[&str]) -> (i32, f64) {
    let mut points = 0;
    let mut toughness = 0.0;
    for p in pieces {
        if let Some((_, pts)) = crate::inventory::armor_info(p) {
            points += pts;
            toughness += crate::inventory::gameplay::armor_toughness(p);
        }
    }
    (points, toughness)
}


// Hard vanilla item rules (Horizon reference, Bedrock values).
pub fn shield_disable_ticks(attacker_item: &str) -> i64 {
    if attacker_item.ends_with("_axe") { 100 } else { 0 }
}
pub fn impaling_bonus(level: i32, target_in_water_or_rain: bool) -> f64 {
    if target_in_water_or_rain { 2.5 * level as f64 } else { 0.0 }
}
pub fn loyalty_return_ticks(level: i32, distance: f64) -> i64 {
    if level <= 0 { return -1; }
    ((distance / (0.05 * level as f64)).ceil() as i64).max(1)
}
pub fn sweeping_damage(main_damage: f64, level: i32) -> f64 {
    if level <= 0 { 1.0 } else { 1.0 + main_damage * level as f64 / (level as f64 + 1.0) }
}

// ---------------------------------------------------------------------------
// Worker-3 additions (2026-12-15): mechanics that were GAP in
// VANILLA_GAPS.md after 0.6.1 wiring. Pure logic, Bedrock 1.21.50
// values; server.rs hooks are listed in PARALLEL_NOTES.md. No Horizon
// code copied in this pass (clone unavailable/blocked); table shape
// attribution in the file header still applies.
// ---------------------------------------------------------------------------

/// Absorption pool: 4 HP per level (I=4 .. IV=16). Granting does not
/// stack below the current pool (vanilla takes the max), damage eats
/// the pool before health. Returns (new_pool, damage_to_health).
pub fn absorption_pool(amplifier: i32) -> f64 { 4.0 * (amplifier.max(0) + 1) as f64 }
pub fn grant_absorption(current: f64, amplifier: i32) -> f64 {
    current.max(absorption_pool(amplifier))
}
pub fn damage_through_absorption(pool: f64, damage: f64) -> (f64, f64) {
    let absorbed = pool.min(damage.max(0.0));
    (pool - absorbed, damage.max(0.0) - absorbed)
}

/// Suspicious stew effect by flower used (Bedrock 1.21.50
/// durations; wave-2 corrected +1 s drift and added eyeblossom:
/// open = Blindness 7 s Bedrock, closed = Nausea 7 s).
pub fn suspicious_stew_effect(flower: &str) -> Option<FoodEffect> {
    Some(match short_name(flower) {
        "allium" => fe("fire_resistance", 0, 3, 1.0),
        "azure_bluet" | "open_eyeblossom" => {
            fe("blindness", 0, 7, 1.0)
        }
        "closed_eyeblossom" => fe("nausea", 0, 7, 1.0),
        "blue_orchid" | "dandelion" => FoodEffect {
            effect: "saturation",
            amplifier: 0,
            duration_ticks: 6, // 0.3 s Bedrock
            chance: 1.0,
        },
        "cornflower" => fe("jump_boost", 0, 5, 1.0),
        "lily_of_the_valley" => fe("poison", 0, 11, 1.0),
        "oxeye_daisy" => fe("regeneration", 0, 7, 1.0),
        "poppy" => fe("night_vision", 0, 5, 1.0),
        "tulip" | "red_tulip" | "orange_tulip" | "white_tulip"
        | "pink_tulip" => fe("weakness", 0, 7, 1.0),
        "wither_rose" => fe("wither", 0, 7, 1.0),
        "torchflower" => fe("night_vision", 0, 5, 1.0),
        _ => return None,
    })
}

/// Item used on a mob (right-click entity) classification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemOnEntity {
    NameTag, Lead, Saddle, HorseArmor, WolfArmor, Dye, Shear,
    Milk, Feed, Breed, Tame, BucketCatch, CarrotStick, None,
}
pub fn item_on_entity(item_name: &str, mob_name: &str) -> ItemOnEntity {
    let i = short_name(item_name);
    let m = short_name(mob_name);
    match i {
        "name_tag" => return ItemOnEntity::NameTag,
        "lead" => return ItemOnEntity::Lead,
        "saddle" if matches!(m, "horse" | "donkey" | "mule" | "pig"
            | "strider" | "camel") => return ItemOnEntity::Saddle,
        "bucket" if matches!(m, "cow" | "mooshroom" | "goat") =>
            return ItemOnEntity::Milk,
        "bucket" if bucket_fill(mob_name).is_some() =>
            return ItemOnEntity::BucketCatch,
        "shears" if matches!(m, "sheep" | "mooshroom" | "snow_golem"
            | "bogged") => return ItemOnEntity::Shear,
        "carrot_on_a_stick" if m == "pig" => return ItemOnEntity::CarrotStick,
        "warped_fungus_on_a_stick" if m == "strider" =>
            return ItemOnEntity::CarrotStick,
        _ => {}
    }
    if i.ends_with("_horse_armor") && m == "horse" {
        return ItemOnEntity::HorseArmor;
    }
    if i == "wolf_armor" && m == "wolf" { return ItemOnEntity::WolfArmor; }
    if dye_color_index(item_name).is_some()
        && matches!(m, "sheep" | "wolf" | "cat") {
        return ItemOnEntity::Dye;
    }
    if (m == "wolf" && i == "bone") || (m == "cat" && matches!(i, "cod" | "salmon"))
        || (m == "parrot" && matches!(i, "wheat_seeds" | "melon_seeds"
            | "pumpkin_seeds" | "beetroot_seeds" | "torchflower_seeds"
            | "pitcher_pod")) {
        return ItemOnEntity::Tame;
    }
    ItemOnEntity::None
}

/// 072: item-on-entity actions that do not fit [`ItemOnEntity`]
/// without breaking server.rs's exhaustive match (adding a variant
/// is a server.rs edit). Returns a stable action name; the logic
/// lives in `entities::interact_mob`, server hook in
/// PARALLEL_NOTES 072-mob-items.
pub fn entity_interact_extra(item_name: &str, mob_name: &str)
    -> Option<&'static str>
{
    let i = short_name(item_name);
    let m = short_name(mob_name);
    match (i, m) {
        ("brush", "armadillo") => Some("brush_scute"),
        ("bowl", "mooshroom") => Some("mooshroom_stew"),
        (_, "llama") | (_, "trader_llama")
            if i.ends_with("_carpet") => Some("llama_carpet"),
        ("glass_bottle", "cow") => None, // no vanilla action
        _ => None,
    }
}

/// 072: environmental block damage for a mob standing in / on a
/// block (vanilla values; Pumpkin block-collision behaviour used
/// as reference only, GPL — no code copied). Returns
/// (damage, cause, interval_ticks). `moving` gates sweet berry
/// bush (only hurts while moving through it). Fire/lava are
/// handled by the fire-tick path, not here. Powder snow freezing
/// is a timer, not instant damage (see entities freeze_ticks).
pub fn block_contact_damage(block_name: &str, moving: bool)
    -> Option<(f64, &'static str, u64)>
{
    match short_name(block_name) {
        // Cactus: 1 damage on contact (invuln frames throttle).
        "cactus" => Some((1.0, "cactus", 10)),
        "sweet_berry_bush" if moving => {
            Some((1.0, "sweet_berry_bush", 10))
        }
        // Magma block: 1 damage per second standing on it
        // (sneaking / Frost Walker exempt — mobs do neither;
        // fire-immune mobs exempt in entities).
        "magma_block" => Some((1.0, "magma", 20)),
        // Campfire 1, soul campfire 2, per second-ish contact.
        "campfire" => Some((1.0, "campfire", 20)),
        "soul_campfire" => Some((2.0, "campfire", 20)),
        // Wither rose: wither effect is applied by entities;
        // contact itself is the effect, no instant damage.
        _ => None,
    }
}

/// Bundle: 64 weight units; an item costs 64/max_stack per piece
/// (shulker box = full bundle). Returns pieces that fit.
pub fn bundle_weight_per_piece(max_stack: i32) -> i32 {
    if max_stack <= 0 { 64 } else { (64 / max_stack).max(1) }
}
pub fn bundle_fits(current_weight: i32, item_name: &str,
                   max_stack: i32, count: i32) -> i32 {
    if short_name(item_name).ends_with("shulker_box") {
        return if current_weight == 0 && count > 0 { 1 } else { 0 };
    }
    let per = bundle_weight_per_piece(max_stack);
    ((64 - current_weight).max(0) / per).min(count.max(0))
}

/// Elytra glide step (vanilla-ish): pitch steers speed<->height,
/// gravity 0.08/tick mostly cancelled while gliding, drag 0.99/0.98.
/// Input/output velocity blocks/tick, look = unit vector.
pub fn elytra_glide_step(vel: (f64, f64, f64), look: (f64, f64, f64))
    -> (f64, f64, f64)
{
    let horiz = (look.0 * look.0 + look.2 * look.2).sqrt().max(1e-6);
    let speed_h = (vel.0 * vel.0 + vel.2 * vel.2).sqrt();
    let mut vx = vel.0 * 0.99;
    let mut vz = vel.2 * 0.99;
    // Diving converts height to horizontal speed, climbing bleeds it.
    let lift = -look.1 * 0.04;
    if horiz > 0.0 && speed_h > 0.0 {
        vx += look.0 / horiz * lift * speed_h.max(0.1);
        vz += look.2 / horiz * lift * speed_h.max(0.1);
    }
    let vy = (vel.1 * 0.98 - 0.08 + look.1.abs() * 0.04).max(-1.5);
    (vx, vy, vz)
}
/// Firework rocket boost while gliding: accelerate toward look.
pub fn firework_boost(vel: (f64, f64, f64), look: (f64, f64, f64),
                      flight_duration: i32) -> (f64, f64, f64) {
    let power = 0.5 + 0.25 * flight_duration.clamp(1, 3) as f64;
    (vel.0 + look.0 * power, vel.1 + look.1 * power,
     vel.2 + look.2 * power)
}
pub const ELYTRA_DURABILITY: i64 = 432;

/// Lingering potion cloud: radius 3 shrinking to 0 over 30s, applies
/// every 5 ticks to entities inside, instant effects once on entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LingeringCloud {
    pub radius: f64,
    pub ticks_left: i64,
    pub age: i64,
}
impl LingeringCloud {
    pub fn new() -> Self {
        Self { radius: LINGERING_RADIUS, ticks_left: LINGERING_TICKS, age: 0 }
    }
    /// Advance one tick; true when effects should (re)apply now.
    pub fn tick(&mut self) -> bool {
        if self.ticks_left <= 0 { return false; }
        self.ticks_left -= 1;
        self.age += 1;
        self.radius = (LINGERING_RADIUS
            * self.ticks_left as f64 / LINGERING_TICKS as f64).max(0.0);
        self.age % 5 == 0
    }
    pub fn contains(&self, dist: f64) -> bool {
        self.ticks_left > 0 && dist <= self.radius
    }
}

/// Crossbow / arrow rules: multishot fires 3 (only centre pickup-able),
/// piercing passes through level+1 entities, tipped arrow carries the
/// potion at 1/8 duration, infinity arrows are not pickup-able.
pub fn crossbow_projectiles(multishot: bool) -> i32 {
    if multishot { 3 } else { 1 }
}
pub fn piercing_max_hits(piercing_level: i32) -> i32 {
    1 + piercing_level.max(0)
}
pub fn arrow_pickupable(infinity: bool, multishot_side: bool,
                        creative: bool) -> bool {
    !infinity && !multishot_side && !creative
}
pub fn tipped_arrow_effect(aux: u32) -> Option<(PotionDef, i64)> {
    let def = potion_kind_from_aux(aux).and_then(potion_def)?;
    Some((def, potion_duration_ticks(&def, PotionForm::TippedArrow)))
}

// --- Redstone basics: propagation, piston, dispenser ------------------

pub type BlockCoord = (i32, i32, i32);
const DIRS6: [BlockCoord; 6] = [(1,0,0),(-1,0,0),(0,1,0),(0,-1,0),(0,0,1),(0,0,-1)];

/// Wire power map: BFS from powered sources through wire cells,
/// decaying 1 per wire (vanilla). Sources not on wire still power
/// adjacent wire at full strength; result only contains wire cells
/// with power > 0.
pub fn propagate_wire(
    sources: &[(BlockCoord, i32)],
    wires: &std::collections::HashSet<BlockCoord>,
) -> std::collections::HashMap<BlockCoord, i32> {
    use std::collections::{HashMap, VecDeque};
    let mut power: HashMap<BlockCoord, i32> = HashMap::new();
    let mut queue: VecDeque<(BlockCoord, i32)> = VecDeque::new();
    for (pos, strength) in sources {
        let s = (*strength).clamp(0, 15);
        if s == 0 { continue; }
        if wires.contains(pos) {
            queue.push_back((*pos, s));
        } else {
            for d in DIRS6 {
                let n = (pos.0 + d.0, pos.1 + d.1, pos.2 + d.2);
                if wires.contains(&n) { queue.push_back((n, s)); }
            }
        }
    }
    while let Some((pos, s)) = queue.pop_front() {
        if power.get(&pos).copied().unwrap_or(0) >= s { continue; }
        power.insert(pos, s);
        if s <= 1 { continue; }
        for d in DIRS6 {
            let n = (pos.0 + d.0, pos.1 + d.1, pos.2 + d.2);
            if wires.contains(&n)
                && power.get(&n).copied().unwrap_or(0) < s - 1 {
                queue.push_back((n, s - 1));
            }
        }
    }
    power
}

/// Blocks a piston cannot move (vanilla immovable set, Bedrock).
pub fn piston_immovable(block_name: &str) -> bool {
    let s = short_name(block_name);
    matches!(s, "bedrock" | "obsidian" | "crying_obsidian"
        | "reinforced_deepslate" | "end_portal_frame" | "end_portal"
        | "nether_portal" | "command_block" | "chain_command_block"
        | "repeating_command_block" | "structure_block" | "barrier"
        | "light_block" | "jigsaw" | "spawner" | "mob_spawner"
        | "enchanting_table" | "ender_chest" | "respawn_anchor"
        | "lodestone" | "crafter")
        || s.ends_with("shulker_box") || s.contains("piston")
        && s.contains("extended")
}
/// Blocks destroyed (dropped) instead of pushed.
pub fn piston_breakable(block_name: &str) -> bool {
    let s = short_name(block_name);
    matches!(s, "torch" | "soul_torch" | "redstone_torch" | "lever"
        | "tripwire" | "cobweb" | "flower_pot" | "sugar_cane"
        | "bamboo" | "cactus" | "melon" | "pumpkin" | "carved_pumpkin")
        || s.ends_with("_button") || s.ends_with("_pressure_plate")
        || s.ends_with("_sapling") || s.ends_with("_flower")
        || s.ends_with("_carpet") || s.ends_with("_rail")
        || s == "redstone_wire" || s == "snow_layer"
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PistonMove {
    /// Cells whose block moves one step in `dir`, front-to-back order
    /// is the caller's apply order (apply reversed to avoid overwrite).
    pub moved: Vec<BlockCoord>,
    pub destroyed: Vec<BlockCoord>,
}
/// Compute a piston push: up to 12 blocks, fails (None) on immovable
/// or >12. `block_at` returns None/"air" for empty. Glazed terracotta
/// is not pulled by sticky pistons (see piston_pullable).
pub fn piston_push(
    head: BlockCoord, dir: BlockCoord,
    block_at: &dyn Fn(BlockCoord) -> Option<String>,
) -> Option<PistonMove> {
    let mut moved = Vec::new();
    let mut destroyed = Vec::new();
    let mut cur = (head.0 + dir.0, head.1 + dir.1, head.2 + dir.2);
    loop {
        match block_at(cur) {
            None => break,
            Some(name) if short_name(&name) == "air" => break,
            Some(name) if piston_breakable(&name) => {
                destroyed.push(cur);
                break;
            }
            Some(name) if piston_immovable(&name) => return None,
            Some(_) => {
                moved.push(cur);
                if moved.len() > 12 { return None; }
                cur = (cur.0 + dir.0, cur.1 + dir.1, cur.2 + dir.2);
            }
        }
    }
    Some(PistonMove { moved, destroyed })
}
pub fn piston_pullable(block_name: &str) -> bool {
    !piston_immovable(block_name) && !piston_breakable(block_name)
        && !short_name(block_name).contains("glazed_terracotta")
}

/// What a dispenser does with an item (dropper always just drops).
/// Wave-2 (wiki W86): Bedrock dispenser fires after a 4-tick delay
/// on a C-tick, inputs during the delay are ignored; trident is
/// thrown (Bedrock only), glass bottle fills, glowstone charges a
/// respawn anchor, honeycomb waxes copper, water bottle makes mud,
/// brush brushes an armadillo, shulker box is placed as a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispenserAction {
    ShootArrow, ShootFirework, ThrowPotion, ThrowEggSnowball,
    ThrowXpBottle, ThrowWindCharge, Ignite, PlaceFluid, ScoopFluid,
    Bonemeal, Shear, EquipArmor, PlaceBoatMinecart, SpawnMob,
    UseBucketOnMob, DropItem,
    ThrowTrident, FillBottle, ChargeRespawnAnchor, WaxCopper,
    MakeMud, BrushArmadillo, PlaceShulkerBox,
}
pub const DISPENSER_DELAY_TICKS: u64 = 4;
pub fn dispenser_action(item_name: &str) -> DispenserAction {
    let s = short_name(item_name);
    match s {
        "arrow" | "tipped_arrow" | "spectral_arrow" =>
            DispenserAction::ShootArrow,
        "firework_rocket" => DispenserAction::ShootFirework,
        "splash_potion" | "lingering_potion" =>
            DispenserAction::ThrowPotion,
        "egg" | "snowball" => DispenserAction::ThrowEggSnowball,
        "experience_bottle" => DispenserAction::ThrowXpBottle,
        "wind_charge" => DispenserAction::ThrowWindCharge,
        "flint_and_steel" | "fire_charge" => DispenserAction::Ignite,
        "water_bucket" | "lava_bucket" | "powder_snow_bucket"
        | "cod_bucket" | "salmon_bucket" | "tropical_fish_bucket"
        | "pufferfish_bucket" | "axolotl_bucket" | "tadpole_bucket" =>
            DispenserAction::PlaceFluid,
        "bucket" => DispenserAction::ScoopFluid,
        "bone_meal" => DispenserAction::Bonemeal,
        "shears" => DispenserAction::Shear,
        "trident" => DispenserAction::ThrowTrident, // Bedrock only
        "glass_bottle" => DispenserAction::FillBottle,
        "glowstone" => DispenserAction::ChargeRespawnAnchor,
        "honeycomb" => DispenserAction::WaxCopper,
        "brush" => DispenserAction::BrushArmadillo,
        "tnt" => DispenserAction::SpawnMob, // primed TNT entity
        _ if s.ends_with("shulker_box") =>
            DispenserAction::PlaceShulkerBox,
        _ if s.ends_with("_spawn_egg") => DispenserAction::SpawnMob,
        _ if s.ends_with("_boat") || s.ends_with("_minecart")
            || s == "minecart" => DispenserAction::PlaceBoatMinecart,
        _ if crate::inventory::armor_info(item_name).is_some()
            || s == "elytra" || s == "carved_pumpkin"
            || s == "saddle" || s == "wolf_armor"
            || s.ends_with("_horse_armor")
            || s.ends_with("_head") || s.ends_with("_skull") =>
            DispenserAction::EquipArmor,
        _ => DispenserAction::DropItem,
    }
}

/// Observer pulse 2 ticks; target block signal scales with hit
/// accuracy 0..1 (centre = 15); tripwire/plate already covered above.
pub const OBSERVER_PULSE_TICKS: i64 = 2;
pub fn target_signal(accuracy: f64) -> i32 {
    (accuracy.clamp(0.0, 1.0) * 15.0).round() as i32
}
/// Adapted from Horizon (horizon-rust/horizon HEAD, LGPL-3.0-or-later)
/// `crates/horizon-client/src/game/items/glide_wear.rs`
/// (`gliding_slots`/`canGlideUsing`): elytra glides from chest slot
/// (Bedrock also accepts it held only for equip, so hands return
/// false here; Horizon's Java check includes both hands).
pub fn can_glide_using(item_name: &str, slot: &str) -> bool {
    short_name(item_name) == "elytra" && slot == "chest"
}
/// Adapted from Horizon `.../game/items/bundles.rs`
/// (`ScrollWheelHandler::next_selection`, LGPL-3.0-or-later):
/// wheel over a bundle cycles the selected shown item, wrapping;
/// -1 = no selection when nothing is shown.
pub fn bundle_next_selection(selected: i32, shown: i32, wheel: f64) -> i32 {
    if shown <= 0 { return -1; }
    let step = if wheel > 0.0 { -1 } else if wheel < 0.0 { 1 } else { 0 };
    (selected + step).rem_euclid(shown)
}

/// TNT primed by redstone/flint: 80-tick fuse, power 4 (Bedrock).
pub const TNT_FUSE_TICKS: i64 = 80;
pub const TNT_POWER: f64 = 4.0;


// ---------------------------------------------------------------------------
// 0.7.0 additions: mining enchants, weapon details, armor stand, rails
// (docs/gaps-070/items-redstone.md §1-§4). Pure logic for server.rs to
// wire; Horizon (LGPL-3.0-or-later) table shape adapted from
// crates/horizon-items/src/{mining,durability}.rs and
// crates/horizon-world/src/level/rails.rs, Bedrock values throughout.
// Pumpkin (GPL-3.0) behaviour reference only, no code copied.
// ---------------------------------------------------------------------------

/// Everything that modifies break speed besides the tool itself.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MiningContext {
    pub efficiency: i32,
    /// Haste amplifier+1 (0 = none).
    pub haste: i32,
    /// Mining Fatigue amplifier+1 (0 = none).
    pub mining_fatigue: i32,
    pub underwater: bool,
    pub aqua_affinity: bool,
    pub airborne: bool,
}

/// Vanilla dig-speed multiplier over the tool's base mining speed.
/// Efficiency adds level²+1 (only with the correct tool), Haste
/// +20%/level, Mining Fatigue ×0.3^level (Bedrock), underwater ÷5
/// unless Aqua Affinity, airborne ÷5. `tool_speed` is the correct-
/// tool speed or 1.0 for hand/wrong tool.
pub fn dig_speed(tool_speed: f64, correct_tool: bool,
                 ctx: &MiningContext) -> f64 {
    let mut speed = tool_speed;
    if correct_tool && ctx.efficiency > 0 {
        speed += crate::inventory::gameplay::efficiency_bonus(
            ctx.efficiency);
    }
    if ctx.haste > 0 {
        speed *= 1.0 + 0.2 * ctx.haste as f64;
    }
    if ctx.mining_fatigue > 0 {
        speed *= 0.3f64.powi(ctx.mining_fatigue);
    }
    if ctx.underwater && !ctx.aqua_affinity {
        speed /= 5.0;
    }
    if ctx.airborne {
        speed /= 5.0;
    }
    speed
}

/// Seconds to break: hardness×1.5/speed with harvestable tool,
/// hardness×5/speed without (vanilla). 0 hardness = instant.
pub fn break_time_seconds(hardness: f64, speed: f64,
                          can_harvest: bool) -> f64 {
    if hardness <= 0.0 { return 0.0; }
    let factor = if can_harvest { 1.5 } else { 5.0 };
    hardness * factor / speed.max(0.01)
}

/// Silk Touch drop for blocks whose normal drop differs / is absent.
/// `None` = silk touch changes nothing (use normal drops).
pub fn silk_touch_drop(block_name: &str) -> Option<String> {
    let s = short_name(block_name);
    let item = match s {
        "grass_block" | "mycelium" | "podzol" => s,
        "stone" => "stone", // normal drop is cobblestone
        "glass" | "tinted_glass" => s,
        s if s.ends_with("_stained_glass")
            || s.ends_with("_stained_glass_pane") => s,
        "ice" | "packed_ice" | "blue_ice" => s,
        "snow_layer" => "snow_layer",
        "glowstone" => "glowstone",
        "sea_lantern" => "sea_lantern",
        "melon" => "melon",
        "bookshelf" => "bookshelf",
        "campfire" | "soul_campfire" => s,
        "bee_nest" | "beehive" => s,
        "sculk" | "sculk_catalyst" | "sculk_sensor"
        | "calibrated_sculk_sensor" | "sculk_shrieker" => s,
        "amethyst_cluster" | "large_amethyst_bud"
        | "medium_amethyst_bud" | "small_amethyst_bud" => s,
        "budding_amethyst" => return None, // unobtainable even silk
        "turtle_egg" | "sniffer_egg" | "frogspawn" => s,
        "cobweb" => "cobweb",
        "grass" | "short_grass" | "tall_grass" | "fern"
        | "large_fern" | "dead_bush" | "seagrass" => s,
        s if s.ends_with("_leaves") => s,
        s if s.ends_with("_ore") => s, // ore block instead of gems
        "ancient_debris" => s,
        "clay" => "clay",
        "gravel" => "gravel", // no flint gamble
        "mushroom_stem" | "brown_mushroom_block"
        | "red_mushroom_block" => s,
        "chorus_plant" => s,
        "end_stone" => s,
        "rooted_dirt" => s,
        _ => return None,
    };
    Some(format!("minecraft:{}", item))
}

/// Fortune multiplier roll for ore-style drops (vanilla table):
/// level 1: 33% ×2; level 2: 25% ×2, 25% ×3; level 3: 20% each
/// ×2/×3/×4. `roll` in 0..1.
pub fn fortune_multiplier(level: i32, roll: f64) -> i32 {
    match level {
        1 => if roll < 1.0 / 3.0 { 2 } else { 1 },
        2 => if roll < 0.25 { 3 } else if roll < 0.5 { 2 } else { 1 },
        3 => {
            if roll < 0.2 { 4 } else if roll < 0.4 { 3 }
            else if roll < 0.6 { 2 } else { 1 }
        }
        _ => 1,
    }
}

/// Enchant-aware block drops for the blocks where Silk Touch /
/// Fortune / growth stage change the result. `None` = fall back to
/// the registry/normal drop table. `growth` = crop growth state,
/// `roll` = 0..1 random for fortune/chance drops.
pub fn block_drops_enchanted(block_name: &str, growth: i32,
                             silk_touch: bool, fortune: i32,
                             roll: f64) -> Option<Vec<(String, i32)>> {
    let s = short_name(block_name);
    if silk_touch {
        if let Some(item) = silk_touch_drop(block_name) {
            return Some(vec![(item, 1)]);
        }
    }
    let mult = fortune_multiplier(fortune, roll);
    let drops: Vec<(&str, i32)> = match s {
        // Ores: fortune multiplies the gem/material.
        "coal_ore" | "deepslate_coal_ore" => vec![("coal", mult)],
        "diamond_ore" | "deepslate_diamond_ore" => {
            vec![("diamond", mult)]
        }
        "emerald_ore" | "deepslate_emerald_ore" => {
            vec![("emerald", mult)]
        }
        "lapis_ore" | "deepslate_lapis_ore" => {
            vec![("lapis_lazuli", (4 + (roll * 5.0) as i32) * mult)]
        }
        "redstone_ore" | "deepslate_redstone_ore"
        | "lit_redstone_ore" => {
            vec![("redstone", (4 + (roll * 2.0) as i32) * mult)]
        }
        "nether_quartz_ore" => vec![("quartz", mult)],
        "nether_gold_ore" => {
            vec![("gold_nugget", (2 + (roll * 5.0) as i32) * mult)]
        }
        "iron_ore" | "deepslate_iron_ore" => vec![("raw_iron", mult)],
        "gold_ore" | "deepslate_gold_ore" => vec![("raw_gold", mult)],
        "copper_ore" | "deepslate_copper_ore" => {
            vec![("raw_copper", (2 + (roll * 4.0) as i32) * mult)]
        }
        "ancient_debris" => vec![("ancient_debris", 1)],
        "glowstone" => {
            vec![("glowstone_dust",
                  (2 + (roll * 3.0) as i32).min(4) * mult.min(2))]
        }
        "sea_lantern" => {
            vec![("prismarine_crystals",
                  (2 + (roll * 3.0) as i32).min(5))]
        }
        "melon" => vec![("melon_slice",
                         (3 + (roll * 5.0) as i32).min(9))],
        "gravel" => {
            // Flint chance 10%, fortune raises it (14/25/100%).
            let chance = match fortune {
                1 => 0.14, 2 => 0.25, 3 => 1.0, _ => 0.10,
            };
            if roll < chance { vec![("flint", 1)] }
            else { vec![("gravel", 1)] }
        }
        "clay" => vec![("clay_ball", 4)],
        "snow_layer" => vec![("snowball", 1)],
        "ice" | "packed_ice" | "blue_ice" | "glass"
        | "tinted_glass" => vec![], // nothing without silk
        "grass_block" | "mycelium" | "podzol" => vec![("dirt", 1)],
        "stone" => vec![("cobblestone", 1)],
        "bookshelf" => vec![("book", 3)],
        "campfire" | "soul_campfire" => vec![("charcoal", 2)],
        // Crops by growth stage; fortune boosts seed counts.
        "wheat" => {
            if growth >= 7 {
                vec![("wheat", 1),
                     ("wheat_seeds",
                      1 + (roll * (2.0 + fortune as f64)) as i32)]
            } else {
                vec![("wheat_seeds", 1)]
            }
        }
        "carrots" => vec![("carrot",
            if growth >= 7 { 1 + (roll * (3.0 + fortune as f64)) as i32 }
            else { 1 })],
        "potatoes" => {
            let mut v = vec![("potato",
                if growth >= 7 {
                    1 + (roll * (3.0 + fortune as f64)) as i32
                } else { 1 })];
            if growth >= 7 && roll < 0.02 {
                v.push(("poisonous_potato", 1));
            }
            v
        }
        "beetroots" | "beetroot" => {
            if growth >= 3 {
                vec![("beetroot", 1),
                     ("beetroot_seeds",
                      1 + (roll * (2.0 + fortune as f64)) as i32)]
            } else {
                vec![("beetroot_seeds", 1)]
            }
        }
        "nether_wart" => vec![("nether_wart",
            if growth >= 3 {
                2 + (roll * (2.0 + fortune as f64)) as i32
            } else { 1 })],
        "cocoa" => vec![("cocoa_beans", if growth >= 2 { 3 } else { 1 })],
        "sweet_berry_bush" => vec![("sweet_berries",
            match growth { 3 => 2 + (roll * 2.0) as i32,
                           2 => 1 + (roll * 2.0) as i32,
                           _ => 0 })],
        "melon_stem" => vec![("melon_seeds", 1)],
        "pumpkin_stem" => vec![("pumpkin_seeds", 1)],
        "tall_grass" | "large_fern" | "grass" | "short_grass"
        | "fern" => {
            let chance = 0.125 + 0.03 * fortune as f64;
            if roll < chance { vec![("wheat_seeds", 1)] } else { vec![] }
        }
        s if s.ends_with("_leaves") => {
            let sapling = s.trim_end_matches("_leaves");
            let sapling_chance = if s.starts_with("jungle") {
                0.025
            } else { 0.05 } + 0.01 * fortune as f64;
            let mut v = Vec::new();
            if roll < sapling_chance {
                v.push((format!("{}_sapling", sapling), 1));
            } else if (s.starts_with("oak") || s.starts_with("dark_oak"))
                && roll < sapling_chance + 0.005 {
                v.push(("apple".to_string(), 1));
            } else if roll < sapling_chance + 0.025 {
                v.push(("stick".to_string(), 1));
            }
            return Some(v.into_iter()
                .map(|(n, c)| (format!("minecraft:{}", n), c)).collect());
        }
        _ => return None,
    };
    Some(drops.into_iter()
        .filter(|(_, c)| *c > 0)
        .map(|(n, c)| (format!("minecraft:{}", n), c)).collect())
}

/// XP orbs from mining (silk touch = none). `roll` picks in range.
pub fn ore_xp(block_name: &str, silk_touch: bool, roll: f64) -> i32 {
    if silk_touch { return 0; }
    let (lo, hi) = match short_name(block_name) {
        "coal_ore" | "deepslate_coal_ore" => (0, 2),
        "diamond_ore" | "deepslate_diamond_ore"
        | "emerald_ore" | "deepslate_emerald_ore" => (3, 7),
        "lapis_ore" | "deepslate_lapis_ore"
        | "nether_quartz_ore" => (2, 5),
        "redstone_ore" | "deepslate_redstone_ore"
        | "lit_redstone_ore" => (1, 5),
        "nether_gold_ore" => (0, 1),
        "sculk" => (1, 1),
        "spawner" | "mob_spawner" => (15, 43),
        _ => return 0,
    };
    lo + ((hi - lo + 1) as f64 * roll.clamp(0.0, 0.999)) as i32
}

/// Bucket fill only from source blocks (liquid_depth 0); flowing
/// water/lava cannot be scooped (infinite-water/dupe fix, §2).
pub fn bucket_fill_source(block_name: &str, liquid_depth: i64)
    -> Option<&'static str> {
    match short_name(block_name) {
        "water" if liquid_depth == 0 => Some("minecraft:water_bucket"),
        "lava" if liquid_depth == 0 => Some("minecraft:lava_bucket"),
        "powder_snow" => Some("minecraft:powder_snow_bucket"),
        _ => None,
    }
}

/// Bone-meal growth jump by crop (vanilla: wheat/carrot/potato
/// +2..5 stages, beetroot +1..2, others +1 stage/step).
pub fn bone_meal_growth_jump(block_name: &str, roll: f64) -> i32 {
    match short_name(block_name) {
        "wheat" | "carrots" | "potatoes" => 2 + (roll * 4.0) as i32,
        "beetroots" | "beetroot" => 1 + (roll * 2.0) as i32,
        "melon_stem" | "pumpkin_stem" | "cocoa"
        | "sweet_berry_bush" | "nether_wart" => 1,
        _ => 0,
    }
}
/// Sapling bone-meal success chance (45% vanilla; azalea/mangrove
/// similar). Mushroom = huge-mushroom attempt.
pub fn bone_meal_sapling_chance(block_name: &str) -> f64 {
    let s = short_name(block_name);
    if s.ends_with("_sapling") || s == "mangrove_propagule"
        || s == "azalea" || s == "flowering_azalea" {
        0.45
    } else if s.contains("mushroom") {
        0.4
    } else {
        0.0
    }
}

/// Hoe till result: coarse/rooted dirt become dirt first.
pub fn till_result(block_name: &str) -> Option<&'static str> {
    Some(match short_name(block_name) {
        "dirt" | "grass_block" | "dirt_path" => "minecraft:farmland",
        "coarse_dirt" | "rooted_dirt" => "minecraft:dirt",
        _ => return None,
    })
}
/// Shovel path result (+ campfire extinguish handled by caller).
pub fn path_result(block_name: &str) -> Option<&'static str> {
    match short_name(block_name) {
        "grass_block" | "dirt" | "mycelium" | "podzol"
        | "coarse_dirt" | "rooted_dirt" => Some("minecraft:dirt_path"),
        _ => None,
    }
}
/// Honeycomb waxing result for copper.
pub fn waxed_variant(block_name: &str) -> Option<String> {
    let s = short_name(block_name);
    if s.contains("copper") && !s.starts_with("waxed_")
        && !s.contains("ore") && !s.contains("raw_") {
        Some(format!("minecraft:waxed_{}", s))
    } else {
        None
    }
}

// --- Weapon details (§3) ---------------------------------------------------

/// Punch (bow) extra knockback per level.
pub fn punch_knockback(level: i32) -> f64 {
    0.6 * level.max(0) as f64
}
/// Flame arrow ignites target for 5s.
pub fn flame_fire_ticks(flame: bool) -> i64 {
    if flame { 100 } else { 0 }
}
/// Which arrow a bow/crossbow consumes: offhand first, then first
/// arrow stack in inventory order (tipped/spectral preserved).
pub fn pick_arrow<'a>(offhand: Option<&'a str>,
                      inventory: &[Option<&'a str>]) -> Option<&'a str> {
    let is_arrow = |n: &str| matches!(short_name(n),
        "arrow" | "tipped_arrow" | "spectral_arrow");
    if let Some(o) = offhand {
        if is_arrow(o) { return Some(o); }
    }
    inventory.iter().flatten().find(|n| is_arrow(n)).copied()
}
/// Crossbow loaded state (vanilla keeps the loaded projectile).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CrossbowLoad {
    pub loaded_item: Option<String>,
    pub charge_ticks: i64,
}
impl CrossbowLoad {
    pub fn is_loaded(&self) -> bool { self.loaded_item.is_some() }
    /// Advance charging; returns true when fully charged & loaded.
    pub fn charge(&mut self, item: &str, quick_charge: i32,
                  ticks: i64) -> bool {
        self.charge_ticks += ticks;
        if self.charge_ticks >= crossbow_charge_ticks(quick_charge) {
            self.loaded_item = Some(item.to_string());
            self.charge_ticks = 0;
            true
        } else {
            false
        }
    }
    pub fn fire(&mut self) -> Option<String> {
        self.loaded_item.take()
    }
}
/// Multishot yaw offsets (degrees): centre + ±10°.
pub fn multishot_yaw_offsets(multishot: bool) -> &'static [f64] {
    if multishot { &[0.0, -10.0, 10.0] } else { &[0.0] }
}
/// Mace enchants: Density +0.5/level per fallen block, Breach
/// ignores 15% armor effectiveness/level, Wind Burst launches the
/// attacker up on smash (velocity by level).
pub fn mace_density_bonus(level: i32, fall_distance: f64) -> f64 {
    if fall_distance <= 1.5 { 0.0 }
    else { 0.5 * level.max(0) as f64 * fall_distance }
}
pub fn breach_armor_factor(level: i32) -> f64 {
    (1.0 - 0.15 * level.max(0) as f64).clamp(0.0, 1.0)
}
pub fn wind_burst_velocity(level: i32) -> f64 {
    match level { 1 => 0.75, 2 => 1.0, 3 => 1.25, _ => 0.0 }
}
/// Channeling: lightning only in thunderstorms with sky access.
pub fn channeling_allowed(level: i32, thundering: bool,
                          sky_visible: bool) -> bool {
    level > 0 && thundering && sky_visible
}
/// Shield durability loss for a blocked hit: floor(dmg)+1 if
/// dmg >= 3, else 0 (vanilla; wave-2 unified with
/// inventory::shield_durability_loss, which already had 0).
pub fn shield_durability_damage(blocked_damage: f64) -> i32 {
    if blocked_damage >= 3.0 {
        blocked_damage.floor() as i32 + 1
    } else {
        0
    }
}
/// Goat horn variant sound by item meta/aux (8 variants).
pub fn goat_horn_sound(meta: u32) -> &'static str {
    match meta % 8 {
        0 => "item.goat_horn.sound.0",
        1 => "item.goat_horn.sound.1",
        2 => "item.goat_horn.sound.2",
        3 => "item.goat_horn.sound.3",
        4 => "item.goat_horn.sound.4",
        5 => "item.goat_horn.sound.5",
        6 => "item.goat_horn.sound.6",
        _ => "item.goat_horn.sound.7",
    }
}

/// Fishing loot: category weights fish 85 / treasure 5 / junk 10,
/// Luck of the Sea shifts +2 treasure, -2 junk per level (open
/// water required for treasure). Returns (item, xp).
pub fn fishing_loot(roll: f64, item_roll: f64, luck_of_the_sea: i32,
                    open_water: bool) -> (&'static str, i32) {
    let treasure_w = if open_water {
        5.0 + 2.0 * luck_of_the_sea as f64
    } else {
        0.0
    };
    let junk_w = (10.0 - 2.0 * luck_of_the_sea as f64).max(0.0);
    let fish_w = 100.0 - treasure_w - junk_w;
    let r = roll.clamp(0.0, 0.999) * 100.0;
    let pick = |table: &[(&'static str, f64)]| -> &'static str {
        let total: f64 = table.iter().map(|(_, w)| w).sum();
        let mut acc = 0.0;
        for (name, w) in table {
            acc += w / total;
            if item_roll < acc { return name; }
        }
        table[table.len() - 1].0
    };
    let xp = 1 + (item_roll * 6.0) as i32;
    if r < fish_w {
        (pick(&[("minecraft:cod", 60.0), ("minecraft:salmon", 25.0),
                ("minecraft:tropical_fish", 2.0),
                ("minecraft:pufferfish", 13.0)]), xp)
    } else if r < fish_w + treasure_w {
        (pick(&[("minecraft:bow", 1.0), ("minecraft:enchanted_book", 1.0),
                ("minecraft:fishing_rod", 1.0),
                ("minecraft:name_tag", 1.0),
                ("minecraft:nautilus_shell", 1.0),
                ("minecraft:saddle", 1.0),
                ("minecraft:lily_pad", 1.0)]), xp)
    } else {
        (pick(&[("minecraft:lily_pad", 17.0), ("minecraft:bowl", 10.0),
                ("minecraft:leather", 10.0),
                ("minecraft:leather_boots", 10.0),
                ("minecraft:rotten_flesh", 10.0),
                ("minecraft:stick", 5.0), ("minecraft:string", 5.0),
                ("minecraft:potion", 10.0),
                ("minecraft:bone", 10.0), ("minecraft:ink_sac", 1.0),
                ("minecraft:tripwire_hook", 10.0)]), xp)
    }
}
/// Lure reduces wait: base 5..30s, -5s/level (min ~1s).
pub fn fishing_wait_ticks(roll: f64, lure: i32) -> i64 {
    let base = 100.0 + roll.clamp(0.0, 1.0) * 500.0;
    (base - 100.0 * lure.max(0) as f64).max(20.0) as i64
}

// --- Armor stand (§4) ------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArmorStandSlot { Helmet, Chestplate, Leggings, Boots,
                          MainHand, OffHand }
/// Bedrock armor-stand poses (sneak + interact cycles).
pub const ARMOR_STAND_POSES: &[&str] = &[
    "default", "no_pose", "solemn", "athena", "brandish", "honor",
    "entertain", "salute", "hero", "riposte", "zombie", "cancan_a",
    "cancan_b",
];
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArmorStandState {
    pub helmet: Option<String>,
    pub chestplate: Option<String>,
    pub leggings: Option<String>,
    pub boots: Option<String>,
    pub main_hand: Option<String>,
    pub off_hand: Option<String>,
    pub pose: usize,
    pub arms: bool,
    pub baseplate: bool,
    pub small: bool,
    pub marker: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub enum ArmorStandAction {
    /// Swap held item with this slot; returns the stand's old item.
    Swap(ArmorStandSlot, Option<String>),
    CyclePose(usize),
    None,
}
impl ArmorStandState {
    pub fn slot_mut(&mut self, slot: ArmorStandSlot)
        -> &mut Option<String> {
        match slot {
            ArmorStandSlot::Helmet => &mut self.helmet,
            ArmorStandSlot::Chestplate => &mut self.chestplate,
            ArmorStandSlot::Leggings => &mut self.leggings,
            ArmorStandSlot::Boots => &mut self.boots,
            ArmorStandSlot::MainHand => &mut self.main_hand,
            ArmorStandSlot::OffHand => &mut self.off_hand,
        }
    }
    /// Right-click logic: sneak = cycle pose; holding armor/held
    /// item = equip into its slot (swap); empty hand = take from
    /// the slot nearest the clicked height (0=feet .. 1=head).
    pub fn interact(&mut self, hand: Option<&str>, sneaking: bool,
                    click_height: f32) -> ArmorStandAction {
        if sneaking {
            self.pose = (self.pose + 1) % ARMOR_STAND_POSES.len();
            return ArmorStandAction::CyclePose(self.pose);
        }
        if let Some(item) = hand {
            let slot = armor_stand_slot_for(item);
            let old = self.slot_mut(slot).replace(item.to_string());
            return ArmorStandAction::Swap(slot, old);
        }
        let slot = if click_height > 1.6 {
            ArmorStandSlot::Helmet
        } else if click_height > 0.9 {
            ArmorStandSlot::Chestplate
        } else if click_height > 0.4 {
            ArmorStandSlot::Leggings
        } else {
            ArmorStandSlot::Boots
        };
        // Prefer a filled slot near the click, else main hand.
        let order = [slot, ArmorStandSlot::MainHand,
                     ArmorStandSlot::OffHand, ArmorStandSlot::Helmet,
                     ArmorStandSlot::Chestplate,
                     ArmorStandSlot::Leggings, ArmorStandSlot::Boots];
        for s in order {
            if self.slot_mut(s).is_some() {
                let old = self.slot_mut(s).take();
                return ArmorStandAction::Swap(s, old);
            }
        }
        ArmorStandAction::None
    }
    /// Breaking drops: the stand item + all equipment.
    pub fn break_drops(&self) -> Vec<String> {
        let mut out = vec!["minecraft:armor_stand".to_string()];
        for item in [&self.helmet, &self.chestplate, &self.leggings,
                     &self.boots, &self.main_hand, &self.off_hand] {
            if let Some(i) = item { out.push(i.clone()); }
        }
        out
    }
}
pub fn armor_stand_slot_for(item_name: &str) -> ArmorStandSlot {
    let s = short_name(item_name);
    if let Some((slot, _)) = crate::inventory::armor_info(item_name) {
        return match slot {
            0 => ArmorStandSlot::Helmet,
            1 => ArmorStandSlot::Chestplate,
            2 => ArmorStandSlot::Leggings,
            _ => ArmorStandSlot::Boots,
        };
    }
    if s == "elytra" || s == "carved_pumpkin"
        || s.ends_with("_head") || s.ends_with("_skull") {
        return if s == "elytra" { ArmorStandSlot::Chestplate }
            else { ArmorStandSlot::Helmet };
    }
    ArmorStandSlot::MainHand
}

// --- Rails (§4) ------------------------------------------------------------

/// Bedrock `rail_direction` from neighbour connections [N,S,W,E]
/// and raised flags. Mirrors `block_tick::rail_direction` for
/// placement-time use before the tick engine is wired: 0 NS, 1 EW,
/// 2 asc E, 3 asc W, 4 asc N, 5 asc S, 6 curve SE, 7 curve SW,
/// 8 curve NW, 9 curve NE. Powered/detector/activator never curve.
pub fn rail_direction_from_neighbors(block_name: &str,
                                     conn: [bool; 4],
                                     raised: [bool; 4],
                                     current: i32) -> i32 {
    let can_curve = short_name(block_name) == "rail";
    let count = conn.iter().filter(|c| **c).count();
    if count == 0 {
        return if matches!(current, 0 | 1) { current } else { 0 };
    }
    for (i, asc) in [(3, 2), (2, 3), (0, 4), (1, 5)] {
        if raised[i] && conn[i] && !raised[[1, 0, 3, 2][i]] {
            return asc;
        }
    }
    if can_curve && count == 2 {
        let curve = match (conn[0], conn[1], conn[2], conn[3]) {
            (false, true, false, true) => Some(6),
            (false, true, true, false) => Some(7),
            (true, false, true, false) => Some(8),
            (true, false, false, true) => Some(9),
            _ => None,
        };
        if let Some(c) = curve { return c; }
    }
    if conn[0] || conn[1] {
        if (conn[2] || conn[3]) && current == 1 { return 1; }
        return 0;
    }
    1
}
/// Powered-rail cart speed step (blocks/tick): powered accelerates
/// toward 0.4 (8 m/s), unpowered brakes hard; empty carts brake
/// faster. Returns new speed along the rail axis.
pub fn powered_rail_speed(speed: f64, powered: bool,
                          has_passenger: bool) -> f64 {
    if powered {
        let dir = if speed < 0.0 { -1.0 } else { 1.0 };
        let boosted = speed.abs() + 0.06;
        dir * boosted.min(0.4)
    } else {
        let brake = if has_passenger { 0.5 } else { 0.2 };
        speed * brake
    }
}
/// Detector rail output while a cart is on it (15), activator rail
/// action on a passing cart.
pub fn detector_rail_signal(cart_on: bool) -> i32 {
    if cart_on { 15 } else { 0 }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivatorAction { None, EjectPassenger, PrimeTnt,
                           IgniteTntCart, DisableHopperCart }
pub fn activator_rail_action(cart_kind: &str, powered: bool)
    -> ActivatorAction {
    if !powered { return ActivatorAction::None; }
    match short_name(cart_kind) {
        "tnt_minecart" => ActivatorAction::PrimeTnt,
        "hopper_minecart" => ActivatorAction::DisableHopperCart,
        "minecart" | "chest_minecart" | "furnace_minecart"
        | "command_block_minecart" => ActivatorAction::EjectPassenger,
        _ => ActivatorAction::None,
    }
}



// ---------------------------------------------------------------------------
// 0.7.1: Horizon mining / cooldowns / bundle, adapted (LGPL-3.0-or-later)
// Source: Horizon (horizon-rust/horizon @ 350c892)
//   crates/horizon-items/src/mining.rs    (destroy_speed/destroy_progress)
//   crates/horizon-items/src/cooldowns.rs (Cooldowns tracker)
//   crates/horizon-items/src/bundle.rs    (Contents weight/insert/remove)
// Adapted to velors' name-based items (no Java component NBT); values and
// formulas are the vanilla ones both editions share. Bedrock harmonisation:
// submerged factor 0.2 without Aqua Affinity, airborne /5 (same as Java).
// ---------------------------------------------------------------------------

/// Horizon `DestroySpeedModifiers`, Bedrock form.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DestroySpeedModifiers {
    /// Efficiency bonus (level^2+1), added only when tool speed > 1.
    pub mining_efficiency: f32,
    /// 1 + 0.2*(haste amplifier+1); conduit power counts as haste.
    pub haste: f32,
    /// 0.3^(fatigue amplifier+1).
    pub mining_fatigue: f32,
    /// 0.2 underwater without Aqua Affinity, else 1.
    pub submerged: f32,
    pub on_ground: bool,
}
impl Default for DestroySpeedModifiers {
    fn default() -> Self {
        Self { mining_efficiency: 0.0, haste: 1.0, mining_fatigue: 1.0,
               submerged: 1.0, on_ground: true }
    }
}
impl DestroySpeedModifiers {
    pub fn from_context(ctx: &MiningContext) -> Self {
        Self {
            mining_efficiency: if ctx.efficiency > 0 {
                (ctx.efficiency * ctx.efficiency + 1) as f32
            } else { 0.0 },
            haste: 1.0 + 0.2 * ctx.haste.max(0) as f32,
            mining_fatigue: 0.3f32.powi(ctx.mining_fatigue.max(0)),
            submerged: if ctx.underwater && !ctx.aqua_affinity {
                0.2
            } else { 1.0 },
            on_ground: !ctx.airborne,
        }
    }
}

/// Horizon `destroy_speed` (Player.getDestroySpeed), verbatim formula.
pub fn destroy_speed(tool_speed: f32, m: &DestroySpeedModifiers) -> f32 {
    let mut speed = tool_speed;
    if speed > 1.0 { speed += m.mining_efficiency; }
    speed *= m.haste;
    speed *= m.mining_fatigue;
    speed *= m.submerged;
    if !m.on_ground { speed /= 5.0; }
    speed
}

/// Horizon `destroy_progress` (BlockBehaviour.getDestroyProgress):
/// share of the block removed per tick. Hardness -1 = unbreakable,
/// 0 = instant (progress >= 1 even airborne, per Horizon tests).
pub fn destroy_progress(hardness: f32, harvest: bool, speed: f32) -> f32 {
    if hardness == -1.0 { return 0.0; }
    if hardness == 0.0 { return 1.0; }
    speed / hardness / if harvest { 30.0 } else { 100.0 }
}

/// Whole ticks to break (ceil of 1/progress); None = never.
pub fn break_ticks(hardness: f32, harvest: bool, speed: f32)
    -> Option<i64>
{
    let p = destroy_progress(hardness, harvest, speed);
    if p <= 0.0 { None } else { Some((1.0 / p).ceil() as i64) }
}

/// Horizon `Cooldowns` (ItemCooldowns): start/end tick per group,
/// percent for the slot shade, expiry list on tick. Group = item name
/// (Bedrock has no cooldown_group component; ender pearl/chorus/horn/
/// wind charge/shield groups are the item itself).
#[derive(Clone, Debug, Default)]
pub struct ItemCooldowns {
    tick_count: i64,
    entries: std::collections::HashMap<String, (i64, i64)>,
}
impl ItemCooldowns {
    pub fn new() -> Self { Self::default() }
    pub fn add(&mut self, item_name: &str, ticks: i64) {
        if ticks > 0 {
            self.entries.insert(short_name(item_name).to_string(),
                (self.tick_count, self.tick_count + ticks));
        }
    }
    /// Start the vanilla cooldown for this item, if it has one.
    pub fn add_vanilla(&mut self, item_name: &str) -> bool {
        let t = use_cooldown_ticks(item_name);
        self.add(item_name, t);
        t > 0
    }
    pub fn percent(&self, item_name: &str) -> f64 {
        match self.entries.get(short_name(item_name)) {
            Some((start, end)) if end > start => {
                ((end - self.tick_count) as f64
                    / (end - start) as f64).clamp(0.0, 1.0)
            }
            _ => 0.0,
        }
    }
    pub fn is_on_cooldown(&self, item_name: &str) -> bool {
        self.percent(item_name) > 0.0
    }
    pub fn remaining(&self, item_name: &str) -> i64 {
        self.entries.get(short_name(item_name))
            .map(|(_, end)| (end - self.tick_count).max(0)).unwrap_or(0)
    }
    /// Advance one tick; returns groups whose cooldown just ended.
    pub fn tick(&mut self) -> Vec<String> {
        self.tick_count += 1;
        let done: Vec<String> = self.entries.iter()
            .filter(|(_, (_, end))| *end <= self.tick_count)
            .map(|(g, _)| g.clone()).collect();
        self.entries.retain(|_, (_, end)| *end > self.tick_count);
        done
    }
    pub fn remove(&mut self, item_name: &str) {
        self.entries.remove(short_name(item_name));
    }
    pub fn is_empty(&self) -> bool { self.entries.is_empty() }
}

/// Vanilla max stack size by item (Bedrock 1.21.50). packets.rs owns
/// the wire value; this is the same table for pure-logic callers
/// (bundle weight, merge checks) so they need not import packets.
pub fn vanilla_max_stack(item_name: &str) -> i32 {
    let s = short_name(item_name);
    if crate::inventory::max_durability(item_name) > 0 { return 1; }
    match s {
        "egg" | "snowball" | "ender_pearl" | "armor_stand"
        | "honey_bottle" | "bucket" => 16,
        "potion" | "splash_potion" | "lingering_potion" | "cake"
        | "saddle" | "totem_of_undying" | "filled_map" | "empty_map"
        | "written_book" | "writable_book" | "enchanted_book"
        | "ominous_bottle" | "trial_key" | "ominous_trial_key"
        | "heavy_core" | "music_disc_5" => 1,
        s if s.ends_with("_bed") || s == "bed" => 1,
        s if s.ends_with("_boat") || s.ends_with("_raft")
            || s.contains("minecart") => 1,
        s if s.ends_with("_sign") || s.ends_with("_banner") => 16,
        s if s.ends_with("_bucket") => 1,
        s if s.starts_with("music_disc_") => 1,
        s if s.ends_with("_spawn_egg") => 64,
        _ => 64,
    }
}

/// Horizon `bundle::Contents`, name-based: weight is exact fractions
/// of 1/max_stack (nested bundle = contents + 1/16, beehive-with-bees
/// and shulker box = full). Insert merges with its kind and moves to
/// the front; remove_one takes the selected stack else the first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BundleContents {
    pub items: Vec<(String, i32)>, // (name, count), front = next out
    pub selected: i32,             // -1 = none
}
impl BundleContents {
    pub fn new() -> Self { Self { items: Vec::new(), selected: -1 } }
    fn piece_weight(name: &str) -> (i128, i128) {
        let s = short_name(name);
        if s.ends_with("shulker_box") || s == "beehive" || s == "bee_nest" {
            return (1, 1);
        }
        if s == "bundle" || s.ends_with("_bundle") {
            return (1, 16); // empty nested bundle; contents added by caller
        }
        (1, vanilla_max_stack(name).max(1) as i128)
    }
    /// Total weight as (numerator, denominator) over a common denom.
    pub fn weight(&self) -> (i128, i128) {
        let mut n: i128 = 0;
        let d: i128 = 64;
        for (name, count) in &self.items {
            let (pn, pd) = Self::piece_weight(name);
            n += pn * (*count as i128) * (d / pd.max(1));
        }
        (n, d)
    }
    pub fn weight_fraction(&self) -> f64 {
        let (n, d) = self.weight();
        n as f64 / d as f64
    }
    pub fn is_full(&self) -> bool { self.weight_fraction() >= 1.0 }
    /// How many of `item_name` still fit.
    pub fn room_for(&self, item_name: &str) -> i32 {
        let (pn, pd) = Self::piece_weight(item_name);
        let (n, d) = self.weight();
        // remaining = 1 - n/d ; pieces = remaining / (pn/pd)
        let rem_num = (d - n).max(0);
        ((rem_num * pd) / (d * pn.max(1))) as i32
    }
    /// Insert up to `count`; returns how many went in. Bundles cannot
    /// go in bundles in Bedrock survival UI except empty (vanilla:
    /// nested bundle allowed only empty in Java; Bedrock same rule
    /// applied here via weight 1/16 + caller passing empty only).
    pub fn try_insert(&mut self, item_name: &str, count: i32) -> i32 {
        if count <= 0 { return 0; }
        let amount = count.min(self.room_for(item_name));
        if amount <= 0 { return 0; }
        let name = if item_name.contains(':') {
            item_name.to_string()
        } else { format!("minecraft:{}", item_name) };
        if let Some(i) = self.items.iter().position(|(n, _)| *n == name) {
            let mut merged = self.items.remove(i);
            merged.1 += amount;
            self.items.insert(0, merged);
        } else {
            self.items.insert(0, (name, amount));
        }
        amount
    }
    pub fn remove_one(&mut self) -> Option<(String, i32)> {
        if self.items.is_empty() { return None; }
        let at = if self.selected >= 0
            && (self.selected as usize) < self.items.len() {
            self.selected as usize
        } else { 0 };
        self.selected = -1;
        Some(self.items.remove(at))
    }
    /// Horizon `shown_count`: full grid shows 11 + "+N".
    pub fn shown_count(&self) -> usize {
        let count = self.items.len();
        let available: usize = if count > 12 { 11 } else { 12 };
        let on_last_row = count % 4;
        let empty = if on_last_row == 0 { 0 } else { 4 - on_last_row };
        count.min(available.saturating_sub(empty))
    }
    /// Fullness bar (width 1..=13, RGB) like Horizon `Contents::bar`.
    pub fn bar(&self) -> Option<(i32, u32)> {
        let (n, d) = self.weight();
        if n <= 0 { return None; }
        let width = (1 + n * 12 / d).min(13) as i32;
        Some((width, if self.is_full() { 0xFF5454 } else { 0x7087FF }))
    }
}

/// Ominous bottle (1.21): drinking grants Bad Omen (trial omen in a
/// trial chamber) for 1h40m at the bottle's level (aux/meta 0..4 =
/// levels I..V). Returns (effect, amplifier, duration_ticks).
pub fn ominous_bottle_effect(meta: u32, in_trial_chamber: bool)
    -> (&'static str, i32, i64)
{
    (if in_trial_chamber { "trial_omen" } else { "bad_omen" },
     meta.min(4) as i32, 100 * 60 * 20)
}

/// Wind charge knockback: explosion-like push, radius 1.5, no damage
/// (Bedrock 1.21). Returns velocity scale at `distance`.
pub fn wind_charge_push(distance: f64) -> f64 {
    if distance >= 1.5 { 0.0 } else { 1.0 - distance / 1.5 }
}

#[cfg(test)]
mod tests_071_horizon {
    use super::*;
    #[test]
    fn mining_matches_horizon_vectors() {
        let ground = DestroySpeedModifiers::default();
        // Horizon mining.rs tests: stone 1.5, fist 150t, tiers below.
        assert_eq!(break_ticks(1.5, false, destroy_speed(1.0, &ground)),
                   Some(150));
        for (speed, expected) in [(2.0,23),(4.0,12),(6.0,8),(8.0,6),
                                  (9.0,5),(12.0,4)] {
            assert_eq!(break_ticks(1.5, true, destroy_speed(speed, &ground)),
                       Some(expected), "speed {speed}");
        }
        // Efficiency V on diamond pick: stone in 2 ticks; fist gains 0.
        let eff = DestroySpeedModifiers { mining_efficiency: 26.0,
                                          ..ground };
        assert_eq!(destroy_speed(1.0, &eff), 1.0);
        assert_eq!(break_ticks(1.5, true, destroy_speed(8.0, &eff)),
                   Some(2));
        // Underwater + airborne = 25x slower; bedrock never; torch instant.
        let swim = DestroySpeedModifiers { submerged: 0.2,
                                           on_ground: false, ..ground };
        assert_eq!(destroy_speed(8.0, &swim), 8.0 * 0.2 / 5.0);
        assert_eq!(break_ticks(-1.0, true, 100.0), None);
        assert_eq!(break_ticks(0.0, true, 0.2), Some(1));
    }
    #[test]
    fn cooldowns_and_bundle() {
        let mut c = ItemCooldowns::new();
        assert!(c.add_vanilla("minecraft:ender_pearl"));
        assert_eq!(c.percent("ender_pearl"), 1.0);
        for _ in 0..10 { assert!(c.tick().is_empty()); }
        assert_eq!(c.percent("minecraft:ender_pearl"), 0.5);
        for _ in 0..9 { c.tick(); }
        assert!(c.is_on_cooldown("ender_pearl"));
        assert_eq!(c.tick(), vec!["ender_pearl".to_string()]);
        assert!(c.is_empty());

        let mut b = BundleContents::new();
        assert_eq!(b.try_insert("minecraft:stone", 64), 64);
        assert!(b.is_full());
        assert_eq!(b.try_insert("minecraft:dirt", 1), 0);
        assert_eq!(b.remove_one(), Some(("minecraft:stone".into(), 64)));
        // 16-stack items weigh 4x; merge moves to front.
        assert_eq!(b.try_insert("minecraft:egg", 8), 8); // half bundle
        assert_eq!(b.try_insert("minecraft:stone", 10), 10);
        assert_eq!(b.items[0].0, "minecraft:stone");
        assert_eq!(b.try_insert("minecraft:egg", 8), 5); // 22 weight left / 4
        assert_eq!(b.try_insert("minecraft:dirt", 1), 1); // 62/64 used
        assert_eq!(vanilla_max_stack("minecraft:ender_pearl"), 16);
        assert_eq!(vanilla_max_stack("minecraft:diamond_sword"), 1);
        assert_eq!(vanilla_max_stack("minecraft:stone"), 64);
        assert_eq!(ominous_bottle_effect(2, true).0, "trial_omen");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::registry;

    #[test]
    fn items_food_table_complete() {
        // Every gameplay-classified food has a def, and vice versa.
        for name in ["apple","baked_potato","beef","beetroot","beetroot_soup",
            "bread","carrot","chorus_fruit","cooked_beef","cooked_chicken",
            "cooked_cod","cooked_mutton","cooked_porkchop","cooked_rabbit",
            "cooked_salmon","cookie","dried_kelp","enchanted_golden_apple",
            "glow_berries","golden_apple","golden_carrot","honey_bottle",
            "melon_slice","mushroom_stew","mutton","poisonous_potato",
            "porkchop","potato","pufferfish","pumpkin_pie","rabbit",
            "rabbit_stew","rotten_flesh","salmon","spider_eye",
            "suspicious_stew","sweet_berries","tropical_fish","chicken",
            "cod","milk_bucket"] {
            let full = format!("minecraft:{}", name);
            assert!(food_def(&full).is_some(), "missing food {}", name);
            assert!(registry().item_by_name.contains_key(&full), "unregistered {}", name);
        }
        let kelp = food_def("minecraft:dried_kelp").unwrap();
        assert_eq!(kelp.eat_ticks, 16);
        let stew = food_def("minecraft:rabbit_stew").unwrap();
        assert_eq!(stew.returns, Some("minecraft:bowl"));
        assert_eq!(apply_food(18.0, 0.0, &stew), (20.0, 12.0));
        assert!(!can_eat("minecraft:bread", 20.0, 0));
        assert!(can_eat("minecraft:golden_apple", 20.0, 0));
        let milk = food_def("minecraft:milk_bucket").unwrap();
        assert!(milk.clears_all_effects);
    }

    #[test]
    fn items_potion_table_and_brewing() {
        assert!(POTIONS.len() >= 44);
        let swift = potion_def("swiftness").unwrap();
        assert_eq!(swift.duration_ticks, 3600);
        assert_eq!(potion_duration_ticks(&swift, PotionForm::Lingering), 900);
        assert_eq!(potion_duration_ticks(&swift, PotionForm::TippedArrow), 450);
        assert_eq!(brew_modifier("swiftness", "minecraft:redstone"), Some("long_swiftness"));
        // Extended/enhanced are mutually exclusive (072-wave2-A):
        // glowstone on a long potion does nothing; strong comes
        // from the base potion.
        assert_eq!(brew_modifier("long_swiftness", "minecraft:glowstone_dust"), None);
        assert_eq!(brew_modifier("swiftness", "minecraft:glowstone_dust"), Some("strong_swiftness"));
        assert_eq!(brew_modifier("night_vision", "minecraft:fermented_spider_eye"), Some("invisibility"));
        assert_eq!(brew_form_change(PotionForm::Drink, "minecraft:gunpowder"), Some(PotionForm::Splash));
        assert_eq!(brew_form_change(PotionForm::Drink, "minecraft:dragon_breath"), None);
        assert!((splash_factor(0.0) - 1.0).abs() < 1e-9);
        assert_eq!(splash_factor(4.0), 0.0);
        assert!(potion_secondary_effect("turtle_master").is_some());
    }

    #[test]
    fn items_hard_vanilla_rules() {
        assert_eq!(shield_disable_ticks("minecraft:iron_axe"), 100);
        assert_eq!(shield_disable_ticks("minecraft:iron_sword"), 0);
        assert_eq!(impaling_bonus(5, true), 12.5);
        assert_eq!(impaling_bonus(5, false), 0.0);
        assert!(loyalty_return_ticks(3, 10.0) > 0);
        assert_eq!(loyalty_return_ticks(0, 10.0), -1);
        assert!((sweeping_damage(7.0, 3) - 6.25).abs() < 1e-9);
    }

    #[test]
    fn items_buckets_tools_weapons() {
        assert_eq!(bucket_fill("minecraft:water"), Some("minecraft:water_bucket"));
        assert_eq!(bucket_fill("minecraft:cow"), Some("minecraft:milk_bucket"));
        assert_eq!(bucket_empty("minecraft:cod_bucket"),
            Some((Some("minecraft:water"), Some("cod"))));
        assert_eq!(bucket_empty("minecraft:milk_bucket"), None);
        let pick = tool_def("minecraft:diamond_pickaxe").unwrap();
        assert_eq!((pick.harvest_level, pick.mining_speed), (3, 8.0));
        assert_eq!(tool_def("minecraft:golden_pickaxe").unwrap().harvest_level, 0);
        assert_eq!(tool_def("minecraft:trident").unwrap().melee_damage, 9.0);
        assert_eq!(mace_fall_bonus(1.0), 0.0);
        assert_eq!(mace_fall_bonus(3.0), 12.0);
        assert_eq!(mace_fall_bonus(10.0), 12.0 + 10.0 + 2.0);
        assert_eq!(bow_power(2), 0.0);
        assert!((bow_power(20) - 1.0).abs() < 1e-9);
        assert_eq!(crossbow_charge_ticks(0), 25);
        assert_eq!(crossbow_charge_ticks(3), 10);
    }

    #[test]
    fn items_block_interact_and_redstone() {
        assert_eq!(block_interact("minecraft:oak_door"), BlockInteract::ToggleOpen);
        assert!(hand_toggleable("minecraft:oak_door"));
        assert!(!hand_toggleable("minecraft:iron_door"));
        assert_eq!(block_interact("minecraft:bed"), BlockInteract::Bed);
        assert_eq!(block_interact("minecraft:lever"), BlockInteract::Redstone);
        assert_eq!(block_interact("minecraft:chest"), BlockInteract::Container);
        assert_eq!(bed_use(1, true, false, false), BedUse::Explode);
        assert_eq!(bed_use(0, false, false, false), BedUse::SetRespawnOnly);
        assert_eq!(bed_use(0, true, false, false), BedUse::Sleep);
        assert_eq!(wire_signal(15, 20), 0);
        assert_eq!(repeater_delay_ticks(4), 8);
        assert_eq!(comparator_output(10, 3, true), 7);
        assert_eq!(comparator_output(10, 12, false), 0);
        assert_eq!(daylight_signal(6000, false), 15);
        assert_eq!(daylight_signal(18000, false), 0);
        assert_eq!(weighted_plate_signal("minecraft:light_weighted_pressure_plate", 15), 15);
    }

    #[test]
    fn items_item_on_block() {
        assert_eq!(item_on_block("minecraft:iron_hoe", "minecraft:grass_block"), ItemOnBlock::Till);
        assert_eq!(item_on_block("minecraft:iron_shovel", "minecraft:grass_block"), ItemOnBlock::Path);
        assert_eq!(item_on_block("minecraft:iron_axe", "minecraft:oak_log"), ItemOnBlock::StripLog);
        assert_eq!(stripped_variant("minecraft:oak_log").as_deref(), Some("minecraft:stripped_oak_log"));
        assert_eq!(item_on_block("minecraft:bone_meal", "minecraft:wheat"), ItemOnBlock::BoneMeal);
        assert!(bone_meal_works("minecraft:oak_sapling"));
        assert_eq!(item_air_use("minecraft:goat_horn"), ItemOnBlock::GoatHorn);
        // 0.6.1: bare oak names + copper hand-toggle + aux map.
        assert_eq!(block_interact("minecraft:trapdoor"), BlockInteract::ToggleOpen);
        assert_eq!(block_interact("minecraft:fence_gate"), BlockInteract::ToggleOpen);
        assert!(hand_toggleable("minecraft:copper_door"));
        assert!(hand_toggleable("minecraft:exposed_copper_trapdoor"));
        assert!(!hand_toggleable("minecraft:iron_trapdoor"));
        assert_eq!(potion_kind_from_aux(14), Some("swiftness"));
        assert_eq!(potion_aux_from_kind("strong_slowness"), Some(42));
        assert_eq!(potion_aux_from_kind("awkward"), Some(4));
        for (aux, kind) in POTION_AUX {
            assert_eq!(potion_kind_from_aux(*aux), Some(*kind));
            assert!(potion_def(kind).is_some(), "no def {}", kind);
        }
        assert_eq!(scraped_variant("minecraft:waxed_oxidized_copper")
            .as_deref(), Some("minecraft:oxidized_copper"));
        assert_eq!(scraped_variant("minecraft:weathered_cut_copper")
            .as_deref(), Some("minecraft:exposed_cut_copper"));
        assert_eq!(scraped_variant("minecraft:copper_block"), None);
        assert_eq!(compost_chance("minecraft:cake"), Some(1.0));
        assert_eq!(compost_chance("minecraft:stone"), None);
        assert_eq!(dye_color_index("minecraft:red_dye"), Some(14));
        assert_eq!(item_air_use("minecraft:blue_bundle"), ItemOnBlock::BundleUse);
        let (pts, tough) = armor_set_points(&["minecraft:diamond_helmet",
            "minecraft:diamond_chestplate", "minecraft:diamond_leggings",
            "minecraft:diamond_boots"]);
        assert_eq!(pts, 20);
        assert_eq!(tough, 8.0);
    }

    #[test]
    fn items_worker3_mechanics() {
        // Absorption: golden apple I=4, enchanted IV=16, no down-stack.
        assert_eq!(grant_absorption(0.0, 0), 4.0);
        assert_eq!(grant_absorption(10.0, 0), 10.0);
        assert_eq!(grant_absorption(0.0, 3), 16.0);
        assert_eq!(damage_through_absorption(4.0, 6.0), (0.0, 2.0));
        assert_eq!(damage_through_absorption(4.0, 3.0), (1.0, 0.0));
        // Suspicious stew + entity use + bundle.
        assert_eq!(suspicious_stew_effect("minecraft:oxeye_daisy")
            .unwrap().effect, "regeneration");
        assert_eq!(item_on_entity("minecraft:name_tag", "minecraft:zombie"),
            ItemOnEntity::NameTag);
        assert_eq!(item_on_entity("minecraft:saddle", "minecraft:horse"),
            ItemOnEntity::Saddle);
        assert_eq!(item_on_entity("minecraft:bucket", "minecraft:cod"),
            ItemOnEntity::BucketCatch);
        assert_eq!(item_on_entity("minecraft:red_dye", "minecraft:sheep"),
            ItemOnEntity::Dye);
        assert_eq!(bundle_fits(0, "minecraft:stone", 64, 100), 64);
        assert_eq!(bundle_fits(32, "minecraft:egg", 16, 100), 8);
        assert_eq!(bundle_fits(1, "minecraft:red_shulker_box", 1, 1), 0);
        assert_eq!(bundle_fits(0, "minecraft:red_shulker_box", 1, 1), 1);
        // Elytra/firework/lingering/crossbow.
        let v = elytra_glide_step((1.0, 0.0, 0.0), (1.0, 0.0, 0.0));
        assert!(v.0 > 0.9 && v.1 < 0.0 && v.1 > -0.1);
        assert!(firework_boost((0.0,0.0,0.0), (0.0,1.0,0.0), 1).1 > 0.5);
        let mut cloud = LingeringCloud::new();
        assert!(cloud.contains(3.0));
        let mut applies = 0;
        for _ in 0..600 { if cloud.tick() { applies += 1; } }
        assert_eq!(applies, 120);
        assert!(!cloud.contains(0.0));
        assert_eq!(crossbow_projectiles(true), 3);
        assert_eq!(piercing_max_hits(4), 5);
        assert!(!arrow_pickupable(true, false, false));
        let (def, ticks) = tipped_arrow_effect(14).unwrap();
        assert_eq!((def.kind, ticks), ("swiftness", 450));
    }

    #[test]
    fn items_worker3_redstone_piston_dispenser() {
        use std::collections::{HashMap, HashSet};
        // Wire line x=0..20, source 15 at x=-1: decay 1/wire.
        let wires: HashSet<BlockCoord> =
            (0..20).map(|x| (x, 64, 0)).collect();
        let power = propagate_wire(&[((-1, 64, 0), 15)], &wires);
        assert_eq!(power[&(0, 64, 0)], 15);
        assert_eq!(power[&(14, 64, 0)], 1);
        assert!(!power.contains_key(&(15, 64, 0)));
        // Second weaker source does not override stronger path.
        let power = propagate_wire(
            &[((-1, 64, 0), 15), ((20, 64, 0), 15)], &wires);
        assert_eq!(power[&(19, 64, 0)], 15);
        // Piston: 12 ok, 13 fails, obsidian fails, torch destroyed.
        let world = |n: i32, name: &'static str| {
            let map: HashMap<BlockCoord, String> = (1..=n)
                .map(|x| ((x, 64, 0), name.to_string())).collect();
            move |p: BlockCoord| map.get(&p).cloned()
        };
        let m = piston_push((0, 64, 0), (1, 0, 0),
            &world(12, "minecraft:stone")).unwrap();
        assert_eq!(m.moved.len(), 12);
        assert!(piston_push((0, 64, 0), (1, 0, 0),
            &world(13, "minecraft:stone")).is_none());
        assert!(piston_push((0, 64, 0), (1, 0, 0),
            &world(1, "minecraft:obsidian")).is_none());
        let m = piston_push((0, 64, 0), (1, 0, 0),
            &world(1, "minecraft:torch")).unwrap();
        assert_eq!(m.destroyed.len(), 1);
        assert!(!piston_pullable("minecraft:white_glazed_terracotta"));
        assert!(piston_pullable("minecraft:stone"));
        // Dispenser classification.
        assert_eq!(dispenser_action("minecraft:arrow"),
            DispenserAction::ShootArrow);
        assert_eq!(dispenser_action("minecraft:water_bucket"),
            DispenserAction::PlaceFluid);
        assert_eq!(dispenser_action("minecraft:bucket"),
            DispenserAction::ScoopFluid);
        assert_eq!(dispenser_action("minecraft:bone_meal"),
            DispenserAction::Bonemeal);
        assert_eq!(dispenser_action("minecraft:zombie_spawn_egg"),
            DispenserAction::SpawnMob);
        assert_eq!(dispenser_action("minecraft:diamond_chestplate"),
            DispenserAction::EquipArmor);
        assert_eq!(dispenser_action("minecraft:stone"),
            DispenserAction::DropItem);
        assert!(can_glide_using("minecraft:elytra", "chest"));
        assert!(!can_glide_using("minecraft:elytra", "mainhand"));
        assert_eq!(bundle_next_selection(0, 3, -1.0), 1);
        assert_eq!(bundle_next_selection(0, 3, 1.0), 2);
        assert_eq!(bundle_next_selection(0, 0, 1.0), -1);
        assert_eq!(target_signal(1.0), 15);
        assert_eq!(target_signal(0.0), 0);
    }
}

#[cfg(test)]
mod tests_070 {
    use super::*;

    #[test]
    fn mining_enchants_and_context() {
        let ctx = MiningContext { efficiency: 5, ..Default::default() };
        // Diamond pick 8 + efficiency V (26) = 34.
        assert_eq!(dig_speed(8.0, true, &ctx), 34.0);
        // Wrong tool: no efficiency bonus.
        assert_eq!(dig_speed(1.0, false, &ctx), 1.0);
        let ctx = MiningContext { haste: 2, underwater: true,
                                  ..Default::default() };
        assert!((dig_speed(8.0, true, &ctx) - 8.0 * 1.4 / 5.0).abs()
            < 1e-9);
        let ctx = MiningContext { underwater: true,
                                  aqua_affinity: true,
                                  airborne: true,
                                  ..Default::default() };
        assert_eq!(dig_speed(10.0, true, &ctx), 2.0);
        let ctx = MiningContext { mining_fatigue: 1,
                                  ..Default::default() };
        assert!((dig_speed(10.0, true, &ctx) - 3.0).abs() < 1e-9);
        // Obsidian (50) with diamond pick: 50*1.5/8 = 9.375s.
        assert!((break_time_seconds(50.0, 8.0, true) - 9.375).abs()
            < 1e-9);
        assert_eq!(break_time_seconds(0.0, 1.0, false), 0.0);
    }

    #[test]
    fn silk_fortune_and_ore_xp() {
        assert_eq!(silk_touch_drop("minecraft:glass").as_deref(),
                   Some("minecraft:glass"));
        assert_eq!(silk_touch_drop("minecraft:stone").as_deref(),
                   Some("minecraft:stone"));
        assert_eq!(silk_touch_drop("minecraft:dirt"), None);
        assert_eq!(fortune_multiplier(3, 0.1), 4);
        assert_eq!(fortune_multiplier(3, 0.9), 1);
        assert_eq!(fortune_multiplier(1, 0.2), 2);
        let d = block_drops_enchanted("minecraft:diamond_ore", 0,
                                      false, 3, 0.1).unwrap();
        assert_eq!(d, vec![("minecraft:diamond".to_string(), 4)]);
        let d = block_drops_enchanted("minecraft:diamond_ore", 0,
                                      true, 3, 0.1).unwrap();
        assert_eq!(d, vec![("minecraft:diamond_ore".to_string(), 1)]);
        let d = block_drops_enchanted("minecraft:glass", 0,
                                      false, 0, 0.5).unwrap();
        assert!(d.is_empty());
        let d = block_drops_enchanted("minecraft:wheat", 7,
                                      false, 0, 0.0).unwrap();
        assert_eq!(d[0], ("minecraft:wheat".to_string(), 1));
        let d = block_drops_enchanted("minecraft:wheat", 3,
                                      false, 0, 0.0).unwrap();
        assert_eq!(d, vec![("minecraft:wheat_seeds".to_string(), 1)]);
        let d = block_drops_enchanted("minecraft:gravel", 0,
                                      false, 3, 0.99).unwrap();
        assert_eq!(d, vec![("minecraft:flint".to_string(), 1)]);
        assert_eq!(ore_xp("minecraft:diamond_ore", true, 0.5), 0);
        assert!((3..=7).contains(
            &ore_xp("minecraft:diamond_ore", false, 0.5)));
        assert_eq!(bucket_fill_source("minecraft:flowing_water", 3),
                   None);
        assert_eq!(bucket_fill_source("minecraft:water", 0),
                   Some("minecraft:water_bucket"));
        assert_eq!(bucket_fill_source("minecraft:water", 8), None);
    }

    #[test]
    fn weapon_details() {
        assert_eq!(punch_knockback(2), 1.2);
        assert_eq!(flame_fire_ticks(true), 100);
        assert_eq!(pick_arrow(Some("minecraft:tipped_arrow"),
                              &[Some("minecraft:arrow")]),
                   Some("minecraft:tipped_arrow"));
        assert_eq!(pick_arrow(None,
                              &[None, Some("minecraft:spectral_arrow")]),
                   Some("minecraft:spectral_arrow"));
        let mut cb = CrossbowLoad::default();
        assert!(!cb.charge("minecraft:arrow", 0, 10));
        assert!(cb.charge("minecraft:arrow", 0, 15));
        assert!(cb.is_loaded());
        assert_eq!(cb.fire().as_deref(), Some("minecraft:arrow"));
        assert_eq!(multishot_yaw_offsets(true).len(), 3);
        assert_eq!(mace_density_bonus(5, 4.0), 10.0);
        assert_eq!(mace_density_bonus(5, 1.0), 0.0);
        assert!((breach_armor_factor(4) - 0.4).abs() < 1e-9);
        assert!(channeling_allowed(1, true, true));
        assert!(!channeling_allowed(1, false, true));
        assert_eq!(shield_durability_damage(9.7), 10);
        let (item, xp) = fishing_loot(0.5, 0.1, 0, true);
        assert_eq!(item, "minecraft:cod");
        assert!((1..=6).contains(&xp));
        assert!(fishing_wait_ticks(1.0, 3)
            < fishing_wait_ticks(1.0, 0));
    }

    #[test]
    fn armor_stand_equip_pose_drops() {
        let mut stand = ArmorStandState::default();
        let act = stand.interact(Some("minecraft:diamond_helmet"),
                                 false, 1.7);
        assert_eq!(act, ArmorStandAction::Swap(
            ArmorStandSlot::Helmet, None));
        let act = stand.interact(Some("minecraft:iron_helmet"),
                                 false, 1.7);
        assert_eq!(act, ArmorStandAction::Swap(
            ArmorStandSlot::Helmet,
            Some("minecraft:diamond_helmet".to_string())));
        let act = stand.interact(Some("minecraft:diamond_sword"),
                                 false, 1.0);
        assert_eq!(act, ArmorStandAction::Swap(
            ArmorStandSlot::MainHand, None));
        // Empty hand at head height takes the helmet back.
        let act = stand.interact(None, false, 1.7);
        assert_eq!(act, ArmorStandAction::Swap(
            ArmorStandSlot::Helmet,
            Some("minecraft:iron_helmet".to_string())));
        // Sneak cycles pose.
        assert_eq!(stand.interact(None, true, 1.0),
                   ArmorStandAction::CyclePose(1));
        assert_eq!(stand.break_drops().len(), 2); // stand + sword
    }

    #[test]
    fn rails_connect_and_power() {
        assert_eq!(rail_direction_from_neighbors("minecraft:rail",
            [true, true, false, false], [false; 4], 1), 0);
        assert_eq!(rail_direction_from_neighbors("minecraft:rail",
            [false, true, true, false], [false; 4], 0), 7);
        assert_eq!(rail_direction_from_neighbors(
            "minecraft:golden_rail",
            [false, true, true, false], [false; 4], 0), 0);
        assert_eq!(rail_direction_from_neighbors("minecraft:rail",
            [true, false, false, true],
            [true, false, false, false], 0), 4);
        assert!(powered_rail_speed(0.1, true, true) > 0.1);
        assert_eq!(powered_rail_speed(0.4, true, true), 0.4);
        assert!(powered_rail_speed(0.4, false, false) < 0.2);
        assert_eq!(detector_rail_signal(true), 15);
        assert_eq!(activator_rail_action("minecraft:tnt_minecart",
                                         true),
                   ActivatorAction::PrimeTnt);
    }
}

// ---------------------------------------------------------------------------
// Creative-menu item variants (072-creative)
//
// In Bedrock 1.21.50 several creative entries are ONE item id split by
// aux/meta (potions, tipped arrows, beds, banners, firework stars,
// goat horns, ominous bottles, locator maps). Sending meta 0 for all
// of them — what the old registry-dump creative list did — renders
// every variant as the first one (water bottle / white bed / plain
// arrow) or with no texture at all. The catalog in inventory.rs
// carries the exact vanilla meta per entry; this table names and
// validates each variant so tests can prove every entry resolves to
// a real, texture-bearing form.
// ---------------------------------------------------------------------------

/// Bedrock colour aux order (banner / bed / firework-star meta):
/// white 0 .. black 15, same order as `dye_color_index`.
pub const COLOR_AUX_NAMES: &[&str] = &[
    "white", "orange", "magenta", "light_blue", "yellow", "lime",
    "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown",
    "green", "red", "black",
];

/// Goat-horn instrument by aux (0 = ponder .. 7 = dream).
pub const GOAT_HORN_INSTRUMENTS: &[&str] = &[
    "ponder", "sing", "seek", "feel", "admire", "call", "yearn",
    "dream",
];

/// Name of the variant a creative entry's meta selects, or None when
/// the meta is not a real variant of that item (the entry would
/// render wrong / textureless). Items whose creative form is a plain
/// meta-0 stack return Some("plain") only for meta 0; NBT-carrying
/// families (enchanted books, banners, fireworks) are validated by
/// their NBT in inventory.rs, but their meta is still checked here.
pub fn creative_variant_name(item_name: &str, meta: u32) -> Option<&'static str> {
    match item_name {
        // Drink / splash / lingering share the potion_type aux table.
        "minecraft:potion" | "minecraft:splash_potion"
        | "minecraft:lingering_potion" => potion_kind_from_aux(meta),
        // Tipped arrows: meta 0 is the plain arrow; effect arrows are
        // potion aux + 1 (6 = night vision .. 47 = infested). Aux
        // 1..=5 are not real arrows and render textureless.
        "minecraft:arrow" => {
            if meta == 0 {
                Some("plain")
            } else {
                potion_kind_from_aux(meta - 1)
                    .filter(|k| !matches!(*k, "water" | "mundane"
                        | "long_mundane" | "thick" | "awkward"))
            }
        }
        "minecraft:bed" | "minecraft:banner"
        | "minecraft:firework_star" => {
            COLOR_AUX_NAMES.get(meta as usize).copied()
        }
        "minecraft:goat_horn" => {
            GOAT_HORN_INSTRUMENTS.get(meta as usize).copied()
        }
        // Ominous bottle amplifier I..V is aux 0..=4.
        "minecraft:ominous_bottle" => match meta {
            0 => Some("ominous_i"), 1 => Some("ominous_ii"),
            2 => Some("ominous_iii"), 3 => Some("ominous_iv"),
            4 => Some("ominous_v"), _ => None,
        },
        // Empty map aux 2 is the locator (player-tracking) map.
        "minecraft:empty_map" => match meta {
            0 => Some("empty_map"), 2 => Some("locator_map"),
            _ => None,
        },
        _ => {
            if meta == 0 { Some("plain") } else { None }
        }
    }
}

/// True when (item, meta) is a real creative-menu form. Spawn eggs
/// are separate item ids in 1.21.50 (meta 0, texture from the id);
/// the legacy `minecraft:spawn_egg` / `minecraft:skull` /
/// `minecraft:dye` / `minecraft:boat` style ids are NOT vanilla
/// creative entries and are rejected by the catalog test, not here.
pub fn creative_meta_valid(item_name: &str, meta: u32) -> bool {
    creative_variant_name(item_name, meta).is_some()
}

#[cfg(test)]
mod tests_072_creative_variants {
    use super::*;
    #[test]
    fn variant_tables() {
        assert_eq!(creative_variant_name("minecraft:potion", 0), Some("water"));
        assert_eq!(creative_variant_name("minecraft:potion", 46), Some("infested"));
        assert_eq!(creative_variant_name("minecraft:potion", 47), None);
        assert_eq!(creative_variant_name("minecraft:arrow", 0), Some("plain"));
        assert_eq!(creative_variant_name("minecraft:arrow", 6), Some("night_vision"));
        assert_eq!(creative_variant_name("minecraft:arrow", 47), Some("infested"));
        assert_eq!(creative_variant_name("minecraft:arrow", 1), None);
        assert_eq!(creative_variant_name("minecraft:bed", 14), Some("red"));
        assert_eq!(creative_variant_name("minecraft:banner", 15), Some("black"));
        assert_eq!(creative_variant_name("minecraft:banner", 16), None);
        assert_eq!(creative_variant_name("minecraft:goat_horn", 7), Some("dream"));
        assert_eq!(creative_variant_name("minecraft:ominous_bottle", 4), Some("ominous_v"));
        assert_eq!(creative_variant_name("minecraft:empty_map", 2), Some("locator_map"));
        assert!(creative_meta_valid("minecraft:diamond", 0));
        assert!(!creative_meta_valid("minecraft:diamond", 1));
    }
}

#[cfg(test)]
mod tests_072_entity_extra {
    use super::*;
    #[test]
    fn extra_actions_and_contact_damage() {
        assert_eq!(entity_interact_extra(
            "minecraft:brush", "minecraft:armadillo"),
            Some("brush_scute"));
        assert_eq!(entity_interact_extra(
            "minecraft:bowl", "minecraft:mooshroom"),
            Some("mooshroom_stew"));
        assert_eq!(entity_interact_extra(
            "minecraft:red_carpet", "minecraft:llama"),
            Some("llama_carpet"));
        assert_eq!(entity_interact_extra(
            "minecraft:brush", "minecraft:cow"), None);
        assert_eq!(block_contact_damage("minecraft:cactus", false)
            .map(|d| d.0), Some(1.0));
        assert_eq!(block_contact_damage(
            "minecraft:sweet_berry_bush", false), None);
        assert!(block_contact_damage(
            "minecraft:sweet_berry_bush", true).is_some());
        assert_eq!(block_contact_damage(
            "minecraft:soul_campfire", false).map(|d| d.0),
            Some(2.0));
        assert_eq!(block_contact_damage("minecraft:stone", true),
                   None);
    }
}

// ---------------------------------------------------------------------------
// 072-wave2-A: dispenser meta-aware actions (W86), ominous-bottle
// conversion (W41), shield+banner combine (W50/W93).
// ---------------------------------------------------------------------------

/// Meta-aware dispenser action: a plain water bottle (potion aux
/// 0) makes mud from dirt/coarse/rooted dirt; any other drinkable
/// potion is simply dropped. Everything else defers to
/// `dispenser_action`.
pub fn dispenser_action_meta(item_name: &str, meta: u32) -> DispenserAction {
    if short_name(item_name) == "potion" {
        return if meta == 0 {
            DispenserAction::MakeMud
        } else {
            DispenserAction::DropItem
        };
    }
    dispenser_action(item_name)
}

/// Block a water bottle turns to mud, if it is one of the three.
pub fn mud_result(block_name: &str) -> Option<&'static str> {
    match short_name(block_name) {
        "dirt" | "coarse_dirt" | "rooted_dirt" => {
            Some("minecraft:mud")
        }
        _ => None,
    }
}

/// What a dispensed glass bottle fills from the block in front:
/// water source -> water bottle, full beehive/bee nest -> honey
/// bottle, dragon-breath cloud is entity-side (server checks).
/// Returns the filled item; None = bottle is dropped instead.
pub fn dispenser_bottle_fill(
    front_block: &str,
    honey_level: i32,
) -> Option<&'static str> {
    match short_name(front_block) {
        "water" | "flowing_water" => Some("minecraft:potion"),
        "beehive" | "bee_nest" if honey_level >= 5 => {
            Some("minecraft:honey_bottle")
        }
        _ => None,
    }
}

/// Ominous bottle drinking, full Bedrock conversion (W41): the
/// bottle level (meta 0..4 = I..V) becomes Bad Omen for 100 min;
/// drinking inside a village converts it to Raid Omen 30 s, and
/// near a trial spawner to Trial Omen 15 min per level. Amplifier
/// is level-1. Returns (effect, amplifier, duration_ticks).
pub fn ominous_bottle_conversion(
    meta: u32,
    in_village: bool,
    near_trial_spawner: bool,
) -> (&'static str, i32, i64) {
    let amp = meta.min(4) as i32;
    if near_trial_spawner {
        ("trial_omen", amp, 15 * 60 * 20 * (amp as i64 + 1))
    } else if in_village {
        ("raid_omen", amp, 30 * 20)
    } else {
        ("bad_omen", amp, 100 * 60 * 20)
    }
}

/// Shield + banner grid combine (W50): a plain shield and any
/// banner produce a shield carrying the banner pattern (side-NBT);
/// a shield that already has a pattern cannot take another.
pub fn shield_banner_combine(
    shield_has_pattern: bool,
    other_item: &str,
) -> bool {
    !shield_has_pattern
        && (short_name(other_item) == "banner"
            || short_name(other_item).ends_with("_banner"))
}

#[cfg(test)]
mod tests_072_wave2_items {
    use super::*;

    #[test]
    fn dispenser_bedrock_table() {
        assert_eq!(
            dispenser_action("minecraft:trident"),
            DispenserAction::ThrowTrident
        );
        assert_eq!(
            dispenser_action("minecraft:glass_bottle"),
            DispenserAction::FillBottle
        );
        assert_eq!(
            dispenser_action("minecraft:glowstone"),
            DispenserAction::ChargeRespawnAnchor
        );
        assert_eq!(
            dispenser_action("minecraft:honeycomb"),
            DispenserAction::WaxCopper
        );
        assert_eq!(
            dispenser_action("minecraft:brush"),
            DispenserAction::BrushArmadillo
        );
        assert_eq!(
            dispenser_action("minecraft:red_shulker_box"),
            DispenserAction::PlaceShulkerBox
        );
        assert_eq!(
            dispenser_action("minecraft:saddle"),
            DispenserAction::EquipArmor
        );
        assert_eq!(
            dispenser_action_meta("minecraft:potion", 0),
            DispenserAction::MakeMud
        );
        assert_eq!(
            dispenser_action_meta("minecraft:potion", 25),
            DispenserAction::DropItem
        );
        assert_eq!(mud_result("minecraft:coarse_dirt"), Some("minecraft:mud"));
        assert_eq!(mud_result("minecraft:grass_block"), None);
        assert_eq!(
            dispenser_bottle_fill("minecraft:water", 0),
            Some("minecraft:potion")
        );
        assert_eq!(
            dispenser_bottle_fill("minecraft:beehive", 5),
            Some("minecraft:honey_bottle")
        );
        assert_eq!(dispenser_bottle_fill("minecraft:beehive", 4), None);
        assert_eq!(DISPENSER_DELAY_TICKS, 4);
    }

    #[test]
    fn ominous_and_stew_and_totem() {
        assert_eq!(
            ominous_bottle_conversion(2, false, false),
            ("bad_omen", 2, 100 * 60 * 20)
        );
        assert_eq!(
            ominous_bottle_conversion(2, true, false),
            ("raid_omen", 2, 600)
        );
        assert_eq!(
            ominous_bottle_conversion(0, false, true),
            ("trial_omen", 0, 15 * 60 * 20)
        );
        assert_eq!(
            ominous_bottle_conversion(4, true, true).0,
            "trial_omen"
        );
        let open = suspicious_stew_effect("minecraft:open_eyeblossom")
            .unwrap();
        assert_eq!(
            (open.effect, open.duration_ticks),
            ("blindness", 140)
        );
        let closed =
            suspicious_stew_effect("minecraft:closed_eyeblossom")
                .unwrap();
        assert_eq!(
            (closed.effect, closed.duration_ticks),
            ("nausea", 140)
        );
        // Bedrock totem regen is 40 s, not Java's 45 s.
        assert_eq!(totem_effects()[0].duration_ticks, 40 * 20);
        assert_eq!(shield_durability_damage(2.9), 0);
        assert_eq!(shield_durability_damage(5.0), 6);
        assert!(shield_banner_combine(false, "minecraft:red_banner"));
        assert!(!shield_banner_combine(true, "minecraft:red_banner"));
    }
}
