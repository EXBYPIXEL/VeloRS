//! `Mob.aiStep`'s looting loop: a mob with `canPickUpLoot` takes what lies
//! within its box grown by `getPickupReach` (1, 0, 1) and wears or holds it
//! when it beats what it has (`equipItemIfPossible`), dropping the replaced
//! stack by its drop chance. The species whose `pickUpItem` does something
//! else keep their own loops (`allays.rs`, `foxes.rs` (fox/dolphin),
//! `pandas.rs`, `piglins.rs`, `villagers.rs`); there is no
//! `sulfur_cubes.rs` in this crate.
//!
//! Bedrock status: no dead surface to demote. All six `pub`
//! items have production callers across the crate boundary in
//! `src/entities.rs`, so `pub(crate)` would not compile:
//! `tick_mob_looting` from `DirectHorizonGameplay::mob_looting_tick`,
//! `equip_item_if_possible`/`stack_facts` from
//! `BedrockHorizonLevel`'s `MobLevel` impl, `can_replace`/
//! `attributes` from its `LootingLevel` impl, and `LootingLevel`
//! as that impl plus the adapter's trait bound. Chain/output:
//! `tick_mobs_impl` -> `mob_loot_pickup` ->
//! `horizon_mob_loot_tick` -> `adapter.mob_looting_tick`; an equip
//! writes the equipment slot, drop chance 2.0 and persistence,
//! may spawn the replaced stack, and fires `on_equip_item`
//! (bridge: `MobMetadataDirty`), while the tick shrinks/discards
//! the ground stack and fires the pickup/take hooks. Grep of
//! `src/` + `crates/` finds no other qualified callers, only doc
//! mentions and same-named `MobLevel` trait methods/test stubs
//! inside this crate. The Bedrock fallback that ran local
//! decision duplicates (`mob_ai::equip_decision`,
//! `mob_ai::can_replace_for_species` and the rest of the
//! mob_ai looting cores) was deleted with those duplicates,
//! and the bridge is no longer cfg-gated, so this module is
//! the single owner of mob looting in every build. Bridge
//! limits in the same seam: off-hand equips are refused
//! (`equip_allows`; Bedrock `Mob` has no generic off-hand
//! home, so a shield/totem stays on the ground instead of
//! being taken and lost in `apply_back`), body/saddle
//! equippables likewise stay (no slot for them in the
//! six-slot subset, so `slot_for` answers `None`), a hand equip
//! takes one item instead of Horizon's whole stack (the Bedrock
//! held/armour homes are name-only, count one — `apply_back`
//! syncs `slot_id` and death drops one — so taking the whole
//! stack deleted the remainder; the rest now stays on the
//! ground, as an armour split leaves it), and the guaranteed
//! drop chance of picked-up gear is re-seeded per pass from
//! the `velors:picked_up_loot` tag proxy (occupied slots
//! only), not per-slot state. The tick also gates on
//! `no_ai` (`Mob.aiStep` never runs for a NoAI mob, as the
//! fox/panda/allay passes already gate or fold it), but the
//! bridge does not seed the shadow `no_ai` for generic mobs
//! (only fox/dolphin/panda fold it into `pick_up_loot`), so
//! a `velors:no_ai` zombie still loots in production until
//! the bridge seeds it. Likewise the bridge seeds neither
//! shadow `passenger` nor `mount`, so a baby chicken-jockey
//! zombie still loots eggs in production until the bridge
//! seeds one (the tick reads both; see `is_passenger`).
//! Not phone-proven.
use crate::mob_level::MobLevel;
use horizon_client::{
    entities::ItemEntity,
    fast_hash::FxHashSet,
    items::{ItemStack, Items},
    mobs::{
        Mob, Species,
        equip::{self, Facts, ItemTags, Slot},
        finalize::{self, set_drop_chance, set_item_stack, stored_drop_chance},
    },
    stations::StationData,
};
use horizon_core::{
    geometry::{Aabb, Vec3},
    random::RandomSource,
};

// `ItemStack.isEmpty` is judged by the equipment owner
// (`horizon_items::equipment::is_present`, negated at each
// use below): count 0 and every air spelling (bare, cave,
// void) and invalid id are EMPTY, not only `minecraft:air`
// -- the local copy that said so let those stacks equip,
// vanish in `Equipment::set`, and still set persistence.

/// What `slot` actually holds, materialised, for a caller that
/// has just proved the slot occupied through [`occupied_item`]:
/// the gear overlay `finalize::item_stack` applies rewrites
/// enchantments and trim only, never the item or count (see
/// [`occupied_item`]), so the materialised stack is present
/// exactly when the stored one was, and re-running
/// `is_present`'s identifier parse on it — as the filtering
/// form of this helper did on every facts-deciding comparison
/// and every successful drop roll, immediately after
/// `occupied_item` had parsed the same stack — could only
/// repeat the answer the caller already holds. `None` still
/// answers an untouched slot (and a slot holding EMPTY reads
/// empty through `occupied_item`, which is the only presence
/// judge callers consult: vanilla reads both as
/// `getItemBySlot(slot).isEmpty()`, so `canReplaceCurrentItem`
/// answers true against either, the armour-to-main-hand
/// fallback sees an empty hand either way, and no drop-chance
/// roll (or air item entity) is spent on replacing nothing).
fn occupied_known_present(m: &Mob, slot: Slot) -> Option<ItemStack> {
    finalize::item_stack(m, slot.index())
}

/// Presence and item name of what `slot` holds, without
/// materialising the stack: [`occupied_known_present`] clones
/// it and applies the gear overlay (enchantments/trim, via
/// `data_mut`, which can clone the shared components), yet
/// several readers ask only whether the slot is occupied or
/// which item it names — the armour-to-main-hand fallback,
/// the replaced stack's drop roll, and `can_replace`'s
/// name-only arms (drowned nautilus, piglin wanted,
/// preferred-weapon pair, occupied off hand). The overlay
/// rewrites enchantments and trim only, never the item or
/// count, so presence and name read off the stored stack
/// answer exactly as the materialised one does; the paths
/// that read facts (enchanted, binding curse, attribute
/// modifiers) still materialise through
/// [`occupied_known_present`].
fn occupied_item(m: &Mob, slot: Slot) -> Option<&str> {
    m.extra
        .slot_stack(slot.index())
        .filter(|stack| horizon_items::equipment::is_present(stack))
        .map(|stack| &*stack.item)
}

/// How many of a `count` stack an equip into `slot` takes.
/// Horizon's `EquipmentSlot.limit` (armour one, a hand the
/// whole stack) capped at one: every Bedrock equipment home
/// the bridge syncs back to (`held_item`, `armor[0..4]`) is
/// name-only with an implied count of one, and picked-up gear
/// death-drops one, so a whole-stack hand take silently
/// deleted the remainder in `apply_back`. Taking one leaves
/// the rest on the ground, exactly as an armour split does;
/// the mob will not re-take it next tick, since the same item
/// does not beat itself in `can_replace`. Capped at `count`
/// too: a non-hand `limit` answers one even for an empty stack
/// (vanilla), so without the cap this helper alone would
/// report taking an item a zero-count stack does not hold.
fn taken_count(slot: Slot, count: u32) -> u32 {
    slot.equipment_slot().limit(count).min(1).min(count)
}

/// Species `equip::wants_to_pick_up` can ever answer true for —
/// the ones this generic loop serves. The rest keep their own
/// loops (see the module header), yet several carry
/// `can_pick_up_loot` by default (villager, piglin, fox, panda,
/// dolphin, allay), so without this gate every such mob paid a
/// reach scan plus three tag lookups per nearby stack per tick
/// for a `wants_to_pick_up` that is false by species alone.
fn generic_looting_species(species: Species) -> bool {
    matches!(
        species,
        Species::Zombie
            | Species::Husk
            | Species::Drowned
            | Species::ZombieVillager
            | Species::Skeleton
            | Species::Stray
            | Species::Bogged
            | Species::Parched
            | Species::WitherSkeleton
            | Species::ZombifiedPiglin
            | Species::PiglinBrute
    )
}

/// Which item tags `equip::wants_to_pick_up` can read for this
/// mob, mirroring its branches: spears only refuse skeletons
/// and drowned, eggs only a baby zombie-kind passenger, and
/// disliked weapons only a wither skeleton. Masking a tag it
/// never reads to `false` cannot change its answer, and skips
/// the tag lookup — an adult zombie, the common looter, needs
/// none of the three it used to pay for per candidate stack.
fn pickup_tag_needs(species: Species, baby: bool, passenger: bool) -> ItemTags {
    let zombie = matches!(
        species,
        Species::Zombie | Species::Husk | Species::Drowned | Species::ZombieVillager
    );
    let skeleton = matches!(
        species,
        Species::Skeleton
            | Species::Stray
            | Species::Bogged
            | Species::Parched
            | Species::WitherSkeleton
    );
    ItemTags {
        spear: skeleton || species == Species::Drowned,
        egg: (zombie || species == Species::ZombifiedPiglin) && baby && passenger,
        disliked_weapon: species == Species::WitherSkeleton,
    }
}

/// Whether `Mob.aiStep`'s looting block runs for `m` this tick:
/// a species this loop serves, it can pick up loot, is alive
/// and present, ticked this tick, and has AI — a NoAI mob
/// never runs `aiStep` in vanilla, so it must not equip ground
/// gear either (the fox/panda passes fold this into
/// `pick_up_loot` in the bridge and allays gate on `no_ai`
/// directly; this loop had neither, so a shadow mob carrying
/// `no_ai` looted anyway). The ticked set is read here, last,
/// not by the caller: passing `ticked.contains(&m.id)` as an
/// argument hashed every mob in the level on every pass with
/// dropped items present, although the cheap gates above
/// refuse almost all of them (every species with its own
/// loop, every mob that cannot pick up loot) — the panda/
/// piglin/allay passes already short-circuit before their
/// ticked lookup the same way.
fn ai_step_loots(m: &Mob, ticked: &FxHashSet<u32>) -> bool {
    generic_looting_species(m.species())
        && m.can_pick_up_loot()
        && m.alive()
        && !m.removed
        && !m.no_ai
        && ticked.contains(&m.id)
}

/// `Entity.isPassenger` for the `wantsToPickUp` baby-jockey egg
/// refusal. The shadow mob carries it two ways and this loop
/// read only the dead one: `extra.passenger` has no writer
/// anywhere in the tree, while the mob snapshot derives
/// passenger from `extra.mount` (`vehicle`), ignoring the bool
/// — so a baby zombie riding a chicken read as not a passenger
/// and looted eggs vanilla refuses it. Either spelling counts.
fn is_passenger(m: &Mob) -> bool {
    m.extra.passenger || m.extra.mount.is_some()
}

/// Where the ground stack `id` sits now, given it sat at `at` when
/// scanned. The equip hooks (`spawn_item_own`/`on_equip_item`) and
/// the pickup hooks (`on_item_pickup`/`take`) are `&mut` level
/// callbacks run between the scan and the shrink below: one that
/// removes a drop shifts every later index, so charging the
/// scanned index blindly shrank or discarded the wrong stack, or
/// panicked past the end when the ground stack was the last row
/// (the allay pass relocates by id for the same reason). The exact
/// row still sitting at `at` wins, so a duplicate id elsewhere
/// cannot steal it; `None` when a callback already removed the
/// ground stack — the equip already happened, and there is
/// nothing left to shrink or discard.
fn ground_index(dropped: &[ItemEntity], at: usize, id: u32) -> Option<usize> {
    if dropped.get(at).is_some_and(|e| e.id == id) {
        return Some(at);
    }
    dropped.iter().position(|e| e.id == id)
}

/// Where the looting mob `id` sits now, given it sat at `at` when
/// its scan began: [`ground_index`] for the mob list, which the
/// same `&mut` hooks can shrink or shift (a level whose
/// `on_equip_item`/`take` removes a mob). Charging the scanned
/// index blindly equipped the next mob instead, passed the wrong
/// index to `on_item_pickup`, skipped the mob that shifted into
/// place, or panicked past the end of the shortened list on the
/// next outer iteration. The exact row still sitting at `at`
/// wins, so a duplicate id elsewhere cannot steal it; `None`
/// when a hook already removed the looting mob itself.
fn mob_index(mobs: &[Mob], at: usize, id: u32) -> Option<usize> {
    if mobs.get(at).is_some_and(|m| m.id == id) {
        return Some(at);
    }
    mobs.iter().position(|m| m.id == id)
}

/// The copy `take` carries: the ground stack as scanned, with
/// its count cut to what the equip took. It is the `before`
/// copy itself, moved — `on_item_pickup` only borrows that
/// copy (the whole ground stack, for the thrower's trigger),
/// so cloning it again for `take` paid a second full
/// `ItemEntity` clone (stack, random, attachment metadata)
/// on every successful pickup for a value nobody reads after
/// the borrow ends. Only the count changes; the entity the
/// animation flies toward the mob is the scanned one.
fn taken_item(mut before: ItemEntity, taken: u32) -> ItemEntity {
    before.stack.count = taken;
    before
}

