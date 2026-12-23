//! When a block entity's ticker joined `Level.blockEntityTickers`, as one
//! number that rises with every join, whatever the kind.
//!
//! Vanilla keeps every ticker in one list and ticks it in join order.
//! Horizon keeps moving pistons (`horizon_world`'s `Ticks`) apart from the
//! container block entities (`src/containers.rs`), so the kinds that tick
//! in production each take a number here when their ticker joins, and
//! their passes order by it:
//!
//! - the moving piston, in `Ticks::add_moving_piston` (also the
//!   replaced-ticker identity check);
//! - the furnace family, brewing stand and hopper, stamped by
//!   `BlockEntity::join_ticker_seq` at creation/materialisation/load in
//!   `src/containers.rs` and ticked in one merged pass sorted by
//!   [`join_order_key`] in `ContainerStore::tick_all_composter` — a hopper
//!   that joined before the furnace above it ticks before it;
//! - the campfire, stamped the same way and ticked in join order among
//!   campfires in `tick_containers` (`src/server.rs`).
//!
//! Parked, stated plainly: the three passes (moving pistons in the
//! bridged block-entity pass, containers, then campfires) are not yet
//! one merged walk, so a piston's or campfire's number does not yet
//! interleave its tick with the container kinds' in the same tick —
//! the numbers are comparable and the container kinds' cross-kind
//! order is live, but the full single-list walk vanilla runs is not.
//! [`sort_merged_walk`] is that walk's ordering step, ready here: one
//! plan of entries from every kind, sorted by join number. Routing
//! the three passes through it (one plan, dispatched in sorted
//! order) is the integrator's wiring, not done by this module alone.
//! Other block-entity kinds with vanilla tickers (beacon, crafter,
//! sculk, ...) take no number until their tick dispatch exists here.
//!
//! This is not the scheduled-tick sequence: `sub_tick_order` on a
//! `ScheduledTick` (and the server's own scheduled-tick counter feeding it)
//! orders due block/fluid ticks, a different vanilla list, and numbers from
//! the two sequences must never be compared.
//!
//! One counter for the process, so two levels' numbers compare too; only
//! their order within a level means anything, gaps left by other levels or
//! kinds are expected, and 0 is never handed out: a stored 0 is the
//! not-yet-joined sentinel [`join_order_key`] recognises, however the
//! storing kind spelled its initial id (the moving piston's constructors
//! write a literal 0, which `add_moving_piston` overwrites with [`next`]
//! before the ticker is stored; a container `BlockEntity` starts at 0
//! until its join point stamps it). The sentinel itself stays
//! module-private: no caller anywhere reads it, so nothing outside this
//! module may come to depend on its value.

use std::sync::atomic::{AtomicU64, Ordering};

/// The number a ticker keeps until it joins: never handed out by [`next`],
/// so a stored `UNASSIGNED` can never be mistaken for a joined ticker.
///
/// Module-private on purpose: no caller anywhere reads it (every taker —
/// the moving piston and the container `BlockEntity` kinds alike — is
/// constructed with a literal 0 that its join point overwrites with
/// [`next`]), and [`join_order_key`] is the one public place that
/// interprets a stored id, so the sentinel's value is this module's
/// alone to change.
///
/// A raw `<` on stored ids is *not* join order: `UNASSIGNED` is 0, so it
/// would sort before every joined ticker even though it never joined.
/// Order stored ids by [`join_order_key`] instead.
const UNASSIGNED: u64 = 0;

/// The join-order key of a stored ticker id: joined tickers in the order
/// they took their numbers, and a still-unassigned (stored 0) ticker after all
/// of them (it is not in `blockEntityTickers` yet, so it must never tick
/// before one that is). Equal keys are the same ticker, or two unassigned
/// ones, whose relative order this sequence does not decide — a stable
/// sort keeps whatever order the caller already had them in.
///
/// This module is the single owner of that ordering: callers sorting or
/// comparing stored ids use this key rather than restating where the
/// sentinel falls.
#[must_use = "the key only orders tickers when the caller sorts or compares by it"]
#[inline]
pub fn join_order_key(id: u64) -> (bool, u64) {
    (id == UNASSIGNED, id)
}

/// The same order as [`join_order_key`] in one word, for the ranks
/// [`sort_merged_walk`] caches per entry: subtracting 1 maps every
/// joined id `1..=u64::MAX` onto `0..=u64::MAX - 1` in order, and the
/// unassigned 0 wraps onto `u64::MAX`, after all of them — where a naive
/// "unassigned is `u64::MAX`" key would collide with a ticker that
/// really took `u64::MAX` and leave their order to chance. Half the
/// cached bytes of the `(bool, u64)` pair (which pads to 16), and
/// `order_by_ranks` packs the rank with the starting index into the
/// same word whenever the ids fit `u32`; the public key stays the
/// pair callers already sort and compare by.
#[inline]
fn join_order_rank(id: u64) -> u64 {
    id.wrapping_sub(1)
}

/// Plans up to this many entries keep their extracted ranks on the
/// stack (64 slots of 8 bytes: a bounded 512 bytes) instead of
/// paying a heap allocation every walk; only larger plans allocate
/// their rank buffer. Shared by the extraction buffer in
/// [`sort_merged_walk`] and the fallback's starting-index buffer in
/// `order_by_ranks`, so a stack-sized plan stays allocation-free
/// even when an id past `u32::MAX` ends packing — the two buffers
/// must agree on where "stack-sized" ends, or the fallback would
/// heap-allocate for a plan whose ranks never left the stack.
const STACK_RANKS: usize = 64;

