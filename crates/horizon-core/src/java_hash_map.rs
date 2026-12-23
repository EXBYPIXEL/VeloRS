// Written for #6741 from a behaviour description, the Java SE API documentation and the iteration
// orders a real JVM produces; the red-black tree is the textbook one (CLRS, chapter 13).
//! Java HashMap traversal for non-null keys with pure hash/equality/order
//! operations. Tree bins preserve native linked iteration order.
//! This is the storage/iterator subset needed by simulation callback lifecycles.
//!
//! Bedrock status: live in production through the single-owner item-cooldown
//! state — `horizon_world::item_cooldowns::ItemCooldowns<Arc<str>>` stores
//! its entries in this map (vanilla `ItemCooldowns` is a Java `HashMap`, so
//! expiry/`remaining` order is Java bucket order, not std `HashMap` random
//! order), wrapped by `horizon_items::cooldowns::Cooldowns` and
//! `src/horizon_adapter::BedrockCooldowns` behind `Player::item_cooldowns`,
//! which ticks/adds/queries it every player tick. Other consumers are vendored
//! `horizon-world` bodies (active effects, item cooldowns, pistons, portal
//! travel, tree-block position sets) plus the `JavaKey` impl on `Identifier`.
//! It is also the sole owner of Java bucket order in `horizon-world`'s
//! datafix lane (profile properties, legacy structure features, tooltip
//! `hidden_components` via [`JavaHashMap::into_entries`]); the lane's local
//! `java_hash_order`/`java_string_hash` reimplementation (pre-sized buckets,
//! no tree bins, duplicate keys kept) is deleted. [`JavaHashSet`] is the
//! `java.util.HashSet` counterpart (a `HashMap` with a dummy value, as in
//! Java) for set-order callers, live in production:
//! `wandering_trader::find_first_poi` orders each POI section's records
//! through it (the bell search on the wandering-trader spawn tick), and
//! [`java_hash_set_order`] orders redstone wire neighbour updates (the
//! wire position and its six neighbours) in the same HashSet order
//! without allocating. The two former local bucket-sort
//! reimplementations (`level::redstone::java_hash_set_order`,
//! `wandering_trader::hash_set_order`, which also missed tree bins) are
//! deleted; this file is the sole owner of Java HashMap/HashSet order
//! for those callers. Scoreboard `Team::players` is also rewired onto
//! [`JavaHashSet<String>`]. The last duplicates outside this file are
//! deleted: `horizon-client-core`'s caller-less
//! `fastutil_order::hash_set_order` (bucket lists, no tree bins) and its
//! `java_hash`, plus `horizon_core::random::java_string_hash`, are gone;
//! worldgen tags, client-core SNBT, fastutil open-order keys and the
//! positional random factories all hash through [`java_string_hash`] /
//! [`java_string_hash_utf16`] here, the sole `String.hashCode` owner. The
//! borrowed-`str` `insert`/`remove_str`, iteration, set equality and
//! `retained_bytes` accounting that caller needs are the production surface; caller-less generic `contains`/`remove` are
//! private and `#[cfg(test)]` (set equality probes by stored hash,
//! not through `contains`). Borrowed `str` probes carry
//! `String.compareTo` order into tree bins
//! (`JavaHashMap::get_str`/`remove_str` on `Arc<str>` keys, the live
//! item-cooldown gate's shape; the `String`-keyed instantiation has no
//! production caller and is `#[cfg(test)]`), so
//! an equal-hash bin descends as Java's `TreeNode.find` does instead
//! of searching both subtrees.
//!
//! Remaining pub-but-not-production surface (grep over `src/` and
//! `crates/`, non-test code): [`JavaHashSet::len`] has no production
//! caller — only cross-crate tests (`horizon-client-core` scoreboard/
//! fastutil) and this file's `PartialEq`/tests — but a sole-file change
//! cannot demote it without breaking those tests (`#[cfg(test)]` here
//! does not cover another crate's tests), so it stays `pub` and is
//! named here rather than claimed as production. [`Cursor`],
//! [`Entries`] and [`Keys`] are likewise never named by a caller; they
//! stay `pub` only as the return types of `cursor`/`entries`/`iter`.
//! Everything else `pub` has a non-test cross-crate caller, or is
//! required by one (e.g. `JavaHashSet` Clone/Debug/PartialEq by
//! scoreboard `Team`'s derives, `CursorError: Debug` by the vendored
//! tick errors' derives). Test-only surfaces are compile-enforced:
//! the `ExactSizeIterator`/`FusedIterator` impls and
//! `CursorError`'s Clone/Copy/PartialEq/Eq are `#[cfg(test)]`, and
//! `Cursor` carries no `Debug`.
//!
//! Layout: entries live in a slab of nodes addressed by `u32` index. A bucket holds the first
//! node of its bin's list (nodes chain through `next`, in iteration order) and, for a tree bin,
//! the root of a red-black tree over the same nodes. Tree links live in a side table that the
//! map only allocates with its first tree bin.
use std::{
    cmp::Ordering,
    fmt, mem,
    sync::{
        atomic::{self, AtomicU64},
        Arc,
    },
};

pub trait JavaKey: Eq {
    fn java_hash(&self) -> i32;
    /// Comparable comparison when both keys have the appropriate same Java
    /// class. Less/Greater must imply the keys are unequal (compareTo
    /// consistent with equals), so a tree search may descend on it without
    /// an equality check; None and Equal both require an equality check
    /// and subtree searches for unequal keys.
    fn comparable_compare(&self, _other: &Self) -> Option<Ordering> {
        None
    }
    /// Native class-name ordering, then identity-hash ordering. Equal identity
    /// hashes break to Less, even for two different objects. Never return Equal.
    fn tie_break(&self, other: &Self) -> Ordering;
}

/// Java `String.hashCode`: `h = 31*h + c` over UTF-16 code units.
/// ASCII text (identifiers, player names — the production keys) takes a
/// byte path in a single pass: an ASCII byte is its own UTF-16 code
/// unit, so no `encode_utf16` decode is needed on every probe/insert,
/// and no separate `is_ascii` scan precedes the fold. Eight bytes
/// fold at once as `h*31^8 + c0*31^7 + ... + c7`, which is the same
/// value in wrapping arithmetic but breaks the serial multiply-add
/// dependency chain (one chain step per eight bytes, the byte terms
/// independent); a four-byte chunk and scalar tail finish the
/// remainder, so short keys keep the old path. The first non-ASCII
/// byte discards the partial fold and falls back to the exact
/// UTF-16 fold over the
/// whole string, surrogates included. A chunk's non-ASCII check is
/// one load and a high-bit mask (`0x80` per byte lane), not a
/// per-byte scan ahead of the fold.
pub fn java_string_hash(s: &str) -> i32 {
    let bytes = s.as_bytes();
    let mut h = 0i32;
    let mut chunks = bytes.chunks_exact(8);
    for chunk in &mut chunks {
        let word = u64::from_le_bytes(chunk.try_into().expect("8-byte chunk"));
        if word & 0x8080_8080_8080_8080 != 0 {
            return java_string_hash_utf16(s.encode_utf16());
        }
        h = h.wrapping_mul(31i32.wrapping_pow(8)).wrapping_add(
            i32::from(chunk[0])
                .wrapping_mul(31i32.wrapping_pow(7))
                .wrapping_add(i32::from(chunk[1]).wrapping_mul(31i32.wrapping_pow(6)))
                .wrapping_add(i32::from(chunk[2]).wrapping_mul(31i32.wrapping_pow(5)))
                .wrapping_add(i32::from(chunk[3]).wrapping_mul(923_521))
                .wrapping_add(i32::from(chunk[4]).wrapping_mul(29_791))
                .wrapping_add(i32::from(chunk[5]).wrapping_mul(961))
                .wrapping_add(i32::from(chunk[6]).wrapping_mul(31))
                .wrapping_add(i32::from(chunk[7])),
        );
    }
    let mut chunks = chunks.remainder().chunks_exact(4);
    for chunk in &mut chunks {
        let word = u32::from_le_bytes(chunk.try_into().expect("4-byte chunk"));
        if word & 0x8080_8080 != 0 {
            return java_string_hash_utf16(s.encode_utf16());
        }
        h = h.wrapping_mul(923_521).wrapping_add(
            i32::from(chunk[0])
                .wrapping_mul(29_791)
                .wrapping_add(i32::from(chunk[1]).wrapping_mul(961))
                .wrapping_add(i32::from(chunk[2]).wrapping_mul(31))
                .wrapping_add(i32::from(chunk[3])),
        );
    }
    for &c in chunks.remainder() {
        if c >= 0x80 {
            return java_string_hash_utf16(s.encode_utf16());
        }
        h = h.wrapping_mul(31).wrapping_add(i32::from(c));
    }
    h
}

/// Java `String.hashCode` over raw UTF-16 units, for names that arrive as
/// Java units (unpaired surrogates included) rather than a Rust `&str`.
pub fn java_string_hash_utf16(units: impl IntoIterator<Item = u16>) -> i32 {
    units
        .into_iter()
        .fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
}

/// Java `String.compareTo`: lexicographic over UTF-16 code units (not
/// Unicode scalar order — a supplementary character's high surrogate
/// sorts below BMP characters from U+E000 up). While the common
/// prefix is ASCII, bytes are code units, so the first differing
/// pair of ASCII bytes decides the order exactly as the UTF-16
/// comparison would, whatever follows it — and an all-ASCII common
/// prefix leaves the prefix (length) rule, again whatever follows.
/// One pass finds that decision: eight equal bytes at a time by
/// word load, the differing byte inside a word by xor, and a scalar
/// tail. The old shape paid two full `is_ascii` scans plus the byte
/// compare even when the first byte already differed, on every
/// tree-bin descent over identifier/name keys. Only a non-ASCII
/// byte at or before the first difference (where byte order and
/// UTF-16 order can disagree) takes the exact decode path.
fn java_string_compare(a: &str, b: &str) -> Ordering {
    let (a_bytes, b_bytes) = (a.as_bytes(), b.as_bytes());
    let common = a_bytes.len().min(b_bytes.len());
    let mut i = 0;
    while i + 8 <= common {
        let x = u64::from_le_bytes(a_bytes[i..i + 8].try_into().expect("8-byte chunk"));
        let y = u64::from_le_bytes(b_bytes[i..i + 8].try_into().expect("8-byte chunk"));
        if x == y {
            if x & 0x8080_8080_8080_8080 != 0 {
                return a.encode_utf16().cmp(b.encode_utf16());
            }
            i += 8;
            continue;
        }
        // First differing byte of the word (little-endian lanes).
        let diff = ((x ^ y).trailing_zeros() / 8) as usize;
        // A non-ASCII byte among the equal prefix bytes or in the
        // differing pair itself can flip byte order against UTF-16
        // order; bytes after the difference cannot.
        let decided_lanes = if diff == 7 {
            u64::MAX
        } else {
            (1u64 << ((diff + 1) * 8)) - 1
        };
        if (x | y) & decided_lanes & 0x8080_8080_8080_8080 != 0 {
            return a.encode_utf16().cmp(b.encode_utf16());
        }
        return a_bytes[i + diff].cmp(&b_bytes[i + diff]);
    }
    while i < common {
        let (x, y) = (a_bytes[i], b_bytes[i]);
        if x != y {
            if x < 0x80 && y < 0x80 {
                return x.cmp(&y);
            }
            return a.encode_utf16().cmp(b.encode_utf16());
        }
        if x >= 0x80 {
            return a.encode_utf16().cmp(b.encode_utf16());
        }
        i += 1;
    }
    a_bytes.len().cmp(&b_bytes.len())
}

macro_rules! java_key_for_string {
    ($t:ty) => {
        impl JavaKey for $t {
            fn java_hash(&self) -> i32 {
                java_string_hash(self)
            }
            fn comparable_compare(&self, other: &Self) -> Option<Ordering> {
                Some(java_string_compare(self, other))
            }
            fn tie_break(&self, other: &Self) -> Ordering {
                // Never Equal (contract): equal strings break to Less, as
                // equal identity hashes do; unequal ones order by
                // compareTo, the deterministic stand-in for identity hash.
                java_string_compare(self, other).then(Ordering::Less)
            }
        }
    };
}
java_key_for_string!(String);
java_key_for_string!(Arc<str>);

/// No node: the end of a list, an absent child or parent, an empty bucket.
const NIL: u32 = u32::MAX;
/// The table the first insertion allocates, unless `copied` sized it.
const DEFAULT_CAPACITY: usize = 16;
/// The largest table; it never grows past this.
const MAX_CAPACITY: usize = 1 << 30;
/// A plain bin that already holds this many nodes when a new key is appended becomes a tree
/// bin, once the table has `MIN_TREE_CAPACITY` buckets; a smaller table grows instead.
const TREEIFY_LEN: usize = 8;
const MIN_TREE_CAPACITY: usize = 64;
/// When a tree bin splits, a half with at most this many nodes becomes a plain bin.
const UNTREEIFY_LEN: usize = 6;

struct Node<K, V> {
    key: K,
    value: V,
    /// The spread hash: `h ^ (h >>> 16)` of the key's hash code.
    hash: i32,
    /// The next node of the bin's list.
    next: u32,
}

/// A tree bin node's red-black links, plus its predecessor in the bin's
/// list (Java `TreeNode.prev`): without it, unlinking a tree-bin node
/// and moving the root to the front scan the whole bin list, so a tree
/// bin's put/remove cost O(bin) instead of O(log bin). `prev` is
/// maintained for every node of a tree bin (set by `treeify`, kept by
/// tree puts, unlinks and splits); plain bins do not rely on it.
#[derive(Clone, Copy)]
struct Links {
    parent: u32,
    left: u32,
    right: u32,
    prev: u32,
    red: bool,
}

impl Links {
    const UNUSED: Self = Self {
        parent: NIL,
        left: NIL,
        right: NIL,
        prev: NIL,
        red: false,
    };
}

#[derive(Clone, Copy)]
struct Bucket {
    /// The first node of the bin's list.
    head: u32,
    /// The root of the bin's red-black tree; NIL for a plain bin.
    root: u32,
}

impl Bucket {
    const EMPTY: Self = Self {
        head: NIL,
        root: NIL,
    };
}

/// Where a tree-bin insertion descent ends: at the existing equal key's
/// node, or hanging a new key from `parent` on the `to_left` side.
enum TreeDescent {
    Found(u32),
    Hang { parent: u32, to_left: bool },
}

pub struct JavaHashMap<K, V> {
    /// Tells this map's cursors from other maps' cursors.
    id: u64,
    nodes: Vec<Option<Node<K, V>>>,
    /// Empty slots of `nodes`.
    free: Vec<u32>,
    /// Tree links by node index: empty until the map makes a tree bin, then as long as `nodes`.
    links: Vec<Links>,
    /// The table; empty until the first insertion.
    buckets: Vec<Bucket>,
    /// The capacity the first insertion allocates.
    initial_capacity: usize,
    /// The table grows when a new key takes the size past this.
    threshold: usize,
    len: usize,
    /// Structural modifications; a cursor fails once it differs from the one it recorded.
    mod_count: u64,
}

pub struct Cursor {
    map: u64,
    expected_mod_count: u64,
    next: u32,
    current: u32,
}

/// Entries in Java HashMap iteration (bucket, then bin-list) order. Borrowing
/// the map makes structural modification during iteration impossible, so this
/// needs no fail-fast check; use `cursor` where removal during traversal or
/// Java's concurrent-modification behaviour is part of the semantics.
pub struct Entries<'a, K, V> {
    map: &'a JavaHashMap<K, V>,
    next: u32,
    remaining: usize,
}

impl<'a, K: JavaKey, V> Iterator for Entries<'a, K, V> {
    type Item = (&'a K, &'a V);

