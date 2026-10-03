//! Container types (the vanilla inventory UIs) and the [`Inventory`] slot
//! store with vanilla add/stacking behavior.
//!
//! The [`ContainerType`] discriminants are Bedrock's `ContainerType` network
//! ids (pmmp `WindowTypes`); every UI the phase targets is represented so the
//! window-open path and transaction routing exist for each, even where the
//! per-UI *processing* (smelting timers, anvil costs) is filled in
//! progressively.

use crate::stack::ItemStack;

/// Bedrock container/window types (network ids per pmmp `WindowTypes`).
///
/// Every vanilla inventory UI has a variant so [`crate::window`] can open it
/// and route transactions; the numeric value is the on-wire `ContainerType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i8)]
pub enum ContainerType {
    /// Chest, barrel, ender chest, shulker box (generic container).
    Container = 0,
    /// Workbench / crafting table.
    Workbench = 1,
    /// Furnace.
    Furnace = 2,
    /// Enchanting table.
    Enchantment = 3,
    /// Brewing stand.
    BrewingStand = 4,
    /// Anvil.
    Anvil = 5,
    /// Dispenser.
    Dispenser = 6,
    /// Dropper.
    Dropper = 7,
    /// Hopper.
    Hopper = 8,
    /// Cauldron.
    Cauldron = 9,
    /// Minecart with chest.
    MinecartChest = 10,
    /// Minecart with hopper.
    MinecartHopper = 11,
    /// Horse / donkey inventory.
    Horse = 12,
    /// Beacon.
    Beacon = 13,
    /// Structure editor.
    StructureEditor = 14,
    /// Villager / wandering trader trade UI.
    Trade = 15,
    /// Command block.
    CommandBlock = 16,
    /// Jukebox.
    Jukebox = 17,
    /// Armor slots.
    Armor = 18,
    /// Blast furnace.
    BlastFurnace = 27,
    /// Smoker.
    Smoker = 28,
    /// Loom.
    Loom = 24,
    /// Stonecutter.
    Stonecutter = 26,
    /// Grindstone.
    Grindstone = 25,
    /// Cartography table.
    Cartography = 23,
    /// Smithing table.
    Smithing = 33,
}

impl ContainerType {
    /// The number of storage slots a freshly-opened container of this type has.
    /// (The client draws the UI; these are the server-side inventory sizes.)
    // Distinct UIs are enumerated even when their slot counts coincide, so the
    // per-container intent stays readable.
    #[allow(clippy::match_same_arms)]
    pub fn default_slots(self) -> usize {
        match self {
            ContainerType::Container => 27, // single chest; double is two of these
            ContainerType::Dispenser | ContainerType::Dropper => 9,
            ContainerType::Hopper | ContainerType::MinecartHopper => 5,
            ContainerType::Furnace
            | ContainerType::BlastFurnace
            | ContainerType::Smoker
            | ContainerType::BrewingStand => 3,
            ContainerType::Anvil
            | ContainerType::Cartography
            | ContainerType::Grindstone
            | ContainerType::Smithing
            | ContainerType::Enchantment => 2,
            ContainerType::Loom => 4,
            ContainerType::Stonecutter | ContainerType::Beacon => 1,
            ContainerType::Workbench => 10, // 3x3 grid + result
            ContainerType::Armor => 4,
            ContainerType::MinecartChest => 27,
            ContainerType::Horse => 2,
            _ => 0,
        }
    }
}

/// A fixed-size store of item stacks.
///
/// Thread affinity: owned by whichever holder (a player, a block entity) owns
/// the container; not internally synchronized.
#[derive(Debug, Clone)]
pub struct Inventory {
    slots: Vec<ItemStack>,
}

impl Inventory {
    /// A new inventory with `size` empty slots.
    pub fn new(size: usize) -> Self {
        Self {
            slots: vec![ItemStack::EMPTY; size],
        }
    }

    /// Number of slots.
    pub fn size(&self) -> usize {
        self.slots.len()
    }

    /// The stack in `slot`, or `None` if out of range.
    pub fn get(&self, slot: usize) -> Option<&ItemStack> {
        self.slots.get(slot)
    }

    /// Replaces `slot`; returns `false` if out of range.
    pub fn set(&mut self, slot: usize, stack: ItemStack) -> bool {
        match self.slots.get_mut(slot) {
            Some(existing) => {
                *existing = stack;
                true
            }
            None => false,
        }
    }

