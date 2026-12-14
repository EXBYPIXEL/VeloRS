//! 0.5.5 gameplay logic: vanilla item-use classification, spawn eggs,
//! entity-placing items (armor stand / boats / minecarts / frames),
//! enchantments, armor + toughness + EPF damage math, PvP/knockback,
//! creative-menu ordering and multiplayer attack validation.
//!
//! Pure logic only (no network, no world state): `server.rs` hooks are
//! documented in PARALLEL_NOTES.md. Included from `inventory.rs` as
//! `inventory::gameplay` so parallel workers do not fight over lib.rs.

use crate::registry::registry;

// ---------------------------------------------------------------------------
// Item-use classification (audit: every registered item gets a class)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemUse {
    Block,
    Food,
    SpawnEgg,
    /// Places an entity, not a block (armor stand, boat, minecart...).
    EntityPlace,
    Projectile,
    Bucket,
    Potion,
    Tool,
    Weapon,
    Armor,
    /// Right-click has a real effect (bone meal, flint & steel, ...).
    Usable,
    /// Crafting ingredient / material with no direct use.
    Material,
    Unknown,
}

pub fn short_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// Entity short name spawned by a spawn-egg item, if it is one.
/// Bedrock 1.21.50 has 84 `*_spawn_egg` items; the generic
/// `minecraft:spawn_egg` carries the entity in item NBT/meta and is
/// deliberately not guessed here.
pub fn spawn_egg_entity(item_name: &str) -> Option<String> {
    let short = short_name(item_name);
    let entity = short.strip_suffix("_spawn_egg")?;
    if entity.is_empty() {
        return None;
    }
    Some(
        match entity {
            "zombie_pigman" => "zombified_piglin",
            other => other,
        }
        .to_string(),
    )
}

pub fn is_spawn_egg(item_name: &str) -> bool {
    spawn_egg_entity(item_name).is_some()
}

/// Entity short name placed by an entity-placing item (armor stand is
/// the reported bug: it is not a block, so `item_to_block_name`
/// returns None and placement silently resyncs).
pub fn entity_place_item(item_name: &str) -> Option<String> {
    let short = short_name(item_name);
    let entity = match short {
        "armor_stand" => "armor_stand",
        "painting" => "painting",
        "item_frame" => "item_frame",
        "glow_item_frame" => "glow_item_frame",
        "end_crystal" => "end_crystal",
        "minecart" => "minecart",
        "chest_minecart" => "chest_minecart",
        "hopper_minecart" => "hopper_minecart",
        "tnt_minecart" => "tnt_minecart",
        "command_block_minecart" => "command_block_minecart",
        // Chest boats/rafts keep their chest (entity chest_boat);
        // plain boats/rafts (incl. legacy minecraft:boat) -> boat.
        // Wood variant rides in Mob::motive for the drop item.
        "boat" | "raft" => "boat",
        "chest_boat" | "chest_raft" => "chest_boat",
        _ if short.ends_with("_chest_boat")
            || short.ends_with("_chest_raft") => "chest_boat",
        _ if short.ends_with("_boat") || short.ends_with("_raft") => {
            "boat"
        }
        _ => return None,
    };
    Some(entity.to_string())
}

const FOODS: &[&str] = &[
    "apple", "baked_potato", "beef", "beetroot", "beetroot_soup", "bread",
    "carrot", "chorus_fruit", "cooked_beef", "cooked_chicken", "cooked_cod",
    "cooked_mutton", "cooked_porkchop", "cooked_rabbit", "cooked_salmon",
    "cookie", "dried_kelp", "enchanted_golden_apple", "glow_berries",
    "golden_apple", "golden_carrot", "honey_bottle", "melon_slice",
    "mushroom_stew", "mutton", "poisonous_potato", "porkchop", "potato",
    "pufferfish", "pumpkin_pie", "rabbit", "rabbit_stew", "salmon",
    "spider_eye", "steak", "suspicious_stew", "sweet_berries",
    "tropical_fish", "chicken", "cod", "rotten_flesh",
];

