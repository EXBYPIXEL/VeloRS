//! Player inventory storage and selection. Equipment is shared with its entity;
//! stack references preserve aliases across inventories and external callers.
//! Pickup, ticking, menus and persistence are implemented separately.
use crate::item_stack_refs::{ItemStacks, StackRef};
use horizon_core::equipment_slot::EquipmentSlot;
use std::{cell::RefCell, rc::Rc};
// Sized from the slot owner's cardinality, not a restated 8: if
// `EquipmentSlot::ALL` ever gains a slot, a literal-sized array
// would panic on `slot as usize` indexing in `get`/`set` for the
// new ordinal instead of holding it (the same derivation
// horizon-items::equipment already applies to its storage).
const EQUIPMENT_SLOT_COUNT: usize = EquipmentSlot::ALL.len();
type EquipmentItems<I, K, V> = [Option<StackRef<I, K, V>>; EQUIPMENT_SLOT_COUNT];
#[derive(Debug)]
pub struct EntityEquipment<I, K, V> {
    items: Rc<RefCell<EquipmentItems<I, K, V>>>,
    empty: StackRef<I, K, V>,
}
impl<I, K, V> Clone for EntityEquipment<I, K, V> {
    fn clone(&self) -> Self {
        Self {
            items: self.items.clone(),
            empty: self.empty.clone(),
        }
    }
}
impl<I, K, V> EntityEquipment<I, K, V> {
    pub fn new(empty: StackRef<I, K, V>) -> Self {
        Self {
            items: Rc::new(RefCell::new(std::array::from_fn(|_| None))),
            empty,
        }
    }
    pub fn get(&self, slot: EquipmentSlot) -> StackRef<I, K, V> {
        self.items.borrow()[slot as usize]
            .clone()
            .unwrap_or_else(|| self.empty.clone())
    }
    pub fn set(&self, slot: EquipmentSlot, stack: StackRef<I, K, V>) -> StackRef<I, K, V> {
        self.items.borrow_mut()[slot as usize]
            .replace(stack)
            .unwrap_or_else(|| self.empty.clone())
    }
    /// Native clear preserves which enum-map entries have been populated.
    pub fn clear(&self) {
        for s in self.items.borrow_mut().iter_mut().flatten() {
            *s = self.empty.clone();
        }
    }
    pub fn entries(&self) -> Vec<(EquipmentSlot, StackRef<I, K, V>)> {
        let items = self.items.borrow();
        EquipmentSlot::ALL
            .into_iter()
            .filter_map(|s| items[s as usize].clone().map(|v| (s, v)))
            .collect()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InventoryError {
    Index,
    Selection,
}
pub trait InventoryRules<I, K, V> {
    fn is_enchanted(&self, stack: &StackRef<I, K, V>) -> bool;
    fn is_damaged(&self, stack: &StackRef<I, K, V>) -> bool;
    fn has_custom_name(&self, stack: &StackRef<I, K, V>) -> bool;
}
#[derive(Debug)]
pub struct PlayerInventory<I, K, V> {
    items: [StackRef<I, K, V>; 36],
    equipment: EntityEquipment<I, K, V>,
    stacks: ItemStacks<I, K, V>,
    selected: usize,
    pub times_changed: i32,
}
impl<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq> PlayerInventory<I, K, V> {
    pub fn new(stacks: ItemStacks<I, K, V>, equipment: EntityEquipment<I, K, V>) -> Self {
        Self {
            items: std::array::from_fn(|_| stacks.empty()),
            equipment,
            stacks,
            selected: 0,
            times_changed: 0,
        }
    }
    pub(crate) fn stacks(&self) -> &ItemStacks<I, K, V> {
        &self.stacks
    }
    pub(crate) fn set_non_equipment(
        &mut self,
        index: i32,
        stack: StackRef<I, K, V>,
    ) -> Result<(), InventoryError> {
        let index = usize::try_from(index)
            .ok()
            .filter(|i| *i < 36)
            .ok_or(InventoryError::Index)?;
        self.items[index] = stack;
        Ok(())
    }
    pub fn items(&self) -> &[StackRef<I, K, V>; 36] {
        &self.items
    }
    pub fn equipment(&self) -> &EntityEquipment<I, K, V> {
        &self.equipment
    }
    pub fn selected(&self) -> usize {
        self.selected
    }
    pub fn set_selected(&mut self, selected: i32) -> Result<(), InventoryError> {
        if !(0..9).contains(&selected) {
            return Err(InventoryError::Selection);
        }
        self.selected = selected as usize;
        Ok(())
    }
    pub fn selected_item(&self) -> StackRef<I, K, V> {
        self.items[self.selected].clone()
    }
    pub fn set_selected_item(&mut self, stack: StackRef<I, K, V>) -> StackRef<I, K, V> {
        std::mem::replace(&mut self.items[self.selected], stack)
    }
    pub fn get(&self, index: i32) -> Result<StackRef<I, K, V>, InventoryError> {
        if index < 0 {
            return Err(InventoryError::Index);
        }
        Ok(if index < 36 {
            self.items[index as usize].clone()
        } else {
            EquipmentSlot::from_inventory_slot(index)
                .map_or_else(|| self.stacks.empty(), |s| self.equipment.get(s))
        })
    }
    pub fn set(&mut self, index: i32, stack: StackRef<I, K, V>) -> Result<(), InventoryError> {
        if index < 0 {
            return Err(InventoryError::Index);
        }
        if index < 36 {
            self.items[index as usize] = stack;
        } else if let Some(s) = EquipmentSlot::from_inventory_slot(index) {
            self.equipment.set(s, stack);
        }
        Ok(())
    }
    pub fn remove(&mut self, index: i32, amount: i32) -> StackRef<I, K, V> {
        // Horizon `removeItem` splits only for a positive amount, in
        // equipment slots (36..=42) as in storage: a non-positive
        // amount is canonical EMPTY and leaves the source untouched.
        // Guarding storage alone let equipment removal fall through
        // to a zero split -- a distinct count-0 copy carrying the
        // worn stack's components, which a caller could then place
        // as a ghost stack instead of receiving EMPTY.
        if index < 0 || amount <= 0 {
            return self.stacks.empty();
        }
        let s = self.get(index).expect("nonnegative index");
        if s.read().is_empty() {
            return self.stacks.empty();
        }
        let removed = self.stacks.split(&s, amount);
        // Horizon `removeItem` calls `setChanged()` when the removal
        // is non-empty: `times_changed` is the signal a caller
        // compares to decide the inventory needs resyncing (e.g.
        // after a drop via `remove_selected`). Splitting without
        // bumping it left the counter unchanged, so such a caller
        // saw no change and never resynced the drained slot. Empty
        // and non-positive removals above return before this, as
        // in Horizon, and do not bump it.
        if !removed.read().is_empty() {
            self.changed();
        }
        removed
    }
    pub fn remove_no_update(&mut self, index: i32) -> Result<StackRef<I, K, V>, InventoryError> {
        if index < 0 {
            return Err(InventoryError::Index);
        }
        // An empty slot yields canonical EMPTY, untouched, as in
        // Horizon's `ContainerHelper.removeItem` (and this crate's
        // `SimpleContainer::remove_no_update`): handing back the
        // stored count-0 ghost would let a caller grow it and
        // resurrect an item the slot no longer holds, and clearing
        // an unset equipment slot through `set` would fabricate an
        // entry observable via `entries()`.
        if self.get(index).expect("nonnegative index").read().is_empty() {
            return Ok(self.stacks.empty());
        }
        Ok(if index < 36 {
            std::mem::replace(&mut self.items[index as usize], self.stacks.empty())
        } else {
            EquipmentSlot::from_inventory_slot(index).map_or_else(
                || self.stacks.empty(),
                |s| self.equipment.set(s, self.stacks.empty()),
            )
        })
    }
    /// The native Map.of equipment iteration order varies by JVM. The caller
    /// supplies its pinned runtime order when reference aliases span equipment.
    pub fn remove_reference(
        &mut self,
        stack: &StackRef<I, K, V>,
        equipment_order: &[EquipmentSlot; 7],
    ) {
        // The equipment-order scan never addresses the map's
        // MainHand entry: for a player the selected hotbar cell
        // is the main-hand owner, so a non-empty MainHand entry
        // is a stale phantom duplicate (the same one
        // `replace_with` clears). Removing the stack it aliases
        // cleared storage and the ordered equipment alias but
        // left the phantom behind, so direct
        // `equipment().get(MainHand)`/`entries()` readers still
        // saw a stack already removed. Only a phantom aliasing
        // the stack being removed clears, though: clearing any
        // non-empty phantom deleted an unrelated stack when a
        // different reference (or canonical EMPTY) was removed.
        // An absent entry is left untouched, so none is
        // fabricated.
        let phantom_aliases = self.equipment.items.borrow()
            [EquipmentSlot::MainHand as usize]
            .as_ref()
            .is_some_and(|s| s.same_reference(stack));
        if phantom_aliases {
            self.equipment
                .set(EquipmentSlot::MainHand, self.stacks.empty());
        }
        // Horizon `removeItem(stack)` breaks out of each
        // compartment scan separately rather than returning: the
        // same reference aliased into both storage and equipment
        // is cleared from both (one slot per compartment), so
        // returning after the storage hit left the worn alias
        // behind as a duplicate of a stack already removed.
        for s in &mut self.items {
            if s.same_reference(stack) {
                *s = self.stacks.empty();
                break;
            }
        }
        for slot in equipment_order {
            // Populated entries only: `get` reads an unset slot as
            // canonical EMPTY, so matching through it would let
            // `remove_reference(empty)` fabricate an entry in the
            // first unset slot (observable via `entries()`) instead
            // of removing nothing. Native iteration walks the
            // enum map's populated entries only.
            let populated = self.equipment.items.borrow()[*slot as usize]
                .as_ref()
                .is_some_and(|s| s.same_reference(stack));
            if populated {
                self.equipment.set(*slot, self.stacks.empty());
                return;
            }
        }
    }
    pub fn free_slot(&self) -> i32 {
        self.items
            .iter()
            .position(|s| s.read().is_empty())
            .map_or(-1, |i| i as i32)
    }
    pub fn find_matching(&self, stack: &StackRef<I, K, V>) -> i32 {
        // An empty search stack -- canonical EMPTY or a count-0
        // ghost still carrying an item/components -- matches
        // nothing, as in Horizon: without the guard a ghost could
        // match a real stack of its item. The needle is also read
        // once instead of once per occupied cell.
        let needle = stack.read();
        if needle.is_empty() {
            return -1;
        }
        self.items
            .iter()
            .position(|s| {
                let s = s.read();
                !s.is_empty() && needle.same_item_components(&s)
            })
            .map_or(-1, |i| i as i32)
    }
    pub fn contains(&self, stack: &StackRef<I, K, V>) -> bool {
        // Empty/ghost search stack matches nothing (see
        // `find_matching`). Storage cells are scanned in place:
        // routing them through `get` cloned every `StackRef`
        // (and re-read the needle) just to inspect it; only the
        // equipment slots still go through `get`, in the same
        // 36..43 order and with the same short-circuit.
        let needle = stack.read();
        if needle.is_empty() {
            return false;
        }
        let matches = |s: &StackRef<I, K, V>| {
            let s = s.read();
            !s.is_empty() && s.same_item_components(&needle)
        };
        self.items.iter().any(|s| matches(s))
            || (36..43).any(|i| matches(&self.get(i).expect("valid slot")))
    }
    pub fn count_item(&self, item: I) -> i32 {
        // Single owner: `plain_count_item` (the live Bedrock caller
        // delegates there too); only cell facts are gathered here, so
        // the total cannot drift from the plain form. The restated
        // fold this replaces wrapped on overflow -- two max-count
        // stacks totalled negative -- where the plain scan saturates.
        // Storage facts are gathered in place instead of cloning
        // each cell through `get`; cell order is unchanged
        // (storage, then equipment 36..43).
        plain_count_item(
            self.items
                .iter()
                .map(|s| {
                    let s = s.read();
                    (s.item() == item, s.count())
                })
                .chain((36..43).map(|i| {
                    let s = self.get(i).expect("valid slot");
                    let s = s.read();
                    (s.item() == item, s.count())
                })),
        )
    }
    pub fn suitable_hotbar<R: InventoryRules<I, K, V>>(&self, rules: &R) -> usize {
        // Single owner: `plain_suitable_hotbar` (the live Bedrock
        // caller delegates there too); only cell facts are gathered
        // here, so the scan cannot drift from the plain form.
        // Enchantment facts are gathered only when no hotbar cell
        // is empty, as before: the plain scan returns an empty
        // cell without consulting them, so `rules` is never asked
        // about a stack the empty scan would have skipped.
        let empty = std::array::from_fn(|i| self.items[i].read().is_empty());
        let enchanted = if empty.contains(&true) {
            [true; 9]
        } else {
            std::array::from_fn(|i| rules.is_enchanted(&self.items[i]))
        };
        plain_suitable_hotbar(self.selected, empty, enchanted)
    }
    pub fn find_crafting<R: InventoryRules<I, K, V>>(
        &self,
        item: I,
        stack: &StackRef<I, K, V>,
        rules: &R,
    ) -> i32 {
        self.items
            .iter()
            .position(|s| {
                !s.read().is_empty()
                    && s.read().item() == item
                    && !rules.is_damaged(s)
                    && !rules.is_enchanted(s)
                    && !rules.has_custom_name(s)
                    && (stack.read().is_empty() || stack.read().same_item_components(&s.read()))
            })
            .map_or(-1, |i| i as i32)
    }
    pub fn add_and_pick<R: InventoryRules<I, K, V>>(
        &mut self,
        stack: StackRef<I, K, V>,
        rules: &R,
    ) {
        self.selected = self.suitable_hotbar(rules);
        if !self.items[self.selected].read().is_empty() {
            let free = self.free_slot();
            if free >= 0 {
                self.items[free as usize] = self.items[self.selected].clone();
            }
        }
        self.items[self.selected] = stack;
    }
    pub fn pick_slot<R: InventoryRules<I, K, V>>(
        &mut self,
        index: i32,
        rules: &R,
    ) -> Result<(), InventoryError> {
        self.selected = self.suitable_hotbar(rules);
        // Selection changes even when the following list access fails.
        let index = usize::try_from(index)
            .ok()
            .filter(|i| *i < 36)
            .ok_or(InventoryError::Index)?;
        self.items.swap(self.selected, index);
        Ok(())
    }
    pub fn remove_selected(&mut self, all: bool) -> StackRef<I, K, V> {
        let s = self.selected_item();
        if s.read().is_empty() {
            return self.stacks.empty();
        }
        let amount = if all { s.read().count() } else { 1 };
        self.remove(self.selected as i32, amount)
    }
    pub fn changed(&mut self) {
        self.times_changed = self.times_changed.wrapping_add(1);
    }
    pub fn clear(&mut self) {
        self.items.fill(self.stacks.empty());
        self.equipment.clear();
    }
    pub fn is_empty(&self) -> bool {
        // Storage scanned in place (no per-cell `get` clone);
        // equipment keeps the 36..43 `get` order, and `&&`
        // preserves the original short-circuit on the first
        // non-empty cell.
        self.items.iter().all(|s| s.read().is_empty())
            && (36..43).all(|i| self.get(i).expect("valid slot").read().is_empty())
    }
    pub fn replace_self(&mut self) {
        for i in 0..43 {
            // Unset equipment slots stay unset: `get` reads one as
            // canonical EMPTY, so routing it through `set` would
            // fabricate a populated entry (observable via
            // `entries()`) where the enum map had none -- the same
            // populated-preservation `clear`/`remove_no_update`
            // maintain. A self-replace is the identity, entries
            // included.
            if let Some(slot) = EquipmentSlot::from_inventory_slot(i) {
                if self.equipment.items.borrow()[slot as usize].is_none() {
                    continue;
                }
            }
            self.set(i, self.get(i).expect("valid slot"))
                .expect("valid slot");
        }
    }
    pub fn replace_with(&mut self, other: &Self) {
        // The 0..43 copy never addresses the equipment map's
        // MainHand entry: for a player the selected hotbar cell
        // (copied below) is the main-hand owner, so a non-empty
        // MainHand map entry here is a stale phantom duplicate
        // (the same one `player_equipment::set` clears on any
        // equip write, and `clear` clears here). Leaving it let
        // a full replace with a fresh inventory keep a stack the
        // replaced inventory no longer holds, observable via
        // `equipment().get(MainHand)`/`entries()`. An absent or
        // empty entry is left untouched, so none is fabricated.
        if !self
            .equipment
            .get(EquipmentSlot::MainHand)
            .read()
            .is_empty()
        {
            self.equipment
                .set(EquipmentSlot::MainHand, self.stacks.empty());
        }
        for i in 0..43 {
            if let Some(slot) = EquipmentSlot::from_inventory_slot(i) {
                let other_populated =
                    other.equipment.items.borrow()[slot as usize].is_some();
                if !other_populated {
                    // Source slot unset: a worn stack here must
                    // still clear, but an unset slot here must not
                    // gain a fabricated empty entry from the copy
                    // (see `replace_self`).
                    if self.equipment.items.borrow()[slot as usize].is_some() {
                        self.equipment.set(slot, self.stacks.empty());
                    }
                    continue;
                }
            }
            self.set(i, other.get(i).expect("valid slot"))
                .expect("valid slot");
        }
        self.selected = other.selected;
    }
}

/// Bedrock plain-data harmonization: the live Bedrock inventory stores
/// `Option<ItemStack>` cells plus side-tables, not `StackRef`s, so the
/// Horizon decisions above are exposed over plain cell facts. These are
/// the single owners; `src/inventory.rs` delegates instead of keeping
/// local copies of the scans.
///
/// `PlayerInventory::suitable_hotbar` over hotbar facts: first empty
/// slot scanning from `selected`, else first unenchanted, else selected.
pub fn plain_suitable_hotbar(selected: usize, empty: [bool; 9], enchanted: [bool; 9]) -> usize {
    let selected = selected % 9;
    for delta in 0..9 {
        let i = (selected + delta) % 9;
        if empty[i] {
            return i;
        }
    }
    for delta in 0..9 {
        let i = (selected + delta) % 9;
        if !enchanted[i] {
            return i;
        }
    }
    selected
}

/// `PlayerInventory::count_item` over `(matches, count)` cells in
/// inventory+equipment order. Bedrock harmonization: ghost cells
/// (count <= 0) hold nothing and the total saturates instead of
/// wrapping, matching the live Bedrock boundary's prior semantics.
pub fn plain_count_item(cells: impl IntoIterator<Item = (bool, i32)>) -> i32 {
    cells
        .into_iter()
        .filter(|(matches, _)| *matches)
        .map(|(_, count)| count.max(0))
        .fold(0i32, |acc, c| acc.saturating_add(c))
}

#[cfg(test)]
mod plain_tests {
    use super::{plain_count_item, plain_suitable_hotbar};

    #[test]
    fn suitable_hotbar_scans_empty_then_unenchanted_from_selected() {
        let mut empty = [false; 9];
        empty[4] = true;
        assert_eq!(plain_suitable_hotbar(3, empty, [true; 9]), 4);
        // Wrap-around scan from selected.
        empty = [false; 9];
        empty[1] = true;
        assert_eq!(plain_suitable_hotbar(7, empty, [false; 9]), 1);
        // No empty: first unenchanted from selected.
        let mut enchanted = [true; 9];
        enchanted[5] = false;
        assert_eq!(plain_suitable_hotbar(3, [false; 9], enchanted), 5);
        // All enchanted: selected itself (mod 9).
        assert_eq!(plain_suitable_hotbar(12, [false; 9], [true; 9]), 3);
    }

    #[test]
    fn remove_non_positive_amount_is_canonical_empty_everywhere() {
        use crate::{
            component_patch::Prototype,
            item_stack_refs::ItemStacks,
            player_inventory::{EntityEquipment, PlayerInventory},
        };
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        // Storage slot 0 and head equipment slot 39 alike.
        inv.set(0, stacks.create(7, 10, Prototype::new([(1, 10)])))
            .expect("storage slot");
        inv.set(39, stacks.create(8, 1, Prototype::new([(1, 10)])))
            .expect("equipment slot");
        for index in [0, 39] {
            for amount in [0, -3] {
                let removed = inv.remove(index, amount);
                assert!(removed.same_reference(&stacks.empty()));
            }
        }
        // Sources untouched by the non-positive removals.
        assert_eq!(inv.get(0).expect("slot 0").read().count(), 10);
        assert_eq!(inv.get(39).expect("slot 39").read().count(), 1);
        // Positive equipment removal still splits the worn stack.
        let part = inv.remove(39, 1);
        assert_eq!(part.read().count(), 1);
        assert!(inv.get(39).expect("slot 39").read().is_empty());
    }

    #[test]
    fn remove_reference_empty_does_not_populate_equipment() {
        use crate::{
            component_patch::Prototype,
            item_stack_refs::ItemStacks,
            player_inventory::{EntityEquipment, PlayerInventory},
        };
        use horizon_core::equipment_slot::EquipmentSlot;
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        // No empty storage cell for the empty reference to match.
        for i in 0..36 {
            inv.set(i, stacks.create(7, 1, Prototype::new([])))
                .expect("storage slot");
        }
        let order = [
            EquipmentSlot::OffHand,
            EquipmentSlot::Feet,
            EquipmentSlot::Legs,
            EquipmentSlot::Chest,
            EquipmentSlot::Head,
            EquipmentSlot::Body,
            EquipmentSlot::Saddle,
        ];
        inv.remove_reference(&stacks.empty(), &order);
        assert!(inv.equipment().entries().is_empty());
        // A populated equipment alias is still removed in place.
        let helmet = stacks.create(8, 1, Prototype::new([]));
        inv.set(39, helmet.clone()).expect("head slot");
        inv.remove_reference(&helmet, &order);
        assert!(inv.get(39).expect("head slot").read().is_empty());
        assert_eq!(inv.equipment().entries().len(), 1);
    }

    #[test]
    fn remove_reference_clears_one_alias_per_compartment() {
        use crate::{
            component_patch::Prototype,
            item_stack_refs::ItemStacks,
            player_inventory::{EntityEquipment, PlayerInventory},
        };
        use horizon_core::equipment_slot::EquipmentSlot;
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        // The same reference aliased into two storage slots and
        // the head slot: Horizon breaks each compartment scan
        // separately, so the first storage alias and the worn
        // alias clear while the second storage alias stays.
        let helmet = stacks.create(8, 1, Prototype::new([]));
        inv.set(0, helmet.clone()).expect("storage slot");
        inv.set(1, helmet.clone()).expect("storage slot");
        inv.set(39, helmet.clone()).expect("head slot");
        let order = [
            EquipmentSlot::OffHand,
            EquipmentSlot::Feet,
            EquipmentSlot::Legs,
            EquipmentSlot::Chest,
            EquipmentSlot::Head,
            EquipmentSlot::Body,
            EquipmentSlot::Saddle,
        ];
        inv.remove_reference(&helmet, &order);
        assert!(inv.get(0).expect("slot 0").read().is_empty());
        assert!(inv.get(1).expect("slot 1").same_reference(&helmet));
        assert!(inv.get(39).expect("head slot").read().is_empty());
    }

    #[test]
    fn suitable_hotbar_method_matches_plain_scan() {
        use crate::{
            component_patch::Prototype,
            item_stack_refs::{ItemStacks, StackRef},
            player_inventory::{EntityEquipment, InventoryRules, PlayerInventory},
        };
        struct Rules;
        impl InventoryRules<u32, u8, i64> for Rules {
            fn is_enchanted(&self, stack: &StackRef<u32, u8, i64>) -> bool {
                stack.read().item() == 9
            }
            fn is_damaged(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
            fn has_custom_name(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
        }
        struct PanicRules;
        impl InventoryRules<u32, u8, i64> for PanicRules {
            fn is_enchanted(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                panic!("empty scan must not consult enchantment rules")
            }
            fn is_damaged(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
            fn has_custom_name(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
        }
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        inv.set_selected(3).expect("selected");
        for i in 0..9 {
            if i != 5 {
                inv.set(i, stacks.create(9, 1, Prototype::new([])))
                    .expect("hotbar slot");
            }
        }
        // First empty from selected, rules untouched.
        assert_eq!(inv.suitable_hotbar(&PanicRules), 5);
        // No empty: first unenchanted from selected.
        inv.set(5, stacks.create(7, 1, Prototype::new([])))
            .expect("hotbar slot");
        assert_eq!(inv.suitable_hotbar(&Rules), 5);
        // All enchanted: selected itself.
        inv.set(5, stacks.create(9, 1, Prototype::new([])))
            .expect("hotbar slot");
        assert_eq!(inv.suitable_hotbar(&Rules), 3);
    }

    #[test]
    fn count_item_method_matches_plain_scan() {
        use crate::{
            component_patch::Prototype,
            item_stack_refs::ItemStacks,
            player_inventory::{EntityEquipment, PlayerInventory},
        };
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        // Ghost (count <= 0) holds nothing; storage + equipment sum.
        inv.set(0, stacks.create(7, -5, Prototype::new([])))
            .expect("storage slot");
        inv.set(1, stacks.create(7, 10, Prototype::new([])))
            .expect("storage slot");
        inv.set(39, stacks.create(7, 2, Prototype::new([])))
            .expect("equipment slot");
        inv.set(2, stacks.create(8, 64, Prototype::new([])))
            .expect("storage slot");
        assert_eq!(inv.count_item(7), 12);
        // Overflow saturates like the plain scan instead of wrapping
        // negative (the restated fold returned -2 here).
        inv.set(1, stacks.create(7, i32::MAX, Prototype::new([])))
            .expect("storage slot");
        inv.set(39, stacks.create(7, i32::MAX, Prototype::new([])))
            .expect("equipment slot");
        assert_eq!(inv.count_item(7), i32::MAX);
    }

    #[test]
    fn count_item_clamps_ghosts_and_saturates() {
        assert_eq!(
            plain_count_item([(true, 64), (false, 64), (true, -5), (true, 2)]),
            66
        );
        assert_eq!(
            plain_count_item([(true, i32::MAX), (true, i32::MAX)]),
            i32::MAX
        );
    }

    #[test]
    fn equipment_holds_every_slot_in_all() {
        use crate::{
            component_patch::Prototype, item_stack_refs::ItemStacks,
            player_inventory::EntityEquipment,
        };
        use horizon_core::equipment_slot::EquipmentSlot;
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let equipment = EntityEquipment::new(stacks.empty());
        for (i, slot) in EquipmentSlot::ALL.into_iter().enumerate() {
            let stack = stacks.create(7, i as i32 + 1, Prototype::new([]));
            equipment.set(slot, stack.clone());
            assert!(equipment.get(slot).same_reference(&stack));
        }
        assert_eq!(equipment.entries().len(), EquipmentSlot::ALL.len());
    }

    #[test]
    fn remove_no_update_empty_slot_is_canonical_and_untouched() {
        use crate::{
            component_patch::Prototype,
            item_stack_refs::ItemStacks,
            player_inventory::{EntityEquipment, PlayerInventory},
        };
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        // Count-0 ghost in storage (e.g. left by removing the whole
        // stack): removal must return canonical EMPTY, not the
        // resurrectable ghost, and leave the slot as it was.
        let ghost = stacks.create(7, 0, Prototype::new([]));
        inv.set(0, ghost.clone()).expect("storage slot");
        let removed = inv.remove_no_update(0).expect("storage slot");
        assert!(removed.same_reference(&stacks.empty()));
        assert!(inv.get(0).expect("slot 0").same_reference(&ghost));
        // Unset equipment slot: canonical EMPTY, no fabricated entry.
        let removed = inv.remove_no_update(39).expect("equipment slot");
        assert!(removed.same_reference(&stacks.empty()));
        assert!(inv.equipment().entries().is_empty());
        // Non-empty slots still hand back their stack and clear.
        let helmet = stacks.create(8, 1, Prototype::new([]));
        inv.set(1, stacks.create(7, 3, Prototype::new([])))
            .expect("storage slot");
        inv.set(39, helmet.clone()).expect("head slot");
        assert_eq!(
            inv.remove_no_update(1).expect("storage slot").read().count(),
            3
        );
        assert!(inv
            .remove_no_update(39)
            .expect("head slot")
            .same_reference(&helmet));
        assert!(inv.get(1).expect("slot 1").read().is_empty());
        assert!(inv.get(39).expect("slot 39").read().is_empty());
    }

    #[test]
    fn remove_non_empty_bumps_times_changed_once() {
        use crate::{
            component_patch::Prototype,
            item_stack_refs::ItemStacks,
            player_inventory::{EntityEquipment, PlayerInventory},
        };
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        inv.set(0, stacks.create(7, 10, Prototype::new([])))
            .expect("storage slot");
        inv.set(39, stacks.create(8, 1, Prototype::new([])))
            .expect("equipment slot");
        assert_eq!(inv.times_changed, 0);
        // Non-empty removals bump the counter, storage and
        // equipment alike (Horizon `removeItem` -> `setChanged()`).
        assert_eq!(inv.remove(0, 3).read().count(), 3);
        assert_eq!(inv.times_changed, 1);
        assert_eq!(inv.remove(39, 1).read().count(), 1);
        assert_eq!(inv.times_changed, 2);
        // Empty, non-positive and out-of-range removals do not.
        assert!(inv.remove(39, 1).read().is_empty());
        assert!(inv.remove(0, 0).read().is_empty());
        assert!(inv.remove(-1, 1).read().is_empty());
        assert_eq!(inv.times_changed, 2);
        // `remove_selected` routes through `remove`, so a drop
        // bumps it too.
        assert_eq!(inv.remove_selected(false).read().count(), 1);
        assert_eq!(inv.times_changed, 3);
    }

    #[test]
    fn replace_preserves_unset_equipment_entries() {
        use crate::{
            component_patch::Prototype,
            item_stack_refs::ItemStacks,
            player_inventory::{EntityEquipment, PlayerInventory},
        };
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        // Self-replace is the identity, populated-ness included:
        // no fabricated empty equipment entries.
        inv.replace_self();
        assert!(inv.equipment().entries().is_empty());
        // Copying a fresh inventory likewise fabricates none, and
        // still copies storage and selection.
        let mut other = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        other.set(0, stacks.create(7, 3, Prototype::new([])))
            .expect("storage slot");
        other.set_selected(4).expect("selected");
        inv.replace_with(&other);
        assert!(inv.equipment().entries().is_empty());
        assert_eq!(inv.get(0).expect("slot 0").read().count(), 3);
        assert_eq!(inv.selected(), 4);
        // A populated source slot copies its alias; a worn stack
        // whose source slot is unset still clears (its entry was
        // already populated, so it stays, holding EMPTY).
        let helmet = stacks.create(8, 1, Prototype::new([]));
        other.set(39, helmet.clone()).expect("head slot");
        inv.replace_with(&other);
        assert!(inv.get(39).expect("head slot").same_reference(&helmet));
        assert_eq!(inv.equipment().entries().len(), 1);
        let fresh = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        inv.replace_with(&fresh);
        assert!(inv.get(39).expect("head slot").read().is_empty());
        assert_eq!(inv.equipment().entries().len(), 1);
    }

    #[test]
    fn replace_with_clears_stale_main_hand_phantom() {
        use crate::{
            component_patch::Prototype,
            item_stack_refs::ItemStacks,
            player_inventory::{EntityEquipment, PlayerInventory},
        };
        use horizon_core::equipment_slot::EquipmentSlot;
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        // A non-empty MainHand equipment-map entry is a stale
        // phantom (the selected hotbar cell owns the main hand);
        // the 0..43 replace copy never addresses it, so without
        // an explicit clear it survived a full replace.
        let axe = stacks.create(9, 1, Prototype::new([]));
        inv.equipment().set(EquipmentSlot::MainHand, axe);
        let mut other = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        other.set(0, stacks.create(7, 3, Prototype::new([])))
            .expect("storage slot");
        other.set_selected(4).expect("selected");
        inv.replace_with(&other);
        assert!(inv
            .equipment()
            .get(EquipmentSlot::MainHand)
            .read()
            .is_empty());
        // The phantom entry was populated, so it stays, holding
        // EMPTY; no other entry is fabricated.
        assert_eq!(inv.equipment().entries().len(), 1);
        assert_eq!(inv.get(0).expect("slot 0").read().count(), 3);
        assert_eq!(inv.selected(), 4);
    }

    #[test]
    fn remove_reference_clears_stale_main_hand_phantom() {
        use crate::{
            component_patch::Prototype,
            item_stack_refs::ItemStacks,
            player_inventory::{EntityEquipment, PlayerInventory},
        };
        use horizon_core::equipment_slot::EquipmentSlot;
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        // The removed stack aliased into storage, the head slot
        // and the MainHand equipment-map phantom: the ordered
        // scan clears the first two, and the phantom must not
        // survive as a duplicate of a stack already removed.
        let helmet = stacks.create(8, 1, Prototype::new([]));
        inv.set(0, helmet.clone()).expect("storage slot");
        inv.set(39, helmet.clone()).expect("head slot");
        inv.equipment().set(EquipmentSlot::MainHand, helmet.clone());
        let order = [
            EquipmentSlot::OffHand,
            EquipmentSlot::Feet,
            EquipmentSlot::Legs,
            EquipmentSlot::Chest,
            EquipmentSlot::Head,
            EquipmentSlot::Body,
            EquipmentSlot::Saddle,
        ];
        inv.remove_reference(&helmet, &order);
        assert!(inv.get(0).expect("slot 0").read().is_empty());
        assert!(inv.get(39).expect("head slot").read().is_empty());
        assert!(inv
            .equipment()
            .get(EquipmentSlot::MainHand)
            .read()
            .is_empty());
        // Both equipment entries were populated, so both stay,
        // holding EMPTY; no other entry is fabricated.
        assert_eq!(inv.equipment().entries().len(), 2);
        // An unrelated phantom is not deleted by removing a
        // different stack, nor by removing canonical EMPTY.
        let axe = stacks.create(9, 1, Prototype::new([]));
        let sword = stacks.create(10, 1, Prototype::new([]));
        let mut other = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        other.set(0, axe.clone()).expect("storage slot");
        other
            .equipment()
            .set(EquipmentSlot::MainHand, sword.clone());
        other.remove_reference(&axe, &order);
        assert!(other.get(0).expect("slot 0").read().is_empty());
        assert!(other
            .equipment()
            .get(EquipmentSlot::MainHand)
            .same_reference(&sword));
        other.remove_reference(&stacks.empty(), &order);
        assert!(other
            .equipment()
            .get(EquipmentSlot::MainHand)
            .same_reference(&sword));
        // An absent phantom entry is not fabricated by a removal.
        let mut fresh = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        fresh.set(0, axe.clone()).expect("storage slot");
        fresh.remove_reference(&axe, &order);
        assert!(fresh.get(0).expect("slot 0").read().is_empty());
        assert!(fresh.equipment().entries().is_empty());
    }

    #[test]
    fn contains_and_find_matching_reject_empty_search_and_scan_equipment() {
        use crate::{
            component_patch::Prototype,
            item_stack_refs::ItemStacks,
            player_inventory::{EntityEquipment, PlayerInventory},
        };
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        assert!(inv.is_empty());
        inv.set(0, stacks.create(7, 3, Prototype::new([])))
            .expect("storage slot");
        // A count-0 ghost of a held item, and canonical EMPTY,
        // match nothing even though the item is present.
        let ghost = stacks.create(7, 0, Prototype::new([]));
        assert_eq!(inv.find_matching(&ghost), -1);
        assert!(!inv.contains(&ghost));
        assert_eq!(inv.find_matching(&stacks.empty()), -1);
        assert!(!inv.contains(&stacks.empty()));
        // The real stack still matches in storage.
        let real = stacks.create(7, 1, Prototype::new([]));
        assert_eq!(inv.find_matching(&real), 0);
        assert!(inv.contains(&real));
        assert!(!inv.is_empty());
        // Equipment-only stack: `contains`/`is_empty` still scan
        // the 36..43 equipment slots after storage.
        let mut worn = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        worn.set(39, stacks.create(8, 1, Prototype::new([])))
            .expect("head slot");
        assert!(worn.contains(&stacks.create(8, 1, Prototype::new([]))));
        assert!(!worn.is_empty());
        assert_eq!(worn.count_item(8), 1);
    }
}
