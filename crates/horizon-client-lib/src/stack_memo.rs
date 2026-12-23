//! Copied from Horizon `horizon-client/src/stack_memo.rs` (StackMemo + strike scope;
//! the combat-view memo and tests are not in the Bedrock shim).
//! A small table that keeps what was worked out from an item stack, for the next stack
//! of the same content (the API form for the mods' hooks, the component view of a weapon).
//!
//! A hit asks the same few questions about the same kit stacks over and over (players with the
//! same kit carry the same sword and armour). The answer is a function of the stack alone, so it is kept with a copy of the stack it was
//! made from and given back only for a stack that is the same in every field (the hash only picks the slot; the stack
//! is compared field by field, and enchantment lists also in their order, which `==` leaves out). One slot per hash
//! value, a newer stack replaces the one in its slot: the table never grows and never goes stale.
use horizon_core::fast_hash::FxHasher;
use horizon_items::items::ItemStack;
use std::hash::{Hash, Hasher};

/// The slots of a table.
const SLOTS: usize = 128;

fn slot_of(stack: &ItemStack) -> usize {
    // Single fast-hash owner: horizon_core::fast_hash (no local Fx duplicate).
    let mut hasher = FxHasher::default();
    stack.hash(&mut hasher);
    (hasher.finish() >> 32) as usize % SLOTS
}

/// Whether `kept` is the same stack as `stack` in every field a conversion of it can read. `==` on a stack takes two
/// enchantment lists of the same levels in a different order as equal (vanilla keeps them in a map), but a patch
/// built from the stack lists them in the stack's order, so the order is compared here too — including on stacks
/// nested in a bundle's contents, whose enchantment order `==` (and the hash, so they share a slot) likewise
/// leaves out.
pub fn same_stack(kept: &ItemStack, stack: &ItemStack) -> bool {
    let default_selected = horizon_items::item_data::BundleSelected::default().0;
    let kept_selected = kept
        .data()
        .map_or(default_selected, |d| d.bundle_selected.0);
    let stack_selected = stack
        .data()
        .map_or(default_selected, |d| d.bundle_selected.0);
    kept == stack
        && kept_selected == stack_selected
        && match (kept.data(), stack.data()) {
            (Some(a), Some(b)) => {
                a.enchantments == b.enchantments
                    && a.stored_enchantments == b.stored_enchantments
                    && a.bundle_contents
                        .iter()
                        .zip(&b.bundle_contents)
                        .all(|(kept, stack)| same_stack(kept, stack))
            }
            _ => true,
        }
}

/// What was worked out from stacks, one answer per hash slot.
pub struct StackMemo<V> {
    slots: Vec<Option<(ItemStack, V)>>,
}

impl<V: Clone> StackMemo<V> {
    pub const fn new() -> Self {
        Self { slots: Vec::new() }
    }

    /// The answer kept for a stack the same as `stack` that `accept` takes (a check on what else the answer
    /// depended on, such as an item's key in the registry).
    pub fn get(&self, stack: &ItemStack, accept: impl FnOnce(&V) -> bool) -> Option<V> {
        let (kept, value) = self.slots.get(slot_of(stack))?.as_ref()?;
        (same_stack(kept, stack) && accept(value)).then(|| value.clone())
    }

    /// Keeps `value` as the answer for `stack`, in place of what its slot held.
    pub fn put(&mut self, stack: &ItemStack, value: V) {
        if self.slots.is_empty() {
            self.slots.resize_with(SLOTS, || None);
        }
        self.slots[slot_of(stack)] = Some((stack.clone(), value));
    }
}

impl<V: Clone> Default for StackMemo<V> {
    fn default() -> Self {
        Self::new()
    }
}

/// What one strike worked out from the weapon it holds, kept for the length of the
/// strike (a [`StrikeScope`]) and given back only for a stack the same in every field ([`same_stack`]). A strike
/// asks for the combat view of the same held stack from its damage, its smash bonus and its damage type; the view
/// is a function of the stack and of the loaded item models, which cannot change inside one strike.
pub mod strike {
    use super::same_stack;
    use horizon_items::items::ItemStack;
    use std::cell::RefCell;
    use std::marker::PhantomData;

    struct Kept {
        /// A strike is running on this thread.
        active: bool,
        /// The stack asked about, and the answer built for it.
        stack: Option<(ItemStack, ItemStack)>,
    }

    thread_local! {
        static KEPT: RefCell<Kept> = const { RefCell::new(Kept { active: false, stack: None }) };
    }

    /// While it lives, [`kept`] and [`keep`] work on this thread. A scope inside a scope has a table of its own and
    /// gives the outer one back when it ends.
    pub struct StrikeScope(
        Option<(bool, Option<(ItemStack, ItemStack)>)>,
        // The saved state belongs to the thread that entered the scope.
        // `PhantomData<*const ()>` is neither `Send` nor `Sync`, so the guard
        // cannot be moved to (or shared with) another thread and dropped
        // there: that would restore this thread's saved state over that
        // thread's strike and leave this thread marked active, leaking its
        // kept answer into later strikes.
        PhantomData<*const ()>,
    );