pub fn classify_item_use(item_name: &str) -> ItemUse {
    let short = short_name(item_name);
    if is_spawn_egg(item_name) {
        return ItemUse::SpawnEgg;
    }
    if entity_place_item(item_name).is_some() {
        return ItemUse::EntityPlace;
    }
    if FOODS.contains(&short) {
        return ItemUse::Food;
    }
    if short.ends_with("_bucket") || short == "bucket" {
        return ItemUse::Bucket;
    }
    if short.contains("potion") || short == "glass_bottle" {
        return ItemUse::Potion;
    }
    if matches!(
        short,
        "ender_pearl" | "snowball" | "egg" | "experience_bottle" | "trident"
            | "wind_charge" | "fire_charge" | "arrow" | "tipped_arrow"
    ) {
        return ItemUse::Projectile;
    }
    if crate::inventory::armor_info(item_name).is_some() || short == "elytra" {
        return ItemUse::Armor;
    }
    if weapon_damage(item_name).is_some()
        || matches!(short, "bow" | "crossbow" | "shield" | "mace")
    {
        return ItemUse::Weapon;
    }
    if short.ends_with("_pickaxe") || short.ends_with("_axe")
        || short.ends_with("_shovel") || short.ends_with("_hoe")
        || matches!(
            short,
            "shears" | "flint_and_steel" | "fishing_rod" | "brush" | "spyglass"
                | "compass" | "clock" | "lead" | "name_tag" | "saddle"
                | "goat_horn" | "recovery_compass"
        )
    {
        return ItemUse::Tool;
    }
    if matches!(
        short,
        "bone_meal" | "dye" | "ink_sac" | "glow_ink_sac" | "ender_eye"
            | "totem_of_undying" | "writable_book" | "written_book"
            | "enchanted_book" | "map" | "filled_map" | "empty_map"
            | "carrot_on_a_stick" | "warped_fungus_on_a_stick"
            | "firework_rocket" | "ominous_bottle" | "trial_key"
            | "ominous_trial_key" | "bundle" | "music_disc_13"
    ) || short.ends_with("_dye") || short.ends_with("_bundle")
        || short.starts_with("music_disc_")
    {
        return ItemUse::Usable;
    }
    if crate::inventory::item_to_block_name(item_name).is_some() {
        return ItemUse::Block;
    }
    if registry().item_by_name.contains_key(item_name) {
        return ItemUse::Material;
    }
    ItemUse::Unknown
}

/// Audit helper: (total registered items, per-class counts). Unknown
/// must stay 0; Material is the honest remainder (ingredients).
pub fn audit_item_classes() -> (usize, Vec<(ItemUse, usize)>) {
    let mut counts: Vec<(ItemUse, usize)> = Vec::new();
    for (name, _, _) in &registry().items {
        let class = classify_item_use(name);
        match counts.iter_mut().find(|(c, _)| *c == class) {
            Some((_, n)) => *n += 1,
            None => counts.push((class, 1)),
        }
    }
    (registry().items.len(), counts)
}

// ---------------------------------------------------------------------------
// Weapons, armor, damage math (vanilla formulas)
// ---------------------------------------------------------------------------

/// Vanilla melee damage (total, fist = 1). Axes deal sword+? in
/// Bedrock: wooden/golden axe 3? Bedrock axe damage is lower than
/// Java; values below are Bedrock (wiki): sword 4/5/6/7/8, axe
/// 3/4/5/6/7 by material, pickaxe 2/3/4/5/6, shovel 1.5..5.5,
/// hoe 1..? (Bedrock hoe = fist-ish, diamond hoe 4? kept conservative).
pub fn weapon_damage(item_name: &str) -> Option<f64> {
    let short = short_name(item_name);
    match short {
        "trident" => return Some(9.0), // Bedrock melee
        "mace" => return Some(6.0),    // + fall bonus, items::mace_fall_bonus
        _ => {}
    }
    let (mat, kind) = short.split_once('_')?;
    let tier = match mat {
        "wooden" | "golden" => 0,
        "stone" => 1,
        "iron" => 2,
        "diamond" => 3,
        "netherite" => 4,
        _ => return None,
    };
    let base = match kind {
        "sword" => 4.0 + tier as f64,
        "axe" => 3.0 + tier as f64,
        "pickaxe" => 2.0 + tier as f64,
        "shovel" => 1.5 + tier as f64,
        "hoe" => 1.0 + tier as f64,
        _ => return None,
    };
    Some(base)
}

pub fn armor_toughness(item_name: &str) -> f64 {
    let short = short_name(item_name);
    // Diamond 2/piece, netherite 3/piece, others 0 (vanilla).
    if short.starts_with("diamond_") {
        2.0
    } else if short.starts_with("netherite_") {
        3.0
    } else {
        0.0
    }
}

