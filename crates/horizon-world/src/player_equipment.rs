//! Player hand access through the selected inventory slot and shared equipment.
//! Equipping invokes LivingEntity's onEquipItem hook (with the old stack
//! still in storage) before writing the new stack, as Horizon's
//! `LivingEntity.setItemSlot` / `Player.setItemSlot` do.
//!
//! The generic functions below are the Horizon copy. The `plain_*` /
//! `bedrock_cell` layer at the bottom is the Bedrock harmonization: the
//! live server stores a player as plain cells (36 inventory, 4 armour in
//! head..feet order, 1 offhand) rather than a `PlayerInventory`, so the
//! same slot dispatch runs over those cells. Main hand is the selected
//! hotbar cell (selected wraps into 0..9, as the Bedrock inventory
//! already did), offhand is its own cell, humanoid armour goes through
//! `EquipmentSlot::bedrock_armor_index`, and body/saddle have no Bedrock
//! player cell (`None`, never a fabricated slot).
use {
    crate::{item_stack_refs::StackRef, player_inventory::PlayerInventory},
    horizon_core::equipment_slot::EquipmentSlot,
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractionHand {
    Main,
    Off,
}
impl InteractionHand {
    pub const fn slot(self) -> EquipmentSlot {
        match self {
            Self::Main => EquipmentSlot::MainHand,
            Self::Off => EquipmentSlot::OffHand,
        }
    }
}
pub fn get<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq>(
    inv: &PlayerInventory<I, K, V>,
    slot: EquipmentSlot,
) -> StackRef<I, K, V> {
    if slot == EquipmentSlot::MainHand {
        inv.selected_item()
    } else {
        inv.equipment().get(slot)
    }
}
pub fn set<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq>(
    inv: &mut PlayerInventory<I, K, V>,
    slot: EquipmentSlot,
    stack: StackRef<I, K, V>,
) -> StackRef<I, K, V> {
    // The selected hotbar cell is the one main-hand owner; a
    // non-empty MainHand entry in the equipment map is a stale
    // phantom duplicate (direct `equipment().get(MainHand)` /
    // `entries()` readers would still see an item the player
    // no longer holds, which is why `is_empty` must skip it).
    // The canonical writer clears it instead of leaving every
    // reader to special-case it -- on a write to any slot, not
    // just the main hand: an offhand/armour equip that left the
    // phantom behind kept the duplicate alive for direct map
    // readers. An absent/empty entry is left untouched, so no
    // entry is fabricated.
    if !inv
        .equipment()
        .get(EquipmentSlot::MainHand)
        .read()
        .is_empty()
    {
        inv.equipment()
            .set(EquipmentSlot::MainHand, inv.stacks().empty());
    }
    if slot == EquipmentSlot::MainHand {
        inv.set_selected_item(stack)
    } else {
        inv.equipment().set(slot, stack)
    }
}
pub fn is_empty<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq>(
    inv: &PlayerInventory<I, K, V>,
) -> bool {
    // MainHand is skipped in the equipment map: for a player it
    // aliases the selected hotbar stack (checked above, and the
    // dispatch `get`/`set` already use), so a phantom map entry
    // must not make an empty-handed player read as equipped --
    // the same skip `inventory_tick::tick_equipment` makes.
    inv.selected_item().read().is_empty()
        && EquipmentSlot::ALL
            .into_iter()
            .filter(|slot| *slot != EquipmentSlot::MainHand)
            .all(|slot| inv.equipment().get(slot).read().is_empty())
}
pub trait EquipWorld<I, K, V> {
    type Error;
    fn on_equip(
        &mut self,
        inv: &mut PlayerInventory<I, K, V>,
        slot: EquipmentSlot,
        old: StackRef<I, K, V>,
        new: StackRef<I, K, V>,
    ) -> Result<(), Self::Error>;
}
pub fn set_item_slot<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq, W: EquipWorld<I, K, V>>(
    w: &mut W,
    inv: &mut PlayerInventory<I, K, V>,
    slot: EquipmentSlot,
    stack: StackRef<I, K, V>,
) -> Result<(), W::Error> {
    // Horizon order: `onEquipItem(slot, getItemBySlot(slot), stack)`
    // runs while the old stack is still stored (it removes the old
    // stack's attribute modifiers and reads current equipment), and
    // only then is storage written. Writing first made the hook
    // observe the new stack as already equipped, and a hook error
    // left storage mutated despite the failed equip.
    let old = get(inv, slot);
    w.on_equip(inv, slot, old, stack.clone())?;
    set(inv, slot, stack);
    Ok(())
}
pub fn get_hand<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq>(
    inv: &PlayerInventory<I, K, V>,
    hand: InteractionHand,
) -> StackRef<I, K, V> {
    get(inv, hand.slot())
}
pub fn set_hand<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq, W: EquipWorld<I, K, V>>(
    w: &mut W,
    inv: &mut PlayerInventory<I, K, V>,
    hand: InteractionHand,
    stack: StackRef<I, K, V>,
) -> Result<(), W::Error> {
    set_item_slot(w, inv, hand.slot(), stack)
}

/// Which plain Bedrock cell an equipment slot lives in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedrockEquipmentCell {
    /// Index into the 36-cell inventory (the selected hotbar cell
    /// for the main hand).
    Inventory(usize),
    /// Index into the 4-cell armour container (head 0 .. feet 3).
    Armor(usize),
    /// The single offhand cell.
    OffHand,
}