    fn next(&mut self) -> Option<Self::Item> {
        if self.next == NIL {
            return None;
        }
        let node = self.map.node(self.next);
        self.next = self.map.successor(self.next);
        self.remaining -= 1;
        Some((&node.key, &node.value))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

// Test-only: no production caller uses `Entries::len`/`size_hint`
// exactness or fusedness (grep over src/ and crates/); this file's
// tests assert `entries.len()`.
#[cfg(test)]
impl<K: JavaKey, V> ExactSizeIterator for Entries<'_, K, V> {}
#[cfg(test)]
impl<K: JavaKey, V> std::iter::FusedIterator for Entries<'_, K, V> {}

// Debug is production (vendored tick-error derives); Clone/Copy/Eq
// are only this file's tests comparing results.
#[derive(Debug)]
#[cfg_attr(test, derive(Clone, Copy, PartialEq, Eq))]
pub enum CursorError {
    ConcurrentModification,
    NoCurrentEntry,
    WrongMap,
}

impl Cursor {
    pub fn has_next(&self) -> bool {
        self.next != NIL
    }
}

impl<K: JavaKey, V> Default for JavaHashMap<K, V> {
    fn default() -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        Self {
            id: NEXT_ID.fetch_add(1, atomic::Ordering::Relaxed),
            nodes: Vec::new(),
            free: Vec::new(),
            links: Vec::new(),
            buckets: Vec::new(),
            initial_capacity: DEFAULT_CAPACITY,
            threshold: 0,
            len: 0,
            mod_count: 0,
        }
    }
}

impl<K: JavaKey + Clone, V: Clone> Clone for JavaHashMap<K, V> {
    /// An exact copy (same table/bins/order, fresh cursor id), like
    /// `snapshot` — not Java `new HashMap(source)` (`copied`).
    fn clone(&self) -> Self {
        self.snapshot()
    }
}

impl<K: JavaKey + fmt::Debug, V: fmt::Debug> fmt::Debug for JavaHashMap<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_map().entries(self.entries()).finish()
    }
}

/// `h ^ (h >>> 16)`: the hash the map places a key by.
fn spread(hash: i32) -> i32 {
    hash ^ ((hash as u32) >> 16) as i32
}

/// Three quarters of the capacity; the largest table never grows.
fn threshold_for(capacity: usize) -> usize {
    if capacity >= MAX_CAPACITY {
        usize::MAX
    } else {
        capacity * 3 / 4
    }
}

