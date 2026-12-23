//! Horizon's `AttributeMap`: instance lookup plus the dirty (`updates`)
//! and wire-sync (`sync`) queues, generic over holder/instance handles
//! with the supplier/instance reads behind [`QueryWorld`].
//!
//! Honest wiring (grepped 2026-12-17): the only production caller is
//! `attributes::live::LiveAttributes` in this crate (`get_instance`,
//! `has_attribute`, `has_modifier`, `modifier_value`, `reset_base`,
//! `modified` via its `Dirty` observer, and direct `instances`/
//! `updates`/`sync` field access), plus `stored_effect_attributes`
//! calling `get_instance`. `value`, `dirty_attributes`,
//! `attributes_to_sync`, and `assign_values` have no caller outside
//! this file's tests, so they are `pub(crate)` until an integrator
//! wires them; `LiveAttributes::value` currently re-implements
//! `value`'s dispatch inline instead of calling it (duplicate logic
//! owned by `attributes/live.rs`, not deleted here). This map is also
//! not yet the Bedrock wire owner: `src/packets.rs` uses the separate
//! plain-data `BedrockLiveAttributes` queues, so nothing here reaches
//! an attribute sync packet today. `environment_attributes::AttributeMap`
//! is Horizon's distinct `EnvironmentAttributeMap`, not a duplicate.
use crate::{
    object_open_map::ObjectOpenMap,
    object_open_set::{ObjectKey, ObjectOpenSet},
};

#[derive(Clone, Copy, Debug)]
pub enum ValueKind {
    Computed,
    Base,
}
#[derive(Debug)]
pub enum ModifierValueError<E> {
    /// Cached instances dereference getModifier's result; suppliers instead
    /// report their own missing-attribute/modifier error.
    MissingInstanceModifier,
    World(E),
}
pub trait QueryWorld<H, I> {
    type Error;
    fn supplier_has_attribute(
        &mut self,
        map: &mut AttributeMap<H, I>,
        key: Option<H>,
    ) -> Result<bool, Self::Error>;
    fn supplier_has_modifier(
        &mut self,
        map: &mut AttributeMap<H, I>,
        key: Option<H>,
        id: &str,
    ) -> Result<bool, Self::Error>;
    fn supplier_value(
        &mut self,
        map: &mut AttributeMap<H, I>,
        key: Option<H>,
        kind: ValueKind,
    ) -> Result<f64, Self::Error>;
    fn supplier_modifier_value(
        &mut self,
        map: &mut AttributeMap<H, I>,
        key: Option<H>,
        id: &str,
    ) -> Result<f64, Self::Error>;
    fn instance_value(
        &mut self,
        map: &mut AttributeMap<H, I>,
        instance: I,
        kind: ValueKind,
    ) -> Result<f64, Self::Error>;
    fn instance_modifier(
        &mut self,
        map: &mut AttributeMap<H, I>,
        instance: I,
        id: &str,
    ) -> Result<Option<f64>, Self::Error>;
    fn set_instance_base(
        &mut self,
        map: &mut AttributeMap<H, I>,
        instance: I,
        value: f64,
    ) -> Result<(), Self::Error>;
}

