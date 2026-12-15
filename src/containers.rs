//! Block entities / containers: chest (single+double), barrel, ender
//! chest (per-player), shulker box, furnace/blast furnace/smoker with
//! real smelting, brewing stand, hopper, dispenser/dropper, enchanting,
//! anvil, grindstone, stonecutter, cartography, loom, smithing, beacon,
//! lectern, jukebox, sign, bed, banner, decorated pot, chiseled
//! bookshelf, crafter and campfire cooking slots.
//!
//! Standalone module (parallel worker): std-only, unit-testable with
//! `rustc --test`. The integrator wires it into `server.rs` — exact
//! hooks (open/interact, tick, break, chunk NBT, persistence) are in
//! PARALLEL_NOTES.md. Cooking lookup is injected as a closure so this
//! module does not hard-depend on `crafting` (pass
//! `crafting::cook_result` + `crafting::fuel_ticks`).

use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stack {
    pub name: String,
    pub count: i32,
    pub meta: u32,
}
impl Stack {
    pub fn new(name: &str, count: i32) -> Self {
        Self { name: name.to_string(), count, meta: 0 }
    }
    pub fn is_empty(&self) -> bool {
        self.count <= 0 || self.name.is_empty() || self.name == "minecraft:air"
    }
    pub fn same_item(&self, other: &Stack) -> bool {
        self.name == other.name && self.meta == other.meta
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BlockPos {
    pub dimension: i32,
    pub x: i32,
    pub y: i32,
    pub z: i32,
}
impl BlockPos {
    pub fn new(dimension: i32, x: i32, y: i32, z: i32) -> Self {
        Self { dimension, x, y, z }
    }
    pub fn offset(&self, dx: i32, dy: i32, dz: i32) -> Self {
        Self { x: self.x + dx, y: self.y + dy, z: self.z + dz, ..*self }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContainerKind {
    Chest, TrappedChest, Barrel, EnderChest, ShulkerBox,
    Furnace, BlastFurnace, Smoker, BrewingStand, Hopper,
    Dispenser, Dropper, EnchantingTable, Anvil, Grindstone,
    Stonecutter, CartographyTable, Loom, SmithingTable, Beacon,
    Lectern, Jukebox, Sign, Bed, Banner, DecoratedPot,
    ChiseledBookshelf, Crafter, Campfire, CraftingTable,
    ChestMinecart, HopperMinecart, ChestBoat,
}

impl ContainerKind {
    pub fn from_block(block: &str) -> Option<Self> {
        let n = block.rsplit(':').next().unwrap_or(block);
        Some(match n {
            "chest" => Self::Chest,
            "trapped_chest" => Self::TrappedChest,
            "barrel" => Self::Barrel,
            "ender_chest" => Self::EnderChest,
            "furnace" | "lit_furnace" => Self::Furnace,
            "blast_furnace" | "lit_blast_furnace" => Self::BlastFurnace,
            "smoker" | "lit_smoker" => Self::Smoker,
            "brewing_stand" => Self::BrewingStand,
            "hopper" => Self::Hopper,
            "dispenser" => Self::Dispenser,
            "dropper" => Self::Dropper,
            "enchanting_table" => Self::EnchantingTable,
            "anvil" | "chipped_anvil" | "damaged_anvil" => Self::Anvil,
            "grindstone" => Self::Grindstone,
            "stonecutter" | "stonecutter_block" => Self::Stonecutter,
            "cartography_table" => Self::CartographyTable,
            "loom" => Self::Loom,
            "smithing_table" => Self::SmithingTable,
            "beacon" => Self::Beacon,
            "lectern" => Self::Lectern,
            "jukebox" => Self::Jukebox,
            "decorated_pot" => Self::DecoratedPot,
            "chiseled_bookshelf" => Self::ChiseledBookshelf,
            "crafter" => Self::Crafter,
            "campfire" | "soul_campfire" => Self::Campfire,
            "crafting_table" => Self::CraftingTable,
            _ if n.ends_with("shulker_box") => Self::ShulkerBox,
            _ if n.ends_with("_sign") => Self::Sign,
            _ if n == "bed" => Self::Bed,
            _ if n.ends_with("banner") => Self::Banner,
            _ => return None,
        })
    }
    pub fn slot_count(&self) -> usize {
        match self {
            Self::Chest | Self::TrappedChest | Self::Barrel | Self::EnderChest
            | Self::ShulkerBox | Self::ChestMinecart | Self::ChestBoat => 27,
            Self::Dispenser | Self::Dropper | Self::Crafter => 9,
            Self::Hopper | Self::HopperMinecart => 5,
            Self::Furnace | Self::BlastFurnace | Self::Smoker => 3, // in, fuel, out
            Self::BrewingStand => 5, // 3 bottles, ingredient, fuel
            Self::EnchantingTable => 2,
            Self::Anvil | Self::Grindstone | Self::CartographyTable
            | Self::SmithingTable => 3,
            Self::Stonecutter => 2,
            Self::Loom => 4,
            Self::Beacon | Self::Lectern | Self::Jukebox | Self::DecoratedPot => 1,
            Self::ChiseledBookshelf => 6,
            Self::Campfire => 4,
            Self::CraftingTable => 9,
            Self::Sign | Self::Bed | Self::Banner => 0,
        }
    }
    /// Bedrock ContainerOpen window type, verified against
    /// gophertunnel protocol/container.go ContainerType*
    /// (inventory=-1, container=0, workbench=1, furnace=2,
    /// enchantment=3, brewing=4, anvil=5, dispenser=6,
    /// dropper=7, hopper=8, cart_chest=10, cart_hopper=11,
    /// beacon=13, jukebox=17, loom=24, lectern=25,
    /// grindstone=26, blast_furnace=27, smoker=28,
    /// stonecutter=29, cartography=30, smithing=33,
    /// chest_boat=34, decorated_pot=35, crafter=36).
    /// Chest/trapped/ender/barrel/shulker all use type 0;
    /// the client picks the screen from the block entity +
    /// dynamic StorageItem, and a double chest is type 0 with
    /// a 54-slot dynamic content packet.
    pub fn window_type(&self) -> i32 {
        match self {
            Self::Chest | Self::TrappedChest | Self::Barrel | Self::EnderChest
            | Self::ShulkerBox => 0,
            Self::CraftingTable => 1,
            Self::Furnace => 2,
            Self::EnchantingTable => 3,
            Self::BrewingStand => 4,
            Self::Anvil => 5,
            Self::Dispenser => 6,
            Self::Dropper => 7,
            Self::Hopper => 8,
            Self::ChestMinecart => 10,
            Self::HopperMinecart => 11,
            Self::Beacon => 13,
            Self::Jukebox => 17,
            Self::Loom => 24,
            Self::Lectern => 25,
            Self::Grindstone => 26,
            Self::BlastFurnace => 27,
            Self::Smoker => 28,
            Self::Stonecutter => 29,
            Self::CartographyTable => 30,
            Self::SmithingTable => 33,
            Self::ChestBoat => 34,
            Self::DecoratedPot => 35,
            Self::Crafter => 36,
            _ => 0,
        }
    }
    pub fn is_furnace(&self) -> bool {
        matches!(self, Self::Furnace | Self::BlastFurnace | Self::Smoker)
    }
    /// Slot that only accepts output (furnace result etc.).
    pub fn output_slot(&self) -> Option<usize> {
        if self.is_furnace() { Some(2) } else { None }
    }
    /// Bedrock block-entity `id` string for BlockActorData / chunk
    /// BE tail NBT, or None for stations that have no block entity
    /// in vanilla Bedrock (anvil, grindstone, stonecutter, smithing,
    /// cartography, loom, crafting table — their ContainerOpen works
    /// without BE data; every Some(..) kind is silently ignored by
    /// the client until its BE exists client-side). Trapped chest
    /// shares the plain `Chest` tile id; the block distinguishes it.
    pub fn block_entity_id(&self) -> Option<&'static str> {
        Some(match self {
            Self::Chest | Self::TrappedChest => "Chest",
            Self::Barrel => "Barrel",
            Self::EnderChest => "EnderChest",
            Self::ShulkerBox => "ShulkerBox",
            Self::Furnace => "Furnace",
            Self::BlastFurnace => "BlastFurnace",
            Self::Smoker => "Smoker",
            Self::BrewingStand => "BrewingStand",
            Self::Hopper => "Hopper",
            Self::Dispenser => "Dispenser",
            Self::Dropper => "Dropper",
            Self::EnchantingTable => "EnchantingTable",
            Self::Beacon => "Beacon",
            Self::Lectern => "Lectern",
            Self::Jukebox => "Jukebox",
            Self::Sign => "Sign",
            Self::Bed => "Bed",
            Self::Banner => "Banner",
            Self::DecoratedPot => "DecoratedPot",
            Self::ChiseledBookshelf => "ChiseledBookshelf",
            Self::Crafter => "Crafter",
            Self::Campfire => "Campfire",
            Self::Anvil | Self::Grindstone | Self::Stonecutter
            | Self::CartographyTable | Self::Loom | Self::SmithingTable
            | Self::CraftingTable | Self::ChestMinecart
            | Self::HopperMinecart | Self::ChestBoat => return None,
        })
    }
    pub fn is_block_entity(&self) -> bool {
        self.block_entity_id().is_some()
    }
    /// Item name for the InventoryContent/Slot `StorageItem` of a
    /// dynamic container (gophertunnel: identifies the dynamic
    /// container item type; only the type is used client-side).
    /// None = not dynamic, send an empty storage item.
    pub fn storage_item_name(&self) -> Option<&'static str> {
        Some(match self {
            Self::Chest => "minecraft:chest",
            Self::TrappedChest => "minecraft:trapped_chest",
            Self::EnderChest => "minecraft:ender_chest",
            Self::Hopper => "minecraft:hopper",
            Self::Dispenser => "minecraft:dispenser",
            Self::Dropper => "minecraft:dropper",
            Self::Lectern => "minecraft:lectern",
            Self::Jukebox => "minecraft:jukebox",
            Self::DecoratedPot => "minecraft:decorated_pot",
            Self::ChiseledBookshelf => "minecraft:chiseled_bookshelf",
            _ => return None,
        })
    }
    /// InventoryContent model: (FullContainerName id, first slot,
    /// slot count) per named sub-container. Bedrock expects one
    /// content update per sub-container — a single packet naming
    /// e.g. all 3 furnace slots `furnace_ingredient` renders the
    /// fuel/result slots wrong/empty. Ids per gophertunnel
    /// protocol/container.go (Container* constants). Slot order
    /// matches `BlockEntity::slots` and server::container_slot_index.
    pub fn sub_containers(&self) -> &'static [(u8, usize, usize)] {
        use ContainerKind::*;
        match self {
            Furnace => &[(25, 0, 1), (24, 1, 1), (26, 2, 1)],
            BlastFurnace => &[(45, 0, 1), (24, 1, 1), (26, 2, 1)],
            Smoker => &[(46, 0, 1), (24, 1, 1), (26, 2, 1)],
            // bottles 0-2 = brewing_result, ingredient, fuel
            BrewingStand => &[(10, 0, 3), (9, 3, 1), (11, 4, 1)],
            EnchantingTable => &[(22, 0, 1), (23, 1, 1)],
            Anvil => &[(0, 0, 1), (1, 1, 1)],
            SmithingTable => &[(61, 0, 1), (3, 1, 1), (4, 2, 1)],
            Grindstone => &[(50, 0, 1), (51, 1, 1)],
            Stonecutter => &[(53, 0, 1)],
            CartographyTable => &[(55, 0, 1), (56, 1, 1)],
            Loom => &[(41, 0, 1), (42, 1, 1), (43, 2, 1)],
            Beacon => &[(8, 0, 1)],
            CraftingTable => &[(13, 0, 9)],
            Crafter => &[(62, 0, 9)],
            Barrel => &[(58, 0, 27)],
            ShulkerBox => &[(30, 0, 27)],
            // Dynamic containers (id 63 + position dynamic id):
            Chest | TrappedChest | EnderChest => &[(63, 0, 27)],
            Hopper => &[(63, 0, 5)],
            Dispenser | Dropper => &[(63, 0, 9)],
            Lectern | Jukebox | DecoratedPot => &[(63, 0, 1)],
            ChiseledBookshelf => &[(63, 0, 6)],
            Campfire => &[(63, 0, 4)],
            ChestMinecart | ChestBoat => &[(63, 0, 27)],
            HopperMinecart => &[(63, 0, 5)],
            Sign | Bed | Banner => &[],
        }
    }
    /// Primary FullContainerName id (first sub-container), for
    /// callers that still send a single content packet.
    pub fn primary_container_id(&self) -> u8 {
        self.sub_containers().first().map(|s| s.0).unwrap_or(63)
    }
    pub fn is_dynamic_container(&self) -> bool {
        self.primary_container_id() == 63
    }
}

#[derive(Clone, Debug)]
pub struct BlockEntity {
    pub kind: ContainerKind,
    pub pos: BlockPos,
    pub slots: Vec<Option<Stack>>,
    pub custom_name: Option<String>,
    pub lock: Option<String>,
    pub loot_table: Option<String>,
    pub loot_seed: i64,
    pub viewers: u32,
    pub dirty: bool,
    // furnace
    pub burn_ticks_left: u32,
    pub burn_ticks_total: u32,
    pub cook_progress: u32,
    pub cook_total: u32,
    pub xp_stored: f32,
    // brewing
    pub brew_ticks_left: u32,
    // hopper
    pub transfer_cooldown: u32,
    pub facing: (i32, i32, i32),
    // sign / banner / bed / lectern / jukebox
    pub sign_lines: [String; 4],
    pub sign_back_lines: [String; 4],
    pub color: u8,
    pub page: u32,
    // double chest partner (other half position)
    pub paired_with: Option<BlockPos>,
    // enchanting
    pub enchant_seed: i64,
    // beacon
    pub beacon_primary: i32,
    pub beacon_secondary: i32,
    pub beacon_levels: u8,
    /// Brews left from the current blaze powder (vanilla: 20 per
    /// powder). 0 = no powder loaded; the next completed brew
    /// consumes one powder from slot 4 and refills to 19.
    pub brew_fuel: u8,
    /// Crafter disabled-slot bitmask (bit i = slot i disabled).
    pub disabled_slots: u16,
    /// Banner patterns (pattern id, dye colour) for BE NBT.
    pub patterns: Vec<(String, u32)>,
    /// Loot table already rolled into this container (fill once).
    pub loot_filled: bool,
    /// Furnace input item currently cooking; swapping it mid-cook
    /// resets cook progress (vanilla), tracked in tick_furnace.
    pub cook_input: Option<String>,
    /// Bedrock BE `isMovable` flag (piston movability).
    pub is_movable: bool,
    /// 0.7.2: ingredient the current brew started with; swapping
    /// it mid-brew resets the 400-tick timer (vanilla).
    pub brew_ingredient: Option<String>,
    /// 0.7.2: per-slot campfire cooking timers (vanilla: each of
    /// the 4 slots cooks on its own 600-tick clock; the old shared
    /// `cook_progress` finished late-added food early).
    pub campfire_timers: [u32; 4],
    /// 0.7.2: chiseled-bookshelf last-interacted slot (comparator
    /// output = slot + 1, 0 when never touched).
    pub last_interacted_slot: Option<usize>,
    /// 072-wave2-A: lectern book page count (0 = unknown). Needed
    /// for the Bedrock spread-based comparator signal (W95).
    pub book_pages: u32,
}

impl BlockEntity {
    pub fn new(kind: ContainerKind, pos: BlockPos) -> Self {
        Self {
            kind, pos,
            slots: vec![None; kind.slot_count()],
            custom_name: None, lock: None, loot_table: None, loot_seed: 0,
            viewers: 0, dirty: true,
            burn_ticks_left: 0, burn_ticks_total: 0,
            cook_progress: 0, cook_total: 200, xp_stored: 0.0,
            brew_ticks_left: 0, transfer_cooldown: 0, facing: (0, -1, 0),
            sign_lines: Default::default(), sign_back_lines: Default::default(),
            color: 0, page: 0, paired_with: None, enchant_seed: 0,
            beacon_primary: 0, beacon_secondary: 0, beacon_levels: 0,
            brew_fuel: 0, disabled_slots: 0, patterns: Vec::new(),
            loot_filled: false, cook_input: None, is_movable: true,
            brew_ingredient: None, campfire_timers: [0; 4],
            last_interacted_slot: None, book_pages: 0,
        }
    }
    pub fn is_lit(&self) -> bool {
        self.kind.is_furnace() && self.burn_ticks_left > 0
    }
    /// Comparator signal strength 0-15 (vanilla container fullness).
    pub fn comparator_output(&self, max_stack: &dyn Fn(&str) -> i32) -> u8 {
        match self.kind {
            // Crafter: filled + disabled slots, 0-9 scaled to 0-15
            // is not vanilla (vanilla outputs the raw count 0-9).
            ContainerKind::Crafter => {
                let filled = self.slots.iter().flatten()
                    .filter(|s| !s.is_empty()).count();
                let disabled = self.disabled_slots.count_ones() as usize;
                return (filled + disabled).min(15) as u8;
            }
            ContainerKind::Jukebox => {
                // Vanilla: signal depends on the disc (1..=15).
                return self.slots.first().and_then(|s| s.as_ref())
                    .filter(|s| !s.is_empty())
                    .map(|s| jukebox_disc_signal(&s.name))
                    .unwrap_or(0);
            }
            ContainerKind::ChiseledBookshelf => {
                return self.last_interacted_slot
                    .map(|i| (i.min(5) + 1) as u8).unwrap_or(0);
            }
            // Stations with no comparator-readable inventory:
            // a comparator beside an anvil/loom/beacon/... reads 0,
            // not the input-slot fullness.
            ContainerKind::Anvil | ContainerKind::Grindstone
            | ContainerKind::Stonecutter
            | ContainerKind::CartographyTable | ContainerKind::Loom
            | ContainerKind::SmithingTable
            | ContainerKind::EnchantingTable | ContainerKind::Beacon
            | ContainerKind::CraftingTable | ContainerKind::Sign
            | ContainerKind::Bed | ContainerKind::Banner => return 0,
            ContainerKind::Lectern => {
                // Bedrock spread formula (W95); book_pages=0
                // (unknown) falls back to a 15-spread book.
                return if self.slots.first().and_then(|s| s.as_ref())
                    .map_or(false, |s| !s.is_empty()) {
                    lectern_comparator(self.page, self.book_pages)
                } else { 0 };
            }
            _ => {}
        }
        if self.slots.is_empty() { return 0; }
        let mut filled = 0f32;
        let mut occupied = 0usize;
        for s in self.slots.iter().flatten() {
            if s.is_empty() { continue; }
            occupied += 1;
            filled += s.count as f32 / max_stack(&s.name).max(1) as f32;
        }
        if occupied == 0 { return 0; }
        let avg = filled / self.slots.len() as f32;
        (1.0 + avg * 14.0).floor().min(15.0) as u8
    }
    /// Insert into first matching/empty slot. Returns leftover.
    pub fn add_item(&mut self, mut stack: Stack, max_stack: &dyn Fn(&str) -> i32) -> Option<Stack> {
        if stack.is_empty() { return None; }
        let cap = max_stack(&stack.name).max(1);
        // 0.7.2: automation insertion obeys slot rules (no
        // shulker-in-shulker, nothing into a furnace result slot,
        // beacon payment only, crafter disabled slots stay empty).
        let allowed: Vec<bool> = (0..self.slots.len())
            .map(|i| self.can_place(i, &stack.name)).collect();
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if stack.count <= 0 { break; }
            if !allowed[i] { continue; }
            if let Some(existing) = slot {
                if existing.same_item(&stack) && existing.count < cap {
                    let moved = (cap - existing.count).min(stack.count);
                    existing.count += moved;
                    stack.count -= moved;
                    self.dirty = true;
                }
            }
        }
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if stack.count <= 0 { break; }
            if allowed[i] && slot.is_none() {
                let moved = cap.min(stack.count);
                *slot = Some(Stack { count: moved, ..stack.clone() });
                stack.count -= moved;
                self.dirty = true;
            }
        }
        if stack.count > 0 { Some(stack) } else { None }
    }
    pub fn take_slot(&mut self, index: usize, count: i32) -> Option<Stack> {
        let slot = self.slots.get_mut(index)?;
        let s = slot.as_mut()?;
        let taken = count.min(s.count);
        let out = Stack { count: taken, ..s.clone() };
        s.count -= taken;
        if s.count <= 0 { *slot = None; }
        self.dirty = true;
        Some(out)
    }
    /// Dispenser/dropper fire: pick a random non-empty slot (seeded
    /// by caller tick/rng), remove one item, classify the action.
    /// Dropper always DropItem. Bucket/flint/shears remainders stay
    /// in the dispenser in vanilla; caller re-inserts via add_item
    /// when the action consumes differently (see PARALLEL_NOTES).
    pub fn dispense_one(&mut self, seed: u64)
        -> Option<(Stack, crate::inventory::items::DispenserAction)>
    {
        if !matches!(self.kind,
            ContainerKind::Dispenser | ContainerKind::Dropper) {
            return None;
        }
        let filled: Vec<usize> = self.slots.iter().enumerate()
            .filter(|(_, s)| s.as_ref().map_or(false, |s| !s.is_empty()))
            .map(|(i, _)| i).collect();
        if filled.is_empty() { return None; }
        let idx = filled[(seed % filled.len() as u64) as usize];
        let stack = self.take_slot(idx, 1)?;
        let action = if self.kind == ContainerKind::Dropper {
            crate::inventory::items::DispenserAction::DropItem
        } else {
            crate::inventory::items::dispenser_action(&stack.name)
        };
        Some((stack, action))
    }
    pub fn contents(&self) -> Vec<Stack> {
        self.slots.iter().flatten().filter(|s| !s.is_empty()).cloned().collect()
    }
    pub fn is_empty(&self) -> bool {
        self.slots.iter().flatten().all(|s| s.is_empty())
    }
}