impl<K: JavaKey, V> JavaHashMap<K, V> {
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    /// Native new HashMap(source), including sizing before entry insertion.
    /// Values are cloned according to their storage semantics (shared handles
    /// retain identity). This may change bucket order relative to the source.
    pub fn copied(&self) -> Self
    where
        K: Clone,
        V: Clone,
    {
        self.copied_with_min_capacity(0)
    }
    /// `copied` with a floor on the pre-size: `new HashSet(source)` sizes
    /// its backing map `max((int)(len / 0.75f) + 1, 16)`, where
    /// `new HashMap(source)` has no floor, so a small set copy keeps a
    /// 16-bucket table a small map copy would shrink below.
    fn copied_with_min_capacity(&self, min_capacity: usize) -> Self
    where
        K: Clone,
        V: Clone,
    {
        let mut copy = Self::default();
        if self.len > 0 {
            // Java putMapEntries pre-sizes with tableSizeFor((int)(len / 0.75f) + 1):
            // the +1 pushes len = 3, 6, 12, 24, ... one power of two higher than
            // ceil(len / 0.75) alone would, which changes the copy's iteration order.
            let wanted = (self.len.saturating_mul(4) / 3 + 1).max(min_capacity);
            copy.initial_capacity = wanted.min(MAX_CAPACITY).next_power_of_two();
            copy.nodes.reserve(self.len);
            // Refill in source iteration order, reusing each node's
            // stored spread hash: under the pure-hash contract it is
            // exactly what `put` would recompute from the cloned key,
            // so placement and order are unchanged, but no key is
            // hashed again (a full `String.hashCode` fold per entry
            // for the production string keys).
            let mut i = self.first_node_from(0);
            while i != NIL {
                let node = self.node(i);
                let (key, value, hash) = (node.key.clone(), node.value.clone(), node.hash);
                copy.put_with_spread_hash(key, value, hash);
                i = self.successor(i);
            }
        }
        copy
    }
    /// An exact copy: the same table, bins and links, so it iterates in the same order and grows
    /// as this map would, unlike `copied` (`new HashMap(source)`), which sizes a fresh table. It
    /// has its own id, so a cursor of one map is refused by the other.
    fn snapshot(&self) -> Self
    where
        K: Clone,
        V: Clone,
    {
        Self {
            nodes: self
                .nodes
                .iter()
                .map(|node| {
                    node.as_ref().map(|node| Node {
                        key: node.key.clone(),
                        value: node.value.clone(),
                        hash: node.hash,
                        next: node.next,
                    })
                })
                .collect(),
            free: self.free.clone(),
            links: self.links.clone(),
            buckets: self.buckets.clone(),
            initial_capacity: self.initial_capacity,
            threshold: self.threshold,
            len: self.len,
            mod_count: self.mod_count,
            ..Self::default()
        }
    }
    pub fn get(&self, key: &K) -> Option<&V> {
        let (_, i) = self.find(key)?;
        Some(&self.node(i).value)
    }
    /// Borrowed lookup for a key form that is not `K` (e.g. `&str` for
    /// `Arc<str>` keys): `hash` is the key's Java hash code and `eq`
    /// decides equality against stored keys in the matching bin, so no
    /// owned key is allocated to probe the map.
    #[cfg(test)]
    fn get_with(&self, hash: i32, eq: impl Fn(&K) -> bool) -> Option<&V> {
        let (_, i) = self.find_with(hash, &eq)?;
        Some(&self.node(i).value)
    }
    /// Borrowed removal, the `get_with` counterpart.
    #[cfg(test)]
    fn remove_with(&mut self, hash: i32, eq: impl Fn(&K) -> bool) -> Option<V> {
        let (b, i) = self.find_with(hash, &eq)?;
        Some(self.remove_node(b, i, true))
    }
    /// `get_with` for a borrowed probe that also knows its comparable
    /// order against stored keys (`cmp` is the probe's
    /// `comparable_compare` against a stored key, as in `find`). Without
    /// it an equal-hash tree bin searches both subtrees at every
    /// equal-hash node — the whole bin for crafted same-hash keys —
    /// where Java `TreeNode.find` descends by `String.compareTo` (the
    /// scoreboard/cooldown `str`-probe shape) in logarithmic time.
    fn get_with_cmp(
        &self,
        hash: i32,
        eq: impl Fn(&K) -> bool,
        cmp: impl Fn(&K) -> Option<Ordering>,
    ) -> Option<&V> {
        let (_, i) = self.find_with_cmp(hash, &eq, Some(&cmp))?;
        Some(&self.node(i).value)
    }
    /// Borrowed removal, the `get_with_cmp` counterpart.
    fn remove_with_cmp(
        &mut self,
        hash: i32,
        eq: impl Fn(&K) -> bool,
        cmp: impl Fn(&K) -> Option<Ordering>,
    ) -> Option<V> {
        let (b, i) = self.find_with_cmp(hash, &eq, Some(&cmp))?;
        Some(self.remove_node(b, i, true))
    }
    /// Insert-if-absent for a borrowed probe, in one probe: `eq`/`cmp`/
    /// `tie` are the probe's equality, `comparable_compare` and
    /// `tie_break` against stored keys, and `make_key` builds the owned
    /// key only when the probe is actually inserted. Returns whether it
    /// was. A present key is left exactly as Java `HashSet.add` leaves
    /// it — first key, position, size and `mod_count` untouched, so a
    /// live cursor survives a duplicate. Probing first and `put`-ing
    /// second (the old `JavaHashSet::insert` shape) hashed the key and
    /// searched its bin twice on every call, duplicate or not.
    fn put_if_absent_with_cmp(
        &mut self,
        java_hash: i32,
        eq: impl Fn(&K) -> bool,
        cmp: impl Fn(&K) -> Option<Ordering>,
        tie: impl Fn(&K) -> Ordering,
        make_key: impl FnOnce() -> K,
        value: V,
    ) -> bool {
        let hash = spread(java_hash);
        if self.buckets.is_empty() {
            self.grow();
        }
        let b = self.bucket_index(hash);
        let Bucket { head, root } = self.buckets[b];
        if head == NIL {
            self.buckets[b].head = self.alloc(make_key(), value, hash);
        } else if root != NIL {
            let (parent, to_left) = match self.tree_descend(root, hash, &eq, &cmp, &tie) {
                TreeDescent::Found(_) => return false,
                TreeDescent::Hang { parent, to_left } => (parent, to_left),
            };
            let new = self.alloc(make_key(), value, hash);
            self.link_into_tree_bin(b, root, new, parent, to_left);
        } else {
            let mut len = 0;
            let mut last = head;
            let mut i = head;
            while i != NIL {
                if self.node(i).hash == hash && eq(&self.node(i).key) {
                    return false;
                }
                len += 1;
                last = i;
                i = self.node(i).next;
            }
            let new = self.alloc(make_key(), value, hash);
            self.append_to_plain_bin(b, last, len, new);
        }
        self.finish_insert();
        true
    }
    pub fn entries(&self) -> Entries<'_, K, V> {
        Entries {
            map: self,
            next: self.first_node_from(0),
            remaining: self.len,
        }
    }
    /// Consume the map, handing back its entries owned, in the same Java
    /// iteration (bucket, then bin-list) order as [`Self::entries`]. This is
    /// the `new HashMap<>(...)`/`HashSet` drain shape: a repeated `put` of an
    /// equal key has already replaced the value in place (the first key's
    /// position is kept), and tree bins iterate root-first, exactly as the
    /// borrowed traversal does.
    pub fn into_entries(self) -> Vec<(K, V)> {
        self.drain(|key, value| (key, value))
    }
    /// Drain in iteration order in a single pass into one exactly-sized
    /// `Vec`: the successor is read before its node is taken out of the
    /// slab, so no intermediate index list (a second allocation and a
    /// second traversal, as the old `into_entries` paid) is needed.
    /// `JavaHashSet::into_entries` drains through here too, instead of
    /// collecting a `Vec<(K, ())>` only to collect it again as `Vec<K>`.
    fn drain<T>(mut self, mut f: impl FnMut(K, V) -> T) -> Vec<T> {
        let mut out = Vec::with_capacity(self.len);
        let mut i = self.first_node_from(0);
        while i != NIL {
            let next = self.successor(i);
            let node = self.nodes[i as usize].take().expect("live node");
            out.push(f(node.key, node.value));
            i = next;
        }
        out
    }
    pub fn put(&mut self, key: K, value: V) -> Option<V> {
        let hash = spread(key.java_hash());
        self.put_with_spread_hash(key, value, hash)
    }
    /// `put` with the key's spread hash already known (the `copied`
    /// refill, whose source nodes store it), so the key is not hashed
    /// again. `hash` must be `spread(key.java_hash())`.
    fn put_with_spread_hash(&mut self, key: K, value: V, hash: i32) -> Option<V> {
        if self.buckets.is_empty() {
            self.grow();
        }
        let b = self.bucket_index(hash);
        let Bucket { head, root } = self.buckets[b];
        if head == NIL {
            self.buckets[b].head = self.alloc(key, value, hash);
        } else if root != NIL {
            if let Some(old) = self.tree_put(b, key, value, hash) {
                return Some(old);
            }
        } else {
            let mut len = 0;
            let mut last = head;
            let mut i = head;
            while i != NIL {
                if self.is_key(i, hash, &key) {
                    return Some(mem::replace(&mut self.node_mut(i).value, value));
                }
                len += 1;
                last = i;
                i = self.node(i).next;
            }
            let new = self.alloc(key, value, hash);
            self.append_to_plain_bin(b, last, len, new);
        }
        self.finish_insert();
        None
    }
    /// Appends the fresh node `new` after `last`, the tail of bucket
    /// `b`'s plain bin of `len` nodes, treeifying (or growing a small
    /// table) once the bin is crowded, as Java `putVal` does.
    fn append_to_plain_bin(&mut self, b: usize, last: u32, len: usize, new: u32) {
        self.node_mut(last).next = new;
        if !self.links.is_empty() {
            self.links[new as usize].prev = last;
        }
        if len >= TREEIFY_LEN {
            if self.buckets.len() < MIN_TREE_CAPACITY {
                self.grow();
            } else {
                self.treeify(b);
            }
        }
    }
    /// The bookkeeping every insertion of a new key ends with: the
    /// structural-modification count, the size, and growing past the
    /// threshold. A replacement or a duplicate insert never reaches it.
    fn finish_insert(&mut self) {
        self.mod_count += 1;
        self.len += 1;
        if self.len > self.threshold {
            self.grow();
        }
    }
    pub fn remove(&mut self, key: &K) -> Option<V> {
        let (b, i) = self.find(key)?;
        Some(self.remove_node(b, i, true))
    }
    pub fn clear(&mut self) {
        self.mod_count += 1;
        if self.len > 0 {
            self.buckets.fill(Bucket::EMPTY);
            self.len = 0;
        }
        self.nodes.clear();
        self.free.clear();
        self.links.clear();
    }
    /// Bytes retained by the table and node storage (capacities, not
    /// lengths, and not key/value heap allocations). Removals and
    /// `clear` keep the table, as Java's do, so a map emptied by churn
    /// still holds this storage; callers with a memory budget charge it
    /// so that churn cannot free budget while the allocation remains.
    /// Private: the production surface is `JavaHashSet::retained_bytes`
    /// (scoreboard `Team::players` accounting), which delegates here.
    fn retained_bytes(&self) -> usize {
        self.buckets
            .capacity()
            .saturating_mul(mem::size_of::<Bucket>())
            .saturating_add(
                self.nodes
                    .capacity()
                    .saturating_mul(mem::size_of::<Option<Node<K, V>>>()),
            )
            .saturating_add(self.free.capacity().saturating_mul(mem::size_of::<u32>()))
            .saturating_add(
                self.links
                    .capacity()
                    .saturating_mul(mem::size_of::<Links>()),
            )
    }
    pub fn cursor(&self) -> Cursor {
        Cursor {
            map: self.id,
            expected_mod_count: self.mod_count,
            next: self.first_node_from(0),
            current: NIL,
        }
    }
    /// Call while has_next is true. The returned values reflect replacements made
    /// after iterator creation; structural changes are rejected before access.
    pub fn next_entry(&self, c: &mut Cursor) -> Result<Option<(&K, &V)>, CursorError> {
        if c.map != self.id {
            return Err(CursorError::WrongMap);
        }
        if c.expected_mod_count != self.mod_count {
            return Err(CursorError::ConcurrentModification);
        }
        if c.next == NIL {
            return Ok(None);
        }
        let i = c.next;
        c.current = i;
        c.next = self.successor(i);
        let node = self.node(i);
        Ok(Some((&node.key, &node.value)))
    }
    pub fn remove_current(&mut self, c: &mut Cursor) -> Result<(), CursorError> {
        if c.map != self.id {
            return Err(CursorError::WrongMap);
        }
        if c.current == NIL {
            return Err(CursorError::NoCurrentEntry);
        }
        if c.expected_mod_count != self.mod_count {
            return Err(CursorError::ConcurrentModification);
        }
        let i = mem::replace(&mut c.current, NIL);
        let b = self.bucket_index(self.node(i).hash);
        self.remove_node(b, i, false);
        c.expected_mod_count = self.mod_count;
        Ok(())
    }

    fn node(&self, i: u32) -> &Node<K, V> {
        self.nodes[i as usize].as_ref().expect("live node")
    }
    fn node_mut(&mut self, i: u32) -> &mut Node<K, V> {
        self.nodes[i as usize].as_mut().expect("live node")
    }
    fn alloc(&mut self, key: K, value: V, hash: i32) -> u32 {
        let node = Some(Node {
            key,
            value,
            hash,
            next: NIL,
        });
        if let Some(i) = self.free.pop() {
            self.nodes[i as usize] = node;
            // The slot may carry a removed tree node's links; a fresh
            // node starts unlinked, as a newly pushed slot does.
            if !self.links.is_empty() {
                self.links[i as usize] = Links::UNUSED;
            }
            return i;
        }
        self.nodes.push(node);
        if !self.links.is_empty() {
            self.links.push(Links::UNUSED);
        }
        (self.nodes.len() - 1) as u32
    }
    fn bucket_index(&self, hash: i32) -> usize {
        hash as u32 as usize & (self.buckets.len() - 1)
    }
    fn is_key(&self, i: u32, hash: i32, key: &K) -> bool {
        let node = self.node(i);
        node.hash == hash && node.key == *key
    }
    /// The bucket and node holding the key equal to `key`.
    fn find(&self, key: &K) -> Option<(usize, u32)> {
        self.find_with_cmp(
            key.java_hash(),
            &|k: &K| k == key,
            Some(&|k: &K| key.comparable_compare(k)),
        )
    }
    #[cfg(test)]
    fn find_with<E: Fn(&K) -> bool>(&self, java_hash: i32, eq: &E) -> Option<(usize, u32)> {
        // A borrowed probe carries no comparable order, so an equal-hash
        // tree search must visit both subtrees (see `tree_find`).
        self.find_with_cmp::<E, fn(&K) -> Option<Ordering>>(java_hash, eq, None)
    }
    // The probe closures are generic, not `dyn Fn`: every caller passes
    // a concrete closure (owned-key equality/`comparable_compare`, the
    // borrowed-`str` compare, set equality's stored-key probe), so each
    // search monomorphises and the equality/comparable calls inline
    // into the bin scan and tree descent instead of going through a
    // vtable on every node visited — the item-cooldown `get_str` gate
    // probes this path every player tick.
    fn find_with_cmp<E: Fn(&K) -> bool, C: Fn(&K) -> Option<Ordering>>(
        &self,
        java_hash: i32,
        eq: &E,
        cmp: Option<&C>,
    ) -> Option<(usize, u32)> {
        self.find_with_spread_cmp(spread(java_hash), eq, cmp)
    }
    /// `find_with_cmp` with the spread hash already known (a stored
    /// node's, in set equality), so the key is not hashed again.
    /// `hash` must be `spread(key.java_hash())` for the probed key.
    fn find_with_spread_cmp<E: Fn(&K) -> bool, C: Fn(&K) -> Option<Ordering>>(
        &self,
        hash: i32,
        eq: &E,
        cmp: Option<&C>,
    ) -> Option<(usize, u32)> {
        if self.buckets.is_empty() {
            return None;
        }
        let b = self.bucket_index(hash);
        let Bucket { head, root } = self.buckets[b];
        let found = if root != NIL {
            self.tree_find(root, hash, eq, cmp)
        } else {
            let mut i = head;
            while i != NIL && !(self.node(i).hash == hash && eq(&self.node(i).key)) {
                i = self.node(i).next;
            }
            i
        };
        (found != NIL).then_some((b, found))
    }
    /// The node of the key equal to `key` in the subtree at `p`. Trees are ordered by hash
    /// first, so a different hash rules out one side. At an equal hash, Java
    /// `TreeNode.find` descends by the comparable order when there is one
    /// (`cmp` is the probe's `comparable_compare` against the stored key):
    /// insertion placed an equal key on the side that order chooses, so the
    /// other subtree cannot hold it and the search stays logarithmic in the
    /// bin. The comparable result is taken first — Less/Greater already
    /// rules the node itself out (the `JavaKey` contract), so `eq` runs
    /// only when it cannot decide. Only an absent or equal comparable
    /// result (or a borrowed probe with no comparable order) checks `eq`
    /// and searches both subtrees, as Java does when
    /// `compareComparables` returns 0.
    fn tree_find<E: Fn(&K) -> bool, C: Fn(&K) -> Option<Ordering>>(
        &self,
        mut p: u32,
        hash: i32,
        eq: &E,
        cmp: Option<&C>,
    ) -> u32 {
        while p != NIL {
            let node = self.node(p);
            let links = self.links[p as usize];
            p = match node.hash.cmp(&hash) {
                Ordering::Greater => links.left,
                Ordering::Less => links.right,
                Ordering::Equal => match cmp.and_then(|cmp| cmp(&node.key)) {
                    Some(Ordering::Less) => links.left,
                    Some(Ordering::Greater) => links.right,
                    _ if eq(&node.key) => return p,
                    _ => {
                        let found = self.tree_find(links.right, hash, eq, cmp);
                        if found != NIL {
                            return found;
                        }
                        links.left
                    }
                },
            };
        }
        NIL
    }
    /// Whether `key`, with spread hash `hash`, goes left of tree node `p`: by hash, then by
    /// `comparable_compare`, then by `tie_break` when that is absent or equal.
    fn goes_left(&self, key: &K, hash: i32, p: u32) -> bool {
        let node = self.node(p);
        match node.hash.cmp(&hash) {
            Ordering::Greater => true,
            Ordering::Less => false,
            Ordering::Equal => match key.comparable_compare(&node.key) {
                Some(Ordering::Less) => true,
                Some(Ordering::Greater) => false,
                _ => key.tie_break(&node.key) != Ordering::Greater,
            },
        }
    }
    /// RB-INSERT of node `i` into the tree at `root` (NIL for an empty tree), descending by
    /// `goes_left`, then RB-INSERT-FIXUP. Returns the new root and the node `i` hangs from.
    /// Java `TreeNode.putTreeVal` and `treeify` descend the same way: by hash, then
    /// comparable/tie-break order at an equal hash, with no missing-child shortcut — an
    /// equal-hash key hangs on the side its ordering chooses, so the next such key can
    /// hang from it (observable in list order).
    fn attach(&mut self, root: u32, i: u32) -> (u32, u32) {
        let mut parent = NIL;
        let mut to_left = false;
        let node = self.node(i);
        let mut p = root;
        while p != NIL {
            parent = p;
            to_left = self.goes_left(&node.key, node.hash, p);
            let links = self.links[p as usize];
            p = if to_left { links.left } else { links.right };
        }
        (self.link_tree_node(root, i, parent, to_left), parent)
    }
    /// Links node `i` under `parent` (the root when `parent` is NIL) on the
    /// `to_left` side, red, then RB-INSERT-FIXUP. Returns the new root.
    fn link_tree_node(&mut self, root: u32, i: u32, parent: u32, to_left: bool) -> u32 {
        self.links[i as usize] = Links {
            parent,
            red: true,
            ..Links::UNUSED
        };
        let mut tree = Tree {
            links: &mut self.links,
            root,
            nil_parent: NIL,
        };
        if parent == NIL {
            tree.root = i;
        } else if to_left {
            tree.at(parent).left = i;
        } else {
            tree.at(parent).right = i;
        }
        tree.insert_fixup(i);
        tree.root
    }
    /// Turns bucket `b`'s plain bin into a tree bin: its nodes go into a new tree one by one in
    /// list order, then the root moves to the front. The list order is otherwise unchanged.
    fn treeify(&mut self, b: usize) {
        if self.links.len() < self.nodes.len() {
            self.links.resize(self.nodes.len(), Links::UNUSED);
        }
        let mut root = NIL;
        let mut i = self.buckets[b].head;
        let mut prev = NIL;
        while i != NIL {
            let next = self.node(i).next;
            root = self.attach(root, i).0;
            // `attach` resets the node's links; restore its list
            // predecessor now that the bin is a tree bin.
            self.links[i as usize].prev = prev;
            prev = i;
            i = next;
        }
        self.buckets[b].root = root;
        self.move_root_to_front(b);
    }
    /// One descent of the tree bin at `root` for a key with spread hash
    /// `hash`, as Java `TreeNode.putTreeVal` descends: `eq`/`cmp`/`tie`
    /// are the key's equality, `comparable_compare` and `tie_break`
    /// against stored keys. At an equal hash the comparable order
    /// decides the side — and rules the node itself out when it is
    /// Less/Greater — so equality is only checked when it is absent or
    /// Equal, where both subtrees are also searched for an existing key
    /// before the tie-break chooses a side, exactly the cases
    /// `putTreeVal` searches both subtrees in — but only at the first
    /// such node: an existing equal key is in that node's subtree (every
    /// earlier step, by hash or comparable order, kept it there), so
    /// searching again at each level below, as `putTreeVal` does, would
    /// only re-scan the bin. The descent both rules out an existing
    /// equal key and finds the parent a new key hangs from, so neither
    /// `tree_put` nor the borrowed insert-if-absent searches twice.
    fn tree_descend<
        E: Fn(&K) -> bool,
        C: Fn(&K) -> Option<Ordering>,
        T: Fn(&K) -> Ordering,
    >(
        &self,
        root: u32,
        hash: i32,
        eq: &E,
        cmp: &C,
        tie: &T,
    ) -> TreeDescent {
        let mut parent = NIL;
        let mut to_left = false;
        let mut searched_subtrees = false;
        let mut p = root;
        while p != NIL {
            parent = p;
            to_left = match self.node(p).hash.cmp(&hash) {
                Ordering::Greater => true,
                Ordering::Less => false,
                Ordering::Equal => match cmp(&self.node(p).key) {
                    Some(Ordering::Less) => true,
                    Some(Ordering::Greater) => false,
                    _ => {
                        if eq(&self.node(p).key) {
                            return TreeDescent::Found(p);
                        }
                        let links = self.links[p as usize];
                        for child in [links.left, links.right] {
                            if searched_subtrees {
                                break;
                            }
                            let found = self.tree_find(child, hash, eq, Some(cmp));
                            if found != NIL {
                                return TreeDescent::Found(found);
                            }
                        }
                        searched_subtrees = true;
                        tie(&self.node(p).key) != Ordering::Greater
                    }
                },
            };
            let links = self.links[p as usize];
            p = if to_left { links.left } else { links.right };
        }
        TreeDescent::Hang { parent, to_left }
    }
    /// A key into the tree bin of bucket `b`, in the one `tree_descend`
    /// descent: an existing equal key has its value replaced in place
    /// and the old value returned; a new key joins the tree under the
    /// parent the descent ends at, and the list right after that parent.
    fn tree_put(&mut self, b: usize, key: K, value: V, hash: i32) -> Option<V> {
        let root = self.buckets[b].root;
        let (parent, to_left) = match self.tree_descend(
            root,
            hash,
            &|k: &K| k == &key,
            &|k: &K| key.comparable_compare(k),
            &|k: &K| key.tie_break(k),
        ) {
            TreeDescent::Found(p) => {
                return Some(mem::replace(&mut self.node_mut(p).value, value));
            }
            TreeDescent::Hang { parent, to_left } => (parent, to_left),
        };
        // The caller only tree-puts into a non-empty tree bin, so the
        // descent hung the new key from a real parent.
        debug_assert_ne!(parent, NIL);
        let new = self.alloc(key, value, hash);
        self.link_into_tree_bin(b, root, new, parent, to_left);
        None
    }
    /// Links the fresh node `new` into bucket `b`'s tree bin under
    /// `parent` on the `to_left` side, in the bin's list right after
    /// `parent`, then moves the (possibly new) root to the front.
    fn link_into_tree_bin(&mut self, b: usize, root: u32, new: u32, parent: u32, to_left: bool) {
        self.buckets[b].root = self.link_tree_node(root, new, parent, to_left);
        let after = self.node(parent).next;
        self.node_mut(new).next = after;
        self.links[new as usize].prev = parent;
        if after != NIL {
            self.links[after as usize].prev = new;
        }
        self.node_mut(parent).next = new;
        self.move_root_to_front(b);
    }
    /// Puts the tree's root first in the bin's list, the other nodes keeping their order.
    fn move_root_to_front(&mut self, b: usize) {
        let Bucket { head, root } = self.buckets[b];
        if root != head {
            self.unlink(b, root);
            self.node_mut(root).next = head;
            self.links[root as usize].prev = NIL;
            self.links[head as usize].prev = root;
            self.buckets[b].head = root;
        }
    }
    /// Takes node `i` out of bucket `b`'s list; the others keep their
    /// order. A tree bin unlinks through `prev` in O(1), as Java's
    /// `TreeNode.prev` does; a plain bin is scanned, as its find was.
    fn unlink(&mut self, b: usize, i: u32) {
        let next = self.node(i).next;
        if self.buckets[b].root != NIL {
            let prev = self.links[i as usize].prev;
            if prev == NIL {
                self.buckets[b].head = next;
            } else {
                self.node_mut(prev).next = next;
            }
            if next != NIL {
                self.links[next as usize].prev = prev;
            }
            self.links[i as usize].prev = NIL;
            self.node_mut(i).next = NIL;
            return;
        }
        let head = self.buckets[b].head;
        let prev = if head == i {
            self.buckets[b].head = next;
            NIL
        } else {
            let mut p = head;
            while self.node(p).next != i {
                p = self.node(p).next;
            }
            self.node_mut(p).next = next;
            p
        };
        if !self.links.is_empty() {
            if next != NIL {
                self.links[next as usize].prev = prev;
            }
            self.links[i as usize].prev = NIL;
        }
        self.node_mut(i).next = NIL;
    }
    /// Removes node `i` from bucket `b`. In a tree bin, a movable removal (`remove`) turns a
    /// small tree back into a plain bin, judged on the tree before the removal, and otherwise
    /// moves the new root to the front; a cursor's removal does neither.
    fn remove_node(&mut self, b: usize, i: u32, movable: bool) -> V {
        let root = self.buckets[b].root;
        self.unlink(b, i);
        if self.buckets[b].head == NIL {
            self.buckets[b].root = NIL;
        } else if root != NIL {
            let small = movable && {
                let top = self.links[root as usize];
                top.right == NIL || top.left == NIL || self.links[top.left as usize].left == NIL
            };
            if small {
                self.buckets[b].root = NIL;
            } else {
                let mut tree = Tree {
                    links: &mut self.links,
                    root,
                    nil_parent: NIL,
                };
                tree.delete(i);
                self.buckets[b].root = tree.root;
                if movable {
                    self.move_root_to_front(b);
                }
            }
        }
        self.mod_count += 1;
        self.len -= 1;
        let node = self.nodes[i as usize].take().expect("live node");
        self.free.push(i);
        node.value
    }
    /// The node after `i` in iteration order.
    fn successor(&self, i: u32) -> u32 {
        let node = self.node(i);
        if node.next != NIL {
            node.next
        } else {
            self.first_node_from(self.bucket_index(node.hash) + 1)
        }
    }
    /// The first node of the first non-empty bucket from `b` on.
    fn first_node_from(&self, b: usize) -> u32 {
        self.buckets[b..]
            .iter()
            .find(|bucket| bucket.head != NIL)
            .map_or(NIL, |bucket| bucket.head)
    }
    /// Allocates the first table, or doubles it. Old bucket `j` splits into `j` and `j + old`
    /// by the hash bit `old`, each half in its old order; a half of at most
    /// UNTREEIFY_LEN nodes (a single node included) becomes a plain bin.
    fn grow(&mut self) {
        let old = self.buckets.len();
        if old == 0 {
            self.buckets = vec![Bucket::EMPTY; self.initial_capacity];
            self.threshold = threshold_for(self.initial_capacity);
            return;
        }
        if old >= MAX_CAPACITY {
            self.threshold = usize::MAX;
            return;
        }
        let old_buckets = mem::replace(&mut self.buckets, vec![Bucket::EMPTY; old * 2]);
        for (j, bucket) in old_buckets.into_iter().enumerate() {
            if bucket.head == NIL {
                continue;
            }
            let first = self.node(bucket.head);
            if first.next == NIL {
                let to = self.bucket_index(first.hash);
                // Java `resize` fast-paths a lone node (`e.next == null`)
                // straight into the new table without `TreeNode.split`, so
                // a lone tree node left by cursor removals (which never
                // untreeify) stays a tree bin across the resize: the next
                // puts tree-insert after their tree parent and move the
                // root to the front, they do not append to a plain bin.
                // (A split half of at most UNTREEIFY_LEN nodes does
                // untreeify — that is the multi-node branch below.)
                if !self.links.is_empty() {
                    self.links[bucket.head as usize].prev = NIL;
                }
                self.buckets[to] = Bucket {
                    head: bucket.head,
                    root: if bucket.root == NIL {
                        NIL
                    } else {
                        bucket.head
                    },
                };
                continue;
            }
            let halves = self.split_list(bucket.head, old);
            for (half, &(head, len)) in halves.iter().enumerate() {
                if head == NIL {
                    continue;
                }
                let to = j + half * old;
                if bucket.root == NIL || len <= UNTREEIFY_LEN {
                    self.buckets[to] = Bucket { head, root: NIL };
                } else if halves[1 - half].0 == NIL {
                    // Java `TreeNode.split`: a half holding every node is
                    // already treeified, so the old tree (and list order)
                    // is kept as is, not rebuilt.
                    self.buckets[to] = Bucket {
                        head,
                        root: bucket.root,
                    };
                } else {
                    self.buckets[to].head = head;
                    self.treeify(to);
                }
            }
        }
        self.threshold = threshold_for(old * 2);
    }
    /// Splits the list at `head` into the nodes whose hash has `bit` clear and those with it
    /// set, each in its old order. Returns each half's first node and length.
    fn split_list(&mut self, head: u32, bit: usize) -> [(u32, usize); 2] {
        let mut halves = [(NIL, 0); 2];
        let mut tails = [NIL; 2];
        let mut i = head;
        while i != NIL {
            let node = self.node(i);
            let next = node.next;
            let half = usize::from(node.hash as u32 as usize & bit != 0);
            if tails[half] == NIL {
                halves[half].0 = i;
            } else {
                self.node_mut(tails[half]).next = i;
            }
            if !self.links.is_empty() {
                self.links[i as usize].prev = tails[half];
            }
            tails[half] = i;
            halves[half].1 += 1;
            i = next;
        }
        for tail in tails {
            if tail != NIL {
                self.node_mut(tail).next = NIL;
            }
        }
        halves
    }
}

