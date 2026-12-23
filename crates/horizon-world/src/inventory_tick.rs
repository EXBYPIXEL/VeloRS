//! Inventory/equipment ticking composed with ItemStack's pop-time update and
//! server-only item dispatch. All references are captured at native boundaries.
//!
//! Bedrock harmonization: the live Bedrock inventory (`src/inventory.rs`)
//! stores plain name/count stacks plus side tables keyed by `stack_id`; it
//! has no `PlayerInventory`/`StackRef` view, no pop-time field, and no item
//! `inventoryTick` dispatch (no map/compass tick owner exists in `src/`).
//! [`bedrock_tick_inventory`]/[`bedrock_tick_equipment`] are the boundary
//! adapter for that representation: same Horizon order and gates (pop-time
//! always decrements, item dispatch is server-only, selected hotbar stack
//! reports `MainHand`), over borrowed slot views. Production caller:
//! `Inventory::tick_inventory_items` (`src/inventory.rs`), driven once
//! per player tick from `tick_world` (`src/server.rs`), over the real
//! pop-time side table (`Inventory::pop_time`, set to 5 on add/pickup
//! as `inventory_pickup` does, moved/purged with the other side
//! tables, entry dropped at 0). Remaining gap, kept honest: the
//! server-only item dispatch is collected in scan order but dropped
//! by the caller -- the only vanilla `inventoryTick` item is the
//! filled map and no server map data exists to update yet (see
//! PK_MAP_INFO_REQUEST in server.rs). The generic Horizon surface
//! (`InventoryTickWorld`/`tick_inventory`/`tick_equipment`) stays
//! `pub(crate)` with `tick_stack` private; only the Bedrock adapter
//! is `pub`, as the cross-crate boundary the caller uses.
use {
    crate::{item_stack_refs::StackRef, player_inventory::PlayerInventory},
    horizon_core::equipment_slot::EquipmentSlot,
};
// No impl or caller anywhere yet (see header audit); crate-private
// until the integrator wires a world, so it cannot read as live API.
#[allow(dead_code)]
pub(crate) trait InventoryTickWorld<I, K, V> {
    type Error;
    type Level: Copy;
    fn level(
        &mut self,
        inventory: &mut PlayerInventory<I, K, V>,
    ) -> Result<Self::Level, Self::Error>;
    /// This is a ServerLevel type test, not Level.isClientSide().
    fn is_server_level(&self, level: Self::Level) -> bool;
    fn item_tick(
        &mut self,
        inventory: &mut PlayerInventory<I, K, V>,
        item: I,
        stack: StackRef<I, K, V>,
        level: Self::Level,
        slot: Option<EquipmentSlot>,
    ) -> Result<(), Self::Error>;
}
fn tick_stack<
    I: Copy + Eq,
    K: Clone + Eq,
    V: Clone + PartialEq,
    W: InventoryTickWorld<I, K, V>,
>(
    w: &mut W,
    inventory: &mut PlayerInventory<I, K, V>,
    stack: StackRef<I, K, V>,
    level: W::Level,
    server_level: bool,
    slot: Option<EquipmentSlot>,
) -> Result<(), W::Error> {
    decrement_pop_time(&mut stack.write().pop_time);
    if server_level {
        let item = stack.read().item();
        w.item_tick(inventory, item, stack, level, slot)?;
    }
    Ok(())
}
#[allow(dead_code)] // no caller yet: see the module header audit
pub(crate) fn tick_inventory<
    I: Copy + Eq,
    K: Clone + Eq,
    V: Clone + PartialEq,
    W: InventoryTickWorld<I, K, V>,
