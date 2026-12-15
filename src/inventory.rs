//! Inventory / creative logic layer, ported from server.py:
//! item helpers (7074-7347), creative content (8422-8510), the Server
//! inventory methods (10289-10989) and the legacy normal-transaction
//! applier (11982-12066). No network code: packet *builders/parsers*
//! stay in `packets`; this module owns the state and the semantics.
//!
//! Slot-mapping contract (the final Python fix, PocketMine
//! ItemStackContainerIdTranslator): hotbar (28), inventory (29) and
//! combined (12) container slot ids are ABSOLUTE inventory indexes
//! 0-35 (0-8 hotbar, 9-35 main) — there is no +9 offset for the
//! inventory container. Crafting input (13) uses UI offsets 28-31
//! (2x2) / 32-35 (3x3 first row). The staged creative item lives in
//! created_output (60) slot 50; recipe-grid containers (15-21, 64-66)
//! are aliases for that staged item as a source and "put it back"
//! (destroy) as a destination.

use crate::packets::{
    self, container_name, creative_item, creative_items, is_recipe_grid_container,
    new_stack_id, InventoryAction, InventoryTransaction, ItemStack, PlayerState, SlotInfo,
    StackAction, StackRequest, StackResponseContainer, StackResponseEntry, StackResponseSlot,
    CONTAINER_ARMOR, CONTAINER_COMBINED, CONTAINER_CRAFTING_INPUT, CONTAINER_CREATED_OUTPUT,
    CONTAINER_CURSOR, CONTAINER_HOTBAR, CONTAINER_INVENTORY, CONTAINER_OFFHAND, WINDOW_ID_UI,
};
use crate::registry::registry;

/// 0.5.5 gameplay logic (spawn eggs, enchants, PvP, creative order).
#[path = "gameplay.rs"]
pub mod gameplay;
/// Vanilla item/system tables (food/potions/buckets/tools/redstone/
/// doors/beds), audit 2026-12-14; see docs/VANILLA_GAPS.md.
#[path = "items.rs"]
pub mod items;
use std::collections::HashMap;

pub use crate::packets::{
    block_runtime_id_for_item, is_block_item, is_placeable_item, max_stack_size,
    resolve_item_name,
};

/// UI slot of the staged creative item inside created_output (60).
pub const CREATED_OUTPUT_SLOT: u8 = 50;

// ---------------------------------------------------------------------------
// Item helpers (Python 7105-7348; tables already in packets, re-exported
// above, plus the pieces packets kept private)
// ---------------------------------------------------------------------------

/// Python `_ITEM_TO_BLOCK` + `item_to_block_name`: block placed by an
/// item, or None if the item places nothing.
pub fn item_to_block_name(item_name: &str) -> Option<String> {
    const MAP: &[(&str, &str)] = &[
        ("minecraft:redstone", "minecraft:redstone_wire"),
        ("minecraft:wheat_seeds", "minecraft:wheat"),
        ("minecraft:beetroot_seeds", "minecraft:beetroot"),
        ("minecraft:carrot", "minecraft:carrots"),
        ("minecraft:potato", "minecraft:potatoes"),
        ("minecraft:melon_seeds", "minecraft:melon_stem"),
        ("minecraft:pumpkin_seeds", "minecraft:pumpkin_stem"),
        ("minecraft:torchflower_seeds", "minecraft:torchflower_crop"),
        ("minecraft:pitcher_pod", "minecraft:pitcher_crop"),
        ("minecraft:sweet_berries", "minecraft:sweet_berry_bush"),
        ("minecraft:glow_berries", "minecraft:cave_vines"),
        ("minecraft:cocoa_beans", "minecraft:cocoa"),
        ("minecraft:string", "minecraft:trip_wire"),
        ("minecraft:water_bucket", "minecraft:water"),
        ("minecraft:lava_bucket", "minecraft:lava"),
        ("minecraft:powder_snow_bucket", "minecraft:powder_snow"),
        ("minecraft:sugar_cane", "minecraft:reeds"),
        ("minecraft:snow", "minecraft:snow_layer"),
        ("minecraft:banner", "minecraft:standing_banner"),
        ("minecraft:skull", "minecraft:skeleton_skull"),
        ("minecraft:shulker_box", "minecraft:undyed_shulker_box"),
        ("minecraft:comparator", "minecraft:unpowered_comparator"),
        ("minecraft:repeater", "minecraft:unpowered_repeater"),
        ("minecraft:oak_sign", "minecraft:standing_sign"),
        ("minecraft:dark_oak_sign", "minecraft:darkoak_standing_sign"),
    ];
    if item_name.is_empty() {
        return None;
    }
    if let Some((_, b)) = MAP.iter().find(|(k, _)| *k == item_name) {
        return Some(b.to_string());
    }
    let short = item_name.rsplit(':').next().unwrap_or(item_name);
    if let Some(rest) = short.strip_prefix("item.") {
        let cand = format!("minecraft:{}", rest);
        return if registry().blocks.contains_key(&cand) {
            Some(cand)
        } else {
            None
        };
    }
    if short.ends_with("_sign")
        && !short.contains("hanging")
        && !short.ends_with("_standing_sign")
        && !short.ends_with("_wall_sign")
    {
        let cand = format!("minecraft:{}_standing_sign", &short[..short.len() - 5]);
        return if registry().blocks.contains_key(&cand) {
            Some(cand)
        } else {
            None
        };
    }
    const NOT_PLACEABLE: &[&str] = &[
        "minecraft:air", "minecraft:fire", "minecraft:soul_fire",
        "minecraft:portal", "minecraft:end_portal", "minecraft:piston_head",
        "minecraft:moving_piston", "minecraft:moving_block",
        "minecraft:flowing_water", "minecraft:flowing_lava",
        "minecraft:water", "minecraft:lava", "minecraft:bubble_column",
        "minecraft:piston_arm_collision", "minecraft:sticky_piston_arm_collision",
    ];
    if NOT_PLACEABLE.contains(&item_name) {
        return None;
    }
    if registry().blocks.contains_key(item_name) {
        return Some(item_name.to_string());
    }
    None
}

/// Python `make_stack` (fresh stack id). None for an unregistered item
/// name (Python raises KeyError there).
pub fn make_stack(name: &str, count: i32, meta: u32) -> Option<ItemStack> {
    if registry().item_by_name.contains_key(name) {
        Some(ItemStack::new(name, count, meta))
    } else {
        None
    }
}

/// Python `clone_stack` (keeps the stack id unless the caller re-ids).
pub fn clone_stack(stack: &ItemStack, count: Option<i32>) -> ItemStack {
    stack.clone_count(count.unwrap_or(stack.count))
}

/// Python `same_item`.
pub fn same_item(a: &ItemStack, b: &ItemStack) -> bool {
    a.same_item(b)
}

/// Python `_stack_from_id`.
pub fn stack_from_id(nid: i16, count: i32, meta: u32, stack_id: i64) -> Option<ItemStack> {
    if nid == 0 || count <= 0 {
        return None;
    }
    let name = registry().item_by_id.get(&nid)?;
    Some(ItemStack::with_id(
        name.clone(),
        count,
        meta,
        if stack_id != 0 { stack_id } else { new_stack_id() },
    ))
}

/// Python `max_durability` (0 = indestructible / not a tool).
pub fn max_durability(name: &str) -> i64 {
    let short = name.rsplit(':').next().unwrap_or(name);
    match name {
        "minecraft:bow" => return 384,
        "minecraft:fishing_rod" | "minecraft:flint_and_steel" => return 64,
        "minecraft:shears" => return 238,
        "minecraft:trident" => return 250,
        "minecraft:shield" => return 336,
        "minecraft:elytra" => return 432,
        "minecraft:turtle_helmet" => return 275,
        "minecraft:crossbow" => return 465,
        "minecraft:brush" => return 64,
        "minecraft:mace" => return 500,
        "minecraft:carrot_on_a_stick" => return 25,
        "minecraft:warped_fungus_on_a_stick" => return 100,
        "minecraft:wolf_armor" => return 64,
        _ => {}
    }
    const MAT: &[(&str, i64)] = &[
        ("wooden", 59), ("stone", 131), ("iron", 250), ("golden", 32),
        ("diamond", 1561), ("netherite", 2031), ("leather", 55),
        ("chainmail", 165),
    ];
    for (mat, base) in MAT {
        if let Some(piece) = short.strip_prefix(&format!("{}_", mat)) {
            let armor_base = match piece {
                "helmet" => Some(11),
                "chestplate" => Some(16),
                "leggings" => Some(15),
                "boots" => Some(13),
                _ => None,
            };
            if let Some(ab) = armor_base {
                let mult = match *mat {
                    "leather" => 5,
                    "chainmail" | "iron" => 15,
                    "golden" => 7,
                    "diamond" => 33,
                    "netherite" => 37,
                    _ => 0,
                };
                return ab * mult;
            }
            return *base;
        }
    }
    0
}

/// Python `ARMOR_ITEMS`: (armor slot 0-3, armor points) for an item.
pub fn armor_info(name: &str) -> Option<(usize, i32)> {
    if name == "minecraft:turtle_helmet" {
        return Some((0, 2));
    }
    // material -> points for (helmet, chestplate, leggings, boots)
    const MATS: &[(&str, [i32; 4])] = &[
        ("leather", [1, 3, 2, 1]),
        ("chainmail", [2, 5, 4, 1]),
        ("iron", [2, 6, 5, 2]),
        ("golden", [2, 5, 3, 1]),
        ("diamond", [3, 8, 6, 3]),
        ("netherite", [3, 8, 6, 3]),
    ];
    let short = name.rsplit(':').next().unwrap_or(name);
    for (mat, points) in MATS {
        if let Some(piece) = short.strip_prefix(&format!("{}_", mat)) {
            let slot = match piece {
                "helmet" => 0,
                "chestplate" => 1,
                "leggings" => 2,
                "boots" => 3,
                _ => continue,
            };
            return Some((slot, points[slot]));
        }
    }
    None
}

/// Equipment slot an item right-click-equips into (worker-3):
/// 0 helmet, 1 chestplate, 2 leggings, 3 boots, 4 offhand.
/// Elytra is chest, carved pumpkin/mob heads are helmet, shield and
/// totem go offhand; armor_info alone missed all of those.
pub fn equip_slot(name: &str) -> Option<usize> {
    if let Some((slot, _)) = armor_info(name) {
        return Some(slot);
    }
    let short = name.rsplit(':').next().unwrap_or(name);
    match short {
        "elytra" => Some(1),
        "carved_pumpkin" => Some(0),
        "shield" | "totem_of_undying" => Some(4),
        _ if short.ends_with("_head") || short.ends_with("_skull") => Some(0),
        _ => None,
    }
}

/// Bedrock offhand whitelist (much narrower than Java): shield,
/// totem, maps, arrows/fireworks for crossbow/bow, nautilus shell.
pub fn offhand_allowed(name: &str) -> bool {
    let short = name.rsplit(':').next().unwrap_or(name);
    matches!(short, "shield" | "totem_of_undying" | "filled_map"
        | "empty_map" | "arrow" | "tipped_arrow" | "spectral_arrow"
        | "firework_rocket" | "nautilus_shell")
}

// ---------------------------------------------------------------------------
// Damage-cause taxonomy (0.7.0 player survival)
//
// Entity events carry the mob short name as the cause ("zombie",
// "vindicator", ...), so an allow-list of literal causes can never
// cover mob melee (that is why shields did not block it). Instead:
// known environment/bypass causes are listed, and every other cause
// is treated as an entity attack (armor applies, shield blocks).
// ---------------------------------------------------------------------------

/// How one damage cause interacts with armor / EPF / Resistance /
/// absorption / shield / hurt i-frames / exhaustion. Bedrock rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DamageProfile {
    /// Armor points + toughness reduce it (and armor takes durability).
    pub armor_applies: bool,
    /// Enchantment-protection kind fed to `protection_epf_total`
    /// ("fire" | "blast" | "projectile" | "fall" | "fireball" |
    /// "generic" = Protection only, "" = no EPF at all).
    pub epf_kind: &'static str,
    /// Resistance effect reduces it (all but void/starve/kill).
    pub resistance_applies: bool,
    /// Absorption hearts eat it first (all but void/kill).
    pub absorption_applies: bool,
    /// A raised shield negates it (frontal check is the caller's).
    pub shield_blockable: bool,
    /// Subject to the 10-tick hurt i-frame excess rule.
    pub hurt_frames_apply: bool,
    /// Taking it adds 0.1 exhaustion (armor-reducible damage only).
    pub exhaustion_applies: bool,
}

const fn profile(
    armor_applies: bool,
    epf_kind: &'static str,
    shield_blockable: bool,
) -> DamageProfile {
    DamageProfile {
        armor_applies,
        epf_kind,
        resistance_applies: true,
        absorption_applies: true,
        shield_blockable,
        hurt_frames_apply: true,
        exhaustion_applies: armor_applies,
    }
}

/// Classify a `damage_player` cause string. Unknown causes are
/// entity attacks (mob short names, "player", "melee", ...).
pub fn damage_profile(cause: &str) -> DamageProfile {
    let cause = cause.rsplit(':').next().unwrap_or(cause);
    match cause {
        // No reduction of any kind; totem/absorption also bypassed
        // by the caller for void. Hurt frames do not gate these.
        "void" | "out_of_world" | "kill" | "starve" | "starvation" => {
            DamageProfile {
                armor_applies: false,
                epf_kind: "",
                resistance_applies: false,
                absorption_applies: cause != "void"
                    && cause != "out_of_world" && cause != "kill",
                shield_blockable: false,
                hurt_frames_apply: false,
                exhaustion_applies: false,
            }
        }
        // Armor points bypassed, Protection EPF still applies.
        "fall" => profile(false, "fall", false),
        "drown" | "drowning" | "suffocation" | "in_wall" | "freeze"
        | "freezing" | "magic" | "wither" | "poison" | "fatal_poison"
        | "worldborder" | "outside_border" | "ender_pearl"
        | "dragon_breath" | "sonic_boom" | "warden_sonic" | "thorns" => {
            profile(false, "generic", false)
        }
        // Campfire: armor points do NOT reduce it, but Fire
        // Protection / Protection EPF and Resistance do.
        "campfire" | "soul_campfire" => profile(false, "fire", false),
        // Fire family: armor points DO reduce these in vanilla
        // (the old server code wrongly bypassed armor here).
        "fire" | "in_fire" | "on_fire" | "fire_tick" | "lava"
        | "magma" | "hot_floor" => profile(true, "fire", false),
        "explosion" | "blast" | "entity_explosion"
        | "block_explosion" => profile(true, "blast", true),
        "arrow" | "trident" | "projectile" | "shulker" | "llama"
        | "llama_spit" | "snowball" | "egg" | "wind_charge" => {
            profile(true, "projectile", true)
        }
        // Fireballs are both fire and projectile for EPF.
        "fireball" | "small_fireball" | "wither_skull" => {
            profile(true, "fireball", true)
        }
        // Contact / environment that armor reduces, shield does not.
        "cactus" | "sweet_berry_bush" | "wither_rose" | "lightning"
        | "lightning_bolt" | "cramming" | "fly_into_wall" | "kinetic"
        | "stalagmite" | "falling_block" | "anvil" => {
            profile(true, "generic", false)
        }
        // Non-physical entity attacks a shield cannot stop: guardian
        // beams, evoker fangs, warden sonic (rename the sonic cause
        // to "warden_sonic"; plain "warden" is its melee below).
        "guardian" | "elder_guardian" | "evocation_illager"
        | "evoker_fangs" => profile(true, "generic", false),
        // Everything else: mob melee (cause = mob short name),
        // player melee, generic entity damage.
        _ => profile(true, "generic", true),
    }
}

/// Armor durability lost per worn piece for one hit:
/// `max(1, floor(incoming / 4))`, only for armor-reducible causes.
/// `incoming` is the pre-reduction amount.
pub fn armor_durability_loss(amount: f64, cause: &str) -> i64 {
    if amount <= 0.0 || !damage_profile(cause).armor_applies {
        return 0;
    }
    ((amount / 4.0).floor() as i64).max(1)
}

/// Shield durability lost for one blocked hit: nothing below 3
/// damage, else `floor(amount) + 1`.
pub fn shield_durability_loss(amount: f64) -> i64 {
    if amount < 3.0 {
        0
    } else {
        amount.floor() as i64 + 1
    }
}

/// XP orbs dropped on death: `min(7 * level, 100)`.
pub fn death_xp_drop(level: i64) -> i64 {
    (7 * level.max(0)).min(100)
}

/// XP level for a total (vanilla curve, via packets).
pub fn xp_level_of(total: i64) -> i64 {
    packets::xp_level_and_progress(total).0
}

// ---------------------------------------------------------------------------
// Creative content: vanilla 1.21.50 catalog (072-creative)
//
// ROOT CAUSE of the messy / textureless creative menu EXBY reported:
// packets::creative_items dumped the whole item registry (1621
// entries) with meta 0, no NBT and the default block state, sorted by
// a heuristic family key. That list contained 111 items vanilla never
// shows (legacy meta-family ids like minecraft:wool / planks / log /
// dye / boat / skull / spawn_egg, technical blocks like allow / deny
// / border_block / camera / chalkboard / command blocks / structure
// block / jigsaw / barrier / info_update / unknown / deprecated_*,
// crop blocks, coral wall fans, double slabs, agent/npc eggs) and
// was missing every variant entry: 238 meta variants (46x3 potions,
// 42 tipped arrows, 16 beds, 16 banner colours, firework stars,
// goat horns, ominous bottles, locator map), 441 block-state forms
// (walls, slabs, stairs, candles, heads, glazed terracotta, ...)
// and 172 NBT forms (122 enchanted books, 17 banners incl. ominous,
// 17 firework rockets, 16 firework stars) — all rendered as their
// meta-0 / stateless / NBT-less form, i.e. wrong or textureless.
//
// The catalog below is the exact vanilla Bedrock 1.21.50 creative
// list in packet order (PocketMine BedrockData 2.15.0+bedrock-1.21.50
// creativeitems.json, the same source as our item/block registry),
// minus the 241 Education Edition entries (elements, compounds,
// balloons, glow sticks, hard glass, chemistry tables, ...) which a
// vanilla world does not show. 1713 entries: Construction 473,
// Nature 398, Equipment 315, Items 527. Protocol 766 CreativeContent
// has no group field (groups arrived in later protocols); the client
// assigns tabs itself and packet order is the in-tab order, so this
// order IS the menu order. Spawn eggs are the 81 vanilla eggs (no
// agent/npc/legacy spawn_egg); wither + ender-dragon eggs and the
// debug stick close the Items tab, as in vanilla.
//
// Line format: name|meta|block_states_b64|nbt_b64, with #1..#4 tab
// markers (1 construction, 2 nature, 3 equipment, 4 items).
// block_states_b64 is LE-NBT of the block states the client must be
// sent as the stack's block runtime id; nbt_b64 is LE-NBT for the
// item extra data (FF FF 01 + payload, gophertunnel protocol 766
// Writer.Item). packets.rs still builds the old list — see
// PARALLEL_NOTES.md 072-creative for the exact hook; until it lands,
// creative_category() below already returns true vanilla tabs so the
// old list at least groups correctly and junk sinks to the end.
// ---------------------------------------------------------------------------

/// Vanilla creative tab. Discriminants match the historical
/// creative_category() numbering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(i32)]
pub enum CreativeCategory {
    Construction = 1,
    Nature = 2,
    Equipment = 3,
    Items = 4,
}

/// One vanilla creative-menu entry, in menu order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CreativeEntry {
    pub name: &'static str,
    /// Aux/meta selecting the variant (potion type, colour, ...).
    pub meta: u32,
    pub category: CreativeCategory,
    /// Base64 LE-NBT block states for the stack's block runtime id,
    /// when the vanilla form is not the block's default state.
    pub block_states_b64: Option<&'static str>,
    /// Base64 LE-NBT item data for the stack extra data
    /// (enchanted books, banners, fireworks).
    pub nbt_b64: Option<&'static str>,
}

