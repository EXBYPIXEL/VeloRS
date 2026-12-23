//! Horizon's `SimpleDataComponentMap` (prototype), `DataComponentPatch`, and
//! `PatchedDataComponentMap`, harmonized to Bedrock: keys stand for stable
//! component-type identities instead of Java `DataComponentType` singletons,
//! and values are caller-supplied Bedrock component values whose equality
//! matches their native component. Prototypes and patches are shared
//! immutably; a patched map copy-on-writes its patch exactly like vanilla's
//! `ensureMapOwnership`, so clones and `as_patch` snapshots never observe a
//! later mutation. Callers supply prototype iteration order (Java's
//! reference-hash order has no Bedrock meaning); equality and hashing are
//! order-insensitive, as Java map equality is.
//!
//! Live wiring (grep-verified, no duplicate definition of these types):
//! `component_durability` builds/mutates a `ComponentMap` for the
//! production `src/inventory.rs` damage path, and `item_stack_storage` /
//! `item_template` carry it as stack component storage. This generic
//! kernel does no Bedrock wire encoding itself; callers own the concrete
//! keys/values and any encoding. Helpers with no caller outside this
//! file (`split`, `has_non_default`, `get_or_default`, `is_patch_empty`,
//! `clear_patch`) are crate-private until a real caller appears.
//! `item_stack_storage::transmute_copy` routes through `from_map`, so a
//! redundant patch transmuted onto an equal prototype is copied
//! verbatim there, as vanilla `PatchedDataComponentMap.fromMap` does.
//! `from_patch` itself is Horizon's sanitizing
//! apply-patch construction, not a verbatim patch constructor; the
//! verbatim shape is `new` plus `restore_patch`.
use std::{
    collections::hash_map::DefaultHasher,
    fmt,
    hash::{Hash, Hasher},
    sync::Arc,
};
#[derive(Debug)]
pub struct Prototype<K, V>(Arc<Vec<(K, V)>>);
#[derive(Debug)]
pub struct Patch<K, V>(Arc<Vec<(K, Option<V>)>>);
#[derive(Debug)]
pub struct ComponentMap<K, V> {
    prototype: Prototype<K, V>,
    patch: Patch<K, V>,
}
// Manual Clone: sharing the Arc (and copy-on-write on mutation) must not
// require K/V themselves to be Clone, unlike a derived impl.
impl<K, V> Clone for Prototype<K, V> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<K, V> Clone for Patch<K, V> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<K, V> Clone for ComponentMap<K, V> {
    fn clone(&self) -> Self {
        Self {
            prototype: self.prototype.clone(),
            patch: self.patch.clone(),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissingPrototype;
impl fmt::Display for MissingPrototype {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("removed component has no prototype value")
    }
}
impl std::error::Error for MissingPrototype {}
fn index<K: Eq, V>(entries: &[(K, V)], key: &K) -> Option<usize> {
    entries.iter().position(|(k, _)| k == key)
}
fn put<K: Eq, V>(entries: &mut Vec<(K, V)>, key: K, value: V) -> Option<V> {
    if let Some(i) = index(entries, &key) {
        Some(std::mem::replace(&mut entries[i].1, value))
    } else {
        entries.push((key, value));
        None
    }
}
fn collect_unique<K: Eq, V>(entries: impl IntoIterator<Item = (K, V)>) -> Vec<(K, V)> {
    let entries = entries.into_iter();
    // Reserve the iterator's lower bound (exact for arrays, `Vec`s,
    // and `map` over them, the shapes callers pass): pushing into an
    // unreserved `Vec` reallocates and copies at 4, 8, 16, ... entries
    // on every prototype/patch build. The cap keeps a lying or
    // duplicate-heavy iterator from preallocating unbounded storage
    // that the deduplicated result then retains; real component maps
    // hold far fewer entries than the cap.
    let mut values = Vec::with_capacity(entries.size_hint().0.min(1024));
    for (k, v) in entries {
        put(&mut values, k, v);
    }
    values
}
fn map_equal<K: Eq, V: PartialEq>(a: &[(K, V)], b: &[(K, V)]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    // Same key order is the common case (clones, a stack against its
    // own item's prototype, a snapshot patch): entry keys are unique
    // by construction, so pairwise comparison decides equality there
    // in one pass instead of rescanning `b` for every entry of `a`.
    // Checking key order before values means a same-order value
    // difference also avoids the quadratic fallback, while a
    // reordered map usually fails the key check on its first entry
    // and only then pays for the order-insensitive scan.
    if a.iter().zip(b).all(|((ak, _), (bk, _))| ak == bk) {
        a.iter().zip(b).all(|((_, av), (_, bv))| av == bv)
    } else {
        a.iter()
            .all(|(k, v)| index(b, k).is_some_and(|i| b[i].1 == *v))
    }
}
impl<K: Eq, V> Prototype<K, V> {
    pub fn new(entries: impl IntoIterator<Item = (K, V)>) -> Self {
        Self(Arc::new(collect_unique(entries)))
    }
    pub fn get(&self, key: &K) -> Option<&V> {
        index(&self.0, key).map(|i| &self.0[i].1)
    }
    pub fn entries(&self) -> &[(K, V)] {
        &self.0
    }
    /// `DataComponentMap.has`.
    pub fn has(&self, key: &K) -> bool {
        self.get(key).is_some()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// `DataComponentMap.keySet`, in caller-supplied prototype order.
    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.0.iter().map(|(k, _)| k)
    }
}
impl<K: Eq, V> Patch<K, V> {
    /// None is an explicit removal, distinct from a missing patch entry.
    pub fn new(entries: impl IntoIterator<Item = (K, Option<V>)>) -> Self {
        Self(Arc::new(collect_unique(entries)))
    }
    pub fn entries(&self) -> &[(K, Option<V>)] {
        &self.0
    }
    /// Outer `None` is "not patched"; inner `None` is an explicit removal
    /// (`!minecraft:<component>`), which beats any prototype value.
    pub fn get(&self, key: &K) -> Option<Option<&V>> {
        index(&self.0, key).map(|i| self.0[i].1.as_ref())
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    /// `DataComponentPatch.isEmpty`: no sets and no removals.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// `DataComponentPatch.split`: the added/changed values and the removed
    /// keys, each in patch order (present components vs. explicit
    /// removals). No encoding caller uses it yet, hence crate-private.
    pub(crate) fn split(&self) -> (Vec<(&K, &V)>, Vec<&K>) {
        let mut added = Vec::new();
        let mut removed = Vec::new();
        for (k, v) in self.0.iter() {
            match v {
                Some(v) => added.push((k, v)),
                None => removed.push(k),
            }
        }
        (added, removed)
    }
}
// Bounds are per-operation: construction/sharing/reads must not demand
// Clone/PartialEq values that the operation never clones or compares.
impl<K, V> ComponentMap<K, V> {
    pub fn new(prototype: Prototype<K, V>) -> Self {
        Self {
            prototype,
            patch: Patch(Arc::new(Vec::new())),
        }
    }
}
impl<K: Clone + Eq, V: Clone + PartialEq> ComponentMap<K, V> {
    pub fn from_patch(prototype: Prototype<K, V>, patch: &Patch<K, V>) -> Self {
        // One prototype scan per patch entry decides elision, and the
        // elided indices are remembered so an unsanitized patch is
        // filtered in a second pass with no further key comparisons.
        // Routing that case through `apply_patch` on an empty map
        // rescanned the prototype for every entry and, per entry,
        // rescanned the growing patch for a key that patch
        // construction already guarantees unique -- quadratic key
        // comparisons to rebuild a subset of the input in order.
        // `elided` stays unallocated on the sanitized path, which
        // still shares the patch Arc and clones nothing.
        let mut elided = Vec::new();
        for (i, (k, v)) in patch.0.iter().enumerate() {
            let keep = match v {
                Some(v) => Some(v) != prototype.get(k),
                None => prototype.get(k).is_some(),
            };
            if !keep {
                elided.push(i);
            }
        }
        if elided.is_empty() {
            Self {
                prototype,
                patch: patch.clone(),
            }
        } else {
            let mut entries = Vec::with_capacity(patch.0.len() - elided.len());
            let mut elided = elided.into_iter().peekable();
            for (i, (k, v)) in patch.0.iter().enumerate() {
                if elided.peek() == Some(&i) {
                    elided.next();
                } else {
                    entries.push((k.clone(), v.clone()));
                }
            }
            Self {
                prototype,
                patch: Patch(Arc::new(entries)),
            }
        }
    }
    /// Vanilla `PatchedDataComponentMap.fromMap`, the transmute shape:
    /// when the source prototype equals the target prototype the source
    /// is copied verbatim, redundant patch entries included (so the
    /// copy still does not equal a pristine stack, exactly as an
    /// explicitly patched vanilla stack does not stack with a plain
    /// one); only over a different prototype is the source patch
    /// re-applied and re-elided against it. `from_patch` cannot express
    /// this distinction because it never sees the source prototype.
    /// The target prototype itself is retained even in the verbatim
    /// case: equality is order-insensitive, but iteration follows the
    /// caller-supplied target order, so cloning the source would leak
    /// the old item's prototype order into the transmuted stack.
    pub(crate) fn from_map(prototype: Prototype<K, V>, source: &Self) -> Self {
        if source.prototype == prototype {
            Self {
                prototype,
                patch: source.patch.clone(),
            }
        } else {
            Self::from_patch(prototype, &source.as_patch())
        }
    }
}
impl<K: Eq, V> ComponentMap<K, V> {
    pub fn prototype(&self) -> &Prototype<K, V> {
        &self.prototype
    }
    pub fn get(&self, key: &K) -> Option<&V> {
        match index(&self.patch.0, key) {
            Some(i) => self.patch.0[i].1.as_ref(),
            None => self.prototype.get(key),
        }
    }
    pub(crate) fn has_non_default(&self, key: &K) -> bool {
        index(&self.patch.0, key).is_some()
    }
    /// `DataComponentMap.has`: a removal marker makes this false even when
    /// the prototype carries the component.
    pub fn has(&self, key: &K) -> bool {
        self.get(key).is_some()
    }
    /// `DataComponentMap.getOrDefault`: after a removal this yields the
    /// caller's default, never the prototype value.
    pub(crate) fn get_or_default<'a>(&'a self, key: &K, default: &'a V) -> &'a V {
        self.get(key).unwrap_or(default)
    }
    /// Whether the stack carries no patch at all, i.e. it is exactly its
    /// prototype (vanilla `asPatch().isEmpty()`).
    pub(crate) fn is_patch_empty(&self) -> bool {
        self.patch.is_empty()
    }
}
impl<K: Clone + Eq, V: Clone + PartialEq> ComponentMap<K, V> {
    /// Vanilla set returns the prototype value for an earlier removal marker.
    /// An unsanitized removal with no prototype causes an error after mutation.
    pub fn set(&mut self, key: K, value: Option<V>) -> Result<Option<V>, MissingPrototype> {
        // Borrow the prototype value for the elision comparison and clone
        // it only when it is actually the return value (no patch entry, or
        // an earlier removal marker); cloning it unconditionally copied a
        // potentially large component value on every set over an already
        // patched component, where the patch value is returned instead.
        let base = self.prototype.get(&key);
        // No-op sets must not `Arc::make_mut`: that deep-clones every
        // value in a patch shared with a clone/snapshot even though
        // nothing changes. A prototype-equal set with no patch entry
        // returns the prototype value; re-setting the exact patched
        // value (or re-removing over a prototype value) returns the
        // previous value exactly as the mutating path below would. A
        // prototype-equal set over an existing entry is not a no-op:
        // it elides the entry, so it falls through.
        let existing_index = index(&self.patch.0, &key);
        let existing = existing_index.map(|i| self.patch.0[i].1.as_ref());
        if value.as_ref() == base {
            if existing.is_none() {
                return Ok(base.cloned());
            }
        } else if existing == Some(value.as_ref()) {
            return match existing {
                Some(Some(previous)) => Ok(Some(previous.clone())),
                // Removal marker over a prototype value (`value` is
                // `None` and differs from `base`, so `base` is `Some`).
                Some(None) => Ok(base.cloned()),
                None => unreachable!("existing matched the new value"),
            };
        }
        // Reuse `existing_index` instead of `remove`/`put` rescanning
        // the patch for the same key: `make_mut` preserves entry
        // order, so the index stays valid, and replacing in place
        // also drops the owned key exactly as `put` did.
        let entries = Arc::make_mut(&mut self.patch.0);
        let previous = if value.as_ref() == base {
            existing_index.map(|i| entries.remove(i).1)
        } else if let Some(i) = existing_index {
            Some(std::mem::replace(&mut entries[i].1, value))
        } else {
            entries.push((key, value));
            None
        };
        match previous {
            Some(Some(v)) => Ok(Some(v)),
            Some(None) => base.cloned().map(Some).ok_or(MissingPrototype),
            None => Ok(base.cloned()),
        }
    }
    /// Vanilla `remove` is exactly `set(type, null)`, including its
    /// throw over an unsanitized removal marker with no prototype value
    /// (reachable here only via `restore_patch`); the marker is already
    /// cleared when that throw surfaces, as in `set`. This signature has
    /// no error channel, so the throw is a panic carrying the same
    /// message instead of silently swallowing the corrupt patch.
    pub fn remove(&mut self, key: K) -> Option<V> {
        match self.set(key, None) {
            Ok(previous) => previous,
            Err(error) => panic!("{error}"),
        }
    }
    pub fn apply_patch(&mut self, patch: &Patch<K, V>) {
        // Same no-op rule as `set`: an empty patch, a patch already
        // applied verbatim, or one whose entries all elide against the
        // prototype with nothing to remove must not `Arc::make_mut`
        // and deep-clone a shared patch. That pre-scan only pays when
        // the patch is actually shared: on a uniquely owned patch
        // `make_mut` clones nothing, so scanning every entry twice
        // (once to detect changes, once to apply them) was pure waste
        // on the common unshared path.
        if Arc::get_mut(&mut self.patch.0).is_none() {
            let changes = patch.0.iter().any(|(k, v)| {
                if v.as_ref() == self.prototype.get(k) {
                    index(&self.patch.0, k).is_some()
                } else {
                    index(&self.patch.0, k).map(|i| self.patch.0[i].1.as_ref())
                        != Some(v.as_ref())
                }
            });
            if !changes {
                return;
            }
        }
        let entries = Arc::make_mut(&mut self.patch.0);
        for (k, v) in patch.0.iter() {
            // One index scan per entry, reused for the mutation:
            // `remove`/`put` rescanned for the same key, and `put`
            // also cloned the key only to drop it when replacing an
            // existing entry's value in place.
            if v.as_ref() == self.prototype.get(k) {
                if let Some(i) = index(entries, k) {
                    entries.remove(i);
                }
            } else if let Some(i) = index(entries, k) {
                // Already patched to this value: replacing it would
                // clone the value for no change.
                if entries[i].1.as_ref() != v.as_ref() {
                    entries[i].1 = v.clone();
                }
            } else {
                entries.push((k.clone(), v.clone()));
            }
        }
    }
}
impl<K, V> ComponentMap<K, V> {
    /// Restore preserves redundant values and removals, unlike apply_patch.
    pub fn restore_patch(&mut self, patch: &Patch<K, V>) {
        self.patch = patch.clone();
    }
    pub(crate) fn clear_patch(&mut self) {
        self.patch = Patch(Arc::new(Vec::new()));
    }
    pub fn as_patch(&self) -> Patch<K, V> {
        self.patch.clone()
    }
}
impl<K: Eq, V> ComponentMap<K, V> {
    pub fn len(&self) -> usize {
        // Prototype size adjusted by the patch: a set of a non-prototype key
        // adds one, a removal of a prototype key subtracts one; every other
        // patch entry replaces in place. Matches counting `entries()`.
        let mut len = self.prototype.0.len();
        for (k, v) in self.patch.0.iter() {
            match (v.is_some(), self.prototype.has(k)) {
                (true, false) => len += 1,
                (false, true) => len -= 1,
                _ => {}
            }
        }
        len
    }
    pub fn is_empty(&self) -> bool {
        // Any patched-in value is a present component, redundant or
        // not, so that case needs no key comparisons at all; going
        // through `len` scanned the prototype once per patch entry
        // just to learn the count was nonzero. Only an all-removals
        // (or empty) patch can be empty, and then only when every
        // prototype key is removed -- stopping at the first survivor.
        if self.patch.0.iter().any(|(_, v)| v.is_some()) {
            return false;
        }
        self.prototype
            .0
            .iter()
            .all(|(k, _)| self.has_non_default(k))
    }
    /// Patched values precede untouched prototype values; removed keys vanish.
    pub fn entries(&self) -> impl Iterator<Item = (&K, &V)> {
        self.patch
            .0
            .iter()
            .filter_map(|(k, v)| v.as_ref().map(|v| (k, v)))
            .chain(
                self.prototype
                    .0
                    .iter()
                    .filter(|(k, _)| !self.has_non_default(k))
                    .map(|(k, v)| (k, v)),
            )
    }
}
impl<K: Clone + Eq, V> ComponentMap<K, V> {
    /// Key-set order instead starts with prototype keys, then applies the patch.
    pub fn keys(&self) -> Vec<K> {
        let mut keys: Vec<_> = self.prototype.0.iter().map(|(k, _)| k.clone()).collect();
        for (k, v) in self.patch.0.iter() {
            let i = keys.iter().position(|key| key == k);
            if v.is_some() {
                if i.is_none() {
                    keys.push(k.clone());
                }
            } else if let Some(i) = i {
                keys.remove(i);
            }
        }
        keys
    }
}
impl<K: Eq, V: PartialEq> PartialEq for Prototype<K, V> {
    fn eq(&self, other: &Self) -> bool {
        // A shared Arc (a clone, the same item's prototype carried by
        // two stacks, an `as_patch` snapshot) holds identical entries,
        // so equality is decided without comparing any key or value;
        // only distinct allocations need the entry scan.
        Arc::ptr_eq(&self.0, &other.0) || map_equal(&self.0, &other.0)
    }
}
impl<K: Eq, V: Eq> Eq for Prototype<K, V> {}
impl<K: Eq, V: PartialEq> PartialEq for Patch<K, V> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || map_equal(&self.0, &other.0)
    }
}
impl<K: Eq, V: Eq> Eq for Patch<K, V> {}
impl<K: Eq, V: PartialEq> PartialEq for ComponentMap<K, V> {
    fn eq(&self, other: &Self) -> bool {
        // Vanilla `PatchedDataComponentMap.equals`: prototype and patch, so
        // a stack whose patch was elided back to the prototype equals a
        // pristine stack of the same item.
        self.prototype == other.prototype && self.patch == other.patch
    }
}
impl<K: Eq, V: Eq> Eq for ComponentMap<K, V> {}
/// Vanilla cross-implementation equality: both map shapes implement
/// `DataComponentMap`, and a `PatchedDataComponentMap` whose patch is
/// empty equals the `SimpleDataComponentMap` prototype itself (and
/// vice versa), so a pristine stack compares equal to its item's
/// default components. Any patch entry at all breaks it -- including
/// a redundant prototype-equal set or orphan removal restored
/// verbatim, exactly as such a stack does not equal a pristine one.
/// Without this, the two Rust types could not be compared at all and
/// a caller interning stacks against item defaults had to special-
/// case the pristine shape by hand.
impl<K: Eq, V: PartialEq> PartialEq<Prototype<K, V>> for ComponentMap<K, V> {
    fn eq(&self, other: &Prototype<K, V>) -> bool {
        self.patch.is_empty() && self.prototype == *other
    }
}
impl<K: Eq, V: PartialEq> PartialEq<ComponentMap<K, V>> for Prototype<K, V> {
    fn eq(&self, other: &ComponentMap<K, V>) -> bool {
        other == self
    }
}
/// Order-insensitive entry hash, matching the order-insensitive equality
/// above (Java map `hashCode` is likewise a sum over entries).
fn entries_hash<K: Hash, V: Hash>(entries: &[(K, V)]) -> u64 {
    entries.iter().fold(0u64, |acc, (k, v)| {
        let mut hasher = DefaultHasher::new();
        k.hash(&mut hasher);
        v.hash(&mut hasher);
        acc.wrapping_add(hasher.finish())
    })
}
impl<K: Hash, V: Hash> Hash for Prototype<K, V> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        entries_hash(&self.0).hash(state);
    }
}
impl<K: Hash, V: Hash> Hash for Patch<K, V> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        entries_hash(&self.0).hash(state);
    }
}
impl<K: Hash, V: Hash> Hash for ComponentMap<K, V> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        // Vanilla `PatchedDataComponentMap.hashCode`: an empty patch
        // hashes as the prototype alone, matching the cross-type
        // equality above (a pristine map equals its prototype, so
        // the two must hash alike or a hash lookup keyed by item
        // defaults misses the pristine stack); only a real patch is
        // folded in. The emptiness check reads the field directly:
        // `Patch::is_empty` lives in the `K: Eq` impl block, and
        // `Hash` does not imply `Eq`, so calling it here did not
        // compile at all.
        self.prototype.hash(state);
        if !self.patch.0.is_empty() {
            self.patch.hash(state);
        }
    }
}
impl<K, V> Default for Prototype<K, V> {
    fn default() -> Self {
        Self(Arc::new(Vec::new()))
    }
}
impl<K, V> Default for Patch<K, V> {
    fn default() -> Self {
        Self(Arc::new(Vec::new()))
    }
}
impl<K: Eq, V> FromIterator<(K, V)> for Prototype<K, V> {
    fn from_iter<T: IntoIterator<Item = (K, V)>>(iter: T) -> Self {
        Self::new(iter)
    }
}
impl<K: Eq, V> FromIterator<(K, Option<V>)> for Patch<K, V> {
    fn from_iter<T: IntoIterator<Item = (K, Option<V>)>>(iter: T) -> Self {
        Self::new(iter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::hash_map::DefaultHasher;

    fn proto() -> Prototype<&'static str, i32> {
        Prototype::new([("damage", 0), ("max_damage", 100), ("rarity", 1)])
    }
    fn hash_of<T: Hash>(value: &T) -> u64 {
        let mut hasher = DefaultHasher::new();
        value.hash(&mut hasher);
        hasher.finish()
    }

    #[test]
    fn prototype_fallback_and_removal_beats_prototype() {
        let mut map = ComponentMap::new(proto());
        assert_eq!(map.get(&"damage"), Some(&0));
        assert!(map.has(&"rarity") && !map.has(&"custom_name"));
        assert_eq!(map.remove("rarity"), Some(1));
        assert_eq!(map.get(&"rarity"), None);
        assert!(!map.has(&"rarity"));
        assert_eq!(map.get_or_default(&"rarity", &9), &9);
        assert!(map.has_non_default(&"rarity"));
        assert_eq!(map.len(), 2);
    }

    #[test]
    fn set_elides_prototype_equal_and_returns_previous() {
        let mut map = ComponentMap::new(proto());
        assert_eq!(map.set("damage", Some(5)), Ok(Some(0)));
        assert_eq!(map.set("damage", Some(0)), Ok(Some(5)));
        assert!(map.is_patch_empty(), "prototype-equal set leaves no patch");
        assert_eq!(map, ComponentMap::new(proto()));
        // Removing then setting reports the prototype value vanilla-style.
        assert_eq!(map.remove("damage"), Some(0));
        assert_eq!(map.set("damage", Some(7)), Ok(Some(0)));
        assert_eq!(map.get(&"damage"), Some(&7));
        // A non-prototype key: set, then remove drops the patch entry.
        assert_eq!(map.set("custom_name", Some(3)), Ok(None));
        assert_eq!(map.remove("custom_name"), Some(3));
        assert!(!map.has_non_default(&"custom_name"));
    }

    #[test]
    fn remove_is_set_none_including_orphan_removal_throw() {
        let mut map = ComponentMap::new(proto());
        // Second remove of a prototype key reports the prototype again,
        // the same vanilla quirk as set-after-removal.
        assert_eq!(map.remove("rarity"), Some(1));
        assert_eq!(map.remove("rarity"), Some(1));
        assert_eq!(map.get(&"rarity"), None);
        // An unsanitized orphan removal (restore_patch only) must throw
        // like set(key, None), not silently clear and return None; the
        // marker is cleared before the throw, exactly as in set.
        map.restore_patch(&Patch::new([("custom_name", None)]));
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            map.remove("custom_name")
        }));
        let payload = result.expect_err("orphan removal must throw");
        assert_eq!(
            payload.downcast_ref::<String>().map(String::as_str),
            Some("removed component has no prototype value")
        );
        assert!(!map.has_non_default(&"custom_name"));
        assert!(map.is_patch_empty());
    }

    #[test]
    fn apply_and_from_patch_sanitize_against_prototype() {
        let patch = Patch::new([
            ("damage", Some(0)), // equal to prototype: elided
            ("custom_name", None), // removal without prototype: elided
            ("rarity", None), // real removal: kept
            ("max_damage", Some(50)), // real change: kept
        ]);
        let map = ComponentMap::from_patch(proto(), &patch);
        let kept = map.as_patch();
        let (added, removed) = kept.split();
        assert_eq!(added, vec![(&"max_damage", &50)]);
        assert_eq!(removed, vec![&"rarity"]);
        assert_eq!(map.get(&"damage"), Some(&0));
        assert_eq!(map.len(), 2);
        // Transmute shape: same patch over a different prototype re-elides.
        let other = Prototype::new([("max_damage", 50), ("rarity", 2)]);
        let moved = ComponentMap::from_patch(other, &map.as_patch());
        assert_eq!(moved.get(&"max_damage"), Some(&50));
        assert!(!moved.has_non_default(&"max_damage"));
        assert_eq!(moved.get(&"rarity"), None);
    }

    #[test]
    fn from_map_copies_verbatim_over_equal_prototype_only() {
        // A redundant patch (prototype-equal set plus orphan removal),
        // reachable via restore_patch: vanilla fromMap over an equal
        // prototype copies it verbatim, so the copy keeps not equalling
        // a pristine stack; from_patch alone elided both entries.
        let mut source = ComponentMap::new(proto());
        source.restore_patch(&Patch::new([("damage", Some(0)), ("custom_name", None)]));
        let reordered = Prototype::new([("rarity", 1), ("damage", 0), ("max_damage", 100)]);
        let mut copied = ComponentMap::from_map(reordered, &source);
        assert_eq!(copied, source);
        assert_eq!(copied.as_patch(), source.as_patch());
        assert_ne!(copied, ComponentMap::new(proto()));
        // The verbatim copy keeps the target prototype (and its order),
        // not the source's: keys follow the reordered target, and
        // entries list the patched value before its untouched rest.
        assert_eq!(copied.keys(), vec!["rarity", "damage", "max_damage"]);
        let copied_entries: Vec<_> = copied.entries().map(|(k, v)| (*k, *v)).collect();
        assert_eq!(
            copied_entries,
            vec![("damage", 0), ("rarity", 1), ("max_damage", 100)]
        );
        // The verbatim copy still copy-on-writes away from the source.
        copied.set("damage", Some(5)).unwrap();
        assert_eq!(source.get(&"damage"), Some(&0));
        assert_eq!(copied.get(&"damage"), Some(&5));
        // Over a different prototype the same patch is re-applied and
        // re-elided: damage now differs from the new default and is
        // kept, the orphan removal still has no prototype and drops.
        let other = Prototype::new([("damage", 7), ("rarity", 1)]);
        let moved = ComponentMap::from_map(other, &source);
        assert_eq!(moved.as_patch().entries(), [("damage", Some(0))].as_slice());
        assert_eq!(moved.get(&"damage"), Some(&0));
        assert!(!moved.has_non_default(&"custom_name"));
    }

    #[test]
    fn copy_on_write_isolates_clones_and_snapshots() {
        let mut map = ComponentMap::new(proto());
        map.set("damage", Some(5)).unwrap();
        let snapshot = map.as_patch();
        let mut clone = map.clone();
        clone.set("damage", Some(9)).unwrap();
        map.set("damage", Some(1)).unwrap();
        assert_eq!(snapshot.get(&"damage"), Some(Some(&5)));
        assert_eq!(clone.get(&"damage"), Some(&9));
        assert_eq!(map.get(&"damage"), Some(&1));
        assert_eq!(snapshot.get(&"rarity"), None);
    }

    #[test]
    fn restore_patch_preserves_unsanitized_entries_until_mutation() {
        // Rollback path (item_template / component_durability): restore
        // must keep even prototype-equal sets and removals with no
        // prototype, unlike apply_patch/from_patch which elide them.
        let mut map = ComponentMap::new(proto());
        map.set("damage", Some(5)).unwrap();
        let unsanitized = Patch::new([("damage", Some(0)), ("custom_name", None)]);
        map.restore_patch(&unsanitized);
        assert_eq!(map.as_patch(), unsanitized);
        assert!(!map.is_patch_empty());
        assert!(map.has_non_default(&"damage") && map.has_non_default(&"custom_name"));
        assert_eq!(map.get(&"damage"), Some(&0));
        assert_eq!(map.get(&"custom_name"), None);
        // len/entries/keys stay consistent despite the redundant entries:
        // the equal set replaces in place, the orphan removal adds nothing.
        assert_eq!(map.len(), 3);
        let entries: Vec<_> = map.entries().map(|(k, v)| (*k, *v)).collect();
        assert_eq!(
            entries,
            vec![("damage", 0), ("max_damage", 100), ("rarity", 1)]
        );
        assert_eq!(map.keys(), vec!["damage", "max_damage", "rarity"]);
        // Mutating the orphan removal elides it but reports the missing
        // prototype, exactly like vanilla set over a removal marker.
        assert_eq!(map.set("custom_name", None), Err(MissingPrototype));
        assert!(!map.has_non_default(&"custom_name"));
        // Clearing returns to the pristine prototype.
        map.clear_patch();
        assert!(map.is_patch_empty());
        assert_eq!(map, ComponentMap::new(proto()));
        // Patch/Prototype surface used by Bedrock encoding callers.
        assert_eq!(unsanitized.len(), 2);
        assert!(!unsanitized.is_empty() && Patch::<&str, i32>::default().is_empty());
        assert_eq!(unsanitized.get(&"damage"), Some(Some(&0)));
        assert_eq!(unsanitized.get(&"custom_name"), Some(None));
        assert_eq!(unsanitized.get(&"rarity"), None);
        assert_eq!(proto().len(), 3);
        assert!(!proto().is_empty() && Prototype::<&str, i32>::default().is_empty());
        assert_eq!(
            proto().keys().copied().collect::<Vec<_>>(),
            vec!["damage", "max_damage", "rarity"]
        );
    }

    #[test]
    fn sharing_and_reads_do_not_require_clone_or_partial_eq_values() {
        // Neither Clone nor PartialEq: derived Clone / blanket impl bounds
        // used to reject this even though storage is Arc-shared and the
        // reads below never clone or compare a value.
        #[derive(Debug)]
        struct Opaque(i32);
        let prototype = Prototype::new([("damage", Opaque(5))]);
        let patch = Patch::new([("damage", Some(Opaque(7))), ("rarity", None)]);
        let mut map = ComponentMap::new(prototype.clone());
        map.restore_patch(&patch.clone());
        let cloned = map.clone();
        assert_eq!(cloned.get(&"damage").map(|v| v.0), Some(7));
        assert!(cloned.has(&"damage") && !cloned.has(&"rarity"));
        assert_eq!(cloned.len(), 1);
        assert_eq!(cloned.keys(), vec!["damage"]);
        assert_eq!(cloned.as_patch().split().1, vec![&"rarity"]);
        assert_eq!(prototype.get(&"damage").map(|v| v.0), Some(5));
    }

    #[test]
    fn iteration_orders_and_order_insensitive_equality() {
        let mut map = ComponentMap::new(proto());
        map.set("custom_name", Some(3)).unwrap();
        map.remove("rarity");
        // Entries: patched values first, then untouched prototype values.
        let entries: Vec<_> = map.entries().map(|(k, v)| (*k, *v)).collect();
        assert_eq!(
            entries,
            vec![("custom_name", 3), ("damage", 0), ("max_damage", 100)]
        );
        // Keys: prototype order with patch applied.
        assert_eq!(map.keys(), vec!["damage", "max_damage", "custom_name"]);
        assert_eq!(map.len(), entries.len());
        let reordered = Prototype::new([("rarity", 1), ("damage", 0), ("max_damage", 100)]);
        assert_eq!(proto(), reordered);
        assert_eq!(hash_of(&proto()), hash_of(&reordered));
        assert_eq!(
            Patch::new([("a", Some(1)), ("b", None)]),
            Patch::new([("b", None), ("a", Some(1))])
        );
    }

    #[test]
    fn pristine_map_equals_and_hashes_as_its_prototype() {
        // Vanilla: a patched map with an empty patch equals the
        // simple prototype map itself, in both directions, and
        // hashes as the prototype alone. Regression: the two Rust
        // types had no cross-type equality at all and the pristine
        // map hashed prototype-then-empty-patch, so it never hashed
        // like the prototype it equals.
        let mut map = ComponentMap::new(proto());
        assert_eq!(map, proto());
        assert_eq!(proto(), map);
        assert_eq!(hash_of(&map), hash_of(&proto()));
        // Prototype order does not matter, as with same-type equality.
        let reordered = Prototype::new([("rarity", 1), ("damage", 0), ("max_damage", 100)]);
        assert_eq!(map, reordered);
        assert_eq!(hash_of(&map), hash_of(&reordered));
        // A different prototype is not equal, pristine or not.
        assert_ne!(map, Prototype::new([("damage", 0)]));
        // Any patch entry breaks it: a real change, a removal, and
        // even a redundant prototype-equal set restored verbatim
        // (which reads exactly like the prototype but is not it).
        map.set("damage", Some(5)).unwrap();
        assert_ne!(map, proto());
        assert_ne!(proto(), map);
        // Setting back to the prototype value elides the entry, so
        // the map is pristine and prototype-equal again.
        map.set("damage", Some(0)).unwrap();
        assert_eq!(map, proto());
        assert_eq!(hash_of(&map), hash_of(&proto()));
        map.remove("rarity");
        assert_ne!(map, proto());
        map.restore_patch(&Patch::new([("damage", Some(0))]));
        assert_ne!(map, proto());
        assert_ne!(proto(), map);
    }

    #[test]
    fn set_over_patched_value_does_not_clone_prototype_value() {
        // Regression: set cloned the prototype value unconditionally, even
        // when the previous patched value was the return value and the
        // prototype clone was dropped unused.
        use std::{cell::Cell, rc::Rc};
        #[derive(Debug, PartialEq)]
        struct Counted {
            clones: Rc<Cell<usize>>,
            value: i32,
        }
        impl Clone for Counted {
            fn clone(&self) -> Self {
                self.clones.set(self.clones.get() + 1);
                Self {
                    clones: Rc::clone(&self.clones),
                    value: self.value,
                }
            }
        }
        let clones = Rc::new(Cell::new(0));
        let counted = |value| Counted {
            clones: Rc::clone(&clones),
            value,
        };
        let mut map = ComponentMap::new(Prototype::new([("damage", counted(0))]));
        // First set has no patch entry, so the prototype value is the
        // return value and exactly one clone is required.
        assert_eq!(map.set("damage", Some(counted(5))).unwrap().unwrap().value, 0);
        assert_eq!(clones.get(), 1);
        // Second set returns the previous patched value; the prototype
        // value must not be cloned at all.
        assert_eq!(map.set("damage", Some(counted(9))).unwrap().unwrap().value, 5);
        assert_eq!(clones.get(), 1, "prototype value cloned but unused");
        assert_eq!(map.get(&"damage").unwrap().value, 9);
    }

    #[test]
    fn noop_set_and_apply_patch_do_not_copy_on_write() {
        // Regression: set/apply_patch called Arc::make_mut before
        // checking whether anything would change, so a no-op on a map
        // whose patch is shared with a clone deep-cloned every patched
        // value. Only the returned previous value may be cloned.
        use std::{cell::Cell, rc::Rc};
        #[derive(Debug, PartialEq)]
        struct Counted {
            clones: Rc<Cell<usize>>,
            value: i32,
        }
        impl Clone for Counted {
            fn clone(&self) -> Self {
                self.clones.set(self.clones.get() + 1);
                Self {
                    clones: Rc::clone(&self.clones),
                    value: self.value,
                }
            }
        }
        let clones = Rc::new(Cell::new(0));
        let counted = |value| Counted {
            clones: Rc::clone(&clones),
            value,
        };
        let mut map = ComponentMap::new(Prototype::new([
            ("damage", counted(0)),
            ("rarity", counted(1)),
        ]));
        map.set("damage", Some(counted(5))).unwrap();
        map.set("custom_name", Some(counted(3))).unwrap();
        let mut clone = map.clone();
        let before = clones.get();
        // Re-setting the already-patched value: one clone for the
        // returned previous value, none for the shared patch entries.
        assert_eq!(
            clone.set("damage", Some(counted(5))).unwrap().unwrap().value,
            5
        );
        assert_eq!(clones.get(), before + 1, "no-op set copied the patch");
        // Setting an untouched key to its prototype value: one clone
        // for the returned prototype value, and no patch entry appears.
        assert_eq!(
            clone.set("rarity", Some(counted(1))).unwrap().unwrap().value,
            1
        );
        assert_eq!(clones.get(), before + 2, "prototype-equal set copied");
        assert!(!clone.has_non_default(&"rarity"));
        // Empty and already-applied patches clone nothing at all.
        clone.apply_patch(&Patch::default());
        let own = clone.as_patch();
        clone.apply_patch(&own);
        assert_eq!(clones.get(), before + 2, "no-op apply_patch copied");
        // A real change still copy-on-writes and isolates the original.
        clone.set("damage", Some(counted(9))).unwrap();
        assert_eq!(clone.get(&"damage").unwrap().value, 9);
        assert_eq!(map.get(&"damage").unwrap().value, 5);
    }

    #[test]
    fn set_and_apply_patch_do_not_rescan_patch_for_existing_entry() {
        // Regression: set found the existing patch index, then
        // remove/put scanned the patch again for the same key;
        // apply_patch scanned it three times per entry (change
        // pre-scan, already-applied check, put) and cloned the key
        // only to drop it on an in-place replace, even when the
        // patch was uniquely owned and make_mut could not clone.
        // The target is the last of 8 patch entries and the sole
        // prototype key differs, so one scan of each costs 8 + 1
        // key comparisons; anything above that is a rescan.
        use std::{cell::Cell, rc::Rc};
        #[derive(Debug)]
        struct CountedKey {
            id: i32,
            comparisons: Rc<Cell<usize>>,
            clones: Rc<Cell<usize>>,
        }
        impl Clone for CountedKey {
            fn clone(&self) -> Self {
                self.clones.set(self.clones.get() + 1);
                Self {
                    id: self.id,
                    comparisons: Rc::clone(&self.comparisons),
                    clones: Rc::clone(&self.clones),
                }
            }
        }
        impl PartialEq for CountedKey {
            fn eq(&self, other: &Self) -> bool {
                self.comparisons.set(self.comparisons.get() + 1);
                self.id == other.id
            }
        }
        impl Eq for CountedKey {}
        let comparisons = Rc::new(Cell::new(0));
        let clones = Rc::new(Cell::new(0));
        let key = |id| CountedKey {
            id,
            comparisons: Rc::clone(&comparisons),
            clones: Rc::clone(&clones),
        };
        let mut map = ComponentMap::new(Prototype::new([(key(100), 0)]));
        let patch = Patch::new((0..8).map(|i| (key(i), Some(i))).collect::<Vec<_>>());
        map.restore_patch(&patch);
        // Uniquely owned patch: no clone/snapshot shares it.
        drop(patch);
        comparisons.set(0);
        clones.set(0);
        assert_eq!(map.set(key(7), Some(70)), Ok(Some(7)));
        assert!(
            comparisons.get() <= 9,
            "set rescanned the patch: {} key comparisons",
            comparisons.get()
        );
        assert_eq!(clones.get(), 0, "set cloned a key");
        assert_eq!(map.get(&key(7)), Some(&70));
        let applied = Patch::new([(key(7), Some(71))]);
        comparisons.set(0);
        clones.set(0);
        map.apply_patch(&applied);
        assert!(
            comparisons.get() <= 9,
            "apply_patch rescanned the patch: {} key comparisons",
            comparisons.get()
        );
        assert_eq!(clones.get(), 0, "apply_patch cloned a replaced key");
        assert_eq!(map.get(&key(7)), Some(&71));
        assert_eq!(map.get(&key(0)), Some(&0));
        assert_eq!(map.len(), 9);
        // Eliding an existing entry through apply_patch still removes
        // it, and a shared patch still copy-on-writes on a real
        // change while a no-op leaves both maps untouched.
        map.set(key(100), Some(5)).unwrap();
        map.apply_patch(&Patch::new([(key(100), Some(0))]));
        assert!(!map.has_non_default(&key(100)));
        assert_eq!(map.get(&key(100)), Some(&0));
        let mut shared_clone = map.clone();
        shared_clone.apply_patch(&Patch::new([(key(7), Some(72))]));
        assert_eq!(shared_clone.get(&key(7)), Some(&72));
        assert_eq!(map.get(&key(7)), Some(&71));
        let mut noop_clone = map.clone();
        noop_clone.apply_patch(&Patch::new([(key(7), Some(71))]));
        assert_eq!(noop_clone.get(&key(7)), Some(&71));
        assert_eq!(map.get(&key(7)), Some(&71));
    }

    #[test]
    fn from_patch_filters_unsanitized_without_rescanning() {
        // Regression: an unsanitized patch was rebuilt through
        // apply_patch on an empty map, rescanning the prototype for
        // every entry and the growing patch per entry (quadratic
        // key comparisons for keys already unique by construction).
        // One prototype scan per entry must suffice, only kept keys
        // may be cloned, and the sanitized path must still share
        // the patch Arc without cloning anything.
        use std::{cell::Cell, rc::Rc};
        #[derive(Debug)]
        struct CountedKey {
            id: i32,
            comparisons: Rc<Cell<usize>>,
            clones: Rc<Cell<usize>>,
        }
        impl Clone for CountedKey {
            fn clone(&self) -> Self {
                self.clones.set(self.clones.get() + 1);
                Self {
                    id: self.id,
                    comparisons: Rc::clone(&self.comparisons),
                    clones: Rc::clone(&self.clones),
                }
            }
        }
        impl PartialEq for CountedKey {
            fn eq(&self, other: &Self) -> bool {
                self.comparisons.set(self.comparisons.get() + 1);
                self.id == other.id
            }
        }
        impl Eq for CountedKey {}
        let comparisons = Rc::new(Cell::new(0));
        let clones = Rc::new(Cell::new(0));
        let key = |id| CountedKey {
            id,
            comparisons: Rc::clone(&comparisons),
            clones: Rc::clone(&clones),
        };
        // The sole prototype key differs from every kept patch key,
        // so one prototype scan per patch entry costs exactly one
        // comparison each: 8 kept sets plus a prototype-equal set
        // elided last.
        let prototype = Prototype::new([(key(100), 0)]);
        let mut entries: Vec<_> = (0..8).map(|i| (key(i), Some(i))).collect();
        entries.push((key(100), Some(0)));
        let patch = Patch::new(entries);
        comparisons.set(0);
        clones.set(0);
        let map = ComponentMap::from_patch(prototype.clone(), &patch);
        assert!(
            comparisons.get() <= 9,
            "from_patch rescanned: {} key comparisons",
            comparisons.get()
        );
        assert_eq!(clones.get(), 8, "only kept keys may be cloned");
        let kept: Vec<_> = map
            .as_patch()
            .entries()
            .iter()
            .map(|(k, v)| (k.id, *v))
            .collect();
        assert_eq!(kept, (0..8).map(|i| (i, Some(i))).collect::<Vec<_>>());
        assert_eq!(map.get(&key(100)), Some(&0));
        assert!(!map.has_non_default(&key(100)));
        // A sanitized patch still shares the Arc: no key cloned and
        // one prototype comparison per entry.
        let sanitized = Patch::new([(key(1), Some(10)), (key(100), None)]);
        comparisons.set(0);
        clones.set(0);
        let shared = ComponentMap::from_patch(prototype, &sanitized);
        assert_eq!(clones.get(), 0, "sanitized from_patch cloned a key");
        assert!(
            comparisons.get() <= 2,
            "sanitized from_patch rescanned: {} key comparisons",
            comparisons.get()
        );
        assert_eq!(shared.get(&key(1)), Some(&10));
        assert_eq!(shared.get(&key(100)), None);
        // A patch whose entries all elide yields the pristine map.
        let pristine = ComponentMap::from_patch(
            proto(),
            &Patch::new([("damage", Some(0)), ("custom_name", None)]),
        );
        assert!(pristine.is_patch_empty());
        assert_eq!(pristine, ComponentMap::new(proto()));
    }

    #[test]
    fn same_order_equality_and_is_empty_do_not_rescan() {
        // Regression: map equality rescanned the other side for
        // every entry even when both sides were in the same key
        // order (clones, same-item prototypes), and `is_empty` went
        // through `len`, scanning the prototype once per patch entry
        // even when a patched-in value already proved non-emptiness.
        use std::{cell::Cell, rc::Rc};
        #[derive(Clone, Debug)]
        struct CountedKey {
            id: i32,
            comparisons: Rc<Cell<usize>>,
        }
        impl PartialEq for CountedKey {
            fn eq(&self, other: &Self) -> bool {
                self.comparisons.set(self.comparisons.get() + 1);
                self.id == other.id
            }
        }
        impl Eq for CountedKey {}
        let comparisons = Rc::new(Cell::new(0));
        let key = |id| CountedKey {
            id,
            comparisons: Rc::clone(&comparisons),
        };
        let a = Prototype::new((0..8).map(|i| (key(i), i)).collect::<Vec<_>>());
        let b = Prototype::new((0..8).map(|i| (key(i), i)).collect::<Vec<_>>());
        let changed = Prototype::new(
            (0..8)
                .map(|i| (key(i), if i == 7 { 70 } else { i }))
                .collect::<Vec<_>>(),
        );
        let reordered = Prototype::new((0..8).rev().map(|i| (key(i), i)).collect::<Vec<_>>());
        comparisons.set(0);
        let equal = a == b;
        assert!(equal);
        assert!(
            comparisons.get() <= 8,
            "same-order equality rescanned: {} key comparisons",
            comparisons.get()
        );
        comparisons.set(0);
        let unequal = a == changed;
        assert!(!unequal);
        assert!(
            comparisons.get() <= 8,
            "same-order inequality rescanned: {} key comparisons",
            comparisons.get()
        );
        // Order-insensitive equality still holds through the fallback.
        assert!(a == reordered);
        let patch_a = Patch::new((0..8).map(|i| (key(i), Some(i))).collect::<Vec<_>>());
        let patch_b = Patch::new((0..8).map(|i| (key(i), Some(i))).collect::<Vec<_>>());
        comparisons.set(0);
        let patches_equal = patch_a == patch_b;
        assert!(patches_equal);
        assert!(
            comparisons.get() <= 8,
            "same-order patch equality rescanned: {} key comparisons",
            comparisons.get()
        );
        // A patched-in value proves non-emptiness with no key scan.
        let mut map = ComponentMap::new(Prototype::new([(key(100), 0)]));
        map.restore_patch(&patch_a);
        comparisons.set(0);
        assert!(!map.is_empty());
        assert_eq!(comparisons.get(), 0, "is_empty scanned keys");
        // All-removals emptiness semantics are unchanged.
        let mut emptied = ComponentMap::new(proto());
        assert!(!emptied.is_empty());
        emptied.remove("damage");
        assert!(!emptied.is_empty());
        emptied.remove("max_damage");
        emptied.remove("rarity");
        assert!(emptied.is_empty() && emptied.len() == 0);
        let mut orphan = ComponentMap::<&str, i32>::new(Prototype::default());
        assert!(orphan.is_empty());
        orphan.restore_patch(&Patch::new([("custom_name", None)]));
        assert!(orphan.is_empty());
        orphan.restore_patch(&Patch::new([("custom_name", Some(1))]));
        assert!(!orphan.is_empty());
    }

    #[test]
    fn shared_arc_equality_compares_no_keys() {
        // Regression: equality scanned every entry even when both
        // sides shared one Arc (a clone, two stacks carrying the
        // same item prototype, an `as_patch` snapshot), comparing
        // keys and values that are identical by construction.
        use std::{cell::Cell, rc::Rc};
        #[derive(Clone, Debug)]
        struct CountedKey {
            id: i32,
            comparisons: Rc<Cell<usize>>,
        }
        impl PartialEq for CountedKey {
            fn eq(&self, other: &Self) -> bool {
                self.comparisons.set(self.comparisons.get() + 1);
                self.id == other.id
            }
        }
        impl Eq for CountedKey {}
        let comparisons = Rc::new(Cell::new(0));
        let key = |id| CountedKey {
            id,
            comparisons: Rc::clone(&comparisons),
        };
        let prototype = Prototype::new((0..8).map(|i| (key(i), i)).collect::<Vec<_>>());
        let patch = Patch::new((0..8).map(|i| (key(i), Some(i * 10))).collect::<Vec<_>>());
        let mut map = ComponentMap::new(prototype.clone());
        map.restore_patch(&patch);
        comparisons.set(0);
        assert_eq!(prototype, prototype.clone());
        assert_eq!(patch, patch.clone());
        assert_eq!(map, map.clone());
        assert_eq!(map, ComponentMap::from_map(prototype.clone(), &map));
        assert_eq!(comparisons.get(), 0, "shared-Arc equality compared keys");
        // Distinct allocations still decide by entry comparison,
        // order-insensitively, and still find real differences.
        let reordered = Prototype::new((0..8).rev().map(|i| (key(i), i)).collect::<Vec<_>>());
        assert_eq!(prototype, reordered);
        assert!(comparisons.get() > 0, "distinct equality must scan");
        let changed = Prototype::new(
            (0..8)
                .map(|i| (key(i), if i == 7 { 70 } else { i }))
                .collect::<Vec<_>>(),
        );
        assert_ne!(prototype, changed);
        assert_ne!(patch, Patch::new([(key(0), Some(1))]));
    }

    #[test]
    fn hash_does_not_require_eq_keys() {
        // Regression: ComponentMap's Hash impl called
        // `patch.is_empty()`, which lives in the `K: Eq` impl block,
        // while Hash only bounds `K: Hash` -- the file did not
        // compile. A Hash-but-not-Eq key must still hash, and a
        // pristine map still hashes as its prototype alone.
        #[derive(Debug, Hash)]
        struct HashOnlyKey(i32);
        let map = ComponentMap::<HashOnlyKey, i32>::new(Prototype::default());
        assert_eq!(
            hash_of(&map),
            hash_of(&Prototype::<HashOnlyKey, i32>::default())
        );
        assert_eq!(hash_of(&Patch::<HashOnlyKey, i32>::default()), hash_of(&0u64));
    }
}
