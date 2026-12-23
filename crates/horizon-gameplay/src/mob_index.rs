//! Finding a mob by its network id without walking the whole list: a
//! multiplayer client looks one up for every movement, data, motion and
//! event packet. A `Mob` is ~3 KB, so a linear search touches a cache line
//! per mob: 1000 movement packets in a 3000-mob farm cost ~5 ms a tick that
//! way, against ~0.01 ms through the index.
//!
//! The index is a cache: the mob list changes in many places (spawns,
//! removals, dimension swaps), and none of them has to tell it. A hit is
//! checked against the list, a slot shifted by one (a single removal
//! or insertion before its entry) is repaired from the neighbouring
//! slot, a slot shifted by a batch removal/insertion before its
//! entry is repaired from the snapshot's net length change, and any
//! other miss falls back to a rebuild pass
//! (a repeated absent id against an unchanged list, or one that
//! only grew by appends already scanned, is proven from the
//! rebuild snapshot instead of rehashing every slot). Ids must be unique in
//! the list for the answer to always be the linear search's: that is a
//! caller invariant, not enforced here (no dedup guard in this file, and
//! no `spawn_entity` in the live tree). Production rests it on
//! `src/server.rs`'s monotonic `next_runtime_id` allocator (and the
//! local alloc closures that advance `next_runtime` the same way); a
//! duplicate `runtime_id` pushed into a dimension's mob list would let
//! the tail/cache path answer a later duplicate instead of the linear
//! search's first occurrence.
//!
//! Bedrock wiring (live): `src/server.rs` `DimState` owns an
//! `IdIndex<i64>` keyed by Bedrock `Mob::runtime_id` (no `u32`
//! truncation/collision; allocated uniquely by
//! `next_runtime_id`) and routes production mob-by-id lookup
//! through it (`DimState::mob_pos`/`find_mob`/`find_mob_mut`).
//! Every `DimState`-owned linear `runtime_id` scan in
//! `src/server.rs` is deleted in favour of the index:
//! `apply_mob_status_event`, `remove_mob`, `sync_mob_visibility`
//! (AddActor show transitions), `broadcast_mob_metadata` /
//! `broadcast_mob_attributes`, `player_attack_mob`,
//! `interact_mob`, vehicle mount/dismount/detector/tick,
//! dispenser mob actions, trade peek/open/close/execute and the
//! trade auto-close distance check, boat-rowing cue,
//! structure-mob spawn/restore tagging, gateway/conduit/thorns/
//! command-effect mob targets, plugin-action and entity-event
//! mob targets, and end-crystal tagging. Also routed: actor
//! pick (spawn egg), cart-container auto-close/open and
//! hopper-cart tick, activator-rail TNT-prime/hopper toggle,
//! dispenser equip-armor plan, thorns attacker-alive,
//! `RemoveMob`/`SpawnMob` event removal and velocity/color
//! stamping. The save-record loop (`entity_records`), which
//! holds `&self.dims` while resolving leash holders, pre-warms
//! each dimension with `IdIndex::rebuild` and reads the
//! cache-only `IdIndex::cached` face (exact there: the mob
//! list does not change during that loop). The index is
//! self-validating, so spawns/removals/dimension swaps need not
//! notify it. `IdIndex::get`/`get_mut`/`clear` had no production
//! caller (grep `src/`+`crates/` outside this file: only `find`/
//! `cached`/`rebuild` on `IdIndex<i64>` in `src/server.rs`;
//! `DimState::find_mob`/`find_mob_mut` already own the
//! find-then-index shape), so they are deleted outright rather
//! than kept as test-only surface; the vendored
//! default key `K = u32` and the unused `Debug` derive are
//! likewise removed, so no no-caller surface compiles in
//! production. `Default` stays: `DimState` derives it. The
//! remaining `pub` surface is exactly the cross-crate
//! production face and cannot be demoted to `pub(crate)` or
//! private without breaking its caller: `IdIndex` is the
//! `DimState::mob_index` field type in `src/server.rs`, and
//! `find`/`cached`/`rebuild` are called there through
//! `DimState::mob_pos`/`cached_mob_pos`/`rebuild_mob_index`
//! respectively (grep `src/`+`crates/` outside this file).
//! Duplicate check: no `mobs.iter()`/`iter_mut()` linear
//! `runtime_id` scan remains in `src/server.rs`; the index
//! wrappers above are the single mob-by-id owner there.
//! Slice-based `runtime_id` scans inside
//! `src/entities.rs` (cross-mob events over a borrowed mob
//! slice, which has no `DimState` index owner) are not routed
//! through it and are not claimed here.

use std::hash::Hash;

use horizon_client::fast_hash::FxHashMap;

/// A self-validating id → position cache for one entity list whose ids are
/// unique. Production instantiates it only for a dimension's mob
/// list (`IdIndex<i64>` over Bedrock `runtime_id` in
/// `src/server.rs`); no falling-block/TNT/item/orb list is routed
/// through it. A hit is checked against the list, so a stale
/// slot left by a removal, a swap, a dimension change or a reused id can
/// never answer wrongly: it misses, repairs its own slot from the
/// neighbouring position when a single removal/insertion before the
/// entry shifted it by one (or from the snapshot's net length
/// change when a batch removal/insertion shifted it further), adds
/// just the tail slot when the entry
/// was appended last, scans and caches just the appended segment
/// when a spawn burst grew the list past the snapshot, and
/// otherwise falls back to the linear search and
/// rebuilds. The map stays bounded at `2 * items.len() + 32` slots (pruned by
/// a rebuild if churn leaves stale entries behind), and a rebuild for a
/// much smaller list also returns the map's spare capacity (floor 1024
/// slots) instead of pinning a departed farm's
/// allocation for the process lifetime. A spawn burst appended to the
/// tail stays O(1) per lookup (only the new slot is added) instead of
/// rescanning the mob list for every fresh mob.
/// Key-generic (`IdIndex<i64>` for Bedrock `runtime_id`, whose values
/// a `u32` cast would truncate and collide).
#[derive(Default)]
pub struct IdIndex<K> {
    slots: FxHashMap<K, u32>,
    /// Ids in list order as of the last rebuild (plus tail appends
    /// since): lets a miss prove the list is unchanged since that
    /// rebuild by dense comparison, instead of clearing and
    /// rehashing every slot to answer an absent id again. Stale
    /// whenever the list mutated any other way; the comparison
    /// itself is what detects that, so it can never answer wrongly.
    snapshot: Vec<K>,
}

/// The cacheable slot for a list position, or `None` past `u32::MAX`
/// (never a truncated position naming a different entry).
fn slot_of(i: usize) -> Option<u32> {
    u32::try_from(i).ok()
}

/// Most slots the cache may hold for a list of `len` entries: stale
/// slots left by removals/swaps may double the live count (plus slack
/// for a small list) before a lookup prune-rebuilds. One owner for
/// the formula every bound check below shares.
fn slot_bound(len: usize) -> usize {
    len.saturating_mul(2).saturating_add(32)
}

/// Capacity a rebuild for a much smaller list shrinks back to, so a
/// list hovering near the bound does not shrink/grow on every rebuild.
const CAPACITY_FLOOR: usize = 1024;

/// Appended entries before the tail one lookup scans and caches
/// when the list grew past the snapshot (a spawn burst): at least
/// `TAIL_WINDOW_MIN`, otherwise a quarter of the snapshot, with
/// no fixed cap. A fixed small window made a burst of more than
/// nine spawns on a large list miss the window on its head's
/// first lookup and rebuild (rehash) the whole index, even
/// though only the appended segment was unknown; scaling the
/// window with the snapshot — the rebuild cost a hit avoids —
/// covers such bursts, while a miss against a swapped-in longer
/// list still pays at most a quarter of the snapshot in extra
/// touches (the minimum on a small list, where the rebuild it
/// precedes is cheap anyway) before its rebuild. A fixed cap
/// broke that scaling once the snapshot passed four times the
/// cap: a burst larger than the cap on a farm-sized list again
/// missed the window and rehashed every known slot, even though
/// scanning the appended segment cost far less than the rebuild.
/// Scanned keys past the first `TAIL_STACK_KEYS` spill to a heap
/// buffer, so lifting the cap does not grow the stack frame.
const TAIL_WINDOW_MIN: usize = 8;
const TAIL_STACK_KEYS: usize = 64;

fn tail_window(snapshot_len: usize) -> usize {
    (snapshot_len / 4).max(TAIL_WINDOW_MIN)
}

