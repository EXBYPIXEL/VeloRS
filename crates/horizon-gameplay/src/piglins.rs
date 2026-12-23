//! The game side of piglins (`PiglinAi`): spotting and picking up gold,
//! bartering when the admiring is over, and the hand-over of currency.
//!
//! Bedrock status: the pickup / admire / barter body and the
//! hand-over are live through the `PiglinLevel` bridge in
//! `src/entities.rs` (`piglin_pickups`, `finish_admiring`, and
//! `give_piglin` from `interact_mob` on a one-mob bridge level;
//! Bedrock admire is 160t, applied in this file by
//! `start_admiring` / `admire_seen_item`, not Horizon's Java
//! 119t, and `start_admiring` clears a stale `hit_stop` so a new
//! episode never inherits the previous episode's barred barter;
//! seen-admiring starts only for a loved item within 3 blocks,
//! `StartAdmiringItemIfSeen`'s `distanceToSqr < 9.0`, not anywhere
//! in the 32-block sensor range, and that loved tag is asked
//! only inside those 3 blocks, not for every farther sensed
//! drop; an episode whose
//! `finish_admiring` is still pending (hit-stopped, or expired
//! with the loved stack still in the off hand) bars a new
//! hand-over and a loved ground pickup, so the currency is
//! consumed/bartered by that finish instead of being dropped
//! whole by the next `start_admiring`; `ADMIRING_DISABLED`
//! bars every pickup for its whole window, not only while the
//! piglin still has a target, matching the unconditional
//! hand-over and seen-admire gates; equipping a multi-count admired stack
//! keeps the remainder in the inventory, Horizon's
//! `putInInventory(equipItemIfPossible(..))`, instead of
//! losing it to the count-1 slot stack; the off-hand shield
//! keep is the stack's own `blocks_attacks`
//! (`has(BLOCKS_ATTACKS)`), so a removal-patched shield
//! finishes normally and a non-shield carrying the component
//! is kept, not the catalog item id alone; the equip slot is
//! likewise the stack's own `equippable` component
//! (`getEquipmentSlotForItem` reads the stack, so a
//! removal-patched helmet is held in the main hand and an
//! equippable-patched sword goes to its patched slot), not
//! the catalog item's slot alone; the equip itself refuses
//! what `Mob.equipItemIfPossible`'s `isEquippableInSlot`
//! refuses — an `equippable` whose `allowed_entities` does
//! not name the piglin (a carved pumpkin, animal armour),
//! and a `body`/`saddle` slot with no Bedrock mob home —
//! as `mob_looting::equip_item_if_possible` does (its
//! `allows` check and `slot_for` returning `None`), instead
//! of projecting both onto the main hand and holding e.g.
//! admired golden horse armour there; `piglin_keep` then
//! stashes the whole stack, `putInInventory`'s remainder
//! for the empty equip result; the wanted-item
//! sensor is the piglin's box grown by 32 on every axis
//! (`getBoundingBox().inflate(32, 32, 32)`), not a 32-block
//! sphere, so a wanted drop at (25, 0, 25) is sensed, the
//! nearest of equal-distance drops is the first in entity
//! order (the stream `min` keeps the first minimum), the
//! wanted/line-of-sight predicate is asked only of a drop
//! that can still beat the best visible wanted drop so far
//! (a close visible drop spares the tag lookups and sight
//! raycast for every farther drop in the sensor box), the
//! wanted test itself asks each tag/catalog question at
//! most once and only on the branch that needs it
//! (the admire-disabled timer barring pickup before the
//! baby/repellent tags are asked, currency/loved cached
//! across the pending-finish gate, that gate borrowing
//! the off-hand stack instead of cloning it — gear-merged
//! enchantments and all — for every candidate, the shield
//! component read only when a finish could be pending,
//! holds-loved asked only on the currency/loved branches
//! that read it and answered there from that gate's own
//! off-hand loved answer instead of re-asking the tag,
//! inventory room not asked for gear,
//! just-eaten food, or a loved item while one is held), and
//! `GoToWantedItem` walks only while the drop is strictly
//! within 9 blocks (`closerThan(piglin, 9.0)`); the reach pass is
//! `Mob.aiStep`'s loop over every wanted live item in reach in
//! entity order, re-asking `wantsToPickup` after each take,
//! not only the nearest one; the inventory merge/split limit
//! is the stack's own `max_stack_size`
//! (`ItemStack.getMaxStackSize`, capped by the container's 64),
//! so a component-patched stack is not merged up to the
//! catalog size, and a removal-patched stack merges to one;
//! the wanted/unwanted decision of
//! `Piglin.canReplaceCurrentItem` runs before `Mob`'s
//! `PREVENT_ARMOR_CHANGE` check, so a wanted piece replaces a
//! binding-cursed unwanted one and the curse only holds when
//! both or neither piece is wanted, and a wanted/unwanted
//! mismatch is answered on that decision alone, without
//! asking either stack's facts (the attribute scans and
//! enchantment walk) or the preferred-weapon tags only the
//! `Mob` delegate reads; the reach pass's delay
//! gate is `hasPickUpDelay` (`pickupDelay > 0`), so a
//! negative-delay drop is taken instead of being walked to
//! and refused forever; the no-player barter throw picks one
//! random spot for every stack at feet + 2 — `throwItems`'
//! +1 spot elevated again by `throwItemsTowardPos` — not a
//! fresh feet + 1 spot re-rolled per stack; the inventory
//! overflow is likewise `putInInventory`'s `throwItems`
//! remainder, so it swings the off hand and goes toward the
//! nearest visible player (or that one random feet + 2 spot),
//! not a direct random feet + 1 throw that ignored the
//! player; the preferred-weapon comparison in
//! `Mob.canReplaceCurrentItem` reads
//! `getPreferredWeaponType` with no baby gate — the baby
//! gate is only `isWantedItem`'s — so a baby holding a
//! preferred weapon (a crossbow) does not swap it for a
//! stronger non-preferred one; the equip drop roll is drawn
//! only against a present old stack — Horizon's own
//! `piglin_equip` and `mob_looting::equip_item_if_possible`
//! both short-circuit on `old.is_some() && next_float()`, as
//! vanilla's `!current.isEmpty() && Math.max(nextFloat - 0.1,
//! 0) < dropChance` does — so a first equip into an empty
//! slot does not shift the mob's random sequence for the
//! next replace (this file previously drew unconditionally,
//! diverging from `mob_looting`; that divergence is closed
//! for the roll, and the replaced stack is materialised
//! only when the roll actually drops it, not cloned with
//! its gear overlay on every equip); a gold nugget is loved but never
//! admired on pickup — `PiglinAi.pickUpItem` tests it first
//! and stashes the whole stack, so it neither starts an
//! episode nor drops the currency an episode in progress
//! (or awaiting its finish) holds in the off hand; the
//! nugget test itself reads the canonical id, so a bare or
//! `:gold_nugget` stack — which the loved tag already
//! answers for — is stashed whole too instead of being
//! admired one at a time, while a foreign
//! `custom:gold_nugget` stays a different item; a stored
//! EMPTY stack (air, or count 0) in a slot is an empty
//! slot, not an item — it never bars a hand-over as a
//! pending finish or a loved holding, never blocks a
//! replace or the armour-to-main-hand fallback, and is
//! never dropped, equipped or stashed, with
//! `finish_admiring` clearing it so the bridge syncs an
//! empty off hand instead of re-finishing it every tick,
//! while an EMPTY candidate equips and stashes nothing
//! instead of being split into a count-1 item; a stored
//! EMPTY entry in the eight-slot inventory is likewise a
//! free slot — `canAddItem` sees the room and `addItem`
//! fills that entry in place, instead of pushing past it
//! until phantom air fills all eight slots, bars every
//! loved/food/nugget pickup, and throws every stash as
//! overflow (the stash merge pass records those EMPTY
//! entries, so its fill pass does not re-parse every
//! slot's identifier to find them again); the replace
//! comparison borrows the worn stack for its wanted test
//! and materialises it only
//! inside the `Mob` delegate, the sensor box test runs
//! before the distance so out-of-box drops pay no
//! distance, the reach pass asks its delay and reach-box
//! gates before the presence parse so a delayed or
//! out-of-reach drop in the world scan pays no identifier
//! parse or wanted test, a nugget take parses its id
//! once and never asks the loved tag, the nugget test
//! itself rejects a non-nugget id on its suffix without
//! the identifier parse (a suffix lookalike still
//! parses, so a foreign or longer path stays a different
//! item) and its answer is cached across the
//! pending-finish gate and the
//! branch tail like currency/loved, a stored EMPTY
//! off hand is recognised borrowed instead of cloned
//! with its gear overlay, and a non-currency hand-over
//! is refused on the currency test alone, without
//! asking the pending-finish gate's off-hand loved and
//! shield lookups).
//! None of the paths is cfg-gated and the local duplicates (hand
//! gate, `mob_hostile` finish/throw cores) were deleted, so this
//! module is the single owner of piglin pickup/admire/barter in
//! every build, including BH_NO_HORIZON_GAMEPLAY=1. Not
//! phone-proven.
//!
//! Visibility: only `finish_admiring` is `pub`, and no
//! production caller names it directly: the Bedrock bridge in
//! `src/entities.rs` invokes all three entry points as
//! `PiglinLevel` trait methods (`piglin_pickups` in
//! `horizon_mob_loot_tick`, `give_piglin` in `interact_mob`,
//! `finish_admiring` in `mob_ai_inner`), whose defaults in
//! `piglin_level.rs` delegate here. The `pub` is kept only
//! because the `piglin_finish_admiring_barters` test in
//! `src/entities.rs` still calls
//! `horizon_gameplay::piglins::finish_admiring` directly;
//! demoting it to `pub(crate)` (like every other entry point
//! here) first needs that test moved onto the trait method,
//! which is outside this file. No other crate calls these
//! free functions directly.
use crate::piglin_level::PiglinLevel;
use horizon_client::{
    entities::ItemEntity,
    first_person::SwingAnimation,
    items::{ItemStack, Items},
    mobs::{
        Mob, Species,
        equip::{self, Slot},
        finalize::{
            OFFHAND, item_stack, set_drop_chance, set_item_stack,
            set_slot_enchantments, stored_drop_chance,
        },
        piglin::{ADMIRE, eat, has_eaten_recently},
    },
};
use horizon_core::{geometry::Vec3, random::RandomSource};

/// Bedrock admire duration: 8 s = 160 ticks. Horizon's Java
/// `ADMIRE` is 119t; harmonizing to Bedrock means the timers this
/// file starts (admiring and seen-admiring) run 160t, matching
/// `mob_hostile::PIGLIN_ADMIRE_TICKS` on the Bedrock side without
/// depending on the bridge caller patching them up afterwards.
const BEDROCK_ADMIRE_TICKS: i32 = 160;

/// The current admire episode ended but its `finish_admiring`
/// has not run yet: the off hand still holds the episode's
/// stack. Horizon's game loop raises and handles
/// `FinishAdmiring` in the same tick the episode ends, so no
/// new episode can start in between; the Bedrock bridge defers
/// the finish to the next AI tick (`admire_until = now` in
/// `damage_mob`, and plain expiry at `admire_until` likewise
/// waits for `mob_ai_inner`), which opened a window where
/// `give_piglin` started a fresh episode and `start_admiring`
/// dropped the currency whole (and cleared `hit_stop`),
/// resurrecting it instead of consuming/bartering it. The
/// bridge only ever puts an admired (loved) stack in the off
/// hand, and `give_piglin` already refuses while the episode
/// is still running (`using_item > 0`), so a loved off-hand
/// stack reaching the entry points is exactly that pending
/// finish; a non-loved stack (a kept totem) is not an episode
/// and `holdInOffhand` dropping it whole is vanilla. Entry
/// points therefore refuse while this is pending. A held
/// shield is exempt: `finish_admiring` returns early for it
/// and never consumes `hit_stop`, so gating on it would bar
/// hand-over forever; `start_admiring` dropping the shield
/// whole is `holdInOffhand`'s own behaviour.
fn admire_finish_pending(hit_stop: bool, holding: bool, loved: bool, shield: bool) -> bool {
    holding && (hit_stop || loved) && !shield
}

/// What a slot actually holds: `None` for an untouched
/// slot and for a slot holding EMPTY alike. Vanilla reads
/// both as `getItemBySlot(slot).isEmpty()`, but the bridge
/// can store an air / count-0 stack in a slot (NBT, a
/// synced `(name, count)` off hand), and reading that raw
/// `Some` as an item barred hand-over as a pending finish,
/// blocked replaces and the armour fallback, and let
/// `finish_admiring` equip air into a hand (splitting it
/// to count 1, setting persistence and the drop chance).
/// Presence is the equipment owner's judge, as in
/// `mob_looting`'s `occupied`.
fn present_stack(stack: Option<ItemStack>) -> Option<ItemStack> {
    stack.filter(horizon_items::equipment::is_present)
}
/// Borrowed form of `present_stack` for readers that only
/// ask questions of the stack (its item id, a component):
/// `item_stack` clones the stored stack and merges the
/// gear enchantments/trim into the clone, which neither
/// the loved tag nor `blocks_attacks` reads, so the
/// pending-finish gate — asked of every sensor/reach
/// candidate — borrows the stored stack instead of
/// cloning it per candidate. The item id, count and
/// components the gate reads are the stored stack's own,
/// so the answer is `occupied_stack`'s.
fn present_ref(stack: Option<&ItemStack>) -> Option<&ItemStack> {
    stack.filter(|s| horizon_items::equipment::is_present(s))
}
fn occupied_stack(m: &Mob, slot: usize) -> Option<ItemStack> {
    present_stack(item_stack(m, slot))
}