>(
    w: &mut W,
    inventory: &mut PlayerInventory<I, K, V>,
) -> Result<(), W::Error> {
    // Horizon passes one level for the whole tick. Resolve it lazily
    // on the first non-empty stack and reuse it: re-resolving per
    // stack let a callback that swapped levels dispatch later stacks
    // under a different server/client gate than earlier ones (and
    // error mid-scan after partial ticks), while resolving eagerly
    // would error on an all-empty inventory Horizon ticks silently.
    // The server gate is cached with it for the same reason:
    // Horizon's is a ServerLevel type test fixed for the whole
    // tick, so re-asking per stack let an `item_tick` callback
    // that flipped the world's state dispatch later stacks under
    // a different gate than earlier ones (and paid the trait call
    // per stack). It is resolved only once a stack is actually
    // about to tick, so an inventory emptied by the `level`
    // callback still asks neither question.
    let mut level = None;
    let mut server_level = None;
    for index in 0..36 {
        // Gather the empty fact in place: routing every cell
        // through `get` cloned its `StackRef` (an `Rc` increment
        // and decrement) even for the empty cells that dominate a
        // player inventory, and the first occupied cell paid that
        // clone twice (pre-check plus the re-read below). Only a
        // cell actually about to tick is cloned, once.
        if inventory.items()[index].read().is_empty() {
            continue;
        }
        let level = match level {
            Some(level) => level,
            None => *level.insert(w.level(inventory)?),
        };
        // `level` receives `&mut` inventory and may empty or
        // replace this cell; a pre-callback `StackRef` would
        // then tick an air stack (or a stack now living in a
        // later cell, ticking it twice and its replacement
        // never). Clone the cell actually being ticked, after
        // the callback.
        let stack = inventory.items()[index].clone();
        if stack.read().is_empty() {
            continue;
        }
        let slot = (index == inventory.selected()).then_some(EquipmentSlot::MainHand);
        let server_level = *server_level.get_or_insert_with(|| w.is_server_level(level));
        tick_stack(w, inventory, stack, level, server_level, slot)?;
    }
    Ok(())
}
#[allow(dead_code)] // no caller yet: see the module header audit
pub(crate) fn tick_equipment<
    I: Copy + Eq,
    K: Clone + Eq,
    V: Clone + PartialEq,
    W: InventoryTickWorld<I, K, V>,
>(
    w: &mut W,
    inventory: &mut PlayerInventory<I, K, V>,
) -> Result<(), W::Error> {
    // EnumMap iteration is weakly consistent. Read each entry when reached so
    // writes to later slots during a callback are visible in this same tick.
    // MainHand is skipped: for a player it aliases the selected hotbar
    // stack (`player_equipment::get`), which `tick_inventory` already
    // ticks once as MainHand. Reading the equipment map's MainHand cell
    // here would tick a phantom stack (or the selected stack a second
    // time), matching the Bedrock form below, which likewise leaves the
    // main hand to the inventory scan. Body/Saddle are NOT skipped:
    // Horizon's `EntityEquipment.tick` ticks every non-empty map
    // entry, and this model stores real body/saddle stacks there
    // (`player_equipment::set` writes them, `is_empty` counts them;
    // only the MainHand entry is a phantom). Skipping them left a
    // worn body/saddle stack's pop time frozen and its server item
    // dispatch (map/compass) never firing. The Bedrock form below
    // still has no body/saddle cell to tick -- that is its stated
    // harmonization limit, not a reason to drop them here.
    // One level (and its cached server gate) for the whole tick,
    // resolved lazily as in `tick_inventory`.
    let mut level = None;
    let mut server_level = None;
    for slot in EquipmentSlot::ALL {
        if slot == EquipmentSlot::MainHand {
            continue;
        }
        let stack = inventory.equipment().get(slot);
        if !stack.read().is_empty() {
            let level = match level {
                Some(level) => level,
                None => *level.insert(w.level(inventory)?),
            };
            // As in `tick_inventory`: the `level` callback may empty
            // or replace this cell, so re-read it before ticking
            // instead of ticking the pre-callback stack.
            let stack = inventory.equipment().get(slot);
            if stack.read().is_empty() {
                continue;
            }
            let server_level = *server_level.get_or_insert_with(|| w.is_server_level(level));
            tick_stack(w, inventory, stack, level, server_level, Some(slot))?;
        }
    }
    Ok(())
}