impl<K: Copy + Eq + Hash> IdIndex<K> {
    /// The position of the entry with this id, as
    /// `items.iter().position(|item| id_of(item) == id)` provided ids are
    /// unique in `items` (the caller invariant in the module header; a
    /// rebuild alone still reports the first occurrence): the cache when its
    /// slot still holds the id, otherwise the shifted slots the
    /// snapshot's net length change names first (the batch slot
    /// when a batch removal/insertion shifted it past both
    /// neighbours, then the neighbouring slot in the direction of
    /// the change, then the other neighbour; only that slot is
    /// repaired either way), otherwise the tail (a fresh
    /// spawn is appended last, so its slot is added without a
    /// rebuild), otherwise the appended segment before the tail
    /// when the list grew past the snapshot (a spawn burst: the
    /// segment is scanned and cached instead of rehashing every
    /// slot for its first non-tail lookup), otherwise the snapshot
    /// prefix verification when the list only grew by appends
    /// already scanned (an absent or slotless lookup right after
    /// a spawn), otherwise the snapshot
    /// scan when it reaches a present id with no slot (only that
    /// slot is repaired), otherwise one pass
    /// over the list that both answers and rebuilds the cache (a separate
    /// linear search plus rebuild would touch every entry twice).
    pub fn find<T>(&mut self, items: &[T], id_of: impl Fn(&T) -> K, id: K) -> Option<usize> {
        // A list that shrank (removals, a dimension swap) can leave the map
        // over its bound while hits keep answering; prune before answering
        // so the bound holds after every lookup, not only after a miss.
        // The prune pass enumerates the whole list anyway, so it answers
        // the lookup itself instead of rebuilding and then looking up.
        if self.slots.len() > slot_bound(items.len()) {
            return self.rebuild_search(items, id_of, Some(id), None, None, 0, None);
        }
        // The tail entry's id, once any probe below has read it: the
        // tail check and a rebuild must reuse that read instead of
        // touching the tail mob again (a dead tail mob's stale slot
        // is the tail position itself, and a wider shift can put
        // the tail beside the stale slot).
        let end = items.len().checked_sub(1);
        let mut probed_tail = None;
        let cached_slot = self.slots.get(&id).copied();
        if let Some(i) = cached_slot
            && let Some(item) = items.get(i as usize)
        {
            let key = id_of(item);
            if key == id {
                return Some(i as usize);
            }
            if Some(i as usize) == end {
                probed_tail = Some(key);
            }
        }
        // A single removal before this entry (production
        // `mobs.remove(pos)`, or a one-mob `retain`) or insertion
        // before it shifts it by exactly one, and a batch
        // removal/insertion before it (a multi-mob `retain`, a
        // bulk despawn/spawn inserted ahead of it) shifts it by
        // the list's net length change since the snapshot, past
        // both neighbours: either used to stale every later slot
        // and make the first lookup after the mutation rehash
        // the whole index. Probe those candidate slots and
        // repair just this slot instead; each shifted entry then
        // repairs lazily on its own first lookup. The candidates
        // are ordered by that net change -- the batch slot first
        // when it moved by two or more, then the neighbour in
        // the direction of the change (the left one on a shrink
        // or a same-length list, the right one on growth), then
        // the other neighbour -- because probing both neighbours
        // first wasted up to two mob touches on every
        // batch-shift repair and one on every insertion-shift
        // repair, even though the snapshot length already named
        // the likeliest slot. Every candidate is still probed
        // before the paths below, so a mutation the ordering
        // does not explain (removals after the entry, appends
        // masking a removal, a snapshot stale some other way)
        // costs at most one extra touch, and no probe can answer
        // wrongly: it returns only on the id itself, which
        // unique ids (the caller invariant) make this entry. A
        // net change of zero or one names no batch slot (it is
        // the stale slot or a neighbour), so the common
        // same-length dead-mob miss probes nothing extra.
        // Replacing the id's own slot cannot grow the map, so
        // the bound checked above still holds, and the snapshot
        // is left untouched: its entrywise absent proof still
        // detects the mutation, so a later absent lookup
        // rebuilds and evicts stale slots as before.
        if let Some(i) = cached_slot {
            let i = i as usize;
            let left = i.checked_sub(1);
            let right = i.checked_add(1);
            let probes = match items.len().cmp(&self.snapshot.len()) {
                std::cmp::Ordering::Greater => {
                    let delta = items.len() - self.snapshot.len();
                    if delta >= 2 {
                        [i.checked_add(delta), right, left]
                    } else {
                        [right, left, None]
                    }
                }
                std::cmp::Ordering::Less => {
                    let delta = self.snapshot.len() - items.len();
                    if delta >= 2 {
                        [i.checked_sub(delta), left, right]
                    } else {
                        [left, right, None]
                    }
                }
                std::cmp::Ordering::Equal => [left, right, None],
            };
            for at in probes {
                if let Some(at) = at
                    && let Some(item) = items.get(at)
                {
                    let key = id_of(item);
                    if key == id {
                        if let Some(slot) = slot_of(at) {
                            self.slots.insert(id, slot);
                        }
                        return Some(at);
                    }
                    if Some(at) == end {
                        probed_tail = Some(key);
                    }
                }
            }
        }
        // The tail id is kept for the absent proof and any rebuild
        // below: it has already been read here (or by a probe
        // above), so neither may read the tail mob again, and the
        // proof must not scan the whole list when the tail alone
        // proves the snapshot stale (a removal plus a spawn
        // restores the length but changes the tail, and the scan
        // would otherwise touch every mob up to the removal point
        // before the rebuild touches them all again).
        let tail_id = probed_tail.or_else(|| items.last().map(|last| id_of(last)));
        if tail_id == Some(id) {
            let i = items.len() - 1;
            // Replacing this id's own stale slot cannot grow the map, so
            // it stays in place even at the bound; only a genuinely new
            // slot at the bound needs the prune-rebuild. No slot was
            // inserted or removed since `cached_slot` was read (the
            // probes above insert only on a hit, which returns), so
            // it already answers membership without rehashing the id.
            if self.slots.len() >= slot_bound(items.len()) && cached_slot.is_none() {
                let _ = self.rebuild_search(items, id_of, None, tail_id, None, 0, None);
            } else if let Some(slot) = slot_of(i) {
                self.slots.insert(id, slot);
                // An append to the snapshotted list keeps the
                // snapshot exact; any other length means it was
                // already stale and the absent check below will
                // detect the mismatch and rebuild.
                if self.snapshot.len() == i {
                    self.snapshot.push(id);
                }
            }
            return Some(i);
        }
        // A spawn burst appends several entries before the next
        // packet arrives, so the first lookup for a fresh mob is
        // usually not the tail: it used to miss every shortcut
        // above (no slot, snapshot shorter than the list) and pay
        // a full rebuild rehashing every slot, even though only
        // the appended entries were unknown. When the list grew
        // past the snapshot, scan just the appended segment before
        // the tail (the last `tail_window(snapshot.len())` of it);
        // on a hit, cache the
        // whole scanned segment plus the tail, so the rest of the
        // burst hits the cache, and extend the snapshot over the
        // segment when it starts where the snapshot ends (the
        // absent proof below still verifies the prefix entrywise,
        // so a swapped-in longer list cannot make it answer
        // wrongly). On a miss the equal-length absent proof below
        // cannot apply (this branch runs only when the list
        // outgrew the snapshot), so the miss first tries the
        // growth proof at the scan's end and otherwise rebuilds,
        // handing the rebuild the segment keys the scan already
        // read instead of touching every scanned mob a second
        // time in its pass. Inserting the
        // segment must keep the slot bound: without room for all
        // of it, only the found slot is repaired (or, with no room
        // even for that, the prune-rebuild answers as the tail
        // path does). When only the found slot will be repaired
        // (or nothing is cacheable past `u32::MAX`), the scan
        // stops at the found entry: the segment keys past it
        // would be read and discarded. It runs to the end only
        // when those keys will be cached, or handed to the
        // prune-rebuild / a miss path that reuses them.
        if self.snapshot.len() + 1 < items.len() {
            let end = items.len() - 1;
            let start = self
                .snapshot
                .len()
                .max(end.saturating_sub(tail_window(self.snapshot.len())));
            // Keys only: a scanned entry's position is
            // `start + offset`, so storing it too would just
            // widen the buffer the larger window needs. The
            // first `TAIL_STACK_KEYS` keys stay on the stack;
            // a longer segment (only a snapshot past four
            // times that reaches one) spills the rest to a
            // heap buffer sized for exactly the spill, so the
            // common burst allocates nothing. That buffer is
            // allocated only when the scan actually reaches
            // the spill: a scan that stops at a found entry
            // within the stack keys discards every key it
            // stored, so sizing the buffer up front paid a
            // heap allocation for keys never spilled.
            // Plain keys, not `Option<K>`: slots past `count` are
            // never read, so the queried id fills them and every
            // consumer below takes a plain key slice.
            // Whether a hit can cache the whole segment plus the
            // tail within the bound, decided before the scan from
            // the segment's known length, and whether the scan may
            // stop at the found entry because nothing past it
            // would be kept (see above). At the bound with no slot
            // of its own a hit prune-rebuilds from the scanned
            // keys, so that scan still runs to the end.
            let bound = slot_bound(items.len());
            let cache_segment = slot_of(end).is_some()
                && self.slots.len() + (end - start) + 1 <= bound;
            let stop_at_found = !cache_segment
                && (slot_of(end).is_none()
                    || cached_slot.is_some()
                    || self.slots.len() < bound);
            let mut scanned: [K; TAIL_STACK_KEYS] = [id; TAIL_STACK_KEYS];
            let mut spilled: Vec<K> = Vec::new();
            let mut count = 0;
            let mut found = None;
            for (offset, item) in items[start..end].iter().enumerate() {
                let key = id_of(item);
                if count < TAIL_STACK_KEYS {
                    scanned[count] = key;
                } else {
                    if count == TAIL_STACK_KEYS {
                        spilled.reserve_exact(end - start - TAIL_STACK_KEYS);
                    }
                    spilled.push(key);
                }
                count += 1;
                if key == id && found.is_none() {
                    found = Some(start + offset);
                    if stop_at_found {
                        break;
                    }
                }
            }
            let stacked = count.min(TAIL_STACK_KEYS);
            if let Some(at) = found {
                if slot_of(end).is_none() {
                    // Past `u32::MAX` nothing here is cacheable
                    // (see `rebuild_search`); the scan already
                    // answered, so no rebuild is owed either.
                } else if cache_segment {
                    for (offset, key) in scanned[..stacked]
                        .iter()
                        .copied()
                        .chain(spilled.iter().copied())
                        .enumerate()
                    {
                        if let Some(slot) = slot_of(start + offset) {
                            self.slots.insert(key, slot);
                        }
                    }
                    if let (Some(tail), Some(slot)) = (tail_id, slot_of(end)) {
                        self.slots.insert(tail, slot);
                    }
                    if start == self.snapshot.len() {
                        for key in scanned[..stacked]
                            .iter()
                            .copied()
                            .chain(spilled.iter().copied())
                        {
                            self.snapshot.push(key);
                        }
                        if let Some(tail) = tail_id {
                            self.snapshot.push(tail);
                        }
                    }
                } else if cached_slot.is_some() || self.slots.len() < bound {
                    // `cached_slot` still answers membership: the
                    // burst scan above inserted nothing.
                    if let Some(slot) = slot_of(at) {
                        self.slots.insert(id, slot);
                    }
                } else {
                    // At the bound with no slot of its own, the
                    // prune-rebuild answers as the tail path
                    // does, recording the segment keys the scan
                    // already read instead of touching those
                    // mobs again in its pass.
                    let _ = self.rebuild_search(
                        items,
                        id_of,
                        None,
                        tail_id,
                        Some((start, &scanned[..stacked], &spilled)),
                        0,
                        None,
                    );
                }
                return Some(at);
            }
            // A miss against a list that only grew by appends
            // (the whole appended segment was scanned, so it
            // starts where the snapshot ends) need not rehash
            // every slot either: verifying the snapshot prefix
            // entrywise touches each prefix mob once, exactly as
            // the rebuild's prefix pass would, and on an exact
            // prefix the segment and tail slots are added and
            // the snapshot extended, answering an absent id (or
            // a present prefix id whose slot was lost) with no
            // rebuild. The guards mirror the absent proof below:
            // no stale slot for the queried id and no stale pile
            // past the snapshot (those still rebuild, repairing
            // the missing live slot in the same pass), and room
            // for the segment slots within the bound. A prefix
            // mismatch (a swapped-in longer list) falls back to
            // the rebuild below, which records the exact part
            // before the mismatch from the snapshot instead of
            // re-reading those mobs — unless the queried id
            // already stood in the exact part, which proves its
            // first occurrence.
            let mut exact_prefix = 0;
            let mut mismatch_key = None;
            if start == self.snapshot.len()
                && cached_slot.is_none()
                && self.slots.len() <= self.snapshot.len()
                && self.slots.len() + count + 1 <= slot_bound(items.len())
                && slot_of(end).is_some()
            {
                let (exact, in_prefix, matched, mismatch) =
                    self.verify_snapshot_prefix(items, &id_of, id);
                exact_prefix = matched;
                mismatch_key = mismatch;
                if exact {
                    for (offset, key) in scanned[..stacked]
                        .iter()
                        .copied()
                        .chain(spilled.iter().copied())
                        .enumerate()
                    {
                        if let Some(slot) = slot_of(start + offset) {
                            self.slots.insert(key, slot);
                        }
                        self.snapshot.push(key);
                    }
                    if let (Some(tail), Some(slot)) = (tail_id, slot_of(end)) {
                        self.slots.insert(tail, slot);
                        self.snapshot.push(tail);
                    }
                    if let Some(at) = in_prefix
                        && let Some(slot) = slot_of(at)
                    {
                        self.slots.insert(id, slot);
                    }
                    return in_prefix;
                }
                if let Some(at) = in_prefix {
                    if let Some(slot) = slot_of(at) {
                        self.slots.insert(id, slot);
                    }
                    return Some(at);
                }
            }
            return self.rebuild_search(
                items,
                id_of,
                Some(id),
                tail_id,
                Some((start, &scanned[..stacked], &spilled)),
                exact_prefix,
                mismatch_key,
            );
        }
        // A single append past the snapshot (one spawn, then a
        // packet for a dead mob before the fresh mob's own lookup
        // extends the snapshot through the tail path) likewise
        // need not rehash every slot: the tail was already
        // checked above, so verifying the snapshot prefix
        // entrywise — one touch per prefix mob, as the
        // rebuild's prefix pass would pay — proves an absent
        // id, or finds a present prefix id whose slot was lost,
        // and the tail slot plus snapshot entry are added so the
        // next absent lookup takes the proof below. Same guards
        // as the burst miss above, and a mismatch likewise hands
        // its exact part to the rebuild at the end instead of
        // letting it re-read those mobs.
        let mut exact_prefix = 0;
        let mut mismatch_key = None;
        if self.snapshot.len() + 1 == items.len()
            && cached_slot.is_none()
            && self.slots.len() <= self.snapshot.len()
        {
            let (exact, in_prefix, matched, mismatch) =
                self.verify_snapshot_prefix(items, &id_of, id);
            exact_prefix = matched;
            mismatch_key = mismatch;
            if exact {
                if let (Some(tail), Some(slot)) =
                    (tail_id, slot_of(items.len() - 1))
                {
                    self.slots.insert(tail, slot);
                    self.snapshot.push(tail);
                }
                if let Some(at) = in_prefix
                    && let Some(slot) = slot_of(at)
                {
                    self.slots.insert(id, slot);
                }
                return in_prefix;
            }
            if let Some(at) = in_prefix {
                if let Some(slot) = slot_of(at) {
                    self.slots.insert(id, slot);
                }
                return Some(at);
            }
        }
        // Repeated absent lookups (packets for a dead or
        // wrong-dimension mob) must not each clear and rehash the
        // whole index: when the snapshot still matches the list
        // entry for entry and the id is in neither, absence is
        // proven without touching the slots. No dense
        // `snapshot.contains(&id)` scan gates that proof: in the
        // production flow the slot keys are a superset of the
        // snapshot ids (a rebuild sets both, a tail append adds
        // to the slots and at most the snapshot, and this
        // shortcut only ever answers an id with no slot), so the
        // `cached_slot` lookup above already proves an id with
        // no slot is not in the snapshot. An id that still owns
        // a (stale) slot never takes the shortcut: for unique
        // ids the slot-count guard below then means a live slot
        // is missing to offset the stale one, and scanning to
        // evict only the stale slot would leave that missing
        // slot for the next present lookup to pay a second full
        // rebuild — the rebuild below repairs both in one pass.
        // The slot-count guard likewise keeps the old behaviour
        // when stale slots have piled up past the live count:
        // those still prune-rebuild below, dropping every stale
        // slot, not only the queried one. A present id reaching
        // here has no slot, so the scan below answers it where it
        // stands and repairs just its slot (a position past
        // `u32::MAX` stays uncached, but no longer pays a full
        // rebuild per lookup); absence is proven only when every
        // prefix key equals its snapshot entry and none is the
        // queried id (the tail was already checked above), so the
        // shortcut can never prove a false absence, and a dead mob
        // whose id
        // is still in the snapshot (e.g. the tail mob just
        // removed) still owns its slot, so it rebuilds directly
        // instead of scanning every mob first.
        if self.slots.len() <= self.snapshot.len()
            && self.snapshot.len() == items.len()
            && cached_slot.is_none()
            && self.snapshot.last().copied() == tail_id
        {
            // The tail entry is already proven above (`tail_id`
            // matches the snapshot's last id and is not the queried
            // id, or the tail path would have returned), so the
            // scan covers only the prefix before it.
            let mut exact = true;
            let prefix = items.len().saturating_sub(1);
            for (at, (item, &snap)) in items[..prefix]
                .iter()
                .zip(self.snapshot[..prefix].iter())
                .enumerate()
            {
                let key = id_of(item);
                if key == id {
                    // A present id with no slot (its slot was lost, or
                    // its position past `u32::MAX` is left uncached):
                    // every earlier entry matched the snapshot and was
                    // not this id, so this is its first occurrence and
                    // the scan itself has answered — repair just this
                    // slot instead of falling through to a rebuild
                    // that rehashes every slot on every such lookup.
                    // The guard above (`slots.len() <= items.len()`,
                    // under the `2 * len + 32` bound) leaves room for
                    // the one inserted slot, and the snapshot is left
                    // untouched: a same-length mutation that introduced
                    // this id still mismatches it, so a later absent
                    // proof detects that entrywise before answering.
                    if let Some(slot) = slot_of(at) {
                        self.slots.insert(id, slot);
                    }
                    return Some(at);
                }
                if key != snap {
                    exact = false;
                    // Entries before the mismatch matched the
                    // snapshot, so the rebuild below records
                    // them from it instead of re-reading them,
                    // and the mismatch entry itself from the
                    // key this scan just read.
                    exact_prefix = at;
                    mismatch_key = Some(key);
                    break;
                }
            }
            if exact {
                return None;
            }
        }
        // Miss: one pass answers and leaves the cache exact for the
        // current list, dropping stale slots so dead ids cannot
        // accumulate toward the bound and force a prune-rebuild on
        // a later live lookup. The tail id is already known, so
        // that pass covers only the prefix before it, and any
        // exact part a snapshot scan above already proved is
        // recorded from the snapshot, not re-read, and the
        // mismatch entry after it from the key that scan read.
        self.rebuild_search(
            items,
            id_of,
            Some(id),
            tail_id,
            None,
            exact_prefix,
            mismatch_key,
        )
    }