/// `admire_finish_pending` asking only the questions that
/// can still matter, in the order the decision needs them:
/// an empty off hand asks nothing, a hit-stopped episode
/// never asks whether the stack is loved (the hit alone
/// makes the finish pending), and the shield component —
/// a catalog lookup plus the stack's component patch — is
/// read only when a finish could actually be pending.
/// `piglin_wants` asks this of every sensor/reach
/// candidate, so the eager form paid both lookups per
/// candidate even for a piglin holding a plain totem with
/// no episode running. The answer is
/// `admire_finish_pending`'s for every input combination.
fn finish_pending_lazy(
    hit_stop: bool,
    holding: bool,
    loved: impl FnOnce() -> bool,
    shield: impl FnOnce() -> bool,
) -> bool {
    if !holding {
        return false;
    }
    // With `hit_stop` set the loved answer cannot change
    // the outcome, so it is not asked and `false` stands
    // in for it in the decision below.
    let loved = !hit_stop && loved();
    if !hit_stop && !loved {
        return false;
    }
    admire_finish_pending(hit_stop, true, loved, shield())
}

/// `finish_pending_lazy`, also returning the holds-loved
/// answer its loved question already settled: `Some` when
/// the off hand is empty (holds nothing loved, asked
/// nothing) or the gate asked whether the held stack is
/// loved, `None` only for a hit-stopped episode, whose
/// gate never asks. `piglin_wants`' branch tail reads
/// holds-loved on its currency/loved branches, so without
/// this it re-asked the same off-hand tag lookup the gate
/// had just paid for, per sensor/reach candidate — a
/// piglin holding a plain totem paid it twice for every
/// gold drop it sensed. The pending answer is
/// `finish_pending_lazy`'s for every input combination.
fn finish_pending_holds_loved(
    hit_stop: bool,
    holding: bool,
    loved: impl FnOnce() -> bool,
    shield: impl FnOnce() -> bool,
) -> (bool, Option<bool>) {
    let mut holds_loved = (!holding).then_some(false);
    let pending = finish_pending_lazy(
        hit_stop,
        holding,
        || {
            let loved = loved();
            holds_loved = Some(loved);
            loved
        },
        shield,
    );
    (pending, holds_loved)
}

/// `admire_finish_pending` for piglin `m` on level `l`,
/// with the holds-loved answer the gate settled (see
/// `finish_pending_holds_loved`).
fn piglin_finish_pending_holds_loved<L: PiglinLevel + ?Sized>(
    l: &L,
    m: &Mob,
) -> (bool, Option<bool>) {
    let off = present_ref(m.extra.slot_stack(OFFHAND));
    finish_pending_holds_loved(
        m.extra.piglin.hit_stop,
        off.is_some(),
        || off.is_some_and(|stack| l.piglin_loved(&stack.item)),
        || {
            off.is_some_and(|stack| {
                stack_blocks_attacks(stack, l.res_items().get(&*stack.item))
            })
        },
    )
}

/// `admire_finish_pending` for piglin `m` on level `l`.
fn piglin_finish_pending<L: PiglinLevel + ?Sized>(l: &L, m: &Mob) -> bool {
    piglin_finish_pending_holds_loved(l, m).0
}

// No `item_in_tag` free function here: tag membership is the
// catalog owner's (`Items::item_in_tag`, reached through the
// `PiglinLevel::item_in_tag` trait default), which canonicalises
// bare / `:path` Bedrock item spellings. The copied raw
// `item_tags.get(tag).contains(item)` lookup that used to sit
// here missed those spellings and had no caller left, so it was
// deleted rather than kept as a second, divergent owner.
pub(crate) fn piglin_loved<L: PiglinLevel + ?Sized>(l: &L, item: &str) -> bool {
    l.item_in_tag("minecraft:piglin_loved", item)
}
/// Whether the catalog item `item` carries `blocks_attacks`
/// by default. This is the item-id query behind the trait
/// default; the admire finish itself asks the stack below.
pub(crate) fn item_blocks_attacks<L: PiglinLevel + ?Sized>(l: &L, item: &str) -> bool {
    l.res_items()
        .get(item)
        .is_some_and(|i| i.blocks_attacks.is_some())
}
/// `ItemStack.has(DataComponents.BLOCKS_ATTACKS)` for the
/// actual off-hand `stack`: its own component counts (a
/// non-shield carrying `blocks_attacks` is kept in the off
/// hand) and a `!minecraft:blocks_attacks` removal patch
/// beats the item prototype (that shield finishes its admire
/// episode normally instead of being kept forever, with
/// `hit_stop` never consumed). Delegates to the component
/// owner, `BlocksAttacks::of_stack`; the catalog shield
/// carries the component in its prototype, so a plain shield
/// still answers true.
fn stack_blocks_attacks(
    stack: &ItemStack,
    info: Option<&horizon_client::items::ItemInfo>,
) -> bool {
    horizon_client::items::BlocksAttacks::of_stack(stack, info).is_some()
}
/// `PiglinAi.isLovedItem` or a preferred weapon (`Piglin.canReplaceCurrentItem`).
pub(crate) fn piglin_wanted<L: PiglinLevel + ?Sized>(l: &L, m: &Mob, item: &str) -> bool {
    l.piglin_loved(item)
        || !m.is_baby() && l.item_in_tag("minecraft:piglin_preferred_weapons", item)
}
/// The catalog item's equipment ordinal (armour, a shield's
/// off hand, else the main hand). This is the item-id query
/// behind the trait default; the wanted/equip paths ask the
/// stack below.
pub(crate) fn piglin_slot<L: PiglinLevel + ?Sized>(l: &L, item: &str) -> usize {
    // The equippable-name -> ordinal projection (armour/offhand
    // keep their slot, everything else the main hand) is
    // `horizon_items::equipment`'s single owner; no local
    // slot-name filter table here.
    horizon_items::equipment::bedrock_equippable_ordinal(
        l.res_items()
            .get(item)
            .and_then(|i| i.equip_slot.as_deref()),
    )
}
/// `LivingEntity.getEquipmentSlotForItem(stack)` for the
/// actual stack being wanted/equipped: its own `equippable`
/// component (a patched slot, or the main hand for a
/// `!minecraft:equippable` removal) beats the catalog item's,
/// projected to the Bedrock ordinal by the same owner as
/// `piglin_slot`. Reading the catalog slot alone wore a
/// removal-patched helmet on the head and held an
/// equippable-patched sword in the main hand, and the
/// wanted-item comparison judged both against the wrong
/// slot's current stack. Delegates to the component owner,
/// `equip::equippable`; a plain armour piece or shield still
/// answers its catalog slot.
fn stack_equip_slot(items: &Items, stack: &ItemStack) -> usize {
    horizon_items::equipment::bedrock_equippable_ordinal(
        equip::equippable(items, stack).map(|e| e.slot),
    )
}
/// The slot `Mob.equipItemIfPossible` would equip `stack`
/// into on a mob of kind `kind`, or `None` when it equips
/// nothing: `isEquippableInSlot` reads the stack's own
/// `equippable` component, whose `allowed_entities` must
/// name this mob, and a `body`/`saddle` slot has no home
/// in the six-slot Bedrock equip layout. This is the same
/// pair of refusals `mob_looting::equip_item_if_possible`
/// makes (its `allows(&m.kind.id)` check, then
/// `equip::slot_for` answering `None` for body/saddle);
/// `piglin_equip` previously projected both cases onto
/// the main hand through `stack_equip_slot`, so a piglin
/// held admired golden horse armour (body slot, horses
/// only) or a carved pumpkin (head slot, piglin not
/// allowed) in its hand instead of the equip returning
/// empty and `piglin_keep` stashing the stack whole, as
/// `putInInventory(equipItemIfPossible(..))` does. The
/// component is read once, as `stack_equip_slot` read it,
/// so the refusal costs no extra catalog/component
/// lookup. The wanted/replace comparison keeps
/// `stack_equip_slot`: it only judges the candidate
/// against a slot's current stack.
fn piglin_equip_slot(items: &Items, stack: &ItemStack, kind: &str) -> Option<usize> {
    let equippable = equip::equippable(items, stack);
    if equippable.as_ref().is_some_and(|e| !e.allows(kind)) {
        return None;
    }
    equip::slot_for(equippable.as_ref().map(|e| e.slot)).map(Slot::index)
}
/// `Piglin.canReplaceCurrentItem`: an empty slot takes anything, a
/// wanted item replaces an unwanted one and never the other way
/// round; when both or neither are wanted,
/// `Mob.canReplaceCurrentItem` decides, and only there does a
/// `PREVENT_ARMOR_CHANGE` piece stay.
pub(crate) fn piglin_can_replace<L: PiglinLevel + ?Sized>(
    l: &L,
    m: &Mob,
    stack: &ItemStack,
    slot: usize,
) -> bool {
    // An EMPTY candidate replaces nothing, not even an
    // empty slot; a slot holding EMPTY is an empty slot
    // and takes anything.
    if !horizon_items::equipment::is_present(stack) {
        return false;
    }
    // Borrowed presence, as in the pending-finish gate:
    // the wanted test below reads only the current item
    // id, so the stored stack is not cloned (gear overlay
    // merged in) for every gear candidate in the
    // sensor/reach pass. The delegate is the only reader
    // of the materialised stack, so it is built there.
    let Some(current) = present_ref(m.extra.slot_stack(slot)) else {
        return true;
    };
    let new_wanted = l.piglin_wanted(m, &stack.item);
    let current_wanted = l.piglin_wanted(m, &current.item);
    // A wanted/unwanted mismatch is the piglin override's
    // own answer, and the `Mob` delegate it skips is the
    // only reader of the stacks' facts and the
    // preferred-weapon pair, so neither is asked for one:
    // the eager form paid both stacks' attribute scans and
    // enchantment walks plus two tag lookups for every
    // loved piece against worn iron (and every unwanted
    // piece against a loved one) in the sensor/reach pass,
    // only to discard them. The answer is
    // `piglin_replace`'s for every input combination.
    piglin_replace_lazy(new_wanted, current_wanted, || {
        // Present above, and nothing mutates the mob
        // between the borrow and here, so this is that
        // same stack with its gear overlay merged in.
        let Some(current) = occupied_stack(m, slot) else {
            return true;
        };
        let slot = [
            Slot::MainHand,
            Slot::OffHand,
            Slot::Feet,
            Slot::Legs,
            Slot::Chest,
            Slot::Head,
        ]
        .get(slot)
        .copied()
        .unwrap_or(Slot::MainHand);
        let new = l.stack_facts(m, stack, slot);
        let worn = l.stack_facts(m, &current, slot);
        // `getPreferredWeaponType` is the preferred-weapons tag
        // with no baby gate: the `!isBaby` condition belongs to
        // `isWantedItem` (the wanted mismatch above), not to
        // `Mob.canReplaceCurrentItem`'s preferred-weapon check.
        // Gating it on adults let a baby holding a preferred
        // weapon (a crossbow, attack damage 0) swap it for any
        // stronger non-preferred weapon by damage alone.
        let preferred = preferred_weapon_pair(
            l.item_in_tag("minecraft:piglin_preferred_weapons", &stack.item),
            l.item_in_tag("minecraft:piglin_preferred_weapons", &current.item),
        );
        piglin_replace(new_wanted, current_wanted, &new, &worn, slot, preferred)
    })
}
/// `ItemStack.getMaxStackSize` as the piglin's inventory sees
/// it: the stack's own `max_stack_size` component (a patched
/// size, or 1 for a `!minecraft:max_stack_size` removal)
/// beats the catalog item's, and `SimpleContainer` caps every
/// slot at its own 64 (`moveItemToOccupiedSlotsWithSameType` /
/// `moveItemToEmptySlots` take the min of the two). The floor
/// of 1 also keeps a catalog `max_stack` of 0 from splitting a
/// stash into zero-count slots and throwing the stack whole.
/// Reading the catalog size alone merged a patched stack past
/// its own limit (and `canAddItem` promised room that the
/// stack's component had already closed).
fn stack_max_stack(stack: &ItemStack, catalog: u32) -> u32 {
    stack.own_max_stack_size().unwrap_or(catalog).clamp(1, 64)
}

/// `SimpleContainer.canAddItem` on the piglin's eight slots:
/// a slot not yet materialised in the dense inventory, a
/// stored EMPTY entry (air / count 0, which the bridge can
/// sync in from a persisted record), or a same-type slot
/// with merge room. Reading a stored EMPTY entry as an
/// occupied slot barred nugget/food/loved pickup once
/// phantom air filled all eight entries. `max` is drawn
/// lazily — only the merge arm needs the catalog lookup —
/// and once, from the incoming stack: a same-item,
/// same-components slot shares its item id and its own
/// `max_stack_size`, so its limit is the incoming stack's.
fn inventory_can_add(
    inventory: &[ItemStack],
    stack: &ItemStack,
    max: impl FnOnce() -> u32,
) -> bool {
    if inventory.len() < 8
        || inventory
            .iter()
            .any(|s| !horizon_items::equipment::is_present(s))
    {
        return true;
    }
    let max = max();
    inventory
        .iter()
        .any(|s| s.same_item_same_components(stack) && s.count < max)
}