/// Order one merged walk: plan entries from every ticker kind, sorted
/// into the single join order vanilla's `blockEntityTickers` list
/// runs, whatever kind each entry is.
///
/// `id` extracts an entry's stored ticker number; the entry itself is
/// the caller's dispatch payload (a kind tag plus position, a
/// reference, ...), so kinds living in different stores merge into
/// one plan without this module knowing any of them. Joined numbers
/// are unique across kinds, so their order here is total — a piston
/// that joined between two containers ticks between them. A
/// still-unassigned entry (stored 0, not joined yet) sorts after
/// every joined one, and equal numbers keep the caller's relative
/// order, so unassigned entries trail in the order they were handed
/// over. Ordering only: ticking the entries in the resulting order
/// stays the caller's dispatch.
///
/// `id` is called exactly once per entry and the extracted numbers
/// are the ones sorted by: an extractor that looks the number up in
/// another store is not re-run per comparison, and an entry whose
/// stored number changes while the plan is being ordered (it left
/// and rejoined, taking a fresh number) is still placed by the one
/// number extracted for it, never by two different numbers in two
/// comparisons. The extractor may be stateful (`FnMut`): one that
/// walks a parallel array of stored numbers in step with the entries
/// works, where an `Fn`-only signature forced interior mutability on
/// the caller for no reason.
pub fn sort_merged_walk<T>(entries: &mut [T], mut id: impl FnMut(&T) -> u64) {
    // Degenerate plans are already a walk. Still extract the single
    // entry's number, so "exactly once per entry" holds for every
    // length, but allocate nothing for it.
    if entries.len() <= 1 {
        if let Some(entry) = entries.first() {
            let _ = id(entry);
        }
        return;
    }
    // The smallest plans (the common per-tick case: a handful of
    // tickers near a player) skip the packed-rank buffer and the
    // unstable sort entirely: ranks alone on the stack (64 bytes),
    // then a stable insertion sort by rank. The cutoff is where
    // insertion's worst case (28 comparisons at 8, a reversed
    // plan) still beats that machinery; past it the packed-rank
    // path below bounds the work by its sort, whatever the plan's
    // shape. Extraction still finishes before any entry moves, so
    // an extractor panic leaves a small plan untouched exactly as
    // on the other paths.
    //
    // The insertion sort moves starting indices (`u8`, one byte
    // each), never the entries: sorting the entries directly paid
    // up to 28 payload swaps for a reversed 8-plan — three payload
    // moves per swap, however large the caller's dispatch payload
    // is — where the index sort pays at most 28 one-byte shifts
    // (one assignment each, not a swap's three); the rotation
    // below then lands the entries by swaps along each cycle,
    // the same landing the larger plans use.
    const INSERTION_RANKS: usize = 8;
    if entries.len() <= INSERTION_RANKS {
        // The rank slots start zeroed (a bounded 64 bytes):
        // extraction overwrites every slot below the plan length
        // and the insertion sort reads only those, so the zeros
        // past a shorter plan are never read. Reading truly
        // uninitialised slots back would need the very operations
        // this crate forbids, so the bounded zeroing stays. Had
        // the extractor panicked, the plan stays untouched:
        // extraction finishes before any entry moves.
        let mut ranks = [0u64; INSERTION_RANKS];
        let mut tracker = RankTracker::new(false);
        for (entry, slot) in entries.iter().zip(ranks.iter_mut()) {
            *slot = tracker.observe_rank(id(entry));
        }
        if !tracker.sorted {
            // Starting indices in stable rank order. Strict `>`
            // is the stability: equal ranks, the unassigned ones
            // included, keep the caller's order.
            // The identity order as one literal: the loop that
            // wrote each starting index into a zeroed array paid
            // a pass over the plan to produce exactly these
            // bytes, and only the first `entries.len()` of them
            // are ever read, so a shorter plan's trailing
            // indices are inert.
            let mut order = [0u8, 1, 2, 3, 4, 5, 6, 7];
            for index in 1..entries.len() {
                // `order[index]` still holds `index`: earlier passes
                // only rewrite positions up to their own index, so
                // the entry being inserted is the one that started
                // here and its rank is read once, not re-loaded
                // through `order` on every comparison. Greater
                // predecessors shift one slot right (one assignment
                // each) instead of swapping past it (three), and
                // the strict `>` keeps equal ranks in caller order.
                // Extraction wrote every rank slot below
                // `entries.len()` before this sort began, and
                // both indexed reads below stay under it —
                // `index` by the loop range, `order[at - 1]`
                // because `order` only ever holds starting
                // indices of this plan.
                let rank = ranks[index];
                let mut at = index;
                while at > 0 {
                    let predecessor = ranks[order[at - 1] as usize];
                    if predecessor <= rank {
                        break;
                    }
                    order[at] = order[at - 1];
                    at -= 1;
                }
                order[at] = index as u8;
            }
            // `order[at]` is where the entry that belongs at `at`
            // started; the shared rotation lands them by swaps
            // along each cycle.
            rotate_by_sources(
                entries,
                &mut order[..entries.len()],
                |&source: &u8| source as usize,
                |slot: &mut u8, at| *slot = at as u8,
            );
        }
        return;
    }
    // Each entry's slot value, in entry order: extraction packs
    // the rank and starting index into one word as it goes (or,
    // past `u32` ids, leaves plain ranks for the index ordering
    // in `order_by_ranks`),
    // with the starting index as tie-break, so the unstable sort
    // there (no merge scratch buffer, unlike the stable sort)
    // still yields exactly the stable order — equal ranks, the
    // unassigned ones included, keep the caller's relative order.
    // Plans up to the cutoff keep those ranks on the stack instead
    // of paying a heap allocation every walk; only larger plans
    // allocate their rank buffer (and a larger plan whose packing
    // ends early pays the fallback's second buffer too — see
    // `order_by_ranks`). The cutoff is `STACK_RANKS` slots of 8
    // bytes: a bounded 512 bytes of stack (the old `(rank, index)`
    // tuple buffer paid twice that, and twice the bytes moved per
    // sort swap), so the 33..=64 plans that used to allocate on
    // every walk still do not, without an unbounded stack buffer.
    // The slots start zeroed — a bounded 512 bytes — and
    // extraction overwrites every slot below the plan length;
    // the heap path below avoids even that by collecting.
    if entries.len() <= STACK_RANKS {
        let mut keyed = [0u64; STACK_RANKS];
        let keyed = &mut keyed[..entries.len()];
        let (sorted, packed, packed_prefix) = extract_ranks(entries, keyed, &mut id);
        order_by_ranks(entries, keyed, sorted, packed, packed_prefix);
    } else {
        // Collect the ranks instead of allocating a zeroed buffer
        // and filling it: extraction overwrites every slot, so
        // zeroing first is a second full write of the buffer —
        // memory traffic that grows with the plan — for values
        // nothing ever reads. The iterator's exact size hint
        // still allocates exactly once, and each slot is written
        // exactly once, by the extraction itself.
        let mut tracker = RankTracker::new(entries.len() <= u32::MAX as usize);
        let mut keyed: Vec<u64> = entries
            .iter()
            .enumerate()
            .map(|(index, entry)| tracker.observe(id(entry), index))
            .collect();
        order_by_ranks(
            entries,
            &mut keyed,
            tracker.sorted,
            tracker.packed,
            tracker.packed_prefix,
        );
    }
}

/// Tracks extraction for every rank buffer (the insertion path's
/// stack ranks, the stack slice `extract_ranks` fills and the heap
/// `Vec` `sort_merged_walk` collects), so the rank and the
/// already-ordered verdict are computed one way, in one place,
/// whichever buffer holds them.
struct RankTracker {
    /// Whether the ranks observed so far already rise in entry
    /// order, tracked during extraction so an already-ordered
    /// plan needs no second scan to prove it.
    sorted: bool,
    /// Whether every id observed so far fits `u32` (and the plan
    /// fits `u32` entries, decided once by the caller), so each
    /// slot already holds its rank packed with its starting
    /// index in one word — packed by `observe` itself, not by a
    /// second read-modify-write pass over the whole buffer in
    /// `order_by_ranks`. The unassigned 0 fits: its rank
    /// (`u64::MAX`) truncates to the packed high half
    /// `u32::MAX`, after every joined rank that fits (at most
    /// `u32::MAX - 1`, from id `u32::MAX`).
    packed: bool,
    /// How many leading slots hold packed keys, recorded once
    /// at the entry where packing ends: while `packed` still
    /// holds this stays 0 and is never read (`order_by_ranks`
    /// only consults it on the unpacked path), so extraction
    /// pays no per-entry store to keep it current. Once an id
    /// past `u32::MAX` ends packing, the remaining slots hold
    /// plain ranks and `order_by_ranks` rebuilds this prefix's
    /// ranks from the packed high halves — exact, because a
    /// packed joined rank (at most `u32::MAX - 1`) survives
    /// whole in the high half and only the unassigned rank
    /// truncates, to the otherwise unreachable high half
    /// `u32::MAX`. A tracker that never packed (a plan past
    /// `u32::MAX` entries) keeps the initial 0: no prefix.
    packed_prefix: usize,
    previous: u64,
}

impl RankTracker {
    fn new(packed: bool) -> Self {
        Self {
            sorted: true,
            packed,
            packed_prefix: 0,
            // The smallest rank there is (stored id 1), so the
            // first entry observed can never make the plan
            // unsorted and needs no first-entry special case in
            // `observe`: `previous <= rank` already holds for it.
            previous: 0,
        }
    }

    /// The plain rank of the next entry, for the insertion path,
    /// which compares ranks directly and never packs: it pays
    /// no `u32`-fit check per entry.
    #[inline]
    fn observe_rank(&mut self, id: u64) -> u64 {
        let rank = join_order_rank(id);
        self.sorted &= self.previous <= rank;
        self.previous = rank;
        rank
    }

    /// The slot value for the entry at `index`: its rank packed
    /// with `index` while packing lasts, else the plain rank.
    /// The sorted verdict always compares plain ranks, packed
    /// or not, so an already-ordered plan is recognised either
    /// way and needs no unpacking.
    #[inline]
    fn observe(&mut self, id: u64, index: usize) -> u64 {
        let rank = join_order_rank(id);
        self.sorted &= self.previous <= rank;
        self.previous = rank;
        if self.packed {
            if id <= u64::from(u32::MAX) {
                return ((rank as u32 as u64) << 32) | index as u64;
            }
            // Packing ends at this entry: the `index` slots
            // before it are the packed prefix, this slot and
            // every later one hold plain ranks. Recording the
            // prefix only here, instead of rewriting it (and
            // re-clearing `packed` after the break) on every
            // entry, keeps the per-entry extraction loop free
            // of stores nothing reads until the walk is ordered.
            self.packed = false;
            self.packed_prefix = index;
        }
        rank
    }
}