const CREATIVE_CATALOG_DATA: &str = "#1
minecraft:oak_planks|||
minecraft:spruce_planks|||
minecraft:birch_planks|||
minecraft:jungle_planks|||
minecraft:acacia_planks|||
minecraft:dark_oak_planks|||
minecraft:mangrove_planks|||
minecraft:cherry_planks|||
minecraft:pale_oak_planks|||
minecraft:bamboo_planks|||
minecraft:bamboo_mosaic|||
minecraft:crimson_planks|||
minecraft:warped_planks|||
minecraft:cobblestone_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:mossy_cobblestone_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:granite_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:diorite_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:andesite_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:sandstone_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:red_sandstone_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:stone_brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:mossy_stone_brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:nether_brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:red_nether_brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:end_stone_brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:prismarine_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:blackstone_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:polished_blackstone_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:polished_blackstone_brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:cobbled_deepslate_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:deepslate_tile_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:polished_deepslate_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:deepslate_brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:tuff_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:tuff_brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:polished_tuff_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:mud_brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:resin_brick_wall||CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA|
minecraft:oak_fence|||
minecraft:spruce_fence|||
minecraft:birch_fence|||
minecraft:jungle_fence|||
minecraft:acacia_fence|||
minecraft:dark_oak_fence|||
minecraft:mangrove_fence|||
minecraft:cherry_fence|||
minecraft:pale_oak_fence|||
minecraft:bamboo_fence|||
minecraft:nether_brick_fence|||
minecraft:crimson_fence|||
minecraft:warped_fence|||
minecraft:fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:spruce_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:birch_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:jungle_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:acacia_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:dark_oak_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:mangrove_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:cherry_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:pale_oak_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:bamboo_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:crimson_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:warped_fence_gate||CgAAAwkAZGlyZWN0aW9uAAAAAAELAGluX3dhbGxfYml0AAEIAG9wZW5fYml0AAA=|
minecraft:normal_stone_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:stone_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:mossy_cobblestone_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:oak_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:spruce_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:birch_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:jungle_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:acacia_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:dark_oak_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:mangrove_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:cherry_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:pale_oak_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:bamboo_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:bamboo_mosaic_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:stone_brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:mossy_stone_brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:sandstone_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:smooth_sandstone_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:red_sandstone_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:smooth_red_sandstone_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:granite_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:polished_granite_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:diorite_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:polished_diorite_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:andesite_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:polished_andesite_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:nether_brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:red_nether_brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:end_brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:quartz_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:smooth_quartz_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:purpur_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:prismarine_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:dark_prismarine_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:prismarine_bricks_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:crimson_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:warped_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:blackstone_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:polished_blackstone_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:polished_blackstone_brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:cobbled_deepslate_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:deepslate_tile_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:polished_deepslate_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:deepslate_brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:tuff_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:polished_tuff_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:tuff_brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:mud_brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:cut_copper_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:exposed_cut_copper_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:weathered_cut_copper_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:oxidized_cut_copper_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:waxed_cut_copper_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:waxed_exposed_cut_copper_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:waxed_weathered_cut_copper_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:waxed_oxidized_cut_copper_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:resin_brick_stairs||CgAAAQ8AdXBzaWRlX2Rvd25fYml0AAMQAHdlaXJkb19kaXJlY3Rpb24AAAAAAA==|
minecraft:wooden_door|||
minecraft:spruce_door|||
minecraft:birch_door|||
minecraft:jungle_door|||
minecraft:acacia_door|||
minecraft:dark_oak_door|||
minecraft:mangrove_door|||
minecraft:cherry_door|||
minecraft:pale_oak_door|||
minecraft:bamboo_door|||
minecraft:iron_door|||
minecraft:crimson_door|||
minecraft:warped_door|||
minecraft:copper_door|||
minecraft:exposed_copper_door|||
minecraft:weathered_copper_door|||
minecraft:oxidized_copper_door|||
minecraft:waxed_copper_door|||
minecraft:waxed_exposed_copper_door|||
minecraft:waxed_weathered_copper_door|||
minecraft:waxed_oxidized_copper_door|||
minecraft:trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:spruce_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:birch_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:jungle_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:acacia_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:dark_oak_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:mangrove_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:cherry_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:pale_oak_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:bamboo_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:iron_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:crimson_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:warped_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:copper_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:exposed_copper_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:weathered_copper_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:oxidized_copper_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:waxed_copper_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:waxed_exposed_copper_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:waxed_weathered_copper_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:waxed_oxidized_copper_trapdoor||CgAAAwkAZGlyZWN0aW9uAAAAAAEIAG9wZW5fYml0AAEPAHVwc2lkZV9kb3duX2JpdAAA|
minecraft:iron_bars|||
minecraft:glass|||
minecraft:white_stained_glass|||
minecraft:light_gray_stained_glass|||
minecraft:gray_stained_glass|||
minecraft:black_stained_glass|||
minecraft:brown_stained_glass|||
minecraft:red_stained_glass|||
minecraft:orange_stained_glass|||
minecraft:yellow_stained_glass|||
minecraft:lime_stained_glass|||
minecraft:green_stained_glass|||
minecraft:cyan_stained_glass|||
minecraft:light_blue_stained_glass|||
minecraft:blue_stained_glass|||
minecraft:purple_stained_glass|||
minecraft:magenta_stained_glass|||
minecraft:pink_stained_glass|||
minecraft:tinted_glass|||
minecraft:glass_pane|||
minecraft:white_stained_glass_pane|||
minecraft:light_gray_stained_glass_pane|||
minecraft:gray_stained_glass_pane|||
minecraft:black_stained_glass_pane|||
minecraft:brown_stained_glass_pane|||
minecraft:red_stained_glass_pane|||
minecraft:orange_stained_glass_pane|||
minecraft:yellow_stained_glass_pane|||
minecraft:lime_stained_glass_pane|||
minecraft:green_stained_glass_pane|||
minecraft:cyan_stained_glass_pane|||
minecraft:light_blue_stained_glass_pane|||
minecraft:blue_stained_glass_pane|||
minecraft:purple_stained_glass_pane|||
minecraft:magenta_stained_glass_pane|||
minecraft:pink_stained_glass_pane|||
minecraft:ladder||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:scaffolding||CgAAAwkAc3RhYmlsaXR5AAAAAAEPAHN0YWJpbGl0eV9jaGVjawAA|
minecraft:brick_block|||
minecraft:smooth_stone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:normal_stone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:cobblestone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:mossy_cobblestone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:oak_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:spruce_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:birch_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:jungle_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:acacia_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:dark_oak_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:mangrove_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:cherry_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:pale_oak_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:bamboo_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:bamboo_mosaic_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:stone_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:mossy_stone_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:sandstone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:cut_sandstone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:smooth_sandstone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:red_sandstone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:cut_red_sandstone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:smooth_red_sandstone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:granite_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:polished_granite_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:diorite_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:polished_diorite_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:andesite_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:polished_andesite_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:nether_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:red_nether_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:end_stone_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:quartz_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:smooth_quartz_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:purpur_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:prismarine_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:dark_prismarine_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:prismarine_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:crimson_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:warped_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:blackstone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:polished_blackstone_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:polished_blackstone_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:cobbled_deepslate_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:polished_deepslate_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:deepslate_tile_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:deepslate_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:tuff_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:polished_tuff_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:tuff_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:mud_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:cut_copper_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:exposed_cut_copper_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:weathered_cut_copper_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:oxidized_cut_copper_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:waxed_cut_copper_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:waxed_exposed_cut_copper_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:waxed_weathered_cut_copper_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:waxed_oxidized_cut_copper_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:resin_brick_slab||CgAACBcAbWluZWNyYWZ0OnZlcnRpY2FsX2hhbGYGAGJvdHRvbQA=|
minecraft:stone_bricks|||
minecraft:mossy_stone_bricks|||
minecraft:cracked_stone_bricks|||
minecraft:chiseled_stone_bricks|||
minecraft:smooth_stone|||
minecraft:end_bricks|||
minecraft:polished_blackstone_bricks|||
minecraft:cracked_polished_blackstone_bricks|||
minecraft:gilded_blackstone|||
minecraft:chiseled_polished_blackstone|||
minecraft:deepslate_tiles|||
minecraft:cracked_deepslate_tiles|||
minecraft:deepslate_bricks|||
minecraft:tuff_bricks|||
minecraft:cracked_deepslate_bricks|||
minecraft:chiseled_deepslate|||
minecraft:chiseled_tuff|||
minecraft:chiseled_tuff_bricks|||
minecraft:cobblestone|||
minecraft:mossy_cobblestone|||
minecraft:cobbled_deepslate|||
minecraft:sandstone|||
minecraft:chiseled_sandstone|||
minecraft:cut_sandstone|||
minecraft:smooth_sandstone|||
minecraft:red_sandstone|||
minecraft:chiseled_red_sandstone|||
minecraft:cut_red_sandstone|||
minecraft:smooth_red_sandstone|||
minecraft:coal_block|||
minecraft:dried_kelp_block|||
minecraft:copper_block|||
minecraft:weathered_copper|||
minecraft:exposed_copper|||
minecraft:oxidized_copper|||
minecraft:waxed_copper|||
minecraft:waxed_exposed_copper|||
minecraft:waxed_weathered_copper|||
minecraft:waxed_oxidized_copper|||
minecraft:copper_grate|||
minecraft:exposed_copper_grate|||
minecraft:weathered_copper_grate|||
minecraft:oxidized_copper_grate|||
minecraft:waxed_copper_grate|||
minecraft:waxed_exposed_copper_grate|||
minecraft:waxed_weathered_copper_grate|||
minecraft:waxed_oxidized_copper_grate|||
minecraft:cut_copper|||
minecraft:exposed_cut_copper|||
minecraft:weathered_cut_copper|||
minecraft:oxidized_cut_copper|||
minecraft:waxed_cut_copper|||
minecraft:waxed_exposed_cut_copper|||
minecraft:waxed_weathered_cut_copper|||
minecraft:waxed_oxidized_cut_copper|||
minecraft:chiseled_copper|||
minecraft:exposed_chiseled_copper|||
minecraft:weathered_chiseled_copper|||
minecraft:oxidized_chiseled_copper|||
minecraft:waxed_chiseled_copper|||
minecraft:waxed_exposed_chiseled_copper|||
minecraft:waxed_oxidized_chiseled_copper|||
minecraft:waxed_weathered_chiseled_copper|||
minecraft:copper_bulb||CgAAAQMAbGl0AAELAHBvd2VyZWRfYml0AAA=|
minecraft:exposed_copper_bulb||CgAAAQMAbGl0AAELAHBvd2VyZWRfYml0AAA=|
minecraft:weathered_copper_bulb||CgAAAQMAbGl0AAELAHBvd2VyZWRfYml0AAA=|
minecraft:oxidized_copper_bulb||CgAAAQMAbGl0AAELAHBvd2VyZWRfYml0AAA=|
minecraft:waxed_copper_bulb||CgAAAQMAbGl0AAELAHBvd2VyZWRfYml0AAA=|
minecraft:waxed_exposed_copper_bulb||CgAAAQMAbGl0AAELAHBvd2VyZWRfYml0AAA=|
minecraft:waxed_weathered_copper_bulb||CgAAAQMAbGl0AAELAHBvd2VyZWRfYml0AAA=|
minecraft:waxed_oxidized_copper_bulb||CgAAAQMAbGl0AAELAHBvd2VyZWRfYml0AAA=|
minecraft:iron_block|||
minecraft:gold_block|||
minecraft:emerald_block|||
minecraft:diamond_block|||
minecraft:lapis_block|||
minecraft:raw_copper_block|||
minecraft:raw_iron_block|||
minecraft:raw_gold_block|||
minecraft:quartz_block||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:quartz_bricks|||
minecraft:quartz_pillar||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:chiseled_quartz_block||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:smooth_quartz||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:prismarine|||
minecraft:prismarine_bricks|||
minecraft:dark_prismarine|||
minecraft:slime|||
minecraft:honey_block|||
minecraft:honeycomb_block|||
minecraft:resin_block|||
minecraft:hay_block||CgAAAwoAZGVwcmVjYXRlZAAAAAAICwBwaWxsYXJfYXhpcwEAeQA=|
minecraft:bone_block||CgAAAwoAZGVwcmVjYXRlZAAAAAAICwBwaWxsYXJfYXhpcwEAeQA=|
minecraft:resin_bricks|||
minecraft:chiseled_resin_bricks|||
minecraft:nether_brick|||
minecraft:red_nether_brick|||
minecraft:chiseled_nether_bricks|||
minecraft:cracked_nether_bricks|||
minecraft:netherite_block|||
minecraft:lodestone|||
minecraft:white_wool|||
minecraft:light_gray_wool|||
minecraft:gray_wool|||
minecraft:black_wool|||
minecraft:brown_wool|||
minecraft:red_wool|||
minecraft:orange_wool|||
minecraft:yellow_wool|||
minecraft:lime_wool|||
minecraft:green_wool|||
minecraft:cyan_wool|||
minecraft:light_blue_wool|||
minecraft:blue_wool|||
minecraft:purple_wool|||
minecraft:magenta_wool|||
minecraft:pink_wool|||
minecraft:white_carpet|||
minecraft:light_gray_carpet|||
minecraft:gray_carpet|||
minecraft:black_carpet|||
minecraft:brown_carpet|||
minecraft:red_carpet|||
minecraft:orange_carpet|||
minecraft:yellow_carpet|||
minecraft:lime_carpet|||
minecraft:green_carpet|||
minecraft:cyan_carpet|||
minecraft:light_blue_carpet|||
minecraft:blue_carpet|||
minecraft:purple_carpet|||
minecraft:magenta_carpet|||
minecraft:pink_carpet|||
minecraft:white_concrete_powder|||
minecraft:light_gray_concrete_powder|||
minecraft:gray_concrete_powder|||
minecraft:black_concrete_powder|||
minecraft:brown_concrete_powder|||
minecraft:red_concrete_powder|||
minecraft:orange_concrete_powder|||
minecraft:yellow_concrete_powder|||
minecraft:lime_concrete_powder|||
minecraft:green_concrete_powder|||
minecraft:cyan_concrete_powder|||
minecraft:light_blue_concrete_powder|||
minecraft:blue_concrete_powder|||
minecraft:purple_concrete_powder|||
minecraft:magenta_concrete_powder|||
minecraft:pink_concrete_powder|||
minecraft:white_concrete|||
minecraft:light_gray_concrete|||
minecraft:gray_concrete|||
minecraft:black_concrete|||
minecraft:brown_concrete|||
minecraft:red_concrete|||
minecraft:orange_concrete|||
minecraft:yellow_concrete|||
minecraft:lime_concrete|||
minecraft:green_concrete|||
minecraft:cyan_concrete|||
minecraft:light_blue_concrete|||
minecraft:blue_concrete|||
minecraft:purple_concrete|||
minecraft:magenta_concrete|||
minecraft:pink_concrete|||
minecraft:hardened_clay|||
minecraft:white_terracotta|||
minecraft:light_gray_terracotta|||
minecraft:gray_terracotta|||
minecraft:black_terracotta|||
minecraft:brown_terracotta|||
minecraft:red_terracotta|||
minecraft:orange_terracotta|||
minecraft:yellow_terracotta|||
minecraft:lime_terracotta|||
minecraft:green_terracotta|||
minecraft:cyan_terracotta|||
minecraft:light_blue_terracotta|||
minecraft:blue_terracotta|||
minecraft:purple_terracotta|||
minecraft:magenta_terracotta|||
minecraft:pink_terracotta|||
minecraft:white_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:silver_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:gray_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:black_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:brown_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:red_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:orange_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:yellow_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:lime_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:green_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:cyan_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:light_blue_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:blue_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:purple_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:magenta_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:pink_glazed_terracotta||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:purpur_block||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:purpur_pillar||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:packed_mud|||
minecraft:mud_bricks|||
minecraft:nether_wart_block|||
minecraft:warped_wart_block|||
minecraft:shroomlight|||
minecraft:crimson_nylium|||
minecraft:warped_nylium|||
minecraft:netherrack|||
minecraft:soul_soil|||
#2
minecraft:grass_block|||
minecraft:podzol|||
minecraft:mycelium|||
minecraft:grass_path|||
minecraft:dirt|||
minecraft:coarse_dirt|||
minecraft:dirt_with_roots|||
minecraft:farmland||CgAAAxIAbW9pc3R1cml6ZWRfYW1vdW50AAAAAAA=|
minecraft:mud|||
minecraft:clay|||
minecraft:iron_ore|||
minecraft:gold_ore|||
minecraft:diamond_ore|||
minecraft:lapis_ore|||
minecraft:redstone_ore|||
minecraft:coal_ore|||
minecraft:copper_ore|||
minecraft:emerald_ore|||
minecraft:quartz_ore|||
minecraft:nether_gold_ore|||
minecraft:ancient_debris|||
minecraft:deepslate_iron_ore|||
minecraft:deepslate_gold_ore|||
minecraft:deepslate_diamond_ore|||
minecraft:deepslate_lapis_ore|||
minecraft:deepslate_redstone_ore|||
minecraft:deepslate_emerald_ore|||
minecraft:deepslate_coal_ore|||
minecraft:deepslate_copper_ore|||
minecraft:stone|||
minecraft:granite|||
minecraft:diorite|||
minecraft:andesite|||
minecraft:blackstone|||
minecraft:deepslate||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:tuff|||
minecraft:basalt||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:polished_granite|||
minecraft:polished_diorite|||
minecraft:polished_andesite|||
minecraft:polished_blackstone|||
minecraft:polished_deepslate|||
minecraft:polished_tuff|||
minecraft:polished_basalt||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:smooth_basalt|||
minecraft:gravel|||
minecraft:sand|||
minecraft:red_sand|||
minecraft:cactus||CgAAAwMAYWdlAAAAAAA=|
minecraft:oak_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_oak_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:spruce_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_spruce_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:birch_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_birch_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:jungle_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_jungle_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:acacia_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_acacia_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:dark_oak_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_dark_oak_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:mangrove_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_mangrove_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:cherry_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_cherry_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:pale_oak_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_pale_oak_log||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:crimson_stem||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_crimson_stem||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:warped_stem||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_warped_stem||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:oak_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_oak_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:spruce_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_spruce_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:birch_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_birch_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:jungle_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_jungle_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:acacia_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_acacia_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:dark_oak_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_dark_oak_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:mangrove_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_mangrove_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:cherry_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_cherry_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:pale_oak_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_pale_oak_wood||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:crimson_hyphae||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_crimson_hyphae||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:warped_hyphae||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_warped_hyphae||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:bamboo_block||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:stripped_bamboo_block||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:oak_leaves||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:spruce_leaves||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:birch_leaves||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:jungle_leaves||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:acacia_leaves||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:dark_oak_leaves||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:mangrove_leaves||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:cherry_leaves||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:pale_oak_leaves||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:azalea_leaves||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:azalea_leaves_flowered||CgAAAQ4AcGVyc2lzdGVudF9iaXQAAQoAdXBkYXRlX2JpdAAA|
minecraft:oak_sapling||CgAAAQcAYWdlX2JpdAAA|
minecraft:spruce_sapling||CgAAAQcAYWdlX2JpdAAA|
minecraft:birch_sapling||CgAAAQcAYWdlX2JpdAAA|
minecraft:jungle_sapling||CgAAAQcAYWdlX2JpdAAA|
minecraft:acacia_sapling||CgAAAQcAYWdlX2JpdAAA|
minecraft:dark_oak_sapling||CgAAAQcAYWdlX2JpdAAA|
minecraft:mangrove_propagule||CgAAAQcAaGFuZ2luZwADDwBwcm9wYWd1bGVfc3RhZ2UAAAAAAA==|
minecraft:cherry_sapling||CgAAAQcAYWdlX2JpdAAA|
minecraft:pale_oak_sapling||CgAAAQcAYWdlX2JpdAAA|
minecraft:bee_nest||CgAAAwkAZGlyZWN0aW9uAAAAAAMLAGhvbmV5X2xldmVsAAAAAAA=|
minecraft:wheat_seeds|||
minecraft:pumpkin_seeds|||
minecraft:melon_seeds|||
minecraft:beetroot_seeds|||
minecraft:torchflower_seeds|||
minecraft:pitcher_pod|||
minecraft:wheat|||
minecraft:beetroot|||
minecraft:potato|||
minecraft:poisonous_potato|||
minecraft:carrot|||
minecraft:golden_carrot|||
minecraft:apple|||
minecraft:golden_apple|||
minecraft:enchanted_golden_apple|||
minecraft:melon_block|||
minecraft:melon_slice|||
minecraft:glistering_melon_slice|||
minecraft:sweet_berries|||
minecraft:glow_berries|||
minecraft:pumpkin||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgA|
minecraft:carved_pumpkin||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgA|
minecraft:lit_pumpkin||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgA|
minecraft:honeycomb|||
minecraft:resin_clump||CgAAAxkAbXVsdGlfZmFjZV9kaXJlY3Rpb25fYml0cwAAAAAA|
minecraft:fern|||
minecraft:large_fern||CgAAAQ8AdXBwZXJfYmxvY2tfYml0AAA=|
minecraft:short_grass|||
minecraft:tall_grass||CgAAAQ8AdXBwZXJfYmxvY2tfYml0AAA=|
minecraft:nether_sprouts|||
minecraft:fire_coral|||
minecraft:brain_coral|||
minecraft:bubble_coral|||
minecraft:tube_coral|||
minecraft:horn_coral|||
minecraft:dead_fire_coral|||
minecraft:dead_brain_coral|||
minecraft:dead_bubble_coral|||
minecraft:dead_tube_coral|||
minecraft:dead_horn_coral|||
minecraft:fire_coral_fan||CgAAAxMAY29yYWxfZmFuX2RpcmVjdGlvbgAAAAAA|
minecraft:brain_coral_fan||CgAAAxMAY29yYWxfZmFuX2RpcmVjdGlvbgAAAAAA|
minecraft:bubble_coral_fan||CgAAAxMAY29yYWxfZmFuX2RpcmVjdGlvbgAAAAAA|
minecraft:tube_coral_fan||CgAAAxMAY29yYWxfZmFuX2RpcmVjdGlvbgAAAAAA|
minecraft:horn_coral_fan||CgAAAxMAY29yYWxfZmFuX2RpcmVjdGlvbgAAAAAA|
minecraft:dead_fire_coral_fan||CgAAAxMAY29yYWxfZmFuX2RpcmVjdGlvbgAAAAAA|
minecraft:dead_brain_coral_fan||CgAAAxMAY29yYWxfZmFuX2RpcmVjdGlvbgAAAAAA|
minecraft:dead_bubble_coral_fan||CgAAAxMAY29yYWxfZmFuX2RpcmVjdGlvbgAAAAAA|
minecraft:dead_tube_coral_fan||CgAAAxMAY29yYWxfZmFuX2RpcmVjdGlvbgAAAAAA|
minecraft:dead_horn_coral_fan||CgAAAxMAY29yYWxfZmFuX2RpcmVjdGlvbgAAAAAA|
minecraft:crimson_roots|||
minecraft:warped_roots|||
minecraft:dandelion|||
minecraft:poppy|||
minecraft:blue_orchid|||
minecraft:allium|||
minecraft:azure_bluet|||
minecraft:red_tulip|||
minecraft:orange_tulip|||
minecraft:white_tulip|||
minecraft:pink_tulip|||
minecraft:oxeye_daisy|||
minecraft:cornflower|||
minecraft:lily_of_the_valley|||
minecraft:sunflower||CgAAAQ8AdXBwZXJfYmxvY2tfYml0AAA=|
minecraft:lilac||CgAAAQ8AdXBwZXJfYmxvY2tfYml0AAA=|
minecraft:rose_bush||CgAAAQ8AdXBwZXJfYmxvY2tfYml0AAA=|
minecraft:peony||CgAAAQ8AdXBwZXJfYmxvY2tfYml0AAA=|
minecraft:pitcher_plant||CgAAAQ8AdXBwZXJfYmxvY2tfYml0AAA=|
minecraft:pink_petals||CgAAAwYAZ3Jvd3RoAAAAAAgcAG1pbmVjcmFmdDpjYXJkaW5hbF9kaXJlY3Rpb24FAHNvdXRoAA==|
minecraft:wither_rose|||
minecraft:torchflower|||
minecraft:closed_eyeblossom|||
minecraft:open_eyeblossom|||
minecraft:white_dye|||
minecraft:light_gray_dye|||
minecraft:gray_dye|||
minecraft:black_dye|||
minecraft:brown_dye|||
minecraft:red_dye|||
minecraft:orange_dye|||
minecraft:yellow_dye|||
minecraft:lime_dye|||
minecraft:green_dye|||
minecraft:cyan_dye|||
minecraft:light_blue_dye|||
minecraft:blue_dye|||
minecraft:purple_dye|||
minecraft:magenta_dye|||
minecraft:pink_dye|||
minecraft:ink_sac|||
minecraft:glow_ink_sac|||
minecraft:cocoa_beans|||
minecraft:lapis_lazuli|||
minecraft:bone_meal|||
minecraft:vine||CgAAAxMAdmluZV9kaXJlY3Rpb25fYml0cwAAAAAA|
minecraft:weeping_vines||CgAAAxEAd2VlcGluZ192aW5lc19hZ2UAAAAAAA==|
minecraft:twisting_vines||CgAAAxIAdHdpc3RpbmdfdmluZXNfYWdlAAAAAAA=|
minecraft:waterlily|||
minecraft:seagrass||CgAACA4Ac2VhX2dyYXNzX3R5cGUHAGRlZmF1bHQA|
minecraft:kelp|||
minecraft:deadbush|||
minecraft:bamboo||CgAAAQcAYWdlX2JpdAAIEABiYW1ib29fbGVhZl9zaXplCQBub19sZWF2ZXMIFgBiYW1ib29fc3RhbGtfdGhpY2tuZXNzBAB0aGluAA==|
minecraft:snow|||
minecraft:ice|||
minecraft:packed_ice|||
minecraft:blue_ice|||
minecraft:snow_layer||CgAAAQsAY292ZXJlZF9iaXQAAwYAaGVpZ2h0AAAAAAA=|
minecraft:pointed_dripstone||CgAACBMAZHJpcHN0b25lX3RoaWNrbmVzcwMAdGlwAQcAaGFuZ2luZwEA|
minecraft:dripstone_block|||
minecraft:moss_carpet|||
minecraft:moss_block|||
minecraft:pale_moss_carpet||CgAACBoAcGFsZV9tb3NzX2NhcnBldF9zaWRlX2Vhc3QEAG5vbmUIGwBwYWxlX21vc3NfY2FycGV0X3NpZGVfbm9ydGgEAG5vbmUIGwBwYWxlX21vc3NfY2FycGV0X3NpZGVfc291dGgEAG5vbmUIGgBwYWxlX21vc3NfY2FycGV0X3NpZGVfd2VzdAQAbm9uZQEPAHVwcGVyX2Jsb2NrX2JpdAAA|
minecraft:pale_moss_block|||
minecraft:pale_hanging_moss||CgAAAQMAdGlwAAA=|
minecraft:hanging_roots|||
minecraft:mangrove_roots|||
minecraft:muddy_mangrove_roots||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:big_dripleaf||CgAAAREAYmlnX2RyaXBsZWFmX2hlYWQBCBEAYmlnX2RyaXBsZWFmX3RpbHQEAG5vbmUIHABtaW5lY3JhZnQ6Y2FyZGluYWxfZGlyZWN0aW9uBQBzb3V0aAA=|
minecraft:small_dripleaf_block||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgQAZWFzdAEPAHVwcGVyX2Jsb2NrX2JpdAEA|
minecraft:spore_blossom|||
minecraft:azalea|||
minecraft:flowering_azalea|||
minecraft:glow_lichen||CgAAAxkAbXVsdGlfZmFjZV9kaXJlY3Rpb25fYml0cz8AAAAA|
minecraft:amethyst_block|||
minecraft:budding_amethyst|||
minecraft:amethyst_cluster||CgAACBQAbWluZWNyYWZ0OmJsb2NrX2ZhY2UCAHVwAA==|
minecraft:large_amethyst_bud||CgAACBQAbWluZWNyYWZ0OmJsb2NrX2ZhY2UCAHVwAA==|
minecraft:medium_amethyst_bud||CgAACBQAbWluZWNyYWZ0OmJsb2NrX2ZhY2UCAHVwAA==|
minecraft:small_amethyst_bud||CgAACBQAbWluZWNyYWZ0OmJsb2NrX2ZhY2UCAHVwAA==|
minecraft:calcite|||
minecraft:chicken|||
minecraft:porkchop|||
minecraft:beef|||
minecraft:mutton|||
minecraft:rabbit|||
minecraft:cod|||
minecraft:salmon|||
minecraft:tropical_fish|||
minecraft:pufferfish|||
minecraft:brown_mushroom|||
minecraft:red_mushroom|||
minecraft:crimson_fungus|||
minecraft:warped_fungus|||
minecraft:brown_mushroom_block||CgAAAxIAaHVnZV9tdXNocm9vbV9iaXRzDgAAAAA=|
minecraft:red_mushroom_block||CgAAAxIAaHVnZV9tdXNocm9vbV9iaXRzDgAAAAA=|
minecraft:mushroom_stem||CgAAAxIAaHVnZV9tdXNocm9vbV9iaXRzDwAAAAA=|
minecraft:egg|||
minecraft:sugar_cane|||
minecraft:sugar|||
minecraft:rotten_flesh|||
minecraft:bone|||
minecraft:web|||
minecraft:spider_eye|||
minecraft:mob_spawner|||
minecraft:trial_spawner||CgAAAQcAb21pbm91cwADEwB0cmlhbF9zcGF3bmVyX3N0YXRlAAAAAAA=|
minecraft:vault||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgBBwBvbWlub3VzAAgLAHZhdWx0X3N0YXRlCABpbmFjdGl2ZQA=|
minecraft:creaking_heart||CgAAAQYAYWN0aXZlAAEHAG5hdHVyYWwACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:end_portal_frame||CgAAARIAZW5kX3BvcnRhbF9leWVfYml0AAgcAG1pbmVjcmFmdDpjYXJkaW5hbF9kaXJlY3Rpb24FAHNvdXRoAA==|
minecraft:infested_stone|||
minecraft:infested_cobblestone|||
minecraft:infested_stone_bricks|||
minecraft:infested_mossy_stone_bricks|||
minecraft:infested_cracked_stone_bricks|||
minecraft:infested_chiseled_stone_bricks|||
minecraft:infested_deepslate||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:dragon_egg|||
minecraft:turtle_egg||CgAACA0AY3JhY2tlZF9zdGF0ZQkAbm9fY3JhY2tzCBAAdHVydGxlX2VnZ19jb3VudAcAb25lX2VnZwA=|
minecraft:sniffer_egg||CgAACA0AY3JhY2tlZF9zdGF0ZQkAbm9fY3JhY2tzAA==|
minecraft:frog_spawn|||
minecraft:pearlescent_froglight||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:verdant_froglight||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:ochre_froglight||CgAACAsAcGlsbGFyX2F4aXMBAHkA|
minecraft:chicken_spawn_egg|||
minecraft:bee_spawn_egg|||
minecraft:cow_spawn_egg|||
minecraft:pig_spawn_egg|||
minecraft:sheep_spawn_egg|||
minecraft:wolf_spawn_egg|||
minecraft:polar_bear_spawn_egg|||
minecraft:ocelot_spawn_egg|||
minecraft:cat_spawn_egg|||
minecraft:mooshroom_spawn_egg|||
minecraft:bat_spawn_egg|||
minecraft:parrot_spawn_egg|||
minecraft:rabbit_spawn_egg|||
minecraft:llama_spawn_egg|||
minecraft:horse_spawn_egg|||
minecraft:donkey_spawn_egg|||
minecraft:mule_spawn_egg|||
minecraft:skeleton_horse_spawn_egg|||
minecraft:zombie_horse_spawn_egg|||
minecraft:tropical_fish_spawn_egg|||
minecraft:cod_spawn_egg|||
minecraft:pufferfish_spawn_egg|||
minecraft:salmon_spawn_egg|||
minecraft:dolphin_spawn_egg|||
minecraft:turtle_spawn_egg|||
minecraft:panda_spawn_egg|||
minecraft:fox_spawn_egg|||
minecraft:creeper_spawn_egg|||
minecraft:enderman_spawn_egg|||
minecraft:silverfish_spawn_egg|||
minecraft:skeleton_spawn_egg|||
minecraft:wither_skeleton_spawn_egg|||
minecraft:stray_spawn_egg|||
minecraft:slime_spawn_egg|||
minecraft:spider_spawn_egg|||
minecraft:zombie_spawn_egg|||
minecraft:zombie_pigman_spawn_egg|||
minecraft:husk_spawn_egg|||
minecraft:drowned_spawn_egg|||
minecraft:squid_spawn_egg|||
minecraft:glow_squid_spawn_egg|||
minecraft:cave_spider_spawn_egg|||
minecraft:witch_spawn_egg|||
minecraft:guardian_spawn_egg|||
minecraft:elder_guardian_spawn_egg|||
minecraft:endermite_spawn_egg|||
minecraft:magma_cube_spawn_egg|||
minecraft:strider_spawn_egg|||
minecraft:hoglin_spawn_egg|||
minecraft:piglin_spawn_egg|||
minecraft:zoglin_spawn_egg|||
minecraft:piglin_brute_spawn_egg|||
minecraft:goat_spawn_egg|||
minecraft:axolotl_spawn_egg|||
minecraft:warden_spawn_egg|||
minecraft:allay_spawn_egg|||
minecraft:frog_spawn_egg|||
minecraft:tadpole_spawn_egg|||
minecraft:trader_llama_spawn_egg|||
minecraft:camel_spawn_egg|||
minecraft:ghast_spawn_egg|||
minecraft:blaze_spawn_egg|||
minecraft:shulker_spawn_egg|||
minecraft:vindicator_spawn_egg|||
minecraft:evoker_spawn_egg|||
minecraft:vex_spawn_egg|||
minecraft:villager_spawn_egg|||
minecraft:wandering_trader_spawn_egg|||
minecraft:zombie_villager_spawn_egg|||
minecraft:phantom_spawn_egg|||
minecraft:pillager_spawn_egg|||
minecraft:ravager_spawn_egg|||
minecraft:iron_golem_spawn_egg|||
minecraft:snow_golem_spawn_egg|||
minecraft:sniffer_spawn_egg|||
minecraft:breeze_spawn_egg|||
minecraft:armadillo_spawn_egg|||
minecraft:bogged_spawn_egg|||
minecraft:creaking_spawn_egg|||
minecraft:obsidian|||
minecraft:crying_obsidian|||
minecraft:bedrock||CgAAAQ4AaW5maW5pYnVybl9iaXQAAA==|
minecraft:soul_sand|||
minecraft:magma|||
minecraft:nether_wart|||
minecraft:end_stone|||
minecraft:chorus_flower||CgAAAwMAYWdlAAAAAAA=|
minecraft:chorus_plant|||
minecraft:chorus_fruit|||
minecraft:popped_chorus_fruit|||
minecraft:sponge|||
minecraft:wet_sponge|||
minecraft:tube_coral_block|||
minecraft:brain_coral_block|||
minecraft:bubble_coral_block|||
minecraft:fire_coral_block|||
minecraft:horn_coral_block|||
minecraft:dead_tube_coral_block|||
minecraft:dead_brain_coral_block|||
minecraft:dead_bubble_coral_block|||
minecraft:dead_fire_coral_block|||
minecraft:dead_horn_coral_block|||
minecraft:sculk|||
minecraft:sculk_vein||CgAAAxkAbXVsdGlfZmFjZV9kaXJlY3Rpb25fYml0cwAAAAAA|
minecraft:sculk_catalyst||CgAAAQUAYmxvb20AAA==|
minecraft:sculk_shrieker||CgAAAQYAYWN0aXZlAAEKAGNhbl9zdW1tb24AAA==|
minecraft:sculk_sensor||CgAAAxIAc2N1bGtfc2Vuc29yX3BoYXNlAAAAAAA=|
minecraft:calibrated_sculk_sensor||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgDEgBzY3Vsa19zZW5zb3JfcGhhc2UAAAAAAA==|
minecraft:reinforced_deepslate|||
#3
minecraft:leather_helmet|||
minecraft:chainmail_helmet|||
minecraft:iron_helmet|||
minecraft:golden_helmet|||
minecraft:diamond_helmet|||
minecraft:netherite_helmet|||
minecraft:leather_chestplate|||
minecraft:chainmail_chestplate|||
minecraft:iron_chestplate|||
minecraft:golden_chestplate|||
minecraft:diamond_chestplate|||
minecraft:netherite_chestplate|||
minecraft:leather_leggings|||
minecraft:chainmail_leggings|||
minecraft:iron_leggings|||
minecraft:golden_leggings|||
minecraft:diamond_leggings|||
minecraft:netherite_leggings|||
minecraft:leather_boots|||
minecraft:chainmail_boots|||
minecraft:iron_boots|||
minecraft:golden_boots|||
minecraft:diamond_boots|||
minecraft:netherite_boots|||
minecraft:wooden_sword|||
minecraft:stone_sword|||
minecraft:iron_sword|||
minecraft:golden_sword|||
minecraft:diamond_sword|||
minecraft:netherite_sword|||
minecraft:wooden_axe|||
minecraft:stone_axe|||
minecraft:iron_axe|||
minecraft:golden_axe|||
minecraft:diamond_axe|||
minecraft:netherite_axe|||
minecraft:wooden_pickaxe|||
minecraft:stone_pickaxe|||
minecraft:iron_pickaxe|||
minecraft:golden_pickaxe|||
minecraft:diamond_pickaxe|||
minecraft:netherite_pickaxe|||
minecraft:wooden_shovel|||
minecraft:stone_shovel|||
minecraft:iron_shovel|||
minecraft:golden_shovel|||
minecraft:diamond_shovel|||
minecraft:netherite_shovel|||
minecraft:wooden_hoe|||
minecraft:stone_hoe|||
minecraft:iron_hoe|||
minecraft:golden_hoe|||
minecraft:diamond_hoe|||
minecraft:netherite_hoe|||
minecraft:bow|||
minecraft:crossbow|||
minecraft:mace|||
minecraft:arrow|||
minecraft:arrow|6||
minecraft:arrow|7||
minecraft:arrow|8||
minecraft:arrow|9||
minecraft:arrow|10||
minecraft:arrow|11||
minecraft:arrow|12||
minecraft:arrow|13||
minecraft:arrow|14||
minecraft:arrow|15||
minecraft:arrow|16||
minecraft:arrow|17||
minecraft:arrow|18||
minecraft:arrow|19||
minecraft:arrow|20||
minecraft:arrow|21||
minecraft:arrow|22||
minecraft:arrow|23||
minecraft:arrow|24||
minecraft:arrow|25||
minecraft:arrow|26||
minecraft:arrow|27||
minecraft:arrow|28||
minecraft:arrow|29||
minecraft:arrow|30||
minecraft:arrow|31||
minecraft:arrow|32||
minecraft:arrow|33||
minecraft:arrow|34||
minecraft:arrow|35||
minecraft:arrow|36||
minecraft:arrow|37||
minecraft:arrow|38||
minecraft:arrow|39||
minecraft:arrow|40||
minecraft:arrow|41||
minecraft:arrow|42||
minecraft:arrow|43||
minecraft:arrow|44||
minecraft:arrow|45||
minecraft:arrow|46||
minecraft:arrow|47||
minecraft:shield|||
minecraft:cooked_chicken|||
minecraft:cooked_porkchop|||
minecraft:cooked_beef|||
minecraft:cooked_mutton|||
minecraft:cooked_rabbit|||
minecraft:cooked_cod|||
minecraft:cooked_salmon|||
minecraft:bread|||
minecraft:mushroom_stew|||
minecraft:beetroot_soup|||
minecraft:rabbit_stew|||
minecraft:baked_potato|||
minecraft:cookie|||
minecraft:pumpkin_pie|||
minecraft:cake|||
minecraft:dried_kelp|||
minecraft:fishing_rod|||
minecraft:carrot_on_a_stick|||
minecraft:warped_fungus_on_a_stick|||
minecraft:snowball|||
minecraft:wind_charge|||
minecraft:shears|||
minecraft:flint_and_steel|||
minecraft:lead|||
minecraft:clock|||
minecraft:compass|||
minecraft:recovery_compass|||
minecraft:goat_horn|||
minecraft:goat_horn|1||
minecraft:goat_horn|2||
minecraft:goat_horn|3||
minecraft:goat_horn|4||
minecraft:goat_horn|5||
minecraft:goat_horn|6||
minecraft:goat_horn|7||
minecraft:empty_map|||
minecraft:empty_map|2||
minecraft:saddle|||
minecraft:bundle|||
minecraft:white_bundle|||
minecraft:light_gray_bundle|||
minecraft:gray_bundle|||
minecraft:black_bundle|||
minecraft:brown_bundle|||
minecraft:red_bundle|||
minecraft:orange_bundle|||
minecraft:yellow_bundle|||
minecraft:lime_bundle|||
minecraft:green_bundle|||
minecraft:cyan_bundle|||
minecraft:light_blue_bundle|||
minecraft:blue_bundle|||
minecraft:purple_bundle|||
minecraft:magenta_bundle|||
minecraft:pink_bundle|||
minecraft:leather_horse_armor|||
minecraft:iron_horse_armor|||
minecraft:golden_horse_armor|||
minecraft:diamond_horse_armor|||
minecraft:wolf_armor|||
minecraft:trident|||
minecraft:turtle_helmet|||
minecraft:elytra|||
minecraft:totem_of_undying|||
minecraft:glass_bottle|||
minecraft:experience_bottle|||
minecraft:potion|||
minecraft:potion|1||
minecraft:potion|2||
minecraft:potion|3||
minecraft:potion|4||
minecraft:potion|5||
minecraft:potion|6||
minecraft:potion|7||
minecraft:potion|8||
minecraft:potion|9||
minecraft:potion|10||
minecraft:potion|11||
minecraft:potion|12||
minecraft:potion|13||
minecraft:potion|14||
minecraft:potion|15||
minecraft:potion|16||
minecraft:potion|17||
minecraft:potion|18||
minecraft:potion|19||
minecraft:potion|20||
minecraft:potion|21||
minecraft:potion|22||
minecraft:potion|23||
minecraft:potion|24||
minecraft:potion|25||
minecraft:potion|26||
minecraft:potion|27||
minecraft:potion|28||
minecraft:potion|29||
minecraft:potion|30||
minecraft:potion|31||
minecraft:potion|32||
minecraft:potion|33||
minecraft:potion|34||
minecraft:potion|35||
minecraft:potion|36||
minecraft:potion|37||
minecraft:potion|38||
minecraft:potion|39||
minecraft:potion|40||
minecraft:potion|41||
minecraft:potion|42||
minecraft:potion|43||
minecraft:potion|44||
minecraft:potion|45||
minecraft:potion|46||
minecraft:splash_potion|||
minecraft:splash_potion|1||
minecraft:splash_potion|2||
minecraft:splash_potion|3||
minecraft:splash_potion|4||
minecraft:splash_potion|5||
minecraft:splash_potion|6||
minecraft:splash_potion|7||
minecraft:splash_potion|8||
minecraft:splash_potion|9||
minecraft:splash_potion|10||
minecraft:splash_potion|11||
minecraft:splash_potion|12||
minecraft:splash_potion|13||
minecraft:splash_potion|14||
minecraft:splash_potion|15||
minecraft:splash_potion|16||
minecraft:splash_potion|17||
minecraft:splash_potion|18||
minecraft:splash_potion|19||
minecraft:splash_potion|20||
minecraft:splash_potion|21||
minecraft:splash_potion|22||
minecraft:splash_potion|23||
minecraft:splash_potion|24||
minecraft:splash_potion|25||
minecraft:splash_potion|26||
minecraft:splash_potion|27||
minecraft:splash_potion|28||
minecraft:splash_potion|29||
minecraft:splash_potion|30||
minecraft:splash_potion|31||
minecraft:splash_potion|32||
minecraft:splash_potion|33||
minecraft:splash_potion|34||
minecraft:splash_potion|35||
minecraft:splash_potion|36||
minecraft:splash_potion|37||
minecraft:splash_potion|38||
minecraft:splash_potion|39||
minecraft:splash_potion|40||
minecraft:splash_potion|41||
minecraft:splash_potion|42||
minecraft:splash_potion|43||
minecraft:splash_potion|44||
minecraft:splash_potion|45||
minecraft:splash_potion|46||
minecraft:lingering_potion|||
minecraft:lingering_potion|1||
minecraft:lingering_potion|2||
minecraft:lingering_potion|3||
minecraft:lingering_potion|4||
minecraft:lingering_potion|5||
minecraft:lingering_potion|6||
minecraft:lingering_potion|7||
minecraft:lingering_potion|8||
minecraft:lingering_potion|9||
minecraft:lingering_potion|10||
minecraft:lingering_potion|11||
minecraft:lingering_potion|12||
minecraft:lingering_potion|13||
minecraft:lingering_potion|14||
minecraft:lingering_potion|15||
minecraft:lingering_potion|16||
minecraft:lingering_potion|17||
minecraft:lingering_potion|18||
minecraft:lingering_potion|19||
minecraft:lingering_potion|20||
minecraft:lingering_potion|21||
minecraft:lingering_potion|22||
minecraft:lingering_potion|23||
minecraft:lingering_potion|24||
minecraft:lingering_potion|25||
minecraft:lingering_potion|26||
minecraft:lingering_potion|27||
minecraft:lingering_potion|28||
minecraft:lingering_potion|29||
minecraft:lingering_potion|30||
minecraft:lingering_potion|31||
minecraft:lingering_potion|32||
minecraft:lingering_potion|33||
minecraft:lingering_potion|34||
minecraft:lingering_potion|35||
minecraft:lingering_potion|36||
minecraft:lingering_potion|37||
minecraft:lingering_potion|38||
minecraft:lingering_potion|39||
minecraft:lingering_potion|40||
minecraft:lingering_potion|41||
minecraft:lingering_potion|42||
minecraft:lingering_potion|43||
minecraft:lingering_potion|44||
minecraft:lingering_potion|45||
minecraft:lingering_potion|46||
minecraft:ominous_bottle|||
minecraft:ominous_bottle|1||
minecraft:ominous_bottle|2||
minecraft:ominous_bottle|3||
minecraft:ominous_bottle|4||
minecraft:spyglass|||
minecraft:brush|||
#4
minecraft:stick|||
minecraft:bed|||
minecraft:bed|8||
minecraft:bed|7||
minecraft:bed|15||
minecraft:bed|12||
minecraft:bed|14||
minecraft:bed|1||
minecraft:bed|4||
minecraft:bed|5||
minecraft:bed|13||
minecraft:bed|9||
minecraft:bed|3||
minecraft:bed|11||
minecraft:bed|10||
minecraft:bed|2||
minecraft:bed|6||
minecraft:torch||CgAACBYAdG9yY2hfZmFjaW5nX2RpcmVjdGlvbgcAdW5rbm93bgA=|
minecraft:soul_torch||CgAACBYAdG9yY2hfZmFjaW5nX2RpcmVjdGlvbgcAdW5rbm93bgA=|
minecraft:sea_pickle||CgAAAw0AY2x1c3Rlcl9jb3VudAAAAAABCABkZWFkX2JpdAAA|
minecraft:lantern||CgAAAQcAaGFuZ2luZwAA|
minecraft:soul_lantern||CgAAAQcAaGFuZ2luZwAA|
minecraft:candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:white_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:orange_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:magenta_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:light_blue_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:yellow_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:lime_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:pink_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:gray_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:light_gray_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:cyan_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:purple_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:blue_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:brown_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:green_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:red_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:black_candle||CgAAAwcAY2FuZGxlcwAAAAABAwBsaXQAAA==|
minecraft:crafting_table|||
minecraft:cartography_table|||
minecraft:fletching_table|||
minecraft:smithing_table|||
minecraft:beehive||CgAAAwkAZGlyZWN0aW9uAAAAAAMLAGhvbmV5X2xldmVsAAAAAAA=|
minecraft:suspicious_sand||CgAAAxAAYnJ1c2hlZF9wcm9ncmVzcwAAAAABBwBoYW5naW5nAQA=|
minecraft:suspicious_gravel||CgAAAxAAYnJ1c2hlZF9wcm9ncmVzcwAAAAABBwBoYW5naW5nAQA=|
minecraft:campfire|||
minecraft:soul_campfire|||
minecraft:furnace||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgA|
minecraft:blast_furnace||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgA|
minecraft:smoker||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgA|
minecraft:respawn_anchor||CgAAAxUAcmVzcGF3bl9hbmNob3JfY2hhcmdlAAAAAAA=|
minecraft:brewing_stand|||
minecraft:anvil||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgA|
minecraft:chipped_anvil||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgA|
minecraft:damaged_anvil||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgA|
minecraft:grindstone||CgAACAoAYXR0YWNobWVudAgAc3RhbmRpbmcDCQBkaXJlY3Rpb24AAAAAAA==|
minecraft:enchanting_table|||
minecraft:bookshelf|||
minecraft:chiseled_bookshelf||CgAAAwwAYm9va3Nfc3RvcmVkAAAAAAMJAGRpcmVjdGlvbgAAAAAA|
minecraft:lectern||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAc291dGgBCwBwb3dlcmVkX2JpdAAA|
minecraft:cauldron|||
minecraft:composter||CgAAAxQAY29tcG9zdGVyX2ZpbGxfbGV2ZWwAAAAAAA==|
minecraft:chest||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAbm9ydGgA|
minecraft:trapped_chest||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAbm9ydGgA|
minecraft:ender_chest||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAbm9ydGgA|
minecraft:barrel||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAABCABvcGVuX2JpdAAA|
minecraft:undyed_shulker_box|||
minecraft:white_shulker_box|||
minecraft:light_gray_shulker_box|||
minecraft:gray_shulker_box|||
minecraft:black_shulker_box|||
minecraft:brown_shulker_box|||
minecraft:red_shulker_box|||
minecraft:orange_shulker_box|||
minecraft:yellow_shulker_box|||
minecraft:lime_shulker_box|||
minecraft:green_shulker_box|||
minecraft:cyan_shulker_box|||
minecraft:light_blue_shulker_box|||
minecraft:blue_shulker_box|||
minecraft:purple_shulker_box|||
minecraft:magenta_shulker_box|||
minecraft:pink_shulker_box|||
minecraft:armor_stand|||
minecraft:noteblock|||
minecraft:jukebox|||
minecraft:music_disc_13|||
minecraft:music_disc_cat|||
minecraft:music_disc_blocks|||
minecraft:music_disc_chirp|||
minecraft:music_disc_far|||
minecraft:music_disc_mall|||
minecraft:music_disc_mellohi|||
minecraft:music_disc_stal|||
minecraft:music_disc_strad|||
minecraft:music_disc_ward|||
minecraft:music_disc_11|||
minecraft:music_disc_wait|||
minecraft:music_disc_otherside|||
minecraft:music_disc_5|||
minecraft:music_disc_pigstep|||
minecraft:music_disc_relic|||
minecraft:music_disc_creator|||
minecraft:music_disc_creator_music_box|||
minecraft:music_disc_precipice|||
minecraft:disc_fragment_5|||
minecraft:glowstone_dust|||
minecraft:glowstone|||
minecraft:redstone_lamp|||
minecraft:sea_lantern|||
minecraft:oak_sign|||
minecraft:spruce_sign|||
minecraft:birch_sign|||
minecraft:jungle_sign|||
minecraft:acacia_sign|||
minecraft:dark_oak_sign|||
minecraft:mangrove_sign|||
minecraft:cherry_sign|||
minecraft:pale_oak_sign|||
minecraft:bamboo_sign|||
minecraft:crimson_sign|||
minecraft:warped_sign|||
minecraft:oak_hanging_sign|||
minecraft:spruce_hanging_sign|||
minecraft:birch_hanging_sign|||
minecraft:jungle_hanging_sign|||
minecraft:acacia_hanging_sign|||
minecraft:dark_oak_hanging_sign|||
minecraft:mangrove_hanging_sign|||
minecraft:cherry_hanging_sign|||
minecraft:pale_oak_hanging_sign|||
minecraft:bamboo_hanging_sign|||
minecraft:crimson_hanging_sign|||
minecraft:warped_hanging_sign|||
minecraft:painting|||
minecraft:frame|||
minecraft:glow_frame|||
minecraft:honey_bottle|||
minecraft:flower_pot|||
minecraft:bowl|||
minecraft:bucket|||
minecraft:milk_bucket|||
minecraft:water_bucket|||
minecraft:lava_bucket|||
minecraft:cod_bucket|||
minecraft:salmon_bucket|||
minecraft:tropical_fish_bucket|||
minecraft:pufferfish_bucket|||
minecraft:powder_snow_bucket|||
minecraft:axolotl_bucket|||
minecraft:tadpole_bucket|||
minecraft:player_head||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:zombie_head||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:creeper_head||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:dragon_head||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:skeleton_skull||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:wither_skeleton_skull||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:piglin_head||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:beacon|||
minecraft:bell||CgAACAoAYXR0YWNobWVudAgAc3RhbmRpbmcDCQBkaXJlY3Rpb24AAAAAAQoAdG9nZ2xlX2JpdAAA|
minecraft:conduit|||
minecraft:stonecutter_block||CgAACBwAbWluZWNyYWZ0OmNhcmRpbmFsX2RpcmVjdGlvbgUAbm9ydGgA|
minecraft:coal|||
minecraft:charcoal|||
minecraft:diamond|||
minecraft:iron_nugget|||
minecraft:raw_iron|||
minecraft:raw_gold|||
minecraft:raw_copper|||
minecraft:copper_ingot|||
minecraft:iron_ingot|||
minecraft:netherite_scrap|||
minecraft:netherite_ingot|||
minecraft:gold_nugget|||
minecraft:gold_ingot|||
minecraft:emerald|||
minecraft:quartz|||
minecraft:clay_ball|||
minecraft:brick|||
minecraft:netherbrick|||
minecraft:resin_brick|||
minecraft:prismarine_shard|||
minecraft:amethyst_shard|||
minecraft:prismarine_crystals|||
minecraft:nautilus_shell|||
minecraft:heart_of_the_sea|||
minecraft:turtle_scute|||
minecraft:armadillo_scute|||
minecraft:phantom_membrane|||
minecraft:string|||
minecraft:feather|||
minecraft:flint|||
minecraft:gunpowder|||
minecraft:leather|||
minecraft:rabbit_hide|||
minecraft:rabbit_foot|||
minecraft:fire_charge|||
minecraft:blaze_rod|||
minecraft:breeze_rod|||
minecraft:heavy_core|||
minecraft:blaze_powder|||
minecraft:magma_cream|||
minecraft:fermented_spider_eye|||
minecraft:echo_shard|||
minecraft:dragon_breath|||
minecraft:shulker_shell|||
minecraft:ghast_tear|||
minecraft:slime_ball|||
minecraft:ender_pearl|||
minecraft:ender_eye|||
minecraft:nether_star|||
minecraft:end_rod||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:lightning_rod||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgAAAAAA|
minecraft:end_crystal|||
minecraft:paper|||
minecraft:book|||
minecraft:writable_book|||
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQAAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQAAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQAAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQAAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQBAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQBAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQBAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQBAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQCAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQCAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQCAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQCAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQDAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQDAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQDAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQDAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQEAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQEAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQEAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQEAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQFAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQFAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQFAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQGAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQGAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQGAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQHAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQHAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQHAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQIAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQJAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQJAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQJAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQJAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQJAAIDAGx2bAUAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQKAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQKAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQKAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQKAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQKAAIDAGx2bAUAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQLAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQLAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQLAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQLAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQLAAIDAGx2bAUAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQMAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQMAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQNAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQNAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQOAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQOAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQOAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQPAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQPAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQPAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQPAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQPAAIDAGx2bAUAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQQAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQRAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQRAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQRAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQSAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQSAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQSAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQTAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQTAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQTAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQTAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQTAAIDAGx2bAUAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQUAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQUAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQVAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQWAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQXAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQXAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQXAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQYAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQYAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQYAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQZAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQZAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQaAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQbAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQcAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQdAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQdAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQdAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQdAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQdAAIDAGx2bAUAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQeAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQeAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQeAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQfAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQfAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQfAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQgAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQhAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQiAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQiAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQiAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQiAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQjAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQjAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQjAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQkAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQkAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQkAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQlAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQlAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQlAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQmAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQmAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQmAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQnAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQnAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQnAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQnAAIDAGx2bAQAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQnAAIDAGx2bAUAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQoAAIDAGx2bAEAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQoAAIDAGx2bAIAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQoAAIDAGx2bAMAAAA=
minecraft:enchanted_book|||CgAACQQAZW5jaAoBAAAAAgIAaWQoAAIDAGx2bAQAAAA=
minecraft:oak_boat|||
minecraft:spruce_boat|||
minecraft:birch_boat|||
minecraft:jungle_boat|||
minecraft:acacia_boat|||
minecraft:dark_oak_boat|||
minecraft:mangrove_boat|||
minecraft:cherry_boat|||
minecraft:pale_oak_boat|||
minecraft:bamboo_raft|||
minecraft:oak_chest_boat|||
minecraft:spruce_chest_boat|||
minecraft:birch_chest_boat|||
minecraft:jungle_chest_boat|||
minecraft:acacia_chest_boat|||
minecraft:dark_oak_chest_boat|||
minecraft:mangrove_chest_boat|||
minecraft:cherry_chest_boat|||
minecraft:pale_oak_chest_boat|||
minecraft:bamboo_chest_raft|||
minecraft:rail||CgAAAw4AcmFpbF9kaXJlY3Rpb24AAAAAAA==|
minecraft:golden_rail||CgAAAQ0AcmFpbF9kYXRhX2JpdAADDgByYWlsX2RpcmVjdGlvbgAAAAAA|
minecraft:detector_rail||CgAAAQ0AcmFpbF9kYXRhX2JpdAADDgByYWlsX2RpcmVjdGlvbgAAAAAA|
minecraft:activator_rail||CgAAAQ0AcmFpbF9kYXRhX2JpdAADDgByYWlsX2RpcmVjdGlvbgAAAAAA|
minecraft:minecart|||
minecraft:chest_minecart|||
minecraft:hopper_minecart|||
minecraft:tnt_minecart|||
minecraft:redstone|||
minecraft:redstone_block|||
minecraft:redstone_torch||CgAACBYAdG9yY2hfZmFjaW5nX2RpcmVjdGlvbgcAdW5rbm93bgA=|
minecraft:lever||CgAACA8AbGV2ZXJfZGlyZWN0aW9uDgBkb3duX2Vhc3Rfd2VzdAEIAG9wZW5fYml0AAA=|
minecraft:wooden_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:spruce_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:birch_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:jungle_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:acacia_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:dark_oak_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:mangrove_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:cherry_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:pale_oak_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:bamboo_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:stone_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:crimson_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:warped_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:polished_blackstone_button||CgAAARIAYnV0dG9uX3ByZXNzZWRfYml0AAMQAGZhY2luZ19kaXJlY3Rpb24AAAAAAA==|
minecraft:tripwire_hook||CgAAAQwAYXR0YWNoZWRfYml0AAMJAGRpcmVjdGlvbgAAAAABCwBwb3dlcmVkX2JpdAAA|
minecraft:wooden_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:spruce_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:birch_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:jungle_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:acacia_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:dark_oak_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:mangrove_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:cherry_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:pale_oak_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:bamboo_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:crimson_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:warped_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:stone_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:light_weighted_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:heavy_weighted_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:polished_blackstone_pressure_plate||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:observer||CgAACBoAbWluZWNyYWZ0OmZhY2luZ19kaXJlY3Rpb24EAGRvd24BCwBwb3dlcmVkX2JpdAAA|
minecraft:daylight_detector||CgAAAw8AcmVkc3RvbmVfc2lnbmFsAAAAAAA=|
minecraft:repeater|||
minecraft:comparator|||
minecraft:hopper|||
minecraft:dropper||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgMAAAABDQB0cmlnZ2VyZWRfYml0AAA=|
minecraft:dispenser||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgMAAAABDQB0cmlnZ2VyZWRfYml0AAA=|
minecraft:crafter||CgAAAQgAY3JhZnRpbmcACAsAb3JpZW50YXRpb24JAGRvd25fZWFzdAENAHRyaWdnZXJlZF9iaXQAAA==|
minecraft:piston||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgEAAAAA|
minecraft:sticky_piston||CgAAAxAAZmFjaW5nX2RpcmVjdGlvbgEAAAAA|
minecraft:tnt||CgAAAQsAZXhwbG9kZV9iaXQAAA==|
minecraft:name_tag|||
minecraft:loom||CgAAAwkAZGlyZWN0aW9uAAAAAAA=|
minecraft:banner|||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|8||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|7||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|15||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|12||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|14||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|1||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|4||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|5||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|13||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|9||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|3||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|11||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|10||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|2||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|6||CgAAAwQAVHlwZQAAAAAA
minecraft:banner|15||CgAAAwQAVHlwZQEAAAAA
minecraft:creeper_banner_pattern|||
minecraft:skull_banner_pattern|||
minecraft:flower_banner_pattern|||
minecraft:mojang_banner_pattern|||
minecraft:field_masoned_banner_pattern|||
minecraft:bordure_indented_banner_pattern|||
minecraft:piglin_banner_pattern|||
minecraft:globe_banner_pattern|||
minecraft:flow_banner_pattern|||
minecraft:guster_banner_pattern|||
minecraft:angler_pottery_sherd|||
minecraft:archer_pottery_sherd|||
minecraft:arms_up_pottery_sherd|||
minecraft:blade_pottery_sherd|||
minecraft:brewer_pottery_sherd|||
minecraft:burn_pottery_sherd|||
minecraft:danger_pottery_sherd|||
minecraft:explorer_pottery_sherd|||
minecraft:flow_pottery_sherd|||
minecraft:friend_pottery_sherd|||
minecraft:guster_pottery_sherd|||
minecraft:heart_pottery_sherd|||
minecraft:heartbreak_pottery_sherd|||
minecraft:howl_pottery_sherd|||
minecraft:miner_pottery_sherd|||
minecraft:mourner_pottery_sherd|||
minecraft:plenty_pottery_sherd|||
minecraft:prize_pottery_sherd|||
minecraft:scrape_pottery_sherd|||
minecraft:sheaf_pottery_sherd|||
minecraft:shelter_pottery_sherd|||
minecraft:skull_pottery_sherd|||
minecraft:snort_pottery_sherd|||
minecraft:netherite_upgrade_smithing_template|||
minecraft:sentry_armor_trim_smithing_template|||
minecraft:vex_armor_trim_smithing_template|||
minecraft:wild_armor_trim_smithing_template|||
minecraft:coast_armor_trim_smithing_template|||
minecraft:dune_armor_trim_smithing_template|||
minecraft:wayfinder_armor_trim_smithing_template|||
minecraft:shaper_armor_trim_smithing_template|||
minecraft:raiser_armor_trim_smithing_template|||
minecraft:host_armor_trim_smithing_template|||
minecraft:ward_armor_trim_smithing_template|||
minecraft:silence_armor_trim_smithing_template|||
minecraft:tide_armor_trim_smithing_template|||
minecraft:snout_armor_trim_smithing_template|||
minecraft:rib_armor_trim_smithing_template|||
minecraft:eye_armor_trim_smithing_template|||
minecraft:spire_armor_trim_smithing_template|||
minecraft:flow_armor_trim_smithing_template|||
minecraft:bolt_armor_trim_smithing_template|||
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwAAAAAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAABwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAIBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAHBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAPBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAMBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAOBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAABBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAEBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAFBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAANBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAJBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAADBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAALBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAKBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAACBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_rocket|||CgAACgkARmlyZXdvcmtzCQoARXhwbG9zaW9ucwoBAAAABw0ARmlyZXdvcmtDb2xvcgEAAAAGBwwARmlyZXdvcmtGYWRlAAAAAAEPAEZpcmV3b3JrRmxpY2tlcgABDQBGaXJld29ya1RyYWlsAAEMAEZpcmV3b3JrVHlwZQAAAQYARmxpZ2h0AQAA
minecraft:firework_star|||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAAAAcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yIR0d/wA=
minecraft:firework_star|8||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAACAcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yUk9H/wA=
minecraft:firework_star|7||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAABwcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yl52d/wA=
minecraft:firework_star|15||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAADwcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9y8PDw/wA=
minecraft:firework_star|12||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAADAcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9y2rM6/wA=
minecraft:firework_star|14||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAADgcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yHYD5/wA=
minecraft:firework_star|1||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAAAQcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yJi6w/wA=
minecraft:firework_star|4||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAABAcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yqkQ8/wA=
minecraft:firework_star|5||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAABQcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yuDKJ/wA=
minecraft:firework_star|13||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAADQcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yvU7H/wA=
minecraft:firework_star|9||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAACQcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yqovz/wA=
minecraft:firework_star|3||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAAAwcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yMlSD/wA=
minecraft:firework_star|11||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAACwcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yPdj+/wA=
minecraft:firework_star|10||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAACgcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yH8eA/wA=
minecraft:firework_star|2||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAAAgcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9yFnxe/wA=
minecraft:firework_star|6||CgAACg0ARmlyZXdvcmtzSXRlbQcNAEZpcmV3b3JrQ29sb3IBAAAABgcMAEZpcmV3b3JrRmFkZQAAAAABDwBGaXJld29ya0ZsaWNrZXIAAQ0ARmlyZXdvcmtUcmFpbAABDABGaXJld29ya1R5cGUAAAMLAGN1c3RvbUNvbG9ynJwW/wA=
minecraft:chain|||
minecraft:target|||
minecraft:decorated_pot||CgAAAwkAZGlyZWN0aW9uAAAAAAA=|
minecraft:trial_key|||
minecraft:ominous_trial_key|||
minecraft:lodestone_compass|||
minecraft:wither_spawn_egg|||
minecraft:ender_dragon_spawn_egg|||
minecraft:debug_stick|||";

