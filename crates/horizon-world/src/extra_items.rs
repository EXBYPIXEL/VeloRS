//! Server-player delivery of extra items created by consuming an item.
//!
//! Live surface: [`plain_delivery`]/[`PlainDelivery`], called by the
//! server's `give_or_drop` (add first, predicted-drop the leftover as a
//! split of the original stack). The generic Horizon copy below
//! ([`ExtraItemHooks`]/`deliver`) has no production caller and no hook
//! implementation in the live tree; it is crate-private reference for
//! the integrator, not a wired path, and must not be cited as live.
use crate::{
    inventory_pickup::{self, PickupError, PickupHooks},
    item_stack_refs::StackRef,
    player_inventory::PlayerInventory,
};
#[allow(dead_code)] // caller-less Horizon copy; see module docs
pub(crate) trait ExtraItemHooks<I, K, V>: PickupHooks<I, K, V> {
    /// Native drop uses throwRandomly=false and Prediction::PREDICTED.
    fn drop_predicted(
        &mut self,
        inventory: &mut PlayerInventory<I, K, V>,
        stack: StackRef<I, K, V>,
    ) -> Result<(), Self::Error>;
}
#[allow(dead_code)] // caller-less Horizon copy; see module docs
pub(crate) fn deliver<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq, H: ExtraItemHooks<I, K, V>>(
    inventory: &mut PlayerInventory<I, K, V>,
    stack: StackRef<I, K, V>,
    hooks: &mut H,
) -> Result<(), PickupError<H::Error>> {
    // A non-empty stack that is itself a cell of this inventory is
    // already stored, not an extra item awaiting delivery, and
    // `add` must not act on it: the post-add check below only stops
    // the drop, but by then `add` would already have acted on the
    // aliased object -- a full held stack copied into the first
    // free slot and its own cell cleared (the item silently moves,
    // e.g. out of the selected hotbar slot), a damaged held stack
    // with nowhere to land cleared outright by the
    // infinite-materials path, a MainHand-only alias duplicated
    // into a free slot while the MainHand entry kept the original.
    // Vanilla extra items are freshly created stacks, so this
    // aliasing is a caller bug; the guards keep it a no-op instead
    // of a move, a duplication, or a deletion.
    //
    // That protection is `add`'s own `lives_in_inventory` guard,
    // which returns untouched -- before any hook callback -- for a
    // stack in storage, in a mapped equipment slot (indices
    // 36..=42), or in any populated equipment entry. Rescanning
    // all 36 storage cells plus all eight equipment slots here
    // before calling it duplicated that scan on every delivery.
    // The one stored stack `add` cannot see is a live stack that
    // is the equipment's empty sentinel while every mapped slot is
    // populated: its index scan then never answers with the
    // sentinel and `entries()` lists only populated slots. But
    // `get(MainHand)` answers with the sentinel exactly when
    // MainHand is unset, and when MainHand is populated the
    // sentinel was visible to the old full scan only through an
    // unset mapped slot, which `add`'s scan does answer. So the
    // single MainHand check below plus `add`'s guard returns
    // untouched for exactly the stacks the old full pre-scan did
    // (storage, plus `get` over `EquipmentSlot::ALL`, whose seven
    // non-MainHand slots are precisely the mapped indices), at one
    // equipment `get` instead of 36 compares and eight.
    //
    // The post-add `stored` scan stays: `items()` lends the 36
    // storage cells directly (36 pointer compares, no clone) and
    // walking `EquipmentSlot::ALL` through `get` covers MainHand
    // plus the seven mapped slots exactly once with no allocation,
    // where `equipment().entries()` would build a fresh `Vec`
    // cloning every populated equipment stack. It is queried only
    // for a non-empty remainder, so an unset slot's empty sentinel
    // can match only if it was itself grown into a live stack --
    // in which case `equipment().get(slot)` readers already see
    // that stack in the slot.
    let stored = |inventory: &PlayerInventory<I, K, V>| {
        inventory
            .items()
            .iter()
            .any(|cell| cell.same_reference(&stack))
            || horizon_core::equipment_slot::EquipmentSlot::ALL
                .into_iter()
                .any(|slot| inventory.equipment().get(slot).same_reference(&stack))
    };
    if !stack.read().is_empty()
        && inventory
            .equipment()
            .get(horizon_core::equipment_slot::EquipmentSlot::MainHand)
            .same_reference(&stack)
    {
        return Ok(());
    }
    inventory_pickup::add(inventory, -1, &stack, hooks)?;
    // Decide on the remainder actually left in the stack, not on
    // Horizon's any-added boolean: a partial add (some pieces stored,
    // the rest fitting nowhere) reports "added", so keying the drop
    // off that boolean silently loses the leftover when the caller
    // discards the extra-items list. The same remainder check also
    // keeps an already-empty stack (add reports "nothing added")
    // from being dropped as a predicted empty entity. Count-1 use
    // remainders are unaffected: stored whole or dropped whole.
    //
    // A non-empty remainder that is itself a cell of this inventory
    // is already stored, not a leftover: dropping it here would
    // duplicate the pieces -- once in their slot and once as the
    // predicted drop entity. A stack stored on entry already
    // returned untouched above or via `add`'s guard, and `add`
    // itself never installs the source reference (it grows a
    // resolved copy, or
    // copies-and-clears a damaged stack); only a hook callback
    // mutating slots during the add can put it there, so the check
    // is repeated on the remainder actually left.
    if !stack.read().is_empty() && !stored(inventory) {
        hooks
            .drop_predicted(inventory, stack)
            .map_err(PickupError::Callback)?;
    }
    Ok(())
}

