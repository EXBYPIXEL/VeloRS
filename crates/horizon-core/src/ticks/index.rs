//! Deadline index whose traversal matches the pinned fastutil long map. Heap
//! insertion order decides exact ties between chunk heads after save loading.
#[derive(Clone, Debug)]
pub(super) struct DeadlineIndex {
    keys: Vec<i64>,
    values: Vec<i64>,
    zero: bool,
    size: usize,
    /// Conservative lower bound on all stored deadlines (`i64::MAX` when empty).
    /// Lowered on every `put`, reset to `i64::MAX` when `remove` empties the map,
    /// and tightened to the exact minimum on every `visit`.
    min_deadline: i64,
}
fn mix(key: i64) -> usize {
    let mut value = (key as u64).wrapping_mul(0x9e3779b97f4a7c15);
    value ^= value >> 32;
    (value ^ (value >> 16)) as usize
}
impl Default for DeadlineIndex {
    fn default() -> Self {
        Self {
            keys: vec![0; 33],
            values: vec![0; 33],
            zero: false,
            size: 0,
            min_deadline: i64::MAX,
        }
    }
}
impl DeadlineIndex {
    fn capacity(&self) -> usize {
        self.keys.len() - 1
    }
    fn find(&self, key: i64) -> usize {
        if key == 0 {
            return self.capacity();
        }
        let mask = self.capacity() - 1;
        let mut slot = mix(key) & mask;
        while self.keys[slot] != 0 && self.keys[slot] != key {
            slot = (slot + 1) & mask;
        }
        slot
    }
    pub(super) fn put(&mut self, key: i64, value: i64) {
        let slot = self.find(key);
        let exists = if key == 0 {
            self.zero
        } else {
            self.keys[slot] != 0
        };
        self.values[slot] = value;
        self.min_deadline = self.min_deadline.min(value);
        if exists {
            return;
        }
        self.keys[slot] = key;
        if key == 0 {
            self.zero = true;
        }
        let old_size = self.size;
        self.size += 1;
        if old_size >= self.capacity() * 3 / 4 {
            self.rehash(self.capacity() * 2);
        }
    }
    fn rehash(&mut self, capacity: usize) {
        let old_keys = std::mem::replace(&mut self.keys, vec![0; capacity + 1]);
        let old_values = std::mem::replace(&mut self.values, vec![0; capacity + 1]);
        for slot in (0..old_keys.len() - 1).rev() {
            if old_keys[slot] == 0 {
                continue;
            }
            let destination = self.find(old_keys[slot]);
            self.keys[destination] = old_keys[slot];
            self.values[destination] = old_values[slot];
        }
        self.values[capacity] = *old_values.last().unwrap();
    }
    fn shift_keys(&mut self, mut hole: usize, mut wrapped: Option<&mut Vec<i64>>) {
        let mask = self.capacity() - 1;
        loop {
            let mut slot = (hole + 1) & mask;
            loop {
                let key = self.keys[slot];
                if key == 0 {
                    self.keys[hole] = 0;
                    return;
                }
                let home = mix(key) & mask;
                let crosses = if hole <= slot {
                    hole >= home || home > slot
                } else {
                    hole >= home && home > slot
                };
                if crosses {
                    break;
                }
                slot = (slot + 1) & mask;
            }
            if slot < hole
                && let Some(wrapped) = wrapped.as_deref_mut()
            {
                wrapped.push(self.keys[slot]);
            }
            self.keys[hole] = self.keys[slot];
            self.values[hole] = self.values[slot];
            hole = slot;
        }
    }
    pub(super) fn remove(&mut self, key: i64) {
        let slot = self.find(key);
        if key == 0 {
            if !self.zero {
                return;
            }
            self.zero = false;
        } else {
            if self.keys[slot] == 0 {
                return;
            }
            self.shift_keys(slot, None);
        }
        self.size -= 1;
        if self.size == 0 {
            self.min_deadline = i64::MAX;
        }
        // Loop, not a single halving: `visit` removals never shrink, so the
        // size can already be far below the threshold when `remove` runs,
        // and one halving would leave a vastly oversized table that every
        // later `visit` still scans slot by slot. Gradual removal stops
        // after one halving, as before (load ~3/8 is above the threshold).
        while self.capacity() > 32 && self.size < self.capacity() * 3 / 16 {
            self.rehash(self.capacity() / 2);
        }
    }
    pub(super) fn has_due(&self, game_time: i64) -> bool {
        self.size > 0 && self.min_deadline <= game_time
    }
    /// Visit in vanilla iterator order. The callback updates the deadline and
    /// returns true to remove the entry. Regular iterator removal does not shrink.
    pub(super) fn visit(&mut self, mut action: impl FnMut(i64, &mut i64) -> bool) {
        let mut remaining = self.size;
        let mut position = self.capacity() as isize;
        let mut wrapped = Vec::new();
        let mut zero = self.zero;
        let mut next_min = i64::MAX;
        while remaining > 0 {
            remaining -= 1;
            let slot = if zero {
                zero = false;
                self.capacity()
            } else {
                loop {
                    position -= 1;
                    if position < 0 {
                        break self.find(wrapped[(-position - 1) as usize]);
                    }
                    if self.keys[position as usize] != 0 {
                        break position as usize;
                    }
                }
            };
            let key = self.keys[slot];
            if !action(key, &mut self.values[slot]) {
                next_min = next_min.min(self.values[slot]);
                continue;
            }
            if slot == self.capacity() {
                self.zero = false;
                self.size -= 1;
            } else if position >= 0 {
                self.shift_keys(slot, Some(&mut wrapped));
                self.size -= 1;
            } else {
                self.remove(key);
            }
        }
        self.min_deadline = next_min;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    #[test]
    fn zero_key_is_a_real_entry() {
        let mut index = DeadlineIndex::default();
        assert!(!index.has_due(i64::MAX));
        index.put(0, 50);
        index.put(1, 10);
        assert!(index.has_due(10));
        index.remove(0);
        index.remove(0);
        let mut seen = Vec::new();
        index.visit(|key, _| {
            seen.push(key);
            false
        });
        assert_eq!(seen, [1]);
        assert!(!index.has_due(9));
        assert!(index.has_due(10));
    }

    /// `visit` removals do not shrink, so after a visit drains a grown
    /// table the next `remove` must shrink repeatedly until the capacity
    /// matches the size again, not halve only once and leave the table
    /// orders of magnitude oversized.
    #[test]
    fn remove_after_visit_drain_shrinks_to_minimum_capacity() {
        let mut index = DeadlineIndex::default();
        index.put(1, 100);
        for key in 2..=200 {
            index.put(key, 1000);
        }
        assert_eq!(index.capacity(), 512);
        index.visit(|key, _| key != 1);
        assert_eq!(index.size, 1);
        assert_eq!(index.capacity(), 512);
        index.put(999, 200);
        index.remove(999);
        assert_eq!(index.capacity(), 32);
        assert!(!index.has_due(99));
        assert!(index.has_due(100));
        let mut seen = Vec::new();
        index.visit(|key, deadline| {
            seen.push((key, *deadline));
            false
        });
        assert_eq!(seen, [(1, 100)]);
    }

    /// Random put/remove/visit against a HashMap model: visit must see every
    /// live key exactly once with its current deadline, removals and deadline
    /// updates must stick, and the bound must be exact after a visit and
    /// conservative (never miss a due entry) between visits.
    #[test]
    fn random_operations_match_a_hash_map_model() {
        let mut seed = 0x1234_5678_u64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..40 {
            let mut index = DeadlineIndex::default();
            let mut model: HashMap<i64, i64> = HashMap::new();
            for _ in 0..1500 {
                match next() % 10 {
                    0..=5 => {
                        let key = (next() % 400) as i64 - 200;
                        let value = (next() % 2000) as i64 - 1000;
                        index.put(key, value);
                        model.insert(key, value);
                    }
                    6..=7 => {
                        let key = (next() % 400) as i64 - 200;
                        index.remove(key);
                        model.remove(&key);
                    }
                    _ => {
                        let threshold = (next() % 2000) as i64 - 1000;
                        let mut seen = Vec::new();
                        index.visit(|key, deadline| {
                            seen.push(key);
                            assert_eq!(model.get(&key), Some(&*deadline));
                            if *deadline <= threshold {
                                true
                            } else {
                                *deadline += 7;
                                false
                            }
                        });
                        assert_eq!(seen.len(), model.len());
                        assert_eq!(
                            seen.into_iter().collect::<HashSet<_>>(),
                            model.keys().copied().collect::<HashSet<_>>()
                        );
                        model.retain(|_, deadline| {
                            if *deadline <= threshold {
                                false
                            } else {
                                *deadline += 7;
                                true
                            }
                        });
                        let exact = model.values().min().copied();
                        for time in [-1001, -500, 0, 500, 2000] {
                            assert_eq!(index.has_due(time), exact.is_some_and(|m| m <= time));
                        }
                    }
                }
                if let Some(min) = model.values().min() {
                    assert!(index.has_due(*min));
                }
                if model.is_empty() {
                    assert!(!index.has_due(i64::MAX));
                }
            }
        }
    }
}