// ---------------------------------------------------------------------------
// Slot validation (0.7.0): which items may be *placed* into a slot.
// Taking from any slot is always allowed; output/preview slots reject
// placement. Name-based vanilla rules; furnace fuel via
// crafting::fuel_ticks (crafting is std-only, no cycle).
// ---------------------------------------------------------------------------

fn short(item: &str) -> &str {
    item.rsplit(':').next().unwrap_or(item)
}
pub fn is_shulker_box_item(item: &str) -> bool {
    short(item).ends_with("shulker_box")
}
/// Comparator signal of a music disc in a jukebox (vanilla table).
pub fn jukebox_disc_signal(item: &str) -> u8 {
    match short(item) {
        "music_disc_13" => 1,
        "music_disc_cat" => 2,
        "music_disc_blocks" => 3,
        "music_disc_chirp" => 4,
        "music_disc_far" => 5,
        "music_disc_mall" => 6,
        "music_disc_mellohi" => 7,
        "music_disc_stal" => 8,
        "music_disc_strad" => 9,
        "music_disc_ward" => 10,
        "music_disc_11" => 11,
        "music_disc_wait" | "music_disc_creator" => 12,
        "music_disc_pigstep" | "music_disc_precipice" => 13,
        "music_disc_otherside" | "music_disc_relic" => 14,
        "music_disc_5" => 15,
        "music_disc_creator_music_box" => 11,
        _ => 0,
    }
}
pub fn is_banner_item(item: &str) -> bool {
    short(item) == "banner" || short(item).ends_with("_banner")
}
pub fn is_dye_item(item: &str) -> bool {
    let n = short(item);
    n.ends_with("_dye") || matches!(n,
        "bone_meal" | "ink_sac" | "cocoa_beans" | "lapis_lazuli")
}
pub fn is_potion_item(item: &str) -> bool {
    matches!(short(item),
        "potion" | "splash_potion" | "lingering_potion" | "glass_bottle")
}
pub fn is_beacon_payment(item: &str) -> bool {
    matches!(short(item), "iron_ingot" | "gold_ingot" | "diamond"
        | "emerald" | "netherite_ingot")
}
pub fn is_brewing_ingredient(item: &str) -> bool {
    matches!(short(item),
        "nether_wart" | "redstone" | "glowstone_dust"
        | "fermented_spider_eye" | "gunpowder" | "dragon_breath"
        | "sugar" | "rabbit_foot" | "blaze_powder"
        | "glistering_melon_slice" | "spider_eye" | "ghast_tear"
        | "magma_cream" | "pufferfish" | "golden_carrot"
        | "turtle_helmet" | "phantom_membrane" | "breeze_rod"
        | "cobweb" | "slime_block" | "stone")
}

/// May `item` be placed into `slot` of a `kind` container?
/// (Entity-level rules like crafter disabled slots live in
/// `BlockEntity::can_place`.) Out-of-range slots reject.
pub fn slot_accepts(kind: ContainerKind, slot: usize, item: &str) -> bool {
    use ContainerKind::*;
    if slot >= kind.slot_count() || item.is_empty()
        || short(item) == "air" {
        return false;
    }
    match kind {
        Furnace | BlastFurnace | Smoker => match slot {
            0 => true, // ingredient: vanilla accepts anything
            1 => crate::crafting::fuel_ticks(item) > 0
                || short(item) == "bucket",
            _ => false, // result slot is output-only
        },
        BrewingStand => match slot {
            0..=2 => is_potion_item(item),
            3 => is_brewing_ingredient(item),
            _ => short(item) == "blaze_powder", // fuel
        },
        EnchantingTable => match slot {
            0 => short(item) != "lapis_lazuli",
            _ => short(item) == "lapis_lazuli",
        },
        Beacon => is_beacon_payment(item),
        ShulkerBox => !is_shulker_box_item(item),
        Loom => match slot {
            0 => is_banner_item(item),
            1 => is_dye_item(item),
            _ => short(item).ends_with("banner_pattern"),
        },
        CartographyTable => match slot {
            0 => matches!(short(item), "map" | "empty_map"
                | "filled_map"),
            _ => matches!(short(item),
                "paper" | "empty_map" | "glass_pane"),
        },
        SmithingTable => match slot {
            0 => short(item).ends_with("smithing_template"),
            _ => true,
        },
        Lectern => matches!(short(item),
            "written_book" | "writable_book" | "book"),
        Jukebox => short(item).starts_with("music_disc"),
        ChiseledBookshelf => matches!(short(item),
            "book" | "written_book" | "writable_book"
            | "enchanted_book" | "knowledge_book"),
        Campfire => crate::crafting::cook_result(
            crate::crafting::RecipeKind::Campfire, item).is_some(),
        // Storage / grid / free-form stations accept anything.
        _ => true,
    }
}

impl BlockEntity {
    /// Entity-level placement check (kind rules + crafter disabled).
    pub fn can_place(&self, slot: usize, item: &str) -> bool {
        if self.kind == ContainerKind::Crafter
            && self.disabled_slots & (1u16 << slot.min(15)) != 0 {
            return false;
        }
        slot_accepts(self.kind, slot, item)
    }
    pub fn is_slot_disabled(&self, slot: usize) -> bool {
        self.kind == ContainerKind::Crafter && slot < 9
            && self.disabled_slots & (1u16 << slot) != 0
    }
    /// Toggle a crafter slot; only empty slots can be disabled
    /// (vanilla). Returns the new disabled state, None if refused.
    pub fn toggle_crafter_slot(&mut self, slot: usize) -> Option<bool> {
        if self.kind != ContainerKind::Crafter || slot >= 9 {
            return None;
        }
        if self.is_slot_disabled(slot) {
            self.disabled_slots &= !(1u16 << slot);
            self.dirty = true;
            Some(false)
        } else if self.slots[slot].as_ref()
            .map_or(true, |s| s.is_empty()) {
            self.disabled_slots |= 1u16 << slot;
            self.dirty = true;
            Some(true)
        } else {
            None
        }
    }
    /// Chest lid should render open (any viewer), for BlockEvent
    /// type 1 / lid sound hooks in server.rs.
    pub fn lid_open(&self) -> bool {
        self.viewers > 0
    }
    /// Trapped-chest redstone output while open (viewers, max 15).
    pub fn trapped_redstone_output(&self) -> u8 {
        if self.kind == ContainerKind::TrappedChest {
            self.viewers.min(15) as u8
        } else {
            0
        }
    }
    /// Drain stored furnace XP (vanilla pays on taking the result,
    /// not only on break). Call when the result slot is taken from.
    pub fn take_result_xp(&mut self) -> f32 {
        let xp = self.xp_stored;
        self.xp_stored = 0.0;
        xp
    }
    /// Insert into the given slot indices only (hopper sidedness).
    /// Returns leftover.
    pub fn add_item_to_slots(&mut self, mut stack: Stack,
                             slots: &[usize],
                             max_stack: &dyn Fn(&str) -> i32)
        -> Option<Stack>
    {
        if stack.is_empty() { return None; }
        let cap = max_stack(&stack.name).max(1);
        for &i in slots {
            if stack.count <= 0 { break; }
            if !self.can_place(i, &stack.name) { continue; }
            if let Some(Some(existing)) = self.slots.get_mut(i) {
                if existing.same_item(&stack) && existing.count < cap {
                    let moved = (cap - existing.count).min(stack.count);
                    existing.count += moved;
                    stack.count -= moved;
                    self.dirty = true;
                }
            }
        }
        for &i in slots {
            if stack.count <= 0 { break; }
            if !self.can_place(i, &stack.name) { continue; }
            if let Some(cell @ None) = self.slots.get_mut(i) {
                let moved = cap.min(stack.count);
                *cell = Some(Stack { count: moved, ..stack.clone() });
                stack.count -= moved;
                self.dirty = true;
            }
        }
        if stack.count > 0 { Some(stack) } else { None }
    }
}

/// Slots a hopper below may pull from (vanilla sidedness: furnace
/// result only, brewing bottles only, everything else all slots).
pub fn hopper_pull_slots(kind: ContainerKind) -> Vec<usize> {
    use ContainerKind::*;
    match kind {
        Furnace | BlastFurnace | Smoker => vec![2],
        BrewingStand => vec![0, 1, 2],
        EnchantingTable | Anvil | Grindstone | Stonecutter
        | CartographyTable | Loom | SmithingTable | Beacon
        | CraftingTable | Sign | Bed | Banner
        // Hoppers cannot extract from a chiseled bookshelf or
        // pull raw food off a campfire (cooked food pops off).
        | ChiseledBookshelf | Campfire => Vec::new(),
        _ => (0..kind.slot_count()).collect(),
    }
}
/// Slots a hopper may push `item` into, in preference order
/// (furnace fuel -> fuel slot, else ingredient; brewing powder ->
/// fuel, ingredient -> ingredient slot, bottles -> bottle slots).
/// Empty = hopper cannot insert (stations, output-only, ...).
pub fn hopper_push_slots(kind: ContainerKind, item: &str) -> Vec<usize> {
    use ContainerKind::*;
    match kind {
        Furnace | BlastFurnace | Smoker => {
            if crate::crafting::fuel_ticks(item) > 0 {
                vec![1]
            } else {
                vec![0]
            }
        }
        BrewingStand => {
            if short(item) == "blaze_powder" {
                vec![4]
            } else if is_potion_item(item) {
                vec![0, 1, 2]
            } else if is_brewing_ingredient(item) {
                vec![3]
            } else {
                Vec::new()
            }
        }
        // Hopper above a jukebox/lectern/pot inserts into it;
        // chiseled bookshelf and campfire take no hopper input.
        Jukebox | Lectern | DecoratedPot => vec![0],
        EnchantingTable | Anvil | Grindstone | Stonecutter
        | CartographyTable | Loom | SmithingTable | Beacon
        | CraftingTable | Sign | Bed | Banner
        | ChiseledBookshelf | Campfire => Vec::new(),
        ShulkerBox if is_shulker_box_item(item) => Vec::new(),
        Crafter => (0..9).collect(),
        _ => (0..kind.slot_count()).collect(),
    }
}

