//! Lane `long_set` — vanilla `LongOpenHashSet` iteration order,
//! delegated to vendored Horizon. Live in the production
//! structure stamp path (see Caller); NOT phone-verified.
//!
//! # Provenance (root cause, no fork)
//!
//! Vanilla keeps each structure's references in fastutil's
//! `LongOpenHashSet` and places starts in its iteration order;
//! placing pieces consumes one shared random stream, so the order
//! is output-affecting. The algorithm's single owner is the
//! vendored Horizon module
//! `crates/horizon-world/src/worldgen/long_set.rs` (LGPL-3.0-or-
//! later, see NOTICE.md). It was unreachable from `src/` because
//! the module is private (`mod long_set;` in
//! `crates/horizon-world/src/worldgen.rs`), so this file briefly
//! carried a verbatim copy of the algorithm. That copy is deleted:
//! the blocker was visibility, so the fix is at the visibility
//! owner — `worldgen.rs` now carries the narrow re-export
//! `pub use long_set::iteration_order as long_set_iteration_order;`
//! (the exact unblock `docs/LIVE48_INTEGRATOR_QUEUE.md` §4.2
//! prescribed; that queue snapshot and PROVENANCE.md still describe
//! the pre-unblock state and are superseded on this point by the
//! group-D audit, `docs/audit-freeze/live48-gd.md`). What remains
//! here is only the Bedrock boundary: the delegation below plus
//! [`chunk_key`], the key packing the vendored caller itself uses.
//! There is no second implementation to drift.
//!
//! # Caller (live)
//!
//! `structures::stamp_structures` collects each structure's
//! referencing block origins in region-scan order and stamps
//! them in [`reorder_stamp_origins`] order (per structure,
//! strongholds likewise); on same-structure overlap the later
//! stamp wins in the overlay, so the order is
//! output-affecting in chunk generation. Honest limit:
//! insertion order is the adapted region scan filtered by
//! `structure_references_chunk`, not vanilla's 17x17
//! start-chunk window scan, and the adapted starts are not
//! vanilla starts — adapted-path order using Horizon's
//! set-order algorithm, not vanilla-proven, not phone-tested.
//! The second consumer, `generator_structures::
//! reorder_by_long_set`, delegates to [`reorder_grouped`]
//! but its adapter cluster is test-only (B2/B3 blocked).
//!
//! # Re-export drift guard (this pass)
//!
//! The delegation's one fragile seam is the narrow re-export
//! `horizon_world::worldgen::long_set_iteration_order`
//! (`crates/horizon-world/src/worldgen.rs:53`, over the private
//! `mod long_set;` at `:52`; counterpart algorithm in
//! `crates/horizon-world/src/worldgen/long_set.rs`). If that
//! re-export is renamed, removed, retargeted or re-signed, this
//! boundary must fail loudly — never fall back to a local copy
//! (that fork is what was deleted above). Three in-file guards,
//! no caller edits: (1) compile-time — [`iteration_order`]
//! delegates through the typed pin `LONG_SET_RE_EXPORT:
//! fn(&[i64]) -> Vec<usize>`, so a missing/renamed/re-signed
//! re-export is a compile error at the pin, and an anonymous
//! const pins this wrapper to the same signature; (2) test-time
//! equality — `re_export_drift_guard_wrapper_equals_re_export`
//! asserts the wrapper and the direct re-export agree on a
//! deterministic corpus (empty, zero key, negatives, extremes,
//! the 24→25 growth boundary, a full 17×17 window), so
//! replacing the wrapper body with a divergent local algorithm
//! fails; (3) the golden vectors below pin the algorithm
//! itself, covering the case equality cannot: wrapper and
//! re-export drifting together. Guards (2)–(3) are written,
//! not executed in this lane (no cargo); guard (1) bites at
//! the integrator's next build. None of this makes the module
//! live: caller wiring above is unchanged by the guard.

/// Re-export drift guard, compile-time half (see module docs):
/// the vendored re-export, pinned to the exact signature this
/// boundary contracts on. [`iteration_order`] delegates through
/// this pin, so if `long_set_iteration_order` is renamed,
/// removed, retargeted to a differently-signed item or made
/// private again, compilation fails here — loudly, at the seam —
/// instead of this file silently growing a local copy of the
/// algorithm. There is deliberately no fallback implementation.
const LONG_SET_RE_EXPORT: fn(&[i64]) -> Vec<usize> =
    horizon_world::worldgen::long_set_iteration_order;