/// The plain Bedrock cell for `slot` given the selected hotbar slot,
/// or `None` for body/saddle, which a Bedrock player does not carry.
pub fn bedrock_cell(slot: EquipmentSlot, selected_slot: usize) -> Option<BedrockEquipmentCell> {
    match slot {
        EquipmentSlot::MainHand => Some(BedrockEquipmentCell::Inventory(selected_slot % 9)),
        EquipmentSlot::OffHand => Some(BedrockEquipmentCell::OffHand),
        _ => slot.bedrock_armor_index().map(BedrockEquipmentCell::Armor),
    }
}

/// Horizon `get` over plain Bedrock cells: the stack in `slot`'s
/// cell, or `None` for an empty/absent cell or a slot with no
/// Bedrock player cell. Emptiness of a present stack (a count<=0
/// ghost) is the caller's predicate, as before.
pub fn plain_get<'a, T>(
    inventory: &'a [Option<T>],
    armor: &'a [Option<T>],
    offhand: &'a [Option<T>],
    selected_slot: usize,
    slot: EquipmentSlot,
) -> Option<&'a T> {
    match bedrock_cell(slot, selected_slot)? {
        BedrockEquipmentCell::Inventory(i) => inventory.get(i),
        BedrockEquipmentCell::Armor(i) => armor.get(i),
        BedrockEquipmentCell::OffHand => offhand.first(),
    }
    .and_then(|cell| cell.as_ref())
}

/// Horizon `get_hand` over plain Bedrock cells.
pub fn plain_get_hand<'a, T>(
    inventory: &'a [Option<T>],
    armor: &'a [Option<T>],
    offhand: &'a [Option<T>],
    selected_slot: usize,
    hand: InteractionHand,
) -> Option<&'a T> {
    plain_get(inventory, armor, offhand, selected_slot, hand.slot())
}

