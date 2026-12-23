//! The pinned operation buckets use open-addressed maps. Preserve their slot
//! iteration order because reassociating floating-point modifiers changes values.
//!
//! Horizon copy (`AttributeInstance`'s per-operation
//! `Object2ObjectOpenHashMap<Identifier, AttributeModifier>` buckets),
//! harmonized to Bedrock at the boundary in `super::Modifier::new`: modifier
//! ids arrive as Bedrock command/plugin strings, are canonicalised through
//! `Identifier::parse` (bare ids gain `minecraft:`), and carry the Java
//! identifier hash this map mixes exactly as fastutil does. Key and value are
//! the same `Modifier` here, so `values()` can borrow in descending slot
//! order without cloning; that is why this bucket is not folded into
//! `crate::object_open_map::ObjectOpenMap`, whose entries are owned clones.
//!
//! Live status, honestly: the only caller is `super::Instance`
//! (`insert_operation`/`remove`/`operation_modifiers` feeding
//! `compute_value`), reached through `LiveAttributes`/`EntityAttributes`,
//! which have no production caller in `src/` yet. The root server still owns
//! attribute output through name-only `player.attr_modifiers` plus amounts
//! baked into `attr_overrides` by the `/attribute` command path. Wiring
//! `LiveAttributes` into the root player/mob attribute state and deleting
//! that duplicate is integrator work in shared caller files; until then this
//! module is copied, harmonized and test-pinned, not completely fully live.
use super::Modifier;
#[derive(Clone, Debug)]
pub(super) struct OperationMap {
    slots: Vec<Option<Modifier>>,
    len: usize,
}
impl Default for OperationMap {
    fn default() -> Self {
        Self {
            slots: vec![None; 32],
            len: 0,
        }
    }
}
fn mixed(m: &Modifier) -> usize {
    let h = m.0.hash.wrapping_mul(0x9e37_79b9);
    (h ^ (h >> 16)) as usize
}
fn capacity(len: usize) -> usize {
    ((len as f64 / 0.75).ceil() as usize)
        .max(2)
        .next_power_of_two()
}
impl OperationMap {
    pub(super) fn values(&self) -> impl Iterator<Item = &Modifier> {
        self.slots.iter().rev().filter_map(Option::as_ref)
    }
    fn max_fill(&self) -> usize {
        self.slots.len() * 3 / 4
    }
    fn find(&self, m: &Modifier) -> usize {
        let mask = self.slots.len() - 1;
        let mut p = mixed(m) & mask;
        while self.slots[p].as_ref().is_some_and(|old| old.id() != m.id()) {
            p = (p + 1) & mask;
        }
        p
    }
    pub(super) fn put(&mut self, m: Modifier) {
        let p = self.find(&m);
        let new = self.slots[p].is_none();
        self.slots[p] = Some(m);
        if new {
            let old = self.len;
            self.len += 1;
            if old >= self.max_fill() {
                self.rehash(capacity(self.len + 1));
            }
        }
    }
    fn rehash(&mut self, n: usize) {
        let old = std::mem::replace(&mut self.slots, vec![None; n]);
        for m in old.into_iter().rev().flatten() {
            let p = self.find(&m);
            self.slots[p] = Some(m);
        }
    }
    pub(super) fn remove(&mut self, m: &Modifier) {
        let p = self.find(m);
        if self.slots[p].is_none() {
            return;
        }
        self.len -= 1;
        let mask = self.slots.len() - 1;
        let mut hole = p;
        loop {
            let mut p = (hole + 1) & mask;
            loop {
                let Some(key) = self.slots[p].as_ref() else {
                    self.slots[hole] = None;
                    // fastutil never shrinks below the construction-time
                    // table size (`minN`): removeEntry requires
                    // `n > minN && size < maxFill / 4 &&
                    // n > DEFAULT_INITIAL_SIZE`. Every bucket here is
                    // default-constructed (directly, cloned, or via
                    // copy_for_replace), so minN is the default
                    // n = arraySize(16, 0.75) = 32. Shrinking a small
                    // default bucket to n = 16 changed slot layout
                    // (hence descending iteration order, hence
                    // floating-point reassociation in compute_value)
                    // versus Horizon's bucket, which stays at 32.
                    if self.slots.len() > 32 && self.len < self.max_fill() / 4 {
                        self.rehash(self.slots.len() / 2);
                    }
                    return;
                };
                let home = mixed(key) & mask;
                let moves = if hole <= p {
                    hole >= home || home > p
                } else {
                    hole >= home && home > p
                };
                if moves {
                    break;
                }
                p = (p + 1) & mask;
            }
            self.slots[hole] = self.slots[p].take();
            hole = p;
        }
    }
    pub(super) fn copy_for_replace(&self) -> Self {
        let mut result = Self::default();
        let n = capacity(self.len);
        if n > result.slots.len() {
            result.rehash(n);
        }
        for m in self.values() {
            result.put(m.clone());
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attributes::Operation;

    fn modifier(id: &str, amount: f64) -> Modifier {
        Modifier::new(id, amount, Operation::AddValue).unwrap()
    }

    fn ids(map: &OperationMap) -> Vec<&str> {
        map.values().map(Modifier::id).collect()
    }

    #[test]
    fn put_replaces_same_id_without_growing_and_remove_absent_is_noop() {
        let mut map = OperationMap::default();
        map.put(modifier("test:a", 1.0));
        map.put(modifier("test:b", 2.0));
        // Same canonical id (bare form gains the minecraft namespace in
        // Modifier::new, so spell it the same way) replaces in place.
        map.put(modifier("test:a", 3.0));
        assert_eq!(map.len, 2);
        let a = map
            .values()
            .find(|m| m.id() == "test:a")
            .expect("test:a present");
        assert_eq!(a.amount(), 3.0);

        map.remove(&modifier("test:absent", 0.0));
        assert_eq!(map.len, 2);
        map.remove(&modifier("test:a", 0.0));
        assert_eq!(ids(&map), ["test:b"]);
    }

    #[test]
    fn removing_the_middle_of_a_collision_cluster_keeps_the_rest_findable() {
        // Three ids sharing one home slot form a probe cluster in insertion
        // order; values() walks slots descending, so the cluster reads back
        // in reverse insertion order.
        // Keep the home slot clear of the table end so the cluster does not
        // wrap and the descending-slot order below is unambiguous.
        let mut cluster: Vec<Modifier> = Vec::new();
        let mut candidate = 0;
        while cluster.len() < 3 {
            let m = modifier(&format!("test:cluster{candidate}"), candidate as f64);
            candidate += 1;
            let home = mixed(&m) & 31;
            if cluster
                .first()
                .map_or(home <= 29, |first| mixed(first) & 31 == home)
            {
                cluster.push(m);
            }
        }
        let mut map = OperationMap::default();
        for m in &cluster {
            map.put(m.clone());
        }
        assert_eq!(
            ids(&map),
            [cluster[2].id(), cluster[1].id(), cluster[0].id()]
        );

        // Backward-shift deletion: the third entry must slide into the hole
        // and stay reachable (a later replace finds it, not a second copy).
        map.remove(&cluster[1]);
        assert_eq!(map.len, 2);
        map.put(modifier(cluster[2].id(), 99.0));
        assert_eq!(map.len, 2);
        let third = map
            .values()
            .find(|m| m.id() == cluster[2].id())
            .expect("third cluster entry still present");
        assert_eq!(third.amount(), 99.0);
        assert!(map.values().any(|m| m.id() == cluster[0].id()));
    }

    #[test]
    fn grow_then_shrink_keeps_every_survivor() {
        let mut map = OperationMap::default();
        for i in 0..40 {
            map.put(modifier(&format!("test:m{i}"), i as f64));
        }
        assert_eq!(map.len, 40);
        assert!(map.slots.len() > 32, "bucket grew past the default table");
        for i in 0..40 {
            assert!(
                map.values().any(|m| m.id() == format!("test:m{i}")),
                "test:m{i} present after grow"
            );
        }

        for i in 0..35 {
            map.remove(&modifier(&format!("test:m{i}"), 0.0));
        }
        assert_eq!(map.len, 5);
        for i in 35..40 {
            assert!(
                map.values().any(|m| m.id() == format!("test:m{i}")),
                "test:m{i} present after shrink"
            );
        }

        // Reinsertion after shrink still works.
        map.put(modifier("test:m0", 7.0));
        assert_eq!(map.len, 6);
    }

    #[test]
    fn removal_never_shrinks_below_construction_table_size() {
        // Default n = 32 is fastutil's minN for this bucket: even once
        // len < maxFill / 4 = 6, removal must not shrink it to 16, or
        // slot layout (and descending iteration order) diverges from
        // Horizon's bucket.
        let mut map = OperationMap::default();
        for i in 0..5 {
            map.put(modifier(&format!("test:s{i}"), i as f64));
        }
        assert_eq!(map.slots.len(), 32);
        map.remove(&modifier("test:s0", 0.0));
        assert_eq!(map.len, 4);
        assert_eq!(map.slots.len(), 32);
        for i in 1..5 {
            assert!(
                map.values().any(|m| m.id() == format!("test:s{i}")),
                "test:s{i} present at the construction-size floor"
            );
        }
        map.remove(&modifier("test:s1", 0.0));
        assert_eq!(map.slots.len(), 32);
        assert_eq!(map.len, 3);

        // A bucket that grew past minN still shrinks, but only back
        // down to 32: 40 entries grow to n = 64, and dropping below
        // maxFill / 4 = 12 halves it to the floor, never below.
        let mut grown = OperationMap::default();
        for i in 0..40 {
            grown.put(modifier(&format!("test:g{i}"), i as f64));
        }
        assert_eq!(grown.slots.len(), 64);
        for i in 0..29 {
            grown.remove(&modifier(&format!("test:g{i}"), 0.0));
        }
        assert_eq!(grown.len, 11);
        assert_eq!(grown.slots.len(), 32);
        for i in 29..35 {
            grown.remove(&modifier(&format!("test:g{i}"), 0.0));
        }
        assert_eq!(grown.len, 5);
        assert_eq!(grown.slots.len(), 32);
        for i in 35..40 {
            assert!(
                grown.values().any(|m| m.id() == format!("test:g{i}")),
                "test:g{i} present after shrinking to the floor"
            );
        }
    }

    #[test]
    fn copy_for_replace_is_independent_and_complete() {
        let mut map = OperationMap::default();
        for i in 0..40 {
            map.put(modifier(&format!("test:c{i}"), i as f64));
        }
        let mut copy = map.copy_for_replace();
        assert_eq!(copy.len, map.len);
        let mut copied = ids(&copy);
        copied.sort_unstable();
        let mut original = ids(&map);
        original.sort_unstable();
        assert_eq!(copied, original);

        copy.put(modifier("test:c0", 123.0));
        copy.remove(&modifier("test:c1", 0.0));
        let untouched = map
            .values()
            .find(|m| m.id() == "test:c0")
            .expect("original test:c0 present");
        assert_eq!(untouched.amount(), 0.0);
        assert_eq!(map.len, 40);
    }
}