/// Instance handles retain identity independently of map membership: creation
/// queues its instance (through the dirty observer) before `get_instance`
/// inserts it into `instances`, and `modified` queues a handle directly.
#[derive(Clone)]
pub struct AttributeMap<H, I> {
    pub(crate) instances: ObjectOpenMap<H, I>,
    pub(crate) updates: ObjectOpenSet<I>,
    pub(crate) sync: ObjectOpenSet<I>,
}
impl<H, I> Default for AttributeMap<H, I> {
    fn default() -> Self {
        Self {
            instances: ObjectOpenMap::default(),
            updates: ObjectOpenSet::default(),
            sync: ObjectOpenSet::default(),
        }
    }
}
impl<H: ObjectKey + Clone, I: ObjectKey + Clone> AttributeMap<H, I> {
    /// Horizon's `hasAttribute` is `attributes.containsKey(attribute) ||
    /// supplier.hasAttribute(attribute)`: key presence decides, not a
    /// non-null instance. A null-valued entry therefore answers `true`
    /// without consulting the supplier, even though the value/modifier
    /// queries below (which read through `get`) treat that same entry
    /// as absent and fall through to the supplier, as Java does.
    pub fn has_attribute<W: QueryWorld<H, I>>(
        &mut self,
        key: Option<H>,
        world: &mut W,
    ) -> Result<bool, W::Error> {
        if self.instances.contains_key(key.as_ref()) {
            Ok(true)
        } else {
            world.supplier_has_attribute(self, key)
        }
    }
    pub fn has_modifier<W: QueryWorld<H, I>>(
        &mut self,
        key: Option<H>,
        id: &str,
        world: &mut W,
    ) -> Result<bool, W::Error> {
        if let Some(instance) = self.instances.get(key.as_ref()) {
            world
                .instance_modifier(self, instance, id)
                .map(|m| m.is_some())
        } else {
            world.supplier_has_modifier(self, key, id)
        }
    }
    /// Value queries use a cached instance or its supplier prototype. They do
    /// not create an instance or schedule a dirty update.
    pub(crate) fn value<W: QueryWorld<H, I>>(
        &mut self,
        key: Option<H>,
        kind: ValueKind,
        world: &mut W,
    ) -> Result<f64, W::Error> {
        if let Some(instance) = self.instances.get(key.as_ref()) {
            world.instance_value(self, instance, kind)
        } else {
            world.supplier_value(self, key, kind)
        }
    }
    pub fn modifier_value<W: QueryWorld<H, I>>(
        &mut self,
        key: Option<H>,
        id: &str,
        world: &mut W,
    ) -> Result<f64, ModifierValueError<W::Error>> {
        if let Some(instance) = self.instances.get(key.as_ref()) {
            world
                .instance_modifier(self, instance, id)
                .map_err(ModifierValueError::World)?
                .ok_or(ModifierValueError::MissingInstanceModifier)
        } else {
            world
                .supplier_modifier_value(self, key, id)
                .map_err(ModifierValueError::World)
        }
    }
    /// `resetBaseValue`, in Horizon's order: an existing instance is
    /// reset from the supplier's base directly — `hasAttribute` is not
    /// consulted first, so it cannot veto (or fail) a reset Horizon
    /// performs, and a supplier that no longer carries the attribute
    /// surfaces through the base read itself, as in Java. Only with no
    /// instance (a null-valued entry counts as none, as `get` reads it)
    /// does the supplier's `hasAttribute` decide the result; nothing is
    /// created either way.
    pub fn reset_base<W: QueryWorld<H, I>>(
        &mut self,
        key: Option<H>,
        world: &mut W,
    ) -> Result<bool, W::Error> {
        if let Some(instance) = self.instances.get(key.as_ref()) {
            let value = world.supplier_value(self, key, ValueKind::Base)?;
            world.set_instance_base(self, instance, value)?;
            return Ok(true);
        }
        world.supplier_has_attribute(self, key)
    }
    /// AttributeMap dispatches to Map.computeIfAbsent(Function), not fastutil's
    /// Object2ObjectFunction overload. A null mapping is absent for this call;
    /// the ordinary put re-finds its slot after the supplier callback returns.
    /// The callback receives `&mut Self` (creation queues dirty/sync through
    /// it, and nested creation or `assign_values` can install instances), so
    /// it may already have installed an instance for this very key by the
    /// time it returns. That installed instance wins: putting the callback's
    /// return value over it would orphan the installed handle while its
    /// dirty/sync queue entries remain, leaving the queues pointing at an
    /// instance the map no longer holds. Returning the installed instance
    /// also covers a callback that installed one but returned null, so the
    /// caller never sees `None` for a key the map now holds. The discarded
    /// return value is the mirror case: creation queues the instance it
    /// made (the observer fires before `getInstance` inserts it), so when
    /// the installed instance wins, queue entries the callback added for
    /// the discarded handle would point at an instance the map does not
    /// hold and the next refresh/sync would act on it. Those entries are
    /// removed — but only ones this call added: an entry queued before
    /// the call, or a handle the map holds under another key, is not
    /// this call's to drop. That protection lapses for a queue the
    /// callback itself drained or removed entries from: a handle that
    /// was queued before the call, drained with the rest, and then
    /// queued again by creation is an entry this call added, and no
    /// snapshot can tell it apart from one the callback left in place
    /// while removing its neighbours, so an unheld entry in such a
    /// queue is dropped either way rather than left for the next
    /// refresh/sync to act on. The same drop applies when creation
    /// produces nothing for this key — it fails, or returns null with
    /// nothing installed: the creation observer queues the instance it
    /// made before the failure/null is known, so without the drop the
    /// queues would keep a handle the map does not hold and the caller
    /// never received, for the next refresh/sync to act on. The ordinary
    /// success path needs the same drop: creation can queue a second,
    /// discarded handle (its observer fired before it was set aside, or
    /// it was installed and then removed again) before returning the
    /// handle that does get inserted, and that phantom would otherwise
    /// survive precisely because creation succeeded. The returned
    /// handle is held by construction once inserted, so the drop leaves
    /// it, any nested creation, and anything queued before the call.
    pub fn get_instance<E>(
        &mut self,
        key: Option<H>,
        create: impl FnOnce(&mut Self, Option<H>) -> Result<Option<I>, E>,
    ) -> Result<Option<I>, E> {
        if let Some(instance) = self.instances.get(key.as_ref()) {
            return Ok(Some(instance));
        }
        // Whole-queue clones, not just the queued values: dropping a
        // phantom by `remove` would shrink a grown queue table
        // (fastutil removal rehashes down), changing the slot layout
        // and drain order of every later batch versus Horizon, whose
        // queue never held the phantom and never shrank. The clones
        // let `drop_added_unheld` rebuild the queue Horizon would
        // have had instead. An empty queue needs no clone: it
        // contains nothing, so every entry after the callback is an
        // addition, and with no pre-call entry to survive the rebuild
        // always keeps the live table, never the snapshot's.
        let queued_updates = (!self.updates.is_empty()).then(|| self.updates.clone());
        let queued_sync = (!self.sync.is_empty()).then(|| self.sync.clone());
        let instance = match create(self, key.clone()) {
            Ok(instance) => instance,
            Err(error) => {
                // An instance the callback installed for this key
                // before failing is held, as on the success paths.
                let installed = self.instances.get(key.as_ref());
                self.drop_added_unheld(
                    queued_updates.as_ref(),
                    queued_sync.as_ref(),
                    installed.as_ref(),
                );
                return Err(error);
            }
        };
        if let Some(installed) = self.instances.get(key.as_ref()) {
            self.drop_added_unheld(
                queued_updates.as_ref(),
                queued_sync.as_ref(),
                Some(&installed),
            );
            return Ok(Some(installed));
        }
        if instance.is_some() {
            self.instances.put(key, instance.clone());
        }
        self.drop_added_unheld(
            queued_updates.as_ref(),
            queued_sync.as_ref(),
            instance.as_ref(),
        );
        Ok(instance)
    }
    /// Drop queue entries added since the `queued_*` snapshots whose
    /// handle the map does not hold under any key (a null entry is
    /// never held). Entries queued before the call — in a queue the
    /// callback did not drain or remove entries from — and handles
    /// held under another key, a nested creation, stay. Every
    /// `get_instance` creation path pays for this scan, the ordinary
    /// created-and-inserted one included: its returned handle is held
    /// by construction and survives, but a discarded handle queued
    /// alongside it is not and must not.
    ///
    /// A queue with no phantom is left untouched. One with a phantom
    /// is rebuilt from its pre-call clone — pre-call entries the
    /// callback removed stay removed, then the legitimate additions
    /// are re-added — rather than `remove`d in place: removal
    /// shrink-rehashes a grown table once the size drops below a
    /// quarter of its max fill, so a phantom queued into a grown,
    /// cleared queue and then removed left a smaller table whose
    /// slot layout (the refresh/sync drain order) differed from
    /// Horizon's, where the phantom was never queued and the grown
    /// table stands. The rebuilt queue is a fresh set identity, so
    /// a cursor taken before the call cannot resume into it; that
    /// only happens on the phantom path, where in-place removal's
    /// shift would have invalidated the cursor's slots anyway.
    ///
    /// When no pre-call entry survives in the queue, replaying the
    /// removals from the pre-call clone is itself the shrink: a
    /// callback that drained the grown queues the production way —
    /// `clear()`, which keeps the grown table — and then queued a
    /// phantom got a rebuilt table shrunk by the replayed `remove`s,
    /// so the next batch drained in a different order than
    /// Horizon's cleared grown table. That case rebuilds from the
    /// live queue instead: cloning and clearing it keeps exactly
    /// the table the callback's own operations left (grown after a
    /// `clear`, shrunk after removing every entry one by one, as
    /// fastutil leaves each), and only the legitimate additions are
    /// re-added into it. The same live-table rebuild covers a drained
    /// queue whose only held entry left is `known_held` itself — the
    /// instance creation just queued — even when that handle also sat
    /// in the pre-call queue: its presence is explained by this
    /// call's queueing, not by survival, and treating it as a
    /// survivor replayed the drain as `remove`s and shrank the table
    /// the callback's `clear()` had kept grown. A held entry under
    /// another key still counts as a survivor and keeps the
    /// pre-call-clone rebuild, with any unheld entry the drain left
    /// behind removed from the rebuilt queue.
    ///
    /// `known_held` is the handle the map holds for the created key
    /// by construction (inserted, installed by the callback, or
    /// installed before a failure); `None` there holds nothing, so a
    /// null queue entry is never that handle and the scan below must
    /// not read `None == None` as a known-held entry — a creation
    /// that returned or failed with nothing installed could otherwise
    /// leave a null handle it queued directly (the queues are
    /// crate-visible) in both queues for refresh/sync to trip over.
    /// The ordinary creation queues only that handle and removes
    /// nothing, so a scan proving
    /// exactly that — every addition is `known_held`, and either
    /// nothing was removed or nothing but `known_held` carried over
    /// — returns without collecting the held handles or either
    /// queue's additions. A `None` snapshot is an empty pre-call
    /// queue (see `get_instance`).
    fn drop_added_unheld(
        &mut self,
        queued_updates: Option<&ObjectOpenSet<I>>,
        queued_sync: Option<&ObjectOpenSet<I>>,
        known_held: Option<&I>,
    ) {
        // Fast path: no phantom can be present (see above). Removals
        // are counted, not scanned for: of the pre-call entries, the
        // ones still present are the final size minus the additions.
        // The verdict is kept per queue: a queue it clears holds no
        // droppable entry, so the full path below skips it instead
        // of rescanning it just because the other queue tripped.
        let phantom_possible = [(&self.updates, queued_updates), (&self.sync, queued_sync)]
            .map(|(queue, queued)| {
                // A queue that grew by more than one entry gained at
                // least two additions, and at most one of them can be
                // `known_held` (set entries are distinct, and a null
                // entry is never it), so a phantom is possible
                // without probing every carried entry for membership
                // in the snapshot first.
                if queue.len() as usize > queued.map_or(0, |queued| queued.len() as usize) + 1 {
                    return true;
                }
                let mut additions = 0usize;
                let mut carried_known = false;
                for entry in queue.values() {
                    // A null entry is never held, so it is never
                    // `known_held` either — not even when
                    // `known_held` itself is `None` (see above).
                    let is_known = entry.is_some() && entry == known_held;
                    if queued.is_some_and(|queued| queued.contains(entry)) {
                        carried_known |= is_known;
                    } else {
                        additions += 1;
                        if !is_known {
                            return true;
                        }
                    }
                }
                let carried = queue.len() as usize - additions;
                let removed = queued.map_or(0, |queued| queued.len() as usize) - carried;
                removed > 0 && carried > usize::from(carried_known)
            });
        if !phantom_possible[0] && !phantom_possible[1] {
            return;
        }
        let held: Vec<Option<I>> = self
            .instances
            .entries()
            .into_iter()
            .map(|(_, instance)| instance)
            .collect();
        // Held membership is probed once per queued entry below, so
        // a linear scan of `held` per entry is quadratic when both
        // the map and the queues are large. Past a small size the
        // held handles go into a set instead (null entries excluded:
        // a null handle is never held); below it the scan is cheaper
        // than building the set.
        let held_set = (held.len() > 16
            && self.updates.len() as usize + self.sync.len() as usize > 16)
            .then(|| {
                let mut set: ObjectOpenSet<I> = ObjectOpenSet::default();
                for instance in &held {
                    if instance.is_some() {
                        set.add(instance.clone());
                    }
                }
                set
            });
        for ((queue, queued), possible) in [
            (&mut self.updates, queued_updates),
            (&mut self.sync, queued_sync),
        ]
        .into_iter()
        .zip(phantom_possible)
        {
            if !possible {
                continue;
            }
            // Each entry's snapshot membership and held status are
            // resolved once here: the droppable/survivor/rebuild
            // checks below would otherwise repeat the same snapshot
            // hash probe and held-membership check several times
            // per entry.
            let present: Vec<(Option<I>, bool, bool)> = queue
                .values()
                .map(|instance| {
                    let instance = instance.cloned();
                    let was_queued = queued
                        .is_some_and(|queued| queued.contains(instance.as_ref()));
                    let is_held = match &held_set {
                        Some(set) => set.contains(instance.as_ref()),
                        None => instance.as_ref().is_some_and(|handle| {
                            held.iter().any(|held| held.as_ref() == Some(handle))
                        }),
                    };
                    (instance, was_queued, is_held)
                })
                .collect();
            // The callback removed pre-call entries from this queue
            // (a drain, or individual removals): an unheld entry it
            // left or queued again is this call's to drop (see
            // `get_instance`), not a protected pre-call entry. The
            // carried entries are distinct members of the snapshot,
            // so fewer of them than the snapshot held means some
            // pre-call entry is gone — no second scan of the
            // snapshot against the live queue needed.
            let carried = present
                .iter()
                .filter(|(_, was_queued, _)| *was_queued)
                .count();
            let removed =
                queued.is_some_and(|queued| carried < queued.len() as usize);
            let droppable = |(_, was_queued, is_held): &(Option<I>, bool, bool)| {
                !is_held && (removed || !was_queued)
            };
            if !present.iter().any(droppable) {
                continue;
            }
            // A held entry carried over from before the call, other
            // than the one creation just queued, is a survivor whose
            // slot the pre-call clone preserves (see above).
            let survivor = present.iter().any(|(instance, was_queued, is_held)| {
                *is_held && instance.as_ref() != known_held && *was_queued
            });
            let rebuilt = match queued {
                Some(queued) if !removed || survivor => {
                    let mut rebuilt = queued.clone();
                    if removed {
                        // Replay the removals only when entries
                        // actually left: with none removed, `carried`
                        // already counts every snapshot entry still
                        // present, so probing each one against the
                        // live queue was a no-op scan of the whole
                        // snapshot on every phantom rebuild.
                        for entry in queued.values() {
                            if !queue.contains(entry) {
                                rebuilt.remove(entry);
                            }
                        }
                        // Unheld entries the drain left in the queue
                        // sit in the clone as apparent survivors;
                        // they are droppable all the same.
                        for entry in &present {
                            if droppable(entry) {
                                rebuilt.remove(entry.0.as_ref());
                            }
                        }
                    }
                    for (instance, was_queued, is_held) in &present {
                        if !was_queued && *is_held {
                            rebuilt.add(instance.clone());
                        }
                    }
                    rebuilt
                }
                _ => {
                    // No survivor but the created instance itself:
                    // keep the live table (see above) instead of
                    // shrink-rehashing the pre-call clone by
                    // replaying every removal, and re-add only the
                    // entries that are not droppable.
                    let mut rebuilt = queue.clone();
                    rebuilt.clear();
                    for entry in present {
                        if !droppable(&entry) {
                            rebuilt.add(entry.0);
                        }
                    }
                    rebuilt
                }
            };
            *queue = rebuilt;
        }
    }
    /// Horizon's `onAttributeModified`, in its order: the callback
    /// performs instance.getAttribute().value().isClientSyncable()
    /// first, a syncable instance is added to `attributesToSync`, and
    /// only then is it added to the dirty set. The check therefore
    /// runs before either queue gains the entry, so its failure (the
    /// null instance/holder dereference in Java) queues nothing —
    /// adding the dirty entry first left a phantom dirty instance
    /// for the next refresh to trip over. A null instance is never
    /// queued even when the check answers `Ok` for it instead of
    /// modelling that dereference failure as `Err`: Horizon's
    /// dereference is unconditional, so neither queue can gain a
    /// null handle for the refresh or the sync drain to trip over.
    /// The check still runs first, so a callback that does model
    /// the failure propagates it unchanged.
    pub fn modified<E>(
        &mut self,
        instance: Option<I>,
        syncable: impl FnOnce(&mut Self, Option<I>) -> Result<bool, E>,
    ) -> Result<(), E> {
        let is_syncable = syncable(self, instance.clone())?;
        if instance.is_none() {
            return Ok(());
        }
        if is_syncable {
            self.sync.add(instance.clone());
        }
        self.updates.add(instance);
        Ok(())
    }
    /// `getDirtyAttributes`: the live dirty set itself, not a copy, so
    /// the caller (LivingEntity's refresh) can iterate it and clear it
    /// afterwards. Unlike Java's aliased set, the `&mut` borrow means
    /// callbacks cannot queue new entries while it is held; entries
    /// queued after it is released are picked up by the next refresh.
    pub(crate) fn dirty_attributes(&mut self) -> &mut ObjectOpenSet<I> {
        &mut self.updates
    }
    /// `getAttributesToSync`: when non-empty, Horizon copies the pending
    /// set (`new ObjectOpenHashSet<>(attributesToSync)`) and `clear()`s
    /// the live one, so the live queue keeps its grown table and the
    /// next batch lands in a cleared grown set's slot layout (its drain
    /// order is the Bedrock attribute packet order once wired), not a
    /// fresh default table's. `mem::take` reset that table on every
    /// drain. fastutil's copy constructor sizes its table up front
    /// (`arraySize(size, loadFactor)`) and then `addAll`s in live
    /// iteration order, so the copy never rehashes mid-build; adding
    /// into a default table instead rehashes at 25/49/… entries and
    /// reinserts in slot order, which lands colliding entries in
    /// different slots and changes the drained order. `ObjectOpenSet`
    /// has no sized constructor, so the copy's table is first brought
    /// to that size with the entries themselves, then cleared (which
    /// keeps the table) and refilled in live iteration order, exactly
    /// the sized copy. Only the entries the sizing actually needs are
    /// added in that first pass: a batch of 12 or fewer, whose copy
    /// table (16) is smaller than the default (32), needs only six
    /// entries added and one removed to cross the shrink threshold,
    /// 13..=24 entries already
    /// fit the default table so no sizing pass runs at all, and a
    /// larger batch only needs enough entries to trigger the last
    /// growth into its copy table (25 of 40, 49 of 96) — adding the
    /// rest only to clear them again was a second clone and probe of
    /// every handle on each drain. The live set is untouched until
    /// the final `clear`, so both passes iterate it directly instead
    /// of snapshotting the batch into a `Vec` first.
    /// Only 6 or fewer entries still differ: their fastutil copy table
    /// is 8 or smaller, below `ObjectOpenSet`'s 16-slot minimum.
    /// When empty the map keeps its (already grown) storage untouched,
    /// as Java leaves `attributesToSync` in place and returns it. Rust
    /// cannot return that alias alongside `&mut self`, so the empty
    /// result is an owned clone of the live set: it keeps the grown
    /// table (and therefore the slot layout and order of anything
    /// added to it, as additions through Java's alias would land),
    /// while mutating it still does not enqueue into this map.
    /// Queueing stays in `modified`.
    pub(crate) fn attributes_to_sync(&mut self) -> ObjectOpenSet<I> {
        if self.sync.is_empty() {
            return self.sync.clone();
        }
        let count = self.sync.len() as usize;
        let mut drained = ObjectOpenSet::default();
        if count <= 12 {
            // Shrink the default 32-slot table to the copy's 16: removal
            // rehashes down once the size drops below a quarter of the
            // max fill (6), so six sizing entries and one removal cross
            // that threshold whatever the batch size. Adding the whole
            // batch and removing back down to it only cloned and probed
            // handles the clear below discards. Which entry is removed
            // cannot matter: the table is cleared right after, so only
            // its shrunk size survives into the refill.
            for instance in self.sync.values().take(6) {
                drained.add(instance.cloned());
            }
            if let Some(first) = self.sync.values().next() {
                drained.remove(first);
            }
        } else {
            // The copy table is the smallest power of two whose max
            // fill (`table * 3 / 4`) holds the batch. The default
            // table (32) is already that size up to 24 entries; past
            // it, growth fires when an add finds the size at the
            // current max fill, so `target * 3 / 8 + 1` sizing entries
            // (one past the half-table's max fill) land the table on
            // `target` and no more are needed before the clear.
            let mut target = 32usize;
            while count > target * 3 / 4 {
                target *= 2;
            }
            let sizing = if target > 32 { target * 3 / 8 + 1 } else { 0 };
            for instance in self.sync.values().take(sizing) {
                drained.add(instance.cloned());
            }
        }
        drained.clear();
        for instance in self.sync.values() {
            drained.add(instance.cloned());
        }
        self.sync.clear();
        drained
    }
    /// `assignValues(AttributeMap)`: for every entry of `other`, resolve this
    /// map's instance for the key (creating it through the supplier callback
    /// when absent, as `getInstance` does) and `replaceFrom` the source
    /// instance. A null target — this map's supplier has no such attribute,
    /// so `getInstance` created nothing — skips the entry, as Java's
    /// `if (instance != null)` guard does: assigning onto an entity type
    /// that lacks one of the source's attributes must neither fail nor
    /// abort the remaining entries. A null *source* is still passed to
    /// `replace` as `None`, matching `replaceFrom(null)` dereferencing it.
    /// Entries are snapshotted first: Rust cannot hold `other` borrowed
    /// while callbacks mutate `self`.
    pub(crate) fn assign_values<E>(
        &mut self,
        other: &Self,
        mut create: impl FnMut(&mut Self, Option<H>) -> Result<Option<I>, E>,
        mut replace: impl FnMut(&mut Self, Option<I>, Option<I>) -> Result<(), E>,
    ) -> Result<(), E> {
        for (key, source) in other.instances.entries() {
            if let Some(target) = self.get_instance(key, &mut create)? {
                replace(self, Some(target), source)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, PartialEq, Eq, Debug)]
    struct K(i32);
    impl ObjectKey for K {
        fn object_hash(&self) -> i32 {
            self.0
        }
    }
    type Map = AttributeMap<K, K>;

    #[test]
    fn modified_queues_dirty_and_only_syncable_sync_then_sync_drains() {
        let mut map = Map::default();
        map.modified::<()>(Some(K(1)), |_, _| Ok(true)).unwrap();
        map.modified::<()>(Some(K(2)), |_, _| Ok(false)).unwrap();
        // Re-modifying does not duplicate queue entries (set semantics).
        map.modified::<()>(Some(K(1)), |_, _| Ok(true)).unwrap();
        assert_eq!(map.dirty_attributes().len(), 2);
        let drained = map.attributes_to_sync();
        assert_eq!(drained.len(), 1);
        assert!(drained.contains(Some(&K(1))));
        // Draining clears the live sync set; dirty is untouched by the sync drain.
        assert!(map.sync.is_empty());
        assert_eq!(map.dirty_attributes().len(), 2);
        assert!(map.attributes_to_sync().is_empty());
    }

    #[test]
    fn modified_checks_syncable_before_queueing_anything() {
        let mut map = Map::default();
        // Horizon's order is syncable check, sync add, dirty add: the
        // check observes the instance in neither queue, and its
        // failure (Java's null dereference) queues nothing at all.
        let failed = map.modified::<()>(Some(K(1)), |map, instance| {
            assert!(!map.updates.contains(instance.as_ref()));
            assert!(!map.sync.contains(instance.as_ref()));
            Err(())
        });
        assert!(failed.is_err());
        assert!(map.updates.is_empty());
        assert!(map.sync.is_empty());
        // A passing check still queues dirty always, sync only when
        // syncable.
        map.modified::<()>(Some(K(1)), |_, _| Ok(false)).unwrap();
        assert!(map.updates.contains(Some(&K(1))));
        assert!(map.sync.is_empty());
    }

    #[test]
    fn modified_never_queues_a_null_instance() {
        let mut map = Map::default();
        // Horizon's `onAttributeModified` dereferences the instance
        // unconditionally, so a null one queues nothing. A syncable
        // check that answers `Ok` for `None` instead of modelling
        // that failure must not leave a phantom null handle in
        // either queue, syncable or not.
        map.modified::<()>(None, |_, _| Ok(true)).unwrap();
        map.modified::<()>(None, |_, _| Ok(false)).unwrap();
        assert!(map.updates.is_empty());
        assert!(map.sync.is_empty());
        assert!(!map.updates.contains(None));
        assert!(!map.sync.contains(None));
        // A check that does model the dereference failure still
        // propagates it, and still queues nothing.
        assert!(map.modified::<()>(None, |_, _| Err(())).is_err());
        assert!(map.updates.is_empty() && map.sync.is_empty());
        // A real instance still queues exactly as before.
        map.modified::<()>(Some(K(1)), |_, _| Ok(true)).unwrap();
        assert!(map.updates.contains(Some(&K(1))));
        assert!(map.sync.contains(Some(&K(1))));
    }

    #[test]
    fn attributes_to_sync_clears_the_grown_live_set_instead_of_replacing_it() {
        let mut map = Map::default();
        // Grow past the default table (max fill 24) so drain-time table
        // retention is observable in the next batch's slot layout.
        for k in 0..40 {
            map.modified::<()>(Some(K(k)), |_, _| Ok(true)).unwrap();
        }
        let drained = map.attributes_to_sync();
        assert_eq!(drained.len(), 40);
        assert!(map.sync.is_empty());
        assert_eq!(map.updates.len(), 40);
        // Reference: the same grown set cleared in place, as Horizon's
        // `attributesToSync.clear()` leaves it, then the next batch.
        let mut reference = ObjectOpenSet::default();
        for k in 0..40 {
            reference.add(Some(K(k)));
        }
        reference.clear();
        for k in 100..112 {
            reference.add(Some(K(k)));
            map.modified::<()>(Some(K(k)), |_, _| Ok(true)).unwrap();
        }
        // A fresh default table (the old `mem::take`) orders this batch
        // differently; the cleared grown table must not.
        let live: Vec<_> = map.sync.values().map(|v| v.cloned()).collect();
        let expected: Vec<_> = reference.values().map(|v| v.cloned()).collect();
        assert_eq!(live, expected);
    }

    #[test]
    fn attributes_to_sync_empty_clones_the_grown_live_table() {
        let mut map = Map::default();
        // Grow past the default table, then drain: the live sync set is
        // empty but keeps its grown table, as Horizon's clear leaves it.
        for k in 0..40 {
            map.modified::<()>(Some(K(k)), |_, _| Ok(true)).unwrap();
        }
        assert_eq!(map.attributes_to_sync().len(), 40);
        assert!(map.sync.is_empty());
        // Java returns the live set itself here, so additions through
        // the result land in that grown table. The owned clone must
        // keep the same layout (a fresh default table orders this
        // batch differently), without aliasing the map's queue.
        let mut empty = map.attributes_to_sync();
        assert!(empty.is_empty());
        let mut reference = ObjectOpenSet::default();
        for k in 0..40 {
            reference.add(Some(K(k)));
        }
        reference.clear();
        for k in 100..112 {
            empty.add(Some(K(k)));
            reference.add(Some(K(k)));
        }
        let got: Vec<_> = empty.values().map(|v| v.cloned()).collect();
        let expected: Vec<_> = reference.values().map(|v| v.cloned()).collect();
        assert_eq!(got, expected);
        assert!(map.sync.is_empty());
    }

    #[test]
    fn attributes_to_sync_copy_keeps_fastutil_sized_table_order() {
        // Expected orders are fastutil's copy constructor worked by
        // hand: table sized `arraySize(size, 0.75)` up front (16 for
        // 10 entries, 64 for 40), entries added in live iteration
        // order, iterated back in reverse slot order. Building the
        // copy in a default 32-slot table instead orders both batches
        // differently (no shrink for the small one, a mid-build rehash
        // reinserting in slot order for the large one).
        let mut map = Map::default();
        for k in 0..10 {
            map.modified::<()>(Some(K(k)), |_, _| Ok(true)).unwrap();
        }
        let drained: Vec<_> = map
            .attributes_to_sync()
            .values()
            .map(|v| v.cloned())
            .collect();
        assert_eq!(
            drained,
            [1, 3, 2, 7, 6, 4, 5, 8, 9, 0].map(|k| Some(K(k)))
        );

        let mut map = Map::default();
        for k in 0..40 {
            map.modified::<()>(Some(K(k)), |_, _| Ok(true)).unwrap();
        }
        let drained: Vec<_> = map
            .attributes_to_sync()
            .values()
            .map(|v| v.cloned())
            .collect();
        assert_eq!(
            drained,
            [
                33, 29, 25, 4, 37, 12, 13, 8, 9, 30, 28, 24, 23, 26, 16, 17,
                19, 18, 21, 22, 20, 35, 2, 39, 6, 27, 15, 14, 10, 11, 31, 32,
                1, 3, 34, 7, 38, 36, 5, 0,
            ]
            .map(|k| Some(K(k)))
        );
        assert!(map.sync.is_empty());
    }

    #[test]
    fn attributes_to_sync_sizing_shortcut_matches_the_full_fill_copy() {
        // The sizing pass adds only the entries the copy table's
        // growth needs (none for 13..=24, 25 for 40, 49 for 96)
        // instead of filling the copy with the whole batch before
        // clearing and refilling it. The drained order and the next
        // batch's layout must match that full-fill copy exactly, or
        // the shortcut changed the table the refill lands in.
        for count in [13, 24, 25, 40, 48, 49, 96] {
            let mut map = Map::default();
            for k in 0..count {
                map.modified::<()>(Some(K(k)), |_, _| Ok(true)).unwrap();
            }
            let values: Vec<_> =
                map.sync.values().map(|v| v.cloned()).collect();
            let mut reference = ObjectOpenSet::default();
            for instance in &values {
                reference.add(instance.clone());
            }
            reference.clear();
            for instance in values {
                reference.add(instance);
            }
            let mut drained = map.attributes_to_sync();
            assert_eq!(drained.len(), count);
            assert!(map.sync.is_empty());
            let got: Vec<_> = drained.values().map(|v| v.cloned()).collect();
            let expected: Vec<_> =
                reference.values().map(|v| v.cloned()).collect();
            assert_eq!(got, expected, "drained order for {count}");
            for k in 1000..1012 {
                drained.add(Some(K(k)));
                reference.add(Some(K(k)));
            }
            let got: Vec<_> = drained.values().map(|v| v.cloned()).collect();
            let expected: Vec<_> =
                reference.values().map(|v| v.cloned()).collect();
            assert_eq!(got, expected, "next batch for {count}");
        }
    }

    #[test]
    fn attributes_to_sync_small_sizing_shortcut_matches_the_full_fill_copy() {
        // The small-batch sizing pass adds only six entries and
        // removes one to shrink the default table to the copy's 16,
        // instead of adding the whole batch and removing back down
        // below the shrink threshold before clearing and refilling.
        // The drained order and the next batch's layout must match
        // that full-fill copy exactly at every small size, or the
        // shortcut changed the table the refill lands in.
        for count in 1..=12 {
            let mut map = Map::default();
            for k in 0..count {
                map.modified::<()>(Some(K(k)), |_, _| Ok(true)).unwrap();
            }
            let values: Vec<_> =
                map.sync.values().map(|v| v.cloned()).collect();
            let mut reference = ObjectOpenSet::default();
            for instance in &values {
                reference.add(instance.clone());
            }
            for instance in &values {
                reference.remove(instance.as_ref());
                if reference.len() < 6 {
                    break;
                }
            }
            reference.clear();
            for instance in values {
                reference.add(instance);
            }
            let mut drained = map.attributes_to_sync();
            assert_eq!(drained.len(), count);
            assert!(map.sync.is_empty());
            let got: Vec<_> = drained.values().map(|v| v.cloned()).collect();
            let expected: Vec<_> =
                reference.values().map(|v| v.cloned()).collect();
            assert_eq!(got, expected, "drained order for {count}");
            for k in 1000..1012 {
                drained.add(Some(K(k)));
                reference.add(Some(K(k)));
            }
            let got: Vec<_> = drained.values().map(|v| v.cloned()).collect();
            let expected: Vec<_> =
                reference.values().map(|v| v.cloned()).collect();
            assert_eq!(got, expected, "next batch for {count}");
        }
    }

    #[test]
    fn assign_values_creates_missing_targets_and_replaces_each_source() {
        let mut other = Map::default();
        other.instances.put(Some(K(1)), Some(K(11)));
        other.instances.put(Some(K(2)), Some(K(12)));
        let mut map = Map::default();
        map.instances.put(Some(K(2)), Some(K(22)));
        let mut replaced = Vec::new();
        map.assign_values::<()>(
            &other,
            |_, key| Ok(key.map(|K(k)| K(k + 100))),
            |_, target, source| {
                replaced.push((target, source));
                Ok(())
            },
        )
        .unwrap();
        // Existing instance kept, missing one created and inserted.
        assert_eq!(map.instances.get(Some(&K(2))), Some(K(22)));
        assert_eq!(map.instances.get(Some(&K(1))), Some(K(101)));
        assert_eq!(replaced.len(), 2);
        assert!(replaced.contains(&(Some(K(101)), Some(K(11)))));
        assert!(replaced.contains(&(Some(K(22)), Some(K(12)))));
    }

    #[test]
    fn assign_values_skips_attributes_the_supplier_cannot_create() {
        let mut other = Map::default();
        other.instances.put(Some(K(1)), Some(K(11)));
        other.instances.put(Some(K(2)), Some(K(12)));
        let mut map = Map::default();
        let mut replaced = Vec::new();
        // The supplier carries K(2) but not K(1): creation yields null
        // for K(1), so that entry is skipped — `replace` must not run
        // for it (it would dereference a null target) and the K(2)
        // entry must still be assigned.
        map.assign_values::<()>(
            &other,
            |_, key| Ok(match key {
                Some(K(2)) => Some(K(102)),
                _ => None,
            }),
            |_, target, source| {
                replaced.push((target, source));
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(replaced, [(Some(K(102)), Some(K(12)))]);
        assert_eq!(map.instances.get(Some(&K(1))), None);
        assert!(!map.instances.contains_key(Some(&K(1))));
        assert_eq!(map.instances.get(Some(&K(2))), Some(K(102)));
    }

    #[test]
    fn get_instance_null_creation_is_not_inserted() {
        let mut map = Map::default();
        let got = map.get_instance::<()>(Some(K(1)), |_, _| Ok(None)).unwrap();
        assert_eq!(got, None);
        assert!(map.instances.is_empty());
    }

    #[test]
    fn get_instance_keeps_an_instance_the_create_callback_installed() {
        let mut map = Map::default();
        // The callback installs (and queues) an instance for the key
        // itself, then returns a different one. The installed instance
        // must win: overwriting it would orphan the queued handle.
        let got = map
            .get_instance::<()>(Some(K(1)), |map, key| {
                map.instances.put(key, Some(K(11)));
                map.modified::<()>(Some(K(11)), |_, _| Ok(true))?;
                Ok(Some(K(12)))
            })
            .unwrap();
        assert_eq!(got, Some(K(11)));
        assert_eq!(map.instances.get(Some(&K(1))), Some(K(11)));
        assert!(map.updates.contains(Some(&K(11))));
        assert!(map.sync.contains(Some(&K(11))));
        assert!(!map.updates.contains(Some(&K(12))));

        // Same when the callback installs an instance but returns null:
        // the caller must not see `None` for a key the map now holds.
        let got = map
            .get_instance::<()>(Some(K(2)), |map, key| {
                map.instances.put(key, Some(K(21)));
                Ok(None)
            })
            .unwrap();
        assert_eq!(got, Some(K(21)));
        assert_eq!(map.instances.get(Some(&K(2))), Some(K(21)));
    }

    #[test]
    fn get_instance_drops_queue_entries_of_the_discarded_return_value() {
        let mut map = Map::default();
        // Creation queues the instance it made before returning it, as
        // the observer does. When the callback also installed (and
        // queued) an instance for the key, the installed one wins and
        // the discarded handle's new queue entries must go with it:
        // otherwise refresh/sync act on an instance the map does not
        // hold.
        let got = map
            .get_instance::<()>(Some(K(1)), |map, key| {
                map.instances.put(key, Some(K(11)));
                map.modified::<()>(Some(K(11)), |_, _| Ok(true))?;
                map.modified::<()>(Some(K(12)), |_, _| Ok(true))?;
                Ok(Some(K(12)))
            })
            .unwrap();
        assert_eq!(got, Some(K(11)));
        assert!(map.updates.contains(Some(&K(11))));
        assert!(map.sync.contains(Some(&K(11))));
        assert!(!map.updates.contains(Some(&K(12))));
        assert!(!map.sync.contains(Some(&K(12))));

        // An entry queued before the call is not this call's to drop,
        // even when the same handle comes back discarded.
        map.modified::<()>(Some(K(22)), |_, _| Ok(true)).unwrap();
        let got = map
            .get_instance::<()>(Some(K(2)), |map, key| {
                map.instances.put(key, Some(K(21)));
                map.modified::<()>(Some(K(22)), |_, _| Ok(true))?;
                Ok(Some(K(22)))
            })
            .unwrap();
        assert_eq!(got, Some(K(21)));
        assert!(map.updates.contains(Some(&K(22))));
        assert!(map.sync.contains(Some(&K(22))));

        // Nor is a discarded handle the map holds under another key:
        // its queue entries name a live instance.
        let got = map
            .get_instance::<()>(Some(K(3)), |map, key| {
                map.instances.put(key, Some(K(31)));
                map.instances.put(Some(K(4)), Some(K(32)));
                map.modified::<()>(Some(K(32)), |_, _| Ok(true))?;
                Ok(Some(K(32)))
            })
            .unwrap();
        assert_eq!(got, Some(K(31)));
        assert!(map.updates.contains(Some(&K(32))));
        assert!(map.sync.contains(Some(&K(32))));
    }

    #[test]
    fn get_instance_failed_creation_drops_queue_entries_it_added() {
        let mut map = Map::default();
        // Queued before the call: not the failed call's to drop.
        map.modified::<()>(Some(K(22)), |_, _| Ok(true)).unwrap();
        let failed = map.get_instance::<()>(Some(K(1)), |map, key| {
            // Creation installs and queues one instance, queues a
            // second it never installs (the observer fired before
            // the failure), and nested-creates a third under
            // another key, then fails.
            map.instances.put(key, Some(K(11)));
            map.modified::<()>(Some(K(11)), |_, _| Ok(true))?;
            map.modified::<()>(Some(K(12)), |_, _| Ok(true))?;
            map.instances.put(Some(K(4)), Some(K(32)));
            map.modified::<()>(Some(K(32)), |_, _| Ok(true))?;
            Err(())
        });
        assert!(failed.is_err());
        // The installed instance stays (a retry returns it), and its
        // queue entries, the pre-queued entry, and the nested
        // creation's entries stay with it; only the never-installed
        // handle's new entries go, so refresh/sync never act on an
        // instance the map does not hold and the caller never got.
        assert_eq!(map.instances.get(Some(&K(1))), Some(K(11)));
        for queued in [K(11), K(22), K(32)] {
            assert!(map.updates.contains(Some(&queued)));
            assert!(map.sync.contains(Some(&queued)));
        }
        assert!(!map.updates.contains(Some(&K(12))));
        assert!(!map.sync.contains(Some(&K(12))));

        // Same when nothing was installed at all.
        let failed = map.get_instance::<()>(Some(K(5)), |map, _| {
            map.modified::<()>(Some(K(52)), |_, _| Ok(true))?;
            Err(())
        });
        assert!(failed.is_err());
        assert_eq!(map.instances.get(Some(&K(5))), None);
        assert!(!map.updates.contains(Some(&K(52))));
        assert!(!map.sync.contains(Some(&K(52))));
    }

    #[test]
    fn get_instance_null_creation_drops_queue_entries_it_added() {
        let mut map = Map::default();
        map.modified::<()>(Some(K(22)), |_, _| Ok(true)).unwrap();
        // The supplier carries no instance for K(1) and creation
        // yields null, but its observer already queued the instance
        // it made; a nested creation under K(2) is held and stays.
        let got = map
            .get_instance::<()>(Some(K(1)), |map, _| {
                map.modified::<()>(Some(K(12)), |_, _| Ok(true))?;
                map.instances.put(Some(K(2)), Some(K(21)));
                map.modified::<()>(Some(K(21)), |_, _| Ok(true))?;
                Ok(None)
            })
            .unwrap();
        assert_eq!(got, None);
        assert!(!map.instances.contains_key(Some(&K(1))));
        assert!(!map.updates.contains(Some(&K(12))));
        assert!(!map.sync.contains(Some(&K(12))));
        for queued in [K(21), K(22)] {
            assert!(map.updates.contains(Some(&queued)));
            assert!(map.sync.contains(Some(&queued)));
        }
    }

    #[test]
    fn get_instance_without_an_instance_drops_a_null_queue_entry_it_added() {
        let mut map = Map::default();
        // Queued before the call: not the creation's to drop.
        map.modified::<()>(Some(K(22)), |_, _| Ok(true)).unwrap();
        // Creation yields null and installs nothing, but queues a
        // null handle directly (the queues are crate-visible, so
        // `modified`'s null guard is not the only way in). A null
        // entry is never held, so it must go even though the
        // known-held handle is also `None`: reading `None == None`
        // as "the addition is the known-held instance" left it in
        // both queues for refresh/sync to trip over.
        let got = map
            .get_instance::<()>(Some(K(1)), |map, _| {
                map.updates.add(None);
                map.sync.add(None);
                Ok(None)
            })
            .unwrap();
        assert_eq!(got, None);
        assert!(!map.updates.contains(None));
        assert!(!map.sync.contains(None));
        assert!(map.updates.contains(Some(&K(22))));
        assert!(map.sync.contains(Some(&K(22))));

        // Same when creation fails with nothing installed.
        let failed = map.get_instance::<()>(Some(K(2)), |map, _| {
            map.updates.add(None);
            map.sync.add(None);
            Err(())
        });
        assert!(failed.is_err());
        assert!(!map.updates.contains(None));
        assert!(!map.sync.contains(None));
        assert!(map.updates.contains(Some(&K(22))));
        assert!(map.sync.contains(Some(&K(22))));

        // And when the callback drains both queues and queues the
        // null handle again: the drain makes it this call's entry,
        // not a protected pre-call one, even though it is the only
        // entry carried over.
        let mut map = Map::default();
        map.updates.add(None);
        map.sync.add(None);
        map.modified::<()>(Some(K(22)), |_, _| Ok(true)).unwrap();
        let got = map
            .get_instance::<()>(Some(K(1)), |map, _| {
                map.updates.clear();
                map.sync.clear();
                map.updates.add(None);
                map.sync.add(None);
                Ok(None)
            })
            .unwrap();
        assert_eq!(got, None);
        assert!(!map.updates.contains(None));
        assert!(!map.sync.contains(None));
        assert!(map.updates.is_empty());
        assert!(map.sync.is_empty());
    }

    #[test]
    fn get_instance_success_drops_queue_entries_of_discarded_handles() {
        let mut map = Map::default();
        // Queued before the call: not the successful call's to drop.
        map.modified::<()>(Some(K(22)), |_, _| Ok(true)).unwrap();
        // Creation queues a discarded second handle (its observer
        // fired before it was set aside), nested-creates a held
        // instance under K(2), and returns the handle that gets
        // inserted. Success must not let the phantom survive: the
        // next refresh/sync would act on an instance the map does
        // not hold and the caller never received.
        let got = map
            .get_instance::<()>(Some(K(1)), |map, _| {
                map.modified::<()>(Some(K(12)), |_, _| Ok(true))?;
                map.instances.put(Some(K(2)), Some(K(21)));
                map.modified::<()>(Some(K(21)), |_, _| Ok(true))?;
                map.modified::<()>(Some(K(11)), |_, _| Ok(true))?;
                Ok(Some(K(11)))
            })
            .unwrap();
        assert_eq!(got, Some(K(11)));
        assert_eq!(map.instances.get(Some(&K(1))), Some(K(11)));
        assert!(!map.updates.contains(Some(&K(12))));
        assert!(!map.sync.contains(Some(&K(12))));
        for queued in [K(11), K(21), K(22)] {
            assert!(map.updates.contains(Some(&queued)));
            assert!(map.sync.contains(Some(&queued)));
        }

        // Same when the discarded handle was installed for the key
        // and removed again before a different handle was returned.
        let got = map
            .get_instance::<()>(Some(K(3)), |map, key| {
                map.instances.put(key.clone(), Some(K(31)));
                map.modified::<()>(Some(K(31)), |_, _| Ok(true))?;
                map.instances.remove(key.as_ref());
                map.modified::<()>(Some(K(32)), |_, _| Ok(true))?;
                Ok(Some(K(32)))
            })
            .unwrap();
        assert_eq!(got, Some(K(32)));
        assert_eq!(map.instances.get(Some(&K(3))), Some(K(32)));
        assert!(!map.updates.contains(Some(&K(31))));
        assert!(!map.sync.contains(Some(&K(31))));
        assert!(map.updates.contains(Some(&K(32))));
        assert!(map.sync.contains(Some(&K(32))));
    }

    #[test]
    fn get_instance_phantom_drop_keeps_the_grown_queue_tables() {
        let mut map = Map::default();
        // Grow both queues past the default table, then clear them:
        // Horizon's queues keep the grown table for the next batch.
        for k in 0..40 {
            map.modified::<()>(Some(K(k)), |_, _| Ok(true)).unwrap();
        }
        map.dirty_attributes().clear();
        map.sync.clear();
        // Creation queues a discarded phantom alongside the instance
        // it returns. Dropping the phantom must not shrink either
        // grown table (in-place `remove` rehashes down at this
        // size), or the next batch drains in a different order than
        // Horizon's, where the phantom was never queued.
        let got = map
            .get_instance::<()>(Some(K(1)), |map, _| {
                map.modified::<()>(Some(K(12)), |_, _| Ok(true))?;
                map.modified::<()>(Some(K(11)), |_, _| Ok(true))?;
                Ok(Some(K(11)))
            })
            .unwrap();
        assert_eq!(got, Some(K(11)));
        assert!(!map.updates.contains(Some(&K(12))));
        assert!(!map.sync.contains(Some(&K(12))));
        // Reference: the same grown set cleared in place, the created
        // instance queued, then the next batch.
        let mut reference = ObjectOpenSet::default();
        for k in 0..40 {
            reference.add(Some(K(k)));
        }
        reference.clear();
        reference.add(Some(K(11)));
        for k in 100..112 {
            reference.add(Some(K(k)));
            map.modified::<()>(Some(K(k)), |_, _| Ok(true)).unwrap();
        }
        let expected: Vec<_> = reference.values().map(|v| v.cloned()).collect();
        let updates: Vec<_> = map.updates.values().map(|v| v.cloned()).collect();
        let sync: Vec<_> = map.sync.values().map(|v| v.cloned()).collect();
        assert_eq!(updates, expected);
        assert_eq!(sync, expected);
    }

    #[test]
    fn get_instance_phantom_drop_keeps_table_when_callback_drained_the_queues() {
        // Grow both queues past the default table with entries still
        // queued, then creation drains them the production way
        // (`clear`, as the refresh/sync drains do) before queueing a
        // discarded phantom alongside the instance it returns.
        // Dropping the phantom must keep the cleared grown table:
        // replaying the drain as individual `remove`s from the
        // pre-call snapshot shrink-rehashes it, and the next batch
        // drains in a different order than Horizon's.
        let mut map = Map::default();
        for k in 0..40 {
            map.modified::<()>(Some(K(k)), |_, _| Ok(true)).unwrap();
        }
        let got = map
            .get_instance::<()>(Some(K(1)), |map, _| {
                map.dirty_attributes().clear();
                map.sync.clear();
                map.modified::<()>(Some(K(12)), |_, _| Ok(true))?;
                map.modified::<()>(Some(K(11)), |_, _| Ok(true))?;
                Ok(Some(K(11)))
            })
            .unwrap();
        assert_eq!(got, Some(K(11)));
        assert!(!map.updates.contains(Some(&K(12))));
        assert!(!map.sync.contains(Some(&K(12))));
        // Reference: the same grown set cleared in place, the created
        // instance queued, then the next batch.
        let mut reference = ObjectOpenSet::default();
        for k in 0..40 {
            reference.add(Some(K(k)));
        }
        reference.clear();
        reference.add(Some(K(11)));
        for k in 100..112 {
            reference.add(Some(K(k)));
            map.modified::<()>(Some(K(k)), |_, _| Ok(true)).unwrap();
        }
        let expected: Vec<_> = reference.values().map(|v| v.cloned()).collect();
        let updates: Vec<_> = map.updates.values().map(|v| v.cloned()).collect();
        let sync: Vec<_> = map.sync.values().map(|v| v.cloned()).collect();
        assert_eq!(updates, expected);
        assert_eq!(sync, expected);

        // The mirror drain: removing every pre-call entry one by one
        // shrink-rehashes the table in Horizon too, so the phantom
        // drop must keep that shrunk table, not resurrect the grown
        // pre-call one.
        let mut map = Map::default();
        for k in 0..40 {
            map.modified::<()>(Some(K(k)), |_, _| Ok(true)).unwrap();
        }
        let got = map
            .get_instance::<()>(Some(K(1)), |map, _| {
                for k in 0..40 {
                    map.updates.remove(Some(&K(k)));
                    map.sync.remove(Some(&K(k)));
                }
                map.modified::<()>(Some(K(12)), |_, _| Ok(true))?;
                map.modified::<()>(Some(K(11)), |_, _| Ok(true))?;
                Ok(Some(K(11)))
            })
            .unwrap();
        assert_eq!(got, Some(K(11)));
        assert!(!map.updates.contains(Some(&K(12))));
        assert!(!map.sync.contains(Some(&K(12))));
        let mut reference = ObjectOpenSet::default();
        for k in 0..40 {
            reference.add(Some(K(k)));
        }
        for k in 0..40 {
            reference.remove(Some(&K(k)));
        }
        reference.add(Some(K(11)));
        for k in 100..112 {
            reference.add(Some(K(k)));
            map.modified::<()>(Some(K(k)), |_, _| Ok(true)).unwrap();
        }
        let expected: Vec<_> = reference.values().map(|v| v.cloned()).collect();
        let updates: Vec<_> = map.updates.values().map(|v| v.cloned()).collect();
        let sync: Vec<_> = map.sync.values().map(|v| v.cloned()).collect();
        assert_eq!(updates, expected);
        assert_eq!(sync, expected);
    }

    #[test]
    fn get_instance_drained_queue_drops_a_requeued_phantom_beside_a_survivor() {
        let mut map = Map::default();
        // K(21) is held under K(2); K(22) and K(23) are queued
        // before the call, K(22) held nowhere.
        map.instances.put(Some(K(2)), Some(K(21)));
        for queued in [K(21), K(22), K(23)] {
            map.modified::<()>(Some(queued), |_, _| Ok(true)).unwrap();
        }
        // Creation drains both queues, then queues the held K(21)
        // again, the unheld K(22) again, and the instance it
        // returns. K(22) was in the pre-call queue, so counting
        // only entries absent from that snapshot as additions left
        // it queued for refresh/sync to act on, even though the
        // drain removed it and this call queued it again.
        let got = map
            .get_instance::<()>(Some(K(1)), |map, _| {
                map.dirty_attributes().clear();
                map.sync.clear();
                for queued in [K(21), K(22), K(11)] {
                    map.modified::<()>(Some(queued), |_, _| Ok(true))?;
                }
                Ok(Some(K(11)))
            })
            .unwrap();
        assert_eq!(got, Some(K(11)));
        for queued in [K(21), K(11)] {
            assert!(map.updates.contains(Some(&queued)));
            assert!(map.sync.contains(Some(&queued)));
        }
        for dropped in [K(22), K(23)] {
            assert!(!map.updates.contains(Some(&dropped)));
            assert!(!map.sync.contains(Some(&dropped)));
        }
    }

    #[test]
    fn get_instance_from_empty_queues_drops_only_the_phantom() {
        // Both queues empty before the call (no snapshot clone):
        // creation queues a discarded handle beside the returned
        // one, and only the discarded handle goes.
        let mut map = Map::default();
        let got = map
            .get_instance::<()>(Some(K(1)), |map, _| {
                map.modified::<()>(Some(K(12)), |_, _| Ok(true))?;
                map.modified::<()>(Some(K(11)), |_, _| Ok(true))?;
                Ok(Some(K(11)))
            })
            .unwrap();
        assert_eq!(got, Some(K(11)));
        assert!(map.updates.contains(Some(&K(11))));
        assert!(map.sync.contains(Some(&K(11))));
        assert!(!map.updates.contains(Some(&K(12))));
        assert!(!map.sync.contains(Some(&K(12))));
        assert_eq!(map.updates.len(), 1);
        assert_eq!(map.sync.len(), 1);
    }

    #[test]
    fn get_instance_drops_several_phantoms_queued_beside_the_returned_instance() {
        let mut map = Map::default();
        // Queued before the call: not the creation's to drop.
        map.modified::<()>(Some(K(22)), |_, _| Ok(true)).unwrap();
        // Creation queues two discarded handles beside the instance
        // it returns, growing each queue by three: at most one
        // addition can be the returned instance, so both phantoms
        // must go while the pre-queued and returned entries stay.
        let got = map
            .get_instance::<()>(Some(K(1)), |map, _| {
                for queued in [K(12), K(13), K(11)] {
                    map.modified::<()>(Some(queued), |_, _| Ok(true))?;
                }
                Ok(Some(K(11)))
            })
            .unwrap();
        assert_eq!(got, Some(K(11)));
        for dropped in [K(12), K(13)] {
            assert!(!map.updates.contains(Some(&dropped)));
            assert!(!map.sync.contains(Some(&dropped)));
        }
        for queued in [K(11), K(22)] {
            assert!(map.updates.contains(Some(&queued)));
            assert!(map.sync.contains(Some(&queued)));
        }
        assert_eq!(map.updates.len(), 2);
        assert_eq!(map.sync.len(), 2);
    }

    #[test]
    fn get_instance_phantom_drop_at_scale_keeps_every_held_entry() {
        // Enough held instances and queued entries that held
        // membership is resolved through the set, not the linear
        // scan: the phantom still goes, and every held entry —
        // carried over, queued during creation under another key,
        // and the returned instance — stays in both queues.
        let mut map = Map::default();
        for k in 0..40 {
            map.instances.put(Some(K(k)), Some(K(100 + k)));
            map.modified::<()>(Some(K(100 + k)), |_, _| Ok(true))
                .unwrap();
        }
        map.instances.put(Some(K(50)), Some(K(150)));
        let got = map
            .get_instance::<()>(Some(K(1000)), |map, _| {
                map.modified::<()>(Some(K(2001)), |_, _| Ok(true))?;
                map.modified::<()>(Some(K(150)), |_, _| Ok(true))?;
                map.modified::<()>(Some(K(2000)), |_, _| Ok(true))?;
                Ok(Some(K(2000)))
            })
            .unwrap();
        assert_eq!(got, Some(K(2000)));
        assert_eq!(map.updates.len(), 42);
        assert_eq!(map.sync.len(), 42);
        for k in 100..140 {
            assert!(map.updates.contains(Some(&K(k))));
            assert!(map.sync.contains(Some(&K(k))));
        }
        for queued in [K(150), K(2000)] {
            assert!(map.updates.contains(Some(&queued)));
            assert!(map.sync.contains(Some(&queued)));
        }
        assert!(!map.updates.contains(Some(&K(2001))));
        assert!(!map.sync.contains(Some(&K(2001))));
    }

    #[test]
    fn get_instance_phantom_in_one_queue_leaves_the_other_queue_alone() {
        let mut map = Map::default();
        // K(22) queued in both queues and K(23) in sync only, both
        // before the call and held nowhere: neither is this call's
        // to drop. Creation queues a phantom in updates only, plus
        // the returned instance in both, so sync gains exactly the
        // returned instance and updates loses exactly the phantom.
        map.modified::<()>(Some(K(22)), |_, _| Ok(true)).unwrap();
        map.sync.add(Some(K(23)));
        let got = map
            .get_instance::<()>(Some(K(1)), |map, _| {
                map.updates.add(Some(K(12)));
                map.modified::<()>(Some(K(11)), |_, _| Ok(true))?;
                Ok(Some(K(11)))
            })
            .unwrap();
        assert_eq!(got, Some(K(11)));
        assert_eq!(map.updates.len(), 2);
        assert!(map.updates.contains(Some(&K(22))));
        assert!(map.updates.contains(Some(&K(11))));
        assert!(!map.updates.contains(Some(&K(12))));
        assert_eq!(map.sync.len(), 3);
        for queued in [K(22), K(23), K(11)] {
            assert!(map.sync.contains(Some(&queued)));
        }
    }

    /// Records which supplier/world calls `reset_base` makes, in order.
    #[derive(Default)]
    struct ResetWorld {
        supplier_has: bool,
        calls: Vec<&'static str>,
        set: Vec<(K, f64)>,
    }
    impl QueryWorld<K, K> for ResetWorld {
        type Error = ();
        fn supplier_has_attribute(
            &mut self,
            _: &mut Map,
            _: Option<K>,
        ) -> Result<bool, ()> {
            self.calls.push("has");
            Ok(self.supplier_has)
        }
        fn supplier_has_modifier(
            &mut self,
            _: &mut Map,
            _: Option<K>,
            _: &str,
        ) -> Result<bool, ()> {
            unreachable!()
        }
        fn supplier_value(
            &mut self,
            _: &mut Map,
            _: Option<K>,
            kind: ValueKind,
        ) -> Result<f64, ()> {
            assert!(matches!(kind, ValueKind::Base));
            self.calls.push("base");
            Ok(7.0)
        }
        fn supplier_modifier_value(
            &mut self,
            _: &mut Map,
            _: Option<K>,
            _: &str,
        ) -> Result<f64, ()> {
            unreachable!()
        }
        fn instance_value(
            &mut self,
            _: &mut Map,
            _: K,
            _: ValueKind,
        ) -> Result<f64, ()> {
            self.calls.push("instance");
            Ok(3.0)
        }
        fn instance_modifier(
            &mut self,
            _: &mut Map,
            _: K,
            _: &str,
        ) -> Result<Option<f64>, ()> {
            unreachable!()
        }
        fn set_instance_base(
            &mut self,
            _: &mut Map,
            instance: K,
            value: f64,
        ) -> Result<(), ()> {
            self.calls.push("set");
            self.set.push((instance, value));
            Ok(())
        }
    }

    #[test]
    fn reset_base_resets_a_live_instance_without_asking_has_attribute() {
        let mut map = Map::default();
        map.instances.put(Some(K(1)), Some(K(11)));
        // A live instance is reset from the supplier base directly:
        // `hasAttribute` is never consulted on this branch, so its answer
        // (here `false`) cannot veto the reset Horizon performs.
        let mut world = ResetWorld {
            supplier_has: false,
            ..ResetWorld::default()
        };
        assert!(map.reset_base(Some(K(1)), &mut world).unwrap());
        assert_eq!(world.calls, ["base", "set"]);
        assert_eq!(world.set, [(K(11), 7.0)]);

        // No instance: `hasAttribute` alone decides, nothing is created,
        // and no base is read or set.
        let mut world = ResetWorld {
            supplier_has: true,
            ..ResetWorld::default()
        };
        assert!(map.reset_base(Some(K(2)), &mut world).unwrap());
        assert_eq!(world.calls, ["has"]);
        assert!(world.set.is_empty());
        assert_eq!(map.instances.get(Some(&K(2))), None);

        let mut world = ResetWorld {
            supplier_has: false,
            ..ResetWorld::default()
        };
        assert!(!map.reset_base(Some(K(2)), &mut world).unwrap());
        assert_eq!(world.calls, ["has"]);
        assert!(world.set.is_empty());
    }

    #[test]
    fn has_attribute_counts_a_null_valued_entry_without_asking_the_supplier() {
        let mut map = Map::default();
        // A present key with a null instance: `containsKey` is true in
        // Horizon even though `get` returns null, so the supplier (which
        // does not carry the attribute here) must not be consulted and
        // must not turn the answer into `false`.
        map.instances.put(Some(K(1)), None);
        let mut world = ResetWorld {
            supplier_has: false,
            ..ResetWorld::default()
        };
        assert!(map.has_attribute(Some(K(1)), &mut world).unwrap());
        assert!(world.calls.is_empty());
        // A genuinely absent key still falls through to the supplier.
        assert!(!map.has_attribute(Some(K(2)), &mut world).unwrap());
        assert_eq!(world.calls, ["has"]);
    }

    #[test]
    fn value_reads_the_instance_when_present_and_the_supplier_otherwise() {
        let mut map = Map::default();
        map.instances.put(Some(K(1)), Some(K(11)));
        let mut world = ResetWorld::default();
        // Cached instance: read through it, supplier untouched.
        assert_eq!(
            map.value(Some(K(1)), ValueKind::Computed, &mut world)
                .unwrap(),
            3.0
        );
        assert_eq!(world.calls, ["instance"]);
        // No instance: supplier prototype answers, nothing is created.
        assert_eq!(
            map.value(Some(K(2)), ValueKind::Base, &mut world).unwrap(),
            7.0
        );
        assert_eq!(world.calls, ["instance", "base"]);
        assert_eq!(map.instances.get(Some(&K(2))), None);
        assert!(map.updates.is_empty() && map.sync.is_empty());
    }

    #[test]
    fn dirty_attributes_hands_out_the_live_set_for_iterate_then_clear() {
        let mut map = Map::default();
        map.modified::<()>(Some(K(1)), |_, _| Ok(true)).unwrap();
        // The refresh pattern the &mut return exists for: read the live
        // set, then clear it in place; the sync queue is separate.
        assert_eq!(map.dirty_attributes().len(), 1);
        map.dirty_attributes().clear();
        assert!(map.updates.is_empty());
        assert_eq!(map.sync.len(), 1);
    }
}