/// Horizon `set` over plain Bedrock cells: write `stack` into
/// `slot`'s cell and return the displaced stack. `Err(stack)`
/// means the slot has no Bedrock player cell (body/saddle) or the
/// backing vec is truncated: nothing was written and the stack is
/// handed back, never silently destroyed by a rejected write; an
/// empty offhand vec grows its one cell, matching the live
/// inventory. A successful write to any slot also clears all
/// three containers' unreachable phantom cells past their Bedrock
/// sizes (inventory past its 36 cells, armour past head..feet,
/// offhand past its one cell):
/// dispatch can never address them (`plain_get`/
/// `plain_is_empty` already ignore them), but direct iteration
/// over the backing vecs -- death drops, saving -- would
/// otherwise drop/persist a stack sitting there as a duplicate
/// item the player does not hold, the same phantom the generic
/// `set` clears for the main hand. Clearing only the written
/// container left the other containers' phantoms alive for that
/// iteration. A rejected
/// write clears nothing, as it writes nothing.
/// Slot-content validation (armour piece / offhand
/// whitelist) and stack-identity side-tables stay with the caller,
/// exactly as the generic `set` leaves `onEquipItem` to
/// `set_item_slot`.
pub fn plain_set<T>(
    inventory: &mut [Option<T>],
    armor: &mut [Option<T>],
    offhand: &mut Vec<Option<T>>,
    selected_slot: usize,
    slot: EquipmentSlot,
    stack: Option<T>,
) -> Result<Option<T>, Option<T>> {
    let Some(cell) = bedrock_cell(slot, selected_slot) else {
        return Err(stack);
    };
    let result = match cell {
        BedrockEquipmentCell::Inventory(i) => match inventory.get_mut(i) {
            Some(cell) => Ok(std::mem::replace(cell, stack)),
            None => Err(stack),
        },
        BedrockEquipmentCell::Armor(i) => {
            if i >= armor.len() {
                return Err(stack);
            }
            Ok(std::mem::replace(&mut armor[i], stack))
        }
        BedrockEquipmentCell::OffHand => {
            if offhand.is_empty() {
                offhand.push(None);
            }
            Ok(std::mem::replace(&mut offhand[0], stack))
        }
    };
    if result.is_ok() {
        // Clearing keeps the backing lengths, so after the first
        // clear the phantom region stays overlong-but-empty and
        // every later equip would rewrite `None` over all of it,
        // dirtying those cache lines for no change. Scan the
        // discriminants read-only first and write only cells that
        // actually hold a phantom; drop order (left to right) and
        // the cleared result are unchanged.
        fn clear_phantoms<T>(cells: &mut [Option<T>], keep: usize) {
            if let Some(phantoms) = cells.get_mut(keep..) {
                if phantoms.iter().any(Option::is_some) {
                    for phantom in phantoms {
                        if phantom.is_some() {
                            *phantom = None;
                        }
                    }
                }
            }
        }
        clear_phantoms(inventory, 36);
        clear_phantoms(armor, 4);
        offhand.truncate(1);
    }
    result
}

