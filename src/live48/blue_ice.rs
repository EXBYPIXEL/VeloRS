//! live48 lane: blue-ice blobs (`minecraft:blue_ice`).
//!
//! Production-called (not six-rule complete):
//! `Gen::place_blue_ice` in `src/worldgen.rs`, invoked
//! from `Gen::generate` on the assembled chunk after
//! the material-stage walk + decoration-overlay merge
//! and before `freeze_top_layer`. It gates on
//! `options.decoration`, then replays the canonical
//! attempts from `blue_ice_attempts`: at most one
//! attempt per origin chunk in the 3x3 neighbourhood
//! (density single-owned by
//! `blue_ice_attempt_density_draw`), whose drawn
//! `seed_mix` in-square column at `SEA_LEVEL - 1` is
//! only the scan anchor: `blue_ice_scan_origin`
//! lazily walks that chunk's columns at
//! `SEA_LEVEL - 1` then `SEA_LEVEL - 2` and the first
//! candidate passing the biome gate below and
//! `blue_ice_origin_seeded` is the attempt origin
//! (none = zero attempts; checkerboard fallback is
//! the caller's). Anchors are kept only within growth
//! reach (<=2 cells) of this chunk, so a border blob
//! replays identically in each chunk it can stamp
//! into and each chunk stamps only its intersection.
//! Per candidate the biome gate is
//! `blue_ice_mixed_biome_origin_gate`: the origin
//! column must be frozen / deep-frozen ocean and at
//! least half of the 5x5 footprint centred on it
//! must be too (proposal threshold, not BDS-proven);
//! a rejected attempt skips with zero Horizon draws.
//! Snapshot is +-3 x/z,
//! origin y-6..=y+5: in-chunk cells read the assembled
//! chunk (unknown registry hash = `"stone"`/`Other`,
//! never `"air"`), outside cells read the origin
//! chunk's decoration overlay on a cache hit, else
//! the `terrain_block_name` approximation. A fresh
//! `BlueIceStampGuard` per attempt claims only the
//! real in-chunk cells via `claim_stamped_cells`,
//! runs `blue_ice_stamp_report_in_chunk_overworld`,
//! and stamps `report.local_stamp_cells(..)` as
//! `minecraft:blue_ice` (`set_block` maintains
//! `top_y`; one output owner). Snow caps (the origin
//! included) and already-blue in-chunk cells are
//! protected: Horizon's unconditional origin write
//! is withheld as `protected` over a snow cap /
//! `Other` origin and as `already_blue` over an
//! already-blue origin, never stamped. Clipped
//! cells are reported and released, never claimed
//! as stamped; cross-border completion comes from
//! the canonical replay in the neighbour chunk plus
//! the caller's deferred overlay spill (gated on
//! `counts().deferred`, cells re-derived by replay,
//! snow-cap protection via
//! `blue_ice_spill_surface_protected` /
//! `blue_ice_spill_kept`), not from reading the
//! report's internal `deferred` subset directly.
//!
//! The copied feature itself (sea-level / water /
//! packed-ice seeding gates, origin write, 200 ordered
//! growth attempts) is Horizon's
//! `crates/horizon-world/src/worldgen/blue_ice.rs`;
//! this file is the Bedrock boundary: a minimal
//! synthetic Java registry, a `FeatureWorld` +
//! `PlacementContext` adapter over the caller's
//! terrain classification, and Bedrock names for the
//! writes (only `minecraft:blue_ice` is ever written).
//! Nothing here stamps a chunk; the caller owns the
//! attempt loop and assembled-chunk writes. The
//! production surface is
//! `blue_ice_attempt_density_draw`,
//! `blue_ice_scan_origin`, `blue_ice_origin_seeded`,
//! `blue_ice_mixed_biome_origin_gate`,
//! `BlueIceBlock::from_bedrock_name`,
//! `BlueIceStampGuard::new` / `claim_stamped_cells`,
//! `blue_ice_stamp_report_in_chunk_overworld`,
//! `BlueIceStampReport::local_stamp_cells`,
//! `BlueIceStampReport::counts` (with
//! `BlueIceStampReportCounts::attempted_cells`) for
//! audit logging, and the spill-protection verdicts
//! `blue_ice_spill_surface_protected` /
//! `blue_ice_spill_kept` (plus
//! `blue_ice_spill_surface_snow_cap` under them).
//! `blue_ice_candidate_origins` is test-only: the
//! production scan consumes the lazy iterator
//! directly and never materialises all candidates.
//!
//! Honest limits: one origin per origin chunk and the
//! `seed_mix` stream are caller choices, not
//! BDS-proven; the outside-chunk snapshot is an
//! approximation (overlay cache miss falls back to
//! the terrain profile, so neighbour decoration /
//! material writes can be invisible to the gates and
//! a replay can diverge from the home chunk's view);
//! density/BDS diff, build/tests (freeze cycle) and
//! phone test owed.
use std::collections::{HashMap, HashSet};

/// Frozen-ocean biome ids the mixed-biome origin
/// gate accepts: frozen ocean and deep frozen
/// ocean, single-sourced from `worldgen` (46/47).
/// Cold ocean, frozen river and every other biome
/// do not count toward the fraction.
fn blue_ice_is_frozen_ocean(biome: i32) -> bool {
    biome == crate::worldgen::BIOME_FROZEN_OCEAN
        || biome
            == crate::worldgen::BIOME_DEEP_FROZEN_OCEAN
}

/// Fraction half of the mixed-biome origin gate:
/// the origin column itself must be frozen ocean
/// and the frozen share of the footprint must
/// reach 1/2 (`frozen * 2 >= total`). On the
/// 25-column footprint there is no exact half
/// (25 is odd): 12 frozen fails (`12 * 2 = 24`
/// `< 25`) and 13 passes (`13 * 2 = 26 >= 25`),
/// so 13/25 is the smallest passing count and
/// the verdict is monotonic in `frozen` — every
/// count below 13 fails, every count from 13 to
/// 25 passes, pinned exhaustively over all
/// counts and footprint rotations by
/// `mixed_biome_gate_threshold_exhaustive_counts_and_rotations`.
/// An empty footprint never passes, a
/// non-frozen origin fails at every count,
/// and an impossible count (`frozen > total`)
/// fails closed instead of passing on a
/// saturated/wrapped product.
fn blue_ice_frozen_fraction_gate(
    origin_frozen: bool,
    frozen: usize,
    total: usize,
) -> bool {
    // Overflow-free `frozen * 2 >= total`:
    // with `frozen <= total` checked first,
    // `total - frozen` cannot underflow and
    // `frozen >= total - frozen` is exact
    // (13 >= 25 - 13 passes, 12 >= 13 fails).
    origin_frozen
        && total > 0
        && frozen <= total
        && frozen >= total - frozen
}

/// Mixed-biome origin gate for one blue-ice
/// attempt, called by `Gen::place_blue_ice` in
/// `src/worldgen.rs` before any Horizon draw.
/// Samples the 5x5 column footprint centred on
/// `origin` (dx, dz in -2..=2; `origin[1]` is not
/// read) through the caller's canonical
/// `biome_at(x, z)` — every in-range footprint
/// column exactly once, home and border attempts
/// alike, so the verdict is a pure function of
/// (seed, origin) and replays identically in every
/// chunk the blob can stamp into. Delegates the
/// verdict to `blue_ice_frozen_fraction_gate`:
/// origin frozen/deep-frozen ocean and at least
/// half the footprint frozen/deep-frozen.
/// Footprint columns whose coordinates overflow
/// `i32` are never queried (no wrapping), and
/// any such column fails the gate closed: an
/// incomplete footprint never passes, even at
/// an edge where the in-range columns alone
/// (15 or 20 of 25) would reach 13 frozen, so
/// an extreme origin cannot seed from wrapped
/// or partial neighbours.
/// Threshold 1/2 is a proposal, not vanilla/BDS-
/// proven; phone/BDS diff still owed.
pub(crate) fn blue_ice_mixed_biome_origin_gate(
    origin: [i32; 3],
    mut biome_at: impl FnMut(i32, i32) -> i32,
) -> bool {
    const FOOTPRINT: usize = 25;
    let mut frozen = 0usize;
    let mut origin_frozen = false;
    let mut overflow = false;
    for dz in -2..=2i32 {
        for dx in -2..=2i32 {
            let (Some(x), Some(z)) = (
                origin[0].checked_add(dx),
                origin[2].checked_add(dz),
            ) else {
                overflow = true;
                continue;
            };
            if blue_ice_is_frozen_ocean(biome_at(x, z)) {
                frozen += 1;
                if dx == 0 && dz == 0 {
                    origin_frozen = true;
                }
            }
        }
    }
    !overflow
        && blue_ice_frozen_fraction_gate(
            origin_frozen, frozen, FOOTPRINT)
}

/// Pin: a fully frozen footprint passes, mixing
/// frozen (46) and deep-frozen (47) freely, and
/// the gate queries exactly the 5x5 columns
/// centred on the origin — each once, nothing
/// outside, `origin[1]` ignored.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn mixed_biome_gate_all_frozen_queries_exact_footprint() {
    let mut queried: Vec<(i32, i32)> = Vec::new();
    let pass = blue_ice_mixed_biome_origin_gate(
        [100, 62, -50],
        |x, z| {
            queried.push((x, z));
            if (x + z) % 2 == 0 {
                crate::worldgen::BIOME_FROZEN_OCEAN
            } else {
                crate::worldgen::BIOME_DEEP_FROZEN_OCEAN
            }
        },
    );
    assert!(pass);
    queried.sort_unstable();
    let mut want: Vec<(i32, i32)> = (-2..=2)
        .flat_map(|dz| {
            (-2..=2).map(move |dx| (100 + dx, -50 + dz))
        })
        .collect();
    want.sort_unstable();
    assert_eq!(queried, want);
}

/// Pin: the 1/2 threshold on 25 columns is 13
/// frozen (origin included) passes, 12 fails; the
/// fraction helper itself agrees at the boundary
/// and never passes an empty footprint.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn mixed_biome_gate_fraction_boundary_is_thirteen_of_25() {
    // Frozen columns: the first `n` footprint
    // columns in row-major order, origin (0, 0)
    // forced frozen by swapping it in when needed.
    let gate_with = |n: usize| {
        let cells: Vec<(i32, i32)> = (-2..=2)
            .flat_map(|dz| {
                (-2..=2).map(move |dx| (dx, dz))
            })
            .collect();
        let mut frozen: Vec<(i32, i32)> =
            cells[..n].to_vec();
        if !frozen.contains(&(0, 0)) {
            frozen[n - 1] = (0, 0);
        }
        blue_ice_mixed_biome_origin_gate(
            [0, 62, 0],
            |x, z| {
                if frozen.contains(&(x, z)) {
                    crate::worldgen::BIOME_FROZEN_OCEAN
                } else {
                    crate::worldgen::BIOME_COLD_OCEAN
                }
            },
        )
    };
    assert!(gate_with(13), "13/25 must pass");
    assert!(!gate_with(12), "12/25 must fail");
    assert!(blue_ice_frozen_fraction_gate(true, 13, 25));
    assert!(!blue_ice_frozen_fraction_gate(true, 12, 25));
    assert!(!blue_ice_frozen_fraction_gate(true, 0, 0));
    // Exact half passes (`>=`, not `>`): every
    // pin above uses the odd 25 footprint, where
    // `frozen * 2 > total` gives identical
    // verdicts (26 > 25, 24 < 25), so a strict->
    // regression would pass them all. Even
    // totals separate the two: 12/24 and 1/2 are
    // exactly 1/2 and must pass, one below fails.
    assert!(blue_ice_frozen_fraction_gate(true, 12, 24));
    assert!(!blue_ice_frozen_fraction_gate(true, 11, 24));
    assert!(blue_ice_frozen_fraction_gate(true, 1, 2));
    assert!(!blue_ice_frozen_fraction_gate(true, 0, 2));
    assert!(blue_ice_frozen_fraction_gate(true, 1, 1));
    assert!(!blue_ice_frozen_fraction_gate(false, 12, 24));
}

/// Pin (exhaustive over count): for every
/// attainable frozen count 0..=25, every one of
/// the 24 rotations of the non-origin footprint
/// columns, and both origin states, the gate
/// passes iff the origin is frozen and the count
/// reaches 13 — 12/25 always fails, 13/25 always
/// passes, no arrangement of the same count
/// flips the verdict. Frozen columns alternate
/// frozen / deep-frozen ocean so both ids count
/// at every count; the rest are cold ocean. The
/// fraction helper agrees at every count. (Not
/// all 2^25 subsets: the verdict depends only
/// on origin state + count, and both are swept
/// exhaustively here.)
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn mixed_biome_gate_threshold_exhaustive_counts_and_rotations() {
    let non_origin: Vec<(i32, i32)> = (-2..=2)
        .flat_map(|dz| {
            (-2..=2).map(move |dx| (dx, dz))
        })
        .filter(|&cell| cell != (0, 0))
        .collect();
    assert_eq!(non_origin.len(), 24);
    // Gate verdict with exactly `n` frozen columns
    // of 25: the origin iff `origin_frozen`, plus
    // a rotation-selected run of non-origin cells.
    let gate_with = |n: usize,
                     rotation: usize,
                     origin_frozen: bool| {
        let others = if origin_frozen { n - 1 } else { n };
        let mut frozen: Vec<(i32, i32)> = (0..others)
            .map(|i| {
                non_origin[(rotation + i) % 24]
            })
            .collect();
        if origin_frozen {
            frozen.push((0, 0));
        }
        assert_eq!(frozen.len(), n);
        blue_ice_mixed_biome_origin_gate(
            [0, 62, 0],
            |x, z| {
                if frozen.contains(&(x, z)) {
                    if (x + z) % 2 == 0 {
                        crate::worldgen::BIOME_FROZEN_OCEAN
                    } else {
                        crate::worldgen::BIOME_DEEP_FROZEN_OCEAN
                    }
                } else {
                    crate::worldgen::BIOME_COLD_OCEAN
                }
            },
        )
    };
    for n in 0..=25usize {
        assert_eq!(
            blue_ice_frozen_fraction_gate(true, n, 25),
            n >= 13,
            "helper origin-frozen {n}/25"
        );
        assert!(
            !blue_ice_frozen_fraction_gate(false, n, 25),
            "helper origin-cold {n}/25"
        );
        for rotation in 0..24usize {
            if n >= 1 {
                assert_eq!(
                    gate_with(n, rotation, true),
                    n >= 13,
                    "origin-frozen {n}/25 rotation {rotation}"
                );
            }
            if n <= 24 {
                assert!(
                    !gate_with(n, rotation, false),
                    "origin-cold {n}/25 rotation {rotation}"
                );
            }
        }
    }
    // The boundary itself, named plainly:
    // 13 is the smallest passing count.
    assert!(!gate_with(12, 0, true), "12/25 must fail");
    assert!(gate_with(13, 0, true), "13/25 must pass");
    // Gate-level smallest pass, per rotation:
    // scanning every attainable count 0..=25
    // (origin frozen, so 0 is unattainable and
    // the scan starts at 1) the first pass is
    // exactly 13/25 for all 24 rotations, and
    // the passing set is exactly 13..=25 -- one
    // threshold crossing, never a pass below it
    // or a relapse above it, whatever the
    // arrangement. The helper-only scan below
    // cannot pin this: a gate that miscounted
    // the footprint (e.g. dropped the origin or
    // double-counted a column) would shift its
    // own smallest pass while the helper stayed
    // at 13.
    for rotation in 0..24usize {
        let passing: Vec<usize> = (1..=25usize)
            .filter(|&n| gate_with(n, rotation, true))
            .collect();
        assert_eq!(
            passing,
            (13..=25usize).collect::<Vec<_>>(),
            "rotation {rotation} passing counts"
        );
        assert_eq!(
            passing.first(),
            Some(&13),
            "rotation {rotation} smallest passing count"
        );
    }
    assert_eq!(
        (0..=25usize).find(|&n| {
            blue_ice_frozen_fraction_gate(true, n, 25)
        }),
        Some(13),
        "smallest passing count of 25"
    );
    // Impossible counts fail closed, never
    // pass on a saturated/wrapped product.
    assert!(!blue_ice_frozen_fraction_gate(true, 26, 25));
    assert!(!blue_ice_frozen_fraction_gate(
        true,
        usize::MAX,
        25
    ));
}

/// Pin: the origin column itself may be
/// deep-frozen ocean (47), not only frozen
/// ocean (46), at the same threshold. The
/// exhaustive pin above alternates ids by
/// `(x + z) % 2`, so its origin (0, 0) is
/// always 46 and a gate that counted 47 in
/// the footprint but rejected it as the
/// origin would pass it. Here, for every
/// attainable count 1..=25 and every one of
/// the 24 rotations of the non-origin
/// columns, a deep-frozen origin passes iff
/// the count reaches 13 (12 fails, 13 is the
/// smallest pass), with the other frozen
/// columns split between 46 and 47. Queries
/// are exactly the 25-column footprint centred
/// on a translated origin (101, -57), in exact
/// row-major query order (dz -2..=2 outer, dx
/// -2..=2 inner; each column once, origin
/// included, nothing outside) at every count
/// and rotation -- a sorted-set pin at (0, 0)
/// would miss a transposed dx/dz scan, a
/// reordered scan, or origin-relative queries
/// that never add the origin. The columns actually
/// served frozen number exactly the pinned
/// count. A count-only query pin would miss a
/// gate that duplicated one column and skipped
/// another while still querying 25 times.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn mixed_biome_gate_deep_frozen_origin_threshold_counts_rotations() {
    let non_origin: Vec<(i32, i32)> = (-2..=2)
        .flat_map(|dz| {
            (-2..=2).map(move |dx| (dx, dz))
        })
        .filter(|&cell| cell != (0, 0))
        .collect();
    assert_eq!(non_origin.len(), 24);
    for rotation in 0..24usize {
        for n in 1..=25usize {
            let mut frozen = vec![(0, 0)];
            frozen.extend((0..n - 1).map(|i| {
                non_origin[(rotation + i) % 24]
            }));
            assert_eq!(frozen.len(), n);
            let mut queried: Vec<(i32, i32)> =
                Vec::new();
            let mut served_frozen = 0usize;
            let mut served_deep_others = 0usize;
            let mut served_frozen_others = 0usize;
            let pass = blue_ice_mixed_biome_origin_gate(
                [101, 62, -57],
                |x, z| {
                    queried.push((x, z));
                    if (x, z) == (101, -57) {
                        served_frozen += 1;
                        return crate::worldgen::
                            BIOME_DEEP_FROZEN_OCEAN;
                    }
                    match frozen.iter().position(|&cell| {
                        cell == (x - 101, z + 57)
                    })
                    {
                        Some(index) if index % 2 == 0 => {
                            served_frozen += 1;
                            served_deep_others += 1;
                            crate::worldgen::
                                BIOME_DEEP_FROZEN_OCEAN
                        }
                        Some(_) => {
                            served_frozen += 1;
                            served_frozen_others += 1;
                            crate::worldgen::
                                BIOME_FROZEN_OCEAN
                        }
                        None => {
                            crate::worldgen::
                                BIOME_COLD_OCEAN
                        }
                    }
                },
            );
            assert_eq!(
                pass,
                n >= 13,
                "deep origin {n}/25 rotation {rotation}"
            );
            // No sorting: exact query sequence.
            let want: Vec<(i32, i32)> = (-2..=2)
                .flat_map(|dz| {
                    (-2..=2)
                        .map(move |dx| (101 + dx, -57 + dz))
                })
                .collect();
            assert_eq!(want.len(), 25);
            assert_eq!(want[12], (101, -57));
            assert_eq!(
                queried, want,
                "deep origin {n}/25 rotation {rotation} queries"
            );
            assert_eq!(
                served_frozen, n,
                "deep origin {n}/25 rotation {rotation} served"
            );
            if n == 13 {
                // Both ids really occur among the
                // 12 non-origin frozen columns.
                assert!(served_deep_others > 0);
                assert!(served_frozen_others > 0);
                assert_eq!(
                    served_deep_others
                        + served_frozen_others,
                    12
                );
            }
        }
    }
}

/// Pin: a non-frozen origin fails even when every
/// other footprint column is frozen (24/25), and
/// cold ocean (44) never counts toward the
/// fraction: origin + 11 deep-frozen + 13 cold
/// fails, one more deep-frozen passes.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn mixed_biome_gate_origin_must_be_frozen_cold_never_counts() {
    let origin_cold =
        blue_ice_mixed_biome_origin_gate(
            [7, 62, 7],
            |x, z| {
                if (x, z) == (7, 7) {
                    crate::worldgen::BIOME_COLD_OCEAN
                } else {
                    crate::worldgen::BIOME_FROZEN_OCEAN
                }
            },
        );
    assert!(!origin_cold);
    let with_deep = |deep: usize| {
        let mut seen = 0usize;
        blue_ice_mixed_biome_origin_gate(
            [0, 62, 0],
            |x, z| {
                if (x, z) == (0, 0) {
                    crate::worldgen::BIOME_FROZEN_OCEAN
                } else if seen < deep {
                    seen += 1;
                    crate::worldgen::BIOME_DEEP_FROZEN_OCEAN
                } else {
                    crate::worldgen::BIOME_COLD_OCEAN
                }
            },
        )
    };
    assert!(!with_deep(11), "12 frozen of 25 must fail");
    assert!(with_deep(12), "13 frozen of 25 must pass");
}

/// Pin: an origin whose 5x5 footprint would
/// overflow `i32` never wraps or panics and
/// fails closed even when every in-range
/// column is frozen: corners query only the
/// 9 in-range columns, edges 15 and near-edges
/// 20 — the latter two would reach 13 frozen
/// on the in-range columns alone, so only the
/// overflow fail-closed rule rejects them.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn mixed_biome_gate_extreme_origin_fails_closed_no_wrap() {
    for (origin, want_queries) in [
        ([i32::MAX, 62, i32::MAX], 9usize),
        ([i32::MAX, 62, i32::MIN], 9),
        ([i32::MIN, 62, i32::MAX], 9),
        ([i32::MIN, 62, i32::MIN], 9),
        ([i32::MAX, 62, 0], 15),
        ([i32::MIN, 62, 0], 15),
        ([0, 62, i32::MAX], 15),
        ([0, 62, i32::MIN], 15),
        ([i32::MAX - 1, 62, 0], 20),
        ([i32::MIN + 1, 62, 0], 20),
        ([0, 62, i32::MAX - 1], 20),
        ([0, 62, i32::MIN + 1], 20),
    ] {
        let mut queried: Vec<(i32, i32)> = Vec::new();
        let pass = blue_ice_mixed_biome_origin_gate(
            origin,
            |x, z| {
                // No wrapped coordinate: every
                // query stays within 2 of origin
                // on each axis (checked, so a
                // wrap would fail this assert).
                assert!(
                    x.checked_sub(origin[0])
                        .is_some_and(|d| d.abs() <= 2)
                        && z.checked_sub(origin[2])
                            .is_some_and(|d| d.abs() <= 2),
                    "wrapped query ({x}, {z})                      for origin {origin:?}"
                );
                queried.push((x, z));
                crate::worldgen::BIOME_FROZEN_OCEAN
            },
        );
        assert!(!pass, "origin {origin:?} must fail");
        assert_eq!(
            queried.len(),
            want_queries,
            "origin {origin:?}"
        );
        queried.sort_unstable();
        queried.dedup();
        assert_eq!(
            queried.len(),
            want_queries,
            "duplicate query for origin {origin:?}"
        );
    }
}

/// Pin (exact-fraction overflow): all 12
/// overflow origins (4 corners, 4 edges, 4
/// near-edges) fail closed even when the
/// frozen columns served are exactly the
/// smallest count reaching 1/2 of the
/// in-range columns -- 5/9 at corners, 8/15
/// at edges, 10/20 (exact half) at
/// near-edges, origin frozen and included,
/// frozen/deep-frozen alternating, the rest
/// cold ocean. The all-frozen pin above
/// cannot catch a gate that shrinks the
/// denominator to the queried columns and
/// drops the overflow rule only at the
/// boundary (e.g. a strict-`>` fraction, or
/// an overflow column counted cold in a
/// shrunk total): here the fraction helper
/// passes at the served count over the
/// in-range total and fails one below it, so
/// the overflow rule is the sole rejector
/// and any denominator shrink that lets an
/// exact-half incomplete footprint through
/// flips this verdict. Queries are exactly
/// the in-range cells, each once.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn mixed_biome_gate_overflow_exact_fraction_fails_closed() {
    for (origin, want_queries, frozen_want) in [
        ([i32::MAX, 62, i32::MAX], 9usize, 5usize),
        ([i32::MAX, 62, i32::MIN], 9, 5),
        ([i32::MIN, 62, i32::MAX], 9, 5),
        ([i32::MIN, 62, i32::MIN], 9, 5),
        ([i32::MAX, 62, 0], 15, 8),
        ([i32::MIN, 62, 0], 15, 8),
        ([0, 62, i32::MAX], 15, 8),
        ([0, 62, i32::MIN], 15, 8),
        ([i32::MAX - 1, 62, 0], 20, 10),
        ([i32::MIN + 1, 62, 0], 20, 10),
        ([0, 62, i32::MAX - 1], 20, 10),
        ([0, 62, i32::MIN + 1], 20, 10),
    ] {
        // Exact fraction: smallest frozen count
        // reaching 1/2 of the in-range total.
        assert_eq!(
            frozen_want,
            (want_queries + 1) / 2,
            "origin {origin:?}"
        );
        assert!(
            blue_ice_frozen_fraction_gate(
                true, frozen_want, want_queries),
            "origin {origin:?}: served fraction \
             must pass over in-range total"
        );
        assert!(
            !blue_ice_frozen_fraction_gate(
                true, frozen_want - 1, want_queries),
            "origin {origin:?}: one below exact \
             fraction must fail"
        );
        // In-range footprint cells, checked so
        // no wrapped coordinate is ever served.
        let mut cells: Vec<(i32, i32)> = Vec::new();
        for dz in -2..=2i32 {
            for dx in -2..=2i32 {
                if let (Some(x), Some(z)) = (
                    origin[0].checked_add(dx),
                    origin[2].checked_add(dz),
                ) {
                    cells.push((x, z));
                }
            }
        }
        assert_eq!(
            cells.len(), want_queries,
            "origin {origin:?}"
        );
        // Frozen set: the origin plus the first
        // `frozen_want - 1` other in-range cells.
        let mut frozen_cells =
            vec![(origin[0], origin[2])];
        frozen_cells.extend(
            cells
                .iter()
                .copied()
                .filter(|&cell| {
                    cell != (origin[0], origin[2])
                })
                .take(frozen_want - 1),
        );
        assert_eq!(
            frozen_cells.len(), frozen_want,
            "origin {origin:?}"
        );
        let mut queried: Vec<(i32, i32)> = Vec::new();
        let pass = blue_ice_mixed_biome_origin_gate(
            origin,
            |x, z| {
                queried.push((x, z));
                match frozen_cells
                    .iter()
                    .position(|&cell| cell == (x, z))
                {
                    Some(index) if index % 2 == 0 => {
                        crate::worldgen::BIOME_FROZEN_OCEAN
                    }
                    Some(_) => crate::worldgen::
                        BIOME_DEEP_FROZEN_OCEAN,
                    None => {
                        crate::worldgen::BIOME_COLD_OCEAN
                    }
                }
            },
        );
        assert!(
            !pass,
            "origin {origin:?}: exact fraction \
             {frozen_want}/{want_queries} on an \
             overflow footprint must fail closed"
        );
        queried.sort_unstable();
        cells.sort_unstable();
        assert_eq!(queried, cells, "origin {origin:?}");
    }
}

/// Pin (smallest pass x rotations x overflow):
/// 13/25 is the smallest passing frozen count
/// in-range at every one of the 24 rotations
/// (12 fails, 13 passes, origin frozen and
/// included, frozen/deep-frozen alternating),
/// yet exactly that count on an overflow
/// footprint fails closed at every rotation
/// of the served non-origin cells. Edges serve
/// 15 columns and near-edges 20, both >= 13,
/// so the count reaches the 13/25 threshold
/// and more than half the served columns; only
/// the overflow rule rejects it, whatever the
/// arrangement. (Corners serve 9 < 13 and
/// cannot reach the count; the all-frozen pin
/// above covers them.) Queries are exact at
/// every rotation, in-range and overflow
/// alike: the full in-range footprint once
/// each in row-major order (dz outer, dx
/// inner), no wrap, no short-circuit, and
/// the columns actually served frozen number
/// exactly the pinned count (12 or 13
/// in-range, 13 on overflow) -- a gate that
/// queried a wrapped/shrunk/duplicated set,
/// or served itself a different frozen count
/// than the arrangement names, flips a query
/// or served-count assert, not just a verdict.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn mixed_biome_gate_thirteen_rotations_overflow_fails_closed() {
    // In-range control: smallest pass is 13.
    let non_origin: Vec<(i32, i32)> = (-2..=2)
        .flat_map(|dz| {
            (-2..=2).map(move |dx| (dx, dz))
        })
        .filter(|&cell| cell != (0, 0))
        .collect();
    assert_eq!(non_origin.len(), 24);
    for rotation in 0..24usize {
        for (n, want) in [(12usize, false), (13, true)] {
            let mut frozen = vec![(0, 0)];
            frozen.extend((0..n - 1).map(|i| {
                non_origin[(rotation + i) % 24]
            }));
            assert_eq!(frozen.len(), n);
            let mut queried: Vec<(i32, i32)> =
                Vec::new();
            let mut served_frozen = 0usize;
            let pass = blue_ice_mixed_biome_origin_gate(
                [0, 62, 0],
                |x, z| {
                    queried.push((x, z));
                    match frozen
                        .iter()
                        .position(|&cell| cell == (x, z))
                    {
                        Some(index) => {
                            served_frozen += 1;
                            if index % 2 == 0 {
                                crate::worldgen::
                                    BIOME_FROZEN_OCEAN
                            } else {
                                crate::worldgen::
                                    BIOME_DEEP_FROZEN_OCEAN
                            }
                        }
                        None => {
                            crate::worldgen::
                                BIOME_COLD_OCEAN
                        }
                    }
                },
            );
            assert_eq!(
                pass, want,
                "in-range {n}/25 rotation {rotation}"
            );
            // Exact queries: full 5x5 footprint,
            // each column once, row-major order.
            let want_queries: Vec<(i32, i32)> =
                (-2..=2)
                    .flat_map(|dz| {
                        (-2..=2)
                            .map(move |dx| (dx, dz))
                    })
                    .collect();
            assert_eq!(
                queried, want_queries,
                "in-range {n}/25 rotation {rotation} \
                 queries"
            );
            assert_eq!(
                served_frozen, n,
                "in-range rotation {rotation} \
                 served frozen"
            );
        }
    }
    assert!(blue_ice_frozen_fraction_gate(true, 13, 25));
    assert!(!blue_ice_frozen_fraction_gate(true, 12, 25));
    // Overflow: the same 13 frozen columns,
    // origin included, rotated through every
    // served non-origin cell, always fail.
    for (origin, want_queries) in [
        ([i32::MAX, 62, 0], 15usize),
        ([i32::MIN, 62, 0], 15),
        ([0, 62, i32::MAX], 15),
        ([0, 62, i32::MIN], 15),
        ([i32::MAX - 1, 62, 0], 20),
        ([i32::MIN + 1, 62, 0], 20),
        ([0, 62, i32::MAX - 1], 20),
        ([0, 62, i32::MIN + 1], 20),
    ] {
        let mut cells: Vec<(i32, i32)> = Vec::new();
        for dz in -2..=2i32 {
            for dx in -2..=2i32 {
                if let (Some(x), Some(z)) = (
                    origin[0].checked_add(dx),
                    origin[2].checked_add(dz),
                ) {
                    cells.push((x, z));
                }
            }
        }
        assert_eq!(
            cells.len(), want_queries,
            "origin {origin:?}"
        );
        // 13 frozen also clears 1/2 of the
        // served columns alone (13/15, 13/20),
        // so neither the 13/25 threshold nor a
        // shrunk-denominator fraction rejects
        // it: overflow is the sole rejector.
        assert!(
            blue_ice_frozen_fraction_gate(
                true, 13, want_queries),
            "origin {origin:?}: 13/{want_queries} \
             served fraction must pass"
        );
        let others: Vec<(i32, i32)> = cells
            .iter()
            .copied()
            .filter(|&cell| {
                cell != (origin[0], origin[2])
            })
            .collect();
        let others_len = others.len();
        for rotation in 0..others_len {
            let mut frozen_cells =
                vec![(origin[0], origin[2])];
            frozen_cells.extend((0..12).map(|i| {
                others[(rotation + i) % others_len]
            }));
            assert_eq!(frozen_cells.len(), 13);
            let mut unique = frozen_cells.clone();
            unique.sort_unstable();
            unique.dedup();
            assert_eq!(unique.len(), 13);
            let mut queried: Vec<(i32, i32)> =
                Vec::new();
            let mut served_frozen = 0usize;
            let pass = blue_ice_mixed_biome_origin_gate(
                origin,
                |x, z| {
                    queried.push((x, z));
                    match frozen_cells
                        .iter()
                        .position(|&cell| cell == (x, z))
                    {
                        Some(index) => {
                            served_frozen += 1;
                            if index % 2 == 0 {
                                crate::worldgen::
                                    BIOME_FROZEN_OCEAN
                            } else {
                                crate::worldgen::
                                    BIOME_DEEP_FROZEN_OCEAN
                            }
                        }
                        None => {
                            crate::worldgen::
                                BIOME_COLD_OCEAN
                        }
                    }
                },
            );
            assert!(
                !pass,
                "origin {origin:?} rotation {rotation}: \
                 13 frozen on an overflow footprint \
                 must fail closed"
            );
            // Exact queries: `cells` is built
            // row-major (dz outer, dx inner) from
            // checked adds, so equality pins the
            // in-range set, each column once, in
            // order, with no wrapped coordinate.
            assert_eq!(
                queried, cells,
                "origin {origin:?} rotation {rotation} \
                 queries"
            );
            assert_eq!(
                served_frozen, 13,
                "origin {origin:?} rotation {rotation} \
                 served frozen"
            );
        }
    }
}

/// Pin: exactly two biome ids count as frozen
/// ocean -- frozen (46) and deep-frozen (47).
/// Every other id in and around the ocean band
/// is rejected by the classifier, including the
/// adjacent deep-cold ocean (45) and bamboo
/// jungle (48), other frozen-sounding biomes
/// (frozen river, ice spikes), and unknown /
/// negative ids, so a range check (`45..=47`,
/// `>= 46`) cannot slip through where the
/// cold-ocean-only filler elsewhere would not
/// catch it. At gate level each such id also
/// fails both as 12 of the footprint columns
/// beside a frozen origin (only 1 of 25 then
/// counts) and as the origin itself with all
/// 24 neighbours frozen; the two real ids pass
/// as the 12 beside the origin (13 of 25).
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn mixed_biome_gate_only_frozen_ocean_ids_count() {
    for biome in -2..=200 {
        assert_eq!(
            blue_ice_is_frozen_ocean(biome),
            biome
                == crate::worldgen::BIOME_FROZEN_OCEAN
                || biome
                    == crate::worldgen::BIOME_DEEP_FROZEN_OCEAN,
            "biome {biome}"
        );
    }
    for biome in [i32::MIN, -1, 45, 48, i32::MAX] {
        assert!(
            !blue_ice_is_frozen_ocean(biome),
            "biome {biome} must not count"
        );
    }
    // Frozen origin + 12 columns of `candidate`
    // + 12 cold ocean: passes iff candidate counts.
    let gate_with_candidate = |candidate: i32| {
        let mut seen = 0usize;
        blue_ice_mixed_biome_origin_gate(
            [0, 62, 0],
            |x, z| {
                if (x, z) == (0, 0) {
                    crate::worldgen::BIOME_FROZEN_OCEAN
                } else if seen < 12 {
                    seen += 1;
                    candidate
                } else {
                    crate::worldgen::BIOME_COLD_OCEAN
                }
            },
        )
    };
    assert!(gate_with_candidate(
        crate::worldgen::BIOME_FROZEN_OCEAN
    ));
    assert!(gate_with_candidate(
        crate::worldgen::BIOME_DEEP_FROZEN_OCEAN
    ));
    for candidate in [
        crate::worldgen::BIOME_DEEP_COLD_OCEAN,
        crate::worldgen::BIOME_BAMBOO_JUNGLE,
        crate::worldgen::BIOME_FROZEN_RIVER,
        crate::worldgen::BIOME_ICE_SPIKES,
        crate::worldgen::BIOME_SNOWY_PLAINS,
        -1,
        999,
    ] {
        assert!(
            !gate_with_candidate(candidate),
            "12x biome {candidate} beside frozen origin must fail"
        );
        assert!(
            !blue_ice_mixed_biome_origin_gate(
                [0, 62, 0],
                |x, z| {
                    if (x, z) == (0, 0) {
                        candidate
                    } else {
                        crate::worldgen::BIOME_FROZEN_OCEAN
                    }
                },
            ),
            "origin biome {candidate} must fail with 24 frozen"
        );
    }
}

/// Pin: the mixed gate's query pattern is part
/// of the replay contract. It always queries
/// the full in-range footprint exactly once in
/// row-major order (dz outer, dx inner) -- no
/// short-circuit when the origin is non-frozen
/// or the footprint overflows -- and the verdict
/// and queries are invariant to `origin[1]`,
/// even at `i32` extremes, since only the
/// origin column (x, z) is sampled. The passing
/// case is exactly 13 frozen columns alternating
/// frozen / deep-frozen ocean, origin included.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn mixed_biome_gate_query_order_y_invariant_no_short_circuit() {
    let row_major = |ox: i32, oz: i32| -> Vec<(i32, i32)> {
        (-2..=2)
            .flat_map(|dz| {
                (-2..=2).map(move |dx| (ox + dx, oz + dz))
            })
            .collect()
    };
    for y in [i32::MIN, -64, 62, i32::MAX] {
        let mut queried: Vec<(i32, i32)> = Vec::new();
        let pass = blue_ice_mixed_biome_origin_gate(
            [10, y, -20],
            |x, z| {
                queried.push((x, z));
                let index =
                    ((z + 20 + 2) * 5 + (x - 10 + 2)) as usize;
                if index < 13 {
                    if index % 2 == 0 {
                        crate::worldgen::BIOME_FROZEN_OCEAN
                    } else {
                        crate::worldgen::BIOME_DEEP_FROZEN_OCEAN
                    }
                } else {
                    crate::worldgen::BIOME_COLD_OCEAN
                }
            },
        );
        assert!(pass, "13/25 mixed at y={y} must pass");
        assert_eq!(queried, row_major(10, -20), "y={y}");
        // Non-frozen origin, all neighbours frozen:
        // still the full footprint, same order.
        let mut queried: Vec<(i32, i32)> = Vec::new();
        let pass = blue_ice_mixed_biome_origin_gate(
            [10, y, -20],
            |x, z| {
                queried.push((x, z));
                if (x, z) == (10, -20) {
                    crate::worldgen::BIOME_COLD_OCEAN
                } else {
                    crate::worldgen::BIOME_FROZEN_OCEAN
                }
            },
        );
        assert!(!pass, "cold origin at y={y} must fail");
        assert_eq!(queried, row_major(10, -20), "y={y}");
        // Overflow edge: only the 15 in-range
        // columns, still row-major, still fails.
        let mut queried: Vec<(i32, i32)> = Vec::new();
        let pass = blue_ice_mixed_biome_origin_gate(
            [i32::MAX, y, 0],
            |x, z| {
                queried.push((x, z));
                crate::worldgen::BIOME_FROZEN_OCEAN
            },
        );
        assert!(!pass, "overflow at y={y} must fail");
        let want: Vec<(i32, i32)> = (-2..=2)
            .flat_map(|dz| {
                (-2..=0).map(move |dx| (i32::MAX + dx, dz))
            })
            .collect();
        assert_eq!(queried, want, "y={y}");
    }
}

/// Pin (geometric rotations): the rotations
/// above are cyclic shifts of the row-major
/// non-origin list, so every arrangement they
/// serve is a contiguous run of that list. A
/// direction-weighted gate (north rows or one
/// quadrant counting extra) could agree with
/// every such run yet flip when the same
/// arrangement is rotated as a shape. Here the
/// 12- and 13-column arrangements (origin plus
/// the first non-origin columns, a north-biased
/// shape) are rotated 90/180/270 degrees in
/// the footprint -- four genuinely distinct
/// arrangements per count, asserted below --
/// at an offset origin, with either frozen id
/// as the origin and the other frozen columns
/// alternating frozen / deep-frozen. The
/// threshold is rotation-invariant: 12/25
/// fails and 13/25 passes at every geometric
/// rotation, queries stay the exact row-major
/// footprint, and the columns actually served
/// frozen number exactly the pinned count.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn mixed_biome_gate_threshold_geometric_rotations() {
    let non_origin: Vec<(i32, i32)> = (-2..=2)
        .flat_map(|dz| {
            (-2..=2).map(move |dx| (dx, dz))
        })
        .filter(|&cell| cell != (0, 0))
        .collect();
    assert_eq!(non_origin.len(), 24);
    let rotate = |cell: (i32, i32), rotation: usize| {
        match rotation {
            0 => cell,
            1 => (cell.1, -cell.0),
            2 => (-cell.0, -cell.1),
            _ => (-cell.1, cell.0),
        }
    };
    for n in [12usize, 13] {
        let mut arrangements: Vec<Vec<(i32, i32)>> =
            Vec::new();
        for rotation in 0..4usize {
            let mut frozen = vec![(0, 0)];
            frozen.extend((0..n - 1).map(|i| {
                rotate(non_origin[i], rotation)
            }));
            assert_eq!(frozen.len(), n);
            let mut sorted = frozen.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(
                sorted.len(), n,
                "{n}/25 rotation {rotation} unique cells"
            );
            arrangements.push(sorted);
            for origin_biome in [
                crate::worldgen::BIOME_FROZEN_OCEAN,
                crate::worldgen::BIOME_DEEP_FROZEN_OCEAN,
            ] {
                let mut queried: Vec<(i32, i32)> =
                    Vec::new();
                let mut served_frozen = 0usize;
                let mut served_ids: Vec<i32> = Vec::new();
                let pass =
                    blue_ice_mixed_biome_origin_gate(
                        [100, 62, -50],
                        |x, z| {
                            queried.push((x, z));
                            match frozen.iter().position(
                                |&cell| {
                                    cell
                                        == (x - 100, z + 50)
                                },
                            ) {
                                Some(0) => {
                                    served_frozen += 1;
                                    served_ids
                                        .push(origin_biome);
                                    origin_biome
                                }
                                Some(index) => {
                                    served_frozen += 1;
                                    let id = if index % 2
                                        == 0
                                    {
                                        crate::worldgen::
                                            BIOME_FROZEN_OCEAN
                                    } else {
                                        crate::worldgen::
                                            BIOME_DEEP_FROZEN_OCEAN
                                    };
                                    served_ids.push(id);
                                    id
                                }
                                None => {
                                    crate::worldgen::
                                        BIOME_COLD_OCEAN
                                }
                            }
                        },
                    );
                assert_eq!(
                    pass,
                    n >= 13,
                    "{n}/25 rotation {rotation}                      origin {origin_biome}"
                );
                assert_eq!(
                    served_frozen, n,
                    "{n}/25 rotation {rotation} served"
                );
                assert!(
                    served_ids.contains(
                        &crate::worldgen::BIOME_FROZEN_OCEAN
                    ) && served_ids.contains(
                        &crate::worldgen::
                            BIOME_DEEP_FROZEN_OCEAN
                    ),
                    "{n}/25 rotation {rotation} both ids"
                );
                let want_queries: Vec<(i32, i32)> =
                    (-2..=2)
                        .flat_map(|dz| {
                            (-2..=2).map(move |dx| {
                                (100 + dx, -50 + dz)
                            })
                        })
                        .collect();
                assert_eq!(
                    queried, want_queries,
                    "{n}/25 rotation {rotation} queries"
                );
            }
        }
        arrangements.sort();
        arrangements.dedup();
        assert_eq!(
            arrangements.len(),
            4,
            "{n}/25 geometric rotations must be              four distinct arrangements"
        );
    }
    assert!(!blue_ice_frozen_fraction_gate(true, 12, 25));
    assert!(blue_ice_frozen_fraction_gate(true, 13, 25));
}

/// Pin (geometric rotations, scattered
/// shapes): the geometric pin above rotates
/// one north-biased contiguous shape, so a
/// gate weighting corners, edges, centre,
/// one diagonal or checkerboard parity
/// extra could still agree with it. Here
/// four 13-cell shapes (origin included)
/// are pinned instead: even-parity
/// checkerboard, diagonal band
/// `|dx - dz| <= 1`, corners plus edge
/// midpoints plus inner cross, and an
/// asymmetric scattered set; the 12-cell
/// arm is the same shape minus its last
/// listed non-origin cell. Every shape is
/// rotated 0/90/180/270 degrees and also
/// reflected then rotated (8 dihedral
/// images; symmetric shapes collapse to
/// the asserted distinct counts, the
/// scattered shape gives 8 distinct
/// arrangements at both counts, proving
/// the transforms really move cells).
/// 12/25 fails and 13/25 passes at every
/// image, with either frozen id at the
/// origin, the other frozen columns
/// alternating frozen / deep-frozen, exact
/// row-major queries at an offset origin,
/// and exactly the pinned count served
/// frozen. Cold-origin arm: 13 frozen
/// neighbours (shape minus origin plus
/// one transformed non-shape cell) with a
/// cold origin fails at every image, so
/// reaching the threshold count without
/// a frozen origin never passes, in any
/// orientation.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn mixed_biome_gate_geometric_rotations_scattered_shapes_cold_origin(
) {
    let cells: Vec<(i32, i32)> = (-2..=2)
        .flat_map(|dz| {
            (-2..=2).map(move |dx| (dx, dz))
        })
        .collect();
    assert_eq!(cells.len(), 25);
    let shapes: Vec<Vec<(i32, i32)>> = vec![
        cells
            .iter()
            .copied()
            .filter(|&(dx, dz)| (dx + dz) % 2 == 0)
            .collect(),
        cells
            .iter()
            .copied()
            .filter(|&(dx, dz)| (dx - dz).abs() <= 1)
            .collect(),
        vec![
            (0, 0), (-2, -2), (2, -2), (-2, 2),
            (2, 2), (-2, 0), (2, 0), (0, -2),
            (0, 2), (-1, 0), (1, 0), (0, -1),
            (0, 1),
        ],
        vec![
            (0, 0), (-2, -2), (-1, -2), (1, -2),
            (2, -1), (-2, 0), (2, 0), (-1, 1),
            (0, 1), (2, 1), (-2, 2), (0, 2),
            (1, 2),
        ],
    ];
    // Distinct dihedral arrangements per
    // shape at [12, 13] frozen cells.
    let want_distinct: [[usize; 2]; 4] =
        [[4, 1], [4, 2], [4, 1], [8, 8]];
    let transform =
        |cell: (i32, i32),
         reflected: bool,
         rotation: usize| {
            let (x, z) = if reflected {
                (-cell.0, cell.1)
            } else {
                cell
            };
            match rotation {
                0 => (x, z),
                1 => (z, -x),
                2 => (-x, -z),
                _ => (-z, x),
            }
        };
    let want_queries: Vec<(i32, i32)> = cells
        .iter()
        .map(|&(dx, dz)| (100 + dx, -50 + dz))
        .collect();
    // `origin_biome: None` serves a cold
    // origin; `frozen` then holds only the
    // frozen neighbours.
    let run = |frozen: &[(i32, i32)],
               origin_biome: Option<i32>| {
        let mut queried: Vec<(i32, i32)> =
            Vec::new();
        let mut served_ids: Vec<i32> = Vec::new();
        let pass = blue_ice_mixed_biome_origin_gate(
            [100, 62, -50],
            |x, z| {
                queried.push((x, z));
                let cell = (x - 100, z + 50);
                if cell == (0, 0) {
                    match origin_biome {
                        Some(id) => {
                            served_ids.push(id);
                            id
                        }
                        None => crate::worldgen::
                            BIOME_COLD_OCEAN,
                    }
                } else {
                    match frozen
                        .iter()
                        .position(|&c| c == cell)
                    {
                        Some(index) => {
                            let id = if index % 2 == 0 {
                                crate::worldgen::
                                    BIOME_FROZEN_OCEAN
                            } else {
                                crate::worldgen::
                                    BIOME_DEEP_FROZEN_OCEAN
                            };
                            served_ids.push(id);
                            id
                        }
                        None => crate::worldgen::
                            BIOME_COLD_OCEAN,
                    }
                }
            },
        );
        (pass, queried, served_ids)
    };
    for (shape_index, shape) in
        shapes.iter().enumerate()
    {
        assert_eq!(shape.len(), 13, "shape {shape_index}");
        assert!(
            shape.contains(&(0, 0)),
            "shape {shape_index} origin"
        );
        let mut unique = shape.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(
            unique.len(), 13,
            "shape {shape_index} unique"
        );
        for (count_index, n) in
            [12usize, 13].iter().enumerate()
        {
            let base = &shape[..*n];
            assert!(base.contains(&(0, 0)));
            let mut arrangements:
                Vec<Vec<(i32, i32)>> = Vec::new();
            for reflected in [false, true] {
                for rotation in 0..4usize {
                    let frozen: Vec<(i32, i32)> =
                        base.iter()
                            .map(|&cell| {
                                transform(
                                    cell, reflected,
                                    rotation,
                                )
                            })
                            .collect();
                    let mut sorted = frozen.clone();
                    sorted.sort_unstable();
                    sorted.dedup();
                    assert_eq!(
                        sorted.len(), *n,
                        "shape {shape_index} {n}/25 \
                         reflected {reflected} \
                         rotation {rotation} unique"
                    );
                    arrangements.push(sorted);
                    for origin_biome in [
                        crate::worldgen::
                            BIOME_FROZEN_OCEAN,
                        crate::worldgen::
                            BIOME_DEEP_FROZEN_OCEAN,
                    ] {
                        let (pass, queried, served) =
                            run(
                                &frozen,
                                Some(origin_biome),
                            );
                        assert_eq!(
                            pass,
                            *n >= 13,
                            "shape {shape_index} \
                             {n}/25 reflected \
                             {reflected} rotation \
                             {rotation} origin \
                             {origin_biome}"
                        );
                        assert_eq!(
                            served.len(), *n,
                            "shape {shape_index} \
                             {n}/25 reflected \
                             {reflected} rotation \
                             {rotation} served"
                        );
                        assert!(
                            served.contains(
                                &crate::worldgen::
                                    BIOME_FROZEN_OCEAN
                            ) && served.contains(
                                &crate::worldgen::
                                    BIOME_DEEP_FROZEN_OCEAN
                            ),
                            "shape {shape_index} \
                             {n}/25 reflected \
                             {reflected} rotation \
                             {rotation} both ids"
                        );
                        assert_eq!(
                            queried, want_queries,
                            "shape {shape_index} \
                             {n}/25 reflected \
                             {reflected} rotation \
                             {rotation} queries"
                        );
                    }
                }
            }
            arrangements.sort();
            arrangements.dedup();
            assert_eq!(
                arrangements.len(),
                want_distinct[shape_index][count_index],
                "shape {shape_index} {n}/25 \
                 distinct dihedral arrangements"
            );
        }
        // Cold origin, 13 frozen neighbours.
        let extra = *cells
            .iter()
            .find(|cell| !shape.contains(cell))
            .expect("non-shape cell");
        let neighbours: Vec<(i32, i32)> = shape
            .iter()
            .copied()
            .filter(|&cell| cell != (0, 0))
            .chain([extra])
            .collect();
        assert_eq!(neighbours.len(), 13);
        assert!(!neighbours.contains(&(0, 0)));
        for reflected in [false, true] {
            for rotation in 0..4usize {
                let frozen: Vec<(i32, i32)> =
                    neighbours
                        .iter()
                        .map(|&cell| {
                            transform(
                                cell, reflected, rotation,
                            )
                        })
                        .collect();
                let (pass, queried, served) =
                    run(&frozen, None);
                assert!(
                    !pass,
                    "shape {shape_index} cold \
                     origin 13 neighbours \
                     reflected {reflected} \
                     rotation {rotation}"
                );
                assert_eq!(
                    served.len(), 13,
                    "shape {shape_index} cold \
                     origin reflected {reflected} \
                     rotation {rotation} served"
                );
                assert!(
                    served.contains(
                        &crate::worldgen::
                            BIOME_FROZEN_OCEAN
                    ) && served.contains(
                        &crate::worldgen::
                            BIOME_DEEP_FROZEN_OCEAN
                    ),
                    "shape {shape_index} cold \
                     origin reflected {reflected} \
                     rotation {rotation} both ids"
                );
                assert_eq!(
                    queried, want_queries,
                    "shape {shape_index} cold \
                     origin reflected {reflected} \
                     rotation {rotation} queries"
                );
            }
        }
    }
}

/// Pin (footprint extent / translation): the
/// overflow pins stop one step short of the
/// edge -- origins at `MAX - 1` / `MIN + 1`
/// fail closed -- but nothing pins the last
/// origins whose full 5x5 footprint still
/// fits, `MAX - 2` / `MIN + 2`, where the
/// gate must query all 25 columns (extreme
/// coordinates included) and pass at 13/25.
/// An off-by-one wider safety margin (radius
/// 3 overflow check, `>= MAX - 2` rejection)
/// would reject exactly those origins while
/// passing every pin above. Likewise the
/// exact-query pins use a handful of origins,
/// none straddling a chunk border on both
/// axes; a footprint clamped or masked to the
/// origin chunk would shift there. Here the
/// same arrangement (origin plus the first
/// non-origin cells, frozen/deep-frozen
/// alternating) is replayed at exact-fit
/// corners and edges and at chunk-border
/// origins on both axes and both signs:
/// 12/25 fails, 13/25 passes, queries are the
/// exact row-major footprint translated to
/// the origin, extent exactly +-2 per axis,
/// and the columns served frozen number
/// exactly the pinned count.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn mixed_biome_gate_footprint_exact_fit_and_chunk_borders(
) {
    let cells: Vec<(i32, i32)> = (-2..=2)
        .flat_map(|dz| {
            (-2..=2).map(move |dx| (dx, dz))
        })
        .collect();
    assert_eq!(cells.len(), 25);
    assert_eq!(cells[12], (0, 0));
    let origins: [(i32, i32); 16] = [
        // Exact fit: footprint reaches MAX/MIN.
        (i32::MAX - 2, i32::MAX - 2),
        (i32::MAX - 2, i32::MIN + 2),
        (i32::MIN + 2, i32::MAX - 2),
        (i32::MIN + 2, i32::MIN + 2),
        (i32::MAX - 2, 0),
        (i32::MIN + 2, 0),
        (0, i32::MAX - 2),
        (0, i32::MIN + 2),
        // Chunk borders straddled on both axes.
        (15, 15),
        (16, 16),
        (-1, -1),
        (-16, -16),
        (14, -17),
        (-17, 14),
        (31, -32),
        (-32, 31),
    ];
    for (ox, oz) in origins {
        for n in [12usize, 13] {
            let mut frozen = vec![(0, 0)];
            frozen.extend(
                cells
                    .iter()
                    .copied()
                    .filter(|&cell| cell != (0, 0))
                    .take(n - 1),
            );
            assert_eq!(frozen.len(), n);
            let mut queried: Vec<(i32, i32)> =
                Vec::new();
            let mut served_ids: Vec<i32> = Vec::new();
            let pass =
                blue_ice_mixed_biome_origin_gate(
                    [ox, 62, oz],
                    |x, z| {
                        queried.push((x, z));
                        match frozen.iter().position(
                            |&cell| {
                                cell == (x - ox, z - oz)
                            },
                        ) {
                            Some(index) => {
                                let id = if index % 2
                                    == 0
                                {
                                    crate::worldgen::
                                        BIOME_FROZEN_OCEAN
                                } else {
                                    crate::worldgen::
                                        BIOME_DEEP_FROZEN_OCEAN
                                };
                                served_ids.push(id);
                                id
                            }
                            None => {
                                crate::worldgen::
                                    BIOME_COLD_OCEAN
                            }
                        }
                    },
                );
            assert_eq!(
                pass,
                n >= 13,
                "{n}/25 at origin ({ox}, {oz})"
            );
            assert_eq!(
                served_ids.len(),
                n,
                "{n}/25 at ({ox}, {oz}) served"
            );
            assert!(
                served_ids.contains(
                    &crate::worldgen::BIOME_FROZEN_OCEAN
                ) && served_ids.contains(
                    &crate::worldgen::
                        BIOME_DEEP_FROZEN_OCEAN
                ),
                "{n}/25 at ({ox}, {oz}) both ids"
            );
            let want: Vec<(i32, i32)> = cells
                .iter()
                .map(|&(dx, dz)| (ox + dx, oz + dz))
                .collect();
            assert_eq!(
                queried, want,
                "{n}/25 at ({ox}, {oz}) queries"
            );
            assert_eq!(
                queried.iter().map(|q| q.0).min(),
                Some(ox - 2),
                "({ox}, {oz}) min x"
            );
            assert_eq!(
                queried.iter().map(|q| q.0).max(),
                Some(ox + 2),
                "({ox}, {oz}) max x"
            );
            assert_eq!(
                queried.iter().map(|q| q.1).min(),
                Some(oz - 2),
                "({ox}, {oz}) min z"
            );
            assert_eq!(
                queried.iter().map(|q| q.1).max(),
                Some(oz + 2),
                "({ox}, {oz}) max z"
            );
        }
    }
}

/// What the caller's terrain looks like to Horizon's
/// gates. Only these answers matter: water (origin gate
/// and replaceable), packed ice (seeding neighbour and
/// replaceable), ice and air (replaceable), blue ice
/// (growth adjacency; not itself replaceable), and
/// everything else (never touched).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BlueIceBlock {
    Air,
    Water,
    Ice,
    PackedIce,
    BlueIce,
    Other,
}

/// Explicit default name for a registry hash/name
/// this lane cannot resolve: the production caller
/// substitutes this name for an unknown registry
/// hash in both the snapshot and the guard claim
/// (see module header), never `"air"` — air is
/// blue-ice-replaceable, so an unregistered block
/// must not become growth terrain. The name is
/// `"stone"` and it classifies as
/// `BLUE_ICE_UNKNOWN_REGISTRY_NAME_CLASS`
/// (`Other`: protected, origin included),
/// pinned by
/// `unknown_registry_name_default_is_stone_other`
/// below, not left to the catch-all arm by
/// accident. The caller spells the same literal
/// `"stone"` at its substitution sites.
const BLUE_ICE_UNKNOWN_REGISTRY_NAME_DEFAULT:
    &str = "stone";

/// Classification of the unknown-registry default
/// above — and of every other unknown name
/// `from_bedrock_name` is handed: `Other`, the
/// conservative answer (never replaceable, never
/// the water/packed-ice gates, never blue).
const BLUE_ICE_UNKNOWN_REGISTRY_NAME_CLASS: BlueIceBlock =
    BlueIceBlock::Other;

/// Pin: the six classifications are pairwise
/// distinct values (a merged/aliased variant would
/// silently move a Horizon gate), the unknown class
/// is none of the gate/replaceable answers, and the
/// unknown-registry default name is a bare short
/// name — no namespace, state suffix, case or
/// whitespace — so the explicit default arm in
/// `from_bedrock_name`, which compares after the
/// `minecraft:` strip, can actually match it and
/// it stays the literal the caller substitutes.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn blue_ice_block_variants_and_default_name_invariants() {
    use BlueIceBlock::*;
    let all = [Air, Water, Ice, PackedIce, BlueIce, Other];
    for (i, a) in all.iter().enumerate() {
        // `Copy`: reading a classification out of the
        // snapshot must not consume the stored one.
        let copied = *a;
        assert_eq!(copied, *a);
        for b in &all[i + 1..] {
            assert_ne!(a, b, "{a:?} vs {b:?}");
        }
    }
    for gate in [Air, Water, Ice, PackedIce, BlueIce] {
        assert_ne!(
            BLUE_ICE_UNKNOWN_REGISTRY_NAME_CLASS, gate);
    }
    let default = BLUE_ICE_UNKNOWN_REGISTRY_NAME_DEFAULT;
    assert!(!default.is_empty());
    assert!(
        default.bytes().all(|b| b.is_ascii_lowercase()
            || b.is_ascii_digit()
            || b == b'_'),
        "{default}");
    for known in [
        "air", "cave_air", "void_air", "water",
        "flowing_water", "ice", "packed_ice", "blue_ice",
    ] {
        assert_ne!(default, known);
    }
}

impl BlueIceBlock {
    /// Classify a Bedrock block name (short or
    /// `minecraft:`-prefixed, with or without a
    /// `[state=value,...]` suffix — stateful spellings
    /// like `water[liquid_depth=0]` classify by their
    /// base block, pass10). `flowing_water` is water;
    /// `frosted_ice` is deliberately `Other` — vanilla's
    /// replaceable set is air/water/packed_ice/ice only,
    /// and frosted ice is none of those. The
    /// unknown-registry default name
    /// (`BLUE_ICE_UNKNOWN_REGISTRY_NAME_DEFAULT`,
    /// `"stone"`) and every other unknown name are
    /// `BLUE_ICE_UNKNOWN_REGISTRY_NAME_CLASS`
    /// (`Other`), the conservative answer. A
    /// malformed state suffix (unclosed, empty,
    /// nested, trailing junk after `]`, a repeated
    /// state name, or not comma-separated
    /// `state=value` pairs with a lowercase state
    /// name and a value that is a canonical bare
    /// i32 integer (`0`, `10`, `-1`; never `00`, `01`,
    /// `-0`, or an out-of-i32-range magnitude no
    /// registry state can carry) or a lowercase-led
    /// enum/bool spelling)
    /// is likewise unknown, never the base block's
    /// answer: only a well-formed `[...]` suffix
    /// at the very end classifies by base.
    pub(crate) fn from_bedrock_name(name: &str) -> Self {
        let base = match name.split_once('[') {
            Some((base, states)) => {
                let well_formed = states
                    .strip_suffix(']')
                    .is_some_and(|inner| {
                        // A repeated state name is
                        // ambiguous (which value won?)
                        // and no real spelling carries
                        // one: fail closed like any
                        // other malformed suffix.
                        let mut seen: HashSet<&str> =
                            HashSet::new();
                        !inner.is_empty()
                            && inner.split(',').all(|pair| {
                                let Some((key, value)) =
                                    pair.split_once('=')
                                else {
                                    return false;
                                };
                                seen.insert(key)
                                    && key
                                        .bytes()
                                        .next()
                                        .is_some_and(|b| {
                                            b.is_ascii_lowercase()
                                        })
                                    && key.bytes().all(|b| {
                                        b.is_ascii_lowercase()
                                            || b.is_ascii_digit()
                                            || b == b'_'
                                    })
                                    // Empty key segment
                                    // (`liquid_depth_`,
                                    // `liquid__depth`): no
                                    // registry state name
                                    // is spelled that way,
                                    // so it fails closed
                                    // like a malformed
                                    // suffix, not by base.
                                    && !key.ends_with('_')
                                    && !key.contains("__")
                                    // A value is a
                                    // canonical bare
                                    // integer or a
                                    // lowercase-led
                                    // enum/bool spelling;
                                    // `_`, `-`, `9tip` and
                                    // non-canonical
                                    // integers (`00`,
                                    // `01`, `-0`, `-01`)
                                    // and magnitudes
                                    // outside i32 (no
                                    // registry state
                                    // carries one)
                                    // match no real state
                                    // spelling, so they
                                    // fail closed like any
                                    // other malformed
                                    // suffix instead of
                                    // classifying by base.
                                    && {
                                        let digits =
                                            value
                                                .strip_prefix('-')
                                                .unwrap_or(value);
                                        (!digits.is_empty()
                                            && digits
                                                .bytes()
                                                .all(|b| {
                                                    b.is_ascii_digit()
                                                })
                                            && if digits == "0" {
                                                !value
                                                    .starts_with(
                                                        '-',
                                                    )
                                            } else {
                                                !digits
                                                    .starts_with(
                                                        '0',
                                                    )
                                            }
                                            // Canonical
                                            // shape alone
                                            // still admits
                                            // magnitudes no
                                            // i32 state can
                                            // carry; the
                                            // parse only
                                            // adds the range
                                            // bound (shape
                                            // is pinned
                                            // above).
                                            && value
                                                .parse::<i32>()
                                                .is_ok())
                                            || (value
                                                .bytes()
                                                .next()
                                                .is_some_and(|b| {
                                                    b.is_ascii_lowercase()
                                                })
                                                && value
                                                    .bytes()
                                                    .all(|b| {
                                                        b.is_ascii_lowercase()
                                                            || b.is_ascii_digit()
                                                            || b == b'_'
                                                            || b == b'-'
                                                    })
                                                // Empty enum
                                                // segment
                                                // (`bar-`,
                                                // `bar--baz`,
                                                // `bar__baz`,
                                                // `bar-_baz`):
                                                // no real
                                                // enum/bool
                                                // spelling;
                                                // single
                                                // separators
                                                // (`bar-baz`,
                                                // `tip_merge`)
                                                // stay valid.
                                                && !value
                                                    .ends_with(
                                                        ['_', '-'],
                                                    )
                                                && !value
                                                    .contains("__")
                                                && !value
                                                    .contains("--")
                                                && !value
                                                    .contains("-_")
                                                && !value
                                                    .contains(
                                                        "_-",
                                                    ))
                                    }
                            })
                    });
                if !well_formed {
                    return
                        BLUE_ICE_UNKNOWN_REGISTRY_NAME_CLASS;
                }
                base
            }
            None => name,
        };
        let base =
            base.strip_prefix("minecraft:").unwrap_or(base);
        // Explicit default arm, before the known-name
        // match: the substituted unknown-registry
        // name stays `Other` even if the catch-all
        // below ever changes.
        if base == BLUE_ICE_UNKNOWN_REGISTRY_NAME_DEFAULT {
            return BLUE_ICE_UNKNOWN_REGISTRY_NAME_CLASS;
        }
        match base {
            "air" | "cave_air" | "void_air" => Self::Air,
            "water" | "flowing_water" => Self::Water,
            "ice" => Self::Ice,
            "packed_ice" => Self::PackedIce,
            "blue_ice" => Self::BlueIce,
            _ => BLUE_ICE_UNKNOWN_REGISTRY_NAME_CLASS,
        }
    }
}

/// Regression: a namespace near-miss of a known
/// name fails closed to `Other`, never the known
/// answer — the `minecraft:` prefix is stripped
/// exactly once, so a doubled prefix, an empty or
/// trailing namespace segment, or padding around
/// the name is an unknown block, not replaceable
/// terrain or a water/packed-ice gate. A
/// well-formed state suffix does not rescue it:
/// the suffix parses, then the base still misses.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn namespace_near_miss_name_fails_closed() {
    use BlueIceBlock::*;
    for (name, want) in [
        ("minecraft:water", Water),
        ("minecraft:packed_ice", PackedIce),
        ("minecraft:minecraft:water", Other),
        ("minecraft:minecraft:packed_ice", Other),
        ("minecraft:", Other),
        (":water", Other),
        ("water:", Other),
        ("minecraft:water:extra", Other),
        (" minecraft:water", Other),
        ("minecraft:water ", Other),
        ("minecraft: water", Other),
        (
            "minecraft:minecraft:water[liquid_depth=0]",
            Other,
        ),
        ("minecraft:packed_ice:[foo=bar]", Other),
    ] {
        assert_eq!(
            BlueIceBlock::from_bedrock_name(name),
            want,
            "{name}"
        );
    }
}

/// Regression: a canonical-shaped integer state
/// value outside i32 range is a malformed suffix
/// and must fail closed to `Other`, never classify
/// by base — no registry state carries such a
/// magnitude, so the spelling cannot be real
/// replaceable/gate terrain. The i32 endpoints
/// themselves still classify by base.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn out_of_range_integer_state_fails_closed() {
    use BlueIceBlock::*;
    for (name, want) in [
        ("water[foo=2147483647]", Water),
        ("packed_ice[foo=-2147483648]", PackedIce),
        ("water[foo=2147483648]", Other),
        ("packed_ice[foo=-2147483649]", Other),
        ("blue_ice[foo=99999999999999999999]", Other),
    ] {
        assert_eq!(
            BlueIceBlock::from_bedrock_name(name),
            want,
            "{name}"
        );
    }
}

/// Regression: an empty segment in a state key or
/// enum value (`liquid_depth_`, `liquid__depth`,
/// `bar-`, `bar--baz`, `bar-_baz`) is a malformed
/// suffix and must fail closed to `Other`, never
/// classify by base — no registry emits such a
/// spelling, so it cannot be real gate/replaceable
/// terrain. Single separators stay valid.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn empty_segment_state_spelling_fails_closed() {
    use BlueIceBlock::*;
    for (name, want) in [
        ("water[liquid_depth=0]", Water),
        ("water[foo=bar-baz]", Water),
        ("packed_ice[foo=tip_merge]", PackedIce),
        ("water[liquid_depth_=0]", Other),
        ("water[liquid__depth=0]", Other),
        ("packed_ice[foo=bar-]", Other),
        ("packed_ice[foo=bar_]", Other),
        ("blue_ice[foo=bar--baz]", Other),
        ("blue_ice[foo=bar__baz]", Other),
        ("water[foo=bar-_baz]", Other),
        ("water[foo=bar_-baz]", Other),
    ] {
        assert_eq!(
            BlueIceBlock::from_bedrock_name(name),
            want,
            "{name}"
        );
    }
}

/// Regression: a non-canonical integer state value
/// (`00`, `01`, `-0`, `-01`) is a malformed suffix
/// and must fail closed to `Other`, never classify
/// by base — otherwise a spelling no registry emits
/// could pass the water / packed-ice gates as
/// replaceable terrain. Canonical integers still
/// classify by base.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn noncanonical_integer_state_fails_closed() {
    use BlueIceBlock::*;
    for (name, want) in [
        ("water[liquid_depth=0]", Water),
        ("water[liquid_depth=10]", Water),
        ("packed_ice[foo=-1]", PackedIce),
        ("water[liquid_depth=00]", Other),
        ("water[liquid_depth=01]", Other),
        ("packed_ice[foo=-0]", Other),
        ("blue_ice[foo=-01]", Other),
    ] {
        assert_eq!(
            BlueIceBlock::from_bedrock_name(name),
            want,
            "{name}"
        );
    }
}

/// Regression: alternate numeric spellings a
/// general parser might accept (`+1` even parses
/// as i32; `0x10`, `1_0`, `1.0`, `1e3` are
/// number-like) are not canonical bare integers
/// and must fail closed to `Other`, never classify
/// by base — no registry emits them, so they cannot
/// be real gate/replaceable terrain. The canonical
/// signed/unsigned spellings still classify by base.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn alternate_numeric_state_spelling_fails_closed() {
    use BlueIceBlock::*;
    for (name, want) in [
        ("water[foo=1]", Water),
        ("packed_ice[foo=-10]", PackedIce),
        ("water[foo=+1]", Other),
        ("packed_ice[foo=+0]", Other),
        ("blue_ice[foo=0x10]", Other),
        ("water[foo=1_0]", Other),
        ("packed_ice[foo=1.0]", Other),
        ("blue_ice[foo=1e3]", Other),
        ("water[foo=-0x1]", Other),
    ] {
        assert_eq!(
            BlueIceBlock::from_bedrock_name(name),
            want,
            "{name}"
        );
    }
}

/// Regression: the exact name forms the live caller
/// feeds `from_bedrock_name` — `short_name` output
/// for in-chunk / overlay cells (`packed_ice`,
/// `snow_layer`, unknown-hash `"stone"`) and
/// `terrain_block_name` output for outside cells
/// (`minecraft:ice` / `minecraft:water` /
/// `minecraft:air`) — must classify identically, so
/// a border replay sees the same gates as the home
/// chunk. Snow/stone stay protected `Other`.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn caller_fed_name_forms_classify_identically() {
    use BlueIceBlock::*;
    for (short, full, want) in [
        ("packed_ice", "minecraft:packed_ice", PackedIce),
        ("blue_ice", "minecraft:blue_ice", BlueIce),
        ("ice", "minecraft:ice", Ice),
        ("water", "minecraft:water", Water),
        ("air", "minecraft:air", Air),
        ("snow_layer", "minecraft:snow_layer", Other),
        ("stone", "minecraft:stone", Other),
    ] {
        assert_eq!(
            BlueIceBlock::from_bedrock_name(short), want,
            "{short}");
        assert_eq!(
            BlueIceBlock::from_bedrock_name(full), want,
            "{full}");
    }
}

/// Pin (snow-cap family): every snow spelling the
/// caller / iceberg can hand this lane — bare and
/// `minecraft:`-prefixed `snow` (the claimed cap
/// name), `snow_layer` (incl. the real Bedrock
/// stateful `height`/`covered_bit` forms),
/// `snow_block` and `powder_snow` — classifies as
/// protected `Other`, never a gate/replaceable
/// class, and claiming it through the production
/// `claim_stamped_cells` path records `Other` in
/// the guard ledger without marking it stamped
/// blue. Only `snow` / `minecraft:snow_layer` /
/// `snow_layer[height=0]` were pinned before; a
/// snow-family name added to the replaceable or
/// seeding match arms (or a stateful snow layer
/// classifying by a non-`Other` base) would have
/// let growth overwrite a cap unnoticed.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn snow_cap_family_names_classify_and_claim_as_protected_other() {
    use BlueIceBlock::*;
    let names = [
        "snow",
        "minecraft:snow",
        "snow_layer",
        "minecraft:snow_layer",
        "snow_block",
        "minecraft:snow_block",
        "powder_snow",
        "minecraft:powder_snow",
        "minecraft:snow_layer[height=0,covered_bit=0]",
        "snow_layer[height=7,covered_bit=1]",
    ];
    let mut guard = BlueIceStampGuard::new();
    for (i, name) in names.iter().enumerate() {
        let class = BlueIceBlock::from_bedrock_name(name);
        assert_eq!(class, Other, "{name}");
        for gate in [Air, Water, Ice, PackedIce, BlueIce] {
            assert_ne!(class, gate, "{name} vs {gate:?}");
        }
        let pos = [i as i32, 62, 0];
        assert_eq!(
            guard.claim_stamped_cells([(pos, *name)]), 1,
            "{name}");
        assert_eq!(guard.block_at(pos[0], pos[1], pos[2]),
                   Some(Other), "{name}");
        assert!(!guard.is_stamped_blue(pos), "{name}");
    }
}

/// Pin: a state suffix classifies by base only
/// when it is a well-formed `[...]` at the very
/// end of the name. Malformed suffixes on a known
/// base (unclosed, empty, nested, trailing junk,
/// or not `state=value` pairs) are unknown names
/// and fail closed as `Other` — they must not
/// pass the water gate, seed as packed ice, or
/// become replaceable terrain.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn malformed_state_suffix_fails_closed() {
    use BlueIceBlock::*;
    for (name, want) in [
        ("minecraft:water[liquid_depth=0]", Water),
        ("flowing_water[liquid_depth=3]", Water),
        ("minecraft:packed_ice[foo=bar]", PackedIce),
        ("blue_ice[foo=bar,baz=qux]", BlueIce),
        ("minecraft:cave_air[foo=bar]", Air),
        // Hyphenated enum values are real spellings;
        // only the key side forbids `-`.
        ("water[foo=bar-baz]", Water),
    ] {
        assert_eq!(
            BlueIceBlock::from_bedrock_name(name), want,
            "{name}");
    }
    for name in [
        "water[",
        "water[]",
        "water[liquid_depth=0",
        "water[liquid_depth=0]junk",
        "water[[liquid_depth=0]]",
        "minecraft:packed_ice[foo=bar]]",
        "blue_ice]",
        "[water]",
        "minecraft:water[liquid_depth=0] ",
        // Not `state=value` pairs: a bracketed blob
        // must not classify by base either.
        "water[ ]",
        "water[foo]",
        "water[,]",
        "water[=0]",
        "water[liquid_depth=]",
        "water[liquid_depth=0,]",
        "water[,liquid_depth=0]",
        "water[Liquid_Depth=0]",
        "water[liquid_depth =0]",
        "water[liquid_depth=0 ]",
        "minecraft:packed_ice[foo=bar,baz]",
        // Repeated state name: ambiguous, fail
        // closed even when every pair is otherwise
        // well-formed (distinct keys above pass).
        "water[liquid_depth=0,liquid_depth=1]",
        "minecraft:packed_ice[foo=bar,foo=baz]",
        "blue_ice[foo=bar,baz=qux,foo=bar]",
        // Values that are neither a bare integer
        // nor a lowercase-led enum/bool spelling
        // match no real state value.
        "water[foo=_]",
        "water[foo=-]",
        "water[foo=9tip]",
        "minecraft:packed_ice[foo=_bar]",
        "blue_ice[foo=9-9]",
        // Key side is stricter than the value side:
        // no digit/underscore lead, no hyphen, and
        // a second `=` makes the value malformed.
        "water[9foo=bar]",
        "water[_foo=bar]",
        "water[foo-bar=baz]",
        "water[foo=bar=baz]",
    ] {
        assert_eq!(
            BlueIceBlock::from_bedrock_name(name), Other,
            "{name}");
    }
}

/// Pin: the unknown-registry default is exactly
/// `"stone"`/`Other` — in every spelling the caller
/// can feed it — and every other unknown name
/// classifies identically to it. Never `Air` (or
/// any replaceable/gate answer): an unregistered
/// block must not become growth terrain, pass the
/// water gate, or seed as packed ice.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn unknown_registry_name_default_is_stone_other() {
    use BlueIceBlock::*;
    assert_eq!(
        BLUE_ICE_UNKNOWN_REGISTRY_NAME_DEFAULT, "stone");
    assert_eq!(
        BLUE_ICE_UNKNOWN_REGISTRY_NAME_CLASS, Other);
    for name in [
        BLUE_ICE_UNKNOWN_REGISTRY_NAME_DEFAULT,
        "stone",
        "minecraft:stone",
        "minecraft:stone[stone_type=stone]",
    ] {
        assert_eq!(
            BlueIceBlock::from_bedrock_name(name), Other,
            "{name}");
    }
    for name in [
        "",
        "not_a_real_block",
        "minecraft:not_a_real_block",
        "minecraft:not_a_real_block[foo=bar]",
        // Case/namespace near-misses of known names
        // are unknown, not the known answer.
        "AIR",
        "minecraft:Air",
        "other:water",
        "packed-ice",
    ] {
        let class = BlueIceBlock::from_bedrock_name(name);
        assert_eq!(class, Other, "{name}");
        assert_eq!(
            class,
            BlueIceBlock::from_bedrock_name(
                BLUE_ICE_UNKNOWN_REGISTRY_NAME_DEFAULT),
            "{name}");
        assert!(
            !matches!(class, Air | Water | Ice
                | PackedIce | BlueIce),
            "{name}: {class:?}");
    }
}

/// Pin: claiming the unknown-registry default (or
/// any unknown name) into the guard records
/// `Other` — protected, not stamped-blue — exactly
/// as claiming the literal `"stone"` the caller
/// substitutes today does.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn unknown_registry_name_claims_as_other() {
    let mut guard = BlueIceStampGuard::new();
    let claimed = guard.claim_stamped_cells([
        ([0, 62, 0],
         BLUE_ICE_UNKNOWN_REGISTRY_NAME_DEFAULT),
        ([1, 62, 0], "stone"),
        ([2, 62, 0], "minecraft:not_a_real_block"),
    ]);
    assert_eq!(claimed, 3);
    for x in 0..=2 {
        assert_eq!(
            guard.block_at(x, 62, 0),
            Some(BlueIceBlock::Other),
            "x={x}");
        assert!(!guard.is_stamped_blue([x, 62, 0]),
                "x={x}");
    }
}

/// Pin: unknown-registry defaults stay protective
/// `Other` in labelled (`[...]` state suffix) and
/// hidden-character spellings, and that class is
/// seed-inert in every seeding role: as origin it
/// rejects even a water-below + packed-neighbour
/// site, as neighbour it never seeds, and below
/// the origin it never satisfies the water gate.
/// Claiming any such spelling records protected
/// `Other`, never stamped blue. The control proves
/// the same site seeds with real water/packed, so
/// the rejections are the unknown class at work,
/// not a dead site.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn unknown_registry_labelled_hidden_seed_inert() {
    use BlueIceBlock::*;
    let names = [
        "stone[stone_type=granite]",
        "minecraft:stone[stone_type=granite]",
        "minecraft:not_a_real_block[foo=bar]",
        "\u{200b}stone",
        "stone\u{200b}",
        "\u{feff}minecraft:stone",
        "stone\u{0}",
        // A hidden character cannot smuggle a
        // gate/replaceable class past the exact
        // name match either.
        "water\u{200b}[liquid_depth=0]",
        "minecraft:packed_ice\u{200b}",
        "packed_ice[foo=bar\u{200b}]",
    ];
    let mut guard = BlueIceStampGuard::new();
    for (i, name) in names.iter().enumerate() {
        let class =
            BlueIceBlock::from_bedrock_name(name);
        assert_eq!(class, Other, "{name:?}");
        assert_eq!(
            class, BLUE_ICE_UNKNOWN_REGISTRY_NAME_CLASS,
            "{name:?}");
        for gate in [Air, Water, Ice, PackedIce, BlueIce]
        {
            assert_ne!(class, gate, "{name:?}");
        }
        let pos = [i as i32, 62, 0];
        assert_eq!(
            guard.claim_stamped_cells([(pos, *name)]), 1,
            "{name:?}");
        assert_eq!(
            guard.block_at(pos[0], pos[1], pos[2]),
            Some(Other), "{name:?}");
        assert!(!guard.is_stamped_blue(pos), "{name:?}");
    }
    // Seed roles at origin [0, 62, 0]: cell below
    // is y=61, east neighbour is x=1, rest air.
    let origin = [0, 62, 0];
    let site = |at_origin: BlueIceBlock,
                below: BlueIceBlock,
                east: BlueIceBlock| {
        move |x: i32, y: i32, z: i32| match (x, y, z) {
            (0, 62, 0) => at_origin,
            (0, 61, 0) => below,
            (1, 62, 0) => east,
            _ => Air,
        }
    };
    assert!(blue_ice_origin_seeded(
        origin, site(Water, Water, PackedIce)));
    for name in names {
        let unknown =
            BlueIceBlock::from_bedrock_name(name);
        assert!(
            !blue_ice_origin_seeded(
                origin, site(unknown, Water, PackedIce)),
            "{name:?} origin must not seed");
        assert!(
            !blue_ice_origin_seeded(
                origin, site(Water, Air, unknown)),
            "{name:?} neighbour must not seed");
        assert!(
            !blue_ice_origin_seeded(
                origin, site(Air, unknown, PackedIce)),
            "{name:?} below must not pass water gate");
    }
}

/// Pin: an unknown neighbour is `Other` in every
/// seeding direction, not just east (the labelled/
/// hidden pin above): the substituted default, a
/// stateful unknown name, and hidden-character
/// packed-ice near-misses classify as the unknown
/// class at the up/north/south/west/east neighbour
/// alike, none of them seeds on its own (nor do
/// all five at once), and an unknown neighbour
/// does not poison the site either -- a real
/// packed-ice neighbour in another direction still
/// seeds past it, whichever side of the neighbour
/// scan order the unknown sits on. The control
/// proves each direction seeds with real packed
/// ice, so the rejections are the unknown class
/// at work in that direction, not a dead one.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn unknown_neighbour_other_in_every_seeding_direction() {
    use BlueIceBlock::*;
    let neighbours: [[i32; 3]; 5] = [
        [0, 63, 0], [0, 62, -1], [0, 62, 1],
        [-1, 62, 0], [1, 62, 0],
    ];
    for name in [
        BLUE_ICE_UNKNOWN_REGISTRY_NAME_DEFAULT,
        "minecraft:not_a_real_block[foo=bar]",
        "stone[stone_type=granite]",
        "\u{200b}packed_ice",
        "minecraft:packed_ice\u{200b}",
        "packed_ice[foo=bar\u{200b}]",
    ] {
        let unknown =
            BlueIceBlock::from_bedrock_name(name);
        assert_eq!(unknown, Other, "{name:?}");
        assert_eq!(
            unknown,
            BLUE_ICE_UNKNOWN_REGISTRY_NAME_CLASS,
            "{name:?}");
        for (i, neighbour) in
            neighbours.iter().enumerate()
        {
            // The other neighbour: always a
            // different seeding direction.
            let other =
                neighbours[(i + 1) % neighbours.len()];
            assert_ne!(*neighbour, other);
            let site = |packed: Option<[i32; 3]>| {
                move |x: i32, y: i32, z: i32| {
                    let cell = [x, y, z];
                    if cell == [0, 62, 0] {
                        Water
                    } else if cell == *neighbour {
                        unknown
                    } else if Some(cell) == packed {
                        PackedIce
                    } else {
                        Air
                    }
                }
            };
            assert!(
                !blue_ice_origin_seeded(
                    [0, 62, 0], site(None)),
                "{name:?} unknown at {neighbour:?} \
                 must not seed");
            assert!(
                blue_ice_origin_seeded(
                    [0, 62, 0], site(Some(other))),
                "{name:?} unknown at {neighbour:?} \
                 must not block packed at {other:?}");
        }
        // All five neighbours unknown at once:
        // still no seed.
        assert!(
            !blue_ice_origin_seeded(
                [0, 62, 0],
                |x: i32, y: i32, z: i32| {
                    let cell = [x, y, z];
                    if cell == [0, 62, 0] {
                        Water
                    } else if neighbours.contains(&cell) {
                        unknown
                    } else {
                        Air
                    }
                }),
            "{name:?} unknown at every neighbour \
             must not seed");
    }
    // Control: real packed ice seeds from each
    // seeding direction singly.
    for neighbour in neighbours {
        assert!(
            blue_ice_origin_seeded(
                [0, 62, 0],
                |x: i32, y: i32, z: i32| {
                    let cell = [x, y, z];
                    if cell == [0, 62, 0] {
                        Water
                    } else if cell == neighbour {
                        PackedIce
                    } else {
                        Air
                    }
                }),
            "packed at {neighbour:?} must seed");
    }
}

/// Pin: every classification reads back as its own
/// synthetic-registry id (a swapped water/ice id
/// would silently move Horizon's gates), a write
/// of any state but blue ice is refused and records
/// nothing (never stamped, never read back), and a
/// blue write reads back over the caller's terrain
/// so growth adjacency sees earlier writes — with a
/// repeat write recorded again, in order, as
/// `BlueIceOutcome` documents.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn adapter_read_ids_and_non_blue_write_refusal() {
    use BlueIceBlock::*;
    let y = (crate::worldgen::MIN_Y
        + crate::worldgen::MAX_Y) / 2;
    let mut world = BlueIceWorld {
        classify: |x: i32, _: i32, _: i32| match x {
            0 => Air,
            1 => Water,
            2 => Ice,
            3 => PackedIce,
            4 => BlueIce,
            _ => Other,
        },
        sea_level: y,
        writes: Vec::new(),
        written: HashMap::new(),
    };
    for (x, id) in [
        (0, ID_AIR),
        (1, ID_WATER),
        (2, ID_ICE),
        (3, ID_PACKED_ICE),
        (4, ID_BLUE_ICE),
        (5, ID_OTHER),
    ] {
        assert_eq!(world.read_id([x, y, 0]), id, "x={x}");
    }
    for state in [ID_AIR, ID_VOID_AIR, ID_WATER,
                  ID_ICE, ID_PACKED_ICE, ID_OTHER,
                  u32::MAX] {
        assert!(!world.write([1, y, 0], state),
                "state={state}");
    }
    assert!(world.writes.is_empty());
    assert_eq!(world.read_id([1, y, 0]), ID_WATER);
    assert!(world.write([1, y, 0], ID_BLUE_ICE));
    assert!(world.write([1, y, 0], ID_BLUE_ICE));
    assert_eq!(world.writes,
               vec![[1, y, 0], [1, y, 0]]);
    assert_eq!(world.read_id([1, y, 0]), ID_BLUE_ICE);
}

/// Pin: `read_id` consults the caller's `classify`
/// exactly when it must — never outside the build
/// height (the snapshot there is ignored wholesale,
/// so a stateful/expensive classifier must not even
/// run), never for a cell Horizon already wrote
/// (the written overlay answers), and once per
/// other read with no stale caching (terrain the
/// caller changed between reads is seen). Refused
/// writes consult it never either.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn adapter_classify_consulted_only_for_unwritten_in_bounds() {
    let (lo, hi) = (crate::worldgen::MIN_Y,
                    crate::worldgen::MAX_Y);
    let calls = std::cell::Cell::new(0);
    let packed = std::cell::Cell::new(false);
    let mut world = BlueIceWorld {
        classify: |_: i32, _: i32, _: i32| {
            calls.set(calls.get() + 1);
            if packed.get() {
                BlueIceBlock::PackedIce
            } else {
                BlueIceBlock::Water
            }
        },
        sea_level: 63,
        writes: Vec::new(),
        written: HashMap::new(),
    };
    for y in [hi + 1, lo - 1, i32::MAX, i32::MIN] {
        assert_eq!(world.read_id([0, y, 0]),
                   ID_VOID_AIR, "y={y}");
    }
    assert_eq!(calls.get(), 0);
    assert_eq!(world.read_id([0, 62, 0]), ID_WATER);
    assert_eq!(calls.get(), 1);
    // No caching: flipped caller terrain is seen.
    packed.set(true);
    assert_eq!(world.read_id([0, 62, 0]),
               ID_PACKED_ICE);
    assert_eq!(calls.get(), 2);
    // Written overlay answers without classify.
    assert!(world.write([0, 62, 0], ID_BLUE_ICE));
    assert_eq!(world.read_id([0, 62, 0]),
               ID_BLUE_ICE);
    assert_eq!(calls.get(), 2);
    // Refused writes (non-blue, out of bounds)
    // consult nothing and record nothing.
    assert!(!world.write([1, 62, 0], ID_WATER));
    assert!(!world.write([1, hi + 1, 0],
                         ID_BLUE_ICE));
    assert_eq!(calls.get(), 2);
    assert_eq!(world.writes, vec![[0, 62, 0]]);
    // A neighbouring unwritten cell still classifies.
    assert_eq!(world.read_id([1, 62, 0]),
               ID_PACKED_ICE);
    assert_eq!(calls.get(), 3);
}

/// Pin: the placement-context surface Horizon could
/// query beyond `sea_level` stays coherent and
/// honest — `generation()` derives min/height from
/// the same bounds `min_y`/`max_y` declare and
/// carries the caller's sea level (a literal height
/// or a swapped sea level would silently move any
/// anchor Horizon resolves through it), `height`
/// is `Unavailable` for every heightmap kind at any
/// column (no fabricated heightmap), and the
/// section-write path records an in-bounds blue
/// write exactly like `set_block` (only its
/// refusal path was pinned before).
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn placement_context_generation_height_and_section_write() {
    use horizon_world::worldgen::feature::FeatureWorld as _;
    use horizon_world::worldgen::placement::{
        PlacementContext as _, PlacementQueryError,
    };
    let (lo, hi) = (crate::worldgen::MIN_Y,
                    crate::worldgen::MAX_Y);
    let mut world = BlueIceWorld {
        classify: |_: i32, _: i32, _: i32| {
            BlueIceBlock::Water
        },
        sea_level: 63,
        writes: Vec::new(),
        written: HashMap::new(),
    };
    let generation = world.generation();
    assert_eq!(generation.min_y, lo);
    assert_eq!(generation.height, hi - lo + 1);
    assert_eq!(generation.sea_level, 63);
    assert_eq!(world.min_y().unwrap(), generation.min_y);
    assert_eq!(
        world.max_y().unwrap(),
        generation.min_y + generation.height - 1);
    assert_eq!(world.sea_level().unwrap(),
               generation.sea_level);
    for kind in horizon_world::heightmap::HeightmapType::ALL {
        for (x, z) in [(0, 0), (-16, 15),
                       (i32::MAX, i32::MIN)] {
            assert!(matches!(
                world.height(kind, x, z),
                Err(PlacementQueryError::Unavailable)),
                "{kind:?} at ({x}, {z})");
        }
    }
    // Section write, success path: records in order
    // and reads back through both read wrappers.
    world.set_section_block(
        [3, 62, -2],
        horizon_world::registry::BlockStateId(ID_BLUE_ICE))
        .unwrap();
    assert_eq!(world.writes, vec![[3, 62, -2]]);
    assert_eq!(world.block([3, 62, -2]).unwrap().0,
               ID_BLUE_ICE);
    assert_eq!(world.block_state([3, 62, -2]).unwrap().0,
               ID_BLUE_ICE);
    assert_eq!(world.block_state([4, 62, -2]).unwrap().0,
               ID_WATER);
}

/// Pin: the adapter's only spatial bound is the
/// build height — in-bounds blue writes at the
/// x/z coordinate extremes record and read back
/// exactly like near-origin writes (a far-chunk
/// border replay must not lose its blob to a
/// chunk-range guard creeping into `write`), the
/// `flags` Horizon passes (`2` on every vendored
/// `set_block`) carry no adapter semantics, and a
/// non-blue write at an extreme is still refused
/// and records nothing.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn adapter_writes_at_coordinate_extremes_record() {
    use horizon_world::worldgen::feature::FeatureWorld as _;
    use horizon_world::worldgen::placement::PlacementContext as _;
    let (lo, hi) = (crate::worldgen::MIN_Y,
                    crate::worldgen::MAX_Y);
    let calls = std::cell::Cell::new(0);
    let mut world = BlueIceWorld {
        classify: |_: i32, _: i32, _: i32| {
            calls.set(calls.get() + 1);
            BlueIceBlock::Water
        },
        sea_level: 63,
        writes: Vec::new(),
        written: HashMap::new(),
    };
    let east = [i32::MAX, hi, i32::MIN];
    let west = [i32::MIN, lo, i32::MAX];
    // Horizon's own flags value, then an extreme
    // one: recording must not depend on either.
    assert!(world.set_block(
        east,
        horizon_world::registry::BlockStateId(ID_BLUE_ICE),
        2).unwrap());
    assert!(world.set_block(
        west,
        horizon_world::registry::BlockStateId(ID_BLUE_ICE),
        i32::MIN).unwrap());
    assert_eq!(world.writes, vec![east, west]);
    // Written extremes read back through both
    // wrappers without consulting classify.
    assert_eq!(world.block(east).unwrap().0, ID_BLUE_ICE);
    assert_eq!(world.block_state(west).unwrap().0,
               ID_BLUE_ICE);
    assert_eq!(calls.get(), 0);
    // Non-blue at an extreme: refused, unrecorded,
    // and the cell still classifies as terrain.
    assert!(!world.set_block(
        [i32::MAX - 1, hi, i32::MIN],
        horizon_world::registry::BlockStateId(ID_WATER),
        2).unwrap());
    assert_eq!(world.writes, vec![east, west]);
    assert_eq!(
        world.block([i32::MAX - 1, hi, i32::MIN])
            .unwrap().0,
        ID_WATER);
    assert_eq!(calls.get(), 1);
}

/// Result of one Horizon blue-ice attempt: Horizon's own
/// success flag plus every write it made, in write order
/// (a position can appear twice; stamping in order, last
/// write wins, matches a real world). Every cell is
/// `minecraft:blue_ice`; there is no other output block.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct BlueIceOutcome {
    placed: bool,
    cells: Vec<[i32; 3]>,
}

impl BlueIceOutcome {
    /// Final written positions, deduped and sorted — for
    /// callers that stamp a set, not a sequence.
    fn final_cells(&self) -> Vec<[i32; 3]> {
        let mut cells = self.cells.clone();
        cells.sort_unstable();
        cells.dedup();
        cells
    }
}

/// Pin: `final_cells` hands the caller an owned,
/// repeatable snapshot — mutating (or clearing) a
/// returned set must not corrupt the outcome's
/// write sequence, so a second stamp/claim pass
/// over the same outcome still sees every final
/// cell; and the `placed` flag alone never
/// fabricates or hides cells (a rejected attempt
/// that somehow recorded writes still reports
/// them, an empty success reports none).
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn final_cells_snapshot_is_owned_and_repeatable() {
    let out = BlueIceOutcome {
        placed: true,
        cells: vec![[1, 62, 0], [0, 62, 0], [1, 62, 0]],
    };
    let mut first = out.final_cells();
    assert_eq!(first, vec![[0, 62, 0], [1, 62, 0]]);
    first[0] = [99, 99, 99];
    first.clear();
    assert_eq!(out.cells,
               vec![[1, 62, 0], [0, 62, 0], [1, 62, 0]]);
    assert_eq!(out.final_cells(),
               vec![[0, 62, 0], [1, 62, 0]]);
    let rejected = BlueIceOutcome {
        placed: false,
        cells: vec![[2, 62, 0]],
    };
    assert_eq!(rejected.final_cells(), vec![[2, 62, 0]]);
    let empty_success = BlueIceOutcome {
        placed: true,
        cells: Vec::new(),
    };
    assert!(empty_success.final_cells().is_empty());
    // Duplicate collapse is exact-cell only and
    // idempotent: rewrites of one cell (even every
    // write) yield that cell once, cells differing
    // in any single axis are never merged, and
    // re-snapshotting a snapshot changes nothing —
    // a dedup keyed on x (or x/z) alone, or a
    // snapshot that re-expands, fails here.
    let rewrites = BlueIceOutcome {
        placed: true,
        cells: vec![
            [4, 62, -1], [4, 62, 0], [4, 62, -1],
            [4, 63, -1], [5, 62, -1], [4, 62, -1],
        ],
    };
    let snapshot = rewrites.final_cells();
    assert_eq!(snapshot, vec![
        [4, 62, -1], [4, 62, 0], [4, 63, -1],
        [5, 62, -1],
    ]);
    let resnapshot = BlueIceOutcome {
        placed: true,
        cells: snapshot.clone(),
    };
    assert_eq!(resnapshot.final_cells(), snapshot);
    let only_rewrites = BlueIceOutcome {
        placed: true,
        cells: vec![[-7, 62, 8]; 5],
    };
    assert_eq!(only_rewrites.final_cells(),
               vec![[-7, 62, 8]]);
}

// Synthetic-registry state ids, in construction order
// below. The registry exists only so Horizon's bindings
// resolve its predicate sets (water / packed_ice /
// blue_ice / ice) and default blue-ice state; no Bedrock
// name ever resolves through it. Same pattern as the
// chorus registry in dimensions.rs and the feature
// registry in features.rs.
const ID_AIR: u32 = 0;
// 1 = cave_air (bindings require all three airs;
// all three are in Horizon's replaceable set).
// Void air is also what a real world reads outside
// its build height, so `read_id` answers it there.
const ID_VOID_AIR: u32 = 2;
const ID_WATER: u32 = 3;
const ID_ICE: u32 = 4;
const ID_PACKED_ICE: u32 = 5;
const ID_BLUE_ICE: u32 = 6;
const ID_OTHER: u32 = 7; // stone proxy, never touched.

/// Decode (and cache per generation thread) Horizon's
/// blue-ice feature. No configured fields exist, so
/// there is exactly one feature; panics only on a bug in
/// the registry literal below, never on caller input.
fn horizon_blue_ice_feature(
) -> horizon_world::worldgen::blue_ice::BlueIceFeature {
    thread_local! {
        static FEATURE: std::cell::RefCell<Option<
            horizon_world::worldgen::blue_ice::BlueIceFeature>>
            = const { std::cell::RefCell::new(None) };
    }
    FEATURE.with(|cache| {
        if let Some(feature) = cache.borrow().as_ref() {
            return feature.clone();
        }
        use horizon_core::nbt::Tag;
        let names = [
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
            "minecraft:water",
            "minecraft:ice",
            "minecraft:packed_ice",
            "minecraft:blue_ice",
            "minecraft:stone",
        ];
        let registry = horizon_world::registry::BlockRegistry::
            from_nbt(&Tag::compound([
                ("DataVersion",
                 Tag::Int(horizon_world::DATA_VERSION)),
                ("states", Tag::List(
                    names.iter().map(|n| {
                        // Bindings build a fluid table over
                        // every state; a liquid state
                        // without `level` is rejected
                        // ("invalid liquid block level",
                        // vendored fluid.rs `from_block`).
                        // Source water is level 0.
                        if *n == "minecraft:water" {
                            Tag::compound([
                                ("id",
                                 Tag::String((*n).into())),
                                ("properties",
                                 Tag::compound([(
                                     "level",
                                     Tag::String("0".into()),
                                 )])),
                            ])
                        } else {
                            Tag::compound([
                                ("id",
                                 Tag::String((*n).into())),
                            ])
                        }
                    }).collect())),
                ("defaults", Tag::compound(
                    names.iter().enumerate().map(|(i, n)| {
                        (*n, Tag::Int(i as i32))
                    }).collect::<Vec<_>>())),
            ])).expect("blue ice registry is valid");
        let bindings = horizon_world::worldgen::block_feature::
            FeatureBlockBindings::new(
                &registry, std::collections::BTreeSet::new())
            .expect("blue ice bindings are valid");
        let feature = horizon_world::worldgen::blue_ice::
            BlueIceFeature::new(&bindings)
            .expect("blue ice feature binds");
        *cache.borrow_mut() = Some(feature.clone());
        feature
    })
}

/// `FeatureWorld` + `PlacementContext` over the caller's
/// classification: reads classify terrain (Horizon's own
/// writes read back first, so growth adjacency sees
/// earlier attempts exactly as in a real world), writes
/// are recorded in order. Blue ice queries only
/// `sea_level()` from the placement context; the other
/// required methods answer the Bedrock overworld bounds,
/// and `height` is honestly unavailable rather than a
/// guessed heightmap.
struct BlueIceWorld<F> {
    classify: F,
    sea_level: i32,
    writes: Vec<[i32; 3]>,
    written: HashMap<[i32; 3], u32>,
}

impl<F: FnMut(i32, i32, i32) -> BlueIceBlock> BlueIceWorld<F> {
    fn read_id(&mut self, position: [i32; 3]) -> u32 {
        // Outside the overworld build height this
        // adapter declares (`min_y` / `max_y` below) a
        // real world reads void air, whatever the
        // caller's snapshot claims there: a phantom
        // packed-ice neighbour above the ceiling must
        // not seed the attempt, phantom water below
        // the floor must not pass the water gate, and
        // no write (rejected in `write`) can read
        // back as blue adjacency. Production origins
        // (y = SEA_LEVEL - 1, reads within +-6) never
        // reach this; it keeps the adapter honest at
        // any origin/sea level a caller passes.
        if !(crate::worldgen::MIN_Y
            ..=crate::worldgen::MAX_Y)
            .contains(&position[1])
        {
            return ID_VOID_AIR;
        }
        if let Some(&id) = self.written.get(&position) {
            return id;
        }
        match (self.classify)(
            position[0], position[1], position[2],
        ) {
            BlueIceBlock::Air => ID_AIR,
            BlueIceBlock::Water => ID_WATER,
            BlueIceBlock::Ice => ID_ICE,
            BlueIceBlock::PackedIce => ID_PACKED_ICE,
            BlueIceBlock::BlueIce => ID_BLUE_ICE,
            BlueIceBlock::Other => ID_OTHER,
        }
    }

    fn write(&mut self, position: [i32; 3], state: u32) -> bool {
        // Horizon writes only the default blue-ice state
        // here; any other state is a vendored-code change
        // this adapter must be updated for, not stamped.
        if state != ID_BLUE_ICE {
            return false;
        }
        // A real world's setBlock outside its build
        // height is refused (false, nothing written);
        // recording the write here would let growth
        // chain off phantom blue ice no chunk can
        // stamp, inflating the in-world blob.
        if !(crate::worldgen::MIN_Y
            ..=crate::worldgen::MAX_Y)
            .contains(&position[1])
        {
            return false;
        }
        self.written.insert(position, state);
        self.writes.push(position);
        true
    }
}

impl<F: FnMut(i32, i32, i32) -> BlueIceBlock>
    horizon_world::worldgen::feature::FeatureWorld
    for BlueIceWorld<F>
{
    type Error = std::convert::Infallible;

    fn block(
        &mut self,
        position: [i32; 3],
    ) -> Result<
        horizon_world::registry::BlockStateId,
        Self::Error,
    > {
        Ok(horizon_world::registry::BlockStateId(
            self.read_id(position)))
    }

    fn set_block(
        &mut self,
        position: [i32; 3],
        state: horizon_world::registry::BlockStateId,
        _flags: i32,
    ) -> Result<bool, Self::Error> {
        Ok(self.write(position, state.0))
    }
}

impl<F: FnMut(i32, i32, i32) -> BlueIceBlock>
    horizon_world::worldgen::placement::PlacementContext
    for BlueIceWorld<F>
{
    fn generation(
        &self,
    ) -> horizon_world::worldgen::anchor::WorldGenerationContext
    {
        // Height derived from the same bounds
        // `min_y`/`max_y` declare, never a literal
        // that can drift from them.
        horizon_world::worldgen::anchor::
            WorldGenerationContext::from_inclusive_bounds(
                crate::worldgen::MIN_Y,
                crate::worldgen::MAX_Y,
                self.sea_level)
    }

    fn min_y(
        &mut self,
    ) -> Result<i32,
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        Ok(crate::worldgen::MIN_Y)
    }

    fn max_y(
        &mut self,
    ) -> Result<i32,
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        Ok(crate::worldgen::MAX_Y)
    }

    fn height(
        &mut self,
        _kind: horizon_world::heightmap::HeightmapType,
        _x: i32,
        _z: i32,
    ) -> Result<i32,
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        // Blue ice never asks; no heightmap is modelled
        // here, so say so instead of guessing one.
        Err(horizon_world::worldgen::placement::
            PlacementQueryError::Unavailable)
    }

    fn sea_level(
        &mut self,
    ) -> Result<i32,
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        Ok(self.sea_level)
    }

    fn block_state(
        &mut self,
        position: [i32; 3],
    ) -> Result<
        horizon_world::registry::BlockStateId,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        Ok(horizon_world::registry::BlockStateId(
            self.read_id(position)))
    }

    fn set_section_block(
        &mut self,
        position: [i32; 3],
        state: horizon_world::registry::BlockStateId,
    ) -> Result<(),
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        self.write(position, state.0);
        Ok(())
    }
}

/// Origin cap, as an offset below sea level: an
/// attempt places only when
/// `origin_y <= sea_level - BLUE_ICE_ORIGIN_Y_CAP_BELOW_SEA_LEVEL`
/// (production: `SEA_LEVEL - 1` = 62, exactly at the
/// cap). The cap is RELATIVE to the `sea_level`
/// argument, never an absolute 62 — pinned by
/// `origin_cap_is_relative_to_sea_level` at sea
/// levels above and below production. This mirrors
/// vendored Horizon's first gate
/// (`crates/horizon-world/src/worldgen/blue_ice.rs`:
/// `origin[1] > sea_level - 1` returns unplaced
/// before any RNG draw); `blue_ice_cells` applies
/// the same check up front so the parameter is
/// explicit at this boundary instead of buried in
/// the vendored literal. Whether BDS caps origins
/// the same way, and what origin-height
/// distribution BDS actually draws from, is
/// UNPROVEN vs BDS: the production caller always
/// draws at the cap, which stays a caller choice
/// to calibrate (see module header).
const BLUE_ICE_ORIGIN_Y_CAP_BELOW_SEA_LEVEL: i32 = 1;

/// Growth attempts per placed blob: the density
/// parameter of one attempt. The vendored Horizon
/// feature hardcodes it (`for _ in 0..200` in
/// `crates/horizon-world/src/worldgen/blue_ice.rs`)
/// and exposes no configured field, so this
/// constant cannot be passed in and changing it
/// alone changes NO production behaviour — it
/// names the parameter at this boundary, sizes the
/// writes buffer (origin + at most one write per
/// attempt), and is pinned to the vendored loop by
/// `growth_attempts_are_exactly_the_named_constant`,
/// which counts the RNG draws a placed attempt
/// consumes: if the vendored 200 ever drifts from
/// this value, that test fails instead of the
/// density silently changing. 200 is Horizon's
/// number, UNPROVEN vs BDS: neither the per-blob
/// growth density nor the caller's attempts-per-
/// chunk density (0 or 1) has been calibrated
/// against BDS (see module header).
const BLUE_ICE_GROWTH_ATTEMPTS: usize = 200;

/// Attempts drawn per origin chunk: the placed-
/// feature density parameter, single-owned here
/// instead of implicit in the caller's loop shape
/// (`blue_ice_attempts` in `src/worldgen.rs` draws
/// exactly one in-square origin per origin chunk,
/// with no count/rarity draw before it).
/// UNCALIBRATED: no source in this tree states a
/// blue-ice placed-feature count or rarity — there
/// is no placed-feature JSON in the tree, the
/// vendored Horizon feature exposes no density
/// field, and the BDS packs under
/// `tools/bds-compare/` carry no blue-ice feature
/// density — so 1 preserves current production
/// behaviour exactly and must not be retuned
/// without a BDS density diff as the source.
/// Horizon/BDS-known placement semantics, for when
/// that source lands: the count/rarity modifier
/// runs BEFORE the in-square origin draw
/// (placement chain order in `src/features.rs`),
/// rarity meaning a 1-in-`chance` chunk gate
/// (`next_int_bound(chance) == 0`), count meaning
/// that many independent in-square origins, each
/// with its own continuation stream.
const BLUE_ICE_ATTEMPTS_PER_ORIGIN_CHUNK: usize = 1;

/// Rarity gate for the density draw above: `None`
/// = no rarity rejection (current behaviour, zero
/// RNG draws). Setting `Some(chance)` is the
/// calibration change and needs the BDS source
/// named on `BLUE_ICE_ATTEMPTS_PER_ORIGIN_CHUNK`;
/// do not invent a chance value without it.
const BLUE_ICE_RARITY_CHANCE: Option<i32> = None;

/// Named caller-choice pin for density: at most
/// ONE attempt per eligible origin chunk, so
/// per-chunk density is 0-or-1 attempt (0 when
/// the rarity gate above rejects or no candidate
/// is accepted downstream, else exactly 1) --
/// never a count
/// of independent origins. This 0-or-1 shape is
/// a CALLER CHOICE, UNCALIBRATED vs BDS (see
/// `BLUE_ICE_ATTEMPTS_PER_ORIGIN_CHUNK`): no
/// source in this tree proves BDS draws 0-or-1,
/// and raising the cap is a calibration change
/// needing the BDS density diff, not a retune.
/// The `seed_mix` stream the caller draws the
/// in-square origin from is likewise UNVERIFIED:
/// a caller choice, not BDS/Horizon-proven --
/// its values, stream position and mixing are
/// unmeasured, so origin placement must not be
/// claimed vanilla/BDS-matching on its basis.
/// Pinned at compile time below so the density
/// parameter cannot silently exceed 0-or-1.
const BLUE_ICE_DENSITY_CALLER_CHOICE_MAX_ATTEMPTS_PER_ORIGIN_CHUNK:
    usize = 1;
const _: () = assert!(
    BLUE_ICE_ATTEMPTS_PER_ORIGIN_CHUNK == 1
        && BLUE_ICE_DENSITY_CALLER_CHOICE_MAX_ATTEMPTS_PER_ORIGIN_CHUNK
            == 1
        && matches!(BLUE_ICE_RARITY_CHANCE, None)
);

/// Density draw for one origin chunk: how many
/// blue-ice attempts that chunk contributes, drawn
/// from the origin chunk's own stream BEFORE any
/// in-square origin draw, matching Horizon
/// placement-modifier order. With the current
/// uncalibrated parameters this consumes zero RNG
/// and always returns
/// `BLUE_ICE_ATTEMPTS_PER_ORIGIN_CHUNK`, so its
/// production call in `blue_ice_attempts`
/// (integrator-owned caller in `src/worldgen.rs`)
/// changes no origin, stream position or output;
/// it only makes the density decision explicit
/// and single-owned here, so a future calibrated
/// count/rarity lands in this section alone. No
/// `dead_code` allowance: if that caller ever
/// drops the draw, the compiler must flag this
/// helper instead of it silently going dead
/// again. A non-positive rarity chance fails
/// closed to zero attempts rather than drawing
/// with an invalid bound.
pub(crate) fn blue_ice_attempt_density_draw<R>(
    rng: &mut R,
) -> usize
where
    R: horizon_core::random::RandomSource,
{
    if let Some(chance) = BLUE_ICE_RARITY_CHANCE {
        if chance < 1
            || rng.next_int_bound(chance).unwrap_or(1)
                != 0
        {
            return 0;
        }
    }
    BLUE_ICE_ATTEMPTS_PER_ORIGIN_CHUNK
}

/// Pin: density is 0-or-1 attempt per eligible
/// origin chunk, exactly 1 with the current
/// uncalibrated parameters, and the draw itself
/// consumes zero RNG -- so it cannot shift the
/// caller's `seed_mix` in-square origin stream
/// (which stays UNVERIFIED, a caller choice, per
/// `BLUE_ICE_DENSITY_CALLER_CHOICE_MAX_ATTEMPTS_PER_ORIGIN_CHUNK`;
/// this pin proves the 0-or-1 shape and stream
/// neutrality, not BDS density). A hidden second
/// attempt, a rarity rejection appearing, or a
/// draw creeping into the density decision fails
/// here (and at compile time above) instead of
/// silently retuning density.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn density_is_zero_or_one_attempt_per_eligible_chunk() {
    use horizon_core::random::RandomSource as _;
    assert_eq!(BLUE_ICE_ATTEMPTS_PER_ORIGIN_CHUNK, 1);
    assert_eq!(
        BLUE_ICE_DENSITY_CALLER_CHOICE_MAX_ATTEMPTS_PER_ORIGIN_CHUNK,
        1);
    assert_eq!(BLUE_ICE_RARITY_CHANCE, None);
    for seed in -128..128i64 {
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let attempts = blue_ice_attempt_density_draw(&mut rng);
        assert!(attempts <= 1, "seed {seed}: {attempts}");
        assert_eq!(attempts, 1, "seed {seed}");
        // Zero RNG consumed: stream identical to a
        // fresh same-seed RNG (seed_mix position
        // untouched by the density decision).
        let mut fresh =
            horizon_core::random::LegacyRandom::new(seed);
        assert_eq!(rng.next_long(), fresh.next_long(),
            "seed {seed}: density draw consumed RNG");
    }
}

/// Origin scan depth, as a named limit: a drawn
/// origin is only the scan anchor, not the sole
/// candidate. Candidates are every column of the
/// origin chunk at the origin cap
/// (`sea_level - BLUE_ICE_ORIGIN_Y_CAP_BELOW_SEA_LEVEL`,
/// production `SEA_LEVEL - 1`), then every column
/// one level below it (`SEA_LEVEL - 2`) — this many
/// levels in total, never above the cap and never
/// deeper. The bound is a caller-calibration limit,
/// UNPROVEN vs BDS (no placed-feature source in
/// this tree states a blue-ice origin-height
/// distribution; see the cap constant): widening
/// it would let one attempt seed from deeper
/// packed ice and change density, so it must not
/// be retuned without a BDS density diff. Pinned
/// by `origin_scan_levels_are_the_named_limit`.
const BLUE_ICE_ORIGIN_SCAN_LEVELS: i32 = 2;

/// Hard candidate bound of one origin scan:
/// `BLUE_ICE_ORIGIN_SCAN_LEVELS` levels times the
/// 256 columns of the origin chunk. The scan
/// returns at most one origin, so density stays
/// 0-or-1 attempt per origin chunk however many
/// candidates it inspects, and the growth RNG
/// stream is never touched by scanning.
const BLUE_ICE_ORIGIN_SCAN_MAX_CANDIDATES: usize =
    BLUE_ICE_ORIGIN_SCAN_LEVELS as usize * 256;

/// Column stride of the scan order. Coprime with
/// 256, so each level is a permutation of the
/// chunk's columns starting at the anchor column:
/// the anchor itself is the first candidate (the
/// pre-scan fixed origin keeps priority), and the
/// order is a pure function of (origin chunk,
/// anchor), replaying identically in every chunk.
const BLUE_ICE_ORIGIN_SCAN_STRIDE: usize = 73;

/// Candidate origins for one origin chunk's
/// blue-ice attempt, in scan order (see
/// `BLUE_ICE_ORIGIN_SCAN_LEVELS`): all 256 columns
/// at the cap level, then all 256 one level below,
/// columns in seeded-stride order from the anchor.
/// Empty when the chunk coordinates overflow
/// block coordinates or the scan levels would
/// underflow `i32` (sea level at/near
/// `i32::MIN`, where saturating subtraction
/// would duplicate the bottom level and let an
/// above-cap `i32::MIN` origin pass) — fail
/// closed, never wrap or saturate into a
/// phantom chunk/level. Test-only collected form:
/// production (`blue_ice_scan_origin`) consumes
/// `blue_ice_candidate_origin_iter` lazily, so this
/// must not return to the production path (it
/// materialised all 512 candidates per origin chunk
/// even when the anchor itself won).
#[cfg(all(test, feature = "g1-tests"))]
fn blue_ice_candidate_origins(
    ocx: i32,
    ocz: i32,
    anchor: [i32; 3],
    sea_level: i32,
) -> Vec<[i32; 3]> {
    blue_ice_candidate_origin_iter(
        ocx, ocz, anchor, sea_level)
        .collect()
}

/// Lazy form of `blue_ice_candidate_origins`:
/// the one scan-order owner, so the production
/// scan (`blue_ice_scan_origin`) inspects
/// candidates one at a time and stops at the
/// first accepted origin without materialising
/// all `BLUE_ICE_ORIGIN_SCAN_MAX_CANDIDATES`
/// (512) candidates per origin chunk. Same
/// order and same fail-closed emptiness as the
/// collected form: chunk/level overflow is
/// resolved once, up front, and yields zero
/// candidates, never a partial scan.
fn blue_ice_candidate_origin_iter(
    ocx: i32,
    ocz: i32,
    anchor: [i32; 3],
    sea_level: i32,
) -> impl Iterator<Item = [i32; 3]> {
    let bounds = (|| {
        let base_x = ocx
            .checked_mul(16)
            .filter(|x| x.checked_add(15).is_some())?;
        let base_z = ocz
            .checked_mul(16)
            .filter(|z| z.checked_add(15).is_some())?;
        let cap_y = sea_level
            .checked_sub(
                BLUE_ICE_ORIGIN_Y_CAP_BELOW_SEA_LEVEL)
            .filter(|cap| {
                cap.checked_sub(
                    BLUE_ICE_ORIGIN_SCAN_LEVELS - 1)
                    .is_some()
            })?;
        let start = (anchor[0].rem_euclid(16) * 16
            + anchor[2].rem_euclid(16)) as usize;
        Some((base_x, base_z, cap_y, start))
    })();
    (0..BLUE_ICE_ORIGIN_SCAN_MAX_CANDIDATES)
        .filter_map(move |n| {
            let (base_x, base_z, cap_y, start) =
                bounds?;
            let level = (n / 256) as i32;
            let i = n % 256;
            let idx = (start
                + i * BLUE_ICE_ORIGIN_SCAN_STRIDE)
                % 256;
            // Checked, not saturating/plain adds:
            // the bounds filters above already
            // prove every candidate exact (base
            // + 15 and cap - (levels - 1) both
            // representable), so a `None` here is
            // unreachable; it still yields no
            // candidate rather than duplicating
            // the bottom level or wrapping a
            // column into a phantom chunk.
            Some([
                base_x.checked_add((idx / 16) as i32)?,
                cap_y.checked_sub(level)?,
                base_z.checked_add((idx % 16) as i32)?,
            ])
        })
}

/// Horizon's blue-ice seeding gates for one scan
/// candidate, plus the snow-cap guard. Horizon
/// seeds when water sits at the origin or directly
/// below it and packed ice neighbours it up /
/// north / south / west / east (down is skipped,
/// never a seed). Snow-cap guard, checked first:
/// an `Other` origin cell — a snow cap / snow
/// layer, stone, any protected block — rejects the
/// candidate even when water below and a packed
/// neighbour would seed it, because the stamp
/// guard withholds Horizon's origin write over a
/// snow cap as `protected`: accepting it would
/// spend the chunk's one attempt growing around a
/// cap it can never stamp, instead of scanning on
/// to a stampable origin. This guard lives at
/// candidate selection only; `blue_ice_cells`
/// itself still grows around a protected origin
/// when a caller hands it one directly. Checked
/// offsets: any unreadable neighbour rejects
/// the whole candidate (never skipped), so an
/// extreme candidate fails closed instead of
/// wrapping to phantom neighbours or passing
/// on its remaining readable neighbours.
/// `classify` must be the canonical classify
/// (origin chunk's decoration overlay over
/// terrain) so the verdict replays identically in
/// every chunk.
pub(crate) fn blue_ice_origin_seeded<F>(
    origin: [i32; 3],
    mut classify: F,
) -> bool
where
    F: FnMut(i32, i32, i32) -> BlueIceBlock,
{
    // Snow-cap guard first: a protected origin is
    // never a scan winner, whatever seeds it.
    let at_origin =
        classify(origin[0], origin[1], origin[2]);
    if at_origin == BlueIceBlock::Other {
        return false;
    }
    // Overflow fail-closed, whole candidate
    // (doc above): any unreadable neighbour
    // cell -- below, up or horizontal --
    // rejects it, like the mixed gate's
    // footprint. Skipping only the overflow
    // direction would let an extreme origin
    // pass on its remaining neighbours, so
    // every neighbour coordinate is resolved
    // up front and a single `None` returns
    // before any seeding gate is consulted.
    let Some(below_y) = origin[1].checked_sub(1)
    else {
        return false;
    };
    let mut neighbours = [[0; 3]; 5];
    for (slot, d) in neighbours.iter_mut().zip(
        [[0, 1, 0], [0, 0, -1], [0, 0, 1],
         [-1, 0, 0], [1, 0, 0]],
    ) {
        let (Some(x), Some(y), Some(z)) = (
            origin[0].checked_add(d[0]),
            origin[1].checked_add(d[1]),
            origin[2].checked_add(d[2]),
        ) else {
            return false;
        };
        *slot = [x, y, z];
    }
    let water_below =
        classify(origin[0], below_y, origin[2])
            == BlueIceBlock::Water;
    if at_origin != BlueIceBlock::Water && !water_below
    {
        return false;
    }
    neighbours.iter().any(|&[x, y, z]| {
        classify(x, y, z) == BlueIceBlock::PackedIce
    })
}

/// First scan candidate `accept` approves
/// (production: mixed-biome gate AND
/// `blue_ice_origin_seeded` under the canonical
/// classify), or `None` — zero attempts for this
/// origin chunk. At most one origin is ever
/// returned, bounded by
/// `BLUE_ICE_ORIGIN_SCAN_MAX_CANDIDATES`
/// inspections. Lazy: candidates are generated one
/// at a time from `blue_ice_candidate_origin_iter`
/// and generation stops at the winner — no
/// 512-candidate `Vec` is materialised per origin
/// chunk (the collected form is test-only).
pub(crate) fn blue_ice_scan_origin<F>(
    ocx: i32,
    ocz: i32,
    anchor: [i32; 3],
    sea_level: i32,
    mut accept: F,
) -> Option<[i32; 3]>
where
    F: FnMut([i32; 3]) -> bool,
{
    blue_ice_candidate_origin_iter(
        ocx, ocz, anchor, sea_level)
        .find(|&candidate| accept(candidate))
}

/// Regression: the production scan must stay lazy
/// and short-circuiting — `accept` is consulted
/// exactly once when the anchor wins, exactly
/// `k + 1` times when candidate `k` wins, never
/// for candidates past the winner, and zero times
/// when chunk/level overflow fails the scan
/// closed. (Routing through the collected
/// `blue_ice_candidate_origins` also passed the
/// call counts but paid a 512-entry allocation per
/// origin chunk; that form is test-only now, so
/// re-routing production through it is a compile
/// error outside tests, not just a slowdown.)
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn origin_scan_lazy_short_circuits_accept() {
    let sea = crate::features::SEA_LEVEL;
    let anchor = [5, sea - 1, 9];
    let calls = std::cell::Cell::new(0usize);
    let winner = blue_ice_scan_origin(
        0, 0, anchor, sea, |candidate| {
            calls.set(calls.get() + 1);
            candidate == anchor
        });
    assert_eq!(winner, Some(anchor));
    assert_eq!(calls.get(), 1);
    // Winner at a known scan position: accept sees
    // candidates 0..=k and nothing past k.
    let all = blue_ice_candidate_origins(
        0, 0, anchor, sea);
    for k in [1usize, 17, 255, 256, 511] {
        let calls = std::cell::Cell::new(0usize);
        let winner = blue_ice_scan_origin(
            0, 0, anchor, sea, |candidate| {
                calls.set(calls.get() + 1);
                candidate == all[k]
            });
        assert_eq!(winner, Some(all[k]), "k={k}");
        assert_eq!(calls.get(), k + 1, "k={k}");
    }
    // No winner: every candidate inspected once.
    let calls = std::cell::Cell::new(0usize);
    assert_eq!(
        blue_ice_scan_origin(0, 0, anchor, sea, |_| {
            calls.set(calls.get() + 1);
            false
        }),
        None);
    assert_eq!(
        calls.get(),
        BLUE_ICE_ORIGIN_SCAN_MAX_CANDIDATES);
    // Overflow chunk / sea level: fail closed with
    // zero accept consultations.
    for (ocx, ocz, level) in [
        (i32::MAX, 0, sea),
        (0, i32::MIN, sea),
        (0, 0, i32::MIN),
    ] {
        let calls = std::cell::Cell::new(0usize);
        assert_eq!(
            blue_ice_scan_origin(
                ocx, ocz, anchor, level, |_| {
                    calls.set(calls.get() + 1);
                    true
                }),
            None,
            "ocx={ocx} ocz={ocz} sea={level}");
        assert_eq!(calls.get(), 0,
            "ocx={ocx} ocz={ocz} sea={level}");
    }
}

/// Pin: the origin scan is bounded by its named
/// limits — exactly `BLUE_ICE_ORIGIN_SCAN_LEVELS`
/// levels (cap, then one below; production
/// `SEA_LEVEL - 1` then `SEA_LEVEL - 2`, never the
/// single fixed `SEA_LEVEL - 1` origin and never
/// deeper), at most
/// `BLUE_ICE_ORIGIN_SCAN_MAX_CANDIDATES`
/// candidates, anchor first, each level a
/// permutation of the origin chunk's 256 columns.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn origin_scan_levels_are_the_named_limit() {
    assert_eq!(BLUE_ICE_ORIGIN_SCAN_LEVELS, 2);
    assert_eq!(
        BLUE_ICE_ORIGIN_SCAN_MAX_CANDIDATES, 512);
    assert_eq!(
        BLUE_ICE_ORIGIN_SCAN_MAX_CANDIDATES,
        BLUE_ICE_ORIGIN_SCAN_LEVELS as usize * 256);
    let sea = crate::features::SEA_LEVEL;
    let anchor = [5, sea - 1, 9];
    let candidates =
        blue_ice_candidate_origins(0, 0, anchor, sea);
    assert_eq!(
        candidates.len(),
        BLUE_ICE_ORIGIN_SCAN_MAX_CANDIDATES);
    // Anchor (the old fixed origin) keeps priority.
    assert_eq!(candidates[0], anchor);
    for (level, chunk) in
        candidates.chunks(256).enumerate()
    {
        let y = sea - 1 - level as i32;
        assert!(
            chunk.iter().all(|c| c[1] == y),
            "level {level} y {y}");
        let mut columns: Vec<(i32, i32)> = chunk
            .iter()
            .map(|c| (c[0], c[2]))
            .collect();
        columns.sort_unstable();
        columns.dedup();
        assert_eq!(columns.len(), 256, "level {level}");
        assert!(columns.iter().all(|&(x, z)| {
            (0..16).contains(&x) && (0..16).contains(&z)
        }));
    }
    // Relative to sea level, like the cap: a sea
    // level above production scans its own cap
    // level and one below, not absolute 62/61.
    let high = blue_ice_candidate_origins(
        2, -1, [37, 69, -7], 70);
    assert_eq!(high[0], [37, 69, -7]);
    assert!(high[..256].iter().all(|c| c[1] == 69));
    assert!(high[256..].iter().all(|c| c[1] == 68));
    // Overflow chunk coordinates fail closed.
    assert!(blue_ice_candidate_origins(
        i32::MAX, 0, anchor, sea)
        .is_empty());
}

/// Pin: the snow-cap guard rejects a candidate
/// whose origin cell is `Other` (snow cap / snow
/// layer) even when water below and a packed-ice
/// neighbour satisfy Horizon's seeding gates, so
/// the scan moves on instead of spending the one
/// attempt on a protected origin. Controls: the
/// same site with a water or air origin seeds, a
/// down-only packed neighbour never seeds, and
/// the scan skips a snow-capped anchor for the
/// next seeded candidate.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn origin_scan_snow_cap_guard_skips_protected_origin() {
    use BlueIceBlock::*;
    let origin = [4, 62, 4];
    // Water below, packed east: seeded but for the
    // origin cell itself.
    let site = |at_origin: BlueIceBlock| {
        move |x: i32, y: i32, z: i32| {
            if [x, y, z] == origin {
                at_origin
            } else if [x, y, z] == [5, 62, 4] {
                PackedIce
            } else if y < 62 {
                Water
            } else {
                Air
            }
        }
    };
    assert!(!blue_ice_origin_seeded(origin, site(Other)));
    assert!(blue_ice_origin_seeded(origin, site(Water)));
    assert!(blue_ice_origin_seeded(origin, site(Air)));
    // Name-level parity (the composition the
    // production caller actually feeds: overlay /
    // terrain names through `from_bedrock_name`
    // into this guard): every snow-family spelling
    // at the origin rejects on the identical seeded
    // site, while the caller's water/air spellings
    // seed -- the abstract `Other` row above must
    // not drift from the real cap names.
    for name in [
        "snow",
        "minecraft:snow",
        "snow_layer",
        "minecraft:snow_layer",
        "snow_block",
        "minecraft:snow_block",
        "powder_snow",
        "minecraft:powder_snow",
        "minecraft:snow_layer[height=0,covered_bit=0]",
        "snow_layer[height=7,covered_bit=1]",
    ] {
        assert!(
            !blue_ice_origin_seeded(
                origin,
                site(BlueIceBlock::from_bedrock_name(
                    name))),
            "{name} origin must not seed");
    }
    for name in [
        "water",
        "minecraft:water",
        "air",
        "minecraft:air",
    ] {
        assert!(
            blue_ice_origin_seeded(
                origin,
                site(BlueIceBlock::from_bedrock_name(
                    name))),
            "{name} origin control must seed");
    }
    // Down-only packed ice is never a seed.
    assert!(!blue_ice_origin_seeded(
        origin,
        |x: i32, y: i32, z: i32| {
            if [x, y, z] == [4, 61, 4] {
                PackedIce
            } else if y <= 62 {
                Water
            } else {
                Air
            }
        }));
    // Scan level: snow-capped anchor is skipped,
    // the next seeded candidate wins; with every
    // candidate snow-capped the scan yields zero
    // attempts, never a protected origin.
    let sea = crate::features::SEA_LEVEL;
    let anchor = [4, sea - 1, 4];
    let winner = blue_ice_scan_origin(
        0, 0, anchor, sea,
        |candidate| {
            blue_ice_origin_seeded(candidate, |x, y, z| {
                if [x, y, z] == anchor {
                    Other // snow cap on the anchor
                } else if x == candidate[0] + 1
                    && y == candidate[1]
                    && z == candidate[2]
                {
                    PackedIce
                } else if y < sea - 1 {
                    Water
                } else {
                    Air
                }
            })
        });
    let winner = winner.expect("seeded candidate");
    assert_ne!(winner, anchor);
    assert_eq!(winner[1], sea - 1);
    assert_eq!(
        blue_ice_scan_origin(
            0, 0, anchor, sea,
            |candidate| blue_ice_origin_seeded(
                candidate,
                |_: i32, _: i32, _: i32| Other)),
        None);
}

/// Pin: the snow-cap guard is checked FIRST and
/// is origin-only. With water below and packed
/// ice at each seeding neighbour singly (and at
/// all five at once) an `Other` origin still
/// rejects, and no below/neighbour cell is even
/// classified -- a guard moved after the seeding
/// gates would read them (and a guard dropped
/// entirely would seed, as the air-origin
/// control on the identical site proves each
/// direction live). The same single-read
/// rejection holds at every `i32` extreme
/// origin, where packed ice everywhere else
/// (readable or wrapped phantom) cannot rescue
/// it and the guard precedes the overflow
/// fail-closed path. Conversely `Other` off the
/// origin does not block: below a water origin,
/// or at every non-packed neighbour, the site
/// still seeds.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn origin_seeded_snow_cap_guard_first_origin_only() {
    use BlueIceBlock::*;
    let origin = [4, 62, 4];
    let neighbours: [[i32; 3]; 5] = [
        [4, 63, 4], [4, 62, 3], [4, 62, 5],
        [3, 62, 4], [5, 62, 4],
    ];
    // `None` packs all five neighbours at once.
    for packed in neighbours
        .iter()
        .copied()
        .map(Some)
        .chain([None])
    {
        let seen = std::cell::RefCell::new(
            Vec::<[i32; 3]>::new());
        assert!(
            !blue_ice_origin_seeded(
                origin, |x, y, z| {
                    seen.borrow_mut()
                        .push([x, y, z]);
                    if [x, y, z] == origin {
                        Other // snow cap
                    } else if packed == Some([x, y, z])
                        || (packed.is_none()
                            && neighbours
                                .contains(&[x, y, z]))
                    {
                        PackedIce
                    } else if [x, y, z] == [4, 61, 4] {
                        Water
                    } else {
                        Air
                    }
                }),
            "snow-capped origin must not seed, \
             packed {packed:?}");
        assert_eq!(
            *seen.borrow(), vec![origin],
            "guard first: no below/neighbour \
             classified, packed {packed:?}");
        // Control: identical site, air origin.
        assert!(
            blue_ice_origin_seeded(
                origin, |x, y, z| {
                    if [x, y, z] == origin {
                        Air
                    } else if packed == Some([x, y, z])
                        || (packed.is_none()
                            && neighbours
                                .contains(&[x, y, z]))
                    {
                        PackedIce
                    } else if [x, y, z] == [4, 61, 4] {
                        Water
                    } else {
                        Air
                    }
                }),
            "control must seed, packed {packed:?}");
    }
    // Extreme origins: guard still reads only
    // the origin cell, packed ice elsewhere
    // (including any wrapped phantom) unread.
    for extreme in [
        [i32::MIN, 62, 4], [i32::MAX, 62, 4],
        [4, i32::MIN, 4], [4, i32::MAX, 4],
        [4, 62, i32::MIN], [4, 62, i32::MAX],
    ] {
        let seen = std::cell::RefCell::new(
            Vec::<[i32; 3]>::new());
        assert!(
            !blue_ice_origin_seeded(
                extreme, |x, y, z| {
                    seen.borrow_mut()
                        .push([x, y, z]);
                    if [x, y, z] == extreme {
                        Other // snow cap
                    } else {
                        PackedIce
                    }
                }),
            "snow-capped extreme origin must \
             not seed {extreme:?}");
        assert_eq!(
            *seen.borrow(), vec![extreme],
            "guard before overflow path \
             {extreme:?}");
    }
    // Origin-only: `Other` below a water origin
    // still seeds off the origin water itself.
    assert!(blue_ice_origin_seeded(
        origin, |x, y, z| match [x, y, z] {
            [4, 62, 4] => Water,
            [4, 61, 4] => Other,
            [5, 62, 4] => PackedIce,
            _ => Air,
        }));
    // Origin-only: `Other` at every non-packed
    // neighbour does not poison a seeded site.
    assert!(blue_ice_origin_seeded(
        origin, |x, y, z| {
            if [x, y, z] == origin {
                Air
            } else if [x, y, z] == [5, 62, 4] {
                PackedIce
            } else if [x, y, z] == [4, 61, 4] {
                Water
            } else if neighbours.contains(&[x, y, z]) {
                Other
            } else {
                Air
            }
        }));
}

/// Pin: the scan yields a SINGLE origin and
/// the cap level wins: an accepted anchor is
/// the one origin at `SEA_LEVEL - 1` with no
/// further candidate (never `SEA_LEVEL - 2`)
/// consulted, and rejecting only the anchor
/// still wins at `SEA_LEVEL - 1`. Overflow
/// fails closed through the production
/// composition (mixed gate AND seeded): an
/// anchor on the `i32::MAX` column is skipped
/// despite an all-frozen footprint, the winner
/// keeps a readable 5x5 footprint at
/// `SEA_LEVEL - 1`, an extreme seeded origin
/// never passes on its readable neighbours,
/// and sea-level/chunk overflow yields zero
/// attempts with `accept` never consulted.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn origin_scan_single_sea_minus_one_overflow_closed() {
    use BlueIceBlock::*;
    let sea = crate::features::SEA_LEVEL;
    let anchor = [4, sea - 1, 4];
    let calls = std::cell::Cell::new(0usize);
    let winner = blue_ice_scan_origin(
        0, 0, anchor, sea, |_| {
            calls.set(calls.get() + 1);
            true
        });
    assert_eq!(winner, Some(anchor));
    assert_eq!(winner.unwrap()[1], sea - 1);
    assert_eq!(calls.get(), 1, "single origin");
    calls.set(0);
    let winner = blue_ice_scan_origin(
        0, 0, anchor, sea, |candidate| {
            calls.set(calls.get() + 1);
            candidate != anchor
        })
        .expect("second candidate");
    assert_eq!(winner[1], sea - 1);
    assert_eq!(calls.get(), 2);
    // Mixed-gate overflow anchor, all frozen:
    // fails closed, scan wins inside footprint.
    let edge_anchor = [i32::MAX, sea - 1, 4];
    assert!(!blue_ice_mixed_biome_origin_gate(
        edge_anchor,
        |_, _| crate::worldgen::BIOME_FROZEN_OCEAN));
    let winner = blue_ice_scan_origin(
        134_217_727, 0, edge_anchor, sea,
        |candidate| {
            blue_ice_mixed_biome_origin_gate(
                candidate,
                |_, _| {
                    crate::worldgen::BIOME_FROZEN_OCEAN
                })
                && blue_ice_origin_seeded(
                    candidate, |x, y, z| {
                        if x == candidate[0] + 1
                            && y == candidate[1]
                            && z == candidate[2]
                        {
                            PackedIce
                        } else if y <= candidate[1] {
                            Water
                        } else {
                            Air
                        }
                    })
        })
        .expect("in-footprint candidate");
    assert_ne!(winner, edge_anchor);
    assert!(winner[0] <= i32::MAX - 2, "{winner:?}");
    assert_eq!(winner[1], sea - 1);
    // Seeded overflow: readable neighbours do
    // not rescue an extreme origin; one cell
    // inside the extreme still seeds.
    let west_packed = |x: i32, y: i32, z: i32| {
        if x == i32::MAX - 1 && y == sea - 1 && z == 4 {
            PackedIce
        } else if y <= sea - 1 {
            Water
        } else {
            Air
        }
    };
    assert!(!blue_ice_origin_seeded(
        edge_anchor, west_packed));
    assert!(blue_ice_origin_seeded(
        [i32::MAX - 1, sea - 1, 4], |x, y, z| {
            if x == i32::MAX - 2
                && y == sea - 1
                && z == 4
            {
                PackedIce
            } else if y <= sea - 1 {
                Water
            } else {
                Air
            }
        }));
    for origin in
        [[4, i32::MIN, 4], [4, i32::MAX, 4]]
    {
        assert!(!blue_ice_origin_seeded(
            origin, |x, y, z| {
                if x == origin[0] + 1
                    && y == origin[1]
                    && z == origin[2]
                {
                    PackedIce
                } else {
                    Water
                }
            }), "origin {origin:?}");
    }
    // Sea-level underflow / chunk overflow:
    // zero candidates, accept never consulted.
    for (ocx, sea_level) in [
        (0, i32::MIN),
        (0, i32::MIN + 1),
        (i32::MAX, sea),
    ] {
        assert!(blue_ice_candidate_origins(
            ocx, 0, anchor, sea_level)
            .is_empty());
        calls.set(0);
        assert_eq!(
            blue_ice_scan_origin(
                ocx, 0, anchor, sea_level, |_| {
                    calls.set(calls.get() + 1);
                    true
                }),
            None);
        assert_eq!(calls.get(), 0);
    }
    // Control: lowest exact sea level scans
    // two distinct levels, cap first.
    let low = blue_ice_candidate_origins(
        0, 0, anchor, i32::MIN + 2);
    assert_eq!(low.len(), 512);
    assert!(low[..256]
        .iter()
        .all(|c| c[1] == i32::MIN + 1));
    assert!(low[256..]
        .iter()
        .all(|c| c[1] == i32::MIN));
}

/// Pin: `blue_ice_scan_origin` is a strict
/// first-accept scan over
/// `blue_ice_candidate_origins`, exhaustively
/// over the winner position. For every
/// position 0..512 (cap level, the 255/256
/// level boundary and the last candidate
/// included), on a translated origin chunk
/// (-2, 3): accepting only that position, and
/// accepting that position and every later
/// one, both return exactly that candidate
/// and consult `accept` on exactly the
/// candidate prefix up to it, in order --
/// never a later candidate, never a repeat,
/// never out of order, so the earliest
/// accepted candidate wins over every later
/// one and the scan stops there. Rejecting
/// all consults all 512 candidates exactly
/// once in order and returns `None` (zero
/// attempts, never a fallback origin), and
/// replaying the same scan returns the same
/// winner with the same consulted prefix.
/// The anchor / second-candidate pins above
/// cannot catch a scan that consulted past
/// its winner, preferred a later candidate,
/// or stopped short of the second level.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn origin_scan_first_accept_order_exhaustive_positions() {
    let sea = crate::features::SEA_LEVEL;
    let anchor = [-29, sea - 1, 57];
    let candidates =
        blue_ice_candidate_origins(-2, 3, anchor, sea);
    assert_eq!(
        candidates.len(),
        BLUE_ICE_ORIGIN_SCAN_MAX_CANDIDATES);
    assert_eq!(candidates[0], anchor);
    for winner_at in 0..candidates.len() {
        // Only `winner_at` accepts, then every
        // position from `winner_at` on accepts:
        // the winner and consulted prefix must
        // be identical either way.
        for accept_from in [false, true] {
            let seen = std::cell::RefCell::new(
                Vec::<[i32; 3]>::new());
            let winner = blue_ice_scan_origin(
                -2, 3, anchor, sea, |candidate| {
                    let position = seen.borrow().len();
                    seen.borrow_mut().push(candidate);
                    if accept_from {
                        position >= winner_at
                    } else {
                        position == winner_at
                    }
                });
            assert_eq!(
                winner,
                Some(candidates[winner_at]),
                "winner_at {winner_at} \
                 accept_from {accept_from}");
            assert_eq!(
                *seen.borrow(),
                candidates[..=winner_at],
                "consulted prefix winner_at \
                 {winner_at} accept_from \
                 {accept_from}");
        }
    }
    // All reject: full ordered exhaustion.
    let seen = std::cell::RefCell::new(
        Vec::<[i32; 3]>::new());
    assert_eq!(
        blue_ice_scan_origin(
            -2, 3, anchor, sea, |candidate| {
                seen.borrow_mut().push(candidate);
                false
            }),
        None);
    assert_eq!(*seen.borrow(), candidates);
    // Replay: identical winner and prefix.
    for _ in 0..2 {
        let seen = std::cell::RefCell::new(
            Vec::<[i32; 3]>::new());
        let winner = blue_ice_scan_origin(
            -2, 3, anchor, sea, |candidate| {
                let position = seen.borrow().len();
                seen.borrow_mut().push(candidate);
                position == 256
            });
        assert_eq!(winner, Some(candidates[256]));
        assert_eq!(winner.unwrap()[1], sea - 2);
        assert_eq!(
            *seen.borrow(), candidates[..=256]);
    }
}

/// Pin: any unreadable neighbour rejects the
/// WHOLE seeded candidate at extreme x/y (and
/// z): with water at the origin and packed ice
/// at a readable neighbour, a skip-the-overflow
/// -direction implementation would seed every
/// extreme row, so each must fail closed
/// instead. Controls one cell inside each
/// extreme seed from a readable packed
/// neighbour, proving the rejection is the
/// unreadable neighbour, not the site.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn origin_seeded_unreadable_neighbour_rejects_whole() {
    use BlueIceBlock::*;
    // (extreme origin, its readable packed
    // neighbour, one-inside control origin,
    // control's packed neighbour)
    let rows: [([i32; 3], [i32; 3],
                [i32; 3], [i32; 3]); 6] = [
        // West unreadable, then east.
        ([i32::MIN, 62, 4], [i32::MIN + 1, 62, 4],
         [i32::MIN + 1, 62, 4],
         [i32::MIN + 2, 62, 4]),
        ([i32::MAX, 62, 4], [i32::MAX - 1, 62, 4],
         [i32::MAX - 1, 62, 4],
         [i32::MAX - 2, 62, 4]),
        // Below unreadable, then up.
        ([4, i32::MIN, 4], [5, i32::MIN, 4],
         [4, i32::MIN + 1, 4],
         [5, i32::MIN + 1, 4]),
        ([4, i32::MAX, 4], [5, i32::MAX, 4],
         [4, i32::MAX - 1, 4],
         [5, i32::MAX - 1, 4]),
        // North unreadable, then south.
        ([4, 62, i32::MIN], [5, 62, i32::MIN],
         [4, 62, i32::MIN + 1],
         [5, 62, i32::MIN + 1]),
        ([4, 62, i32::MAX], [5, 62, i32::MAX],
         [4, 62, i32::MAX - 1],
         [5, 62, i32::MAX - 1]),
    ];
    for (origin, packed, control, control_packed)
        in rows
    {
        let site = |packed: [i32; 3]| {
            move |x: i32, y: i32, z: i32| {
                if [x, y, z] == packed {
                    PackedIce
                } else {
                    Water
                }
            }
        };
        assert!(
            !blue_ice_origin_seeded(
                origin, site(packed)),
            "unreadable neighbour must reject \
             whole candidate {origin:?}");
        assert!(
            blue_ice_origin_seeded(
                control, site(control_packed)),
            "one-inside control must seed \
             {control:?}");
    }
}

/// Pin: a single unreadable (overflow)
/// neighbour rejects the seeded candidate
/// BEFORE any neighbour/below cell is even
/// classified, for every unreadable direction
/// (west/east/below/up/north/south) and every
/// non-`Other` origin class. Packed ice sits
/// at a readable neighbour AND at the wrapped
/// phantom coordinate, water everywhere else,
/// so a skip-the-overflow implementation
/// would seed on the readable neighbour and a
/// wrapping one on the phantom; both would
/// also classify cells past the origin, which
/// the exact `seen == [origin]` assertion
/// catches even where the verdict alone could
/// coincide (air origin over an unreadable
/// below). Controls: each origin class seeds
/// at an ordinary origin with water below and
/// a packed east neighbour, so no row is
/// vacuous for its origin class.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn origin_seeded_overflow_unreadable_before_any_neighbour_read() {
    use BlueIceBlock::*;
    // (extreme origin, readable packed
    // neighbour, wrapped phantom neighbour)
    let rows: [([i32; 3], [i32; 3],
                [i32; 3]); 6] = [
        // West unreadable, then east.
        ([i32::MIN, 62, 4], [i32::MIN + 1, 62, 4],
         [i32::MAX, 62, 4]),
        ([i32::MAX, 62, 4], [i32::MAX - 1, 62, 4],
         [i32::MIN, 62, 4]),
        // Below unreadable, then up.
        ([4, i32::MIN, 4], [5, i32::MIN, 4],
         [4, i32::MAX, 4]),
        ([4, i32::MAX, 4], [5, i32::MAX, 4],
         [4, i32::MIN, 4]),
        // North unreadable, then south.
        ([4, 62, i32::MIN], [5, 62, i32::MIN],
         [4, 62, i32::MAX]),
        ([4, 62, i32::MAX], [5, 62, i32::MAX],
         [4, 62, i32::MIN]),
    ];
    for at_origin in [Water, Air, Ice, PackedIce, BlueIce] {
        // Control: this origin class seeds with
        // water below and packed ice east.
        assert!(
            blue_ice_origin_seeded(
                [4, 62, 4], |x, y, z| {
                    if [x, y, z] == [4, 62, 4] {
                        at_origin
                    } else if [x, y, z] == [5, 62, 4] {
                        PackedIce
                    } else {
                        Water
                    }
                }),
            "control must seed {at_origin:?}");
        for (origin, packed, phantom) in rows {
            let seen = std::cell::RefCell::new(
                Vec::<[i32; 3]>::new());
            assert!(
                !blue_ice_origin_seeded(
                    origin, |x, y, z| {
                        seen.borrow_mut()
                            .push([x, y, z]);
                        if [x, y, z] == origin {
                            at_origin
                        } else if [x, y, z] == packed
                            || [x, y, z] == phantom
                        {
                            PackedIce
                        } else {
                            Water
                        }
                    }),
                "unreadable neighbour must fail \
                 closed {origin:?} {at_origin:?}");
            assert_eq!(
                *seen.borrow(), vec![origin],
                "no neighbour/below/phantom cell \
                 classified {origin:?} \
                 {at_origin:?}");
        }
    }
}

/// Pin (i32 extremes): candidate origins fail
/// closed on BOTH chunk axes past the exact
/// representable edge (not just `i32::MAX` x),
/// the exact edge chunks scan their full
/// 16x16 columns flush against `i32::MIN` /
/// `i32::MAX`, sea level `i32::MAX` scans
/// `MAX - 1` / `MAX - 2`, extreme anchors only
/// pick the start column, and corner seeded
/// origins reject before any neighbour cell
/// (readable or wrapped) is even classified.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn origin_scan_i32_extremes_exact_edges_closed() {
    use BlueIceBlock::*;
    let sea = crate::features::SEA_LEVEL;
    let anchor = [4, sea - 1, 4];
    // One past the edge on either axis/sign,
    // and the raw extremes: zero candidates.
    for bad in [
        i32::MAX, i32::MIN,
        134_217_728, -134_217_729,
    ] {
        assert!(blue_ice_candidate_origins(
            bad, 0, anchor, sea).is_empty(),
            "ocx {bad}");
        assert!(blue_ice_candidate_origins(
            0, bad, anchor, sea).is_empty(),
            "ocz {bad}");
    }
    // Scan composition: ocz overflow also
    // yields zero attempts, accept unconsulted.
    let calls = std::cell::Cell::new(0usize);
    assert_eq!(
        blue_ice_scan_origin(
            0, i32::MIN, anchor, sea, |_| {
                calls.set(calls.get() + 1);
                true
            }),
        None);
    assert_eq!(calls.get(), 0);
    // Exact edge chunks: full scan, columns
    // flush against the i32 extremes.
    let edge = blue_ice_candidate_origins(
        134_217_727, -134_217_728,
        [i32::MAX, 0, i32::MIN], sea);
    assert_eq!(edge.len(), 512);
    assert_eq!(edge[0], [i32::MAX, sea - 1, i32::MIN]);
    assert!(edge.iter().all(|c| {
        (i32::MAX - 15..=i32::MAX).contains(&c[0])
            && (i32::MIN..=i32::MIN + 15)
                .contains(&c[2])
    }));
    let edge = blue_ice_candidate_origins(
        -134_217_728, 134_217_727,
        [i32::MIN, 0, i32::MAX], sea);
    assert_eq!(edge.len(), 512);
    assert_eq!(edge[0], [i32::MIN, sea - 1, i32::MAX]);
    assert!(edge.iter().all(|c| {
        (i32::MIN..=i32::MIN + 15).contains(&c[0])
            && (i32::MAX - 15..=i32::MAX)
                .contains(&c[2])
    }));
    // Sea-level top extreme: cap MAX-1, then
    // MAX-2, never wrapped/saturated.
    let top = blue_ice_candidate_origins(
        0, 0, anchor, i32::MAX);
    assert_eq!(top.len(), 512);
    assert_eq!(top[0], [4, i32::MAX - 1, 4]);
    assert!(top[..256].iter()
        .all(|c| c[1] == i32::MAX - 1));
    assert!(top[256..].iter()
        .all(|c| c[1] == i32::MAX - 2));
    // Extreme anchors only choose the start
    // column (rem_euclid), never panic/wrap.
    assert_eq!(
        blue_ice_candidate_origins(
            0, 0, [i32::MIN; 3], sea)[0],
        [0, sea - 1, 0]);
    assert_eq!(
        blue_ice_candidate_origins(
            0, 0, [i32::MAX; 3], sea)[0],
        [15, sea - 1, 15]);
    // Corner seeded origins: water origin and
    // packed ice at a readable neighbour still
    // reject, and no neighbour (readable or
    // wrapped-phantom) is classified at all.
    let corners: [([i32; 3], [i32; 3]); 4] = [
        ([i32::MAX; 3],
         [i32::MAX - 1, i32::MAX, i32::MAX]),
        ([i32::MIN; 3],
         [i32::MIN + 1, i32::MIN, i32::MIN]),
        ([i32::MAX, i32::MIN, i32::MIN],
         [i32::MAX - 1, i32::MIN, i32::MIN]),
        ([i32::MIN, i32::MAX, i32::MAX],
         [i32::MIN + 1, i32::MAX, i32::MAX]),
    ];
    for (origin, packed) in corners {
        let seen = std::cell::RefCell::new(
            Vec::<[i32; 3]>::new());
        assert!(!blue_ice_origin_seeded(
            origin, |x, y, z| {
                seen.borrow_mut().push([x, y, z]);
                if [x, y, z] == packed {
                    PackedIce
                } else {
                    Water
                }
            }), "corner {origin:?}");
        assert_eq!(*seen.borrow(), vec![origin],
            "only origin classified {origin:?}");
    }
    // Controls one cell inside the corners
    // seed from a readable packed neighbour.
    for (origin, packed) in [
        ([i32::MAX - 1; 3],
         [i32::MAX, i32::MAX - 1, i32::MAX - 1]),
        ([i32::MIN + 1; 3],
         [i32::MIN, i32::MIN + 1, i32::MIN + 1]),
    ] {
        assert!(blue_ice_origin_seeded(
            origin, |x, y, z| {
                if [x, y, z] == packed {
                    PackedIce
                } else {
                    Water
                }
            }), "inside control {origin:?}");
    }
}

/// Pin (i32 extremes, exact edges): the
/// extreme-origin pin above checks only
/// containment for two diagonal edge chunks,
/// so a scan that duplicated a column and
/// dropped the flush-against-the-extreme
/// column (or shrank a same-sign corner
/// chunk) would pass it. Here all four
/// corner chunks and the one-inside chunks
/// on both signs scan, per level, exactly
/// the full 16x16 column set flush against
/// `i32::MIN` / `i32::MAX` (one-inside:
/// exactly one column short of the extreme,
/// never overlapping the edge chunk), anchor
/// column first at the cap and again first
/// one level below. Mixed-sign extreme
/// anchors pick only their `rem_euclid`
/// start column, anchor y at either extreme
/// is ignored, and sea levels one inside
/// both extremes scan their exact two levels
/// (no saturation plateau at the top, no
/// duplicated floor level at the bottom).
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn origin_scan_exact_edge_chunk_column_sets() {
    let sea = crate::features::SEA_LEVEL;
    // (ocx, ocz, base_x, base_z, anchor)
    for (ocx, ocz, base_x, base_z, anchor) in [
        (134_217_727, 134_217_727,
         i32::MAX - 15, i32::MAX - 15,
         [i32::MAX, 0, i32::MAX]),
        (134_217_727, -134_217_728,
         i32::MAX - 15, i32::MIN,
         [i32::MAX, 0, i32::MIN]),
        (-134_217_728, 134_217_727,
         i32::MIN, i32::MAX - 15,
         [i32::MIN, 0, i32::MAX]),
        (-134_217_728, -134_217_728,
         i32::MIN, i32::MIN,
         [i32::MIN, 0, i32::MIN]),
        // One chunk inside each extreme.
        (134_217_726, -134_217_727,
         i32::MAX - 31, i32::MIN + 16,
         [i32::MAX - 16, 0, i32::MIN + 16]),
        (-134_217_727, 134_217_726,
         i32::MIN + 16, i32::MAX - 31,
         [i32::MIN + 16, 0, i32::MAX - 16]),
    ] {
        let candidates = blue_ice_candidate_origins(
            ocx, ocz, anchor, sea);
        assert_eq!(candidates.len(), 512,
            "chunk ({ocx}, {ocz})");
        assert_eq!(candidates[0],
            [anchor[0], sea - 1, anchor[2]],
            "chunk ({ocx}, {ocz}) cap first");
        assert_eq!(candidates[256],
            [anchor[0], sea - 2, anchor[2]],
            "chunk ({ocx}, {ocz}) below first");
        let want: Vec<(i32, i32)> = (0..16)
            .flat_map(|dx| {
                (0..16).map(move |dz| {
                    (base_x + dx, base_z + dz)
                })
            })
            .collect();
        for (level, chunk) in
            candidates.chunks(256).enumerate()
        {
            assert!(chunk.iter().all(|c| {
                c[1] == sea - 1 - level as i32
            }), "chunk ({ocx}, {ocz}) level {level}");
            let mut columns: Vec<(i32, i32)> =
                chunk.iter()
                    .map(|c| (c[0], c[2]))
                    .collect();
            columns.sort_unstable();
            assert_eq!(columns, want,
                "chunk ({ocx}, {ocz}) level {level} \
                 exact column set");
        }
    }
    // Mixed-sign extreme anchors: only the
    // rem_euclid start column, y ignored.
    for (anchor, first) in [
        ([i32::MIN, i32::MAX, i32::MAX],
         [0, sea - 1, 15]),
        ([i32::MAX, i32::MIN, i32::MIN],
         [15, sea - 1, 0]),
    ] {
        let candidates = blue_ice_candidate_origins(
            0, 0, anchor, sea);
        assert_eq!(candidates.len(), 512);
        assert_eq!(candidates[0], first,
            "anchor {anchor:?}");
        assert_eq!(candidates[256],
            [first[0], sea - 2, first[2]],
            "anchor {anchor:?}");
    }
    // Sea level one inside both extremes:
    // exact cap/below levels, distinct.
    for (sea_level, cap) in [
        (i32::MAX - 1, i32::MAX - 2),
        (i32::MIN + 3, i32::MIN + 2),
    ] {
        let candidates = blue_ice_candidate_origins(
            0, 0, [4, 0, 4], sea_level);
        assert_eq!(candidates.len(), 512,
            "sea {sea_level}");
        assert_eq!(candidates[0], [4, cap, 4],
            "sea {sea_level}");
        assert!(candidates[..256].iter()
            .all(|c| c[1] == cap),
            "sea {sea_level} cap level");
        assert!(candidates[256..].iter()
            .all(|c| c[1] == cap - 1),
            "sea {sea_level} below level");
    }
}

/// Pin (exact edge sets, ordered): the
/// exact-set pin above covers the four corner
/// chunks and two diagonal one-inside chunks
/// as sorted sets plus the first candidate, so
/// a transposed x/z scan, a changed stride, or
/// a dropped/duplicated edge column on a
/// non-corner edge chunk (one axis flush
/// against an extreme, the other ordinary or
/// one-inside) would pass it. Here every
/// pairing of the six axis classes (flush-low,
/// one-inside-low, -1, 0, one-inside-high,
/// flush-high) on x and z -- 36 chunks -- scans
/// exactly the ordered stride sequence from
/// the anchor column (start index 240, literal
/// stride 73, cap level then one below), and
/// per level each of the four chunk-edge
/// column sets (west/east/north/south, 16
/// columns each, flush against `i32::MIN` /
/// `i32::MAX` on the extreme classes) is
/// exactly the full edge, nothing dropped,
/// duplicated or wrapped. One chunk past
/// either extreme, paired with every axis
/// class on the other axis, scans nothing.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn origin_scan_exact_edge_sets_ordered_stride() {
    assert_eq!(BLUE_ICE_ORIGIN_SCAN_STRIDE, 73);
    let sea = crate::features::SEA_LEVEL;
    // (chunk coord, base block coord) per axis.
    let axis: [(i32, i32); 6] = [
        (-134_217_728, i32::MIN),
        (-134_217_727, i32::MIN + 16),
        (-1, -16),
        (0, 0),
        (134_217_726, i32::MAX - 31),
        (134_217_727, i32::MAX - 15),
    ];
    let mut cases = 0usize;
    for (ocx, base_x) in axis {
        for (ocz, base_z) in axis {
            cases += 1;
            // Anchor column (15, 0) of the chunk;
            // anchor y at the extreme is ignored.
            let anchor = [base_x + 15, i32::MAX, base_z];
            let candidates = blue_ice_candidate_origins(
                ocx, ocz, anchor, sea);
            // Exact ordered sequence: start index
            // 15 * 16 + 0 = 240, literal stride 73
            // (not the constant, so retuning the
            // constant or transposing x/z in the
            // index decode flips this), cap level
            // in full, then one level below.
            let want: Vec<[i32; 3]> = (0..2i32)
                .flat_map(|level| {
                    (0..256usize).map(move |i| {
                        let idx = (240 + i * 73) % 256;
                        [
                            base_x + (idx / 16) as i32,
                            sea - 1 - level,
                            base_z + (idx % 16) as i32,
                        ]
                    })
                })
                .collect();
            assert_eq!(
                candidates, want,
                "chunk ({ocx}, {ocz}) exact ordered scan"
            );
            // Exact edge sets per level.
            for (level, chunk) in
                candidates.chunks(256).enumerate()
            {
                let edges: [Vec<(i32, i32)>; 4] = [
                    // West: x == base_x.
                    (0..16)
                        .map(|dz| (base_x, base_z + dz))
                        .collect(),
                    // East: x == base_x + 15.
                    (0..16)
                        .map(|dz| {
                            (base_x + 15, base_z + dz)
                        })
                        .collect(),
                    // North: z == base_z.
                    (0..16)
                        .map(|dx| (base_x + dx, base_z))
                        .collect(),
                    // South: z == base_z + 15.
                    (0..16)
                        .map(|dx| {
                            (base_x + dx, base_z + 15)
                        })
                        .collect(),
                ];
                for (edge, want_edge) in
                    edges.iter().enumerate()
                {
                    let mut got: Vec<(i32, i32)> =
                        chunk
                            .iter()
                            .map(|c| (c[0], c[2]))
                            .filter(|&(x, z)| match edge {
                                0 => x == base_x,
                                1 => x == base_x + 15,
                                2 => z == base_z,
                                _ => z == base_z + 15,
                            })
                            .collect();
                    got.sort_unstable();
                    assert_eq!(
                        &got, want_edge,
                        "chunk ({ocx}, {ocz}) level \
                         {level} edge {edge} exact set"
                    );
                }
            }
        }
    }
    assert_eq!(cases, 36);
    // One past either extreme on one axis,
    // every axis class on the other: empty,
    // never a partial/wrapped scan.
    for bad in [134_217_728, -134_217_729] {
        for (good, _) in axis {
            assert!(
                blue_ice_candidate_origins(
                    bad, good, [4, sea - 1, 4], sea)
                    .is_empty(),
                "chunk ({bad}, {good}) must be empty"
            );
            assert!(
                blue_ice_candidate_origins(
                    good, bad, [4, sea - 1, 4], sea)
                    .is_empty(),
                "chunk ({good}, {bad}) must be empty"
            );
        }
    }
}

/// Pin (ordered stride edge sets, perimeter
/// anchors): the ordered-stride pin above uses
/// one anchor column (15, 0) and compares each
/// edge as a sorted set, so a start-column
/// decode that transposed or clamped a
/// non-corner perimeter anchor, or a scan that
/// visited the right edge columns in the wrong
/// in-scan order, would pass it. Here every one
/// of the 60 perimeter anchor columns, on an
/// ordinary chunk, a mixed-sign chunk, and a
/// chunk flush against both i32 extremes, scans
/// exactly the literal stride-73 sequence from
/// that anchor (cap level, then one below), and
/// each edge's columns appear in exactly the
/// scan positions the stride inverse predicts
/// (73 * 249 == 1 mod 256), in that order --
/// position 0 on an edge iff the anchor itself
/// lies on that edge.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn origin_scan_ordered_stride_edge_sets_perimeter_anchors() {
    assert_eq!(BLUE_ICE_ORIGIN_SCAN_STRIDE, 73);
    assert_eq!((73usize * 249) % 256, 1);
    let sea = crate::features::SEA_LEVEL;
    // All 60 perimeter (dx, dz) anchor columns.
    let mut anchors: Vec<(i32, i32)> = Vec::new();
    for d in 0..16 {
        anchors.push((0, d));
        anchors.push((15, d));
        if (1..15).contains(&d) {
            anchors.push((d, 0));
            anchors.push((d, 15));
        }
    }
    assert_eq!(anchors.len(), 60);
    let mut cases = 0usize;
    // (ocx, ocz, base_x, base_z)
    for (ocx, ocz, base_x, base_z) in [
        (0, 0, 0, 0),
        (-1, 1, -16, 16),
        (134_217_727, -134_217_728,
         i32::MAX - 15, i32::MIN),
    ] {
        for (dx, dz) in &anchors {
            let (dx, dz) = (*dx, *dz);
            cases += 1;
            let anchor = [base_x + dx, i32::MIN,
                          base_z + dz];
            let start = (dx * 16 + dz) as usize;
            let candidates =
                blue_ice_candidate_origins(
                    ocx, ocz, anchor, sea);
            let want: Vec<[i32; 3]> = (0..2i32)
                .flat_map(|level| {
                    (0..256usize).map(move |i| {
                        let idx =
                            (start + i * 73) % 256;
                        [
                            base_x + (idx / 16) as i32,
                            sea - 1 - level,
                            base_z + (idx % 16) as i32,
                        ]
                    })
                })
                .collect();
            assert_eq!(
                candidates, want,
                "chunk ({ocx}, {ocz}) anchor \
                 ({dx}, {dz}) exact ordered scan");
            for (level, chunk) in
                candidates.chunks(256).enumerate()
            {
                let edges: [Vec<(i32, i32)>; 4] = [
                    (0..16)
                        .map(|d| (base_x, base_z + d))
                        .collect(),
                    (0..16)
                        .map(|d| {
                            (base_x + 15, base_z + d)
                        })
                        .collect(),
                    (0..16)
                        .map(|d| (base_x + d, base_z))
                        .collect(),
                    (0..16)
                        .map(|d| {
                            (base_x + d, base_z + 15)
                        })
                        .collect(),
                ];
                for (edge, edge_set) in
                    edges.iter().enumerate()
                {
                    // In-scan order, not sorted.
                    let got: Vec<(i32, i32)> = chunk
                        .iter()
                        .map(|c| (c[0], c[2]))
                        .filter(|&(x, z)| match edge {
                            0 => x == base_x,
                            1 => x == base_x + 15,
                            2 => z == base_z,
                            _ => z == base_z + 15,
                        })
                        .collect();
                    // Exact positions via the
                    // stride inverse 249.
                    let mut positioned:
                        Vec<(usize, (i32, i32))> =
                        edge_set
                            .iter()
                            .map(|&(x, z)| {
                                let idx = ((x - base_x)
                                    * 16
                                    + (z - base_z))
                                    as usize;
                                let pos = (((idx + 256
                                    - start)
                                    % 256)
                                    * 249)
                                    % 256;
                                (pos, (x, z))
                            })
                            .collect();
                    positioned.sort_unstable();
                    assert_eq!(positioned.len(), 16);
                    let want_ordered:
                        Vec<(i32, i32)> = positioned
                            .iter()
                            .map(|&(_, col)| col)
                            .collect();
                    assert_eq!(
                        got, want_ordered,
                        "chunk ({ocx}, {ocz}) anchor \
                         ({dx}, {dz}) level {level} \
                         edge {edge} in-scan order");
                    // Position 0 iff anchor on edge.
                    let anchor_on_edge = match edge {
                        0 => dx == 0,
                        1 => dx == 15,
                        2 => dz == 0,
                        _ => dz == 15,
                    };
                    assert_eq!(
                        positioned[0].0 == 0,
                        anchor_on_edge,
                        "chunk ({ocx}, {ocz}) anchor \
                         ({dx}, {dz}) level {level} \
                         edge {edge} first position");
                    if anchor_on_edge {
                        assert_eq!(
                            positioned[0].1,
                            (base_x + dx, base_z + dz));
                    }
                }
            }
        }
    }
    assert_eq!(cases, 180);
}

/// Pin (checked-sub floor composition): the
/// candidate scan's two `checked_sub` steps and
/// the seeded gate's unreadable-below rejection
/// compose at the `i32` floor. Sea level
/// `i32::MIN` fails the cap subtraction and
/// `i32::MIN + 1` has an exact `i32::MIN` cap
/// whose second scan level underflows: both
/// yield zero candidates (never a saturated or
/// duplicated bottom level), even combined
/// with chunk-coordinate overflow, and the scan
/// never consults `accept`. At the lowest exact
/// sea level (`i32::MIN + 2`) the floor level
/// (`i32::MIN`) is generated but can never
/// seed: every floor candidate rejects whole,
/// before any neighbour cell is classified,
/// despite a water origin and packed ice east,
/// because the cell below it is unreadable --
/// so a snow-capped cap level over a would-be
/// seeded floor level scans to zero attempts.
/// Controls: the cap candidate itself seeds
/// (its below cell, `i32::MIN`, is readable),
/// and an `Other` origin -- the one origin
/// class the unreadable-neighbour pin above
/// excludes -- still reads the origin first
/// and rejects at every unreadable-neighbour
/// extreme with no neighbour or wrapped
/// phantom cell classified.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn origin_candidate_checked_sub_floor_never_seeds() {
    use BlueIceBlock::*;
    let anchor = [4, i32::MIN + 1, 4];
    for sea_level in [i32::MIN, i32::MIN + 1] {
        for (ocx, ocz) in [
            (0, 0),
            (i32::MAX, i32::MIN),
            (-134_217_729, 134_217_728),
        ] {
            assert!(
                blue_ice_candidate_origins(
                    ocx, ocz, anchor, sea_level)
                    .is_empty(),
                "chunk ({ocx}, {ocz}) \
                 sea {sea_level}");
            let calls = std::cell::Cell::new(0usize);
            assert_eq!(
                blue_ice_scan_origin(
                    ocx, ocz, anchor, sea_level,
                    |_| {
                        calls.set(calls.get() + 1);
                        true
                    }),
                None,
                "chunk ({ocx}, {ocz}) \
                 sea {sea_level}");
            assert_eq!(calls.get(), 0);
        }
    }
    let low = blue_ice_candidate_origins(
        0, 0, anchor, i32::MIN + 2);
    assert_eq!(low.len(), 512);
    assert_eq!(low[0], anchor);
    assert!(low[..256]
        .iter()
        .all(|c| c[1] == i32::MIN + 1));
    assert!(low[256..]
        .iter()
        .all(|c| c[1] == i32::MIN));
    for &candidate in &low[256..] {
        let seen = std::cell::RefCell::new(
            Vec::<[i32; 3]>::new());
        assert!(
            !blue_ice_origin_seeded(
                candidate, |x, y, z| {
                    seen.borrow_mut()
                        .push([x, y, z]);
                    if [x, y, z]
                        == [candidate[0] + 1,
                            candidate[1],
                            candidate[2]]
                    {
                        PackedIce
                    } else {
                        Water
                    }
                }),
            "floor candidate {candidate:?}");
        assert_eq!(
            *seen.borrow(), vec![candidate],
            "only origin classified \
             {candidate:?}");
    }
    assert!(blue_ice_origin_seeded(
        low[0], |x, y, z| {
            if [x, y, z] == [5, i32::MIN + 1, 4] {
                PackedIce
            } else {
                Water
            }
        }));
    let calls = std::cell::Cell::new(0usize);
    assert_eq!(
        blue_ice_scan_origin(
            0, 0, anchor, i32::MIN + 2,
            |candidate| {
                calls.set(calls.get() + 1);
                blue_ice_origin_seeded(
                    candidate, |x, y, z| {
                        if y == i32::MIN + 1 {
                            Other
                        } else if [x, y, z]
                            == [candidate[0] + 1,
                                candidate[1],
                                candidate[2]]
                        {
                            PackedIce
                        } else {
                            Water
                        }
                    })
            }),
        None);
    assert_eq!(calls.get(), 512);
    for origin in [
        [i32::MAX, 62, 4],
        [i32::MIN, 62, 4],
        [4, i32::MIN, 4],
        [4, i32::MAX, 4],
        [4, 62, i32::MIN],
        [4, 62, i32::MAX],
    ] {
        let seen = std::cell::RefCell::new(
            Vec::<[i32; 3]>::new());
        assert!(
            !blue_ice_origin_seeded(
                origin, |x, y, z| {
                    seen.borrow_mut()
                        .push([x, y, z]);
                    if [x, y, z] == origin {
                        Other
                    } else {
                        PackedIce
                    }
                }),
            "protected extreme {origin:?}");
        assert_eq!(
            *seen.borrow(), vec![origin],
            "only origin classified {origin:?}");
    }
}

/// Pin (scan x overflow composition): at all
/// four corner chunks flush against the `i32`
/// extremes, the production accept composition
/// (mixed-biome gate AND seeded) never winners
/// a candidate whose 5x5 footprint overflows,
/// even with an all-frozen footprint, water at
/// and below every candidate and packed ice
/// east of each: overflow-footprint candidates
/// the scan consults are each rejected by the
/// gate alone, the winner is the first accepted
/// candidate, sits at the cap level with a
/// fully readable footprint on both axes, and
/// at most the bounded candidate count is
/// consulted. Chunk-coordinate overflow on
/// either axis/sign likewise yields zero
/// attempts with `accept` never consulted
/// (scan level, not just candidate level).
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn origin_scan_corner_chunks_overflow_footprint_never_wins() {
    use BlueIceBlock::*;
    let sea = crate::features::SEA_LEVEL;
    // (ocx, ocz, extreme corner anchor)
    for (ocx, ocz, anchor) in [
        (134_217_727, 134_217_727,
         [i32::MAX, sea - 1, i32::MAX]),
        (134_217_727, -134_217_728,
         [i32::MAX, sea - 1, i32::MIN]),
        (-134_217_728, 134_217_727,
         [i32::MIN, sea - 1, i32::MAX]),
        (-134_217_728, -134_217_728,
         [i32::MIN, sea - 1, i32::MIN]),
    ] {
        let consulted =
            std::cell::RefCell::new(Vec::new());
        let winner = blue_ice_scan_origin(
            ocx, ocz, anchor, sea, |candidate| {
                consulted.borrow_mut().push(candidate);
                blue_ice_mixed_biome_origin_gate(
                    candidate,
                    |_, _| {
                        crate::worldgen::BIOME_FROZEN_OCEAN
                    })
                    && blue_ice_origin_seeded(
                        candidate, |x, y, z| {
                            if x.checked_sub(1)
                                == Some(candidate[0])
                                && y == candidate[1]
                                && z == candidate[2]
                            {
                                PackedIce
                            } else if y <= candidate[1] {
                                Water
                            } else {
                                Air
                            }
                        })
            })
            .expect("readable-footprint winner");
        let consulted = consulted.borrow();
        assert_eq!(consulted.last(), Some(&winner));
        assert!(consulted.len()
            <= BLUE_ICE_ORIGIN_SCAN_MAX_CANDIDATES);
        assert_eq!(winner[1], sea - 1);
        assert!(
            (i32::MIN + 2..=i32::MAX - 2)
                .contains(&winner[0])
                && (i32::MIN + 2..=i32::MAX - 2)
                    .contains(&winner[2]),
            "winner footprint must be readable              {winner:?}");
        for &candidate in consulted.iter() {
            let overflow_footprint =
                candidate[0] < i32::MIN + 2
                    || candidate[0] > i32::MAX - 2
                    || candidate[2] < i32::MIN + 2
                    || candidate[2] > i32::MAX - 2;
            if overflow_footprint {
                assert_ne!(candidate, winner);
                assert!(
                    !blue_ice_mixed_biome_origin_gate(
                        candidate,
                        |_, _| {
                            crate::worldgen::BIOME_FROZEN_OCEAN
                        }),
                    "overflow candidate must fail                      closed {candidate:?}");
            }
        }
    }
    // Scan-level chunk overflow: every bad
    // axis/sign, zero attempts, accept untouched.
    for bad in [
        i32::MAX, i32::MIN,
        134_217_728, -134_217_729,
    ] {
        for (ocx, ocz) in [(bad, 0), (0, bad)] {
            let calls = std::cell::Cell::new(0usize);
            assert_eq!(
                blue_ice_scan_origin(
                    ocx, ocz, [4, sea - 1, 4], sea,
                    |_| {
                        calls.set(calls.get() + 1);
                        true
                    }),
                None,
                "chunk ({ocx}, {ocz})");
            assert_eq!(calls.get(), 0,
                "chunk ({ocx}, {ocz})");
        }
    }
}

/// Pin (scan x overflow, edge chunks): the
/// corner-chunk pin above has both axes flush
/// against an `i32` extreme; here exactly one
/// axis is extreme and the other is an ordinary
/// chunk, on all four edges. The production
/// accept composition (mixed-biome gate AND
/// seeded) consults exactly a prefix of the
/// candidate scan, starting at the extreme
/// anchor, and winners the first candidate
/// whose 5x5 footprint is fully readable, at
/// the cap level. Packed ice sits one cell
/// inward of every candidate. An overflow
/// -footprint candidate one step short of the
/// extreme (e.g. `i32::MAX - 1`) is seeded-true
/// -- every neighbour readable, packed inward
/// -- so the mixed gate's overflow fail-closed
/// rule is its sole rejector; a candidate flush
/// against the extreme (`i32::MAX`) is rejected
/// by both, because `blue_ice_origin_seeded`
/// also fails closed on its unreadable outward
/// neighbour (pinned by
/// `origin_seeded_overflow_unreadable_before_any_neighbour_read`).
/// A gate that shrank its footprint to the
/// readable columns would winner the anchor
/// itself instead.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn origin_scan_edge_chunks_overflow_footprint_never_wins() {
    use BlueIceBlock::*;
    let sea = crate::features::SEA_LEVEL;
    // (ocx, ocz, extreme anchor, inward packed
    // offset)
    for (ocx, ocz, anchor, inward) in [
        (134_217_727, 0,
         [i32::MAX, sea - 1, 4], [-1, 0, 0]),
        (-134_217_728, 0,
         [i32::MIN, sea - 1, 4], [1, 0, 0]),
        (0, 134_217_727,
         [4, sea - 1, i32::MAX], [0, 0, -1]),
        (0, -134_217_728,
         [4, sea - 1, i32::MIN], [0, 0, 1]),
    ] {
        let gate = |candidate: [i32; 3]| {
            blue_ice_mixed_biome_origin_gate(
                candidate,
                |_, _| {
                    crate::worldgen::BIOME_FROZEN_OCEAN
                })
        };
        let seeded = |candidate: [i32; 3]| {
            blue_ice_origin_seeded(
                candidate, |x, y, z| {
                    if [x, y, z]
                        == [candidate[0] + inward[0],
                            candidate[1] + inward[1],
                            candidate[2] + inward[2]]
                    {
                        PackedIce
                    } else if y <= candidate[1] {
                        Water
                    } else {
                        Air
                    }
                })
        };
        let consulted =
            std::cell::RefCell::new(Vec::new());
        let winner = blue_ice_scan_origin(
            ocx, ocz, anchor, sea, |candidate| {
                consulted
                    .borrow_mut()
                    .push(candidate);
                gate(candidate) && seeded(candidate)
            })
        .expect("readable-footprint winner");
        let candidates = blue_ice_candidate_origins(
            ocx, ocz, anchor, sea);
        assert_eq!(
            candidates.len(),
            BLUE_ICE_ORIGIN_SCAN_MAX_CANDIDATES,
            "chunk ({ocx}, {ocz})");
        let consulted = consulted.borrow();
        assert_eq!(
            consulted.as_slice(),
            &candidates[..consulted.len()],
            "chunk ({ocx}, {ocz}) consulted prefix");
        assert_eq!(consulted.first(), Some(&anchor),
            "chunk ({ocx}, {ocz}) anchor first");
        assert_eq!(consulted.last(), Some(&winner),
            "chunk ({ocx}, {ocz}) winner last");
        assert!(consulted.len() > 1,
            "chunk ({ocx}, {ocz}) overflow first");
        let readable = |c: &[i32; 3]| {
            (i32::MIN + 2..=i32::MAX - 2)
                .contains(&c[0])
                && (i32::MIN + 2..=i32::MAX - 2)
                    .contains(&c[2])
        };
        assert_eq!(
            Some(&winner),
            candidates
                .iter()
                .find(|&c| readable(&c)),
            "chunk ({ocx}, {ocz}) first readable");
        assert_eq!(winner[1], sea - 1,
            "chunk ({ocx}, {ocz}) cap level");
        assert!(gate(winner) && seeded(winner),
            "chunk ({ocx}, {ocz}) winner accepted");
        for &candidate
            in &consulted[..consulted.len() - 1]
        {
            assert!(!readable(&candidate),
                "overflow footprint {candidate:?}");
            // Flush against the extreme: seeded
            // fails closed on the unreadable
            // outward neighbour too. One step
            // short: seeded-true, gate is the
            // sole rejector.
            let flush = candidate[0] == i32::MAX
                || candidate[0] == i32::MIN
                || candidate[2] == i32::MAX
                || candidate[2] == i32::MIN;
            assert_eq!(seeded(candidate), !flush,
                "seeded verdict {candidate:?}");
            assert!(!gate(candidate),
                "gate fails closed {candidate:?}");
        }
    }
}

/// Vanilla blue-ice blob for one placement attempt,
/// computed by Horizon's `BlueIceFeature::place` on the
/// caller's stream (either `horizon_core`'s
/// `LegacyRandom` or the Bedrock wrapper in
/// `crate::features`, both `RandomSource`). `origin` is
/// the seed cell; Horizon itself applies the sea-level,
/// water and packed-neighbour gates, and a rejected
/// attempt consumes no RNG. A placed attempt consumes
/// exactly `BLUE_ICE_GROWTH_ATTEMPTS` growth
/// attempts' draws: `dy` in -5..=4 sets the
/// radius (1 at dy -5/-4, 2 at dy -3/-2, 3 at
/// dy -1..=4 -- Horizon's `3 + dy/2`, truncating
/// toward zero, applies only below dy 2), so
/// Horizon's `radius < 1` skip is unreachable
/// and every attempt draws `dx`/`dz` too. The
/// written caps are therefore dy-dependent:
/// dx/dz = 0 at the bottom two rows, within
/// +-1 at dy -3/-2, within +-2 above that. `classify` must answer real terrain plus
/// already-stamped overlay cells around the origin
/// (growth reach: dx/dz within +-2, dy within -5..=4,
/// plus one neighbour ring), not just an overlay.
fn blue_ice_cells<F, R>(
    origin: [i32; 3],
    sea_level: i32,
    rng: &mut R,
    classify: F,
) -> BlueIceOutcome
where
    F: FnMut(i32, i32, i32) -> BlueIceBlock,
    R: horizon_core::random::RandomSource,
{
    // Origin cap (see the constant): Horizon's
    // first gate, applied before any RNG draw so
    // the parameter is explicit here. An origin
    // above the cap is unplaced with zero writes
    // and zero draws, exactly as Horizon returns.
    // Saturating, not Horizon's wrapping,
    // subtraction: at `sea_level == i32::MIN` the
    // mathematical cap is below every origin, but
    // wrapping would flip it to `i32::MAX` and
    // disable the gate entirely, letting a seeded
    // origin place under an absurd sea level.
    // Production sea levels never reach this; the
    // adapter boundary stays honest at any input.
    if origin[1] > sea_level
        .saturating_sub(BLUE_ICE_ORIGIN_Y_CAP_BELOW_SEA_LEVEL)
    {
        return BlueIceOutcome::default();
    }
    // Horizontal reach guard: Horizon's offsets
    // wrap (`offset` uses `wrapping_add`), so an
    // origin within the read reach (growth
    // candidate +-2 plus one neighbour ring = +-3)
    // of an i32 x/z extreme would consult
    // `classify` at the opposite end of the world
    // — a phantom packed-ice neighbour there could
    // seed the attempt, and growth could stamp
    // wrapped cells. No real chunk origin is
    // anywhere near this; fail closed with zero
    // writes, zero draws and no classify reads,
    // exactly like a gate rejection.
    if [origin[0], origin[2]].iter().any(|&axis| {
        axis.checked_add(3).is_none()
            || axis.checked_sub(3).is_none()
    }) {
        return BlueIceOutcome::default();
    }
    let feature = horizon_blue_ice_feature();
    let mut world = BlueIceWorld {
        classify,
        sea_level,
        // At most the origin write plus one write
        // per growth attempt (see the constant).
        writes: Vec::with_capacity(
            BLUE_ICE_GROWTH_ATTEMPTS + 1),
        written: HashMap::new(),
    };
    // Infallible world, available sea level, and every
    // bound Horizon draws with is a positive literal
    // (5, 6, radius >= 1), so no error arm is reachable;
    // a vendored change that made one reachable would
    // surface here as placed=false with the writes made
    // so far, not as a panic mid-generation.
    let placed = feature
        .place(&mut world, rng, origin)
        .unwrap_or(false);
    // Horizon writes the origin before any growth, so
    // placed-with-no-writes can only mean the adapter
    // rejected a non-blue-ice output state (vendored
    // change): report not-placed, never a placed blob
    // with nothing to stamp (pass10).
    let placed = placed && !world.writes.is_empty();
    // Dedup the outcome, first-write order kept
    // (origin stays `cells[0]`): the adapter
    // records repeat writes in order, and today
    // Horizon cannot produce one (blue ice is
    // outside its replaceable set, and the
    // written overlay reads back blue), but the
    // outcome is the stamp/count boundary — a
    // vendored change that rewrote a cell must
    // not double-stamp it or inflate the blob
    // past one cell per distinct position. Every
    // write is the same blue-ice state, so
    // dropping repeats loses no last-write-wins
    // information.
    let mut seen =
        HashSet::with_capacity(world.writes.len());
    let mut cells = world.writes;
    cells.retain(|cell| seen.insert(*cell));
    // Written-caps boundary, same stamp/count
    // reasoning as the dedup above: Horizon's
    // radius law (see the fn doc) confines every
    // growth write to the dy-dependent box below
    // and the origin sits at its centre, so this
    // retain drops nothing today. A vendored
    // change that widened a cap row (radius 3 at
    // dy = -5, stamping off-column at the bottom
    // cap, or dy past -5..=4) must not stamp
    // outside the caps this adapter declares,
    // however growth adjacency inside the attempt
    // read. i64 diffs: a cell inside build height
    // against an origin near an i32 extreme must
    // not overflow the subtraction into the box.
    cells.retain(|cell| {
        let dx = cell[0] as i64 - origin[0] as i64;
        let dy = cell[1] as i64 - origin[1] as i64;
        let dz = cell[2] as i64 - origin[2] as i64;
        let cap = match dy {
            -5 | -4 => 0,
            -3 | -2 => 1,
            -1..=4 => 2,
            _ => return false,
        };
        dx.abs() <= cap && dz.abs() <= cap
    });
    // Same honesty as above: never placed with
    // nothing left to stamp.
    let placed = placed && !cells.is_empty();
    BlueIceOutcome { placed, cells }
}

/// Regression: the origin cap used Horizon's
/// wrapping subtraction, so at
/// `sea_level == i32::MIN` the cap flipped to
/// `i32::MAX` and the gate vanished — a seeded
/// origin placed (and drew RNG) under a sea level
/// below every possible origin. The cap is
/// saturating now: that attempt is unplaced with
/// zero draws, while the same seeded origin at a
/// production sea level still places.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn origin_cap_at_min_sea_level_rejects_without_draws() {
    use horizon_core::random::RandomSource as _;
    let seeded = |x: i32, y: i32, z: i32| {
        if (x, y, z) == (1, 62, 0) {
            BlueIceBlock::PackedIce
        } else {
            BlueIceBlock::Water
        }
    };
    let mut rng =
        horizon_core::random::LegacyRandom::new(7);
    let out = blue_ice_cells(
        [0, 62, 0], i32::MIN, &mut rng, seeded);
    assert!(!out.placed && out.cells.is_empty(),
            "{out:?}");
    let mut expect =
        horizon_core::random::LegacyRandom::new(7);
    assert_eq!(rng.next_long(), expect.next_long());
    // Positive control: identical terrain and
    // origin at sea level 63 (cap 62) places.
    let mut rng =
        horizon_core::random::LegacyRandom::new(7);
    let placed = blue_ice_cells(
        [0, 62, 0], 63, &mut rng, seeded);
    assert!(placed.placed
            && placed.cells.contains(&[0, 62, 0]),
            "{placed:?}");
}

/// The origin cap is the FIRST gate: a cap-rejected
/// attempt must not consult `classify` at all, not
/// just draw no RNG. The production classify reads
/// a terrain snapshot, so a refactor that checked
/// the water/packed gates before the cap would pay
/// snapshot reads (and could observe overlay state)
/// for an attempt Horizon rejects sight-unseen.
/// Pinned at a production sea level and at the
/// saturating `i32::MIN` edge; the at-cap control
/// proves classify really is consulted when the
/// attempt proceeds.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn origin_cap_rejection_never_consults_classify() {
    use horizon_core::random::RandomSource as _;
    for (origin_y, sea_level) in
        [(63, 63), (100, 63), (62, i32::MIN)]
    {
        let calls = std::cell::Cell::new(0);
        let mut rng =
            horizon_core::random::LegacyRandom::new(7);
        let out = blue_ice_cells(
            [0, origin_y, 0], sea_level, &mut rng,
            |_: i32, _: i32, _: i32| {
                calls.set(calls.get() + 1);
                BlueIceBlock::Water
            });
        assert!(!out.placed && out.cells.is_empty(),
                "{out:?}");
        assert_eq!(calls.get(), 0,
                   "origin {origin_y} sea {sea_level}");
        let mut expect =
            horizon_core::random::LegacyRandom::new(7);
        assert_eq!(rng.next_long(), expect.next_long());
    }
    // Control: origin exactly at the cap proceeds
    // and does consult classify.
    let calls = std::cell::Cell::new(0);
    let mut rng =
        horizon_core::random::LegacyRandom::new(7);
    let out = blue_ice_cells(
        [0, 62, 0], 63, &mut rng,
        |x: i32, y: i32, z: i32| {
            calls.set(calls.get() + 1);
            if (x, y, z) == (1, 62, 0) {
                BlueIceBlock::PackedIce
            } else {
                BlueIceBlock::Water
            }
        });
    assert!(out.placed, "{out:?}");
    assert!(calls.get() > 0);
}

/// Edge the two cap tests above do not reach: an
/// origin at `i32::MIN` itself. At
/// `sea_level == i32::MIN` the saturating cap is
/// `i32::MIN`, and at `i32::MIN + 1` the exact
/// cap is also `i32::MIN`, so this origin passes
/// the cap gate in both cases (the mathematical
/// cap at the former is one row lower still).
/// It must nevertheless fail closed at the build
/// floor: the origin and Horizon's wrapped
/// below-origin read (`i32::MAX`) are both void
/// air, so phantom water/packed ice claimed by
/// `classify` there seeds nothing — unplaced, no
/// writes, no RNG draws, `classify` never
/// consulted.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn origin_at_i32_min_passes_cap_but_fails_closed() {
    use horizon_core::random::RandomSource as _;
    for sea_level in [i32::MIN, i32::MIN + 1] {
        let calls = std::cell::Cell::new(0);
        let mut rng =
            horizon_core::random::LegacyRandom::new(7);
        let out = blue_ice_cells(
            [0, i32::MIN, 0], sea_level, &mut rng,
            |x: i32, y: i32, z: i32| {
                calls.set(calls.get() + 1);
                if (x, y, z) == (1, i32::MIN, 0) {
                    BlueIceBlock::PackedIce
                } else {
                    BlueIceBlock::Water
                }
            });
        assert!(!out.placed && out.cells.is_empty(),
                "sea {sea_level}: {out:?}");
        assert_eq!(calls.get(), 0, "sea {sea_level}");
        let mut expect =
            horizon_core::random::LegacyRandom::new(7);
        assert_eq!(rng.next_long(), expect.next_long());
    }
}

/// Regression: Horizon's offsets wrap, so an
/// origin at an i32 x/z extreme read its packed-
/// neighbour gate (and growth adjacency) at the
/// opposite end of the world — phantom packed ice
/// there seeded a blob no real world contains.
/// Origins within the +-3 read reach of an extreme
/// now fail closed: unplaced, no writes, no RNG
/// draws, `classify` never consulted. Origins
/// exactly 3 inside the extreme still place.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn extreme_origin_never_seeds_from_wrapped_neighbour() {
    use horizon_core::random::RandomSource as _;
    // Packed ice only at the wrapped neighbour
    // position; water everywhere else.
    for (origin, phantom) in [
        ([i32::MAX, 62, 0], (i32::MIN, 62, 0)),
        ([i32::MAX - 2, 62, 0], (i32::MIN, 62, 0)),
        ([0, 62, i32::MIN], (0, 62, i32::MAX)),
        ([0, 62, i32::MIN + 2], (0, 62, i32::MAX)),
    ] {
        let calls = std::cell::Cell::new(0);
        let mut rng =
            horizon_core::random::LegacyRandom::new(7);
        let out = blue_ice_cells(
            origin, 63, &mut rng,
            |x: i32, y: i32, z: i32| {
                calls.set(calls.get() + 1);
                if (x, y, z) == phantom {
                    BlueIceBlock::PackedIce
                } else {
                    BlueIceBlock::Water
                }
            });
        assert!(!out.placed && out.cells.is_empty(),
                "{origin:?} {out:?}");
        assert_eq!(calls.get(), 0, "{origin:?}");
        let mut expect =
            horizon_core::random::LegacyRandom::new(7);
        assert_eq!(rng.next_long(), expect.next_long());
    }
    // Controls: exactly 3 inside each extreme the
    // full read reach stays representable, and a
    // real packed neighbour still seeds placement.
    for origin in [
        [i32::MAX - 3, 62, 0],
        [i32::MIN + 3, 62, 0],
        [0, 62, i32::MAX - 3],
        [0, 62, i32::MIN + 3],
    ] {
        let mut rng =
            horizon_core::random::LegacyRandom::new(7);
        let out = blue_ice_cells(
            origin, 63, &mut rng,
            |x: i32, y: i32, z: i32| {
                if (x, y, z)
                    == (origin[0] + 1, 62, origin[2])
                    || (x, y, z)
                        == (origin[0], 62, origin[2] + 1)
                {
                    BlueIceBlock::PackedIce
                } else {
                    BlueIceBlock::Water
                }
            });
        assert!(out.placed
                && out.cells.contains(&origin),
                "{origin:?} {out:?}");
        assert!(out.cells.iter().all(|cell| {
            (cell[0] as i64 - origin[0] as i64).abs() <= 2
                && (cell[2] as i64 - origin[2] as i64)
                    .abs()
                    <= 2
        }), "{origin:?} {out:?}");
    }
}

/// Pin (exhaustive overflow band): the sampled
/// extremes in
/// `extreme_origin_never_seeds_from_wrapped_neighbour`
/// leave the inner band (`i32::MIN + 1`,
/// `i32::MAX - 1`), the opposite axis and every
/// diagonal unpinned. Every origin with x or z
/// within 2 of either `i32` extreme — the full
/// +-3 read reach no longer representable —
/// fails closed at a production sea level (so
/// the origin cap is not what rejects it):
/// unplaced, zero writes, zero RNG draws and
/// `classify` never consulted, even though the
/// claimed terrain (water origin, packed ice
/// everywhere else) would seed placement if the
/// guard let the attempt through. Origins
/// exactly 3 inside an extreme still place,
/// pinned by the controls above.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn origin_overflow_band_fails_closed_every_axis_and_diagonal() {
    use horizon_core::random::RandomSource as _;
    let band = [
        i32::MIN,
        i32::MIN + 1,
        i32::MIN + 2,
        i32::MAX - 2,
        i32::MAX - 1,
        i32::MAX,
    ];
    let mut origins: Vec<[i32; 3]> = Vec::new();
    for &axis in &band {
        origins.push([axis, 62, 0]);
        origins.push([0, 62, axis]);
    }
    for &x in &band {
        for &z in &band {
            origins.push([x, 62, z]);
        }
    }
    // 12 single-axis + 36 diagonal; 0 is not in
    // the band, so all 48 origins are distinct.
    assert_eq!(origins.len(), 48);
    for origin in origins {
        let calls = std::cell::Cell::new(0);
        let mut rng =
            horizon_core::random::LegacyRandom::new(7);
        let out = blue_ice_cells(
            origin, 63, &mut rng,
            |x: i32, y: i32, z: i32| {
                calls.set(calls.get() + 1);
                if (x, y, z)
                    == (origin[0], origin[1], origin[2])
                {
                    BlueIceBlock::Water
                } else {
                    BlueIceBlock::PackedIce
                }
            });
        assert!(!out.placed && out.cells.is_empty(),
                "{origin:?} {out:?}");
        assert_eq!(calls.get(), 0, "{origin:?}");
        let mut expect =
            horizon_core::random::LegacyRandom::new(7);
        assert_eq!(rng.next_long(), expect.next_long(),
                   "{origin:?}");
    }
}

/// Pin (floor mirror of the ceiling case below):
/// an origin exactly on the build floor still
/// places from a real side packed-ice neighbour,
/// and no growth write lands below the floor even
/// though `classify` claims water there (those
/// reads are void air and the writes are refused,
/// so no phantom blue chains under the world); an
/// origin one row below the floor is gate-rejected
/// with zero writes and zero RNG draws even when
/// `classify` claims water at the origin and
/// packed ice beside it — both are outside the
/// build height a real world can hold.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn floor_origin_places_but_below_floor_rejects() {
    use horizon_core::random::RandomSource as _;
    let (lo, hi) = (crate::worldgen::MIN_Y,
                    crate::worldgen::MAX_Y);
    let seeded = |x: i32, y: i32, z: i32| {
        if (x, y, z) == (1, lo, 0) {
            BlueIceBlock::PackedIce
        } else {
            BlueIceBlock::Water
        }
    };
    let mut rng =
        horizon_core::random::LegacyRandom::new(42);
    let placed = blue_ice_cells(
        [0, lo, 0], lo + 1, &mut rng, seeded);
    assert!(placed.placed
            && placed.cells.contains(&[0, lo, 0]),
            "{placed:?}");
    assert!(placed.cells.iter().all(
        |cell| (lo..=hi).contains(&cell[1])),
        "{placed:?}");
    // Below the floor: same claimed terrain shifted
    // down one row must not seed anything.
    let phantom = |x: i32, y: i32, z: i32| {
        if (x, y, z) == (1, lo - 1, 0) {
            BlueIceBlock::PackedIce
        } else {
            BlueIceBlock::Water
        }
    };
    let mut rng =
        horizon_core::random::LegacyRandom::new(42);
    let out = blue_ice_cells(
        [0, lo - 1, 0], lo, &mut rng, phantom);
    assert!(!out.placed && out.cells.is_empty(),
            "{out:?}");
    let mut expect =
        horizon_core::random::LegacyRandom::new(42);
    assert_eq!(rng.next_long(), expect.next_long());
}

/// Regression: the adapter declares the overworld
/// build height (`min_y` / `max_y`) but used to read
/// and write straight past it, so a snapshot
/// claiming packed ice above the ceiling seeded an
/// attempt a real world (void air there, setBlock
/// refused) would gate-reject, and growth could
/// chain off phantom out-of-world blue ice.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn adapter_reads_void_air_and_refuses_writes_outside_build_height() {
    use horizon_core::random::RandomSource as _;
    let (lo, hi) = (crate::worldgen::MIN_Y,
                    crate::worldgen::MAX_Y);
    // Direct adapter contract, both bounds: reads
    // outside are void air even when classify
    // claims packed ice; writes outside are
    // refused and record nothing; the boundary
    // rows themselves still read/write normally.
    let mut world = BlueIceWorld {
        classify: |_: i32, _: i32, _: i32| {
            BlueIceBlock::PackedIce
        },
        sea_level: hi + 1,
        writes: Vec::new(),
        written: HashMap::new(),
    };
    assert_eq!(world.read_id([0, hi + 1, 0]), ID_VOID_AIR);
    assert_eq!(world.read_id([0, lo - 1, 0]), ID_VOID_AIR);
    assert_eq!(world.read_id([0, hi, 0]), ID_PACKED_ICE);
    assert!(!world.write([0, hi + 1, 0], ID_BLUE_ICE));
    assert!(!world.write([0, lo - 1, 0], ID_BLUE_ICE));
    assert!(world.writes.is_empty());
    assert!(world.write([0, hi, 0], ID_BLUE_ICE));
    assert_eq!(world.read_id([0, hi, 0]), ID_BLUE_ICE);
    // The floor row too (only the ceiling row was
    // pinned): reads classify, writes record.
    assert_eq!(world.read_id([0, lo, 0]), ID_PACKED_ICE);
    assert!(world.write([0, lo, 0], ID_BLUE_ICE));
    assert_eq!(world.read_id([0, lo, 0]), ID_BLUE_ICE);
    // Trait surface Horizon actually calls: bounds
    // and sea level must agree with the adapter's
    // own contract above, and both read/write
    // wrappers must refuse/record exactly as
    // `read_id`/`write` do outside the height.
    use horizon_world::worldgen::feature::FeatureWorld as _;
    use horizon_world::worldgen::placement::PlacementContext as _;
    assert_eq!(world.min_y().unwrap(), lo);
    assert_eq!(world.max_y().unwrap(), hi);
    assert_eq!(world.sea_level().unwrap(), hi + 1);
    assert_eq!(
        world.block([0, hi + 1, 0]).unwrap().0,
        ID_VOID_AIR);
    assert_eq!(
        world.block_state([0, lo - 1, 0]).unwrap().0,
        ID_VOID_AIR);
    let recorded = world.writes.len();
    assert!(!world.set_block(
            [0, hi + 1, 0],
            horizon_world::registry::BlockStateId(
                ID_BLUE_ICE),
            0)
        .unwrap());
    world.set_section_block(
        [0, lo - 1, 0],
        horizon_world::registry::BlockStateId(
            ID_BLUE_ICE))
        .unwrap();
    assert_eq!(world.writes.len(), recorded);
    // End to end: origin at the ceiling in water,
    // its only packed-ice neighbour phantom above
    // the ceiling. Horizon must gate-reject with
    // no writes and no RNG draws, exactly as in a
    // real world; a genuinely seeded origin one
    // row below the ceiling still places, and
    // every growth write stays inside the build
    // height (candidates above it are refused).
    let phantom = |x: i32, y: i32, z: i32| {
        if (x, y, z) == (0, hi + 1, 0) {
            BlueIceBlock::PackedIce
        } else if y <= hi {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    };
    let mut rng =
        horizon_core::random::LegacyRandom::new(7);
    let out = blue_ice_cells(
        [0, hi, 0], hi + 1, &mut rng, phantom);
    assert!(!out.placed && out.cells.is_empty(),
            "{out:?}");
    let mut expect =
        horizon_core::random::LegacyRandom::new(7);
    assert_eq!(rng.next_long(), expect.next_long());
    let seeded = |x: i32, y: i32, z: i32| {
        if (x, y, z) == (1, hi - 1, 0) {
            BlueIceBlock::PackedIce
        } else if y <= hi - 1 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    };
    let mut rng =
        horizon_core::random::LegacyRandom::new(42);
    let placed = blue_ice_cells(
        [0, hi - 1, 0], hi, &mut rng, seeded);
    assert!(placed.placed, "{placed:?}");
    assert!(placed.cells.iter().all(
        |cell| (lo..=hi).contains(&cell[1])),
        "{placed:?}");
}

/// Caller-side ledger coupling this feature to the
/// iceberg feature and making blue-ice stamping
/// idempotent (see module docs, pass4). One instance
/// per chunk decoration pass, shared by every iceberg
/// claim and blue-ice attempt in that pass; it owns no
/// terrain and stamps nothing itself.
///
/// Two kinds of claim: iceberg final cells (their
/// classification, so attempts can see the overlay the
/// terrain snapshot cannot) and blue-ice cells already
/// handed to the caller for stamping.
/// `filter_new_report` returns only cells that are
/// neither already blue ice nor a claimed
/// non-replaceable iceberg cell, and claims what it
/// returns — filtering the same outcome twice
/// yields an empty second stamp.
/// Why a guarded stamp contains what it contains
/// (pass5): Horizon's own `placed` flag, the fresh
/// cells to stamp once, and the two suppression
/// buckets. An empty `cells` with `placed == false` is
/// a Horizon gate rejection; empty with `placed ==
/// true` means everything written was suppressed —
/// callers must not conflate the two when auditing a
/// decoration pass.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct BlueIceStampReport {
    placed: bool,
    /// Fresh cells, deduped and sorted: stamp these
    /// as `minecraft:blue_ice`, once.
    cells: Vec<[i32; 3]>,
    /// Written cells withheld because they are already
    /// blue ice in the ledger.
    already_blue: Vec<[i32; 3]>,
    /// Written cells withheld because a claimed
    /// iceberg / base cell there is not
    /// blue-ice-replaceable (`Other`: snow cap / snow
    /// layer), the origin included: Horizon's
    /// unconditional origin write never overwrites a
    /// snow cap through the guard.
    protected: Vec<[i32; 3]>,
    /// Written cells withheld because they fall
    /// outside the target chunk's x/z bounds or the
    /// overworld y bounds. The in-chunk guard report
    /// (`blue_ice_stamp_report_in_chunk_overworld`)
    /// fills this; the guard's `preview_new` /
    /// `filter_new_report` have no chunk bounds and
    /// leave it empty.
    clipped: Vec<[i32; 3]>,
    /// Cross-border subset of `clipped`: outside
    /// this chunk's x/z but inside the overworld y
    /// bounds, sorted. Empty by default and for
    /// every unbounded report; the in-chunk report
    /// fills it. The production caller does not
    /// read these cells (only their count, via
    /// `counts()`; the neighbour chunk's canonical
    /// replay stamps them), and they are RELEASED
    /// from the guard, never claimed as stamped.
    /// Out-of-y
    /// clipped cells are never deferred: no chunk
    /// can hold them.
    deferred: Vec<[i32; 3]>,
    /// Audit counts snapshot, refreshed by the
    /// sole owner `refresh_counts` on every stamp
    /// report return path (`preview_new`,
    /// `blue_ice_stamp_report`,
    /// `blue_ice_stamp_report_in_chunk_overworld`)
    /// after that path's final bucket mutation.
    /// `counts()` returns this snapshot and never
    /// recounts the buckets.
    counts: BlueIceStampReportCounts,
}

/// Audit-logging view of one `BlueIceStampReport`:
/// Horizon's `placed` flag plus the size of every
/// bucket, without exposing the bucket cells
/// themselves. The production caller logs these per
/// attempt so a decoration pass can be audited
/// (gate rejection vs full suppression vs partial
/// clip) without reading report internals.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct BlueIceStampReportCounts {
    /// Horizon's own success flag: `false` is a
    /// gate rejection, distinct from a placed
    /// attempt whose cells were all suppressed.
    pub(crate) placed: bool,
    /// Fresh cells handed to the stamp loop.
    pub(crate) cells: usize,
    /// Cells withheld as already blue ice.
    pub(crate) already_blue: usize,
    /// Cells withheld as protected (origin included).
    pub(crate) protected: usize,
    /// Cells withheld outside the target chunk /
    /// overworld y bounds.
    pub(crate) clipped: usize,
    /// Cross-border subset of `clipped` (in-chunk
    /// reports only; empty for unbounded reports,
    /// and shrunk on a same-guard replay once a
    /// cell has already been deferred once). A
    /// subset, never an extra partition bucket.
    pub(crate) deferred: usize,
}

impl BlueIceStampReportCounts {
    /// Distinct cells the attempt partitioned:
    /// `cells + already_blue + protected +
    /// clipped`. `deferred` is deliberately NOT
    /// added: it is a subset of `clipped`, so
    /// adding it would double-count every
    /// cross-border cell. For a constructor-built
    /// placed report this equals the number of
    /// distinct cells Horizon wrote; a
    /// gate-rejected report partitions nothing and
    /// reports 0 (its `placed == false` carries
    /// the rejection, not a phantom cell count).
    pub(crate) fn attempted_cells(&self) -> usize {
        self.cells
            .saturating_add(self.already_blue)
            .saturating_add(self.protected)
            .saturating_add(self.clipped)
    }
}

/// Single owner of the border footprint test:
/// is `pos` inside chunk `cx`/`cz`'s 16x16 x/z
/// footprint and the overworld y bounds?
/// i64 arithmetic so extreme chunk coordinates
/// cannot overflow. Both border paths use this
/// one predicate -- the in-chunk report's
/// clip/defer partition and
/// `local_stamp_cells`' last-checkpoint filter --
/// so they can never disagree on which cells are
/// local vs cross-border deferred.
fn blue_ice_in_chunk_footprint(
    pos: [i32; 3],
    cx: i32,
    cz: i32,
) -> bool {
    let (x0, z0) = (i64::from(cx) * 16, i64::from(cz) * 16);
    (x0..x0 + 16).contains(&i64::from(pos[0]))
        && (z0..z0 + 16).contains(&i64::from(pos[2]))
        && (crate::worldgen::MIN_Y
            ..=crate::worldgen::MAX_Y)
            .contains(&pos[1])
}

/// Pin (audit slice): the shared footprint
/// predicate itself -- both border paths trust
/// it, yet it had no direct pin. Exact x/z
/// edges (first/last column in, one past either
/// side out) and exact y bounds for ordinary
/// and negative chunks; the outermost chunks
/// that still contain an `i32` block column
/// (`cx = 134_217_727` ends at `i32::MAX`,
/// `cx = -134_217_728` starts at `i32::MIN`);
/// and chunks lying wholly beyond the `i32`
/// block range, whose `cx * 16` would wrap
/// onto the opposite edge in `i32` arithmetic
/// and must match nothing there.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn in_chunk_footprint_exact_edges_and_extreme_chunks() {
    let (lo, hi) = (crate::worldgen::MIN_Y,
                    crate::worldgen::MAX_Y);
    for (cx, cz, x0, z0) in [
        (0, 0, 0, 0),
        (-1, -2, -16, -32),
        (3, -1, 48, -16),
    ] {
        assert!(blue_ice_in_chunk_footprint(
            [x0, lo, z0], cx, cz), "cx={cx} cz={cz}");
        assert!(blue_ice_in_chunk_footprint(
            [x0 + 15, hi, z0 + 15], cx, cz),
            "cx={cx} cz={cz}");
        for pos in [
            [x0 - 1, 62, z0],
            [x0 + 16, 62, z0],
            [x0, 62, z0 - 1],
            [x0, 62, z0 + 16],
            [x0, lo - 1, z0],
            [x0, hi + 1, z0],
        ] {
            assert!(!blue_ice_in_chunk_footprint(
                pos, cx, cz), "pos={pos:?} cx={cx} cz={cz}");
        }
        // Exact population, not sampled corners:
        // over the 18x18 plane one cell past every
        // side, exactly the 16x16 = 256 columns are
        // inside (an interior hole or an off-by-one
        // side changes this count), and over the
        // y column one past both bounds exactly
        // `hi - lo + 1` heights are inside (a y gap
        // or exclusive bound changes this count).
        let columns = (-1..=16)
            .flat_map(|dx| {
                (-1..=16).map(move |dz| (dx, dz))
            })
            .filter(|&(dx, dz)| {
                blue_ice_in_chunk_footprint(
                    [x0 + dx, lo, z0 + dz], cx, cz)
            })
            .count();
        assert_eq!(columns, 256, "cx={cx} cz={cz}");
        let heights = (lo - 1..=hi + 1)
            .filter(|&y| {
                blue_ice_in_chunk_footprint(
                    [x0, y, z0], cx, cz)
            })
            .count();
        assert_eq!(heights, (hi - lo + 1) as usize,
            "cx={cx} cz={cz}");
    }
    // Outermost representable columns.
    assert!(blue_ice_in_chunk_footprint(
        [i32::MAX, 62, i32::MIN],
        134_217_727, -134_217_728));
    assert!(!blue_ice_in_chunk_footprint(
        [i32::MAX - 16, 62, i32::MIN],
        134_217_727, -134_217_728));
    assert!(!blue_ice_in_chunk_footprint(
        [i32::MAX, 62, i32::MIN + 16],
        134_217_727, -134_217_728));
    // Wholly beyond i32 block coords: no wrap
    // alias onto the opposite edge, either axis.
    assert!(!blue_ice_in_chunk_footprint(
        [i32::MIN, 62, 0], 134_217_728, 0));
    assert!(!blue_ice_in_chunk_footprint(
        [i32::MAX, 62, 0], -134_217_729, 0));
    assert!(!blue_ice_in_chunk_footprint(
        [0, 62, i32::MIN], 0, 134_217_728));
    assert!(!blue_ice_in_chunk_footprint(
        [0, 62, i32::MAX], 0, -134_217_729));
    assert!(!blue_ice_in_chunk_footprint(
        [i32::MIN, 62, i32::MIN], i32::MAX, i32::MAX));
    assert!(!blue_ice_in_chunk_footprint(
        [i32::MAX, 62, i32::MAX], i32::MIN, i32::MIN));
}

impl BlueIceStampReport {
    /// Bucket sizes + `placed` for production
    /// audit logging; see
    /// `BlueIceStampReportCounts`. Returns the
    /// snapshot wired into the report on its
    /// return path; never recounts buckets, so
    /// there is exactly one counting owner
    /// (`refresh_counts`). The partition
    /// invariant (disjoint buckets, `deferred`
    /// inside `clipped`) is the constructors',
    /// pinned by
    /// `report_counts_bucket_sum_is_attempted_cells`.
    pub(crate) fn counts(
        &self,
    ) -> BlueIceStampReportCounts {
        self.counts
    }

    /// Sole counting owner: snapshot the raw
    /// bucket lengths into `counts`. Every stamp
    /// report return path calls this after its
    /// final bucket mutation (in-chunk: after
    /// the deferred retain), so a returned
    /// report always carries counts matching
    /// its buckets.
    fn refresh_counts(&mut self) {
        self.counts = BlueIceStampReportCounts {
            placed: self.placed,
            cells: self.cells.len(),
            already_blue: self.already_blue.len(),
            protected: self.protected.len(),
            clipped: self.clipped.len(),
            deferred: self.deferred.len(),
        };
    }

    /// Hand-built reports (tests) enter through
    /// the same sole counting owner.
    #[cfg(all(test, feature = "g1-tests"))]
    fn with_refreshed_counts(
        mut self,
    ) -> Self {
        self.refresh_counts();
        self
    }

    /// Stamp-ready cells as checked chunk-local
    /// `(lx, y, lz)` triples for chunk `cx`/`cz`
    /// (pass8): exactly `cells`, converted with i64
    /// arithmetic so extreme chunk coordinates cannot
    /// overflow, and defensively dropping any cell
    /// that is not actually inside this chunk / the
    /// overworld y bounds (a report built by the
    /// guard, or for another chunk, must never stamp
    /// through a wrapping local conversion). A
    /// gate-rejected report (`placed == false`) stamps
    /// nothing whatever `cells` carries, and duplicate
    /// cells collapse to one stamp: this is the last
    /// checkpoint before the caller's stamp loop, so
    /// the stamp-once / no-partial-blob contract is
    /// enforced here, not merely promised by the
    /// report constructors. The
    /// caller's whole stamp loop becomes:
    /// `for (lx, y, lz) in report.local_stamp_cells(
    /// chunk.cx, chunk.cz) { chunk.set_block(lx, y,
    /// lz, rt); }` — `set_block` itself maintains
    /// `top_y`, so no manual `top_y` update belongs
    /// in that loop.
    pub(crate) fn local_stamp_cells(
        &self,
        cx: i32,
        cz: i32,
    ) -> Vec<(i32, i32, i32)> {
        if !self.placed {
            return Vec::new();
        }
        let (x0, z0) = (i64::from(cx) * 16, i64::from(cz) * 16);
        let mut seen = HashSet::new();
        self.cells
            .iter()
            .filter(|&&pos| seen.insert(pos))
            .filter(|&&pos| {
                blue_ice_in_chunk_footprint(pos, cx, cz)
            })
            .filter_map(|&[x, y, z]| {
                // Checked local conversion, not a
                // cast: re-verify 0..16 here at the
                // stamp boundary so a cell that
                // escaped the footprint filter
                // drops out instead of wrapping.
                let (lx, lz) = (
                    i64::from(x) - x0,
                    i64::from(z) - z0,
                );
                if !(0..16).contains(&lx)
                    || !(0..16).contains(&lz)
                {
                    return None;
                }
                Some((
                    i32::try_from(lx).ok()?,
                    y,
                    i32::try_from(lz).ok()?,
                ))
            })
            .collect()
    }

}

/// Pin (audit slice): `counts()` exposes every
/// bucket size faithfully and the four partition
/// buckets sum to the attempted cells — the
/// distinct cells Horizon wrote, measured
/// independently via the raw `blue_ice_cells`
/// outcome for the same seed/base — while
/// `deferred`, a subset of `clipped`, is never
/// added on top. A same-guard replay repartitions
/// the identical blob (fresh cells move to
/// `already_blue`, `deferred` shrinks to zero
/// once handed off) and must report the same
/// attempted total.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn report_counts_bucket_sum_is_attempted_cells() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    let origin = [15, 62, 15];
    let mut saw_deferred = false;
    for seed in 0..50 {
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let raw = blue_ice_cells(
            origin,
            crate::features::SEA_LEVEL,
            &mut rng,
            base,
        );
        assert!(raw.placed, "seed {seed}: {raw:?}");
        let attempted = raw.final_cells().len();

        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let report =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        let counts = report.counts();
        assert_eq!(counts.placed, report.placed,
            "seed {seed}");
        assert_eq!(counts.cells, report.cells.len(),
            "seed {seed}");
        assert_eq!(counts.already_blue,
            report.already_blue.len(), "seed {seed}");
        assert_eq!(counts.protected,
            report.protected.len(), "seed {seed}");
        assert_eq!(counts.clipped,
            report.clipped.len(), "seed {seed}");
        assert_eq!(counts.deferred,
            report.deferred.len(), "seed {seed}");
        assert!(counts.deferred <= counts.clipped,
            "seed {seed}: {counts:?}");
        assert_eq!(counts.attempted_cells(), attempted,
            "seed {seed}: {counts:?}");
        saw_deferred |= counts.deferred > 0;

        // Replay on the same guard: same blob, new
        // partition, deferred already handed off.
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let replay =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        let replay_counts = replay.counts();
        assert!(replay_counts.placed, "seed {seed}");
        assert_eq!(replay_counts.deferred, 0,
            "seed {seed}: {replay_counts:?}");
        assert_eq!(replay_counts.attempted_cells(),
            attempted, "seed {seed}: {replay_counts:?}");
    }
    assert!(saw_deferred,
        "border growth never deferred; subset          exclusion unpinned");
}

/// Pin (audit slice): counts arithmetic on a
/// hand-built report — `deferred` excluded from
/// the attempted sum even when non-empty — and
/// the placed/unplaced distinction a logging
/// caller relies on: a real gate rejection
/// counts zero attempted cells with
/// `placed == false`, while a placed report with
/// every cell suppressed still counts them.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn report_counts_deferred_excluded_and_unplaced_zero() {
    let report = BlueIceStampReport {
        placed: true,
        cells: vec![[1, 62, 1], [2, 62, 2]],
        already_blue: vec![[3, 62, 3]],
        protected: vec![[4, 62, 4]],
        clipped: vec![[16, 62, 1], [17, 62, 2],
                      [5, 62, 5]],
        deferred: vec![[16, 62, 1], [17, 62, 2]],
        ..Default::default()
    }
    .with_refreshed_counts();
    assert_eq!(report.counts(),
        BlueIceStampReportCounts {
            placed: true,
            cells: 2,
            already_blue: 1,
            protected: 1,
            clipped: 3,
            deferred: 2,
        });
    // 2 + 1 + 1 + 3 = 7 attempted; adding the
    // deferred subset would double-count to 9.
    assert_eq!(report.counts().attempted_cells(), 7);

    let suppressed = BlueIceStampReport {
        placed: true,
        already_blue: vec![[1, 62, 1], [2, 62, 2]],
        protected: vec![[3, 62, 3]],
        clipped: vec![[16, 62, 1]],
        deferred: vec![[16, 62, 1]],
        ..Default::default()
    }
    .with_refreshed_counts();
    assert!(suppressed.counts().placed);
    assert_eq!(suppressed.counts().cells, 0);
    assert_eq!(suppressed.counts().attempted_cells(), 4);

    assert_eq!(BlueIceStampReport::default().counts(),
        BlueIceStampReportCounts::default());
    assert_eq!(
        BlueIceStampReport::default()
            .counts()
            .attempted_cells(),
        0);

    // Real gate rejection: no water / packed-ice
    // seeding neighbour, so nothing is attempted.
    let mut guard = BlueIceStampGuard::new();
    let mut rng =
        horizon_core::random::LegacyRandom::new(42);
    let rejected =
        blue_ice_stamp_report_in_chunk_overworld(
            [0, 62, 0], 0, 0, &mut rng, &mut guard,
            |_, _, _| BlueIceBlock::Air);
    assert_eq!(rejected.counts(),
        BlueIceStampReportCounts::default());
    assert_eq!(rejected.counts().attempted_cells(), 0);
}

/// Pin (audit slice): counts are wired into the
/// stamp report return paths, not derived by the
/// caller. Every returned report (in-chunk,
/// same-guard replay after the deferred retain,
/// unbounded overworld, gate rejection) carries
/// a snapshot matching its buckets, and
/// `counts()` returns that snapshot without
/// recounting: mutating a bucket after return
/// does not change it (single counting owner,
/// `refresh_counts`).
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn report_counts_snapshot_wired_into_return_paths() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    fn assert_snapshot(report: &BlueIceStampReport) {
        let counts = report.counts();
        assert_eq!(counts.placed, report.placed);
        assert_eq!(counts.cells, report.cells.len());
        assert_eq!(counts.already_blue,
                   report.already_blue.len());
        assert_eq!(counts.protected,
                   report.protected.len());
        assert_eq!(counts.clipped,
                   report.clipped.len());
        assert_eq!(counts.deferred,
                   report.deferred.len());
    }
    let origin = [15, 62, 15];
    let mut saw_deferred = false;
    for seed in 0..50 {
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let mut report =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        assert_snapshot(&report);
        saw_deferred |= report.counts().deferred > 0;
        // Snapshot, not a recount.
        let before = report.counts();
        report.cells.push([0, 62, 0]);
        assert_eq!(report.counts(), before,
            "seed {seed}: counts() recounted");

        // Replay: deferred retained away, snapshot
        // must already carry the shrunk count.
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let replay =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        assert_snapshot(&replay);
        assert_eq!(replay.counts().deferred, 0,
            "seed {seed}: {replay:?}");
        assert_eq!(replay.counts().attempted_cells(),
                   before.attempted_cells(),
            "seed {seed}");

        // Unbounded path: no clip/defer buckets.
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let unbounded = blue_ice_stamp_report_overworld(
            origin, &mut rng, &mut guard, base);
        assert_snapshot(&unbounded);
        assert_eq!(unbounded.counts().clipped, 0);
        assert_eq!(unbounded.counts().deferred, 0);
        assert_eq!(unbounded.counts().attempted_cells(),
                   before.attempted_cells(),
            "seed {seed}");
    }
    assert!(saw_deferred,
        "border growth never deferred; replay          shrink unpinned");

    // Gate rejection returns the default snapshot.
    let mut guard = BlueIceStampGuard::new();
    let mut rng =
        horizon_core::random::LegacyRandom::new(42);
    let rejected =
        blue_ice_stamp_report_in_chunk_overworld(
            [0, 62, 0], 0, 0, &mut rng, &mut guard,
            |_, _, _| BlueIceBlock::Air);
    assert_snapshot(&rejected);
    assert_eq!(rejected.counts(),
        BlueIceStampReportCounts::default());
}

/// Pin (audit slice): the remaining return paths
/// carry the same single-owner snapshot, deduped.
/// `preview_new` / `filter_new_report` count each
/// distinct written cell once however often the
/// outcome rewrote it (fresh, already-blue and
/// protected alike), their gate-rejection early
/// return counts nothing, the unbounded
/// `blue_ice_stamp_report` snapshot is refreshed
/// after its protected/already-blue repartition,
/// and a PARTIAL deferred retain (one cross-border
/// cell already handed off, the rest new) shrinks
/// `counts.deferred` by exactly the retained-away
/// cells while `clipped` / attempted stay put --
/// refreshing before the retain, or recounting
/// raw duplicates, fails here.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn report_counts_snapshot_dedupe_and_partial_deferred_retain() {
    fn assert_snapshot(report: &BlueIceStampReport) {
        let counts = report.counts();
        assert_eq!(counts.placed, report.placed);
        assert_eq!(counts.cells, report.cells.len());
        assert_eq!(counts.already_blue,
                   report.already_blue.len());
        assert_eq!(counts.protected,
                   report.protected.len());
        assert_eq!(counts.clipped,
                   report.clipped.len());
        assert_eq!(counts.deferred,
                   report.deferred.len());
    }
    // Dedupe: 8 writes, 4 distinct cells.
    let mut guard = BlueIceStampGuard::new();
    guard.claim_stamped_cells([
        ([2, 62, 2], "minecraft:blue_ice"),
        ([3, 62, 3], "minecraft:snow"),
    ]);
    let outcome = BlueIceOutcome {
        placed: true,
        cells: vec![
            [1, 62, 1], [2, 62, 2], [1, 62, 1],
            [3, 62, 3], [4, 62, 4], [2, 62, 2],
            [3, 62, 3], [1, 62, 1],
        ],
    };
    let mut preview = guard.preview_new(&outcome);
    assert_snapshot(&preview);
    assert_eq!(preview.counts(),
        BlueIceStampReportCounts {
            placed: true, cells: 2, already_blue: 1,
            protected: 1, clipped: 0, deferred: 0,
        });
    assert_eq!(preview.counts().attempted_cells(), 4);
    // Snapshot, not a recount, on every bucket.
    let before = preview.counts();
    preview.placed = false;
    preview.cells.push([9, 62, 9]);
    preview.already_blue.push([9, 62, 9]);
    preview.protected.push([9, 62, 9]);
    preview.clipped.push([9, 62, 9]);
    preview.deferred.push([9, 62, 9]);
    assert_eq!(preview.counts(), before);
    // Claiming path: same deduped snapshot, then
    // the repeat repartitions fresh -> already-blue
    // with the attempted total unchanged.
    let committed = guard.filter_new_report(&outcome);
    assert_snapshot(&committed);
    assert_eq!(committed.counts(), before);
    let repeat = guard.filter_new_report(&outcome);
    assert_snapshot(&repeat);
    assert_eq!(repeat.counts(),
        BlueIceStampReportCounts {
            placed: true, cells: 0, already_blue: 3,
            protected: 1, clipped: 0, deferred: 0,
        });
    assert_eq!(repeat.counts().attempted_cells(), 4);
    // Gate-rejection early returns count nothing,
    // duplicates in the rejected writes included.
    let rejected = BlueIceOutcome {
        placed: false,
        cells: vec![[1, 62, 1], [1, 62, 1]],
    };
    assert_eq!(guard.preview_new(&rejected).counts(),
        BlueIceStampReportCounts::default());
    assert_eq!(
        guard.filter_new_report(&rejected).counts(),
        BlueIceStampReportCounts::default());

    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    let origin = [15, 62, 15];
    // Direct unbounded path (not the overworld
    // wrapper): snapshot after the repartition.
    let mut guard = BlueIceStampGuard::new();
    let mut rng =
        horizon_core::random::LegacyRandom::new(0);
    let direct = blue_ice_stamp_report(
        origin, crate::features::SEA_LEVEL,
        &mut rng, &mut guard, base);
    assert!(direct.placed, "{direct:?}");
    assert_snapshot(&direct);
    assert_eq!(direct.counts().clipped, 0);
    assert_eq!(direct.counts().deferred, 0);

    // Partial deferred retain: learn one seed's
    // cross-border set, pre-mark exactly one cell
    // already-deferred (the `prior` marker an
    // earlier hand-off leaves), and replay the
    // identical attempt on a fresh guard.
    let mut pinned = false;
    for seed in 0..50 {
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let first =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        if first.deferred.len() < 2 {
            continue;
        }
        let marked = first.deferred[0];
        let mut guard = BlueIceStampGuard::new();
        guard.prior.insert(marked, None);
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let partial =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        assert_snapshot(&partial);
        assert_eq!(partial.clipped, first.clipped,
            "seed {seed}");
        assert_eq!(partial.deferred,
            first.deferred[1..].to_vec(), "seed {seed}");
        assert_eq!(partial.counts().deferred,
            first.counts().deferred - 1, "seed {seed}");
        assert!(partial.counts().deferred > 0,
            "seed {seed}: retain was not partial");
        assert_eq!(partial.counts().attempted_cells(),
            first.counts().attempted_cells(),
            "seed {seed}");
        pinned = true;
        break;
    }
    assert!(pinned,
        "no seed deferred 2+ cells; partial retain unpinned");
}

/// Pin (audit slice): the deferred retain shrinks
/// `counts.deferred` by exactly the already-handed-off
/// positions it removes -- none when the prior marker
/// names a cell this attempt never deferred, all but
/// one, or all of them -- and touches nothing else:
/// every other bucket and count, `clipped` included,
/// stays identical to the unmarked attempt, so
/// attempted cells never move. The snapshot is taken
/// after the retain and stays frozen: pushing into
/// the returned buckets afterwards does not recount.
/// A count-based shrink (drop as many as there are
/// markers, wherever they point), a refresh before
/// the retain, or a recounting `counts()` fails here.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn report_counts_snapshot_deferred_retain_exact_positions() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    fn assert_snapshot(report: &BlueIceStampReport) {
        let counts = report.counts();
        assert_eq!(counts.placed, report.placed);
        assert_eq!(counts.cells, report.cells.len());
        assert_eq!(counts.already_blue,
                   report.already_blue.len());
        assert_eq!(counts.protected,
                   report.protected.len());
        assert_eq!(counts.clipped,
                   report.clipped.len());
        assert_eq!(counts.deferred,
                   report.deferred.len());
    }
    let origin = [15, 62, 15];
    let mut pinned = false;
    for seed in 0..50 {
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let first =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        if first.deferred.len() < 2 {
            continue;
        }
        assert_snapshot(&first);

        // Irrelevant marker: a prior entry for a cell
        // this attempt never deferred must not shrink
        // anything -- the whole report, snapshot
        // included, is identical to the unmarked one.
        let mut guard = BlueIceStampGuard::new();
        guard.prior.insert([1000, 62, 1000], None);
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let unmarked =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        assert_eq!(unmarked, first, "seed {seed}");

        // All but one marked: exactly the last
        // cross-border cell survives the retain.
        let mut guard = BlueIceStampGuard::new();
        for &pos in
            &first.deferred[..first.deferred.len() - 1]
        {
            guard.prior.insert(pos, None);
        }
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let one_left =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        assert_snapshot(&one_left);
        assert_eq!(one_left.deferred,
            vec![*first.deferred.last().unwrap()],
            "seed {seed}");
        assert_eq!(one_left.counts(),
            BlueIceStampReportCounts {
                deferred: 1,
                ..first.counts()
            },
            "seed {seed}");
        assert_eq!(one_left.clipped, first.clipped,
            "seed {seed}");
        assert_eq!(one_left.counts().attempted_cells(),
            first.counts().attempted_cells(),
            "seed {seed}");

        // All marked on a fresh guard: the retain
        // empties `deferred` with no repartition (unlike
        // a same-guard replay), so every other bucket
        // and count is byte-identical to `first`.
        let mut guard = BlueIceStampGuard::new();
        for &pos in &first.deferred {
            guard.prior.insert(pos, None);
        }
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let mut full =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        assert_snapshot(&full);
        assert!(full.deferred.is_empty(),
            "seed {seed}: {full:?}");
        assert_eq!(full.counts(),
            BlueIceStampReportCounts {
                deferred: 0,
                ..first.counts()
            },
            "seed {seed}");
        assert_eq!(full.cells, first.cells,
            "seed {seed}");
        assert_eq!(full.already_blue,
            first.already_blue, "seed {seed}");
        assert_eq!(full.protected, first.protected,
            "seed {seed}");
        assert_eq!(full.clipped, first.clipped,
            "seed {seed}");
        assert_eq!(full.counts().attempted_cells(),
            first.counts().attempted_cells(),
            "seed {seed}");
        // Frozen after the retain: mutating the
        // returned buckets does not recount.
        let before = full.counts();
        full.cells.push([9, 62, 9]);
        full.clipped.push([9, 62, 9]);
        full.deferred.push([9, 62, 9]);
        assert_eq!(full.counts(), before,
            "seed {seed}: counts() recounted after retain");
        pinned = true;
        break;
    }
    assert!(pinned,
        "no seed deferred 2+ cells; exact-position retain unpinned");
}

/// Pin (audit slice): `attempted_cells`
/// arithmetic itself -- each partition bucket
/// contributes exactly its own count (unit
/// basis, so no bucket is dropped or weighted),
/// `deferred` contributes nothing even at
/// `usize::MAX`, and the sum saturates instead
/// of wrapping or panicking whichever bucket
/// carries the near-maximum count, without
/// clamping a merely large sum early from any
/// bucket position, for every ordered pair
/// of partition buckets (deferred paired
/// with each bucket alone included), and
/// with every bucket (deferred included)
/// at the maximum at once. A plain `+`
/// chain, a wrapping add, or adding the
/// deferred subset fails here. Real reports
/// never reach these sizes; this pins the audit
/// helper's fail-closed contract only. The
/// bound-snapshot tail also pins purity at the
/// saturation boundary: repeated calls neither
/// consume nor clamp the snapshot, and editing
/// a copied snapshot never rewrites the original.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn report_counts_attempted_cells_basis_and_saturating() {
    fn counts(
        cells: usize,
        already_blue: usize,
        protected: usize,
        clipped: usize,
        deferred: usize,
    ) -> BlueIceStampReportCounts {
        BlueIceStampReportCounts {
            placed: true,
            cells,
            already_blue,
            protected,
            clipped,
            deferred,
        }
    }
    // Unit basis: each partition bucket alone.
    assert_eq!(counts(1, 0, 0, 0, 0).attempted_cells(), 1);
    assert_eq!(counts(0, 1, 0, 0, 0).attempted_cells(), 1);
    assert_eq!(counts(0, 0, 1, 0, 0).attempted_cells(), 1);
    assert_eq!(counts(0, 0, 0, 1, 0).attempted_cells(), 1);
    assert_eq!(counts(0, 0, 0, 0, 1).attempted_cells(), 0);
    // Deferred excluded even at the maximum.
    assert_eq!(
        counts(2, 1, 1, 3, usize::MAX).attempted_cells(),
        7);
    // Saturation from every bucket position.
    assert_eq!(
        counts(usize::MAX, 1, 1, 1, 0).attempted_cells(),
        usize::MAX);
    assert_eq!(
        counts(1, usize::MAX, 1, 1, 0).attempted_cells(),
        usize::MAX);
    assert_eq!(
        counts(1, 1, usize::MAX, 1, 0).attempted_cells(),
        usize::MAX);
    assert_eq!(
        counts(1, 1, 1, usize::MAX, 0).attempted_cells(),
        usize::MAX);
    // Exact boundary, and no early clamping.
    assert_eq!(
        counts(usize::MAX - 1, 1, 0, 0, usize::MAX)
            .attempted_cells(),
        usize::MAX);
    assert_eq!(
        counts(usize::MAX - 2, 1, 0, 0, 0)
            .attempted_cells(),
        usize::MAX - 1);
    // Zero partition buckets attempt nothing,
    // even with a maximum deferred subset.
    assert_eq!(counts(0, 0, 0, 0, 0).attempted_cells(), 0);
    assert_eq!(
        counts(0, 0, 0, 0, usize::MAX).attempted_cells(),
        0);
    // Every bucket at the maximum at once still
    // saturates to exactly the maximum.
    assert_eq!(
        counts(
            usize::MAX,
            usize::MAX,
            usize::MAX,
            usize::MAX,
            usize::MAX)
        .attempted_cells(),
        usize::MAX);
    // Exact boundary from every bucket position:
    // near-maximum in one partition bucket plus
    // one in the next reaches exactly the
    // maximum, and one less stays one below it
    // (no early clamping), with a maximum
    // deferred subset perturbing neither.
    for pos in 0..4 {
        let mut buckets = [0_usize; 5];
        buckets[pos] = usize::MAX - 1;
        buckets[(pos + 1) % 4] = 1;
        buckets[4] = usize::MAX;
        assert_eq!(
            counts(
                buckets[0],
                buckets[1],
                buckets[2],
                buckets[3],
                buckets[4])
            .attempted_cells(),
            usize::MAX,
            "exact boundary pos {pos}");
        buckets[pos] = usize::MAX - 2;
        assert_eq!(
            counts(
                buckets[0],
                buckets[1],
                buckets[2],
                buckets[3],
                buckets[4])
            .attempted_cells(),
            usize::MAX - 1,
            "no early clamp pos {pos}");
    }
    // A merely large exact sum is not clamped:
    // two halves plus one is exactly the max.
    assert_eq!(
        counts(
            usize::MAX / 2,
            usize::MAX / 2,
            0,
            0,
            usize::MAX)
        .attempted_cells(),
        usize::MAX - 1);
    assert_eq!(
        counts(
            usize::MAX / 2,
            usize::MAX / 2,
            1,
            0,
            usize::MAX)
        .attempted_cells(),
        usize::MAX);
    // Pairwise buckets: every ordered pair of
    // partition buckets, not only neighbours
    // in the saturating-add chain (the
    // boundary loop above) or the first pair
    // (the halves above). Opposite pairs
    // (`cells`/`protected`,
    // `already_blue`/`clipped`) and reversed
    // orders must behave identically: distinct
    // small counts sum exactly, the exact
    // boundary reaches the maximum, one below
    // it is not clamped early, past it
    // saturates instead of wrapping, and two
    // halves sum exactly -- with a maximum
    // `deferred` subset perturbing none of it.
    let attempt = |buckets: [usize; 5]| {
        counts(
            buckets[0], buckets[1], buckets[2],
            buckets[3], buckets[4])
        .attempted_cells()
    };
    for i in 0..4 {
        for j in 0..4 {
            if i == j {
                continue;
            }
            let mut buckets = [0_usize; 5];
            buckets[4] = usize::MAX;
            buckets[i] = 2;
            buckets[j] = 3;
            assert_eq!(attempt(buckets), 5,
                "pair sum {i} {j}");
            buckets[i] = usize::MAX - 1;
            buckets[j] = 1;
            assert_eq!(attempt(buckets),
                usize::MAX,
                "pair boundary {i} {j}");
            buckets[i] = usize::MAX - 2;
            assert_eq!(attempt(buckets),
                usize::MAX - 1,
                "pair no early clamp {i} {j}");
            buckets[i] = usize::MAX;
            assert_eq!(attempt(buckets),
                usize::MAX,
                "pair saturation {i} {j}");
            buckets[i] = usize::MAX / 2;
            buckets[j] = usize::MAX / 2;
            assert_eq!(attempt(buckets),
                usize::MAX - 1,
                "pair halves {i} {j}");
        }
        // `deferred` paired with this bucket
        // alone: neither its unit count nor a
        // near-maximum count is pushed to
        // saturation by the subset.
        let mut buckets = [0_usize; 5];
        buckets[4] = usize::MAX;
        buckets[i] = 1;
        assert_eq!(attempt(buckets), 1,
            "deferred pair unit {i}");
        buckets[i] = usize::MAX - 1;
        assert_eq!(attempt(buckets),
            usize::MAX - 1,
            "deferred pair boundary {i}");
    }
    // Bound snapshot at the exact saturation
    // boundary (the cases above are temporaries):
    // attempted_cells is a pure read of the
    // snapshot -- repeatable, leaving every field
    // (maximum deferred subset included) intact,
    // so a logging caller may read it any number
    // of times without the first read clamping
    // or consuming the counts it audits.
    let snapshot =
        counts(usize::MAX - 1, 1, 0, 0, usize::MAX);
    assert_eq!(snapshot.attempted_cells(),
        usize::MAX);
    assert_eq!(snapshot.attempted_cells(),
        usize::MAX);
    assert_eq!(snapshot,
        counts(usize::MAX - 1, 1, 0, 0, usize::MAX),
        "attempted_cells mutated its snapshot");
    // A copied snapshot saturates identically,
    // and editing the copy (here zeroing the
    // partition buckets, leaving only the maximum
    // deferred subset, which still attempts
    // nothing) never rewrites the original.
    let mut copied = snapshot;
    assert_eq!(copied.attempted_cells(),
        usize::MAX);
    copied.cells = 0;
    copied.already_blue = 0;
    assert_eq!(copied.attempted_cells(), 0);
    assert_eq!(snapshot.attempted_cells(),
        usize::MAX);
    assert_eq!(snapshot,
        counts(usize::MAX - 1, 1, 0, 0, usize::MAX),
        "editing a copy rewrote the snapshot");
}

/// Pin (audit slice): every `counts()` field
/// carries its OWN bucket, proven with
/// pairwise-distinct bucket sizes (cells 1,
/// already_blue 2, protected 3, clipped 5,
/// deferred 4). The other audit pins reuse
/// sizes (2/1/1/3/2 and 2/1/1), so a
/// `refresh_counts` that swapped two fields --
/// already_blue with protected above all, the
/// two suppression buckets a logging caller
/// must tell apart -- would pass them while
/// misreporting why cells were withheld.
/// Attempted is 1+2+3+5 = 11; adding the
/// deferred subset would give 15. A clone
/// carries the same snapshot, and mutating
/// the clone buckets or a copied counts
/// value never rewrites the original
/// snapshot (single counting owner).
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn report_counts_fields_are_pairwise_distinct_buckets() {
    let report = BlueIceStampReport {
        placed: true,
        cells: vec![[1, 62, 1]],
        already_blue: vec![[2, 62, 2], [3, 62, 3]],
        protected: vec![
            [4, 62, 4], [5, 62, 5], [6, 62, 6],
        ],
        clipped: vec![
            [16, 62, 1], [17, 62, 2], [18, 62, 3],
            [19, 62, 4], [20, 62, 5],
        ],
        deferred: vec![
            [16, 62, 1], [17, 62, 2], [18, 62, 3],
            [19, 62, 4],
        ],
        ..Default::default()
    }
    .with_refreshed_counts();
    let want = BlueIceStampReportCounts {
        placed: true,
        cells: 1,
        already_blue: 2,
        protected: 3,
        clipped: 5,
        deferred: 4,
    };
    assert_eq!(report.counts(), want);
    assert!(report.counts().deferred
        <= report.counts().clipped);
    assert_eq!(report.counts().attempted_cells(), 11);
    // Clone carries the snapshot; mutating the
    // clone buckets recounts neither report.
    let mut cloned = report.clone();
    assert_eq!(cloned.counts(), want);
    cloned.cells.push([7, 62, 7]);
    cloned.already_blue.clear();
    cloned.protected.clear();
    cloned.clipped.clear();
    cloned.deferred.clear();
    assert_eq!(cloned.counts(), want);
    assert_eq!(report.counts(), want);
    // Counts is a copied value: editing the copy
    // cannot rewrite the report snapshot.
    let mut copied = report.counts();
    copied.cells = 99;
    copied.already_blue = 99;
    assert_eq!(report.counts(), want);
}

/// Pin (audit slice): pairwise-distinct bucket
/// sizes under EVERY assignment, not one
/// ordering. The hand-built pin above fixes a
/// single assignment (cells 1, already_blue 2,
/// protected 3, clipped 5, deferred 4, no zero
/// anywhere), so a `refresh_counts` that
/// derived a field from its rank among the
/// buckets, from a neighbouring bucket, or
/// from arithmetic on the others could pass
/// it while misreporting on any real report
/// whose sizes fall in a different order --
/// above all one with an EMPTY suppression
/// bucket beside non-empty ones. Enumerate
/// every assignment of the distinct sizes
/// [0, 1, 2, 3, 5] to the five buckets that
/// keeps the subset invariant
/// `deferred < clipped` (60 of the 120
/// permutations): every other pair of buckets
/// appears in both size orderings, each field
/// must carry exactly its own bucket length,
/// the attempted total plus the deferred
/// subset is the constant 11 (so deferred is
/// never added into the partition), and the
/// snapshot stays frozen under bucket
/// mutation in every assignment.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn report_counts_distinct_buckets_every_assignment() {
    fn bucket(n: usize, z: i32) -> Vec<[i32; 3]> {
        (0..n).map(|i| [i as i32, 62, z]).collect()
    }
    let sizes = [0usize, 1, 2, 3, 5];
    let mut assignments = 0usize;
    for cells in sizes {
        for already_blue in sizes {
            for protected in sizes {
                for clipped in sizes {
                    for deferred in sizes {
                        let all = [
                            cells, already_blue,
                            protected, clipped,
                            deferred,
                        ];
                        if all.iter()
                            .collect::<HashSet<_>>()
                            .len()
                            != 5
                            || deferred >= clipped
                        {
                            continue;
                        }
                        // Deferred cells are the
                        // clipped prefix: a real
                        // subset, not a parallel
                        // bucket of the same size.
                        let mut report =
                            BlueIceStampReport {
                                placed: true,
                                cells: bucket(cells, 0),
                                already_blue: bucket(
                                    already_blue, 1),
                                protected: bucket(
                                    protected, 2),
                                clipped: bucket(
                                    clipped, 3),
                                deferred: bucket(
                                    deferred, 3),
                                ..Default::default()
                            }
                            .with_refreshed_counts();
                        let want =
                            BlueIceStampReportCounts {
                                placed: true,
                                cells,
                                already_blue,
                                protected,
                                clipped,
                                deferred,
                            };
                        assert_eq!(
                            report.counts(), want,
                            "assignment {all:?}");
                        assert_eq!(
                            report.counts()
                                .attempted_cells()
                                + deferred,
                            11,
                            "assignment {all:?}");
                        report.cells.push([9, 62, 9]);
                        report.already_blue
                            .push([9, 62, 9]);
                        report.protected
                            .push([9, 62, 9]);
                        report.clipped
                            .push([9, 62, 9]);
                        report.deferred
                            .push([9, 62, 9]);
                        assert_eq!(
                            report.counts(), want,
                            "assignment {all:?}: \
                             counts() recounted");
                        assignments += 1;
                    }
                }
            }
        }
    }
    // 120 permutations, half keeping
    // deferred < clipped: the enumeration
    // itself cannot silently shrink.
    assert_eq!(assignments, 60);
}

/// Pin (audit slice): pairwise-distinct bucket
/// sizes on the REAL deferred-retain return
/// path, not only the hand-built report above.
/// The other retain pins start from a fresh
/// guard, where `already_blue` and `protected`
/// are both zero, so a `refresh_counts` that
/// swapped two fields on the in-chunk path --
/// or refreshed before the deferred retain,
/// leaving the pre-retain cross-border count
/// in the snapshot -- could pass them. Here a
/// snow-capped origin (`protected`), a home
/// stamp, and an east-neighbour replay give
/// four distinct partition sizes; unmarking
/// part of the already-deferred set then makes
/// the retain partial, and the refreshed
/// snapshot must carry the shrunk `deferred`
/// size, distinct from every other bucket,
/// with all other buckets untouched. The same
/// `keep` size is then replayed with
/// shifted-window and suffix survivor sets, so
/// a retain keeping the first `keep` cells by
/// count instead of by position also fails.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn report_counts_distinct_buckets_partial_deferred_retain() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    fn assert_snapshot(report: &BlueIceStampReport) {
        let counts = report.counts();
        assert_eq!(counts.placed, report.placed);
        assert_eq!(counts.cells, report.cells.len());
        assert_eq!(counts.already_blue,
                   report.already_blue.len());
        assert_eq!(counts.protected,
                   report.protected.len());
        assert_eq!(counts.clipped,
                   report.clipped.len());
        assert_eq!(counts.deferred,
                   report.deferred.len());
    }
    fn pairwise_distinct(sizes: &[usize]) -> bool {
        sizes.iter().collect::<HashSet<_>>().len()
            == sizes.len()
    }
    let origin = [15, 62, 15];
    // Home stamp, then east-neighbour replay on
    // the same guard; `unmark` drops the
    // already-deferred marker for those cells
    // between the two, so the replay's retain
    // keeps exactly them deferred.
    let run = |seed: i64, unmark: &[[i32; 3]]| {
        let mut guard = BlueIceStampGuard::new();
        assert_eq!(guard.claim_stamped_cells(
            [(origin, "minecraft:snow")]), 1);
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let home =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        for pos in unmark {
            guard.prior.remove(pos);
        }
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let replay =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 1, 0, &mut rng, &mut guard,
                base);
        (home, replay)
    };
    let mut pinned = false;
    for seed in 0..200 {
        let (home, trial) = run(seed, &[]);
        if !home.placed || !trial.placed
            || !trial.deferred.is_empty()
        {
            continue;
        }
        assert_snapshot(&home);
        assert_snapshot(&trial);
        let counts = trial.counts();
        let partition = [
            counts.cells, counts.already_blue,
            counts.protected, counts.clipped,
        ];
        // Cross-border clipped cells: the
        // pre-retain deferred set.
        let cross: Vec<[i32; 3]> = trial.clipped
            .iter()
            .copied()
            .filter(|pos| {
                (crate::worldgen::MIN_Y
                    ..=crate::worldgen::MAX_Y)
                    .contains(&pos[1])
            })
            .collect();
        if !pairwise_distinct(&partition)
            || cross.len() < 3
        {
            continue;
        }
        // Partial retain keeping `keep` deferred:
        // at least one retained away, and the
        // shrunk size distinct from the rest.
        let Some(keep) = (1..cross.len()).find(|keep| {
            pairwise_distinct(&[
                counts.cells, counts.already_blue,
                counts.protected, counts.clipped,
                *keep,
            ])
        }) else {
            continue;
        };
        let (_, mut replay) =
            run(seed, &cross[..keep]);
        assert_snapshot(&replay);
        assert_eq!(replay.deferred, cross[..keep],
            "seed {seed}");
        assert_eq!(replay.cells, trial.cells,
            "seed {seed}");
        assert_eq!(replay.already_blue,
            trial.already_blue, "seed {seed}");
        assert_eq!(replay.protected,
            trial.protected, "seed {seed}");
        assert_eq!(replay.clipped, trial.clipped,
            "seed {seed}");
        // Refreshed after the retain: the stale
        // pre-retain snapshot would report
        // `cross.len()` deferred, not `keep`.
        assert_eq!(replay.counts(),
            BlueIceStampReportCounts {
                deferred: keep,
                ..trial.counts()
            },
            "seed {seed}");
        assert!(replay.counts().deferred
            < cross.len(), "seed {seed}");
        assert_eq!(replay.counts().attempted_cells(),
            trial.counts().attempted_cells(),
            "seed {seed}");
        // All five bucket sizes pairwise distinct
        // on this retain return, and the snapshot
        // stays frozen: mutating every returned
        // bucket (and `placed`) does not recount.
        let counts = replay.counts();
        assert!(pairwise_distinct(&[
            counts.cells, counts.already_blue,
            counts.protected, counts.clipped,
            counts.deferred,
        ]), "seed {seed}: {counts:?}");
        let before = replay.counts();
        replay.placed = !replay.placed;
        replay.cells.push([9, 62, 9]);
        replay.already_blue.push([9, 62, 9]);
        replay.protected.push([9, 62, 9]);
        replay.clipped.push([9, 62, 9]);
        replay.deferred.push([9, 62, 9]);
        assert_eq!(replay.counts(), before,
            "seed {seed}: counts() recounted \
             after retain");
        // Same distinct sizes, non-prefix
        // survivors: a retain that kept the
        // first `keep` cells by count/truncation
        // instead of by the already-deferred
        // positions passes the prefix case
        // above. Shifted-window and suffix
        // survivor sets of the same `keep` size
        // must defer exactly those positions,
        // with identical pairwise-distinct
        // counts and every other bucket
        // untouched.
        let mut survivor_sets: Vec<Vec<[i32; 3]>> =
            vec![
                cross[1..=keep].to_vec(),
                cross[cross.len() - keep..].to_vec(),
            ];
        survivor_sets.dedup();
        for survivors in survivor_sets {
            assert_ne!(survivors,
                cross[..keep].to_vec(),
                "seed {seed}");
            let (_, variant) = run(seed, &survivors);
            assert_snapshot(&variant);
            assert_eq!(variant.deferred, survivors,
                "seed {seed}");
            assert_eq!(variant.cells, trial.cells,
                "seed {seed}");
            assert_eq!(variant.already_blue,
                trial.already_blue, "seed {seed}");
            assert_eq!(variant.protected,
                trial.protected, "seed {seed}");
            assert_eq!(variant.clipped,
                trial.clipped, "seed {seed}");
            assert_eq!(variant.counts(),
                BlueIceStampReportCounts {
                    deferred: keep,
                    ..trial.counts()
                },
                "seed {seed}");
            let counts = variant.counts();
            assert!(pairwise_distinct(&[
                counts.cells, counts.already_blue,
                counts.protected, counts.clipped,
                counts.deferred,
            ]), "seed {seed}: {counts:?}");
            assert_eq!(
                variant.counts().attempted_cells(),
                trial.counts().attempted_cells(),
                "seed {seed}");
        }
        pinned = true;
        break;
    }
    assert!(pinned,
        "distinct-bucket partial retain unpinned");
}

/// Pin (audit slice): the audit snapshot on
/// EVERY stamp-report return path, with
/// pairwise-distinct bucket sizes wherever the
/// path can fill them, frozen against later
/// bucket mutation. The dedupe pin above counts
/// preview/filter as 2/1/1 (already-blue and
/// protected tied, so a swap there passes it),
/// the direct/overworld placed pins never force
/// distinct suppression sizes, and their gate
/// rejections were unpinned; the in-chunk
/// deferred-retain return is pinned distinct +
/// frozen in
/// `report_counts_distinct_buckets_partial_\
/// deferred_retain` above. Unbounded paths
/// structurally report clipped/deferred as 0/0.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn report_counts_snapshot_every_return_distinct_buckets() {
    fn assert_snapshot_frozen(
        report: &mut BlueIceStampReport,
    ) -> BlueIceStampReportCounts {
        let counts = report.counts();
        assert_eq!(counts.placed, report.placed);
        assert_eq!(counts.cells, report.cells.len());
        assert_eq!(counts.already_blue,
                   report.already_blue.len());
        assert_eq!(counts.protected,
                   report.protected.len());
        assert_eq!(counts.clipped,
                   report.clipped.len());
        assert_eq!(counts.deferred,
                   report.deferred.len());
        // Snapshot, not a recount, on every field.
        report.placed = !report.placed;
        report.cells.push([9, 62, 9]);
        report.already_blue.push([9, 62, 9]);
        report.protected.push([9, 62, 9]);
        report.clipped.push([9, 62, 9]);
        report.deferred.push([9, 62, 9]);
        assert_eq!(report.counts(), counts,
            "counts() recounted after return");
        counts
    }
    // Preview / filter, distinct: fresh 3,
    // already-blue 1, protected 2.
    let mut guard = BlueIceStampGuard::new();
    assert_eq!(guard.claim_stamped_cells([
        ([2, 62, 2], "minecraft:blue_ice"),
        ([3, 62, 3], "minecraft:snow"),
        ([4, 62, 4], "minecraft:snow"),
    ]), 3);
    let outcome = BlueIceOutcome {
        placed: true,
        cells: vec![
            [1, 62, 1], [5, 62, 5], [6, 62, 6],
            [2, 62, 2], [3, 62, 3], [4, 62, 4],
            [1, 62, 1],
        ],
    };
    let distinct = BlueIceStampReportCounts {
        placed: true, cells: 3, already_blue: 1,
        protected: 2, clipped: 0, deferred: 0,
    };
    let mut preview = guard.preview_new(&outcome);
    assert_eq!(assert_snapshot_frozen(&mut preview),
               distinct);
    let mut committed =
        guard.filter_new_report(&outcome);
    assert_eq!(assert_snapshot_frozen(&mut committed),
               distinct);
    // Repeat filter: fresh 0, already-blue 4,
    // protected 2 -- still pairwise distinct.
    let mut repeat = guard.filter_new_report(&outcome);
    assert_eq!(assert_snapshot_frozen(&mut repeat),
        BlueIceStampReportCounts {
            placed: true, cells: 0, already_blue: 4,
            protected: 2, clipped: 0, deferred: 0,
        });
    // Gate-rejection early returns, preview/filter.
    let rejected = BlueIceOutcome {
        placed: false,
        cells: vec![[1, 62, 1], [1, 62, 1]],
    };
    let mut preview_rejected =
        guard.preview_new(&rejected);
    assert_eq!(
        assert_snapshot_frozen(&mut preview_rejected),
        BlueIceStampReportCounts::default());
    let mut filter_rejected =
        guard.filter_new_report(&rejected);
    assert_eq!(
        assert_snapshot_frozen(&mut filter_rejected),
        BlueIceStampReportCounts::default());

    // Gate rejections on the remaining returns:
    // direct, overworld wrapper, in-chunk (the
    // deferred-retain path with nothing to retain).
    let mut rejected_reports = [
        {
            let mut guard = BlueIceStampGuard::new();
            let mut rng = horizon_core::random::
                LegacyRandom::new(42);
            blue_ice_stamp_report(
                [0, 62, 0], crate::features::SEA_LEVEL,
                &mut rng, &mut guard,
                |_, _, _| BlueIceBlock::Air)
        },
        {
            let mut guard = BlueIceStampGuard::new();
            let mut rng = horizon_core::random::
                LegacyRandom::new(42);
            blue_ice_stamp_report_overworld(
                [0, 62, 0], &mut rng, &mut guard,
                |_, _, _| BlueIceBlock::Air)
        },
        {
            let mut guard = BlueIceStampGuard::new();
            let mut rng = horizon_core::random::
                LegacyRandom::new(42);
            blue_ice_stamp_report_in_chunk_overworld(
                [0, 62, 0], 0, 0, &mut rng, &mut guard,
                |_, _, _| BlueIceBlock::Air)
        },
    ];
    for report in &mut rejected_reports {
        assert_eq!(assert_snapshot_frozen(report),
            BlueIceStampReportCounts::default());
    }

    // Placed direct + overworld returns, distinct:
    // a snow-capped origin is protected (1), the
    // home blob is fresh (N > 1, already-blue 0),
    // and the same-guard overworld replay moves
    // exactly those N cells to already-blue
    // (fresh 0, protected still 1).
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    let origin = [15, 62, 15];
    let mut pinned = false;
    for seed in 0..50 {
        let mut guard = BlueIceStampGuard::new();
        assert_eq!(guard.claim_stamped_cells(
            [(origin, "minecraft:snow")]), 1);
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let mut home = blue_ice_stamp_report(
            origin, crate::features::SEA_LEVEL,
            &mut rng, &mut guard, base);
        if !home.placed || home.cells.len() <= 1 {
            continue;
        }
        let fresh = home.cells.len();
        assert_eq!(assert_snapshot_frozen(&mut home),
            BlueIceStampReportCounts {
                placed: true, cells: fresh,
                already_blue: 0, protected: 1,
                clipped: 0, deferred: 0,
            }, "seed {seed}");
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let mut replay = blue_ice_stamp_report_overworld(
            origin, &mut rng, &mut guard, base);
        assert_eq!(assert_snapshot_frozen(&mut replay),
            BlueIceStampReportCounts {
                placed: true, cells: 0,
                already_blue: fresh, protected: 1,
                clipped: 0, deferred: 0,
            }, "seed {seed}");
        pinned = true;
        break;
    }
    assert!(pinned,
        "no seed placed a distinct direct blob; \
         every-return snapshot unpinned");
}

/// Pin (audit slice): the HOME in-chunk report
/// with `already_blue` NON-empty on the first
/// delivery -- every home pin above starts from
/// a fresh or snow-capped origin, so home
/// `already_blue` is empty there and only a
/// replay fills it. Here the corner origin is
/// already blue ice in the ledger, a claimed
/// snow-layer cap sits directly above it, and
/// growth spills cross-border: the origin must
/// withhold as exactly `already_blue ==
/// [origin]` (never fresh, protected, clipped
/// or deferred), the cap must stay protected
/// in the ledger and appear in NO bucket --
/// Horizon never writes a non-origin `Other`
/// cell, so `protected` is exactly empty,
/// unlike the origin-snow pins where the
/// unconditional origin write lands in
/// `protected` -- and the fresh blob must
/// split by footprint into exact home `cells`
/// vs `clipped == deferred`, reassembling to
/// the unbounded control blob cell for cell.
/// Counts are the exact struct, not bucket
/// lengths re-read, so a swapped
/// already-blue/protected or clipped/deferred
/// snapshot fails here.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn report_counts_home_already_blue_origin_protected_cap_deferred_exact_buckets() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    let origin = [15, 62, 15];
    let cap = [15, 63, 15];
    let claimed_guard = || {
        let mut guard = BlueIceStampGuard::new();
        assert_eq!(guard.claim_stamped_cells([
            (origin, "minecraft:blue_ice"),
            (cap, "minecraft:snow_layer"),
            ([14, 62, 15], "minecraft:packed_ice"),
        ]), 3);
        guard
    };
    let mut pinned = false;
    for seed in 0..200 {
        let mut guard = claimed_guard();
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let home =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        if !home.placed || home.cells.is_empty()
            || home.deferred.is_empty()
        {
            continue;
        }
        // Unbounded control, identical claims and
        // stream: the in-chunk partition draws no
        // RNG, so its fresh blob is the exact set
        // home splits by footprint.
        let mut control_guard = claimed_guard();
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let control = blue_ice_stamp_report_overworld(
            origin, &mut rng, &mut control_guard, base);
        assert!(control.placed, "seed {seed}: {control:?}");
        assert_eq!(control.already_blue, vec![origin],
            "seed {seed}: {control:?}");
        assert_eq!(control.protected,
            Vec::<[i32; 3]>::new(),
            "seed {seed}: {control:?}");
        assert!(control.clipped.is_empty()
            && control.deferred.is_empty(),
            "seed {seed}: {control:?}");
        // Exact home buckets.
        assert_eq!(home.already_blue, vec![origin],
            "seed {seed}: {home:?}");
        assert_eq!(home.protected,
            Vec::<[i32; 3]>::new(),
            "seed {seed}: {home:?}");
        let want_cells: Vec<[i32; 3]> = control.cells
            .iter()
            .copied()
            .filter(|&pos| {
                blue_ice_in_chunk_footprint(pos, 0, 0)
            })
            .collect();
        let want_clipped: Vec<[i32; 3]> = control.cells
            .iter()
            .copied()
            .filter(|&pos| {
                !blue_ice_in_chunk_footprint(pos, 0, 0)
            })
            .collect();
        assert_eq!(home.cells, want_cells,
            "seed {seed}: {home:?}");
        assert_eq!(home.clipped, want_clipped,
            "seed {seed}: {home:?}");
        // Every clipped cell is in-world cross-
        // border spill, so deferred is the whole
        // clipped bucket, exactly.
        assert_eq!(home.deferred, home.clipped,
            "seed {seed}: {home:?}");
        assert!(!home.deferred.is_empty(),
            "seed {seed}: {home:?}");
        // Sorted/deduped buckets, pairwise
        // disjoint partition, cap in no bucket,
        // origin only in already_blue.
        let mut seen: HashSet<[i32; 3]> = HashSet::new();
        for bucket in [&home.cells, &home.already_blue,
                       &home.protected, &home.clipped] {
            let mut sorted = (*bucket).clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(&sorted, bucket,
                "seed {seed}: {home:?}");
            for &pos in bucket {
                assert!(seen.insert(pos),
                    "seed {seed}: {pos:?} in two \
                     buckets: {home:?}");
            }
        }
        for bucket in [&home.cells, &home.already_blue,
                       &home.protected, &home.clipped,
                       &home.deferred] {
            assert!(!bucket.contains(&cap),
                "seed {seed}: cap bucketed: {home:?}");
        }
        assert!(!home.cells.contains(&origin)
            && !home.clipped.contains(&origin)
            && !home.deferred.contains(&origin),
            "seed {seed}: {home:?}");
        // Exact counts snapshot + attempted total
        // (deferred not double-counted).
        assert_eq!(home.counts(),
            BlueIceStampReportCounts {
                placed: true,
                cells: home.cells.len(),
                already_blue: 1,
                protected: 0,
                clipped: home.deferred.len(),
                deferred: home.deferred.len(),
            }, "seed {seed}: {home:?}");
        assert_eq!(home.counts().attempted_cells(),
            control.cells.len() + 1, "seed {seed}");
        assert_eq!(seen.len(), control.cells.len() + 1,
            "seed {seed}");
        // Stamp locals are exactly the home fresh
        // cells; ledger: origin + home cells
        // stamped, cap protected `Other` and
        // unstamped, deferred released unclaimed.
        assert_eq!(home.local_stamp_cells(0, 0),
            home.cells.iter()
                .map(|&[x, y, z]| (x, y, z))
                .collect::<Vec<_>>(),
            "seed {seed}: {home:?}");
        assert!(guard.is_stamped_blue(origin),
            "seed {seed}");
        assert_eq!(guard.block_at(15, 62, 15),
            Some(BlueIceBlock::BlueIce), "seed {seed}");
        assert_eq!(guard.block_at(15, 63, 15),
            Some(BlueIceBlock::Other), "seed {seed}");
        assert!(!guard.is_stamped_blue(cap),
            "seed {seed}");
        for &pos in &home.cells {
            assert!(guard.is_stamped_blue(pos),
                "seed {seed}: home cell {pos:?} \
                 unclaimed");
        }
        for &pos in &home.deferred {
            assert!(!guard.is_stamped_blue(pos),
                "seed {seed}: deferred {pos:?} \
                 claimed early");
        }
        assert_eq!(guard.stamped_blue_len(),
            home.cells.len() + 1, "seed {seed}");
        pinned = true;
        break;
    }
    assert!(pinned,
        "no seed placed a home already-blue blob \
         with deferred spill; exact buckets unpinned");
}

/// Pin (audit slice): the HOME in-chunk report
/// with `protected` and `already_blue` BOTH
/// non-empty at once -- the pin above has an
/// already-blue origin with the snow cap only
/// in the ledger (`protected` empty), and the
/// direct snow-origin pin is unbounded. Here
/// the corner origin itself is the claimed
/// snow cap, so Horizon's unconditional origin
/// write withholds as exactly `protected ==
/// [origin]` on the first home delivery while
/// the fresh blob splits home `cells` vs
/// `clipped == deferred`; the same-guard,
/// same-seed home replay then repartitions the
/// identical blob with the landed home cells
/// moved to `already_blue`, the cap still
/// exactly `protected == [origin]` (never
/// already-blue, fresh, clipped or deferred),
/// the cross-border remainder re-clipped but
/// NOT deferred a second time, and no fresh
/// cell at all. Counts are the exact struct
/// both times and the attempted total is
/// unchanged, so a swapped
/// protected/already-blue bucket or a
/// re-deferred spill fails here.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn report_counts_home_replay_protected_cap_already_blue_exact_buckets() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    let origin = [15, 62, 15];
    let mut pinned = false;
    for seed in 0..200 {
        let mut guard = BlueIceStampGuard::new();
        assert_eq!(guard.claim_stamped_cells([
            (origin, "minecraft:snow"),
            ([14, 62, 15], "minecraft:packed_ice"),
        ]), 2);
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let home =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        if !home.placed || home.cells.is_empty()
            || home.deferred.is_empty()
        {
            continue;
        }
        // First delivery: cap protected, nothing
        // already blue yet, spill clipped+deferred.
        assert_eq!(home.protected, vec![origin],
            "seed {seed}: {home:?}");
        assert_eq!(home.already_blue,
            Vec::<[i32; 3]>::new(),
            "seed {seed}: {home:?}");
        assert_eq!(home.deferred, home.clipped,
            "seed {seed}: {home:?}");
        assert!(!home.cells.contains(&origin)
            && !home.clipped.contains(&origin),
            "seed {seed}: {home:?}");
        assert_eq!(home.counts(),
            BlueIceStampReportCounts {
                placed: true,
                cells: home.cells.len(),
                already_blue: 0,
                protected: 1,
                clipped: home.clipped.len(),
                deferred: home.deferred.len(),
            }, "seed {seed}: {home:?}");
        let attempted = home.counts().attempted_cells();
        assert_eq!(attempted,
            home.cells.len() + 1 + home.clipped.len(),
            "seed {seed}");
        // Same-guard home replay, identical stream:
        // both suppression buckets non-empty now.
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let replay =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        assert!(replay.placed, "seed {seed}: {replay:?}");
        assert_eq!(replay.protected, vec![origin],
            "seed {seed}: {replay:?}");
        assert_eq!(replay.already_blue, home.cells,
            "seed {seed}: {replay:?}");
        assert_eq!(replay.cells,
            Vec::<[i32; 3]>::new(),
            "seed {seed}: {replay:?}");
        assert_eq!(replay.clipped, home.clipped,
            "seed {seed}: {replay:?}");
        assert_eq!(replay.deferred,
            Vec::<[i32; 3]>::new(),
            "seed {seed}: {replay:?}");
        assert_eq!(replay.counts(),
            BlueIceStampReportCounts {
                placed: true,
                cells: 0,
                already_blue: home.cells.len(),
                protected: 1,
                clipped: home.clipped.len(),
                deferred: 0,
            }, "seed {seed}: {replay:?}");
        assert_eq!(replay.counts().attempted_cells(),
            attempted, "seed {seed}");
        // Pairwise-disjoint replay partition, cap
        // only in `protected`, nothing stamps.
        let mut seen: HashSet<[i32; 3]> = HashSet::new();
        for bucket in [&replay.cells,
                       &replay.already_blue,
                       &replay.protected,
                       &replay.clipped] {
            for &pos in bucket {
                assert!(seen.insert(pos),
                    "seed {seed}: {pos:?} in two \
                     buckets: {replay:?}");
            }
        }
        assert_eq!(seen.len(), attempted, "seed {seed}");
        assert!(replay.local_stamp_cells(0, 0).is_empty(),
            "seed {seed}: {replay:?}");
        // Ledger: cap still protected `Other` and
        // unstamped, landed home cells stamped,
        // deferred spill still released unclaimed.
        assert_eq!(guard.block_at(15, 62, 15),
            Some(BlueIceBlock::Other), "seed {seed}");
        assert!(!guard.is_stamped_blue(origin),
            "seed {seed}");
        for &pos in &home.cells {
            assert!(guard.is_stamped_blue(pos),
                "seed {seed}: home cell {pos:?} \
                 unclaimed");
        }
        for &pos in &home.deferred {
            assert!(!guard.is_stamped_blue(pos),
                "seed {seed}: deferred {pos:?} \
                 claimed early");
        }
        assert_eq!(guard.stamped_blue_len(),
            home.cells.len(), "seed {seed}");
        pinned = true;
        break;
    }
    assert!(pinned,
        "no seed placed a home snow-cap blob with \
         deferred spill; both-buckets replay unpinned");
}

/// Pin (audit slice): the counts snapshot is
/// stored state, not a view recomputed from the
/// buckets. A hand-built report that never went
/// through the sole counting owner carries the
/// DEFAULT snapshot (`placed == false`, every
/// bucket zero, attempted zero) however full its
/// buckets are, and report equality tells that
/// stale report apart from an identical-buckets
/// refreshed one -- a `counts()` that recounted
/// on read, or a report equality ignoring the
/// snapshot, would conflate them. After a
/// refresh the snapshot stays frozen under
/// bucket/`placed` mutation until the owner
/// refreshes AGAIN, when it must pick up exactly
/// the new sizes and flag (no stale field, no
/// accumulation from the previous snapshot), and
/// a further refresh with no mutation is a
/// no-op. The frozen-after-return pins above
/// never re-refresh, so a refresh that only
/// worked once, or merged into the old snapshot,
/// would pass them.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn report_counts_snapshot_stale_until_rerefresh() {
    let stale = BlueIceStampReport {
        placed: true,
        cells: vec![[1, 62, 1]],
        already_blue: vec![[2, 62, 2], [3, 62, 3]],
        protected: vec![
            [4, 62, 4], [5, 62, 5], [6, 62, 6],
        ],
        clipped: vec![
            [16, 62, 1], [17, 62, 2], [18, 62, 3],
            [19, 62, 4], [20, 62, 5],
        ],
        deferred: vec![
            [16, 62, 1], [17, 62, 2], [18, 62, 3],
            [19, 62, 4],
        ],
        ..Default::default()
    };
    // Never refreshed: default snapshot despite
    // placed=true and 1/2/3/5/4 buckets.
    assert_eq!(stale.counts(),
        BlueIceStampReportCounts::default());
    assert_eq!(stale.counts().attempted_cells(), 0);
    assert_eq!(stale.clone(), stale);

    let want = BlueIceStampReportCounts {
        placed: true,
        cells: 1,
        already_blue: 2,
        protected: 3,
        clipped: 5,
        deferred: 4,
    };
    let mut report = stale.clone().with_refreshed_counts();
    assert_eq!(report.counts(), want);
    assert_eq!(report.counts().attempted_cells(), 11);
    // Same buckets and flag, different snapshot:
    // not equal reports.
    assert_eq!(report.cells, stale.cells);
    assert_eq!(report.deferred, stale.deferred);
    assert_ne!(report, stale);

    // Mutation alone does not move the snapshot.
    report.placed = false;
    report.cells.push([7, 62, 7]);
    report.deferred.clear();
    assert_eq!(report.counts(), want,
        "counts() recounted before re-refresh");

    // Re-refresh picks up exactly the new state:
    // placed flipped, cells 1 -> 2, deferred
    // 4 -> 0, untouched buckets unchanged, and
    // attempted 2+2+3+5 = 12 (not 11 + anything).
    let refreshed = report.with_refreshed_counts();
    let want2 = BlueIceStampReportCounts {
        placed: false,
        cells: 2,
        already_blue: 2,
        protected: 3,
        clipped: 5,
        deferred: 0,
    };
    assert_eq!(refreshed.counts(), want2);
    assert_eq!(refreshed.counts().attempted_cells(), 12);
    assert_ne!(refreshed, stale);
    // Refreshing again with no mutation: no-op,
    // snapshot and whole report unchanged.
    assert_eq!(refreshed.clone().with_refreshed_counts(),
               refreshed);
}

/// Regression (report slice): only the fresh `cells`
/// bucket stamps. Suppressed cells in
/// `already_blue` / `protected` / `clipped` /
/// `deferred` must never reach the stamp loop even
/// when they lie inside the target chunk — stamping
/// a protected snow cap or an already-blue cell
/// through this last checkpoint would undo the
/// guard's suppression. A position present in both
/// `cells` and a suppression bucket stamps exactly
/// once (the fresh entry), and a placed report with
/// empty `cells` but full buckets stamps nothing.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn local_stamp_cells_only_fresh_bucket_stamps() {
    let report = BlueIceStampReport {
        placed: true,
        cells: vec![[1, 62, 1], [2, 62, 2]],
        already_blue: vec![[3, 62, 3], [1, 62, 1]],
        protected: vec![[4, 62, 4]],
        clipped: vec![[5, 62, 5]],
        deferred: vec![[6, 62, 6], [2, 62, 2]],
        ..Default::default()
    };
    assert_eq!(report.local_stamp_cells(0, 0),
               vec![(1, 62, 1), (2, 62, 2)]);
    let suppressed_only = BlueIceStampReport {
        placed: true,
        cells: Vec::new(),
        already_blue: vec![[3, 62, 3]],
        protected: vec![[4, 62, 4]],
        clipped: vec![[5, 62, 5]],
        deferred: vec![[6, 62, 6]],
        ..Default::default()
    };
    assert!(suppressed_only
        .local_stamp_cells(0, 0)
        .is_empty());
}

/// Regression (report slice): `local_stamp_cells` is
/// the production stamp loop's only input, so it must
/// itself enforce stamp-once and no-partial-blob — a
/// gate-rejected report carrying cells stamps nothing,
/// and duplicate cells in a placed report stamp once
/// (first occurrence wins, order preserved), while
/// distinct in-chunk cells still convert normally.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn local_stamp_cells_rejected_report_and_duplicates_stamp_nothing_twice() {
    let rejected = BlueIceStampReport {
        placed: false,
        cells: vec![[1, 62, 1], [2, 62, 2]],
        ..Default::default()
    };
    assert!(rejected.local_stamp_cells(0, 0).is_empty());
    let placed = BlueIceStampReport {
        placed: true,
        // Descending first-occurrence order: a
        // sorting dedup would return [(1, ..),
        // (2, ..)] and a last-occurrence dedup
        // would too, so only first-occurrence
        // order preservation passes.
        cells: vec![
            [2, 62, 2], [1, 62, 1], [2, 62, 2],
            [1, 62, 1], [2, 62, 2],
        ],
        ..Default::default()
    };
    assert_eq!(placed.local_stamp_cells(0, 0),
               vec![(2, 62, 2), (1, 62, 1)]);
}

/// Regression (report slice): a border blob's
/// `deferred` cells merged from two home reports
/// carry duplicates, and replaying that merged list
/// into the owning neighbour chunk must stamp each
/// cell once, in that chunk only. The home report
/// itself never stamps its `deferred` bucket (not
/// even when asked for the neighbour chunk — the
/// canonical replay re-derives fresh `cells`), a
/// replay aimed back at the home chunk stamps
/// nothing instead of wrapping, and a gate-rejected
/// replay of the same deferred list stamps nothing.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn local_stamp_cells_deferred_replay_duplicates_stamp_once_in_neighbour_only() {
    let home = BlueIceStampReport {
        placed: true,
        cells: vec![[15, 62, 1]],
        clipped: vec![[16, 62, 1], [17, 62, 2]],
        deferred: vec![
            [16, 62, 1], [17, 62, 2], [16, 62, 1],
        ],
        ..Default::default()
    };
    assert_eq!(home.local_stamp_cells(0, 0),
               vec![(15, 62, 1)]);
    assert!(home.local_stamp_cells(1, 0).is_empty());

    let replay = BlueIceStampReport {
        placed: true,
        cells: home.deferred.clone(),
        deferred: home.deferred.clone(),
        ..Default::default()
    };
    assert_eq!(replay.local_stamp_cells(1, 0),
               vec![(0, 62, 1), (1, 62, 2)]);
    assert!(replay.local_stamp_cells(0, 0).is_empty());

    let rejected_replay = BlueIceStampReport {
        placed: false,
        cells: home.deferred.clone(),
        deferred: home.deferred.clone(),
        ..Default::default()
    };
    assert!(rejected_replay
        .local_stamp_cells(1, 0)
        .is_empty());
}

/// Regression (guard slice): duplicates inside one
/// `claim_stamped_blue` batch dedupe first-write-wins
/// like every other claim batch — a repeat must not
/// rewrite `prior` to blue ice, or `release_stamped`
/// leaves a phantom blue cell (fresh position) / loses
/// the packed-ice seeding neighbour it should restore.
/// A repeat in a SEPARATE later call is a real second
/// claim and keeps the blue provenance on release.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn claim_stamped_blue_duplicate_in_batch_keeps_prior() {
    let mut guard = BlueIceStampGuard::new();
    guard.claim_stamped_blue([[4, 62, 0], [4, 62, 0]]);
    assert_eq!(guard.release_stamped([[4, 62, 0]]), 1);
    assert_eq!(guard.block_at(4, 62, 0), None);
    assert!(!guard.is_stamped_blue([4, 62, 0]));

    let mut guard = BlueIceStampGuard::new();
    guard.claim_stamped_cells(
        [([5, 62, 0], "minecraft:packed_ice")]);
    guard.claim_stamped_blue([[5, 62, 0], [5, 62, 0]]);
    assert_eq!(guard.release_stamped([[5, 62, 0]]), 1);
    assert_eq!(guard.block_at(5, 62, 0),
               Some(BlueIceBlock::PackedIce));

    let mut guard = BlueIceStampGuard::new();
    guard.claim_stamped_blue([[6, 62, 0]]);
    guard.claim_stamped_blue([[6, 62, 0]]);
    assert_eq!(guard.release_stamped([[6, 62, 0]]), 1);
    assert_eq!(guard.block_at(6, 62, 0),
               Some(BlueIceBlock::BlueIce));
}

/// Regression (guard slice): provenance is per stamp
/// generation, not per position forever. Blue claimed
/// over packed ice, carved back to water by a later
/// claim, then claimed blue again must release to the
/// CARVE (water) — the classification immediately
/// before the second stamp — never resurrect the
/// packed ice from the first generation. A stale
/// `prior` surviving the carve would do exactly that.
/// Both re-blue paths are pinned: `claim_stamped_blue`
/// and a blue entry through `claim_stamped_cells`.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn reblue_after_carve_releases_to_carve_not_stale_prior() {
    // Re-blue via claim_stamped_blue.
    let mut guard = BlueIceStampGuard::new();
    guard.claim_stamped_cells(
        [([7, 62, 0], "minecraft:packed_ice")]);
    guard.claim_stamped_blue([[7, 62, 0]]);
    guard.claim_stamped_cells(
        [([7, 62, 0], "minecraft:water")]);
    assert!(!guard.is_stamped_blue([7, 62, 0]));
    assert_eq!(guard.block_at(7, 62, 0),
               Some(BlueIceBlock::Water));
    guard.claim_stamped_blue([[7, 62, 0]]);
    assert!(guard.is_stamped_blue([7, 62, 0]));
    assert_eq!(guard.release_stamped([[7, 62, 0]]), 1);
    assert_eq!(guard.block_at(7, 62, 0),
               Some(BlueIceBlock::Water));
    assert!(!guard.is_stamped_blue([7, 62, 0]));

    // Re-blue via a blue claim_stamped_cells entry,
    // carved to air this time.
    let mut guard = BlueIceStampGuard::new();
    guard.claim_stamped_cells(
        [([8, 62, 0], "minecraft:packed_ice")]);
    guard.claim_stamped_cells(
        [([8, 62, 0], "minecraft:blue_ice")]);
    guard.claim_stamped_cells(
        [([8, 62, 0], "minecraft:air")]);
    assert!(!guard.is_stamped_blue([8, 62, 0]));
    guard.claim_stamped_cells(
        [([8, 62, 0], "minecraft:blue_ice")]);
    assert!(guard.is_stamped_blue([8, 62, 0]));
    assert_eq!(guard.release_stamped([[8, 62, 0]]), 1);
    assert_eq!(guard.block_at(8, 62, 0),
               Some(BlueIceBlock::Air));
    assert!(!guard.is_stamped_blue([8, 62, 0]));
}

/// Regression (guard slice): `claim_iceberg` is NOT a
/// first-write-wins claim batch like
/// `claim_stamped_cells` / `claim_stamped_blue`. An
/// `IcebergOutcome` is an ordered write list (body
/// writes, then carve/smooth writes over them), and
/// `stamp_report` resolves it last-write-wins before
/// the guard sees it — so the guard must claim the
/// FINAL classification per position, count distinct
/// positions once, and never let an intermediate
/// write leak into stamped-blue / `prior` state.
/// Pinning the first write instead would seed from
/// packed ice a snow cap overwrote, withhold a blue
/// cell the carve already removed, and resurrect
/// intermediate water on release.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn claim_iceberg_claims_final_write_not_first() {
    fn outcome(
        writes: &[([i32; 3], &'static str)],
    ) -> crate::live48::iceberg::IcebergOutcome {
        crate::live48::iceberg::IcebergOutcome {
            placed: true,
            cells: writes
                .iter()
                .map(|(pos, name)| {
                    crate::live48::iceberg::IcebergCell {
                        pos: (pos[0], pos[1], pos[2]),
                        name,
                    }
                })
                .collect(),
        }
    }

    // Packed body overwritten by a snow cap in the
    // same outcome: protected Other, not a seeding
    // packed neighbour.
    let mut guard = BlueIceStampGuard::new();
    assert_eq!(guard.claim_iceberg(&outcome(&[
        ([1, 62, 0], "minecraft:packed_ice"),
        ([1, 62, 0], "minecraft:snow"),
    ])), 1);
    assert_eq!(guard.block_at(1, 62, 0),
               Some(BlueIceBlock::Other));
    assert!(!guard.is_stamped_blue([1, 62, 0]));

    // Blue body carved back to water in the same
    // outcome: replaceable water, never stamped, and
    // a stale release cannot resurrect the blue.
    let mut guard = BlueIceStampGuard::new();
    assert_eq!(guard.claim_iceberg(&outcome(&[
        ([2, 62, 0], "minecraft:blue_ice"),
        ([2, 62, 0], "minecraft:water"),
    ])), 1);
    assert_eq!(guard.block_at(2, 62, 0),
               Some(BlueIceBlock::Water));
    assert!(!guard.is_stamped_blue([2, 62, 0]));
    assert_eq!(guard.release_stamped([[2, 62, 0]]), 0);
    assert_eq!(guard.block_at(2, 62, 0),
               Some(BlueIceBlock::Water));

    // Water overwritten by blue in the same outcome:
    // stamped blue whose `prior` is the pre-outcome
    // nothing — the intermediate water was never a
    // claimed state, so release removes the cell
    // instead of resurrecting that water.
    let mut guard = BlueIceStampGuard::new();
    assert_eq!(guard.claim_iceberg(&outcome(&[
        ([3, 62, 0], "minecraft:water"),
        ([3, 62, 0], "minecraft:blue_ice"),
    ])), 1);
    assert_eq!(guard.block_at(3, 62, 0),
               Some(BlueIceBlock::BlueIce));
    assert!(guard.is_stamped_blue([3, 62, 0]));
    assert_eq!(guard.release_stamped([[3, 62, 0]]), 1);
    assert_eq!(guard.block_at(3, 62, 0), None);
}

#[derive(Clone, Debug, Default)]
pub(crate) struct BlueIceStampGuard {
    /// Claimed iceberg overlay, classified for Horizon's
    /// gates. A later separate claim overwrites an
    /// earlier one at a position, matching stamp order;
    /// duplicates inside one claim batch dedupe
    /// first-write-wins (see `claim_stamped_cells`).
    iceberg: HashMap<[i32; 3], BlueIceBlock>,
    /// Positions already blue ice: iceberg-blue body
    /// cells plus every cell `filter_new_report` returned.
    stamped_blue: HashSet<[i32; 3]>,
    /// Pre-claim iceberg classification of each stamped
    /// position (`None` = unclaimed), so
    /// `release_stamped` can roll a cell the caller
    /// failed to stamp back to exactly what it was.
    prior: HashMap<[i32; 3], Option<BlueIceBlock>>,
    /// Positions whose release rolled back to real
    /// iceberg blue (`prior == BlueIce`): the blue
    /// landed independently of the released stamp, so
    /// a duplicate deferred/replay landing claim must
    /// not re-arm `stamped_blue`/`prior` — otherwise a
    /// duplicate release counts (and rolls back) again
    /// instead of being the no-op it is for every
    /// other released cell. Cleared by any non-blue
    /// claim over the position (a real later stamp).
    landed_blue: HashSet<[i32; 3]>,
    /// Cells each placed `blue_ice_stamp_report`
    /// attempt actually stamped, keyed by that
    /// attempt's origin. Replaying the same origin
    /// on this guard (the owning neighbour chunk
    /// landing `deferred` cells) must recompute the
    /// original blob: presented as-is, the home
    /// stamp's blue origin / below-origin / packed
    /// neighbour fail Horizon's water and packed
    /// gates, so the replay placed nothing and no
    /// deferred cell ever landed. On a same-origin
    /// replay exactly these cells therefore read as
    /// their pre-stamp classification (`prior`, or
    /// base terrain when unclaimed) to Horizon,
    /// while the partition still withholds them as
    /// `already_blue` and only not-yet-landed cells
    /// come back fresh. Cells stamped by any other
    /// path (iceberg claims, `filter_new_report`)
    /// are not recorded and keep reading blue, so
    /// existing-blue adjacency is unchanged. A
    /// release or a non-blue claim removes the cell
    /// (it did not / no longer lands as this
    /// attempt's stamp); `reset` forgets all.
    report_stamped:
        HashMap<[i32; 3], HashSet<[i32; 3]>>,
}

impl BlueIceStampGuard {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Claim one iceberg outcome's final cells. The
    /// outcome is an ordered write list, so routing it
    /// through `IcebergStampGuard::stamp_report`
    /// resolves repeated positions LAST-write-wins
    /// (carve/smooth writes over body writes) before
    /// the guard sees them — unlike a
    /// `claim_stamped_cells` snapshot batch, whose
    /// duplicates dedupe first-write-wins. Only the
    /// final classification per position is claimed;
    /// intermediate writes never touch stamped-blue
    /// or `prior` state.
    /// Packed-ice body cells become seeding neighbours
    /// for later attempts; blue-ice body cells are also
    /// marked already-stamped so a blob never re-emits
    /// them; snow / snow-layer cells become protected
    /// `Other` at every position, origin included
    /// (growth never overwrites a snow cap); carve
    /// air/water stays replaceable.
    /// Returns how many final cells were claimed. An
    /// unplaced outcome (`placed == false`) claims
    /// nothing and returns 0, whatever cells it carries:
    /// the ledger must never describe an iceberg the
    /// caller did not stamp.
    #[cfg(all(test, feature = "g1-tests"))]
    fn claim_iceberg(
        &mut self,
        outcome: &crate::live48::iceberg::IcebergOutcome,
    ) -> usize {
        if !outcome.placed {
            return 0;
        }
        // Route through `stamp_report`, never bare
        // `final_cells` (private to `iceberg.rs`; its
        // header requires callers to stamp only
        // `stamp_report(..).cells`). A fresh iceberg
        // guard has claimed nothing, so every final
        // cell is `StampNew` and `report.cells` is
        // exactly the last-write-wins final set — the
        // same cells, count, and order this helper
        // claimed via `final_cells`, including on
        // repeated calls: cross-call state lives in
        // this blue guard, not the throwaway ledger.
        let cells =
            crate::live48::iceberg::IcebergStampGuard::new()
                .stamp_report(outcome)
                .cells;
        let mut seen = HashSet::new();
        for cell in cells {
            let pos = [cell.pos.0, cell.pos.1, cell.pos.2];
            // `stamp_report` already resolved repeated
            // positions last-write-wins, so `seen`
            // only counts distinct final positions
            // (defensively, if that ever changes).
            if seen.insert(pos) {
                self.claim_one(
                    pos,
                    BlueIceBlock::from_bedrock_name(cell.name),
                );
            }
        }
        seen.len()
    }

    /// Claim already-stamped cells by Bedrock name —
    /// the production-iceberg path (pass6): the
    /// material_stage walk's packed_ice/snow iceberg
    /// writes in `Gen::generate` are not an
    /// `IcebergOutcome`, so `claim_iceberg` can never
    /// see them, yet they are exactly the seeding
    /// neighbours and snow caps the guard must know
    /// about. Claim the assembled neighbourhood before
    /// blue-ice attempts; semantics per cell are
    /// `claim_iceberg`'s (blue marks already-stamped,
    /// packed seeds + converts, snow/`Other` is
    /// protected at every position, origin snow cap
    /// included); a later separate claim
    /// overwrites an earlier one at a position,
    /// matching stamp order). Returns how many
    /// DISTINCT positions were claimed. Duplicates
    /// inside this one batch dedupe first-write-wins:
    /// the first classification at a position stands
    /// and later repeats in the same batch are
    /// ignored (not counted, no overwrite, no
    /// stamped-blue/prior side effects) — the batch
    /// is one assembled snapshot, so a repeat is a
    /// duplicate entry, not a later stamp. Only claim
    /// cells that really are in the world: claiming a
    /// snow cap that was never stamped protects a
    /// phantom.
    pub(crate) fn claim_stamped_cells<'a>(
        &mut self,
        cells: impl IntoIterator<Item = ([i32; 3], &'a str)>,
    ) -> usize {
        let mut seen = HashSet::new();
        for (pos, name) in cells {
            // First-write-wins dedupe (above): only
            // the first entry per position claims.
            if seen.insert(pos) {
                self.claim_one(
                    pos,
                    BlueIceBlock::from_bedrock_name(name));
            }
        }
        seen.len()
    }

    fn claim_one(&mut self, pos: [i32; 3], block: BlueIceBlock) {
        if block == BlueIceBlock::BlueIce {
            if self.landed_blue.contains(&pos) {
                // Duplicate deferred/replay landing of
                // blue that already survived a release:
                // keep it classified blue, but do not
                // re-arm stamped/prior, so a duplicate
                // release stays a no-op (see field doc).
            } else if self.stamped_blue.insert(pos) {
                self.prior.insert(
                    pos, self.iceberg.get(&pos).copied());
            } else {
                // Already stamped blue by an earlier
                // attempt, and now an iceberg-blue cell
                // is claimed over it too: the iceberg
                // stamp is real even if the blue-ice
                // stamp is later released as clipped, so
                // release must roll back to blue ice,
                // not to the pre-stamp classification.
                self.prior.insert(
                    pos, Some(BlueIceBlock::BlueIce));
            }
        } else {
            // A later iceberg carving over an earlier
            // blue cell un-stamps it: the ledger must
            // track what is actually in the world.
            self.stamped_blue.remove(&pos);
            self.prior.remove(&pos);
            self.landed_blue.remove(&pos);
            self.forget_report_stamped(pos);
        }
        self.iceberg.insert(pos, block);
    }

    /// Mark positions the caller has already stamped as
    /// blue ice through some other path (an earlier
    /// pass, a restored overlay), so they are neither
    /// re-emitted nor invisible to growth adjacency.
    /// Duplicates inside this one batch dedupe
    /// first-write-wins (as in `claim_stamped_cells`):
    /// a repeat is a duplicate entry, not a later
    /// stamp, so it must not rewrite `prior` to blue
    /// ice — otherwise `release_stamped` would leave
    /// a phantom blue cell / lose the packed-ice
    /// neighbour. A repeat in a separate later call
    /// still counts as a real second claim below.
    #[cfg(all(test, feature = "g1-tests"))]
    fn claim_stamped_blue(
        &mut self,
        cells: impl IntoIterator<Item = [i32; 3]>,
    ) {
        let mut seen = HashSet::new();
        for pos in cells {
            if !seen.insert(pos) {
                continue;
            }
            if self.landed_blue.contains(&pos) {
                // Duplicate landing of blue that already
                // survived a release: same no-re-arm rule
                // as `claim_one`.
                continue;
            }
            if self.stamped_blue.insert(pos) {
                self.prior.insert(
                    pos, self.iceberg.get(&pos).copied());
            } else {
                // Already stamped blue (e.g. an iceberg
                // body claimed first, whose pre-claim
                // classification was nothing) and now
                // asserted stamped again: this claim is
                // real even if the earlier stamp is
                // released as clipped, so release must
                // roll back to blue ice, not to nothing
                // — same provenance rule as `claim_one`.
                self.prior.insert(
                    pos, Some(BlueIceBlock::BlueIce));
            }
            self.iceberg.insert(pos, BlueIceBlock::BlueIce);
        }
    }

    /// Drop `pos` from every attempt's
    /// `report_stamped` set: it no longer lands as
    /// that attempt's stamp, so a same-origin replay
    /// must not present it as pre-stamp terrain.
    fn forget_report_stamped(&mut self, pos: [i32; 3]) {
        for stamped in self.report_stamped.values_mut() {
            stamped.remove(&pos);
        }
    }

    /// Roll back stamped-blue claims for cells the
    /// caller did NOT actually stamp (clipped by
    /// decoration bounds, stamp failed): each released
    /// position returns to its pre-claim classification,
    /// so packed ice seeds again and no phantom blue
    /// cell feeds growth adjacency. Positions that were
    /// not stamped are ignored. Returns how many were
    /// released. Releasing a cell that really is blue
    /// ice in the world is a caller bug — the next
    /// attempt may re-emit it.
    fn release_stamped(
        &mut self,
        cells: impl IntoIterator<Item = [i32; 3]>,
    ) -> usize {
        let mut released = 0;
        // Duplicate positions in one batch release
        // once: dedupe explicitly instead of relying
        // only on the stamped-set removal below, so a
        // doubled entry can never count or roll back
        // a second time (mixed priors included).
        let mut seen = HashSet::new();
        for pos in cells {
            if !seen.insert(pos) {
                continue;
            }
            if !self.stamped_blue.remove(&pos) {
                continue;
            }
            // This release owns the `landed_blue`
            // transition: clear any landed mark up
            // front and let only a `BlueIce` prior
            // below re-insert it. A stale mark must
            // never survive a release to a non-blue
            // prior / nothing, or it would keep
            // withholding the restored cell as
            // already-blue and block a later genuine
            // stamp from re-arming stamped/prior.
            self.landed_blue.remove(&pos);
            self.forget_report_stamped(pos);
            released += 1;
            match self.prior.remove(&pos) {
                // Restore the pre-claim classification,
                // blue ice included: a cell claimed
                // blue over an iceberg-blue body (or
                // re-claimed blue by a later iceberg)
                // really is blue ice in the world, so
                // releasing the blue-ice stamp must keep
                // it classified (and `preview_new` keeps
                // withholding it as already-blue) rather
                // than resurrecting packed ice / nothing.
                Some(Some(block)) => {
                    if block == BlueIceBlock::BlueIce {
                        self.landed_blue.insert(pos);
                    }
                    self.iceberg.insert(pos, block);
                }
                _ => {
                    self.iceberg.remove(&pos);
                }
            }
        }
        released
    }

    /// Forget every claim. The only sanctioned reuse of
    /// a guard across chunk decoration passes; a fresh
    /// guard per pass is still preferred, and resetting
    /// mid-pass re-opens double-stamping.
    #[cfg(all(test, feature = "g1-tests"))]
    fn reset(&mut self) {
        self.iceberg.clear();
        self.stamped_blue.clear();
        self.prior.clear();
        self.landed_blue.clear();
        self.report_stamped.clear();
    }

    /// Whether nothing is claimed yet.
    #[cfg(all(test, feature = "g1-tests"))]
    fn is_empty(&self) -> bool {
        self.iceberg.is_empty()
            && self.stamped_blue.is_empty()
            && self.landed_blue.is_empty()
    }

    /// How many positions carry a claimed classification.
    #[cfg(all(test, feature = "g1-tests"))]
    fn claimed_len(&self) -> usize {
        self.iceberg.len()
    }

    /// Classification of a claimed cell, if any: stamped
    /// or landed blue ice first (landed blue is
    /// already-blue even if the iceberg entry diverged,
    /// matching `preview_new`'s withholding), then the
    /// iceberg overlay.
    fn block_at(
        &self,
        x: i32,
        y: i32,
        z: i32,
    ) -> Option<BlueIceBlock> {
        let pos = [x, y, z];
        if self.stamped_blue.contains(&pos)
            || self.landed_blue.contains(&pos)
        {
            return Some(BlueIceBlock::BlueIce);
        }
        self.iceberg.get(&pos).copied()
    }

    /// Whether `pos` is already blue ice and must not
    /// be stamped again.
    #[cfg(all(test, feature = "g1-tests"))]
    fn is_stamped_blue(&self, pos: [i32; 3]) -> bool {
        self.stamped_blue.contains(&pos)
    }

    /// How many blue-ice positions are claimed so far.
    #[cfg(all(test, feature = "g1-tests"))]
    fn stamped_blue_len(&self) -> usize {
        self.stamped_blue.len()
    }

    /// Classify closure for `blue_ice_cells`: claimed
    /// iceberg / stamped cells answer first, everything
    /// else falls through to the caller's terrain.
    /// (`blue_ice_stamp_report` builds the same
    /// snapshot inline, plus the same-origin replay
    /// override; this stays for the guard pin below.)
    #[cfg(all(test, feature = "g1-tests"))]
    fn classify<'a, F>(
        &'a self,
        mut base: F,
    ) -> impl FnMut(i32, i32, i32) -> BlueIceBlock + 'a
    where
        F: FnMut(i32, i32, i32) -> BlueIceBlock + 'a,
    {
        move |x, y, z| {
            self.block_at(x, y, z)
                .unwrap_or_else(|| base(x, y, z))
        }
    }

    /// The stamp split for one outcome WITHOUT claiming
    /// anything: previewing twice yields the same
    /// report, and a later `filter_new_report` still
    /// returns
    /// the fresh cells. For callers that must inspect
    /// (bounds-clip, budget) before committing; whoever
    /// stamps the previewed cells must then
    /// `claim_stamped_blue` exactly the cells that
    /// landed, or the double-stamp guard is void.
    fn preview_new(
        &self,
        outcome: &BlueIceOutcome,
    ) -> BlueIceStampReport {
        let mut report = BlueIceStampReport {
            placed: outcome.placed,
            ..Default::default()
        };
        if !outcome.placed {
            // Gate rejection (or a vendored error): no
            // partial blob is ever stamp-ready.
            report.refresh_counts();
            return report;
        }
        for pos in outcome.final_cells() {
            match self.iceberg.get(&pos) {
                // Landed blue (survived a release) is
                // already-blue by itself, even if the
                // iceberg entry ever diverges: emitting
                // it fresh would re-arm stamped/prior
                // and make a duplicate release count.
                _ if self.stamped_blue.contains(&pos)
                    || self.landed_blue.contains(&pos) =>
                {
                    report.already_blue.push(pos);
                }
                Some(BlueIceBlock::BlueIce) => {
                    report.already_blue.push(pos);
                }
                Some(BlueIceBlock::Other) => {
                    report.protected.push(pos);
                }
                _ => report.cells.push(pos),
            }
        }
        report.refresh_counts();
        report
    }

    /// `preview_new` plus the claim: fresh cells are
    /// claimed as stamped before returning, so a repeat
    /// call reports them under `already_blue` and
    /// returns no fresh cell twice. Cells the caller
    /// then fails to stamp must go through
    /// `release_stamped`.
    #[cfg(all(test, feature = "g1-tests"))]
    fn filter_new_report(
        &mut self,
        outcome: &BlueIceOutcome,
    ) -> BlueIceStampReport {
        let report = self.preview_new(outcome);
        for &pos in &report.cells {
            if self.landed_blue.contains(&pos) {
                // Same no-re-arm rule as `claim_one`:
                // preview withholds landed blue, so
                // this is defence in depth against a
                // duplicate release counting again.
                continue;
            }
            if self.stamped_blue.insert(pos) {
                self.prior.insert(
                    pos, self.iceberg.get(&pos).copied());
            }
            self.iceberg.insert(pos, BlueIceBlock::BlueIce);
        }
        report
    }

}

/// Regression (claim/classify slice): releasing a
/// clipped blue-ice stamp that landed over a real
/// iceberg-blue cell restores `BlueIce`, and the
/// release is idempotent — a duplicate position in
/// the same release batch, or a second release call,
/// must neither count again nor delete the landed
/// iceberg blue from the ledger (it stays classified
/// blue, so `preview_new` keeps withholding it).
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn release_over_iceberg_blue_is_idempotent() {
    let mut guard = BlueIceStampGuard::new();
    guard.claim_stamped_cells(
        [([2, 62, 0], "minecraft:packed_ice")]);
    let outcome = BlueIceOutcome {
        placed: true,
        cells: vec![[2, 62, 0]],
    };
    assert_eq!(guard.filter_new_report(&outcome).cells,
               vec![[2, 62, 0]]);
    // Later iceberg-blue claim over the same cell:
    // that blue really is in the world.
    guard.claim_stamped_cells(
        [([2, 62, 0], "minecraft:blue_ice")]);
    // Duplicate release counts once; repeat release
    // is a no-op and keeps the iceberg blue.
    assert_eq!(guard.release_stamped(
        [[2, 62, 0], [2, 62, 0]]), 1);
    assert_eq!(guard.release_stamped([[2, 62, 0]]), 0);
    assert_eq!(guard.block_at(2, 62, 0),
               Some(BlueIceBlock::BlueIce));
    let report = guard.preview_new(&outcome);
    assert!(report.cells.is_empty());
    assert_eq!(report.already_blue, vec![[2, 62, 0]]);
}

/// Pin (guard slice): releasing a cell that was
/// never claimed is a pure no-op, not a count and
/// not a ledger entry. On a fresh guard, a batch
/// of never-claimed cells (with duplicates) and a
/// repeat call both count 0, the guard stays
/// empty, and `preview_new` still sees the cells
/// fresh -- no phantom already-blue / protected
/// mark, and no phantom `prior` / `landed_blue`
/// that would stop a later real claim of the same
/// cell from stamping and releasing normally.
/// The same holds for cells claimed non-blue
/// (packed ice / snow cap / water) but never
/// stamped blue: release counts 0 and preserves
/// their classification exactly. Mixed with a
/// genuinely stamped cell, only that cell counts.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn release_never_claimed_cell_is_noop() {
    use BlueIceBlock::*;
    let (a, b) = ([30, 62, 0], [31, 62, 0]);
    let mut guard = BlueIceStampGuard::new();
    assert!(guard.is_empty());
    assert_eq!(guard.release_stamped([a, a, b]), 0);
    assert_eq!(guard.release_stamped([b, a]), 0);
    assert!(guard.is_empty());
    assert_eq!(guard.claimed_len(), 0);
    assert_eq!(guard.stamped_blue_len(), 0);
    for pos in [a, b] {
        assert_eq!(guard.block_at(pos[0], pos[1], pos[2]),
                   None, "{pos:?}");
        assert!(!guard.is_stamped_blue(pos), "{pos:?}");
    }
    let outcome = BlueIceOutcome {
        placed: true,
        cells: vec![a, b],
    };
    let report = guard.preview_new(&outcome);
    assert_eq!(report.cells, vec![a, b]);
    assert!(report.already_blue.is_empty());
    assert!(report.protected.is_empty());
    // No phantom state: a later real claim of a
    // previously "released" cell stamps and
    // releases exactly like a fresh cell.
    guard.claim_stamped_blue([a]);
    assert_eq!(guard.stamped_blue_len(), 1);
    assert_eq!(guard.release_stamped([a]), 1);
    assert_eq!(guard.block_at(a[0], a[1], a[2]), None);
    assert!(guard.is_empty());

    // Claimed non-blue, never stamped blue:
    // release preserves every classification.
    let (packed, snow, water, stamped, unknown) = (
        [32, 62, 0], [33, 62, 0], [34, 62, 0],
        [35, 62, 0], [36, 62, 0],
    );
    guard.claim_stamped_cells([
        (packed, "minecraft:packed_ice"),
        (snow, "minecraft:snow"),
        (water, "minecraft:water"),
    ]);
    assert_eq!(guard.release_stamped(
        [packed, snow, water, packed, unknown]), 0);
    assert_eq!(guard.claimed_len(), 3);
    assert_eq!(guard.stamped_blue_len(), 0);
    for (pos, want) in [
        (packed, Some(PackedIce)),
        (snow, Some(Other)),
        (water, Some(Water)),
        (unknown, None),
    ] {
        assert_eq!(guard.block_at(pos[0], pos[1], pos[2]),
                   want, "{pos:?}");
    }
    let report = guard.preview_new(&BlueIceOutcome {
        placed: true,
        cells: vec![packed, snow, water, unknown],
    });
    assert_eq!(report.cells, vec![packed, water, unknown]);
    assert_eq!(report.protected, vec![snow]);
    assert!(report.already_blue.is_empty());

    // Mixed batch: only the genuinely stamped
    // cell counts, however often the
    // never-claimed cell repeats around it.
    guard.claim_stamped_blue([stamped]);
    assert_eq!(guard.release_stamped(
        [unknown, stamped, unknown]), 1);
    assert_eq!(guard.release_stamped(
        [unknown, stamped]), 0);
    assert_eq!(guard.block_at(
        unknown[0], unknown[1], unknown[2]), None);
    assert_eq!(guard.claimed_len(), 3);
    assert_eq!(guard.stamped_blue_len(), 0);
}

/// Regression (guard slice): blue that survived a
/// release over real iceberg blue (`landed_blue`)
/// must not be re-armed by a duplicate landing
/// claim through EITHER claim path --
/// `claim_stamped_blue` or a blue
/// `claim_stamped_cells` entry. Re-arming would
/// make a duplicate release count (and roll back)
/// again instead of staying the no-op every other
/// released cell gets, while `preview_new` keeps
/// withholding the cell as already-blue. Only a
/// real non-blue claim over it (a carve) clears
/// the landed mark: blue claimed after the carve
/// is a genuine new stamp whose release restores
/// the carve. `reset` likewise forgets the mark.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn landed_blue_duplicate_claims_do_not_rearm_release() {
    let outcome = BlueIceOutcome {
        placed: true,
        cells: vec![[12, 62, 0]],
    };
    let mut guard = BlueIceStampGuard::new();
    guard.claim_stamped_cells(
        [([12, 62, 0], "minecraft:packed_ice")]);
    assert_eq!(guard.filter_new_report(&outcome).cells,
               vec![[12, 62, 0]]);
    // Iceberg blue lands over the stamp; releasing
    // the stamp keeps that blue as landed.
    guard.claim_stamped_cells(
        [([12, 62, 0], "minecraft:blue_ice")]);
    assert_eq!(guard.release_stamped([[12, 62, 0]]), 1);
    assert_eq!(guard.stamped_blue_len(), 0);
    assert_eq!(guard.block_at(12, 62, 0),
               Some(BlueIceBlock::BlueIce));
    // Duplicate landing claims, both paths: neither
    // re-arms stamped/prior state.
    guard.claim_stamped_blue([[12, 62, 0]]);
    assert_eq!(guard.claim_stamped_cells(
        [([12, 62, 0], "minecraft:blue_ice")]), 1);
    assert_eq!(guard.stamped_blue_len(), 0);
    assert!(!guard.is_stamped_blue([12, 62, 0]));
    assert_eq!(guard.claimed_len(), 1);
    assert_eq!(guard.release_stamped(
        [[12, 62, 0], [12, 62, 0]]), 0);
    assert_eq!(guard.block_at(12, 62, 0),
               Some(BlueIceBlock::BlueIce));
    let report = guard.preview_new(&outcome);
    assert!(report.cells.is_empty());
    assert_eq!(report.already_blue, vec![[12, 62, 0]]);
    // A carve clears the landed mark; blue claimed
    // after it stamps for real and releases back
    // to the carve, not to landed blue.
    guard.claim_stamped_cells(
        [([12, 62, 0], "minecraft:water")]);
    assert_eq!(guard.preview_new(&outcome).cells,
               vec![[12, 62, 0]]);
    guard.claim_stamped_blue([[12, 62, 0]]);
    assert_eq!(guard.stamped_blue_len(), 1);
    assert_eq!(guard.release_stamped([[12, 62, 0]]), 1);
    assert_eq!(guard.release_stamped([[12, 62, 0]]), 0);
    assert_eq!(guard.block_at(12, 62, 0),
               Some(BlueIceBlock::Water));
    assert_eq!(guard.preview_new(&outcome).cells,
               vec![[12, 62, 0]]);

    // Reset forgets the landed mark too: the same
    // position claimed blue afterwards is a fresh
    // stamp that releases to nothing.
    let mut guard = BlueIceStampGuard::new();
    guard.claim_stamped_blue([[13, 62, 0]]);
    guard.claim_stamped_blue([[13, 62, 0]]);
    assert_eq!(guard.release_stamped([[13, 62, 0]]), 1);
    assert_eq!(guard.block_at(13, 62, 0),
               Some(BlueIceBlock::BlueIce));
    guard.reset();
    assert!(guard.is_empty());
    guard.claim_stamped_blue([[13, 62, 0]]);
    assert_eq!(guard.stamped_blue_len(), 1);
    assert_eq!(guard.release_stamped([[13, 62, 0]]), 1);
    assert_eq!(guard.block_at(13, 62, 0), None);
}

/// Pin (guard slice): duplicate release in one
/// batch dedupes, and the `landed_blue` it creates
/// never re-arms. The first release batch itself
/// carries the landed cell three times yet counts
/// once; duplicate blue re-claims after it -- a
/// doubled `claim_stamped_blue` batch, a
/// blue-first `claim_stamped_cells` batch (the
/// duplicate carve entry is first-write-wins
/// ignored, so it cannot clear the landed mark),
/// a `claim_iceberg` outcome whose FINAL write is
/// blue, and a `filter_new_report` replay -- none
/// re-arm stamped/prior, so a duplicate release
/// batch mixed with a genuinely fresh cell counts
/// only the fresh cell and repeats as a no-op,
/// with the landed cell still already-blue. Only
/// a real carve clears the mark: a
/// `claim_iceberg` outcome whose final write is
/// water (last-write-wins, unlike the claim
/// batch above), after which a doubled blue claim
/// stamps once over the carve and a duplicated
/// release counts once, restoring the carve --
/// never phantom landed blue. A stale landed mark
/// on a stamped cell likewise never survives its
/// release to a non-blue prior.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn duplicate_release_in_batch_landed_blue_never_rearms() {
    fn iceberg(
        writes: &[([i32; 3], &'static str)],
    ) -> crate::live48::iceberg::IcebergOutcome {
        crate::live48::iceberg::IcebergOutcome {
            placed: true,
            cells: writes
                .iter()
                .map(|(pos, name)| {
                    crate::live48::iceberg::IcebergCell {
                        pos: (pos[0], pos[1], pos[2]),
                        name,
                    }
                })
                .collect(),
        }
    }
    let (pos, fresh) = ([40, 62, 0], [41, 62, 0]);
    let mut guard = BlueIceStampGuard::new();
    guard.claim_stamped_cells(
        [(pos, "minecraft:packed_ice")]);
    let outcome = BlueIceOutcome {
        placed: true,
        cells: vec![pos],
    };
    assert_eq!(guard.filter_new_report(&outcome).cells,
               vec![pos]);
    // Real iceberg blue lands over the stamp.
    guard.claim_stamped_cells(
        [(pos, "minecraft:blue_ice")]);
    // In-batch duplicate release counts once and
    // creates the landed mark.
    assert_eq!(guard.release_stamped([pos, pos, pos]), 1);
    assert_eq!(guard.stamped_blue_len(), 0);
    assert_eq!(guard.block_at(40, 62, 0),
               Some(BlueIceBlock::BlueIce));

    // Duplicate blue re-claims, every claim path:
    // none re-arms stamped/prior.
    guard.claim_stamped_blue([pos, pos]);
    assert_eq!(guard.claim_stamped_cells([
        (pos, "minecraft:blue_ice"),
        (pos, "minecraft:water"),
    ]), 1);
    assert_eq!(guard.claim_iceberg(&iceberg(&[
        (pos, "minecraft:water"),
        (pos, "minecraft:blue_ice"),
    ])), 1);
    assert_eq!(guard.stamped_blue_len(), 0);
    assert!(!guard.is_stamped_blue(pos));
    assert_eq!(guard.block_at(40, 62, 0),
               Some(BlueIceBlock::BlueIce));
    // Filter replay stamps only the fresh cell.
    let mixed = BlueIceOutcome {
        placed: true,
        cells: vec![pos, pos, fresh],
    };
    let report = guard.filter_new_report(&mixed);
    assert_eq!(report.cells, vec![fresh]);
    assert_eq!(report.already_blue, vec![pos]);
    assert_eq!(guard.stamped_blue_len(), 1);
    // Duplicate release batch: only fresh counts,
    // landed duplicates are no-ops, repeat is 0.
    assert_eq!(guard.release_stamped(
        [pos, fresh, pos, fresh]), 1);
    assert_eq!(guard.release_stamped([pos, fresh]), 0);
    assert_eq!(guard.stamped_blue_len(), 0);
    assert_eq!(guard.block_at(40, 62, 0),
               Some(BlueIceBlock::BlueIce));
    assert_eq!(guard.block_at(41, 62, 0), None);
    let report = guard.preview_new(&mixed);
    assert_eq!(report.cells, vec![fresh]);
    assert_eq!(report.already_blue, vec![pos]);

    // A final-write carve clears the landed mark;
    // blue after it is a genuine new stamp.
    assert_eq!(guard.claim_iceberg(&iceberg(&[
        (pos, "minecraft:blue_ice"),
        (pos, "minecraft:water"),
    ])), 1);
    assert_eq!(guard.block_at(40, 62, 0),
               Some(BlueIceBlock::Water));
    assert_eq!(guard.preview_new(&outcome).cells,
               vec![pos]);
    guard.claim_stamped_blue([pos, pos]);
    assert_eq!(guard.stamped_blue_len(), 1);
    assert_eq!(guard.release_stamped([pos, pos]), 1);
    assert_eq!(guard.release_stamped([pos]), 0);
    assert_eq!(guard.block_at(40, 62, 0),
               Some(BlueIceBlock::Water));
    assert_eq!(guard.preview_new(&outcome).cells,
               vec![pos]);

    // Stale landed mark on a stamped cell: its
    // release to packed ice clears the mark, so
    // the restored neighbour previews fresh and a
    // later stamp re-arms and releases normally.
    let stale = [42, 62, 0];
    guard.claim_stamped_cells(
        [(stale, "minecraft:packed_ice")]);
    guard.claim_stamped_blue([stale]);
    guard.landed_blue.insert(stale);
    assert_eq!(guard.release_stamped([stale, stale]), 1);
    assert_eq!(guard.block_at(42, 62, 0),
               Some(BlueIceBlock::PackedIce));
    let stale_outcome = BlueIceOutcome {
        placed: true,
        cells: vec![stale],
    };
    assert_eq!(guard.preview_new(&stale_outcome).cells,
               vec![stale]);
    guard.claim_stamped_blue([stale]);
    assert_eq!(guard.stamped_blue_len(), 1);
    assert_eq!(guard.release_stamped([stale, stale]), 1);
    assert_eq!(guard.block_at(42, 62, 0),
               Some(BlueIceBlock::PackedIce));
}

/// Pin (guard slice): double release -- two
/// separate `release_stamped` calls, each
/// carrying the landed cell twice -- dedupes
/// to one count total, and the `landed_blue`
/// mark the first call creates never re-arms
/// across repeated duplicate blue re-claim +
/// release cycles: `stamped_blue` and `prior`
/// stay empty, the mark and the blue
/// classification persist, `preview_new`
/// keeps withholding the cell as already-blue,
/// and every further release counts 0. Only a
/// real carve clears the mark; a genuine stamp
/// after it releases exactly once, and its own
/// double release creates no landed mark.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn double_release_dedupe_landed_blue_never_rearms() {
    let pos = [43, 62, 0];
    let mut guard = BlueIceStampGuard::new();
    guard.claim_stamped_cells(
        [(pos, "minecraft:packed_ice")]);
    let outcome = BlueIceOutcome {
        placed: true,
        cells: vec![pos],
    };
    assert_eq!(guard.filter_new_report(&outcome).cells,
               vec![pos]);
    // Real iceberg blue lands over the stamp, so
    // releasing it creates the landed mark.
    guard.claim_stamped_cells(
        [(pos, "minecraft:blue_ice")]);
    // Double release: duplicates in the first
    // call count once; the second call is 0.
    assert_eq!(guard.release_stamped([pos, pos]), 1);
    assert_eq!(guard.release_stamped([pos, pos]), 0);
    assert!(guard.landed_blue.contains(&pos));
    assert!(guard.stamped_blue.is_empty());
    assert!(guard.prior.is_empty());
    // Repeated duplicate re-claim + release
    // cycles never re-arm stamped/prior state.
    for _ in 0..3 {
        guard.claim_stamped_blue([pos, pos]);
        assert_eq!(guard.claim_stamped_cells([
            (pos, "minecraft:blue_ice"),
            (pos, "minecraft:blue_ice"),
        ]), 1);
        assert_eq!(guard.release_stamped([pos, pos]), 0);
        assert!(guard.landed_blue.contains(&pos));
        assert!(guard.stamped_blue.is_empty());
        assert!(guard.prior.is_empty());
        assert_eq!(guard.block_at(43, 62, 0),
                   Some(BlueIceBlock::BlueIce));
    }
    let report = guard.preview_new(&outcome);
    assert!(report.cells.is_empty());
    assert_eq!(report.already_blue, vec![pos]);
    // A real carve clears the mark; blue after
    // it is a genuine stamp whose double
    // release counts once and lands nothing.
    guard.claim_stamped_cells(
        [(pos, "minecraft:water")]);
    assert!(guard.landed_blue.is_empty());
    guard.claim_stamped_blue([pos]);
    assert_eq!(guard.release_stamped([pos, pos]), 1);
    assert_eq!(guard.release_stamped([pos, pos]), 0);
    assert!(guard.landed_blue.is_empty());
    assert!(guard.stamped_blue.is_empty());
    assert!(guard.prior.is_empty());
    assert_eq!(guard.block_at(43, 62, 0),
               Some(BlueIceBlock::Water));
    assert_eq!(guard.preview_new(&outcome).cells,
               vec![pos]);
}

/// Pin (guard slice): triple duplicate release --
/// three separate `release_stamped` calls, each
/// carrying the landed cell three times -- counts
/// once total, and the `landed_blue` mark the
/// first call creates never re-arms across three
/// cycles of triple-duplicate blue re-claims via
/// every claim path (`claim_stamped_blue`, a
/// blue `claim_stamped_cells` batch, a
/// `claim_iceberg` outcome whose final write is
/// blue, and a `filter_new_report` replay):
/// `stamped_blue` and `prior` stay empty, the
/// mark and blue classification persist,
/// `preview_new` keeps withholding the cell as
/// already-blue, and each cycle's triple release
/// counts 0. Only a real carve clears the mark;
/// a triple-duplicate blue claim after it stamps
/// once over the carve (in-batch repeats must
/// not rewrite `prior` to blue), and its own
/// triple release counts once, restoring the
/// carve, with two further triple releases
/// no-ops creating no landed mark.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn triple_release_dedupe_landed_blue_never_rearms() {
    fn iceberg(
        writes: &[([i32; 3], &'static str)],
    ) -> crate::live48::iceberg::IcebergOutcome {
        crate::live48::iceberg::IcebergOutcome {
            placed: true,
            cells: writes
                .iter()
                .map(|(pos, name)| {
                    crate::live48::iceberg::IcebergCell {
                        pos: (pos[0], pos[1], pos[2]),
                        name,
                    }
                })
                .collect(),
        }
    }
    let pos = [44, 62, 0];
    let mut guard = BlueIceStampGuard::new();
    guard.claim_stamped_cells(
        [(pos, "minecraft:packed_ice")]);
    let outcome = BlueIceOutcome {
        placed: true,
        cells: vec![pos],
    };
    assert_eq!(guard.filter_new_report(&outcome).cells,
               vec![pos]);
    // Real iceberg blue lands over the stamp, so
    // releasing it creates the landed mark.
    guard.claim_stamped_cells(
        [(pos, "minecraft:blue_ice")]);
    // Triple release: three calls, each carrying
    // the cell three times, count once total.
    assert_eq!(guard.release_stamped([pos, pos, pos]), 1);
    assert_eq!(guard.release_stamped([pos, pos, pos]), 0);
    assert_eq!(guard.release_stamped([pos, pos, pos]), 0);
    assert!(guard.landed_blue.contains(&pos));
    assert!(guard.stamped_blue.is_empty());
    assert!(guard.prior.is_empty());
    // Three cycles of triple-duplicate re-claims
    // via every claim path never re-arm state.
    for _ in 0..3 {
        guard.claim_stamped_blue([pos, pos, pos]);
        assert_eq!(guard.claim_stamped_cells([
            (pos, "minecraft:blue_ice"),
            (pos, "minecraft:blue_ice"),
            (pos, "minecraft:blue_ice"),
        ]), 1);
        assert_eq!(guard.claim_iceberg(&iceberg(&[
            (pos, "minecraft:water"),
            (pos, "minecraft:blue_ice"),
            (pos, "minecraft:blue_ice"),
        ])), 1);
        let report = guard.filter_new_report(&outcome);
        assert!(report.cells.is_empty());
        assert_eq!(report.already_blue, vec![pos]);
        assert_eq!(
            guard.release_stamped([pos, pos, pos]), 0);
        assert!(guard.landed_blue.contains(&pos));
        assert!(guard.stamped_blue.is_empty());
        assert!(guard.prior.is_empty());
        assert_eq!(guard.claimed_len(), 1);
        assert_eq!(guard.block_at(44, 62, 0),
                   Some(BlueIceBlock::BlueIce));
    }
    let report = guard.preview_new(&outcome);
    assert!(report.cells.is_empty());
    assert_eq!(report.already_blue, vec![pos]);
    // A real carve clears the mark; a triple-
    // duplicate blue claim after it stamps once
    // over the carve, and its triple release
    // counts once, restoring the carve -- the
    // in-batch repeats never rewrote `prior`.
    guard.claim_stamped_cells(
        [(pos, "minecraft:water")]);
    assert!(guard.landed_blue.is_empty());
    guard.claim_stamped_blue([pos, pos, pos]);
    assert_eq!(guard.stamped_blue_len(), 1);
    assert_eq!(guard.release_stamped([pos, pos, pos]), 1);
    assert_eq!(guard.release_stamped([pos, pos, pos]), 0);
    assert_eq!(guard.release_stamped([pos, pos, pos]), 0);
    assert!(guard.landed_blue.is_empty());
    assert!(guard.stamped_blue.is_empty());
    assert!(guard.prior.is_empty());
    assert_eq!(guard.block_at(44, 62, 0),
               Some(BlueIceBlock::Water));
    assert_eq!(guard.preview_new(&outcome).cells,
               vec![pos]);
}

/// Pin (guard slice): triple release dedupe
/// across a mixed-prior batch, not just the
/// single landed cell above. Seven stamped
/// cells over nothing / packed ice / water /
/// a snow cap (`Other`) / air / ice / landed
/// iceberg blue, plus a never-claimed cell,
/// each appear exactly three times in one
/// interleaved batch (forward, reversed and
/// rotated orders); three separate calls with
/// that batch count the seven distinct cells
/// once total, never 21 or 24. Triple blue
/// re-claims of the landed cell between the
/// first and second calls re-arm nothing, so
/// calls two and three are pure no-ops: every
/// prior restored exactly once, the landed
/// mark set is exactly the landed cell, and
/// only the held-back cell's `prior` remains.
/// Its own triple release then counts once
/// over three calls, leaving `prior` empty.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn triple_release_dedupe_mixed_prior_batch_counts_distinct_once() {
    use BlueIceBlock::*;
    let (none, packed, water, snow, air, ice,
         landed, held, unknown) = (
        [50, 62, 0], [51, 62, 0], [52, 62, 0],
        [53, 62, 0], [54, 62, 0], [55, 62, 0],
        [56, 62, 0], [57, 62, 0], [98, 62, 0],
    );
    let mut guard = BlueIceStampGuard::new();
    assert_eq!(guard.claim_stamped_cells([
        (packed, "minecraft:packed_ice"),
        (water, "minecraft:water"),
        (snow, "minecraft:snow"),
        (air, "minecraft:air"),
        (ice, "minecraft:ice"),
        (landed, "minecraft:packed_ice"),
        (held, "minecraft:packed_ice"),
    ]), 7);
    // Landed: stamp over packed, then real
    // iceberg blue over it, so prior is blue.
    let landed_outcome = BlueIceOutcome {
        placed: true,
        cells: vec![landed],
    };
    assert_eq!(
        guard.filter_new_report(&landed_outcome).cells,
        vec![landed]);
    guard.claim_stamped_cells(
        [(landed, "minecraft:blue_ice")]);
    guard.claim_stamped_blue(
        [none, packed, water, snow, air, ice, held]);
    assert_eq!(guard.stamped_blue_len(), 8);
    assert_eq!(guard.claimed_len(), 8);
    assert_eq!(guard.prior.len(), 8);

    // Each released cell and the unknown cell
    // exactly three times, interleaved three
    // ways; the held cell is absent.
    let cells =
        [none, packed, water, snow, air, ice, landed];
    let mut batch: Vec<[i32; 3]> = cells.to_vec();
    batch.extend(cells.iter().rev().copied());
    batch.extend(
        [landed, air, none, ice, water, snow, packed,
         unknown, unknown, unknown]);
    assert_eq!(batch.len(), 24);
    for pos in cells.iter().chain([&unknown]) {
        assert_eq!(
            batch.iter().filter(|p| *p == pos).count(),
            3, "{pos:?} must appear exactly thrice");
    }
    assert!(!batch.contains(&held));

    // Triple release: three calls, one count.
    assert_eq!(guard.release_stamped(batch.clone()), 7);
    let restored = [
        (none, None), (packed, Some(PackedIce)),
        (water, Some(Water)), (snow, Some(Other)),
        (air, Some(Air)), (ice, Some(Ice)),
        (landed, Some(BlueIce)),
        (held, Some(BlueIce)), (unknown, None),
    ];
    for (pos, want) in restored {
        assert_eq!(guard.block_at(pos[0], pos[1], pos[2]),
                   want, "{pos:?}");
    }
    assert_eq!(guard.stamped_blue_len(), 1);
    assert!(guard.is_stamped_blue(held));
    assert_eq!(guard.claimed_len(), 7);
    assert_eq!(guard.prior.len(), 1);
    assert!(guard.prior.contains_key(&held));
    assert_eq!(guard.landed_blue,
               HashSet::from([landed]));

    // Triple blue re-claims of the landed cell
    // between calls re-arm nothing.
    guard.claim_stamped_blue([landed, landed, landed]);
    assert_eq!(guard.claim_stamped_cells([
        (landed, "minecraft:blue_ice"),
        (landed, "minecraft:blue_ice"),
        (landed, "minecraft:blue_ice"),
    ]), 1);
    assert_eq!(guard.stamped_blue_len(), 1);
    assert_eq!(guard.prior.len(), 1);
    assert_eq!(guard.release_stamped(batch.clone()), 0);
    assert_eq!(guard.release_stamped(batch), 0);
    for (pos, want) in restored {
        assert_eq!(guard.block_at(pos[0], pos[1], pos[2]),
                   want, "replay {pos:?}");
    }
    assert_eq!(guard.stamped_blue_len(), 1);
    assert_eq!(guard.claimed_len(), 7);
    assert_eq!(guard.prior.len(), 1);
    assert_eq!(guard.landed_blue,
               HashSet::from([landed]));

    // Held cell: triple release counts once
    // over three calls, restoring packed ice
    // and emptying `prior`; landed persists.
    assert_eq!(
        guard.release_stamped([held, held, held]), 1);
    assert_eq!(
        guard.release_stamped([held, held, held]), 0);
    assert_eq!(
        guard.release_stamped([held, held, held]), 0);
    assert_eq!(guard.stamped_blue_len(), 0);
    assert!(guard.prior.is_empty());
    assert_eq!(guard.block_at(57, 62, 0),
               Some(PackedIce));
    assert_eq!(guard.landed_blue,
               HashSet::from([landed]));
    let report = guard.preview_new(&BlueIceOutcome {
        placed: true,
        cells: vec![held, snow, none, landed, water,
                    packed, air, ice],
    });
    // `final_cells` sorts and dedups (pinned
    // by `final_cells_snapshot_is_owned_and_repeatable`),
    // so the fresh cells come back in sorted
    // position order, not outcome order.
    assert_eq!(report.cells,
               vec![none, packed, water, air, ice, held]);
    assert_eq!(report.protected, vec![snow]);
    assert_eq!(report.already_blue, vec![landed]);
}

/// Pin (guard slice): duplicate release is
/// idempotent across a MIXED-prior batch, not
/// just one cell at a time. Positions stamped
/// over nothing / packed ice / water / a snow
/// cap (`Other`) / landed iceberg blue, plus
/// one still-stamped cell held back and one
/// never-claimed cell, are released in a batch
/// with interleaved duplicates: the count is
/// the distinct stamped positions (5, never
/// the batch length), each prior is restored
/// exactly once, and replaying the identical
/// batch counts 0 and changes nothing (the
/// landed blue is not deleted, the restored
/// priors are not re-rolled). A later superset
/// batch mixing those duplicates with the
/// held-back cell counts only that cell, and
/// its repeat is likewise a no-op, so
/// `preview_new` then sees the released
/// replaceable cells fresh, the snow cap
/// protected and the landed blue already-blue.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn duplicate_release_mixed_prior_batch_counts_distinct_once() {
    use BlueIceBlock::*;
    let (a, b, c, d, e, f, unknown) = (
        [20, 62, 0], [21, 62, 0], [22, 62, 0],
        [23, 62, 0], [24, 62, 0], [25, 62, 0],
        [99, 62, 0],
    );
    let mut guard = BlueIceStampGuard::new();
    guard.claim_stamped_cells([
        (b, "minecraft:packed_ice"),
        (c, "minecraft:water"),
        (d, "minecraft:snow"),
        (e, "minecraft:packed_ice"),
        (f, "minecraft:packed_ice"),
    ]);
    // E: stamp over packed, then real iceberg
    // blue lands over it, so its prior is blue.
    let e_outcome = BlueIceOutcome {
        placed: true,
        cells: vec![e],
    };
    assert_eq!(guard.filter_new_report(&e_outcome).cells,
               vec![e]);
    guard.claim_stamped_cells(
        [(e, "minecraft:blue_ice")]);
    // A over nothing; B/C/D/F over their claims.
    guard.claim_stamped_blue([a, b, c, d, f]);
    assert_eq!(guard.stamped_blue_len(), 6);
    assert_eq!(guard.claimed_len(), 6);

    // Interleaved duplicates + unknown: distinct
    // stamped A..E count once each; F held back.
    let batch = [b, a, b, unknown, e, c, a, d, e, c];
    assert_eq!(guard.release_stamped(batch), 5);
    let restored = [
        (a, None), (b, Some(PackedIce)),
        (c, Some(Water)), (d, Some(Other)),
        (e, Some(BlueIce)), (f, Some(BlueIce)),
        (unknown, None),
    ];
    for (pos, want) in restored {
        assert_eq!(guard.block_at(pos[0], pos[1], pos[2]),
                   want, "{pos:?}");
    }
    assert_eq!(guard.stamped_blue_len(), 1);
    assert!(guard.is_stamped_blue(f));
    assert_eq!(guard.claimed_len(), 5);

    // Identical replay: counts nothing, and the
    // restored ledger is byte-for-byte the same
    // classification (landed blue survives).
    assert_eq!(guard.release_stamped(batch), 0);
    for (pos, want) in restored {
        assert_eq!(guard.block_at(pos[0], pos[1], pos[2]),
                   want, "replay {pos:?}");
    }
    assert_eq!(guard.stamped_blue_len(), 1);
    assert_eq!(guard.claimed_len(), 5);

    // Superset batch: only the held-back F is
    // new, however often the rest repeat.
    assert_eq!(guard.release_stamped(
        [f, f, a, b, e, unknown, f]), 1);
    assert_eq!(guard.release_stamped(
        [f, a, b, c, d, e, unknown]), 0);
    assert_eq!(guard.stamped_blue_len(), 0);
    assert_eq!(guard.block_at(f[0], f[1], f[2]),
               Some(PackedIce));

    let report = guard.preview_new(&BlueIceOutcome {
        placed: true,
        cells: vec![f, d, a, e, c, b],
    });
    assert_eq!(report.cells, vec![a, b, c, f]);
    assert_eq!(report.protected, vec![d]);
    assert_eq!(report.already_blue, vec![e]);
}

/// Pin (guard slice): duplicate release stays
/// idempotent across the FULL mixed-prior set --
/// air and ice priors included, which the batch
/// pin above does not carry -- and across
/// duplicate blue re-claims landing between the
/// releases. Air/ice/none/packed/water/snow-cap/
/// landed-blue cells release in one interleaved
/// duplicate batch counting distinct positions
/// only; replaying it after blue re-claims via
/// `claim_stamped_cells`, `claim_stamped_blue`
/// and `filter_new_report` still counts nothing
/// for the landed cell (only a genuinely fresh
/// air cell in that filter counts on release),
/// and every prior is restored exactly once.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn duplicate_release_full_mixed_prior_reclaim_between() {
    use BlueIceBlock::*;
    let (air, ice, none, packed, water, snow,
         landed, held, unknown) = (
        [30, 62, 0], [31, 62, 0], [32, 62, 0],
        [33, 62, 0], [34, 62, 0], [35, 62, 0],
        [36, 62, 0], [37, 62, 0], [99, 62, 0],
    );
    let mut guard = BlueIceStampGuard::new();
    assert_eq!(guard.claim_stamped_cells([
        (air, "minecraft:air"),
        (ice, "minecraft:ice"),
        (packed, "minecraft:packed_ice"),
        (water, "minecraft:water"),
        (snow, "minecraft:snow"),
        (landed, "minecraft:packed_ice"),
        (held, "minecraft:packed_ice"),
    ]), 7);
    // Landed: stamp over packed, then real
    // iceberg blue over it, so prior is blue.
    let landed_outcome = BlueIceOutcome {
        placed: true,
        cells: vec![landed],
    };
    assert_eq!(
        guard.filter_new_report(&landed_outcome).cells,
        vec![landed]);
    guard.claim_stamped_cells(
        [(landed, "minecraft:blue_ice")]);
    guard.claim_stamped_blue(
        [air, ice, none, packed, water, snow, held]);
    assert_eq!(guard.stamped_blue_len(), 8);
    assert_eq!(guard.claimed_len(), 8);

    let batch = [ice, air, landed, unknown, water,
                 ice, snow, none, packed, landed, air];
    assert_eq!(guard.release_stamped(batch), 7);
    let restored = [
        (air, Some(Air)), (ice, Some(Ice)),
        (none, None), (packed, Some(PackedIce)),
        (water, Some(Water)), (snow, Some(Other)),
        (landed, Some(BlueIce)),
        (held, Some(BlueIce)), (unknown, None),
    ];
    for (pos, want) in restored {
        assert_eq!(guard.block_at(pos[0], pos[1], pos[2]),
                   want, "{pos:?}");
    }
    assert_eq!(guard.stamped_blue_len(), 1);
    assert!(guard.is_stamped_blue(held));
    assert_eq!(guard.claimed_len(), 7);
    // Identical replay counts and changes nothing.
    assert_eq!(guard.release_stamped(batch), 0);

    // Duplicate blue re-claims between releases
    // must not re-arm the landed cell.
    guard.claim_stamped_cells(
        [(landed, "minecraft:blue_ice")]);
    guard.claim_stamped_blue([landed, landed]);
    assert_eq!(guard.release_stamped(batch), 0);
    assert_eq!(guard.block_at(36, 62, 0), Some(BlueIce));
    assert_eq!(guard.stamped_blue_len(), 1);
    // Filtering landed + a fresh air cell stamps
    // only the air cell; releasing that mixed
    // batch counts only it, however often the
    // landed/unknown duplicates repeat.
    let mixed = BlueIceOutcome {
        placed: true,
        cells: vec![landed, air],
    };
    let report = guard.filter_new_report(&mixed);
    assert_eq!(report.cells, vec![air]);
    assert_eq!(report.already_blue, vec![landed]);
    assert_eq!(guard.stamped_blue_len(), 2);
    assert_eq!(guard.release_stamped(
        [landed, landed, air, air, unknown]), 1);
    assert_eq!(guard.release_stamped(
        [landed, air, unknown]), 0);
    assert_eq!(guard.block_at(30, 62, 0), Some(Air));
    assert_eq!(guard.block_at(36, 62, 0), Some(BlueIce));

    // Held-back cell releases once; full replay
    // of every position is then a no-op.
    assert_eq!(guard.release_stamped([held, held]), 1);
    assert_eq!(guard.release_stamped(
        [air, ice, none, packed, water, snow,
         landed, held, unknown]), 0);
    assert_eq!(guard.stamped_blue_len(), 0);
    assert_eq!(guard.block_at(37, 62, 0),
               Some(PackedIce));
    let report = guard.preview_new(&BlueIceOutcome {
        placed: true,
        cells: vec![air, ice, none, packed, water,
                    snow, landed, held],
    });
    assert_eq!(report.cells,
               vec![air, ice, none, packed, water, held]);
    assert_eq!(report.protected, vec![snow]);
    assert_eq!(report.already_blue, vec![landed]);
}

/// Regression (guard slice): a later iceberg carve
/// (air/water) claimed over a stamped blue cell
/// un-stamps it — ledger tracks the real world, so
/// the cell is fresh again in `preview_new`, not
/// withheld as already-blue, and a stale release
/// cannot resurrect it. Also pins `classify`:
/// claimed cells answer from the ledger without
/// consulting base terrain; unclaimed cells consult
/// base exactly once per read. `reset` forgets all.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn carve_over_blue_unstamps_and_classify_short_circuits() {
    let mut guard = BlueIceStampGuard::new();
    assert!(guard.is_empty());
    let outcome = BlueIceOutcome {
        placed: true,
        cells: vec![[3, 62, 0]],
    };
    assert_eq!(guard.filter_new_report(&outcome).cells,
               vec![[3, 62, 0]]);
    assert_eq!(guard.stamped_blue_len(), 1);
    // Iceberg carves the blue cell back to water.
    guard.claim_stamped_cells(
        [([3, 62, 0], "minecraft:water")]);
    assert_eq!(guard.stamped_blue_len(), 0);
    assert_eq!(guard.block_at(3, 62, 0),
               Some(BlueIceBlock::Water));
    // Fresh again, and stale release is a no-op.
    assert_eq!(guard.preview_new(&outcome).cells,
               vec![[3, 62, 0]]);
    assert_eq!(guard.release_stamped([[3, 62, 0]]), 0);
    assert_eq!(guard.block_at(3, 62, 0),
               Some(BlueIceBlock::Water));
    // classify: claimed short-circuits base.
    let base_calls = std::cell::Cell::new(0);
    {
        let mut classify = guard.classify(
            |_: i32, _: i32, _: i32| {
                base_calls.set(base_calls.get() + 1);
                BlueIceBlock::PackedIce
            });
        assert_eq!(classify(3, 62, 0),
                   BlueIceBlock::Water);
        assert_eq!(base_calls.get(), 0);
        assert_eq!(classify(9, 62, 9),
                   BlueIceBlock::PackedIce);
        assert_eq!(base_calls.get(), 1);
    }
    guard.reset();
    assert!(guard.is_empty());
    assert_eq!(guard.claimed_len(), 0);
    assert_eq!(guard.block_at(3, 62, 0), None);
}

/// Regression (guard slice): a carve and a blue
/// claim for the same stamped cell inside ONE
/// `claim_stamped_cells` batch dedupe
/// first-write-wins, in either order. Carve-first:
/// the duplicate blue entry must not re-stamp the
/// carved cell or revive a stale release. Blue-
/// first: the duplicate carve must not un-stamp
/// it, and a duplicated release counts once and
/// keeps the real iceberg blue.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn duplicate_carve_and_blue_in_one_claim_batch_first_write_wins() {
    let outcome = BlueIceOutcome {
        placed: true,
        cells: vec![[10, 62, 0]],
    };
    let mut guard = BlueIceStampGuard::new();
    assert_eq!(guard.filter_new_report(&outcome).cells,
               vec![[10, 62, 0]]);
    assert_eq!(guard.claim_stamped_cells([
        ([10, 62, 0], "minecraft:water"),
        ([10, 62, 0], "minecraft:blue_ice"),
    ]), 1);
    assert_eq!(guard.stamped_blue_len(), 0);
    assert_eq!(guard.block_at(10, 62, 0),
               Some(BlueIceBlock::Water));
    assert_eq!(guard.release_stamped(
        [[10, 62, 0], [10, 62, 0]]), 0);
    assert_eq!(guard.preview_new(&outcome).cells,
               vec![[10, 62, 0]]);

    let outcome = BlueIceOutcome {
        placed: true,
        cells: vec![[11, 62, 0]],
    };
    let mut guard = BlueIceStampGuard::new();
    guard.claim_stamped_cells(
        [([11, 62, 0], "minecraft:packed_ice")]);
    assert_eq!(guard.filter_new_report(&outcome).cells,
               vec![[11, 62, 0]]);
    assert_eq!(guard.claim_stamped_cells([
        ([11, 62, 0], "minecraft:blue_ice"),
        ([11, 62, 0], "minecraft:water"),
    ]), 1);
    assert_eq!(guard.stamped_blue_len(), 1);
    assert_eq!(guard.block_at(11, 62, 0),
               Some(BlueIceBlock::BlueIce));
    assert_eq!(guard.release_stamped(
        [[11, 62, 0], [11, 62, 0]]), 1);
    assert_eq!(guard.release_stamped([[11, 62, 0]]), 0);
    assert_eq!(guard.block_at(11, 62, 0),
               Some(BlueIceBlock::BlueIce));
    let report = guard.preview_new(&outcome);
    assert!(report.cells.is_empty());
    assert_eq!(report.already_blue, vec![[11, 62, 0]]);
}

/// Regression (guard slice): one claim batch
/// dedupes first-write-wins across the guard's
/// protected and seeding classifications alike.
/// An unknown-registry default (`"stone"`/`Other`)
/// or a snow cap claimed first stays protected —
/// a duplicate packed-ice entry in the same batch
/// must not turn it into a seeding neighbour —
/// while packed ice claimed first stays the
/// convertible neighbour, unprotected by a later
/// duplicate default/cap entry. Only the packed
/// cells preview/filter as fresh; releasing them
/// (duplicates included) restores packed ice and
/// leaves the protected cells untouched.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn guard_dedupe_cap_packed_neighbour_unknown_default() {
    let mut guard = BlueIceStampGuard::new();
    assert_eq!(guard.claim_stamped_cells([
        ([0, 62, 0],
         BLUE_ICE_UNKNOWN_REGISTRY_NAME_DEFAULT),
        ([0, 62, 0], "minecraft:packed_ice"),
        ([1, 62, 0], "minecraft:packed_ice"),
        ([1, 62, 0],
         BLUE_ICE_UNKNOWN_REGISTRY_NAME_DEFAULT),
        ([2, 62, 0], "minecraft:snow"),
        ([2, 62, 0], "minecraft:packed_ice"),
        ([3, 62, 0], "minecraft:packed_ice"),
        ([3, 62, 0], "minecraft:snow"),
    ]), 4);
    assert_eq!(guard.claimed_len(), 4);
    assert_eq!(guard.stamped_blue_len(), 0);
    for (x, want) in [
        (0, BlueIceBlock::Other),
        (1, BlueIceBlock::PackedIce),
        (2, BlueIceBlock::Other),
        (3, BlueIceBlock::PackedIce),
    ] {
        assert_eq!(guard.block_at(x, 62, 0),
                   Some(want), "x={x}");
        assert!(!guard.is_stamped_blue([x, 62, 0]),
                "x={x}");
    }
    let outcome = BlueIceOutcome {
        placed: true,
        cells: vec![[0, 62, 0], [1, 62, 0],
                    [2, 62, 0], [3, 62, 0]],
    };
    let report = guard.preview_new(&outcome);
    assert_eq!(report.cells,
               vec![[1, 62, 0], [3, 62, 0]]);
    assert_eq!(report.protected,
               vec![[0, 62, 0], [2, 62, 0]]);
    assert!(report.already_blue.is_empty());
    // Preview claimed nothing; filtering stamps
    // exactly the packed neighbours.
    assert_eq!(guard.stamped_blue_len(), 0);
    assert_eq!(guard.filter_new_report(&outcome).cells,
               vec![[1, 62, 0], [3, 62, 0]]);
    assert_eq!(guard.stamped_blue_len(), 2);
    // Duplicate release counts each packed cell
    // once, ignores the protected default cell,
    // and restores packed ice (not the duplicate
    // default/cap entries) as the prior.
    assert_eq!(guard.release_stamped([
        [1, 62, 0], [1, 62, 0], [3, 62, 0],
        [0, 62, 0],
    ]), 2);
    assert_eq!(guard.stamped_blue_len(), 0);
    for (x, want) in [
        (0, BlueIceBlock::Other),
        (1, BlueIceBlock::PackedIce),
        (2, BlueIceBlock::Other),
        (3, BlueIceBlock::PackedIce),
    ] {
        assert_eq!(guard.block_at(x, 62, 0),
                   Some(want), "x={x}");
    }
    let report = guard.preview_new(&outcome);
    assert_eq!(report.cells,
               vec![[1, 62, 0], [3, 62, 0]]);
    assert_eq!(report.protected,
               vec![[0, 62, 0], [2, 62, 0]]);
}

/// Regression (guard-cap slice): triple duplicates
/// in one claim batch dedupe first-write-wins for
/// the literal unknown-registry spelling (`"stone"`
/// / `"minecraft:stone"`, both `Other`) and the
/// stateful snow-layer cap, not only the default
/// constant / bare `snow` pair pinned above. Stone
/// or cap first stays protected against later
/// packed-ice entries; packed ice first stays the
/// seeding neighbour against later stone/cap
/// entries. Only the packed cells stamp, and a
/// duplicated release restores packed ice while
/// leaving the protected cells untouched.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn guard_dedupe_literal_stone_snow_layer_cap_packed_neighbour() {
    let mut guard = BlueIceStampGuard::new();
    assert_eq!(guard.claim_stamped_cells([
        ([0, 62, 0], "stone"),
        ([0, 62, 0], "minecraft:packed_ice"),
        ([0, 62, 0], "minecraft:snow_layer"),
        ([1, 62, 0], "minecraft:packed_ice"),
        ([1, 62, 0], "minecraft:stone"),
        ([1, 62, 0], "minecraft:snow"),
        ([2, 62, 0],
         "snow_layer[height=7,covered_bit=1]"),
        ([2, 62, 0], "minecraft:packed_ice"),
        ([2, 62, 0], "stone"),
        ([3, 62, 0], "packed_ice"),
        ([3, 62, 0],
         "minecraft:snow_layer[height=0,covered_bit=0]"),
        ([3, 62, 0], "minecraft:stone"),
    ]), 4);
    assert_eq!(guard.claimed_len(), 4);
    assert_eq!(guard.stamped_blue_len(), 0);
    for (x, want) in [
        (0, BlueIceBlock::Other),
        (1, BlueIceBlock::PackedIce),
        (2, BlueIceBlock::Other),
        (3, BlueIceBlock::PackedIce),
    ] {
        assert_eq!(guard.block_at(x, 62, 0),
                   Some(want), "x={x}");
        assert!(!guard.is_stamped_blue([x, 62, 0]),
                "x={x}");
    }
    let outcome = BlueIceOutcome {
        placed: true,
        cells: vec![[0, 62, 0], [1, 62, 0],
                    [2, 62, 0], [3, 62, 0]],
    };
    let report = guard.preview_new(&outcome);
    assert_eq!(report.cells,
               vec![[1, 62, 0], [3, 62, 0]]);
    assert_eq!(report.protected,
               vec![[0, 62, 0], [2, 62, 0]]);
    assert!(report.already_blue.is_empty());
    assert_eq!(guard.filter_new_report(&outcome).cells,
               vec![[1, 62, 0], [3, 62, 0]]);
    assert_eq!(guard.stamped_blue_len(), 2);
    assert_eq!(guard.release_stamped([
        [1, 62, 0], [1, 62, 0], [3, 62, 0],
        [0, 62, 0], [2, 62, 0],
    ]), 2);
    assert_eq!(guard.stamped_blue_len(), 0);
    for (x, want) in [
        (0, BlueIceBlock::Other),
        (1, BlueIceBlock::PackedIce),
        (2, BlueIceBlock::Other),
        (3, BlueIceBlock::PackedIce),
    ] {
        assert_eq!(guard.block_at(x, 62, 0),
                   Some(want), "x={x}");
    }
    let report = guard.preview_new(&outcome);
    assert_eq!(report.cells,
               vec![[1, 62, 0], [3, 62, 0]]);
    assert_eq!(report.protected,
               vec![[0, 62, 0], [2, 62, 0]]);
}

/// Pin (guard-triple slice): exact triple
/// duplicates in one claim batch dedupe
/// first-write-wins -- a protected cap claimed
/// first stays protected against two later
/// packed-ice repeats, and packed ice claimed
/// first stays the seeding neighbour against
/// two later cap repeats (and against a same-
/// name repeat followed by a cap). Only the
/// packed-first cells stamp; a release batch
/// carrying each stamped cell three times (and
/// the protected cells three times) releases
/// each stamped cell exactly once, restores
/// packed ice as the prior, leaves the
/// protected cells untouched, and a repeated
/// triple release is a no-op.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn guard_triple_duplicate_first_write_protected_packed_release() {
    let mut guard = BlueIceStampGuard::new();
    assert_eq!(guard.claim_stamped_cells([
        ([0, 62, 0], "minecraft:snow"),
        ([0, 62, 0], "minecraft:packed_ice"),
        ([0, 62, 0], "minecraft:packed_ice"),
        ([1, 62, 0], "minecraft:packed_ice"),
        ([1, 62, 0], "minecraft:snow"),
        ([1, 62, 0], "minecraft:snow"),
        ([2, 62, 0], "packed_ice"),
        ([2, 62, 0], "packed_ice"),
        ([2, 62, 0],
         "snow_layer[height=7,covered_bit=1]"),
        ([3, 62, 0],
         "minecraft:snow_layer[height=0,covered_bit=0]"),
        ([3, 62, 0], "packed_ice"),
        ([3, 62, 0], "packed_ice"),
    ]), 4);
    assert_eq!(guard.claimed_len(), 4);
    assert_eq!(guard.stamped_blue_len(), 0);
    for (x, want) in [
        (0, BlueIceBlock::Other),
        (1, BlueIceBlock::PackedIce),
        (2, BlueIceBlock::PackedIce),
        (3, BlueIceBlock::Other),
    ] {
        assert_eq!(guard.block_at(x, 62, 0),
                   Some(want), "x={x}");
        assert!(!guard.is_stamped_blue([x, 62, 0]),
                "x={x}");
    }
    let outcome = BlueIceOutcome {
        placed: true,
        cells: vec![[0, 62, 0], [1, 62, 0],
                    [2, 62, 0], [3, 62, 0]],
    };
    let report = guard.preview_new(&outcome);
    assert_eq!(report.cells,
               vec![[1, 62, 0], [2, 62, 0]]);
    assert_eq!(report.protected,
               vec![[0, 62, 0], [3, 62, 0]]);
    assert!(report.already_blue.is_empty());
    assert_eq!(guard.stamped_blue_len(), 0);
    assert_eq!(guard.filter_new_report(&outcome).cells,
               vec![[1, 62, 0], [2, 62, 0]]);
    assert_eq!(guard.stamped_blue_len(), 2);
    // Triple-duplicate release: each stamped
    // packed-first cell counts once, protected
    // repeats never count, packed prior restored.
    assert_eq!(guard.release_stamped([
        [1, 62, 0], [1, 62, 0], [1, 62, 0],
        [2, 62, 0], [2, 62, 0], [2, 62, 0],
        [0, 62, 0], [0, 62, 0], [0, 62, 0],
        [3, 62, 0], [3, 62, 0], [3, 62, 0],
    ]), 2);
    assert_eq!(guard.release_stamped([
        [1, 62, 0], [1, 62, 0], [1, 62, 0],
        [2, 62, 0], [2, 62, 0], [2, 62, 0],
    ]), 0);
    assert_eq!(guard.claimed_len(), 4);
    assert_eq!(guard.stamped_blue_len(), 0);
    for (x, want) in [
        (0, BlueIceBlock::Other),
        (1, BlueIceBlock::PackedIce),
        (2, BlueIceBlock::PackedIce),
        (3, BlueIceBlock::Other),
    ] {
        assert_eq!(guard.block_at(x, 62, 0),
                   Some(want), "x={x}");
        assert!(!guard.is_stamped_blue([x, 62, 0]),
                "x={x}");
    }
    let report = guard.preview_new(&outcome);
    assert_eq!(report.cells,
               vec![[1, 62, 0], [2, 62, 0]]);
    assert_eq!(report.protected,
               vec![[0, 62, 0], [3, 62, 0]]);
    assert!(report.already_blue.is_empty());
}

/// Regression (claim/report slice): an in-chunk
/// attempt aimed at extreme chunk coordinates
/// clips the fresh blob without overflowing the
/// `cx * 16` bounds, while the claimed snow cap at
/// the origin is withheld as `protected` — never
/// clipped, deferred or claimed, so no neighbour
/// replay is invited to overwrite it. The same seed
/// retried in the origin's real chunk stamps the
/// identical fresh blob and protects the origin
/// again, proving the extreme-chunk attempt left
/// the ledger exactly as it found it.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn extreme_chunk_clip_restores_claimed_origin_prior() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (1, 62, 0) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    let origin = [0, 62, 0];
    let mut guard = BlueIceStampGuard::new();
    assert_eq!(guard.claim_stamped_cells(
        [(origin, "minecraft:snow")]), 1);
    let mut rng =
        horizon_core::random::LegacyRandom::new(42);
    let report =
        blue_ice_stamp_report_in_chunk_overworld(
            origin, i32::MAX, i32::MIN, &mut rng,
            &mut guard, base);
    assert!(report.placed, "{report:?}");
    assert!(report.cells.is_empty(), "{report:?}");
    assert!(report.already_blue.is_empty(),
            "{report:?}");
    assert_eq!(report.protected, vec![origin],
               "{report:?}");
    assert!(!report.clipped.contains(&origin),
            "{report:?}");
    assert!(!report.deferred.contains(&origin),
            "{report:?}");
    // Every clipped cell is in build height, so
    // all of them defer; none stays claimed.
    assert_eq!(report.deferred, report.clipped);
    assert_eq!(guard.stamped_blue_len(), 0);
    assert_eq!(guard.block_at(0, 62, 0),
               Some(BlueIceBlock::Other));
    assert_eq!(guard.claimed_len(), 1);
    // Retry in the real chunk, same seed: identical
    // fresh blob, origin snow cap protected again.
    let mut rng =
        horizon_core::random::LegacyRandom::new(42);
    let retry =
        blue_ice_stamp_report_in_chunk_overworld(
            origin, 0, 0, &mut rng, &mut guard, base);
    assert!(retry.placed, "{retry:?}");
    assert!(!retry.cells.contains(&origin),
            "{retry:?}");
    assert_eq!(retry.protected, vec![origin],
               "{retry:?}");
    assert!(!guard.is_stamped_blue(origin));
    assert_eq!(guard.block_at(0, 62, 0),
               Some(BlueIceBlock::Other));
    let mut union = retry.cells.clone();
    union.extend(retry.clipped.iter().copied());
    union.sort_unstable();
    assert_eq!(union, report.clipped);
}

/// Regression (claim/report slice): a gate-rejected
/// in-chunk attempt must stay a plain rejection --
/// the chunk partition must not invent `clipped` /
/// `deferred` cells (above all not the neighbour-
/// chunk origin a border replay aimed at this
/// chunk), claim or release anything in a guard
/// that already holds claims, or draw RNG. The
/// unplaced pins elsewhere use the unbounded report
/// on an empty guard, so a partition that deferred
/// the rejected origin, or a release that ate a
/// pre-existing claim, would pass them while making
/// the neighbour chunk stamp a blob Horizon never
/// placed.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn in_chunk_gate_rejection_defers_and_claims_nothing() {
    use horizon_core::random::RandomSource as _;
    // No packed-ice seeding neighbour: origin in the
    // +x neighbour chunk, replayed against chunk
    // (0, 0), guard already holding a stamped blue
    // cell in-chunk and a snow cap outside it.
    let mut guard = BlueIceStampGuard::new();
    assert_eq!(guard.claim_stamped_cells([
        ([0, 62, 0], "minecraft:blue_ice"),
        ([20, 62, 8], "minecraft:snow"),
    ]), 2);
    let mut rng =
        horizon_core::random::LegacyRandom::new(7);
    let report =
        blue_ice_stamp_report_in_chunk_overworld(
            [16, 62, 8], 0, 0, &mut rng, &mut guard,
            |_x, y, _z| {
                if y <= 62 {
                    BlueIceBlock::Water
                } else {
                    BlueIceBlock::Air
                }
            });
    assert_eq!(report, BlueIceStampReport::default());
    assert!(report.local_stamp_cells(0, 0).is_empty());
    // Pre-existing claims untouched: nothing claimed,
    // nothing released by the empty partition.
    assert_eq!(guard.claimed_len(), 2);
    assert_eq!(guard.stamped_blue_len(), 1);
    assert!(guard.is_stamped_blue([0, 62, 0]));
    assert_eq!(guard.block_at(20, 62, 8),
               Some(BlueIceBlock::Other));
    assert_eq!(guard.block_at(16, 62, 8), None);
    let mut expect =
        horizon_core::random::LegacyRandom::new(7);
    assert_eq!(rng.next_long(), expect.next_long());
    // Origin above the sea-level cap, in-chunk this
    // time, with a claimed packed neighbour that
    // would seed a legal origin: still a plain
    // rejection, and the seeding claim survives
    // unconverted for a later legal attempt.
    let mut guard = BlueIceStampGuard::new();
    assert_eq!(guard.claim_stamped_cells(
        [([1, 63, 0], "minecraft:packed_ice")]), 1);
    let mut rng =
        horizon_core::random::LegacyRandom::new(7);
    let report =
        blue_ice_stamp_report_in_chunk_overworld(
            [0, 63, 0], 0, 0, &mut rng, &mut guard,
            |_x, y, _z| {
                if y <= 63 {
                    BlueIceBlock::Water
                } else {
                    BlueIceBlock::Air
                }
            });
    assert_eq!(report, BlueIceStampReport::default());
    assert_eq!(guard.claimed_len(), 1);
    assert_eq!(guard.stamped_blue_len(), 0);
    assert_eq!(guard.block_at(1, 63, 0),
               Some(BlueIceBlock::PackedIce));
    let mut expect =
        horizon_core::random::LegacyRandom::new(7);
    assert_eq!(rng.next_long(), expect.next_long());
}

/// Regression (guard slice): carve/release
/// idempotence across a full re-stamp cycle. A
/// duplicated replay stamps the cell once; a carve
/// to water un-stamps it, so a duplicated stale
/// release counts nothing and keeps the water.
/// Replaying the same outcome stamps it again
/// with water as the prior, so a duplicated
/// release then counts exactly once and restores
/// the carved water — not the original packed ice
/// and not phantom blue — and a further release
/// is a no-op leaving the cell fresh again.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn carve_then_restamp_duplicate_release_restores_carve() {
    let mut guard = BlueIceStampGuard::new();
    guard.claim_stamped_cells(
        [([4, 62, 0], "minecraft:packed_ice")]);
    let outcome = BlueIceOutcome {
        placed: true,
        cells: vec![[4, 62, 0], [4, 62, 0]],
    };
    assert_eq!(guard.filter_new_report(&outcome).cells,
               vec![[4, 62, 0]]);
    assert_eq!(guard.stamped_blue_len(), 1);
    // Carve to water; duplicated stale release is
    // a no-op and must not resurrect packed ice.
    guard.claim_stamped_cells(
        [([4, 62, 0], "minecraft:water")]);
    assert_eq!(guard.release_stamped(
        [[4, 62, 0], [4, 62, 0]]), 0);
    assert_eq!(guard.block_at(4, 62, 0),
               Some(BlueIceBlock::Water));
    // Replay stamps again over the carved cell;
    // duplicated release counts once, restores the
    // water prior, and repeats as a no-op.
    assert_eq!(guard.filter_new_report(&outcome).cells,
               vec![[4, 62, 0]]);
    assert_eq!(guard.release_stamped(
        [[4, 62, 0], [4, 62, 0]]), 1);
    assert_eq!(guard.release_stamped([[4, 62, 0]]), 0);
    assert_eq!(guard.stamped_blue_len(), 0);
    assert_eq!(guard.block_at(4, 62, 0),
               Some(BlueIceBlock::Water));
    assert_eq!(guard.preview_new(&outcome).cells,
               vec![[4, 62, 0]]);
}

/// Pin (guard slice): double release is
/// idempotent across successive re-stamp cycles
/// of the SAME cell with a rotating prior --
/// packed ice, then a water carve, a snow cap
/// (`Other`), air, and finally nothing (after
/// `reset`) -- not only for the landed-blue
/// prior pinned above. Each cycle stamps once,
/// releases through a repeat iterator carrying
/// the cell four times (counts once), then an
/// empty release batch and a duplicated second
/// release (both count 0): the restored
/// classification is exactly that cycle's
/// prior, never a stale prior from an earlier
/// cycle and never phantom blue, `stamped_blue`
/// / `prior` / `landed_blue` end empty, and
/// `preview_new` partitions the released cell
/// by its restored prior (fresh, except the
/// snow cap, which stays protected).
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn double_release_idempotent_across_rotating_priors() {
    use BlueIceBlock::*;
    let pos = [45, 62, 0];
    let outcome = BlueIceOutcome {
        placed: true,
        cells: vec![pos],
    };
    let mut guard = BlueIceStampGuard::new();
    for (name, want) in [
        (Some("minecraft:packed_ice"), Some(PackedIce)),
        (Some("minecraft:water"), Some(Water)),
        (Some("minecraft:snow"), Some(Other)),
        (Some("minecraft:air"), Some(Air)),
        (None, None),
    ] {
        match name {
            Some(name) => {
                assert_eq!(guard.claim_stamped_cells(
                    [(pos, name)]), 1, "{name}");
            }
            // No claim at all: only `reset` unclaims
            // the previous cycle's restored air.
            None => guard.reset(),
        }
        assert_eq!(guard.block_at(45, 62, 0), want,
                   "prior {name:?}");
        guard.claim_stamped_blue([pos]);
        assert_eq!(guard.stamped_blue_len(), 1,
                   "prior {name:?}");
        assert_eq!(guard.prior.len(), 1, "prior {name:?}");
        assert_eq!(guard.block_at(45, 62, 0),
                   Some(BlueIce), "prior {name:?}");
        // Double release: four repeats count once;
        // empty and duplicated repeats count 0.
        assert_eq!(guard.release_stamped(
            std::iter::repeat(pos).take(4)), 1,
            "prior {name:?}");
        assert_eq!(guard.release_stamped(
            std::iter::empty()), 0, "prior {name:?}");
        assert_eq!(guard.release_stamped([pos, pos]), 0,
                   "prior {name:?}");
        assert_eq!(guard.block_at(45, 62, 0), want,
                   "restored {name:?}");
        assert_eq!(guard.stamped_blue_len(), 0,
                   "prior {name:?}");
        assert!(guard.prior.is_empty(), "prior {name:?}");
        assert!(guard.landed_blue.is_empty(),
                "prior {name:?}");
        let report = guard.preview_new(&outcome);
        if want == Some(Other) {
            assert!(report.cells.is_empty(),
                    "prior {name:?}");
            assert_eq!(report.protected, vec![pos],
                       "prior {name:?}");
        } else {
            assert_eq!(report.cells, vec![pos],
                       "prior {name:?}");
            assert!(report.protected.is_empty(),
                    "prior {name:?}");
        }
        assert!(report.already_blue.is_empty(),
                "prior {name:?}");
    }
    assert!(guard.is_empty());
    assert_eq!(guard.claimed_len(), 0);
}

/// One guarded blue-ice attempt, caller-ready, with
/// the suppression audit attached
/// (`BlueIceStampReport`): Horizon's blob computed
/// against guard-first classification (iceberg
/// overlay visible); `report.cells` are the exact
/// cells to stamp once — already-blue and protected
/// iceberg cells removed, duplicates collapsed, and
/// the returned cells claimed in `guard` so no later
/// attempt in the same pass re-emits them. Stamp
/// them as `minecraft:blue_ice`; do not also stamp
/// the raw outcome of a parallel `blue_ice_cells`
/// call. A caller logging a decoration pass can
/// tell a Horizon gate rejection (`placed == false`) from a blob that
/// was entirely already-blue / protected. Unclaimed
/// base-terrain `Other` (snow cap) and `BlueIce` are
/// withheld too (pass11), not only claimed iceberg
/// cells; a guard claim at a position overrides the
/// base classification there. The origin gets no
/// exemption: Horizon writes it unconditionally, so
/// over `Other` (snow cap, claimed or unclaimed) the
/// guard withholds that write as `protected` — a
/// snow cap at the origin cannot be overwritten by
/// growth — while an already-blue origin stays
/// withheld as `already_blue` (no-op).
fn blue_ice_stamp_report<F, R>(
    origin: [i32; 3],
    sea_level: i32,
    rng: &mut R,
    guard: &mut BlueIceStampGuard,
    base: F,
) -> BlueIceStampReport
where
    F: FnMut(i32, i32, i32) -> BlueIceBlock,
    R: horizon_core::random::RandomSource,
{
    // Pass11: the guard alone only protects CLAIMED
    // cells; an unclaimed `Other` (or existing blue
    // ice) in the base terrain was still emitted.
    // The origin is no exception: Horizon's origin
    // write is unconditional, so without the partition
    // below it would overwrite an origin snow cap.
    // Cache the
    // base answers the attempt reads per cell with
    // the conservative merge (`Other` > `BlueIce` >
    // replaceable; among replaceable answers the
    // latest stands), then move fresh cells whose
    // merged base terrain is `Other` / `BlueIce`
    // into `protected` / `already_blue` before
    // claiming. Crucially the MERGED value is also
    // returned to Horizon, not just recorded in
    // `seen` for the partition: returning the raw
    // answer would let a stateful base that first
    // answers `Other` for a cell (seeding-gate /
    // neighbour read) and later answers `BlueIce`
    // (growth-adjacency read) lend phantom blue
    // adjacency through that protected cell --
    // growth beyond it would stamp while the cell
    // itself is withheld as protected. With the
    // merge returned, once a cell is seen `Other`
    // Horizon only ever reads `Other` there (never
    // adjacency, never a candidate), and once seen
    // `BlueIce` it can never flip into a replaceable
    // candidate (a later `Other` still upgrades it
    // to protected). A pure snapshot base
    // (production) answers identically on every
    // read, so this changes nothing there; only a
    // stateful base flipping between reads is
    // affected, and it now presents one conservative
    // terrain to Horizon and the partition alike. A
    // guard claim at the position overrides the base
    // (the claimed overlay is what is really stamped
    // there: claimed packed ice over base snow stays
    // convertible), and withheld cells are NOT
    // claimed as stamped, so a repeat attempt
    // withholds them again instead of misreporting
    // them already-blue.
    let seen: std::cell::RefCell<
        HashMap<[i32; 3], BlueIceBlock>,
    > = std::cell::RefCell::new(HashMap::new());
    let mut base = base;
    // Classification snapshot Horizon reads: guard
    // claims first (as `guard.classify`), except a
    // same-origin replay presents this attempt's own
    // already-stamped cells as their pre-stamp
    // terrain (see `report_stamped`) so the original
    // blob recomputes instead of gate-rejecting on
    // its own blue origin/below/packed cells. The
    // partition below still reads the real guard, so
    // those cells withhold as `already_blue` and
    // only unlanded (deferred) cells return fresh.
    let mut claimed = guard.iceberg.clone();
    for &pos in &guard.stamped_blue {
        claimed.insert(pos, BlueIceBlock::BlueIce);
    }
    // Landed blue reads blue to Horizon too, not only
    // to the partition: otherwise a diverged iceberg
    // entry (freeze snow over landed blue) would strip
    // its growth adjacency / make it a candidate while
    // `preview_new` withholds it as already-blue, and
    // growth would depend on how the blue landed.
    for &pos in &guard.landed_blue {
        claimed.insert(pos, BlueIceBlock::BlueIce);
    }
    if let Some(stamped) = guard.report_stamped.get(&origin) {
        for &pos in stamped {
            if !guard.stamped_blue.contains(&pos) {
                continue;
            }
            match guard.prior.get(&pos) {
                Some(Some(block)) => {
                    claimed.insert(pos, *block);
                }
                _ => {
                    claimed.remove(&pos);
                }
            }
        }
    }
    let outcome = {
        let classify = |x, y, z| {
            if let Some(&block) = claimed.get(&[x, y, z]) {
                return block;
            }
            let block = base(x, y, z);
            // Conservative merge, returned to
            // Horizon (see above): `Other` is
            // sticky over everything, `BlueIce`
            // sticky over replaceable answers.
            let mut seen = seen.borrow_mut();
            let merged = match (
                seen.get(&[x, y, z]),
                block,
            ) {
                (Some(BlueIceBlock::Other), _)
                | (_, BlueIceBlock::Other) =>
                    BlueIceBlock::Other,
                (Some(BlueIceBlock::BlueIce), _)
                | (_, BlueIceBlock::BlueIce) =>
                    BlueIceBlock::BlueIce,
                _ => block,
            };
            seen.insert([x, y, z], merged);
            merged
        };
        blue_ice_cells(origin, sea_level, rng, classify)
    };
    // `preview_new` already withholds claimed `Other`
    // (snow cap) and already-blue cells at every
    // position, origin included; the pass below adds
    // the same withholding for unclaimed base terrain.
    // No origin exemption anywhere: an origin snow
    // cap lands in `protected`, an already-blue origin
    // in `already_blue`, and neither is claimed below.
    let mut report = guard.preview_new(&outcome);
    if report.placed {
        let seen = seen.borrow();
        let mut fresh = Vec::with_capacity(report.cells.len());
        for pos in report.cells.drain(..) {
            match (guard.block_at(pos[0], pos[1], pos[2]),
                   seen.get(&pos)) {
                // Unclaimed-base `Other` is protected
                // at every position, origin included.
                (None, Some(BlueIceBlock::Other)) => {
                    report.protected.push(pos);
                }
                (None, Some(BlueIceBlock::BlueIce)) => {
                    report.already_blue.push(pos);
                }
                _ => fresh.push(pos),
            }
        }
        report.cells = fresh;
        report.protected.sort_unstable();
        report.already_blue.sort_unstable();
    }
    // Claim exactly the fresh cells returned (same
    // claim `filter_new_report` made; withheld cells
    // stay unclaimed, above).
    for &pos in &report.cells {
        if guard.landed_blue.contains(&pos) {
            // Landed blue is withheld by preview, so
            // unreachable in practice; never re-arm
            // stamped/prior for it regardless, or a
            // duplicate release would count again.
            continue;
        }
        if guard.stamped_blue.insert(pos) {
            guard.prior.insert(
                pos, guard.iceberg.get(&pos).copied());
        }
        guard.iceberg.insert(pos, BlueIceBlock::BlueIce);
    }
    // Record what this attempt stamped under its
    // origin for same-origin replay (above). The
    // in-chunk partition releases clipped cells
    // right after, and `release_stamped` forgets
    // exactly those, leaving the landed subset.
    if report.placed && !report.cells.is_empty() {
        guard
            .report_stamped
            .entry(origin)
            .or_default()
            .extend(report.cells.iter().copied());
    }
    report.refresh_counts();
    report
}

/// `blue_ice_stamp_report` at the Bedrock overworld
/// sea level (`crate::features::SEA_LEVEL`, 63).
fn blue_ice_stamp_report_overworld<F, R>(
    origin: [i32; 3],
    rng: &mut R,
    guard: &mut BlueIceStampGuard,
    base: F,
) -> BlueIceStampReport
where
    F: FnMut(i32, i32, i32) -> BlueIceBlock,
    R: horizon_core::random::RandomSource,
{
    blue_ice_stamp_report(
        origin,
        crate::features::SEA_LEVEL,
        rng,
        guard,
        base,
    )
}

/// `blue_ice_stamp_report_overworld` bounded to
/// chunk `cx`/`cz` (pass12): the production-shaped
/// guard attempt. Fresh cells outside the chunk's
/// x/z or the Bedrock overworld `MIN_Y..=MAX_Y`
/// move to `clipped` and are RELEASED from the
/// guard (never claimed as stamped), so a caller
/// that clips to its chunk — as
/// `Gen::place_blue_ice` does — cannot leave
/// phantom stamped-blue claims for cells that
/// never landed, and a second attempt in the same
/// pass still sees their real classification.
/// Stamp `report.local_stamp_cells(cx, cz)` once;
/// cross-border cells additionally appear in the
/// report's internal `deferred` subset (the
/// production caller does not read it; the
/// neighbour replay stamps them, and they stay
/// released, so nothing is claimed until they
/// actually land). The deferred hand-off is
/// emitted once per guard: replaying the same
/// border blob on the same guard — home chunk
/// again, or a neighbour chunk where part of the
/// blob is still cross-border — re-clips those
/// cells into the `clipped` audit bucket but
/// does not defer them a second time, while the
/// owning chunk's replay still stamps them as
/// fresh local cells. Delivery order therefore
/// fixes the hand-off set, by construction: on
/// one guard only the FIRST delivered chunk
/// defers (exactly the blob minus its local
/// subset, origin-chunk cells included when a
/// neighbour is delivered first), every later
/// delivery defers nothing, and the landed union
/// is the whole blob in every order -- including
/// checkerboard delivery that skips the other
/// colour first, whose unlanded cells stay
/// inside that first hand-off until filled. A
/// vacant (fresh) guard per chunk has no marker
/// cache to merge against, so merging those
/// reports dedupes nothing: cells still merge
/// disjointly to the blob, but each cell is
/// deferred by every chunk except its owner;
/// an integrator must share one guard or dedupe
/// by position with landed superseding deferred.
/// Same origin/RNG
/// consumption as
/// `blue_ice_stamp_report_overworld` (the partition
/// draws no RNG), so adopting this changes only
/// what is withheld/reported, never Horizon's blob.
pub(crate) fn blue_ice_stamp_report_in_chunk_overworld<F, R>(
    origin: [i32; 3],
    cx: i32,
    cz: i32,
    rng: &mut R,
    guard: &mut BlueIceStampGuard,
    base: F,
) -> BlueIceStampReport
where
    F: FnMut(i32, i32, i32) -> BlueIceBlock,
    R: horizon_core::random::RandomSource,
{
    // Already-deferred marker: a `prior` entry with
    // no stamped-blue claim (written after the
    // release below). Snapshot it before the
    // attempt claims fresh cells — claiming
    // overwrites `prior` and releasing the clipped
    // cells removes it, so it cannot be read after
    // the partition. Without this, every replay of
    // a border blob on one guard re-deferred the
    // same released cells and an integrator
    // collecting `deferred` across replays stamped
    // duplicates.
    let already_deferred: HashSet<[i32; 3]> = guard
        .prior
        .keys()
        .filter(|pos| {
            !guard.stamped_blue.contains(*pos)
        })
        .copied()
        .collect();
    let mut report = blue_ice_stamp_report_overworld(
        origin, rng, guard, base);
    // Border spill dedupe is replace-or-push at
    // insertion: a position already placed into
    // the fresh `cells`, `clipped` or `deferred`
    // bucket is replaced in place, never pushed
    // twice, so every partition bucket stays
    // duplicate-free even if `report.cells` ever
    // carries a repeat; the sort + dedup below
    // (protected / already-blue included, so an
    // Other / BlueIce cell can never be counted
    // twice beside the spill) then only
    // canonicalises order.
    fn replace_or_push(
        bucket: &mut Vec<[i32; 3]>,
        pos: [i32; 3],
    ) {
        match bucket
            .iter_mut()
            .find(|slot| **slot == pos)
        {
            Some(slot) => *slot = pos,
            None => bucket.push(pos),
        }
    }
    let mut fresh = Vec::with_capacity(report.cells.len());
    for pos in report.cells.drain(..) {
        let in_y = (crate::worldgen::MIN_Y
            ..=crate::worldgen::MAX_Y)
            .contains(&pos[1]);
        if blue_ice_in_chunk_footprint(pos, cx, cz) {
            replace_or_push(&mut fresh, pos);
        } else {
            replace_or_push(&mut report.clipped, pos);
            // Cross-border but in-world: expose for
            // cross-chunk deferral instead of only
            // clipping + releasing it into silence.
            if in_y {
                replace_or_push(
                    &mut report.deferred, pos);
            }
        }
    }
    report.cells = fresh;
    report.protected.sort_unstable();
    report.protected.dedup();
    report.already_blue.sort_unstable();
    report.already_blue.dedup();
    report.clipped.sort_unstable();
    report.clipped.dedup();
    report.deferred.sort_unstable();
    report.deferred.dedup();
    // Clipped cells were claimed by the report above
    // but will never land in this chunk: roll the
    // claim back to the pre-stamp classification.
    guard.release_stamped(report.clipped.iter().copied());
    // Drop cells an earlier report on this guard
    // already deferred, then mark every cross-border
    // clipped cell (below). The marker value is the
    // restored classification; it is neither a
    // stamped-blue claim nor an iceberg claim, so
    // classification and the owning chunk's fresh
    // landing are unaffected. Every real claim path
    // overwrites `prior` when it stamps the cell, a
    // non-blue iceberg claim removes it (the world
    // changed, so the cell may defer again), and
    // `reset` / a fresh guard re-arms deferral.
    // Mark EVERY cross-border clipped cell, not
    // only the newly deferred ones: this attempt
    // claimed each fresh cell and the release above
    // removed its `prior`, consuming the marker of
    // an already-deferred cell. Marking only the
    // post-retain `report.deferred` left those cells
    // unmarked, so the NEXT replay re-deferred them
    // (dedupe held for exactly one replay: home ->
    // home replay -> neighbour replay re-deferred
    // the still-cross-border remainder). Marking
    // the pre-retain cross-border set keeps the
    // hand-off exactly-once by position across any
    // number of home/neighbour replays, while a
    // cell that landed this attempt is in `cells`,
    // not here, and keeps its real claim/`prior`.
    // Derive the re-mark set from `clipped`
    // (never retained) rather than cloning
    // `deferred` before the retain: clipped
    // in-y cells are exactly the pre-retain
    // cross-border set, so the re-mark cannot
    // shrink with the hand-off bucket it
    // dedupes, however the retain evolves.
    let cross_border: Vec<[i32; 3]> = report
        .clipped
        .iter()
        .copied()
        .filter(|pos| {
            (crate::worldgen::MIN_Y
                ..=crate::worldgen::MAX_Y)
                .contains(&pos[1])
        })
        .collect();
    report.deferred.retain(|pos| {
        !already_deferred.contains(pos)
    });
    for &pos in &cross_border {
        guard.prior.insert(
            pos, guard.iceberg.get(&pos).copied());
    }
    // After the deferred retain above: the
    // snapshot must carry the shrunk deferred
    // count, not the pre-retain cross-border set.
    report.refresh_counts();
    report
}

/// Spill-protection section: deferred (cross-border)
/// spill cells merged into a neighbour overlay must
/// not overwrite that column's material-walk snow
/// cap. The cap is not decoration-overlay output, so
/// the only signal is the target column's surface
/// profile: a snow-family profile top protects a
/// spill cell at or above the profile height (the
/// frozen-ocean iceberg extension stamps its cap
/// above the profile height, not only at it); a cell
/// below the height is under the cap, and a non-snow
/// top is ordinary replaceable / gate terrain.
/// Stateful snow spellings (`snow_layer[height=0]`)
/// count: an exact-name match would let spill stamp
/// over a stateful cap. Namespace near-misses and
/// non-snow names never protect.
pub(crate) fn blue_ice_spill_surface_snow_cap(
    top: &str, height: i32, pos: [i32; 3],
) -> bool {
    if pos[1] < height {
        return false;
    }
    let base = top.split('[').next().unwrap_or(top);
    let base =
        base.strip_prefix("minecraft:").unwrap_or(base);
    matches!(
        base,
        "snow" | "snow_block" | "snow_layer"
            | "powder_snow"
    ) && BlueIceBlock::from_bedrock_name(top)
        == BlueIceBlock::Other
}

/// Spill keep verdict: the origin is exempt, and
/// only the origin -- Horizon overwrites it
/// unconditionally, so a protected origin still
/// spills, including an origin on the iceberg-
/// extension snow cap above the profile height.
/// Every protected non-origin cell is withheld;
/// an unprotected one spills. (The in-chunk stamp
/// guard still withholds an origin snow cap as
/// `protected`; this exemption is the deferred-
/// spill lane only, matching the production
/// caller.)
pub(crate) fn blue_ice_spill_kept(
    pos: [i32; 3], origin: [i32; 3], protected: bool,
) -> bool {
    pos == origin || !protected
}

/// Surface-profile half of spill protection: true
/// for any spill cell on the target column's snow
/// cap (see `blue_ice_spill_surface_snow_cap`),
/// origin included -- the origin exemption lives
/// only in the keep verdict (`blue_ice_spill_kept`),
/// never in this predicate. `origin` stays in the
/// signature for drop-in caller wiring and does not
/// change the verdict. No surface profile (`None`)
/// protects nothing here; overlay protection is the
/// caller's other half, composed through
/// `blue_ice_spill_kept`.
pub(crate) fn blue_ice_spill_surface_protected(
    pos: [i32; 3],
    origin: [i32; 3],
    surface: Option<(&str, i32)>,
) -> bool {
    let _ = origin;
    surface.is_some_and(|(top, height)| {
        blue_ice_spill_surface_snow_cap(top, height, pos)
    })
}

/// Pin (spill-protection slice): snow-cap surface
/// profile protects spill at/above the profile
/// height, origin exempt only. Every snow
/// spelling (bare, prefixed, stateful layer) at the
/// height and above it (iceberg-extension cap) is
/// protected, and a non-origin cell there is
/// withheld; below the height, a non-snow top, a
/// namespace near-miss, and no profile protect
/// nothing. The origin on the cap -- at the height
/// and above it -- is still surface-protected by
/// the predicate yet kept by the verdict, exactly
/// unlike every neighbour / same-column-other-y
/// cell, which stays withheld. The stateful
/// snow-layer spellings are then pinned at that
/// same intersection explicitly: origin exempt,
/// every neighbour withheld.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn spill_snow_cap_surface_profile_origin_exempt_only_pin() {
    let origin = [15, 62, 15];
    let pos = [16, 62, 15];
    for top in [
        "snow",
        "minecraft:snow",
        "snow_block",
        "minecraft:snow_block",
        "snow_layer",
        "minecraft:snow_layer",
        "minecraft:snow_layer[height=0,covered_bit=0]",
        "snow_layer[height=7,covered_bit=1]",
        "powder_snow",
        "minecraft:powder_snow",
    ] {
        // At and above the profile height: cap.
        for height in [pos[1], pos[1] - 1, pos[1] - 4] {
            assert!(
                blue_ice_spill_surface_snow_cap(
                    top, height, pos),
                "{top} height {height}");
            assert!(
                blue_ice_spill_surface_protected(
                    pos, origin, Some((top, height))),
                "{top} height {height}");
            assert!(
                !blue_ice_spill_kept(
                    pos, origin,
                    blue_ice_spill_surface_protected(
                        pos, origin,
                        Some((top, height)))),
                "{top} height {height} must withhold");
        }
        // Below the cap (profile height above the
        // spill y): not protected, spills.
        assert!(
            !blue_ice_spill_surface_snow_cap(
                top, pos[1] + 1, pos),
            "{top} under cap");
        assert!(blue_ice_spill_kept(
            pos, origin,
            blue_ice_spill_surface_protected(
                pos, origin, Some((top, pos[1] + 1)))),
            "{top} under cap must spill");
    }
    // Non-snow top, namespace near-miss and no
    // profile protect nothing at any height.
    for top in [
        "minecraft:packed_ice",
        "minecraft:ice",
        "minecraft:water",
        "minecraft:blue_ice",
        "minecraft:minecraft:snow",
        "snowjunk",
        "minecraft:stone",
    ] {
        for height in [pos[1] - 4, pos[1], pos[1] + 1] {
            assert!(
                !blue_ice_spill_surface_protected(
                    pos, origin, Some((top, height))),
                "{top} height {height}");
        }
    }
    assert!(!blue_ice_spill_surface_protected(
        pos, origin, None));
    assert!(blue_ice_spill_kept(pos, origin, false));
    assert!(!blue_ice_spill_kept(pos, origin, true));
    // Origin exempt only: on the cap at the profile
    // height and above it (height origin y - 4, the
    // iceberg-extension cap) the origin is still
    // surface-protected by the predicate, yet the
    // keep verdict admits it, whether protection
    // comes from the surface half or any other half.
    for height in [origin[1], origin[1] - 1,
                   origin[1] - 4] {
        assert!(blue_ice_spill_surface_snow_cap(
            "minecraft:snow", height, origin));
        assert!(blue_ice_spill_surface_protected(
            origin, origin,
            Some(("minecraft:snow", height))));
        assert!(blue_ice_spill_kept(
            origin, origin,
            blue_ice_spill_surface_protected(
                origin, origin,
                Some(("minecraft:snow", height)))),
            "origin exempt at height {height}");
        assert!(blue_ice_spill_kept(
            origin, origin, true));
    }
    assert!(blue_ice_spill_kept(origin, origin, false));
    // Neighbours and the same column at other y
    // stay protected too.
    for cell in [
        [14, 62, 15], [16, 62, 15], [15, 62, 14],
        [15, 62, 16], [15, 61, 15], [15, 63, 15],
        [16, 63, 16],
    ] {
        assert!(
            blue_ice_spill_surface_protected(
                cell, origin,
                Some(("minecraft:snow_layer", 61))),
            "{cell:?} must stay protected");
        assert!(
            !blue_ice_spill_kept(
                cell, origin,
                blue_ice_spill_surface_protected(
                    cell, origin,
                    Some(("minecraft:snow_layer", 61)))),
            "{cell:?} must withhold");
    }
    // Stateful snow-layer cap, specifically: the
    // origin exemption and the neighbour
    // withholding above were pinned for plain
    // `snow` / bare `snow_layer` respectively, so
    // a stateful spelling (`height`/`covered_bit`)
    // could have split the verdict -- exempting
    // neighbours or withholding the origin --
    // unnoticed. At the profile height and above
    // it (iceberg-extension cap) the predicate
    // protects the origin yet the verdict keeps
    // it, while every neighbour stays withheld;
    // below the cap a neighbour spills as usual.
    for top in [
        "snow_layer[height=0]",
        "minecraft:snow_layer[height=0,covered_bit=0]",
        "snow_layer[height=7,covered_bit=1]",
        "minecraft:snow_layer[height=7,covered_bit=1]",
    ] {
        for height in [origin[1], origin[1] - 4] {
            assert!(
                blue_ice_spill_surface_protected(
                    origin, origin,
                    Some((top, height))),
                "{top} height {height} origin cap");
            assert!(
                blue_ice_spill_kept(
                    origin, origin,
                    blue_ice_spill_surface_protected(
                        origin, origin,
                        Some((top, height)))),
                "{top} height {height} origin exempt");
            for cell in [
                [14, 62, 15], [16, 62, 15],
                [15, 62, 14], [15, 62, 16],
                [15, 63, 15], [16, 63, 16],
            ] {
                assert!(
                    blue_ice_spill_surface_protected(
                        cell, origin,
                        Some((top, height))),
                    "{top} height {height} {cell:?}");
                assert!(
                    !blue_ice_spill_kept(
                        cell, origin,
                        blue_ice_spill_surface_protected(
                            cell, origin,
                            Some((top, height)))),
                    "{top} height {height} {cell:?} \
                     must withhold");
            }
        }
        assert!(
            !blue_ice_spill_surface_protected(
                pos, origin, Some((top, pos[1] + 1))),
            "{top} neighbour under cap");
        assert!(blue_ice_spill_kept(
            pos, origin,
            blue_ice_spill_surface_protected(
                pos, origin, Some((top, pos[1] + 1)))),
            "{top} neighbour under cap must spill");
    }
}

/// Pin (spill-protection slice): the snow-cap
/// origin exemption holds at extreme heights,
/// where a height-difference or `height + 1` /
/// `y - 1` formulation would overflow. At the
/// profile height and above it -- `i32::MIN`,
/// the build floor / ceiling, and `i32::MAX`
/// included -- the predicate still protects the
/// origin yet the keep verdict admits it, while
/// a same-height neighbour stays withheld.
/// Under the cap (profile height above the
/// spill y, up to `i32::MAX` over an
/// `i32::MIN` origin) nothing is protected and
/// both spill; a non-snow top at the extremes
/// likewise protects nothing. No arithmetic on
/// the heights is needed to state any of this.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn spill_snow_cap_origin_exempt_extreme_heights_pin() {
    // (origin y, profile height): at / above cap.
    let capped = [
        (i32::MIN, i32::MIN),
        (i32::MIN + 1, i32::MIN),
        (-64, -64),
        (-64, -65),
        (0, i32::MIN),
        (320, 320),
        (320, 319),
        (i32::MAX, i32::MAX),
        (i32::MAX, i32::MAX - 1),
        (i32::MAX, i32::MIN),
    ];
    // Under the cap: profile height above the y.
    let under = [
        (i32::MIN, i32::MIN + 1),
        (i32::MIN, i32::MAX),
        (-65, -64),
        (0, i32::MAX),
        (319, 320),
        (i32::MAX - 1, i32::MAX),
    ];
    for top in [
        "minecraft:snow",
        "minecraft:snow_layer[height=0,covered_bit=0]",
    ] {
        for (y, height) in capped {
            let origin = [15, y, 15];
            let neighbour = [16, y, 15];
            assert!(
                blue_ice_spill_surface_snow_cap(
                    top, height, origin),
                "{top} y {y} height {height} origin cap");
            assert!(
                blue_ice_spill_surface_protected(
                    origin, origin,
                    Some((top, height))),
                "{top} y {y} height {height} origin cap");
            assert!(
                blue_ice_spill_kept(
                    origin, origin,
                    blue_ice_spill_surface_protected(
                        origin, origin,
                        Some((top, height)))),
                "{top} y {y} height {height}                  origin exempt");
            assert!(
                blue_ice_spill_surface_protected(
                    neighbour, origin,
                    Some((top, height))),
                "{top} y {y} height {height}                  neighbour cap");
            assert!(
                !blue_ice_spill_kept(
                    neighbour, origin,
                    blue_ice_spill_surface_protected(
                        neighbour, origin,
                        Some((top, height)))),
                "{top} y {y} height {height}                  neighbour must withhold");
        }
        for (y, height) in under {
            let origin = [15, y, 15];
            let neighbour = [16, y, 15];
            for cell in [origin, neighbour] {
                assert!(
                    !blue_ice_spill_surface_snow_cap(
                        top, height, cell),
                    "{top} y {y} height {height}                      {cell:?} under cap");
                assert!(
                    !blue_ice_spill_surface_protected(
                        cell, origin,
                        Some((top, height))),
                    "{top} y {y} height {height}                      {cell:?} under cap");
                assert!(
                    blue_ice_spill_kept(
                        cell, origin,
                        blue_ice_spill_surface_protected(
                            cell, origin,
                            Some((top, height)))),
                    "{top} y {y} height {height}                      {cell:?} under cap must spill");
            }
        }
    }
    // Non-snow top at the extremes protects
    // nothing; origin and neighbour both spill.
    for (y, height) in [
        (i32::MIN, i32::MIN),
        (i32::MAX, i32::MIN),
        (i32::MAX, i32::MAX),
    ] {
        let origin = [15, y, 15];
        for cell in [origin, [16, y, 15]] {
            assert!(
                !blue_ice_spill_surface_protected(
                    cell, origin,
                    Some(("minecraft:packed_ice", height))),
                "y {y} height {height} {cell:?} non-snow");
            assert!(blue_ice_spill_kept(
                cell, origin,
                blue_ice_spill_surface_protected(
                    cell, origin,
                    Some(("minecraft:packed_ice", height)))),
                "y {y} height {height} {cell:?}                  non-snow must spill");
        }
    }
}

/// Pin (spill-protection replay slice): the
/// non-origin snow-cap profile withholding and
/// the origin exemption are replay-stable, not
/// first-pass-only. Replaying the same merged
/// hand-off -- origin and cap cells duplicated
/// and interleaved, as collected across home /
/// neighbour replays -- through the dedupe +
/// spill-keep lane must keep the origin exactly
/// once and an under-cap non-origin cell, and
/// must withhold every non-origin cap cell on
/// every round, for every snow spelling at and
/// above the profile height. A protection or
/// exemption consumed by the first evaluation
/// (a kept cap cell, or a withheld origin, on
/// a later replay) fails here.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn spill_snow_cap_non_origin_profile_origin_exempt_replay_pin(
) {
    let origin = [15, 62, 15];
    let cap_cells = [
        [14, 62, 15], [16, 62, 15],
        [15, 62, 14], [15, 62, 16],
        [15, 63, 15], [16, 63, 16],
    ];
    for top in [
        "snow",
        "minecraft:snow_block",
        "snow_layer[height=0]",
        "minecraft:snow_layer[height=7,covered_bit=1]",
        "minecraft:powder_snow",
    ] {
        for height in
            [origin[1], origin[1] - 1, origin[1] - 4]
        {
            // Under the cap: profile above its y.
            let under = [17, height - 1, 15];
            let kept_lane =
                |merged: &[[i32; 3]]| -> Vec<[i32; 3]> {
                    let mut seen: HashSet<[i32; 3]> =
                        HashSet::new();
                    merged
                        .iter()
                        .copied()
                        .filter(|pos| seen.insert(*pos))
                        .filter(|&pos| {
                            blue_ice_spill_kept(
                                pos, origin,
                                blue_ice_spill_surface_protected(
                                    pos, origin,
                                    Some((top, height))))
                        })
                        .collect()
                };
            // One hand-off: origin, cap cells and
            // the under-cap cell, then duplicates
            // interleaved in reverse.
            let mut hand_off = vec![origin];
            hand_off.extend(cap_cells);
            hand_off.push(under);
            hand_off.push(origin);
            hand_off.extend(
                cap_cells.iter().rev().copied());
            hand_off.push(under);
            // Three replay rounds (middle reversed),
            // merged as an integrator collecting
            // across replays would hold them.
            let mut merged = Vec::new();
            for round in 0..3 {
                let replay: Vec<[i32; 3]> =
                    if round == 1 {
                        hand_off
                            .iter()
                            .rev()
                            .copied()
                            .collect()
                    } else {
                        hand_off.clone()
                    };
                // First-seen order: the reversed
                // round meets `under` before the
                // origin, the others origin first.
                let want = if round == 1 {
                    vec![under, origin]
                } else {
                    vec![origin, under]
                };
                assert_eq!(
                    kept_lane(&replay), want,
                    "{top} height {height} round {round}");
                // The predicate / verdict themselves
                // are unchanged on every replay: the
                // origin stays protected yet exempt,
                // every non-origin cap cell stays
                // withheld, the under-cap cell spills.
                assert!(
                    blue_ice_spill_surface_protected(
                        origin, origin,
                        Some((top, height))),
                    "{top} height {height} round {round} \
                     origin cap");
                assert!(
                    blue_ice_spill_kept(
                        origin, origin,
                        blue_ice_spill_surface_protected(
                            origin, origin,
                            Some((top, height)))),
                    "{top} height {height} round {round} \
                     origin exempt");
                for cell in cap_cells {
                    assert!(
                        blue_ice_spill_surface_protected(
                            cell, origin,
                            Some((top, height))),
                        "{top} height {height} round \
                         {round} {cell:?} cap");
                    assert!(
                        !blue_ice_spill_kept(
                            cell, origin,
                            blue_ice_spill_surface_protected(
                                cell, origin,
                                Some((top, height)))),
                        "{top} height {height} round \
                         {round} {cell:?} must withhold");
                }
                assert!(
                    !blue_ice_spill_surface_protected(
                        under, origin,
                        Some((top, height))),
                    "{top} height {height} round {round} \
                     under cap");
                merged.extend(replay);
            }
            assert_eq!(
                kept_lane(&merged),
                vec![origin, under],
                "{top} height {height} merged replays");
        }
    }
}

/// Pin (spill-protection slice): snow-cap
/// protection is spelling-exact yet fail-closed.
/// Stateful spellings of every snow-family member
/// protect, not only the `snow_layer` forms pinned
/// above (`snow` / `snow_block` / `powder_snow`
/// with a state suffix, bare and prefixed), and a
/// malformed snow spelling (unclosed / empty /
/// repeated / non-canonical state, trailing junk)
/// still protects: the base name matches and the
/// classifier fails closed to `Other`, so spill is
/// withheld rather than stamped over a cap whose
/// spelling this lane cannot parse. Near-miss
/// spellings never protect -- case variants,
/// padding, empty namespace segments, and longer
/// names sharing a snow prefix -- so protection
/// cannot leak onto ordinary terrain. The verdict
/// depends only on (top, height, y): x/z (extremes
/// included) and the `origin` argument to the
/// surface predicate never change it; the origin
/// exemption stays in the keep verdict alone, for
/// the exact origin cell only. The y threshold is
/// exactly `y >= height`, swept across the build
/// range, not `y == height` or `y > height`.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn spill_snow_cap_spelling_exact_fail_closed_pin() {
    let origin = [15, 62, 15];
    let pos = [16, 62, 15];
    // Stateful + malformed snow spellings protect
    // at and above the profile height; a
    // non-origin cell is withheld, the origin
    // itself stays exempt, and under the cap
    // (height above the spill y) nothing protects.
    for top in [
        "snow[height=0]",
        "minecraft:snow[covered_bit=1]",
        "snow_block[foo=bar]",
        "minecraft:snow_block[height=7]",
        "powder_snow[height=0]",
        "minecraft:powder_snow[covered_bit=0]",
        "snow_layer[",
        "snow_layer[]",
        "snow_layer[height=]",
        "snow[height=0]junk",
        "snow_layer[height=0,height=1]",
        "minecraft:powder_snow[height=00]",
        "snow_block[foo=bar",
    ] {
        for height in [62, 58] {
            assert!(
                blue_ice_spill_surface_snow_cap(
                    top, height, pos),
                "{top} height {height} must protect");
            assert!(
                blue_ice_spill_surface_protected(
                    pos, origin, Some((top, height))),
                "{top} height {height} must protect");
            assert!(
                !blue_ice_spill_kept(
                    pos, origin,
                    blue_ice_spill_surface_protected(
                        pos, origin,
                        Some((top, height)))),
                "{top} height {height} must withhold");
            assert!(
                blue_ice_spill_surface_protected(
                    origin, origin,
                    Some((top, height))),
                "{top} height {height} origin cap");
            assert!(
                blue_ice_spill_kept(
                    origin, origin,
                    blue_ice_spill_surface_protected(
                        origin, origin,
                        Some((top, height)))),
                "{top} height {height} origin exempt");
        }
        assert!(
            !blue_ice_spill_surface_protected(
                pos, origin, Some((top, 63))),
            "{top} under cap must not protect");
        assert!(blue_ice_spill_kept(
            pos, origin,
            blue_ice_spill_surface_protected(
                pos, origin, Some((top, 63)))),
            "{top} under cap must spill");
    }
    // Near misses never protect, at any height,
    // and the spill cell is kept.
    for top in [
        "",
        "minecraft:",
        ":snow",
        "snow:",
        "minecraft:snow:extra",
        "Snow",
        "SNOW",
        "Minecraft:snow",
        "minecraft:Snow",
        " snow",
        "snow ",
        "minecraft: snow",
        "minecraft:snow_layer ",
        "snow_layer2",
        "snow_layers",
        "powder_snow_block",
        "snowy",
        "[height=0]",
    ] {
        for height in [58, 62, 63] {
            assert!(
                !blue_ice_spill_surface_snow_cap(
                    top, height, pos),
                "{top:?} height {height} near miss");
            assert!(
                !blue_ice_spill_surface_protected(
                    pos, origin, Some((top, height))),
                "{top:?} height {height} near miss");
            assert!(
                blue_ice_spill_kept(
                    pos, origin,
                    blue_ice_spill_surface_protected(
                        pos, origin,
                        Some((top, height)))),
                "{top:?} height {height} must spill");
        }
    }
    // Column and origin invariance: x/z never
    // enter the verdict (no arithmetic on them,
    // extremes included), and the surface
    // predicate's `origin` argument -- the cell
    // itself, the real origin, an extreme, zero --
    // never changes it; only the keep verdict
    // exempts, and only the exact origin cell.
    let top = "minecraft:snow_layer[height=0]";
    for cell in [
        [i32::MIN, 62, i32::MAX],
        [i32::MAX, 62, i32::MIN],
        [0, 62, 0],
        [-1000, 62, 1000],
    ] {
        assert!(
            blue_ice_spill_surface_protected(
                cell, origin, Some((top, 62))),
            "{cell:?} must stay protected");
        assert!(
            !blue_ice_spill_kept(
                cell, origin,
                blue_ice_spill_surface_protected(
                    cell, origin, Some((top, 62)))),
            "{cell:?} must withhold");
        for any_origin in [
            cell,
            origin,
            [i32::MIN, i32::MIN, i32::MAX],
            [0, 0, 0],
        ] {
            assert!(
                blue_ice_spill_surface_protected(
                    cell, any_origin,
                    Some((top, 62))),
                "{cell:?} origin {any_origin:?}");
            assert!(
                !blue_ice_spill_surface_protected(
                    cell, any_origin, None),
                "{cell:?} origin {any_origin:?} \
                 no profile");
            assert!(
                !blue_ice_spill_surface_protected(
                    cell, any_origin,
                    Some((top, 63))),
                "{cell:?} origin {any_origin:?} \
                 under cap");
        }
    }
    // Exact y threshold across the build range:
    // protected iff y reaches the profile height.
    for y in -70..=70 {
        assert_eq!(
            blue_ice_spill_surface_snow_cap(
                "minecraft:snow", 62, [16, y, 15]),
            y >= 62,
            "y {y}");
    }
}

/// Regression (stamp-report slice): a border blob
/// replayed on the same guard must not defer the
/// same cell twice. Deferred cells are released,
/// so before the once-per-guard marker a home
/// replay re-deferred every cross-border cell and
/// a neighbour-chunk replay re-deferred the part
/// of the blob still cross-border there (south /
/// diagonal cells from the east chunk); an
/// integrator collecting `deferred` across
/// replays got duplicates. The owning chunk must
/// still land its deferred cells as fresh local
/// stamps, and `reset` must re-arm deferral.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn deferred_cells_not_duplicated_on_replay() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    let origin = [15, 62, 15];
    let mut saw_deferred = false;
    let mut saw_landing = false;
    for seed in 0..50 {
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let home =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        assert!(home.placed, "seed {seed}: {home:?}");
        let mut handed_off: HashSet<[i32; 3]> =
            HashSet::new();
        for &pos in &home.deferred {
            assert!(handed_off.insert(pos),
                "seed {seed}: {pos:?} deferred \
                 twice in one report: {home:?}");
            assert!(home.clipped.contains(&pos),
                "seed {seed}: {home:?}");
            assert!(!guard.is_stamped_blue(pos),
                "seed {seed}: deferred {pos:?} \
                 claimed");
        }
        saw_deferred |= !home.deferred.is_empty();
        // Home replay, same seed and guard: cells
        // may re-clip for audit, never re-defer.
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let replay =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        for &pos in &replay.deferred {
            assert!(handed_off.insert(pos),
                "seed {seed}: {pos:?} re-deferred \
                 on home replay: {replay:?}");
        }
        // East-neighbour replay: its local cells
        // land (deferred cells included, claimed),
        // and the still-cross-border remainder
        // must not re-defer either.
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let east =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 1, 0, &mut rng, &mut guard,
                base);
        for &pos in &east.deferred {
            assert!(handed_off.insert(pos),
                "seed {seed}: {pos:?} re-deferred \
                 on neighbour replay: {east:?}");
        }
        for &pos in &east.cells {
            assert!(guard.is_stamped_blue(pos),
                "seed {seed}: landed {pos:?} \
                 unclaimed");
            saw_landing |= home.deferred.contains(&pos);
        }
        // Further replays (south, diagonal, home
        // again): markers must survive every
        // claim+release cycle, not just the first
        // replay, so no position is ever handed off
        // twice however often the blob is replayed.
        for (cx, cz) in [(0, 1), (1, 1), (0, 0), (1, 0)] {
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let again =
                blue_ice_stamp_report_in_chunk_overworld(
                    origin, cx, cz, &mut rng, &mut guard,
                    base);
            for &pos in &again.deferred {
                assert!(handed_off.insert(pos),
                    "seed {seed}: {pos:?} re-deferred \
                     on replay ({cx}, {cz}): {again:?}");
            }
        }
        // Reset re-arms: the identical home attempt
        // defers exactly the original set again.
        guard.reset();
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let rearmed =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        assert_eq!(rearmed.deferred, home.deferred,
            "seed {seed}");
        assert_eq!(rearmed.cells, home.cells,
            "seed {seed}");
    }
    assert!(saw_deferred, "border growth never deferred");
    assert!(saw_landing,
        "deferred cell never landed in neighbour");
}

/// Pin (deferred-replay slice): the hand-off
/// dedupe is keyed by POSITION, not by origin
/// or seed. Every replay pin above replays the
/// identical seed, so a dedupe that remembered
/// only "this origin already deferred" (or
/// suppressed a whole second attempt) would
/// pass them while dropping genuinely new
/// spill. Here a second attempt at the same
/// origin/chunk on the same guard runs a
/// DIFFERENT seed (a different blob): its
/// `deferred` must be exactly its cross-border
/// `clipped` set minus the first hand-off --
/// overlapping spill positions are not handed
/// off twice, new spill positions still are,
/// neither subset swallowed by the other --
/// and afterwards replaying either seed
/// defers nothing, with every handed-off
/// position still marker-carrying and
/// unclaimed until it lands.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn deferred_replay_dedupe_position_keyed_across_seeds_pin() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    let origin = [15, 62, 15];
    let mut saw_overlap = false;
    let mut saw_new_spill = false;
    for seed in 0..50 {
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let home =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        if home.deferred.is_empty() {
            continue;
        }
        let mut handed_off: HashSet<[i32; 3]> =
            HashSet::new();
        for &pos in &home.deferred {
            assert!(handed_off.insert(pos),
                "seed {seed}: {pos:?} deferred twice in first report");
        }
        // Different seed, same origin/chunk/guard:
        // a different blob whose spill partly
        // overlaps the first hand-off.
        let mut rng = horizon_core::random::
            LegacyRandom::new(seed + 1000);
        let second =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        assert!(second.placed, "seed {seed}: {second:?}");
        // Exact complement: new spill defers,
        // already-handed-off spill does not.
        let want_deferred: Vec<[i32; 3]> = second
            .clipped
            .iter()
            .copied()
            .filter(|pos| !handed_off.contains(pos))
            .collect();
        assert_eq!(second.deferred, want_deferred,
            "seed {seed}: cross-seed deferred is not clipped minus first hand-off: {second:?}");
        assert_eq!(second.counts().deferred,
            want_deferred.len(), "seed {seed}");
        saw_overlap |= second.clipped.iter()
            .any(|pos| handed_off.contains(pos));
        saw_new_spill |= !second.deferred.is_empty();
        for &pos in &second.deferred {
            assert!(handed_off.insert(pos),
                "seed {seed}: {pos:?} handed off twice across seeds");
        }
        // Every handed-off position from either
        // seed carries the marker, none claimed.
        for &pos in &handed_off {
            assert!(guard.prior.contains_key(&pos),
                "seed {seed}: {pos:?} handed off without marker");
            assert!(!guard.is_stamped_blue(pos),
                "seed {seed}: {pos:?} deferred but claimed");
        }
        // Replaying either seed now defers
        // nothing: the first hand-off was not
        // consumed by the second attempt, and
        // the second hand-off is marked too.
        for replay_seed in [seed, seed + 1000, seed] {
            let mut rng = horizon_core::random::
                LegacyRandom::new(replay_seed);
            let replay =
                blue_ice_stamp_report_in_chunk_overworld(
                    origin, 0, 0, &mut rng,
                    &mut guard, base);
            assert!(replay.deferred.is_empty(),
                "seed {seed} replay {replay_seed}: re-deferred {replay:?}");
            assert_eq!(replay.counts().deferred, 0,
                "seed {seed} replay {replay_seed}");
            for &pos in &replay.clipped {
                assert!(handed_off.contains(&pos),
                    "seed {seed} replay {replay_seed}: {pos:?} clipped outside both hand-offs: {replay:?}");
            }
        }
    }
    assert!(saw_overlap,
        "no cross-seed spill overlap; position-keyed dedupe unexercised");
    assert!(saw_new_spill,
        "second seed never deferred new spill; complement pin unexercised");
}

/// Pin (spill slice): the deferred replay dedupe
/// re-marks EVERY cross-border clipped cell, not
/// only the newly deferred subset. Two consecutive
/// home replays must both re-clip the original
/// deferred set for audit while deferring nothing,
/// and a following neighbour replay must not
/// re-defer any of it either -- if the re-mark
/// covered only the post-retain `deferred` (empty
/// on replay), the second replay would hand the
/// same cells off again. The re-clipped audit
/// bucket is exact, not a superset: each home
/// replay re-clips precisely the original
/// `clipped` set and lands nothing fresh, and no
/// later replay (neighbour, south, diagonal, home
/// again) defers anything at all -- not even a
/// cell outside the original hand-off -- with its
/// `clipped` remainder inside that hand-off.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn deferred_replay_remark_clipped_cells_pin() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    let origin = [15, 62, 15];
    let mut saw_deferred = false;
    for seed in 0..50 {
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let home =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        if home.deferred.is_empty() {
            continue;
        }
        saw_deferred = true;
        // Spill buckets are duplicate-free and
        // deferred stays inside clipped.
        let mut clipped = home.clipped.clone();
        clipped.sort_unstable();
        clipped.dedup();
        assert_eq!(clipped, home.clipped,
            "seed {seed}: {home:?}");
        for &pos in &home.deferred {
            assert!(home.clipped.contains(&pos),
                "seed {seed}: {home:?}");
        }
        // Direct marker pin: every deferred cell
        // carries the already-deferred `prior`
        // marker and no stamped-blue claim.
        for &pos in &home.deferred {
            assert!(guard.prior.contains_key(&pos),
                "seed {seed}: {pos:?} deferred \
                 without marker");
            assert!(!guard.is_stamped_blue(pos),
                "seed {seed}: {pos:?} deferred \
                 but claimed");
        }
        for replay_no in 0..2 {
            let mut rng = horizon_core::random::
                LegacyRandom::new(seed);
            let replay =
                blue_ice_stamp_report_in_chunk_overworld(
                    origin, 0, 0, &mut rng, &mut guard,
                    base);
            assert!(replay.deferred.is_empty(),
                "seed {seed} replay {replay_no}:                  re-deferred {replay:?}");
            assert_eq!(replay.counts().deferred, 0,
                "seed {seed} replay {replay_no}");
            // Exact re-clip: the audit bucket is
            // precisely the original clipped set
            // (deferred included, nothing extra,
            // nothing dropped by the re-mark), and
            // no home cell lands fresh twice.
            assert_eq!(replay.clipped, home.clipped,
                "seed {seed} replay {replay_no}: \
                 {replay:?}");
            assert_eq!(replay.counts().clipped,
                home.counts().clipped,
                "seed {seed} replay {replay_no}");
            assert!(replay.cells.is_empty(),
                "seed {seed} replay {replay_no}: \
                 fresh re-landing {replay:?}");
        }
        // The marker must survive both home
        // replays (re-marked, not consumed by
        // the claim+release cycle): a re-mark
        // covering only post-retain `deferred`
        // (empty here) would leave these cells
        // unmarked for the neighbour replay.
        for &pos in &home.deferred {
            assert!(guard.prior.contains_key(&pos),
                "seed {seed}: {pos:?} marker \
                 consumed by home replay");
            assert!(!guard.is_stamped_blue(pos),
                "seed {seed}: {pos:?} claimed \
                 by home replay");
        }
        // Neighbour replay after both home replays:
        // the re-marked clipped set still does not
        // re-defer its cross-border remainder.
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let east =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 1, 0, &mut rng, &mut guard,
                base);
        // Nothing defers at all here, not even a
        // cell outside the original hand-off, and
        // the still-cross-border clipped remainder
        // stays inside that hand-off.
        assert!(east.deferred.is_empty(),
            "seed {seed}: deferred on neighbour \
             replay: {east:?}");
        for &pos in &east.clipped {
            assert!(home.deferred.contains(&pos),
                "seed {seed}: {pos:?} clipped on \
                 neighbour replay outside the \
                 original hand-off: {east:?}");
        }
        // Further replays (south, diagonal, home
        // again): no original deferred cell is
        // handed off again, landed ones stay
        // claimed, and every not-yet-landed one
        // still carries its marker afterwards.
        let mut landed: HashSet<[i32; 3]> =
            east.cells.iter().copied()
                .filter(|pos| {
                    home.deferred.contains(pos)
                })
                .collect();
        for (cx, cz) in [(0, 1), (1, 1), (0, 0)] {
            let mut rng = horizon_core::random::
                LegacyRandom::new(seed);
            let again =
                blue_ice_stamp_report_in_chunk_overworld(
                    origin, cx, cz, &mut rng,
                    &mut guard, base);
            assert!(again.deferred.is_empty(),
                "seed {seed}: deferred on replay \
                 ({cx}, {cz}): {again:?}");
            for &pos in &again.clipped {
                assert!(
                    home.deferred.contains(&pos),
                    "seed {seed}: {pos:?} clipped \
                     on replay ({cx}, {cz}) outside \
                     the original hand-off: \
                     {again:?}");
            }
            landed.extend(
                again.cells.iter().copied()
                    .filter(|pos| {
                        home.deferred.contains(pos)
                    }));
            for &pos in &home.deferred {
                if landed.contains(&pos) {
                    assert!(
                        guard.is_stamped_blue(pos),
                        "seed {seed}: landed \
                         {pos:?} unclaimed after \
                         replay ({cx}, {cz})");
                } else {
                    assert!(
                        guard.prior
                            .contains_key(&pos),
                        "seed {seed}: {pos:?} \
                         marker lost on replay \
                         ({cx}, {cz})");
                    assert!(
                        !guard.is_stamped_blue(pos),
                        "seed {seed}: {pos:?} \
                         claimed without landing \
                         on replay ({cx}, {cz})");
                }
            }
        }
    }
    assert!(saw_deferred,
        "border growth never deferred; re-mark          pin unexercised");
}


/// Pin (deferred-exact slice): on one guard,
/// every replay's `clipped` bucket is EXACT, not
/// merely a subset of the hand-off. The unlanded
/// remainder before a replay is the previous
/// report's `clipped`; the replay must land
/// precisely the remainder inside its chunk
/// footprint as `cells` and re-clip precisely
/// the remainder outside it -- nothing dropped
/// into `protected` / `already_blue`, nothing
/// resurrected from an earlier landing -- while
/// `deferred` stays empty (the subset relation
/// `clipped` inside the original hand-off holds
/// at every step). After the diagonal replay the
/// remainder is empty, so a final home replay
/// clips and lands nothing. A retain that also
/// shrank `clipped`, or a re-mark that consumed
/// part of the remainder, fails the exact
/// equality even though a subset check passes.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn deferred_replay_clipped_exact_empty_subset_pin() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    let origin = [15, 62, 15];
    let mut saw_deferred = false;
    let mut saw_replay_clipped = false;
    let mut saw_landing = false;
    for seed in 0..50 {
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let home =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        if home.deferred.is_empty() {
            continue;
        }
        saw_deferred = true;
        // Unlanded remainder: exactly the home
        // clipped set, handed off once.
        let mut remaining = home.clipped.clone();
        for (cx, cz) in
            [(0, 0), (1, 0), (0, 1), (1, 1), (0, 0)]
        {
            let want_cells: Vec<[i32; 3]> = remaining
                .iter()
                .copied()
                .filter(|pos| {
                    blue_ice_in_chunk_footprint(
                        *pos, cx, cz)
                })
                .collect();
            let want_clipped: Vec<[i32; 3]> =
                remaining
                    .iter()
                    .copied()
                    .filter(|pos| {
                        !blue_ice_in_chunk_footprint(
                            *pos, cx, cz)
                    })
                    .collect();
            let mut rng = horizon_core::random::
                LegacyRandom::new(seed);
            let replay =
                blue_ice_stamp_report_in_chunk_overworld(
                    origin, cx, cz, &mut rng,
                    &mut guard, base);
            assert!(replay.placed,
                "seed {seed} replay ({cx}, {cz}): \
                 {replay:?}");
            assert!(replay.deferred.is_empty(),
                "seed {seed} replay ({cx}, {cz}): \
                 re-deferred {replay:?}");
            assert_eq!(replay.counts().deferred, 0,
                "seed {seed} replay ({cx}, {cz})");
            // Exact clipped, and the subset
            // relation inside the original
            // hand-off it strengthens.
            assert_eq!(replay.clipped, want_clipped,
                "seed {seed} replay ({cx}, {cz}): \
                 {replay:?}");
            assert_eq!(replay.counts().clipped,
                want_clipped.len(),
                "seed {seed} replay ({cx}, {cz})");
            for &pos in &replay.clipped {
                assert!(home.deferred.contains(&pos),
                    "seed {seed} replay ({cx}, {cz}): \
                     {pos:?} clipped outside the \
                     original hand-off: {replay:?}");
            }
            let mut cells = replay.cells.clone();
            cells.sort_unstable();
            assert_eq!(cells, want_cells,
                "seed {seed} replay ({cx}, {cz}): \
                 {replay:?}");
            assert_eq!(replay.counts().cells,
                want_cells.len(),
                "seed {seed} replay ({cx}, {cz})");
            saw_replay_clipped |=
                !replay.clipped.is_empty();
            saw_landing |= !want_cells.is_empty();
            remaining = replay.clipped.clone();
        }
        assert!(remaining.is_empty(),
            "seed {seed}: remainder {remaining:?} \
             unlanded after every chunk replay");
    }
    assert!(saw_deferred,
        "border growth never deferred; exact \
         replay pin unexercised");
    assert!(saw_replay_clipped,
        "no replay re-clipped; exact replay pin \
         unexercised");
    assert!(saw_landing,
        "no replay landed a deferred cell; exact \
         replay pin unexercised");
}


/// Pin (spill slice): spill dedupe is a property
/// of EVERY report in a replay sequence, not
/// just the first home report. Across home,
/// home-replay, east, south, diagonal and home
/// again on one guard, `clipped` and `deferred`
/// stay sorted and duplicate-free (replace-or-
/// push at insertion, then sort + dedup),
/// `deferred` stays inside `clipped`, the fresh
/// `cells` bucket is duplicate-free and disjoint
/// from `clipped`, the counts snapshot matches
/// the deduped bucket lengths, no position is
/// handed off in `deferred` twice across the
/// whole sequence, and the stampable locals are
/// duplicate-free in-range triples. A dedupe
/// that only held on the first attempt, or a
/// count taken before dedupe, fails here.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn spill_buckets_dedupe_sorted_disjoint_across_replays_pin() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    let origin = [15, 62, 15];
    let mut saw_deferred = false;
    let mut saw_replay_clipped = false;
    for seed in 0..50 {
        let mut guard = BlueIceStampGuard::new();
        let mut handed_off: HashSet<[i32; 3]> =
            HashSet::new();
        for (step, (cx, cz)) in [(0, 0), (0, 0),
            (1, 0), (0, 1), (1, 1), (0, 0)]
            .into_iter().enumerate()
        {
            let mut rng = horizon_core::random::
                LegacyRandom::new(seed);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    origin, cx, cz, &mut rng,
                    &mut guard, base);
            assert!(report.placed,
                "seed {seed} step {step}: {report:?}");
            for bucket in
                [&report.clipped, &report.deferred]
            {
                let mut sorted = bucket.clone();
                sorted.sort_unstable();
                sorted.dedup();
                assert!(sorted == *bucket,
                    "seed {seed} step {step}: spill \
                     bucket not sorted/deduped: \
                     {report:?}");
            }
            for &pos in &report.deferred {
                assert!(report.clipped.contains(&pos),
                    "seed {seed} step {step}: \
                     {pos:?} deferred outside \
                     clipped: {report:?}");
                assert!(handed_off.insert(pos),
                    "seed {seed} step {step}: \
                     {pos:?} handed off twice: \
                     {report:?}");
            }
            let mut seen: HashSet<[i32; 3]> =
                HashSet::new();
            for &pos in &report.cells {
                assert!(seen.insert(pos),
                    "seed {seed} step {step}: \
                     {pos:?} twice in cells: \
                     {report:?}");
                assert!(!report.clipped.contains(&pos),
                    "seed {seed} step {step}: \
                     {pos:?} in cells and clipped: \
                     {report:?}");
            }
            let counts = report.counts();
            assert_eq!(counts.cells,
                report.cells.len(),
                "seed {seed} step {step}");
            assert_eq!(counts.clipped,
                report.clipped.len(),
                "seed {seed} step {step}");
            assert_eq!(counts.deferred,
                report.deferred.len(),
                "seed {seed} step {step}");
            let mut locals_seen: HashSet<(i32, i32, i32)> =
                HashSet::new();
            for local in
                report.local_stamp_cells(cx, cz)
            {
                assert!(locals_seen.insert(local),
                    "seed {seed} step {step}: \
                     local {local:?} twice");
                assert!((0..16).contains(&local.0)
                    && (0..16).contains(&local.2),
                    "seed {seed} step {step}: \
                     local {local:?} out of range");
            }
            saw_deferred |= !report.deferred.is_empty();
            saw_replay_clipped |= step > 0
                && !report.clipped.is_empty();
        }
    }
    assert!(saw_deferred,
        "border growth never deferred; spill \
         dedupe pin unexercised");
    assert!(saw_replay_clipped,
        "no replay re-clipped spill; replay \
         dedupe pin unexercised");
}


/// Pin (border spill dedupe slice): the spill
/// dedupe pin above runs on chunk (0, 0) with
/// east/south/diagonal spill only; the negative
/// home chunk (-1, -1) -- origin (-1, 62, -1) on
/// its south-east corner, spill crossing x=0
/// and z=0 into (0, -1), (-1, 0) and (0, 0) --
/// had only a single-report partition pin, so a
/// sign-mishandling dedupe (unsigned cast, abs,
/// truncating division in the owner/marker key)
/// could re-defer or double-count negative-
/// border spill on replay while the (0, 0) pin
/// stayed green. Across home, home-replay, east,
/// south, diagonal and home again on ONE guard:
/// every bucket stays sorted and duplicate-free,
/// `deferred` stays inside `clipped` and outside
/// the delivered chunk, only the first delivery
/// defers (the hand-off is exactly that first
/// `deferred` set, each position once), no cell
/// lands fresh twice across the sequence, the
/// counts snapshot matches the deduped bucket
/// lengths, and the stampable locals are
/// duplicate-free in-range triples.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn negative_chunk_spill_dedupe_across_replays_pin() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (0, 62, -1) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    let origin = [-1, 62, -1];
    let mut saw_deferred = false;
    let mut saw_replay_clipped = false;
    let mut saw_neighbour_landing = false;
    for seed in 0..50 {
        let mut guard = BlueIceStampGuard::new();
        let mut handed_off: Vec<[i32; 3]> = Vec::new();
        let mut landed: HashSet<[i32; 3]> =
            HashSet::new();
        let mut first_deferred: Vec<[i32; 3]> =
            Vec::new();
        for (step, (cx, cz)) in [(-1, -1), (-1, -1),
            (0, -1), (-1, 0), (0, 0), (-1, -1)]
            .into_iter().enumerate()
        {
            let mut rng = horizon_core::random::
                LegacyRandom::new(seed);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    origin, cx, cz, &mut rng,
                    &mut guard, base);
            assert!(report.placed,
                "seed {seed} step {step}: {report:?}");
            for bucket in [&report.cells,
                &report.already_blue,
                &report.protected,
                &report.clipped, &report.deferred]
            {
                let mut sorted = bucket.clone();
                sorted.sort_unstable();
                sorted.dedup();
                assert!(sorted == *bucket,
                    "seed {seed} step {step}: bucket \
                     not sorted/deduped: {report:?}");
            }
            if step == 0 {
                first_deferred =
                    report.deferred.clone();
                assert!(report.cells.contains(&origin),
                    "seed {seed}: origin clipped \
                     from its negative home chunk: \
                     {report:?}");
            } else {
                assert!(report.deferred.is_empty(),
                    "seed {seed} step {step}: \
                     re-deferred spill: {report:?}");
            }
            for &pos in &report.deferred {
                assert!(report.clipped.contains(&pos),
                    "seed {seed} step {step}: \
                     {pos:?} deferred outside \
                     clipped: {report:?}");
                assert_ne!(
                    (pos[0].div_euclid(16),
                     pos[2].div_euclid(16)),
                    (cx, cz),
                    "seed {seed} step {step}: \
                     {pos:?} deferred to its own \
                     chunk: {report:?}");
                assert!(!handed_off.contains(&pos),
                    "seed {seed} step {step}: \
                     {pos:?} handed off twice");
                handed_off.push(pos);
            }
            for &pos in &report.cells {
                assert_eq!(
                    (pos[0].div_euclid(16),
                     pos[2].div_euclid(16)),
                    (cx, cz),
                    "seed {seed} step {step}: \
                     {pos:?} landed outside the \
                     delivered chunk: {report:?}");
                assert!(!report.clipped.contains(&pos),
                    "seed {seed} step {step}: \
                     {pos:?} in cells and clipped: \
                     {report:?}");
                assert!(landed.insert(pos),
                    "seed {seed} step {step}: \
                     {pos:?} landed fresh twice");
            }
            let counts = report.counts();
            assert_eq!(counts.cells,
                report.cells.len(),
                "seed {seed} step {step}");
            assert_eq!(counts.already_blue,
                report.already_blue.len(),
                "seed {seed} step {step}");
            assert_eq!(counts.protected,
                report.protected.len(),
                "seed {seed} step {step}");
            assert_eq!(counts.clipped,
                report.clipped.len(),
                "seed {seed} step {step}");
            assert_eq!(counts.deferred,
                report.deferred.len(),
                "seed {seed} step {step}");
            let mut locals_seen:
                HashSet<(i32, i32, i32)> =
                HashSet::new();
            for local in
                report.local_stamp_cells(cx, cz)
            {
                assert!(locals_seen.insert(local),
                    "seed {seed} step {step}: \
                     local {local:?} twice");
                assert!((0..16).contains(&local.0)
                    && (0..16).contains(&local.2),
                    "seed {seed} step {step}: \
                     local {local:?} out of range");
            }
            saw_deferred |= !report.deferred.is_empty();
            saw_replay_clipped |= step > 0
                && !report.clipped.is_empty();
            saw_neighbour_landing |= step >= 2
                && !report.cells.is_empty();
        }
        handed_off.sort_unstable();
        assert_eq!(handed_off, first_deferred,
            "seed {seed}: hand-off is not exactly \
             the first delivery's deferred set");
    }
    assert!(saw_deferred,
        "negative-border growth never deferred; \
         spill dedupe pin unexercised");
    assert!(saw_replay_clipped,
        "no replay re-clipped negative-border \
         spill; replay dedupe pin unexercised");
    assert!(saw_neighbour_landing,
        "no neighbour chunk landed deferred spill; \
         dedupe pin unexercised");
}


/// Pin (border-order slice): spill delivery is
/// order-dependent in exactly one place and
/// nowhere else. On ONE guard, whichever of the
/// four corner chunks is delivered first defers
/// the whole complement of its local subset
/// (a neighbour-first delivery therefore hands
/// off origin-chunk cells too) and every later
/// delivery defers nothing, yet the landed union
/// is the identical blob, each cell landed once,
/// in all 24 orders. Checkerboard delivery
/// (home+diagonal, or east+south, skipping the
/// other colour) leaves every unlanded cell
/// inside the first hand-off, and filling the
/// skipped colour afterwards lands the rest
/// while deferring nothing new. A vacant cache
/// (fresh guard per chunk, the production shape)
/// merges nothing: the four `cells` buckets are
/// disjoint and union to the blob, but with no
/// shared marker each cell is deferred by the
/// three chunks that do not own it, so a merged
/// deferred list dedupes to the whole blob, not
/// to the spill -- merging vacant-cache reports
/// is not a substitute for one shared guard.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn border_spill_delivery_order_checkerboard_skip_vacant_cache_pin() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    let origin = [15, 62, 15];
    let chunks = [(0, 0), (1, 0), (0, 1), (1, 1)];
    let mut saw_spill = false;
    let mut saw_order_dependence = false;
    let mut saw_checkerboard_unlanded = false;
    for seed in 0..25 {
        // Reference blob: one unbounded report.
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let blob_report = blue_ice_stamp_report_overworld(
            origin, &mut rng, &mut guard, base);
        assert!(blob_report.placed, "seed {seed}");
        let mut blob = blob_report.cells.clone();
        blob.sort_unstable();
        blob.dedup();
        // Vacant cache: a fresh guard per chunk.
        let mut locals: Vec<Vec<[i32; 3]>> = Vec::new();
        let mut fresh_deferred: Vec<Vec<[i32; 3]>> =
            Vec::new();
        for &(cx, cz) in &chunks {
            let mut guard = BlueIceStampGuard::new();
            let mut rng = horizon_core::random::
                LegacyRandom::new(seed);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    origin, cx, cz, &mut rng,
                    &mut guard, base);
            assert!(report.placed, "seed {seed}");
            locals.push(report.cells);
            fresh_deferred.push(report.deferred);
        }
        let complement = |idx: usize| -> Vec<[i32; 3]> {
            blob.iter()
                .copied()
                .filter(|pos| !locals[idx].contains(pos))
                .collect()
        };
        // Vacant-cache merge: cells disjoint, union
        // exactly the blob; deferred dedupes to the
        // whole blob, three hand-offs per cell.
        let mut merged_cells: Vec<[i32; 3]> = Vec::new();
        for local in &locals {
            for &pos in local {
                assert!(!merged_cells.contains(&pos),
                    "seed {seed}: {pos:?} landed twice");
                merged_cells.push(pos);
            }
        }
        merged_cells.sort_unstable();
        assert_eq!(merged_cells, blob, "seed {seed}");
        for (idx, deferred) in
            fresh_deferred.iter().enumerate()
        {
            assert_eq!(*deferred, complement(idx),
                "seed {seed} chunk {idx}");
        }
        for &pos in &blob {
            assert_eq!(
                fresh_deferred
                    .iter()
                    .filter(|d| d.contains(&pos))
                    .count(),
                3,
                "seed {seed}: {pos:?} vacant-cache                  hand-off count");
        }
        saw_spill |= !complement(0).is_empty();
        saw_order_dependence |=
            complement(0) != complement(1);
        // All 24 delivery orders on one guard.
        for a in 0..4 {
            for b in 0..4 {
                for c in 0..4 {
                    for d in 0..4 {
                        let order = [a, b, c, d];
                        let mut seen = [false; 4];
                        let mut is_perm = true;
                        for &idx in &order {
                            if seen[idx] {
                                is_perm = false;
                            }
                            seen[idx] = true;
                        }
                        if !is_perm {
                            continue;
                        }
                        let mut guard =
                            BlueIceStampGuard::new();
                        let mut landed: Vec<[i32; 3]> =
                            Vec::new();
                        let mut handed_off: Vec<[i32; 3]> =
                            Vec::new();
                        for (step, &idx) in
                            order.iter().enumerate()
                        {
                            let (cx, cz) = chunks[idx];
                            let mut rng =
                                horizon_core::random::
                                    LegacyRandom::new(seed);
                            let report =
                                blue_ice_stamp_report_in_chunk_overworld(
                                    origin, cx, cz,
                                    &mut rng, &mut guard,
                                    base);
                            assert!(report.placed,
                                "seed {seed} {order:?}");
                            let mut cells =
                                report.cells.clone();
                            cells.sort_unstable();
                            let mut want_local =
                                locals[idx].clone();
                            want_local.sort_unstable();
                            assert_eq!(cells, want_local,
                                "seed {seed} {order:?}                                  step {step}");
                            if step == 0 {
                                assert_eq!(
                                    report.deferred,
                                    complement(idx),
                                    "seed {seed}                                      {order:?} first                                      hand-off");
                            } else {
                                assert!(
                                    report.deferred
                                        .is_empty(),
                                    "seed {seed}                                      {order:?} step                                      {step} re-deferred                                      {report:?}");
                            }
                            landed.extend(report.cells);
                            handed_off
                                .extend(report.deferred);
                        }
                        assert_eq!(landed.len(), blob.len(),
                            "seed {seed} {order:?}");
                        landed.sort_unstable();
                        assert_eq!(landed, blob,
                            "seed {seed} {order:?}");
                        assert_eq!(handed_off,
                            complement(order[0]),
                            "seed {seed} {order:?}");
                        for &pos in &blob {
                            assert!(
                                guard.is_stamped_blue(pos),
                                "seed {seed} {order:?}                                  {pos:?} unclaimed");
                        }
                    }
                }
            }
        }
        // Checkerboard skip, both colours, then
        // fill the skipped colour.
        for order in [[0, 3, 1, 2], [1, 2, 0, 3]] {
            let mut guard = BlueIceStampGuard::new();
            let mut landed: Vec<[i32; 3]> = Vec::new();
            let mut handed_off: Vec<[i32; 3]> = Vec::new();
            for (step, &idx) in order.iter().enumerate() {
                if step == 2 {
                    let unlanded: Vec<[i32; 3]> = blob
                        .iter()
                        .copied()
                        .filter(|pos| {
                            !landed.contains(pos)
                        })
                        .collect();
                    saw_checkerboard_unlanded |=
                        !unlanded.is_empty();
                    for &pos in &unlanded {
                        assert!(handed_off.contains(&pos),
                            "seed {seed} {order:?}                              skipped {pos:?} not                              handed off");
                    }
                }
                let (cx, cz) = chunks[idx];
                let mut rng = horizon_core::random::
                    LegacyRandom::new(seed);
                let report =
                    blue_ice_stamp_report_in_chunk_overworld(
                        origin, cx, cz, &mut rng,
                        &mut guard, base);
                if step == 0 {
                    assert_eq!(report.deferred,
                        complement(idx),
                        "seed {seed} {order:?}");
                } else {
                    assert!(report.deferred.is_empty(),
                        "seed {seed} {order:?} step                          {step} re-deferred");
                }
                landed.extend(report.cells);
                handed_off.extend(report.deferred);
            }
            assert_eq!(landed.len(), blob.len(),
                "seed {seed} {order:?}");
            landed.sort_unstable();
            assert_eq!(landed, blob,
                "seed {seed} {order:?}");
        }
    }
    assert!(saw_spill,
        "border growth never spilled; pin unexercised");
    assert!(saw_order_dependence,
        "first-delivery hand-off never differed;          order pin unexercised");
    assert!(saw_checkerboard_unlanded,
        "checkerboard skip never left a cell          unlanded; skip pin unexercised");
}

/// Pin (spill slice): Other and BlueIce protection
/// both survive border spill dedupe across a
/// landing replay. Corner origin on a claimed snow
/// cap (`Other`): home attempt protects the origin
/// exactly once and defers spill duplicate-free;
/// the east neighbour replay lands its share of
/// the deferred cells (now real BlueIce claims)
/// while still protecting the cap and deferring
/// nothing twice; a home replay after the landing
/// must then withhold every landed cell exactly
/// once as `already_blue` -- never re-clipped,
/// re-deferred or re-emitted fresh -- with the cap
/// still `protected` exactly once and every bucket
/// sorted and duplicate-free (replace-or-push
/// spill dedupe must not let a protected or
/// already-blue cell leak into, or double-count
/// beside, the spill buckets).
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn spill_other_and_blue_protection_survive_landing_pin() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    fn assert_deduped(
        report: &BlueIceStampReport,
        seed: i64,
        step: &str,
    ) {
        for bucket in [&report.cells,
                       &report.already_blue,
                       &report.protected,
                       &report.clipped,
                       &report.deferred] {
            let mut sorted = bucket.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(&sorted, bucket,
                "seed {seed} {step}: bucket not \
                 sorted/deduped: {report:?}");
        }
        let counts = report.counts();
        assert_eq!(counts.cells, report.cells.len(),
            "seed {seed} {step}");
        assert_eq!(counts.already_blue,
            report.already_blue.len(),
            "seed {seed} {step}");
        assert_eq!(counts.protected,
            report.protected.len(),
            "seed {seed} {step}");
        assert_eq!(counts.clipped,
            report.clipped.len(),
            "seed {seed} {step}");
        assert_eq!(counts.deferred,
            report.deferred.len(),
            "seed {seed} {step}");
    }
    let origin = [15, 62, 15];
    let mut saw_spill = false;
    let mut saw_landing = false;
    for seed in 0..200 {
        let mut guard = BlueIceStampGuard::new();
        guard.claim_stamped_cells([
            (origin, "minecraft:snow"),
            ([14, 62, 15], "minecraft:packed_ice"),
        ]);
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let home =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        assert!(home.placed, "seed {seed}: {home:?}");
        assert_eq!(home.protected, vec![origin],
            "seed {seed}: {home:?}");
        assert_deduped(&home, seed, "home");
        let mut handed_off: HashSet<[i32; 3]> =
            HashSet::new();
        for &pos in &home.deferred {
            assert!(handed_off.insert(pos),
                "seed {seed}: {pos:?} deferred twice");
            assert!(home.clipped.contains(&pos),
                "seed {seed}: {home:?}");
            assert!(!home.protected.contains(&pos)
                && !home.already_blue.contains(&pos)
                && !home.cells.contains(&pos),
                "seed {seed}: {home:?}");
        }
        saw_spill |= !home.deferred.is_empty();
        // East neighbour lands its deferred share;
        // the snow cap stays protected only and no
        // spill is handed off a second time.
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let east =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 1, 0, &mut rng, &mut guard,
                base);
        assert_eq!(east.protected, vec![origin],
            "seed {seed}: {east:?}");
        assert_deduped(&east, seed, "east");
        for &pos in &east.deferred {
            assert!(handed_off.insert(pos),
                "seed {seed}: {pos:?} re-deferred \
                 on east replay: {east:?}");
        }
        for &pos in &east.cells {
            assert!(guard.is_stamped_blue(pos),
                "seed {seed}: landed {pos:?} unclaimed");
            saw_landing |= home.deferred.contains(&pos);
        }
        // Home again after the landing: landed
        // BlueIce withholds exactly once as
        // already-blue (home and east cells alike),
        // the Other cap stays protected exactly
        // once, and nothing fresh, re-clipped or
        // re-deferred leaks out of either bucket.
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let again =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        assert_eq!(again.protected, vec![origin],
            "seed {seed}: {again:?}");
        assert!(again.cells.is_empty(),
            "seed {seed}: {again:?}");
        assert!(again.deferred.is_empty(),
            "seed {seed}: re-deferred {again:?}");
        assert_deduped(&again, seed, "home-again");
        for &pos in home.cells.iter().chain(&east.cells) {
            assert!(again.already_blue.contains(&pos),
                "seed {seed}: landed {pos:?} not \
                 already-blue: {again:?}");
            assert!(!again.clipped.contains(&pos)
                && !again.protected.contains(&pos),
                "seed {seed}: landed {pos:?} leaked \
                 beside already-blue: {again:?}");
            assert!(guard.is_stamped_blue(pos),
                "seed {seed}: landed {pos:?} unclaimed");
        }
        assert!(!guard.is_stamped_blue(origin),
            "seed {seed}");
        assert_eq!(guard.block_at(15, 62, 15),
            Some(BlueIceBlock::Other), "seed {seed}");
    }
    assert!(saw_spill,
        "corner growth never spilled; pin unexercised");
    assert!(saw_landing,
        "deferred cell never landed in neighbour");
}


/// Pin (partition-dedupe slice): ALL buckets,
/// exact, across protection, landing and replay.
/// The spill pin above checks each bucket is
/// sorted/deduped and landed cells withhold, but
/// not that the five buckets partition one blob
/// with no overlap or loss, nor the exact bucket
/// contents as cells move fresh -> deferred ->
/// landed -> already-blue. Corner origin on a
/// claimed snow cap: home fills cells/protected/
/// clipped/deferred (already-blue empty), the
/// east replay lands its deferred share and
/// repartitions home's fresh cells exactly into
/// already-blue, and a home replay after landing
/// has exactly home+east as already-blue, the
/// cap protected, east's clipped remainder
/// re-clipped and nothing fresh or re-deferred;
/// attempted cells never move. A duplicated
/// landing batch for the whole hand-off (blue,
/// then snow reversed, then packed) dedupes
/// first-write-wins, a duplicated preview then
/// withholds landed as already-blue beside the
/// protected cap exactly once each, and a final
/// replay never re-emits, re-clips, re-defers or
/// un-protects any landed/protected cell.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn all_buckets_dedupe_protection_landing_replay_exact_pin() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    fn assert_partition(
        report: &BlueIceStampReport,
        seed: i64,
        step: &str,
    ) {
        let partition = [&report.cells,
                         &report.already_blue,
                         &report.protected,
                         &report.clipped];
        for bucket in partition.into_iter()
            .chain([&report.deferred])
        {
            let mut sorted = (*bucket).clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(&sorted, bucket,
                "seed {seed} {step}: bucket not \
                 sorted/deduped: {report:?}");
        }
        // Pairwise disjoint: no cell in two
        // partition buckets (deferred is the
        // clipped subset, checked below).
        let mut seen: HashSet<[i32; 3]> =
            HashSet::new();
        for bucket in partition {
            for &pos in bucket {
                assert!(seen.insert(pos),
                    "seed {seed} {step}: {pos:?} in \
                     two buckets: {report:?}");
            }
        }
        for &pos in &report.deferred {
            assert!(report.clipped.contains(&pos),
                "seed {seed} {step}: {pos:?} \
                 deferred outside clipped: \
                 {report:?}");
        }
        let counts = report.counts();
        assert_eq!(counts.cells, report.cells.len(),
            "seed {seed} {step}");
        assert_eq!(counts.already_blue,
            report.already_blue.len(),
            "seed {seed} {step}");
        assert_eq!(counts.protected,
            report.protected.len(),
            "seed {seed} {step}");
        assert_eq!(counts.clipped,
            report.clipped.len(),
            "seed {seed} {step}");
        assert_eq!(counts.deferred,
            report.deferred.len(),
            "seed {seed} {step}");
        assert_eq!(counts.attempted_cells(), seen.len(),
            "seed {seed} {step}: attempted moved");
    }
    let origin = [15, 62, 15];
    let mut pinned = 0;
    for seed in 0..200 {
        let mut guard = BlueIceStampGuard::new();
        guard.claim_stamped_cells([
            (origin, "minecraft:snow"),
            ([14, 62, 15], "minecraft:packed_ice"),
        ]);
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let home =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let east =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 1, 0, &mut rng, &mut guard,
                base);
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let again =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        // Exercise every bucket across the
        // sequence, or this seed pins nothing.
        if home.cells.is_empty()
            || home.deferred.is_empty()
            || east.cells.is_empty()
            || again.clipped.is_empty()
        {
            continue;
        }
        for (step, report) in [("home", &home),
                               ("east", &east),
                               ("again", &again)]
        {
            assert!(report.placed,
                "seed {seed} {step}: {report:?}");
            assert_partition(report, seed, step);
            assert_eq!(report.protected, vec![origin],
                "seed {seed} {step}: {report:?}");
        }
        assert!(home.already_blue.is_empty(),
            "seed {seed}: {home:?}");
        assert!(east.deferred.is_empty(),
            "seed {seed}: re-deferred {east:?}");
        assert!(again.deferred.is_empty(),
            "seed {seed}: re-deferred {again:?}");
        assert!(again.cells.is_empty(),
            "seed {seed}: {again:?}");
        // Exact bucket migration, same blob.
        assert_eq!(east.already_blue, home.cells,
            "seed {seed}: {east:?}");
        let mut landed = home.cells.clone();
        landed.extend(east.cells.iter().copied());
        landed.sort_unstable();
        assert_eq!(again.already_blue, landed,
            "seed {seed}: {again:?}");
        assert_eq!(again.clipped, east.clipped,
            "seed {seed}: {again:?} vs {east:?}");
        assert_eq!(home.counts().attempted_cells(),
            east.counts().attempted_cells(),
            "seed {seed}");
        assert_eq!(home.counts().attempted_cells(),
            again.counts().attempted_cells(),
            "seed {seed}");
        for &pos in &east.cells {
            assert!(home.deferred.contains(&pos),
                "seed {seed}: east landed {pos:?} \
                 never deferred: {home:?}");
            assert!(guard.is_stamped_blue(pos),
                "seed {seed}: landed {pos:?} \
                 unclaimed");
        }
        for &pos in &home.deferred {
            if !east.cells.contains(&pos) {
                assert!(!guard.is_stamped_blue(pos),
                    "seed {seed}: unlanded deferred \
                     {pos:?} claimed early");
            }
        }
        // Duplicated landing batch for the whole
        // hand-off: first write (blue) wins over
        // the snow/packed repeats, count is the
        // distinct deferred set, cap untouched.
        let mut batch: Vec<([i32; 3], &str)> =
            home.deferred.iter()
                .map(|&pos| (pos, "minecraft:blue_ice"))
                .collect();
        batch.extend(home.deferred.iter().rev()
            .map(|&pos| (pos, "minecraft:snow")));
        batch.push((home.deferred[0],
                    "minecraft:packed_ice"));
        assert_eq!(guard.claim_stamped_cells(batch),
            home.deferred.len(), "seed {seed}");
        assert_eq!(guard.stamped_blue_len(),
            home.cells.len() + home.deferred.len(),
            "seed {seed}");
        for &pos in &home.deferred {
            assert!(guard.is_stamped_blue(pos),
                "seed {seed}: duplicate landing \
                 un-stamped {pos:?}");
            assert_eq!(
                guard.block_at(pos[0], pos[1], pos[2]),
                Some(BlueIceBlock::BlueIce),
                "seed {seed}: {pos:?}");
        }
        // Duplicated preview of landed + cap:
        // already-blue and protected exactly once
        // each, nothing fresh/clipped/deferred.
        let mut writes = home.deferred.clone();
        writes.push(origin);
        writes.extend(home.deferred.iter().rev().copied());
        writes.push(origin);
        let preview = guard.preview_new(&BlueIceOutcome {
            placed: true,
            cells: writes,
        });
        assert_partition(&preview, seed, "preview");
        assert!(preview.cells.is_empty(),
            "seed {seed}: {preview:?}");
        assert_eq!(preview.already_blue, home.deferred,
            "seed {seed}: {preview:?}");
        assert_eq!(preview.protected, vec![origin],
            "seed {seed}: {preview:?}");
        assert!(preview.clipped.is_empty()
            && preview.deferred.is_empty(),
            "seed {seed}: {preview:?}");
        // Final replay: landed/protected cells are
        // never fresh, clipped, deferred or
        // swapped buckets, whatever new growth
        // the landed blue adjacency admits.
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let replay =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        assert!(replay.placed,
            "seed {seed}: {replay:?}");
        assert_partition(&replay, seed, "replay");
        assert_eq!(replay.protected, vec![origin],
            "seed {seed}: {replay:?}");
        for &pos in home.cells.iter()
            .chain(home.deferred.iter())
        {
            assert!(!replay.cells.contains(&pos)
                && !replay.clipped.contains(&pos)
                && !replay.deferred.contains(&pos)
                && !replay.protected.contains(&pos),
                "seed {seed}: landed {pos:?} leaked \
                 on replay: {replay:?}");
            assert!(guard.is_stamped_blue(pos),
                "seed {seed}: landed {pos:?} \
                 unclaimed after replay");
        }
        assert!(!guard.is_stamped_blue(origin),
            "seed {seed}");
        assert_eq!(guard.block_at(15, 62, 15),
            Some(BlueIceBlock::Other), "seed {seed}");
        pinned += 1;
        if pinned >= 5 {
            break;
        }
    }
    assert_eq!(pinned, 5,
        "all-buckets landing replay unexercised");
}

/// Pin (deferred-replay slice): border spill
/// protection composes with deferred dedupe
/// across replays. The surface-profile pin above
/// proves `blue_ice_spill_kept` on hand-built
/// cells and the replay pins prove the hand-off
/// is duplicate-free, but nothing feeds a real
/// corner blob's `deferred` spill -- merged with
/// a home replay's (empty) hand-off and with
/// itself reversed, as an integrator collecting
/// across replays and chunks would hold it --
/// through the spill-protection verdict. A
/// non-origin cross-border spill cell on a
/// stateful snow-layer cap must be withheld
/// exactly once however many duplicate copies
/// of it the merged list carries, every other
/// deferred cell must be kept exactly once in
/// hand-off order, and re-merging the whole
/// list must change nothing. Protection stays
/// height-gated (the same cell under a cap
/// profile above its y spills) and the origin
/// stays exempt on the same cap, so the verdict
/// is neither a position blacklist nor an
/// origin-only rule.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn deferred_dedupe_replay_border_spill_protection_pin() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    let origin = [15, 62, 15];
    let mut saw_spill = false;
    let mut saw_kept = false;
    for seed in 0..50 {
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let home =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        assert!(home.placed, "seed {seed}: {home:?}");
        if home.deferred.len() < 2 {
            continue;
        }
        saw_spill = true;
        // Real border spill: sorted, duplicate-free,
        // every cell cross-border and in `clipped`.
        let mut sorted = home.deferred.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted, home.deferred,
            "seed {seed}: {home:?}");
        for &pos in &home.deferred {
            assert_ne!(pos, origin, "seed {seed}");
            assert!(!blue_ice_in_chunk_footprint(
                        pos, 0, 0),
                    "seed {seed}: {pos:?} not spill");
            assert!(home.clipped.contains(&pos),
                "seed {seed}: {home:?}");
        }
        let protected_spill = home.deferred[0];
        // Home replay on the same guard defers
        // nothing new (the dedupe marker), so the
        // merged hand-off below carries duplicates
        // only from the merge itself.
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let replay =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        assert!(replay.deferred.is_empty(),
            "seed {seed}: re-deferred {replay:?}");
        // Merged hand-off: home, then the replay,
        // then home reversed, then the protected
        // cell once more.
        let mut merged = home.deferred.clone();
        merged.extend(replay.deferred.iter().copied());
        merged.extend(home.deferred.iter().rev().copied());
        merged.push(protected_spill);
        // Spill lane as the caller composes it:
        // dedupe the merged list, then keep a cell
        // unless its column's surface profile is a
        // snow cap at or below the spill y. Only
        // the protected spill column has the cap;
        // every other column tops out in packed
        // ice, which protects nothing.
        let kept_spill =
            |merged: &[[i32; 3]]| -> Vec<[i32; 3]> {
                let mut seen: HashSet<[i32; 3]> =
                    HashSet::new();
                merged
                    .iter()
                    .copied()
                    .filter(|pos| seen.insert(*pos))
                    .filter(|&pos| {
                        let surface = if pos
                            == protected_spill
                        {
                            Some((
                                "minecraft:snow_layer\
                                 [height=0,covered_bit=0]",
                                pos[1],
                            ))
                        } else {
                            Some((
                                "minecraft:packed_ice",
                                pos[1],
                            ))
                        };
                        blue_ice_spill_kept(
                            pos, origin,
                            blue_ice_spill_surface_protected(
                                pos, origin, surface))
                    })
                    .collect()
            };
        let kept = kept_spill(&merged);
        assert_eq!(kept, home.deferred[1..],
            "seed {seed}: {home:?}");
        assert!(!kept.contains(&protected_spill),
            "seed {seed}: protected spill kept");
        assert_eq!(kept.len() + 1, home.deferred.len(),
            "seed {seed}");
        saw_kept |= !kept.is_empty();
        // Re-merging the whole hand-off (another
        // replay round collected the same way)
        // withholds and keeps exactly the same
        // cells, once each.
        let mut doubled = merged.clone();
        doubled.extend(merged.iter().copied());
        assert_eq!(kept_spill(&doubled), kept,
            "seed {seed}");
        // Height-gated, not a blacklist: the same
        // protected cell under a cap profile above
        // its y is not surface-protected and
        // spills.
        assert!(!blue_ice_spill_surface_protected(
            protected_spill, origin,
            Some(("minecraft:snow_layer[height=0]",
                  protected_spill[1] + 1))),
            "seed {seed}");
        assert!(blue_ice_spill_kept(
            protected_spill, origin,
            blue_ice_spill_surface_protected(
                protected_spill, origin,
                Some(("minecraft:snow_layer[height=0]",
                      protected_spill[1] + 1)))),
            "seed {seed}");
        // Origin exempt on the same cap: surface-
        // protected by the predicate, kept by the
        // verdict, unlike the spill cell.
        assert!(blue_ice_spill_surface_protected(
            origin, origin,
            Some(("minecraft:snow_layer[height=0]",
                  origin[1]))),
            "seed {seed}");
        assert!(blue_ice_spill_kept(
            origin, origin,
            blue_ice_spill_surface_protected(
                origin, origin,
                Some(("minecraft:snow_layer[height=0]",
                      origin[1])))),
            "seed {seed}");
        assert!(!blue_ice_spill_kept(
            protected_spill, origin,
            blue_ice_spill_surface_protected(
                protected_spill, origin,
                Some(("minecraft:snow_layer[height=0]",
                      protected_spill[1])))),
            "seed {seed}");
    }
    assert!(saw_spill,
        "border growth never deferred 2+ cells; \
         spill-protection pin unexercised");
    assert!(saw_kept,
        "no unprotected spill kept; pin unexercised");
}

/// Pin (spill-merge composition slice): deferred
/// dedupe and spill protection compose over a
/// whole merged hand-off, not only its first
/// cell. Across negative and positive seeds, a
/// real corner blob's `deferred` spill is merged
/// with the origin (the neighbour-first hand-off
/// shape), a home replay's empty hand-off, and
/// itself reversed, so every cell arrives at
/// least twice. Protection is the caller's OR
/// composition: deferred cells at index % 4 == 0
/// are surface-cap protected only, index % 4 == 2
/// overlay protected only, the rest unprotected,
/// and the origin is protected by both halves.
/// The merged lane must keep the origin (exempt)
/// and every unprotected cell exactly once, in
/// first-seen order, withhold both protected
/// kinds however many copies arrive, and give
/// the same kept set in the reverse merge order.
/// Raising the surface cap above the spill y
/// must then release exactly the surface-only
/// cells while the overlay-only cells stay
/// withheld, proving neither half alone is the
/// verdict.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn deferred_dedupe_spill_protection_composition_seeds_pin() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    let origin = [15, 62, 15];
    let mut saw_spill = false;
    let mut saw_surface_only = false;
    let mut saw_overlay_only = false;
    let mut saw_kept = false;
    for seed in -25..50 {
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let home =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        assert!(home.placed, "seed {seed}: {home:?}");
        if home.deferred.len() < 3 {
            continue;
        }
        saw_spill = true;
        assert_eq!(home.counts().deferred,
            home.deferred.len(), "seed {seed}");
        // Home replay defers nothing new, so all
        // duplicates below come from the merge.
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let replay =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        assert!(replay.deferred.is_empty(),
            "seed {seed}: re-deferred {replay:?}");
        assert_eq!(replay.counts().deferred, 0,
            "seed {seed}");
        // Caller composition: dedupe first-seen,
        // then keep unless surface-cap OR overlay
        // protection holds (origin exempt in the
        // verdict). `cap_above` raises only the
        // surface profile height above the spill y.
        let kept_spill = |merged: &[[i32; 3]],
                          cap_above: bool|
         -> Vec<[i32; 3]> {
            let mut seen: HashSet<[i32; 3]> =
                HashSet::new();
            merged
                .iter()
                .copied()
                .filter(|pos| seen.insert(*pos))
                .filter(|&pos| {
                    let idx = home
                        .deferred
                        .iter()
                        .position(|&p| p == pos);
                    let surface = if pos == origin
                        || idx.is_some_and(|i| i % 4 == 0)
                    {
                        Some((
                            "minecraft:snow_layer\
                             [height=0,covered_bit=0]",
                            pos[1] + i32::from(cap_above),
                        ))
                    } else {
                        Some((
                            "minecraft:packed_ice",
                            pos[1],
                        ))
                    };
                    let overlay = pos == origin
                        || idx.is_some_and(|i| i % 4 == 2);
                    let protected = overlay
                        || blue_ice_spill_surface_protected(
                            pos, origin, surface);
                    blue_ice_spill_kept(
                        pos, origin, protected)
                })
                .collect()
        };
        let unprotected: Vec<[i32; 3]> = home
            .deferred
            .iter()
            .copied()
            .enumerate()
            .filter(|(i, _)| i % 2 == 1)
            .map(|(_, pos)| pos)
            .collect();
        saw_surface_only = true;
        saw_overlay_only = true;
        saw_kept |= !unprotected.is_empty();
        // Forward merge: origin first, then the
        // hand-off, the empty replay, the hand-off
        // reversed, and the origin again.
        let mut merged = vec![origin];
        merged.extend(home.deferred.iter().copied());
        merged.extend(replay.deferred.iter().copied());
        merged.extend(home.deferred.iter().rev().copied());
        merged.push(origin);
        let mut unique: HashSet<[i32; 3]> =
            HashSet::new();
        for &pos in &merged {
            unique.insert(pos);
        }
        assert_eq!(unique.len(),
            home.deferred.len() + 1, "seed {seed}");
        let mut want = vec![origin];
        want.extend(unprotected.iter().copied());
        let kept = kept_spill(&merged, false);
        assert_eq!(kept, want, "seed {seed}: {home:?}");
        // Re-merging the same hand-off changes
        // nothing: no protected cell leaks in on a
        // later copy, no kept cell doubles.
        let mut doubled = merged.clone();
        doubled.extend(merged.iter().copied());
        assert_eq!(kept_spill(&doubled, false), kept,
            "seed {seed}");
        // Reverse merge order: same kept set, in
        // that order's first-seen sequence.
        let mut reversed: Vec<[i32; 3]> =
            home.deferred.iter().rev().copied().collect();
        reversed.push(origin);
        reversed.extend(home.deferred.iter().copied());
        reversed.push(origin);
        let mut want_reversed: Vec<[i32; 3]> =
            unprotected.iter().rev().copied().collect();
        want_reversed.push(origin);
        let kept_reversed = kept_spill(&reversed, false);
        assert_eq!(kept_reversed, want_reversed,
            "seed {seed}: {home:?}");
        let mut sorted_kept = kept.clone();
        sorted_kept.sort_unstable();
        let mut sorted_reversed = kept_reversed.clone();
        sorted_reversed.sort_unstable();
        assert_eq!(sorted_kept, sorted_reversed,
            "seed {seed}");
        // Height flip: cap above the spill y
        // releases exactly the surface-only cells;
        // overlay-only cells stay withheld and the
        // origin stays exempt.
        let mut want_flipped = vec![origin];
        want_flipped.extend(
            home.deferred
                .iter()
                .copied()
                .enumerate()
                .filter(|(i, _)| i % 4 != 2)
                .map(|(_, pos)| pos));
        assert_eq!(kept_spill(&merged, true),
            want_flipped, "seed {seed}: {home:?}");
        assert!(want_flipped.len() > kept.len(),
            "seed {seed}: height flip released \
             nothing");
    }
    assert!(saw_spill,
        "border growth never deferred 3+ cells; \
         composition pin unexercised");
    assert!(saw_surface_only && saw_overlay_only,
        "a protection half was never exercised");
    assert!(saw_kept,
        "no unprotected spill kept; pin unexercised");
}


/// Pin (spill-protection height-flip
/// composition slice): one shared absolute
/// surface-profile height sweeping down across
/// a real corner blob's merged `deferred`
/// hand-off flips exactly the surface-only
/// cells, in y order, and nothing else. The
/// composition pin above raises each cell's
/// own cap by one uniformly; here every column
/// shares the same profile height, so cells at
/// different y flip at different heights.
/// Classes by deferred index % 4: 0 surface
/// snow cap only, 1 unprotected, 2 overlay
/// only, 3 both halves; the origin carries
/// both halves. At any height the merged,
/// duplicate-carrying lane must keep the
/// origin (exempt), every unprotected cell,
/// and exactly the surface-only cells below
/// the height -- never an overlay or both
/// cell -- in first-seen order, with the same
/// kept set from the reverse merge. Lowering
/// the height by one must lose exactly the
/// surface-only cells at the new height (the
/// flip boundary is `y + 1` kept, `y`
/// withheld), so the kept set only shrinks.
/// The snow top spelling rotates by seed over
/// the snow family, and the shared-height
/// extremes (`i32::MIN` / `i32::MAX`) must
/// agree exactly with the sweep ends -- every
/// surface-only cell released at `MAX`, none
/// at `MIN`, overlay/both withheld and the
/// origin kept at both -- under a tripled
/// merge as well, so no height clamp or
/// duplicate copy flips a verdict.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn spill_protection_shared_height_flip_composition_pin() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    let origin = [15, 62, 15];
    let mut saw_all_classes = false;
    let mut saw_flip = false;
    for seed in -25..50 {
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let home =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        assert!(home.placed, "seed {seed}: {home:?}");
        if home.deferred.len() < 4 {
            continue;
        }
        saw_all_classes = true;
        for &pos in &home.deferred {
            assert_ne!(pos, origin, "seed {seed}");
            assert!(!blue_ice_in_chunk_footprint(
                        pos, 0, 0),
                    "seed {seed}: {pos:?} not spill");
        }
        // Rotate the snow-family top spelling by
        // seed: the shared-height flip must not
        // depend on one stateful spelling.
        let snow_top = [
            "snow",
            "minecraft:snow_block",
            "snow_layer[height=7,covered_bit=1]",
            "minecraft:powder_snow",
        ][seed.rem_euclid(4) as usize];
        // Caller composition at one shared
        // profile height: dedupe first-seen,
        // then keep unless overlay OR surface
        // protection holds (origin exempt).
        let kept_spill = |merged: &[[i32; 3]],
                          height: i32|
         -> Vec<[i32; 3]> {
            let mut seen: HashSet<[i32; 3]> =
                HashSet::new();
            merged
                .iter()
                .copied()
                .filter(|pos| seen.insert(*pos))
                .filter(|&pos| {
                    let idx = home
                        .deferred
                        .iter()
                        .position(|&p| p == pos);
                    let surface_class = pos == origin
                        || idx.is_some_and(
                            |i| i % 4 == 0 || i % 4 == 3);
                    let top = if surface_class {
                        snow_top
                    } else {
                        "minecraft:packed_ice"
                    };
                    let overlay = pos == origin
                        || idx.is_some_and(
                            |i| i % 4 == 2 || i % 4 == 3);
                    let protected = overlay
                        || blue_ice_spill_surface_protected(
                            pos, origin,
                            Some((top, height)));
                    blue_ice_spill_kept(
                        pos, origin, protected)
                })
                .collect()
        };
        let want_at = |height: i32| -> Vec<[i32; 3]> {
            let mut want = vec![origin];
            want.extend(
                home.deferred
                    .iter()
                    .copied()
                    .enumerate()
                    .filter(|(i, pos)| {
                        i % 4 == 1
                            || (i % 4 == 0
                                && pos[1] < height)
                    })
                    .map(|(_, pos)| pos));
            want
        };
        // Duplicate-carrying merges, both orders.
        let mut merged = vec![origin];
        merged.extend(home.deferred.iter().copied());
        merged.extend(home.deferred.iter().rev().copied());
        merged.push(origin);
        let mut reversed: Vec<[i32; 3]> =
            home.deferred.iter().rev().copied().collect();
        reversed.push(origin);
        reversed.extend(home.deferred.iter().copied());
        reversed.push(origin);
        let min_y = home
            .deferred
            .iter()
            .map(|pos| pos[1])
            .min()
            .unwrap();
        let max_y = home
            .deferred
            .iter()
            .map(|pos| pos[1])
            .max()
            .unwrap();
        // Sweep the shared height down past every
        // spill y: above all of them every
        // surface-only cell spills, at/below the
        // lowest none does.
        let mut prev: Option<Vec<[i32; 3]>> = None;
        for height in (min_y - 1..=max_y + 1).rev() {
            let kept = kept_spill(&merged, height);
            let want = want_at(height);
            assert_eq!(kept, want,
                "seed {seed} height {height}: {home:?}");
            assert!(kept.contains(&origin),
                "seed {seed} height {height} origin");
            for (i, pos) in
                home.deferred.iter().enumerate()
            {
                if i % 4 == 1 {
                    assert!(kept.contains(pos),
                        "seed {seed} height {height} \
                         unprotected {pos:?}");
                }
                if i % 4 == 2 || i % 4 == 3 {
                    assert!(!kept.contains(pos),
                        "seed {seed} height {height} \
                         overlay/both {pos:?} leaked");
                }
            }
            // Reverse merge: same kept set.
            let mut sorted_kept =
                kept_spill(&reversed, height);
            sorted_kept.sort_unstable();
            let mut sorted_want = want.clone();
            sorted_want.sort_unstable();
            assert_eq!(sorted_kept, sorted_want,
                "seed {seed} height {height} reversed");
            // Exact flip step: lowering to this
            // height loses only the surface-only
            // cells sitting at it.
            if let Some(prev_kept) = &prev {
                let lost: Vec<[i32; 3]> = prev_kept
                    .iter()
                    .copied()
                    .filter(|pos| !kept.contains(pos))
                    .collect();
                let want_lost: Vec<[i32; 3]> = home
                    .deferred
                    .iter()
                    .copied()
                    .enumerate()
                    .filter(|(i, pos)| {
                        i % 4 == 0 && pos[1] == height
                    })
                    .map(|(_, pos)| pos)
                    .collect();
                assert_eq!(lost, want_lost,
                    "seed {seed} height {height} flip");
                assert!(kept
                    .iter()
                    .all(|pos| prev_kept.contains(pos)),
                    "seed {seed} height {height} grew");
            }
            prev = Some(kept);
        }
        // Per-cell boundary, stated directly:
        // surface-only kept at height y + 1,
        // withheld at height y.
        for (i, pos) in home.deferred.iter().enumerate() {
            if i % 4 == 0 {
                assert!(kept_spill(&merged, pos[1] + 1)
                    .contains(pos),
                    "seed {seed} {pos:?} above flip");
                assert!(!kept_spill(&merged, pos[1])
                    .contains(pos),
                    "seed {seed} {pos:?} at flip");
            }
        }
        // Shared-height extremes agree with the
        // sweep ends exactly: at `i32::MAX` every
        // surface-only cell is under the cap and
        // spills, at `i32::MIN` none is; overlay
        // and both-halves cells stay withheld and
        // the origin stays exempt at both. A
        // height clamp, wrapping comparison, or
        // duplicate copy leaking a protected cell
        // fails here. Re-merging the merged and
        // reversed hand-offs is idempotent at the
        // extremes and at both sweep ends.
        assert_eq!(kept_spill(&merged, i32::MAX),
            want_at(max_y + 1),
            "seed {seed} shared-height extremes MAX");
        assert_eq!(kept_spill(&merged, i32::MIN),
            want_at(min_y - 1),
            "seed {seed} shared-height extremes MIN");
        let mut tripled = merged.clone();
        tripled.extend(merged.iter().copied());
        tripled.extend(reversed.iter().copied());
        for height in [i32::MIN, min_y - 1, min_y,
                       max_y, max_y + 1, i32::MAX] {
            assert_eq!(kept_spill(&tripled, height),
                kept_spill(&merged, height),
                "seed {seed} height {height} tripled");
            let mut sorted_rev =
                kept_spill(&reversed, height);
            sorted_rev.sort_unstable();
            let mut sorted_want = want_at(height);
            sorted_want.sort_unstable();
            assert_eq!(sorted_rev, sorted_want,
                "seed {seed} height {height} reversed");
        }
        saw_flip |= want_at(max_y + 1).len()
            > want_at(min_y - 1).len();
    }
    assert!(saw_all_classes,
        "border growth never deferred 4+ cells; \
         height-flip pin unexercised");
    assert!(saw_flip,
        "shared-height sweep flipped nothing; \
         height-flip pin unexercised");
}

/// Pin (spill-merge slice): cached-overlay
/// protection composes with spill merge dedupe.
/// The surface pin above withholds a merged
/// duplicate spill cell on its column's snow
/// cap, but the caller's other protection half
/// is the owning chunk's cached decoration
/// overlay: a cached `Other` cell (the
/// unknown-registry `"stone"` default included)
/// or an already-blue cell must survive the
/// merge, while a cached replaceable cell and
/// a cache miss spill. Feeding a real corner
/// blob's `deferred` hand-off -- merged with a
/// home replay's empty hand-off, itself
/// reversed, and duplicate copies of the
/// protected cells and the origin, as an
/// integrator collecting across replays would
/// hold it -- through dedupe plus that cached
/// verdict must withhold the `Other` and blue
/// cells exactly once, keep every other spill
/// cell and the (cached-protected) origin
/// exactly once, and change nothing on
/// re-merge. Once the kept cells land as blue
/// in the cache, re-merging the same list
/// withholds them too; only the exempt origin
/// is kept again, and the protected cached
/// entries are never overwritten.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn spill_merge_dedupe_cached_other_blue_protection_pin() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    // Cached verdict basis: `Other` (stone /
    // unknown default, stateful snow) and blue
    // protect; replaceable growth terrain does
    // not.
    let cached_protected = |name: &str| {
        matches!(
            BlueIceBlock::from_bedrock_name(name),
            BlueIceBlock::Other
                | BlueIceBlock::BlueIce)
    };
    for name in [
        "minecraft:stone",
        "minecraft:snow_layer[height=0]",
        "minecraft:blue_ice",
        "blue_ice",
    ] {
        assert!(cached_protected(name), "{name}");
    }
    for name in [
        "minecraft:air",
        "minecraft:water",
        "minecraft:ice",
        "minecraft:packed_ice",
    ] {
        assert!(!cached_protected(name), "{name}");
    }
    let origin = [15, 62, 15];
    let mut saw_spill = false;
    let mut saw_kept = false;
    for seed in 0..50 {
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let home =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        assert!(home.placed, "seed {seed}: {home:?}");
        if home.deferred.len() < 3 {
            continue;
        }
        saw_spill = true;
        let other_cell = home.deferred[0];
        let blue_cell = home.deferred[1];
        let replaceable_cell = home.deferred[2];
        for &pos in &home.deferred {
            assert_ne!(pos, origin, "seed {seed}");
            assert!(!blue_ice_in_chunk_footprint(
                        pos, 0, 0),
                    "seed {seed}: {pos:?} not spill");
        }
        // Home replay defers nothing new, so the
        // merged duplicates below come only from
        // the merge itself.
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let replay =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                base);
        assert!(replay.deferred.is_empty(),
            "seed {seed}: re-deferred {replay:?}");
        // Cached overlay of the owning chunks:
        // one `Other`, one already blue, one
        // replaceable, the origin protected, and
        // every remaining spill cell a cache
        // miss (absent, so unprotected here).
        let cache: HashMap<[i32; 3], &str> =
            HashMap::from([
                (other_cell, "minecraft:stone"),
                (blue_cell, "minecraft:blue_ice"),
                (replaceable_cell,
                 "minecraft:packed_ice"),
                (origin, "minecraft:stone"),
            ]);
        if home.deferred.len() > 3 {
            assert!(!cache.contains_key(
                &home.deferred[3]), "seed {seed}");
        }
        // Merged hand-off: home, the replay,
        // home reversed, then duplicate copies
        // of both protected cells and the origin.
        let mut merged = home.deferred.clone();
        merged.extend(replay.deferred.iter().copied());
        merged.extend(home.deferred.iter().rev().copied());
        merged.extend([other_cell, blue_cell,
                       origin, origin]);
        // Spill merge as the caller composes it:
        // dedupe by position (first copy wins),
        // then keep unless the cached overlay
        // protects the cell, origin exempt.
        let kept_spill = |merged: &[[i32; 3]],
                          cache: &HashMap<[i32; 3], &str>|
         -> Vec<[i32; 3]> {
            let mut seen: HashSet<[i32; 3]> =
                HashSet::new();
            merged
                .iter()
                .copied()
                .filter(|pos| seen.insert(*pos))
                .filter(|&pos| {
                    blue_ice_spill_kept(
                        pos, origin,
                        cache.get(&pos).is_some_and(
                            |name| {
                                cached_protected(name)
                            }))
                })
                .collect()
        };
        let kept = kept_spill(&merged, &cache);
        let mut want = home.deferred[2..].to_vec();
        want.push(origin);
        assert_eq!(kept, want, "seed {seed}: {home:?}");
        assert!(!kept.contains(&other_cell),
            "seed {seed}: cached Other kept");
        assert!(!kept.contains(&blue_cell),
            "seed {seed}: cached blue kept");
        assert!(kept.contains(&replaceable_cell),
            "seed {seed}: replaceable withheld");
        assert_eq!(kept.len() + 2,
                   home.deferred.len() + 1,
                   "seed {seed}");
        let mut deduped = kept.clone();
        deduped.sort_unstable();
        deduped.dedup();
        assert_eq!(deduped.len(), kept.len(),
            "seed {seed}: kept duplicated");
        saw_kept |= kept.len() > 1;
        // Re-merging the whole hand-off withholds
        // and keeps exactly the same cells.
        let mut doubled = merged.clone();
        doubled.extend(merged.iter().copied());
        assert_eq!(kept_spill(&doubled, &cache), kept,
            "seed {seed}");
        // Origin exempt only: the same cached
        // `Other` / blue names withhold every
        // non-origin spill cell but never it.
        for name in ["minecraft:stone",
                     "minecraft:blue_ice"] {
            assert!(!blue_ice_spill_kept(
                other_cell, origin,
                cached_protected(name)),
                "seed {seed}: {name}");
            assert!(blue_ice_spill_kept(
                origin, origin,
                cached_protected(name)),
                "seed {seed}: origin {name}");
        }
        // Landed merge: kept cells are now blue
        // in the cache, so re-merging the same
        // list withholds them as already-blue;
        // only the exempt origin is kept again,
        // and the protected cached entries stay
        // exactly as they were.
        let mut landed = cache.clone();
        for &pos in &kept {
            landed.insert(pos, "minecraft:blue_ice");
        }
        assert_eq!(kept_spill(&merged, &landed),
                   vec![origin], "seed {seed}");
        assert_eq!(landed[&other_cell],
                   "minecraft:stone", "seed {seed}");
        assert_eq!(landed[&blue_cell],
                   "minecraft:blue_ice", "seed {seed}");
        assert_eq!(landed[&replaceable_cell],
                   "minecraft:blue_ice", "seed {seed}");
    }
    assert!(saw_spill,
        "border growth never deferred 3+ cells; cached spill pin unexercised");
    assert!(saw_kept,
        "no unprotected spill kept; cached spill pin unexercised");
}


/// Pin (partition-dedupe slice): a protected
/// origin composes with border partition dedupe
/// in EVERY delivery order, exact buckets.
/// The delivery-order pin above runs all 24
/// orders but unprotected and checks only the
/// fresh/deferred buckets; the all-buckets pin
/// runs protection exact but in one home-first
/// order. Neither sees a neighbour-first (or
/// diagonal-first) delivery on a claimed snow
/// cap, where the origin must stay `protected`
/// exactly once while the first hand-off, the
/// already-blue migration and the clipped
/// remainder all move around it -- a dedupe
/// that keyed on the origin chunk, or let the
/// protected cell leak into clipped/deferred
/// when its own chunk is delivered late, would
/// pass both. Corner origin on a claimed snow
/// cap: for each of the 24 orders of the four
/// corner chunks, every report's five buckets
/// are exact -- fresh is that chunk's vacant
/// local subset, already-blue is exactly the
/// cells landed by earlier deliveries,
/// protected is the origin alone, clipped is
/// exactly the unlanded non-local remainder,
/// deferred is that remainder on the first
/// delivery and empty afterwards -- pairwise
/// disjoint, sorted/deduped, counts matching,
/// attempted constant. A second full round in
/// reverse order then repartitions the whole
/// blob as already-blue beside the protected
/// origin, nothing fresh/clipped/deferred.
#[cfg(all(test, feature = "g1-tests"))]
#[test]
fn partition_dedupe_protected_origin_all_delivery_orders_exact_pin() {
    fn base(x: i32, y: i32, z: i32) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }
    fn claim_cap(guard: &mut BlueIceStampGuard) {
        guard.claim_stamped_cells([
            ([15, 62, 15], "minecraft:snow"),
            ([14, 62, 15], "minecraft:packed_ice"),
        ]);
    }
    fn assert_partition(
        report: &BlueIceStampReport,
        attempted: usize,
        seed: i64,
        order: [usize; 4],
        step: usize,
    ) {
        let partition = [&report.cells,
                         &report.already_blue,
                         &report.protected,
                         &report.clipped];
        for bucket in partition.into_iter()
            .chain([&report.deferred])
        {
            let mut sorted = (*bucket).clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(&sorted, bucket,
                "seed {seed} {order:?} step {step}: \
                 bucket not sorted/deduped: \
                 {report:?}");
        }
        let mut seen: HashSet<[i32; 3]> =
            HashSet::new();
        for bucket in partition {
            for &pos in bucket {
                assert!(seen.insert(pos),
                    "seed {seed} {order:?} step \
                     {step}: {pos:?} in two \
                     buckets: {report:?}");
            }
        }
        for &pos in &report.deferred {
            assert!(report.clipped.contains(&pos),
                "seed {seed} {order:?} step {step}: \
                 {pos:?} deferred outside \
                 clipped: {report:?}");
        }
        let counts = report.counts();
        assert_eq!(counts.cells, report.cells.len(),
            "seed {seed} {order:?} step {step}");
        assert_eq!(counts.already_blue,
            report.already_blue.len(),
            "seed {seed} {order:?} step {step}");
        assert_eq!(counts.protected,
            report.protected.len(),
            "seed {seed} {order:?} step {step}");
        assert_eq!(counts.clipped,
            report.clipped.len(),
            "seed {seed} {order:?} step {step}");
        assert_eq!(counts.deferred,
            report.deferred.len(),
            "seed {seed} {order:?} step {step}");
        assert_eq!(counts.attempted_cells(), attempted,
            "seed {seed} {order:?} step {step}: \
             attempted moved");
        assert_eq!(seen.len(), attempted,
            "seed {seed} {order:?} step {step}");
    }
    let origin = [15, 62, 15];
    let chunks = [(0, 0), (1, 0), (0, 1), (1, 1)];
    let mut pinned = 0;
    for seed in 0..200 {
        // Reference blob under the same claims.
        let mut guard = BlueIceStampGuard::new();
        claim_cap(&mut guard);
        let mut rng =
            horizon_core::random::LegacyRandom::new(seed);
        let reference =
            blue_ice_stamp_report_overworld(
                origin, &mut rng, &mut guard, base);
        if !reference.placed
            || reference.protected != vec![origin]
            || !reference.already_blue.is_empty()
            || !reference.clipped.is_empty()
            || !reference.deferred.is_empty()
        {
            continue;
        }
        let blob = reference.cells.clone();
        // Vacant-cache local subset per chunk.
        let mut locals: Vec<Vec<[i32; 3]>> = Vec::new();
        for &(cx, cz) in &chunks {
            let mut guard = BlueIceStampGuard::new();
            claim_cap(&mut guard);
            let mut rng = horizon_core::random::
                LegacyRandom::new(seed);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    origin, cx, cz, &mut rng,
                    &mut guard, base);
            assert!(report.placed,
                "seed {seed} chunk ({cx}, {cz})");
            assert_eq!(report.protected, vec![origin],
                "seed {seed} chunk ({cx}, {cz}): \
                 {report:?}");
            assert!(report.already_blue.is_empty(),
                "seed {seed} chunk ({cx}, {cz}): \
                 {report:?}");
            let complement: Vec<[i32; 3]> = blob
                .iter()
                .copied()
                .filter(|pos| {
                    !report.cells.contains(pos)
                })
                .collect();
            assert_eq!(report.clipped, complement,
                "seed {seed} chunk ({cx}, {cz})");
            assert_eq!(report.deferred, complement,
                "seed {seed} chunk ({cx}, {cz})");
            locals.push(report.cells);
        }
        // Exercise home/east/south landings and a
        // real home spill, or this seed pins
        // nothing about the composition.
        if locals[0].is_empty()
            || locals[1].is_empty()
            || locals[2].is_empty()
            || locals[0].len() == blob.len()
        {
            continue;
        }
        let attempted = blob.len() + 1;
        for a in 0..4 {
            for b in 0..4 {
                for c in 0..4 {
                    for d in 0..4 {
                        let order = [a, b, c, d];
                        let mut seen = [false; 4];
                        let mut is_perm = true;
                        for &idx in &order {
                            if seen[idx] {
                                is_perm = false;
                            }
                            seen[idx] = true;
                        }
                        if !is_perm {
                            continue;
                        }
                        let mut guard =
                            BlueIceStampGuard::new();
                        claim_cap(&mut guard);
                        let mut landed: Vec<[i32; 3]> =
                            Vec::new();
                        for (step, &idx) in
                            order.iter().enumerate()
                        {
                            let (cx, cz) = chunks[idx];
                            let mut rng =
                                horizon_core::random::
                                    LegacyRandom::new(
                                        seed);
                            let report =
                                blue_ice_stamp_report_in_chunk_overworld(
                                    origin, cx, cz,
                                    &mut rng,
                                    &mut guard, base);
                            assert!(report.placed,
                                "seed {seed} \
                                 {order:?} step \
                                 {step}");
                            assert_partition(
                                &report, attempted,
                                seed, order, step);
                            assert_eq!(report.cells,
                                locals[idx],
                                "seed {seed} \
                                 {order:?} step \
                                 {step}: {report:?}");
                            assert_eq!(
                                report.already_blue,
                                landed,
                                "seed {seed} \
                                 {order:?} step \
                                 {step}: {report:?}");
                            assert_eq!(
                                report.protected,
                                vec![origin],
                                "seed {seed} \
                                 {order:?} step \
                                 {step}: {report:?}");
                            let clipped: Vec<[i32; 3]> =
                                blob.iter()
                                    .copied()
                                    .filter(|pos| {
                                        !locals[idx]
                                            .contains(pos)
                                            && !landed
                                                .contains(
                                                    pos)
                                    })
                                    .collect();
                            assert_eq!(report.clipped,
                                clipped,
                                "seed {seed} \
                                 {order:?} step \
                                 {step}: {report:?}");
                            if step == 0 {
                                assert_eq!(
                                    report.deferred,
                                    clipped,
                                    "seed {seed} \
                                     {order:?} first \
                                     hand-off");
                            } else {
                                assert!(report.deferred
                                    .is_empty(),
                                    "seed {seed} \
                                     {order:?} step \
                                     {step} \
                                     re-deferred: \
                                     {report:?}");
                            }
                            landed.extend(report.cells);
                            landed.sort_unstable();
                        }
                        assert_eq!(landed, blob,
                            "seed {seed} {order:?}");
                        for &pos in &blob {
                            assert!(guard
                                .is_stamped_blue(pos),
                                "seed {seed} \
                                 {order:?}: landed \
                                 {pos:?} unclaimed");
                        }
                        assert!(!guard
                            .is_stamped_blue(origin),
                            "seed {seed} {order:?}");
                        assert_eq!(
                            guard.block_at(15, 62, 15),
                            Some(BlueIceBlock::Other),
                            "seed {seed} {order:?}");
                        // Second full round, reverse
                        // order: whole blob already
                        // blue, origin protected,
                        // nothing fresh, clipped or
                        // re-deferred in any chunk.
                        for (step, &idx) in order
                            .iter()
                            .rev()
                            .enumerate()
                        {
                            let (cx, cz) = chunks[idx];
                            let mut rng =
                                horizon_core::random::
                                    LegacyRandom::new(
                                        seed);
                            let report =
                                blue_ice_stamp_report_in_chunk_overworld(
                                    origin, cx, cz,
                                    &mut rng,
                                    &mut guard, base);
                            assert!(report.placed,
                                "seed {seed} \
                                 {order:?} round2 \
                                 step {step}");
                            assert_partition(
                                &report, attempted,
                                seed, order, step + 4);
                            assert!(report.cells
                                .is_empty(),
                                "seed {seed} \
                                 {order:?} round2 \
                                 step {step}: \
                                 {report:?}");
                            assert_eq!(
                                report.already_blue,
                                blob,
                                "seed {seed} \
                                 {order:?} round2 \
                                 step {step}: \
                                 {report:?}");
                            assert_eq!(
                                report.protected,
                                vec![origin],
                                "seed {seed} \
                                 {order:?} round2 \
                                 step {step}: \
                                 {report:?}");
                            assert!(report.clipped
                                .is_empty()
                                && report.deferred
                                    .is_empty(),
                                "seed {seed} \
                                 {order:?} round2 \
                                 step {step}: \
                                 {report:?}");
                        }
                    }
                }
            }
        }
        pinned += 1;
        if pinned >= 3 {
            break;
        }
    }
    assert_eq!(pinned, 3,
        "protected-origin all-orders partition \
         dedupe pin unexercised");
}

#[cfg(all(test, feature = "g1-tests"))]
mod tests {
    use super::*;
    use horizon_core::random::RandomSource;

    /// Total distinct positions Horizon wrote.
    fn written_len(report: &BlueIceStampReport) -> usize {
        report.counts().attempted_cells()
    }

    /// Frozen-ocean column shape: water up to y=62, air
    /// above, one packed-ice seeding neighbour east of
    /// the origin at (1, 62, 0).
    fn seeded_ocean(
        x: i32,
        y: i32,
        z: i32,
    ) -> BlueIceBlock {
        if (x, y, z) == (1, 62, 0) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }

    #[test]
    fn in_chunk_report_origin_outside_chunk_is_deferred_not_claimed() {
        // Production border replay shape: the origin
        // sits in the neighbour chunk (x=16, chunk
        // (1, 0)) within growth reach of the target
        // chunk (0, 0), whose intersection alone is
        // stamped. The origin write must land in
        // `clipped` AND `deferred`, released from the
        // guard (the neighbour replay owns it), while
        // in-chunk growth still stamps and is claimed.
        // Existing border tests keep the origin inside
        // the target chunk, so this partition of the
        // origin cell itself was unpinned.
        let origin = [16, 62, 8];
        let mut saw_in_chunk_growth = false;
        for seed in 0..50 {
            let mut guard = BlueIceStampGuard::new();
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    origin, 0, 0, &mut rng, &mut guard,
                    |x, y, z| {
                        if (x, y, z) == (17, 62, 8) {
                            BlueIceBlock::PackedIce
                        } else if y <= 62 {
                            BlueIceBlock::Water
                        } else {
                            BlueIceBlock::Air
                        }
                    });
            assert!(report.placed, "seed {seed}: {report:?}");
            assert!(report.clipped.contains(&origin),
                "seed {seed}: {report:?}");
            assert!(report.deferred.contains(&origin),
                "seed {seed}: {report:?}");
            assert!(!report.cells.contains(&origin),
                "seed {seed}: {report:?}");
            assert!(!guard.is_stamped_blue(origin),
                "seed {seed}: origin claimed by wrong chunk");
            // Every write is in build height, so the
            // deferred subset is exactly `clipped`.
            assert_eq!(report.deferred, report.clipped,
                "seed {seed}");
            for pos in &report.cells {
                assert!((0..16).contains(&pos[0])
                    && (0..16).contains(&pos[2]),
                    "seed {seed}: {pos:?} outside chunk");
                assert!(!report.clipped.contains(pos),
                    "seed {seed}: {pos:?} in both buckets");
                assert!(guard.is_stamped_blue(*pos),
                    "seed {seed}: {pos:?} stamped unclaimed");
            }
            assert_eq!(
                report.local_stamp_cells(0, 0).len(),
                report.cells.len(), "seed {seed}");
            saw_in_chunk_growth |= !report.cells.is_empty();
        }
        assert!(saw_in_chunk_growth,
            "border origin never grew into the chunk");
    }

    #[test]
    fn in_chunk_report_z_side_and_far_origin_partition() {
        // The outside-origin partition above is pinned
        // only from the +x neighbour; a cx/cz swap in
        // the partition bounds would pass it while
        // stamping the wrong strip for a +z origin.
        // A far origin (blob cannot reach the target
        // chunk at all) was also unpinned: every fresh
        // cell must clip/defer, nothing may be claimed,
        // and no cell may be lost or duplicated versus
        // the raw attempt (the partition draws no RNG).
        let origin = [8, 62, 16];
        let mut saw_in_chunk_growth = false;
        for seed in 0..50 {
            let mut guard = BlueIceStampGuard::new();
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    origin, 0, 0, &mut rng, &mut guard,
                    |x, y, z| {
                        if (x, y, z) == (8, 62, 17) {
                            BlueIceBlock::PackedIce
                        } else if y <= 62 {
                            BlueIceBlock::Water
                        } else {
                            BlueIceBlock::Air
                        }
                    });
            assert!(report.placed, "seed {seed}: {report:?}");
            assert!(report.clipped.contains(&origin)
                && report.deferred.contains(&origin)
                && !report.cells.contains(&origin),
                "seed {seed}: {report:?}");
            assert!(!guard.is_stamped_blue(origin),
                "seed {seed}: origin claimed by wrong chunk");
            assert_eq!(report.deferred, report.clipped,
                "seed {seed}");
            for pos in &report.cells {
                assert!((0..16).contains(&pos[0])
                    && (0..16).contains(&pos[2]),
                    "seed {seed}: {pos:?} outside chunk");
                assert!(guard.is_stamped_blue(*pos),
                    "seed {seed}: {pos:?} stamped unclaimed");
            }
            saw_in_chunk_growth |= !report.cells.is_empty();
        }
        assert!(saw_in_chunk_growth,
            "z-border origin never grew into the chunk");
        // Far origin: chunk (0, 0) owns none of it.
        let origin = [100, 62, 100];
        let base = |x: i32, y: i32, z: i32| {
            if (x, y, z) == (101, 62, 100) {
                BlueIceBlock::PackedIce
            } else if y <= 62 {
                BlueIceBlock::Water
            } else {
                BlueIceBlock::Air
            }
        };
        for seed in 0..20 {
            let mut guard = BlueIceStampGuard::new();
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    origin, 0, 0, &mut rng, &mut guard, base);
            assert!(report.placed, "seed {seed}: {report:?}");
            assert!(report.cells.is_empty(),
                "seed {seed}: {report:?}");
            assert!(report.clipped.contains(&origin),
                "seed {seed}: {report:?}");
            assert_eq!(report.deferred, report.clipped,
                "seed {seed}");
            assert_eq!(guard.stamped_blue_len(), 0,
                "seed {seed}: far cells claimed");
            assert!(report.local_stamp_cells(0, 0).is_empty(),
                "seed {seed}");
            // Nothing lost or duplicated versus the raw
            // attempt, and the partition drew no RNG.
            let mut raw_guard = BlueIceStampGuard::new();
            let mut raw_rng =
                horizon_core::random::LegacyRandom::new(seed);
            let raw = blue_ice_stamp_report_overworld(
                origin, &mut raw_rng, &mut raw_guard, base);
            let mut raw_cells = raw.cells.clone();
            raw_cells.sort_unstable();
            assert_eq!(report.clipped, raw_cells,
                "seed {seed}");
            assert_eq!(rng.next_long(), raw_rng.next_long(),
                "seed {seed}: partition drew RNG");
        }
    }

    #[test]
    fn in_chunk_report_negative_chunk_partition_exact() {
        // Border tests use chunk (0, 0) or extreme
        // coordinates; the ordinary negative chunk
        // (-1, -1) — bounds -16..0 on both axes —
        // was unpinned. A bounds computation that
        // mishandles the sign (unsigned cast, abs,
        // truncating division) would stamp the
        // neighbour chunk's cells here or clip the
        // origin at (-1, 62, -1) itself.
        let origin = [-1, 62, -1];
        let mut saw_clipped = false;
        for seed in 0..50 {
            let mut guard = BlueIceStampGuard::new();
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    origin, -1, -1, &mut rng, &mut guard,
                    |x, y, z| {
                        if (x, y, z) == (0, 62, -1) {
                            BlueIceBlock::PackedIce
                        } else if y <= 62 {
                            BlueIceBlock::Water
                        } else {
                            BlueIceBlock::Air
                        }
                    });
            assert!(report.placed, "seed {seed}: {report:?}");
            assert!(report.cells.contains(&origin),
                "seed {seed}: {report:?}");
            for pos in &report.cells {
                assert!((-16..0).contains(&pos[0])
                    && (-16..0).contains(&pos[2]),
                    "seed {seed}: {pos:?} outside chunk");
                assert!(guard.is_stamped_blue(*pos),
                    "seed {seed}: {pos:?} stamped unclaimed");
            }
            for pos in &report.clipped {
                assert!(!(-16..0).contains(&pos[0])
                    || !(-16..0).contains(&pos[2]),
                    "seed {seed}: {pos:?} clipped in-chunk");
                assert!(!guard.is_stamped_blue(*pos),
                    "seed {seed}: {pos:?} clipped claimed");
            }
            // All writes are in build height.
            assert_eq!(report.deferred, report.clipped,
                "seed {seed}");
            assert_eq!(guard.stamped_blue_len(),
                report.cells.len(), "seed {seed}");
            assert_eq!(
                report.local_stamp_cells(-1, -1).len(),
                report.cells.len(), "seed {seed}");
            saw_clipped |= !report.clipped.is_empty();
        }
        assert!(saw_clipped,
            "blob never crossed the x=0/z=0 border");
    }

    #[test]
    fn seeded_origin_grows_blue_ice_blob() {
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let out = blue_ice_cells(
            [0, 62, 0], crate::features::SEA_LEVEL,
            &mut rng, seeded_ocean);
        assert!(out.placed, "{out:?}");
        // Origin is Horizon's first write; growth adds
        // more, all inside the vendored reach (dx/dz
        // within +-2, dy within -5..=4 of the origin).
        assert_eq!(out.cells[0], [0, 62, 0]);
        assert!(out.final_cells().len() > 1, "{out:?}");
        for cell in &out.cells {
            assert!((cell[0]).abs() <= 2, "{cell:?}");
            assert!((cell[2]).abs() <= 2, "{cell:?}");
            assert!((57..=66).contains(&cell[1]), "{cell:?}");
        }
        // Deterministic on the caller's stream.
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let again = blue_ice_cells(
            [0, 62, 0], crate::features::SEA_LEVEL,
            &mut rng, seeded_ocean);
        assert_eq!(out, again);
    }

    #[test]
    fn blob_is_translation_invariant_in_xz() {
        // Same relative terrain at far-apart origins
        // (positive/negative, both axes) must yield
        // the identical blob translated cell-for-cell
        // in write order, consuming the identical RNG
        // stream. Existing placed tests sit at/near
        // the world origin, so an absolute-coordinate
        // leak (chunk-local masking, sign mishandling
        // in a neighbour probe) would pass them while
        // corrupting blobs in distant chunks.
        let mut base_rng =
            horizon_core::random::LegacyRandom::new(42);
        let base = blue_ice_cells(
            [0, 62, 0], crate::features::SEA_LEVEL,
            &mut base_rng, seeded_ocean);
        assert!(base.placed && base.cells.len() > 1,
                "{base:?}");
        let base_next = base_rng.next_long();
        for origin in [[1000, 62, -1000],
                       [-100_000, 62, 100_000]] {
            let mut rng =
                horizon_core::random::LegacyRandom::new(42);
            let out = blue_ice_cells(
                origin, crate::features::SEA_LEVEL,
                &mut rng,
                |x, y, z| {
                    seeded_ocean(x - origin[0], y,
                                 z - origin[2])
                });
            assert!(out.placed, "{origin:?}: {out:?}");
            let shifted: Vec<[i32; 3]> = base.cells.iter()
                .map(|c| [c[0] + origin[0], c[1],
                          c[2] + origin[2]])
                .collect();
            assert_eq!(out.cells, shifted, "{origin:?}");
            assert_eq!(rng.next_long(), base_next,
                       "{origin:?}");
        }
    }

    #[test]
    fn origin_at_sea_level_is_rejected_without_rng() {
        // Gate is origin y <= sea_level - 1 (62), checked
        // before any draw.
        let mut rng =
            horizon_core::random::LegacyRandom::new(7);
        let out = blue_ice_cells(
            [0, 63, 0], crate::features::SEA_LEVEL,
            &mut rng, seeded_ocean);
        assert!(!out.placed && out.cells.is_empty());
        let mut expect =
            horizon_core::random::LegacyRandom::new(7);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn origin_cap_is_relative_to_sea_level() {
        // Pin the cap parameter itself, not just the
        // production instance of it: cap =
        // sea_level - 1 at ANY sea level. An origin
        // exactly at the cap places; one above it
        // (at sea level, and higher) is rejected
        // with no writes and no RNG draws. Sea
        // levels 50 and 70 straddle production
        // (63 / cap 62), so a cap hardcoded to the
        // absolute 62 fails here in both directions:
        // 69 must place, 50 must not.
        assert_eq!(
            BLUE_ICE_ORIGIN_Y_CAP_BELOW_SEA_LEVEL, 1);
        for sea_level in [50, crate::features::SEA_LEVEL, 70] {
            let cap = sea_level
                - BLUE_ICE_ORIGIN_Y_CAP_BELOW_SEA_LEVEL;
            // Seeded ocean relative to the cap:
            // water up to the cap, packed-ice seeding
            // neighbour east of the origin.
            let ocean = move |x: i32, y: i32, z: i32| {
                if (x, y, z) == (1, cap, 0) {
                    BlueIceBlock::PackedIce
                } else if y <= cap {
                    BlueIceBlock::Water
                } else {
                    BlueIceBlock::Air
                }
            };
            let mut rng =
                horizon_core::random::LegacyRandom::new(42);
            let at_cap = blue_ice_cells(
                [0, cap, 0], sea_level, &mut rng, ocean);
            assert!(at_cap.placed,
                "sea_level {sea_level}: {at_cap:?}");
            assert_eq!(at_cap.cells[0], [0, cap, 0]);
            for above in [cap + 1, cap + 5] {
                let mut rng =
                    horizon_core::random::LegacyRandom::new(7);
                let out = blue_ice_cells(
                    [0, above, 0], sea_level,
                    &mut rng, ocean);
                assert!(!out.placed && out.cells.is_empty(),
                    "sea_level {sea_level} origin {above}: \
                     {out:?}");
                let mut expect =
                    horizon_core::random::LegacyRandom::new(7);
                assert_eq!(rng.next_long(),
                           expect.next_long());
            }
        }
    }

    /// `RandomSource` wrapper recording every
    /// `next_int_bound` bound and drawn value,
    /// delegating all draws to an inner
    /// `LegacyRandom` so the stream — and therefore
    /// the blob — is unchanged.
    struct CountingRandom {
        inner: horizon_core::random::LegacyRandom,
        bounds: Vec<i32>,
        values: Vec<i32>,
    }

    struct CountingPositional(
        horizon_core::random::LegacyPositionalRandom,
    );

    impl CountingRandom {
        fn wrap(
            inner: horizon_core::random::LegacyRandom,
        ) -> Self {
            Self {
                inner,
                bounds: Vec::new(),
                values: Vec::new(),
            }
        }
    }

    impl horizon_core::random::PositionalRandom
        for CountingPositional
    {
        type Source = CountingRandom;
        fn at(
            &self,
            position: horizon_core::position::BlockPos,
        ) -> CountingRandom {
            CountingRandom::wrap(self.0.at(position))
        }
        fn from_seed(&self, seed: i64) -> CountingRandom {
            CountingRandom::wrap(self.0.from_seed(seed))
        }
        fn from_hash_of(&self, name: &str) -> CountingRandom {
            CountingRandom::wrap(self.0.from_hash_of(name))
        }
        fn from_hash_of_utf16(
            &self,
            name: &[u16],
        ) -> CountingRandom {
            CountingRandom::wrap(
                self.0.from_hash_of_utf16(name))
        }
    }

    impl RandomSource for CountingRandom {
        type Positional = CountingPositional;
        fn set_seed(&mut self, seed: i64) {
            self.inner.set_seed(seed);
        }
        fn next_int(&mut self) -> i32 {
            self.inner.next_int()
        }
        fn next_int_bound(
            &mut self,
            bound: i32,
        ) -> Result<i32, horizon_core::random::InvalidBound>
        {
            self.bounds.push(bound);
            let value = self.inner.next_int_bound(bound);
            if let Ok(value) = value {
                self.values.push(value);
            }
            value
        }
        fn next_long(&mut self) -> i64 {
            self.inner.next_long()
        }
        fn next_boolean(&mut self) -> bool {
            self.inner.next_boolean()
        }
        fn next_float(&mut self) -> f32 {
            self.inner.next_float()
        }
        fn next_double(&mut self) -> f64 {
            self.inner.next_double()
        }
        fn next_gaussian(&mut self) -> f64 {
            self.inner.next_gaussian()
        }
        fn fork_positional(&mut self) -> CountingPositional {
            CountingPositional(self.inner.fork_positional())
        }
        fn fork(&mut self) -> Self {
            Self::wrap(self.inner.fork())
        }
    }

    #[test]
    fn growth_attempts_are_exactly_the_named_constant() {
        // Pin the density parameter to the vendored
        // loop: the constant is Horizon's hardcoded
        // 200 (unproven vs BDS, see its doc), and a
        // placed attempt consumes exactly that many
        // growth attempts. Every attempt draws six
        // bounds — dy: 5 then 6; dx/dz: radius twice
        // each, radius in 1..=3, never skipped (see
        // `blue_ice_cells`) — so the recorded bound
        // stream is 200 groups of [5, 6, r, r, r, r].
        // If the vendored 200 drifts, this fails.
        assert_eq!(BLUE_ICE_GROWTH_ATTEMPTS, 200);
        let mut rng = CountingRandom::wrap(
            horizon_core::random::LegacyRandom::new(42));
        let out = blue_ice_cells(
            [0, 62, 0], crate::features::SEA_LEVEL,
            &mut rng, seeded_ocean);
        assert!(out.placed, "{out:?}");
        assert_eq!(rng.bounds.len(),
                   BLUE_ICE_GROWTH_ATTEMPTS * 6);
        for attempt in rng.bounds.chunks_exact(6) {
            assert_eq!((attempt[0], attempt[1]), (5, 6));
            assert!(attempt[2..].iter()
                .all(|r| (1..=3).contains(r)),
                "{attempt:?}");
            assert_eq!(attempt[2], attempt[3]);
            assert_eq!(attempt[4], attempt[5]);
        }
        // Exact stream, not just bound shapes: replay
        // Horizon's draw formula on a fresh stream
        // with the same seed. Radius is a function of
        // the dy VALUES (`3 + dy / 2` truncating
        // toward zero when dy < 2, else 3; dy in
        // -5..=4, so radius in 1..=3 and the
        // `radius < 1` skip never fires), so a
        // radius-formula drift that still yields
        // paired bounds in 1..=3 — floor division,
        // a moved dy threshold — fails here. The
        // final-state equality also pins that no
        // draw of any other kind (next_long,
        // next_boolean, ...) is interleaved: any
        // extra consumption desyncs the streams even
        // if the recorded bounds still match.
        let mut expect_rng =
            horizon_core::random::LegacyRandom::new(42);
        let mut expect_bounds = Vec::new();
        for _ in 0..BLUE_ICE_GROWTH_ATTEMPTS {
            expect_bounds.push(5);
            let dy = expect_rng.next_int_bound(5).unwrap();
            expect_bounds.push(6);
            let dy = dy
                - expect_rng.next_int_bound(6).unwrap();
            assert!((-5..=4).contains(&dy), "dy {dy}");
            let radius = if dy < 2 { 3 + dy / 2 } else { 3 };
            assert!((1..=3).contains(&radius),
                    "dy {dy} radius {radius}");
            for _ in 0..4 {
                expect_bounds.push(radius);
                expect_rng.next_int_bound(radius).unwrap();
            }
        }
        assert_eq!(rng.bounds, expect_bounds);
        assert_eq!(rng.next_long(), expect_rng.next_long());
        // Writes are bounded by origin + attempts.
        assert!(out.cells.len()
            <= BLUE_ICE_GROWTH_ATTEMPTS + 1);
    }

    #[test]
    fn growth_attempt_radius_distribution_matches_dy_law() {
        // Distribution, not just one stream: dy =
        // next_int_bound(5) - next_int_bound(6) over
        // the 30 equally likely draw pairs gives
        // dy -5..=4 counts [1, 2, 3, 4, 5, 5, 4, 3,
        // 2, 1], and radius = 3 + dy / 2 (truncating
        // toward zero, dy < 2; else 3) folds those
        // into radius 1/2/3 counts [3, 7, 20] / 30.
        // A floor-division or bound-swap drift keeps
        // every radius inside 1..=3 (passing the
        // shape checks above) but moves these shares
        // by far more than the tolerance. Fixed
        // seeds, so the sample is deterministic; the
        // per-seed caps (exactly 200 attempts, at
        // most origin + 200 writes) hold throughout.
        const SEEDS: i64 = 256;
        let mut radius_counts = [0usize; 3];
        for seed in 0..SEEDS {
            let mut rng = CountingRandom::wrap(
                horizon_core::random::LegacyRandom::new(seed));
            let out = blue_ice_cells(
                [0, 62, 0], crate::features::SEA_LEVEL,
                &mut rng, seeded_ocean);
            assert!(out.placed, "seed {seed}: {out:?}");
            assert_eq!(rng.bounds.len(),
                       BLUE_ICE_GROWTH_ATTEMPTS * 6,
                       "seed {seed}");
            assert!(out.cells.len()
                <= BLUE_ICE_GROWTH_ATTEMPTS + 1,
                "seed {seed}: {out:?}");
            for attempt in rng.bounds.chunks_exact(6) {
                assert_eq!((attempt[0], attempt[1]), (5, 6),
                           "seed {seed}: {attempt:?}");
                assert!((1..=3).contains(&attempt[2]),
                        "seed {seed}: {attempt:?}");
                radius_counts[(attempt[2] - 1) as usize] += 1;
            }
        }
        let total =
            SEEDS as usize * BLUE_ICE_GROWTH_ATTEMPTS;
        assert_eq!(radius_counts.iter().sum::<usize>(),
                   total);
        for (radius, expect) in [(1usize, 3.0 / 30.0),
                                 (2, 7.0 / 30.0),
                                 (3, 20.0 / 30.0)]
        {
            let share = radius_counts[radius - 1] as f64
                / total as f64;
            assert!((share - expect).abs() < 0.02,
                "radius {radius}: share {share:.4}, \
                 expect {expect:.4}, \
                 counts {radius_counts:?}");
        }
    }

    #[test]
    fn growth_candidate_distribution_is_horizontally_symmetric() {
        // Symmetry of the growth LAW, candidate level:
        // dx and dz are each the difference of two
        // independent uniforms on 0..radius, so the
        // horizontal candidate distribution is
        // invariant under dx -> -dx, dz -> -dz and
        // dx <-> dz, with dx/dz independent given the
        // radius. (dy is deliberately NOT symmetric:
        // its -5..=4 law is downward-biased, pinned
        // by the radius/caps tests; and written cells
        // under `seeded_ocean` are east-biased by the
        // seeding packed neighbour, which is terrain,
        // not law — candidate draws are unconditional,
        // so they are what this pin measures.) The
        // radius mixture (1/2/3 at 3/7/20 per 30, see
        // the radius pin) folds the per-radius
        // triangular laws into marginal shares
        // P(+-2) = 2/27, P(+-1) = 223/1080,
        // P(0) = 79/180 for BOTH axes, and
        // independence gives P(dx == dz) =
        // 1/10 + 7/80 + 38/243. The pooled diagonal
        // alone could hide a per-radius coupling
        // compensated across radii, so the joint
        // law is also pinned conditional on each
        // radius: P(dx, dz | r) is exactly the
        // product of the two triangular marginals
        // (r - |offset|) / r^2, with per-radius
        // diagonal 1, 3/8, 19/81 for r = 1, 2, 3
        // and zero mass at |offset| >= r. An
        // asymmetric drift —
        // one axis drawn as a single uniform, a
        // shifted/one-sided difference, dz copied
        // from dx, a bound differing per axis — moves
        // a share, a mirror pair, the axis-vs-axis
        // gap or the diagonal far past the tolerance,
        // while every radius stays in 1..=3 and the
        // bound stream still matches. Fixed seeds, so
        // the sample is deterministic.
        const SEEDS: i64 = 256;
        // Candidate counts per offset -2..=2.
        let mut dx_counts = [0usize; 5];
        let mut dz_counts = [0usize; 5];
        let mut joint = [[0usize; 5]; 5];
        let mut joint_by_radius =
            [[[0usize; 5]; 5]; 3];
        let mut radius_totals = [0usize; 3];
        for seed in 0..SEEDS {
            let mut rng = CountingRandom::wrap(
                horizon_core::random::LegacyRandom::new(seed));
            let out = blue_ice_cells(
                [0, 62, 0], crate::features::SEA_LEVEL,
                &mut rng, seeded_ocean);
            assert!(out.placed, "seed {seed}: {out:?}");
            assert_eq!(rng.bounds.len(),
                       BLUE_ICE_GROWTH_ATTEMPTS * 6,
                       "seed {seed}");
            assert_eq!(rng.values.len(), rng.bounds.len(),
                       "seed {seed}");
            for (bounds, values) in rng
                .bounds
                .chunks_exact(6)
                .zip(rng.values.chunks_exact(6))
            {
                assert_eq!((bounds[0], bounds[1]), (5, 6),
                           "seed {seed}: {bounds:?}");
                let radius = bounds[2];
                assert!(bounds[2..].iter()
                    .all(|b| *b == radius),
                    "seed {seed}: {bounds:?}");
                assert!(values[2..].iter()
                    .all(|v| (0..radius).contains(v)),
                    "seed {seed}: {values:?}");
                let dx = values[2] - values[3];
                let dz = values[4] - values[5];
                assert!((-2..=2).contains(&dx)
                    && (-2..=2).contains(&dz),
                    "seed {seed}: dx {dx} dz {dz}");
                dx_counts[(dx + 2) as usize] += 1;
                dz_counts[(dz + 2) as usize] += 1;
                joint[(dx + 2) as usize]
                     [(dz + 2) as usize] += 1;
                joint_by_radius[(radius - 1) as usize]
                    [(dx + 2) as usize]
                    [(dz + 2) as usize] += 1;
                radius_totals[(radius - 1) as usize] += 1;
            }
        }
        let total =
            SEEDS as usize * BLUE_ICE_GROWTH_ATTEMPTS;
        assert_eq!(dx_counts.iter().sum::<usize>(), total);
        assert_eq!(dz_counts.iter().sum::<usize>(), total);
        let share = |count: usize| count as f64 / total as f64;
        // Exact marginal law, both axes.
        for (offset, expect) in [
            (-2, 2.0 / 27.0),
            (-1, 223.0 / 1080.0),
            (0, 79.0 / 180.0),
            (1, 223.0 / 1080.0),
            (2, 2.0 / 27.0),
        ] {
            for (axis, counts) in
                [("dx", &dx_counts), ("dz", &dz_counts)]
            {
                let got = share(counts[(offset + 2) as usize]);
                assert!((got - expect).abs() < 0.01,
                    "{axis} {offset}: share {got:.4}, \
                     expect {expect:.4}, \
                     dx {dx_counts:?} dz {dz_counts:?}");
            }
        }
        // Mirror symmetry per axis and axis-vs-axis
        // agreement at every offset.
        for counts in [&dx_counts, &dz_counts] {
            for offset in [1usize, 2] {
                let pair_gap = share(counts[2 + offset]
                    .abs_diff(counts[2 - offset]));
                assert!(pair_gap < 0.01,
                    "mirror +-{offset}: gap {pair_gap:.4}, \
                     dx {dx_counts:?} dz {dz_counts:?}");
            }
        }
        for offset in 0..5 {
            let axis_gap = share(dx_counts[offset]
                .abs_diff(dz_counts[offset]));
            assert!(axis_gap < 0.01,
                "dx vs dz at {}: gap {axis_gap:.4}, \
                 dx {dx_counts:?} dz {dz_counts:?}",
                offset as i32 - 2);
        }
        // Joint symmetry: swapping the axes or
        // flipping either sign leaves every cell
        // share unchanged, and the diagonal share
        // matches independence given the radius (a
        // dz := dx copy keeps both marginals and all
        // mirror pairs yet puts the diagonal at 1).
        for dx in 0..5 {
            for dz in 0..5 {
                for (label, other) in [
                    ("swap", joint[dz][dx]),
                    ("flip-x", joint[4 - dx][dz]),
                    ("flip-z", joint[dx][4 - dz]),
                ] {
                    let gap =
                        share(joint[dx][dz].abs_diff(other));
                    assert!(gap < 0.01,
                        "{label} ({}, {}): gap {gap:.4}, \
                         joint {joint:?}",
                        dx as i32 - 2, dz as i32 - 2);
                }
            }
        }
        let diagonal: usize =
            (0..5).map(|i| joint[i][i]).sum();
        let expect_diagonal =
            1.0 / 10.0 + 7.0 / 80.0 + 38.0 / 243.0;
        assert!(
            (share(diagonal) - expect_diagonal).abs() < 0.01,
            "diagonal share {:.4}, expect \
             {expect_diagonal:.4}, joint {joint:?}",
            share(diagonal));
        // Conditional independence given the radius,
        // exact joint law per radius (see header):
        // every (dx, dz) cell matches the product
        // of the triangular marginals, cells at
        // |offset| >= radius are exactly empty, and
        // each radius diagonal matches its exact
        // share. A dz := dx coupling at any single
        // radius (or an anti-diagonal coupling
        // cancelling it in the pooled diagonal)
        // moves that radius diagonal and its
        // off-diagonal cells far past tolerance.
        assert_eq!(radius_totals.iter().sum::<usize>(),
                   total);
        for radius in 1..=3usize {
            let total_r = radius_totals[radius - 1];
            assert!(total_r > 0,
                "radius {radius} never drawn");
            assert_eq!(
                joint_by_radius[radius - 1]
                    .iter().flatten().sum::<usize>(),
                total_r, "radius {radius}");
            let tri = |offset: i32| -> f64 {
                if offset.abs() < radius as i32 {
                    (radius as i32 - offset.abs()) as f64
                        / (radius * radius) as f64
                } else {
                    0.0
                }
            };
            for dx in -2..=2i32 {
                for dz in -2..=2i32 {
                    let count = joint_by_radius
                        [radius - 1]
                        [(dx + 2) as usize]
                        [(dz + 2) as usize];
                    let expect = tri(dx) * tri(dz);
                    if expect == 0.0 {
                        assert_eq!(count, 0,
                            "radius {radius} ({dx}, {dz}) \
                             outside triangular support");
                    } else {
                        let got =
                            count as f64 / total_r as f64;
                        assert!((got - expect).abs() < 0.01,
                            "radius {radius} ({dx}, {dz}): \
                             share {got:.4}, expect \
                             {expect:.4}");
                    }
                }
            }
            let diagonal_r: usize = (0..5)
                .map(|i| joint_by_radius[radius - 1][i][i])
                .sum();
            let expect_diagonal_r = match radius {
                1 => 1.0,
                2 => 3.0 / 8.0,
                _ => 19.0 / 81.0,
            };
            let got_diagonal_r =
                diagonal_r as f64 / total_r as f64;
            assert!(
                (got_diagonal_r - expect_diagonal_r).abs()
                    < 0.01,
                "radius {radius} diagonal share \
                 {got_diagonal_r:.4}, expect \
                 {expect_diagonal_r:.4}");
        }
    }

    #[test]
    fn growth_dx_dz_independence_diagonal_cells_exact() {
        // Independence at the CELL level, not just the
        // draw level: the symmetry pin above derives
        // dx/dz from the recorded RNG values, so a
        // coupled candidate construction -- dz := dx,
        // [dx, dy, dx], axes swapped, one axis reused
        // for both coordinates -- would keep every
        // bound, value, marginal and draw-diagonal
        // intact while stamping only diagonal (or
        // transposed) growth. Here the exact written
        // cells are predicted from the independent
        // draws and compared in write order. Under
        // `seeded_ocean` every terrain cell is
        // replaceable (water / air / the packed
        // seeding neighbour) and no terrain cell is
        // blue, so a candidate writes iff it is not
        // already written (written cells read back
        // blue, outside the replaceable set) and a
        // face neighbour is already written, starting
        // from the origin write. Any dx/dz coupling
        // in the candidate position desyncs the
        // predicted cells from the actual cells.
        // Coverage counters prove the diagonal and
        // off-diagonal cases are exercised, not
        // vacuous: the candidate diagonal share
        // matches independence given the radius
        // (same law as the symmetry pin), both
        // off-diagonal orientations and all sign
        // quadrants occur, and written growth lands
        // off the x == z diagonal on both sides.
        // Stratified by dy row as well: the pooled
        // and per-radius diagonal/joint pins (the
        // symmetry test above) aggregate dy rows
        // sharing a radius, so a draw coupling
        // confined to one dy row and compensated on
        // another row of the same radius (dz := dx
        // here, dz := -dx there) could cancel in
        // every aggregate while no single row is
        // independent. Per dy row the joint law is
        // still exactly the product of the two
        // triangular marginals for that row's radius
        // (1 at dy -5/-4, 2 at dy -3/-2, 3 at
        // dy -1..=4), with diagonal share 1, 3/8,
        // 19/81 by radius; each row's radius bound
        // is also checked against its dy, so the
        // strata cannot be mislabelled.
        const SEEDS: i64 = 256;
        let mut diagonal = 0usize;
        let mut anti_diagonal = 0usize;
        let mut quadrants = [0usize; 4];
        let mut written_off_diagonal = [0usize; 2];
        // Per dy row (-5..=4): totals, diagonal
        // count, and the full (dx, dz) joint.
        let mut dy_totals = [0usize; 10];
        let mut dy_diagonal = [0usize; 10];
        let mut dy_joint = [[[0usize; 5]; 5]; 10];
        for seed in 0..SEEDS {
            let mut rng = CountingRandom::wrap(
                horizon_core::random::LegacyRandom::new(seed));
            let out = blue_ice_cells(
                [0, 62, 0], crate::features::SEA_LEVEL,
                &mut rng, seeded_ocean);
            assert!(out.placed, "seed {seed}: {out:?}");
            assert_eq!(rng.bounds.len(),
                       BLUE_ICE_GROWTH_ATTEMPTS * 6,
                       "seed {seed}");
            assert_eq!(rng.values.len(), rng.bounds.len(),
                       "seed {seed}");
            let mut predicted: Vec<[i32; 3]> =
                vec![[0, 62, 0]];
            for (bounds, values) in rng
                .bounds
                .chunks_exact(6)
                .zip(rng.values.chunks_exact(6))
            {
                assert_eq!((bounds[0], bounds[1]), (5, 6),
                           "seed {seed}: {bounds:?}");
                assert!(bounds[2..].iter()
                    .all(|b| *b == bounds[2]),
                    "seed {seed}: {bounds:?}");
                let dy = values[0] - values[1];
                let dx = values[2] - values[3];
                let dz = values[4] - values[5];
                assert!((-2..=2).contains(&dx)
                    && (-2..=2).contains(&dz),
                    "seed {seed}: dx {dx} dz {dz}");
                assert!((-5..=4).contains(&dy),
                    "seed {seed}: dy {dy}");
                let radius = if dy < 2 {
                    3 + dy / 2
                } else {
                    3
                };
                assert_eq!(bounds[2], radius,
                    "seed {seed}: dy {dy} bounds {bounds:?}");
                let dy_idx = (dy + 5) as usize;
                dy_totals[dy_idx] += 1;
                if dx == dz {
                    diagonal += 1;
                    dy_diagonal[dy_idx] += 1;
                }
                dy_joint[dy_idx][(dx + 2) as usize]
                    [(dz + 2) as usize] += 1;
                if dx == -dz && dx != 0 {
                    anti_diagonal += 1;
                }
                if dx != 0 && dz != 0 {
                    quadrants[usize::from(dx > 0) * 2
                        + usize::from(dz > 0)] += 1;
                }
                let candidate = [dx, 62 + dy, dz];
                let touches_written = [
                    [1, 0, 0], [-1, 0, 0],
                    [0, 1, 0], [0, -1, 0],
                    [0, 0, 1], [0, 0, -1],
                ]
                .iter()
                .any(|step| {
                    predicted.contains(&[
                        candidate[0] + step[0],
                        candidate[1] + step[1],
                        candidate[2] + step[2],
                    ])
                });
                if !predicted.contains(&candidate)
                    && touches_written
                {
                    predicted.push(candidate);
                }
            }
            assert_eq!(out.cells, predicted,
                "seed {seed}: written cells coupled \
                 or transposed vs independent dx/dz");
            for cell in &out.cells[1..] {
                if cell[0] > cell[2] {
                    written_off_diagonal[0] += 1;
                } else if cell[0] < cell[2] {
                    written_off_diagonal[1] += 1;
                }
            }
        }
        let total =
            SEEDS as usize * BLUE_ICE_GROWTH_ATTEMPTS;
        let expect_diagonal =
            1.0 / 10.0 + 7.0 / 80.0 + 38.0 / 243.0;
        let diagonal_share = diagonal as f64 / total as f64;
        assert!(
            (diagonal_share - expect_diagonal).abs() < 0.01,
            "diagonal share {diagonal_share:.4}, expect \
             {expect_diagonal:.4}");
        // Per-dy independence (see header): every
        // row is exercised, its joint cells match
        // the product of the triangular marginals
        // for the row's radius (exactly empty
        // outside the support), and its diagonal
        // share matches that radius exactly. The
        // thinnest row (dy = 4, 1/30 of attempts)
        // still holds >1,000 candidates, so the
        // 0.02 tolerance is wide for the fixed-seed
        // sample yet far inside the shift any
        // single-row dz := dx / dz := -dx coupling
        // makes (diagonal to 1, or to P(dx == 0)).
        assert_eq!(dy_totals.iter().sum::<usize>(),
                   total);
        assert_eq!(dy_diagonal.iter().sum::<usize>(),
                   diagonal);
        for dy in -5..=4i32 {
            let dy_idx = (dy + 5) as usize;
            let total_dy = dy_totals[dy_idx];
            assert!(total_dy > 1_000,
                "dy {dy}: only {total_dy} candidates");
            assert_eq!(
                dy_joint[dy_idx]
                    .iter().flatten().sum::<usize>(),
                total_dy, "dy {dy}");
            let radius = if dy < 2 {
                3 + dy / 2
            } else {
                3
            };
            let tri = |offset: i32| -> f64 {
                if offset.abs() < radius {
                    (radius - offset.abs()) as f64
                        / (radius * radius) as f64
                } else {
                    0.0
                }
            };
            for dx in -2..=2i32 {
                for dz in -2..=2i32 {
                    let count = dy_joint[dy_idx]
                        [(dx + 2) as usize]
                        [(dz + 2) as usize];
                    let expect = tri(dx) * tri(dz);
                    if expect == 0.0 {
                        assert_eq!(count, 0,
                            "dy {dy} ({dx}, {dz}) outside \
                             triangular support");
                    } else {
                        let got =
                            count as f64 / total_dy as f64;
                        assert!((got - expect).abs() < 0.02,
                            "dy {dy} ({dx}, {dz}): share \
                             {got:.4}, expect {expect:.4}");
                    }
                }
            }
            let expect_diagonal_dy = match radius {
                1 => 1.0,
                2 => 3.0 / 8.0,
                _ => 19.0 / 81.0,
            };
            let got_diagonal_dy = dy_diagonal[dy_idx]
                as f64 / total_dy as f64;
            assert!(
                (got_diagonal_dy - expect_diagonal_dy)
                    .abs() < 0.02,
                "dy {dy} diagonal share \
                 {got_diagonal_dy:.4}, expect \
                 {expect_diagonal_dy:.4}");
        }
        assert!(anti_diagonal > 1_000,
            "anti-diagonal candidates {anti_diagonal}");
        assert!(quadrants.iter().all(|&count| count > 1_000),
            "quadrant candidates {quadrants:?}");
        assert!(written_off_diagonal.iter()
                .all(|&count| count > 128),
            "written off-diagonal {written_off_diagonal:?}");
    }

    #[test]
    fn growth_written_caps_are_tight_and_downward_biased() {
        // Cap distribution of what actually lands:
        // every growth write inside dx/dz +-2 and
        // dy -5..=4, and over fixed seeds every cap
        // face is attained (the caps are tight, not
        // a smaller box), every dy row lands at
        // least once, and the downward dy mean
        // (-0.5 = E[next_int_bound(5)] -
        // E[next_int_bound(6)] = 2 - 2.5) shows up
        // as more growth below the origin than
        // above it. The two dy tails are equally
        // likely candidates (1/30 each) but the top
        // cap row lands rarer: dy = 4 draws radius
        // 3, spreading dx/dz away from blue
        // adjacency, while dy = -5 draws radius 1
        // (dx = dz = 0, the origin column). The
        // caps are dy-dependent, not one global
        // box: bottom rows are column-only, dy
        // -3/-2 stay within +-1 (and attain all
        // four +-1 faces, so that band is tight
        // too), only dy -1..=4 reach +-2. Written
        // cells are distinct per seed and their
        // dy mean is strictly negative.
        const SEEDS: i64 = 256;
        // Growth writes per dy row, dy -5..=4.
        let mut row_counts = [0usize; 10];
        let (mut min_x, mut max_x) = (i32::MAX, i32::MIN);
        let (mut min_z, mut max_z) = (i32::MAX, i32::MIN);
        let (mut min_dy, mut max_dy) =
            (i32::MAX, i32::MIN);
        // Faces of the dy -3/-2 band (cap +-1).
        let (mut mid_min_x, mut mid_max_x) =
            (i32::MAX, i32::MIN);
        let (mut mid_min_z, mut mid_max_z) =
            (i32::MAX, i32::MIN);
        let mut dy_sum: i64 = 0;
        for seed in 0..SEEDS {
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let out = blue_ice_cells(
                [0, 62, 0], crate::features::SEA_LEVEL,
                &mut rng, seeded_ocean);
            assert!(out.placed, "seed {seed}: {out:?}");
            assert_eq!(out.cells[0], [0, 62, 0],
                       "seed {seed}");
            assert!(out.cells.len() > 1
                && out.cells.len()
                    <= BLUE_ICE_GROWTH_ATTEMPTS + 1,
                "seed {seed}: {out:?}");
            let distinct: HashSet<[i32; 3]> =
                out.cells.iter().copied().collect();
            assert_eq!(distinct.len(), out.cells.len(),
                "seed {seed}: duplicate written cell \
                 {out:?}");
            for cell in &out.cells[1..] {
                let (dx, dy, dz) =
                    (cell[0], cell[1] - 62, cell[2]);
                assert!((-2..=2).contains(&dx)
                    && (-5..=4).contains(&dy)
                    && (-2..=2).contains(&dz),
                    "seed {seed}: {cell:?}");
                // Dy-dependent cap, exact per band.
                let cap = match dy {
                    -5 | -4 => 0,
                    -3 | -2 => 1,
                    _ => 2,
                };
                assert!(dx.abs() <= cap
                    && dz.abs() <= cap,
                    "seed {seed}: dy {dy} cap {cap} \
                     {cell:?}");
                if (-3..=-2).contains(&dy) {
                    mid_min_x = mid_min_x.min(dx);
                    mid_max_x = mid_max_x.max(dx);
                    mid_min_z = mid_min_z.min(dz);
                    mid_max_z = mid_max_z.max(dz);
                }
                dy_sum += dy as i64;
                row_counts[(dy + 5) as usize] += 1;
                min_x = min_x.min(dx);
                max_x = max_x.max(dx);
                min_z = min_z.min(dz);
                max_z = max_z.max(dz);
                min_dy = min_dy.min(dy);
                max_dy = max_dy.max(dy);
            }
        }
        assert_eq!(
            (min_x, max_x, min_z, max_z, min_dy, max_dy),
            (-2, 2, -2, 2, -5, 4),
            "cap faces not all attained: {row_counts:?}");
        assert!(row_counts.iter().all(|&c| c > 0),
                "{row_counts:?}");
        let below: usize = row_counts[..5].iter().sum();
        let above: usize = row_counts[6..].iter().sum();
        assert!(below > above,
            "below {below} above {above}: {row_counts:?}");
        assert!(row_counts[9] < row_counts[0],
                "{row_counts:?}");
        assert_eq!(
            (mid_min_x, mid_max_x,
             mid_min_z, mid_max_z),
            (-1, 1, -1, 1),
            "dy -3/-2 band faces not all attained: \
             {row_counts:?}");
        assert!(dy_sum < 0,
            "written dy mean not downward: sum \
             {dy_sum} {row_counts:?}");
    }

    #[test]
    fn growth_distribution_invariant_under_already_blue_and_freeze_terrain() {
        // Distribution x protection x freeze order,
        // raw-growth level: identical terrain except
        // the west cell, which is in turn fresh air,
        // plain ice (what a freeze-first pass makes
        // of surface water), pre-existing blue ice,
        // and `Other` (the snow-cap classification a
        // freeze-first pass leaves). East packed ice
        // seeds, stone elsewhere, so the only cells
        // growth can ever write are the origin, east
        // and west. Per seed the whole attempt stream
        // must be invariant across the four terrains:
        // same 200 attempts, same recorded bounds,
        // same final RNG state, same east conversion
        // -- already-blue / snow protection and the
        // freeze-order terrain swap change only the
        // west cell's partition (air/ice convert on
        // exactly the seeds air converts on; blue /
        // snow never write), never the distribution
        // of attempts around them. A protection that
        // consumed or skipped draws, or a freeze
        // terrain that quietly became replaceable /
        // protected, fails here even though each
        // terrain alone still grows a plausible blob.
        // (Guard-level freeze composition is pinned
        // by `freeze_first_snow_and_already_blue_
        // survive_blue_stamp` and `freeze_ice_
        // converts_but_snow_and_blue_do_not`.)
        const SEEDS: i64 = 128;
        let (mut east_hits, mut west_hits) = (0usize, 0usize);
        for seed in 0..SEEDS {
            // (bounds, next draw, east, west) of the
            // fresh-air reference terrain for this seed.
            let mut reference: Option<(
                Vec<i32>, i64, bool, bool,
            )> = None;
            for (west, convertible) in [
                (BlueIceBlock::Air, true),
                (BlueIceBlock::Ice, true),
                (BlueIceBlock::BlueIce, false),
                (BlueIceBlock::Other, false),
            ] {
                let mut rng = CountingRandom::wrap(
                    horizon_core::random::LegacyRandom::new(
                        seed));
                let out = blue_ice_cells(
                    [0, 62, 0], crate::features::SEA_LEVEL,
                    &mut rng,
                    move |x, y, z| match (x, y, z) {
                        (0, 62, 0) => BlueIceBlock::Water,
                        (1, 62, 0) =>
                            BlueIceBlock::PackedIce,
                        (-1, 62, 0) => west,
                        _ => BlueIceBlock::Other,
                    });
                assert!(out.placed,
                        "{west:?} seed {seed}: {out:?}");
                assert_eq!(out.cells[0], [0, 62, 0],
                           "{west:?} seed {seed}: {out:?}");
                assert!(out.cells.iter().all(|c|
                    *c == [0, 62, 0] || *c == [1, 62, 0]
                        || *c == [-1, 62, 0]),
                    "{west:?} seed {seed}: {out:?}");
                let mut deduped = out.cells.clone();
                deduped.sort_unstable();
                deduped.dedup();
                assert_eq!(deduped.len(), out.cells.len(),
                           "{west:?} seed {seed}: {out:?}");
                assert_eq!(rng.bounds.len(),
                           BLUE_ICE_GROWTH_ATTEMPTS * 6,
                           "{west:?} seed {seed}");
                let east = out.cells.contains(&[1, 62, 0]);
                let west_written =
                    out.cells.contains(&[-1, 62, 0]);
                assert_eq!(out.cells.len(),
                           1 + east as usize
                               + west_written as usize,
                           "{west:?} seed {seed}: {out:?}");
                let next = rng.next_long();
                match &reference {
                    None => {
                        east_hits += east as usize;
                        west_hits += west_written as usize;
                        reference = Some((
                            rng.bounds.clone(), next,
                            east, west_written));
                    }
                    Some((bounds, ref_next, ref_east,
                          ref_west)) => {
                        assert_eq!(&rng.bounds, bounds,
                            "{west:?} seed {seed}:                              attempt stream drifted");
                        assert_eq!(next, *ref_next,
                            "{west:?} seed {seed}:                              RNG state drifted");
                        assert_eq!(east, *ref_east,
                            "{west:?} seed {seed}: {out:?}");
                        assert_eq!(west_written,
                                   convertible && *ref_west,
                            "{west:?} seed {seed}: {out:?}");
                    }
                }
            }
        }
        // Candidate law for one side cell: dy = 0
        // with probability 5/30 (radius 3), dx = +-1
        // with probability 2/9, dz = 0 with
        // probability 1/3, so 1/81 per attempt and
        // ~91.6% of seeds hit each side at least
        // once in 200 attempts. Both sides clear
        // 3/4 of seeds and track each other: an
        // east/west asymmetry in the dx law (sign
        // flip, swapped draw order) moves one count
        // far outside this band.
        assert!(east_hits > SEEDS as usize * 3 / 4,
                "east {east_hits}/{SEEDS}");
        assert!(west_hits > SEEDS as usize * 3 / 4,
                "west {west_hits}/{SEEDS}");
        assert!(east_hits.abs_diff(west_hits) <= 20,
                "east {east_hits} west {west_hits}");
    }

    #[test]
    fn growth_distribution_invariant_under_symmetric_already_blue_terrain() {
        // Already-blue terrain x horizontal symmetry,
        // written-cell level. The candidate symmetry
        // pin measures draws under `seeded_ocean` (no
        // blue terrain, east-biased seeding neighbour)
        // and the already-blue invariance pin swaps a
        // single west cell; neither pins what lands
        // when already-blue terrain itself is
        // horizontally symmetric and feeds growth
        // adjacency on every side. Here the ring at
        // y=62 -- cardinal (+-2, 0)/(0, +-2) plus
        // corners (+-2, +-2) -- and the packed seeding
        // neighbours (+-1, 0)/(0, +-1) are invariant
        // under dx -> -dx, dz -> -dz and dx <-> dz
        // (water at/below 62, air above elsewhere), so
        // the written growth distribution, summed over
        // dy (deliberately downward-biased, not part
        // of the symmetry), must be invariant under
        // the same three maps. Coupling is exact, not
        // just statistical: per seed the written cells
        // are predicted from the recorded draws (a
        // candidate writes iff it is replaceable, not
        // already written, and face-touches written or
        // ring blue) in write order, for the ring in
        // turn blue, `Other` (protected, no adjacency)
        // and air (replaceable, no adjacency), with
        // the bound/value stream and final RNG state
        // identical across the three terrains. A
        // dropped west/north adjacency probe, blue
        // read as protected on one side, ring cells
        // overwritten, or a terrain-dependent draw
        // skip desyncs the prediction or the stream
        // even though each terrain alone still grows
        // a plausible blob; blue adjacency must also
        // strictly extend the `Other` blob (superset
        // per seed, extra cells in aggregate), so a
        // ring that silently stopped feeding adjacency
        // fails too. Fixed seeds; the mirror tolerance
        // is a share of total written growth (a dropped
        // horizontal probe moves a mirror share past
        // 0.017 in simulation, the symmetric law stays
        // under 0.0023).
        const SEEDS: i64 = 256;
        let blue_ring: [[i32; 3]; 8] = [
            [2, 62, 0], [-2, 62, 0],
            [0, 62, 2], [0, 62, -2],
            [2, 62, 2], [2, 62, -2],
            [-2, 62, 2], [-2, 62, -2],
        ];
        // Written growth per (dx, dz), dy summed,
        // blue-ring terrain only.
        let mut joint = [[0usize; 5]; 5];
        let mut growth_total = 0usize;
        let (mut extra_seeds, mut extra_cells) =
            (0usize, 0usize);
        for seed in 0..SEEDS {
            // (bounds, values, next draw) of the
            // blue-ring reference terrain.
            let mut reference: Option<(
                Vec<i32>, Vec<i32>, i64,
            )> = None;
            let mut blue_cells: Vec<[i32; 3]> =
                Vec::new();
            let mut other_cells: Vec<[i32; 3]> =
                Vec::new();
            // (ring classification, ring feeds blue
            // adjacency, ring cells replaceable)
            for (ring, ring_blue, ring_replaceable) in [
                (BlueIceBlock::BlueIce, true, false),
                (BlueIceBlock::Other, false, false),
                (BlueIceBlock::Air, false, true),
            ] {
                let mut rng = CountingRandom::wrap(
                    horizon_core::random::LegacyRandom::new(
                        seed));
                let out = blue_ice_cells(
                    [0, 62, 0], crate::features::SEA_LEVEL,
                    &mut rng,
                    move |x, y, z| {
                        if blue_ring.contains(&[x, y, z]) {
                            ring
                        } else if y == 62
                            && ((x.abs() == 1 && z == 0)
                                || (x == 0
                                    && z.abs() == 1))
                        {
                            BlueIceBlock::PackedIce
                        } else if y <= 62 {
                            BlueIceBlock::Water
                        } else {
                            BlueIceBlock::Air
                        }
                    });
                assert!(out.placed,
                        "{ring:?} seed {seed}: {out:?}");
                assert_eq!(out.cells[0], [0, 62, 0],
                           "{ring:?} seed {seed}: {out:?}");
                assert_eq!(rng.bounds.len(),
                           BLUE_ICE_GROWTH_ATTEMPTS * 6,
                           "{ring:?} seed {seed}");
                assert_eq!(rng.values.len(),
                           rng.bounds.len(),
                           "{ring:?} seed {seed}");
                // Exact prediction from the draws.
                let mut predicted: Vec<[i32; 3]> =
                    vec![[0, 62, 0]];
                for (bounds, values) in rng
                    .bounds
                    .chunks_exact(6)
                    .zip(rng.values.chunks_exact(6))
                {
                    assert_eq!((bounds[0], bounds[1]),
                               (5, 6),
                               "{ring:?} seed {seed}: \
                                {bounds:?}");
                    assert!(bounds[2..].iter()
                        .all(|b| *b == bounds[2]),
                        "{ring:?} seed {seed}: \
                         {bounds:?}");
                    let candidate = [
                        values[2] - values[3],
                        62 + values[0] - values[1],
                        values[4] - values[5],
                    ];
                    let replaceable = ring_replaceable
                        || !blue_ring.contains(&candidate);
                    let touches = [
                        [1, 0, 0], [-1, 0, 0],
                        [0, 1, 0], [0, -1, 0],
                        [0, 0, 1], [0, 0, -1],
                    ]
                    .iter()
                    .any(|step| {
                        let at = [
                            candidate[0] + step[0],
                            candidate[1] + step[1],
                            candidate[2] + step[2],
                        ];
                        predicted.contains(&at)
                            || (ring_blue
                                && blue_ring
                                    .contains(&at))
                    });
                    if replaceable
                        && !predicted.contains(&candidate)
                        && touches
                    {
                        predicted.push(candidate);
                    }
                }
                assert_eq!(out.cells, predicted,
                    "{ring:?} seed {seed}: written \
                     cells coupled vs symmetric \
                     already-blue terrain");
                let next = rng.next_long();
                match &reference {
                    None => {
                        reference = Some((
                            rng.bounds.clone(),
                            rng.values.clone(), next));
                    }
                    Some((bounds, values, ref_next)) => {
                        assert_eq!(&rng.bounds, bounds,
                            "{ring:?} seed {seed}: \
                             attempt bounds drifted");
                        assert_eq!(&rng.values, values,
                            "{ring:?} seed {seed}: \
                             attempt values drifted");
                        assert_eq!(next, *ref_next,
                            "{ring:?} seed {seed}: \
                             RNG state drifted");
                    }
                }
                if ring_blue {
                    // Ring cells are already blue:
                    // adjacency only, never rewritten.
                    assert!(out.cells.iter().all(|c|
                        !blue_ring.contains(c)),
                        "seed {seed}: {out:?}");
                    for cell in &out.cells[1..] {
                        joint[(cell[0] + 2) as usize]
                             [(cell[2] + 2) as usize]
                            += 1;
                        growth_total += 1;
                    }
                    blue_cells = out.cells.clone();
                } else if ring == BlueIceBlock::Other {
                    other_cells = out.cells.clone();
                }
            }
            // Blue adjacency only ever adds growth:
            // the protected-ring blob is a subset of
            // the blue-ring blob on the same stream.
            assert!(other_cells.iter()
                    .all(|c| blue_cells.contains(c)),
                "seed {seed}: blue {blue_cells:?} \
                 other {other_cells:?}");
            if blue_cells.len() > other_cells.len() {
                extra_seeds += 1;
                extra_cells +=
                    blue_cells.len() - other_cells.len();
            }
        }
        // The ring really feeds adjacency (simulation:
        // every seed gains, ~11 cells per seed), not
        // a vacuous symmetry over the origin alone.
        assert!(extra_seeds > SEEDS as usize * 3 / 4,
                "extra seeds {extra_seeds}/{SEEDS}");
        assert!(extra_cells > SEEDS as usize * 4,
                "extra cells {extra_cells}");
        assert!(growth_total > SEEDS as usize * 32,
                "growth total {growth_total}");
        // Horizontal symmetry of what landed: flip-x,
        // flip-z and axis swap leave every (dx, dz)
        // share unchanged within tolerance.
        let share = |count: usize| {
            count as f64 / growth_total as f64
        };
        for dx in 0..5 {
            for dz in 0..5 {
                for (label, other) in [
                    ("swap", joint[dz][dx]),
                    ("flip-x", joint[4 - dx][dz]),
                    ("flip-z", joint[dx][4 - dz]),
                ] {
                    let gap = share(
                        joint[dx][dz].abs_diff(other));
                    assert!(gap < 0.005,
                        "{label} ({}, {}): gap \
                         {gap:.4}, joint {joint:?}",
                        dx as i32 - 2, dz as i32 - 2);
                }
            }
        }
    }

    #[test]
    fn growth_written_symmetry_holds_per_dy_row() {
        // Written symmetry stratified by dy row. The
        // symmetric already-blue pin above sums dy
        // away, and the per-dy candidate pin measures
        // draws, not what lands: a horizontal
        // adjacency asymmetry confined to some dy
        // rows (a west probe dropped only below the
        // origin, say) could cancel against other
        // rows in the pooled joint while no single
        // row is symmetric. Same horizontally
        // symmetric blue-ring terrain as that pin
        // (ring invariant under dx -> -dx, dz -> -dz
        // and dx <-> dz; packed seeding neighbours
        // on all four sides; water at/below 62, air
        // above), so each dy row's written (dx, dz)
        // distribution must separately be invariant
        // under the same three maps. Bottom rows
        // dy -5/-4 draw radius 1, so their growth is
        // exactly the origin column and symmetry is
        // exact, not statistical. Fixed seeds; in
        // simulation the clean per-row share gap is
        // at most 0.0134 for dy -3..=3 and 0.0362
        // for the thin dy = 4 row (304 cells), while
        // dropping the west adjacency probe moves
        // rows dy -3/-2/2/3/4 to 0.027..=0.083.
        const SEEDS: i64 = 1024;
        let blue_ring: [[i32; 3]; 8] = [
            [2, 62, 0], [-2, 62, 0],
            [0, 62, 2], [0, 62, -2],
            [2, 62, 2], [2, 62, -2],
            [-2, 62, 2], [-2, 62, -2],
        ];
        // Written growth per dy row (-5..=4) and
        // (dx, dz) cell within the row.
        let mut joint = [[[0usize; 5]; 5]; 10];
        let mut row_totals = [0usize; 10];
        for seed in 0..SEEDS {
            let mut rng =
                horizon_core::random::LegacyRandom::new(
                    seed);
            let out = blue_ice_cells(
                [0, 62, 0], crate::features::SEA_LEVEL,
                &mut rng,
                |x, y, z| {
                    if blue_ring.contains(&[x, y, z]) {
                        BlueIceBlock::BlueIce
                    } else if y == 62
                        && ((x.abs() == 1 && z == 0)
                            || (x == 0
                                && z.abs() == 1))
                    {
                        BlueIceBlock::PackedIce
                    } else if y <= 62 {
                        BlueIceBlock::Water
                    } else {
                        BlueIceBlock::Air
                    }
                });
            assert!(out.placed, "seed {seed}: {out:?}");
            assert_eq!(out.cells[0], [0, 62, 0],
                       "seed {seed}: {out:?}");
            assert!(out.cells.len()
                    <= BLUE_ICE_GROWTH_ATTEMPTS + 1,
                "seed {seed}: {out:?}");
            // Ring cells feed adjacency only, never
            // rewritten (already-blue protection).
            assert!(out.cells.iter().all(|c|
                !blue_ring.contains(c)),
                "seed {seed}: {out:?}");
            for cell in &out.cells[1..] {
                let (dx, dy, dz) =
                    (cell[0], cell[1] - 62, cell[2]);
                assert!((-2..=2).contains(&dx)
                    && (-5..=4).contains(&dy)
                    && (-2..=2).contains(&dz),
                    "seed {seed}: {cell:?}");
                joint[(dy + 5) as usize]
                     [(dx + 2) as usize]
                     [(dz + 2) as usize] += 1;
                row_totals[(dy + 5) as usize] += 1;
            }
        }
        // Every row exercised, none vacuous: even
        // the thin top row holds hundreds of cells
        // at this seed count (simulation: dy = 4
        // row 304, dy = 3 row 2464, bottom rows
        // 817/944).
        assert!(row_totals.iter().all(|&t| t > 128),
            "row totals {row_totals:?}");
        assert!(row_totals[9] > 128
            && row_totals[8] > 512
            && row_totals[0] > 256
            && row_totals[1] > 256,
            "row totals {row_totals:?}");
        for dy in -5..=4i32 {
            let row = &joint[(dy + 5) as usize];
            let total = row_totals[(dy + 5) as usize];
            assert_eq!(
                row.iter().flatten().sum::<usize>(),
                total, "dy {dy}");
            if dy <= -4 {
                // Radius 1: origin column only, so
                // the whole row is the centre cell.
                assert_eq!(row[2][2], total,
                    "dy {dy}: row {row:?}");
                continue;
            }
            // Flip-x, flip-z and axis swap leave
            // every cell share of this row unchanged
            // within tolerance (wider only for the
            // thin dy = 4 row, see header).
            let tolerance =
                if dy == 4 { 0.05 } else { 0.02 };
            for dx in 0..5 {
                for dz in 0..5 {
                    for (label, other) in [
                        ("swap", row[dz][dx]),
                        ("flip-x", row[4 - dx][dz]),
                        ("flip-z", row[dx][4 - dz]),
                    ] {
                        let gap = row[dx][dz]
                            .abs_diff(other) as f64
                            / total as f64;
                        assert!(gap < tolerance,
                            "dy {dy} {label} ({}, {}):                              gap {gap:.4},                              row {row:?}",
                            dx as i32 - 2,
                            dz as i32 - 2);
                    }
                }
            }
        }
    }

    #[test]
    fn no_water_no_blob() {
        // Packed neighbour present, but neither the
        // origin nor the cell below it is water.
        let mut rng =
            horizon_core::random::LegacyRandom::new(7);
        let out = blue_ice_cells(
            [0, 62, 0], crate::features::SEA_LEVEL,
            &mut rng,
            |x, y, z| {
                if (x, y, z) == (1, 62, 0) {
                    BlueIceBlock::PackedIce
                } else {
                    BlueIceBlock::Air
                }
            });
        assert!(!out.placed && out.cells.is_empty());
        let mut expect =
            horizon_core::random::LegacyRandom::new(7);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn packed_below_origin_does_not_seed() {
        // Water at the origin passes the water gate, but
        // the only packed ice is directly below, and
        // Horizon skips Direction::Down when seeding.
        let mut rng =
            horizon_core::random::LegacyRandom::new(7);
        let out = blue_ice_cells(
            [0, 62, 0], crate::features::SEA_LEVEL,
            &mut rng,
            |x, y, z| {
                if (x, y, z) == (0, 61, 0) {
                    BlueIceBlock::PackedIce
                } else if y <= 62 {
                    BlueIceBlock::Water
                } else {
                    BlueIceBlock::Air
                }
            });
        assert!(!out.placed && out.cells.is_empty());
        let mut expect =
            horizon_core::random::LegacyRandom::new(7);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn packed_neighbour_gate_exhaustive_directions() {
        // Every subset of the six face neighbours
        // (2^6 = 64): the attempt places iff packed
        // ice sits in at least one CHECKED direction
        // (Up, North, South, West, East). Down alone
        // -- or no packed neighbour at all -- never
        // seeds, and Down alongside a checked
        // neighbour never vetoes it. The singleton
        // subsets pin each direction on its own, so a
        // dropped or swapped normal fails here even
        // though `seeded_ocean` already covers East.
        let directions: [(&str, [i32; 3], bool); 6] = [
            ("Down", [0, 61, 0], false),
            ("Up", [0, 63, 0], true),
            ("North", [0, 62, -1], true),
            ("South", [0, 62, 1], true),
            ("West", [-1, 62, 0], true),
            ("East", [1, 62, 0], true),
        ];
        for mask in 0u32..64 {
            let packed: Vec<[i32; 3]> = directions
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, (_, cell, _))| *cell)
                .collect();
            let names: Vec<&str> = directions
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, (name, _, _))| *name)
                .collect();
            let expect_placed = directions
                .iter()
                .enumerate()
                .any(|(i, (_, _, checked))| {
                    *checked && mask & (1 << i) != 0
                });
            let mut rng =
                horizon_core::random::LegacyRandom::new(7);
            let out = blue_ice_cells(
                [0, 62, 0], crate::features::SEA_LEVEL,
                &mut rng,
                |x, y, z| {
                    if packed.contains(&[x, y, z]) {
                        BlueIceBlock::PackedIce
                    } else if y <= 62 {
                        BlueIceBlock::Water
                    } else {
                        BlueIceBlock::Air
                    }
                });
            assert_eq!(out.placed, expect_placed,
                       "packed at {names:?}: {out:?}");
            if expect_placed {
                // Origin is Horizon's first write.
                assert_eq!(out.cells.first(),
                           Some(&[0, 62, 0]),
                           "packed at {names:?}: {out:?}");
            } else {
                assert!(out.cells.is_empty(),
                        "packed at {names:?}: {out:?}");
                // A gate rejection draws no RNG.
                let mut expect =
                    horizon_core::random::LegacyRandom::new(7);
                assert_eq!(rng.next_long(),
                           expect.next_long(),
                           "packed at {names:?} drew RNG");
            }
        }
    }

    #[test]
    fn packed_gate_ignores_non_neighbours_and_other_blocks() {
        // Only the five checked face neighbours count:
        // packed ice filling the whole 5x5x5 box around
        // the origin EXCEPT the origin and its six face
        // neighbours (diagonals, corners and distance-2
        // cells all packed) still does not seed.
        let face: [[i32; 3]; 6] = [
            [0, 61, 0], [0, 63, 0], [0, 62, -1],
            [0, 62, 1], [-1, 62, 0], [1, 62, 0],
        ];
        let mut rng =
            horizon_core::random::LegacyRandom::new(7);
        let out = blue_ice_cells(
            [0, 62, 0], crate::features::SEA_LEVEL,
            &mut rng,
            |x, y, z| {
                if (x, y, z) == (0, 62, 0) {
                    BlueIceBlock::Water
                } else if face.contains(&[x, y, z]) {
                    BlueIceBlock::Other
                } else if x.abs() <= 2
                    && (60..=64).contains(&y)
                    && z.abs() <= 2
                {
                    BlueIceBlock::PackedIce
                } else if y <= 62 {
                    BlueIceBlock::Water
                } else {
                    BlueIceBlock::Air
                }
            });
        assert!(!out.placed && out.cells.is_empty(),
                "{out:?}");
        let mut expect =
            horizon_core::random::LegacyRandom::new(7);
        assert_eq!(rng.next_long(), expect.next_long());
        // And only packed ice counts: every other
        // classification in ALL five checked directions
        // at once, with packed ice below (skipped),
        // still does not seed.
        let checked: [[i32; 3]; 5] = [
            [0, 63, 0], [0, 62, -1], [0, 62, 1],
            [-1, 62, 0], [1, 62, 0],
        ];
        for block in [
            BlueIceBlock::Air,
            BlueIceBlock::Water,
            BlueIceBlock::Ice,
            BlueIceBlock::BlueIce,
            BlueIceBlock::Other,
        ] {
            let mut rng =
                horizon_core::random::LegacyRandom::new(7);
            let out = blue_ice_cells(
                [0, 62, 0], crate::features::SEA_LEVEL,
                &mut rng,
                |x, y, z| {
                    if (x, y, z) == (0, 62, 0) {
                        BlueIceBlock::Water
                    } else if (x, y, z) == (0, 61, 0) {
                        BlueIceBlock::PackedIce
                    } else if checked.contains(&[x, y, z]) {
                        block
                    } else {
                        BlueIceBlock::Other
                    }
                });
            assert!(!out.placed && out.cells.is_empty(),
                    "{block:?} seeded: {out:?}");
            let mut expect =
                horizon_core::random::LegacyRandom::new(7);
            assert_eq!(rng.next_long(),
                       expect.next_long(),
                       "{block:?} rejection drew RNG");
        }
    }

    #[test]
    fn packed_neighbour_unknown_registry_defaults_never_seed() {
        // Pin (packed-neighbour section): an unknown
        // registry hash reaches this lane as the
        // substituted default name, and every other
        // unresolvable spelling -- namespaced/stateful
        // default, unknown name, doubled-namespace or
        // malformed-state packed-ice near-miss, empty
        // -- classifies `Other`, so none of them seeds
        // from any checked neighbour (singly or all
        // together, down included), through either
        // gate (`blue_ice_origin_seeded` scan gate or
        // Horizon's own gate in `blue_ice_cells`), and
        // the rejection draws no RNG. Only a real
        // packed-ice neighbour seeds, from each
        // checked direction singly (control); packed
        // down alone never seeds.
        let checked: [[i32; 3]; 5] = [
            [0, 63, 0], [0, 62, -1], [0, 62, 1],
            [-1, 62, 0], [1, 62, 0],
        ];
        for name in [
            BLUE_ICE_UNKNOWN_REGISTRY_NAME_DEFAULT,
            "minecraft:stone",
            "minecraft:stone[foo=bar]",
            "minecraft:not_a_real_block",
            "minecraft:minecraft:packed_ice",
            "minecraft:packed_ice[foo=]",
            "",
        ] {
            let class =
                BlueIceBlock::from_bedrock_name(name);
            assert_eq!(class,
                       BLUE_ICE_UNKNOWN_REGISTRY_NAME_CLASS,
                       "{name:?}");
            // `None`: every checked neighbour (and
            // down) is the unknown default at once.
            for solo in checked.iter().copied()
                .map(Some).chain([None])
            {
                let site = move |x: i32, y: i32, z: i32| {
                    let cell = [x, y, z];
                    if cell == [0, 62, 0] {
                        BlueIceBlock::Water
                    } else if solo == Some(cell)
                        || (solo.is_none()
                            && (checked.contains(&cell)
                                || cell == [0, 61, 0]))
                    {
                        class
                    } else if checked.contains(&cell) {
                        BlueIceBlock::Other
                    } else if y < 62 {
                        BlueIceBlock::Water
                    } else {
                        BlueIceBlock::Air
                    }
                };
                assert!(!blue_ice_origin_seeded(
                            [0, 62, 0], site),
                        "{name:?} at {solo:?} seeded scan");
                let mut rng = horizon_core::random::
                    LegacyRandom::new(7);
                let out = blue_ice_cells(
                    [0, 62, 0], crate::features::SEA_LEVEL,
                    &mut rng, site);
                assert!(!out.placed && out.cells.is_empty(),
                        "{name:?} at {solo:?}: {out:?}");
                let mut expect = horizon_core::random::
                    LegacyRandom::new(7);
                assert_eq!(rng.next_long(),
                           expect.next_long(),
                           "{name:?} at {solo:?} drew RNG");
            }
        }
        // Control: a real packed neighbour seeds
        // both gates from EACH checked direction
        // singly (same site shape, remaining checked
        // neighbours `Other`), so every unknown
        // rejection above is the unknown class at
        // work in that direction, not a dead
        // direction. Packed down alone never seeds.
        for solo in checked.iter().copied()
            .chain([[0, 61, 0]])
        {
            let site = move |x: i32, y: i32, z: i32| {
                let cell = [x, y, z];
                if cell == [0, 62, 0] {
                    BlueIceBlock::Water
                } else if cell == solo {
                    BlueIceBlock::PackedIce
                } else if checked.contains(&cell) {
                    BlueIceBlock::Other
                } else if y < 62 {
                    BlueIceBlock::Water
                } else {
                    BlueIceBlock::Air
                }
            };
            let expect = solo != [0, 61, 0];
            assert_eq!(
                blue_ice_origin_seeded([0, 62, 0], site),
                expect, "packed at {solo:?} scan gate");
            let mut rng = horizon_core::random::
                LegacyRandom::new(7);
            let out = blue_ice_cells(
                [0, 62, 0], crate::features::SEA_LEVEL,
                &mut rng, site);
            assert_eq!(out.placed, expect,
                       "packed at {solo:?}: {out:?}");
            if expect {
                assert_eq!(out.cells.first(),
                           Some(&[0, 62, 0]),
                           "packed at {solo:?}: {out:?}");
            } else {
                assert!(out.cells.is_empty(),
                        "packed at {solo:?}: {out:?}");
                let mut expect_rng = horizon_core::
                    random::LegacyRandom::new(7);
                assert_eq!(rng.next_long(),
                           expect_rng.next_long(),
                           "packed at {solo:?} drew RNG");
            }
        }
    }

    #[test]
    fn water_below_overwrites_non_water_origin() {
        // Vendored gate is water at origin OR below; the
        // origin write is then unconditional, so a stone
        // origin over water becomes blue ice. Horizon
        // fidelity, pinned deliberately.
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let out = blue_ice_cells(
            [0, 62, 0], crate::features::SEA_LEVEL,
            &mut rng,
            |x, y, z| match (x, y, z) {
                (0, 62, 0) => BlueIceBlock::Other,
                (1, 62, 0) => BlueIceBlock::PackedIce,
                _ if y <= 61 => BlueIceBlock::Water,
                _ => BlueIceBlock::Other,
            });
        assert!(out.placed, "{out:?}");
        assert_eq!(out.cells[0], [0, 62, 0]);
    }

    #[test]
    fn growth_uses_existing_blue_ice_adjacency() {
        // Each row: (label, packed seeding neighbour,
        // pre-existing blue ice, air target). The
        // target is two cells from the origin, so it
        // never touches the origin write, and the
        // seeding neighbour is never face-adjacent to
        // the target, so a converted seed cannot
        // chain into it either: the target can be
        // written only if growth adjacency reads
        // terrain blue ice in that row's direction —
        // all six face directions, Down and Up
        // included (unlike the seeding gate, which
        // skips Down). Stone elsewhere keeps every
        // other candidate out. A dropped or swapped
        // adjacency normal fails its row even though
        // a blob still grows around the origin.
        let rows: [(&str, [i32; 3], [i32; 3], [i32; 3]); 6] = [
            ("blue east of target",
             [1, 62, 0], [-1, 62, 0], [-2, 62, 0]),
            ("blue west of target",
             [0, 62, -1], [1, 62, 0], [2, 62, 0]),
            ("blue north of target",
             [1, 62, 0], [0, 62, 1], [0, 62, 2]),
            ("blue south of target",
             [1, 62, 0], [0, 62, -1], [0, 62, -2]),
            ("blue above target",
             [1, 62, 0], [0, 61, 0], [0, 60, 0]),
            ("blue below target",
             [1, 62, 0], [0, 63, 0], [0, 64, 0]),
        ];
        for (label, seed_packed, blue, target) in rows {
            let mut wrote = false;
            for seed in 0..50 {
                let mut rng = horizon_core::random::
                    LegacyRandom::new(seed);
                let out = blue_ice_cells(
                    [0, 62, 0], crate::features::SEA_LEVEL,
                    &mut rng,
                    move |x, y, z| match [x, y, z] {
                        p if p == seed_packed =>
                            BlueIceBlock::PackedIce,
                        p if p == blue =>
                            BlueIceBlock::BlueIce,
                        p if p == target =>
                            BlueIceBlock::Air,
                        [0, 62, 0] => BlueIceBlock::Water,
                        _ => BlueIceBlock::Other,
                    });
                assert!(out.placed, "{label}: {out:?}");
                // The packed seeding neighbour itself
                // may also convert: vendored Horizon's
                // replaceable set includes packed_ice
                // (`crates/horizon-world/src/worldgen/
                // blue_ice.rs`, `BlueIceFeature::new`)
                // and it touches the origin's blue
                // ice. The pre-existing blue cell is
                // not replaceable, and no Other cell
                // may ever be written.
                assert!(out.cells.iter().all(|c|
                    *c == [0, 62, 0] || *c == target
                        || *c == seed_packed),
                    "{label}: {out:?}");
                wrote |= out.cells.contains(&target);
            }
            assert!(wrote,
                "{label}: existing blue ice never \
                 seeded growth");
        }
        // Diagonal blue ice is not adjacency: the
        // target's only blue neighbour is diagonal
        // (up-east), every face neighbour is Other,
        // and no replaceable cell can chain into it,
        // so it must never be written.
        for seed in 0..50 {
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let out = blue_ice_cells(
                [0, 62, 0], crate::features::SEA_LEVEL,
                &mut rng,
                |x, y, z| match (x, y, z) {
                    (0, 62, 0) => BlueIceBlock::Water,
                    (1, 62, 0) => BlueIceBlock::PackedIce,
                    (-1, 63, 0) => BlueIceBlock::BlueIce,
                    (-2, 62, 0) => BlueIceBlock::Air,
                    _ => BlueIceBlock::Other,
                });
            assert!(out.placed, "{out:?}");
            assert!(!out.cells.contains(&[-2, 62, 0]),
                    "diagonal blue seeded growth: {out:?}");
            assert!(out.cells.iter().all(|c|
                *c == [0, 62, 0] || *c == [1, 62, 0]),
                "{out:?}");
        }
    }

    #[test]
    fn final_cells_dedups_and_sorts() {
        let out = BlueIceOutcome {
            placed: true,
            cells: vec![[1, 62, 0], [0, 62, 0], [1, 62, 0]],
        };
        assert_eq!(out.final_cells(),
                   vec![[0, 62, 0], [1, 62, 0]]);
        // Lexicographic [x, y, z] order across all
        // three axes, negatives included: sorting by
        // y- or z-first, or deduping only adjacent
        // input duplicates, fails here. The write
        // order itself is untouched.
        let cells = vec![
            [1, 62, 0], [0, 66, -2], [1, 57, 5],
            [-2, 62, 0], [0, 66, -3], [1, 62, 0],
            [0, 57, 9], [-2, 62, 0],
        ];
        let out = BlueIceOutcome {
            placed: true,
            cells: cells.clone(),
        };
        assert_eq!(out.final_cells(), vec![
            [-2, 62, 0], [0, 57, 9], [0, 66, -3],
            [0, 66, -2], [1, 57, 5], [1, 62, 0],
        ]);
        assert_eq!(out.cells, cells);
        // Empty and single-write outcomes pass
        // through unchanged.
        assert!(BlueIceOutcome::default()
            .final_cells().is_empty());
        let out = BlueIceOutcome {
            placed: true,
            cells: vec![[-3, 62, 33]],
        };
        assert_eq!(out.final_cells(), vec![[-3, 62, 33]]);
    }

    #[test]
    fn growth_never_replaces_other_blocks() {
        // Stone everywhere except the water origin and
        // its packed neighbour: no Other cell is ever
        // replaced. The packed neighbour itself DOES
        // convert — vendored Horizon's replaceable set
        // includes packed_ice (`crates/horizon-world/
        // src/worldgen/blue_ice.rs`,
        // `BlueIceFeature::new`) and it touches the
        // origin's blue ice; seed 42 draws it exactly
        // once as the second write.
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let out = blue_ice_cells(
            [0, 62, 0], crate::features::SEA_LEVEL,
            &mut rng,
            |x, y, z| match (x, y, z) {
                (0, 62, 0) => BlueIceBlock::Water,
                (1, 62, 0) => BlueIceBlock::PackedIce,
                _ => BlueIceBlock::Other,
            });
        assert!(out.placed, "{out:?}");
        assert_eq!(out.cells, vec![[0, 62, 0], [1, 62, 0]]);
    }

    #[test]
    fn growth_replaceable_set_is_exactly_air_water_ice_packed() {
        // Horizon's replaceable set is air + water +
        // packed_ice + ice (vendored `BlueIceFeature::
        // new`); blue ice itself and Other are not.
        // `growth_never_replaces_other_blocks` pins
        // Other and packed, but a dropped ice/water/air
        // arm — or blue ice becoming replaceable —
        // would pass it. The west target touches the
        // origin write, so over a seed sweep every
        // replaceable class must convert at least
        // once and the other two never.
        for (block, replaceable) in [
            (BlueIceBlock::Air, true),
            (BlueIceBlock::Water, true),
            (BlueIceBlock::Ice, true),
            (BlueIceBlock::PackedIce, true),
            (BlueIceBlock::BlueIce, false),
            (BlueIceBlock::Other, false),
        ] {
            let mut wrote = false;
            for seed in 0..100 {
                let mut rng = horizon_core::random::
                    LegacyRandom::new(seed);
                let out = blue_ice_cells(
                    [0, 62, 0], crate::features::SEA_LEVEL,
                    &mut rng,
                    move |x, y, z| match (x, y, z) {
                        (0, 62, 0) => BlueIceBlock::Water,
                        (1, 62, 0) =>
                            BlueIceBlock::PackedIce,
                        (-1, 62, 0) => block,
                        _ => BlueIceBlock::Other,
                    });
                assert!(out.placed, "{block:?}: {out:?}");
                assert!(out.cells.iter().all(|c|
                    *c == [0, 62, 0] || *c == [1, 62, 0]
                        || *c == [-1, 62, 0]),
                    "{block:?}: {out:?}");
                wrote |= out.cells.contains(&[-1, 62, 0]);
            }
            assert_eq!(wrote, replaceable,
                "{block:?} replaceable={replaceable}");
        }
    }

    #[test]
    fn bedrock_name_classification() {
        use BlueIceBlock::*;
        assert_eq!(
            BlueIceBlock::from_bedrock_name("minecraft:water"),
            Water);
        assert_eq!(
            BlueIceBlock::from_bedrock_name("flowing_water"),
            Water);
        assert_eq!(
            BlueIceBlock::from_bedrock_name("packed_ice"),
            PackedIce);
        assert_eq!(
            BlueIceBlock::from_bedrock_name("minecraft:ice"),
            Ice);
        assert_eq!(
            BlueIceBlock::from_bedrock_name("blue_ice"),
            BlueIce);
        assert_eq!(
            BlueIceBlock::from_bedrock_name("frosted_ice"),
            Other);
        assert_eq!(
            BlueIceBlock::from_bedrock_name("minecraft:stone"),
            Other);
        assert_eq!(
            BlueIceBlock::from_bedrock_name("air"), Air);
        assert_eq!(
            BlueIceBlock::from_bedrock_name("minecraft:cave_air"),
            Air);
        assert_eq!(
            BlueIceBlock::from_bedrock_name("minecraft:packed_ice"),
            PackedIce);
        // Pass8 pins: snow cap / snow layer are the
        // protected `Other` the chunk stamp withholds,
        // and water-adjacent Java blocks that are not
        // the `minecraft:water` block itself (bubble
        // column, kelp, seagrass) are neither the
        // water gate nor replaceable in Horizon's
        // predicate sets — `Other`, never `Water`.
        for name in ["snow", "minecraft:snow_layer",
                     "bubble_column", "kelp", "seagrass",
                     "minecraft:flowing_lava"] {
            assert_eq!(
                BlueIceBlock::from_bedrock_name(name), Other,
                "{name}");
        }
        assert_eq!(
            BlueIceBlock::from_bedrock_name(
                "minecraft:flowing_water"),
            Water);
        // Pass10: stateful spellings classify by base
        // block; a waterlogged slab is still Other.
        assert_eq!(
            BlueIceBlock::from_bedrock_name(
                "minecraft:water[liquid_depth=0]"),
            Water);
        assert_eq!(
            BlueIceBlock::from_bedrock_name(
                "packed_ice[foo=bar]"),
            PackedIce);
        assert_eq!(
            BlueIceBlock::from_bedrock_name(
                "minecraft:snow_layer[height=0]"),
            Other);
        assert_eq!(
            BlueIceBlock::from_bedrock_name(
                "oak_slab[waterlogged=true]"),
            Other);
        // Exact-match only: only ONE leading
        // `minecraft:` is stripped and the base must
        // then match exactly. A foreign namespace, a
        // doubled prefix, case/whitespace drift, or a
        // suffixed near-miss is unknown (`Other`),
        // never the seeding/water/replaceable class
        // its tail spells — loosening the strip to
        // any namespace (or repeating it) would pass
        // every pin above while letting a name no
        // caller produces seed or convert a blob.
        // Bare `void_air` is the one air spelling
        // not pinned above.
        assert_eq!(
            BlueIceBlock::from_bedrock_name("void_air"),
            Air);
        for name in ["foo:water", "foo:packed_ice",
                     "minecraft:minecraft:water",
                     "minecraft:minecraft:blue_ice",
                     "Water", "PACKED_ICE", " water",
                     "water ", "waters", "packed_ices",
                     "blue_ice_block", ":water",
                     "minecraft:", ""] {
            assert_eq!(
                BlueIceBlock::from_bedrock_name(name),
                Other, "{name:?}");
        }
    }

    /// Synthetic iceberg outcome from (pos, name) writes,
    /// in write order, as `iceberg_cells` returns them.
    fn iceberg_outcome(
        writes: &[([i32; 3], &'static str)],
    ) -> crate::live48::iceberg::IcebergOutcome {
        crate::live48::iceberg::IcebergOutcome {
            placed: true,
            cells: writes
                .iter()
                .map(|(pos, name)| {
                    crate::live48::iceberg::IcebergCell {
                        pos: (pos[0], pos[1], pos[2]),
                        name,
                    }
                })
                .collect(),
        }
    }

    /// Open water with no packed ice anywhere: alone it
    /// can never seed a blob.
    fn open_water(
        _x: i32,
        y: i32,
        _z: i32,
    ) -> BlueIceBlock {
        if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }

    #[test]
    fn iceberg_packed_body_seeds_blue_ice() {
        // Coupling: the packed neighbour exists only in
        // the claimed iceberg overlay, not in terrain.
        let mut guard = BlueIceStampGuard::new();
        let claimed = guard.claim_iceberg(&iceberg_outcome(
            &[([1, 62, 0], "minecraft:packed_ice")],
        ));
        assert_eq!(claimed, 1);
        assert_eq!(
            guard.block_at(1, 62, 0),
            Some(BlueIceBlock::PackedIce));
        assert_eq!(guard.block_at(9, 62, 9), None);
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard, open_water);
        let report_next = rng.next_long();
        assert!(report.placed, "{report:?}");
        assert_eq!(
            report.cells.iter()
                .filter(|&&p| p == [0, 62, 0]).count(),
            1, "{report:?}");
        assert!(guard.is_stamped_blue([0, 62, 0]));
        // Nothing was pre-blue, claimed-Other or out
        // of bounds, so every suppression bucket is
        // empty and the stamp bucket is exactly
        // Horizon's raw final cells on the same seed
        // with the overlay replicated by hand — the
        // guard neither drops nor invents a cell,
        // consumes no extra RNG, and claims every
        // cell it emits (and no others).
        assert!(report.already_blue.is_empty(),
                "{report:?}");
        assert!(report.protected.is_empty(), "{report:?}");
        assert!(report.clipped.is_empty(), "{report:?}");
        assert!(report.deferred.is_empty(), "{report:?}");
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let raw = blue_ice_cells(
            [0, 62, 0], crate::features::SEA_LEVEL,
            &mut rng, |x, y, z| {
                if (x, y, z) == (1, 62, 0) {
                    BlueIceBlock::PackedIce
                } else {
                    open_water(x, y, z)
                }
            });
        assert!(raw.placed, "{raw:?}");
        assert_eq!(report.cells, raw.final_cells());
        assert_eq!(rng.next_long(), report_next);
        assert!(report.cells.iter()
            .all(|&p| guard.is_stamped_blue(p)));
        assert_eq!(guard.stamped_blue_len(),
                   report.cells.len());
        // Without the claim the same attempt is
        // rejected by Horizon's seeding gate and
        // draws no RNG.
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let out = blue_ice_cells(
            [0, 62, 0], crate::features::SEA_LEVEL,
            &mut rng, open_water);
        assert!(!out.placed && out.cells.is_empty());
        let mut expect =
            horizon_core::random::LegacyRandom::new(42);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn repeat_attempt_stamps_nothing_twice() {
        // Double-stamp guard: same origin, same seed,
        // same guard — the second pass emits no cell the
        // first one stamped (in fact none at all).
        let mut guard = BlueIceStampGuard::new();
        guard.claim_iceberg(&iceberg_outcome(
            &[([1, 62, 0], "minecraft:packed_ice")],
        ));
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let first = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard, open_water).cells;
        assert!(!first.is_empty());
        let claimed_after_first = guard.stamped_blue_len();
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let second = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard, open_water).cells;
        assert!(second.is_empty(), "{second:?}");
        assert_eq!(
            guard.stamped_blue_len(), claimed_after_first);
        // Filtering one raw outcome twice is idempotent
        // too, duplicates in the outcome included.
        let outcome = BlueIceOutcome {
            placed: true,
            cells: vec![[5, 62, 5], [5, 62, 5], [6, 62, 5]],
        };
        assert_eq!(
            guard.filter_new_report(&outcome).cells,
            vec![[5, 62, 5], [6, 62, 5]]);
        assert!(guard
            .filter_new_report(&outcome)
            .cells
            .is_empty());
    }

    #[test]
    fn iceberg_blue_body_is_not_restamped() {
        // iceberg_blue already stamped the origin cell;
        // the blob may grow around it but must not
        // re-emit it.
        let mut guard = BlueIceStampGuard::new();
        guard.claim_iceberg(&iceberg_outcome(&[
            ([0, 62, 0], "minecraft:blue_ice"),
            ([1, 62, 0], "minecraft:packed_ice"),
        ]));
        assert!(guard.is_stamped_blue([0, 62, 0]));
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard, open_water);
        // Non-vacuous: the packed neighbour seeds a
        // placed blob, and Horizon's unconditional
        // origin write lands in `already_blue` exactly
        // once — not silently dropped, not in any
        // other bucket, and never re-emitted as fresh.
        // (Asserting only `!cells.contains(origin)`
        // also passed on a gate-rejected empty report.)
        assert!(report.placed, "{report:?}");
        assert!(!report.cells.contains(&[0, 62, 0]),
                "{report:?}");
        assert_eq!(
            report.already_blue.iter()
                .filter(|&&p| p == [0, 62, 0]).count(),
            1, "{report:?}");
        assert!(!report.protected.contains(&[0, 62, 0]),
                "{report:?}");
        assert!(report.clipped.is_empty(), "{report:?}");
        assert!(guard.is_stamped_blue([0, 62, 0]));
        assert_eq!(guard.block_at(0, 62, 0),
                   Some(BlueIceBlock::BlueIce));
        // Fresh growth around it is claimed, sorted
        // and duplicate-free, and disjoint from the
        // withheld origin.
        assert!(report.cells.iter()
            .all(|&p| guard.is_stamped_blue(p)));
        assert!(report.cells.iter()
            .all(|p| !report.already_blue.contains(p)));
        let mut sorted = report.cells.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(report.cells, sorted);
    }

    #[test]
    fn already_blue_origin_outside_chunk_is_not_clipped_or_deferred() {
        // Already-blue protection at the chunk border:
        // the origin sits in the neighbour chunk and
        // is ALREADY blue, so its unconditional write
        // is withheld as `already_blue` -- it must
        // not also land in `clipped`/`deferred`
        // (deferring it would invite the neighbour
        // replay to stamp a cell that is already
        // blue), and the clip rollback must not
        // release the pre-existing claim. The fresh
        // origin outside the chunk is pinned as
        // clipped+deferred+released elsewhere; the
        // already-blue origin is the opposite
        // partition and was unpinned.
        let origin = [16, 62, 8];
        let mut saw_in_chunk_growth = false;
        for seed in 0..20 {
            let mut guard = BlueIceStampGuard::new();
            assert_eq!(guard.claim_stamped_cells([
                (origin, "minecraft:blue_ice"),
                ([17, 62, 8], "minecraft:packed_ice"),
            ]), 2);
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    origin, 0, 0, &mut rng, &mut guard,
                    open_water);
            assert!(report.placed, "seed {seed}: {report:?}");
            assert_eq!(report.already_blue, vec![origin],
                "seed {seed}: {report:?}");
            assert!(!report.cells.contains(&origin),
                "seed {seed}: {report:?}");
            assert!(!report.clipped.contains(&origin),
                "seed {seed}: {report:?}");
            assert!(!report.deferred.contains(&origin),
                "seed {seed}: {report:?}");
            assert!(!report.protected.contains(&origin),
                "seed {seed}: {report:?}");
            assert!(!report.local_stamp_cells(0, 0)
                .contains(&(16, 62, 8)),
                "seed {seed}: {report:?}");
            // Clip rollback releases only fresh clipped
            // cells; the pre-existing blue claim stands.
            assert!(guard.is_stamped_blue(origin),
                "seed {seed}: already-blue claim released");
            assert_eq!(guard.block_at(16, 62, 8),
                Some(BlueIceBlock::BlueIce), "seed {seed}");
            for pos in &report.cells {
                assert!((0..16).contains(&pos[0])
                    && (0..16).contains(&pos[2]),
                    "seed {seed}: {pos:?} outside chunk");
                assert!(guard.is_stamped_blue(*pos),
                    "seed {seed}: {pos:?} stamped unclaimed");
            }
            saw_in_chunk_growth |= !report.cells.is_empty();
        }
        assert!(saw_in_chunk_growth,
            "border origin never grew into the chunk");
        // Unclaimed twin: the blue origin lives only
        // in the base terrain. Same partition, and
        // the withheld cell stays unclaimed -- a
        // repeat attempt withholds it again instead
        // of the guard inventing a claim for a cell
        // it never stamped.
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                |x, y, z| match (x, y, z) {
                    (16, 62, 8) => BlueIceBlock::BlueIce,
                    (17, 62, 8) => BlueIceBlock::PackedIce,
                    _ if y <= 62 => BlueIceBlock::Water,
                    _ => BlueIceBlock::Air,
                });
        assert!(report.placed, "{report:?}");
        assert_eq!(report.already_blue, vec![origin],
            "{report:?}");
        assert!(!report.cells.contains(&origin),
            "{report:?}");
        assert!(!report.clipped.contains(&origin),
            "{report:?}");
        assert!(!report.deferred.contains(&origin),
            "{report:?}");
        assert!(!guard.is_stamped_blue(origin));
        assert_eq!(guard.block_at(16, 62, 8), None);
    }

    #[test]
    fn claimed_blue_and_snow_override_base_terrain_at_origin() {
        // Claim-vs-base precedence for the already-
        // blue partition: the guard ledger is what
        // is really stamped, so a claimed blue origin
        // over a base snow cap is withheld as
        // already-blue (never protected, never
        // fresh), while a claimed snow origin over
        // base blue ice is protected -- the stale
        // base blue must not reclassify a cap the
        // ledger says is there, and growth must not
        // overwrite it.
        // Only claimed packed over base snow was
        // pinned before.
        let base_snow = |x: i32, y: i32, z: i32| {
            match (x, y, z) {
                (0, 62, 0) => BlueIceBlock::Other,
                (1, 62, 0) => BlueIceBlock::PackedIce,
                _ if y <= 61 => BlueIceBlock::Water,
                _ => BlueIceBlock::Air,
            }
        };
        let mut guard = BlueIceStampGuard::new();
        guard.claim_stamped_cells([
            ([0, 62, 0], "minecraft:blue_ice"),
            ([1, 62, 0], "minecraft:packed_ice"),
        ]);
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard, base_snow);
        assert!(report.placed, "{report:?}");
        assert_eq!(report.already_blue, vec![[0, 62, 0]],
            "{report:?}");
        assert!(report.protected.is_empty(), "{report:?}");
        assert!(!report.cells.contains(&[0, 62, 0]),
            "{report:?}");
        assert!(guard.is_stamped_blue([0, 62, 0]));

        let base_blue = |x: i32, y: i32, z: i32| {
            match (x, y, z) {
                (0, 62, 0) => BlueIceBlock::BlueIce,
                (1, 62, 0) => BlueIceBlock::PackedIce,
                _ if y <= 61 => BlueIceBlock::Water,
                _ => BlueIceBlock::Air,
            }
        };
        let mut guard = BlueIceStampGuard::new();
        guard.claim_stamped_cells([
            ([0, 62, 0], "minecraft:snow"),
            ([1, 62, 0], "minecraft:packed_ice"),
        ]);
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard, base_blue);
        assert!(report.placed, "{report:?}");
        assert!(!report.cells.contains(&[0, 62, 0]),
            "{report:?}");
        assert!(report.already_blue.is_empty(),
            "{report:?}");
        assert_eq!(report.protected, vec![[0, 62, 0]],
            "{report:?}");
        assert!(!guard.is_stamped_blue([0, 62, 0]));
        assert_eq!(guard.block_at(0, 62, 0),
            Some(BlueIceBlock::Other));
    }

    #[test]
    fn iceberg_snow_cap_at_origin_is_protected() {
        // Origin sits on the claimed iceberg snow cap
        // with water below: Horizon writes the origin
        // unconditionally over `Other` when placed,
        // but the guard withholds that write as
        // `protected` -- growth cannot overwrite the
        // origin snow cap. The non-origin snow layer
        // stays unstamped too.
        let mut guard = BlueIceStampGuard::new();
        guard.claim_iceberg(&iceberg_outcome(&[
            ([0, 62, 0], "minecraft:snow"),
            ([1, 62, 0], "minecraft:packed_ice"),
            ([2, 62, 0], "minecraft:snow_layer"),
        ]));
        assert_eq!(
            guard.block_at(0, 62, 0),
            Some(BlueIceBlock::Other));
        assert_eq!(
            guard.block_at(2, 62, 0),
            Some(BlueIceBlock::Other));
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard, open_water);
        assert!(report.placed, "{report:?}");
        assert!(!report.cells.contains(&[0, 62, 0]),
                "{report:?}");
        assert_eq!(report.protected, vec![[0, 62, 0]],
                "{report:?}");
        assert!(!report.cells.contains(&[2, 62, 0]),
                "{report:?}");
        assert!(!guard.is_stamped_blue([0, 62, 0]));
        assert!(!guard.is_stamped_blue([2, 62, 0]));
        // Partition strength: the origin is withheld
        // exactly once, as `protected` only; with no
        // pre-existing blue, `already_blue`/`clipped`
        // stay empty, and the non-origin snow layer
        // Horizon never writes (`Other` is not
        // replaceable) is in NO bucket and survives
        // in the ledger, not silently stamped/claimed.
        assert_eq!(
            report.protected.iter()
                .filter(|&&p| p == [0, 62, 0]).count(),
            1, "{report:?}");
        assert!(report.already_blue.is_empty(),
                "{report:?}");
        assert!(report.clipped.is_empty(), "{report:?}");
        assert!(!report.cells.contains(&[2, 62, 0]));
        assert_eq!(guard.block_at(0, 62, 0),
                   Some(BlueIceBlock::Other));
        assert_eq!(guard.block_at(2, 62, 0),
                   Some(BlueIceBlock::Other));
        // Every stamped cell is claimed, buckets are
        // sorted/deduped, and stamp + protected
        // reassemble to exactly Horizon's raw final
        // cells on the same seed with guard-first
        // terrain replicated — nothing dropped or
        // invented, only the origin write withheld.
        assert!(report.cells.iter()
            .all(|&p| guard.is_stamped_blue(p)));
        let mut sorted = report.cells.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(report.cells, sorted);
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let raw = blue_ice_cells(
            [0, 62, 0], crate::features::SEA_LEVEL,
            &mut rng, |x, y, z| match (x, y, z) {
                (0, 62, 0) | (2, 62, 0) =>
                    BlueIceBlock::Other,
                (1, 62, 0) => BlueIceBlock::PackedIce,
                _ => open_water(x, y, z),
            });
        assert!(raw.placed, "{raw:?}");
        assert_eq!(raw.cells[0], [0, 62, 0]);
        let mut all = report.cells.clone();
        all.extend(&report.protected);
        all.sort_unstable();
        assert_eq!(all, raw.final_cells());
        assert_eq!(written_len(&report),
                   raw.final_cells().len());
    }

    #[test]
    fn origin_and_non_origin_snow_protected() {
        // Supervisor pin, production claim path
        // (`claim_stamped_cells` by name): snow at the
        // origin AND snow at a non-origin neighbour in
        // the same guarded attempt. The guard prevents
        // Horizon's unconditional origin write eating
        // the origin snow cap — no `pos == origin`
        // exemption, so the origin partitions into
        // `protected`, never stamped or claimed blue.
        // The non-origin snow is protected the same
        // way: never stamped, never claimed, still
        // `Other` afterwards, and a hypothetical write
        // onto it partitions into `protected`.
        let mut guard = BlueIceStampGuard::new();
        guard.claim_stamped_cells([
            ([0, 62, 0], "minecraft:snow"),
            ([1, 62, 0], "minecraft:packed_ice"),
            ([2, 62, 0], "minecraft:snow"),
        ]);
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard, open_water);
        assert!(report.placed, "{report:?}");
        // Origin snow protected, exactly once, in no
        // stamp/already-blue bucket, never claimed.
        assert!(!report.cells.contains(&[0, 62, 0]),
                "{report:?}");
        assert_eq!(
            report.protected.iter()
                .filter(|&&p| p == [0, 62, 0]).count(),
            1, "{report:?}");
        assert!(!report.already_blue.contains(&[0, 62, 0]),
                "{report:?}");
        assert!(!guard.is_stamped_blue([0, 62, 0]));
        assert_eq!(guard.block_at(0, 62, 0),
                   Some(BlueIceBlock::Other));
        // Non-origin snow protected: not stamped, not
        // claimed, classification untouched.
        assert!(!report.cells.contains(&[2, 62, 0]),
                "{report:?}");
        assert!(!guard.is_stamped_blue([2, 62, 0]));
        assert_eq!(guard.block_at(2, 62, 0),
                   Some(BlueIceBlock::Other));
        // Partition level: a write onto that non-origin
        // snow is withheld as `protected`.
        let outcome = BlueIceOutcome {
            placed: true,
            cells: vec![[2, 62, 0]],
        };
        let preview = guard.preview_new(&outcome);
        assert!(preview.cells.is_empty(), "{preview:?}");
        assert_eq!(preview.protected, vec![[2, 62, 0]]);
    }

    #[test]
    fn claimed_other_snow_cap_withheld_at_every_position_and_origin(
    ) {
        // Pin (claimed-Other slice): a claimed snow
        // cap (`Other`) is withheld as `protected`
        // at EVERY position, not only at the origin
        // or one hand-picked neighbour, and for
        // every origin position. Part A sweeps the
        // partition itself: every offset in a
        // 9x5x9 box around the origin is claimed
        // snow / snow-layer and written (twice, in
        // both orders); preview, filter and a
        // repeat preview must each withhold every
        // cell exactly once as `protected`, stamp
        // and claim none of them blue, and leave
        // every ledger entry `Other` -- a
        // position-dependent exemption (origin-only
        // protection, a ring/border leak, a
        // y-dependent leak) fails here. Part B
        // sweeps the production-shaped stamp
        // report over origin positions crossing
        // chunk borders in both signs: the claimed
        // cap at each origin is the sole
        // `protected` cell, never stamped, never
        // already-blue, never claimed blue.
        let origin = [0, 62, 0];
        let mut positions = Vec::new();
        for dx in -4..=4 {
            for dy in -2..=2 {
                for dz in -4..=4 {
                    positions.push([
                        origin[0] + dx,
                        origin[1] + dy,
                        origin[2] + dz,
                    ]);
                }
            }
        }
        let mut guard = BlueIceStampGuard::new();
        assert_eq!(
            guard.claim_stamped_cells(
                positions.iter().enumerate().map(
                    |(i, &pos)| {
                        (
                            pos,
                            if i % 2 == 0 {
                                "minecraft:snow"
                            } else {
                                "minecraft:snow_layer"
                            },
                        )
                    },
                ),
            ),
            positions.len(),
        );
        let mut cells = positions.clone();
        cells.reverse();
        cells.extend(positions.iter().copied());
        let outcome = BlueIceOutcome {
            placed: true,
            cells,
        };
        let mut sorted = positions.clone();
        sorted.sort_unstable();
        for report in [
            guard.preview_new(&outcome),
            guard.filter_new_report(&outcome),
            guard.preview_new(&outcome),
        ] {
            assert!(report.placed, "{report:?}");
            assert!(report.cells.is_empty(),
                    "{report:?}");
            assert!(report.already_blue.is_empty(),
                    "{report:?}");
            assert_eq!(&report.protected, &sorted,
                       "{report:?}");
            assert_eq!(report.counts().protected,
                       sorted.len(), "{report:?}");
        }
        assert_eq!(guard.claimed_len(),
                   positions.len());
        assert_eq!(guard.stamped_blue_len(), 0);
        for pos in &positions {
            assert_eq!(
                guard.block_at(pos[0], pos[1], pos[2]),
                Some(BlueIceBlock::Other), "{pos:?}");
            assert!(!guard.is_stamped_blue(*pos),
                    "{pos:?}");
        }
        // Part B: every origin position.
        for ox in [-33, -17, -16, -1, 0, 1, 15, 16,
                   17, 32] {
            for oz in [-17, -1, 0, 15, 16] {
                let origin = [ox, 62, oz];
                let mut guard =
                    BlueIceStampGuard::new();
                guard.claim_stamped_cells([
                    (origin, "minecraft:snow"),
                    ([ox + 1, 62, oz],
                     "minecraft:packed_ice"),
                ]);
                let mut rng = horizon_core::random::
                    LegacyRandom::new(42);
                let report =
                    blue_ice_stamp_report_overworld(
                        origin, &mut rng, &mut guard,
                        open_water);
                assert!(report.placed,
                        "origin {origin:?}: {report:?}");
                assert_eq!(report.protected,
                           vec![origin],
                           "origin {origin:?}: \
                            {report:?}");
                assert!(!report.cells.contains(&origin),
                        "origin {origin:?}: {report:?}");
                assert!(!report.already_blue
                            .contains(&origin),
                        "origin {origin:?}: {report:?}");
                assert!(!guard.is_stamped_blue(origin),
                        "origin {origin:?}");
                assert_eq!(
                    guard.block_at(ox, 62, oz),
                    Some(BlueIceBlock::Other),
                    "origin {origin:?}");
            }
        }
    }

    #[test]
    fn origin_snow_cap_protected_already_blue_preserved() {
        // Regression: an origin snow cap cannot be
        // overwritten by growth through the guard --
        // claimed or unclaimed, in-chunk or cross-
        // border -- while already-blue protection is
        // preserved exactly (withheld as
        // `already_blue`, never reclassified as
        // `protected` or re-emitted fresh). Growth
        // around a protected cap still stamps.
        // Claimed cap: protected once, growth stamps,
        // repeat attempt protects it again instead of
        // misreporting it already-blue.
        let mut guard = BlueIceStampGuard::new();
        guard.claim_stamped_cells([
            ([0, 62, 0], "minecraft:snow"),
            ([1, 62, 0], "minecraft:packed_ice"),
        ]);
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard, open_water);
        assert!(report.placed, "{report:?}");
        assert_eq!(report.protected, vec![[0, 62, 0]],
            "{report:?}");
        assert_eq!(report.counts().protected, 1);
        assert!(report.already_blue.is_empty(),
            "{report:?}");
        assert!(!report.cells.is_empty(), "{report:?}");
        assert!(!report.cells.contains(&[0, 62, 0]),
            "{report:?}");
        assert!(!guard.is_stamped_blue([0, 62, 0]));
        assert_eq!(guard.block_at(0, 62, 0),
            Some(BlueIceBlock::Other));
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let repeat = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard, open_water);
        assert_eq!(repeat.protected, vec![[0, 62, 0]],
            "{repeat:?}");
        assert!(!repeat.already_blue.contains(&[0, 62, 0]),
            "{repeat:?}");
        assert!(!repeat.cells.contains(&[0, 62, 0]),
            "{repeat:?}");
        // Unclaimed cap in base terrain only: same
        // protection, and no guard claim invented.
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard,
            |x, y, z| match (x, y, z) {
                (0, 62, 0) => BlueIceBlock::Other,
                (1, 62, 0) => BlueIceBlock::PackedIce,
                _ if y <= 61 => BlueIceBlock::Water,
                _ => BlueIceBlock::Air,
            });
        assert_eq!(report.protected, vec![[0, 62, 0]],
            "{report:?}");
        assert!(!report.cells.contains(&[0, 62, 0]),
            "{report:?}");
        assert!(!guard.is_stamped_blue([0, 62, 0]));
        assert_eq!(guard.block_at(0, 62, 0), None);
        // Cross-border claimed cap: protected only,
        // never clipped/deferred (deferral would
        // invite the neighbour replay to stamp it).
        let origin = [16, 62, 8];
        let mut guard = BlueIceStampGuard::new();
        guard.claim_stamped_cells([
            (origin, "minecraft:snow"),
            ([17, 62, 8], "minecraft:packed_ice"),
        ]);
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report =
            blue_ice_stamp_report_in_chunk_overworld(
                origin, 0, 0, &mut rng, &mut guard,
                open_water);
        assert!(report.placed, "{report:?}");
        assert_eq!(report.protected, vec![origin],
            "{report:?}");
        assert!(!report.cells.contains(&origin),
            "{report:?}");
        assert!(!report.clipped.contains(&origin),
            "{report:?}");
        assert!(!report.deferred.contains(&origin),
            "{report:?}");
        assert!(!guard.is_stamped_blue(origin));
        assert_eq!(guard.block_at(16, 62, 8),
            Some(BlueIceBlock::Other));
        // Already-blue preserved, claimed and
        // unclaimed: `already_blue`, never
        // `protected`, never fresh.
        for claimed in [true, false] {
            let mut guard = BlueIceStampGuard::new();
            if claimed {
                guard.claim_stamped_cells([
                    ([0, 62, 0], "minecraft:blue_ice"),
                    ([1, 62, 0], "minecraft:packed_ice"),
                ]);
            }
            let mut rng =
                horizon_core::random::LegacyRandom::new(42);
            let report = blue_ice_stamp_report_overworld(
                [0, 62, 0], &mut rng, &mut guard,
                |x, y, z| match (x, y, z) {
                    (0, 62, 0) => BlueIceBlock::BlueIce,
                    (1, 62, 0) => BlueIceBlock::PackedIce,
                    _ if y <= 61 => BlueIceBlock::Water,
                    _ => BlueIceBlock::Air,
                });
            assert!(report.placed, "{report:?}");
            assert_eq!(report.already_blue,
                vec![[0, 62, 0]],
                "claimed={claimed}: {report:?}");
            assert!(report.protected.is_empty(),
                "claimed={claimed}: {report:?}");
            assert!(!report.cells.contains(&[0, 62, 0]),
                "claimed={claimed}: {report:?}");
            assert_eq!(guard.is_stamped_blue([0, 62, 0]),
                claimed, "claimed={claimed}");
        }
    }

    #[test]
    fn origin_snow_cap_at_cap_spill_replay_pin() {
        // Combined pin: origin exactly AT the origin
        // cap (sea level - cap offset), on a claimed
        // snow cap, in the home chunk's corner so
        // growth spills cross-border. No origin
        // exemption from the snow-cap guard and no
        // spill leak: the origin partitions into
        // `protected` exactly once on the home
        // attempt, the home replay, and the east
        // neighbour replay -- never fresh, clipped,
        // deferred (deferring it would invite the
        // neighbour to stamp the cap), already-blue,
        // or claimed stamped-blue -- while real spill
        // defers exactly once per guard.
        let origin = [15, 62, 15];
        assert_eq!(origin[1], crate::features::SEA_LEVEL
            - BLUE_ICE_ORIGIN_Y_CAP_BELOW_SEA_LEVEL);
        let mut saw_spill = false;
        for seed in 0..200 {
            let mut guard = BlueIceStampGuard::new();
            guard.claim_stamped_cells([
                (origin, "minecraft:snow"),
                ([14, 62, 15], "minecraft:packed_ice"),
            ]);
            let mut rng = horizon_core::random::
                LegacyRandom::new(seed);
            let home =
                blue_ice_stamp_report_in_chunk_overworld(
                    origin, 0, 0, &mut rng, &mut guard,
                    open_water);
            assert!(home.placed, "seed {seed}: {home:?}");
            assert_eq!(home.protected, vec![origin],
                "seed {seed}: {home:?}");
            assert_eq!(home.counts().protected, 1,
                "seed {seed}: {home:?}");
            for bucket in [&home.cells,
                           &home.already_blue,
                           &home.clipped,
                           &home.deferred] {
                assert!(!bucket.contains(&origin),
                    "seed {seed}: {home:?}");
            }
            // Spill buckets duplicate-free, deferred
            // inside clipped, origin in neither.
            let mut clipped = home.clipped.clone();
            clipped.sort_unstable();
            clipped.dedup();
            assert_eq!(clipped, home.clipped,
                "seed {seed}: {home:?}");
            for &pos in &home.deferred {
                assert!(home.clipped.contains(&pos),
                    "seed {seed}: {home:?}");
                assert!(!guard.is_stamped_blue(pos),
                    "seed {seed}: deferred {pos:?} claimed");
            }
            saw_spill |= !home.deferred.is_empty();
            assert!(!guard.is_stamped_blue(origin),
                "seed {seed}");
            assert_eq!(guard.block_at(15, 62, 15),
                Some(BlueIceBlock::Other), "seed {seed}");
            // Home replay: cap protected again (not
            // already-blue, not exempt), spill
            // re-clips for audit but defers nothing.
            let mut rng = horizon_core::random::
                LegacyRandom::new(seed);
            let replay =
                blue_ice_stamp_report_in_chunk_overworld(
                    origin, 0, 0, &mut rng, &mut guard,
                    open_water);
            assert_eq!(replay.protected, vec![origin],
                "seed {seed}: {replay:?}");
            assert!(replay.deferred.is_empty(),
                "seed {seed}: re-deferred {replay:?}");
            assert!(!replay.cells.contains(&origin),
                "seed {seed}: {replay:?}");
            assert!(!replay.clipped.contains(&origin),
                "seed {seed}: {replay:?}");
            assert!(!replay.already_blue.contains(&origin),
                "seed {seed}: {replay:?}");
            // East neighbour replay: origin is
            // cross-border there, yet still protected
            // only -- never clipped/deferred/fresh --
            // and no home spill is handed off twice.
            let mut rng = horizon_core::random::
                LegacyRandom::new(seed);
            let east =
                blue_ice_stamp_report_in_chunk_overworld(
                    origin, 1, 0, &mut rng, &mut guard,
                    open_water);
            assert_eq!(east.protected, vec![origin],
                "seed {seed}: {east:?}");
            for bucket in [&east.cells,
                           &east.already_blue,
                           &east.clipped,
                           &east.deferred] {
                assert!(!bucket.contains(&origin),
                    "seed {seed}: {east:?}");
            }
            for &pos in &east.deferred {
                assert!(!home.deferred.contains(&pos),
                    "seed {seed}: {pos:?} re-deferred");
            }
            // South / south-east neighbour replays:
            // the corner origin spills in both axes,
            // so each remaining neighbour replay must
            // also partition the cap into `protected`
            // exactly once -- never fresh, clipped,
            // deferred, or already-blue -- and must
            // not hand off any cell an earlier replay
            // already deferred (one deferral per cell
            // per guard, whichever neighbour asks).
            let mut handed_off = home.deferred.clone();
            handed_off.extend(east.deferred.iter().copied());
            for (cx, cz) in [(0, 1), (1, 1)] {
                let mut rng = horizon_core::random::
                    LegacyRandom::new(seed);
                let report =
                    blue_ice_stamp_report_in_chunk_overworld(
                        origin, cx, cz, &mut rng,
                        &mut guard, open_water);
                assert_eq!(report.protected,
                    vec![origin],
                    "seed {seed} chunk ({cx}, {cz}): \
                     {report:?}");
                assert_eq!(report.counts().protected, 1,
                    "seed {seed} chunk ({cx}, {cz})");
                for bucket in [&report.cells,
                               &report.already_blue,
                               &report.clipped,
                               &report.deferred] {
                    assert!(!bucket.contains(&origin),
                        "seed {seed} chunk ({cx}, {cz}): \
                         {report:?}");
                }
                for &pos in &report.deferred {
                    assert!(!handed_off.contains(&pos),
                        "seed {seed} chunk ({cx}, {cz}): \
                         {pos:?} re-deferred");
                }
                handed_off.extend(
                    report.deferred.iter().copied());
            }
            assert!(!guard.is_stamped_blue(origin),
                "seed {seed}");
            assert_eq!(guard.block_at(15, 62, 15),
                Some(BlueIceBlock::Other), "seed {seed}");
        }
        assert!(saw_spill,
            "corner growth never spilled; pin unexercised");
        // Cap control: one row above the cap the
        // snow-cap origin is not exempt from the
        // origin cap either -- gate-rejected, every
        // bucket empty, cap claim intact.
        let above = [15, 63, 15];
        let mut guard = BlueIceStampGuard::new();
        guard.claim_stamped_cells([
            (above, "minecraft:snow"),
            ([14, 63, 15], "minecraft:packed_ice"),
        ]);
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report =
            blue_ice_stamp_report_in_chunk_overworld(
                above, 0, 0, &mut rng, &mut guard,
                open_water);
        assert!(!report.placed, "{report:?}");
        assert!(report.cells.is_empty(), "{report:?}");
        assert!(report.protected.is_empty(), "{report:?}");
        assert!(report.clipped.is_empty(), "{report:?}");
        assert!(report.deferred.is_empty(), "{report:?}");
        assert!(!guard.is_stamped_blue(above));
        assert_eq!(guard.block_at(15, 63, 15),
            Some(BlueIceBlock::Other));
    }

    #[test]
    fn origin_snow_cap_south_south_east_first_spill_replay_pin() {
        // Order twin of
        // `origin_snow_cap_at_cap_spill_replay_pin`:
        // that pin replays home, then east, and only
        // then south / south-east, so the deferred
        // hand-off was already consumed before the
        // southern neighbours asked. Neighbour chunks
        // generate in no guaranteed order, so replay
        // south and south-east FIRST, while the whole
        // spill is still unhanded-off: the claimed
        // origin snow cap must still partition into
        // `protected` exactly once on every replay --
        // never fresh, clipped, deferred (deferring
        // the cap would invite a neighbour to stamp
        // it), or already-blue -- the spill must defer
        // exactly once per cell across the whole
        // order, and the southern neighbours must
        // actually stamp their share (otherwise the
        // pin is vacuous for the chunks it names).
        let origin = [15, 62, 15];
        let mut saw_south_stamp = false;
        let mut saw_south_east_stamp = false;
        for seed in 0..200 {
            let mut guard = BlueIceStampGuard::new();
            guard.claim_stamped_cells([
                (origin, "minecraft:snow"),
                ([14, 62, 15], "minecraft:packed_ice"),
            ]);
            let mut handed_off: Vec<[i32; 3]> = Vec::new();
            for (cx, cz) in [(0, 1), (1, 1), (1, 0), (0, 0)] {
                let mut rng = horizon_core::random::
                    LegacyRandom::new(seed);
                let report =
                    blue_ice_stamp_report_in_chunk_overworld(
                        origin, cx, cz, &mut rng,
                        &mut guard, open_water);
                assert!(report.placed,
                    "seed {seed} chunk ({cx}, {cz}):                      {report:?}");
                assert_eq!(report.protected, vec![origin],
                    "seed {seed} chunk ({cx}, {cz}):                      {report:?}");
                assert_eq!(report.counts().protected, 1,
                    "seed {seed} chunk ({cx}, {cz})");
                for bucket in [&report.cells,
                               &report.already_blue,
                               &report.clipped,
                               &report.deferred] {
                    assert!(!bucket.contains(&origin),
                        "seed {seed} chunk ({cx}, {cz}):                          {report:?}");
                }
                for &pos in &report.cells {
                    assert!(
                        blue_ice_in_chunk_footprint(
                            pos, cx, cz),
                        "seed {seed} chunk ({cx}, {cz}):                          {pos:?} stamped outside chunk");
                    assert!(guard.is_stamped_blue(pos),
                        "seed {seed}: {pos:?} unclaimed");
                }
                for &pos in &report.deferred {
                    assert!(report.clipped.contains(&pos),
                        "seed {seed} chunk ({cx}, {cz}):                          {report:?}");
                    assert!(!handed_off.contains(&pos),
                        "seed {seed} chunk ({cx}, {cz}):                          {pos:?} re-deferred");
                    assert!(!guard.is_stamped_blue(pos),
                        "seed {seed}: deferred {pos:?}                          claimed");
                }
                handed_off.extend(
                    report.deferred.iter().copied());
                saw_south_stamp |= (cx, cz) == (0, 1)
                    && !report.cells.is_empty();
                saw_south_east_stamp |= (cx, cz) == (1, 1)
                    && !report.cells.is_empty();
                assert!(!guard.is_stamped_blue(origin),
                    "seed {seed} chunk ({cx}, {cz})");
                assert_eq!(guard.block_at(15, 62, 15),
                    Some(BlueIceBlock::Other),
                    "seed {seed} chunk ({cx}, {cz})");
            }
            // Every chunk has now replayed: a further
            // home replay withholds the cap again and
            // stamps / defers nothing new.
            let mut rng = horizon_core::random::
                LegacyRandom::new(seed);
            let replay =
                blue_ice_stamp_report_in_chunk_overworld(
                    origin, 0, 0, &mut rng, &mut guard,
                    open_water);
            assert_eq!(replay.protected, vec![origin],
                "seed {seed}: {replay:?}");
            assert!(replay.cells.is_empty(),
                "seed {seed}: {replay:?}");
            assert!(replay.deferred.is_empty(),
                "seed {seed}: {replay:?}");
            assert!(!guard.is_stamped_blue(origin),
                "seed {seed}");
        }
        assert!(saw_south_stamp,
            "south neighbour never stamped; pin vacuous");
        assert!(saw_south_east_stamp,
            "south-east neighbour never stamped;              pin vacuous");
        // Unclaimed-base twin, southern neighbours
        // first: the cap lives only in the base
        // terrain (no guard claim), yet each replay
        // must still withhold it as `protected`
        // exactly once, never defer it to a neighbour,
        // and never invent a guard claim for it.
        let base = |x: i32, y: i32, z: i32| {
            match (x, y, z) {
                (15, 62, 15) => BlueIceBlock::Other,
                (14, 62, 15) => BlueIceBlock::PackedIce,
                _ if y <= 62 => BlueIceBlock::Water,
                _ => BlueIceBlock::Air,
            }
        };
        for seed in 0..50 {
            let mut guard = BlueIceStampGuard::new();
            for (cx, cz) in [(0, 1), (1, 1), (0, 0)] {
                let mut rng = horizon_core::random::
                    LegacyRandom::new(seed);
                let report =
                    blue_ice_stamp_report_in_chunk_overworld(
                        origin, cx, cz, &mut rng,
                        &mut guard, base);
                assert!(report.placed,
                    "seed {seed} chunk ({cx}, {cz}):                      {report:?}");
                assert_eq!(report.protected, vec![origin],
                    "seed {seed} chunk ({cx}, {cz}):                      {report:?}");
                for bucket in [&report.cells,
                               &report.already_blue,
                               &report.clipped,
                               &report.deferred] {
                    assert!(!bucket.contains(&origin),
                        "seed {seed} chunk ({cx}, {cz}):                          {report:?}");
                }
                assert!(!guard.is_stamped_blue(origin),
                    "seed {seed} chunk ({cx}, {cz})");
                assert_eq!(guard.block_at(15, 62, 15),
                    None,
                    "seed {seed} chunk ({cx}, {cz}):                      claim invented for unclaimed cap");
            }
        }
    }

    #[test]
    fn origin_snow_cap_negative_chunk_south_south_east_replay_pin() {
        // Negative-chunk twin of the south /
        // south-east-first pin above: those replays
        // use the positive corner [15, 62, 15] of
        // chunk (0, 0), so a footprint sign error
        // (truncating division, `cx * 16` bounds
        // flipped for cx < 0) would pass them while
        // mis-partitioning every negative chunk.
        // Origin at the cap on a claimed snow cap
        // in the south-east corner [-1, 62, -1] of
        // home chunk (-1, -1); replay south (-1, 0)
        // and south-east (0, 0) FIRST, then east
        // (0, -1) and home. The cap is cross-border
        // in both southern neighbours yet must
        // partition into `protected` exactly once on
        // every replay -- never fresh, clipped,
        // deferred (deferring it would invite a
        // neighbour to stamp the cap), already-blue,
        // or claimed stamped-blue -- spill defers
        // exactly once per cell across the order,
        // and both southern neighbours stamp their
        // share (otherwise the pin is vacuous).
        let origin = [-1, 62, -1];
        assert_eq!(origin[1], crate::features::SEA_LEVEL
            - BLUE_ICE_ORIGIN_Y_CAP_BELOW_SEA_LEVEL);
        assert!(blue_ice_in_chunk_footprint(
            origin, -1, -1));
        for (cx, cz) in [(-1, 0), (0, 0), (0, -1)] {
            assert!(!blue_ice_in_chunk_footprint(
                origin, cx, cz), "chunk ({cx}, {cz})");
        }
        let mut saw_south_stamp = false;
        let mut saw_south_east_stamp = false;
        for seed in 0..200 {
            let mut guard = BlueIceStampGuard::new();
            guard.claim_stamped_cells([
                (origin, "minecraft:snow"),
                ([-2, 62, -1], "minecraft:packed_ice"),
            ]);
            let mut handed_off: Vec<[i32; 3]> = Vec::new();
            for (cx, cz) in
                [(-1, 0), (0, 0), (0, -1), (-1, -1)]
            {
                let mut rng = horizon_core::random::
                    LegacyRandom::new(seed);
                let report =
                    blue_ice_stamp_report_in_chunk_overworld(
                        origin, cx, cz, &mut rng,
                        &mut guard, open_water);
                assert!(report.placed,
                    "seed {seed} chunk ({cx}, {cz}): \
                     {report:?}");
                assert_eq!(report.protected, vec![origin],
                    "seed {seed} chunk ({cx}, {cz}): \
                     {report:?}");
                assert_eq!(report.counts().protected, 1,
                    "seed {seed} chunk ({cx}, {cz})");
                for bucket in [&report.cells,
                               &report.already_blue,
                               &report.clipped,
                               &report.deferred] {
                    assert!(!bucket.contains(&origin),
                        "seed {seed} chunk ({cx}, {cz}): \
                         {report:?}");
                }
                for &pos in &report.cells {
                    assert!(
                        blue_ice_in_chunk_footprint(
                            pos, cx, cz),
                        "seed {seed} chunk ({cx}, {cz}): \
                         {pos:?} stamped outside chunk");
                    assert!(guard.is_stamped_blue(pos),
                        "seed {seed}: {pos:?} unclaimed");
                }
                for &pos in &report.deferred {
                    assert!(report.clipped.contains(&pos),
                        "seed {seed} chunk ({cx}, {cz}): \
                         {report:?}");
                    assert!(!handed_off.contains(&pos),
                        "seed {seed} chunk ({cx}, {cz}): \
                         {pos:?} re-deferred");
                    assert!(!guard.is_stamped_blue(pos),
                        "seed {seed}: deferred {pos:?} \
                         claimed");
                }
                handed_off.extend(
                    report.deferred.iter().copied());
                saw_south_stamp |= (cx, cz) == (-1, 0)
                    && !report.cells.is_empty();
                saw_south_east_stamp |= (cx, cz) == (0, 0)
                    && !report.cells.is_empty();
                assert!(!guard.is_stamped_blue(origin),
                    "seed {seed} chunk ({cx}, {cz})");
                assert_eq!(guard.block_at(-1, 62, -1),
                    Some(BlueIceBlock::Other),
                    "seed {seed} chunk ({cx}, {cz})");
            }
            // All four chunks replayed: a further
            // home replay withholds the cap again and
            // stamps / defers nothing new.
            let mut rng = horizon_core::random::
                LegacyRandom::new(seed);
            let replay =
                blue_ice_stamp_report_in_chunk_overworld(
                    origin, -1, -1, &mut rng, &mut guard,
                    open_water);
            assert_eq!(replay.protected, vec![origin],
                "seed {seed}: {replay:?}");
            assert!(replay.cells.is_empty(),
                "seed {seed}: {replay:?}");
            assert!(replay.deferred.is_empty(),
                "seed {seed}: {replay:?}");
            assert!(!guard.is_stamped_blue(origin),
                "seed {seed}");
            assert_eq!(guard.block_at(-1, 62, -1),
                Some(BlueIceBlock::Other), "seed {seed}");
        }
        assert!(saw_south_stamp,
            "south neighbour never stamped; pin vacuous");
        assert!(saw_south_east_stamp,
            "south-east neighbour never stamped; \
             pin vacuous");
    }

    #[test]
    fn unclaimed_base_snow_cap_at_origin_is_protected() {
        // Unclaimed-base variant: no guard claim at
        // all, the snow cap (`Other`) at the origin
        // lives only in the base terrain, packed-ice
        // seeding neighbour beside it, water below.
        // The guard withholds Horizon's unconditional
        // origin write as `protected`: the cap is not
        // stamped and no claim is invented for it.
        // Non-origin `Other` protection is pinned by
        // the preview / cache-merge tests.
        let base = |x: i32, y: i32, z: i32| {
            match (x, y, z) {
                (0, 62, 0) => BlueIceBlock::Other,
                (1, 62, 0) => BlueIceBlock::PackedIce,
                (2, 62, 0) => BlueIceBlock::Other,
                _ if y <= 61 => BlueIceBlock::Water,
                _ => BlueIceBlock::Air,
            }
        };
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard, base);
        assert!(report.placed, "{report:?}");
        assert!(!report.cells.contains(&[0, 62, 0]),
                "{report:?}");
        assert_eq!(report.protected, vec![[0, 62, 0]],
                "{report:?}");
        assert!(!report.cells.contains(&[2, 62, 0]),
                "{report:?}");
        assert!(!guard.is_stamped_blue([0, 62, 0]));
        assert!(!guard.is_stamped_blue([2, 62, 0]));
        // Partition strength (unclaimed twin of the
        // claimed test above): origin withheld
        // exactly once as `protected`, the other
        // suppression buckets empty — the non-origin
        // base `Other` is never written by Horizon
        // (not replaceable), so it is in NO bucket
        // and stays unclaimed; no `Other` cell stamps.
        assert_eq!(
            report.protected.iter()
                .filter(|&&p| p == [0, 62, 0]).count(),
            1, "{report:?}");
        assert!(report.already_blue.is_empty(),
                "{report:?}");
        assert!(report.clipped.is_empty(), "{report:?}");
        assert_eq!(guard.block_at(0, 62, 0), None);
        assert_eq!(guard.block_at(2, 62, 0), None);
        assert!(report.cells.iter()
            .all(|&p| guard.is_stamped_blue(p)));
        let mut sorted = report.cells.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(report.cells, sorted);
        // Same seed, same base terrain: stamp +
        // protected reassemble to exactly Horizon's
        // raw final cells — the partition dropped/
        // invented nothing, only withheld the origin.
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let raw = blue_ice_cells(
            [0, 62, 0], crate::features::SEA_LEVEL,
            &mut rng, |x, y, z| match (x, y, z) {
                (0, 62, 0) | (2, 62, 0) =>
                    BlueIceBlock::Other,
                (1, 62, 0) => BlueIceBlock::PackedIce,
                _ if y <= 61 => BlueIceBlock::Water,
                _ => BlueIceBlock::Air,
            });
        assert!(raw.placed, "{raw:?}");
        assert_eq!(raw.cells[0], [0, 62, 0]);
        assert!(!raw.final_cells()
            .contains(&[2, 62, 0]), "{raw:?}");
        let mut all = report.cells.clone();
        all.extend(&report.protected);
        all.sort_unstable();
        assert_eq!(all, raw.final_cells());
        assert_eq!(written_len(&report),
                   raw.final_cells().len());
    }

    #[test]
    fn gate_rejected_attempt_leaves_origin_snow_cap_intact() {
        // Snow-cap protection, rejection side: the
        // protected partition applies only when
        // Horizon PLACES. A claimed snow cap at the
        // origin whose attempt is gate-rejected -- no
        // packed-ice seeding neighbour (snow beside
        // it does not seed), or no water at/below
        // the origin despite a packed neighbour --
        // must survive untouched: default report
        // (no bucket, `protected` included, may
        // claim the cap was withheld from a blob
        // that never existed), zero RNG draws, and
        // the ledger still reads `Other`, never
        // stamped blue. The placed-side protection
        // is pinned above; without this, a partition
        // applied before the gates would report a
        // withheld cap on every rejected attempt.
        for (claims, base_is_water) in [
            // Water below, snow neighbours only:
            // the packed-ice gate rejects.
            (vec![
                ([0, 62, 0], "minecraft:snow"),
                ([1, 62, 0], "minecraft:snow"),
                ([2, 62, 0], "minecraft:snow_layer"),
            ], true),
            // Packed neighbour claimed, but the
            // origin cap and the cell below it are
            // both dry `Other`: the water gate
            // rejects.
            (vec![
                ([0, 62, 0], "minecraft:snow"),
                ([1, 62, 0], "minecraft:packed_ice"),
                ([2, 62, 0], "minecraft:snow_layer"),
            ], false),
        ] {
            let mut guard = BlueIceStampGuard::new();
            assert_eq!(
                guard.claim_stamped_cells(claims), 3);
            let mut rng =
                horizon_core::random::LegacyRandom::new(42);
            let report = blue_ice_stamp_report_overworld(
                [0, 62, 0], &mut rng, &mut guard,
                |x, y, z| if base_is_water {
                    open_water(x, y, z)
                } else {
                    BlueIceBlock::Other
                });
            assert_eq!(report,
                BlueIceStampReport::default(),
                "water={base_is_water}: {report:?}");
            assert_eq!(written_len(&report), 0);
            let mut expect =
                horizon_core::random::LegacyRandom::new(42);
            assert_eq!(rng.next_long(), expect.next_long(),
                "water={base_is_water}: rejection drew RNG");
            // Cap and snow layer intact in the
            // ledger; nothing claimed as stamped.
            assert_eq!(guard.block_at(0, 62, 0),
                Some(BlueIceBlock::Other));
            assert_eq!(guard.block_at(2, 62, 0),
                Some(BlueIceBlock::Other));
            assert!(!guard.is_stamped_blue([0, 62, 0]));
            assert_eq!(guard.stamped_blue_len(), 0);
            assert_eq!(guard.claimed_len(), 3);
        }
        // Unclaimed twin: the cap lives only in the
        // base terrain and the packed neighbour is
        // there, but no water at/below the origin.
        // Rejection must not invent a guard claim
        // for a cap it never stamped.
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard,
            |x, y, z| match (x, y, z) {
                (1, 62, 0) => BlueIceBlock::PackedIce,
                _ => BlueIceBlock::Other,
            });
        assert_eq!(report, BlueIceStampReport::default(),
            "{report:?}");
        assert!(guard.is_empty());
        assert_eq!(guard.block_at(0, 62, 0), None);
        // Retry proof: the rejected claimed cap was
        // not consumed. Seed the same guard with a
        // packed neighbour and the now-legal attempt
        // places, withholding the origin cap as
        // `protected` exactly once, while the
        // non-origin snow layer stays protected
        // `Other`, unstamped.
        let mut guard = BlueIceStampGuard::new();
        guard.claim_stamped_cells([
            ([0, 62, 0], "minecraft:snow"),
            ([2, 62, 0], "minecraft:snow_layer"),
        ]);
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let rejected = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard, open_water);
        assert_eq!(rejected,
            BlueIceStampReport::default(), "{rejected:?}");
        assert_eq!(guard.claim_stamped_cells(
            [([1, 62, 0], "minecraft:packed_ice")]), 1);
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard, open_water);
        assert!(report.placed, "{report:?}");
        assert!(!report.cells.contains(&[0, 62, 0]),
            "{report:?}");
        assert_eq!(
            report.protected.iter()
                .filter(|&&p| p == [0, 62, 0]).count(),
            1, "{report:?}");
        assert!(!report.cells.contains(&[2, 62, 0]),
            "{report:?}");
        assert!(!guard.is_stamped_blue([0, 62, 0]));
        assert_eq!(guard.block_at(0, 62, 0),
            Some(BlueIceBlock::Other));
        assert_eq!(guard.block_at(2, 62, 0),
            Some(BlueIceBlock::Other));
        assert!(!guard.is_stamped_blue([2, 62, 0]));
    }

    #[test]
    fn iceberg_carve_cells_stay_replaceable() {
        // The outcome's `final_cells` resolves stamp
        // order before the guard claims it: a body
        // cell carved back to water/air classifies as
        // such, and a blue-ice write onto it is not
        // withheld. (Guard batch dedupe itself is
        // first-write-wins; see
        // `guard_claim_dedupe_first_write_wins`.)
        let mut guard = BlueIceStampGuard::new();
        guard.claim_iceberg(&iceberg_outcome(&[
            ([3, 62, 0], "minecraft:packed_ice"),
            ([3, 62, 0], "minecraft:water"),
            ([4, 63, 0], "minecraft:air"),
        ]));
        assert_eq!(
            guard.block_at(3, 62, 0),
            Some(BlueIceBlock::Water));
        assert_eq!(
            guard.block_at(4, 63, 0),
            Some(BlueIceBlock::Air));
        let outcome = BlueIceOutcome {
            placed: true,
            cells: vec![[3, 62, 0], [4, 63, 0]],
        };
        let carved = guard.filter_new_report(&outcome);
        assert_eq!(carved.cells,
                   vec![[3, 62, 0], [4, 63, 0]]);
        // Exact partition: carved cells are fresh
        // only — no suppression bucket may also hold
        // them, and committing claims both as blue.
        assert!(carved.already_blue.is_empty(),
                "{carved:?}");
        assert!(carved.protected.is_empty(),
                "{carved:?}");
        assert!(carved.clipped.is_empty(), "{carved:?}");
        assert_eq!(written_len(&carved), 2);
        assert!(guard.is_stamped_blue([3, 62, 0]));
        assert!(guard.is_stamped_blue([4, 63, 0]));
        // Pre-stamped blue from another path is visible
        // to adjacency and never re-emitted.
        guard.claim_stamped_blue([[7, 62, 0]]);
        assert_eq!(
            guard.block_at(7, 62, 0),
            Some(BlueIceBlock::BlueIce));
        let outcome = BlueIceOutcome {
            placed: true,
            cells: vec![[7, 62, 0]],
        };
        let withheld = guard.filter_new_report(&outcome);
        assert!(withheld.cells.is_empty());
        assert_eq!(withheld.already_blue, vec![[7, 62, 0]]);
        assert!(withheld.protected.is_empty(),
                "{withheld:?}");
        assert_eq!(written_len(&withheld), 1);
    }

    #[test]
    fn unplaced_outcomes_claim_and_stamp_nothing() {
        // Pass5: placed=false is authoritative even when
        // cells are attached (partial/error writes).
        let mut guard = BlueIceStampGuard::new();
        assert!(guard.is_empty());
        let outcome = BlueIceOutcome {
            placed: false,
            cells: vec![[0, 62, 0], [1, 62, 0]],
        };
        // Preview agrees: unplaced previews to the
        // default report and claims nothing either.
        assert_eq!(guard.preview_new(&outcome),
                   BlueIceStampReport::default());
        let report = guard.filter_new_report(&outcome);
        assert_eq!(report, BlueIceStampReport::default());
        assert_eq!(written_len(&report), 0);
        assert!(guard.is_empty());
        assert_eq!(guard.claimed_len(), 0);
        assert_eq!(guard.stamped_blue_len(), 0);
        // Same for an unplaced iceberg outcome.
        let mut iceberg = iceberg_outcome(
            &[([1, 62, 0], "minecraft:packed_ice")]);
        iceberg.placed = false;
        assert_eq!(guard.claim_iceberg(&iceberg), 0);
        assert_eq!(guard.block_at(1, 62, 0), None);
        // And a gate-rejected guarded attempt reports
        // placed=false, distinct from full suppression.
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard, open_water);
        assert!(!report.placed && report.cells.is_empty());
        assert!(guard.is_empty());
    }

    #[test]
    fn preview_splits_without_claiming() {
        let mut guard = BlueIceStampGuard::new();
        guard.claim_iceberg(&iceberg_outcome(&[
            ([0, 62, 0], "minecraft:blue_ice"),
            ([1, 62, 0], "minecraft:snow"),
            ([2, 62, 0], "minecraft:packed_ice"),
        ]));
        let outcome = BlueIceOutcome {
            placed: true,
            cells: vec![
                [3, 62, 0], [0, 62, 0], [1, 62, 0],
                [2, 62, 0], [3, 62, 0],
            ],
        };
        let preview = guard.preview_new(&outcome);
        assert!(preview.placed);
        assert_eq!(preview.cells, vec![[2, 62, 0], [3, 62, 0]]);
        assert_eq!(preview.already_blue, vec![[0, 62, 0]]);
        assert_eq!(preview.protected, vec![[1, 62, 0]]);
        assert_eq!(written_len(&preview), 4);
        // Preview claimed nothing: identical again, and
        // the committing filter still returns the cells.
        assert_eq!(guard.preview_new(&outcome), preview);
        assert!(!guard.is_stamped_blue([3, 62, 0]));
        let committed = guard.filter_new_report(&outcome);
        assert_eq!(committed, preview);
        // Repeat: fresh bucket empties into already_blue.
        let repeat = guard.filter_new_report(&outcome);
        assert!(repeat.placed && repeat.cells.is_empty());
        assert_eq!(repeat.already_blue,
                   vec![[0, 62, 0], [2, 62, 0], [3, 62, 0]]);
        assert_eq!(repeat.protected, vec![[1, 62, 0]]);
    }

    #[test]
    fn preview_duplicate_suppressed_cells_stay_single() {
        // Duplicate writes in the raw outcome collapse
        // in EVERY bucket, not just the fresh one: a
        // repeated already-blue / protected cell must
        // not inflate `written_len` or appear twice,
        // and previewing must leave the ledger counts
        // exactly as claimed (no fresh claim, no
        // clipped/deferred invention — chunk bounding
        // is the in-chunk report's job, not preview's).
        let mut guard = BlueIceStampGuard::new();
        guard.claim_iceberg(&iceberg_outcome(&[
            ([0, 62, 0], "minecraft:blue_ice"),
            ([1, 62, 0], "minecraft:snow"),
        ]));
        assert_eq!(guard.claimed_len(), 2);
        assert_eq!(guard.stamped_blue_len(), 1);
        let outcome = BlueIceOutcome {
            placed: true,
            cells: vec![
                [1, 62, 0], [3, 62, 0], [0, 62, 0],
                [1, 62, 0], [0, 62, 0], [3, 62, 0],
            ],
        };
        let preview = guard.preview_new(&outcome);
        assert!(preview.placed);
        assert_eq!(preview.cells, vec![[3, 62, 0]]);
        assert_eq!(preview.already_blue, vec![[0, 62, 0]]);
        assert_eq!(preview.protected, vec![[1, 62, 0]]);
        assert!(preview.clipped.is_empty(), "{preview:?}");
        assert!(preview.deferred.is_empty(), "{preview:?}");
        assert_eq!(written_len(&preview), 3);
        // Ledger untouched by previewing twice.
        assert_eq!(guard.preview_new(&outcome), preview);
        assert_eq!(guard.claimed_len(), 2);
        assert_eq!(guard.stamped_blue_len(), 1);
        assert!(!guard.is_stamped_blue([3, 62, 0]));
        // Committing claims the fresh cell once; the
        // suppressed duplicates stay single on repeat.
        assert_eq!(guard.filter_new_report(&outcome),
                   preview);
        assert_eq!(guard.stamped_blue_len(), 2);
        let repeat = guard.filter_new_report(&outcome);
        assert!(repeat.cells.is_empty(), "{repeat:?}");
        assert_eq!(repeat.already_blue,
                   vec![[0, 62, 0], [3, 62, 0]]);
        assert_eq!(repeat.protected, vec![[1, 62, 0]]);
        assert_eq!(written_len(&repeat), 3);
    }

    #[test]
    fn placed_empty_outcome_stays_placed_and_claims_nothing() {
        // `placed` is authoritative, not derived from
        // cell count: a placed outcome with no writes
        // (every write already resolved upstream)
        // partitions to a placed, all-empty report --
        // distinct from the gate-rejected default --
        // and neither previewing nor committing it
        // touches the ledger, however often repeated.
        // Deriving `placed` from `!cells.is_empty()`
        // would conflate the two and fail here.
        let mut guard = BlueIceStampGuard::new();
        guard.claim_iceberg(&iceberg_outcome(&[
            ([0, 62, 0], "minecraft:blue_ice"),
            ([1, 62, 0], "minecraft:snow"),
        ]));
        let outcome = BlueIceOutcome {
            placed: true,
            cells: Vec::new(),
        };
        let preview = guard.preview_new(&outcome);
        assert!(preview.placed, "{preview:?}");
        assert!(preview.cells.is_empty(), "{preview:?}");
        assert!(preview.already_blue.is_empty(),
                "{preview:?}");
        assert!(preview.protected.is_empty(),
                "{preview:?}");
        assert!(preview.clipped.is_empty(), "{preview:?}");
        assert!(preview.deferred.is_empty(), "{preview:?}");
        assert_eq!(written_len(&preview), 0);
        assert_ne!(preview, BlueIceStampReport::default());
        for _ in 0..2 {
            assert_eq!(guard.filter_new_report(&outcome),
                       preview);
            assert_eq!(guard.claimed_len(), 2);
            assert_eq!(guard.stamped_blue_len(), 1);
        }
        // Contrast: the same empty cell list with
        // placed=false is the rejected default.
        let rejected = BlueIceOutcome {
            placed: false,
            cells: Vec::new(),
        };
        assert_eq!(guard.preview_new(&rejected),
                   BlueIceStampReport::default());
        assert_eq!(guard.filter_new_report(&rejected),
                   BlueIceStampReport::default());
        assert_eq!(guard.claimed_len(), 2);
        assert_eq!(guard.stamped_blue_len(), 1);
    }

    #[test]
    fn release_restores_preclaim_classification() {
        // Bounds-clipped stamp: the packed-ice cell the
        // blob converted never landed, so releasing it
        // must restore the seeding neighbour, not leave
        // phantom blue adjacency.
        let mut guard = BlueIceStampGuard::new();
        guard.claim_iceberg(&iceberg_outcome(
            &[([2, 62, 0], "minecraft:packed_ice")]));
        let outcome = BlueIceOutcome {
            placed: true,
            cells: vec![[2, 62, 0], [3, 62, 0]],
        };
        assert_eq!(guard.filter_new_report(&outcome).cells,
                   vec![[2, 62, 0], [3, 62, 0]]);
        assert_eq!(guard.release_stamped([[2, 62, 0]]), 1);
        assert_eq!(guard.block_at(2, 62, 0),
                   Some(BlueIceBlock::PackedIce));
        assert!(!guard.is_stamped_blue([2, 62, 0]));
        // Unclaimed / duplicate releases are no-ops, and
        // the released cell can be stamped for real.
        assert_eq!(guard.release_stamped(
            [[2, 62, 0], [9, 62, 0]]), 0);
        assert_eq!(guard.filter_new_report(&outcome).cells,
                   vec![[2, 62, 0]]);
        // A cell with no prior claim releases to nothing.
        assert_eq!(guard.release_stamped([[3, 62, 0]]), 1);
        assert_eq!(guard.block_at(3, 62, 0), None);
        // claim_stamped_blue releases the same way.
        guard.claim_stamped_blue([[4, 62, 0]]);
        assert_eq!(guard.release_stamped([[4, 62, 0]]), 1);
        assert_eq!(guard.block_at(4, 62, 0), None);
    }

    #[test]
    fn material_walk_cells_claim_by_name() {
        // Pass6 production path: the material_stage
        // iceberg is packed_ice/snow in the assembled
        // chunk, never an IcebergOutcome. Claimed by
        // name it must seed, protect its snow cap, and
        // withhold its blue cells exactly like a claimed
        // iceberg outcome.
        let mut guard = BlueIceStampGuard::new();
        let claimed = guard.claim_stamped_cells([
            ([1, 62, 0], "minecraft:packed_ice"),
            ([0, 63, 0], "minecraft:snow"),
            ([5, 62, 5], "minecraft:blue_ice"),
        ]);
        assert_eq!(claimed, 3);
        assert_eq!(guard.block_at(1, 62, 0),
                   Some(BlueIceBlock::PackedIce));
        assert_eq!(guard.block_at(0, 63, 0),
                   Some(BlueIceBlock::Other));
        assert!(guard.is_stamped_blue([5, 62, 5]));
        // Packed neighbour exists only in the claim:
        // the attempt seeds from it, and the snow cap
        // above the origin is never emitted.
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard, open_water);
        assert!(report.placed, "{report:?}");
        assert!(report.cells.contains(&[0, 62, 0]));
        assert!(!report.cells.contains(&[0, 63, 0]));
        // A write onto the claimed blue cell is withheld
        // as already-blue, not re-stamped.
        let outcome = BlueIceOutcome {
            placed: true,
            cells: vec![[5, 62, 5]],
        };
        let report = guard.filter_new_report(&outcome);
        assert!(report.cells.is_empty());
        assert_eq!(report.already_blue, vec![[5, 62, 5]]);
        // Duplicate positions in one material walk:
        // first write wins within the batch, so a
        // later snow entry cannot demote the packed
        // seeding neighbour (nor inflate the count).
        let mut guard = BlueIceStampGuard::new();
        assert_eq!(guard.claim_stamped_cells([
            ([1, 62, 0], "minecraft:packed_ice"),
            ([1, 62, 0], "minecraft:snow"),
            ([1, 62, 0], "minecraft:blue_ice"),
        ]), 1);
        assert_eq!(guard.block_at(1, 62, 0),
                   Some(BlueIceBlock::PackedIce));
        assert!(!guard.is_stamped_blue([1, 62, 0]));
    }

    #[test]
    fn release_after_later_iceberg_blue_keeps_blue() {
        // Pass6 provenance fix: blue-ice stamp claimed
        // over packed ice, then an iceberg-blue cell is
        // claimed over the same position. Releasing the
        // (clipped) blue-ice stamp must not resurrect
        // the packed ice — the iceberg blue is really
        // in the world.
        let mut guard = BlueIceStampGuard::new();
        guard.claim_stamped_cells(
            [([2, 62, 0], "minecraft:packed_ice")]);
        let outcome = BlueIceOutcome {
            placed: true,
            cells: vec![[2, 62, 0]],
        };
        assert_eq!(guard.filter_new_report(&outcome).cells,
                   vec![[2, 62, 0]]);
        guard.claim_iceberg(&iceberg_outcome(
            &[([2, 62, 0], "minecraft:blue_ice")]));
        assert_eq!(guard.release_stamped([[2, 62, 0]]), 1);
        assert_eq!(guard.block_at(2, 62, 0),
                   Some(BlueIceBlock::BlueIce));
        // Still withheld as already-blue on re-filter.
        let report = guard.filter_new_report(&outcome);
        assert!(report.cells.is_empty());
        assert_eq!(report.already_blue, vec![[2, 62, 0]]);
        // Same when blue is claimed over iceberg blue
        // up front, then released.
        let mut guard = BlueIceStampGuard::new();
        guard.claim_stamped_cells(
            [([3, 62, 0], "minecraft:blue_ice")]);
        guard.claim_stamped_blue([[3, 62, 0]]);
        assert_eq!(guard.release_stamped([[3, 62, 0]]), 1);
        assert_eq!(guard.block_at(3, 62, 0),
                   Some(BlueIceBlock::BlueIce));
        // And blue claimed over a snow cap releases
        // back to the protected cap, not to nothing.
        let mut guard = BlueIceStampGuard::new();
        guard.claim_stamped_cells(
            [([4, 62, 0], "minecraft:snow")]);
        guard.claim_stamped_blue([[4, 62, 0]]);
        assert_eq!(guard.release_stamped([[4, 62, 0]]), 1);
        assert_eq!(guard.block_at(4, 62, 0),
                   Some(BlueIceBlock::Other));
    }

    #[test]
    fn reset_is_the_only_cross_pass_reuse() {
        let mut guard = BlueIceStampGuard::new();
        guard.claim_iceberg(&iceberg_outcome(&[
            ([0, 62, 0], "minecraft:blue_ice"),
            ([1, 62, 0], "minecraft:packed_ice"),
        ]));
        assert_eq!(guard.claimed_len(), 2);
        assert_eq!(guard.stamped_blue_len(), 1);
        guard.reset();
        assert!(guard.is_empty());
        assert_eq!(guard.claimed_len(), 0);
        assert_eq!(guard.stamped_blue_len(), 0);
        assert_eq!(guard.block_at(0, 62, 0), None);
        assert_eq!(guard.block_at(1, 62, 0), None);
        // After reset the same cells stamp fresh again:
        // exactly why resetting mid-pass is forbidden.
        let outcome = BlueIceOutcome {
            placed: true,
            cells: vec![[0, 62, 0]],
        };
        assert_eq!(guard.filter_new_report(&outcome).cells,
                   vec![[0, 62, 0]]);
        // Reset also cleared `prior`: releasing the
        // fresh stamp returns to nothing, never to
        // the pre-reset iceberg blue.
        assert_eq!(guard.release_stamped([[0, 62, 0]]), 1);
        assert_eq!(guard.block_at(0, 62, 0), None);
        assert!(guard.is_empty());
    }

    #[test]
    fn guard_report_partitions_every_bucket() {
        // Guard path (the deleted guard-less
        // duplicate partition migrated here): claim
        // the snapshot into the guard first, as
        // production does —
        // duplicates collapse, already-blue and
        // snow-cap Other are withheld with reasons,
        // the rest is stamp-ready sorted. The guard
        // itself has no chunk bounds (`clipped` stays
        // empty; chunk bounding is
        // `blue_ice_stamp_report_in_chunk_overworld`,
        // covered below), so the out-of-chunk cell
        // stays in `cells` but `local_stamp_cells`
        // for chunk (-1, 2) (x -16..=-1, z 32..=47)
        // refuses to convert it.
        let outcome = BlueIceOutcome {
            placed: true,
            cells: vec![
                [-2, 62, 33], [-16, 62, 32], [-2, 62, 33],
                [-3, 62, 33], [0, 62, 33], [-2, 63, 33],
                [-1, 62, 47],
            ],
        };
        let mut guard = BlueIceStampGuard::new();
        guard.claim_stamped_cells([
            ([-3, 62, 33], "minecraft:blue_ice"),
            ([-2, 63, 33], "minecraft:snow"),
        ]);
        let report = guard.filter_new_report(&outcome);
        assert!(report.placed);
        assert_eq!(report.cells,
                   vec![[-16, 62, 32], [-2, 62, 33],
                        [-1, 62, 47], [0, 62, 33]]);
        assert_eq!(report.already_blue, vec![[-3, 62, 33]]);
        assert_eq!(report.protected, vec![[-2, 63, 33]]);
        assert!(report.clipped.is_empty());
        assert_eq!(written_len(&report), 6);
        assert_eq!(report.local_stamp_cells(-1, 2),
                   vec![(0, 62, 0), (14, 62, 1),
                        (15, 62, 15)]);
        // Unplaced partitions to nothing, cells or not.
        let unplaced = BlueIceOutcome {
            placed: false,
            cells: vec![[-2, 62, 33]],
        };
        assert_eq!(
            guard.filter_new_report(&unplaced),
            BlueIceStampReport::default());
    }
    #[test]
    fn in_chunk_report_protects_snow_cap_origin() {
        // End to end on Horizon's blob: origin on an
        // unclaimed snow cap (Other) over water, packed
        // neighbour beside it. Horizon writes the
        // origin unconditionally, but the in-chunk
        // report withholds it as `protected` (no origin
        // exemption): growth stamps around the cap,
        // sorted and duplicate-free, and the cap never
        // reaches the local stamp list.
        let classify = |x: i32, y: i32, z: i32| {
            match (x, y, z) {
                (0, 62, 0) => BlueIceBlock::Other,
                (1, 62, 0) => BlueIceBlock::PackedIce,
                _ if y <= 61 => BlueIceBlock::Water,
                _ => BlueIceBlock::Air,
            }
        };
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report =
            blue_ice_stamp_report_in_chunk_overworld(
                [0, 62, 0], 0, 0, &mut rng, &mut guard,
                classify);
        assert!(report.placed, "{report:?}");
        assert_eq!(report.protected, vec![[0, 62, 0]],
                "{report:?}");
        assert!(!report.cells.contains(&[0, 62, 0]),
                "{report:?}");
        assert!(!report.local_stamp_cells(0, 0)
            .contains(&(0, 62, 0)), "{report:?}");
        assert!(!guard.is_stamped_blue([0, 62, 0]));
        let mut sorted = report.cells.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(report.cells, sorted);
        assert!(report.cells.iter().all(|c|
            (0..16).contains(&c[0])
                && (0..16).contains(&c[2])));
        // Same stream, same blob: buckets reassemble
        // into the raw outcome's final cells.
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let raw = blue_ice_cells(
            [0, 62, 0], crate::features::SEA_LEVEL,
            &mut rng, classify);
        let mut all = report.cells.clone();
        all.extend(&report.already_blue);
        all.extend(&report.protected);
        all.extend(&report.clipped);
        all.sort_unstable();
        assert_eq!(all, raw.final_cells());
        assert_eq!(written_len(&report),
                   raw.final_cells().len());
    }

    #[test]
    fn in_chunk_report_clips_border_growth() {
        // Origin in the chunk corner: growth crossing
        // x/z 16 is reported clipped, never stamped,
        // and the stamp bucket stays inside the chunk.
        let mut saw_clipped = false;
        for seed in 0..50 {
            let mut guard = BlueIceStampGuard::new();
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    [15, 62, 15], 0, 0, &mut rng,
                    &mut guard, seeded_ocean_at_corner);
            assert!(report.placed, "{report:?}");
            assert!(report.cells.contains(&[15, 62, 15]));
            assert!(report.cells.iter().all(|c|
                (0..16).contains(&c[0])
                    && (0..16).contains(&c[2])),
                "{report:?}");
            assert!(report.clipped.iter().all(|c|
                !(0..16).contains(&c[0])
                    || !(0..16).contains(&c[2])),
                "{report:?}");
            // Buckets partition: no cell in two
            // buckets, origin exactly once overall,
            // deferred is exactly the in-world-y
            // clipped subset (all y=62 here), and
            // clipped cells were released — never
            // left claimed as stamped blue.
            let mut all = report.cells.clone();
            all.extend(&report.already_blue);
            all.extend(&report.protected);
            all.extend(&report.clipped);
            let total = all.len();
            all.sort_unstable();
            all.dedup();
            assert_eq!(all.len(), total, "{report:?}");
            assert_eq!(written_len(&report), total);
            assert_eq!(all.iter()
                .filter(|&&c| c == [15, 62, 15]).count(), 1);
            assert_eq!(report.deferred, report.clipped,
                       "{report:?}");
            assert!(report.clipped.iter()
                .all(|&c| !guard.is_stamped_blue(c)),
                "{report:?}");
            assert!(report.cells.iter()
                .all(|&c| guard.is_stamped_blue(c)),
                "{report:?}");
            saw_clipped |= !report.clipped.is_empty();
        }
        assert!(saw_clipped, "border growth never clipped");
    }

    #[test]
    fn guard_report_and_locals_clip_out_of_world_y() {
        // Guard path (migrated from the deleted
        // guard-less chunk partition): claimed snow
        // (`Other`) withholds every cell as protected,
        // boundary ys included; and the checked
        // `local_stamp_cells` conversion drops y
        // outside MIN_Y..=MAX_Y while keeping the
        // boundary ys themselves, so no out-of-world
        // y can reach a caller stamp loop.
        let (lo, hi) = (crate::worldgen::MIN_Y,
                        crate::worldgen::MAX_Y);
        let outcome = BlueIceOutcome {
            placed: true,
            cells: vec![
                [1, lo - 1, 1], [2, lo, 1], [3, hi, 1],
                [4, hi + 1, 1], [5, 62, 1],
            ],
        };
        let mut guard = BlueIceStampGuard::new();
        guard.claim_stamped_cells(
            outcome.cells.iter().map(
                |&pos| (pos, "minecraft:snow")));
        let report = guard.filter_new_report(&outcome);
        assert_eq!(report.protected,
                   vec![[1, lo - 1, 1], [2, lo, 1],
                        [3, hi, 1], [4, hi + 1, 1],
                        [5, 62, 1]]);
        assert!(report.cells.is_empty());
        assert_eq!(written_len(&report), 5);
        let stamp = BlueIceStampReport {
            placed: true,
            cells: outcome.cells.clone(),
            ..Default::default()
        };
        assert_eq!(stamp.local_stamp_cells(0, 0),
                   vec![(2, lo, 1), (3, hi, 1),
                        (5, 62, 1)]);
    }
    #[test]
    fn local_stamp_cells_checked_conversion() {
        // Pass8: local triples for exactly the stamp
        // bucket, negative chunk included; cells for
        // another chunk / out of world y in a
        // hand-built report are dropped, never
        // wrapped into this chunk.
        let report = BlueIceStampReport {
            placed: true,
            cells: vec![
                [-16, 62, 32], [-1, 63, 47], [0, 62, 33],
                [-2, crate::worldgen::MAX_Y + 1, 33],
            ],
            ..Default::default()
        };
        assert_eq!(report.local_stamp_cells(-1, 2),
                   vec![(0, 62, 0), (15, 63, 15)]);
        // The neighbouring chunk converts only its
        // own cell; no cell converts into two chunks.
        assert_eq!(report.local_stamp_cells(0, 2),
                   vec![(0, 62, 1)]);
        assert!(report.local_stamp_cells(-1, 3).is_empty());
        // Extreme chunk coords: i64 bounds, no
        // overflow, nothing converts into chunk
        // (i32::MAX, i32::MIN).
        assert!(report
            .local_stamp_cells(i32::MAX, i32::MIN)
            .is_empty());
        // Guard path: a fresh stamp converts to no
        // locals for a far-away extreme chunk.
        let outcome = BlueIceOutcome {
            placed: true,
            cells: vec![[-16, 62, 32]],
        };
        let mut guard = BlueIceStampGuard::new();
        let far = guard.filter_new_report(&outcome);
        assert_eq!(far.cells, vec![[-16, 62, 32]]);
        assert!(far
            .local_stamp_cells(i32::MAX, i32::MIN)
            .is_empty());
        // End to end: in-chunk report locals are
        // all in 0..16 and reassemble to report.cells.
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report =
            blue_ice_stamp_report_in_chunk_overworld(
                [0, 62, 0], 0, 0, &mut rng, &mut guard,
                seeded_ocean);
        let locals = report.local_stamp_cells(0, 0);
        assert_eq!(locals.len(), report.cells.len());
        for ((lx, y, lz), cell) in
            locals.iter().zip(&report.cells)
        {
            assert_eq!([*lx, *y, *lz], *cell);
        }
    }

    #[test]
    fn in_chunk_report_partition_uses_attempt_snapshot() {
        // Pass9 snapshot, origin-protection update:
        // classify answers snow-cap Other for the
        // origin while Horizon runs, then flips to
        // Water on any later read. The merged Other
        // is sticky, so the origin is withheld as
        // `protected` either way: no flip can talk
        // the guard into overwriting the cap.
        // (Non-origin snapshot protection is pinned
        // by the cache-merge test below.)
        let origin_reads =
            std::cell::Cell::new(0);
        let classify = |x: i32, y: i32, z: i32| {
            match (x, y, z) {
                (0, 62, 0) => {
                    let n = origin_reads.get();
                    origin_reads.set(n + 1);
                    if n == 0 {
                        BlueIceBlock::Other
                    } else {
                        BlueIceBlock::Water
                    }
                }
                (1, 62, 0) => BlueIceBlock::PackedIce,
                _ if y <= 61 => BlueIceBlock::Water,
                _ => BlueIceBlock::Air,
            }
        };
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report =
            blue_ice_stamp_report_in_chunk_overworld(
                [0, 62, 0], 0, 0, &mut rng, &mut guard,
                classify);
        assert!(report.placed, "{report:?}");
        assert_eq!(report.protected, vec![[0, 62, 0]],
                "{report:?}");
        assert!(!report.cells.contains(&[0, 62, 0]),
                "{report:?}");
        // Same blob as the pure snow-cap snapshot:
        // buckets reassemble to its final cells.
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let raw = blue_ice_cells(
            [0, 62, 0], crate::features::SEA_LEVEL,
            &mut rng,
            |x, y, z| match (x, y, z) {
                (0, 62, 0) => BlueIceBlock::Other,
                (1, 62, 0) => BlueIceBlock::PackedIce,
                _ if y <= 61 => BlueIceBlock::Water,
                _ => BlueIceBlock::Air,
            });
        assert_eq!(written_len(&report),
                   raw.final_cells().len());
        // Exact reassembly, not just equal length: a
        // partition regression that swaps, drops, or
        // duplicates a cell while preserving the
        // count must fail here. No dedup on the
        // union, so a cell landing in two buckets
        // also fails against the deduped final set.
        let mut all = report.cells.clone();
        all.extend(&report.already_blue);
        all.extend(&report.protected);
        all.extend(&report.clipped);
        all.sort_unstable();
        assert_eq!(all, raw.final_cells(),
                   "{report:?}");
    }

    #[test]
    fn in_chunk_report_neighbour_first_merged_value_sticky() {
        // Neighbour-first conservative merge: (4,62,5),
        // west of the origin (5,62,5) in chunk (0,0),
        // is read at the seeding gate first. A stateful
        // classify answering Other (snow cap) or
        // BlueIce on that neighbour read and Water on
        // every later read must present the merged
        // first answer to Horizon for the whole
        // attempt: the cell is never a replaceable
        // growth candidate, never stamps, and lands in
        // neither protected nor already_blue (those
        // buckets only partition cells Horizon wrote).
        // The whole report must be IDENTICAL to the
        // pure-terrain report where the cell answers
        // `first` on every read (same gate outcome --
        // east packed neighbour seeds either way --
        // same blob, same buckets).
        for first in [
            BlueIceBlock::Other,
            BlueIceBlock::BlueIce,
        ] {
            for seed in 0..100 {
                let reads = std::cell::Cell::new(0);
                let neighbour_first =
                    |x: i32, y: i32, z: i32| {
                        match (x, y, z) {
                            (4, 62, 5) => {
                                let n = reads.get();
                                reads.set(n + 1);
                                if n == 0 {
                                    first
                                } else {
                                    BlueIceBlock::Water
                                }
                            }
                            (6, 62, 5) => {
                                BlueIceBlock::PackedIce
                            }
                            _ if y <= 62 => {
                                BlueIceBlock::Water
                            }
                            _ => BlueIceBlock::Air,
                        }
                    };
                let mut guard = BlueIceStampGuard::new();
                let mut rng = horizon_core::random::
                    LegacyRandom::new(seed);
                let report =
                    blue_ice_stamp_report_in_chunk_overworld(
                        [5, 62, 5], 0, 0, &mut rng,
                        &mut guard, neighbour_first);
                assert!(report.placed, "{report:?}");
                assert!(
                    !report.cells.contains(&[4, 62, 5])
                        && !report
                            .protected
                            .contains(&[4, 62, 5])
                        && !report
                            .already_blue
                            .contains(&[4, 62, 5]),
                    "neighbour-first {first:?} cell                      stamped/withheld: {report:?}");
                assert!(
                    !guard.is_stamped_blue([4, 62, 5]),
                    "seed {seed} first {first:?}");
                // Identical to pure `first` terrain.
                let pure = |x: i32, y: i32, z: i32| {
                    match (x, y, z) {
                        (4, 62, 5) => first,
                        (6, 62, 5) => {
                            BlueIceBlock::PackedIce
                        }
                        _ if y <= 62 => {
                            BlueIceBlock::Water
                        }
                        _ => BlueIceBlock::Air,
                    }
                };
                let mut pure_guard =
                    BlueIceStampGuard::new();
                let mut pure_rng = horizon_core::random::
                    LegacyRandom::new(seed);
                let pure_report =
                    blue_ice_stamp_report_in_chunk_overworld(
                        [5, 62, 5], 0, 0, &mut pure_rng,
                        &mut pure_guard, pure);
                assert_eq!(report, pure_report,
                    "seed {seed} first {first:?}");
            }
        }
    }

    #[test]
    fn merged_other_blocks_phantom_blue_adjacency() {
        // Phantom adjacency pass-through: the cell
        // west of the origin (7,62,8) is read at the
        // seeding gate first (gate order Up, North,
        // South, West, East; the packed seed sits
        // east, so west is read before the gate
        // breaks) answering Other, then flips to
        // BlueIce on every later read. The air target
        // two west (6,62,8) touches no other blue:
        // it can only grow off the flipped cell's
        // phantom blue adjacency, straight through a
        // protected cell the partition withholds.
        // Returning the conservative merge (Other) to
        // Horizon must make the report identical to
        // pure-Other terrain -- target never stamps.
        // Sensitivity: the raw attempt (no merge)
        // over the same flipping classify DOES write
        // the target for some seed.
        // Returned-value pin, both orderings: the
        // reverse flip (BlueIce at the gate, Other on
        // every later read) must ALSO equal pure-Other
        // terrain. A first-answer-wins cache would
        // keep lending the gate read's blue adjacency
        // and stamp the target; only returning the
        // conservative maximum (Other > BlueIce) to
        // Horizon on the later reads kills it. The
        // Other-first ordering symmetrically catches
        // recording the merge for the partition while
        // returning the raw BlueIce to Horizon. Bucket
        // absence, guard absence, identical RNG stream
        // and a witnessed later read pin that the
        // merged value acted during growth, not merely
        // in post-hoc partitioning. Both witnesses
        // (later read, raw target) are asserted PER
        // ordering below: aggregated across orderings,
        // one ordering's witness could mask the other
        // ordering never being re-read (vacuous pin)
        // or the raw sensitivity coming from the
        // wrong flip. The reverse ordering's raw
        // witness is only negative (raw answers
        // Other during growth, so no target): alone
        // it cannot pin a first-answer-wins cache,
        // whose BlueIce would persist into growth.
        // So each ordering also gets a stuck-at-
        // BlueIce positive control (the phantom
        // adjacency both broken merges would lend:
        // raw-return for Other-first, first-answer-
        // wins for BlueIce-first) asserted to write
        // the target, conjoined on the SAME seed as
        // a merged later read -- attempt positions
        // are terrain-independent (RNG draws do not
        // depend on classify answers), so a control
        // target seed must also re-read the flipped
        // cell in the merged attempt; witnesses from
        // different seeds cannot mask each other.
        // The broken-merge target itself (raw for
        // Other-first, stuck for BlueIce-first) is
        // conjoined on that same seed, and the
        // post-attempt RNG streams of all four
        // variants (merged, pure, raw, stuck) are
        // compared over four draws per seed: equal
        // streams pin Horizon's terrain-independent
        // draw/attempt sequence here, so the
        // same-seed witness compares like with
        // like and no variant reached or avoided
        // the target by consuming different draws.
        // The two orderings are also compared
        // DIRECTLY to each other per seed (report
        // and post-attempt RNG stream), not left
        // to transitivity through pure terrain:
        // either ordering leaking its first/later
        // raw answer into growth would move one
        // side of that equality only. That direct
        // equality also gets a liveness witness
        // (below): a seed where BOTH orderings
        // re-read the flipped cell, both reports
        // placed with local cells, and the equal
        // four-draw streams are advanced past
        // fresh and non-constant on both sides,
        // over all 100 stored seeds -- equality
        // of empty reports or degenerate streams,
        // or a first ordering never re-read,
        // cannot satisfy it vacuously. That same
        // witness seed must also be phantom-
        // sensitive for BOTH orderings: the
        // Other-first broken controls (raw flip
        // and stuck-at-BlueIce) write the target
        // there, the BlueIce-first broken control
        // (stuck-at-BlueIce) writes it while its
        // raw flip does not, and neither merged
        // report buckets the target -- cross-
        // ordering equality on a seed where the
        // phantom adjacency could not have
        // stamped anyway would pin nothing.
        // Late-read pin, per ordering: the witnesses
        // above only prove the flipped cell was
        // re-read once after the gate. A merge with
        // short memory -- last-pair maximum
        // (Other,BlueIce,BlueIce returns BlueIce on
        // the third read) or a two-read cache
        // expiring back to the raw/first answer --
        // could still pass if the target's adjacency
        // scan happened on that second read. So the
        // stuck control also records how many flipped
        // reads preceded its target candidate read:
        // on the witness seed at least two (gate plus
        // a flipped-cell candidate attempt, which
        // reads the cell and rejects it as
        // non-replaceable), making the adjacency
        // scan that follows the candidate read at
        // least the THIRD flipped read, presenting
        // the later answer again. Attempt positions
        // are terrain-independent (four-stream pin
        // above), so that same target attempt and
        // scan occur in the merged attempt, where
        // the target stayed unbucketed and the
        // report equalled pure Other: the merge
        // remembered Other past the second read, at
        // the exact scan that would have stamped
        // through phantom adjacency.
        fn pure(x: i32, y: i32, z: i32) -> BlueIceBlock {
            match (x, y, z) {
                (8, 62, 8) => BlueIceBlock::Water,
                (9, 62, 8) => BlueIceBlock::PackedIce,
                (6, 62, 8) => BlueIceBlock::Air,
                _ => BlueIceBlock::Other,
            }
        }
        // Per-seed (report, post-attempt RNG
        // stream, flipped cell re-read after the
        // gate) of the Other-first ordering,
        // kept for the direct cross-ordering pin.
        let mut first_ordering: Vec<(
            BlueIceStampReport, Vec<i64>, bool,
            bool)> =
            Vec::new();
        let mut saw_cross_ordering_live = false;
        for (first, later) in [
            (BlueIceBlock::Other, BlueIceBlock::BlueIce),
            (BlueIceBlock::BlueIce, BlueIceBlock::Other),
        ] {
        let mut saw_raw_target = false;
        let mut saw_later_read = false;
        let mut saw_stuck_target = false;
        let mut saw_same_seed_witness = false;
        let mut saw_late_phantom_witness = false;
        for seed in 0..100 {
            let reads = std::cell::Cell::new(0);
            let flipping = |x: i32, y: i32, z: i32| {
                if (x, y, z) == (7, 62, 8) {
                    let n = reads.get();
                    reads.set(n + 1);
                    if n == 0 { first } else { later }
                } else {
                    pure(x, y, z)
                }
            };
            let mut guard = BlueIceStampGuard::new();
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    [8, 62, 8], 0, 0, &mut rng,
                    &mut guard, flipping);
            // The flip was actually presented after
            // the gate read, not vacuously absent.
            saw_later_read |= reads.get() > 1;
            assert!(report.placed,
                "seed {seed} {first:?}->{later:?}: \
                 {report:?}");
            for pos in [[6, 62, 8], [7, 62, 8]] {
                assert!(
                    !report.cells.contains(&pos)
                        && !report.protected.contains(&pos)
                        && !report
                            .already_blue
                            .contains(&pos)
                        && !report.clipped.contains(&pos)
                        && !report.deferred.contains(&pos),
                    "seed {seed} {first:?}->{later:?}: \
                     {pos:?} bucketed: {report:?}");
                assert!(!guard.is_stamped_blue(pos),
                    "seed {seed} {first:?}->{later:?}: \
                     {pos:?} claimed: {report:?}");
                assert_eq!(
                    guard.block_at(pos[0], pos[1], pos[2]),
                    None,
                    "seed {seed} {first:?}->{later:?}: \
                     {pos:?} in guard ledger");
            }
            let mut pure_guard = BlueIceStampGuard::new();
            let mut pure_rng =
                horizon_core::random::LegacyRandom::new(seed);
            let pure_report =
                blue_ice_stamp_report_in_chunk_overworld(
                    [8, 62, 8], 0, 0, &mut pure_rng,
                    &mut pure_guard, pure);
            assert_eq!(report, pure_report,
                "seed {seed} {first:?}->{later:?}");
            // Same stream as pure-Other terrain: the
            // merged Other governed Horizon's growth
            // draws, not just the final partition.
            // Four draws, not one, so a coincidental
            // single-output match cannot mask a
            // divergent stream position.
            let merged_stream: Vec<i64> = (0..4)
                .map(|_| rng.next_long()).collect();
            let pure_stream: Vec<i64> = (0..4)
                .map(|_| pure_rng.next_long()).collect();
            assert_eq!(&merged_stream, &pure_stream,
                "seed {seed} {first:?}->{later:?}");
            // Raw attempt, same flip: phantom
            // adjacency is real without the merge
            // (Other->BlueIce ordering; the reverse
            // raw flip answers Other during growth,
            // so it cannot stamp the target either).
            let raw_reads = std::cell::Cell::new(0);
            let raw_flipping =
                |x: i32, y: i32, z: i32| {
                    if (x, y, z) == (7, 62, 8) {
                        let n = raw_reads.get();
                        raw_reads.set(n + 1);
                        if n == 0 { first } else { later }
                    } else {
                        pure(x, y, z)
                    }
                };
            let mut raw_rng =
                horizon_core::random::LegacyRandom::new(seed);
            let raw = blue_ice_cells(
                [8, 62, 8], crate::features::SEA_LEVEL,
                &mut raw_rng, raw_flipping);
            let raw_target =
                raw.cells.contains(&[6, 62, 8]);
            saw_raw_target |= raw_target;
            // Stuck-at-BlueIce positive control, per
            // ordering: the flipped cell answers
            // BlueIce on every read, exactly the
            // phantom adjacency a raw-return (Other-
            // first) or first-answer-wins (BlueIce-
            // first) merge would lend during growth.
            let stuck_reads = std::cell::Cell::new(0);
            // Flipped reads already presented when
            // the stuck target candidate is read
            // (late-read pin, header): the adjacency
            // scan after that candidate read is the
            // next flipped read, so >= 2 here means
            // the scan presents the later answer for
            // at least the third time. Only the
            // pre-write candidate read reaches
            // classify; once stuck writes the target
            // it reads back from the written overlay.
            let stuck_target_at =
                std::cell::Cell::new(0);
            let stuck = |x: i32, y: i32, z: i32| {
                if (x, y, z) == (7, 62, 8) {
                    stuck_reads.set(stuck_reads.get() + 1);
                    BlueIceBlock::BlueIce
                } else {
                    if (x, y, z) == (6, 62, 8)
                        && stuck_reads.get()
                            > stuck_target_at.get()
                    {
                        stuck_target_at
                            .set(stuck_reads.get());
                    }
                    pure(x, y, z)
                }
            };
            let mut stuck_rng =
                horizon_core::random::LegacyRandom::new(seed);
            let stuck_out = blue_ice_cells(
                [8, 62, 8], crate::features::SEA_LEVEL,
                &mut stuck_rng, stuck);
            let stuck_target =
                stuck_out.cells.contains(&[6, 62, 8]);
            saw_stuck_target |= stuck_target;
            // Same-seed conjunction: this seed's
            // merged attempt re-read the flipped cell
            // after the gate AND the phantom control
            // writes the target on this seed, while
            // the merged report above equalled pure
            // terrain -- the merge, not geometry or
            // seed choice, blocked the stamp.
            // Raw and stuck attempts consumed exactly
            // the merged attempt's draws on this seed
            // (four-draw post-attempt streams): the
            // attempt positions were identical across
            // variants, so a target written there was
            // attempted -- and its flipped east
            // neighbour read for adjacency -- in the
            // merged attempt too, where the merged
            // Other blocked it.
            // Named four-draw streams, compared as
            // one explicit four-way equality
            // (merged = pure = raw = stuck) on THIS
            // seed, not left to transitivity across
            // separate asserts: the same-seed witness
            // below conjoins this very boolean, so a
            // witness seed whose streams diverged --
            // or whose stream is degenerate / never
            // advanced past a fresh same-seed RNG,
            // which would make equality vacuous --
            // cannot satisfy the pin.
            let raw_stream: Vec<i64> = (0..4)
                .map(|_| raw_rng.next_long()).collect();
            let stuck_stream: Vec<i64> = (0..4)
                .map(|_| stuck_rng.next_long()).collect();
            assert_eq!(&raw_stream, &merged_stream,
                "seed {seed} {first:?}->{later:?} \
                 raw RNG stream diverged");
            assert_eq!(&stuck_stream, &merged_stream,
                "seed {seed} {first:?}->{later:?} \
                 stuck RNG stream diverged");
            let phantom_four_stream_equal =
                merged_stream.len() == 4
                    && pure_stream.len() == 4
                    && raw_stream.len() == 4
                    && stuck_stream.len() == 4
                    && merged_stream == pure_stream
                    && merged_stream == raw_stream
                    && merged_stream == stuck_stream;
            assert!(phantom_four_stream_equal,
                "seed {seed} {first:?}->{later:?}: \
                 merged={merged_stream:?} \
                 pure={pure_stream:?} \
                 raw={raw_stream:?} \
                 stuck={stuck_stream:?}");
            let mut fresh_rng =
                horizon_core::random::LegacyRandom::new(seed);
            let fresh_stream: Vec<i64> = (0..4)
                .map(|_| fresh_rng.next_long()).collect();
            let phantom_stream_live =
                merged_stream != fresh_stream
                    && merged_stream.windows(2)
                        .any(|pair| pair[0] != pair[1]);
            // Liveness asserted on EVERY seed, not
            // only conjoined into the witness: a
            // degenerate/unadvanced stream on any
            // seed would make that seed's four-way
            // equality vacuous.
            assert!(phantom_stream_live,
                "seed {seed} {first:?}->{later:?}: \
                 merged RNG stream degenerate / \
                 unadvanced: {merged_stream:?}");
            // Direct cross-ordering pin (see header):
            // same seed, Other-first vs BlueIce-
            // first conservative merge -- identical
            // report AND identical post-attempt RNG
            // stream.
            if first == BlueIceBlock::Other {
                first_ordering.push((
                    report.clone(),
                    merged_stream.clone(),
                    reads.get() > 1,
                    raw_target
                        && raw_reads.get() > 1
                        && stuck_target
                        && stuck_reads.get() > 1,
                ));
            } else {
                let (other_first_report,
                     other_first_stream,
                     other_first_later_read,
                     other_first_phantom) =
                    &first_ordering[seed as usize];
                assert_eq!(&report,
                    other_first_report,
                    "seed {seed}: conservative-merge \
                     orderings diverged (report)");
                assert_eq!(&merged_stream,
                    other_first_stream,
                    "seed {seed}: conservative-merge \
                     orderings diverged (RNG \
                     stream)");
                // Cross-ordering liveness, same
                // seed: both orderings re-read the
                // flipped cell, both reports placed
                // with local cells, and the equal
                // streams are four-draw, advanced
                // past fresh, and non-constant on
                // BOTH sides -- the direct equality
                // above cannot be satisfied
                // vacuously by an un-read flip, an
                // empty report, or a degenerate /
                // unadvanced stream stored from the
                // first ordering.
                saw_cross_ordering_live |=
                    *other_first_later_read
                    && reads.get() > 1
                    && report.placed
                    && other_first_report.placed
                    && !report.cells.is_empty()
                    && !other_first_report
                        .cells.is_empty()
                    && report == *other_first_report
                    && merged_stream
                        == *other_first_stream
                    && merged_stream.len() == 4
                    && other_first_stream.len() == 4
                    && phantom_stream_live
                    && *other_first_stream
                        != fresh_stream
                    && other_first_stream
                        .windows(2)
                        .any(|pair| pair[0] != pair[1])
                    && *other_first_phantom
                    && stuck_target
                    && stuck_reads.get() > 1
                    && !raw_target
                    && phantom_four_stream_equal
                    && !report.cells
                        .contains(&[6, 62, 8])
                    && !other_first_report.cells
                        .contains(&[6, 62, 8]);
            }
            // The exact broken merge for this
            // ordering, on this seed: raw-return
            // (Other-first) is the raw flip itself;
            // first-answer-wins (BlueIce-first) is
            // exactly the stuck-at-BlueIce control.
            // Each must also have re-read the flipped
            // cell after the gate on the witness
            // seed, not merely on some other seed.
            let broken_target =
                if first == BlueIceBlock::Other {
                    raw_target && raw_reads.get() > 1
                } else {
                    stuck_target && stuck_reads.get() > 1
                };
            saw_same_seed_witness |= reads.get() > 1
                && broken_target
                && stuck_target
                && phantom_four_stream_equal
                && phantom_stream_live;
            // Late-read witness on this same seed:
            // the stuck target candidate was read
            // after >= 2 flipped reads, so its
            // adjacency scan was at least the third
            // flipped read; the merged attempt (same
            // attempt positions, reads > 2, target
            // unbucketed and report == pure Other
            // above) blocked that late scan too --
            // no last-pair / expiring merge.
            saw_late_phantom_witness |=
                stuck_target
                && stuck_target_at.get() >= 2
                && reads.get() > 2
                && broken_target
                && phantom_four_stream_equal
                && phantom_stream_live;
        }
        assert!(saw_later_read,
            "{first:?}->{later:?}: flipped cell never \
             re-read after the gate; this ordering's \
             pin would be vacuous");
        if first == BlueIceBlock::Other {
            assert!(saw_raw_target,
                "raw Other->BlueIce classify never \
                 wrote the target; geometry cannot \
                 pin phantom adjacency");
        } else {
            assert!(!saw_raw_target,
                "raw BlueIce->Other classify wrote \
                 the target without phantom blue \
                 adjacency during growth; geometry \
                 cannot pin the merge");
        }
        assert!(saw_stuck_target,
            "{first:?}->{later:?}: stuck-at-BlueIce \
             control never wrote the target; this \
             ordering cannot pin phantom adjacency \
             (vacuous pin)");
        assert!(saw_same_seed_witness,
            "{first:?}->{later:?}: no seed both \
             re-read the flipped cell in the merged \
             attempt and wrote the target under this \
             ordering's broken-merge control (raw \
             Other-first, stuck BlueIce-first) with \
             merged=pure=raw=stuck four-draw RNG \
             streams on that same seed; witnesses \
             would be cross-seed (vacuous pin)");
        assert!(saw_late_phantom_witness,
            "{first:?}->{later:?}: no seed read the \
             stuck target candidate after >= 2 \
             flipped reads with the merged attempt \
             re-reading the flipped cell a third \
             time and blocking the target (same- \
             seed broken-merge control, equal \
             four-draw streams); a last-pair or \
             expiring merge returning phantom \
             blue adjacency on the third read \
             would pass unpinned");
        }
        assert_eq!(first_ordering.len(), 100,
            "cross-ordering pin did not store \
             every Other-first seed");
        assert!(saw_cross_ordering_live,
            "no seed witnessed live phantom- \
             sensitive cross-ordering equality: \
             both orderings re-read the flipped \
             cell, placed non-empty reports equal \
             with the target unbucketed, equal \
             four-draw RNG streams advanced/ \
             non-constant on both sides, and both \
             orderings' broken-merge controls \
             wrote the target on that same seed \
             (vacuous pin)");
    }

    #[test]
    fn in_chunk_report_rng_matches_raw_attempt() {
        // Adopting the in-chunk report must not perturb the
        // caller's stream: placed and gate-rejected
        // attempts consume exactly what the raw call
        // consumes (partition + cache draw no RNG).
        for origin in [[0, 62, 0], [0, 63, 0]] {
            let mut guard = BlueIceStampGuard::new();
            let mut rng =
                horizon_core::random::LegacyRandom::new(42);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    origin, 0, 0, &mut rng, &mut guard,
                    seeded_ocean);
            let mut raw_rng =
                horizon_core::random::LegacyRandom::new(42);
            let raw = blue_ice_cells(
                origin, crate::features::SEA_LEVEL,
                &mut raw_rng, seeded_ocean);
            assert_eq!(report.placed, raw.placed);
            assert_eq!(written_len(&report),
                       raw.final_cells().len());
            assert_eq!(rng.next_long(),
                       raw_rng.next_long());
        }
    }

    #[test]
    fn guard_stamp_base_terrain_origin_protection() {
        // Pass11 + origin protection: no iceberg claim
        // at all — the snow cap origin and existing
        // blue ice live only in the base terrain. The
        // snow-cap origin is withheld as `protected`
        // and not claimed (growth cannot overwrite
        // it); the already-blue origin is withheld as
        // already_blue and not claimed.
        let base = |x: i32, y: i32, z: i32| {
            match (x, y, z) {
                (0, 62, 0) => BlueIceBlock::Other,
                (1, 62, 0) => BlueIceBlock::PackedIce,
                _ if y <= 61 => BlueIceBlock::Water,
                _ => BlueIceBlock::Air,
            }
        };
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard, base);
        assert!(report.placed, "{report:?}");
        assert_eq!(report.protected, vec![[0, 62, 0]],
                "{report:?}");
        assert!(!report.cells.contains(&[0, 62, 0]),
                "{report:?}");
        assert!(!guard.is_stamped_blue([0, 62, 0]));
        assert_eq!(guard.block_at(0, 62, 0), None);
        // Existing blue-ice origin over water: withheld
        // as already_blue, never claimed by the guard.
        let base_blue = |x: i32, y: i32, z: i32| {
            match (x, y, z) {
                (0, 62, 0) => BlueIceBlock::BlueIce,
                (1, 62, 0) => BlueIceBlock::PackedIce,
                _ if y <= 61 => BlueIceBlock::Water,
                _ => BlueIceBlock::Air,
            }
        };
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard, base_blue);
        assert!(report.placed, "{report:?}");
        assert_eq!(report.already_blue, vec![[0, 62, 0]]);
        assert!(!report.cells.contains(&[0, 62, 0]));
        assert!(!guard.is_stamped_blue([0, 62, 0]));
        // A guard claim overrides the base: claimed
        // packed ice over a base snow cap is what is
        // really there, so it stays convertible.
        let mut guard = BlueIceStampGuard::new();
        guard.claim_stamped_cells(
            [([0, 62, 0], "minecraft:packed_ice")]);
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard, base);
        assert!(report.placed, "{report:?}");
        assert!(report.cells.contains(&[0, 62, 0]),
                "{report:?}");
        assert!(report.protected.is_empty(), "{report:?}");
        // Stateful base flipping snow -> water between
        // reads: merged Other is sticky, so the origin
        // stays protected either way.
        let origin_reads = std::cell::Cell::new(0);
        let flip = |x: i32, y: i32, z: i32| {
            match (x, y, z) {
                (0, 62, 0) => {
                    let n = origin_reads.get();
                    origin_reads.set(n + 1);
                    if n == 0 {
                        BlueIceBlock::Other
                    } else {
                        BlueIceBlock::Water
                    }
                }
                (1, 62, 0) => BlueIceBlock::PackedIce,
                _ if y <= 61 => BlueIceBlock::Water,
                _ => BlueIceBlock::Air,
            }
        };
        let mut guard = BlueIceStampGuard::new();
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report = blue_ice_stamp_report_overworld(
            [0, 62, 0], &mut rng, &mut guard, flip);
        assert_eq!(report.protected, vec![[0, 62, 0]],
                "{report:?}");
        assert!(!report.cells.contains(&[0, 62, 0]),
                "{report:?}");
        assert!(!guard.is_stamped_blue([0, 62, 0]));
        // Pass11 + guard dedupe: repeated claim
        // positions count once, first write wins.
        let mut guard = BlueIceStampGuard::new();
        assert_eq!(guard.claim_stamped_cells([
            ([2, 62, 0], "minecraft:packed_ice"),
            ([2, 62, 0], "minecraft:snow"),
            ([3, 62, 0], "minecraft:packed_ice"),
        ]), 2);
        assert_eq!(guard.block_at(2, 62, 0),
                   Some(BlueIceBlock::PackedIce));
        assert_eq!(guard.claimed_len(), 2);
    }

    #[test]
    fn guard_claim_dedupe_first_write_wins() {
        // Supervisor caveat: guard dedupe was
        // last-write. Within one claim batch the
        // first entry at a position now stands;
        // repeats neither overwrite the
        // classification nor touch stamped-blue /
        // prior state, and count once.
        let mut guard = BlueIceStampGuard::new();
        assert_eq!(guard.claim_stamped_cells([
            // Packed first: the snow repeat must not
            // turn the seeding neighbour protected.
            ([1, 62, 0], "minecraft:packed_ice"),
            ([1, 62, 0], "minecraft:snow"),
            // Snow first: the blue repeat must not
            // stamp over the protected cap.
            ([2, 62, 0], "minecraft:snow"),
            ([2, 62, 0], "minecraft:blue_ice"),
            // Blue first: the snow repeat must not
            // un-stamp it.
            ([3, 62, 0], "minecraft:blue_ice"),
            ([3, 62, 0], "minecraft:snow"),
        ]), 3);
        assert_eq!(guard.claimed_len(), 3);
        assert_eq!(guard.block_at(1, 62, 0),
                   Some(BlueIceBlock::PackedIce));
        assert_eq!(guard.block_at(2, 62, 0),
                   Some(BlueIceBlock::Other));
        assert!(!guard.is_stamped_blue([2, 62, 0]));
        assert_eq!(guard.block_at(3, 62, 0),
                   Some(BlueIceBlock::BlueIce));
        assert!(guard.is_stamped_blue([3, 62, 0]));
        // The packed neighbour still converts and
        // the snow cap stays protected on filter.
        let outcome = BlueIceOutcome {
            placed: true,
            cells: vec![[1, 62, 0], [2, 62, 0],
                        [3, 62, 0]],
        };
        let report = guard.filter_new_report(&outcome);
        assert_eq!(report.cells, vec![[1, 62, 0]]);
        assert_eq!(report.protected, vec![[2, 62, 0]]);
        assert_eq!(report.already_blue,
                   vec![[3, 62, 0]]);
        // A later SEPARATE claim is a real later
        // stamp, not a batch duplicate: it still
        // overwrites, matching stamp order.
        assert_eq!(guard.claim_stamped_cells(
            [([2, 62, 0], "minecraft:packed_ice")]), 1);
        assert_eq!(guard.block_at(2, 62, 0),
                   Some(BlueIceBlock::PackedIce));
        // Separate-claim transitions across the
        // stamped-blue boundary (regression: only
        // snow -> packed was pinned). A later snow
        // claim over stamped blue un-stamps it and
        // protects it; the packed repeat in that
        // same batch is a duplicate and must not
        // resurrect it as convertible.
        assert_eq!(guard.claim_stamped_cells([
            ([3, 62, 0], "minecraft:snow"),
            ([3, 62, 0], "minecraft:packed_ice"),
        ]), 1);
        assert_eq!(guard.claimed_len(), 3);
        assert_eq!(guard.block_at(3, 62, 0),
                   Some(BlueIceBlock::Other));
        assert!(!guard.is_stamped_blue([3, 62, 0]));
        let outcome = BlueIceOutcome {
            placed: true,
            cells: vec![[3, 62, 0]],
        };
        let report = guard.filter_new_report(&outcome);
        assert!(report.cells.is_empty(), "{report:?}");
        assert_eq!(report.protected, vec![[3, 62, 0]]);
        assert!(report.already_blue.is_empty());
        // The reverse separate claim stamps it
        // again: withheld as already-blue, not
        // re-emitted.
        assert_eq!(guard.claim_stamped_cells(
            [([3, 62, 0], "minecraft:blue_ice")]), 1);
        assert!(guard.is_stamped_blue([3, 62, 0]));
        let report = guard.filter_new_report(&outcome);
        assert!(report.cells.is_empty(), "{report:?}");
        assert_eq!(report.already_blue,
                   vec![[3, 62, 0]]);
        // [1, 62, 0] was stamped by the filter
        // above, not by a claim; a later packed
        // claim over it still un-stamps it, so it
        // converts again instead of staying
        // phantom-blue in the ledger.
        assert!(guard.is_stamped_blue([1, 62, 0]));
        assert_eq!(guard.claim_stamped_cells(
            [([1, 62, 0], "minecraft:packed_ice")]), 1);
        assert!(!guard.is_stamped_blue([1, 62, 0]));
        assert_eq!(guard.block_at(1, 62, 0),
                   Some(BlueIceBlock::PackedIce));
        let outcome = BlueIceOutcome {
            placed: true,
            cells: vec![[1, 62, 0]],
        };
        let report = guard.filter_new_report(&outcome);
        assert_eq!(report.cells, vec![[1, 62, 0]]);
        assert!(guard.is_stamped_blue([1, 62, 0]));
    }

    #[test]
    fn guard_in_chunk_report_clips_and_releases() {
        // Pass12: corner origin, guard path bounded
        // to chunk (0, 0). Border growth lands in
        // `clipped`, is NOT claimed as stamped (the
        // production caller drops it), stamp cells
        // stay in-chunk and convert exactly via
        // `local_stamp_cells`; cells + clipped equals
        // the unbounded guard stamp for the same seed
        // (same RNG consumption, partition only).
        let mut saw_clipped = false;
        for seed in 0..50 {
            let mut guard = BlueIceStampGuard::new();
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    [15, 62, 15], 0, 0, &mut rng,
                    &mut guard, seeded_ocean_at_corner);
            assert!(report.placed, "{report:?}");
            assert!(report.cells.contains(&[15, 62, 15]));
            assert!(report.cells.iter().all(|c|
                (0..16).contains(&c[0])
                    && (0..16).contains(&c[2])
                    && (crate::worldgen::MIN_Y
                        ..=crate::worldgen::MAX_Y)
                        .contains(&c[1])),
                "{report:?}");
            assert!(report.clipped.iter().all(|c|
                !(0..16).contains(&c[0])
                    || !(0..16).contains(&c[2])),
                "{report:?}");
            for pos in &report.clipped {
                assert!(!guard.is_stamped_blue(*pos),
                        "clipped {pos:?} still claimed");
            }
            for pos in &report.cells {
                assert!(guard.is_stamped_blue(*pos));
            }
            assert_eq!(
                report.local_stamp_cells(0, 0).len(),
                report.cells.len());
            // Same seed, unbounded guard stamp: the
            // union must match exactly.
            let mut guard2 = BlueIceStampGuard::new();
            let mut rng2 =
                horizon_core::random::LegacyRandom::new(seed);
            let unbounded = blue_ice_stamp_report_overworld(
                [15, 62, 15], &mut rng2, &mut guard2,
                seeded_ocean_at_corner).cells;
            let mut union = report.cells.clone();
            union.extend(report.clipped.iter().copied());
            union.sort_unstable();
            assert_eq!(union, unbounded, "seed {seed}");
            assert_eq!(rng.next_long(), rng2.next_long());
            saw_clipped |= !report.clipped.is_empty();
        }
        assert!(saw_clipped, "border growth never clipped");
    }

    #[test]
    fn stamp_partition_is_write_and_claim_order_independent() {
        // Replay-design precondition, pinned only (no
        // production replay exists): the stamp
        // partition is a function of the SET of cells
        // Horizon wrote and the SET of prior claims,
        // never of write order, duplicate writes, or
        // claim order. A future cross-chunk replay
        // that re-emits a blob's cells in a different
        // order (or replays home and border subsets
        // in either order) must land on the same
        // buckets, and replaying an already-claimed
        // outcome must stay a no-op in any order.
        let variants: Vec<Vec<[i32; 3]>> = vec![
            vec![
                [-2, 62, 33], [-16, 62, 32], [-2, 62, 33],
                [-3, 62, 33], [0, 62, 33], [-2, 63, 33],
            ],
            vec![
                [-2, 63, 33], [0, 62, 33], [-3, 62, 33],
                [-2, 62, 33], [-16, 62, 32], [-16, 62, 32],
            ],
            vec![
                [0, 62, 33], [-2, 63, 33], [-16, 62, 32],
                [-3, 62, 33], [-2, 62, 33],
            ],
        ];
        let mut first: Option<BlueIceStampReport> = None;
        for (i, cells) in variants.into_iter().enumerate() {
            let mut guard = BlueIceStampGuard::new();
            // Alternate claim order between variants:
            // disjoint claims commute.
            if i % 2 == 0 {
                guard.claim_stamped_cells([
                    ([-3, 62, 33], "minecraft:blue_ice"),
                    ([-2, 63, 33], "minecraft:snow"),
                ]);
            } else {
                guard.claim_stamped_cells([
                    ([-2, 63, 33], "minecraft:snow"),
                    ([-3, 62, 33], "minecraft:blue_ice"),
                ]);
            }
            let outcome =
                BlueIceOutcome { placed: true, cells };
            let report = guard.filter_new_report(&outcome);
            assert_eq!(report.cells,
                       vec![[-16, 62, 32], [-2, 62, 33],
                            [0, 62, 33]]);
            assert_eq!(report.already_blue,
                       vec![[-3, 62, 33]]);
            assert_eq!(report.protected,
                       vec![[-2, 63, 33]]);
            assert!(report.clipped.is_empty());
            if first.is_none() {
                first = Some(report.clone());
            } else {
                assert_eq!(Some(&report), first.as_ref());
            }
            // Replay the same outcome reversed: every
            // fresh cell is now already-blue, the
            // protected cell stays protected, and
            // nothing is emitted twice.
            let mut replay = outcome.clone();
            replay.cells.reverse();
            let replayed = guard.filter_new_report(&replay);
            assert!(replayed.placed);
            assert!(replayed.cells.is_empty(),
                    "{replayed:?}");
            assert_eq!(replayed.already_blue,
                       vec![[-16, 62, 32], [-3, 62, 33],
                            [-2, 62, 33], [0, 62, 33]]);
            assert_eq!(replayed.protected,
                       vec![[-2, 63, 33]]);
            assert!(replayed.clipped.is_empty());
        }
        // Home subset vs border subset, filtered in
        // either order into one guard: disjoint
        // subsets commute, so a replay that stamps
        // the neighbour chunk before the home chunk
        // (or the reverse) claims the same union.
        let home = BlueIceOutcome {
            placed: true,
            cells: vec![[1, 62, 0], [0, 62, 0], [1, 62, 0]],
        };
        let border = BlueIceOutcome {
            placed: true,
            cells: vec![[16, 62, 1], [16, 62, 0]],
        };
        let mut unions = Vec::new();
        for order in [[&home, &border], [&border, &home]] {
            let mut guard = BlueIceStampGuard::new();
            let mut union = Vec::new();
            for outcome in order {
                let report =
                    guard.filter_new_report(outcome);
                assert!(report.already_blue.is_empty());
                assert!(report.protected.is_empty());
                union.extend(report.cells);
            }
            union.sort_unstable();
            assert_eq!(guard.stamped_blue_len(), 4);
            for pos in [[0, 62, 0], [1, 62, 0],
                        [16, 62, 0], [16, 62, 1]] {
                assert!(guard.is_stamped_blue(pos));
            }
            unions.push(union);
        }
        assert_eq!(unions[0], unions[1]);
        assert_eq!(unions[0],
                   vec![[0, 62, 0], [1, 62, 0],
                        [16, 62, 0], [16, 62, 1]]);
    }

    #[test]
    fn border_partition_replays_into_neighbour_chunks() {
        // Replay-design precondition, pinned only:
        // production still drops `clipped` (no
        // cross-chunk deferral; see module header),
        // but the partition a future replay would
        // consume is exact. For a corner blob the
        // four buckets are pairwise disjoint, sorted
        // and duplicate-free; `clipped` splits by
        // neighbour chunk (east / south / diagonal)
        // into disjoint subsets that each convert
        // losslessly through that neighbour's
        // `local_stamp_cells` and reassemble to
        // exactly `clipped`; and because clipped
        // cells are RELEASED, replaying them (in
        // reverse write order) through the same
        // guard emits each exactly once, then never
        // again.
        fn sorted_dedup(
            cells: &[[i32; 3]],
        ) -> Vec<[i32; 3]> {
            let mut cells = cells.to_vec();
            cells.sort_unstable();
            cells.dedup();
            cells
        }
        let mut saw_clipped = false;
        for seed in 0..50 {
            let mut guard = BlueIceStampGuard::new();
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    [15, 62, 15], 0, 0, &mut rng,
                    &mut guard, seeded_ocean_at_corner);
            assert!(report.placed, "{report:?}");
            // No claims and only water/air/packed
            // base here, so nothing is suppressed:
            // every written cell is home or clipped.
            assert!(report.already_blue.is_empty());
            assert!(report.protected.is_empty());
            let buckets = [&report.cells,
                           &report.already_blue,
                           &report.protected,
                           &report.clipped];
            let mut seen = HashSet::new();
            for bucket in buckets {
                assert_eq!(*bucket, sorted_dedup(bucket),
                           "seed {seed}: {report:?}");
                for pos in bucket.iter() {
                    assert!(seen.insert(*pos),
                            "seed {seed}: {pos:?} in \
                             two buckets: {report:?}");
                }
            }
            assert_eq!(written_len(&report), seen.len());
            // Split clipped by owning neighbour
            // chunk; no subset may belong to the
            // home chunk, and the subsets must
            // reassemble to exactly `clipped`.
            let mut neighbours: std::collections::BTreeMap<
                (i32, i32), Vec<[i32; 3]>> =
                Default::default();
            for pos in &report.clipped {
                let owner = (pos[0].div_euclid(16),
                             pos[2].div_euclid(16));
                assert_ne!(owner, (0, 0),
                           "seed {seed}: {report:?}");
                neighbours.entry(owner).or_default()
                    .push(*pos);
            }
            let mut reassembled = Vec::new();
            for ((cx, cz), subset) in &neighbours {
                let hand = BlueIceStampReport {
                    placed: true,
                    cells: subset.clone(),
                    ..Default::default()
                };
                let locals =
                    hand.local_stamp_cells(*cx, *cz);
                assert_eq!(locals.len(), subset.len(),
                           "seed {seed}: {subset:?} \
                            does not convert into \
                            chunk ({cx}, {cz})");
                let world: Vec<[i32; 3]> = locals
                    .iter()
                    .map(|&(lx, y, lz)| {
                        assert!((0..16).contains(&lx));
                        assert!((0..16).contains(&lz));
                        [cx * 16 + lx, y, cz * 16 + lz]
                    })
                    .collect();
                assert_eq!(&world, subset);
                reassembled.extend(subset.iter().copied());
            }
            reassembled.sort_unstable();
            assert_eq!(reassembled, report.clipped,
                       "seed {seed}");
            // Replay clipped reversed through the
            // same guard: released, so each cell is
            // emitted exactly once; a second replay
            // is all already-blue.
            let mut replay_cells = report.clipped.clone();
            replay_cells.reverse();
            let replay = BlueIceOutcome {
                placed: true,
                cells: replay_cells,
            };
            let replayed = guard.filter_new_report(&replay);
            assert_eq!(replayed.cells, report.clipped,
                       "seed {seed}");
            assert!(replayed.already_blue.is_empty());
            assert!(replayed.protected.is_empty());
            assert!(replayed.clipped.is_empty());
            let again = guard.filter_new_report(&replay);
            assert!(again.cells.is_empty(),
                    "seed {seed}: {again:?}");
            assert_eq!(again.already_blue, report.clipped,
                       "seed {seed}");
            saw_clipped |= !report.clipped.is_empty();
        }
        assert!(saw_clipped, "border growth never clipped");
    }

    #[test]
    fn border_partition_edges_exact_for_negative_chunk() {
        // Exact edge ownership for chunk (-1, -1)
        // (x/z -16..=-1), the negative-coordinate
        // mirror of the corner test above: the four
        // edge columns and both y bounds belong to
        // the home chunk; one step past any edge
        // (x 0 / -17, z 0 / -17, diagonal, y outside
        // MIN_Y..=MAX_Y) does not convert, and the
        // accepted/rejected split of the stamp
        // bucket is disjoint and exhaustive whatever
        // order the cells were written in. This is
        // the partition a replay must apply per
        // neighbour chunk; production conversion is
        // `local_stamp_cells` only.
        let (lo, hi) = (crate::worldgen::MIN_Y,
                        crate::worldgen::MAX_Y);
        let inside = vec![
            [-16, 62, -16], [-16, hi, -1],
            [-1, lo, -16], [-1, 62, -1],
        ];
        let outside = vec![
            [-17, 62, -1], [-8, lo - 1, -8],
            [-8, hi + 1, -8], [-1, 62, -17],
            [-1, 62, 0], [0, 62, -1], [0, 62, 0],
        ];
        // Written shuffled, with duplicates.
        let mut cells = outside.clone();
        cells.extend(inside.iter().copied());
        cells.reverse();
        cells.push([-1, 62, -1]);
        cells.push([0, 62, 0]);
        let outcome =
            BlueIceOutcome { placed: true, cells };
        let mut guard = BlueIceStampGuard::new();
        let report = guard.filter_new_report(&outcome);
        assert!(report.already_blue.is_empty());
        assert!(report.protected.is_empty());
        assert!(report.clipped.is_empty());
        let mut all = inside.clone();
        all.extend(outside.iter().copied());
        all.sort_unstable();
        assert_eq!(report.cells, all);
        assert_eq!(report.local_stamp_cells(-1, -1),
                   vec![(0, 62, 0), (0, hi, 15),
                        (15, lo, 0), (15, 62, 15)]);
        // Rejected = stamp bucket minus accepted
        // world cells: exactly the outside set, so
        // accepted and rejected partition the
        // bucket with no overlap and no loss.
        let accepted: Vec<[i32; 3]> = report
            .local_stamp_cells(-1, -1)
            .iter()
            .map(|&(lx, y, lz)| [lx - 16, y, lz - 16])
            .collect();
        let mut inside_sorted = inside.clone();
        inside_sorted.sort_unstable();
        assert_eq!(accepted, inside_sorted);
        let rejected: Vec<[i32; 3]> = report
            .cells
            .iter()
            .copied()
            .filter(|pos| !accepted.contains(pos))
            .collect();
        let mut outside_sorted = outside.clone();
        outside_sorted.sort_unstable();
        assert_eq!(rejected, outside_sorted);
        assert_eq!(accepted.len() + rejected.len(),
                   report.cells.len());
        // Each rejected cell belongs to exactly one
        // other chunk or is out of world y: the
        // x/z owners are never (-1, -1) at an
        // in-world y.
        for pos in &rejected {
            let owner = (pos[0].div_euclid(16),
                         pos[2].div_euclid(16));
            assert!(owner != (-1, -1)
                    || !(lo..=hi).contains(&pos[1]),
                    "{pos:?} rejected but home-owned");
        }
    }

    #[test]
    fn snow_settles_on_blue_ice_only_after_stamp() {
        // Snow-on-blue-ice ordering contract, pinned
        // at the module-API level only: stamp this
        // module's in-chunk report first, THEN run
        // `snow_freeze::freeze_top_layer` (the order
        // `Gen::generate` uses: `place_blue_ice`
        // before `freeze_top_layer`). The snow layer
        // lands directly above the highest stamped
        // blue cell of the origin column and leaves
        // that cell blue ice; before the freeze call
        // the cell above it is still air, so the
        // snow is the freeze pass's doing, not
        // pre-existing terrain the blob spared
        // (that direction is pinned by
        // `in_chunk_report_protects_snow_cap_origin`).
        // Scope, honestly: this composes the two
        // public APIs in caller order; it does not
        // prove the shared caller keeps that order,
        // models no biome gate (snowy plains only
        // isolates snow support on blue ice; the
        // production frozen-ocean gate is the
        // caller's), and claims nothing about BDS
        // attempt density or stream.
        fn short(
            chunk: &crate::worldgen::ChunkData,
            lx: i32,
            y: i32,
            lz: i32,
        ) -> String {
            crate::registry::registry()
                .by_hash
                .get(&chunk.block_at(lx, y, lz))
                .map(|(name, _)| {
                    name.rsplit(':')
                        .next()
                        .unwrap_or(name)
                        .to_owned()
                })
                .unwrap_or_else(|| "air".to_owned())
        }
        let rt = |name: &str| {
            crate::registry::registry()
                .runtime_id(name, &[])
        };
        // Origin (8, 62, 8), packed seeding neighbour
        // east, water at/below y=62, air above: the
        // `seeded_ocean` shape shifted in-chunk.
        let classify = |x: i32, y: i32, z: i32| {
            if (x, y, z) == (9, 62, 8) {
                BlueIceBlock::PackedIce
            } else if y <= 62 {
                BlueIceBlock::Water
            } else {
                BlueIceBlock::Air
            }
        };
        let mut guard = BlueIceStampGuard::new();
        guard.claim_stamped_cells(
            [([9, 62, 8], "minecraft:packed_ice")]);
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report =
            blue_ice_stamp_report_in_chunk_overworld(
                [8, 62, 8], 0, 0, &mut rng, &mut guard,
                classify);
        assert!(report.placed, "{report:?}");
        assert!(report.cells.contains(&[8, 62, 8]),
                "{report:?}");
        let top = report
            .cells
            .iter()
            .filter(|c| c[0] == 8 && c[2] == 8)
            .map(|c| c[1])
            .max()
            .expect("origin column stamped");
        // Stamp exactly as the production caller
        // does: checked locals, blue ice runtime id.
        let mut chunk = crate::worldgen::ChunkData {
            cx: 0,
            cz: 0,
            seed: 42,
            blocks: Vec::new(),
            heights: [63; 256],
            biomes: [crate::worldgen::BIOME_SNOWY_PLAINS;
                     256],
            cave_quarts: Box::new([None; 1536]),
            top_y: 62,
        };
        chunk.set_block(
            9, 62, 8, rt("minecraft:packed_ice"));
        for (lx, y, lz) in
            report.local_stamp_cells(0, 0)
        {
            chunk.set_block(
                lx, y, lz, rt("minecraft:blue_ice"));
        }
        assert_eq!(short(&chunk, 8, top, 8), "blue_ice");
        assert_eq!(short(&chunk, 8, top + 1, 8), "air");
        // Freeze last: snow settles ON the blue ice.
        crate::live48::snow_freeze::freeze_top_layer(
            &mut chunk);
        assert_eq!(short(&chunk, 8, top, 8), "blue_ice");
        assert_eq!(
            short(&chunk, 8, top + 1, 8), "snow_layer");
    }

    #[test]
    fn freeze_first_snow_and_already_blue_survive_blue_stamp() {
        // Reverse-order guard pin (the test above is
        // stamp-then-freeze, production order): if
        // `freeze_top_layer` has ALREADY run — a
        // replay, a reordered caller, freeze output
        // claimed into the guard by name exactly as
        // `Gen::place_blue_ice` claims the assembled
        // neighbourhood — its snow layers and any
        // pre-existing blue ice inside the blob's
        // growth reach must survive the blue stamp
        // untouched. Snow is protected `Other` at
        // every position, already-blue is never
        // re-emitted, and a second freeze afterwards
        // neither stacks snow on the surviving layer
        // nor converts the blue under it. (Freeze snow
        // at the origin itself is likewise protected,
        // pinned by
        // `origin_and_non_origin_snow_protected`; it
        // is not exercised here.)
        fn short(
            chunk: &crate::worldgen::ChunkData,
            lx: i32,
            y: i32,
            lz: i32,
        ) -> String {
            crate::registry::registry()
                .by_hash
                .get(&chunk.block_at(lx, y, lz))
                .map(|(name, _)| {
                    name.rsplit(':')
                        .next()
                        .unwrap_or(name)
                        .to_owned()
                })
                .unwrap_or_else(|| "air".to_owned())
        }
        let rt = |name: &str| {
            crate::registry::registry()
                .runtime_id(name, &[])
        };
        let mut chunk = crate::worldgen::ChunkData {
            cx: 0,
            cz: 0,
            seed: 42,
            blocks: Vec::new(),
            heights: [63; 256],
            biomes: [crate::worldgen::BIOME_SNOWY_PLAINS;
                     256],
            cave_quarts: Box::new([None; 1536]),
            top_y: 62,
        };
        // Stone support east (freeze snows on it at
        // the origin's y, inside growth reach),
        // pre-existing blue ice west, packed-ice
        // seeding neighbour beside the origin.
        chunk.set_block(10, 61, 8, rt("minecraft:stone"));
        chunk.set_block(
            6, 62, 8, rt("minecraft:blue_ice"));
        chunk.set_block(
            9, 62, 8, rt("minecraft:packed_ice"));
        // Freeze FIRST: snow layer east at y=62,
        // snow on the blue ice west, packed ice
        // stays bare (cannot-support-snow-layer).
        crate::live48::snow_freeze::freeze_top_layer(
            &mut chunk);
        assert_eq!(short(&chunk, 10, 62, 8), "snow_layer");
        assert_eq!(short(&chunk, 6, 62, 8), "blue_ice");
        assert_eq!(short(&chunk, 6, 63, 8), "snow_layer");
        assert_eq!(short(&chunk, 9, 62, 8), "packed_ice");
        assert_eq!(short(&chunk, 9, 63, 8), "air");
        // Claim the freeze output + seeding neighbour
        // by name, production claim path and forms.
        let mut guard = BlueIceStampGuard::new();
        assert_eq!(guard.claim_stamped_cells([
            ([10, 62, 8], "snow_layer"),
            ([6, 62, 8], "blue_ice"),
            ([6, 63, 8], "snow_layer"),
            ([9, 62, 8], "packed_ice"),
        ]), 4);
        assert_eq!(guard.block_at(10, 62, 8),
                   Some(BlueIceBlock::Other));
        assert_eq!(guard.block_at(6, 62, 8),
                   Some(BlueIceBlock::BlueIce));
        assert!(guard.is_stamped_blue([6, 62, 8]));
        assert!(!guard.is_stamped_blue([10, 62, 8]));
        // Guarded attempt at (8, 62, 8) over water:
        // placed and fresh at the origin, but the
        // snow / already-blue cells are in NO bucket
        // — Horizon never writes non-origin `Other`
        // or blue ice, so protection here is
        // absence from the stamp, not a suppression
        // entry — and never reach the stamp loop.
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report =
            blue_ice_stamp_report_in_chunk_overworld(
                [8, 62, 8], 0, 0, &mut rng, &mut guard,
                |_: i32, y: i32, _: i32| {
                    if y <= 62 {
                        BlueIceBlock::Water
                    } else {
                        BlueIceBlock::Air
                    }
                });
        assert!(report.placed, "{report:?}");
        assert!(report.cells.contains(&[8, 62, 8]),
                "{report:?}");
        for pos in [[10, 62, 8], [6, 62, 8], [6, 63, 8]] {
            assert!(!report.cells.contains(&pos),
                    "{pos:?}: {report:?}");
            assert!(!report.already_blue.contains(&pos),
                    "{pos:?}: {report:?}");
            assert!(!report.protected.contains(&pos),
                    "{pos:?}: {report:?}");
            assert!(!report.clipped.contains(&pos),
                    "{pos:?}: {report:?}");
            assert!(!report.local_stamp_cells(0, 0)
                .contains(&(pos[0], pos[1], pos[2])),
                    "{pos:?}: {report:?}");
        }
        assert!(report.already_blue.is_empty(),
                "{report:?}");
        assert!(report.protected.is_empty(),
                "{report:?}");
        assert!(report.clipped.is_empty(), "{report:?}");
        // Ledger: snow still protected `Other`, the
        // pre-existing blue still claimed blue, the
        // fresh origin claimed by the report.
        assert_eq!(guard.block_at(10, 62, 8),
                   Some(BlueIceBlock::Other));
        assert!(!guard.is_stamped_blue([10, 62, 8]));
        assert!(guard.is_stamped_blue([6, 62, 8]));
        assert!(guard.is_stamped_blue([8, 62, 8]));
        // Partition level: a hypothetical write onto
        // the freeze output withholds as protected
        // (snow) / already-blue, never fresh.
        let preview = guard.preview_new(&BlueIceOutcome {
            placed: true,
            cells: vec![[10, 62, 8], [6, 62, 8],
                        [6, 63, 8]],
        });
        assert!(preview.cells.is_empty(), "{preview:?}");
        assert_eq!(preview.protected,
                   vec![[6, 63, 8], [10, 62, 8]]);
        assert_eq!(preview.already_blue, vec![[6, 62, 8]]);
        // Stamp exactly as the production caller
        // does; freeze output survives in the chunk.
        let top = report
            .cells
            .iter()
            .filter(|c| c[0] == 8 && c[2] == 8)
            .map(|c| c[1])
            .max()
            .expect("origin column stamped");
        for (lx, y, lz) in
            report.local_stamp_cells(0, 0)
        {
            chunk.set_block(
                lx, y, lz, rt("minecraft:blue_ice"));
        }
        assert_eq!(short(&chunk, 8, 62, 8), "blue_ice");
        assert_eq!(short(&chunk, 10, 62, 8), "snow_layer");
        assert_eq!(short(&chunk, 6, 62, 8), "blue_ice");
        assert_eq!(short(&chunk, 6, 63, 8), "snow_layer");
        // Freeze again (production freeze, after the
        // stamp): snow settles on the fresh blob,
        // the surviving layers neither stack nor
        // convert, and the blue under snow stays
        // blue ice, never plain ice.
        crate::live48::snow_freeze::freeze_top_layer(
            &mut chunk);
        assert_eq!(short(&chunk, 8, top, 8), "blue_ice");
        assert_eq!(
            short(&chunk, 8, top + 1, 8), "snow_layer");
        assert_eq!(short(&chunk, 10, 62, 8), "snow_layer");
        assert_eq!(short(&chunk, 10, 63, 8), "air");
        assert_eq!(short(&chunk, 6, 62, 8), "blue_ice");
        assert_eq!(short(&chunk, 6, 63, 8), "snow_layer");
        assert_eq!(short(&chunk, 6, 64, 8), "air");
    }

    #[test]
    fn freeze_first_already_blue_origin_with_snow_cap_withheld() {
        // Freeze-order x already-blue at the ORIGIN
        // (the freeze-first pin above has its blue
        // cell west, non-origin; the already-blue
        // origin pins run without a freeze pass):
        // `freeze_top_layer` has already run over a
        // pre-existing blue-ice origin and settled
        // snow on it. Claiming that freeze output
        // by short name, exactly as production
        // claims the assembled neighbourhood, the
        // guarded attempt at that origin must with-
        // hold Horizon's unconditional origin write
        // as `already_blue` exactly once -- never
        // fresh, never protected/clipped/deferred,
        // never in the stamp locals -- and the snow
        // cap above it must appear in no bucket and
        // survive stamp + a second freeze (no stack,
        // no conversion of the blue under it).
        fn short(
            chunk: &crate::worldgen::ChunkData,
            lx: i32,
            y: i32,
            lz: i32,
        ) -> String {
            crate::registry::registry()
                .by_hash
                .get(&chunk.block_at(lx, y, lz))
                .map(|(name, _)| {
                    name.rsplit(':')
                        .next()
                        .unwrap_or(name)
                        .to_owned()
                })
                .unwrap_or_else(|| "air".to_owned())
        }
        let rt = |name: &str| {
            crate::registry::registry()
                .runtime_id(name, &[])
        };
        let mut chunk = crate::worldgen::ChunkData {
            cx: 0,
            cz: 0,
            seed: 42,
            blocks: Vec::new(),
            heights: [63; 256],
            biomes: [crate::worldgen::BIOME_SNOWY_PLAINS;
                     256],
            cave_quarts: Box::new([None; 1536]),
            top_y: 62,
        };
        // Already-blue origin, packed seeding
        // neighbour east; freeze FIRST settles snow
        // on the blue origin, packed stays bare.
        chunk.set_block(
            8, 62, 8, rt("minecraft:blue_ice"));
        chunk.set_block(
            9, 62, 8, rt("minecraft:packed_ice"));
        crate::live48::snow_freeze::freeze_top_layer(
            &mut chunk);
        assert_eq!(short(&chunk, 8, 62, 8), "blue_ice");
        assert_eq!(short(&chunk, 8, 63, 8), "snow_layer");
        assert_eq!(short(&chunk, 9, 63, 8), "air");
        // Claim the freeze output + seeding neighbour
        // by short name (production claim forms).
        let mut guard = BlueIceStampGuard::new();
        assert_eq!(guard.claim_stamped_cells([
            ([8, 62, 8], "blue_ice"),
            ([8, 63, 8], "snow_layer"),
            ([9, 62, 8], "packed_ice"),
        ]), 3);
        assert!(guard.is_stamped_blue([8, 62, 8]));
        assert_eq!(guard.block_at(8, 63, 8),
                   Some(BlueIceBlock::Other));
        assert!(!guard.is_stamped_blue([8, 63, 8]));
        let mut rng =
            horizon_core::random::LegacyRandom::new(42);
        let report =
            blue_ice_stamp_report_in_chunk_overworld(
                [8, 62, 8], 0, 0, &mut rng, &mut guard,
                |_: i32, y: i32, _: i32| {
                    if y <= 62 {
                        BlueIceBlock::Water
                    } else {
                        BlueIceBlock::Air
                    }
                });
        assert!(report.placed, "{report:?}");
        // Origin withheld as already-blue exactly
        // once; snow cap in no bucket at all.
        assert_eq!(report.already_blue, vec![[8, 62, 8]],
                   "{report:?}");
        assert!(!report.cells.contains(&[8, 62, 8]),
                "{report:?}");
        assert!(report.protected.is_empty(), "{report:?}");
        assert!(report.clipped.is_empty(), "{report:?}");
        assert!(report.deferred.is_empty(), "{report:?}");
        for pos in [[8, 62, 8], [8, 63, 8]] {
            assert!(!report.cells.contains(&pos),
                    "{pos:?}: {report:?}");
            assert!(!report.local_stamp_cells(0, 0)
                .contains(&(pos[0], pos[1], pos[2])),
                    "{pos:?}: {report:?}");
        }
        assert!(!report.protected.contains(&[8, 63, 8]),
                "{report:?}");
        assert!(!report.already_blue.contains(&[8, 63, 8]),
                "{report:?}");
        // Ledger unchanged for origin + cap: the
        // attempt neither re-claimed the origin as
        // its own stamp nor stamped the snow.
        assert!(guard.is_stamped_blue([8, 62, 8]));
        assert_eq!(guard.block_at(8, 62, 8),
                   Some(BlueIceBlock::BlueIce));
        assert_eq!(guard.block_at(8, 63, 8),
                   Some(BlueIceBlock::Other));
        assert!(!guard.is_stamped_blue([8, 63, 8]));
        // Stamp exactly as production does, then
        // freeze again: blue origin and its snow cap
        // survive both, and the cell above the cap
        // is whatever growth left there -- the
        // second freeze neither stacks on the cap
        // nor converts the blue under it.
        for (lx, y, lz) in
            report.local_stamp_cells(0, 0)
        {
            chunk.set_block(
                lx, y, lz, rt("minecraft:blue_ice"));
        }
        assert_eq!(short(&chunk, 8, 62, 8), "blue_ice");
        assert_eq!(short(&chunk, 8, 63, 8), "snow_layer");
        let above_cap = short(&chunk, 8, 64, 8);
        crate::live48::snow_freeze::freeze_top_layer(
            &mut chunk);
        assert_eq!(short(&chunk, 8, 62, 8), "blue_ice");
        assert_eq!(short(&chunk, 8, 63, 8), "snow_layer");
        assert_eq!(short(&chunk, 8, 64, 8), above_cap);
    }

    #[test]
    fn freeze_first_already_blue_origin_snow_cap_seed_and_claim_form_sweep() {
        // Sweep extension of
        // `freeze_first_already_blue_origin_with_
        // snow_cap_withheld` (one seed, short claim
        // names, no counts/replay): freeze FIRST
        // over an already-blue origin at every
        // seed and claim spelling below -- short,
        // `minecraft:`-prefixed, and stateful snow
        // layer -- and the origin write must still
        // withhold as `already_blue` exactly once
        // (counts included), the freeze snow cap
        // above it in no bucket and never in the
        // stamp locals, on the first attempt AND
        // on a same-guard replay with a fresh
        // same-seed stream. Stamp + second freeze
        // leave blue origin and cap untouched: no
        // stack on the cap, no conversion under it.
        fn short(
            chunk: &crate::worldgen::ChunkData,
            lx: i32,
            y: i32,
            lz: i32,
        ) -> String {
            crate::registry::registry()
                .by_hash
                .get(&chunk.block_at(lx, y, lz))
                .map(|(name, _)| {
                    name.rsplit(':')
                        .next()
                        .unwrap_or(name)
                        .to_owned()
                })
                .unwrap_or_else(|| "air".to_owned())
        }
        let rt = |name: &str| {
            crate::registry::registry()
                .runtime_id(name, &[])
        };
        for (blue_name, snow_name, packed_name) in [
            ("blue_ice", "snow_layer", "packed_ice"),
            ("minecraft:blue_ice",
             "minecraft:snow_layer",
             "minecraft:packed_ice"),
            ("minecraft:blue_ice",
             "snow_layer[height=0]",
             "packed_ice"),
        ] {
            for seed in [-7i64, 0, 1, 42, 12_345] {
                let mut chunk =
                    crate::worldgen::ChunkData {
                        cx: 0,
                        cz: 0,
                        seed: 42,
                        blocks: Vec::new(),
                        heights: [63; 256],
                        biomes: [crate::worldgen::
                            BIOME_SNOWY_PLAINS; 256],
                        cave_quarts:
                            Box::new([None; 1536]),
                        top_y: 62,
                    };
                chunk.set_block(
                    8, 62, 8,
                    rt("minecraft:blue_ice"));
                chunk.set_block(
                    9, 62, 8,
                    rt("minecraft:packed_ice"));
                // Freeze FIRST: snow cap settles on
                // the already-blue origin.
                crate::live48::snow_freeze::
                    freeze_top_layer(&mut chunk);
                assert_eq!(short(&chunk, 8, 62, 8),
                           "blue_ice",
                           "seed {seed} {snow_name}");
                assert_eq!(short(&chunk, 8, 63, 8),
                           "snow_layer",
                           "seed {seed} {snow_name}");
                let mut guard =
                    BlueIceStampGuard::new();
                assert_eq!(
                    guard.claim_stamped_cells([
                        ([8, 62, 8], blue_name),
                        ([8, 63, 8], snow_name),
                        ([9, 62, 8], packed_name),
                    ]),
                    3,
                    "seed {seed} {snow_name}");
                assert!(guard
                    .is_stamped_blue([8, 62, 8]));
                assert_eq!(
                    guard.block_at(8, 63, 8),
                    Some(BlueIceBlock::Other),
                    "seed {seed} {snow_name}");
                // First attempt + same-guard replay:
                // origin withheld exactly once, cap
                // bucketed nowhere, either time.
                for replay in [false, true] {
                    let mut rng = horizon_core::
                        random::LegacyRandom::new(seed);
                    let report =
                        blue_ice_stamp_report_in_chunk_overworld(
                            [8, 62, 8], 0, 0,
                            &mut rng, &mut guard,
                            |_: i32, y: i32, _: i32| {
                                if y <= 62 {
                                    BlueIceBlock::Water
                                } else {
                                    BlueIceBlock::Air
                                }
                            });
                    assert!(report.placed,
                            "seed {seed} replay \
                             {replay}: {report:?}");
                    assert_eq!(
                        report.already_blue.iter()
                            .filter(|pos| {
                                **pos == [8, 62, 8]
                            })
                            .count(),
                        1,
                        "seed {seed} replay {replay}: \
                         {report:?}");
                    assert!(report.protected.is_empty()
                            && report.clipped.is_empty()
                            && report.deferred.is_empty(),
                            "seed {seed} replay \
                             {replay}: {report:?}");
                    for pos in [[8, 62, 8], [8, 63, 8]] {
                        assert!(!report.cells
                                    .contains(&pos),
                                "{pos:?} seed {seed} \
                                 replay {replay}");
                        assert!(!report
                            .local_stamp_cells(0, 0)
                            .contains(&(
                                pos[0], pos[1], pos[2])),
                            "{pos:?} seed {seed} \
                             replay {replay}");
                    }
                    assert!(!report.already_blue
                                .contains(&[8, 63, 8]),
                            "cap seed {seed} replay \
                             {replay}: {report:?}");
                    let counts = report.counts();
                    assert!(counts.placed);
                    assert_eq!(counts.cells,
                               report.cells.len());
                    assert_eq!(counts.already_blue,
                               report.already_blue.len());
                    assert_eq!(counts.protected, 0);
                    assert_eq!(counts.clipped, 0);
                    assert_eq!(counts.deferred, 0);
                    assert_eq!(
                        counts.attempted_cells(),
                        counts.cells
                            + counts.already_blue,
                        "seed {seed} replay {replay}");
                    assert_eq!(
                        report.local_stamp_cells(0, 0)
                            .len(),
                        report.cells.len(),
                        "seed {seed} replay {replay}");
                    if !replay {
                        // No prior stamp: the origin
                        // is the only already-blue.
                        assert_eq!(report.already_blue,
                                   vec![[8, 62, 8]],
                                   "seed {seed}: \
                                    {report:?}");
                        for (lx, y, lz) in report
                            .local_stamp_cells(0, 0)
                        {
                            chunk.set_block(
                                lx, y, lz,
                                rt("minecraft:blue_ice"));
                        }
                    }
                }
                // Ledger + chunk after stamp, replay
                // and a second freeze: origin blue,
                // cap snow, neither re-claimed as a
                // fresh stamp nor converted/stacked.
                assert!(guard
                    .is_stamped_blue([8, 62, 8]));
                assert_eq!(
                    guard.block_at(8, 63, 8),
                    Some(BlueIceBlock::Other));
                assert!(!guard
                    .is_stamped_blue([8, 63, 8]));
                assert_eq!(short(&chunk, 8, 62, 8),
                           "blue_ice", "seed {seed}");
                assert_eq!(short(&chunk, 8, 63, 8),
                           "snow_layer", "seed {seed}");
                let above_cap = short(&chunk, 8, 64, 8);
                crate::live48::snow_freeze::
                    freeze_top_layer(&mut chunk);
                assert_eq!(short(&chunk, 8, 62, 8),
                           "blue_ice", "seed {seed}");
                assert_eq!(short(&chunk, 8, 63, 8),
                           "snow_layer", "seed {seed}");
                assert_eq!(short(&chunk, 8, 64, 8),
                           above_cap, "seed {seed}");
            }
        }
    }

    #[test]
    fn freeze_ice_converts_but_snow_and_blue_do_not() {
        // Ordering asymmetry, guard level: freeze
        // output claimed by name is protected only
        // where it is snow (`Other`) or already
        // blue. Plain `ice` — what freeze makes of
        // surface water — is in Horizon's replaceable
        // set, so a freeze-first surface can still
        // convert to blue ice; that is exactly why
        // production order (blue before freeze)
        // matters, and no guard rule may quietly
        // start protecting ice too. West cell claimed
        // by name, packed seeding neighbour east,
        // water origin, seed sweep through the
        // guarded report (raw replaceable set is
        // pinned by
        // `growth_replaceable_set_is_exactly_air_water_ice_packed`).
        for (name, convertible) in [
            ("minecraft:ice", true),
            ("snow_layer", false),
            ("blue_ice", false),
        ] {
            let mut wrote = false;
            for seed in 0..100 {
                let mut guard = BlueIceStampGuard::new();
                assert_eq!(guard.claim_stamped_cells([
                    ([-1, 62, 0], name),
                    ([1, 62, 0], "minecraft:packed_ice"),
                ]), 2, "{name}");
                let mut rng = horizon_core::random::
                    LegacyRandom::new(seed);
                let report =
                    blue_ice_stamp_report_overworld(
                        [0, 62, 0], &mut rng, &mut guard,
                        |x: i32, y: i32, z: i32| {
                            if (x, y, z) == (0, 62, 0) {
                                BlueIceBlock::Water
                            } else {
                                BlueIceBlock::Other
                            }
                        });
                assert!(report.placed,
                        "{name} seed {seed}: {report:?}");
                assert!(report.cells.contains(&[0, 62, 0]),
                        "{name} seed {seed}: {report:?}");
                // Non-origin snow / blue are never
                // written, so no suppression bucket
                // holds the west cell either; ice is
                // fresh-or-absent, never protected.
                assert!(report.already_blue.is_empty(),
                        "{name} seed {seed}: {report:?}");
                assert!(report.protected.is_empty(),
                        "{name} seed {seed}: {report:?}");
                assert!(report.clipped.is_empty(),
                        "{name} seed {seed}: {report:?}");
                let west_fresh =
                    report.cells.contains(&[-1, 62, 0]);
                wrote |= west_fresh;
                assert_eq!(
                    guard.is_stamped_blue([-1, 62, 0]),
                    name == "blue_ice" || west_fresh,
                    "{name} seed {seed}: {report:?}");
                if name == "snow_layer" {
                    assert_eq!(guard.block_at(-1, 62, 0),
                               Some(BlueIceBlock::Other),
                               "seed {seed}");
                }
            }
            assert_eq!(wrote, convertible,
                       "{name} convertible={convertible}");
        }
    }

    #[test]
    fn growth_invariant_under_already_blue_and_freeze_terrain_guard() {
        // Growth x already-blue x freeze terrain, guard
        // level, same-seed coupled. The raw pin
        // (`growth_distribution_invariant_under_already_
        // blue_and_freeze_terrain`) swaps one west cell
        // among four classifications and records bounds
        // only; the guard freeze pin
        // (`freeze_ice_converts_but_snow_and_blue_do_not`)
        // sweeps three names independently. Neither pins
        // that claiming freeze output / already-blue by
        // NAME (short, prefixed, stateful snow) leaves
        // the whole growth stream -- bounds AND values
        // AND final RNG state -- and every other cell
        // invariant per seed, changing only the west
        // cell's conversion. West claimed by name, packed
        // seeding neighbour east claimed, water origin,
        // `Other` elsewhere: only origin/east/west can
        // ever write. Convertible terrains (air, water,
        // freeze `ice`, packed) convert west on exactly
        // the reference (air) seeds; already-blue and
        // freeze snow/frosted never write and land in no
        // suppression bucket (non-origin writes never
        // happen there), and the guard ledger ends blue
        // exactly where blue already was or fresh growth
        // landed.
        const SEEDS: i64 = 64;
        let terrains: [(&str, BlueIceBlock, bool); 15] = [
            ("air", BlueIceBlock::Air, true),
            ("minecraft:air", BlueIceBlock::Air, true),
            ("water", BlueIceBlock::Water, true),
            ("minecraft:flowing_water",
             BlueIceBlock::Water, true),
            ("ice", BlueIceBlock::Ice, true),
            ("minecraft:ice", BlueIceBlock::Ice, true),
            ("packed_ice", BlueIceBlock::PackedIce, true),
            ("minecraft:packed_ice",
             BlueIceBlock::PackedIce, true),
            ("blue_ice", BlueIceBlock::BlueIce, false),
            ("minecraft:blue_ice",
             BlueIceBlock::BlueIce, false),
            ("snow_layer", BlueIceBlock::Other, false),
            ("minecraft:snow_layer[height=0,covered_bit=0]",
             BlueIceBlock::Other, false),
            ("minecraft:snow_block",
             BlueIceBlock::Other, false),
            ("minecraft:powder_snow",
             BlueIceBlock::Other, false),
            ("minecraft:frosted_ice",
             BlueIceBlock::Other, false),
        ];
        let (mut east_hits, mut west_hits) = (0usize, 0usize);
        for seed in 0..SEEDS {
            // (bounds, values, next, east, west) of the
            // fresh-air reference terrain for this seed.
            let mut reference: Option<(
                Vec<i32>, Vec<i32>, i64, bool, bool,
            )> = None;
            for (name, class, convertible) in terrains {
                let mut guard = BlueIceStampGuard::new();
                assert_eq!(guard.claim_stamped_cells([
                    ([-1, 62, 0], name),
                    ([1, 62, 0], "minecraft:packed_ice"),
                ]), 2, "{name}");
                let mut rng = CountingRandom::wrap(
                    horizon_core::random::LegacyRandom::new(
                        seed));
                let report =
                    blue_ice_stamp_report_overworld(
                        [0, 62, 0], &mut rng, &mut guard,
                        |x: i32, y: i32, z: i32| {
                            if (x, y, z) == (0, 62, 0) {
                                BlueIceBlock::Water
                            } else {
                                BlueIceBlock::Other
                            }
                        });
                assert!(report.placed,
                        "{name} seed {seed}: {report:?}");
                assert!(report.cells.contains(&[0, 62, 0]),
                        "{name} seed {seed}: {report:?}");
                assert!(report.cells.iter().all(|c|
                    *c == [0, 62, 0] || *c == [1, 62, 0]
                        || *c == [-1, 62, 0]),
                    "{name} seed {seed}: {report:?}");
                assert!(report.already_blue.is_empty()
                    && report.protected.is_empty()
                    && report.clipped.is_empty()
                    && report.deferred.is_empty(),
                    "{name} seed {seed}: {report:?}");
                assert_eq!(
                    report.counts().attempted_cells(),
                    report.cells.len(),
                    "{name} seed {seed}: {report:?}");
                assert_eq!(rng.bounds.len(),
                           BLUE_ICE_GROWTH_ATTEMPTS * 6,
                           "{name} seed {seed}");
                assert_eq!(rng.values.len(),
                           rng.bounds.len(),
                           "{name} seed {seed}");
                let east = report.cells.contains(&[1, 62, 0]);
                let west =
                    report.cells.contains(&[-1, 62, 0]);
                assert_eq!(report.cells.len(),
                           1 + east as usize
                               + west as usize,
                           "{name} seed {seed}: {report:?}");
                assert_eq!(
                    guard.is_stamped_blue([-1, 62, 0]),
                    class == BlueIceBlock::BlueIce || west,
                    "{name} seed {seed}");
                assert_eq!(guard.block_at(-1, 62, 0),
                    Some(if west
                        || class == BlueIceBlock::BlueIce {
                        BlueIceBlock::BlueIce
                    } else {
                        class
                    }), "{name} seed {seed}");
                let next = rng.next_long();
                match &reference {
                    None => {
                        east_hits += east as usize;
                        west_hits += west as usize;
                        reference = Some((
                            rng.bounds.clone(),
                            rng.values.clone(), next,
                            east, west));
                    }
                    Some((bounds, values, ref_next,
                          ref_east, ref_west)) => {
                        assert_eq!(&rng.bounds, bounds,
                            "{name} seed {seed}: \
                             attempt bounds drifted");
                        assert_eq!(&rng.values, values,
                            "{name} seed {seed}: \
                             attempt values drifted");
                        assert_eq!(next, *ref_next,
                            "{name} seed {seed}: \
                             RNG state drifted");
                        assert_eq!(east, *ref_east,
                            "{name} seed {seed}: \
                             {report:?}");
                        assert_eq!(west,
                                   convertible && *ref_west,
                            "{name} seed {seed}: \
                             {report:?}");
                    }
                }
            }
        }
        // Both side cells really convert on the
        // reference terrain (~91.6% of seeds each in
        // the raw pin's law), so the invariance above
        // is not vacuous over the origin alone.
        assert!(east_hits > SEEDS as usize / 2,
                "east {east_hits}/{SEEDS}");
        assert!(west_hits > SEEDS as usize / 2,
                "west {west_hits}/{SEEDS}");

        // Already-blue adjacency equivalence: blue at
        // west feeds growth to the air probe at -2
        // (its only blue neighbour), freeze snow at
        // west blocks that chain, and landed blue --
        // blue that survived a release -- must grow
        // EXACTLY like claimed blue (same cells in
        // order, same stream) whatever freeze terrain
        // its iceberg entry diverged to: snow/frosted
        // `Other`, freeze `Ice`, seeding `PackedIce`,
        // or pre-freeze `Water`/`Air` (every non-blue
        // classification). A replaceable diverged
        // entry must neither re-emit west fresh
        // (re-arming stamped/prior) nor lose the
        // probe chain; a protected `Other` entry
        // must not block it. Regression:
        // `preview_new` withheld landed blue as
        // already-blue while classify/`block_at` read
        // the diverged entry, stripping its adjacency.
        let mut probe_hits = 0usize;
        for seed in 0..SEEDS {
            // (cells, bounds, values, next) of the
            // claimed-blue reference for this seed.
            let mut reference: Option<(
                Vec<[i32; 3]>, Vec<i32>, Vec<i32>, i64,
            )> = None;
            for kind in 0..7 {
                let mut guard = BlueIceStampGuard::new();
                // Kinds 2..=6: landed blue whose
                // ledger entry diverged to this
                // freeze / pre-freeze terrain.
                let diverged = (kind >= 2).then(|| [
                    BlueIceBlock::Other,
                    BlueIceBlock::Ice,
                    BlueIceBlock::PackedIce,
                    BlueIceBlock::Water,
                    BlueIceBlock::Air,
                ][kind - 2]);
                match kind {
                    0 => {
                        assert_eq!(
                            guard.claim_stamped_cells([
                                ([-1, 62, 0], "blue_ice"),
                                ([1, 62, 0],
                                 "minecraft:packed_ice"),
                            ]), 2);
                    }
                    1 => {
                        assert_eq!(
                            guard.claim_stamped_cells([
                                ([-1, 62, 0],
                                 "snow_layer"),
                                ([1, 62, 0],
                                 "minecraft:packed_ice"),
                            ]), 2);
                    }
                    _ => {
                        assert_eq!(
                            guard.claim_stamped_cells([
                                ([-1, 62, 0],
                                 "minecraft:packed_ice"),
                                ([1, 62, 0],
                                 "minecraft:packed_ice"),
                            ]), 2);
                        let outcome = BlueIceOutcome {
                            placed: true,
                            cells: vec![[-1, 62, 0]],
                        };
                        assert_eq!(
                            guard.filter_new_report(
                                &outcome).cells,
                            vec![[-1, 62, 0]]);
                        assert_eq!(
                            guard.claim_stamped_cells([
                                ([-1, 62, 0],
                                 "minecraft:blue_ice"),
                            ]), 1);
                        assert_eq!(guard.release_stamped(
                            [[-1, 62, 0]]), 1);
                        assert!(guard.landed_blue
                            .contains(&[-1, 62, 0]),
                            "seed {seed}: not landed");
                        // Freeze terrain over the
                        // landed blue in the ledger:
                        // the entry diverges, the
                        // blue landed.
                        guard.iceberg.insert(
                            [-1, 62, 0],
                            diverged.expect(
                                "landed kind diverges"));
                    }
                }
                assert_eq!(guard.block_at(-1, 62, 0),
                    Some(if kind == 1 {
                        BlueIceBlock::Other
                    } else {
                        BlueIceBlock::BlueIce
                    }), "kind {kind} seed {seed}");
                let mut rng = CountingRandom::wrap(
                    horizon_core::random::LegacyRandom::new(
                        seed));
                let report =
                    blue_ice_stamp_report_overworld(
                        [0, 62, 0], &mut rng, &mut guard,
                        |x: i32, y: i32, z: i32| {
                            match (x, y, z) {
                                (0, 62, 0) =>
                                    BlueIceBlock::Water,
                                (-2, 62, 0) =>
                                    BlueIceBlock::Air,
                                _ => BlueIceBlock::Other,
                            }
                        });
                assert!(report.placed,
                        "kind {kind} seed {seed}: \
                         {report:?}");
                assert!(!report.cells
                            .contains(&[-1, 62, 0]),
                        "kind {kind} seed {seed}: \
                         {report:?}");
                if let Some(diverged) = diverged {
                    // Invariance is adjacency, not
                    // ledger repair: the entry stays
                    // diverged, the mark stays
                    // landed, and west never
                    // re-arms as stamped blue.
                    assert_eq!(guard.iceberg
                        .get(&[-1, 62, 0]),
                        Some(&diverged),
                        "kind {kind} seed {seed}");
                    assert!(guard.landed_blue
                        .contains(&[-1, 62, 0]),
                        "kind {kind} seed {seed}");
                    assert!(!guard.is_stamped_blue(
                        [-1, 62, 0]),
                        "kind {kind} seed {seed}");
                }
                assert!(report.already_blue.is_empty()
                    && report.protected.is_empty()
                    && report.clipped.is_empty(),
                    "kind {kind} seed {seed}: \
                     {report:?}");
                let next = rng.next_long();
                match &reference {
                    None => {
                        probe_hits += report.cells
                            .contains(&[-2, 62, 0])
                            as usize;
                        reference = Some((
                            report.cells.clone(),
                            rng.bounds.clone(),
                            rng.values.clone(), next));
                    }
                    Some((cells, bounds, values,
                          ref_next)) => {
                        assert_eq!(&rng.bounds, bounds,
                            "kind {kind} seed {seed}");
                        assert_eq!(&rng.values, values,
                            "kind {kind} seed {seed}");
                        assert_eq!(next, *ref_next,
                            "kind {kind} seed {seed}");
                        if kind == 1 {
                            // Snow blocks the chain:
                            // reference minus probe.
                            let want: Vec<[i32; 3]> =
                                cells.iter().copied()
                                    .filter(|c|
                                        *c != [-2, 62, 0])
                                    .collect();
                            assert_eq!(report.cells, want,
                                "snow seed {seed}: \
                                 {report:?}");
                        } else {
                            assert_eq!(&report.cells,
                                       cells,
                                "landed kind {kind} \
                                 seed {seed}: \
                                 {report:?}");
                        }
                    }
                }
            }
        }
        // The probe really is reached through blue
        // adjacency on a large share of seeds
        // (~71% by the candidate law), so the
        // equivalence is exercised, not vacuous.
        assert!(probe_hits > SEEDS as usize / 3,
                "probe {probe_hits}/{SEEDS}");
    }

    #[test]
    fn border_cells_are_deferred_not_silently_dropped() {
        // Supervisor defect pin: cross-border cells
        // were clipped + released with no deferral
        // surface. They must now appear in the
        // public `deferred` list (exactly the
        // in-world-y subset of `clipped`), sorted,
        // outside the home chunk, disjoint from the
        // stamp bucket, and still unclaimed in the
        // guard until an integrator stamps them in
        // the owning neighbour chunk. A default /
        // unbounded report defers nothing.
        assert!(BlueIceStampReport::default()
            .deferred
            .is_empty());
        let mut saw_deferred = false;
        for seed in 0..50 {
            let mut guard = BlueIceStampGuard::new();
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    [15, 62, 15], 0, 0, &mut rng,
                    &mut guard, seeded_ocean_at_corner);
            assert!(report.placed, "{report:?}");
            let expect: Vec<[i32; 3]> = report
                .clipped
                .iter()
                .copied()
                .filter(|pos| {
                    (crate::worldgen::MIN_Y
                        ..=crate::worldgen::MAX_Y)
                        .contains(&pos[1])
                })
                .collect();
            assert_eq!(report.deferred, expect,
                       "seed {seed}: {report:?}");
            let mut sorted = report.deferred.clone();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(report.deferred, sorted,
                       "seed {seed}: {report:?}");
            for pos in &report.deferred {
                assert!(!(0..16).contains(&pos[0])
                        || !(0..16).contains(&pos[2]),
                        "seed {seed}: deferred {pos:?} \
                         is home-chunk: {report:?}");
                assert!(!report.cells.contains(pos),
                        "seed {seed}: {report:?}");
                assert!(!guard.is_stamped_blue(*pos),
                        "seed {seed}: deferred {pos:?} \
                         claimed before landing");
            }
            saw_deferred |= !report.deferred.is_empty();
        }
        assert!(saw_deferred,
                "border growth never deferred");
    }

    // --- Attempt-density characterization ---
    // These pin what ONE Horizon attempt yields in
    // this file (origin write + its 200 growth
    // attempts). They deliberately do NOT calibrate
    // attempts-per-chunk / placed-feature density
    // against BDS: that count is the production
    // caller's 0-or-1 origin draw (see module docs),
    // no BDS measurement exists in this tree, and
    // inventing a per-chunk target here would fake
    // the owed density diff. Bounds below are
    // structural (write count, reach box, gate
    // rejection), not fitted vanilla rates.

    #[test]
    fn attempt_density_yield_is_bounded_per_attempt() {
        // Per attempt: at most 1 origin + 200 growth
        // writes, every final cell inside the vendored
        // reach box (dx/dz +-2, dy -5..=4), and yield
        // varies with the stream (not a fixed-size
        // stamp). Aggregate over independent streams
        // stays within attempts * per-attempt bound:
        // no hidden extra attempts inside one call.
        const ATTEMPTS: i64 = 256;
        let mut total_final = 0usize;
        let mut yields = std::collections::HashSet::new();
        for seed in 0..ATTEMPTS {
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let out = blue_ice_cells(
                [0, 62, 0], crate::features::SEA_LEVEL,
                &mut rng, seeded_ocean);
            assert!(out.placed, "seed {seed}: {out:?}");
            assert_eq!(out.cells[0], [0, 62, 0],
                       "seed {seed}: {out:?}");
            assert!(out.cells.len() <= 201,
                    "seed {seed}: {} writes",
                    out.cells.len());
            let fin = out.final_cells();
            assert!(!fin.is_empty() && fin.len() <= 201,
                    "seed {seed}: {fin:?}");
            for cell in &fin {
                assert!(cell[0].abs() <= 2
                        && cell[2].abs() <= 2
                        && (57..=66).contains(&cell[1]),
                        "seed {seed}: {cell:?}");
            }
            total_final += fin.len();
            yields.insert(fin.len());
        }
        assert!(total_final > ATTEMPTS as usize,
                "growth never added a cell: {total_final}");
        assert!(total_final <= ATTEMPTS as usize * 201,
                "aggregate exceeds per-attempt bound: \
                 {total_final}");
        assert!(yields.len() > 1,
                "yield is stream-independent: {yields:?}");
    }

    #[test]
    fn attempt_density_gate_rejection_adds_zero() {
        // A rejected attempt contributes exactly zero
        // density and consumes zero RNG, for every
        // gate (sea level, water, packed neighbour),
        // so caller attempt count x gate pass rate --
        // not a partial blob -- decides density.
        // (Gate fixtures mirror the single-seed tests
        // above; here the invariant is swept.)
        for seed in 0..64 {
            // Above sea_level - 1.
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let out = blue_ice_cells(
                [0, 63, 0], crate::features::SEA_LEVEL,
                &mut rng, seeded_ocean);
            assert!(!out.placed && out.cells.is_empty(),
                    "seed {seed}: {out:?}");
            let mut expect =
                horizon_core::random::LegacyRandom::new(seed);
            assert_eq!(rng.next_long(), expect.next_long(),
                       "seed {seed}");
            // No water at/below origin.
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let out = blue_ice_cells(
                [0, 62, 0], crate::features::SEA_LEVEL,
                &mut rng,
                |x, y, z| {
                    if (x, y, z) == (1, 62, 0) {
                        BlueIceBlock::PackedIce
                    } else {
                        BlueIceBlock::Air
                    }
                });
            assert!(!out.placed && out.cells.is_empty(),
                    "seed {seed}: {out:?}");
            let mut expect =
                horizon_core::random::LegacyRandom::new(seed);
            assert_eq!(rng.next_long(), expect.next_long(),
                       "seed {seed}");
            // Water but no packed-ice neighbour.
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let out = blue_ice_cells(
                [0, 62, 0], crate::features::SEA_LEVEL,
                &mut rng,
                |_x, y, _z| {
                    if y <= 62 {
                        BlueIceBlock::Water
                    } else {
                        BlueIceBlock::Air
                    }
                });
            assert!(!out.placed && out.cells.is_empty(),
                    "seed {seed}: {out:?}");
            let mut expect =
                horizon_core::random::LegacyRandom::new(seed);
            assert_eq!(rng.next_long(), expect.next_long(),
                       "seed {seed}");
        }
    }

    #[test]
    fn attempt_density_interior_stamp_equals_raw_yield() {
        // Interior origin (growth reach wholly inside
        // chunk 0,0): the guarded in-chunk report
        // stamps exactly the raw attempt's final
        // cells -- partition neither inflates nor
        // drops density, and nothing is clipped or
        // deferred. Border density loss is the
        // clipped/deferred buckets' job (pinned
        // above), not a silent shrink here.
        let interior = |x: i32, y: i32, z: i32| {
            if (x, y, z) == (9, 62, 8) {
                BlueIceBlock::PackedIce
            } else if y <= 62 {
                BlueIceBlock::Water
            } else {
                BlueIceBlock::Air
            }
        };
        for seed in 0..64 {
            let mut guard = BlueIceStampGuard::new();
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    [8, 62, 8], 0, 0, &mut rng,
                    &mut guard, interior);
            let mut raw_rng =
                horizon_core::random::LegacyRandom::new(seed);
            let raw = blue_ice_cells(
                [8, 62, 8], crate::features::SEA_LEVEL,
                &mut raw_rng, interior);
            assert!(report.placed && raw.placed,
                    "seed {seed}: {report:?}");
            assert!(report.clipped.is_empty()
                    && report.deferred.is_empty()
                    && report.protected.is_empty()
                    && report.already_blue.is_empty(),
                    "seed {seed}: {report:?}");
            assert_eq!(report.cells, raw.final_cells(),
                       "seed {seed}");
            assert_eq!(
                report.local_stamp_cells(0, 0).len(),
                raw.final_cells().len(),
                "seed {seed}");
            assert_eq!(written_len(&report),
                       raw.final_cells().len(),
                       "seed {seed}");
        }
    }

    #[test]
    fn border_conservative_merge_flip_never_defers() {
        // Conservative merge + `deferred` together at
        // a chunk border. (15,62,16), south of the
        // corner origin (15,62,15) in chunk (0,0),
        // answers Other on its first (seeding-gate
        // neighbour) read and Water on every later
        // read. The packed seeding neighbour must sit
        // EAST of the origin: the gate reads
        // directions Up, North, South, West, East and
        // breaks on the first packed cell, so only
        // then is the south cell's first read really
        // the gate read. The merged Other is returned
        // to Horizon, so the border cell is never a
        // growth candidate: it must land in no bucket
        // at all -- never `deferred`/`clipped` (it was
        // never written), never `protected` (that
        // bucket partitions written cells), never the
        // home stamp -- and the whole report must
        // equal the pure-Other-at-the-border report.
        fn pure(x: i32, y: i32, z: i32) -> BlueIceBlock {
            if (x, y, z) == (15, 62, 16) {
                BlueIceBlock::Other
            } else if (x, y, z) == (16, 62, 15) {
                BlueIceBlock::PackedIce
            } else if y <= 62 {
                BlueIceBlock::Water
            } else {
                BlueIceBlock::Air
            }
        }
        for seed in 0..100 {
            let reads = std::cell::Cell::new(0);
            let neighbour_first =
                |x: i32, y: i32, z: i32| {
                    if (x, y, z) == (15, 62, 16) {
                        let n = reads.get();
                        reads.set(n + 1);
                        if n == 0 {
                            BlueIceBlock::Other
                        } else {
                            BlueIceBlock::Water
                        }
                    } else if (x, y, z) == (16, 62, 15) {
                        BlueIceBlock::PackedIce
                    } else if y <= 62 {
                        BlueIceBlock::Water
                    } else {
                        BlueIceBlock::Air
                    }
                };
            let mut guard = BlueIceStampGuard::new();
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    [15, 62, 15], 0, 0, &mut rng,
                    &mut guard, neighbour_first);
            assert!(report.placed, "seed {seed}: {report:?}");
            assert!(
                !report.protected.contains(&[15, 62, 16])
                    && !report
                        .already_blue
                        .contains(&[15, 62, 16])
                    && !report.cells.contains(&[15, 62, 16])
                    && !report.clipped.contains(&[15, 62, 16])
                    && !report
                        .deferred
                        .contains(&[15, 62, 16]),
                "seed {seed}: border flip bucketed: \
                 {report:?}");
            assert!(
                !guard.is_stamped_blue([15, 62, 16]),
                "seed {seed}: border flip claimed");
            let mut pure_guard = BlueIceStampGuard::new();
            let mut pure_rng =
                horizon_core::random::LegacyRandom::new(seed);
            let pure_report =
                blue_ice_stamp_report_in_chunk_overworld(
                    [15, 62, 15], 0, 0, &mut pure_rng,
                    &mut pure_guard, pure);
            assert_eq!(report, pure_report, "seed {seed}");
        }
    }

    #[test]
    fn deferred_landing_claim_closes_the_loop() {
        // Deferred lifecycle, end to end at the
        // module API: a `deferred` cell is only a
        // promise until the integrator stamps it in
        // its owning neighbour chunk and claims it
        // by name. Before landing it must preview as
        // fresh (twice, claiming nothing -- a preview
        // that claimed would make the landing itself
        // look already-blue); after the landing claim
        // it must be withheld as `already_blue`
        // forever, the guard ledger must hold exactly
        // home stamp + landed deferred (no phantom,
        // no double count), and an integrator retry
        // re-claiming the same landed cells must not
        // grow the ledger. Without the landing claim
        // the double-stamp guard over border cells
        // would be void; with a premature claim the
        // border blob would silently shrink.
        let mut saw_deferred = false;
        for seed in 0..50 {
            let mut guard = BlueIceStampGuard::new();
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    [15, 62, 15], 0, 0, &mut rng,
                    &mut guard, seeded_ocean_at_corner);
            assert!(report.placed, "seed {seed}: {report:?}");
            if report.deferred.is_empty() {
                continue;
            }
            saw_deferred = true;
            let landing = BlueIceOutcome {
                placed: true,
                cells: report.deferred.clone(),
            };
            // Before landing: fresh on every preview,
            // and previewing claims nothing.
            for _ in 0..2 {
                let preview = guard.preview_new(&landing);
                assert_eq!(preview.cells, report.deferred,
                           "seed {seed}: {preview:?}");
                assert!(preview.already_blue.is_empty()
                        && preview.protected.is_empty()
                        && preview.clipped.is_empty()
                        && preview.deferred.is_empty(),
                        "seed {seed}: {preview:?}");
                for pos in &report.deferred {
                    assert!(!guard.is_stamped_blue(*pos),
                            "seed {seed}: preview claimed \
                             deferred {pos:?}");
                }
            }
            assert_eq!(guard.stamped_blue_len(),
                       report.cells.len(),
                       "seed {seed}: {report:?}");
            // Integrator stamps the neighbour chunk
            // and claims exactly the deferred cells.
            assert_eq!(
                guard.claim_stamped_cells(
                    report.deferred.iter().map(|&pos| {
                        (pos, "minecraft:blue_ice")
                    })),
                report.deferred.len(),
                "seed {seed}: {report:?}");
            let ledger =
                report.cells.len() + report.deferred.len();
            assert_eq!(guard.stamped_blue_len(), ledger,
                       "seed {seed}: {report:?}");
            assert_eq!(guard.claimed_len(), ledger,
                       "seed {seed}: {report:?}");
            for pos in &report.deferred {
                assert!(guard.is_stamped_blue(*pos),
                        "seed {seed}: landed {pos:?} \
                         unclaimed");
                assert_eq!(
                    guard.block_at(pos[0], pos[1], pos[2]),
                    Some(BlueIceBlock::BlueIce),
                    "seed {seed}: landed {pos:?}");
            }
            // After landing: never emitted again.
            let after = guard.filter_new_report(&landing);
            assert!(after.placed, "seed {seed}: {after:?}");
            assert!(after.cells.is_empty(),
                    "seed {seed}: {after:?}");
            assert_eq!(after.already_blue, report.deferred,
                       "seed {seed}: {after:?}");
            assert!(after.protected.is_empty()
                    && after.clipped.is_empty()
                    && after.deferred.is_empty(),
                    "seed {seed}: {after:?}");
            // Integrator retry: re-claiming the landed
            // cells is ledger-idempotent and they stay
            // withheld.
            guard.claim_stamped_cells(
                report.deferred.iter().map(|&pos| {
                    (pos, "minecraft:blue_ice")
                }));
            assert_eq!(guard.stamped_blue_len(), ledger,
                       "seed {seed}");
            assert_eq!(guard.claimed_len(), ledger,
                       "seed {seed}");
            let retry = guard.preview_new(&landing);
            assert!(retry.cells.is_empty(),
                    "seed {seed}: {retry:?}");
            assert_eq!(retry.already_blue, report.deferred,
                       "seed {seed}: {retry:?}");
        }
        assert!(saw_deferred,
                "border growth never deferred");
    }

    #[test]
    fn deferred_partial_landing_keeps_remainder_fresh() {
        // Regression: `deferred_landing_claim_closes_
        // the_loop` lands every deferred cell at once,
        // but a corner blob's deferred cells span up
        // to three neighbour chunks, so an integrator
        // necessarily lands them in subsets (one
        // neighbour chunk at a time). Landing a strict
        // subset must withhold exactly that subset as
        // `already_blue` while the unlanded remainder
        // stays fresh -- neither claimed by the
        // partial landing nor by previewing the mixed
        // outcome -- and landing the remainder then
        // closes the ledger at exactly home stamp +
        // all deferred, with no double count.
        let mut saw_partial = false;
        for seed in 0..50 {
            let mut guard = BlueIceStampGuard::new();
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    [15, 62, 15], 0, 0, &mut rng,
                    &mut guard, seeded_ocean_at_corner);
            assert!(report.placed, "seed {seed}: {report:?}");
            if report.deferred.len() < 2 {
                continue;
            }
            saw_partial = true;
            // Land only the first deferred cell, as if
            // only its neighbour chunk was stamped.
            let landed = report.deferred[0];
            let remainder = report.deferred[1..].to_vec();
            assert_eq!(
                guard.claim_stamped_cells(
                    [(landed, "minecraft:blue_ice")]),
                1,
                "seed {seed}: {report:?}");
            assert!(guard.is_stamped_blue(landed),
                    "seed {seed}: {report:?}");
            for pos in &remainder {
                assert!(!guard.is_stamped_blue(*pos),
                        "seed {seed}: partial landing \
                         claimed unlanded {pos:?}");
            }
            assert_eq!(guard.stamped_blue_len(),
                       report.cells.len() + 1,
                       "seed {seed}: {report:?}");
            // Previewing the whole deferred set twice
            // splits landed vs remainder and claims
            // nothing further.
            let whole = BlueIceOutcome {
                placed: true,
                cells: report.deferred.clone(),
            };
            for _ in 0..2 {
                let preview = guard.preview_new(&whole);
                assert_eq!(preview.cells, remainder,
                           "seed {seed}: {preview:?}");
                assert_eq!(preview.already_blue,
                           vec![landed],
                           "seed {seed}: {preview:?}");
                assert!(preview.protected.is_empty()
                        && preview.clipped.is_empty()
                        && preview.deferred.is_empty(),
                        "seed {seed}: {preview:?}");
            }
            assert_eq!(guard.stamped_blue_len(),
                       report.cells.len() + 1,
                       "seed {seed}: preview claimed");
            // Landing the remainder closes the loop:
            // nothing fresh remains and the ledger is
            // exactly home + deferred.
            assert_eq!(
                guard.claim_stamped_cells(
                    remainder.iter().map(|&pos| {
                        (pos, "minecraft:blue_ice")
                    })),
                remainder.len(),
                "seed {seed}: {report:?}");
            let ledger =
                report.cells.len() + report.deferred.len();
            assert_eq!(guard.stamped_blue_len(), ledger,
                       "seed {seed}: {report:?}");
            assert_eq!(guard.claimed_len(), ledger,
                       "seed {seed}: {report:?}");
            let after = guard.preview_new(&whole);
            assert!(after.cells.is_empty(),
                    "seed {seed}: {after:?}");
            assert_eq!(after.already_blue, report.deferred,
                       "seed {seed}: {after:?}");
        }
        assert!(saw_partial,
                "no seed deferred at least two cells");
    }

    #[test]
    fn deferred_landing_respects_neighbour_claims() {
        // Deferred cells are released, so by landing
        // time the owning neighbour chunk may already
        // hold real terrain there: a snow cap claimed
        // over one deferred cell must withhold exactly
        // that cell as `protected` (never stamped over,
        // never misreported already-blue), while a
        // packed-ice claim over another stays
        // convertible and the unclaimed remainder stays
        // fresh. Landing only the previewed fresh cells
        // then closes the ledger at home + landed, with
        // the protected cell claimed-but-not-blue.
        let mut saw_deferred = false;
        for seed in 0..50 {
            let mut guard = BlueIceStampGuard::new();
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    [15, 62, 15], 0, 0, &mut rng,
                    &mut guard, seeded_ocean_at_corner);
            assert!(report.placed, "seed {seed}: {report:?}");
            if report.deferred.len() < 2 {
                continue;
            }
            saw_deferred = true;
            let snow = report.deferred[0];
            let packed = report.deferred[1];
            // Neighbour chunk stamped first: snow cap
            // on one deferred cell, packed ice on the
            // next, nothing claimed on the rest.
            assert_eq!(guard.claim_stamped_cells([
                (snow, "minecraft:snow"),
                (packed, "minecraft:packed_ice"),
            ]), 2, "seed {seed}: {report:?}");
            let whole = BlueIceOutcome {
                placed: true,
                cells: report.deferred.clone(),
            };
            let preview = guard.preview_new(&whole);
            assert_eq!(preview.protected, vec![snow],
                       "seed {seed}: {preview:?}");
            assert_eq!(preview.cells, report.deferred[1..],
                       "seed {seed}: {preview:?}");
            assert!(preview.already_blue.is_empty()
                    && preview.clipped.is_empty()
                    && preview.deferred.is_empty(),
                    "seed {seed}: {preview:?}");
            // Preview claimed nothing: only the home
            // stamp is blue, snow stays protected.
            assert_eq!(guard.stamped_blue_len(),
                       report.cells.len(),
                       "seed {seed}: {report:?}");
            assert!(!guard.is_stamped_blue(snow),
                    "seed {seed}: {report:?}");
            // Land exactly the fresh cells.
            assert_eq!(
                guard.claim_stamped_cells(
                    preview.cells.iter().map(|&pos| {
                        (pos, "minecraft:blue_ice")
                    })),
                preview.cells.len(),
                "seed {seed}: {report:?}");
            assert_eq!(guard.stamped_blue_len(),
                       report.cells.len()
                           + preview.cells.len(),
                       "seed {seed}: {report:?}");
            assert_eq!(guard.claimed_len(),
                       report.cells.len()
                           + report.deferred.len(),
                       "seed {seed}: {report:?}");
            assert_eq!(
                guard.block_at(snow[0], snow[1], snow[2]),
                Some(BlueIceBlock::Other),
                "seed {seed}: snow cap overwritten");
            // Re-preview: landed withheld as
            // already-blue, snow still protected,
            // nothing fresh ever again.
            let after = guard.preview_new(&whole);
            assert!(after.cells.is_empty(),
                    "seed {seed}: {after:?}");
            assert_eq!(after.already_blue, preview.cells,
                       "seed {seed}: {after:?}");
            assert_eq!(after.protected, vec![snow],
                       "seed {seed}: {after:?}");
        }
        assert!(saw_deferred,
                "no seed deferred at least two cells");
    }

    #[test]
    fn deferred_duplicate_landing_batch_first_write_wins() {
        // An integrator merging several neighbour
        // chunks' deferred lists can hand the landing
        // claim the same cell twice in ONE batch --
        // e.g. a corner cell deferred by two home
        // chunks, the second entry carrying the snow
        // name its chunk saw. Within the batch the
        // first entry must stand: duplicates neither
        // inflate the claimed count nor un-stamp the
        // landed blue cell into protected snow. A
        // LATER separate claim is a real later stamp
        // and still overwrites, exactly as stamp
        // order dictates.
        let mut saw_deferred = false;
        for seed in 0..50 {
            let mut guard = BlueIceStampGuard::new();
            let mut rng =
                horizon_core::random::LegacyRandom::new(seed);
            let report =
                blue_ice_stamp_report_in_chunk_overworld(
                    [15, 62, 15], 0, 0, &mut rng,
                    &mut guard, seeded_ocean_at_corner);
            assert!(report.placed, "seed {seed}: {report:?}");
            if report.deferred.is_empty() {
                continue;
            }
            saw_deferred = true;
            // Merged landing batch: every deferred
            // cell as blue ice, then every cell again
            // (reversed) as snow, then the first cell
            // once more as packed ice.
            let mut batch: Vec<([i32; 3], &str)> =
                report.deferred.iter()
                    .map(|&pos| (pos, "minecraft:blue_ice"))
                    .collect();
            batch.extend(report.deferred.iter().rev()
                .map(|&pos| (pos, "minecraft:snow")));
            batch.push(
                (report.deferred[0],
                 "minecraft:packed_ice"));
            assert_eq!(guard.claim_stamped_cells(batch),
                       report.deferred.len(),
                       "seed {seed}: {report:?}");
            let ledger =
                report.cells.len() + report.deferred.len();
            assert_eq!(guard.stamped_blue_len(), ledger,
                       "seed {seed}: {report:?}");
            assert_eq!(guard.claimed_len(), ledger,
                       "seed {seed}: {report:?}");
            for pos in &report.deferred {
                assert!(guard.is_stamped_blue(*pos),
                        "seed {seed}: duplicate landing \
                         entry un-stamped {pos:?}");
                assert_eq!(
                    guard.block_at(pos[0], pos[1], pos[2]),
                    Some(BlueIceBlock::BlueIce),
                    "seed {seed}: {pos:?}");
            }
            let whole = BlueIceOutcome {
                placed: true,
                cells: report.deferred.clone(),
            };
            let after = guard.preview_new(&whole);
            assert!(after.cells.is_empty(),
                    "seed {seed}: {after:?}");
            assert_eq!(after.already_blue, report.deferred,
                       "seed {seed}: {after:?}");
            assert!(after.protected.is_empty(),
                    "seed {seed}: {after:?}");
            // Separate later snow claim over the first
            // landed cell: a real later stamp, so it
            // un-stamps and protects exactly that
            // cell; the rest stay already-blue.
            let first = report.deferred[0];
            assert_eq!(guard.claim_stamped_cells(
                [(first, "minecraft:snow")]), 1,
                "seed {seed}");
            assert!(!guard.is_stamped_blue(first),
                    "seed {seed}");
            assert_eq!(guard.stamped_blue_len(),
                       ledger - 1, "seed {seed}");
            assert_eq!(guard.claimed_len(), ledger,
                       "seed {seed}");
            let after = guard.preview_new(&whole);
            assert!(after.cells.is_empty(),
                    "seed {seed}: {after:?}");
            assert_eq!(after.protected, vec![first],
                       "seed {seed}: {after:?}");
            assert_eq!(after.already_blue,
                       report.deferred[1..],
                       "seed {seed}: {after:?}");
        }
        assert!(saw_deferred,
                "border growth never deferred");
    }

    /// `seeded_ocean` shifted to the (15, 62, 15)
    /// corner: packed neighbour west, water below.
    fn seeded_ocean_at_corner(
        x: i32,
        y: i32,
        z: i32,
    ) -> BlueIceBlock {
        if (x, y, z) == (14, 62, 15) {
            BlueIceBlock::PackedIce
        } else if y <= 62 {
            BlueIceBlock::Water
        } else {
            BlueIceBlock::Air
        }
    }

}