/// Vanilla armor reduction, then enchantment protection factor (EPF,
/// capped 20, 4%/point), then Resistance effect (20%/level).
/// Replaces the flat 4%/armor-point approximation.
pub fn damage_after_armor(
    amount: f64,
    armor_points: i32,
    toughness: f64,
    epf: i32,
    resistance_level: i32,
) -> f64 {
    if amount <= 0.0 {
        return 0.0;
    }
    let points = armor_points.clamp(0, 20) as f64;
    let effective = (points / 5.0)
        .max(points - amount / (2.0 + toughness / 4.0))
        .min(20.0);
    let mut dealt = amount * (1.0 - effective / 25.0);
    let epf = epf.clamp(0, 20) as f64;
    dealt *= 1.0 - epf * 0.04;
    if resistance_level > 0 {
        dealt *= (1.0 - 0.2 * resistance_level as f64).max(0.0);
    }
    dealt.max(0.0)
}

// ---------------------------------------------------------------------------
// Enchantments
// ---------------------------------------------------------------------------

/// (name, max level, bedrock enchant id if known)
pub const ENCHANTMENTS: &[(&str, i32, Option<i32>)] = &[
    ("protection", 4, Some(0)), ("fire_protection", 4, Some(1)),
    ("feather_falling", 4, Some(2)), ("blast_protection", 4, Some(3)),
    ("projectile_protection", 4, Some(4)), ("thorns", 3, Some(5)),
    ("respiration", 3, Some(6)), ("depth_strider", 3, Some(7)),
    ("aqua_affinity", 1, Some(8)), ("sharpness", 5, Some(9)),
    ("smite", 5, Some(10)), ("bane_of_arthropods", 5, Some(11)),
    ("knockback", 2, Some(12)), ("fire_aspect", 2, Some(13)),
    ("looting", 3, Some(14)), ("efficiency", 5, Some(15)),
    ("silk_touch", 1, Some(16)), ("unbreaking", 3, Some(17)),
    ("fortune", 3, Some(18)), ("power", 5, Some(19)),
    ("punch", 2, Some(20)), ("flame", 1, Some(21)),
    ("infinity", 1, Some(22)), ("luck_of_the_sea", 3, Some(23)),
    ("lure", 3, Some(24)), ("frost_walker", 2, Some(25)),
    ("mending", 1, Some(26)), ("curse_of_binding", 1, Some(27)),
    ("curse_of_vanishing", 1, Some(28)), ("impaling", 5, Some(29)),
    ("riptide", 3, Some(30)), ("loyalty", 3, Some(31)),
    ("channeling", 1, Some(32)), ("multishot", 1, Some(33)),
    ("piercing", 4, Some(34)), ("quick_charge", 3, Some(35)),
    ("soul_speed", 3, Some(36)), ("swift_sneak", 3, Some(37)),
    ("sweeping_edge", 3, None), ("wind_burst", 3, None),
    ("density", 5, None), ("breach", 4, None),
];

pub fn enchant_max_level(name: &str) -> Option<i32> {
    ENCHANTMENTS.iter().find(|(n, _, _)| *n == name).map(|(_, m, _)| *m)
}

pub fn enchant_id(name: &str) -> Option<i32> {
    ENCHANTMENTS.iter().find(|(n, _, _)| *n == name).and_then(|(_, _, id)| *id)
}

/// Mutually exclusive groups (vanilla).
pub fn enchants_conflict(a: &str, b: &str) -> bool {
    if a == b {
        return false;
    }
    const GROUPS: &[&[&str]] = &[
        &["protection", "fire_protection", "blast_protection", "projectile_protection"],
        &["sharpness", "smite", "bane_of_arthropods", "density", "breach"],
        &["fortune", "silk_touch"],
        &["depth_strider", "frost_walker"],
        &["infinity", "mending"],
        &["multishot", "piercing"],
        &["loyalty", "riptide"],
        &["channeling", "riptide"],
    ];
    GROUPS.iter().any(|g| g.contains(&a) && g.contains(&b))
}