/// Bedrock-harmonized delivery decision for the live server path.
///
/// Horizon (`ServerPlayer.handleExtraItemsCreatedOnUse`, copied above as
/// [`deliver`]): `inventory.add(-1, stack)` first, and only when nothing was
/// added, `drop(stack, throwRandomly=false)` with predicted placement. A
/// use-remainder stack has count 1, so "nothing added" and "leftover == 1"
/// are the same event; [`deliver`] keys its drop off the leftover itself
/// so a partial multi-count add cannot lose the remainder.
///
/// The Bedrock inventory reports the add result as a leftover count instead
/// of Horizon's any-added boolean, and the same delivery path also carries
/// multi-count stacks (craft output, grid return, bundle removal) whose
/// partial leftover Bedrock drops at the player rather than discarding.
/// This owns that decision on the `give_or_drop` path only: leftover
/// `<= 0` means the stack was fully stored; a positive leftover is dropped predicted, in
/// exactly the leftover amount. For count-1 use remainders (bowl, glass
/// bottle, bucket) the outcome is identical to [`deliver`].
///
/// The caller must drop a split of the original stack, not reconstruct a
/// plain name/meta stack: Horizon's `drop(stack, ...)` carries that same
/// stack, so Bedrock NBT, bundle contents, block form and the stack id
/// behind damage/enchantment/stew-effect side-data must survive a full
/// inventory. The original count also bounds the drop, so an over-reported
/// leftover can never duplicate pieces that were already stored.
///
/// Not yet the only leftover decision in the server: plugin give, the
/// `/give` effect, crafting remainders, villager trade output and the
/// command-layer give simulation still check `leftover > 0` locally
/// (integrator-owned callers; deleting those duplicates is outside
/// this file). Until they route here, do not claim one owner overall.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlainDelivery {
    /// Fully added to the player inventory; nothing drops.
    Stored,
    /// Drop this many items at the player, predicted (not thrown randomly).
    DropPredicted(i32),
}