macro_rules! java_hash_map_str_probe {
    ($t:ty $(, #[$attr:meta])*) => {
        $(#[$attr])*
        impl<V> JavaHashMap<$t, V> {
            /// Borrowed `str` lookup: no owned key is allocated, and the
            /// probe carries `String.compareTo` order, so an equal-hash
            /// tree bin descends as Java's `TreeNode.find` does instead
            /// of searching both subtrees (the plain borrowed-probe
            /// shape, which the live item-cooldown gate used to take).
            pub fn get_str(&self, key: &str) -> Option<&V> {
                self.get_with_cmp(
                    java_string_hash(key),
                    |stored| <$t as AsRef<str>>::as_ref(stored) == key,
                    |stored| {
                        Some(java_string_compare(
                            key,
                            <$t as AsRef<str>>::as_ref(stored),
                        ))
                    },
                )
            }
            /// Borrowed `str` removal, the [`Self::get_str`] counterpart.
            pub fn remove_str(&mut self, key: &str) -> Option<V> {
                self.remove_with_cmp(
                    java_string_hash(key),
                    |stored| <$t as AsRef<str>>::as_ref(stored) == key,
                    |stored| {
                        Some(java_string_compare(
                            key,
                            <$t as AsRef<str>>::as_ref(stored),
                        ))
                    },
                )
            }
        }
    };
}
// No production caller probes a `String`-keyed map by `&str` (grep over
// src/ and crates/: the live cooldown gate is `Arc<str>`-keyed; other
// `get_str` hits are the NBT compound trait), so that instantiation is
// test-only; the `Arc<str>` one is the production surface.
java_hash_map_str_probe!(String, #[cfg(test)]);
java_hash_map_str_probe!(Arc<str>);

/// Java `HashSet`: a [`JavaHashMap`] with a dummy value, exactly as
/// `java.util.HashSet` is a `HashMap` with a `PRESENT` value. Iteration is
/// the backing map's bucket/bin-list order; a repeated `add` keeps the
/// first insertion's position and reports `false`. This is the sole owner
/// of HashSet order for its production callers (see the module docs).
pub struct JavaHashSet<K> {
    map: JavaHashMap<K, ()>,
}

/// Keys of a [`JavaHashSet`] in Java iteration order.
pub struct Keys<'a, K> {
    entries: Entries<'a, K, ()>,
}

impl<'a, K: JavaKey> Iterator for Keys<'a, K> {
    type Item = &'a K;

    fn next(&mut self) -> Option<Self::Item> {
        self.entries.next().map(|(key, _)| key)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.entries.size_hint()
    }
}

#[cfg(test)]
impl<K: JavaKey> ExactSizeIterator for Keys<'_, K> {}
#[cfg(test)]
impl<K: JavaKey> std::iter::FusedIterator for Keys<'_, K> {}

impl<K: JavaKey> Default for JavaHashSet<K> {
    fn default() -> Self {
        Self {
            map: JavaHashMap::default(),
        }
    }
}

impl<K: JavaKey + Clone> Clone for JavaHashSet<K> {
    /// An exact copy (same table/order), like the backing map's `Clone`.
    fn clone(&self) -> Self {
        Self {
            map: self.map.clone(),
        }
    }
}

impl<K: JavaKey + fmt::Debug> fmt::Debug for JavaHashSet<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

impl<K: JavaKey> PartialEq for JavaHashSet<K> {
    /// Java `HashSet.equals` (via `AbstractSet`): the identity
    /// shortcut (`o == this`) first, then same size and every
    /// key of one contained in the other — table shape and iteration
    /// order do not matter. Each probe reuses the key's stored spread
    /// hash (under the pure-hash contract exactly what hashing the
    /// key again would spread to, as in the `copied` refill), so
    /// equality over the production `String` keys folds no
    /// `String.hashCode` at all; the comparable order still descends
    /// an equal-hash tree bin in the other set.
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
            || (self.len() == other.len()
                && self.map.buckets.iter().all(|bucket| {
                    let mut i = bucket.head;
                    while i != NIL {
                        let node = self.map.node(i);
                        let found = other.map.find_with_spread_cmp(
                            node.hash,
                            &|stored| stored == &node.key,
                            Some(&|stored: &K| node.key.comparable_compare(stored)),
                        );
                        if found.is_none() {
                            return false;
                        }
                        i = node.next;
                    }
                    true
                }))
    }
}

impl<K: JavaKey> JavaHashSet<K> {
    /// No production caller (see module docs): `pub` only for
    /// cross-crate tests; production code uses `is_empty`/`iter`.
    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
    /// Java `HashSet.add`: `true` if the key was not already present.
    pub fn add(&mut self, key: K) -> bool {
        self.map.put(key, ()).is_none()
    }
    /// Test-only: set equality probes by stored hash (see
    /// `PartialEq`), and no production caller contains-checks a
    /// generic key (see module docs).
    #[cfg(test)]
    fn contains(&self, key: &K) -> bool {
        self.map.get(key).is_some()
    }
    /// Java `HashSet.remove`: `true` if the key was present.
    /// Test-only: no production caller (see module docs).
    #[cfg(test)]
    fn remove(&mut self, key: &K) -> bool {
        self.map.remove(key).is_some()
    }
    /// See `JavaHashMap::retained_bytes`.
    pub fn retained_bytes(&self) -> usize {
        self.map.retained_bytes()
    }
    pub fn iter(&self) -> Keys<'_, K> {
        Keys {
            entries: self.map.entries(),
        }
    }
    /// Consume the set, handing back its keys owned in Java iteration
    /// order — the drain shape set-order callers need.
    pub fn into_entries(self) -> Vec<K> {
        self.map.drain(|key, ()| key)
    }
    /// Java `new HashSet(source)`: pre-sized with the 16-bucket floor
    /// `HashSet`'s constructor applies (see
    /// `JavaHashMap::copied_with_min_capacity`), refilled in source order.
    #[cfg(test)]
    fn copied(&self) -> Self
    where
        K: Clone,
    {
        Self {
            map: self.map.copied_with_min_capacity(DEFAULT_CAPACITY),
        }
    }
}

impl JavaHashSet<String> {
    /// `add` for a borrowed key, under the name the scoreboard
    /// `Team::players` caller uses (`players.insert(player)`): one
    /// probe hashes the key and searches its bin once, and the owned
    /// `String` is allocated only when the key is actually inserted,
    /// so a duplicate add is allocation-free without paying a second
    /// hash and bin search for it.
    pub fn insert(&mut self, key: &str) -> bool {
        self.map.put_if_absent_with_cmp(
            java_string_hash(key),
            |stored| stored == key,
            |stored| Some(java_string_compare(key, stored)),
            |stored| java_string_compare(key, stored).then(Ordering::Less),
            || key.to_owned(),
            (),
        )
    }
    /// `contains` for a borrowed key, without allocating an owned one.
    /// Carries `String.compareTo` order, so an equal-hash tree bin
    /// descends instead of searching both subtrees. Test-only: the
    /// production borrowed probe is `insert`'s single descent, which
    /// no longer probes through here first.
    #[cfg(test)]
    fn contains_str(&self, key: &str) -> bool {
        self.map
            .get_with_cmp(
                java_string_hash(key),
                |stored| stored == key,
                |stored| Some(java_string_compare(key, stored)),
            )
            .is_some()
    }
    /// `remove` for a borrowed key, without allocating an owned one,
    /// with the same comparable-order tree descent as `insert`.
    pub fn remove_str(&mut self, key: &str) -> bool {
        self.map
            .remove_with_cmp(
                java_string_hash(key),
                |stored| stored == key,
                |stored| Some(java_string_compare(key, stored)),
            )
            .is_some()
    }
}

/// Order distinct `items` in place as a fresh `java.util.HashSet` holding
/// them (added in slice order) would iterate them. This is the sole-owner
/// form of the bucket sorts callers used to keep locally. At most
/// `TREEIFY_LEN` items never grow the 16-bucket table (threshold 12) or
/// treeify a bin (a ninth item in one bin grows the table first), so
/// their order is bucket, then insertion, and is computed on the stack
/// with no allocation — the redstone wire-update hot path. Larger slices
/// go through a real [`JavaHashSet`], tree bins included. Items must be
/// distinct, as a set's are; a duplicate panics on both paths (the large
/// path's set shrinks, the small path checks explicitly — in release too,
/// so a duplicate can never silently survive into the ordered output).
/// The small path's duplicate check is hash-gated, as the set's own
/// dedup is: equal keys share a hash (the pure-hash contract), so
/// `eq` runs only for a pair whose spread hashes already match —
/// the wire position and its six neighbours hash distinctly, so the
/// hot path pays no equality comparisons at all, where checking
/// every pair with `contains` paid one per pair.
pub fn java_hash_set_order<K: JavaKey + Copy>(items: &mut [K]) {
    if items.len() > TREEIFY_LEN {
        let mut set = JavaHashSet::default();
        // The slab is sized once for every item: `alloc` then never
        // reallocates it while the set fills (the table itself still
        // grows exactly as Java's does — pre-sizing that would change
        // treeify timing and so the order).
        set.map.nodes.reserve(items.len());
        for &item in items.iter() {
            set.add(item);
        }
        // Checked before any slot is written, so a duplicate panics
        // with `items` untouched, as collecting first did. The ordered
        // keys then copy straight from the set's iteration into the
        // slice — no intermediate `Vec` allocation and second copy
        // pass through it (`into_entries` + `copy_from_slice`).
        assert_eq!(
            set.len(),
            items.len(),
            "java_hash_set_order: duplicate item"
        );
        for (slot, ordered) in items.iter_mut().zip(set.iter()) {
            *slot = *ordered;
        }
        return;
    }
    let Some(&first) = items.first() else {
        return;
    };
    let mut order = [(0usize, 0usize); TREEIFY_LEN];
    let mut hashes = [0i32; TREEIFY_LEN];
    for (i, item) in items.iter().enumerate() {
        let hash = spread(item.java_hash());
        for (j, &previous) in hashes[..i].iter().enumerate() {
            assert!(
                previous != hash || items[j] != *item,
                "java_hash_set_order: duplicate item"
            );
        }
        hashes[i] = hash;
        // Insertion-sort each entry into `order[..i]` as it is built:
        // at most `TREEIFY_LEN` entries, so the shifts are bounded by
        // seven tuple copies, where `sort_unstable` on the finished
        // slice pays its generic introsort setup and branching on
        // every call — the redstone wire-update hot path calls this
        // with seven items. The `(bucket, i)` key keeps same-bucket
        // entries in insertion order, exactly as the sort did: a new
        // entry's `i` is the largest so far, so it never shifts past
        // an earlier entry of its own bucket.
        let entry = (hash as u32 as usize & (DEFAULT_CAPACITY - 1), i);
        let mut pos = i;
        while pos > 0 && order[pos - 1] > entry {
            order[pos] = order[pos - 1];
            pos -= 1;
        }
        order[pos] = entry;
    }
    let mut source = [first; TREEIFY_LEN];
    source[..items.len()].copy_from_slice(items);
    for (slot, &(_, i)) in items.iter_mut().zip(&order) {
        *slot = source[i];
    }
}

/// One tree bin's red-black tree, as in CLRS chapter 13. NIL plays the sentinel `T.nil`: it
/// reads black, and `nil_parent` is the `T.nil.p` that RB-DELETE sets for RB-DELETE-FIXUP.
struct Tree<'a> {
    links: &'a mut [Links],
    root: u32,
    nil_parent: u32,
}

impl Tree<'_> {
    fn at(&mut self, x: u32) -> &mut Links {
        &mut self.links[x as usize]
    }
    fn left(&self, x: u32) -> u32 {
        self.links[x as usize].left
    }
    fn right(&self, x: u32) -> u32 {
        self.links[x as usize].right
    }
    fn parent(&self, x: u32) -> u32 {
        if x == NIL {
            self.nil_parent
        } else {
            self.links[x as usize].parent
        }
    }
    fn set_parent(&mut self, x: u32, parent: u32) {
        if x == NIL {
            self.nil_parent = parent;
        } else {
            self.at(x).parent = parent;
        }
    }
    fn is_red(&self, x: u32) -> bool {
        x != NIL && self.links[x as usize].red
    }
    fn set_red(&mut self, x: u32, red: bool) {
        if x != NIL {
            self.at(x).red = red;
        }
    }
    /// Points `parent`'s link to its child `old` (the root's link when `parent` is NIL) at `new`.
    fn replace_child(&mut self, parent: u32, old: u32, new: u32) {
        if parent == NIL {
            self.root = new;
        } else if self.left(parent) == old {
            self.at(parent).left = new;
        } else {
            self.at(parent).right = new;
        }
    }
    /// LEFT-ROTATE (CLRS 13.2).
    fn rotate_left(&mut self, x: u32) {
        let y = self.right(x);
        let beta = self.left(y);
        self.at(x).right = beta;
        if beta != NIL {
            self.at(beta).parent = x;
        }
        let parent = self.parent(x);
        self.at(y).parent = parent;
        self.replace_child(parent, x, y);
        self.at(y).left = x;
        self.at(x).parent = y;
    }
    /// RIGHT-ROTATE: LEFT-ROTATE with left and right exchanged.
    fn rotate_right(&mut self, x: u32) {
        let y = self.left(x);
        let beta = self.right(y);
        self.at(x).left = beta;
        if beta != NIL {
            self.at(beta).parent = x;
        }
        let parent = self.parent(x);
        self.at(y).parent = parent;
        self.replace_child(parent, x, y);
        self.at(y).right = x;
        self.at(x).parent = y;
    }
    /// RB-INSERT-FIXUP (CLRS 13.3) for the red node `z` just attached.
    fn insert_fixup(&mut self, mut z: u32) {
        while self.is_red(self.parent(z)) {
            let zp = self.parent(z);
            let zpp = self.parent(zp);
            if zp == self.left(zpp) {
                let y = self.right(zpp);
                if self.is_red(y) {
                    self.set_red(zp, false);
                    self.set_red(y, false);
                    self.set_red(zpp, true);
                    z = zpp;
                } else {
                    if z == self.right(zp) {
                        z = zp;
                        self.rotate_left(z);
                    }
                    let zp = self.parent(z);
                    let zpp = self.parent(zp);
                    self.set_red(zp, false);
                    self.set_red(zpp, true);
                    self.rotate_right(zpp);
                }
            } else {
                let y = self.left(zpp);
                if self.is_red(y) {
                    self.set_red(zp, false);
                    self.set_red(y, false);
                    self.set_red(zpp, true);
                    z = zpp;
                } else {
                    if z == self.left(zp) {
                        z = zp;
                        self.rotate_right(z);
                    }
                    let zp = self.parent(z);
                    let zpp = self.parent(zp);
                    self.set_red(zp, false);
                    self.set_red(zpp, true);
                    self.rotate_left(zpp);
                }
            }
        }
        let root = self.root;
        self.set_red(root, false);
    }
    /// RB-TRANSPLANT (CLRS 13.4): `v` takes `u`'s place under `u`'s parent.
    fn transplant(&mut self, u: u32, v: u32) {
        let parent = self.parent(u);
        self.replace_child(parent, u, v);
        self.set_parent(v, parent);
    }
    /// RB-DELETE (CLRS 13.4, third edition). A node with two children is replaced by its
    /// successor, which takes its color.
    fn delete(&mut self, z: u32) {
        let mut removed_red = self.is_red(z);
        let x = if self.left(z) == NIL {
            let x = self.right(z);
            self.transplant(z, x);
            x
        } else if self.right(z) == NIL {
            let x = self.left(z);
            self.transplant(z, x);
            x
        } else {
            let mut y = self.right(z);
            while self.left(y) != NIL {
                y = self.left(y);
            }
            removed_red = self.is_red(y);
            let x = self.right(y);
            if self.parent(y) == z {
                self.set_parent(x, y);
            } else {
                self.transplant(y, x);
                let right = self.right(z);
                self.at(y).right = right;
                self.at(right).parent = y;
            }
            self.transplant(z, y);
            let left = self.left(z);
            self.at(y).left = left;
            self.at(left).parent = y;
            let red = self.is_red(z);
            self.at(y).red = red;
            x
        };
        if !removed_red {
            self.delete_fixup(x);
        }
    }
    /// RB-DELETE-FIXUP (CLRS 13.4).
    fn delete_fixup(&mut self, mut x: u32) {
        while x != self.root && !self.is_red(x) {
            let parent = self.parent(x);
            if x == self.left(parent) {
                let mut w = self.right(parent);
                if self.is_red(w) {
                    self.set_red(w, false);
                    self.set_red(parent, true);
                    self.rotate_left(parent);
                    w = self.right(self.parent(x));
                }
                if !self.is_red(self.left(w)) && !self.is_red(self.right(w)) {
                    self.set_red(w, true);
                    x = self.parent(x);
                } else {
                    if !self.is_red(self.right(w)) {
                        let inner = self.left(w);
                        self.set_red(inner, false);
                        self.set_red(w, true);
                        self.rotate_right(w);
                        w = self.right(self.parent(x));
                    }
                    let parent = self.parent(x);
                    let red = self.is_red(parent);
                    self.set_red(w, red);
                    self.set_red(parent, false);
                    let outer = self.right(w);
                    self.set_red(outer, false);
                    self.rotate_left(parent);
                    x = self.root;
                }
            } else {
                let mut w = self.left(parent);
                if self.is_red(w) {
                    self.set_red(w, false);
                    self.set_red(parent, true);
                    self.rotate_right(parent);
                    w = self.left(self.parent(x));
                }
                if !self.is_red(self.right(w)) && !self.is_red(self.left(w)) {
                    self.set_red(w, true);
                    x = self.parent(x);
                } else {
                    if !self.is_red(self.left(w)) {
                        let inner = self.right(w);
                        self.set_red(inner, false);
                        self.set_red(w, true);
                        self.rotate_left(w);
                        w = self.left(self.parent(x));
                    }
                    let parent = self.parent(x);
                    let red = self.is_red(parent);
                    self.set_red(w, red);
                    self.set_red(parent, false);
                    let outer = self.left(w);
                    self.set_red(outer, false);
                    self.rotate_right(parent);
                    x = self.root;
                }
            }
        }
        self.set_red(x, false);
    }
}