/// Can this enchantment go on this item (survival rules; creative /
/// commands may bypass with `allow_any` at the call site)?
pub fn enchant_applicable(enchant: &str, item_name: &str) -> bool {
    let short = short_name(item_name);
    if short == "enchanted_book" || short == "book" {
        return enchant_max_level(enchant).is_some();
    }
    let is_armor = crate::inventory::armor_info(item_name).is_some();
    let helmet = short.ends_with("_helmet") || short == "turtle_helmet";
    let boots = short.ends_with("_boots");
    let leggings = short.ends_with("_leggings");
    let sword = short.ends_with("_sword") || short == "mace";
    let tool = short.ends_with("_pickaxe") || short.ends_with("_axe")
        || short.ends_with("_shovel") || short.ends_with("_hoe");
    match enchant {
        "protection" | "fire_protection" | "blast_protection"
        | "projectile_protection" | "thorns" | "curse_of_binding" => is_armor,
        "feather_falling" | "depth_strider" | "frost_walker" | "soul_speed" => boots,
        "respiration" | "aqua_affinity" => helmet,
        "swift_sneak" => leggings,
        "sharpness" | "smite" | "bane_of_arthropods" | "knockback"
        | "fire_aspect" | "looting" | "sweeping_edge" => sword,
        "density" | "breach" | "wind_burst" => short == "mace",
        "efficiency" | "silk_touch" | "fortune" => tool,
        "power" | "punch" | "flame" | "infinity" => short == "bow",
        "multishot" | "piercing" | "quick_charge" => short == "crossbow",
        "impaling" | "riptide" | "loyalty" | "channeling" => short == "trident",
        "luck_of_the_sea" | "lure" => short == "fishing_rod",
        "unbreaking" | "mending" | "curse_of_vanishing" => {
            crate::inventory::max_durability(item_name) > 0
        }
        _ => false,
    }
}

pub type EnchantList = Vec<(String, i32)>;

pub fn enchant_level(list: &EnchantList, name: &str) -> i32 {
    list.iter().find(|(n, _)| n == name).map(|(_, l)| *l).unwrap_or(0)
}

/// Add/raise an enchantment. Returns Err(reason) on unknown enchant,
/// inapplicable item, conflict, or level above max (when not allowed).
pub fn apply_enchantment(
    list: &mut EnchantList,
    item_name: &str,
    enchant: &str,
    level: i32,
    allow_any: bool,
) -> Result<(), String> {
    let max = enchant_max_level(enchant)
        .ok_or_else(|| format!("unknown enchantment {}", enchant))?;
    if !allow_any {
        if level < 1 || level > max {
            return Err(format!("level {} out of range 1..={}", level, max));
        }
        if !enchant_applicable(enchant, item_name) {
            return Err(format!("{} cannot go on {}", enchant, item_name));
        }
        if let Some((other, _)) = list
            .iter()
            .find(|(n, _)| enchants_conflict(n, enchant))
        {
            return Err(format!("{} conflicts with {}", enchant, other));
        }
    }
    match list.iter_mut().find(|(n, _)| n == enchant) {
        Some((_, l)) => *l = level,
        None => list.push((enchant.to_string(), level)),
    }
    Ok(())
}

/// Anvil combine of two enchant lists (book onto item etc.): same
/// enchant + same level -> level+1 (capped), conflicts dropped.
/// Returns (combined, xp level cost estimate).
pub fn combine_enchants(base: &EnchantList, add: &EnchantList) -> (EnchantList, i32) {
    let mut out = base.clone();
    let mut cost = 0;
    for (name, level) in add {
        if out.iter().any(|(n, _)| enchants_conflict(n, name)) {
            cost += 1;
            continue;
        }
        match out.iter_mut().find(|(n, _)| n == name) {
            Some((_, l)) => {
                let max = enchant_max_level(name).unwrap_or(*level);
                *l = if *l == *level {
                    (*l + 1).min(max)
                } else {
                    (*l).max(*level)
                };
                cost += *l;
            }
            None => {
                out.push((name.clone(), *level));
                cost += *level;
            }
        }
    }
    (out, cost)
}

/// EPF contributed by one armor piece's enchants for a damage kind
/// ("fire" | "blast" | "projectile" | "fall" | other).
pub fn protection_epf(list: &EnchantList, kind: &str) -> i32 {
    let mut epf = enchant_level(list, "protection");
    epf += match kind {
        "fire" | "lava" | "on_fire" | "in_fire" => {
            enchant_level(list, "fire_protection") * 2
        }
        "explosion" | "blast" => enchant_level(list, "blast_protection") * 2,
        "projectile" | "arrow" => {
            enchant_level(list, "projectile_protection") * 2
        }
        "fall" => enchant_level(list, "feather_falling") * 3,
        _ => 0,
    };
    epf
}

