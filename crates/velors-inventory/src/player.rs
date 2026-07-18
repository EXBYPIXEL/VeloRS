//! The player's inventory set: main storage (with hotbar), armor, offhand,
//! and the cursor (held-by-mouse) stack.
//!
//! Layout follows Bedrock (pmmp `PlayerInventory` + `ArmorInventory`): 36 main
//! slots where 0–8 are the hotbar, four armor slots (helmet→boots), one
//! offhand slot, and the transient cursor stack used during UI drags.

use crate::container::Inventory;
use crate::stack::ItemStack;

/// Main inventory size (hotbar + three rows).
pub const MAIN_SIZE: usize = 36;
/// Hotbar slot count (main slots 0..9).
pub const HOTBAR_SIZE: usize = 9;
/// Armor slot count (helmet, chestplate, leggings, boots).
pub const ARMOR_SIZE: usize = 4;

/// Armor slot indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum ArmorSlot {
    /// Head slot.
    Helmet = 0,
    /// Torso slot.
    Chestplate = 1,
    /// Legs slot.
    Leggings = 2,
    /// Feet slot.
    Boots = 3,
}

/// A player's full inventory set.
#[derive(Debug, Clone)]
pub struct PlayerInventory {
    /// 36-slot main inventory (0–8 hotbar).
    pub main: Inventory,
    /// 4-slot armor inventory.
    pub armor: Inventory,
    /// The offhand stack.
    pub offhand: ItemStack,
    /// The cursor (held) stack during UI interaction.
    pub cursor: ItemStack,
    /// Selected hotbar slot (0–8).
    selected: usize,
}

impl PlayerInventory {
    /// A new, empty player inventory.
    pub fn new() -> Self {
        Self {
            main: Inventory::new(MAIN_SIZE),
            armor: Inventory::new(ARMOR_SIZE),
            offhand: ItemStack::EMPTY,
            cursor: ItemStack::EMPTY,
            selected: 0,
        }
    }

    /// The currently selected hotbar slot index (0–8).
    pub fn selected_slot(&self) -> usize {
        self.selected
    }

    /// Selects a hotbar slot, clamped to the hotbar range.
    pub fn select(&mut self, slot: usize) {
        self.selected = slot.min(HOTBAR_SIZE - 1);
    }

    /// The stack in the player's main hand (selected hotbar slot).
    pub fn held_item(&self) -> &ItemStack {
        static EMPTY: ItemStack = ItemStack::EMPTY;
        self.main.get(self.selected).unwrap_or(&EMPTY)
    }

    /// Sets a specific armor slot.
    pub fn set_armor(&mut self, slot: ArmorSlot, stack: ItemStack) {
        self.armor.set(slot as usize, stack);
    }

    /// Adds a stack to the main inventory (hotbar first, then rows), returning
    /// any leftover — the standard pickup path.
    pub fn add_item(&mut self, stack: ItemStack) -> ItemStack {
        self.main.add(stack)
    }
}

impl Default for PlayerInventory {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_item_tracks_the_selected_slot() {
        let mut inv = PlayerInventory::new();
        inv.main.set(3, ItemStack::of("diamond_sword", 1).unwrap());
        assert!(inv.held_item().is_empty());
        inv.select(3);
        assert_eq!(inv.selected_slot(), 3);
        assert_eq!(
            inv.held_item().id,
            ItemStack::of("diamond_sword", 1).unwrap().id
        );
    }

    #[test]
    fn select_clamps_to_the_hotbar() {
        let mut inv = PlayerInventory::new();
        inv.select(99);
        assert_eq!(inv.selected_slot(), HOTBAR_SIZE - 1);
    }

    #[test]
    fn pickup_fills_the_main_inventory() {
        let mut inv = PlayerInventory::new();
        let leftover = inv.add_item(ItemStack::of("stone", 200).unwrap());
        assert!(leftover.is_empty(), "200 stone fits in 4 slots");
        assert_eq!(
            inv.main.count_matching(&ItemStack::of("stone", 1).unwrap()),
            200
        );
    }

    #[test]
    fn armor_slots_are_addressable() {
        let mut inv = PlayerInventory::new();
        inv.set_armor(ArmorSlot::Helmet, ItemStack::of("iron_helmet", 1).unwrap());
        assert_eq!(
            inv.armor.get(ArmorSlot::Helmet as usize).unwrap().id,
            ItemStack::of("iron_helmet", 1).unwrap().id
        );
        assert!(inv.armor.get(ArmorSlot::Boots as usize).unwrap().is_empty());
    }
}
