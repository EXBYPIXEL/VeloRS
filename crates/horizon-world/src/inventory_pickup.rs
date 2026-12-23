//! Player inventory resource insertion. The source stack is consumed in place;
//! callbacks can mutate aliased stacks or inventory slots at native boundaries.
//!
//! Horizon copy above the Bedrock adapter at the bottom of this file
//! (`Inventory.add` / `addResource` / `getSlotWithRemainingSpace`): merge
//! into the selected slot first, then the offhand, then slots 0..36; only
//! when no merge target has room does the first free main slot take a new
//! stack, repeating until the source is consumed or nowhere fits. A damaged
//! source is never merged: it is placed whole in the first free slot.
//!
//! Bedrock harmonization (`bedrock_pickup_plan`): the live Bedrock inventory
//! keeps damage/enchantments in side-tables keyed by stack id and bundle
//! contents on the stack, so identity-bearing stacks cannot be represented
//! as the generic `StackRef` cells without losing that identity. The caller
//! therefore supplies plain cell snapshots (live count, whether the cell may
//! merge with the incoming stack -- same item/components, no side-data on
//! either side -- and whether the cell is empty, ghost cells included) and
//! executes the returned placements, preserving stack ids, ghost purging and
//! re-id rules itself. The ordering/amount decision is owned here, once.
//! `whole` widens Horizon's damaged-source rule to every Bedrock
//! identity-bearing stack (damaged, enchanted, or a filled bundle): placed
//! whole in the first free main slot, never merged, never split, and an
//! over-limit whole stack is reported back entire as leftover. Creative
//! infinite-materials consumption is not applied on this path: the Bedrock
//! caller reports leftover and the server drops it, as before.
//!
//! Wiring (honest): the production caller is `bedrock_pickup_plan` only
//! (`src/inventory.rs` `add_to_inventory`, reached from server/commands
//! pickup and give paths). The generic Horizon `add`/`PickupHooks` surface
//! above it is reached only through `extra_items::deliver`, which has no
//! production caller in the live tree (the server uses
//! `extra_items::plain_delivery`); it stays `pub` only because
//! `extra_items`' public signatures name it, and must not be counted as
//! live. `slot_with_space` has no caller outside this file and is
//! `pub(crate)`.
use crate::{
    item_stack_refs::StackRef,
    player_inventory::{InventoryError, InventoryRules, PlayerInventory},
};
#[derive(Debug)]
pub enum PickupError<E> {
    Inventory(InventoryError),
    Callback(E),
}
pub trait PickupHooks<I, K, V>: InventoryRules<I, K, V> {
    type Error;
    fn item_max_stack_size(&self, stack: &StackRef<I, K, V>) -> i32;
    fn max_stack_size(
        &mut self,
        inventory: &mut PlayerInventory<I, K, V>,
    ) -> Result<i32, Self::Error>;
    fn infinite_materials(
        &mut self,
        inventory: &mut PlayerInventory<I, K, V>,
    ) -> Result<bool, Self::Error>;
}
fn limit<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq, H: PickupHooks<I, K, V>>(
    inv: &mut PlayerInventory<I, K, V>,
    stack: &StackRef<I, K, V>,
    hooks: &mut H,
) -> Result<i32, PickupError<H::Error>> {
    let max = hooks.max_stack_size(inv).map_err(PickupError::Callback)?;
    Ok(max.min(hooks.item_max_stack_size(stack)))
}
fn remaining<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq, H: PickupHooks<I, K, V>>(
    inv: &mut PlayerInventory<I, K, V>,
    target: &StackRef<I, K, V>,
    stack: &StackRef<I, K, V>,
    hooks: &mut H,
) -> Result<bool, PickupError<H::Error>> {
    if target.read().is_empty()
        || !target.read().same_item_components(&stack.read())
        || hooks.item_max_stack_size(target) <= 1
        || hooks.is_damaged(target)
    {
        return Ok(false);
    }
    let count = target.read().count();
    Ok(count < limit(inv, target, hooks)?)
}
pub(crate) fn slot_with_space<
    I: Copy + Eq,
    K: Clone + Eq,
    V: Clone + PartialEq,
    H: PickupHooks<I, K, V>,