/// Smite/Bane target class for a mob short name.
pub fn mob_target_class(short: &str) -> &'static str {
    match short {
        "zombie" | "zombie_villager" | "husk" | "drowned" | "skeleton"
        | "stray" | "wither_skeleton" | "phantom" | "wither"
        | "zombified_piglin" | "skeleton_horse" | "zombie_horse"
        | "bogged" => "undead",
        "spider" | "cave_spider" | "silverfish" | "endermite"
        | "bee" => "arthropod",
        _ => "other",
    }
}

/// Extra melee damage from weapon enchants. `target_class`:
/// "undead" | "arthropod" | other.
pub fn enchant_melee_bonus(list: &EnchantList, target_class: &str) -> f64 {
    let sharp = enchant_level(list, "sharpness");
    let mut bonus = if sharp > 0 {
        0.5 + 0.5 * sharp as f64
    } else {
        0.0
    };
    if target_class == "undead" {
        bonus += 2.5 * enchant_level(list, "smite") as f64;
    }
    if target_class == "arthropod" {
        bonus += 2.5 * enchant_level(list, "bane_of_arthropods") as f64;
    }
    bonus
}

/// Unbreaking: probability a durability point is actually consumed.
pub fn durability_consume_chance(unbreaking_level: i32, is_armor: bool) -> f64 {
    if unbreaking_level <= 0 {
        return 1.0;
    }
    if is_armor {
        // Armor: 60% + 40/(level+1) chance to take damage.
        0.6 + 0.4 / (unbreaking_level as f64 + 1.0)
    } else {
        1.0 / (unbreaking_level as f64 + 1.0)
    }
}

/// Efficiency dig-speed bonus (level^2 + 1 when level > 0).
pub fn efficiency_bonus(level: i32) -> f64 {
    if level > 0 {
        (level * level + 1) as f64
    } else {
        0.0
    }
}

// ---------------------------------------------------------------------------
// Attack / PvP / knockback
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttackResult {
    pub damage: f64,
    /// Horizontal knockback strength (velocity magnitude).
    pub knockback: f64,
    pub fire_ticks: i64,
    pub critical: bool,
}

/// Vanilla melee: weapon + enchants + strength/weakness, crit x1.5
/// (falling, not sprinting), knockback 0.4 base, +0.5 per Knockback
/// level, sprint adds one level. Fire Aspect: 4s per level.
#[allow(clippy::too_many_arguments)]
pub fn melee_attack(
    held_item: Option<&str>,
    enchants: &EnchantList,
    critical: bool,
    sprinting: bool,
    strength: i32,
    weakness: i32,
    target_class: &str,
) -> AttackResult {
    let mut damage = held_item.and_then(weapon_damage).unwrap_or(1.0);
    damage += enchant_melee_bonus(enchants, target_class);
    damage += 3.0 * strength as f64 - 4.0 * weakness as f64;
    let critical = critical && !sprinting;
    if critical {
        damage *= 1.5;
    }
    let kb_levels = enchant_level(enchants, "knockback") + sprinting as i32;
    AttackResult {
        damage: damage.max(0.5),
        knockback: 0.4 + 0.5 * kb_levels as f64,
        fire_ticks: 80 * enchant_level(enchants, "fire_aspect") as i64,
        critical,
    }
}

/// Knockback velocity away from attacker, with resistance scaling.
/// Vertical component is the vanilla 0.4 pop (only when it raises the
/// target above its current vertical velocity; server clamps).
pub fn knockback_velocity(
    from: [f64; 3],
    target: [f64; 3],
    strength: f64,
    knockback_resistance: f64,
) -> [f64; 3] {
    let dx = target[0] - from[0];
    let dz = target[2] - from[2];
    let len = (dx * dx + dz * dz).sqrt().max(1e-9);
    let scale = strength * (1.0 - knockback_resistance.clamp(0.0, 1.0));
    [dx / len * scale, 0.4 * (1.0 - knockback_resistance.clamp(0.0, 1.0)), dz / len * scale]
}