/// Ground stacks already tested this pass, for the restarted
/// scan (see `tick_mob_looting`). The first few ids sit inline:
/// a plain `Vec` heap-allocated on the first tested stack of
/// every looting mob on every tick, although the ids are only
/// ever read after a restart, which the common pass never
/// takes — a zombie standing by a refused pile paid that
/// allocation per tick for a list nobody read. A reach grown
/// by (1, 0, 1) rarely holds more stacks than the inline
/// room; past it the spill keeps every id, so the restart
/// skip below is unchanged however large the pile.
struct Seen {
    inline: [u32; 8],
    len: usize,
    spill: Vec<u32>,
}

impl Seen {
    fn new() -> Self {
        Self {
            inline: [0; 8],
            len: 0,
            spill: Vec::new(),
        }
    }

    fn push(&mut self, id: u32) {
        if self.len < self.inline.len() {
            self.inline[self.len] = id;
            self.len += 1;
        } else {
            self.spill.push(id);
        }
    }

    fn contains(&self, id: u32) -> bool {
        self.inline[..self.len].contains(&id) || self.spill.contains(&id)
    }
}

/// Whether the restarted scan (see `tick_mob_looting`) must skip
/// ground stack `id`: it was already tested this pass, and
/// vanilla's snapshot list tests each stack once — retesting a
/// refused stack after a later equip could take it now (a
/// preferred-weapon refusal flips once the held weapon is
/// replaced by a non-preferred one). Before any restart nothing
/// is skipped, so the common pass pays no membership scan.
fn already_tested(seen: &Seen, restarted: bool, id: u32) -> bool {
    restarted && seen.contains(id)
}

/// Plain stacks this mob's scan has already refused to equip,
/// by the only signature the refusal can read: item and damage
/// of a stack with no component data. A pile dropped by one
/// kind of mob holds many copies of one stack — a skeleton
/// standing in dropped bows, a zombie in dropped helmets —
/// and each copy used to pay the whole equip attempt again
/// (the stack clone, the equippable lookup, `can_replace`
/// with both stacks' facts) for the refusal the first copy
/// already gave. That attempt, on its refusal paths, mutates
/// nothing and reads only this signature plus the mob's own
/// state: enchantments, custom name, attribute modifiers and
/// the equippable component all live in the component data a
/// plain stack has none of, and the count is read only for
/// presence (already proved before a stack is recorded) and
/// for how many a success takes, never for whether it takes.
/// So while the mob's state is unchanged the same signature
/// refuses again;
/// a successful equip changes that state (the equipment, and
/// whatever its hooks touch), so the caller clears this on
/// every success and the next copy is judged afresh. A stack
/// with component data is never recorded or matched — its
/// refusal may turn on exactly that data. The last few
/// signatures sit inline, ring-evicted: a pile interleaving
/// more kinds than that simply retests, as before.
struct RefusedPlain {
    signatures: [Option<(std::sync::Arc<str>, u32)>; 4],
    next: usize,
}

impl RefusedPlain {
    fn new() -> Self {
        Self {
            signatures: std::array::from_fn(|_| None),
            next: 0,
        }
    }

    /// Whether `stack` is a plain copy of a stack this scan
    /// already refused, so its equip attempt would refuse
    /// again for the same reason (see the struct comment).
    fn refuses(&self, stack: &ItemStack) -> bool {
        stack.data().is_none()
            && self.signatures.iter().flatten().any(|(item, damage)| {
                *damage == stack.damage && &**item == &*stack.item
            })
    }

    /// Remember a refused stack's signature, when it is plain
    /// enough for the signature to decide the next copy.
    fn record(&mut self, stack: &ItemStack) {
        if stack.data().is_none() {
            self.signatures[self.next] =
                Some((stack.item.clone(), stack.damage));
            self.next = (self.next + 1) % self.signatures.len();
        }
    }

    /// Forget every refusal: a successful equip changed the
    /// mob state the refusals were judged against.
    fn clear(&mut self) {
        self.signatures = std::array::from_fn(|_| None);
        self.next = 0;
    }
}

/// Whether the scan must skip ground stack `e` on the cheap
/// arms alone, before the wants/equip test, cheapest refusal
/// first. Every arm is a pure predicate, so the order cannot
/// change which stacks are tested — only what a refused one
/// pays: an already-tested stack on a restarted scan (free
/// before any restart, where `already_tested`
/// short-circuits), the two field reads, then the reach box
/// (bounds arithmetic and six compares; the cell scan hands
/// over every stack in the met 8-block cells, most of them
/// outside the mob's ~2.6-wide reach). Presence is not an arm
/// here: the caller checks it only after the `RefusedPlain`
/// memo, so a plain copy of a stack already refused this
/// scan — the pile case, every copy every tick — no longer
/// pays `is_present`'s identifier parse and validation for a
/// refusal the memo already gives. An empty stack
/// (`ItemStack.EMPTY`: count 0 or air, which discards itself
/// in vanilla) in reach now pays that memo check (at most
/// four damage-first signature compares) before its presence
/// refusal instead; every other stack pays exactly the
/// checks it paid before, reordered.
/// `getEntitiesOfClass(ItemEntity.class, …)` returns live
/// entities only, so a dead item entity (health <= 0, e.g.
/// burnt/expired this tick but not yet swept) is not loot
/// either. Same dead predicate as the fox/panda loops
/// (`foxes::allowed_item`); without it a dead item entity
/// was still equipped.
fn scan_skips(e: &ItemEntity, reach: Aabb, seen: &Seen, restarted: bool) -> bool {
    already_tested(seen, restarted, e.id)
        || e.pickup_delay > 0
        || e.health <= 0
        || !reach.intersects(e.bounds())
}

/// What the looting code calls on its level beyond [`MobLevel`]: the game's own
/// methods for the replace check and the attribute numbers, which mods target. Each runs
/// the function of this module of the same name.
pub trait LootingLevel: MobLevel {
    /// `Mob.canReplaceCurrentItem` ([`can_replace`]).
    fn can_replace(&self, index: usize, stack: &ItemStack, slot: Slot) -> bool;
    /// `Mob.getApproximateAttributeWith` ([`attributes`]).
    fn attributes(&self, m: &Mob, stack: &ItemStack, slot: Slot) -> (f64, f64, f64);
}

/// `Mob.aiStep`'s looting block, once per mob per tick.
pub fn tick_mob_looting<L: MobLevel + ?Sized>(l: &mut L) {
    // No ground stacks, no pass — and no `mobGriefing` rule
    // lookup either: reading the rule first paid it on every
    // tick with nothing dropped, the common tick, for a pass
    // that then returned on the empty list anyway. The rule
    // and hook answers are pure queries, so asking them only
    // once something lies on the ground changes nothing else.
    if l.parts().dropped.is_empty() {
        return;
    }
    let griefing = l.mob_griefing();
    if !griefing && !l.grief_hooked() {
        return;
    }
    // The level's retained cells, rebuilt from the items as they lie now.
    l.parts().item_areas.invalidate();
    // The walk visits at most the mobs present when it began
    // (the old fixed range): a hook that keeps adding mobs
    // cannot keep it looting past that count.
    let mut remaining = l.parts().mobs.len();
    let mut i = 0;
    while remaining > 0 && i < l.parts().mobs.len() {
        remaining -= 1;
        let p = l.parts();
        let m = &p.mobs[i];
        if !ai_step_loots(m, p.ticked) {
            i += 1;
            continue;
        }
        let id = m.id;
        let grief = l.entity_grief(id, griefing);
        // `entity_grief` is a `&mut` level hook like the equip/
        // pickup hooks relocated after below: one that removes
        // a mob shifts every later index, so reading `mobs[i]`
        // blindly here took the reach/species/baby/passenger of
        // the mob that shifted into place (and equipped that
        // mob via the stale `i`), or panicked past the end
        // when the looting mob was the last row; advancing
        // past a refusal on the stale `i` likewise skipped
        // the mob that shifted into place. Gone means the
        // hook removed the looting mob itself: the next mob
        // shifted into `i`, so continue without advancing.
        let Some(at) = mob_index(&l.parts().mobs[..], i, id) else {
            continue;
        };
        i = at;
        if !grief {
            i += 1;
            continue;
        }
        let p = l.parts();
        let m = &p.mobs[i];
        // `Mob.ITEM_PICKUP_REACH`.
        let reach = m.bounds().inflate(Vec3::new(1.0, 0.0, 1.0));
        let mut scan = p.item_areas.scan(p.dropped, p.next_entity, reach);
        if scan.is_empty() {
            i += 1;
            continue;
        }
        let (species, baby, passenger) = (m.species(), m.is_baby(), is_passenger(m));
        let tag_needs = pickup_tag_needs(species, baby, passenger);
        let mut j = 0;
        // Ground stacks already tested this pass, for the restart
        // below: a hook that removes the ground stack together
        // with an earlier drop shifts the next stack before the
        // stale `j`, so continuing at `j` skipped it for the whole
        // tick. Restarting from 0 and skipping `seen` (the stacks
        // that reached the wants/equip test; filter-skipped stacks
        // are harmless to retest) visits it exactly once.
        let mut seen = Seen::new();
        let mut restarted = false;
        // Plain copies of a stack this scan already refused
        // refuse again until an equip succeeds (see
        // `RefusedPlain`): a pile of one mob's drops is mostly
        // copies, and each copy paid the full equip attempt.
        let mut refused = RefusedPlain::new();
        loop {
            let p = l.parts();
            let Some(at) = mob_index(&p.mobs[..], i, id) else {
                break;
            };
            i = at;
            j = scan.next_from(j, p.dropped.len());
            let Some(e) = p.dropped.get(j) else {
                break;
            };
            // Cheapest refusal first (see `scan_skips`): the
            // identifier parse behind `is_present` below is
            // paid only for a live stack actually in reach
            // that this pass has not already tested and the
            // refusal memo does not already refuse.
            if scan_skips(e, reach, &seen, restarted) {
                j += 1;
                continue;
            }
            let ground_id = e.id;
            // Seen before the memo/presence refusals below, so
            // a refused copy is not retested on a restarted
            // scan after a later equip cleared the memo (the
            // refusal could flip then; vanilla's snapshot
            // tests each stack once). An empty stack in reach
            // is seen on the same terms: it discards itself
            // in vanilla, so there is nothing to retest.
            seen.push(ground_id);
            // A plain copy of a stack already refused this scan
            // (see `RefusedPlain`): it was wanted then and the
            // mob state it was judged against is unchanged, so
            // neither the presence parse, the tag lookups nor
            // the equip attempt can answer differently for
            // this copy. A count-0 copy of the signature
            // skips here too, as the presence refusal below
            // skipped it before.
            if refused.refuses(&e.stack) {
                j += 1;
                continue;
            }
            // An empty stack is not loot (see `scan_skips`):
            // air at any count, or count 0, could otherwise
            // be taken into a hand.
            if !horizon_items::equipment::is_present(&e.stack) {
                j += 1;
                continue;
            }
            // Only the tags `wants_to_pick_up` can read for this
            // mob (see `pickup_tag_needs`), and the stack is
            // cloned only once it is wanted: a refused stack
            // used to pay three tag lookups and a clone anyway.
            let item = &e.stack.item;
            let tags = ItemTags {
                spear: tag_needs.spear && p.items.item_in_tag("minecraft:spears", item),
                egg: tag_needs.egg && p.items.item_in_tag("minecraft:eggs", item),
                disliked_weapon: tag_needs.disliked_weapon
                    && p.items
                        .item_in_tag("minecraft:wither_skeleton_disliked_weapons", item),
            };
            if !equip::wants_to_pick_up(species, baby, passenger, item, tags) {
                j += 1;
                continue;
            }
            let stack = p.dropped[j].stack.clone();
            // `Mob.pickUpItem`: nothing leaves the ground what it cannot use.
            let Some(taken) = l.equip_item_if_possible(i, &stack) else {
                refused.record(&stack);
                j += 1;
                continue;
            };
            // The equip changed the mob state every refusal
            // above was judged against (and its hooks may have
            // touched more), so no refusal is remembered past it.
            refused.clear();
            // Relocate the ground stack by id: the equip hooks
            // above may have removed or shifted drops, so the
            // scanned `j` can now name another stack (or nothing).
            // Gone means a hook already took it off the ground;
            // the equip stands and no other stack is charged.
            // `id` is the mob id captured before the item loop,
            // not re-read at the equally shiftable index `i`.
            let p = l.parts();
            let Some(at) = ground_index(&p.dropped[..], j, ground_id) else {
                // Gone, and an earlier drop may have gone with it:
                // restart so the stack that shifted before `j` is
                // not skipped (see `seen` above).
                j = 0;
                restarted = true;
                continue;
            };
            j = at;
            let before = p.dropped[j].clone();
            // `Mob.pickUpItem` order: `onItemPickup` (the whole
            // ground stack, for the thrower's trigger), then
            // `take(itemEntity, equipped.getCount())` — the
            // pickup animation carries only what was equipped,
            // not the full stack when an armour/hand split
            // leaves a remainder on the ground.
            if let Some(at) = mob_index(&l.parts().mobs[..], i, id) {
                i = at;
                l.on_item_pickup(i, &before);
            }
            l.take(id, taken_item(before, taken));
            // Relocate again after the pickup hooks, for the
            // same reason: shrink/discard only the ground stack
            // itself, wherever it sits now, and nothing when a
            // hook already removed it.
            let p = l.parts();
            let Some(at) = ground_index(&p.dropped[..], j, ground_id) else {
                j = 0;
                restarted = true;
                continue;
            };
            j = at;
            let e = &mut l.parts().dropped[j];
            // Saturating: `on_item_pickup`/`take` above are
            // `&mut` level hooks run before this shrink, so a
            // hook that already shrank the ground stack must
            // not underflow it (debug panic / release wrap to
            // a huge remainder); the equip already happened.
            e.stack.count = e.stack.count.saturating_sub(taken);
            if e.stack.count == 0 {
                l.discard_item(j);
                scan.removed(j);
            } else {
                j += 1;
            }
        }
        i = mob_index(&l.parts().mobs[..], i, id).map_or(i, |at| at + 1);
    }
}