#[cfg(test)]
mod tests {
    // Every expected order below was printed by java.util.HashMap on OpenJDK 25.0.4.1, from a
    // small Java program kept outside the repository. Its keys are the java_hash_map harness's:
    // `record Key(int id, int hash) implements Comparable<Key>`, whose hashCode() returns `hash`
    // and whose compareTo orders by `id`; each value is its key's id unless a test says otherwise.
    // Orders list the ids of `map.entrySet()` in iteration order. Each test names the steps.
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Key {
        id: u32,
        hash: i32,
    }
    impl JavaKey for Key {
        fn java_hash(&self) -> i32 {
            self.hash
        }
        fn comparable_compare(&self, other: &Self) -> Option<Ordering> {
            Some(self.id.cmp(&other.id))
        }
        fn tie_break(&self, other: &Self) -> Ordering {
            self.id.cmp(&other.id)
        }
    }
    fn key(id: u32, hash: i32) -> Key {
        Key { id, hash }
    }
    /// Ids 3 and up share bucket 0 of tables up to 64 buckets: hash (id - 3) * 64.
    fn collider(id: u32) -> Key {
        key(id, (id as i32 - 3) * 64)
    }
    fn order(map: &JavaHashMap<Key, u32>) -> Vec<u32> {
        map.entries().map(|(k, _)| k.id).collect()
    }
    fn next(
        map: &JavaHashMap<Key, u32>,
        cursor: &mut Cursor,
    ) -> Result<Option<(u32, u32)>, CursorError> {
        map.next_entry(cursor)
            .map(|entry| entry.map(|(k, v)| (k.id, *v)))
    }
    /// Java: `new HashMap<>()`, put ids 0, 1, 2 with hashes 17, 2, 33, then ids 3..=13 (colliders).
    fn colliders() -> JavaHashMap<Key, u32> {
        let mut map = JavaHashMap::default();
        for (id, hash) in [(0, 17), (1, 2), (2, 33)] {
            map.put(key(id, hash), id);
        }
        for id in 3..=13 {
            map.put(collider(id), id);
        }
        map
    }

    /// Java: ids 0..=12 with hashes 1, 17, 33, 49, 0, 16, 2, 18, 34, 3, 35, 4, 20, put into
    /// `new HashMap<>()` in the order 5, 1, 4, 0, 7, 3, 6, 2, 12, 8, 10, 9, 11.
    #[test]
    fn thirteenth_key_doubles_the_table_and_halves_keep_their_order() {
        const HASHES: [i32; 13] = [1, 17, 33, 49, 0, 16, 2, 18, 34, 3, 35, 4, 20];
        let mut map = JavaHashMap::default();
        for id in [5, 1, 4, 0, 7, 3, 6, 2, 12, 8, 10, 9] {
            map.put(key(id, HASHES[id as usize]), id);
        }
        assert_eq!(order(&map), [5, 4, 1, 0, 3, 2, 7, 6, 8, 10, 9, 12]);
        map.put(key(11, 4), 11);
        assert_eq!(order(&map), [4, 0, 2, 6, 8, 10, 9, 11, 5, 1, 3, 7, 12]);
    }

    /// Java: the steps of `colliders`, printing the order after each put of ids 10..=13.
    #[test]
    fn crowded_bin_grows_a_small_table_and_becomes_a_tree_at_64() {
        let mut map = JavaHashMap::default();
        for (id, hash) in [(0, 17), (1, 2), (2, 33)] {
            map.put(key(id, hash), id);
        }
        for id in 3..=10 {
            map.put(collider(id), id);
        }
        // 16 buckets: the eight colliders of bucket 0, then 0 and 2 (bucket 1), then 1.
        assert_eq!(order(&map), [3, 4, 5, 6, 7, 8, 9, 10, 0, 2, 1]);
        // The ninth collider doubles the table instead of making a tree: 0 moves to bucket 17.
        map.put(collider(11), 11);
        assert_eq!(order(&map), [3, 4, 5, 6, 7, 8, 9, 10, 11, 2, 1, 0]);
        // The tenth doubles it again: 2 moves to bucket 33.
        map.put(collider(12), 12);
        assert_eq!(order(&map), [3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 1, 0, 2]);
        // The eleventh makes a tree bin; its root, 6, moves to the front of the list.
        map.put(collider(13), 13);
        assert_eq!(order(&map), [6, 3, 4, 5, 7, 8, 9, 10, 11, 12, 13, 1, 0, 2]);
    }

    /// Java: `colliders`, then put id 14 with hash 320, the hash of id 8.
    #[test]
    fn new_key_in_a_tree_bin_follows_its_tree_parent() {
        let mut map = colliders();
        map.put(key(14, 320), 14);
        assert_eq!(
            order(&map),
            [6, 3, 4, 5, 7, 8, 9, 14, 10, 11, 12, 13, 1, 0, 2]
        );
    }

    /// Java: `colliders`, then ids 14 and 15, both with hash 0, the hash of
    /// id 3. `putTreeVal` descends by ordering at an equal hash (no
    /// missing-child shortcut): 14 hangs right of the leaf 3 and joins the
    /// list after it; 15 then descends past 14, hangs from it, and lists
    /// after 14.
    #[test]
    fn equal_hash_tree_put_descends_by_ordering() {
        let mut map = colliders();
        map.put(key(14, 0), 14);
        assert_eq!(
            order(&map),
            [6, 3, 14, 4, 5, 7, 8, 9, 10, 11, 12, 13, 1, 0, 2]
        );
        map.put(key(15, 0), 15);
        assert_eq!(
            order(&map),
            [6, 3, 14, 15, 4, 5, 7, 8, 9, 10, 11, 12, 13, 1, 0, 2]
        );
        // Both equal-hash keys stay findable/removable.
        assert_eq!(map.get(&key(14, 0)), Some(&14));
        assert_eq!(map.remove(&key(15, 0)), Some(15));
        assert_eq!(map.get(&key(14, 0)), Some(&14));
    }

    /// Java: `colliders`; remove id 6; put id 15 with hash 704; remove ids 3, 4, 5, 7, 8; put id
    /// 16 with hash 384, the hash of id 9.
    #[test]
    fn map_removal_moves_the_new_root_first_then_untreeifies_a_small_tree() {
        let mut map = colliders();
        // The removed root's successor, 7, becomes the root and moves to the front.
        assert_eq!(map.remove(&collider(6)), Some(6));
        assert_eq!(order(&map), [7, 3, 4, 5, 8, 9, 10, 11, 12, 13, 1, 0, 2]);
        map.put(key(15, 704), 15);
        assert_eq!(order(&map), [7, 3, 4, 5, 8, 9, 10, 11, 12, 13, 15, 1, 0, 2]);
        let expected: [(u32, &[u32]); 5] = [
            (3, &[10, 7, 4, 5, 8, 9, 11, 12, 13, 15, 1, 0, 2]),
            (4, &[10, 7, 5, 8, 9, 11, 12, 13, 15, 1, 0, 2]),
            (5, &[10, 7, 8, 9, 11, 12, 13, 15, 1, 0, 2]),
            (7, &[10, 8, 9, 11, 12, 13, 15, 1, 0, 2]),
            (8, &[10, 9, 11, 12, 13, 15, 1, 0, 2]),
        ];
        for (id, after) in expected {
            assert_eq!(map.remove(&collider(id)), Some(id));
            assert_eq!(order(&map), after, "after removing {id}");
        }
        // Removing 8 left a plain bin: the new key goes last, not after 9 as in a tree.
        map.put(key(16, 384), 16);
        assert_eq!(order(&map), [10, 9, 11, 12, 13, 15, 16, 1, 0, 2]);
    }

    /// Java: `colliders`; its entry set's iterator: next() (id 6) and remove(); put id 15 with
    /// hash 704. Then a new `colliders` whose iterator removes the first eight entries; put id 18
    /// with hash 512, the hash of id 11.
    #[test]
    fn cursor_removal_keeps_the_list_order_and_the_tree() {
        let mut map = colliders();
        let mut cursor = map.cursor();
        assert_eq!(next(&map, &mut cursor), Ok(Some((6, 6))));
        assert_eq!(map.remove_current(&mut cursor), Ok(()));
        assert_eq!(order(&map), [3, 4, 5, 7, 8, 9, 10, 11, 12, 13, 1, 0, 2]);
        // The next tree insertion moves the root left by the removal, 7, to the front.
        map.put(key(15, 704), 15);
        assert_eq!(order(&map), [7, 3, 4, 5, 8, 9, 10, 11, 12, 13, 15, 1, 0, 2]);

        let mut map = colliders();
        let mut cursor = map.cursor();
        for _ in 0..8 {
            assert!(matches!(next(&map, &mut cursor), Ok(Some(_))));
            assert_eq!(map.remove_current(&mut cursor), Ok(()));
        }
        assert_eq!(order(&map), [11, 12, 13, 1, 0, 2]);
        // Three nodes, still a tree bin: 18 goes after its tree parent 11, then root 12 moves first.
        map.put(key(18, 512), 18);
        assert_eq!(order(&map), [12, 11, 18, 13, 1, 0, 2]);
    }

    /// Java: the 13 puts of the doubling test, remove id 9, `new HashMap<>(map)`, then put id 9
    /// (hash 3) into the copy. And a map holding id 0 (hash 1), copied, then given ids 1, 2, 3
    /// with hashes 3, 5, 7.
    #[test]
    fn copy_is_sized_for_its_entries_and_refilled_in_source_order() {
        const HASHES: [i32; 13] = [1, 17, 33, 49, 0, 16, 2, 18, 34, 3, 35, 4, 20];
        let mut map = JavaHashMap::default();
        for id in [5, 1, 4, 0, 7, 3, 6, 2, 12, 8, 10, 9, 11] {
            map.put(key(id, HASHES[id as usize]), id);
        }
        // 13 entries need 32 buckets, as the source has: the copy keeps its order.
        assert_eq!(order(&map.copied()), order(&map));
        map.remove(&key(9, 3));
        assert_eq!(order(&map), [4, 0, 2, 6, 8, 10, 11, 5, 1, 3, 7, 12]);
        // 12 entries pre-size to tableSizeFor(12 / 0.75 + 1) = 32 buckets, not 16:
        // the copy keeps the source order instead of re-bucketing into 16.
        let mut copy = map.copied();
        assert_eq!(order(&copy), [4, 0, 2, 6, 8, 10, 11, 5, 1, 3, 7, 12]);
        copy.put(key(9, 3), 9);
        assert_eq!(order(&copy), [4, 0, 2, 6, 8, 10, 9, 11, 5, 1, 3, 7, 12]);

        let mut one = JavaHashMap::default();
        one.put(key(0, 1), 0);
        // Two buckets (threshold 1), then four (threshold 3), then eight.
        let mut copy = one.copied();
        let expected: [&[u32]; 3] = [&[0, 1], &[0, 2, 1], &[0, 1, 2, 3]];
        for (id, after) in (1..=3).zip(expected) {
            copy.put(key(id, id as i32 * 2 + 1), id);
            assert_eq!(order(&copy), after, "after putting {id}");
        }
        assert_eq!(JavaHashMap::<Key, u32>::default().copied().len(), 0);
    }

    #[test]
    fn copied_refill_reuses_stored_hashes_without_rehashing_keys() {
        // The source node already stores each key's spread hash, so the
        // `new HashMap(source)` refill must not fold every key's hash
        // again (a full `String.hashCode` pass per entry for the
        // production string keys): under the pure-hash contract the
        // stored hash is exactly what `put` would recompute, so bucket
        // placement, tree descents and order are unchanged.
        #[derive(Clone)]
        struct HashCountKey {
            id: u32,
            hash: i32,
            calls: std::rc::Rc<std::cell::Cell<usize>>,
        }
        impl PartialEq for HashCountKey {
            fn eq(&self, other: &Self) -> bool {
                self.id == other.id && self.hash == other.hash
            }
        }
        impl Eq for HashCountKey {}
        impl JavaKey for HashCountKey {
            fn java_hash(&self) -> i32 {
                self.calls.set(self.calls.get() + 1);
                self.hash
            }
            fn comparable_compare(&self, other: &Self) -> Option<Ordering> {
                Some(self.id.cmp(&other.id))
            }
            fn tie_break(&self, other: &Self) -> Ordering {
                self.id.cmp(&other.id).then(Ordering::Less)
            }
        }
        let calls = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let key = |id: u32, hash: i32| HashCountKey {
            id,
            hash,
            calls: calls.clone(),
        };
        // The `colliders` shape: a tree bin in the source, so the refill
        // also takes tree descents in the copy.
        let mut map = JavaHashMap::default();
        for (id, hash) in [(0, 17), (1, 2), (2, 33)] {
            map.put(key(id, hash), id);
        }
        for id in 3..=13 {
            map.put(key(id, (id as i32 - 3) * 64), id);
        }
        calls.set(0);
        let copy = map.copied();
        assert_eq!(calls.get(), 0, "copied refill rehashed its keys");
        assert_eq!(copy.len(), 14);
        let mut ids: Vec<u32> = copy.entries().map(|(k, _)| k.id).collect();
        ids.sort_unstable();
        assert_eq!(ids, (0..=13).collect::<Vec<_>>());
        // Every entry landed where a probe by its real hash looks.
        for (id, hash) in [(0, 17), (1, 2), (2, 33)] {
            assert_eq!(copy.get(&key(id, hash)), Some(&id));
        }
        for id in 3..=13 {
            assert_eq!(copy.get(&key(id, (id as i32 - 3) * 64)), Some(&id));
        }
        // The set copy (`new HashSet(source)`, same refill) likewise.
        let mut set = JavaHashSet::default();
        for id in 0..14 {
            assert!(set.add(key(id, id as i32 * 64)));
        }
        calls.set(0);
        let set_copy = set.copied();
        assert_eq!(calls.get(), 0, "set copied refill rehashed its keys");
        assert_eq!(set_copy.len(), 14);
    }

    #[test]
    fn entries_reports_exact_remaining_and_stays_fused() {
        let map = colliders();
        let mut entries = map.entries();
        assert_eq!(entries.len(), map.len());
        assert_eq!(entries.size_hint(), (map.len(), Some(map.len())));
        assert_eq!(entries.next().map(|(k, _)| k.id), Some(6));
        assert_eq!(entries.len(), map.len() - 1);
        assert_eq!(entries.by_ref().count(), map.len() - 1);
        assert_eq!(entries.len(), 0);
        assert_eq!(entries.next(), None);
        assert_eq!(entries.next(), None);

        let empty = JavaHashMap::<Key, u32>::default();
        let mut entries = empty.entries();
        assert_eq!(entries.len(), 0);
        assert_eq!(entries.next(), None);
    }