    /// The position of the entry with this id from the cache alone, when
    /// the slot still holds that id: the `&self` face of [`Self::find`]
    /// for a caller that cannot take `&mut self`. The production
    /// caller (`DimState::cached_mob_pos` in the save-record loop)
    /// takes no linear fallback on `None`: it pre-warms with
    /// [`Self::rebuild`] and the mob list does not change during
    /// that loop, so a miss there means the id is absent. Never
    /// answers wrongly — a stale slot
    /// left by a removal, swap or reused id misses — but it also never
    /// repairs or prunes the cache, so a caller that only ever uses
    /// this keeps paying the linear search for entries the cache lost.
    pub fn cached<T>(&self, items: &[T], id_of: impl Fn(&T) -> K, id: K) -> Option<usize> {
        let &i = self.slots.get(&id)?;
        let i = i as usize;
        items.get(i).is_some_and(|item| id_of(item) == id).then_some(i)
    }

    /// Fills the cache from `items`, replacing the old slots. The
    /// production caller is `DimState::rebuild_mob_index`
    /// pre-warming every dimension before the save-record loop
    /// reads the cache-only [`Self::cached`] face, so those
    /// lookups hit instead of missing on a stale slot.
    pub fn rebuild<T>(&mut self, items: &[T], id_of: impl Fn(&T) -> K) {
        let _ = self.rebuild_search(items, id_of, None, None, None, 0, None);
    }

    /// [`Self::rebuild`] that also answers where `target` sits (its
    /// first occurrence, as the linear search reports), so a `find`
    /// miss or prune pays one pass over the list instead of a search
    /// pass plus a rebuild pass over the same entries. `known_tail`
    /// is the tail entry's id when the caller has already read it
    /// (`find`'s probes/tail check on the same immutable slice), so
    /// the pass reads only the prefix before the tail; `None` on a
    /// non-empty list means the tail is read here. `known_segment`
    /// is the spawn-burst segment `find` already scanned (its start
    /// position, the stack-buffered keys and the spilled rest, in
    /// list order, ending where the tail begins), so the pass
    /// records those keys without reading their entries again.
    /// `exact_prefix` is how many leading entries a snapshot scan
    /// in `find` already proved still match the snapshot entry
    /// for entry before it hit a mismatch: those keys are the
    /// snapshot's own leading entries, so the pass records their
    /// slots from the dense snapshot and keeps that snapshot
    /// prefix instead of touching every one of those mobs a
    /// second time. `known_mismatch` is the id that scan
    /// already read at the `exact_prefix` position (the first
    /// entry that no longer matches the snapshot), so that
    /// entry is recorded from the handed-over key instead of
    /// being touched again either; everything after it up to
    /// the known segment/tail is read here. The caller
    /// guarantees `exact_prefix` is within both the snapshot
    /// and the list, before any known segment, and short of
    /// the tail entry, and that `known_mismatch` is `Some`
    /// only for such a scanned mismatch entry.
    fn rebuild_search<T>(
        &mut self,
        items: &[T],
        id_of: impl Fn(&T) -> K,
        target: Option<K>,
        known_tail: Option<K>,
        known_segment: Option<(usize, &[K], &[K])>,
        exact_prefix: usize,
        known_mismatch: Option<K>,
    ) -> Option<usize> {
        debug_assert!(exact_prefix <= self.snapshot.len());
        debug_assert!(exact_prefix < items.len() || items.is_empty());
        self.slots.clear();
        // A list that shrank far below the map's high-water mark (a
        // dimension swap out of a farm, a bulk despawn) must not pin the
        // old allocation: clearing the slots alone keeps capacity.
        let bound = slot_bound(items.len()).max(CAPACITY_FLOOR);
        if self.slots.capacity() > bound {
            self.slots.shrink_to(bound);
        }
        self.slots.reserve(items.len());
        // The snapshot shares the slots' capacity bound: a departed
        // farm must not pin its id list either. An exact prefix
        // stays: it already holds the leading entries' keys in
        // order, and the pass below appends the rest onto it.
        self.snapshot.truncate(exact_prefix);
        if self.snapshot.capacity() > bound {
            self.snapshot.shrink_to(bound);
        }
        self.snapshot.reserve(items.len() - exact_prefix);
        let mut found = None;
        // Exact-prefix slots from the dense snapshot keys, with
        // no mob touched and no snapshot push (the prefix is
        // already in place); `record`'s first-occurrence and
        // uncacheable-position rules apply the same way.
        for (i, &key) in self.snapshot.iter().enumerate() {
            if found.is_none() && target == Some(key) {
                found = Some(i);
            }
            if let Some(slot) = slot_of(i) {
                self.slots.entry(key).or_insert(slot);
            }
        }
        // Prefix first, tail last on its own: a caller that already
        // read the tail entry hands its id in, so this pass never
        // touches the tail mob a second time. Positions past
        // `u32::MAX` are left uncached rather than truncated into a
        // slot naming a different entry; the search still answers
        // them, as does `find`'s tail path on a later lookup.
        let end = items.len().saturating_sub(1);
        // The mismatch entry a snapshot scan already read is
        // recorded from its handed-over key; the pass reads
        // only from the entry after it.
        let mut prefix_start = exact_prefix;
        if let Some(key) = known_mismatch {
            debug_assert!(exact_prefix < end);
            self.record(&mut found, target, exact_prefix, key);
            prefix_start += 1;
        }
        match known_segment {
            Some((start, stacked, spilled)) => {
                debug_assert!(prefix_start <= start);
                for (offset, item) in items[prefix_start..start].iter().enumerate() {
                    self.record(&mut found, target, prefix_start + offset, id_of(item));
                }
                for (offset, key) in stacked
                    .iter()
                    .copied()
                    .chain(spilled.iter().copied())
                    .enumerate()
                {
                    self.record(&mut found, target, start + offset, key);
                }
                // The burst segment ends where the tail begins, so
                // this gap is empty for its caller; it keeps the
                // pass exact for any segment that stops short.
                let seg_end = start + stacked.len() + spilled.len();
                for (offset, item) in items[seg_end..end].iter().enumerate() {
                    self.record(&mut found, target, seg_end + offset, id_of(item));
                }
            }
            None => {
                for (offset, item) in items[prefix_start..end].iter().enumerate() {
                    self.record(&mut found, target, prefix_start + offset, id_of(item));
                }
            }
        }
        if let Some(last) = items.last() {
            let key = known_tail.unwrap_or_else(|| id_of(last));
            self.record(&mut found, target, end, key);
        }
        found
    }