/// Fill every slot of `keyed` with its entry's packed key or
/// plain rank (see [`RankTracker::observe`]), calling `id`
/// exactly once per entry in entry order. Returns whether the
/// ranks already rise in entry order, whether every slot is
/// packed, and — once packing has ended — how many leading
/// slots are packed (see [`RankTracker::packed_prefix`]). The slots
/// arrive zeroed and each is overwritten exactly once, by this
/// fill; if `id` panics partway, the slots written so far are
/// simply never read (the caller only reads the buffer after
/// this returns).
fn extract_ranks<T>(
    entries: &[T],
    keyed: &mut [u64],
    id: &mut impl FnMut(&T) -> u64,
) -> (bool, bool, usize) {
    // A hard assert, not a debug one: the `zip` below would
    // silently truncate to the shorter side in a release build,
    // so a mismatched buffer would extract only a prefix of the
    // entries — breaking the exactly-once extraction
    // `sort_merged_walk` promises — and could still report that
    // prefix sorted, leaving the unextracted tail in whatever
    // order it arrived. Failing closed here, before the
    // extractor runs at all, costs one length comparison per
    // walk and matches the hard assert `rotate_by_sources`
    // already makes on the same one-slot-per-entry invariant.
    assert_eq!(entries.len(), keyed.len());
    let mut tracker = RankTracker::new(entries.len() <= u32::MAX as usize);
    for (index, (entry, slot)) in entries.iter().zip(keyed.iter_mut()).enumerate() {
        *slot = tracker.observe(id(entry), index);
    }
    (tracker.sorted, tracker.packed, tracker.packed_prefix)
}

/// Order `entries` by the slot values extraction left in
/// `keyed`, one per entry in entry order: packed keys when
/// `packed`, else a packed prefix of `packed_prefix` slots
/// followed by plain ranks.
fn order_by_ranks<T>(
    entries: &mut [T],
    keyed: &mut [u64],
    sorted: bool,
    packed: bool,
    packed_prefix: usize,
) {
    // The one-slot-per-entry invariant is checked before the
    // sorted early return, and with a hard assert: a mismatched
    // buffer handed in with `sorted` set used to return silently
    // even in debug builds (the old debug assert sat below the
    // return), and in release builds the unsorted paths only
    // tripped over the mismatch later, inside
    // `rotate_by_sources`, after the keyed buffer had already
    // been sorted or its packed prefix rebuilt. Failing closed
    // here leaves both slices untouched, for one length
    // comparison per walk.
    assert_eq!(entries.len(), keyed.len());
    // A plan already in join order (one kind's entries collected in
    // the order they joined, say) needs no sort and no permutation.
    if sorted {
        return;
    }
    if packed {
        // Extraction already packed each rank into the high half
        // of its slot and its starting index into the low half,
        // so sorting the one-word keys is all that remains: half
        // the buffer bytes of the `(rank, index)` tuple this
        // replaced (8 per entry, not 16 — the stack buffer and
        // the heap allocation alike), half the bytes moved per
        // sort swap, and no separate packing pass re-reading and
        // rewriting every slot, with the index tie-break making
        // the unstable sort yield exactly the stable order. The
        // packing is exact because `packed` means every id fits
        // `u32` and the plan fits `u32` entries: a joined rank
        // is then at most `u32::MAX - 1` and survives the
        // truncation whole, while the unassigned rank `u64::MAX`
        // truncates to `u32::MAX`, after every joined entry —
        // the one-word order [`join_order_rank`] already
        // guarantees, kept.
        keyed.sort_unstable();
        // The mark overwrites the whole key, not just its low
        // half: the sort is done, so the rank in the high half
        // is dead, and a marked slot is only ever read back
        // through `source` (its low half) by the rotation's
        // outer loop checking it is settled. Preserving the
        // high half paid a load, an AND and an OR per moved
        // entry for bits nothing reads again.
        rotate_by_sources(
            entries,
            keyed,
            |key: &u64| (*key & 0xffff_ffff) as usize,
            |key: &mut u64, at| *key = at as u64,
        );
    } else {
        // An id past `u32::MAX` (the counter has handed out more
        // than four billion numbers; its rank `u32::MAX` would
        // collide with the unassigned packed high half) or a
        // plan past `u32::MAX` entries (the index would not fit
        // the low half): rebuild the packed prefix's plain ranks
        // from their high halves (exact — see
        // [`RankTracker::packed_prefix`]; a plan past `u32::MAX`
        // entries never packed, so its prefix is empty), then
        // order by the rebuilt plain ranks with the starting
        // index as tie-break. The ranks are already extracted, so
        // the extractor is not re-run, and the order is the same
        // stable one the packed path gives.
        for slot in &mut keyed[..packed_prefix] {
            let high = *slot >> 32;
            *slot = if high == u64::from(u32::MAX) {
                u64::MAX
            } else {
                high
            };
        }
        if keyed.len() <= STACK_RANKS {
            // A stack-sized plan must not heap-allocate just
            // because packing ended: its ranks never left the
            // stack, so sort one-byte starting indices by them
            // on the stack too (64 bytes), instead of paying
            // the heap index buffer larger plans below do. The
            // comparisons read the ranks through the indices —
            // the rank buffer is stack-hot at this size — and
            // the index tie-break
            // keeps equal ranks, the unassigned ones included,
            // in the caller's order. Every index fits `u8`
            // because the plan fits `STACK_RANKS`.
            // The identity order as one literal, as on the
            // insertion path: zeroing the buffer and then
            // writing each starting index into it paid a pass
            // over the plan to produce exactly these bytes, and
            // only the first `keyed.len()` are ever read, so a
            // shorter plan's trailing indices are inert.
            let mut order = [
                0, 1, 2, 3, 4, 5, 6, 7,
                8, 9, 10, 11, 12, 13, 14, 15,
                16, 17, 18, 19, 20, 21, 22, 23,
                24, 25, 26, 27, 28, 29, 30, 31,
                32, 33, 34, 35, 36, 37, 38, 39,
                40, 41, 42, 43, 44, 45, 46, 47,
                48, 49, 50, 51, 52, 53, 54, 55,
                56, 57, 58, 59, 60, 61, 62, 63,
            ];
            order[..keyed.len()].sort_unstable_by(|&a, &b| {
                // `a` and `b` are starting indices from the
                // identity literal above — every value in the
                // sorted prefix is below `keyed.len()`, and the
                // sort only reorders them — so both indexed
                // rank reads are in bounds.
                let (rank_a, rank_b) = (keyed[a as usize], keyed[b as usize]);
                rank_a.cmp(&rank_b).then_with(|| a.cmp(&b))
            });
            rotate_by_sources(
                entries,
                &mut order[..keyed.len()],
                |&source: &u8| source as usize,
                |slot: &mut u8, at| *slot = at as u8,
            );
            return;
        }
        if keyed.len() <= u32::MAX as usize {
            // Larger plans sort four-byte starting indices by
            // the ranks already in `keyed`, the heap analogue
            // of the stack branch above: the second buffer this
            // rare path pays (and the bytes moved per sort
            // swap) is a quarter of the `(rank, index)` tuple
            // buffer it replaces — 4 bytes per entry, not 16 —
            // and building it copies no rank a second time.
            // Comparisons read the ranks through the indices;
            // `keyed` is the buffer extraction just wrote, and
            // the index tie-break keeps equal ranks, the
            // unassigned ones included, in the caller's order.
            // Every index (and every position `mark` writes
            // back) fits `u32` because the plan fits
            // `u32::MAX` entries.
            let mut order: Vec<u32> = (0..keyed.len()).map(|index| index as u32).collect();
            order.sort_unstable_by(|&a, &b| {
                // As in the stack branch, `a` and `b` are
                // starting indices this branch itself filled
                // into `order` — every value is below
                // `keyed.len()`, and the sort only reorders
                // them — so both indexed rank reads are in
                // bounds.
                let (rank_a, rank_b) = (keyed[a as usize], keyed[b as usize]);
                rank_a.cmp(&rank_b).then_with(|| a.cmp(&b))
            });
            rotate_by_sources(
                entries,
                &mut order,
                |&source: &u32| source as usize,
                |slot: &mut u32, at| *slot = at as u32,
            );
            return;
        }
        // A plan past `u32::MAX` entries: no index fits four
        // bytes, so pair each rank with its starting index in
        // a tuple buffer instead.
        let mut tuple: Vec<(u64, usize)> = keyed
            .iter()
            .enumerate()
            .map(|(index, &rank)| (rank, index))
            .collect();
        tuple.sort_unstable();
        rotate_by_sources(
            entries,
            &mut tuple,
            |slot: &(u64, usize)| slot.1,
            |slot: &mut (u64, usize), at| slot.1 = at,
        );
    }
}