/// `Mob.equipItemIfPossible`: what `slot` would take of `stack`, and how
/// many items that takes. `None` when the mob has no use for it.
pub fn equip_item_if_possible<L: LootingLevel + ?Sized>(
    l: &mut L,
    mut index: usize,
    stack: &ItemStack,
) -> Option<u32> {
    // An empty stack equips nothing: without this, the hand limit
    // below took `count.max(1)` and created an item from a
    // zero-count ground stack (and `tick_mob_looting` then
    // underflowed subtracting the taken count from zero). Air is
    // the other `ItemStack.EMPTY` spelling (count may be > 0), so
    // it is refused here too, not only in the tick scan — a direct
    // bridge caller must not equip air, set persistence, or roll
    // the replaced stack's drop chance for it.
    if !horizon_items::equipment::is_present(stack) {
        return None;
    }
    // The mob this equip is for, by id: the `equip_prepare`/
    // `equip_allows`/`equip_can_apply` hooks below are `&mut`
    // level callbacks that can remove or shift mobs, after
    // which the caller's `index` names another mob (or
    // nothing). Relocating by id after each hook — as
    // `tick_mob_looting` already does after its hooks — keeps
    // the replace check and the equip itself on this mob.
    // An out-of-range `index` from a direct bridge caller
    // equips nothing instead of panicking on `mobs[index]`.
    let id = l.parts().mobs.get(index)?.id;
    // `getEquipmentSlotForItem`, then `isEquippableInSlot`: the stack's own `equippable`
    // component and its allowed entities, then the parts of its item.
    let p = l.parts();
    let equippable = equip::equippable(p.items, stack);
    let mut slot = equip::slot_for(equippable.as_ref().map(|e| e.slot))?;
    let m = &p.mobs[index];
    // `isEquippableInSlot` for that slot, off the `equippable`
    // already read: `equippable_in_slot` re-ran `equippable`
    // (catalog and component lookups) to answer it. Its slot
    // half is already settled here — no component means the
    // main hand it answers true for, and a component whose
    // slot `slot_for` mapped names that same slot — so only
    // its allowed-entities half remains.
    let data = equippable
        .as_ref()
        .is_none_or(|e| e.allows(&m.kind.id));
    let prepared = l.equip_prepare(index, stack);
    index = mob_index(&l.parts().mobs[..], index, id)?;
    if !l.equip_allows(&prepared, index, slot.name(), data) {
        return None;
    }
    index = mob_index(&l.parts().mobs[..], index, id)?;
    let mut replace = l.can_replace(index, stack, slot);
    let p = l.parts();
    // An armour piece that beats nothing it is worn with falls back to an
    // empty main hand.
    if slot.is_armor() && !replace {
        slot = Slot::MainHand;
        // An EMPTY stack stored in the hand is an empty hand, not
        // a held item blocking the fallback. Presence only, so
        // no stack is materialised for the answer.
        replace = occupied_item(&p.mobs[index], Slot::MainHand).is_none();
    }
    if !replace {
        return None;
    }
    // `EquipmentSlot.limit` (single owner in
    // `horizon_core::equipment_slot`), capped at one for the
    // Bedrock name-only equipment homes (see `taken_count`).
    // `stack.count >= 1` (empty stacks returned above), so the
    // one item taken never exceeds the stack either, and the
    // remainder stays on the ground for `tick_mob_looting` to
    // shrink rather than discard.
    let taken = taken_count(slot, stack.count);
    if !l.equip_can_apply(&prepared, id) {
        return None;
    }
    index = mob_index(&l.parts().mobs[..], index, id)?;
    let m = &mut l.parts().mobs[index];
    // EMPTY in the slot is nothing to drop: no roll, no spawn.
    // Presence is read without materialising the stack, and
    // the stack itself is materialised only when the roll
    // actually drops it — a refused roll used to pay the
    // clone and gear overlay for a stack then thrown away.
    // The roll is spent exactly as before: only against an
    // occupied slot, after the chance is read.
    let chance = stored_drop_chance(m, slot.index());
    // `DropChances.byEquipment` against the roll the equip makes.
    let drop_old =
        occupied_item(m, slot).is_some() && (m.random.next_float() - 0.1).max(0.0) < chance;
    // Presence was just proved by the `occupied_item` read in
    // `drop_old` (only the roll ran since), so materialising
    // the replaced stack does not re-parse it for presence.
    let old = if drop_old {
        occupied_known_present(m, slot)
    } else {
        None
    };
    // The whole stack comes with it: its enchantments (a Sharpness V sword
    // stays sharp), damage, name and components.
    let mut equipped = stack.clone();
    equipped.count = taken;
    set_item_stack(m, slot.index(), equipped);
    // `setItemSlotAndDropWhenKilled`, then `persistenceRequired`.
    set_drop_chance(m, slot.index(), 2.0);
    m.persistent = true;
    let at = [m.position.x, m.position.y, m.position.z];
    let id = m.id;
    if let Some(old) = old {
        l.spawn_item_own(old, at, 10);
    }
    l.on_equip_item(id, at, true);
    Some(taken)
}

/// `Mob.canReplaceCurrentItem` for what the mob `index` wears or holds in `slot`.
pub fn can_replace<L: MobLevel + ?Sized>(
    l: &L,
    items: &Items,
    index: usize,
    stack: &ItemStack,
    slot: Slot,
) -> bool {
    // An empty candidate replaces nothing, not even an empty slot:
    // otherwise the `None` arm below answered `true` for air /
    // count-0 and a direct bridge caller could treat EMPTY as
    // equippable (the tick scan and `equip_item_if_possible`
    // already refuse it; this keeps the predicate in one shape).
    if !horizon_items::equipment::is_present(stack) {
        return false;
    }
    // An out-of-range `index` (a stale row a hook already
    // removed) replaces nothing instead of panicking.
    let Some(m) = l.mobs().get(index) else {
        return false;
    };
    // A slot holding EMPTY is an empty slot: the candidate
    // replaces it outright instead of being compared against
    // air's facts (base attributes, a custom name, …). Name
    // and presence only at this point: the worn stack is
    // materialised below only on the paths that read its
    // facts, so the name-only answers (nautilus, piglin
    // wanted mismatch, preferred-weapon mismatch, occupied
    // off hand) no longer clone it and apply the gear
    // overlay first.
    let Some(current) = occupied_item(m, slot) else {
        return true;
    };
    // A plain copy of the worn stack itself refuses without
    // materialising it or reading either stack's facts (see
    // `plain_copy_of_worn`): the pile-of-its-own-drops case,
    // a skeleton weighing a ground bow against its own bow
    // on the first copy of every tick.
    if m.extra
        .slot_stack(slot.index())
        .is_some_and(|worn| plain_copy_of_worn(stack, worn))
    {
        return false;
    }
    let species = m.species();
    // `Drowned.canReplaceCurrentItem` never parts with a nautilus shell.
    if species == Species::Drowned && current == "minecraft:nautilus_shell" {
        return false;
    }
    // `Piglin.canReplaceCurrentItem`, inherited by the brute —
    // the one piglin this loop serves (`wants_to_pick_up` admits
    // only its golden axe, and the piglin pass gates on
    // `Species::Piglin` alone, so nothing else answers for it).
    // A wanted stack (loved, or a preferred weapon for an adult)
    // replaces an unwanted one whatever the attack numbers say,
    // and never the other way round; both or neither wanted
    // delegates to `Mob.canReplaceCurrentItem` with the
    // preferred-weapons pair. Without this a brute holding a
    // stronger non-gold weapon refused the golden axe vanilla
    // swaps in, and a brute holding a crossbow (preferred, so
    // wanted) swapped it for that axe by attack damage alone,
    // where vanilla keeps the preferred weapon. The piglin
    // pass's own copy (`piglins::piglin_can_replace`) cannot be
    // called here: it reads through `PiglinLevel`, this seam
    // only has `MobLevel` plus the catalog.
    if matches!(species, Species::Piglin | Species::PiglinBrute) {
        // Tag answers are asked only where they can decide
        // (see `piglin_tag_answers`): the eager form paid all
        // four lookups — loved and preferred for both stacks —
        // even for a golden axe against the same golden axe,
        // where every answer ties by item alone, and for a
        // loved candidate whose preferred answer the wanted
        // mismatch never reads.
        let (new_wanted, current_wanted, preferred) =
            piglin_tag_answers(items, &stack.item, current, m.is_baby());
        // A wanted mismatch answers itself (`piglin_replace`'s
        // first arm): only the both/neither delegate reads the
        // stacks' facts, so computing them first paid two
        // `stack_facts` (attribute-modifier and enchantment
        // walks) for the brute's common case — a golden axe
        // against a non-gold weapon, or the reverse.
        if new_wanted != current_wanted {
            return new_wanted;
        }
        // The delegate reads facts, so the worn stack (gear
        // overlay included) is materialised only here. Its
        // facts come first: a binding-cursed worn armour piece
        // refuses the delegate whatever the candidate's facts
        // say, so the candidate's `stack_facts` (the bridge
        // clones its station data for it, then the attribute
        // and enchantment walks) is asked only once the worn
        // piece lets the compare proceed. Presence is already
        // proved (`current` above; only shared catalog reads
        // ran since), so materialising does not re-parse it.
        let Some(worn_stack) = occupied_known_present(m, slot) else {
            return true;
        };
        let worn = l.stack_facts(m, &worn_stack, slot);
        if worn_refuses_armor_change(slot, &worn) {
            return false;
        }
        let new = l.stack_facts(m, stack, slot);
        return piglin_replace(new_wanted, current_wanted, &new, &worn, slot, preferred);
    }
    // The preferred-weapons pair is read only for the main
    // hand (`can_replace_current_item`'s armour arm ignores
    // it), so an armour candidate no longer pays its two tag
    // lookups either — and a candidate of the very item held
    // (a skeleton weighing a ground bow against its own bow,
    // every tick it stands in the pile) pays none either:
    // tag membership is a function of the item name, so the
    // pair ties and the facts decide, exactly as a tied pair
    // answers (see `preferred_pair`).
    let preferred = if slot == Slot::MainHand {
        equip::preferred_weapon_tag(species)
            .and_then(|tag| preferred_pair(items, tag, &stack.item, current))
    } else {
        None
    };
    // Likewise the facts: an occupied off hand never replaces
    // and a preferred-weapon mismatch decides the main hand
    // before attack is read, yet both used to pay two
    // `stack_facts` first — a skeleton weighing a bow against
    // its sword (or the reverse) is the common case.
    if let Some(answer) = facts_free_replace(slot, preferred) {
        return answer;
    }
    // The facts decide from here, so the worn stack (gear
    // overlay included) is materialised only now. Its facts
    // come first, as in the piglin arm above: a
    // binding-cursed worn armour piece refuses the compare
    // whatever the candidate's facts say, so the candidate's
    // `stack_facts` is asked only once the worn piece lets
    // the compare proceed — a cursed helmet re-refused every
    // armour candidate in reach every tick, paying both
    // stacks' facts for an answer the worn stack alone gave.
    // Presence is already proved (`current` above; only shared
    // catalog reads ran since), so materialising does not
    // re-parse it.
    let Some(worn_stack) = occupied_known_present(m, slot) else {
        return true;
    };
    let worn = l.stack_facts(m, &worn_stack, slot);
    if worn_refuses_armor_change(slot, &worn) {
        return false;
    }
    let new = l.stack_facts(m, stack, slot);
    equip::can_replace_current_item(&new, Some(&worn), slot, preferred)
}