/// Multiplayer attack validation the PvP branch was missing: same
/// dimension, both alive, attacker not spectator, target not
/// creative/spectator, reach within tolerance (Bedrock entity reach
/// ~3, server tolerance for latency).
pub fn can_attack_player(
    attacker_pos: [f64; 3],
    attacker_dim: i32,
    attacker_gamemode: i32,
    attacker_dead: bool,
    target_pos: [f64; 3],
    target_dim: i32,
    target_gamemode: i32,
    target_dead: bool,
    pvp_enabled: bool,
) -> bool {
    if !pvp_enabled || attacker_dead || target_dead {
        return false;
    }
    if attacker_dim != target_dim {
        return false;
    }
    if attacker_gamemode == 3 || matches!(target_gamemode, 1 | 3) {
        return false;
    }
    let d = ((attacker_pos[0] - target_pos[0]).powi(2)
        + (attacker_pos[1] - target_pos[1]).powi(2)
        + (attacker_pos[2] - target_pos[2]).powi(2))
    .sqrt();
    d <= 4.5
}

// ---------------------------------------------------------------------------
// Creative menu ordering (vanilla tabs: construction, nature,
// equipment, items; grouped families together instead of registry
// alphabetical order)
// ---------------------------------------------------------------------------

pub fn creative_category(item_name: &str) -> i32 {
    crate::inventory::creative_category(item_name)
}

fn creative_family_rank(short: &str) -> i32 {
    // Keep families together and in a sane progression order.
    const FAMILIES: &[&str] = &[
        "stone", "cobblestone", "dirt", "grass", "sand", "gravel", "log",
        "planks", "wood", "leaves", "sapling", "flower", "ore", "ingot",
        "block", "brick", "glass", "wool", "concrete", "terracotta",
        "sword", "pickaxe", "axe", "shovel", "hoe", "helmet", "chestplate",
        "leggings", "boots", "bow", "arrow", "potion", "spawn_egg", "boat",
        "minecart", "rail", "redstone", "torch", "lantern", "bed", "door",
        "sign", "banner", "bucket", "dye", "music_disc",
    ];
    FAMILIES
        .iter()
        .position(|f| short.contains(f))
        .map(|i| i as i32)
        .unwrap_or(999)
}

/// Sort key for the creative list. `packets::creative_items` must sort
/// by this (see PARALLEL_NOTES.md); entry ids then follow tab order.
pub fn creative_sort_key(item_name: &str) -> (i32, i32, String) {
    (
        creative_category(item_name),
        creative_family_rank(short_name(item_name)),
        item_name.to_string(),
    )
}

pub fn sorted_creative_names() -> Vec<String> {
    let mut names: Vec<String> = crate::inventory::creative_content_list()
        .iter()
        .map(|s| s.name.clone())
        .collect();
    names.sort_by_key(|n| creative_sort_key(n));
    names
}

// ---------------------------------------------------------------------------
// Armor stand placement
// ---------------------------------------------------------------------------

