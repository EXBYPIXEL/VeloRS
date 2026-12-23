//! Iteration order of the Java hash collections vanilla keeps keys in:
//! fastutil's open hash maps (open addressing with linear probing,
//! backward-shift deletion and rehashing at the load factor), such as the
//! scoreboard's `Object2ObjectOpenHashMap<String, _>` and the natural spawn
//! counter's `Long2ByteOpenHashMap`. Commands list, `scoreboard.dat` saves,
//! and natural spawning walks chunks, in these orders. (`java.util.HashSet`
//! order is owned by `horizon_core::java_hash_map::JavaHashSet`.)
use horizon_core::java_hash_map::java_string_hash;
use std::borrow::Borrow;

/// A key as a fastutil open hash map places it: `HashCommon.mix` of its hash,
/// and whether it is a primitive map's null key (0), kept out of the table.
pub trait OpenKey: PartialEq {
    fn mix(&self) -> usize;
    fn is_null(&self) -> bool {
        false
    }
}
impl OpenKey for str {
    fn mix(&self) -> usize {
        mix(java_string_hash(self))
    }
}
impl OpenKey for String {
    fn mix(&self) -> usize {
        mix(java_string_hash(self))
    }
}
impl OpenKey for i64 {
    fn mix(&self) -> usize {
        let h = (*self as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let h = h ^ (h >> 32);
        (h ^ (h >> 16)) as u32 as usize
    }
    fn is_null(&self) -> bool {
        *self == 0
    }
}

/// The keys of a fastutil open hash map in their table slots.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenOrder<K = String> {
    keys: Vec<Option<K>>,
    /// The null key (`containsNullKey`): first in `iter` and in `stream`.
    null: Option<K>,
    size: usize,
    min_n: usize,
    load: f32,
}
impl<K: OpenKey + Clone> Default for OpenOrder<K> {
    /// `new Object2ObjectOpenHashMap<>()`: 16 expected entries, load 0.75.
    fn default() -> Self {
        Self::new(16, 0.75)
    }
}
/// `HashCommon.mix`.
fn mix(x: i32) -> usize {
    let h = (x as u32).wrapping_mul(0x9E37_79B9);
    (h ^ (h >> 16)) as usize
}
/// `HashCommon.arraySize`.
fn array_size(expected: usize, f: f32) -> usize {
    let wanted = (expected as f64 / f64::from(f)).ceil() as usize;
    wanted.max(2).next_power_of_two()
}
/// `HashCommon.maxFill`.
fn max_fill(n: usize, f: f32) -> usize {
    ((n as f64 * f64::from(f)).ceil() as usize).min(n - 1)
}
impl<K: OpenKey + Clone> OpenOrder<K> {
    pub fn new(expected: usize, load: f32) -> Self {
        // fastutil's constructor throws `IllegalArgumentException` unless
        // `0 < f <= 1`. Without this, a load above 1 (or NaN/negative,
        // whose `max_fill` collapses to 0) lets the table fill completely
        // without growing, so the next probe for an absent key in
        // `insert`/`contains`/`remove` never reaches an empty slot and
        // loops forever; a zero load overflows `array_size` instead.
        assert!(
            load > 0.0 && load <= 1.0,
            "load factor must be greater than 0 and smaller than or equal to 1"
        );
        let n = array_size(expected, load);
        Self {
            keys: vec![None; n],
            null: None,
            size: 0,
            min_n: n,
            load,
        }
    }
    pub fn len(&self) -> usize {
        self.size
    }
    pub fn is_empty(&self) -> bool {
        self.size == 0
    }
    fn slot<Q: ?Sized + OpenKey>(&self, key: &Q) -> usize {
        key.mix() & (self.keys.len() - 1)
    }
    pub fn contains<Q: ?Sized + OpenKey>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        if key.is_null() {
            return self.null.is_some();
        }
        let mask = self.keys.len() - 1;
        let mut pos = self.slot(key);
        while let Some(k) = &self.keys[pos] {
            if k.borrow() == key {
                return true;
            }
            pos = (pos + 1) & mask;
        }
        false
    }
    /// `put`: false when the key was already there.
    pub fn insert<Q: ?Sized + OpenKey + ToOwned<Owned = K>>(&mut self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        let mask = self.keys.len() - 1;
        let mut pos = self.slot(key);
        let slot = if key.is_null() {
            &mut self.null
        } else {
            while let Some(k) = &self.keys[pos] {
                if k.borrow() == key {
                    return false;
                }
                pos = (pos + 1) & mask;
            }
            &mut self.keys[pos]
        };
        if slot.replace(key.to_owned()).is_some() {
            return false;
        }
        // `if (size++ >= maxFill) rehash(arraySize(size + 1, f))`.
        let old = self.size;
        self.size += 1;
        if old >= max_fill(self.keys.len(), self.load) {
            self.rehash(array_size(self.size + 1, self.load));
        }
        true
    }
    /// `remove`: false when the key was not there.
    pub fn remove<Q: ?Sized + OpenKey>(&mut self, key: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        let mask = self.keys.len() - 1;
        let mut pos = self.slot(key);
        if key.is_null() {
            if self.null.take().is_none() {
                return false;
            }
        } else {
            loop {
                match &self.keys[pos] {
                    None => return false,
                    Some(k) if k.borrow() == key => break,
                    Some(_) => pos = (pos + 1) & mask,
                }
            }
            self.shift_keys(pos);
        }
        self.size -= 1;
        let n = self.keys.len();
        if n > self.min_n && self.size < max_fill(n, self.load) / 4 && n > 16 {
            self.rehash(n / 2);
        }
        true
    }
    fn shift_keys(&mut self, mut pos: usize) {
        let mask = self.keys.len() - 1;
        loop {
            let last = pos;
            pos = (last + 1) & mask;
            loop {
                // Borrow only to decide whether this key shifts: cloning
                // here allocated a fresh `String` for every probed slot
                // of every `remove` (the scoreboard keys), even for keys
                // that stay put. A shifting key is moved with `take`
                // instead; the hole it leaves is the next `last`, and the
                // scan reaches the table's empty slot before wrapping
                // back to that hole, so it is never read as empty early.
                let Some(curr) = &self.keys[pos] else {
                    self.keys[last] = None;
                    return;
                };
                let slot = self.slot(curr);
                let stop = if last <= pos {
                    last >= slot || slot > pos
                } else {
                    last >= slot && slot > pos
                };
                if stop {
                    self.keys[last] = self.keys[pos].take();
                    break;
                }
                pos = (pos + 1) & mask;
            }
        }
    }
    fn rehash(&mut self, new_n: usize) {
        let old = std::mem::replace(&mut self.keys, vec![None; new_n]);
        let mask = new_n - 1;
        // `for (int j = realSize(); j-- != 0;) { while (key[--i] == null); ... }`
        for key in old.into_iter().rev().flatten() {
            let mut pos = key.mix() & mask;
            while self.keys[pos].is_some() {
                pos = (pos + 1) & mask;
            }
            self.keys[pos] = Some(key);
        }
    }
    /// `iterator()` and `forEach`: from the last slot down.
    pub fn iter(&self) -> impl Iterator<Item = &K> {
        self.null.iter().chain(self.keys.iter().rev().flatten())
    }
    /// `spliterator()` (what `stream()` uses): the null key first, then from
    /// the first slot up, as fastutil's does (checked against its bundled
    /// `Long2ByteOpenHashMap`).
    pub fn stream(&self) -> impl Iterator<Item = &K> {
        self.null.iter().chain(self.keys.iter().flatten())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::java_hash_map::JavaHashSet;

    #[test]
    fn hash_and_order() {
        assert_eq!(java_string_hash("harness"), {
            "harness"
                .chars()
                .fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c as i32))
        });
        let mut o = OpenOrder::new(16, 0.5);
        for k in ["harness", "harness_h"] {
            o.insert(k);
        }
        assert_eq!(o.iter().count(), 2);
        let mut asc: Vec<&String> = o.stream().collect();
        asc.reverse();
        assert_eq!(asc, o.iter().collect::<Vec<_>>());
        o.remove("harness");
        assert_eq!(o.iter().collect::<Vec<_>>(), vec!["harness_h"]);
        for i in 0..40 {
            o.insert(&format!("k{i}"));
        }
        assert_eq!(o.iter().count(), 41);
        for i in 0..40 {
            o.remove(&format!("k{i}"));
        }
        assert_eq!(o.iter().collect::<Vec<_>>(), vec!["harness_h"]);
    }

    /// fastutil's spliterator visits the null key (0) before the table, as its
    /// iterator does; the table slots go up rather than down.
    #[test]
    fn stream_puts_the_null_key_first() {
        let mut o = OpenOrder::<i64>::new(16, 0.75);
        for k in [1, 0, 2] {
            o.insert(&k);
        }
        let mut stream: Vec<i64> = o.stream().copied().collect();
        assert_eq!(stream.first(), Some(&0));
        let iter: Vec<i64> = o.iter().copied().collect();
        assert_eq!(iter.first(), Some(&0));
        stream[1..].reverse();
        assert_eq!(stream, iter);
    }

    #[test]
    fn hash_set_buckets() {
        let mut s = JavaHashSet::<String>::default();
        for i in 0..30 {
            assert!(s.insert(&format!("p{i}")));
        }
        assert!(!s.insert("p3"));
        assert_eq!(s.len(), 30);
        assert!(s.remove_str("p3") && !s.iter().any(|k| k == "p3"));
        // "Aa" and "BB" share a hash: insertion order within the bucket.
        let mut t = JavaHashSet::<String>::default();
        t.insert("BB");
        t.insert("Aa");
        assert_eq!(t.iter().collect::<Vec<_>>(), vec!["BB", "Aa"]);
    }

    /// fastutil rejects a load factor outside `(0, 1]`; accepting one
    /// would let the table fill without growing and hang the next probe.
    #[test]
    fn invalid_load_factor_is_rejected() {
        for load in [0.0, -0.5, f32::NAN, f32::INFINITY, 1.5] {
            assert!(
                std::panic::catch_unwind(|| OpenOrder::<String>::new(16, load)).is_err(),
                "load {load} must be rejected"
            );
        }
        // The boundary fastutil allows still works and keeps probing.
        let mut o = OpenOrder::<String>::new(16, 1.0);
        for i in 0..40 {
            assert!(o.insert(&format!("k{i}")));
        }
        assert_eq!(o.len(), 40);
        assert!(!o.contains("absent"));
    }

    /// A key whose clones are counted, placed at a chosen home slot.
    #[derive(Debug, PartialEq)]
    struct Counted {
        id: u32,
        slot: usize,
    }
    static CLONES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    impl Clone for Counted {
        fn clone(&self) -> Self {
            CLONES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Self {
                id: self.id,
                slot: self.slot,
            }
        }
    }
    impl OpenKey for Counted {
        fn mix(&self) -> usize {
            self.slot
        }
    }

    /// Backward-shift deletion must move keys, not clone them: with
    /// `String` keys each clone in `shift_keys` was a fresh allocation
    /// per probed slot, including slots whose key stays put.
    #[test]
    fn remove_shifts_keys_without_cloning_them() {
        use std::sync::atomic::Ordering::Relaxed;
        let mut o = OpenOrder::<Counted>::new(16, 0.75);
        // Eight keys homing to slot 5 fill slots 5..=12; a ninth homing
        // to its own slot 13 is probed during the shift but stays put.
        for id in 0..8 {
            assert!(o.insert(&Counted { id, slot: 5 }));
        }
        assert!(o.insert(&Counted { id: 99, slot: 13 }));
        CLONES.store(0, Relaxed);
        assert!(o.remove(&Counted { id: 0, slot: 5 }));
        assert_eq!(CLONES.load(Relaxed), 0, "remove cloned a probed key");
        // The cluster shifted one slot down; the slot-13 key did not move.
        let ids: Vec<u32> = o.stream().map(|k| k.id).collect();
        assert_eq!(ids, vec![1, 2, 3, 4, 5, 6, 7, 99]);
        assert_eq!(o.len(), 8);
        for id in 1..8 {
            assert!(o.contains(&Counted { id, slot: 5 }));
        }
        assert!(o.contains(&Counted { id: 99, slot: 13 }));
        assert!(!o.contains(&Counted { id: 0, slot: 5 }));
    }
}
