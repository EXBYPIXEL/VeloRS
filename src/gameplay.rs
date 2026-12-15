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
    ("sweeping_edge", 3, None), // Java-only; no Bedrock id
    ("wind_burst", 3, Some(38)), ("density", 5, Some(39)),
    ("breach", 4, Some(40)),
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
        // Damage enchants also go on axes (book/anvil, vanilla);
        // knockback/fire/looting stay sword-only.
        "sharpness" | "smite" | "bane_of_arthropods" =>
            sword || short.ends_with("_axe"),
        "knockback" | "fire_aspect" | "looting" | "sweeping_edge" => sword,
        "density" | "breach" | "wind_burst" => short == "mace",
        "efficiency" | "silk_touch" => tool || short == "shears",
        "fortune" => tool,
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
    // 072: single source of truth (see gamemode_rules below):
    // spectator cannot attack anyone; creative/spectator targets
    // take no player damage. Adventure/creative attackers may hit.
    if !gamemode_rules(attacker_gamemode).attack_player
        || !gamemode_rules(target_gamemode).takes_damage
    {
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
    // 072-creative: exact vanilla menu rank (catalog order);
    // non-catalog items sink below the menu.
    let rank = crate::inventory::creative_order_rank(item_name);
    (0, rank.min(i32::MAX as usize) as i32, item_name.to_string())
}