pub(crate) fn piglin_can_add<L: PiglinLevel + ?Sized>(l: &L, m: &Mob, stack: &ItemStack) -> bool {
    inventory_can_add(&m.extra.inventory, stack, || {
        stack_max_stack(stack, l.piglin_max_stack(&stack.item))
    })
}
pub(crate) fn piglin_max_stack<L: PiglinLevel + ?Sized>(l: &L, item: &str) -> u32 {
    l.world_items().get(item).map_or(64, |i| i.max_stack)
}
/// Whether `item` is the gold nugget `PiglinAi.pickUpItem`
/// tests before the loved branch, in any spelling the tag
/// owner already canonicalises: Bedrock storage hands over
/// bare / `:path` ids as often as qualified ones, and
/// `item_in_tag` answers `piglin_loved` for all of them, so
/// reading the qualified spelling alone admired a bare
/// nugget one at a time (dropping a currency episode's
/// stack) and refused it while a loved item was held,
/// where the qualified nugget is stashed whole and wanted
/// on inventory room alone. The namespace/path split is
/// the core identifier owner's, so a foreign
/// `custom:gold_nugget` stays a different item. Every
/// spelling of the nugget ends in its path, so an id
/// without that suffix is rejected on the suffix alone:
/// this runs for every non-currency sensor/reach
/// candidate, and the owner's parse — a validating scan
/// of the whole id — was paid for every stone and dirt
/// drop in the box only to answer no. A suffix lookalike
/// (`custom:gold_nugget`, `minecraft:xgold_nugget`, a
/// `dir/gold_nugget` path, an invalid namespace) still
/// goes through the owner's parse, so the answer is the
/// parse's for every id.
fn is_gold_nugget(item: &str) -> bool {
    item.as_bytes().ends_with(b"gold_nugget")
        && horizon_core::identifier::Identifier::borrowed_parse_parts(item)
            == Some(("minecraft", "gold_nugget"))
}
/// `PiglinAi.wantsToPickup`'s first gate: while the
/// `ADMIRING_DISABLED` memory is present, nothing is wanted —
/// currency, loved items, food and gear alike. The memory
/// outlives the fight that set it (the attacker dies, leaves,
/// or the target is cleared), so gating on a current target
/// let the piglin resume picking up and admiring mid-window;
/// `give_piglin` and seen-admiring already read the timer
/// unconditionally.
fn admire_disabled_blocks_pickup(admire_disabled: i32) -> bool {
    admire_disabled > 0
}

/// `PiglinAi.wantsToPickup`'s opening bars, cheapest
/// first: the admire-disabled timer is a plain field and
/// bars every pickup for its whole window, so while it
/// runs the baby-ignored / repellent tag lookups — asked
/// of every sensor/reach candidate — are not paid at all.
/// The answer is the two bars' `||` in either order.
fn pickup_barred(admire_disabled: i32, ignored_or_repellent: impl FnOnce() -> bool) -> bool {
    admire_disabled_blocks_pickup(admire_disabled) || ignored_or_repellent()
}

/// The branch tail of `PiglinAi.wantsToPickup` once the
/// candidate is classified, asking each question only on
/// the branch that reads it, in vanilla's branch order
/// (currency, nugget, food, loved, gear): holds-loved —
/// a tag lookup on the off-hand item — is read only by
/// the currency and loved branches, so a nugget, food or
/// gear candidate no longer pays it (the eager form asked
/// it of every candidate whenever the off hand was
/// occupied, e.g. a kept totem or shield, in both the
/// sensor and the reach pass). Inventory room, the
/// just-eaten check and the gear replace are likewise
/// drawn only where the branch needs them.
#[allow(clippy::too_many_arguments)]
fn wants_tail(
    currency: bool,
    nugget: impl FnOnce() -> bool,
    food: impl FnOnce() -> bool,
    loved: impl FnOnce() -> bool,
    holds_loved: impl FnOnce() -> bool,
    eaten_recently: impl FnOnce() -> bool,
    space: impl FnOnce() -> bool,
    gear: impl FnOnce() -> bool,
) -> bool {
    if currency {
        !holds_loved()
    } else if nugget() {
        space()
    } else if food() {
        !eaten_recently() && space()
    } else if loved() {
        !holds_loved() && space()
    } else {
        gear()
    }
}

/// `Piglin.wantsToPickUp` (`canPickUpLoot`) and `PiglinAi.wantsToPickup`: babies ignore
/// their own item tag, but can pick up currency and other loved items just like adults.
pub(crate) fn piglin_wants<L: PiglinLevel + ?Sized>(l: &L, m: &Mob, stack: &ItemStack) -> bool {
    if !m.can_pick_up_loot() {
        return false;
    }
    let item = &*stack.item;
    if pickup_barred(m.extra.piglin.admire_disabled, || {
        m.is_baby() && l.item_in_tag("minecraft:ignored_by_piglin_babies", item)
            || l.item_in_tag("minecraft:piglin_repellents", item)
    }) {
        return false;
    }
    // An ended episode awaiting its finish: a loved or
    // currency pickup would start a new episode and drop the
    // off-hand stack whole (see `admire_finish_pending`).
    // Gear, food and nuggets stay wanted, as `Mob.aiStep`
    // reach pickup is not activity-gated and a nugget is
    // stashed whole without touching the off hand, loved
    // though it is (see `admires_on_pickup`).
    // The currency/loved tag answers are cached across
    // this gate and the branch below: each is asked at
    // most once, and only when a branch actually needs it
    // (an admiring pickup barred here never asks currency;
    // a nugget never asks loved, here or in the tail).
    // This runs for every sensor/reach candidate, so the
    // uncached form paid both tag lookups twice per
    // candidate whenever a finish was pending. The nugget
    // answer is cached the same way: the gate asks it to
    // spare a nugget the admiring bar, and the tail asks
    // it again on its own branch, so a pending finish
    // parsed the id twice for every candidate that was
    // neither barred nor currency. The gate's
    // own off-hand loved answer is cached the same way
    // for the branch tail's holds-loved (see
    // `finish_pending_holds_loved`): it is unsettled only
    // for a hit-stopped episode, whose currency/admiring
    // branches are barred here anyway.
    let mut currency: Option<bool> = None;
    let mut loved: Option<bool> = None;
    let mut nugget: Option<bool> = None;
    let (finish_pending, holds_loved) = piglin_finish_pending_holds_loved(l, m);
    if finish_pending
        && (admires_on_pickup(*nugget.get_or_insert_with(|| is_gold_nugget(item)), || {
            *loved.get_or_insert_with(|| l.piglin_loved(item))
        }) || *currency.get_or_insert_with(|| l.piglin_currency(stack)))
    {
        return false;
    }
    // The branch tail asks holds-loved, inventory room,
    // just-eaten and the gear replace only where the
    // branch reads them (see `wants_tail`); holds-loved
    // is the pending-finish gate's cached answer above,
    // asked directly only when that gate left it unsettled
    // (a hit-stopped episode), and a stored EMPTY off hand
    // (even a count-0 loved id) holds nothing loved.
    wants_tail(
        *currency.get_or_insert_with(|| l.piglin_currency(stack)),
        || *nugget.get_or_insert_with(|| is_gold_nugget(item)),
        || l.item_in_tag("minecraft:piglin_food", item),
        || *loved.get_or_insert_with(|| l.piglin_loved(item)),
        || {
            holds_loved.unwrap_or_else(|| {
                m.extra.slot_stack(OFFHAND).is_some_and(|o| {
                    horizon_items::equipment::is_present(o) && l.piglin_loved(&o.item)
                })
            })
        },
        || has_eaten_recently(m),
        || l.piglin_can_add(m, stack),
        || l.piglin_can_replace(m, stack, stack_equip_slot(l.res_items(), stack)),
    )
}
/// The split `Mob.equipItemIfPossible` makes: one item goes into
/// the slot and the rest of the stack is the returned remainder
/// the caller puts in the inventory (`stopHoldingOffHandItem`:
/// `putInInventory(equipItemIfPossible(offHand))`). Horizon's
/// hand slots take the stack whole, but the Bedrock main hand
/// syncs back as an item id with no count, so the remainder is
/// kept in the piglin's inventory (which syncs with counts) for
/// every slot instead of vanishing with the count-1 slot stack.
fn equip_split(stack: &ItemStack) -> (ItemStack, Option<ItemStack>) {
    let one = ItemStack {
        count: 1,
        ..stack.clone()
    };
    let remainder = (stack.count > 1).then(|| ItemStack {
        count: stack.count - 1,
        ..stack.clone()
    });
    (one, remainder)
}

/// `Mob.equipItemIfPossible`'s drop decision for the replaced
/// stack: `max(nextFloat - 0.1, 0) < dropChance`, and only a
/// present old stack can drop. The roll is drawn lazily,
/// only when an old stack is present: Horizon's
/// `piglin_equip` and `mob_looting::equip_item_if_possible`
/// both write `old.is_some() && (next_float() - 0.1)…`, and
/// vanilla short-circuits the same way
/// (`!current.isEmpty() && Math.max(random.nextFloat() -
/// 0.1F, 0.0F) < dropChance`), so equipping into an empty
/// slot spends no random. Drawing unconditionally here (the
/// previous body) shifted every later roll on this mob by
/// one against both Horizon paths.
fn equip_drop_old(has_old: bool, chance: f32, roll: impl FnOnce() -> f32) -> bool {
    has_old && (roll() - 0.1).max(0.0) < chance
}

/// `Mob.equipItemIfPossible` for a piglin: put it in its slot when that
/// slot takes it (an armour piece that cannot replace what is worn goes
/// to an empty main hand), dropping what it replaces by drop chance.
/// A stack of more than one (an admired off-hand stack can carry
/// a count, synced from `PiglinState.offhand`) keeps its
/// remainder in the inventory instead of losing it.
pub(crate) fn piglin_equip<L: PiglinLevel + ?Sized>(l: &mut L, index: usize, stack: &ItemStack) -> bool {
    // `equipItemIfPossible(EMPTY)` equips nothing: without
    // this, `equip_split` turned a count-0 / air stack
    // into a count-1 item in the slot.
    if !horizon_items::equipment::is_present(stack) {
        return false;
    }
    let m = &l.mobs()[index];
    // `equipItemIfPossible` equips nothing when the stack's
    // `equippable` does not allow this mob or names a
    // body/saddle slot (see `piglin_equip_slot`); the
    // caller keeps the whole stack in the inventory.
    let Some(mut slot) = piglin_equip_slot(l.res_items(), stack, &m.kind.id) else {
        return false;
    };
    let mut replace = l.piglin_can_replace(m, stack, slot);
    if slot > 1 && !replace {
        slot = 0;
        // Presence only, borrowed: `occupied_stack` would
        // clone the main-hand stack and merge its gear
        // overlay just to answer emptiness.
        replace = present_ref(m.extra.slot_stack(0)).is_none();
    }
    if !replace {
        return false;
    }
    let m = &mut l.parts().mobs[index];
    // Presence borrowed from the stored stack; the replaced
    // stack itself is materialised (clone + gear overlay)
    // only when the roll actually drops it, as in
    // `mob_looting::equip_item_if_possible` — an equip into
    // an empty slot, or one whose roll refuses the drop,
    // no longer pays that clone. The roll itself is spent
    // only against a present old stack (see
    // `equip_drop_old`).
    let has_old = present_ref(m.extra.slot_stack(slot)).is_some();
    let chance = stored_drop_chance(m, slot);
    let drop_old = equip_drop_old(has_old, chance, || m.random.next_float());
    let old = if drop_old {
        occupied_stack(m, slot)
    } else {
        None
    };
    // One item goes into the slot with its components,
    // enchantments and trim; the remainder is kept below.
    let (one, remainder) = equip_split(stack);
    set_item_stack(m, slot, one);
    // setItemSlotAndDropWhenKilled, then persistenceRequired.
    set_drop_chance(m, slot, 2.0);
    m.persistent = true;
    let at = [m.position.x, m.position.y, m.position.z];
    if let (true, Some(old)) = (drop_old, old) {
        l.spawn_item_own(old, at, 10);
    }
    // `putInInventory` on the returned remainder: stashed in the
    // eight slots, thrown nearby only when they cannot hold it.
    if let Some(remainder) = remainder {
        l.piglin_stash(index, remainder);
    }
    true
}
/// `SimpleContainer.addItem` on the piglin's eight slots:
/// merge into occupied same-type slots first, then split into
/// empty slots, each capped at `max`; the remainder that fits
/// nowhere is returned for the caller to throw. A stored
/// EMPTY entry is one of those empty slots: it is filled in
/// place (the incoming stack replaces it whole, components
/// and all — merging into a count-0 entry would keep that
/// entry's damage/components on the filled stack), not
/// pushed past until phantom air occupies all eight slots
/// and every stash overflows to the throw.
fn inventory_add(
    inventory: &mut Vec<ItemStack>,
    mut stack: ItemStack,
    max: u32,
) -> Option<ItemStack> {
    // The merge pass records the stored EMPTY entries it
    // passes (a bit per slot; the inventory is eight
    // slots) so the fill pass below goes straight to
    // them: re-scanning every slot there re-asked
    // `is_present` — an identifier parse/validation — of
    // each present slot the merge pass had just judged,
    // on every stash that did not fully merge. The mask
    // is complete whenever the fill pass runs: it runs
    // only with count left, and the merge pass breaks
    // early only once the count reaches zero. Merge
    // still completes before any empty entry is filled,
    // and empties fill in slot order, as before.
    let mut empty_mask: u64 = 0;
    for (index, s) in inventory.iter_mut().enumerate() {
        // Fully merged: the remaining slots are not even
        // asked whether they are present or same-type.
        if stack.count == 0 {
            break;
        }
        if horizon_items::equipment::is_present(s) {
            if s.same_item_same_components(&stack) && s.count < max {
                let n = (max - s.count).min(stack.count);
                s.count += n;
                stack.count -= n;
            }
        } else if index < 64 {
            empty_mask |= 1 << index;
        }
    }
    while stack.count > 0 && empty_mask != 0 {
        let index = empty_mask.trailing_zeros() as usize;
        empty_mask &= empty_mask - 1;
        let n = stack.count.min(max);
        inventory[index] = ItemStack {
            count: n,
            ..stack.clone()
        };
        stack.count -= n;
    }
    // Past the mask's 64 slots (never in the eight-slot
    // inventory) the fill keeps its old scan, so a
    // longer synced inventory fills exactly as before.
    if stack.count > 0 && inventory.len() > 64 {
        for s in inventory.iter_mut().skip(64) {
            if stack.count == 0 {
                break;
            }
            if !horizon_items::equipment::is_present(s) {
                let n = stack.count.min(max);
                *s = ItemStack {
                    count: n,
                    ..stack.clone()
                };
                stack.count -= n;
            }
        }
    }
    while stack.count > 0 && inventory.len() < 8 {
        let n = stack.count.min(max);
        inventory.push(ItemStack {
            count: n,
            ..stack.clone()
        });
        stack.count -= n;
    }
    (stack.count > 0).then_some(stack)
}