/// Whether `candidate` is a plain copy of the stored `worn`
/// stack — same item, at least as damaged, no component data
/// on either — so the replace compare refuses it without
/// materialising the worn stack or reading either stack's
/// facts. Those facts can only tie or favour the worn
/// stack: the attribute numbers read the item and its
/// modifier component (absent on both, so both take the
/// item's defaults), the candidate is no less damaged (the
/// facts' saturating damage can only tie a pair past
/// `i32::MAX`, which the unnamed candidate still loses),
/// neither side is named,
/// and the gear overlay materialising the worn stack
/// applies rewrites enchantments and trim only, so it can
/// make the worn side enchanted or binding-cursed, never
/// weaker. Every arm therefore answers `false`, exactly as
/// the full compare did: armour (binding curse, then tied
/// armour/toughness into the equal-items tie-break the
/// candidate cannot win), a main hand (tied preferred pair
/// for the same item, tied attack, same tie-break), an
/// occupied off hand, and the piglin delegate (wanted ties
/// for the same item). The armour-to-main-hand fallback in
/// [`equip_item_if_possible`] still sees that same `false`,
/// so a spare helmet can still be held. Count is not read:
/// presence is already proved on both sides before this is
/// asked, and no fact or compare arm reads it. Anything
/// carrying component data — an enchanted or named copy, a
/// worn stack whose stored data the overlay would merge
/// with — is not a plain copy and takes the full compare.
fn plain_copy_of_worn(candidate: &ItemStack, worn: &ItemStack) -> bool {
    candidate.damage >= worn.damage
        && candidate.data().is_none()
        && worn.data().is_none()
        && candidate.item == worn.item
}

/// The replace answer [`equip::can_replace_current_item`]
/// gives without reading either stack's [`Facts`], for an
/// occupied slot: an off hand never replaces, and a
/// preferred-weapon mismatch decides the main hand on its
/// own. `None` where the facts decide (armour, and a main
/// hand whose preferred pair ties or is absent).
fn facts_free_replace(slot: Slot, preferred: Option<(bool, bool)>) -> Option<bool> {
    match slot {
        Slot::OffHand => Some(false),
        Slot::MainHand => match preferred {
            Some((new_preferred, current_preferred))
                if new_preferred != current_preferred =>
            {
                Some(new_preferred)
            }
            _ => None,
        },
        _ => None,
    }
}

/// The preferred-weapons pair for `candidate` against the
/// held `current`, or `None` when the pair cannot decide:
/// the same item name on both sides is in the tag on both
/// sides or neither, so the pair ties and
/// [`equip::can_replace_current_item`] falls through to the
/// attack numbers exactly as it does for no pair at all —
/// asking the catalog twice to learn that paid two tag
/// lookups (each a hash probe with spelling fallbacks) for
/// every same-item candidate in reach, every tick. Different
/// spellings of one item (`bow` against `minecraft:bow`)
/// still ask, and the catalog's own normalisation ties them.
fn preferred_pair(
    items: &Items,
    tag: &str,
    candidate: &str,
    current: &str,
) -> Option<(bool, bool)> {
    if candidate == current {
        return None;
    }
    Some((
        items.item_in_tag(tag, candidate),
        items.item_in_tag(tag, current),
    ))
}

/// Whether the worn stack alone refuses the replace compare:
/// `Mob.compareArmor`'s first arm, a binding-cursed worn
/// armour piece (`prevents_armor_change`, which
/// [`stack_facts`] reports for armour slots only) is never
/// replaced, whatever the candidate's facts say. Reading it
/// off the worn facts before asking for the candidate's
/// keeps a cursed piece from paying both stacks'
/// `stack_facts` on every refusal. Off armour the fact is
/// masked to `false` in [`stack_facts`], and the hand arms
/// never read it, so this answers `false` there even for a
/// hand-held cursed piece, as the full compare does.
fn worn_refuses_armor_change(slot: Slot, worn: &Facts) -> bool {
    slot.is_armor() && worn.prevents_armor_change
}

/// The tag answers `Piglin.canReplaceCurrentItem` reads for
/// `candidate` against the held `current`: each side's
/// wanted answer, and the delegate's preferred-weapons pair
/// (`None` when no delegate reads it — a wanted mismatch —
/// or when the pair ties by item alone, as in
/// [`preferred_pair`]). Each lookup is asked only where it
/// can change an answer the caller reads: the same item on
/// both sides ties loved, preferred and wanted alike, so
/// none of the four lookups is asked; a loved stack is
/// wanted without its preferred answer, and a baby's wanted
/// answer never reads preferred either — that answer is
/// asked only once both sides tie on wanted and the
/// delegate's pair is actually read, and then only for the
/// side not already asked. A wanted mismatch (the brute's
/// golden axe against a non-gold weapon, or the reverse)
/// therefore pays three lookups, not four, and the delegate
/// cases pay no more than the eager form did.
fn piglin_tag_answers(
    items: &Items,
    candidate: &str,
    current: &str,
    baby: bool,
) -> (bool, bool, Option<(bool, bool)>) {
    if candidate == current {
        // Wanted ties whatever the tags say; `true`/`true`
        // and `false`/`false` delegate alike in
        // `piglin_replace`, and the tied pair is `None`.
        return (true, true, None);
    }
    let mut candidate_preferred = None;
    let mut current_preferred = None;
    let candidate_wanted = piglin_wanted_asked(
        items,
        candidate,
        baby,
        &mut candidate_preferred,
    );
    let current_wanted =
        piglin_wanted_asked(items, current, baby, &mut current_preferred);
    if candidate_wanted != current_wanted {
        // The mismatch answers itself; the delegate's pair
        // is never read, so an unasked preferred answer
        // stays unasked.
        return (candidate_wanted, current_wanted, None);
    }
    // Both or neither wanted: the delegate reads the pair,
    // with no baby gate (see `piglin_wanted`). Fill whichever
    // side the wanted answers did not need to ask.
    let preferred = (
        *candidate_preferred.get_or_insert_with(|| {
            items.item_in_tag("minecraft:piglin_preferred_weapons", candidate)
        }),
        *current_preferred.get_or_insert_with(|| {
            items.item_in_tag("minecraft:piglin_preferred_weapons", current)
        }),
    );
    (candidate_wanted, current_wanted, Some(preferred))
}

/// One side's wanted answer for [`piglin_tag_answers`],
/// asking the preferred-weapons lookup only when it can
/// decide: a loved item is wanted outright and a baby
/// ignores the tag, so neither asks. An asked answer is
/// kept in `preferred` for the delegate's pair, so no stack
/// pays the same lookup twice.
fn piglin_wanted_asked(
    items: &Items,
    item: &str,
    baby: bool,
    preferred: &mut Option<bool>,
) -> bool {
    let loved = items.item_in_tag("minecraft:piglin_loved", item);
    if !loved && !baby && preferred.is_none() {
        *preferred =
            Some(items.item_in_tag("minecraft:piglin_preferred_weapons", item));
    }
    piglin_wanted(loved, preferred.unwrap_or(false), baby)
}

/// `PiglinAi.isWantedItem` as `Piglin.canReplaceCurrentItem`
/// reads it: a loved item, or a preferred weapon for an adult
/// (babies ignore the preferred-weapons tag here; the delegate's
/// preferred pair below has no baby gate, as in the piglin pass).
fn piglin_wanted(loved: bool, preferred_weapon: bool, baby: bool) -> bool {
    loved || (!baby && preferred_weapon)
}

/// The decision of `Piglin.canReplaceCurrentItem` once both
/// stacks are known (the piglin pass's `piglin_replace`, mirrored
/// for the brute this loop serves): a wanted/unwanted mismatch
/// answers itself, both or neither wanted delegates to
/// `Mob.canReplaceCurrentItem`.
fn piglin_replace(
    new_wanted: bool,
    current_wanted: bool,
    new: &Facts,
    worn: &Facts,
    slot: Slot,
    preferred: Option<(bool, bool)>,
) -> bool {
    if new_wanted != current_wanted {
        return new_wanted;
    }
    equip::can_replace_current_item(new, Some(worn), slot, preferred)
}

/// `ItemStack.isEnchanted` in the shape [`Facts`] carries it:
/// `Mob.compareEqualItems` asks only whether each stack is
/// enchanted, never how many enchantments it has, so the fact
/// is 0 or 1. Reporting the raw count let a two-enchantment
/// stack replace an equally armoured one-enchantment stack
/// however damaged it was, and kept a less damaged (or named)
/// one-enchantment stack from replacing a two-enchantment one
/// — vanilla falls through to damage, then custom name, in
/// both cases.
fn enchanted_fact(stack: &ItemStack) -> usize {
    usize::from(!stack.enchantments().is_empty())
}

/// `ItemStack.has(DataComponents.CUSTOM_NAME)` in the shape
/// [`Facts`] carries it: `Mob.compareEqualItems` asks only
/// whether the component is present, never what it says, so
/// the fact reads the component entry itself — the modelled
/// name, or the raw entry a non-text name is preserved as —
/// instead of `custom_name()`, which derived the plain text
/// (a `String` allocation and a text-tree walk) for an
/// `is_some()` that then threw it away, on both stacks of
/// every comparison of named gear. It also answers where
/// the plain-text read could not: a custom name that is
/// not text is still the component `has` sees, so it now
/// counts in the equal-items tie-break instead of reading
/// as unnamed. A `!minecraft:custom_name` removal entry is
/// not the component and answers `false`, as does a stack
/// with no component data at all.
fn custom_name_fact(stack: &ItemStack) -> bool {
    stack
        .data()
        .is_some_and(|data| data.other("minecraft:custom_name").is_some())
}

/// The numbers `Mob.compareArmor` and `compareWeapons` read off `stack`
/// in `slot` for the mob `m`.
pub fn stack_facts<L: LootingLevel + ?Sized>(
    l: &L,
    stations: &StationData,
    m: &Mob,
    stack: &ItemStack,
    slot: Slot,
) -> Facts {
    let (armor, toughness, attack) = l.attributes(m, stack, slot);
    Facts {
        armor,
        armor_toughness: toughness,
        attack_damage: attack,
        enchantments: enchanted_fact(stack),
        // Saturating, not `as`: a damage past `i32::MAX`
        // wrapped negative and read as *less* damaged than
        // any real stack in the replace comparison.
        damage: i32::try_from(stack.damage).unwrap_or(i32::MAX),
        custom_name: custom_name_fact(stack),
        // Only armour reads it (`can_replace_current_item`'s
        // armour arm checks the worn stack's binding curse;
        // the hand arms never look), yet every weapon
        // comparison paid the enchantment-registry walk for
        // both stacks. Masked to `false` off armour, which
        // cannot change any compare answer.
        prevents_armor_change: slot.is_armor()
            && stations.enchantments.prevents_armor_change(stack),
    }
}

/// Which of the (armour, toughness, attack) numbers
/// `equip::can_replace_current_item` can read for `slot` — the
/// only consumer of [`attributes`], through `stack_facts`: its
/// armour arm reads armour/toughness and never attack, its
/// main-hand arm reads attack and never armour/toughness, and
/// an occupied off hand replaces nothing without reading any.
fn attribute_needs(slot: Slot) -> (bool, bool, bool) {
    if slot.is_armor() {
        (true, true, false)
    } else if slot == Slot::MainHand {
        (false, false, true)
    } else {
        (false, false, false)
    }
}