/// Bedrock armor stands snap rotation to 16 steps (22.5 degrees) and
/// stand at the clicked cell centre.
pub fn armor_stand_placement(
    clicked: [i32; 3],
    face: i64,
    yaw_degrees: f32,
) -> ([f64; 3], f32) {
    let off = match face {
        0 => [0, -1, 0],
        1 => [0, 1, 0],
        2 => [0, 0, -1],
        3 => [0, 0, 1],
        4 => [-1, 0, 0],
        _ => [1, 0, 0],
    };
    let pos = [
        clicked[0] as f64 + off[0] as f64 + 0.5,
        clicked[1] as f64 + off[1] as f64,
        clicked[2] as f64 + off[2] as f64 + 0.5,
    ];
    let snapped = (yaw_degrees / 22.5).round() * 22.5;
    (pos, snapped.rem_euclid(360.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_eggs_all_map() {
        assert_eq!(spawn_egg_entity("minecraft:zombie_spawn_egg").as_deref(), Some("zombie"));
        assert_eq!(
            spawn_egg_entity("minecraft:zombie_pigman_spawn_egg").as_deref(),
            Some("zombified_piglin")
        );
        assert_eq!(spawn_egg_entity("minecraft:spawn_egg"), None);
        assert_eq!(spawn_egg_entity("minecraft:egg"), None);
        let eggs = registry()
            .items
            .iter()
            .filter(|(n, _, _)| is_spawn_egg(n))
            .count();
        assert!(eggs >= 80, "spawn eggs: {}", eggs);
    }

    #[test]
    fn armor_stand_is_entity_place() {
        assert_eq!(classify_item_use("minecraft:armor_stand"), ItemUse::EntityPlace);
        assert_eq!(entity_place_item("minecraft:armor_stand").as_deref(), Some("armor_stand"));
        assert_eq!(entity_place_item("minecraft:oak_boat").as_deref(), Some("boat"));
        assert_eq!(entity_place_item("minecraft:oak_chest_boat").as_deref(), Some("chest_boat"));
        assert_eq!(entity_place_item("minecraft:bamboo_chest_raft").as_deref(), Some("chest_boat"));
        assert_eq!(entity_place_item("minecraft:boat").as_deref(), Some("boat"));
        assert_eq!(mob_target_class("zombie"), "undead");
        assert_eq!(mob_target_class("spider"), "arthropod");
        let (pos, yaw) = armor_stand_placement([10, 64, 10], 1, 100.0);
        assert_eq!(pos, [10.5, 65.0, 10.5]);
        assert_eq!(yaw, 90.0);
    }

    #[test]
    fn item_audit_no_unknown() {
        let (total, counts) = audit_item_classes();
        assert!(total > 1700);
        let unknown = counts
            .iter()
            .find(|(c, _)| *c == ItemUse::Unknown)
            .map(|(_, n)| *n)
            .unwrap_or(0);
        assert_eq!(unknown, 0);
    }

    #[test]
    fn armor_math_vanilla() {
        // Full diamond (20 pts, toughness 8) vs 10 dmg:
        // eff = min(20, max(4, 20 - 10/4)) = 17.5 -> 10*(1-0.7)=3.0
        assert!((damage_after_armor(10.0, 20, 8.0, 0, 0) - 3.0).abs() < 1e-9);
        // No armor, protection IV x4 = EPF 16 -> 36% remains.
        assert!((damage_after_armor(10.0, 0, 0.0, 16, 0) - 3.6).abs() < 1e-9);
        assert_eq!(armor_toughness("minecraft:netherite_chestplate"), 3.0);
    }

    #[test]
    fn enchant_rules() {
        let mut list = Vec::new();
        apply_enchantment(&mut list, "minecraft:diamond_sword", "sharpness", 5, false).unwrap();
        assert!(apply_enchantment(&mut list, "minecraft:diamond_sword", "smite", 5, false).is_err());
        assert!(apply_enchantment(&mut list, "minecraft:diamond_sword", "protection", 4, false).is_err());
        assert!(apply_enchantment(&mut list, "minecraft:diamond_sword", "sharpness", 6, false).is_err());
        let (combined, _) = combine_enchants(
            &vec![("sharpness".into(), 4)],
            &vec![("sharpness".into(), 4), ("looting".into(), 3)],
        );
        assert_eq!(enchant_level(&combined, "sharpness"), 5);
        assert_eq!(enchant_level(&combined, "looting"), 3);
    }

    #[test]
    fn pvp_attack_and_knockback() {
        let ench = vec![("sharpness".into(), 5), ("knockback".into(), 2)];
        let hit = melee_attack(Some("minecraft:diamond_sword"), &ench, false, true, 0, 0, "player");
        // 7 + 3.0 sharpness = 10; kb 0.4 + 0.5*(2+1 sprint) = 1.9
        assert!((hit.damage - 10.0).abs() < 1e-9);
        assert!((hit.knockback - 1.9).abs() < 1e-9);
        let crit = melee_attack(Some("minecraft:diamond_sword"), &ench, true, false, 0, 0, "player");
        assert!(crit.critical && (crit.damage - 15.0).abs() < 1e-9);
        let v = knockback_velocity([0.0, 64.0, 0.0], [1.0, 64.0, 0.0], 0.4, 0.0);
        assert!((v[0] - 0.4).abs() < 1e-9 && (v[1] - 0.4).abs() < 1e-9);
        // Cross-dimension / out-of-reach PvP rejected.
        assert!(!can_attack_player([0.0, 64.0, 0.0], 0, 0, false, [1.0, 64.0, 0.0], 1, 0, false, true));
        assert!(!can_attack_player([0.0, 64.0, 0.0], 0, 0, false, [10.0, 64.0, 0.0], 0, 0, false, true));
        assert!(can_attack_player([0.0, 64.0, 0.0], 0, 0, false, [2.0, 64.0, 0.0], 0, 0, false, true));
    }

    #[test]
    fn creative_order_grouped() {
        let names = sorted_creative_names();
        assert!(names.len() > 1000);
        let cats: Vec<i32> = names.iter().map(|n| creative_category(n)).collect();
        assert!(cats.windows(2).all(|w| w[0] <= w[1]), "categories grouped");
    }
}
