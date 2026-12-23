//! Living item-use lifecycle bound to player inventory, shared stack identity
//! and synchronized using/offhand bytes. Item effects and level services remain
//! explicit so their callbacks can observe or mutate the same stored state.
//!
//! Wiring status (honest): only the Bedrock arbitration at the bottom
//! ([`bedrock_use_flags`]/[`BedrockActiveUse`]) has a production caller
//! (`player::Player::use_item_meta`, feeding `sync_state`'s pose/flags).
//! The generic Horizon lifecycle above it (`InventoryUse`, `UseServices`,
//! `DurationServices`, `StartServices`, `flags_updated`) has NO caller
//! anywhere in the live tree -- the server keeps its split eating /
//! bow-draw / blocking fields and `item_use_start::bedrock_start_use`
//! as the output owners -- so that surface is `pub(crate)` until an
//! integrator wires a real caller and deletes those duplicates in the
//! same change. It is not live and must not be reported as such.
use {
    crate::{
        item_stack_refs::StackRef,
        item_use_lifecycle::{UseLifecycleWorld, UseState},
        living_use_flags, player_equipment,
        player_equipment::InteractionHand,
        player_inventory::PlayerInventory,
        synced_values::{DataError, DataValue, Observer, SyncedValues},
    },
    horizon_core::equipment_slot::EquipmentSlot,
};
#[allow(dead_code)] // no caller yet: see the module header
pub(crate) type ActiveStack<I, K, V> = UseState<StackRef<I, K, V>>;
#[allow(dead_code)] // no caller yet: see the module header
pub(crate) struct UseView<'a, I, K, V> {
    pub inventory: &'a mut PlayerInventory<I, K, V>,
    pub flags: &'a mut SyncedValues<u8>,
}
impl<I, K, V> UseView<'_, I, K, V> {
    pub fn reborrow(&mut self) -> UseView<'_, I, K, V> {
        UseView {
            inventory: self.inventory,
            flags: self.flags,
        }
    }
}
#[allow(dead_code)] // no caller yet: see the module header
pub(crate) trait UseServices<I, K, V> {
    type Error;
    type Level: Copy;
    fn level(
        &mut self,
        view: UseView<'_, I, K, V>,
        state: &mut ActiveStack<I, K, V>,
    ) -> Result<Self::Level, Self::Error>;
    fn is_client(
        &mut self,
        view: UseView<'_, I, K, V>,
        state: &mut ActiveStack<I, K, V>,
        level: Self::Level,
    ) -> Result<bool, Self::Error>;
    fn remaining_ticks(
        &mut self,
        _view: UseView<'_, I, K, V>,
        state: &mut ActiveStack<I, K, V>,
    ) -> Result<i32, Self::Error> {
        Ok(state.remaining)
    }
    fn item_tick(
        &mut self,
        view: UseView<'_, I, K, V>,
        state: &mut ActiveStack<I, K, V>,
        item: StackRef<I, K, V>,
        level: Self::Level,
        remaining: i32,
    ) -> Result<(), Self::Error>;
    fn use_on_release(
        &mut self,
        view: UseView<'_, I, K, V>,
        state: &mut ActiveStack<I, K, V>,
        item: StackRef<I, K, V>,
    ) -> Result<bool, Self::Error>;
    fn release_item(
        &mut self,
        view: UseView<'_, I, K, V>,
        state: &mut ActiveStack<I, K, V>,
        item: StackRef<I, K, V>,
        level: Self::Level,
        remaining: i32,
    ) -> Result<(), Self::Error>;
    fn finish_item(
        &mut self,
        view: UseView<'_, I, K, V>,
        state: &mut ActiveStack<I, K, V>,
        item: StackRef<I, K, V>,
        level: Self::Level,
    ) -> Result<StackRef<I, K, V>, Self::Error>;
    fn finish_vibration(
        &mut self,
        view: UseView<'_, I, K, V>,
        state: &mut ActiveStack<I, K, V>,
        item: StackRef<I, K, V>,
    ) -> Result<(), Self::Error>;
    fn on_equip(
        &mut self,
        view: UseView<'_, I, K, V>,
        state: &mut ActiveStack<I, K, V>,
        slot: EquipmentSlot,
        old: StackRef<I, K, V>,
        new: StackRef<I, K, V>,
    ) -> Result<(), Self::Error>;
    fn on_synced(
        &mut self,
        view: UseView<'_, I, K, V>,
        state: &mut ActiveStack<I, K, V>,
        id: u8,
    ) -> Result<(), Self::Error>;
}
#[allow(dead_code)] // no caller yet: see the module header
pub(crate) struct InventoryUse<I, K, V, S> {
    pub inventory: PlayerInventory<I, K, V>,
    pub flags: SyncedValues<u8>,
    pub services: S,
    empty: StackRef<I, K, V>,
}
impl<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq, S> InventoryUse<I, K, V, S> {
    pub fn new(
        inventory: PlayerInventory<I, K, V>,
        flags: SyncedValues<u8>,
        services: S,
    ) -> Result<Self, u8> {
        flags.get(living_use_flags::FLAGS_ID)?;
        let empty = inventory.stacks().empty();
        Ok(Self {
            inventory,
            flags,
            services,
            empty,
        })
    }
}
struct FlagObserver<'a, I, K, V, S> {
    inventory: &'a mut PlayerInventory<I, K, V>,
    state: &'a mut ActiveStack<I, K, V>,
    services: &'a mut S,
}
impl<I, K, V, S: UseServices<I, K, V>> Observer<u8> for FlagObserver<'_, I, K, V, S> {
    type Error = S::Error;
    fn updated(&mut self, flags: &mut SyncedValues<u8>, id: u8) -> Result<(), Self::Error> {
        self.services.on_synced(
            UseView {
                inventory: self.inventory,
                flags,
            },
            self.state,
            id,
        )
    }
}
impl<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq, S: UseServices<I, K, V>> UseLifecycleWorld
    for InventoryUse<I, K, V, S>
{
    type Error = S::Error;
    type Item = StackRef<I, K, V>;
    type Hand = InteractionHand;
    type Level = S::Level;
    fn empty_item(&self) -> Self::Item {
        self.empty.clone()
    }
    fn is_empty(&self, item: Self::Item) -> bool {
        item.read().is_empty()
    }
    fn same_item_type(&self, a: Self::Item, b: Self::Item) -> bool {
        // Horizon tick gate is `ItemStack.isSameItem(useItem,
        // handItem)`: an empty stack has no item type to match,
        // so empty-vs-empty is not the same item. `same_item`
        // alone compares the visible item id, which is AIR for
        // both empties, so a using flag over an empty hand with
        // an empty captured stack entered `updateUsingItem`
        // forever (item tick on air, remaining 0 -> -1, using
        // flag never cleared) instead of stopping the use.
        let a = a.read();
        let b = b.read();
        !a.is_empty() && !b.is_empty() && a.same_item(&b)
    }
    fn using_item(&mut self, _: &mut ActiveStack<I, K, V>) -> Result<bool, Self::Error> {
        Ok(living_use_flags::using_item(&self.flags).expect("validated flags"))
    }
    fn used_hand(&mut self, _: &mut ActiveStack<I, K, V>) -> Result<InteractionHand, Self::Error> {
        Ok(living_use_flags::used_hand(&self.flags).expect("validated flags"))
    }
    fn hand_item(
        &mut self,
        _: &mut ActiveStack<I, K, V>,
        hand: InteractionHand,
    ) -> Result<Self::Item, Self::Error> {
        Ok(player_equipment::get_hand(&self.inventory, hand))
    }
    fn set_hand_item(
        &mut self,
        state: &mut ActiveStack<I, K, V>,
        hand: InteractionHand,
        item: Self::Item,
    ) -> Result<(), Self::Error> {
        // Horizon order, as in `player_equipment::set_item_slot`:
        // `onEquipItem` runs while the old stack is still stored
        // (it removes the old stack's modifiers and reads current
        // equipment), and only then is storage written. Writing
        // first made the hook observe the new stack as already
        // equipped, and a hook error left storage mutated despite
        // the failed equip.
        let old = player_equipment::get_hand(&self.inventory, hand);
        self.services.on_equip(
            UseView {
                inventory: &mut self.inventory,
                flags: &mut self.flags,
            },
            state,
            hand.slot(),
            old,
            item.clone(),
        )?;
        player_equipment::set(&mut self.inventory, hand.slot(), item);
        Ok(())
    }
    fn level(&mut self, state: &mut ActiveStack<I, K, V>) -> Result<Self::Level, Self::Error> {
        self.services.level(
            UseView {
                inventory: &mut self.inventory,
                flags: &mut self.flags,
            },
            state,
        )
    }
    fn is_client(
        &mut self,
        state: &mut ActiveStack<I, K, V>,
        level: Self::Level,
    ) -> Result<bool, Self::Error> {
        self.services.is_client(
            UseView {
                inventory: &mut self.inventory,
                flags: &mut self.flags,
            },
            state,
            level,
        )
    }
    fn remaining_ticks(&mut self, state: &mut ActiveStack<I, K, V>) -> Result<i32, Self::Error> {
        self.services.remaining_ticks(
            UseView {
                inventory: &mut self.inventory,
                flags: &mut self.flags,
            },
            state,
        )
    }
    fn item_tick(
        &mut self,
        state: &mut ActiveStack<I, K, V>,
        item: Self::Item,
        level: Self::Level,
        remaining: i32,
    ) -> Result<(), Self::Error> {
        self.services.item_tick(
            UseView {
                inventory: &mut self.inventory,
                flags: &mut self.flags,
            },
            state,
            item,
            level,
            remaining,
        )
    }
    fn use_on_release(
        &mut self,
        state: &mut ActiveStack<I, K, V>,
        item: Self::Item,
    ) -> Result<bool, Self::Error> {
        self.services.use_on_release(
            UseView {
                inventory: &mut self.inventory,
                flags: &mut self.flags,
            },
            state,
            item,
        )
    }
    fn release_item(
        &mut self,
        state: &mut ActiveStack<I, K, V>,
        item: Self::Item,
        level: Self::Level,
        remaining: i32,
    ) -> Result<(), Self::Error> {
        self.services.release_item(
            UseView {
                inventory: &mut self.inventory,
                flags: &mut self.flags,
            },
            state,
            item,
            level,
            remaining,
        )
    }
    fn finish_item(
        &mut self,
        state: &mut ActiveStack<I, K, V>,
        item: Self::Item,
        level: Self::Level,
    ) -> Result<Self::Item, Self::Error> {
        self.services.finish_item(
            UseView {
                inventory: &mut self.inventory,
                flags: &mut self.flags,
            },
            state,
            item,
            level,
        )
    }
    fn set_using_flag(
        &mut self,
        state: &mut ActiveStack<I, K, V>,
        using: bool,
    ) -> Result<(), Self::Error> {
        // Through `set_flag`, so an observer error rolls the
        // using bit back instead of leaving it half-applied.
        self.set_flag(state, living_use_flags::USING_MASK, using)
            .map_err(|error| match error {
                DataError::Observer(e) => e,
                DataError::UnknownId(_) => unreachable!("validated flags"),
            })
    }
    fn finish_vibration(
        &mut self,
        state: &mut ActiveStack<I, K, V>,
        item: Self::Item,
    ) -> Result<(), Self::Error> {
        self.services.finish_vibration(
            UseView {
                inventory: &mut self.inventory,
                flags: &mut self.flags,
            },
            state,
            item,
        )
    }
}