// `const` + `#[inline]`: this is the live surface, called from the
// server crate's `give_or_drop` across the crate boundary, where a
// plain `pub fn` is not inlined without LTO -- every delivery paid a
// real call for one clamp and one compare. Both attributes are
// semantics-preserving, and const-evaluability is pinned by
// `plain_delivery_is_const_evaluable` below so a future edit cannot
// silently reintroduce a non-const, non-inlinable body.
//
// The body is the clamp `leftover_after_add.clamp(0,
// original_count.max(0))` decided directly instead of materializing
// the clamped value first: a drop happens exactly when both counts
// are positive, and its amount is the smaller of the two. That is
// the same decision for every input pair (including the extremes
// pinned below), with one fewer comparison chain -- the old form
// computed the cap, clamped into it, then compared the result
// against zero; isolated `rustc -O` codegen for the two bodies is
// branchless here where the clamp form kept a sign branch.
#[inline]
pub const fn plain_delivery(original_count: i32, leftover_after_add: i32) -> PlainDelivery {
    if leftover_after_add <= 0 || original_count <= 0 {
        PlainDelivery::Stored
    } else if leftover_after_add < original_count {
        PlainDelivery::DropPredicted(leftover_after_add)
    } else {
        PlainDelivery::DropPredicted(original_count)
    }
}

#[cfg(test)]
mod tests {
    use super::{deliver, plain_delivery, ExtraItemHooks, PlainDelivery};
    use crate::{
        component_patch::Prototype,
        inventory_pickup::PickupHooks,
        item_stack_refs::{ItemStacks, StackRef},
        player_inventory::{EntityEquipment, InventoryRules, PlayerInventory},
    };

    struct Hooks {
        dropped: Vec<i32>,
        damaged: bool,
        infinite: bool,
    }
    impl Hooks {
        fn new() -> Self {
            Self {
                dropped: Vec::new(),
                damaged: false,
                infinite: false,
            }
        }
    }
    impl InventoryRules<u32, u8, i64> for Hooks {
        fn is_enchanted(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
            false
        }
        fn is_damaged(&self, _stack: &StackRef<u32, u8, i64>) -> bool {
            self.damaged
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
            Ok(self.infinite)
        }
    }
    impl ExtraItemHooks<u32, u8, i64> for Hooks {
        fn drop_predicted(
            &mut self,
            _inventory: &mut PlayerInventory<u32, u8, i64>,
            stack: StackRef<u32, u8, i64>,
        ) -> Result<(), Self::Error> {
            self.dropped.push(stack.read().count());
            Ok(())
        }
    }

    #[test]
    fn deliver_drops_partial_leftover_and_never_an_empty_stack() {
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        // Only slot 0 is free: 64 of the incoming 100 land there and
        // the other 36 fit nowhere. `add` still reports "added", so
        // the old any-added check dropped nothing and lost the 36.
        for slot in 1..36 {
            inv.set(slot, stacks.create(2, 64, Prototype::new([])))
                .expect("valid slot");
        }
        let mut hooks = Hooks::new();
        let incoming = stacks.create(1, 100, Prototype::new([]));
        deliver(&mut inv, incoming, &mut hooks).expect("deliver");
        assert_eq!(inv.get(0).expect("slot 0").read().count(), 64);
        assert_eq!(hooks.dropped, vec![36]);

        // An empty stack adds nothing, but must not be dropped as a
        // predicted empty entity either.
        deliver(&mut inv, stacks.empty(), &mut hooks).expect("deliver empty");
        assert_eq!(hooks.dropped, vec![36]);
    }

    #[test]
    fn deliver_never_drops_a_stack_already_in_the_inventory() {
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        // Slot 0 holds the very stack handed to `deliver`; every
        // other slot is full of a different item, so `add` can make
        // no progress on the aliased stack. It is already stored:
        // dropping the "remainder" would duplicate its 10 pieces as
        // a drop entity while they remain in slot 0.
        inv.set(0, stacks.create(1, 10, Prototype::new([])))
            .expect("valid slot");
        for slot in 1..36 {
            inv.set(slot, stacks.create(2, 64, Prototype::new([])))
                .expect("valid slot");
        }
        let mut hooks = Hooks::new();
        let aliased = inv.get(0).expect("slot 0");
        deliver(&mut inv, aliased, &mut hooks).expect("deliver aliased");
        assert_eq!(hooks.dropped, Vec::<i32>::new());
        assert_eq!(inv.get(0).expect("slot 0").read().count(), 10);
    }

