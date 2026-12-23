//! Registry keys. Upstream these are load-owned slots resolved against
//! the game's registries (`content/registry_keys.rs`); without a mod host
//! there is no load, so the shim interns ids in process-local tables.
//! That keeps conversions total and round-tripping (`item_key` then
//! `item_key_id` is the identity), while registry membership is still
//! refused where vendored code checks it (e.g. against `Items`).

use std::collections::HashMap;
use std::sync::RwLock;

pub use horizon_core::identifier::Identifier;
pub use horizon_core::nbt::Tag;
pub use horizon_core::position::BlockPos;

/// The slot for the next interned id in a table holding `len` ids.
/// Checked, not `len as u32`: past `u32::MAX` distinct ids the cast
/// wraps, so a new id would collide with slot 0 (equal, same hash)
/// and `id()` would answer the first id's name, breaking the
/// round-trip identity the module doc promises. Refusing loudly
/// before the table is mutated keeps every issued key truthful.
fn next_slot(len: u64) -> u32 {
    u32::try_from(len).expect("registry key table exhausted u32 slots")
}

macro_rules! key_type {
    ($name:ident, $table:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub(crate) u32);

        static $table: RwLock<Option<(Vec<&'static str>, HashMap<&'static str, u32>)>> =
            RwLock::new(None);

        impl $name {
            #[allow(dead_code)]
            pub(crate) fn intern(id: &str) -> Self {
                // Fast path under a shared read lock: re-interning an
                // already-known id (the steady state once a mod has
                // registered) must not take the exclusive write lock
                // and stall concurrent `id()` readers. A miss drops
                // the read lock and re-checks under the write lock,
                // so racing first-time interns still issue one slot.
                {
                    let guard = $table.read().unwrap_or_else(|e| e.into_inner());
                    if let Some((_, slots)) = guard.as_ref() {
                        if let Some(&slot) = slots.get(id) {
                            return Self(slot);
                        }
                    }
                }
                let mut guard = $table.write().unwrap_or_else(|e| e.into_inner());
                let (names, slots) = guard.get_or_insert_with(Default::default);
                if let Some(&slot) = slots.get(id) {
                    return Self(slot);
                }
                let slot = next_slot(names.len() as u64);
                let leaked: &'static str = Box::leak(id.to_owned().into_boxed_str());
                names.push(leaked);
                slots.insert(leaked, slot);
                Self(slot)
            }
            pub fn id(self) -> Option<&'static str> {
                let guard = $table.read().unwrap_or_else(|e| e.into_inner());
                guard
                    .as_ref()
                    .and_then(|(names, _)| names.get(self.0 as usize).copied())
            }
            /// The interned slot number.
            pub fn slot(self) -> u32 {
                self.0
            }
        }
    };
}

key_type!(ItemKey, ITEMS, "An item requested through registration; its slot survives reload upstream, and is interned here.");
key_type!(BlockKey, BLOCKS, "A block requested through registration.");
key_type!(TagKey, TAGS, "A block tag requested through registration.");
key_type!(ParticleKey, PARTICLES, "A particle type requested through registration.");

/// A dimension key: vanilla's three are constants, extras are interned
/// by id (upstream: the game's dimension table).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DimensionKey(pub(crate) &'static str);

impl DimensionKey {
    pub const OVERWORLD: Self = Self("minecraft:overworld");
    pub const NETHER: Self = Self("minecraft:the_nether");
    pub const END: Self = Self("minecraft:the_end");

    pub(crate) fn intern(id: &str) -> Self {
        match id {
            "minecraft:overworld" => Self::OVERWORLD,
            "minecraft:the_nether" => Self::NETHER,
            "minecraft:the_end" => Self::END,
            _ => Self(crate::keys::intern_str(id)),
        }
    }
    pub fn id(self) -> &'static str {
        self.0
    }
}

// The leaked copy doubles as the map key, so each distinct id is
// allocated and stored once, not twice (leak plus an owned `String`
// key holding the same bytes).
static STRINGS: RwLock<Option<HashMap<&'static str, &'static str>>> = RwLock::new(None);