/// Crafter hopper/dropper insertion order (vanilla): empty
/// enabled slots first, then the enabled slot holding the fewest
/// items, so a hopper stream spreads across the grid instead of
/// filling slot 0. Disabled slots are excluded.
pub fn crafter_insert_order(entity: &BlockEntity) -> Vec<usize> {
    let mut order: Vec<usize> = (0..9)
        .filter(|&i| !entity.is_slot_disabled(i)).collect();
    order.sort_by_key(|&i| {
        let count = entity.slots.get(i)
            .and_then(|s| s.as_ref())
            .filter(|s| !s.is_empty())
            .map(|s| s.count).unwrap_or(0);
        (count > 0, count, i)
    });
    order
}

// ---------------------------------------------------------------------------
// Shulker contents preservation: encode/decode for item side-data and
// persistence. Format: `slot:name:count:meta` entries joined by `;`
// (names contain `:` but never `;`). Empty contents encode as "".
// ---------------------------------------------------------------------------

pub fn encode_shulker_contents(slots: &[Option<Stack>]) -> String {
    slots.iter().enumerate()
        .filter_map(|(i, s)| s.as_ref().filter(|s| !s.is_empty())
            .map(|s| format!("{}:{}:{}:{}", i, s.name, s.count, s.meta)))
        .collect::<Vec<_>>().join(";")
}
pub fn decode_shulker_contents(text: &str) -> Vec<Option<Stack>> {
    let mut out: Vec<Option<Stack>> = vec![None; 27];
    for entry in text.split(';').filter(|e| !e.is_empty()) {
        // slot:name:count:meta — name itself contains one ':'.
        let mut parts = entry.rsplitn(3, ':');
        let (Some(meta), Some(count), Some(rest)) =
            (parts.next(), parts.next(), parts.next()) else { continue };
        let Some((slot, name)) = rest.split_once(':') else { continue };
        let (Ok(slot), Ok(count), Ok(meta)) = (
            slot.parse::<usize>(), count.parse::<i32>(),
            meta.parse::<u32>()) else { continue };
        if slot < 27 && count > 0 {
            out[slot] = Some(Stack {
                name: name.to_string(), count, meta });
        }
    }
    out
}
impl BlockEntity {
    /// The shulker item dropped when this box breaks, plus its
    /// encoded contents for the item's side-data. `item_name` is
    /// the placed block/item name (colour variant preserved).
    pub fn shulker_drop(&self, item_name: &str) -> (Stack, String) {
        (Stack::new(item_name, 1), encode_shulker_contents(&self.slots))
    }
    /// Restore contents from a placed shulker item's side-data.
    pub fn apply_shulker_contents(&mut self, encoded: &str) {
        if self.kind == ContainerKind::ShulkerBox {
            self.slots = decode_shulker_contents(encoded);
            self.dirty = true;
        }
    }
}

// ---------------------------------------------------------------------------
// Loot fill: deterministic seeded roll of a built-in table, scattered
// into random empty slots (vanilla loot spread). Table names align
// with commands::roll_loot; `chests/` etc. prefixes are stripped.
// ---------------------------------------------------------------------------

const LOOT_TABLES: &[(&str, &[(&str, i32, u32)])] = &[
    // (item, max count, weight)
    ("simple_dungeon", &[("minecraft:iron_ingot", 4, 10),
        ("minecraft:golden_apple", 1, 2), ("minecraft:bone", 6, 10),
        ("minecraft:string", 6, 10), ("minecraft:gunpowder", 4, 10),
        ("minecraft:wheat", 4, 10), ("minecraft:bucket", 1, 10),
        ("minecraft:name_tag", 1, 5), ("minecraft:saddle", 1, 5),
        ("minecraft:redstone", 4, 10), ("minecraft:coal", 4, 10),
        ("minecraft:bread", 2, 10)]),
    ("desert_pyramid", &[("minecraft:diamond", 2, 5),
        ("minecraft:gold_ingot", 7, 15), ("minecraft:emerald", 3, 10),
        ("minecraft:bone", 6, 25), ("minecraft:rotten_flesh", 6, 25),
        ("minecraft:tnt", 2, 10), ("minecraft:iron_ingot", 5, 15),
        ("minecraft:golden_apple", 1, 5),
        ("minecraft:enchanted_golden_apple", 1, 1)]),
    ("jungle_temple", &[("minecraft:emerald", 3, 10),
        ("minecraft:iron_ingot", 6, 10), ("minecraft:gold_ingot", 5, 10),
        ("minecraft:bamboo", 4, 10), ("minecraft:diamond", 2, 5),
        ("minecraft:bone", 6, 10), ("minecraft:rotten_flesh", 6, 10)]),
    ("shipwreck", &[("minecraft:iron_ingot", 5, 10),
        ("minecraft:gold_ingot", 4, 10), ("minecraft:emerald", 3, 10),
        ("minecraft:paper", 4, 10), ("minecraft:cooked_cod", 4, 10),
        ("minecraft:cooked_salmon", 4, 10), ("minecraft:map", 1, 5),
        ("minecraft:compass", 1, 5)]),
    ("village", &[("minecraft:bread", 4, 10), ("minecraft:apple", 3, 10),
        ("minecraft:iron_ingot", 2, 5), ("minecraft:emerald", 1, 5),
        ("minecraft:oak_sapling", 2, 10), ("minecraft:potato", 4, 10),
        ("minecraft:carrot", 4, 10), ("minecraft:wheat", 4, 10)]),
    ("stronghold", &[("minecraft:ender_pearl", 2, 10),
        ("minecraft:iron_ingot", 5, 10), ("minecraft:gold_ingot", 3, 10),
        ("minecraft:book", 3, 10), ("minecraft:redstone", 4, 10),
        ("minecraft:diamond", 2, 5), ("minecraft:bread", 3, 10)]),
    ("end_city", &[("minecraft:diamond", 4, 10),
        ("minecraft:iron_ingot", 8, 10), ("minecraft:gold_ingot", 7, 10),
        ("minecraft:emerald", 3, 10), ("minecraft:shulker_shell", 1, 5),
        ("minecraft:beetroot_seeds", 4, 10)]),
    ("ancient_city", &[("minecraft:echo_shard", 3, 10),
        ("minecraft:diamond_hoe", 1, 5),
        ("minecraft:enchanted_golden_apple", 1, 5),
        ("minecraft:sculk", 6, 10), ("minecraft:coal", 8, 10),
        ("minecraft:experience_bottle", 3, 10)]),
    ("mineshaft", &[("minecraft:iron_ingot", 5, 10),
        ("minecraft:gold_ingot", 3, 10), ("minecraft:coal", 6, 10),
        ("minecraft:torch", 8, 10), ("minecraft:rail", 8, 10),
        ("minecraft:lapis_lazuli", 4, 10), ("minecraft:diamond", 2, 5)]),
    ("nether_fortress", &[("minecraft:gold_ingot", 3, 15),
        ("minecraft:iron_ingot", 5, 10), ("minecraft:flint", 5, 10),
        ("minecraft:obsidian", 4, 10), ("minecraft:diamond", 3, 5),
        ("minecraft:saddle", 1, 10), ("minecraft:golden_horse_armor", 1, 5)]),
    ("bastion", &[("minecraft:gold_ingot", 6, 10),
        ("minecraft:iron_ingot", 6, 10), ("minecraft:obsidian", 4, 10),
        ("minecraft:crying_obsidian", 3, 10),
        ("minecraft:golden_carrot", 4, 10),
        ("minecraft:ancient_debris", 1, 5)]),
];

pub fn loot_table_names() -> Vec<&'static str> {
    LOOT_TABLES.iter().map(|(n, _)| *n).collect()
}
fn loot_key(table: &str) -> String {
    let mut key = table.rsplit(':').next().unwrap_or("")
        .to_lowercase();
    for prefix in ["chests/", "entities/", "gameplay/"] {
        if let Some(rest) = key.strip_prefix(prefix) {
            key = rest.to_string();
        }
    }
    // Vanilla ids that differ from the short table names.
    match key.as_str() {
        "village/village_plains_house" | "village/village_weaponsmith"
        | "village/village_toolsmith" | "village/village_armorer"
        | "village/village_butcher" | "village/village_cartographer"
        | "village/village_desert_house" | "village/village_savanna_house"
        | "village/village_snowy_house" | "village/village_taiga_house"
        | "village/village_temple" | "village/village_tannery"
        | "village/village_mason" | "village/village_fletcher"
        | "village/village_fisher" | "village/village_shepherd" =>
            "village".to_string(),
        "shipwreck_supply" | "shipwreck_treasure" | "shipwreck_map" =>
            "shipwreck".to_string(),
        "abandoned_mineshaft" => "mineshaft".to_string(),
        "nether_bridge" => "nether_fortress".to_string(),
        "bastion_treasure" | "bastion_other" | "bastion_bridge"
        | "bastion_hoglin_stable" => "bastion".to_string(),
        _ => key,
    }
}
struct LootRng(u64);
impl LootRng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.0.max(1);
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        if n == 0 { 0 } else { self.next() % n }
    }
}
/// Roll a loot table deterministically from `seed`. None = unknown
/// table. 3-6 stacks, weighted picks, count 1..=max.
pub fn roll_loot_table(table: &str, seed: i64) -> Option<Vec<Stack>> {
    let key = loot_key(table);
    let (_, entries) = LOOT_TABLES.iter().find(|(n, _)| *n == key)?;
    let mut rng = LootRng((seed as u64) ^ 0x9E37_79B9_7F4A_7C15);
    let total_weight: u32 = entries.iter().map(|e| e.2).sum();
    let rolls = 3 + rng.below(4) as usize;
    let mut out = Vec::new();
    for _ in 0..rolls {
        let mut pick = rng.below(total_weight as u64) as u32;
        let entry = entries.iter().find(|e| {
            if pick < e.2 { true } else { pick -= e.2; false }
        }).unwrap_or(&entries[0]);
        let count = 1 + rng.below(entry.1.max(1) as u64) as i32;
        out.push(Stack::new(entry.0, count));
    }
    Some(out)
}
impl BlockEntity {
    /// Fill from `loot_table`/`loot_seed` once, scattering stacks
    /// into random empty slots. Returns true if loot was placed.
    /// No-op when already filled, table unset/unknown, or the
    /// container already holds items (player-placed chest).
    pub fn fill_loot(&mut self) -> bool {
        if self.loot_filled || !self.is_empty() {
            return false;
        }
        let Some(table) = self.loot_table.clone() else {
            return false;
        };
        let Some(items) = roll_loot_table(&table, self.loot_seed)
        else {
            return false;
        };
        let mut rng = LootRng(
            (self.loot_seed as u64) ^ 0xD1B5_4A32_D192_ED03);
        for item in items {
            let empty: Vec<usize> = self.slots.iter().enumerate()
                .filter(|(_, s)| s.as_ref().map_or(true, |s| s.is_empty()))
                .map(|(i, _)| i).collect();
            if empty.is_empty() { break; }
            let idx = empty[rng.below(empty.len() as u64) as usize];
            self.slots[idx] = Some(item);
        }
        self.loot_filled = true;
        self.dirty = true;
        true
    }
}

// ---------------------------------------------------------------------------
// Auto-close helpers: an open window closes when the player walks
// away, changes dimension, or dies (server tick hook).
// ---------------------------------------------------------------------------

/// Vanilla container interaction reach (blocks, centre to feet).
pub const CONTAINER_MAX_DISTANCE: f64 = 8.0;
pub fn container_in_range(player: (f64, f64, f64), player_dim: i32,
                          pos: BlockPos, max_distance: f64) -> bool {
    if player_dim != pos.dimension {
        return false;
    }
    let dx = player.0 - (pos.x as f64 + 0.5);
    let dy = player.1 - (pos.y as f64 + 0.5);
    let dz = player.2 - (pos.z as f64 + 0.5);
    dx * dx + dy * dy + dz * dz <= max_distance * max_distance
}
pub fn should_auto_close(player: (f64, f64, f64), player_dim: i32,
                         alive: bool, pos: BlockPos) -> bool {
    !alive || !container_in_range(
        player, player_dim, pos, CONTAINER_MAX_DISTANCE)
}
/// Chest cannot open with a solid block (or a cat) on top.
pub fn chest_blocked(solid_above: bool, cat_on_top: bool) -> bool {
    solid_above || cat_on_top
}

/// Does the block directly above a chest block its lid?
/// Vanilla: only an opaque full cube (or a sitting cat) blocks
/// a chest. The registry `solid` flag is NOT that test — it is
/// also true for trapdoors, fence gates, carpets, beds, anvils,
/// hoppers, other chests/barrels, glass, leaves, slabs and
/// stairs, none of which block a chest in vanilla. The old
/// server check (solid && !slab && !stairs) therefore refused
/// stacked chests and chests under a trapdoor/carpet — one
/// more "chest didn't open" path. Name-based so this module
/// stays std-only; `above` is the full block name.
pub fn chest_blocked_by_above(above: &str) -> bool {
    let s = above.rsplit(':').next().unwrap_or(above);
    if matches!(s,
        "air" | "cave_air" | "void_air" | "water" | "flowing_water"
        | "lava" | "flowing_lava" | "fire" | "soul_fire"
        | "chest" | "trapped_chest" | "ender_chest"
        | "hopper" | "anvil" | "chipped_anvil" | "damaged_anvil"
        | "bed" | "glass" | "tinted_glass" | "ice" | "packed_ice"
        | "blue_ice" | "frosted_ice" | "slime_block"
        | "honey_block" | "scaffolding" | "cobweb" | "ladder"
        | "vine" | "glow_lichen" | "sculk_vein" | "rail"
        | "powered_rail" | "detector_rail" | "activator_rail"
        | "redstone_wire" | "snow" | "snow_layer"
        | "flower_pot" | "torch" | "soul_torch"
        | "redstone_torch" | "unlit_redstone_torch" | "lever"
        | "tripwire" | "tripwire_hook" | "string" | "chain"
        | "lantern" | "soul_lantern" | "end_rod" | "lightning_rod"
        | "pointed_dripstone" | "hanging_roots" | "spore_blossom"
        | "big_dripleaf" | "small_dripleaf" | "azalea"
        | "flowering_azalea" | "mangrove_roots"
        | "muddy_mangrove_roots"
        | "lectern" | "enchanting_table" | "brewing_stand"
        | "cauldron" | "composter" | "grindstone" | "stonecutter"
        | "stonecutter_block" | "bell" | "conduit" | "campfire"
        | "soul_campfire" | "candle" | "sea_pickle" | "turtle_egg"
        | "frogspawn" | "decorated_pot"
        | "sculk_sensor" | "calibrated_sculk_sensor"
        | "sculk_shrieker"
    ) {
        return false;
    }
    // Partial / non-opaque families by suffix.
    const NON_BLOCKING_SUFFIXES: &[&str] = &[
        "_slab", "_stairs", "_trapdoor", "_fence_gate", "_fence",
        "_wall", "_door", "_carpet", "_leaves", "_glass",
        "_glass_pane", "_sign", "_banner", "_button",
        "_pressure_plate", "_candle", "_bed",
        "_sapling", "_flower", "_grass", "_fern", "_bush",
        "_coral", "_coral_fan", "_coral_wall_fan", "_mushroom",
        "_fungus", "_roots", "_vines", "_vine", "_kelp",
        "_seagrass", "_bamboo", "_cane", "_crop", "_stem",
        "_wart", "_torch", "_lantern", "_chain", "_bars",
        "_grate", "_bulb", "_head", "_skull", "_egg",
        "_amethyst_bud", "_cluster", "_dripleaf", "_lily_pad",
        "_azalea", "_petals", "_blossom", "_sprouts",
    ];
    if s == "trapdoor" || s == "fence_gate"
        || NON_BLOCKING_SUFFIXES.iter().any(|suf| s.ends_with(suf))
    {
        return false;
    }
    true
}

/// Deterministic dynamic-container id for a block position
/// (FullContainerName id 63). Must be identical in the
/// InventoryContent/Slot packets and in every ItemStackResponse
/// that echoes the container, and stable across opens of the
/// same chest — hence a pure function of (dimension, x, y, z).
/// Never 0: a present-but-zero dynamic id is treated as absent
/// by the client (gophertunnel protocol/container.go).
pub fn dynamic_container_id(pos: BlockPos) -> u32 {
    let mut h: u32 = 0x9e37_79b9;
    for v in [pos.dimension, pos.x, pos.y, pos.z] {
        h = (h ^ v as u32).wrapping_mul(0x85eb_ca6b);
        h ^= h >> 13;
    }
    h.max(1)
}