>(
    inv: &mut PlayerInventory<I, K, V>,
    stack: &StackRef<I, K, V>,
    hooks: &mut H,
) -> Result<i32, PickupError<H::Error>> {
    let target = inv.selected_item();
    if remaining(inv, &target, stack, hooks)? {
        return Ok(inv.selected() as i32);
    }
    let target = inv.get(40).expect("offhand");
    if remaining(inv, &target, stack, hooks)? {
        return Ok(40);
    }
    for i in 0..36 {
        let target = inv.get(i).expect("valid slot");
        if remaining(inv, &target, stack, hooks)? {
            return Ok(i);
        }
    }
    Ok(-1)
}
fn uninstall_ghost<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq>(
    inv: &mut PlayerInventory<I, K, V>,
    index: i32,
    installed: &Option<(StackRef<I, K, V>, StackRef<I, K, V>)>,
) {
    // Restore the original empty cell only while the slot still holds
    // the installed zero-count copy and that copy is still empty: a
    // callback may have replaced the slot or grown the copy into a
    // real stack, and neither is ours to delete.
    if let Some((original, copy)) = installed {
        if copy.read().is_empty()
            && inv
                .get(index)
                .is_ok_and(|cell| cell.same_reference(copy))
        {
            let _ = inv.set(index, original.clone());
        }
    }
}
fn add_resource<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq, H: PickupHooks<I, K, V>>(
    inv: &mut PlayerInventory<I, K, V>,
    index: i32,
    stack: &StackRef<I, K, V>,
    hooks: &mut H,
) -> Result<i32, PickupError<H::Error>> {
    let count = stack.read().count();
    let mut target = inv.get(index).map_err(PickupError::Inventory)?;
    if target.same_reference(stack) {
        // The source already is the target cell (an aliased stack the
        // inventory itself holds, picked as its own merge target or
        // named by an explicit index). Growing it and then writing
        // back the leftover would zero the one shared object: the
        // stack vanishes and the add still reports success. There is
        // nowhere for it to move to, so report no progress untouched.
        return Ok(count);
    }
    // An explicit index (or a callback mutating slots between the
    // scan and here) can name a stack the scan path's `remaining`
    // check would never pick: a different item/components, or a
    // damaged stack. Growing it anyway drains the source into that
    // stack -- the incoming items transmute into the target's
    // item/components, or inflate a damaged stack that must never
    // merge. An ineligible target is no progress, untouched.
    if !target.read().is_empty()
        && (!target.read().same_item_components(&stack.read()) || hooks.is_damaged(&target))
    {
        return Ok(count);
    }
    // An empty target gets a zero-count copy of the source installed
    // before the limit is known (the limit reads the target's item).
    // If the limit callback then errors, or the room turns out
    // non-positive, that copy must not stay behind: a failed add
    // would otherwise mutate the inventory, leaving a ghost stack of
    // the incoming item (count 0) in the slot -- visible as the held
    // or worn item to any reader that checks the item before the
    // count. Remember the original empty cell so the no-progress
    // exits below can restore it.
    let mut installed = None;
    if target.read().is_empty() {
        let original = target.clone();
        target = inv.stacks().resolve(stack.read().copy_with_count(0));
        inv.set(index, target.clone())
            .map_err(PickupError::Inventory)?;
        installed = Some((original, target.clone()));
    }
    let max = match limit(inv, &target, hooks) {
        Ok(max) => max,
        Err(error) => {
            uninstall_ghost(inv, index, &installed);
            return Err(error);
        }
    };
    // The limit callback receives `&mut PlayerInventory` and can
    // mutate slots at that boundary: it may have replaced this slot
    // (growing the now-detached target would drain the source into
    // nowhere), emptied or re-itemed the target, or shrunk/grown
    // the source itself (the pre-callback `count` would then
    // duplicate or vanish the difference). Re-validate that the
    // slot still holds this target and the target is still a legal
    // merge/place cell, and re-read the source count, before any
    // item moves. An empty target is only legal as the ghost copy
    // installed above, still carrying the source's item; a
    // pre-existing stack the callback emptied is no progress (a
    // retry places a fresh ghost). No progress here is untouched:
    // the replacement slot is the callback's, not ours to restore.
    let eligible = inv
        .get(index)
        .is_ok_and(|cell| cell.same_reference(&target))
        && {
            let target_read = target.read();
            if target_read.is_empty() {
                installed.is_some() && target_read.item() == stack.read().item()
            } else {
                let same = target_read.same_item_components(&stack.read());
                drop(target_read);
                same && !hooks.is_damaged(&target)
            }
        };
    if !eligible {
        uninstall_ghost(inv, index, &installed);
        return Ok(stack.read().count());
    }
    let count = stack.read().count();
    let amount = count.min(max.wrapping_sub(target.read().count()));
    // An explicit index can name an overfull target (count already
    // above the limit, e.g. an overstacked stack), which the scan
    // path's `remaining` check would never pick: the room is then
    // negative, and growing by it would shrink the target while
    // `count - amount` inflates the source -- items move backwards
    // out of the slot into the pickup. No room is no progress.
    if amount <= 0 {
        uninstall_ghost(inv, index, &installed);
        return Ok(count);
    }
    let count = count.wrapping_sub(amount);
    target.write().grow(amount);
    target.write().pop_time = 5;
    Ok(count)
}
fn lives_in_inventory<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq>(
    inv: &PlayerInventory<I, K, V>,
    stack: &StackRef<I, K, V>,
) -> bool {
    // The 0..=42 scan never addresses the equipment map's MainHand
    // entry (it has no inventory index: the selected hotbar cell
    // owns the main hand), so a stack aliased only there read as
    // external. Scan the populated equipment entries too; unset
    // slots fabricate nothing (`entries` walks only populated ones).
    (0..=42).any(|i| inv.get(i).is_ok_and(|cell| cell.same_reference(stack)))
        || inv
            .equipment()
            .entries()
            .iter()
            .any(|(_, cell)| cell.same_reference(stack))
}
pub fn add<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq, H: PickupHooks<I, K, V>>(
    inv: &mut PlayerInventory<I, K, V>,
    mut index: i32,
    stack: &StackRef<I, K, V>,
    hooks: &mut H,
) -> Result<bool, PickupError<H::Error>> {
    if stack.read().is_empty() {
        return Ok(false);
    }
    // An explicit index outside the 36 item slots plus equipment
    // (36..=42) names no cell: `PlayerInventory::get`/`set` answer it
    // with a detached EMPTY / a no-op, so `add_resource` would grow
    // that detached copy, drain the source and report success for
    // items that landed nowhere. Reject it before any mutation.
    if !(-1..=42).contains(&index) {
        return Err(PickupError::Inventory(InventoryError::Index));
    }
    // A non-empty stack that is itself a cell of this inventory
    // (storage, equipment, or the MainHand equipment entry) is
    // already stored, not a pickup awaiting insertion, and must
    // not enter either path below: the damaged path's
    // `copy_and_clear` moved it into the first free slot and
    // emptied its own cell (an explicit self-index replaced the
    // held reference with a copy, emptying every other alias),
    // the merge path drained it into other slots, and a
    // MainHand-only alias -- invisible to the old 0..=42 scan --
    // duplicated into a free slot or was cleared outright by
    // infinite materials on a full inventory. Horizon pickups
    // are freshly created external stacks, so this aliasing is
    // a caller bug; the guard keeps it a no-op instead of a
    // move, duplication, or deletion.
    if lives_in_inventory(inv, stack) {
        return Ok(false);
    }
    if hooks.is_damaged(stack) {
        if index == -1 {
            index = inv.free_slot();
        }
        // Damaged stacks only ever land in an ordinary slot
        // (`set_non_equipment`); an explicit equipment index must
        // error here, before `copy_and_clear` empties the source
        // into a copy that then has nowhere to go.
        if index >= 36 {
            return Err(PickupError::Inventory(InventoryError::Index));
        }
        if index >= 0 {
            // An explicit index can name an occupied slot: damaged
            // stacks never merge, so `set_non_equipment` would
            // replace the stack already there, destroying it while
            // `copy_and_clear` drains the source and the add still
            // reports success. An occupied target is no progress,
            // untouched -- source included, even under infinite
            // materials, so the caller can retry a free slot.
            if !inv
                .get(index)
                .expect("validated ordinary slot")
                .read()
                .is_empty()
            {
                return Ok(false);
            }
            // copyAndClear is evaluated before List.set validates its index.
            let copy = inv.stacks().resolve(stack.write().copy_and_clear());
            inv.set_non_equipment(index, copy)
                .map_err(PickupError::Inventory)?;
            inv.get(index)
                .expect("validated ordinary slot")
                .write()
                .pop_time = 5;
            return Ok(true);
        }
        let original = stack.read().count();
        if !lives_in_inventory(inv, stack)
            && hooks
                .infinite_materials(inv)
                .map_err(PickupError::Callback)?
        {
            // The callback receives `&mut PlayerInventory` and can
            // install the source stack into a slot during the query;
            // the pre-callback alias check no longer holds then, and
            // clearing would delete the now-held stack, not consume
            // a pickup. It can likewise resize the source itself:
            // growing it would let the clear delete pieces that
            // never entered this add, and emptying it would make
            // the clear report a consumption that never happened.
            // As in the plain path below, only clear a stack that
            // is still external and still holds exactly the count
            // it entered with.
            if lives_in_inventory(inv, stack) || stack.read().count() != original {
                return Ok(false);
            }
            stack.write().count = 0;
            return Ok(true);
        }
        return Ok(false);
    }
    // Horizon keeps the count the stack entered with (`int i =
    // stack.getCount()`) across the whole loop: the per-iteration count
    // only decides whether another pass can make progress, while the
    // infinite-materials clear and the any-added result compare against
    // the original. Comparing against the last iteration instead made a
    // partially added stack report "nothing added" once it got stuck,
    // and let infinite materials silently clear that live remainder.
    let original = stack.read().count();
    loop {
        let before = stack.read().count();
        let left = if index == -1 {
            let mut slot = slot_with_space(inv, stack, hooks)?;
            if slot == -1 {
                slot = inv.free_slot();
            }
            if slot == -1 {
                stack.read().count()
            } else {
                add_resource(inv, slot, stack, hooks)?
            }
        } else {
            add_resource(inv, index, stack, hooks)?
        };
        stack.write().count = left;
        if stack.read().is_empty() || stack.read().count() >= before {
            break;
        }
    }
    // The infinite-materials clear below must not fire when the
    // source stack lives in this inventory: clearing it would delete
    // the held stack itself (the aliased no-progress case above), not
    // consume a pickup.
    if stack.read().count() == original
        && !lives_in_inventory(inv, stack)
        && hooks
            .infinite_materials(inv)
            .map_err(PickupError::Callback)?
    {
        // As in the damaged path above, the callback can install
        // the source into the inventory (or grow it) during the
        // query; only clear a stack that is still external and
        // still holds exactly the count it entered with.
        if !lives_in_inventory(inv, stack) && stack.read().count() == original {
            stack.write().count = 0;
            return Ok(true);
        }
    }
    Ok(stack.read().count() < original)
}

/// One Bedrock inventory cell as seen by [`bedrock_pickup_plan`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BedrockPickupCell {
    /// Live stack count; 0 for an empty/ghost cell.
    pub count: i32,
    /// The live stack may merge with the incoming stack (same
    /// item/components and no identity-bearing side-data).
    pub mergeable: bool,
    /// No live stack occupies the cell (absent or count <= 0 ghost).
    pub empty: bool,
}

impl BedrockPickupCell {
    pub const EMPTY: Self = Self {
        count: 0,
        mergeable: false,
        empty: true,
    };
}

