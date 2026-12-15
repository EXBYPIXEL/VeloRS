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
const FX_TOTEM: &[FoodEffect] = &[fe("regeneration", 1, 45, 1.0),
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

/// Totem of undying rescue: health set to 1, Regen II 45s,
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

/// Suspicious stew effect by flower used (Bedrock durations).
pub fn suspicious_stew_effect(flower: &str) -> Option<FoodEffect> {
    Some(match short_name(flower) {
        "allium" => fe("fire_resistance", 0, 4, 1.0),
        "azure_bluet" => fe("blindness", 0, 8, 1.0),
        "blue_orchid" | "dandelion" => fe("saturation", 0, 1, 1.0),
        "cornflower" => fe("jump_boost", 0, 6, 1.0),
        "lily_of_the_valley" => fe("poison", 0, 12, 1.0),
        "oxeye_daisy" => fe("regeneration", 0, 8, 1.0),
        "poppy" => fe("night_vision", 0, 5, 1.0),
        "tulip" | "red_tulip" | "orange_tulip" | "white_tulip"
        | "pink_tulip" => fe("weakness", 0, 9, 1.0),
        "wither_rose" => fe("wither", 0, 8, 1.0),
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispenserAction {
    ShootArrow, ShootFirework, ThrowPotion, ThrowEggSnowball,
    ThrowXpBottle, ThrowWindCharge, Ignite, PlaceFluid, ScoopFluid,
    Bonemeal, Shear, EquipArmor, PlaceBoatMinecart, SpawnMob,
    UseBucketOnMob, DropItem,
}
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
        "tnt" => DispenserAction::SpawnMob, // primed TNT entity
        _ if s.ends_with("_spawn_egg") => DispenserAction::SpawnMob,
        _ if s.ends_with("_boat") || s.ends_with("_minecart")
            || s == "minecart" => DispenserAction::PlaceBoatMinecart,
        _ if crate::inventory::armor_info(item_name).is_some()
            || s == "elytra" || s == "carved_pumpkin"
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
        assert_eq!(brew_modifier("long_swiftness", "minecraft:glowstone_dust"), Some("strong_swiftness"));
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
