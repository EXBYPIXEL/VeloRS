//! Default fastutil object map with live key-bound entries and native traversal.
//!
//! Horizon copy (fastutil `Object2ObjectOpenHashMap`, the map behind
//! `AttributeMap.instances` and a `MobEffect`'s attribute-modifier
//! definitions), harmonized to Bedrock by its consumers: keys are attribute
//! handles/names (`ObjectKey` supplies the Java identity hash), values are
//! attribute instances or modifier templates, and iteration order is the
//! native descending-slot order Bedrock attribute sync inherits.
//!
//! Honest wiring (grepped 2026-12-17): the production caller is
//! `stored_effect_attributes::bedrock_definitions`, which builds a
//! one-entry `Definitions<String>` (this map) per effect;
//! `effect_attribute_modifiers::add_modifiers` walks it with the cursor
//! below, and the resulting modifiers reach the wire through
//! `bedrock_stored_modifiers` into `src/packets.rs`
//! (`movement_attribute_value`, `max_health_value`,
//! `update_attributes_packet`) and the melee path in `src/gameplay.rs`.
//! `AttributeMap.instances` is exercised on that same path
//! (`AttributeMap<String, String>` rebuilt per `bedrock_stored_modifiers`
//! call). This map is NOT the root player's `attr_overrides` storage:
//! that is `BedrockLiveAttributes`, a plain `HashMap<String, f32>` plus
//! name queues, and `LiveAttributes` is not constructed by the root
//! server today; wiring it in and deleting the plain-data duplicate is
//! integrator work outside this file. The other open-addressing tables
//! (`object_open_set`, `worldgen::blending::OpenMap`,
//! `horizon_core::java_hash_map`) and the root `player.attr_modifiers`
//! plugin-name map are different domains, not duplicates of this
//! attribute instance/definition storage. A cursor captures its keys in
//! native order and re-reads each value live by key, so a world callback
//! that inserts/removes definitions mid-walk (rehashing the table)
//! cannot skip, duplicate, or mispair an attribute the way a stale slot
//! index did. Cursors and entries are bound to the map instance that
//! made them: using one on another map (or on a clone) is an error, not
//! a silent read/write/remove of that map's same-key entry.
use crate::object_open_set::{CursorError, ObjectKey};
use std::{
    cell::Cell,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};