/// The full vanilla creative catalog in menu (packet) order.
/// Entry id on the wire is index + 1.
pub fn creative_catalog() -> &'static [CreativeEntry] {
    use std::sync::OnceLock;
    static CATALOG: OnceLock<Vec<CreativeEntry>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut out = Vec::with_capacity(1713);
        let mut category = CreativeCategory::Construction;
        for line in CREATIVE_CATALOG_DATA.lines() {
            if let Some(tab) = line.strip_prefix('#') {
                category = match tab {
                    "1" => CreativeCategory::Construction,
                    "2" => CreativeCategory::Nature,
                    "3" => CreativeCategory::Equipment,
                    _ => CreativeCategory::Items,
                };
                continue;
            }
            let mut f = line.split('|');
            let name = f.next().unwrap_or_default();
            let meta: u32 = f.next().unwrap_or_default().parse().unwrap_or(0);
            let bs = f.next().unwrap_or_default();
            let nbt = f.next().unwrap_or_default();
            out.push(CreativeEntry {
                name,
                meta,
                category,
                block_states_b64: if bs.is_empty() { None } else { Some(bs) },
                nbt_b64: if nbt.is_empty() { None } else { Some(nbt) },
            });
        }
        out
    })
}

/// Catalog entry by 1-based wire entry id.
pub fn creative_catalog_entry(entry_id: u64) -> Option<&'static CreativeEntry> {
    if entry_id == 0 {
        return None;
    }
    creative_catalog().get((entry_id - 1) as usize)
}