// The wrapper itself is pinned to the same signature, so the
// boundary cannot drift away from the re-export it delegates to.
const _: fn(&[i64]) -> Vec<usize> = iteration_order;

/// Indices of `keys` (distinct, in insertion order) in the order a
/// default `LongOpenHashSet` holding them iterates: the zero key
/// first, then the table from its last slot down to its first.
/// The result is a permutation of `0..keys.len()`; apply it as
/// `out[slot] = original[slots[from]]` per structure group, as
/// the in-source caller does — never sort the keys themselves,
/// and never feed one mixed multi-structure list: vanilla holds
/// one set per structure, so grouping is the caller's job.
///
/// Delegation to the vendored Horizon implementation via its
/// narrow re-export; see the module docs. This wrapper adds no
/// algorithm, only the contract guard below.
///
/// # Contract
///
/// `keys` must be distinct and in the order vanilla inserted
/// them (for structure references: the caller's scan order over
/// the 17×17 window). Distinctness is the caller's contract,
/// exactly as upstream: vanilla's set holds each chunk key once
/// per structure and silently drops a duplicate insert, while
/// this function would return both indices — so a caller that
/// can produce a duplicate `(structure, chunk)` pair must dedupe
/// before calling, not rely on set semantics here. The
/// `debug_assert` makes a violation loud in debug/test builds
/// (per-structure groups are ≤ 17×17, so the quadratic check is
/// bounded); release behaviour is the bare delegation, unchanged.
pub fn iteration_order(keys: &[i64]) -> Vec<usize> {
    debug_assert!(
        keys.iter()
            .enumerate()
            .all(|(i, k)| !keys[..i].contains(k)),
        "long_set::iteration_order: duplicate key — vanilla's set \
         would have dropped it; dedupe per structure before calling"
    );
    LONG_SET_RE_EXPORT(keys)
}

/// Reorder `items` in place so each group (one structure,
/// identified by `group`) occupies its existing slots in
/// vanilla `LongOpenHashSet` iteration order over its start
/// chunks (`chunk` yields each item's start chunk position).
/// Groups are independent — vanilla holds one set per
/// structure — and interleaved groups keep their slots, so a
/// decoration-step ordering established by the caller is
/// preserved. Insertion order within a group is the order
/// items appear in `items` (the caller's scan order).
///
/// Duplicate start chunks within a group mirror set semantics
/// instead of violating [`iteration_order`]'s contract: only
/// the first occurrence participates in the permutation and
/// later duplicates keep their slots (vanilla's set holds the
/// chunk once; no item is dropped here, because the caller
/// still has to stamp/place it). This keeps the production
/// stamp path panic-free even if two adapted origins ever land
/// in one start chunk.
pub fn reorder_grouped<T: Clone>(
    items: &mut [T],
    group: impl Fn(&T) -> usize,
    chunk: impl Fn(&T) -> (i32, i32),
) {
    if items.len() <= 1 {
        return;
    }
    // Group slot indices in first-appearance order; groups are
    // small (<= 17x17 references, a handful of stamp origins),
    // so a linear scan beats a map and keeps this file
    // dependency-free.
    let mut groups: Vec<(usize, Vec<usize>)> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let g = group(item);
        match groups.iter_mut().find(|(id, _)| *id == g) {
            Some((_, slots)) => slots.push(i),
            None => groups.push((g, vec![i])),
        }
    }
    // Resolve each group's participating slots/keys before
    // cloning anything: the stamp path calls this per chunk
    // with mostly singleton groups, and cloning the whole
    // slice just to discover nothing can move is wasted work
    // on the generation hot path.
    let mut plans: Vec<(Vec<usize>, Vec<i64>)> = Vec::new();
    for (_, slots) in &groups {
        if slots.len() <= 1 {
            continue;
        }
        // First occurrence per start chunk participates.
        let mut seen: Vec<i64> = Vec::new();
        let mut live: Vec<usize> = Vec::new();
        let mut keys: Vec<i64> = Vec::new();
        for &slot in slots {
            let (x, z) = chunk(&items[slot]);
            let key = chunk_key(x, z);
            if !seen.contains(&key) {
                seen.push(key);
                live.push(slot);
                keys.push(key);
            }
        }
        if live.len() > 1 {
            plans.push((live, keys));
        }
    }
    if plans.is_empty() {
        return;
    }
    let original: Vec<T> = items.to_vec();
    for (live, keys) in &plans {
        for (&slot, &from) in live.iter().zip(&iteration_order(keys)) {
            items[slot] = original[live[from]].clone();
        }
    }
}