/// `PiglinAi.putInInventory`: what does not fit is the
/// `throwItems` remainder — thrown toward the nearest visible
/// player with an off-hand swing, or toward the one random
/// feet + 2 spot when no player qualifies. Throwing it
/// directly at a random feet + 1 spot (the old body) ignored
/// the player entirely and never swung.
pub(crate) fn piglin_stash<L: PiglinLevel + ?Sized>(l: &mut L, index: usize, stack: ItemStack) {
    // `putInInventory(EMPTY)` is a no-op: stashing air
    // occupied one of the eight slots (and synced back).
    if !horizon_items::equipment::is_present(&stack) {
        return;
    }
    let max = stack_max_stack(&stack, l.piglin_max_stack(&stack.item));
    let overflow = {
        let m = &mut l.parts().mobs[index];
        inventory_add(&mut m.extra.inventory, stack, max)
    };
    if let Some(overflow) = overflow {
        l.piglin_throw_items(index, vec![overflow]);
    }
}
/// `PiglinAi.stopHoldingOffHandItem` for something that is not
/// bartering currency: wear it if it can, else keep it in the inventory.
pub(crate) fn piglin_keep<L: PiglinLevel + ?Sized>(l: &mut L, index: usize, stack: ItemStack) {
    // Nuggets keep their whole stack in the inventory (a hand slot here
    // holds one item id only).
    if is_gold_nugget(&stack.item) || !l.piglin_equip(index, &stack) {
        l.piglin_stash(index, stack);
    }
}
/// `BehaviorUtils.throwItem`: toss a stack from a piglin toward `target_pos`.
/// `targetPos` is elevated by 1.0 block per `throwItemsTowardPos`.
/// Throw vector is `(targetPos - thrower.position()).normalize() * 0.30000001192092896`.
/// Pickup delay is default (10 ticks). Hand Y pos is `eyeY - 0.3`.
pub(crate) fn piglin_throw<L: PiglinLevel + ?Sized>(
    l: &mut L,
    index: usize,
    target_pos: [f64; 3],
    stack: ItemStack,
) {
    let m = &l.mobs()[index];
    let from = [m.position.x, m.eye_y() - 0.3, m.position.z];
    let d = [
        target_pos[0] - m.position.x,
        target_pos[1] - m.position.y,
        target_pos[2] - m.position.z,
    ];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6);
    const VELOCITY: f64 = 0.30000001192092896;
    let v = [
        d[0] / len * VELOCITY,
        d[1] / len * VELOCITY,
        d[2] / len * VELOCITY,
    ];
    let id = m.id;
    // BehaviorUtils.throwItem: ItemEntity.setThrower(the piglin), saved as Thrower.
    let thrower = Some(l.mob_uuid(id));
    l.spawn_item(stack, from, v, 10, thrower);
}
/// Piglins notice wanted items on the ground within 9 blocks (`PiglinAi.wantsToPickup`:
/// gold and other loved items, nuggets, food, gear), walk to them and
/// take them (`GoToWantedItem`, `Piglin.pickUpItem`).
pub(crate) fn piglin_pickups<L: PiglinLevel + ?Sized>(l: &mut L) {
    let griefing = l.mob_griefing();
    if !griefing && !l.grief_hooked() {
        return;
    }
    for i in 0..l.mobs().len() {
        let p = l.parts();
        let m = &p.mobs[i];
        // This pass runs after travel even on a paused or DAB-skipped tick.
        // Only a brain turn can sense an item and start or advance admiration.
        if m.species() != Species::Piglin
            || !m.alive()
            || !p.ticked.contains(&m.id)
            || m.extra.piglin.brain_tick != m.age
        {
            continue;
        }
        let id = m.id;
        // `Piglin.wantsToPickUp`: NeoForge's `canEntityGrief` for the piglin.
        if !l.entity_grief(id, griefing) {
            continue;
        }
        let m = &l.mobs()[i];
        let pos = m.position;
        let dropped = l.dropped();
        // NearestVisibleWantedItemSensor: the nearest wanted item
        // in the piglin's box grown by 32 on every axis
        // (`getBoundingBox().inflate(32, 32, 32)`) that the piglin
        // sees (eye to eye); GoToWantedItem then walks to it
        // within 9 blocks. A 32-block sphere missed wanted drops
        // near a box corner, e.g. at (25, 0, 25).
        // `getEntitiesOfClass` returns live entities only, and an empty
        // stack discards itself in vanilla: neither is sensed or loot.
        let w = l.mob_world();
        let eye = Vec3::new(pos.x, m.eye_y(), pos.z);
        let sensor = m.bounds().inflate(Vec3::new(32.0, 32.0, 32.0));
        // The wanted/line-of-sight predicate runs only for a
        // drop that can still beat the best visible wanted
        // drop found so far (see `nearest_visible_wanted`):
        // asking it of every drop in the 65-block sensor box
        // paid the tag lookups and a sight raycast for drops
        // that could never be the nearest, every brain tick.
        // The box test likewise runs before the distance:
        // mapping the distance first paid it for every drop
        // in the world, however far outside the box, for
        // every piglin on every brain tick. Candidate order
        // and distances are unchanged.
        let nearest = nearest_visible_wanted(
            dropped
                .iter()
                .enumerate()
                .filter(|(_, e)| sensor.intersects(e.bounds()))
                .map(|(j, e)| (j, e.position.distance_squared(pos))),
            |j| {
                let e = &dropped[j];
                if e.health <= 0
                    || !horizon_items::equipment::is_present(&e.stack)
                    || !l.piglin_wants(m, &e.stack)
                {
                    return false;
                }
                // ItemEntity's eye height is 0.2125.
                // Pass the piglin's feet Y so `CollisionContext.of(piglin)` treats
                // scaffolding occupied by the piglin as open rather than its stable top slab.
                // Position-only context is sufficient because piglins never hold scaffolding.
                let at = Vec3::new(
                    e.position.x,
                    e.position.y + ItemEntity::EYE_HEIGHT,
                    e.position.z,
                );
                w.line_of_sight_for(Some(pos.y), eye, at)
            },
        );
        // The loved tag is read only inside seen-admiring's
        // 3 blocks (see `seen_admire_loved`): the sensor
        // reaches 32, so a farther nearest drop paid the
        // tag lookup every brain tick for a start gate its
        // distance had already closed.
        let loved = seen_admire_loved(nearest, |j| {
            l.piglin_loved(&dropped[j].stack.item)
        });
        l.admire_seen_item(i, nearest.map(|(_, d)| d), loved);
        // `Mob.aiStep`: takes *every* wanted item in reach with no
        // pickup delay, without a line-of-sight check (#20557), in
        // entity order, re-asking `wantsToPickup` after each take
        // (holding a loved item, having just eaten, or wearing the
        // gear just picked up changes the answer for the rest).
        // Taking only the nearest left the other in-reach stacks on
        // the ground for later ticks. `scan_end` bounds the scan to
        // the entities present when the pass reached this piglin:
        // discards shrink it (the next entity shifts into `j`, so
        // `j` stays), a remainder left on the ground advances past
        // its entity (each entity is taken from once per tick), and
        // stacks spawned by a take (dropped old gear, a thrown
        // overflow) append past it and are not revisited.
        let reach = l.mobs()[i].bounds().inflate(Vec3::new(1.0, 0.0, 1.0));
        let mut scan_end = l.dropped().len();
        let mut j = 0;
        let mut picked = false;
        while j < scan_end {
            let eligible = {
                let e = &l.dropped()[j];
                reach_eligible(
                    e.health,
                    e.pickup_delay,
                    || reach.intersects(e.bounds()),
                    || horizon_items::equipment::is_present(&e.stack),
                    || l.piglin_wants(&l.mobs()[i], &e.stack),
                )
            };
            if !eligible {
                j += 1;
                continue;
            }
            // Nuggets come whole, anything else one at a time.
            let (taken_item, id, item) = {
                let e = &l.dropped()[j];
                (e.clone(), l.mobs()[i].id, e.stack.item.clone())
            };
            // LivingEntity.onItemPickup (the whole ground stack,
            // for the thrower's trigger), then `take` with only
            // what PiglinAi.pickUpItem splits off it.
            l.on_item_pickup(i, &taken_item);
            // Parsed once for the whole take: the split,
            // the discard, the admire test and the food
            // branch each re-parsed the id before, and the
            // admire test also paid the loved tag lookup
            // for a nugget that never admires.
            let nugget = is_gold_nugget(&item);
            let mut take_item = taken_item;
            if !nugget {
                take_item.stack.count = 1;
            }
            l.take(id, take_item);
            let stack = if nugget {
                scan_end -= 1;
                l.discard_item(j).stack
            } else {
                let e = &mut l.parts().dropped[j];
                e.stack.count -= 1;
                let one = ItemStack {
                    count: 1,
                    ..e.stack.clone()
                };
                if e.stack.count == 0 {
                    scan_end -= 1;
                    l.discard_item(j);
                } else {
                    j += 1;
                }
                one
            };
            picked = true;
            if admires_on_pickup(nugget, || l.piglin_loved(&item)) {
                l.start_admiring(i, stack);
            } else if !nugget
                && l.item_in_tag("minecraft:piglin_food", &item)
                && !has_eaten_recently(&l.mobs()[i])
            {
                // PiglinAi.eat: the food is gone and it will not eat for a while.
                let m = &mut l.parts().mobs[i];
                eat(m);
                m.nav_stop();
            } else {
                l.parts().mobs[i].nav_stop();
                l.piglin_keep(i, stack);
            }
        }
        // GoToWantedItem's target: the sensed item while it is
        // still on the ground within 9 blocks (out of reach, or
        // in reach with a pickup delay). A take this tick
        // invalidates the sensed target, so the point clears
        // instead of walking the piglin to where the item was;
        // the next pass senses whatever remains.
        let point = if picked {
            None
        } else {
            nearest.filter(|(_, d)| wanted_walk_starts(*d)).map(|(j, _)| {
                let e = &l.dropped()[j];
                [e.position.x, e.position.y, e.position.z]
            })
        };
        l.parts().mobs[i].extra.point = point;
    }
}
/// `Mob.aiStep`'s reach gate is `!itemEntity.hasPickUpDelay()`,
/// and `hasPickUpDelay` is `pickupDelay > 0`: a drop whose
/// counter is negative (an NBT `PickupDelay` below zero, which
/// the tick only decrements while positive) is pickable at
/// once. Reading the gate as `pickup_delay == 0` left such a
/// drop sensed and walked to but never taken, unlike the
/// `<= 0` reads in `foxes.rs` / `pandas.rs`.
fn pickup_ready(pickup_delay: i64) -> bool {
    pickup_delay <= 0
}

/// `Mob.aiStep` reach eligibility, cheapest gates first.
/// The reach scan walks every dropped entity in the world
/// for every piglin, so the delay counter and the reach
/// box — a compare and box arithmetic — are asked before
/// presence, whose judge parses and validates the stack's
/// identifier, and before the wanted test's tag lookups.
/// The eager order paid that identifier parse for every
/// live drop however delayed or far out of reach, per
/// piglin per brain tick. Every gate is a pure read, so
/// the answer is the same conjunction in any order.
fn reach_eligible(
    health: i32,
    pickup_delay: i64,
    in_reach: impl FnOnce() -> bool,
    present: impl FnOnce() -> bool,
    wanted: impl FnOnce() -> bool,
) -> bool {
    health > 0 && pickup_ready(pickup_delay) && in_reach() && present() && wanted()
}

/// Whether taking `item` from the ground starts an admire
/// episode: `PiglinAi.pickUpItem` admires a loved item, but
/// tests the gold nugget first and puts the whole stack in
/// the inventory instead. A nugget is in `piglin_loved`, so
/// reading the loved branch alone admired it for 160t —
/// and, taken in reach while a currency episode was already
/// running (nuggets stay wanted then: `wantsToPickup` asks
/// only for inventory room), `start_admiring` dropped that
/// currency whole and cleared `hit_stop`, losing the barter.
/// The nugget falls through to `piglin_keep`, which stashes
/// it whole; seen-admiring is unaffected (`StartAdmiringItemIfSeen`
/// still reads the loved tag, nugget included). The loved
/// answer is drawn lazily: a nugget never admires, so its
/// loved tag lookup is not paid at all — the eager form
/// asked it for every nugget taken in reach and for every
/// nugget sensed while a finish was pending, only to
/// discard it. `nugget` is the caller's `is_gold_nugget`
/// answer, cached where the take already needs it.
fn admires_on_pickup(nugget: bool, loved: impl FnOnce() -> bool) -> bool {
    !nugget && loved()
}

/// The sensor's nearest pick: smallest distance squared, with
/// the first drop in entity order winning a tie. The Java
/// stream `min(comparingDouble(distanceToSqr))` keeps the
/// first minimum; `Iterator::min_by` keeps the last, which
/// sent the piglin after the later of two equidistant drops.
/// `wanted_visible` (the wanted test plus the sight raycast)
/// is asked only of a candidate that would become the new
/// best if it passed: one that cannot beat the best visible
/// wanted drop so far — farther, equidistant but later in
/// entity order, or NaN against a finite best, all under the
/// same `total_cmp`-then-index order the minimum used — is
/// skipped unasked, so a close visible drop spares the tag
/// lookups and raycast for every farther drop in the box.
/// The pick itself is unchanged: an occluded or unwanted
/// nearer drop never becomes the best, so farther candidates
/// are still asked until one passes.
fn nearest_visible_wanted(
    candidates: impl Iterator<Item = (usize, f64)>,
    mut wanted_visible: impl FnMut(usize) -> bool,
) -> Option<(usize, f64)> {
    let mut best: Option<(usize, f64)> = None;
    for (j, d) in candidates {
        if best.is_some_and(|(best_j, best_d)| {
            d.total_cmp(&best_d).then(j.cmp(&best_j)) != std::cmp::Ordering::Less
        }) {
            continue;
        }
        if wanted_visible(j) {
            best = Some((j, d));
        }
    }
    best
}