    /// Java: put ids 0 and 1 (hashes 1, 2); iterator A: remove(); put id 2 (hash 3); A: remove(),
    /// next(), hasNext(). Iterator B: next(); put id 1 with value 10; remove a missing key; next(),
    /// remove(), remove(), next(), hasNext(), next(), remove(). Iterator C: next(); put id 3
    /// (hash 4); remove(). An empty map's iterator: hasNext(), clear(), next(), remove().
    #[test]
    fn cursor_errors_come_in_java_order() {
        use CursorError::{ConcurrentModification, NoCurrentEntry, WrongMap};
        let mut map = JavaHashMap::default();
        map.put(key(0, 1), 0);
        map.put(key(1, 2), 1);
        let mut a = map.cursor();
        assert_eq!(map.remove_current(&mut a), Err(NoCurrentEntry));
        map.put(key(2, 3), 2);
        assert_eq!(map.remove_current(&mut a), Err(NoCurrentEntry));
        assert_eq!(next(&map, &mut a), Err(ConcurrentModification));
        assert!(a.has_next());

        let mut b = map.cursor();
        assert_eq!(next(&map, &mut b), Ok(Some((0, 0))));
        assert_eq!(map.put(key(1, 2), 10), Some(1));
        assert_eq!(map.remove(&key(9, 9)), None);
        assert_eq!(next(&map, &mut b), Ok(Some((1, 10))));
        assert_eq!(map.remove_current(&mut b), Ok(()));
        assert_eq!(map.remove_current(&mut b), Err(NoCurrentEntry));
        assert_eq!(next(&map, &mut b), Ok(Some((2, 2))));
        assert!(!b.has_next());
        assert_eq!(next(&map, &mut b), Ok(None));
        assert_eq!(map.remove_current(&mut b), Ok(()));
        assert_eq!(order(&map), [0]);

        let mut c = map.cursor();
        assert_eq!(next(&map, &mut c), Ok(Some((0, 0))));
        map.put(key(3, 4), 3);
        assert_eq!(map.remove_current(&mut c), Err(ConcurrentModification));

        let mut empty = JavaHashMap::default();
        let mut d = empty.cursor();
        assert!(!d.has_next());
        empty.clear();
        assert_eq!(next(&empty, &mut d), Err(ConcurrentModification));
        assert_eq!(empty.remove_current(&mut d), Err(NoCurrentEntry));
        // Not a Java case: a cursor handed to another map.
        assert_eq!(next(&map, &mut d), Err(WrongMap));
        assert_eq!(map.remove_current(&mut d), Err(WrongMap));
    }
    #[test]
    fn arc_str_keys_hash_compare_and_probe_borrowed() {
        // Java String.hashCode: "Aa" and "BB" collide at 2112.
        assert_eq!(java_string_hash("Aa"), 2112);
        assert_eq!(java_string_hash("BB"), 2112);
        assert_eq!(java_string_hash(""), 0);
        // Raw-unit form: same hash, unpaired surrogates included.
        assert_eq!(java_string_hash_utf16("Aa".encode_utf16()), 2112);
        assert_eq!(
            java_string_hash_utf16([0xD800, 0xDC00]),
            java_string_hash("\u{10000}")
        );
        assert_eq!(java_string_hash_utf16([0xD800]), 0xD800);
        assert_eq!(java_string_hash_utf16([] as [u16; 0]), 0);
        // compareTo is UTF-16 order: U+10000 (surrogate D800) < U+E000.
        assert_eq!(
            java_string_compare("\u{10000}", "\u{e000}"),
            Ordering::Less
        );
        let mut map: JavaHashMap<Arc<str>, u32> = JavaHashMap::default();
        for (i, name) in [
            "minecraft:ender_pearl",
            "minecraft:chorus_fruit",
            "minecraft:shield",
            "minecraft:goat_horn",
            "minecraft:wind_charge",
        ]
        .iter()
        .enumerate()
        {
            map.put(Arc::from(*name), i as u32);
        }
        // Java bucket order (capacity 16): ender_pearl/wind_charge bucket 0
        // (insertion order), shield 2, chorus_fruit 9, goat_horn 10.
        let names: Vec<&str> = map.entries().map(|(k, _)| &**k).collect();
        assert_eq!(
            names,
            [
                "minecraft:ender_pearl",
                "minecraft:wind_charge",
                "minecraft:shield",
                "minecraft:chorus_fruit",
                "minecraft:goat_horn",
            ]
        );
        // Borrowed probe/removal allocate no owned key.
        assert_eq!(
            map.get_with(java_string_hash("minecraft:shield"), |k| &**k
                == "minecraft:shield"),
            Some(&2)
        );
        assert_eq!(
            map.remove_with(java_string_hash("minecraft:shield"), |k| &**k
                == "minecraft:shield"),
            Some(2)
        );
        assert_eq!(map.len(), 4);
        // Clone is an exact copy: same order, independent storage.
        let copy = map.clone();
        assert_eq!(
            copy.entries().map(|(k, _)| &**k).collect::<Vec<_>>(),
            map.entries().map(|(k, _)| &**k).collect::<Vec<_>>()
        );
    }

    #[test]
    fn ascii_fast_paths_match_the_utf16_reference_exactly() {
        // The ASCII byte paths in `java_string_hash`/`java_string_compare`
        // must be indistinguishable from the UTF-16 definitions they
        // shortcut, including where the shortcut must NOT fire: a
        // supplementary character sorts below U+E000 by surrogate, the
        // opposite of UTF-8 byte order, so a byte compare leaking onto
        // non-ASCII input would flip that pair.
        let reference_hash = |s: &str| {
            s.encode_utf16()
                .fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
        };
        let strings = [
            "",
            "a",
            "Aa",
            "BB",
            "minecraft:ender_pearl",
            "minecraft:netherite_chestplate",
            // Long ASCII: crosses any vectorised `is_ascii` chunking and
            // wraps the i32 accumulator many times.
            "minecraft:abcdefghijklmnopqrstuvwxyz0123456789_abcdefghijklmnopqrstuvwxyz",
            "héllo",
            "minecraft:é",
            "\u{e000}",
            "\u{10000}",
            "\u{10ffff}z",
            "z\u{10000}",
            "Steve",
            "steve",
            // Single-pass compare boundaries: an ASCII difference
            // before any non-ASCII byte decides alone, an equal
            // non-ASCII prefix forces the UTF-16 path for what
            // follows, a difference on/after an 8-byte word edge,
            // and a prefix whose tail is non-ASCII.
            "a\u{10000}",
            "b\u{e000}",
            "é\u{10000}",
            "é\u{e000}",
            "abcdefgh\u{10000}",
            "abcdefghi\u{e000}",
            "abcdefgh",
            "ab",
            "ab\u{10000}",
        ];
        for s in strings {
            assert_eq!(java_string_hash(s), reference_hash(s), "hash of {s:?}");
        }
        for a in strings {
            for b in strings {
                assert_eq!(
                    java_string_compare(a, b),
                    a.encode_utf16().cmp(b.encode_utf16()),
                    "compare {a:?} vs {b:?}"
                );
            }
        }
        // The pair a leaked byte compare would flip, stated outright.
        assert_eq!(
            java_string_compare("\u{10000}", "\u{e000}"),
            Ordering::Less
        );
        assert_eq!(
            java_string_compare("\u{e000}", "\u{10000}"),
            Ordering::Greater
        );
        // Prefix rule on the byte path.
        assert_eq!(
            java_string_compare("minecraft:shield", "minecraft:shield"),
            Ordering::Equal
        );
        assert_eq!(
            java_string_compare("minecraft:shiel", "minecraft:shield"),
            Ordering::Less
        );
    }

    #[test]
    fn chunked_ascii_hash_matches_utf16_reference_at_every_boundary() {
        // `java_string_hash` folds ASCII eight (then four) bytes at a time and
        // falls back to the UTF-16 fold at the first non-ASCII byte:
        // every length (chunk/remainder boundary) and every position
        // a non-ASCII character can first appear (inside a chunk, on
        // a chunk edge, in the remainder) must still give the exact
        // `String.hashCode`, including where the partial ASCII fold
        // is discarded.
        let reference = |s: &str| {
            s.encode_utf16()
                .fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
        };
        // Deterministic varied ASCII, long enough to wrap i32 many times.
        let ascii: String = (0..130u8)
            .map(|i| char::from(b'!' + i.wrapping_mul(37) % 90))
            .collect();
        for len in 0..=ascii.len() {
            let s = &ascii[..len];
            assert_eq!(java_string_hash(s), reference(s), "ascii len {len}");
        }
        for pos in 0..=40usize {
            for tail in ["é", "\u{e000}", "\u{10000}", "éabc", "a\u{10000}z"] {
                let s = format!("{}{tail}{}", &ascii[..pos], &ascii[pos..pos + 9]);
                assert_eq!(
                    java_string_hash(&s),
                    reference(&s),
                    "non-ascii at {pos} tail {tail:?}"
                );
            }
        }
    }

    #[test]
    fn into_entries_drains_in_entries_order_with_replacement_in_place() {
        // Tree-bin map: owned drain matches the borrowed order exactly.
        let map = colliders();
        let borrowed: Vec<(u32, u32)> = map.entries().map(|(k, v)| (k.id, *v)).collect();
        let drained: Vec<(u32, u32)> = map
            .into_entries()
            .into_iter()
            .map(|(k, v)| (k.id, v))
            .collect();
        assert_eq!(drained, borrowed);
        // A repeated put replaces the value at the first key's position
        // (Java HashMap), it does not append a second entry.
        let mut map: JavaHashMap<String, u32> = JavaHashMap::default();
        map.put("minecraft:shield".to_owned(), 1);
        map.put("minecraft:ender_pearl".to_owned(), 2);
        assert_eq!(map.put("minecraft:shield".to_owned(), 3), Some(1));
        let drained = map.into_entries();
        assert_eq!(drained.len(), 2);
        assert_eq!(
            drained
                .iter()
                .find(|(k, _)| k == "minecraft:shield")
                .map(|(_, v)| *v),
            Some(3)
        );
        assert!(JavaHashMap::<String, u32>::default()
            .into_entries()
            .is_empty());
    }

    #[test]
    fn drain_after_removals_keeps_order_in_one_exactly_sized_vec() {
        // Regression for the single-pass drain: removals leave free slab
        // slots and sparse buckets, and each successor must be read
        // before its node is taken (taking first would lose the chain
        // and panic on the emptied slot). The output Vec is sized once
        // for exactly the live entries — no intermediate index list.
        let mut map = colliders();
        for removed in [collider(3), collider(7), key(0, 17)] {
            assert!(map.remove(&removed).is_some());
        }
        let borrowed: Vec<(u32, u32)> = map.entries().map(|(k, v)| (k.id, *v)).collect();
        let drained: Vec<(Key, u32)> = map.into_entries();
        assert_eq!(drained.capacity(), drained.len());
        assert_eq!(
            drained.iter().map(|(k, v)| (k.id, *v)).collect::<Vec<_>>(),
            borrowed
        );
        // The set drain takes the same path: no `Vec<(K, ())>` round-trip.
        let mut set = JavaHashSet::default();
        for id in 0..=13 {
            set.add(collider(id));
        }
        assert!(set.remove(&collider(7)));
        let ids: Vec<u32> = set.iter().map(|k| k.id).collect();
        let drained = set.into_entries();
        assert_eq!(drained.capacity(), drained.len());
        assert_eq!(drained.iter().map(|k| k.id).collect::<Vec<_>>(), ids);
    }

    /// Java: 20 keys with hashes id*128 (bucket 0 at every capacity up to
    /// 128) put in the order below, then ids 101..=129 with hashes 1..=29.
    /// The 49th entry doubles the 64-bucket table; the tree bin lands
    /// entirely in the low half, and `TreeNode.split` keeps the already
    /// treeified bin as is: the old root (7) stays at the front and the
    /// list keeps its old order.
    #[test]
    fn resize_keeps_a_tree_bin_that_lands_in_one_half() {
        let mut map = JavaHashMap::default();
        for id in [
            17, 15, 11, 18, 7, 6, 19, 3, 14, 0, 9, 5, 16, 8, 13, 2, 1, 12, 4, 10,
        ] {
            map.put(key(id, id as i32 * 128), id);
        }
        assert_eq!(
            order(&map),
            [7, 15, 17, 16, 11, 18, 6, 5, 4, 19, 3, 14, 13, 12, 0, 2, 1, 9, 10, 8]
        );
        for id in 101..=129 {
            map.put(key(id, id as i32 - 100), id);
        }
        let mut expected = vec![
            7, 15, 17, 16, 11, 18, 6, 5, 4, 19, 3, 14, 13, 12, 0, 2, 1, 9, 10, 8,
        ];
        expected.extend(101..=129);
        assert_eq!(order(&map), expected);
    }

    #[test]
    fn reused_slot_drops_the_removed_tree_nodes_links() {
        // Tree bin (colliders), remove a linked node, then insert a key
        // into a plain bucket: it reuses the freed slot and must not
        // inherit the removed node's red-black links.
        let mut map = colliders();
        assert_eq!(map.remove(&collider(6)), Some(6));
        map.put(key(20, 5), 20);
        let reused = map
            .nodes
            .iter()
            .position(|node| node.as_ref().is_some_and(|node| node.key.id == 20))
            .expect("inserted node");
        let links = map.links[reused];
        assert_eq!((links.parent, links.left, links.right, links.red), (NIL, NIL, NIL, false));
        assert_eq!(map.get(&key(20, 5)), Some(&20));
    }

    /// Java: `colliders`, iterator-remove the first ten entries (bucket 0
    /// keeps only id 13, still a tree bin — iterator removal never
    /// untreeifies), then put ids 100..=144 with hashes 100..=144 so the
    /// 49th entry doubles the table to 128 buckets. Id 128 tree-joins
    /// bucket 0 during the fill, so at the resize that bin has two nodes
    /// and `TreeNode.split` untreeifies its low half (at most
    /// UNTREEIFY_LEN nodes): ids 200 (hash 512) and 201 (hash 384), both
    /// bucket 0 at 128 buckets, append after 13 in insertion order; a
    /// surviving tree root would rotate 200 to the front on the second put.
    #[test]
    fn resize_split_untreeifies_a_small_tree_bin_half() {
        let mut map = colliders();
        let mut cursor = map.cursor();
        for _ in 0..10 {
            assert!(matches!(next(&map, &mut cursor), Ok(Some(_))));
            assert_eq!(map.remove_current(&mut cursor), Ok(()));
        }
        assert_eq!(order(&map), [13, 1, 0, 2]);
        for id in 100..=144 {
            map.put(key(id, id as i32), id);
        }
        assert_eq!(map.buckets.len(), 128);
        assert_eq!(map.buckets[0].root, NIL);
        map.put(key(200, 512), 200);
        map.put(key(201, 384), 201);
        let ids = order(&map);
        // Id 128 (hash 128) already appended to bucket 0 during the fill.
        assert_eq!(&ids[..4], [13, 128, 200, 201]);
        assert_eq!(map.get(&key(13, 640)), Some(&13));
        assert_eq!(map.get(&key(200, 512)), Some(&200));
        assert_eq!(map.get(&key(201, 384)), Some(&201));
    }

    /// Java: `colliders`, iterator-remove the first ten entries (bucket 0
    /// keeps only id 13, still a tree bin), then put ids 100..=144 with
    /// hashes 200..=244 — none lands in bucket 0 — so the 49th entry
    /// doubles the table to 128 buckets with bucket 0 still holding the
    /// lone tree node. `resize` fast-paths that node (`e.next == null`)
    /// without `TreeNode.split`, so the bin stays a tree bin: id 300
    /// (hash 512) tree-joins after 13, and id 301 (hash 384) hangs from
    /// 300 and rotates it to the root, which moves to the front. A plain
    /// bin would append both, keeping 13 first.
    #[test]
    fn resize_keeps_a_lone_tree_bin_node_a_tree_bin() {
        let mut map = colliders();
        let mut cursor = map.cursor();
        for _ in 0..10 {
            assert!(matches!(next(&map, &mut cursor), Ok(Some(_))));
            assert_eq!(map.remove_current(&mut cursor), Ok(()));
        }
        assert_eq!(order(&map), [13, 1, 0, 2]);
        for id in 100..=144 {
            map.put(key(id, id as i32 + 100), id);
        }
        assert_eq!(map.buckets.len(), 128);
        assert_eq!(map.buckets[0].root, map.buckets[0].head);
        assert_ne!(map.buckets[0].root, NIL);
        map.put(key(300, 512), 300);
        assert_eq!(&order(&map)[..2], [13, 300]);
        map.put(key(301, 384), 301);
        assert_eq!(&order(&map)[..3], [300, 13, 301]);
        assert_eq!(map.get(&key(13, 640)), Some(&13));
        assert_eq!(map.get(&key(300, 512)), Some(&300));
        assert_eq!(map.get(&key(301, 384)), Some(&301));
    }

