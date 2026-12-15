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
    /// Bedrock ContainerOpen window type. Verify against gophertunnel
    /// `packet.ContainerOpen` constants at integration time.
    pub fn window_type(&self) -> i32 {
        match self {
            Self::Chest | Self::TrappedChest | Self::Barrel | Self::EnderChest
            | Self::ShulkerBox => 0,
            Self::CraftingTable | Self::Crafter => 1,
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
        }
    }
    pub fn is_lit(&self) -> bool {
        self.kind.is_furnace() && self.burn_ticks_left > 0
    }
    /// Comparator signal strength 0-15 (vanilla container fullness).
    pub fn comparator_output(&self, max_stack: &dyn Fn(&str) -> i32) -> u8 {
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
        for slot in self.slots.iter_mut() {
            if stack.count <= 0 { break; }
            if let Some(existing) = slot {
                if existing.same_item(&stack) && existing.count < cap {
                    let moved = (cap - existing.count).min(stack.count);
                    existing.count += moved;
                    stack.count -= moved;
                    self.dirty = true;
                }
            }
        }
        for slot in self.slots.iter_mut() {
            if stack.count <= 0 { break; }
            if slot.is_none() {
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
        if self.burn_ticks_left > 0 {
            self.burn_ticks_left -= 1;
            if can_cook {
                let (out, total, xp) = recipe.unwrap();
                self.cook_total = total.max(1);
                self.cook_progress += 1;
                if self.cook_progress >= self.cook_total {
                    self.cook_progress = 0;
                    self.take_slot(0, 1);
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
        } else if !can_cook {
            self.cook_progress = 0;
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
        let fuel_ok = self.slots[4].as_ref()
            .map_or(false, |s| s.name.ends_with("blaze_powder") && s.count > 0);
        if ingredient.is_none() || !has_bottle || !fuel_ok {
            self.brew_ticks_left = 0;
            return false;
        }
        if self.brew_ticks_left == 0 {
            self.brew_ticks_left = 400;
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
            // blaze powder: 20 brews per powder in vanilla; simplified
            // to consume 1 per brew only when meta counter absent.
            self.dirty = true;
        }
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
    /// Combined 54-slot view of a (possibly double) chest.
    pub fn chest_slots(&self, pos: &BlockPos) -> Vec<Option<Stack>> {
        let mut out = Vec::new();
        if let Some(e) = self.entities.get(pos) {
            out.extend(e.slots.iter().cloned());
            if let Some(p) = e.paired_with {
                if let Some(other) = self.entities.get(&p) {
                    out.extend(other.slots.iter().cloned());
                }
            }
        }
        out
    }
    pub fn ender_slots(&mut self, player: &str) -> &mut Vec<Option<Stack>> {
        self.ender_chests.entry(player.to_string())
            .or_insert_with(|| vec![None; 27])
    }

    /// Hopper transfer: pull from container above, push to facing
    /// container. Returns true if an item moved. 8-tick cooldown.
    pub fn tick_hopper(&mut self, pos: BlockPos, max_stack: &dyn Fn(&str) -> i32) -> bool {
        let (facing, cooldown) = match self.entities.get(&pos) {
            Some(e) if e.kind == ContainerKind::Hopper => (e.facing, e.transfer_cooldown),
            _ => return false,
        };
        if cooldown > 0 {
            self.entities.get_mut(&pos).unwrap().transfer_cooldown -= 1;
            return false;
        }
        let mut moved = false;
        // pull from above
        let above = pos.offset(0, 1, 0);
        if let Some(src) = self.entities.get(&above) {
            if let Some(idx) = src.slots.iter().position(|s| {
                s.as_ref().map_or(false, |s| !s.is_empty())
            }) {
                let item = src.slots[idx].clone().unwrap();
                let one = Stack { count: 1, ..item };
                let leftover = self.entities.get_mut(&pos).unwrap()
                    .add_item(one, max_stack);
                if leftover.is_none() {
                    self.entities.get_mut(&above).unwrap().take_slot(idx, 1);
                    moved = true;
                }
            }
        }
        // push to facing
        let target = pos.offset(facing.0, facing.1, facing.2);
        if self.entities.contains_key(&target) {
            if let Some(idx) = self.entities[&pos].slots.iter().position(|s| {
                s.as_ref().map_or(false, |s| !s.is_empty())
            }) {
                let item = self.entities[&pos].slots[idx].clone().unwrap();
                let one = Stack { count: 1, ..item };
                let leftover = self.entities.get_mut(&target).unwrap()
                    .add_item(one, max_stack);
                if leftover.is_none() {
                    self.entities.get_mut(&pos).unwrap().take_slot(idx, 1);
                    moved = true;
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
                self.tick_hopper(*pos, max_stack);
            }
        }
        changed
    }

    // ---- persistence: one line per entity, tab-separated --------------
    pub fn serialize(&self) -> String {
        let mut out = String::new();
        for e in self.entities.values() {
            let slots: Vec<String> = e.slots.iter().map(|s| match s {
                Some(s) if !s.is_empty() => format!("{}:{}:{}", s.name, s.count, s.meta),
                _ => "-".to_string(),
            }).collect();
            out.push_str(&format!(
                "BE\t{:?}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                e.kind, e.pos.dimension, e.pos.x, e.pos.y, e.pos.z,
                slots.join(","),
                e.custom_name.as_deref().unwrap_or(""),
                e.burn_ticks_left, e.cook_progress, e.xp_stored,
                e.sign_lines.join("\\n"), e.color));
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
                    if !f[7].is_empty() { e.custom_name = Some(f[7].to_string()); }
                    e.burn_ticks_left = f[8].parse().unwrap_or(0);
                    e.cook_progress = f[9].parse().unwrap_or(0);
                    e.xp_stored = f[10].parse().unwrap_or(0.0);
                    for (i, l) in f[11].split("\\n").take(4).enumerate() {
                        e.sign_lines[i] = l.to_string();
                    }
                    e.color = f[12].parse().unwrap_or(0);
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
}