/// Land `entries` in the order `sources` describes, in place:
/// `source` reads where the entry that belongs at a slot started,
/// and `mark` rewrites a slot's source to its own position as it
/// is filled, so the outer loop skips settled slots instead of
/// following a stale source out of them. Following sources from
/// a slot swaps each entry toward its final place — a cycle of
/// length L lands in L - 1 swaps — and no destination rewrite
/// pass over every slot is needed first. One rotation for every
/// rank buffer (the insertion path's `u8` order, the packed keys
/// and the index/tuple fallbacks), so the cycle walk and its
/// proof live in one place.
#[inline]
fn rotate_by_sources<T, K>(
    entries: &mut [T],
    sources: &mut [K],
    source: impl Fn(&K) -> usize,
    mark: impl Fn(&mut K, usize),
) {
    // Safe cycle rotation: `sources[at]` says which starting
    // index belongs at `at`; successive swaps along each cycle
    // land every entry, and `mark` records visited slots so
    // each cycle is walked once.
    assert_eq!(entries.len(), sources.len());
    for index in 0..entries.len() {
        if source(&sources[index]) == index {
            continue;
        }
        let mut at = index;
        loop {
            let from = source(&sources[at]);
            mark(&mut sources[at], at);
            if from == index {
                break;
            }
            entries.swap(at, from);
            at = from;
        }
    }
}

/// A join counter. Keeping the state behind this type lets the tests drive
/// a private counter to exhaustion without disturbing (or racing) the
/// numbers production tickers are taking from [`NEXT`].
struct Counter(AtomicU64);

impl Counter {
    const fn new(first: u64) -> Self {
        Self(AtomicU64::new(first))
    }

    /// The counter value after handing out `n`, or `None` once exhausted.
    ///
    /// The counter holds the next number to hand out, except that 0 there
    /// means exhausted: handing out `u64::MAX` (the last valid number)
    /// leaves 0 behind, so no later call can wrap to the unassigned
    /// sentinel, reuse a number, or invert the join order a comparison
    /// relies on.
    fn advance(n: u64) -> Option<u64> {
        // `wrapping_add` is the whole transition: every valid number
        // leaves the next one behind, and `u64::MAX` wraps to
        // `UNASSIGNED`, the exhausted marker the guard then refuses.
        (n != UNASSIGNED).then(|| n.wrapping_add(1))
    }

    #[inline]
    fn next(&self) -> u64 {
        // Relaxed is enough and cheaper where it matters (ARM, the phone
        // build: no acquire/release barriers around the CAS loop). The
        // number guards no data — publishing the ticker that carries it
        // is the caller's own synchronisation — and uniqueness plus
        // rising order come from the atomic read-modify-write itself:
        // every successful CAS takes the value its predecessor left in
        // the counter's modification order, so no two calls share a
        // number and a thread's own numbers rise, barriers or not.
        self.0
            .try_update(Ordering::Relaxed, Ordering::Relaxed, Self::advance)
            .expect("block-entity ticker sequence exhausted")
    }
}

static NEXT: Counter = Counter::new(UNASSIGNED + 1);