    /// Mutable access to a slot (in-range only), for the transaction engine.
    pub(crate) fn slot_mut(&mut self, slot: usize) -> &mut ItemStack {
        &mut self.slots[slot]
    }

    /// Takes the stack out of `slot`, leaving it empty.
    pub fn take(&mut self, slot: usize) -> ItemStack {
        match self.slots.get_mut(slot) {
            Some(existing) => std::mem::replace(existing, ItemStack::EMPTY),
            None => ItemStack::EMPTY,
        }
    }

    /// All slots (for serialization / syncing).
    pub fn slots(&self) -> &[ItemStack] {
        &self.slots
    }

    /// True when every slot is empty.
    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(ItemStack::is_empty)
    }

    /// Adds a stack, merging into matching stacks first (vanilla behavior),
    /// then filling empty slots. Returns any leftover that did not fit.
    pub fn add(&mut self, mut stack: ItemStack) -> ItemStack {
        if stack.is_empty() {
            return ItemStack::EMPTY;
        }
        // First pass: top up existing matching stacks with room.
        for existing in &mut self.slots {
            if existing.can_stack_with(&stack) && existing.count < existing.max_stack() {
                existing.merge_from(&mut stack);
                if stack.is_empty() {
                    return ItemStack::EMPTY;
                }
            }
        }
        // Second pass: drop into empty slots.
        for existing in &mut self.slots {
            if existing.is_empty() {
                existing.merge_from(&mut stack);
                if stack.is_empty() {
                    return ItemStack::EMPTY;
                }
            }
        }
        stack
    }

    /// The first slot holding a stack that matches `probe` (id + meta + tag)
    /// with room to accept more, or the first empty slot, or `None` if full.
    pub fn first_fit(&self, probe: &ItemStack) -> Option<usize> {
        self.slots
            .iter()
            .position(|s| s.can_stack_with(probe) && s.count < s.max_stack())
            .or_else(|| self.slots.iter().position(ItemStack::is_empty))
    }

    /// Total count of items matching `probe` across all slots.
    pub fn count_matching(&self, probe: &ItemStack) -> u32 {
        self.slots
            .iter()
            .filter(|s| s.can_stack_with(probe))
            .map(|s| u32::from(s.count))
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_merges_then_fills_empties() {
        let mut inv = Inventory::new(3);
        assert!(inv.add(ItemStack::of("stone", 40).unwrap()).is_empty());
        // Second add tops up slot 0 (to 64) then spills into slot 1.
        assert!(inv.add(ItemStack::of("stone", 40).unwrap()).is_empty());
        assert_eq!(inv.get(0).unwrap().count, 64);
        assert_eq!(inv.get(1).unwrap().count, 16);
        assert!(inv.get(2).unwrap().is_empty());
    }

    #[test]
    fn add_returns_overflow_when_full() {
        let mut inv = Inventory::new(1);
        let leftover = inv.add(ItemStack::of("stone", 100).unwrap());
        assert_eq!(inv.get(0).unwrap().count, 64);
        assert_eq!(leftover.count, 36);
    }

    #[test]
    fn take_and_set_bounds() {
        let mut inv = Inventory::new(2);
        assert!(inv.set(0, ItemStack::of("dirt", 5).unwrap()));
        assert!(!inv.set(9, ItemStack::of("dirt", 5).unwrap()));
        let taken = inv.take(0);
        assert_eq!(taken.count, 5);
        assert!(inv.get(0).unwrap().is_empty());
    }

    #[test]
    fn counting_and_first_fit() {
        let mut inv = Inventory::new(4);
        inv.set(0, ItemStack::of("stone", 64).unwrap());
        inv.set(1, ItemStack::of("stone", 10).unwrap());
        let probe = ItemStack::of("stone", 1).unwrap();
        assert_eq!(inv.count_matching(&probe), 74);
        // slot 0 is full, slot 1 has room -> first_fit is 1.
        assert_eq!(inv.first_fit(&probe), Some(1));
    }

    #[test]
    fn container_slot_sizes() {
        assert_eq!(ContainerType::Container.default_slots(), 27);
        assert_eq!(ContainerType::Hopper.default_slots(), 5);
        assert_eq!(ContainerType::Furnace.default_slots(), 3);
        assert_eq!(ContainerType::Anvil.default_slots(), 2);
        assert_eq!(ContainerType::Workbench.default_slots(), 10);
    }
}