    impl StrikeScope {
        pub fn enter() -> Self {
            Self(
                Some(KEPT.with(|kept| {
                    let mut kept = kept.borrow_mut();
                    let before = (kept.active, kept.stack.take());
                    kept.active = true;
                    before
                })),
                PhantomData,
            )
        }
    }

    impl Drop for StrikeScope {
        fn drop(&mut self) {
            if let Some((active, stack)) = self.0.take() {
                // `try_with`: a guard stored in another thread-local can be
                // dropped after `KEPT` itself is destroyed; then there is no
                // state left to restore and panicking would abort the thread.
                let _ = KEPT.try_with(|kept| {
                    let mut kept = kept.borrow_mut();
                    kept.active = active;
                    kept.stack = stack;
                });
            }
        }
    }

    /// The answer kept in this strike for a stack the same as `stack`.
    pub fn kept(stack: &ItemStack) -> Option<ItemStack> {
        KEPT.with(|kept| {
            let kept = kept.borrow();
            if !kept.active {
                return None;
            }
            let (from, answer) = kept.stack.as_ref()?;
            same_stack(from, stack).then(|| answer.clone())
        })
    }

    /// Keeps `answer` as the answer for `stack` for the rest of this strike (nothing outside a strike).
    pub fn keep(stack: &ItemStack, answer: &ItemStack) {
        KEPT.with(|kept| {
            let mut kept = kept.borrow_mut();
            if kept.active {
                kept.stack = Some((stack.clone(), answer.clone()));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::strike::{keep, kept, StrikeScope};
    use super::{same_stack, StackMemo};
    use horizon_items::items::ItemStack;
    use std::sync::Arc;

    fn bundle_holding(enchantments: Vec<(Arc<str>, u32)>) -> ItemStack {
        let mut sword = ItemStack::new("minecraft:diamond_sword", 1);
        sword.data_mut().enchantments = enchantments;
        let mut bundle = ItemStack::new("minecraft:bundle", 1);
        bundle.data_mut().bundle_contents = vec![sword];
        bundle
    }

    #[test]
    fn nested_enchantment_order_is_not_a_memo_hit() {
        let kept = bundle_holding(vec![
            (Arc::from("minecraft:sharpness"), 5),
            (Arc::from("minecraft:unbreaking"), 3),
        ]);
        let reordered = bundle_holding(vec![
            (Arc::from("minecraft:unbreaking"), 3),
            (Arc::from("minecraft:sharpness"), 5),
        ]);
        // `==` and the hash both leave the nested order out, so the two share
        // a slot and only `same_stack` can tell them apart.
        assert_eq!(kept, reordered);
        assert!(!same_stack(&kept, &reordered));
        assert!(same_stack(&kept, &kept.clone()));

        let mut memo = StackMemo::new();
        memo.put(&kept, 7);
        assert_eq!(memo.get(&kept.clone(), |_| true), Some(7));
        assert_eq!(memo.get(&reordered, |_| true), None);
    }

    #[test]
    fn strike_scope_cannot_move_to_another_thread() {
        // Compile-time regression: if `StrikeScope` ever becomes `Send` or
        // `Sync` again, each `check` call is ambiguous and this test stops
        // compiling (the guard could then be dropped on the wrong thread).
        trait AmbiguousIfSend<A> {
            fn check() {}
        }
        impl<T: ?Sized> AmbiguousIfSend<()> for T {}
        struct Invalid;
        impl<T: ?Sized + Send> AmbiguousIfSend<Invalid> for T {}
        <StrikeScope as AmbiguousIfSend<_>>::check();

        trait AmbiguousIfSync<A> {
            fn check() {}
        }
        impl<T: ?Sized> AmbiguousIfSync<()> for T {}
        impl<T: ?Sized + Sync> AmbiguousIfSync<Invalid> for T {}
        <StrikeScope as AmbiguousIfSync<_>>::check();
    }

    #[test]
    fn strike_scope_restores_outer_and_ends_inactive() {
        let sword = ItemStack::new("minecraft:diamond_sword", 1);
        let outer_answer = ItemStack::new("minecraft:diamond_sword", 2);
        let inner_answer = ItemStack::new("minecraft:diamond_sword", 3);

        // Outside a strike nothing is kept or given back.
        keep(&sword, &outer_answer);
        assert_eq!(kept(&sword), None);

        {
            let _outer = StrikeScope::enter();
            keep(&sword, &outer_answer);
            assert_eq!(kept(&sword), Some(outer_answer.clone()));
            {
                let _inner = StrikeScope::enter();
                assert_eq!(kept(&sword), None);
                keep(&sword, &inner_answer);
                assert_eq!(kept(&sword), Some(inner_answer));
            }
            // The inner scope gave the outer table back untouched.
            assert_eq!(kept(&sword), Some(outer_answer));
        }
        assert_eq!(kept(&sword), None);
    }
}