/// Where a placement lands. New stacks only ever land in main slots
/// (Horizon `getFreeSlot` scans the 36 item slots); the offhand only
/// ever receives merges (`getSlotWithRemainingSpace` checks it second).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedrockPickupSlot {
    Inventory(usize),
    Offhand,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedrockPickupPlacement {
    /// Grow the live stack already in the slot by `amount`.
    Merge {
        slot: BedrockPickupSlot,
        amount: i32,
    },
    /// Put a fresh stack of `amount` into the empty main slot.
    Place { slot: usize, amount: i32 },
    /// Put the identity-bearing incoming stack whole into the empty
    /// main slot, preserving its identity.
    PlaceWhole { slot: usize },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BedrockPickupPlan {
    pub placements: Vec<BedrockPickupPlacement>,
    /// Pieces that fit nowhere; the caller drops/reports them.
    pub leftover: i32,
}

/// Horizon `Inventory.add(-1, stack)` over Bedrock cell snapshots.
/// `selected` is the hotbar selection (0..9); `limit` is the incoming
/// item's max stack size; `whole` is the damaged/identity-bearing rule.
pub fn bedrock_pickup_plan(
    selected: usize,
    inventory: &[BedrockPickupCell],
    offhand: Option<BedrockPickupCell>,
    incoming_count: i32,
    limit: i32,
    whole: bool,
) -> BedrockPickupPlan {
    if incoming_count <= 0 {
        return BedrockPickupPlan {
            placements: Vec::new(),
            leftover: 0,
        };
    }
    // A non-positive limit fits nowhere, whole or split: report the
    // stack entire instead of scanning cells that cannot take it.
    if limit <= 0 {
        return BedrockPickupPlan {
            placements: Vec::new(),
            leftover: incoming_count,
        };
    }
    // Horizon scans exactly the 36 item slots (`getFreeSlot` /
    // `getSlotWithRemainingSpace`); cells past 35 (armor/offhand mirrors
    // a caller might append) must never receive a placement -- the
    // executing caller indexes its 36-slot inventory by slot.
    let inventory = &inventory[..inventory.len().min(36)];
    // A free slot is empty *and* carries no live count. A cell
    // mislabelled empty with count > 0 still holds a stack; placing
    // into it would make the executing caller overwrite/purge that
    // stack, so it is occupied for placement (whole or split), just
    // as a count <= 0 ghost is never a merge target below.
    let is_free = |c: &BedrockPickupCell| c.empty && c.count <= 0;
    if whole {
        // Never split an identity-bearing stack: over-limit or no free
        // main slot reports the whole stack back as leftover.
        if incoming_count > limit {
            return BedrockPickupPlan {
                placements: Vec::new(),
                leftover: incoming_count,
            };
        }
        return match inventory.iter().position(is_free) {
            Some(slot) => BedrockPickupPlan {
                placements: vec![BedrockPickupPlacement::PlaceWhole { slot }],
                leftover: 0,
            },
            None => BedrockPickupPlan {
                placements: Vec::new(),
                leftover: incoming_count,
            },
        };
    }
    // Working copy on the stack: the scan is capped at 36 cells above,
    // so the mutable snapshot never needs a heap allocation per pickup.
    let mut cells_buf = [BedrockPickupCell::EMPTY; 36];
    cells_buf[..inventory.len()].copy_from_slice(inventory);
    let cells: &mut [BedrockPickupCell] = &mut cells_buf[..inventory.len()];
    let mut offhand = offhand;
    let mut placements = Vec::new();
    // Placement-count upper bound: each placement moves at least one
    // piece (`limit >= 1` here) into a distinct cell -- a main slot
    // or the offhand -- so there are at most
    // `min(incoming_count, cells.len() + 1)` of them. Reserving that
    // bound only once a second placement is known to exist keeps the
    // common zero/one-placement plan allocation-identical to a plain
    // `Vec::new`, while a many-placement plan grows once to the bound
    // instead of doubling through 4/8/16/32/64 (five allocations and
    // capacity 64 for the 37-placement maximum, versus two and 37).
    let placement_bound = incoming_count.min(cells.len() as i32 + 1) as usize;
    let mut remaining = incoming_count;
    // Monotonic scan cursors instead of rescanning all 36 cells per
    // placement: counts in this snapshot only grow, and every merge or
    // place fills its cell to the limit (or exhausts `remaining`), so
    // a cell once passed over -- no merge room, or not free -- can
    // never qualify later, and a placed cell is full, never a new
    // merge target. The selected/offhand priority checks above the
    // scan are unchanged, so the placement order is identical.
    // Unstackable items (`limit <= 1`) never merge at all: the merge
    // scan starts exhausted.
    let mut merge_scan = if limit > 1 { 0 } else { cells.len() };
    let mut free_scan = 0usize;
    // Horizon `remaining`: a merge target is a live, same-component,
    // undamaged stack of a stackable item with room under the limit.
    // `mergeable` already encodes same-component/undamaged/no-side-data.
    let has_room = |cell: &BedrockPickupCell| {
        // count > 0: a ghost/negative-count cell is empty by contract;
        // if a caller mislabels one occupied+mergeable, merging into it
        // would grant `limit - count` > limit pieces and overfill.
        !cell.empty && cell.mergeable && limit > 1 && cell.count > 0 && cell.count < limit
    };
    while remaining > 0 {
        // getSlotWithRemainingSpace: selected, offhand, then 0..36.
        // `selected` is a hotbar index (0..9); an out-of-hotbar value
        // must not promote that slot ahead of the 0..36 scan.
        let target = if selected < 9 && selected < cells.len() && has_room(&cells[selected]) {
            Some(BedrockPickupSlot::Inventory(selected))
        } else if offhand.as_ref().is_some_and(has_room) {
            Some(BedrockPickupSlot::Offhand)
        } else {
            match cells[merge_scan..].iter().position(has_room) {
                Some(offset) => {
                    let slot = merge_scan + offset;
                    merge_scan = slot + 1;
                    Some(BedrockPickupSlot::Inventory(slot))
                }
                None => {
                    // No merge room anywhere and none can appear (see
                    // the cursor note above): never scan again.
                    merge_scan = cells.len();
                    None
                }
            }
        };
        if let Some(slot) = target {
            let cell = match slot {
                BedrockPickupSlot::Inventory(i) => &mut cells[i],
                BedrockPickupSlot::Offhand => offhand.as_mut().expect("checked above"),
            };
            let amount = limit.saturating_sub(cell.count).min(remaining);
            if amount <= 0 {
                break;
            }
            cell.count = cell.count.saturating_add(amount);
            remaining -= amount;
            if placements.len() == 1 {
                placements.reserve(placement_bound - 1);
            }
            placements.push(BedrockPickupPlacement::Merge { slot, amount });
            continue;
        }
        // No merge room anywhere: first free main slot takes a new stack
        // (addResource into the free slot), then the loop re-checks merge
        // space exactly as Horizon's add loop does.
        let Some(offset) = cells[free_scan..].iter().position(is_free) else {
            break;
        };
        let slot = free_scan + offset;
        let amount = limit.min(remaining);
        if amount <= 0 {
            break;
        }
        free_scan = slot + 1;
        cells[slot] = BedrockPickupCell {
            count: amount,
            mergeable: true,
            empty: false,
        };
        remaining -= amount;
        if placements.len() == 1 {
            placements.reserve(placement_bound - 1);
        }
        placements.push(BedrockPickupPlacement::Place { slot, amount });
    }
    BedrockPickupPlan {
        placements,
        leftover: remaining,
    }
}

#[cfg(test)]
mod bedrock_tests {
    use super::{
        bedrock_pickup_plan, BedrockPickupCell, BedrockPickupPlacement, BedrockPickupSlot,
    };

    fn cell(count: i32) -> BedrockPickupCell {
        BedrockPickupCell {
            count,
            mergeable: true,
            empty: false,
        }
    }
    fn blocked(count: i32) -> BedrockPickupCell {
        BedrockPickupCell {
            count,
            mergeable: false,
            empty: false,
        }
    }
    fn inv(cells: &[(usize, BedrockPickupCell)]) -> Vec<BedrockPickupCell> {
        let mut v = vec![BedrockPickupCell::EMPTY; 36];
        for &(i, c) in cells {
            v[i] = c;
        }
        v
    }

    #[test]
    fn selected_then_offhand_then_slots_merge_before_free() {
        // Selected (3) and an earlier slot (0) both have room, offhand
        // too: Horizon order is selected, offhand, then 0..36, and the
        // free slots are only used once no merge target has room.
        let cells = inv(&[(0, cell(60)), (3, cell(62))]);
        let plan = bedrock_pickup_plan(3, &cells, Some(cell(63)), 100, 64, false);
        assert_eq!(
            plan.placements,
            vec![
                BedrockPickupPlacement::Merge {
                    slot: BedrockPickupSlot::Inventory(3),
                    amount: 2
                },
                BedrockPickupPlacement::Merge {
                    slot: BedrockPickupSlot::Offhand,
                    amount: 1
                },
                BedrockPickupPlacement::Merge {
                    slot: BedrockPickupSlot::Inventory(0),
                    amount: 4
                },
                BedrockPickupPlacement::Place { slot: 1, amount: 64 },
                BedrockPickupPlacement::Place { slot: 2, amount: 29 },
            ]
        );
        assert_eq!(plan.leftover, 0);
    }

    #[test]
    fn merge_then_empty_and_full_leftover() {
        let cells = inv(&[(5, cell(60))]);
        let plan = bedrock_pickup_plan(0, &cells, Some(BedrockPickupCell::EMPTY), 100, 64, false);
        assert_eq!(
            plan.placements,
            vec![
                BedrockPickupPlacement::Merge {
                    slot: BedrockPickupSlot::Inventory(5),
                    amount: 4
                },
                BedrockPickupPlacement::Place { slot: 0, amount: 64 },
                BedrockPickupPlacement::Place { slot: 1, amount: 32 },
            ]
        );
        assert_eq!(plan.leftover, 0);
        let full = inv(&(0..36).map(|i| (i, blocked(64))).collect::<Vec<_>>());
        let plan = bedrock_pickup_plan(0, &full, Some(blocked(64)), 10, 64, false);
        assert!(plan.placements.is_empty());
        assert_eq!(plan.leftover, 10);
    }

    #[test]
    fn whole_stack_places_unsplit_or_reports_entire() {
        // Identity-bearing (damaged/enchanted/filled bundle): first free
        // main slot even when a merge target has room; offhand never
        // receives it.
        let cells = inv(&[(0, cell(1)), (1, blocked(64))]);
        let plan = bedrock_pickup_plan(0, &cells, Some(BedrockPickupCell::EMPTY), 1, 1, true);
        assert_eq!(
            plan.placements,
            vec![BedrockPickupPlacement::PlaceWhole { slot: 2 }]
        );
        assert_eq!(plan.leftover, 0);
        // Over-limit whole stack: reported entire, nothing placed.
        let plan = bedrock_pickup_plan(0, &cells, None, 2, 1, true);
        assert!(plan.placements.is_empty());
        assert_eq!(plan.leftover, 2);
        // No free slot: entire leftover.
        let full = inv(&(0..36).map(|i| (i, blocked(1))).collect::<Vec<_>>());
        let plan = bedrock_pickup_plan(0, &full, None, 1, 1, true);
        assert!(plan.placements.is_empty());
        assert_eq!(plan.leftover, 1);
    }

    #[test]
    fn partial_add_reports_added_and_keeps_remainder() {
        // Horizon `Inventory.add`: one free slot takes 64 of 100, then
        // the loop is stuck with 36 left. That is still "added" (true),
        // and infinite materials must not clear the live remainder --
        // both compare against the count the stack entered with, not
        // the last iteration's count.
        use crate::{
            component_patch::Prototype,
            inventory_pickup::{add, PickupHooks},
            item_stack_refs::{ItemStacks, StackRef},
            player_inventory::{EntityEquipment, InventoryRules, PlayerInventory},
        };
        struct Hooks;
        impl InventoryRules<u32, u8, i64> for Hooks {
            fn is_enchanted(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
            fn is_damaged(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
            fn has_custom_name(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
        }
        impl PickupHooks<u32, u8, i64> for Hooks {
            type Error = ();
            fn item_max_stack_size(&self, _stack: &StackRef<u32, u8, i64>) -> i32 {
                64
            }
            fn max_stack_size(
                &mut self,
                _inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<i32, Self::Error> {
                Ok(64)
            }
            fn infinite_materials(
                &mut self,
                _inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<bool, Self::Error> {
                Ok(true)
            }
        }
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        for slot in 1..36 {
            inv.set(slot, stacks.create(2, 64, Prototype::new([])))
                .expect("valid slot");
        }
        let incoming = stacks.create(1, 100, Prototype::new([]));
        assert!(add(&mut inv, -1, &incoming, &mut Hooks).expect("add"));
        assert_eq!(incoming.read().count(), 36);
        assert_eq!(inv.get(0).expect("slot 0").read().count(), 64);
    }

    #[test]
    fn unstackable_places_one_per_free_slot_never_merges() {
        let cells = inv(&[(0, cell(1))]);
        let plan = bedrock_pickup_plan(0, &cells, Some(cell(1)), 3, 1, false);
        assert_eq!(
            plan.placements,
            vec![
                BedrockPickupPlacement::Place { slot: 1, amount: 1 },
                BedrockPickupPlacement::Place { slot: 2, amount: 1 },
                BedrockPickupPlacement::Place { slot: 3, amount: 1 },
            ]
        );
        assert_eq!(plan.leftover, 0);
        // Non-positive incoming is a no-op, never a subtraction.
        let plan = bedrock_pickup_plan(0, &cells, None, -5, 64, false);
        assert!(plan.placements.is_empty());
        assert_eq!(plan.leftover, 0);
    }

    #[test]
    fn plan_never_escapes_the_36_main_slots_or_hotbar_selection() {
        // Caller appends armor/offhand mirrors past slot 35: free cells
        // there are not main slots and must stay untouched, whole or not.
        let mut cells = inv(&(0..36).map(|i| (i, blocked(64))).collect::<Vec<_>>());
        cells.extend([BedrockPickupCell::EMPTY; 4]);
        for whole in [false, true] {
            let plan = bedrock_pickup_plan(0, &cells, None, 10, 64, whole);
            assert!(plan.placements.is_empty(), "whole={whole}");
            assert_eq!(plan.leftover, 10);
        }
        // Out-of-hotbar `selected` does not jump the 0..36 merge scan.
        let cells = inv(&[(0, cell(60)), (20, cell(60))]);
        let plan = bedrock_pickup_plan(20, &cells, None, 4, 64, false);
        assert_eq!(
            plan.placements,
            vec![BedrockPickupPlacement::Merge {
                slot: BedrockPickupSlot::Inventory(0),
                amount: 4
            }]
        );
        assert_eq!(plan.leftover, 0);
    }

    #[test]
    fn mislabelled_ghost_cell_never_absorbs_more_than_the_limit() {
        // Occupied+mergeable but count <= 0 violates the cell contract
        // (ghosts are EMPTY); it must not become a merge target granting
        // limit - (-5) pieces. The stack places in a real free slot.
        let ghost = BedrockPickupCell {
            count: -5,
            mergeable: true,
            empty: false,
        };
        let cells = inv(&[(0, ghost)]);
        let plan = bedrock_pickup_plan(0, &cells, Some(ghost), 64, 64, false);
        assert_eq!(
            plan.placements,
            vec![BedrockPickupPlacement::Place { slot: 1, amount: 64 }]
        );
        assert_eq!(plan.leftover, 0);
        // Degenerate limit: nothing merges or places, all leftover.
        let plan = bedrock_pickup_plan(0, &cells, None, 5, 0, false);
        assert!(plan.placements.is_empty());
        assert_eq!(plan.leftover, 5);
    }

    #[test]
    fn mislabelled_empty_cell_with_live_count_is_never_overwritten() {
        // empty=true but count > 0 violates the cell contract (empty
        // cells carry count 0); the cell still holds a live stack, so
        // neither a split Place nor a PlaceWhole may land on it -- the
        // caller would overwrite/purge that stack. The next real free
        // slot is used, and with none the stack is leftover entire.
        let occupied = BedrockPickupCell {
            count: 64,
            mergeable: false,
            empty: true,
        };
        let cells = inv(&[(0, occupied)]);
        for whole in [false, true] {
            let plan = bedrock_pickup_plan(0, &cells, None, 10, 64, whole);
            let expected = if whole {
                BedrockPickupPlacement::PlaceWhole { slot: 1 }
            } else {
                BedrockPickupPlacement::Place { slot: 1, amount: 10 }
            };
            assert_eq!(plan.placements, vec![expected], "whole={whole}");
            assert_eq!(plan.leftover, 0);
        }
        let mut full = inv(&(0..36).map(|i| (i, blocked(64))).collect::<Vec<_>>());
        full[0] = occupied;
        for whole in [false, true] {
            let plan = bedrock_pickup_plan(0, &full, None, 10, 64, whole);
            assert!(plan.placements.is_empty(), "whole={whole}");
            assert_eq!(plan.leftover, 10);
        }
    }

    #[test]
    fn explicit_invalid_index_errors_without_draining_the_source() {
        // Index 43+ names no cell (36 item slots + equipment 36..=42):
        // it must error untouched, not grow a detached EMPTY copy and
        // report the drained source as added. A damaged stack aimed
        // at an equipment slot (40) likewise errors before
        // copy_and_clear can empty the source into nowhere.
        use crate::{
            component_patch::Prototype,
            inventory_pickup::{add, PickupError, PickupHooks},
            item_stack_refs::{ItemStacks, StackRef},
            player_inventory::{EntityEquipment, InventoryError, InventoryRules, PlayerInventory},
        };
        struct Hooks(bool);
        impl InventoryRules<u32, u8, i64> for Hooks {
            fn is_enchanted(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
            fn is_damaged(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                self.0
            }
            fn has_custom_name(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
        }
        impl PickupHooks<u32, u8, i64> for Hooks {
            type Error = ();
            fn item_max_stack_size(&self, _stack: &StackRef<u32, u8, i64>) -> i32 {
                64
            }
            fn max_stack_size(
                &mut self,
                _inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<i32, Self::Error> {
                Ok(64)
            }
            fn infinite_materials(
                &mut self,
                _inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<bool, Self::Error> {
                Ok(false)
            }
        }
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        for (index, damaged) in [(43, false), (-2, false), (40, true), (100, true)] {
            let incoming = stacks.create(1, 10, Prototype::new([]));
            assert!(matches!(
                add(&mut inv, index, &incoming, &mut Hooks(damaged)),
                Err(PickupError::Inventory(InventoryError::Index))
            ), "index={index} damaged={damaged}");
            assert_eq!(incoming.read().count(), 10, "index={index}");
        }
        assert!((0..36).all(|i| inv.get(i).expect("slot").read().is_empty()));
    }

    #[test]
    fn aliased_source_stack_is_never_destroyed_by_its_own_add() {
        // The incoming stack is the very object slot 0 (the selection)
        // already holds: it is its own merge target. Growing it and
        // writing back the leftover used to zero the shared object --
        // the held stack vanished while `add` reported success -- and
        // infinite materials would then clear it outright. Both the
        // scan path (-1) and an explicit self-index must be a no-op.
        use crate::{
            component_patch::Prototype,
            inventory_pickup::{add, PickupHooks},
            item_stack_refs::{ItemStacks, StackRef},
            player_inventory::{EntityEquipment, InventoryRules, PlayerInventory},
        };
        struct Hooks(bool);
        impl InventoryRules<u32, u8, i64> for Hooks {
            fn is_enchanted(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
            fn is_damaged(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
            fn has_custom_name(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
        }
        impl PickupHooks<u32, u8, i64> for Hooks {
            type Error = ();
            fn item_max_stack_size(&self, _stack: &StackRef<u32, u8, i64>) -> i32 {
                64
            }
            fn max_stack_size(
                &mut self,
                _inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<i32, Self::Error> {
                Ok(64)
            }
            fn infinite_materials(
                &mut self,
                _inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<bool, Self::Error> {
                Ok(self.0)
            }
        }
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        let held = stacks.create(1, 10, Prototype::new([]));
        inv.set(0, held.clone()).expect("valid slot");
        for (index, infinite) in [(-1, false), (-1, true), (0, true)] {
            assert!(
                !add(&mut inv, index, &held, &mut Hooks(infinite)).expect("add"),
                "index={index} infinite={infinite}"
            );
            assert_eq!(held.read().count(), 10, "index={index}");
            assert_eq!(inv.get(0).expect("slot 0").read().count(), 10);
        }
    }

    #[test]
    fn explicit_add_into_overfull_slot_moves_nothing_backwards() {
        // Slot 0 already holds 100 of a 64-limit item (overstacked).
        // An explicit-index add bypasses the scan path's room check,
        // so the computed room is 64 - 100 = -36: that must be "no
        // progress", not a negative grow that shrinks the slot to 64
        // while inflating the incoming stack from 10 to 46.
        use crate::{
            component_patch::Prototype,
            inventory_pickup::{add, PickupHooks},
            item_stack_refs::{ItemStacks, StackRef},
            player_inventory::{EntityEquipment, InventoryRules, PlayerInventory},
        };
        struct Hooks;
        impl InventoryRules<u32, u8, i64> for Hooks {
            fn is_enchanted(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
            fn is_damaged(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
            fn has_custom_name(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
        }
        impl PickupHooks<u32, u8, i64> for Hooks {
            type Error = ();
            fn item_max_stack_size(&self, _stack: &StackRef<u32, u8, i64>) -> i32 {
                64
            }
            fn max_stack_size(
                &mut self,
                _inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<i32, Self::Error> {
                Ok(64)
            }
            fn infinite_materials(
                &mut self,
                _inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<bool, Self::Error> {
                Ok(false)
            }
        }
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        inv.set(0, stacks.create(1, 100, Prototype::new([])))
            .expect("valid slot");
        let incoming = stacks.create(1, 10, Prototype::new([]));
        assert!(!add(&mut inv, 0, &incoming, &mut Hooks).expect("add"));
        assert_eq!(incoming.read().count(), 10);
        assert_eq!(inv.get(0).expect("slot 0").read().count(), 100);
    }

    #[test]
    fn explicit_add_into_ineligible_slot_never_transmutes_the_source() {
        // An explicit index bypasses the scan path's merge-eligibility
        // check: slot 0 holds a different item and slot 1 a damaged
        // stack of the incoming item. Growing either would drain the
        // source into it -- transmuting the incoming items into the
        // other item, or inflating a damaged stack that must never
        // merge. Both must be no progress, everything untouched.
        use crate::{
            component_patch::Prototype,
            inventory_pickup::{add, PickupHooks},
            item_stack_refs::{ItemStacks, StackRef},
            player_inventory::{EntityEquipment, InventoryRules, PlayerInventory},
        };
        struct Hooks;
        impl InventoryRules<u32, u8, i64> for Hooks {
            fn is_enchanted(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
            fn is_damaged(&self, stack: &StackRef<u32, u8, i64>) -> bool {
                // Only the 5-count target in slot 1 is damaged; the
                // 10-count incoming stack is not.
                stack.read().count() == 5
            }
            fn has_custom_name(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
        }
        impl PickupHooks<u32, u8, i64> for Hooks {
            type Error = ();
            fn item_max_stack_size(&self, _stack: &StackRef<u32, u8, i64>) -> i32 {
                64
            }
            fn max_stack_size(
                &mut self,
                _inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<i32, Self::Error> {
                Ok(64)
            }
            fn infinite_materials(
                &mut self,
                _inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<bool, Self::Error> {
                Ok(false)
            }
        }
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        inv.set(0, stacks.create(2, 10, Prototype::new([])))
            .expect("valid slot");
        inv.set(1, stacks.create(1, 5, Prototype::new([])))
            .expect("valid slot");
        for index in [0, 1] {
            let incoming = stacks.create(1, 10, Prototype::new([]));
            assert!(
                !add(&mut inv, index, &incoming, &mut Hooks).expect("add"),
                "index={index}"
            );
            assert_eq!(incoming.read().count(), 10, "index={index}");
        }
        assert_eq!(inv.get(0).expect("slot 0").read().item(), 2);
        assert_eq!(inv.get(0).expect("slot 0").read().count(), 10);
        assert_eq!(inv.get(1).expect("slot 1").read().count(), 5);
    }

    #[test]
    fn damaged_held_stack_is_never_cleared_by_infinite_materials() {
        // Full inventory, no free slot, infinite materials: an
        // external damaged pickup is consumed whole (Horizon), but a
        // damaged stack the inventory or equipment itself holds must
        // survive -- clearing it deletes the held/worn item, it does
        // not consume a pickup. The non-damaged path already guards
        // this alias; the damaged path did not.
        use crate::{
            component_patch::Prototype,
            inventory_pickup::{add, PickupHooks},
            item_stack_refs::{ItemStacks, StackRef},
            player_inventory::{EntityEquipment, InventoryRules, PlayerInventory},
        };
        struct Hooks;
        impl InventoryRules<u32, u8, i64> for Hooks {
            fn is_enchanted(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
            fn is_damaged(&self, stack: &StackRef<u32, u8, i64>) -> bool {
                stack.read().item() == 1
            }
            fn has_custom_name(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
        }
        impl PickupHooks<u32, u8, i64> for Hooks {
            type Error = ();
            fn item_max_stack_size(&self, _stack: &StackRef<u32, u8, i64>) -> i32 {
                1
            }
            fn max_stack_size(
                &mut self,
                _inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<i32, Self::Error> {
                Ok(64)
            }
            fn infinite_materials(
                &mut self,
                _inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<bool, Self::Error> {
                Ok(true)
            }
        }
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        let held = stacks.create(1, 1, Prototype::new([]));
        inv.set(0, held.clone()).expect("valid slot");
        for slot in 1..36 {
            inv.set(slot, stacks.create(2, 64, Prototype::new([])))
                .expect("valid slot");
        }
        assert!(!add(&mut inv, -1, &held, &mut Hooks).expect("add held"));
        assert_eq!(held.read().count(), 1);
        assert_eq!(inv.get(0).expect("slot 0").read().count(), 1);
        let worn = stacks.create(1, 1, Prototype::new([]));
        inv.set(40, worn.clone()).expect("offhand slot");
        assert!(!add(&mut inv, -1, &worn, &mut Hooks).expect("add worn"));
        assert_eq!(worn.read().count(), 1);
        assert_eq!(inv.get(40).expect("offhand").read().count(), 1);
        let external = stacks.create(1, 1, Prototype::new([]));
        assert!(add(&mut inv, -1, &external, &mut Hooks).expect("add external"));
        assert_eq!(external.read().count(), 0);
        assert_eq!(inv.get(0).expect("slot 0").read().count(), 1);
    }

    #[test]
    fn stored_source_stack_is_never_moved_drained_or_duplicated_by_add() {
        // The incoming stack is already a cell of this inventory.
        // With free slots available the damaged path used to
        // `copy_and_clear` it into the first free slot (emptying
        // its own cell; an explicit self-index emptied the held
        // reference itself), the merge path drained a plain held
        // stack into the selected slot, and a stack aliased only
        // in the equipment map's MainHand entry -- which the
        // 0..=42 scan cannot address -- was cleared by infinite
        // materials on a full inventory. All are no-ops now; an
        // external stack still adds normally.
        use crate::{
            component_patch::Prototype,
            inventory_pickup::{add, PickupHooks},
            item_stack_refs::{ItemStacks, StackRef},
            player_inventory::{EntityEquipment, InventoryRules, PlayerInventory},
        };
        use horizon_core::equipment_slot::EquipmentSlot;
        struct Hooks;
        impl InventoryRules<u32, u8, i64> for Hooks {
            fn is_enchanted(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
            fn is_damaged(&self, stack: &StackRef<u32, u8, i64>) -> bool {
                stack.read().item() == 1
            }
            fn has_custom_name(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
        }
        impl PickupHooks<u32, u8, i64> for Hooks {
            type Error = ();
            fn item_max_stack_size(&self, _stack: &StackRef<u32, u8, i64>) -> i32 {
                64
            }
            fn max_stack_size(
                &mut self,
                _inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<i32, Self::Error> {
                Ok(64)
            }
            fn infinite_materials(
                &mut self,
                _inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<bool, Self::Error> {
                Ok(true)
            }
        }
        let stacks = ItemStacks::<u32, u8, i64>::new(0);

        // Damaged held stack, free slots everywhere.
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        let held = stacks.create(1, 1, Prototype::new([]));
        inv.set(0, held.clone()).expect("valid slot");
        for index in [-1, 0, 5] {
            assert!(
                !add(&mut inv, index, &held, &mut Hooks).expect("add held damaged"),
                "index={index}"
            );
            assert_eq!(held.read().count(), 1, "index={index}");
            assert_eq!(inv.get(0).expect("slot 0").read().count(), 1);
            assert!(inv.get(1).expect("slot 1").read().is_empty());
            assert!(inv.get(5).expect("slot 5").read().is_empty());
        }
        // External stacks are unaffected by the guard.
        let external = stacks.create(3, 10, Prototype::new([]));
        assert!(add(&mut inv, -1, &external, &mut Hooks).expect("add external"));
        assert_eq!(external.read().count(), 0);
        assert_eq!(inv.get(1).expect("slot 1").read().count(), 10);

        // Plain held stack with merge room in the selected slot.
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        inv.set(0, stacks.create(3, 60, Prototype::new([])))
            .expect("valid slot");
        let held = stacks.create(3, 10, Prototype::new([]));
        inv.set(5, held.clone()).expect("valid slot");
        assert!(!add(&mut inv, -1, &held, &mut Hooks).expect("add held plain"));
        assert_eq!(held.read().count(), 10);
        assert_eq!(inv.get(0).expect("slot 0").read().count(), 60);
        assert_eq!(inv.get(5).expect("slot 5").read().count(), 10);

        // MainHand-only alias, full inventory, infinite materials.
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        for slot in 0..36 {
            inv.set(slot, stacks.create(2, 64, Prototype::new([])))
                .expect("valid slot");
        }
        let held = stacks.create(3, 10, Prototype::new([]));
        inv.equipment().set(EquipmentSlot::MainHand, held.clone());
        assert!(!add(&mut inv, -1, &held, &mut Hooks).expect("add main-hand alias"));
        assert_eq!(held.read().count(), 10);
        assert_eq!(
            inv.equipment()
                .get(EquipmentSlot::MainHand)
                .read()
                .count(),
            10
        );
    }

    #[test]
    fn plan_spans_merges_and_places_without_reusing_a_filled_cell() {
        // Regression for the stack-array working copy: every merge
        // fills its cell in the snapshot, so no filled cell (selected,
        // offhand, scanned, or freshly placed) is ever picked again
        // while the plan spans merges, two places, and a leftover.
        let mut cells = inv(&(0..36).map(|i| (i, blocked(64))).collect::<Vec<_>>());
        cells[0] = cell(60);
        cells[1] = BedrockPickupCell::EMPTY;
        cells[2] = cell(60);
        cells[3] = BedrockPickupCell::EMPTY;
        cells[5] = cell(63);
        let plan = bedrock_pickup_plan(2, &cells, Some(cell(60)), 150, 64, false);
        assert_eq!(
            plan.placements,
            vec![
                BedrockPickupPlacement::Merge {
                    slot: BedrockPickupSlot::Inventory(2),
                    amount: 4
                },
                BedrockPickupPlacement::Merge {
                    slot: BedrockPickupSlot::Offhand,
                    amount: 4
                },
                BedrockPickupPlacement::Merge {
                    slot: BedrockPickupSlot::Inventory(0),
                    amount: 4
                },
                BedrockPickupPlacement::Merge {
                    slot: BedrockPickupSlot::Inventory(5),
                    amount: 1
                },
                BedrockPickupPlacement::Place { slot: 1, amount: 64 },
                BedrockPickupPlacement::Place { slot: 3, amount: 64 },
            ]
        );
        assert_eq!(plan.leftover, 9);
    }

    #[test]
    fn damaged_explicit_add_into_occupied_slot_never_destroys_it() {
        // Slot 0 holds item 2 x7 and a damaged item 1 is aimed
        // explicitly at it. Damaged stacks never merge, so placing
        // it there used to replace (destroy) the existing stack
        // while `copy_and_clear` drained the source and `add`
        // reported success. It must be no progress, everything
        // untouched -- infinite materials included -- while an
        // explicit empty slot and the free-slot scan still land it.
        use crate::{
            component_patch::Prototype,
            inventory_pickup::{add, PickupHooks},
            item_stack_refs::{ItemStacks, StackRef},
            player_inventory::{EntityEquipment, InventoryRules, PlayerInventory},
        };
        struct Hooks(bool);
        impl InventoryRules<u32, u8, i64> for Hooks {
            fn is_enchanted(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
            fn is_damaged(&self, stack: &StackRef<u32, u8, i64>) -> bool {
                stack.read().item() == 1
            }
            fn has_custom_name(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
        }
        impl PickupHooks<u32, u8, i64> for Hooks {
            type Error = ();
            fn item_max_stack_size(&self, _stack: &StackRef<u32, u8, i64>) -> i32 {
                64
            }
            fn max_stack_size(
                &mut self,
                _inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<i32, Self::Error> {
                Ok(64)
            }
            fn infinite_materials(
                &mut self,
                _inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<bool, Self::Error> {
                Ok(self.0)
            }
        }
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        inv.set(0, stacks.create(2, 7, Prototype::new([])))
            .expect("valid slot");
        for infinite in [false, true] {
            let incoming = stacks.create(1, 1, Prototype::new([]));
            assert!(
                !add(&mut inv, 0, &incoming, &mut Hooks(infinite)).expect("add occupied"),
                "infinite={infinite}"
            );
            assert_eq!(incoming.read().count(), 1, "infinite={infinite}");
            assert_eq!(inv.get(0).expect("slot 0").read().item(), 2);
            assert_eq!(inv.get(0).expect("slot 0").read().count(), 7);
        }
        let incoming = stacks.create(1, 1, Prototype::new([]));
        assert!(add(&mut inv, 5, &incoming, &mut Hooks(false)).expect("add empty"));
        assert_eq!(incoming.read().count(), 0);
        assert_eq!(inv.get(5).expect("slot 5").read().item(), 1);
        assert_eq!(inv.get(5).expect("slot 5").read().count(), 1);
        let incoming = stacks.create(1, 1, Prototype::new([]));
        assert!(add(&mut inv, -1, &incoming, &mut Hooks(false)).expect("add free"));
        assert_eq!(incoming.read().count(), 0);
        assert_eq!(inv.get(1).expect("slot 1").read().item(), 1);
        assert_eq!(inv.get(1).expect("slot 1").read().count(), 1);
    }

    #[test]
    fn failed_add_into_empty_slot_leaves_no_ghost_stack_behind() {
        // An empty target gets a zero-count copy of the incoming item
        // installed before the limit callback runs. When that callback
        // errors, or the limit leaves no room, the add is no progress
        // -- and must be no mutation either: the ghost copy used to
        // stay in the slot (item 1, count 0), so a failed add changed
        // what the slot -- or the offhand -- appeared to hold. The
        // original empty cell is restored; a working limit still
        // places into an empty slot normally.
        use crate::{
            component_patch::Prototype,
            inventory_pickup::{add, PickupError, PickupHooks},
            item_stack_refs::{ItemStacks, StackRef},
            player_inventory::{EntityEquipment, InventoryRules, PlayerInventory},
        };
        struct Hooks(i32);
        impl InventoryRules<u32, u8, i64> for Hooks {
            fn is_enchanted(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
            fn is_damaged(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
            fn has_custom_name(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
        }
        impl PickupHooks<u32, u8, i64> for Hooks {
            type Error = ();
            fn item_max_stack_size(&self, _stack: &StackRef<u32, u8, i64>) -> i32 {
                64
            }
            fn max_stack_size(
                &mut self,
                _inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<i32, Self::Error> {
                if self.0 < 0 {
                    Err(())
                } else {
                    Ok(self.0)
                }
            }
            fn infinite_materials(
                &mut self,
                _inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<bool, Self::Error> {
                Ok(false)
            }
        }
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        // Zero limit into an empty main slot and the empty offhand.
        for index in [5, 40] {
            let incoming = stacks.create(1, 10, Prototype::new([]));
            assert!(
                !add(&mut inv, index, &incoming, &mut Hooks(0)).expect("add zero limit"),
                "index={index}"
            );
            assert_eq!(incoming.read().count(), 10, "index={index}");
            let cell = inv.get(index).expect("slot");
            assert!(cell.read().is_empty(), "index={index}");
            assert_ne!(cell.read().item(), 1, "index={index}");
        }
        // Limit callback error into an empty main slot.
        let incoming = stacks.create(1, 10, Prototype::new([]));
        assert!(matches!(
            add(&mut inv, 6, &incoming, &mut Hooks(-1)),
            Err(PickupError::Callback(()))
        ));
        assert_eq!(incoming.read().count(), 10);
        let cell = inv.get(6).expect("slot 6");
        assert!(cell.read().is_empty());
        assert_ne!(cell.read().item(), 1);
        // A working limit still places into an empty slot.
        let incoming = stacks.create(1, 10, Prototype::new([]));
        assert!(add(&mut inv, 7, &incoming, &mut Hooks(64)).expect("add ok"));
        assert_eq!(incoming.read().count(), 0);
        assert_eq!(inv.get(7).expect("slot 7").read().item(), 1);
        assert_eq!(inv.get(7).expect("slot 7").read().count(), 10);
    }

    #[test]
    fn monotonic_scan_cursors_keep_exact_placement_order() {
        // Regression for the cursor scans: merge targets sit after
        // free cells and after the selected slot, free cells sit
        // before and between them. Order must stay selected, offhand,
        // ascending merges, then ascending places, with no filled or
        // placed cell ever revisited.
        let mut cells = inv(&[
            (1, cell(60)),
            (3, cell(62)),
            (4, blocked(64)),
            (5, cell(63)),
        ]);
        for slot in 9..36 {
            cells[slot] = blocked(64);
        }
        let plan = bedrock_pickup_plan(3, &cells, Some(cell(63)), 200, 64, false);
        assert_eq!(
            plan.placements,
            vec![
                BedrockPickupPlacement::Merge {
                    slot: BedrockPickupSlot::Inventory(3),
                    amount: 2
                },
                BedrockPickupPlacement::Merge {
                    slot: BedrockPickupSlot::Offhand,
                    amount: 1
                },
                BedrockPickupPlacement::Merge {
                    slot: BedrockPickupSlot::Inventory(1),
                    amount: 4
                },
                BedrockPickupPlacement::Merge {
                    slot: BedrockPickupSlot::Inventory(5),
                    amount: 1
                },
                BedrockPickupPlacement::Place { slot: 0, amount: 64 },
                BedrockPickupPlacement::Place { slot: 2, amount: 64 },
                BedrockPickupPlacement::Place { slot: 6, amount: 64 },
            ]
        );
        assert_eq!(plan.leftover, 0);
        // Unstackable: no merge scan, one per free slot in order,
        // the rest leftover once every main slot is taken.
        let cells = inv(&[(0, cell(1))]);
        let plan = bedrock_pickup_plan(0, &cells, Some(cell(1)), 40, 1, false);
        assert_eq!(plan.placements.len(), 35);
        assert_eq!(
            plan.placements.first(),
            Some(&BedrockPickupPlacement::Place { slot: 1, amount: 1 })
        );
        assert_eq!(
            plan.placements.last(),
            Some(&BedrockPickupPlacement::Place { slot: 35, amount: 1 })
        );
        assert_eq!(plan.leftover, 5);
    }

    #[test]
    fn placements_reserve_once_to_the_proven_bound_not_by_doubling() {
        // At most one placement per distinct cell (36 main slots plus
        // the offhand), each moving at least one piece, so capacity
        // never needs to exceed min(incoming, 37). Plain doubling
        // ended at capacity 64 after five allocations for these
        // maximum plans; reserving the bound at the second placement
        // ends at 37 after two, while zero/one-placement plans keep
        // the plain `Vec::new` capacities (0 and at most 4).
        let plan = bedrock_pickup_plan(0, &inv(&[]), None, 40, 1, false);
        assert_eq!(plan.placements.len(), 36);
        assert!(plan.placements.capacity() <= 37);
        assert_eq!(plan.leftover, 4);
        let merges = inv(&(0..36).map(|i| (i, cell(63))).collect::<Vec<_>>());
        let plan = bedrock_pickup_plan(0, &merges, Some(cell(63)), 100, 64, false);
        assert_eq!(plan.placements.len(), 37);
        assert!(plan.placements.capacity() <= 37);
        assert_eq!(plan.leftover, 63);
        let plan = bedrock_pickup_plan(3, &inv(&[(3, cell(60))]), Some(cell(63)), 4, 64, false);
        assert_eq!(plan.placements.len(), 1);
        assert!(plan.placements.capacity() <= 4);
        let full = inv(&(0..36).map(|i| (i, blocked(64))).collect::<Vec<_>>());
        let plan = bedrock_pickup_plan(0, &full, Some(blocked(64)), 10, 64, false);
        assert!(plan.placements.is_empty());
        assert_eq!(plan.placements.capacity(), 0);
        assert_eq!(plan.leftover, 10);
        // Degenerate limit, split or whole: entire leftover, and no
        // scan/allocation behind it.
        for whole in [false, true] {
            let plan = bedrock_pickup_plan(0, &inv(&[]), None, 5, -3, whole);
            assert!(plan.placements.is_empty(), "whole={whole}");
            assert_eq!(plan.placements.capacity(), 0, "whole={whole}");
            assert_eq!(plan.leftover, 5, "whole={whole}");
        }
    }

    #[test]
    fn limit_callback_mutating_slot_or_source_never_loses_or_duplicates_items() {
        // `max_stack_size` receives `&mut PlayerInventory`: a hook
        // that replaces the target slot during the limit query used
        // to leave `add_resource` growing the detached ghost copy --
        // the source drained to 0, `add` reported success, and the
        // items landed nowhere. A hook that shrinks the source
        // during the query likewise duplicated the difference,
        // because the amount came from the pre-callback count. The
        // slot replacement must be no progress (source and the
        // callback's stack untouched); the shrink must move only
        // what the source still holds.
        use crate::{
            component_patch::Prototype,
            inventory_pickup::{add, PickupHooks},
            item_stack_refs::{ItemStacks, StackRef},
            player_inventory::{EntityEquipment, InventoryRules, PlayerInventory},
        };
        struct Hooks {
            replacement: Option<StackRef<u32, u8, i64>>,
            shrink: Option<StackRef<u32, u8, i64>>,
        }
        impl InventoryRules<u32, u8, i64> for Hooks {
            fn is_enchanted(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
            fn is_damaged(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
            fn has_custom_name(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
        }
        impl PickupHooks<u32, u8, i64> for Hooks {
            type Error = ();
            fn item_max_stack_size(&self, _stack: &StackRef<u32, u8, i64>) -> i32 {
                64
            }
            fn max_stack_size(
                &mut self,
                inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<i32, Self::Error> {
                if let Some(replacement) = self.replacement.take() {
                    inventory.set(5, replacement).expect("valid slot");
                }
                if let Some(source) = &self.shrink {
                    source.write().count = 3;
                }
                Ok(64)
            }
            fn infinite_materials(
                &mut self,
                _inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<bool, Self::Error> {
                Ok(false)
            }
        }
        let stacks = ItemStacks::<u32, u8, i64>::new(0);

        // Slot replaced during the limit query: nothing moves.
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        let incoming = stacks.create(1, 10, Prototype::new([]));
        let mut hooks = Hooks {
            replacement: Some(stacks.create(2, 7, Prototype::new([]))),
            shrink: None,
        };
        assert!(!add(&mut inv, 5, &incoming, &mut hooks).expect("add replaced"));
        assert_eq!(incoming.read().count(), 10);
        assert_eq!(inv.get(5).expect("slot 5").read().item(), 2);
        assert_eq!(inv.get(5).expect("slot 5").read().count(), 7);

        // Source shrunk during the limit query: only the remaining
        // 3 move, no duplication of the other 7.
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        let incoming = stacks.create(1, 10, Prototype::new([]));
        let mut hooks = Hooks {
            replacement: None,
            shrink: Some(incoming.clone()),
        };
        assert!(add(&mut inv, 5, &incoming, &mut hooks).expect("add shrunk"));
        assert_eq!(incoming.read().count(), 0);
        assert_eq!(inv.get(5).expect("slot 5").read().item(), 1);
        assert_eq!(inv.get(5).expect("slot 5").read().count(), 3);
    }

    #[test]
    fn infinite_materials_callback_installing_source_never_clears_it() {
        // `infinite_materials` receives `&mut PlayerInventory`: a
        // hook that installs the source stack into a slot during
        // the query used to pass the pre-callback alias check and
        // then watch the clear delete the now-held stack, in both
        // the damaged and the plain path. The clear must re-check
        // that the source is still external; a source left external
        // is still consumed whole. A hook that instead resizes the
        // damaged source during the query must likewise stop the
        // clear: growing it would delete pieces that never entered
        // the add, emptying it would fake a consumption.
        use crate::{
            component_patch::Prototype,
            inventory_pickup::{add, PickupHooks},
            item_stack_refs::{ItemStacks, StackRef},
            player_inventory::{EntityEquipment, InventoryRules, PlayerInventory},
        };
        struct Hooks {
            install: Option<StackRef<u32, u8, i64>>,
            resize: Option<(StackRef<u32, u8, i64>, i32)>,
        }
        impl InventoryRules<u32, u8, i64> for Hooks {
            fn is_enchanted(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
            fn is_damaged(&self, stack: &StackRef<u32, u8, i64>) -> bool {
                stack.read().item() == 1
            }
            fn has_custom_name(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
                false
            }
        }
        impl PickupHooks<u32, u8, i64> for Hooks {
            type Error = ();
            fn item_max_stack_size(&self, _stack: &StackRef<u32, u8, i64>) -> i32 {
                64
            }
            fn max_stack_size(
                &mut self,
                _inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<i32, Self::Error> {
                Ok(64)
            }
            fn infinite_materials(
                &mut self,
                inventory: &mut PlayerInventory<u32, u8, i64>,
            ) -> Result<bool, Self::Error> {
                if let Some(source) = self.install.take() {
                    inventory.set(0, source).expect("valid slot");
                }
                if let Some((source, count)) = self.resize.take() {
                    source.write().count = count;
                }
                Ok(true)
            }
        }
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        // Full inventory in both cases, so only the infinite-
        // materials clear could consume the source.
        for (item, count) in [(1, 1), (3, 10)] {
            let mut inv = PlayerInventory::new(
                stacks.clone(),
                EntityEquipment::new(stacks.empty()),
            );
            for slot in 0..36 {
                inv.set(slot, stacks.create(2, 64, Prototype::new([])))
                    .expect("valid slot");
            }
            let incoming = stacks.create(item, count, Prototype::new([]));
            let mut hooks = Hooks {
                install: Some(incoming.clone()),
                resize: None,
            };
            assert!(
                !add(&mut inv, -1, &incoming, &mut hooks).expect("add installed"),
                "item={item}"
            );
            assert_eq!(incoming.read().count(), count, "item={item}");
            assert_eq!(inv.get(0).expect("slot 0").read().item(), item);
            assert_eq!(inv.get(0).expect("slot 0").read().count(), count);
            // Left external, the same stack is still consumed whole
            // by infinite materials (slot 0 blocked again, so no
            // merge or free slot can take it instead).
            inv.set(0, stacks.create(2, 64, Prototype::new([])))
                .expect("valid slot");
            let external = stacks.create(item, count, Prototype::new([]));
            assert!(
                add(
                    &mut inv,
                    -1,
                    &external,
                    &mut Hooks {
                        install: None,
                        resize: None,
                    },
                )
                .expect("add external"),
                "item={item}"
            );
            assert_eq!(external.read().count(), 0, "item={item}");
        }
        // Damaged source resized during the query (full inventory,
        // so only the clear could consume it): neither the grown
        // stack nor the emptied one is cleared or reported added,
        // and the inventory itself is untouched.
        for resized in [5, 0] {
            let mut inv = PlayerInventory::new(
                stacks.clone(),
                EntityEquipment::new(stacks.empty()),
            );
            for slot in 0..36 {
                inv.set(slot, stacks.create(2, 64, Prototype::new([])))
                    .expect("valid slot");
            }
            let incoming = stacks.create(1, 1, Prototype::new([]));
            let mut hooks = Hooks {
                install: None,
                resize: Some((incoming.clone(), resized)),
            };
            assert!(
                !add(&mut inv, -1, &incoming, &mut hooks).expect("add resized"),
                "resized={resized}"
            );
            assert_eq!(incoming.read().count(), resized, "resized={resized}");
            assert_eq!(inv.get(0).expect("slot 0").read().item(), 2);
            assert_eq!(inv.get(0).expect("slot 0").read().count(), 64);
        }
    }
}