/// First catalog index of an item name (its earliest menu slot), for
/// ordering / category lookups of plain stacks.
pub fn creative_catalog_index(name: &str) -> Option<usize> {
    use std::collections::HashMap;
    use std::sync::OnceLock;
    static FIRST: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    FIRST
        .get_or_init(|| {
            let mut m = HashMap::new();
            for (i, e) in creative_catalog().iter().enumerate() {
                m.entry(e.name).or_insert(i);
            }
            m
        })
        .get(name)
        .copied()
}

/// True when the item appears in the vanilla creative menu at all.
/// Legacy/technical/education ids (minecraft:wool, minecraft:allow,
/// minecraft:element_1, minecraft:agent_spawn_egg, ...) are false.
pub fn in_creative_catalog(name: &str) -> bool {
    creative_catalog_index(name).is_some()
}

impl CreativeEntry {
    /// Plain stack template for this entry (stack_id 0; clone with a
    /// fresh id when staging a creative pick). Count is the vanilla
    /// creative stack size (max stack size).
    pub fn stack(&self) -> ItemStack {
        let mut stack = ItemStack::with_id(
            self.name.to_string(),
            max_stack_size(self.name),
            self.meta,
            0,
        );
        // 072-creative integrator: carry the catalog form so the
        // wire stack renders the right pose / NBT variant.
        stack.block_runtime_id = self.block_runtime_id();
        stack.nbt = self
            .nbt_b64
            .map(|nbt| crate::registry::decode_base64(nbt));
        stack
    }

    /// Block runtime id the client must be sent for this entry so it
    /// renders the right form: the catalog block-state form when one
    /// is specified, else the placed block's default state, else 0
    /// for pure items. (packets::block_runtime_id_for_item only ever
    /// returns the default state — walls/slabs/candles/heads came out
    /// in their default pose.)
    pub fn block_runtime_id(&self) -> i32 {
        let Some(block) = item_to_block_name(self.name) else {
            return 0;
        };
        if let Some(bs) = self.block_states_b64 {
            let bytes = crate::registry::decode_base64(bs);
            if let Some(states) = crate::registry::parse_block_states_nbt(&bytes) {
                return registry().runtime_id(&block, &states);
            }
        }
        registry().runtime_id(&block, &[])
    }

    /// Item extra-data payload for the wire: FF FF 01 + LE-NBT when
    /// the entry carries NBT (enchanted book / banner / firework),
    /// else the empty form. Caller appends can-place/can-destroy
    /// (two u32 lengths) and, for the shield, the blocking tick.
    pub fn extra_data_nbt_prefix(&self) -> Vec<u8> {
        match self.nbt_b64 {
            Some(nbt) => {
                let mut v = vec![0xFF, 0xFF, 0x01];
                v.extend_from_slice(&crate::registry::decode_base64(nbt));
                v
            }
            None => vec![0, 0],
        }
    }
}

/// Every catalog entry as a stack template, in menu order. This is
/// what packets::creative_items must return (PARALLEL_NOTES.md
/// 072-creative); entry_id = index + 1 then matches the catalog.
pub fn creative_catalog_stacks() -> Vec<ItemStack> {
    creative_catalog().iter().map(|e| e.stack()).collect()
}

/// Creative entry templates currently sent by packets (old registry
/// dump until the 072-creative packets hook lands). Kept so entry
/// ids the client echoes back still resolve against what was sent.
pub fn creative_content_list() -> &'static [ItemStack] {
    creative_items()
}

/// Sent list in exact vanilla catalog order (072-creative hook
/// landed: packets::creative_items is the catalog, so no re-sort).
pub fn creative_content_list_sorted() -> Vec<ItemStack> {
    creative_items().to_vec()
}

/// Python `_in_creative`, now vanilla-truth: catalog membership.
pub fn in_creative(name: &str) -> bool {
    in_creative_catalog(name)
}