// ---------------------------------------------------------------------------
// Beacon pyramid / effects data (vanilla): layers are full squares
// of mineral blocks under the beacon (3x3, 5x5, 7x7, 9x9).
// Effect ids are Bedrock mob-effect ids.
// ---------------------------------------------------------------------------

pub const EFFECT_SPEED: i32 = 1;
pub const EFFECT_HASTE: i32 = 3;
pub const EFFECT_RESISTANCE: i32 = 11;
pub const EFFECT_JUMP_BOOST: i32 = 8;
pub const EFFECT_STRENGTH: i32 = 5;
pub const EFFECT_REGENERATION: i32 = 10;
/// Primary effects selectable at each pyramid level (1..=4).
pub fn beacon_primary_effects(levels: u8) -> &'static [i32] {
    match levels {
        0 => &[],
        1 => &[EFFECT_SPEED, EFFECT_HASTE],
        2 => &[EFFECT_SPEED, EFFECT_HASTE,
               EFFECT_RESISTANCE, EFFECT_JUMP_BOOST],
        _ => &[EFFECT_SPEED, EFFECT_HASTE, EFFECT_RESISTANCE,
               EFFECT_JUMP_BOOST, EFFECT_STRENGTH],
    }
}
/// Secondary effect (level 4 only): regeneration, or the primary
/// effect amplified (secondary == primary means level II).
pub fn validate_beacon_selection(levels: u8, primary: i32,
                                 secondary: i32) -> bool {
    if levels == 0 || !beacon_primary_effects(levels).contains(&primary) {
        return false;
    }
    if secondary == 0 {
        return true;
    }
    levels >= 4 && (secondary == EFFECT_REGENERATION
        || secondary == primary)
}
/// Pyramid level from per-layer mineral-block counts, layer 1
/// (directly under the beacon, 3x3=9) first. A layer counts only
/// when complete and every layer above it is complete.
pub fn beacon_levels_for_pyramid(layer_blocks: &[usize]) -> u8 {
    let mut levels = 0u8;
    for (i, &count) in layer_blocks.iter().take(4).enumerate() {
        let side = 2 * i + 3;
        if count >= side * side {
            levels += 1;
        } else {
            break;
        }
    }
    levels
}
/// Beacon effect range in blocks (10 + 10 per level) and duration
/// in ticks ((9 + 2*levels) seconds), vanilla.
pub fn beacon_range(levels: u8) -> f64 {
    if levels == 0 { 0.0 } else { 10.0 + 10.0 * levels as f64 }
}
pub fn beacon_duration_ticks(levels: u8) -> u32 {
    if levels == 0 { 0 } else { (9 + 2 * levels as u32) * 20 }
}

impl BlockEntity {
    /// Crafter auto-craft: match the 3x3 grid (disabled slots
    /// count as empty) and, on success, consume one per occupied
    /// cell. Returns the output stack. Redstone trigger, sound
    /// and particles are the server hook.
    pub fn crafter_craft(&mut self) -> Option<Stack> {
        if self.kind != ContainerKind::Crafter {
            return None;
        }
        let grid: Vec<Option<crate::crafting::Stack>> = self.slots
            .iter().enumerate().map(|(i, s)| {
                if self.is_slot_disabled(i) {
                    None
                } else {
                    s.as_ref().filter(|s| !s.is_empty()).map(|s| {
                        crate::crafting::Stack {
                            name: s.name.clone(),
                            count: s.count,
                            meta: s.meta,
                        }
                    })
                }
            }).collect();
        let (recipe, output) = crate::crafting::match_grid(&grid)?;
        let mut grid = grid;
        let remainders = crate::crafting::consume_grid(&mut grid, recipe);
        for (i, cell) in grid.into_iter().enumerate() {
            if self.is_slot_disabled(i) {
                continue;
            }
            self.slots[i] = cell.map(|s| Stack {
                name: s.name, count: s.count, meta: s.meta });
        }
        // Container remainders (bucket/bottle) stay in the crafter
        // when a free enabled slot exists, else the caller drops
        // them with the output (returned via slots only here).
        for remainder in remainders {
            let stack = Stack {
                name: remainder.name,
                count: remainder.count,
                meta: remainder.meta,
            };
            let enabled: Vec<usize> = (0..9)
                .filter(|&i| !self.is_slot_disabled(i)).collect();
            let _ = self.add_item_to_slots(
                stack, &enabled, &|_| 64);
        }
        self.dirty = true;
        Some(Stack {
            name: output.name, count: output.count, meta: output.meta })
    }
    /// Chiseled bookshelf hand interaction: insert into the first
    /// empty slot, or remove from `slot` when hand is empty.
    /// Returns the stack handed back to the player, if any.
    pub fn bookshelf_interact(&mut self, slot: usize,
                              held: Option<Stack>)
        -> Option<Stack>
    {
        if self.kind != ContainerKind::ChiseledBookshelf || slot >= 6 {
            return held;
        }
        self.last_interacted_slot = Some(slot);
        match held {
            Some(stack) if slot_accepts(self.kind, slot, &stack.name)
                && self.slots[slot].as_ref()
                    .map_or(true, |s| s.is_empty()) => {
                let one = Stack { count: 1, ..stack.clone() };
                self.slots[slot] = Some(one);
                self.dirty = true;
                if stack.count > 1 {
                    Some(Stack { count: stack.count - 1, ..stack })
                } else {
                    None
                }
            }
            None => {
                let taken = self.slots[slot].take();
                if taken.is_some() {
                    self.dirty = true;
                }
                taken
            }
            other => other,
        }
    }
    /// Decorated pot hand insert: one stack type, up to 64.
    /// Returns leftover that did not fit.
    pub fn pot_insert(&mut self, stack: Stack) -> Option<Stack> {
        if self.kind != ContainerKind::DecoratedPot || stack.is_empty() {
            return Some(stack);
        }
        match &mut self.slots[0] {
            None => {
                let moved = stack.count.min(64);
                self.slots[0] = Some(Stack { count: moved, ..stack.clone() });
                self.dirty = true;
                if stack.count > moved {
                    Some(Stack { count: stack.count - moved, ..stack })
                } else {
                    None
                }
            }
            Some(existing) if existing.same_item(&stack) => {
                let moved = (64 - existing.count).min(stack.count);
                if moved <= 0 {
                    return Some(stack);
                }
                existing.count += moved;
                self.dirty = true;
                if stack.count > moved {
                    Some(Stack { count: stack.count - moved, ..stack })
                } else {
                    None
                }
            }
            Some(_) => Some(stack),
        }
    }
    /// Lectern page turn, clamped to the book's page count when
    /// known (0 = unknown, only the lower bound applies).
    pub fn lectern_turn_page(&mut self, delta: i32,
                             total_pages: u32) -> u32 {
        if self.kind == ContainerKind::Lectern {
            let next = self.page as i64 + delta as i64;
            let max = if total_pages > 0 {
                total_pages.saturating_sub(1) as i64
            } else {
                i64::MAX
            };
            self.page = next.clamp(0, max) as u32;
            self.dirty = true;
        }
        self.page
    }
}

impl BlockEntity {
    /// One campfire tick (lit only; `lit` from the block's
    /// `extinguished` state). Each slot has its own 600-tick
    /// timer; returns cooked output names that pop off the
    /// campfire this tick. Removing/swapping a slot's item resets
    /// that slot's timer; an unlit campfire resets all timers
    /// (vanilla). Replaces the server's shared-timer loop.
    pub fn tick_campfire(&mut self, lit: bool) -> Vec<String> {
        if self.kind != ContainerKind::Campfire {
            return Vec::new();
        }
        if !lit {
            self.campfire_timers = [0; 4];
            return Vec::new();
        }
        let mut done = Vec::new();
        for i in 0..4 {
            let cookable = self.slots.get(i)
                .and_then(|s| s.as_ref())
                .filter(|s| !s.is_empty())
                .and_then(|s| crate::crafting::cook_result(
                    crate::crafting::RecipeKind::Campfire, &s.name))
                .map(|r| r.output.name.clone());
            match cookable {
                None => self.campfire_timers[i] = 0,
                Some(out) => {
                    self.campfire_timers[i] += 1;
                    if self.campfire_timers[i] >= 600 {
                        self.campfire_timers[i] = 0;
                        self.take_slot(i, 1);
                        done.push(out);
                    }
                }
            }
        }
        if !done.is_empty() {
            self.dirty = true;
        }
        done
    }
    /// ContainerSetData (property, value) pairs for the open
    /// window progress bars. Furnace (PocketMine properties):
    /// 0 smelt progress, 1 fuel ticks left, 2 fuel ticks total,
    /// 3 stored XP (whole), 4 fuel aux. Brewing: 0 brew ticks
    /// left, 1 brews of fuel left, 2 fuel total (20). The brewing
    /// fuel value is this entity's counter — server.rs must send
    /// these instead of its own brew_fuel map (double-count bug).
    pub fn progress_properties(&self) -> Vec<(i32, i32)> {
        if self.kind.is_furnace() {
            vec![
                (0, self.cook_progress as i32),
                (1, self.burn_ticks_left as i32),
                (2, self.burn_ticks_total as i32),
                (3, self.xp_stored as i32),
                (4, 0),
            ]
        } else if self.kind == ContainerKind::BrewingStand {
            vec![
                (0, self.brew_ticks_left as i32),
                (1, self.brew_fuel as i32),
                (2, 20),
            ]
        } else {
            Vec::new()
        }
    }
    /// Viewer open/close bookkeeping (lid animation, trapped
    /// chest output). Returns the new viewer count; saturating so
    /// a double-close cannot underflow the lid/trapped signal.
    pub fn open_viewer(&mut self) -> u32 {
        self.viewers = self.viewers.saturating_add(1);
        self.viewers
    }
    pub fn close_viewer(&mut self) -> u32 {
        self.viewers = self.viewers.saturating_sub(1);
        self.viewers
    }
}

/// Cooking lookup injected by integrator:
/// (station, input name) -> (output name, cook ticks, xp).
pub type CookLookup<'a> = &'a dyn Fn(ContainerKind, &str) -> Option<(String, u32, f32)>;
pub type FuelLookup<'a> = &'a dyn Fn(&str) -> u32;

impl BlockEntity {
    /// One furnace tick. Returns true if lit state changed (block update).
    pub fn tick_furnace(&mut self, cook: CookLookup, fuel: FuelLookup,
                        max_stack: &dyn Fn(&str) -> i32) -> bool {
        if !self.kind.is_furnace() { return false; }
        let was_lit = self.is_lit();
        let recipe = self.slots[0].as_ref().filter(|s| !s.is_empty())
            .and_then(|s| cook(self.kind, &s.name));
        let can_cook = match &recipe {
            Some((out, _, _)) => match &self.slots[2] {
                None => true,
                Some(existing) => existing.name == *out
                    && existing.meta == 0
                    && existing.count < max_stack(out).max(1),
            },
            None => false,
        };
        if self.burn_ticks_left == 0 && can_cook {
            if let Some(f) = self.slots[1].clone().filter(|s| !s.is_empty()) {
                let ticks = fuel(&f.name);
                if ticks > 0 {
                    self.burn_ticks_left = ticks;
                    self.burn_ticks_total = ticks;
                    // consume fuel, leave bucket remainder
                    self.take_slot(1, 1);
                    if f.name.ends_with("lava_bucket") && self.slots[1].is_none() {
                        self.slots[1] = Some(Stack::new("minecraft:bucket", 1));
                    }
                }
            }
        }
        // Swapping the input mid-cook resets progress (vanilla);
        // previously the new recipe inherited the old progress.
        let input_name = self.slots[0].as_ref()
            .filter(|s| !s.is_empty()).map(|s| s.name.clone());
        if input_name != self.cook_input {
            if self.cook_input.is_some() {
                self.cook_progress = 0;
            }
            self.cook_input = input_name;
        }
        if self.burn_ticks_left > 0 {
            self.burn_ticks_left -= 1;
            if can_cook {
                let (out, total, xp) = recipe.unwrap();
                self.cook_total = total.max(1);
                self.cook_progress += 1;
                if self.cook_progress >= self.cook_total {
                    self.cook_progress = 0;
                    let input_name_done = self.slots[0].as_ref()
                        .map(|s| s.name.clone()).unwrap_or_default();
                    self.take_slot(0, 1);
                    // Wet sponge: an empty bucket in the fuel slot
                    // fills with water (vanilla).
                    if input_name_done.ends_with("wet_sponge")
                        && self.slots[1].as_ref().map_or(false, |s| {
                            short(&s.name) == "bucket" && s.count == 1
                        }) {
                        self.slots[1] = Some(
                            Stack::new("minecraft:water_bucket", 1));
                    }
                    match &mut self.slots[2] {
                        Some(existing) => existing.count += 1,
                        None => self.slots[2] = Some(Stack::new(&out, 1)),
                    }
                    self.xp_stored += xp;
                    self.dirty = true;
                }
            } else {
                self.cook_progress = self.cook_progress.saturating_sub(2);
            }
        } else {
            // Not burning: progress decays 2/tick (vanilla) instead
            // of freezing forever when the fuel runs out mid-cook
            // or resetting instantly when the output is blocked.
            self.cook_progress = self.cook_progress.saturating_sub(2);
        }
        was_lit != self.is_lit()
    }

    /// Brewing: ingredient transforms every potion bottle. 400 ticks.
    pub fn tick_brewing(&mut self) -> bool {
        if self.kind != ContainerKind::BrewingStand { return false; }
        let ingredient = self.slots[3].clone().filter(|s| !s.is_empty());
        // Vanilla: brewing only starts when the ingredient actually
        // transforms at least one bottle (worker-3 fix; before, any
        // ingredient+bottle burned 400 ticks and did nothing).
        let has_bottle = match &ingredient {
            Some(ing) => self.slots[..3].iter().flatten().any(|s| {
                s.name.contains("potion")
                    && brew_transform(&s.name, s.meta, &ing.name).is_some()
            }),
            None => false,
        };
        // Fuel: 20 brews per blaze powder, counted on the entity
        // (brew_fuel) so it persists; a powder in slot 4 loads on
        // the first completed brew.
        let fuel_ok = self.brew_fuel > 0 || self.slots[4].as_ref()
            .map_or(false, |s| s.name.ends_with("blaze_powder") && s.count > 0);
        if ingredient.is_none() || !has_bottle || !fuel_ok {
            self.brew_ticks_left = 0;
            self.brew_ingredient = None;
            return false;
        }
        // Swapping the ingredient mid-brew restarts the timer
        // (vanilla); the old code kept counting and transformed
        // the bottles with the new ingredient early.
        let ing_name = ingredient.as_ref().unwrap().name.clone();
        if self.brew_ticks_left > 0
            && self.brew_ingredient.as_deref() != Some(&ing_name) {
            self.brew_ticks_left = 0;
        }
        if self.brew_ticks_left == 0 {
            self.brew_ticks_left = 400;
            self.brew_ingredient = Some(ing_name);
            // Fuel is spent when the brew starts (vanilla): load a
            // powder (20 brews) if needed, then count this brew.
            // This entity counter is the ONLY brew-fuel bookkeeping;
            // server.rs must not decrement a second counter.
            if self.brew_fuel == 0 {
                self.take_slot(4, 1);
                self.brew_fuel = 20;
            }
            self.brew_fuel -= 1;
            self.dirty = true;
            return false;
        }
        self.brew_ticks_left -= 1;
        if self.brew_ticks_left > 0 { return false; }
        let ing = ingredient.unwrap();
        let mut brewed = false;
        for slot in self.slots[..3].iter_mut() {
            if let Some(bottle) = slot {
                if let Some(next) = brew_transform(&bottle.name, bottle.meta, &ing.name) {
                    bottle.name = next.0;
                    bottle.meta = next.1;
                    brewed = true;
                }
            }
        }
        if brewed {
            self.take_slot(3, 1);
            self.dirty = true;
        }
        self.brew_ingredient = None;
        brewed
    }
}