/// Duration dispatch used when client synchronization discovers a newly held
/// active stack. Implementations retain the captured stack across callbacks.
#[allow(dead_code)] // no caller yet: see the module header
pub(crate) trait DurationServices<I, K, V>: UseServices<I, K, V> {
    fn duration(
        &mut self,
        view: UseView<'_, I, K, V>,
        state: &mut ActiveStack<I, K, V>,
        item: StackRef<I, K, V>,
    ) -> Result<i32, Self::Error>;
}
/// LivingEntity's reaction to DATA_LIVING_ENTITY_FLAGS after Entity's observer
/// has run. Other synchronized keys (pose, sleeping position, etc.) are separate.
#[allow(dead_code)] // no caller yet: see the module header
pub(crate) fn flags_updated<
    I: Copy + Eq,
    K: Clone + Eq,
    V: Clone + PartialEq,
    S: DurationServices<I, K, V>,
>(
    services: &mut S,
    mut view: UseView<'_, I, K, V>,
    state: &mut ActiveStack<I, K, V>,
) -> Result<(), S::Error> {
    let level = services.level(view.reborrow(), state)?;
    if !services.is_client(view.reborrow(), state, level)? {
        return Ok(());
    }
    // Read the using bit once: when the first branch test fails,
    // only the `is_empty` read runs before the second test, so
    // re-reading the byte from `SyncedValues` could only return
    // the same value at the cost of a second lookup.
    let using = living_use_flags::using_item(view.flags).expect("validated flags");
    if using && state.item.read().is_empty() {
        let hand = living_use_flags::used_hand(view.flags).expect("validated flags");
        state.item = player_equipment::get_hand(view.inventory, hand);
        if state.item.read().is_empty() {
            // Using bit set over an empty hand captures nothing;
            // a stale countdown must not survive into the next use.
            state.remaining = 0;
        } else {
            let item = state.item.clone();
            let empty = view.inventory.stacks().empty();
            match services.duration(view, state, item) {
                Ok(duration) => state.remaining = duration,
                Err(error) => {
                    // Do not leave a half-captured stack (item set,
                    // remaining stale) for the next flags update to
                    // mistake for a running use.
                    state.item = empty;
                    state.remaining = 0;
                    return Err(error);
                }
            }
        }
    } else if !using && !state.item.read().is_empty() {
        state.item = view.inventory.stacks().empty();
        state.remaining = 0;
    }
    Ok(())
}
impl<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq, S: UseServices<I, K, V>>
    InventoryUse<I, K, V, S>
{
    pub fn assign_flags(
        &mut self,
        state: &mut ActiveStack<I, K, V>,
        values: &[DataValue<u8>],
    ) -> Result<(), DataError<S::Error>> {
        let mut observer = FlagObserver {
            inventory: &mut self.inventory,
            state,
            services: &mut self.services,
        };
        self.flags.assign(values, &mut observer)
    }
    fn set_flag_observed(
        &mut self,
        state: &mut ActiveStack<I, K, V>,
        mask: i32,
        value: bool,
    ) -> Result<(), DataError<S::Error>> {
        let mut observer = FlagObserver {
            inventory: &mut self.inventory,
            state,
            services: &mut self.services,
        };
        living_use_flags::set_flag(&mut self.flags, mask, value, &mut observer)
    }
    pub fn set_flag(
        &mut self,
        state: &mut ActiveStack<I, K, V>,
        mask: i32,
        value: bool,
    ) -> Result<(), DataError<S::Error>> {
        let before = self.flags.get(living_use_flags::FLAGS_ID).ok();
        let defined = (mask
            & (living_use_flags::USING_MASK
                | living_use_flags::OFF_HAND_MASK
                | living_use_flags::SPIN_ATTACK_MASK)) as u8;
        if let Some(before) = before {
            // The byte fetched for rollback already decides the
            // no-op case: when every defined bit in `mask` already
            // holds `value` (including a mask naming no defined
            // bit), the write cannot change the byte, and
            // `living_use_flags::set_flag` would only repeat this
            // lookup to discover that, then return without
            // notifying the observer or marking dirty. Returning
            // here is observably identical and saves that second
            // lookup on the repeated-write path (e.g.
            // `stopUsingItem` clearing an already-clear using
            // bit). A missing flags entry
            // (`before` is `None`) still falls through so the
            // `UnknownId` error is preserved.
            let target = if value { defined } else { 0 };
            if before & defined == target {
                return Ok(());
            }
        }
        let result = self.set_flag_observed(state, mask, value);
        if result.is_err() {
            if let Some(before) = before {
                // `SyncedValues::set` writes the byte before the
                // observer runs and marks it dirty only after the
                // observer succeeds, so an `on_synced` error left
                // the new bits stored but never synced -- e.g. a
                // using bit set with no live use behind it, which
                // the start rollback cannot clear because it only
                // clears a flag whose set reported success. Restore
                // the defined mask bits to their prior (possibly
                // mixed) values in one write, preserving any other
                // bits the observer itself wrote. Reverting per bit
                // through `set_flag_observed` notified the observer
                // of half-reverted bytes (using cleared while the
                // off-hand bit was still set) and, when a revert
                // succeeded, marked the entry dirty even though the
                // failed set never did -- a spurious resend of a
                // byte whose net value never changed. `assign` is
                // the no-dirty write path: it stores and notifies
                // without touching dirty flags, so a pre-existing
                // dirty mark survives and a clean entry stays clean.
                // The observer sees the revert; its error there is
                // ignored because the byte is written before it
                // runs either way.
                if let Ok(now) = self.flags.get(living_use_flags::FLAGS_ID) {
                    let restored = (now & !defined) | (before & defined);
                    if restored != now {
                        let mut observer = FlagObserver {
                            inventory: &mut self.inventory,
                            state,
                            services: &mut self.services,
                        };
                        let _ = self.flags.assign(
                            &[DataValue {
                                id: living_use_flags::FLAGS_ID,
                                value: restored,
                            }],
                            &mut observer,
                        );
                    }
                }
            }
        }
        result
    }
}