/// `GoToWantedItem.checkExtraStartConditions`: the sensed drop
/// is walked to only while `item.closerThan(piglin, 9.0)`,
/// i.e. distance squared strictly below 81; a drop exactly 9
/// blocks away does not start the walk.
fn wanted_walk_starts(distance_squared: f64) -> bool {
    distance_squared < 81.0
}

/// `StartAdmiringItemIfSeen.checkExtraStartConditions`: the nearest
/// visible wanted item starts seen-admiring only when it is loved
/// *and* within 3 blocks (`distanceToSqr < 9.0`). The sensor range
/// is 32 blocks, so without this gate a loved item 30 blocks away
/// started a 160t seen-admire that blocked hand-over
/// (`give_piglin` refuses while `seen_admire > 0`) for an item the
/// piglin had not reached. An already-running seen-admire is not
/// cleared by this gate: `admire_seen`'s reach-time stop logic
/// still owns ending it.
fn seen_admire_starts(nearest: Option<f64>, loved: bool) -> bool {
    loved && nearest.is_some_and(|d| d < 9.0)
}

/// The loved half of `seen_admire_starts` for the sensed
/// nearest drop, asking the loved tag only when the
/// distance half can still start seen-admiring:
/// `admire_seen_item` reads `loved` only through that
/// gate, so for no drop, a drop at or past 3 blocks, or a
/// NaN distance the answer is the gate's `false` without
/// the tag lookup the eager form paid per piglin per
/// brain tick whenever anything wanted was sensed in the
/// 32-block box. The distance test is
/// `seen_admire_starts`' own (its `loved` passed as
/// `true`), so the strict `< 9.0` boundary has one owner,
/// and the result equals
/// `seen_admire_starts(nearest.map(|(_, d)| d), loved(j))`
/// for every input.
fn seen_admire_loved(
    nearest: Option<(usize, f64)>,
    loved: impl FnOnce(usize) -> bool,
) -> bool {
    nearest.is_some_and(|(j, d)| seen_admire_starts(Some(d), true) && loved(j))
}

/// `StartAdmiringItemIfSeen` and the admire activity's stop behaviours, from the
/// distance squared to `NEAREST_VISIBLE_WANTED_ITEM` and whether that item is loved.
pub(crate) fn admire_seen_item<L: PiglinLevel + ?Sized>(
    l: &mut L,
    index: usize,
    nearest: Option<f64>,
    loved: bool,
) {
    let m = &mut l.parts().mobs[index];
    let holding = m
        .extra
        .slot_stack(OFFHAND)
        .is_some_and(horizon_items::equipment::is_present);
    // ADMIRING_ITEM remains present while the off hand is admired.
    if holding && m.extra.using_item > 0 {
        return;
    }
    let was_absent = m.extra.piglin.seen_admire == 0;
    m.extra
        .piglin
        .admire_seen(holding, nearest, seen_admire_starts(nearest, loved));
    // `admire_seen` starts the memory at Horizon's Java `ADMIRE`
    // (119t); a freshly started seen-admire runs the Bedrock 160t.
    if was_absent && m.extra.piglin.seen_admire == ADMIRE {
        m.extra.piglin.seen_admire = BEDROCK_ADMIRE_TICKS;
    }
}
/// `PiglinAi.holdInOffhand` and `admireGoldItem`: the piglin holds `stack`, the one item it
/// took (`split(1)` from the ground, `consumeAndReturn(1)` from a hand), with its components.
pub(crate) fn start_admiring<L: PiglinLevel + ?Sized>(l: &mut L, index: usize, stack: ItemStack) {
    // PiglinAi.holdInOffhand: what the off hand held is dropped, whole.
    if let Some(old) = occupied_stack(&l.mobs()[index], OFFHAND) {
        let m = &mut l.parts().mobs[index];
        m.extra.set_slot_stack(OFFHAND, None);
        set_slot_enchantments(m, OFFHAND, Vec::new());
        let at = [m.position.x, m.position.y, m.position.z];
        l.spawn_item_own(old, at, 10);
    }
    let m = &mut l.parts().mobs[index];
    // The memory is set again, for the item it holds now. A new
    // admire episode also clears any stale `hit_stop` from the
    // previous one: that flag bars only the barter of the episode
    // a hit interrupted, so inheriting it here would silently
    // swallow this episode's barter in `finish_admiring`. (The
    // hand-over caller used to patch this up after `give_piglin`;
    // the ground-pickup entry into this function had no such
    // patch, so the clear belongs here, with the episode start.)
    m.extra.piglin.seen_admire = 0;
    m.extra.piglin.hit_stop = false;
    horizon_client::mobs::piglin::hold_in_offhand(m, stack);
    // Bedrock admire is 160t, not Horizon's Java `ADMIRE` (119t).
    m.extra.using_item = BEDROCK_ADMIRE_TICKS;
    m.extra.point = None;
    m.nav_stop();
    // The admiring grunt is `PiglinAi.updateActivity`'s: `piglin::brain_step`
    // plays it when the activity changes.
}
/// `give_piglin`'s last two bars, cheapest first: only
/// currency is accepted from the hand, so a non-currency
/// stack is refused on that tag alone and the
/// pending-finish gate — the off-hand loved lookup and,
/// when a finish could be pending, the shield component
/// read — is asked only for currency that could actually
/// be accepted. The answer is the two bars' `||` in
/// either order.
fn give_barred(currency: bool, finish_pending: impl FnOnce() -> bool) -> bool {
    !currency || finish_pending()
}

/// `PiglinAi.mobInteract`: hand a piglin the held `stack` (`canAdmire`: only
/// piglin currency is accepted from the hand; other loved items are passed over).
pub(crate) fn give_piglin<L: PiglinLevel + ?Sized>(l: &mut L, index: usize, stack: &ItemStack) -> bool {
    let m = &l.mobs()[index];
    if m.species() != Species::Piglin
        || m.is_baby()
        || m.extra.using_item > 0
        || m.extra.piglin.seen_admire > 0
        || m.extra.piglin.admire_disabled > 0
        // Ended episode not yet finished (hit-stopped or
        // expired): accepting now would drop its currency
        // whole instead of bartering/consuming it (see
        // `admire_finish_pending`); asked only for
        // currency (see `give_barred`).
        || give_barred(l.piglin_currency(stack), || piglin_finish_pending(l, m))
    {
        return false;
    }
    l.start_admiring(
        index,
        ItemStack {
            count: 1,
            ..stack.clone()
        },
    );
    true
}
/// `PiglinAi.stopHoldingOffHandItem`, when the admiring ran out or a hit
/// stopped it (`piglin::stop_admiring`, which bars the barter). An adult
/// barters currency after admiring it, loses it to a hit, and equips or keeps
/// anything else. Babies equip the admired item, or hold it in the main hand
/// after stashing or throwing the old item. An empty off hand (a second stop
/// of the same hit) does nothing.
pub fn finish_admiring<L: PiglinLevel + ?Sized>(l: &mut L, mob: u32) {
    let Some(i) = l.mobs().iter().position(|m| m.id == mob) else {
        return;
    };
    let Some(stack) = occupied_stack(&l.mobs()[i], OFFHAND) else {
        // A stored EMPTY off hand finishes nothing (and
        // consumes no `hit_stop`), but clear it so the
        // bridge syncs an empty off hand instead of
        // calling this every tick and barring hand-over
        // as a pending finish. Presence is borrowed:
        // `item_stack` would clone the stored EMPTY stack
        // and merge its gear overlay just to answer it.
        if l.mobs()[i].extra.slot_stack(OFFHAND).is_some() {
            let m = &mut l.parts().mobs[i];
            m.extra.set_slot_stack(OFFHAND, None);
            set_slot_enchantments(m, OFFHAND, Vec::new());
        }
        return;
    };
    if stack_blocks_attacks(&stack, l.res_items().get(&*stack.item)) {
        return;
    }
    // Consume `hit_stop` only once this call actually finishes an
    // episode: the shield / empty-off-hand returns above finish
    // nothing, and clearing the flag there would un-bar a barter
    // a hit had already barred.
    let barter = !std::mem::take(&mut l.parts().mobs[i].extra.piglin.hit_stop);
    let m = &mut l.parts().mobs[i];
    m.extra.set_slot_stack(OFFHAND, None);
    set_slot_enchantments(m, OFFHAND, Vec::new());
    if l.mobs()[i].is_baby() {
        if !l.piglin_equip(i, &stack) {
            if let Some(old) = occupied_stack(&l.mobs()[i], 0) {
                if l.piglin_loved(&old.item) {
                    l.piglin_stash(i, old);
                } else {
                    l.piglin_throw_items(i, vec![old]);
                }
            }
            // One item goes into the main hand and the rest of
            // a multi-count admired stack is kept in the
            // inventory, as in `piglin_equip`: the Bedrock main
            // hand syncs back as an item id with no count, so
            // putting the stack in whole lost every item past
            // the first on the next bridge rebuild.
            let (one, remainder) = equip_split(&stack);
            let m = &mut l.parts().mobs[i];
            set_item_stack(m, 0, one);
            set_drop_chance(m, 0, 2.0);
            m.persistent = true;
            if let Some(remainder) = remainder {
                l.piglin_stash(i, remainder);
            }
        }
        return;
    }
    if !l.piglin_currency(&stack) {
        l.piglin_keep(i, stack);
        return;
    }
    if !barter {
        return;
    }
    let items = l.piglin_barter_items();
    l.piglin_throw_items(i, items);
}
/// The random spot `PiglinAi.throwItems` throws toward when no
/// player qualifies: `position().add(nextFloat * 8 - 4, 1.0,
/// nextFloat * 8 - 4)`, then `throwItemsTowardPos` elevates it
/// by another 1.0 — so the throw target sits 2 blocks above the
/// piglin's feet, the same elevation convention the seam's
/// player target already carries (feet + 1). The
/// `putInInventory` overflow in `piglin_stash` takes this
/// same spot: it is a `throwItems` remainder, not a direct
/// `BehaviorUtils.throwItem` at +1.
fn random_throw_target(at: Vec3, rx: f32, rz: f32) -> [f64; 3] {
    [
        at.x + f64::from(rx * 8.0 - 4.0),
        at.y + 2.0,
        at.z + f64::from(rz * 8.0 - 4.0),
    ]
}

/// `PiglinAi.throwItems`: barters, a baby's unwanted main-hand
/// item, and the `putInInventory` overflow all use the same
/// player-directed throw.
pub(crate) fn piglin_throw_items<L: PiglinLevel + ?Sized>(l: &mut L, i: usize, items: Vec<ItemStack>) {
    if items.is_empty() {
        return;
    }
    // `PiglinAi.throwItemsTowardPos` swings the off hand once before the
    // throws, so the barters leave the hand the piglin admires them in.
    l.parts().mobs[i].swing_hand_modified(true, SwingAnimation::DEFAULT);
    let at = l.mobs()[i].position;
    // One target for the whole throw: `throwItems` picks the
    // player (or the one random spot) once and
    // `throwItemsTowardPos` throws every stack toward it.
    // Re-rolling the random spot per stack scattered a
    // multi-stack barter in different directions, and at
    // feet + 1 instead of the elevated feet + 2.
    let to = l.piglin_throw_target(at).unwrap_or_else(|| {
        let r = &mut l.parts().world.random;
        random_throw_target(at, r.next_float(), r.next_float())
    });
    for stack in items {
        l.piglin_throw(i, to, stack);
    }
}

/// The decision of `Piglin.canReplaceCurrentItem` once both stacks are known.
/// The piglin override answers a wanted/unwanted mismatch itself
/// and only delegates to `Mob.canReplaceCurrentItem` when both or
/// neither are wanted, so `PREVENT_ARMOR_CHANGE` (checked in the
/// delegate) never bars a wanted piece from replacing a
/// binding-cursed unwanted one. Checking the curse first here
/// kept e.g. a cursed iron helmet on against a loved gold one.
/// The `getPreferredWeaponType` pair `Mob.canReplaceCurrentItem`
/// compares in the main hand: always present for a piglin,
/// baby or adult (see `piglin_can_replace`).
fn preferred_weapon_pair(new_in_tag: bool, current_in_tag: bool) -> Option<(bool, bool)> {
    Some((new_in_tag, current_in_tag))
}

/// The mismatch half of that decision, asking for the
/// `Mob` delegate's answer only when both or neither piece
/// is wanted: `piglin_can_replace` draws the delegate's
/// inputs (both stacks' facts, the preferred-weapon pair)
/// inside `mob_decide`, so a mismatch never pays for them.
fn piglin_replace_lazy(
    new_wanted: bool,
    current_wanted: bool,
    mob_decide: impl FnOnce() -> bool,
) -> bool {
    if new_wanted != current_wanted {
        return new_wanted;
    }
    mob_decide()
}