/// Brewing transform with real Bedrock `potion_type` aux values
/// (items::POTION_AUX: water 0, mundane 1, long_mundane 2, thick 3,
/// awkward 4, night_vision 5, ... strong_slowness 42, wind_charged
/// 43, weaving 44, oozing 45, infested 46). Covers base brewing,
/// redstone/glowstone modifiers, fermented-spider-eye corruption,
/// and gunpowder/dragon-breath form changes. Returns
/// (item name, aux). 0.6.1: replaces the invented internal meta
/// numbers that made brewed potions render/drink as the wrong kind.
pub fn brew_transform(potion: &str, meta: u32, ingredient: &str)
    -> Option<(String, u32)>
{
    use crate::inventory::items::{
        brew_form_change, brew_modifier, potion_aux_from_kind,
        potion_kind_from_aux, PotionForm,
    };
    let ing = ingredient.rsplit(':').next().unwrap_or(ingredient);
    let form = match potion.rsplit(':').next().unwrap_or(potion) {
        "splash_potion" => PotionForm::Splash,
        "lingering_potion" => PotionForm::Lingering,
        _ => PotionForm::Drink,
    };
    if let Some(next_form) = brew_form_change(form, ingredient) {
        let name = match next_form {
            PotionForm::Splash => "minecraft:splash_potion",
            PotionForm::Lingering => "minecraft:lingering_potion",
            _ => "minecraft:potion",
        };
        return Some((name.to_string(), meta));
    }
    let kind = potion_kind_from_aux(meta)?;
    // Modifier / corruption step (redstone, glowstone, fermented).
    if matches!(ing, "redstone" | "glowstone_dust"
                | "fermented_spider_eye")
    {
        if let Some(next) = brew_modifier(kind, ingredient) {
            return Some((potion.to_string(),
                         potion_aux_from_kind(next)?));
        }
        // Long mundane / weakness-from-base are modifier-shaped but
        // not in brew_modifier's kind table.
        let next = match (kind, ing) {
            ("mundane", "redstone") => "long_mundane",
            ("water" | "mundane" | "long_mundane" | "thick",
             "fermented_spider_eye") => {
                if kind == "long_mundane" { "long_weakness" }
                else { "weakness" }
            }
            _ => return None,
        };
        return Some((potion.to_string(), potion_aux_from_kind(next)?));
    }
    let next = match (kind, ing) {
        ("water", "nether_wart") => "awkward",
        ("water", "redstone") => "mundane",
        ("water", "glowstone_dust") => "thick",
        ("awkward", "sugar") => "swiftness",
        ("awkward", "rabbit_foot") => "leaping",
        ("awkward", "blaze_powder") => "strength",
        ("awkward", "glistering_melon_slice") => "healing",
        ("awkward", "spider_eye") => "poison",
        ("awkward", "ghast_tear") => "regeneration",
        ("awkward", "magma_cream") => "fire_resistance",
        ("awkward", "pufferfish") => "water_breathing",
        ("awkward", "golden_carrot") => "night_vision",
        ("awkward", "turtle_helmet") => "turtle_master",
        ("awkward", "phantom_membrane") => "slow_falling",
        ("awkward", "breeze_rod") => "wind_charged",
        ("awkward", "cobweb") => "weaving",
        ("awkward", "slime_block") => "oozing",
        ("awkward", "stone") => "infested",
        _ => return None,
    };
    Some((potion.to_string(), potion_aux_from_kind(next)?))
}

#[derive(Default)]
pub struct ContainerStore {
    pub entities: HashMap<BlockPos, BlockEntity>,
    /// Ender chest contents per player name/uuid.
    pub ender_chests: HashMap<String, Vec<Option<Stack>>>,
}

impl ContainerStore {
    pub fn new() -> Self { Self::default() }

    pub fn get_or_create(&mut self, kind: ContainerKind, pos: BlockPos) -> &mut BlockEntity {
        self.entities.entry(pos).or_insert_with(|| BlockEntity::new(kind, pos))
    }
    pub fn get(&self, pos: &BlockPos) -> Option<&BlockEntity> {
        self.entities.get(pos)
    }
    pub fn get_mut(&mut self, pos: &BlockPos) -> Option<&mut BlockEntity> {
        self.entities.get_mut(pos)
    }
    /// Break: remove entity, return dropped contents (shulker/ender keep
    /// contents in item / per-player store, handled by caller flags).
    pub fn break_block(&mut self, pos: &BlockPos) -> Option<(BlockEntity, Vec<Stack>)> {
        let e = self.entities.remove(pos)?;
        let drops = if e.kind == ContainerKind::ShulkerBox
            || e.kind == ContainerKind::EnderChest {
            Vec::new()
        } else {
            e.contents()
        };
        // unpair double chest partner
        if let Some(partner) = e.paired_with {
            if let Some(p) = self.entities.get_mut(&partner) {
                p.paired_with = None;
            }
        }
        Some((e, drops))
    }
    /// Pair two adjacent chests into a double chest (54 slots view).
    pub fn try_pair_chest(&mut self, pos: BlockPos) -> Option<BlockPos> {
        let kind = self.entities.get(&pos)?.kind;
        if kind != ContainerKind::Chest && kind != ContainerKind::TrappedChest {
            return None;
        }
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let n = pos.offset(dx, 0, dz);
            if let Some(other) = self.entities.get(&n) {
                if other.kind == kind && other.paired_with.is_none() {
                    self.entities.get_mut(&pos).unwrap().paired_with = Some(n);
                    self.entities.get_mut(&n).unwrap().paired_with = Some(pos);
                    return Some(n);
                }
            }
        }
        None
    }
    /// Primary (top-half) position of a double chest: the
    /// northern/western half, so the 54-slot view order does not
    /// depend on which half was clicked (vanilla). None if single.
    pub fn double_chest_primary(&self, pos: &BlockPos)
        -> Option<BlockPos>
    {
        let partner = self.entities.get(pos)?.paired_with?;
        Some(if (pos.x, pos.z) <= (partner.x, partner.z) {
            *pos
        } else {
            partner
        })
    }
    /// Combined 54-slot view of a (possibly double) chest, primary
    /// half first regardless of the clicked half. Writes must use
    /// `chest_slot_owner` to map a view index back to its half.
    pub fn chest_slots(&self, pos: &BlockPos) -> Vec<Option<Stack>> {
        let mut out = Vec::new();
        let primary = self.double_chest_primary(pos).unwrap_or(*pos);
        if let Some(e) = self.entities.get(&primary) {
            out.extend(e.slots.iter().cloned());
            if let Some(p) = e.paired_with {
                if let Some(other) = self.entities.get(&p) {
                    out.extend(other.slots.iter().cloned());
                }
            }
        }
        out
    }
    /// Map a 54-view index (as in `chest_slots`) to
    /// (owning half position, slot within that half).
    pub fn chest_slot_owner(&self, pos: &BlockPos, idx: usize)
        -> Option<(BlockPos, usize)>
    {
        let primary = self.double_chest_primary(pos).unwrap_or(*pos);
        if idx < 27 {
            Some((primary, idx))
        } else {
            let partner = self.entities.get(&primary)?.paired_with?;
            Some((partner, idx - 27))
        }
    }
    pub fn ender_slots(&mut self, player: &str) -> &mut Vec<Option<Stack>> {
        self.ender_chests.entry(player.to_string())
            .or_insert_with(|| vec![None; 27])
    }
    /// Ender chest keyed by UUID (vanilla), migrating a legacy
    /// name-keyed entry on first use so existing contents survive.
    pub fn ender_slots_for(&mut self, uuid: &str, name: &str)
        -> &mut Vec<Option<Stack>>
    {
        if !self.ender_chests.contains_key(uuid) {
            if let Some(legacy) = self.ender_chests.remove(name) {
                self.ender_chests.insert(uuid.to_string(), legacy);
            }
        }
        self.ender_slots(uuid)
    }
    /// Materialise block entities for worldgen/structure blocks
    /// (chunk scan hook): creates entities that do not exist yet,
    /// pairs double chests, and rolls loot for entities carrying a
    /// loot table. Returns how many entities were created.
    pub fn materialise(&mut self, blocks: &[(BlockPos, &str)]) -> usize {
        let mut created = 0;
        for (pos, block) in blocks {
            if let Some(kind) = ContainerKind::from_block(block) {
                if kind.is_block_entity()
                    && !self.entities.contains_key(pos) {
                    self.entities.insert(
                        *pos, BlockEntity::new(kind, *pos));
                    created += 1;
                }
            }
        }
        for (pos, _) in blocks {
            self.try_pair_chest(*pos);
            if let Some(e) = self.entities.get_mut(pos) {
                e.fill_loot();
            }
        }
        created
    }
    /// All entities inside a chunk column (for the chunk BE tail).
    pub fn entities_in_chunk(&self, dimension: i32, cx: i32, cz: i32)
        -> Vec<&BlockEntity>
    {
        let mut out: Vec<&BlockEntity> = self.entities.values()
            .filter(|e| e.pos.dimension == dimension
                && e.pos.x.div_euclid(16) == cx
                && e.pos.z.div_euclid(16) == cz)
            .collect();
        out.sort_by_key(|e| (e.pos.x, e.pos.y, e.pos.z));
        out
    }

    /// Hopper transfer: pull from container above, push to facing
    /// container. Returns true if an item moved. 8-tick cooldown.
    pub fn tick_hopper(&mut self, pos: BlockPos, max_stack: &dyn Fn(&str) -> i32) -> bool {
        self.tick_hopper_locked(pos, false, max_stack)
    }
    /// Hopper tick with redstone lock: a powered hopper neither
    /// pulls nor pushes (cooldown still counts down, vanilla).
    pub fn tick_hopper_locked(&mut self, pos: BlockPos, locked: bool,
                              max_stack: &dyn Fn(&str) -> i32) -> bool {
        let (facing, cooldown) = match self.entities.get(&pos) {
            Some(e) if e.kind == ContainerKind::Hopper => (e.facing, e.transfer_cooldown),
            _ => return false,
        };
        if cooldown > 0 {
            // Transfer every 8 ticks: the tick the cooldown
            // reaches 0 may transfer (the old code returned that
            // tick too, making the interval 9).
            let left = cooldown - 1;
            self.entities.get_mut(&pos).unwrap().transfer_cooldown = left;
            if left > 0 {
                return false;
            }
        }
        if locked {
            return false;
        }
        let mut moved = false;
        // Pull from above, respecting sidedness (furnace result
        // only, brewing bottles only — never fuel/ingredient).
        // A double chest above is pulled from both halves.
        let above = pos.offset(0, 1, 0);
        // Double chest above: pull from the primary half first,
        // regardless of which half sits over the hopper.
        let primary = self.double_chest_primary(&above)
            .unwrap_or(above);
        let mut sources = vec![primary];
        if let Some(partner) = self.entities.get(&primary)
            .and_then(|e| e.paired_with) {
            sources.push(partner);
        }
        'pull: for src_pos in sources {
            let Some((src_kind, src_slots)) = self.entities
                .get(&src_pos).map(|e| (e.kind, e.slots.clone()))
            else {
                continue;
            };
            for idx in hopper_pull_slots(src_kind) {
                let Some(item) = src_slots.get(idx)
                    .and_then(|s| s.clone())
                    .filter(|s| !s.is_empty()) else {
                    continue;
                };
                let one = Stack { count: 1, ..item };
                let leftover = self.entities.get_mut(&pos).unwrap()
                    .add_item(one, max_stack);
                if leftover.is_none() {
                    self.entities.get_mut(&src_pos).unwrap()
                        .take_slot(idx, 1);
                    moved = true;
                    break 'pull;
                }
            }
        }
        // Push to facing, respecting sidedness (never into a
        // furnace result slot, fuel goes to the fuel slot, ...).
        // A double-chest target accepts into both halves.
        let target = pos.offset(facing.0, facing.1, facing.2);
        if self.entities.contains_key(&target) {
            // Try each hopper slot in order: a blocked first item
            // (e.g. a shulker facing a shulker box, fuel facing a
            // full fuel slot) must not jam items behind it.
            let candidates: Vec<usize> = self.entities[&pos].slots
                .iter().enumerate()
                .filter(|(_, s)| s.as_ref()
                    .map_or(false, |s| !s.is_empty()))
                .map(|(i, _)| i).collect();
            for idx in candidates {
                let item = match self.entities[&pos].slots[idx].clone() {
                    Some(s) if !s.is_empty() => s,
                    _ => continue,
                };
                let one = Stack { count: 1, ..item };
                let kind = self.entities[&target].kind;
                let slots = if kind == ContainerKind::Crafter {
                    crafter_insert_order(&self.entities[&target])
                } else {
                    hopper_push_slots(kind, &one.name)
                };
                if slots.is_empty() {
                    continue;
                }
                let mut leftover = self.entities.get_mut(&target).unwrap()
                    .add_item_to_slots(one, &slots, max_stack);
                if let Some(rest) = leftover.take() {
                    if let Some(partner) = self.entities.get(&target)
                        .and_then(|e| e.paired_with) {
                        leftover = self.entities.get_mut(&partner).unwrap()
                            .add_item(rest, max_stack);
                    } else {
                        leftover = Some(rest);
                    }
                }
                if leftover.is_none() {
                    self.entities.get_mut(&pos).unwrap().take_slot(idx, 1);
                    moved = true;
                    break;
                }
            }
        }
        if moved {
            self.entities.get_mut(&pos).unwrap().transfer_cooldown = 8;
        }
        moved
    }

    /// Tick every furnace/brewing/hopper. Returns positions whose lit
    /// state changed (caller sends block updates).
    pub fn tick_all(&mut self, cook: CookLookup, fuel: FuelLookup,
                    max_stack: &dyn Fn(&str) -> i32) -> Vec<BlockPos> {
        self.tick_all_locked(cook, fuel, max_stack, &|_| false)
    }
    /// tick_all with a redstone-lock lookup for hoppers
    /// (server: hopper `toggle_bit` / redstone input > 0).
    pub fn tick_all_locked(&mut self, cook: CookLookup,
                           fuel: FuelLookup,
                           max_stack: &dyn Fn(&str) -> i32,
                           hopper_locked: &dyn Fn(BlockPos) -> bool)
        -> Vec<BlockPos> {
        let mut changed = Vec::new();
        let positions: Vec<BlockPos> = self.entities.keys().copied().collect();
        for pos in &positions {
            let kind = self.entities[pos].kind;
            if kind.is_furnace() {
                if self.entities.get_mut(pos).unwrap()
                    .tick_furnace(cook, fuel, max_stack) {
                    changed.push(*pos);
                }
            } else if kind == ContainerKind::BrewingStand {
                self.entities.get_mut(pos).unwrap().tick_brewing();
            }
        }
        for pos in &positions {
            if self.entities[pos].kind == ContainerKind::Hopper {
                self.tick_hopper_locked(
                    *pos, hopper_locked(*pos), max_stack);
            }
        }
        changed
    }

    // ---- persistence: one line per entity, tab-separated --------------
    /// v2 line format: the original 13 tab fields (unchanged, so
    /// old containers.txt files still load) plus appended fields
    /// 13..=24: paired_with, facing, brew_fuel, beacon, page,
    /// sign back lines, loot table/seed/filled, crafter disabled
    /// mask, banner patterns, enchant seed, burn/cook totals, lock.
    /// Free-text fields are backslash-escaped (tab/newline safe).
    pub fn serialize(&self) -> String {
        let mut out = String::new();
        for e in self.entities.values() {
            let slots: Vec<String> = e.slots.iter().map(|s| match s {
                Some(s) if !s.is_empty() => format!("{}:{}:{}", s.name, s.count, s.meta),
                _ => "-".to_string(),
            }).collect();
            let paired = e.paired_with
                .map(|p| format!("{},{},{}", p.x, p.y, p.z))
                .unwrap_or_else(|| "-".to_string());
            let patterns = e.patterns.iter()
                .map(|(pat, c)| format!("{}:{}", pat, c))
                .collect::<Vec<_>>().join(";");
            out.push_str(&format!(
                "BE\t{:?}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{},{},{}\t{}\t{},{},{}\t{}\t{}\t{}|{}|{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{},{},{},{}\t{}\t{}\t{}\t{}\n",
                e.kind, e.pos.dimension, e.pos.x, e.pos.y, e.pos.z,
                slots.join(","),
                esc(e.custom_name.as_deref().unwrap_or("")),
                e.burn_ticks_left, e.cook_progress, e.xp_stored,
                e.sign_lines.iter().map(|l| esc(l))
                    .collect::<Vec<_>>().join("\u{2}"),
                e.color,
                paired,
                e.facing.0, e.facing.1, e.facing.2,
                e.brew_fuel,
                e.beacon_primary, e.beacon_secondary, e.beacon_levels,
                e.page,
                e.sign_back_lines.iter().map(|l| esc(l))
                    .collect::<Vec<_>>().join("\u{2}"),
                esc(e.loot_table.as_deref().unwrap_or("")),
                e.loot_seed, e.loot_filled as u8,
                e.disabled_slots,
                patterns,
                e.enchant_seed,
                e.burn_ticks_total,
                esc(e.lock.as_deref().unwrap_or("")),
                e.cook_total,
                // v3 appended fields (0.7.2): brew timer/ingredient,
                // campfire timers, hopper cooldown, bookshelf
                // last slot, is_movable. Absent in older files.
                e.brew_ticks_left,
                esc(e.brew_ingredient.as_deref().unwrap_or("")),
                e.campfire_timers[0], e.campfire_timers[1],
                e.campfire_timers[2], e.campfire_timers[3],
                e.transfer_cooldown,
                e.last_interacted_slot.map(|i| i as i32).unwrap_or(-1),
                e.is_movable as u8,
                // v4 appended field (072-wave2-A): lectern pages.
                e.book_pages));
        }
        for (player, slots) in &self.ender_chests {
            let slots: Vec<String> = slots.iter().map(|s| match s {
                Some(s) if !s.is_empty() => format!("{}:{}:{}", s.name, s.count, s.meta),
                _ => "-".to_string(),
            }).collect();
            out.push_str(&format!("ENDER\t{}\t{}\n", player, slots.join(",")));
        }
        out
    }
    pub fn deserialize(text: &str) -> Self {
        let mut store = Self::new();
        for line in text.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            match f.first().copied() {
                Some("BE") if f.len() >= 13 => {
                    let kind = parse_kind(f[1]);
                    let pos = BlockPos::new(
                        f[2].parse().unwrap_or(0), f[3].parse().unwrap_or(0),
                        f[4].parse().unwrap_or(0), f[5].parse().unwrap_or(0));
                    let mut e = BlockEntity::new(kind, pos);
                    e.slots = parse_slots(f[6], kind.slot_count());
                    if !f[7].is_empty() {
                        e.custom_name = Some(unesc(f[7]));
                    }
                    e.burn_ticks_left = f[8].parse().unwrap_or(0);
                    e.cook_progress = f[9].parse().unwrap_or(0);
                    e.xp_stored = f[10].parse().unwrap_or(0.0);
                    e.sign_lines = parse_sign_lines(f[11]);
                    e.color = f[12].parse().unwrap_or(0);
                    // v2 appended fields (absent in old files).
                    let get = |i: usize| f.get(i).copied().unwrap_or("");
                    if get(13) != "-" && !get(13).is_empty() {
                        let v: Vec<i32> = get(13).split(',')
                            .map(|n| n.parse().unwrap_or(0)).collect();
                        if v.len() == 3 {
                            e.paired_with = Some(BlockPos::new(
                                pos.dimension, v[0], v[1], v[2]));
                        }
                    }
                    if !get(14).is_empty() {
                        let v: Vec<i32> = get(14).split(',')
                            .map(|n| n.parse().unwrap_or(0)).collect();
                        if v.len() == 3 {
                            e.facing = (v[0], v[1], v[2]);
                        }
                    }
                    e.brew_fuel = get(15).parse().unwrap_or(0);
                    if !get(16).is_empty() {
                        let v: Vec<i64> = get(16).split(',')
                            .map(|n| n.parse().unwrap_or(0)).collect();
                        if v.len() == 3 {
                            e.beacon_primary = v[0] as i32;
                            e.beacon_secondary = v[1] as i32;
                            e.beacon_levels = v[2] as u8;
                        }
                    }
                    e.page = get(17).parse().unwrap_or(0);
                    if !get(18).is_empty() {
                        e.sign_back_lines = parse_sign_lines(get(18));
                    }
                    if !get(19).is_empty() {
                        let mut it = get(19).rsplitn(3, '|');
                        let filled = it.next().unwrap_or("0");
                        let seed = it.next().unwrap_or("0");
                        let table = it.next().unwrap_or("");
                        if !table.is_empty() {
                            e.loot_table = Some(unesc(table));
                        }
                        e.loot_seed = seed.parse().unwrap_or(0);
                        e.loot_filled = filled == "1";
                    }
                    e.disabled_slots = get(20).parse().unwrap_or(0);
                    if !get(21).is_empty() {
                        e.patterns = get(21).split(';')
                            .filter_map(|p| {
                                let (pat, c) = p.rsplit_once(':')?;
                                Some((pat.to_string(),
                                      c.parse().unwrap_or(0)))
                            }).collect();
                    }
                    e.enchant_seed = get(22).parse().unwrap_or(0);
                    e.burn_ticks_total =
                        get(23).trim_end_matches(',').parse().unwrap_or(0);
                    if !get(24).is_empty() {
                        e.lock = Some(unesc(get(24)));
                    }
                    e.cook_total = get(25).parse().unwrap_or(200);
                    e.brew_ticks_left = get(26).parse().unwrap_or(0);
                    if !get(27).is_empty() {
                        e.brew_ingredient = Some(unesc(get(27)));
                    }
                    if !get(28).is_empty() {
                        let v: Vec<u32> = get(28).split(',')
                            .map(|n| n.parse().unwrap_or(0)).collect();
                        for i in 0..4.min(v.len()) {
                            e.campfire_timers[i] = v[i];
                        }
                    }
                    e.transfer_cooldown = get(29).parse().unwrap_or(0);
                    let last: i32 = get(30).parse().unwrap_or(-1);
                    e.last_interacted_slot = if last >= 0 {
                        Some(last as usize)
                    } else {
                        None
                    };
                    if !get(31).is_empty() {
                        e.is_movable = get(31) != "0";
                    }
                    e.book_pages = get(32).parse().unwrap_or(0);
                    e.dirty = false;
                    store.entities.insert(pos, e);
                }
                Some("ENDER") if f.len() >= 3 => {
                    store.ender_chests.insert(f[1].to_string(), parse_slots(f[2], 27));
                }
                _ => {}
            }
        }
        store
    }
}

