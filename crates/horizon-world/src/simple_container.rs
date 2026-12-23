//! SimpleContainer storage and transfers using shared stack references.
//! Item component semantics and the virtual size/change hooks are supplied by
//! the caller. Menu transactions, persistence and recipe accounting are separate.
//!
//! Horizon copy, harmonized to Bedrock: the production caller
//! (`src/containers.rs` `add_item_to_indices`) exposes only eligible Bedrock
//! slots, interns stack identity to `u32` ids (0 = air), and supplies the
//! Bedrock slot cap through the hooks. Merge-then-first-empty placement and
//! the returned leftover are owned here. One boundary difference from the
//! Java-shaped original: an over-limit remainder offered to an empty slot
//! is split at the limit instead of copy-and-cleared whole and truncated by
//! `set`/`limit_size`, so excess is returned as leftover, never destroyed.
//! For in-limit stacks (the vanilla precondition) behaviour is identical.
//! Callback-error boundary: the Java hooks cannot fail, so a hook error
//! here rolls the mutation back instead of destroying items (a failed
//! `changed` after a split/grow would otherwise lose the removed stack
//! or the unplaced remainder, which the `Err` cannot carry). Hook side
//! effects already performed are not undone; item counts are.
use crate::{
    component_patch::Prototype,
    item_stack_refs::{ItemStacks, StackRef},
};
#[derive(Debug)]
pub enum ContainerError<E> {
    Index,
    Callback(E),
}
pub type ContainerResult<T, E> = Result<T, ContainerError<E>>;
#[derive(Debug)]
pub struct SimpleContainer<I, K, V> {
    items: Vec<StackRef<I, K, V>>,
    stacks: ItemStacks<I, K, V>,
}
pub trait ContainerHooks<I, K, V> {
    type Error;
    /// Native getMaxStackSize(), normally 99; called before the item's limit.
    fn max_stack_size(
        &mut self,
        container: &mut SimpleContainer<I, K, V>,
    ) -> Result<i32, Self::Error>;
    fn item_max_stack_size(&self, stack: &StackRef<I, K, V>) -> i32;
    fn changed(&mut self, container: &mut SimpleContainer<I, K, V>) -> Result<(), Self::Error>;
}
/// Rollback journal for `add`: `(index, previous stack, its raw
/// count)` per slot `add` itself mutated, in mutation order, undone
/// in reverse so an aliased stack mutated through two indices ends
/// at its original count, not an intermediate one. Slots `add` never
/// touched are not recorded -- the old whole-container snapshot
/// cloned every slot reference (and allocated for all of them) on
/// every placing `add`; hook side effects on other slots were never
/// part of the rollback contract (see header). The first entry is
/// kept inline: the common placing `add` mutates exactly one slot
/// (the one-item hopper/dropper move, a single merge or empty-slot
/// placement), so it must not pay a heap allocation for the journal
/// on top of the remainder copy. Only a second mutated slot
/// allocates the entry vector.
enum Journal<I, K, V> {
    Empty,
    One(usize, StackRef<I, K, V>, i32),
    Many(Vec<(usize, StackRef<I, K, V>, i32)>),
}
impl<I, K, V> Journal<I, K, V> {
    fn push(&mut self, entry: (usize, StackRef<I, K, V>, i32)) {
        match std::mem::replace(self, Journal::Empty) {
            Journal::Empty => {
                let (index, stack, count) = entry;
                *self = Journal::One(index, stack, count);
            }
            Journal::One(index, stack, count) => {
                *self = Journal::Many(vec![(index, stack, count), entry]);
            }
            Journal::Many(mut entries) => {
                entries.push(entry);
                *self = Journal::Many(entries);
            }
        }
    }
    fn rollback(&self, items: &mut [StackRef<I, K, V>]) {
        match self {
            Journal::Empty => {}
            Journal::One(index, stack, count) => {
                items[*index] = stack.clone();
                stack.write().count = *count;
            }
            Journal::Many(entries) => {
                for (index, stack, count) in entries.iter().rev() {
                    items[*index] = stack.clone();
                    stack.write().count = *count;
                }
            }
        }
    }
}
/// Rollback journal for `remove_type`, same inline-first-entry
/// shape as `Journal`: draining from a single slot (the common
/// gather) must not pay a heap allocation for the journal, only a
/// second drained slot allocates. Unlike `add`, `remove_type`
/// never replaces a slot reference -- `split` only mutates the
/// stack count in place -- so rollback restores counts only and
/// leaves any slot reference a `changed` hook installed alone,
/// exactly as the old drained-vector rollback did. Reverse order
/// so an aliased stack drained through two indices ends at its
/// original count, not an intermediate one.
enum DrainJournal<I, K, V> {
    Empty,
    One(StackRef<I, K, V>, i32),
    Many(Vec<(StackRef<I, K, V>, i32)>),
}
impl<I, K, V> DrainJournal<I, K, V> {
    fn push(&mut self, entry: (StackRef<I, K, V>, i32)) {
        match std::mem::replace(self, DrainJournal::Empty) {
            DrainJournal::Empty => {
                let (stack, count) = entry;
                *self = DrainJournal::One(stack, count);
            }
            DrainJournal::One(stack, count) => {
                *self = DrainJournal::Many(vec![(stack, count), entry]);
            }
            DrainJournal::Many(mut entries) => {
                entries.push(entry);
                *self = DrainJournal::Many(entries);
            }
        }
    }
    fn rollback(&self) {
        match self {
            DrainJournal::Empty => {}
            DrainJournal::One(stack, count) => {
                stack.write().count = *count;
            }
            DrainJournal::Many(entries) => {
                for (stack, count) in entries.iter().rev() {
                    stack.write().count = *count;
                }
            }
        }
    }
}
impl<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq> SimpleContainer<I, K, V> {
    pub fn new(size: usize, stacks: ItemStacks<I, K, V>) -> Self {
        Self {
            items: vec![stacks.empty(); size],
            stacks,
        }
    }
    /// Like the native varargs constructor, this retains aliases without limits.
    pub fn from_items(items: Vec<StackRef<I, K, V>>, stacks: ItemStacks<I, K, V>) -> Self {
        Self { items, stacks }
    }
    pub fn items(&self) -> &[StackRef<I, K, V>] {
        &self.items
    }
    pub fn items_mut(&mut self) -> &mut [StackRef<I, K, V>] {
        &mut self.items
    }
    pub fn size(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.iter().all(|s| s.read().is_empty())
    }
    pub fn get(&self, index: i32) -> StackRef<I, K, V> {
        usize::try_from(index)
            .ok()
            .and_then(|i| self.items.get(i))
            .cloned()
            .unwrap_or_else(|| self.stacks.empty())
    }
    pub fn count_item(&self, item: I) -> i32 {
        // Saturating, not wrapping: `from_items` retains stacks
        // without limits, so two near-`i32::MAX` stacks of the
        // item totalled negative and a caller asking "do we hold
        // at least N" saw none. The other count owners (the
        // production container in `src/containers.rs` and
        // `player_inventory::plain_count_item`) already saturate;
        // `count()` is 0 for empty/ghost slots, so no negative
        // term can pull the total down either.
        self.items.iter().fold(0_i32, |total, s| {
            let s = s.read();
            if s.item() == item {
                total.saturating_add(s.count())
            } else {
                total
            }
        })
    }
    pub fn can_add<H: ContainerHooks<I, K, V>>(
        &mut self,
        stack: &StackRef<I, K, V>,
        hooks: &mut H,
    ) -> ContainerResult<bool, H::Error> {
        // Agree with `add`: an empty offer places nothing, an
        // empty slot accepts only when the combined limit
        // (container cap min item limit, vanilla
        // `getMaxStackSize(stack)`) is positive, and a same-item
        // slot accepts only below that combined limit -- checking
        // the item limit alone promised room `add` then refused
        // whenever the container cap was the smaller limit (e.g.
        // a cap-1 station slot already holding one). The size
        // hook needs `&mut`, hence the `&mut` receiver/hooks and
        // the propagated callback error, mirroring `add`.
        if stack.read().is_empty() {
            return Ok(false);
        }
        let mut has_empty = false;
        for index in 0..self.size() {
            // Read in place; clone the reference only for a same-item
            // slot, whose limit query needs `&mut self` alongside the
            // stack. Empty and foreign slots (the common scan) pay no
            // reference-count traffic. An empty slot can never be a
            // merge target for the non-empty offer
            // (`same_item_components` matches empty only with empty),
            // so short-circuit before borrowing the offer stack and
            // comparing components for every empty slot; the offer is
            // still re-read for each non-empty slot, so a limit hook
            // that mutated it is observed exactly as before.
            let (empty, same, count) = {
                let slot = self.items[index].read();
                let empty = slot.is_empty();
                (
                    empty,
                    !empty && slot.same_item_components(&stack.read()),
                    slot.count(),
                )
            };
            if empty {
                has_empty = true;
            } else if same {
                let slot = self.items[index].clone();
                if count < self.limit(&slot, hooks)? {
                    return Ok(true);
                }
            }
        }
        Ok(has_empty && self.limit(stack, hooks)? > 0)
    }
    fn limit<H: ContainerHooks<I, K, V>>(
        &mut self,
        stack: &StackRef<I, K, V>,
        hooks: &mut H,
    ) -> Result<i32, ContainerError<H::Error>> {
        let container = hooks
            .max_stack_size(self)
            .map_err(ContainerError::Callback)?;
        Ok(container.min(hooks.item_max_stack_size(stack)))
    }
    pub fn set<H: ContainerHooks<I, K, V>>(
        &mut self,
        index: i32,
        stack: StackRef<I, K, V>,
        hooks: &mut H,
    ) -> Result<(), ContainerError<H::Error>> {
        let index = usize::try_from(index)
            .ok()
            .filter(|&i| i < self.items.len())
            .ok_or(ContainerError::Index)?;
        // Query the limit before mutating: a failing size hook
        // must not leave the new stack installed unlimited with
        // no change notification. The hook therefore sees the
        // old contents; the production hook ignores them and
        // returns the Bedrock cap.
        let limit = self.limit(&stack, hooks)?;
        let old = std::mem::replace(&mut self.items[index], stack.clone());
        let old_count = stack.read().count;
        stack.write().limit_size(limit);
        if let Err(e) = hooks.changed(self) {
            self.items[index] = old;
            stack.write().count = old_count;
            return Err(ContainerError::Callback(e));
        }
        Ok(())
    }
    pub fn remove<H: ContainerHooks<I, K, V>>(
        &mut self,
        index: i32,
        amount: i32,
        hooks: &mut H,
    ) -> Result<StackRef<I, K, V>, ContainerError<H::Error>> {
        let s = self.get(index);
        let old_count = s.read().count;
        let result = if amount > 0 && !s.read().is_empty() {
            self.stacks.split(&s, amount)
        } else {
            self.stacks.empty()
        };
        if !result.read().is_empty() {
            if let Err(e) = hooks.changed(self) {
                // The Err cannot carry the split stack; put it
                // back instead of destroying it.
                s.write().count = old_count;
                return Err(ContainerError::Callback(e));
            }
        }
        Ok(result)
    }
    pub fn remove_no_update<E>(
        &mut self,
        index: i32,
    ) -> Result<StackRef<I, K, V>, ContainerError<E>> {
        let slot = usize::try_from(index)
            .ok()
            .and_then(|i| self.items.get_mut(i))
            .ok_or(ContainerError::Index)?;
        if slot.read().is_empty() {
            Ok(self.stacks.empty())
        } else {
            Ok(std::mem::replace(slot, self.stacks.empty()))
        }
    }
    pub fn remove_type<H: ContainerHooks<I, K, V>>(
        &mut self,
        item: I,
        prototype: Prototype<K, V>,
        amount: i32,
        hooks: &mut H,
    ) -> Result<StackRef<I, K, V>, ContainerError<H::Error>> {
        let result = self.stacks.create(item, 0, prototype);
        if amount <= 0 {
            return Ok(result);
        }
        let mut drained = DrainJournal::Empty;
        for index in (0..self.size()).rev() {
            let s = self.items[index].clone();
            // Bedrock identity boundary: `prototype` is the identity
            // being gathered, not just the result's label. Horizon's
            // item-only drain would merge stacks with different
            // components into it, silently relabelling them (plain
            // stacks drained under a tagged prototype would come
            // back tagged, and vice versa) -- the same identity
            // rewrite the Bedrock duplicate in `src/containers.rs`
            // `remove_type` guards against for meta/bundle. The
            // production caller interns full Bedrock identity into
            // the item id with an empty prototype, so matching
            // components here changes nothing on that path. Compare
            // the maps directly: `same_item_components` against the
            // count-0 result reads it as air and never matches.
            // Empty slots are never a drain source: a count-0
            // ghost of the item (or an air stack) contributes
            // nothing, so splitting it and journalling it only
            // wasted the split, a reference clone and -- when it
            // was the first match -- the journal allocation, and
            // a positive-count air stack retained by `from_items`
            // would have been drained into an air result with no
            // `changed` notification (the result reads empty).
            let matches = {
                let slot = s.read();
                !slot.is_empty()
                    && slot.item() == item
                    && slot.components == result.read().components
            };
            if matches {
                let wanted = amount.wrapping_sub(result.read().count());
                drained.push((s.clone(), s.read().count));
                let removed = self.stacks.split(&s, wanted);
                result.write().grow(removed.read().count());
                if result.read().count() == amount {
                    break;
                }
            }
        }
        if !result.read().is_empty() {
            if let Err(e) = hooks.changed(self) {
                drained.rollback();
                return Err(ContainerError::Callback(e));
            }
        }
        Ok(result)
    }
    pub fn clear<H: ContainerHooks<I, K, V>>(
        &mut self,
        hooks: &mut H,
    ) -> Result<(), ContainerError<H::Error>> {
        let len = self.items.len();
        let empty = self.stacks.empty();
        let old = std::mem::replace(&mut self.items, vec![empty; len]);
        if let Err(e) = hooks.changed(self) {
            self.items = old;
            return Err(ContainerError::Callback(e));
        }
        Ok(())
    }
    pub fn remove_all<H: ContainerHooks<I, K, V>>(
        &mut self,
        hooks: &mut H,
    ) -> ContainerResult<Vec<StackRef<I, K, V>>, H::Error> {
        let result = self
            .items
            .iter()
            .filter(|s| !s.read().is_empty())
            .cloned()
            .collect();
        self.clear(hooks)?;
        Ok(result)
    }
    pub fn add<H: ContainerHooks<I, K, V>>(
        &mut self,
        stack: &StackRef<I, K, V>,
        hooks: &mut H,
    ) -> Result<StackRef<I, K, V>, ContainerError<H::Error>> {
        if stack.read().is_empty() {
            return Ok(self.stacks.empty());
        }
        let remainder = self.stacks.copy(stack);
        // The remainder is a fresh copy no hook can reach during the
        // merge scan (`changed`/`max_stack_size` see only the
        // container, `item_max_stack_size` sees the target slot), and
        // shrinking it never changes its item, so its identity is
        // read once here instead of borrowing it for every slot.
        let remainder_item = remainder.read().item();
        // Journal of the slots mutated below, recorded before each
        // mutation so any later callback error can restore exactly
        // those slots; the caller's stack is untouched (`remainder`
        // is a copy), so rolling back conserves items even though
        // the Err carries no leftover.
        let mut journal = Journal::Empty;
        for index in 0..self.size() {
            // Clone only same-item targets (see `can_add`). Empty
            // slots (including count-0 ghosts of the offered item)
            // and foreign-item slots can never merge with the
            // non-empty remainder, so they skip borrowing the
            // remainder and comparing components; only a same-item
            // candidate pays for the full identity check.
            let same = {
                let slot = self.items[index].read();
                !slot.is_empty()
                    && slot.item() == remainder_item
                    && slot.same_item_components(&remainder.read())
            };
            if same {
                let target = self.items[index].clone();
                let limit = match self.limit(&target, hooks) {
                    Ok(limit) => limit,
                    Err(e) => {
                        journal.rollback(&mut self.items);
                        return Err(e);
                    }
                };
                // Saturating, not wrapping: a limit near
                // `i32::MIN` minus a positive slot count wraps
                // to a huge positive "room", so `add` merged
                // into a slot under a non-positive limit that
                // `can_add` correctly reported as having no
                // room. Saturation keeps the room non-positive.
                let amount = remainder
                    .read()
                    .count()
                    .min(limit.saturating_sub(target.read().count()));
                if amount > 0 {
                    journal.push((index, target.clone(), target.read().count));
                    target.write().grow(amount);
                    remainder.write().shrink(amount);
                    if let Err(e) = hooks.changed(self) {
                        journal.rollback(&mut self.items);
                        return Err(ContainerError::Callback(e));
                    }
                }
                if remainder.read().is_empty() {
                    return Ok(self.stacks.empty());
                }
            }
        }
        for index in 0..self.size() {
            if self.items[index].read().is_empty() {
                // Bedrock boundary: split at the limit so an over-limit
                // remainder keeps its excess as leftover (see header);
                // in-limit remainders move whole, exactly as Horizon.
                // The limit depends only on the container and the
                // remainder, never on which empty slot was found, so
                // query it once: routing through `set` re-queried the
                // virtual hook and its `limit_size` could truncate the
                // already-split chunk to a second, smaller limit,
                // destroying the difference instead of returning it.
                // Likewise a non-positive limit ends the search rather
                // than re-querying per empty slot and landing in a
                // later slot, which would break first-empty order.
                let limit = match self.limit(&remainder, hooks) {
                    Ok(limit) => limit,
                    Err(e) => {
                        journal.rollback(&mut self.items);
                        return Err(e);
                    }
                };
                if limit <= 0 {
                    break;
                }
                journal.push((
                    index,
                    self.items[index].clone(),
                    self.items[index].read().count,
                ));
                let amount = remainder.read().count().min(limit);
                let moved = self.stacks.split(&remainder, amount);
                self.items[index] = moved;
                if let Err(e) = hooks.changed(self) {
                    journal.rollback(&mut self.items);
                    return Err(ContainerError::Callback(e));
                }
                break;
            }
        }
        if remainder.read().is_empty() {
            Ok(self.stacks.empty())
        } else {
            Ok(remainder)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    // Same instantiation as the Bedrock production caller: interned u32
    // item identity, 0 = air, empty component prototype.
    struct Hooks {
        cap: i32,
        changed: usize,
    }
    impl ContainerHooks<u32, u8, i64> for Hooks {
        type Error = std::convert::Infallible;
        fn max_stack_size(
            &mut self,
            _c: &mut SimpleContainer<u32, u8, i64>,
        ) -> Result<i32, Self::Error> {
            Ok(self.cap)
        }
        fn item_max_stack_size(&self, _s: &StackRef<u32, u8, i64>) -> i32 {
            self.cap
        }
        fn changed(
            &mut self,
            _c: &mut SimpleContainer<u32, u8, i64>,
        ) -> Result<(), Self::Error> {
            self.changed += 1;
            Ok(())
        }
    }
    fn container(
        slots: &[(u32, i32)],
    ) -> (ItemStacks<u32, u8, i64>, SimpleContainer<u32, u8, i64>) {
        let stacks: ItemStacks<u32, u8, i64> = ItemStacks::new(0);
        let items = slots
            .iter()
            .map(|&(item, count)| {
                if item == 0 {
                    stacks.empty()
                } else {
                    stacks.create(item, count, Prototype::new([]))
                }
            })
            .collect();
        let container = SimpleContainer::from_items(items, stacks.clone());
        (stacks, container)
    }
    #[test]
    fn add_merges_then_fills_first_empty() {
        let (stacks, mut c) = container(&[(7, 60), (0, 0), (7, 10)]);
        let mut hooks = Hooks { cap: 64, changed: 0 };
        let offer = stacks.create(7, 20, Prototype::new([]));
        let rest = c.add(&offer, &mut hooks).unwrap();
        assert!(rest.read().is_empty());
        // Merge pass fills both existing stacks before the empty slot.
        assert_eq!(c.items()[0].read().count(), 64);
        assert_eq!(c.items()[2].read().count(), 26);
        assert!(c.items()[1].read().is_empty());
        assert_eq!(offer.read().count(), 20); // caller's stack untouched
    }
    #[test]
    fn merge_scan_skips_empty_ghost_and_foreign_slots() {
        // The merge scan short-circuits empty and foreign-item
        // slots without borrowing the offer/remainder: a count-0
        // ghost of the offered item is not a merge target (it is
        // filled later, as the first empty slot), a foreign stack
        // is untouched, and the partial same-item stack merges
        // first even though both precede it.
        let (stacks, mut c) = container(&[(7, 0), (8, 5), (7, 60), (0, 0)]);
        let mut hooks = Hooks { cap: 64, changed: 0 };
        let offer = stacks.create(7, 10, Prototype::new([]));
        assert!(c.can_add(&offer, &mut hooks).unwrap());
        assert_eq!(hooks.changed, 0);
        let rest = c.add(&offer, &mut hooks).unwrap();
        assert!(rest.read().is_empty());
        assert_eq!(c.items()[2].read().count(), 64); // merged first
        assert_eq!(c.items()[0].read().count(), 6); // ghost filled as empty
        assert_eq!(c.items()[1].read().count(), 5); // foreign untouched
        assert!(c.items()[3].read().is_empty());
        assert_eq!(hooks.changed, 2); // one merge, one placement
        // No empty slot and the only same-item stack full: the
        // foreign slot offers no room, so nothing is placed.
        let (stacks, mut c) = container(&[(8, 5), (7, 64)]);
        let mut hooks = Hooks { cap: 64, changed: 0 };
        let offer = stacks.create(7, 10, Prototype::new([]));
        assert!(!c.can_add(&offer, &mut hooks).unwrap());
        let rest = c.add(&offer, &mut hooks).unwrap();
        assert_eq!(rest.read().count(), 10);
        assert_eq!(c.items()[0].read().count(), 5);
        assert_eq!(c.items()[1].read().count(), 64);
        assert_eq!(hooks.changed, 0);
    }
    #[test]
    fn over_limit_remainder_is_split_not_destroyed() {
        let (stacks, mut c) = container(&[(0, 0), (0, 0)]);
        let mut hooks = Hooks { cap: 64, changed: 0 };
        let offer = stacks.create(7, 130, Prototype::new([]));
        let rest = c.add(&offer, &mut hooks).unwrap();
        // One Horizon add fills one empty slot, capped; excess survives.
        assert_eq!(c.items()[0].read().count(), 64);
        assert!(c.items()[1].read().is_empty());
        assert_eq!(rest.read().count(), 66);
        // A second add places the next chunk the same way.
        let rest = c.add(&rest, &mut hooks).unwrap();
        assert_eq!(c.items()[1].read().count(), 64);
        assert_eq!(rest.read().count(), 2);
    }
    #[test]
    fn empty_placement_queries_the_limit_once() {
        // A stateful virtual size hook whose cap drops after the
        // first query: the split chunk must not be re-limited by
        // `set` to the second cap, destroying the difference.
        struct ShrinkingCap {
            calls: usize,
        }
        impl ContainerHooks<u32, u8, i64> for ShrinkingCap {
            type Error = std::convert::Infallible;
            fn max_stack_size(
                &mut self,
                _c: &mut SimpleContainer<u32, u8, i64>,
            ) -> Result<i32, Self::Error> {
                self.calls += 1;
                Ok(if self.calls == 1 { 64 } else { 1 })
            }
            fn item_max_stack_size(&self, _s: &StackRef<u32, u8, i64>) -> i32 {
                64
            }
            fn changed(
                &mut self,
                _c: &mut SimpleContainer<u32, u8, i64>,
            ) -> Result<(), Self::Error> {
                Ok(())
            }
        }
        let (stacks, mut c) = container(&[(0, 0), (0, 0)]);
        let mut hooks = ShrinkingCap { calls: 0 };
        let offer = stacks.create(7, 130, Prototype::new([]));
        let rest = c.add(&offer, &mut hooks).unwrap();
        assert_eq!(hooks.calls, 1);
        assert_eq!(c.items()[0].read().count(), 64);
        assert_eq!(rest.read().count(), 66);
    }
    #[test]
    fn cap_one_and_full_container_return_leftover() {
        let (stacks, mut c) = container(&[(7, 1), (0, 0)]);
        let mut hooks = Hooks { cap: 1, changed: 0 };
        let offer = stacks.create(7, 3, Prototype::new([]));
        let rest = c.add(&offer, &mut hooks).unwrap();
        assert_eq!(c.items()[1].read().count(), 1);
        assert_eq!(rest.read().count(), 2);
        assert!(!c.can_add(&offer, &mut hooks).unwrap());
        let rest = c.add(&offer, &mut hooks).unwrap();
        assert_eq!(rest.read().count(), 3);
    }
    struct FailingHooks {
        cap: i32,
        fail_max: bool,
        fail_changed: bool,
    }
    impl ContainerHooks<u32, u8, i64> for FailingHooks {
        type Error = ();
        fn max_stack_size(
            &mut self,
            _c: &mut SimpleContainer<u32, u8, i64>,
        ) -> Result<i32, Self::Error> {
            if self.fail_max {
                Err(())
            } else {
                Ok(self.cap)
            }
        }
        fn item_max_stack_size(&self, _s: &StackRef<u32, u8, i64>) -> i32 {
            self.cap
        }
        fn changed(
            &mut self,
            _c: &mut SimpleContainer<u32, u8, i64>,
        ) -> Result<(), Self::Error> {
            if self.fail_changed {
                Err(())
            } else {
                Ok(())
            }
        }
    }
    fn failing(cap: i32, fail_max: bool, fail_changed: bool) -> FailingHooks {
        FailingHooks {
            cap,
            fail_max,
            fail_changed,
        }
    }
    #[test]
    fn can_add_agrees_with_add_on_empty_and_zero_limit() {
        let (stacks, mut c) = container(&[(0, 0)]);
        let offer = stacks.create(7, 1, Prototype::new([]));
        assert!(c
            .can_add(&offer, &mut Hooks { cap: 64, changed: 0 })
            .unwrap());
        // Empty slot but zero limit: `add` places nothing.
        assert!(!c
            .can_add(&offer, &mut Hooks { cap: 0, changed: 0 })
            .unwrap());
        // Empty offer places nothing even into an empty slot.
        assert!(!c
            .can_add(&stacks.empty(), &mut Hooks { cap: 64, changed: 0 })
            .unwrap());
    }
    #[test]
    fn can_add_respects_container_cap_below_item_limit() {
        // Container cap 1, item limit 64: a same-item slot already
        // holding one has no room (`add` merges nothing and, with
        // no empty slot, returns the whole offer), so `can_add`
        // must not promise room from the item limit alone. An
        // empty slot still accepts, and a zero container cap
        // accepts nothing even into an empty slot.
        struct SplitCap {
            container_cap: i32,
        }
        impl ContainerHooks<u32, u8, i64> for SplitCap {
            type Error = std::convert::Infallible;
            fn max_stack_size(
                &mut self,
                _c: &mut SimpleContainer<u32, u8, i64>,
            ) -> Result<i32, Self::Error> {
                Ok(self.container_cap)
            }
            fn item_max_stack_size(&self, _s: &StackRef<u32, u8, i64>) -> i32 {
                64
            }
            fn changed(
                &mut self,
                _c: &mut SimpleContainer<u32, u8, i64>,
            ) -> Result<(), Self::Error> {
                Ok(())
            }
        }
        let (stacks, mut c) = container(&[(7, 1)]);
        let offer = stacks.create(7, 1, Prototype::new([]));
        let mut hooks = SplitCap { container_cap: 1 };
        assert!(!c.can_add(&offer, &mut hooks).unwrap());
        let rest = c.add(&offer, &mut hooks).unwrap();
        assert_eq!(rest.read().count(), 1);
        let (_s, mut c) = container(&[(7, 1), (0, 0)]);
        assert!(c.can_add(&offer, &mut hooks).unwrap());
        let (_s, mut c) = container(&[(0, 0)]);
        let mut hooks = SplitCap { container_cap: 0 };
        assert!(!c.can_add(&offer, &mut hooks).unwrap());
    }
    #[test]
    fn callback_errors_roll_back_mutations() {
        // set: failing size hook leaves slot and stack untouched;
        // failing changed restores both (no silent truncation).
        let (stacks, mut c) = container(&[(8, 5)]);
        let stack = stacks.create(7, 100, Prototype::new([]));
        assert!(c.set(0, stack.clone(), &mut failing(64, true, false)).is_err());
        assert_eq!(c.items()[0].read().item(), 8);
        assert_eq!(stack.read().count(), 100);
        assert!(c.set(0, stack.clone(), &mut failing(64, false, true)).is_err());
        assert_eq!(c.items()[0].read().item(), 8);
        assert_eq!(c.items()[0].read().count(), 5);
        assert_eq!(stack.read().count(), 100);
        // remove / remove_type / clear: the split or cleared
        // stacks are not destroyed by a failing changed hook.
        let (_s, mut c) = container(&[(7, 10), (7, 10)]);
        assert!(c.remove(0, 4, &mut failing(64, false, true)).is_err());
        assert_eq!(c.items()[0].read().count(), 10);
        assert!(c
            .remove_type(7, Prototype::new([]), 12, &mut failing(64, false, true))
            .is_err());
        assert_eq!(c.items()[0].read().count(), 10);
        assert_eq!(c.items()[1].read().count(), 10);
        assert!(c.clear(&mut failing(64, false, true)).is_err());
        assert_eq!(c.count_item(7), 20);
        // add: failing changed after a merge or an empty-slot
        // placement restores the slots; the offer is untouched.
        let (stacks, mut c) = container(&[(7, 60), (0, 0)]);
        let offer = stacks.create(7, 10, Prototype::new([]));
        assert!(c.add(&offer, &mut failing(64, false, true)).is_err());
        assert_eq!(c.items()[0].read().count(), 60);
        assert!(c.items()[1].read().is_empty());
        assert_eq!(offer.read().count(), 10);
        let (stacks, mut c) = container(&[(0, 0)]);
        let offer = stacks.create(7, 10, Prototype::new([]));
        assert!(c.add(&offer, &mut failing(64, false, true)).is_err());
        assert!(c.items()[0].read().is_empty());
        assert_eq!(offer.read().count(), 10);
    }
    #[test]
    fn remove_type_drains_only_matching_components() {
        // Same item id, different components: a plain gather must
        // skip the tagged stack (reverse scan drains slot 2, then
        // slot 0), and a tagged gather must skip the plain ones --
        // neither may relabel what it took.
        let stacks: ItemStacks<u32, u8, i64> = ItemStacks::new(0);
        let items = vec![
            stacks.create(7, 10, Prototype::new([])),
            stacks.create(7, 10, Prototype::new([(1, 10)])),
            stacks.create(7, 10, Prototype::new([])),
        ];
        let mut c = SimpleContainer::from_items(items, stacks.clone());
        let mut hooks = Hooks { cap: 64, changed: 0 };
        let taken = c
            .remove_type(7, Prototype::new([]), 12, &mut hooks)
            .unwrap();
        assert_eq!(taken.read().count(), 12);
        assert_eq!(taken.read().components.get(&1), None);
        assert_eq!(c.items()[0].read().count(), 8);
        assert_eq!(c.items()[1].read().count(), 10);
        assert_eq!(c.items()[2].read().count(), 0);
        let taken = c
            .remove_type(7, Prototype::new([(1, 10)]), 4, &mut hooks)
            .unwrap();
        assert_eq!(taken.read().count(), 4);
        assert_eq!(taken.read().components.get(&1), Some(&10));
        assert_eq!(c.items()[0].read().count(), 8);
        assert_eq!(c.items()[1].read().count(), 6);
    }
    #[test]
    fn remove_and_remove_type_split_in_horizon_order() {
        let (stacks, mut c) = container(&[(7, 10), (8, 5), (7, 10)]);
        let mut hooks = Hooks { cap: 64, changed: 0 };
        let taken = c.remove(0, 4, &mut hooks).unwrap();
        assert_eq!(taken.read().count(), 4);
        assert_eq!(c.items()[0].read().count(), 6);
        // remove_type scans from the last slot backwards.
        let taken = c
            .remove_type(7, Prototype::new([]), 12, &mut hooks)
            .unwrap();
        assert_eq!(taken.read().count(), 12);
        assert_eq!(c.items()[2].read().count(), 0);
        assert_eq!(c.items()[0].read().count(), 4);
        assert_eq!(c.count_item(7), 4);
        let _ = stacks;
    }
    #[test]
    fn count_item_saturates_instead_of_wrapping_negative() {
        // Two unlimited stacks retained by `from_items`: the
        // wrapping fold totalled -2, so the container looked
        // empty of the item it holds most of. The total now
        // saturates at `i32::MAX`, like the production container
        // count and `plain_count_item`; other items and ghost
        // (count-0) slots contribute nothing.
        let (_stacks, c) = container(&[
            (7, i32::MAX),
            (7, i32::MAX),
            (8, 64),
            (7, 0),
        ]);
        assert_eq!(c.count_item(7), i32::MAX);
        assert_eq!(c.count_item(8), 64);
        assert_eq!(c.count_item(9), 0);
        // Just under the ceiling still sums exactly.
        let (_stacks, c) = container(&[(7, i32::MAX - 5), (7, 5)]);
        assert_eq!(c.count_item(7), i32::MAX);
        let (_stacks, c) = container(&[(7, i32::MAX - 5), (7, 4)]);
        assert_eq!(c.count_item(7), i32::MAX - 1);
    }
    #[test]
    fn extreme_non_positive_limit_never_merges() {
        // Limit `i32::MIN` against a slot holding 60: wrapping
        // room arithmetic turned that into ~2.1 billion free
        // spaces and merged the whole offer, while `can_add`
        // said no room. A non-positive limit accepts nothing,
        // by merge or by empty-slot placement.
        let (stacks, mut c) = container(&[(7, 60), (0, 0)]);
        let mut hooks = Hooks {
            cap: i32::MIN,
            changed: 0,
        };
        let offer = stacks.create(7, 10, Prototype::new([]));
        assert!(!c.can_add(&offer, &mut hooks).unwrap());
        let rest = c.add(&offer, &mut hooks).unwrap();
        assert_eq!(rest.read().count(), 10);
        assert_eq!(c.items()[0].read().count(), 60);
        assert!(c.items()[1].read().is_empty());
        assert_eq!(hooks.changed, 0);
    }
    #[test]
    fn add_rolls_back_every_mutated_slot_on_late_callback_error() {
        // The rollback journal records each mutated slot, not a
        // whole-container snapshot: an error after several successful
        // mutations (two merges, then the empty-slot placement) must
        // restore all of them, and a limit-hook error mid-merge must
        // restore the merges already done. Untouched slots and the
        // caller's offer stay as they were.
        struct FailOn {
            max_calls: usize,
            fail_max_on: usize,
            changed_calls: usize,
            fail_changed_on: usize,
        }
        impl ContainerHooks<u32, u8, i64> for FailOn {
            type Error = ();
            fn max_stack_size(
                &mut self,
                _c: &mut SimpleContainer<u32, u8, i64>,
            ) -> Result<i32, Self::Error> {
                self.max_calls += 1;
                if self.max_calls == self.fail_max_on {
                    Err(())
                } else {
                    Ok(64)
                }
            }
            fn item_max_stack_size(&self, _s: &StackRef<u32, u8, i64>) -> i32 {
                64
            }
            fn changed(
                &mut self,
                _c: &mut SimpleContainer<u32, u8, i64>,
            ) -> Result<(), Self::Error> {
                self.changed_calls += 1;
                if self.changed_calls == self.fail_changed_on {
                    Err(())
                } else {
                    Ok(())
                }
            }
        }
        // Merge, merge, placement: the third `changed` fails.
        let (stacks, mut c) = container(&[(7, 60), (8, 5), (0, 0), (7, 60)]);
        let offer = stacks.create(7, 20, Prototype::new([]));
        let mut hooks = FailOn {
            max_calls: 0,
            fail_max_on: 0,
            changed_calls: 0,
            fail_changed_on: 3,
        };
        assert!(c.add(&offer, &mut hooks).is_err());
        assert_eq!(hooks.changed_calls, 3);
        assert_eq!(c.items()[0].read().count(), 60);
        assert_eq!(c.items()[1].read().count(), 5);
        assert!(c.items()[2].read().is_empty());
        assert_eq!(c.items()[3].read().count(), 60);
        assert_eq!(offer.read().count(), 20);
        // The second merge's limit query fails after the first merge.
        let (stacks, mut c) = container(&[(7, 60), (7, 60)]);
        let offer = stacks.create(7, 20, Prototype::new([]));
        let mut hooks = FailOn {
            max_calls: 0,
            fail_max_on: 2,
            changed_calls: 0,
            fail_changed_on: 0,
        };
        assert!(c.add(&offer, &mut hooks).is_err());
        assert_eq!(c.items()[0].read().count(), 60);
        assert_eq!(c.items()[1].read().count(), 60);
        assert_eq!(offer.read().count(), 20);
    }
    #[test]
    fn add_rollback_restores_aliased_stack_through_journal_growth() {
        // The journal keeps its first entry inline and only
        // allocates from the second mutated slot on (the one-item
        // hopper merge never allocates for it). Growing past the
        // inline entry must not lose or reorder entries: here one
        // stack object aliases two slots and a rising cap lets
        // `add` merge through both indices (60 -> 64 -> 100), then
        // the second `changed` fails. Reverse-order rollback ends
        // at the original 60; forward order would strand the stack
        // at the intermediate 64.
        struct RisingCap {
            max_calls: usize,
            changed_calls: usize,
            fail_changed_on: usize,
        }
        impl ContainerHooks<u32, u8, i64> for RisingCap {
            type Error = ();
            fn max_stack_size(
                &mut self,
                _c: &mut SimpleContainer<u32, u8, i64>,
            ) -> Result<i32, Self::Error> {
                self.max_calls += 1;
                Ok(if self.max_calls == 1 { 64 } else { 100 })
            }
            fn item_max_stack_size(&self, _s: &StackRef<u32, u8, i64>) -> i32 {
                100
            }
            fn changed(
                &mut self,
                _c: &mut SimpleContainer<u32, u8, i64>,
            ) -> Result<(), Self::Error> {
                self.changed_calls += 1;
                if self.changed_calls == self.fail_changed_on {
                    Err(())
                } else {
                    Ok(())
                }
            }
        }
        let stacks: ItemStacks<u32, u8, i64> = ItemStacks::new(0);
        let aliased = stacks.create(7, 60, Prototype::new([]));
        let mut c = SimpleContainer::from_items(
            vec![aliased.clone(), aliased.clone()],
            stacks.clone(),
        );
        let offer = stacks.create(7, 100, Prototype::new([]));
        let mut hooks = RisingCap {
            max_calls: 0,
            changed_calls: 0,
            fail_changed_on: 2,
        };
        assert!(c.add(&offer, &mut hooks).is_err());
        assert_eq!(hooks.changed_calls, 2);
        assert_eq!(aliased.read().count(), 60);
        assert_eq!(c.items()[0].read().count(), 60);
        assert_eq!(c.items()[1].read().count(), 60);
        assert_eq!(offer.read().count(), 100);
        // Success path through the same journal growth: both
        // merges land on the aliased stack, excess stays leftover.
        let aliased = stacks.create(7, 60, Prototype::new([]));
        let mut c = SimpleContainer::from_items(
            vec![aliased.clone(), aliased.clone()],
            stacks.clone(),
        );
        let mut hooks = RisingCap {
            max_calls: 0,
            changed_calls: 0,
            fail_changed_on: 0,
        };
        let rest = c.add(&offer, &mut hooks).unwrap();
        assert_eq!(aliased.read().count(), 100);
        assert_eq!(rest.read().count(), 60);
    }
    #[test]
    fn remove_type_skips_empty_slots_and_rolls_back_single_drain() {
        // A count-0 ghost of the gathered item is not a drain
        // source: the reverse scan passes over it (and the air
        // slot) and takes everything from the one real stack,
        // with exactly one `changed` notification. The drain
        // journal keeps that single entry inline (no allocation,
        // as with `add`'s journal); growing past it is covered
        // by the multi-slot rollback in
        // `callback_errors_roll_back_mutations`.
        let (stacks, mut c) = container(&[(7, 10), (0, 0), (7, 0)]);
        let mut hooks = Hooks { cap: 64, changed: 0 };
        let taken = c
            .remove_type(7, Prototype::new([]), 4, &mut hooks)
            .unwrap();
        assert_eq!(taken.read().count(), 4);
        assert_eq!(c.items()[0].read().count(), 6);
        assert!(c.items()[1].read().is_empty());
        assert!(c.items()[2].read().is_empty());
        assert_eq!(hooks.changed, 1);
        // Only ghosts/air hold the item: nothing is drained and
        // no `changed` fires for the empty result.
        let (_s, mut c) = container(&[(7, 0), (0, 0), (8, 5)]);
        let mut hooks = Hooks { cap: 64, changed: 0 };
        let taken = c
            .remove_type(7, Prototype::new([]), 5, &mut hooks)
            .unwrap();
        assert!(taken.read().is_empty());
        assert_eq!(c.items()[2].read().count(), 5);
        assert_eq!(hooks.changed, 0);
        // Single-slot drain with a failing `changed`: the inline
        // journal entry restores the drained stack, foreign slot
        // untouched.
        let (_s, mut c) = container(&[(7, 10), (8, 5)]);
        assert!(c
            .remove_type(7, Prototype::new([]), 4, &mut failing(64, false, true))
            .is_err());
        assert_eq!(c.items()[0].read().count(), 10);
        assert_eq!(c.items()[1].read().count(), 5);
        let _ = stacks;
    }
}