/// Horizon `ItemStack` pop-time update: decrement only while positive, so
/// a restored negative value is preserved rather than wrapping upward.
/// Single owner for both the `StackRef` path and the Bedrock adapter.
fn decrement_pop_time(pop_time: &mut i32) {
    if *pop_time > 0 {
        *pop_time = pop_time.wrapping_sub(1);
    }
}

/// One borrowed Bedrock inventory cell for the tick scan: the stack's
/// `(name, count)` when present, plus its pop-time side-table entry.
/// `None`, a non-positive count, or an air name is an empty cell and is
/// skipped entirely, matching Horizon's `is_empty` gate. Horizon's
/// `cave_air`/`void_air` fold onto Bedrock's single `air` at this
/// boundary (as the live server's air checks and name folding already
/// do), so those names are empty here too; a foreign namespace's
/// `cave_air` is a real custom item and still ticks.
pub struct BedrockTickSlot<'a> {
    pub stack: Option<(&'a str, i32)>,
    pub pop_time: &'a mut i32,
}

// The dispatch callback is generic, not `dyn FnMut`: this scan runs
// once per player per tick over up to 41 cells, and the sole caller
// passes a closure, so monomorphizing lets the dispatch inline into
// the scan instead of paying a vtable call per occupied stack.
fn bedrock_tick_slot<F: FnMut(&str, Option<usize>, Option<EquipmentSlot>)>(
    slot: &mut BedrockTickSlot<'_>,
    index: Option<usize>,
    equipment: Option<EquipmentSlot>,
    server_level: bool,
    item_tick: &mut F,
) {
    let Some((name, count)) = slot.stack else {
        return;
    };
    if count <= 0
        || name.is_empty()
        || matches!(
            name,
            "minecraft:air"
                | "air"
                | "minecraft:cave_air"
                | "cave_air"
                | "minecraft:void_air"
                | "void_air"
        )
    {
        return;
    }
    decrement_pop_time(slot.pop_time);
    if server_level {
        item_tick(name, index, equipment);
    }
}

