//! Shared stack identity for inventories. Cloning a reference retains the same
//! stack; `ItemStacks::copy` copies its value with copy-on-write components.
//! These references belong to the simulation thread and release unreachable
//! stacks automatically. No borrow is held across a container callback.
//!
//! Bedrock harmonization: the production caller (`src/containers.rs`
//! `add_item_to_indices`) interns Bedrock stack identity (name/meta/bundle)
//! to `u32` item ids with `0` as air and an empty component prototype, so
//! `ItemStacks<u32, u8, i64>` here owns only Horizon stack identity,
//! canonical EMPTY, copy and split; the interned template table stays at
//! that Bedrock boundary until real component prototypes are fed in.
use crate::{
    component_patch::Prototype,
    item_stack_storage::{CopyResult, ItemStackData},
};
use std::{
    cell::{Ref, RefCell, RefMut},
    rc::Rc,
};
#[derive(Debug)]
pub struct StackRef<I, K, V>(Rc<RefCell<ItemStackData<I, K, V>>>);
impl<I, K, V> Clone for StackRef<I, K, V> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
// Native ItemStack object equality is reference identity. Value comparisons
// remain explicit on ItemStackData (same_item_components/matches).
impl<I, K, V> PartialEq for StackRef<I, K, V> {
    fn eq(&self, other: &Self) -> bool {
        self.same_reference(other)
    }
}
impl<I, K, V> Eq for StackRef<I, K, V> {}
impl<I, K, V> StackRef<I, K, V> {
    // No caller outside this file (live-tree grep): construction goes
    // through `ItemStacks::create`/`empty`/`copy`/`split`/`resolve`, so
    // the raw constructor is not public surface.
    fn new(data: ItemStackData<I, K, V>) -> Self {
        Self(Rc::new(RefCell::new(data)))
    }
    pub fn read(&self) -> Ref<'_, ItemStackData<I, K, V>> {
        self.0.borrow()
    }
    pub fn write(&self) -> RefMut<'_, ItemStackData<I, K, V>> {
        self.0.borrow_mut()
    }
    pub fn same_reference(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
#[derive(Clone, Debug)]
pub struct ItemStacks<I, K, V> {
    air: I,
    empty: StackRef<I, K, V>,
}
impl<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq> ItemStacks<I, K, V> {
    pub fn new(air: I) -> Self {
        Self {
            air,
            empty: StackRef::new(ItemStackData::new(air, air, 0, Prototype::new([]))),
        }
    }
    pub fn empty(&self) -> StackRef<I, K, V> {
        self.empty.clone()
    }
    pub fn create(&self, item: I, count: i32, prototype: Prototype<K, V>) -> StackRef<I, K, V> {
        StackRef::new(ItemStackData::new(item, self.air, count, prototype))
    }
    pub fn resolve(&self, copy: CopyResult<ItemStackData<I, K, V>>) -> StackRef<I, K, V> {
        match copy {
            CopyResult::Empty => self.empty(),
            // Air-stored data (e.g. `transmute_copy` to air) is empty
            // with no stored item a later `grow` could resurrect, so
            // it resolves to canonical EMPTY instead of a distinct
            // phantom empty that breaks `same_reference(empty)` slot
            // identity. A count-0/negative *stored-item* stack stays
            // distinct: pickup/remove paths grow exactly that object.
            // Air is the data's own sentinel, not this store's: empty
            // data reports its air from `item()`, so stored == item
            // exactly for air-stored data. Comparing against
            // `self.air` instead deleted a live foreign stack whose
            // item id equals this store's air, and let foreign-air
            // data through as a phantom empty.
            CopyResult::Stack(data)
                if data.is_empty() && data.stored_item() == data.item() =>
            {
                self.empty()
            }
            CopyResult::Stack(data) => StackRef::new(data),
        }
    }
    pub fn copy(&self, stack: &StackRef<I, K, V>) -> StackRef<I, K, V> {
        // Canonical EMPTY is air-stored, so it is empty whatever its
        // raw count field holds and its copy always resolves back to
        // itself. The identity check serves that without a borrow:
        // taking `read()` only panicked ("RefCell already mutably
        // borrowed") when the caller held a `write()` guard over the
        // empty slot. Copy never mutates its source, so a polluted
        // raw count is left exactly as the borrow path left it.
        if stack.same_reference(&self.empty) {
            return self.empty();
        }
        self.resolve(stack.read().copy())
    }
    pub fn split(&self, stack: &StackRef<I, K, V>, amount: i32) -> StackRef<I, K, V> {
        // Bedrock boundary guard: a negative amount is not a vanilla
        // split (callers guard `amount > 0`, but e.g. equipment-slot
        // removal reaches here unguarded). Unclamped, the data kernel's
        // `shrink(negative)` grows the source -- duplicating a live
        // stack, resurrecting a count-0 stored-item stack, and
        // polluting canonical EMPTY's count field. Clamping to the
        // zero split keeps every valid (>= 0) split byte-identical.
        //
        // A split that cannot move anything -- amount <= 0, or an
        // empty source -- also must not demand the exclusive borrow:
        // the kernel's `shrink(0)` there is a no-op, so taking
        // `write()` only panicked ("RefCell already borrowed") when
        // the caller legitimately held a `read()` guard over the
        // slot it was inspecting. Serve those under a shared borrow
        // with the identical result (zero split of a live stack is
        // `copy_with_count(0)`; an empty source is canonical EMPTY).
        // The one observable side effect of the old path is kept:
        // an empty source whose raw count field is polluted (air
        // with a stored count, a negative stored count) still falls
        // through to `write()` so `shrink(0)` re-zeroes the raw
        // field snapshot/rollback read.
        //
        // Canonical EMPTY itself is air-stored, so every amount
        // resolves back to it; serve it by identity instead of
        // demanding a borrow that panics under a held `write()`
        // guard over the empty slot. The re-zero side effect is
        // kept whenever the cell is borrowable: a polluted raw
        // count is cleared under `write()` (still panicking, as
        // before, if a caller read guard is held). Only under a
        // held write guard is the raw field left to that guard's
        // owner, who is mid-mutation of the slot anyway.
        if stack.same_reference(&self.empty) {
            if let Ok(data) = stack.0.try_borrow() {
                if data.count != 0 {
                    drop(data);
                    stack.write().count = 0;
                }
            }
            return self.empty();
        }
        {
            let data = stack.read();
            if amount <= 0 {
                if !data.is_empty() {
                    return self.resolve(data.copy_with_count(0));
                }
                if data.count == 0 {
                    return self.empty();
                }
            } else if data.is_empty() && data.count == 0 {
                return self.empty();
            }
        }
        self.resolve(stack.write().split(amount.max(0)))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    // Same instantiation as the Bedrock production caller: interned u32
    // item identity, 0 = air.
    fn stacks() -> ItemStacks<u32, u8, i64> {
        ItemStacks::new(0)
    }
    #[test]
    fn clone_aliases_but_copy_is_independent() {
        let stacks = stacks();
        let stack = stacks.create(7, 10, Prototype::new([(1, 10)]));
        let alias = stack.clone();
        assert!(alias.same_reference(&stack));
        assert_eq!(alias, stack);
        alias.write().grow(2);
        assert_eq!(stack.read().count(), 12);
        // A second create with identical values is a different object:
        // equality is reference identity, never value equality.
        let twin = stacks.create(7, 12, Prototype::new([(1, 10)]));
        assert_ne!(twin, stack);
        assert!(twin.read().matches(&stack.read()));
        let copy = stacks.copy(&stack);
        assert!(!copy.same_reference(&stack));
        copy.write().shrink(5);
        assert_eq!(copy.write().components.set(1, Some(99)), Ok(Some(10)));
        assert_eq!(copy.read().count(), 7);
        assert_eq!(copy.read().component(&1), Some(&99));
        // Copy-on-write components: the original keeps count and prototype.
        assert_eq!(stack.read().count(), 12);
        assert_eq!(stack.read().component(&1), Some(&10));
    }
    #[test]
    fn empty_is_canonical_per_store() {
        let stacks = stacks();
        assert!(stacks.empty().same_reference(&stacks.empty()));
        assert!(stacks.clone().empty().same_reference(&stacks.empty()));
        assert!(stacks.empty().read().is_empty());
        assert_eq!(stacks.empty().read().count(), 0);
        // Copying or splitting EMPTY resolves back to the canonical ref,
        // not a fresh empty object.
        assert!(stacks.copy(&stacks.empty()).same_reference(&stacks.empty()));
        assert!(stacks
            .split(&stacks.empty(), 3)
            .same_reference(&stacks.empty()));
        // Air with a positive count is empty by value but, like the
        // native constructor, a distinct object until copy/resolve
        // canonicalizes it; only `empty()` is canonical EMPTY.
        let air = stacks.create(0, 5, Prototype::new([]));
        assert!(!air.same_reference(&stacks.empty()));
        assert!(air.read().is_empty());
        assert_eq!(air.read().count(), 0);
        assert!(stacks.copy(&air).same_reference(&stacks.empty()));
    }
    #[test]
    fn split_moves_count_and_leaves_source_distinct() {
        let stacks = stacks();
        let stack = stacks.create(7, 10, Prototype::new([(1, 10)]));
        let part = stacks.split(&stack, 3);
        assert_eq!(part.read().count(), 3);
        assert_eq!(stack.read().count(), 7);
        assert!(!part.same_reference(&stack));
        assert_eq!(part.read().component(&1), Some(&10));
        // Over-split takes everything; the drained source stays its own
        // (now empty) object, it is not swapped for canonical EMPTY.
        let rest = stacks.split(&stack, 99);
        assert_eq!(rest.read().count(), 7);
        assert!(stack.read().is_empty());
        assert!(!stack.same_reference(&stacks.empty()));
        // Zero split of a live stack is a distinct count-0 copy (vanilla
        // copyWithCount(0)), not canonical EMPTY, and leaves the source
        // untouched.
        let zero = stacks.split(&rest, 0);
        assert!(zero.read().is_empty());
        assert!(!zero.same_reference(&stacks.empty()));
        assert_eq!(rest.read().count(), 7);
    }
    #[test]
    fn resolve_canonicalizes_air_but_keeps_count0_stored_item() {
        let stacks = stacks();
        // Transmuting a live stack to air yields Stack(air, count>0)
        // from the kernel; resolving it must give canonical EMPTY,
        // not a phantom empty slot object.
        let live = stacks.create(7, 4, Prototype::new([(1, 10)]));
        let air = stacks.resolve(
            live.read().transmute_copy(0, Prototype::new([]), 4));
        assert!(air.same_reference(&stacks.empty()));
        assert_eq!(live.read().count(), 4);
        // The pickup path resolves copy_with_count(0) and then grows
        // that exact object, so a count-0 stored item stays distinct
        // and growable instead of collapsing to canonical EMPTY.
        let target = stacks.resolve(live.read().copy_with_count(0));
        assert!(!target.same_reference(&stacks.empty()));
        target.write().grow(3);
        assert_eq!(target.read().count(), 3);
        assert_eq!(target.read().item(), 7);
        assert_eq!(stacks.empty().read().count(), 0);
    }
    #[test]
    fn production_container_shape_merge_and_split_writeback() {
        // Shape of src/containers.rs add_item_to_indices: interned ids
        // (0 = air), existing slots created, empty slots canonical,
        // store cloned into the container, remainder copied, chunk
        // split into the empty slot, counts read back for writeback.
        let stacks = stacks();
        let existing = stacks.create(7, 60, Prototype::new([]));
        let slots = [existing.clone(), stacks.clone().empty()];
        let remainder = stacks.copy(&stacks.create(7, 10, Prototype::new([])));
        let merged = 4.min(remainder.read().count());
        slots[0].write().grow(merged);
        remainder.write().shrink(merged);
        let amount = remainder.read().count().min(64);
        let chunk = stacks.split(&remainder, amount);
        assert_eq!(slots[0].read().count(), 64);
        assert_eq!(chunk.read().count(), 6);
        assert!(remainder.read().is_empty());
        assert!(!chunk.same_reference(&slots[1]));
        assert!(slots[1].same_reference(&stacks.empty()));
    }
    #[test]
    fn negative_split_never_grows_or_resurrects() {
        let stacks = stacks();
        // Live stack: negative split is the zero split, not a grow.
        let stack = stacks.create(7, 10, Prototype::new([(1, 10)]));
        let neg = stacks.split(&stack, -3);
        assert!(neg.read().is_empty());
        assert!(!neg.same_reference(&stacks.empty()));
        assert_eq!(stack.read().count(), 10);
        // Count-0 stored-item stack stays empty; no resurrection.
        let drained = stacks.create(7, 0, Prototype::new([]));
        assert!(stacks
            .split(&drained, -3)
            .same_reference(&stacks.empty()));
        assert!(drained.read().is_empty());
        assert_eq!(drained.read().count(), 0);
        // Canonical EMPTY is not polluted through a negative split.
        assert!(stacks
            .split(&stacks.empty(), i32::MIN)
            .same_reference(&stacks.empty()));
        assert_eq!(stacks.empty().read().count, 0);
    }
    #[test]
    fn resolve_uses_the_datas_own_air_sentinel() {
        let stacks = stacks();
        // A store with a different air sentinel: item 0 is a live
        // item there, and 99 is its air. Resolving its data here
        // must neither delete the live stack (stored 0 equals this
        // store's air) nor keep foreign-air data as a phantom empty.
        let foreign = ItemStacks::<u32, u8, i64>::new(99);
        let live = foreign.create(0, 5, Prototype::new([]));
        let resolved = stacks.resolve(live.read().copy());
        assert!(!resolved.same_reference(&stacks.empty()));
        assert_eq!(resolved.read().count(), 5);
        assert_eq!(resolved.read().item(), 0);
        let foreign_live = foreign.create(7, 4, Prototype::new([]));
        let air = stacks.resolve(
            foreign_live
                .read()
                .transmute_copy(99, Prototype::new([]), 4),
        );
        assert!(air.same_reference(&stacks.empty()));
        // Foreign air at count 0 canonicalizes too, while a foreign
        // count-0 stored item stays distinct and growable.
        let air0 = stacks.resolve(
            foreign_live
                .read()
                .transmute_copy(99, Prototype::new([]), 0),
        );
        assert!(air0.same_reference(&stacks.empty()));
        let drained = stacks.resolve(foreign_live.read().copy_with_count(0));
        assert!(!drained.same_reference(&stacks.empty()));
        drained.write().grow(2);
        assert_eq!(drained.read().count(), 2);
        assert_eq!(drained.read().item(), 7);
    }
    #[test]
    fn noop_split_under_held_read_borrow() {
        let stacks = stacks();
        // Zero/negative split of a live stack moves nothing, so it
        // must not panic when the caller holds a read guard over the
        // slot; the result is still the distinct count-0 stored-item
        // copy, and the source is untouched.
        let stack = stacks.create(7, 10, Prototype::new([(1, 10)]));
        let guard = stack.read();
        let zero = stacks.split(&stack, 0);
        let neg = stacks.split(&stack, -3);
        assert_eq!(guard.count(), 10);
        drop(guard);
        for part in [&zero, &neg] {
            assert!(part.read().is_empty());
            assert!(!part.same_reference(&stacks.empty()));
        }
        zero.write().grow(2);
        assert_eq!(zero.read().count(), 2);
        assert_eq!(zero.read().item(), 7);
        assert_eq!(stack.read().count(), 10);
        // Splitting an empty source (canonical EMPTY or a drained
        // stored-item stack) likewise needs no exclusive borrow and
        // resolves to canonical EMPTY; the drained stack itself
        // stays distinct and growable.
        let empty = stacks.empty();
        let guard = empty.read();
        assert!(stacks.split(&empty, 3).same_reference(&stacks.empty()));
        assert!(stacks.split(&empty, -1).same_reference(&stacks.empty()));
        assert_eq!(guard.count, 0);
        drop(guard);
        let drained = stacks.create(7, 0, Prototype::new([]));
        let guard = drained.read();
        assert!(stacks
            .split(&drained, 5)
            .same_reference(&stacks.empty()));
        assert_eq!(guard.count, 0);
        drop(guard);
        drained.write().grow(1);
        assert_eq!(drained.read().count(), 1);
        // An empty source with a polluted raw count keeps the old
        // side effect: the split re-zeroes the raw field.
        let air = stacks.create(0, 5, Prototype::new([]));
        assert!(stacks.split(&air, 3).same_reference(&stacks.empty()));
        assert_eq!(air.read().count, 0);
        let negative = stacks.create(7, -4, Prototype::new([]));
        assert!(stacks
            .split(&negative, -1)
            .same_reference(&stacks.empty()));
        assert_eq!(negative.read().count, 0);
    }
    #[test]
    fn canonical_empty_copy_and_split_need_no_borrow() {
        let stacks = stacks();
        let empty = stacks.empty();
        // Copying or splitting canonical EMPTY always resolves back
        // to it, so neither may panic while the caller holds a
        // write guard over the empty slot.
        let guard = empty.write();
        assert!(stacks.copy(&empty).same_reference(&stacks.empty()));
        assert!(stacks.split(&empty, 3).same_reference(&stacks.empty()));
        assert!(stacks.split(&empty, 0).same_reference(&stacks.empty()));
        assert!(stacks
            .split(&empty, -1)
            .same_reference(&stacks.empty()));
        assert_eq!(guard.count, 0);
        drop(guard);
        // A polluted raw count on canonical EMPTY: copy leaves the
        // source untouched (as the borrow path did), split still
        // re-zeroes the raw field snapshot/rollback read.
        empty.write().count = 5;
        assert!(stacks.copy(&empty).same_reference(&stacks.empty()));
        assert_eq!(empty.read().count, 5);
        assert!(stacks.split(&empty, 3).same_reference(&stacks.empty()));
        assert_eq!(empty.read().count, 0);
        empty.write().count = -2;
        assert!(stacks
            .split(&empty, -1)
            .same_reference(&stacks.empty()));
        assert_eq!(empty.read().count, 0);
    }
}