/// A number above every one handed out before.
///
/// Numbers are unique and rise in the order calls take them, across threads
/// and levels. The counter fails closed rather than wrapping: exhausting it
/// panics instead of handing out 0 (the unassigned sentinel), reusing a
/// number, or inverting the join order a comparison relies on.
#[must_use = "a ticker number taken but not stored only leaves a gap in the join order"]
#[inline]
pub fn next() -> u64 {
    NEXT.next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_nonzero_unique_and_rising() {
        let (a, b) = (next(), next());
        assert!(a != UNASSIGNED && a < b);
    }

    #[test]
    fn unassigned_never_orders_before_a_joined_ticker() {
        // The sentinel is 0, so a raw sort of stored ids would put a
        // ticker that never joined at the front of the tick order. The
        // join-order key puts it after every joined ticker instead, and
        // leaves joined tickers in number order.
        assert!(join_order_key(UNASSIGNED) > join_order_key(1));
        assert!(join_order_key(UNASSIGNED) > join_order_key(u64::MAX));
        assert!(join_order_key(1) < join_order_key(2));
        assert_eq!(join_order_key(UNASSIGNED), join_order_key(UNASSIGNED));
        let mut ids = [UNASSIGNED, 9, 3, UNASSIGNED, 7];
        ids.sort_by_key(|&id| join_order_key(id));
        assert_eq!(ids, [3, 7, 9, UNASSIGNED, UNASSIGNED]);
    }

    #[test]
    fn stable_sort_keeps_unassigned_relative_order() {
        // Two unassigned tickers share a key, so this sequence does not
        // decide their order: a stable sort by the key must keep the
        // caller's order for them while still moving both behind every
        // joined ticker, and assigned keys must rise strictly with the id
        // across the whole handed-out range, boundaries included.
        let mut labelled = [
            (UNASSIGNED, "first"),
            (2, "b"),
            (UNASSIGNED, "second"),
            (1, "a"),
        ];
        labelled.sort_by_key(|&(id, _)| join_order_key(id));
        assert_eq!(
            labelled,
            [(1, "a"), (2, "b"), (UNASSIGNED, "first"), (UNASSIGNED, "second")]
        );
        for (lo, hi) in [(1, 2), (2, u64::MAX - 1), (u64::MAX - 1, u64::MAX)] {
            assert!(join_order_key(lo) < join_order_key(hi));
        }
    }

    #[test]
    fn merged_walk_interleaves_kinds_by_join_number() {
        // One plan holding every kind, deliberately grouped by kind
        // (the three-pass order): the merged walk must interleave
        // them purely by join number, so a campfire that joined
        // first ticks before a later piston, and unassigned entries
        // (never joined) trail in the caller's order, not at the
        // front where a raw sort of stored ids would put them.
        let mut plan = [
            (9, "piston-late"),
            (4, "piston-early"),
            (7, "furnace"),
            (2, "hopper"),
            (11, "campfire-late"),
            (1, "campfire-first"),
            (UNASSIGNED, "unjoined-a"),
            (UNASSIGNED, "unjoined-b"),
        ];
        sort_merged_walk(&mut plan, |&(id, _)| id);
        assert_eq!(
            plan,
            [
                (1, "campfire-first"),
                (2, "hopper"),
                (4, "piston-early"),
                (7, "furnace"),
                (9, "piston-late"),
                (11, "campfire-late"),
                (UNASSIGNED, "unjoined-a"),
                (UNASSIGNED, "unjoined-b"),
            ]
        );
        // Degenerate plans are already a walk: empty and single-entry
        // (even unassigned) plans pass through unchanged.
        let mut empty: [(u64, &str); 0] = [];
        sort_merged_walk(&mut empty, |&(id, _)| id);
        assert!(empty.is_empty());
        let mut single = [(UNASSIGNED, "only")];
        sort_merged_walk(&mut single, |&(id, _)| id);
        assert_eq!(single, [(UNASSIGNED, "only")]);
    }

    #[test]
    fn merged_walk_rank_matches_public_key_at_the_boundaries() {
        // The one-word rank the walk sorts by must order exactly as the
        // public (bool, u64) key does, boundaries included: the trap is
        // the top end, where mapping unassigned onto u64::MAX outright
        // would collide with a ticker that really took u64::MAX and
        // leave a never-joined entry free to tick before it. Here the
        // MAX ticker stays strictly before every unassigned entry, and
        // the unassigned entries keep the caller's order.
        let ids = [UNASSIGNED, 1, 2, u64::MAX - 1, u64::MAX];
        for &a in &ids {
            for &b in &ids {
                assert_eq!(
                    join_order_rank(a).cmp(&join_order_rank(b)),
                    join_order_key(a).cmp(&join_order_key(b)),
                    "rank order diverged for {a} vs {b}"
                );
            }
        }
        let mut plan = [
            (UNASSIGNED, "unjoined-a"),
            (u64::MAX, "joined-max"),
            (UNASSIGNED, "unjoined-b"),
            (1, "joined-first"),
            (u64::MAX - 1, "joined-max-1"),
        ];
        sort_merged_walk(&mut plan, |&(id, _)| id);
        assert_eq!(
            plan,
            [
                (1, "joined-first"),
                (u64::MAX - 1, "joined-max-1"),
                (u64::MAX, "joined-max"),
                (UNASSIGNED, "unjoined-a"),
                (UNASSIGNED, "unjoined-b"),
            ]
        );
    }

    #[test]
    fn merged_walk_extracts_each_id_exactly_once() {
        // The extractor may look the number up in another store, so
        // re-running it per comparison would both repeat that lookup
        // and let one entry be placed by two different numbers if
        // its stored number changed mid-sort. Each entry's id must
        // be extracted once, and the walk ordered by those numbers.
        let calls = std::cell::Cell::new(0usize);
        let mut plan: Vec<u64> = (1..=128).rev().collect();
        sort_merged_walk(&mut plan, |&id| {
            calls.set(calls.get() + 1);
            id
        });
        assert_eq!(calls.get(), 128);
        assert_eq!(plan, (1..=128).collect::<Vec<_>>());
    }

    #[test]
    fn merged_walk_leaves_an_ordered_plan_untouched() {
        // Already in join order, equal ranks and trailing unassigned
        // entries included: the sorted flag tracked during
        // extraction must let the walk return without permuting
        // anything (a flag that wrongly reported sorted on a plan
        // like this would tick out of order; one that never did
        // would only waste the sort). Both rank buffers: 64 entries
        // on the stack, 65 on the heap.
        for len in [64usize, 65] {
            let mut plan: Vec<(u64, usize)> = (0..len)
                .map(|index| {
                    let id = if index + 2 >= len {
                        UNASSIGNED
                    } else {
                        (index / 2 + 1) as u64
                    };
                    (id, index)
                })
                .collect();
            let expected = plan.clone();
            let calls = std::cell::Cell::new(0usize);
            sort_merged_walk(&mut plan, |&(id, _)| {
                calls.set(calls.get() + 1);
                id
            });
            assert_eq!(calls.get(), len);
            assert_eq!(plan, expected, "ordered plan of {len} was permuted");
        }
    }

    #[test]
    fn merged_walk_accepts_a_stateful_extractor() {
        // Stored numbers living in a parallel array, walked in step
        // with the entries: the extractor mutates its own cursor, so
        // it is `FnMut` but not `Fn`. It must still run exactly once
        // per entry, in entry order, or the numbers would land on
        // the wrong entries.
        let stored = [7u64, UNASSIGNED, 3, 7];
        let mut cursor = 0usize;
        let mut plan = ["a", "b", "c", "d"];
        sort_merged_walk(&mut plan, |_| {
            let id = stored[cursor];
            cursor += 1;
            id
        });
        assert_eq!(cursor, stored.len());
        // The two 7s keep caller order; the unassigned entry trails.
        assert_eq!(plan, ["c", "a", "d", "b"]);
    }

    #[test]
    fn merged_walk_insertion_cutoff_keeps_equal_ranks_stable() {
        // Plans of at most 8 entries take the insertion path, 9 and
        // up the packed-rank path: both must give the one stable order,
        // equal joined ranks and trailing unassigned entries in the
        // caller's relative order. A non-strict comparison in the
        // insertion loop would reverse the equal pairs below while
        // still looking sorted by id, so the labels are the assert.
        let mut small = [
            (7, "a"),
            (UNASSIGNED, "b"),
            (7, "c"),
            (1, "d"),
            (3, "e"),
            (UNASSIGNED, "f"),
            (3, "g"),
            (2, "h"),
        ];
        sort_merged_walk(&mut small, |&(id, _)| id);
        assert_eq!(
            small,
            [
                (1, "d"),
                (2, "h"),
                (3, "e"),
                (3, "g"),
                (7, "a"),
                (7, "c"),
                (UNASSIGNED, "b"),
                (UNASSIGNED, "f"),
            ]
        );
        // One entry past the cutoff, same shape plus a second 1:
        // the packed-rank path must agree with the insertion path.
        let mut past = [
            (7, "a"),
            (UNASSIGNED, "b"),
            (7, "c"),
            (1, "d"),
            (3, "e"),
            (UNASSIGNED, "f"),
            (3, "g"),
            (2, "h"),
            (1, "i"),
        ];
        sort_merged_walk(&mut past, |&(id, _)| id);
        assert_eq!(
            past,
            [
                (1, "d"),
                (1, "i"),
                (2, "h"),
                (3, "e"),
                (3, "g"),
                (7, "a"),
                (7, "c"),
                (UNASSIGNED, "b"),
                (UNASSIGNED, "f"),
            ]
        );
        // A reversed small plan is insertion's worst case and an
        // already-ordered one its early exit; both must land exact,
        // and extraction still runs once per entry on this path.
        for ids in [[8u64, 7, 6, 5, 4, 3, 2, 1], [1, 2, 3, 4, 5, 6, 7, 8]] {
            let mut plan: Vec<(u64, usize)> =
                ids.iter().enumerate().map(|(index, &id)| (id, index)).collect();
            let calls = std::cell::Cell::new(0usize);
            sort_merged_walk(&mut plan, |&(id, _)| {
                calls.set(calls.get() + 1);
                id
            });
            assert_eq!(calls.get(), ids.len());
            assert!(plan.windows(2).all(|pair| pair[0].0 < pair[1].0));
        }
    }

    #[test]
    fn merged_walk_small_plan_permutation_lands_every_entry() {
        // Regression for the index-sorted small path: plans of at
        // most 8 entries now insertion-sort one-byte starting
        // indices and land the entries by an in-place permutation
        // instead of swapping the entries through the insertion
        // sort, so this path needs the permutation proof the
        // packed-rank path already had — a single cycle through every
        // slot (a rotated plan), where a filled slot not marked
        // done would be rotated again by the outer loop, and a
        // reversed plan with equal ranks and trailing unassigned
        // entries, where the strict comparison must keep the
        // caller's order. The payload is deliberately wide (the
        // label rides in a 128-byte entry) because payload width
        // is what the index sort stops paying per comparison.
        let mut rotated: Vec<(u64, [usize; 16])> = (0..8)
            .map(|index| {
                let id = if index + 1 == 8 { 1 } else { index as u64 + 2 };
                let mut label = [0usize; 16];
                label[0] = index;
                (id, label)
            })
            .collect();
        sort_merged_walk(&mut rotated, |&(id, _)| id);
        let labels: Vec<usize> = rotated.iter().map(|&(_, label)| label[0]).collect();
        assert_eq!(labels, [7, 0, 1, 2, 3, 4, 5, 6]);
        assert!(rotated.windows(2).all(|pair| pair[0].0 < pair[1].0));

        let mut reversed = [
            (UNASSIGNED, "a"),
            (7, "b"),
            (UNASSIGNED, "c"),
            (7, "d"),
            (3, "e"),
            (3, "f"),
            (1, "g"),
            (1, "h"),
        ];
        sort_merged_walk(&mut reversed, |&(id, _)| id);
        assert_eq!(
            reversed,
            [
                (1, "g"),
                (1, "h"),
                (3, "e"),
                (3, "f"),
                (7, "b"),
                (7, "d"),
                (UNASSIGNED, "a"),
                (UNASSIGNED, "c"),
            ]
        );
    }

    #[test]
    fn merged_walk_insertion_shift_matches_reference_exhaustively() {
        // Regression for the shift-based insertion loop: it caches
        // the inserted entry's rank and shifts greater predecessors
        // right instead of swapping, relying on `order[index]`
        // still holding `index` when its pass starts. A slip there
        // (a stale rank, a predecessor shifted over an equal, the
        // inserted index written to the wrong slot) would misorder
        // only some shapes, so check every plan up to the cutoff
        // over a pool that forces equal joined ranks and trailing
        // unassigned entries, labels included, against the stable
        // reference — 3^0 + ... + 3^8 = 9841 plans, still instant.
        let pool = [UNASSIGNED, 1, 2];
        for len in 0..=8usize {
            for mut code in 0..pool.len().pow(len as u32) {
                let plan: Vec<(u64, usize)> = (0..len)
                    .map(|index| {
                        let id = pool[code % pool.len()];
                        code /= pool.len();
                        (id, index)
                    })
                    .collect();
                let mut expected = plan.clone();
                expected.sort_by_key(|&(id, _)| join_order_key(id));
                let mut actual = plan;
                sort_merged_walk(&mut actual, |&(id, _)| id);
                assert_eq!(actual, expected, "small plan diverged at len {len}");
            }
        }
    }

    #[test]
    fn merged_walk_small_plan_buffers_need_no_preinitialisation() {
        // Regression for the small path's buffers (zeroed ranks
        // extraction overwrites below the plan length, and the
        // identity literal for order): at every
        // length below the cutoff the trailing slots hold
        // nothing the sort may read, so a plan shorter than 8
        // must still land exactly — an unassigned entry and an
        // equal pair among the joined ranks, labels included,
        // against the stable reference — and an extractor
        // panic partway through a short plan must leave it
        // untouched, never reading a rank slot extraction had
        // not reached.
        for len in 2..=8usize {
            let pool = [UNASSIGNED, 7, 7, 3, 1, UNASSIGNED, 2, 7];
            let plan: Vec<(u64, usize)> = pool[..len]
                .iter()
                .enumerate()
                .map(|(index, &id)| (id, index))
                .collect();
            let mut expected = plan.clone();
            expected.sort_by_key(|&(id, _)| join_order_key(id));
            let mut actual = plan.clone();
            sort_merged_walk(&mut actual, |&(id, _)| id);
            assert_eq!(actual, expected, "small plan of {len} diverged");

            let mut panicking = plan.clone();
            let calls = std::cell::Cell::new(0usize);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                sort_merged_walk(&mut panicking, |&(id, _)| {
                    let call = calls.get() + 1;
                    calls.set(call);
                    assert!(call < len, "extractor panic");
                    id
                });
            }));
            assert!(result.is_err(), "small plan of {len} did not panic");
            assert_eq!(calls.get(), len);
            assert_eq!(
                panicking, plan,
                "small plan of {len} moved before the panic"
            );
        }
    }

    #[test]
    fn merged_walk_matches_the_stable_reference_on_many_plans() {
        // The walk sorts unstably with the starting index as
        // tie-break and then permutes in place; both steps must
        // reproduce the plain stable sort by the public key exactly,
        // duplicates and boundary numbers included, at every size —
        // a permutation slip would tick the wrong ticker, not merely
        // tick out of order. Deterministic pseudo-random plans (a
        // fixed-seed LCG, no new dependency) over a small id pool
        // force plenty of equal ranks and long permutation cycles.
        let pool = [UNASSIGNED, 1, 2, 3, 7, u64::MAX - 1, u64::MAX];
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next_id = move || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            pool[(state >> 33) as usize % pool.len()]
        };
        // 8/9 straddle the insertion cutoff and 63/64/65 the
        // stack-rank cutoff, so every rank buffer is checked
        // against the reference, not just the heap one.
        for len in [0usize, 1, 2, 3, 5, 8, 9, 16, 31, 32, 33, 63, 64, 65, 129] {
            let plan: Vec<(u64, usize)> = (0..len).map(|index| (next_id(), index)).collect();
            let mut expected = plan.clone();
            expected.sort_by_key(|&(id, _)| join_order_key(id));
            let mut actual = plan;
            sort_merged_walk(&mut actual, |&(id, _)| id);
            assert_eq!(actual, expected, "plan of {len} entries diverged");
        }
    }

    #[test]
    fn merged_walk_applies_a_single_long_permutation_cycle() {
        // A rotated plan (every entry joined one place after where
        // it sits, the last entry first) makes the in-place
        // permutation one cycle through every slot: each step fills
        // a slot the outer loop reaches only later. If a filled
        // slot were not marked done, the outer loop would follow
        // its stale source and rotate a settled entry back out,
        // ticking the walk out of order. Both rank buffers:
        // 16 entries on the stack, 80 on the heap.
        for len in [16usize, 80] {
            let mut plan: Vec<(u64, usize)> = (0..len)
                .map(|index| {
                    let id = if index + 1 == len {
                        1
                    } else {
                        index as u64 + 2
                    };
                    (id, index)
                })
                .collect();
            sort_merged_walk(&mut plan, |&(id, _)| id);
            let expected: Vec<(u64, usize)> = (0..len)
                .map(|position| {
                    let origin = if position == 0 { len - 1 } else { position - 1 };
                    (position as u64 + 1, origin)
                })
                .collect();
            assert_eq!(plan, expected, "rotated plan of {len} diverged");
        }
    }

    #[test]
    fn merged_walk_rotation_copies_each_entry_without_dropping() {
        // Regression for the cycle-rotation permutation: entries
        // move by swaps along each cycle, so a slip would drop
        // or duplicate an entry — none of which an ordering
        // assert on copyable payloads can see. A drop-counting
        // wide payload proves
        // every entry survives the rotation exactly once, whole,
        // on all three rank buffers: 8 insertion, 16 stack packed,
        // 80 heap. Two unassigned entries at the front must trail
        // in caller order while the joined entries rotate past
        // them in one long cycle.
        struct Counted {
            id: u64,
            origin: usize,
            drops: std::rc::Rc<std::cell::Cell<usize>>,
            pad: [usize; 16],
        }
        impl Drop for Counted {
            fn drop(&mut self) {
                self.drops.set(self.drops.get() + 1);
            }
        }
        for len in [8usize, 16, 80] {
            let drops = std::rc::Rc::new(std::cell::Cell::new(0usize));
            let mut plan: Vec<Counted> = (0..len)
                .map(|index| {
                    let id = if index < 2 {
                        UNASSIGNED
                    } else if index + 1 == len {
                        1
                    } else {
                        index as u64
                    };
                    Counted {
                        id,
                        origin: index,
                        drops: drops.clone(),
                        pad: [index; 16],
                    }
                })
                .collect();
            sort_merged_walk(&mut plan, |entry| entry.id);
            assert_eq!(drops.get(), 0, "rotation dropped an entry at len {len}");
            let origins: Vec<usize> = plan.iter().map(|entry| entry.origin).collect();
            let mut expected: Vec<usize> = vec![len - 1];
            expected.extend(2..len - 1);
            expected.extend([0, 1]);
            assert_eq!(origins, expected, "rotated plan of {len} diverged");
            assert!(
                plan.iter()
                    .all(|entry| entry.pad[0] == entry.origin && entry.pad[15] == entry.origin),
                "wide payload was not copied whole at len {len}"
            );
            drop(plan);
            assert_eq!(
                drops.get(),
                len,
                "entries leaked or double-dropped at len {len}"
            );
        }
    }

    #[test]
    fn merged_walk_extractor_panic_leaves_the_plan_untouched() {
        // Extraction finishes before any entry moves, on every rank
        // buffer: an extractor that panics partway (a lookup into
        // another store failing, say) must leave the plan exactly
        // as handed over — never half-permuted by the numbers
        // extracted so far — and must have run once per entry up
        // to the panic, in entry order, not re-run or skipped
        // ahead. 8 entries is the insertion path, 64 the stack
        // rank buffer (half-written slots, never read), 65 the
        // heap one whose ranks are collected; the
        // collected buffer is dropped half-built, which the
        // untouched plan proves harmless.
        for (len, panic_at) in [(8usize, 5usize), (64, 5), (65, 20)] {
            let mut plan: Vec<(u64, usize)> = (0..len)
                .map(|index| ((len - index) as u64, index))
                .collect();
            let original = plan.clone();
            let calls = std::cell::Cell::new(0usize);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                sort_merged_walk(&mut plan, |&(id, _)| {
                    let call = calls.get() + 1;
                    calls.set(call);
                    assert!(call < panic_at, "extractor panic");
                    id
                });
            }));
            assert!(result.is_err(), "plan of {len} did not panic");
            assert_eq!(calls.get(), panic_at);
            assert_eq!(
                plan, original,
                "plan of {len} was permuted before extraction finished"
            );
        }
    }

    #[test]
    fn merged_walk_stack_cutoff_boundary_matches_the_reference() {
        // Regression for the widened stack rank buffer: plans of
        // 33..=64 entries used to heap-allocate their rank
        // buffer on every walk and now fill stack slots instead,
        // so every slot up to the 64 cutoff must be written by
        // extraction and read back exactly — a slot skipped
        // would sort by its zero and tick the wrong ticker.
        // Both sides of the cutoff (64
        // stack, 65 heap) must give the plain stable order, equal
        // ranks and trailing unassigned entries in caller order,
        // with the extractor run exactly once per entry.
        for len in [33usize, 64, 65] {
            let plan: Vec<(u64, usize)> = (0..len)
                .map(|index| {
                    let id = match index % 5 {
                        0 => UNASSIGNED,
                        1 => 7,
                        2 => (len - index) as u64,
                        3 => 7,
                        _ => 1,
                    };
                    (id, index)
                })
                .collect();
            let mut expected = plan.clone();
            expected.sort_by_key(|&(id, _)| join_order_key(id));
            let mut actual = plan;
            let calls = std::cell::Cell::new(0usize);
            sort_merged_walk(&mut actual, |&(id, _)| {
                calls.set(calls.get() + 1);
                id
            });
            assert_eq!(calls.get(), len, "plan of {len} extracted wrongly");
            assert_eq!(actual, expected, "plan of {len} entries diverged");
        }
    }

    #[test]
    fn merged_walk_packed_rank_boundary_and_fallback_match_reference() {
        // Regression for the packed one-word keys: when every id
        // fits `u32`, the rank packs into the high half and the
        // starting index into the low half, so the boundary id
        // `u32::MAX` (rank `u32::MAX - 1`) must stay strictly
        // before the unassigned entries (packed high half
        // `u32::MAX`), and equal ranks must keep caller order
        // through the low-half tie-break. An id past `u32::MAX`
        // has rank `u32::MAX`, which would collide with that
        // unassigned high half, so such a plan must take the
        // index fallback instead and still trail the unassigned
        // entries after it — a slip in either direction ticks a
        // never-joined entry before a joined one. Both rank
        // buffers (16 stack, 80 heap), labels and extractor
        // count included, against the stable reference.
        let packed_pool = [
            UNASSIGNED,
            1,
            u64::from(u32::MAX),
            2,
            u64::from(u32::MAX),
            UNASSIGNED,
            7,
        ];
        let fallback_pool = [
            UNASSIGNED,
            u64::from(u32::MAX) + 1,
            1,
            u64::MAX,
            u64::from(u32::MAX),
            UNASSIGNED,
            7,
        ];
        for pool in [packed_pool, fallback_pool] {
            for len in [16usize, 80] {
                let plan: Vec<(u64, usize)> = (0..len)
                    .map(|index| (pool[index % pool.len()], index))
                    .collect();
                let mut expected = plan.clone();
                expected.sort_by_key(|&(id, _)| join_order_key(id));
                let mut actual = plan;
                let calls = std::cell::Cell::new(0usize);
                sort_merged_walk(&mut actual, |&(id, _)| {
                    calls.set(calls.get() + 1);
                    id
                });
                assert_eq!(calls.get(), len, "plan of {len} extracted wrongly");
                assert_eq!(
                    actual, expected,
                    "plan of {len} diverged for pool {pool:?}"
                );
            }
        }
    }

    #[test]
    fn merged_walk_late_big_id_rebuilds_the_packed_prefix() {
        // Regression for packing during extraction: slots before
        // the first id past `u32::MAX` hold packed keys, the rest
        // plain ranks, and the fallback must rebuild the prefix's
        // ranks from the packed high halves exactly — the
        // unassigned entries (high half `u32::MAX`) back to rank
        // `u64::MAX`, trailing even the big joined ids, and an id
        // of exactly `u32::MAX` (high half `u32::MAX - 1`) not
        // mistaken for one. The big id sits near the end so the
        // prefix is long; the earlier fallback test breaks
        // packing at the second entry and would not catch a
        // prefix rebuilt short, long, or from the wrong half.
        // Both rank buffers (16 stack, 80 heap), labels and
        // extractor count included, against the stable reference.
        for len in [16usize, 80] {
            let plan: Vec<(u64, usize)> = (0..len)
                .map(|index| {
                    let id = if index + 2 == len {
                        u64::from(u32::MAX) + 1
                    } else if index + 1 == len {
                        1
                    } else {
                        match index % 5 {
                            0 => UNASSIGNED,
                            1 => u64::from(u32::MAX),
                            2 => 7,
                            3 => 7,
                            _ => 2,
                        }
                    };
                    (id, index)
                })
                .collect();
            let mut expected = plan.clone();
            expected.sort_by_key(|&(id, _)| join_order_key(id));
            let mut actual = plan;
            let calls = std::cell::Cell::new(0usize);
            sort_merged_walk(&mut actual, |&(id, _)| {
                calls.set(calls.get() + 1);
                id
            });
            assert_eq!(calls.get(), len, "plan of {len} extracted wrongly");
            assert_eq!(actual, expected, "plan of {len} entries diverged");
        }
        // Already ordered, with the big id late: the sorted
        // verdict compares plain ranks during extraction, so the
        // walk returns without unpacking or permuting anything.
        let mut small = [
            (1, "a"),
            (u64::from(u32::MAX), "b"),
            (u64::from(u32::MAX) + 1, "c"),
            (u64::MAX, "d"),
            (UNASSIGNED, "e"),
            (UNASSIGNED, "f"),
            (u64::MAX, "g"),
            (2, "h"),
        ];
        let mut sorted_plan: Vec<(u64, usize)> = (0..16)
            .map(|index| {
                let id = match index {
                    13 => u64::from(u32::MAX) + 1,
                    14 => u64::MAX,
                    15 => UNASSIGNED,
                    _ => index as u64 + 1,
                };
                (id, index)
            })
            .collect();
        let expected = sorted_plan.clone();
        sort_merged_walk(&mut sorted_plan, |&(id, _)| id);
        assert_eq!(sorted_plan, expected, "ordered late-big plan was permuted");
        // The insertion path compares plain ranks and never
        // packs, so ids past `u32::MAX` there need no fallback:
        // a full 8-plan of boundary ids still lands exact.
        sort_merged_walk(&mut small, |&(id, _)| id);
        assert_eq!(
            small,
            [
                (1, "a"),
                (2, "h"),
                (u64::from(u32::MAX), "b"),
                (u64::from(u32::MAX) + 1, "c"),
                (u64::MAX, "d"),
                (u64::MAX, "g"),
                (UNASSIGNED, "e"),
                (UNASSIGNED, "f"),
            ]
        );
    }

    #[test]
    fn merged_walk_stack_sized_fallback_matches_reference_at_the_cutoff() {
        // Regression for the allocation-free stack fallback: a
        // plan of at most `STACK_RANKS` entries whose packing
        // ends (an id past `u32::MAX`) used to heap-allocate a
        // tuple buffer even though its ranks never left the
        // stack; it now sorts one-byte starting indices by the
        // rebuilt ranks instead. That index sort must give the
        // plain stable order exactly — equal ranks and trailing
        // unassigned entries in caller order, the unassigned
        // rank rebuilt from the packed prefix still trailing
        // even the big joined ids — at the smallest stack plan
        // past the insertion cutoff (9), at the full stack
        // buffer (64, where the last index must still fit the
        // one-byte order buffer), and one past it (65, the heap
        // index path the stack branch must not swallow).
        let big = u64::from(u32::MAX) + 1;
        let pool = [big, UNASSIGNED, u64::from(u32::MAX), 7, 7, 1, big, 2];
        for len in [9usize, 64, 65] {
            let plan: Vec<(u64, usize)> = (0..len)
                .map(|index| (pool[index % pool.len()], index))
                .collect();
            let mut expected = plan.clone();
            expected.sort_by_key(|&(id, _)| join_order_key(id));
            let mut actual = plan;
            let calls = std::cell::Cell::new(0usize);
            sort_merged_walk(&mut actual, |&(id, _)| {
                calls.set(calls.get() + 1);
                id
            });
            assert_eq!(calls.get(), len, "plan of {len} extracted wrongly");
            assert_eq!(actual, expected, "fallback plan of {len} diverged");
        }
        // The big id only in the last slot of a full stack plan:
        // the packed prefix is 63 slots (unassigned entries and
        // an id of exactly `u32::MAX` included) and every rank
        // the index sort compares is a rebuilt one, so a prefix
        // rebuilt short or a high half misread would misorder
        // here even if the pool above happened to pass.
        let len = 64usize;
        let plan: Vec<(u64, usize)> = (0..len)
            .map(|index| {
                let id = if index + 1 == len {
                    big
                } else {
                    match index % 4 {
                        0 => UNASSIGNED,
                        1 => u64::from(u32::MAX),
                        2 => 3,
                        _ => 3,
                    }
                };
                (id, index)
            })
            .collect();
        let mut expected = plan.clone();
        expected.sort_by_key(|&(id, _)| join_order_key(id));
        let mut actual = plan;
        sort_merged_walk(&mut actual, |&(id, _)| id);
        assert_eq!(actual, expected, "late-big stack plan diverged");
    }

    #[test]
    fn merged_walk_heap_fallback_sorts_u32_indices_by_rank() {
        // Regression for the heap fallback sorting four-byte
        // starting indices by the extracted ranks instead of
        // pairing every rank into a `(rank, index)` tuple
        // buffer: comparisons now read ranks through the
        // indices, so a rank read from the wrong slot (or a
        // tie-break lost) would misorder only where ranks
        // repeat or trail. Plans past the stack cutoff whose
        // packing ends — big ids early, late, and repeated,
        // unassigned entries and an id of exactly `u32::MAX`
        // among them — must give the plain stable order,
        // labels and extractor count included, at the first
        // heap size (65) and at a size with long permutation
        // cycles (257).
        let big = u64::from(u32::MAX) + 1;
        let pool = [big, UNASSIGNED, u64::from(u32::MAX), 7, 7, 1, big, 2, u64::MAX];
        for len in [65usize, 257] {
            for shift in [0usize, 3] {
                let plan: Vec<(u64, usize)> = (0..len)
                    .map(|index| (pool[(index + shift) % pool.len()], index))
                    .collect();
                let mut expected = plan.clone();
                expected.sort_by_key(|&(id, _)| join_order_key(id));
                let mut actual = plan;
                let calls = std::cell::Cell::new(0usize);
                sort_merged_walk(&mut actual, |&(id, _)| {
                    calls.set(calls.get() + 1);
                    id
                });
                assert_eq!(calls.get(), len, "plan of {len} extracted wrongly");
                assert_eq!(
                    actual, expected,
                    "heap fallback plan of {len} at shift {shift} diverged"
                );
            }
        }
    }

    #[test]
    fn merged_walk_rotation_settles_disjoint_cycles_and_fixed_points() {
        // Regression for the cycle rotation: the walk reads
        // and marks source slots as it goes, and the packed
        // mark overwrites the whole key (rank half included)
        // instead of preserving it. The existing rotation
        // tests walk one
        // long cycle; this shape interleaves disjoint 2-cycles
        // with a fixed point in every block of five
        // (ids 2,1,3,5,4 land origins 1,0,2,4,3), so the outer
        // loop must skip both the fixed point and every slot a
        // finished cycle marked — a marked slot misread as
        // unsettled would rotate a settled pair back out of
        // order, and a fixed point followed as a cycle would
        // move an entry that never needed moving. All three
        // source buffers: 5 insertion, 15 stack packed, 80 heap
        // packed, then the same plans offset past `u32::MAX`
        // so 15/80 take the index fallback's rotation instead.
        for offset in [0u64, u64::from(u32::MAX) + 1] {
            for len in [5usize, 15, 80] {
                let plan: Vec<(u64, usize)> = (0..len)
                    .map(|index| {
                        let relative = [2u64, 1, 3, 5, 4][index % 5];
                        (offset + (index / 5) as u64 * 5 + relative, index)
                    })
                    .collect();
                let mut expected = plan.clone();
                expected.sort_by_key(|&(id, _)| join_order_key(id));
                let mut actual = plan;
                let calls = std::cell::Cell::new(0usize);
                sort_merged_walk(&mut actual, |&(id, _)| {
                    calls.set(calls.get() + 1);
                    id
                });
                assert_eq!(calls.get(), len, "plan of {len} extracted wrongly");
                assert_eq!(
                    actual, expected,
                    "plan of {len} at offset {offset} diverged"
                );
                let origins: Vec<usize> = actual.iter().map(|&(_, origin)| origin).collect();
                assert_eq!(
                    &origins[..5],
                    [1, 0, 2, 4, 3],
                    "first block of {len} at offset {offset} mislanded"
                );
            }
        }
    }

    #[test]
    fn rank_tracker_records_the_packed_prefix_only_at_the_break() {
        // Regression for recording `packed_prefix` once, where
        // packing ends, instead of rewriting it on every entry:
        // while packing holds the prefix stays 0 (nothing reads
        // it on the packed path), the first id past `u32::MAX`
        // fixes it at that entry's index, and later entries —
        // small ids included — stay plain ranks without moving
        // it. A prefix recorded one slot short or long would
        // rebuild a plain rank from its high half (or leave a
        // packed key unrebuilt) and tick out of order.
        let big = u64::from(u32::MAX) + 1;
        let mut tracker = RankTracker::new(true);
        assert_eq!(tracker.observe(2, 0), 1 << 32);
        assert_eq!(
            tracker.observe(UNASSIGNED, 1),
            (u64::from(u32::MAX) << 32) | 1
        );
        assert!(tracker.packed);
        assert_eq!(tracker.packed_prefix, 0);
        assert_eq!(tracker.observe(big, 2), u64::from(u32::MAX));
        assert!(!tracker.packed);
        assert_eq!(tracker.packed_prefix, 2);
        assert_eq!(tracker.observe(2, 3), 1);
        assert_eq!(tracker.packed_prefix, 2);
        // Packing broken by the very first entry, and a tracker
        // that never packed at all: both leave an empty prefix,
        // so the fallback rebuilds nothing.
        let mut first_big = RankTracker::new(true);
        assert_eq!(first_big.observe(big, 0), u64::from(u32::MAX));
        assert!(!first_big.packed);
        assert_eq!(first_big.packed_prefix, 0);
        let mut unpacked = RankTracker::new(false);
        assert_eq!(unpacked.observe(2, 0), 1);
        assert_eq!(unpacked.observe(big, 1), u64::from(u32::MAX));
        assert_eq!(unpacked.packed_prefix, 0);
    }

    #[test]
    fn mismatched_rank_buffers_fail_closed_before_any_work() {
        // Regression for the one-slot-per-entry invariant being
        // only a debug assert (and, in `order_by_ranks`, one the
        // sorted early return skipped entirely): in a release
        // build a short `keyed` buffer made `extract_ranks`'s
        // `zip` silently extract only a prefix of the entries —
        // breaking exactly-once extraction — and a mismatched
        // buffer with `sorted` set was accepted without a word,
        // so a caller bug would tick a partly-unordered walk
        // instead of failing. Both helpers must now panic on a
        // short or long buffer before doing any work: no
        // extractor call, no entry or slot moved.
        let entries = [3u64, 1, 2];
        for keyed_len in [2usize, 4] {
            let mut keyed = vec![0u64; keyed_len];
            let calls = std::cell::Cell::new(0usize);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                extract_ranks(&entries, &mut keyed, &mut |&id| {
                    calls.set(calls.get() + 1);
                    id
                })
            }));
            assert!(result.is_err(), "keyed len {keyed_len} was accepted");
            assert_eq!(calls.get(), 0, "extractor ran for len {keyed_len}");
            assert!(keyed.iter().all(|&slot| slot == 0));
        }
        for (keyed_len, sorted) in [(2usize, true), (4, true), (2, false), (4, false)] {
            let mut plan = entries;
            let mut keyed = vec![9u64; keyed_len];
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                order_by_ranks(&mut plan, &mut keyed, sorted, true, 0)
            }));
            assert!(
                result.is_err(),
                "keyed len {keyed_len} sorted={sorted} was accepted"
            );
            assert_eq!(plan, entries, "plan moved for len {keyed_len}");
            assert!(
                keyed.iter().all(|&slot| slot == 9),
                "keyed buffer touched for len {keyed_len} sorted={sorted}"
            );
        }
    }

    #[test]
    fn numbers_are_unique_and_rising_across_threads() {
        // The counter is process-wide and tickers join from whichever thread
        // runs a level, so concurrent takers must never share a number (a
        // duplicate would make two tickers indistinguishable to the
        // replaced-ticker check and unordered against each other). A private
        // counter also proves contention itself leaves no gaps: every number
        // in the range is handed out exactly once, and each thread's own
        // numbers rise in the order it took them.
        let counter = Counter::new(1);
        let per_thread = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..8)
                .map(|_| scope.spawn(|| (0..256).map(|_| counter.next()).collect::<Vec<_>>()))
                .collect();
            handles
                .into_iter()
                .map(|handle| handle.join().expect("ticker thread panicked"))
                .collect::<Vec<_>>()
        });
        for numbers in &per_thread {
            assert!(numbers.windows(2).all(|pair| pair[0] < pair[1]));
        }
        let mut all: Vec<u64> = per_thread.into_iter().flatten().collect();
        all.sort_unstable();
        assert_eq!(all, (1..=8 * 256).collect::<Vec<_>>());
    }

    #[test]
    fn max_is_handed_out_then_the_counter_stays_exhausted() {
        // MAX - 1 hands out and leaves MAX as the next number; MAX itself
        // is a valid last number, after which 0 marks exhaustion and every
        // further call panics rather than wrapping to the sentinel,
        // repeating a number, or reviving the counter.
        let counter = Counter::new(u64::MAX - 1);
        assert_eq!(counter.next(), u64::MAX - 1);
        assert_eq!(counter.next(), u64::MAX);
        for _ in 0..2 {
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| counter.next()))
                    .is_err()
            );
            assert_eq!(counter.0.load(Ordering::Acquire), UNASSIGNED);
        }
    }
}