/// [`reorder_grouped`] for the live stamp path, whose items
/// carry a BLOCK origin (`structures::structure_origin`:
/// centre block `chunk*16+8`, buried treasure `+9`, stronghold
/// centre block) rather than a start chunk. Converts each
/// origin to its start chunk with `div_euclid(16)` — correct
/// for negative origins, where truncating division would put
/// e.g. block -8 in chunk 0 instead of chunk -1 — then applies
/// the same per-group `LongOpenHashSet` order. This is the
/// entry `structures::apply_structures` must call; passing
/// block origins as chunk keys would hash the wrong keys.
pub fn reorder_stamp_origins<T: Clone>(
    items: &mut [T],
    group: impl Fn(&T) -> usize,
    block_origin: impl Fn(&T) -> (i32, i32),
) {
    reorder_grouped(items, group, |item| {
        let (x, z) = block_origin(item);
        (x.div_euclid(16), z.div_euclid(16))
    });
}

/// Pack a chunk position into the `i64` key vanilla's reference
/// set holds, exactly as the vendored caller does
/// (`crates/horizon-world/src/worldgen/generator_structures.rs`:
/// `i64::from(c.x as u32) | (i64::from(c.z as u32) << 32)`).
pub const fn chunk_key(chunk_x: i32, chunk_z: i32) -> i64 {
    (chunk_x as u32 as i64) | ((chunk_z as u32 as i64) << 32)
}

#[cfg(all(test, feature = "g4-tests"))]
mod tests {
    use super::*;

    // These pin the delegation + packing at this boundary; the
    // algorithm's own tests live with its owner in the vendored
    // crate (`worldgen/long_set.rs` tests).
    #[test]
    fn delegation_orders_zero_key_first() {
        assert_eq!(iteration_order(&[]), Vec::<usize>::new());
        assert_eq!(iteration_order(&[5]), vec![0]);
        assert_eq!(iteration_order(&[7, 0]), vec![1, 0]);
    }

    #[test]
    fn delegation_visits_every_key_once_after_growth() {
        let keys: Vec<i64> = (0..100).map(|i| i * 4_294_967_297 + 3).collect();
        let mut order = iteration_order(&keys);
        order.sort_unstable();
        assert_eq!(order, (0..100).collect::<Vec<_>>());
    }

    // Re-export drift guard, test-time half (see module docs):
    // the wrapper must be exactly the vendored re-export on
    // every corpus shape the callers can produce. If the
    // wrapper body is ever replaced by a local algorithm (the
    // deleted fork returning) or the re-export is retargeted
    // to a different function, this fails; if both drift
    // together, the golden vectors below fail instead. The
    // compile-time half is the LONG_SET_RE_EXPORT pin above.
    #[test]
    fn re_export_drift_guard_wrapper_equals_re_export() {
        let direct = horizon_world::worldgen::long_set_iteration_order;
        let mut corpus: Vec<Vec<i64>> = vec![
            Vec::new(),
            vec![0],
            vec![5],
            vec![7, 0],
            vec![chunk_key(3, 4), chunk_key(0, 0), chunk_key(-1, -1)],
            vec![
                chunk_key(i32::MIN, i32::MIN),
                chunk_key(i32::MAX, -1),
                chunk_key(-1, i32::MAX),
                0,
            ],
            // Growth boundary: 24 keys fit the default table,
            // the 25th grows it (see golden vectors below).
            (0..24).map(|i| chunk_key(i, 7)).collect(),
            (0..25).map(|i| chunk_key(i, 7)).collect(),
            (0..100).map(|i| i * 4_294_967_297 + 3).collect(),
        ];
        // Full 17x17 reference window in scan order (dx outer,
        // dz inner), the largest group a caller can build.
        let mut window = Vec::new();
        for dx in -8..=8 {
            for dz in -8..=8 {
                window.push(chunk_key(dx, dz));
            }
        }
        assert_eq!(window.len(), 289);
        corpus.push(window);
        for keys in &corpus {
            assert_eq!(
                iteration_order(keys),
                direct(keys),
                "wrapper drifted from vendored re-export on {} keys",
                keys.len()
            );
            // And the result stays a permutation, zero key first
            // whenever chunk (0, 0) is in the group.
            let order = iteration_order(keys);
            let mut sorted = order.clone();
            sorted.sort_unstable();
            assert_eq!(sorted, (0..keys.len()).collect::<Vec<_>>());
            if let Some(zero) = keys.iter().position(|&k| k == 0) {
                assert_eq!(order.first(), Some(&zero));
            }
        }
    }