/// Bedrock form of [`tick_inventory`]: scan the 36 ordinary slots in
/// order; the selected hotbar stack reports `Some(MainHand)`, every
/// other stack `None`. `selected` wraps into the hotbar (`% 9`), as
/// everywhere else the live Bedrock inventory resolves it
/// (`player_equipment::bedrock_cell`, `Inventory::held_item`), so a raw
/// `selected_slot` past the hotbar still ticks its main hand instead of
/// silently selecting nothing. The callback also receives the cell
/// index: name+slot alone cannot identify which stack dispatched (a
/// filled map's id lives in that cell's meta/`stack_id`), so without it
/// no caller could give the dispatch an output effect.
pub fn bedrock_tick_inventory<F: FnMut(&str, Option<usize>, Option<EquipmentSlot>)>(
    slots: &mut [BedrockTickSlot<'_>],
    selected: usize,
    server_level: bool,
    item_tick: &mut F,
) {
    let selected = selected % 9;
    for (index, slot) in slots.iter_mut().take(36).enumerate() {
        let equipment = (index == selected).then_some(EquipmentSlot::MainHand);
        bedrock_tick_slot(slot, Some(index), equipment, server_level, item_tick);
    }
}

/// Bedrock form of [`tick_equipment`] for a player: `armor` is the
/// Bedrock order `[helmet, chestplate, leggings, boots]`, dispatched in
/// Horizon `EquipmentSlot::ALL` order (off hand, feet, legs, chest,
/// head). The main hand is the selected hotbar stack, already ticked by
/// [`bedrock_tick_inventory`], and Bedrock players have no body/saddle
/// equipment, so those Horizon slots have no cell here.
pub fn bedrock_tick_equipment<F: FnMut(&str, Option<usize>, Option<EquipmentSlot>)>(
    armor: &mut [BedrockTickSlot<'_>; 4],
    offhand: &mut BedrockTickSlot<'_>,
    server_level: bool,
    item_tick: &mut F,
) {
    // Equipment cells are identified by their slot, so the inventory
    // index is `None` here.
    bedrock_tick_slot(offhand, None, Some(EquipmentSlot::OffHand), server_level, item_tick);
    // ALL order after the hands (Feet, Legs, Chest, Head); the
    // Bedrock armour cell is the slot owner's table
    // (`bedrock_armor_index`), not a local reverse mapping.
    for equipment in EquipmentSlot::ALL {
        if let Some(index) = equipment.bedrock_armor_index() {
            bedrock_tick_slot(&mut armor[index], None, Some(equipment), server_level, item_tick);
        }
    }
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    fn slot<'a>(stack: Option<(&'a str, i32)>, pop_time: &'a mut i32) -> BedrockTickSlot<'a> {
        BedrockTickSlot { stack, pop_time }
    }

    #[test]
    fn inventory_scan_order_selected_and_empty_gate() {
        let (mut p0, mut p1, mut p2, mut p3) = (5, 0, 3, 2);
        let mut slots = [
            slot(Some(("minecraft:stone", 4)), &mut p0),
            slot(None, &mut p1),
            slot(Some(("minecraft:filled_map", 1)), &mut p2),
            slot(Some(("minecraft:air", 1)), &mut p3),
        ];
        let mut seen = Vec::new();
        bedrock_tick_inventory(&mut slots, 2, true, &mut |name, index, equipment| {
            seen.push((name.to_owned(), index, equipment));
        });
        assert_eq!(
            seen,
            [
                ("minecraft:stone".to_owned(), Some(0), None),
                (
                    "minecraft:filled_map".to_owned(),
                    Some(2),
                    Some(EquipmentSlot::MainHand)
                ),
            ]
        );
        // Pop time decrements for ticked stacks only; the air cell and
        // the already-zero cell are untouched.
        assert_eq!((p0, p1, p2, p3), (4, 0, 2, 2));
    }

    #[test]
    fn cave_and_void_air_are_empty_at_bedrock_boundary() {
        // Horizon cave/void air fold onto Bedrock's single air: no
        // dispatch and no pop decrement, namespaced or bare. A foreign
        // namespace's cave_air is a real custom item and still ticks.
        let mut pops = [3i32; 5];
        let names = [
            "minecraft:cave_air",
            "cave_air",
            "minecraft:void_air",
            "void_air",
            "custom:cave_air",
        ];
        let mut slots: Vec<_> = names
            .iter()
            .zip(pops.iter_mut())
            .map(|(name, pop)| slot(Some((name, 1)), pop))
            .collect();
        let mut seen = Vec::new();
        bedrock_tick_inventory(&mut slots, 0, true, &mut |name, index, _| {
            seen.push((name.to_owned(), index));
        });
        assert_eq!(seen, [("custom:cave_air".to_owned(), Some(4))]);
        assert_eq!(pops, [3, 3, 3, 3, 2]);
    }

    #[test]
    fn pop_time_ticks_without_server_dispatch() {
        let mut pop = 1;
        let mut slots = [slot(Some(("minecraft:compass", 1)), &mut pop)];
        let mut dispatched = 0;
        bedrock_tick_inventory(&mut slots, 0, false, &mut |_, _, _| dispatched += 1);
        assert_eq!(dispatched, 0);
        assert_eq!(pop, 0);
        // Negative restored pop time is preserved, never wraps upward.
        let mut negative = -3;
        let mut slots = [slot(Some(("minecraft:compass", 1)), &mut negative)];
        bedrock_tick_inventory(&mut slots, 0, true, &mut |_, _, _| {});
        assert_eq!(negative, -3);
    }

    #[test]
    fn selected_wraps_into_hotbar() {
        // Raw Bedrock `selected_slot` past the hotbar resolves `% 9`
        // everywhere else; 11 must still report cell 2 as MainHand.
        let (mut p0, mut p1, mut p2) = (0, 0, 0);
        let mut slots = [
            slot(Some(("minecraft:stone", 1)), &mut p0),
            slot(Some(("minecraft:dirt", 1)), &mut p1),
            slot(Some(("minecraft:filled_map", 1)), &mut p2),
        ];
        let mut seen = Vec::new();
        bedrock_tick_inventory(&mut slots, 11, true, &mut |name, index, equipment| {
            seen.push((name.to_owned(), index, equipment));
        });
        assert_eq!(
            seen[2],
            (
                "minecraft:filled_map".to_owned(),
                Some(2),
                Some(EquipmentSlot::MainHand)
            )
        );
        assert_eq!(seen[0].2, None);
    }

    #[test]
    fn equipment_dispatches_in_horizon_slot_order() {
        let (mut helmet, mut chest, mut legs, mut boots, mut off) = (0, 0, 0, 0, 0);
        let mut armor = [
            slot(Some(("minecraft:iron_helmet", 1)), &mut helmet),
            slot(Some(("minecraft:iron_chestplate", 1)), &mut chest),
            slot(Some(("minecraft:iron_leggings", 1)), &mut legs),
            slot(Some(("minecraft:iron_boots", 1)), &mut boots),
        ];
        let mut offhand = slot(Some(("minecraft:shield", 1)), &mut off);
        let mut seen = Vec::new();
        bedrock_tick_equipment(&mut armor, &mut offhand, true, &mut |name, index, equipment| {
            seen.push((name.to_owned(), index, equipment));
        });
        assert_eq!(
            seen,
            [
                ("minecraft:shield".to_owned(), None, Some(EquipmentSlot::OffHand)),
                ("minecraft:iron_boots".to_owned(), None, Some(EquipmentSlot::Feet)),
                (
                    "minecraft:iron_leggings".to_owned(),
                    None,
                    Some(EquipmentSlot::Legs)
                ),
                (
                    "minecraft:iron_chestplate".to_owned(),
                    None,
                    Some(EquipmentSlot::Chest)
                ),
                ("minecraft:iron_helmet".to_owned(), None, Some(EquipmentSlot::Head)),
            ]
        );
    }

    #[test]
    fn scan_stops_at_36_and_nonpositive_count_is_empty() {
        // A 37th cell (armour/offhand territory) must not tick here --
        // equipment has its own scan -- and a non-positive count is
        // empty even with a real name: no dispatch, no pop decrement.
        let mut pops = [1i32; 37];
        let mut slots: Vec<_> = pops
            .iter_mut()
            .enumerate()
            .map(|(i, pop)| {
                slot(
                    Some(("minecraft:stone", if i == 1 { 0 } else { 1 })),
                    pop,
                )
            })
            .collect();
        let mut seen = Vec::new();
        bedrock_tick_inventory(&mut slots, 0, true, &mut |_, index, _| {
            seen.push(index);
        });
        assert_eq!(seen.len(), 35);
        assert!(!seen.contains(&Some(1)) && !seen.contains(&Some(36)));
        assert_eq!(pops[0], 0);
        assert_eq!((pops[1], pops[36]), (1, 1));
    }

    #[test]
    fn equipment_pop_ticks_without_server_dispatch() {
        let (mut helmet, mut chest, mut legs, mut boots, mut off) = (2, 0, 0, 0, 3);
        let mut armor = [
            slot(Some(("minecraft:iron_helmet", 1)), &mut helmet),
            slot(None, &mut chest),
            slot(None, &mut legs),
            slot(None, &mut boots),
        ];
        let mut offhand = slot(Some(("minecraft:shield", 1)), &mut off);
        let mut dispatched = 0;
        bedrock_tick_equipment(&mut armor, &mut offhand, false, &mut |_, _, _| {
            dispatched += 1;
        });
        assert_eq!(dispatched, 0);
        assert_eq!((helmet, off), (1, 2));
    }

    #[test]
    fn shared_callback_serves_both_bedrock_scans_in_order() {
        // The dispatch callback is generic (monomorphized, no
        // vtable call per stack on the per-player-tick scan): one
        // closure value must serve the inventory scan and then the
        // equipment scan, accumulating in scan order, with pop
        // time decremented exactly once per occupied cell.
        let (mut p0, mut helmet, mut chest, mut legs, mut boots, mut off) =
            (5, 4, 0, 0, 0, 3);
        let mut slots = [slot(Some(("minecraft:filled_map", 1)), &mut p0)];
        let mut armor = [
            slot(Some(("minecraft:iron_helmet", 1)), &mut helmet),
            slot(None, &mut chest),
            slot(None, &mut legs),
            slot(None, &mut boots),
        ];
        let mut offhand = slot(Some(("minecraft:shield", 1)), &mut off);
        let mut seen = Vec::new();
        let mut dispatch = |name: &str, index, equipment| {
            seen.push((name.to_owned(), index, equipment));
        };
        bedrock_tick_inventory(&mut slots, 0, true, &mut dispatch);
        bedrock_tick_equipment(&mut armor, &mut offhand, true, &mut dispatch);
        drop(dispatch);
        assert_eq!(
            seen,
            [
                (
                    "minecraft:filled_map".to_owned(),
                    Some(0),
                    Some(EquipmentSlot::MainHand)
                ),
                ("minecraft:shield".to_owned(), None, Some(EquipmentSlot::OffHand)),
                ("minecraft:iron_helmet".to_owned(), None, Some(EquipmentSlot::Head)),
            ]
        );
        assert_eq!((p0, helmet, off), (4, 3, 2));
    }

    #[test]
    fn generic_scan_resolves_level_once_and_skips_equipment_main_hand() {
        use crate::{
            component_patch::Prototype, item_stack_refs::ItemStacks,
            player_inventory::EntityEquipment,
        };
        struct World {
            level_calls: usize,
            seen: Vec<(u32, Option<EquipmentSlot>)>,
        }
        impl InventoryTickWorld<u32, u8, i64> for World {
            type Error = ();
            type Level = bool;
            fn level(
                &mut self,
                _: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<bool, ()> {
                self.level_calls += 1;
                Ok(true)
            }
            fn is_server_level(&self, level: bool) -> bool {
                level
            }
            fn item_tick(
                &mut self,
                _: &mut PlayerInventory<u32, u8, i64>,
                item: u32,
                _: StackRef<u32, u8, i64>,
                _: bool,
                slot: Option<EquipmentSlot>,
            ) -> Result<(), ()> {
                self.seen.push((item, slot));
                Ok(())
            }
        }
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        let proto = || Prototype::new([(1u8, 10i64)]);
        let held = stacks.create(7, 1, proto());
        held.write().pop_time = 5;
        inv.set(0, held.clone()).expect("hotbar slot");
        inv.set(10, stacks.create(8, 1, proto())).expect("storage slot");
        // Phantom equipment main hand must not tick; head must.
        // Body/saddle are real equipment-map entries in this model
        // (`player_equipment::set`/`is_empty` treat them so) and
        // Horizon `EntityEquipment.tick` ticks every non-empty
        // entry: they dispatch and count pop time down, in ALL
        // order after head.
        inv.equipment()
            .set(EquipmentSlot::MainHand, stacks.create(9, 1, proto()));
        inv.equipment()
            .set(EquipmentSlot::Head, stacks.create(10, 1, proto()));
        let body = stacks.create(11, 1, proto());
        body.write().pop_time = 5;
        inv.equipment().set(EquipmentSlot::Body, body.clone());
        let saddle = stacks.create(12, 1, proto());
        saddle.write().pop_time = 5;
        inv.equipment().set(EquipmentSlot::Saddle, saddle.clone());

        let mut world = World { level_calls: 0, seen: Vec::new() };
        tick_inventory(&mut world, &mut inv).expect("inventory tick");
        assert_eq!(world.level_calls, 1);
        assert_eq!(
            world.seen,
            [(7, Some(EquipmentSlot::MainHand)), (8, None)]
        );
        assert_eq!(held.read().pop_time, 4);

        let mut world = World { level_calls: 0, seen: Vec::new() };
        tick_equipment(&mut world, &mut inv).expect("equipment tick");
        assert_eq!(world.level_calls, 1);
        assert_eq!(
            world.seen,
            [
                (10, Some(EquipmentSlot::Head)),
                (11, Some(EquipmentSlot::Body)),
                (12, Some(EquipmentSlot::Saddle)),
            ]
        );
        assert_eq!((body.read().pop_time, saddle.read().pop_time), (4, 4));
    }

    #[test]
    fn level_callback_emptying_first_cell_does_not_tick_it() {
        use crate::{
            component_patch::Prototype, item_stack_refs::ItemStacks,
            player_inventory::EntityEquipment,
        };
        // `level` gets `&mut` inventory: emptying the cell that
        // triggered level resolution must not dispatch that now-air
        // stack or decrement its pop time, in either scan.
        struct World {
            empty_equipment: bool,
            seen: Vec<(u32, Option<EquipmentSlot>)>,
        }
        impl InventoryTickWorld<u32, u8, i64> for World {
            type Error = ();
            type Level = bool;
            fn level(
                &mut self,
                inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<bool, ()> {
                if self.empty_equipment {
                    inventory
                        .equipment()
                        .get(EquipmentSlot::Head)
                        .write()
                        .count = 0;
                } else {
                    inventory.get(0).expect("hotbar slot").write().count = 0;
                }
                Ok(true)
            }
            fn is_server_level(&self, level: bool) -> bool {
                level
            }
            fn item_tick(
                &mut self,
                _: &mut PlayerInventory<u32, u8, i64>,
                item: u32,
                _: StackRef<u32, u8, i64>,
                _: bool,
                slot: Option<EquipmentSlot>,
            ) -> Result<(), ()> {
                self.seen.push((item, slot));
                Ok(())
            }
        }
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        let proto = || Prototype::new([(1u8, 10i64)]);
        let held = stacks.create(7, 1, proto());
        held.write().pop_time = 5;
        inv.set(0, held.clone()).expect("hotbar slot");
        inv.set(10, stacks.create(8, 1, proto())).expect("storage slot");
        let head = stacks.create(10, 1, proto());
        head.write().pop_time = 5;
        inv.equipment().set(EquipmentSlot::Head, head.clone());

        let mut world = World { empty_equipment: false, seen: Vec::new() };
        tick_inventory(&mut world, &mut inv).expect("inventory tick");
        assert_eq!(world.seen, [(8, None)]);
        assert_eq!(held.read().pop_time, 5);

        let mut world = World { empty_equipment: true, seen: Vec::new() };
        tick_equipment(&mut world, &mut inv).expect("equipment tick");
        assert!(world.seen.is_empty());
        assert_eq!(head.read().pop_time, 5);
    }

    #[test]
    fn server_gate_is_resolved_once_per_scan() {
        use crate::{
            component_patch::Prototype, item_stack_refs::ItemStacks,
            player_inventory::EntityEquipment,
        };
        use std::cell::Cell;
        // Horizon's gate is a ServerLevel type test, fixed for the
        // whole tick. Re-asking it per stack let the first
        // `item_tick` callback flip the world's state and silently
        // suppress every later stack's dispatch in the same scan.
        struct World {
            server: bool,
            level_calls: usize,
            gate_calls: Cell<usize>,
            seen: Vec<(u32, Option<EquipmentSlot>)>,
        }
        impl InventoryTickWorld<u32, u8, i64> for World {
            type Error = ();
            type Level = bool;
            fn level(
                &mut self,
                _: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<bool, ()> {
                self.level_calls += 1;
                Ok(true)
            }
            fn is_server_level(&self, level: bool) -> bool {
                self.gate_calls.set(self.gate_calls.get() + 1);
                level && self.server
            }
            fn item_tick(
                &mut self,
                _: &mut PlayerInventory<u32, u8, i64>,
                item: u32,
                _: StackRef<u32, u8, i64>,
                _: bool,
                slot: Option<EquipmentSlot>,
            ) -> Result<(), ()> {
                self.seen.push((item, slot));
                self.server = false;
                Ok(())
            }
        }
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        let proto = || Prototype::new([(1u8, 10i64)]);
        inv.set(0, stacks.create(7, 1, proto())).expect("hotbar slot");
        inv.set(10, stacks.create(8, 1, proto())).expect("storage slot");
        inv.equipment()
            .set(EquipmentSlot::Feet, stacks.create(11, 1, proto()));
        inv.equipment()
            .set(EquipmentSlot::Head, stacks.create(10, 1, proto()));

        let mut world = World {
            server: true,
            level_calls: 0,
            gate_calls: Cell::new(0),
            seen: Vec::new(),
        };
        tick_inventory(&mut world, &mut inv).expect("inventory tick");
        assert_eq!(
            world.seen,
            [(7, Some(EquipmentSlot::MainHand)), (8, None)]
        );
        assert_eq!(world.gate_calls.get(), 1);

        world.server = true;
        world.gate_calls.set(0);
        world.seen.clear();
        tick_equipment(&mut world, &mut inv).expect("equipment tick");
        assert_eq!(
            world.seen,
            [
                (11, Some(EquipmentSlot::Feet)),
                (10, Some(EquipmentSlot::Head)),
            ]
        );
        assert_eq!(world.gate_calls.get(), 1);

        // Laziness is preserved: an all-empty inventory asks for
        // neither the level nor the gate, in either scan.
        let mut empty = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        let mut world = World {
            server: true,
            level_calls: 0,
            gate_calls: Cell::new(0),
            seen: Vec::new(),
        };
        tick_inventory(&mut world, &mut empty).expect("empty inventory tick");
        tick_equipment(&mut world, &mut empty).expect("empty equipment tick");
        assert!(world.seen.is_empty());
        assert_eq!((world.level_calls, world.gate_calls.get()), (0, 0));
    }

    #[test]
    fn in_place_empty_scan_still_ticks_level_callback_replacement_once() {
        use crate::{
            component_patch::Prototype, item_stack_refs::ItemStacks,
            player_inventory::EntityEquipment,
        };
        // The scan reads each cell's empty fact in place and
        // clones only the cell about to tick, after any `level`
        // callback. That must preserve the re-read semantics: a
        // replacement the callback installs in the triggering
        // cell ticks (once, as the selected main hand), the
        // displaced original does not, and later occupied cells
        // still tick in order with the level resolved once.
        struct World {
            level_calls: usize,
            replacement: Option<StackRef<u32, u8, i64>>,
            seen: Vec<(u32, Option<EquipmentSlot>)>,
        }
        impl InventoryTickWorld<u32, u8, i64> for World {
            type Error = ();
            type Level = bool;
            fn level(
                &mut self,
                inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<bool, ()> {
                self.level_calls += 1;
                let replacement = self.replacement.take().expect("replacement");
                inventory.set(1, replacement).expect("hotbar slot");
                Ok(true)
            }
            fn is_server_level(&self, level: bool) -> bool {
                level
            }
            fn item_tick(
                &mut self,
                _: &mut PlayerInventory<u32, u8, i64>,
                item: u32,
                _: StackRef<u32, u8, i64>,
                _: bool,
                slot: Option<EquipmentSlot>,
            ) -> Result<(), ()> {
                self.seen.push((item, slot));
                Ok(())
            }
        }
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        let proto = || Prototype::new([(1u8, 10i64)]);
        // Cell 0 stays empty: the level must not resolve for it.
        let original = stacks.create(7, 1, proto());
        original.write().pop_time = 5;
        inv.set(1, original.clone()).expect("hotbar slot");
        inv.set(10, stacks.create(8, 1, proto())).expect("storage slot");
        inv.set_selected(1).expect("hotbar selection");
        let replacement = stacks.create(9, 1, proto());
        replacement.write().pop_time = 5;

        let mut world = World {
            level_calls: 0,
            replacement: Some(replacement.clone()),
            seen: Vec::new(),
        };
        tick_inventory(&mut world, &mut inv).expect("inventory tick");
        assert_eq!(world.level_calls, 1);
        assert_eq!(
            world.seen,
            [(9, Some(EquipmentSlot::MainHand)), (8, None)]
        );
        assert_eq!(original.read().pop_time, 5);
        assert_eq!(replacement.read().pop_time, 4);
    }
}