    #[test]
    fn deliver_never_moves_or_clears_a_stack_already_in_the_inventory() {
        // The post-add drop check alone was too late: `add` itself
        // acted on the aliased object. A full held stack (slot 0,
        // the selection) with slot 1 free was copied into slot 1
        // and its own cell cleared -- the item silently moved out
        // of the hand. Already stored means untouched, wherever it
        // sits.
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        inv.set(0, stacks.create(1, 64, Prototype::new([])))
            .expect("valid slot");
        for slot in 2..36 {
            inv.set(slot, stacks.create(2, 64, Prototype::new([])))
                .expect("valid slot");
        }
        let mut hooks = Hooks::new();
        let aliased = inv.get(0).expect("slot 0");
        deliver(&mut inv, aliased, &mut hooks).expect("deliver aliased full");
        assert_eq!(hooks.dropped, Vec::<i32>::new());
        assert_eq!(inv.get(0).expect("slot 0").read().count(), 64);
        assert!(inv.get(1).expect("slot 1").read().is_empty());

        // A damaged held stack with no free slot under infinite
        // materials was cleared outright by `add`'s
        // infinite-materials path -- the held item deleted, not
        // delivered. It must survive untouched and undropped.
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        inv.set(0, stacks.create(1, 1, Prototype::new([])))
            .expect("valid slot");
        for slot in 1..36 {
            inv.set(slot, stacks.create(2, 64, Prototype::new([])))
                .expect("valid slot");
        }
        let mut hooks = Hooks {
            damaged: true,
            infinite: true,
            ..Hooks::new()
        };
        let aliased = inv.get(0).expect("slot 0");
        deliver(&mut inv, aliased, &mut hooks).expect("deliver aliased damaged");
        assert_eq!(hooks.dropped, Vec::<i32>::new());
        assert_eq!(inv.get(0).expect("slot 0").read().count(), 1);
    }

    #[test]
    fn deliver_never_duplicates_a_main_hand_equipment_alias() {
        // The stack lives only in the equipment map's MainHand
        // entry, which the 0..=42 inventory scan cannot address
        // (MainHand has no inventory index). It is already stored:
        // delivering it copied all 64 into free slot 0 while the
        // MainHand entry kept the original -- one stack, two
        // owners. It must stay untouched and undropped.
        use horizon_core::equipment_slot::EquipmentSlot;
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        let held = stacks.create(1, 64, Prototype::new([]));
        inv.equipment().set(EquipmentSlot::MainHand, held.clone());
        for slot in 1..36 {
            inv.set(slot, stacks.create(2, 64, Prototype::new([])))
                .expect("valid slot");
        }
        let mut hooks = Hooks::new();
        deliver(&mut inv, held, &mut hooks).expect("deliver main-hand alias");
        assert_eq!(hooks.dropped, Vec::<i32>::new());
        assert!(inv.get(0).expect("slot 0").read().is_empty());
        assert_eq!(
            inv.equipment().get(EquipmentSlot::MainHand).read().count(),
            64
        );
    }