    // Golden vectors: derived by an independent transcription of
    // the vendored algorithm (no cargo in this lane), pinning the
    // delegation at realistic reference-group sizes. 25 keys is
    // the first size that grows the default table (32 slots,
    // maxFill 24), so the 24→25 pair pins the growth boundary a
    // ≤24-key group can never observe; a drift in the vendored
    // hash, load factor or rehash order fails here first.
    #[test]
    fn golden_growth_boundary_24_to_25() {
        let keys24: Vec<i64> = (0..24).map(|i| chunk_key(i, 7)).collect();
        assert_eq!(
            iteration_order(&keys24),
            vec![
                10, 13, 6, 16, 20, 0, 21, 19, 18, 14, 11, 1, 7, 5, 3, 17, 23, 22,
                9, 12, 2, 4, 15, 8
            ]
        );
        let keys25: Vec<i64> = (0..25).map(|i| chunk_key(i, 7)).collect();
        assert_eq!(
            iteration_order(&keys25),
            vec![
                6, 13, 20, 21, 19, 11, 18, 7, 5, 3, 23, 12, 22, 4, 8, 10, 15, 16,
                0, 1, 14, 17, 24, 9, 2
            ]
        );
    }

    #[test]
    fn golden_scan_order_window_with_zero_key() {
        // Insertion = references scan order (dx outer, dz inner)
        // over a strided 17×17 window centred on chunk (0, 0):
        // the zero key must still iterate first after growth.
        let mut keys = Vec::new();
        for dx in (-8..=8).step_by(4) {
            for dz in (-8..=8).step_by(4) {
                keys.push(chunk_key(dx, dz));
            }
        }
        assert_eq!(keys.len(), 25);
        assert_eq!(keys[12], 0);
        assert_eq!(
            iteration_order(&keys),
            vec![
                12, 20, 13, 14, 11, 7, 10, 2, 0, 8, 9, 4, 1, 5, 6, 16, 21, 3, 22,
                15, 24, 17, 18, 19, 23
            ]
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "duplicate key")]
    fn duplicate_key_is_loud_in_debug() {
        // Vanilla's set would drop the second insert; this
        // boundary must not silently return both indices.
        let _ = iteration_order(&[chunk_key(3, 4), chunk_key(3, 4)]);
    }

    #[test]
    fn reorder_grouped_is_slot_preserving_per_group() {
        // Interleaved groups 0 and 1; group 0 holds the zero
        // chunk, which must iterate first within its own slots
        // (0, 2, 4) without touching group 1's slots (1, 3).
        let mut items = vec![
            (0usize, (3, 4)),
            (1usize, (9, 9)),
            (0, (0, 0)),
            (1, (8, 8)),
            (0, (5, 5)),
        ];
        reorder_grouped(&mut items, |i| i.0, |i| i.1);
        assert_eq!(items[0], (0, (0, 0)));
        assert_eq!(items[1].0, 1);
        assert_eq!(items[3].0, 1);
        let mut g0: Vec<_> = [items[0].1, items[2].1, items[4].1].into();
        g0.sort_unstable();
        assert_eq!(g0, vec![(0, 0), (3, 4), (5, 5)]);
        let mut g1 = vec![items[1].1, items[3].1];
        g1.sort_unstable();
        assert_eq!(g1, vec![(8, 8), (9, 9)]);
    }