/// entry_id (1-based) of a creative item name in the list currently
/// sent by packets, if present. (Catalog ids take over once the
/// packets hook lands; see creative_catalog_entry.)
pub fn creative_entry_id(name: &str) -> Option<u64> {
    creative_items()
        .iter()
        .position(|s| s.name == name)
        .map(|i| i as u64 + 1)
}

/// Vanilla creative tab: 1 construction, 2 nature, 3 equipment,
/// 4 items; 5 for anything vanilla never shows (legacy/technical/
/// education ids) so junk in the old sent list sinks below Items
/// instead of polluting a real tab. (Not sent in protocol 766; the
/// client assigns tabs, packet order is in-tab order.)
pub fn creative_category(name: &str) -> i32 {
    match creative_catalog_index(name) {
        Some(i) => creative_catalog()[i].category as i32,
        None => 5,
    }
}

/// Exact vanilla menu rank of an item's first entry (0-based), or
/// usize::MAX for non-catalog items. gameplay::creative_sort_key
/// should sort by this (PARALLEL_NOTES.md 072-creative) so in-tab
/// order is vanilla order, not family/alphabetical.
pub fn creative_order_rank(name: &str) -> usize {
    creative_catalog_index(name).unwrap_or(usize::MAX)
}

// ---------------------------------------------------------------------------
// Inventory state
// ---------------------------------------------------------------------------

/// Result of [`Inventory::take_death_drops`].
#[derive(Clone, Debug, Default)]
pub struct DeathDrops {
    /// Stacks to spawn as item entities at the corpse.
    pub drops: Vec<ItemStack>,
    /// Curse of Vanishing stacks destroyed instead of dropped.
    pub vanished: usize,
}

/// A resolved storage location inside an [`Inventory`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotRef {
    /// Absolute inventory index 0-35.
    Inventory(usize),
    Armor(usize),
    Offhand,
    Crafting(usize),
    Cursor,
    /// Staged creative item (created_output / recipe grid).
    Created,
}

/// Python `_resolve_slot`.
pub fn resolve_slot(container_id: u8, slot: u8) -> Option<SlotRef> {
    let slot = slot as usize;
    match container_id {
        CONTAINER_COMBINED | CONTAINER_HOTBAR | CONTAINER_INVENTORY => {
            if slot < 36 {
                Some(SlotRef::Inventory(slot))
            } else {
                None
            }
        }
        CONTAINER_ARMOR => {
            if slot < 4 {
                Some(SlotRef::Armor(slot))
            } else {
                None
            }
        }
        CONTAINER_OFFHAND => Some(SlotRef::Offhand),
        CONTAINER_CRAFTING_INPUT => {
            let idx = if (28..=31).contains(&slot) {
                slot - 28
            } else if (32..=35).contains(&slot) {
                slot - 32
            } else {
                slot
            };
            if idx < 4 {
                Some(SlotRef::Crafting(idx))
            } else {
                None
            }
        }
        CONTAINER_CURSOR => Some(SlotRef::Cursor),
        CONTAINER_CREATED_OUTPUT => Some(SlotRef::Created),
        c if is_recipe_grid_container(c) => Some(SlotRef::Created),
        _ => None,
    }
}

/// True for created_output / recipe-grid containers (creative staging).
pub fn is_created_container(container_id: u8) -> bool {
    container_id == CONTAINER_CREATED_OUTPUT || is_recipe_grid_container(container_id)
}

/// Python `container_label`.
pub fn container_label(container_id: u8, slot: u8, stack_id: Option<i64>) -> String {
    match stack_id {
        Some(sid) => format!("{}/{}#{}", container_name(container_id), slot, sid),
        None => format!("{}/{}", container_name(container_id), slot),
    }
}

/// One player's inventory state (Python Session inventory fields).
#[derive(Clone, Debug)]
pub struct Inventory {
    /// 36 slots: 0-8 hotbar, 9-35 main.
    pub inventory: Vec<Option<ItemStack>>,
    /// 4 slots: helmet, chestplate, leggings, boots.
    pub armor: Vec<Option<ItemStack>>,
    /// 1 slot.
    pub offhand: Vec<Option<ItemStack>>,
    pub cursor: Option<ItemStack>,
    /// 2x2 crafting grid, 4 slots.
    pub crafting: Vec<Option<ItemStack>>,
    /// Staged creative-create item (created_output slot 50).
    pub created_item: Option<ItemStack>,
    pub selected_slot: usize,
    /// Effective gamemode: 0 survival, 1 creative, 2 adventure, 3 spectator.
    pub gamemode: i32,
    /// Damage by stack_id (Python stack dict "damage" key; packets'
    /// ItemStack has no damage field, so it rides alongside and is
    /// transferred whenever a stack is re-idded by `set_slot`).
    pub damage: HashMap<i64, i64>,
    /// Enchantments by stack_id, same side-table pattern as damage
    /// (ItemStack has no NBT field yet; see PARALLEL_NOTES.md).
    pub enchantments: HashMap<i64, gameplay::EnchantList>,
    /// Set when a stack request touched the held slot (Python
    /// `_stack_held_dirty`): server re-asserts MobEquipment+hotbar.
    pub held_dirty: bool,
}

impl Default for Inventory {
    fn default() -> Self {
        Self::new(0)
    }
}

impl Inventory {
    pub fn new(gamemode: i32) -> Self {
        Self {
            inventory: vec![None; 36],
            armor: vec![None; 4],
            offhand: vec![None; 1],
            cursor: None,
            crafting: vec![None; 4],
            created_item: None,
            selected_slot: 0,
            gamemode,
            damage: HashMap::new(),
            enchantments: HashMap::new(),
            held_dirty: false,
        }
    }

    /// Snapshot the inventory fields of a packets::PlayerState.
    pub fn from_player(player: &PlayerState) -> Self {
        let mut inv = Self::new(player.gamemode);
        inv.inventory = padded(&player.inventory, 36);
        inv.armor = padded(&player.armor, 4);
        inv.offhand = padded(&player.offhand, 1);
        inv.cursor = player.cursor.clone();
        inv.crafting = padded(&player.crafting, 4);
        inv.selected_slot = player.selected_slot;
        inv
    }

    /// Write the state back into a packets::PlayerState.
    pub fn apply_to_player(&self, player: &mut PlayerState) {
        player.inventory = self.inventory.clone();
        player.armor = self.armor.clone();
        player.offhand = self.offhand.clone();
        player.cursor = self.cursor.clone();
        player.crafting = self.crafting.clone();
        player.selected_slot = self.selected_slot;
        player.gamemode = self.gamemode;
    }

    pub fn held_item(&self) -> Option<&ItemStack> {
        self.inventory
            .get(self.selected_slot % 9)
            .and_then(|s| s.as_ref())
    }

    pub fn get_ref(&self, slot: SlotRef) -> Option<&ItemStack> {
        match slot {
            SlotRef::Inventory(i) => self.inventory.get(i).and_then(|s| s.as_ref()),
            SlotRef::Armor(i) => self.armor.get(i).and_then(|s| s.as_ref()),
            SlotRef::Offhand => self.offhand.first().and_then(|s| s.as_ref()),
            SlotRef::Crafting(i) => self.crafting.get(i).and_then(|s| s.as_ref()),
            SlotRef::Cursor => self.cursor.as_ref(),
            SlotRef::Created => self.created_item.as_ref(),
        }
    }

    fn get_ref_mut(&mut self, slot: SlotRef) -> Option<&mut ItemStack> {
        match slot {
            SlotRef::Inventory(i) => self.inventory.get_mut(i).and_then(|s| s.as_mut()),
            SlotRef::Armor(i) => self.armor.get_mut(i).and_then(|s| s.as_mut()),
            SlotRef::Offhand => self.offhand.first_mut().and_then(|s| s.as_mut()),
            SlotRef::Crafting(i) => self.crafting.get_mut(i).and_then(|s| s.as_mut()),
            SlotRef::Cursor => self.cursor.as_mut(),
            SlotRef::Created => self.created_item.as_mut(),
        }
    }

    /// Python `_get_slot`.
    pub fn get_slot(&self, container_id: u8, slot: u8) -> Option<&ItemStack> {
        self.get_ref(resolve_slot(container_id, slot)?)
    }

    /// Python `_set_slot`: clones, assigns a FRESH stack id, count<=0
    /// becomes empty. Returns false for an unresolvable slot.
    pub fn set_ref(&mut self, slot: SlotRef, stack: Option<ItemStack>) -> bool {
        // Vanilla slot validation: armor slots only accept their
        // equip_slot piece (elytra=chest, pumpkin/heads=helmet),
        // offhand only the Bedrock whitelist.
        if let Some(s) = &stack {
            if s.count > 0 {
                match slot {
                    SlotRef::Armor(i) if equip_slot(&s.name) != Some(i) => {
                        return false;
                    }
                    SlotRef::Offhand if !offhand_allowed(&s.name) => {
                        return false;
                    }
                    _ => {}
                }
            }
        }
        let stack = match stack {
            Some(s) if s.count > 0 => {
                let dmg = self.damage.get(&s.stack_id).copied();
                let ench = self.enchantments.get(&s.stack_id).cloned();
                let mut s = s;
                s.stack_id = new_stack_id();
                if let Some(d) = dmg {
                    if d != 0 {
                        self.damage.insert(s.stack_id, d);
                    }
                }
                if let Some(e) = ench {
                    if !e.is_empty() {
                        self.enchantments.insert(s.stack_id, e);
                    }
                }
                Some(s)
            }
            _ => None,
        };
        match slot {
            SlotRef::Inventory(i) => match self.inventory.get_mut(i) {
                Some(cell) => *cell = stack,
                None => return false,
            },
            SlotRef::Armor(i) => match self.armor.get_mut(i) {
                Some(cell) => *cell = stack,
                None => return false,
            },
            SlotRef::Offhand => {
                if self.offhand.is_empty() {
                    self.offhand.push(None);
                }
                self.offhand[0] = stack;
            }
            SlotRef::Crafting(i) => match self.crafting.get_mut(i) {
                Some(cell) => *cell = stack,
                None => return false,
            },
            SlotRef::Cursor => self.cursor = stack,
            SlotRef::Created => self.created_item = stack,
        }
        true
    }

    pub fn set_slot(&mut self, container_id: u8, slot: u8, stack: Option<ItemStack>) -> bool {
        match resolve_slot(container_id, slot) {
            Some(r) => self.set_ref(r, stack),
            None => false,
        }
    }

    pub fn damage_of(&self, stack: &ItemStack) -> i64 {
        self.damage.get(&stack.stack_id).copied().unwrap_or(0)
    }

    /// Python `add_to_inventory`: merge into matching stacks first,
    /// then empty slots (hotbar first). Returns leftover count.
    /// 072: a stack carrying side-data (damage/enchantments keyed
    /// by stack_id) must never merge into a plain stack or be
    /// re-idded on placement — that silently deleted enchantments
    /// and durability when e.g. closing a container returned an
    /// enchanted tool to the inventory.
    fn has_side_data(&self, stack: &ItemStack) -> bool {
        self.damage.get(&stack.stack_id).copied().unwrap_or(0) != 0
            || self.enchantments.get(&stack.stack_id)
                .map(|e| !e.is_empty()).unwrap_or(false)
    }

    pub fn add_to_inventory(&mut self, stack: &ItemStack) -> i32 {
        if self.has_side_data(stack) {
            // Place whole, preserving stack_id (side-data key).
            for i in 0..36 {
                if self.inventory[i].is_none() {
                    self.inventory[i] = Some(stack.clone());
                    return 0;
                }
            }
            return stack.count;
        }
        let mut remaining = stack.count;
        let limit = max_stack_size(&stack.name);
        for i in 0..36 {
            if remaining == 0 {
                return 0;
            }
            let dst_has_side = self.inventory[i].as_ref()
                .map(|cur| self.has_side_data(cur)).unwrap_or(false);
            if dst_has_side {
                continue;
            }
            if let Some(cur) = &mut self.inventory[i] {
                if same_item(cur, stack) && cur.count < limit {
                    let moved = (limit - cur.count).min(remaining);
                    cur.count += moved;
                    remaining -= moved;
                }
            }
        }
        for i in 0..36 {
            if remaining == 0 {
                return 0;
            }
            if self.inventory[i].is_none() {
                let moved = limit.min(remaining);
                self.inventory[i] = Some(ItemStack::new(&stack.name, moved, stack.meta));
                remaining -= moved;
            }
        }
        remaining
    }

    /// Python `_add_prefer_selected`: selected hotbar slot first, so a
    /// creative pick returned on menu close ends up in the hand.
    pub fn add_prefer_selected(&mut self, stack: &ItemStack) -> i32 {
        if self.has_side_data(stack) {
            return self.add_to_inventory(stack);
        }
        let slot = self.selected_slot % 9;
        match &self.inventory[slot] {
            None => {
                self.inventory[slot] =
                    Some(ItemStack::new(&stack.name, stack.count, stack.meta));
                0
            }
            Some(cur) if same_item(cur, stack) => {
                let room = max_stack_size(&stack.name) - cur.count;
                let moved = room.min(stack.count);
                if moved > 0 {
                    let cur = self.inventory[slot].as_mut().unwrap();
                    cur.count += moved;
                    cur.stack_id = new_stack_id();
                    if moved == stack.count {
                        return 0;
                    }
                    let rest = ItemStack::new(&stack.name, stack.count - moved, stack.meta);
                    return self.add_to_inventory(&rest);
                }
                self.add_to_inventory(stack)
            }
            _ => self.add_to_inventory(stack),
        }
    }

    /// Python `_return_cursor_and_crafting`: closing returns
    /// cursor/created/crafting items to the inventory in every
    /// gamemode. Returns stacks that did not fit (server drops them).
    pub fn return_cursor_and_crafting(&mut self) -> Vec<ItemStack> {
        let mut drops = Vec::new();
        if let Some(cursor) = self.cursor.take() {
            let leftover = self.add_prefer_selected(&cursor);
            if leftover > 0 {
                drops.push(cursor.clone_count(leftover));
            }
        }
        if let Some(created) = self.created_item.take() {
            // creative-create staged but never placed (menu closed
            // mid-pick): deliver it instead of deleting it
            let leftover = self.add_prefer_selected(&created);
            if leftover > 0 {
                drops.push(created.clone_count(leftover));
            }
        }
        for i in 0..4 {
            if let Some(stack) = self.crafting[i].take() {
                let leftover = self.add_to_inventory(&stack);
                if leftover > 0 {
                    drops.push(stack.clone_count(leftover));
                }
            }
        }
        drops
    }

    /// Python `handle_block_pick` logic (middle-click), minus packets:
    /// select the hotbar slot holding it, swap it in from the main
    /// inventory, or (creative) give a full stack. True if changed.
    pub fn pick_block(&mut self, block_name: &str) -> bool {
        if block_name == "minecraft:air" {
            return false;
        }
        let item_name = if registry().item_by_name.contains_key(block_name) {
            Some(block_name.to_string())
        } else {
            // reverse _ITEM_TO_BLOCK lookup
            let mut found = None;
            for (name, _, _) in &registry().items {
                if item_to_block_name(name).as_deref() == Some(block_name) {
                    found = Some(name.clone());
                    break;
                }
            }
            found
        };
        let item_name = match item_name {
            Some(n) => n,
            None => return false,
        };
        let existing = (0..36).find(|&i| {
            self.inventory[i]
                .as_ref()
                .map(|s| s.name == item_name)
                .unwrap_or(false)
        });
        let selected = self.selected_slot % 9;
        match existing {
            Some(i) if i < 9 => self.selected_slot = i,
            Some(i) => {
                self.inventory.swap(selected, i);
                for j in [selected, i] {
                    if let Some(s) = &mut self.inventory[j] {
                        s.stack_id = new_stack_id();
                    }
                }
            }
            None if self.gamemode == 1 => {
                let stack = ItemStack::new(&item_name, max_stack_size(&item_name), 0);
                let first_empty = (0..36).find(|&i| self.inventory[i].is_none());
                match first_empty {
                    Some(i) if i < 9 => {
                        self.inventory[i] = Some(stack);
                        self.selected_slot = i;
                    }
                    other => {
                        if let Some(i) = other {
                            self.inventory[i] = self.inventory[selected].take();
                        }
                        self.inventory[selected] = Some(stack);
                    }
                }
            }
            None => return false,
        }
        true
    }

    /// Python `armor_points`.
    pub fn armor_points(&self) -> i32 {
        let mut total = 0;
        for (i, stack) in self.armor.iter().enumerate() {
            if let Some(stack) = stack {
                if let Some((slot, points)) = armor_info(&stack.name) {
                    if slot == i {
                        total += points;
                    }
                }
            }
        }
        total
    }

    /// Enchantments stored on a stack (empty if none).
    pub fn enchantments_of(&self, stack: &ItemStack) -> gameplay::EnchantList {
        self.enchantments.get(&stack.stack_id).cloned().unwrap_or_default()
    }

    pub fn held_enchantments(&self) -> gameplay::EnchantList {
        self.held_item().map(|s| self.enchantments_of(s)).unwrap_or_default()
    }

    /// Enchant the held item (server hook for /enchant + anvil/table).
    pub fn enchant_held(
        &mut self,
        enchant: &str,
        level: i32,
        allow_any: bool,
    ) -> Result<(), String> {
        let slot = SlotRef::Inventory(self.selected_slot % 9);
        let stack = self.get_ref(slot).cloned()
            .ok_or_else(|| "no held item".to_string())?;
        let mut list = self.enchantments_of(&stack);
        gameplay::apply_enchantment(&mut list, &stack.name, enchant, level, allow_any)?;
        self.enchantments.insert(stack.stack_id, list);
        Ok(())
    }

    /// Total armor toughness of worn pieces (diamond 2, netherite 3).
    pub fn armor_toughness_total(&self) -> f64 {
        self.armor.iter().flatten()
            .map(|s| gameplay::armor_toughness(&s.name)).sum()
    }

    /// Total enchantment protection factor for a damage kind.
    /// `kind` is a `DamageProfile::epf_kind` or a raw cause (mapped
    /// through the profile). Fireballs take Fire + Projectile
    /// Protection on top of Protection; Protection is counted once.
    pub fn protection_epf_total(&self, kind: &str) -> i32 {
        let kind = match kind {
            "fire" | "blast" | "projectile" | "fall" | "fireball"
            | "generic" | "" => kind,
            other => damage_profile(other).epf_kind,
        };
        if kind.is_empty() {
            return 0;
        }
        let mut total = 0;
        for stack in self.armor.iter().flatten() {
            let list = self.enchantments_of(stack);
            total += gameplay::enchant_level(&list, "protection");
            match kind {
                "fire" => {
                    total += gameplay::enchant_level(&list, "fire_protection") * 2;
                }
                "blast" => {
                    total += gameplay::enchant_level(&list, "blast_protection") * 2;
                }
                "projectile" => {
                    total += gameplay::enchant_level(
                        &list, "projectile_protection") * 2;
                }
                "fall" => {
                    total += gameplay::enchant_level(
                        &list, "feather_falling") * 3;
                }
                "fireball" => {
                    total += gameplay::enchant_level(&list, "fire_protection") * 2;
                    total += gameplay::enchant_level(
                        &list, "projectile_protection") * 2;
                }
                _ => {}
            }
        }
        total.min(20)
    }

    /// Vanilla damage after armor+toughness+EPF+resistance for a
    /// cause string. Armor points only apply to armor-reducible
    /// causes (fire/lava/magma included; fall/campfire/drown/etc.
    /// bypass points but keep their EPF); void/starve ignore
    /// Resistance too.
    pub fn damage_after_armor(&self, amount: f64, kind: &str, resistance: i32) -> f64 {
        let p = damage_profile(kind);
        gameplay::damage_after_armor(
            amount,
            if p.armor_applies { self.armor_points() } else { 0 },
            if p.armor_applies { self.armor_toughness_total() } else { 0.0 },
            self.protection_epf_total(p.epf_kind),
            if p.resistance_applies { resistance } else { 0 },
        )
    }

    /// Enchantment level on one armor piece (0 helmet .. 3 boots).
    pub fn armor_enchant_level(&self, slot: usize, enchant: &str) -> i32 {
        self.armor.get(slot).and_then(|s| s.as_ref())
            .map(|s| gameplay::enchant_level(&self.enchantments_of(s), enchant))
            .unwrap_or(0)
    }

    /// Respiration level on the worn helmet (air drain divisor).
    pub fn respiration_level(&self) -> i32 {
        self.armor_enchant_level(0, "respiration")
    }

    /// True when the worn boots are leather (powder-snow freeze /
    /// sink immunity).
    pub fn wearing_leather_boots(&self) -> bool {
        self.armor.get(3).and_then(|s| s.as_ref())
            .map(|s| s.name == "minecraft:leather_boots")
            .unwrap_or(false)
    }

    /// True when the worn helmet is a turtle shell (10 s Water
    /// Breathing on entering water).
    pub fn wearing_turtle_helmet(&self) -> bool {
        self.armor.first().and_then(|s| s.as_ref())
            .map(|s| s.name == "minecraft:turtle_helmet")
            .unwrap_or(false)
    }

    /// Damage every worn armor piece for one incoming hit
    /// (`armor_durability_loss` per piece; netherite is exempt on
    /// magma). Returns the slots whose piece broke, for sync.
    pub fn damage_armor_for_hit(&mut self, amount: f64, cause: &str) -> Vec<usize> {
        let loss = armor_durability_loss(amount, cause);
        if loss <= 0 {
            return Vec::new();
        }
        let short = cause.rsplit(':').next().unwrap_or(cause);
        let mut broken = Vec::new();
        for i in 0..4 {
            let netherite = self.armor.get(i).and_then(|s| s.as_ref())
                .map(|s| s.name.contains("netherite_"))
                .unwrap_or(false);
            if netherite && matches!(short, "magma" | "hot_floor") {
                continue;
            }
            if self.armor.get(i).and_then(|s| s.as_ref()).is_some()
                && self.damage_ref(SlotRef::Armor(i), loss)
            {
                broken.push(i);
            }
        }
        broken
    }

    /// Slot holding a shield: main hand first, then offhand.
    pub fn shield_slot(&self) -> Option<SlotRef> {
        let held = SlotRef::Inventory(self.selected_slot % 9);
        if self.get_ref(held).map(|s| s.name.as_str())
            == Some("minecraft:shield")
        {
            return Some(held);
        }
        if self.offhand.first().and_then(|s| s.as_ref())
            .map(|s| s.name.as_str()) == Some("minecraft:shield")
        {
            return Some(SlotRef::Offhand);
        }
        None
    }

    /// Apply shield durability for one blocked hit at `slot`.
    /// Returns (durability lost, broke).
    pub fn damage_shield_at(&mut self, slot: SlotRef, amount: f64) -> (i64, bool) {
        let loss = shield_durability_loss(amount);
        if loss <= 0 {
            return (0, false);
        }
        (loss, self.damage_ref(slot, loss))
    }

    /// True when a stack carries Curse of Vanishing.
    pub fn has_curse_of_vanishing(&self, stack: &ItemStack) -> bool {
        gameplay::enchant_level(
            &self.enchantments_of(stack), "curse_of_vanishing") > 0
    }

