//! Default fastutil ObjectOpenHashSet storage and live iterator semantics.
//! Key hashing/equality must be pure; null is represented by None.
//!
//! Bedrock harmonization: owned `String` keys (the form Bedrock-side
//! stores such as the per-player unlocked-recipe set hold) hash exactly
//! as Java strings do, via Horizon's `java_string_hash`, so a set of
//! Bedrock ids keeps fastutil's table layout and iteration order
//! instead of a local `HashSet`'s randomized order.
//!
//! Production callers (live tree): `src/crafting.rs` `RecipeUnlocks`
//! (add/remove/contains/values/clear on the unlocked-recipe set),
//! `attribute_map`/`attributes::live` (updates/sync sets), and the
//! cursor walks in `effect_notifications`/`live_attribute_updates`.
//! Sole `ObjectOpenSet` definition in the tree; no local duplicate.
//! Known limit: cursor `remove_current` does not shrink the table
//! (unlike `remove`), so cursor indices stay valid; slot layout can
//! therefore differ from fastutil after cursor removals until a
//! later rehash.
pub trait ObjectKey: Eq {
    fn object_hash(&self) -> i32;
}
impl ObjectKey for String {
    fn object_hash(&self) -> i32 {
        horizon_core::java_hash_map::java_string_hash(self)
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorError {
    NoSuchElement,
    NoCurrentEntry,
    MissingWrapped,
    IndexOutOfBounds,
}
/// Identity of one set instance, so a cursor cannot be replayed
/// against a different set (or a clone) that happens to hold the
/// same keys. A fastutil iterator is bound to the set that made it;
/// this detached cursor must enforce the same binding, because the
/// attribute-refresh callbacks may change which pending set is
/// selected between `next` calls.
fn next_set_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}
pub struct Cursor<K> {
    set_id: u64,
    position: i32,
    last: i32,
    remaining: i32,
    null: bool,
    wrapped: Option<Vec<Option<K>>>,
    /// Element most recently returned by `next` (`Some(None)` is the
    /// null element). Lets `remove_current` tell "already removed by
    /// a callback / clear / rehash" apart from a live slot index.
    current: Option<Option<K>>,
}
impl<K> Cursor<K> {
    pub fn has_next(&self) -> bool {
        self.remaining != 0
    }
}
pub struct ObjectOpenSet<K> {
    id: u64,
    slots: Vec<Option<K>>,
    size: i32,
    null: bool,
}
/// A copy with its own table: the copy's changes never reach the
/// original, and the original's cursors must not read or remove
/// through it, so a clone gets a fresh identity.
impl<K: Clone> Clone for ObjectOpenSet<K> {
    fn clone(&self) -> Self {
        Self {
            id: next_set_id(),
            slots: self.slots.clone(),
            size: self.size,
            null: self.null,
        }
    }
}
impl<K> Default for ObjectOpenSet<K> {
    fn default() -> Self {
        Self {
            id: next_set_id(),
            slots: std::iter::repeat_with(|| None).take(33).collect(),
            size: 0,
            null: false,
        }
    }
}
/// Java `AbstractSet.equals`: same elements (null included), regardless
/// of table capacity or insertion history.
impl<K: ObjectKey + Clone> PartialEq for ObjectOpenSet<K> {
    fn eq(&self, other: &Self) -> bool {
        self.size == other.size
            && self
                .values()
                .all(|value| other.contains(value))
    }
}
impl<K: ObjectKey + Clone> Eq for ObjectOpenSet<K> {}
impl<K: ObjectKey + Clone + std::fmt::Debug> std::fmt::Debug for ObjectOpenSet<K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.values()).finish()
    }
}
fn mixed(hash: i32) -> usize {
    let h = (hash as u32).wrapping_mul(0x9e3779b9);
    (h ^ (h >> 16)) as usize
}
impl<K: ObjectKey + Clone> ObjectOpenSet<K> {
    pub fn len(&self) -> i32 {
        self.size
    }
    pub fn is_empty(&self) -> bool {
        self.size == 0
    }
    fn n(&self) -> usize {
        self.slots.len() - 1
    }
    fn max_fill(&self) -> i32 {
        (self.n() * 3 / 4) as i32
    }
    fn find(&self, key: &K) -> usize {
        let mask = self.n() - 1;
        let mut p = mixed(key.object_hash()) & mask;
        while self.slots[p].as_ref().is_some_and(|old| old != key) {
            p = (p + 1) & mask;
        }
        p
    }
    pub fn contains(&self, key: Option<&K>) -> bool {
        key.map_or(self.null, |key| self.slots[self.find(key)].is_some())
    }
    pub fn get(&self, key: &K) -> Option<&K> {
        self.slots[self.find(key)].as_ref()
    }
    pub fn values(&self) -> impl Iterator<Item = Option<&K>> {
        self.null.then_some(None).into_iter().chain(
            self.slots[..self.n()]
                .iter()
                .rev()
                .filter_map(|v| v.as_ref().map(Some)),
        )
    }
    pub fn add(&mut self, key: Option<K>) -> bool {
        if let Some(key) = key {
            let p = self.find(&key);
            if self.slots[p].is_some() {
                return false;
            }
            self.slots[p] = Some(key);
        } else {
            if self.null {
                return false;
            }
            self.null = true;
        }
        let old = self.size;
        self.size = self.size.wrapping_add(1);
        if old >= self.max_fill() {
            self.rehash(
                (((self.size + 1) as f64 / 0.75).ceil() as usize)
                    .max(2)
                    .next_power_of_two(),
            );
        }
        true
    }
    fn rehash(&mut self, capacity: usize) {
        let old = std::mem::replace(&mut self.slots, vec![None; capacity + 1]);
        for key in old.into_iter().rev().flatten() {
            let p = self.find(&key);
            self.slots[p] = Some(key);
        }
    }
    fn shift(
        &mut self,
        mut hole: usize,
        mut cursor: Option<&mut Cursor<K>>,
    ) -> Result<(), CursorError> {
        let mask = self.n() - 1;
        loop {
            let mut p = (hole + 1) & mask;
            loop {
                let Some(key) = &self.slots[p] else {
                    *self
                        .slots
                        .get_mut(hole)
                        .ok_or(CursorError::IndexOutOfBounds)? = None;
                    return Ok(());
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
            if p < hole
                && let Some(cursor) = &mut cursor
            {
                cursor
                    .wrapped
                    .get_or_insert_with(Vec::new)
                    .push(self.slots[p].clone());
            }
            let key = self.slots[p].take();
            *self
                .slots
                .get_mut(hole)
                .ok_or(CursorError::IndexOutOfBounds)? = key;
            hole = p;
        }
    }
    pub fn remove(&mut self, key: Option<&K>) -> bool {
        if !self.remove_without_shrink(key) {
            return false;
        }
        // fastutil: `n > DEFAULT_INITIAL_SIZE (16)`, not `> 32`. The
        // default table is n = arraySize(16, 0.75) = 32, so a small
        // default set still shrinks to n = 16 on removal; stopping at
        // 32 kept a different slot layout (and `values()` order, the
        // unlocked-recipe id order Bedrock sends) than Horizon.
        if self.n() > 16 && self.size < self.max_fill() / 4 {
            self.rehash(self.n() / 2);
        }
        true
    }
    /// Removal without the shrink rehash, for `remove_current`: a
    /// cursor's slot indices must stay valid, so no cursor removal
    /// path may shrink (and thereby redistribute) the table.
    fn remove_without_shrink(&mut self, key: Option<&K>) -> bool {
        if let Some(key) = key {
            let p = self.find(key);
            if self.slots[p].is_none() {
                return false;
            }
            self.size = self.size.wrapping_sub(1);
            self.shift(p, None).unwrap();
        } else {
            if !self.null {
                return false;
            }
            self.null = false;
            self.size = self.size.wrapping_sub(1);
        }
        true
    }
    pub fn clear(&mut self) {
        if self.size == 0 {
            return;
        }
        self.size = 0;
        self.null = false;
        self.slots.fill(None);
    }
    pub fn cursor(&self) -> Cursor<K> {
        Cursor {
            set_id: self.id,
            position: self.n() as i32,
            last: -1,
            remaining: self.size,
            null: self.null,
            wrapped: None,
            current: None,
        }
    }
    /// The cursor reads the live slot array. Unlike HashMap it has no
    /// modification counter, including when callbacks clear or resize the set.
    pub fn next(&self, cursor: &mut Cursor<K>) -> Result<Option<K>, CursorError> {
        if cursor.set_id != self.id {
            // Wrong set: leave the cursor untouched for its own set
            // instead of walking (and later clearing) this one.
            return Err(CursorError::NoCurrentEntry);
        }
        if !cursor.has_next() {
            return Err(CursorError::NoSuchElement);
        }
        // A callback may have removed enough elements to shrink the
        // table below `cursor.position`; scanning from the stale
        // index then hit `IndexOutOfBounds` and burned `remaining`
        // on every call, losing elements still in the set. Clamp to
        // the live table top (position == n is the normal start).
        let n = self.n() as i32;
        if cursor.position > n {
            cursor.position = n;
        }
        cursor.remaining = cursor.remaining.wrapping_sub(1);
        if cursor.null {
            cursor.null = false;
            if self.null {
                cursor.last = self.n() as i32;
                cursor.current = Some(None);
                return Ok(None);
            }
            // A callback removed the null element before it was
            // returned: returning it anyway was a phantom element
            // no longer in the set. Count it as consumed (on top
            // of the element this call returns) and scan on.
            if cursor.remaining > 0 {
                cursor.remaining -= 1;
            }
        }
        loop {
            cursor.position = cursor.position.wrapping_sub(1);
            if cursor.position < 0 {
                let idx = cursor.position.wrapping_neg().wrapping_sub(1) as usize;
                match cursor.wrapped.as_ref().and_then(|w| w.get(idx)) {
                    Some(Some(key)) => {
                        if !self.contains(Some(key)) {
                            // Wrapped entry removed by a callback
                            // (remove/clear) after it was queued:
                            // skip it instead of returning a phantom
                            // element no longer in the set, mirroring
                            // the removed-null handling above.
                            if cursor.remaining > 0 {
                                cursor.remaining -= 1;
                            }
                            continue;
                        }
                        let value = Some(key.clone());
                        cursor.last = i32::MIN;
                        cursor.current = Some(value.clone());
                        return Ok(value);
                    }
                    Some(None) => {
                        // Wrapped entry already removed; skip it
                        // instead of returning a phantom null.
                        if cursor.remaining > 0 {
                            cursor.remaining -= 1;
                        }
                        continue;
                    }
                    None => {
                        // A callback removed every remaining element
                        // (clear/remove), or the wrapped list is
                        // exhausted. Terminate the cursor cleanly:
                        // leaking MissingWrapped/IndexOutOfBounds
                        // here left `has_next` true and repeated the
                        // internal error on every call.
                        cursor.remaining = 0;
                        cursor.last = -1;
                        cursor.current = None;
                        return Err(CursorError::NoSuchElement);
                    }
                }
            }
            let key = self
                .slots
                .get(cursor.position as usize)
                .ok_or(CursorError::IndexOutOfBounds)?;
            if key.is_some() {
                cursor.last = cursor.position;
                cursor.current = Some(key.clone());
                return Ok(key.clone());
            }
        }
    }
    pub fn remove_current(&mut self, cursor: &mut Cursor<K>) -> Result<(), CursorError> {
        if cursor.set_id != self.id {
            // Wrong set: leave the cursor's current entry intact for
            // its own set instead of removing this set's same key.
            return Err(CursorError::NoCurrentEntry);
        }
        if cursor.last == -1 {
            return Err(CursorError::NoCurrentEntry);
        }
        // The set has no modification counter, so a callback may have
        // cleared it, removed the current element, or rehashed it
        // (shrinking `n` past `cursor.last`) between `next` and here.
        // Removing by stale slot index then shifted an unrelated
        // element into the hole and decremented `size` below the
        // real element count (negative after `clear`). Validate
        // against the element `next` actually returned instead:
        // already gone is simply already removed, and an element a
        // rehash moved is removed by key.
        let current = cursor.current.take();
        if cursor.position < 0 {
            let wrapped = cursor.wrapped.as_mut().ok_or(CursorError::MissingWrapped)?;
            let key = wrapped
                .get_mut(cursor.position.wrapping_neg().wrapping_sub(1) as usize)
                .ok_or(CursorError::IndexOutOfBounds)?
                .take();
            // No shrink here (see `remove_without_shrink`), and a
            // wrapped entry already taken must not fall through to
            // removing the null element.
            if let Some(key) = &key {
                self.remove_without_shrink(Some(key));
            }
            cursor.last = -1;
            return Ok(());
        }
        match current {
            Some(None) => {
                if self.null {
                    self.null = false;
                    self.size = self.size.wrapping_sub(1);
                }
            }
            Some(Some(key)) => {
                // Slot first: the common in-place case needs only
                // this equality check, not a Java-string hash and
                // probe (`contains`) over the whole key. Only a
                // callback that moved or removed the element pays
                // for the `find` below.
                if self
                    .slots
                    .get(cursor.last as usize)
                    .is_some_and(|slot| slot.as_ref() == Some(&key))
                {
                    self.shift(cursor.last as usize, Some(cursor))?;
                    self.size = self.size.wrapping_sub(1);
                } else {
                    // A rehash moved it (slot index stale), or a
                    // callback already removed/cleared it. Remove
                    // by key if still present, but without
                    // shrinking: a shrink rehash here would
                    // redistribute the table under the cursor's
                    // remaining slot indices.
                    let p = self.find(&key);
                    if self.slots[p].is_some() {
                        self.shift(p, None)?;
                        self.size = self.size.wrapping_sub(1);
                    }
                }
            }
            None => return Err(CursorError::NoCurrentEntry),
        }
        cursor.last = -1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set_of(ids: &[&str]) -> ObjectOpenSet<String> {
        let mut set = ObjectOpenSet::default();
        for id in ids {
            assert!(set.add(Some(id.to_string())));
        }
        set
    }

    #[test]
    fn string_keys_hash_like_java_and_dedupe() {
        // Java String.hashCode: "Aa" and "BB" collide at 2112, so both
        // must survive probing in the same table.
        assert_eq!("Aa".to_string().object_hash(), 2112);
        assert_eq!("BB".to_string().object_hash(), 2112);
        let mut set = set_of(&["Aa", "BB", "minecraft:stick"]);
        assert_eq!(set.len(), 3);
        assert!(!set.add(Some("BB".to_string())));
        assert!(set.contains(Some(&"Aa".to_string())));
        assert!(!set.contains(Some(&"minecraft:stone".to_string())));
        assert!(set.remove(Some(&"Aa".to_string())));
        assert!(!set.contains(Some(&"Aa".to_string())));
        assert!(set.contains(Some(&"BB".to_string())));
        assert!(!set.remove(Some(&"Aa".to_string())));
    }

    #[test]
    fn null_is_an_element_and_clear_empties() {
        let mut set = set_of(&["minecraft:stick"]);
        assert!(set.add(None));
        assert!(!set.add(None));
        assert!(set.contains(None));
        assert_eq!(set.len(), 2);
        assert_eq!(set.values().next(), Some(None));
        assert!(set.remove(None));
        assert!(!set.contains(None));
        set.clear();
        assert!(set.is_empty());
        assert_eq!(set.values().count(), 0);
    }

    #[test]
    fn growth_and_equality_ignore_capacity() {
        let ids: Vec<String> = (0..100).map(|i| format!("minecraft:recipe_{i}")).collect();
        let mut set = ObjectOpenSet::default();
        for id in &ids {
            assert!(set.add(Some(id.clone())));
        }
        assert_eq!(set.len(), 100);
        for id in &ids {
            assert!(set.contains(Some(id)));
        }
        // Same elements built in reverse order: equal as a Java set even
        // though the tables differ.
        let mut reversed = ObjectOpenSet::default();
        for id in ids.iter().rev() {
            reversed.add(Some(id.clone()));
        }
        assert_eq!(set, reversed);
        assert_ne!(set, set_of(&["minecraft:stick"]));
        for id in &ids[..90] {
            assert!(set.remove(Some(id)));
        }
        assert_eq!(set.len(), 10);
        for id in &ids[90..] {
            assert!(set.contains(Some(id)));
        }
    }

    #[test]
    fn removal_shrinks_default_table_to_fastutil_floor() {
        // Default n = 32 (slots = n + 1); fastutil shrinks while
        // n > DEFAULT_INITIAL_SIZE (16) once size < maxFill / 4 = 6,
        // so removing from a small default set lands at n = 16 and
        // never below it.
        let mut set = set_of(&["a", "b", "c", "d", "e"]);
        assert_eq!(set.slots.len(), 33);
        assert!(set.remove(Some(&"a".to_string())));
        assert_eq!(set.slots.len(), 17);
        assert_eq!(set.len(), 4);
        for id in ["b", "c", "d", "e"] {
            assert!(set.contains(Some(&id.to_string())));
        }
        assert_eq!(set.values().count(), 4);
        assert!(set.remove(Some(&"b".to_string())));
        assert_eq!(set.slots.len(), 17);
    }

    #[test]
    fn cursor_walks_live_set_and_removes_current() {
        let mut set = set_of(&["a", "b", "c"]);
        let mut cursor = set.cursor();
        let mut seen = Vec::new();
        while cursor.has_next() {
            let value = set.next(&mut cursor).unwrap().unwrap();
            if value == "b" {
                set.remove_current(&mut cursor).unwrap();
            }
            seen.push(value);
        }
        seen.sort();
        assert_eq!(seen, ["a", "b", "c"]);
        assert!(!set.contains(Some(&"b".to_string())));
        assert_eq!(set.len(), 2);
        assert_eq!(set.next(&mut cursor), Err(CursorError::NoSuchElement));
    }

    #[test]
    fn remove_current_after_clear_or_removal_does_not_corrupt_size() {
        // No modification counter: a callback may clear the set (or
        // remove the current element) between next() and
        // remove_current(). That must not drive len negative or
        // shift an unrelated element into the stale hole.
        let mut set = set_of(&["a", "b", "c"]);
        let mut cursor = set.cursor();
        let _ = set.next(&mut cursor).unwrap();
        set.clear();
        set.remove_current(&mut cursor).unwrap();
        assert_eq!(set.len(), 0);
        assert!(set.is_empty());
        assert!(set.add(Some("d".to_string())));
        assert_eq!(set.len(), 1);
        assert!(set.contains(Some(&"d".to_string())));

        let mut set = set_of(&["a", "b", "c"]);
        let mut cursor = set.cursor();
        let value = set.next(&mut cursor).unwrap().unwrap();
        assert!(set.remove(Some(&value)));
        set.remove_current(&mut cursor).unwrap();
        assert_eq!(set.len(), 2);
        assert_eq!(set.values().count(), 2);
        assert!(!set.contains(Some(&value)));
    }

    #[test]
    fn next_after_callback_shrink_scans_live_table() {
        // Callback removals shrink the table below cursor.position:
        // next() must scan the live (smaller) table and return the
        // elements still present, not IndexOutOfBounds while burning
        // `remaining`. 30 ids grow the table to n = 64, so the first
        // cursor position is >= 29; removing down to 3 ids shrinks
        // it to n = 16.
        let ids: Vec<String> = (0..30).map(|i| format!("minecraft:recipe_{i}")).collect();
        let mut set = ObjectOpenSet::default();
        for id in &ids {
            assert!(set.add(Some(id.clone())));
        }
        assert_eq!(set.slots.len(), 65);
        let mut cursor = set.cursor();
        let first = set.next(&mut cursor).unwrap().unwrap();
        let kept: Vec<String> = ids.iter().filter(|id| **id != first).take(3).cloned().collect();
        for id in &ids {
            if !kept.contains(id) {
                assert!(set.remove(Some(id)));
            }
        }
        assert_eq!(set.slots.len(), 17);
        assert_eq!(set.len(), 3);
        let mut seen = Vec::new();
        for _ in 0..3 {
            seen.push(set.next(&mut cursor).unwrap().unwrap());
        }
        seen.sort();
        let mut kept_sorted = kept.clone();
        kept_sorted.sort();
        assert_eq!(seen, kept_sorted);
    }

    #[test]
    fn remove_current_null_after_removal_does_not_corrupt_size() {
        // Null element removed before remove_current (the removal
        // also shrinks the default table past cursor.last).
        let mut set = set_of(&["a"]);
        assert!(set.add(None));
        let mut cursor = set.cursor();
        assert_eq!(set.next(&mut cursor).unwrap(), None);
        assert!(set.remove(None));
        set.remove_current(&mut cursor).unwrap();
        assert_eq!(set.len(), 1);
        assert!(set.contains(Some(&"a".to_string())));
    }

    #[test]
    fn cursor_is_bound_to_its_own_set() {
        // A fastutil iterator belongs to the set that made it. The
        // refresh callbacks may change which pending set is selected
        // mid-walk, so replaying a cursor on another set (or a clone)
        // holding the same keys must error, not silently walk and
        // remove from that set; the cursor stays usable on its own.
        let mut set = set_of(&["a", "b"]);
        let mut other = set.clone();
        let mut cursor = set.cursor();
        assert_eq!(
            other.next(&mut cursor),
            Err(CursorError::NoCurrentEntry)
        );
        let value = set.next(&mut cursor).unwrap().unwrap();
        assert_eq!(
            other.remove_current(&mut cursor),
            Err(CursorError::NoCurrentEntry)
        );
        assert_eq!(other.len(), 2);
        assert!(other.contains(Some(&value)));
        set.remove_current(&mut cursor).unwrap();
        assert_eq!(set.len(), 1);
        assert!(!set.contains(Some(&value)));
        assert_eq!(other.len(), 2);
        assert!(other.contains(Some(&value)));
    }

    #[test]
    fn remove_current_of_moved_element_does_not_shrink_table() {
        // Cursor removal never shrinks the table, so the cursor's
        // slot indices stay valid. That held for the in-place and
        // null paths but not when a callback had moved the current
        // element (here: clear + re-add, so it sits at its home slot
        // instead of the displaced slot `next` returned it from):
        // that path went through `remove`, whose shrink rehash
        // redistributed the table under the cursor.
        let ids: Vec<String> = (0..30).map(|i| format!("minecraft:recipe_{i}")).collect();
        let mut set = ObjectOpenSet::default();
        for id in &ids {
            assert!(set.add(Some(id.clone())));
        }
        assert_eq!(set.slots.len(), 65);
        let target = ids
            .iter()
            .find(|id| {
                let slot = set
                    .slots
                    .iter()
                    .position(|slot| slot.as_ref() == Some(*id))
                    .unwrap();
                slot != mixed(id.object_hash()) & 63
            })
            .expect("30 ids in a 64-slot table include a displaced one")
            .clone();
        let mut cursor = set.cursor();
        loop {
            if set.next(&mut cursor).unwrap().unwrap() == target {
                break;
            }
        }
        set.clear();
        assert!(set.add(Some(target.clone())));
        assert!(set.add(Some("a".to_string())));
        assert!(set.add(Some("b".to_string())));
        set.remove_current(&mut cursor).unwrap();
        assert!(!set.contains(Some(&target)));
        assert_eq!(set.len(), 2);
        assert!(set.contains(Some(&"a".to_string())));
        assert!(set.contains(Some(&"b".to_string())));
        // size 2 < maxFill / 4 = 12 at n = 64: `remove` would have
        // shrunk to 33 slots; cursor removal must not.
        assert_eq!(set.slots.len(), 65);
    }

    #[test]
    fn next_after_callback_clear_terminates_cursor() {
        // Callback clears the set mid-walk: the remaining elements
        // are gone, so next() is NoSuchElement and the cursor ends,
        // not a repeated internal MissingWrapped with has_next set.
        let mut set = set_of(&["a", "b", "c"]);
        let mut cursor = set.cursor();
        let _ = set.next(&mut cursor).unwrap();
        set.clear();
        assert_eq!(set.next(&mut cursor), Err(CursorError::NoSuchElement));
        assert!(!cursor.has_next());
        assert_eq!(set.next(&mut cursor), Err(CursorError::NoSuchElement));
        assert_eq!(
            set.remove_current(&mut cursor),
            Err(CursorError::NoCurrentEntry)
        );
        assert_eq!(set.len(), 0);
    }

    #[test]
    fn next_skips_null_removed_by_callback() {
        // Null removed before the cursor returns it must not come
        // back as a phantom element; the live element is next and
        // the cursor then ends.
        let mut set = set_of(&["a"]);
        assert!(set.add(None));
        let mut cursor = set.cursor();
        assert!(set.remove(None));
        assert_eq!(
            set.next(&mut cursor).unwrap(),
            Some("a".to_string())
        );
        assert!(!cursor.has_next());
        assert_eq!(set.next(&mut cursor), Err(CursorError::NoSuchElement));
    }

    #[test]
    fn next_skips_wrapped_element_removed_by_callback() {
        // Two ids with home slot 31 in the default n = 32 table: the
        // second wraps to slot 0. Removing the first through the
        // cursor shifts the second 0 -> 31 (already scanned), so it
        // is queued in `wrapped`. If a callback then removes it,
        // next() must not return it as a phantom element from the
        // now-empty set.
        let ids: Vec<String> = (0..500)
            .map(|i| format!("k{i}"))
            .filter(|id| mixed(id.object_hash()) & 31 == 31)
            .take(2)
            .collect();
        assert_eq!(ids.len(), 2);
        let mut set = ObjectOpenSet::default();
        for id in &ids {
            assert!(set.add(Some(id.clone())));
        }
        assert_eq!(set.slots[31].as_ref(), Some(&ids[0]));
        assert_eq!(set.slots[0].as_ref(), Some(&ids[1]));
        let mut cursor = set.cursor();
        assert_eq!(set.next(&mut cursor).unwrap(), Some(ids[0].clone()));
        set.remove_current(&mut cursor).unwrap();
        assert!(set.contains(Some(&ids[1])));
        assert!(set.remove(Some(&ids[1])));
        assert!(set.is_empty());
        assert_eq!(set.next(&mut cursor), Err(CursorError::NoSuchElement));
        assert!(!cursor.has_next());
    }

    #[test]
    fn remove_current_slot_first_paths_remove_exactly_current() {
        // In-place path (slot check only, no hash/probe): colliding
        // keys "Aa"/"BB" share a Java hash, so removing the current
        // one must leave the other for its own turn.
        let mut set = set_of(&["Aa", "BB"]);
        let mut cursor = set.cursor();
        let mut seen = Vec::new();
        while cursor.has_next() {
            seen.push(set.next(&mut cursor).unwrap().unwrap());
            set.remove_current(&mut cursor).unwrap();
        }
        seen.sort();
        assert_eq!(seen, ["Aa", "BB"]);
        assert!(set.is_empty());

        // Moved path: a callback cleared and re-added, so the
        // current key no longer sits at `cursor.last` ("a" was at
        // slot 29, re-added at slot 28); the `find` fallback must
        // remove exactly it and keep the rest, without shrinking.
        let mut set = set_of(&["k0", "k1", "a"]);
        let mut cursor = set.cursor();
        assert_eq!(set.next(&mut cursor).unwrap(), Some("a".to_string()));
        set.clear();
        for id in ["a", "x", "y"] {
            assert!(set.add(Some(id.to_string())));
        }
        assert_ne!(
            set.slots[cursor.last as usize].as_ref(),
            Some(&"a".to_string())
        );
        set.remove_current(&mut cursor).unwrap();
        assert!(!set.contains(Some(&"a".to_string())));
        assert!(set.contains(Some(&"x".to_string())));
        assert!(set.contains(Some(&"y".to_string())));
        assert_eq!(set.len(), 2);
        assert_eq!(set.slots.len(), 33);

        // Already-gone path: current removed by a callback, so the
        // fallback finds nothing and size/contents stay untouched.
        let mut set = set_of(&["a", "b", "c"]);
        let mut cursor = set.cursor();
        let value = set.next(&mut cursor).unwrap().unwrap();
        assert!(set.remove(Some(&value)));
        let len_before = set.len();
        set.remove_current(&mut cursor).unwrap();
        assert_eq!(set.len(), len_before);
        assert_eq!(set.values().count(), len_before as usize);
    }
}