pub fn sorted_creative_names() -> Vec<String> {
    // Catalog names in menu order (072-creative).
    crate::inventory::creative_catalog()
        .iter()
        .map(|e| e.name.to_string())
        .collect()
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


// ---------------------------------------------------------------------------
// 0.7.1: enchanting table / anvil / grindstone (Horizon adaptation)
// Adapted from Horizon (horizon-rust/horizon @ 350c892, LGPL-3.0-or-later)
// crates/horizon-items/src/enchant.rs: enchantment_cost_with (slot costs),
// select_with_value (modified level + weighted pick + extra-enchant loop)
// and available_results (min/max cost windows). Horizon reads these tables
// from Java datapacks; the constants below are the vanilla values both
// editions share, harmonised for Bedrock 1.21.50 (treasure enchants never
// come from the table; sweeping_edge is Java-only and excluded).
// ---------------------------------------------------------------------------

/// (name, weight, min_cost_base, min_cost_per_level, max_cost_offset,
///  treasure_only). min_cost(l) = base + per*(l-1); max = min + offset.
pub const ENCHANT_TABLE_DATA: &[(&str, i32, i32, i32, i32, bool)] = &[
    ("protection",10,1,11,20,false),("fire_protection",5,10,8,12,false),
    ("feather_falling",5,5,6,10,false),("blast_protection",2,5,8,12,false),
    ("projectile_protection",5,3,6,9,false),("thorns",1,10,20,50,false),
    ("respiration",2,10,10,30,false),("depth_strider",2,10,10,20,false),
    ("aqua_affinity",2,1,0,40,false),("sharpness",10,1,11,20,false),
    ("smite",5,5,8,20,false),("bane_of_arthropods",5,5,8,20,false),
    ("knockback",5,5,20,50,false),("fire_aspect",2,10,20,50,false),
    ("looting",2,15,9,50,false),("efficiency",10,1,10,50,false),
    ("silk_touch",1,15,0,50,false),("unbreaking",5,5,8,50,false),
    ("fortune",2,15,9,50,false),("power",10,1,10,15,false),
    ("punch",2,12,20,25,false),("flame",2,20,0,50,false),
    ("infinity",1,20,0,50,false),("luck_of_the_sea",2,15,9,50,false),
    ("lure",2,15,9,50,false),("impaling",2,1,8,20,false),
    ("riptide",2,17,7,50,false),("loyalty",5,12,7,50,false),
    ("channeling",1,25,0,50,false),("multishot",2,20,0,50,false),
    ("piercing",10,1,10,50,false),("quick_charge",5,12,20,50,false),
    ("frost_walker",2,10,10,25,true),("mending",2,25,25,75,true),
    ("curse_of_binding",1,25,25,75,true),
    ("curse_of_vanishing",1,25,25,75,true),
    ("soul_speed",1,10,10,25,true),("swift_sneak",1,25,25,75,true),
    // Bedrock 1.21.50: density/breach ARE table enchants (mace);
    // only wind_burst is treasure-only (ominous vault book).
    ("wind_burst",2,15,9,50,true),("density",5,5,8,20,false),
    ("breach",2,15,9,50,false),
];

pub fn enchant_weight(name: &str) -> Option<i32> {
    ENCHANT_TABLE_DATA.iter().find(|e| e.0 == name).map(|e| e.1)
}
pub fn enchant_is_treasure(name: &str) -> bool {
    ENCHANT_TABLE_DATA.iter().find(|e| e.0 == name).map(|e| e.5)
        .unwrap_or(false)
}
pub fn enchant_min_cost(name: &str, level: i32) -> Option<i32> {
    ENCHANT_TABLE_DATA.iter().find(|e| e.0 == name)
        .map(|e| e.2 + e.3 * (level.max(1) - 1))
}
pub fn enchant_max_cost(name: &str, level: i32) -> Option<i32> {
    ENCHANT_TABLE_DATA.iter().find(|e| e.0 == name)
        .map(|e| e.2 + e.3 * (level.max(1) - 1) + e.4)
}

/// Item enchantability (vanilla material table). 0 = table refuses it.
pub fn enchantability(item_name: &str) -> i32 {
    let s = short_name(item_name);
    if s == "book" { return 1; }
    if matches!(s, "bow" | "fishing_rod" | "trident" | "crossbow") {
        return 1;
    }
    if s == "mace" { return 15; }
    let (mat, _) = match s.split_once('_') { Some(v) => v, None => return 0 };
    let armor = crate::inventory::armor_info(item_name).is_some()
        || s == "turtle_helmet";
    match (mat, armor) {
        ("wooden", _) => 15, ("stone", _) => 5, ("iron", true) => 9,
        ("iron", false) => 14, ("golden", true) => 25,
        ("golden", false) => 22, ("diamond", _) => 10,
        ("netherite", _) => 15, ("leather", _) => 15,
        ("chainmail", _) => 12, ("turtle", _) => 9,
        _ => 0,
    }
}

/// Horizon `enchantment_cost_with`: the 3 table slot costs.
/// `r1` in 0..8, `r2` in 0..=bookshelves (caller rolls, seeded).
pub fn enchant_table_costs(bookshelves: i32, item_name: &str,
                           r1: i32, r2: i32) -> [i32; 3] {
    if enchantability(item_name) == 0 { return [0; 3]; }
    let shelves = bookshelves.clamp(0, 15);
    let selected = r1.clamp(0, 7) + 1 + (shelves >> 1)
        + r2.clamp(0, shelves);
    [(selected / 3).max(1), selected * 2 / 3 + 1,
     selected.max(shelves * 2)]
}

/// Horizon `available_results`: highest level of each applicable,
/// non-treasure enchant whose cost window contains `modified_level`.
pub fn available_enchants(item_name: &str, modified_level: i32)
    -> Vec<(&'static str, i32)>
{
    let book = short_name(item_name) == "book";
    let mut out = Vec::new();
    for e in ENCHANT_TABLE_DATA {
        if e.5 || !(book || enchant_applicable(e.0, item_name)) { continue; }
        let max = enchant_max_level(e.0).unwrap_or(1);
        for level in (1..=max).rev() {
            let lo = e.2 + e.3 * (level - 1);
            if modified_level >= lo && modified_level <= lo + e.4 {
                out.push((e.0, level));
                break;
            }
        }
    }
    out
}

/// Horizon `select_with_value`: modified level from the slot cost, then
/// weighted picks with the vanilla extra-enchant loop (cost halving).
/// `rolls` supplies uniform 0..1 values (seeded by caller); missing
/// rolls read as 0.5 so the function stays total.
pub fn select_table_enchants(item_name: &str, slot_cost: i32,
                             rolls: &[f64]) -> EnchantList {
    let value = enchantability(item_name);
    if value == 0 || slot_cost <= 0 { return Vec::new(); }
    let mut it = rolls.iter().copied();
    let mut next = move || it.next().unwrap_or(0.5).clamp(0.0, 0.999_999);
    let bound = value / 4 + 1;
    let mut cost = slot_cost + 1 + (next() * bound as f64) as i32
        + (next() * bound as f64) as i32;
    let span = (next() + next() - 1.0) * 0.15;
    cost = ((cost as f64 + cost as f64 * span).round() as i32).max(1);
    let mut available = available_enchants(item_name, cost);
    let mut results: EnchantList = Vec::new();
    let pick = |avail: &[(&'static str, i32)], roll: f64|
        -> Option<(&'static str, i32)> {
        let total: i32 = avail.iter()
            .map(|(n, _)| enchant_weight(n).unwrap_or(0)).sum();
        if total <= 0 { return None; }
        let mut idx = (roll * total as f64) as i32;
        for (n, l) in avail {
            idx -= enchant_weight(n).unwrap_or(0);
            if idx < 0 { return Some((*n, *l)); }
        }
        avail.last().copied()
    };
    if let Some(first) = pick(&available, next()) {
        results.push((first.0.to_string(), first.1));
    }
    while (next() * 50.0) as i32 <= cost {
        if let Some((last, _)) = results.last().cloned() {
            available.retain(|(n, _)| !enchants_conflict(&last, n)
                && *n != last);
        }
        if available.is_empty() { break; }
        match pick(&available, next()) {
            Some((n, l)) => results.push((n.to_string(), l)),
            None => break,
        }
        cost /= 2;
    }
    results
}

/// Anvil prior-work penalty: 2^uses - 1 levels (vanilla).
pub fn anvil_prior_work_cost(uses: i32) -> i32 {
    if uses <= 0 { 0 } else { (1i32 << uses.min(30)) - 1 }
}
/// Total anvil level cost; `None` = "Too Expensive!" (>39, survival).
pub fn anvil_total_cost(prior_uses_a: i32, prior_uses_b: i32,
                        work_cost: i32, rename: bool,
                        creative: bool) -> Option<i32> {
    let total = anvil_prior_work_cost(prior_uses_a)
        + anvil_prior_work_cost(prior_uses_b) + work_cost.max(0)
        + if rename { 1 } else { 0 };
    if total > 39 && !creative { None } else { Some(total) }
}
/// Enchant cost multiplier on the anvil: book half of item (vanilla
/// rarity multipliers 1/2/4/8 by weight 10/5/2/1).
pub fn anvil_enchant_cost(name: &str, level: i32, from_book: bool) -> i32 {
    let mult = match enchant_weight(name).unwrap_or(10) {
        10 => 1, 5 => 2, 2 => 4, _ => 8,
    };
    let cost = mult * level.max(1);
    if from_book { (cost / 2).max(1) } else { cost }
}

/// Grindstone: curses stay, everything else is stripped. Vanilla XP:
/// base = sum of min-costs of removed enchants; XP is uniform in
/// `ceil(base/2) ..= 2*ceil(base/2)-1` (`roll` in [0,1) picks it).
/// (Wave-2 fix: the old code returned roughly half that band.)
pub fn grindstone_result(list: &EnchantList, roll: f64)
    -> (EnchantList, i32)
{
    let kept: EnchantList = list.iter()
        .filter(|(n, _)| n.starts_with("curse_of_")).cloned().collect();
    let base: i32 = list.iter()
        .filter(|(n, _)| !n.starts_with("curse_of_"))
        .map(|(n, l)| enchant_min_cost(n, *l).unwrap_or(0)).sum();
    if base <= 0 { return (kept, 0); }
    let lo = (base + 1) / 2; // ceil(base/2)
    let span = lo; // lo ..= 2*lo-1 inclusive is `lo` values
    let xp = lo + (roll.clamp(0.0, 0.999_999) * span as f64) as i32;
    (kept, xp.min(2 * lo - 1))
}

/// Thorns: chance level*15%, damage 1..4 (caller rolls damage 0..4).
pub fn thorns_trigger(level: i32, roll: f64) -> Option<i32> {
    if level > 0 && roll < 0.15 * level as f64 {
        Some(1 + ((roll / (0.15 * level as f64)) * 4.0) as i32 % 4)
    } else { None }
}
/// Respiration: drowning damage delayed; effective air ticks before
/// first damage = 300 + 15s/level, and 1/(level+1) chance per tick
/// after that (caller compares roll).
pub fn respiration_air_ticks(level: i32) -> i64 {
    300 + 300 * level.max(0) as i64
}
/// Depth Strider water speed factor toward land speed (1/3 per level).
pub fn depth_strider_factor(level: i32) -> f64 {
    (level.clamp(0, 3) as f64) / 3.0
}
/// Soul Speed bonus on soul sand/soil: +0.03 + 0.01/level speed attr.
pub fn soul_speed_bonus(level: i32) -> f64 {
    if level > 0 { 0.03 + 0.01 * level as f64 } else { 0.0 }
}
/// Swift Sneak sneak-speed multiplier: 0.3 base + 0.15/level (cap 0.85
/// at III in vanilla terms of walk speed fraction).
pub fn swift_sneak_factor(level: i32) -> f64 {
    (0.3 + 0.15 * level.clamp(0, 3) as f64).min(0.85)
}
/// Frost Walker ice radius: 2 + level.
pub fn frost_walker_radius(level: i32) -> i32 {
    if level > 0 { 2 + level } else { 0 }
}
/// Knockback enchant extra horizontal velocity (0.5/level, vanilla).
pub fn knockback_enchant_bonus(level: i32) -> f64 {
    0.5 * level.max(0) as f64
}

// ---------------------------------------------------------------------------
// 072: Looting (vanilla loot-table semantics, harmonized to velors
// DropDef tables; Horizon loot is table-driven Java-shaped, so the
// formulas below are the vanilla rules, not a transplant).
// ---------------------------------------------------------------------------

/// Extra count a common drop gains from Looting: uniform 0..=level
/// (`roll` in [0,1)). Vanilla loot tables add `randint(0, looting)`
/// to most common-drop counts.
pub fn looting_bonus_count(level: i32, roll: f64) -> i32 {
    if level <= 0 { return 0; }
    ((roll.clamp(0.0, 0.999_999) * (level + 1) as f64) as i32)
        .min(level)
}

/// Rare-drop chance with Looting: +1% per level (wither skeleton
/// skull 2.5% -> 5.5% at Looting III, vanilla).
pub fn looting_rare_chance(base: f64, level: i32) -> f64 {
    (base + 0.01 * level.max(0) as f64).min(1.0)
}

/// Naturally-spawned equipment drop chance: 8.5% + 1%/Looting level.
pub fn equipment_drop_chance(looting_level: i32) -> f64 {
    0.085 + 0.01 * looting_level.max(0) as f64
}

/// Is a DropDef-style entry "rare" (chance-scaled by Looting)
/// rather than common (count-scaled)? Vanilla tables mark this
/// per-entry; velors tables encode rare drops as low chance.
pub fn looting_is_rare(chance: f64) -> bool { chance < 0.5 }

// ---------------------------------------------------------------------------
// 072: Gamemode interaction rules (survival 0 / creative 1 /
// adventure 2 / spectator 3) — pure guards, single source of truth.
//
// Vanilla Bedrock matrix (EXBY report: spectator could damage mobs
// because server::player_attack_mob had no gamemode guard at all;
// only the PvP branch checked, via can_attack_player):
//
//   action            survival creative adventure spectator
//   attack mob        yes      yes      yes       NO
//   attack player     yes      yes      yes       NO
//   break block       yes      instant  CanDestroy only  NO
//   place block       yes      yes      CanPlaceOn only  NO
//   interact block    yes      yes      yes*      NO
//   interact entity   yes      yes      yes       NO
//   use item (air)    yes      yes      yes       NO
//   pickup item/XP    yes      yes      yes       NO
//   takes damage      yes      void/kill only     yes  void/kill only
//   hunger drains     yes      no       yes       no
//   fly               no       yes      no        always (+noclip)
//   block collision   yes      yes      yes       NO (noclip)
//   mob targeting     yes      no       yes       no
//   invisible         no       no       no        yes
//   consumes item /
//   durability        yes      no       yes       n/a (cannot use)
//   * adventure: doors/buttons/levers/containers/beds yes; tools
//     that modify blocks (hoe/shovel/axe-strip/flint) no — those
//     are break/place-class edits, see can_modify_block_with_item.
//
// ItemStack has no CanPlaceOn/CanDestroy NBT yet, so adventure
// break/place currently deny everything (the lists are always
// empty) — that is the vanilla default for a plain item anyway.
// When stack NBT lands, pass the parsed lists to can_break_block /
// can_place_block; no other call site changes.
//
// server.rs hooks: PARALLEL_NOTES.md "072-gamemode" (exact lines).
// ---------------------------------------------------------------------------

pub const GAMEMODE_SURVIVAL: i32 = 0;
pub const GAMEMODE_CREATIVE: i32 = 1;
pub const GAMEMODE_ADVENTURE: i32 = 2;
pub const GAMEMODE_SPECTATOR: i32 = 3;

/// Clamp an untrusted/persisted mode into 0..=3 (config/persistence
/// already clamp the same way; guards below also normalise, so an
/// out-of-range value can never unlock spectator/creative powers
/// by accident — e.g. mode 99 behaves as spectator for *denials*
/// only via clamp, never as a new privileged mode).
pub fn normalize_gamemode(mode: i32) -> i32 {
    mode.clamp(0, 3)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GamemodeRules {
    pub attack_mob: bool,
    pub attack_player: bool,
    /// General block breaking (adventure: false; CanDestroy list
    /// may still allow a specific block — can_break_block).
    pub break_block: bool,
    pub instant_break: bool,
    /// General block placing (adventure: false; CanPlaceOn list
    /// may still allow a specific target — can_place_block).
    pub place_block: bool,
    /// Doors/buttons/levers/containers/beds and other hand use.
    pub interact_block: bool,
    pub open_container: bool,
    /// Feed/tame/trade/mount/frame/vehicle pop-off etc.
    pub interact_entity: bool,
    /// Eat/drink/throw/shoot/shield-raise in air.
    pub use_item: bool,
    pub pickup_item: bool,
    pub pickup_xp: bool,
    /// Ordinary damage (mob/player/fall/fire/...). Creative and
    /// spectator still take void + /kill: can_take_damage_cause.
    pub takes_damage: bool,
    pub hunger_drains: bool,
    pub can_fly: bool,
    /// Spectator flight is forced on, not toggleable off.
    pub forced_fly: bool,
    pub noclip: bool,
    pub collides_with_blocks: bool,
    pub mob_targetable: bool,
    pub invisible: bool,
    /// Item count / durability is spent on use.
    pub consumes_items: bool,
    pub can_sleep: bool,
    pub can_drop_item: bool,
    pub can_modify_inventory: bool,
    pub can_pick_block: bool,
}

pub fn gamemode_rules(mode: i32) -> GamemodeRules {
    match normalize_gamemode(mode) {
        GAMEMODE_CREATIVE => GamemodeRules {
            attack_mob: true, attack_player: true,
            break_block: true, instant_break: true,
            place_block: true, interact_block: true,
            open_container: true, interact_entity: true,
            use_item: true, pickup_item: true, pickup_xp: true,
            takes_damage: false, hunger_drains: false,
            can_fly: true, forced_fly: false,
            noclip: false, collides_with_blocks: true,
            mob_targetable: false, invisible: false,
            consumes_items: false, can_sleep: true,
            can_drop_item: true, can_modify_inventory: true,
            can_pick_block: true,
        },
        GAMEMODE_ADVENTURE => GamemodeRules {
            attack_mob: true, attack_player: true,
            break_block: false, instant_break: false,
            place_block: false, interact_block: true,
            open_container: true, interact_entity: true,
            use_item: true, pickup_item: true, pickup_xp: true,
            takes_damage: true, hunger_drains: true,
            can_fly: false, forced_fly: false,
            noclip: false, collides_with_blocks: true,
            mob_targetable: true, invisible: false,
            consumes_items: true, can_sleep: true,
            can_drop_item: true, can_modify_inventory: true,
            can_pick_block: true,
        },
        GAMEMODE_SPECTATOR => GamemodeRules {
            attack_mob: false, attack_player: false,
            break_block: false, instant_break: false,
            place_block: false, interact_block: false,
            open_container: false, interact_entity: false,
            use_item: false, pickup_item: false, pickup_xp: false,
            takes_damage: false, hunger_drains: false,
            can_fly: true, forced_fly: true,
            noclip: true, collides_with_blocks: false,
            mob_targetable: false, invisible: true,
            consumes_items: false, can_sleep: false,
            can_drop_item: false, can_modify_inventory: false,
            can_pick_block: false,
        },
        _ => GamemodeRules {
            attack_mob: true, attack_player: true,
            break_block: true, instant_break: false,
            place_block: true, interact_block: true,
            open_container: true, interact_entity: true,
            use_item: true, pickup_item: true, pickup_xp: true,
            takes_damage: true, hunger_drains: true,
            can_fly: false, forced_fly: false,
            noclip: false, collides_with_blocks: true,
            mob_targetable: true, invisible: false,
            consumes_items: true, can_sleep: true,
            can_drop_item: true, can_modify_inventory: true,
            can_pick_block: true,
        },
    }
}

pub fn is_spectator(mode: i32) -> bool {
    normalize_gamemode(mode) == GAMEMODE_SPECTATOR
}
pub fn is_creative(mode: i32) -> bool {
    normalize_gamemode(mode) == GAMEMODE_CREATIVE
}

/// THE reported bug, as a guard: may this player melee a mob (or a
/// vehicle/painting/frame pop-off, which rides the same packet)?
/// Dead players and spectators never may; reach/dimension are the
/// caller's existing checks (entities::player_attack_mob: 7.0
/// server tolerance, same dimension).
pub fn can_attack_mob(mode: i32, dead: bool) -> bool {
    !dead && gamemode_rules(mode).attack_mob
}

/// Same, with the reach/dimension validation the mob path needs
/// (mirrors can_attack_player's shape; 7.0 = existing mob tolerance
/// in entities::player_attack_mob, kept so latency behaviour does
/// not change under this fix).
#[allow(clippy::too_many_arguments)]
pub fn can_attack_mob_at(
    attacker_pos: [f64; 3],
    attacker_dim: i32,
    attacker_gamemode: i32,
    attacker_dead: bool,
    mob_pos: [f64; 3],
    mob_dim: i32,
    mob_dead: bool,
) -> bool {
    if mob_dead || attacker_dim != mob_dim
        || !can_attack_mob(attacker_gamemode, attacker_dead)
    {
        return false;
    }
    let d = ((attacker_pos[0] - mob_pos[0]).powi(2)
        + (attacker_pos[1] - mob_pos[1]).powi(2)
        + (attacker_pos[2] - mob_pos[2]).powi(2))
    .sqrt();
    d <= 7.0
}

/// Adventure break: only blocks named in the held item's
/// CanDestroy list. `can_destroy` is that list (empty until stack
/// NBT lands). Creative breaks anything incl. bedrock (hardness
/// gate stays at the call site); spectator breaks nothing.
pub fn can_break_block(
    mode: i32,
    dead: bool,
    block_name: &str,
    can_destroy: &[&str],
) -> bool {
    if dead {
        return false;
    }
    let rules = gamemode_rules(mode);
    if rules.break_block {
        return true;
    }
    normalize_gamemode(mode) == GAMEMODE_ADVENTURE
        && can_destroy.iter().any(|b| *b == block_name)
}

/// Adventure place: only onto blocks named in the held item's
/// CanPlaceOn list (`clicked_name` is the block clicked against).
pub fn can_place_block(
    mode: i32,
    dead: bool,
    clicked_name: &str,
    can_place_on: &[&str],
) -> bool {
    if dead {
        return false;
    }
    let rules = gamemode_rules(mode);
    if rules.place_block {
        return true;
    }
    normalize_gamemode(mode) == GAMEMODE_ADVENTURE
        && can_place_on.iter().any(|b| *b == clicked_name)
}

/// Item-on-block edits that rewrite a block (till/path/strip/
/// scrape/carve/bone-meal/bucket place+pickup/flint ignite/spawn
/// egg/entity-place): break/place-class, so adventure needs the
/// same CanPlaceOn/CanDestroy permission as placing — with no NBT
/// lists yet that means adventure cannot do them (vanilla: a plain
/// hoe in adventure cannot till). Hand interact (door/lever/
/// container/bed) is NOT this; see interact_block rule.
pub fn can_modify_block_with_item(
    mode: i32,
    dead: bool,
    clicked_name: &str,
    can_place_on: &[&str],
) -> bool {
    can_place_block(mode, dead, clicked_name, can_place_on)
}

pub fn can_interact_block(mode: i32, dead: bool) -> bool {
    !dead && gamemode_rules(mode).interact_block
}
pub fn can_interact_entity(mode: i32, dead: bool) -> bool {
    !dead && gamemode_rules(mode).interact_entity
}
pub fn can_use_item(mode: i32, dead: bool) -> bool {
    !dead && gamemode_rules(mode).use_item
}
pub fn can_pickup_item(mode: i32, dead: bool) -> bool {
    !dead && gamemode_rules(mode).pickup_item
}
pub fn can_pickup_xp(mode: i32, dead: bool) -> bool {
    !dead && gamemode_rules(mode).pickup_xp
}

/// Damage by cause. Survival/adventure: everything. Creative/
/// spectator: only void and /kill ("kill"/"generic_kill" command
/// causes) — fall/fire/mob/player/explosion/starve/... never land.
/// This is why tick_survival must still emit void damage for
/// creative/spectator (player.rs does) and damage_player must not
/// blanket-block modes 1|3 (server hook in PARALLEL_NOTES).
pub fn can_take_damage_cause(mode: i32, cause: &str) -> bool {
    if gamemode_rules(mode).takes_damage {
        return true;
    }
    matches!(cause, "void" | "kill" | "generic_kill")
}

/// Mob AI may acquire/keep this player as a target (hostile
/// nearest-player, enderman stare, valid_target). Creative and
/// spectator are never targeted; a mob that was targeting a player
/// who switches to creative/spectator must drop them (valid_target
/// already re-checks this every tick in entities.rs).
pub fn mob_can_target(mode: i32, dead: bool, spawned: bool) -> bool {
    spawned && !dead && gamemode_rules(mode).mob_targetable
}

/// Projectiles/explosions may hit this player at all (damage then
/// still routes through can_take_damage_cause). Spectator is
/// passed through; creative is not hit by mob projectiles and
/// takes no explosion damage. Player-thrown projectiles follow
/// PvP rules instead (can_attack_player + pvp toggle at the site).
pub fn projectile_can_hit_player(mode: i32, dead: bool) -> bool {
    !dead && gamemode_rules(mode).takes_damage
}
pub fn explosion_can_damage_player(mode: i32, dead: bool) -> bool {
    !dead && gamemode_rules(mode).takes_damage
}

/// Eating gate (use_item_air): spectator never; creative always
/// (hunger bar is decorative); survival AND adventure need
/// hunger < 20 unless always-edible. The old server check only
/// gated mode 0, so adventure ate at full hunger and spectator
/// ate at all.
pub fn can_eat(mode: i32, dead: bool, hunger: f32, always_edible: bool) -> bool {
    if !can_use_item(mode, dead) {
        return false;
    }
    if is_creative(mode) {
        return true;
    }
    always_edible || hunger < 20.0
}

/// Flight the server should honour: creative toggle, spectator
/// forced. Survival/adventure requests are refused even if the
/// client claims flying (set_flying / FLAG_START_FLYING /
/// RequestAbility). Elytra gliding is separate (not flight).
pub fn flight_allowed(mode: i32, requested: bool) -> bool {
    let rules = gamemode_rules(mode);
    rules.forced_fly || (rules.can_fly && requested)
}

/// Movement-correction leniency should follow real flight, not
/// "gamemode != survival" (the old auth-input check gave adventure
/// the 3.0-block flying tolerance).
pub fn movement_flight_tolerance(mode: i32, flying: bool, gliding: bool) -> bool {
    gliding || flight_allowed(mode, flying)
}

/// Server block-interact reach tolerance (existing values, kept):
/// creative 13, everyone else 7. Spectator reach is moot (no
/// interact) but returns 7 so a stray check cannot widen.
pub fn block_reach_tolerance(mode: i32) -> f64 {
    if is_creative(mode) { 13.0 } else { 7.0 }
}

/// Bedrock UpdateAbilities bool layer as a pure function, matching
/// packets::update_abilities_packet (build/mine: survival+creative
/// only — adventure false is vanilla; doors/containers/attack:
/// everyone but spectator; invulnerable+allow_flight:
/// creative+spectator; infinite resources: creative; no-clip:
/// spectator). Packets hook is optional (already correct there);
/// this pins the matrix in a test so it cannot drift silently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbilityFlags {
    pub build: bool,
    pub mine: bool,
    pub doors: bool,
    pub containers: bool,
    pub attack_players: bool,
    pub attack_mobs: bool,
    pub invulnerable: bool,
    pub flying: bool,
    pub allow_flight: bool,
    pub infinite_resources: bool,
    pub no_clip: bool,
}

pub fn ability_flags(mode: i32, flying: bool) -> AbilityFlags {
    let mode = normalize_gamemode(mode);
    let rules = gamemode_rules(mode);
    AbilityFlags {
        build: rules.break_block && rules.place_block
            || mode == GAMEMODE_CREATIVE,
        mine: mode == GAMEMODE_SURVIVAL || mode == GAMEMODE_CREATIVE,
        doors: rules.interact_block,
        containers: rules.open_container,
        attack_players: rules.attack_player,
        attack_mobs: rules.attack_mob,
        invulnerable: !rules.takes_damage,
        flying: flight_allowed(mode, flying),
        allow_flight: rules.can_fly,
        infinite_resources: mode == GAMEMODE_CREATIVE,
        no_clip: rules.noclip,
    }
}

#[cfg(test)]
mod tests_072_gamemode {
    use super::*;

    #[test]
    fn spectator_cannot_attack_anything() {
        // The EXBY report, pinned.
        assert!(!can_attack_mob(3, false));
        assert!(!can_attack_mob_at(
            [0.0, 64.0, 0.0], 0, 3, false, [1.0, 64.0, 0.0], 0, false));
        assert!(!can_attack_player(
            [0.0, 64.0, 0.0], 0, 3, false, [1.0, 64.0, 0.0], 0, 0,
            false, true));
        // Everyone else may hit mobs; dead players may not.
        for mode in [0, 1, 2] {
            assert!(can_attack_mob(mode, false), "mode {}", mode);
            assert!(can_attack_mob_at(
                [0.0, 64.0, 0.0], 0, mode, false,
                [2.0, 64.0, 0.0], 0, false));
            assert!(!can_attack_mob(mode, true));
        }
        // Reach / dimension / dead mob still validated.
        assert!(!can_attack_mob_at(
            [0.0, 64.0, 0.0], 0, 0, false, [20.0, 64.0, 0.0], 0, false));
        assert!(!can_attack_mob_at(
            [0.0, 64.0, 0.0], 0, 0, false, [1.0, 64.0, 0.0], 1, false));
        assert!(!can_attack_mob_at(
            [0.0, 64.0, 0.0], 0, 0, false, [1.0, 64.0, 0.0], 0, true));
        // Creative/adventure attackers may PvP a survival target;
        // creative/spectator targets take no PvP.
        for atk in [0, 1, 2] {
            assert!(can_attack_player(
                [0.0, 64.0, 0.0], 0, atk, false,
                [1.0, 64.0, 0.0], 0, 0, false, true));
            assert!(can_attack_player(
                [0.0, 64.0, 0.0], 0, atk, false,
                [1.0, 64.0, 0.0], 0, 2, false, true));
        }
        for tgt in [1, 3] {
            assert!(!can_attack_player(
                [0.0, 64.0, 0.0], 0, 0, false,
                [1.0, 64.0, 0.0], 0, tgt, false, true));
        }
    }

    #[test]
    fn break_place_adventure_lists() {
        for mode in [0, 1] {
            assert!(can_break_block(mode, false, "minecraft:stone", &[]));
            assert!(can_place_block(mode, false, "minecraft:stone", &[]));
        }
        assert!(gamemode_rules(1).instant_break);
        assert!(!gamemode_rules(0).instant_break);
        // Adventure: plain item breaks/places nothing; listed
        // CanDestroy/CanPlaceOn entries work, others do not.
        assert!(!can_break_block(2, false, "minecraft:stone", &[]));
        assert!(can_break_block(
            2, false, "minecraft:stone", &["minecraft:stone"]));
        assert!(!can_break_block(
            2, false, "minecraft:dirt", &["minecraft:stone"]));
        assert!(!can_place_block(2, false, "minecraft:grass_block", &[]));
        assert!(can_place_block(
            2, false, "minecraft:grass_block",
            &["minecraft:grass_block"]));
        // Spectator: nothing, even with lists. Dead: nothing.
        assert!(!can_break_block(
            3, false, "minecraft:stone", &["minecraft:stone"]));
        assert!(!can_place_block(
            3, false, "minecraft:stone", &["minecraft:stone"]));
        assert!(!can_break_block(0, true, "minecraft:stone", &[]));
        // Item-on-block edits follow place rules (adventure hoe).
        assert!(!can_modify_block_with_item(
            2, false, "minecraft:dirt", &[]));
        assert!(can_modify_block_with_item(
            0, false, "minecraft:dirt", &[]));
        assert!(!can_modify_block_with_item(
            3, false, "minecraft:dirt", &["minecraft:dirt"]));
    }

    #[test]
    fn interact_pickup_use_matrix() {
        for mode in [0, 1, 2] {
            assert!(can_interact_block(mode, false), "mode {}", mode);
            assert!(can_interact_entity(mode, false));
            assert!(can_use_item(mode, false));
            assert!(can_pickup_item(mode, false));
            assert!(can_pickup_xp(mode, false));
            assert!(gamemode_rules(mode).open_container);
            assert!(gamemode_rules(mode).can_sleep);
            assert!(gamemode_rules(mode).can_drop_item);
            assert!(gamemode_rules(mode).can_modify_inventory);
            assert!(gamemode_rules(mode).can_pick_block);
        }
        let spec = gamemode_rules(3);
        assert!(!can_interact_block(3, false));
        assert!(!can_interact_entity(3, false));
        assert!(!can_use_item(3, false));
        assert!(!can_pickup_item(3, false));
        assert!(!can_pickup_xp(3, false));
        assert!(!spec.open_container && !spec.can_sleep);
        assert!(!spec.can_drop_item && !spec.can_modify_inventory);
        assert!(!spec.can_pick_block);
        // Eating: adventure gated like survival, creative free,
        // spectator never.
        assert!(!can_eat(0, false, 20.0, false));
        assert!(!can_eat(2, false, 20.0, false));
        assert!(can_eat(2, false, 19.0, false));
        assert!(can_eat(0, false, 20.0, true));
        assert!(can_eat(1, false, 20.0, false));
        assert!(!can_eat(3, false, 0.0, true));
    }

    #[test]
    fn damage_hunger_fly_collision_targeting() {
        for mode in [0, 2] {
            assert!(can_take_damage_cause(mode, "fall"));
            assert!(can_take_damage_cause(mode, "player"));
            assert!(can_take_damage_cause(mode, "void"));
            assert!(gamemode_rules(mode).hunger_drains);
            assert!(gamemode_rules(mode).consumes_items);
            assert!(mob_can_target(mode, false, true));
            assert!(projectile_can_hit_player(mode, false));
            assert!(explosion_can_damage_player(mode, false));
            assert!(!flight_allowed(mode, true));
            assert!(gamemode_rules(mode).collides_with_blocks);
            assert!(!gamemode_rules(mode).noclip);
            assert!(!gamemode_rules(mode).invisible);
        }
        for mode in [1, 3] {
            assert!(!can_take_damage_cause(mode, "fall"));
            assert!(!can_take_damage_cause(mode, "player"));
            assert!(!can_take_damage_cause(mode, "starve"));
            assert!(can_take_damage_cause(mode, "void"));
            assert!(can_take_damage_cause(mode, "kill"));
            assert!(!gamemode_rules(mode).hunger_drains);
            assert!(!gamemode_rules(mode).consumes_items);
            assert!(!mob_can_target(mode, false, true));
            assert!(!projectile_can_hit_player(mode, false));
            assert!(!explosion_can_damage_player(mode, false));
            assert!(flight_allowed(mode, true));
        }
        // Spectator flight is forced; creative toggles.
        assert!(flight_allowed(3, false));
        assert!(!flight_allowed(1, false));
        assert!(gamemode_rules(3).noclip);
        assert!(!gamemode_rules(3).collides_with_blocks);
        assert!(gamemode_rules(3).invisible);
        assert!(gamemode_rules(1).collides_with_blocks);
        // Adventure gets no flying movement tolerance.
        assert!(!movement_flight_tolerance(2, true, false));
        assert!(movement_flight_tolerance(2, false, true)); // elytra
        assert!(movement_flight_tolerance(3, false, false));
        assert_eq!(block_reach_tolerance(1), 13.0);
        assert_eq!(block_reach_tolerance(3), 7.0);
        // Out-of-range modes clamp, never invent powers.
        assert_eq!(normalize_gamemode(99), 3);
        assert_eq!(normalize_gamemode(-5), 0);
        assert!(!can_attack_mob(99, false));
    }

    #[test]
    fn ability_flags_match_packets_matrix() {
        let surv = ability_flags(0, false);
        assert!(surv.build && surv.mine && surv.doors && surv.containers);
        assert!(surv.attack_players && surv.attack_mobs);
        assert!(!surv.invulnerable && !surv.allow_flight && !surv.no_clip);
        let adv = ability_flags(2, false);
        assert!(!adv.build && !adv.mine);
        assert!(adv.doors && adv.containers && adv.attack_mobs);
        assert!(!adv.allow_flight && !adv.infinite_resources);
        let crea = ability_flags(1, true);
        assert!(crea.build && crea.mine && crea.invulnerable);
        assert!(crea.flying && crea.allow_flight);
        assert!(crea.infinite_resources && !crea.no_clip);
        let spec = ability_flags(3, false);
        assert!(!spec.build && !spec.mine && !spec.doors);
        assert!(!spec.containers && !spec.attack_players);
        assert!(!spec.attack_mobs && spec.invulnerable);
        assert!(spec.flying && spec.allow_flight && spec.no_clip);
        assert!(!spec.infinite_resources);
    }
}

#[cfg(test)]
mod tests_071_enchant {
    use super::*;
    #[test]
    fn table_costs_and_selection() {
        // 15 shelves, max rolls: selected = 7+1+7+15 = 30.
        assert_eq!(enchant_table_costs(15, "minecraft:diamond_sword", 7, 15),
                   [10, 21, 30]);
        assert_eq!(enchant_table_costs(15, "minecraft:dirt", 7, 15), [0; 3]);
        assert_eq!(enchantability("minecraft:golden_pickaxe"), 22);
        assert_eq!(enchantability("minecraft:iron_chestplate"), 9);
        assert_eq!(enchant_id("wind_burst"), Some(38));
        assert_eq!(enchant_id("density"), Some(39));
        assert_eq!(enchant_id("breach"), Some(40));
        assert_eq!(enchant_id("sweeping_edge"), None);
        // Sharpness V window is 45..=65; never treasure from table.
        let avail = available_enchants("minecraft:diamond_sword", 50);
        assert!(avail.contains(&("sharpness", 5)));
        assert!(!avail.iter().any(|(n, _)| enchant_is_treasure(n)));
        let picks = select_table_enchants(
            "minecraft:diamond_sword", 30,
            &[0.9, 0.9, 0.9, 0.9, 0.1, 0.99]);
        assert!(!picks.is_empty());
        for (n, l) in &picks {
            assert!(enchant_applicable(n, "minecraft:diamond_sword"));
            assert!(*l >= 1 && *l <= enchant_max_level(n).unwrap());
        }
        // Axe takes sharpness via book; shears take silk touch.
        assert!(enchant_applicable("sharpness", "minecraft:diamond_axe"));
        assert!(!enchant_applicable("looting", "minecraft:diamond_axe"));
        assert!(enchant_applicable("silk_touch", "minecraft:shears"));
        assert!(!enchant_applicable("fortune", "minecraft:shears"));
    }
    #[test]
    fn anvil_and_grindstone() {
        assert_eq!(anvil_prior_work_cost(0), 0);
        assert_eq!(anvil_prior_work_cost(3), 7);
        assert_eq!(anvil_total_cost(5, 0, 10, false, false), None);
        assert_eq!(anvil_total_cost(5, 0, 10, false, true), Some(41));
        assert_eq!(anvil_enchant_cost("sharpness", 5, false), 5);
        assert_eq!(anvil_enchant_cost("mending", 1, true), 2); // weight2->x4, book half
        let list = vec![("sharpness".into(), 5),
                        ("curse_of_vanishing".into(), 1)];
        let (kept, xp) = grindstone_result(&list, 1.0);
        assert_eq!(kept, vec![("curse_of_vanishing".to_string(), 1)]);
        // min_cost(sharp V)=45; vanilla XP uniform 23..=45, roll 1 = top.
        assert_eq!(xp, 45);
        assert_eq!(grindstone_result(&list, 0.0).1, 23);
        assert!(thorns_trigger(3, 0.1).is_some());
        assert!(thorns_trigger(1, 0.5).is_none());
        assert_eq!(frost_walker_radius(2), 4);
    }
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

#[cfg(test)]
mod tests_072_looting {
    use super::*;
    #[test]
    fn looting_formulas() {
        assert_eq!(looting_bonus_count(0, 0.99), 0);
        assert_eq!(looting_bonus_count(3, 0.0), 0);
        assert_eq!(looting_bonus_count(3, 0.99), 3);
        assert_eq!(looting_bonus_count(3, 0.5), 2);
        assert!((looting_rare_chance(0.025, 3) - 0.055).abs() < 1e-9);
        assert!((equipment_drop_chance(0) - 0.085).abs() < 1e-9);
        assert!((equipment_drop_chance(3) - 0.115).abs() < 1e-9);
        assert!(looting_is_rare(0.025));
        assert!(!looting_is_rare(1.0));
    }
}

// ---------------------------------------------------------------------------
// 072-wave2-A: enchanting-table shelf geometry, slot charge, anvil
// rename/material-repair/degrade rules (wiki W97/W98, checklist
// #91/#92). Pure logic; server.rs wiring in PARALLEL_NOTES
// "072-wave2-A". Values are Bedrock 1.21.50 (rename cap 30 chars and
// rename-only >39 refused, unlike Java's 39 cap).
// ---------------------------------------------------------------------------

/// Bookshelf offsets that can power an enchanting table: the ring
/// two blocks away (dx,dz on the 5x5 perimeter), dy 0 or 1. The
/// one-block gap cell between table and shelf must be air — ANY
/// block there (torch, carpet, snow layer) blocks that shelf.
pub fn enchant_shelf_offsets() -> Vec<(i32, i32, i32)> {
    let mut out = Vec::new();
    for dy in 0..=1 {
        for dx in -2i32..=2 {
            for dz in -2i32..=2 {
                if dx.abs() == 2 || dz.abs() == 2 {
                    out.push((dx, dy, dz));
                }
            }
        }
    }
    out
}

/// Count powering bookshelves (capped at 15). `probe(dx,dy,dz)`
/// returns (is_bookshelf, gap_is_air) for that ring cell; the gap
/// cell is (dx/2, dy, dz/2) — the integrator probes both blocks.
pub fn count_enchant_bookshelves(
    probe: &dyn Fn(i32, i32, i32) -> (bool, bool),
) -> i32 {
    let mut n = 0;
    for (dx, dy, dz) in enchant_shelf_offsets() {
        let (shelf, gap_air) = probe(dx, dy, dz);
        if shelf && gap_air {
            n += 1;
        }
    }
    n.min(15)
}

/// Table slot charge: slot 0/1/2 costs 1/2/3 lapis AND 1/2/3
/// levels (the displayed requirement is separate). None = bad slot.
pub fn enchant_slot_charge(slot: i32) -> Option<(i32, i32)> {
    match slot {
        0 => Some((1, 1)),
        1 => Some((2, 2)),
        2 => Some((3, 3)),
        _ => None,
    }
}

/// May the player take table slot `slot` whose requirement (the
/// displayed number) is `requirement`? Survival needs level >=
/// requirement and enough lapis; creative needs neither. On success
/// the integrator deducts `enchant_slot_charge(slot)` and rerolls
/// the enchant seed.
pub fn enchant_slot_allowed(
    slot: i32,
    requirement: i32,
    player_level: i32,
    lapis: i32,
    creative: bool,
) -> bool {
    if requirement <= 0 {
        return false;
    }
    match enchant_slot_charge(slot) {
        None => false,
        Some((lapis_cost, _)) => {
            creative
                || (player_level >= requirement && lapis >= lapis_cost)
        }
    }
}

/// Bedrock anvil rename: 1..=30 characters (Java allows 50).
/// Empty = clear name, also allowed by vanilla.
pub fn anvil_rename_valid(name: &str) -> bool {
    name.chars().count() <= 30
}

/// Prior-work uses written to the anvil output: max(a,b)+1, except
/// a rename-only operation does not accumulate penalty.
pub fn anvil_next_uses(uses_a: i32, uses_b: i32, rename_only: bool) -> i32 {
    if rename_only {
        uses_a.max(0)
    } else {
        uses_a.max(uses_b).max(0) + 1
    }
}

/// Material repair on the anvil: each unit restores 25% of max
/// durability. Returns (units_consumed, new_remaining, level_cost)
/// for `units_available` units; cost is 1 level per unit. None when
/// nothing to repair / no material.
pub fn anvil_material_repair(
    max_durability: i32,
    remaining: i32,
    units_available: i32,
) -> Option<(i32, i32, i32)> {
    if max_durability <= 0 || remaining >= max_durability
        || units_available <= 0
    {
        return None;
    }
    let per_unit = ((max_durability as f64) * 0.25).ceil() as i32;
    let missing = max_durability - remaining.max(0);
    let needed = (missing + per_unit - 1) / per_unit;
    let used = needed.min(units_available);
    let restored = (remaining.max(0) + per_unit * used)
        .min(max_durability);
    Some((used, restored, used))
}

/// Repair material for a tool/armor item (anvil unit repair), if any.
pub fn anvil_repair_material(item_name: &str) -> Option<&'static str> {
    let s = short_name(item_name);
    let (mat, _) = s.split_once('_')?;
    Some(match mat {
        "wooden" => "minecraft:oak_planks",
        "stone" => "minecraft:cobblestone",
        "iron" => "minecraft:iron_ingot",
        "golden" => "minecraft:gold_ingot",
        "diamond" => "minecraft:diamond",
        "netherite" => "minecraft:netherite_ingot",
        "leather" => "minecraft:leather",
        "chainmail" => "minecraft:iron_ingot",
        "turtle" => "minecraft:scute",
        _ => return None,
    })
}

/// Anvil degradation: 12% chance per use to advance a wear stage
/// (anvil -> chipped -> damaged -> break). `roll` in [0,1).
pub fn anvil_degrades(roll: f64) -> bool {
    roll.clamp(0.0, 0.999_999) < 0.12
}

/// Next anvil wear stage block name; None = anvil breaks.
pub fn anvil_next_stage(block_name: &str) -> Option<&'static str> {
    match short_name(block_name) {
        "anvil" => Some("minecraft:chipped_anvil"),
        "chipped_anvil" => Some("minecraft:damaged_anvil"),
        _ => None,
    }
}

#[cfg(test)]
mod tests_072_wave2_enchant_anvil {
    use super::*;

    #[test]
    fn shelf_ring_and_gap_rule() {
        // 5x5 perimeter = 16 cells per layer, two layers.
        assert_eq!(enchant_shelf_offsets().len(), 32);
        // All shelves, all gaps air -> capped at 15.
        assert_eq!(count_enchant_bookshelves(&|_, _, _| (true, true)), 15);
        // A torch in every gap blocks every shelf.
        assert_eq!(count_enchant_bookshelves(&|_, _, _| (true, false)), 0);
        // Only the lower layer shelved -> 15 cap still (16 cells).
        assert_eq!(
            count_enchant_bookshelves(&|_, dy, _| (dy == 0, true)),
            15
        );
        // Three valid shelves.
        let three = |dx: i32, dy: i32, dz: i32| {
            (dy == 0 && dz == -2 && dx.abs() <= 1, true)
        };
        assert_eq!(count_enchant_bookshelves(&three), 3);
    }

    #[test]
    fn slot_charge_and_gate() {
        assert_eq!(enchant_slot_charge(0), Some((1, 1)));
        assert_eq!(enchant_slot_charge(2), Some((3, 3)));
        assert_eq!(enchant_slot_charge(3), None);
        assert!(enchant_slot_allowed(2, 30, 30, 3, false));
        assert!(!enchant_slot_allowed(2, 30, 29, 3, false));
        assert!(!enchant_slot_allowed(2, 30, 30, 2, false));
        assert!(enchant_slot_allowed(2, 30, 0, 0, true));
        assert!(!enchant_slot_allowed(0, 0, 99, 99, true));
        // Density/breach come from the table; wind burst does not.
        assert!(!enchant_is_treasure("density"));
        assert!(!enchant_is_treasure("breach"));
        assert!(enchant_is_treasure("wind_burst"));
        let mace = available_enchants("minecraft:mace", 30);
        assert!(mace.iter().any(|(n, _)| *n == "density"));
        assert!(!mace.iter().any(|(n, _)| *n == "wind_burst"));
    }

    #[test]
    fn anvil_bedrock_rules() {
        assert!(anvil_rename_valid(&"x".repeat(30)));
        assert!(!anvil_rename_valid(&"x".repeat(31)));
        // Bedrock: rename-only over 39 is refused (Java caps at 39).
        assert_eq!(anvil_total_cost(6, 0, 0, true, false), None);
        assert_eq!(anvil_next_uses(2, 5, false), 6);
        assert_eq!(anvil_next_uses(2, 5, true), 2);
        // Diamond pickaxe 1561: 25% = 391/unit (ceil).
        assert_eq!(
            anvil_material_repair(1561, 100, 64),
            Some((4, 1561, 4))
        );
        assert_eq!(
            anvil_material_repair(1561, 1500, 64),
            Some((1, 1561, 1))
        );
        assert_eq!(anvil_material_repair(1561, 1561, 64), None);
        assert_eq!(
            anvil_repair_material("minecraft:diamond_sword"),
            Some("minecraft:diamond")
        );
        assert_eq!(
            anvil_repair_material("minecraft:turtle_helmet"),
            Some("minecraft:scute")
        );
        assert!(anvil_degrades(0.11));
        assert!(!anvil_degrades(0.12));
        assert_eq!(
            anvil_next_stage("minecraft:anvil"),
            Some("minecraft:chipped_anvil")
        );
        assert_eq!(anvil_next_stage("minecraft:damaged_anvil"), None);
    }
}