    #[test]
    fn hash_set_dedups_in_place_and_drains_in_map_order() {
        // Same steps as `colliders`, through the set: tree-bin order is
        // the backing map's, and a repeated add neither moves nor
        // duplicates the key.
        let mut set = JavaHashSet::default();
        for (id, hash) in [(0, 17), (1, 2), (2, 33)] {
            assert!(set.add(key(id, hash)));
        }
        for id in 3..=13 {
            assert!(set.add(collider(id)));
        }
        assert!(!set.add(collider(6)));
        assert_eq!(set.len(), 14);
        assert!(set.contains(&collider(6)));
        assert!(set.remove(&collider(6)));
        assert!(!set.remove(&collider(6)));
        let ids: Vec<u32> = set.iter().map(|k| k.id).collect();
        assert_eq!(ids, [7, 3, 4, 5, 8, 9, 10, 11, 12, 13, 1, 0, 2]);
        let drained: Vec<u32> = set.into_entries().into_iter().map(|k| k.id).collect();
        assert_eq!(drained, ids);
        assert!(JavaHashSet::<Key>::default().into_entries().is_empty());
    }

    #[test]
    fn hash_set_copy_keeps_the_16_bucket_floor_a_map_copy_shrinks_below() {
        // Hashes 8 and 1: at 16 buckets they iterate [1, 8] (buckets 1
        // and 8); a map copy of two entries pre-sizes to 4 buckets, where
        // hash 8 lands in bucket 0 and iterates first. `new HashSet(...)`
        // floors its backing map at 16, so the set copy keeps [1, 8].
        let mut set = JavaHashSet::default();
        assert!(set.add(key(8, 8)));
        assert!(set.add(key(1, 1)));
        let ids: Vec<u32> = set.copied().iter().map(|k| k.id).collect();
        assert_eq!(ids, [1, 8]);
        let mut map = JavaHashMap::default();
        map.put(key(8, 8), ());
        map.put(key(1, 1), ());
        assert_eq!(
            map.copied().entries().map(|(k, _)| k.id).collect::<Vec<_>>(),
            [8, 1]
        );
    }

    #[test]
    fn string_set_borrowed_ops_equality_and_retained_bytes() {
        // The scoreboard `Team::players` shape: borrowed add/contains/
        // remove, iteration in Java bucket order, duplicate add keeps
        // position, and churned-then-emptied storage stays charged.
        let mut set = JavaHashSet::<String>::default();
        assert_eq!(set.retained_bytes(), 0);
        for name in ["Steve", "Alex", "Zuri", "Steve"] {
            set.insert(name);
        }
        assert_eq!(set.len(), 3);
        assert!(set.contains_str("Alex"));
        assert!(!set.contains_str("alex"));
        assert!(!set.insert("Alex"));
        assert_eq!(set.iter().count(), 3);
        let mut same = JavaHashSet::<String>::default();
        for name in ["Zuri", "Steve", "Alex"] {
            assert!(same.insert(name));
        }
        assert_eq!(set, same, "HashSet.equals ignores insertion order");
        assert!(set.remove_str("Alex"));
        assert!(!set.remove_str("Alex"));
        assert_ne!(set, same);
        for i in 0..4000 {
            assert!(set.insert(&format!("p{i}")));
        }
        for i in 0..4000 {
            assert!(set.remove_str(&format!("p{i}")));
        }
        assert_eq!(set.len(), 2);
        assert!(set.retained_bytes() > 0);
    }

    #[test]
    fn java_hash_set_order_matches_the_set_small_and_large() {
        // The redstone shape: seven distinct keys, stack path.
        let mut small = [
            key(0, 0),
            collider(3),
            collider(4),
            key(1, 2),
            key(2, 33),
            collider(5),
            key(6, 17),
        ];
        let mut set = JavaHashSet::default();
        for &k in &small {
            set.add(k);
        }
        let want: Vec<u32> = set.iter().map(|k| k.id).collect();
        java_hash_set_order(&mut small);
        assert_eq!(small.map(|k| k.id), want.as_slice());
        // Past eight keys the real set runs, tree bin included: the
        // `colliders` insertion order drains root-first.
        let mut large: Vec<Key> = [(0, 17), (1, 2), (2, 33)]
            .into_iter()
            .map(|(id, hash)| key(id, hash))
            .chain((3..=13).map(collider))
            .collect();
        java_hash_set_order(&mut large);
        assert_eq!(
            large.iter().map(|k| k.id).collect::<Vec<_>>(),
            [6, 3, 4, 5, 7, 8, 9, 10, 11, 12, 13, 1, 0, 2]
        );
        let mut empty: [Key; 0] = [];
        java_hash_set_order(&mut empty);
    }

    #[test]
    #[should_panic(expected = "java_hash_set_order: duplicate item")]
    fn java_hash_set_order_small_path_rejects_duplicates() {
        // Release too, not just debug: the small path must not silently
        // keep a duplicate the large path would panic on.
        let mut items = [key(1, 2), key(2, 33), key(1, 2)];
        java_hash_set_order(&mut items);
    }