    #[test]
    fn reorder_grouped_matches_iteration_order_and_dedupes() {
        // Single group: result is exactly iteration_order over
        // the start-chunk keys (the stamp-path use).
        let chunks: Vec<(i32, i32)> =
            (0..25).map(|i| (i, 7)).collect();
        let mut items: Vec<(usize, (i32, i32))> =
            chunks.iter().map(|&c| (0, c)).collect();
        reorder_grouped(&mut items, |i| i.0, |i| i.1);
        let keys: Vec<i64> =
            chunks.iter().map(|&(x, z)| chunk_key(x, z)).collect();
        let expected: Vec<(usize, (i32, i32))> = iteration_order(&keys)
            .iter()
            .map(|&from| (0, chunks[from]))
            .collect();
        assert_eq!(items, expected);
        // Duplicate start chunk: no panic, nothing dropped,
        // the duplicate keeps its slot.
        let mut dup = vec![(0usize, (1, 1)), (0, (0, 0)), (0, (1, 1))];
        reorder_grouped(&mut dup, |i| i.0, |i| i.1);
        assert_eq!(dup[2], (0, (1, 1)));
        assert_eq!(dup[0], (0, (0, 0)));
        assert_eq!(dup[1], (0, (1, 1)));
        // Degenerate inputs are no-ops.
        let mut empty: Vec<(usize, (i32, i32))> = Vec::new();
        reorder_grouped(&mut empty, |i| i.0, |i| i.1);
        let mut one = vec![(0usize, (2, 2))];
        reorder_grouped(&mut one, |i| i.0, |i| i.1);
        assert_eq!(one, vec![(0, (2, 2))]);
    }

    #[test]
    fn reorder_stamp_origins_keys_by_start_chunk_not_block() {
        // Block origins as structure_origin returns them:
        // chunk (3,4) -> (56,72), chunk (0,0) -> (8,8),
        // chunk (-1,-1) -> (-8,-8). The zero CHUNK must
        // iterate first; keyed by block origin it never would.
        let mut items = vec![
            (0usize, (56, 72)),
            (0, (8, 8)),
            (0, (-8, -8)),
        ];
        reorder_stamp_origins(&mut items, |i| i.0, |i| i.1);
        assert_eq!(items[0], (0, (8, 8)));
        let mut rest = vec![items[1].1, items[2].1];
        rest.sort_unstable();
        assert_eq!(rest, vec![(-8, -8), (56, 72)]);
        // Exactly reorder_grouped over the start chunks,
        // including buried-treasure +9 and negative origins,
        // at a size that grows the set table.
        let origins: Vec<(i32, i32)> = (0..25)
            .map(|i| ((i - 12) * 16 + 9, 7 * 16 + 8))
            .collect();
        let mut by_block: Vec<(usize, (i32, i32))> =
            origins.iter().map(|&o| (0, o)).collect();
        reorder_stamp_origins(&mut by_block, |i| i.0, |i| i.1);
        let mut by_chunk: Vec<(usize, (i32, i32))> = origins
            .iter()
            .map(|&(x, z)| (0, (x.div_euclid(16), z.div_euclid(16))))
            .collect();
        reorder_grouped(&mut by_chunk, |i| i.0, |i| i.1);
        let chunks_of: Vec<(i32, i32)> = by_block
            .iter()
            .map(|&(_, (x, z))| (x.div_euclid(16), z.div_euclid(16)))
            .collect();
        let expected: Vec<(i32, i32)> =
            by_chunk.iter().map(|&(_, c)| c).collect();
        assert_eq!(chunks_of, expected);
    }

    #[test]
    fn reorder_grouped_payload_moves_with_its_chunk() {
        // Payload is distinct from the key: the whole item must
        // travel with its start chunk, the later duplicate of
        // chunk (3, 4) keeps its slot with its own payload, and
        // the other group's zero chunk stays first in its slots.
        let mut items = vec![
            (0usize, "a", (3, 4)),
            (1usize, "x", (0, 0)),
            (0, "b", (0, 0)),
            (0, "c", (3, 4)),
            (1, "y", (5, 5)),
        ];
        reorder_grouped(&mut items, |i| i.0, |i| i.2);
        assert_eq!(
            items,
            vec![
                (0, "b", (0, 0)),
                (1, "x", (0, 0)),
                (0, "a", (3, 4)),
                (0, "c", (3, 4)),
                (1, "y", (5, 5)),
            ]
        );
    }

