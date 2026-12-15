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
// Creative content (Python 8429-8510; list itself built in packets)
// ---------------------------------------------------------------------------

/// Creative entry templates; entry_id = index + 1 (Python CREATIVE_ITEMS).
pub fn creative_content_list() -> &'static [ItemStack] {
    creative_items()
}

/// Creative list in vanilla tab order (construction/nature/equipment/
/// items, families grouped). NOTE: entry ids sent to the client come
/// from packets::creative_items order; packets must sort by
/// gameplay::creative_sort_key for the menu to show this order
/// (PARALLEL_NOTES.md).
pub fn creative_content_list_sorted() -> Vec<ItemStack> {
    let mut list: Vec<ItemStack> = creative_items().to_vec();
    list.sort_by_key(|s| gameplay::creative_sort_key(&s.name));
    list
}

/// Python `_in_creative`.
pub fn in_creative(name: &str) -> bool {
    use std::collections::HashSet;
    use std::sync::OnceLock;
    static NAMES: OnceLock<HashSet<&'static str>> = OnceLock::new();
    NAMES
        .get_or_init(|| creative_items().iter().map(|s| s.name.as_str()).collect())
        .contains(name)
}

/// entry_id (1-based) of a creative item name, if present.
pub fn creative_entry_id(name: &str) -> Option<u64> {
    creative_items()
        .iter()
        .position(|s| s.name == name)
        .map(|i| i as u64 + 1)
}

/// Python `_creative_category`: 1 construction, 2 nature, 3 equipment,
/// 4 items. (Not sent in protocol 766; kept for parity/tooling.)
pub fn creative_category(name: &str) -> i32 {
    const STACK_1_SUFFIXES: &[&str] = &[
        "_sword", "_pickaxe", "_axe", "_shovel", "_hoe", "_helmet",
        "_chestplate", "_leggings", "_boots", "_horse_armor", "_boat",
        "_chest_boat", "_raft", "_chest_raft", "_banner_pattern",
        "_smithing_template",
    ];
    const STACK_1: &[&str] = &[
        "minecraft:bow", "minecraft:crossbow", "minecraft:shield",
        "minecraft:elytra", "minecraft:trident", "minecraft:fishing_rod",
        "minecraft:flint_and_steel", "minecraft:shears", "minecraft:brush",
        "minecraft:spyglass", "minecraft:carrot_on_a_stick",
        "minecraft:warped_fungus_on_a_stick", "minecraft:totem_of_undying",
        "minecraft:enchanted_book", "minecraft:writable_book",
        "minecraft:written_book", "minecraft:filled_map",
        "minecraft:music_disc_13", "minecraft:saddle", "minecraft:mace",
    ];
    if STACK_1_SUFFIXES.iter().any(|s| name.ends_with(s)) || STACK_1.contains(&name) {
        return 3;
    }
    const NATURE: &[&str] = &[
        "sapling", "leaves", "flower", "seed", "grass", "fern", "mushroom",
        "coral", "kelp", "vine", "bamboo", "cactus", "pumpkin", "melon",
        "berry", "apple", "carrot", "potato", "beetroot", "wheat", "egg",
        "feather", "leather", "wool", "dirt", "sand", "gravel", "clay",
        "snow", "ice", "log", "wood", "stem", "roots", "azalea", "dripleaf",
        "spore",
    ];
    if NATURE.iter().any(|w| name.contains(w)) {
        return 2;
    }
    if registry().item_by_name.get(name).copied().unwrap_or(999) <= 255 {
        return 1;
    }
    4
}

// ---------------------------------------------------------------------------
// Inventory state
// ---------------------------------------------------------------------------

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
    pub fn add_to_inventory(&mut self, stack: &ItemStack) -> i32 {
        let mut remaining = stack.count;
        let limit = max_stack_size(&stack.name);
        for i in 0..36 {
            if remaining == 0 {
                return 0;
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
                drops.push(ItemStack::new(&cursor.name, leftover, cursor.meta));
            }
        }
        if let Some(created) = self.created_item.take() {
            // creative-create staged but never placed (menu closed
            // mid-pick): deliver it instead of deleting it
            let leftover = self.add_prefer_selected(&created);
            if leftover > 0 {
                drops.push(ItemStack::new(&created.name, leftover, created.meta));
            }
        }
        for i in 0..4 {
            if let Some(stack) = self.crafting[i].take() {
                let leftover = self.add_to_inventory(&stack);
                if leftover > 0 {
                    drops.push(ItemStack::new(&stack.name, leftover, stack.meta));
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
    pub fn protection_epf_total(&self, kind: &str) -> i32 {
        self.armor.iter().flatten()
            .map(|s| gameplay::protection_epf(&self.enchantments_of(s), kind))
            .sum::<i32>().min(20)
    }

    /// Vanilla damage after armor+toughness+EPF+resistance.
    pub fn damage_after_armor(&self, amount: f64, kind: &str, resistance: i32) -> f64 {
        gameplay::damage_after_armor(
            amount,
            self.armor_points(),
            self.armor_toughness_total(),
            self.protection_epf_total(kind),
            resistance,
        )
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
        if self.gamemode != 1 {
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
        for (window_id, stacks) in [
            (0u64, &mut self.inventory),
            (120, &mut self.armor),
            (119, &mut self.offhand),
        ] {
            for stack in stacks.iter_mut().flatten() {
                stack.stack_id = new_stack_id();
            }
            packets.push(packets::inventory_content_packet(
                window_id,
                &vec![None; stacks.len()],
                0,
            ));
            packets.push(packets::inventory_content_packet(window_id, stacks, 0));
        }
        if let Some(cursor) = &mut self.cursor {
            cursor.stack_id = new_stack_id();
        }
        for stack in self.crafting.iter_mut().flatten() {
            stack.stack_id = new_stack_id();
        }
        packets.push(packets::inventory_slot_packet(
            WINDOW_ID_UI,
            0,
            self.cursor.as_ref(),
            0,
        ));
        for i in 0..4 {
            packets.push(packets::inventory_slot_packet(
                WINDOW_ID_UI,
                28 + i as u64,
                self.crafting[i].as_ref(),
                0,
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