    /// Death drops: inventory + armor + offhand + cursor + crafting
    /// grid (the old kill path dropped only 0-35 and kept the rest
    /// through respawn). Curse of Vanishing stacks are destroyed
    /// instead, including under keepInventory. The staged creative
    /// item is not a real stack: it is cleared, never dropped.
    pub fn take_death_drops(&mut self, keep_inventory: bool) -> DeathDrops {
        let mut out = DeathDrops::default();
        self.created_item = None;
        let take = |out: &mut DeathDrops,
                        cell: &mut Option<ItemStack>,
                        inv: &Inventory| {
            if let Some(stack) = cell.take() {
                if inv.has_curse_of_vanishing(&stack) {
                    out.vanished += 1;
                } else if keep_inventory {
                    *cell = Some(stack);
                } else {
                    out.drops.push(stack);
                }
            }
        };
        // Borrow dance: check vanishing against a snapshot of the
        // enchantment side-table instead of &self while mutating.
        let ench = self.enchantments.clone();
        let probe = Inventory {
            enchantments: ench,
            ..Inventory::new(self.gamemode)
        };
        for i in 0..self.inventory.len() {
            let mut cell = self.inventory[i].take();
            take(&mut out, &mut cell, &probe);
            self.inventory[i] = cell;
        }
        for i in 0..self.armor.len() {
            let mut cell = self.armor[i].take();
            take(&mut out, &mut cell, &probe);
            self.armor[i] = cell;
        }
        for i in 0..self.offhand.len() {
            let mut cell = self.offhand[i].take();
            take(&mut out, &mut cell, &probe);
            self.offhand[i] = cell;
        }
        for i in 0..self.crafting.len() {
            let mut cell = self.crafting[i].take();
            take(&mut out, &mut cell, &probe);
            self.crafting[i] = cell;
        }
        let mut cell = self.cursor.take();
        take(&mut out, &mut cell, &probe);
        self.cursor = cell;
        out
    }

    /// Python `_damage_stack` on a resolved slot. True if it broke.
    pub fn damage_ref(&mut self, slot: SlotRef, amount: i64) -> bool {
        if self.gamemode == 1 {
            return false;
        }
        let (name, sid) = match self.get_ref(slot) {
            Some(s) => (s.name.clone(), s.stack_id),
            None => return false,
        };
        let limit = max_durability(&name);
        if limit == 0 {
            return false;
        }
        // Unbreaking: chance the durability point is not consumed
        // (deterministic per stack+damage so tests are stable; server
        // may replace with rng roll, same probability table).
        let unbreaking = self.enchantments.get(&sid)
            .map(|l| gameplay::enchant_level(l, "unbreaking")).unwrap_or(0);
        if unbreaking > 0 {
            let is_armor = armor_info(&name).is_some();
            let chance = gameplay::durability_consume_chance(unbreaking, is_armor);
            let cur = self.damage.get(&sid).copied().unwrap_or(0);
            let roll = ((sid.wrapping_mul(2654435761) ^ cur.wrapping_mul(40503))
                .rem_euclid(1000)) as f64 / 1000.0;
            if roll >= chance {
                return false;
            }
        }
        let dmg = self.damage.get(&sid).copied().unwrap_or(0) + amount;
        if dmg >= limit {
            self.set_ref(slot, None);
            true
        } else {
            self.damage.insert(sid, dmg);
            let ench = self.enchantments.get(&sid).cloned();
            if let Some(s) = self.get_ref_mut(slot) {
                s.stack_id = new_stack_id();
                let new_sid = s.stack_id;
                self.damage.insert(new_sid, dmg);
                if let Some(e) = ench {
                    self.enchantments.insert(new_sid, e);
                }
            }
            false
        }
    }

    pub fn damage_held(&mut self, amount: i64) -> bool {
        self.damage_ref(SlotRef::Inventory(self.selected_slot % 9), amount)
    }

    /// Python `_consume_one_held`: returns the consumed item name.
    pub fn consume_one_held(&mut self) -> Option<String> {
        let slot = self.selected_slot % 9;
        let name = self.inventory[slot].as_ref()?.name.clone();
        // 072-gamemode: only consumes_items modes (0|2) spend.
        if gameplay::gamemode_rules(self.gamemode).consumes_items {
            let stack = self.inventory[slot].as_mut().unwrap();
            stack.count -= 1;
            if stack.count <= 0 {
                self.inventory[slot] = None;
            } else {
                stack.stack_id = new_stack_id();
            }
        }
        Some(name)
    }

    /// Python `cmd_clear` per-target core: remove up to `max_count`
    /// (negative = all) of `item` (None = everything) from
    /// inventory+armor+offhand. Returns removed count.
    pub fn clear_items(&mut self, item: Option<&str>, max_count: i32) -> i32 {
        let mut removed = 0;
        for slots in [&mut self.inventory, &mut self.armor, &mut self.offhand] {
            for cell in slots.iter_mut() {
                let stack = match cell {
                    Some(s) => s,
                    None => continue,
                };
                if let Some(item) = item {
                    if stack.name != item {
                        continue;
                    }
                }
                if max_count >= 0 && removed >= max_count {
                    break;
                }
                let take = if max_count < 0 {
                    stack.count
                } else {
                    stack.count.min(max_count - removed)
                };
                removed += take;
                stack.count -= take;
                if stack.count <= 0 {
                    *cell = None;
                }
            }
        }
        removed
    }

    pub fn count_item(&self, name: &str) -> i32 {
        self.inventory
            .iter()
            .chain(self.armor.iter())
            .chain(self.offhand.iter())
            .filter_map(|s| s.as_ref())
            .filter(|s| s.name == name)
            .map(|s| s.count)
            .sum()
    }

    /// Python `_slot_index` for /item: Java slot name -> SlotRef.
    pub fn slot_index(&self, slot_name: &str) -> Option<SlotRef> {
        let slot = slot_name.to_lowercase();
        if slot == "weapon.mainhand" || slot == "weapon" {
            return Some(SlotRef::Inventory(self.selected_slot % 9));
        }
        if slot == "weapon.offhand" {
            return Some(SlotRef::Offhand);
        }
        if let Some(rest) = slot.strip_prefix("container.") {
            let i: usize = rest.parse().ok()?;
            return if i < 36 { Some(SlotRef::Inventory(i)) } else { None };
        }
        if let Some(rest) = slot.strip_prefix("hotbar.") {
            let i: usize = rest.parse().ok()?;
            return if i < 9 { Some(SlotRef::Inventory(i)) } else { None };
        }
        if let Some(rest) = slot.strip_prefix("inventory.") {
            let i: usize = rest.parse::<usize>().ok()? + 9;
            return if (9..36).contains(&i) {
                Some(SlotRef::Inventory(i))
            } else {
                None
            };
        }
        match slot.as_str() {
            "armor.head" => Some(SlotRef::Armor(0)),
            "armor.chest" | "armor.body" => Some(SlotRef::Armor(1)),
            "armor.legs" => Some(SlotRef::Armor(2)),
            "armor.feet" => Some(SlotRef::Armor(3)),
            _ => None,
        }
    }

    /// Python `sync_inventory` packet sequence (clear-first then real
    /// contents, fresh stack ids everywhere). Mutates stack ids.
    pub fn sync_packets(&mut self, runtime_id: i64) -> Vec<Vec<u8>> {
        let mut packets = Vec::new();
        // 072-crafting hook 4: real FullContainerName ids
        // (combined 12 / armor 6 / offhand 34, was anvil_input 0).
        for (window_id, stacks, container_id) in [
            (0u64, &mut self.inventory, packets::CONTAINER_COMBINED),
            (120, &mut self.armor, packets::CONTAINER_ARMOR),
            (119, &mut self.offhand, packets::CONTAINER_OFFHAND),
        ] {
            // 072-wave2-D: stack ids are STABLE across syncs.
            // Re-iding every stack here orphaned the enchantment/
            // damage side tables (keyed by stack_id), so /enchant
            // NBT never rendered and grindstone/anvil side data
            // vanished; the leading empty InventoryContent also
            // flickered the HUD (and raced client slot picks).
            for stack in stacks.iter_mut().flatten() {
                if stack.stack_id == 0 {
                    stack.stack_id = new_stack_id();
                }
            }
            packets.push(packets::inventory_content_packet(
                window_id, stacks, container_id));
        }
        if let Some(cursor) = &mut self.cursor {
            if cursor.stack_id == 0 {
                cursor.stack_id = new_stack_id();
            }
        }
        for stack in self.crafting.iter_mut().flatten() {
            if stack.stack_id == 0 {
                stack.stack_id = new_stack_id();
            }
        }
        packets.push(packets::inventory_slot_packet(
            WINDOW_ID_UI,
            0,
            self.cursor.as_ref(),
            packets::CONTAINER_CURSOR,
        ));
        for i in 0..4 {
            packets.push(packets::inventory_slot_packet(
                WINDOW_ID_UI,
                28 + i as u64,
                self.crafting[i].as_ref(),
                packets::CONTAINER_CRAFTING_INPUT,
            ));
        }
        let slot = (self.selected_slot % 9) as u8;
        packets.push(packets::mob_equipment_raw(
            runtime_id,
            self.held_item(),
            slot,
            slot,
            0,
        ));
        packets.push(packets::player_hotbar_raw(self.selected_slot as u64));
        packets
    }

    // -- ItemStackRequest application (Python _apply_stack_actions) -------

    fn remove_from_slot(&mut self, info: SlotInfo, count: i32) {
        let slot = match resolve_slot(info.container_id, info.slot) {
            Some(s) => s,
            None => return,
        };
        let stack = match self.get_ref_mut(slot) {
            Some(s) => s,
            None => return,
        };
        stack.count -= count.min(stack.count);
        if stack.count <= 0 {
            self.set_ref(slot, None);
        } else if let Some(s) = self.get_ref_mut(slot) {
            s.stack_id = new_stack_id();
        }
    }

    fn select_if_hotbar(&mut self, dst: SlotInfo, enabled: bool) {
        // A creative pick landing in a hotbar slot becomes the held item
        // (touch tap-to-hotbar); ordinary moves keep selection.
        if enabled
            && matches!(
                dst.container_id,
                CONTAINER_HOTBAR | CONTAINER_COMBINED | CONTAINER_INVENTORY
            )
            && dst.slot <= 8
            && self.selected_slot != dst.slot as usize
        {
            self.selected_slot = dst.slot as usize;
            self.held_dirty = true;
        }
    }

    /// Apply one ItemStackRequest; returns the response entry plus
    /// notes/drops for the server to log/spawn. Individual impossible
    /// actions are noted and skipped instead of failing the request
    /// (per-action tolerance, exactly like Python).
    pub fn apply_stack_request(&mut self, request: &StackRequest) -> StackRequestOutcome {
        let (touched, notes, drops) = self.apply_stack_actions(&request.actions);
        // Response: confirm every touched container/slot with its final
        // count and stack id; created-output/recipe-grid never reported.
        let mut containers: Vec<StackResponseContainer> = Vec::new();
        for (container_id, slot) in &touched {
            if is_created_container(*container_id) {
                continue;
            }
            if resolve_slot(*container_id, *slot).is_none() {
                continue;
            }
            let entry = match containers
                .iter_mut()
                .find(|c| c.container_id == *container_id)
            {
                Some(e) => e,
                None => {
                    containers.push(StackResponseContainer {
                        container_id: *container_id,
                        slots: Vec::new(),
                    });
                    containers.last_mut().unwrap()
                }
            };
            if entry.slots.iter().any(|s| s.slot == *slot) {
                continue;
            }
            let stack = self.get_slot(*container_id, *slot);
            entry.slots.push(StackResponseSlot {
                slot: *slot,
                count: stack.map(|s| s.count as u8).unwrap_or(0),
                stack_id: stack.map(|s| s.stack_id).unwrap_or(0),
                custom_name: String::new(),
                filtered_custom_name: String::new(),
                damage: stack.map(|s| self.damage_of(s)).unwrap_or(0),
            });
        }
        StackRequestOutcome {
            response: StackResponseEntry {
                request_id: request.request_id,
                result: 0,
                containers,
            },
            touched,
            notes,
            drops,
            held_dirty: self.held_dirty,
        }
    }

    /// Python `_apply_stack_actions`. Returns (touched, notes, drops)
    /// where drops are (stack, randomly) for the server to spawn.
    pub fn apply_stack_actions(
        &mut self,
        actions: &[StackAction],
    ) -> (Vec<(u8, u8)>, Vec<String>, Vec<(ItemStack, bool)>) {
        let mut touched: Vec<(u8, u8)> = Vec::new();
        let mut notes: Vec<String> = Vec::new();
        let mut drops: Vec<(ItemStack, bool)> = Vec::new();
        let mut created_taken = false;
        let touch = |touched: &mut Vec<(u8, u8)>, info: SlotInfo| {
            let key = (info.container_id, info.slot);
            if !touched.contains(&key) {
                touched.push(key);
            }
        };
        // mark_held needs &mut self; inline via a small closure-free check
        macro_rules! mark_held {
            ($info:expr) => {
                if matches!(
                    $info.container_id,
                    CONTAINER_COMBINED | CONTAINER_HOTBAR | CONTAINER_INVENTORY
                ) && $info.slot as usize == self.selected_slot % 9
                {
                    self.held_dirty = true;
                }
            };
        }

        for action in actions {
            match action {
                StackAction::Noop { .. } => {}
                StackAction::MineBlock {
                    hotbar_slot,
                    durability,
                    ..
                } => {
                    if (0..=8).contains(hotbar_slot) {
                        let idx = *hotbar_slot as usize;
                        if let Some(stack) = &self.inventory[idx] {
                            let limit = max_durability(&stack.name);
                            if limit != 0 && *durability >= 0 && *durability <= limit {
                                let sid = stack.stack_id;
                                self.damage.insert(sid, limit - durability);
                            }
                        }
                        touch(&mut touched, SlotInfo {
                            container_id: CONTAINER_HOTBAR,
                            slot: idx as u8,
                            stack_id: 0,
                            dynamic_id: None,
                        });
                    }
                }
                StackAction::CreativeCreate { entry_id, .. } => {
                    if self.gamemode != 1 {
                        // Client only shows the creative grid in
                        // creative; a mismatch means our gamemode view
                        // is stale, not that the pick should vanish.
                        notes.push(format!(
                            "creative-create while gamemode={}, honoured",
                            self.gamemode
                        ));
                    }
                    let mut entry_id = *entry_id;
                    if entry_id == 0 && !creative_items().is_empty() {
                        entry_id = 1; // tolerate 0-based entry ids
                    }
                    match creative_item(entry_id) {
                        Some(template) => {
                            // Repetitions ignored: staged item is one
                            // full stack, takes from it are unlimited.
                            self.created_item = Some(ItemStack::new(
                                &template.name,
                                template.count,
                                template.meta,
                            ));
                        }
                        None => notes.push(format!(
                            "creative entry {} out of range",
                            entry_id
                        )),
                    }
                }
                StackAction::Move { count, src, dst, .. } => {
                    let count = *count as i32;
                    let (mut src, dst) = (*src, *dst);
                    touch(&mut touched, src);
                    touch(&mut touched, dst);
                    mark_held!(dst);
                    mark_held!(src);
                    if is_created_container(dst.container_id) {
                        // dragged back onto the creative grid: destroy src
                        self.remove_from_slot(src, count);
                        self.created_item = None;
                        continue;
                    }
                    if resolve_slot(dst.container_id, dst.slot).is_none() {
                        notes.push(format!(
                            "move to unresolvable {} skipped",
                            container_label(dst.container_id, dst.slot, None)
                        ));
                        continue;
                    }
                    let mut src_stack = self.get_slot(src.container_id, src.slot).cloned();
                    if src_stack.is_none()
                        && src.container_id == CONTAINER_CURSOR
                        && self.created_item.is_some()
                    {
                        // place straight from cursor right after a
                        // creative-create in the same request
                        src = SlotInfo {
                            container_id: CONTAINER_CREATED_OUTPUT,
                            slot: CREATED_OUTPUT_SLOT,
                            stack_id: src.stack_id,
                            dynamic_id: None,
                        };
                        src_stack = self.created_item.clone();
                        touch(&mut touched, src);
                    }
                    if src_stack.is_none()
                        && src.container_id == CONTAINER_CREATED_OUTPUT
                        && self.cursor.is_some()
                    {
                        // created already taken to cursor in an earlier
                        // request, client still references created-output
                        src = SlotInfo {
                            container_id: CONTAINER_CURSOR,
                            slot: 0,
                            stack_id: src.stack_id,
                            dynamic_id: None,
                        };
                        src_stack = self.cursor.clone();
                        touch(&mut touched, src);
                    }
                    let src_stack = match src_stack {
                        Some(s) if count > 0 => s,
                        _ => {
                            notes.push(format!(
                                "move from empty {} x{} skipped",
                                container_label(src.container_id, src.slot, None),
                                count
                            ));
                            continue;
                        }
                    };
                    let from_created = is_created_container(src.container_id);
                    let mut dst_stack = self.get_slot(dst.container_id, dst.slot).cloned();
                    if let Some(d) = &dst_stack {
                        if !same_item(d, &src_stack) {
                            if from_created {
                                // creative pick onto an occupied slot
                                // replaces it
                                notes.push(format!(
                                    "creative replace {} ({} -> {})",
                                    container_label(dst.container_id, dst.slot, None),
                                    d.name,
                                    src_stack.name
                                ));
                                self.set_slot(dst.container_id, dst.slot, None);
                                dst_stack = None;
                            } else if count >= src_stack.count {
                                // click-swap expressed as a place
                                self.set_slot(
                                    src.container_id,
                                    src.slot,
                                    Some(d.clone()),
                                );
                                self.set_slot(
                                    dst.container_id,
                                    dst.slot,
                                    Some(src_stack.clone()),
                                );
                                notes.push(format!(
                                    "place onto different item -> swap {} <-> {}",
                                    container_label(src.container_id, src.slot, None),
                                    container_label(dst.container_id, dst.slot, None)
                                ));
                                continue;
                            } else {
                                notes.push(
                                    "partial place onto different item skipped".into(),
                                );
                                continue;
                            }
                        }
                    }
                    let limit = max_stack_size(&src_stack.name);
                    let room = limit - dst_stack.as_ref().map(|d| d.count).unwrap_or(0);
                    // Creative takes are not limited by the staged stack.
                    let moved = if from_created {
                        count.min(room)
                    } else {
                        count.min(src_stack.count).min(room)
                    };
                    if moved <= 0 {
                        notes.push(format!(
                            "move x{} into full {} skipped",
                            count,
                            container_label(dst.container_id, dst.slot, None)
                        ));
                        continue;
                    }
                    if dst_stack.is_none() {
                        self.set_slot(
                            dst.container_id,
                            dst.slot,
                            Some(ItemStack::new(&src_stack.name, moved, src_stack.meta)),
                        );
                    } else if let Some(d) = self
                        .get_ref_mut(resolve_slot(dst.container_id, dst.slot).unwrap())
                    {
                        d.count += moved;
                        d.stack_id = new_stack_id();
                    }
                    if from_created {
                        created_taken = true;
                    } else {
                        self.remove_from_slot(src, moved);
                    }
                    self.select_if_hotbar(dst, from_created);
                }
                StackAction::Swap { src, dst } => {
                    let (a, b) = (*src, *dst);
                    touch(&mut touched, a);
                    touch(&mut touched, b);
                    mark_held!(a);
                    mark_held!(b);
                    if resolve_slot(a.container_id, a.slot).is_none()
                        || resolve_slot(b.container_id, b.slot).is_none()
                    {
                        notes.push("swap with unresolvable slot skipped".into());
                        continue;
                    }
                    let stack_a = self.get_slot(a.container_id, a.slot).cloned();
                    let stack_b = self.get_slot(b.container_id, b.slot).cloned();
                    let a_created = is_created_container(a.container_id);
                    let b_created = is_created_container(b.container_id);
                    if a_created || b_created {
                        // swapping with the creative output: created item
                        // lands in the other slot, displaced item is
                        // destroyed, nothing stays staged
                        let created = if a_created { stack_a } else { stack_b };
                        let other = if a_created { b } else { a };
                        if let Some(created) = created {
                            self.set_slot(other.container_id, other.slot, Some(created));
                            self.select_if_hotbar(other, true);
                        }
                        self.created_item = None;
                        continue;
                    }
                    self.set_slot(a.container_id, a.slot, stack_b);
                    self.set_slot(b.container_id, b.slot, stack_a);
                }
                StackAction::Drop {
                    count,
                    src,
                    randomly,
                } => {
                    let count = *count as i32;
                    touch(&mut touched, *src);
                    mark_held!(*src);
                    let src_stack = match self.get_slot(src.container_id, src.slot).cloned()
                    {
                        Some(s) if count > 0 => s,
                        _ => {
                            notes.push(format!(
                                "drop from empty {} skipped",
                                container_label(src.container_id, src.slot, None)
                            ));
                            continue;
                        }
                    };
                    let from_created = is_created_container(src.container_id);
                    let dropped_count = if from_created {
                        count
                    } else {
                        count.min(src_stack.count)
                    };
                    drops.push((
                        ItemStack::new(&src_stack.name, dropped_count, src_stack.meta),
                        *randomly,
                    ));
                    if from_created {
                        self.created_item = None;
                    } else {
                        self.remove_from_slot(*src, dropped_count);
                    }
                }
                StackAction::Destroy { count, src, .. } => {
                    touch(&mut touched, *src);
                    mark_held!(*src);
                    if is_created_container(src.container_id) {
                        self.created_item = None;
                    } else {
                        self.remove_from_slot(*src, *count as i32);
                    }
                }
            }
        }
        if created_taken {
            // PocketMine discards the staged created item at request
            // end; keeping it would deliver a duplicate on menu close.
            // A create with no take stays staged (split-request and
            // close-rescue tolerance).
            self.created_item = None;
        }
        (touched, notes, drops)
    }

    // -- Legacy InventoryTransaction (Python _apply_normal_transaction) ---