    #[test]
    fn deliver_never_duplicates_a_mapped_equipment_alias() {
        // Regression for the allocation-free `stored` scan: a stack
        // living only in a mapped equipment slot (Head, inventory
        // index 39) was previously found by the 0..=42 index scan;
        // the direct `items()` + `EquipmentSlot::ALL` scan must
        // still find it. Already stored means untouched and
        // undropped, even with a free storage slot to copy into.
        use horizon_core::equipment_slot::EquipmentSlot;
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        let worn = stacks.create(1, 64, Prototype::new([]));
        inv.equipment().set(EquipmentSlot::Head, worn.clone());
        for slot in 1..36 {
            inv.set(slot, stacks.create(2, 64, Prototype::new([])))
                .expect("valid slot");
        }
        let mut hooks = Hooks::new();
        deliver(&mut inv, worn, &mut hooks).expect("deliver head alias");
        assert_eq!(hooks.dropped, Vec::<i32>::new());
        assert!(inv.get(0).expect("slot 0").read().is_empty());
        assert_eq!(inv.equipment().get(EquipmentSlot::Head).read().count(), 64);

        // The converse: unset equipment slots answer `get` with
        // the empty sentinel and must not make a genuinely
        // external stack read as stored. With storage full it is
        // dropped predicted, exactly as before the scan change.
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(stacks.empty()),
        );
        for slot in 0..36 {
            inv.set(slot, stacks.create(2, 64, Prototype::new([])))
                .expect("valid slot");
        }
        let mut hooks = Hooks::new();
        let external = stacks.create(1, 5, Prototype::new([]));
        deliver(&mut inv, external, &mut hooks).expect("deliver external");
        assert_eq!(hooks.dropped, vec![5]);
    }

    #[test]
    fn deliver_never_duplicates_a_live_equipment_sentinel() {
        // The one stored stack `add`'s own alias guard cannot see:
        // the equipment's empty sentinel is itself a live stack and
        // every mapped equipment slot is populated, so `add`'s
        // index scan never answers with the sentinel and
        // `entries()` lists only the populated slots. MainHand is
        // unset, so `get(MainHand)` answers with the sentinel --
        // the single pre-add check in `deliver` must keep it
        // untouched instead of letting `add` copy it into free
        // slot 0 and drain the original.
        use horizon_core::equipment_slot::EquipmentSlot;
        let stacks = ItemStacks::<u32, u8, i64>::new(0);
        let sentinel = stacks.create(1, 64, Prototype::new([]));
        let mut inv = PlayerInventory::new(
            stacks.clone(),
            EntityEquipment::new(sentinel.clone()),
        );
        for slot in [
            EquipmentSlot::OffHand,
            EquipmentSlot::Feet,
            EquipmentSlot::Legs,
            EquipmentSlot::Chest,
            EquipmentSlot::Head,
            EquipmentSlot::Body,
            EquipmentSlot::Saddle,
        ] {
            inv.equipment()
                .set(slot, stacks.create(2, 64, Prototype::new([])));
        }
        let mut hooks = Hooks::new();
        deliver(&mut inv, sentinel.clone(), &mut hooks).expect("deliver sentinel");
        assert_eq!(hooks.dropped, Vec::<i32>::new());
        assert!(inv.get(0).expect("slot 0").read().is_empty());
        assert_eq!(sentinel.read().count(), 64);
    }

    #[test]
    fn fully_added_remainder_is_stored() {
        assert_eq!(plain_delivery(1, 0), PlainDelivery::Stored);
    }

    #[test]
    fn full_inventory_remainder_drops_predicted() {
        // Count-1 use remainder with nowhere to land: Horizon drops it.
        assert_eq!(plain_delivery(1, 1), PlainDelivery::DropPredicted(1));
    }

    #[test]
    fn partial_leftover_drops_exactly_the_leftover() {
        assert_eq!(plain_delivery(64, 37), PlainDelivery::DropPredicted(37));
    }

    #[test]
    fn over_reported_leftover_cannot_duplicate_stored_pieces() {
        // The drop is bounded by the stack that entered delivery; a
        // leftover larger than it would recreate already-stored pieces.
        assert_eq!(plain_delivery(3, 64), PlainDelivery::DropPredicted(3));
        assert_eq!(plain_delivery(0, 1), PlainDelivery::Stored);
        assert_eq!(plain_delivery(-2, 1), PlainDelivery::Stored);
    }

    #[test]
    fn negative_leftover_never_drops() {
        assert_eq!(plain_delivery(1, -1), PlainDelivery::Stored);
    }

    #[test]
    fn extreme_counts_stay_bounded() {
        // give_or_drop feeds raw stack.count / add leftover; neither
        // extreme may overflow the clamp or invent a drop.
        assert_eq!(
            plain_delivery(i32::MAX, i32::MAX),
            PlainDelivery::DropPredicted(i32::MAX)
        );
        assert_eq!(
            plain_delivery(i32::MAX, 1),
            PlainDelivery::DropPredicted(1)
        );
        assert_eq!(plain_delivery(i32::MIN, i32::MAX), PlainDelivery::Stored);
        assert_eq!(plain_delivery(1, i32::MIN), PlainDelivery::Stored);
    }

    #[test]
    fn plain_delivery_equal_counts_drop_the_whole_stack() {
        // Regression for deciding the clamp directly: the equality
        // seam (leftover == original, nothing stored) must drop the
        // whole stack, one past it must still cap at the original,
        // and one below it must drop exactly the leftover -- at
        // ordinary sizes and at the top of the range, where the
        // one-past case cannot be expressed and equality is the cap.
        for count in [1, 2, 16, 64, 100] {
            assert_eq!(
                plain_delivery(count, count),
                PlainDelivery::DropPredicted(count)
            );
            assert_eq!(
                plain_delivery(count, count + 1),
                PlainDelivery::DropPredicted(count)
            );
            if count > 1 {
                assert_eq!(
                    plain_delivery(count, count - 1),
                    PlainDelivery::DropPredicted(count - 1)
                );
            }
        }
        assert_eq!(
            plain_delivery(i32::MAX, i32::MAX),
            PlainDelivery::DropPredicted(i32::MAX)
        );
        assert_eq!(
            plain_delivery(i32::MAX, i32::MAX - 1),
            PlainDelivery::DropPredicted(i32::MAX - 1)
        );
    }

    #[test]
    fn plain_delivery_is_const_evaluable() {
        // Compile-time pin for the `const fn` above: if the body
        // stops being const-compatible this stops compiling, and
        // the values pin the decision at the boundaries.
        const PARTIAL: PlainDelivery = plain_delivery(64, 37);
        const FULL: PlainDelivery = plain_delivery(1, 1);
        const STORED: PlainDelivery = plain_delivery(1, 0);
        const OVER_REPORTED: PlainDelivery = plain_delivery(3, 64);
        assert_eq!(PARTIAL, PlainDelivery::DropPredicted(37));
        assert_eq!(FULL, PlainDelivery::DropPredicted(1));
        assert_eq!(STORED, PlainDelivery::Stored);
        assert_eq!(OVER_REPORTED, PlainDelivery::DropPredicted(3));
    }

    #[test]
    fn plain_delivery_bounds_hold_at_every_extreme_pair() {
        // Cross-product of the extremes the range test below cannot
        // reach (non-positive originals, i32::MIN/MAX on both
        // sides): a drop is always positive, never exceeds the
        // original stack or the reported leftover, and is exact
        // against one of them; anything else is Stored.
        for original in [i32::MIN, -1, 0, 1, 2, 16, 64, 100, i32::MAX] {
            for leftover in [i32::MIN, -5, -1, 0, 1, 37, 64, 130, i32::MAX] {
                match plain_delivery(original, leftover) {
                    PlainDelivery::Stored => {
                        assert!(leftover <= 0 || original <= 0, "{original} {leftover}");
                    }
                    PlainDelivery::DropPredicted(n) => {
                        assert!(n > 0, "{original} {leftover} {n}");
                        assert!(n <= original && n <= leftover, "{original} {leftover} {n}");
                        assert!(n == original || n == leftover, "{original} {leftover} {n}");
                    }
                }
            }
        }
    }

    #[test]
    fn drop_never_exceeds_original_and_stored_iff_no_leftover() {
        for original in [1, 2, 16, 64, 100] {
            for leftover in -5..=130 {
                match plain_delivery(original, leftover) {
                    PlainDelivery::Stored => assert!(leftover <= 0),
                    PlainDelivery::DropPredicted(n) => {
                        assert!(leftover > 0);
                        assert_eq!(n, leftover.min(original));
                    }
                }
            }
        }
    }
}