/// Identity of one map instance, so a cursor/entry cannot be replayed
/// against a different map (or a clone) that happens to hold the same key.
fn next_map_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}
#[derive(Clone)]
struct Table<K, V> {
    keys: Vec<Option<K>>,
    values: Vec<Option<V>>,
}
impl<K, V> Table<K, V> {
    fn new(n: usize) -> Self {
        Self {
            keys: std::iter::repeat_with(|| None).take(n + 1).collect(),
            values: std::iter::repeat_with(|| None).take(n + 1).collect(),
        }
    }
}
/// An entry is bound to its key, not a table slot: a callback that rehashes
/// the map between `next_entry` and `entry_value` still re-reads this key's
/// own value (fastutil's entry survives the same rehash). Clones share
/// invalidation when its cursor removes that entry. The key itself is
/// shared behind an `Rc` (it never changes), so cloning an entry — the
/// cursor keeps one as its current entry — does not clone the key
/// (an attribute name string in production) again.
#[derive(Clone)]
pub struct Entry<K> {
    map_id: u64,
    key: Rc<Option<K>>,
    valid: Rc<Cell<bool>>,
}
/// Keys captured in native iteration order (null first, then descending
/// slots) when the cursor is created; values are re-read live by key, so
/// entries added mid-walk are not visited and entries removed mid-walk read
/// as absent instead of pairing with whatever shifted into their slot.
pub struct Cursor<K> {
    map_id: u64,
    keys: Vec<Option<K>>,
    next: usize,
    current: Option<Entry<K>>,
}
impl<K> Cursor<K> {
    pub fn has_next(&self) -> bool {
        self.next < self.keys.len()
    }
}
#[derive(Debug)]
pub enum TraversalError<E> {
    Cursor(CursorError),
    Callback(E),
}
/// The map owns its table by value, so a lookup is a plain array read and the map is `Send` whenever its keys
/// and values are: a region's thread takes it with the entity that owns it. No lock, no atomic, no sharing.
///
/// A method takes `&self` or `&mut self` and never calls back into the map while it reads the table, so there
/// is no nested borrow to get wrong (the table was a mutex for a while, where one deadlocked).
pub struct ObjectOpenMap<K, V> {
    id: u64,
    table: Table<K, V>,
    size: i32,
    null: bool,
    /// One slot per [`Self::for_each`] running: the table as it stood when a callback first rehashed, cleared,
    /// or shift-removed an entry (the traversal keeps reading its key/value pairs from it, as fastutil's
    /// `forEach` holds the old key/value arrays), `None` until then.
    traversals: Vec<Option<Table<K, V>>>,
}
/// A copy with its own table: the copy's changes never reach the original.
impl<K: Clone, V: Clone> Clone for ObjectOpenMap<K, V> {
    fn clone(&self) -> Self {
        Self {
            // A copy is a different map: cursors/entries of the original
            // must not read, write, or remove through it.
            id: next_map_id(),
            table: self.table.clone(),
            size: self.size,
            null: self.null,
            traversals: Vec::new(),
        }
    }
}
impl<K, V> Default for ObjectOpenMap<K, V> {
    fn default() -> Self {
        Self {
            id: next_map_id(),
            table: Table::new(32),
            size: 0,
            null: false,
            traversals: Vec::new(),
        }
    }
}
fn mixed(hash: i32) -> usize {
    let h = (hash as u32).wrapping_mul(0x9e3779b9);
    (h ^ (h >> 16)) as usize
}
impl<K: ObjectKey + Clone, V: Clone> ObjectOpenMap<K, V> {
    pub fn len(&self) -> i32 {
        self.size
    }
    pub fn is_empty(&self) -> bool {
        self.size == 0
    }
    fn n(&self) -> usize {
        self.table.keys.len() - 1
    }
    fn max_fill(&self) -> i32 {
        (self.n() * 3 / 4) as i32
    }
    fn find(&self, key: &K) -> usize {
        let table = &self.table;
        let mask = table.keys.len() - 2;
        let mut p = mixed(key.object_hash()) & mask;
        while table.keys[p].as_ref().is_some_and(|k| k != key) {
            p = (p + 1) & mask;
        }
        p
    }
    pub fn contains_key(&self, key: Option<&K>) -> bool {
        key.map_or(self.null, |k| {
            let p = self.find(k);
            self.table.keys[p].is_some()
        })
    }
    pub fn get(&self, key: Option<&K>) -> Option<V> {
        let p = key.map_or(self.n(), |k| self.find(k));
        let table = &self.table;
        if key.map_or(self.null, |_| table.keys[p].is_some()) {
            table.values[p].clone()
        } else {
            None
        }
    }
    pub fn entries(&self) -> Vec<(Option<K>, Option<V>)> {
        let table = &self.table;
        let n = table.keys.len() - 1;
        let mut entries = Vec::new();
        if self.null {
            entries.push((None, table.values[n].clone()));
        }
        for p in (0..n).rev() {
            if table.keys[p].is_some() {
                entries.push((table.keys[p].clone(), table.values[p].clone()));
            }
        }
        entries
    }
    pub fn put(&mut self, key: Option<K>, value: Option<V>) -> Option<V> {
        let p = key.as_ref().map_or(self.n(), |k| self.find(k));
        let existing = if key.is_some() {
            self.table.keys[p].is_some()
        } else {
            self.null
        };
        let previous = std::mem::replace(&mut self.table.values[p], value);
        if existing {
            return previous;
        }
        if key.is_none() {
            self.null = true;
        }
        self.table.keys[p] = key;
        let old = self.size;
        self.size = self.size.wrapping_add(1);
        if old >= self.max_fill() {
            self.rehash(
                (((self.size + 1) as f64 / 0.75).ceil() as usize)
                    .max(2)
                    .next_power_of_two(),
            );
        }
        None
    }
    fn rehash(&mut self, n: usize) {
        if !self.traversals.iter().any(|slot| slot.is_none()) {
            // No running traversal is waiting for a snapshot of the
            // old table, so move each pair into the new table instead
            // of cloning every key and value (attribute names and
            // instances in production) on each growth/shrink. The
            // descending-slot visit order and destination probing are
            // the same as the snapshot path below, so the resulting
            // slot layout is identical.
            let old_n = self.n();
            let mut table = Table::new(n);
            for p in (0..old_n).rev() {
                if let Some(key) = self.table.keys[p].take() {
                    let mut dest = mixed(key.object_hash()) & (n - 1);
                    while table.keys[dest].is_some() {
                        dest = (dest + 1) & (n - 1);
                    }
                    table.keys[dest] = Some(key);
                    table.values[dest] = self.table.values[p].take();
                }
            }
            table.values[n] = self.table.values[old_n].take();
            self.table = table;
            return;
        }
        let old = &self.table;
        let old_n = old.keys.len() - 1;
        let mut table = Table::new(n);
        for p in (0..old_n).rev() {
            if let Some(key) = &old.keys[p] {
                let mut dest = mixed(key.object_hash()) & (n - 1);
                while table.keys[dest].is_some() {
                    dest = (dest + 1) & (n - 1);
                }
                table.keys[dest] = Some(key.clone());
                table.values[dest] = old.values[p].clone();
            }
        }
        table.values[n] = old.values[old_n].clone();
        // A traversal that has not seen a rehash yet keeps the table it started on.
        let old = std::mem::replace(&mut self.table, table);
        self.hand_old_table_to_traversals(old);
    }
    /// Give a replaced table to every traversal still waiting for a
    /// snapshot. The old table is being discarded anyway, so move it
    /// into the last waiting slot instead of cloning every key and
    /// value (attribute names and instances in production) for that
    /// snapshot too; only earlier waiting slots still clone it.
    /// Callers ensure at least one slot is waiting.
    fn hand_old_table_to_traversals(&mut self, old: Table<K, V>) {
        let last = self.traversals.iter().rposition(|slot| slot.is_none());
        let mut old = Some(old);
        for (index, slot) in self.traversals.iter_mut().enumerate() {
            if slot.is_none() {
                *slot = Some(if Some(index) == last {
                    old.take().expect("last waiting slot takes the old table")
                } else {
                    old.as_ref()
                        .expect("old table held until the last waiting slot")
                        .clone()
                });
            }
        }
    }
    fn shift(&mut self, mut hole: usize) {
        let table = &mut self.table;
        let mask = table.keys.len() - 2;
        loop {
            let mut p = (hole + 1) & mask;
            loop {
                let Some(key) = &table.keys[p] else {
                    table.keys[hole] = None;
                    table.values[hole] = None;
                    return;
                };
                let home = mixed(key.object_hash()) & mask;
                if if hole <= p {
                    hole >= home || home > p
                } else {
                    hole >= home && home > p
                } {
                    break;
                }
                p = (p + 1) & mask;
            }
            // Move the pair into the hole; the vacated slot is the
            // next hole and is cleared or refilled by the next step.
            table.keys[hole] = table.keys[p].take();
            table.values[hole] = table.values[p].take();
            hole = p;
        }
    }
    pub fn remove(&mut self, key: Option<&K>) -> Option<V> {
        self.remove_inner(key, true)
    }
    fn remove_inner(&mut self, key: Option<&K>, shrink: bool) -> Option<V> {
        // One probe serves both the existence check and the removal;
        // `contains_key` plus a second `find` hashed and walked the
        // probe cluster twice per removal.
        let p = key.map_or(self.n(), |k| self.find(k));
        let exists = if key.is_some() {
            self.table.keys[p].is_some()
        } else {
            self.null
        };
        if !exists {
            return None;
        }
        if key.is_some() {
            // Shift deletion moves the rest of the probe cluster
            // between slots. A running traversal reading the live
            // table in descending slot order would then meet an
            // already-visited entry again after it shifts below
            // the walk's position (and never meet the entries
            // removed ahead of it), so snapshot the table for it
            // first, exactly as a rehash or clear does. Only the
            // first shift in a traversal clones: later removals
            // find every slot already filled, and a removal with
            // no traversal running iterates an empty vec. The
            // snapshot is taken before the value below is moved
            // out, so the traversal still reads the removed pair.
            self.snapshot_for_traversals();
        }
        // The slot is being emptied, so the returned value moves out
        // instead of being cloned.
        let old = self.table.values[p].take();
        self.size = self.size.wrapping_sub(1);
        if key.is_none() {
            self.null = false;
            self.table.keys[p] = None;
        } else {
            self.shift(p);
        }
        // fastutil: `n > minN && size < maxFill / 4 && n >
        // DEFAULT_INITIAL_SIZE (16)`, where `minN` is the
        // construction-time `n` — the table is never reduced below
        // the size it was created with. This map is only ever
        // default-constructed, so `minN` is
        // arraySize(16, 0.75) = 32 (which also subsumes the
        // `> 16` clause): a small default map keeps its 32-slot
        // table on removal, and a grown map halves back toward 32
        // but never below it. Shrinking to 16 changed the slot
        // layout (and descending-slot `entries()`/cursor order,
        // the attribute order Bedrock sync inherits) vs Horizon.
        // Halving is also not performed when deleting through an
        // iterator (`remove_current`), as it would interfere with
        // the iteration; `shrink` is false on that path.
        if shrink && self.n() > 32 && self.size < self.max_fill() / 4 {
            self.rehash(self.n() / 2);
        }
        old
    }
    /// Give every running traversal that has not seen a structural
    /// change yet the table as it stands now; it keeps reading its
    /// pairs from that snapshot while the live table moves on.
    fn snapshot_for_traversals(&mut self) {
        for slot in &mut self.traversals {
            if slot.is_none() {
                *slot = Some(self.table.clone());
            }
        }
    }
    pub(crate) fn clear(&mut self) {
        if self.size == 0 {
            return;
        }
        // Like a rehash, clear replaces every pair a running traversal
        // has yet to reach: snapshot the table for it first, or the
        // walk silently drops those entries instead of reading the
        // pairs it started on.
        self.size = 0;
        self.null = false;
        if !self.traversals.iter().any(|slot| slot.is_none()) {
            let table = &mut self.table;
            table.keys.fill(None);
            table.values.fill(None);
            return;
        }
        // The cleared table is discarded anyway, so hand it to the
        // waiting traversals (moved into the last slot, cloned only
        // for earlier ones) and start from a fresh empty table of
        // the same size, instead of cloning every key and value for
        // the snapshot and then dropping the originals in place.
        // The fresh table's two allocations replace the snapshot
        // clone's two, so this never allocates more.
        let n = self.n();
        let old = std::mem::replace(&mut self.table, Table::new(n));
        self.hand_old_table_to_traversals(old);
    }
    pub fn cursor(&self) -> Cursor<K> {
        let n = self.n();
        let mut keys = Vec::with_capacity(self.size.max(0) as usize);
        if self.null {
            keys.push(None);
        }
        for p in (0..n).rev() {
            if let Some(key) = &self.table.keys[p] {
                keys.push(Some(key.clone()));
            }
        }
        Cursor {
            map_id: self.id,
            keys,
            next: 0,
            current: None,
        }
    }
    pub fn next_entry(&self, c: &mut Cursor<K>) -> Result<Entry<K>, CursorError> {
        if c.map_id != self.id {
            return Err(CursorError::NoCurrentEntry);
        }
        if c.next >= c.keys.len() {
            return Err(CursorError::NoSuchElement);
        }
        // Move the captured key out instead of cloning it: the slot
        // left behind reads as the null key, but `next` has already
        // passed it, so it is never handed out again.
        let key = c.keys[c.next].take();
        c.next += 1;
        let entry = Entry {
            map_id: self.id,
            key: Rc::new(key),
            valid: Rc::new(Cell::new(true)),
        };
        c.current = Some(entry.clone());
        Ok(entry)
    }
    pub fn entry_key(&self, e: &Entry<K>) -> Result<Option<K>, CursorError> {
        if e.map_id == self.id && e.valid.get() {
            Ok((*e.key).clone())
        } else {
            Err(CursorError::NoCurrentEntry)
        }
    }
    pub fn entry_value(&self, e: &Entry<K>) -> Result<Option<V>, CursorError> {
        if e.map_id == self.id && e.valid.get() {
            Ok(self.get((*e.key).as_ref()))
        } else {
            Err(CursorError::NoCurrentEntry)
        }
    }
    pub(crate) fn set_entry_value(
        &mut self,
        e: &Entry<K>,
        value: Option<V>,
    ) -> Result<Option<V>, CursorError> {
        if e.map_id != self.id || !e.valid.get() {
            return Err(CursorError::NoCurrentEntry);
        }
        // One probe for both the existence check and the write.
        let p = (*e.key).as_ref().map_or(self.n(), |k| self.find(k));
        let exists = if e.key.is_some() {
            self.table.keys[p].is_some()
        } else {
            self.null
        };
        if !exists {
            return Err(CursorError::NoCurrentEntry);
        }
        Ok(std::mem::replace(&mut self.table.values[p], value))
    }
    pub fn remove_current(&mut self, c: &mut Cursor<K>) -> Result<(), CursorError> {
        if c.map_id != self.id {
            // Wrong map: leave the cursor's current entry intact for its
            // own map instead of consuming it here.
            return Err(CursorError::NoCurrentEntry);
        }
        let entry = c.current.take().ok_or(CursorError::NoCurrentEntry)?;
        entry.valid.set(false);
        // Already removed by a callback: nothing shifts into its place to
        // delete by mistake, the removal is simply already done.
        // Iterator deletion never halves the table (see `remove_inner`).
        self.remove_inner((*entry.key).as_ref(), false);
        Ok(())
    }
    pub fn for_each<E>(
        &mut self,
        mut action: impl FnMut(&mut Self, Option<K>, Option<V>) -> Result<(), E>,
    ) -> Result<(), TraversalError<E>> {
        // Register the traversal before the null callback, not after
        // it: a callback that rehashes, clears, or shift-removes an
        // entry must snapshot the table this walk started on,
        // whichever entry it runs for. Registering afterwards let a
        // flood or clear in the null callback replace the table
        // under the walk, visiting post-rehash entries the non-null
        // path never visits or dropping every unvisited entry.
        // Pairs stay live until a callback first changes the table
        // structure that way; from then on the traversal reads the
        // arrays it started on, so a key never pairs with another
        // entry's value from the replacement table and no entry is
        // revisited or skipped after shifting between slots.
        let n = self.n();
        let slot = self.traversals.len();
        self.traversals.push(None);
        let result = self.traverse_all(slot, n, &mut action);
        self.traversals.truncate(slot);
        result
    }
    fn traverse_all<E>(
        &mut self,
        slot: usize,
        n: usize,
        action: &mut impl FnMut(&mut Self, Option<K>, Option<V>) -> Result<(), E>,
    ) -> Result<(), TraversalError<E>> {
        if self.null {
            let value = self.table.values[n].clone();
            action(self, None, value).map_err(TraversalError::Callback)?;
        }
        self.traverse(slot, n, action)
    }
    fn traverse<E>(
        &mut self,
        slot: usize,
        n: usize,
        action: &mut impl FnMut(&mut Self, Option<K>, Option<V>) -> Result<(), E>,
    ) -> Result<(), TraversalError<E>> {
        for p in (0..n).rev() {
            // Key and value come from the same table: the live one until a
            // callback rehashes, clears, or shift-removes an entry, then
            // the snapshot taken at that first structural change.
            // Reading the value from the replacement table at the old index
            // would pair the key with a different entry's value (or fall
            // out of bounds after a shrink rehash).
            let pair = {
                let source = self.traversals[slot].as_ref().unwrap_or(&self.table);
                source.keys[p]
                    .clone()
                    .map(|key| (key, source.values[p].clone()))
            };
            if let Some((key, value)) = pair {
                action(self, Some(key), value).map_err(TraversalError::Callback)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct K(i32);
    impl ObjectKey for K {
        fn object_hash(&self) -> i32 {
            self.0
        }
    }

    #[test]
    fn a_copy_has_its_own_table() {
        let mut map = ObjectOpenMap::default();
        map.put(Some(K(1)), Some("one"));
        let mut copy = map.clone();
        copy.put(Some(K(1)), Some("uno"));
        copy.put(Some(K(2)), Some("dos"));
        assert_eq!(map.get(Some(&K(1))), Some("one"));
        assert!(!map.contains_key(Some(&K(2))));
        assert_eq!((map.len(), copy.len()), (1, 2));
    }

    #[test]
    fn a_traversal_keeps_its_keys_through_a_rehash_in_a_callback() {
        let mut map = ObjectOpenMap::default();
        for i in 0..5 {
            map.put(Some(K(i)), Some(i));
        }
        let mut seen = Vec::new();
        map.for_each(|m, k, _| -> Result<(), ()> {
            seen.push(k.unwrap().0);
            if seen.len() == 1 {
                for i in 100..200 {
                    m.put(Some(K(i)), Some(i));
                }
            }
            Ok(())
        })
        .unwrap();
        // Keys added before the rehash sit in the old table, so the traversal may meet them: it still ends, and
        // meets each of the first five once.
        for i in 0..5 {
            assert_eq!(seen.iter().filter(|&&k| k == i).count(), 1);
        }
        assert_eq!(map.len(), 105);
    }

    #[test]
    fn a_traversal_pairs_each_key_with_its_own_value_through_a_rehash() {
        let mut map = ObjectOpenMap::default();
        for i in 0..5 {
            map.put(Some(K(i)), Some(i * 10));
        }
        let mut seen = Vec::new();
        map.for_each(|m, k, v| -> Result<(), ()> {
            seen.push((k.unwrap().0, v));
            if seen.len() == 1 {
                for i in 100..200 {
                    m.put(Some(K(i)), Some(i * 10));
                }
            }
            Ok(())
        })
        .unwrap();
        for i in 0..5 {
            let pairs: Vec<_> = seen.iter().filter(|&&(k, _)| k == i).collect();
            assert_eq!(pairs, vec![&(i, Some(i * 10))]);
        }
    }

    #[test]
    fn a_traversal_survives_a_shrink_rehash_in_a_callback() {
        let mut map = ObjectOpenMap::default();
        for i in 0..100 {
            map.put(Some(K(i)), Some(i));
        }
        let mut seen = Vec::new();
        map.for_each(|m, k, v| -> Result<(), ()> {
            seen.push((k.unwrap().0, v));
            if seen.len() == 1 {
                for i in 0..95 {
                    m.remove(Some(&K(i)));
                }
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(map.len(), 5);
        assert!(seen.iter().all(|&(k, v)| v == Some(k)));
    }

    #[test]
    fn a_cursor_visits_each_key_once_through_a_rehash_mid_walk() {
        // A world callback flooding definitions during add/remove-modifier
        // dispatch rehashes the table; a slot-index cursor then skipped or
        // revisited attributes. The key-bound cursor visits the original
        // five exactly once, each paired with its own live value.
        let mut map = ObjectOpenMap::default();
        for i in 0..5 {
            map.put(Some(K(i)), Some(i * 10));
        }
        let mut cursor = map.cursor();
        let mut seen = Vec::new();
        while cursor.has_next() {
            let entry = map.next_entry(&mut cursor).unwrap();
            seen.push((
                map.entry_key(&entry).unwrap().unwrap().0,
                map.entry_value(&entry).unwrap(),
            ));
            if seen.len() == 1 {
                for i in 100..300 {
                    map.put(Some(K(i)), Some(i * 10));
                }
            }
        }
        seen.sort();
        assert_eq!(
            seen,
            (0..5).map(|i| (i, Some(i * 10))).collect::<Vec<_>>()
        );
        assert_eq!(map.len(), 205);
    }

    #[test]
    fn a_cursor_and_entry_are_bound_to_their_own_map() {
        let mut a = ObjectOpenMap::default();
        a.put(Some(K(1)), Some(10));
        let mut b = ObjectOpenMap::default();
        b.put(Some(K(1)), Some(20));
        let mut copy = a.clone();

        let mut cursor = a.cursor();
        // Another map, and a clone of the owner, both refuse the cursor
        // without advancing or consuming it.
        assert_eq!(b.next_entry(&mut cursor).err(), Some(CursorError::NoCurrentEntry));
        assert_eq!(
            copy.next_entry(&mut cursor).err(),
            Some(CursorError::NoCurrentEntry)
        );
        let entry = a.next_entry(&mut cursor).unwrap();
        assert_eq!(b.entry_key(&entry), Err(CursorError::NoCurrentEntry));
        assert_eq!(b.entry_value(&entry), Err(CursorError::NoCurrentEntry));
        assert_eq!(
            b.set_entry_value(&entry, Some(99)),
            Err(CursorError::NoCurrentEntry)
        );
        assert_eq!(b.get(Some(&K(1))), Some(20));
        assert_eq!(
            b.remove_current(&mut cursor),
            Err(CursorError::NoCurrentEntry)
        );
        assert_eq!(b.get(Some(&K(1))), Some(20));
        // The owning map still reads, writes, and removes through them.
        assert_eq!(a.entry_value(&entry).unwrap(), Some(10));
        assert_eq!(a.set_entry_value(&entry, Some(11)).unwrap(), Some(10));
        a.remove_current(&mut cursor).unwrap();
        assert!(!a.contains_key(Some(&K(1))));
        assert_eq!(copy.get(Some(&K(1))), Some(10));
        copy.clear();
        assert!(copy.is_empty());
    }

    #[test]
    fn remove_current_after_a_rehash_removes_only_its_own_key() {
        let mut map = ObjectOpenMap::default();
        for i in 0..5 {
            map.put(Some(K(i)), Some(i));
        }
        let mut cursor = map.cursor();
        let entry = map.next_entry(&mut cursor).unwrap();
        let key = map.entry_key(&entry).unwrap().unwrap();
        for i in 100..300 {
            map.put(Some(K(i)), Some(i));
        }
        // The entry re-reads its key's value across the rehash, and
        // remove_current deletes that key, not whatever took its old slot.
        assert_eq!(map.entry_value(&entry).unwrap(), Some(key.0));
        map.remove_current(&mut cursor).unwrap();
        assert!(!map.contains_key(Some(&key)));
        assert_eq!(map.len(), 204);
        assert_eq!(map.entry_key(&entry), Err(CursorError::NoCurrentEntry));
        assert_eq!(
            map.remove_current(&mut cursor),
            Err(CursorError::NoCurrentEntry)
        );
        for i in 0..5 {
            if i != key.0 {
                assert_eq!(map.get(Some(&K(i))), Some(i));
            }
        }
    }

    #[test]
    fn a_traversal_survives_a_clear_in_a_callback() {
        // The null entry is visited first; clearing there used to
        // drop every unvisited entry, because the traversal was only
        // registered after the null callback and clear filled the
        // live table in place instead of snapshotting it like a
        // rehash. The walk still reads the pairs it started on.
        let mut map = ObjectOpenMap::default();
        map.put(None, Some(-1));
        for i in 0..5 {
            map.put(Some(K(i)), Some(i * 10));
        }
        let mut seen = Vec::new();
        map.for_each(|m, k, v| -> Result<(), ()> {
            seen.push((k.map(|k| k.0), v));
            if seen.len() == 1 {
                m.clear();
            }
            Ok(())
        })
        .unwrap();
        assert!(map.is_empty());
        seen.sort();
        assert_eq!(
            seen,
            std::iter::once((None, Some(-1)))
                .chain((0..5).map(|i| (Some(i), Some(i * 10))))
                .collect::<Vec<_>>()
        );

        // Same for a clear in a non-null callback.
        let mut map = ObjectOpenMap::default();
        for i in 0..5 {
            map.put(Some(K(i)), Some(i * 10));
        }
        let mut seen = Vec::new();
        map.for_each(|m, k, v| -> Result<(), ()> {
            seen.push((k.unwrap().0, v));
            if seen.len() == 1 {
                m.clear();
            }
            Ok(())
        })
        .unwrap();
        assert!(map.is_empty());
        seen.sort();
        assert_eq!(
            seen,
            (0..5).map(|i| (i, Some(i * 10))).collect::<Vec<_>>()
        );
    }

    #[test]
    fn removal_never_shrinks_below_construction_table() {
        // Default n = minN = 32 (table slots = n + 1); fastutil
        // halves only while n > minN once size < maxFill / 4, and
        // never reduces the table below its construction size, so
        // removing from a small default map keeps n = 32.
        // Shrinking to 16 changed the slot layout and entries()
        // order vs Horizon.
        let mut map = ObjectOpenMap::default();
        map.put(None, Some(-1));
        for i in 0..5 {
            map.put(Some(K(i)), Some(i * 10));
        }
        assert_eq!(map.table.keys.len(), 33);
        assert_eq!(map.remove(Some(&K(0))), Some(0));
        assert_eq!(map.table.keys.len(), 33);
        assert_eq!(map.len(), 5);
        assert_eq!(map.get(None), Some(-1));
        for i in 1..5 {
            assert_eq!(map.get(Some(&K(i))), Some(i * 10));
        }
        assert_eq!(map.entries().len(), 5);
        assert_eq!(map.remove(Some(&K(1))), Some(10));
        assert_eq!(map.table.keys.len(), 33);
        assert_eq!(map.len(), 4);

        // A grown map (n = 64) does halve back once
        // size < maxFill / 4 = 12, but stops at minN = 32.
        let mut map = ObjectOpenMap::default();
        for i in 0..40 {
            map.put(Some(K(i)), Some(i));
        }
        assert_eq!(map.table.keys.len(), 65);
        for i in 0..30 {
            assert_eq!(map.remove(Some(&K(i))), Some(i));
        }
        assert_eq!(map.len(), 10);
        assert_eq!(map.table.keys.len(), 33);
        for i in 30..40 {
            assert_eq!(map.get(Some(&K(i))), Some(i));
        }
        assert_eq!(map.remove(Some(&K(30))), Some(30));
        assert_eq!(map.table.keys.len(), 33);
    }

    #[test]
    fn cursor_removal_never_halves_the_table() {
        // fastutil does not halve when deleting through an
        // iterator, even past the shrink threshold; the next
        // plain removal does.
        let mut map = ObjectOpenMap::default();
        for i in 0..40 {
            map.put(Some(K(i)), Some(i));
        }
        assert_eq!(map.table.keys.len(), 65);
        let mut cursor = map.cursor();
        for _ in 0..30 {
            let _entry = map.next_entry(&mut cursor).unwrap();
            map.remove_current(&mut cursor).unwrap();
        }
        assert_eq!(map.len(), 10);
        assert_eq!(map.table.keys.len(), 65);
        let survivor = map.entries()[0].0.clone().unwrap();
        assert!(map.remove(Some(&survivor)).is_some());
        assert_eq!(map.len(), 9);
        assert_eq!(map.table.keys.len(), 33);
    }

    #[test]
    fn structural_ops_move_values_instead_of_cloning_them() {
        // Growth/shrink rehashes, shift deletion, and removal used to
        // clone every stored value they touched (the production values
        // are attribute instances/modifier templates, and keys are
        // strings): a rehash cloned the whole table, each shift step
        // cloned the moved pair, and `remove` cloned the value it
        // returned even though the slot was being emptied anyway.
        // With no traversal needing a snapshot, all of those are moves
        // now, so a clone-counting value stays at zero through a
        // growth rehash, thirty removals (shift deletes plus the
        // shrink rehash back to n = 32), and a null removal.
        #[derive(Debug)]
        struct Counted {
            v: i32,
            clones: Rc<Cell<usize>>,
        }
        impl Clone for Counted {
            fn clone(&self) -> Self {
                self.clones.set(self.clones.get() + 1);
                Self {
                    v: self.v,
                    clones: self.clones.clone(),
                }
            }
        }
        let clones = Rc::new(Cell::new(0));
        let counted = |v: i32| Counted {
            v,
            clones: clones.clone(),
        };
        let mut map = ObjectOpenMap::default();
        for i in 0..40 {
            map.put(Some(K(i)), Some(counted(i)));
        }
        assert_eq!(map.table.keys.len(), 65);
        assert_eq!(clones.get(), 0);
        for i in 0..30 {
            assert_eq!(map.remove(Some(&K(i))).map(|c| c.v), Some(i));
        }
        assert_eq!(map.len(), 10);
        assert_eq!(map.table.keys.len(), 33);
        assert_eq!(clones.get(), 0);
        map.put(None, Some(counted(-1)));
        assert_eq!(map.remove(None).map(|c| c.v), Some(-1));
        assert_eq!(clones.get(), 0);
        // The survivors are intact (this `get` is the first clone).
        for i in 30..40 {
            assert_eq!(map.get(Some(&K(i))).map(|c| c.v), Some(i));
        }
    }

    #[test]
    fn a_traversal_never_revisits_an_entry_shifted_by_a_removal_in_a_callback() {
        // All eight keys share one home slot, so they form a single
        // probe cluster and the descending walk meets 147 first.
        // Removing the other seven in that callback shift-deletes
        // the cluster down under the walk's position: reading the
        // live table then met 147 a second time and never met the
        // removed seven at all. The first shift snapshots the
        // table for the traversal (as a rehash or clear does), so
        // the walk reads the pairs it started on, each exactly
        // once, while the live map keeps only the survivor.
        let keys = [20, 21, 62, 63, 104, 105, 146, 147];
        let mut map = ObjectOpenMap::default();
        for i in keys {
            map.put(Some(K(i)), Some(i * 10));
        }
        let mut seen = Vec::new();
        map.for_each(|m, k, v| -> Result<(), ()> {
            let k = k.unwrap().0;
            seen.push((k, v));
            if seen.len() == 1 {
                for i in keys {
                    if i != k {
                        m.remove(Some(&K(i)));
                    }
                }
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(
            seen,
            keys.iter()
                .rev()
                .map(|&i| (i, Some(i * 10)))
                .collect::<Vec<_>>()
        );
        assert_eq!(map.len(), 1);
        assert_eq!(map.get(Some(&K(147))), Some(1470));
    }

    #[test]
    fn a_cursor_walk_clones_no_key_past_capture() {
        // `next_entry` used to clone the captured key out of the
        // cursor and clone it again keeping the entry as the
        // cursor's current one (two attribute-name string clones
        // per step in production). The key now moves out of the
        // cursor and the entry shares it behind an `Rc`, so the
        // only key clones in a walk are the cursor's capture.
        // The null entry rides along: its captured slot is also
        // taken, and it must still read as the null entry, not
        // as an already-visited one.
        #[derive(Debug)]
        struct CountedKey {
            v: i32,
            clones: Rc<Cell<usize>>,
        }
        impl Clone for CountedKey {
            fn clone(&self) -> Self {
                self.clones.set(self.clones.get() + 1);
                Self {
                    v: self.v,
                    clones: self.clones.clone(),
                }
            }
        }
        impl PartialEq for CountedKey {
            fn eq(&self, other: &Self) -> bool {
                self.v == other.v
            }
        }
        impl Eq for CountedKey {}
        impl ObjectKey for CountedKey {
            fn object_hash(&self) -> i32 {
                self.v
            }
        }
        let clones = Rc::new(Cell::new(0));
        let key = |v: i32| CountedKey {
            v,
            clones: clones.clone(),
        };
        let mut map = ObjectOpenMap::default();
        map.put(None, Some(-1));
        for i in 0..5 {
            map.put(Some(key(i)), Some(i * 10));
        }
        clones.set(0);
        let mut cursor = map.cursor();
        assert_eq!(clones.get(), 5);
        let mut seen = Vec::new();
        let mut last = None;
        while cursor.has_next() {
            let entry = map.next_entry(&mut cursor).unwrap();
            seen.push(map.entry_value(&entry).unwrap());
            last = Some(entry);
        }
        assert_eq!(clones.get(), 5);
        seen.sort();
        assert_eq!(
            seen,
            vec![Some(-1), Some(0), Some(10), Some(20), Some(30), Some(40)]
        );
        assert_eq!(
            map.next_entry(&mut cursor).err(),
            Some(CursorError::NoSuchElement)
        );
        // The taken key still drives entry reads and removal.
        let last = last.unwrap();
        let last_key = map.entry_key(&last).unwrap();
        map.remove_current(&mut cursor).unwrap();
        assert_eq!(map.len(), 5);
        assert!(!map.contains_key(last_key.as_ref()));
        assert_eq!(map.entry_key(&last), Err(CursorError::NoCurrentEntry));
    }

    #[test]
    fn a_rehash_moves_the_old_table_into_the_last_waiting_traversal() {
        // A rehash during a traversal snapshots the old table for
        // every waiting slot. It used to clone that table once per
        // slot on top of cloning each pair into the new table, even
        // though the old table is discarded: with one waiting
        // traversal every value was cloned twice, with two nested
        // traversals three times. The old table now moves into the
        // last waiting slot, so one traversal costs only the pairs
        // cloned into the new table and two cost one extra table.
        #[derive(Debug)]
        struct Counted {
            v: i32,
            clones: Rc<Cell<usize>>,
        }
        impl Clone for Counted {
            fn clone(&self) -> Self {
                self.clones.set(self.clones.get() + 1);
                Self {
                    v: self.v,
                    clones: self.clones.clone(),
                }
            }
        }
        let clones = Rc::new(Cell::new(0));
        let counted = |v: i32| Counted {
            v,
            clones: clones.clone(),
        };
        let build = |waiting: usize| {
            let mut map = ObjectOpenMap::default();
            map.put(None, Some(counted(-1)));
            for i in 0..5 {
                map.put(Some(K(i)), Some(counted(i * 10)));
            }
            // Waiting traversal slots, as `for_each` registers them
            // before its first callback.
            for _ in 0..waiting {
                map.traversals.push(None);
            }
            clones.set(0);
            map.rehash(64);
            map
        };
        // Six pairs (null plus five) cloned into the new table;
        // the snapshot itself is the moved old table.
        let map = build(1);
        assert_eq!(clones.get(), 6);
        assert_eq!(map.len(), 6);
        let snapshot = map.traversals[0].as_ref().unwrap();
        assert_eq!(snapshot.keys.len(), 33);
        let mut snapshot_values: Vec<i32> = snapshot
            .values
            .iter()
            .flatten()
            .map(|value| value.v)
            .collect();
        snapshot_values.sort();
        assert_eq!(snapshot_values, vec![-1, 0, 10, 20, 30, 40]);
        // Two nested waiting traversals: one cloned snapshot plus
        // the moved original, never two clones.
        let map = build(2);
        assert_eq!(clones.get(), 12);
        assert!(map.traversals.iter().all(|slot| slot.is_some()));
        for slot in &map.traversals {
            let snapshot = slot.as_ref().unwrap();
            assert_eq!(snapshot.keys.len(), 33);
            assert_eq!(snapshot.values.iter().flatten().count(), 6);
        }
        // The live map kept every pair through both rehashes (this
        // `get` is the first clone after the count above).
        assert_eq!(map.get(None).map(|value| value.v), Some(-1));
        for i in 0..5 {
            assert_eq!(map.get(Some(&K(i))).map(|value| value.v), Some(i * 10));
        }
    }

    #[test]
    fn a_clear_moves_the_old_table_into_the_last_waiting_traversal() {
        // Clearing during a traversal snapshots the table for every
        // waiting slot. It used to clone that table once per slot
        // and then drop the originals in place, even though the
        // cleared table is discarded: with one waiting traversal
        // every value was cloned once for nothing, with two nested
        // traversals twice. The old table now moves into the last
        // waiting slot (only earlier slots clone it) and the live
        // map restarts from a fresh table of the same size.
        #[derive(Debug)]
        struct Counted {
            v: i32,
            clones: Rc<Cell<usize>>,
        }
        impl Clone for Counted {
            fn clone(&self) -> Self {
                self.clones.set(self.clones.get() + 1);
                Self {
                    v: self.v,
                    clones: self.clones.clone(),
                }
            }
        }
        let clones = Rc::new(Cell::new(0));
        let counted = |v: i32| Counted {
            v,
            clones: clones.clone(),
        };
        let build = |waiting: usize| {
            let mut map = ObjectOpenMap::default();
            map.put(None, Some(counted(-1)));
            for i in 0..5 {
                map.put(Some(K(i)), Some(counted(i * 10)));
            }
            // Waiting traversal slots, as `for_each` registers them
            // before its first callback.
            for _ in 0..waiting {
                map.traversals.push(None);
            }
            clones.set(0);
            map.clear();
            map
        };
        // One waiting traversal: the snapshot is the moved old
        // table, so nothing is cloned at all.
        let mut map = build(1);
        assert_eq!(clones.get(), 0);
        assert!(map.is_empty());
        assert_eq!(map.table.keys.len(), 33);
        let snapshot = map.traversals[0].as_ref().unwrap();
        assert_eq!(snapshot.keys.len(), 33);
        let mut snapshot_values: Vec<i32> = snapshot
            .values
            .iter()
            .flatten()
            .map(|value| value.v)
            .collect();
        snapshot_values.sort();
        assert_eq!(snapshot_values, vec![-1, 0, 10, 20, 30, 40]);
        // The cleared map is reusable and its new pairs never reach
        // the snapshot the traversal is still reading.
        map.put(Some(K(7)), Some(counted(70)));
        assert_eq!(map.get(Some(&K(7))).map(|value| value.v), Some(70));
        assert_eq!(
            map.traversals[0]
                .as_ref()
                .unwrap()
                .values
                .iter()
                .flatten()
                .count(),
            6
        );
        // Two nested waiting traversals: one cloned snapshot plus
        // the moved original, never two clones.
        let map = build(2);
        assert_eq!(clones.get(), 6);
        assert!(map.is_empty());
        assert!(map.traversals.iter().all(|slot| slot.is_some()));
        for slot in &map.traversals {
            let snapshot = slot.as_ref().unwrap();
            assert_eq!(snapshot.keys.len(), 33);
            assert_eq!(snapshot.values.iter().flatten().count(), 6);
        }
        // No traversal waiting: clear still just empties the map.
        let mut map = ObjectOpenMap::default();
        map.put(None, Some(counted(-1)));
        map.put(Some(K(1)), Some(counted(10)));
        clones.set(0);
        map.clear();
        assert_eq!(clones.get(), 0);
        assert!(map.is_empty());
        assert_eq!(map.table.keys.len(), 33);
        assert!(!map.contains_key(None));
        assert!(!map.contains_key(Some(&K(1))));
    }
}