pub(crate) fn intern_str(id: &str) -> &'static str {
    // Shared-lock fast path for known ids, as in `key_type!` above;
    // a miss re-checks under the write lock before leaking, so
    // racing first-time interns still share one copy.
    {
        let guard = STRINGS.read().unwrap_or_else(|e| e.into_inner());
        if let Some(table) = guard.as_ref() {
            if let Some(&known) = table.get(id) {
                return known;
            }
        }
    }
    let mut guard = STRINGS.write().unwrap_or_else(|e| e.into_inner());
    let table = guard.get_or_insert_with(Default::default);
    if let Some(&known) = table.get(id) {
        return known;
    }
    let leaked: &'static str = Box::leak(id.to_owned().into_boxed_str());
    table.insert(leaked, leaked);
    leaked
}

/// An entity handle: an epoch and the entity's network id. Without a
/// running game the epoch is opaque; vendored code only copies it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EntityRef {
    pub(crate) epoch: u64,
    pub(crate) id: u32,
}

impl EntityRef {
    #[doc(hidden)]
    pub fn new(epoch: u64, id: u32) -> Self {
        Self { epoch, id }
    }
    pub fn id(self) -> u32 {
        self.id
    }
    pub fn epoch(self) -> u64 {
        self.epoch
    }
}

/// A position in a dimension.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlobalPos {
    pub dimension: Identifier,
    pub pos: BlockPos,
}

impl GlobalPos {
    pub fn new(dimension: Identifier, pos: BlockPos) -> Self {
        Self { dimension, pos }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_slot_accepts_the_last_u32_slot() {
        assert_eq!(next_slot(0), 0);
        assert_eq!(next_slot(u64::from(u32::MAX)), u32::MAX);
    }

    /// Regression: `len as u32` wrapped this length to slot 0,
    /// colliding a new id with the first interned key.
    #[test]
    #[should_panic(expected = "registry key table exhausted u32 slots")]
    fn next_slot_refuses_to_wrap_past_u32_max() {
        let _ = next_slot(u64::from(u32::MAX) + 1);
    }

    #[test]
    fn intern_round_trips_and_is_idempotent() {
        let key = ItemKey::intern("velors-test:keys-round-trip");
        assert_eq!(key.id(), Some("velors-test:keys-round-trip"));
        assert_eq!(ItemKey::intern("velors-test:keys-round-trip"), key);
        let other = ItemKey::intern("velors-test:keys-round-trip-other");
        assert_ne!(other, key);
        assert_eq!(other.id(), Some("velors-test:keys-round-trip-other"));
    }

    /// Regression for the single-allocation table: the leaked copy
    /// is its own map key, so re-interning must still find it and
    /// hand back the very same `&'static str`, not a second leak.
    #[test]
    fn intern_str_deduplicates_to_one_static_copy() {
        let first = intern_str("velors-test:keys-str-dedup");
        let again = intern_str("velors-test:keys-str-dedup");
        assert_eq!(first, "velors-test:keys-str-dedup");
        assert!(std::ptr::eq(first, again));
        let other = intern_str("velors-test:keys-str-dedup-other");
        assert!(!std::ptr::eq(first, other));
        assert_eq!(DimensionKey::intern("velors-test:keys-str-dedup").id(), first);
        assert_eq!(DimensionKey::intern("minecraft:the_nether"), DimensionKey::NETHER);
    }

    /// Regression for the read-lock fast path: threads racing to
    /// intern the same fresh id must all observe the one slot (and
    /// the one leaked string) the write-lock re-check issues; a
    /// fast path that skipped the re-check could mint duplicates.
    #[test]
    fn concurrent_intern_of_same_id_issues_one_key() {
        use std::sync::{Arc, Barrier};

        const THREADS: usize = 8;
        let barrier = Arc::new(Barrier::new(THREADS));
        let handles: Vec<_> = (0..THREADS)
            .map(|_| {
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    (
                        BlockKey::intern("velors-test:keys-concurrent"),
                        intern_str("velors-test:keys-concurrent-str"),
                    )
                })
            })
            .collect();
        let results: Vec<_> = handles
            .into_iter()
            .map(|handle| handle.join().expect("intern thread panicked"))
            .collect();
        let (key, text) = results[0];
        assert_eq!(key.id(), Some("velors-test:keys-concurrent"));
        for (other_key, other_text) in &results[1..] {
            assert_eq!(*other_key, key);
            assert!(std::ptr::eq(*other_text, text));
        }
    }
}