    /// Verifies the snapshot still matches the list's prefix
    /// entry for entry (the caller guarantees the list is longer
    /// than the snapshot, having already scanned the appended
    /// tail/segment past it), reporting where `id` sits in that
    /// prefix: `(true, found)` when every prefix entry matches,
    /// so absence from the prefix plus the caller's scanned
    /// appends proves absence from the list; `(false, Some(at))`
    /// when a mismatch follows (or is) the entry, whose first
    /// occurrence the exact entries before it already prove;
    /// `(false, None)` when a mismatch comes first and only a
    /// rebuild can answer. The third value is how many leading
    /// entries matched the snapshot before the mismatch (the
    /// whole snapshot when exact), so a rebuild after a
    /// mismatch records that prefix from the snapshot instead
    /// of re-reading those entries, and the fourth is the
    /// mismatch entry's own id as read here, so that rebuild
    /// records it from the handed-over key instead of touching
    /// that mob again (`None` when the prefix is exact).
    fn verify_snapshot_prefix<T>(
        &self,
        items: &[T],
        id_of: &impl Fn(&T) -> K,
        id: K,
    ) -> (bool, Option<usize>, usize, Option<K>) {
        let mut found = None;
        for (at, (item, &snap)) in items[..self.snapshot.len()]
            .iter()
            .zip(self.snapshot.iter())
            .enumerate()
        {
            let key = id_of(item);
            if key == id && found.is_none() {
                found = Some(at);
            }
            if key != snap {
                return (false, found, at, Some(key));
            }
        }
        (true, found, self.snapshot.len(), None)
    }

    /// Records one entry in the cache a rebuild is filling: its id
    /// in snapshot order, the search answer when it is the first
    /// `target`, and its slot (first occurrence wins; a position
    /// past `u32::MAX` stays uncached, as `rebuild_search` notes).
    fn record(&mut self, found: &mut Option<usize>, target: Option<K>, i: usize, key: K) {
        self.snapshot.push(key);
        if found.is_none() && target == Some(key) {
            *found = Some(i);
        }
        if let Some(slot) = slot_of(i) {
            self.slots.entry(key).or_insert(slot);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever the list went through since the last lookup, the index
    /// answers as the linear search does, including an id reused at a new
    /// position after its old entry was removed.
    #[test]
    fn an_id_index_finds_what_a_linear_search_finds() {
        let mut index = IdIndex::<u32>::default();
        let check = |index: &mut IdIndex<u32>, ids: &[u32]| {
            for id in 0..20 {
                let found = index.find(ids, |&m| m, id);
                assert_eq!(
                    found,
                    ids.iter().position(|&m| m == id),
                    "id {id} in {ids:?}"
                );
            }
        };
        let mut ids = vec![7, 3, 9, 12];
        check(&mut index, &ids);
        // Removing the head shifts every later slot: the cached positions are
        // stale and must miss, then rebuild, not answer the old indices.
        ids.remove(0);
        check(&mut index, &ids);
        // The removed id comes back at the back, as a respawned entity does.
        ids.push(7);
        check(&mut index, &ids);
        ids.swap(0, 2);
        check(&mut index, &ids);
        ids.retain(|&m| m != 9);
        check(&mut index, &ids);
        ids.insert(0, 15);
        check(&mut index, &ids);
        // Another list altogether: a dimension swapped in, then cleared.
        check(&mut index, &[12, 15, 1]);
        ids.clear();
        check(&mut index, &ids);
        index = IdIndex::default();
        check(&mut index, &[5]);
    }

    /// A spawn appended to the tail is found by adding only its slot: the
    /// entries already cached keep their slots (a rebuild would clear them,
    /// sentinel included), so a burst of spawns stays O(1) per lookup
    /// instead of rescanning and rebuilding for every fresh entity.
    #[test]
    fn a_tail_push_is_found_without_a_rebuild() {
        let mut index = IdIndex::<u32>::default();
        let mut ids = vec![7, 3, 9, 12];
        // Seed the cache (a miss on 7 rebuilds from the whole list).
        assert_eq!(index.find(&ids, |&m| m, 7), Some(0));
        assert_eq!(index.slots.len(), ids.len());
        // A slot no list entry owns: it survives only if no rebuild (which
        // clears every slot) runs for the tail lookup below.
        index.slots.insert(999, 0);
        ids.push(42);
        assert_eq!(index.find(&ids, |&m| m, 42), Some(4));
        // Only the new slot was added; the seeded entries are untouched.
        assert_eq!(index.slots.get(&999), Some(&0));
        assert_eq!(index.slots.get(&7), Some(&0));
        assert_eq!(index.slots.get(&3), Some(&1));
        assert_eq!(index.slots.get(&9), Some(&2));
        assert_eq!(index.slots.get(&12), Some(&3));
        assert_eq!(index.slots.get(&42), Some(&4));
        // And they still answer correctly, as does a second tail push.
        for (id, at) in [(7, 0), (3, 1), (9, 2), (12, 3), (42, 4)] {
            assert_eq!(index.find(&ids, |&m| m, id), Some(at), "id {id}");
        }
        ids.push(43);
        assert_eq!(index.find(&ids, |&m| m, 43), Some(5));
        assert_eq!(index.slots.get(&999), Some(&0));
        assert_eq!(index.slots.get(&43), Some(&5));
    }

    /// An entry spawned onto the tail is found by adding only its slot (no
    /// rebuild clearing the seeded slots), a fresh index starts empty, and
    /// a list that shrank under a large cache is pruned back
    /// to the bound even when the lookup itself hits.
    #[test]
    fn tail_fresh_index_and_shrink_prune() {
        let mut index = IdIndex::<u32>::default();
        let mut ids = vec![7, 3, 9, 12];
        assert_eq!(index.find(&ids, |&m| m, 7), Some(0));
        index.slots.insert(999, 0);
        ids.push(42);
        assert_eq!(index.find(&ids, |&m| m, 42), Some(4));
        assert_eq!(index.slots.get(&999), Some(&0));
        index = IdIndex::default();
        assert!(index.slots.is_empty());
        assert_eq!(index.find(&ids, |&m| m, 42), Some(4));

        let big: Vec<u32> = (0..500).collect();
        // A non-tail miss rebuilds from the whole list, seeding every slot.
        assert_eq!(index.find(&big, |&m| m, 250), Some(250));
        assert_eq!(index.slots.len(), 500);
        // Same head entry, list shrank to one: the hit must still prune.
        assert_eq!(index.find(&[0], |&m| m, 0), Some(0));
        assert!(index.slots.len() <= 2 + 32);
    }

    /// A lookup that confirms an id absent evicts its stale slot, so
    /// dead ids (or ids living in another dimension) do not accumulate
    /// toward the bound; live slots are untouched.
    #[test]
    fn an_absent_lookup_evicts_its_stale_slot() {
        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, 20, 30];
        index.rebuild(&ids, |&m| m);
        ids.remove(1);
        assert_eq!(index.find(&ids, |&m| m, 20), None);
        assert!(!index.slots.contains_key(&20));
        assert_eq!(index.find(&ids, |&m| m, 30), Some(1));
        assert_eq!(index.find(&ids, |&m| m, 99), None);
        assert_eq!(index.slots.len(), 2);
    }

    /// An absent lookup that triggers the shrink-prune rebuild must not
    /// then rescan the list linearly: the rebuild already enumerated
    /// every entry, so absence from its slots is proof. Counted via
    /// `id_of` calls — exactly one per entry (the rebuild), no second
    /// pass — while a present id still answers from the pruned cache.
    #[test]
    fn an_absent_lookup_after_a_prune_does_not_rescan() {
        use std::cell::Cell;
        let mut index = IdIndex::<i64>::default();
        let big: Vec<i64> = (0..500).collect();
        index.rebuild(&big, |&m| m);
        assert_eq!(index.slots.len(), 500);
        // List shrank far under the bound (2 * 3 + 32), so the next
        // lookup prune-rebuilds before answering.
        let small = [10_i64, 20, 30];
        let calls = Cell::new(0usize);
        let counted = |m: &i64| {
            calls.set(calls.get() + 1);
            *m
        };
        assert_eq!(index.find(&small, counted, 99), None);
        assert_eq!(
            calls.get(),
            small.len(),
            "absent-after-prune rescanned the list"
        );
        assert_eq!(index.slots.len(), small.len());
        // Present ids still hit the pruned cache exactly.
        assert_eq!(index.find(&small, |&m| m, 20), Some(1));
        assert_eq!(index.find(&small, |&m| m, 99), None);
    }

    /// A non-tail miss wider than the one-slot neighbour repair
    /// is answered by the snapshot-length shift probe when the
    /// batch shift explains it (counted via `id_of` calls: the
    /// neighbour probe plus the shift probe, no rebuild), and an
    /// absent miss answers and rebuilds in one pass (the tail
    /// check plus the rebuild's prefix, reusing the tail read —
    /// never a search pass followed by a second rebuild pass,
    /// and never a second touch of the tail mob). The absent
    /// miss's rebuild leaves the cache exact for the current
    /// list, stale slots from before the removals gone.
    #[test]
    fn a_miss_answers_and_rebuilds_in_one_pass() {
        use std::cell::Cell;
        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, 20, 30, 40, 50, 60];
        index.rebuild(&ids, |&m| m);
        // Two head removals: every cached slot is stale by two,
        // past the neighbour probe's one-slot repair.
        ids.remove(0);
        ids.remove(0);
        let calls = Cell::new(0usize);
        let counted = |m: &i64| {
            calls.set(calls.get() + 1);
            *m
        };
        // 50 is neither a cache hit (its slot 4 is past the
        // shrunk list) nor the tail; the net shift of two names
        // slot 2, probed before either neighbour.
        assert_eq!(index.find(&ids, counted, 50), Some(2));
        assert_eq!(calls.get(), 1, "batch-shift miss paid a rebuild");
        assert_eq!(index.cached(&ids, |&m| m, 50), Some(2));
        // Fellow shifted entries stay stale until their own
        // lookup repairs them the same way.
        assert_eq!(index.cached(&ids, |&m| m, 30), None);
        assert_eq!(index.find(&ids, |&m| m, 30), Some(0));
        assert_eq!(index.cached(&ids, |&m| m, 30), Some(0));
        // Absent miss: the tail check plus the rebuild's prefix
        // (the rebuild reuses the tail read), stale slots dropped.
        index.slots.insert(777, 0);
        calls.set(0);
        assert_eq!(index.find(&ids, counted, 99), None);
        assert_eq!(calls.get(), ids.len());
        assert_eq!(index.slots.len(), ids.len());
        assert!(!index.slots.contains_key(&10));
        assert!(!index.slots.contains_key(&20));
        assert!(!index.slots.contains_key(&777));
        assert_eq!(index.cached(&ids, |&m| m, 30), Some(0));
        assert_eq!(index.cached(&ids, |&m| m, 60), Some(3));
        assert_eq!(index.snapshot, ids);
    }

    /// Repeatedly spawning and removing entries in a small list must not grow
    /// the slot map without bound even when every lookup hits the tail path.
    #[test]
    fn a_churning_single_entry_list_keeps_the_map_bounded() {
        let mut index = IdIndex::<u32>::default();
        let mut ids = Vec::new();
        for id in 0..10_000_u32 {
            ids.clear();
            ids.push(id);
            assert_eq!(index.find(&ids, |&m| m, id), Some(0));
            assert!(index.slots.len() <= 2 * ids.len() + 32);
        }
    }

    /// A tail entry whose own stale slot already sits in a map at the
    /// bound is repaired in place: replacing a slot cannot grow the map,
    /// so no prune-rebuild may clear the other slots for it.
    #[test]
    fn a_tail_entry_with_a_stale_slot_at_the_bound_skips_the_rebuild() {
        let mut index = IdIndex::<u32>::default();
        // One entry: the bound is 2 * 1 + 32 = 34 slots.
        index.slots.insert(42, 999);
        for stale in 0..33_u32 {
            index.slots.insert(1000 + stale, 0);
        }
        assert_eq!(index.slots.len(), 34);
        assert_eq!(index.find(&[42], |&m| m, 42), Some(0));
        assert_eq!(index.slots.get(&42), Some(&0));
        assert_eq!(index.slots.len(), 34);
        assert_eq!(index.slots.get(&1000), Some(&0));
        // A genuinely new tail id at the bound still prune-rebuilds.
        assert_eq!(index.find(&[43], |&m| m, 43), Some(0));
        assert_eq!(index.slots.len(), 1);
    }