/// Horizon `is_empty` over plain Bedrock cells: selected hand,
/// offhand and every armour cell empty under the caller's
/// emptiness predicate (absent cells count as empty).
pub fn plain_is_empty<T>(
    inventory: &[Option<T>],
    armor: &[Option<T>],
    offhand: &[Option<T>],
    selected_slot: usize,
    is_empty: impl Fn(&T) -> bool,
) -> bool {
    let cell_empty = |cell: Option<&Option<T>>| {
        cell.and_then(|c| c.as_ref()).map_or(true, &is_empty)
    };
    cell_empty(inventory.get(selected_slot % 9))
        && cell_empty(offhand.first())
        // Only the four Bedrock armour cells (head..feet, the indices
        // `bedrock_cell` can address) are equipment; a longer backing
        // vec's extra cells are unreachable phantom storage, exactly
        // as extra offhand cells past the first already were.
        && armor.iter().take(4).all(|c| cell_empty(Some(c)))
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    #[test]
    fn bedrock_cells_dispatch_like_horizon_get_and_set() {
        // Main hand is the selected hotbar cell, wrapping into 0..9;
        // armour is head-first; body/saddle have no player cell.
        assert_eq!(
            bedrock_cell(EquipmentSlot::MainHand, 11),
            Some(BedrockEquipmentCell::Inventory(2))
        );
        assert_eq!(
            bedrock_cell(EquipmentSlot::Head, 0),
            Some(BedrockEquipmentCell::Armor(0))
        );
        assert_eq!(
            bedrock_cell(EquipmentSlot::Feet, 0),
            Some(BedrockEquipmentCell::Armor(3))
        );
        assert_eq!(
            bedrock_cell(EquipmentSlot::Chest, 0),
            Some(BedrockEquipmentCell::Armor(1))
        );
        assert_eq!(
            bedrock_cell(EquipmentSlot::Legs, 0),
            Some(BedrockEquipmentCell::Armor(2))
        );
        assert_eq!(bedrock_cell(EquipmentSlot::Body, 0), None);
        assert_eq!(bedrock_cell(EquipmentSlot::Saddle, 0), None);

        let mut inventory: Vec<Option<&str>> = vec![None; 36];
        let mut armor: Vec<Option<&str>> = vec![None; 4];
        let mut offhand: Vec<Option<&str>> = Vec::new();
        inventory[2] = Some("sword");
        armor[0] = Some("helmet");
        assert_eq!(
            plain_get_hand(&inventory, &armor, &offhand, 11, InteractionHand::Main),
            Some(&"sword")
        );
        assert_eq!(
            plain_get(&inventory, &armor, &offhand, 11, EquipmentSlot::Head),
            Some(&"helmet")
        );
        assert_eq!(
            plain_get_hand(&inventory, &armor, &offhand, 11, InteractionHand::Off),
            None
        );

        // Set returns the displaced stack; empty offhand grows.
        assert_eq!(
            plain_set(
                &mut inventory,
                &mut armor,
                &mut offhand,
                11,
                EquipmentSlot::OffHand,
                Some("shield"),
            ),
            Ok(None)
        );
        assert_eq!(offhand, vec![Some("shield")]);
        assert_eq!(
            plain_set(
                &mut inventory,
                &mut armor,
                &mut offhand,
                11,
                EquipmentSlot::MainHand,
                None,
            ),
            Ok(Some("sword"))
        );
        // No Bedrock cell: nothing written and the stack is handed
        // back, not destroyed by the rejected write.
        assert_eq!(
            plain_set(
                &mut inventory,
                &mut armor,
                &mut offhand,
                11,
                EquipmentSlot::Saddle,
                Some("saddle"),
            ),
            Err(Some("saddle"))
        );
        assert_eq!(
            plain_get(&inventory, &armor, &offhand, 11, EquipmentSlot::Body),
            None
        );
        // Truncated backing vecs likewise return the stack intact.
        let mut short_inventory: Vec<Option<&str>> = vec![None; 2];
        let mut short_armor: Vec<Option<&str>> = vec![None; 1];
        assert_eq!(
            plain_set(
                &mut short_inventory,
                &mut short_armor,
                &mut offhand,
                8,
                EquipmentSlot::MainHand,
                Some("apple"),
            ),
            Err(Some("apple"))
        );
        assert_eq!(
            plain_set(
                &mut short_inventory,
                &mut short_armor,
                &mut offhand,
                8,
                EquipmentSlot::Feet,
                Some("boots"),
            ),
            Err(Some("boots"))
        );
        assert_eq!(short_inventory, vec![None, None]);
        assert_eq!(short_armor, vec![None]);
        assert!(!plain_is_empty(
            &inventory,
            &armor,
            &offhand,
            11,
            |s| s.is_empty()
        ));
        armor[0] = None;
        offhand[0] = None;
        assert!(plain_is_empty(
            &inventory,
            &armor,
            &offhand,
            11,
            |s| s.is_empty()
        ));
        // Armour cells past the Bedrock four are unreachable phantom
        // storage and do not make the player read as equipped.
        armor.push(Some("phantom"));
        assert!(plain_is_empty(
            &inventory,
            &armor,
            &offhand,
            11,
            |s| s.is_empty()
        ));
    }

    #[test]
    fn equip_hook_sees_old_stack_and_error_leaves_storage() {
        use crate::{
            component_patch::Prototype, item_stack_refs::ItemStacks,
            player_inventory::EntityEquipment,
        };
        struct Hook {
            seen_in_storage: Vec<u32>,
            fail: bool,
        }
        impl EquipWorld<u32, u8, i64> for Hook {
            type Error = ();
            fn on_equip(
                &mut self,
                inv: &mut PlayerInventory<u32, u8, i64>,
                slot: EquipmentSlot,
                old: StackRef<u32, u8, i64>,
                _new: StackRef<u32, u8, i64>,
            ) -> Result<(), ()> {
                // What storage holds while the hook runs must still
                // be the old stack (Horizon onEquipItem order).
                self.seen_in_storage.push(get(inv, slot).read().item());
                assert_eq!(old.read().item(), *self.seen_in_storage.last().unwrap());
                if self.fail {
                    Err(())
                } else {
                    Ok(())
                }
            }
        }
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        let sword = stacks.create(7, 1, Prototype::new([]));
        let axe = stacks.create(9, 1, Prototype::new([]));
        let mut hook = Hook {
            seen_in_storage: Vec::new(),
            fail: false,
        };
        set_hand(&mut hook, &mut inv, InteractionHand::Main, sword).unwrap();
        assert_eq!(hook.seen_in_storage, vec![0]);
        assert_eq!(get_hand(&inv, InteractionHand::Main).read().item(), 7);
        // A failing hook observes the sword and leaves it equipped.
        hook.fail = true;
        assert_eq!(
            set_hand(&mut hook, &mut inv, InteractionHand::Main, axe.clone()),
            Err(())
        );
        assert_eq!(hook.seen_in_storage, vec![0, 7]);
        assert_eq!(get_hand(&inv, InteractionHand::Main).read().item(), 7);
        // Phantom MainHand equipment-map entry: the selected stack
        // is the main hand, so is_empty follows it alone.
        inv.equipment().set(EquipmentSlot::MainHand, axe);
        set(&mut inv, EquipmentSlot::MainHand, stacks.empty());
        assert!(is_empty(&inv));
    }

    #[test]
    fn main_hand_set_clears_stale_equipment_map_phantom() {
        use crate::{
            component_patch::Prototype, item_stack_refs::ItemStacks,
            player_inventory::EntityEquipment,
        };
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        let axe = stacks.create(9, 1, Prototype::new([]));
        // A phantom MainHand map entry, as a direct equipment-map
        // write (bypassing this dispatch) can leave behind.
        inv.equipment().set(EquipmentSlot::MainHand, axe);
        // The canonical main-hand write must not leave the phantom
        // behind as a duplicate item for direct map readers.
        let sword = stacks.create(7, 1, Prototype::new([]));
        set(&mut inv, EquipmentSlot::MainHand, sword);
        assert_eq!(get_hand(&inv, InteractionHand::Main).read().item(), 7);
        assert!(
            inv.equipment()
                .get(EquipmentSlot::MainHand)
                .read()
                .is_empty()
        );
        assert!(
            inv.equipment()
                .entries()
                .iter()
                .all(|(slot, stack)| *slot != EquipmentSlot::MainHand
                    || stack.read().is_empty())
        );
        // With no phantom present, a main-hand write fabricates no
        // equipment-map entry at all.
        let mut fresh = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        set(
            &mut fresh,
            EquipmentSlot::MainHand,
            stacks.create(7, 1, Prototype::new([])),
        );
        assert!(fresh.equipment().entries().is_empty());
        // A canonical write to another slot clears the phantom
        // too: an offhand equip must not keep the duplicate
        // main-hand item alive for direct map readers.
        fresh
            .equipment()
            .set(EquipmentSlot::MainHand, stacks.create(9, 1, Prototype::new([])));
        set(
            &mut fresh,
            EquipmentSlot::OffHand,
            stacks.create(11, 1, Prototype::new([])),
        );
        assert_eq!(get(&fresh, EquipmentSlot::OffHand).read().item(), 11);
        assert!(
            fresh
                .equipment()
                .get(EquipmentSlot::MainHand)
                .read()
                .is_empty()
        );
    }

    #[test]
    fn plain_set_clears_unreachable_inventory_armor_and_offhand_phantoms() {
        // Backing vecs longer than their Bedrock containers
        // (inventory 36, armour 4, offhand 1) can hold stacks
        // dispatch never addresses; a canonical write must not
        // leave them for direct vec iteration (death drops /
        // saving) to treat as duplicate held items.
        let mut inventory: Vec<Option<&str>> = vec![None; 36];
        inventory.push(Some("phantom_apple"));
        let mut armor: Vec<Option<&str>> =
            vec![None, None, None, None, Some("phantom_helmet")];
        let mut offhand: Vec<Option<&str>> = vec![Some("shield"), Some("phantom_totem")];
        assert_eq!(
            plain_set(
                &mut inventory,
                &mut armor,
                &mut offhand,
                0,
                EquipmentSlot::Head,
                Some("helmet"),
            ),
            Ok(None)
        );
        assert_eq!(
            armor,
            vec![Some("helmet"), None, None, None, None],
            "armour phantom past head..feet cleared by the write"
        );
        assert_eq!(
            inventory[36], None,
            "inventory phantom past its 36 cells cleared by the write"
        );
        assert_eq!(
            plain_set(
                &mut inventory,
                &mut armor,
                &mut offhand,
                0,
                EquipmentSlot::OffHand,
                None,
            ),
            Ok(Some("shield"))
        );
        assert_eq!(
            offhand,
            vec![None],
            "offhand phantom past its one cell truncated by the write"
        );
        assert_eq!(
            plain_set(
                &mut inventory,
                &mut armor,
                &mut offhand,
                0,
                EquipmentSlot::Head,
                None,
            ),
            Ok(Some("helmet"))
        );
        assert!(armor.iter().all(Option::is_none));
        assert!(plain_is_empty(
            &inventory,
            &armor,
            &offhand,
            0,
            |s| s.is_empty()
        ));
        // A main-hand write clears every container's phantoms,
        // not just the written container's.
        inventory[36] = Some("phantom_apple");
        armor.push(Some("phantom_helmet"));
        offhand.push(Some("phantom_totem"));
        assert_eq!(
            plain_set(
                &mut inventory,
                &mut armor,
                &mut offhand,
                0,
                EquipmentSlot::MainHand,
                Some("sword"),
            ),
            Ok(None)
        );
        assert!(armor.iter().all(Option::is_none));
        assert_eq!(offhand, vec![None]);
        assert_eq!(inventory[36], None);
        // A rejected write writes nothing and clears nothing.
        inventory[36] = Some("phantom_apple");
        armor.push(Some("phantom_helmet"));
        assert_eq!(
            plain_set(
                &mut inventory,
                &mut armor,
                &mut offhand,
                0,
                EquipmentSlot::Saddle,
                Some("saddle"),
            ),
            Err(Some("saddle"))
        );
        assert_eq!(armor.last(), Some(&Some("phantom_helmet")));
        assert_eq!(inventory[36], Some("phantom_apple"));
    }

    #[test]
    fn plain_set_phantom_clearing_drops_each_phantom_once_and_keeps_lengths() {
        use std::{cell::Cell, rc::Rc};
        struct Counted(Rc<Cell<usize>>);
        impl Drop for Counted {
            fn drop(&mut self) {
                self.0.set(self.0.get() + 1);
            }
        }
        let drops = Rc::new(Cell::new(0));
        let counted = || Counted(Rc::clone(&drops));
        // Mixed Some/None phantoms past both containers.
        let mut inventory: Vec<Option<Counted>> = (0..36).map(|_| None).collect();
        inventory.push(Some(counted()));
        inventory.push(None);
        inventory.push(Some(counted()));
        let mut armor: Vec<Option<Counted>> = (0..4).map(|_| None).collect();
        armor.push(None);
        armor.push(Some(counted()));
        let mut offhand: Vec<Option<Counted>> = vec![None];
        assert!(matches!(
            plain_set(
                &mut inventory,
                &mut armor,
                &mut offhand,
                0,
                EquipmentSlot::Head,
                Some(counted()),
            ),
            Ok(None)
        ));
        // Each of the three phantoms dropped exactly once; the
        // written helmet is alive and lengths are preserved.
        assert_eq!(drops.get(), 3);
        assert_eq!(inventory.len(), 39);
        assert_eq!(armor.len(), 6);
        assert!(inventory[36..].iter().all(Option::is_none));
        assert!(armor[4..].iter().all(Option::is_none));
        assert!(armor[0].is_some());
        // Steady state (phantoms already empty): a second write
        // clears and drops nothing; the displaced helmet is
        // returned alive, not dropped by the write.
        let displaced = plain_set(
            &mut inventory,
            &mut armor,
            &mut offhand,
            0,
            EquipmentSlot::Head,
            None,
        )
        .ok()
        .flatten();
        assert!(displaced.is_some());
        assert_eq!(drops.get(), 3);
        assert_eq!(inventory.len(), 39);
        assert_eq!(armor.len(), 6);
        drop(displaced);
        assert_eq!(drops.get(), 4);
    }
}