/// Services needed by startUsingItem in addition to the stored lifecycle.
#[allow(dead_code)] // no caller yet: see the module header
pub(crate) trait StartServices<I, K, V>: DurationServices<I, K, V> {
    fn synchronize_equipment(
        &mut self,
        view: UseView<'_, I, K, V>,
        state: &mut ActiveStack<I, K, V>,
        level: Self::Level,
        hand: InteractionHand,
        item: StackRef<I, K, V>,
    ) -> Result<(), Self::Error>;
    fn start_vibration(
        &mut self,
        view: UseView<'_, I, K, V>,
        state: &mut ActiveStack<I, K, V>,
        item: StackRef<I, K, V>,
    ) -> Result<(), Self::Error>;
    fn has_kinetic_weapon(&self, item: &StackRef<I, K, V>) -> bool;
    /// The caller owns the actual enemy map. Reset it at this native point.
    fn reset_recent_kinetic_enemies(
        &mut self,
        view: UseView<'_, I, K, V>,
        state: &mut ActiveStack<I, K, V>,
    );
}
impl<I: Copy + Eq, K: Clone + Eq, V: Clone + PartialEq, S: StartServices<I, K, V>>
    crate::item_use_start::StartUseWorld for InventoryUse<I, K, V, S>
{
    fn duration(
        &mut self,
        state: &mut ActiveStack<I, K, V>,
        item: StackRef<I, K, V>,
    ) -> Result<i32, Self::Error> {
        self.services.duration(
            UseView {
                inventory: &mut self.inventory,
                flags: &mut self.flags,
            },
            state,
            item,
        )
    }
    fn synchronize_equipment(
        &mut self,
        state: &mut ActiveStack<I, K, V>,
        level: Self::Level,
        hand: InteractionHand,
        item: StackRef<I, K, V>,
    ) -> Result<(), Self::Error> {
        self.services.synchronize_equipment(
            UseView {
                inventory: &mut self.inventory,
                flags: &mut self.flags,
            },
            state,
            level,
            hand,
            item,
        )
    }
    fn is_off_hand(&self, hand: InteractionHand) -> bool {
        hand == InteractionHand::Off
    }
    fn set_off_hand_flag(
        &mut self,
        state: &mut ActiveStack<I, K, V>,
        off: bool,
    ) -> Result<(), Self::Error> {
        self.set_flag(state, living_use_flags::OFF_HAND_MASK, off)
            .map_err(|error| match error {
                DataError::Observer(e) => e,
                DataError::UnknownId(_) => unreachable!("validated flags"),
            })
    }
    fn start_vibration(
        &mut self,
        state: &mut ActiveStack<I, K, V>,
        item: StackRef<I, K, V>,
    ) -> Result<(), Self::Error> {
        self.services.start_vibration(
            UseView {
                inventory: &mut self.inventory,
                flags: &mut self.flags,
            },
            state,
            item,
        )
    }
    fn has_kinetic_weapon(&self, item: StackRef<I, K, V>) -> bool {
        self.services.has_kinetic_weapon(&item)
    }
    fn reset_recent_kinetic_enemies(&mut self, state: &mut ActiveStack<I, K, V>) {
        self.services.reset_recent_kinetic_enemies(
            UseView {
                inventory: &mut self.inventory,
                flags: &mut self.flags,
            },
            state,
        )
    }
}