    /// Bedrock `runtime_id: i64` keys: ids a `u32` cast would collide
    /// (`1` vs `1 + 2^32`, `-1` vs `u32::MAX`) stay distinct, and the
    /// answer still matches the linear search after removals/swaps.
    #[test]
    fn an_i64_index_keeps_bedrock_runtime_ids_distinct() {
        let mut index = IdIndex::<i64>::default();
        let big = 1 + (1_i64 << 32);
        let mut ids = vec![1_i64, big, -1, i64::from(u32::MAX)];
        let check = |index: &mut IdIndex<i64>, ids: &[i64]| {
            for id in [1, big, -1, i64::from(u32::MAX), 2] {
                assert_eq!(
                    index.find(ids, |&m| m, id),
                    ids.iter().position(|&m| m == id),
                    "id {id} in {ids:?}"
                );
            }
        };
        check(&mut index, &ids);
        ids.remove(0);
        check(&mut index, &ids);
        ids.push(1);
        ids.swap(0, 2);
        check(&mut index, &ids);
        index = IdIndex::default();
        check(&mut index, &ids);
    }

    /// The generic face a Bedrock `runtime_id` caller uses: `rebuild`
    /// pre-warms so `cached` (the `&self` lookup) hits, a stale slot
    /// after a removal misses instead of answering wrongly, and
    /// `find` repairs the cache to the linear search's answer.
    #[test]
    fn an_i64_index_cached_rebuild_and_find_faces() {
        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, -3, 1 + (1_i64 << 32)];
        // Nothing cached yet: the shared lookup misses, never guesses.
        assert_eq!(index.cached(&ids, |&m| m, 10), None);
        index.rebuild(&ids, |&m| m);
        assert_eq!(index.cached(&ids, |&m| m, 10), Some(0));
        assert_eq!(index.cached(&ids, |&m| m, -3), Some(1));
        assert_eq!(index.cached(&ids, |&m| m, 99), None);
        // Head removed: every slot is stale, so `cached` misses rather
        // than pointing at the entry that slid into the slot.
        ids.remove(0);
        assert_eq!(index.cached(&ids, |&m| m, -3), None);
        // `find` repairs the stale slots through its rebuild.
        assert_eq!(index.find(&ids, |&m| m, -3), Some(0));
        assert_eq!(index.cached(&ids, |&m| m, -3), Some(0));
        assert_eq!(index.find(&ids, |&m| m, 1 + (1_i64 << 32)), Some(1));
        assert_eq!(index.find(&ids, |&m| m, 10), None);
        // Rebuild after a wholesale swap drops the old list's slots.
        ids = vec![7_i64];
        index.rebuild(&ids, |&m| m);
        assert_eq!(index.cached(&ids, |&m| m, -3), None);
        assert_eq!(index.cached(&ids, |&m| m, 7), Some(0));
        assert_eq!(index.slots.len(), 1);
    }

    /// The bound covers capacity, not only slot count: rebuilding for a
    /// small list after a farm-sized one returns the spare allocation
    /// while lookups on
    /// the small list still answer as the linear search does and a
    /// regrown list rebuilds back up.
    #[test]
    fn a_rebuild_for_a_small_list_returns_spare_capacity() {
        let mut index = IdIndex::<u32>::default();
        let farm: Vec<u32> = (0..5000).collect();
        index.rebuild(&farm, |&m| m);
        assert_eq!(index.slots.len(), 5000);
        assert!(index.slots.capacity() >= 5000);

        // Dimension swapped to a near-empty list; the first lookup prunes
        // through `rebuild`, which must also drop the farm's capacity.
        assert_eq!(index.find(&[7], |&m| m, 7), Some(0));
        assert_eq!(index.slots.len(), 1);
        assert!(
            index.slots.capacity() <= 2048,
            "capacity {} still pins the farm allocation",
            index.slots.capacity()
        );
        assert_eq!(index.find(&[7], |&m| m, 8), None);

        // Explicit rebuild to empty shrinks the same way, and regrowing
        // past the floor still works.
        index.rebuild(&farm, |&m| m);
        index.rebuild::<u32>(&[], |&m| m);
        assert!(index.slots.is_empty());
        assert!(index.slots.capacity() <= 2048);
        index.rebuild(&farm, |&m| m);
        assert_eq!(index.find(&farm, |&m| m, 4999), Some(4999));
        assert_eq!(index.cached(&farm, |&m| m, 0), Some(0));
    }

    /// A repeated absent lookup against an unchanged list proves
    /// absence from the snapshot without clearing/rehashing the
    /// slots (a sentinel slot survives it), while a same-length
    /// mutation introducing the queried id is detected and a
    /// present id with a missing slot still answers exactly.
    #[test]
    fn a_repeated_absent_lookup_does_not_rehash_the_index() {
        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, 20, 30];
        index.rebuild(&ids, |&m| m);
        assert_eq!(index.find(&ids, |&m| m, 99), None);
        assert_eq!(index.find(&ids, |&m| m, 99), None);
        assert_eq!(index.slots.len(), 3);
        // Sentinel in, live slot out (count unchanged): only a
        // rebuild, which clears every slot, could remove it.
        index.slots.remove(&20);
        index.slots.insert(777, 0);
        assert_eq!(index.find(&ids, |&m| m, 99), None);
        assert_eq!(index.slots.get(&777), Some(&0));
        assert!(!index.slots.contains_key(&20));
        // The present id whose slot is missing still answers: the
        // snapshot scan repairs just its slot, so the sentinel
        // survives (no rebuild rehashed the index for it).
        assert_eq!(index.find(&ids, |&m| m, 20), Some(1));
        assert_eq!(index.slots.get(&20), Some(&1));
        assert_eq!(index.slots.get(&777), Some(&0));
        // Same-length mutation introducing the queried id: the
        // snapshot mismatch must not answer a false absence.
        ids[1] = 99;
        assert_eq!(index.find(&ids, |&m| m, 99), Some(1));
        assert_eq!(index.find(&ids, |&m| m, 20), None);
        assert!(!index.slots.contains_key(&777));
        // A tail append keeps the snapshot exact, so the absent
        // shortcut (sentinel survives) still applies after it.
        ids.push(40);
        assert_eq!(index.find(&ids, |&m| m, 40), Some(3));
        index.slots.remove(&10);
        index.slots.insert(777, 0);
        assert_eq!(index.find(&ids, |&m| m, 123), None);
        assert_eq!(index.slots.get(&777), Some(&0));
        assert_eq!(index.find(&ids, |&m| m, 10), Some(0));
    }

    /// A present id with no slot is answered by the snapshot scan
    /// itself, repairing just its slot: counted via `id_of` calls
    /// (the tail check plus the scan up to the entry — a sentinel
    /// slot survives, so no rebuild rehashed the index), instead
    /// of the scan stopping at the entry and a rebuild then
    /// re-reading and rehashing every slot. The same holds when a
    /// same-length mutation introduced the queried id where the
    /// snapshot holds another: the scan reaches it past matching
    /// entries, so it is the first occurrence; the replaced id's
    /// stale slot is left for its own lookup to rebuild away.
    #[test]
    fn a_present_id_with_no_slot_is_repaired_by_the_snapshot_scan() {
        use std::cell::Cell;
        let calls = Cell::new(0usize);
        let counted = |m: &i64| {
            calls.set(calls.get() + 1);
            *m
        };
        let mut index = IdIndex::<i64>::default();
        let ids = vec![10_i64, 20, 30, 40];
        index.rebuild(&ids, |&m| m);
        index.slots.remove(&20);
        index.slots.insert(777, 0);
        assert_eq!(index.find(&ids, counted, 20), Some(1));
        assert_eq!(calls.get(), 3, "present id with no slot paid a rebuild");
        assert_eq!(index.slots.get(&20), Some(&1));
        assert_eq!(index.slots.get(&777), Some(&0));
        assert_eq!(index.cached(&ids, |&m| m, 20), Some(1));
        // Repaired: the repeat is a plain cache hit.
        calls.set(0);
        assert_eq!(index.find(&ids, counted, 20), Some(1));
        assert_eq!(calls.get(), 1);

        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, 20, 30, 40];
        index.rebuild(&ids, |&m| m);
        ids[2] = 99;
        calls.set(0);
        assert_eq!(index.find(&ids, counted, 99), Some(2));
        assert_eq!(calls.get(), 4, "mutated-in id paid a rebuild");
        assert_eq!(index.slots.get(&99), Some(&2));
        assert_eq!(index.slots.get(&30), Some(&2));
        // The replaced id still answers exactly and is evicted.
        assert_eq!(index.find(&ids, |&m| m, 30), None);
        assert!(!index.slots.contains_key(&30));
        assert_eq!(index.cached(&ids, |&m| m, 99), Some(2));
    }

    /// An absent id that still owns a stale slot while a live
    /// slot is missing (for unique ids the only way the slot
    /// count stays within the snapshot length with a stale entry
    /// in it) must not take the snapshot shortcut: that paid the
    /// full scan, evicted only the stale slot, and left the
    /// missing live slot for the next present lookup to pay a
    /// second full rebuild. It rebuilds once, repairing the
    /// live slot; the repeated absent lookup after the eviction
    /// still proves absence from the snapshot without rehashing
    /// (a sentinel slot survives it).
    #[test]
    fn an_absent_id_with_a_stale_slot_rebuilds_and_repairs_the_cache() {
        let mut index = IdIndex::<i64>::default();
        let ids = vec![10_i64, 20, 30];
        index.rebuild(&ids, |&m| m);
        index.slots.remove(&20);
        index.slots.insert(99, 0);
        assert_eq!(index.find(&ids, |&m| m, 99), None);
        assert!(!index.slots.contains_key(&99));
        assert_eq!(index.slots.get(&20), Some(&1));
        assert_eq!(index.cached(&ids, |&m| m, 20), Some(1));
        // Evicted now: the repeat takes the snapshot shortcut.
        index.slots.remove(&10);
        index.slots.insert(777, 0);
        assert_eq!(index.find(&ids, |&m| m, 99), None);
        assert_eq!(index.slots.get(&777), Some(&0));
    }

    /// A packet for a just-removed tail mob: its id is still in
    /// the snapshot, so the absent shortcut can never prove
    /// absence (exact snapshot = present, inexact = rebuild).
    /// Counted via `id_of` calls, the lookup pays the stale-slot
    /// check (which reads the replaced tail, so the tail check
    /// and the rebuild both reuse that read), the neighbour
    /// probe and the rebuild's prefix — not a full
    /// snapshot scan touching every mob first, then the rebuild
    /// touching them all again.
    #[test]
    fn a_dead_tail_mob_lookup_does_not_scan_before_the_rebuild() {
        use std::cell::Cell;
        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, 20, 30, 40];
        index.rebuild(&ids, |&m| m);
        // Tail mob removed and replaced; a late packet asks for 40.
        ids[3] = 50;
        let calls = Cell::new(0usize);
        let counted = |m: &i64| {
            calls.set(calls.get() + 1);
            *m
        };
        assert_eq!(index.find(&ids, counted, 40), None);
        assert_eq!(
            calls.get(),
            ids.len() + 1,
            "dead-tail lookup scanned the list before rebuilding"
        );
        // The rebuild left the cache exact for the current list.
        assert_eq!(index.slots.len(), ids.len());
        assert!(!index.slots.contains_key(&40));
        assert_eq!(index.cached(&ids, |&m| m, 50), Some(3));
        assert_eq!(index.find(&ids, |&m| m, 30), Some(2));
    }

    /// A single removal before an entry shifts it by one: its
    /// lookup repairs just its own slot from the neighbouring
    /// position (counted via `id_of` calls: the stale-slot check
    /// plus the neighbour probe — a sentinel slot survives, so
    /// no rebuild rehashed the index), instead of the first
    /// lookup after every one-mob removal rebuilding the whole
    /// cache. Other shifted entries repair lazily the same way,
    /// an insertion shift repairs from the other neighbour, and
    /// the removed id itself still rebuilds and is evicted.
    #[test]
    fn a_single_removal_shift_is_repaired_without_a_rebuild() {
        use std::cell::Cell;
        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, 20, 30, 40, 50];
        index.rebuild(&ids, |&m| m);
        index.slots.insert(777, 0);
        // Production shape: `mobs.remove(pos)` of a non-tail mob
        // shifts every later entry left by one.
        ids.remove(0);
        let calls = Cell::new(0usize);
        let counted = |m: &i64| {
            calls.set(calls.get() + 1);
            *m
        };
        // 40 sat in slot 3, now holds 50 there and sits at 2.
        assert_eq!(index.find(&ids, counted, 40), Some(2));
        assert_eq!(calls.get(), 2, "one-slot shift paid a rebuild");
        assert_eq!(index.slots.get(&40), Some(&2));
        assert_eq!(index.slots.get(&777), Some(&0));
        // A fellow shifted entry repairs lazily on its own lookup.
        assert_eq!(index.find(&ids, |&m| m, 20), Some(0));
        assert_eq!(index.slots.get(&20), Some(&0));
        assert_eq!(index.slots.get(&777), Some(&0));
        // The removed id is no neighbour hit: it rebuilds once,
        // evicting its stale slot and the sentinel, leaving the
        // cache exact for the current list.
        assert_eq!(index.find(&ids, |&m| m, 10), None);
        assert!(!index.slots.contains_key(&10));
        assert!(!index.slots.contains_key(&777));
        assert_eq!(index.slots.len(), ids.len());
        // Insertion before an entry shifts it right by one and
        // repairs from the other neighbour the same way.
        ids.insert(0, 5);
        calls.set(0);
        assert_eq!(index.find(&ids, counted, 30), Some(2));
        // Stale-slot check, then the right-neighbour hit: the
        // growth probes that side before the left neighbour.
        assert_eq!(calls.get(), 2, "one-slot insert shift paid a rebuild");
        assert_eq!(index.slots.get(&30), Some(&2));
        for id in [5_i64, 20, 30, 40, 50, 10, 99] {
            assert_eq!(
                index.find(&ids, |&m| m, id),
                ids.iter().position(|&m| m == id),
                "id {id} in {ids:?}"
            );
        }
    }

    /// A batch removal/insertion before an entry shifts it past
    /// both neighbours, which used to make the first lookup after
    /// the batch rebuild (rehash) the whole index: the snapshot's
    /// net length change names the shifted slot, so one probe
    /// repairs just that slot (counted via `id_of` calls — a
    /// sentinel slot survives, so no rebuild ran). Fellow shifted
    /// entries repair lazily the same way, and a removed id still
    /// rebuilds once and is evicted.
    #[test]
    fn a_batch_shift_is_repaired_from_the_snapshot_length_change() {
        use std::cell::Cell;
        let calls = Cell::new(0usize);
        let counted = |m: &i64| {
            calls.set(calls.get() + 1);
            *m
        };
        // Two head removals (a multi-mob `retain`): 50 sat in
        // slot 4, past the shrunk list, and now sits at 2.
        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, 20, 30, 40, 50, 60];
        index.rebuild(&ids, |&m| m);
        index.slots.insert(777, 0);
        ids.drain(..2);
        assert_eq!(index.find(&ids, counted, 50), Some(2));
        // The net-shift probe alone, before either neighbour;
        // the stale slot itself is out of bounds.
        assert_eq!(calls.get(), 1, "batch-removal shift paid a rebuild");
        assert_eq!(index.slots.get(&50), Some(&2));
        assert_eq!(index.slots.get(&777), Some(&0));
        // A fellow shifted entry repairs lazily on its own lookup.
        calls.set(0);
        assert_eq!(index.find(&ids, counted, 60), Some(3));
        assert_eq!(calls.get(), 1, "fellow shifted entry paid a rebuild");
        assert_eq!(index.slots.get(&60), Some(&3));
        assert_eq!(index.slots.get(&777), Some(&0));
        // The removed id names no in-bounds shifted slot: it
        // rebuilds once, evicting its stale slot and the sentinel.
        assert_eq!(index.find(&ids, |&m| m, 10), None);
        assert!(!index.slots.contains_key(&10));
        assert!(!index.slots.contains_key(&777));
        assert_eq!(index.slots.len(), ids.len());
        assert_eq!(index.snapshot, ids);
        // Two head insertions shift the other way: 30 sat in
        // slot 2 and now sits at 4.
        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, 20, 30, 40];
        index.rebuild(&ids, |&m| m);
        index.slots.insert(777, 0);
        ids.splice(0..0, [5, 6]);
        calls.set(0);
        assert_eq!(index.find(&ids, counted, 30), Some(4));
        // Stale-slot check, then the shift probe, before either
        // neighbour.
        assert_eq!(calls.get(), 2, "batch-insert shift paid a rebuild");
        assert_eq!(index.slots.get(&30), Some(&4));
        assert_eq!(index.slots.get(&777), Some(&0));
        for id in [5_i64, 6, 10, 20, 30, 40, 99] {
            assert_eq!(
                index.find(&ids, |&m| m, id),
                ids.iter().position(|&m| m == id),
                "id {id} in {ids:?}"
            );
        }
    }

    /// Ordering the shift probes by the net length change must
    /// not drop any candidate: appends masking a removal leave
    /// the entry on the opposite side from the growth, and it
    /// still repairs from that neighbour (counted via `id_of`
    /// calls, a sentinel slot surviving) instead of rebuilding.
    #[test]
    fn a_shift_opposite_the_net_change_still_repairs_from_a_neighbour() {
        use std::cell::Cell;
        let calls = Cell::new(0usize);
        let counted = |m: &i64| {
            calls.set(calls.get() + 1);
            *m
        };
        // One head removal plus three appends: net growth of
        // two, but 40 shifted left by one, past the batch slot
        // and the right neighbour the ordering probes first.
        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, 20, 30, 40, 50, 60];
        index.rebuild(&ids, |&m| m);
        index.slots.insert(777, 0);
        ids.remove(0);
        ids.extend([70, 80, 90]);
        assert_eq!(index.find(&ids, counted, 40), Some(2));
        // Stale slot, batch slot, right neighbour, left hit.
        assert_eq!(calls.get(), 4, "opposite shift paid a rebuild");
        assert_eq!(index.slots.get(&40), Some(&2));
        assert_eq!(index.slots.get(&777), Some(&0));
        for id in [20_i64, 30, 40, 50, 60, 70, 80, 90, 10, 99] {
            assert_eq!(
                index.find(&ids, |&m| m, id),
                ids.iter().position(|&m| m == id),
                "id {id} in {ids:?}"
            );
        }
    }

    /// A removal plus a spawn restores the list length but changes
    /// its tail, so an absent lookup must not scan the snapshot
    /// prefix (touching every mob up to the removal point) before
    /// the rebuild touches them all again: the tail id already
    /// read by the tail check proves the snapshot stale on its
    /// own. Counted via `id_of` calls \u2014 the tail check plus the
    /// rebuild's prefix (the rebuild reuses the tail read). The
    /// repeated absent lookup afterwards
    /// still proves absence from the snapshot, and that scan no
    /// longer re-reads the tail mob the tail check just read.
    #[test]
    fn an_absent_lookup_after_a_tail_change_does_not_scan_before_the_rebuild() {
        use std::cell::Cell;
        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, 20, 30, 40];
        index.rebuild(&ids, |&m| m);
        // Production shape: a non-tail mob is removed and a fresh
        // spawn is appended, restoring the snapshot's length.
        ids.remove(2);
        ids.push(50);
        let calls = Cell::new(0usize);
        let counted = |m: &i64| {
            calls.set(calls.get() + 1);
            *m
        };
        assert_eq!(index.find(&ids, counted, 99), None);
        assert_eq!(
            calls.get(),
            ids.len(),
            "absent lookup scanned the list before rebuilding"
        );
        // The rebuild left the cache exact for the current list.
        assert_eq!(index.slots.len(), ids.len());
        assert!(!index.slots.contains_key(&30));
        assert_eq!(index.cached(&ids, |&m| m, 50), Some(3));
        // Repeated absent: snapshot proof (a sentinel slot
        // survives it), scanning only the prefix before the tail
        // the tail check already read.
        index.slots.remove(&10);
        index.slots.insert(777, 0);
        calls.set(0);
        assert_eq!(index.find(&ids, counted, 99), None);
        assert_eq!(calls.get(), ids.len(), "absent proof re-read the tail");
        assert_eq!(index.slots.get(&777), Some(&0));
        assert_eq!(index.find(&ids, |&m| m, 10), Some(0));
    }

    /// A spawn burst appends several mobs before the next packet:
    /// the first lookup for a fresh mob that is not the tail must
    /// scan and cache only the appended segment (counted via
    /// `id_of` calls: the tail check plus the segment — a sentinel
    /// slot survives, so no rebuild rehashed the whole index),
    /// after which the rest of the burst hits the cache and the
    /// snapshot is exact again for the absent proof.
    #[test]
    fn a_spawn_burst_is_cached_without_a_rebuild() {
        use std::cell::Cell;
        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, 20, 30];
        index.rebuild(&ids, |&m| m);
        index.slots.insert(777, 0);
        // Three spawns appended in one tick; the first packet is
        // for the burst's head, not its tail.
        ids.extend([40, 50, 60]);
        let calls = Cell::new(0usize);
        let counted = |m: &i64| {
            calls.set(calls.get() + 1);
            *m
        };
        assert_eq!(index.find(&ids, counted, 40), Some(3));
        assert_eq!(calls.get(), 3, "burst lookup paid a rebuild");
        assert_eq!(index.slots.get(&777), Some(&0));
        assert_eq!(index.slots.get(&40), Some(&3));
        assert_eq!(index.slots.get(&50), Some(&4));
        assert_eq!(index.slots.get(&60), Some(&5));
        assert_eq!(index.snapshot, ids);
        // The rest of the burst now hits the cache directly.
        calls.set(0);
        assert_eq!(index.find(&ids, counted, 50), Some(4));
        assert_eq!(calls.get(), 1, "burst entry was not cached");
        // Absent still answers exactly (the sentinel makes the
        // slot count exceed the snapshot, so this rebuilds and
        // evicts it, leaving the cache exact).
        assert_eq!(index.find(&ids, |&m| m, 99), None);
        assert!(!index.slots.contains_key(&777));
        assert_eq!(index.slots.len(), ids.len());
        for id in [10_i64, 20, 30, 40, 50, 60] {
            assert_eq!(
                index.find(&ids, |&m| m, id),
                ids.iter().position(|&m| m == id),
                "id {id} in {ids:?}"
            );
        }
    }

    /// A burst larger than the old fixed window on a larger list:
    /// twenty spawns appended to a hundred-mob snapshot, first
    /// packet for the burst's head. The window scales with the
    /// snapshot, so the lookup scans and caches only the appended
    /// segment (counted via `id_of` calls: the tail check plus
    /// the segment — a sentinel slot survives, so no rebuild
    /// rehashed the hundred known slots), the snapshot is exact
    /// again, and the rest of the burst hits the cache. With the
    /// fixed eight-entry window this missed the window, fell
    /// through the absent proof on length, and rebuilt all 120.
    #[test]
    fn a_large_spawn_burst_on_a_large_list_is_cached_without_a_rebuild() {
        use std::cell::Cell;
        let mut index = IdIndex::<i64>::default();
        let mut ids: Vec<i64> = (0..100).collect();
        index.rebuild(&ids, |&m| m);
        index.slots.insert(777, 0);
        ids.extend(100..120);
        let calls = Cell::new(0usize);
        let counted = |m: &i64| {
            calls.set(calls.get() + 1);
            *m
        };
        assert_eq!(index.find(&ids, counted, 100), Some(100));
        assert_eq!(
            calls.get(),
            20,
            "large burst lookup paid a rebuild of the known prefix"
        );
        assert_eq!(index.slots.get(&777), Some(&0));
        assert_eq!(index.slots.get(&100), Some(&100));
        assert_eq!(index.slots.get(&119), Some(&119));
        assert_eq!(index.snapshot, ids);
        assert!(index.slots.len() <= slot_bound(ids.len()));
        // The rest of the burst now hits the cache directly.
        calls.set(0);
        assert_eq!(index.find(&ids, counted, 110), Some(110));
        assert_eq!(calls.get(), 1, "burst entry was not cached");
        // Absent still answers exactly (the sentinel makes the
        // slot count exceed the snapshot, so this rebuilds and
        // evicts it, leaving the cache exact).
        assert_eq!(index.find(&ids, |&m| m, 999), None);
        assert!(!index.slots.contains_key(&777));
        assert_eq!(index.slots.len(), ids.len());
        for id in [0_i64, 99, 100, 110, 119] {
            assert_eq!(
                index.find(&ids, |&m| m, id),
                ids.iter().position(|&m| m == id),
                "id {id} in {ids:?}"
            );
        }
    }

    /// A burst past the old fixed window cap on a list large
    /// enough that a quarter of the snapshot exceeds it: a
    /// hundred spawns appended to a four-hundred-mob snapshot,
    /// first packet for the burst's head. The window is a
    /// quarter of the snapshot — the rebuild cost a hit avoids
    /// — with no fixed cap, so the lookup scans and caches only
    /// the appended segment (counted via `id_of` calls: the
    /// tail check plus the segment — a sentinel slot survives,
    /// so no rebuild rehashed the four hundred known slots),
    /// the snapshot is exact again, and the rest of the burst
    /// hits the cache. With the window capped at sixty-four
    /// this missed the window, fell through the absent proof
    /// on length, and rebuilt all five hundred.
    #[test]
    fn a_burst_past_the_old_window_cap_is_cached_without_a_rebuild() {
        use std::cell::Cell;
        let mut index = IdIndex::<i64>::default();
        let mut ids: Vec<i64> = (0..400).collect();
        index.rebuild(&ids, |&m| m);
        index.slots.insert(777, 0);
        ids.extend(400..500);
        let calls = Cell::new(0usize);
        let counted = |m: &i64| {
            calls.set(calls.get() + 1);
            *m
        };
        assert_eq!(index.find(&ids, counted, 400), Some(400));
        assert_eq!(
            calls.get(),
            100,
            "burst past the old window cap paid a rebuild of the known prefix"
        );
        assert_eq!(index.slots.get(&777), Some(&0));
        assert_eq!(index.slots.get(&400), Some(&400));
        assert_eq!(index.slots.get(&499), Some(&499));
        assert_eq!(index.snapshot, ids);
        assert!(index.slots.len() <= slot_bound(ids.len()));
        // The rest of the burst now hits the cache directly.
        calls.set(0);
        assert_eq!(index.find(&ids, counted, 450), Some(450));
        assert_eq!(calls.get(), 1, "burst entry was not cached");
        // Absent still answers exactly (the sentinel makes the
        // slot count exceed the snapshot, so this rebuilds and
        // evicts it, leaving the cache exact).
        assert_eq!(index.find(&ids, |&m| m, 999), None);
        assert!(!index.slots.contains_key(&777));
        assert_eq!(index.slots.len(), ids.len());
        for id in [0_i64, 399, 400, 450, 499] {
            assert_eq!(
                index.find(&ids, |&m| m, id),
                ids.iter().position(|&m| m == id),
                "id {id} in {ids:?}"
            );
        }
    }

    /// A burst-scan miss rebuilds without re-reading the scanned
    /// segment: counted via `id_of` calls, an absent lookup after
    /// a small burst and a present lookup for a burst entry the
    /// window did not reach (on a list large enough that the
    /// scanned segment spills past the stack buffer) each read
    /// every entry exactly once — the tail check, the segment
    /// scan, and the rebuild's prefix before the segment. Before,
    /// the rebuild re-read the whole scanned segment on top of
    /// that. The cache left behind is exact either way (a
    /// sentinel slot is evicted by the rebuild).
    #[test]
    fn a_burst_scan_miss_rebuilds_without_rereading_the_segment() {
        use std::cell::Cell;
        let calls = Cell::new(0usize);
        let counted = |m: &i64| {
            calls.set(calls.get() + 1);
            *m
        };
        // Absent after a three-spawn burst on a three-mob list.
        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, 20, 30];
        index.rebuild(&ids, |&m| m);
        index.slots.insert(777, 0);
        ids.extend([40, 50, 60]);
        assert_eq!(index.find(&ids, counted, 99), None);
        assert_eq!(calls.get(), ids.len(), "burst segment was re-read");
        assert!(!index.slots.contains_key(&777));
        assert_eq!(index.slots.len(), ids.len());
        assert_eq!(index.snapshot, ids);
        // Present, but appended before the window a two-hundred
        // spawn burst on a four-hundred-mob snapshot scans (the
        // last hundred before the tail, spilling past the stack
        // buffer): the scan misses it and the rebuild answers.
        let mut index = IdIndex::<i64>::default();
        let mut ids: Vec<i64> = (0..400).collect();
        index.rebuild(&ids, |&m| m);
        index.slots.insert(777, 0);
        ids.extend(400..600);
        calls.set(0);
        assert_eq!(index.find(&ids, counted, 450), Some(450));
        assert_eq!(calls.get(), ids.len(), "burst segment was re-read");
        assert!(!index.slots.contains_key(&777));
        assert_eq!(index.slots.len(), ids.len());
        assert_eq!(index.slots.get(&450), Some(&450));
        assert_eq!(index.slots.get(&599), Some(&599));
        assert_eq!(index.snapshot, ids);
    }

    /// A miss reads the tail mob once, however it is answered:
    /// counted via `id_of` calls, a neighbour probe that lands
    /// on the tail is that one read before the shift probe
    /// answers (present id shifted by two, no rebuild), a tail
    /// check that reads it supplies the rebuild (absent id, tail
    /// replaced), and a one-entry list whose stale slot is the
    /// tail pays that single read alone. Before, the rebuild
    /// cases re-read the tail in the tail check and/or the
    /// rebuild pass. Every answer stays exact, and the absent
    /// lookup after the shift repair rebuilds the cache exact.
    #[test]
    fn a_miss_reads_the_tail_mob_once() {
        use std::cell::Cell;
        // Two head removals shift 40 from slot 3 to 1, so its
        // stale slot is past the shrunk list and the shift probe
        // lands on it before the neighbour holding the tail.
        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, 20, 30, 40, 50];
        index.rebuild(&ids, |&m| m);
        index.slots.insert(777, 0);
        ids.remove(0);
        ids.remove(0);
        let calls = Cell::new(0usize);
        let counted = |m: &i64| {
            calls.set(calls.get() + 1);
            *m
        };
        assert_eq!(index.find(&ids, counted, 40), Some(1));
        // The shift probe alone; the sentinel's survival proves
        // no rebuild ran and the tail mob was not read at all.
        assert_eq!(calls.get(), 1, "tail mob was re-read");
        assert_eq!(index.slots.get(&777), Some(&0));
        assert_eq!(index.cached(&ids, |&m| m, 40), Some(1));
        // An absent lookup now rebuilds once (tail check plus
        // prefix, reusing the tail read), leaving the cache exact.
        calls.set(0);
        assert_eq!(index.find(&ids, counted, 99), None);
        assert_eq!(calls.get(), ids.len(), "rebuild re-read the tail mob");
        assert!(!index.slots.contains_key(&777));
        assert_eq!(index.slots.len(), ids.len());
        assert_eq!(index.cached(&ids, |&m| m, 30), Some(0));
        assert_eq!(index.cached(&ids, |&m| m, 50), Some(2));
        assert_eq!(index.snapshot, ids);
        // No probe reaches the tail: the tail check's read alone
        // supplies the rebuild for an absent id.
        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, 20, 30, 40, 50];
        index.rebuild(&ids, |&m| m);
        ids[2] = 99;
        ids[4] = 60;
        calls.set(0);
        assert_eq!(index.find(&ids, counted, 30), None);
        // Stale slot, both neighbours, tail check, rebuild prefix.
        assert_eq!(calls.get(), 8, "rebuild re-read the tail mob");
        assert!(!index.slots.contains_key(&30));
        assert_eq!(index.cached(&ids, |&m| m, 99), Some(2));
        assert_eq!(index.cached(&ids, |&m| m, 60), Some(4));
        assert_eq!(index.snapshot, ids);
        // One entry, replaced: the stale slot is the tail, so the
        // whole lookup is that one read plus the empty prefix.
        let mut index = IdIndex::<i64>::default();
        index.rebuild(&[10_i64], |&m| m);
        calls.set(0);
        assert_eq!(index.find(&[20_i64], counted, 10), None);
        assert_eq!(calls.get(), 1, "single-entry tail was re-read");
        assert_eq!(index.slots.get(&20), Some(&0));
        assert_eq!(index.snapshot, [20]);
        assert_eq!(index.find(&[20_i64], |&m| m, 20), Some(0));
    }

    /// One spawn appended past the snapshot, then a packet for
    /// a dead mob before the fresh mob's own lookup: absence is
    /// proven by verifying the snapshot prefix (counted via
    /// `id_of` calls: the tail check plus the prefix — a live
    /// slot removed beforehand stays missing, so no rebuild
    /// rehashed the index), the tail slot is added and the
    /// snapshot extended, and a present prefix id whose slot
    /// was lost is answered and repaired the same way. Before,
    /// any growth past the snapshot forced a rebuild for an
    /// absent or slotless lookup. A list that grew by an
    /// insertion instead of an append no longer matches the
    /// prefix and still rebuilds, answering exactly.
    #[test]
    fn an_absent_lookup_after_a_single_append_does_not_rebuild() {
        use std::cell::Cell;
        let calls = Cell::new(0usize);
        let counted = |m: &i64| {
            calls.set(calls.get() + 1);
            *m
        };
        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, 20, 30];
        index.rebuild(&ids, |&m| m);
        index.slots.remove(&20);
        ids.push(40);
        assert_eq!(index.find(&ids, counted, 99), None);
        assert_eq!(
            calls.get(),
            ids.len(),
            "absent after one append paid a rebuild"
        );
        assert!(!index.slots.contains_key(&20));
        assert_eq!(index.slots.get(&40), Some(&3));
        assert_eq!(index.snapshot, ids);
        // Present slotless prefix id after another append.
        ids.push(50);
        calls.set(0);
        assert_eq!(index.find(&ids, counted, 20), Some(1));
        assert_eq!(
            calls.get(),
            ids.len(),
            "slotless id after one append paid a rebuild"
        );
        assert_eq!(index.slots.get(&20), Some(&1));
        assert_eq!(index.snapshot, ids);
        // Insertion instead of append: the prefix mismatch
        // rebuilds and leaves the cache exact.
        ids.insert(1, 60);
        assert_eq!(index.find(&ids, |&m| m, 99), None);
        assert_eq!(index.snapshot, ids);
        assert_eq!(index.slots.len(), ids.len());
        assert_eq!(index.cached(&ids, |&m| m, 60), Some(1));
    }

    /// A spawn burst appended past the snapshot, then a packet
    /// for a dead mob: the segment scan plus snapshot-prefix
    /// verification proves absence (counted via `id_of` calls:
    /// the tail check, the segment and the prefix — a live
    /// slot removed beforehand stays missing, so no rebuild
    /// rehashed the index), the burst slots are cached and the
    /// snapshot extended, so the repeated absent lookup takes
    /// the equal-length proof. Before, a burst-scan miss always
    /// rebuilt. A burst on a list whose prefix no longer
    /// matches still rebuilds and answers exactly.
    #[test]
    fn an_absent_lookup_after_a_spawn_burst_does_not_rebuild() {
        use std::cell::Cell;
        let calls = Cell::new(0usize);
        let counted = |m: &i64| {
            calls.set(calls.get() + 1);
            *m
        };
        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, 20, 30];
        index.rebuild(&ids, |&m| m);
        index.slots.remove(&20);
        ids.extend([40, 50, 60]);
        assert_eq!(index.find(&ids, counted, 99), None);
        assert_eq!(
            calls.get(),
            ids.len(),
            "absent after a burst paid a rebuild"
        );
        assert!(!index.slots.contains_key(&20));
        assert_eq!(index.slots.get(&40), Some(&3));
        assert_eq!(index.slots.get(&50), Some(&4));
        assert_eq!(index.slots.get(&60), Some(&5));
        assert_eq!(index.snapshot, ids);
        // Repeated absent: equal-length snapshot proof now.
        calls.set(0);
        assert_eq!(index.find(&ids, counted, 99), None);
        assert_eq!(calls.get(), ids.len());
        assert!(!index.slots.contains_key(&20));
        assert_eq!(index.find(&ids, |&m| m, 20), Some(1));
        // Head swapped and more appended: prefix mismatch
        // rebuilds and leaves the cache exact.
        ids[0] = 70;
        ids.extend([80, 90]);
        assert_eq!(index.find(&ids, |&m| m, 99), None);
        assert_eq!(index.snapshot, ids);
        assert_eq!(index.slots.len(), ids.len());
        assert_eq!(index.cached(&ids, |&m| m, 70), Some(0));
        assert_eq!(index.cached(&ids, |&m| m, 90), Some(7));
    }

    /// A snapshot scan that hits a mismatch hands its exact part
    /// and the mismatch entry's own id to the rebuild: counted
    /// via `id_of` calls, the rebuild records those leading
    /// entries from the dense snapshot and the mismatch entry
    /// from the handed-over key instead of touching any of
    /// those mobs a second time, on all three scan paths (the
    /// equal-length absent proof, the spawn-burst growth proof,
    /// and the single-append proof). Before, each rebuild
    /// re-read the mismatch entry on top of the scan (7, 8 and
    /// 5 calls for the three cases below; re-reading the whole
    /// verified prefix before that cost 11, 11 and 6). A
    /// sentinel slot's eviction proves the rebuild still ran,
    /// and the cache it leaves — exact-prefix and mismatch
    /// slots included — is exact for the current list.
    #[test]
    fn a_snapshot_scan_mismatch_rebuilds_without_rereading_the_exact_prefix() {
        use std::cell::Cell;
        let calls = Cell::new(0usize);
        let counted = |m: &i64| {
            calls.set(calls.get() + 1);
            *m
        };
        // Equal length, tail preserved, middle entry replaced:
        // the tail check and the absent scan up to the mismatch
        // are the only reads (the rebuild records the exact
        // prefix from the snapshot, the mismatch entry from the
        // scan's key, and reuses the tail read).
        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, 20, 30, 40, 50, 60];
        index.rebuild(&ids, |&m| m);
        index.slots.remove(&10);
        index.slots.insert(777, 0);
        ids[4] = 99;
        assert_eq!(index.find(&ids, counted, 77), None);
        assert_eq!(calls.get(), 6, "exact prefix or mismatch was re-read");
        assert!(!index.slots.contains_key(&777));
        assert_eq!(index.slots.len(), ids.len());
        assert_eq!(index.snapshot, ids);
        assert_eq!(index.cached(&ids, |&m| m, 10), Some(0));
        assert_eq!(index.cached(&ids, |&m| m, 99), Some(4));
        assert_eq!(index.cached(&ids, |&m| m, 60), Some(5));
        assert_eq!(index.find(&ids, |&m| m, 50), None);
        // Spawn burst past a prefix whose last entry was
        // replaced: the tail check, the segment scan and the
        // prefix verification up to the mismatch are the only
        // reads (segment, mismatch and tail reads are reused).
        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, 20, 30, 40];
        index.rebuild(&ids, |&m| m);
        index.slots.remove(&10);
        index.slots.insert(777, 0);
        ids[3] = 99;
        ids.extend([50, 60, 70]);
        calls.set(0);
        assert_eq!(index.find(&ids, counted, 77), None);
        assert_eq!(calls.get(), 7, "exact prefix or mismatch was re-read");
        assert!(!index.slots.contains_key(&777));
        assert_eq!(index.slots.len(), ids.len());
        assert_eq!(index.snapshot, ids);
        assert_eq!(index.cached(&ids, |&m| m, 10), Some(0));
        assert_eq!(index.cached(&ids, |&m| m, 99), Some(3));
        assert_eq!(index.cached(&ids, |&m| m, 70), Some(6));
        // Single append past a prefix whose second entry was
        // replaced: the tail check, the verification up to the
        // mismatch, and the rebuild reading only the entry
        // after the mismatch.
        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, 20, 30];
        index.rebuild(&ids, |&m| m);
        index.slots.remove(&10);
        index.slots.insert(777, 0);
        ids[1] = 99;
        ids.push(40);
        calls.set(0);
        assert_eq!(index.find(&ids, counted, 77), None);
        assert_eq!(calls.get(), 4, "exact prefix or mismatch was re-read");
        assert!(!index.slots.contains_key(&777));
        assert_eq!(index.slots.len(), ids.len());
        assert_eq!(index.snapshot, ids);
        assert_eq!(index.cached(&ids, |&m| m, 10), Some(0));
        assert_eq!(index.cached(&ids, |&m| m, 99), Some(1));
        assert_eq!(index.cached(&ids, |&m| m, 40), Some(3));
    }

    /// A spawn-burst entry found while the slot map sits exactly
    /// at its bound, with no slot of its own to replace, still
    /// prune-rebuilds — but that rebuild records the segment
    /// keys the burst scan already read instead of touching
    /// those mobs again: counted via `id_of` calls, the tail
    /// check, the segment scan and the rebuild's prefix before
    /// the segment read every entry exactly once. Before, the
    /// rebuild re-read the whole scanned segment on top of
    /// that. The stale slots that filled the map to the bound
    /// are evicted and the cache left behind is exact.
    #[test]
    fn a_burst_entry_found_at_the_bound_rebuilds_without_rereading_the_segment() {
        use std::cell::Cell;
        let mut index = IdIndex::<i64>::default();
        let mut ids = vec![10_i64, 20, 30];
        index.rebuild(&ids, |&m| m);
        ids.extend([40, 50, 60]);
        // Fill the map to the bound for the grown list
        // (2 * 6 + 32 = 44 slots) with stale entries, so the
        // burst segment cannot be cached slot by slot and the
        // found entry owns no slot to replace.
        for stale in 0..41_i64 {
            index.slots.insert(1000 + stale, 0);
        }
        assert_eq!(index.slots.len(), slot_bound(ids.len()));
        let calls = Cell::new(0usize);
        let counted = |m: &i64| {
            calls.set(calls.get() + 1);
            *m
        };
        assert_eq!(index.find(&ids, counted, 40), Some(3));
        assert_eq!(
            calls.get(),
            ids.len(),
            "burst segment was re-read by the at-bound rebuild"
        );
        assert_eq!(index.slots.len(), ids.len());
        assert!(!index.slots.contains_key(&1000));
        assert_eq!(index.snapshot, ids);
        assert_eq!(index.cached(&ids, |&m| m, 40), Some(3));
        assert_eq!(index.cached(&ids, |&m| m, 50), Some(4));
        assert_eq!(index.cached(&ids, |&m| m, 60), Some(5));
        assert_eq!(index.find(&ids, |&m| m, 99), None);
    }

    /// A burst entry found while the slot map has room for its
    /// own slot but not for the whole segment: only that slot
    /// is repaired, so the scan stops at the found entry
    /// instead of reading the rest of the segment and
    /// discarding its keys. Counted via `id_of` calls — the
    /// tail check plus the burst head alone (a sentinel slot
    /// survives, so no rebuild ran, and the segment remainder
    /// stays uncached). Before, the scan read all nineteen
    /// segment entries on top of the tail check for the same
    /// single repaired slot. The same early stop on a segment
    /// longer than the stack keys (a hundred scanned entries
    /// on a four-hundred-mob snapshot) likewise reads only
    /// the tail and the segment head, so the heap spill
    /// buffer is never reached. Later lookups still answer
    /// exactly, including a remainder entry and an absent id.
    #[test]
    fn a_burst_entry_found_without_room_for_the_segment_stops_the_scan() {
        use std::cell::Cell;
        let mut index = IdIndex::<i64>::default();
        let mut ids: Vec<i64> = (0..100).collect();
        index.rebuild(&ids, |&m| m);
        ids.extend(100..120);
        // Bound for 120 entries is 272 slots and the segment
        // before the tail holds 19: at 260 slots the segment
        // plus tail (20) no longer fits, but one slot does.
        for stale in 0..160_i64 {
            index.slots.insert(1000 + stale, 0);
        }
        assert_eq!(index.slots.len(), 260);
        let calls = Cell::new(0usize);
        let counted = |m: &i64| {
            calls.set(calls.get() + 1);
            *m
        };
        assert_eq!(index.find(&ids, counted, 100), Some(100));
        assert_eq!(
            calls.get(),
            2,
            "burst scan read segment keys it then discarded"
        );
        assert_eq!(index.slots.get(&100), Some(&100));
        assert_eq!(index.slots.get(&1000), Some(&0));
        assert!(!index.slots.contains_key(&110));
        assert!(index.slots.len() <= slot_bound(ids.len()));
        for id in [0_i64, 99, 100, 110, 119, 999] {
            assert_eq!(
                index.find(&ids, |&m| m, id),
                ids.iter().position(|&m| m == id),
                "id {id}"
            );
        }
        // Segment past the stack keys: the window scans the
        // hundred entries before the tail of a six-hundred
        // list grown from a four-hundred snapshot, and the
        // bound (1232) leaves room for one slot at 1200 but
        // not for the segment plus tail (101).
        let mut index = IdIndex::<i64>::default();
        let mut ids: Vec<i64> = (0..400).collect();
        index.rebuild(&ids, |&m| m);
        ids.extend(400..600);
        for stale in 0..800_i64 {
            index.slots.insert(10_000 + stale, 0);
        }
        assert_eq!(index.slots.len(), 1200);
        assert_eq!(slot_bound(ids.len()), 1232);
        calls.set(0);
        assert_eq!(index.find(&ids, counted, 499), Some(499));
        assert_eq!(
            calls.get(),
            2,
            "burst scan past the stack keys read discarded keys"
        );
        assert_eq!(index.slots.get(&499), Some(&499));
        assert_eq!(index.slots.get(&10_000), Some(&0));
        assert!(!index.slots.contains_key(&550));
        assert!(index.slots.len() <= slot_bound(ids.len()));
        for id in [0_i64, 399, 499, 550, 599, 999] {
            assert_eq!(
                index.find(&ids, |&m| m, id),
                ids.iter().position(|&m| m == id),
                "id {id}"
            );
        }
    }

    /// A position past `u32::MAX` is never cached truncated (it would
    /// name a different entry); the boundary itself still caches.
    #[cfg(target_pointer_width = "64")]
    #[test]
    fn a_position_past_u32_max_is_not_cached_truncated() {
        assert_eq!(slot_of(u32::MAX as usize), Some(u32::MAX));
        assert_eq!(slot_of(u32::MAX as usize + 1), None);
    }
}