fn esc(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\t', "\\t")
        .replace('\n', "\\n").replace('\r', "\\r")
}
fn unesc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}
fn parse_sign_lines(field: &str) -> [String; 4] {
    let mut lines: [String; 4] = Default::default();
    // v2 joins escaped lines with U+0002; v1 joined raw with \n.
    let parts: Vec<&str> = if field.contains('\u{2}') {
        field.split('\u{2}').collect()
    } else {
        field.split("\\n").collect()
    };
    for (i, l) in parts.into_iter().take(4).enumerate() {
        lines[i] = unesc(l);
    }
    lines
}

fn parse_slots(text: &str, count: usize) -> Vec<Option<Stack>> {
    let mut out: Vec<Option<Stack>> = text.split(',').map(|part| {
        if part == "-" || part.is_empty() { return None; }
        let mut it = part.rsplitn(3, ':');
        let meta: u32 = it.next()?.parse().ok()?;
        let cnt: i32 = it.next()?.parse().ok()?;
        let name = it.next()?;
        Some(Stack { name: name.to_string(), count: cnt, meta })
    }).collect();
    out.resize(count, None);
    out.truncate(count);
    out
}
fn parse_kind(name: &str) -> ContainerKind {
    use ContainerKind::*;
    match name {
        "Chest" => Chest, "TrappedChest" => TrappedChest, "Barrel" => Barrel,
        "EnderChest" => EnderChest, "ShulkerBox" => ShulkerBox,
        "Furnace" => Furnace, "BlastFurnace" => BlastFurnace, "Smoker" => Smoker,
        "BrewingStand" => BrewingStand, "Hopper" => Hopper,
        "Dispenser" => Dispenser, "Dropper" => Dropper,
        "EnchantingTable" => EnchantingTable, "Anvil" => Anvil,
        "Grindstone" => Grindstone, "Stonecutter" => Stonecutter,
        "CartographyTable" => CartographyTable, "Loom" => Loom,
        "SmithingTable" => SmithingTable, "Beacon" => Beacon,
        "Lectern" => Lectern, "Jukebox" => Jukebox, "Sign" => Sign,
        "Bed" => Bed, "Banner" => Banner, "DecoratedPot" => DecoratedPot,
        "ChiseledBookshelf" => ChiseledBookshelf, "Crafter" => Crafter,
        "Campfire" => Campfire, "CraftingTable" => CraftingTable,
        "ChestMinecart" => ChestMinecart, "HopperMinecart" => HopperMinecart,
        "ChestBoat" => ChestBoat,
        _ => Chest,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cap(_: &str) -> i32 { 64 }
    fn cook(kind: ContainerKind, input: &str) -> Option<(String, u32, f32)> {
        match (kind, input) {
            (_, "minecraft:raw_iron") => Some(("minecraft:iron_ingot".into(), 200, 0.7)),
            (ContainerKind::Smoker, "minecraft:beef") =>
                Some(("minecraft:cooked_beef".into(), 100, 0.35)),
            _ => None,
        }
    }
    fn fuel(item: &str) -> u32 {
        match item { "minecraft:coal" => 1600, "minecraft:lava_bucket" => 20_000, _ => 0 }
    }
    #[test]
    fn kinds_and_slots() {
        assert_eq!(ContainerKind::from_block("minecraft:chest"), Some(ContainerKind::Chest));
        assert_eq!(ContainerKind::from_block("minecraft:lit_furnace"), Some(ContainerKind::Furnace));
        assert_eq!(ContainerKind::from_block("minecraft:purple_shulker_box"),
                   Some(ContainerKind::ShulkerBox));
        assert_eq!(ContainerKind::from_block("minecraft:stone"), None);
        assert_eq!(ContainerKind::Chest.slot_count(), 27);
        assert_eq!(ContainerKind::Hopper.slot_count(), 5);
    }
    #[test]
    fn chest_add_merge_overflow_comparator() {
        let mut e = BlockEntity::new(ContainerKind::Chest, BlockPos::new(0, 0, 64, 0));
        assert!(e.add_item(Stack::new("minecraft:stone", 64), &cap).is_none());
        assert!(e.add_item(Stack::new("minecraft:stone", 10), &cap).is_none());
        assert_eq!(e.slots[0].as_ref().unwrap().count, 64);
        assert_eq!(e.slots[1].as_ref().unwrap().count, 10);
        assert_eq!(e.comparator_output(&cap), 1);
        let full = BlockEntity::new(ContainerKind::Hopper, BlockPos::new(0, 0, 0, 0));
        assert_eq!(full.comparator_output(&cap), 0);
    }
    #[test]
    fn furnace_smelts_and_lights() {
        let mut e = BlockEntity::new(ContainerKind::Furnace, BlockPos::new(0, 0, 64, 0));
        e.slots[0] = Some(Stack::new("minecraft:raw_iron", 2));
        e.slots[1] = Some(Stack::new("minecraft:coal", 1));
        let mut lit_changes = 0;
        for _ in 0..400 {
            if e.tick_furnace(&cook, &fuel, &cap) { lit_changes += 1; }
        }
        assert_eq!(e.slots[2].as_ref().unwrap().name, "minecraft:iron_ingot");
        assert_eq!(e.slots[2].as_ref().unwrap().count, 2);
        assert!(e.slots[0].is_none() && e.slots[1].is_none());
        assert!(lit_changes >= 1);
        assert!((e.xp_stored - 1.4).abs() < 0.001);
    }
    #[test]
    fn chest_blocked_by_above_vanilla() {
        // Opaque full cubes block the lid.
        for above in ["minecraft:stone", "minecraft:oak_planks",
                      "minecraft:dirt", "minecraft:barrel",
                      "minecraft:furnace", "minecraft:dispenser",
                      "minecraft:crafter", "minecraft:beehive",
                      "minecraft:red_shulker_box",
                      "minecraft:chiseled_bookshelf"] {
            assert!(chest_blocked_by_above(above), "{above}");
        }
        // Registry-solid but non-occluding: must NOT block
        // (stacked chests, chest under trapdoor/carpet/...).
        for above in ["minecraft:air", "minecraft:chest",
                      "minecraft:trapped_chest",
                      "minecraft:ender_chest",
                      "minecraft:oak_trapdoor", "minecraft:trapdoor",
                      "minecraft:oak_fence_gate",
                      "minecraft:fence_gate",
                      "minecraft:red_carpet", "minecraft:oak_slab",
                      "minecraft:oak_stairs", "minecraft:glass",
                      "minecraft:oak_leaves", "minecraft:bed",
                      "minecraft:anvil", "minecraft:hopper",
                      "minecraft:oak_door", "minecraft:oak_fence",
                      "minecraft:cobblestone_wall",
                      "minecraft:enchanting_table",
                      "minecraft:snow_layer", "minecraft:torch"] {
            assert!(!chest_blocked_by_above(above), "{above}");
        }
        assert!(chest_blocked(true, false));
        assert!(chest_blocked(false, true));
        assert!(!chest_blocked(false, false));
    }
    #[test]
    fn dynamic_container_id_stable_nonzero() {
        let a = BlockPos::new(0, 1, 64, -2);
        assert_eq!(dynamic_container_id(a), dynamic_container_id(a));
        assert_ne!(dynamic_container_id(a), 0);
        // Neighbour / other dimension differ.
        assert_ne!(dynamic_container_id(a),
                   dynamic_container_id(BlockPos::new(0, 2, 64, -2)));
        assert_ne!(dynamic_container_id(a),
                   dynamic_container_id(BlockPos::new(1, 1, 64, -2)));
        assert_ne!(dynamic_container_id(a),
                   dynamic_container_id(BlockPos::new(0, 1, 65, -2)));
        for x in -64..64 {
            assert_ne!(dynamic_container_id(
                BlockPos::new(0, x, 64, x * 3)), 0);
        }
    }
    #[test]
    fn double_chest_and_break() {
        let mut store = ContainerStore::new();
        let a = BlockPos::new(0, 0, 64, 0);
        let b = BlockPos::new(0, 1, 64, 0);
        store.get_or_create(ContainerKind::Chest, a)
            .add_item(Stack::new("minecraft:diamond", 3), &cap);
        store.get_or_create(ContainerKind::Chest, b);
        assert_eq!(store.try_pair_chest(a), Some(b));
        assert_eq!(store.chest_slots(&a).len(), 54);
        let (_, drops) = store.break_block(&a).unwrap();
        assert_eq!(drops.len(), 1);
        assert!(store.get(&b).unwrap().paired_with.is_none());
    }
    #[test]
    fn hopper_moves_down() {
        let mut store = ContainerStore::new();
        let chest = BlockPos::new(0, 0, 66, 0);
        let hopper = BlockPos::new(0, 0, 65, 0);
        let below = BlockPos::new(0, 0, 64, 0);
        store.get_or_create(ContainerKind::Chest, chest)
            .add_item(Stack::new("minecraft:stone", 5), &cap);
        store.get_or_create(ContainerKind::Hopper, hopper);
        store.get_or_create(ContainerKind::Chest, below);
        for _ in 0..40 { store.tick_hopper(hopper, &cap); }
        let moved = store.get(&below).unwrap().contents();
        assert_eq!(moved.iter().map(|s| s.count).sum::<i32>(), 5);
        assert!(store.get(&chest).unwrap().is_empty());
    }
    #[test]
    fn brewing_transforms() {
        let mut e = BlockEntity::new(ContainerKind::BrewingStand, BlockPos::new(0, 0, 64, 0));
        e.slots[0] = Some(Stack { name: "minecraft:potion".into(), count: 1, meta: 0 });
        e.slots[3] = Some(Stack::new("minecraft:nether_wart", 1));
        e.slots[4] = Some(Stack::new("minecraft:blaze_powder", 1));
        for _ in 0..402 { e.tick_brewing(); }
        // Real Bedrock aux: water 0 -> awkward 4 (was invented 1).
        assert_eq!(e.slots[0].as_ref().unwrap().meta, 4);
        assert!(e.slots[3].is_none());
        // Modifier + form-change chain: awkward+sugar=swiftness(14),
        // +redstone=long(15), +gunpowder=splash, +dragon=lingering.
        assert_eq!(brew_transform("minecraft:potion", 4,
            "minecraft:sugar"), Some(("minecraft:potion".into(), 14)));
        assert_eq!(brew_transform("minecraft:potion", 14,
            "minecraft:redstone"), Some(("minecraft:potion".into(), 15)));
        assert_eq!(brew_transform("minecraft:potion", 15,
            "minecraft:gunpowder"),
            Some(("minecraft:splash_potion".into(), 15)));
        assert_eq!(brew_transform("minecraft:splash_potion", 15,
            "minecraft:dragon_breath"),
            Some(("minecraft:lingering_potion".into(), 15)));
        assert_eq!(brew_transform("minecraft:potion", 5,
            "minecraft:fermented_spider_eye"),
            Some(("minecraft:potion".into(), 7))); // night vis -> invis
        assert_eq!(brew_transform("minecraft:potion", 0,
            "minecraft:fermented_spider_eye"),
            Some(("minecraft:potion".into(), 34))); // water -> weakness
    }
    #[test]
    fn brewing_invalid_ingredient_never_starts_and_dispense() {
        // Worker-3: dirt in a water bottle is not a brew.
        let mut e = BlockEntity::new(ContainerKind::BrewingStand,
            BlockPos::new(0, 0, 64, 0));
        e.slots[0] = Some(Stack { name: "minecraft:potion".into(),
            count: 1, meta: 0 });
        e.slots[3] = Some(Stack::new("minecraft:dirt", 1));
        e.slots[4] = Some(Stack::new("minecraft:blaze_powder", 1));
        for _ in 0..500 { assert!(!e.tick_brewing()); }
        assert_eq!(e.brew_ticks_left, 0);
        assert_eq!(e.slots[3].as_ref().unwrap().count, 1);
        // Dispenser picks a filled slot and classifies; dropper drops.
        let mut d = BlockEntity::new(ContainerKind::Dispenser,
            BlockPos::new(0, 0, 64, 0));
        d.slots[4] = Some(Stack::new("minecraft:arrow", 3));
        let (stack, action) = d.dispense_one(7).unwrap();
        assert_eq!(stack.count, 1);
        assert_eq!(action,
            crate::inventory::items::DispenserAction::ShootArrow);
        assert_eq!(d.slots[4].as_ref().unwrap().count, 2);
        let mut dr = BlockEntity::new(ContainerKind::Dropper,
            BlockPos::new(0, 0, 64, 0));
        dr.slots[0] = Some(Stack::new("minecraft:arrow", 1));
        assert_eq!(dr.dispense_one(0).unwrap().1,
            crate::inventory::items::DispenserAction::DropItem);
        assert!(dr.dispense_one(0).is_none());
    }
    #[test]
    fn persistence_roundtrip() {
        let mut store = ContainerStore::new();
        let pos = BlockPos::new(1, 10, 70, -5);
        let e = store.get_or_create(ContainerKind::Chest, pos);
        e.add_item(Stack::new("minecraft:diamond", 7), &cap);
        e.custom_name = Some("Loot".into());
        store.ender_slots("EXBY")[0] = Some(Stack::new("minecraft:netherite_ingot", 2));
        let text = store.serialize();
        let back = ContainerStore::deserialize(&text);
        let e2 = back.get(&pos).unwrap();
        assert_eq!(e2.slots[0].as_ref().unwrap().count, 7);
        assert_eq!(e2.custom_name.as_deref(), Some("Loot"));
        assert_eq!(back.ender_chests["EXBY"][0].as_ref().unwrap().count, 2);
    }
    #[test]
    fn slot_validation_rules() {
        use ContainerKind::*;
        // Furnace result output-only, fuel slot fuel-only.
        assert!(!slot_accepts(Furnace, 2, "minecraft:iron_ingot"));
        assert!(slot_accepts(Furnace, 1, "minecraft:coal"));
        assert!(!slot_accepts(Furnace, 1, "minecraft:dirt"));
        assert!(slot_accepts(Furnace, 0, "minecraft:dirt"));
        // Brewing: bottles / ingredient / blaze powder only.
        assert!(slot_accepts(BrewingStand, 0, "minecraft:potion"));
        assert!(!slot_accepts(BrewingStand, 0, "minecraft:dirt"));
        assert!(slot_accepts(BrewingStand, 3, "minecraft:nether_wart"));
        assert!(!slot_accepts(BrewingStand, 4, "minecraft:coal"));
        assert!(slot_accepts(BrewingStand, 4, "minecraft:blaze_powder"));
        // Enchanting material is lapis only; beacon payment set.
        assert!(!slot_accepts(EnchantingTable, 1, "minecraft:diamond"));
        assert!(slot_accepts(EnchantingTable, 1, "minecraft:lapis_lazuli"));
        assert!(slot_accepts(Beacon, 0, "minecraft:netherite_ingot"));
        assert!(!slot_accepts(Beacon, 0, "minecraft:dirt"));
        // No shulker-in-shulker; ender chest inside is fine.
        assert!(!slot_accepts(ShulkerBox, 0, "minecraft:red_shulker_box"));
        assert!(slot_accepts(ShulkerBox, 0, "minecraft:ender_chest"));
        // Loom / cartography / smithing template / lectern / jukebox.
        assert!(slot_accepts(Loom, 0, "minecraft:banner"));
        assert!(!slot_accepts(Loom, 1, "minecraft:dirt"));
        assert!(slot_accepts(Loom, 2, "minecraft:creeper_banner_pattern"));
        assert!(slot_accepts(CartographyTable, 1, "minecraft:paper"));
        assert!(!slot_accepts(CartographyTable, 1, "minecraft:dirt"));
        assert!(slot_accepts(SmithingTable, 0,
            "minecraft:netherite_upgrade_smithing_template"));
        assert!(!slot_accepts(SmithingTable, 0, "minecraft:diamond"));
        assert!(slot_accepts(Lectern, 0, "minecraft:written_book"));
        assert!(!slot_accepts(Jukebox, 0, "minecraft:dirt"));
        assert!(slot_accepts(Jukebox, 0, "minecraft:music_disc_cat"));
        assert!(!slot_accepts(Chest, 27, "minecraft:dirt"));
    }
    #[test]
    fn sub_container_model() {
        assert_eq!(ContainerKind::Furnace.sub_containers(),
            &[(25, 0, 1), (24, 1, 1), (26, 2, 1)]);
        assert_eq!(ContainerKind::BrewingStand.sub_containers(),
            &[(10, 0, 3), (9, 3, 1), (11, 4, 1)]);
        assert_eq!(ContainerKind::Chest.primary_container_id(), 63);
        assert!(ContainerKind::Chest.is_dynamic_container());
        assert_eq!(ContainerKind::Barrel.primary_container_id(), 58);
        for kind in [ContainerKind::Chest, ContainerKind::Furnace,
                     ContainerKind::BrewingStand,
                     ContainerKind::SmithingTable, ContainerKind::Crafter] {
            let total: usize = kind.sub_containers().iter()
                .map(|s| s.2).sum();
            assert_eq!(total, kind.slot_count(), "{kind:?}");
        }
        // Stations whose entity slots include a result-preview
        // placeholder sync only their input sub-containers.
        assert_eq!(ContainerKind::Loom.sub_containers().len(), 3);
        assert_eq!(ContainerKind::Anvil.sub_containers().len(), 2);
        assert_eq!(ContainerKind::Chest.block_entity_id(), Some("Chest"));
        assert_eq!(ContainerKind::TrappedChest.block_entity_id(),
            Some("Chest"));
        assert_eq!(ContainerKind::Anvil.block_entity_id(), None);
        assert_eq!(ContainerKind::CraftingTable.block_entity_id(), None);
        assert_eq!(ContainerKind::EnchantingTable.block_entity_id(),
            Some("EnchantingTable"));
    }
    #[test]
    fn shulker_contents_roundtrip() {
        let mut e = BlockEntity::new(ContainerKind::ShulkerBox,
            BlockPos::new(0, 0, 64, 0));
        e.slots[0] = Some(Stack::new("minecraft:diamond", 5));
        e.slots[26] = Some(Stack {
            name: "minecraft:potion".into(), count: 1, meta: 14 });
        let (item, encoded) = e.shulker_drop("minecraft:red_shulker_box");
        assert_eq!(item.name, "minecraft:red_shulker_box");
        let mut placed = BlockEntity::new(ContainerKind::ShulkerBox,
            BlockPos::new(0, 5, 64, 0));
        placed.apply_shulker_contents(&encoded);
        assert_eq!(placed.slots[0].as_ref().unwrap().count, 5);
        assert_eq!(placed.slots[26].as_ref().unwrap().meta, 14);
        assert_eq!(encode_shulker_contents(&vec![None; 27]), "");
        assert!(decode_shulker_contents("garbage;;1:bad")
            .iter().all(|s| s.is_none()));
    }
    #[test]
    fn loot_fill_once_deterministic() {
        let a = roll_loot_table("chests/simple_dungeon", 42).unwrap();
        let b = roll_loot_table("simple_dungeon", 42).unwrap();
        assert_eq!(a, b);
        assert!((3..=6).contains(&a.len()));
        assert!(roll_loot_table("nope", 1).is_none());
        let mut e = BlockEntity::new(ContainerKind::Chest,
            BlockPos::new(0, 0, 64, 0));
        e.loot_table = Some("village".into());
        e.loot_seed = 7;
        assert!(e.fill_loot());
        assert!(!e.is_empty());
        assert!(!e.fill_loot()); // once only
        // Player chest with items never gets loot.
        let mut p = BlockEntity::new(ContainerKind::Chest,
            BlockPos::new(0, 1, 64, 0));
        p.loot_table = Some("village".into());
        p.slots[0] = Some(Stack::new("minecraft:dirt", 1));
        assert!(!p.fill_loot());
    }
    #[test]
    fn auto_close_and_hopper_sidedness() {
        let pos = BlockPos::new(0, 0, 64, 0);
        assert!(!should_auto_close((0.5, 64.0, 0.5), 0, true, pos));
        assert!(should_auto_close((20.5, 64.0, 0.5), 0, true, pos));
        assert!(should_auto_close((0.5, 64.0, 0.5), 1, true, pos));
        assert!(should_auto_close((0.5, 64.0, 0.5), 0, false, pos));
        assert_eq!(hopper_pull_slots(ContainerKind::Furnace), vec![2]);
        assert_eq!(hopper_push_slots(ContainerKind::Furnace,
            "minecraft:coal"), vec![1]);
        assert_eq!(hopper_push_slots(ContainerKind::Furnace,
            "minecraft:raw_iron"), vec![0]);
        assert_eq!(hopper_push_slots(ContainerKind::BrewingStand,
            "minecraft:blaze_powder"), vec![4]);
        assert!(hopper_push_slots(ContainerKind::Anvil,
            "minecraft:dirt").is_empty());
        // Hopper under a furnace pulls the result, not the fuel.
        let mut store = ContainerStore::new();
        let furnace = BlockPos::new(0, 0, 66, 0);
        let hopper = BlockPos::new(0, 0, 65, 0);
        let f = store.get_or_create(ContainerKind::Furnace, furnace);
        f.slots[1] = Some(Stack::new("minecraft:coal", 3));
        f.slots[2] = Some(Stack::new("minecraft:iron_ingot", 2));
        store.get_or_create(ContainerKind::Hopper, hopper);
        for _ in 0..30 { store.tick_hopper(hopper, &cap); }
        let f = store.get(&furnace).unwrap();
        assert_eq!(f.slots[1].as_ref().unwrap().count, 3);
        assert!(f.slots[2].is_none());
        assert_eq!(store.get(&hopper).unwrap().contents()
            .iter().map(|s| s.count).sum::<i32>(), 2);
    }
    #[test]
    fn brewing_fuel_counter_and_furnace_input_swap() {
        let mut e = BlockEntity::new(ContainerKind::BrewingStand,
            BlockPos::new(0, 0, 64, 0));
        e.slots[4] = Some(Stack::new("minecraft:blaze_powder", 1));
        for round in 0..2 {
            e.slots[0] = Some(Stack {
                name: "minecraft:potion".into(), count: 1, meta: 0 });
            e.slots[3] = Some(Stack::new("minecraft:nether_wart", 1));
            for _ in 0..402 { e.tick_brewing(); }
            assert_eq!(e.slots[0].as_ref().unwrap().meta, 4, "round {round}");
        }
        // One powder paid for both brews: 20 - 2 = 18 left.
        assert!(e.slots[4].is_none());
        assert_eq!(e.brew_fuel, 18);
        // Furnace input swap resets cook progress.
        let mut f = BlockEntity::new(ContainerKind::Furnace,
            BlockPos::new(0, 0, 64, 0));
        f.slots[0] = Some(Stack::new("minecraft:raw_iron", 2));
        f.slots[1] = Some(Stack::new("minecraft:coal", 1));
        for _ in 0..100 { f.tick_furnace(&cook, &fuel, &cap); }
        assert!(f.cook_progress > 0);
        f.slots[0] = Some(Stack::new("minecraft:beef", 1));
        f.tick_furnace(&cook, &fuel, &cap);
        assert_eq!(f.cook_progress, 0);
    }
    #[test]
    fn persistence_v2_and_legacy() {
        let mut store = ContainerStore::new();
        let a = BlockPos::new(0, 0, 64, 0);
        let b = BlockPos::new(0, 1, 64, 0);
        store.get_or_create(ContainerKind::Chest, a)
            .custom_name = Some("tab\tname\nline".into());
        store.get_or_create(ContainerKind::Chest, b);
        store.try_pair_chest(a);
        let h = BlockPos::new(0, 3, 64, 0);
        let he = store.get_or_create(ContainerKind::Hopper, h);
        he.facing = (1, 0, 0);
        let text = store.serialize();
        let back = ContainerStore::deserialize(&text);
        assert_eq!(back.get(&a).unwrap().custom_name.as_deref(),
            Some("tab\tname\nline"));
        assert_eq!(back.get(&a).unwrap().paired_with, Some(b));
        assert_eq!(back.get(&h).unwrap().facing, (1, 0, 0));
        // Legacy 13-field line still loads.
        let legacy = "BE\tChest\t0\t0\t64\t0\tminecraft:diamond:3:0\tOld\t0\t0\t0\t\t0\n";
        let back = ContainerStore::deserialize(legacy);
        let e = back.get(&a).unwrap();
        assert_eq!(e.slots[0].as_ref().unwrap().count, 3);
        assert_eq!(e.custom_name.as_deref(), Some("Old"));
        // Ender migration name -> uuid.
        let mut store = ContainerStore::new();
        store.ender_slots("EXBY")[0] =
            Some(Stack::new("minecraft:diamond", 1));
        assert_eq!(store.ender_slots_for("uuid-1", "EXBY")[0]
            .as_ref().unwrap().count, 1);
        assert!(!store.ender_chests.contains_key("EXBY"));
    }
    #[test]
    fn beacon_crafter_bookshelf_pot() {
        assert_eq!(beacon_levels_for_pyramid(&[9, 25, 49, 81]), 4);
        assert_eq!(beacon_levels_for_pyramid(&[9, 24, 49, 81]), 1);
        assert_eq!(beacon_levels_for_pyramid(&[]), 0);
        assert!(validate_beacon_selection(1, EFFECT_SPEED, 0));
        assert!(!validate_beacon_selection(1, EFFECT_STRENGTH, 0));
        assert!(validate_beacon_selection(4, EFFECT_SPEED,
            EFFECT_REGENERATION));
        assert!(validate_beacon_selection(4, EFFECT_SPEED,
            EFFECT_SPEED));
        assert!(!validate_beacon_selection(3, EFFECT_SPEED,
            EFFECT_REGENERATION));
        // Crafter: planks from a log, disabled slot stays empty.
        let mut c = BlockEntity::new(ContainerKind::Crafter,
            BlockPos::new(0, 0, 64, 0));
        c.slots[0] = Some(Stack::new("minecraft:oak_log", 2));
        assert_eq!(c.toggle_crafter_slot(4), Some(true));
        assert_eq!(c.toggle_crafter_slot(0), None); // occupied
        let out = c.crafter_craft().unwrap();
        assert_eq!((out.name.as_str(), out.count),
            ("minecraft:oak_planks", 4));
        assert_eq!(c.slots[0].as_ref().unwrap().count, 1);
        // Bookshelf insert/remove, pot insert merge.
        let mut shelf = BlockEntity::new(
            ContainerKind::ChiseledBookshelf, BlockPos::new(0, 0, 64, 0));
        assert!(shelf.bookshelf_interact(2,
            Some(Stack::new("minecraft:book", 3))).is_some());
        assert_eq!(shelf.slots[2].as_ref().unwrap().count, 1);
        assert_eq!(shelf.bookshelf_interact(2, None).unwrap().name,
            "minecraft:book");
        let mut pot = BlockEntity::new(ContainerKind::DecoratedPot,
            BlockPos::new(0, 0, 64, 0));
        assert!(pot.pot_insert(Stack::new("minecraft:dirt", 40)).is_none());
        let left = pot.pot_insert(Stack::new("minecraft:dirt", 40))
            .unwrap();
        assert_eq!(left.count, 16);
        assert!(pot.pot_insert(Stack::new("minecraft:stone", 1)).is_some());
    }
    #[test]
    fn double_chest_order_independent_of_click() {
        let mut store = ContainerStore::new();
        let west = BlockPos::new(0, 0, 64, 0);
        let east = BlockPos::new(0, 1, 64, 0);
        store.get_or_create(ContainerKind::Chest, west)
            .slots[0] = Some(Stack::new("minecraft:apple", 1));
        store.get_or_create(ContainerKind::Chest, east)
            .slots[0] = Some(Stack::new("minecraft:bone", 1));
        store.try_pair_chest(east);
        for clicked in [west, east] {
            let view = store.chest_slots(&clicked);
            assert_eq!(view[0].as_ref().unwrap().name,
                "minecraft:apple");
            assert_eq!(view[27].as_ref().unwrap().name,
                "minecraft:bone");
            assert_eq!(store.chest_slot_owner(&clicked, 27),
                Some((east, 0)));
        }
    }

    #[test]
    fn systems_072_containers() {
        // Comparator: disc table, bookshelf last slot, stations 0.
        let mut j = BlockEntity::new(ContainerKind::Jukebox,
            BlockPos::new(0, 0, 64, 0));
        j.slots[0] = Some(Stack::new("minecraft:music_disc_cat", 1));
        assert_eq!(j.comparator_output(&cap), 2);
        j.slots[0] = Some(Stack::new("minecraft:music_disc_5", 1));
        assert_eq!(j.comparator_output(&cap), 15);
        let mut shelf = BlockEntity::new(
            ContainerKind::ChiseledBookshelf, BlockPos::new(0, 0, 64, 0));
        assert_eq!(shelf.comparator_output(&cap), 0);
        shelf.bookshelf_interact(3,
            Some(Stack::new("minecraft:book", 1)));
        assert_eq!(shelf.comparator_output(&cap), 4);
        let mut anvil = BlockEntity::new(ContainerKind::Anvil,
            BlockPos::new(0, 0, 64, 0));
        anvil.slots[0] = Some(Stack::new("minecraft:diamond_sword", 1));
        assert_eq!(anvil.comparator_output(&cap), 0);
        // add_item obeys slot rules: no shulker nesting, no
        // furnace result insertion.
        let mut sh = BlockEntity::new(ContainerKind::ShulkerBox,
            BlockPos::new(0, 0, 64, 0));
        assert!(sh.add_item(
            Stack::new("minecraft:red_shulker_box", 1), &cap).is_some());
        assert!(sh.is_empty());
        // Furnace progress decays without fuel; wet sponge fills
        // a bucket in the fuel slot.
        let cook2 = |_: ContainerKind, input: &str| {
            if input == "minecraft:wet_sponge" {
                Some(("minecraft:sponge".to_string(), 200, 0.15))
            } else {
                cook(ContainerKind::Furnace, input)
            }
        };
        let mut f = BlockEntity::new(ContainerKind::Furnace,
            BlockPos::new(0, 0, 64, 0));
        f.slots[0] = Some(Stack::new("minecraft:raw_iron", 1));
        f.cook_progress = 50;
        f.tick_furnace(&cook2, &fuel, &cap);
        assert_eq!(f.cook_progress, 48);
        f.slots[0] = Some(Stack::new("minecraft:wet_sponge", 1));
        f.slots[1] = Some(Stack::new("minecraft:bucket", 1));
        f.burn_ticks_left = 300;
        f.burn_ticks_total = 300;
        f.cook_progress = 199;
        f.cook_input = Some("minecraft:wet_sponge".into());
        f.tick_furnace(&cook2, &fuel, &cap);
        assert_eq!(f.slots[2].as_ref().unwrap().name,
            "minecraft:sponge");
        assert_eq!(f.slots[1].as_ref().unwrap().name,
            "minecraft:water_bucket");
        // Brewing: fuel spent at start, ingredient swap restarts.
        let mut br = BlockEntity::new(ContainerKind::BrewingStand,
            BlockPos::new(0, 0, 64, 0));
        br.slots[0] = Some(Stack { name: "minecraft:potion".into(),
            count: 1, meta: 4 });
        br.slots[3] = Some(Stack::new("minecraft:sugar", 1));
        br.slots[4] = Some(Stack::new("minecraft:blaze_powder", 1));
        br.tick_brewing();
        assert_eq!(br.brew_fuel, 19);
        assert!(br.slots[4].is_none());
        assert_eq!(br.progress_properties(),
            vec![(0, 400), (1, 19), (2, 20)]);
        for _ in 0..100 { br.tick_brewing(); }
        assert!(br.brew_ticks_left < 400);
        br.slots[3] = Some(Stack::new("minecraft:rabbit_foot", 1));
        br.tick_brewing();
        assert_eq!(br.brew_ticks_left, 400); // restarted, not early
        // Campfire per-slot timers: slot added later finishes later.
        let mut cf = BlockEntity::new(ContainerKind::Campfire,
            BlockPos::new(0, 0, 64, 0));
        cf.slots[0] = Some(Stack::new("minecraft:beef", 1));
        for _ in 0..300 { assert!(cf.tick_campfire(true).is_empty()); }
        cf.slots[1] = Some(Stack::new("minecraft:beef", 1));
        let mut done_at = Vec::new();
        for t in 301..=900 {
            for out in cf.tick_campfire(true) {
                done_at.push((t, out));
            }
        }
        assert_eq!(done_at.len(), 2);
        assert_eq!(done_at[0].0, 600);
        assert_eq!(done_at[1].0, 900);
        // Unlit resets timers.
        cf.slots[0] = Some(Stack::new("minecraft:beef", 1));
        for _ in 0..100 { cf.tick_campfire(true); }
        cf.tick_campfire(false);
        assert_eq!(cf.campfire_timers, [0; 4]);
        // Hopper: 8-tick interval, locked hopper idle, jammed
        // first slot does not block the second.
        let mut store = ContainerStore::new();
        let hopper = BlockPos::new(0, 0, 65, 0);
        let below = BlockPos::new(0, 0, 64, 0);
        store.get_or_create(ContainerKind::Hopper, hopper)
            .slots[0] = Some(Stack::new("minecraft:stone", 8));
        store.get_or_create(ContainerKind::Chest, below);
        let mut move_ticks = Vec::new();
        for t in 1..=30 {
            if store.tick_hopper(hopper, &cap) {
                move_ticks.push(t);
            }
        }
        assert_eq!(move_ticks, vec![1, 9, 17, 25]);
        let mut store = ContainerStore::new();
        store.get_or_create(ContainerKind::Hopper, hopper)
            .slots[0] = Some(Stack::new("minecraft:red_shulker_box", 1));
        store.get_mut(&hopper).unwrap().slots[1] =
            Some(Stack::new("minecraft:stone", 1));
        store.get_or_create(ContainerKind::ShulkerBox, below);
        assert!(store.tick_hopper(hopper, &cap));
        assert_eq!(store.get(&below).unwrap().slots[0]
            .as_ref().unwrap().name, "minecraft:stone");
        let mut store = ContainerStore::new();
        store.get_or_create(ContainerKind::Hopper, hopper)
            .slots[0] = Some(Stack::new("minecraft:stone", 1));
        store.get_or_create(ContainerKind::Chest, below);
        for _ in 0..20 {
            assert!(!store.tick_hopper_locked(hopper, true, &cap));
        }
        assert!(store.get(&below).unwrap().is_empty());
        // Crafter insertion spreads to empty/fewest slots.
        let mut c = BlockEntity::new(ContainerKind::Crafter,
            BlockPos::new(0, 0, 64, 0));
        c.slots[0] = Some(Stack::new("minecraft:stone", 10));
        c.slots[1] = Some(Stack::new("minecraft:stone", 2));
        c.toggle_crafter_slot(2);
        let order = crafter_insert_order(&c);
        assert_eq!(order[0], 3); // first empty enabled
        assert!(!order.contains(&2));
        // Persistence v3 fields round-trip.
        let mut store = ContainerStore::new();
        let pos = BlockPos::new(0, 0, 64, 0);
        let e = store.get_or_create(ContainerKind::BrewingStand, pos);
        e.brew_ticks_left = 123;
        e.brew_ingredient = Some("minecraft:sugar".into());
        e.campfire_timers = [1, 2, 3, 4];
        e.transfer_cooldown = 5;
        e.last_interacted_slot = Some(4);
        let back = ContainerStore::deserialize(&store.serialize());
        let e = back.get(&pos).unwrap();
        assert_eq!(e.brew_ticks_left, 123);
        assert_eq!(e.brew_ingredient.as_deref(),
            Some("minecraft:sugar"));
        assert_eq!(e.campfire_timers, [1, 2, 3, 4]);
        assert_eq!(e.transfer_cooldown, 5);
        assert_eq!(e.last_interacted_slot, Some(4));
        // Viewers saturate.
        let mut chest = BlockEntity::new(ContainerKind::Chest, pos);
        assert_eq!(chest.close_viewer(), 0);
        assert_eq!(chest.open_viewer(), 1);
        assert_eq!(chest.open_viewer(), 2);
        assert!(chest.lid_open());
    }
}

// ---------------------------------------------------------------------------
// 072-wave2-A: lectern/crafter comparator exactness (W33/W95),
// hopper item-entity suction + dropper-into-container plan (W87).
// ---------------------------------------------------------------------------

/// Lectern comparator signal, Bedrock form: the book is shown as
/// two-page spreads, so spreads = ceil(pages/2) and the current
/// spread is page/2 (0-based). Signal =
/// floor(1 + spread/(spreads-1) * 14); a 1-spread book reads 15.
/// `total_pages` 0 = unknown, treated as a 30-page (15-spread)
/// book so every signal step is reachable. Empty lectern = 0 is
/// handled by the caller (no book in slot).
pub fn lectern_comparator(page: u32, total_pages: u32) -> u8 {
    let pages = if total_pages == 0 { 30 } else { total_pages };
    let spreads = pages.div_ceil(2).max(1);
    if spreads <= 1 {
        return 15;
    }
    let spread = (page / 2).min(spreads - 1);
    (1 + (spread * 14) / (spreads - 1)).min(15) as u8
}

/// Crafter comparator signal: count of slots filled OR disabled,
/// 0..=9 raw (not scaled to 15). Each slot counts once.
pub fn crafter_comparator(entity: &BlockEntity) -> u8 {
    let mut n = 0u8;
    for i in 0..9 {
        let filled = entity
            .slots
            .get(i)
            .and_then(|s| s.as_ref())
            .map_or(false, |s| !s.is_empty());
        if filled || entity.is_slot_disabled(i) {
            n += 1;
        }
    }
    n
}

/// Hopper suction of item entities: a hopper pulls item entities
/// whose centre is in the block space above it (and, for a hopper
/// minecart, a wider box — server-side). Returns true when the
/// entity at `item_pos` (feet) is in range of hopper block `pos`.
/// Locked hoppers do not suck (same redstone lock as transfers).
pub fn hopper_can_suck(
    pos: BlockPos,
    item_pos: (f64, f64, f64),
    locked: bool,
) -> bool {
    if locked {
        return false;
    }
    let (x, y, z) = item_pos;
    x >= pos.x as f64 && x < pos.x as f64 + 1.0
        && z >= pos.z as f64 && z < pos.z as f64 + 1.0
        && y >= pos.y as f64 + 0.5 && y < pos.y as f64 + 2.0
}

/// Dropper behaviour: into a container in front it inserts (like a
/// hopper push, sidedness applies); otherwise it ejects the item
/// as an entity. Dispensers never insert. Returns the slot list to
/// insert into, or None to eject.
pub fn dropper_insert_slots(
    front_kind: Option<ContainerKind>,
    item: &str,
) -> Option<Vec<usize>> {
    let kind = front_kind?;
    let slots = hopper_push_slots(kind, item);
    if slots.is_empty() {
        None
    } else {
        Some(slots)
    }
}

#[cfg(test)]
mod tests_072_wave2_containers {
    use super::*;

    #[test]
    fn lectern_bedrock_spreads() {
        // 30-page book: 15 spreads, signals 1..=15 step by spread.
        assert_eq!(lectern_comparator(0, 30), 1);
        assert_eq!(lectern_comparator(1, 30), 1); // same spread
        assert_eq!(lectern_comparator(2, 30), 2);
        assert_eq!(lectern_comparator(28, 30), 15);
        assert_eq!(lectern_comparator(29, 30), 15);
        // 15-page book: only 8 spreads (Bedrock quirk).
        assert_eq!(lectern_comparator(14, 15), 15);
        assert_eq!(lectern_comparator(2, 15), 3);
        // 1-page book reads 15; unknown pages default to 30.
        assert_eq!(lectern_comparator(0, 1), 15);
        assert_eq!(lectern_comparator(0, 0), 1);
        // Through the entity comparator path.
        let pos = BlockPos::new(0, 0, 64, 0);
        let mut lec = BlockEntity::new(ContainerKind::Lectern, pos);
        assert_eq!(lec.comparator_output(&|_| 64), 0);
        lec.slots[0] = Some(Stack::new("minecraft:written_book", 1));
        lec.book_pages = 30;
        lec.page = 14;
        assert_eq!(lec.comparator_output(&|_| 64), 8);
    }

    #[test]
    fn crafter_and_hopper_and_dropper() {
        let pos = BlockPos::new(0, 0, 64, 0);
        let mut c = BlockEntity::new(ContainerKind::Crafter, pos);
        assert_eq!(crafter_comparator(&c), 0);
        c.slots[0] = Some(Stack::new("minecraft:oak_planks", 64));
        c.toggle_crafter_slot(1);
        c.toggle_crafter_slot(2);
        // 1 filled + 2 disabled = 3, stack size irrelevant.
        assert_eq!(crafter_comparator(&c), 3);
        assert_eq!(c.comparator_output(&|_| 64), 3);
        // Hopper suction box.
        assert!(hopper_can_suck(pos, (0.5, 65.0, 0.5), false));
        assert!(!hopper_can_suck(pos, (0.5, 65.0, 0.5), true));
        assert!(!hopper_can_suck(pos, (1.5, 65.0, 0.5), false));
        assert!(!hopper_can_suck(pos, (0.5, 63.0, 0.5), false));
        // Dropper into chest inserts; into air ejects.
        assert!(dropper_insert_slots(
            Some(ContainerKind::Chest),
            "minecraft:stone"
        )
        .is_some());
        assert!(dropper_insert_slots(None, "minecraft:stone").is_none());
        // book_pages survives serialize round-trip.
        let mut store = ContainerStore::new();
        let e = store.get_or_create(ContainerKind::Lectern, pos);
        e.book_pages = 17;
        e.page = 4;
        let back = ContainerStore::deserialize(&store.serialize());
        let e2 = back.get(&pos).unwrap();
        assert_eq!(e2.book_pages, 17);
        assert_eq!(e2.page, 4);
    }
}