/// `Mob.getApproximateAttributeWith` for `stack` in `slot`: each
/// attribute starts from the mob's own value. (armour, toughness, damage)
/// Only the numbers the replace compare can read for `slot` are
/// modifier-adjusted (see [`attribute_needs`]); the rest stay at
/// the mob's base, which cannot change any compare answer, and
/// an off hand skips the modifier lookup altogether. Before
/// this every comparison paid three `attribute_with` scans of
/// the modifier rows per stack — a weapon comparison scanned
/// for armour and toughness it never reads, an armour one for
/// attack.
pub fn attributes(items: &Items, m: &Mob, stack: &ItemStack, slot: Slot) -> (f64, f64, f64) {
    let base = (
        f64::from(m.kind.armor),
        f64::from(m.kind.armor_toughness),
        f64::from(m.attrs.attack_damage),
    );
    let needs = attribute_needs(slot);
    if needs == (false, false, false) {
        return base;
    }
    let modifiers = horizon_client::item_attributes::attribute_modifiers(stack, items);
    let modifiers = &*modifiers;
    let with = |needed: bool, attribute: &str, base: f64| {
        if needed {
            equip::attribute_with(modifiers, attribute, base, slot)
        } else {
            base
        }
    };
    (
        with(needs.0, "minecraft:armor", base.0),
        with(needs.1, "minecraft:armor_toughness", base.1),
        with(needs.2, "minecraft:attack_damage", base.2),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_client::mobs::{Anim, Brain, MobType, Part};
    use std::sync::Arc;

    fn zombie() -> Mob {
        let kind = Arc::new(MobType {
            shadow: None,
            id: "minecraft:zombie".into(),
            species: Species::Zombie,
            width: 0.6,
            height: 1.95,
            eye_height: 1.74,
            category: "monster".into(),
            max_health: 20.0,
            speed: 0.23,
            flying_speed: 0.0,
            attack_damage: 3.0,
            attack_knockback: 0.0,
            follow_range: 35.0,
            step_height: 0.6,
            armor: 2.0,
            armor_toughness: 0.0,
            knockback_resistance: 0.0,
            jump_strength: 0.42,
            attributes: Arc::default(),
            item_stack_limits: Arc::default(),
            attribute_bounds: Default::default(),
            gravity: 0.08,
            safe_fall_distance: 3.0,
            fall_damage_multiplier: 1.0,
            water_efficiency: 0.0,
            water_slowdown: 0.8,
            air_speed: 0.02,
            baby_scale: 0.5,
            head_rot_speed: 10.0,
            max_head_x_rot: 40.0,
            max_head_y_rot: 75.0,
            ambient_interval: 80,
            flags: Default::default(),
            model: Arc::new(Part {
                name: "root".into(),
                pose: [0.0; 9],
                polygons: Vec::new(),
                children: Vec::new(),
            }),
            layers: Default::default(),
            texture: String::new(),
            brain: Brain::Passive,
            anim: Anim::Humanoid { zombie_arms: true },
            sounds: ["entity.zombie.ambient"; 3],
            sound_overrides: Default::default(),
            food: Arc::default(),
            tempt: Arc::default(),
            passenger_attachments: Vec::new(),
        });
        Mob::new(1, kind, Vec3::ZERO, 0.0)
    }

    #[test]
    fn taken_count_is_one_for_every_slot_so_no_remainder_is_lost() {
        // Armour already split one in Horizon; a hand took the
        // whole stack, which the Bedrock name-only held home
        // then truncated to one in `apply_back`, deleting the
        // rest. Every slot now takes one and leaves the
        // remainder on the ground.
        for slot in [
            Slot::MainHand,
            Slot::OffHand,
            Slot::Head,
            Slot::Chest,
            Slot::Legs,
            Slot::Feet,
        ] {
            assert_eq!(taken_count(slot, 64), 1, "{slot:?}");
            assert_eq!(taken_count(slot, 1), 1, "{slot:?}");
            // An empty stack holds nothing to take, armour
            // slots included (their `limit` alone answers 1).
            assert_eq!(taken_count(slot, 0), 0, "{slot:?}");
        }
    }

    #[test]
    fn ai_step_looting_skips_a_no_ai_mob() {
        let mut m = zombie();
        m.extra.pick_up_loot = true;
        // `zombie()` carries id 1; the ticked lookup is the
        // helper's last gate, read off the set itself so the
        // caller no longer hashes every mob in the level to
        // build a bool the cheap gates usually refuse anyway.
        let ticked: FxHashSet<u32> = [1].into_iter().collect();
        assert!(ai_step_loots(&m, &ticked));
        // NoAI: `aiStep` never runs, so no looting either.
        m.no_ai = true;
        assert!(!ai_step_loots(&m, &ticked));
        // The other gates still hold on their own: not ticked
        // this tick (an empty set, or one holding only another
        // mob's id), and cannot pick up loot.
        m.no_ai = false;
        assert!(!ai_step_loots(&m, &FxHashSet::default()));
        assert!(!ai_step_loots(&m, &[2].into_iter().collect()));
        m.extra.pick_up_loot = false;
        assert!(!ai_step_loots(&m, &ticked));
    }

    #[test]
    fn passenger_reads_mount_not_only_the_dead_bool() {
        let mut m = zombie();
        assert!(!is_passenger(&m));
        // The canonical spelling (the mob snapshot derives
        // passenger from `mount`): a baby zombie jockey must
        // refuse eggs, which reading `extra.passenger` alone
        // never did — nothing writes that bool.
        m.extra.mount = Some(7);
        assert!(is_passenger(&m));
        let egg = ItemTags { egg: true, ..Default::default() };
        assert!(!equip::wants_to_pick_up(
            Species::Zombie, true, is_passenger(&m), "minecraft:egg", egg));
        assert!(equip::wants_to_pick_up(
            Species::Zombie, true, false, "minecraft:egg", egg));
        // The bool spelling still counts on its own.
        m.extra.mount = None;
        m.extra.passenger = true;
        assert!(is_passenger(&m));
    }

    #[test]
    fn empty_is_count_zero_or_air_at_any_count() {
        // The equipment owner's judge, every EMPTY spelling:
        // bare/cave/void air and invalid ids are empty too,
        // not only `minecraft:air` (the deleted local copy).
        for empty in ["minecraft:air", "air", "minecraft:cave_air",
                      "minecraft:void_air", "not an id!"] {
            assert!(!horizon_items::equipment::is_present(
                &ItemStack::new(empty, 3)), "{empty}");
        }
        assert!(!horizon_items::equipment::is_present(
            &ItemStack::new("minecraft:iron_helmet", 0)));
        assert!(horizon_items::equipment::is_present(
            &ItemStack::new("minecraft:iron_helmet", 1)));
    }

    #[test]
    fn occupied_item_reads_a_slot_holding_empty_as_an_empty_slot() {
        let mut m = zombie();
        // Untouched slot.
        assert_eq!(occupied_item(&m, Slot::Head), None);
        // Air put in the slot (equipment storage normalises it
        // away in `set`) must not read as worn gear:
        // `can_replace` answers true against it, and replacing it
        // spends no drop roll and spawns no air entity. This
        // read is the presence proof every materialisation
        // now relies on instead of re-parsing the worn stack.
        m.extra
            .set_slot_stack(Slot::Head.index(), Some(ItemStack::new("minecraft:air", 1)));
        assert_eq!(occupied_item(&m, Slot::Head), None);
        // The count-0 spelling of EMPTY, same reading.
        m.extra.set_slot_stack(
            Slot::Head.index(),
            Some(ItemStack::new("minecraft:iron_helmet", 0)),
        );
        assert_eq!(occupied_item(&m, Slot::Head), None);
        // A real stack is occupied, and materialising it (the
        // drop roll's stack) yields that stack, still present:
        // the overlay must not flip item or count, or dropping
        // the second presence parse would spawn EMPTY.
        m.extra.set_slot_stack(
            Slot::Head.index(),
            Some(ItemStack::new("minecraft:iron_helmet", 1)),
        );
        assert_eq!(occupied_item(&m, Slot::Head), Some("minecraft:iron_helmet"));
        let worn =
            occupied_known_present(&m, Slot::Head).expect("real helmet is worn");
        assert_eq!(&*worn.item, "minecraft:iron_helmet");
        assert_eq!(worn.count, 1);
        assert!(horizon_items::equipment::is_present(&worn));
        // The armour-to-main-hand fallback's predicate: EMPTY in
        // the hand is an empty hand, a stick is not.
        m.extra
            .set_slot_stack(Slot::MainHand.index(), Some(ItemStack::new("minecraft:air", 1)));
        assert_eq!(occupied_item(&m, Slot::MainHand), None);
        m.extra.set_slot_stack(
            Slot::MainHand.index(),
            Some(ItemStack::new("minecraft:stick", 1)),
        );
        assert_eq!(occupied_item(&m, Slot::MainHand), Some("minecraft:stick"));
    }

    #[test]
    fn occupied_item_answers_presence_and_name_like_materialising() {
        // The cheap presence/name read that replaced
        // materialising the worn stack on the name-only paths
        // (armour fallback, drop roll, nautilus / piglin
        // wanted / preferred-weapon / off-hand answers) must
        // agree with materialising on every slot and every
        // EMPTY spelling: the gear overlay rewrites
        // enchantments/trim only, never item/count, so it
        // cannot flip presence or name — which is also what
        // lets the facts/drop paths materialise through
        // `occupied_known_present` without re-running the
        // presence parse on the materialised stack. A
        // disagreement here would let an air/count-0 slot
        // block the fallback, spend a drop roll, answer a tag
        // lookup for a stack that is not worn, or drop an
        // EMPTY stack the old filtering materialiser refused.
        let mut m = zombie();
        for slot in [
            Slot::MainHand,
            Slot::OffHand,
            Slot::Head,
            Slot::Chest,
            Slot::Legs,
            Slot::Feet,
        ] {
            // Untouched slot.
            assert_eq!(occupied_item(&m, slot), None, "{slot:?}");
            for stack in [
                ItemStack::new("minecraft:air", 1),
                ItemStack::new("minecraft:cave_air", 3),
                ItemStack::new("minecraft:iron_helmet", 0),
                ItemStack::new("minecraft:iron_helmet", 1),
                ItemStack::new("minecraft:nautilus_shell", 1),
            ] {
                let name = stack.item.clone();
                let count = stack.count;
                let present = horizon_items::equipment::is_present(&stack);
                m.extra.set_slot_stack(slot.index(), Some(stack));
                assert_eq!(
                    occupied_item(&m, slot),
                    present.then_some(&*name),
                    "{slot:?} {name}"
                );
                if present {
                    // The materialisation the facts/drop paths
                    // now trust without a second presence
                    // parse: same item, same count, still
                    // present under the owner's judge.
                    let worn = occupied_known_present(&m, slot)
                        .expect("present slot materialises");
                    assert_eq!(&*worn.item, &*name, "{slot:?}");
                    assert_eq!(worn.count, count, "{slot:?} {name}");
                    assert!(
                        horizon_items::equipment::is_present(&worn),
                        "{slot:?} {name}"
                    );
                }
            }
            m.extra.set_slot_stack(slot.index(), None);
        }
    }

    fn drop(id: u32) -> ItemEntity {
        ItemEntity {
            attachment_lifetime: Default::default(),
            rotation: [0.0, 0.0],
            join: Default::default(),
            section_order: 0,
            health: 5,
            fire_ticks: 0,
            id,
            stack: ItemStack::new("minecraft:iron_helmet", 1),
            thrower: None,
            target: None,
            position: Vec3::ZERO,
            previous: Vec3::ZERO,
            velocity: Vec3::ZERO,
            on_ground: false,
            fall_distance: 0.0,
            age: 0,
            pickup_delay: 0,
            bob_offset: 0.0,
            ticks: 0,
            needs_sync: false,
            stuck: Vec3::ZERO,
            was_touching_water: false,
            no_gravity: false,
            vertical_collision: false,
            horizontal_collision: false,
            random: horizon_core::random::EntityRandom::own(
                horizon_core::random::LegacyRandom::new(0),
            ),
        }
    }

    #[test]
    fn ground_stack_is_relocated_by_id_after_callbacks() {
        // Scanned at index 1 and still there: charged in place,
        // even with a duplicate id on an earlier row.
        let dropped = [drop(20), drop(20), drop(30)];
        assert_eq!(ground_index(&dropped, 1, 20), Some(1));
        // A callback removed the row before it: the ground
        // stack shifted to 0, and stale index 1 now names the
        // next stack, which must not be shrunk/discarded.
        let dropped = [drop(20), drop(30)];
        assert_eq!(ground_index(&dropped, 1, 20), Some(0));
        // A callback removed the ground stack itself: nothing
        // to charge, whether another stack shifted into its
        // index or it was the last row (the old code indexed
        // past the end there).
        let dropped = [drop(10), drop(30)];
        assert_eq!(ground_index(&dropped, 1, 20), None);
        let dropped = [drop(10)];
        assert_eq!(ground_index(&dropped, 1, 20), None);
    }

    #[test]
    fn taken_item_carries_only_the_taken_count_of_the_scanned_stack() {
        // The pickup order this pins: `on_item_pickup` borrows
        // the whole ground stack (count 64 here), then `take`
        // carries that same copy moved, count cut to what the
        // equip took — the old code cloned the whole
        // `ItemEntity` a second time to make that copy. The
        // entity is otherwise the scanned one: same id, item,
        // position and age, so the animation flies the stack
        // that lay on the ground, not a rebuilt one.
        let mut before = drop(20);
        before.stack.count = 64;
        before.position = Vec3::new(1.0, 2.0, 3.0);
        before.age = 7;
        assert_eq!(before.stack.count, 64);
        let taken = taken_item(before, 1);
        assert_eq!(taken.id, 20);
        assert_eq!(taken.stack.count, 1);
        assert_eq!(&*taken.stack.item, "minecraft:iron_helmet");
        assert_eq!(taken.position, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(taken.age, 7);
        // A whole-stack take keeps the count it was handed.
        let mut before = drop(21);
        before.stack.count = 3;
        assert_eq!(taken_item(before, 3).stack.count, 3);
    }

    #[test]
    fn looting_mob_is_relocated_by_id_after_callbacks() {
        let mob = |id: u32| {
            let mut m = zombie();
            m.id = id;
            m
        };
        // Scanned at index 1 and still there: charged in place,
        // even with a duplicate id on an earlier row.
        let mobs = [mob(20), mob(20), mob(30)];
        assert_eq!(mob_index(&mobs, 1, 20), Some(1));
        // A hook removed the mob before it: the looting mob
        // shifted to 0, and stale index 1 now names the next
        // mob, which must not equip in its place (nor be
        // skipped when the outer walk advances past index 1).
        let mobs = [mob(20), mob(30)];
        assert_eq!(mob_index(&mobs, 1, 20), Some(0));
        // A hook removed the looting mob itself: nothing to
        // equip onto, whether another mob shifted into its
        // index or it was the last row (the old fixed-range
        // walk indexed past the end there).
        let mobs = [mob(10), mob(30)];
        assert_eq!(mob_index(&mobs, 1, 20), None);
        let mobs = [mob(10)];
        assert_eq!(mob_index(&mobs, 1, 20), None);
    }

    #[test]
    fn enchanted_fact_is_is_enchanted_not_a_count() {
        let helmet = |levels: &[(&str, u32)]| {
            let mut stack = ItemStack::new("minecraft:iron_helmet", 1);
            stack.data_mut().enchantments =
                levels.iter().map(|(id, l)| (Arc::from(*id), *l)).collect();
            stack
        };
        let plain = helmet(&[]);
        let one = helmet(&[("minecraft:protection", 1)]);
        let two = helmet(&[
            ("minecraft:protection", 1),
            ("minecraft:unbreaking", 3),
        ]);
        assert_eq!(enchanted_fact(&plain), 0);
        assert_eq!(enchanted_fact(&one), 1);
        // Two enchantments are not "more enchanted" than one:
        // `compareEqualItems` reads `isEnchanted` only.
        assert_eq!(enchanted_fact(&two), 1);
        // So at equal armour, damage decides between enchanted
        // stacks either way round — the raw count replaced the
        // less damaged one-enchantment helmet with the more
        // damaged two-enchantment one, and refused the reverse.
        let facts = |stack: &ItemStack, damage: i32| Facts {
            armor: 2.0,
            enchantments: enchanted_fact(stack),
            damage,
            ..Default::default()
        };
        assert!(!equip::can_replace_current_item(
            &facts(&two, 10),
            Some(&facts(&one, 0)),
            Slot::Head,
            None,
        ));
        assert!(equip::can_replace_current_item(
            &facts(&one, 0),
            Some(&facts(&two, 10)),
            Slot::Head,
            None,
        ));
        // Enchanted still beats plain at equal armour, however
        // damaged (the fall-through vanilla does make).
        assert!(equip::can_replace_current_item(
            &facts(&one, 10),
            Some(&facts(&plain, 0)),
            Slot::Head,
            None,
        ));
    }

    #[test]
    fn custom_name_fact_is_component_presence_not_plain_text() {
        use horizon_core::nbt::Tag;
        let helmet = |name: Option<Tag>| {
            let mut stack = ItemStack::new("minecraft:iron_helmet", 1);
            if let Some(name) = name {
                stack
                    .data_mut()
                    .set_other("minecraft:custom_name", Some(name));
            }
            stack
        };
        // No component data, and data with no name in it:
        // unnamed either way.
        let plain = helmet(None);
        assert!(!custom_name_fact(&plain));
        let mut other_data = helmet(None);
        other_data.data_mut().enchantments =
            [(Arc::from("minecraft:protection"), 1)].into_iter().collect();
        assert!(!custom_name_fact(&other_data));
        // A text name: present, and the plain-text read the
        // fact replaced agreed — it just allocated the name
        // on both stacks of every comparison to say so.
        let named = helmet(Some(Tag::String("Excalibur".into())));
        assert!(named.custom_name().is_some());
        assert!(custom_name_fact(&named));
        // A name that is not text is preserved raw, so the
        // plain-text read answered unnamed; the component
        // `has(CUSTOM_NAME)` sees is still there, and the
        // fact must count it.
        let raw_named = helmet(Some(Tag::Int(7)));
        assert!(raw_named.custom_name().is_none());
        assert!(custom_name_fact(&raw_named));
        // A removal patch is not the component: naming then
        // removing reads unnamed again.
        let mut removed = named.clone();
        removed.data_mut().set_other(
            "!minecraft:custom_name",
            Some(Tag::compound([] as [(&str, Tag); 0])),
        );
        assert!(!custom_name_fact(&removed));
        // So at equal armour/enchantment/damage, a named
        // stack — text or raw — replaces an unnamed one and
        // never the reverse (`compareEqualItems`' last arm).
        let facts = |stack: &ItemStack| Facts {
            armor: 2.0,
            custom_name: custom_name_fact(stack),
            ..Default::default()
        };
        for named in [&named, &raw_named] {
            assert!(equip::can_replace_current_item(
                &facts(named),
                Some(&facts(&plain)),
                Slot::Head,
                None,
            ));
            assert!(!equip::can_replace_current_item(
                &facts(&plain),
                Some(&facts(named)),
                Slot::Head,
                None,
            ));
        }
    }

    #[test]
    fn restarted_scan_skips_only_already_tested_stacks() {
        // The skip that motivated the restart: drops [10, 20, 30],
        // the mob tested 10, equipped 20, and a hook removed 20
        // together with 10 — 30 shifted from index 2 to 0, before
        // the stale j=1, and continuing there skipped it. The
        // restart from 0 must visit 30 but not retest 10 or 20
        // (vanilla's snapshot tests each stack once; a refused
        // stack can become equippable after a later equip).
        let mut seen = Seen::new();
        seen.push(10);
        seen.push(20);
        assert!(already_tested(&seen, true, 10));
        assert!(already_tested(&seen, true, 20));
        assert!(!already_tested(&seen, true, 30));
        // Before any restart nothing is skipped, even a stack
        // already in `seen` (a duplicate id later in the list is
        // still tested on the first pass).
        assert!(!already_tested(&seen, false, 10));
        assert!(!already_tested(&Seen::new(), true, 10));
    }

    #[test]
    fn scan_skips_refuses_exactly_the_unlootable_stacks() {
        // The cheapest-first order behind the tick scan
        // (already-tested, delay/health fields and reach box
        // in `scan_skips`, then the `RefusedPlain` memo, and
        // only then the `is_present` identifier parse) must
        // refuse exactly what the old order — presence before
        // the memo — refused: a live, present stack in reach
        // is tested, and each refusal arm alone skips it.
        // `decision` is the tick's composed skip in its new
        // order; the old order is asserted equal for every
        // stack below, memo hits included.
        let reach = Aabb::new(Vec3::new(-1.0, -1.0, -1.0), Vec3::new(1.0, 2.0, 1.0));
        let seen = Seen::new();
        let refused = RefusedPlain::new();
        let decision =
            |e: &ItemEntity, seen: &Seen, restarted: bool, refused: &RefusedPlain| {
                scan_skips(e, reach, seen, restarted)
                    || refused.refuses(&e.stack)
                    || !horizon_items::equipment::is_present(&e.stack)
            };
        let loot = drop(20);
        assert!(!scan_skips(&loot, reach, &seen, false));
        assert!(!decision(&loot, &seen, false, &refused));
        // Pickup delay and dead entity.
        let mut delayed = drop(20);
        delayed.pickup_delay = 1;
        assert!(scan_skips(&delayed, reach, &seen, false));
        let mut dead = drop(20);
        dead.health = 0;
        assert!(scan_skips(&dead, reach, &seen, false));
        // Out of reach, however live and present.
        let mut far = drop(20);
        far.position = Vec3::new(10.0, 0.0, 0.0);
        assert!(scan_skips(&far, reach, &seen, false));
        // EMPTY in reach: air at any count, and count 0. The
        // cheap arms pass both — presence is the caller's
        // arm now, after the memo — and the composed
        // decision still refuses both.
        let mut air = drop(20);
        air.stack = ItemStack::new("minecraft:air", 3);
        assert!(!scan_skips(&air, reach, &seen, false));
        assert!(decision(&air, &seen, false, &refused));
        let mut spent = drop(20);
        spent.stack.count = 0;
        assert!(!scan_skips(&spent, reach, &seen, false));
        assert!(decision(&spent, &seen, false, &refused));
        // Already tested skips only on a restarted scan; the
        // same stack on the first pass is still tested, so a
        // duplicate id later in the list is not refused early.
        let mut seen = Seen::new();
        seen.push(20);
        assert!(scan_skips(&loot, reach, &seen, true));
        assert!(!scan_skips(&loot, reach, &seen, false));
        assert!(!scan_skips(&drop(21), reach, &seen, true));
        // The memo arm, before presence: a plain copy of a
        // refused stack skips on the memo alone — at another
        // count, and even at count 0, which the presence arm
        // refused before — while a copy the memo does not
        // match (different damage) is still tested, and air
        // still falls through the memo to presence.
        let mut refused = RefusedPlain::new();
        refused.record(&ItemStack::new("minecraft:iron_helmet", 1));
        assert!(refused.refuses(&loot.stack));
        assert!(decision(&loot, &Seen::new(), false, &refused));
        assert!(refused.refuses(&spent.stack));
        assert!(decision(&spent, &Seen::new(), false, &refused));
        let mut other_damage = drop(20);
        other_damage.stack.damage = 1;
        assert!(!refused.refuses(&other_damage.stack));
        assert!(!decision(&other_damage, &Seen::new(), false, &refused));
        assert!(!refused.refuses(&air.stack));
        assert!(decision(&air, &Seen::new(), false, &refused));
        // New order, old answer, for every stack above under
        // both memos: cheap, memo and presence are pure
        // predicates, so moving presence last changes only
        // what a memo hit pays, never which stacks are
        // tested.
        let empty_memo = RefusedPlain::new();
        for e in [&loot, &delayed, &dead, &far, &air, &spent, &other_damage] {
            for memo in [&empty_memo, &refused] {
                let cheap = scan_skips(e, reach, &Seen::new(), false);
                let present = horizon_items::equipment::is_present(&e.stack);
                assert_eq!(
                    decision(e, &Seen::new(), false, memo),
                    cheap || !present || memo.refuses(&e.stack),
                    "id={} item={}",
                    e.id,
                    e.stack.item
                );
            }
        }
    }

    #[test]
    fn seen_ids_stay_inline_until_the_pile_outgrows_them() {
        // The allocation this pins away: `seen` used to be a
        // `Vec` that heap-allocated on the first tested stack
        // of every looting mob every tick, read only after a
        // restart the common pass never takes. The first
        // inline-room ids must not touch the spill (its empty
        // `Vec` never allocates), and every id — inline,
        // spilled, duplicate, and id 0, which the zero-filled
        // inline room must not invent before it is pushed —
        // must still answer the restart skip exactly.
        let mut seen = Seen::new();
        assert!(!seen.contains(0));
        for id in 0..8 {
            seen.push(id);
        }
        assert!(seen.spill.is_empty());
        assert_eq!(seen.spill.capacity(), 0);
        for id in 0..8 {
            assert!(already_tested(&seen, true, id), "{id}");
        }
        assert!(!already_tested(&seen, true, 8));
        // Past the inline room the spill keeps the rest, so a
        // large pile's restart skips every tested stack, not
        // only the first few.
        for id in 8..40 {
            seen.push(id);
        }
        seen.push(8);
        for id in 0..40 {
            assert!(already_tested(&seen, true, id), "{id}");
        }
        assert!(!already_tested(&seen, true, 40));
        assert!(!already_tested(&seen, false, 8));
    }

    #[test]
    fn refused_plain_copies_refuse_again_until_an_equip_clears_them() {
        // The equip attempts this pins away: every plain copy
        // of a refused stack in a pile paid the clone, the
        // equippable lookup and both stacks' facts again for
        // the same refusal. The memo must match exactly the
        // copies whose refusal the signature decides — same
        // item, same damage, no component data, any count —
        // and nothing else.
        let plain = |item: &str, count: u32, damage: u32| {
            let mut stack = ItemStack::new(item, count);
            stack.damage = damage;
            stack
        };
        let mut refused = RefusedPlain::new();
        assert!(!refused.refuses(&plain("minecraft:bow", 1, 5)));
        refused.record(&plain("minecraft:bow", 1, 5));
        // The same copy at another count: count decides only
        // presence and how many a success takes, never the
        // refusal, so it is the same signature.
        assert!(refused.refuses(&plain("minecraft:bow", 64, 5)));
        // Damage is read by the equal-items tie-break, and a
        // different item is a different attempt entirely.
        assert!(!refused.refuses(&plain("minecraft:bow", 1, 6)));
        assert!(!refused.refuses(&plain("minecraft:iron_helmet", 1, 5)));
        // Component data can carry the very thing a refusal
        // turned on (enchantments, a name, modifiers, an
        // equippable component), so a stack carrying any is
        // neither matched nor recorded, however plain its
        // item and damage look.
        let mut enchanted = plain("minecraft:bow", 1, 5);
        enchanted.data_mut().enchantments =
            [(Arc::from("minecraft:power"), 1)].into_iter().collect();
        assert!(!refused.refuses(&enchanted));
        refused.record(&enchanted);
        assert!(!refused.refuses(&plain("minecraft:bow", 1, 6)));
        // A successful equip clears every refusal: the mob
        // state they were judged against has changed, and the
        // next copy must be judged against the new equipment.
        refused.clear();
        assert!(!refused.refuses(&plain("minecraft:bow", 1, 5)));
        // The inline ring holds the last few signatures and
        // evicts the oldest: an interleaved pile wider than
        // the ring retests the evicted kind, as before, while
        // the kinds still held keep refusing.
        for item in [
            "minecraft:bow",
            "minecraft:iron_helmet",
            "minecraft:iron_sword",
            "minecraft:shield",
            "minecraft:golden_axe",
        ] {
            refused.record(&plain(item, 1, 0));
        }
        assert!(!refused.refuses(&plain("minecraft:bow", 1, 0)));
        for item in [
            "minecraft:iron_helmet",
            "minecraft:iron_sword",
            "minecraft:shield",
            "minecraft:golden_axe",
        ] {
            assert!(refused.refuses(&plain(item, 1, 0)), "{item}");
        }
    }

    #[test]
    fn ai_step_looting_skips_species_with_their_own_loops() {
        let mut m = zombie();
        m.extra.pick_up_loot = true;
        let ticked: FxHashSet<u32> = [m.id].into_iter().collect();
        // Loot-carrying by default, but served by their own
        // passes: this loop's `wants_to_pick_up` is false for
        // them by species alone, so it must not scan for them.
        for species in [
            Species::Villager,
            Species::Piglin,
            Species::Fox,
            Species::Panda,
            Species::Dolphin,
            Species::Allay,
            Species::Creeper,
        ] {
            Arc::make_mut(&mut m.kind).species = species;
            assert!(!generic_looting_species(species), "{species:?}");
            assert!(!ai_step_loots(&m, &ticked), "{species:?}");
        }
        // Every species the generic loop serves still loots.
        for species in [
            Species::Zombie,
            Species::Husk,
            Species::Drowned,
            Species::ZombieVillager,
            Species::Skeleton,
            Species::Stray,
            Species::Bogged,
            Species::Parched,
            Species::WitherSkeleton,
            Species::ZombifiedPiglin,
            Species::PiglinBrute,
        ] {
            Arc::make_mut(&mut m.kind).species = species;
            assert!(generic_looting_species(species), "{species:?}");
            assert!(ai_step_loots(&m, &ticked), "{species:?}");
        }
    }

    #[test]
    fn pickup_tag_needs_masks_only_tags_wants_never_reads() {
        // The common looter needs no tag lookup at all; the
        // overlaps (drowned baby passenger, wither skeleton)
        // need two.
        assert_eq!(
            pickup_tag_needs(Species::Zombie, false, false),
            ItemTags::default()
        );
        assert_eq!(
            pickup_tag_needs(Species::Zombie, true, false),
            ItemTags::default()
        );
        assert_eq!(
            pickup_tag_needs(Species::Drowned, true, true),
            ItemTags { spear: true, egg: true, ..Default::default() }
        );
        assert_eq!(
            pickup_tag_needs(Species::WitherSkeleton, false, false),
            ItemTags { spear: true, disliked_weapon: true, ..Default::default() }
        );
        assert_eq!(
            pickup_tag_needs(Species::PiglinBrute, false, false),
            ItemTags::default()
        );
        // Masking by the needs never changes the answer, for
        // every species/baby/passenger/tag/item combination:
        // a masked-out tag is one `wants_to_pick_up` cannot
        // read on that branch.
        for species in [
            Species::Zombie,
            Species::Husk,
            Species::Drowned,
            Species::ZombieVillager,
            Species::Skeleton,
            Species::Stray,
            Species::Bogged,
            Species::Parched,
            Species::WitherSkeleton,
            Species::ZombifiedPiglin,
            Species::PiglinBrute,
            Species::Fox,
            Species::Piglin,
        ] {
            for baby in [false, true] {
                for passenger in [false, true] {
                    let needs = pickup_tag_needs(species, baby, passenger);
                    for bits in 0..8 {
                        let full = ItemTags {
                            spear: bits & 1 != 0,
                            egg: bits & 2 != 0,
                            disliked_weapon: bits & 4 != 0,
                        };
                        let masked = ItemTags {
                            spear: full.spear && needs.spear,
                            egg: full.egg && needs.egg,
                            disliked_weapon: full.disliked_weapon
                                && needs.disliked_weapon,
                        };
                        for item in [
                            "minecraft:golden_axe",
                            "minecraft:glow_ink_sac",
                            "minecraft:egg",
                            "minecraft:iron_sword",
                        ] {
                            assert_eq!(
                                equip::wants_to_pick_up(
                                    species, baby, passenger, item, full
                                ),
                                equip::wants_to_pick_up(
                                    species, baby, passenger, item, masked
                                ),
                                "{species:?} baby={baby} passenger={passenger} \
                                 bits={bits} item={item}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn plain_copy_of_the_worn_stack_refuses_without_facts() {
        // The refusal this pins away: a skeleton in a pile of
        // dropped bows (a zombie in dropped helmets, a brute
        // weighing a golden axe against its own) paid the
        // worn stack's clone and gear overlay plus both
        // stacks' `stack_facts` on the first copy of every
        // tick, for a compare identical plain facts can only
        // lose. The shortcut must match exactly the copies
        // whose facts tie or favour the worn stack.
        let plain = |item: &str, count: u32, damage: u32| {
            let mut stack = ItemStack::new(item, count);
            stack.damage = damage;
            stack
        };
        let worn = plain("minecraft:bow", 1, 5);
        assert!(plain_copy_of_worn(&plain("minecraft:bow", 1, 5), &worn));
        // Count is read by no fact or compare arm (presence
        // is proved before the shortcut is asked), so a
        // whole ground stack of copies is still a plain copy.
        assert!(plain_copy_of_worn(&plain("minecraft:bow", 64, 5), &worn));
        // Less damaged wins the equal-items tie-break and a
        // different item is a different compare entirely:
        // neither may shortcut. More damaged loses that
        // tie-break just as surely as equally damaged, so it
        // shortcuts too — a pile's copies rarely share one
        // damage value, and each varying copy used to pay
        // the full facts compare for this same refusal.
        assert!(!plain_copy_of_worn(&plain("minecraft:bow", 1, 4), &worn));
        assert!(plain_copy_of_worn(&plain("minecraft:bow", 1, 6), &worn));
        assert!(!plain_copy_of_worn(
            &plain("minecraft:iron_sword", 1, 5),
            &worn
        ));
        // Component data on either side can carry exactly
        // what the compare reads (enchantments, a name,
        // modifiers, a binding curse), so an enchanted copy
        // and a worn stack with stored data both take the
        // full compare.
        let mut enchanted = plain("minecraft:bow", 1, 5);
        enchanted.data_mut().enchantments =
            [(Arc::from("minecraft:power"), 1)].into_iter().collect();
        assert!(!plain_copy_of_worn(&enchanted, &worn));
        assert!(!plain_copy_of_worn(&plain("minecraft:bow", 1, 5), &enchanted));
        // And the answer the shortcut gives is the full
        // compare's, in every slot: identical facts lose,
        // and so do plain facts against the worn stack the
        // gear overlay made enchanted or binding-cursed —
        // the only ways materialising it can move its facts
        // from the stored plain stack the shortcut read.
        let candidate = Facts {
            armor: 2.0,
            armor_toughness: 1.0,
            attack_damage: 6.0,
            damage: 5,
            ..Default::default()
        };
        for slot in [
            Slot::MainHand,
            Slot::OffHand,
            Slot::Head,
            Slot::Chest,
            Slot::Legs,
            Slot::Feet,
        ] {
            for worn_facts in [
                candidate,
                Facts { enchantments: 1, ..candidate },
                Facts { prevents_armor_change: true, ..candidate },
                Facts {
                    enchantments: 1,
                    prevents_armor_change: true,
                    ..candidate
                },
            ] {
                assert!(
                    !equip::can_replace_current_item(
                        &candidate,
                        Some(&worn_facts),
                        slot,
                        None,
                    ),
                    "{slot:?} {worn_facts:?}"
                );
                // The piglin delegate answers the same on its
                // tied wanted pair.
                assert!(
                    !piglin_replace(true, true, &candidate, &worn_facts, slot, None),
                    "{slot:?} {worn_facts:?}"
                );
            }
        }
    }

    #[test]
    fn facts_free_replace_matches_the_full_compare_where_it_answers() {
        // The short-circuit that lets `can_replace` skip both
        // `stack_facts` calls must answer exactly what the full
        // compare answers, whatever the facts would have said:
        // an occupied off hand, and a main hand whose
        // preferred-weapon pair differs.
        let strong = Facts {
            armor: 10.0,
            armor_toughness: 10.0,
            attack_damage: 10.0,
            enchantments: 1,
            custom_name: true,
            ..Default::default()
        };
        let weak = Facts {
            damage: 10,
            prevents_armor_change: true,
            ..Default::default()
        };
        for slot in [
            Slot::MainHand,
            Slot::OffHand,
            Slot::Head,
            Slot::Chest,
            Slot::Legs,
            Slot::Feet,
        ] {
            for preferred in [
                None,
                Some((true, false)),
                Some((false, true)),
                Some((true, true)),
                Some((false, false)),
            ] {
                let Some(answer) = facts_free_replace(slot, preferred) else {
                    continue;
                };
                for (new, worn) in [(&strong, &weak), (&weak, &strong), (&strong, &strong)] {
                    assert_eq!(
                        answer,
                        equip::can_replace_current_item(new, Some(worn), slot, preferred),
                        "{slot:?} preferred={preferred:?}"
                    );
                }
            }
        }
        // Where the facts decide, the short-circuit must not
        // answer: armour (preferred ignored there), a tied
        // preferred pair, and no preferred pair at all.
        assert_eq!(facts_free_replace(Slot::Head, Some((true, false))), None);
        assert_eq!(facts_free_replace(Slot::MainHand, Some((true, true))), None);
        assert_eq!(facts_free_replace(Slot::MainHand, Some((false, false))), None);
        assert_eq!(facts_free_replace(Slot::MainHand, None), None);
    }

    #[test]
    fn piglin_brute_replace_is_wanted_first_not_attack_first() {
        // Wanted is loved, or a preferred weapon for an adult
        // only: a baby's crossbow is not wanted, its golden axe
        // (loved) still is.
        assert!(piglin_wanted(true, false, true));
        assert!(piglin_wanted(false, true, false));
        assert!(!piglin_wanted(false, true, true));
        assert!(!piglin_wanted(false, false, false));
        let weapon = |attack_damage: f64| Facts {
            attack_damage,
            ..Default::default()
        };
        // The brute's one pickup, a golden axe (loved, wanted,
        // not a preferred weapon), against a stronger non-gold
        // weapon (unwanted): vanilla swaps it in on wanted
        // alone — the generic compare refused it on attack.
        assert!(piglin_replace(
            true,
            false,
            &weapon(6.0),
            &weapon(10.0),
            Slot::MainHand,
            Some((false, false)),
        ));
        // And never the other way round, however strong the
        // unwanted candidate is.
        assert!(!piglin_replace(
            false,
            true,
            &weapon(10.0),
            &weapon(6.0),
            Slot::MainHand,
            Some((false, false)),
        ));
        // Both wanted — the golden axe against a held crossbow
        // (preferred, so wanted): the delegate's preferred pair
        // keeps the crossbow, where attack alone (6 over the
        // crossbow's 0) swapped it away.
        assert!(!piglin_replace(
            true,
            true,
            &weapon(6.0),
            &weapon(0.0),
            Slot::MainHand,
            Some((false, true)),
        ));
        // Both wanted and neither preferred (axe against axe):
        // the delegate decides, here on damage at equal attack.
        let damaged = Facts {
            attack_damage: 6.0,
            damage: 10,
            ..Default::default()
        };
        assert!(piglin_replace(
            true,
            true,
            &weapon(6.0),
            &damaged,
            Slot::MainHand,
            Some((false, false)),
        ));
        assert!(!piglin_replace(
            true,
            true,
            &damaged,
            &weapon(6.0),
            Slot::MainHand,
            Some((false, false)),
        ));
        // Neither wanted: plain `Mob.canReplaceCurrentItem`.
        assert!(piglin_replace(
            false,
            false,
            &weapon(10.0),
            &weapon(6.0),
            Slot::MainHand,
            Some((false, false)),
        ));
    }

    #[test]
    fn same_item_preferred_pair_ties_without_a_tag_answer() {
        // The lookups this pins away: a skeleton weighing a
        // ground bow against its own bow paid two tag lookups
        // per tick to learn the pair ties. Same item name on
        // both sides must answer `None` (the facts decide),
        // different items must answer the catalog's pair, and
        // different spellings of one item still ask — the
        // catalog's normalisation ties those, not the shortcut.
        use std::collections::{HashMap, HashSet};
        let items = Items::for_tests(HashMap::from([(
            "minecraft:skeleton_preferred_weapons".to_string(),
            HashSet::from(["minecraft:bow".to_string()]),
        )]));
        let tag = "minecraft:skeleton_preferred_weapons";
        assert_eq!(
            preferred_pair(&items, tag, "minecraft:bow", "minecraft:bow"),
            None
        );
        assert_eq!(
            preferred_pair(&items, tag, "minecraft:iron_sword", "minecraft:iron_sword"),
            None
        );
        assert_eq!(
            preferred_pair(&items, tag, "minecraft:bow", "minecraft:iron_sword"),
            Some((true, false))
        );
        assert_eq!(
            preferred_pair(&items, tag, "minecraft:iron_sword", "minecraft:bow"),
            Some((false, true))
        );
        assert_eq!(
            preferred_pair(&items, tag, "minecraft:stick", "minecraft:iron_sword"),
            Some((false, false))
        );
        assert_eq!(
            preferred_pair(&items, tag, "bow", "minecraft:bow"),
            Some((true, true))
        );
        // `None` must answer exactly as the tied pair it
        // replaces, whatever the facts and slot: armour
        // ignores the pair, an off hand never replaces, and a
        // tied main hand falls through to attack.
        let strong = Facts {
            armor: 10.0,
            armor_toughness: 10.0,
            attack_damage: 10.0,
            enchantments: 1,
            custom_name: true,
            ..Default::default()
        };
        let weak = Facts {
            damage: 10,
            ..Default::default()
        };
        for slot in [
            Slot::MainHand,
            Slot::OffHand,
            Slot::Head,
            Slot::Chest,
            Slot::Legs,
            Slot::Feet,
        ] {
            for tied in [true, false] {
                for (new, worn) in [(&strong, &weak), (&weak, &strong), (&strong, &strong)] {
                    assert_eq!(
                        equip::can_replace_current_item(new, Some(worn), slot, None),
                        equip::can_replace_current_item(
                            new,
                            Some(worn),
                            slot,
                            Some((tied, tied)),
                        ),
                        "{slot:?} tied={tied}"
                    );
                }
            }
        }
    }

    #[test]
    fn piglin_tag_answers_match_the_eager_lookups() {
        // The lazy tag answers behind the brute's replace
        // check must decide exactly what asking all four
        // lookups up front decided — wanted on both sides,
        // and the delegate's preferred pair wherever a
        // delegate actually reads it — while asking none of
        // them for the same item on both sides and leaving a
        // loved (or baby) side's preferred answer unasked
        // until a delegate needs it.
        use std::collections::{HashMap, HashSet};
        let items = Items::for_tests(HashMap::from([
            (
                "minecraft:piglin_loved".to_string(),
                HashSet::from([
                    "minecraft:golden_axe".to_string(),
                    "minecraft:golden_sword".to_string(),
                ]),
            ),
            (
                "minecraft:piglin_preferred_weapons".to_string(),
                HashSet::from([
                    "minecraft:crossbow".to_string(),
                    "minecraft:golden_sword".to_string(),
                ]),
            ),
        ]));
        // The unasked answers, observable in the cell the
        // delegate's pair later fills: loved asks no
        // preferred lookup, a baby's wanted answer asks none
        // either, and an adult non-loved side asks exactly
        // its own.
        let mut asked = None;
        assert!(piglin_wanted_asked(&items, "minecraft:golden_axe", false, &mut asked));
        assert_eq!(asked, None);
        assert!(!piglin_wanted_asked(&items, "minecraft:crossbow", true, &mut asked));
        assert_eq!(asked, None);
        assert!(piglin_wanted_asked(&items, "minecraft:crossbow", false, &mut asked));
        assert_eq!(asked, Some(true));
        let mut asked = None;
        assert!(!piglin_wanted_asked(&items, "minecraft:iron_sword", false, &mut asked));
        assert_eq!(asked, Some(false));
        // Every pairing of loved-only, preferred-only, both,
        // and neither, baby and adult, against the eager form.
        let strong = Facts {
            armor: 10.0,
            attack_damage: 10.0,
            ..Default::default()
        };
        let weak = Facts {
            damage: 10,
            ..Default::default()
        };
        for candidate in [
            "minecraft:golden_axe",
            "minecraft:crossbow",
            "minecraft:golden_sword",
            "minecraft:iron_sword",
            "minecraft:stick",
        ] {
            for current in [
                "minecraft:golden_axe",
                "minecraft:crossbow",
                "minecraft:golden_sword",
                "minecraft:iron_sword",
                "minecraft:stick",
            ] {
                for baby in [false, true] {
                    let eager_wanted = |item: &str| {
                        piglin_wanted(
                            items.item_in_tag("minecraft:piglin_loved", item),
                            items.item_in_tag(
                                "minecraft:piglin_preferred_weapons",
                                item,
                            ),
                            baby,
                        )
                    };
                    let eager_pair = Some((
                        items.item_in_tag(
                            "minecraft:piglin_preferred_weapons",
                            candidate,
                        ),
                        items.item_in_tag(
                            "minecraft:piglin_preferred_weapons",
                            current,
                        ),
                    ));
                    let (new_wanted, current_wanted, preferred) =
                        piglin_tag_answers(&items, candidate, current, baby);
                    // Wanted ties or mismatches exactly as the
                    // eager answers do; the same item ties
                    // without any lookup at all.
                    assert_eq!(
                        new_wanted == current_wanted,
                        eager_wanted(candidate) == eager_wanted(current),
                        "{candidate} vs {current} baby={baby}"
                    );
                    if candidate != current {
                        assert_eq!(new_wanted, eager_wanted(candidate));
                        assert_eq!(current_wanted, eager_wanted(current));
                    }
                    if new_wanted != current_wanted || candidate == current {
                        // No delegate reads a pair here.
                        assert_eq!(preferred, None, "{candidate} vs {current}");
                    } else {
                        assert_eq!(preferred, eager_pair, "{candidate} vs {current}");
                    }
                    // And the decision itself is the eager
                    // decision, facts and slot whatever they are.
                    for slot in [Slot::MainHand, Slot::OffHand, Slot::Head] {
                        for (new, worn) in
                            [(&strong, &weak), (&weak, &strong), (&strong, &strong)]
                        {
                            assert_eq!(
                                piglin_replace(
                                    new_wanted,
                                    current_wanted,
                                    new,
                                    worn,
                                    slot,
                                    preferred,
                                ),
                                piglin_replace(
                                    eager_wanted(candidate),
                                    eager_wanted(current),
                                    new,
                                    worn,
                                    slot,
                                    eager_pair,
                                ),
                                "{candidate} vs {current} baby={baby} {slot:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn worn_binding_curse_refuses_before_candidate_facts() {
        // `can_replace` now reads the worn facts first and
        // refuses on a binding-cursed worn armour piece
        // without asking for the candidate's facts at all.
        // That is safe only if the full compare refuses
        // there whatever the candidate's facts (or the
        // preferred pair) say, and only there: off armour
        // the fact is masked and the hand arms never read
        // it, and a piglin wanted mismatch — answered before
        // any facts in `can_replace` — still replaces a
        // cursed unwanted piece, as vanilla's override does.
        let strong = Facts {
            armor: 10.0,
            armor_toughness: 10.0,
            attack_damage: 10.0,
            enchantments: 1,
            custom_name: true,
            ..Default::default()
        };
        let cursed = Facts {
            prevents_armor_change: true,
            ..Default::default()
        };
        let plain = Facts::default();
        for slot in [Slot::Head, Slot::Chest, Slot::Legs, Slot::Feet] {
            assert!(worn_refuses_armor_change(slot, &cursed), "{slot:?}");
            assert!(!worn_refuses_armor_change(slot, &plain), "{slot:?}");
            for preferred in [None, Some((true, false)), Some((false, true))] {
                assert!(
                    !equip::can_replace_current_item(
                        &strong,
                        Some(&cursed),
                        slot,
                        preferred,
                    ),
                    "{slot:?} preferred={preferred:?}"
                );
            }
            // The delegate refuses too, both-wanted included.
            assert!(!piglin_replace(true, true, &strong, &cursed, slot, None));
            assert!(!piglin_replace(false, false, &strong, &cursed, slot, None));
        }
        for slot in [Slot::MainHand, Slot::OffHand] {
            assert!(!worn_refuses_armor_change(slot, &cursed), "{slot:?}");
        }
        // A wanted mismatch never reaches the binding check.
        assert!(piglin_replace(true, false, &strong, &cursed, Slot::Head, None));
        assert!(!piglin_replace(false, true, &strong, &plain, Slot::Head, None));
    }

    #[test]
    fn prevents_armor_change_fact_is_masked_off_armour() {
        // `stack_facts` now reports `prevents_armor_change`
        // only for armour slots, skipping the enchantment
        // walk on every weapon comparison. That is safe only
        // if the compare never reads the fact off armour:
        // masking it on either stack must not change any
        // hand answer, whatever the other facts say.
        let strong = Facts {
            armor: 10.0,
            armor_toughness: 10.0,
            attack_damage: 10.0,
            enchantments: 1,
            custom_name: true,
            prevents_armor_change: true,
            ..Default::default()
        };
        let weak = Facts {
            damage: 10,
            prevents_armor_change: true,
            ..Default::default()
        };
        let masked = |f: &Facts| Facts {
            prevents_armor_change: false,
            ..*f
        };
        for slot in [Slot::MainHand, Slot::OffHand] {
            for preferred in [
                None,
                Some((true, false)),
                Some((false, true)),
                Some((true, true)),
            ] {
                for (new, worn) in [(&strong, &weak), (&weak, &strong), (&strong, &strong)] {
                    assert_eq!(
                        equip::can_replace_current_item(new, Some(worn), slot, preferred),
                        equip::can_replace_current_item(
                            &masked(new),
                            Some(&masked(worn)),
                            slot,
                            preferred,
                        ),
                        "{slot:?} preferred={preferred:?}"
                    );
                }
            }
        }
        // On armour the fact is the whole answer against a
        // binding-cursed worn piece, however strong the
        // candidate — which is why `stack_facts` still pays
        // the walk there.
        for slot in [Slot::Head, Slot::Chest, Slot::Legs, Slot::Feet] {
            assert!(
                !equip::can_replace_current_item(&strong, Some(&weak), slot, None),
                "{slot:?}"
            );
            assert!(
                equip::can_replace_current_item(&strong, Some(&masked(&weak)), slot, None),
                "{slot:?}"
            );
        }
    }

    #[test]
    fn attribute_needs_masks_only_numbers_the_compare_never_reads() {
        // `attributes` now modifier-adjusts only these numbers
        // per slot (an off hand skips the modifier lookup
        // entirely); the rest stay at the mob's base. That is
        // safe only if masking them cannot change any compare
        // answer, whatever the unmasked numbers would have said.
        for slot in [Slot::Head, Slot::Chest, Slot::Legs, Slot::Feet] {
            assert_eq!(attribute_needs(slot), (true, true, false), "{slot:?}");
        }
        assert_eq!(attribute_needs(Slot::MainHand), (false, false, true));
        assert_eq!(attribute_needs(Slot::OffHand), (false, false, false));
        let strong = Facts {
            armor: 10.0,
            armor_toughness: 10.0,
            attack_damage: 10.0,
            enchantments: 1,
            custom_name: true,
            ..Default::default()
        };
        let weak = Facts {
            damage: 10,
            ..Default::default()
        };
        // The masked shape: unread numbers at one shared base
        // (the mob's) on both stacks, read numbers untouched.
        let masked = |f: &Facts, slot: Slot| {
            let needs = attribute_needs(slot);
            Facts {
                armor: if needs.0 { f.armor } else { 2.0 },
                armor_toughness: if needs.1 { f.armor_toughness } else { 0.0 },
                attack_damage: if needs.2 { f.attack_damage } else { 3.0 },
                ..*f
            }
        };
        for slot in [
            Slot::MainHand,
            Slot::OffHand,
            Slot::Head,
            Slot::Chest,
            Slot::Legs,
            Slot::Feet,
        ] {
            for preferred in [
                None,
                Some((true, false)),
                Some((false, true)),
                Some((true, true)),
            ] {
                for (new, worn) in [(&strong, &weak), (&weak, &strong), (&strong, &strong)] {
                    assert_eq!(
                        equip::can_replace_current_item(new, Some(worn), slot, preferred),
                        equip::can_replace_current_item(
                            &masked(new, slot),
                            Some(&masked(worn, slot)),
                            slot,
                            preferred,
                        ),
                        "{slot:?} preferred={preferred:?}"
                    );
                }
            }
        }
        // The read numbers still decide where they should: an
        // armour candidate wins on armour alone, a weapon on
        // attack alone — masking must not flatten those.
        assert!(equip::can_replace_current_item(
            &masked(&strong, Slot::Head),
            Some(&masked(&weak, Slot::Head)),
            Slot::Head,
            None,
        ));
        assert!(equip::can_replace_current_item(
            &masked(&strong, Slot::MainHand),
            Some(&masked(&weak, Slot::MainHand)),
            Slot::MainHand,
            None,
        ));
        assert!(!equip::can_replace_current_item(
            &masked(&weak, Slot::MainHand),
            Some(&masked(&strong, Slot::MainHand)),
            Slot::MainHand,
            None,
        ));
    }
}