/// Bedrock harmonization of the synchronized using/offhand byte above.
///
/// The generic [`InventoryUse`] lifecycle is the Horizon copy: one active
/// use, `startUsingItem` sets flag bit 1 (using) then bit 2 (off hand),
/// `stopUsingItem` clears bit 1. The live Bedrock server does not store a
/// `PlayerInventory<StackRef>` per player; it stores three separate
/// authoritative fields (eating, bow draw, shield blocking + its hand).
/// This section is the single owner that arbitrates those fields back into
/// Horizon's one active use and its flag byte, so direct writes that leave
/// two uses live can never sync two poses at once. Priority matches the
/// former local derivation it replaces: blocking, then bow, then eating.
/// Eating and bow draw are main-hand uses on the Bedrock server; only a
/// raised shield can be the off-hand use. Stopping a use clears only
/// Horizon's using bit (`stopUsingItem` -> `setFlag(1, false)`), so with
/// no active use the recorded shield hand still owns the off-hand bit:
/// the byte is 2, not 0, exactly as `living_use_flags::bedrock_flags`
/// packs `(false, Off)` and `sync_state` already writes on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedrockActiveUse {
    None,
    Eating,
    DrawingBow,
    Blocking,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BedrockUseFlags {
    pub active: BedrockActiveUse,
    pub hand: InteractionHand,
    /// Horizon `DATA_LIVING_ENTITY_FLAGS` byte: bit 1 using, bit 2 off hand.
    /// The bits are independent, as in Horizon: `startUsingItem` writes
    /// both, `stopUsingItem` clears only the using bit, so an idle
    /// off-hand byte (2) is a real state, not a stale one to zero out.
    pub byte: u8,
}
impl BedrockUseFlags {
    pub fn using_item(self) -> bool {
        living_use_flags::bedrock_using_item(self.byte)
    }
    pub fn off_hand(self) -> bool {
        living_use_flags::bedrock_used_hand(self.byte) == InteractionHand::Off
    }
}
pub fn bedrock_use_flags(
    eating: bool,
    drawing_bow: bool,
    blocking: bool,
    blocking_off_hand: bool,
) -> BedrockUseFlags {
    let (active, hand) = if blocking {
        (
            BedrockActiveUse::Blocking,
            if blocking_off_hand {
                InteractionHand::Off
            } else {
                InteractionHand::Main
            },
        )
    } else if drawing_bow {
        (BedrockActiveUse::DrawingBow, InteractionHand::Main)
    } else if eating {
        (BedrockActiveUse::Eating, InteractionHand::Main)
    } else {
        // No active use: `stopUsingItem` cleared only the using
        // bit, so the last recorded shield hand still owns the
        // off-hand bit (byte 2 when it was the off hand).
        (
            BedrockActiveUse::None,
            if blocking_off_hand {
                InteractionHand::Off
            } else {
                InteractionHand::Main
            },
        )
    };
    // One packing owner for the byte, shared with the wire path:
    // using bit from the arbitrated active use, off-hand bit from
    // the arbitrated hand, independent of each other.
    let byte = living_use_flags::bedrock_flags(active != BedrockActiveUse::None, hand);
    BedrockUseFlags { active, hand, byte }
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;
    #[test]
    fn one_active_use_and_flag_byte() {
        // Idle after an off-hand shield use: stopUsingItem
        // cleared only the using bit, so the off-hand bit (and
        // hand) survive -- byte 2, matching living_use_flags'
        // bedrock_flags(false, Off) and the sync_state wire byte.
        let none = bedrock_use_flags(false, false, false, true);
        assert_eq!(none.active, BedrockActiveUse::None);
        assert_eq!(none.hand, InteractionHand::Off);
        assert_eq!(none.byte, 2);
        assert!(!none.using_item() && none.off_hand());
        let idle_main = bedrock_use_flags(false, false, false, false);
        assert_eq!(idle_main.hand, InteractionHand::Main);
        assert_eq!(idle_main.byte, 0);
        assert!(!idle_main.using_item() && !idle_main.off_hand());
        // Eating/bow are main-hand uses even if a stale off-hand
        // shield hand is recorded.
        for flags in [
            bedrock_use_flags(true, false, false, true),
            bedrock_use_flags(false, true, false, true),
        ] {
            assert_eq!(flags.hand, InteractionHand::Main);
            assert_eq!(flags.byte, 1);
            assert!(flags.using_item() && !flags.off_hand());
        }
        // Priority: blocking over bow over eating; only the
        // shield can raise the off-hand bit.
        let bow = bedrock_use_flags(true, true, false, false);
        assert_eq!(bow.active, BedrockActiveUse::DrawingBow);
        let shield = bedrock_use_flags(true, true, true, true);
        assert_eq!(shield.active, BedrockActiveUse::Blocking);
        assert_eq!(shield.hand, InteractionHand::Off);
        assert_eq!(shield.byte, 3);
        assert!(shield.using_item() && shield.off_hand());
        assert_eq!(bedrock_use_flags(false, false, true, false).byte, 1);
    }
    #[test]
    fn arbitration_table_all_sixteen_inputs() {
        use BedrockActiveUse::{Blocking, DrawingBow, Eating, None};
        use InteractionHand::{Main, Off};
        // (eating, bow, blocking, blocking_off_hand) -> (active, hand, byte)
        // exactly as the production caller in player::use_item_meta
        // feeds it: blocking > bow > eating, only a shield is off
        // hand, and idle keeps the recorded shield hand's bit (2).
        let rows = [
            ((false, false, false, false), (None, Main, 0)),
            ((false, false, false, true), (None, Off, 2)),
            ((true, false, false, false), (Eating, Main, 1)),
            ((true, false, false, true), (Eating, Main, 1)),
            ((false, true, false, false), (DrawingBow, Main, 1)),
            ((false, true, false, true), (DrawingBow, Main, 1)),
            ((true, true, false, false), (DrawingBow, Main, 1)),
            ((true, true, false, true), (DrawingBow, Main, 1)),
            ((false, false, true, false), (Blocking, Main, 1)),
            ((false, false, true, true), (Blocking, Off, 3)),
            ((true, false, true, false), (Blocking, Main, 1)),
            ((true, false, true, true), (Blocking, Off, 3)),
            ((false, true, true, false), (Blocking, Main, 1)),
            ((false, true, true, true), (Blocking, Off, 3)),
            ((true, true, true, false), (Blocking, Main, 1)),
            ((true, true, true, true), (Blocking, Off, 3)),
        ];
        for ((eating, bow, blocking, off), (active, hand, byte)) in rows {
            let flags = bedrock_use_flags(eating, bow, blocking, off);
            assert_eq!(
                (flags.active, flags.hand, flags.byte),
                (active, hand, byte),
                "eating={eating} bow={bow} blocking={blocking} off={off}"
            );
        }
    }
    #[test]
    fn byte_packs_through_living_use_flags_owner() {
        // Every input combination packs through the one
        // living_use_flags owner: byte == (using, hand) packed,
        // and the accessors read the same bits back.
        for eating in [false, true] {
            for bow in [false, true] {
                for blocking in [false, true] {
                    for off in [false, true] {
                        let flags = bedrock_use_flags(eating, bow, blocking, off);
                        assert_eq!(
                            flags.byte,
                            living_use_flags::bedrock_flags(
                                flags.active != BedrockActiveUse::None,
                                flags.hand,
                            )
                        );
                        assert_eq!(
                            flags.using_item(),
                            flags.active != BedrockActiveUse::None
                        );
                        assert_eq!(flags.off_hand(), flags.hand == InteractionHand::Off);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod equip_order_tests {
    use super::*;
    use crate::{
        component_patch::Prototype, item_stack_refs::ItemStacks,
        item_use_lifecycle::UseLifecycleWorld, player_inventory::EntityEquipment,
    };

    #[derive(Default)]
    struct EquipProbe {
        fail: bool,
        observed_in_storage: Option<u32>,
        old_seen: Option<u32>,
        new_seen: Option<u32>,
        synced_failures: u32,
        synced_seen: Vec<u8>,
        item_ticks: u32,
        finish_vibrations: u32,
        client: bool,
        duration_calls: u32,
        duration_value: i32,
        duration_fail: bool,
    }
    impl UseServices<u32, u8, i64> for EquipProbe {
        type Error = &'static str;
        type Level = ();
        fn level(
            &mut self,
            _view: UseView<'_, u32, u8, i64>,
            _state: &mut ActiveStack<u32, u8, i64>,
        ) -> Result<(), &'static str> {
            Ok(())
        }
        fn is_client(
            &mut self,
            _view: UseView<'_, u32, u8, i64>,
            _state: &mut ActiveStack<u32, u8, i64>,
            _level: (),
        ) -> Result<bool, &'static str> {
            Ok(self.client)
        }
        fn item_tick(
            &mut self,
            _view: UseView<'_, u32, u8, i64>,
            _state: &mut ActiveStack<u32, u8, i64>,
            _item: StackRef<u32, u8, i64>,
            _level: (),
            _remaining: i32,
        ) -> Result<(), &'static str> {
            self.item_ticks += 1;
            Ok(())
        }
        fn use_on_release(
            &mut self,
            _view: UseView<'_, u32, u8, i64>,
            _state: &mut ActiveStack<u32, u8, i64>,
            _item: StackRef<u32, u8, i64>,
        ) -> Result<bool, &'static str> {
            Ok(false)
        }
        fn release_item(
            &mut self,
            _view: UseView<'_, u32, u8, i64>,
            _state: &mut ActiveStack<u32, u8, i64>,
            _item: StackRef<u32, u8, i64>,
            _level: (),
            _remaining: i32,
        ) -> Result<(), &'static str> {
            Ok(())
        }
        fn finish_item(
            &mut self,
            _view: UseView<'_, u32, u8, i64>,
            _state: &mut ActiveStack<u32, u8, i64>,
            item: StackRef<u32, u8, i64>,
            _level: (),
        ) -> Result<StackRef<u32, u8, i64>, &'static str> {
            Ok(item)
        }
        fn finish_vibration(
            &mut self,
            _view: UseView<'_, u32, u8, i64>,
            _state: &mut ActiveStack<u32, u8, i64>,
            _item: StackRef<u32, u8, i64>,
        ) -> Result<(), &'static str> {
            self.finish_vibrations += 1;
            Ok(())
        }
        fn on_equip(
            &mut self,
            view: UseView<'_, u32, u8, i64>,
            _state: &mut ActiveStack<u32, u8, i64>,
            _slot: EquipmentSlot,
            old: StackRef<u32, u8, i64>,
            new: StackRef<u32, u8, i64>,
        ) -> Result<(), &'static str> {
            self.observed_in_storage = Some(view.inventory.selected_item().read().item());
            self.old_seen = Some(old.read().item());
            self.new_seen = Some(new.read().item());
            if self.fail {
                Err("equip hook failed")
            } else {
                Ok(())
            }
        }
        fn on_synced(
            &mut self,
            view: UseView<'_, u32, u8, i64>,
            _state: &mut ActiveStack<u32, u8, i64>,
            _id: u8,
        ) -> Result<(), &'static str> {
            self.synced_seen
                .push(view.flags.get(living_use_flags::FLAGS_ID).unwrap());
            if self.synced_failures > 0 {
                self.synced_failures -= 1;
                Err("synced hook failed")
            } else {
                Ok(())
            }
        }
    }
    impl DurationServices<u32, u8, i64> for EquipProbe {
        fn duration(
            &mut self,
            _view: UseView<'_, u32, u8, i64>,
            _state: &mut ActiveStack<u32, u8, i64>,
            _item: StackRef<u32, u8, i64>,
        ) -> Result<i32, &'static str> {
            self.duration_calls += 1;
            if self.duration_fail {
                Err("duration failed")
            } else {
                Ok(self.duration_value)
            }
        }
    }

    fn world(
        fail: bool,
    ) -> (
        InventoryUse<u32, u8, i64, EquipProbe>,
        StackRef<u32, u8, i64>,
        StackRef<u32, u8, i64>,
    ) {
        let stacks = ItemStacks::new(0);
        let old = stacks.create(7, 1, Prototype::new([]));
        let new = stacks.create(9, 1, Prototype::new([]));
        let mut inventory =
            PlayerInventory::new(stacks.clone(), EntityEquipment::new(stacks.empty()));
        inventory.set_selected_item(old.clone());
        let flags = SyncedValues::new(&[DataValue {
            id: living_use_flags::FLAGS_ID,
            value: 0,
        }])
        .unwrap();
        let world = InventoryUse::new(
            inventory,
            flags,
            EquipProbe {
                fail,
                ..Default::default()
            },
        )
        .unwrap();
        (world, old, new)
    }

    #[test]
    fn set_hand_item_runs_equip_hook_before_writing_storage() {
        // Horizon `setItemSlot`: onEquipItem observes the old
        // stack still in storage; the new stack is written only
        // after the hook succeeds.
        let (mut world, old, new) = world(false);
        let mut state = UseState {
            item: old.clone(),
            remaining: 0,
            has_recent_kinetic_enemies: false,
        };
        world
            .set_hand_item(&mut state, InteractionHand::Main, new.clone())
            .unwrap();
        assert_eq!(world.services.observed_in_storage, Some(7));
        assert_eq!(world.services.old_seen, Some(7));
        assert_eq!(world.services.new_seen, Some(9));
        assert!(world.inventory.selected_item().same_reference(&new));

        // A failing hook must leave the old stack equipped, not
        // the new one already written into storage.
        let (mut world, old, new) = world(true);
        let mut state = UseState {
            item: old.clone(),
            remaining: 0,
            has_recent_kinetic_enemies: false,
        };
        assert_eq!(
            world.set_hand_item(&mut state, InteractionHand::Main, new),
            Err("equip hook failed")
        );
        assert_eq!(world.services.observed_in_storage, Some(7));
        assert!(world.inventory.selected_item().same_reference(&old));
    }

    #[test]
    fn flag_set_rolls_back_when_synced_hook_fails() {
        // The byte is written before `on_synced` runs and marked
        // dirty only after it succeeds, so a hook error must not
        // leave the new bits stored-but-unsynced: the observer
        // sees the intermediate byte, then the revert.
        let (mut world, old, _new) = world(false);
        let mut state = UseState {
            item: old,
            remaining: 0,
            has_recent_kinetic_enemies: false,
        };
        let byte = |world: &InventoryUse<u32, u8, i64, EquipProbe>| {
            world.flags.get(living_use_flags::FLAGS_ID).unwrap()
        };
        world.services.synced_failures = 1;
        assert_eq!(
            world.set_using_flag(&mut state, true),
            Err("synced hook failed")
        );
        assert_eq!(byte(&world), 0);
        assert_eq!(world.services.synced_seen, [1, 0]);

        // A later successful set still applies normally.
        world.set_using_flag(&mut state, true).unwrap();
        assert_eq!(byte(&world), 1);

        // Multi-bit mask over mixed prior bits (using set, off
        // hand clear): only the bit this call changed reverts,
        // the pre-existing using bit survives the failed set.
        world.services.synced_failures = 1;
        assert!(matches!(
            world.set_flag(
                &mut state,
                living_use_flags::USING_MASK | living_use_flags::OFF_HAND_MASK,
                true,
            ),
            Err(DataError::Observer("synced hook failed"))
        ));
        assert_eq!(byte(&world), 1);
        assert_eq!(world.services.synced_seen, [1, 0, 1, 3, 1]);

        // Clearing through a failing hook likewise keeps the bit.
        world.services.synced_failures = 1;
        assert_eq!(
            world.set_using_flag(&mut state, false),
            Err("synced hook failed")
        );
        assert_eq!(byte(&world), 1);
        assert_eq!(world.services.synced_seen, [1, 0, 1, 3, 1, 0, 1]);
    }

    #[test]
    fn failed_multi_bit_flag_set_rolls_back_atomically_without_dirty() {
        // A failed multi-bit set must revert in one write: the
        // observer never sees a half-reverted byte (per-bit
        // revert showed 7 -> 6 -> 4 -> 0), and the entry stays
        // clean, because the failed set never marked it dirty
        // (per-bit revert through `set` marked it dirty and
        // forced a resend of the unchanged byte).
        let (mut world, old, _new) = world(false);
        let mut state = UseState {
            item: old,
            remaining: 0,
            has_recent_kinetic_enemies: false,
        };
        assert!(!world.flags.is_dirty());
        world.services.synced_failures = 1;
        assert!(matches!(
            world.set_flag(
                &mut state,
                living_use_flags::USING_MASK
                    | living_use_flags::OFF_HAND_MASK
                    | living_use_flags::SPIN_ATTACK_MASK,
                true,
            ),
            Err(DataError::Observer("synced hook failed"))
        ));
        assert_eq!(world.flags.get(living_use_flags::FLAGS_ID).unwrap(), 0);
        assert_eq!(world.services.synced_seen, [7, 0]);
        assert!(!world.flags.is_dirty());
        assert_eq!(world.flags.item_dirty(living_use_flags::FLAGS_ID), Ok(false));
        assert!(world.flags.take_dirty().is_none());

        // A pre-existing dirty mark is not the rollback's to
        // clear: a successful set dirties the entry, then a
        // failed clear restores the bit and keeps it dirty.
        world
            .set_flag(&mut state, living_use_flags::USING_MASK, true)
            .unwrap();
        assert!(world.flags.is_dirty());
        world.services.synced_failures = 1;
        assert!(matches!(
            world.set_flag(&mut state, living_use_flags::USING_MASK, false),
            Err(DataError::Observer("synced hook failed"))
        ));
        assert_eq!(world.flags.get(living_use_flags::FLAGS_ID).unwrap(), 1);
        assert_eq!(world.services.synced_seen, [7, 0, 1, 0, 1]);
        assert!(world.flags.is_dirty());
    }

    #[test]
    fn repeated_flag_set_is_a_silent_noop() {
        // A write whose defined bits already hold the requested
        // value (or whose mask names no defined bit) must not
        // notify `on_synced` or mark the entry dirty, exactly as
        // the equal-value `SyncedValues::set` it short-circuits:
        // repeated `stopUsingItem`-style clears stay silent.
        let (mut world, old, _new) = world(false);
        let mut state = UseState {
            item: old,
            remaining: 0,
            has_recent_kinetic_enemies: false,
        };
        let byte = |world: &InventoryUse<u32, u8, i64, EquipProbe>| {
            world.flags.get(living_use_flags::FLAGS_ID).unwrap()
        };
        world.set_using_flag(&mut state, true).unwrap();
        assert_eq!(byte(&world), 1);
        assert_eq!(world.services.synced_seen, [1]);
        assert!(world.flags.take_dirty().is_some());

        // Same value again, an undefined-bit mask, and clearing
        // an already-clear defined bit: all silent no-ops.
        world.set_using_flag(&mut state, true).unwrap();
        world.set_flag(&mut state, 0, true).unwrap();
        world.set_flag(&mut state, 0x40, true).unwrap();
        world.set_flag(&mut state, 0x40, false).unwrap();
        world
            .set_flag(&mut state, living_use_flags::SPIN_ATTACK_MASK, false)
            .unwrap();
        assert_eq!(byte(&world), 1);
        assert_eq!(world.services.synced_seen, [1]);
        assert!(!world.flags.is_dirty());
        assert!(world.flags.take_dirty().is_none());

        // A multi-bit write that does change a bit still applies
        // and notifies once; repeating it is silent again.
        world
            .set_flag(
                &mut state,
                living_use_flags::USING_MASK | living_use_flags::OFF_HAND_MASK,
                true,
            )
            .unwrap();
        assert_eq!(byte(&world), 3);
        assert_eq!(world.services.synced_seen, [1, 3]);
        assert!(world.flags.take_dirty().is_some());
        world
            .set_flag(
                &mut state,
                living_use_flags::USING_MASK | living_use_flags::OFF_HAND_MASK,
                true,
            )
            .unwrap();
        assert_eq!(byte(&world), 3);
        assert_eq!(world.services.synced_seen, [1, 3]);
        assert!(!world.flags.is_dirty());
    }

    #[test]
    fn empty_stacks_are_not_the_same_item_and_tick_stops_the_use() {
        // Horizon `isSameItem` gate in the use tick: two empty
        // stacks share the visible AIR id but no item type, so
        // they must not match. Matching them ticked an empty
        // use forever (remaining 0 -> -1, using flag stuck).
        let (mut world, old, new) = world(false);
        let empty = world.empty_item();
        assert!(!world.same_item_type(empty.clone(), empty.clone()));
        assert!(!world.same_item_type(empty.clone(), old.clone()));
        assert!(!world.same_item_type(old.clone(), empty.clone()));
        assert!(world.same_item_type(old.clone(), old.clone()));
        assert!(!world.same_item_type(old, new));

        // Using flag set over an empty hand with an empty
        // captured stack: the lifecycle tick stops the use
        // (flag cleared, finish vibration once) and never
        // item-ticks air.
        world.inventory.set_selected_item(empty.clone());
        let mut state = UseState {
            item: empty,
            remaining: 0,
            has_recent_kinetic_enemies: false,
        };
        world.set_using_flag(&mut state, true).unwrap();
        crate::item_use_lifecycle::tick(&mut world, &mut state).unwrap();
        assert_eq!(world.services.item_ticks, 0);
        assert_eq!(world.services.finish_vibrations, 1);
        assert_eq!(state.remaining, 0);
        assert!(state.item.read().is_empty());
        assert_eq!(
            world.flags.get(living_use_flags::FLAGS_ID).unwrap(),
            0
        );
    }

    #[test]
    fn flags_updated_captures_clears_and_rolls_back() {
        // Client sync discovering a newly held active stack:
        // using bit set over a non-empty hand captures that stack
        // and seeds the countdown from `duration` exactly once.
        let (mut world, old, _new) = world(false);
        world.services.client = true;
        world.services.duration_value = 32;
        let mut state = UseState {
            item: world.empty_item(),
            remaining: 99,
            has_recent_kinetic_enemies: false,
        };
        world.set_using_flag(&mut state, true).unwrap();
        flags_updated(
            &mut world.services,
            UseView {
                inventory: &mut world.inventory,
                flags: &mut world.flags,
            },
            &mut state,
        )
        .unwrap();
        assert!(state.item.same_reference(&old));
        assert_eq!(state.remaining, 32);
        assert_eq!(world.services.duration_calls, 1);

        // Using bit clear with a captured stack drops it and the
        // countdown, without asking for a duration again.
        world.set_using_flag(&mut state, false).unwrap();
        flags_updated(
            &mut world.services,
            UseView {
                inventory: &mut world.inventory,
                flags: &mut world.flags,
            },
            &mut state,
        )
        .unwrap();
        assert!(state.item.read().is_empty());
        assert_eq!(state.remaining, 0);
        assert_eq!(world.services.duration_calls, 1);

        // A duration error must not leave a half-captured stack:
        // item and countdown both reset, error propagated.
        world.set_using_flag(&mut state, true).unwrap();
        world.services.duration_fail = true;
        state.remaining = 55;
        assert_eq!(
            flags_updated(
                &mut world.services,
                UseView {
                    inventory: &mut world.inventory,
                    flags: &mut world.flags,
                },
                &mut state,
            ),
            Err("duration failed")
        );
        assert!(state.item.read().is_empty());
        assert_eq!(state.remaining, 0);
        world.services.duration_fail = false;

        // Using bit set over an empty hand captures nothing and
        // clears any stale countdown, still without a duration.
        let empty = world.empty_item();
        world.inventory.set_selected_item(empty);
        state.remaining = 55;
        flags_updated(
            &mut world.services,
            UseView {
                inventory: &mut world.inventory,
                flags: &mut world.flags,
            },
            &mut state,
        )
        .unwrap();
        assert!(state.item.read().is_empty());
        assert_eq!(state.remaining, 0);
        assert_eq!(world.services.duration_calls, 2);

        // Non-client levels never capture, whatever the byte says.
        world.services.client = false;
        state.remaining = 55;
        flags_updated(
            &mut world.services,
            UseView {
                inventory: &mut world.inventory,
                flags: &mut world.flags,
            },
            &mut state,
        )
        .unwrap();
        assert_eq!(state.remaining, 55);
        assert_eq!(world.services.duration_calls, 2);
    }
}