    /// Apply normal (type 0) legacy actions. `current_window_id` is the
    /// open inventory window id, if any (its slots are the inventory).
    pub fn apply_legacy_actions(
        &mut self,
        actions: &[InventoryAction],
        current_window_id: Option<i64>,
    ) -> LegacyOutcome {
        let mut drops = Vec::new();
        let mut valid = true;
        for action in actions {
            if action.source == 2 && action.flags == Some(0) {
                if let Some(old) = &action.old_item {
                    drops.push(old.clone()); // drop into world
                }
            } else if action.source == 3 {
                // creative create/delete: nothing to do
            } else if action.source == 0 || action.source == 99999 {
                let window = action.window.unwrap_or(-1);
                if window == WINDOW_ID_UI as i64 {
                    match action.slot {
                        0 => self.cursor = action.new_item.clone(),
                        28..=31 => {
                            self.crafting[(action.slot - 28) as usize] =
                                action.new_item.clone()
                        }
                        _ => valid = false,
                    }
                    continue;
                }
                let slot_ref = if window == 0 || Some(window) == current_window_id {
                    if action.slot < 36 {
                        Some(SlotRef::Inventory(action.slot as usize))
                    } else {
                        None
                    }
                } else if window == 120 {
                    if action.slot < 4 {
                        Some(SlotRef::Armor(action.slot as usize))
                    } else {
                        None
                    }
                } else if window == 119 {
                    if action.slot < 1 {
                        Some(SlotRef::Offhand)
                    } else {
                        None
                    }
                } else {
                    None
                };
                let slot_ref = match slot_ref {
                    Some(r) => r,
                    None => {
                        valid = false;
                        continue;
                    }
                };
                if let Some(new_item) = &action.new_item {
                    if new_item.count > max_stack_size(&new_item.name)
                        && self.gamemode != 1
                    {
                        valid = false;
                        continue;
                    }
                }
                // Python clones and re-ids (set_ref does both).
                self.set_ref(slot_ref, action.new_item.clone());
            } else {
                valid = false;
            }
        }
        LegacyOutcome { drops, valid }
    }

    /// Dispatch a parsed InventoryTransaction like Python
    /// `handle_inventory_transaction`, minus the world interaction:
    /// use-item/use-on-entity/release are reported for the server.
    pub fn apply_inventory_transaction(
        &mut self,
        tx: &InventoryTransaction,
        current_window_id: Option<i64>,
    ) -> TransactionOutcome {
        match tx.transaction_type {
            0 => {
                let out = self.apply_legacy_actions(&tx.actions, current_window_id);
                TransactionOutcome::Normal {
                    drops: out.drops,
                    valid: out.valid,
                    send_response: tx.request_id != 0,
                }
            }
            1 => TransactionOutcome::Mismatch, // resync
            2 => TransactionOutcome::UseItem,
            3 => {
                if let Some(packets::TransactionData::UseOnEntity(d)) = &tx.data {
                    if (0..=8).contains(&d.hotbar_slot) {
                        self.selected_slot = d.hotbar_slot as usize;
                    }
                }
                TransactionOutcome::UseOnEntity {
                    send_response: tx.request_id != 0,
                }
            }
            4 => {
                if let Some(packets::TransactionData::Release(d)) = &tx.data {
                    if (0..=8).contains(&d.hotbar_slot) {
                        self.selected_slot = d.hotbar_slot as usize;
                    }
                }
                TransactionOutcome::Release
            }
            _ => TransactionOutcome::Mismatch,
        }
    }
}

fn padded(stacks: &[Option<ItemStack>], len: usize) -> Vec<Option<ItemStack>> {
    let mut out: Vec<Option<ItemStack>> = stacks.iter().take(len).cloned().collect();
    out.resize(len, None);
    out
}

/// Result of applying one ItemStackRequest.
#[derive(Clone, Debug)]
pub struct StackRequestOutcome {
    /// ItemStackResponse entry (result 0, final slot infos).
    pub response: StackResponseEntry,
    pub touched: Vec<(u8, u8)>,
    /// Per-action tolerance notes (skipped/replaced/swapped...).
    pub notes: Vec<String>,
    /// (stack, randomly) the server should spawn as item entities.
    pub drops: Vec<(ItemStack, bool)>,
    pub held_dirty: bool,
}

#[derive(Clone, Debug, Default)]
pub struct LegacyOutcome {
    pub drops: Vec<ItemStack>,
    pub valid: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TransactionOutcome {
    Normal {
        drops: Vec<ItemStack>,
        valid: bool,
        send_response: bool,
    },
    /// Inventory mismatch: server resyncs.
    Mismatch,
    /// Server handles block placement / item use from tx.data.
    UseItem,
    UseOnEntity {
        send_response: bool,
    },
    Release,
}

/// Python `_describe_stack_action` (for server logging).
pub fn describe_stack_action(action: &StackAction) -> String {
    let name = packets::stack_action_name(action.raw_type());
    match action {
        StackAction::Move { count, src, dst, .. } => format!(
            "{} x{} {} -> {}",
            name,
            count,
            container_label(src.container_id, src.slot, Some(src.stack_id)),
            container_label(dst.container_id, dst.slot, Some(dst.stack_id))
        ),
        StackAction::Swap { src, dst } => format!(
            "{} {} <-> {}",
            name,
            container_label(src.container_id, src.slot, Some(src.stack_id)),
            container_label(dst.container_id, dst.slot, Some(dst.stack_id))
        ),
        StackAction::Drop {
            count,
            src,
            randomly,
        } => format!(
            "{} x{} {} randomly={}",
            name,
            count,
            container_label(src.container_id, src.slot, Some(src.stack_id)),
            randomly
        ),
        StackAction::Destroy { count, src, .. } => format!(
            "{} x{} {}",
            name,
            count,
            container_label(src.container_id, src.slot, Some(src.stack_id))
        ),
        StackAction::CreativeCreate {
            entry_id,
            repetitions,
        } => {
            let item = creative_item(*entry_id)
                .map(|s| s.name.as_str())
                .unwrap_or("?");
            format!(
                "{} entry={} ({}) repetitions={}",
                name, entry_id, item, repetitions
            )
        }
        StackAction::MineBlock {
            hotbar_slot,
            durability,
            stack_id,
        } => format!(
            "{} hotbar={} durability={} stack#{}",
            name, hotbar_slot, durability, stack_id
        ),
        StackAction::Noop { .. } => name.to_string(),
    }
}


// ---------------------------------------------------------------------------
// 0.7.1: stack merge/split + mending (Horizon bundle/durability shape,
// horizon-rust/horizon @ 350c892, LGPL-3.0-or-later; Bedrock values).
// ---------------------------------------------------------------------------

/// Merge `src` into `dst` up to the vanilla max stack; returns how
/// many moved. Different item/meta or unstackable (max 1, e.g. tools)
/// moves nothing. Damaged tools never merge (max_stack 1 covers it).
pub fn merge_stacks(dst: &mut ItemStack, src: &mut ItemStack) -> i32 {
    if !dst.same_item(src) || dst.count <= 0 || src.count <= 0 {
        return 0;
    }
    let max = items::vanilla_max_stack(&dst.name);
    if max <= 1 { return 0; }
    let moved = (max - dst.count).max(0).min(src.count);
    dst.count += moved;
    src.count -= moved;
    moved
}

/// Split `amount` off a stack (fresh stack id for the taken part).
pub fn split_stack(stack: &mut ItemStack, amount: i32)
    -> Option<ItemStack>
{
    if amount <= 0 || stack.count <= 0 { return None; }
    let taken = amount.min(stack.count);
    stack.count -= taken;
    Some(ItemStack::new(stack.name.clone(), taken, stack.meta))
}

/// Mending: XP orb value repairs 2 durability per XP point on one
/// randomly chosen damaged mending item (caller picks); leftover XP
/// goes to the player. Returns (durability_repaired, xp_leftover).
pub fn mending_repair(damage: i64, xp: i64) -> (i64, i64) {
    if damage <= 0 || xp <= 0 { return (0, xp.max(0)); }
    let repaired = damage.min(xp * 2);
    let xp_used = (repaired + 1) / 2;
    (repaired, xp - xp_used)
}

/// XP orb merge/pickup values: orb denominations vanilla splits into.
pub fn xp_orb_split(total: i64) -> Vec<i64> {
    const SIZES: &[i64] = &[2477, 1237, 617, 307, 149, 73, 37, 17, 7, 3, 1];
    let mut left = total.max(0);
    let mut out = Vec::new();
    for &s in SIZES {
        while left >= s { out.push(s); left -= s; }
    }
    out
}

/// Total XP points needed to reach `level` from 0 (vanilla curve).
pub fn xp_total_for_level(level: i64) -> i64 {
    let l = level.max(0);
    if l <= 16 {
        l * l + 6 * l
    } else if l <= 31 {
        (5 * l * l - 81 * l + 720) / 2
    } else {
        (9 * l * l - 325 * l + 4440) / 2
    }
}
/// XP points from `level` to `level + 1`.
pub fn xp_for_next_level(level: i64) -> i64 {
    xp_total_for_level(level + 1) - xp_total_for_level(level)
}

#[cfg(test)]
mod tests_071_stacks {
    use super::*;
    #[test]
    fn merge_split_mending_xp() {
        let mut a = ItemStack::new("minecraft:stone", 60, 0);
        let mut b = ItemStack::new("minecraft:stone", 10, 0);
        assert_eq!(merge_stacks(&mut a, &mut b), 4);
        assert_eq!((a.count, b.count), (64, 6));
        let mut sword = ItemStack::new("minecraft:diamond_sword", 1, 0);
        let mut sword2 = ItemStack::new("minecraft:diamond_sword", 1, 0);
        assert_eq!(merge_stacks(&mut sword, &mut sword2), 0);
        let mut eggs = ItemStack::new("minecraft:egg", 16, 0);
        let taken = split_stack(&mut eggs, 5).unwrap();
        assert_eq!((eggs.count, taken.count), (11, 5));
        assert_eq!(mending_repair(10, 3), (6, 0));
        assert_eq!(mending_repair(3, 10), (3, 8));
        assert_eq!(xp_orb_split(10), vec![7, 3]);
        assert_eq!(xp_total_for_level(16), 352);
        assert_eq!(xp_total_for_level(30), 1395);
        assert_eq!(xp_for_next_level(0), 7);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(container_id: u8, slot: u8) -> SlotInfo {
        SlotInfo {
            container_id,
            slot,
            stack_id: 0,
            dynamic_id: None,
        }
    }
    fn req(actions: Vec<StackAction>) -> StackRequest {
        StackRequest {
            request_id: -7,
            actions,
            filter_strings: vec![],
            filter_cause: 0,
        }
    }
    fn creative_pick(entry: u64, dst: SlotInfo, count: u8) -> Vec<StackAction> {
        vec![
            StackAction::CreativeCreate {
                entry_id: entry,
                repetitions: 1,
            },
            StackAction::Move {
                raw_type: 0,
                count,
                src: info(CONTAINER_CREATED_OUTPUT, CREATED_OUTPUT_SLOT),
                dst,
            },
        ]
    }

    #[test]
    fn item_helpers() {
        assert_eq!(max_stack_size("minecraft:diamond_sword"), 1);
        assert_eq!(max_stack_size("minecraft:egg"), 16);
        assert_eq!(max_stack_size("minecraft:stone"), 64);
        assert_eq!(
            item_to_block_name("minecraft:wheat_seeds").as_deref(),
            Some("minecraft:wheat")
        );
        assert_eq!(
            item_to_block_name("minecraft:oak_sign").as_deref(),
            Some("minecraft:standing_sign")
        );
        assert!(is_placeable_item("minecraft:stone"));
        assert!(!is_placeable_item("minecraft:diamond_sword"));
        assert!(!is_placeable_item("minecraft:air"));
        assert!(is_block_item("minecraft:stone"));
        assert!(!is_block_item("minecraft:redstone"));
        assert_ne!(block_runtime_id_for_item("minecraft:stone"), 0);
        assert_eq!(max_durability("minecraft:diamond_pickaxe"), 1561);
        assert_eq!(max_durability("minecraft:iron_chestplate"), 240);
        assert_eq!(armor_info("minecraft:diamond_helmet"), Some((0, 3)));
    }

    #[test]
    fn creative_list_matches_packets() {
        let list = creative_content_list();
        assert!(list.len() > 1000);
        assert!(!in_creative("minecraft:air"));
        assert!(in_creative("minecraft:diamond"));
        let entry = creative_entry_id("minecraft:diamond").unwrap();
        assert_eq!(creative_item(entry).unwrap().name, "minecraft:diamond");
        assert_eq!(creative_item(entry).unwrap().count, 64);
    }

    #[test]
    fn container_slot_mapping_absolute() {
        // Final Python fix: inventory/hotbar/combined slots are absolute.
        assert_eq!(resolve_slot(CONTAINER_INVENTORY, 9), Some(SlotRef::Inventory(9)));
        assert_eq!(resolve_slot(CONTAINER_HOTBAR, 35), Some(SlotRef::Inventory(35)));
        assert_eq!(resolve_slot(CONTAINER_COMBINED, 0), Some(SlotRef::Inventory(0)));
        assert_eq!(resolve_slot(CONTAINER_INVENTORY, 36), None);
        assert_eq!(resolve_slot(CONTAINER_ARMOR, 3), Some(SlotRef::Armor(3)));
        assert_eq!(resolve_slot(CONTAINER_OFFHAND, 0), Some(SlotRef::Offhand));
        assert_eq!(resolve_slot(CONTAINER_CRAFTING_INPUT, 28), Some(SlotRef::Crafting(0)));
        assert_eq!(resolve_slot(CONTAINER_CRAFTING_INPUT, 35), Some(SlotRef::Crafting(3)));
        assert_eq!(resolve_slot(CONTAINER_CURSOR, 0), Some(SlotRef::Cursor));
        assert_eq!(
            resolve_slot(CONTAINER_CREATED_OUTPUT, CREATED_OUTPUT_SLOT),
            Some(SlotRef::Created)
        );
        assert_eq!(resolve_slot(15, 0), Some(SlotRef::Created)); // recipe grid
        assert_eq!(resolve_slot(30, 0), None); // shulker box: unresolvable
    }

    #[test]
    fn creative_tap_to_hotbar() {
        let mut inv = Inventory::new(1);
        let entry = creative_entry_id("minecraft:diamond_block").unwrap();
        let out = inv.apply_stack_request(&req(creative_pick(
            entry,
            info(CONTAINER_HOTBAR, 3),
            64,
        )));
        let held = inv.inventory[3].as_ref().unwrap();
        assert_eq!(held.name, "minecraft:diamond_block");
        assert_eq!(held.count, 64);
        assert_eq!(inv.selected_slot, 3, "tap-to-hotbar selects the slot");
        assert!(inv.created_item.is_none(), "staged item discarded after take");
        // Response confirms hotbar/3, never created_output.
        assert_eq!(out.response.result, 0);
        assert_eq!(out.response.request_id, -7);
        assert!(out
            .response
            .containers
            .iter()
            .all(|c| c.container_id != CONTAINER_CREATED_OUTPUT));
        let hotbar = out
            .response
            .containers
            .iter()
            .find(|c| c.container_id == CONTAINER_HOTBAR)
            .unwrap();
        assert_eq!(hotbar.slots[0].slot, 3);
        assert_eq!(hotbar.slots[0].count, 64);
        assert_ne!(hotbar.slots[0].stack_id, 0);
    }

    #[test]
    fn creative_cursor_then_close_rescue() {
        let mut inv = Inventory::new(1);
        inv.selected_slot = 2;
        let entry = creative_entry_id("minecraft:golden_apple").unwrap();
        // create + take to cursor
        inv.apply_stack_request(&req(creative_pick(
            entry,
            info(CONTAINER_CURSOR, 0),
            64,
        )));
        assert_eq!(inv.cursor.as_ref().unwrap().name, "minecraft:golden_apple");
        // close: cursor returns preferring the selected slot
        let drops = inv.return_cursor_and_crafting();
        assert!(drops.is_empty());
        assert!(inv.cursor.is_none());
        assert_eq!(
            inv.inventory[2].as_ref().unwrap().name,
            "minecraft:golden_apple"
        );
        // create only, then close: staged item is delivered, not deleted
        inv.apply_stack_request(&req(vec![StackAction::CreativeCreate {
            entry_id: creative_entry_id("minecraft:emerald").unwrap(),
            repetitions: 1,
        }]));
        assert!(inv.created_item.is_some());
        let drops = inv.return_cursor_and_crafting();
        assert!(drops.is_empty());
        assert!(inv.created_item.is_none());
        assert_eq!(inv.count_item("minecraft:emerald"), 64);
    }

    #[test]
    fn creative_replace_occupied() {
        let mut inv = Inventory::new(1);
        inv.inventory[0] = Some(ItemStack::new("minecraft:dirt", 12, 0));
        let entry = creative_entry_id("minecraft:diamond_sword").unwrap();
        let out = inv.apply_stack_request(&req(creative_pick(
            entry,
            info(CONTAINER_COMBINED, 0),
            1,
        )));
        let slot = inv.inventory[0].as_ref().unwrap();
        assert_eq!(slot.name, "minecraft:diamond_sword");
        assert_eq!(slot.count, 1);
        assert!(out.notes.iter().any(|n| n.contains("creative replace")));
        assert_eq!(inv.count_item("minecraft:dirt"), 0);
    }

    #[test]
    fn stack_merge_split_swap_drop_destroy() {
        let mut inv = Inventory::new(0);
        inv.inventory[0] = Some(ItemStack::new("minecraft:stone", 64, 0));
        inv.inventory[1] = Some(ItemStack::new("minecraft:stone", 10, 0));
        // take half of slot0 to cursor (split)
        inv.apply_stack_request(&req(vec![StackAction::Move {
            raw_type: 0,
            count: 32,
            src: info(CONTAINER_HOTBAR, 0),
            dst: info(CONTAINER_CURSOR, 0),
        }]));
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 32);
        assert_eq!(inv.cursor.as_ref().unwrap().count, 32);
        // place cursor onto slot1: merges, capped at 64, remainder stays
        inv.apply_stack_request(&req(vec![StackAction::Move {
            raw_type: 1,
            count: 32,
            src: info(CONTAINER_CURSOR, 0),
            dst: info(CONTAINER_INVENTORY, 1),
        }]));
        assert_eq!(inv.inventory[1].as_ref().unwrap().count, 42);
        assert!(inv.cursor.is_none());
        // swap slot0/slot1
        inv.apply_stack_request(&req(vec![StackAction::Swap {
            src: info(CONTAINER_HOTBAR, 0),
            dst: info(CONTAINER_HOTBAR, 1),
        }]));
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 42);
        assert_eq!(inv.inventory[1].as_ref().unwrap().count, 32);
        // drop 5 from slot0, destroy 2 from slot1, consume rest of slot1
        let out = inv.apply_stack_request(&req(vec![
            StackAction::Drop {
                count: 5,
                src: info(CONTAINER_HOTBAR, 0),
                randomly: false,
            },
            StackAction::Destroy {
                raw_type: 4,
                count: 2,
                src: info(CONTAINER_HOTBAR, 1),
            },
            StackAction::Destroy {
                raw_type: 5,
                count: 99,
                src: info(CONTAINER_HOTBAR, 1),
            },
        ]));
        assert_eq!(out.drops.len(), 1);
        assert_eq!(out.drops[0].0.count, 5);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 37);
        assert!(inv.inventory[1].is_none());
        // impossible action is skipped, not fatal
        let out = inv.apply_stack_request(&req(vec![StackAction::Move {
            raw_type: 0,
            count: 1,
            src: info(CONTAINER_HOTBAR, 8),
            dst: info(CONTAINER_CURSOR, 0),
        }]));
        assert_eq!(out.response.result, 0);
        assert!(!out.notes.is_empty());
    }

    #[test]
    fn add_to_inventory_merge_then_empty() {
        let mut inv = Inventory::new(0);
        inv.inventory[5] = Some(ItemStack::new("minecraft:stone", 60, 0));
        let leftover = inv.add_to_inventory(&ItemStack::new("minecraft:stone", 100, 0));
        assert_eq!(leftover, 0);
        assert_eq!(inv.inventory[5].as_ref().unwrap().count, 64);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 64);
        assert_eq!(inv.inventory[1].as_ref().unwrap().count, 32);
        // full inventory -> leftover
        for i in 0..36 {
            inv.inventory[i] = Some(ItemStack::new("minecraft:dirt", 64, 0));
        }
        assert_eq!(
            inv.add_to_inventory(&ItemStack::new("minecraft:stone", 10, 0)),
            10
        );
    }

    #[test]
    fn legacy_transaction_actions() {
        let mut inv = Inventory::new(0);
        let action = |source, window, flags, slot, old, new| InventoryAction {
            source,
            window,
            flags,
            slot,
            old_item: old,
            new_item: new,
        };
        let out = inv.apply_legacy_actions(
            &[
                action(0, Some(0), None, 4, None,
                       Some(ItemStack::new("minecraft:apple", 3, 0))),
                action(0, Some(124), None, 0, None,
                       Some(ItemStack::new("minecraft:stone", 1, 0))),
                action(2, None, Some(0), 0,
                       Some(ItemStack::new("minecraft:dirt", 2, 0)), None),
                action(3, None, None, 0, None, None), // creative: ignored
            ],
            None,
        );
        assert!(out.valid);
        assert_eq!(inv.inventory[4].as_ref().unwrap().name, "minecraft:apple");
        assert_eq!(inv.cursor.as_ref().unwrap().name, "minecraft:stone");
        assert_eq!(out.drops.len(), 1);
        // overstack in survival is rejected
        let out = inv.apply_legacy_actions(
            &[action(0, Some(0), None, 4, None,
                     Some(ItemStack::new("minecraft:apple", 99, 0)))],
            None,
        );
        assert!(!out.valid);
        assert_eq!(inv.inventory[4].as_ref().unwrap().count, 3);
    }

    #[test]
    fn pick_block_and_clear() {
        let mut inv = Inventory::new(0);
        inv.inventory[12] = Some(ItemStack::new("minecraft:stone", 5, 0));
        assert!(inv.pick_block("minecraft:stone"));
        assert_eq!(inv.inventory[0].as_ref().unwrap().name, "minecraft:stone");
        assert!(!inv.pick_block("minecraft:diamond_block")); // survival, absent
        inv.gamemode = 1;
        assert!(inv.pick_block("minecraft:diamond_block"));
        assert_eq!(inv.count_item("minecraft:diamond_block"), 64);
        assert_eq!(inv.clear_items(Some("minecraft:stone"), 3), 3);
        assert_eq!(inv.count_item("minecraft:stone"), 2);
        assert!(inv.clear_items(None, -1) > 0);
        assert_eq!(inv.count_item("minecraft:diamond_block"), 0);
    }

    #[test]
    fn enchant_held_and_armor_math() {
        let mut inv = Inventory::new(0);
        inv.inventory[0] = Some(ItemStack::new("minecraft:diamond_sword", 1, 0));
        inv.enchant_held("sharpness", 5, false).unwrap();
        assert!(inv.enchant_held("smite", 5, false).is_err());
        assert_eq!(gameplay::enchant_level(&inv.held_enchantments(), "sharpness"), 5);
        // survives set_ref re-id
        let stack = inv.inventory[0].clone().unwrap();
        inv.set_ref(SlotRef::Inventory(1), Some(stack));
        let moved = inv.inventory[1].as_ref().unwrap();
        assert_eq!(gameplay::enchant_level(&inv.enchantments_of(moved), "sharpness"), 5);
        // full diamond + protection
        for (i, piece) in ["diamond_helmet","diamond_chestplate","diamond_leggings","diamond_boots"].iter().enumerate() {
            inv.armor[i] = Some(ItemStack::new(format!("minecraft:{}", piece), 1, 0));
        }
        assert_eq!(inv.armor_points(), 20);
        assert_eq!(inv.armor_toughness_total(), 8.0);
        assert!((inv.damage_after_armor(10.0, "player", 0) - 3.0).abs() < 1e-9);
    }

    #[test]
    fn creative_sorted_grouped() {
        let list = creative_content_list_sorted();
        assert_eq!(list.len(), creative_content_list().len());
        let cats: Vec<i32> = list.iter().map(|s| creative_category(&s.name)).collect();
        assert!(cats.windows(2).all(|w| w[0] <= w[1]));
    }
}