fn piglin_replace(
    new_wanted: bool,
    current_wanted: bool,
    new: &equip::Facts,
    worn: &equip::Facts,
    slot: Slot,
    preferred: Option<(bool, bool)>,
) -> bool {
    piglin_replace_lazy(new_wanted, current_wanted, || {
        equip::can_replace_current_item(new, Some(worn), slot, preferred)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn armor(points: f64, binding: bool) -> equip::Facts {
        equip::Facts {
            armor: points,
            armor_toughness: 0.0,
            attack_damage: 0.0,
            enchantments: 0,
            damage: 0,
            custom_name: false,
            prevents_armor_change: binding,
        }
    }

    #[test]
    fn seen_admire_starts_only_for_loved_item_within_three_blocks() {
        assert!(seen_admire_starts(Some(0.0), true));
        assert!(seen_admire_starts(Some(8.99), true));
        // Boundary is strict (`distanceToSqr < 9.0`), and the
        // 32-block sensor range alone never starts it.
        assert!(!seen_admire_starts(Some(9.0), true));
        assert!(!seen_admire_starts(Some(81.0), true));
        assert!(!seen_admire_starts(Some(1023.0), true));
        assert!(!seen_admire_starts(None, true));
        assert!(!seen_admire_starts(Some(1.0), false));
        assert!(!seen_admire_starts(Some(f64::NAN), true));
        // The caller's loved tag is asked only inside
        // those 3 blocks: no drop, the strict boundary, a
        // farther sensed drop and a NaN distance all answer
        // the gate's `false` without the tag lookup.
        assert!(!seen_admire_loved(None, |_| panic!(
            "loved asked with no sensed drop"
        )));
        assert!(!seen_admire_loved(Some((3, 9.0)), |_| panic!(
            "loved asked at the 3-block boundary"
        )));
        assert!(!seen_admire_loved(Some((3, 1023.0)), |_| panic!(
            "loved asked for a farther sensed drop"
        )));
        assert!(!seen_admire_loved(Some((3, f64::NAN)), |_| panic!(
            "loved asked for a NaN distance"
        )));
        // Inside 3 blocks the tag decides, asked of the
        // sensed drop itself, and the lazy form equals the
        // eager gate for every distance/loved pair.
        assert!(seen_admire_loved(Some((3, 8.99)), |j| j == 3));
        assert!(!seen_admire_loved(Some((3, 0.0)), |_| false));
        for d in [0.0, 8.99, 9.0, 81.0, f64::NAN, f64::INFINITY] {
            for loved in [false, true] {
                assert_eq!(
                    seen_admire_loved(Some((0, d)), |_| loved),
                    seen_admire_starts(Some(d), loved),
                    "d={d} loved={loved}"
                );
            }
        }
    }

    #[test]
    fn random_throw_target_is_elevated_twice() {
        // No-player barter spot: the random offset is +-4 on
        // x/z, and the target is feet + 2 (throwItems' +1 spot
        // elevated again by throwItemsTowardPos), not feet + 1.
        let at = Vec3::new(10.0, 64.0, -3.0);
        assert_eq!(random_throw_target(at, 0.5, 0.5), [10.0, 66.0, -3.0]);
        assert_eq!(random_throw_target(at, 0.0, 0.25), [6.0, 66.0, -5.0]);
        assert_eq!(random_throw_target(at, 0.75, 0.0), [12.0, 66.0, -7.0]);
    }

    #[test]
    fn inventory_add_returns_only_the_overflow_to_throw() {
        // Eight full slots: the whole stack is the
        // `putInInventory` remainder `throwItems` throws.
        let mut full: Vec<ItemStack> = (0..8)
            .map(|_| ItemStack::new("minecraft:stone", 64))
            .collect();
        let overflow = inventory_add(
            &mut full,
            ItemStack::new("minecraft:gold_nugget", 5),
            64,
        );
        assert_eq!(overflow.map(|s| s.count), Some(5));
        assert_eq!(full.len(), 8);
        // A partial merge into a full inventory throws only
        // what the merge could not take (60 + 4 of 10).
        let mut nearly = full;
        nearly[0] = ItemStack::new("minecraft:gold_nugget", 60);
        let overflow = inventory_add(
            &mut nearly,
            ItemStack::new("minecraft:gold_nugget", 10),
            64,
        );
        assert_eq!(overflow.map(|s| s.count), Some(6));
        assert_eq!(nearly[0].count, 64);
        // What fits — merged, or split into an empty slot —
        // leaves nothing to throw.
        let mut room = vec![ItemStack::new("minecraft:gold_nugget", 60)];
        assert!(inventory_add(
            &mut room,
            ItemStack::new("minecraft:gold_nugget", 10),
            64,
        )
        .is_none());
        assert_eq!(
            room.iter().map(|s| s.count).collect::<Vec<_>>(),
            [64, 6]
        );
    }

    #[test]
    fn stored_empty_inventory_entry_is_a_free_slot() {
        // Eight entries, one of them stored EMPTY (air): the
        // container still has a free slot, so `canAddItem`
        // answers true — without drawing the merge limit —
        // and `addItem` fills that entry in place instead of
        // overflowing to the throw.
        let mut full: Vec<ItemStack> = (0..8)
            .map(|_| ItemStack::new("minecraft:stone", 64))
            .collect();
        let nuggets = ItemStack::new("minecraft:gold_nugget", 5);
        assert!(!inventory_can_add(&full, &nuggets, || 64));
        full[3] = ItemStack::new("minecraft:air", 1);
        assert!(inventory_can_add(&full, &nuggets, || -> u32 {
            panic!("free slot needs no merge limit")
        }));
        assert!(inventory_add(&mut full, nuggets.clone(), 64).is_none());
        assert_eq!(full.len(), 8);
        assert_eq!(&*full[3].item, "minecraft:gold_nugget");
        assert_eq!(full[3].count, 5);
        // A count-0 entry is replaced whole, not merged
        // into: its damage does not ride onto the filled
        // stack. Below eight entries it is likewise reused,
        // so phantom air never accumulates toward eight.
        let mut damaged = ItemStack::new("minecraft:gold_nugget", 0);
        damaged.damage = 5;
        let mut sparse = vec![ItemStack::new("minecraft:stone", 64), damaged];
        assert!(inventory_add(&mut sparse, nuggets.clone(), 64).is_none());
        assert_eq!(sparse.len(), 2);
        assert_eq!(sparse[1].count, 5);
        assert_eq!(sparse[1].damage, 0);
        // A stack too big for one slot splits across two
        // stored EMPTY entries at the stack's own limit.
        let mut two_free: Vec<ItemStack> = (0..8)
            .map(|i| {
                if i % 3 == 0 {
                    ItemStack::new("air", 1)
                } else {
                    ItemStack::new("minecraft:stone", 64)
                }
            })
            .collect();
        assert!(inventory_add(
            &mut two_free,
            ItemStack::new("minecraft:gold_nugget", 20),
            16,
        )
        .is_none());
        assert_eq!(two_free[0].count, 16);
        assert_eq!(two_free[3].count, 4);
        // Merge room still answers true, a full same-type
        // slot does not, and a foreign namespace's air is a
        // real item occupying its slot, not a free one.
        let mut mergeable: Vec<ItemStack> = (0..8)
            .map(|_| ItemStack::new("minecraft:stone", 64))
            .collect();
        mergeable[0] = ItemStack::new("minecraft:gold_nugget", 60);
        assert!(inventory_can_add(&mergeable, &nuggets, || 64));
        mergeable[0].count = 64;
        assert!(!inventory_can_add(&mergeable, &nuggets, || 64));
        mergeable[0] = ItemStack::new("foo:air", 64);
        assert!(!inventory_can_add(&mergeable, &nuggets, || 64));
        assert_eq!(
            inventory_add(&mut mergeable, nuggets, 64).map(|s| s.count),
            Some(5)
        );
        // An EMPTY entry before a mergeable slot does not
        // steal the stack: merging completes first (the
        // recorded empties fill only what the merge left),
        // in slot order.
        let mut empty_first: Vec<ItemStack> = (0..8)
            .map(|_| ItemStack::new("minecraft:stone", 64))
            .collect();
        empty_first[0] = ItemStack::new("minecraft:air", 1);
        empty_first[1] = ItemStack::new("minecraft:gold_nugget", 60);
        assert!(inventory_add(
            &mut empty_first,
            ItemStack::new("minecraft:gold_nugget", 4),
            64,
        )
        .is_none());
        assert_eq!(&*empty_first[0].item, "minecraft:air");
        assert_eq!(empty_first[1].count, 64);
        assert!(inventory_add(
            &mut empty_first,
            ItemStack::new("minecraft:gold_nugget", 10),
            64,
        )
        .is_none());
        assert_eq!(&*empty_first[0].item, "minecraft:gold_nugget");
        assert_eq!(empty_first[0].count, 10);
        // Past the recorded mask's 64 slots a longer
        // inventory still fills its EMPTY entries.
        let mut long: Vec<ItemStack> = (0..70)
            .map(|_| ItemStack::new("minecraft:stone", 64))
            .collect();
        long[69] = ItemStack::new("minecraft:air", 1);
        assert!(inventory_add(
            &mut long,
            ItemStack::new("minecraft:gold_nugget", 5),
            64,
        )
        .is_none());
        assert_eq!(&*long[69].item, "minecraft:gold_nugget");
        assert_eq!(long[69].count, 5);
    }

    #[test]
    fn gold_nugget_is_loved_but_never_admired_on_pickup() {
        // `PiglinAi.pickUpItem` stashes the whole nugget stack
        // before the loved branch, so it starts no episode
        // and cannot drop a currency being admired — and
        // the loved tag is not even asked for a nugget.
        assert!(!admires_on_pickup(
            is_gold_nugget("minecraft:gold_nugget"),
            || panic!("loved asked for a nugget")
        ));
        // The bare / `:path` spellings the loved tag already
        // answers for are the same nugget, so they are
        // stashed whole too; a foreign namespace is not.
        assert!(!admires_on_pickup(is_gold_nugget("gold_nugget"), || {
            panic!("loved asked for a nugget")
        }));
        assert!(!admires_on_pickup(is_gold_nugget(":gold_nugget"), || {
            panic!("loved asked for a nugget")
        }));
        assert!(is_gold_nugget("minecraft:gold_nugget"));
        assert!(is_gold_nugget("gold_nugget"));
        assert!(is_gold_nugget(":gold_nugget"));
        assert!(!is_gold_nugget("custom:gold_nugget"));
        // The suffix reject answers exactly as the parse
        // does: a longer path ending in the nugget's name
        // (a suffix lookalike, still parsed), a name the
        // suffix does not end, an invalid namespace, and
        // ids shorter than the suffix are all not nuggets.
        assert!(!is_gold_nugget("minecraft:xgold_nugget"));
        assert!(!is_gold_nugget("minecraft:dir/gold_nugget"));
        assert!(!is_gold_nugget("minecraft:gold_nuggetx"));
        assert!(!is_gold_nugget("Minecraft:gold_nugget"));
        assert!(!is_gold_nugget("gold"));
        assert!(!is_gold_nugget(""));
        assert!(admires_on_pickup(
            is_gold_nugget("custom:gold_nugget"),
            || true
        ));
        // Other loved items (currency included) still admire;
        // an unloved item never does.
        assert!(admires_on_pickup(
            is_gold_nugget("minecraft:gold_ingot"),
            || true
        ));
        assert!(admires_on_pickup(
            is_gold_nugget("minecraft:gold_block"),
            || true
        ));
        assert!(!admires_on_pickup(is_gold_nugget("minecraft:stone"), || {
            false
        }));
    }

    #[test]
    fn give_barred_reads_currency_before_the_pending_finish_gate() {
        // Same answer as the eager two bars for every
        // input combination.
        for currency in [false, true] {
            for finish_pending in [false, true] {
                assert_eq!(
                    give_barred(currency, || finish_pending),
                    !currency || finish_pending,
                    "currency={currency} finish_pending={finish_pending}"
                );
            }
        }
        // A non-currency hand-over is refused without
        // asking the pending-finish gate at all.
        assert!(give_barred(false, || panic!(
            "pending-finish gate asked for a non-currency hand-over"
        )));
        // Currency is barred exactly when a finish is
        // pending, and accepted (by these two bars) when
        // none is.
        assert!(give_barred(true, || true));
        assert!(!give_barred(true, || false));
    }

    #[test]
    fn admire_disabled_bars_pickup_without_a_target() {
        // The whole `ADMIRING_DISABLED` window bars pickup,
        // including after the target that set it is gone:
        // the gate reads the timer alone, as `give_piglin`
        // and seen-admiring do.
        assert!(admire_disabled_blocks_pickup(1));
        assert!(admire_disabled_blocks_pickup(400));
        // Expired (or never set) timers bar nothing.
        assert!(!admire_disabled_blocks_pickup(0));
        assert!(!admire_disabled_blocks_pickup(-1));
    }

    #[test]
    fn pickup_barred_reads_the_timer_before_the_tags() {
        // While `ADMIRING_DISABLED` runs, nothing is wanted
        // and the baby/repellent tag lookups are not asked.
        assert!(pickup_barred(1, || panic!("tags asked while admire disabled")));
        assert!(pickup_barred(400, || panic!("tags asked while admire disabled")));
        // Timer expired: the tag answer decides, either way.
        assert!(pickup_barred(0, || true));
        assert!(!pickup_barred(0, || false));
        assert!(!pickup_barred(-1, || false));
    }

    #[test]
    fn wants_tail_asks_only_the_branch_that_decides() {
        // Same answer as the eager branch order for every
        // input combination.
        for bits in 0..256u32 {
            let b = |i: u32| bits >> i & 1 == 1;
            let (currency, nugget, food, loved, holds, eaten, space, gear) =
                (b(0), b(1), b(2), b(3), b(4), b(5), b(6), b(7));
            let eager = if currency {
                !holds
            } else if nugget {
                space
            } else if food {
                !eaten && space
            } else if loved {
                !holds && space
            } else {
                gear
            };
            assert_eq!(
                wants_tail(
                    currency,
                    || nugget,
                    || food,
                    || loved,
                    || holds,
                    || eaten,
                    || space,
                    || gear,
                ),
                eager,
                "bits={bits:08b}"
            );
        }
        // Currency reads holds-loved and nothing else.
        assert!(!wants_tail(
            true,
            || panic!("nugget asked for currency"),
            || panic!("food asked for currency"),
            || panic!("loved asked for currency"),
            || true,
            || panic!("eaten asked for currency"),
            || panic!("space asked for currency"),
            || panic!("gear asked for currency"),
        ));
        assert!(wants_tail(
            true,
            || panic!("nugget asked for currency"),
            || panic!("food asked for currency"),
            || panic!("loved asked for currency"),
            || false,
            || panic!("eaten asked for currency"),
            || panic!("space asked for currency"),
            || panic!("gear asked for currency"),
        ));
        // A nugget is wanted on inventory room alone:
        // holds-loved (the off-hand tag lookup) is not paid.
        assert!(wants_tail(
            false,
            || true,
            || panic!("food asked for a nugget"),
            || panic!("loved asked for a nugget"),
            || panic!("holds-loved asked for a nugget"),
            || panic!("eaten asked for a nugget"),
            || true,
            || panic!("gear asked for a nugget"),
        ));
        // Just-eaten food is refused without the inventory
        // scan, and food outranks loved/holds-loved.
        assert!(!wants_tail(
            false,
            || false,
            || true,
            || panic!("loved asked for food"),
            || panic!("holds-loved asked for food"),
            || true,
            || panic!("space asked for just-eaten food"),
            || panic!("gear asked for food"),
        ));
        // A loved item while one is held is refused without
        // the inventory scan.
        assert!(!wants_tail(
            false,
            || false,
            || false,
            || true,
            || true,
            || panic!("eaten asked for a loved item"),
            || panic!("space asked while holding loved"),
            || panic!("gear asked for a loved item"),
        ));
        // Gear never asks holds-loved, just-eaten or
        // inventory room.
        assert!(wants_tail(
            false,
            || false,
            || false,
            || false,
            || panic!("holds-loved asked for gear"),
            || panic!("eaten asked for gear"),
            || panic!("space asked for gear"),
            || true,
        ));
    }

    #[test]
    fn negative_pickup_delay_is_ready_to_take() {
        // `hasPickUpDelay` is `pickupDelay > 0`, so zero and
        // negative counters are both takeable in reach; only a
        // positive delay (including the infinite 32767) waits.
        assert!(pickup_ready(-32768));
        assert!(pickup_ready(-1));
        assert!(pickup_ready(0));
        assert!(!pickup_ready(1));
        assert!(!pickup_ready(32767));
    }

    #[test]
    fn reach_eligible_asks_delay_and_box_before_the_presence_parse() {
        // Same answer as the eager conjunction for every
        // input combination.
        for health in [0, 1] {
            for delay in [-1, 0, 1] {
                for bits in 0..8u32 {
                    let (in_reach, present, wanted) =
                        (bits & 1 == 1, bits & 2 == 2, bits & 4 == 4);
                    assert_eq!(
                        reach_eligible(health, delay, || in_reach, || present, || wanted),
                        health > 0
                            && present
                            && pickup_ready(delay)
                            && in_reach
                            && wanted,
                        "health={health} delay={delay} bits={bits:03b}"
                    );
                }
            }
        }
        // A dead, delayed or out-of-reach drop pays neither
        // the presence identifier parse nor the wanted test.
        assert!(!reach_eligible(
            0,
            0,
            || panic!("box asked for a dead drop"),
            || panic!("presence asked for a dead drop"),
            || panic!("wanted asked for a dead drop"),
        ));
        assert!(!reach_eligible(
            1,
            10,
            || panic!("box asked for a delayed drop"),
            || panic!("presence asked for a delayed drop"),
            || panic!("wanted asked for a delayed drop"),
        ));
        assert!(!reach_eligible(
            1,
            0,
            || false,
            || panic!("presence asked out of reach"),
            || panic!("wanted asked out of reach"),
        ));
        // An EMPTY stack in reach is refused without the
        // wanted test; a present one is decided by it.
        assert!(!reach_eligible(
            1,
            -1,
            || true,
            || false,
            || panic!("wanted asked for an EMPTY stack"),
        ));
        assert!(reach_eligible(1, 0, || true, || true, || true));
        assert!(!reach_eligible(1, 0, || true, || true, || false));
    }

    #[test]
    fn nearest_wanted_keeps_first_of_equal_distance() {
        // Entity order wins ties, as the Java stream min does.
        assert_eq!(
            nearest_visible_wanted([(2, 25.0), (5, 25.0), (7, 36.0)].into_iter(), |_| true),
            Some((2, 25.0))
        );
        assert_eq!(
            nearest_visible_wanted([(2, 36.0), (5, 25.0)].into_iter(), |_| true),
            Some((5, 25.0))
        );
        assert_eq!(nearest_visible_wanted([].into_iter(), |_| true), None);
        // An occluded/unwanted nearer drop is not the pick:
        // the next farther visible wanted drop is.
        assert_eq!(
            nearest_visible_wanted([(2, 4.0), (5, 25.0), (7, 36.0)].into_iter(), |j| j != 2),
            Some((5, 25.0))
        );
        assert_eq!(
            nearest_visible_wanted([(2, 4.0), (5, 25.0)].into_iter(), |_| false),
            None
        );
    }

    #[test]
    fn nearest_wanted_skips_predicate_for_drops_that_cannot_win() {
        // The wanted/line-of-sight predicate is the expensive
        // part (tag lookups plus a sight raycast); a drop that
        // cannot beat the best visible wanted drop so far —
        // farther, equidistant but later, or NaN against a
        // finite best — must not be asked at all.
        let asked = std::cell::Cell::new(0);
        let pick = nearest_visible_wanted(
            [
                (0, 25.0),
                (1, 25.0),
                (2, 36.0),
                (3, f64::NAN),
                (4, f64::INFINITY),
            ]
            .into_iter(),
            |_| {
                asked.set(asked.get() + 1);
                true
            },
        );
        assert_eq!(pick, Some((0, 25.0)));
        assert_eq!(asked.get(), 1);
        // A nearer drop arriving later is still asked, and
        // once it wins the farther remainder is skipped.
        let asked = std::cell::Cell::new(0);
        let pick = nearest_visible_wanted(
            [(0, 36.0), (1, 25.0), (2, 30.0), (3, 25.0)].into_iter(),
            |_| {
                asked.set(asked.get() + 1);
                true
            },
        );
        assert_eq!(pick, Some((1, 25.0)));
        assert_eq!(asked.get(), 2);
        // Until one passes, every candidate is asked: an
        // occluded nearer drop spares nothing.
        let asked = std::cell::Cell::new(0);
        let pick = nearest_visible_wanted([(0, 4.0), (1, 9.0), (2, 16.0)].into_iter(), |j| {
            asked.set(asked.get() + 1);
            j == 2
        });
        assert_eq!(pick, Some((2, 16.0)));
        assert_eq!(asked.get(), 3);
    }

    #[test]
    fn wanted_walk_starts_only_strictly_within_nine_blocks() {
        assert!(wanted_walk_starts(0.0));
        assert!(wanted_walk_starts(80.99));
        // `closerThan(piglin, 9.0)` is strict.
        assert!(!wanted_walk_starts(81.0));
        assert!(!wanted_walk_starts(100.0));
        assert!(!wanted_walk_starts(f64::NAN));
    }

    #[test]
    fn equip_split_keeps_the_remainder() {
        let stack = ItemStack {
            item: "minecraft:gold_block".into(),
            count: 5,
            damage: 0,
            extra: None,
            stack_id: Default::default(),
        };
        let (one, remainder) = equip_split(&stack);
        assert_eq!(one.count, 1);
        assert_eq!(remainder.map(|r| r.count), Some(4));
        let (one, remainder) = equip_split(&ItemStack {
            count: 1,
            ..stack
        });
        assert_eq!(one.count, 1);
        assert!(remainder.is_none());
    }

    #[test]
    fn equip_drop_roll_is_drawn_only_against_a_present_old_stack() {
        // Empty slot: no drop and — Horizon's `old.is_some()
        // && next_float()` in both `piglin_equip` and
        // `mob_looting::equip_item_if_possible`, vanilla's
        // `!current.isEmpty() && …nextFloat()` — no roll is
        // drawn at all, however high the chance, so the
        // mob's random sequence is not shifted for the next
        // replace.
        assert!(!equip_drop_old(false, 2.0, || panic!(
            "roll drawn into an empty slot"
        )));
        assert!(!equip_drop_old(false, 0.0, || panic!(
            "roll drawn into an empty slot"
        )));
        // Present old stack: `max(roll - 0.1, 0) < chance`,
        // strict: rolls at or below 0.1 floor to 0, and
        // 0.6 - 0.1 is not below 0.5.
        assert!(equip_drop_old(true, 0.085, || 0.05));
        assert!(equip_drop_old(true, 0.5, || 0.59));
        assert!(!equip_drop_old(true, 0.5, || 0.6));
        assert!(!equip_drop_old(true, 0.0, || 0.0));
        assert!(equip_drop_old(true, 2.0, || 0.99));
    }

    #[test]
    fn blocks_attacks_is_the_stacks_component_not_the_item_id() {
        use horizon_client::items::{BlocksAttacks, ItemInfo};
        use horizon_core::nbt::Tag;
        let empty = || Tag::compound([] as [(&str, Tag); 0]);
        let shield_info = ItemInfo {
            components: vec!["minecraft:blocks_attacks".into()],
            blocks_attacks: Some(BlocksAttacks {
                delay_seconds: 0.0,
                disable_scale: 1.0,
                reductions: Vec::new(),
                item_damage: (0.0, 0.0, 0.0),
                bypassed_by: None,
                block_sound: None,
                disabled_sound: None,
            }),
            ..Default::default()
        };
        // A plain shield keeps the off hand; a plain sword does not.
        let shield = ItemStack::new("minecraft:shield", 1);
        assert!(stack_blocks_attacks(&shield, Some(&shield_info)));
        let sword = ItemStack::new("minecraft:diamond_sword", 1);
        assert!(!stack_blocks_attacks(&sword, None));
        // A non-shield carrying the component is kept too.
        let mut ward_sword = sword;
        ward_sword
            .data_mut()
            .set_other("minecraft:blocks_attacks", Some(empty()));
        assert!(stack_blocks_attacks(&ward_sword, None));
        // A removal-patched shield finishes normally.
        let mut patched = shield;
        patched
            .data_mut()
            .set_other("!minecraft:blocks_attacks", Some(empty()));
        assert!(!stack_blocks_attacks(&patched, Some(&shield_info)));
    }

    #[test]
    fn equip_slot_is_the_stacks_equippable_component_not_the_catalog() {
        use horizon_client::items::ItemInfo;
        use horizon_core::nbt::Tag;
        use horizon_items::equipment::{HEAD, MAINHAND, OFFHAND};
        let mut items = Items::for_tests(std::collections::HashMap::new());
        std::sync::Arc::make_mut(&mut items.items).insert(
            "minecraft:golden_helmet".into(),
            ItemInfo {
                equip_slot: Some("head".into()),
                ..Default::default()
            },
        );
        // Plain stacks answer their catalog slot (or the main
        // hand when the catalog item has none).
        let helmet = ItemStack::new("minecraft:golden_helmet", 1);
        assert_eq!(stack_equip_slot(&items, &helmet), HEAD);
        let sword = ItemStack::new("minecraft:golden_sword", 1);
        assert_eq!(stack_equip_slot(&items, &sword), MAINHAND);
        // A removal-patched helmet has no equippable component
        // left, so it is held in the main hand, not worn.
        let mut patched = helmet;
        patched.data_mut().set_other(
            "!minecraft:equippable",
            Some(Tag::compound([] as [(&str, Tag); 0])),
        );
        assert_eq!(stack_equip_slot(&items, &patched), MAINHAND);
        // An equippable-patched sword goes to its patched slot.
        let mut ward_sword = sword;
        ward_sword.data_mut().set_other(
            "minecraft:equippable",
            Some(Tag::compound([("slot", Tag::String("head".into()))])),
        );
        assert_eq!(stack_equip_slot(&items, &ward_sword), HEAD);
        ward_sword.data_mut().set_other(
            "minecraft:equippable",
            Some(Tag::compound([("slot", Tag::String("offhand".into()))])),
        );
        assert_eq!(stack_equip_slot(&items, &ward_sword), OFFHAND);
    }

    #[test]
    fn equip_refuses_what_is_equippable_in_slot_refuses() {
        use horizon_client::items::ItemInfo;
        use horizon_items::equipment::{HEAD, MAINHAND};
        let mut items = Items::for_tests(std::collections::HashMap::new());
        let catalog = std::sync::Arc::make_mut(&mut items.items);
        // Golden horse armour: body slot, horses only — the
        // admired stack a piglin used to end up holding in
        // its main hand.
        catalog.insert(
            "minecraft:golden_horse_armor".into(),
            ItemInfo {
                equip_slot: Some("body".into()),
                equip_allowed: Some(["minecraft:horse".to_string()].into()),
                ..Default::default()
            },
        );
        catalog.insert(
            "minecraft:saddle".into(),
            ItemInfo {
                equip_slot: Some("saddle".into()),
                ..Default::default()
            },
        );
        // A head piece whose allowed entities do not name
        // the piglin.
        catalog.insert(
            "minecraft:carved_pumpkin".into(),
            ItemInfo {
                equip_slot: Some("head".into()),
                equip_allowed: Some(["minecraft:zombie".to_string()].into()),
                ..Default::default()
            },
        );
        catalog.insert(
            "minecraft:golden_helmet".into(),
            ItemInfo {
                equip_slot: Some("head".into()),
                ..Default::default()
            },
        );
        let piglin = "minecraft:piglin";
        // `mob_looting::equip_item_if_possible` refuses both
        // the not-allowed stack and the body/saddle slot;
        // the piglin equip now refuses the same, so
        // `piglin_keep` stashes the stack whole instead.
        assert_eq!(
            piglin_equip_slot(
                &items,
                &ItemStack::new("minecraft:golden_horse_armor", 1),
                piglin
            ),
            None
        );
        // Even a mob the component allows gets no body
        // slot: there is no Bedrock home for it.
        assert_eq!(
            piglin_equip_slot(
                &items,
                &ItemStack::new("minecraft:golden_horse_armor", 1),
                "minecraft:horse"
            ),
            None
        );
        assert_eq!(
            piglin_equip_slot(&items, &ItemStack::new("minecraft:saddle", 1), piglin),
            None
        );
        assert_eq!(
            piglin_equip_slot(
                &items,
                &ItemStack::new("minecraft:carved_pumpkin", 1),
                piglin
            ),
            None
        );
        // Allowed armour and a plain hand item still equip
        // where they did before.
        assert_eq!(
            piglin_equip_slot(
                &items,
                &ItemStack::new("minecraft:golden_helmet", 1),
                piglin
            ),
            Some(HEAD)
        );
        assert_eq!(
            piglin_equip_slot(
                &items,
                &ItemStack::new("minecraft:golden_sword", 1),
                piglin
            ),
            Some(MAINHAND)
        );
    }

    #[test]
    fn inventory_limit_is_the_stacks_max_stack_size_not_the_catalog() {
        use horizon_core::nbt::Tag;
        // Plain stack: the catalog size stands.
        let plain = ItemStack::new("minecraft:gold_nugget", 1);
        assert_eq!(stack_max_stack(&plain, 64), 64);
        assert_eq!(stack_max_stack(&plain, 16), 16);
        // A patched `max_stack_size` beats the catalog, so the
        // stash merges/splits at 16 instead of overfilling to 64.
        let mut patched = plain.clone();
        patched
            .data_mut()
            .set_other("minecraft:max_stack_size", Some(Tag::Int(16)));
        assert_eq!(stack_max_stack(&patched, 64), 16);
        // A removal patch reads as vanilla's default of 1.
        let mut removed = plain.clone();
        removed.data_mut().set_other(
            "!minecraft:max_stack_size",
            Some(Tag::compound([] as [(&str, Tag); 0])),
        );
        assert_eq!(stack_max_stack(&removed, 64), 1);
        // The container caps a raised component at 64, and a
        // zero catalog size floors at 1 (no zero-count slots).
        let mut raised = plain;
        raised
            .data_mut()
            .set_other("minecraft:max_stack_size", Some(Tag::Int(99)));
        assert_eq!(stack_max_stack(&raised, 64), 64);
        assert_eq!(stack_max_stack(&ItemStack::new("minecraft:stone", 1), 0), 1);
    }

    #[test]
    fn hit_stopped_finish_pending_only_while_holding_non_shield() {
        // Barred stack still in the off hand, finish not run.
        assert!(admire_finish_pending(true, true, false, false));
        // Expired episode: loved stack still held, no hit —
        // its finish (barter/keep) is equally pending.
        assert!(admire_finish_pending(false, true, true, false));
        // A kept non-loved stack is not an episode, and an
        // empty off hand has nothing pending.
        assert!(!admire_finish_pending(false, true, false, false));
        assert!(!admire_finish_pending(true, false, true, false));
        assert!(!admire_finish_pending(false, false, false, false));
        // Shield: finish returns early and never consumes
        // `hit_stop`, so it must not bar hand-over forever.
        assert!(!admire_finish_pending(true, true, true, true));
        assert!(!admire_finish_pending(false, true, true, true));
    }

    #[test]
    fn finish_pending_asks_only_the_questions_that_can_matter() {
        // Same answer as the eager decision for every
        // input combination.
        for hit_stop in [false, true] {
            for holding in [false, true] {
                for loved in [false, true] {
                    for shield in [false, true] {
                        assert_eq!(
                            finish_pending_lazy(hit_stop, holding, || loved, || shield),
                            admire_finish_pending(hit_stop, holding, loved, shield),
                            "hit_stop={hit_stop} holding={holding} \
                             loved={loved} shield={shield}"
                        );
                    }
                }
            }
        }
        // An empty off hand asks neither question.
        assert!(!finish_pending_lazy(
            false,
            false,
            || panic!("loved asked for an empty off hand"),
            || panic!("shield asked for an empty off hand"),
        ));
        // Holding a non-loved stack with no hit (a kept
        // totem): no finish can be pending, so the shield
        // component is never read — the per-candidate
        // catalog lookup the eager form always paid.
        assert!(!finish_pending_lazy(
            false,
            true,
            || false,
            || panic!("shield asked when no finish can be pending"),
        ));
        // A hit-stopped episode never asks whether the
        // stack is loved; only the shield can still exempt
        // it.
        assert!(finish_pending_lazy(
            true,
            true,
            || panic!("loved asked for a hit-stopped episode"),
            || false,
        ));
        assert!(!finish_pending_lazy(
            true,
            true,
            || panic!("loved asked for a hit-stopped episode"),
            || true,
        ));
        // No hit: loved is asked, and a loved stack's
        // shield component decides.
        assert!(finish_pending_lazy(false, true, || true, || false));
        assert!(!finish_pending_lazy(false, true, || true, || true));
    }

    #[test]
    fn finish_pending_holds_loved_reuses_the_gates_loved_answer() {
        // Same pending answer as the eager decision for
        // every input combination, and the holds-loved
        // answer is settled exactly when the gate asked
        // (or the off hand is empty): `Some(holding &&
        // loved)`, unsettled only for a hit-stopped
        // episode still holding its stack.
        for hit_stop in [false, true] {
            for holding in [false, true] {
                for loved in [false, true] {
                    for shield in [false, true] {
                        let (pending, holds_loved) = finish_pending_holds_loved(
                            hit_stop,
                            holding,
                            || loved,
                            || shield,
                        );
                        assert_eq!(
                            pending,
                            admire_finish_pending(hit_stop, holding, loved, shield),
                            "hit_stop={hit_stop} holding={holding} \
                             loved={loved} shield={shield}"
                        );
                        assert_eq!(
                            holds_loved,
                            if hit_stop && holding {
                                None
                            } else {
                                Some(holding && loved)
                            },
                            "hit_stop={hit_stop} holding={holding} \
                             loved={loved} shield={shield}"
                        );
                    }
                }
            }
        }
        // Holding a non-loved stack (a kept totem): the
        // gate's one loved answer is the branch tail's
        // holds-loved, so the off-hand tag is not re-asked
        // for a currency/loved candidate.
        let mut loved_asks = 0;
        let (pending, holds_loved) = finish_pending_holds_loved(
            false,
            true,
            || {
                loved_asks += 1;
                false
            },
            || panic!("shield asked when no finish can be pending"),
        );
        assert!(!pending);
        assert_eq!(holds_loved, Some(false));
        assert_eq!(loved_asks, 1);
        // An empty off hand settles holds-loved asking
        // nothing; a hit-stopped episode leaves it
        // unsettled, still asking nothing about loved.
        assert_eq!(
            finish_pending_holds_loved(
                false,
                false,
                || panic!("loved asked for an empty off hand"),
                || panic!("shield asked for an empty off hand"),
            ),
            (false, Some(false))
        );
        assert_eq!(
            finish_pending_holds_loved(
                true,
                true,
                || panic!("loved asked for a hit-stopped episode"),
                || false,
            ),
            (true, None)
        );
    }

    #[test]
    fn better_helmet_replaces_worse_one() {
        // Diamond (3) over iron (2), neither loved.
        let (diamond, iron) = (armor(3.0, false), armor(2.0, false));
        assert!(piglin_replace(
            false,
            false,
            &diamond,
            &iron,
            Slot::Head,
            None
        ));
        assert!(!piglin_replace(
            false,
            false,
            &iron,
            &diamond,
            Slot::Head,
            None
        ));
    }

    #[test]
    fn binding_curse_keeps_the_worn_piece_unless_wanted_replaces_unwanted() {
        let (diamond, cursed) = (armor(3.0, false), armor(1.0, true));
        // Both or neither wanted: `Mob.canReplaceCurrentItem`
        // decides and the curse holds, however strong the new piece.
        assert!(!piglin_replace(
            false,
            false,
            &diamond,
            &cursed,
            Slot::Head,
            None
        ));
        assert!(!piglin_replace(
            true,
            true,
            &diamond,
            &cursed,
            Slot::Head,
            None
        ));
        // The piglin override decides a wanted/unwanted mismatch
        // before the curse is ever consulted: a loved piece
        // replaces a binding-cursed unwanted one, and an unwanted
        // piece never replaces a wanted one, cursed or not.
        assert!(piglin_replace(
            true,
            false,
            &diamond,
            &cursed,
            Slot::Head,
            None
        ));
        assert!(!piglin_replace(
            false,
            true,
            &diamond,
            &cursed,
            Slot::Head,
            None
        ));
    }

    #[test]
    fn wanted_beats_comparison() {
        let (gold, diamond) = (armor(2.0, false), armor(3.0, false));
        assert!(piglin_replace(
            true,
            false,
            &gold,
            &diamond,
            Slot::Head,
            None
        ));
        assert!(!piglin_replace(
            false,
            true,
            &diamond,
            &gold,
            Slot::Head,
            None
        ));
    }

    #[test]
    fn wanted_mismatch_never_asks_the_mob_delegate() {
        // A wanted/unwanted mismatch is the piglin
        // override's own answer: the delegate's inputs
        // (both stacks' facts, the preferred-weapon tags)
        // are drawn inside the closure, so it must not run
        // — a loved piece against worn iron, and an
        // unwanted piece against a loved one alike.
        assert!(piglin_replace_lazy(true, false, || panic!(
            "delegate asked for a wanted-over-unwanted mismatch"
        )));
        assert!(!piglin_replace_lazy(false, true, || panic!(
            "delegate asked for an unwanted-over-wanted mismatch"
        )));
        // Both or neither wanted: the delegate decides, and
        // its answer stands either way.
        assert!(piglin_replace_lazy(true, true, || true));
        assert!(!piglin_replace_lazy(true, true, || false));
        assert!(piglin_replace_lazy(false, false, || true));
        assert!(!piglin_replace_lazy(false, false, || false));
    }

    #[test]
    fn preferred_weapon_type_has_no_baby_gate() {
        // The pair is always present; `isWantedItem`'s baby
        // gate must not leak into it.
        assert_eq!(preferred_weapon_pair(false, true), Some((false, true)));
        assert_eq!(preferred_weapon_pair(true, false), Some((true, false)));
        // A baby (both pieces unwanted: the new weapon is not
        // loved, and preferred weapons are not wanted for a
        // baby) holding a preferred crossbow keeps it against
        // a stronger non-preferred weapon, and takes a
        // preferred weapon over a stronger non-preferred one.
        let mut strong = armor(0.0, false);
        strong.attack_damage = 7.0;
        let crossbow = armor(0.0, false);
        assert!(!piglin_replace(
            false,
            false,
            &strong,
            &crossbow,
            Slot::MainHand,
            preferred_weapon_pair(false, true),
        ));
        assert!(piglin_replace(
            false,
            false,
            &crossbow,
            &strong,
            Slot::MainHand,
            preferred_weapon_pair(true, false),
        ));
    }

    #[test]
    fn stored_empty_stack_is_an_empty_slot_not_an_item() {
        // Untouched and EMPTY-holding slots alike hold
        // nothing: air (any spelling the presence owner
        // judges EMPTY) and a count-0 loved stack must not
        // bar hand-over, block a replace, or be equipped.
        assert!(present_stack(None).is_none());
        assert!(present_stack(Some(ItemStack::new("minecraft:air", 1))).is_none());
        assert!(present_stack(Some(ItemStack::new("air", 1))).is_none());
        assert!(present_stack(Some(ItemStack::new("minecraft:gold_ingot", 0))).is_none());
        // A real stack passes through untouched, and a
        // foreign namespace's air is a real item there.
        let gold = present_stack(Some(ItemStack::new("minecraft:gold_ingot", 3)))
            .expect("present");
        assert_eq!(&*gold.item, "minecraft:gold_ingot");
        assert_eq!(gold.count, 3);
        assert!(present_stack(Some(ItemStack::new("foo:air", 1))).is_some());
    }

    #[test]
    fn present_ref_borrows_the_stored_stack_without_cloning() {
        // The pending-finish gate's borrowed presence judge:
        // untouched and EMPTY-holding slots alike hold
        // nothing, a real stack is the stored stack itself
        // (same address, not a clone), and a foreign
        // namespace's air is a real item there.
        assert!(present_ref(None).is_none());
        let air = ItemStack::new("minecraft:air", 1);
        assert!(present_ref(Some(&air)).is_none());
        let empty_gold = ItemStack::new("minecraft:gold_ingot", 0);
        assert!(present_ref(Some(&empty_gold)).is_none());
        let gold = ItemStack::new("minecraft:gold_ingot", 3);
        let borrowed = present_ref(Some(&gold)).expect("present");
        assert!(std::ptr::eq(borrowed, &gold));
        assert_eq!(&*borrowed.item, "minecraft:gold_ingot");
        assert_eq!(borrowed.count, 3);
        let foreign = ItemStack::new("foo:air", 1);
        assert!(present_ref(Some(&foreign)).is_some());
    }

    #[test]
    fn preferred_weapon_comparison_by_damage() {
        let mut strong = armor(0.0, false);
        strong.attack_damage = 7.0;
        let mut weak = armor(0.0, false);
        weak.attack_damage = 4.0;
        assert!(piglin_replace(
            false,
            false,
            &strong,
            &weak,
            Slot::MainHand,
            None
        ));
        assert!(!piglin_replace(
            false,
            false,
            &weak,
            &strong,
            Slot::MainHand,
            None
        ));
    }
}
