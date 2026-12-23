//! Item-stack data kernels over component storage. Stable object identity belongs
//! to the containing item store; CopyResult::Empty means its canonical EMPTY.
//!
//! Horizon copy: this file was byte-identical to Horizon's
//! `item_stack_storage.rs` before the tests below were added. It is the
//! `ItemStack` value kernel (empty/item/count views, copy/split/transmute,
//! grow/shrink/limit, same-item-components, consume) over the copied
//! component map. Bedrock harmonizations in the kernel itself, each leaving
//! every valid amount unchanged: `split` clamps a negative amount to the
//! zero split, `shrink` and `consume`/`consume_and_return` clamp the
//! amount to
//! `[0, count]`, because the copied `shrink(negative)` grew the source
//! (item duplication / resurrection of a count-0 stored-item stack) and an
//! over-count `consume_and_return` returned more than the source held, for
//! any caller computing an unguarded amount. `limit_size` likewise clamps a
//! negative limit to 0 instead of storing a negative count, and re-zeroes
//! an empty stack's raw count (polluted air / negative ghost) instead of
//! skipping it, keeping the stored item for the accumulator pattern.
//! `copy_with_count` likewise clamps a negative count to 0 (the zero
//! copy `split` already returns) instead of storing a negative raw
//! count in the copy. `grow` is the
//! remaining mutator: a negative amount floors the result at 0 instead of
//! bypassing `shrink`'s clamp and storing a negative raw count, and growing
//! an air stack is a no-op that re-zeroes the raw count instead of
//! polluting the shared canonical EMPTY's count field (snapshot/rollback
//! read that raw field). Positive amounts keep Java-int wrapping, and a
//! count-0 stored-item stack still grows (the accumulator pattern).
//! `copy_and_clear` on an empty stack likewise re-zeroes the raw count
//! (as `split`/`consume` already did via `shrink`/`grow`) instead of
//! leaving a polluted air/negative count for snapshot/rollback, while
//! keeping the stored item so the accumulator pattern still works.
//! `transmute_copy` uses vanilla `PatchedDataComponentMap.fromMap`
//! (`ComponentMap::from_map`) rather than the sanitizing `from_patch`, so
//! a redundant patch survives a transmute over an equal prototype and the
//! result still does not stack with a pristine stack. Caller-less
//! surface (`stored_item`, `component`, `transmute_copy`, `same_item`,
//! `matches`, `consume`, `consume_and_return`: no caller anywhere in the
//! live tree outside this file's tests and `item_stack_refs` tests) is
//! demoted to `pub(crate)`; it is Horizon parity kept for the integrator,
//! not wired behavior, and must not be cited as live.
//!
//! Bedrock harmonization lives at the caller: `src/containers.rs`
//! `add_item_to_indices` interns each Bedrock stack identity
//! (name+meta+NBT+side data+recursive bundle contents, per
//! `Stack::same_item`) to a `u32` item id (0 = air),
//! creates these stacks with an empty prototype, and lets Horizon's
//! `SimpleContainer::add` decide merge/empty placement through this kernel
//! (`is_empty`/`item`/`count`/`same_item_components`/`grow`/`shrink`/
//! `copy`/`split`; `copy_and_clear`/`copy_with_count` are wired through
//! `inventory_pickup`, `limit_size` through `SimpleContainer::set`); the
//! resulting counts are written
//! back to the Bedrock slots and leftover. The local Bedrock `Stack`
//! (identity template, `split_off`, side tables) therefore remains a
//! parallel owner outside this sole file: deleting it and feeding real
//! component prototypes/patches instead of interned ids is integrator work,
//! so this module alone does not claim the duplicate-deleted condition.
use crate::component_patch::{ComponentMap, Patch, Prototype};
#[derive(Clone, Debug)]
pub struct ItemStackData<I, K, V> {
    item: I,
    air: I,
    pub count: i32,
    pub pop_time: i32,
    pub components: ComponentMap<K, V>,
}
#[derive(Clone, Debug)]
pub enum CopyResult<T> {
    Empty,
    Stack(T),
}
impl<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq> ItemStackData<I, K, V> {
    pub fn new(item: I, air: I, count: i32, prototype: Prototype<K, V>) -> Self {
        Self {
            item,
            air,
            count,
            pop_time: 0,
            components: ComponentMap::new(prototype),
        }
    }
    pub fn is_empty(&self) -> bool {
        self.item == self.air || self.count <= 0
    }
    #[allow(dead_code)] // caller-less Horizon parity, see header
    pub(crate) fn stored_item(&self) -> I {
        self.item
    }
    pub fn item(&self) -> I {
        if self.is_empty() { self.air } else { self.item }
    }
    pub fn count(&self) -> i32 {
        if self.is_empty() { 0 } else { self.count }
    }
    #[allow(dead_code)] // caller-less Horizon parity, see header
    pub(crate) fn component(&self, key: &K) -> Option<&V> {
        if self.is_empty() {
            None
        } else {
            self.components.get(key)
        }
    }
    pub fn visible_patch(&self) -> Patch<K, V> {
        if self.is_empty() {
            Patch::new([])
        } else {
            self.components.as_patch()
        }
    }
    pub fn copy(&self) -> CopyResult<Self> {
        if self.is_empty() {
            CopyResult::Empty
        } else {
            CopyResult::Stack(self.clone())
        }
    }
    pub fn copy_with_count(&self, count: i32) -> CopyResult<Self> {
        match self.copy() {
            CopyResult::Empty => CopyResult::Empty,
            CopyResult::Stack(mut s) => {
                // Bedrock harmonization (see header): a negative count
                // is the zero copy, never a stored negative raw count
                // for snapshot/rollback to read back.
                s.count = count.max(0);
                CopyResult::Stack(s)
            }
        }
    }
    pub fn copy_and_clear(&mut self) -> CopyResult<Self> {
        if self.is_empty() {
            // Re-zero the raw count like `split`/`consume` already do via
            // `shrink`/`grow`: an air stack carrying a polluted raw count
            // (or a negative one) must not leak it into snapshot/rollback,
            // which read the raw field. Stored item/components stay, so a
            // drained stored-item stack still grows as an accumulator.
            self.count = 0;
            return CopyResult::Empty;
        }
        let copy = self.clone();
        self.count = 0;
        CopyResult::Stack(copy)
    }
    pub fn grow(&mut self, amount: i32) {
        // Bedrock harmonization (see header): air never accumulates --
        // the canonical EMPTY is one shared object, so a raw count
        // stored on it leaks into every slot snapshot/rollback. A
        // negative amount floors at 0 like `shrink`'s clamp instead of
        // storing a negative raw count; positive amounts wrap like
        // Java ints, and count-0 stored-item stacks still grow.
        if self.item == self.air {
            self.count = 0;
            return;
        }
        let next = self.count().wrapping_add(amount);
        self.count = if amount < 0 { next.max(0) } else { next };
    }
    pub fn shrink(&mut self, amount: i32) {
        // Bedrock harmonization (see header): clamp to `[0, count]`, as
        // `consume` already does. A negative amount is a no-op, never a
        // grow (`wrapping_neg(i32::MIN)` also destroyed the stack), and
        // an over-count amount empties to exactly 0 instead of storing
        // a negative count in the raw field callers snapshot/roll back
        // (`SimpleContainer::snapshot`) and later `grow` from.
        let amount = amount.clamp(0, self.count());
        self.grow(amount.wrapping_neg());
    }
    pub fn limit_size(&mut self, limit: i32) {
        // Bedrock harmonization (see header): a negative limit is 0,
        // and an empty stack's raw count is re-zeroed (polluted air /
        // negative ghost) instead of skipped, as `copy_and_clear`
        // already does; the stored item stays, so a drained stack
        // still grows as an accumulator.
        let limit = limit.max(0);
        if self.is_empty() {
            self.count = 0;
        } else if self.count() > limit {
            self.count = limit;
        }
    }
    pub fn split(&mut self, amount: i32) -> CopyResult<Self> {
        // Bedrock harmonization (see header): a negative amount is the
        // zero split, never a grow of the source via `shrink(negative)`.
        let amount = amount.clamp(0, self.count());
        let copy = self.copy_with_count(amount);
        self.shrink(amount);
        copy
    }
    #[allow(dead_code)] // caller-less Horizon parity, see header
    pub(crate) fn transmute_copy(
        &self,
        item: I,
        prototype: Prototype<K, V>,
        count: i32,
    ) -> CopyResult<Self> {
        if self.is_empty() {
            return CopyResult::Empty;
        }
        CopyResult::Stack(Self {
            item,
            air: self.air,
            count,
            pop_time: 0,
            // Vanilla `transmuteCopy` builds the new map with
            // `PatchedDataComponentMap.fromMap`, not the sanitizing
            // apply-patch construction: over an equal prototype the
            // source patch is copied verbatim, so a redundant patch
            // (reachable via `restore_patch`, e.g. a deserialized
            // explicitly-set default) still does not equal/stack with a
            // pristine stack. `from_patch` elided it and made them match.
            components: ComponentMap::from_map(prototype, &self.components),
        })
    }
    #[allow(dead_code)] // caller-less Horizon parity, see header
    pub(crate) fn same_item(&self, other: &Self) -> bool {
        self.item() == other.item()
    }
    pub fn same_item_components(&self, other: &Self) -> bool {
        // Hot in container merge scans: compute emptiness once instead of
        // via `item()` on both sides plus again here. An empty side only
        // matches another empty (a non-empty side's item is never air, so
        // `same_item` was already false there); two non-empty stacks need
        // the same item and equal components, exactly as before.
        let (self_empty, other_empty) = (self.is_empty(), other.is_empty());
        if self_empty || other_empty {
            return self_empty && other_empty;
        }
        self.item == other.item && self.components == other.components
    }
    #[allow(dead_code)] // caller-less Horizon parity, see header
    pub(crate) fn matches(&self, other: &Self) -> bool {
        self.count() == other.count() && self.same_item_components(other)
    }
    #[allow(dead_code)] // caller-less Horizon parity, see header
    pub(crate) fn consume<E>(
        &mut self,
        amount: i32,
        has_actor: bool,
        infinite: impl FnOnce(&mut Self) -> Result<bool, E>,
    ) -> Result<(), E> {
        // Bedrock harmonization (see header): never grow via a negative
        // amount, never shrink past empty.
        let amount = amount.clamp(0, self.count());
        if !has_actor || !infinite(self)? {
            self.shrink(amount);
        }
        Ok(())
    }
    #[allow(dead_code)] // caller-less Horizon parity, see header
    pub(crate) fn consume_and_return<E>(
        &mut self,
        amount: i32,
        has_actor: bool,
        infinite: impl FnOnce(&mut Self) -> Result<bool, E>,
    ) -> Result<CopyResult<Self>, E> {
        // Clamp before copying too, so the returned stack never holds
        // more than the source did (see header).
        let amount = amount.clamp(0, self.count());
        let copy = self.copy_with_count(amount);
        self.consume(amount, has_actor, infinite)?;
        Ok(copy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Stack = ItemStackData<u32, u8, i64>;
    const AIR: u32 = 0;
    const STONE: u32 = 1;
    const DIRT: u32 = 2;

    fn stack(item: u32, count: i32) -> Stack {
        ItemStackData::new(item, AIR, count, Prototype::new([(1, 10)]))
    }
    fn unwrap(result: CopyResult<Stack>) -> Stack {
        match result {
            CopyResult::Stack(s) => s,
            CopyResult::Empty => panic!("expected a stack, got canonical EMPTY"),
        }
    }

    #[test]
    fn empty_views_hide_item_count_and_components() {
        for mut s in [stack(AIR, 5), stack(STONE, 0), stack(STONE, -3)] {
            assert!(s.is_empty());
            assert_eq!(s.item(), AIR);
            assert_eq!(s.count(), 0);
            assert_eq!(s.component(&1), None);
            assert!(s.visible_patch().is_empty());
            assert!(matches!(s.copy(), CopyResult::Empty));
            assert!(matches!(s.copy_and_clear(), CopyResult::Empty));
            // Clearing an empty stack re-zeroes the raw count (polluted
            // air / negative), matching split/consume; snapshot reads raw.
            assert_eq!(s.count, 0);
            assert!(matches!(
                s.transmute_copy(DIRT, Prototype::new([]), 1),
                CopyResult::Empty
            ));
        }
        // Two empties match regardless of stored item/components, as in
        // vanilla `isSameItemSameComponents` on two empty stacks.
        let a = stack(STONE, 0);
        let mut b = stack(DIRT, 0);
        b.components.set(1, Some(99)).unwrap();
        assert!(a.same_item_components(&b));
        assert!(a.matches(&b));
        assert!(!a.same_item_components(&stack(STONE, 1)));
        // Polluted-air empty matches any other empty, never a live stack.
        assert!(stack(AIR, 5).same_item_components(&stack(DIRT, 0)));
        assert!(!stack(AIR, 5).same_item_components(&stack(STONE, 5)));
        // Clearing a drained stack keeps its stored item: it still grows
        // as an accumulator afterwards.
        let mut drained = stack(STONE, -3);
        assert!(matches!(drained.copy_and_clear(), CopyResult::Empty));
        drained.grow(2);
        assert_eq!(drained.item(), STONE);
        assert_eq!(drained.count(), 2);
    }

    #[test]
    fn copy_split_clear_and_transmute_keep_horizon_semantics() {
        let mut s = stack(STONE, 5);
        s.pop_time = 4;
        s.components.set(1, Some(20)).unwrap();
        let copy = unwrap(s.copy());
        assert_eq!(copy.count(), 5);
        assert_eq!(copy.pop_time, 4);
        assert_eq!(copy.component(&1), Some(&20));
        // Component copy-on-write: later mutation does not leak into copies.
        s.components.set(1, Some(30)).unwrap();
        assert_eq!(copy.component(&1), Some(&20));

        let split = unwrap(s.split(2));
        assert_eq!(split.count(), 2);
        assert_eq!(s.count(), 3);
        // Over-split takes only what exists; the source empties.
        let rest = unwrap(s.split(99));
        assert_eq!(rest.count(), 3);
        assert!(s.is_empty());
        assert_eq!(s.stored_item(), STONE);

        // Negative split is the zero split: a distinct count-0 copy, the
        // source neither grows nor resurrects (kernel-level guard; the
        // copied `shrink(negative)` duplicated items).
        let mut s = stack(STONE, 5);
        let neg = unwrap(s.split(-3));
        assert!(neg.is_empty());
        assert_eq!(neg.count(), 0);
        assert_eq!(s.count(), 5);
        let mut drained = stack(STONE, 0);
        assert!(matches!(drained.split(i32::MIN), CopyResult::Empty));
        assert!(drained.is_empty());
        assert_eq!(drained.count, 0);

        let mut s = stack(STONE, 7);
        let cleared = unwrap(s.copy_and_clear());
        assert_eq!(cleared.count(), 7);
        assert_eq!(s.count(), 0);
        assert!(s.is_empty());

        // Transmute carries the patch onto the new prototype (a patch value
        // equal to the new prototype default is elided) and resets pop time.
        let mut s = stack(STONE, 3);
        s.pop_time = 9;
        s.components.set(1, Some(20)).unwrap();
        let dirt = unwrap(s.transmute_copy(DIRT, Prototype::new([(1, 20)]), 2));
        assert_eq!(dirt.item(), DIRT);
        assert_eq!(dirt.count(), 2);
        assert_eq!(dirt.pop_time, 0);
        assert_eq!(dirt.component(&1), Some(&20));
        assert!(dirt.visible_patch().is_empty());

        // Transmute over an EQUAL prototype is vanilla `fromMap`: a
        // redundant patch (prototype-equal set plus orphan removal, as
        // `restore_patch` restores from serialized data) is copied
        // verbatim, so the result still does not match/stack with a
        // pristine stack of the target item. The sanitizing
        // `from_patch` elided both entries and made them match.
        let mut s = stack(STONE, 3);
        s.components
            .restore_patch(&Patch::new([(1, Some(10)), (2, None)]));
        let dirt = unwrap(s.transmute_copy(DIRT, Prototype::new([(1, 10)]), 2));
        assert_eq!(dirt.component(&1), Some(&10));
        assert_eq!(
            dirt.visible_patch().entries(),
            [(1, Some(10)), (2, None)].as_slice()
        );
        let pristine = ItemStackData::new(DIRT, AIR, 2, Prototype::new([(1, 10)]));
        assert!(!dirt.same_item_components(&pristine));
        assert!(!dirt.matches(&pristine));
        // Over a different prototype the patch is re-applied and
        // re-elided: 10 now differs from the new default and is kept,
        // the orphan removal has no prototype value and drops.
        let moved = unwrap(s.transmute_copy(DIRT, Prototype::new([(1, 20)]), 2));
        assert_eq!(
            moved.visible_patch().entries(),
            [(1, Some(10))].as_slice()
        );
        assert_eq!(moved.component(&1), Some(&10));
    }

    #[test]
    fn grow_shrink_limit_and_consume_wrap_like_java_ints() {
        let mut s = stack(STONE, i32::MAX);
        s.grow(1);
        assert_eq!(s.count(), 0); // wrapped negative reads as empty
        assert!(s.is_empty());

        let mut s = stack(STONE, 5);
        s.shrink(2);
        assert_eq!(s.count(), 3);
        s.limit_size(2);
        assert_eq!(s.count(), 2);
        s.limit_size(64);
        assert_eq!(s.count(), 2);

        // No actor, or a non-infinite actor, consumes; infinite does not.
        let mut s = stack(STONE, 5);
        s.consume::<()>(2, false, |_| panic!("no actor, no query"))
            .unwrap();
        assert_eq!(s.count(), 3);
        s.consume::<()>(1, true, |_| Ok(true)).unwrap();
        assert_eq!(s.count(), 3);
        let returned = unwrap(
            s.consume_and_return::<()>(2, true, |_| Ok(false))
                .unwrap(),
        );
        assert_eq!(returned.count(), 2);
        assert_eq!(s.count(), 1);
        // A failing infinite-materials query propagates and does not shrink.
        assert_eq!(s.consume(1, true, |_| Err("boom")), Err("boom"));
        assert_eq!(s.count(), 1);
    }

    #[test]
    fn same_item_components_and_matches_use_patch_not_count() {
        let mut a = stack(STONE, 5);
        let mut b = stack(STONE, 5);
        assert!(a.same_item(&b));
        assert!(a.same_item_components(&b));
        assert!(a.matches(&b));
        b.grow(1);
        assert!(a.same_item_components(&b));
        assert!(!a.matches(&b));
        a.components.set(1, Some(20)).unwrap();
        assert!(a.same_item(&b));
        assert!(!a.same_item_components(&b));
        b.components.set(1, Some(20)).unwrap();
        b.shrink(1);
        assert!(a.matches(&b));
        assert!(!a.same_item(&stack(DIRT, 5)));
    }

    #[test]
    fn unguarded_amounts_never_duplicate_or_store_negative() {
        // Negative/over-count consume: no growth, no shrink past empty,
        // and the returned copy never exceeds what the source held.
        let mut s = stack(STONE, 5);
        s.consume::<()>(-3, false, |_| panic!("no actor, no query"))
            .unwrap();
        assert_eq!(s.count(), 5);
        let returned = unwrap(
            s.consume_and_return::<()>(99, false, |_| panic!("no actor"))
                .unwrap(),
        );
        assert_eq!(returned.count(), 5);
        assert!(s.is_empty());
        let mut drained = stack(STONE, 0);
        drained
            .consume::<()>(-1, false, |_| panic!("no actor, no query"))
            .unwrap();
        assert!(drained.is_empty());
        assert_eq!(drained.count, 0);

        // Direct negative shrink (wired via container merge remainders)
        // neither duplicates a live stack nor resurrects a drained one,
        // and `i32::MIN` does not wrap into destroying the stack.
        let mut s = stack(STONE, 5);
        s.shrink(-3);
        assert_eq!(s.count(), 5);
        s.shrink(i32::MIN);
        assert_eq!(s.count(), 5);
        let mut drained = stack(STONE, 0);
        drained.shrink(-1);
        assert!(drained.is_empty());
        assert_eq!(drained.count, 0);

        // Over-count shrink (e.g. a consumable's `shrink(1)` after an
        // effect callback already drained the stack, or any unguarded
        // amount) empties to exactly 0: the raw field never stores a
        // negative count for snapshot/rollback or a later `grow`.
        let mut s = stack(STONE, 5);
        s.shrink(99);
        assert!(s.is_empty());
        assert_eq!(s.count, 0);
        let mut s = stack(STONE, 5);
        s.shrink(i32::MAX);
        assert!(s.is_empty());
        assert_eq!(s.count, 0);
        let mut drained = stack(STONE, 0);
        drained.shrink(1);
        assert!(drained.is_empty());
        assert_eq!(drained.count, 0);

        // Negative limit empties to exactly 0, never a stored negative.
        let mut s = stack(STONE, 5);
        s.limit_size(-2);
        assert!(s.is_empty());
        assert_eq!(s.count, 0);

        // Limiting an empty stack re-zeroes its raw count instead of
        // skipping it (`SimpleContainer::set` installs, then limits):
        // polluted air / a negative ghost must not leak the raw count
        // into snapshot/rollback, and the ghost still grows after.
        for (item, raw) in [(AIR, 5), (STONE, -3)] {
            let mut s = stack(item, raw);
            s.limit_size(64);
            assert!(s.is_empty());
            assert_eq!(s.count, 0);
        }
        let mut ghost = stack(STONE, -3);
        ghost.limit_size(-2);
        assert_eq!(ghost.count, 0);
        ghost.grow(2);
        assert_eq!(ghost.item(), STONE);
        assert_eq!(ghost.count(), 2);

        // Wired pattern (`SimpleContainer::remove_type` accumulator):
        // a count-0 stored-item stack grown by a removed amount becomes
        // that stack; grow on air stays empty.
        let mut acc = stack(STONE, 0);
        acc.grow(3);
        assert_eq!(acc.item(), STONE);
        assert_eq!(acc.count(), 3);
        let mut air = stack(AIR, 0);
        air.grow(3);
        assert!(air.is_empty());
        assert_eq!(air.item(), AIR);
        // Growing air never stores a raw count on it: the canonical
        // EMPTY is shared, and snapshot/rollback read the raw field,
        // so a polluted count would leak into every empty slot. A
        // pre-polluted air stack is re-zeroed, not accumulated.
        assert_eq!(air.count, 0);
        let mut air = stack(AIR, 5);
        air.grow(3);
        assert_eq!(air.count, 0);
        air.grow(-3);
        assert_eq!(air.count, 0);

        // Negative grow is not a back door around `shrink`'s clamp:
        // it floors at exactly 0, never a stored negative raw count,
        // and `i32::MIN` does not wrap. A partial negative grow still
        // shrinks, matching the copied Java arithmetic.
        let mut s = stack(STONE, 5);
        s.grow(-2);
        assert_eq!(s.count(), 3);
        s.grow(-99);
        assert!(s.is_empty());
        assert_eq!(s.count, 0);
        let mut s = stack(STONE, 5);
        s.grow(i32::MIN);
        assert!(s.is_empty());
        assert_eq!(s.count, 0);
        let mut drained = stack(STONE, 0);
        drained.grow(-1);
        assert!(drained.is_empty());
        assert_eq!(drained.count, 0);

        // Negative `copy_with_count` is the zero copy `split` returns,
        // never a stored negative raw count in the copy (snapshot/
        // rollback read that raw field); the source is untouched and
        // the copy still grows as an accumulator, like a count-0 copy.
        let s = stack(STONE, 5);
        for amount in [-3, i32::MIN] {
            let neg = unwrap(s.copy_with_count(amount));
            assert!(neg.is_empty());
            assert_eq!(neg.count(), 0);
            assert_eq!(neg.count, 0);
        }
        assert_eq!(s.count(), 5);
        let mut zero = unwrap(s.copy_with_count(-3));
        zero.grow(2);
        assert_eq!(zero.item(), STONE);
        assert_eq!(zero.count(), 2);
    }
}