#[cfg(test)]
mod survival_tests {
    use super::*;

    #[test]
    fn damage_cause_taxonomy() {
        // Mob melee carries the mob short name: shield-blockable,
        // armor applies (the P0-5 shield bug).
        for cause in ["zombie", "vindicator", "player", "melee"] {
            let p = damage_profile(cause);
            assert!(p.armor_applies && p.shield_blockable, "{cause}");
        }
        // Fire/lava/magma: armor points DO apply.
        for cause in ["fire", "in_fire", "on_fire", "lava", "magma"] {
            let p = damage_profile(cause);
            assert!(p.armor_applies, "{cause}");
            assert_eq!(p.epf_kind, "fire");
            assert!(!p.shield_blockable);
        }
        // Campfire bypasses armor points but keeps fire EPF.
        let p = damage_profile("campfire");
        assert!(!p.armor_applies && p.epf_kind == "fire");
        // Fall/drown/suffocation/freeze/magic: EPF only.
        assert_eq!(damage_profile("fall").epf_kind, "fall");
        for cause in ["drown", "suffocation", "freeze", "magic"] {
            let p = damage_profile(cause);
            assert!(!p.armor_applies && p.resistance_applies, "{cause}");
        }
        // Void/starve: nothing reduces them, no i-frames.
        for cause in ["void", "starve"] {
            let p = damage_profile(cause);
            assert!(!p.armor_applies && !p.resistance_applies);
            assert!(!p.hurt_frames_apply && !p.shield_blockable);
        }
        assert!(!damage_profile("void").absorption_applies);
        assert!(damage_profile("starve").absorption_applies);
        // Explosion/projectile/fireball blockable with their EPF.
        assert_eq!(damage_profile("explosion").epf_kind, "blast");
        assert_eq!(damage_profile("trident").epf_kind, "projectile");
        assert_eq!(damage_profile("fireball").epf_kind, "fireball");
        assert!(damage_profile("explosion").shield_blockable);
    }

    #[test]
    fn armor_reduction_and_durability_rules() {
        let mut inv = Inventory::new(0);
        for (i, piece) in ["diamond_helmet", "diamond_chestplate",
            "diamond_leggings", "diamond_boots"].iter().enumerate() {
            inv.armor[i] =
                Some(ItemStack::new(format!("minecraft:{piece}"), 1, 0));
        }
        // Fire damage is reduced by armor points (20 pts, tough 8):
        // 4 * (1 - max(4, 20 - 4/4)/20... ) via the vanilla formula.
        let fire = inv.damage_after_armor(4.0, "lava", 0);
        assert!(fire < 1.0, "lava through diamond: {fire}");
        // Fall ignores armor points entirely (no enchants here).
        assert_eq!(inv.damage_after_armor(7.0, "fall", 0), 7.0);
        // Void/starve ignore Resistance too.
        assert_eq!(inv.damage_after_armor(4.0, "void", 5), 4.0);
        assert_eq!(inv.damage_after_armor(1.0, "starve", 5), 1.0);
        // Durability: max(1, floor(amount/4)), armor causes only.
        assert_eq!(armor_durability_loss(3.0, "zombie"), 1);
        assert_eq!(armor_durability_loss(10.0, "zombie"), 2);
        assert_eq!(armor_durability_loss(10.0, "fall"), 0);
        assert_eq!(armor_durability_loss(10.0, "campfire"), 0);
        assert_eq!(armor_durability_loss(4.0, "lava"), 1);
        let broken = inv.damage_armor_for_hit(10.0, "zombie");
        assert!(broken.is_empty());
        for piece in inv.armor.iter().flatten() {
            assert_eq!(inv.damage_of(piece), 2);
        }
        // Fall hit damages no armor.
        inv.damage_armor_for_hit(20.0, "fall");
        for piece in inv.armor.iter().flatten() {
            assert_eq!(inv.damage_of(piece), 2);
        }
        // Shield durability: free below 3, floor+1 at/above.
        assert_eq!(shield_durability_loss(2.9), 0);
        assert_eq!(shield_durability_loss(3.0), 4);
        assert_eq!(shield_durability_loss(10.5), 11);
    }

    #[test]
    fn death_drops_and_xp() {
        let mut inv = Inventory::new(0);
        inv.inventory[0] = Some(ItemStack::new("minecraft:diamond", 3, 0));
        inv.armor[0] =
            Some(ItemStack::new("minecraft:diamond_helmet", 1, 0));
        inv.offhand[0] = Some(ItemStack::new("minecraft:shield", 1, 0));
        inv.cursor = Some(ItemStack::new("minecraft:stone", 5, 0));
        inv.crafting[0] = Some(ItemStack::new("minecraft:stick", 2, 0));
        let cursed = ItemStack::new("minecraft:diamond_sword", 1, 0);
        inv.enchantments.insert(
            cursed.stack_id, vec![("curse_of_vanishing".into(), 1)]);
        inv.inventory[1] = Some(cursed);
        let out = inv.take_death_drops(false);
        assert_eq!(out.drops.len(), 5); // inv+armor+offhand+cursor+craft
        assert_eq!(out.vanished, 1);
        assert!(inv.inventory.iter().all(|s| s.is_none()));
        assert!(inv.armor.iter().all(|s| s.is_none()));
        assert!(inv.offhand.iter().all(|s| s.is_none()));
        assert!(inv.cursor.is_none());
        // keepInventory keeps stacks, vanishing still destroys.
        inv.inventory[0] = Some(ItemStack::new("minecraft:diamond", 1, 0));
        let cursed = ItemStack::new("minecraft:diamond_sword", 1, 0);
        inv.enchantments.insert(
            cursed.stack_id, vec![("curse_of_vanishing".into(), 1)]);
        inv.inventory[1] = Some(cursed);
        let out = inv.take_death_drops(true);
        assert!(out.drops.is_empty());
        assert_eq!(out.vanished, 1);
        assert!(inv.inventory[0].is_some());
        assert!(inv.inventory[1].is_none());
        // Death XP: min(7*level, 100).
        assert_eq!(death_xp_drop(0), 0);
        assert_eq!(death_xp_drop(10), 70);
        assert_eq!(death_xp_drop(30), 100);
    }
}

#[cfg(test)]
mod tests_072_side_data {
    use super::*;
    #[test]
    fn enchanted_stack_not_merged_or_reidded() {
        let mut inv = Inventory::new(0);
        // Plain stack of the same item already present.
        inv.inventory[0] = Some(ItemStack::new(
            "minecraft:diamond_sword", 1, 0));
        let ench = ItemStack::new("minecraft:diamond_sword", 1, 0);
        let id = ench.stack_id;
        inv.enchantments.insert(id, vec![("sharpness".into(), 5)]);
        inv.damage.insert(id, 42);
        assert_eq!(inv.add_to_inventory(&ench), 0);
        // Placed whole in an empty slot, same stack_id, side-data
        // still resolves; plain stack untouched.
        let placed = inv.inventory.iter().flatten()
            .find(|s| s.stack_id == id).expect("placed");
        assert_eq!(placed.count, 1);
        assert_eq!(inv.damage_of(placed), 42);
        assert_eq!(inv.enchantments_of(placed).len(), 1);
        assert_eq!(inv.inventory[0].as_ref().unwrap().count, 1);
        // Plain items still merge as before.
        let mut inv2 = Inventory::new(0);
        inv2.inventory[0] = Some(ItemStack::new("minecraft:stone", 60, 0));
        assert_eq!(inv2.add_to_inventory(
            &ItemStack::new("minecraft:stone", 10, 0)), 0);
        assert_eq!(inv2.inventory[0].as_ref().unwrap().count, 64);
    }
}

#[cfg(test)]
mod tests_072_creative {
    use super::*;
    use std::collections::HashSet;

    /// Every catalog entry must resolve to a real item id, a valid
    /// variant meta, a canonical block-state form (when specified)
    /// and decodable NBT — i.e. a texture-bearing vanilla form.
    #[test]
    fn catalog_every_entry_resolves() {
        let cat = creative_catalog();
        assert_eq!(cat.len(), 1713);
        let reg = registry();
        let mut seen: HashSet<(&str, u32, Option<&str>, Option<&str>)> =
            HashSet::new();
        for (i, e) in cat.iter().enumerate() {
            assert!(
                reg.item_by_name.contains_key(e.name),
                "entry {} {} not in item registry", i + 1, e.name);
            assert_ne!(
                reg.item_by_name[e.name], 0,
                "entry {} {} has air id", i + 1, e.name);
            assert!(
                items::creative_meta_valid(e.name, e.meta),
                "entry {} {} meta {} is not a real variant",
                i + 1, e.name, e.meta);
            assert!(
                seen.insert((e.name, e.meta, e.block_states_b64, e.nbt_b64)),
                "duplicate catalog entry {} {} meta {}",
                i + 1, e.name, e.meta);
            if let Some(bs) = e.block_states_b64 {
                let block = item_to_block_name(e.name).unwrap_or_else(|| {
                    panic!("entry {} {} has block states but no block",
                        i + 1, e.name)
                });
                let bytes = crate::registry::decode_base64(bs);
                let states = crate::registry::parse_block_states_nbt(&bytes)
                    .unwrap_or_else(|| panic!(
                        "entry {} {} block-states NBT does not parse",
                        i + 1, e.name));
                assert!(
                    reg.state_index(&block, &states).is_some(),
                    "entry {} {} states {:?} not a canonical state of {}",
                    i + 1, e.name, states, block);
                assert_ne!(e.block_runtime_id(), 0,
                    "entry {} {} block runtime id 0", i + 1, e.name);
                assert!(reg.by_hash.contains_key(&e.block_runtime_id()),
                    "entry {} {} runtime id not a canonical hash",
                    i + 1, e.name);
            }
            if let Some(nbt) = e.nbt_b64 {
                let bytes = crate::registry::decode_base64(nbt);
                assert_eq!(bytes.first(), Some(&10),
                    "entry {} {} NBT is not a compound", i + 1, e.name);
                assert_eq!(*bytes.last().unwrap(), 0,
                    "entry {} {} NBT not terminated", i + 1, e.name);
                let prefix = e.extra_data_nbt_prefix();
                assert_eq!(&prefix[..3], &[0xFF, 0xFF, 0x01]);
                assert_eq!(&prefix[3..], &bytes[..]);
            }
            // Stack template: right name/meta, sane count.
            let s = e.stack();
            assert_eq!(s.name, e.name);
            assert_eq!(s.meta, e.meta);
            assert!(s.count >= 1 && s.count <= 64,
                "entry {} {} count {}", i + 1, e.name, s.count);
        }
    }

    #[test]
    fn catalog_tabs_and_order() {
        let cat = creative_catalog();
        // Tabs are contiguous and in vanilla order.
        assert!(cat.windows(2).all(|w| w[0].category <= w[1].category));
        let count = |c: CreativeCategory| {
            cat.iter().filter(|e| e.category == c).count()
        };
        assert_eq!(count(CreativeCategory::Construction), 473);
        assert_eq!(count(CreativeCategory::Nature), 398);
        assert_eq!(count(CreativeCategory::Equipment), 315);
        assert_eq!(count(CreativeCategory::Items), 527);
        // Tab anchors (first entry of each vanilla tab).
        assert_eq!(cat[0].name, "minecraft:oak_planks");
        let nature = cat.iter().position(|e| e.category == CreativeCategory::Nature).unwrap();
        assert_eq!(cat[nature].name, "minecraft:grass_block");
        let equip = cat.iter().position(|e| e.category == CreativeCategory::Equipment).unwrap();
        assert_eq!(cat[equip].name, "minecraft:leather_helmet");
        let items_tab = cat.iter().position(|e| e.category == CreativeCategory::Items).unwrap();
        assert_eq!(cat[items_tab].name, "minecraft:stick");
        // Items tab closes with wither/dragon eggs + debug stick.
        assert_eq!(cat[cat.len() - 3].name, "minecraft:wither_spawn_egg");
        assert_eq!(cat[cat.len() - 2].name, "minecraft:ender_dragon_spawn_egg");
        assert_eq!(cat[cat.len() - 1].name, "minecraft:debug_stick");
        // Category lookup agrees with the catalog; junk is 5.
        assert_eq!(creative_category("minecraft:oak_planks"), 1);
        assert_eq!(creative_category("minecraft:grass_block"), 2);
        assert_eq!(creative_category("minecraft:diamond_sword"), 3);
        assert_eq!(creative_category("minecraft:stick"), 4);
        assert_eq!(creative_category("minecraft:allow"), 5);
        assert!(creative_order_rank("minecraft:oak_planks")
            < creative_order_rank("minecraft:grass_block"));
    }

    #[test]
    fn catalog_no_wrong_or_technical_items() {
        // Legacy meta-family ids, technical/education blocks and
        // crop/wall-fan/double-slab forms vanilla never shows.
        for name in [
            "minecraft:wool", "minecraft:planks", "minecraft:log",
            "minecraft:log2", "minecraft:leaves", "minecraft:leaves2",
            "minecraft:sapling", "minecraft:dye", "minecraft:boat",
            "minecraft:chest_boat", "minecraft:skull",
            "minecraft:spawn_egg", "minecraft:banner_pattern",
            "minecraft:carpet", "minecraft:concrete",
            "minecraft:concrete_powder", "minecraft:stained_glass",
            "minecraft:stonebrick", "minecraft:wood", "minecraft:fence",
            "minecraft:allow", "minecraft:deny", "minecraft:border_block",
            "minecraft:camera", "minecraft:chalkboard", "minecraft:board",
            "minecraft:command_block", "minecraft:chain_command_block",
            "minecraft:repeating_command_block",
            "minecraft:command_block_minecart",
            "minecraft:structure_block", "minecraft:jigsaw",
            "minecraft:barrier", "minecraft:info_update",
            "minecraft:info_update2", "minecraft:unknown",
            "minecraft:deprecated_anvil", "minecraft:glowingobsidian",
            "minecraft:netherreactor", "minecraft:monster_egg",
            "minecraft:agent_spawn_egg", "minecraft:npc_spawn_egg",
            "minecraft:element_1", "minecraft:compound",
            "minecraft:balloon", "minecraft:chemistry_table",
            "minecraft:hard_glass", "minecraft:carrots",
            "minecraft:potatoes", "minecraft:melon_stem",
            "minecraft:pumpkin_stem", "minecraft:cocoa",
            "minecraft:sweet_berry_bush", "minecraft:cave_vines",
            "minecraft:tube_coral_wall_fan", "minecraft:redstone_wire",
            "minecraft:trip_wire", "minecraft:powder_snow",
            "minecraft:filled_map", "minecraft:written_book",
            "minecraft:double_stone_block_slab", "minecraft:air",
        ] {
            assert!(!in_creative(name), "{} must not be in creative", name);
        }
        // Bedrock / mob spawner ARE vanilla Nature entries.
        assert!(in_creative("minecraft:bedrock"));
        assert!(in_creative("minecraft:mob_spawner"));
        assert!(in_creative("minecraft:diamond"));
    }

    #[test]
    fn catalog_variant_families_complete() {
        let cat = creative_catalog();
        let family = |name: &str| -> Vec<&CreativeEntry> {
            cat.iter().filter(|e| e.name == name).collect()
        };
        // Potions: 47 aux each form (water .. infested).
        for form in ["minecraft:potion", "minecraft:splash_potion",
                     "minecraft:lingering_potion"] {
            let f = family(form);
            assert_eq!(f.len(), 47, "{}", form);
            assert_eq!(f.first().unwrap().meta, 0);
            assert_eq!(f.last().unwrap().meta, 46);
        }
        // Arrows: plain + 42 tipped (meta 6..=47).
        let arrows = family("minecraft:arrow");
        assert_eq!(arrows.len(), 43);
        assert_eq!(arrows[0].meta, 0);
        assert_eq!(arrows[1].meta, 6);
        assert_eq!(arrows.last().unwrap().meta, 47);
        // Beds and banners: all 16 colours; banners carry NBT and
        // the 17th is the ominous banner (meta 15 + pattern NBT).
        assert_eq!(family("minecraft:bed").len(), 16);
        let banners = family("minecraft:banner");
        assert_eq!(banners.len(), 17);
        assert!(banners.iter().all(|e| e.nbt_b64.is_some()));
        let mut banner_metas: Vec<u32> =
            banners.iter().map(|e| e.meta).collect();
        banner_metas.sort_unstable();
        assert_eq!(banner_metas,
            vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 15]);
        // Banner patterns are the 10 real pattern items.
        let patterns = cat.iter()
            .filter(|e| e.name.ends_with("_banner_pattern")).count();
        assert_eq!(patterns, 10);
        // Enchanted books: 122, all with ench NBT.
        let books = family("minecraft:enchanted_book");
        assert_eq!(books.len(), 122);
        assert!(books.iter().all(|e| e.nbt_b64.is_some() && e.meta == 0));
        // Fireworks: 17 rockets + 16 stars, all NBT.
        assert_eq!(family("minecraft:firework_rocket").len(), 17);
        let stars = family("minecraft:firework_star");
        assert_eq!(stars.len(), 16);
        assert!(stars.iter().all(|e| e.nbt_b64.is_some()));
        // Spawn eggs: exactly the 81 vanilla eggs, meta 0.
        let eggs: Vec<&CreativeEntry> = cat.iter()
            .filter(|e| e.name.ends_with("_spawn_egg")).collect();
        assert_eq!(eggs.len(), 81);
        assert!(eggs.iter().all(|e| e.meta == 0));
        // Shield: single plain entry (pattern comes from banner NBT
        // when combined; vanilla menu shield has no NBT).
        let shield = family("minecraft:shield");
        assert_eq!(shield.len(), 1);
        assert_eq!(shield[0].meta, 0);
        assert!(shield[0].nbt_b64.is_none());
        // Heads/skulls carry block-state forms.
        for head in ["minecraft:player_head", "minecraft:zombie_head",
                     "minecraft:creeper_head", "minecraft:dragon_head",
                     "minecraft:piglin_head", "minecraft:skeleton_skull",
                     "minecraft:wither_skeleton_skull"] {
            let f = family(head);
            assert_eq!(f.len(), 1, "{}", head);
            assert!(f[0].block_states_b64.is_some(), "{}", head);
        }
        // Goat horns 8, ominous bottles 5, maps: empty + locator.
        assert_eq!(family("minecraft:goat_horn").len(), 8);
        assert_eq!(family("minecraft:ominous_bottle").len(), 5);
        let maps = family("minecraft:empty_map");
        assert_eq!(maps.len(), 2);
        assert_eq!(maps[1].meta, 2);
    }

    #[test]
    fn catalog_stacks_match_entries() {
        let stacks = creative_catalog_stacks();
        assert_eq!(stacks.len(), creative_catalog().len());
        assert_eq!(stacks[0].name, "minecraft:oak_planks");
        assert_eq!(stacks[0].count, 64);
        // A meta variant keeps its meta in the template (the old
        // list sent meta 0 for everything).
        let idx = creative_catalog().iter()
            .position(|e| e.name == "minecraft:potion" && e.meta == 21)
            .unwrap();
        assert_eq!(stacks[idx].meta, 21);
        assert_eq!(creative_catalog_entry(idx as u64 + 1).unwrap().meta, 21);
        assert!(creative_catalog_entry(0).is_none());
        assert!(creative_catalog_entry(1714).is_none());
    }
}

// ---------------------------------------------------------------------------
// 072-wave2-A: XP level deduction for enchanting/anvil (checklist
// #91/#92/#160) and NBT-aware stack merging (W52 groundwork).
// ---------------------------------------------------------------------------

/// Deduct whole levels from a total-XP balance (enchanting table
/// slot charge, anvil cost), preserving the within-level progress
/// fraction like vanilla. Returns the new total, or None when the
/// player has fewer levels than the cost (creative bypasses at the
/// call site).
pub fn xp_deduct_levels(total_xp: i64, levels: i64) -> Option<i64> {
    if levels <= 0 {
        return Some(total_xp.max(0));
    }
    let level = xp_level_of(total_xp);
    if level < levels {
        return None;
    }
    let into = total_xp - xp_total_for_level(level);
    let span = xp_for_next_level(level).max(1);
    let new_level = level - levels;
    let new_into =
        (into as f64 / span as f64 * xp_for_next_level(new_level) as f64)
            .floor() as i64;
    Some(xp_total_for_level(new_level) + new_into)
}

/// Stacks merge only when name, meta AND item NBT all match
/// (renamed/enchanted/trimmed stacks never merge with plain ones;
/// two identically-renamed stacks do). Wave-2: `merge_stacks`
/// above compares name/meta only via `same_item`.
pub fn stacks_mergeable(a: &ItemStack, b: &ItemStack) -> bool {
    a.name == b.name && a.meta == b.meta && a.nbt == b.nbt
}

/// NBT-aware merge: like `merge_stacks` but refuses NBT mismatches.
pub fn merge_stacks_nbt(dst: &mut ItemStack, src: &mut ItemStack) -> i32 {
    if !stacks_mergeable(dst, src) {
        return 0;
    }
    merge_stacks(dst, src)
}

#[cfg(test)]
mod tests_072_wave2_inventory {
    use super::*;

    #[test]
    fn xp_level_deduction() {
        // Level 30 exactly (1395) minus 3 levels = level 27 total.
        assert_eq!(
            xp_deduct_levels(1395, 3),
            Some(xp_total_for_level(27))
        );
        // Halfway through level 30 stays halfway through level 27.
        let half = 1395 + xp_for_next_level(30) / 2;
        let after = xp_deduct_levels(half, 3).unwrap();
        assert_eq!(xp_level_of(after), 27);
        let into = after - xp_total_for_level(27);
        assert!(into > 0 && into < xp_for_next_level(27));
        // Not enough levels.
        assert_eq!(xp_deduct_levels(100, 30), None);
        assert_eq!(xp_deduct_levels(100, 0), Some(100));
    }

    #[test]
    fn nbt_merge_rules() {
        let mut plain = ItemStack::new("minecraft:stone", 60, 0);
        let mut named = ItemStack::new("minecraft:stone", 10, 0);
        named.nbt = Some(vec![1, 2, 3]);
        assert!(!stacks_mergeable(&plain, &named));
        assert_eq!(merge_stacks_nbt(&mut plain, &mut named), 0);
        let mut named2 = ItemStack::new("minecraft:stone", 10, 0);
        named2.nbt = Some(vec![1, 2, 3]);
        assert!(stacks_mergeable(&named, &named2));
        assert_eq!(merge_stacks_nbt(&mut named, &mut named2), 10);
        assert_eq!(named.count, 20);
    }
}