    #[test]
    fn java_hash_set_order_large_path_rejects_duplicates_without_touching_items() {
        // The large path writes the ordered keys straight into the
        // slice (no intermediate Vec), so its duplicate check must run
        // before the first slot is written: a duplicate past the stack
        // path's length panics with the slice exactly as passed, the
        // same observable behaviour collecting first had.
        let mut items: Vec<Key> = (0..12).map(|id| key(id, id as i32)).collect();
        items.push(key(3, 3));
        let before = items.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            java_hash_set_order(&mut items);
        }));
        assert!(result.is_err(), "large duplicate was not rejected");
        assert_eq!(items, before, "duplicate panic rewrote the slice");
    }

    #[test]
    fn java_hash_set_order_small_path_only_compares_equal_hashes() {
        // The redstone shape: the wire position and its six neighbours
        // hash distinctly, so the duplicate check must not pay an
        // equality comparison per pair (21 for seven items) — equal
        // keys share a hash, so `eq` is only owed to a hash collision,
        // exactly as the backing set's dedup decides it.
        #[derive(Clone, Copy)]
        struct EqCountKey<'a> {
            id: u32,
            hash: i32,
            calls: &'a std::cell::Cell<usize>,
        }
        impl PartialEq for EqCountKey<'_> {
            fn eq(&self, other: &Self) -> bool {
                self.calls.set(self.calls.get() + 1);
                self.id == other.id
            }
        }
        impl Eq for EqCountKey<'_> {}
        impl JavaKey for EqCountKey<'_> {
            fn java_hash(&self) -> i32 {
                self.hash
            }
            fn comparable_compare(&self, other: &Self) -> Option<Ordering> {
                Some(self.id.cmp(&other.id))
            }
            fn tie_break(&self, other: &Self) -> Ordering {
                self.id.cmp(&other.id).then(Ordering::Less)
            }
        }
        let calls = std::cell::Cell::new(0usize);
        let key = |id, hash| EqCountKey {
            id,
            hash,
            calls: &calls,
        };
        // Buckets (hash & 15): 0, 1, 2, 1, 1, 5, 9 — bucket order,
        // insertion order within bucket 1.
        let mut items = [
            key(0, 0),
            key(1, 1),
            key(2, 2),
            key(3, 33),
            key(4, 17),
            key(5, 5),
            key(6, 9),
        ];
        java_hash_set_order(&mut items);
        assert_eq!(items.map(|item| item.id), [0, 1, 3, 4, 2, 5, 6]);
        assert_eq!(calls.get(), 0, "distinct hashes paid equality checks");
        // A real hash collision still pays exactly the one comparison
        // that rules the pair distinct, and keeps insertion order.
        let mut colliding = [key(10, 42), key(11, 42), key(12, 43)];
        java_hash_set_order(&mut colliding);
        assert_eq!(colliding.map(|item| item.id), [10, 11, 12]);
        assert_eq!(calls.get(), 1, "hash collision skipped its eq check");
    }

    #[test]
    fn java_hash_set_order_small_path_insertion_sort_matches_the_set() {
        // The small path insertion-sorts `(bucket, index)` entries as
        // they are built instead of `sort_unstable`-ing the finished
        // slice: every length the stack path takes, and the shift
        // patterns that could break it — strictly descending buckets
        // (every entry shifts the whole prefix), one bucket for all
        // (no entry may shift past an earlier same-bucket entry, so
        // insertion order survives), and alternating extremes — must
        // still give exactly the real set's iteration order.
        let patterns: [&[i32]; 4] = [
            &[15, 14, 13, 12, 11, 10, 9, 8],
            &[7, 23, 39, 55, 71, 87, 103, 119],
            &[15, 0, 14, 1, 13, 2, 12, 3],
            // Buckets 3, 3, 0, 3, 15, 0, 3, 0.
            &[3, 19, 0, 35, 15, 16, 51, 32],
        ];
        for hashes in patterns {
            for len in 1..=hashes.len() {
                let mut items: Vec<Key> = hashes[..len]
                    .iter()
                    .enumerate()
                    .map(|(i, &hash)| key(i as u32, hash))
                    .collect();
                let mut set = JavaHashSet::default();
                for &item in &items {
                    set.add(item);
                }
                let want: Vec<u32> = set.iter().map(|k| k.id).collect();
                java_hash_set_order(&mut items);
                assert_eq!(
                    items.iter().map(|k| k.id).collect::<Vec<_>>(),
                    want,
                    "hashes {hashes:?} len {len}"
                );
            }
        }
    }

    /// A key whose equality/comparable calls are counted, so a test can
    /// tell a descending tree search from a whole-bin scan.
    #[derive(Clone)]
    struct CountKey {
        id: u32,
        calls: std::rc::Rc<std::cell::Cell<usize>>,
    }
    impl PartialEq for CountKey {
        fn eq(&self, other: &Self) -> bool {
            self.calls.set(self.calls.get() + 1);
            self.id == other.id
        }
    }
    impl Eq for CountKey {}
    impl JavaKey for CountKey {
        fn java_hash(&self) -> i32 {
            0
        }
        fn comparable_compare(&self, other: &Self) -> Option<Ordering> {
            self.calls.set(self.calls.get() + 1);
            Some(self.id.cmp(&other.id))
        }
        fn tie_break(&self, other: &Self) -> Ordering {
            self.id.cmp(&other.id).then(Ordering::Less)
        }
    }

    /// A key with no comparable order (`mode` 0, the portal `Record`
    /// shape) or one whose comparable order is always Equal (`mode` 1):
    /// either way an equal-hash tree search cannot descend by order and
    /// must check equality across the bin, and a tree put must still find
    /// an existing key instead of filing it twice.
    #[derive(Clone, Copy, PartialEq, Eq)]
    struct FlatKey {
        id: u32,
        mode: u32,
    }
    impl JavaKey for FlatKey {
        fn java_hash(&self) -> i32 {
            0
        }
        fn comparable_compare(&self, _other: &Self) -> Option<Ordering> {
            (self.mode == 1).then_some(Ordering::Equal)
        }
        fn tie_break(&self, other: &Self) -> Ordering {
            self.id.cmp(&other.id).then(Ordering::Less)
        }
    }

    #[test]
    fn flat_key_tree_put_finds_an_existing_key_across_the_bin() {
        for mode in [0, 1] {
            let key = |id| FlatKey { id, mode };
            let mut map = JavaHashMap::default();
            for id in 0..31 {
                assert_eq!(map.put(key(id), id), None, "mode {mode} put {id}");
            }
            assert_eq!(map.len(), 31, "mode {mode}");
            for id in 0..31 {
                assert_eq!(map.get(&key(id)), Some(&id), "mode {mode} get {id}");
            }
            // Replacement of keys filed anywhere in the bin, not just on
            // the tie-break descent path.
            for id in [0, 7, 17, 30] {
                assert_eq!(map.put(key(id), id + 100), Some(id), "mode {mode} replace {id}");
            }
            assert_eq!(map.len(), 31, "mode {mode}");
            assert_eq!(map.put(key(31), 31), None, "mode {mode}");
            assert_eq!(map.len(), 32, "mode {mode}");
            assert_eq!(map.remove(&key(17)), Some(117), "mode {mode}");
            assert_eq!(map.get(&key(17)), None, "mode {mode}");
            assert_eq!(map.entries().count(), 31, "mode {mode}");
        }
    }

    #[test]
    fn equal_hash_tree_lookup_descends_by_comparable_order() {
        // 31 keys, one hash, one tree bin (table grows to 64, then the
        // eleventh key treeifies). Java `TreeNode.find` descends by
        // comparable order at an equal hash; scanning both subtrees would
        // compare against most of the bin on every lookup/replacement.
        let calls = std::rc::Rc::new(std::cell::Cell::new(0));
        let probe = |id| CountKey {
            id,
            calls: calls.clone(),
        };
        let mut map = JavaHashMap::default();
        for id in 0..31 {
            map.put(probe(id), id);
        }
        assert_eq!(map.len(), 31);
        for id in [0, 15, 30] {
            calls.set(0);
            assert_eq!(map.get(&probe(id)), Some(&id));
            assert!(
                calls.get() <= 14,
                "get({id}) made {} key comparisons, not a tree descent",
                calls.get()
            );
        }
        // Replacement and removal take the same descending search and
        // still find the equal key in place.
        calls.set(0);
        assert_eq!(map.put(probe(30), 300), Some(30));
        assert!(calls.get() <= 14, "put replacement scanned the bin");
        assert_eq!(map.len(), 31);
        calls.set(0);
        assert_eq!(map.remove(&probe(0)), Some(0));
        assert!(calls.get() <= 14, "remove scanned the bin");
        assert_eq!(map.get(&probe(0)), None);
        assert_eq!(map.len(), 30);
    }

    #[test]
    fn equal_hash_tree_put_of_a_new_key_descends_once() {
        // The `putTreeVal` shape: one descent both rules out an existing
        // equal key and finds the parent to hang from, comparing each key
        // on the path once. Searching first (`tree_find`: equality plus
        // comparable per level) and descending again to attach
        // (comparable per level) made a new key into this bin compare
        // roughly three times per level — 24 calls for id 31 here.
        let calls = std::rc::Rc::new(std::cell::Cell::new(0));
        let probe = |id| CountKey {
            id,
            calls: calls.clone(),
        };
        let mut map = JavaHashMap::default();
        for id in 0..31 {
            map.put(probe(id), id);
        }
        calls.set(0);
        assert_eq!(map.put(probe(31), 31), None);
        assert!(
            calls.get() <= 10,
            "put of a new tree-bin key made {} key comparisons, not one descent",
            calls.get()
        );
        assert_eq!(map.len(), 32);
        assert_eq!(map.get(&probe(31)), Some(&31));
        assert_eq!(map.entries().count(), 32);
        // Replacement still finds the key in place on the same descent.
        calls.set(0);
        assert_eq!(map.put(probe(31), 310), Some(31));
        assert!(
            calls.get() <= 12,
            "put replacement made {} key comparisons",
            calls.get()
        );
        assert_eq!(map.len(), 32);
        assert_eq!(map.get(&probe(31)), Some(&310));
    }

    #[test]
    fn borrowed_str_probes_descend_an_equal_hash_tree_bin() {
        // "Aa" and "BB" share hashCode 2112, so every 5-block sequence
        // of them shares one hashCode: 32 distinct strings, one bucket,
        // a tree bin once the table reaches 64. Borrowed probes must
        // descend it by String.compareTo (get_with_cmp/contains_str),
        // finding every key on its ordered side; the scoreboard-shaped
        // `insert(&str)` adds them without an owned key up front.
        let names: Vec<String> = (0..32)
            .map(|mask| {
                (0..5)
                    .map(|bit| if mask & (1 << bit) != 0 { "BB" } else { "Aa" })
                    .collect()
            })
            .collect();
        assert!(names
            .iter()
            .all(|name| java_string_hash(name) == java_string_hash(&names[0])));
        let mut set = JavaHashSet::<String>::default();
        for name in &names {
            assert!(set.insert(name));
        }
        assert_eq!(set.len(), 32);
        assert!(set.map.buckets.iter().any(|bucket| bucket.root != NIL));
        for name in &names {
            assert!(set.contains_str(name), "contains_str missed {name}");
            assert!(!set.insert(name), "duplicate insert of {name}");
        }
        assert_eq!(set.len(), 32);
        // Borrowed removal descends the same way and leaves the rest.
        assert!(set.remove_str(&names[17]));
        assert!(!set.contains_str(&names[17]));
        assert_eq!(set.len(), 31);
        for (i, name) in names.iter().enumerate() {
            assert_eq!(set.contains_str(name), i != 17);
        }
        // The map form: get_with_cmp/remove_with_cmp on Arc<str> keys
        // (the item-cooldown probe shape) find the same equal-hash keys.
        let mut map: JavaHashMap<Arc<str>, u32> = JavaHashMap::default();
        for (i, name) in names.iter().enumerate() {
            map.put(Arc::from(name.as_str()), i as u32);
        }
        for (i, name) in names.iter().enumerate() {
            assert_eq!(
                map.get_with_cmp(
                    java_string_hash(name),
                    |stored| &**stored == name.as_str(),
                    |stored| Some(java_string_compare(name, stored)),
                ),
                Some(&(i as u32))
            );
        }
        assert_eq!(
            map.remove_with_cmp(
                java_string_hash(&names[3]),
                |stored| &**stored == names[3].as_str(),
                |stored| Some(java_string_compare(&names[3], stored)),
            ),
            Some(3)
        );
        assert_eq!(map.len(), 31);
        // The borrowed-str forms the live cooldown gate calls descend
        // the same bin and agree with the explicit-cmp probes.
        for (i, name) in names.iter().enumerate() {
            assert_eq!(map.get_str(name), (i != 3).then_some(&(i as u32)));
        }
        assert_eq!(map.remove_str(&names[4]), Some(4));
        assert_eq!(map.get_str(&names[4]), None);
        assert_eq!(map.remove_str(&names[4]), None);
        assert_eq!(map.len(), 30);
        // String keys take the same probe shape.
        let mut by_name: JavaHashMap<String, u32> = JavaHashMap::default();
        for (i, name) in names.iter().enumerate() {
            by_name.put(name.clone(), i as u32);
        }
        assert_eq!(by_name.get_str(&names[9]), Some(&9));
        assert_eq!(by_name.remove_str(&names[9]), Some(9));
        assert_eq!(by_name.get_str(&names[9]), None);
    }

    #[test]
    fn generic_probe_closures_agree_on_plain_and_tree_bins() {
        // The search/descent probe closures (`find_with_cmp`,
        // `find_with_spread_cmp`, `tree_find`, `tree_descend`) are
        // generic so each caller's equality/comparable closure
        // monomorphises and inlines instead of dispatching through
        // `dyn Fn` per node. Every distinct closure shape must still
        // agree on present and absent keys, on a plain bin and on an
        // equal-hash tree bin: owned-key `get`/`put`/`remove`, the
        // no-comparable borrowed probe, `get_str`/`remove_str`, the
        // set's insert-if-absent, and set equality's stored-hash probe.
        let names: Vec<String> = (0..32)
            .map(|mask| {
                (0..5)
                    .map(|bit| if mask & (1 << bit) != 0 { "BB" } else { "Aa" })
                    .collect()
            })
            .collect();
        // Plain bin first: two keys, no tree.
        let mut small: JavaHashMap<Arc<str>, u32> = JavaHashMap::default();
        small.put(Arc::from("minecraft:shield"), 1);
        assert_eq!(small.get(&Arc::from("minecraft:shield")), Some(&1));
        assert_eq!(small.get_str("minecraft:shield"), Some(&1));
        assert_eq!(small.get_str("minecraft:absent"), None);
        assert_eq!(
            small.get_with(java_string_hash("minecraft:shield"), |k| &**k
                == "minecraft:shield"),
            Some(&1)
        );
        // Tree bin: 31 of the 32 equal-hash names, then the last one
        // hangs from the descent, replaces in place, and is found by
        // every probe shape; an absent equal-hash name is not.
        let mut map: JavaHashMap<Arc<str>, u32> = JavaHashMap::default();
        for (i, name) in names[..31].iter().enumerate() {
            assert_eq!(map.put(Arc::from(name.as_str()), i as u32), None);
        }
        assert!(map.buckets.iter().any(|bucket| bucket.root != NIL));
        assert_eq!(map.get_str(&names[31]), None);
        assert_eq!(map.put(Arc::from(names[31].as_str()), 31), None);
        assert_eq!(map.put(Arc::from(names[31].as_str()), 310), Some(31));
        assert_eq!(map.len(), 32);
        for (i, name) in names.iter().enumerate() {
            let want = if i == 31 { 310 } else { i as u32 };
            assert_eq!(map.get(&Arc::from(name.as_str())), Some(&want), "get {name}");
            assert_eq!(map.get_str(name), Some(&want), "get_str {name}");
            assert_eq!(
                map.get_with(java_string_hash(name), |k| &**k == name.as_str()),
                Some(&want),
                "get_with {name}"
            );
        }
        assert_eq!(
            map.remove_with(java_string_hash(&names[0]), |k| &**k == names[0].as_str()),
            Some(0)
        );
        assert_eq!(map.get_str(&names[0]), None);
        assert_eq!(map.remove_str(&names[0]), None);
        assert_eq!(map.len(), 31);
        // Set insert-if-absent into the same tree-bin shape, duplicate
        // included, and equality against a set built in reverse order.
        let mut set = JavaHashSet::<String>::default();
        for name in &names[..31] {
            assert!(set.insert(name), "insert {name}");
        }
        assert!(set.insert(&names[31]));
        assert!(!set.insert(&names[31]), "duplicate insert");
        assert_eq!(set.len(), 32);
        let mut reversed = JavaHashSet::<String>::default();
        for name in names.iter().rev() {
            assert!(reversed.insert(name));
        }
        assert_eq!(set, reversed);
        assert!(set.remove_str(&names[31]));
        assert_ne!(set, reversed);
    }

    #[test]
    fn tree_bin_prev_links_track_the_list_for_o1_unlink() {
        // Tree-bin unlink and move-root-to-front go through `prev`
        // (Java `TreeNode.prev`), not a scan of the bin list, so the
        // prev chain must mirror the list after every mutation that
        // touches a tree bin: treeify, tree put, movable removal
        // (root moves to the front), cursor removal (it does not),
        // and a resize splitting the bin into two tree bins.
        fn assert_prev_chain(map: &JavaHashMap<Key, u32>, bucket: usize) {
            assert_ne!(map.buckets[bucket].root, NIL, "bucket {bucket} not a tree bin");
            let mut prev = NIL;
            let mut i = map.buckets[bucket].head;
            while i != NIL {
                assert_eq!(
                    map.links[i as usize].prev, prev,
                    "prev of node {} in bucket {bucket}",
                    map.node(i).key.id
                );
                prev = i;
                i = map.node(i).next;
            }
        }
        let mut map = colliders();
        assert_prev_chain(&map, 0);
        map.put(key(14, 320), 14);
        assert_eq!(
            order(&map),
            [6, 3, 4, 5, 7, 8, 9, 14, 10, 11, 12, 13, 1, 0, 2]
        );
        assert_prev_chain(&map, 0);
        // Movable removal of the root: the new root moves to the front
        // through prev, and the chain still mirrors the list.
        assert_eq!(map.remove(&collider(6)), Some(6));
        assert_prev_chain(&map, 0);
        // Cursor removal of the head: no root move, chain still exact.
        let mut cursor = map.cursor();
        assert!(matches!(next(&map, &mut cursor), Ok(Some(_))));
        assert_eq!(map.remove_current(&mut cursor), Ok(()));
        assert_prev_chain(&map, 0);
        for id in 3..=13 {
            // 6 went by movable removal, 7 by the cursor.
            let want = (id != 6 && id != 7).then_some(&id);
            assert_eq!(map.get(&collider(id)), want);
        }
        // Resize splitting one tree bin into two tree bins (30
        // colliders at 64 buckets, the 49th entry doubles to 128;
        // each half keeps 15 nodes, well over UNTREEIFY_LEN).
        let mut map = JavaHashMap::default();
        for id in 0..30 {
            map.put(key(id, id as i32 * 64), id);
        }
        assert_prev_chain(&map, 0);
        for id in 100..=118 {
            map.put(key(id, id as i32), id);
        }
        assert_eq!(map.buckets.len(), 128);
        assert_prev_chain(&map, 0);
        assert_prev_chain(&map, 64);
        for id in 0..30 {
            assert_eq!(map.get(&key(id, id as i32 * 64)), Some(&id));
        }
        // Removing from a split half still unlinks through prev.
        assert_eq!(map.remove(&key(2, 128)), Some(2));
        assert_prev_chain(&map, 0);
        assert_eq!(map.remove(&key(3, 192)), Some(3));
        assert_prev_chain(&map, 64);
    }

    #[test]
    fn borrowed_insert_probes_once_and_a_duplicate_changes_nothing() {
        // `insert(&str)` used to probe with `contains_str` and then
        // `add` the owned key: the key was hashed and its bin searched
        // twice on every call. The single-probe form must land exactly
        // where `add` lands — plain bins, growth and the equal-hash
        // tree bin the 32 "Aa"/"BB" names form — with duplicates
        // interleaved changing neither order nor size.
        let names: Vec<String> = (0..32)
            .map(|mask| {
                (0..5)
                    .map(|bit| if mask & (1 << bit) != 0 { "BB" } else { "Aa" })
                    .collect()
            })
            .collect();
        let mut borrowed = JavaHashSet::<String>::default();
        let mut owned = JavaHashSet::<String>::default();
        for (i, name) in names.iter().enumerate() {
            assert_eq!(borrowed.insert(name), owned.add(name.clone()));
            if i % 3 == 0 {
                assert!(!borrowed.insert(name), "duplicate insert of {name}");
                assert!(!owned.add(name.clone()));
            }
            assert_eq!(borrowed.insert("Steve"), owned.add("Steve".to_owned()));
        }
        assert_eq!(borrowed.len(), owned.len());
        assert_eq!(
            borrowed.iter().collect::<Vec<_>>(),
            owned.iter().collect::<Vec<_>>()
        );
        assert!(borrowed.map.buckets.iter().any(|bucket| bucket.root != NIL));

        // At the map level the probe is one descent and the owned key
        // is built only for a real insertion: 31 keys, one hash, one
        // tree bin, counted comparisons and key constructions.
        let mut map = JavaHashMap::default();
        for id in 0..31 {
            map.put(key(id, 0), id);
        }
        let calls = std::cell::Cell::new(0usize);
        let made = std::cell::Cell::new(0usize);
        let probe = |map: &mut JavaHashMap<Key, u32>, id: u32| {
            map.put_if_absent_with_cmp(
                0,
                |stored| {
                    calls.set(calls.get() + 1);
                    stored.id == id
                },
                |stored| {
                    calls.set(calls.get() + 1);
                    Some(id.cmp(&stored.id))
                },
                |stored| id.cmp(&stored.id).then(Ordering::Less),
                || {
                    made.set(made.get() + 1);
                    key(id, 0)
                },
                id,
            )
        };
        calls.set(0);
        assert!(probe(&mut map, 31));
        assert!(
            calls.get() <= 10,
            "insert-if-absent made {} key comparisons, not one descent",
            calls.get()
        );
        assert_eq!(made.get(), 1);
        assert_eq!(map.len(), 32);
        // A duplicate builds no key, replaces no value, and — like a
        // Java `HashSet.add` of a present key — is no structural
        // modification, so a live cursor survives it; a real insertion
        // still invalidates the cursor.
        let mut cursor = map.cursor();
        calls.set(0);
        assert!(!probe(&mut map, 15));
        assert!(calls.get() <= 10, "duplicate probe scanned the bin");
        assert_eq!(made.get(), 1, "duplicate built an owned key");
        assert_eq!(map.len(), 32);
        assert_eq!(map.get(&key(15, 0)), Some(&15));
        assert!(matches!(next(&map, &mut cursor), Ok(Some(_))));
        assert!(probe(&mut map, 32));
        assert_eq!(
            next(&map, &mut cursor),
            Err(CursorError::ConcurrentModification)
        );
        assert_eq!(map.entries().count(), 33);
    }

    #[test]
    fn hash_set_equality_reuses_stored_hashes_without_rehashing_keys() {
        // `HashSet.equals` probed the other set through `contains`,
        // rehashing every key (a full `String.hashCode` fold per key
        // for the scoreboard `Team::players` shape). Each node
        // already stores its spread hash, so equality must hash
        // nothing, while still descending the other set's tree bin
        // by comparable order and telling unequal sets apart.
        #[derive(Clone, Debug)]
        struct HashCountKey {
            id: u32,
            hash: i32,
            calls: std::rc::Rc<std::cell::Cell<usize>>,
        }
        impl PartialEq for HashCountKey {
            fn eq(&self, other: &Self) -> bool {
                self.id == other.id && self.hash == other.hash
            }
        }
        impl Eq for HashCountKey {}
        impl JavaKey for HashCountKey {
            fn java_hash(&self) -> i32 {
                self.calls.set(self.calls.get() + 1);
                self.hash
            }
            fn comparable_compare(&self, other: &Self) -> Option<Ordering> {
                Some(self.id.cmp(&other.id))
            }
            fn tie_break(&self, other: &Self) -> Ordering {
                self.id.cmp(&other.id).then(Ordering::Less)
            }
        }
        let calls = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let key = |id: u32| HashCountKey {
            id,
            hash: id as i32 * 64,
            calls: calls.clone(),
        };
        // One bucket at every table size up to 64: both sets hold a
        // tree bin, built in opposite insertion orders.
        let mut a = JavaHashSet::default();
        for id in 0..14 {
            assert!(a.add(key(id)));
        }
        let mut b = JavaHashSet::default();
        for id in (0..14).rev() {
            assert!(b.add(key(id)));
        }
        assert!(a.map.buckets.iter().any(|bucket| bucket.root != NIL));
        calls.set(0);
        assert_eq!(a, b, "same keys, opposite insertion order");
        assert_eq!(b, a);
        assert_eq!(calls.get(), 0, "set equality rehashed its keys");
        // Same size, one key swapped for another in the same bin.
        let mut c = JavaHashSet::default();
        for id in 0..13 {
            assert!(c.add(key(id)));
        }
        assert!(c.add(HashCountKey {
            id: 99,
            hash: 13 * 64,
            calls: calls.clone(),
        }));
        calls.set(0);
        assert_ne!(a, c);
        assert_ne!(c, a);
        assert_eq!(calls.get(), 0, "unequal set equality rehashed its keys");
        // Different sizes short-circuit, empty sets are equal.
        assert!(c.remove(&key(0)));
        calls.set(0);
        assert_ne!(a, c);
        assert_eq!(
            JavaHashSet::<HashCountKey>::default(),
            JavaHashSet::default()
        );
        assert_eq!(calls.get(), 0);
    }

    #[test]
    fn hash_set_equality_with_itself_takes_the_java_identity_shortcut() {
        // `AbstractSet.equals` answers `o == this` before probing
        // anything; without the shortcut a set compared with itself
        // re-probes every key (equality and comparable order per
        // key, a tree-bin descent per key in a crowded bin).
        #[derive(Clone, Debug)]
        struct CountKey {
            id: u32,
            calls: std::rc::Rc<std::cell::Cell<usize>>,
        }
        impl PartialEq for CountKey {
            fn eq(&self, other: &Self) -> bool {
                self.calls.set(self.calls.get() + 1);
                self.id == other.id
            }
        }
        impl Eq for CountKey {}
        impl JavaKey for CountKey {
            fn java_hash(&self) -> i32 {
                self.calls.set(self.calls.get() + 1);
                self.id as i32 * 64
            }
            fn comparable_compare(&self, other: &Self) -> Option<Ordering> {
                self.calls.set(self.calls.get() + 1);
                Some(self.id.cmp(&other.id))
            }
            fn tie_break(&self, other: &Self) -> Ordering {
                self.id.cmp(&other.id).then(Ordering::Less)
            }
        }
        let calls = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let key = |id: u32| CountKey {
            id,
            calls: calls.clone(),
        };
        // One bucket at every table size up to 64: a tree bin.
        let mut set = JavaHashSet::default();
        for id in 0..14 {
            assert!(set.add(key(id)));
        }
        assert!(set.map.buckets.iter().any(|bucket| bucket.root != NIL));
        calls.set(0);
        assert_eq!(&set, &set);
        assert_eq!(calls.get(), 0, "self-equality probed its own keys");
        // A distinct set with the same keys still probes (and matches).
        let mut other = JavaHashSet::default();
        for id in 0..14 {
            assert!(other.add(key(id)));
        }
        calls.set(0);
        assert_eq!(set, other);
        assert!(calls.get() > 0, "distinct-set equality probed nothing");
    }
}