    #[test]
    fn reorder_grouped_interleaved_groups_at_growth_size() {
        // Both groups cross the 24->25 table-growth boundary
        // while interleaved slot-by-slot: neither may leak into
        // the other's slots, and each subsequence must be
        // exactly iteration_order over its own keys.
        let mut items: Vec<(usize, usize, (i32, i32))> = Vec::new();
        for i in 0..25 {
            items.push((0, i, (i as i32, 7)));
            items.push((1, 100 + i, (3, i as i32 - 12)));
        }
        let before = items.clone();
        reorder_grouped(&mut items, |i| i.0, |i| i.2);
        for group in 0..2 {
            let slots: Vec<usize> = before
                .iter()
                .enumerate()
                .filter(|(_, item)| item.0 == group)
                .map(|(slot, _)| slot)
                .collect();
            assert_eq!(slots.len(), 25);
            let keys: Vec<i64> = slots
                .iter()
                .map(|&slot| chunk_key(before[slot].2 .0, before[slot].2 .1))
                .collect();
            let order = iteration_order(&keys);
            for (pos, &slot) in slots.iter().enumerate() {
                assert_eq!(items[slot].0, group, "slot {slot} changed group");
                assert_eq!(items[slot], before[slots[order[pos]]]);
            }
        }
    }

    #[test]
    fn reorder_stamp_origins_chunk_edges_and_same_chunk_duplicate() {
        // Block->chunk conversion at the edges div_euclid exists
        // for: 15 -> chunk 0 (the zero key, iterates first),
        // -1 and -16 -> chunk -1 (same start chunk: the later
        // origin is a duplicate and keeps its slot/payload),
        // -17 -> chunk -2, 16 -> chunk 1. Truncating division
        // would key -1 as chunk 0 and produce a different
        // result, so this pins the conversion, not just order.
        let mut items = vec![
            (0usize, "a", (16, 0)),
            (0, "b", (15, 15)),
            (0, "c", (-1, -1)),
            (0, "d", (-16, -16)),
            (0, "e", (-17, 0)),
        ];
        reorder_stamp_origins(&mut items, |i| i.0, |i| i.2);
        assert_eq!(
            items,
            vec![
                (0, "b", (15, 15)),
                (0, "a", (16, 0)),
                (0, "c", (-1, -1)),
                (0, "d", (-16, -16)),
                (0, "e", (-17, 0)),
            ]
        );
    }

    #[test]
    fn chunk_key_matches_vendored_packing() {
        assert_eq!(chunk_key(0, 0), 0);
        assert_eq!(chunk_key(1, 0), 1);
        assert_eq!(chunk_key(0, 1), 1_i64 << 32);
        assert_eq!(chunk_key(-1, 0), 0xFFFF_FFFF);
        assert_eq!(chunk_key(0, -1), -1_i64 << 32);
        assert_eq!(chunk_key(-1, -1), -1);
        // Packing is injective over the full i32 range (sign bits
        // are preserved per half), so distinct chunks can never
        // collide into one set key.
        assert_ne!(chunk_key(i32::MIN, 0), chunk_key(0, i32::MIN));
        assert_ne!(chunk_key(i32::MAX, -1), chunk_key(-1, i32::MAX));
        assert_eq!(chunk_key(i32::MIN, i32::MIN), -9_223_372_034_707_292_160);
        // Round-trip: each half decodes back to its coordinate
        // over the extremes, so no two chunks share a key.
        for &x in &[i32::MIN, -17, -1, 0, 1, 16, i32::MAX] {
            for &z in &[i32::MIN, -17, -1, 0, 1, 16, i32::MAX] {
                let key = chunk_key(x, z);
                assert_eq!(key as u32 as i32, x);
                assert_eq!((key >> 32) as u32 as i32, z);
            }
        }
        // The zero key (chunk 0,0) iterates first, as in vanilla.
        assert_eq!(
            iteration_order(&[chunk_key(3, 4), chunk_key(0, 0)]),
            vec![1, 0]
        );
    }
}
