//! live48 lane: bamboo stalks + podzol patches
//! (`minecraft:bamboo`).
//!
//! Vendored source (read, not copied):
//! `crates/horizon-world/src/worldgen/bamboo.rs` (156 lines:
//! `BambooFeature::from_json` / `BambooFeature::place`,
//! `BambooError`). Horizon's own code computes every cell:
//! the air-origin and survival gates, stalk height
//! `next_int_bound(12) + 5`, the podzol disc (probability
//! draw, radius `next_int_bound(4) + 1`, WorldSurface
//! heightmap, `#minecraft:beneath_bamboo_podzol_replaceable`
//! membership), the trunk walk stopping at the first
//! non-air cell, and the three ordered cap overwrites
//! (large/stage-1, large/stage-0, small/stage-0, all
//! age 1) when the stalk reached at least 3. This file is
//! only the Bedrock boundary: a
//! minimal synthetic Java registry so the copied feature
//! decodes with its real bindings, a
//! `FeatureWorld` + `PlacementContext` adapter over caller
//! terrain names, and Bedrock block names/states for the
//! writes. Nothing here stamps a chunk; the caller owns
//! placement attempts, biome gating and overlay writes.
//!
//! Production caller (grep-verified 2026-12-16, pass 8):
//! `src/worldgen.rs` `Gen::decorate_bamboo`, dispatched
//! from `decorate_chunk` on the decoration plan's
//! `bedrock_horizon:bamboo` row, runs BOTH density
//! arms below as per-chunk iteration loops — dense
//! (bamboo jungle 48 AND hills 49) 15..=160
//! noise-driven iterations at y = heightmap with
//! podzol probability 0.2, sparse (jungle 21 / hills
//! 22 / sparse 23) a flat 16 at uniform
//! y in [0, 2*heightmap] with podzol 0.0 — gating
//! each landed column on
//! `BambooDensity::from_bedrock_biome_id`, drawing
//! x/z offsets over the inclusive [0, 16] extent and
//! the sparse y before the biome filter, and
//! interleaving draw/place on one plan-reseeded
//! stream. The old vegetation gate (`r < 0.22 &&
//! soil_ok`, 48 only) and the plain-column site are
//! deleted, so no biome doubles stalks and hills no
//! longer get nothing. Each accepted attempt calls
//! `features::horizon_bamboo_cells(podzol_probability,
//! origin, rng, block, surface_y)` over a heightfield
//! reader (radius 4 dense for the podzol disc, radius
//! 0 sparse, overlay read live so earlier stalks are
//! visible) plus an explicit `surface_y` closure —
//! landed, not pending: worldgen scans the live
//! overlay per disc column (highest known non-air
//! overlay cell, descending through reader-air, base
//! top `max(height, SEA_LEVEL - 1)`) and supplies
//! that overlay-first first-air y (`SEA_LEVEL`
//! outside the radius); the features entry forwards
//! it verbatim to `horizon_bamboo_place`. The old
//! scan of `block` from the origin height is
//! deleted, so a sparse origin far above the surface
//! no longer scans per disc column — but overlay
//! stalks/podzol from earlier attempts (and any
//! prior decoration) DO raise the disc surface, and
//! overlay air carved into the top lowers it,
//! matching the overlay-first reader. That entry
//! is the direct production caller of
//! `horizon_bamboo_place` here and forwards the
//! returned cells Bedrock-verbatim: `minecraft:bamboo`
//! with `age_bit` / `bamboo_leaf_size` /
//! `bamboo_stalk_thickness`, `minecraft:podzol` with
//! no states (only the state values are re-spelled as
//! `&'static str`; no Java age/leaves/stage round-trip
//! on the stamp path). Output is consumed, not
//! dropped: `stamp_feature_outcome` -> `final_cells()`
//! (last write wins, so cap overwrites survive) ->
//! `stamp_feature_cells` -> `put` / `put_states` into
//! the chunk overlay, stamping those Bedrock keys
//! as-is.
//!
//! Density contract (pass 4, from the on-disk BDS
//! definitions under `tools/bds-compare/bds/definitions/`):
//! vanilla density is per-chunk feature-rule iterations,
//! NOT a per-column probability. Bamboo jungle (biome
//! tags `bamboo` + `jungle` — that includes bamboo
//! jungle hills, whose biome file carries both tags):
//! `feature_rules/bamboo_jungle_after_surface_bamboo_
//! feature.json` runs `clamp(trunc(ceil((query.noise(
//! trunc(originx/80), trunc(originz/80)) + 0.3) * 160)),
//! 15, 160)` iterations per chunk at uniform x/z in
//! [0, 16], y = heightmap, placing the aggregate
//! `bamboo_then_podzol_feature` (early-out on first
//! failure: `bamboo_feature`, then
//! `optional_podzol_feature`, a scatter with
//! `scatter_chance` 20.0 — percent, cf. the 100.0 =
//! "100% chance" comment in `noop_undecorated_jungle_
//! tree_feature.json` — so `podzol_probability` 0.2 IS
//! the vanilla value, but only on this arm). Plain
//! jungle (tag `jungle` without `bamboo`):
//! `jungle_after_surface_bamboo_feature.json` runs a
//! flat 16 iterations of bare `bamboo_feature` (no
//! podzol at all) at uniform x/z in [0, 16] and uniform
//! y in [0, 2 * heightmap], so most attempts land
//! underground or in open air and fail the air/survival
//! gates — sparse stray stalks. The pure helpers below
//! (`BambooDensity`, `bamboo_density_contract`,
//! `bamboo_iterations`, `bamboo_noise_cell`,
//! `bamboo_podzol_probability`, attempt geometry)
//! encode exactly this contract, and
//! `decorate_bamboo` calls them in production.
//!
//! Stream/seed coupling (exact current state,
//! grep-verified on disk 2026-12-16; pinned by
//! `dense_sparse_share_one_stream_exact_coupling`
//! and `rejected_attempts_still_shift_the_stream`
//! below): the two arms are NOT split. The caller
//! seeds ONE `LegacyRandom` per dispatch of the
//! single decoration-plan row
//! `bedrock_horizon:bamboo`
//! (`LegacyRandom::new(rng.next_u32() as i64)` on
//! the plan-reseeded stream) and runs the arms
//! sequentially on it, dense (`BambooJungle`)
//! first, then sparse (`Jungle`); neither this
//! file nor the caller reseeds or forks per arm.
//! Per attempt, draw/place interleaved (geometry
//! is never pre-drawn for the whole arm): dense
//! draws x offset then z offset
//! (`next_int_bound(17)` each, the inclusive
//! [0, 16] extent), no y draw; sparse draws x, z,
//! then y (`next_int_bound(2 * heightmap + 1)`)
//! BEFORE the landed column's biome filter, so a
//! biome-rejected sparse attempt still consumes
//! all three geometry draws (a rejected dense
//! attempt consumes its two). An accepted attempt
//! then runs Horizon's body immediately on the
//! same stream: air/survival gate failure draws
//! nothing; dense success (probability 0.2) draws
//! height (`next_int_bound(12)`), then Horizon's
//! `next_float()`, then radius
//! (`next_int_bound(4)`) only when that float is
//! below 0.2; sparse success (probability 0.0,
//! bare `bamboo_feature` with no podzol feature
//! on that BDS arm) draws height only — the
//! `SparseBambooRandom` boundary below answers
//! Horizon's unconditional podzol comparison
//! without consuming a phantom float, so no
//! float/radius draw shifts the stream there.
//! Consequences,
//! deliberately pinned rather than hidden: dense
//! attempts are independent of whether the sparse
//! arm is present, but in a mixed chunk every
//! sparse draw is shifted by the dense arm's
//! total consumption, which varies with the
//! noise-driven iteration count and with each
//! dense attempt's biome rejection, gate outcome
//! and podzol float; a sparse-only chunk instead
//! starts at the stream head. Changing the dense
//! count therefore re-rolls the sparse arm even
//! where its columns are unchanged.
//! Faithfulness, split verdict: the body-internal
//! draw order above is Horizon's own
//! (`BambooFeature::place`), but arm-level
//! seeding is NOT established as Horizon- or
//! BDS-faithful. Horizon's decoration reseeds
//! per placed feature before placing it
//! (`set_feature_seed(decoration_seed, index,
//! step)`, `crates/horizon-world/src/worldgen/
//! decoration.rs`), and the BDS arms are two
//! separate feature-rule files (above) — yet no
//! feature index/step, salt, or seed formula for
//! either arm is on disk in this repo, so a split
//! derived here would need invented constants,
//! and production splitting additionally needs
//! the caller/plan change (two plan rows or a
//! per-arm reseed in `decorate_bamboo`) that is
//! outside this lane. Until an integrator sources
//! those indices, the merged stream stays and the
//! tests below pin it exactly, so any future
//! split is a deliberate, detectable stream
//! change rather than silent drift.
//!
//! Caller reconciliations, stated plainly (outside
//! this file): `query.heightmap` is read as the
//! first-air y (`col.height + 1`) — the surface-block
//! reading would fail the body's air-origin gate on
//! every dense attempt; and `query.noise`'s exact
//! Bedrock Perlin-simplex function/seed is not
//! in-repo, so the value fed to the verbatim formula
//! at `bamboo_noise_cell` is Horizon's seeded surface
//! NormalNoise at the cell centre (same 80-block cell
//! sharing, different noise source). A BDS diff on
//! per-chunk iteration counts is owed; no byte-exact
//! density is claimed. Stale comment outside this
//! lane: `features.rs` still describes the deleted
//! `r < 0.22` gate and calls the 0.2 podzol
//! probability "datapack/BDS-unverified"; the BDS
//! definitions below verify it for the dense arm.
//!
//! The terrain reader aliases Bedrock
//! `dirt_with_roots` to Java `rooted_dirt` — the
//! production overlay reader answers Bedrock short
//! names, so alter-ground soil previously read as
//! stone (no survival, no podzol replacement).
//!
//! Pass 6 hardening: `bamboo_density_contract` bundles
//! iterations + podzol probability + attempt-y mode per
//! arm so an integrator cannot mix arms (16 iterations
//! with podzol, or dense iterations at sparse y), and
//! the attempt geometry is pinned too — uniform x/z
//! offsets over the inclusive extent [0, 16] (17 values,
//! offset 16 spills into the neighbouring chunk column;
//! do not clamp to 15), dense y = `query.heightmap`
//! as-is, sparse y uniform over [0, 2 * heightmap]
//! (`bamboo_sparse_y_extent`; a negative heightmap
//! inverts that extent and yields `None` rather than an
//! invented range — Molang's behaviour there is not on
//! disk). What `query.heightmap` returns relative to
//! this file's first-air origin (surface block y vs
//! first air y) is likewise not proven by the
//! definitions, so no +-1 adjustment is baked in here;
//! the production caller reconciles it as first-air
//! (`col.height + 1`, see above).
//! One ordering note: Bedrock's aggregate runs bamboo
//! first and podzol second (early-out), while Horizon's
//! body draws/writes the podzol disc before the trunk;
//! both skip podzol when the origin/survival gate
//! fails, but RNG order and the truncated-stalk case
//! are not proven identical to native `bamboo_feature`
//! (no definition file for it on disk).
//!
//! Status: PRODUCTION-CALLED (the production caller
//! above), NOT six-rule complete and no vanilla
//! claim: cargo build/tests and an EXBY phone test
//! in a bamboo jungle (stalk leaf caps + podzol
//! disc visible) are still owed.
//! Known caller-side limits, outside this file: the
//! explicit `surface_y` above is still not a real
//! WorldSurface heightmap — it is the overlay-first
//! scan's first-air y over the prebound heightfield
//! columns (base top `max(height, SEA_LEVEL - 1)`,
//! water filling to sea level; unknown-id overlay
//! cells read through to the heightfield and never
//! raise it), and that reader answers air outside
//! its radius (4 dense, 0 sparse), water between a
//! column top and sea level, and stone below each
//! column top.
//! Note Horizon's cap semantics, pinned by a test below: when at least 3
//! trunk cells were written, the first cap overwrites
//! the stopping cell even if it is a non-air obstacle.
//!
//! Bedrock state harmonisation (boundary only): Java
//! `age` 1 (thick stalk) -> `bamboo_stalk_thickness=thick`
//! (age 0 -> `thin`); Java `stage` -> `age_bit`; Java
//! `leaves` none/small/large -> `bamboo_leaf_size`
//! no_leaves/small_leaves/large_leaves. Podzol is
//! `minecraft:podzol` with no states. Generation stamps
//! those Bedrock states verbatim (above), so no loss
//! there. The later tick crossing is lossless for these
//! states too: the registry/`block_tick.rs` conversions
//! keep the two axes separate — thickness <-> Java
//! `age`, `age_bit` <-> Java `stage`, `bamboo_leaf_size`
//! <-> `leaves` — so every thickness x `age_bit`
//! combination round-trips unchanged, including the
//! generated thick caps with `age_bit` 0 and a thin
//! stalk with `age_bit` 1. (An earlier draft of this
//! note claimed that round-trip dropped thickness; that
//! was wrong.) The tests below pin all age x leaves x
//! stage combinations of this generation mapping.

use std::collections::{BTreeMap, HashMap};

use horizon_world::registry::BlockStateId;
use horizon_world::worldgen::bamboo::{BambooError, BambooFeature};

use crate::registry::StateValue;

/// In scope for the g1 test submodules below, which
/// glob-import this module (`use super::*`): that brings
/// the `LegacyRandom` draw methods and the
/// `RandomSource::` name their counting wrapper uses.
/// Gated to those tests so production and plain-test
/// builds carry no unused import.
#[cfg(all(test, feature = "g1-tests"))]
use horizon_core::random::RandomSource;

/// One Horizon bamboo write, translated to the Bedrock
/// boundary: stamp with `Gen::put_states` in vector order
/// (later writes win, as Horizon's cap overwrites require).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BambooCell {
    pub(crate) pos: (i32, i32, i32),
    pub(crate) name: &'static str,
    pub(crate) bedrock_states: Vec<(String, StateValue)>,
}

/// Result of one Horizon bamboo placement: Horizon's own
/// success flag plus every write it made, in order. Note
/// Horizon's semantics: `placed` is also true when the
/// origin is air but bamboo cannot survive there (the
/// attempt is recorded, nothing is written).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BambooOutcome {
    pub(crate) placed: bool,
    pub(crate) cells: Vec<BambooCell>,
}

/// Cross-chunk stamp report for one placement, split
/// against the decorating chunk's own 16x16 columns
/// (`origin_x..origin_x + 16`, `origin_z..origin_z +
/// 16`): `in_chunk` cells land in that chunk, `spill`
/// cells land outside it. Spill is real output, never
/// a drop candidate: an offset-16 attempt puts its
/// whole stalk in the east column, south row or
/// south-east corner of the neighbouring chunk(s),
/// and the podzol disc (radius <= 4) spills past any
/// edge its origin sits near. The stamp/merge caller
/// must retain BOTH partitions (margin bounds on
/// stamp, 3x3 overlay merge on read) — stamping only
/// `in_chunk`, or gating the arm on the centre
/// chunk's columns alone (see
/// `bamboo_arm_present_in_attempt_footprint`), drops
/// exactly the east/south offset-16 stalks. The split
/// is over final cells (last write wins), so
/// `in_chunk.len() + spill.len()` always equals
/// `BambooOutcome::final_cells().len()`; reporting
/// `spill.len()` per attempt makes a dropped-spill
/// regression visible instead of silent.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BambooStampReport {
    pub(crate) in_chunk: Vec<BambooCell>,
    pub(crate) spill: Vec<BambooCell>,
}

impl BambooStampReport {
    /// Final cells retained across both partitions.
    pub(crate) fn total(&self) -> usize {
        self.in_chunk.len() + self.spill.len()
    }
}

/// True iff `pos` is in the decorating chunk's own
/// 16x16 columns. Compared in i64 so an origin near
/// an i32 extreme cannot wrap the east/south edge
/// back into the chunk (or panic in debug builds).
fn bamboo_cell_in_chunk(
    pos: (i32, i32, i32),
    origin_x: i32,
    origin_z: i32,
) -> bool {
    let (x, z) = (pos.0 as i64, pos.2 as i64);
    let (ox, oz) = (origin_x as i64, origin_z as i64);
    (ox..ox + 16).contains(&x)
        && (oz..oz + 16).contains(&z)
}

impl BambooOutcome {
    /// Final cell per position (last write wins, so
    /// cap overwrites survive), sorted by position —
    /// the merge a stamp caller applies, spill cells
    /// included: nothing is bounds-filtered here.
    pub(crate) fn final_cells(&self) -> Vec<BambooCell> {
        let mut by_pos: BTreeMap<
            (i32, i32, i32), BambooCell> = BTreeMap::new();
        for cell in &self.cells {
            by_pos.insert(cell.pos, cell.clone());
        }
        by_pos.into_values().collect()
    }

    /// Final cells outside the decorating chunk's
    /// 16x16 columns (east/south offset-16 stalk,
    /// corner, podzol-disc overshoot), retained for
    /// the neighbour-chunk stamp/merge — see
    /// `BambooStampReport`. Delegates to
    /// `stamp_report` so the partition has a
    /// single owner: this accessor can never
    /// diverge from the report on diagonal or
    /// beyond-margin cells.
    pub(crate) fn spill_cells(
        &self,
        origin_x: i32,
        origin_z: i32,
    ) -> Vec<BambooCell> {
        self.stamp_report(origin_x, origin_z).spill
    }

    /// Lossless in-chunk/spill partition of the final
    /// cells for stamp + reporting; see
    /// `BambooStampReport`. Additive only: `cells`
    /// (write order) and `placed` are untouched, so
    /// existing stamp paths keep their behaviour
    /// until the integrator stamps/reports both
    /// partitions.
    pub(crate) fn stamp_report(
        &self,
        origin_x: i32,
        origin_z: i32,
    ) -> BambooStampReport {
        let (in_chunk, spill) = self
            .final_cells()
            .into_iter()
            .partition(|c| {
                bamboo_cell_in_chunk(
                    c.pos, origin_x, origin_z)
            });
        BambooStampReport { in_chunk, spill }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod stamp_report_tests {
    use super::*;

    fn cell(pos: (i32, i32, i32), name: &'static str)
        -> BambooCell
    {
        BambooCell { pos, name, bedrock_states: Vec::new() }
    }
    fn positions(cells: &[BambooCell]) -> Vec<(i32, i32, i32)> {
        cells.iter().map(|c| c.pos).collect()
    }

    #[test]
    fn stamp_report_partition_is_lossless_and_bounded() {
        // Previously untested: spill_cells/stamp_report
        // are the only guard against silently dropping
        // offset-16 stalks and podzol-disc overshoot.
        // Boundaries per axis: origin and origin+15 in,
        // origin-1 (disc west/north) and origin+16
        // (offset-16 east/south/corner) spill; y never
        // affects the column partition.
        let out = BambooOutcome {
            placed: true,
            cells: vec![
                cell((16, 70, 16), "minecraft:bamboo"),
                cell((0, -64, 0), "minecraft:bamboo"),
                cell((15, 320, 15), "minecraft:bamboo"),
                cell((-1, 63, 8), "minecraft:podzol"),
                cell((8, 63, -4), "minecraft:podzol"),
                cell((16, 64, 0), "minecraft:bamboo"),
                cell((0, 64, 16), "minecraft:bamboo"),
                // Cap overwrite at an in-chunk pos: final
                // cells count it once, last write wins.
                cell((0, -64, 0), "minecraft:podzol"),
            ],
        };
        let report = out.stamp_report(0, 0);
        // Sorted by pos (final_cells order) in each half.
        assert_eq!(positions(&report.in_chunk),
                   vec![(0, -64, 0), (15, 320, 15)]);
        assert_eq!(report.in_chunk[0].name,
                   "minecraft:podzol");
        assert_eq!(positions(&report.spill), vec![
            (-1, 63, 8), (0, 64, 16), (8, 63, -4),
            (16, 64, 0), (16, 70, 16),
        ]);
        assert_eq!(report.total(), out.final_cells().len());
        assert_eq!(out.spill_cells(0, 0), report.spill);
        // Partitioning mutates neither write order nor
        // the placed flag.
        assert_eq!(out.cells.len(), 8);
        assert!(out.placed);
        // Empty outcome: both halves empty, total zero.
        let empty = BambooOutcome::default();
        assert_eq!(empty.stamp_report(0, 0).total(), 0);
        assert!(empty.spill_cells(0, 0).is_empty());
    }

    #[test]
    fn stamp_report_negative_and_extreme_origins() {
        // Negative chunk origin -16: columns -16..=-1
        // in, 0 (east offset-16) and -17 spill.
        let out = BambooOutcome {
            placed: true,
            cells: vec![
                cell((-16, 64, -1), "minecraft:bamboo"),
                cell((-1, 64, -16), "minecraft:bamboo"),
                cell((0, 64, -16), "minecraft:bamboo"),
                cell((-17, 63, -16), "minecraft:podzol"),
            ],
        };
        let report = out.stamp_report(-16, -16);
        assert_eq!(positions(&report.in_chunk),
                   vec![(-16, 64, -1), (-1, 64, -16)]);
        assert_eq!(positions(&report.spill),
                   vec![(-17, 63, -16), (0, 64, -16)]);
        // i32 extremes: the i64 edge comparison must
        // not wrap origin+16 back into the chunk.
        let hi = BambooOutcome {
            placed: true,
            cells: vec![
                cell((i32::MAX, 64, i32::MAX),
                     "minecraft:bamboo"),
                cell((i32::MAX - 1, 64, i32::MAX),
                     "minecraft:bamboo"),
            ],
        };
        let report = hi.stamp_report(i32::MAX, i32::MAX);
        assert_eq!(positions(&report.in_chunk),
                   vec![(i32::MAX, 64, i32::MAX)]);
        assert_eq!(positions(&report.spill),
                   vec![(i32::MAX - 1, 64, i32::MAX)]);
        let lo = BambooOutcome {
            placed: true,
            cells: vec![
                cell((i32::MIN + 15, 64, i32::MIN),
                     "minecraft:bamboo"),
                cell((i32::MIN + 16, 64, i32::MIN),
                     "minecraft:bamboo"),
            ],
        };
        let report = lo.stamp_report(i32::MIN, i32::MIN);
        assert_eq!(positions(&report.in_chunk),
                   vec![(i32::MIN + 15, 64, i32::MIN)]);
        assert_eq!(positions(&report.spill),
                   vec![(i32::MIN + 16, 64, i32::MIN)]);
    }

    #[test]
    fn partition_mixed_extremes_and_clone_independence() {
        // Axes are judged independently even when one
        // origin sits at i32::MAX and the other at
        // i32::MIN: a shared/overflowed edge computation
        // would move cells between partitions. Also,
        // final_cells/stamp_report hand out clones:
        // mutating a returned cell's states (a stamp
        // caller normalising in place) must not rewrite
        // the outcome's recorded writes, or a second
        // stamp/merge would see corrupted caps.
        let out = BambooOutcome {
            placed: true,
            cells: vec![
                cell((i32::MAX, 64, i32::MIN),
                     "minecraft:bamboo"),
                cell((i32::MAX, 64, i32::MIN + 15),
                     "minecraft:bamboo"),
                cell((i32::MAX - 1, 64, i32::MIN),
                     "minecraft:podzol"),
                cell((i32::MAX, 64, i32::MIN + 16),
                     "minecraft:podzol"),
            ],
        };
        let mut report =
            out.stamp_report(i32::MAX, i32::MIN);
        assert_eq!(positions(&report.in_chunk), vec![
            (i32::MAX, 64, i32::MIN),
            (i32::MAX, 64, i32::MIN + 15),
        ]);
        assert_eq!(positions(&report.spill), vec![
            (i32::MAX - 1, 64, i32::MIN),
            (i32::MAX, 64, i32::MIN + 16),
        ]);
        report.in_chunk[0].bedrock_states.push((
            "age_bit".into(), StateValue::Int(1)));
        report.spill.clear();
        let again =
            out.stamp_report(i32::MAX, i32::MIN);
        assert!(again.in_chunk[0].bedrock_states.is_empty());
        assert_eq!(again.total(), 4);
        assert!(out.cells.iter()
            .all(|c| c.bedrock_states.is_empty()));
    }

    #[test]
    fn final_cells_last_write_replaces_states_wholesale() {
        // Cap overwrites rewrite one position repeatedly;
        // the merge must keep only the LAST cell verbatim,
        // never merge state keys across writes (a merged
        // large_leaves/age_bit remnant would stamp a cap
        // Horizon never wrote). Sorting is lexicographic
        // (x, then y, then z), write order untouched.
        let stated = |pos, name, states| BambooCell {
            pos, name, bedrock_states: states,
        };
        let out = BambooOutcome {
            placed: true,
            cells: vec![
                stated((8, 67, 8), "minecraft:bamboo", vec![
                    ("bamboo_leaf_size".into(),
                     StateValue::Str("large_leaves".into())),
                    ("age_bit".into(), StateValue::Int(1)),
                ]),
                cell((8, 66, 9), "minecraft:bamboo"),
                stated((8, 67, 8), "minecraft:bamboo", vec![
                    ("bamboo_leaf_size".into(),
                     StateValue::Str("small_leaves".into())),
                ]),
                cell((8, 66, 8), "minecraft:bamboo"),
                cell((7, 99, 99), "minecraft:podzol"),
            ],
        };
        let finals = out.final_cells();
        assert_eq!(positions(&finals), vec![
            (7, 99, 99), (8, 66, 8), (8, 66, 9),
            (8, 67, 8),
        ]);
        assert_eq!(finals[3].bedrock_states, vec![
            ("bamboo_leaf_size".to_string(),
             StateValue::Str("small_leaves".into())),
        ]);
        assert_eq!(out.cells.len(), 5);
    }

    #[test]
    fn final_cells_preserves_state_order_and_duplicates() {
        // The merge dedupes by position only: it must
        // hand the stamp caller the last write's state
        // list verbatim — same order, duplicate keys
        // included — because `put_states` applies the
        // list in order (last value for a key wins
        // there). Sorting or deduping keys here would
        // silently change which value the caller stamps
        // if a future translation ever emits a repeated
        // key, and no other pin would catch it.
        let states = vec![
            ("age_bit".to_string(), StateValue::Int(0)),
            ("bamboo_leaf_size".to_string(),
             StateValue::Str("large_leaves".into())),
            ("age_bit".to_string(), StateValue::Int(1)),
        ];
        let out = BambooOutcome {
            placed: true,
            cells: vec![
                cell((8, 67, 8), "minecraft:podzol"),
                BambooCell {
                    pos: (8, 67, 8),
                    name: "minecraft:bamboo",
                    bedrock_states: states.clone(),
                },
            ],
        };
        let finals = out.final_cells();
        assert_eq!(finals.len(), 1);
        assert_eq!(finals[0].name, "minecraft:bamboo");
        assert_eq!(finals[0].bedrock_states, states);
        // Same verbatim list through the stamp partition.
        let report = out.stamp_report(0, 0);
        assert_eq!(report.in_chunk[0].bedrock_states, states);
        assert!(report.spill.is_empty());
    }

    #[test]
    fn stamp_report_origin_need_not_be_chunk_aligned() {
        // The partition contract is the literal window
        // origin..origin+16 per axis, not the aligned
        // chunk containing the origin: masking the
        // origin down to a multiple of 16 (x & !15)
        // would silently move the east/south spill
        // edge for a non-aligned caller window. Pin a
        // window straddling four aligned chunks.
        let out = BambooOutcome {
            placed: true,
            cells: vec![
                cell((8, 64, -8), "minecraft:bamboo"),
                cell((23, 64, 7), "minecraft:bamboo"),
                cell((7, 64, 0), "minecraft:podzol"),
                cell((24, 64, 0), "minecraft:bamboo"),
                cell((0, 64, -9), "minecraft:podzol"),
                cell((0, 64, 8), "minecraft:bamboo"),
                // Inside the aligned chunk (16..32,
                // -16..0) but west/north of the window:
                // spill here, in-chunk under masking.
                cell((16, 64, -9), "minecraft:podzol"),
            ],
        };
        let report = out.stamp_report(8, -8);
        assert_eq!(positions(&report.in_chunk),
                   vec![(8, 64, -8), (23, 64, 7)]);
        assert_eq!(positions(&report.spill), vec![
            (0, 64, -9), (0, 64, 8), (7, 64, 0),
            (16, 64, -9), (24, 64, 0),
        ]);
        assert_eq!(report.total(), out.final_cells().len());
        assert_eq!(out.spill_cells(8, -8), report.spill);
    }

    #[test]
    fn same_outcome_repartitions_for_neighbour_chunk() {
        // The merge caller re-partitions one outcome
        // against each chunk it stamps into: cells that
        // spill east/south of the decorating chunk are
        // in-chunk for the neighbour, and vice versa.
        // Partitioning must be a pure function of the
        // origin argument — no cached first partition,
        // no consumption of the outcome — or the second
        // chunk would stamp the first chunk's split and
        // drop/duplicate the offset-16 stalk.
        let out = BambooOutcome {
            placed: true,
            cells: vec![
                cell((15, 64, 15), "minecraft:bamboo"),
                cell((16, 64, 16), "minecraft:bamboo"),
                cell((31, 64, 31), "minecraft:bamboo"),
                cell((32, 64, 32), "minecraft:podzol"),
            ],
        };
        let home = out.stamp_report(0, 0);
        assert_eq!(positions(&home.in_chunk),
                   vec![(15, 64, 15)]);
        assert_eq!(positions(&home.spill), vec![
            (16, 64, 16), (31, 64, 31), (32, 64, 32),
        ]);
        let neighbour = out.stamp_report(16, 16);
        assert_eq!(positions(&neighbour.in_chunk), vec![
            (16, 64, 16), (31, 64, 31),
        ]);
        assert_eq!(positions(&neighbour.spill), vec![
            (15, 64, 15), (32, 64, 32),
        ]);
        assert_eq!(home.total(), neighbour.total());
        assert_eq!(out.spill_cells(16, 16),
                   neighbour.spill);
        // Re-partitioning left the outcome untouched:
        // the home split is reproducible verbatim.
        assert_eq!(out.stamp_report(0, 0), home);
        assert_eq!(out.cells.len(), 4);
    }

    #[test]
    fn stamp_report_total_counts_both_partitions_verbatim() {
        // `total` is the dropped-spill alarm: it must be
        // the plain sum of both partitions, never a
        // deduplicated position count. If a merge bug
        // ever put the same position in both halves,
        // a deduping total would report the expected
        // final-cell count and hide the double stamp;
        // the verbatim sum exposes it as total >
        // final_cells().len() for the caller to catch.
        let report = BambooStampReport {
            in_chunk: vec![
                cell((0, 64, 0), "minecraft:bamboo"),
                cell((1, 64, 1), "minecraft:bamboo"),
            ],
            spill: vec![
                cell((0, 64, 0), "minecraft:bamboo"),
                cell((16, 64, 0), "minecraft:podzol"),
                cell((0, 64, 16), "minecraft:podzol"),
            ],
        };
        assert_eq!(report.total(), 5);
        assert_eq!(BambooStampReport::default().total(), 0);
        let spill_only = BambooStampReport {
            in_chunk: Vec::new(),
            spill: vec![cell((16, 64, 16),
                             "minecraft:bamboo")],
        };
        assert_eq!(spill_only.total(), 1);
    }

    #[test]
    fn partition_ignores_placed_flag_and_y_extremes() {
        // The partition is over final cells only: it
        // must not consult `placed` (Horizon reports
        // placed=true with zero writes on a survival
        // failure, and a merge that early-returned on
        // !placed would silently drop any spill a
        // future partial-write path produced), and y
        // must never move a cell between partitions,
        // even at the i32 extremes.
        let cells = vec![
            cell((0, i32::MIN, 0), "minecraft:bamboo"),
            cell((15, i32::MAX, 15), "minecraft:bamboo"),
            cell((16, i32::MAX, 0), "minecraft:bamboo"),
            cell((0, i32::MIN, 16), "minecraft:podzol"),
        ];
        for placed in [true, false] {
            let out = BambooOutcome {
                placed,
                cells: cells.clone(),
            };
            let report = out.stamp_report(0, 0);
            assert_eq!(positions(&report.in_chunk), vec![
                (0, i32::MIN, 0), (15, i32::MAX, 15),
            ]);
            assert_eq!(positions(&report.spill), vec![
                (0, i32::MIN, 16), (16, i32::MAX, 0),
            ]);
            assert_eq!(report.total(), 4);
            assert_eq!(out.spill_cells(0, 0), report.spill);
            assert_eq!(out.placed, placed);
        }
        // placed=true with no writes (survival failure)
        // partitions to nothing, same as the default.
        let no_writes = BambooOutcome {
            placed: true,
            cells: Vec::new(),
        };
        assert_eq!(no_writes.stamp_report(0, 0),
                   BambooStampReport::default());
        assert!(no_writes.final_cells().is_empty());
    }

    #[test]
    fn spill_overwrite_is_last_write_wholesale() {
        // Cap overwrites on an offset-16 stalk land in
        // the spill partition, not in_chunk: the merge
        // must still count that position once and keep
        // only the last write verbatim there. A spill
        // path that deduplicated first-write, or merged
        // state keys across cap writes, would stamp a
        // cap Horizon never wrote into the neighbour
        // chunk while every in-chunk pin still passed.
        let stated = |pos, states| BambooCell {
            pos,
            name: "minecraft:bamboo",
            bedrock_states: states,
        };
        let out = BambooOutcome {
            placed: true,
            cells: vec![
                stated((16, 67, 0), vec![
                    ("bamboo_leaf_size".into(),
                     StateValue::Str("large_leaves".into())),
                    ("age_bit".into(), StateValue::Int(1)),
                ]),
                cell((16, 66, 0), "minecraft:bamboo"),
                stated((16, 67, 0), vec![
                    ("bamboo_leaf_size".into(),
                     StateValue::Str("small_leaves".into())),
                ]),
                // A later write may also change the block
                // name at a spill position outright.
                cell((-1, 63, 8), "minecraft:podzol"),
                cell((-1, 63, 8), "minecraft:bamboo"),
            ],
        };
        let report = out.stamp_report(0, 0);
        assert!(report.in_chunk.is_empty());
        assert_eq!(positions(&report.spill), vec![
            (-1, 63, 8), (16, 66, 0), (16, 67, 0),
        ]);
        assert_eq!(report.spill[0].name, "minecraft:bamboo");
        assert_eq!(report.spill[2].bedrock_states, vec![
            ("bamboo_leaf_size".to_string(),
             StateValue::Str("small_leaves".into())),
        ]);
        assert_eq!(report.total(), 3);
        assert_eq!(out.spill_cells(0, 0), report.spill);
        assert_eq!(out.cells.len(), 5);
    }

    #[test]
    fn partition_sweep_every_offset_both_axes() {
        // The pins above sample boundary offsets only;
        // an interior hole in the window predicate, an
        // axis swap, or a 15/17-wide window could pass
        // some samples while mis-stamping real stalks.
        // Sweep EVERY dx,dz in -2..=17 (podzol-disc
        // overshoot through the offset-16 arm) at
        // aligned, negative and non-aligned origins:
        // exactly the 16x16 columns are in_chunk, the
        // other 144 cells spill, halves are disjoint,
        // sorted, and union to final_cells verbatim.
        for (ox, oz) in
            [(0, 0), (16, -32), (-48, 16), (8, -8)]
        {
            let mut cells = Vec::new();
            for dx in -2..=17 {
                for dz in -2..=17 {
                    cells.push(cell(
                        (ox + dx, 64, oz + dz),
                        "minecraft:bamboo"));
                }
            }
            let out = BambooOutcome {
                placed: true, cells,
            };
            let report = out.stamp_report(ox, oz);
            assert_eq!(report.in_chunk.len(), 256,
                       "origin ({ox},{oz})");
            assert_eq!(report.spill.len(), 144,
                       "origin ({ox},{oz})");
            assert_eq!(report.total(), 400);
            for c in &report.in_chunk {
                assert!((0..16).contains(&(c.pos.0 - ox))
                    && (0..16).contains(&(c.pos.2 - oz)),
                    "in_chunk {:?} origin ({ox},{oz})",
                    c.pos);
            }
            for c in &report.spill {
                assert!(!(0..16).contains(&(c.pos.0 - ox))
                    || !(0..16).contains(&(c.pos.2 - oz)),
                    "spill {:?} origin ({ox},{oz})",
                    c.pos);
            }
            for half in [&report.in_chunk, &report.spill] {
                assert!(positions(half).windows(2)
                    .all(|w| w[0] < w[1]));
            }
            let mut union = positions(&report.in_chunk);
            union.extend(positions(&report.spill));
            union.sort_unstable();
            // No dedup: a position in both halves must
            // make union longer than final_cells.
            assert_eq!(union,
                       positions(&out.final_cells()));
            assert_eq!(out.spill_cells(ox, oz),
                       report.spill);
        }
    }

    #[test]
    fn stamp_report_17x17_attempt_footprint_lossless() {
        // The attempt geometry is the inclusive
        // 17x17 footprint (offsets 0..=16 per axis),
        // one column wider east/south than the
        // decorating chunk: exactly its 16x16 core
        // is in_chunk and the remaining L-shaped
        // strip spills -- 16 east + 16 south + the
        // south-east corner = 33, never a west/north
        // cell. Pin the partition as lossless over
        // that exact footprint (in + spill = final,
        // disjoint, union verbatim), so clamping
        // attempts to 15, widening the chunk window
        // to 17, or dropping spill each fail here.
        assert_eq!(BAMBOO_ATTEMPT_OFFSET_MAX
                   - BAMBOO_ATTEMPT_OFFSET_MIN + 1, 17);
        for (ox, oz) in [(0, 0), (-16, 16), (32, -48)] {
            let mut cells = Vec::new();
            for dx in BAMBOO_ATTEMPT_OFFSET_MIN
                ..=BAMBOO_ATTEMPT_OFFSET_MAX
            {
                for dz in BAMBOO_ATTEMPT_OFFSET_MIN
                    ..=BAMBOO_ATTEMPT_OFFSET_MAX
                {
                    cells.push(cell(
                        (ox + dx, 64, oz + dz),
                        "minecraft:bamboo"));
                }
            }
            // Cap-style overwrite on the corner spill
            // column: still one final cell there.
            cells.push(cell((ox + 16, 64, oz + 16),
                            "minecraft:podzol"));
            let out = BambooOutcome {
                placed: true, cells,
            };
            let report = out.stamp_report(ox, oz);
            assert_eq!(report.in_chunk.len(), 256,
                       "origin ({ox},{oz})");
            assert_eq!(report.spill.len(), 33,
                       "origin ({ox},{oz})");
            assert_eq!(report.total(), 289);
            assert_eq!(report.total(),
                       out.final_cells().len());
            assert_eq!(out.spill_cells(ox, oz),
                       report.spill);
            for c in &report.in_chunk {
                assert!((0..16).contains(&(c.pos.0 - ox))
                    && (0..16).contains(&(c.pos.2 - oz)));
            }
            // Every spill cell is on the east strip,
            // south strip, or their corner.
            for c in &report.spill {
                assert!(c.pos.0 - ox == 16
                    || c.pos.2 - oz == 16,
                    "spill {:?} origin ({ox},{oz})",
                    c.pos);
            }
            let strip = |east: bool| report.spill.iter()
                .filter(|c| if east {
                    c.pos.0 - ox == 16 && c.pos.2 - oz < 16
                } else {
                    c.pos.2 - oz == 16 && c.pos.0 - ox < 16
                }).count();
            assert_eq!((strip(true), strip(false)),
                       (16, 16));
            let corner: Vec<_> = report.spill.iter()
                .filter(|c| c.pos.0 - ox == 16
                    && c.pos.2 - oz == 16).collect();
            assert_eq!(corner.len(), 1);
            assert_eq!(corner[0].name, "minecraft:podzol");
            // Disjoint and lossless: sorted union, no
            // dedup, equals final_cells verbatim.
            let mut union = positions(&report.in_chunk);
            union.extend(positions(&report.spill));
            union.sort_unstable();
            assert_eq!(union,
                       positions(&out.final_cells()));
        }
    }

    #[test]
    fn stamp_report_17x17_west_north_origin_spill() {
        // Mirror of the east/south 17x17 pin above:
        // a neighbouring chunk west and/or north of
        // this one runs attempts over its own
        // inclusive footprint (offsets 0..=16), so
        // relative to THIS chunk's origin (ox, oz)
        // that footprint starts at (ox - 16, oz - 16)
        // and only its south-east corner column
        // (ox, oz) lands in-chunk -- the other 288
        // columns spill west/north. West-only and
        // north-only origins land exactly one
        // 16-column edge in-chunk (273 spill). A
        // partition that clamped/masked the origin,
        // widened the window west/north, or dropped
        // spill would move those counts; the exact
        // in-chunk positions pin which edge.
        let footprint = |fx: i32, fz: i32| {
            let mut cells = Vec::new();
            for dx in BAMBOO_ATTEMPT_OFFSET_MIN
                ..=BAMBOO_ATTEMPT_OFFSET_MAX
            {
                for dz in BAMBOO_ATTEMPT_OFFSET_MIN
                    ..=BAMBOO_ATTEMPT_OFFSET_MAX
                {
                    cells.push(cell(
                        (fx + dx, 64, fz + dz),
                        "minecraft:bamboo"));
                }
            }
            BambooOutcome { placed: true, cells }
        };
        for (ox, oz) in [(0, 0), (-16, 16), (32, -48)] {
            let cases = vec![
                ((ox - 16, oz - 16),
                 vec![(ox, 64, oz)]),
                ((ox - 16, oz),
                 (0..16).map(|dz| (ox, 64, oz + dz))
                     .collect::<Vec<_>>()),
                ((ox, oz - 16),
                 (0..16).map(|dx| (ox + dx, 64, oz))
                     .collect::<Vec<_>>()),
            ];
            for ((fx, fz), expected_in) in cases {
                let in_len = expected_in.len();
                let mut out = footprint(fx, fz);
                // Cap-style overwrites: the footprint's
                // NW corner (spill in every case) and
                // the first in-chunk column each stay
                // one final cell, last write winning
                // in its own partition.
                out.cells.push(cell(
                    (fx, 64, fz), "minecraft:podzol"));
                out.cells.push(cell(
                    expected_in[0], "minecraft:podzol"));
                let report = out.stamp_report(ox, oz);
                assert_eq!(positions(&report.in_chunk),
                           expected_in,
                           "footprint ({fx},{fz}) \
                           chunk ({ox},{oz})");
                assert_eq!(report.spill.len(),
                           289 - in_len,
                           "footprint ({fx},{fz}) \
                           chunk ({ox},{oz})");
                assert_eq!(report.total(), 289);
                assert_eq!(report.total(),
                           out.final_cells().len());
                assert_eq!(out.spill_cells(ox, oz),
                           report.spill);
                assert_eq!(report.in_chunk[0].name,
                           "minecraft:podzol");
                assert_eq!(report.spill.iter()
                    .find(|c| c.pos == (fx, 64, fz))
                    .map(|c| c.name),
                    Some("minecraft:podzol"));
                // Disjoint and lossless, no dedup.
                let mut union =
                    positions(&report.in_chunk);
                union.extend(positions(&report.spill));
                union.sort_unstable();
                assert_eq!(union,
                           positions(&out.final_cells()));
            }
            // Strip decomposition, west+north origin:
            // 272 spill columns west of the chunk
            // (16 x-values x 17 z-values) plus the 16
            // north of it in the chunk's own x column.
            let both = footprint(ox - 16, oz - 16)
                .stamp_report(ox, oz);
            assert!(both.spill.iter().all(|c|
                c.pos.0 < ox || c.pos.2 < oz));
            assert_eq!(both.spill.iter()
                .filter(|c| c.pos.0 < ox).count(), 272);
            assert_eq!(both.spill.iter()
                .filter(|c| c.pos.0 == ox
                    && c.pos.2 < oz).count(), 16);
            // West-only: the same 272 west columns
            // plus the single south-east spill cell
            // (ox, oz + 16); north-only mirrors it
            // with (ox + 16, oz). Swapping the axes
            // in the predicate breaks these.
            let west = footprint(ox - 16, oz)
                .stamp_report(ox, oz);
            assert_eq!(west.spill.iter()
                .filter(|c| c.pos.0 < ox).count(), 272);
            assert!(west.spill.iter()
                .any(|c| c.pos == (ox, 64, oz + 16)));
            let north = footprint(ox, oz - 16)
                .stamp_report(ox, oz);
            assert_eq!(north.spill.iter()
                .filter(|c| c.pos.2 < oz).count(), 272);
            assert!(north.spill.iter()
                .any(|c| c.pos == (ox + 16, 64, oz)));
        }
    }

    #[test]
    fn spill_partition_tiles_across_3x3_neighbours() {
        // The stamp/merge caller retains spill via the
        // 3x3 overlay around the decorating chunk: a
        // final cell inside that 48x48 margin must be
        // in_chunk for EXACTLY ONE of the nine chunk
        // windows and spill for the other eight, so
        // stamping each neighbour's in_chunk half
        // writes every cell once -- never dropped
        // (zero owners) and never double-stamped (two
        // owners). A cell past the margin is spill
        // for all nine, pinning that the tiling does
        // not silently widen to retain it.
        let out = BambooOutcome {
            placed: true,
            cells: vec![
                cell((-4, 63, -4), "minecraft:podzol"),
                cell((-1, 63, 8), "minecraft:podzol"),
                cell((-1, 63, 16), "minecraft:podzol"),
                cell((0, 64, 0), "minecraft:bamboo"),
                cell((8, 63, -1), "minecraft:podzol"),
                cell((8, 64, 16), "minecraft:bamboo"),
                cell((15, 64, 15), "minecraft:bamboo"),
                cell((16, 64, -1), "minecraft:bamboo"),
                cell((16, 64, 8), "minecraft:bamboo"),
                cell((16, 64, 16), "minecraft:bamboo"),
                // Past the 3x3 margin (x >= 32).
                cell((32, 64, 0), "minecraft:bamboo"),
            ],
        };
        let home = out.stamp_report(0, 0);
        assert_eq!(positions(&home.in_chunk),
                   vec![(0, 64, 0), (15, 64, 15)]);
        assert_eq!(positions(&home.spill), vec![
            (-4, 63, -4), (-1, 63, 8), (-1, 63, 16),
            (8, 63, -1), (8, 64, 16), (16, 64, -1),
            (16, 64, 8), (16, 64, 16), (32, 64, 0),
        ]);
        let finals = positions(&out.final_cells());
        let mut owners = vec![0usize; finals.len()];
        let mut spills = vec![0usize; finals.len()];
        for ox in [-16, 0, 16] {
            for oz in [-16, 0, 16] {
                let report = out.stamp_report(ox, oz);
                assert_eq!(report.total(), finals.len(),
                           "origin ({ox},{oz})");
                for (i, pos) in finals.iter().enumerate() {
                    owners[i] += positions(&report.in_chunk)
                        .iter().filter(|p| *p == pos).count();
                    spills[i] += positions(&report.spill)
                        .iter().filter(|p| *p == pos).count();
                }
            }
        }
        for (i, pos) in finals.iter().enumerate() {
            if *pos == (32, 64, 0) {
                assert_eq!((owners[i], spills[i]), (0, 9),
                           "beyond-margin {pos:?}");
            } else {
                assert_eq!((owners[i], spills[i]), (1, 8),
                           "margin cell {pos:?}");
            }
        }
        assert_eq!(owners.iter().sum::<usize>(), 10);
    }

    #[test]
    fn spill_partition_diagonal_neighbours_lossless() {
        // Diagonal neighbours are the easiest spill to
        // lose: a caller retaining only edge (E/S/W/N)
        // neighbours, or partitioning per-axis with AND
        // where OR belongs, drops corner cells while
        // edge spill still looks right. Pin all four
        // diagonals explicitly: each diagonal chunk
        // owns exactly its two corner cells (its far
        // corner and the cell touching home's corner),
        // home spills every cell, and cells one step
        // past the diagonal margin stay spill for all
        // four diagonals (retained, never widened in).
        let out = BambooOutcome {
            placed: true,
            cells: vec![
                // Overwritten below: SE corner-touching
                // cell must survive once, last write.
                cell((16, 64, 16), "minecraft:bamboo"),
                cell((-16, 63, -16), "minecraft:podzol"),
                cell((-1, 64, -1), "minecraft:bamboo"),
                cell((31, 63, -16), "minecraft:podzol"),
                cell((16, 64, -1), "minecraft:bamboo"),
                cell((-16, 63, 31), "minecraft:podzol"),
                cell((-1, 64, 16), "minecraft:bamboo"),
                cell((31, 63, 31), "minecraft:podzol"),
                cell((16, 64, 16), "minecraft:podzol"),
                // One step past each diagonal margin.
                cell((-17, 64, -17), "minecraft:bamboo"),
                cell((32, 64, -17), "minecraft:bamboo"),
                cell((-17, 64, 32), "minecraft:bamboo"),
                cell((32, 64, 32), "minecraft:bamboo"),
            ],
        };
        let finals = positions(&out.final_cells());
        assert_eq!(finals.len(), 12);
        // Home owns none of these: all twelve spill.
        let home = out.stamp_report(0, 0);
        assert!(home.in_chunk.is_empty());
        assert_eq!(positions(&home.spill), finals);
        assert_eq!(home.total(), finals.len());
        assert_eq!(out.spill_cells(0, 0), home.spill);
        let diagonals: [((i32, i32), Vec<(i32, i32, i32)>); 4] = [
            ((-16, -16),
             vec![(-16, 63, -16), (-1, 64, -1)]),
            ((16, -16),
             vec![(16, 64, -1), (31, 63, -16)]),
            ((-16, 16),
             vec![(-16, 63, 31), (-1, 64, 16)]),
            ((16, 16),
             vec![(16, 64, 16), (31, 63, 31)]),
        ];
        let mut owners = vec![0usize; finals.len()];
        for ((ox, oz), owned) in &diagonals {
            let report = out.stamp_report(*ox, *oz);
            assert_eq!(positions(&report.in_chunk), *owned,
                       "diagonal ({ox},{oz})");
            assert_eq!(report.spill.len(), 10,
                       "diagonal ({ox},{oz})");
            assert_eq!(report.total(), finals.len(),
                       "diagonal ({ox},{oz})");
            assert_eq!(out.spill_cells(*ox, *oz),
                       report.spill);
            // Lossless + disjoint: union is finals.
            let mut union = positions(&report.in_chunk);
            union.extend(positions(&report.spill));
            union.sort_unstable();
            assert_eq!(union, finals,
                       "diagonal ({ox},{oz})");
            for (i, pos) in finals.iter().enumerate() {
                owners[i] += owned.iter()
                    .filter(|p| *p == pos).count();
            }
        }
        // SE overwrite landed in the SE partition.
        let se = out.stamp_report(16, 16);
        assert_eq!(se.in_chunk[0].name, "minecraft:podzol");
        for (i, pos) in finals.iter().enumerate() {
            let beyond = pos.0 < -16 || pos.0 > 31
                || pos.2 < -16 || pos.2 > 31;
            assert_eq!(owners[i], usize::from(!beyond),
                       "diagonal owners {pos:?}");
        }
        assert_eq!(owners.iter().sum::<usize>(), 8);
    }

    #[test]
    fn diagonal_neighbours_beyond_margin_spill_verbatim() {
        // Intersection pin. The diagonal pin above
        // unions positions only (one name checked),
        // the beyond-margin pin checks verbatim
        // only from home/edge windows, and the
        // far pin reaches no diagonal origin: a
        // partition that strips/rewrites name or
        // states for a diagonal window, or drops
        // beyond-margin cells relative to that
        // window, would pass all three. Here each
        // diagonal chunk owns exactly its margin-
        // corner cell verbatim, and every other
        // final -- one step past each diagonal
        // margin and far diagonal cells, last
        // write only -- is retained verbatim in
        // that diagonal's spill (full-cell
        // equality, not positions).
        let stated = |pos, name, states| BambooCell {
            pos,
            name,
            bedrock_states: states,
        };
        let leaf = |v: &'static str| {
            vec![(
                "bamboo_leaf_size".to_string(),
                StateValue::Str(v.into()),
            )]
        };
        let out = BambooOutcome {
            placed: true,
            cells: vec![
                // NW corner, overwritten below.
                cell((-16, 64, -16), "minecraft:podzol"),
                cell((31, 64, -16), "minecraft:podzol"),
                stated((-16, 64, 31), "minecraft:bamboo",
                       leaf("large_leaves")),
                stated((31, 64, 31), "minecraft:bamboo",
                       vec![
                           ("bamboo_stalk_thickness"
                               .to_string(),
                            StateValue::Str(
                                "thick".into())),
                           ("age_bit".to_string(),
                            StateValue::Int(1)),
                       ]),
                // One step past each diagonal margin.
                cell((-17, 64, -17), "minecraft:podzol"),
                stated((32, 64, -17), "minecraft:bamboo",
                       leaf("small_leaves")),
                stated((-17, 64, 32), "minecraft:bamboo",
                       leaf("no_leaves")),
                cell((32, 64, 32), "minecraft:podzol"),
                // Far diagonal cells. NW keeps
                // duplicate state keys in order,
                // unnormalised; SE is overwritten,
                // only the last write survives.
                stated((-4096, 64, -4096),
                       "minecraft:bamboo",
                       vec![
                           ("bamboo_leaf_size".to_string(),
                            StateValue::Str(
                                "large_leaves".into())),
                           ("bamboo_leaf_size".to_string(),
                            StateValue::Str(
                                "small_leaves".into())),
                           ("age_bit".to_string(),
                            StateValue::Int(1)),
                       ]),
                cell((4096, 64, -4096),
                     "minecraft:podzol"),
                stated((-4096, 64, 4096),
                       "minecraft:bamboo",
                       leaf("large_leaves")),
                stated((4096, 64, 4096),
                       "minecraft:bamboo",
                       leaf("large_leaves")),
                stated((4096, 64, 4096),
                       "minecraft:bamboo",
                       leaf("small_leaves")),
                // NW corner last write wins.
                stated((-16, 64, -16), "minecraft:bamboo",
                       vec![
                           ("bamboo_stalk_thickness"
                               .to_string(),
                            StateValue::Str(
                                "thin".into())),
                           ("age_bit".to_string(),
                            StateValue::Int(0)),
                       ]),
            ],
        };
        // Finals verbatim, sorted by position.
        let expected = vec![
            stated((-4096, 64, -4096),
                   "minecraft:bamboo",
                   vec![
                       ("bamboo_leaf_size".to_string(),
                        StateValue::Str(
                            "large_leaves".into())),
                       ("bamboo_leaf_size".to_string(),
                        StateValue::Str(
                            "small_leaves".into())),
                       ("age_bit".to_string(),
                        StateValue::Int(1)),
                   ]),
            stated((-4096, 64, 4096),
                   "minecraft:bamboo",
                   leaf("large_leaves")),
            cell((-17, 64, -17), "minecraft:podzol"),
            stated((-17, 64, 32), "minecraft:bamboo",
                   leaf("no_leaves")),
            stated((-16, 64, -16), "minecraft:bamboo",
                   vec![
                       ("bamboo_stalk_thickness"
                           .to_string(),
                        StateValue::Str("thin".into())),
                       ("age_bit".to_string(),
                        StateValue::Int(0)),
                   ]),
            stated((-16, 64, 31), "minecraft:bamboo",
                   leaf("large_leaves")),
            cell((31, 64, -16), "minecraft:podzol"),
            stated((31, 64, 31), "minecraft:bamboo",
                   vec![
                       ("bamboo_stalk_thickness"
                           .to_string(),
                        StateValue::Str("thick".into())),
                       ("age_bit".to_string(),
                        StateValue::Int(1)),
                   ]),
            stated((32, 64, -17), "minecraft:bamboo",
                   leaf("small_leaves")),
            cell((32, 64, 32), "minecraft:podzol"),
            cell((4096, 64, -4096), "minecraft:podzol"),
            stated((4096, 64, 4096),
                   "minecraft:bamboo",
                   leaf("small_leaves")),
        ];
        assert_eq!(out.final_cells(), expected);
        // Home owns none: all twelve spill verbatim.
        let home = out.stamp_report(0, 0);
        assert!(home.in_chunk.is_empty());
        assert_eq!(home.spill, expected);
        assert_eq!(home.total(), expected.len());
        assert_eq!(out.spill_cells(0, 0), expected);
        for ((ox, oz), owned_pos) in [
            ((-16, -16), (-16, 64, -16)),
            ((16, -16), (31, 64, -16)),
            ((-16, 16), (-16, 64, 31)),
            ((16, 16), (31, 64, 31)),
        ] {
            let report = out.stamp_report(ox, oz);
            let owned: Vec<_> = expected.iter()
                .filter(|c| c.pos == owned_pos)
                .cloned().collect();
            let spill: Vec<_> = expected.iter()
                .filter(|c| c.pos != owned_pos)
                .cloned().collect();
            assert_eq!(owned.len(), 1);
            assert_eq!(report.in_chunk, owned,
                       "diagonal ({ox},{oz})");
            assert_eq!(report.spill, spill,
                       "diagonal ({ox},{oz})");
            assert_eq!(out.spill_cells(ox, oz), spill,
                       "diagonal ({ox},{oz})");
            assert_eq!(report.total(), expected.len(),
                       "diagonal ({ox},{oz})");
            // Beyond-margin cells (one-step and
            // far, all four diagonal directions)
            // are spill verbatim for every
            // diagonal window, owned by none.
            for c in expected.iter().filter(|c| {
                c.pos.0 < -16 || c.pos.0 > 31
                    || c.pos.2 < -16 || c.pos.2 > 31
            }) {
                assert!(report.spill.contains(c),
                        "beyond {c:?} dropped at diagonal ({ox},{oz})");
                assert!(!report.in_chunk.contains(c),
                        "beyond {c:?} clamped in at diagonal ({ox},{oz})");
            }
        }
    }

    #[test]
    fn diagonal_beyond_margin_origins_spill_verbatim_delegate() {
        // Delegate pin at diagonal origins one chunk
        // BEYOND the 3x3 margin ((32,32) and mirrors):
        // the diagonal verbatim pin above stops at
        // neighbour origins, and the beyond-margin pin
        // reaches only (-32,-32) positions-only. A
        // spill_cells that re-partitions with a margin
        // clamp, or strips name/states once the origin
        // itself sits past the margin, would pass both.
        // Each beyond-margin diagonal window owns
        // exactly its touching corner cell verbatim;
        // the other three beyond-margin corners and
        // the home control spill verbatim, and the
        // delegate returns that spill full-cell-equal
        // to the report's (last write only at SE).
        let stated = |pos, name, v: &'static str| BambooCell {
            pos,
            name,
            bedrock_states: vec![(
                "bamboo_leaf_size".to_string(),
                StateValue::Str(v.into()),
            )],
        };
        let out = BambooOutcome {
            placed: true,
            cells: vec![
                stated((32, 64, 32), "minecraft:bamboo",
                       "large_leaves"),
                stated((-17, 64, -17), "minecraft:bamboo",
                       "small_leaves"),
                cell((8, 64, 8), "minecraft:podzol"),
                stated((32, 64, -17), "minecraft:bamboo",
                       "no_leaves"),
                stated((-17, 64, 32), "minecraft:bamboo",
                       "large_leaves"),
                // SE corner last write wins verbatim.
                stated((32, 64, 32), "minecraft:bamboo",
                       "small_leaves"),
            ],
        };
        let expected = vec![
            stated((-17, 64, -17), "minecraft:bamboo",
                   "small_leaves"),
            stated((-17, 64, 32), "minecraft:bamboo",
                   "large_leaves"),
            cell((8, 64, 8), "minecraft:podzol"),
            stated((32, 64, -17), "minecraft:bamboo",
                   "no_leaves"),
            stated((32, 64, 32), "minecraft:bamboo",
                   "small_leaves"),
        ];
        assert_eq!(out.final_cells(), expected);
        for ((ox, oz), owned_pos) in [
            ((-32, -32), (-17, 64, -17)),
            ((32, -32), (32, 64, -17)),
            ((-32, 32), (-17, 64, 32)),
            ((32, 32), (32, 64, 32)),
        ] {
            let report = out.stamp_report(ox, oz);
            let owned: Vec<_> = expected.iter()
                .filter(|c| c.pos == owned_pos)
                .cloned().collect();
            let spill: Vec<_> = expected.iter()
                .filter(|c| c.pos != owned_pos)
                .cloned().collect();
            assert_eq!(owned.len(), 1);
            assert_eq!(report.in_chunk, owned,
                       "beyond diagonal ({ox},{oz})");
            assert_eq!(report.spill, spill,
                       "beyond diagonal ({ox},{oz})");
            // The delegate: verbatim, not positions.
            assert_eq!(out.spill_cells(ox, oz), spill,
                       "beyond diagonal ({ox},{oz})");
            assert_eq!(out.spill_cells(ox, oz),
                       report.spill,
                       "beyond diagonal ({ox},{oz})");
            assert_eq!(report.total(), expected.len(),
                       "beyond diagonal ({ox},{oz})");
        }
    }

    #[test]
    fn beyond_margin_spill_is_retained_verbatim() {
        // Beyond-margin retained pin. The 3x3 tiling
        // pin covers one east cell past the margin and
        // the diagonal pin the four one-step corners,
        // but neither covers the west/north/south edge
        // midpoints past the margin, cells far beyond
        // it, or last-write verbatim retention out
        // there: a spill path with a distance cap, a
        // per-side clip, or first-write dedup past the
        // margin would pass both while dropping real
        // output. Margin here is -16..32 per axis;
        // margin-edge controls (-16/31) must stay
        // spill for home, and every beyond-margin
        // cell must be retained in home spill and in
        // spill for all nine neighbour windows (never
        // in_chunk, never dropped, never clamped in).
        let stated = |pos, states| BambooCell {
            pos,
            name: "minecraft:bamboo",
            bedrock_states: states,
        };
        let out = BambooOutcome {
            placed: true,
            cells: vec![
                cell((0, 64, 0), "minecraft:bamboo"),
                // Margin-edge controls.
                cell((-16, 63, 8), "minecraft:podzol"),
                cell((31, 64, 8), "minecraft:bamboo"),
                cell((8, 63, -16), "minecraft:podzol"),
                cell((8, 64, 31), "minecraft:bamboo"),
                // One step past each margin edge.
                cell((-17, 63, 8), "minecraft:podzol"),
                cell((8, 63, -17), "minecraft:podzol"),
                cell((8, 64, 32), "minecraft:bamboo"),
                // East beyond-margin, overwritten: only
                // the last write survives, verbatim.
                stated((32, 64, 8), vec![
                    ("bamboo_leaf_size".into(),
                     StateValue::Str("large_leaves".into())),
                    ("age_bit".into(), StateValue::Int(1)),
                ]),
                stated((32, 64, 8), vec![
                    ("bamboo_leaf_size".into(),
                     StateValue::Str("small_leaves".into())),
                ]),
                // Far beyond any margin/distance cap.
                cell((-4096, 64, 4096), "minecraft:bamboo"),
                cell((4096, 63, -4096), "minecraft:podzol"),
            ],
        };
        let beyond = [
            (-4096, 64, 4096), (-17, 63, 8),
            (8, 63, -17), (8, 64, 32), (32, 64, 8),
            (4096, 63, -4096),
        ];
        let finals = positions(&out.final_cells());
        assert_eq!(finals.len(), 11);
        let home = out.stamp_report(0, 0);
        assert_eq!(positions(&home.in_chunk),
                   vec![(0, 64, 0)]);
        assert_eq!(positions(&home.spill), vec![
            (-4096, 64, 4096), (-17, 63, 8),
            (-16, 63, 8), (8, 63, -17), (8, 63, -16),
            (8, 64, 31), (8, 64, 32), (31, 64, 8),
            (32, 64, 8), (4096, 63, -4096),
        ]);
        assert_eq!(home.total(), finals.len());
        assert_eq!(out.spill_cells(0, 0), home.spill);
        // Verbatim: far cells keep name, the east
        // overwrite keeps only its last states.
        let at = |pos| home.spill.iter()
            .find(|c| c.pos == pos).unwrap();
        assert_eq!(at((-4096, 64, 4096)).name,
                   "minecraft:bamboo");
        assert_eq!(at((4096, 63, -4096)).name,
                   "minecraft:podzol");
        assert_eq!(at((32, 64, 8)).bedrock_states, vec![
            ("bamboo_leaf_size".to_string(),
             StateValue::Str("small_leaves".into())),
        ]);
        // Retained as spill by every neighbour
        // window, owned by none of them.
        for ox in [-16, 0, 16] {
            for oz in [-16, 0, 16] {
                let report = out.stamp_report(ox, oz);
                assert_eq!(report.total(), finals.len(),
                           "origin ({ox},{oz})");
                for pos in beyond {
                    assert!(positions(&report.spill)
                                .contains(&pos),
                            "beyond {pos:?} dropped at \
                             origin ({ox},{oz})");
                    assert!(!positions(&report.in_chunk)
                                .contains(&pos),
                            "beyond {pos:?} clamped in \
                             at origin ({ox},{oz})");
                }
            }
        }
        // Same retention from a negative origin whose
        // margin contains none of these cells.
        let far_home = out.stamp_report(-32, -32);
        assert!(far_home.in_chunk.is_empty());
        assert_eq!(positions(&far_home.spill), finals);
        assert_eq!(out.spill_cells(-32, -32),
                   far_home.spill);
    }

    #[test]
    fn far_spill_has_no_distance_cap() {
        // Far-distance cap pin. The beyond-margin pin
        // reaches only +/-4096 from origin 0 and the
        // extreme-origin pin keeps cells next to that
        // origin, so a spill path capped by distance
        // from the decorating chunk (per-axis,
        // Chebyshev, or Euclidean, incl. an i32
        // subtraction that overflows across the full
        // coordinate range) would pass both while
        // dropping far spill. Pin axis-aligned far
        // cells (one axis far, the other in range, so
        // an AND/OR mix-up shows), both i32-extreme
        // diagonals, last-write verbatim retention at
        // the far corner, and retention from the
        // opposite-corner origins, where the far cell
        // is ~2^32 away on each axis.
        let stated = |pos, states| BambooCell {
            pos,
            name: "minecraft:bamboo",
            bedrock_states: states,
        };
        let out = BambooOutcome {
            placed: true,
            cells: vec![
                cell((8, 64, 8), "minecraft:bamboo"),
                cell((1_000_000, 64, 8),
                     "minecraft:bamboo"),
                cell((-1_000_000, 63, 8),
                     "minecraft:podzol"),
                cell((8, 64, 1_000_000),
                     "minecraft:bamboo"),
                cell((8, 63, -1_000_000),
                     "minecraft:podzol"),
                cell((i32::MIN, 63, i32::MAX),
                     "minecraft:podzol"),
                // Far corner overwritten: only the
                // last write survives, verbatim.
                stated((i32::MAX, 64, i32::MIN), vec![
                    ("bamboo_leaf_size".into(),
                     StateValue::Str("large_leaves".into())),
                    ("age_bit".into(), StateValue::Int(1)),
                ]),
                stated((i32::MAX, 64, i32::MIN), vec![
                    ("bamboo_leaf_size".into(),
                     StateValue::Str("small_leaves".into())),
                ]),
            ],
        };
        let finals = positions(&out.final_cells());
        assert_eq!(finals.len(), 7);
        let home = out.stamp_report(0, 0);
        assert_eq!(positions(&home.in_chunk),
                   vec![(8, 64, 8)]);
        assert_eq!(positions(&home.spill), vec![
            (i32::MIN, 63, i32::MAX),
            (-1_000_000, 63, 8),
            (8, 63, -1_000_000),
            (8, 64, 1_000_000),
            (1_000_000, 64, 8),
            (i32::MAX, 64, i32::MIN),
        ]);
        assert_eq!(home.total(), finals.len());
        assert_eq!(out.spill_cells(0, 0), home.spill);
        let corner = home.spill.last().unwrap();
        assert_eq!(corner.name, "minecraft:bamboo");
        assert_eq!(corner.bedrock_states, vec![
            ("bamboo_leaf_size".to_string(),
             StateValue::Str("small_leaves".into())),
        ]);
        // From each extreme-corner origin only that
        // corner's own cell is in_chunk; the opposite
        // corner, a full i32 range away per axis, is
        // retained in spill, never capped/dropped.
        for (origin, owned) in [
            ((i32::MIN, i32::MAX),
             (i32::MIN, 63, i32::MAX)),
            ((i32::MAX, i32::MIN),
             (i32::MAX, 64, i32::MIN)),
        ] {
            let report =
                out.stamp_report(origin.0, origin.1);
            assert_eq!(positions(&report.in_chunk),
                       vec![owned],
                       "origin {origin:?}");
            assert_eq!(report.spill.len(), 6,
                       "origin {origin:?}");
            assert_eq!(report.total(), finals.len(),
                       "origin {origin:?}");
            assert_eq!(
                out.spill_cells(origin.0, origin.1),
                report.spill);
            let mut union =
                positions(&report.in_chunk);
            union.extend(positions(&report.spill));
            union.sort_unstable();
            assert_eq!(union, finals,
                       "origin {origin:?}");
        }
    }

    #[test]
    fn far_spill_extreme_corners_lossless_verbatim() {
        // Extreme-corners lossless pin. The far pin
        // above reaches only the (MIN,MAX)/(MAX,MIN)
        // diagonals and unions positions, so a spill
        // path with any distance cap (per-axis,
        // Chebyshev, Euclidean, or an overflowing i32
        // subtraction), a same-sign-corner clip, or a
        // name/state rewrite of far cells would pass
        // it. Pin all four i32-extreme corners plus
        // the four axis extremes (other axis in range,
        // y at both extremes), last-write verbatim at
        // two corners, and from home, each corner
        // origin and each axis origin: exactly the
        // owned cell in_chunk, every other final --
        // a full i32 range away on one or both axes
        // -- retained verbatim in spill, full-cell
        // union lossless, spill_cells() identical.
        let stated = |pos, name, states| BambooCell {
            pos,
            name,
            bedrock_states: states,
        };
        let out = BambooOutcome {
            placed: true,
            cells: vec![
                cell((8, 64, 8), "minecraft:bamboo"),
                // Two corners, overwritten: only
                // the last write survives, verbatim.
                stated((i32::MIN, i32::MIN, i32::MIN),
                       "minecraft:podzol", vec![
                    ("bamboo_leaf_size".into(),
                     StateValue::Str("large_leaves".into())),
                ]),
                stated((i32::MAX, i32::MIN, i32::MAX),
                       "minecraft:podzol", vec![
                    ("age_bit".into(), StateValue::Int(0)),
                ]),
                cell((i32::MIN, i32::MAX, i32::MAX),
                     "minecraft:podzol"),
                cell((i32::MAX, i32::MAX, i32::MIN),
                     "minecraft:podzol"),
                // Axis extremes, other axis in range.
                cell((i32::MIN, 64, 8),
                     "minecraft:bamboo"),
                cell((i32::MAX, 64, 8),
                     "minecraft:bamboo"),
                cell((8, i32::MIN, i32::MIN),
                     "minecraft:podzol"),
                cell((8, i32::MAX, i32::MAX),
                     "minecraft:bamboo"),
                stated((i32::MIN, i32::MIN, i32::MIN),
                       "minecraft:bamboo", vec![
                    ("bamboo_leaf_size".into(),
                     StateValue::Str("small_leaves".into())),
                    ("age_bit".into(), StateValue::Int(0)),
                ]),
                stated((i32::MAX, i32::MIN, i32::MAX),
                       "minecraft:bamboo", vec![
                    ("bamboo_leaf_size".into(),
                     StateValue::Str("no_leaves".into())),
                    ("age_bit".into(), StateValue::Int(1)),
                ]),
            ],
        };
        let finals = out.final_cells();
        assert_eq!(positions(&finals), vec![
            (i32::MIN, i32::MIN, i32::MIN),
            (i32::MIN, 64, 8),
            (i32::MIN, i32::MAX, i32::MAX),
            (8, i32::MIN, i32::MIN),
            (8, 64, 8),
            (8, i32::MAX, i32::MAX),
            (i32::MAX, i32::MIN, i32::MAX),
            (i32::MAX, 64, 8),
            (i32::MAX, i32::MAX, i32::MIN),
        ]);
        // (origin, sole owned cell): home, the four
        // corner origins, the four axis origins.
        for (origin, owned) in [
            ((0, 0), (8, 64, 8)),
            ((i32::MIN, i32::MIN),
             (i32::MIN, i32::MIN, i32::MIN)),
            ((i32::MIN, i32::MAX),
             (i32::MIN, i32::MAX, i32::MAX)),
            ((i32::MAX, i32::MIN),
             (i32::MAX, i32::MAX, i32::MIN)),
            ((i32::MAX, i32::MAX),
             (i32::MAX, i32::MIN, i32::MAX)),
            ((i32::MIN, 0), (i32::MIN, 64, 8)),
            ((i32::MAX, 0), (i32::MAX, 64, 8)),
            ((0, i32::MIN), (8, i32::MIN, i32::MIN)),
            ((0, i32::MAX), (8, i32::MAX, i32::MAX)),
        ] {
            let report =
                out.stamp_report(origin.0, origin.1);
            assert_eq!(positions(&report.in_chunk),
                       vec![owned],
                       "origin {origin:?}");
            // No distance cap: spill is every other
            // final, verbatim and in sorted order --
            // never dropped, clamped, or rewritten,
            // however far from this origin it sits.
            let expected_spill: Vec<_> = finals.iter()
                .filter(|c| c.pos != owned)
                .cloned().collect();
            assert_eq!(report.spill, expected_spill,
                       "origin {origin:?}");
            assert_eq!(report.total(), finals.len(),
                       "origin {origin:?}");
            assert_eq!(
                out.spill_cells(origin.0, origin.1),
                report.spill,
                "origin {origin:?}");
            let mut union = report.in_chunk.clone();
            union.extend(report.spill.iter().cloned());
            union.sort_by_key(|c| c.pos);
            assert_eq!(union, finals,
                       "origin {origin:?}");
        }
        // Corner overwrites kept wholesale in spill
        // from home: no large_leaves/age_bit remnant.
        let home = out.stamp_report(0, 0);
        let at = |pos| home.spill.iter()
            .find(|c| c.pos == pos).unwrap();
        let min_corner =
            at((i32::MIN, i32::MIN, i32::MIN));
        assert_eq!(min_corner.name, "minecraft:bamboo");
        assert_eq!(min_corner.bedrock_states, vec![
            ("bamboo_leaf_size".to_string(),
             StateValue::Str("small_leaves".into())),
            ("age_bit".to_string(), StateValue::Int(0)),
        ]);
        let max_corner =
            at((i32::MAX, i32::MIN, i32::MAX));
        assert_eq!(max_corner.name, "minecraft:bamboo");
        assert_eq!(max_corner.bedrock_states, vec![
            ("bamboo_leaf_size".to_string(),
             StateValue::Str("no_leaves".into())),
            ("age_bit".to_string(), StateValue::Int(1)),
        ]);
        // Partitioning consumed/mutated nothing.
        assert_eq!(out.cells.len(), 11);
        assert!(out.placed);
    }

    #[test]
    fn far_diagonal_spill_partition_lossless_verbatim() {
        // Far-diagonal lossless pin. The diagonal pins
        // sit next to home, the far pin is axis-aligned
        // or i32-extreme, and the extreme-corner pin
        // puts each origin ON its owned cell: none pins
        // a far diagonal origin's own boundary, where
        // ox-1/ox and ox+15/ox+16 (likewise z) must
        // split in/spill on BOTH axes at once, at
        // unequal far magnitudes in all four quadrants.
        // A distance cap, sign-quadrant clip, per-axis
        // AND/OR mix-up, or local-coordinate masking
        // (x & 15) that only shows far from home would
        // pass those pins while dropping, clamping, or
        // misowning far diagonal spill. Here each far
        // diagonal chunk owns exactly its min/max
        // corners verbatim; its two diagonal just-
        // outside cells and every other final (home
        // included) are retained verbatim in spill:
        // full-cell union lossless, total exact, and
        // spill_cells() identical, from home and from
        // all four far diagonal origins.
        let stated = |pos, name, states| BambooCell {
            pos,
            name,
            bedrock_states: states,
        };
        let origins = [
            (1_000_000, 2_000_000),
            (-2_000_000, -1_000_000),
            (1_000_000, -2_000_000),
            (-2_000_000, 1_000_000),
        ];
        let mut cells = vec![cell((8, 64, 8),
                                  "minecraft:bamboo")];
        for (ox, oz) in origins {
            cells.push(cell((ox, 64, oz),
                            "minecraft:podzol"));
            cells.push(cell((ox + 15, 66, oz + 15),
                            "minecraft:bamboo"));
            cells.push(cell((ox + 16, 64, oz + 16),
                            "minecraft:bamboo"));
            cells.push(cell((ox - 1, 64, oz - 1),
                            "minecraft:podzol"));
        }
        // Last writes win wholesale, verbatim: the SE
        // far diagonal spill cell and the NW far
        // diagonal owned max corner.
        cells.push(stated(
            (1_000_016, 64, 2_000_016),
            "minecraft:bamboo", vec![
                ("bamboo_leaf_size".into(),
                 StateValue::Str("small_leaves".into())),
                ("age_bit".into(), StateValue::Int(1)),
            ]));
        cells.push(stated(
            (-1_999_985, 66, -999_985),
            "minecraft:bamboo", vec![
                ("bamboo_stalk_thickness".into(),
                 StateValue::Str("thick".into())),
                ("age_bit".into(), StateValue::Int(0)),
            ]));
        let out = BambooOutcome { placed: true, cells };
        let finals = out.final_cells();
        assert_eq!(positions(&finals), vec![
            (-2_000_001, 64, -1_000_001),
            (-2_000_001, 64, 999_999),
            (-2_000_000, 64, -1_000_000),
            (-2_000_000, 64, 1_000_000),
            (-1_999_985, 66, -999_985),
            (-1_999_985, 66, 1_000_015),
            (-1_999_984, 64, -999_984),
            (-1_999_984, 64, 1_000_016),
            (8, 64, 8),
            (999_999, 64, -2_000_001),
            (999_999, 64, 1_999_999),
            (1_000_000, 64, -2_000_000),
            (1_000_000, 64, 2_000_000),
            (1_000_015, 66, -1_999_985),
            (1_000_015, 66, 2_000_015),
            (1_000_016, 64, -1_999_984),
            (1_000_016, 64, 2_000_016),
        ]);
        // Home owns only its own cell; all sixteen far
        // diagonal cells spill, none capped/clamped.
        let home = out.stamp_report(0, 0);
        assert_eq!(positions(&home.in_chunk),
                   vec![(8, 64, 8)]);
        assert_eq!(home.spill.len(), 16);
        assert_eq!(home.total(), finals.len());
        assert_eq!(out.spill_cells(0, 0), home.spill);
        let se_spill = home.spill.iter()
            .find(|c| c.pos == (1_000_016, 64, 2_000_016))
            .unwrap();
        assert_eq!(se_spill.name, "minecraft:bamboo");
        assert_eq!(se_spill.bedrock_states, vec![
            ("bamboo_leaf_size".to_string(),
             StateValue::Str("small_leaves".into())),
            ("age_bit".to_string(), StateValue::Int(1)),
        ]);
        for (ox, oz) in origins {
            let owned = vec![(ox, 64, oz),
                             (ox + 15, 66, oz + 15)];
            let report = out.stamp_report(ox, oz);
            assert_eq!(positions(&report.in_chunk), owned,
                       "far diagonal origin ({ox},{oz})");
            // Spill is every other final verbatim, in
            // sorted order: both diagonal just-outside
            // cells, the other three far clusters, and
            // home -- never dropped or rewritten.
            let expected_spill: Vec<_> = finals.iter()
                .filter(|c| !owned.contains(&c.pos))
                .cloned().collect();
            assert_eq!(report.spill, expected_spill,
                       "far diagonal origin ({ox},{oz})");
            assert_eq!(report.total(), finals.len(),
                       "far diagonal origin ({ox},{oz})");
            assert_eq!(out.spill_cells(ox, oz),
                       report.spill,
                       "far diagonal origin ({ox},{oz})");
            for pos in [(ox + 16, 64, oz + 16),
                        (ox - 1, 64, oz - 1)] {
                assert!(positions(&report.spill)
                            .contains(&pos),
                        "just-outside {pos:?} dropped at                          far diagonal origin ({ox},{oz})");
                assert!(!positions(&report.in_chunk)
                            .contains(&pos),
                        "just-outside {pos:?} clamped in                          at far diagonal origin ({ox},{oz})");
            }
            let mut union = report.in_chunk.clone();
            union.extend(report.spill.iter().cloned());
            union.sort_by_key(|c| c.pos);
            assert_eq!(union, finals,
                       "far diagonal origin ({ox},{oz})");
        }
        // NW owned max corner kept wholesale in_chunk.
        let nw = out.stamp_report(-2_000_000, -1_000_000);
        assert_eq!(nw.in_chunk[1].bedrock_states, vec![
            ("bamboo_stalk_thickness".to_string(),
             StateValue::Str("thick".into())),
            ("age_bit".to_string(), StateValue::Int(0)),
        ]);
        // Partitioning consumed/mutated nothing.
        assert_eq!(out.cells.len(), 19);
        assert!(out.placed);
        assert_eq!(out.stamp_report(0, 0), home);
    }

    #[test]
    fn far_diagonal_unaligned_spill_partition_edge_mixed_lossless() {
        // Far diagonal, unaligned-origin pin. The far
        // diagonal pin above uses chunk-aligned origins
        // and only diagonal just-outside cells, so a
        // partition that aligns/masks the origin (or
        // the cell) to a 16-column grid, or that splits
        // on one axis only when the other is also out,
        // would pass it while misowning edge-mixed
        // spill at a far unaligned origin. Here two
        // far diagonal origins in opposite quadrants,
        // neither chunk-aligned, each own exactly
        // their min/max corners; the four edge-mixed
        // cells (one axis in, one axis out, both
        // signs) and both diagonal just-outside cells
        // spill verbatim. Repartitioning from the SE
        // and NW diagonal neighbour origins owns
        // exactly that diagonal spill cell and nothing
        // else, so far diagonal spill is retained for
        // its real owner, never dropped or clamped.
        let stated = |pos, states| BambooCell {
            pos,
            name: "minecraft:bamboo",
            bedrock_states: states,
        };
        let origins = [
            (1_000_003, -2_000_005),
            (-2_000_011, 1_000_007),
        ];
        let mut cells = vec![cell((8, 64, 8),
                                  "minecraft:bamboo")];
        for (ox, oz) in origins {
            cells.push(cell((ox, 64, oz),
                            "minecraft:podzol"));
            cells.push(cell((ox + 15, 66, oz + 15),
                            "minecraft:bamboo"));
            cells.push(cell((ox + 15, 64, oz + 16),
                            "minecraft:bamboo"));
            cells.push(cell((ox + 16, 64, oz + 15),
                            "minecraft:bamboo"));
            cells.push(cell((ox - 1, 63, oz),
                            "minecraft:podzol"));
            cells.push(cell((ox, 63, oz - 1),
                            "minecraft:podzol"));
            cells.push(cell((ox + 16, 64, oz + 16),
                            "minecraft:bamboo"));
            cells.push(cell((ox - 1, 64, oz - 1),
                            "minecraft:podzol"));
        }
        cells.push(stated(
            (1_000_019, 64, -1_999_989), vec![
                ("bamboo_leaf_size".into(),
                 StateValue::Str("large_leaves".into())),
                ("age_bit".into(), StateValue::Int(0)),
            ]));
        cells.push(stated(
            (-1_999_996, 66, 1_000_022), vec![
                ("bamboo_stalk_thickness".into(),
                 StateValue::Str("thin".into())),
                ("age_bit".into(), StateValue::Int(1)),
            ]));
        let out = BambooOutcome { placed: true, cells };
        let finals = out.final_cells();
        assert_eq!(finals.len(), 17);
        let home = out.stamp_report(0, 0);
        assert_eq!(positions(&home.in_chunk),
                   vec![(8, 64, 8)]);
        assert_eq!(home.spill.len(), 16);
        assert_eq!(home.total(), finals.len());
        assert_eq!(out.spill_cells(0, 0), home.spill);
        for (ox, oz) in origins {
            let owned = vec![(ox, 64, oz),
                             (ox + 15, 66, oz + 15)];
            let report = out.stamp_report(ox, oz);
            assert_eq!(positions(&report.in_chunk), owned,
                       "far diagonal origin ({ox},{oz})");
            let expected_spill: Vec<_> = finals.iter()
                .filter(|c| !owned.contains(&c.pos))
                .cloned().collect();
            assert_eq!(report.spill, expected_spill,
                       "far diagonal origin ({ox},{oz})");
            assert_eq!(report.total(), finals.len(),
                       "far diagonal origin ({ox},{oz})");
            assert_eq!(out.spill_cells(ox, oz),
                       report.spill,
                       "far diagonal origin ({ox},{oz})");
            for pos in [(ox + 15, 64, oz + 16),
                        (ox + 16, 64, oz + 15),
                        (ox - 1, 63, oz),
                        (ox, 63, oz - 1),
                        (ox + 16, 64, oz + 16),
                        (ox - 1, 64, oz - 1)] {
                assert!(positions(&report.spill)
                            .contains(&pos),
                        "spill {pos:?} dropped at far \
                         diagonal origin ({ox},{oz})");
                assert!(!positions(&report.in_chunk)
                            .contains(&pos),
                        "spill {pos:?} clamped in at far \
                         diagonal origin ({ox},{oz})");
            }
            for (nx, nz, diag) in [
                (ox + 16, oz + 16, (ox + 16, 64, oz + 16)),
                (ox - 16, oz - 16, (ox - 1, 64, oz - 1)),
            ] {
                let neighbour = out.stamp_report(nx, nz);
                assert_eq!(positions(&neighbour.in_chunk),
                           vec![diag],
                           "diagonal neighbour ({nx},{nz})");
                assert_eq!(neighbour.spill.len(), 16,
                           "diagonal neighbour ({nx},{nz})");
                assert_eq!(neighbour.total(), finals.len(),
                           "diagonal neighbour ({nx},{nz})");
                assert_eq!(out.spill_cells(nx, nz),
                           neighbour.spill,
                           "diagonal neighbour ({nx},{nz})");
            }
            let mut union = report.in_chunk.clone();
            union.extend(report.spill.iter().cloned());
            union.sort_by_key(|c| c.pos);
            assert_eq!(union, finals,
                       "far diagonal origin ({ox},{oz})");
        }
        let se_spill = home.spill.iter()
            .find(|c| c.pos == (1_000_019, 64, -1_999_989))
            .unwrap();
        assert_eq!(se_spill.bedrock_states, vec![
            ("bamboo_leaf_size".to_string(),
             StateValue::Str("large_leaves".into())),
            ("age_bit".to_string(), StateValue::Int(0)),
        ]);
        let second = out.stamp_report(-2_000_011, 1_000_007);
        assert_eq!(second.in_chunk[1].bedrock_states, vec![
            ("bamboo_stalk_thickness".to_string(),
             StateValue::Str("thin".into())),
            ("age_bit".to_string(), StateValue::Int(1)),
        ]);
        assert_eq!(out.cells.len(), 19);
        assert!(out.placed);
        assert_eq!(out.stamp_report(0, 0), home);
    }

    #[test]
    fn stamp_report_total_finals_spill_partition_lossless_verbatim() {
        // Total/finals/spill lossless pin, verbatim:
        // earlier pins union POSITIONS, so a partition
        // that kept every position but rewrote a name
        // or state list in one half (or duplicated one
        // final while dropping another, keeping total
        // right) would pass them. Here overwrites land
        // in BOTH halves, duplicate state keys must
        // survive in order, and for every origin the
        // full-cell union of in_chunk+spill, sorted by
        // position, must equal final_cells() exactly,
        // with total == finals.len() and spill equal
        // to spill_cells() -- no drop, no double stamp,
        // no mutation in either partition.
        let stated = |pos, states| BambooCell {
            pos,
            name: "minecraft:bamboo",
            bedrock_states: states,
        };
        let out = BambooOutcome {
            placed: true,
            cells: vec![
                stated((8, 67, 8), vec![
                    ("bamboo_leaf_size".into(),
                     StateValue::Str("large_leaves".into())),
                ]),
                stated((16, 67, 8), vec![
                    ("bamboo_leaf_size".into(),
                     StateValue::Str("large_leaves".into())),
                    ("age_bit".into(), StateValue::Int(1)),
                ]),
                cell((-1, 63, 8), "minecraft:podzol"),
                cell((8, 63, -1), "minecraft:podzol"),
                cell((8, 64, 16), "minecraft:bamboo"),
                cell((0, i32::MIN, 0), "minecraft:bamboo"),
                cell((15, i32::MAX, 15),
                     "minecraft:bamboo"),
                cell((16, 64, 16), "minecraft:podzol"),
                cell((8, 66, 8), "minecraft:bamboo"),
                cell((8, 66, 8), "minecraft:bamboo"),
                // Last writes: in-chunk cap keeps its
                // duplicate keys verbatim and in order;
                // east spill cap drops age_bit wholesale.
                stated((8, 67, 8), vec![
                    ("age_bit".into(), StateValue::Int(0)),
                    ("bamboo_leaf_size".into(),
                     StateValue::Str("small_leaves".into())),
                    ("age_bit".into(), StateValue::Int(1)),
                ]),
                stated((16, 67, 8), vec![
                    ("bamboo_leaf_size".into(),
                     StateValue::Str("no_leaves".into())),
                ]),
            ],
        };
        let finals = out.final_cells();
        assert_eq!(finals.len(), 9);
        let home = out.stamp_report(0, 0);
        assert_eq!(positions(&home.in_chunk), vec![
            (0, i32::MIN, 0), (8, 66, 8), (8, 67, 8),
            (15, i32::MAX, 15),
        ]);
        assert_eq!(positions(&home.spill), vec![
            (-1, 63, 8), (8, 63, -1), (8, 64, 16),
            (16, 64, 16), (16, 67, 8),
        ]);
        assert_eq!(home.total(), finals.len());
        assert_eq!(home.in_chunk[2].bedrock_states, vec![
            ("age_bit".to_string(), StateValue::Int(0)),
            ("bamboo_leaf_size".to_string(),
             StateValue::Str("small_leaves".into())),
            ("age_bit".to_string(), StateValue::Int(1)),
        ]);
        assert_eq!(home.spill[4].bedrock_states, vec![
            ("bamboo_leaf_size".to_string(),
             StateValue::Str("no_leaves".into())),
        ]);
        for (ox, oz) in [
            (0, 0), (16, 0), (0, 16), (-16, -16),
            (8, -8), (-1, 15),
            (i32::MAX, i32::MIN), (i32::MIN, i32::MAX),
        ] {
            let report = out.stamp_report(ox, oz);
            assert_eq!(report.total(), finals.len(),
                       "origin ({ox},{oz})");
            assert_eq!(report.in_chunk.len()
                       + report.spill.len(),
                       finals.len(),
                       "origin ({ox},{oz})");
            assert_eq!(out.spill_cells(ox, oz),
                       report.spill,
                       "origin ({ox},{oz})");
            // Full-cell lossless union, no dedup: a
            // duplicated final plus a dropped one
            // keeps total right but fails here, as
            // does any name/state rewrite in a half.
            let mut union = report.in_chunk.clone();
            union.extend(report.spill.iter().cloned());
            union.sort_by_key(|c| c.pos);
            assert_eq!(union, finals,
                       "origin ({ox},{oz})");
            for half in [&report.in_chunk, &report.spill] {
                assert!(positions(half).windows(2)
                    .all(|w| w[0] < w[1]),
                    "unsorted half origin ({ox},{oz})");
            }
            let inside = |c: &BambooCell| {
                let (x, z) =
                    (c.pos.0 as i64, c.pos.2 as i64);
                let (ox, oz) = (ox as i64, oz as i64);
                (ox..ox + 16).contains(&x)
                    && (oz..oz + 16).contains(&z)
            };
            assert!(report.in_chunk.iter().all(&inside),
                    "origin ({ox},{oz})");
            assert!(report.spill.iter()
                        .all(|c| !inside(c)),
                    "origin ({ox},{oz})");
        }
        // Partitioning consumed/mutated nothing.
        assert_eq!(out.cells.len(), 12);
        assert!(out.placed);
        assert_eq!(out.stamp_report(0, 0), home);
    }
    #[test]
    fn stamp_report_merge_reconstructs_finals_losslessly() {
        // Final/spill lossless pin, order-exact: the
        // two halves must be the exact subsequences of
        // final_cells() selected by the column test,
        // so a two-pointer merge of in_chunk and spill
        // by position rebuilds final_cells() verbatim
        // -- no final dropped, duplicated, reordered
        // within a half, or rewritten. A sorted-union
        // pin alone would miss a half that is internally
        // shuffled; a count pin would miss a swap of
        // one final for a duplicate of another. Every
        // grid cell is written twice with opposite
        // names, so the finals are the second writes
        // and the partition is over finals, not writes.
        let mut cells = Vec::new();
        for pass in 0..2 {
            for x in -2..=17 {
                for z in -2..=17 {
                    let even = (x + z) % 2 == 0;
                    let name = if even == (pass == 0) {
                        "minecraft:podzol"
                    } else {
                        "minecraft:bamboo"
                    };
                    cells.push(BambooCell {
                        pos: (x, 64, z),
                        name,
                        bedrock_states: if pass == 0 {
                            Vec::new()
                        } else {
                            vec![("age_bit".into(),
                                StateValue::Int(
                                    i64::from(
                                        (x - z).rem_euclid(2))))]
                        },
                    });
                }
            }
        }
        let out = BambooOutcome { placed: true, cells };
        let finals = out.final_cells();
        assert_eq!(finals.len(), 400);
        assert_eq!(out.cells.len(), 800);
        // Second writes win verbatim in both halves.
        let home = out.stamp_report(0, 0);
        assert_eq!(home.in_chunk.len(), 256);
        assert_eq!(home.spill.len(), 144);
        fn at<'a>(half: &'a [BambooCell],
                   pos: (i32, i32, i32)) -> &'a BambooCell {
            half.iter().find(|c| c.pos == pos).unwrap()
        }
        assert_eq!(at(&home.in_chunk, (15, 64, 14)).name,
                   "minecraft:podzol");
        assert_eq!(at(&home.spill, (17, 64, 16)).name,
                   "minecraft:podzol");
        assert_eq!(at(&home.spill, (17, 64, 16))
                       .bedrock_states,
                   vec![("age_bit".to_string(),
                         StateValue::Int(1))]);
        for (ox, oz, want_in) in [
            (0, 0, 256), (2, 2, 256), (-2, -2, 256),
            (16, 16, 4), (17, 17, 1), (-18, 0, 0),
            (0, -18, 0), (i32::MAX, i32::MIN, 0),
            (i32::MIN, i32::MAX, 0),
        ] {
            let report = out.stamp_report(ox, oz);
            assert_eq!(report.in_chunk.len(), want_in,
                       "origin ({ox},{oz})");
            assert_eq!(report.total(), finals.len(),
                       "origin ({ox},{oz})");
            assert_eq!(out.spill_cells(ox, oz),
                       report.spill,
                       "origin ({ox},{oz})");
            let inside = |c: &BambooCell| {
                let (x, z) =
                    (c.pos.0 as i64, c.pos.2 as i64);
                let (ox, oz) = (ox as i64, oz as i64);
                (ox..ox + 16).contains(&x)
                    && (oz..oz + 16).contains(&z)
            };
            assert!(report.in_chunk.iter().all(&inside),
                    "origin ({ox},{oz})");
            assert!(report.spill.iter()
                        .all(|c| !inside(c)),
                    "origin ({ox},{oz})");
            // Order-exact merge reconstruction: each
            // half consumed strictly in order, every
            // final emitted exactly once, verbatim.
            let (mut i, mut j) = (0, 0);
            let mut merged = Vec::new();
            while i < report.in_chunk.len()
                || j < report.spill.len()
            {
                let take_in = j == report.spill.len()
                    || (i < report.in_chunk.len()
                        && report.in_chunk[i].pos
                            < report.spill[j].pos);
                if take_in {
                    merged.push(report.in_chunk[i].clone());
                    i += 1;
                } else {
                    merged.push(report.spill[j].clone());
                    j += 1;
                }
            }
            assert_eq!(merged, finals,
                       "origin ({ox},{oz})");
        }
        // Partitioning consumed/mutated nothing.
        assert_eq!(out.cells.len(), 800);
        assert!(out.placed);
        assert_eq!(out.stamp_report(0, 0), home);
    }

}

/// Which vanilla bamboo feature rule a biome falls
/// under. The BDS feature-rule filters decide by biome
/// tags (see the module docs for the source files);
/// `from_bedrock_biome_id` below mirrors those tags
/// for the ids worldgen emits, so bamboo jungle hills
/// (tags `bamboo` + `jungle`) land on the dense arm
/// and jungle variants without the `bamboo` tag land
/// on the sparse arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BambooDensity {
    /// Tags `bamboo` + `jungle`: noise-driven
    /// 15..=160 iterations/chunk of bamboo-then-podzol
    /// at y = heightmap.
    BambooJungle,
    /// Tag `jungle` without `bamboo`: flat 16
    /// iterations/chunk of bare bamboo (no podzol) at
    /// uniform y in [0, 2 * heightmap].
    Jungle,
    /// Neither rule applies.
    None,
}

impl BambooDensity {
    /// Arm for a Bedrock biome id as worldgen carries
    /// it, via worldgen's own constants so ids cannot
    /// drift: bamboo jungle (48) AND bamboo jungle
    /// hills (49) are dense (both carry `bamboo` +
    /// `jungle` tags in the BDS biome files); jungle
    /// (21), jungle hills (22) and sparse jungle (23)
    /// are sparse. Every other id — including legacy
    /// jungle-edge/mutated ids worldgen never emits —
    /// is `None`; a caller that gains such a biome must
    /// add its arm here from its BDS tags (dense needs
    /// BOTH `bamboo` and `jungle`), not extend this
    /// match from guesswork.
    pub(crate) fn from_bedrock_biome_id(biome: i32) -> Self {
        use crate::worldgen::{
            BIOME_BAMBOO_JUNGLE, BIOME_BAMBOO_JUNGLE_HILLS,
            BIOME_JUNGLE, BIOME_JUNGLE_HILLS,
            BIOME_SPARSE_JUNGLE,
        };
        match biome {
            BIOME_BAMBOO_JUNGLE
            | BIOME_BAMBOO_JUNGLE_HILLS => Self::BambooJungle,
            BIOME_JUNGLE | BIOME_JUNGLE_HILLS
            | BIOME_SPARSE_JUNGLE => Self::Jungle,
            _ => Self::None,
        }
    }
}

/// Dense-arm iteration bounds from the BDS formula's
/// `math.clamp(.., 15, 160)`: per-chunk dense attempts
/// always land in `BAMBOO_JUNGLE_ITERATION_RANGE`.
pub(crate) const BAMBOO_JUNGLE_MIN_ITERATIONS: u32 = 15;
pub(crate) const BAMBOO_JUNGLE_MAX_ITERATIONS: u32 = 160;
/// Dense-arm attempts per chunk, inclusive both ends
/// (146 distinct counts). The single range every
/// dense count is clamped into; callers pinning or
/// iterating dense attempts use this, not literals.
pub(crate) const BAMBOO_JUNGLE_ITERATION_RANGE:
    std::ops::RangeInclusive<u32> =
    BAMBOO_JUNGLE_MIN_ITERATIONS
        ..=BAMBOO_JUNGLE_MAX_ITERATIONS;
/// Dense formula scale: `(noise + offset) * 160`.
const BAMBOO_JUNGLE_NOISE_SCALE: f64 = 160.0;
/// Dense formula noise offset: `(noise + 0.3) * 160`.
const BAMBOO_JUNGLE_NOISE_OFFSET: f64 = 0.3;
/// Sparse-arm flat iteration count
/// (`jungle_after_surface_bamboo_feature.json`).
const JUNGLE_BAMBOO_ITERATIONS: u32 = 16;
/// `optional_podzol_feature` scatter chance as
/// written in the BDS definition (percent).
pub(crate) const BAMBOO_PODZOL_SCATTER_CHANCE_PERCENT:
    f32 = 20.0;
/// That scatter chance as the probability Horizon's
/// feature takes (0.2), derived from the percent
/// above so the two spellings cannot drift. Dense
/// arm only; the sparse arm places bare
/// `bamboo_feature` and must pass 0.0.
pub(crate) const BAMBOO_PODZOL_PROBABILITY: f32 =
    BAMBOO_PODZOL_SCATTER_CHANCE_PERCENT / 100.0;
/// Uniform x/z attempt extent `[0, 16]` from both BDS
/// rules, inclusive: 17 offsets, and offset 16 lands in
/// the neighbouring chunk's first column. Clamping to
/// 15 would change the vanilla distribution.
pub(crate) const BAMBOO_ATTEMPT_OFFSET_MIN: i32 = 0;
pub(crate) const BAMBOO_ATTEMPT_OFFSET_MAX: i32 = 16;

// Compile-time dense+sparse pins: drift in any
// BDS-derived density constant above fails the
// build itself, not only the pin tests below
// (which stay as the
// behavioural/range-membership check). Bit patterns,
// not float equality, so -0.0/rounding drift counts.
const _: () = {
    assert!(BAMBOO_JUNGLE_MIN_ITERATIONS == 15);
    assert!(BAMBOO_JUNGLE_MAX_ITERATIONS == 160);
    // 146 distinct counts, inclusive both ends.
    assert!(BAMBOO_JUNGLE_MAX_ITERATIONS
        - BAMBOO_JUNGLE_MIN_ITERATIONS
        == 145);
    // Sparse arm: flat 16, compile-pinned like the
    // dense bounds (it was previously only
    // test-pinned). It sits exactly one above the
    // dense minimum, inside the dense range, so a
    // sparse-count chunk and a near-minimum dense
    // chunk differ by podzol/y-mode, not by an
    // out-of-range attempt count.
    assert!(JUNGLE_BAMBOO_ITERATIONS == 16);
    assert!(JUNGLE_BAMBOO_ITERATIONS
        == BAMBOO_JUNGLE_MIN_ITERATIONS + 1);
    assert!(JUNGLE_BAMBOO_ITERATIONS
        < BAMBOO_JUNGLE_MAX_ITERATIONS);
    assert!(BAMBOO_JUNGLE_NOISE_SCALE.to_bits()
        == 160.0f64.to_bits());
    assert!(BAMBOO_JUNGLE_NOISE_OFFSET.to_bits()
        == 0.3f64.to_bits());
    // Exact-evaluation rewrite rests on this product
    // being exactly 48 with no rounding.
    assert!((BAMBOO_JUNGLE_NOISE_OFFSET
        * BAMBOO_JUNGLE_NOISE_SCALE)
        .to_bits()
        == 48.0f64.to_bits());
    assert!(BAMBOO_PODZOL_SCATTER_CHANCE_PERCENT
        .to_bits()
        == 20.0f32.to_bits());
    assert!(BAMBOO_PODZOL_PROBABILITY.to_bits()
        == 0.2f32.to_bits());
    assert!(BAMBOO_ATTEMPT_OFFSET_MIN == 0);
    assert!(BAMBOO_ATTEMPT_OFFSET_MAX == 16);
};

/// Which noise source feeds the dense formula's
/// `noise` input. The BDS rule samples Bedrock
/// `query.noise` at `bamboo_noise_cell`, but that
/// Perlin-simplex function/seed is not in-repo, so
/// production currently substitutes Horizon's
/// seeded surface NormalNoise at the cell centre
/// (module docs; caller in `worldgen.rs`). Naming
/// the source here keeps that substitution a
/// deliberate, test-pinned policy rather than an
/// implicit claim that the value IS `query.noise`.
/// The substitute may be wrong on every axis that
/// defines the sampled value: FUNCTION (Horizon
/// surface NormalNoise, not Bedrock's Perlin-simplex
/// `query.noise`), SEED (the surface noise's seed,
/// not `query.noise`'s unknown seed), and GEOMETRY
/// (the caller samples at cell-centre BLOCK coords
/// `(centre(cell_x), 0, centre(cell_z))`, while the
/// BDS rule calls `query.noise(cell_x, cell_z)` on
/// the cell indices themselves). Only the formula
/// constants are verbatim BDS; the resulting counts
/// are formula-on-substitute, NOT vanilla density,
/// and no vanilla claim may be made from them.
/// Flipping the
/// constant below to
/// `BedrockQueryNoise` is only honest once the
/// caller actually supplies Bedrock's noise, and
/// the pin test fails until then is deliberate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DenseBambooNoiseSource {
    /// Bedrock `query.noise` itself (not in-repo;
    /// no production caller supplies this yet).
    BedrockQueryNoise,
    /// Horizon's surface NormalNoise at the cell
    /// centre, fed to the verbatim BDS formula
    /// with no rescaling or offset: none can be
    /// derived in-repo (see
    /// `bamboo_jungle_iterations`), so the
    /// substitute is used exactly as sampled.
    /// The name carries the deviation: wrong
    /// function, wrong seed and wrong sample
    /// geometry are all possible (above), so this
    /// arm must never be read as vanilla
    /// `query.noise`.
    HorizonSurfaceNormalNoiseSubstituteUnrescaledWrongFunctionSeedGeometryPossible,
}

/// The noise source production currently feeds the
/// dense formula (see `DenseBambooNoiseSource`).
/// Consulted by `bamboo_jungle_iterations` on
/// every dense-arm count; a BDS diff on per-chunk
/// iteration counts is owed before this may claim
/// `BedrockQueryNoise` or gain a calibration.
pub(crate) const DENSE_BAMBOO_NOISE_SOURCE_POLICY:
    DenseBambooNoiseSource =
    DenseBambooNoiseSource::
        HorizonSurfaceNormalNoiseSubstituteUnrescaledWrongFunctionSeedGeometryPossible;

/// Substitute sample point in block coords: the
/// centre of noise cell `(cell_x, cell_z)` under
/// trunc division (cell c > 0 spans [80c, 80c+79],
/// c < 0 spans [80c-79, 80c], cell 0 spans
/// [-79, 79] centred on 0). This is the GEOMETRY
/// deviation made concrete: BDS calls
/// `query.noise(cell_x, cell_z)` on the cell
/// indices, production samples the substitute at
/// this centre instead -- a different point for
/// every non-zero cell (e.g. cell (1, -2) is
/// sampled at (120, -200), not (1, -2)). Cell 0's
/// centre coincides numerically with its index,
/// but function and seed still deviate there, so
/// the vanilla claim stays disallowed. Single
/// owner for the centre formula: the production
/// caller (`worldgen.rs` `bamboo_query_noise`)
/// calls this owner and its inline duplicate is
/// deleted, so no second spelling can diverge.
/// That wiring does NOT make the geometry
/// Bedrock's: sampling the substitute at this
/// centre is still not `query.noise(cell_x,
/// cell_z)`, cell 0's numerical coincidence
/// included. No
/// `allow(dead_code)`: unwiring the production
/// caller must surface as dead code, not hide.
pub(crate) const fn dense_bamboo_substitute_sample_centre(
    cell_x: i32,
    cell_z: i32,
) -> (i32, i32) {
    const fn centre(cell: i32) -> i32 {
        cell.saturating_mul(80)
            .saturating_add(40 * cell.signum())
    }
    (centre(cell_x), centre(cell_z))
}

const _: () = {
    // No deviation-axes record: the substitute
    // policy's name is the honest label (wrong
    // function, seed and geometry all possible;
    // no vanilla-density claim). Flipping the
    // policy to `BedrockQueryNoise` fails the
    // build until the caller really supplies
    // Bedrock `query.noise` and a BDS diff proves
    // the counts. Centre pins: the substitute
    // centre is not the BDS cell index for
    // non-zero cells; cell 0 coincides only
    // numerically (function/seed still deviate).
    assert!(match DENSE_BAMBOO_NOISE_SOURCE_POLICY {
        DenseBambooNoiseSource::
            HorizonSurfaceNormalNoiseSubstituteUnrescaledWrongFunctionSeedGeometryPossible =>
            true,
        DenseBambooNoiseSource::BedrockQueryNoise =>
            false,
    });
    assert!(match dense_bamboo_substitute_sample_centre(
        1, -2)
    {
        (120, -200) => true,
        _ => false,
    });
    assert!(match dense_bamboo_substitute_sample_centre(
        -1, 2)
    {
        (-120, 200) => true,
        _ => false,
    });
    assert!(match dense_bamboo_substitute_sample_centre(
        0, 0)
    {
        (0, 0) => true,
        _ => false,
    });
};

/// The noise value the dense formula consumes
/// under `policy`. Both sources pass through
/// bit-exactly today: `query.noise` needs no
/// adjustment by definition, and no rescaling or
/// offset for the NormalNoise substitute can be
/// derived in-repo, so inventing one would be a
/// silent calibration. A future BDS-derived
/// calibration lands in the substitute arm here,
/// as a deliberate, test-visible change.
fn dense_bamboo_noise_for_formula(
    noise: f32,
    policy: DenseBambooNoiseSource,
) -> f32 {
    match policy {
        DenseBambooNoiseSource::BedrockQueryNoise =>
            noise,
        DenseBambooNoiseSource::
            HorizonSurfaceNormalNoiseSubstituteUnrescaledWrongFunctionSeedGeometryPossible => {
            // Labelled substitute: wrong function,
            // seed and geometry all possible, so
            // this value is never vanilla
            // `query.noise`.
            noise
        }
    }
}

/// Noise-cell coordinates the dense formula samples:
/// `trunc(origin / 80)` per axis on the chunk origin.
/// Molang `math.trunc` and Rust integer division both
/// truncate toward zero, so negative origins map
/// toward zero (-81 -> -1), NOT to the floor cell (-2).
/// Non-zero cells span 5 chunk origins per axis, but
/// cell 0 spans origins -79..=79 — 9 chunk origins
/// (-64..=64 step 16) share one noise sample around the
/// world origin. That asymmetry is vanilla's, not a bug
/// to "fix" with floor division.
pub(crate) fn bamboo_noise_cell(
    origin_x: i32,
    origin_z: i32,
) -> (i32, i32) {
    (origin_x / 80, origin_z / 80)
}

/// Dense-arm iterations for one chunk, the BDS formula
/// verbatim: `clamp(trunc(ceil((noise + 0.3) * 160)),
/// 15, 160)` where `noise` is `query.noise` at
/// `bamboo_noise_cell` (the caller owns that noise;
/// this file does not reproduce it). `None` for a
/// non-finite noise value rather than inventing a
/// count Molang would never produce.
///
/// Substitution calibration: in production the caller
/// feeds Horizon's surface NormalNoise at the cell
/// centre instead of `query.noise` (module docs;
/// named and pinned as
/// `DENSE_BAMBOO_NOISE_SOURCE_POLICY`), and
/// this helper applies no rescaling or offset to that
/// substitute — none can be derived in-repo, because
/// neither noise's range, distribution or seed is on
/// disk. Only the formula constants above (0.3, 160,
/// 15, 160) are BDS-derived; every noise value in the
/// tests below is a synthetic probe obtained by
/// inverting this formula, NOT a sampled `query.noise`
/// output or an observed BDS iteration count. What
/// the algebra does pin, for any substitute (in
/// real-number terms; the evaluation below is exact,
/// so the interval edges themselves are pinned by
/// tests, not just midpoints): count `k` (16..=159)
/// iff noise lies in
/// the width-1/160 interval
/// `((k - 1) / 160 - 0.3, k / 160 - 0.3]`, so two
/// sources agreeing to within one interval give the
/// same count, and a noise delta of 1/160 shifts the
/// count by exactly one (in general ~160 * delta,
/// before `ceil`/clamp). Saturation is likewise
/// derived, not observed: noise <= -0.20625
/// (= 15/160 - 0.3) clamps to 15 and noise > 0.69375
/// (= 159/160 - 0.3) clamps to 160. A future BDS diff
/// therefore calibrates intervals, not exact noise:
/// an observed count identifies only its 1/160-wide
/// interval (or a saturation half-line), so no exact
/// `query.noise` value may be fitted from a count.
/// Until that diff lands the counts are
/// formula-on-substitute only: wrong function, seed
/// and sample geometry are all possible
/// and claiming
/// vanilla dense density from them would be false
/// even though the formula constants are verbatim.
fn bamboo_jungle_iterations(noise: f32) -> Option<u32> {
    // Consult the named noise-source policy: today
    // this is the unrescaled NormalNoise substitute,
    // passed through bit-exactly (see
    // `DenseBambooNoiseSource`).
    let noise = dense_bamboo_noise_for_formula(
        noise, DENSE_BAMBOO_NOISE_SOURCE_POLICY);
    if !noise.is_finite() {
        return None;
    }
    // Exact evaluation, no intermediate rounding:
    // `(noise + 0.3) * 160` is `160 * noise + 48` in
    // real numbers, and `160 * noise` is exact in f64
    // for every finite f32 `noise` (the f32 -> f64
    // widening is exact and x160 = x32 x5 needs at
    // most 27 mantissa bits), so `48 + ceil(160 *
    // noise)` is the formula's exact ceil, including
    // at integer edges and for subnormal noise. The
    // previous f32 evaluation rounded `noise + 0.3f32`
    // and the product to nearest f32 first, which
    // moved exact edges across the ceil: noise
    // -0.1875 (exact product 18) gave 19 and noise
    // -0.2f32 (exact product just under 16) gave 17.
    // `trunc` after `ceil` in the BDS spelling is a
    // no-op on the integral ceil result.
    // 48 = offset * scale exactly (0.3f64 * 160.0
    // rounds to exactly 48.0; pinned below), so the
    // named constants keep the exact evaluation.
    let raw = BAMBOO_JUNGLE_NOISE_OFFSET
        * BAMBOO_JUNGLE_NOISE_SCALE
        + (noise as f64 * BAMBOO_JUNGLE_NOISE_SCALE)
            .ceil();
    Some(raw.clamp(
        *BAMBOO_JUNGLE_ITERATION_RANGE.start() as f64,
        *BAMBOO_JUNGLE_ITERATION_RANGE.end() as f64,
    ) as u32)
}

#[cfg(all(test, feature = "g1-tests"))]
mod dense_attempts_podzol_const_pin_tests {
    use super::{
        bamboo_density_contract, bamboo_iterations,
        bamboo_jungle_iterations,
        bamboo_podzol_probability, BambooAttemptY,
        BambooDensity,
        BAMBOO_JUNGLE_ITERATION_RANGE,
        BAMBOO_JUNGLE_MAX_ITERATIONS,
        BAMBOO_JUNGLE_MIN_ITERATIONS,
        BAMBOO_JUNGLE_NOISE_OFFSET,
        BAMBOO_JUNGLE_NOISE_SCALE,
        BAMBOO_PODZOL_PROBABILITY,
        BAMBOO_PODZOL_SCATTER_CHANCE_PERCENT,
        JUNGLE_BAMBOO_ITERATIONS,
    };

    #[test]
    fn dense_attempt_range_and_formula_consts_pinned() {
        // Literals, not the constants, so drift in any
        // named dense constant fails here.
        assert_eq!(BAMBOO_JUNGLE_MIN_ITERATIONS, 15);
        assert_eq!(BAMBOO_JUNGLE_MAX_ITERATIONS, 160);
        assert_eq!(BAMBOO_JUNGLE_ITERATION_RANGE, 15..=160);
        assert_eq!(
            BAMBOO_JUNGLE_ITERATION_RANGE.clone().count(),
            146);
        assert!(BAMBOO_JUNGLE_ITERATION_RANGE.contains(&15));
        assert!(BAMBOO_JUNGLE_ITERATION_RANGE.contains(&160));
        assert!(!BAMBOO_JUNGLE_ITERATION_RANGE.contains(&14));
        assert!(!BAMBOO_JUNGLE_ITERATION_RANGE.contains(&161));
        assert_eq!(BAMBOO_JUNGLE_NOISE_SCALE.to_bits(),
                   160.0f64.to_bits());
        assert_eq!(BAMBOO_JUNGLE_NOISE_OFFSET.to_bits(),
                   0.3f64.to_bits());
        // The exact-evaluation rewrite rests on this
        // product being exactly 48, with no rounding.
        assert_eq!(
            (BAMBOO_JUNGLE_NOISE_OFFSET
                * BAMBOO_JUNGLE_NOISE_SCALE).to_bits(),
            48.0f64.to_bits());
        // Every finite noise, extremes included, lands
        // inside the named range; saturation hits both
        // range ends exactly.
        // Literal saturation counts, not range.start()/
        // end(): deriving the expectation from the range
        // constant would let a drifted range and a
        // matching clamp drift together undetected here.
        assert_eq!(bamboo_jungle_iterations(f32::MIN),
                   Some(15));
        assert_eq!(bamboo_jungle_iterations(f32::MAX),
                   Some(160));
        for m in -1024..=1024i32 {
            let count = bamboo_jungle_iterations(
                m as f32 / 512.0).expect("finite noise");
            assert!(BAMBOO_JUNGLE_ITERATION_RANGE
                .contains(&count), "m {m} count {count}");
            // Exact counts at points already in this
            // sweep (noise = m/512, count =
            // clamp(48 + ceil(160 * noise), 15, 160)):
            // range membership alone would pass a
            // formula returning any in-range count.
            // m -106/-105 straddle leaving the 15
            // floor, m 355/356 straddle reaching 160.
            let exact = match m {
                -1024 | -106 => Some(15),
                -105 => Some(16),
                0 => Some(48),
                355 => Some(159),
                356 | 1024 => Some(160),
                _ => None,
            };
            if let Some(exact) = exact {
                assert_eq!(count, exact, "m {m}");
            }
        }
    }

    #[test]
    fn dense_count_bounds_at_noise_extremes_pinned() {
        // The 15/160 bounds are saturation plateaus
        // across the whole finite extreme tail, not
        // values reached only at `f32::MIN`/`MAX`
        // themselves (pinned above): one ulp inward
        // from each finite extreme, the largest
        // power-of-two magnitudes, and every decade
        // down to +-2 all clamp to the same literal
        // bound, through both the formula helper and
        // the arm dispatcher production counts use.
        // A clamp applied before the x160 scale, or
        // an f32 product overflowing to infinity and
        // then being refused/clamped differently,
        // would break the tail rows while leaving
        // the MIN/MAX rows green.
        assert_eq!(f32::MIN.to_bits(), 0xff7f_ffff);
        assert_eq!(f32::MAX.to_bits(), 0x7f7f_ffff);
        for noise in [
            f32::MIN,
            f32::from_bits(f32::MIN.to_bits() - 1),
            f32::from_bits(0xff00_0000), // -2^127
            -1.0e38,
            -1.0e30,
            -1.0e10,
            -2.0,
        ] {
            assert!(noise.is_finite(), "noise {noise}");
            assert_eq!(
                bamboo_jungle_iterations(noise),
                Some(15), "noise {noise}");
            assert_eq!(
                bamboo_iterations(
                    BambooDensity::BambooJungle, noise),
                Some(15), "noise {noise}");
        }
        for noise in [
            f32::MAX,
            f32::from_bits(f32::MAX.to_bits() - 1),
            f32::from_bits(0x7f00_0000), // 2^127
            1.0e38,
            1.0e30,
            1.0e10,
            2.0,
        ] {
            assert!(noise.is_finite(), "noise {noise}");
            assert_eq!(
                bamboo_jungle_iterations(noise),
                Some(160), "noise {noise}");
            assert_eq!(
                bamboo_iterations(
                    BambooDensity::BambooJungle, noise),
                Some(160), "noise {noise}");
        }
        // Just beyond the finite extremes sits
        // infinity, which is refused rather than
        // clamped into either bound: the bounds are
        // for finite noise only, so no count is
        // invented at the true extremes.
        assert_eq!(
            bamboo_jungle_iterations(f32::INFINITY),
            None);
        assert_eq!(
            bamboo_jungle_iterations(
                f32::NEG_INFINITY),
            None);
        // The opposite extreme, smallest normal
        // magnitude, does not saturate at all:
        // ceil(160 * MIN_POSITIVE) is 1 (count 49),
        // its negation's ceil is 0 (count 48), so
        // the bounds come from saturation, not from
        // any magnitude threshold near zero.
        assert_eq!(
            bamboo_jungle_iterations(
                f32::MIN_POSITIVE),
            Some(49));
        assert_eq!(
            bamboo_jungle_iterations(
                -f32::MIN_POSITIVE),
            Some(48));
    }

    #[test]
    fn dense_count_noise_extremes_exponent_mantissa_sweep_pinned() {
        // The extreme-tail pin above samples decades
        // and the finite endpoints; it cannot see a
        // defect that only bites at an unsampled
        // exponent/mantissa edge (an f32 product
        // overflowing at large exponents, subnormals
        // flushing to zero, or a sign slip in the
        // ceil). Sweep EVERY finite exponent field
        // with zero, minimal, mid and maximal
        // mantissas, both signs, in ascending
        // magnitude order: positive counts never
        // decrease and never drop below the zero-
        // noise count 48, negative counts never
        // increase and never rise above 48, and
        // magnitude >= 1 (exponent field >= 127)
        // is fully saturated at the literal bounds
        // through the production dispatcher too.
        let mut prev_pos = 0u32;
        let mut prev_neg = u32::MAX;
        for exp in 0..=254u32 {
            for mantissa in
                [0u32, 1, 0x0040_0000, 0x007f_ffff]
            {
                let bits = (exp << 23) | mantissa;
                let pos = f32::from_bits(bits);
                let neg = f32::from_bits(bits | 0x8000_0000);
                assert!(pos.is_finite() && neg.is_finite(),
                        "bits {bits:#010x}");
                let pos_count =
                    bamboo_jungle_iterations(pos)
                        .expect("finite noise");
                let neg_count =
                    bamboo_jungle_iterations(neg)
                        .expect("finite noise");
                assert!((15..=160).contains(&pos_count),
                        "bits {bits:#010x} {pos_count}");
                assert!((15..=160).contains(&neg_count),
                        "bits {bits:#010x} {neg_count}");
                assert!(pos_count >= prev_pos
                        && pos_count >= 48,
                        "bits {bits:#010x} {pos_count}");
                assert!(neg_count <= prev_neg
                        && neg_count <= 48,
                        "bits {bits:#010x} {neg_count}");
                prev_pos = pos_count;
                prev_neg = neg_count;
                if exp >= 127 {
                    assert_eq!(pos_count, 160,
                               "bits {bits:#010x}");
                    assert_eq!(neg_count, 15,
                               "bits {bits:#010x}");
                    assert_eq!(
                        bamboo_iterations(
                            BambooDensity::BambooJungle,
                            pos),
                        Some(160), "bits {bits:#010x}");
                    assert_eq!(
                        bamboo_iterations(
                            BambooDensity::BambooJungle,
                            neg),
                        Some(15), "bits {bits:#010x}");
                }
                if exp == 0 {
                    assert_eq!(pos_count,
                               if mantissa == 0 { 48 }
                               else { 49 },
                               "bits {bits:#010x}");
                    assert_eq!(neg_count, 48,
                               "bits {bits:#010x}");
                }
            }
        }
        assert_eq!((prev_pos, prev_neg), (160, 15));
        // Subnormal/normal transition is seamless:
        // largest subnormal and smallest normal
        // give the same counts on both signs.
        for bits in [0x007f_ffffu32, 0x0080_0000] {
            assert_eq!(
                bamboo_jungle_iterations(
                    f32::from_bits(bits)),
                Some(49), "bits {bits:#010x}");
            assert_eq!(
                bamboo_jungle_iterations(
                    f32::from_bits(bits | 0x8000_0000)),
                Some(48), "bits {bits:#010x}");
        }
    }

    #[test]
    fn dense_podzol_probability_consts_pinned() {
        assert_eq!(
            BAMBOO_PODZOL_SCATTER_CHANCE_PERCENT.to_bits(),
            20.0f32.to_bits());
        // Derived percent/100 is bit-exactly 0.2f32, the
        // threshold Horizon's podzol draw compares to.
        assert_eq!(BAMBOO_PODZOL_PROBABILITY.to_bits(),
                   0.2f32.to_bits());
        assert_eq!(
            (BAMBOO_PODZOL_SCATTER_CHANCE_PERCENT / 100.0)
                .to_bits(),
            BAMBOO_PODZOL_PROBABILITY.to_bits());
        // Dense arm carries it; sparse/no-rule are +0.0,
        // through both the helper and the contract.
        assert_eq!(
            bamboo_podzol_probability(
                BambooDensity::BambooJungle).to_bits(),
            BAMBOO_PODZOL_PROBABILITY.to_bits());
        for arm in [BambooDensity::Jungle,
                    BambooDensity::None] {
            assert_eq!(bamboo_podzol_probability(arm)
                .to_bits(), 0.0f32.to_bits(), "{arm:?}");
        }
        let dense = bamboo_density_contract(
            BambooDensity::BambooJungle, 0.0)
            .expect("finite noise");
        assert!(BAMBOO_JUNGLE_ITERATION_RANGE
            .contains(&dense.iterations));
        assert_eq!(dense.podzol_probability.to_bits(),
                   BAMBOO_PODZOL_PROBABILITY.to_bits());
    }

    #[test]
    fn sparse_count_and_cross_arm_bounds_pinned() {
        // Sparse literal, not derived from the dense
        // constants: flat 16 attempts, exactly one
        // above the dense floor and 144 below the
        // dense ceiling, hence inside 15..=160.
        assert_eq!(JUNGLE_BAMBOO_ITERATIONS, 16);
        assert_eq!(JUNGLE_BAMBOO_ITERATIONS,
                   BAMBOO_JUNGLE_MIN_ITERATIONS + 1);
        assert_eq!(BAMBOO_JUNGLE_MAX_ITERATIONS
                   - JUNGLE_BAMBOO_ITERATIONS, 144);
        assert!(BAMBOO_JUNGLE_ITERATION_RANGE
            .contains(&JUNGLE_BAMBOO_ITERATIONS));
        // Direct helper, noise never consulted on
        // the sparse/no-rule arms (even non-finite),
        // while dense saturation straddles sparse:
        // floor 15 < 16 < ceiling 160.
        for noise in [f32::MIN, 0.0, f32::MAX,
                      f32::NAN, f32::INFINITY] {
            assert_eq!(
                bamboo_iterations(
                    BambooDensity::Jungle, noise),
                Some(16), "noise {noise}");
            assert_eq!(
                bamboo_iterations(
                    BambooDensity::None, noise),
                Some(0), "noise {noise}");
        }
        assert_eq!(bamboo_iterations(
            BambooDensity::BambooJungle, f32::MIN),
            Some(15));
        assert_eq!(bamboo_iterations(
            BambooDensity::BambooJungle, f32::MAX),
            Some(160));
        // Podzol gap between arms is the full dense
        // probability: 0.2 - (+0.0), bit-exact, and
        // back-converting it lands on the documented
        // 20.0 percent scatter chance.
        let gap = bamboo_podzol_probability(
            BambooDensity::BambooJungle)
            - bamboo_podzol_probability(
                BambooDensity::Jungle);
        assert_eq!(gap.to_bits(), 0.2f32.to_bits());
        assert_eq!((gap * 100.0).to_bits(),
                   20.0f32.to_bits());
    }

    #[test]
    fn contract_at_saturation_pins_all_arms_together() {
        // The pins above check helpers/constants
        // separately; production consumes the bundled
        // contract, so pin that bundle at saturation,
        // where a cross-arm mix (dense count with
        // sparse podzol/y, or vice versa) would pass
        // every helper pin. Dense floor/ceiling:
        // 15 / 160, podzol 0.2 bits, heightmap y.
        for (noise, iterations) in
            [(f32::MIN, 15), (f32::MAX, 160)]
        {
            let dense = bamboo_density_contract(
                BambooDensity::BambooJungle, noise)
                .expect("finite noise");
            assert_eq!(dense.iterations, iterations,
                       "noise {noise}");
            assert_eq!(dense.podzol_probability.to_bits(),
                       0.2f32.to_bits(), "noise {noise}");
            assert_eq!(dense.attempt_y,
                       Some(BambooAttemptY::Heightmap));
        }
        // Dense count equal to sparse flat 16 (low
        // saturation-edge literal) is still dense:
        // podzol/y must not follow the count.
        let dense16 = bamboo_density_contract(
            BambooDensity::BambooJungle, -0.20625)
            .expect("finite noise");
        assert_eq!(dense16.iterations, 16);
        assert_eq!(dense16.podzol_probability.to_bits(),
                   0.2f32.to_bits());
        assert_eq!(dense16.attempt_y,
                   Some(BambooAttemptY::Heightmap));
        // Sparse/no-rule ignore noise entirely,
        // extremes/non-finite included: flat 16 / 0,
        // podzol +0.0 bits (never -0.0), own y-mode.
        for noise in [f32::MIN, f32::MAX, f32::NAN,
                      f32::INFINITY, f32::NEG_INFINITY]
        {
            let sparse = bamboo_density_contract(
                BambooDensity::Jungle, noise)
                .expect("sparse ignores noise");
            assert_eq!(sparse.iterations, 16,
                       "noise {noise}");
            assert_eq!(
                sparse.podzol_probability.to_bits(),
                0.0f32.to_bits(), "noise {noise}");
            assert_eq!(
                sparse.attempt_y,
                Some(BambooAttemptY::
                    UniformZeroToTwiceHeightmap));
            let none = bamboo_density_contract(
                BambooDensity::None, noise)
                .expect("no-rule ignores noise");
            assert_eq!(none.iterations, 0,
                       "noise {noise}");
            assert_eq!(none.podzol_probability.to_bits(),
                       0.0f32.to_bits(), "noise {noise}");
            assert_eq!(none.attempt_y, None);
        }
        // Saturation is a plateau through the
        // contract, not one extreme point: below the
        // low edge stays 15, at/above the high
        // literal stays 160, podzol unchanged.
        for noise in [-1.0f32, -0.5, -0.25] {
            let dense = bamboo_density_contract(
                BambooDensity::BambooJungle, noise)
                .expect("finite noise");
            assert_eq!(
                (dense.iterations,
                 dense.podzol_probability.to_bits()),
                (15, 0.2f32.to_bits()), "noise {noise}");
        }
        for noise in [0.69375f32, 1.0, 2.0] {
            let dense = bamboo_density_contract(
                BambooDensity::BambooJungle, noise)
                .expect("finite noise");
            assert_eq!(
                (dense.iterations,
                 dense.podzol_probability.to_bits()),
                (160, 0.2f32.to_bits()), "noise {noise}");
        }
        // Edge-adjacent f32s and plateau points
        // through the full contract bundle: one ulp
        // past the low literal is the first true
        // 15, one ulp below the high literal is
        // still 159, and -0.25 / 1.0 sit on the
        // plateaus. The plateau rows above omit
        // attempt_y, so a y-mode flip at saturation
        // would pass them; pin it here with the
        // count and podzol bits together.
        for (noise, iterations) in [
            (f32::from_bits(
                (-0.20625f32).to_bits() + 1), 15),
            (f32::from_bits(
                0.69375f32.to_bits() - 1), 159),
            (-0.25, 15),
            (1.0, 160),
        ] {
            let dense = bamboo_density_contract(
                BambooDensity::BambooJungle, noise)
                .expect("finite noise");
            assert_eq!(
                (dense.iterations,
                 dense.podzol_probability.to_bits(),
                 dense.attempt_y),
                (iterations, 0.2f32.to_bits(),
                 Some(BambooAttemptY::Heightmap)),
                "noise {noise}");
        }
        // Sparse/no-rule at the exact dense edge
        // literals and their outer ulps: noise that
        // saturates (or nearly saturates) the dense
        // arm must not leak into the other arms'
        // bundles at the very same noise values.
        for noise in [
            -0.20625f32,
            0.69375,
            f32::from_bits(
                (-0.20625f32).to_bits() + 1),
            f32::from_bits(
                0.69375f32.to_bits() - 1),
        ] {
            let sparse = bamboo_density_contract(
                BambooDensity::Jungle, noise)
                .expect("sparse ignores noise");
            assert_eq!(
                (sparse.iterations,
                 sparse.podzol_probability.to_bits(),
                 sparse.attempt_y),
                (16, 0.0f32.to_bits(),
                 Some(BambooAttemptY::
                     UniformZeroToTwiceHeightmap)),
                "noise {noise}");
            let none = bamboo_density_contract(
                BambooDensity::None, noise)
                .expect("no-rule ignores noise");
            assert_eq!(
                (none.iterations,
                 none.podzol_probability.to_bits(),
                 none.attempt_y),
                (0, 0.0f32.to_bits(), None),
                "noise {noise}");
        }
        // At non-finite noise the dense arm refuses
        // outright rather than saturating into a
        // fabricated 15/160 bundle, unlike the
        // sparse/no-rule bundles pinned above.
        for noise in [f32::NAN, f32::INFINITY,
                      f32::NEG_INFINITY] {
            assert_eq!(
                bamboo_density_contract(
                    BambooDensity::BambooJungle, noise),
                None, "noise {noise}");
        }
    }

    #[test]
    fn dense_edge_ulp_plateau_bundles_pinned() {
        // Full bundle (count, podzol bits, y-mode),
        // not count alone, at +-2 ulp around both
        // saturation-edge literals. Neither literal
        // is exact in f32: -0.20625f32 sits just
        // above the real -0.20625 (raw count 16,
        // not yet saturated) and 0.69375f32 just
        // above the real 0.69375 (raw count 160).
        // For the negative literal +ulp moves away
        // from zero onto the 15 plateau; for the
        // positive literal -ulp moves toward zero
        // back to 159. Each crossing steps by
        // exactly one count, with podzol/y fixed.
        assert_eq!((-0.20625f32).to_bits(),
                   0xbe53_3333);
        assert_eq!(0.69375f32.to_bits(),
                   0x3f31_999a);
        for (noise, iterations) in [
            (f32::from_bits(0xbe53_3331), 16),
            (f32::from_bits(0xbe53_3332), 16),
            (-0.20625, 16),
            (f32::from_bits(0xbe53_3334), 15),
            (f32::from_bits(0xbe53_3335), 15),
            (f32::from_bits(0x3f31_9998), 159),
            (f32::from_bits(0x3f31_9999), 159),
            (0.69375, 160),
            (f32::from_bits(0x3f31_999b), 160),
            (f32::from_bits(0x3f31_999c), 160),
            // Plateau interiors, same full bundle:
            // saturation holds well past the edges,
            // not only in the ulp neighbourhood.
            (-2.0, 15),
            (-1.0, 15),
            (-0.5, 15),
            (-0.25, 15),
            (0.75, 160),
            (1.0, 160),
            (2.0, 160),
        ] {
            let dense = bamboo_density_contract(
                BambooDensity::BambooJungle, noise)
                .expect("finite noise");
            assert_eq!(
                (dense.iterations,
                 dense.podzol_probability.to_bits(),
                 dense.attempt_y),
                (iterations, 0.2f32.to_bits(),
                 Some(BambooAttemptY::Heightmap)),
                "noise {noise} bits {:#010x}",
                noise.to_bits());
            // Bundle count is the formula helper's
            // count at the same noise: no second
            // clamp/rounding in the contract path.
            assert_eq!(
                bamboo_jungle_iterations(noise),
                Some(iterations),
                "noise {noise} bits {:#010x}",
                noise.to_bits());
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod dense_noise_source_policy_tests {
    use super::{
        bamboo_jungle_iterations, bamboo_noise_cell,
        dense_bamboo_noise_for_formula,
        dense_bamboo_substitute_sample_centre,
        DenseBambooNoiseSource,
        DENSE_BAMBOO_NOISE_SOURCE_POLICY,
    };

    #[test]
    fn dense_noise_source_is_named_substitute() {
        // Honesty pin: production does NOT feed
        // Bedrock `query.noise` (not in-repo); it
        // feeds Horizon's surface NormalNoise,
        // unrescaled. Flipping this constant
        // without changing the caller to supply
        // real `query.noise` (or a BDS-derived
        // calibration) must fail here first.
        assert_eq!(
            DENSE_BAMBOO_NOISE_SOURCE_POLICY,
            DenseBambooNoiseSource::
                HorizonSurfaceNormalNoiseSubstituteUnrescaledWrongFunctionSeedGeometryPossible);
        assert_ne!(
            DENSE_BAMBOO_NOISE_SOURCE_POLICY,
            DenseBambooNoiseSource::BedrockQueryNoise);
        // Geometry deviation is concrete, not just
        // a label: BDS samples
        // `query.noise(cell_x, cell_z)` on the cell
        // indices, the caller samples the
        // substitute at cell-centre block coords
        // (single owner, not a test-local closure).
        assert_eq!(bamboo_noise_cell(80, -160),
                   (1, -2));
        assert_eq!(
            dense_bamboo_substitute_sample_centre(
                1, -2),
            (120, -200));
        assert_ne!((1, -2), (120, -200));
        // Every non-zero cell centre differs from
        // its index on that axis; cell 0 coincides
        // numerically yet function/seed still
        // deviate, so no vanilla claim follows.
        for cell in -8..=8i32 {
            let (cx, cz) =
                dense_bamboo_substitute_sample_centre(
                    cell, cell);
            assert_eq!(cx, cz, "cell {cell}");
            if cell == 0 {
                assert_eq!(cx, 0);
            } else {
                assert_ne!(cx, cell, "cell {cell}");
                assert_eq!(cx.signum(), cell.signum(),
                           "cell {cell}");
            }
        }
        // Unrescaled means bit-exact pass-through
        // under the production policy, including
        // signed zero, subnormals and non-finite
        // values (the formula then refuses the
        // latter; no count is invented).
        for bits in [
            0x0000_0000u32, // +0.0
            0x8000_0000,    // -0.0
            0x0000_0001,    // smallest subnormal
            (-0.20625f32).to_bits(),
            0.3f32.to_bits(),
            f32::INFINITY.to_bits(),
            f32::NEG_INFINITY.to_bits(),
            0x7fc0_0001, // NaN payload
        ] {
            let noise = f32::from_bits(bits);
            assert_eq!(
                dense_bamboo_noise_for_formula(
                    noise,
                    DENSE_BAMBOO_NOISE_SOURCE_POLICY)
                    .to_bits(),
                bits, "bits {bits:#010x}");
        }
        // And the counts are exactly the verbatim
        // formula's on synthetic probes (inverted
        // from the formula, not sampled noise):
        // the policy layer changes no behaviour.
        for (noise, expect) in [
            (-1.0f32, Some(15)),
            (-0.2, Some(16)),
            (0.0, Some(48)),
            (0.25, Some(88)),
            (1.0, Some(160)),
            (f32::NAN, None),
            (f32::INFINITY, None),
        ] {
            assert_eq!(
                bamboo_jungle_iterations(noise), expect,
                "noise {noise}");
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod saturation_edge_tests {
    use super::{
        bamboo_jungle_iterations, bamboo_noise_cell,
        BambooDensity,
    };

    #[test]
    fn saturation_thresholds_straddled_by_f32() {
        // The documented saturation thresholds are
        // real numbers (-0.20625 and 0.69375); neither
        // is dyadic, so the nearest f32 to each lies
        // strictly above it. The low literal therefore
        // still counts 16, not the clamped 15, and
        // only the next f32 down (bits + 1 on a
        // negative) reaches 15; symmetrically the
        // high literal already counts 160 and only
        // the next f32 down counts 159. Pinning the
        // literals alone would misstate both edges.
        let low = -0.20625f32;
        assert_eq!(bamboo_jungle_iterations(low),
                   Some(16));
        assert_eq!(
            bamboo_jungle_iterations(
                f32::from_bits(low.to_bits() + 1)),
            Some(15));
        let high = 0.69375f32;
        assert_eq!(bamboo_jungle_iterations(high),
                   Some(160));
        assert_eq!(
            bamboo_jungle_iterations(
                f32::from_bits(high.to_bits() - 1)),
            Some(159));
    }

    #[test]
    fn ceil_integer_edges_and_subnormals_exact() {
        // Exact integer edge: -0.1875 is dyadic and
        // 160 * -0.1875 = -30 exactly, so the count is
        // 48 - 30 = 18. The old f32 evaluation rounded
        // the sum/product first and gave 19 here; one
        // ulp toward zero crosses the ceil to 19, one
        // ulp away stays at 18 (ceil of just under
        // -30 is still -30).
        let edge = -0.1875f32;
        assert_eq!(bamboo_jungle_iterations(edge),
                   Some(18));
        assert_eq!(
            bamboo_jungle_iterations(
                f32::from_bits(edge.to_bits() - 1)),
            Some(19));
        assert_eq!(
            bamboo_jungle_iterations(
                f32::from_bits(edge.to_bits() + 1)),
            Some(18));
        // Zero and signed zero sit on the integer 48;
        // the smallest positive subnormal is strictly
        // above it, so its ceil steps up to 49, while
        // the negative subnormal's ceil is 0 and the
        // count stays 48. A trunc/floor evaluation or
        // an f32 product flushing subnormals to zero
        // would collapse all four to one count.
        assert_eq!(bamboo_jungle_iterations(0.0),
                   Some(48));
        assert_eq!(bamboo_jungle_iterations(-0.0),
                   Some(48));
        assert_eq!(
            bamboo_jungle_iterations(f32::from_bits(1)),
            Some(49));
        assert_eq!(
            bamboo_jungle_iterations(
                f32::from_bits(0x8000_0001)),
            Some(48));
    }

    #[test]
    fn slice_helpers_at_i32_extremes() {
        // Truncation toward zero at the extremes, with
        // no overflow: i32::MIN / 80 and i32::MAX / 80
        // are both 26843545 in magnitude.
        assert_eq!(
            bamboo_noise_cell(i32::MIN, i32::MAX),
            (-26_843_545, 26_843_545));
        // Extreme biome ids match no arm.
        assert_eq!(
            BambooDensity::from_bedrock_biome_id(
                i32::MIN),
            BambooDensity::None);
        assert_eq!(
            BambooDensity::from_bedrock_biome_id(
                i32::MAX),
            BambooDensity::None);
    }

    #[test]
    fn nan_payloads_never_become_dense_iterations() {
        use super::bamboo_density_contract;
        // Only the canonical `f32::NAN` is pinned
        // elsewhere. A noise source can hand back any
        // NaN bit pattern (either sign, minimal or
        // maximal payload); every one is non-finite,
        // so the dense arm must refuse it rather than
        // clamp a NaN ceil into a fabricated count,
        // while the noise-independent sparse arm
        // keeps its flat 16 iterations.
        for bits in [
            0x7f80_0001u32, // smallest positive payload
            0x7fc0_0000,    // canonical quiet NaN
            0x7fff_ffff,    // largest positive payload
            0xffc0_0000,    // negative quiet NaN
            0xffff_ffff,    // negative, largest payload
        ] {
            let noise = f32::from_bits(bits);
            assert!(noise.is_nan(), "bits {bits:#010x}");
            assert_eq!(
                bamboo_jungle_iterations(noise), None,
                "bits {bits:#010x}");
            assert_eq!(
                bamboo_density_contract(
                    BambooDensity::BambooJungle, noise),
                None, "bits {bits:#010x}");
            assert_eq!(
                bamboo_density_contract(
                    BambooDensity::Jungle, noise)
                    .map(|c| c.iterations),
                Some(16), "bits {bits:#010x}");
        }
    }

    #[test]
    fn slice_contract_and_geometry_at_extremes() {
        use super::{
            bamboo_arm_present_in_attempt_footprint,
            bamboo_attempt_column, bamboo_density_contract,
            bamboo_sparse_y_extent,
        };
        // Non-finite noise is not only NaN: infinities
        // must not clamp into a dense-arm count, while
        // the arms that never consult noise stay flat.
        for noise in [f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(
                bamboo_density_contract(
                    BambooDensity::BambooJungle, noise),
                None);
            assert_eq!(
                bamboo_density_contract(
                    BambooDensity::Jungle, noise)
                    .map(|c| c.iterations),
                Some(16));
            assert_eq!(
                bamboo_density_contract(
                    BambooDensity::None, noise)
                    .map(|c| c.iterations),
                Some(0));
        }
        // Extreme offsets are outside [0, 16], never
        // wrapped into the footprint by the addition.
        for offset in [i32::MIN, -1, 17, i32::MAX] {
            assert_eq!(
                bamboo_attempt_column(0, 0, offset, 0),
                None);
            assert_eq!(
                bamboo_attempt_column(0, 0, 0, offset),
                None);
        }
        assert_eq!(bamboo_sparse_y_extent(i32::MIN), None);
        // The presence gate probes each of the 17x17
        // footprint columns exactly once when absent,
        // and stops at the first match: a duplicate or
        // 16x16-only scan changes both counts.
        let mut probes = 0;
        assert!(!bamboo_arm_present_in_attempt_footprint(
            32, -48, BambooDensity::BambooJungle,
            |_, _| { probes += 1; 1 }));
        assert_eq!(probes, 289);
        probes = 0;
        assert!(bamboo_arm_present_in_attempt_footprint(
            32, -48, BambooDensity::BambooJungle,
            |x, z| {
                probes += 1;
                if (x, z) == (32, -48) { 48 } else { 1 }
            }));
        assert_eq!(probes, 1);
    }

    #[test]
    fn footprint_gate_scan_order_and_last_column() {
        use super::bamboo_arm_present_in_attempt_footprint;
        // Scan is x-major (offset_x outer, offset_z
        // inner) with short-circuit: a lone match at
        // offset (1, 16) is the 34th probe (17 for
        // offset_x=0, then z=0..=16), where a z-major
        // scan would reach it at probe 18. Probe order
        // is observable through the caller's biome_at,
        // so pin it rather than only absent/first.
        let mut probes = 0;
        assert!(bamboo_arm_present_in_attempt_footprint(
            32, -48, BambooDensity::BambooJungle,
            |x, z| {
                probes += 1;
                if (x, z) == (33, -32) { 48 } else { 1 }
            }));
        assert_eq!(probes, 34);
        // A match only in the very last probed column
        // (offset 16,16 corner) is still present and
        // costs the full 289 probes: an off-by-one
        // dropping the final row/column would report
        // absent here while passing the absent count.
        probes = 0;
        assert!(bamboo_arm_present_in_attempt_footprint(
            32, -48, BambooDensity::BambooJungle,
            |x, z| {
                probes += 1;
                if (x, z) == (48, -32) { 49 } else { 1 }
            }));
        assert_eq!(probes, 289);
        // The sparse arm short-circuits identically on
        // its own biome id (21) and does not stop at a
        // dense column (48) probed earlier.
        probes = 0;
        assert!(bamboo_arm_present_in_attempt_footprint(
            32, -48, BambooDensity::Jungle,
            |x, z| {
                probes += 1;
                match (x, z) {
                    (32, -48) => 48,
                    (32, -47) => 21,
                    _ => 1,
                }
            }));
        assert_eq!(probes, 2);
    }

    #[test]
    fn footprint_gate_skips_overflow_columns_unprobed() {
        use super::bamboo_arm_present_in_attempt_footprint;
        // Documented contract: columns whose origin +
        // offset overflows i32 are skipped, never
        // probed. Origin x = i32::MAX - 8 keeps only
        // offsets 0..=8 (9 columns) in range while
        // origin z = i32::MIN keeps all 17 rows, so an
        // absent arm costs 9 * 17 = 153 probes; a
        // wrapping addition would instead probe the
        // wrapped negative columns and report 289.
        let mut probes = 0;
        assert!(!bamboo_arm_present_in_attempt_footprint(
            i32::MAX - 8, i32::MIN,
            BambooDensity::BambooJungle,
            |_, _| { probes += 1; 1 }));
        assert_eq!(probes, 153);
        // The last in-range column (i32::MAX,
        // i32::MIN + 16) is still probed and counts:
        // it is the final (153rd) probe in x-major
        // scan order, so skipping must not drop the
        // boundary column itself.
        probes = 0;
        assert!(bamboo_arm_present_in_attempt_footprint(
            i32::MAX - 8, i32::MIN,
            BambooDensity::BambooJungle,
            |x, z| {
                probes += 1;
                if (x, z) == (i32::MAX, i32::MIN + 16) {
                    48
                } else {
                    1
                }
            }));
        assert_eq!(probes, 153);
        // Corner origin (i32::MAX, i32::MAX): only
        // offset (0, 0) is in range on either axis, so
        // exactly one column is ever probed.
        probes = 0;
        assert!(!bamboo_arm_present_in_attempt_footprint(
            i32::MAX, i32::MAX,
            BambooDensity::BambooJungle,
            |_, _| { probes += 1; 1 }));
        assert_eq!(probes, 1);
        probes = 0;
        assert!(bamboo_arm_present_in_attempt_footprint(
            i32::MAX, i32::MAX,
            BambooDensity::BambooJungle,
            |x, z| {
                probes += 1;
                if (x, z) == (i32::MAX, i32::MAX) {
                    49
                } else {
                    1
                }
            }));
        assert_eq!(probes, 1);
    }

    #[test]
    fn attempt_and_sparse_extent_overflow_edges_exact() {
        use super::{
            bamboo_attempt_column, bamboo_sparse_y_extent,
        };
        // The last origin whose full offset-16 spill
        // column still fits is i32::MAX - 16, landing
        // exactly on i32::MAX; one origin step further
        // the same offset overflows and yields no
        // column. Pin both axes separately, with the
        // other axis asymmetric, so an axis swap or a
        // saturating (rather than checked) addition
        // cannot pass: saturation would return
        // i32::MAX for the overflowing case too.
        assert_eq!(
            bamboo_attempt_column(
                i32::MAX - 16, -48, 16, 3),
            Some((i32::MAX, -45)));
        assert_eq!(
            bamboo_attempt_column(
                i32::MAX - 15, -48, 16, 3),
            None);
        assert_eq!(
            bamboo_attempt_column(
                32, i32::MAX - 16, 3, 16),
            Some((35, i32::MAX)));
        assert_eq!(
            bamboo_attempt_column(
                32, i32::MAX - 15, 3, 16),
            None);
        // Sparse y extent doubling boundary: the
        // largest heightmap whose double fits is
        // i32::MAX / 2 (extent top i32::MAX - 1, since
        // i32::MAX is odd); one step higher the double
        // overflows and no extent is invented. The
        // existing pins cover only 0, 64, -1 and
        // i32::MAX, so a saturating multiply would
        // pass them while inventing a top of i32::MAX
        // for every heightmap above the boundary.
        assert_eq!(
            bamboo_sparse_y_extent(i32::MAX / 2),
            Some((0, i32::MAX - 1)));
        assert_eq!(
            bamboo_sparse_y_extent(i32::MAX / 2 + 1),
            None);
    }

    #[test]
    fn contract_probability_bits_are_exact_and_positive_zero(
    ) {
        use super::{
            bamboo_density_contract,
            bamboo_podzol_probability,
        };
        // `BambooDensityContract` derives `PartialEq`,
        // and f32 equality cannot tell +0.0 from -0.0,
        // so the whole-contract pins elsewhere would
        // pass with a sign-negative sparse/no-rule
        // probability. Horizon's decode rejects a
        // sign-negative probability outright (see
        // `bamboo_probability_json`); that helper
        // normalises at its own boundary, but the
        // contract is the integrator-facing bundle and
        // its probability must already be +0.0 at the
        // source, not rely on every consumer spelling
        // it through the JSON helper. Pin the bits:
        // dense is exactly the 0.2f32 bit pattern, the
        // other arms are exactly +0.0.
        let dense = bamboo_density_contract(
            BambooDensity::BambooJungle, 0.0)
            .expect("finite noise");
        assert_eq!(
            dense.podzol_probability.to_bits(),
            0.2f32.to_bits());
        for arm in [
            BambooDensity::Jungle,
            BambooDensity::None,
        ] {
            let contract =
                bamboo_density_contract(arm, f32::NAN)
                    .expect("arm ignores noise");
            assert_eq!(
                contract.podzol_probability.to_bits(),
                0.0f32.to_bits(),
                "{arm:?} probability must be +0.0");
            assert_eq!(
                bamboo_podzol_probability(arm).to_bits(),
                0.0f32.to_bits(),
                "{arm:?} probability must be +0.0");
        }
    }

    #[test]
    fn noise_cell_chunk_origin_grouping() {
        // Production callers pass chunk origins
        // (multiples of 16), so the grouping that
        // decides which chunks share one noise sample
        // is over those origins, not arbitrary points:
        // trunc-toward-zero makes cell 0 span the 9
        // origins -64..=64 while every non-zero cell
        // spans exactly 5 (cell 1 is 80..=144, cell -1
        // is -144..=-80). Floor division would give
        // cell 0 only 0..=64 and shift every negative
        // grouping by one cell, changing which chunks
        // share a dense-arm count near the origin.
        use std::collections::BTreeMap;
        let mut per_cell: BTreeMap<i32, usize> =
            BTreeMap::new();
        for origin in (-480..=480).step_by(16) {
            let (cell, _) =
                bamboo_noise_cell(origin, 0);
            *per_cell.entry(cell).or_default() += 1;
        }
        // Cells -5..=5 are fully inside the sweep;
        // the partial edge cells +-6 are excluded.
        for cell in -5..=5 {
            let expect = if cell == 0 { 9 } else { 5 };
            assert_eq!(per_cell[&cell], expect,
                       "cell {cell}");
        }
        // Boundary origins on both axes at once, so
        // an axis swap cannot pass either.
        assert_eq!(bamboo_noise_cell(144, -160),
                   (1, -2));
        assert_eq!(bamboo_noise_cell(160, -144),
                   (2, -1));
    }

    #[test]
    fn iterations_match_integer_oracle_on_dyadic_grid() {
        // Independent oracle in integer arithmetic:
        // for noise = m / 1024 (exact in f32) the
        // formula is 48 + ceil(160m / 1024)
        // = 48 + ceil(5m / 32), clamped to 15..=160.
        // Ceil of a possibly negative numerator is
        // -floor(-5m / 32); div_euclid is floor for a
        // positive divisor. This grid is twice as fine
        // as the histogram sweep elsewhere and checks
        // every sample against the oracle rather than
        // bucket totals, so a ceil sign error on
        // negative noise or a scale slip that merely
        // permutes buckets still fails.
        for m in -1024..=1024i32 {
            let noise = m as f32 / 1024.0;
            let ceil = -((-5 * m).div_euclid(32));
            let expect =
                (48 + ceil).clamp(15, 160) as u32;
            assert_eq!(
                bamboo_jungle_iterations(noise),
                Some(expect), "m {m} noise {noise}");
        }
    }
}

/// Podzol probability as JSON number text for
/// Horizon's `BambooFeature::from_json`, which parses
/// the text as f64 and casts to f32 (round-to-nearest
/// at both steps). Ten significant decimal digits
/// (`{:.9e}`) pin the value far inside half an f32
/// ulp, so that parse/cast returns the exact f32
/// bits passed in — including 0, 1, subnormals and
/// one-ulp neighbours of the dense arm's 0.2 — rather
/// than depending on `Display`'s shortest spelling
/// surviving the double rounding. Callers validate
/// finiteness/range before formatting. The one
/// deliberate exception to exact bits is `-0.0`: it
/// passes every range check, but Horizon's decode
/// rejects a sign-negative probability outright, so
/// it is spelled as `+0.0` here at the boundary
/// instead of depending on each caller to normalise
/// it first (the sparse arm's 0.0 must never surface
/// as a decode error).
fn bamboo_probability_json(podzol_probability: f32) -> String {
    let podzol_probability = if podzol_probability == 0.0 {
        0.0
    } else {
        podzol_probability
    };
    format!("{{\"probability\":{podzol_probability:.9e}}}")
}

#[cfg(all(test, feature = "g1-tests"))]
mod bamboo_probability_json_edge_tests {
    use super::bamboo_probability_json;

    #[test]
    fn boundaries_and_exponent_sweep_round_trip() {
        // Exact boundary spellings: 1.0 in particular
        // must not round up past the decode's range
        // check, and 0.0 must stay sign-positive.
        assert_eq!(bamboo_probability_json(0.0),
                   "{\"probability\":0.000000000e0}");
        assert_eq!(bamboo_probability_json(1.0),
                   "{\"probability\":1.000000000e0}");
        // `horizon_bamboo_place` accepts any validated
        // probability in [0, 1] (non-finite and
        // out-of-range values error before this helper
        // is reached), and the decoded feature is
        // cached under the input's bits, so the JSON
        // text must return the exact bits at every
        // magnitude -- not only near the dense arm's
        // 0.2. Sweep every exponent field (subnormals
        // and the subnormal/normal transition
        // included) with edge/alternating mantissas;
        // a precision cut in the format would shift
        // the podzol threshold for some of these.
        for exponent in 0..=127u32 {
            for mantissa in
                [0, 1, 0x0040_0000, 0x0055_5555,
                 0x007f_ffff]
            {
                let probability = f32::from_bits(
                    (exponent << 23) | mantissa);
                if probability > 1.0 {
                    continue;
                }
                let json =
                    bamboo_probability_json(probability);
                let text = json
                    .strip_prefix("{\"probability\":")
                    .and_then(|t| t.strip_suffix('}'))
                    .expect("probability json shape");
                assert!(!text.starts_with('-'),
                        "sign-negative {json}");
                let parsed = text.parse::<f64>()
                    .expect("probability parses as f64")
                    as f32;
                assert_eq!(parsed.to_bits(),
                           probability.to_bits(),
                           "probability {probability} \
                            via {json}");
            }
        }
    }
}

/// Iterations per chunk for a density arm. `noise` is
/// only consulted on the dense arm; the sparse arm is
/// flat and `None` is zero regardless of noise.
fn bamboo_iterations(
    density: BambooDensity,
    noise: f32,
) -> Option<u32> {
    match density {
        BambooDensity::BambooJungle => {
            bamboo_jungle_iterations(noise)
        }
        BambooDensity::Jungle => {
            Some(JUNGLE_BAMBOO_ITERATIONS)
        }
        BambooDensity::None => Some(0),
    }
}

/// Podzol probability to pass `horizon_bamboo_place`
/// for a density arm: 0.2 on the dense arm (the
/// aggregate's optional podzol), 0.0 elsewhere (the
/// sparse arm has no podzol feature at all).
fn bamboo_podzol_probability(
    density: BambooDensity,
) -> f32 {
    match density {
        BambooDensity::BambooJungle => {
            BAMBOO_PODZOL_PROBABILITY
        }
        BambooDensity::Jungle | BambooDensity::None => 0.0,
    }
}

/// How an attempt's y is drawn, per BDS rule. The
/// heightmap value itself is the caller's
/// `query.heightmap(worldx, worldz)` at the attempt
/// column; this file does not adjust it toward its
/// first-air origin convention (see module docs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BambooAttemptY {
    /// Dense arm: y = heightmap, exactly.
    Heightmap,
    /// Sparse arm: y uniform over
    /// `[0, 2 * heightmap]` (`bamboo_sparse_y_extent`).
    UniformZeroToTwiceHeightmap,
}

/// One arm's full density contract, bundled so the
/// integrator cannot mix arms: iterations, podzol
/// probability and attempt-y mode always move together.
/// `attempt_y` is `None` only when no rule applies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BambooDensityContract {
    pub(crate) iterations: u32,
    pub(crate) podzol_probability: f32,
    pub(crate) attempt_y: Option<BambooAttemptY>,
}

/// The contract for a density arm. `None` only on the
/// dense arm with non-finite noise (no count invented);
/// the sparse and no-rule arms ignore `noise` entirely,
/// including NaN, exactly as their BDS rules do.
pub(crate) fn bamboo_density_contract(
    density: BambooDensity,
    noise: f32,
) -> Option<BambooDensityContract> {
    let attempt_y = match density {
        BambooDensity::BambooJungle => {
            Some(BambooAttemptY::Heightmap)
        }
        BambooDensity::Jungle => {
            Some(BambooAttemptY::UniformZeroToTwiceHeightmap)
        }
        BambooDensity::None => None,
    };
    Some(BambooDensityContract {
        iterations: bamboo_iterations(density, noise)?,
        podzol_probability: bamboo_podzol_probability(density),
        attempt_y,
    })
}

/// Attempt column for a chunk origin plus uniform
/// offsets over the inclusive `[0, 16]` extent. `None`
/// for an offset outside the extent or a column that
/// overflows `i32` — never clamped or wrapped, since
/// either would silently change the distribution.
pub(crate) fn bamboo_attempt_column(
    origin_x: i32,
    origin_z: i32,
    offset_x: i32,
    offset_z: i32,
) -> Option<(i32, i32)> {
    let extent =
        BAMBOO_ATTEMPT_OFFSET_MIN..=BAMBOO_ATTEMPT_OFFSET_MAX;
    if !extent.contains(&offset_x)
        || !extent.contains(&offset_z)
    {
        return None;
    }
    Some((
        origin_x.checked_add(offset_x)?,
        origin_z.checked_add(offset_z)?,
    ))
}

/// Presence gate for one density arm over the whole
/// attempt footprint: true iff some column an attempt
/// can land on — the inclusive 17x17 extent, including
/// the offset-16 east column, south row and corner in
/// the neighbouring chunks — carries `arm`. Gating on
/// the chunk's own 16x16 columns alone is a defect:
/// when only an offset-16 spill column matches, the
/// arm is skipped entirely even though the landed-
/// column biome filter would accept attempts landing
/// there (and the skipped iterations' draws never
/// shift the shared stream). The gate must therefore
/// cover exactly the columns `bamboo_attempt_column`
/// can return; overflow columns are skipped, never
/// probed. `None` arm has no rule and is never
/// present, without probing. No seed/draw behaviour
/// is defined here — this only decides whether the
/// arm's loop runs at all.
pub(crate) fn bamboo_arm_present_in_attempt_footprint(
    origin_x: i32,
    origin_z: i32,
    arm: BambooDensity,
    mut biome_at: impl FnMut(i32, i32) -> i32,
) -> bool {
    if arm == BambooDensity::None {
        return false;
    }
    (BAMBOO_ATTEMPT_OFFSET_MIN..=BAMBOO_ATTEMPT_OFFSET_MAX)
        .any(|offset_x| {
            (BAMBOO_ATTEMPT_OFFSET_MIN
                ..=BAMBOO_ATTEMPT_OFFSET_MAX)
                .any(|offset_z| {
                    bamboo_attempt_column(
                        origin_x, origin_z,
                        offset_x, offset_z)
                    .is_some_and(|(x, z)| {
                        BambooDensity::
                            from_bedrock_biome_id(
                                biome_at(x, z)) == arm
                    })
                })
        })
}

/// Sparse-arm y extent `[0, 2 * heightmap]`, inclusive.
/// `None` when the heightmap is negative (the extent
/// inverts; Molang's uniform draw there is not
/// reproduced on disk, so no range is invented) or when
/// doubling overflows.
pub(crate) fn bamboo_sparse_y_extent(
    heightmap: i32,
) -> Option<(i32, i32)> {
    if heightmap < 0 {
        return None;
    }
    Some((0, heightmap.checked_mul(2)?))
}

/// Named heightmap policy: how the attempt-origin
/// reading and the podzol-disc reading relate on a
/// submerged column. The two readings on disk differ,
/// and neither in-repo source settles whether they
/// should:
///
/// * Podzol disc (Horizon, settled): the disc stamps
///   at `height(WorldSurface, x, z) - 1`
///   (`crates/horizon-world/src/worldgen/bamboo.rs`),
///   and WorldSurface counts every non-air cell as
///   opaque (`HeightmapType::is_opaque` is `!is_air`
///   in `crates/horizon-world/src/heightmap.rs`), so
///   water raises the surface: over a column top at
///   50 with water to `SEA_LEVEL - 1`, the first-air
///   surface is `SEA_LEVEL` and the disc target is
///   the top water cell, which is not replaceable.
///   The caller's overlay-first disc scan encodes
///   exactly this floor: base top
///   `max(raw_overlay_top, height, SEA_LEVEL - 1)`,
///   then descending through reader-air (overlay
///   air, or heightfield air above the top at/above
///   sea level; unknown-id overlay cells read
///   through to the heightfield).
/// * Attempt origin (BDS, unsettled): both rules
///   read `query.heightmap(variable.worldx,
///   variable.worldz)` (dense y = heightmap, sparse
///   y uniform over `[0, 2 * heightmap]`;
///   `tools/bds-compare/bds/definitions/
///   feature_rules/{bamboo_jungle,jungle}_after_
///   surface_bamboo_feature.json`), but no in-repo
///   definition says what that query returns over
///   water. The production caller scans it with NO
///   sea-level floor (`decorate_bamboo` in
///   `src/worldgen.rs`): base top
///   `max(raw_overlay_top, col.height)`, descending
///   through the same reader-air as the disc, so a
///   submerged dense origin lands inside the water
///   (exactly `col.height + 1`, the local
///   `bamboo_heightmap`, only when no overlay cell
///   raises or carves the centre column). The ONE
///   difference between the two production scans
///   is therefore the disc base's `SEA_LEVEL - 1`
///   floor; raw-overlay raising, reader-air descent
///   and the `MIN_Y` descent stop are shared.
///
/// Until a BDS diff settles the query, the current
/// split is the named policy below, not an accident
/// to silently "fix" in either direction: flooring
/// the attempt origin would change the sparse draw
/// bound (`[0, 2 * heightmap]`) and hence the shared
/// stream on every submerged sparse column, while
/// un-flooring the disc would contradict Horizon's
/// WorldSurface predicate. The divergence is pinned
/// by `heightmap_policy_divergence_tests`: on a
/// submerged column the dense body writes nothing
/// and draws nothing under either origin (water
/// fails the air gate; air over water fails
/// survival), so only the `placed` flag and the
/// sparse extent diverge; overlay carves/raises
/// can erase or move the divergence column by
/// column, pinned exactly by
/// `scan_readings_pin_the_one_floor_difference`.
/// Both readings come from the single production
/// owner `bamboo_heightmap_scan_readings`, so the
/// sea-level floor exists in exactly one place and
/// the two sides cannot drift apart by separate
/// edits. (The former bare-column helper/accessors
/// were deleted: they duplicated the scan's
/// no-overlay case with zero production callers.) The production caller
/// (`decorate_bamboo` in `src/worldgen.rs`) already
/// reads BOTH fields from this owner -- centre
/// column's `attempt_heightmap`, each disc column's
/// `podzol_surface_y` -- supplying only each
/// column's height, raw overlay top and reader-air
/// predicate; its local base/descent copies are
/// deleted. Flipping the policy constant is then
/// the whole change if the BDS diff proves the
/// query counts water.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // SeaFlooredBoth: BDS-diff-pending alternative, tests only
pub(crate) enum BambooHeightmapPolicy {
    /// Current production split: attempt heightmap
    /// is the column top + 1 (no floor), podzol
    /// surface is sea-floored (Horizon WorldSurface).
    AttemptTopPlusOnePodzolSeaFloored,
    /// Alternative if BDS proves `query.heightmap`
    /// counts water like WorldSurface: the attempt
    /// heightmap is sea-floored too, so both
    /// readings agree on every column.
    SeaFlooredBoth,
}

/// The policy production currently implements (see
/// `BambooHeightmapPolicy`); flipping this is owed
/// a BDS diff on `query.heightmap` over water.
pub(crate) const BAMBOO_HEIGHTMAP_POLICY:
    BambooHeightmapPolicy =
    BambooHeightmapPolicy::
        AttemptTopPlusOnePodzolSeaFloored;

/// Both heightmap readings for one heightfield
/// column, from the single helper below. Keeping
/// them in one value is the reconciliation: a
/// caller (or a test) sees the attempt origin and
/// the podzol-disc surface side by side, and any
/// divergence between them is the named policy's,
/// never two independently edited formulas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BambooHeightmapReadings {
    /// `query.heightmap` reading: dense attempt
    /// origin y, and the value the sparse extent
    /// `[0, 2 * heightmap]` doubles.
    pub(crate) attempt_heightmap: i32,
    /// Podzol-disc first-air surface y (Horizon
    /// WorldSurface); the disc stamps one below it.
    pub(crate) podzol_surface_y: i32,
}

/// Both readings for one column of the production
/// overlay scan, under the named policy: the exact
/// reconciliation of the attempt-origin scan and
/// the podzol-disc surface scan. They share every
/// step except one base floor:
///
/// * shared base: `max(raw_overlay_top,
///   column_height)`, where `raw_overlay_top` is
///   the highest KNOWN non-air overlay cell in the
///   column (`None` if none; overlay air and
///   unknown-id overlay cells never raise it);
/// * podzol base additionally floors at
///   `SEA_LEVEL - 1` (Horizon WorldSurface: water
///   is non-air), attempt base does not under the
///   current policy, and does under
///   `SeaFlooredBoth` (attempt then equals the
///   disc surface exactly);
/// * shared descent: from the base, step down
///   while `top > min_y && reader_air(top)`, then
///   answer `top` if it still reads air (descent
///   stopped at `min_y`) else `top + 1` saturating
///   (the caller's scan saturates at `i32::MAX`).
///
/// `reader_air(y)` is the caller's predicate:
/// overlay air reads air, a known non-air overlay
/// cell does not, and no/unknown-id overlay reads
/// through to heightfield air (`y > column_height
/// && y >= SEA_LEVEL`). With no overlay this
/// reduces to the closed form (attempt top + 1,
/// podzol sea-floored, saturating at `i32::MAX`);
/// with overlay
/// it pins what the bare column cannot:
/// a carve through the water column lowers the
/// disc surface to the attempt reading, a non-air
/// overlay cell inside the water raises only the
/// attempt reading, and one above sea level
/// raises both together.
/// Owner split: this function alone owns the base,
/// descent and floor; the caller owns only overlay
/// enumeration and predicate classification, and
/// the two fields are not interchangeable (attempt
/// is the centre column's origin/extent value,
/// podzol is a disc column's surface). Pinned
/// exhaustively by
/// `scan_owner_exhaustive_submerged_dry_canopy`.
pub(crate) fn bamboo_heightmap_scan_readings(
    column_height: i32,
    raw_overlay_top: Option<i32>,
    min_y: i32,
    policy: BambooHeightmapPolicy,
    reader_air: impl Fn(i32) -> bool,
) -> BambooHeightmapReadings {
    let scan = |base_top: i32| {
        let mut top = base_top;
        while top > min_y && reader_air(top) {
            top -= 1;
        }
        if reader_air(top) {
            top
        } else {
            top.saturating_add(1)
        }
    };
    let attempt_base = raw_overlay_top
        .unwrap_or(i32::MIN)
        .max(column_height);
    let podzol_surface_y = scan(
        attempt_base.max(crate::config::SEA_LEVEL - 1));
    let attempt_heightmap = match policy {
        BambooHeightmapPolicy::
            AttemptTopPlusOnePodzolSeaFloored =>
        {
            scan(attempt_base)
        }
        BambooHeightmapPolicy::SeaFlooredBoth =>
            podzol_surface_y,
    };
    BambooHeightmapReadings {
        attempt_heightmap,
        podzol_surface_y,
    }
}

/// Test-only bare-column readings, delegating to
/// the production scan owner with no overlay and
/// the heightfield-air predicate. These were
/// production helpers with zero production callers
/// (deleted from the production surface); the pins
/// keep their exact semantics, including refusing
/// the overflowing `i32::MAX` top the production
/// scan saturates.
#[cfg(all(test, feature = "g1-tests"))]
fn bamboo_heightmap_readings(
    column_height: i32,
    policy: BambooHeightmapPolicy,
) -> Option<BambooHeightmapReadings> {
    if column_height == i32::MAX {
        return None;
    }
    Some(bamboo_heightmap_scan_readings(
        column_height, None, -64, policy,
        |y| y > column_height
            && y >= crate::config::SEA_LEVEL))
}

#[cfg(all(test, feature = "g1-tests"))]
mod heightmap_policy_divergence_tests {
    use super::*;
    use crate::features::LegacyRandom;

    #[test]
    fn submerged_one_floor_difference_attempt51_disc63() {
        // The one-floor difference, named in one place:
        // submerged column top 50 (water 51..=62,
        // SEA_LEVEL 63). Current policy: attempt
        // heightmap 51 (top + 1, no floor, inside the
        // water), podzol-disc surface 63 (sea-floored,
        // Horizon WorldSurface) -- a difference of
        // exactly the 12-cell water depth, caused by
        // the disc side's single SEA_LEVEL - 1 base
        // floor and nothing else. Under SeaFlooredBoth
        // the attempt side takes that same floor and
        // both readings are equal at 63; the disc
        // reading does not move when the policy flips.
        // Pinned on every reading shape at once (bare
        // helper, both fields, divergence, and the
        // production overlay scan with no overlay) so
        // no shape can drift from the others.
        assert_eq!(crate::config::SEA_LEVEL, 63);
        let current = bamboo_heightmap_readings(
            50, BAMBOO_HEIGHTMAP_POLICY).unwrap();
        assert_eq!(current.attempt_heightmap, 51);
        assert_eq!(current.podzol_surface_y, 63);
        assert_eq!(
            current.podzol_surface_y
                - current.attempt_heightmap,
            12);
        assert_eq!(
            bamboo_heightmap_readings(
                50, BAMBOO_HEIGHTMAP_POLICY).map(|r| r.attempt_heightmap),
            Some(51));
        assert_eq!(bamboo_heightmap_readings(
            50, BAMBOO_HEIGHTMAP_POLICY)
            .map(|r| r.podzol_surface_y), Some(63));
        assert_eq!(
            bamboo_heightmap_readings(50, BAMBOO_HEIGHTMAP_POLICY).and_then(|r| (r.attempt_heightmap != r.podzol_surface_y).then_some((r.attempt_heightmap, r.podzol_surface_y))),
            Some((51, 63)));
        let floored = bamboo_heightmap_readings(
            50, BambooHeightmapPolicy::SeaFlooredBoth)
            .unwrap();
        assert_eq!(floored.attempt_heightmap, 63);
        assert_eq!(floored.podzol_surface_y, 63);
        assert_eq!(
            floored.attempt_heightmap,
            floored.podzol_surface_y);
        assert_eq!(
            bamboo_heightmap_readings(
                50,
                BambooHeightmapPolicy::SeaFlooredBoth).map(|r| r.attempt_heightmap),
            Some(63));
        // Production scan shape, no overlay: identical
        // readings under both policies.
        let reader_air = |y: i32| {
            y > 50 && y >= crate::config::SEA_LEVEL
        };
        assert_eq!(
            bamboo_heightmap_scan_readings(
                50, None, -64, BAMBOO_HEIGHTMAP_POLICY,
                reader_air),
            current);
        assert_eq!(
            bamboo_heightmap_scan_readings(
                50, None, -64,
                BambooHeightmapPolicy::SeaFlooredBoth,
                reader_air),
            floored);
    }

    #[test]
    fn attempt_vs_disc_stamp_target_submerged() {
        // Three distinct y's, not two: on a submerged
        // column the attempt origin is unfloored
        // (top + 1, inside the water), the podzol
        // surface is sea-floored first air
        // (SEA_LEVEL), and the disc actually stamps
        // one BELOW that surface -- the top water
        // cell, SEA_LEVEL - 1. So surface - attempt
        // is the full water depth, while stamp
        // target - attempt is one less; conflating
        // surface with stamp target overstates the
        // attempt/disc gap by exactly one on every
        // submerged column, however deep. The stamp
        // target is pinned by the sea floor alone:
        // it does not move as the top drops, only
        // the attempt side does. At the shore and
        // on dry land the readings agree, so the
        // stamp target sits exactly one below the
        // attempt origin (the soil cell itself).
        assert_eq!(crate::config::SEA_LEVEL, 63);
        for (top, attempt, surface, stamp) in [
            (50, 51, 63, 62),
            (61, 62, 63, 62),
            (0, 1, 63, 62),
            (-64, -63, 63, 62),
            (62, 63, 63, 62),
            (70, 71, 71, 70),
        ] {
            let readings = bamboo_heightmap_readings(
                top, BAMBOO_HEIGHTMAP_POLICY).unwrap();
            assert_eq!(
                readings.attempt_heightmap, attempt,
                "attempt top {top}");
            assert_eq!(
                readings.podzol_surface_y, surface,
                "surface top {top}");
            assert_eq!(
                readings.podzol_surface_y - 1, stamp,
                "stamp top {top}");
            if top < crate::config::SEA_LEVEL - 1 {
                assert_eq!(
                    stamp,
                    crate::config::SEA_LEVEL - 1,
                    "sea-floored stamp top {top}");
                assert_eq!(
                    surface - attempt,
                    crate::config::SEA_LEVEL - 1 - top,
                    "water depth top {top}");
                assert_eq!(
                    stamp - attempt,
                    surface - attempt - 1,
                    "stamp gap top {top}");
            } else {
                assert_eq!(attempt, surface,
                           "agree top {top}");
                assert_eq!(stamp, attempt - 1,
                           "soil stamp top {top}");
            }
        }
        // Flipping policy moves the attempt origin
        // up to the surface (63), never the stamp
        // target: the disc still stamps the top
        // water cell at 62, one below the floored
        // origin, exactly as on dry land.
        let floored = bamboo_heightmap_readings(
            50, BambooHeightmapPolicy::SeaFlooredBoth)
            .unwrap();
        assert_eq!(floored.attempt_heightmap, 63);
        assert_eq!(floored.podzol_surface_y - 1, 62);
        assert_eq!(
            floored.attempt_heightmap
                - (floored.podzol_surface_y - 1),
            1);
    }

    #[test]
    fn scan_readings_pin_the_one_floor_difference() {
        // Production scan shape (MIN_Y = -64): the
        // attempt and disc scans differ ONLY by the
        // disc base floor SEA_LEVEL - 1 = 62. Each
        // reader_air below is the caller's predicate
        // for the stated overlay over the stated top.
        let want = |attempt_heightmap, podzol_surface_y| {
            BambooHeightmapReadings {
                attempt_heightmap,
                podzol_surface_y,
            }
        };
        // No overlay: scan == bare-column readings
        // on every column class, submerged included.
        for top in [-64, 50, 61, 62, 63, 100] {
            assert_eq!(
                bamboo_heightmap_scan_readings(
                    top, None, -64,
                    BAMBOO_HEIGHTMAP_POLICY,
                    |y| y > top
                        && y >= crate::config::SEA_LEVEL),
                bamboo_heightmap_readings(
                    top, BAMBOO_HEIGHTMAP_POLICY)
                    .unwrap(),
                "no-overlay top {top}");
        }
        // Submerged top 50, no overlay: attempt 51
        // (in the water), disc surface 63; flipping
        // the policy moves only the attempt side.
        assert_eq!(
            bamboo_heightmap_scan_readings(
                50, None, -64, BAMBOO_HEIGHTMAP_POLICY,
                |y| y > 50
                    && y >= crate::config::SEA_LEVEL),
            want(51, 63));
        assert_eq!(
            bamboo_heightmap_scan_readings(
                50, None, -64,
                BambooHeightmapPolicy::SeaFlooredBoth,
                |y| y > 50
                    && y >= crate::config::SEA_LEVEL),
            want(63, 63));
        // Overlay air carved through the whole water
        // column (51..=62): the disc descent falls
        // through the carve to the dirt at 50, so
        // both readings are 51 -- the carve, not the
        // policy, erases the divergence. A carve of
        // only the top water cell stops on water at
        // 61: disc surface 62, attempt still 51.
        assert_eq!(
            bamboo_heightmap_scan_readings(
                50, None, -64, BAMBOO_HEIGHTMAP_POLICY,
                |y| (51..=62).contains(&y)
                    || y >= crate::config::SEA_LEVEL),
            want(51, 51));
        assert_eq!(
            bamboo_heightmap_scan_readings(
                50, None, -64, BAMBOO_HEIGHTMAP_POLICY,
                |y| y == 62
                    || y >= crate::config::SEA_LEVEL),
            want(51, 62));
        // Known non-air overlay inside the water at
        // 55 raises only the attempt base: 56 vs the
        // floored disc 63. The same cell above sea
        // level (stalk top 70) raises both: 71/71.
        assert_eq!(
            bamboo_heightmap_scan_readings(
                50, Some(55), -64,
                BAMBOO_HEIGHTMAP_POLICY,
                |y| y != 55
                    && y >= crate::config::SEA_LEVEL),
            want(56, 63));
        assert_eq!(
            bamboo_heightmap_scan_readings(
                50, Some(70), -64,
                BAMBOO_HEIGHTMAP_POLICY,
                |y| y != 70
                    && y >= crate::config::SEA_LEVEL),
            want(71, 71));
        // Overlay air carving the land top itself
        // (top 70 carved): both descents stop on 69,
        // both readings 70, one below the bare
        // column reading 71.
        assert_eq!(
            bamboo_heightmap_scan_readings(
                70, None, -64, BAMBOO_HEIGHTMAP_POLICY,
                |y| y >= 70),
            want(70, 70));
        // Unknown-id overlay (say at 70 over top 65)
        // never raises the raw base and reads through
        // to heightfield air: both readings 66, as
        // if the cell were absent.
        assert_eq!(
            bamboo_heightmap_scan_readings(
                65, None, -64, BAMBOO_HEIGHTMAP_POLICY,
                |y| y > 65
                    && y >= crate::config::SEA_LEVEL),
            want(66, 66));
        // Descent stop and saturation mirror the
        // caller scan: all-air stops at min_y itself
        // (answered as-is), and a non-air i32::MAX
        // base saturates instead of wrapping (the
        // bare-column helper refuses that top).
        assert_eq!(
            bamboo_heightmap_scan_readings(
                -64, None, -64, BAMBOO_HEIGHTMAP_POLICY,
                |_| true),
            want(-64, -64));
        assert_eq!(
            bamboo_heightmap_scan_readings(
                i32::MAX, None, -64,
                BAMBOO_HEIGHTMAP_POLICY, |_| false),
            want(i32::MAX, i32::MAX));
    }


    #[test]
    fn scan_owner_exhaustive_submerged_dry_canopy() {
        // Owner semantics, pinned with a realistic
        // caller predicate: overlay air reads air, a
        // known non-air overlay cell does not, and
        // no/unknown-id overlay reads through to
        // heightfield air (`y > col && y >= SEA_LEVEL`);
        // `raw_overlay_top` is the max known non-air
        // overlay y. This fn is the sole owner of
        // base/descent/floor: under the current
        // `AttemptTopPlusOnePodzolSeaFloored` policy
        // only the podzol base is floored at
        // `SEA_LEVEL - 1`, so the fields diverge
        // exactly when the shared base is below the
        // shore and the floored descent stops above
        // the attempt reading. Every case also pins
        // `SeaFlooredBoth` = (podzol, podzol): flipping
        // policy moves only the attempt field, never
        // the disc surface. Cases: submerged (bare,
        // underground/in-water/at-shore/above-sea
        // overlay, partial/full carves, canopy over
        // carved water), shore, and dry (bare,
        // below-top overlay, floating/contiguous
        // canopy, carve under canopy, deep carve).
        assert_eq!(
            BAMBOO_HEIGHTMAP_POLICY,
            BambooHeightmapPolicy::
                AttemptTopPlusOnePodzolSeaFloored);
        let want = |attempt_heightmap, podzol_surface_y| {
            BambooHeightmapReadings {
                attempt_heightmap,
                podzol_surface_y,
            }
        };
        let check = |col: i32, nonair: &[i32],
                     air: &[i32], attempt: i32,
                     podzol: i32| {
            let run = |policy| {
                bamboo_heightmap_scan_readings(
                    col,
                    nonair.iter().copied().max(),
                    -64, policy,
                    |y| {
                        if air.contains(&y) {
                            true
                        } else if nonair.contains(&y) {
                            false
                        } else {
                            y > col
                                && y >= crate::config::
                                    SEA_LEVEL
                        }
                    })
            };
            assert_eq!(
                run(BAMBOO_HEIGHTMAP_POLICY),
                want(attempt, podzol),
                "col {col} nonair {nonair:?}");
            assert_eq!(
                run(BambooHeightmapPolicy::
                    SeaFlooredBoth),
                want(podzol, podzol),
                "floored col {col} nonair {nonair:?}");
        };
        check(50, &[], &[], 51, 63);
        check(50, &[40], &[], 51, 63);
        check(50, &[55], &[], 56, 63);
        check(50, &[61], &[], 62, 63);
        check(50, &[62], &[], 63, 63);
        check(50, &[63], &[], 64, 64);
        check(50, &[70], &[], 71, 71);
        check(50, &[55], &(56..=62).collect::<Vec<_>>(), 56, 56);
        check(50, &[], &(60..=62).collect::<Vec<_>>(), 51, 60);
        check(50, &[], &(50..=62).collect::<Vec<_>>(), 50, 50);
        check(50, &[], &(-64..=62).collect::<Vec<_>>(), -64, -64);
        check(50, &[70], &(51..=62).collect::<Vec<_>>(), 71, 71);
        check(50, &[55, 70], &[], 71, 71);
        check(-64, &[], &[], -63, 63);
        check(-64, &[0], &[], 1, 63);
        check(-64, &[62], &[], 63, 63);
        check(61, &[], &[], 62, 63);
        check(62, &[], &[], 63, 63);
        check(63, &[], &[], 64, 64);
        check(62, &[70], &[], 71, 71);
        check(62, &[], &[62], 62, 62);
        check(63, &[], &[63], 63, 63);
        check(70, &[], &[], 71, 71);
        check(70, &[65], &[], 71, 71);
        check(70, &[75], &[], 76, 76);
        check(70, &[71, 72, 73, 74, 75], &[], 76, 76);
        check(70, &[75], &[70], 76, 76);
        check(70, &[], &(68..=70).collect::<Vec<_>>(), 68, 68);
        check(70, &[], &[70], 70, 70);
        check(100, &[110], &[], 111, 111);
        check(100, &[], &(90..=100).collect::<Vec<_>>(), 90, 90);
        // Exhaustive grid invariants over every
        // column class x overlay-top class x single
        // carve class (conflicting same-cell states
        // skipped): attempt never exceeds podzol;
        // bases at/above the shore (dry column or
        // canopy reaching it) agree exactly; the
        // podzol field is policy-stable.
        for col in -64..=100 {
            for raw in [
                None, Some(col - 5), Some(50),
                Some(55), Some(61), Some(62),
                Some(63), Some(75), Some(110),
            ] {
                for carve in
                    [None, Some(col), Some(62), Some(70)]
                {
                    if carve.is_some() && carve == raw {
                        continue;
                    }
                    let run = |policy| {
                        bamboo_heightmap_scan_readings(
                            col, raw, -64, policy,
                            |y| {
                                if Some(y) == carve {
                                    true
                                } else if Some(y) == raw {
                                    false
                                } else {
                                    y > col
                                        && y >= crate::
                                            config::SEA_LEVEL
                                }
                            })
                    };
                    let cur = run(BAMBOO_HEIGHTMAP_POLICY);
                    let floored = run(
                        BambooHeightmapPolicy::
                            SeaFlooredBoth);
                    assert!(
                        cur.attempt_heightmap
                            <= cur.podzol_surface_y,
                        "col {col} raw {raw:?}                          carve {carve:?}: {cur:?}");
                    assert_eq!(
                        floored,
                        want(cur.podzol_surface_y,
                             cur.podzol_surface_y),
                        "col {col} raw {raw:?}                          carve {carve:?}");
                    if col.max(raw.unwrap_or(i32::MIN))
                        >= crate::config::SEA_LEVEL - 1
                    {
                        assert_eq!(
                            cur.attempt_heightmap,
                            cur.podzol_surface_y,
                            "shore-base col {col}                              raw {raw:?} carve {carve:?}");
                    }
                }
            }
            // No overlay, every column: exact closed
            // form (attempt top + 1 unfloored, podzol
            // sea-floored), divergence = water depth.
            let bare = bamboo_heightmap_scan_readings(
                col, None, -64, BAMBOO_HEIGHTMAP_POLICY,
                |y| y > col
                    && y >= crate::config::SEA_LEVEL);
            assert_eq!(
                bare,
                want(col + 1,
                     col.max(crate::config::SEA_LEVEL - 1)
                         + 1),
                "bare col {col}");
        }
    }

    #[test]
    fn divergence_is_exactly_submerged_columns() {
        // SEA_LEVEL is 63: a column top at 62 (shore)
        // already reads 63 both ways, and land above
        // agrees; only tops below 62 diverge, by
        // exactly the water depth. The alternative
        // policy agrees with the disc everywhere.
        assert_eq!(crate::config::SEA_LEVEL, 63);
        for (top, attempt, surface) in [
            (50, 51, 63),
            (61, 62, 63),
            (62, 63, 63),
            (63, 64, 64),
            (100, 101, 101),
            (-64, -63, 63),
        ] {
            assert_eq!(
                bamboo_heightmap_readings(
                    top, BAMBOO_HEIGHTMAP_POLICY).map(|r| r.attempt_heightmap),
                Some(attempt), "top {top}");
            assert_eq!(
                bamboo_heightmap_readings(
                    top, BAMBOO_HEIGHTMAP_POLICY)
                    .map(|r| r.podzol_surface_y),
                Some(surface), "top {top}");
            assert_eq!(
                bamboo_heightmap_readings(
                    top,
                    BambooHeightmapPolicy::
                        SeaFlooredBoth).map(|r| r.attempt_heightmap),
                Some(surface), "top {top}");
            assert_eq!(
                bamboo_heightmap_readings(top, BAMBOO_HEIGHTMAP_POLICY).and_then(|r| (r.attempt_heightmap != r.podzol_surface_y).then_some((r.attempt_heightmap, r.podzol_surface_y))),
                (attempt != surface)
                    .then_some((attempt, surface)),
                "top {top}");
        }
        // Overflow is refused, never wrapped to a
        // plausible-looking surface.
        assert_eq!(
            bamboo_heightmap_readings(
                i32::MAX, BAMBOO_HEIGHTMAP_POLICY).map(|r| r.attempt_heightmap),
            None);
        assert_eq!(
            bamboo_heightmap_readings(
                i32::MAX, BAMBOO_HEIGHTMAP_POLICY)
                .map(|r| r.podzol_surface_y), None);
        assert_eq!(
            bamboo_heightmap_readings(i32::MAX, BAMBOO_HEIGHTMAP_POLICY).and_then(|r| (r.attempt_heightmap != r.podzol_surface_y).then_some((r.attempt_heightmap, r.podzol_surface_y))),
            None);
        // The sparse extent is where the policy bites
        // the stream: same column, different draw
        // bound under the two policies.
        assert_eq!(
            bamboo_sparse_y_extent(
                bamboo_heightmap_readings(
                    50, BAMBOO_HEIGHTMAP_POLICY).map(|r| r.attempt_heightmap)
                    .unwrap()),
            Some((0, 102)));
        assert_eq!(
            bamboo_sparse_y_extent(
                bamboo_heightmap_readings(
                    50,
                    BambooHeightmapPolicy::
                        SeaFlooredBoth).map(|r| r.attempt_heightmap)
                    .unwrap()),
            Some((0, 126)));
    }

    #[test]
    fn single_readings_helper_feeds_both_sides() {
        // The reconciliation is structural, not two
        // formulas that happen to agree today: for
        // every column class, both field reads and
        // the divergence are exactly the fields of
        // the one `bamboo_heightmap_readings` value,
        // the podzol field does not move when the
        // policy flips, and `SeaFlooredBoth` makes
        // the fields equal everywhere representable.
        for top in [
            i32::MIN, -64, -1, 0, 50, 61, 62, 63,
            100, i32::MAX - 1, i32::MAX,
        ] {
            let current = bamboo_heightmap_readings(
                top, BAMBOO_HEIGHTMAP_POLICY);
            let floored = bamboo_heightmap_readings(
                top,
                BambooHeightmapPolicy::SeaFlooredBoth);
            assert_eq!(
                bamboo_heightmap_readings(
                    top, BAMBOO_HEIGHTMAP_POLICY).map(|r| r.attempt_heightmap),
                current.map(|r| r.attempt_heightmap),
                "attempt top {top}");
            assert_eq!(
                bamboo_heightmap_readings(
                    top, BAMBOO_HEIGHTMAP_POLICY)
                    .map(|r| r.podzol_surface_y),
                current.map(|r| r.podzol_surface_y),
                "podzol top {top}");
            assert_eq!(
                bamboo_heightmap_readings(top, BAMBOO_HEIGHTMAP_POLICY).and_then(|r| (r.attempt_heightmap != r.podzol_surface_y).then_some((r.attempt_heightmap, r.podzol_surface_y))),
                current.and_then(|r| {
                    (r.attempt_heightmap
                        != r.podzol_surface_y)
                        .then_some((
                            r.attempt_heightmap,
                            r.podzol_surface_y,
                        ))
                }),
                "divergence top {top}");
            // Policy flip moves only the attempt
            // side, and only on submerged columns:
            // the podzol surface is identical, the
            // floored attempt equals it, and the
            // current attempt is below it exactly
            // when the top is below SEA_LEVEL - 1.
            assert_eq!(
                floored.map(|r| r.podzol_surface_y),
                current.map(|r| r.podzol_surface_y),
                "podzol policy-stable top {top}");
            if let (Some(current), Some(floored)) =
                (current, floored)
            {
                assert_eq!(
                    floored.attempt_heightmap,
                    floored.podzol_surface_y,
                    "floored agrees top {top}");
                assert_eq!(
                    current.attempt_heightmap
                        < current.podzol_surface_y,
                    top < crate::config::SEA_LEVEL - 1,
                    "divergence class top {top}");
                // i64: the depth at top = i32::MIN
                // does not fit i32.
                assert_eq!(
                    i64::from(current.podzol_surface_y)
                        - i64::from(
                            current.attempt_heightmap),
                    (i64::from(
                        crate::config::SEA_LEVEL - 1)
                        - i64::from(top))
                        .max(0),
                    "water depth top {top}");
            } else {
                // Only the overflowing top is
                // unrepresentable, under both
                // policies alike.
                assert_eq!(top, i32::MAX);
                assert_eq!(current, None);
                assert_eq!(floored, None);
            }
        }
    }

    #[test]
    fn submerged_dense_origin_diverges_only_in_placed(
    ) {
        // Column top 50 (dirt), water 51..=62, air
        // from SEA_LEVEL: the disc surface is 63
        // under both policies. Current origin 51 is
        // water, so Horizon's air gate rejects it
        // (`placed` false); sea-floored origin 63 is
        // air over water, so survival rejects it
        // (`placed` true). Either way: no cells (the
        // disc never runs, so no podzol on the water
        // target 62 or the dirt at 50) and no RNG
        // drawn, so the shared stream does not move.
        let submerged = |_x: i32, y: i32, _z: i32| {
            if y <= 50 {
                Some("dirt")
            } else if y < crate::config::SEA_LEVEL {
                Some("water")
            } else {
                None
            }
        };
        for (policy, want_placed) in [
            (BAMBOO_HEIGHTMAP_POLICY, false),
            (BambooHeightmapPolicy::SeaFlooredBoth,
             true),
        ] {
            let origin_y = bamboo_heightmap_readings(
                50, policy).map(|r| r.attempt_heightmap).unwrap();
            let mut rng = LegacyRandom::new(5);
            let out = horizon_bamboo_place(
                1.0, (8, origin_y, 8), &mut rng,
                submerged,
                |_, _| {
                    bamboo_heightmap_readings(
                        50, BAMBOO_HEIGHTMAP_POLICY)
                        .map(|r| r.podzol_surface_y)
                        .unwrap()
                })
                .expect("placement answers");
            assert_eq!(out.placed, want_placed,
                       "{policy:?} origin {origin_y}");
            assert!(out.cells.is_empty(),
                    "{policy:?}: {out:?}");
            let mut fresh = LegacyRandom::new(5);
            assert_eq!(rng.next_long(),
                       fresh.next_long(),
                       "{policy:?} drew RNG");
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod footprint_none_arm_tests {
    use super::*;

    #[test]
    fn none_arm_is_never_present_and_never_probes() {
        // The `None` arm has no rule, so the gate must
        // refuse it without probing. This is load-bearing,
        // not an optimisation: without the early return
        // the scan compares each column's density against
        // `None`, and every non-bamboo biome (plains id 1
        // included) maps to `None` -- so the gate would
        // report the no-rule arm "present" in almost any
        // chunk and the caller would run a loop that has
        // no iterations/probability contract. Pin both
        // halves: absent over an all-plains footprint and
        // over an all-dense one, with zero probes either
        // way, at a normal and an extreme origin.
        for (origin_x, origin_z) in
            [(32, -48), (i32::MAX, i32::MIN)]
        {
            for biome_id in [1, 48] {
                let mut probes = 0;
                assert!(
                    !bamboo_arm_present_in_attempt_footprint(
                        origin_x, origin_z,
                        BambooDensity::None,
                        |_, _| {
                            probes += 1;
                            biome_id
                        }),
                    "origin ({origin_x}, {origin_z}) \
                     biome {biome_id}");
                assert_eq!(probes, 0,
                    "origin ({origin_x}, {origin_z}) \
                     biome {biome_id}");
            }
        }
    }

    #[test]
    fn footprint_gate_matches_exact_arm_not_any_bamboo() {
        // Representative ids are pinned elsewhere (dense
        // 48, sparse 21), but the gate must compare the
        // exact arm for every variant: a footprint tiled
        // only with the other arm's biomes -- sparse
        // 21/22/23 for the dense gate, dense 48/49 for
        // the sparse gate -- is absent after the full
        // 17x17 scan, never present merely because some
        // bamboo biome is nearby. Running the wrong arm
        // would use its iteration count, podzol
        // probability and attempt-y mode on columns its
        // landed-column filter then rejects.
        for (arm, other_ids) in [
            (BambooDensity::BambooJungle, [21, 22, 23]),
            (BambooDensity::Jungle, [48, 49, 48]),
        ] {
            let mut probes = 0;
            assert!(
                !bamboo_arm_present_in_attempt_footprint(
                    32, -48, arm, |_, _| {
                        let id = other_ids
                            [probes % other_ids.len()];
                        probes += 1;
                        id
                    }),
                "{arm:?} over other-arm footprint");
            assert_eq!(probes, 289, "{arm:?}");
        }
        // Conversely the sparse variants that no other
        // footprint test probes -- jungle hills (22)
        // and sparse jungle (23) -- do make the sparse
        // arm present from spill columns alone: 22 at
        // the offset-(16, 16) corner is the last of 289
        // probes, 23 on the east spill column at offset
        // (16, 8) is probe 16 * 17 + 8 + 1 = 281 in the
        // x-major scan.
        for (biome_id, spill, expected_probes) in [
            (22, (48, -32), 289),
            (23, (48, -40), 281),
        ] {
            let mut probes = 0;
            assert!(
                bamboo_arm_present_in_attempt_footprint(
                    32, -48, BambooDensity::Jungle,
                    |x, z| {
                        probes += 1;
                        if (x, z) == spill {
                            biome_id
                        } else {
                            1
                        }
                    }),
                "sparse biome {biome_id} at {spill:?}");
            assert_eq!(probes, expected_probes,
                "sparse biome {biome_id}");
        }
    }
}

// Synthetic registry layout (ids are this file's private
// boundary encoding, exactly like the chorus adapter's):
// air/cave_air/void_air/stone, the plantable/podzol soils,
// bamboo_sapling, then the 12 bamboo states in
// age x leaves x stage order.
const ID_AIR: u32 = 0;
const ID_STONE: u32 = 3;
/// Canonical bamboo soil set for this module: vanilla
/// `#minecraft:bamboo_plantable_on` / Horizon
/// `supports_bamboo` minus the bamboo/sapling self-stack
/// (spelled in `bamboo_survives_on`) — substrate
/// (#dirt + #grass_blocks + #moss_blocks + #mud, incl.
/// `muddy_mangrove_roots` and `pale_moss_block`), #sand
/// (`sand`/`red_sand`/`suspicious_sand`), and gravel
/// incl. `suspicious_gravel`. Both suspicious members
/// belong here, not one in the set and one special-cased
/// in the survival check: `suspicious_sand` was the
/// missing soil, so it read as stone to the synthetic
/// registry/disc walks while `suspicious_gravel` got a
/// real id. Duplicate owners elsewhere (`items.rs`
/// `soil_supports`, `features.rs` `bamboo_soil_ok`)
/// diverge from this list; reconciling them is the
/// integrator's, this set is pinned exhaustively by
/// `canonical_soil_set_is_pinned` below. Order is the
/// synthetic-id order; ids derive from `SOILS.len()`.
const SOILS: &[&str] = &[
    "grass_block",
    "dirt",
    "podzol",
    "coarse_dirt",
    "rooted_dirt",
    "moss_block",
    "mycelium",
    "mud",
    "pale_moss_block",
    "muddy_mangrove_roots",
    "sand",
    "red_sand",
    "suspicious_sand",
    "gravel",
    "suspicious_gravel",
];
const ID_BAMBOO_SAPLING: u32 = 4 + SOILS.len() as u32;
const ID_BAMBOO_BASE: u32 = ID_BAMBOO_SAPLING + 1;
const LEAVES: &[&str] = &["none", "small", "large"];

/// Vanilla `#minecraft:beneath_bamboo_podzol_replaceable`
/// members (same list `features::veg_tags` binds).
/// Single-owner: derived from `SOILS`, whose first six
/// entries are exactly this tag in order (pinned by
/// `canonical_soil_set_is_pinned`), so no second literal
/// list can drift from the canonical soil set.
const PODZOL_REPLACEABLE: &[&str] = SOILS.split_at(6).0;

// Compile-time soil pin: drift in the canonical soil
// set (member, order, or count) or in the derived
// podzol tag / synthetic-id floor fails the build
// itself, not only `canonical_soil_set_is_pinned`
// (which stays as the behavioural check). Byte-wise
// compare keeps the pin const on any toolchain.
const _: () = {
    const fn soil_eq(a: &str, b: &str) -> bool {
        let (a, b) = (a.as_bytes(), b.as_bytes());
        if a.len() != b.len() {
            return false;
        }
        let mut i = 0;
        while i < a.len() {
            if a[i] != b[i] {
                return false;
            }
            i += 1;
        }
        true
    }
    assert!(SOILS.len() == 15);
    assert!(soil_eq(SOILS[0], "grass_block"));
    assert!(soil_eq(SOILS[1], "dirt"));
    assert!(soil_eq(SOILS[2], "podzol"));
    assert!(soil_eq(SOILS[3], "coarse_dirt"));
    assert!(soil_eq(SOILS[4], "rooted_dirt"));
    assert!(soil_eq(SOILS[5], "moss_block"));
    assert!(soil_eq(SOILS[6], "mycelium"));
    assert!(soil_eq(SOILS[7], "mud"));
    assert!(soil_eq(SOILS[8], "pale_moss_block"));
    assert!(soil_eq(SOILS[9], "muddy_mangrove_roots"));
    assert!(soil_eq(SOILS[10], "sand"));
    assert!(soil_eq(SOILS[11], "red_sand"));
    assert!(soil_eq(SOILS[12], "suspicious_sand"));
    assert!(soil_eq(SOILS[13], "gravel"));
    assert!(soil_eq(SOILS[14], "suspicious_gravel"));
    // Podzol tag is exactly the first six soils,
    // derived from the single owner: every index
    // pinned, not only the two ends.
    assert!(PODZOL_REPLACEABLE.len() == 6);
    assert!(soil_eq(PODZOL_REPLACEABLE[0], SOILS[0]));
    assert!(soil_eq(PODZOL_REPLACEABLE[1], SOILS[1]));
    assert!(soil_eq(PODZOL_REPLACEABLE[2], SOILS[2]));
    assert!(soil_eq(PODZOL_REPLACEABLE[3], SOILS[3]));
    assert!(soil_eq(PODZOL_REPLACEABLE[4], SOILS[4]));
    assert!(soil_eq(PODZOL_REPLACEABLE[5], SOILS[5]));
    // Synthetic ids: soils 4..19, sapling 19, bamboo 20.
    assert!(ID_BAMBOO_SAPLING == 19);
    assert!(ID_BAMBOO_BASE == 20);
};

/// Fail loudly on an empty/missing soil or tag set
/// instead of silently degrading: an empty `SOILS`
/// would make bamboo survive almost nowhere, and an
/// empty `#minecraft:beneath_bamboo_podzol_replaceable`
/// binding decodes fine yet the podzol disc would
/// never replace anything. A podzol member absent
/// from `SOILS` is likewise missing from the synthetic
/// registry, so name it here rather than surfacing an
/// opaque bindings error. A duplicated soil is the
/// same silent degradation: it mints two synthetic ids
/// for one name, the registry defaults compound keeps
/// only one, and `name_id` resolves the first — so a
/// podzol-replaceable duplicate's disc membership
/// (resolved through the defaults) would never match
/// the id the reader reports for that ground. No
/// fallback set is invented.
///
/// Documented check order -- the guard always reports
/// the first offender in this order, never whichever
/// defect a refactor happens to reach first, because
/// the named member is what the integrator fixes and a
/// later defect masking an earlier one sends them
/// chasing the wrong set:
/// 1. empty soil set, then 2. empty tag set: a missing
///    binding is named before any per-member defect,
///    which the missing binding would mask anyway.
/// 3. soils in order, position-major: the earliest
///    defective soil wins regardless of defect kind
///    (implementation order per soil: malformed, then
///    collides, then duplicated -- but that intra-soil
///    order is unobservable, not contract: reserved
///    names are well-formed, and a duplicate of a
///    malformed/reserved name is already caught at its
///    first occurrence, so at any reachable soil only
///    one kind can fire and position alone decides
///    between kinds).
/// 4. tag members in order, position-major likewise
///    (duplicated, then missing from the soils in
///    implementation order, likewise unobservable
///    per member: a duplicated missing member is
///    already missing at its first occurrence).
/// 5. podzol present in the soils, last: only
///    reachable once both sets are otherwise coherent,
///    and every earlier defect is more actionable --
///    including when the earlier tag defect is podzol
///    itself missing/duplicated as a tag member, or
///    a malformed `Podzol` soil, neither of which may
///    be re-reported as the missing-podzol defect.
/// Pinned permutation-by-permutation by
/// `guard_reports_first_offender_in_check_order`.
fn require_bamboo_soil_and_tag_sets(
    soils: &[&str],
    podzol_replaceable: &[&str],
) -> Result<(), String> {
    if soils.is_empty() {
        return Err("bamboo soil set \
            (#minecraft:bamboo_plantable_on) is \
            empty/missing; refusing silent \
            no-survival fallback"
            .into());
    }
    if podzol_replaceable.is_empty() {
        return Err("bamboo tag \
            #minecraft:beneath_bamboo_podzol_replaceable \
            is empty/missing; refusing silent \
            no-podzol fallback"
            .into());
    }
    for (i, soil) in soils.iter().enumerate() {
        // A malformed soil name is the same silent
        // breakage: the synthetic registry/defaults are
        // built as `minecraft:{soil}` and `name_id` /
        // `bamboo_survives_on` match bare short names, so
        // `minecraft:dirt`, ``, `Dirt` or `dirt ` would
        // mint a dead synthetic id that no reader ever
        // reports, while survival quietly never matches
        // that ground. Require a bare short name: every
        // `_`-separated segment non-empty and starting
        // with a letter (no block-name segment starts
        // with a digit), so a trailing or doubled
        // underscore (`dirt_`, `dirt__grass`) and a
        // digit-led segment (`dirt_2grass`, which the
        // first-byte check alone admitted) are malformed
        // too, not dead ids that pass the charset check.
        if soil.is_empty()
            || !soil.as_bytes()[0].is_ascii_lowercase()
            || soil.ends_with('_')
            || soil.contains("__")
            || soil.as_bytes().windows(2).any(|w| {
                w[0] == b'_' && !w[1].is_ascii_lowercase()
            })
            || !soil.bytes().all(|b| b.is_ascii_lowercase()
                || b.is_ascii_digit() || b == b'_')
        {
            return Err(format!(
                "bamboo soil set \
                 (#minecraft:bamboo_plantable_on) \
                 member {soil:?} is malformed (not a bare \
                 short block name); refusing dead \
                 synthetic-registry ids"));
        }
        // A soil named like a fixed synthetic-registry
        // block (air/cave_air/void_air/stone/bamboo/
        // bamboo_sapling) is the same silent breakage:
        // soil defaults are appended after the fixed
        // defaults, so the compound keeps the soil id
        // for that name (e.g. `air` would resolve to a
        // soil state and Horizon's air checks would
        // never match ID_AIR), while `name_id` resolves
        // the fixed id. Name it instead.
        if matches!(*soil, "air" | "cave_air" | "void_air"
            | "stone" | "bamboo" | "bamboo_sapling")
        {
            return Err(format!(
                "bamboo soil set \
                 (#minecraft:bamboo_plantable_on) \
                 member {soil} collides with a fixed \
                 synthetic-registry block; refusing \
                 ambiguous synthetic-registry ids"));
        }
        if soils[..i].contains(soil) {
            return Err(format!(
                "bamboo soil set \
                 (#minecraft:bamboo_plantable_on) \
                 member {soil} is duplicated; refusing \
                 ambiguous synthetic-registry ids"));
        }
    }
    for (i, member) in podzol_replaceable.iter().enumerate() {
        // A duplicated tag member is likewise ambiguous
        // input the guard exists to name (the soil side
        // already rejects duplicates), not silently
        // dedup downstream in the bindings.
        if podzol_replaceable[..i].contains(member) {
            return Err(format!(
                "bamboo tag \
                 #minecraft:beneath_bamboo_podzol_replaceable \
                 member {member} is duplicated; refusing \
                 ambiguous tag membership"));
        }
        if !soils.contains(member) {
            return Err(format!(
                "bamboo tag \
                 #minecraft:beneath_bamboo_podzol_replaceable \
                 member {member} is missing from the \
                 bamboo soil set / synthetic registry"));
        }
    }
    // Podzol itself must be a soil even when the tag
    // no longer lists it: the disc writes podzol and
    // `horizon_bamboo_feature` resolves its default
    // from the synthetic registry, which is built
    // from `soils` alone. Without this, a tag/soil
    // pair that drops podzol from both passes the
    // guard and only fails later as an opaque decode
    // error instead of naming the missing block here.
    if !soils.contains(&"podzol") {
        return Err("bamboo soil set \
            (#minecraft:bamboo_plantable_on) is missing \
            podzol, which the podzol disc writes and \
            the synthetic registry must resolve; \
            refusing opaque decode failure"
            .into());
    }
    Ok(())
}

#[cfg(all(test, feature = "g1-tests"))]
mod soil_set_guard_tests {
    use super::*;

    #[test]
    fn duplicate_soil_fails_loudly() {
        // A duplicated podzol-replaceable soil would mint
        // two synthetic ids for one name; the defaults
        // compound keeps one while `name_id` resolves the
        // first, so the podzol disc would silently never
        // replace that ground. Name it instead.
        let err = require_bamboo_soil_and_tag_sets(
            &["grass_block", "dirt", "grass_block"],
            &["grass_block"],
        )
        .unwrap_err();
        assert!(err.contains("grass_block")
            && err.contains("duplicated"), "{err}");
        // The real sets carry no duplicate and still pass.
        assert!(require_bamboo_soil_and_tag_sets(
            SOILS, PODZOL_REPLACEABLE).is_ok());
    }

    #[test]
    fn empty_segment_soil_name_fails_loudly() {
        // A trailing or doubled underscore passed the
        // old charset check (`dirt_`, `dirt__grass` are
        // all lowercase/underscore) yet names no block
        // any reader reports: same dead synthetic id as
        // `Dirt`, so it must fail as malformed. So must
        // a digit-led later segment (`dirt_2grass`):
        // the first-byte check rejected `123dirt` but
        // admitted it after an underscore. A podzol
        // member matching such a soil is caught through
        // the soil side first.
        for malformed in ["dirt_", "dirt__grass", "d__d",
                          "dirt_2grass", "dirt_2"] {
            let err = require_bamboo_soil_and_tag_sets(
                &["grass_block", malformed],
                &["grass_block"],
            )
            .unwrap_err();
            assert!(err.contains("malformed"), "{err}");
            let err = require_bamboo_soil_and_tag_sets(
                &[malformed], &[malformed])
            .unwrap_err();
            assert!(err.contains("malformed"), "{err}");
        }
        // Single-segment and digit-bearing (but
        // letter-led) segments stay accepted: only
        // empty or digit-led segments refuse.
        assert!(require_bamboo_soil_and_tag_sets(
            &["podzol", "dirt2", "a1_b2"],
            &["podzol"]).is_ok());
        assert!(require_bamboo_soil_and_tag_sets(
            SOILS, PODZOL_REPLACEABLE).is_ok());
    }

    #[test]
    fn canonical_soil_set_is_pinned() {
        // Exhaustive pin of the canonical set (see SOILS):
        // substrate + #sand + gravel, both suspicious
        // members in, in synthetic-id order. Any soil
        // added, dropped, duplicated or reordered — in
        // particular `suspicious_sand` falling back out
        // to a survival-check special case, or
        // `suspicious_gravel` dropping — fails here, as
        // does a duplicate owner in this file drifting.
        assert_eq!(SOILS, &[
            "grass_block", "dirt", "podzol", "coarse_dirt",
            "rooted_dirt", "moss_block", "mycelium", "mud",
            "pale_moss_block", "muddy_mangrove_roots",
            "sand", "red_sand", "suspicious_sand",
            "gravel", "suspicious_gravel",
        ]);
        // Exhaustiveness: exactly 15 soils, no duplicates,
        // `suspicious_sand` present exactly once, and the
        // podzol tag is the derived first-six slice of the
        // single owner rather than a second literal list.
        assert_eq!(SOILS.len(), 15);
        assert_eq!(PODZOL_REPLACEABLE.len(), 6);
        assert_eq!(PODZOL_REPLACEABLE, &SOILS[..6]);
        for (i, soil) in SOILS.iter().enumerate() {
            assert!(!SOILS[..i].contains(soil),
                    "duplicate soil {soil}");
        }
        assert_eq!(SOILS.iter()
            .filter(|soil| **soil == "suspicious_sand")
            .count(), 1);
        // The podzol tag is exactly the first six soils:
        // every member is a soil (owner order pinned by
        // the slice equality above) and every soil past
        // the sixth -- mycelium onward, incl. both
        // suspicious members -- is excluded. No second
        // literal list: SOILS is the single owner.
        for member in PODZOL_REPLACEABLE {
            assert!(SOILS.contains(member), "{member}");
        }
        for soil in &SOILS[6..] {
            assert!(!PODZOL_REPLACEABLE.contains(soil),
                    "{soil}");
        }
        // Every soil survives, round-trips through its
        // own synthetic id (never stone), and ids are
        // the contiguous block before the sapling.
        for (i, soil) in SOILS.iter().enumerate() {
            assert!(bamboo_survives_on(soil), "{soil}");
            assert_eq!(name_id(soil), 4 + i as u32, "{soil}");
            assert_ne!(name_id(soil), ID_STONE, "{soil}");
            assert_eq!(
                state_name(BlockStateId(name_id(soil))),
                *soil);
        }
        assert_eq!(ID_BAMBOO_SAPLING,
                   4 + SOILS.len() as u32);
        assert_eq!(ID_BAMBOO_BASE, ID_BAMBOO_SAPLING + 1);
        // Self-stack survives but is not a soil.
        for below in ["bamboo", "bamboo_sapling"] {
            assert!(bamboo_survives_on(below), "{below}");
            assert!(!SOILS.contains(&below), "{below}");
        }
        // Near-miss grounds the duplicate owners have
        // admitted or that sit next to the tag stay out:
        // farmland/paths (features SOIL), soul/nylium
        // (old default row), clay, and plain stone/air.
        // Bedrock `dirt_with_roots` is not here: the
        // survival owner folds it to `rooted_dirt`
        // (pinned exhaustively below), though it is
        // still not a `SOILS` member.
        for below in ["farmland", "dirt_path",
                      "grass_path", "soul_soil",
                      "soul_sand", "crimson_nylium",
                      "warped_nylium", "clay", "stone",
                      "air"] {
            assert!(!bamboo_survives_on(below), "{below}");
            assert!(!SOILS.contains(&below), "{below}");
        }
        assert!(require_bamboo_soil_and_tag_sets(
            SOILS, PODZOL_REPLACEABLE).is_ok());
    }

    #[test]
    fn survives_on_exhaustive_soil_alias_and_negatives() {
        // Exhaustive positives: every canonical soil
        // (literal set pinned above), the self-stack,
        // and the sole Bedrock alias. The alias must
        // agree with its Java name exactly, without
        // becoming a soil, a podzol-replaceable member,
        // or a synthetic-registry id (ids would shift).
        // Independent literal pin (not `SOILS` iterated
        // against itself): exactly these 15 soils, in
        // order, incl. both suspicious members once.
        let soils15: [&str; 15] = [
            "grass_block", "dirt", "podzol",
            "coarse_dirt", "rooted_dirt", "moss_block",
            "mycelium", "mud", "pale_moss_block",
            "muddy_mangrove_roots", "sand", "red_sand",
            "suspicious_sand", "gravel",
            "suspicious_gravel",
        ];
        assert_eq!(SOILS, &soils15[..]);
        for soil in soils15 {
            assert!(bamboo_survives_on(soil), "{soil}");
        }
        for suspicious in ["suspicious_sand",
                           "suspicious_gravel"] {
            assert_eq!(soils15.iter()
                .filter(|soil| **soil == suspicious)
                .count(), 1, "{suspicious}");
            assert!(bamboo_survives_on(suspicious));
        }
        for below in ["bamboo", "bamboo_sapling",
                      "rooted_dirt", "dirt_with_roots"] {
            assert!(bamboo_survives_on(below), "{below}");
        }
        assert_eq!(bamboo_survives_on("dirt_with_roots"),
                   bamboo_survives_on("rooted_dirt"));
        assert!(!SOILS.contains(&"dirt_with_roots"));
        assert!(!PODZOL_REPLACEABLE
            .contains(&"dirt_with_roots"));
        assert_eq!(name_id("dirt_with_roots"), ID_STONE);
        assert_eq!(ID_BAMBOO_SAPLING,
                   4 + SOILS.len() as u32);
        // No soil spelling is folded or prefix-stripped:
        // all 15 canonical soils fail closed under a
        // `minecraft:` prefix and in upper case, so the
        // `dirt_with_roots` fold above stays the sole
        // alias `bamboo_survives_on` accepts.
        for soil in SOILS {
            assert!(!bamboo_survives_on(
                &format!("minecraft:{soil}")), "{soil}");
            assert!(!bamboo_survives_on(
                &soil.to_ascii_uppercase()), "{soil}");
        }
        // Exhaustive mutations of all 15 soils and of
        // the sole alias: padding, plural/underscore
        // suffixes, a leading underscore, and doubled
        // or cased prefixes are not folded either, so
        // no near-spelling of a soil (or of
        // `dirt_with_roots`) silently becomes plantable.
        // Each soil also occurs exactly once, while the
        // alias and self-stack occur zero times.
        for soil in soils15 {
            assert_eq!(soils15.iter()
                .filter(|member| **member == soil)
                .count(), 1, "{soil}");
            for mutated in [format!(" {soil}"),
                            format!("{soil} "),
                            format!("{soil}s"),
                            format!("{soil}_"),
                            format!("_{soil}"),
                            format!(
                                "minecraft:minecraft:{soil}"),
                            format!("Minecraft:{soil}")] {
                assert!(!bamboo_survives_on(&mutated),
                        "{mutated:?}");
                assert!(!SOILS.contains(
                    &mutated.as_str()), "{mutated:?}");
            }
        }
        for mutated in ["dirt_with_rootss",
                        "dirt_with_roots_",
                        "_dirt_with_roots",
                        "minecraft:minecraft:dirt_with_roots",
                        "Minecraft:dirt_with_roots",
                        "roots_with_dirt"] {
            assert!(!bamboo_survives_on(mutated),
                    "{mutated:?}");
            assert!(!SOILS.contains(&mutated),
                    "{mutated:?}");
        }
        for non_member in ["dirt_with_roots", "bamboo",
                           "bamboo_sapling"] {
            assert_eq!(soils15.iter()
                .filter(|member| **member == non_member)
                .count(), 0, "{non_member}");
        }
        // Real near-soil blocks beside the tag (carpets
        // over moss soils, packed/brick mud, sculk)
        // stay non-plantable, not folded to a soil.
        for below in ["moss_carpet", "pale_moss_carpet",
                      "packed_mud", "mud_bricks",
                      "sculk", "flowering_azalea",
                      "big_dripleaf", "spore_blossom"] {
            assert!(!bamboo_survives_on(below), "{below}");
            assert!(!SOILS.contains(&below), "{below}");
            assert_eq!(name_id(below), ID_STONE,
                       "{below}");
        }
        // Exhaustive negatives: air/fluid/stone, the
        // shared-SOIL-only farmland/paths, soul/nylium,
        // sturdy near-soils, roots/logs/leaves that are
        // not substrate, bamboo blocks (not the stalk),
        // and every non-folded spelling — prefixed
        // (incl. prefixed alias/soil/self-stack), cased,
        // padded and near-miss alias forms fail closed.
        for below in ["", "air", "cave_air", "void_air",
                      "water", "lava", "stone", "bedrock",
                      "farmland", "dirt_path",
                      "grass_path", "soul_soil",
                      "soul_sand", "crimson_nylium",
                      "warped_nylium", "clay",
                      "grass", "moss", "pale_moss",
                      "terracotta", "sandstone",
                      "hanging_roots", "mangrove_roots",
                      "oak_log", "oak_leaves", "azalea",
                      "bamboo_block",
                      "stripped_bamboo_block",
                      "minecraft:dirt",
                      "minecraft:rooted_dirt",
                      "minecraft:dirt_with_roots",
                      "minecraft:bamboo",
                      "minecraft:bamboo_sapling",
                      "Dirt", "ROOTED_DIRT",
                      "Dirt_With_Roots", " dirt", "dirt ",
                      " rooted_dirt", "rooted_dirt ",
                      " dirt_with_roots",
                      "dirt_with_roots ", "dirt_with_root",
                      "dirt_with_roots_block",
                      "rooted_dirts", "dirt_with__roots",
                      "dirt-with-roots"] {
            assert!(!bamboo_survives_on(below), "{below:?}");
            assert!(!SOILS.contains(&below), "{below:?}");
        }
        // Alias fold is exact-match only, pinned over
        // the exhaustive one-edit neighbourhood of
        // both spellings: every single-char deletion,
        // insertion, substitution (incl. case flip and
        // separator swaps) and adjacent transposition
        // of `dirt_with_roots` / `rooted_dirt` fails
        // closed -- not plantable, not a soil or
        // podzol-replaceable member, and minting no
        // synthetic id (stone). A prefix, substring,
        // edit-distance or case/separator-folding
        // alias would admit some neighbour here.
        for base in ["dirt_with_roots", "rooted_dirt"] {
            let bytes = base.as_bytes();
            let mut neighbours: Vec<String> = Vec::new();
            for i in 0..bytes.len() {
                neighbours.push(format!(
                    "{}{}", &base[..i], &base[i + 1..]));
                let mut flipped = base.to_owned();
                flipped.replace_range(
                    i..i + 1,
                    &base[i..i + 1].to_ascii_uppercase());
                neighbours.push(flipped);
                for c in ['a', '_', '-', ':', '.', '/',
                          ' ', '0'] {
                    let mut sub = base.to_owned();
                    sub.replace_range(
                        i..i + 1, &c.to_string());
                    neighbours.push(sub);
                }
                if i + 1 < bytes.len() {
                    let mut swapped = base.to_owned();
                    swapped.replace_range(
                        i..i + 2,
                        &format!("{}{}",
                                 &base[i + 1..i + 2],
                                 &base[i..i + 1]));
                    neighbours.push(swapped);
                }
            }
            for i in 0..=bytes.len() {
                for c in ['a', '_', '-', ':', ' ', '0'] {
                    neighbours.push(format!(
                        "{}{}{}", &base[..i], c, &base[i..]));
                }
            }
            for mutated in neighbours {
                if mutated == base {
                    continue;
                }
                assert!(!bamboo_survives_on(&mutated),
                        "{mutated:?}");
                assert!(!SOILS.contains(
                    &mutated.as_str()), "{mutated:?}");
                assert!(!PODZOL_REPLACEABLE.contains(
                    &mutated.as_str()), "{mutated:?}");
                assert_eq!(name_id(&mutated), ID_STONE,
                           "{mutated:?}");
            }
            // Non-space padding and namespace spellings
            // of either side likewise never fold.
            for mutated in [
                format!("\t{base}"), format!("{base}\t"),
                format!("\n{base}"), format!("{base}\r"),
                format!(":{base}"),
                format!("minecraft::{base}"),
                format!("bedrock:{base}"),
                format!("minecraft:/{base}"),
                format!("minecraft: {base}"),
                base.to_ascii_uppercase(),
            ] {
                assert!(!bamboo_survives_on(&mutated),
                        "{mutated:?}");
                assert!(!SOILS.contains(
                    &mutated.as_str()), "{mutated:?}");
                assert_eq!(name_id(&mutated), ID_STONE,
                           "{mutated:?}");
            }
        }
    }

    #[test]
    fn reserved_soil_name_fails_loudly() {
        // `air` as a soil would overwrite the fixed air
        // default with a soil id in the defaults
        // compound, so Horizon's air checks would never
        // match the id the reader reports for air.
        for reserved in ["air", "cave_air", "void_air",
            "stone", "bamboo", "bamboo_sapling"]
        {
            let err = require_bamboo_soil_and_tag_sets(
                &["grass_block", reserved],
                &["grass_block"],
            )
            .unwrap_err();
            assert!(err.contains(reserved)
                && err.contains("collides"), "{err}");
        }
    }

    #[test]
    fn empty_tag_beats_soil_defects() {
        // Check order is empty-soil, empty-tag, then
        // per-soil defects: an empty tag binding is
        // named even when a soil also collides, is
        // malformed, or is duplicated, so the
        // integrator fixes the missing binding first
        // instead of chasing a soil the empty tag
        // would mask anyway. The both-empty case
        // alone cannot distinguish this order.
        for soils in [&["air"][..], &["Dirt"][..],
                      &["dirt", "dirt"][..]] {
            let err = require_bamboo_soil_and_tag_sets(
                soils, &[]).unwrap_err();
            assert!(err.contains("tag")
                && err.contains("empty/missing"),
                "{err}");
        }
        // Tag members get no malformed/reserved gate
        // of their own: a namespaced or reserved
        // member that is not a soil is reported as
        // missing from the soil set (the actionable
        // defect), never silently canonicalised into
        // the bare soil it resembles.
        for member in ["minecraft:dirt", "Dirt", "air",
                       ""] {
            let err = require_bamboo_soil_and_tag_sets(
                &["dirt"], &[member]).unwrap_err();
            assert!(err.contains("missing from the"),
                "{member:?}: {err}");
        }
    }

    #[test]
    fn malformed_soil_and_duplicate_tag_member_fail_loudly() {
        // Namespaced/empty/cased soil names mint dead
        // synthetic ids (`minecraft:minecraft:dirt`)
        // no bare-name reader ever reports.
        for malformed in ["minecraft:dirt", "", "Dirt",
            "dirt ", "dirt-path", "123dirt", "_dirt", "9"] {
            let err = require_bamboo_soil_and_tag_sets(
                &["grass_block", malformed],
                &["grass_block"],
            )
            .unwrap_err();
            assert!(err.contains("malformed"), "{err}");
        }
        let err = require_bamboo_soil_and_tag_sets(
            &["grass_block", "dirt"],
            &["grass_block", "dirt", "grass_block"],
        )
        .unwrap_err();
        assert!(err.contains("grass_block")
            && err.contains("duplicated"), "{err}");
        assert!(require_bamboo_soil_and_tag_sets(
            SOILS, PODZOL_REPLACEABLE).is_ok());
    }

    #[test]
    fn guard_reports_first_offender_in_check_order() {
        // With several defects present the guard must
        // name the first offender in its documented
        // check order (empty soil, empty tag, soils in
        // order position-major, tag members in order
        // position-major, podzol presence last; see
        // the guard's doc comment for the reasoning),
        // not whichever defect a refactor happens to
        // reach first -- the named member is what the
        // integrator fixes, and a later defect masking
        // an earlier one sends them chasing the wrong
        // set. Every defect-kind permutation is pinned
        // below, in both directions where both can
        // occur.
        // Both empty: the soil set is named, not the tag.
        let err = require_bamboo_soil_and_tag_sets(&[], &[])
            .unwrap_err();
        assert!(err.contains("soil set")
            && err.contains("empty/missing"), "{err}");
        // Reserved second soil beats duplicated third.
        let err = require_bamboo_soil_and_tag_sets(
            &["dirt", "air", "dirt"], &["dirt"])
            .unwrap_err();
        assert!(err.contains("air")
            && err.contains("collides"), "{err}");
        // Malformed second soil beats duplicated third.
        let err = require_bamboo_soil_and_tag_sets(
            &["dirt", "Dirt", "dirt"], &["dirt"])
            .unwrap_err();
        assert!(err.contains("malformed"), "{err}");
        // A soil defect beats a tag defect: the missing
        // tag member is not named while a soil collides.
        let err = require_bamboo_soil_and_tag_sets(
            &["air"], &["grass_block"])
            .unwrap_err();
        assert!(err.contains("collides"), "{err}");
        // Tag members in order: the first `dirt` is
        // already missing from the soils, so it is the
        // first offender; the duplicate only exists at
        // the second member and must not mask it...
        let err = require_bamboo_soil_and_tag_sets(
            &["grass_block"], &["dirt", "dirt"])
            .unwrap_err();
        assert!(err.contains("dirt")
            && err.contains("missing from the"), "{err}");
        // ...while a duplicated member that is a soil
        // has no earlier defect, so the duplicate at
        // the second member is named as duplicated.
        let err = require_bamboo_soil_and_tag_sets(
            &["grass_block", "dirt"], &["dirt", "dirt"])
            .unwrap_err();
        assert!(err.contains("dirt")
            && err.contains("duplicated"), "{err}");
        // An earlier missing member likewise beats a
        // later duplicated one.
        let err = require_bamboo_soil_and_tag_sets(
            &["grass_block", "dirt"],
            &["sand", "grass_block", "grass_block"])
            .unwrap_err();
        assert!(err.contains("sand")
            && err.contains("missing"), "{err}");
        // Empty sets beat every per-member defect:
        // empty soil beats a duplicated/missing tag,
        // empty tag beats malformed/duplicated/colliding
        // soils and the podzol check.
        let err = require_bamboo_soil_and_tag_sets(
            &[], &["dirt", "dirt"]).unwrap_err();
        assert!(err.contains("soil set")
            && err.contains("empty/missing")
            && !err.contains("duplicated"), "{err}");
        for soils in [&["air"][..], &["Dirt", "Dirt"][..],
                      &["grass_block"][..]] {
            let err = require_bamboo_soil_and_tag_sets(
                soils, &[]).unwrap_err();
            assert!(err.contains("tag")
                && err.contains("empty/missing")
                && !err.contains("collides")
                && !err.contains("malformed")
                && !err.contains("missing podzol"),
                "{err}");
        }
        // Soils are position-major: the earliest
        // defective soil wins whatever its kind, in
        // every kind permutation (reserved/malformed
        // second beating a duplicate third is above).
        // Malformed first beats reserved second, and
        // reserved first beats malformed second; both
        // also beat the missing-podzol check.
        let err = require_bamboo_soil_and_tag_sets(
            &["Dirt", "air"], &["dirt"]).unwrap_err();
        assert!(err.contains("Dirt")
            && err.contains("malformed")
            && !err.contains("collides"), "{err}");
        let err = require_bamboo_soil_and_tag_sets(
            &["air", "Dirt"], &["dirt"]).unwrap_err();
        assert!(err.contains("air")
            && err.contains("collides")
            && !err.contains("malformed"), "{err}");
        // Duplicate second beats reserved/malformed
        // third.
        for third in ["air", "Dirt"] {
            let err = require_bamboo_soil_and_tag_sets(
                &["dirt", "dirt", third], &["dirt"])
                .unwrap_err();
            assert!(err.contains("dirt")
                && err.contains("duplicated")
                && !err.contains("collides")
                && !err.contains("malformed"), "{err}");
        }
        // Same kind twice: the first offender is named,
        // for duplicates and for malformed names alike.
        let err = require_bamboo_soil_and_tag_sets(
            &["dirt", "grass_block", "grass_block",
              "dirt"],
            &["dirt"]).unwrap_err();
        assert!(err.contains("grass_block")
            && err.contains("duplicated")
            && !err.contains("member dirt"), "{err}");
        let err = require_bamboo_soil_and_tag_sets(
            &["Dirt", "Sand"], &["dirt"]).unwrap_err();
        assert!(err.contains("Dirt")
            && err.contains("malformed")
            && !err.contains("Sand"), "{err}");
        // Every soil defect kind beats every tag defect
        // kind (collides vs missing tag member above).
        let err = require_bamboo_soil_and_tag_sets(
            &["Dirt"], &["grass_block"]).unwrap_err();
        assert!(err.contains("malformed"), "{err}");
        let err = require_bamboo_soil_and_tag_sets(
            &["podzol", "Dirt"], &["podzol", "podzol"])
            .unwrap_err();
        assert!(err.contains("malformed")
            && !err.contains("duplicated"), "{err}");
        let err = require_bamboo_soil_and_tag_sets(
            &["podzol", "air"], &["podzol", "podzol"])
            .unwrap_err();
        assert!(err.contains("collides")
            && !err.contains("duplicated"), "{err}");
        let err = require_bamboo_soil_and_tag_sets(
            &["podzol", "dirt", "dirt"],
            &["grass_block"]).unwrap_err();
        assert!(err.contains("soil set")
            && err.contains("dirt")
            && err.contains("duplicated")
            && !err.contains("missing from the"),
            "{err}");
        let err = require_bamboo_soil_and_tag_sets(
            &["podzol", "dirt", "dirt"],
            &["podzol", "podzol"]).unwrap_err();
        assert!(err.contains("soil set")
            && err.contains("dirt")
            && err.contains("duplicated"), "{err}");
        // Tag members are position-major too: a
        // duplicate at the second member beats a
        // missing third (missing beating a later
        // duplicate is above), and same-kind pairs
        // name the first offender.
        let err = require_bamboo_soil_and_tag_sets(
            &["grass_block", "dirt", "podzol"],
            &["dirt", "dirt", "sand"]).unwrap_err();
        assert!(err.contains("dirt")
            && err.contains("duplicated")
            && !err.contains("missing"), "{err}");
        let err = require_bamboo_soil_and_tag_sets(
            &["grass_block", "podzol"],
            &["sand", "gravel"]).unwrap_err();
        assert!(err.contains("sand")
            && err.contains("missing from the")
            && !err.contains("gravel"), "{err}");
        let err = require_bamboo_soil_and_tag_sets(
            &["grass_block", "dirt", "podzol"],
            &["dirt", "grass_block", "grass_block",
              "dirt"]).unwrap_err();
        assert!(err.contains("grass_block")
            && err.contains("duplicated")
            && !err.contains("member dirt"), "{err}");
        // Podzol presence is last: either tag defect
        // kind beats it, and alone it is named.
        let err = require_bamboo_soil_and_tag_sets(
            &["grass_block"],
            &["grass_block", "grass_block"])
            .unwrap_err();
        assert!(err.contains("duplicated")
            && !err.contains("missing podzol"), "{err}");
        let err = require_bamboo_soil_and_tag_sets(
            &["grass_block"], &["dirt"]).unwrap_err();
        assert!(err.contains("dirt")
            && err.contains("missing from the")
            && !err.contains("missing podzol"), "{err}");
        let err = require_bamboo_soil_and_tag_sets(
            &["grass_block", "dirt"], &["grass_block"])
            .unwrap_err();
        assert!(err.contains("missing podzol"), "{err}");
        // Exhaustive soil-kind permutations: with a
        // clean `dirt` first (so the second `dirt` is
        // the duplicate defect), every ordering of
        // malformed/collides/duplicated names the
        // defect placed first, never a fixed kind
        // priority a refactor might impose; the
        // missing podzol behind all six stays masked.
        for (soils, name, kind) in [
            (["dirt", "Dirt", "air", "dirt"],
             "Dirt", "malformed"),
            (["dirt", "Dirt", "dirt", "air"],
             "Dirt", "malformed"),
            (["dirt", "air", "Dirt", "dirt"],
             "air", "collides"),
            (["dirt", "air", "dirt", "Dirt"],
             "air", "collides"),
            (["dirt", "dirt", "Dirt", "air"],
             "dirt", "duplicated"),
            (["dirt", "dirt", "air", "Dirt"],
             "dirt", "duplicated"),
        ] {
            let err = require_bamboo_soil_and_tag_sets(
                &soils, &["dirt"]).unwrap_err();
            assert!(err.contains(name)
                && err.contains(kind)
                && !err.contains("missing podzol"),
                "{soils:?}: {err}");
        }
        // Exhaustive tag-kind permutations likewise:
        // with a clean `dirt` member first (so the
        // second `dirt` is the duplicate defect),
        // every ordering of missing/missing/duplicated
        // names the member placed first, and the
        // missing podzol behind all six stays masked.
        for (tag, name, kind) in [
            (["dirt", "sand", "dirt", "gravel"],
             "sand", "missing from the"),
            (["dirt", "sand", "gravel", "dirt"],
             "sand", "missing from the"),
            (["dirt", "dirt", "sand", "gravel"],
             "dirt", "duplicated"),
            (["dirt", "dirt", "gravel", "sand"],
             "dirt", "duplicated"),
            (["dirt", "gravel", "sand", "dirt"],
             "gravel", "missing from the"),
            (["dirt", "gravel", "dirt", "sand"],
             "gravel", "missing from the"),
        ] {
            let err = require_bamboo_soil_and_tag_sets(
                &["grass_block", "dirt"], &tag)
                .unwrap_err();
            assert!(err.contains(name)
                && err.contains(kind)
                && !err.contains("missing podzol"),
                "{tag:?}: {err}");
        }
        // Stage-major across sets, not position across
        // sets: a soil defect in last position still
        // beats a tag defect in first position, and a
        // tag defect in last position still beats the
        // podzol check; an empty soil set likewise
        // beats the podzol check behind a valid tag.
        let err = require_bamboo_soil_and_tag_sets(
            &["grass_block", "dirt", "podzol", "Dirt"],
            &["sand"]).unwrap_err();
        assert!(err.contains("Dirt")
            && err.contains("malformed")
            && !err.contains("missing from the"),
            "{err}");
        for (tag, name, kind) in [
            (["grass_block", "dirt", "sand"],
             "sand", "missing from the"),
            (["grass_block", "dirt", "dirt"],
             "dirt", "duplicated"),
        ] {
            let err = require_bamboo_soil_and_tag_sets(
                &["grass_block", "dirt"], &tag)
                .unwrap_err();
            assert!(err.contains(name)
                && err.contains(kind)
                && !err.contains("missing podzol"),
                "{tag:?}: {err}");
        }
        let err = require_bamboo_soil_and_tag_sets(
            &[], &["dirt"]).unwrap_err();
        assert!(err.contains("soil set")
            && err.contains("empty/missing")
            && !err.contains("missing podzol"), "{err}");
        // Same kind twice, remaining kind: the first
        // colliding soil is named, not the second.
        let err = require_bamboo_soil_and_tag_sets(
            &["air", "stone"], &["dirt"]).unwrap_err();
        assert!(err.contains("air")
            && err.contains("collides")
            && !err.contains("stone"), "{err}");
        // A duplicate of an already-defective name is
        // caught at its first occurrence, so it never
        // surfaces as duplicated (the tag-side twin,
        // a duplicated missing member, is above).
        for (soils, kind) in [
            (["air", "air"], "collides"),
            (["Dirt", "Dirt"], "malformed"),
        ] {
            let err = require_bamboo_soil_and_tag_sets(
                &soils, &["dirt"]).unwrap_err();
            assert!(err.contains(kind)
                && !err.contains("duplicated"),
                "{soils:?}: {err}");
        }
        // Podzol itself as the earlier defect still
        // beats the last-stage podzol-presence check:
        // a tag member `podzol` absent from the soils
        // is named as missing from the soil set (and
        // its duplicate twin at the first occurrence),
        // never re-reported as `missing podzol`; a
        // malformed `Podzol` soil likewise wins over
        // both the tag and podzol-presence stages.
        for tag in [&["podzol"][..],
                    &["podzol", "podzol"][..]] {
            let err = require_bamboo_soil_and_tag_sets(
                &["grass_block"], tag).unwrap_err();
            assert!(err.contains("podzol")
                && err.contains("missing from the")
                && !err.contains("missing podzol")
                && !err.contains("duplicated"),
                "{tag:?}: {err}");
        }
        let err = require_bamboo_soil_and_tag_sets(
            &["Podzol"], &["Podzol"]).unwrap_err();
        assert!(err.contains("Podzol")
            && err.contains("malformed")
            && !err.contains("missing podzol")
            && !err.contains("missing from the"),
            "{err}");
        // Cross-stage factorial, position-reversed:
        // every soil kind in last soil position
        // against every tag kind at the tag's first
        // defect position, podzol present so stage 5
        // cannot confound. Stage-major order must
        // name the soil defect even though a
        // position-major scan across both sets (or a
        // tag-first refactor) would reach the tag
        // defect first. (`soil set` distinguishes the
        // duplicated-soil row from a duplicated tag.)
        for (soils, name, kind) in [
            (["podzol", "dirt", "Dirt"],
             "Dirt", "malformed"),
            (["podzol", "dirt", "air"],
             "air", "collides"),
            (["podzol", "dirt", "dirt"],
             "dirt", "duplicated"),
        ] {
            for tag in [&["sand"][..],
                        &["dirt", "dirt"][..]] {
                let err =
                    require_bamboo_soil_and_tag_sets(
                        &soils, tag).unwrap_err();
                assert!(err.contains("soil set")
                    && err.contains(name)
                    && err.contains(kind)
                    && !err.contains("missing from the"),
                    "{soils:?} {tag:?}: {err}");
                if kind != "duplicated" {
                    assert!(!err.contains("duplicated"),
                        "{soils:?} {tag:?}: {err}");
                }
            }
        }
        // Three defects at once, every soil kind x
        // every tag kind with podzol also missing:
        // the soil defect still wins and neither
        // later stage is re-reported (the malformed/
        // collides vs missing-tag rows above are the
        // two already pinned singly; this completes
        // the remaining four uniformly).
        for (soils, name, kind) in [
            (["dirt", "Dirt"], "Dirt", "malformed"),
            (["dirt", "air"], "air", "collides"),
            (["dirt", "dirt"], "dirt", "duplicated"),
        ] {
            for tag in [&["sand"][..],
                        &["dirt", "dirt"][..]] {
                let err =
                    require_bamboo_soil_and_tag_sets(
                        &soils, tag).unwrap_err();
                assert!(err.contains("soil set")
                    && err.contains(name)
                    && err.contains(kind)
                    && !err.contains("missing from the")
                    && !err.contains("missing podzol"),
                    "{soils:?} {tag:?}: {err}");
            }
        }
        // Soil position-major holds with a tag defect
        // behind it too: all six soil-kind orderings
        // against a missing tag member (and missing
        // podzol) still name the first soil defect,
        // never the tag member a kind-major or
        // tag-first scan would surface.
        for (soils, name, kind) in [
            (["dirt", "Dirt", "air", "dirt"],
             "Dirt", "malformed"),
            (["dirt", "Dirt", "dirt", "air"],
             "Dirt", "malformed"),
            (["dirt", "air", "Dirt", "dirt"],
             "air", "collides"),
            (["dirt", "air", "dirt", "Dirt"],
             "air", "collides"),
            (["dirt", "dirt", "Dirt", "air"],
             "dirt", "duplicated"),
            (["dirt", "dirt", "air", "Dirt"],
             "dirt", "duplicated"),
        ] {
            let err = require_bamboo_soil_and_tag_sets(
                &soils, &["sand"]).unwrap_err();
            assert!(err.contains(name)
                && err.contains(kind)
                && !err.contains("missing from the")
                && !err.contains("missing podzol"),
                "{soils:?}: {err}");
        }
        // Malformed/reserved-looking tag members get
        // no gate of their own at any position: they
        // are missing-from-the-soils in tag order,
        // so whichever of them / a plain missing
        // member comes first is named, never
        // reclassified malformed/collides by a
        // soil-style scan of the tag.
        for (tag, first, second) in [
            (["minecraft:dirt", "sand"],
             "minecraft:dirt", "sand"),
            (["sand", "minecraft:dirt"],
             "sand", "minecraft:dirt"),
            (["air", "sand"], "air", "sand"),
            (["sand", "air"], "sand", "air"),
        ] {
            let err = require_bamboo_soil_and_tag_sets(
                &["grass_block", "podzol"], &tag)
                .unwrap_err();
            assert!(err.contains(first)
                && err.contains("missing from the")
                && !err.contains(second)
                && !err.contains("malformed")
                && !err.contains("collides"),
                "{tag:?}: {err}");
        }
        // Empty stages against the remaining
        // combinations: empty soil beats a single
        // missing tag member (a duplicated tag
        // defect cannot be first with no soils --
        // its first member is already missing, as
        // pinned above), and empty tag beats a
        // duplicated soil with podzol also missing.
        let err = require_bamboo_soil_and_tag_sets(
            &[], &["dirt"]).unwrap_err();
        assert!(err.contains("soil set")
            && err.contains("empty/missing")
            && !err.contains("missing from the"),
            "{err}");
        let err = require_bamboo_soil_and_tag_sets(
            &["dirt", "dirt"], &[]).unwrap_err();
        assert!(err.contains("tag")
            && err.contains("empty/missing")
            && !err.contains("duplicated")
            && !err.contains("missing podzol"),
            "{err}");
        // Stage-major, every feasible three-stage
        // combination at once, positions reversed
        // where positions exist: the only three-stage
        // defect sets that can co-occur are empty
        // soil + (empty tag | tag defect) + missing
        // podzol, empty tag + soil defect + missing
        // podzol, and soil defect + tag defect +
        // missing podzol (an empty set cannot also
        // carry a member defect). In each the
        // earliest stage is named and no later stage
        // is re-reported, even when the later defect
        // sits at an earlier position in its set
        // than the winning defect does in its own:
        // a position-major scan across both sets, or
        // any stage reordering in a refactor, fails
        // here. (The soil x tag x podzol rows above
        // place the soil defect second; below it is
        // last, behind two clean soils, while the
        // tag defect is first/second.)
        for tag in [&[][..], &["sand"][..]] {
            let err = require_bamboo_soil_and_tag_sets(
                &[], tag).unwrap_err();
            assert!(err.contains("soil set")
                && err.contains("empty/missing")
                && !err.contains("tag")
                && !err.contains("sand")
                && !err.contains("missing from the")
                && !err.contains("missing podzol"),
                "{tag:?}: {err}");
        }
        for soils in [["dirt", "Dirt"], ["dirt", "air"],
                      ["dirt", "dirt"]] {
            let err = require_bamboo_soil_and_tag_sets(
                &soils, &[]).unwrap_err();
            assert!(err.contains("tag")
                && err.contains("empty/missing")
                && !err.contains("malformed")
                && !err.contains("collides")
                && !err.contains("duplicated")
                && !err.contains("missing podzol"),
                "{soils:?}: {err}");
        }
        for (soils, name, kind) in [
            (["grass_block", "dirt", "Dirt"],
             "Dirt", "malformed"),
            (["grass_block", "dirt", "air"],
             "air", "collides"),
            (["grass_block", "dirt", "dirt"],
             "dirt", "duplicated"),
        ] {
            for tag in [&["sand"][..],
                        &["grass_block", "grass_block"][..]] {
                let err =
                    require_bamboo_soil_and_tag_sets(
                        &soils, tag).unwrap_err();
                assert!(err.contains("soil set")
                    && err.contains(name)
                    && err.contains(kind)
                    && !err.contains("beneath_bamboo")
                    && !err.contains("missing from the")
                    && !err.contains("missing podzol"),
                    "{soils:?} {tag:?}: {err}");
                if kind != "duplicated" {
                    assert!(!err.contains("duplicated"),
                        "{soils:?} {tag:?}: {err}");
                }
            }
        }
        // Same-kind pairs in both orders, with a
        // later-stage defect behind each: the first
        // offender follows position, never a fixed
        // name priority (only one order of each pair
        // was pinned above), and the later stage
        // stays masked whichever name wins.
        for (soils, name, other, kind) in [
            (["Dirt", "Sand"], "Dirt", "Sand",
             "malformed"),
            (["Sand", "Dirt"], "Sand", "Dirt",
             "malformed"),
            (["air", "stone"], "air", "stone",
             "collides"),
            (["stone", "air"], "stone", "air",
             "collides"),
        ] {
            let err = require_bamboo_soil_and_tag_sets(
                &soils, &["sand"]).unwrap_err();
            assert!(err.contains(name)
                && err.contains(kind)
                && !err.contains(other)
                && !err.contains("missing from the")
                && !err.contains("missing podzol"),
                "{soils:?}: {err}");
        }
        for (soils, name, other) in [
            (["dirt", "grass_block", "grass_block",
              "dirt"], "grass_block", "dirt"),
            (["grass_block", "dirt", "dirt",
              "grass_block"], "dirt", "grass_block"),
        ] {
            let err = require_bamboo_soil_and_tag_sets(
                &soils, &["sand"]).unwrap_err();
            assert!(err.contains("soil set")
                && err.contains(&format!("member {name}"))
                && err.contains("duplicated")
                && !err.contains(
                    &format!("member {other}"))
                && !err.contains("missing from the")
                && !err.contains("missing podzol"),
                "{soils:?}: {err}");
        }
        // Tag same-kind pairs in both orders, with
        // missing podzol behind them: the first
        // missing/duplicated member wins by
        // position, and stage 5 stays masked.
        for (tag, name, other) in [
            (["sand", "gravel"], "sand", "gravel"),
            (["gravel", "sand"], "gravel", "sand"),
        ] {
            let err = require_bamboo_soil_and_tag_sets(
                &["grass_block", "dirt"], &tag)
                .unwrap_err();
            assert!(err.contains(
                    &format!("member {name}"))
                && err.contains("missing from the")
                && !err.contains(other)
                && !err.contains("missing podzol"),
                "{tag:?}: {err}");
        }
        for (tag, name, other) in [
            (["dirt", "grass_block", "grass_block",
              "dirt"], "grass_block", "dirt"),
            (["grass_block", "dirt", "dirt",
              "grass_block"], "dirt", "grass_block"),
        ] {
            let err = require_bamboo_soil_and_tag_sets(
                &["grass_block", "dirt"], &tag)
                .unwrap_err();
            assert!(err.contains(
                    &format!("member {name}"))
                && err.contains("duplicated")
                && !err.contains(
                    &format!("member {other}"))
                && !err.contains("missing from the")
                && !err.contains("missing podzol"),
                "{tag:?}: {err}");
        }
        // Empty tag (stage 2) against every soil
        // kind in last position (stage 3) with
        // podzol also missing (stage 5): stage-major
        // order names the empty tag even behind two
        // clean soils (above, the defect sat second).
        for soils in [
            ["grass_block", "dirt", "Dirt"],
            ["grass_block", "dirt", "air"],
            ["grass_block", "dirt", "dirt"],
        ] {
            let err = require_bamboo_soil_and_tag_sets(
                &soils, &[]).unwrap_err();
            assert!(err.contains("tag")
                && err.contains("empty/missing")
                && !err.contains("malformed")
                && !err.contains("collides")
                && !err.contains("duplicated")
                && !err.contains("missing podzol"),
                "{soils:?}: {err}");
        }
        // Empty tag (stage 2) against same-kind soil
        // pairs in both orders (stage 3), with podzol
        // also missing (stage 5): stage-major order
        // names the empty tag whichever member of the
        // pair would win position-major, and neither
        // member nor kind is re-reported. (Same-kind
        // pairs above sit behind a tag defect, and
        // empty tag above faced single soil defects;
        // a refactor scanning soils before the empty
        // tag, or sorting same-kind pairs by name,
        // fails here in at least one order.)
        for soils in [
            &["Dirt", "Sand"][..],
            &["Sand", "Dirt"][..],
            &["air", "stone"][..],
            &["stone", "air"][..],
            &["dirt", "grass_block", "grass_block",
              "dirt"][..],
            &["grass_block", "dirt", "dirt",
              "grass_block"][..],
        ] {
            let err = require_bamboo_soil_and_tag_sets(
                soils, &[]).unwrap_err();
            assert!(err.contains("tag")
                && err.contains("empty/missing")
                && !err.contains("soil set")
                && !err.contains("malformed")
                && !err.contains("collides")
                && !err.contains("duplicated")
                && !err.contains("missing podzol"),
                "{soils:?}: {err}");
            for name in ["Dirt", "Sand", "air", "stone",
                         "member dirt",
                         "member grass_block"] {
                assert!(!err.contains(name),
                    "{soils:?} {name}: {err}");
            }
        }
        // Cross-stage permutation factorial: every
        // soil-kind ordering (stage 3) against every
        // tag-kind ordering (stage 4), with podzol
        // missing behind both (stage 5) -- all 36
        // combinations, not only one permutation set
        // against a single later defect. Stage-major
        // order must name the first soil defect in
        // every cell; a tag-first, kind-major, or
        // position-across-sets scan surfaces a tag
        // member (or missing podzol) in some cell.
        // (`beneath_bamboo` distinguishes a tag-stage
        // report from the duplicated-soil rows.)
        let soil_perms = [
            (["dirt", "Dirt", "air", "dirt"],
             "Dirt", "malformed"),
            (["dirt", "Dirt", "dirt", "air"],
             "Dirt", "malformed"),
            (["dirt", "air", "Dirt", "dirt"],
             "air", "collides"),
            (["dirt", "air", "dirt", "Dirt"],
             "air", "collides"),
            (["dirt", "dirt", "Dirt", "air"],
             "dirt", "duplicated"),
            (["dirt", "dirt", "air", "Dirt"],
             "dirt", "duplicated"),
        ];
        let tag_perms = [
            ["dirt", "sand", "dirt", "gravel"],
            ["dirt", "sand", "gravel", "dirt"],
            ["dirt", "dirt", "sand", "gravel"],
            ["dirt", "dirt", "gravel", "sand"],
            ["dirt", "gravel", "sand", "dirt"],
            ["dirt", "gravel", "dirt", "sand"],
        ];
        let mut cross_stage_permutation_factorial = 0;
        for (soils, name, kind) in soil_perms {
            for tag in tag_perms {
                let err =
                    require_bamboo_soil_and_tag_sets(
                        &soils, &tag).unwrap_err();
                assert!(err.contains("soil set")
                    && err.contains(name)
                    && err.contains(kind)
                    && !err.contains("beneath_bamboo")
                    && !err.contains("missing from the")
                    && !err.contains("missing podzol"),
                    "{soils:?} {tag:?}: {err}");
                if kind != "duplicated" {
                    assert!(!err.contains("duplicated"),
                        "{soils:?} {tag:?}: {err}");
                }
                cross_stage_permutation_factorial += 1;
            }
        }
        assert_eq!(cross_stage_permutation_factorial, 36);
        // Empty stages against every permutation of
        // the next defect stage (missing podzol
        // behind all twelve): empty soil (stage 1)
        // beats every tag ordering, and empty tag
        // (stage 2) beats every soil ordering,
        // whichever defect would win position-major
        // inside that ordering.
        let mut empty_stage_factorial = 0;
        for tag in tag_perms {
            let err = require_bamboo_soil_and_tag_sets(
                &[], &tag).unwrap_err();
            assert!(err.contains("soil set")
                && err.contains("empty/missing")
                && !err.contains("beneath_bamboo")
                && !err.contains("missing from the")
                && !err.contains("duplicated")
                && !err.contains("missing podzol"),
                "{tag:?}: {err}");
            empty_stage_factorial += 1;
        }
        for (soils, _, _) in soil_perms {
            let err = require_bamboo_soil_and_tag_sets(
                &soils, &[]).unwrap_err();
            assert!(err.contains("tag")
                && err.contains("empty/missing")
                && !err.contains("malformed")
                && !err.contains("collides")
                && !err.contains("duplicated")
                && !err.contains("missing podzol"),
                "{soils:?}: {err}");
            empty_stage_factorial += 1;
        }
        assert_eq!(empty_stage_factorial, 12);
        // Order inside a valid tag set is not membership:
        // reversed replaceable members and a minimal
        // one-soil set still pass.
        let mut reversed = PODZOL_REPLACEABLE.to_vec();
        reversed.reverse();
        assert!(require_bamboo_soil_and_tag_sets(
            SOILS, &reversed).is_ok());
        assert!(require_bamboo_soil_and_tag_sets(
            &["podzol"], &["podzol"]).is_ok());
    }

    #[test]
    fn guard_first_offender_every_interleaving() {
        // Every interleaving, not only defect-order
        // permutations behind a fixed clean prefix:
        // all 720 index permutations of six entries
        // per set (clean members, two distinct
        // first-occurrence defects, and one name
        // twice so its second occurrence is the
        // duplicate wherever the pair lands). The
        // first offender is whichever defect sits
        // earliest; a scan that sorted, deduplicated
        // before checking, checked kinds in a fixed
        // order, or stopped at a clean prefix names
        // a different member in some interleaving.
        // Winner counts are exact: each
        // first-occurrence kind wins 300 orderings,
        // the duplicate (which needs its twin ahead
        // of both rivals) wins 120 -- position, not
        // kind priority. (Identical twins mean each
        // distinct ordering is covered twice.)
        let soil_entries = ["podzol", "grass_block",
                            "Dirt", "air",
                            "dirt", "dirt"];
        let mut soil_winners = [0usize; 3];
        for code in 0..720usize {
            let mut pool: Vec<usize> =
                (0..6).collect();
            let mut rest = code;
            let mut soils: Vec<&str> = Vec::new();
            for radix in (1..=6usize).rev() {
                let pick = rest % radix;
                rest /= radix;
                soils.push(
                    soil_entries[pool.remove(pick)]);
            }
            // Independent oracle: earliest defective
            // position wins. Podzol is present, so
            // stage 5 cannot mask, and the missing
            // tag member behind stage 3 (stage 4)
            // must never be named.
            let (name, kind, slot) = soils.iter()
                .enumerate()
                .find_map(|(i, soil)| match *soil {
                    "Dirt" =>
                        Some(("Dirt", "malformed", 0)),
                    "air" =>
                        Some(("air", "collides", 1)),
                    "dirt" if soils[..i]
                        .contains(&"dirt") =>
                        Some(("dirt", "duplicated", 2)),
                    _ => None,
                })
                .expect("every ordering has a defect");
            let err = require_bamboo_soil_and_tag_sets(
                &soils, &["sand"]).unwrap_err();
            assert!(err.contains("soil set")
                && err.contains(name)
                && err.contains(kind)
                && !err.contains("beneath_bamboo")
                && !err.contains("missing from the")
                && !err.contains("missing podzol"),
                "{soils:?}: {err}");
            for other in ["malformed", "collides",
                          "duplicated"] {
                if other != kind {
                    assert!(!err.contains(other),
                        "{soils:?}: {err}");
                }
            }
            // Empty tag (stage 2) beats every soil
            // interleaving (stage 3) likewise.
            let err = require_bamboo_soil_and_tag_sets(
                &soils, &[]).unwrap_err();
            assert!(err.contains("tag")
                && err.contains("empty/missing")
                && !err.contains("soil set")
                && !err.contains("malformed")
                && !err.contains("collides")
                && !err.contains("duplicated")
                && !err.contains("missing podzol"),
                "{soils:?}: {err}");
            soil_winners[slot] += 1;
        }
        assert_eq!(soil_winners, [300, 300, 120]);
        // Tag side likewise: clean podzol/grass
        // members, missing sand/gravel, dirt twice
        // (a soil, so only its second occurrence
        // defects), podzol present in the soils so
        // stage 5 cannot mask the tag winner.
        let tag_entries = ["podzol", "grass_block",
                           "sand", "gravel",
                           "dirt", "dirt"];
        let mut tag_winners = [0usize; 3];
        for code in 0..720usize {
            let mut pool: Vec<usize> =
                (0..6).collect();
            let mut rest = code;
            let mut tag: Vec<&str> = Vec::new();
            for radix in (1..=6usize).rev() {
                let pick = rest % radix;
                rest /= radix;
                tag.push(
                    tag_entries[pool.remove(pick)]);
            }
            let (name, kind, slot) = tag.iter()
                .enumerate()
                .find_map(|(i, member)| match *member {
                    "sand" => Some((
                        "sand", "missing from the", 0)),
                    "gravel" => Some((
                        "gravel", "missing from the", 1)),
                    "dirt" if tag[..i]
                        .contains(&"dirt") => Some((
                        "dirt", "duplicated", 2)),
                    _ => None,
                })
                .expect("every ordering has a defect");
            let err = require_bamboo_soil_and_tag_sets(
                &["podzol", "grass_block", "dirt"],
                &tag).unwrap_err();
            assert!(err.contains("beneath_bamboo")
                && err.contains(
                    &format!("member {name}"))
                && err.contains(kind)
                && !err.contains("missing podzol"),
                "{tag:?}: {err}");
            for other in ["sand", "gravel"] {
                if other != name {
                    assert!(!err.contains(other),
                        "{tag:?}: {err}");
                }
            }
            if kind == "duplicated" {
                assert!(
                    !err.contains("missing from the"),
                    "{tag:?}: {err}");
            } else {
                assert!(!err.contains("duplicated"),
                    "{tag:?}: {err}");
            }
            // Empty soil set (stage 1) beats every
            // tag interleaving (stage 4) likewise.
            let err = require_bamboo_soil_and_tag_sets(
                &[], &tag).unwrap_err();
            assert!(err.contains("soil set")
                && err.contains("empty/missing")
                && !err.contains("beneath_bamboo")
                && !err.contains("missing from the")
                && !err.contains("duplicated")
                && !err.contains("missing podzol"),
                "{tag:?}: {err}");
            tag_winners[slot] += 1;
        }
        assert_eq!(tag_winners, [300, 300, 120]);
    }

    #[test]
    fn guard_three_defect_combinations_exhaustive() {
        // Every feasible combination of three defect
        // kinds at once, in one matrix, plus the
        // exact-three cases no fourth defect masks.
        // Kinds: empty soil, empty tag, soil
        // malformed/collides/duplicated, tag
        // missing/duplicated, missing podzol. The
        // infeasible triples are exactly: empty soil
        // with any soil-member kind and empty tag
        // with any tag-member kind (an empty set
        // carries no member defect), and tag
        // duplicated beside empty soils without tag
        // missing (the first occurrence is already
        // missing, pinned present-but-masked below).
        // The winner is always the earliest stage;
        // no later kind is re-reported.
        let mut cases = 0;
        // Stage triples: empty soil x (empty tag |
        // tag missing | tag missing+duplicated) x
        // missing podzol; empty tag x every soil
        // kind x missing podzol; every soil kind x
        // every tag kind x missing podzol.
        let stage_triples: &[(&[&str], &[&str], &str, &str)] = &[
            (&[], &[], "soil set", "empty/missing"),
            (&[], &["sand"], "soil set", "empty/missing"),
            (&[], &["sand", "sand"], "soil set",
             "empty/missing"),
            (&["dirt", "Dirt"], &[], "tag",
             "empty/missing"),
            (&["dirt", "air"], &[], "tag",
             "empty/missing"),
            (&["dirt", "dirt"], &[], "tag",
             "empty/missing"),
            (&["dirt", "Dirt"], &["sand"], "Dirt",
             "malformed"),
            (&["dirt", "Dirt"], &["dirt", "dirt"],
             "Dirt", "malformed"),
            (&["dirt", "air"], &["sand"], "air",
             "collides"),
            (&["dirt", "air"], &["dirt", "dirt"],
             "air", "collides"),
            (&["dirt", "dirt"], &["sand"], "dirt",
             "duplicated"),
            (&["dirt", "dirt"], &["dirt", "dirt"],
             "dirt", "duplicated"),
        ];
        for (soils, tag, name, kind) in stage_triples {
            let err = require_bamboo_soil_and_tag_sets(
                soils, tag).unwrap_err();
            assert!(err.contains(name)
                && err.contains(kind)
                && !err.contains("missing from the")
                && !err.contains("missing podzol"),
                "{soils:?} {tag:?}: {err}");
            if *name != "tag" {
                assert!(!err.contains("beneath_bamboo"),
                    "{soils:?} {tag:?}: {err}");
            }
            if *kind == "duplicated" {
                assert!(err.contains("soil set"),
                    "{soils:?} {tag:?}: {err}");
            }
            cases += 1;
        }
        // Exact three with podzol present, so stage
        // 5 cannot mask a stage reordering: two
        // distinct soil kinds in both orders (all
        // six ordered pairs) against each tag kind.
        // The first soil defect wins by position,
        // never by a fixed kind priority.
        let two_soil_kinds: &[(&[&str], &str, &str)] = &[
            (&["podzol", "Dirt", "air"], "Dirt",
             "malformed"),
            (&["podzol", "air", "Dirt"], "air",
             "collides"),
            (&["podzol", "dirt", "Dirt", "dirt"],
             "Dirt", "malformed"),
            (&["podzol", "dirt", "dirt", "Dirt"],
             "dirt", "duplicated"),
            (&["podzol", "dirt", "air", "dirt"],
             "air", "collides"),
            (&["podzol", "dirt", "dirt", "air"],
             "dirt", "duplicated"),
        ];
        for (soils, name, kind) in two_soil_kinds {
            for tag in [&["sand"][..],
                        &["podzol", "podzol"][..]] {
                let err =
                    require_bamboo_soil_and_tag_sets(
                        soils, tag).unwrap_err();
                assert!(err.contains("soil set")
                    && err.contains(name)
                    && err.contains(kind)
                    && !err.contains("beneath_bamboo")
                    && !err.contains("missing from the")
                    && !err.contains("missing podzol"),
                    "{soils:?} {tag:?}: {err}");
                for other in ["malformed", "collides",
                              "duplicated"] {
                    if other != *kind {
                        assert!(!err.contains(other),
                            "{soils:?} {tag:?}: {err}");
                    }
                }
                cases += 1;
            }
        }
        // One soil kind against both tag kinds in
        // both orders, podzol present: the soil
        // defect wins whichever tag defect would
        // win position-major inside the tag.
        let one_soil_kind: &[(&[&str], &str, &str)] = &[
            (&["podzol", "Dirt"], "Dirt", "malformed"),
            (&["podzol", "air"], "air", "collides"),
            (&["podzol", "dirt", "dirt"], "dirt",
             "duplicated"),
        ];
        for (soils, name, kind) in one_soil_kind {
            for tag in [&["sand", "podzol", "podzol"][..],
                        &["podzol", "podzol", "sand"][..]] {
                let err =
                    require_bamboo_soil_and_tag_sets(
                        soils, tag).unwrap_err();
                assert!(err.contains("soil set")
                    && err.contains(name)
                    && err.contains(kind)
                    && !err.contains("beneath_bamboo")
                    && !err.contains("missing from the")
                    && !err.contains("missing podzol"),
                    "{soils:?} {tag:?}: {err}");
                if *kind != "duplicated" {
                    assert!(!err.contains("duplicated"),
                        "{soils:?} {tag:?}: {err}");
                }
                cases += 1;
            }
        }
        // Empty tag against two distinct soil kinds
        // in both orders, podzol present: stage 2
        // wins and neither soil kind is named.
        for (soils, _, _) in two_soil_kinds {
            let err = require_bamboo_soil_and_tag_sets(
                soils, &[]).unwrap_err();
            assert!(err.contains("tag")
                && err.contains("empty/missing")
                && !err.contains("soil set")
                && !err.contains("malformed")
                && !err.contains("collides")
                && !err.contains("duplicated")
                && !err.contains("missing podzol"),
                "{soils:?}: {err}");
            cases += 1;
        }
        // Both tag kinds in both orders against
        // missing podzol, minimal exact three: the
        // first tag defect wins by position and
        // stage 5 stays masked.
        for (tag, name, kind) in [
            (&["sand", "dirt", "dirt"][..], "sand",
             "missing from the"),
            (&["dirt", "dirt", "sand"][..], "dirt",
             "duplicated"),
        ] {
            let err = require_bamboo_soil_and_tag_sets(
                &["grass_block", "dirt"], tag)
                .unwrap_err();
            assert!(err.contains("beneath_bamboo")
                && err.contains(
                    &format!("member {name}"))
                && err.contains(kind)
                && !err.contains("missing podzol"),
                "{tag:?}: {err}");
            cases += 1;
        }
        // Two distinct soil kinds in both orders
        // against missing podzol behind a clean
        // tag: the first soil defect wins and the
        // podzol check is not re-reported.
        let two_soil_no_podzol: &[(&[&str], &str, &str)] =
            &[
            (&["dirt", "Dirt", "air"], "Dirt",
             "malformed"),
            (&["dirt", "air", "Dirt"], "air",
             "collides"),
            (&["dirt", "Dirt", "dirt"], "Dirt",
             "malformed"),
            (&["dirt", "dirt", "Dirt"], "dirt",
             "duplicated"),
            (&["dirt", "air", "dirt"], "air",
             "collides"),
            (&["dirt", "dirt", "air"], "dirt",
             "duplicated"),
        ];
        for (soils, name, kind) in two_soil_no_podzol {
            let err = require_bamboo_soil_and_tag_sets(
                soils, &["dirt"]).unwrap_err();
            assert!(err.contains("soil set")
                && err.contains(name)
                && err.contains(kind)
                && !err.contains("beneath_bamboo")
                && !err.contains("missing podzol"),
                "{soils:?}: {err}");
            for other in ["malformed", "collides",
                          "duplicated"] {
                if other != *kind {
                    assert!(!err.contains(other),
                        "{soils:?}: {err}");
                }
            }
            cases += 1;
        }
        // Same-kind triples in every order, clean
        // otherwise (podzol present): the first
        // offender wins by position, never by a
        // fixed name priority, for all five
        // per-member kinds.
        for names in [
            ["Dirt", "Sand", "Gravel"],
            ["Dirt", "Gravel", "Sand"],
            ["Sand", "Dirt", "Gravel"],
            ["Sand", "Gravel", "Dirt"],
            ["Gravel", "Dirt", "Sand"],
            ["Gravel", "Sand", "Dirt"],
        ] {
            let soils = ["podzol", names[0], names[1],
                         names[2]];
            let err = require_bamboo_soil_and_tag_sets(
                &soils, &["podzol"]).unwrap_err();
            assert!(err.contains(names[0])
                && err.contains("malformed")
                && !err.contains(names[1])
                && !err.contains(names[2])
                && !err.contains("collides")
                && !err.contains("duplicated"),
                "{soils:?}: {err}");
            cases += 1;
        }
        for names in [
            ["air", "stone", "cave_air"],
            ["air", "cave_air", "stone"],
            ["stone", "air", "cave_air"],
            ["stone", "cave_air", "air"],
            ["cave_air", "air", "stone"],
            ["cave_air", "stone", "air"],
        ] {
            let soils = ["podzol", names[0], names[1],
                         names[2]];
            let err = require_bamboo_soil_and_tag_sets(
                &soils, &["podzol"]).unwrap_err();
            assert!(err.contains(&format!(
                    "member {} collides", names[0]))
                && !err.contains(&format!(
                    "member {} ", names[1]))
                && !err.contains(&format!(
                    "member {} ", names[2]))
                && !err.contains("malformed")
                && !err.contains("duplicated"),
                "{soils:?}: {err}");
            cases += 1;
        }
        for names in [
            ["dirt", "grass_block", "sand"],
            ["dirt", "sand", "grass_block"],
            ["grass_block", "dirt", "sand"],
            ["grass_block", "sand", "dirt"],
            ["sand", "dirt", "grass_block"],
            ["sand", "grass_block", "dirt"],
        ] {
            let soils = ["podzol", "dirt",
                         "grass_block", "sand",
                         names[0], names[1], names[2]];
            let err = require_bamboo_soil_and_tag_sets(
                &soils, &["podzol"]).unwrap_err();
            assert!(err.contains("soil set")
                && err.contains(&format!(
                    "member {} is duplicated", names[0]))
                && !err.contains(&format!(
                    "member {} ", names[1]))
                && !err.contains(&format!(
                    "member {} ", names[2])),
                "{soils:?}: {err}");
            cases += 1;
        }
        for names in [
            ["sand", "gravel", "clay"],
            ["sand", "clay", "gravel"],
            ["gravel", "sand", "clay"],
            ["gravel", "clay", "sand"],
            ["clay", "sand", "gravel"],
            ["clay", "gravel", "sand"],
        ] {
            let err = require_bamboo_soil_and_tag_sets(
                &["podzol", "dirt"], &names).unwrap_err();
            assert!(err.contains(&format!(
                    "member {} is missing from the",
                    names[0]))
                && !err.contains(names[1])
                && !err.contains(names[2])
                && !err.contains("duplicated")
                && !err.contains("missing podzol"),
                "{names:?}: {err}");
            cases += 1;
        }
        for names in [
            ["dirt", "grass_block", "sand"],
            ["dirt", "sand", "grass_block"],
            ["grass_block", "dirt", "sand"],
            ["grass_block", "sand", "dirt"],
            ["sand", "dirt", "grass_block"],
            ["sand", "grass_block", "dirt"],
        ] {
            let tag = ["dirt", "grass_block", "sand",
                       names[0], names[1], names[2]];
            let err = require_bamboo_soil_and_tag_sets(
                &["podzol", "dirt", "grass_block",
                  "sand"], &tag).unwrap_err();
            assert!(err.contains("beneath_bamboo")
                && err.contains(&format!(
                    "member {} is duplicated", names[0]))
                && !err.contains(&format!(
                    "member {} ", names[1]))
                && !err.contains(&format!(
                    "member {} ", names[2]))
                && !err.contains("missing from the"),
                "{tag:?}: {err}");
            cases += 1;
        }
        // Podzol/bamboo-named triples: the named
        // block being the defective member itself
        // never reclassifies the defect or falls
        // through to the missing-podzol stage.
        let err = require_bamboo_soil_and_tag_sets(
            &["Podzol"], &["sand"]).unwrap_err();
        assert!(err.contains("Podzol")
            && err.contains("malformed")
            && !err.contains("beneath_bamboo")
            && !err.contains("missing from the")
            && !err.contains("missing podzol"), "{err}");
        cases += 1;
        for tag in [&["dirt", "podzol", "podzol"][..],
                    &["podzol", "dirt", "dirt"][..]] {
            let err = require_bamboo_soil_and_tag_sets(
                &["grass_block", "dirt"], tag)
                .unwrap_err();
            assert!(err.contains(
                    "member podzol is missing from the")
                && !err.contains("duplicated")
                && !err.contains("missing podzol"),
                "{tag:?}: {err}");
            cases += 1;
        }
        for tag in [&["sand"][..],
                    &["podzol", "podzol"][..]] {
            let err = require_bamboo_soil_and_tag_sets(
                &["podzol", "podzol"], tag).unwrap_err();
            assert!(err.contains("soil set")
                && err.contains(
                    "member podzol is duplicated")
                && !err.contains("beneath_bamboo")
                && !err.contains("missing"),
                "{tag:?}: {err}");
            cases += 1;
        }
        for soil in ["bamboo", "bamboo_sapling"] {
            let err = require_bamboo_soil_and_tag_sets(
                &[soil], &["sand"]).unwrap_err();
            assert!(err.contains(&format!(
                    "member {soil} collides"))
                && !err.contains("beneath_bamboo")
                && !err.contains("missing from the")
                && !err.contains("missing podzol"),
                "{soil}: {err}");
            cases += 1;
        }
        // Malformed/reserved-looking tag members,
        // duplicated, with podzol also missing:
        // missing-from-the-soils at the first
        // occurrence wins; no soil-style kind and
        // no duplicate is re-reported.
        let err = require_bamboo_soil_and_tag_sets(
            &["grass_block", "dirt"],
            &["minecraft:dirt", "minecraft:dirt"])
            .unwrap_err();
        assert!(err.contains(
                "member minecraft:dirt is missing \
                 from the")
            && !err.contains("duplicated")
            && !err.contains("malformed")
            && !err.contains("missing podzol"), "{err}");
        cases += 1;
        let err = require_bamboo_soil_and_tag_sets(
            &["grass_block", "dirt"], &["air", "air"])
            .unwrap_err();
        assert!(err.contains(
                "member air is missing from the")
            && !err.contains("duplicated")
            && !err.contains("collides")
            && !err.contains("missing podzol"), "{err}");
        cases += 1;
        assert_eq!(cases, 83);
    }

    #[test]
    fn podzol_missing_from_soils_fails_even_if_tag_omits_it() {
        // The tag check only names members absent from
        // the soils; if podzol is dropped from both
        // sets it slips through, yet the disc still
        // writes podzol and the feature decode resolves
        // its default from the soil-built registry.
        // The guard must name it instead.
        let err = require_bamboo_soil_and_tag_sets(
            &["grass_block", "dirt"], &["grass_block"])
            .unwrap_err();
        assert!(err.contains("podzol")
            && err.contains("missing"), "{err}");
        // An earlier tag defect still wins: a missing
        // tag member is named before the podzol check.
        let err = require_bamboo_soil_and_tag_sets(
            &["grass_block"], &["grass_block", "dirt"])
            .unwrap_err();
        assert!(err.contains("dirt")
            && err.contains("missing"), "{err}");
        assert!(require_bamboo_soil_and_tag_sets(
            SOILS, PODZOL_REPLACEABLE).is_ok());
    }

    #[test]
    fn every_soil_guard_mutations_exhaustively_pinned() {
        // Per-soil exhaustive mutations of the guard:
        // the canonical pin above fixes the set, but
        // each of the 15 members must individually
        // behave the same under duplication, removal,
        // tag membership and malformed respelling, so
        // no single soil (e.g. a suspicious member)
        // is special-cased or silently droppable.
        assert_eq!(SOILS.len(), 15);
        // Complement of the podzol tag is exactly the
        // nine non-replaceable soils, in soil order.
        assert_eq!(
            SOILS.iter()
                .filter(|soil| !PODZOL_REPLACEABLE
                    .contains(*soil))
                .copied().collect::<Vec<_>>(),
            ["mycelium", "mud", "pale_moss_block",
             "muddy_mangrove_roots", "sand", "red_sand",
             "suspicious_sand", "gravel",
             "suspicious_gravel"]);
        for (i, soil) in SOILS.iter().enumerate() {
            assert_eq!(SOILS.iter()
                .filter(|s| **s == *soil).count(), 1,
                "{soil}");
            assert_eq!(PODZOL_REPLACEABLE.contains(soil),
                       i < 6, "{soil}");
            // Ids are pairwise distinct and never a
            // fixed air/stone/sapling/stalk id.
            assert!(![ID_AIR, 1, 2, ID_STONE,
                       ID_BAMBOO_SAPLING]
                .contains(&name_id(soil)), "{soil}");
            assert!(!(ID_BAMBOO_BASE
                      ..ID_BAMBOO_BASE + 12)
                .contains(&name_id(soil)), "{soil}");
            for (j, other) in SOILS.iter().enumerate() {
                if j > i {
                    assert_ne!(name_id(soil),
                               name_id(other),
                               "{soil} vs {other}");
                    assert_ne!(
                        state_name(BlockStateId(
                            name_id(soil))),
                        state_name(BlockStateId(
                            name_id(other))),
                        "{soil} vs {other}");
                }
            }
            // Duplicating any one soil, or any one
            // tag member, names that soil duplicated.
            let mut dup = SOILS.to_vec();
            dup.push(*soil);
            let err = require_bamboo_soil_and_tag_sets(
                &dup, PODZOL_REPLACEABLE).unwrap_err();
            assert!(err.contains(*soil)
                && err.contains("duplicated")
                && !err.contains("malformed")
                && !err.contains("collides"),
                "{soil}: {err}");
            let err = require_bamboo_soil_and_tag_sets(
                SOILS, &[*soil, *soil]).unwrap_err();
            assert!(err.contains(*soil)
                && err.contains("duplicated"),
                "{soil}: {err}");
            // Any soil alone as the tag passes: the
            // guard checks tag/soil coherence, not
            // that the tag is the canonical six.
            assert!(require_bamboo_soil_and_tag_sets(
                SOILS, &[*soil]).is_ok(), "{soil}");
            // Any soil as the sole soil+tag passes
            // only for podzol; every other soil is
            // then missing podzol (stage 5), never
            // missing-from-the-soils.
            if *soil == "podzol" {
                assert!(require_bamboo_soil_and_tag_sets(
                    &[*soil], &[*soil]).is_ok());
            } else {
                let err =
                    require_bamboo_soil_and_tag_sets(
                        &[*soil], &[*soil]).unwrap_err();
                assert!(err.contains("missing podzol")
                    && !err.contains("missing from the"),
                    "{soil}: {err}");
            }
            // A tag member absent from the soils is
            // named missing-from-the-soils for every
            // soil, podzol included (stage 4 beats
            // the stage-5 missing-podzol report).
            let base: &[&str] = if *soil == "podzol" {
                &["dirt"]
            } else {
                &["podzol"]
            };
            let err = require_bamboo_soil_and_tag_sets(
                base, &[*soil]).unwrap_err();
            assert!(err.contains(*soil)
                && err.contains("missing from the")
                && !err.contains("missing podzol"),
                "{soil}: {err}");
            // Removing one soil from the canonical
            // set: a replaceable member (podzol
            // included) is named missing-from-the-
            // soils via the still-full tag, while
            // removing a non-replaceable soil still
            // passes -- canonical completeness is
            // the literal pin above, not the guard.
            let mut without = SOILS.to_vec();
            without.retain(|s| s != soil);
            assert_eq!(without.len(), 14, "{soil}");
            if i < 6 {
                let err =
                    require_bamboo_soil_and_tag_sets(
                        &without, PODZOL_REPLACEABLE)
                    .unwrap_err();
                assert!(err.contains(*soil)
                    && err.contains("missing from the")
                    && !err.contains("missing podzol"),
                    "{soil}: {err}");
            } else {
                assert!(require_bamboo_soil_and_tag_sets(
                    &without, PODZOL_REPLACEABLE)
                    .is_ok(), "{soil}");
            }
            // Every respelling of every soil is
            // malformed, never a dead synthetic id:
            // cased, namespaced, trailing/leading
            // underscore.
            for bad in [soil.to_ascii_uppercase(),
                        format!("minecraft:{soil}"),
                        format!("{soil}_"),
                        format!("_{soil}")] {
                let err =
                    require_bamboo_soil_and_tag_sets(
                        &[bad.as_str(), "podzol"],
                        &["podzol"]).unwrap_err();
                assert!(err.contains("malformed"),
                    "{bad}: {err}");
            }
            // Alias / fold-target substitution, per
            // soil: the sole Bedrock alias
            // `dirt_with_roots` folds to `rooted_dirt`
            // (`SOILS[4]`) in `bamboo_survives_on`, but
            // the guard itself never folds -- it sees
            // bare set members only. Replacing any
            // replaceable soil (fold target included)
            // with the alias therefore leaves that
            // soil named missing-from-the-soils via
            // the still-canonical tag, never silently
            // satisfied by the alias; replacing a
            // non-replaceable soil passes coherence
            // only (the alias is well-formed, unique
            // and non-reserved), so canonical
            // completeness stays the literal pin's
            // job, exactly as for removal above.
            assert_eq!(SOILS[4], "rooted_dirt");
            assert!(bamboo_survives_on(
                "dirt_with_roots"));
            assert_eq!(name_id("dirt_with_roots"),
                       ID_STONE, "{soil}");
            assert_eq!(name_id("rooted_dirt"), 8,
                       "{soil}");
            let mut alias_mutated = SOILS.to_vec();
            alias_mutated[i] = "dirt_with_roots";
            if i < 6 {
                let err =
                    require_bamboo_soil_and_tag_sets(
                        &alias_mutated,
                        PODZOL_REPLACEABLE)
                    .unwrap_err();
                assert!(err.contains(*soil)
                    && err.contains("missing from the")
                    && !err.contains("malformed")
                    && !err.contains("collides")
                    && !err.contains("duplicated")
                    && !err.contains("missing podzol"),
                    "{soil}: {err}");
            } else {
                assert!(require_bamboo_soil_and_tag_sets(
                    &alias_mutated, PODZOL_REPLACEABLE)
                    .is_ok(), "{soil}");
                assert!(!alias_mutated
                    .contains(soil), "{soil}");
            }
            // Replacing any soil with the fold target
            // itself: identity only at `rooted_dirt`;
            // everywhere else the second `rooted_dirt`
            // is named duplicated at the soil stage,
            // beating the tag-missing / missing-
            // podzol reports the same mutation would
            // otherwise raise for a replaceable soil.
            let mut target_mutated = SOILS.to_vec();
            target_mutated[i] = "rooted_dirt";
            if *soil == "rooted_dirt" {
                assert_eq!(target_mutated, SOILS);
                assert!(require_bamboo_soil_and_tag_sets(
                    &target_mutated, PODZOL_REPLACEABLE)
                    .is_ok());
            } else {
                let err =
                    require_bamboo_soil_and_tag_sets(
                        &target_mutated,
                        PODZOL_REPLACEABLE)
                    .unwrap_err();
                assert!(err.contains("rooted_dirt")
                    && err.contains("duplicated")
                    && !err.contains("malformed")
                    && !err.contains("collides")
                    && !err.contains("missing from the")
                    && !err.contains("missing podzol"),
                    "{soil}: {err}");
            }
            // Alias substituted into the tag, per
            // soil: `[soil]` alone passes above for
            // every soil, but `[alias]` against the
            // canonical soils fails missing-from-the-
            // soils for every soil too -- no soil,
            // fold target included, satisfies an
            // alias tag member, because the guard
            // never folds. The same alias in BOTH
            // sets (soil slot `i` and sole tag
            // member) is coherent for every soil
            // except podzol, fold target included:
            // there the fold does not rescue the
            // stage-5 missing-podzol report, so
            // replacing podzol with the alias fails
            // in both configurations, never folded
            // back to a canonical soil.
            let err = require_bamboo_soil_and_tag_sets(
                SOILS, &["dirt_with_roots"])
                .unwrap_err();
            assert!(err.contains("dirt_with_roots")
                && err.contains("missing from the")
                && !err.contains("missing podzol")
                && !err.contains("duplicated"),
                "{soil}: {err}");
            if *soil == "podzol" {
                let err =
                    require_bamboo_soil_and_tag_sets(
                        &alias_mutated,
                        &["dirt_with_roots"])
                        .unwrap_err();
                assert!(err.contains("missing podzol")
                    && !err.contains("missing from the"),
                    "{soil}: {err}");
            } else {
                assert!(require_bamboo_soil_and_tag_sets(
                    &alias_mutated,
                    &["dirt_with_roots"]).is_ok(),
                    "{soil}");
            }
        }
        // The alias is no tag member either: naming
        // it in the podzol tag is missing-from-the-
        // soils, while its fold target is present
        // and replaceable -- the fold lives in the
        // survival/reader owners, not in this guard.
        let err = require_bamboo_soil_and_tag_sets(
            SOILS, &["dirt_with_roots"]).unwrap_err();
        assert!(err.contains("dirt_with_roots")
            && err.contains("missing from the")
            && !err.contains("missing podzol"),
            "{err}");
        assert!(PODZOL_REPLACEABLE
            .contains(&"rooted_dirt"));
        assert!(!PODZOL_REPLACEABLE
            .contains(&"dirt_with_roots"));
        // Podzol removed from both sets is the sole
        // stage-5 report, with the other five
        // replaceable members still coherent.
        let mut no_podzol = SOILS.to_vec();
        no_podzol.retain(|s| *s != "podzol");
        let mut tag_no_podzol =
            PODZOL_REPLACEABLE.to_vec();
        tag_no_podzol.retain(|s| *s != "podzol");
        let err = require_bamboo_soil_and_tag_sets(
            &no_podzol, &tag_no_podzol).unwrap_err();
        assert!(err.contains("missing podzol")
            && !err.contains("missing from the"),
            "{err}");
        assert!(require_bamboo_soil_and_tag_sets(
            SOILS, PODZOL_REPLACEABLE).is_ok());
    }

    #[test]
    fn guard_diagnostics_exact_for_remaining_kinds() {
        // Exact diagnostics for the defect kinds the
        // substring pins above would let blur together:
        // malformed quotes the member (Debug), the
        // rest name it plain, and each refuses a
        // different fallback. Swapping or merging any
        // two messages fails here even if every
        // `contains` pin still passes. (Empty-soil,
        // empty-tag and missing-tag-member exact
        // strings are pinned in
        // `empty_soil_or_tag_set_fails_loudly`.)
        assert_eq!(require_bamboo_soil_and_tag_sets(
            &["Dirt", "podzol"], &["podzol"])
            .unwrap_err(),
            "bamboo soil set \
             (#minecraft:bamboo_plantable_on) \
             member \"Dirt\" is malformed (not a bare \
             short block name); refusing dead \
             synthetic-registry ids");
        assert_eq!(require_bamboo_soil_and_tag_sets(
            &["air", "podzol"], &["podzol"])
            .unwrap_err(),
            "bamboo soil set \
             (#minecraft:bamboo_plantable_on) \
             member air collides with a fixed \
             synthetic-registry block; refusing \
             ambiguous synthetic-registry ids");
        assert_eq!(require_bamboo_soil_and_tag_sets(
            &["dirt", "dirt", "podzol"], &["podzol"])
            .unwrap_err(),
            "bamboo soil set \
             (#minecraft:bamboo_plantable_on) \
             member dirt is duplicated; refusing \
             ambiguous synthetic-registry ids");
        assert_eq!(require_bamboo_soil_and_tag_sets(
            SOILS, &["dirt", "dirt"]).unwrap_err(),
            "bamboo tag \
             #minecraft:beneath_bamboo_podzol_replaceable \
             member dirt is duplicated; refusing \
             ambiguous tag membership");
        assert_eq!(require_bamboo_soil_and_tag_sets(
            &["grass_block", "dirt"], &["grass_block"])
            .unwrap_err(),
            "bamboo soil set \
             (#minecraft:bamboo_plantable_on) is missing \
             podzol, which the podzol disc writes and \
             the synthetic registry must resolve; \
             refusing opaque decode failure");
        // Non-ASCII, control and punctuation
        // respellings are malformed, never
        // canonicalised into the bare soil they
        // resemble: the charset is ASCII bytes, so
        // an accented or escaped name mints the same
        // dead synthetic id as `Dirt`.
        for bad in ["dirt\u{e9}", "d\u{ef}rt",
                    "dirt\u{7f}", "dirt\t",
                    "dirt/dirt", "dirt.dirt",
                    "dirt\\dirt"] {
            let err = require_bamboo_soil_and_tag_sets(
                &[bad, "podzol"], &["podzol"])
                .unwrap_err();
            assert!(err.contains("malformed")
                && err.contains(&format!("{bad:?}")),
                "{bad:?}: {err}");
        }
        // Near-reserved and minimal well-formed
        // names pass: the guard checks set coherence,
        // not a whitelist, so only the exact reserved
        // names collide.
        for ok in ["a", "z9", "air_block", "bambooo",
                   "stone_bricks"] {
            assert!(require_bamboo_soil_and_tag_sets(
                &[ok, "podzol"], &["podzol"]).is_ok(),
                "{ok}");
        }
    }
}

fn bamboo_state_id(age: u32, leaves: usize, stage: u32) -> u32 {
    // Clamp each axis to the registered cube (age 0..=1,
    // leaves 0..=2, stage 0..=1). Unchecked, stage 2
    // aliases leaves+1, leaves 3 aliases age+1, age 2
    // leaves the 12-state range, and huge inputs overflow.
    ID_BAMBOO_BASE + age.min(1) * 6
        + leaves.min(2) as u32 * 2 + stage.min(1)
}

/// Decode the copied Horizon feature over the synthetic
/// registry. Cached per generation thread and probability
/// (the feature owns its ids/tags; no registry reference
/// escapes), mirroring `horizon_chorus_feature`.
fn horizon_bamboo_feature(
    podzol_probability: f32,
) -> Result<BambooFeature, String> {
    // Before the cache, so an emptied set errors on
    // every call instead of hiding behind a cached
    // feature built from the old sets.
    require_bamboo_soil_and_tag_sets(
        SOILS, PODZOL_REPLACEABLE)?;
    thread_local! {
        static FEATURES: std::cell::RefCell<
            HashMap<u32, BambooFeature>> =
            std::cell::RefCell::new(HashMap::new());
    }
    FEATURES.with(|cache| {
        if let Some(feature) =
            cache.borrow().get(&podzol_probability.to_bits())
        {
            return Ok(feature.clone());
        }
        use horizon_core::nbt::Tag;
        let plain = |id: &str| {
            Tag::compound([("id", Tag::String(id.into()))])
        };
        let mut states = vec![
            plain("minecraft:air"),
            plain("minecraft:cave_air"),
            plain("minecraft:void_air"),
            plain("minecraft:stone"),
        ];
        for soil in SOILS {
            states.push(plain(&format!("minecraft:{soil}")));
        }
        states.push(plain("minecraft:bamboo_sapling"));
        for age in 0..=1u32 {
            for leaves in LEAVES {
                for stage in 0..=1u32 {
                    states.push(Tag::compound([
                        ("id", Tag::String(
                            "minecraft:bamboo".into())),
                        ("properties", Tag::compound([
                            ("age", Tag::String(
                                age.to_string().as_str().into())),
                            ("leaves", Tag::String(
                                (*leaves).into())),
                            ("stage", Tag::String(
                                stage.to_string().as_str().into())),
                        ])),
                    ]));
                }
            }
        }
        let mut defaults: Vec<(String, Tag)> = vec![
            ("minecraft:air".into(), Tag::Int(0)),
            ("minecraft:cave_air".into(), Tag::Int(1)),
            ("minecraft:void_air".into(), Tag::Int(2)),
            ("minecraft:stone".into(), Tag::Int(3)),
            ("minecraft:bamboo_sapling".into(),
             Tag::Int(ID_BAMBOO_SAPLING as i32)),
            // Java default: age 0, leaves none, stage 0.
            ("minecraft:bamboo".into(),
             Tag::Int(bamboo_state_id(0, 0, 0) as i32)),
        ];
        for (i, soil) in SOILS.iter().enumerate() {
            defaults.push((
                format!("minecraft:{soil}"),
                Tag::Int(4 + i as i32),
            ));
        }
        let registry = horizon_world::registry::BlockRegistry::
            from_nbt(&Tag::compound([
                ("DataVersion",
                 Tag::Int(horizon_world::DATA_VERSION)),
                ("states", Tag::List(states)),
                ("defaults", Tag::compound(
                    defaults.iter()
                        .map(|(k, v)| (k.as_str(), v.clone())))),
            ]))
            .map_err(|e| format!("bamboo registry: {e}"))?;
        let tags = BTreeMap::from([(
            "minecraft:beneath_bamboo_podzol_replaceable"
                .to_string(),
            PODZOL_REPLACEABLE.iter()
                .map(|n| format!("minecraft:{n}")).collect(),
        )]);
        // Integer-typed properties, classified exactly as
        // Horizon's `integer_properties` (and features.rs
        // `veg_integer_properties`): a property is integer
        // when every value it takes is a decimal integer.
        // This registry's bamboo `age`/`stage` (0..=1)
        // qualify; `leaves` does not. The set must not be
        // empty — the feature codec parses integer
        // properties as Java integers only for pairs in it.
        let integers = {
            let mut values = BTreeMap::<
                (String, String), bool>::new();
            for i in 0..registry.len() {
                let state = registry
                    .state(BlockStateId(i as u32)).unwrap();
                for (key, value) in &state.properties {
                    let integer = !value.is_empty()
                        && value.trim_start_matches('-')
                            .bytes()
                            .all(|b| b.is_ascii_digit());
                    *values.entry(
                        (state.name.clone(), key.clone()))
                        .or_insert(true) &= integer;
                }
            }
            values.into_iter()
                .filter_map(|(key, integer)| {
                    integer.then_some(key)
                })
                .collect()
        };
        let bindings = horizon_world::worldgen::block_feature::
            FeatureBlockBindings::with_tags(
                &registry, integers, &tags)
            .map_err(|e| format!("bamboo bindings: {e}"))?;
        let json = bamboo_probability_json(podzol_probability);
        let feature = BambooFeature::from_json(&json, &bindings)
            .map_err(|e| format!("bamboo decode: {e}"))?;
        cache.borrow_mut()
            .insert(podzol_probability.to_bits(), feature.clone());
        Ok(feature)
    })
}

#[cfg(all(test, feature = "g1-tests"))]
mod bamboo_state_id_edge_tests {
    use super::*;

    #[test]
    fn out_of_range_axes_clamp_without_alias_or_overflow() {
        // Valid corners/edges are unchanged.
        assert_eq!(bamboo_state_id(0, 0, 0), ID_BAMBOO_BASE);
        assert_eq!(bamboo_state_id(0, 1, 0), ID_BAMBOO_BASE + 2);
        assert_eq!(bamboo_state_id(1, 2, 1), ID_BAMBOO_BASE + 11);
        // Each axis saturates at its own max instead of
        // carrying into the next axis / out of range.
        // Exact offsets, not fn-vs-fn comparisons: the
        // relative form let a stage-weight-0 / age-
        // weight-7 mutant pass every pin above (stage
        // alone and age alone were never pinned).
        assert_eq!(bamboo_state_id(0, 0, 1),
                   ID_BAMBOO_BASE + 1);
        assert_eq!(bamboo_state_id(0, 0, 2),
                   ID_BAMBOO_BASE + 1);
        assert_ne!(bamboo_state_id(0, 0, 2),
                   bamboo_state_id(0, 1, 0));
        assert_eq!(bamboo_state_id(0, 2, 0),
                   ID_BAMBOO_BASE + 4);
        assert_eq!(bamboo_state_id(0, 3, 0),
                   ID_BAMBOO_BASE + 4);
        assert_ne!(bamboo_state_id(0, 3, 0),
                   bamboo_state_id(1, 0, 0));
        assert_eq!(bamboo_state_id(1, 0, 0),
                   ID_BAMBOO_BASE + 6);
        assert_eq!(bamboo_state_id(2, 0, 0),
                   ID_BAMBOO_BASE + 6);
        assert_eq!(
            bamboo_state_id(u32::MAX, usize::MAX, u32::MAX),
            ID_BAMBOO_BASE + 11);
    }
}

/// Caller-terrain adapter: reads Bedrock block names
/// (`None` = air; unknown names read as stone, a
/// conservative obstacle that is neither air, plantable,
/// nor podzol-replaceable), records Horizon's writes so
/// later reads in the same placement see them, and answers
/// Horizon's two placement queries — `block_survives`
/// (plantable-ground rule) and WorldSurface `height`
/// (caller's first-air y per column).
struct HorizonBambooWorld<'a> {
    block: &'a dyn Fn(i32, i32, i32) -> Option<&'static str>,
    surface_y: &'a dyn Fn(i32, i32) -> i32,
    writes: Vec<((i32, i32, i32), BlockStateId)>,
    overlay: HashMap<(i32, i32, i32), BlockStateId>,
}

impl HorizonBambooWorld<'_> {
    fn read_name(&self, x: i32, y: i32, z: i32) -> &'static str {
        if let Some(&id) = self.overlay.get(&(x, y, z)) {
            return state_name(id);
        }
        match (self.block)(x, y, z) {
            None => "air",
            Some(name) => {
                let short = name
                    .strip_prefix("minecraft:").unwrap_or(name);
                // Bedrock spelling of Java `rooted_dirt`
                // (registry rename pair): the production
                // reader answers overlay cells by their
                // Bedrock short name, and tree alter-ground
                // stamps `dirt_with_roots`, so without this
                // alias that soil read as stone — bamboo
                // could not survive on it and the podzol
                // disc could not replace it, though vanilla
                // rooted dirt is in both tags.
                match short {
                    "dirt_with_roots" => "rooted_dirt",
                    other => other,
                }
            }
        }
    }
    fn read_id(&self, x: i32, y: i32, z: i32) -> BlockStateId {
        if let Some(&id) = self.overlay.get(&(x, y, z)) {
            return id;
        }
        BlockStateId(name_id(self.read_name(x, y, z)))
    }
}

fn name_id(short: &str) -> u32 {
    match short {
        "air" => ID_AIR,
        "cave_air" => 1,
        "void_air" => 2,
        "bamboo" => bamboo_state_id(0, 0, 0),
        "bamboo_sapling" => ID_BAMBOO_SAPLING,
        other => SOILS.iter().position(|s| *s == other)
            .map(|i| 4 + i as u32)
            .unwrap_or(ID_STONE),
    }
}

fn state_name(id: BlockStateId) -> &'static str {
    match id.0 {
        ID_AIR => "air",
        1 => "cave_air",
        2 => "void_air",
        ID_BAMBOO_SAPLING => "bamboo_sapling",
        n if (ID_BAMBOO_BASE..ID_BAMBOO_BASE + 12)
            .contains(&n) => "bamboo",
        n if (4..ID_BAMBOO_SAPLING).contains(&n) => {
            SOILS[(n - 4) as usize]
        }
        _ => "stone",
    }
}

/// Ground bamboo can survive on: bamboo/sapling
/// self-stack plus the canonical `SOILS` set
/// (`#minecraft:bamboo_plantable_on` / Horizon's
/// `supports_bamboo`, pinned at `SOILS` — substrate
/// incl. `muddy_mangrove_roots`, #sand incl.
/// `suspicious_sand`, gravel incl.
/// `suspicious_gravel`; neither suspicious member is
/// special-cased here any more, and neither is
/// podzol-replaceable, so the disc still leaves both
/// unreplaced). Narrower than `features.rs` `survives`
/// (its `SOIL` also lists farmland/dirt_path, which are
/// not plantable-on). The production caller no longer
/// pre-gates attempts on a local soil list (the old
/// vegetation `soil_ok` arm is deleted), so this rule
/// is the survival gate Horizon actually consults.
///
/// `pub(crate)` so crate callers/integrators reuse this
/// single survival rule instead of duplicating the soil
/// list. `below` must be a bare short name. This owner
/// folds the sole Bedrock registry alias itself
/// (`dirt_with_roots` -> Java `rooted_dirt`, a `SOILS`
/// member), so callers must not pre-normalise it (the
/// `features.rs` wrapper's copy of that fold is the
/// integrator's to delete; until then it is a harmless
/// no-op: the folded name passes straight through). The
/// alias is not a `SOILS` member and mints no synthetic
/// id — the terrain reader still aliases it for
/// `name_id`/podzol replacement. No other spelling is
/// folded and no `minecraft:` prefix is stripped, so
/// prefixed, cased or near-miss names fail closed.
pub(crate) fn bamboo_survives_on(below: &str) -> bool {
    // Sole alias fold: Bedrock `dirt_with_roots` ->
    // canonical `SOILS[4]` (compile-pinned above as
    // `rooted_dirt`), so the fold target cannot drift
    // from the soil set it must land in.
    let below = match below {
        "dirt_with_roots" => SOILS[4],
        other => other,
    };
    matches!(below, "bamboo" | "bamboo_sapling")
        || SOILS.contains(&below)
}

impl horizon_world::worldgen::feature::FeatureWorld
    for HorizonBambooWorld<'_>
{
    type Error = std::convert::Infallible;
    fn block(
        &mut self,
        position: [i32; 3],
    ) -> Result<BlockStateId, Self::Error> {
        Ok(self.read_id(position[0], position[1], position[2]))
    }
    fn set_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
        _flags: i32,
    ) -> Result<bool, Self::Error> {
        let pos = (position[0], position[1], position[2]);
        self.overlay.insert(pos, state);
        self.writes.push((pos, state));
        Ok(true)
    }
}

/// Fixed non-soil ids (the three airs + stone) are
/// the synthetic registry's floor: if one shifted
/// into the soil block starting at 4, Horizon air
/// checks would miss cave/void air and bamboo could
/// survive on air/stone. Pin their name round-trip,
/// non-survival, unknown-id fail-closed stone, and
/// FeatureWorld overlay read-back verbatim.
#[cfg(all(test, feature = "g1-tests"))]
mod bamboo_name_registry_tests {
    use super::*;
    use horizon_world::worldgen::feature::FeatureWorld as _;

    #[test]
    fn fixed_non_soil_ids_round_trip_and_never_support() {
        // Exact literals, not ID_AIR/ID_STONE: pinning
        // against the same constants name_id/state_name
        // return would pass even if a fixed id drifted
        // into the soil block starting at 4.
        assert_eq!((ID_AIR, ID_STONE), (0, 3));
        for (name, id) in [("air", 0), ("cave_air", 1),
            ("void_air", 2), ("stone", 3)]
        {
            assert_eq!(name_id(name), id, "{name}");
            assert_eq!(state_name(BlockStateId(id)), name);
            assert!(!bamboo_survives_on(name), "{name}");
            assert!(!SOILS.contains(&name), "{name}");
        }
        assert_eq!(ID_BAMBOO_BASE, 20);
        for id in [32, u32::MAX] {
            assert_eq!(state_name(BlockStateId(id)), "stone");
            assert!(!bamboo_survives_on(
                state_name(BlockStateId(id))));
        }
        let block = |_x: i32, _y: i32, _z: i32| None;
        let surface_y = |_x: i32, _z: i32| 64;
        let mut world = HorizonBambooWorld {
            block: &block, surface_y: &surface_y,
            writes: Vec::new(), overlay: HashMap::new(),
        };
        for (i, id) in [0, 1, 2, 3]
            .iter().enumerate()
        {
            let pos = [i as i32, 64, 0];
            assert_eq!(world.set_block(
                pos, BlockStateId(*id), 0), Ok(true));
            assert_eq!(world.block(pos),
                       Ok(BlockStateId(*id)), "id {id}");
        }
    }

    #[test]
    fn every_soil_caller_spellings_convert_and_support() {
        // Soil pin through the caller reader, not just
        // the bare-name rule: production terrain spells
        // ground bare or singly `minecraft:`-prefixed,
        // and only `read_name` stripping + the
        // `dirt_with_roots` alias turn that spelling
        // into the synthetic soil id Horizon reads for
        // podzol replacement and `block_survives`.
        // The sapling spellings are pinned separately;
        // every one of the 15 soils must convert the
        // same way, in both read paths, or that soil
        // silently reads as stone (neither plantable
        // nor replaceable) in generation.
        use horizon_world::worldgen::placement::
            PlacementContext as _;
        let soils: [(&str, &str); 15] = [
            ("grass_block", "minecraft:grass_block"),
            ("dirt", "minecraft:dirt"),
            ("podzol", "minecraft:podzol"),
            ("coarse_dirt", "minecraft:coarse_dirt"),
            ("rooted_dirt", "minecraft:rooted_dirt"),
            ("moss_block", "minecraft:moss_block"),
            ("mycelium", "minecraft:mycelium"),
            ("mud", "minecraft:mud"),
            ("pale_moss_block",
             "minecraft:pale_moss_block"),
            ("muddy_mangrove_roots",
             "minecraft:muddy_mangrove_roots"),
            ("sand", "minecraft:sand"),
            ("red_sand", "minecraft:red_sand"),
            ("suspicious_sand",
             "minecraft:suspicious_sand"),
            ("gravel", "minecraft:gravel"),
            ("suspicious_gravel",
             "minecraft:suspicious_gravel"),
        ];
        assert_eq!(soils.len(), SOILS.len());
        for (i, (bare, prefixed)) in
            soils.iter().enumerate()
        {
            assert_eq!(*bare, SOILS[i]);
            assert_eq!(
                prefixed.strip_prefix("minecraft:"),
                Some(*bare), "{prefixed}");
        }
        // x selects the soil (15 = Bedrock alias);
        // bare ground at y=63, prefixed at y=65, both
        // at z=0. At z=1 the caller reports stone, so
        // the overlay write below must win over caller
        // stone, not merely agree with caller soil.
        let block = |x: i32, y: i32, z: i32| {
            if z == 1 {
                if y == 63 {
                    Some("stone")
                } else {
                    None
                }
            } else if x == 15 {
                match y {
                    63 => Some("dirt_with_roots"),
                    65 => Some(
                        "minecraft:dirt_with_roots"),
                    _ => None,
                }
            } else if (0..15).contains(&x) {
                let (bare, prefixed) =
                    soils[x as usize];
                match y {
                    63 => Some(bare),
                    65 => Some(prefixed),
                    _ => None,
                }
            } else {
                None
            }
        };
        let surface_y = |_x: i32, _z: i32| 64;
        let mut world = HorizonBambooWorld {
            block: &block,
            surface_y: &surface_y,
            writes: Vec::new(),
            overlay: HashMap::new(),
        };
        let stalk = BlockStateId(ID_BAMBOO_BASE);
        for i in 0..15 {
            let x = i as i32;
            let id = BlockStateId(4 + i as u32);
            assert_eq!(id.0, name_id(SOILS[i]));
            for (ground_y, above_y) in
                [(63, 64), (65, 66)]
            {
                assert_eq!(
                    world.read_name(x, ground_y, 0),
                    SOILS[i],
                    "soil {} y={ground_y}", SOILS[i]);
                assert_eq!(
                    world.block([x, ground_y, 0]),
                    Ok(id), "soil {}", SOILS[i]);
                assert_eq!(
                    world.block_state([x, ground_y, 0]),
                    Ok(id), "soil {}", SOILS[i]);
                assert_eq!(
                    world.block_survives(
                        stalk, [x, above_y, 0]),
                    Ok(true), "soil {}", SOILS[i]);
            }
            // Overlay precedence over caller stone, for
            // every soil: before the write the z=1 cell
            // is caller stone in both read paths and
            // admits no survival; the overlay soil
            // (earlier decoration write) then reads back
            // as itself and admits survival above it.
            // Caller terrain winning over the overlay
            // would resurrect stone under all 15 soils.
            assert_eq!(world.read_name(x, 63, 1),
                       "stone", "soil {}", SOILS[i]);
            assert_eq!(world.block([x, 63, 1]),
                       Ok(BlockStateId(ID_STONE)),
                       "soil {}", SOILS[i]);
            assert_eq!(world.block_state([x, 63, 1]),
                       Ok(BlockStateId(ID_STONE)),
                       "soil {}", SOILS[i]);
            assert_eq!(
                world.block_survives(stalk, [x, 64, 1]),
                Ok(false), "soil {}", SOILS[i]);
            assert_eq!(
                world.set_block([x, 63, 1], id, 0),
                Ok(true), "soil {}", SOILS[i]);
            assert_eq!(world.read_name(x, 63, 1),
                       SOILS[i]);
            assert_eq!(world.block([x, 63, 1]),
                       Ok(id), "soil {}", SOILS[i]);
            assert_eq!(world.block_state([x, 63, 1]),
                       Ok(id), "soil {}", SOILS[i]);
            assert_eq!(
                world.block_survives(stalk, [x, 64, 1]),
                Ok(true), "soil {}", SOILS[i]);
        }
        // Bedrock alias converts through the reader
        // only: bare `name_id` still fails closed, so
        // no synthetic id is minted for the alias.
        assert_eq!(name_id("dirt_with_roots"), ID_STONE);
        let rooted = BlockStateId(name_id("rooted_dirt"));
        assert_eq!(rooted, BlockStateId(8));
        for (ground_y, above_y) in [(63, 64), (65, 66)]
        {
            assert_eq!(world.read_name(15, ground_y, 0),
                       "rooted_dirt", "y={ground_y}");
            assert_eq!(world.block([15, ground_y, 0]),
                       Ok(rooted), "y={ground_y}");
            assert_eq!(
                world.block_state([15, ground_y, 0]),
                Ok(rooted), "y={ground_y}");
            assert_eq!(
                world.block_survives(
                    stalk, [15, above_y, 0]),
                Ok(true), "y={ground_y}");
        }
        // Fail-closed caller spellings: non-plantable
        // grounds (bare or prefixed), double prefix,
        // cased prefix/name, padding and near-miss
        // soil names read back unconverted, convert
        // to stone in both read paths, and admit no
        // survival -- the reader strips exactly one
        // lowercase `minecraft:` and folds nothing
        // but the rooted-dirt alias.
        let rejected: [(&str, &str); 11] = [
            ("farmland", "farmland"),
            ("minecraft:farmland", "farmland"),
            ("minecraft:dirt_path", "dirt_path"),
            ("grass_path", "grass_path"),
            ("soul_soil", "soul_soil"),
            ("minecraft:clay", "clay"),
            ("minecraft:minecraft:dirt",
             "minecraft:dirt"),
            ("Minecraft:dirt", "Minecraft:dirt"),
            ("minecraft:Dirt", "Dirt"),
            ("dirt ", "dirt "),
            ("minecraft:suspicious_sands",
             "suspicious_sands"),
        ];
        let block = |x: i32, y: i32, _z: i32| {
            if y == 63
                && (0..rejected.len() as i32).contains(&x)
            {
                Some(rejected[x as usize].0)
            } else {
                None
            }
        };
        let mut world = HorizonBambooWorld {
            block: &block,
            surface_y: &surface_y,
            writes: Vec::new(),
            overlay: HashMap::new(),
        };
        for (i, (spelling, read_back)) in
            rejected.iter().enumerate()
        {
            let x = i as i32;
            assert_eq!(world.read_name(x, 63, 0),
                       *read_back, "{spelling:?}");
            assert_eq!(world.block([x, 63, 0]),
                       Ok(BlockStateId(ID_STONE)),
                       "{spelling:?}");
            assert_eq!(world.block_state([x, 63, 0]),
                       Ok(BlockStateId(ID_STONE)),
                       "{spelling:?}");
            assert_eq!(
                world.block_survives(stalk, [x, 64, 0]),
                Ok(false), "{spelling:?}");
        }
    }
}

impl horizon_world::worldgen::placement::PlacementContext
    for HorizonBambooWorld<'_>
{
    fn generation(
        &self,
    ) -> horizon_world::worldgen::anchor::WorldGenerationContext
    {
        crate::features::bedrock_carver_context()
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
        kind: horizon_world::heightmap::HeightmapType,
        x: i32,
        z: i32,
    ) -> Result<i32,
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        // Horizon asks WorldSurface only, and the
        // caller's `surface_y` models exactly that
        // (first-air y). Answering any other kind
        // (OceanFloor, MotionBlocking, the WG
        // variants) with the WorldSurface value would
        // silently hand the podzol disc a wrong
        // column top; say unavailable instead, like
        // the other live48 adapters do for heightmaps
        // they do not model.
        if kind
            != horizon_world::heightmap::HeightmapType::
                WorldSurface
        {
            return Err(horizon_world::worldgen::
                placement::PlacementQueryError::Unavailable);
        }
        Ok((self.surface_y)(x, z))
    }
    fn block_state(
        &mut self,
        position: [i32; 3],
    ) -> Result<BlockStateId,
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        Ok(self.read_id(position[0], position[1], position[2]))
    }
    fn block_survives(
        &mut self,
        _state: BlockStateId,
        position: [i32; 3],
    ) -> Result<bool,
        horizon_world::worldgen::placement::PlacementQueryError>
    {
        // wrapping: an origin at i32::MIN must not panic
        // in debug builds; the wrapped cell reads as
        // whatever the caller reports there.
        let below = self.read_name(
            position[0], position[1].wrapping_sub(1),
            position[2]);
        Ok(bamboo_survives_on(below))
    }
}

/// Derived `PlacementContext` contracts Horizon reaches
/// through this adapter's `min_y`/`max_y`/`block_state`:
/// build-height membership and section reads must stop
/// exactly at the bounds even when caller terrain (or an
/// overlay write) exists beyond them, predicate
/// generation must be the same context, and the bulk
/// height probe must decline (`Ok(None)`) so callers fall
/// back to per-column `height` — which is where the
/// non-WorldSurface refusal lives.
#[cfg(all(test, feature = "g1-tests"))]
mod placement_context_derived_tests {
    use super::*;
    use horizon_world::heightmap::HeightmapType;
    use horizon_world::worldgen::feature::FeatureWorld as _;
    use horizon_world::worldgen::placement::PlacementContext as _;

    #[test]
    fn derived_queries_stop_at_build_bounds() {
        let (min, max) =
            (crate::worldgen::MIN_Y, crate::worldgen::MAX_Y);
        // Caller reports dirt at and beyond both bounds,
        // so only the adapter's bounds can gate reads.
        let block = |_x: i32, y: i32, _z: i32| {
            if [min - 1, min, max, max + 1].contains(&y) {
                Some("dirt")
            } else {
                None
            }
        };
        let surface_y = |_x: i32, _z: i32| 64;
        let mut world = HorizonBambooWorld {
            block: &block,
            surface_y: &surface_y,
            writes: Vec::new(),
            overlay: HashMap::new(),
        };
        for (y, inside) in
            [(min - 1, false), (min, true),
             (max, true), (max + 1, false)]
        {
            assert_eq!(world.inside_build_height([0, y, 0]),
                       Ok(inside), "y={y}");
            assert_eq!(world.outside_build_height(y),
                       Ok(!inside), "y={y}");
            let dirt = BlockStateId(name_id("dirt"));
            assert_eq!(world.section_block([0, y, 0]),
                       Ok(inside.then_some(dirt)), "y={y}");
        }
        // An overlay write is section-visible inside the
        // bounds and still gated outside them.
        let podzol = BlockStateId(name_id("podzol"));
        assert_eq!(world.set_block([0, 64, 0], podzol, 0),
                   Ok(true));
        assert_eq!(world.section_block([0, 64, 0]),
                   Ok(Some(podzol)));
        assert_eq!(
            world.set_block([0, max + 1, 0], podzol, 0),
            Ok(true));
        assert_eq!(world.section_block([0, max + 1, 0]),
                   Ok(None));
        assert_eq!(world.predicate_generation(),
                   Ok(world.generation()));
        for kind in [HeightmapType::WorldSurface,
                     HeightmapType::OceanFloor]
        {
            assert_eq!(
                world.any_height_at_least(kind, [0, 0], 16, 64),
                Ok(None), "{kind:?}");
        }
    }
}

/// Translate one Horizon write to Bedrock name/states.
fn bedrock_cell(
    pos: (i32, i32, i32),
    state: BlockStateId,
) -> Option<BambooCell> {
    if (ID_BAMBOO_BASE..ID_BAMBOO_BASE + 12)
        .contains(&state.0)
    {
        let n = state.0 - ID_BAMBOO_BASE;
        let (age, leaves, stage) =
            (n / 6, LEAVES[(n % 6 / 2) as usize], n % 2);
        let leaf_size = match leaves {
            "small" => "small_leaves",
            "large" => "large_leaves",
            _ => "no_leaves",
        };
        Some(BambooCell {
            pos,
            name: "minecraft:bamboo",
            bedrock_states: vec![
                ("age_bit".into(),
                 StateValue::Int(stage as i64)),
                ("bamboo_leaf_size".into(),
                 StateValue::Str(leaf_size.into())),
                ("bamboo_stalk_thickness".into(),
                 StateValue::Str(
                     if age == 1 { "thick" } else { "thin" }
                         .into())),
            ],
        })
    } else if state_name(state) == "podzol" {
        Some(BambooCell {
            pos,
            name: "minecraft:podzol",
            bedrock_states: Vec::new(),
        })
    } else {
        // Horizon bamboo writes nothing else; drop rather
        // than invent a Bedrock name for it.
        None
    }
}

/// Sapling conversion boundary: `bamboo_sapling` is a
/// synthetic-registry citizen (so Horizon reads it as
/// self-stack ground and a non-air obstacle) but never
/// a Horizon write, so every conversion involving it —
/// caller name -> synthetic id, id -> name, overlay
/// read-back, Bedrock stamp translation — is pinned
/// here. A regression that folded the sapling into the
/// stalk states, the soils, or the stamp output would
/// silently convert existing saplings into bamboo (or
/// drop their survival admission) during generation.
#[cfg(all(test, feature = "g1-tests"))]
mod sapling_conversion_tests {
    use super::*;
    use crate::features::LegacyRandom;
    use horizon_world::worldgen::feature::
        FeatureWorld as _;
    use horizon_world::worldgen::placement::
        PlacementContext as _;

    #[test]
    fn sapling_name_id_round_trip_exact_and_distinct() {
        // Literal layout: 4 fixed ids + 15 soils put the
        // sapling at 19, immediately before the 12 stalk
        // states at 20..32. The soil pin derives these
        // from SOILS.len(); the literals catch a soil
        // added/dropped without the registry, defaults
        // and reader conversions moving together.
        assert_eq!(ID_BAMBOO_SAPLING, 19);
        assert_eq!(ID_BAMBOO_BASE, 20);
        assert_eq!(name_id("bamboo_sapling"),
                   ID_BAMBOO_SAPLING);
        assert_eq!(
            state_name(BlockStateId(ID_BAMBOO_SAPLING)),
            "bamboo_sapling");
        // Neighbours convert to themselves, never to
        // the sapling: last soil below, first stalk
        // state (the bamboo default) above.
        assert_eq!(state_name(BlockStateId(
            ID_BAMBOO_SAPLING - 1)), "suspicious_gravel");
        assert_eq!(name_id("suspicious_gravel"),
                   ID_BAMBOO_SAPLING - 1);
        assert_eq!(state_name(BlockStateId(
            ID_BAMBOO_BASE)), "bamboo");
        assert_eq!(name_id("bamboo"),
                   bamboo_state_id(0, 0, 0));
        assert_ne!(name_id("bamboo"), ID_BAMBOO_SAPLING);
        assert_ne!(ID_BAMBOO_SAPLING, ID_AIR);
        assert_ne!(ID_BAMBOO_SAPLING, ID_STONE);
        // No soil and no stalk state aliases the
        // sapling id, and the sapling is self-stack
        // ground, not a soil or podzol-replaceable.
        for soil in SOILS {
            assert_ne!(name_id(soil), ID_BAMBOO_SAPLING,
                       "{soil}");
        }
        for id in ID_BAMBOO_BASE..ID_BAMBOO_BASE + 12 {
            assert_eq!(state_name(BlockStateId(id)),
                       "bamboo", "id {id}");
        }
        assert!(!SOILS.contains(&"bamboo_sapling"));
        assert!(!PODZOL_REPLACEABLE
            .contains(&"bamboo_sapling"));
        assert!(bamboo_survives_on("bamboo_sapling"));
        // `name_id` takes bare short names only (prefix
        // stripping is `read_name`'s job, pinned next):
        // every near-miss spelling is the stone
        // obstacle, never a sapling conversion.
        for near_miss in ["bamboo_saplings", "sapling",
            "Bamboo_sapling", "minecraft:bamboo_sapling",
            "bamboo_sapling ", " bamboo_sapling", ""]
        {
            assert_eq!(name_id(near_miss), ID_STONE,
                       "{near_miss:?}");
        }
    }

    #[test]
    fn sapling_caller_spellings_convert_or_fail_closed() {
        // Caller terrain may spell the sapling bare or
        // singly prefixed (production overlay readers
        // answer both); both must convert to the one
        // sapling id and admit survival above it. Every
        // other spelling fails closed as stone — a
        // reader that stripped prefixes repeatedly or
        // folded case would invent saplings no caller
        // reported.
        // y selects the spelling under test.
        let block = |_x: i32, y: i32, _z: i32| match y {
            59 => Some("dirt"),
            60 => Some("bamboo_sapling"),
            61 => Some("minecraft:bamboo_sapling"),
            62 => Some("minecraft:minecraft:\
                        bamboo_sapling"),
            63 => Some("Minecraft:bamboo_sapling"),
            64 => Some("minecraft:Bamboo_sapling"),
            65 => Some("bamboo_saplings"),
            66 => Some("minecraft:bamboo"),
            67 => Some("bamboo"),
            _ => None,
        };
        let surface_y = |_x: i32, _z: i32| 64;
        let mut world = HorizonBambooWorld {
            block: &block,
            surface_y: &surface_y,
            writes: Vec::new(),
            overlay: HashMap::new(),
        };
        let sapling = BlockStateId(ID_BAMBOO_SAPLING);
        let stalk = BlockStateId(ID_BAMBOO_BASE);
        for y in [60, 61] {
            assert_eq!(world.read_name(0, y, 0),
                       "bamboo_sapling", "y={y}");
            assert_eq!(world.block([0, y, 0]),
                       Ok(sapling), "y={y}");
            assert_eq!(world.block_state([0, y, 0]),
                       Ok(sapling), "y={y}");
            // Self-stack: stalk and sapling alike
            // survive on the sapling below (the adapter
            // answers from the below cell only).
            assert_eq!(world.block_survives(
                stalk, [0, y + 1, 0]), Ok(true), "y={y}");
            assert_eq!(world.block_survives(
                sapling, [0, y + 1, 0]), Ok(true), "y={y}");
        }
        // The sapling also survives on plain soil.
        assert_eq!(world.block_survives(
            sapling, [0, 60, 0]), Ok(true));
        // Fail-closed spellings read back unconverted
        // and convert to stone in both read paths.
        for (y, read_back) in [
            (62, "minecraft:bamboo_sapling"),
            (63, "Minecraft:bamboo_sapling"),
            (64, "Bamboo_sapling"),
            (65, "bamboo_saplings"),
        ] {
            assert_eq!(world.read_name(0, y, 0), read_back,
                       "y={y}");
            assert_eq!(world.block([0, y, 0]),
                       Ok(BlockStateId(ID_STONE)), "y={y}");
            assert_eq!(world.block_state([0, y, 0]),
                       Ok(BlockStateId(ID_STONE)), "y={y}");
            assert_eq!(world.block_survives(
                stalk, [0, y + 1, 0]), Ok(false), "y={y}");
        }
        // Contrast: the stalk spellings convert to the
        // bamboo default id, never to the sapling.
        for y in [66, 67] {
            assert_eq!(world.block([0, y, 0]), Ok(stalk),
                       "y={y}");
            assert_eq!(world.block_survives(
                stalk, [0, y + 1, 0]), Ok(true), "y={y}");
        }
    }

    #[test]
    fn sapling_overlay_reads_back_but_never_stamps() {
        // A sapling in the overlay (written by an
        // earlier decoration pass, never by Horizon's
        // bamboo body) must read back as the sapling
        // and admit survival above it, yet the Bedrock
        // stamp translation must drop it: converting
        // it to a stalk cell would rewrite a sapling
        // the feature never touched, and inventing a
        // Bedrock sapling cell would stamp a block
        // generation does not own.
        let block = |_x: i32, y: i32, _z: i32| {
            if y == 63 { Some("dirt") } else { None }
        };
        let surface_y = |_x: i32, _z: i32| 64;
        let mut world = HorizonBambooWorld {
            block: &block,
            surface_y: &surface_y,
            writes: Vec::new(),
            overlay: HashMap::new(),
        };
        let sapling = BlockStateId(ID_BAMBOO_SAPLING);
        let stalk = BlockStateId(ID_BAMBOO_BASE);
        assert_eq!(world.set_block([0, 64, 0], sapling, 0),
                   Ok(true));
        assert_eq!(world.read_name(0, 64, 0),
                   "bamboo_sapling");
        assert_eq!(world.block([0, 64, 0]), Ok(sapling));
        assert_eq!(world.block_state([0, 64, 0]),
                   Ok(sapling));
        assert_eq!(world.block_survives(
            stalk, [0, 65, 0]), Ok(true));
        // Stamp translation drops the sapling at any
        // position, while the two real Horizon writes
        // still convert.
        assert!(bedrock_cell((0, 64, 0), sapling).is_none());
        assert!(bedrock_cell((-8, i32::MIN, 8), sapling)
            .is_none());
        assert_eq!(bedrock_cell((0, 64, 0), stalk)
            .map(|c| c.name), Some("minecraft:bamboo"));
        let podzol = bedrock_cell(
            (0, 63, 0), BlockStateId(name_id("podzol")))
            .expect("podzol converts");
        assert_eq!(podzol.name, "minecraft:podzol");
        assert!(podzol.bedrock_states.is_empty());
        // Overlay conversion both ways stays exact:
        // sapling overwritten by stalk reads as bamboo
        // (still self-stack), overwritten by air reads
        // as air and no longer admits survival.
        assert_eq!(world.set_block([0, 64, 0], stalk, 0),
                   Ok(true));
        assert_eq!(world.read_name(0, 64, 0), "bamboo");
        assert_eq!(world.block([0, 64, 0]), Ok(stalk));
        assert_eq!(world.block_survives(
            stalk, [0, 65, 0]), Ok(true));
        assert_eq!(world.set_block(
            [0, 64, 0], BlockStateId(ID_AIR), 0), Ok(true));
        assert_eq!(world.read_name(0, 64, 0), "air");
        assert_eq!(world.block_survives(
            stalk, [0, 65, 0]), Ok(false));
        assert_eq!(world.writes, vec![
            ((0, 64, 0), sapling),
            ((0, 64, 0), stalk),
            ((0, 64, 0), BlockStateId(ID_AIR)),
        ]);
    }

    #[test]
    fn sapling_placement_never_converts_the_sapling() {
        // Placement integration: a sapling below the
        // origin is ground the stalk grows from — bare
        // and prefixed spellings place identically and
        // no write touches or converts the sapling
        // cell — while a sapling at the origin or in
        // the trunk path is a non-air obstacle the
        // feature neither grows through nor converts
        // in place.
        let place_on = |below: &'static str| {
            let terrain = |_x: i32, y: i32, _z: i32| {
                if y == 63 {
                    Some(below)
                } else if y < 63 {
                    Some("dirt")
                } else {
                    None
                }
            };
            let mut rng = LegacyRandom::new(5);
            let out = horizon_bamboo_place(
                0.0, (8, 64, 8), &mut rng, terrain,
                |_, _| 64)
                .expect("bamboo places on sapling ground");
            (out, rng.next_long())
        };
        let (bare, bare_next) = place_on("bamboo_sapling");
        let (prefixed, prefixed_next) =
            place_on("minecraft:bamboo_sapling");
        assert!(bare.placed);
        assert_eq!(bare, prefixed);
        assert_eq!(bare_next, prefixed_next);
        assert!(!bare.cells.is_empty());
        assert!(bare.cells.iter().all(|c| {
            c.name == "minecraft:bamboo" && c.pos.1 > 63
        }), "{bare:?}");
        assert!(bare.cells.iter()
            .any(|c| c.pos == (8, 64, 8)), "{bare:?}");
        // Sapling at the origin: air gate fails before
        // any draw, nothing is written or converted.
        let at_origin = |_x: i32, y: i32, _z: i32| {
            if y == 64 {
                Some("minecraft:bamboo_sapling")
            } else if y <= 63 {
                Some("dirt")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            1.0, (8, 64, 8), &mut rng, at_origin,
            |_, _| 64)
            .expect("gate failure is not an error");
        assert!(!out.placed);
        assert!(out.cells.is_empty());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
        // Sapling ceiling in the trunk path: the walk
        // stops below it (two trunk cells, no caps to
        // overwrite it), exactly as at stone.
        let ceiling = |_x: i32, y: i32, _z: i32| {
            if y == 63 {
                Some("grass_block")
            } else if y < 63 {
                Some("dirt")
            } else if y == 66 {
                Some("bamboo_sapling")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            0.0, (8, 64, 8), &mut rng, ceiling, |_, _| 64)
            .expect("truncated stalk places");
        assert!(out.placed);
        let ys: Vec<i32> = out.cells.iter()
            .map(|c| c.pos.1).collect();
        assert_eq!(ys, vec![64, 65]);
        assert!(out.cells.iter()
            .all(|c| c.name == "minecraft:bamboo"));
    }

    #[test]
    fn sapling_neighbor_update_survival_first_over_conversion() {
        // Bridge pin: the survival verdict the caller
        // feeds the neighbour update is this module's
        // own `bamboo_survives_on` (bare short name
        // below), and survival is judged FIRST -- a
        // supported sapling with bamboo above converts
        // to the default stalk, a supported sapling
        // without stays unchanged, and an unsupported
        // sapling pops to air even with bamboo above
        // (conversion never rescues it). The random-
        // tick module pins the bare 2x2 truth table at
        // one position; this pins it across every
        // ground/spelling the conversion boundary
        // admits or fails closed on.
        let pos = (8, 64, -8);
        let default_cell = BambooCell {
            pos,
            name: "minecraft:bamboo",
            bedrock_states: vec![
                ("age_bit".to_string(),
                 StateValue::Int(0)),
                ("bamboo_leaf_size".to_string(),
                 StateValue::Str("no_leaves".into())),
                ("bamboo_stalk_thickness".to_string(),
                 StateValue::Str("thin".into())),
            ],
        };
        // Every soil, both self-stack grounds and the
        // rooted-dirt alias support the sapling.
        for below in SOILS.iter().copied().chain(
            ["bamboo", "bamboo_sapling",
             "dirt_with_roots"])
        {
            assert!(bamboo_survives_on(below),
                    "below={below}");
            assert_eq!(
                bamboo_sapling_neighbor_update(
                    pos, bamboo_survives_on(below), true),
                BambooSaplingNeighborUpdate::Convert(
                    default_cell.clone()),
                "below={below}");
            assert_eq!(
                bamboo_sapling_neighbor_update(
                    pos, bamboo_survives_on(below), false),
                BambooSaplingNeighborUpdate::Unchanged,
                "below={below}");
        }
        // Unsupported below: airs, stone/unknown,
        // non-plantable soils and every non-bare or
        // near-miss spelling fail closed, and the
        // pop wins over conversion either way.
        for below in ["air", "cave_air", "void_air",
            "stone", "obsidian", "farmland",
            "dirt_path", "minecraft:dirt",
            "minecraft:bamboo_sapling",
            "Bamboo_sapling", "bamboo_saplings",
            "dirt ", ""]
        {
            assert!(!bamboo_survives_on(below),
                    "below={below:?}");
            for above in [true, false] {
                assert_eq!(
                    bamboo_sapling_neighbor_update(
                        pos, bamboo_survives_on(below),
                        above),
                    BambooSaplingNeighborUpdate::PopToAir,
                    "below={below:?} above={above}");
            }
        }
        // The converted cell is position-verbatim at
        // extremes, parses back as exactly the
        // default segment, and is the same cell the
        // synthetic default stalk id stamps -- the
        // sapling converts to that stalk, never to a
        // sapling cell or an inherited-state segment.
        for pos in [(i32::MIN, -64, i32::MAX),
                    (-17, 64, 16), (15, 319, -16),
                    (i32::MAX, i32::MAX, i32::MIN)]
        {
            let BambooSaplingNeighborUpdate::Convert(
                cell) = bamboo_sapling_neighbor_update(
                    pos, true, true)
            else {
                panic!("supported sapling must convert");
            };
            assert_eq!(cell.pos, pos);
            assert_eq!(cell.name, "minecraft:bamboo");
            assert_eq!(
                BambooStalkSegment::from_bedrock_states(
                    &cell.bedrock_states),
                Some(BambooStalkSegment {
                    leaf_size: BambooLeafSize::NoLeaves,
                    thick: false,
                    stage: 0,
                }), "pos={pos:?}");
            assert_eq!(
                bedrock_cell(
                    pos, BlockStateId(ID_BAMBOO_BASE)),
                Some(cell), "pos={pos:?}");
        }
    }

    #[test]
    fn sapling_survival_first_via_adapter_verdict() {
        // Survival-first through the production
        // adapter, not the bare string rule: caller
        // terrain spells ground prefixed or
        // Bedrock-aliased, and only `block_survives`
        // (read_name normalisation) admits it --
        // feeding the raw spelling to
        // `bamboo_survives_on` would pop a sapling
        // that must convert. Unsupported ground
        // still pops first even with bamboo above,
        // and fail-closed spellings stay unsupported
        // through the adapter. x selects the ground
        // at y=63; sapling at y=64, bamboo at y=65.
        let block = |x: i32, y: i32, _z: i32| match y {
            63 => match x {
                0 => Some("minecraft:dirt"),
                1 => Some("dirt_with_roots"),
                2 => Some("minecraft:dirt_with_roots"),
                3 => Some("minecraft:bamboo_sapling"),
                4 => Some("minecraft:bamboo"),
                5 => Some("stone"),
                6 => None,
                7 => Some("minecraft:farmland"),
                8 => Some("Minecraft:dirt"),
                _ => Some("minecraft:minecraft:dirt"),
            },
            65 => Some("minecraft:bamboo"),
            _ => None,
        };
        let surface_y = |_x: i32, _z: i32| 64;
        let mut world = HorizonBambooWorld {
            block: &block,
            surface_y: &surface_y,
            writes: Vec::new(),
            overlay: HashMap::new(),
        };
        let sapling = BlockStateId(ID_BAMBOO_SAPLING);
        for x in 0..=9 {
            let pos = (x, 64, 0);
            let can_survive = world
                .block_survives(sapling, [x, 64, 0])
                .expect("adapter verdict");
            let above_is_bamboo =
                world.read_name(x, 65, 0) == "bamboo";
            assert!(above_is_bamboo, "x={x}");
            let update = bamboo_sapling_neighbor_update(
                pos, can_survive, above_is_bamboo);
            if x <= 4 {
                assert!(can_survive, "x={x}");
                assert_eq!(update,
                    BambooSaplingNeighborUpdate::Convert(
                        bedrock_cell(pos,
                            BlockStateId(ID_BAMBOO_BASE))
                            .expect("default stalk stamps")),
                    "x={x}");
            } else {
                assert!(!can_survive, "x={x}");
                assert_eq!(update,
                    BambooSaplingNeighborUpdate::PopToAir,
                    "x={x}");
            }
        }
        // The raw-spelling trap this pins against:
        // prefixed ground is not bare-rule survival.
        assert!(!bamboo_survives_on("minecraft:dirt"));
        assert!(!bamboo_survives_on(
            "minecraft:bamboo_sapling"));
        // Prefixed-ground census through the adapter
        // verdict into the conversion: the rows above
        // sample one prefixed soil (dirt) with bamboo
        // above only, so a reader that stripped the
        // prefix for dirt alone, or a caller that
        // converted on survival regardless of what is
        // above, would pass. Every prefixed soil, both
        // prefixed self-stack grounds and the prefixed
        // Bedrock alias must survive via the adapter
        // (never via the raw bare rule), convert only
        // with a stalk above, and stay unchanged with
        // air or a (prefixed) sapling above; every
        // prefixed unsupported / fail-closed ground
        // pops first in all three above states.
        // (spelling, read-back, survives); x selects
        // the ground at y=63, sapling at y=64, and z
        // selects above at y=65: 0 stalk, 1 air,
        // 2 sapling.
        let grounds: [(&str, &str, bool); 27] = [
            ("minecraft:grass_block", "grass_block", true),
            ("minecraft:dirt", "dirt", true),
            ("minecraft:podzol", "podzol", true),
            ("minecraft:coarse_dirt", "coarse_dirt", true),
            ("minecraft:rooted_dirt", "rooted_dirt", true),
            ("minecraft:moss_block", "moss_block", true),
            ("minecraft:mycelium", "mycelium", true),
            ("minecraft:mud", "mud", true),
            ("minecraft:pale_moss_block",
             "pale_moss_block", true),
            ("minecraft:muddy_mangrove_roots",
             "muddy_mangrove_roots", true),
            ("minecraft:sand", "sand", true),
            ("minecraft:red_sand", "red_sand", true),
            ("minecraft:suspicious_sand",
             "suspicious_sand", true),
            ("minecraft:gravel", "gravel", true),
            ("minecraft:suspicious_gravel",
             "suspicious_gravel", true),
            ("minecraft:bamboo", "bamboo", true),
            ("minecraft:bamboo_sapling",
             "bamboo_sapling", true),
            ("minecraft:dirt_with_roots",
             "rooted_dirt", true),
            ("minecraft:farmland", "farmland", false),
            ("minecraft:dirt_path", "dirt_path", false),
            ("minecraft:stone", "stone", false),
            ("minecraft:air", "air", false),
            ("minecraft:clay", "clay", false),
            ("minecraft:suspicious_sands",
             "suspicious_sands", false),
            ("minecraft:minecraft:dirt",
             "minecraft:dirt", false),
            ("Minecraft:dirt", "Minecraft:dirt", false),
            ("minecraft:Dirt", "Dirt", false),
        ];
        // First 15 rows are exactly SOILS, prefixed:
        // no soil can drop out of the census silently.
        assert_eq!(SOILS.len(), 15);
        for (i, soil) in SOILS.iter().enumerate() {
            assert_eq!(grounds[i].1, *soil, "soil {i}");
            assert_eq!(
                grounds[i].0.strip_prefix("minecraft:"),
                Some(*soil), "soil {i}");
        }
        let block = |x: i32, y: i32, z: i32| match y {
            63 => grounds.get(x as usize)
                .map(|ground| ground.0),
            65 => match z {
                0 => Some("minecraft:bamboo"),
                2 => Some("minecraft:bamboo_sapling"),
                _ => None,
            },
            _ => None,
        };
        let mut world = HorizonBambooWorld {
            block: &block,
            surface_y: &surface_y,
            writes: Vec::new(),
            overlay: HashMap::new(),
        };
        for (i, (spelling, read_back, survives)) in
            grounds.iter().enumerate()
        {
            let x = i as i32;
            // Raw prefixed spelling never survives on
            // the bare rule: admission, when it comes,
            // is the adapter's normalisation alone.
            assert!(!bamboo_survives_on(spelling),
                    "{spelling:?} raw");
            assert_eq!(world.read_name(x, 63, 0),
                       *read_back, "{spelling:?}");
            for z in 0..=2 {
                let pos = (x, 64, z);
                let can_survive = world
                    .block_survives(sapling, [x, 64, z])
                    .expect("adapter verdict");
                assert_eq!(can_survive, *survives,
                           "{spelling:?} z={z}");
                let above_is_bamboo =
                    world.read_name(x, 65, z) == "bamboo";
                assert_eq!(above_is_bamboo, z == 0,
                           "{spelling:?} z={z}");
                let update =
                    bamboo_sapling_neighbor_update(
                        pos, can_survive, above_is_bamboo);
                let expected = if !survives {
                    BambooSaplingNeighborUpdate::PopToAir
                } else if z == 0 {
                    BambooSaplingNeighborUpdate::Convert(
                        bedrock_cell(pos, BlockStateId(
                            ID_BAMBOO_BASE))
                            .expect("default stalk stamps"))
                } else {
                    BambooSaplingNeighborUpdate::Unchanged
                };
                assert_eq!(update, expected,
                           "{spelling:?} z={z}");
            }
        }
    }

    #[test]
    fn sapling_alias_adapter_verdict_survival_first() {
        // Alias pin for the survival-first conversion:
        // the sole Bedrock alias `dirt_with_roots`,
        // bare or prefixed, must reach the neighbour
        // update with exactly the canonical
        // `rooted_dirt` verdict through the adapter --
        // convert only with bamboo above, unchanged
        // with air/sapling above -- while every
        // near-miss alias spelling fails closed and
        // pops first even with bamboo above. The
        // census above samples the prefixed alias
        // among all prefixed soils; this pins alias
        // equivalence itself, so a reader that folded
        // only one spelling (or folded by substring /
        // case-insensitively) cannot pass. x selects
        // the ground at y=63, sapling at y=64, z the
        // cell above at y=65: 0 stalk, 1 air,
        // 2 sapling. (spelling, read-back, survives)
        let grounds: [(&str, &str, bool); 12] = [
            ("dirt_with_roots", "rooted_dirt", true),
            ("minecraft:dirt_with_roots",
             "rooted_dirt", true),
            ("rooted_dirt", "rooted_dirt", true),
            ("minecraft:rooted_dirt",
             "rooted_dirt", true),
            ("dirt_with_root", "dirt_with_root", false),
            ("dirt_with_roots_block",
             "dirt_with_roots_block", false),
            ("Dirt_with_roots", "Dirt_with_roots",
             false),
            ("minecraft:Dirt_with_roots",
             "Dirt_with_roots", false),
            (" dirt_with_roots", " dirt_with_roots",
             false),
            ("dirt_with_roots ", "dirt_with_roots ",
             false),
            ("minecraft:minecraft:dirt_with_roots",
             "minecraft:dirt_with_roots", false),
            ("Minecraft:dirt_with_roots",
             "Minecraft:dirt_with_roots", false),
        ];
        // The fold target is the canonical soil, and
        // the bare rule alone admits only the bare
        // alias/canonical spellings: prefixed
        // admission is the adapter's normalisation.
        assert_eq!(SOILS[4], "rooted_dirt");
        assert!(bamboo_survives_on("dirt_with_roots"));
        assert!(bamboo_survives_on("rooted_dirt"));
        assert!(!bamboo_survives_on(
            "minecraft:dirt_with_roots"));
        assert!(!bamboo_survives_on(
            "minecraft:rooted_dirt"));
        let block = |x: i32, y: i32, z: i32| match y {
            63 => grounds.get(x as usize)
                .map(|ground| ground.0),
            65 => match z {
                0 => Some("minecraft:bamboo"),
                2 => Some("minecraft:bamboo_sapling"),
                _ => None,
            },
            _ => None,
        };
        let surface_y = |_x: i32, _z: i32| 64;
        let mut world = HorizonBambooWorld {
            block: &block,
            surface_y: &surface_y,
            writes: Vec::new(),
            overlay: HashMap::new(),
        };
        let sapling = BlockStateId(ID_BAMBOO_SAPLING);
        for (i, (spelling, read_back, survives)) in
            grounds.iter().enumerate()
        {
            let x = i as i32;
            assert_eq!(world.read_name(x, 63, 0),
                       *read_back, "{spelling:?}");
            for z in 0..=2 {
                let pos = (x, 64, z);
                let can_survive = world
                    .block_survives(sapling, [x, 64, z])
                    .expect("adapter verdict");
                assert_eq!(can_survive, *survives,
                           "{spelling:?} z={z}");
                let above_is_bamboo =
                    world.read_name(x, 65, z) == "bamboo";
                assert_eq!(above_is_bamboo, z == 0,
                           "{spelling:?} z={z}");
                // Survival first: a fail-closed alias
                // pops even under bamboo; a surviving
                // alias/canonical ground converts only
                // under bamboo, else stays unchanged.
                // Rows 0..4 share one expected verdict
                // per z, pinning exact equivalence.
                let expected = if !survives {
                    BambooSaplingNeighborUpdate::PopToAir
                } else if z == 0 {
                    BambooSaplingNeighborUpdate::Convert(
                        bedrock_cell(pos, BlockStateId(
                            ID_BAMBOO_BASE))
                            .expect("default stalk stamps"))
                } else {
                    BambooSaplingNeighborUpdate::Unchanged
                };
                assert_eq!(
                    bamboo_sapling_neighbor_update(
                        pos, can_survive, above_is_bamboo),
                    expected, "{spelling:?} z={z}");
            }
        }
    }

    #[test]
    fn sapling_adapter_overlay_precedence_and_wrapping_survival() {
        // Adapter precedence specific to the sapling:
        // an overlay sapling must win over caller stone
        // at the same cell (and admit survival above
        // it), while overlay air must erase a caller
        // sapling's admission. Reading caller terrain
        // over the overlay in either direction would
        // resurrect or drop a sapling generation
        // already accounted for. Survival at y=i32::MIN
        // must also read the wrapped below cell
        // (y=i32::MAX) without panicking, per the
        // adapter's wrapping_sub contract.
        let block = |x: i32, y: i32, _z: i32| match (x, y) {
            (0, 64) => Some("stone"),
            (1, 64) => Some("minecraft:bamboo_sapling"),
            (2, i32::MAX) => Some("dirt"),
            (3, i32::MAX) => Some("stone"),
            _ => None,
        };
        let surface_y = |_x: i32, _z: i32| 64;
        let mut world = HorizonBambooWorld {
            block: &block,
            surface_y: &surface_y,
            writes: Vec::new(),
            overlay: HashMap::new(),
        };
        let sapling = BlockStateId(ID_BAMBOO_SAPLING);
        let stalk = BlockStateId(ID_BAMBOO_BASE);
        // Caller sapling admits survival before overlay.
        assert_eq!(world.block_survives(
            stalk, [1, 65, 0]), Ok(true));
        assert_eq!(world.set_block([0, 64, 0], sapling, 0),
                   Ok(true));
        assert_eq!(world.set_block(
            [1, 64, 0], BlockStateId(ID_AIR), 0), Ok(true));
        assert_eq!(world.read_name(0, 64, 0),
                   "bamboo_sapling");
        assert_eq!(world.block([0, 64, 0]), Ok(sapling));
        assert_eq!(world.block_state([0, 64, 0]),
                   Ok(sapling));
        assert_eq!(world.block_survives(
            stalk, [0, 65, 0]), Ok(true));
        assert_eq!(world.read_name(1, 64, 0), "air");
        assert_eq!(world.block([1, 64, 0]),
                   Ok(BlockStateId(ID_AIR)));
        assert_eq!(world.block_state([1, 64, 0]),
                   Ok(BlockStateId(ID_AIR)));
        assert_eq!(world.block_survives(
            stalk, [1, 65, 0]), Ok(false));
        assert_eq!(world.writes, vec![
            ((0, 64, 0), sapling),
            ((1, 64, 0), BlockStateId(ID_AIR)),
        ]);
        // Wrapped below cell decides at the floor:
        // dirt at i32::MAX admits, stone refuses.
        assert_eq!(world.block_survives(
            sapling, [2, i32::MIN, 0]), Ok(true));
        assert_eq!(world.block_survives(
            sapling, [3, i32::MIN, 0]), Ok(false));
    }

    #[test]
    fn sapling_overlay_at_y_extremes_wraps_without_panic() {
        // Overlay cells at the i32 y extremes: the
        // earlier wrapping pin reads caller dirt/stone
        // at i32::MAX from i32::MIN, but an overlay
        // sapling itself stored at either extreme was
        // unpinned. It must win over caller stone,
        // read back exact in both read paths, support
        // only the cell above it (wrapping MAX -> MIN),
        // never leak to the opposite extreme, and
        // still never stamp; overlay air at either
        // extreme must likewise erase a caller sapling
        // and its wrapped survival admission. Any
        // y +/- 1 arithmetic in the overlay paths
        // would panic here in debug builds.
        let block = |x: i32, y: i32, _z: i32| match (x, y) {
            (0, i32::MIN) | (0, i32::MAX)
            | (1, i32::MIN) | (1, i32::MAX) => {
                Some("stone")
            }
            (2, i32::MIN) | (2, i32::MAX) => {
                Some("minecraft:bamboo_sapling")
            }
            _ => None,
        };
        let surface_y = |_x: i32, _z: i32| 64;
        let mut world = HorizonBambooWorld {
            block: &block,
            surface_y: &surface_y,
            writes: Vec::new(),
            overlay: HashMap::new(),
        };
        let sapling = BlockStateId(ID_BAMBOO_SAPLING);
        let stalk = BlockStateId(ID_BAMBOO_BASE);
        let air = BlockStateId(ID_AIR);
        // x=0: sapling overlay at MAX; x=1: at MIN;
        // x=2: air overlay over a caller sapling at
        // both extremes.
        assert_eq!(world.set_block(
            [0, i32::MAX, 0], sapling, 0), Ok(true));
        assert_eq!(world.set_block(
            [1, i32::MIN, 0], sapling, 0), Ok(true));
        assert_eq!(world.set_block(
            [2, i32::MAX, 0], air, 0), Ok(true));
        assert_eq!(world.set_block(
            [2, i32::MIN, 0], air, 0), Ok(true));
        // Stored saplings win over caller stone and
        // read back exact; section reads stay gated
        // outside build height, and neither stamps.
        for (x, y) in [(0, i32::MAX), (1, i32::MIN)] {
            assert_eq!(world.read_name(x, y, 0),
                       "bamboo_sapling", "x={x} y={y}");
            assert_eq!(world.block([x, y, 0]),
                       Ok(sapling), "x={x} y={y}");
            assert_eq!(world.block_state([x, y, 0]),
                       Ok(sapling), "x={x} y={y}");
            assert_eq!(world.section_block([x, y, 0]),
                       Ok(None), "x={x} y={y}");
            assert!(bedrock_cell((x, y, 0), sapling)
                .is_none(), "x={x} y={y}");
        }
        // No leak to the opposite extreme of either
        // column: caller stone still reads there.
        assert_eq!(world.read_name(0, i32::MIN, 0),
                   "stone");
        assert_eq!(world.block([0, i32::MIN, 0]),
                   Ok(BlockStateId(ID_STONE)));
        assert_eq!(world.read_name(1, i32::MAX, 0),
                   "stone");
        assert_eq!(world.block([1, i32::MAX, 0]),
                   Ok(BlockStateId(ID_STONE)));
        // The MAX sapling supports only the wrapped
        // cell above it (MIN), not MIN + 1.
        assert_eq!(world.block_survives(
            stalk, [0, i32::MIN, 0]), Ok(true));
        assert_eq!(world.block_survives(
            sapling, [0, i32::MIN, 0]), Ok(true));
        assert_eq!(world.block_survives(
            stalk, [0, i32::MIN + 1, 0]), Ok(false));
        // The MIN sapling supports MIN + 1 only: at
        // MIN its below cell wraps to caller stone at
        // MAX, and at MAX the below cell is air, so
        // it never wraps support onto itself or MAX.
        assert_eq!(world.block_survives(
            stalk, [1, i32::MIN + 1, 0]), Ok(true));
        assert_eq!(world.block_survives(
            sapling, [1, i32::MIN + 1, 0]), Ok(true));
        assert_eq!(world.block_survives(
            stalk, [1, i32::MIN, 0]), Ok(false));
        assert_eq!(world.block_survives(
            stalk, [1, i32::MAX, 0]), Ok(false));
        // Overlay air erases the caller sapling at
        // both extremes and both survival admissions
        // it would have granted (wrapped and plain).
        for y in [i32::MIN, i32::MAX] {
            assert_eq!(world.read_name(2, y, 0), "air",
                       "y={y}");
            assert_eq!(world.block([2, y, 0]),
                       Ok(air), "y={y}");
            assert_eq!(world.block_state([2, y, 0]),
                       Ok(air), "y={y}");
            assert_eq!(world.section_block([2, y, 0]),
                       Ok(None), "y={y}");
        }
        assert_eq!(world.block_survives(
            stalk, [2, i32::MIN, 0]), Ok(false));
        assert_eq!(world.block_survives(
            stalk, [2, i32::MIN + 1, 0]), Ok(false));
        assert_eq!(world.writes, vec![
            ((0, i32::MAX, 0), sapling),
            ((1, i32::MIN, 0), sapling),
            ((2, i32::MAX, 0), air),
            ((2, i32::MIN, 0), air),
        ]);
    }

    #[test]
    fn bedrock_cell_pos_verbatim_only_writes_convert() {
        // Stamp translation is position-transparent and
        // write-only: the sapling (immediately below
        // the stalk range) and every other synthetic
        // id except podzol drop, while the two real
        // Horizon writes keep their exact world pos --
        // no chunk-local normalisation that would
        // misplace spill cells across a border, and no
        // off-by-one widening that would stamp a
        // sapling/soil Horizon never wrote.
        let podzol_id = name_id("podzol");
        for id in 0..ID_BAMBOO_BASE {
            if id == podzol_id {
                continue;
            }
            assert!(bedrock_cell(
                (-17, 64, 16), BlockStateId(id)).is_none(),
                "id {id} ({}) must not stamp",
                state_name(BlockStateId(id)));
        }
        for id in [ID_BAMBOO_BASE + 12, u32::MAX] {
            assert!(bedrock_cell(
                (-17, 64, 16), BlockStateId(id)).is_none(),
                "id {id} must not stamp");
        }
        // Top stalk state (age 1, large, stage 1) and
        // podzol at border/extreme positions: pos,
        // name and states survive verbatim.
        let top = BlockStateId(ID_BAMBOO_BASE + 11);
        for pos in [
            (i32::MIN, i32::MIN, i32::MAX),
            (-17, -64, -1),
            (-16, 319, 15),
            (15, 64, 16),
            (i32::MAX, i32::MAX, i32::MIN),
        ] {
            let cell = bedrock_cell(pos, top)
                .expect("top stalk state converts");
            assert_eq!(cell.pos, pos);
            assert_eq!(cell.name, "minecraft:bamboo");
            assert_eq!(cell.bedrock_states, vec![
                ("age_bit".to_string(),
                 StateValue::Int(1)),
                ("bamboo_leaf_size".to_string(),
                 StateValue::Str("large_leaves".into())),
                ("bamboo_stalk_thickness".to_string(),
                 StateValue::Str("thick".into())),
            ], "pos {pos:?}");
            let cell = bedrock_cell(
                pos, BlockStateId(podzol_id))
                .expect("podzol converts");
            assert_eq!(cell.pos, pos);
            assert_eq!(cell.name, "minecraft:podzol");
            assert!(cell.bedrock_states.is_empty());
        }
    }

    #[test]
    fn sapling_is_the_only_sapling_conversion() {
        // Exhaustive over the whole synthetic registry
        // range (4 fixed + 15 soils + sapling + 12 stalk
        // states): exactly one id converts to the
        // sapling name, and exactly one id's name
        // converts back to the sapling id. The sampled
        // neighbour/soil/stalk pins above would miss a
        // second alias minted inside the range (e.g. a
        // soil arm returning the sapling id), which
        // would silently turn that ground into a
        // sapling on read-back.
        let range = 0..ID_BAMBOO_BASE + 12;
        let named: Vec<u32> = range.clone()
            .filter(|&id| {
                state_name(BlockStateId(id))
                    == "bamboo_sapling"
            })
            .collect();
        assert_eq!(named, vec![ID_BAMBOO_SAPLING]);
        let renamed: Vec<u32> = range.clone()
            .filter(|&id| {
                name_id(state_name(BlockStateId(id)))
                    == ID_BAMBOO_SAPLING
            })
            .collect();
        assert_eq!(renamed, vec![ID_BAMBOO_SAPLING]);
        // Name round-trip classification for every id:
        // identity everywhere except the 12 stalk
        // states, which collapse to the bamboo default
        // -- never down to the sapling immediately
        // below them.
        for id in range {
            let expected = if id >= ID_BAMBOO_BASE {
                ID_BAMBOO_BASE
            } else {
                id
            };
            assert_eq!(
                name_id(state_name(BlockStateId(id))),
                expected, "id {id}");
        }
        // Ids past the registry convert to the stone
        // obstacle, never wrapping back to the sapling.
        for id in [ID_BAMBOO_BASE + 12,
                   ID_BAMBOO_BASE + 13, u32::MAX]
        {
            assert_eq!(state_name(BlockStateId(id)),
                       "stone", "id {id}");
            assert_ne!(
                name_id(state_name(BlockStateId(id))),
                ID_BAMBOO_SAPLING, "id {id}");
        }
        // The stalk encoder, clamped on every axis,
        // can never mint the sapling id either: every
        // in-range and out-of-range axis combination
        // lands inside the 12 stalk states.
        for age in [0, 1, 2, u32::MAX] {
            for leaves in [0, 1, 2, 3, usize::MAX] {
                for stage in [0, 1, 2, u32::MAX] {
                    let id = bamboo_state_id(
                        age, leaves, stage);
                    assert!(
                        (ID_BAMBOO_BASE
                            ..ID_BAMBOO_BASE + 12)
                            .contains(&id),
                        "age {age} leaves {leaves} \
                         stage {stage} -> {id}");
                    assert_ne!(id, ID_BAMBOO_SAPLING);
                }
            }
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod bamboo_adapter_slice_tests {
    use super::*;
    use horizon_core::random::RandomSource as _;
    use horizon_world::heightmap::HeightmapType;
    use horizon_world::worldgen::placement::{
        PlacementContext as _, PlacementQueryError,
    };
    use std::cell::Cell;

    #[test]
    fn adapter_bounds_and_name_spellings_fail_closed() {
        // The adapter's bounds answers and caller-name
        // spelling gate were unpinned: min_y/max_y/
        // generation could drift apart (Horizon's disc
        // walk trusts all three), and a name reader
        // that stripped prefixes repeatedly or folded
        // case would admit spellings no production
        // reader reports as plantable soil.
        use horizon_world::worldgen::feature::
            FeatureWorld as _;
        // y selects the spelling under test.
        let block = |_x: i32, y: i32, _z: i32| match y {
            60 => Some("dirt"),
            61 => Some("minecraft:dirt"),
            62 => Some("dirt_with_roots"),
            63 => Some("minecraft:dirt_with_roots"),
            64 => Some("minecraft:minecraft:dirt"),
            65 => Some("Minecraft:dirt"),
            66 => Some("minecraft:Dirt"),
            67 => Some("minecraft:dirt "),
            68 => Some("foo:dirt"),
            69 => Some(""),
            _ => None,
        };
        let surface_y = |_x: i32, _z: i32| 64;
        let mut world = HorizonBambooWorld {
            block: &block,
            surface_y: &surface_y,
            writes: Vec::new(),
            overlay: HashMap::new(),
        };
        // Bounds agree with each other and with the
        // generation context Horizon receives.
        assert_eq!(world.min_y(), Ok(crate::worldgen::MIN_Y));
        assert_eq!(world.max_y(), Ok(crate::worldgen::MAX_Y));
        let generation = world.generation();
        assert_eq!(generation.min_y, crate::worldgen::MIN_Y);
        assert_eq!(
            generation.min_y + generation.height - 1,
            crate::worldgen::MAX_Y);
        // Bare and singly-prefixed soil spellings (and
        // the dirt_with_roots alias in both forms)
        // resolve to their synthetic ids and admit
        // survival above them.
        let dirt = BlockStateId(name_id("dirt"));
        let rooted = BlockStateId(name_id("rooted_dirt"));
        assert_eq!(world.block([0, 60, 0]), Ok(dirt));
        assert_eq!(world.block([0, 61, 0]), Ok(dirt));
        assert_eq!(world.block([0, 62, 0]), Ok(rooted));
        assert_eq!(world.block([0, 63, 0]), Ok(rooted));
        let stalk = BlockStateId(ID_BAMBOO_BASE);
        for y in 60..=63 {
            assert_eq!(
                world.block_survives(stalk, [0, y + 1, 0]),
                Ok(true), "soil at y={y}");
        }
        // Every other spelling is the stone obstacle:
        // never air, never plantable, in either read
        // path.
        for y in 64..=69 {
            assert_eq!(
                world.block([0, y, 0]),
                Ok(BlockStateId(ID_STONE)), "y={y}");
            assert_eq!(
                world.block_state([0, y, 0]),
                Ok(BlockStateId(ID_STONE)), "y={y}");
            assert_eq!(
                world.block_survives(stalk, [0, y + 1, 0]),
                Ok(false), "y={y}");
        }
    }

    #[test]
    fn height_answers_world_surface_only() {
        // The caller's surface_y models WorldSurface
        // (first-air y) only: every other heightmap kind
        // must report Unavailable without consulting it,
        // never silently reuse the WorldSurface column
        // top for OceanFloor/MotionBlocking/WG queries.
        let calls = Cell::new(0);
        let block = |_x: i32, _y: i32, _z: i32| None;
        let surface_y = |x: i32, z: i32| {
            calls.set(calls.get() + 1);
            64 + x + z
        };
        let mut world = HorizonBambooWorld {
            block: &block,
            surface_y: &surface_y,
            writes: Vec::new(),
            overlay: HashMap::new(),
        };
        for kind in HeightmapType::ALL {
            let got = world.height(kind, 3, -2);
            if kind == HeightmapType::WorldSurface {
                assert_eq!(got, Ok(65), "{kind:?}");
            } else {
                assert_eq!(
                    got,
                    Err(PlacementQueryError::Unavailable),
                    "{kind:?}");
            }
        }
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn adapter_overlay_unknown_and_survives_below_only() {
        // Read-after-write, unknown-name and survival
        // contracts of the caller-terrain adapter were
        // only exercised indirectly through placement:
        // a regression that read caller terrain over
        // Horizon's own writes, treated an unknown name
        // as air/soil, or checked survival at the origin
        // cell instead of below it would pass those.
        use horizon_world::worldgen::feature::
            FeatureWorld as _;
        // Soil only at y=63, unknown block at y=70,
        // air elsewhere.
        let block = |_x: i32, y: i32, _z: i32| match y {
            63 => Some("minecraft:dirt"),
            70 => Some("minecraft:obsidian"),
            _ => None,
        };
        let surface_y = |_x: i32, _z: i32| 64;
        let mut world = HorizonBambooWorld {
            block: &block,
            surface_y: &surface_y,
            writes: Vec::new(),
            overlay: HashMap::new(),
        };
        // Unknown names read as the stone obstacle,
        // never air and never plantable.
        assert_eq!(
            world.block([0, 70, 0]),
            Ok(BlockStateId(ID_STONE)));
        assert_eq!(
            world.block_survives(
                BlockStateId(ID_BAMBOO_BASE), [0, 71, 0]),
            Ok(false));
        // Survival is decided by the cell below: soil
        // at 63 admits origin 64, not origin 63 itself
        // (below it is air) nor origin 65.
        let stalk = BlockStateId(ID_BAMBOO_BASE);
        assert_eq!(
            world.block_survives(stalk, [0, 64, 0]),
            Ok(true));
        assert_eq!(
            world.block_survives(stalk, [0, 63, 0]),
            Ok(false));
        assert_eq!(
            world.block_survives(stalk, [0, 65, 0]),
            Ok(false));
        // Horizon's own write wins over caller terrain
        // on later reads, in both directions: podzol
        // stamped over air reads back as podzol and
        // admits survival above it, and air written
        // over the soil removes that admission.
        let podzol = BlockStateId(name_id("podzol"));
        assert_eq!(
            world.set_block([0, 64, 0], podzol, 0),
            Ok(true));
        assert_eq!(world.block([0, 64, 0]), Ok(podzol));
        assert_eq!(
            world.block_state([0, 64, 0]), Ok(podzol));
        assert_eq!(
            world.block_survives(stalk, [0, 65, 0]),
            Ok(true));
        assert_eq!(
            world.set_block(
                [0, 63, 0], BlockStateId(ID_AIR), 0),
            Ok(true));
        assert_eq!(
            world.block([0, 63, 0]),
            Ok(BlockStateId(ID_AIR)));
        assert_eq!(
            world.block_survives(stalk, [0, 64, 0]),
            Ok(false));
        // Writes are recorded in order for the caller
        // to translate, exactly as Horizon issued them.
        assert_eq!(
            world.writes,
            vec![
                ((0, 64, 0), podzol),
                ((0, 63, 0), BlockStateId(ID_AIR)),
            ]);
    }

    #[test]
    fn sparse_reseed_drops_phantom_podzol_float() {
        // set_seed abandons the sparse placement, so the
        // pending phantom float must not swallow the
        // first float of the new seed's sequence.
        let mut inner = crate::features::LegacyRandom::new(5);
        let mut sparse = SparseBambooRandom {
            inner: SparseBambooInner::Borrowed(&mut inner),
            podzol_float_pending: true,
        };
        sparse.set_seed(42);
        let mut expect = crate::features::LegacyRandom::new(0);
        expect.set_seed(42);
        assert_eq!(
            sparse.next_float().to_bits(),
            expect.next_float().to_bits());
        assert_eq!(
            sparse.next_float().to_bits(),
            expect.next_float().to_bits());
    }

    #[test]
    fn sparse_non_float_draws_delegate_and_keep_phantom() {
        // Only the phantom podzol comparison is answered
        // by the wrapper; every other draw kind must
        // delegate to the shared stream in order and
        // must not consume or clear the pending phantom
        // float. A wrapper that cleared the flag on any
        // draw (or answered a non-float draw itself)
        // would shift the decoration stream or resurrect
        // the phantom float as a real draw.
        let mut inner = crate::features::LegacyRandom::new(7);
        let mut sparse = SparseBambooRandom {
            inner: SparseBambooInner::Borrowed(&mut inner),
            podzol_float_pending: true,
        };
        let mut expect = crate::features::LegacyRandom::new(7);
        assert_eq!(sparse.next_int(), expect.next_int());
        assert_eq!(
            sparse.next_int_bound(16),
            expect.next_int_bound(16));
        assert_eq!(sparse.next_long(), expect.next_long());
        assert_eq!(
            sparse.next_boolean(), expect.next_boolean());
        assert_eq!(
            sparse.next_double().to_bits(),
            expect.next_double().to_bits());
        assert_eq!(
            sparse.next_gaussian().to_bits(),
            expect.next_gaussian().to_bits());
        // A rejected bound is delegated too and leaves
        // both the stream and the phantom untouched.
        assert!(sparse.next_int_bound(0).is_err());
        // The phantom float is still answered, not drawn,
        // after all of the above; the next float is the
        // stream's own, exactly where the mirror is.
        assert_eq!(sparse.next_float(), 1.0);
        assert_eq!(
            sparse.next_float().to_bits(),
            expect.next_float().to_bits());
        assert_eq!(sparse.next_long(), expect.next_long());
    }

    #[test]
    fn sparse_utf16_positional_mirrors_plain_stream() {
        // fork/at/from_seed/from_hash_of minted streams
        // are pinned not to inherit the phantom float,
        // but from_hash_of_utf16 was not: a wrapper
        // that answered its first float with the
        // phantom 1.0 (or ate the parent's phantom
        // while minting) would shift that stream and
        // the parent's podzol comparison silently.
        use horizon_core::random::PositionalRandom as _;
        let mut inner = crate::features::LegacyRandom::new(11);
        let mut sparse = SparseBambooRandom {
            inner: SparseBambooInner::Borrowed(&mut inner),
            podzol_float_pending: true,
        };
        let mut mirror =
            crate::features::LegacyRandom::new(11);
        let positional = sparse.fork_positional();
        let mirror_positional = mirror.fork_positional();
        // Empty, ASCII and surrogate-pair names all
        // mint the plain stream's own sequence.
        for name in [
            Vec::new(),
            "bamboo".encode_utf16().collect(),
            "\u{1F38D}".encode_utf16().collect(),
        ] {
            let mut minted =
                positional.from_hash_of_utf16(&name);
            let mut expect =
                mirror_positional.from_hash_of_utf16(&name);
            assert_eq!(
                minted.next_float().to_bits(),
                expect.next_float().to_bits(),
                "name {name:?}");
            assert_eq!(
                minted.next_long(), expect.next_long(),
                "name {name:?}");
        }
        // Minting left the parent phantom intact, and
        // the parent stream resumes where the mirror is.
        assert_eq!(sparse.next_float(), 1.0);
        assert_eq!(sparse.next_long(), mirror.next_long());
    }

    #[test]
    fn adapter_coordinates_are_not_transposed() {
        // Every other adapter test reads and writes at
        // x = z = 0 (and the height test's surface is
        // symmetric in x/z), so an x/z swap in any of
        // block/block_state/set_block/block_survives/
        // height would pass them all while planting
        // bamboo mirrored across the diagonal. Pin each
        // entry point at asymmetric coordinates whose
        // transpose holds a different answer.
        use horizon_world::worldgen::feature::
            FeatureWorld as _;
        // Soil at (3, 63, -2); its transpose is an
        // unknown obstacle, everything else air.
        let block = |x: i32, y: i32, z: i32| match (x, y, z) {
            (3, 63, -2) => Some("minecraft:dirt"),
            (-2, 63, 3) => Some("minecraft:obsidian"),
            _ => None,
        };
        let surface_y = |x: i32, z: i32| 100 + 10 * x + z;
        let mut world = HorizonBambooWorld {
            block: &block,
            surface_y: &surface_y,
            writes: Vec::new(),
            overlay: HashMap::new(),
        };
        assert_eq!(
            world.height(HeightmapType::WorldSurface, 3, -2),
            Ok(128));
        assert_eq!(
            world.height(HeightmapType::WorldSurface, -2, 3),
            Ok(83));
        let dirt = BlockStateId(name_id("dirt"));
        assert_eq!(world.block([3, 63, -2]), Ok(dirt));
        assert_eq!(
            world.block_state([-2, 63, 3]),
            Ok(BlockStateId(ID_STONE)));
        let stalk = BlockStateId(ID_BAMBOO_BASE);
        assert_eq!(
            world.block_survives(stalk, [3, 64, -2]),
            Ok(true));
        assert_eq!(
            world.block_survives(stalk, [-2, 64, 3]),
            Ok(false));
        // A write lands only at its own column: the
        // transposed and sign-flipped columns stay air
        // and admit no survival, the written one does.
        let podzol = BlockStateId(name_id("podzol"));
        assert_eq!(
            world.set_block([5, 64, -7], podzol, 0),
            Ok(true));
        assert_eq!(world.block([5, 64, -7]), Ok(podzol));
        assert_eq!(
            world.block_state([-7, 64, 5]),
            Ok(BlockStateId(ID_AIR)));
        assert_eq!(
            world.block_state([5, 64, 7]),
            Ok(BlockStateId(ID_AIR)));
        assert_eq!(
            world.block_survives(stalk, [5, 65, -7]),
            Ok(true));
        assert_eq!(
            world.block_survives(stalk, [-7, 65, 5]),
            Ok(false));
        assert_eq!(world.writes, vec![((5, 64, -7), podzol)]);
    }
}

/// Sparse-arm RNG boundary, used only at probability
/// 0.0. The BDS sparse rule places bare
/// `bamboo_feature` — no `optional_podzol_feature`
/// exists on that arm to draw a scatter chance — but
/// Horizon's copied body draws `next_float()`
/// unconditionally after the stalk height and compares
/// it against the probability, so encoding the absent
/// podzol feature as 0.0 would consume a phantom float
/// and shift every later draw on the shared decoration
/// stream. This wrapper answers that one comparison
/// itself (1.0, never `< 0.0`, so no disc and no radius
/// draw) without touching the underlying stream; every
/// other draw delegates in Horizon's order. Probability
/// above 0.0 never uses the wrapper, so Horizon's
/// height -> float -> radius order is unchanged there.
/// Only the first float is answered; any later float
/// (the copied body draws none) would delegate. The
/// borrowed inner keeps the caller's stream identity;
/// the owned variant exists only for the fork /
/// positional-minted streams the trait requires.
struct SparseBambooRandom<'a> {
    inner: SparseBambooInner<'a>,
    podzol_float_pending: bool,
}

enum SparseBambooInner<'a> {
    Borrowed(&'a mut crate::features::LegacyRandom),
    Owned(crate::features::LegacyRandom),
}

impl SparseBambooRandom<'_> {
    fn inner_mut(
        &mut self,
    ) -> &mut crate::features::LegacyRandom {
        match &mut self.inner {
            SparseBambooInner::Borrowed(inner) => inner,
            SparseBambooInner::Owned(inner) => inner,
        }
    }
}

struct SparseBambooPositional<'a> {
    inner: crate::features::LegacyPositionalRandom,
    marker: std::marker::PhantomData<&'a ()>,
}

impl<'a> horizon_core::random::PositionalRandom
    for SparseBambooPositional<'a>
{
    type Source = SparseBambooRandom<'a>;
    fn at(
        &self,
        position: horizon_core::position::BlockPos,
    ) -> Self::Source {
        SparseBambooRandom {
            inner: SparseBambooInner::Owned(
                horizon_core::random::PositionalRandom::at(
                    &self.inner, position)),
            podzol_float_pending: false,
        }
    }
    fn from_seed(&self, seed: i64) -> Self::Source {
        SparseBambooRandom {
            inner: SparseBambooInner::Owned(
                horizon_core::random::PositionalRandom::
                    from_seed(&self.inner, seed)),
            podzol_float_pending: false,
        }
    }
    fn from_hash_of(&self, name: &str) -> Self::Source {
        SparseBambooRandom {
            inner: SparseBambooInner::Owned(
                horizon_core::random::PositionalRandom::
                    from_hash_of(&self.inner, name)),
            podzol_float_pending: false,
        }
    }
    fn from_hash_of_utf16(
        &self,
        name: &[u16],
    ) -> Self::Source {
        SparseBambooRandom {
            inner: SparseBambooInner::Owned(
                horizon_core::random::PositionalRandom::
                    from_hash_of_utf16(&self.inner, name)),
            podzol_float_pending: false,
        }
    }
}

impl<'a> horizon_core::random::RandomSource
    for SparseBambooRandom<'a>
{
    type Positional = SparseBambooPositional<'a>;
    fn set_seed(&mut self, seed: i64) {
        // Reseeding abandons the placement the phantom
        // podzol float belonged to; keeping it pending
        // would swallow the first float of the new
        // seed's sequence and answer a fake 1.0 instead.
        self.podzol_float_pending = false;
        horizon_core::random::RandomSource::set_seed(
            self.inner_mut(), seed);
    }
    fn next_int(&mut self) -> i32 {
        horizon_core::random::RandomSource::next_int(
            self.inner_mut())
    }
    fn next_int_bound(
        &mut self,
        bound: i32,
    ) -> Result<i32, horizon_core::random::InvalidBound>
    {
        horizon_core::random::RandomSource::
            next_int_bound(self.inner_mut(), bound)
    }
    fn next_long(&mut self) -> i64 {
        horizon_core::random::RandomSource::next_long(
            self.inner_mut())
    }
    fn next_boolean(&mut self) -> bool {
        horizon_core::random::RandomSource::next_boolean(
            self.inner_mut())
    }
    fn next_float(&mut self) -> f32 {
        if self.podzol_float_pending {
            self.podzol_float_pending = false;
            // The phantom sparse-arm podzol comparison:
            // answered, not drawn (see struct docs).
            return 1.0;
        }
        horizon_core::random::RandomSource::next_float(
            self.inner_mut())
    }
    fn next_double(&mut self) -> f64 {
        horizon_core::random::RandomSource::next_double(
            self.inner_mut())
    }
    fn next_gaussian(&mut self) -> f64 {
        horizon_core::random::RandomSource::next_gaussian(
            self.inner_mut())
    }
    fn fork_positional(&mut self) -> Self::Positional {
        SparseBambooPositional {
            inner: horizon_core::random::RandomSource::
                fork_positional(self.inner_mut()),
            marker: std::marker::PhantomData,
        }
    }
    fn fork(&mut self) -> Self {
        SparseBambooRandom {
            inner: SparseBambooInner::Owned(
                horizon_core::random::RandomSource::fork(
                    self.inner_mut())),
            podzol_float_pending: false,
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod sparse_bamboo_random_tests {
    use super::*;
    use horizon_core::random::RandomSource as _;

    #[test]
    fn sequence_after_phantom_matches_plain_stream() {
        // Exactly one float is answered (the phantom
        // 1.0, outside the real [0, 1) range); rejected
        // negative bounds before it consume nothing and
        // keep it pending, and a long mixed sequence
        // afterwards is bit-for-bit the plain stream's,
        // with every bounded/float/double draw in
        // range. A wrapper that answered a second
        // float, ate a draw on a bound error, or
        // reordered delegation would drift the shared
        // decoration stream for every later placement.
        // Exact seed-42 values (Java Legacy LCG), not
        // just mirror equality: a delegation drift that
        // shifted both streams alike would pass the
        // mirror loop below. Same draw order as its
        // first step: bound, float, double, boolean,
        // int, long, after the answered phantom.
        let mut inner42 =
            crate::features::LegacyRandom::new(42);
        let mut sparse42 = SparseBambooRandom {
            inner: SparseBambooInner::Borrowed(
                &mut inner42),
            podzol_float_pending: true,
        };
        assert_eq!(sparse42.next_float(), 1.0);
        assert_eq!(sparse42.next_int_bound(1), Ok(0));
        assert_eq!(
            sparse42.next_float().to_bits(), 0x3d5f_e8a0);
        assert_eq!(
            sparse42.next_double().to_bits(),
            0x3fe5_dcf7_7862_2e01);
        assert!(!sparse42.next_boolean());
        assert_eq!(sparse42.next_int(), -248_792_245);
        assert_eq!(
            sparse42.next_long(), 5_111_195_811_822_994_797);
        for seed in [0, -1, 42, i64::MIN] {
            let mut inner =
                crate::features::LegacyRandom::new(seed);
            let mut sparse = SparseBambooRandom {
                inner: SparseBambooInner::Borrowed(
                    &mut inner),
                podzol_float_pending: true,
            };
            let mut mirror =
                crate::features::LegacyRandom::new(seed);
            for bound in [-1, i32::MIN] {
                assert!(
                    sparse.next_int_bound(bound).is_err(),
                    "seed {seed} bound {bound}");
            }
            assert_eq!(sparse.next_float(), 1.0,
                       "seed {seed}");
            for step in 0..128 {
                let bound =
                    [1, 2, 4, 12, 16, 1_000_003]
                        [step % 6];
                let bounded = sparse
                    .next_int_bound(bound)
                    .expect("positive bound");
                assert!((0..bound).contains(&bounded),
                        "seed {seed} step {step}");
                assert_eq!(
                    bounded,
                    mirror.next_int_bound(bound).expect("positive bound"),
                    "seed {seed} step {step}");
                let float = sparse.next_float();
                assert!((0.0..1.0).contains(&float),
                        "seed {seed} step {step}");
                assert_eq!(
                    float.to_bits(),
                    mirror.next_float().to_bits(),
                    "seed {seed} step {step}");
                let double = sparse.next_double();
                assert!((0.0..1.0).contains(&double),
                        "seed {seed} step {step}");
                assert_eq!(
                    double.to_bits(),
                    mirror.next_double().to_bits(),
                    "seed {seed} step {step}");
                assert_eq!(
                    sparse.next_boolean(),
                    horizon_core::random::RandomSource::
                        next_boolean(&mut mirror),
                    "seed {seed} step {step}");
                assert_eq!(
                    sparse.next_int(),
                    horizon_core::random::RandomSource::
                        next_int(&mut mirror),
                    "seed {seed} step {step}");
                assert_eq!(sparse.next_long(),
                           mirror.next_long(),
                           "seed {seed} step {step}");
            }
        }
    }
}

/// Origin-edge gate for the bamboo body: Horizon's
/// stalk/podzol-disc walks do unchecked origin
/// arithmetic, so an origin within the edge margin
/// of an `i32` extreme is rejected here, before the
/// probability check, any block/surface read, or any
/// RNG draw. `features::validate_feature_origin` is
/// the single owner of the margin and error text;
/// this wrapper only names the bamboo entry point
/// and duplicates no bound of its own, so the
/// caller-side checks in features/worldgen are
/// redundant guards, not a second owner.
fn bamboo_origin_edge_ok(
    origin: (i32, i32, i32),
) -> Result<(), String> {
    crate::features::validate_feature_origin(origin)
}

/// Place one bamboo stalk (+ podzol disc) with Horizon's
/// copied `BambooFeature::place`. `origin` is the first
/// air cell above the surface. `block` reads caller
/// terrain/overlay names (`None` = air, short or
/// `minecraft:`-prefixed); `surface_y` is the WorldSurface
/// first-air y per column. An origin within the
/// edge margin of an `i32` extreme (see
/// `bamboo_origin_edge_ok`) and an invalid
/// probability both error before consuming any RNG. Probability 0.0 is the
/// sparse arm's bare bamboo: no podzol float is drawn
/// (see `SparseBambooRandom`); above 0.0 Horizon's
/// height -> float -> radius draw order is untouched.
pub(crate) fn horizon_bamboo_place(
    podzol_probability: f32,
    origin: (i32, i32, i32),
    rng: &mut crate::features::LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
    surface_y: impl Fn(i32, i32) -> i32,
) -> Result<BambooOutcome, String> {
    bamboo_origin_edge_ok(origin)?;
    if !podzol_probability.is_finite()
        || !(0.0..=1.0).contains(&podzol_probability)
    {
        return Err(format!(
            "invalid bamboo probability {podzol_probability}"));
    }
    // -0.0 passes the range check but Horizon's decode
    // rejects a sign-negative probability; normalise it
    // to +0.0 (same cache slot, no podzol) instead of
    // surfacing a spurious decode error.
    let podzol_probability = if podzol_probability == 0.0 {
        0.0
    } else {
        podzol_probability
    };
    let feature = horizon_bamboo_feature(podzol_probability)?;
    let mut world = HorizonBambooWorld {
        block: &block,
        surface_y: &surface_y,
        writes: Vec::new(),
        overlay: HashMap::new(),
    };
    let placed = if podzol_probability == 0.0 {
        // Sparse arm: suppress Horizon's unconditional
        // podzol float (phantom here — no podzol
        // feature on this arm); the height draw and
        // everything else stay Horizon's.
        let mut sparse_rng = SparseBambooRandom {
            inner: SparseBambooInner::Borrowed(rng),
            podzol_float_pending: true,
        };
        feature
            .place(&mut world, &mut sparse_rng,
                   [origin.0, origin.1, origin.2])
            .map_err(
                |e: BambooError<std::convert::Infallible>| {
                    e.to_string()
                })?
    } else {
        feature
            .place(&mut world, rng,
                   [origin.0, origin.1, origin.2])
            .map_err(
                |e: BambooError<std::convert::Infallible>| {
                    e.to_string()
                })?
    };
    // Horizon is the single output owner: its writes
    // (podzol disc, then trunk, then cap overwrites,
    // in `BambooFeature::place` order) cross the
    // Bedrock boundary verbatim. No local reorder,
    // partition or drop guard re-decides placement
    // here; last-write-wins is the stamp caller's
    // `final_cells` merge, exactly as Horizon wrote.
    Ok(BambooOutcome {
        placed,
        cells: world.writes.into_iter()
            .filter_map(|(pos, state)| {
                bedrock_cell(pos, state)
            })
            .collect(),
    })
}


/// Origin-edge pins: exact accepted bounds, one step
/// past them and both `i32` extremes rejected on
/// every axis, and the body entry rejecting extremes
/// with no block/surface read and no RNG draw. The
/// 4096 margin is spelled here only to pin the
/// single owner's bound; production code above
/// delegates to `validate_feature_origin`.
#[cfg(all(test, feature = "g1-tests"))]
mod origin_edge_tests {
    use super::*;
    use crate::features::LegacyRandom;

    const LO: i32 = i32::MIN + 4096;
    const HI: i32 = i32::MAX - 4096;

    #[test]
    fn bamboo_origin_edge_ok_bounds_exact() {
        for origin in [
            (LO, LO, LO),
            (HI, HI, HI),
            (LO, 64, HI),
            (HI, 64, LO),
            (0, 64, 0),
        ] {
            assert_eq!(
                bamboo_origin_edge_ok(origin),
                Ok(()),
                "origin {origin:?}");
        }
        // One step past either bound, and both
        // extremes, on each axis in turn.
        for bad in [LO - 1, HI + 1, i32::MIN, i32::MAX] {
            for origin in [
                (bad, 64, 8),
                (8, bad, 8),
                (8, 64, bad),
            ] {
                let err = bamboo_origin_edge_ok(origin)
                    .expect_err("edge origin rejected");
                assert!(
                    err.contains(
                        "within 4096 of an i32 extreme"),
                    "origin {origin:?}: {err}");
            }
        }
    }

    #[test]
    fn extreme_origins_rejected_no_body_no_rng() {
        for bad in [i32::MIN, i32::MAX, LO - 1, HI + 1] {
            for origin in [
                (bad, 64, 8),
                (8, bad, 8),
                (8, 64, bad),
            ] {
                // Both arms: sparse (0.0) and dense
                // podzol (1.0) reject identically.
                for probability in [0.0, 1.0] {
                    let mut rng = LegacyRandom::new(5);
                    let mut expect = rng.clone();
                    let err = horizon_bamboo_place(
                        probability,
                        origin,
                        &mut rng,
                        |_, _, _| -> Option<&'static str> {
                            panic!("body read block")
                        },
                        |_, _| -> i32 {
                            panic!("body read surface")
                        },
                    )
                    .expect_err("extreme origin rejected");
                    assert!(
                        err.contains(
                            "within 4096 of an i32 \
                             extreme"),
                        "origin {origin:?}: {err}");
                    assert_eq!(
                        rng.next_long(),
                        expect.next_long(),
                        "origin {origin:?} prob \
                         {probability} drew RNG");
                }
            }
        }
    }

    #[test]
    fn exact_edge_bounds_accepted_by_body() {
        // Gate-only acceptance above would not catch a
        // stalk/disc walk overflowing at the exact
        // bound: x/z at LO/HI in every combination
        // (y normal, so build height is not the
        // variable) must place through the body, podzol
        // disc included, on Horizon's height -> float
        // -> radius stream, with no coordinate wrap.
        for origin in [
            (LO, 64, HI), (HI, 64, LO),
            (LO, 64, LO), (HI, 64, HI),
        ] {
            let mut rng = LegacyRandom::new(5);
            let out = horizon_bamboo_place(
                1.0, origin, &mut rng,
                |_x, y, _z| {
                    if y == 63 {
                        Some("grass_block")
                    } else if y < 63 {
                        Some("dirt")
                    } else {
                        None
                    }
                },
                |_, _| 64,
            ).expect("exact edge bound places");
            assert!(out.placed, "origin {origin:?}");
            assert!(out.cells.iter().any(
                |c| c.name == "minecraft:podzol"),
                "origin {origin:?}: {out:?}");
            assert!(out.cells.iter()
                .filter(|c| c.name == "minecraft:bamboo")
                .all(|c| c.pos.0 == origin.0
                    && c.pos.2 == origin.2
                    && c.pos.1 >= 64),
                "origin {origin:?}: {out:?}");
            assert!(out.cells.iter().all(|c| {
                (c.pos.0 as i64 - origin.0 as i64)
                    .abs() <= 4
                && (c.pos.2 as i64 - origin.2 as i64)
                    .abs() <= 4
            }), "origin {origin:?}: {out:?}");
            let mut expect = LegacyRandom::new(5);
            let _ = expect.next_int_bound(12);
            let _ = expect.next_float();
            let _ = expect.next_int_bound(4);
            assert_eq!(rng.next_long(),
                       expect.next_long(),
                       "origin {origin:?}");
        }
    }

    #[test]
    fn mixed_edge_rejected_before_probability_no_rng() {
        // An in-bound axis must not mask an out-of-bound
        // one (the single-axis pins above cannot catch
        // an any/all mix-up), and the edge gate precedes
        // probability validation: bad origin + invalid
        // probability is the edge error, with no block/
        // surface read and no body RNG draw.
        for origin in [
            (LO, HI + 1, HI),
            (HI + 1, LO, LO),
            (LO, LO, LO - 1),
            (i32::MAX, 64, i32::MIN),
        ] {
            for probability in [f32::NAN, -1.0, 2.0] {
                let mut rng = LegacyRandom::new(5);
                let mut expect = rng.clone();
                let err = horizon_bamboo_place(
                    probability,
                    origin,
                    &mut rng,
                    |_, _, _| -> Option<&'static str> {
                        panic!("body read block")
                    },
                    |_, _| -> i32 {
                        panic!("body read surface")
                    },
                )
                .expect_err("mixed edge origin rejected");
                assert!(
                    err.contains(
                        "within 4096 of an i32 extreme"),
                    "origin {origin:?} prob                      {probability}: {err}");
                assert!(
                    !err.contains(
                        "invalid bamboo probability"),
                    "origin {origin:?} prob                      {probability}: {err}");
                assert_eq!(
                    rng.next_long(),
                    expect.next_long(),
                    "origin {origin:?} prob                      {probability} drew RNG");
            }
        }
    }
    #[test]
    fn origin_edge_error_exact_and_single_owner_delegation() {
        // Exactness arm the contains-pins above
        // cannot see: the error text verbatim
        // (origin echoed, margin, no prefix or
        // suffix drift), just-inside origins
        // accepted, the body surfacing the gate
        // error unwrapped, and the delegation
        // staying single-owner -- a local bound
        // re-spelled in the wrapper, a second
        // delegation, or the gate call moving
        // after probability validation would
        // pass every behavioural pin above on
        // today's values. Needles concat!-split
        // so this test's own source cannot
        // satisfy a count.
        for origin in [
            (LO - 1, 64, 8), (HI + 1, 64, 8),
            (8, LO - 1, 8), (8, HI + 1, 8),
            (8, 64, LO - 1), (8, 64, HI + 1),
            (i32::MIN, i32::MAX, LO - 1),
        ] {
            assert_eq!(
                bamboo_origin_edge_ok(origin),
                Err(format!(
                    "feature origin {origin:?} \
                     within 4096 of an i32 extreme")),
                "origin {origin:?}");
        }
        for origin in [
            (LO + 1, HI - 1, LO + 1),
            (HI - 1, LO + 1, HI - 1),
        ] {
            assert_eq!(
                bamboo_origin_edge_ok(origin),
                Ok(()),
                "origin {origin:?}");
        }
        // Through the body, unwrapped and ahead
        // of probability validation, no reads,
        // no RNG draw.
        let mut rng = LegacyRandom::new(5);
        let mut expect = rng.clone();
        let err = horizon_bamboo_place(
            f32::NAN, (HI + 1, 64, 8), &mut rng,
            |_, _, _| -> Option<&'static str> {
                panic!("body read block")
            },
            |_, _| -> i32 {
                panic!("body read surface")
            },
        )
        .expect_err("edge origin rejected");
        assert_eq!(
            err,
            format!(
                "feature origin {:?} within 4096 \
                 of an i32 extreme",
                (HI + 1, 64, 8)));
        assert_eq!(rng.next_long(), expect.next_long());
        // Single owner: the wrapper delegates
        // exactly once and re-spells no bound;
        // the body calls the gate exactly once,
        // before probability and feature decode.
        let own = include_str!("bamboo.rs");
        let n = |s: &str, needle: &str| {
            s.matches(needle).count()
        };
        let slice = |start: &str, end: &str| {
            let a = own.find(start).unwrap();
            let b = own[a..].find(end).unwrap() + a;
            &own[a..b]
        };
        let wrapper = slice(
            concat!("fn bamboo_origin_", "edge_ok("),
            concat!("pub(crate) fn horizon_bamboo_",
                    "place("),
        );
        let delegate = concat!(
            "crate::features::validate_",
            "feature_origin(origin)");
        assert_eq!(n(wrapper, delegate), 1);
        assert_eq!(n(own, delegate), 1);
        for bound in ["4096", "i32::MIN", "i32::MAX"] {
            assert_eq!(n(wrapper, bound), 0,
                       "wrapper re-spells {bound}");
        }
        let body = slice(
            concat!("pub(crate) fn horizon_bamboo_",
                    "place("),
            concat!("/// Origin-edge ", "pins"),
        );
        let gate = concat!(
            "bamboo_origin_edge_ok", "(origin)?;");
        assert_eq!(n(body, gate), 1);
        assert_eq!(n(own, gate), 1);
        let gate_at = body.find(gate).unwrap();
        for later in [
            concat!("invalid bamboo ", "probability"),
            concat!("horizon_bamboo_", "feature("),
        ] {
            assert!(gate_at < body.find(later).unwrap(),
                    "gate after {later}");
        }
    }
}

/// Empty-footprint disc: probability 1.0 over ground
/// bamboo survives on but podzol cannot replace.
/// Horizon's copied body draws height -> float ->
/// radius before scanning the disc, so an empty disc
/// still consumes the radius draw, and the stalk
/// crosses verbatim: it is cell-for-cell the sparse
/// (probability 0.0) stalk from the same seed, only
/// the stream position differs.
#[cfg(all(test, feature = "g1-tests"))]
mod podzol_empty_footprint_tests {
    use super::*;
    use crate::features::LegacyRandom;

    #[test]
    fn empty_disc_footprint_still_draws_radius() {
        let sand = |_x: i32, y: i32, _z: i32| {
            if y <= 63 {
                Some("suspicious_sand")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            1.0, (8, 64, 8), &mut rng, sand, |_, _| 64)
            .expect("bamboo places on suspicious sand");
        assert!(out.placed);
        assert!(out.cells.iter()
            .all(|c| c.name == "minecraft:bamboo"),
            "{out:?}");
        // Same stalk, same write order, as the sparse
        // arm from the same seed (height draw only):
        // the empty disc adds and removes nothing.
        let mut sparse_rng = LegacyRandom::new(5);
        let sparse = horizon_bamboo_place(
            0.0, (8, 64, 8), &mut sparse_rng, sand,
            |_, _| 64)
            .expect("sparse bamboo places");
        assert_eq!(out, sparse);
        // Stream: height + float + radius, even though
        // no disc cell was replaceable.
        let mut expect = LegacyRandom::new(5);
        let height = expect.next_int_bound(12).expect("positive bound") + 5;
        assert_eq!(out.cells.len(), (height + 3) as usize);
        assert!(expect.next_float() < 1.0);
        let _ = expect.next_int_bound(4);
        let actual_next = rng.next_long();
        assert_eq!(actual_next, expect.next_long());
        // Discriminates: skipping the radius draw for
        // an empty footprint would land elsewhere.
        let mut no_radius = LegacyRandom::new(5);
        let _ = no_radius.next_int_bound(12);
        let _ = no_radius.next_float();
        assert_ne!(actual_next, no_radius.next_long());
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod tests {
    use super::*;
    use crate::features::LegacyRandom;

    fn ground(_x: i32, y: i32, _z: i32) -> Option<&'static str> {
        if y == 63 {
            Some("grass_block")
        } else if y < 63 {
            Some("dirt")
        } else {
            None
        }
    }

    fn final_at<'a>(
        outcome: &'a BambooOutcome,
        pos: (i32, i32, i32),
    ) -> Option<&'a BambooCell> {
        outcome.cells.iter().rev().find(|c| c.pos == pos)
    }

    fn state<'a>(cell: &'a BambooCell, key: &str)
        -> Option<&'a StateValue>
    {
        cell.bedrock_states.iter()
            .find(|(k, _)| k == key).map(|(_, v)| v)
    }

    #[test]
    fn sparse_forks_do_not_inherit_phantom_float() {
        // The phantom podzol float belongs to the sparse
        // placement on the parent stream only: forked
        // and positional-minted streams are fresh
        // Horizon streams, so their first float must be
        // the real draw (never the answered 1.0), and
        // forking must not consume the parent's phantom
        // either — the copied body still draws its
        // comparison on the parent afterwards. Only
        // set_seed dropping the phantom was pinned
        // before; a fork inheriting or eating it would
        // shift every later draw on one of the streams.
        use horizon_core::random::{
            PositionalRandom as _, RandomSource as _,
        };
        let mut inner = LegacyRandom::new(5);
        let mut sparse = SparseBambooRandom {
            inner: SparseBambooInner::Borrowed(&mut inner),
            podzol_float_pending: true,
        };
        let mut mirror = LegacyRandom::new(5);

        let mut child = sparse.fork();
        let mut mirror_child = mirror.fork();
        assert_eq!(
            child.next_float().to_bits(),
            mirror_child.next_float().to_bits());
        assert_eq!(child.next_long(), mirror_child.next_long());

        let positional = sparse.fork_positional();
        let mirror_positional = mirror.fork_positional();
        let mut seeded = positional.from_seed(42);
        let mut mirror_seeded =
            mirror_positional.from_seed(42);
        assert_eq!(
            seeded.next_float().to_bits(),
            mirror_seeded.next_float().to_bits());
        let mut at = positional.at(
            horizon_core::position::BlockPos::new(8, 64, 8));
        let mut mirror_at = mirror_positional.at(
            horizon_core::position::BlockPos::new(8, 64, 8));
        assert_eq!(
            at.next_float().to_bits(),
            mirror_at.next_float().to_bits());
        let mut hashed = positional.from_hash_of("bamboo");
        let mut mirror_hashed =
            mirror_positional.from_hash_of("bamboo");
        assert_eq!(
            hashed.next_float().to_bits(),
            mirror_hashed.next_float().to_bits());

        // Parent phantom intact after all the forking,
        // then the parent stream resumes exactly where
        // the plain mirror stream is.
        assert_eq!(sparse.next_float(), 1.0);
        assert_eq!(sparse.next_long(), mirror.next_long());
        assert_eq!(
            sparse.next_float().to_bits(),
            mirror.next_float().to_bits());
    }

    #[test]
    fn stalk_caps_and_podzol_disc() {
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            1.0, (8, 64, 8), &mut rng, ground, |_, _| 64)
            .expect("bamboo places");
        assert!(out.placed);
        let bamboo: Vec<_> = out.cells.iter()
            .filter(|c| c.name == "minecraft:bamboo").collect();
        // Height 5..=16 trunk writes + 3 cap overwrites.
        assert!(bamboo.len() >= 8, "{out:?}");
        assert!(bamboo.iter().all(|c| c.pos.0 == 8
            && c.pos.2 == 8 && c.pos.1 >= 64));
        // Probability 1: podzol disc replaces surface grass
        // at y=63, never air or sub-surface dirt.
        let podzol: Vec<_> = out.cells.iter()
            .filter(|c| c.name == "minecraft:podzol").collect();
        assert!(!podzol.is_empty(), "{out:?}");
        assert!(podzol.iter().all(|c| c.pos.1 == 63
            && (c.pos.0 - 8).abs() <= 4
            && (c.pos.2 - 8).abs() <= 4));
        // Topmost final cell is the large/stage-1 cap:
        // thick, large leaves, age_bit (stage) 1.
        let top_y = bamboo.iter().map(|c| c.pos.1).max().unwrap();
        let top = final_at(&out, (8, top_y, 8)).unwrap();
        assert_eq!(state(top, "bamboo_leaf_size"),
                   Some(&StateValue::Str("large_leaves".into())));
        assert_eq!(state(top, "bamboo_stalk_thickness"),
                   Some(&StateValue::Str("thick".into())));
        assert_eq!(state(top, "age_bit"),
                   Some(&StateValue::Int(1)));
        // Below it: large/stage-0, then small/stage-0 caps.
        // All three caps are Java age 1, so both lower caps
        // pin the thick + age_bit 0 combination in situ:
        // thickness follows age alone, never stage/age_bit.
        let mid = final_at(&out, (8, top_y - 1, 8)).unwrap();
        assert_eq!(state(mid, "bamboo_leaf_size"),
                   Some(&StateValue::Str("large_leaves".into())));
        assert_eq!(state(mid, "bamboo_stalk_thickness"),
                   Some(&StateValue::Str("thick".into())));
        assert_eq!(state(mid, "age_bit"),
                   Some(&StateValue::Int(0)));
        let low = final_at(&out, (8, top_y - 2, 8)).unwrap();
        assert_eq!(state(low, "bamboo_leaf_size"),
                   Some(&StateValue::Str("small_leaves".into())));
        assert_eq!(state(low, "bamboo_stalk_thickness"),
                   Some(&StateValue::Str("thick".into())));
        assert_eq!(state(low, "age_bit"),
                   Some(&StateValue::Int(0)));
        // Trunk below the caps: thick, no leaves.
        if top_y - 3 >= 64 {
            let trunk = final_at(&out, (8, top_y - 3, 8)).unwrap();
            assert_eq!(state(trunk, "bamboo_leaf_size"),
                       Some(&StateValue::Str("no_leaves".into())));
        }
    }

    #[test]
    fn podzol_writes_precede_bamboo_horizon_order() {
        // Horizon's order: the podzol disc is attempted
        // before the trunk is stamped, so every podzol
        // cell precedes every bamboo cell; the RNG
        // stream is Horizon's unchanged height + float
        // + radius draws (probability 1.0 here).
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            1.0, (8, 64, 8), &mut rng, ground, |_, _| 64)
            .expect("bamboo places");
        let last_podzol = out.cells.iter().rposition(|c| {
            c.name == "minecraft:podzol"
        }).expect("podzol written");
        let first_bamboo = out.cells.iter().position(|c| {
            c.name == "minecraft:bamboo"
        }).expect("stalk written");
        assert!(last_podzol < first_bamboo, "{out:?}");
        let mut expect = LegacyRandom::new(5);
        let _ = expect.next_int_bound(12);
        let _ = expect.next_float();
        let _ = expect.next_int_bound(4);
        assert_eq!(rng.next_long(), expect.next_long());
        // A stalk truncated below cap height is still a
        // placed Horizon attempt, so its podzol stays
        // (before the bamboo).
        let ceiling = |_x: i32, y: i32, _z: i32| {
            if y == 63 {
                Some("grass_block")
            } else if y < 63 || y == 66 {
                Some("stone")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            1.0, (8, 64, 8), &mut rng, ceiling, |_, _| 64)
            .expect("truncated bamboo places");
        assert!(out.placed);
        let bamboo_ys: Vec<i32> = out.cells.iter()
            .filter(|c| c.name == "minecraft:bamboo")
            .map(|c| c.pos.1).collect();
        assert_eq!(bamboo_ys, vec![64, 65]);
        assert!(out.cells.iter()
            .any(|c| c.name == "minecraft:podzol"),
            "{out:?}");
        assert_eq!(
            out.cells.first().map(|c| c.name),
            Some("minecraft:podzol"));
        assert_eq!(
            out.cells.last().map(|c| c.name),
            Some("minecraft:bamboo"));
    }

    #[test]
    fn zero_probability_writes_no_podzol() {
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            0.0, (8, 64, 8), &mut rng, ground, |_, _| 64)
            .expect("bamboo places");
        assert!(out.placed);
        assert!(out.cells.iter()
            .all(|c| c.name == "minecraft:bamboo"));
        assert!(out.cells.len() >= 8, "{out:?}");
    }

    #[test]
    fn podzol_probability_boundary_is_strict_less_than() {
        // Horizon's gate is `next_float() < probability`
        // (strict), but the neighbouring tests only pin
        // probabilities 0.0 and 1.0, where `<` and `<=`
        // agree. Probe seed 5's actual float after the
        // height draw, then place at exactly that float
        // and one ULP above it: equality must write no
        // podzol and draw no radius, while one ULP above
        // must write the disc and draw the radius. The
        // stalk itself is identical either way (same
        // height draw), so only the disc and the stream
        // position may differ. Exact-bits probability
        // JSON (pinned below) makes the equality arm a
        // true boundary hit, not a rounding near-miss.
        let mut probe = LegacyRandom::new(5);
        let _ = probe.next_int_bound(12);
        let draw = probe.next_float();
        assert!(draw > 0.0 && draw < 1.0, "draw {draw}");

        let mut rng = LegacyRandom::new(5);
        let equal = horizon_bamboo_place(
            draw, (8, 64, 8), &mut rng, ground, |_, _| 64)
            .expect("boundary bamboo places");
        assert!(equal.placed);
        assert!(equal.cells.iter()
            .all(|c| c.name == "minecraft:bamboo"),
            "{equal:?}");
        let mut expect_equal = probe.clone();
        let equal_next = rng.next_long();
        assert_eq!(equal_next, expect_equal.next_long());
        // Discriminates for this seed: had equality
        // taken the disc arm, the radius draw would
        // have shifted the shared stream.
        let mut with_radius = probe.clone();
        let _ = with_radius.next_int_bound(4);
        assert_ne!(equal_next, with_radius.next_long());

        let above = f32::from_bits(draw.to_bits() + 1);
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            above, (8, 64, 8), &mut rng, ground, |_, _| 64)
            .expect("above-boundary bamboo places");
        assert!(out.placed);
        assert_eq!(
            out.cells.first().map(|c| c.name),
            Some("minecraft:podzol"), "{out:?}");
        let bamboo: Vec<_> = out.cells.iter()
            .filter(|c| c.name == "minecraft:bamboo")
            .cloned().collect();
        assert_eq!(bamboo, equal.cells);
        let mut expect_above = probe;
        let _ = expect_above.next_int_bound(4);
        assert_eq!(rng.next_long(), expect_above.next_long());
    }

    #[test]
    fn podzol_disc_and_stalk_geometry_exact_across_seeds() {
        // Exact Horizon geometry, not just bounds: the
        // podzol set is the disc dx*dx + dz*dz <= r*r
        // (r = radius draw + 1) written x-ascending,
        // then z-ascending, at the surface cell; the
        // stalk writes height trunk cells upward, then
        // the three caps downward from one cell above
        // the trunk top. Seeds -8..=24 cover every
        // height 5..=16 and radius 1..=4, so an
        // off-by-one in either draw, a square instead
        // of a disc, or caps starting at the trunk
        // top instead of above it all fail here.
        let mut heights = Vec::new();
        let mut radii = Vec::new();
        for seed in -8i64..=24 {
            let mut rng = LegacyRandom::new(seed);
            let out = horizon_bamboo_place(
                1.0, (8, 64, 8), &mut rng, ground,
                |_, _| 64)
                .expect("bamboo places");
            assert!(out.placed, "seed {seed}");

            let mut expect = LegacyRandom::new(seed);
            let height = expect.next_int_bound(12).expect("positive bound") + 5;
            assert!(expect.next_float() < 1.0,
                    "seed {seed}");
            let radius = expect.next_int_bound(4).expect("positive bound") + 1;
            heights.push(height);
            radii.push(radius);

            let mut want_podzol = Vec::new();
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    if dx * dx + dz * dz
                        <= radius * radius
                    {
                        want_podzol.push(
                            (8 + dx, 63, 8 + dz));
                    }
                }
            }
            let got_podzol: Vec<_> = out.cells.iter()
                .filter(|c| c.name == "minecraft:podzol")
                .map(|c| c.pos).collect();
            assert_eq!(got_podzol, want_podzol,
                       "seed {seed} radius {radius}");

            let want_ys: Vec<i32> = (0..height)
                .map(|i| 64 + i)
                .chain([64 + height, 63 + height,
                        62 + height])
                .collect();
            let bamboo: Vec<_> = out.cells.iter()
                .filter(|c| c.name == "minecraft:bamboo")
                .collect();
            assert!(bamboo.iter().all(|c| c.pos.0 == 8
                && c.pos.2 == 8), "seed {seed}");
            assert_eq!(
                bamboo.iter().map(|c| c.pos.1)
                    .collect::<Vec<_>>(),
                want_ys, "seed {seed} height {height}");
            // Nothing else is written, and the stream
            // advanced by exactly height+float+radius.
            assert_eq!(out.cells.len(),
                       want_podzol.len() + want_ys.len(),
                       "seed {seed}");
            assert_eq!(rng.next_long(),
                       expect.next_long(), "seed {seed}");
        }
        heights.sort_unstable();
        heights.dedup();
        assert_eq!(heights, (5..=16).collect::<Vec<_>>());
        radii.sort_unstable();
        radii.dedup();
        assert_eq!(radii, vec![1, 2, 3, 4]);
    }

    #[test]
    fn stalk_height_cap_literal_extremes_both_arms() {
        // Literal height-cap pin, independent of the
        // recomputed geometry above, and swept on the
        // sparse arm too (probability 0.0 was only
        // single-seed before): the height draw is
        // first on both arms, so the same seed must
        // write the identical stalk (positions and
        // states; only podzol differs) with trunk
        // height 5..=16 and the top cap one cell
        // above the trunk top. At origin y=64 that
        // is a literal final top of 69..=80, 6..=17
        // distinct final cells, and 8..=19 bamboo
        // writes (trunk + 3 caps). A bound-13 draw,
        // a +6 base, a cap starting at the trunk
        // top, or a sparse-only height clamp all
        // break a literal bound here even if a
        // recomputed expectation were edited to
        // match them.
        let mut heights = Vec::new();
        let mut tops = Vec::new();
        for seed in -8i64..=24 {
            let mut probe = LegacyRandom::new(seed);
            let height = probe.next_int_bound(12).expect("positive bound") + 5;
            heights.push(height);
            let mut arms = Vec::new();
            for probability in [0.0, 1.0] {
                let mut rng = LegacyRandom::new(seed);
                let out = horizon_bamboo_place(
                    probability, (8, 64, 8), &mut rng,
                    ground, |_, _| 64)
                    .expect("bamboo places");
                assert!(out.placed,
                        "seed {seed} \
                         probability {probability}");
                let bamboo: Vec<_> = out.cells.iter()
                    .filter(|c| {
                        c.name == "minecraft:bamboo"
                    })
                    .collect();
                assert_eq!(
                    bamboo.len(),
                    (height + 3) as usize,
                    "seed {seed} \
                     probability {probability}");
                assert!((8usize..=19)
                            .contains(&bamboo.len()),
                        "seed {seed} \
                         probability {probability} \
                         writes {}", bamboo.len());
                let mut ys: Vec<i32> = bamboo.iter()
                    .map(|c| c.pos.1).collect();
                let top = *ys.iter().max().unwrap();
                assert_eq!(top, 64 + height,
                           "seed {seed} \
                            probability {probability}");
                assert!((69..=80).contains(&top),
                        "seed {seed} \
                         probability {probability} \
                         top {top}");
                assert_eq!(*ys.iter().min().unwrap(),
                           64,
                           "seed {seed} \
                            probability {probability}");
                ys.sort_unstable();
                ys.dedup();
                assert_eq!(
                    ys,
                    (64..=64 + height)
                        .collect::<Vec<_>>(),
                    "seed {seed} \
                     probability {probability}");
                assert!((6usize..=17).contains(&ys.len()),
                        "seed {seed} \
                         probability {probability} \
                         distinct {}", ys.len());
                tops.push(top);
                arms.push(
                    bamboo.iter()
                        .map(|c| {
                            (c.pos,
                             c.bedrock_states.clone())
                        })
                        .collect::<Vec<_>>());
            }
            assert_eq!(arms[0], arms[1],
                       "seed {seed} sparse/dense \
                        stalk differs");
        }
        heights.sort_unstable();
        heights.dedup();
        assert_eq!(heights, (5..=16).collect::<Vec<_>>());
        tops.sort_unstable();
        tops.dedup();
        assert_eq!(tops, (69..=80).collect::<Vec<_>>());
    }

    #[test]
    fn stalk_height_cap16_first_air_surface_conversion() {
        // Cap-16 x first-air conversion, composed:
        // the height-cap pin above fixes origin and
        // surface at 64, and the surface pins below
        // never draw the maximum height, so neither
        // catches an off-by-one that only shows when
        // a 16-trunk grows from a converted origin
        // (cap at first_air + 15 from a surface-block
        // origin, or + 17 from a double conversion).
        // For shore/land/high column tops the attempt
        // heightmap and the podzol surface are the
        // same first-air y (top + 1, literal below);
        // growing the height-16 seed from it on both
        // arms must write trunk first_air..=+15 then
        // caps +16/+15/+14 in that order, land the
        // dense podzol disc on the surface block
        // (top, never first_air), write no sparse
        // podzol, and draw height only (sparse) or
        // height -> float -> radius (dense).
        let seed = (-8i64..=24)
            .find(|&seed| {
                let mut probe = LegacyRandom::new(seed);
                probe.next_int_bound(12).expect("positive bound") + 5 == 16
            })
            .expect("a height-16 seed in -8..=24");
        for (top, first_air) in
            [(62, 63), (63, 64), (100, 101)]
        {
            assert_eq!(
                bamboo_heightmap_readings(
                    top, BAMBOO_HEIGHTMAP_POLICY).map(|r| r.attempt_heightmap),
                Some(first_air), "top {top}");
            assert_eq!(bamboo_heightmap_readings(
                top, BAMBOO_HEIGHTMAP_POLICY)
                .map(|r| r.podzol_surface_y),
                       Some(first_air), "top {top}");
            for probability in [0.0, 1.0] {
                let terrain =
                    move |_x: i32, y: i32, _z: i32| {
                        if y == top {
                            Some("grass_block")
                        } else if y < top {
                            Some("dirt")
                        } else {
                            None
                        }
                    };
                let mut rng = LegacyRandom::new(seed);
                let out = horizon_bamboo_place(
                    probability, (8, first_air, 8),
                    &mut rng, terrain,
                    |_, _| first_air)
                    .expect("bamboo places");
                assert!(out.placed,
                        "top {top}                          probability {probability}");
                let bamboo: Vec<_> = out.cells.iter()
                    .filter(|c| {
                        c.name == "minecraft:bamboo"
                    })
                    .collect();
                assert_eq!(bamboo.len(), 19,
                           "top {top}                             probability {probability}");
                assert!(bamboo.iter().all(|c| {
                    c.pos.0 == 8 && c.pos.2 == 8
                }), "top {top}                      probability {probability}");
                let mut want_ys: Vec<i32> =
                    (first_air..first_air + 16).collect();
                want_ys.extend([
                    first_air + 16,
                    first_air + 15,
                    first_air + 14,
                ]);
                assert_eq!(
                    bamboo.iter().map(|c| c.pos.1)
                        .collect::<Vec<_>>(),
                    want_ys,
                    "top {top}                      probability {probability}");
                assert_eq!(
                    bamboo.iter().map(|c| c.pos.1).max(),
                    Some(first_air + 16),
                    "top {top}                      probability {probability}");
                for (y, leaf_size, age_bit) in [
                    (first_air + 16, "large_leaves", 1),
                    (first_air + 15, "large_leaves", 0),
                    (first_air + 14, "small_leaves", 0),
                    (first_air, "no_leaves", 0),
                ] {
                    let cell =
                        final_at(&out, (8, y, 8)).unwrap();
                    assert_eq!(cell.name,
                               "minecraft:bamboo",
                               "top {top} y {y}");
                    assert_eq!(
                        state(cell, "bamboo_leaf_size"),
                        Some(&StateValue::Str(
                            leaf_size.into())),
                        "top {top} y {y}");
                    assert_eq!(
                        state(cell, "age_bit"),
                        Some(&StateValue::Int(age_bit)),
                        "top {top} y {y}");
                    assert_eq!(
                        state(cell,
                              "bamboo_stalk_thickness"),
                        Some(&StateValue::Str(
                            "thick".into())),
                        "top {top} y {y}");
                }
                let podzol: Vec<_> = out.cells.iter()
                    .filter(|c| {
                        c.name == "minecraft:podzol"
                    })
                    .map(|c| c.pos)
                    .collect();
                if probability == 0.0 {
                    assert!(podzol.is_empty(),
                            "top {top}: {podzol:?}");
                } else {
                    assert!(!podzol.is_empty(),
                            "top {top}");
                    assert!(podzol.iter()
                                .all(|pos| pos.1 == top),
                            "top {top}: {podzol:?}");
                    assert!(podzol.contains(&(8, top, 8)),
                            "top {top}: {podzol:?}");
                }
                let mut expect = LegacyRandom::new(seed);
                assert_eq!(expect.next_int_bound(12).expect("positive bound") + 5,
                           16, "top {top}");
                if probability > 0.0 {
                    assert!(expect.next_float() < 1.0,
                            "top {top}");
                    let _ = expect.next_int_bound(4);
                }
                assert_eq!(rng.next_long(),
                           expect.next_long(),
                           "top {top}                             probability {probability}");
            }
        }
    }

    #[test]
    fn stalk_height_cap16_submerged_first_air_no_stalk() {
        // Composed cap-16 x submerged conversion: the
        // cap-16 pin above uses only dry tops where
        // attempt heightmap == podzol surface, and
        // the submerged pin uses a non-maximum seed
        // on the dense arm only. On a top-50 column
        // (water 51..=62) the readings diverge --
        // attempt 51 (in water) vs sea-floored
        // first-air 63 (air over water) -- and
        // neither origin may grow the height-16
        // stalk: no trunk, no caps at origin + 16
        // (67 / 79), no podzol at 50 or 62, on
        // either arm, and the height draw stays
        // unconsumed so the next attempt still
        // draws 16. A conversion that floored the
        // origin AND treated water as support, or
        // stamped caps from the surface reading
        // alone, fails here.
        let seed = (-8i64..=24)
            .find(|&seed| {
                let mut probe = LegacyRandom::new(seed);
                probe.next_int_bound(12).expect("positive bound") + 5 == 16
            })
            .expect("a height-16 seed in -8..=24");
        assert_eq!(
            bamboo_heightmap_readings(
                50, BAMBOO_HEIGHTMAP_POLICY).map(|r| r.attempt_heightmap),
            Some(51));
        assert_eq!(
            bamboo_heightmap_readings(
                50, BambooHeightmapPolicy::SeaFlooredBoth).map(|r| r.attempt_heightmap),
            Some(63));
        assert_eq!(bamboo_heightmap_readings(
            50, BAMBOO_HEIGHTMAP_POLICY)
            .map(|r| r.podzol_surface_y), Some(63));
        let submerged = |_x: i32, y: i32, _z: i32| {
            if y <= 50 {
                Some("dirt")
            } else if y < 63 {
                Some("water")
            } else {
                None
            }
        };
        for (origin_y, want_placed) in
            [(51, false), (63, true)]
        {
            for probability in [0.0, 1.0] {
                let mut rng = LegacyRandom::new(seed);
                let out = horizon_bamboo_place(
                    probability, (8, origin_y, 8),
                    &mut rng, submerged, |_, _| 63)
                    .expect("placement answers");
                assert_eq!(out.placed, want_placed,
                           "origin {origin_y} probability {probability}");
                assert!(out.cells.is_empty(),
                        "origin {origin_y} probability {probability}: {out:?}");
                for y in [50, 62, origin_y + 14,
                          origin_y + 15, origin_y + 16] {
                    assert!(final_at(&out, (8, y, 8))
                                .is_none(),
                            "origin {origin_y} y {y}");
                }
                // Stream untouched: identical to a
                // fresh stream, whose first draw is
                // still the height-16 cap draw.
                let mut fresh = LegacyRandom::new(seed);
                assert_eq!(rng.next_long(),
                           fresh.next_long(),
                           "origin {origin_y} probability {probability} drew RNG");
                let mut probe = LegacyRandom::new(seed);
                assert_eq!(probe.next_int_bound(12).expect("positive bound") + 5,
                           16);
            }
        }
    }

    #[test]
    fn stalk_height_cap16_submerged_depth_sweep_no_stalk(
    ) {
        // Depth sweep for the submerged cap pin
        // above, which fixes only top 50: the
        // shallowest submerged top 61 (one water
        // cell at 62, divergence 62 vs 63) and a
        // deep top 0 (divergence 1 vs 63) must
        // behave the same at both divergent
        // origins -- in-water attempt origin
        // rejected at the air gate (`placed`
        // false), sea-floored origin 63 rejected
        // by survival over water (`placed` true)
        // -- with no height-16 stalk, no caps at
        // origin + 14..=+16, no podzol on the
        // column top or the water target 62, on
        // either probability arm, and the RNG
        // stream untouched so the next draw is
        // still the height-16 cap draw. Top 62
        // is the boundary: readings agree at 63
        // and divergence is `None`, so the sweep
        // stops exactly at submergence.
        let seed = (-8i64..=24)
            .find(|&seed| {
                let mut probe = LegacyRandom::new(seed);
                probe.next_int_bound(12).expect("positive bound") + 5 == 16
            })
            .expect("a height-16 seed in -8..=24");
        assert_eq!(bamboo_heightmap_readings(62, BAMBOO_HEIGHTMAP_POLICY).and_then(|r| (r.attempt_heightmap != r.podzol_surface_y).then_some((r.attempt_heightmap, r.podzol_surface_y))),
                   None);
        for top in [61, 0] {
            assert_eq!(
                bamboo_heightmap_readings(top, BAMBOO_HEIGHTMAP_POLICY).and_then(|r| (r.attempt_heightmap != r.podzol_surface_y).then_some((r.attempt_heightmap, r.podzol_surface_y))),
                Some((top + 1, 63)), "top {top}");
            assert_eq!(
                bamboo_heightmap_readings(
                    top, BAMBOO_HEIGHTMAP_POLICY).map(|r| r.attempt_heightmap),
                Some(top + 1), "top {top}");
            assert_eq!(
                bamboo_heightmap_readings(
                    top,
                    BambooHeightmapPolicy::SeaFlooredBoth).map(|r| r.attempt_heightmap),
                Some(63), "top {top}");
            assert_eq!(bamboo_heightmap_readings(
                top, BAMBOO_HEIGHTMAP_POLICY)
                .map(|r| r.podzol_surface_y),
                       Some(63), "top {top}");
            let submerged =
                move |_x: i32, y: i32, _z: i32| {
                    if y <= top {
                        Some("dirt")
                    } else if y < 63 {
                        Some("water")
                    } else {
                        None
                    }
                };
            for (origin_y, want_placed) in
                [(top + 1, false), (63, true)]
            {
                for probability in [0.0, 1.0] {
                    let mut rng =
                        LegacyRandom::new(seed);
                    let out = horizon_bamboo_place(
                        probability, (8, origin_y, 8),
                        &mut rng, submerged,
                        |_, _| 63)
                        .expect("placement answers");
                    assert_eq!(
                        out.placed, want_placed,
                        "top {top} origin {origin_y} \
                         probability {probability}");
                    assert!(
                        out.cells.is_empty(),
                        "top {top} origin {origin_y} \
                         probability {probability}: \
                         {out:?}");
                    for y in [top, 62, origin_y + 14,
                              origin_y + 15,
                              origin_y + 16] {
                        assert!(
                            final_at(&out, (8, y, 8))
                                .is_none(),
                            "top {top} origin \
                             {origin_y} y {y}");
                    }
                    let mut fresh =
                        LegacyRandom::new(seed);
                    assert_eq!(
                        rng.next_long(),
                        fresh.next_long(),
                        "top {top} origin {origin_y} \
                         probability {probability} \
                         drew RNG");
                    let mut probe =
                        LegacyRandom::new(seed);
                    assert_eq!(
                        probe.next_int_bound(12).expect("positive bound") + 5,
                        16, "top {top}");
                }
            }
        }
    }

    #[test]
    fn podzol_disc_radius_members_literal_rows() {
        // Literal shape pin, independent of the disc
        // formula recomputed above: per radius 1..=4
        // the member count is 5/13/29/49 and the row
        // widths at dx = -r..=r are exactly the rows
        // below, each row the symmetric contiguous
        // dz interval around 0. Extent is exactly r
        // on both axes (cardinal boundary cells
        // dx*dx + dz*dz == r*r are members), while
        // the just-outside cells (r, +-1)/(+-1, r)
        // and the corners (+-r, +-r) are not -- so a
        // square, a strict `< r*r` disc, an r+1 disc,
        // or a duplicated/shifted member all fail
        // even if a formula-based expectation were
        // edited to match them.
        let rows: [&[i32]; 4] = [
            &[1, 3, 1],
            &[1, 3, 5, 3, 1],
            &[1, 5, 5, 7, 5, 5, 1],
            &[1, 5, 7, 7, 9, 7, 7, 5, 1],
        ];
        let counts = [5usize, 13, 29, 49];
        let mut seen = [false; 4];
        for seed in -8i64..=24 {
            let mut probe = LegacyRandom::new(seed);
            let _ = probe.next_int_bound(12);
            assert!(probe.next_float() < 1.0,
                    "seed {seed}");
            let radius = probe.next_int_bound(4).expect("positive bound") + 1;
            seen[(radius - 1) as usize] = true;

            let mut rng = LegacyRandom::new(seed);
            let out = horizon_bamboo_place(
                1.0, (8, 64, 8), &mut rng, ground,
                |_, _| 64)
                .expect("bamboo places");
            let offsets: Vec<(i32, i32)> = out.cells
                .iter()
                .filter(|c| c.name == "minecraft:podzol")
                .map(|c| {
                    assert_eq!(c.pos.1, 63,
                               "seed {seed} {c:?}");
                    (c.pos.0 - 8, c.pos.2 - 8)
                })
                .collect();
            assert_eq!(offsets.len(),
                       counts[(radius - 1) as usize],
                       "seed {seed} radius {radius}");
            let mut deduped = offsets.clone();
            deduped.sort_unstable();
            deduped.dedup();
            assert_eq!(deduped.len(), offsets.len(),
                       "seed {seed} radius {radius} \
                        duplicate member");
            for (i, dx) in (-radius..=radius)
                .enumerate()
            {
                let dzs: Vec<i32> = offsets.iter()
                    .filter(|o| o.0 == dx)
                    .map(|o| o.1).collect();
                let half = (rows[(radius - 1) as usize]
                    [i] - 1) / 2;
                assert_eq!(dzs,
                           (-half..=half)
                               .collect::<Vec<_>>(),
                           "seed {seed} radius \
                            {radius} dx {dx}");
            }
            assert_eq!(offsets.iter().map(|o| o.0)
                           .min(), Some(-radius),
                       "seed {seed}");
            assert_eq!(offsets.iter().map(|o| o.0)
                           .max(), Some(radius),
                       "seed {seed}");
            assert_eq!(offsets.iter().map(|o| o.1)
                           .min(), Some(-radius),
                       "seed {seed}");
            assert_eq!(offsets.iter().map(|o| o.1)
                           .max(), Some(radius),
                       "seed {seed}");
            for pos in [(radius, 0), (-radius, 0),
                        (0, radius), (0, -radius)] {
                assert!(offsets.contains(&pos),
                        "seed {seed} radius {radius} \
                         missing cardinal {pos:?}");
            }
            for pos in [(radius, 1), (radius, -1),
                        (-radius, 1), (-radius, -1),
                        (1, radius), (-1, radius),
                        (1, -radius), (-1, -radius),
                        (radius, radius),
                        (radius, -radius),
                        (-radius, radius),
                        (-radius, -radius)] {
                assert!(!offsets.contains(&pos),
                        "seed {seed} radius {radius} \
                         outside member {pos:?}");
            }
        }
        assert_eq!(seen, [true; 4]);
    }

    #[test]
    fn podzol_disc_radius_counts_minus_sand_holes() {
        // Literal radius counts 5/13/29/49 are pinned
        // on all-grass ground above; the same counts
        // must lose exactly the non-replaceable
        // members inside each radius -- no more (a
        // skip that dropped its row/ring, or stopped
        // the scan at the first sand cell) and no
        // fewer (sand written over). Sand holes at
        // offsets (1, 0)/(0, -1) lie in every disc,
        // (-2, 0) joins at radius 2, (0, 3) at
        // radius 3 and (4, 0) at radius 4, so
        // 2/3/4/5 members are lost, leaving literal
        // 3/10/25/44; holes at (5, 0) and (-4, -4)
        // are outside every disc and cost nothing.
        // One seed per radius (found by replaying
        // height -> float -> radius), baseline and
        // holed runs from the same seed, so the
        // stalk and the stream must match exactly.
        let counts = [5usize, 13, 29, 49];
        let lost = [2usize, 3, 4, 5];
        let holed_counts = [3usize, 10, 25, 44];
        let holes = [(1, 0), (0, -1), (-2, 0),
                     (0, 3), (4, 0), (5, 0),
                     (-4, -4)];
        let mut seeds: [Option<(i64, i32)>; 4] =
            [None; 4];
        for seed in -128i64..=512 {
            let mut probe = LegacyRandom::new(seed);
            let height = probe.next_int_bound(12).expect("positive bound") + 5;
            assert!(probe.next_float() < 1.0,
                    "seed {seed}");
            let radius = probe.next_int_bound(4).expect("positive bound") + 1;
            let slot = &mut seeds[(radius - 1) as usize];
            if slot.is_none() {
                *slot = Some((seed, height));
            }
        }
        for (i, slot) in seeds.iter().enumerate() {
            let radius = i as i32 + 1;
            let (seed, height) = slot.expect(
                "a seed for every radius 1..=4");
            assert_eq!(counts[i] - lost[i],
                       holed_counts[i],
                       "radius {radius}");

            let mut rng = LegacyRandom::new(seed);
            let base = horizon_bamboo_place(
                1.0, (8, 64, 8), &mut rng, ground,
                |_, _| 64)
                .expect("bamboo places");
            assert!(base.placed, "seed {seed}");
            let base_podzol: Vec<_> = base.cells
                .iter()
                .filter(|c| {
                    c.name == "minecraft:podzol"
                })
                .map(|c| c.pos)
                .collect();
            assert_eq!(base_podzol.len(), counts[i],
                       "seed {seed} radius {radius}");

            let holed_ground =
                move |x: i32, y: i32, z: i32| {
                    if y == 63
                        && holes
                            .contains(&(x - 8, z - 8))
                    {
                        Some("sand")
                    } else if y == 63 {
                        Some("grass_block")
                    } else if y < 63 {
                        Some("dirt")
                    } else {
                        None
                    }
                };
            let mut holed_rng = LegacyRandom::new(seed);
            let holed = horizon_bamboo_place(
                1.0, (8, 64, 8), &mut holed_rng,
                holed_ground, |_, _| 64)
                .expect("bamboo places over holes");
            assert!(holed.placed, "seed {seed}");
            // Exactly the baseline disc minus its
            // holed members, in disc order.
            let want_podzol: Vec<_> = base_podzol
                .iter()
                .copied()
                .filter(|pos| {
                    !holes
                        .contains(&(pos.0 - 8, pos.2 - 8))
                })
                .collect();
            let got_podzol: Vec<_> = holed.cells
                .iter()
                .filter(|c| {
                    c.name == "minecraft:podzol"
                })
                .map(|c| c.pos)
                .collect();
            assert_eq!(got_podzol, want_podzol,
                       "seed {seed} radius {radius}");
            assert_eq!(got_podzol.len(),
                       holed_counts[i],
                       "seed {seed} radius {radius}");
            assert!(holed.cells.iter().all(|c| {
                !(c.pos.1 == 63
                    && holes.contains(
                        &(c.pos.0 - 8, c.pos.2 - 8)))
            }), "seed {seed} radius {radius}: {holed:?}");
            // Stalk untouched by the holes, and no
            // write beyond disc + stalk.
            let bamboo = |out: &BambooOutcome| {
                out.cells
                    .iter()
                    .filter(|c| {
                        c.name == "minecraft:bamboo"
                    })
                    .map(|c| {
                        (c.pos,
                         c.bedrock_states.clone())
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(bamboo(&holed), bamboo(&base),
                       "seed {seed} radius {radius}");
            assert_eq!(holed.cells.len(),
                       holed_counts[i]
                           + (height + 3) as usize,
                       "seed {seed} radius {radius}");
            // Both runs consumed exactly
            // height -> float -> radius.
            let mut expect = LegacyRandom::new(seed);
            assert_eq!(expect.next_int_bound(12).expect("positive bound") + 5,
                       height, "seed {seed}");
            assert!(expect.next_float() < 1.0,
                    "seed {seed}");
            assert_eq!(expect.next_int_bound(4).expect("positive bound") + 1,
                       radius, "seed {seed}");
            assert_eq!(rng.next_long(),
                       expect.clone().next_long(),
                       "seed {seed} baseline stream");
            assert_eq!(holed_rng.next_long(),
                       expect.next_long(),
                       "seed {seed} holed stream");
        }
    }

    #[test]
    fn podzol_disc_centre_sand_hole_gets_no_write() {
        // The off-centre sand holes above never cover
        // the origin column. Sand is plantable, so a
        // stalk rooted in a centre sand hole still
        // places, but sand is outside
        // `#minecraft:beneath_bamboo_podzol_replaceable`,
        // so the disc scan must leave (8, 63, 8)
        // completely unwritten -- no podzol there --
        // while every other disc member converts.
        // One seed per radius 1..=4 (height -> float
        // -> radius replay), baseline all-grass vs
        // centre-sand from the same seed: podzol is
        // exactly the baseline disc minus its centre
        // (literal 5/13/29/49 minus one), the stalk
        // is untouched, and both streams land alike.
        let counts = [5usize, 13, 29, 49];
        let mut seeds: [Option<(i64, i32)>; 4] =
            [None; 4];
        for seed in -128i64..=512 {
            let mut probe = LegacyRandom::new(seed);
            let height = probe.next_int_bound(12).expect("positive bound") + 5;
            assert!(probe.next_float() < 1.0,
                    "seed {seed}");
            let radius = probe.next_int_bound(4).expect("positive bound") + 1;
            let slot = &mut seeds[(radius - 1) as usize];
            if slot.is_none() {
                *slot = Some((seed, height));
            }
        }
        for (i, slot) in seeds.iter().enumerate() {
            let radius = i as i32 + 1;
            let (seed, height) = slot.expect(
                "a seed for every radius 1..=4");
            let mut rng = LegacyRandom::new(seed);
            let base = horizon_bamboo_place(
                1.0, (8, 64, 8), &mut rng, ground,
                |_, _| 64)
                .expect("bamboo places");
            assert!(base.placed, "seed {seed}");
            let base_podzol: Vec<_> = base.cells
                .iter()
                .filter(|c| {
                    c.name == "minecraft:podzol"
                })
                .map(|c| c.pos)
                .collect();
            assert_eq!(base_podzol.len(), counts[i],
                       "seed {seed} radius {radius}");
            // The centre really is a disc member, so
            // its absence below is the sand hole, not
            // disc geometry.
            assert!(base_podzol.contains(&(8, 63, 8)),
                    "seed {seed} radius {radius}");

            let centre_sand =
                |x: i32, y: i32, z: i32| {
                    if (x, y, z) == (8, 63, 8) {
                        Some("sand")
                    } else {
                        ground(x, y, z)
                    }
                };
            let mut holed_rng = LegacyRandom::new(seed);
            let holed = horizon_bamboo_place(
                1.0, (8, 64, 8), &mut holed_rng,
                centre_sand, |_, _| 64)
                .expect("bamboo places on sand");
            assert!(holed.placed, "seed {seed}");
            // No write of any kind at the sand hole.
            assert!(holed.cells.iter()
                .all(|c| c.pos != (8, 63, 8)),
                "seed {seed} radius {radius}: {holed:?}");
            let want_podzol: Vec<_> = base_podzol
                .iter()
                .copied()
                .filter(|pos| *pos != (8, 63, 8))
                .collect();
            let got_podzol: Vec<_> = holed.cells
                .iter()
                .filter(|c| {
                    c.name == "minecraft:podzol"
                })
                .map(|c| c.pos)
                .collect();
            assert_eq!(got_podzol, want_podzol,
                       "seed {seed} radius {radius}");
            assert_eq!(got_podzol.len(), counts[i] - 1,
                       "seed {seed} radius {radius}");
            // Stalk untouched, no extra writes, and
            // the stream consumed height -> float ->
            // radius exactly as the baseline did.
            let bamboo = |out: &BambooOutcome| {
                out.cells
                    .iter()
                    .filter(|c| {
                        c.name == "minecraft:bamboo"
                    })
                    .map(|c| {
                        (c.pos,
                         c.bedrock_states.clone())
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(bamboo(&holed), bamboo(&base),
                       "seed {seed} radius {radius}");
            assert_eq!(holed.cells.len(),
                       counts[i] - 1
                           + (height + 3) as usize,
                       "seed {seed} radius {radius}");
            // No write at the centre survives the
            // last-write-wins merge either, and the
            // merge loses nothing else: final cells
            // are exactly the baseline finals minus
            // the centre, verbatim (names, states,
            // sorted order), so the stamp path can
            // neither resurrect the sand hole nor
            // drop/rewrite a surviving disc or stalk
            // cell while merging around it.
            let want_final: Vec<_> = base
                .final_cells()
                .into_iter()
                .filter(|c| c.pos != (8, 63, 8))
                .collect();
            assert_eq!(holed.final_cells(), want_final,
                       "seed {seed} radius {radius}");
            // Same pin through the stamp partition,
            // at origins putting the centre in-chunk
            // ((0, 0), (8, 8)) and in spill ((16, 0),
            // (0, 16), (-16, -16)): both partitions
            // are exactly the baseline partitions
            // minus the centre, total still equals
            // the final-cell count, and spill_cells
            // agrees -- a merge that re-added the
            // hole to either half, or dropped a
            // neighbour to hide it, fails here.
            for (ox, oz) in [(0, 0), (8, 8), (16, 0),
                             (0, 16), (-16, -16)] {
                let base_report =
                    base.stamp_report(ox, oz);
                let want_in: Vec<_> = base_report
                    .in_chunk
                    .into_iter()
                    .filter(|c| c.pos != (8, 63, 8))
                    .collect();
                let want_spill: Vec<_> = base_report
                    .spill
                    .into_iter()
                    .filter(|c| c.pos != (8, 63, 8))
                    .collect();
                let report =
                    holed.stamp_report(ox, oz);
                assert_eq!(report.in_chunk, want_in,
                           "seed {seed} radius {radius} \
                            origin ({ox}, {oz}) in_chunk");
                assert_eq!(report.spill, want_spill,
                           "seed {seed} radius {radius} \
                            origin ({ox}, {oz}) spill");
                assert_eq!(report.total(),
                           want_final.len(),
                           "seed {seed} radius {radius} \
                            origin ({ox}, {oz}) total");
                assert_eq!(holed.spill_cells(ox, oz),
                           want_spill,
                           "seed {seed} radius {radius} \
                            origin ({ox}, {oz}) spill_cells");
            }
            // RNG identical, exactly: both runs land
            // on the height -> float -> radius replay
            // (not merely on each other, so a phantom
            // draw shared by both would fail), and
            // stay identical over the next draws, so
            // the skipped centre costs no stream.
            let mut expect = LegacyRandom::new(seed);
            assert_eq!(expect.next_int_bound(12).expect("positive bound") + 5,
                       height, "seed {seed}");
            assert!(expect.next_float() < 1.0,
                    "seed {seed}");
            assert_eq!(expect.next_int_bound(4).expect("positive bound") + 1,
                       radius, "seed {seed}");
            for draw in 0..4 {
                let want = expect.next_long();
                assert_eq!(rng.next_long(), want,
                           "seed {seed} radius {radius} \
                            baseline draw {draw}");
                assert_eq!(holed_rng.next_long(), want,
                           "seed {seed} radius {radius} \
                            centre-sand draw {draw}");
            }
        }
    }

    #[test]
    fn podzol_disc_radius_counts_chunk_edge_splits() {
        // Literal radius counts 5/13/29/49 are pinned
        // at the chunk centre above, but never split
        // by the stamp partition at a real placement
        // origin on a chunk edge or corner: a
        // partition boundary off by one (the origin
        // column or the offset-16 column counted in,
        // the last column counted out), or a disc
        // shifted off its origin column, keeps the
        // centre total yet moves podzol between
        // in_chunk and spill here. One seed per
        // radius 1..=4 (height -> float -> radius
        // replay), placed at the centre, every edge,
        // both in-chunk corners and the just-outside
        // columns of chunk (0, 0) on all-grass
        // ground: in-chunk podzol is the literal
        // table below, spill is the rest of the
        // literal disc, and the stalk finals
        // (height + 1: trunk plus the one cap above
        // it, the other two caps overwrite) sit
        // wholly in whichever partition holds the
        // origin column.
        let counts = [5usize, 13, 29, 49];
        // ((origin_x, origin_z), in-chunk podzol
        // count per radius 1..=4)
        let cases: [((i32, i32), [usize; 4]); 12] = [
            ((8, 8), [5, 13, 29, 49]),
            ((0, 8), [4, 9, 18, 29]),
            ((15, 8), [4, 9, 18, 29]),
            ((8, 0), [4, 9, 18, 29]),
            ((8, 15), [4, 9, 18, 29]),
            ((0, 0), [3, 6, 11, 17]),
            ((15, 15), [3, 6, 11, 17]),
            ((16, 8), [1, 4, 11, 20]),
            ((8, 16), [1, 4, 11, 20]),
            ((-1, 8), [1, 4, 11, 20]),
            ((16, 16), [0, 1, 4, 8]),
            ((-1, -1), [0, 1, 4, 8]),
        ];
        let mut seeds: [Option<(i64, i32)>; 4] =
            [None; 4];
        for seed in -128i64..=512 {
            let mut probe = LegacyRandom::new(seed);
            let height = probe.next_int_bound(12).expect("positive bound") + 5;
            assert!(probe.next_float() < 1.0,
                    "seed {seed}");
            let radius = probe.next_int_bound(4).expect("positive bound") + 1;
            let slot = &mut seeds[(radius - 1) as usize];
            if slot.is_none() {
                *slot = Some((seed, height));
            }
        }
        for (i, slot) in seeds.iter().enumerate() {
            let radius = i as i32 + 1;
            let (seed, height) = slot.expect(
                "a seed for every radius 1..=4");
            for ((ox, oz), in_counts) in cases {
                let want_in = in_counts[i];
                assert!(want_in <= counts[i],
                        "radius {radius} origin \
                         ({ox}, {oz})");
                let mut rng = LegacyRandom::new(seed);
                let out = horizon_bamboo_place(
                    1.0, (ox, 64, oz), &mut rng, ground,
                    |_, _| 64)
                    .expect("bamboo places");
                assert!(out.placed,
                        "seed {seed} radius {radius} \
                         origin ({ox}, {oz})");
                let podzol: Vec<_> = out.cells.iter()
                    .filter(|c| {
                        c.name == "minecraft:podzol"
                    })
                    .collect();
                assert_eq!(podzol.len(), counts[i],
                           "seed {seed} radius \
                            {radius} origin \
                            ({ox}, {oz}) disc total");
                assert!(podzol.iter()
                    .all(|c| c.pos.1 == 63),
                    "seed {seed} radius {radius} \
                     origin ({ox}, {oz})");
                assert_eq!(out.cells.len(),
                           counts[i]
                               + (height + 3) as usize,
                           "seed {seed} radius \
                            {radius} origin \
                            ({ox}, {oz}) writes");
                let report = out.stamp_report(0, 0);
                let in_podzol = report.in_chunk
                    .iter()
                    .filter(|c| {
                        c.name == "minecraft:podzol"
                    })
                    .count();
                let spill_podzol = report.spill
                    .iter()
                    .filter(|c| {
                        c.name == "minecraft:podzol"
                    })
                    .count();
                assert_eq!(in_podzol, want_in,
                           "seed {seed} radius \
                            {radius} origin \
                            ({ox}, {oz}) in-chunk \
                            podzol");
                assert_eq!(spill_podzol,
                           counts[i] - want_in,
                           "seed {seed} radius \
                            {radius} origin \
                            ({ox}, {oz}) spill podzol");
                assert_eq!(out.spill_cells(0, 0)
                               .iter()
                               .filter(|c| {
                                   c.name
                                       == "minecraft:podzol"
                               })
                               .count(),
                           counts[i] - want_in,
                           "seed {seed} radius \
                            {radius} origin \
                            ({ox}, {oz}) spill_cells");
                let stalk_finals =
                    (height + 1) as usize;
                let want_stalk_in =
                    if (0..16).contains(&ox)
                        && (0..16).contains(&oz)
                    {
                        stalk_finals
                    } else {
                        0
                    };
                assert_eq!(report.in_chunk.iter()
                               .filter(|c| {
                                   c.name
                                       == "minecraft:bamboo"
                               })
                               .count(),
                           want_stalk_in,
                           "seed {seed} radius \
                            {radius} origin \
                            ({ox}, {oz}) in-chunk \
                            stalk");
                assert_eq!(report.spill.iter()
                               .filter(|c| {
                                   c.name
                                       == "minecraft:bamboo"
                               })
                               .count(),
                           stalk_finals - want_stalk_in,
                           "seed {seed} radius \
                            {radius} origin \
                            ({ox}, {oz}) spill stalk");
                assert_eq!(report.in_chunk.len(),
                           want_in + want_stalk_in,
                           "seed {seed} radius \
                            {radius} origin \
                            ({ox}, {oz}) in-chunk \
                            total");
                assert_eq!(report.spill.len(),
                           counts[i] - want_in
                               + stalk_finals
                               - want_stalk_in,
                           "seed {seed} radius \
                            {radius} origin \
                            ({ox}, {oz}) spill total");
                assert_eq!(report.total(),
                           counts[i] + stalk_finals,
                           "seed {seed} radius \
                            {radius} origin \
                            ({ox}, {oz}) report total");
                assert_eq!(report.total(),
                           out.final_cells().len(),
                           "seed {seed} radius \
                            {radius} origin \
                            ({ox}, {oz}) finals");
                // Stream consumed exactly
                // height -> float -> radius at every
                // origin, edge and corner alike.
                let mut expect =
                    LegacyRandom::new(seed);
                assert_eq!(expect.next_int_bound(12).expect("positive bound") + 5,
                           height, "seed {seed}");
                assert!(expect.next_float() < 1.0,
                        "seed {seed}");
                assert_eq!(expect.next_int_bound(4).expect("positive bound") + 1,
                           radius, "seed {seed}");
                assert_eq!(rng.next_long(),
                           expect.next_long(),
                           "seed {seed} radius \
                            {radius} origin \
                            ({ox}, {oz}) stream");
            }
        }
    }

    #[test]
    fn every_write_carries_exact_bedrock_states() {
        // Geometry above pins positions only, and the
        // cap test pins final states for one seed. Pin
        // the full bedrock_states of every write, in
        // write order, across all heights: trunk
        // writes are thick/no_leaves/age_bit 0 (Java
        // age 1, leaves none, stage 0) even where a
        // cap later overwrites them, then the caps
        // large/1, large/0, small/0 (all thick), and
        // podzol carries no states at all. A swapped
        // age/stage decode, thin trunk, extra state
        // key, or cap state leaking into the trunk
        // writes fails here even if final cells and
        // positions still look right.
        let want = |leaf: &str, age_bit: i64| {
            vec![
                ("age_bit".to_string(),
                 StateValue::Int(age_bit)),
                ("bamboo_leaf_size".to_string(),
                 StateValue::Str(leaf.into())),
                ("bamboo_stalk_thickness".to_string(),
                 StateValue::Str("thick".into())),
            ]
        };
        let mut heights = Vec::new();
        for seed in -8i64..=24 {
            let mut probe = LegacyRandom::new(seed);
            let height = probe.next_int_bound(12).expect("positive bound") + 5;
            heights.push(height);
            let mut rng = LegacyRandom::new(seed);
            let out = horizon_bamboo_place(
                1.0, (8, 64, 8), &mut rng, ground,
                |_, _| 64)
                .expect("bamboo places");
            assert!(out.placed, "seed {seed}");
            for cell in out.cells.iter()
                .filter(|c| c.name == "minecraft:podzol")
            {
                assert!(cell.bedrock_states.is_empty(),
                        "seed {seed} {cell:?}");
            }
            let bamboo: Vec<_> = out.cells.iter()
                .filter(|c| c.name == "minecraft:bamboo")
                .collect();
            assert_eq!(bamboo.len(), (height + 3) as usize,
                       "seed {seed}");
            for (i, cell) in bamboo.iter().enumerate() {
                let expected = if (i as i32) < height {
                    want("no_leaves", 0)
                } else {
                    match i as i32 - height {
                        0 => want("large_leaves", 1),
                        1 => want("large_leaves", 0),
                        _ => want("small_leaves", 0),
                    }
                };
                assert_eq!(cell.bedrock_states, expected,
                           "seed {seed} write {i} {cell:?}");
            }
            // Final column: trunk states below the low
            // cap, cap states on the top three cells.
            for y in 64..62 + height {
                let cell = final_at(&out, (8, y, 8))
                    .expect("trunk cell");
                assert_eq!(cell.bedrock_states,
                           want("no_leaves", 0),
                           "seed {seed} y {y}");
            }
            for (y, leaf, age_bit) in [
                (62 + height, "small_leaves", 0),
                (63 + height, "large_leaves", 0),
                (64 + height, "large_leaves", 1),
            ] {
                let cell = final_at(&out, (8, y, 8))
                    .expect("cap cell");
                assert_eq!(cell.bedrock_states,
                           want(leaf, age_bit),
                           "seed {seed} y {y}");
            }
        }
        heights.sort_unstable();
        heights.dedup();
        assert_eq!(heights, (5..=16).collect::<Vec<_>>());
    }

    #[test]
    fn zero_probability_truncated_stalk_skips_phantom_float() {
        // Sparse arm + obstacle truncation: the stalk
        // writes only 64,65 (stone ceiling at 66, no
        // caps), yet the stream still advances by
        // exactly Horizon's height draw — truncation
        // must not resurrect the phantom podzol float
        // (probability 0.0) or a radius draw.
        let ceiling = |_x: i32, y: i32, _z: i32| {
            if y == 63 {
                Some("grass_block")
            } else if y < 63 || y == 66 {
                Some("stone")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            0.0, (8, 64, 8), &mut rng, ceiling, |_, _| 64)
            .expect("truncated sparse bamboo places");
        assert!(out.placed);
        let ys: Vec<i32> = out.cells.iter()
            .map(|c| c.pos.1).collect();
        assert_eq!(ys, vec![64, 65]);
        assert!(out.cells.iter()
            .all(|c| c.name == "minecraft:bamboo"));
        let mut expect = LegacyRandom::new(5);
        let _ = expect.next_int_bound(12);
        let actual_next = rng.next_long();
        assert_eq!(actual_next, expect.next_long());
        // Discriminates for this seed: consuming the
        // phantom float after the height draw would
        // land the shared stream elsewhere.
        let mut with_float = LegacyRandom::new(5);
        let _ = with_float.next_int_bound(12);
        let _ = with_float.next_float();
        assert_ne!(actual_next, with_float.next_long());
    }

    #[test]
    fn zero_probability_sparse_success_skips_phantom_float() {
        // Sparse arm (probability 0.0) stream position:
        // the BDS sparse rule places bare
        // `bamboo_feature`, with no podzol feature to
        // draw a scatter chance, so a successful stalk
        // consumes exactly Horizon's height draw
        // (`next_int_bound(12) + 5`) and nothing else.
        // Horizon's body would also draw `next_float()`
        // unconditionally against the 0.0 probability;
        // that phantom float must not shift the shared
        // decoration stream. (Probability above 0.0
        // keeps Horizon's height -> float -> radius
        // order, pinned by
        // `podzol_writes_precede_bamboo_horizon_order`.)
        let probability =
            bamboo_podzol_probability(BambooDensity::Jungle);
        assert_eq!(probability, 0.0);
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            probability, (8, 64, 8), &mut rng, ground,
            |_, _| 64)
            .expect("sparse bamboo places");
        assert!(out.placed);
        assert!(out.cells.iter()
            .all(|c| c.name == "minecraft:bamboo"));
        // Reference stream: height draw only (no float,
        // no radius; trunk/caps draw no RNG). The
        // unobstructed stalk writes height trunk cells
        // plus the three cap overwrites.
        let mut expect = LegacyRandom::new(5);
        let height = expect.next_int_bound(12).expect("positive bound") + 5;
        assert_eq!(out.cells.len(), (height + 3) as usize);
        let actual_next = rng.next_long();
        assert_eq!(actual_next, expect.next_long());
        // The pin discriminates for this seed: a stream
        // that consumed the phantom float lands
        // elsewhere.
        let mut with_float = LegacyRandom::new(5);
        let _ = with_float.next_int_bound(12);
        let _ = with_float.next_float();
        assert_ne!(actual_next, with_float.next_long());
        // A sparse attempt stopped at Horizon's
        // survival gate draws nothing at all — neither
        // height nor float.
        let stone = |_x: i32, y: i32, _z: i32| {
            if y <= 63 { Some("stone") } else { None }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            probability, (8, 64, 8), &mut rng, stone,
            |_, _| 64)
            .expect("sparse attempt records");
        assert!(out.placed);
        assert!(out.cells.is_empty());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn sparse_success_rng_state_unchanged_beyond_height_all_seeds(
    ) {
        // Pin (multi-seed): sparse success at podzol
        // probability 0.0 must NOT consume the podzol
        // float draw (nor a radius draw) -- the BDS
        // sparse arm is bare `bamboo_feature` with no
        // podzol feature, so drawing Horizon's
        // unconditional comparison float would diverge
        // the shared stream from Bedrock. After a
        // successful stalk the stream must sit exactly
        // where a reference that drew only the height
        // (`next_int_bound(12) + 5`) sits, draw for
        // draw. Covers +0.0 and -0.0 (normalised to
        // +0.0 at the boundary) and extreme seeds.
        for probability in [0.0f32, -0.0] {
            for seed in
                [0, 1, 5, -1, 42, i64::MIN, i64::MAX]
            {
                let mut rng = LegacyRandom::new(seed);
                let out = horizon_bamboo_place(
                    probability, (8, 64, 8), &mut rng,
                    ground, |_, _| 64)
                    .expect("sparse bamboo places");
                assert!(out.placed, "seed {seed}");
                assert!(out.cells.iter().all(
                    |c| c.name == "minecraft:bamboo"),
                    "seed {seed}: no podzol at 0.0");
                let mut expect =
                    LegacyRandom::new(seed);
                let height =
                    expect.next_int_bound(12).expect("positive bound") + 5;
                assert_eq!(out.cells.len(),
                           (height + 3) as usize,
                           "seed {seed}");
                for step in 0..4 {
                    assert_eq!(
                        rng.next_long(),
                        expect.next_long(),
                        "seed {seed} step {step}: \
                         sparse success consumed a \
                         podzol float/radius draw");
                }
            }
        }
    }

    #[test]
    fn podzol_disc_shape_sparse_skip_rng_seed_sweep() {
        // Broad-seed pin joining the two halves above:
        // the exact disc shape was swept only over
        // seeds -8..=24 at probability 1.0, and the
        // sparse draw-skip only over seven seeds.
        // Sweep -128..=127 plus extreme/large seeds
        // (264 total; every height 5..=16 and radius
        // 1..=4 occurs) through all three arms from
        // the same stream head per seed:
        // * probability 1.0: podzol is exactly the
        //   ordered disc dx*dx + dz*dz <= r*r at y=63
        //   (literal counts 5/13/29/49), before the
        //   stalk, stream at height+float+radius;
        // * dense probability 0.2: the disc appears
        //   iff the float draw is < 0.2 (both outcomes
        //   occur in the sweep), identical to the 1.0
        //   disc when it does, and the radius draw is
        //   consumed only on that arm;
        // * sparse probability +-0.0: no podzol, the
        //   stalk is cell-for-cell the dense stalk,
        //   and the stream sits exactly after the
        //   height draw -- discriminated per seed
        //   against the height+float and
        //   height+float+radius streams, so a phantom
        //   podzol float (or radius) cannot hide
        //   behind a coincidental next_long match.
        // A sparse attempt stopped at the survival
        // gate likewise draws nothing at all, for
        // every seed, not just seed 5.
        fn next_longs(rng: &LegacyRandom) -> Vec<i64> {
            let mut rng = rng.clone();
            (0..8).map(|_| rng.next_long()).collect()
        }
        let stone = |_x: i32, y: i32, _z: i32| {
            if y <= 63 { Some("stone") } else { None }
        };
        let dense_probability = bamboo_podzol_probability(
            BambooDensity::BambooJungle);
        assert_eq!(dense_probability.to_bits(),
                   BAMBOO_PODZOL_PROBABILITY.to_bits());
        let mut seeds: Vec<i64> =
            (-128i64..=127).collect();
        seeds.extend([
            i64::MIN, i64::MIN + 1, -1_000_003,
            1_000_003, 123_456_789_012_345,
            -98_765_432_198_765, i64::MAX - 1,
            i64::MAX,
        ]);
        assert_eq!(seeds.len(), 264);
        let counts = [5usize, 13, 29, 49];
        let mut heights = Vec::new();
        let mut radii = Vec::new();
        let mut dense_disc = 0usize;
        let mut dense_skip = 0usize;
        let mut sparse_signs = [0usize; 2];
        let mut radius_counts = [0usize; 4];
        let mut dense_radius_counts = [0usize; 4];
        let mut podzol_output_total = 0usize;
        let mut dense_podzol_output_total = 0usize;
        // Radius x sparse-sign cross-tallies:
        // row 0 = even seeds (production +0.0),
        // row 1 = odd seeds (synthetic -0.0). The
        // marginal tallies below cannot see a
        // sign-row swap; these can.
        let mut radius_by_sign = [[0usize; 4]; 2];
        let mut dense_by_sign = [[0usize; 4]; 2];
        let mut skip_by_sign = [[0usize; 4]; 2];
        for seed in seeds {
            // Reference stream, cloned at each draw
            // boundary so every arm's end state can be
            // compared against all three positions.
            let mut probe = LegacyRandom::new(seed);
            let height = probe.next_int_bound(12).expect("positive bound") + 5;
            let height_only = probe.clone();
            let draw = probe.next_float();
            let height_float = probe.clone();
            let radius = probe.next_int_bound(4).expect("positive bound") + 1;
            let height_float_radius = probe.clone();
            heights.push(height);
            radii.push(radius);
            radius_counts[(radius - 1) as usize] += 1;
            let sign = usize::from(seed % 2 != 0);
            radius_by_sign[sign]
                [(radius - 1) as usize] += 1;

            let mut want_podzol = Vec::new();
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    if dx * dx + dz * dz
                        <= radius * radius
                    {
                        want_podzol.push(
                            (8 + dx, 63, 8 + dz));
                    }
                }
            }
            assert_eq!(want_podzol.len(),
                       counts[(radius - 1) as usize],
                       "seed {seed} radius {radius}");

            // Probability 1.0: exact ordered disc,
            // then the stalk, nothing else.
            let mut rng = LegacyRandom::new(seed);
            let out = horizon_bamboo_place(
                1.0, (8, 64, 8), &mut rng, ground,
                |_, _| 64)
                .expect("bamboo places");
            assert!(out.placed, "seed {seed}");
            let got_podzol: Vec<_> = out.cells.iter()
                .filter(|c| c.name == "minecraft:podzol")
                .map(|c| {
                    assert!(c.bedrock_states.is_empty(),
                            "seed {seed} {c:?}");
                    c.pos
                })
                .collect();
            assert_eq!(got_podzol.len(),
                       counts[(radius - 1) as usize],
                       "seed {seed} radius {radius} \
                        output count");
            podzol_output_total += got_podzol.len();
            assert_eq!(got_podzol, want_podzol,
                       "seed {seed} radius {radius}");
            assert!(out.cells[..want_podzol.len()]
                .iter()
                .all(|c| c.name == "minecraft:podzol"),
                    "seed {seed} disc order");
            assert!(out.cells[want_podzol.len()..]
                .iter()
                .all(|c| c.name == "minecraft:bamboo"),
                    "seed {seed} stalk order");
            assert_eq!(out.cells.len(),
                       want_podzol.len()
                           + (height + 3) as usize,
                       "seed {seed}");
            assert_eq!(next_longs(&rng),
                       next_longs(&height_float_radius),
                       "seed {seed} dense stream");
            let dense_bamboo: Vec<_> = out.cells.iter()
                .filter(|c| c.name == "minecraft:bamboo")
                .map(|c| (c.pos,
                          c.bedrock_states.clone()))
                .collect();

            // Dense 0.2: disc iff float < 0.2, radius
            // drawn only then.
            let mut rng = LegacyRandom::new(seed);
            let out = horizon_bamboo_place(
                dense_probability, (8, 64, 8), &mut rng,
                ground, |_, _| 64)
                .expect("dense bamboo places");
            assert!(out.placed, "seed {seed}");
            let got_podzol: Vec<_> = out.cells.iter()
                .filter(|c| c.name == "minecraft:podzol")
                .map(|c| c.pos).collect();
            if draw < dense_probability {
                dense_disc += 1;
                dense_radius_counts
                    [(radius - 1) as usize] += 1;
                dense_by_sign[sign]
                    [(radius - 1) as usize] += 1;
                assert_eq!(got_podzol.len(),
                           counts[(radius - 1) as usize],
                           "seed {seed} radius {radius} \
                            dense output count");
                dense_podzol_output_total +=
                    got_podzol.len();
                assert_eq!(got_podzol, want_podzol,
                           "seed {seed} draw {draw}");
                assert_eq!(
                    next_longs(&rng),
                    next_longs(&height_float_radius),
                    "seed {seed} dense disc stream");
            } else {
                dense_skip += 1;
                skip_by_sign[sign]
                    [(radius - 1) as usize] += 1;
                assert_eq!(got_podzol.len(), 0,
                           "seed {seed} draw {draw} \
                            dense skip output count");
                assert_eq!(next_longs(&rng),
                           next_longs(&height_float),
                           "seed {seed} dense skip stream");
            }
            assert_eq!(
                out.cells.iter()
                    .filter(|c| {
                        c.name == "minecraft:bamboo"
                    })
                    .map(|c| (c.pos,
                              c.bedrock_states.clone()))
                    .collect::<Vec<_>>(),
                dense_bamboo, "seed {seed} dense stalk");

            // Sparse: height draw only. Even seeds use
            // the production sparse-arm probability
            // (exactly +0.0 via the density mapping);
            // odd seeds use synthetic -0.0.
            let probability = if seed % 2 == 0 {
                sparse_signs[0] += 1;
                let sparse = bamboo_podzol_probability(
                    BambooDensity::Jungle);
                assert_eq!(sparse.to_bits(),
                           0.0f32.to_bits(),
                           "seed {seed} sparse mapping");
                sparse
            } else {
                sparse_signs[1] += 1;
                -0.0
            };
            let mut rng = LegacyRandom::new(seed);
            let out = horizon_bamboo_place(
                probability, (8, 64, 8), &mut rng,
                ground, |_, _| 64)
                .expect("sparse bamboo places");
            assert!(out.placed, "seed {seed}");
            assert_eq!(out.cells.iter()
                .filter(|c| c.name == "minecraft:podzol")
                .count(), 0,
                "seed {seed} sparse output count");
            assert!(out.cells.iter().all(
                |c| c.name == "minecraft:bamboo"),
                    "seed {seed} sparse podzol");
            assert_eq!(
                out.cells.iter()
                    .map(|c| (c.pos,
                              c.bedrock_states.clone()))
                    .collect::<Vec<_>>(),
                dense_bamboo, "seed {seed} sparse stalk");
            let sparse_next = next_longs(&rng);
            assert_eq!(sparse_next,
                       next_longs(&height_only),
                       "seed {seed} sparse stream");
            assert_ne!(sparse_next,
                       next_longs(&height_float),
                       "seed {seed} phantom float hid");
            assert_ne!(sparse_next,
                       next_longs(&height_float_radius),
                       "seed {seed} phantom radius hid");

            // Sparse survival-gate stop: zero draws.
            let mut rng = LegacyRandom::new(seed);
            let out = horizon_bamboo_place(
                probability, (8, 64, 8), &mut rng,
                stone, |_, _| 64)
                .expect("sparse attempt records");
            assert!(out.placed, "seed {seed}");
            assert!(out.cells.is_empty(), "seed {seed}");
            assert_eq!(next_longs(&rng),
                       next_longs(
                           &LegacyRandom::new(seed)),
                       "seed {seed} gate stream");
            assert_ne!(next_longs(&rng),
                       next_longs(&height_only),
                       "seed {seed} gate height hid");
        }
        heights.sort_unstable();
        heights.dedup();
        assert_eq!(heights, (5..=16).collect::<Vec<_>>());
        radii.sort_unstable();
        radii.dedup();
        assert_eq!(radii, vec![1, 2, 3, 4]);
        // Exact per-radius tally for this seed list:
        // every radius (hence every literal count
        // 5/13/29/49) occurred, this many times.
        assert_eq!(radius_counts, [68, 62, 68, 66],
                   "radius counts {radius_counts:?}");
        assert_eq!(radius_counts.iter().sum::<usize>(),
                   264);
        assert_eq!(podzol_output_total, 6352,
                   "podzol output total at 1.0");
        assert_eq!(dense_radius_counts,
                   [13, 15, 11, 15],
                   "dense radius counts \
                    {dense_radius_counts:?}");
        assert_eq!(dense_podzol_output_total, 1314,
                   "dense podzol output total");
        assert_eq!((dense_disc, dense_skip), (54, 210),
                   "disc {dense_disc} \
                    skip {dense_skip}");
        assert_eq!(dense_disc + dense_skip, 264);
        assert_eq!(sparse_signs, [130, 134],
                   "sparse signs {sparse_signs:?}: \
                    130 production +0.0, \
                    134 synthetic -0.0");
        // Podzol tally cross-pins: every literal
        // above must also agree with the others, so
        // drift in any one tally (radius, dense,
        // sparse signs, totals) fails here even if
        // the edited literal is made to match a
        // changed stream. Skipped-per-radius is the
        // dense complement: [68-13, 62-15, 68-11,
        // 66-15] = [55, 47, 57, 51], summing to the
        // 210 dense skips, and the podzol cells the
        // dense arm skipped total 6352-1314 = 5038.
        assert_eq!(counts, [5, 13, 29, 49]);
        let weighted = |tally: [usize; 4]| {
            tally.iter().zip(counts.iter())
                .map(|(n, cells)| n * cells)
                .sum::<usize>()
        };
        assert_eq!(weighted(radius_counts),
                   podzol_output_total);
        assert_eq!(weighted(dense_radius_counts),
                   dense_podzol_output_total);
        assert_eq!(
            dense_radius_counts.iter().sum::<usize>(),
            dense_disc);
        let skipped_radius_counts = [
            radius_counts[0] - dense_radius_counts[0],
            radius_counts[1] - dense_radius_counts[1],
            radius_counts[2] - dense_radius_counts[2],
            radius_counts[3] - dense_radius_counts[3],
        ];
        assert_eq!(skipped_radius_counts,
                   [55, 47, 57, 51],
                   "skipped radius counts \
                    {skipped_radius_counts:?}");
        assert_eq!(
            skipped_radius_counts.iter()
                .sum::<usize>(),
            dense_skip);
        assert_eq!(weighted(skipped_radius_counts),
                   podzol_output_total
                       - dense_podzol_output_total);
        assert_eq!(podzol_output_total
                       - dense_podzol_output_total,
                   5038);
        assert_eq!(sparse_signs.iter().sum::<usize>(),
                   264);
        assert_eq!(sparse_signs.iter().sum::<usize>(),
                   dense_disc + dense_skip);
        // Exact radius x sparse-sign tallies
        // (row 0 production +0.0 / even seeds,
        // row 1 synthetic -0.0 / odd seeds).
        // Dense discs split 27/27 by sign, so
        // only the per-radius rows discriminate
        // a sign swap; every row/column sum and
        // weighted cell total must also agree
        // with the marginal tallies above.
        assert_eq!(radius_by_sign,
                   [[34, 29, 33, 34],
                    [34, 33, 35, 32]],
                   "radius by sign \
                    {radius_by_sign:?}");
        assert_eq!(dense_by_sign,
                   [[6, 7, 5, 9], [7, 8, 6, 6]],
                   "dense by sign \
                    {dense_by_sign:?}");
        assert_eq!(skip_by_sign,
                   [[28, 22, 28, 25],
                    [27, 25, 29, 26]],
                   "skip by sign \
                    {skip_by_sign:?}");
        assert_eq!(
            [dense_by_sign[0].iter()
                 .sum::<usize>(),
             dense_by_sign[1].iter()
                 .sum::<usize>()],
            [27, 27]);
        assert_eq!(
            [skip_by_sign[0].iter()
                 .sum::<usize>(),
             skip_by_sign[1].iter()
                 .sum::<usize>()],
            [103, 107]);
        for sign in 0..2 {
            assert_eq!(
                radius_by_sign[sign].iter()
                    .sum::<usize>(),
                sparse_signs[sign]);
            assert_eq!(
                dense_by_sign[sign].iter()
                    .sum::<usize>()
                    + skip_by_sign[sign].iter()
                        .sum::<usize>(),
                sparse_signs[sign]);
        }
        for r in 0..4 {
            assert_eq!(
                radius_by_sign[0][r]
                    + radius_by_sign[1][r],
                radius_counts[r]);
            assert_eq!(
                dense_by_sign[0][r]
                    + dense_by_sign[1][r],
                dense_radius_counts[r]);
            assert_eq!(
                skip_by_sign[0][r]
                    + skip_by_sign[1][r],
                skipped_radius_counts[r]);
            for sign in 0..2 {
                assert_eq!(
                    dense_by_sign[sign][r]
                        + skip_by_sign[sign][r],
                    radius_by_sign[sign][r]);
            }
        }
        assert_eq!(
            [weighted(radius_by_sign[0]),
             weighted(radius_by_sign[1])],
            [3170, 3182]);
        assert_eq!(
            [weighted(dense_by_sign[0]),
             weighted(dense_by_sign[1])],
            [707, 607]);
        assert_eq!(
            [weighted(skip_by_sign[0]),
             weighted(skip_by_sign[1])],
            [2463, 2575]);
    }

    #[test]
    fn sparse_podzol_draw_skipped_repeated_all_seeds_rng() {
        // Pin (repeated, broad-seed): the sparse-skip
        // pins above run ONE sparse attempt per fresh
        // stream. On a shared decoration stream the
        // skip must compound: three consecutive sparse
        // successes (alternating production +0.0 and
        // synthetic -0.0, with a survival-gate stop
        // between the second and third) consume
        // exactly three height draws and nothing else
        // -- no podzol float, no radius, no gate draw
        // -- for every seed in -2048..=2047 plus
        // extreme/large seeds (4104 seeds, 12312
        // stalks). The end state is compared draw for
        // draw against a height-only reference and
        // discriminated per seed against references
        // that draw the phantom float (or float +
        // radius) after every height, so a phantom
        // draw cannot hide behind a coincidental
        // next_long match or a one-attempt reset.
        fn next_longs(rng: &LegacyRandom) -> Vec<i64> {
            let mut rng = rng.clone();
            (0..8).map(|_| rng.next_long()).collect()
        }
        let stone = |_x: i32, y: i32, _z: i32| {
            if y <= 63 { Some("stone") } else { None }
        };
        let production = bamboo_podzol_probability(
            BambooDensity::Jungle);
        assert_eq!(production.to_bits(),
                   0.0f32.to_bits());
        let mut seeds: Vec<i64> =
            (-2048i64..=2047).collect();
        seeds.extend([
            i64::MIN, i64::MIN + 1, -1_000_003,
            1_000_003, 123_456_789_012_345,
            -98_765_432_198_765, i64::MAX - 1,
            i64::MAX,
        ]);
        assert_eq!(seeds.len(), 4104);
        let mut height_counts = [0usize; 12];
        let mut stalks = 0usize;
        for seed in seeds {
            // Height-only reference for the whole
            // sequence; the gate stop draws nothing.
            let mut expect = LegacyRandom::new(seed);
            let heights: Vec<i32> = (0..3)
                .map(|_| expect.next_int_bound(12).expect("positive bound") + 5)
                .collect();
            for &height in &heights {
                height_counts[(height - 5) as usize]
                    += 1;
            }
            let mut rng = LegacyRandom::new(seed);
            for (attempt, &height) in
                heights.iter().enumerate()
            {
                if attempt == 2 {
                    let gated = horizon_bamboo_place(
                        production, (8, 64, 8),
                        &mut rng, stone, |_, _| 64)
                        .expect("gate records");
                    assert!(gated.placed
                            && gated.cells.is_empty(),
                            "seed {seed} gate");
                }
                let probability = if attempt % 2 == 0 {
                    production
                } else {
                    -0.0
                };
                let out = horizon_bamboo_place(
                    probability, (8, 64, 8), &mut rng,
                    ground, |_, _| 64)
                    .expect("sparse bamboo places");
                stalks += 1;
                assert!(out.placed,
                        "seed {seed} attempt {attempt}");
                assert!(out.cells.iter().all(
                    |c| c.name == "minecraft:bamboo"),
                    "seed {seed} attempt {attempt}:                      podzol at 0.0");
                assert_eq!(out.cells.len(),
                           (height + 3) as usize,
                           "seed {seed} attempt                             {attempt}");
            }
            let actual = next_longs(&rng);
            assert_eq!(actual, next_longs(&expect),
                       "seed {seed}: repeated sparse                         success consumed a podzol                         float/radius draw");
            // Discrimination: phantom float after
            // every height, and float + radius after
            // every height, both land elsewhere.
            let mut phantom = LegacyRandom::new(seed);
            let mut phantom_radius =
                LegacyRandom::new(seed);
            for _ in 0..3 {
                let _ = phantom.next_int_bound(12);
                let _ = phantom.next_float();
                let _ =
                    phantom_radius.next_int_bound(12);
                let _ = phantom_radius.next_float();
                let _ =
                    phantom_radius.next_int_bound(4);
            }
            assert_ne!(actual, next_longs(&phantom),
                       "seed {seed} phantom float hid");
            assert_ne!(actual,
                       next_longs(&phantom_radius),
                       "seed {seed} phantom radius hid");
        }
        assert_eq!(stalks, 12312);
        // Every height 5..=16 occurs, this often, so
        // the skip is pinned across the full height
        // range, not one lucky draw class.
        assert_eq!(height_counts,
                   [1032, 1019, 1036, 1023, 1022,
                    1026, 1027, 1036, 1013, 1022,
                    1029, 1027],
                   "height counts {height_counts:?}");
        assert_eq!(height_counts.iter().sum::<usize>(),
                   stalks);
    }

    #[test]
    fn dense_podzol_draw_repeated_shared_stream_compounding() {
        // Pin (repeated, broad-seed): the dense mirror
        // of `sparse_podzol_draw_skipped_repeated_all_
        // seeds_rng` above. One dense success consuming
        // height -> podzol float -> radius-on-hit is
        // pinned per fresh stream by the sweep above;
        // on a shared decoration stream that draw must
        // compound attempt over attempt, with no reset
        // and no sparse-style float skip: five
        // consecutive dense successes (probability 0.2
        // via the density mapping, a survival-gate
        // stop between the third and fourth drawing
        // nothing) leave the stream, after EVERY
        // attempt, exactly where a reference replaying
        // height/float[/radius] per attempt sits, for
        // -2048..=2047 plus extreme/large seeds (4104
        // seeds, 20520 stalks). Podzol cells appear
        // iff that attempt's float is < 0.2, exactly
        // the 5/13/29/49-cell disc for its radius,
        // written before the stalk. The end state is
        // discriminated per seed against height-only
        // (sparse skip), float-never-radius and
        // float-always-radius references wherever
        // those differ in draw count, so a dropped or
        // duplicated podzol draw cannot hide behind a
        // coincidental next_long match or a
        // one-attempt reset.
        fn next_longs(rng: &LegacyRandom) -> Vec<i64> {
            let mut rng = rng.clone();
            (0..8).map(|_| rng.next_long()).collect()
        }
        let stone = |_x: i32, y: i32, _z: i32| {
            if y <= 63 { Some("stone") } else { None }
        };
        let probability = bamboo_podzol_probability(
            BambooDensity::BambooJungle);
        assert_eq!(probability.to_bits(),
                   BAMBOO_PODZOL_PROBABILITY.to_bits());
        let mut seeds: Vec<i64> =
            (-2048i64..=2047).collect();
        seeds.extend([
            i64::MIN, i64::MIN + 1, -1_000_003,
            1_000_003, 123_456_789_012_345,
            -98_765_432_198_765, i64::MAX - 1,
            i64::MAX,
        ]);
        assert_eq!(seeds.len(), 4104);
        let counts = [5usize, 13, 29, 49];
        let mut height_counts = [0usize; 12];
        let mut radius_counts = [0usize; 4];
        let mut discs_per_seed = [0usize; 6];
        let mut discs_by_attempt = [0usize; 5];
        let mut radius_by_attempt = [[0usize; 4]; 5];
        let mut discs_by_height = [0usize; 12];
        let mut podzol_cells_by_attempt = [0usize; 5];
        let mut hit_pattern_counts = [0usize; 32];
        let mut stalks = 0usize;
        let mut discs = 0usize;
        let mut skips = 0usize;
        let mut podzol_cells = 0usize;
        for seed in seeds {
            // Reference replay for the whole sequence,
            // cloned after each attempt; the gate stop
            // draws nothing and is not in the plan.
            let mut expect = LegacyRandom::new(seed);
            let mut plan = Vec::new();
            for _ in 0..5 {
                let height =
                    expect.next_int_bound(12).expect("positive bound") + 5;
                let radius = if expect.next_float()
                    < probability
                {
                    Some(expect.next_int_bound(4).expect("positive bound") + 1)
                } else {
                    None
                };
                plan.push((height, radius,
                           expect.clone()));
            }
            let seed_discs = plan.iter()
                .filter(|p| p.1.is_some()).count();
            discs_per_seed[seed_discs] += 1;
            // Hit pattern over the five attempts
            // (bit = attempt index): order-sensitive,
            // so a per-attempt reset (every attempt
            // replaying attempt 0's outcome) or a
            // reordered draw lands in other buckets
            // even at the same discs-per-seed total.
            let hit_pattern = plan.iter().enumerate()
                .fold(0usize, |bits, (attempt, p)| {
                    if p.1.is_some() {
                        bits | (1 << attempt)
                    } else {
                        bits
                    }
                });
            hit_pattern_counts[hit_pattern] += 1;
            let mut rng = LegacyRandom::new(seed);
            for (attempt, (height, radius, after)) in
                plan.iter().enumerate()
            {
                if attempt == 3 {
                    let gated = horizon_bamboo_place(
                        probability, (8, 64, 8),
                        &mut rng, stone, |_, _| 64)
                        .expect("gate records");
                    assert!(gated.placed
                            && gated.cells.is_empty(),
                            "seed {seed} gate");
                }
                let out = horizon_bamboo_place(
                    probability, (8, 64, 8), &mut rng,
                    ground, |_, _| 64)
                    .expect("dense bamboo places");
                stalks += 1;
                height_counts[(height - 5) as usize]
                    += 1;
                assert!(out.placed,
                        "seed {seed} attempt {attempt}");
                let podzol = out.cells.iter()
                    .filter(|c| {
                        c.name == "minecraft:podzol"
                    })
                    .count();
                let bamboo = out.cells.iter()
                    .filter(|c| {
                        c.name == "minecraft:bamboo"
                    })
                    .count();
                assert_eq!(bamboo,
                           (height + 3) as usize,
                           "seed {seed} attempt \
                            {attempt} stalk");
                match radius {
                    Some(radius) => {
                        discs += 1;
                        radius_counts
                            [(radius - 1) as usize] += 1;
                        podzol_cells += counts
                            [(radius - 1) as usize];
                        discs_by_attempt[attempt] += 1;
                        radius_by_attempt[attempt]
                            [(radius - 1) as usize] += 1;
                        discs_by_height
                            [(height - 5) as usize] += 1;
                        podzol_cells_by_attempt[attempt]
                            += counts
                                [(radius - 1) as usize];
                        assert_eq!(
                            podzol,
                            counts[(radius - 1) as usize],
                            "seed {seed} attempt \
                             {attempt} disc");
                        assert!(out.cells[..podzol]
                            .iter().all(|c| {
                                c.name
                                    == "minecraft:podzol"
                            }),
                            "seed {seed} attempt \
                             {attempt} disc order");
                    }
                    None => {
                        skips += 1;
                        assert_eq!(podzol, 0,
                                   "seed {seed} attempt \
                                    {attempt}: podzol \
                                    on a missed draw");
                    }
                }
                assert_eq!(out.cells.len(),
                           podzol + bamboo,
                           "seed {seed} attempt \
                            {attempt} total");
                // Compounding: the shared stream sits
                // at the replayed position after this
                // attempt, not merely at the end.
                assert_eq!(
                    next_longs(&rng),
                    next_longs(after),
                    "seed {seed} attempt {attempt}: \
                     dense podzol draw did not \
                     compound on the shared stream");
            }
            let actual = next_longs(&rng);
            // Discrimination: a sparse-style float
            // skip after every height always lands
            // elsewhere; float-never-radius differs
            // iff some attempt hit, float-always-
            // radius iff some attempt missed.
            let mut height_only =
                LegacyRandom::new(seed);
            let mut no_radius =
                LegacyRandom::new(seed);
            let mut always_radius =
                LegacyRandom::new(seed);
            for _ in 0..5 {
                let _ = height_only.next_int_bound(12);
                let _ = no_radius.next_int_bound(12);
                let _ = no_radius.next_float();
                let _ =
                    always_radius.next_int_bound(12);
                let _ = always_radius.next_float();
                let _ =
                    always_radius.next_int_bound(4);
            }
            assert_ne!(actual, next_longs(&height_only),
                       "seed {seed} float skip hid");
            if seed_discs > 0 {
                assert_ne!(actual,
                           next_longs(&no_radius),
                           "seed {seed} dropped \
                            radius hid");
            }
            if seed_discs < 5 {
                assert_ne!(actual,
                           next_longs(&always_radius),
                           "seed {seed} phantom \
                            radius hid");
            }
        }
        assert_eq!(stalks, 20520);
        // Exact tallies for this seed list: every
        // height 5..=16 and radius 1..=4 occurs, the
        // float hits 4099 of 20520 attempts, and the
        // per-seed disc distribution (including the
        // 1357 all-miss and 1 all-hit seeds where a
        // discrimination reference coincides) is
        // pinned, so drift in any draw fails here
        // even if a stream comparison is weakened.
        assert_eq!(height_counts,
                   [1733, 1746, 1705, 1693, 1704,
                    1741, 1671, 1715, 1689, 1711,
                    1725, 1687],
                   "height counts {height_counts:?}");
        assert_eq!(height_counts.iter().sum::<usize>(),
                   stalks);
        assert_eq!((discs, skips), (4099, 16421),
                   "discs {discs} skips {skips}");
        assert_eq!(discs + skips, stalks);
        assert_eq!(radius_counts,
                   [1023, 1059, 1026, 991],
                   "radius counts {radius_counts:?}");
        assert_eq!(radius_counts.iter().sum::<usize>(),
                   discs);
        assert_eq!(podzol_cells, 97195,
                   "podzol cells {podzol_cells}");
        assert_eq!(
            radius_counts.iter().zip(counts.iter())
                .map(|(n, cells)| n * cells)
                .sum::<usize>(),
            podzol_cells);
        assert_eq!(discs_per_seed,
                   [1357, 1675, 823, 219, 29, 1],
                   "discs per seed \
                    {discs_per_seed:?}");
        assert_eq!(discs_per_seed.iter().sum::<usize>(),
                   4104);
        assert_eq!(
            discs_per_seed.iter().enumerate()
                .map(|(n, seeds)| n * seeds)
                .sum::<usize>(),
            discs);
        // Compounding cross-tallies: the marginals
        // above cannot see WHERE in the five-attempt
        // sequence (or at which height) the discs
        // landed, so a stream reset/replay per
        // attempt, an attempt reordering, or a
        // height/float draw swap that preserved the
        // totals would pass them. Pin discs, radii
        // and podzol cells per attempt position,
        // discs per height, and the full 32-bucket
        // hit-pattern distribution (bit = attempt
        // index), each cross-checked against the
        // marginals it partitions.
        assert_eq!(discs_by_attempt,
                   [819, 826, 818, 803, 833],
                   "discs by attempt \
                    {discs_by_attempt:?}");
        assert_eq!(discs_by_attempt.iter()
                       .sum::<usize>(),
                   discs);
        assert_eq!(radius_by_attempt,
                   [[201, 217, 206, 195],
                    [210, 197, 206, 213],
                    [212, 215, 195, 196],
                    [207, 207, 191, 198],
                    [193, 223, 228, 189]],
                   "radius by attempt \
                    {radius_by_attempt:?}");
        for attempt in 0..5 {
            assert_eq!(radius_by_attempt[attempt]
                           .iter().sum::<usize>(),
                       discs_by_attempt[attempt],
                       "attempt {attempt} radius row");
            assert_eq!(radius_by_attempt[attempt]
                           .iter().zip(counts.iter())
                           .map(|(n, cells)| n * cells)
                           .sum::<usize>(),
                       podzol_cells_by_attempt[attempt],
                       "attempt {attempt} cells");
        }
        for radius in 0..4 {
            assert_eq!(radius_by_attempt.iter()
                           .map(|row| row[radius])
                           .sum::<usize>(),
                       radius_counts[radius],
                       "radius {} column", radius + 1);
        }
        assert_eq!(podzol_cells_by_attempt,
                   [19355, 20022, 19114, 18967, 19737],
                   "podzol cells by attempt \
                    {podzol_cells_by_attempt:?}");
        assert_eq!(podzol_cells_by_attempt.iter()
                       .sum::<usize>(),
                   podzol_cells);
        assert_eq!(discs_by_height,
                   [343, 348, 362, 346, 338, 341,
                    336, 326, 334, 332, 344, 349],
                   "discs by height \
                    {discs_by_height:?}");
        assert_eq!(discs_by_height.iter()
                       .sum::<usize>(),
                   discs);
        for height in 0..12 {
            assert!(discs_by_height[height]
                        <= height_counts[height],
                    "height {} discs over stalks",
                    height + 5);
        }
        assert_eq!(hit_pattern_counts,
                   [1357, 330, 346, 79, 330, 80, 86,
                    27, 319, 83, 73, 23, 88, 22, 22,
                    6, 350, 90, 83, 23, 83, 15, 21,
                    1, 78, 23, 23, 6, 20, 10, 6, 1],
                   "hit patterns \
                    {hit_pattern_counts:?}");
        assert_eq!(hit_pattern_counts.iter()
                       .sum::<usize>(),
                   4104);
        assert_eq!(hit_pattern_counts.iter()
                       .enumerate()
                       .map(|(pattern, seeds)| {
                           pattern.count_ones() as usize
                               * seeds
                       })
                       .sum::<usize>(),
                   discs);
        for attempt in 0..5 {
            assert_eq!(hit_pattern_counts.iter()
                           .enumerate()
                           .filter(|(pattern, _)| {
                               pattern & (1 << attempt)
                                   != 0
                           })
                           .map(|(_, seeds)| seeds)
                           .sum::<usize>(),
                       discs_by_attempt[attempt],
                       "attempt {attempt} pattern \
                        marginal");
        }
        for discs_in_seed in 0..6 {
            assert_eq!(hit_pattern_counts.iter()
                           .enumerate()
                           .filter(|(pattern, _)| {
                               pattern.count_ones()
                                   as usize
                                   == discs_in_seed
                           })
                           .map(|(_, seeds)| seeds)
                           .sum::<usize>(),
                       discs_per_seed[discs_in_seed],
                       "{discs_in_seed} discs/seed \
                        pattern partition");
        }
    }

    // Caller-sequence simulations for the stream/seed
    // coupling documented in the module header: the
    // geometry draws mirror `decorate_bamboo` exactly
    // (dense x,z over bound 17, no y draw; sparse
    // x,z, then y over bound 2*64+1 for the fixed
    // heightmap 64), while the body runs at a fixed
    // plantable origin so gate outcomes are the
    // success case. Terrain placement of the drawn
    // offsets is the caller's; draw order/count is
    // what is pinned here.
    fn dense_attempt(
        rng: &mut LegacyRandom,
    ) -> ((i32, i32), BambooOutcome) {
        let offsets = (rng.next_int_bound(17).expect("positive bound"),
                       rng.next_int_bound(17).expect("positive bound"));
        let probability = bamboo_podzol_probability(
            BambooDensity::BambooJungle);
        let out = horizon_bamboo_place(
            probability, (8, 64, 8), rng, ground,
            |_, _| 64)
            .expect("dense bamboo places");
        (offsets, out)
    }

    fn sparse_attempt(
        rng: &mut LegacyRandom,
    ) -> ((i32, i32, i32), BambooOutcome) {
        let geometry = (rng.next_int_bound(17).expect("positive bound"),
                        rng.next_int_bound(17).expect("positive bound"),
                        rng.next_int_bound(2 * 64 + 1).expect("positive bound"));
        let probability = bamboo_podzol_probability(
            BambooDensity::Jungle);
        let out = horizon_bamboo_place(
            probability, (8, 64, 8), rng, ground,
            |_, _| 64)
            .expect("sparse bamboo places");
        (geometry, out)
    }

    #[test]
    fn dense_sparse_share_one_stream_exact_coupling() {
        // One stream, dense first, sparse inherits the
        // position: replaying every draw in caller
        // order (dense x,z,height,float[,radius];
        // sparse x,z,y,height only — no phantom
        // podzol float at probability 0.0) on a
        // reference
        // stream lands exactly where the shared
        // stream lands. Seed 2 exercises the dense
        // radius draw (float < 0.2), seed 5 the
        // no-radius path; both are synthetic probes,
        // not BDS/Horizon seed values.
        for seed in [2i64, 5] {
            let mut shared = LegacyRandom::new(seed);
            let (dense_offsets, dense_out) =
                dense_attempt(&mut shared);
            let (sparse_geometry, sparse_out) =
                sparse_attempt(&mut shared);
            assert!(dense_out.placed && sparse_out.placed);

            let mut expect = LegacyRandom::new(seed);
            assert_eq!(dense_offsets,
                       (expect.next_int_bound(17).expect("positive bound"),
                        expect.next_int_bound(17).expect("positive bound")),
                       "seed {seed}");
            let _ = expect.next_int_bound(12);
            if expect.next_float()
                < bamboo_podzol_probability(
                    BambooDensity::BambooJungle)
            {
                let _ = expect.next_int_bound(4);
            }
            assert_eq!(sparse_geometry,
                       (expect.next_int_bound(17).expect("positive bound"),
                        expect.next_int_bound(17).expect("positive bound"),
                        expect.next_int_bound(2 * 64 + 1).expect("positive bound")),
                       "seed {seed}");
            // Sparse body: height only, no float.
            let _ = expect.next_int_bound(12);
            let shared_next = shared.next_long();
            assert_eq!(shared_next, expect.next_long(),
                       "seed {seed}");

            // The coupling discriminates: sparse alone
            // from the stream head (sparse-only chunk,
            // or a hypothetical per-arm split reseeding
            // sparse from the same seed) draws
            // different geometry and ends elsewhere.
            // A future split must update this pin
            // deliberately, with sourced indices.
            let mut alone = LegacyRandom::new(seed);
            let (alone_geometry, _) =
                sparse_attempt(&mut alone);
            assert_ne!(sparse_geometry, alone_geometry,
                       "seed {seed}");
            assert_ne!(shared_next, alone.next_long(),
                       "seed {seed}");
        }
    }

    #[test]
    fn rejected_attempts_still_shift_the_stream() {
        // Exact consumption of non-placing attempts on
        // the shared stream, in caller order: a
        // biome-rejected dense attempt (geometry
        // only, 2 draws), a biome-rejected sparse
        // attempt (x,z AND the pre-filter y, 3
        // draws), and an accepted dense attempt
        // whose body gate fails (geometry, then zero
        // body draws) all shift whatever follows —
        // here a successful sparse attempt, whose
        // geometry must match the replayed position.
        let seed = 5i64;
        let mut shared = LegacyRandom::new(seed);
        let _ = (shared.next_int_bound(17),
                 shared.next_int_bound(17));
        let _ = (shared.next_int_bound(17),
                 shared.next_int_bound(17),
                 shared.next_int_bound(2 * 64 + 1));
        let _ = (shared.next_int_bound(17),
                 shared.next_int_bound(17));
        // Non-air origin: Horizon's gate returns
        // before its first draw.
        let gated = horizon_bamboo_place(
            bamboo_podzol_probability(
                BambooDensity::BambooJungle),
            (8, 63, 8), &mut shared, ground, |_, _| 64)
            .expect("gate failure is not an error");
        assert!(!gated.placed && gated.cells.is_empty());
        let (sparse_geometry, sparse_out) =
            sparse_attempt(&mut shared);
        assert!(sparse_out.placed);

        let mut expect = LegacyRandom::new(seed);
        for bound in [17, 17, 17, 17, 2 * 64 + 1, 17, 17] {
            let _ = expect.next_int_bound(bound);
        }
        assert_eq!(sparse_geometry,
                   (expect.next_int_bound(17).expect("positive bound"),
                    expect.next_int_bound(17).expect("positive bound"),
                    expect.next_int_bound(2 * 64 + 1).expect("positive bound")));
        // Sparse body: height only, no float.
        let _ = expect.next_int_bound(12);
        assert_eq!(shared.next_long(), expect.next_long());
    }

    // Counting-RNG draw/filter order pins. The two
    // tests above replay stream positions; these record
    // every draw kind/bound/value and every biome
    // filter verdict in ONE ordered log, so a reordered,
    // added or dropped draw -- or a filter moved across
    // a geometry draw -- fails on the exact event
    // sequence, not just on a shifted end position.
    // Geometry/filter order mirrors `decorate_bamboo`
    // (dense x,z then filter, no y; sparse x,z,y then
    // filter, the y drawn BEFORE the filter), and the
    // body runs Horizon's copied feature directly on
    // the counting stream so its height/float/radius
    // draws are counted too; `counted_place`
    // cross-checks each accepted attempt against the
    // production `horizon_bamboo_place` entry from the
    // same pre-body stream state (placed flag + exact
    // stream position), tying the counted body to the
    // shipped path, sparse phantom float included.
    #[derive(Clone, Debug, PartialEq)]
    enum CountingEvent {
        Bound(i32, i32),
        Float(u32),
        // Sparse arm only: Horizon's unconditional
        // podzol comparison answered without a stream
        // draw, mirroring `SparseBambooRandom`.
        PhantomFloat,
        Int(i32),
        Long(i64),
        Boolean(bool),
        Double(u64),
        Gaussian(u64),
        SetSeed(i64),
        Filter(&'static str, i32, bool),
    }

    struct CountingRandom {
        inner: LegacyRandom,
        log: Vec<CountingEvent>,
        phantom_pending: bool,
    }

    impl CountingRandom {
        fn new(seed: i64) -> Self {
            Self {
                inner: LegacyRandom::new(seed),
                log: Vec::new(),
                phantom_pending: false,
            }
        }
        fn bound(&mut self, bound: i32) -> i32 {
            horizon_core::random::RandomSource::
                next_int_bound(self, bound)
                .expect("positive bound")
        }
    }

    struct CountingPositional {
        inner: crate::features::LegacyPositionalRandom,
    }

    impl horizon_core::random::PositionalRandom
        for CountingPositional
    {
        type Source = CountingRandom;
        fn at(
            &self,
            position: horizon_core::position::BlockPos,
        ) -> CountingRandom {
            CountingRandom {
                inner: horizon_core::random::
                    PositionalRandom::at(
                        &self.inner, position),
                log: Vec::new(),
                phantom_pending: false,
            }
        }
        fn from_seed(&self, seed: i64) -> CountingRandom {
            CountingRandom {
                inner: horizon_core::random::
                    PositionalRandom::from_seed(
                        &self.inner, seed),
                log: Vec::new(),
                phantom_pending: false,
            }
        }
        fn from_hash_of(
            &self, name: &str,
        ) -> CountingRandom {
            CountingRandom {
                inner: horizon_core::random::
                    PositionalRandom::from_hash_of(
                        &self.inner, name),
                log: Vec::new(),
                phantom_pending: false,
            }
        }
        fn from_hash_of_utf16(
            &self, name: &[u16],
        ) -> CountingRandom {
            CountingRandom {
                inner: horizon_core::random::
                    PositionalRandom::from_hash_of_utf16(
                        &self.inner, name),
                log: Vec::new(),
                phantom_pending: false,
            }
        }
    }

    impl horizon_core::random::RandomSource
        for CountingRandom
    {
        type Positional = CountingPositional;
        fn set_seed(&mut self, seed: i64) {
            self.log.push(CountingEvent::SetSeed(seed));
            self.phantom_pending = false;
            horizon_core::random::RandomSource::set_seed(
                &mut self.inner, seed);
        }
        fn next_int(&mut self) -> i32 {
            let value = horizon_core::random::
                RandomSource::next_int(&mut self.inner);
            self.log.push(CountingEvent::Int(value));
            value
        }
        fn next_int_bound(
            &mut self, bound: i32,
        ) -> Result<
            i32, horizon_core::random::InvalidBound>
        {
            let value = horizon_core::random::
                RandomSource::next_int_bound(
                    &mut self.inner, bound)?;
            self.log.push(
                CountingEvent::Bound(bound, value));
            Ok(value)
        }
        fn next_long(&mut self) -> i64 {
            let value = horizon_core::random::
                RandomSource::next_long(&mut self.inner);
            self.log.push(CountingEvent::Long(value));
            value
        }
        fn next_boolean(&mut self) -> bool {
            let value = horizon_core::random::
                RandomSource::next_boolean(
                    &mut self.inner);
            self.log.push(CountingEvent::Boolean(value));
            value
        }
        fn next_float(&mut self) -> f32 {
            if self.phantom_pending {
                self.phantom_pending = false;
                self.log.push(
                    CountingEvent::PhantomFloat);
                return 1.0;
            }
            let value = horizon_core::random::
                RandomSource::next_float(
                    &mut self.inner);
            self.log.push(
                CountingEvent::Float(value.to_bits()));
            value
        }
        fn next_double(&mut self) -> f64 {
            let value = horizon_core::random::
                RandomSource::next_double(
                    &mut self.inner);
            self.log.push(
                CountingEvent::Double(value.to_bits()));
            value
        }
        fn next_gaussian(&mut self) -> f64 {
            let value = horizon_core::random::
                RandomSource::next_gaussian(
                    &mut self.inner);
            self.log.push(
                CountingEvent::Gaussian(value.to_bits()));
            value
        }
        fn fork_positional(&mut self)
            -> CountingPositional
        {
            CountingPositional {
                inner: horizon_core::random::
                    RandomSource::fork_positional(
                        &mut self.inner),
            }
        }
        fn fork(&mut self) -> Self {
            CountingRandom {
                inner: horizon_core::random::
                    RandomSource::fork(&mut self.inner),
                log: Vec::new(),
                phantom_pending: false,
            }
        }
    }

    fn counted_place(
        rng: &mut CountingRandom,
        arm: BambooDensity,
        origin: (i32, i32, i32),
    ) -> bool {
        fn surface64(_x: i32, _z: i32) -> i32 { 64 }
        let probability = bamboo_podzol_probability(arm);
        // Production entry from the identical pre-body
        // state: the counted direct-feature body must
        // land on exactly its stream position.
        let mut production = rng.inner.clone();
        let production_out = horizon_bamboo_place(
            probability, origin, &mut production,
            ground, |_, _| 64)
            .expect("production bamboo place");
        rng.phantom_pending = probability == 0.0;
        let feature = horizon_bamboo_feature(probability)
            .expect("bamboo feature decodes");
        let block: &dyn Fn(i32, i32, i32)
            -> Option<&'static str> = &ground;
        let surface_y: &dyn Fn(i32, i32) -> i32 =
            &surface64;
        let mut world = HorizonBambooWorld {
            block,
            surface_y,
            writes: Vec::new(),
            overlay: HashMap::new(),
        };
        let placed = feature
            .place(&mut world, rng,
                   [origin.0, origin.1, origin.2])
            .map_err(
                |e: BambooError<
                    std::convert::Infallible>| {
                    e.to_string()
                })
            .expect("counted bamboo place");
        rng.phantom_pending = false;
        assert_eq!(placed, production_out.placed);
        assert_eq!(rng.inner.clone().next_long(),
                   production.next_long());
        placed
    }

    fn counted_dense_attempt(
        rng: &mut CountingRandom,
        biome: i32,
        origin: (i32, i32, i32),
    ) -> Option<bool> {
        // Caller order: x, z (bound 17, inclusive
        // [0, 16]), NO y draw, then the landed
        // column's biome filter, then the body.
        let _x = rng.bound(17);
        let _z = rng.bound(17);
        let accepted =
            BambooDensity::from_bedrock_biome_id(biome)
                == BambooDensity::BambooJungle;
        rng.log.push(CountingEvent::Filter(
            "dense", biome, accepted));
        accepted.then(|| counted_place(
            rng, BambooDensity::BambooJungle, origin))
    }

    fn counted_sparse_attempt(
        rng: &mut CountingRandom,
        biome: i32,
        origin: (i32, i32, i32),
    ) -> Option<bool> {
        // Caller order: x, z, then y over
        // [0, 2 * heightmap] (heightmap 64 here)
        // BEFORE the biome filter, then the body.
        let _x = rng.bound(17);
        let _z = rng.bound(17);
        let _y = rng.bound(2 * 64 + 1);
        let accepted =
            BambooDensity::from_bedrock_biome_id(biome)
                == BambooDensity::Jungle;
        rng.log.push(CountingEvent::Filter(
            "sparse", biome, accepted));
        accepted.then(|| counted_place(
            rng, BambooDensity::Jungle, origin))
    }

    fn counted_expected_bound(
        log: &mut Vec<CountingEvent>,
        mirror: &mut LegacyRandom,
        bound: i32,
    ) {
        let value = mirror.next_int_bound(bound).expect("positive bound");
        log.push(CountingEvent::Bound(bound, value));
    }

    fn counted_bound_count(
        log: &[CountingEvent], bound: i32,
    ) -> usize {
        log.iter().filter(|event| matches!(
            event, CountingEvent::Bound(b, _) if *b == bound))
            .count()
    }

    #[test]
    fn counting_rng_dense_draw_filter_order_exact() {
        // Rejected dense attempt (jungle 21), accepted
        // success (hills 49), accepted gate failure
        // (48, non-air origin): x,z,filter per attempt,
        // body height -> float -> radius only on the
        // success and only when the float is < 0.2,
        // zero body draws on rejection and on gate
        // failure. Seed 1 takes the radius branch,
        // seed 5 the no-radius branch (synthetic
        // probes, as above); both must occur.
        let mut saw_radius = false;
        let mut saw_no_radius = false;
        for seed in [1i64, 5] {
            let mut rng = CountingRandom::new(seed);
            assert_eq!(counted_dense_attempt(
                &mut rng, 21, (8, 64, 8)), None);
            assert_eq!(counted_dense_attempt(
                &mut rng, 49, (8, 64, 8)), Some(true));
            assert_eq!(counted_dense_attempt(
                &mut rng, 48, (8, 63, 8)), Some(false));

            let mut mirror = LegacyRandom::new(seed);
            let mut expected = Vec::new();
            counted_expected_bound(
                &mut expected, &mut mirror, 17);
            counted_expected_bound(
                &mut expected, &mut mirror, 17);
            expected.push(CountingEvent::Filter(
                "dense", 21, false));
            counted_expected_bound(
                &mut expected, &mut mirror, 17);
            counted_expected_bound(
                &mut expected, &mut mirror, 17);
            expected.push(CountingEvent::Filter(
                "dense", 49, true));
            counted_expected_bound(
                &mut expected, &mut mirror, 12);
            let float = mirror.next_float();
            expected.push(
                CountingEvent::Float(float.to_bits()));
            if float < bamboo_podzol_probability(
                BambooDensity::BambooJungle)
            {
                saw_radius = true;
                counted_expected_bound(
                    &mut expected, &mut mirror, 4);
            } else {
                saw_no_radius = true;
            }
            counted_expected_bound(
                &mut expected, &mut mirror, 17);
            counted_expected_bound(
                &mut expected, &mut mirror, 17);
            expected.push(CountingEvent::Filter(
                "dense", 48, true));
            assert_eq!(rng.log, expected, "seed {seed}");
            assert_eq!(rng.inner.clone().next_long(),
                       mirror.next_long(), "seed {seed}");
            // Counts + the no-y pin: the first filter
            // sits at index 2, immediately after x,z,
            // and no bound-129 (sparse y) draw exists.
            assert!(matches!(rng.log[2],
                CountingEvent::Filter("dense", 21, false)));
            assert_eq!(counted_bound_count(&rng.log, 17), 6);
            assert_eq!(counted_bound_count(&rng.log, 12), 1);
            assert_eq!(counted_bound_count(&rng.log, 129), 0);
            assert_eq!(rng.log.iter().filter(|event| {
                matches!(event, CountingEvent::Float(_))
            }).count(), 1);
            assert_eq!(rng.log.iter().filter(|event| {
                matches!(event,
                    CountingEvent::Filter(..))
            }).count(), 3);
            assert!(rng.log.iter().all(|event| !matches!(
                event,
                CountingEvent::PhantomFloat
                    | CountingEvent::SetSeed(_)
                    | CountingEvent::Int(_)
                    | CountingEvent::Long(_)
                    | CountingEvent::Boolean(_)
                    | CountingEvent::Double(_)
                    | CountingEvent::Gaussian(_))));
        }
        assert!(saw_radius && saw_no_radius);
    }

    #[test]
    fn counting_rng_sparse_draw_filter_order_exact() {
        // Rejected sparse attempt (dense biome 48),
        // accepted success (jungle 21), accepted gate
        // failure (sparse jungle 23, non-air origin):
        // x,z,y,filter per attempt -- the y draw
        // precedes the filter even on rejection -- and
        // the success body draws height only, the
        // podzol comparison answered as a phantom
        // float that consumes no stream draw; gate
        // failure draws nothing after its filter.
        let seed = 5i64;
        let mut rng = CountingRandom::new(seed);
        assert_eq!(counted_sparse_attempt(
            &mut rng, 48, (8, 64, 8)), None);
        assert_eq!(counted_sparse_attempt(
            &mut rng, 21, (8, 64, 8)), Some(true));
        assert_eq!(counted_sparse_attempt(
            &mut rng, 23, (8, 63, 8)), Some(false));

        let mut mirror = LegacyRandom::new(seed);
        let mut expected = Vec::new();
        for (biome, accepted) in
            [(48, false), (21, true), (23, true)]
        {
            counted_expected_bound(
                &mut expected, &mut mirror, 17);
            counted_expected_bound(
                &mut expected, &mut mirror, 17);
            counted_expected_bound(
                &mut expected, &mut mirror, 2 * 64 + 1);
            expected.push(CountingEvent::Filter(
                "sparse", biome, accepted));
            if biome == 21 {
                counted_expected_bound(
                    &mut expected, &mut mirror, 12);
                expected.push(
                    CountingEvent::PhantomFloat);
            }
        }
        assert_eq!(rng.log, expected);
        // The phantom consumed nothing: the counted
        // stream ends where the mirror (which never
        // drew a float) ends.
        assert_eq!(rng.inner.clone().next_long(),
                   mirror.next_long());
        // Y-before-filter, pinned positionally: index
        // 2 is the rejected attempt's y draw, index 3
        // its filter verdict; the log ends on the
        // gate-failure filter with no body draw after.
        assert_eq!(rng.log.len(), 14);
        assert!(matches!(rng.log[2],
            CountingEvent::Bound(129, _)));
        assert!(matches!(rng.log[3],
            CountingEvent::Filter("sparse", 48, false)));
        assert!(matches!(rng.log[13],
            CountingEvent::Filter("sparse", 23, true)));
        assert_eq!(counted_bound_count(&rng.log, 17), 6);
        assert_eq!(counted_bound_count(&rng.log, 129), 3);
        assert_eq!(counted_bound_count(&rng.log, 12), 1);
        assert_eq!(counted_bound_count(&rng.log, 4), 0);
        assert_eq!(rng.log.iter().filter(|event| {
            matches!(event, CountingEvent::PhantomFloat)
        }).count(), 1);
        assert_eq!(rng.log.iter().filter(|event| {
            matches!(event, CountingEvent::Float(_))
        }).count(), 0);
        assert_eq!(rng.log.iter().filter(|event| {
            matches!(event, CountingEvent::Filter(..))
        }).count(), 3);
        assert!(rng.log.iter().all(|event| !matches!(
            event,
            CountingEvent::SetSeed(_)
                | CountingEvent::Int(_)
                | CountingEvent::Long(_)
                | CountingEvent::Boolean(_)
                | CountingEvent::Double(_)
                | CountingEvent::Gaussian(_))));
    }

    #[test]
    fn non_air_origin_places_nothing() {
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            1.0, (8, 63, 8), &mut rng, ground, |_, _| 64)
            .expect("no error");
        assert!(!out.placed);
        assert!(out.cells.is_empty());
        // Gate failure precedes Horizon's first draw:
        // the caller's shared decoration stream must
        // not shift for the next attempt.
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn unplantable_ground_records_attempt_only() {
        // Horizon semantics: air origin + failed survival
        // returns placed=true with zero writes.
        let stone = |_x: i32, y: i32, _z: i32| {
            if y <= 63 { Some("stone") } else { None }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            1.0, (8, 64, 8), &mut rng, stone, |_, _| 64)
            .expect("no error");
        assert!(out.placed);
        assert!(out.cells.is_empty());
        // Survival-gate failure also draws nothing --
        // no height, podzol float or radius -- even
        // at probability 1.0 on the dense arm.
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn obstacle_truncates_stalk_and_takes_cap() {
        // Stone ceiling at y=66: trunk writes 64,65 then
        // stops; height drawn >= 5 but only 2 written, so
        // no caps (written < 3) and ceiling untouched.
        let ceiling = |_x: i32, y: i32, _z: i32| {
            if y == 63 {
                Some("grass_block")
            } else if y < 63 || y == 66 {
                Some("stone")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            0.0, (8, 64, 8), &mut rng, ceiling, |_, _| 64)
            .expect("bamboo places");
        assert!(out.placed);
        let ys: Vec<i32> = out.cells.iter().map(|c| c.pos.1)
            .collect();
        assert_eq!(ys, vec![64, 65]);
    }

    #[test]
    fn truncated_stalk_keeps_podzol_disc_first() {
        // Dense-arm pair to the probability-0.0
        // truncation above: the ceiling stops the
        // trunk at 2 cells (no caps), but Horizon's
        // already-written podzol disc is retained
        // verbatim (Horizon owns the writes; no local
        // guard drops them for a short stalk). Every
        // podzol cell still precedes both trunk cells,
        // the ceiling cell is never written, and the
        // stream advances by exactly height + float
        // + radius (probability 1.0 always scatters).
        let ceiling = |_x: i32, y: i32, _z: i32| {
            if y == 63 {
                Some("grass_block")
            } else if y < 63 || y == 66 {
                Some("stone")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            1.0, (8, 64, 8), &mut rng, ceiling, |_, _| 64)
            .expect("truncated dense bamboo places");
        assert!(out.placed);
        let mut expect = LegacyRandom::new(5);
        let _ = expect.next_int_bound(12);
        assert!(expect.next_float() < 1.0);
        let radius = expect.next_int_bound(4).expect("positive bound") + 1;
        assert_eq!(rng.next_long(), expect.next_long());
        let mut want_podzol = Vec::new();
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx * dx + dz * dz <= radius * radius {
                    want_podzol.push((8 + dx, 63, 8 + dz));
                }
            }
        }
        let got_podzol: Vec<_> = out.cells.iter()
            .filter(|c| c.name == "minecraft:podzol")
            .map(|c| c.pos).collect();
        assert_eq!(got_podzol, want_podzol,
                   "radius {radius}");
        // Disc first, then exactly the two plain
        // trunk cells; no cap overwrites, no write
        // at the ceiling y=66.
        assert!(out.cells[..want_podzol.len()].iter()
            .all(|c| c.name == "minecraft:podzol"));
        let bamboo = &out.cells[want_podzol.len()..];
        assert_eq!(bamboo.iter().map(|c| c.pos)
                       .collect::<Vec<_>>(),
                   vec![(8, 64, 8), (8, 65, 8)]);
        for cell in bamboo {
            assert_eq!(cell.name, "minecraft:bamboo");
            assert_eq!(state(cell, "bamboo_leaf_size"),
                       Some(&StateValue::Str(
                           "no_leaves".into())));
            assert_eq!(state(cell, "age_bit"),
                       Some(&StateValue::Int(0)));
        }
        assert_eq!(out.cells.len(),
                   want_podzol.len() + 2);
    }

    #[test]
    fn one_cell_truncated_stalk_keeps_podzol_no_caps() {
        // Lower boundary pair to the 2- and 3-cell
        // cases: stone ceiling at y=65 truncates the
        // trunk to the single origin cell. That one
        // plain cell is still a bamboo write, so the
        // probability-1 podzol disc is retained ahead
        // of it (Horizon's writes cross verbatim), but
        // written < 3 means no
        // cap overwrites the ceiling cell, and the
        // stream advances by exactly height + float
        // + radius.
        let ceiling = |_x: i32, y: i32, _z: i32| {
            if y == 63 {
                Some("grass_block")
            } else if y < 63 || y == 65 {
                Some("stone")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            1.0, (8, 64, 8), &mut rng, ceiling, |_, _| 64)
            .expect("one-cell dense bamboo places");
        assert!(out.placed);
        let mut expect = LegacyRandom::new(5);
        let _ = expect.next_int_bound(12);
        assert!(expect.next_float() < 1.0);
        let radius = expect.next_int_bound(4).expect("positive bound") + 1;
        assert_eq!(rng.next_long(), expect.next_long());
        let mut want_podzol = Vec::new();
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx * dx + dz * dz <= radius * radius {
                    want_podzol.push((8 + dx, 63, 8 + dz));
                }
            }
        }
        assert!(out.cells[..want_podzol.len()].iter()
            .all(|c| c.name == "minecraft:podzol"));
        assert_eq!(
            out.cells[..want_podzol.len()].iter()
                .map(|c| c.pos).collect::<Vec<_>>(),
            want_podzol, "radius {radius}");
        // Exactly one bamboo cell after the disc: the
        // plain origin trunk, no cap writes at all.
        let bamboo = &out.cells[want_podzol.len()..];
        assert_eq!(bamboo.len(), 1, "{out:?}");
        assert_eq!(bamboo[0].pos, (8, 64, 8));
        assert_eq!(bamboo[0].name, "minecraft:bamboo");
        assert_eq!(state(&bamboo[0], "bamboo_leaf_size"),
                   Some(&StateValue::Str(
                       "no_leaves".into())));
        assert_eq!(state(&bamboo[0], "age_bit"),
                   Some(&StateValue::Int(0)));
        assert!(out.cells.iter().all(|c| c.pos.1 != 65),
                "{out:?}");
    }

    #[test]
    fn exactly_three_trunk_cells_still_take_caps() {
        // Boundary pair to the 2-cell case above: the
        // cap gate is written >= 3, not > 3. Stone
        // ceiling at y=67 truncates the trunk to
        // exactly 64,65,66, so all three caps still
        // fire: large/stage-1 overwrites the ceiling
        // cell 67, then large/stage-0 and small/stage-0
        // overwrite 66 and 65, leaving only 64 as plain
        // trunk. Exact write order pins both.
        let ceiling = |_x: i32, y: i32, _z: i32| {
            if y == 63 {
                Some("grass_block")
            } else if y < 63 || y == 67 {
                Some("stone")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            0.0, (8, 64, 8), &mut rng, ceiling, |_, _| 64)
            .expect("bamboo places");
        assert!(out.placed);
        let ys: Vec<i32> = out.cells.iter().map(|c| c.pos.1)
            .collect();
        assert_eq!(ys, vec![64, 65, 66, 67, 66, 65]);
        for (y, leaf_size, age_bit) in [
            (67, "large_leaves", 1),
            (66, "large_leaves", 0),
            (65, "small_leaves", 0),
            (64, "no_leaves", 0),
        ] {
            let cell = final_at(&out, (8, y, 8)).unwrap();
            assert_eq!(cell.name, "minecraft:bamboo",
                       "y {y}");
            assert_eq!(state(cell, "bamboo_leaf_size"),
                       Some(&StateValue::Str(
                           leaf_size.into())), "y {y}");
            assert_eq!(state(cell, "age_bit"),
                       Some(&StateValue::Int(age_bit)),
                       "y {y}");
            assert_eq!(
                state(cell, "bamboo_stalk_thickness"),
                Some(&StateValue::Str("thick".into())),
                "y {y}");
        }
    }

    #[test]
    fn trunk_cap_stage_sequence_for_every_truncation() {
        // Sweep every written-trunk count 1..=16 at the
        // maximum drawn height (16, found by probing
        // the seed range that covers all heights
        // above): a stone ceiling one cell above the
        // written trunk stops the walk there (at 16
        // the walk ends on its own, same stopping
        // cell). The 1/2/3/4-cell cases above pin
        // single points; this pins the whole gate:
        // below 3 no cap touches the ceiling, at 3+
        // exactly three caps fire in order --
        // large/stage-1 onto the ceiling cell, then
        // large/stage-0, small/stage-0 downward --
        // however much plain trunk sits below them,
        // and stage 1 (age_bit 1) occurs exactly
        // once in the final column, on the top cell
        // only: trunk and lower caps stay stage 0.
        // Truncation and caps draw no RNG at any
        // written count (sparse arm: height only).
        let seed = (-8i64..=24)
            .find(|&seed| {
                let mut probe = LegacyRandom::new(seed);
                probe.next_int_bound(12).expect("positive bound") + 5 == 16
            })
            .expect("a height-16 seed in -8..=24");
        let want = |leaf: &str, age_bit: i64| {
            vec![
                ("age_bit".to_string(),
                 StateValue::Int(age_bit)),
                ("bamboo_leaf_size".to_string(),
                 StateValue::Str(leaf.into())),
                ("bamboo_stalk_thickness".to_string(),
                 StateValue::Str("thick".into())),
            ]
        };
        for written in 1..=16i32 {
            let ceiling_y = 64 + written;
            let ceiling = move |x: i32, y: i32, z: i32| {
                if y == 63 {
                    Some("grass_block")
                } else if y < 63
                    || (x == 8 && z == 8
                        && y == ceiling_y)
                {
                    Some("stone")
                } else {
                    None
                }
            };
            let mut rng = LegacyRandom::new(seed);
            let out = horizon_bamboo_place(
                0.0, (8, 64, 8), &mut rng, ceiling,
                |_, _| 64)
                .expect("truncated bamboo places");
            assert!(out.placed, "written {written}");
            assert!(out.cells.iter().all(|c| {
                c.name == "minecraft:bamboo"
                    && c.pos.0 == 8 && c.pos.2 == 8
            }), "written {written} {out:?}");

            // Exact write order: plain stage-0 trunk
            // upward, then the three caps downward
            // from the stopping cell (3+ only).
            let mut want_writes: Vec<_> = (0..written)
                .map(|i| {
                    ((8, 64 + i, 8),
                     want("no_leaves", 0))
                })
                .collect();
            if written >= 3 {
                want_writes.extend([
                    ((8, ceiling_y, 8),
                     want("large_leaves", 1)),
                    ((8, ceiling_y - 1, 8),
                     want("large_leaves", 0)),
                    ((8, ceiling_y - 2, 8),
                     want("small_leaves", 0)),
                ]);
            }
            assert_eq!(
                out.cells.iter()
                    .map(|c| {
                        (c.pos,
                         c.bedrock_states.clone())
                    })
                    .collect::<Vec<_>>(),
                want_writes, "written {written}");

            // Final column, bottom to top: plain
            // trunk, then (at 3+) small/large/large
            // caps; the ceiling cell is a final cell
            // iff the caps fired.
            let finals = out.final_cells();
            assert_eq!(
                finals.len(),
                written as usize
                    + usize::from(written >= 3),
                "written {written}");
            let plain = if written >= 3 {
                written - 2
            } else {
                written
            };
            let mut want_finals: Vec<_> = (0..plain)
                .map(|i| {
                    (64 + i, want("no_leaves", 0))
                })
                .collect();
            if written >= 3 {
                want_finals.extend([
                    (ceiling_y - 2,
                     want("small_leaves", 0)),
                    (ceiling_y - 1,
                     want("large_leaves", 0)),
                    (ceiling_y,
                     want("large_leaves", 1)),
                ]);
            }
            assert_eq!(
                finals.iter()
                    .map(|c| {
                        (c.pos.1,
                         c.bedrock_states.clone())
                    })
                    .collect::<Vec<_>>(),
                want_finals, "written {written}");
            // Stage tally: age_bit 1 exactly once at
            // 3+ (the top cap), never below 3.
            assert_eq!(
                finals.iter().filter(|c| {
                    state(c, "age_bit")
                        == Some(&StateValue::Int(1))
                }).count(),
                usize::from(written >= 3),
                "written {written}");
            if written >= 3 {
                let top = finals.last()
                    .expect("capped final column");
                assert_eq!(top.pos, (8, ceiling_y, 8),
                           "written {written}");
                assert_eq!(
                    state(top, "age_bit"),
                    Some(&StateValue::Int(1)),
                    "written {written}");
            }
            // Stream: exactly the height draw, at
            // every written count.
            let mut expect = LegacyRandom::new(seed);
            let _ = expect.next_int_bound(12);
            assert_eq!(rng.next_long(),
                       expect.next_long(),
                       "written {written}");
        }
    }

    #[test]
    fn invalid_probability_errors_without_rng() {
        // Every invalid class, including one ulp past
        // each endpoint: validation precedes Horizon's
        // first draw, so none of them shifts the shared
        // stream (a clamped 1.0+ulp or a sign-negative
        // subnormal would silently place instead).
        let mut rng = LegacyRandom::new(5);
        for probability in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            1.5,
            f32::from_bits(1.0f32.to_bits() + 1),
            -f32::from_bits(1),
            -1.0,
        ] {
            let err = horizon_bamboo_place(
                probability, (8, 64, 8), &mut rng, ground,
                |_, _| 64)
                .unwrap_err();
            assert!(err.contains(
                "invalid bamboo probability"),
                "probability {probability}: {err}");
        }
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn deterministic_for_same_seed() {
        let run = || {
            let mut rng = LegacyRandom::new(42);
            horizon_bamboo_place(
                0.2, (8, 64, 8), &mut rng, ground, |_, _| 64)
                .expect("bamboo places")
        };
        assert_eq!(run(), run());
    }

    #[test]
    fn cap_overwrites_obstacle_stopping_cell() {
        // Horizon semantics: trunk writes 64..=67, stops
        // at the stone ceiling y=68, and because >= 3
        // cells were written the first cap (large/stage-1)
        // overwrites that obstacle cell; the other caps
        // overwrite 67 and 66. Final cells, last wins.
        let ceiling = |_x: i32, y: i32, _z: i32| {
            if y == 63 {
                Some("grass_block")
            } else if y < 63 || y == 68 {
                Some("stone")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            0.0, (8, 64, 8), &mut rng, ceiling, |_, _| 64)
            .expect("bamboo places");
        assert!(out.placed);
        let cap = final_at(&out, (8, 68, 8)).unwrap();
        assert_eq!(cap.name, "minecraft:bamboo");
        assert_eq!(state(cap, "bamboo_leaf_size"),
                   Some(&StateValue::Str("large_leaves".into())));
        assert_eq!(state(cap, "age_bit"),
                   Some(&StateValue::Int(1)));
        // No final cell above the overwritten ceiling.
        assert!(out.cells.iter().all(|c| c.pos.1 <= 68));
    }

    #[test]
    fn podzol_disc_skips_non_replaceable_surface() {
        // Sand at (9, 63, 8) is inside every radius >= 1
        // disc but is not beneath-bamboo-podzol-replaceable,
        // so it is never written; grass cells are.
        let mixed = |x: i32, y: i32, z: i32| {
            if y == 63 && x == 9 && z == 8 {
                Some("sand")
            } else if y == 63 {
                Some("grass_block")
            } else if y < 63 {
                Some("dirt")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            1.0, (8, 64, 8), &mut rng, mixed, |_, _| 64)
            .expect("bamboo places");
        assert!(out.cells.iter()
            .all(|c| c.pos != (9, 63, 8)), "{out:?}");
        assert!(out.cells.iter()
            .any(|c| c.name == "minecraft:podzol"));
        // Exactly the disc minus the sand cell: the
        // skip drops that one member only, never a
        // whole row/ring or the rest of the disc.
        let mut expect = LegacyRandom::new(5);
        let _ = expect.next_int_bound(12);
        assert!(expect.next_float() < 1.0);
        let radius = expect.next_int_bound(4).expect("positive bound") + 1;
        let mut want_podzol = Vec::new();
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx * dx + dz * dz <= radius * radius
                    && (dx, dz) != (1, 0)
                {
                    want_podzol.push((8 + dx, 63, 8 + dz));
                }
            }
        }
        let got_podzol: Vec<_> = out.cells.iter()
            .filter(|c| c.name == "minecraft:podzol")
            .map(|c| c.pos).collect();
        assert_eq!(got_podzol, want_podzol,
                   "radius {radius}");
    }

    #[test]
    fn prefixed_names_and_dirt_tag_ground_survive() {
        // Caller names may carry the minecraft: prefix,
        // and muddy_mangrove_roots (dirt tag) is
        // plantable-on.
        let ground = |_x: i32, y: i32, _z: i32| {
            if y == 63 {
                Some("minecraft:muddy_mangrove_roots")
            } else if y < 63 {
                Some("minecraft:dirt")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            0.0, (8, 64, 8), &mut rng, ground, |_, _| 64)
            .expect("bamboo places");
        assert!(out.placed);
        assert!(out.cells.len() >= 8, "{out:?}");
        assert!(bamboo_survives_on("muddy_mangrove_roots"));
        assert!(!bamboo_survives_on("farmland"));
        assert!(!bamboo_survives_on("stone"));
    }

    #[test]
    fn suspicious_gravel_is_plantable_ground() {
        // supports_bamboo (src/items.rs soil_supports):
        // gravel incl. suspicious_gravel, so a stalk
        // survives/places on it like plain gravel.
        assert!(bamboo_survives_on("suspicious_gravel"));
        let ground = |_x: i32, y: i32, _z: i32| {
            if y <= 63 {
                Some("suspicious_gravel")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            0.0, (8, 64, 8), &mut rng, ground, |_, _| 64)
            .expect("bamboo places on suspicious gravel");
        assert!(out.placed);
        assert!(out.cells.len() >= 8, "{out:?}");
        assert!(out.cells.iter()
            .all(|c| c.name == "minecraft:bamboo"));
    }

    #[test]
    fn suspicious_sand_takes_no_podzol_disc() {
        // Plantable (whole `#minecraft:sand` tag in
        // bamboo_plantable_on / supports_bamboo) but
        // not in beneath_bamboo_podzol_replaceable,
        // so even a probability-1 disc leaves
        // suspicious_sand unreplaced while the stalk
        // still places on it.
        assert!(bamboo_survives_on("suspicious_sand"));
        let ground = |_x: i32, y: i32, _z: i32| {
            if y <= 63 {
                Some("suspicious_sand")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            1.0, (8, 64, 8), &mut rng, ground, |_, _| 64)
            .expect("bamboo places on suspicious sand");
        assert!(out.placed);
        assert!(out.cells.len() >= 8, "{out:?}");
        assert!(out.cells.iter()
            .all(|c| c.name == "minecraft:bamboo"),
            "{out:?}");
    }

    #[test]
    fn negative_zero_probability_is_zero() {
        // -0.0 must behave as 0.0 (no podzol), not as a
        // Horizon decode error -- and it must take the
        // sparse arm's stream, not just produce the
        // same cells: normalising to +0.0 is what
        // suppresses Horizon's phantom podzol float,
        // so a sign-sensitive zero check would still
        // write a bare stalk while silently shifting
        // the shared decoration stream by one float.
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            -0.0, (8, 64, 8), &mut rng, ground, |_, _| 64)
            .expect("-0.0 places like 0.0");
        assert!(out.placed);
        assert!(out.cells.iter()
            .all(|c| c.name == "minecraft:bamboo"));
        // Identical outcome to the +0.0 arm, and the
        // stream advanced by exactly the height draw.
        let mut plus_rng = LegacyRandom::new(5);
        let plus = horizon_bamboo_place(
            0.0, (8, 64, 8), &mut plus_rng, ground,
            |_, _| 64)
            .expect("0.0 places");
        assert_eq!(out, plus);
        let mut expect = LegacyRandom::new(5);
        let _ = expect.next_int_bound(12);
        let actual_next = rng.next_long();
        assert_eq!(actual_next, expect.next_long());
        assert_eq!(actual_next, plus_rng.next_long());
        // Discriminates for this seed: consuming the
        // phantom float after the height draw would
        // land the shared stream elsewhere.
        let mut with_float = LegacyRandom::new(5);
        let _ = with_float.next_int_bound(12);
        let _ = with_float.next_float();
        assert_ne!(actual_next, with_float.next_long());
    }

    #[test]
    fn unknown_state_ids_are_not_invented_bamboo() {
        // Ids outside the 12-state bamboo range (and the
        // podzol soil) drop instead of decoding as a
        // stalk with a wrapped age/leaves/stage.
        assert!(bedrock_cell(
            (0, 0, 0), BlockStateId(ID_BAMBOO_BASE + 12))
            .is_none());
        assert!(bedrock_cell(
            (0, 0, 0), BlockStateId(u32::MAX)).is_none());
        assert_eq!(
            state_name(BlockStateId(ID_BAMBOO_BASE + 12)),
            "stone");
        // Every in-range id still decodes, with the exact
        // thickness x age_bit x leaves combination for
        // its Java (age, leaves, stage): age alone
        // decides thin/thick, stage alone age_bit, and
        // leaves alone leaf size -- no cross-talk, so
        // e.g. thick + age_bit 0 and thin + age_bit 1
        // both exist and stay distinct. Table order is
        // registry order (age x leaves x stage), i.e.
        // row n is state id ID_BAMBOO_BASE + n.
        let combos: [(u32, usize, u32, &str, &str); 12] = [
            (0, 0, 0, "thin", "no_leaves"),
            (0, 0, 1, "thin", "no_leaves"),
            (0, 1, 0, "thin", "small_leaves"),
            (0, 1, 1, "thin", "small_leaves"),
            (0, 2, 0, "thin", "large_leaves"),
            (0, 2, 1, "thin", "large_leaves"),
            (1, 0, 0, "thick", "no_leaves"),
            (1, 0, 1, "thick", "no_leaves"),
            (1, 1, 0, "thick", "small_leaves"),
            (1, 1, 1, "thick", "small_leaves"),
            (1, 2, 0, "thick", "large_leaves"),
            (1, 2, 1, "thick", "large_leaves"),
        ];
        let mut seen: Vec<BambooCell> = Vec::new();
        for (n, &(age, leaves, stage, thickness, leaf_size))
            in combos.iter().enumerate()
        {
            assert_eq!(
                bamboo_state_id(age, leaves, stage),
                ID_BAMBOO_BASE + n as u32,
                "age {age} leaves {leaves} stage {stage}");
            let cell = bedrock_cell(
                (1, 2, 3),
                BlockStateId(ID_BAMBOO_BASE + n as u32))
                .unwrap();
            assert_eq!(cell.pos, (1, 2, 3), "combo {n}");
            assert_eq!(cell.name, "minecraft:bamboo",
                       "combo {n}");
            // Exact states, exact order, nothing extra.
            assert_eq!(
                cell.bedrock_states,
                vec![
                    ("age_bit".to_string(),
                     StateValue::Int(stage as i64)),
                    ("bamboo_leaf_size".to_string(),
                     StateValue::Str(leaf_size.into())),
                    ("bamboo_stalk_thickness".to_string(),
                     StateValue::Str(thickness.into())),
                ],
                "age {age} leaves {leaves} stage {stage}");
            assert!(
                !seen.iter().any(|c: &BambooCell|
                    c.bedrock_states == cell.bedrock_states),
                "duplicate combo {n}");
            seen.push(cell);
        }
        assert_eq!(seen.len(), 12);
        // Axis tallies: each thickness and each age_bit
        // covers half the cube, each leaf size a third.
        for (thickness, want) in [("thin", 6), ("thick", 6)] {
            assert_eq!(
                seen.iter().filter(|c|
                    state(c, "bamboo_stalk_thickness")
                        == Some(&StateValue::Str(
                            thickness.into()))).count(),
                want, "thickness {thickness}");
        }
        for (age_bit, want) in [(0, 6), (1, 6)] {
            assert_eq!(
                seen.iter().filter(|c|
                    state(c, "age_bit")
                        == Some(&StateValue::Int(age_bit)))
                    .count(),
                want, "age_bit {age_bit}");
        }
        for (leaf_size, want) in [
            ("no_leaves", 4),
            ("small_leaves", 4),
            ("large_leaves", 4),
        ] {
            assert_eq!(
                seen.iter().filter(|c|
                    state(c, "bamboo_leaf_size")
                        == Some(&StateValue::Str(
                            leaf_size.into()))).count(),
                want, "leaf size {leaf_size}");
        }
    }

    #[test]
    fn origin_at_min_y_rejected_without_panic() {
        // Origin at i32::MIN: the origin-edge gate
        // rejects it before the body, so the survival
        // read below (which would wrap) never runs and
        // no RNG is drawn.
        let air = |_x: i32, _y: i32, _z: i32| None;
        let mut rng = LegacyRandom::new(5);
        let mut expect = rng.clone();
        let err = horizon_bamboo_place(
            0.0, (8, i32::MIN, 8), &mut rng, air, |_, _| 64)
            .expect_err("edge origin rejected");
        assert!(err.contains(
            "within 4096 of an i32 extreme"), "{err}");
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn density_arm_from_bedrock_biome_id() {
        use BambooDensity::*;
        // Dense: bamboo jungle AND its hills (both
        // carry the `bamboo` + `jungle` tags).
        assert_eq!(BambooDensity::from_bedrock_biome_id(48),
                   BambooJungle);
        assert_eq!(BambooDensity::from_bedrock_biome_id(49),
                   BambooJungle);
        // Sparse: jungle, jungle hills, sparse jungle.
        for id in [21, 22, 23] {
            assert_eq!(
                BambooDensity::from_bedrock_biome_id(id),
                Jungle, "biome {id}");
        }
        // Everything else: no bamboo rule.
        for id in [0, 1, 20, 24, 47, 50, 140, -1] {
            assert_eq!(
                BambooDensity::from_bedrock_biome_id(id),
                None, "biome {id}");
        }
    }

    #[test]
    fn density_arm_exact_over_full_id_sweep() {
        // The sampled pin above cannot catch a range
        // arm (e.g. `21..=49` sparse, or dense from 48
        // upward) that silently gives every biome
        // between/after the jungle ids a bamboo rule.
        // Sweep well past every Bedrock id: exactly
        // two dense, three sparse, rest None, with the
        // i32 extremes also None (no wrap into an arm).
        use BambooDensity::*;
        let mut dense = Vec::new();
        let mut sparse = Vec::new();
        for id in -16..=512 {
            match BambooDensity::from_bedrock_biome_id(id) {
                BambooJungle => dense.push(id),
                Jungle => sparse.push(id),
                None => {}
            }
        }
        assert_eq!(dense, vec![48, 49]);
        assert_eq!(sparse, vec![21, 22, 23]);
        for id in [i32::MIN, i32::MAX] {
            assert_eq!(
                BambooDensity::from_bedrock_biome_id(id),
                None, "biome {id}");
        }
        // Noise-cell division truncates toward zero
        // even at the i32 extremes (floor would give
        // -26843546 for MIN, an abs/cast slip would
        // panic or flip the sign).
        assert_eq!(bamboo_noise_cell(i32::MAX, i32::MIN),
                   (26_843_545, -26_843_545));
        assert_eq!(bamboo_noise_cell(i32::MIN, i32::MAX),
                   (-26_843_545, 26_843_545));
    }

    #[test]
    fn jungle_iterations_formula_and_clamp() {
        // ceil((noise + 0.3) * 160), clamped to 15..=160.
        // The probe noises here and below are synthetic
        // inputs chosen from the formula's algebra; none
        // is a sampled `query.noise` value, a Horizon
        // NormalNoise sample, or an observed BDS count,
        // and no range/distribution for either noise
        // source is asserted by these tests.
        assert_eq!(bamboo_jungle_iterations(0.0), Some(48));
        // Exact edge, not the old f32-rounded one:
        // 0.2f32 is slightly above decimal 0.2, so the
        // exact product is 80.00000047... and ceil is
        // 81 (f32 intermediate rounding gave 80).
        assert_eq!(bamboo_jungle_iterations(0.2), Some(81));
        assert_eq!(bamboo_jungle_iterations(-0.05), Some(40));
        // Ceil, not round/floor: 48.16 -> 49.
        assert_eq!(bamboo_jungle_iterations(0.001), Some(49));
        // Saturation at both ends.
        assert_eq!(bamboo_jungle_iterations(0.7), Some(160));
        assert_eq!(bamboo_jungle_iterations(5.0), Some(160));
        assert_eq!(bamboo_jungle_iterations(-0.3), Some(15));
        assert_eq!(bamboo_jungle_iterations(-5.0), Some(15));
        // Just above the floor: (0.095) * 160 = 15.2,
        // ceil 16, so the clamp does not engage.
        assert_eq!(bamboo_jungle_iterations(-0.205), Some(16));
        // Extreme finite noise saturates through the
        // clamp instead of overflowing the cast.
        assert_eq!(bamboo_jungle_iterations(f32::MAX),
                   Some(160));
        assert_eq!(bamboo_jungle_iterations(f32::MIN),
                   Some(15));
        assert_eq!(bamboo_jungle_iterations(-0.0),
                   bamboo_jungle_iterations(0.0));
        // Non-finite noise invents no count.
        assert_eq!(bamboo_jungle_iterations(f32::NAN), None);
        assert_eq!(bamboo_jungle_iterations(f32::INFINITY),
                   None);
        assert_eq!(bamboo_jungle_iterations(f32::NEG_INFINITY),
                   None);
    }

    #[test]
    fn jungle_iterations_exact_at_ceil_edges() {
        // Boundary probes for the exact evaluation
        // (`48 + ceil(160 * noise)`): binary-exact
        // noises whose exact product is an integer
        // must ceil to that integer, not one above it
        // as the old f32 intermediate rounding did
        // (-0.1875 -> 19, -0.15625 -> 24 there).
        assert_eq!(bamboo_jungle_iterations(-0.1875),
                   Some(18));
        assert_eq!(bamboo_jungle_iterations(-0.15625),
                   Some(23));
        assert_eq!(bamboo_jungle_iterations(0.09375),
                   Some(63));
        // One f32 ulp either side of an exact edge:
        // above it the ceil steps up, below it the
        // count stays on the edge value.
        let edge = 0.09375f32;
        assert_eq!(
            bamboo_jungle_iterations(
                f32::from_bits(edge.to_bits() + 1)),
            Some(64));
        assert_eq!(
            bamboo_jungle_iterations(
                f32::from_bits(edge.to_bits() - 1)),
            Some(63));
        // Just under an integer product from the
        // decimal side: -0.2f32 is slightly below
        // decimal -0.2, exact product just under 16,
        // ceil 16 (f32 rounding gave 17).
        assert_eq!(bamboo_jungle_iterations(-0.2), Some(16));
        // Subnormal edge at zero: the smallest
        // positive noise is above the 48 edge, so 49;
        // its negative mirror is below it, so 48.
        assert_eq!(
            bamboo_jungle_iterations(f32::from_bits(1)),
            Some(49));
        assert_eq!(
            bamboo_jungle_iterations(
                f32::from_bits(0x8000_0001)),
            Some(48));
        // Every binary-exact edge m/32 (exact product
        // 48 + 5m) lands on its integer, clamped.
        for m in -8..=24 {
            let noise = m as f32 / 32.0;
            let expect = (48 + 5 * m).clamp(
                BAMBOO_JUNGLE_MIN_ITERATIONS as i32,
                BAMBOO_JUNGLE_MAX_ITERATIONS as i32) as u32;
            assert_eq!(bamboo_jungle_iterations(noise),
                       Some(expect), "noise {noise}");
        }
    }

    #[test]
    fn probability_json_round_trips_exact_bits() {
        // Horizon's decode parses the JSON number as
        // f64 and casts to f32; the emitted text must
        // survive that double rounding with the exact
        // bits, at the boundaries as well as at the
        // dense arm's 0.2.
        assert_eq!(bamboo_probability_json(0.2),
                   "{\"probability\":2.000000030e-1}");
        let dense = BAMBOO_PODZOL_PROBABILITY;
        for probability in [
            0.0,
            f32::from_bits(1),
            f32::from_bits(2),
            f32::from_bits(dense.to_bits() - 1),
            dense,
            f32::from_bits(dense.to_bits() + 1),
            1.0 / 3.0,
            0.5,
            f32::from_bits(1.0f32.to_bits() - 1),
            1.0,
        ] {
            let json = bamboo_probability_json(probability);
            let text = json
                .strip_prefix("{\"probability\":")
                .and_then(|t| t.strip_suffix('}'))
                .expect("probability json shape");
            let parsed = text.parse::<f64>()
                .expect("probability parses as f64") as f32;
            assert_eq!(parsed.to_bits(),
                       probability.to_bits(),
                       "probability {probability} via {json}");
        }
    }

    #[test]
    fn probability_json_negative_zero_is_not_sign_negative() {
        // -0.0 passes range validation but Horizon's
        // `from_json` rejects any sign-negative
        // probability; the boundary spelling must be
        // +0.0 so the sparse arm can never decode-error.
        assert_eq!(bamboo_probability_json(-0.0),
                   bamboo_probability_json(0.0));
        assert_eq!(bamboo_probability_json(-0.0),
                   "{\"probability\":0.000000000e0}");
    }

    #[test]
    fn noise_cell_truncates_toward_zero() {
        assert_eq!(bamboo_noise_cell(0, 0), (0, 0));
        assert_eq!(bamboo_noise_cell(79, 80), (0, 1));
        assert_eq!(bamboo_noise_cell(400, -400), (5, -5));
        // Toward zero, not floor: -81 is cell -1, not -2.
        assert_eq!(bamboo_noise_cell(-1, -79), (0, 0));
        assert_eq!(bamboo_noise_cell(-80, -81), (-1, -1));
        assert_eq!(bamboo_noise_cell(-159, -160), (-1, -2));
        // Cell 0 is double-width: every chunk origin
        // from -64 to 64 shares it (9 origins, not 5).
        for origin in (-64..=64).step_by(16) {
            assert_eq!(bamboo_noise_cell(origin, origin),
                       (0, 0), "origin {origin}");
        }
        assert_eq!(bamboo_noise_cell(80, -80), (1, -1));
    }

    #[test]
    fn jungle_iterations_monotone_and_bounded() {
        // Sweep across and beyond the clamp knees: the
        // count never leaves 15..=160 and never decreases
        // as noise rises.
        let mut previous = BAMBOO_JUNGLE_MIN_ITERATIONS;
        for step in -200..=200 {
            let noise = step as f32 / 100.0;
            let count = bamboo_jungle_iterations(noise)
                .expect("finite noise");
            assert!((BAMBOO_JUNGLE_MIN_ITERATIONS
                ..=BAMBOO_JUNGLE_MAX_ITERATIONS)
                .contains(&count), "noise {noise}");
            assert!(count >= previous, "noise {noise}");
            previous = count;
        }
        assert_eq!(previous, BAMBOO_JUNGLE_MAX_ITERATIONS);
    }

    #[test]
    fn density_attempts_histogram_bounds() {
        // Exact attempt-count histogram over a
        // binary-exact noise grid, noise = m / 512 for
        // m in -512..=512 (1025 samples, -1.0..=1.0):
        // every sample is exact in f32 and
        // 160 * noise = 5m / 16 is exact, so the bucket
        // sizes below are derived from the formula, not
        // fitted. Dense support is exactly 15..=160 —
        // no bucket outside the clamp and none missing
        // inside it. Saturation sizes pin the knees:
        // raw count <= 15 iff m <= -106 (407 samples)
        // and >= 160 iff m >= 356 (157 samples), so a
        // clamp or ceil off-by-one moves them. Each
        // interior count 16..=159 owns a width-1/160
        // noise interval = 3.2 grid steps, hence 3 or 4
        // samples (115 buckets of 3, 29 of 4); a scale
        // error in the 160 factor breaks that split.
        // The sparse arm over the same grid is a single
        // bucket at the flat 16, noise never consulted.
        // Bounds are literals, not the constants, so
        // constant drift fails here too.
        use BambooDensity::*;
        assert_eq!(BAMBOO_JUNGLE_MIN_ITERATIONS, 15);
        assert_eq!(BAMBOO_JUNGLE_MAX_ITERATIONS, 160);
        assert_eq!(JUNGLE_BAMBOO_ITERATIONS, 16);
        let mut dense: BTreeMap<u32, usize> =
            BTreeMap::new();
        let mut sparse: BTreeMap<u32, usize> =
            BTreeMap::new();
        for m in -512..=512 {
            let noise = m as f32 / 512.0;
            let dense_count = bamboo_density_contract(
                BambooJungle, noise)
                .expect("finite noise")
                .iterations;
            *dense.entry(dense_count).or_default() += 1;
            let sparse_count = bamboo_density_contract(
                Jungle, noise)
                .expect("sparse ignores noise")
                .iterations;
            *sparse.entry(sparse_count).or_default() += 1;
        }
        assert_eq!(dense.values().sum::<usize>(), 1025);
        assert_eq!(dense.len(), 146);
        assert_eq!(
            dense.keys().copied().collect::<Vec<_>>(),
            (15..=160).collect::<Vec<_>>());
        assert_eq!(dense[&15], 407);
        assert_eq!(dense[&160], 157);
        let interior: Vec<usize> = (16..=159)
            .map(|count| dense[&count])
            .collect();
        assert!(interior.iter()
            .all(|&n| (3..=4).contains(&n)),
            "interior bucket sizes {interior:?}");
        assert_eq!(
            interior.iter().filter(|&&n| n == 3).count(),
            115);
        assert_eq!(
            interior.iter().filter(|&&n| n == 4).count(),
            29);
        assert_eq!(sparse, BTreeMap::from([(16, 1025)]));
    }

    #[test]
    fn noise_substitution_calibration_intervals() {
        // Calibration contract for the caller's noise
        // substitution (Horizon NormalNoise in place of
        // `query.noise`, no rescaling in this file):
        // every count 15..=160 is produced by a whole
        // width-1/160 noise interval, so a substitute
        // only has to land in the same interval as
        // `query.noise` to reproduce a chunk's count,
        // and each 1/160 of noise error costs exactly
        // one iteration until the clamp saturates.
        // Probes are interval midpoints derived by
        // inverting the BDS formula,
        // `(k - 0.5) / 160 - 0.3` — synthetic inputs,
        // not BDS measurements; the quarter-interval
        // offsets stay clear of the edges so f32
        // rounding of 0.3 cannot decide the result,
        // and the exact edge values are not pinned as
        // observed `query.noise` outputs.
        let step = 1.0 / 160.0;
        for count in BAMBOO_JUNGLE_MIN_ITERATIONS
            ..=BAMBOO_JUNGLE_MAX_ITERATIONS
        {
            let mid = (count as f32 - 0.5) / 160.0 - 0.3;
            for offset in [-step / 4.0, 0.0, step / 4.0] {
                assert_eq!(
                    bamboo_jungle_iterations(mid + offset),
                    Some(count),
                    "count {count} offset {offset}");
            }
            // One interval of substitution error moves
            // the count by one, saturating at the clamp
            // ends instead of wrapping past them.
            assert_eq!(
                bamboo_jungle_iterations(mid + step),
                Some((count + 1).min(
                    BAMBOO_JUNGLE_MAX_ITERATIONS)),
                "count {count} shifted up");
            assert_eq!(
                bamboo_jungle_iterations(mid - step),
                Some(count.saturating_sub(1).max(
                    BAMBOO_JUNGLE_MIN_ITERATIONS)),
                "count {count} shifted down");
        }
        // Sensitivity away from the ends, from the
        // count-48 midpoint: +-10/160 of noise error is
        // +-10 iterations (~160 * delta, pre-clamp).
        let mid48 = 47.5 / 160.0 - 0.3;
        assert_eq!(bamboo_jungle_iterations(mid48), Some(48));
        assert_eq!(
            bamboo_jungle_iterations(mid48 + 10.0 * step),
            Some(58));
        assert_eq!(
            bamboo_jungle_iterations(mid48 - 10.0 * step),
            Some(38));
    }

    #[test]
    fn density_contract_never_mixes_arms() {
        use BambooDensity::*;
        // Dense: noise count + podzol + heightmap y.
        assert_eq!(
            bamboo_density_contract(BambooJungle, 0.0),
            Some(BambooDensityContract {
                iterations: 48,
                podzol_probability: 0.2,
                attempt_y: Some(BambooAttemptY::Heightmap),
            }));
        // Non-finite noise: no contract invented.
        assert_eq!(
            bamboo_density_contract(BambooJungle, f32::NAN),
            Option::None);
        // Sparse: flat 16, no podzol, uniform y — and
        // noise (even NaN) is not consulted.
        for noise in [0.0, f32::NAN, f32::INFINITY] {
            assert_eq!(
                bamboo_density_contract(Jungle, noise),
                Some(BambooDensityContract {
                    iterations: 16,
                    podzol_probability: 0.0,
                    attempt_y: Some(
                        BambooAttemptY::
                            UniformZeroToTwiceHeightmap),
                }));
        }
        // No rule: zero attempts, no y mode.
        assert_eq!(
            bamboo_density_contract(None, f32::NAN),
            Some(BambooDensityContract {
                iterations: 0,
                podzol_probability: 0.0,
                attempt_y: Option::None,
            }));
        // Podzol/y are arm properties, not noise
        // properties: across a sweep including both
        // finite extremes, dense saturation clamps
        // only the count (15 at f32::MIN, 160 at
        // f32::MAX) and never flips to the sparse
        // arm's 0.0/uniform-y, while sparse/no-rule
        // stay byte-identical at every noise.
        for (noise, dense_iterations) in [
            (f32::MIN, 15),
            (-0.203125, 16),
            (0.0, 48),
            (f32::MAX, 160),
        ] {
            assert_eq!(
                bamboo_density_contract(BambooJungle, noise),
                Some(BambooDensityContract {
                    iterations: dense_iterations,
                    podzol_probability: 0.2,
                    attempt_y: Some(
                        BambooAttemptY::Heightmap),
                }),
                "dense noise {noise}");
            assert_eq!(
                bamboo_density_contract(Jungle, noise),
                Some(BambooDensityContract {
                    iterations: 16,
                    podzol_probability: 0.0,
                    attempt_y: Some(
                        BambooAttemptY::
                            UniformZeroToTwiceHeightmap),
                }),
                "sparse noise {noise}");
            assert_eq!(
                bamboo_density_contract(None, noise),
                Some(BambooDensityContract {
                    iterations: 0,
                    podzol_probability: 0.0,
                    attempt_y: Option::None,
                }),
                "no-rule noise {noise}");
        }
        // Even where the dense count coincides with
        // the sparse flat 16 (-0.203125: 48 +
        // ceil(-32.5) = 16), the contracts differ:
        // count equality must not collapse the arms.
        assert_ne!(
            bamboo_density_contract(BambooJungle, -0.203125),
            bamboo_density_contract(Jungle, -0.203125));
        // The percent scatter chance and the probability
        // are the same vanilla value in two units.
        assert_eq!(
            BAMBOO_PODZOL_SCATTER_CHANCE_PERCENT / 100.0,
            BAMBOO_PODZOL_PROBABILITY);
    }

    #[test]
    fn attempt_geometry_extents() {
        // Inclusive [0, 16]: offset 16 spills into the
        // neighbouring chunk column, unclamped.
        assert_eq!(bamboo_attempt_column(32, -48, 0, 0),
                   Some((32, -48)));
        assert_eq!(bamboo_attempt_column(32, -48, 16, 16),
                   Some((48, -32)));
        // Outside the extent or overflowing: no column.
        assert_eq!(bamboo_attempt_column(32, -48, 17, 0),
                   Option::None);
        assert_eq!(bamboo_attempt_column(32, -48, 0, -1),
                   Option::None);
        assert_eq!(
            bamboo_attempt_column(i32::MAX, 0, 16, 0),
            Option::None);
        // Presence gate covers the offset-16 spill
        // strip, not just the chunk's own 16x16: with
        // plains (1) everywhere in-chunk, a lone dense
        // column on the east spill column (48, z), the
        // south spill row (x, -32) or the corner
        // (48, -32) still makes the dense arm present.
        // (Origin 32,-48; own columns x 32..=47,
        // z -48..=-33.) A 16x16-only gate misses all
        // three and skips the arm.
        use BambooDensity::*;
        for spill in [(48, -40), (40, -32), (48, -32)] {
            assert!(bamboo_arm_present_in_attempt_footprint(
                32, -48, BambooJungle,
                |x, z| if (x, z) == spill { 48 } else { 1 }),
                "spill column {spill:?} must count");
        }
        // Sparse spill column: present for sparse only.
        let sparse_spill = |x: i32, z: i32| {
            if (x, z) == (48, -32) { 21 } else { 1 }
        };
        assert!(bamboo_arm_present_in_attempt_footprint(
            32, -48, Jungle, sparse_spill));
        assert!(!bamboo_arm_present_in_attempt_footprint(
            32, -48, BambooJungle, sparse_spill));
        // In-chunk match still counts; no match anywhere
        // in the 17x17 footprint does not; a match one
        // past the spill strip (offset 17) never counts.
        assert!(bamboo_arm_present_in_attempt_footprint(
            32, -48, BambooJungle,
            |x, z| if (x, z) == (32, -48) { 49 } else { 1 }));
        assert!(!bamboo_arm_present_in_attempt_footprint(
            32, -48, BambooJungle, |_, _| 1));
        assert!(!bamboo_arm_present_in_attempt_footprint(
            32, -48, BambooJungle,
            |x, z| if (x, z) == (49, -32) { 48 } else { 1 }));
        // No-rule arm is never present and never probes.
        assert!(!bamboo_arm_present_in_attempt_footprint(
            32, -48, None,
            |_, _| panic!("None arm must not probe")));
        // Sparse y extent doubles the heightmap; a
        // negative heightmap inverts it and yields None.
        assert_eq!(bamboo_sparse_y_extent(64), Some((0, 128)));
        assert_eq!(bamboo_sparse_y_extent(0), Some((0, 0)));
        assert_eq!(bamboo_sparse_y_extent(-1), Option::None);
        assert_eq!(bamboo_sparse_y_extent(i32::MAX),
                   Option::None);
        // Exact footprint, not just its edges/count:
        // an absent arm probes every column of the
        // independently built 17x17 grid exactly once
        // (a duplicated interior column masking a
        // missed one keeps the 289 count and every
        // spill pin above), and that grid is exactly
        // the image of bamboo_attempt_column over all
        // in-extent offsets, interior included.
        let expected: Vec<_> = (32..=48)
            .flat_map(|x| (-48..=-32).map(move |z| (x, z)))
            .collect();
        let mut probed = Vec::new();
        assert!(!bamboo_arm_present_in_attempt_footprint(
            32, -48, BambooJungle,
            |x, z| { probed.push((x, z)); 1 }));
        probed.sort_unstable();
        assert_eq!(probed, expected);
        let mut columns: Vec<_> = (0..=16)
            .flat_map(|offset_x| {
                (0..=16).map(move |offset_z| {
                    bamboo_attempt_column(
                        32, -48, offset_x, offset_z)
                    .expect("in-extent offset")
                })
            })
            .collect();
        columns.sort_unstable();
        assert_eq!(columns, expected);
    }

    #[test]
    fn iterations_and_podzol_per_arm() {
        use BambooDensity::*;
        assert_eq!(bamboo_iterations(BambooJungle, 0.0),
                   Some(48));
        assert_eq!(bamboo_iterations(BambooJungle, f32::NAN),
                   Option::None);
        // Sparse arm is flat 16 whatever the noise, and
        // carries no podzol; dense arm carries 0.2.
        assert_eq!(bamboo_iterations(Jungle, 0.0), Some(16));
        assert_eq!(bamboo_iterations(Jungle, f32::NAN),
                   Some(16));
        assert_eq!(bamboo_iterations(None, 0.0), Some(0));
        // Dispatch forwards dense noise bit-exactly:
        // the exact ceil edge -0.1875 counts 18 and
        // one ulp toward zero counts 19, and the
        // smallest subnormals still step the ceil
        // (49 above zero, 48 below). Rounding,
        // truncating or flushing noise in this layer
        // would pass the 0.0/NaN pins above while
        // shifting counts at every such edge; the
        // helper-level pins cannot see a dispatch
        // that pre-processes its argument.
        let edge = -0.1875f32;
        assert_eq!(bamboo_iterations(BambooJungle, edge),
                   Some(18));
        assert_eq!(
            bamboo_iterations(
                BambooJungle,
                f32::from_bits(edge.to_bits() - 1)),
            Some(19));
        assert_eq!(
            bamboo_iterations(
                BambooJungle, f32::from_bits(1)),
            Some(49));
        assert_eq!(
            bamboo_iterations(
                BambooJungle,
                f32::from_bits(0x8000_0001)),
            Some(48));
        // Infinities are refused on the dense arm
        // exactly like NaN, never clamped into a
        // fabricated saturation count.
        for noise in [f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(
                bamboo_iterations(BambooJungle, noise),
                Option::None, "dense noise {noise}");
        }
        // Sparse/no-rule counts are noise-independent
        // across every noise class, not just at
        // 0.0: finite extremes, both infinities,
        // subnormals and NaN all leave 16 / 0
        // untouched.
        for noise in [
            f32::MIN,
            f32::NEG_INFINITY,
            f32::from_bits(0x8000_0001),
            f32::from_bits(1),
            f32::MAX,
            f32::INFINITY,
            f32::NAN,
        ] {
            assert_eq!(bamboo_iterations(Jungle, noise),
                       Some(16), "sparse noise {noise}");
            assert_eq!(bamboo_iterations(None, noise),
                       Some(0), "no-rule noise {noise}");
        }
        assert_eq!(bamboo_podzol_probability(BambooJungle),
                   0.2);
        assert_eq!(bamboo_podzol_probability(Jungle), 0.0);
        assert_eq!(bamboo_podzol_probability(None), 0.0);
    }

    #[test]
    fn bedrock_dirt_with_roots_survives_and_takes_podzol() {
        // Production overlay reads answer Bedrock short
        // names; tree alter-ground stamps
        // `dirt_with_roots` (Java rooted_dirt), which is
        // bamboo-plantable and podzol-replaceable. Before
        // the alias it read as stone: survival failed and
        // the disc skipped it.
        let ground = |_x: i32, y: i32, _z: i32| {
            if y == 63 {
                Some("minecraft:dirt_with_roots")
            } else if y < 63 {
                Some("dirt")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            1.0, (8, 64, 8), &mut rng, ground, |_, _| 64)
            .expect("bamboo places on dirt_with_roots");
        assert!(out.placed);
        // Stalk stands on the origin column only, and
        // the whole disc takes podzol: every cell of
        // the independently derived radius disc at
        // y=63, in disc order -- not merely some cell
        // (a partial alias replacing only part of the
        // disc, or survival without disc membership,
        // passed the old any/any pins).
        assert!(out.cells.iter()
            .filter(|c| c.name == "minecraft:bamboo")
            .all(|c| c.pos.0 == 8 && c.pos.2 == 8
                && c.pos.1 >= 64), "{out:?}");
        let mut expect = LegacyRandom::new(5);
        let _ = expect.next_int_bound(12);
        assert!(expect.next_float() < 1.0);
        let radius = expect.next_int_bound(4).expect("positive bound") + 1;
        let mut want_podzol = Vec::new();
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx * dx + dz * dz <= radius * radius {
                    want_podzol.push((8 + dx, 63, 8 + dz));
                }
            }
        }
        let got_podzol: Vec<_> = out.cells.iter()
            .filter(|c| c.name == "minecraft:podzol")
            .map(|c| c.pos).collect();
        assert_eq!(got_podzol, want_podzol,
                   "radius {radius}");
        assert!(got_podzol.contains(&(8, 63, 8)),
                "stalk's own ground cell replaced");
        let next = rng.next_long();
        assert_eq!(next, expect.next_long());
        // The alias is exact equivalence, not a second
        // soil: bare Bedrock spelling and both Java
        // spellings place cell-for-cell identically
        // from the same seed and leave the stream at
        // the same position.
        for spelling in ["dirt_with_roots", "rooted_dirt",
                         "minecraft:rooted_dirt"] {
            let ground = |_x: i32, y: i32, _z: i32| {
                if y == 63 {
                    Some(spelling)
                } else if y < 63 {
                    Some("dirt")
                } else {
                    None
                }
            };
            let mut rng = LegacyRandom::new(5);
            let same = horizon_bamboo_place(
                1.0, (8, 64, 8), &mut rng, ground,
                |_, _| 64)
                .expect("equivalent spelling places");
            assert_eq!(same, out, "{spelling}");
            assert_eq!(rng.next_long(), next, "{spelling}");
        }
        // Near-miss name is no soil at all: a fuzzy
        // (prefix/substring) alias would place here;
        // exact matching records the attempt only --
        // zero writes, stream untouched.
        let near_miss = |_x: i32, y: i32, _z: i32| {
            if y == 63 {
                Some("minecraft:dirt_with_root")
            } else if y < 63 {
                Some("dirt")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(5);
        let missed = horizon_bamboo_place(
            1.0, (8, 64, 8), &mut rng, near_miss,
            |_, _| 64)
            .expect("no error");
        assert!(missed.placed, "{missed:?}");
        assert!(missed.cells.is_empty(), "{missed:?}");
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(5).next_long());
    }

    #[test]
    fn empty_soil_or_tag_set_fails_loudly() {
        // Real sets pass; no fallback is invented for
        // an empty/missing one. Pin the exact
        // diagnostics (not just substrings) so the
        // empty-soil and empty-tag errors can never be
        // swapped or blurred into one generic message:
        // each names its own set and the fallback it
        // refuses.
        assert_eq!(require_bamboo_soil_and_tag_sets(
            SOILS, PODZOL_REPLACEABLE), Ok(()));
        let soil_err = require_bamboo_soil_and_tag_sets(
            &[], PODZOL_REPLACEABLE).unwrap_err();
        assert_eq!(soil_err,
            "bamboo soil set \
             (#minecraft:bamboo_plantable_on) is \
             empty/missing; refusing silent \
             no-survival fallback");
        let tag_err = require_bamboo_soil_and_tag_sets(
            SOILS, &[]).unwrap_err();
        assert_eq!(tag_err,
            "bamboo tag \
             #minecraft:beneath_bamboo_podzol_replaceable \
             is empty/missing; refusing silent \
             no-podzol fallback");
        assert_ne!(soil_err, tag_err);
        // Both empty: the soil set is the first
        // offender, so its diagnostic wins verbatim.
        assert_eq!(require_bamboo_soil_and_tag_sets(
            &[], &[]).unwrap_err(), soil_err);
        // A tag member missing from the soil/registry
        // set is named, not silently dropped. These
        // soils also lack podzol, but the missing tag
        // member is checked first and must not be
        // masked by the later podzol-soil error.
        let err = require_bamboo_soil_and_tag_sets(
            &["grass_block"], &["grass_block", "dirt"])
            .unwrap_err();
        assert_eq!(err,
            "bamboo tag \
             #minecraft:beneath_bamboo_podzol_replaceable \
             member dirt is missing from the \
             bamboo soil set / synthetic registry");
        assert!(!err.contains("missing podzol"), "{err}");
    }

    #[test]
    fn footprint_gate_at_i32_max_skips_overflow_columns() {
        use BambooDensity::*;
        // Origin x = i32::MAX: every offset_x > 0 column
        // overflows and must be skipped, never probed
        // (a wrapped probe would land at i32::MIN..);
        // the one valid column still counts, including
        // its offset-16 south spill row.
        assert!(bamboo_arm_present_in_attempt_footprint(
            i32::MAX, -48, BambooJungle,
            |x, z| {
                assert_eq!(x, i32::MAX,
                    "overflow column probed");
                if z == -32 { 48 } else { 1 }
            }));
        // Mirror on z: origin z = i32::MAX, only the
        // z = MAX row is probed; the offset-16 east
        // spill column on that row still counts.
        assert!(bamboo_arm_present_in_attempt_footprint(
            32, i32::MAX, BambooJungle,
            |x, z| {
                assert_eq!(z, i32::MAX,
                    "overflow row probed");
                if x == 48 { 49 } else { 1 }
            }));
        // No match on the valid strip: absent, not a
        // wrapped match from beyond the edge.
        assert!(!bamboo_arm_present_in_attempt_footprint(
            i32::MAX, i32::MAX, BambooJungle,
            |x, z| {
                assert_eq!((x, z), (i32::MAX, i32::MAX));
                1
            }));
        // Attempt-column corner itself is exact, and
        // one step past it on either axis is None.
        assert_eq!(
            bamboo_attempt_column(i32::MAX, i32::MAX, 0, 0),
            Some((i32::MAX, i32::MAX)));
        assert_eq!(
            bamboo_attempt_column(0, i32::MAX, 0, 1),
            Option::None);
        // Sparse y extent at the exact doubling edge:
        // MAX/2 doubles to MAX-1; one more overflows.
        assert_eq!(
            bamboo_sparse_y_extent(i32::MAX / 2),
            Some((0, i32::MAX - 1)));
        assert_eq!(
            bamboo_sparse_y_extent(i32::MAX / 2 + 1),
            Option::None);
        // i32::MIN mirror: offsets only add, so the
        // full 17x17 extent MIN..=MIN+16 is valid on
        // both axes -- nothing skipped as overflow,
        // nothing wrapped toward MAX. Matching only
        // at the offset-16 corner (probed last: x is
        // the outer loop, z the inner) forces all
        // 289 columns to be probed exactly once.
        let mut probes = 0;
        assert!(bamboo_arm_present_in_attempt_footprint(
            i32::MIN, i32::MIN, BambooJungle,
            |x, z| {
                probes += 1;
                assert!((i32::MIN..=i32::MIN + 16)
                    .contains(&x), "x escaped MIN strip");
                assert!((i32::MIN..=i32::MIN + 16)
                    .contains(&z), "z escaped MIN strip");
                if (x, z) == (i32::MIN + 16, i32::MIN + 16)
                { 48 } else { 1 }
            }));
        assert_eq!(probes, 289);
        // Cross extremes: (MIN, MAX) keeps the full
        // x strip on the sole valid z row, and
        // (MAX, MIN) the full z strip in the sole
        // valid x column; the far spill end counts.
        assert!(bamboo_arm_present_in_attempt_footprint(
            i32::MIN, i32::MAX, BambooJungle,
            |x, z| {
                assert_eq!(z, i32::MAX,
                    "overflow row probed");
                if x == i32::MIN + 16 { 49 } else { 1 }
            }));
        assert!(bamboo_arm_present_in_attempt_footprint(
            i32::MAX, i32::MIN, BambooJungle,
            |x, z| {
                assert_eq!(x, i32::MAX,
                    "overflow column probed");
                if z == i32::MIN + 16 { 48 } else { 1 }
            }));
        // MIN corner column is exact, and a negative
        // offset is rejected rather than probing
        // one step below MIN on either axis.
        assert_eq!(
            bamboo_attempt_column(
                i32::MIN, i32::MIN, 16, 16),
            Some((i32::MIN + 16, i32::MIN + 16)));
        assert_eq!(
            bamboo_attempt_column(i32::MIN, i32::MIN, -1, 0),
            Option::None);
        assert_eq!(
            bamboo_attempt_column(i32::MIN, i32::MIN, 0, -1),
            Option::None);
    }

    #[test]
    fn stamp_report_retains_east_south_spill() {
        // Chunk origin (32, -48): own columns
        // x 32..=47, z -48..=-33. Writes: an in-chunk
        // stalk cell, east offset-16 (48, -40), south
        // offset-16 (40, -32), the corner (48, -32)
        // written twice (cap overwrite must win in
        // spill, not duplicate or drop), and podzol
        // disc overshoot west (31, -40) / east past
        // the spill column (52, -40).
        let cell = |pos, name| BambooCell {
            pos,
            name,
            bedrock_states: Vec::new(),
        };
        let out = BambooOutcome {
            placed: true,
            cells: vec![
                cell((40, 64, -40), "minecraft:bamboo"),
                cell((48, 64, -40), "minecraft:bamboo"),
                cell((40, 64, -32), "minecraft:bamboo"),
                cell((48, 64, -32), "minecraft:podzol"),
                cell((48, 64, -32), "minecraft:bamboo"),
                cell((31, 63, -40), "minecraft:podzol"),
                cell((52, 63, -40), "minecraft:podzol"),
            ],
        };
        let report = out.stamp_report(32, -48);
        // Lossless: every final cell is retained in
        // exactly one partition; the corner overwrite
        // merged to one bamboo cell in spill.
        assert_eq!(report.total(),
                   out.final_cells().len());
        assert_eq!(report.total(), 6);
        assert_eq!(report.in_chunk.len(), 1);
        assert_eq!(report.in_chunk[0].pos, (40, 64, -40));
        let spill_pos: Vec<_> = report.spill.iter()
            .map(|c| c.pos).collect();
        assert_eq!(spill_pos, vec![
            (31, 63, -40), (40, 64, -32),
            (48, 64, -40), (48, 64, -32),
            (52, 63, -40)]);
        assert_eq!(report.spill.iter()
            .find(|c| c.pos == (48, 64, -32))
            .map(|c| c.name),
            Some("minecraft:bamboo"));
        // The spill accessor agrees with the report.
        assert_eq!(out.spill_cells(32, -48), report.spill);
        // Write order / placed untouched (additive).
        assert_eq!(out.cells.len(), 7);
        assert!(out.placed);
        // Real placement on the corner column
        // (48, -32): the whole stalk is spill for
        // chunk (32, -48) and must be reported, not
        // dropped by a centre-chunk stamp filter.
        let mut rng = LegacyRandom::new(5);
        let corner = horizon_bamboo_place(
            0.0, (48, 64, -32), &mut rng, ground,
            |_, _| 64)
            .expect("corner bamboo places");
        assert!(corner.placed);
        assert!(!corner.cells.is_empty(), "{corner:?}");
        let corner_report = corner.stamp_report(32, -48);
        assert!(corner_report.in_chunk.is_empty(),
                "{corner_report:?}");
        assert_eq!(corner_report.spill.len(),
                   corner.final_cells().len());
        assert!(corner_report.spill.iter()
            .all(|c| c.pos.0 == 48 && c.pos.2 == -32
                && c.name == "minecraft:bamboo"),
            "{corner_report:?}");
        // Same cells are in-chunk for the corner's
        // own chunk (48, -32): merge target exists.
        assert_eq!(corner.stamp_report(48, -32)
                       .spill.len(), 0);
    }

    #[test]
    fn stamp_report_retains_west_north_spill() {
        // West/north mirror of the east/south test:
        // chunk origin (32, -48), own columns
        // x 32..=47, z -48..=-33. Podzol-disc
        // overshoot west to x=28 and north to
        // z=-52 (radius 4 from the edge columns),
        // the NW diagonal corner (28, -52) written
        // twice (overwrite must win in spill), and
        // both in-chunk corners retained as in.
        let cell = |pos, name| BambooCell {
            pos,
            name,
            bedrock_states: Vec::new(),
        };
        let out = BambooOutcome {
            placed: true,
            cells: vec![
                cell((32, 64, -48), "minecraft:bamboo"),
                cell((47, 64, -33), "minecraft:bamboo"),
                cell((31, 63, -40), "minecraft:podzol"),
                cell((28, 63, -40), "minecraft:podzol"),
                cell((40, 63, -49), "minecraft:podzol"),
                cell((40, 63, -52), "minecraft:podzol"),
                cell((31, 63, -49), "minecraft:podzol"),
                cell((28, 63, -52), "minecraft:podzol"),
                cell((28, 63, -52), "minecraft:bamboo"),
            ],
        };
        let report = out.stamp_report(32, -48);
        assert_eq!(report.total(),
                   out.final_cells().len());
        assert_eq!(report.total(), 8);
        let in_pos: Vec<_> = report.in_chunk.iter()
            .map(|c| c.pos).collect();
        assert_eq!(in_pos,
                   vec![(32, 64, -48), (47, 64, -33)]);
        let spill_pos: Vec<_> = report.spill.iter()
            .map(|c| c.pos).collect();
        assert_eq!(spill_pos, vec![
            (28, 63, -52), (28, 63, -40),
            (31, 63, -49), (31, 63, -40),
            (40, 63, -52), (40, 63, -49)]);
        assert_eq!(report.spill[0].name,
                   "minecraft:bamboo");
        assert_eq!(out.spill_cells(32, -48), report.spill);
        assert_eq!(out.cells.len(), 9);
        assert!(out.placed);
        // Each spill cell is in-chunk for its own
        // neighbour chunk: west (16, -48), north
        // (32, -64), NW diagonal (16, -64) -- the
        // merge targets a stamp caller must reach.
        for (origin, pos) in [
            ((16, -48), (28, 63, -40)),
            ((32, -64), (40, 63, -52)),
            ((16, -64), (28, 63, -52)),
        ] {
            assert!(out.stamp_report(origin.0, origin.1)
                .in_chunk.iter().any(|c| c.pos == pos),
                "origin {origin:?} pos {pos:?}");
        }
        // Real placement on the NW diagonal column
        // (31, -49): whole stalk is spill for chunk
        // (32, -48), in-chunk for its own (16, -64).
        let mut rng = LegacyRandom::new(5);
        let corner = horizon_bamboo_place(
            0.0, (31, 64, -49), &mut rng, ground,
            |_, _| 64)
            .expect("NW corner bamboo places");
        assert!(corner.placed);
        assert!(!corner.cells.is_empty(), "{corner:?}");
        let corner_report = corner.stamp_report(32, -48);
        assert!(corner_report.in_chunk.is_empty(),
                "{corner_report:?}");
        assert_eq!(corner_report.spill.len(),
                   corner.final_cells().len());
        assert!(corner_report.spill.iter()
            .all(|c| c.pos.0 == 31 && c.pos.2 == -49
                && c.name == "minecraft:bamboo"),
            "{corner_report:?}");
        assert_eq!(corner.stamp_report(16, -64)
                       .spill.len(), 0);
    }

    #[test]
    fn cave_and_void_air_are_air_to_the_stalk() {
        // Horizon's air set is air/cave_air/void_air:
        // an origin and trunk path spelled with the
        // cave/void variants (prefixed or not) must
        // place exactly as plain air does, not stop
        // at the first variant as at an obstacle.
        // Cycle all six spellings (explicit air and
        // unprefixed void_air included) through
        // every cell above ground, so the top trunk
        // cell is a variant too, not implicit None;
        // and run both arms: sparse 0.0 and the
        // podzol 1.0 disc, whose outcome/RNG must
        // also match plain air cell-for-cell.
        let airy = |_x: i32, y: i32, _z: i32| {
            if y == 63 {
                Some("grass_block")
            } else if y < 63 {
                Some("dirt")
            } else {
                Some(match (y - 64) % 6 {
                    0 => "cave_air",
                    1 => "minecraft:void_air",
                    2 => "minecraft:cave_air",
                    3 => "void_air",
                    4 => "air",
                    _ => "minecraft:air",
                })
            }
        };
        for probability in [0.0, 1.0] {
            let mut rng = LegacyRandom::new(5);
            let out = horizon_bamboo_place(
                probability, (8, 64, 8), &mut rng,
                airy, |_, _| 64)
                .expect("bamboo places through air variants");
            let mut plain_rng = LegacyRandom::new(5);
            let plain = horizon_bamboo_place(
                probability, (8, 64, 8), &mut plain_rng,
                ground, |_, _| 64)
                .expect("bamboo places through plain air");
            assert!(out.placed, "probability {probability}");
            // Full stalk (height >= 5 + 3 caps), so
            // equality cannot pass on two truncations.
            assert!(out.cells.iter()
                .filter(|c| c.name == "minecraft:bamboo")
                .count() >= 8,
                "probability {probability}: {out:?}");
            if probability == 1.0 {
                assert!(out.cells.iter()
                    .any(|c| c.name == "minecraft:podzol"),
                    "podzol disc ran: {out:?}");
            }
            assert_eq!(out, plain,
                "probability {probability}");
            assert_eq!(rng.next_long(),
                plain_rng.next_long(),
                "probability {probability}");
        }
    }

    #[test]
    fn cave_and_void_air_below_origin_do_not_support() {
        // Air to the stalk is not soil under it:
        // cave/void air (either spelling) below an
        // air origin fails survival, so Horizon
        // records the attempt only — placed, no
        // writes, and no height/float/radius draw
        // even on the dense 1.0 arm. Treating a
        // variant as plantable ground would stamp
        // a full stalk plus podzol and shift RNG.
        for below in [
            "cave_air",
            "minecraft:cave_air",
            "void_air",
            "minecraft:void_air",
        ] {
            let terrain = |_x: i32, y: i32, _z: i32| {
                if y == 63 {
                    Some(below)
                } else if y < 63 {
                    Some("dirt")
                } else {
                    None
                }
            };
            let mut rng = LegacyRandom::new(5);
            let out = horizon_bamboo_place(
                1.0, (8, 64, 8), &mut rng, terrain,
                |_, _| 64)
                .expect("survival failure is not an error");
            assert!(out.placed, "{below}");
            assert!(out.cells.is_empty(), "{below}: {out:?}");
            let mut expect = LegacyRandom::new(5);
            assert_eq!(rng.next_long(), expect.next_long(),
                "{below}");
        }
    }

    #[test]
    fn self_stack_places_and_unknown_ground_does_not() {
        // Survival integration, not just the predicate:
        // bamboo and bamboo_sapling below the origin
        // (self-stack, prefixed spelling included) let
        // the stalk place; farmland/dirt_path and an
        // unknown name (read as stone) record the
        // attempt only and draw nothing. The support
        // is consulted only by the survival gate, so a
        // self-stacked stalk must be cell-for-cell the
        // stalk ordinary soil grows from the same seed
        // (exact write column: trunk up from the
        // origin, then the three cap overwrites, the
        // supporting cell itself never rewritten), on
        // the identical stream; and at probability 1
        // the podzol disc must draw its float/radius
        // yet leave the bamboo/sapling support
        // unreplaced (neither is podzol-replaceable).
        let place_on = |probability: f32,
                        below: &'static str| {
            let terrain = |_x: i32, y: i32, _z: i32| {
                if y == 63 {
                    Some(below)
                } else if y < 63 {
                    Some("dirt")
                } else {
                    None
                }
            };
            let mut rng = LegacyRandom::new(5);
            let out = horizon_bamboo_place(
                probability, (8, 64, 8), &mut rng,
                terrain, |_, _| 64)
                .expect("placement is not an error");
            (out, rng.next_long())
        };
        let mut ref_rng = LegacyRandom::new(5);
        let reference = horizon_bamboo_place(
            0.0, (8, 64, 8), &mut ref_rng, ground,
            |_, _| 64)
            .expect("bamboo places on soil");
        let reference_next = ref_rng.next_long();
        let mut expect = LegacyRandom::new(5);
        let height = expect.next_int_bound(12).expect("positive bound") + 5;
        let mut want_pos: Vec<_> = (0..height)
            .map(|dy| (8, 64 + dy, 8)).collect();
        want_pos.extend([
            (8, 64 + height, 8),
            (8, 63 + height, 8),
            (8, 62 + height, 8),
        ]);
        assert_eq!(reference.cells.len(),
                   (height + 3) as usize);
        for below in [
            "bamboo",
            "minecraft:bamboo_sapling",
        ] {
            let (out, next) = place_on(0.0, below);
            assert!(out.placed, "below {below}");
            assert_eq!(out, reference, "below {below}");
            assert_eq!(next, reference_next,
                       "below {below}");
            let got_pos: Vec<_> = out.cells.iter()
                .map(|c| c.pos).collect();
            assert_eq!(got_pos, want_pos,
                       "below {below}");
            assert_eq!(out.final_cells().len(),
                       (height + 1) as usize,
                       "below {below}");
            assert!(out.cells.iter()
                .all(|c| c.pos.1 >= 64
                    && c.name == "minecraft:bamboo"),
                "below {below}: {out:?}");
            let (disc, disc_next) = place_on(1.0, below);
            assert_eq!(disc, reference, "below {below}");
            let mut expect = LegacyRandom::new(5);
            let _ = expect.next_int_bound(12);
            assert!(expect.next_float() < 1.0);
            let _ = expect.next_int_bound(4);
            assert_eq!(disc_next, expect.next_long(),
                       "below {below}");
        }
        // Gate failure draws nothing on either arm:
        // the sparse (0.0) wrapper must not consume
        // the height draw the survival gate precedes.
        for below in [
            "farmland",
            "dirt_path",
            "minecraft:not_a_real_block",
        ] {
            for probability in [0.0, 1.0] {
                let (out, next) =
                    place_on(probability, below);
                assert!(out.placed,
                        "below {below} p {probability}");
                assert!(out.cells.is_empty(),
                        "below {below} p {probability}: \
                         {out:?}");
                assert!(out.final_cells().is_empty(),
                        "below {below} p {probability}");
                let mut expect = LegacyRandom::new(5);
                assert_eq!(next, expect.next_long(),
                           "below {below} \
                            p {probability}");
            }
        }
    }

    #[test]
    fn podzol_disc_follows_per_column_surface_y() {
        // Stepped terrain: columns east of the origin
        // surface six blocks higher. The disc must
        // consult `surface_y` per column (podzol on
        // the east surface block at y=69), not reuse
        // the origin's y=64 first-air for every column
        // (which would stamp the replaceable dirt at
        // (9, 63, 8) instead and miss the real surface).
        let stepped = |x: i32, y: i32, _z: i32| {
            let surface_block = if x > 8 { 69 } else { 63 };
            if y == surface_block {
                Some("grass_block")
            } else if y < surface_block {
                Some("dirt")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            1.0, (8, 64, 8), &mut rng, stepped,
            |x, _| if x > 8 { 70 } else { 64 })
            .expect("bamboo places on stepped terrain");
        assert!(out.placed);
        // Radius is at least 1, so both orthogonal
        // neighbours are always in the disc.
        for pos in [(7, 63, 8), (9, 69, 8)] {
            let cell = final_at(&out, pos)
                .unwrap_or_else(|| {
                    panic!("no podzol at {pos:?}: {out:?}")
                });
            assert_eq!(cell.name, "minecraft:podzol",
                       "pos {pos:?}");
        }
        assert!(out.cells.iter()
            .all(|c| c.pos != (9, 63, 8)), "{out:?}");
        let stalk = final_at(&out, (8, 64, 8)).unwrap();
        assert_eq!(stalk.name, "minecraft:bamboo");
        // Every disc member, not just the neighbours:
        // east columns (dx > 0) land on their surface
        // block y=69, origin/west columns on y=63, in
        // disc write order with no member dropped or
        // stamped at the other terrace's height.
        let mut expect = LegacyRandom::new(5);
        let height = expect.next_int_bound(12).expect("positive bound") + 5;
        assert!(expect.next_float() < 1.0);
        let radius = expect.next_int_bound(4).expect("positive bound") + 1;
        let mut want_podzol = Vec::new();
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx * dx + dz * dz <= radius * radius
                {
                    let y = if dx > 0 { 69 } else { 63 };
                    want_podzol.push((8 + dx, y, 8 + dz));
                }
            }
        }
        let got_podzol: Vec<_> = out.cells.iter()
            .filter(|c| c.name == "minecraft:podzol")
            .map(|c| c.pos).collect();
        assert_eq!(got_podzol, want_podzol,
                   "radius {radius}");
        // Per-column surface reads move podzol only:
        // the full stalk (height + 3 caps) is still
        // written and the stream stops after the
        // radius draw, however stepped the terrain.
        assert_eq!(out.cells.len(),
                   want_podzol.len()
                       + (height + 3) as usize);
        assert_eq!(rng.next_long(), expect.next_long());
        // The step above varies with x only, so a
        // disc that dropped z (`surface_y(x, 8)`, or
        // a replaceable check at the origin row)
        // would still pass it. On a diagonal slope
        // whose first-air y is 64 + dx + 2*dz every
        // column has its own height: each member
        // must land on its own grass at
        // 63 + dx + 2*dz, which no x-only, z-only,
        // transposed or origin-height reading can
        // reproduce.
        let slope = |x: i32, y: i32, z: i32| {
            let surface_block =
                63 + (x - 8) + 2 * (z - 8);
            if y == surface_block {
                Some("grass_block")
            } else if y < surface_block {
                Some("dirt")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            1.0, (8, 64, 8), &mut rng, slope,
            |x, z| 64 + (x - 8) + 2 * (z - 8))
            .expect("bamboo places on a slope");
        assert!(out.placed);
        let stalk = final_at(&out, (8, 64, 8)).unwrap();
        assert_eq!(stalk.name, "minecraft:bamboo");
        let mut want_podzol = Vec::new();
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx * dx + dz * dz <= radius * radius
                {
                    want_podzol.push((
                        8 + dx, 63 + dx + 2 * dz, 8 + dz));
                }
            }
        }
        let got_podzol: Vec<_> = out.cells.iter()
            .filter(|c| c.name == "minecraft:podzol")
            .map(|c| c.pos).collect();
        assert_eq!(got_podzol, want_podzol,
                   "slope radius {radius}");
        assert_eq!(out.cells.len(),
                   want_podzol.len()
                       + (height + 3) as usize);
        let mut expect = LegacyRandom::new(5);
        let _ = expect.next_int_bound(12);
        assert!(expect.next_float() < 1.0);
        assert_eq!(expect.next_int_bound(4).expect("positive bound") + 1, radius);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn placement_is_translation_invariant_all_axes() {
        // Every placement pin above sits at or near the
        // origin column (8, 64, 8), so an absolute-
        // coordinate leak (chunk-local masking of the
        // disc, sign mishandling on negative columns,
        // a height or radius derived from the origin
        // itself) would pass them all while corrupting
        // stalks in far/negative chunks. The same
        // relative terrain at a far origin must yield
        // exactly the base write list translated --
        // podzol disc first, then trunk and caps, with
        // identical states -- and consume the identical
        // stream, across seeds covering every height
        // and radius.
        let base = (8, 64, 8);
        let far = (-100_000, 200, 100_000);
        let delta = (far.0 - base.0, far.1 - base.1,
                     far.2 - base.2);
        let place = |origin: (i32, i32, i32), seed: i64| {
            let terrain = |_x: i32, y: i32, _z: i32| {
                if y == origin.1 - 1 {
                    Some("grass_block")
                } else if y < origin.1 - 1 {
                    Some("dirt")
                } else {
                    None
                }
            };
            let mut rng = LegacyRandom::new(seed);
            let out = horizon_bamboo_place(
                1.0, origin, &mut rng, terrain,
                |_, _| origin.1)
                .expect("bamboo places");
            (out, rng.next_long())
        };
        for seed in -8..=24i64 {
            let (near, near_next) = place(base, seed);
            let (moved, moved_next) = place(far, seed);
            assert!(near.placed && moved.placed,
                    "seed {seed}");
            assert_eq!(moved_next, near_next,
                       "seed {seed}");
            let want: Vec<_> = near.cells.iter()
                .map(|c| (
                    (c.pos.0 + delta.0,
                     c.pos.1 + delta.1,
                     c.pos.2 + delta.2),
                    c.name,
                    c.bedrock_states.clone(),
                ))
                .collect();
            let got: Vec<_> = moved.cells.iter()
                .map(|c| (c.pos, c.name,
                          c.bedrock_states.clone()))
                .collect();
            assert_eq!(got, want, "seed {seed}");
            // The disc really is in both lists, so the
            // comparison cannot pass on stalk alone.
            assert!(near.cells.iter()
                .any(|c| c.name == "minecraft:podzol"),
                "seed {seed}");
        }
    }

    #[test]
    fn placement_translation_invariant_asymmetric_arms() {
        // The pin above uses y-only terrain, so a leak
        // in the per-column queries (block/surface_y
        // read at the origin column, chunk-local or
        // swapped/mirrored dx/dz) is invisible: every
        // column answers alike. Here the relative
        // terrain is asymmetric -- east columns step
        // up 2, north columns step down 1, the south
        // neighbour's surface is stone -- and the far
        // origin flips every sign vs the pin above at
        // odd, non-chunk-aligned coordinates and a
        // negative y. Sparse (0.0), mid (0.5) and
        // dense (1.0) arms must all translate exactly,
        // write order, states and stream included;
        // the literal near signatures also fail a
        // consistent axis swap/mirror, which pure
        // translation equality cannot see. Radius is
        // at least 1, so all four orthogonal disc
        // neighbours are always attempted.
        let base = (8, 64, 8);
        let far = (100_003, -37, -100_005);
        let delta = (far.0 - base.0, far.1 - base.1,
                     far.2 - base.2);
        let place = |origin: (i32, i32, i32),
                     probability: f32, seed: i64| {
            let step = |dx: i32, dz: i32| {
                if dx > 0 {
                    2
                } else if dz < 0 {
                    -1
                } else {
                    0
                }
            };
            let terrain = |x: i32, y: i32, z: i32| {
                let (dx, dz) =
                    (x - origin.0, z - origin.2);
                let surface = origin.1 + step(dx, dz);
                if y == surface - 1 {
                    if (dx, dz) == (0, 1) {
                        Some("stone")
                    } else {
                        Some("grass_block")
                    }
                } else if y < surface - 1 {
                    Some("dirt")
                } else {
                    None
                }
            };
            let mut rng = LegacyRandom::new(seed);
            let out = horizon_bamboo_place(
                probability, origin, &mut rng, terrain,
                |x, z| origin.1
                    + step(x - origin.0, z - origin.2))
                .expect("bamboo places");
            (out, rng.next_long())
        };
        for probability in [0.0, 0.5, 1.0] {
            for seed in -8..=24i64 {
                let (near, near_next) =
                    place(base, probability, seed);
                let (moved, moved_next) =
                    place(far, probability, seed);
                assert!(near.placed && moved.placed,
                        "probability {probability} \
                         seed {seed}");
                assert_eq!(moved_next, near_next,
                           "probability {probability} \
                            seed {seed}");
                let want: Vec<_> = near.cells.iter()
                    .map(|c| (
                        (c.pos.0 + delta.0,
                         c.pos.1 + delta.1,
                         c.pos.2 + delta.2),
                        c.name,
                        c.bedrock_states.clone(),
                    ))
                    .collect();
                let got: Vec<_> = moved.cells.iter()
                    .map(|c| (c.pos, c.name,
                              c.bedrock_states.clone()))
                    .collect();
                assert_eq!(got, want,
                           "probability {probability} \
                            seed {seed}");
                assert!(near.cells.iter().any(|c| {
                    c.name == "minecraft:bamboo"
                }), "probability {probability} \
                     seed {seed}");
                let podzol: Vec<_> = near.cells.iter()
                    .filter(|c| {
                        c.name == "minecraft:podzol"
                    })
                    .map(|c| c.pos).collect();
                if probability == 0.0 {
                    assert!(podzol.is_empty(),
                            "seed {seed}: {podzol:?}");
                }
                if probability == 1.0 {
                    // East stepped up, north stepped
                    // down, west flat, south stone.
                    for pos in [(9, 65, 8), (8, 62, 7),
                                (7, 63, 8)]
                    {
                        assert!(podzol.contains(&pos),
                                "seed {seed} pos \
                                 {pos:?}: {podzol:?}");
                    }
                    assert!(!podzol.contains(&(8, 63, 9)),
                            "seed {seed}: {podzol:?}");
                }
            }
        }
    }

    #[test]
    fn surface_y_is_first_air_trusted_verbatim() {
        // First-air assumption, pinned against every
        // plausible "correction": Horizon's disc reads
        // WorldSurface height and stamps at height - 1,
        // so `surface_y` must be the first AIR y (64
        // over grass at 63), not the surface-block y.
        // The caller's value is an approximation (the
        // overlay-first scan, SEA_LEVEL outside its
        // radius), and this boundary must trust it
        // verbatim: no +-1 reconciliation, no clamp to
        // the origin y, and no downward rescan of the
        // block reader when it disagrees with terrain.
        // A surface-block reading (63) therefore buries
        // the disc in the dirt at 62 and misses the
        // grass, an overshoot (65, or 70 as a raised
        // overlay column would report) stamps nothing
        // rather than falling back to the real surface,
        // and only the first-air value lands on grass.
        // The stalk and the RNG stream are identical in
        // every case: `surface_y` moves podzol only.
        for surface in [62, 63, 64, 65, 70] {
            let mut rng = LegacyRandom::new(5);
            let out = horizon_bamboo_place(
                1.0, (8, 64, 8), &mut rng, ground,
                |_, _| surface)
                .expect("bamboo places");
            assert!(out.placed, "surface {surface}");
            let stalk = final_at(&out, (8, 64, 8))
                .unwrap_or_else(|| panic!(
                    "no stalk, surface {surface}: {out:?}"));
            assert_eq!(stalk.name, "minecraft:bamboo",
                       "surface {surface}");
            let mut expect = LegacyRandom::new(5);
            let _ = expect.next_int_bound(12);
            assert!(expect.next_float() < 1.0);
            let radius = expect.next_int_bound(4).expect("positive bound") + 1;
            // Disc target is surface - 1 exactly; it is
            // replaceable only at/below the grass (dirt
            // under it, grass itself), never in the air
            // above, however far the approximation sits
            // from the terrain the reader reports.
            let mut want_podzol = Vec::new();
            if surface - 1 <= 63 {
                for dx in -radius..=radius {
                    for dz in -radius..=radius {
                        if dx * dx + dz * dz
                            <= radius * radius
                        {
                            want_podzol.push((
                                8 + dx, surface - 1, 8 + dz));
                        }
                    }
                }
            }
            let got_podzol: Vec<_> = out.cells.iter()
                .filter(|c| c.name == "minecraft:podzol")
                .map(|c| c.pos).collect();
            assert_eq!(got_podzol, want_podzol,
                       "surface {surface}");
            assert_eq!(rng.next_long(), expect.next_long(),
                       "surface {surface}");
        }
    }

    #[test]
    fn surface_y_extremes_are_not_clamped() {
        // Boundary pair to the verbatim-trust pin
        // above: the no-clamp contract must also hold
        // at the i32 ends, where a world-height clamp
        // (or a wrapping `surface - 1`) would silently
        // move the disc. `i32::MAX` targets air at
        // MAX - 1, so no podzol lands anywhere;
        // `i32::MIN + 1` targets the dirt at MIN
        // exactly, so the full disc stamps there.
        // Stalk and RNG stream stay identical either
        // way: `surface_y` moves podzol only. That is
        // pinned on the whole stalk write list (pos,
        // name and states, in order), the exact total
        // write count and the podzol-before-bamboo
        // partition, not just the stalk's base cell: a
        // clamp that also truncated, re-stated or
        // reordered the stalk at an extreme would
        // otherwise pass on podzol positions alone.
        let mut want_stalk: Option<Vec<BambooCell>> =
            None;
        for surface in [i32::MAX, i32::MIN + 1] {
            let mut rng = LegacyRandom::new(5);
            let out = horizon_bamboo_place(
                1.0, (8, 64, 8), &mut rng, ground,
                |_, _| surface)
                .expect("bamboo places");
            assert!(out.placed, "surface {surface}");
            let stalk = final_at(&out, (8, 64, 8))
                .unwrap_or_else(|| panic!(
                    "no stalk, surface {surface}: {out:?}"));
            assert_eq!(stalk.name, "minecraft:bamboo",
                       "surface {surface}");
            let mut expect = LegacyRandom::new(5);
            let height = expect.next_int_bound(12).expect("positive bound") + 5;
            assert!(expect.next_float() < 1.0);
            let radius = expect.next_int_bound(4).expect("positive bound") + 1;
            let mut want_podzol = Vec::new();
            if surface == i32::MIN + 1 {
                for dx in -radius..=radius {
                    for dz in -radius..=radius {
                        if dx * dx + dz * dz
                            <= radius * radius
                        {
                            want_podzol.push((
                                8 + dx, i32::MIN, 8 + dz));
                        }
                    }
                }
            }
            let got_podzol: Vec<_> = out.cells.iter()
                .filter(|c| c.name == "minecraft:podzol")
                .map(|c| c.pos).collect();
            assert_eq!(got_podzol, want_podzol,
                       "surface {surface}");
            // No hidden extra/missing writes at either
            // extreme, podzol carries no states, and
            // every podzol write still precedes the
            // stalk (the MIN disc is not interleaved
            // with or shadowed by trunk writes).
            assert_eq!(out.cells.len(),
                       want_podzol.len()
                           + (height + 3) as usize,
                       "surface {surface}");
            assert!(out.cells.iter()
                .filter(|c| c.name == "minecraft:podzol")
                .all(|c| c.bedrock_states.is_empty()),
                "surface {surface}");
            let first_bamboo = out.cells.iter()
                .position(|c| {
                    c.name == "minecraft:bamboo"
                })
                .unwrap_or_else(|| panic!(
                    "no bamboo, surface {surface}"));
            assert!(out.cells[..first_bamboo].iter()
                .all(|c| c.name == "minecraft:podzol"),
                "surface {surface}");
            assert!(out.cells[first_bamboo..].iter()
                .all(|c| c.name == "minecraft:bamboo"),
                "surface {surface}");
            let stalk_cells =
                out.cells[first_bamboo..].to_vec();
            match &want_stalk {
                None => want_stalk = Some(stalk_cells),
                Some(want) => assert_eq!(
                    &stalk_cells, want,
                    "surface {surface}"),
            }
            assert_eq!(rng.next_long(), expect.next_long(),
                       "surface {surface}");
        }
    }

    #[test]
    fn surface_y_mixed_extremes_stay_per_column() {
        // Both extremes and a normal column in ONE
        // disc: west columns report `i32::MIN + 1`,
        // the origin column the true first-air 64,
        // east columns `i32::MAX`. The constant-
        // extreme pin above cannot catch a clamp or
        // delta limit keyed to a normal origin column,
        // nor single-height reuse once one column is
        // sane; here each column must still stamp at
        // its own `surface - 1` (dirt at MIN west,
        // grass at 63 centre, air at MAX - 1 east, so
        // no east podzol at any y), with the stalk
        // and stream untouched.
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_place(
            1.0, (8, 64, 8), &mut rng, ground,
            |x, _| if x < 8 {
                i32::MIN + 1
            } else if x > 8 {
                i32::MAX
            } else {
                64
            })
            .expect("bamboo places");
        assert!(out.placed);
        let stalk = final_at(&out, (8, 64, 8))
            .unwrap_or_else(|| panic!(
                "no stalk: {out:?}"));
        assert_eq!(stalk.name, "minecraft:bamboo");
        let mut expect = LegacyRandom::new(5);
        let height = expect.next_int_bound(12).expect("positive bound") + 5;
        assert!(expect.next_float() < 1.0);
        let radius = expect.next_int_bound(4).expect("positive bound") + 1;
        let mut want_podzol = Vec::new();
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx * dx + dz * dz
                    <= radius * radius
                {
                    if dx < 0 {
                        want_podzol.push((
                            8 + dx, i32::MIN, 8 + dz));
                    } else if dx == 0 {
                        want_podzol.push((8, 63, 8 + dz));
                    }
                }
            }
        }
        let got_podzol: Vec<_> = out.cells.iter()
            .filter(|c| c.name == "minecraft:podzol")
            .map(|c| c.pos).collect();
        assert_eq!(got_podzol, want_podzol,
                   "radius {radius}");
        assert_eq!(out.cells.len(),
                   want_podzol.len()
                       + (height + 3) as usize);
        assert_eq!(rng.next_long(), expect.next_long());
    }
}

/// Bedrock `bamboo_leaf_size` of one stalk segment
/// (Java `leaves` none/small/large).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BambooLeafSize {
    NoLeaves,
    SmallLeaves,
    LargeLeaves,
}

impl BambooLeafSize {
    pub(crate) fn bedrock_str(self) -> &'static str {
        match self {
            BambooLeafSize::NoLeaves => "no_leaves",
            BambooLeafSize::SmallLeaves => "small_leaves",
            BambooLeafSize::LargeLeaves => "large_leaves",
        }
    }
}

/// One existing `minecraft:bamboo` stalk segment at
/// the Bedrock boundary: leaf size, thickness (Java
/// `age` 1 = thick) and stage (Bedrock `age_bit`).
/// Build via [`BambooStalkSegment::from_bedrock_states`]
/// so a grown/demoted segment never falls back to the
/// default thin/no_leaves/age_bit-0 state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BambooStalkSegment {
    pub(crate) leaf_size: BambooLeafSize,
    pub(crate) thick: bool,
    pub(crate) stage: i64,
}

impl BambooStalkSegment {
    /// Parse the three Bedrock states exactly; `None`
    /// when any key is duplicated (never last-wins,
    /// even if both values agree), any unknown extra
    /// key is present, or any of the three
    /// is missing, mistyped or out of range (the
    /// caller then treats the cell as no stalk
    /// segment rather than inventing defaults).
    pub(crate) fn from_bedrock_states(
        states: &[(String, StateValue)],
    ) -> Option<Self> {
        let mut leaf_size = None;
        let mut thick = None;
        let mut stage = None;
        let mut seen: Vec<&str> = Vec::new();
        for (key, value) in states {
            // A repeated key is ambiguous input:
            // fail closed instead of last-wins.
            if seen.contains(&key.as_str()) {
                return None;
            }
            seen.push(key.as_str());
            match (key.as_str(), value) {
                ("bamboo_leaf_size", StateValue::Str(v)) => {
                    leaf_size = Some(match v.as_str() {
                        "no_leaves" => {
                            BambooLeafSize::NoLeaves
                        }
                        "small_leaves" => {
                            BambooLeafSize::SmallLeaves
                        }
                        "large_leaves" => {
                            BambooLeafSize::LargeLeaves
                        }
                        _ => return None,
                    });
                }
                ("bamboo_stalk_thickness",
                 StateValue::Str(v)) => {
                    thick = Some(match v.as_str() {
                        "thin" => false,
                        "thick" => true,
                        _ => return None,
                    });
                }
                ("age_bit", StateValue::Int(v))
                    if *v == 0 || *v == 1 =>
                {
                    stage = Some(*v);
                }
                ("bamboo_leaf_size"
                 | "bamboo_stalk_thickness" | "age_bit",
                 _) => return None,
                // Exact-state parse: an unknown extra
                // key is not this segment's state set,
                // so fail closed rather than ignoring
                // it (a single extra, not only a
                // repeated one).
                _ => return None,
            }
        }
        Some(BambooStalkSegment {
            leaf_size: leaf_size?,
            thick: thick?,
            stage: stage?,
        })
    }

    /// Crown demotion: this segment with only its
    /// leaf size rewritten; thickness and stage are
    /// carried over exactly, never defaulted and
    /// never copied from a neighbouring segment.
    /// Both crown sites (stalk bone meal and random
    /// tick) demote through here.
    fn demoted_to(
        self,
        leaf_size: BambooLeafSize,
    ) -> Self {
        Self {
            leaf_size,
            thick: self.thick,
            stage: self.stage,
        }
    }

    /// True iff `stage` is a real Horizon stage
    /// (0 or 1), the only values
    /// `from_bedrock_states` admits and the only
    /// `age_bit` values a write may carry. The
    /// fields are crate-visible, so growth helpers
    /// re-check this instead of trusting every
    /// constructor: an out-of-range stage preserved
    /// through crown demotion would stamp an
    /// invalid `age_bit` verbatim.
    fn stage_is_valid(self) -> bool {
        matches!(self.stage, 0 | 1)
    }

    fn cell(
        self,
        pos: (i32, i32, i32),
    ) -> BambooCell {
        BambooCell {
            pos,
            name: "minecraft:bamboo",
            bedrock_states: vec![
                ("age_bit".into(),
                 StateValue::Int(self.stage)),
                ("bamboo_leaf_size".into(),
                 StateValue::Str(
                     self.leaf_size.bedrock_str().into())),
                ("bamboo_stalk_thickness".into(),
                 StateValue::Str(
                     if self.thick { "thick" } else { "thin" }
                         .into())),
            ],
        }
    }
}

/// Horizon stalk bone meal, copied then harmonized
/// (`crates/horizon-world/src/level/bonemeal.rs`
/// `Kind::Bamboo` validity + perform, and
/// `level/tick.rs` `bamboo_grow`): NOT an
/// unconditional +1 default segment.
///
/// `segments` is the whole contiguous stalk,
/// bottom..=top, containing the clicked segment
/// (Horizon's outcome depends only on total height,
/// the top segment and the cells above it, never on
/// which segment was clicked); `bottom` is the
/// lowest segment's position. `build_height` is
/// `(min_y, max_y_exclusive)`, Horizon's
/// `is_inside_build_height`. `is_empty_at_y` answers
/// Horizon's `is_empty_block` (air) for the growth
/// cell in the stalk's column; it must answer safely
/// for any y it is handed, including one step past
/// the build height (the perform loop checks empty
/// before build height, unlike the validity gate).
///
/// Returns `None` for an invalid target — empty
/// stalk, any segment stage outside 0/1 (never
/// preserved into a demotion write), total height
/// >= 16, top stage 1, growth
/// cell outside build height or non-empty — with no
/// RNG drawn: the caller must not spend the bone
/// meal. Returns `Some(writes)` for a valid target:
/// spend, then apply `writes` in order. The count
/// roll is Horizon's `1 + next_int(2)` (1-2
/// `bamboo_grow` steps; `next_int_2` is only called
/// after validity passes, values above 1 clamp).
/// Each step re-gates (height < 16, current top
/// stage != 1, growth cell empty and inside build
/// height) and stops, keeping earlier writes, at
/// the first failure. `next_float` is drawn only
/// for a step whose stalk height is >= 11 (stage
/// roll, drawn even at height 15 where stage 1 is
/// forced; below 0.25 at height 11..=14 also gives
/// stage 1 -- Horizon's exact `>= 0.25` stage-0
/// test, so a NaN roll also gives stage 1).
///
/// Per `bamboo_grow` step the new segment's leaves
/// come from the segment BELOW the top, not the top
/// itself: small when that segment is absent or
/// leafless, otherwise large — and then, when a
/// segment sits below that one, the crown demotes:
/// below-top to small, below-that to none, each
/// preserving its own thickness and stage exactly.
/// The new segment is thick iff the top was thick
/// or the stalk is already 3+ tall; the top segment
/// itself is never rewritten.
pub(crate) fn bamboo_stalk_bonemeal(
    bottom: (i32, i32, i32),
    segments: &[BambooStalkSegment],
    build_height: (i32, i32),
    mut is_empty_at_y: impl FnMut(i32) -> bool,
    mut next_int_2: impl FnMut() -> u32,
    mut next_float: impl FnMut() -> f32,
) -> Option<Vec<BambooCell>> {
    let (min_y, max_y) = (build_height.0 as i64,
                          build_height.1 as i64);
    let inside = |y: i64| y >= min_y && y < max_y;
    // Validity gate, Horizon order: height, top
    // stage, build height, empty. No RNG yet. The
    // stage-validity arm is the boundary fail-close
    // (see `stage_is_valid`): it runs with the
    // height gate, before any probe or draw, so a
    // corrupt segment anywhere in the stalk --
    // not only a demoted one -- spends nothing.
    if segments.is_empty() || segments.len() >= 16
        || !segments.iter().all(|seg| seg.stage_is_valid())
    {
        return None;
    }
    if segments[segments.len() - 1].stage == 1 {
        return None;
    }
    let bottom_y = bottom.1 as i64;
    let growth_y = bottom_y + segments.len() as i64;
    if !inside(growth_y) {
        return None;
    }
    if !is_empty_at_y(growth_y as i32) {
        return None;
    }
    // Perform: 1-2 gated bamboo_grow steps.
    let count = 1 + next_int_2().min(1);
    let mut stalk: Vec<BambooStalkSegment> =
        segments.to_vec();
    let mut writes = Vec::new();
    for _ in 0..count {
        let height = stalk.len() as i64;
        let top_y = bottom_y + height - 1;
        let growth_y = top_y + 1;
        // Perform-loop gate, Horizon order: height,
        // stage, empty, build height. The first step
        // re-checks the growth cell validity saw.
        if height >= 16
            || stalk[stalk.len() - 1].stage == 1
            || !is_empty_at_y(growth_y as i32)
            || !inside(growth_y)
        {
            break;
        }
        let top = stalk[stalk.len() - 1];
        let below = stalk.len().checked_sub(2)
            .map(|i| stalk[i]);
        let below_two = stalk.len().checked_sub(3)
            .map(|i| stalk[i]);
        let leaf_size = match below {
            Some(b) if b.leaf_size
                != BambooLeafSize::NoLeaves =>
            {
                BambooLeafSize::LargeLeaves
            }
            _ => BambooLeafSize::SmallLeaves,
        };
        if leaf_size == BambooLeafSize::LargeLeaves
            && below_two.is_some()
        {
            // Demote the crown, preserving each
            // segment's thickness and stage; Horizon
            // writes both cells even when a leaf size
            // is unchanged (small -> small).
            let i = stalk.len() - 2;
            stalk[i] = stalk[i].demoted_to(
                BambooLeafSize::SmallLeaves);
            writes.push(stalk[i].cell(
                (bottom.0, (top_y - 1) as i32, bottom.2)));
            let i = stalk.len() - 3;
            stalk[i] = stalk[i].demoted_to(
                BambooLeafSize::NoLeaves);
            writes.push(stalk[i].cell(
                (bottom.0, (top_y - 2) as i32, bottom.2)));
        }
        // Horizon's exact stage-0 test:
        // `(height < 11 || roll >= 0.25) &&
        // height != 15`, short-circuiting the draw
        // below 11; a NaN roll yields stage 1.
        let stage = if height < 11 {
            0
        } else if next_float() >= 0.25 && height != 15 {
            0
        } else {
            1
        };
        let grown = BambooStalkSegment {
            leaf_size,
            thick: top.thick || below_two.is_some(),
            stage,
        };
        stalk.push(grown);
        writes.push(grown.cell(
            (bottom.0, growth_y as i32, bottom.2)));
    }
    Some(writes)
}

#[cfg(all(test, feature = "g1-tests"))]
mod bamboo_stalk_bonemeal_tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    fn seg(
        leaf_size: BambooLeafSize,
        thick: bool,
        stage: i64,
    ) -> BambooStalkSegment {
        BambooStalkSegment { leaf_size, thick, stage }
    }

    fn no_float() -> f32 {
        panic!("stage float drawn below height 11")
    }

    #[test]
    fn one_and_two_steps_demote_crown_in_order() {
        use BambooLeafSize::*;
        let stalk = [
            seg(NoLeaves, true, 0),
            seg(SmallLeaves, true, 0),
            seg(LargeLeaves, true, 0),
        ];
        let one = bamboo_stalk_bonemeal(
            (8, 64, 8), &stalk, (-64, 320),
            |_| true, || 0, no_float)
            .expect("valid target");
        assert_eq!(one, vec![
            seg(SmallLeaves, true, 0).cell((8, 65, 8)),
            seg(NoLeaves, true, 0).cell((8, 64, 8)),
            seg(LargeLeaves, true, 0).cell((8, 67, 8)),
        ]);
        // Second step: below-top is the old top
        // (large), so it demotes to small and the
        // already-demoted segment to none.
        let two = bamboo_stalk_bonemeal(
            (8, 64, 8), &stalk, (-64, 320),
            |_| true, || 1, no_float)
            .expect("valid target");
        assert_eq!(two, vec![
            seg(SmallLeaves, true, 0).cell((8, 65, 8)),
            seg(NoLeaves, true, 0).cell((8, 64, 8)),
            seg(LargeLeaves, true, 0).cell((8, 67, 8)),
            seg(SmallLeaves, true, 0).cell((8, 66, 8)),
            seg(NoLeaves, true, 0).cell((8, 65, 8)),
            seg(LargeLeaves, true, 0).cell((8, 68, 8)),
        ]);
        // A roll above next_int(2)'s range clamps to
        // two steps, never more.
        let clamped = bamboo_stalk_bonemeal(
            (8, 64, 8), &stalk, (-64, 320),
            |_| true, || 7, no_float)
            .expect("valid target");
        assert_eq!(clamped, two);
    }

    #[test]
    fn invalid_targets_spend_nothing_draw_nothing() {
        use BambooLeafSize::*;
        let empty_calls = Cell::new(0);
        let mut run = |stalk: &[BambooStalkSegment],
                       build: (i32, i32),
                       empty: bool| {
            bamboo_stalk_bonemeal(
                (0, 64, 0), stalk, build,
                |_| {
                    empty_calls.set(empty_calls.get() + 1);
                    empty
                },
                || panic!("count drawn for invalid target"),
                no_float)
        };
        // Empty stalk, full 16, stage-1 top: the
        // empty check is not even reached.
        assert_eq!(run(&[], (-64, 320), true), None);
        assert_eq!(run(&[seg(NoLeaves, true, 0); 16],
                        (-64, 320), true), None);
        assert_eq!(run(&[seg(LargeLeaves, true, 1)],
                        (-64, 320), true), None);
        assert_eq!(empty_calls.get(), 0);
        // Growth cell at/above max_y (exclusive):
        // build height gates before empty.
        assert_eq!(run(&[seg(SmallLeaves, false, 0)],
                        (-64, 65), true), None);
        assert_eq!(empty_calls.get(), 0);
        // Growth cell below min_y likewise: build
        // height gates before empty, and the count
        // and stage rolls stay undrawn (the closures
        // above panic on either draw).
        assert_eq!(run(&[seg(SmallLeaves, false, 0)],
                        (66, 320), true), None);
        assert_eq!(empty_calls.get(), 0);
        // Blocked growth cell.
        assert_eq!(run(&[seg(SmallLeaves, false, 0)],
                        (-64, 320), false), None);
        assert_eq!(empty_calls.get(), 1);
    }

    #[test]
    fn invalid_every_reason_combination_no_spend() {
        use BambooLeafSize::*;
        // All 16 subsets of the four validity
        // defects -- overfull (16), stage-1 top,
        // growth cell at max_y, blocked growth
        // cell -- not only each defect alone:
        // every non-empty subset is `None` (the
        // caller keeps the bone meal), draws
        // neither RNG, and probes the growth
        // cell only when blocked is the sole
        // defect (the earlier gates short-
        // circuit before the probe). The empty
        // subset is the sole spender: validity
        // and the perform step each probe once,
        // the count roll is drawn once, and no
        // stage float is drawn below height 11.
        for mask in 0..16u32 {
            let overfull = mask & 1 != 0;
            let stage_one = mask & 2 != 0;
            let out_of_build = mask & 4 != 0;
            let blocked = mask & 8 != 0;
            let height = if overfull { 16 } else { 1 };
            let mut stalk =
                vec![seg(NoLeaves, true, 0); height];
            if stage_one {
                stalk[height - 1].stage = 1;
            }
            let max_y = if out_of_build {
                64 + height as i32
            } else {
                320
            };
            let probes = Cell::new(0);
            let counts = Cell::new(0);
            let floats = Cell::new(0);
            let out = bamboo_stalk_bonemeal(
                (0, 64, 0), &stalk, (-64, max_y),
                |y| {
                    probes.set(probes.get() + 1);
                    assert_eq!(y, 64 + height as i32);
                    !blocked
                },
                || {
                    counts.set(counts.get() + 1);
                    0
                },
                || {
                    floats.set(floats.get() + 1);
                    0.99
                });
            if mask == 0 {
                assert_eq!(out, Some(vec![
                    seg(SmallLeaves, true, 0)
                        .cell((0, 65, 0))]));
                assert_eq!(
                    (probes.get(), counts.get(),
                     floats.get()),
                    (2, 1, 0));
            } else {
                assert_eq!(out, None, "mask {mask:04b}");
                assert_eq!(
                    (probes.get(), counts.get(),
                     floats.get()),
                    (usize::from(mask == 8), 0, 0),
                    "mask {mask:04b}");
            }
        }
    }

    #[test]
    fn overfull_high_invalid_no_rng_count_drawn_once() {
        use BambooLeafSize::*;
        let empty_calls = Cell::new(0);
        let mut run = |stalk: &[BambooStalkSegment],
                       empty: bool| {
            bamboo_stalk_bonemeal(
                (0, 64, 0), stalk, (-64, 320),
                |_| {
                    empty_calls.set(empty_calls.get() + 1);
                    empty
                },
                || panic!("count drawn for invalid target"),
                || panic!("float drawn for invalid target"))
        };
        // Overfull is >= 16, not only exactly 16:
        // neither the empty probe nor either RNG
        // closure is reached.
        assert_eq!(run(&[seg(NoLeaves, true, 0); 17],
                        true), None);
        assert_eq!(empty_calls.get(), 0);
        // Stage-1 top at height 15 likewise draws
        // no stage float (the float closure panics)
        // and never probes the growth cell.
        let mut stalk15 = [seg(NoLeaves, true, 0); 15];
        stalk15[14] = seg(LargeLeaves, true, 1);
        assert_eq!(run(&stalk15, true), None);
        assert_eq!(empty_calls.get(), 0);
        // Blocked growth cell at height 15: probed
        // once, still no count or float draw.
        assert_eq!(run(&[seg(NoLeaves, true, 0); 15],
                        false), None);
        assert_eq!(empty_calls.get(), 1);
        // The 1-2 count roll is drawn exactly once
        // for a two-step perform, not once per step.
        let counts = Cell::new(0);
        let stalk = [
            seg(NoLeaves, true, 0),
            seg(SmallLeaves, true, 0),
            seg(LargeLeaves, true, 0),
        ];
        let out = bamboo_stalk_bonemeal(
            (8, 64, 8), &stalk, (-64, 320),
            |_| true,
            || {
                counts.set(counts.get() + 1);
                1
            },
            no_float)
            .expect("valid target");
        assert_eq!(counts.get(), 1);
        assert_eq!(out.len(), 6);
        // Two segments, thick top over a thin
        // leafless below-top: small new segment,
        // thick from the top alone, no demotion
        // writes (nothing below the below-top).
        let stalk = [
            seg(NoLeaves, false, 0),
            seg(LargeLeaves, true, 0),
        ];
        let out = bamboo_stalk_bonemeal(
            (1, 10, 2), &stalk, (-64, 320),
            |_| true, || 0, no_float)
            .expect("valid target");
        assert_eq!(out, vec![
            seg(SmallLeaves, true, 0).cell((1, 12, 2)),
        ]);
    }

    #[test]
    fn second_step_regates_and_keeps_first() {
        use BambooLeafSize::*;
        // Height 15: forced stage 1 (float still
        // drawn), second step stops at height 16.
        let draws = Cell::new(0);
        let stalk15 = [seg(NoLeaves, true, 0); 15];
        let out = bamboo_stalk_bonemeal(
            (0, 64, 0), &stalk15, (-64, 320),
            |_| true, || 1,
            || {
                draws.set(draws.get() + 1);
                0.99
            })
            .expect("valid target");
        assert_eq!(draws.get(), 1);
        assert_eq!(out.last().unwrap(),
                   &seg(SmallLeaves, true, 1)
                       .cell((0, 79, 0)));
        // Height 11, roll under 0.25: stage 1 top
        // stops the second step.
        let stalk11 = [seg(NoLeaves, true, 0); 11];
        let out = bamboo_stalk_bonemeal(
            (0, 64, 0), &stalk11, (-64, 320),
            |_| true, || 1, || 0.1)
            .expect("valid target");
        assert_eq!(out.len(), 1);
        assert_eq!(out.last().unwrap(),
                   &seg(SmallLeaves, true, 1)
                       .cell((0, 75, 0)));
        // Roll exactly 0.25 keeps stage 0, so both
        // steps run (float drawn per step).
        let draws = Cell::new(0);
        let out = bamboo_stalk_bonemeal(
            (0, 64, 0), &stalk11, (-64, 320),
            |_| true, || 1,
            || {
                draws.set(draws.get() + 1);
                0.25
            })
            .expect("valid target");
        assert_eq!(draws.get(), 2);
        assert_eq!(out.len(), 2);
        assert_eq!(out.last().unwrap(),
                   &seg(SmallLeaves, true, 0)
                       .cell((0, 76, 0)));
        // Blocked second growth cell: one step only.
        let stalk = [seg(NoLeaves, true, 0); 3];
        let seen = RefCell::new(Vec::new());
        let out = bamboo_stalk_bonemeal(
            (0, 64, 0), &stalk, (-64, 320),
            |y| {
                seen.borrow_mut().push(y);
                y != 68
            },
            || 1, no_float)
            .expect("valid target");
        assert_eq!(out.len(), 1);
        // Validity, then the loop re-checks step 1
        // and probes step 2's cell.
        assert_eq!(*seen.borrow(), vec![67, 67, 68]);
        // Second growth cell past build height: the
        // loop probes empty before build height.
        let seen = RefCell::new(Vec::new());
        let out = bamboo_stalk_bonemeal(
            (0, 64, 0), &stalk, (-64, 68),
            |y| {
                seen.borrow_mut().push(y);
                true
            },
            || 1, no_float)
            .expect("valid target");
        assert_eq!(out.len(), 1);
        assert_eq!(*seen.borrow(), vec![67, 67, 68]);
    }

    #[test]
    fn leaves_thickness_stage_preserved_not_default() {
        use BambooLeafSize::*;
        // Demotion preserves each segment's own
        // thickness/stage; new segment is thick from
        // the 3-tall stalk even under a thin top.
        let stalk = [
            seg(SmallLeaves, true, 1),
            seg(LargeLeaves, false, 1),
            seg(NoLeaves, false, 0),
        ];
        let out = bamboo_stalk_bonemeal(
            (1, 10, 2), &stalk, (-64, 320),
            |_| true, || 0, no_float)
            .expect("valid target");
        assert_eq!(out, vec![
            seg(SmallLeaves, false, 1).cell((1, 11, 2)),
            seg(NoLeaves, true, 1).cell((1, 10, 2)),
            seg(LargeLeaves, true, 0).cell((1, 13, 2)),
        ]);
        // Top's own leaves are irrelevant: leafless
        // below-top means a small new segment and no
        // demotion writes.
        let stalk = [
            seg(NoLeaves, true, 0),
            seg(NoLeaves, true, 0),
            seg(LargeLeaves, true, 0),
        ];
        let out = bamboo_stalk_bonemeal(
            (1, 10, 2), &stalk, (-64, 320),
            |_| true, || 0, no_float)
            .expect("valid target");
        assert_eq!(out, vec![
            seg(SmallLeaves, true, 0).cell((1, 13, 2)),
        ]);
        // One segment: small leaves, thickness
        // follows the top alone.
        for (thick, want) in [(false, false),
                              (true, true)] {
            let out = bamboo_stalk_bonemeal(
                (1, 10, 2),
                &[seg(LargeLeaves, thick, 0)],
                (-64, 320), |_| true, || 0, no_float)
                .expect("valid target");
            assert_eq!(out, vec![
                seg(SmallLeaves, want, 0).cell((1, 11, 2)),
            ]);
        }
        // Two segments, leafy below-top: large new
        // segment, no demotion (nothing below that),
        // still thin under a thin top.
        let stalk = [
            seg(LargeLeaves, true, 0),
            seg(SmallLeaves, false, 0),
        ];
        let out = bamboo_stalk_bonemeal(
            (1, 10, 2), &stalk, (-64, 320),
            |_| true, || 0, no_float)
            .expect("valid target");
        assert_eq!(out, vec![
            seg(LargeLeaves, false, 0).cell((1, 12, 2)),
        ]);
    }

    #[test]
    fn two_step_demotion_preserves_each_segment() {
        use BambooLeafSize::*;
        // Distinct thickness/stage per segment, so
        // neither demotion step can pass by copying
        // a neighbour or falling back to defaults:
        // step 1 demotes the thin stage-1 middle and
        // thick stage-1 base; step 2 demotes the old
        // thin stage-0 top and re-demotes the middle,
        // still thin and stage 1. Both grown segments
        // are thick from the 3+ stalk, stage 0.
        let stalk = [
            seg(LargeLeaves, true, 1),
            seg(LargeLeaves, false, 1),
            seg(LargeLeaves, false, 0),
        ];
        let out = bamboo_stalk_bonemeal(
            (1, 10, 2), &stalk, (-64, 320),
            |_| true, || 1, no_float)
            .expect("valid target");
        assert_eq!(out, vec![
            seg(SmallLeaves, false, 1).cell((1, 11, 2)),
            seg(NoLeaves, true, 1).cell((1, 10, 2)),
            seg(LargeLeaves, true, 0).cell((1, 13, 2)),
            seg(SmallLeaves, false, 0).cell((1, 12, 2)),
            seg(NoLeaves, false, 1).cell((1, 11, 2)),
            seg(LargeLeaves, true, 0).cell((1, 14, 2)),
        ]);
    }

    #[test]
    fn crown_demotion_preserves_thickness_stage_factorial(
    ) {
        use BambooLeafSize::*;
        // Every thickness x stage combination for the
        // below-top segment crossed with every one for
        // the below-that segment: demotion must keep
        // EACH segment's own pair (below-top -> small
        // leaves, below-that -> none), never a default
        // thin/stage-0, the neighbour's pair, or the
        // top's (top thickness opposes below-top's,
        // top stage 0). Expected cells spell the
        // Bedrock states literally, so a thickness/
        // stage swap in serialisation cannot hide
        // behind a shared seg(..).cell() construction.
        // Both crown entry points (bone meal count 1
        // and random tick) must agree exactly; the
        // grown segment is large/thick/stage-0 (3-tall
        // stalk, height < 11 draws no stage float).
        let want = |pos, leaf: &str, thick, stage| {
            BambooCell {
                pos,
                name: "minecraft:bamboo",
                bedrock_states: vec![
                    ("age_bit".to_string(),
                     StateValue::Int(stage)),
                    ("bamboo_leaf_size".to_string(),
                     StateValue::Str(leaf.into())),
                    ("bamboo_stalk_thickness".to_string(),
                     StateValue::Str(
                         if thick { "thick" } else { "thin" }
                             .into())),
                ],
            }
        };
        for below_thick in [false, true] {
            for below_stage in [0, 1] {
                for base_thick in [false, true] {
                    for base_stage in [0, 1] {
                        let stalk = [
                            seg(SmallLeaves,
                                base_thick, base_stage),
                            seg(LargeLeaves,
                                below_thick, below_stage),
                            seg(LargeLeaves,
                                !below_thick, 0),
                        ];
                        let expected = vec![
                            want((1, 11, 2), "small_leaves",
                                 below_thick, below_stage),
                            want((1, 10, 2), "no_leaves",
                                 base_thick, base_stage),
                            want((1, 13, 2), "large_leaves",
                                 true, 0),
                        ];
                        let ctx = format!(
                            "below thick={below_thick} \
                             stage={below_stage} base \
                             thick={base_thick} \
                             stage={base_stage}");
                        assert_eq!(
                            bamboo_stalk_bonemeal(
                                (1, 10, 2), &stalk,
                                (-64, 320),
                                |_| true, || 0, no_float),
                            Some(expected.clone()),
                            "bone meal {ctx}");
                        assert_eq!(
                            bamboo_random_tick_growth(
                                (1, 10, 2), &stalk,
                                true, 15, || 0, no_float),
                            Some(expected),
                            "random tick {ctx}");
                    }
                }
            }
        }
    }

    #[test]
    fn two_step_demotion_factorial_invalid_no_rng() {
        use BambooLeafSize::*;
        // Two-step counterpart of the one-step
        // factorial above, at height 11 so both
        // steps draw the stage float: every
        // thickness x stage pair for the below-top
        // segment crossed with every pair for the
        // below-that segment (top thickness opposes
        // below-top's, top stage 0). Step 1 demotes
        // below-top -> small and below-that -> none;
        // step 2 demotes the old top -> small and
        // RE-demotes below-top small -> none. Each
        // write keeps its own segment's pair --
        // never a default thin/stage-0, a
        // neighbour's pair, or the grown segment's
        // thick/stage-0 -- spelled as literal
        // Bedrock states, so a thickness/stage
        // serialisation swap cannot hide behind a
        // shared seg(..).cell() construction. Roll
        // exactly 0.25 keeps both grown segments
        // stage 0; count drawn once, float per step.
        // Each combination then re-runs invalid on
        // build height alone -- up front at both
        // edges (no probe, no draw) and at step 2
        // only (step 1's demotions stand, the exact
        // probe sequence pinned).
        let want = |pos, leaf: &str, thick, stage| {
            BambooCell {
                pos,
                name: "minecraft:bamboo",
                bedrock_states: vec![
                    ("age_bit".to_string(),
                     StateValue::Int(stage)),
                    ("bamboo_leaf_size".to_string(),
                     StateValue::Str(leaf.into())),
                    ("bamboo_stalk_thickness".to_string(),
                     StateValue::Str(
                         if thick { "thick" } else { "thin" }
                             .into())),
                ],
            }
        };
        for below_thick in [false, true] {
            for below_stage in [0, 1] {
                for base_thick in [false, true] {
                    for base_stage in [0, 1] {
                        let mut stalk = vec![
                            seg(NoLeaves, true, 0); 8];
                        stalk.push(seg(LargeLeaves,
                            base_thick, base_stage));
                        stalk.push(seg(LargeLeaves,
                            below_thick, below_stage));
                        stalk.push(seg(LargeLeaves,
                            !below_thick, 0));
                        let ctx = format!(
                            "below thick={below_thick} \
                             stage={below_stage} base \
                             thick={base_thick} \
                             stage={base_stage}");
                        let counts = Cell::new(0);
                        let floats = Cell::new(0);
                        let out = bamboo_stalk_bonemeal(
                            (8, 64, 8), &stalk,
                            (-64, 320), |_| true,
                            || {
                                counts.set(
                                    counts.get() + 1);
                                1
                            },
                            || {
                                floats.set(
                                    floats.get() + 1);
                                0.25
                            })
                            .expect("valid target");
                        assert_eq!(out, vec![
                            want((8, 73, 8),
                                 "small_leaves",
                                 below_thick,
                                 below_stage),
                            want((8, 72, 8),
                                 "no_leaves",
                                 base_thick, base_stage),
                            want((8, 75, 8),
                                 "large_leaves",
                                 true, 0),
                            want((8, 74, 8),
                                 "small_leaves",
                                 !below_thick, 0),
                            want((8, 73, 8),
                                 "no_leaves",
                                 below_thick,
                                 below_stage),
                            want((8, 76, 8),
                                 "large_leaves",
                                 true, 0),
                        ], "two-step {ctx}");
                        assert_eq!(
                            (counts.get(), floats.get()),
                            (1, 2), "rng {ctx}");
                        // Same demotable crown made
                        // invalid up front (stage-1
                        // top): gates before the empty
                        // probe, draws no count or
                        // float, emits no demotion --
                        // whatever the crown pairs.
                        let mut stage1 = stalk.clone();
                        stage1[10] = seg(LargeLeaves,
                            !below_thick, 1);
                        assert_eq!(
                            bamboo_stalk_bonemeal(
                                (8, 64, 8), &stage1,
                                (-64, 320),
                                |_| panic!(
                                    "empty probed for \
                                     stage-1 top"),
                                || panic!(
                                    "count drawn when \
                                     invalid"),
                                || panic!(
                                    "float drawn when \
                                     invalid")),
                            None, "invalid {ctx}");
                        // Same crown invalid on build
                        // height alone, both edges:
                        // growth cell 75 at max_y
                        // (exclusive) and below min_y
                        // 76. The validity gate checks
                        // height before the empty
                        // probe, so neither edge probes
                        // empty, draws count or float,
                        // or emits a demotion --
                        // whatever the crown pairs.
                        for build in [(-64, 75), (76, 320)] {
                            assert_eq!(
                                bamboo_stalk_bonemeal(
                                    (8, 64, 8), &stalk,
                                    build,
                                    |_| panic!(
                                        "empty probed past \
                                         height gate"),
                                    || panic!(
                                        "count drawn when \
                                         height-invalid"),
                                    || panic!(
                                        "float drawn when \
                                         height-invalid")),
                                None,
                                "height-invalid {ctx} \
                                 build={build:?}");
                        }
                        // Invalid SECOND step on build
                        // height alone (the blocked and
                        // stage-1 second steps are
                        // pinned below): max_y 76
                        // admits step 1's growth at 75,
                        // step 2's cell 76 is outside.
                        // Step 1's demotions keep each
                        // segment's own pair; the gated
                        // step adds no second demotion
                        // and re-draws neither count
                        // nor float. Probes pin the
                        // order: validity, step 1
                        // re-check, then step 2's
                        // out-of-build cell (the perform
                        // loop probes empty before build
                        // height, unlike the validity
                        // gate above).
                        let seen = RefCell::new(Vec::new());
                        let counts = Cell::new(0);
                        let floats = Cell::new(0);
                        let out = bamboo_stalk_bonemeal(
                            (8, 64, 8), &stalk, (-64, 76),
                            |y| {
                                seen.borrow_mut().push(y);
                                true
                            },
                            || {
                                counts.set(
                                    counts.get() + 1);
                                1
                            },
                            || {
                                floats.set(
                                    floats.get() + 1);
                                0.25
                            })
                            .expect("valid target spends");
                        assert_eq!(out, vec![
                            want((8, 73, 8),
                                 "small_leaves",
                                 below_thick,
                                 below_stage),
                            want((8, 72, 8),
                                 "no_leaves",
                                 base_thick, base_stage),
                            want((8, 75, 8),
                                 "large_leaves",
                                 true, 0),
                        ], "height-gated step 2 {ctx}");
                        assert_eq!(
                            (counts.get(), floats.get()),
                            (1, 1),
                            "height-gated rng {ctx}");
                        assert_eq!(*seen.borrow(),
                                   vec![75, 75, 76],
                                   "height-gated probes \
                                    {ctx}");
                    }
                }
            }
        }
    }

    #[test]
    fn two_step_demotion_invalid_draws_no_rng() {
        use BambooLeafSize::*;
        // Height 11 with a leafy crown: a valid
        // two-step perform would demote on BOTH
        // steps (below-top large -> small, below-
        // that large -> none, then the old top ->
        // small and the demoted segment -> none)
        // and draw the stage float per step. Pin
        // that neither an invalid target nor an
        // invalid second step draws any RNG or
        // emits a demotion write for the step that
        // never runs.
        let mut stalk =
            vec![seg(NoLeaves, true, 0); 8];
        stalk.push(seg(LargeLeaves, true, 1));
        stalk.push(seg(LargeLeaves, false, 1));
        stalk.push(seg(LargeLeaves, false, 0));
        // Invalid up front, same demotable crown:
        // stage-1 top and growth outside build
        // height (at max_y, below min_y) gate
        // before the empty probe; a blocked growth
        // cell probes exactly once. Count and
        // float closures panic on any draw.
        let seen = RefCell::new(Vec::new());
        let mut stage1 = stalk.clone();
        stage1[10] = seg(LargeLeaves, false, 1);
        for (target, build, empty) in [
            (&stage1, (-64, 320), true),
            (&stalk, (-64, 75), true),
            (&stalk, (76, 320), true),
            (&stalk, (-64, 320), false),
        ] {
            assert_eq!(bamboo_stalk_bonemeal(
                (8, 64, 8), target, build,
                |y| {
                    seen.borrow_mut().push(y);
                    empty
                },
                || panic!("count drawn when invalid"),
                || panic!("float drawn when invalid")),
                None);
        }
        assert_eq!(*seen.borrow(), vec![75]);
        // Valid first step, blocked second growth
        // cell: step 1 demotes the crown and grows
        // stage 0 (roll exactly 0.25); the invalid
        // second step keeps those writes only --
        // no second demotion, count drawn once,
        // float drawn once (not re-drawn for the
        // gated step). Probes: validity, step 1
        // re-check, step 2's blocked cell.
        let seen = RefCell::new(Vec::new());
        let counts = Cell::new(0);
        let floats = Cell::new(0);
        let out = bamboo_stalk_bonemeal(
            (8, 64, 8), &stalk, (-64, 320),
            |y| {
                seen.borrow_mut().push(y);
                y != 76
            },
            || {
                counts.set(counts.get() + 1);
                1
            },
            || {
                floats.set(floats.get() + 1);
                0.25
            })
            .expect("valid target spends");
        assert_eq!(out, vec![
            seg(SmallLeaves, false, 1).cell((8, 73, 8)),
            seg(NoLeaves, true, 1).cell((8, 72, 8)),
            seg(LargeLeaves, true, 0).cell((8, 75, 8)),
        ]);
        assert_eq!((counts.get(), floats.get()), (1, 1));
        assert_eq!(*seen.borrow(), vec![75, 75, 76]);
        // Same crown, roll under 0.25: step 1
        // demotes and grows a stage-1 top, so the
        // second step is invalid on stage alone --
        // it gates before even probing the growth
        // cell, draws no second float, and emits
        // no second demotion.
        let seen = RefCell::new(Vec::new());
        let counts = Cell::new(0);
        let floats = Cell::new(0);
        let out = bamboo_stalk_bonemeal(
            (8, 64, 8), &stalk, (-64, 320),
            |y| {
                seen.borrow_mut().push(y);
                true
            },
            || {
                counts.set(counts.get() + 1);
                1
            },
            || {
                floats.set(floats.get() + 1);
                0.1
            })
            .expect("valid target spends");
        assert_eq!(out, vec![
            seg(SmallLeaves, false, 1).cell((8, 73, 8)),
            seg(NoLeaves, true, 1).cell((8, 72, 8)),
            seg(LargeLeaves, true, 1).cell((8, 75, 8)),
        ]);
        assert_eq!((counts.get(), floats.get()), (1, 1));
        assert_eq!(*seen.borrow(), vec![75, 75]);
    }

    #[test]
    fn stage_roll_boundaries_and_build_edges() {
        use BambooLeafSize::*;
        // NaN roll: Horizon's `>= 0.25` stage-0
        // test fails, so stage 1 (not stage 0).
        let stalk11 = [seg(NoLeaves, true, 0); 11];
        let out = bamboo_stalk_bonemeal(
            (0, 64, 0), &stalk11, (-64, 320),
            |_| true, || 0, || f32::NAN)
            .expect("valid target");
        assert_eq!(out, vec![
            seg(SmallLeaves, true, 1).cell((0, 75, 0)),
        ]);
        // Height 10 -> 11 across the two steps: the
        // float is drawn only for the second step,
        // whose roll then decides its stage.
        let draws = Cell::new(0);
        let stalk10 = [seg(NoLeaves, true, 0); 10];
        let out = bamboo_stalk_bonemeal(
            (0, 64, 0), &stalk10, (-64, 320),
            |_| true, || 1,
            || {
                draws.set(draws.get() + 1);
                0.1
            })
            .expect("valid target");
        assert_eq!(draws.get(), 1);
        assert_eq!(out, vec![
            seg(SmallLeaves, true, 0).cell((0, 74, 0)),
            seg(SmallLeaves, true, 1).cell((0, 75, 0)),
        ]);
        // Height 14 -> 15: roll exactly 0.25 keeps
        // stage 0, then height 15 forces stage 1
        // despite a high roll; both steps draw.
        let draws = Cell::new(0);
        let stalk14 = [seg(NoLeaves, true, 0); 14];
        let out = bamboo_stalk_bonemeal(
            (0, 64, 0), &stalk14, (-64, 320),
            |_| true, || 1,
            || {
                draws.set(draws.get() + 1);
                if draws.get() == 1 { 0.25 } else { 0.99 }
            })
            .expect("valid target");
        assert_eq!(draws.get(), 2);
        assert_eq!(out, vec![
            seg(SmallLeaves, true, 0).cell((0, 78, 0)),
            seg(SmallLeaves, true, 1).cell((0, 79, 0)),
        ]);
        // Small below-top still grows large leaves
        // and demotes: the small -> small write is
        // emitted even though it is unchanged,
        // preserving thickness and stage.
        let stalk = [
            seg(LargeLeaves, true, 1),
            seg(SmallLeaves, false, 1),
            seg(NoLeaves, false, 0),
        ];
        let out = bamboo_stalk_bonemeal(
            (1, 10, 2), &stalk, (-64, 320),
            |_| true, || 0, no_float)
            .expect("valid target");
        assert_eq!(out, vec![
            seg(SmallLeaves, false, 1).cell((1, 11, 2)),
            seg(NoLeaves, true, 1).cell((1, 10, 2)),
            seg(LargeLeaves, true, 0).cell((1, 13, 2)),
        ]);
        // Growth cell exactly at max_y - 1 and
        // exactly at min_y are inside build height.
        let one = [seg(SmallLeaves, false, 0)];
        let out = bamboo_stalk_bonemeal(
            (0, 64, 0), &one, (-64, 66),
            |_| true, || 0, no_float)
            .expect("growth at max_y - 1");
        assert_eq!(out, vec![
            seg(SmallLeaves, false, 0).cell((0, 65, 0)),
        ]);
        let out = bamboo_stalk_bonemeal(
            (0, 63, 0), &one, (64, 320),
            |_| true, || 0, no_float)
            .expect("growth at min_y");
        assert_eq!(out, vec![
            seg(SmallLeaves, false, 0).cell((0, 64, 0)),
        ]);
    }

    #[test]
    fn first_step_empty_flip_is_some_with_no_writes() {
        use BambooLeafSize::*;
        // Validity sees the growth cell empty, then
        // it fills before the perform loop re-check:
        // the target was valid, so this is `Some`
        // (the caller spends the bone meal) with
        // zero writes -- not `None`, which would
        // refund it. The count roll is still drawn
        // exactly once; at height 11 the stage float
        // is not drawn, because the step gates out
        // before `bamboo_grow`. Both probes hit the
        // same growth cell.
        let stalk = [seg(NoLeaves, true, 0); 11];
        let seen = RefCell::new(Vec::new());
        let counts = Cell::new(0);
        let out = bamboo_stalk_bonemeal(
            (0, 64, 0), &stalk, (-64, 320),
            |y| {
                let mut seen = seen.borrow_mut();
                seen.push(y);
                seen.len() == 1
            },
            || {
                counts.set(counts.get() + 1);
                1
            },
            || panic!("stage float drawn for gated step"))
            .expect("valid target spends");
        assert_eq!(out, Vec::new());
        assert_eq!(counts.get(), 1);
        assert_eq!(*seen.borrow(), vec![75, 75]);
    }

    #[test]
    fn segment_parses_bedrock_states_exactly() {
        use BambooLeafSize::*;
        let states = vec![
            ("age_bit".to_string(), StateValue::Int(1)),
            ("bamboo_leaf_size".to_string(),
             StateValue::Str("large_leaves".into())),
            ("bamboo_stalk_thickness".to_string(),
             StateValue::Str("thick".into())),
        ];
        assert_eq!(
            BambooStalkSegment::from_bedrock_states(
                &states),
            Some(seg(LargeLeaves, true, 1)));
        // Missing, bogus and mistyped states reject
        // instead of defaulting.
        assert_eq!(
            BambooStalkSegment::from_bedrock_states(
                &states[..2]),
            None);
        let mut bogus = states.clone();
        bogus[1].1 = StateValue::Str("large".into());
        assert_eq!(
            BambooStalkSegment::from_bedrock_states(
                &bogus),
            None);
        let mut mistyped = states.clone();
        mistyped[0].1 = StateValue::Str("1".into());
        assert_eq!(
            BambooStalkSegment::from_bedrock_states(
                &mistyped),
            None);
        // Duplicate keys fail closed, never
        // last-wins: conflicting repeats of each
        // known key and an identical repeat reject.
        for (key, value) in [
            ("age_bit", StateValue::Int(0)),
            ("age_bit", StateValue::Int(1)),
            ("bamboo_leaf_size",
             StateValue::Str("small_leaves".into())),
            ("bamboo_stalk_thickness",
             StateValue::Str("thin".into())),
        ] {
            let mut dup = states.clone();
            dup.push((key.to_string(), value));
            assert_eq!(
                BambooStalkSegment::from_bedrock_states(
                    &dup),
                None, "duplicate {key}");
        }
        // An unknown extra key fails closed, in any
        // position and of any type -- a single extra
        // (not only a repeated one) and near-miss
        // spellings of a known key included.
        for (key, value) in [
            ("extra", StateValue::Int(0)),
            ("extra", StateValue::Str("x".into())),
            ("age_bits", StateValue::Int(1)),
            ("Bamboo_leaf_size",
             StateValue::Str("large_leaves".into())),
            ("", StateValue::Int(0)),
        ] {
            for at in 0..=states.len() {
                let mut extra = states.clone();
                extra.insert(
                    at, (key.to_string(), value.clone()));
                assert_eq!(
                    BambooStalkSegment::from_bedrock_states(
                        &extra),
                    None, "extra {key:?} at {at}");
            }
        }
        // Exact parse preserved: order of the three
        // valid states does not matter.
        let shuffled = vec![
            states[2].clone(),
            states[0].clone(),
            states[1].clone(),
        ];
        assert_eq!(
            BambooStalkSegment::from_bedrock_states(
                &shuffled),
            Some(seg(LargeLeaves, true, 1)));
        let shuffled = vec![
            states[1].clone(),
            states[2].clone(),
            states[0].clone(),
        ];
        assert_eq!(
            BambooStalkSegment::from_bedrock_states(
                &shuffled),
            Some(seg(LargeLeaves, true, 1)));
        // The remaining shuffles complete all six
        // orders of the valid trio (original order
        // and two shuffles are pinned above).
        for order in
            [[0, 2, 1], [1, 0, 2], [2, 1, 0]]
        {
            let shuffled: Vec<_> = order.iter()
                .map(|&i| states[i].clone()).collect();
            assert_eq!(
                BambooStalkSegment::from_bedrock_states(
                    &shuffled),
                Some(seg(LargeLeaves, true, 1)),
                "order {order:?}");
        }
        // Shuffled parsing is not special to the
        // large/thick/stage-1 trio above: all twelve
        // valid leaf x thickness x stage combinations
        // parse to their exact segment in all six
        // key orders.
        for (leaf, leaf_str) in [
            (NoLeaves, "no_leaves"),
            (SmallLeaves, "small_leaves"),
            (LargeLeaves, "large_leaves"),
        ] {
            for (thick, thick_str) in
                [(false, "thin"), (true, "thick")]
            {
                for stage in [0, 1] {
                    let trio = vec![
                        ("age_bit".to_string(),
                         StateValue::Int(stage)),
                        ("bamboo_leaf_size".to_string(),
                         StateValue::Str(
                             leaf_str.into())),
                        ("bamboo_stalk_thickness"
                            .to_string(),
                         StateValue::Str(
                             thick_str.into())),
                    ];
                    for order in [
                        [0, 1, 2], [0, 2, 1],
                        [1, 0, 2], [1, 2, 0],
                        [2, 0, 1], [2, 1, 0],
                    ] {
                        let shuffled: Vec<_> =
                            order.iter()
                                .map(|&i| {
                                    trio[i].clone()
                                })
                                .collect();
                        assert_eq!(
                            BambooStalkSegment::
                                from_bedrock_states(
                                    &shuffled),
                            Some(seg(
                                leaf, thick, stage)),
                            "{leaf_str} {thick_str} \
                             {stage} order {order:?}");
                        // Duplicate and unknown keys
                        // fail closed for every one of
                        // the twelve combinations in
                        // every key order, not only
                        // for the large/thick/stage-1
                        // trio pinned above: an
                        // identical repeat of any of
                        // the three keys, inserted at
                        // any position, rejects.
                        for dup_of in 0..shuffled.len() {
                            for at in
                                0..=shuffled.len()
                            {
                                let mut dup =
                                    shuffled.clone();
                                dup.insert(
                                    at,
                                    shuffled[dup_of]
                                        .clone());
                                assert_eq!(
                                    BambooStalkSegment::
                                        from_bedrock_states(
                                            &dup),
                                    None,
                                    "duplicate {} \
                                     {leaf_str} \
                                     {thick_str} \
                                     {stage} order \
                                     {order:?} at {at}",
                                    shuffled[dup_of].0);
                            }
                        }
                        // Likewise a single unknown
                        // extra (either value type, a
                        // near-miss spelling, or the
                        // empty key) at any position,
                        // and a duplicated unknown,
                        // reject for every
                        // combination and order.
                        for (key, value) in [
                            ("extra",
                             StateValue::Int(0)),
                            ("extra",
                             StateValue::Str(
                                 "x".into())),
                            ("age_bits",
                             StateValue::Int(stage)),
                            ("", StateValue::Int(0)),
                        ] {
                            for at in
                                0..=shuffled.len()
                            {
                                let mut extra =
                                    shuffled.clone();
                                extra.insert(
                                    at,
                                    (key.to_string(),
                                     value.clone()));
                                assert_eq!(
                                    BambooStalkSegment::
                                        from_bedrock_states(
                                            &extra),
                                    None,
                                    "extra {key:?} \
                                     {leaf_str} \
                                     {thick_str} \
                                     {stage} order \
                                     {order:?} at {at}");
                            }
                            let mut dup_unknown =
                                shuffled.clone();
                            dup_unknown.push(
                                (key.to_string(),
                                 value.clone()));
                            dup_unknown.push(
                                (key.to_string(),
                                 value));
                            assert_eq!(
                                BambooStalkSegment::
                                    from_bedrock_states(
                                        &dup_unknown),
                                None,
                                "duplicate extra \
                                 {key:?} {leaf_str} \
                                 {thick_str} {stage} \
                                 order {order:?}");
                        }
                    }
                }
            }
        }
        // An identical duplicate of any known key
        // fails closed wherever it is inserted, not
        // only appended (the conflicting appended
        // repeats are pinned above).
        for dup_of in 0..states.len() {
            for at in 0..=states.len() {
                let mut dup = states.clone();
                dup.insert(at, states[dup_of].clone());
                assert_eq!(
                    BambooStalkSegment::
                        from_bedrock_states(&dup),
                    None, "duplicate {} at {at}",
                    states[dup_of].0);
            }
        }
        // A duplicated unknown key, and an unknown
        // key alongside a duplicated known key,
        // likewise fail closed: neither defect
        // masks the other into a partial parse.
        let mut dup_unknown = states.clone();
        dup_unknown.push(
            ("extra".to_string(), StateValue::Int(0)));
        dup_unknown.push(
            ("extra".to_string(), StateValue::Int(0)));
        assert_eq!(
            BambooStalkSegment::from_bedrock_states(
                &dup_unknown),
            None);
        let mut unknown_and_dup = states.clone();
        unknown_and_dup.push(states[0].clone());
        unknown_and_dup.push(
            ("extra".to_string(), StateValue::Int(0)));
        assert_eq!(
            BambooStalkSegment::from_bedrock_states(
                &unknown_and_dup),
            None);
        // A repeat whose second value is bogus or
        // mistyped is still a duplicate, never a
        // last-wins overwrite of the valid first.
        for (key, value) in [
            ("age_bit", StateValue::Str("1".into())),
            ("bamboo_leaf_size", StateValue::Int(2)),
            ("bamboo_stalk_thickness",
             StateValue::Str("wide".into())),
        ] {
            let mut dup = states.clone();
            dup.push((key.to_string(), value));
            assert_eq!(
                BambooStalkSegment::
                    from_bedrock_states(&dup),
                None, "bogus duplicate {key}");
        }
        // Exhaustive duplicate-unknown and combined-defect
        // rejection (the pins above append a duplicated
        // unknown as an adjacent pair at the end, and pin
        // conflicting/bogus known duplicates appended for
        // one trio): for every leaf x thickness x stage
        // combination in every key order, neither defect
        // may be rescued by position or by the other
        // defect -- the parser's seen-set rejects a repeat
        // before its value is read and the unknown arm
        // rejects on first sight, so no ordering is a
        // last-wins overwrite. Sweeping both insertion
        // positions independently covers every final
        // arrangement of the two defect entries relative
        // to the trio and to each other.
        let rejects = |case: &[(String, StateValue)],
                       what: String| {
            assert_eq!(
                BambooStalkSegment::from_bedrock_states(
                    case),
                None, "{what}");
        };
        // Defects with no valid trio around them reject
        // too: a lone duplicated unknown (either value
        // order) and a lone conflicting known pair.
        for (first, second) in [
            (StateValue::Int(0), StateValue::Int(0)),
            (StateValue::Int(0),
             StateValue::Str("x".into())),
            (StateValue::Str("x".into()),
             StateValue::Int(0)),
        ] {
            rejects(
                &[("extra".to_string(), first),
                  ("extra".to_string(), second)],
                "lone duplicate unknown".into());
        }
        for pair in [
            vec![("age_bit".to_string(),
                  StateValue::Int(0)),
                 ("age_bit".to_string(),
                  StateValue::Int(1))],
            vec![("age_bit".to_string(),
                  StateValue::Int(1)),
                 ("age_bit".to_string(),
                  StateValue::Int(0))],
        ] {
            rejects(&pair,
                    "lone conflicting duplicate".into());
        }
        for leaf_str in
            ["no_leaves", "small_leaves", "large_leaves"]
        {
            for (thick, thick_str) in
                [(false, "thin"), (true, "thick")]
            {
                for stage in [0, 1] {
                    let trio = vec![
                        ("age_bit".to_string(),
                         StateValue::Int(stage)),
                        ("bamboo_leaf_size".to_string(),
                         StateValue::Str(
                             leaf_str.into())),
                        ("bamboo_stalk_thickness"
                            .to_string(),
                         StateValue::Str(
                             thick_str.into())),
                    ];
                    for order in [
                        [0, 1, 2], [0, 2, 1],
                        [1, 0, 2], [1, 2, 0],
                        [2, 0, 1], [2, 1, 0],
                    ] {
                        let base: Vec<_> = order
                            .iter()
                            .map(|&i| trio[i].clone())
                            .collect();
                        let ctx = format!(
                            "{leaf_str} {thick_str} \
                             {stage} order {order:?}");
                        // Conflicting-valid and
                        // bogus/mistyped repeat of each
                        // known key at any position:
                        // bogus-first is not rescued by
                        // the valid entry after it, and
                        // bogus-last does not overwrite.
                        let alt_leaf =
                            if leaf_str == "no_leaves" {
                                "small_leaves"
                            } else {
                                "no_leaves"
                            };
                        let alt_thick = if thick {
                            "thin"
                        } else {
                            "thick"
                        };
                        for (key, value) in [
                            ("age_bit",
                             StateValue::Int(1 - stage)),
                            ("bamboo_leaf_size",
                             StateValue::Str(
                                 alt_leaf.into())),
                            ("bamboo_stalk_thickness",
                             StateValue::Str(
                                 alt_thick.into())),
                            ("age_bit",
                             StateValue::Str("1".into())),
                            ("bamboo_leaf_size",
                             StateValue::Int(2)),
                            ("bamboo_stalk_thickness",
                             StateValue::Str(
                                 "wide".into())),
                        ] {
                            for at in 0..=base.len() {
                                let mut case =
                                    base.clone();
                                case.insert(
                                    at,
                                    (key.to_string(),
                                     value.clone()));
                                rejects(
                                    &case,
                                    format!(
                                        "repeat {key} \
                                         at {at} {ctx}"));
                            }
                        }
                        // Duplicated unknown: both
                        // copies independently
                        // positioned, agreeing,
                        // conflicting and type-swapped,
                        // near-miss and empty keys too.
                        for (key, first, second) in [
                            ("extra",
                             StateValue::Int(0),
                             StateValue::Int(0)),
                            ("extra",
                             StateValue::Int(0),
                             StateValue::Str(
                                 "x".into())),
                            ("extra",
                             StateValue::Str(
                                 "x".into()),
                             StateValue::Int(0)),
                            ("age_bits",
                             StateValue::Int(stage),
                             StateValue::Int(stage)),
                            ("", StateValue::Int(0),
                             StateValue::Int(0)),
                        ] {
                            for i in 0..=base.len() {
                                for j in
                                    0..=base.len() + 1
                                {
                                    let mut case =
                                        base.clone();
                                    case.insert(
                                        i,
                                        (key.to_string(),
                                         first.clone()));
                                    case.insert(
                                        j,
                                        (key.to_string(),
                                         second
                                             .clone()));
                                    rejects(
                                        &case,
                                        format!(
                                            "duplicate \
                                             unknown \
                                             {key:?} at \
                                             {i},{j} \
                                             {ctx}"));
                                }
                            }
                        }
                        // Unknown alongside a duplicated
                        // known key, and two distinct
                        // unknowns: both defect entries
                        // independently positioned, so
                        // neither order masks the other.
                        for dup_of in 0..base.len() {
                            for i in 0..=base.len() {
                                for j in
                                    0..=base.len() + 1
                                {
                                    let mut case =
                                        base.clone();
                                    case.insert(
                                        i,
                                        base[dup_of]
                                            .clone());
                                    case.insert(
                                        j,
                                        ("extra"
                                            .to_string(),
                                         StateValue::Int(
                                             0)));
                                    rejects(
                                        &case,
                                        format!(
                                            "unknown + \
                                             duplicate {} \
                                             at {i},{j} \
                                             {ctx}",
                                            base[dup_of]
                                                .0));
                                }
                            }
                        }
                        for i in 0..=base.len() {
                            for j in 0..=base.len() + 1
                            {
                                let mut case =
                                    base.clone();
                                case.insert(
                                    i,
                                    ("extra".to_string(),
                                     StateValue::Int(0)));
                                case.insert(
                                    j,
                                    ("age_bits"
                                        .to_string(),
                                     StateValue::Int(
                                         stage)));
                                rejects(
                                    &case,
                                    format!(
                                        "two unknowns \
                                         at {i},{j} \
                                         {ctx}"));
                            }
                        }
                        // Triple duplicates (two extra
                        // copies, independently
                        // positioned) of each known key
                        // and of an unknown key.
                        for dup_of in 0..base.len() {
                            for i in 0..=base.len() {
                                for j in
                                    0..=base.len() + 1
                                {
                                    let mut case =
                                        base.clone();
                                    case.insert(
                                        i,
                                        base[dup_of]
                                            .clone());
                                    case.insert(
                                        j,
                                        base[dup_of]
                                            .clone());
                                    rejects(
                                        &case,
                                        format!(
                                            "triple {} \
                                             at {i},{j} \
                                             {ctx}",
                                            base[dup_of]
                                                .0));
                                }
                            }
                        }
                        for i in 0..=base.len() {
                            for j in 0..=base.len() + 1
                            {
                                let mut case =
                                    base.clone();
                                case.insert(
                                    i,
                                    ("extra".to_string(),
                                     StateValue::Int(0)));
                                case.insert(
                                    j,
                                    ("extra".to_string(),
                                     StateValue::Str(
                                         "x".into())));
                                rejects(
                                    &case,
                                    format!(
                                        "triple unknown \
                                         at {i},{j} \
                                         {ctx}"));
                            }
                        }
                    }
                }
            }
        }
        let mut stage2 = states;
        stage2[0].1 = StateValue::Int(2);
        assert_eq!(
            BambooStalkSegment::from_bedrock_states(
                &stage2),
            None);
    }

    #[test]
    fn segment_state_parser_roundtrip_and_near_miss() {
        use BambooLeafSize::*;
        // Companion to the exact-parse pin above,
        // which feeds hand-written state lists: here
        // the twelve leaf x thickness x stage
        // combinations start from the segment's own
        // emitted cell, so emitter spelling/order and
        // parser acceptance cannot drift apart (a
        // cell emitting Java `large`/`none`, or
        // thickness under another key, would parse
        // to nothing on the next tick). Every key
        // order of the emitted trio parses back to
        // the same segment; every proper subset
        // (empty, singleton, pair) rejects instead
        // of defaulting the missing axes; near-miss
        // key spellings reject both as extras and
        // as renames of a known key; bogus values
        // (Java leaf spellings, padded/cased
        // strings, mistyped, age_bit outside 0..=1
        // up to the i64 ends) reject in place; and
        // a whole duplicated trio rejects, not only
        // a single repeated key. A proper subset
        // padded back to three entries (by repeating
        // a present entry or by an unknown filler)
        // still rejects in any filler mix at any
        // positions, a pair subset completed with an
        // alternate valid missing-axis value parses
        // to exactly that altered segment, valid
        // values swapped
        // between keys or filed under the wrong
        // axis reject, and re-emitting the parsed
        // segment reproduces the emitted cell
        // exactly (canonical order, name, pos).
        let mut combos = 0;
        let mut parsed = Vec::new();
        for (leaf, leaf_str) in [
            (NoLeaves, "no_leaves"),
            (SmallLeaves, "small_leaves"),
            (LargeLeaves, "large_leaves"),
        ] {
            for (thick, thick_str) in
                [(false, "thin"), (true, "thick")]
            {
                for stage in [0, 1] {
                    combos += 1;
                    let want = seg(leaf, thick, stage);
                    let ctx = format!(
                        "{leaf_str} {thick_str} {stage}");
                    let cell = want.cell((8, 64, 8));
                    assert_eq!(cell.pos, (8, 64, 8));
                    assert_eq!(cell.name,
                               "minecraft:bamboo");
                    assert_eq!(
                        cell.bedrock_states,
                        vec![
                            ("age_bit".to_string(),
                             StateValue::Int(stage)),
                            ("bamboo_leaf_size"
                                 .to_string(),
                             StateValue::Str(
                                 leaf_str.into())),
                            ("bamboo_stalk_thickness"
                                 .to_string(),
                             StateValue::Str(
                                 thick_str.into())),
                        ], "emitted states {ctx}");
                    let trio = cell.bedrock_states;
                    let mut orders = 0;
                    for order in [
                        [0, 1, 2], [0, 2, 1],
                        [1, 0, 2], [1, 2, 0],
                        [2, 0, 1], [2, 1, 0],
                    ] {
                        orders += 1;
                        let shuffled: Vec<_> =
                            order.iter()
                                .map(|&i| {
                                    trio[i].clone()
                                })
                                .collect();
                        assert_eq!(
                            BambooStalkSegment::
                                from_bedrock_states(
                                    &shuffled),
                            Some(want),
                            "roundtrip {ctx} \
                             order {order:?}");
                        // Proper subsets, in this
                        // order, never default.
                        for mask in 0..7usize {
                            let subset: Vec<_> =
                                shuffled.iter()
                                    .enumerate()
                                    .filter(|(i, _)| {
                                        mask & (1 << i)
                                            != 0
                                    })
                                    .map(|(_, e)| {
                                        e.clone()
                                    })
                                    .collect();
                            assert_eq!(
                                BambooStalkSegment::
                                    from_bedrock_states(
                                        &subset),
                                None,
                                "subset {mask:03b} \
                                 {ctx} order \
                                 {order:?}");
                        }
                        // Whole-trio duplication,
                        // either trio first and the
                        // second copy reversed.
                        let mut reversed =
                            trio.clone();
                        reversed.reverse();
                        for case in [
                            [shuffled.clone(),
                             trio.clone()].concat(),
                            [trio.clone(),
                             shuffled.clone()]
                                .concat(),
                            [shuffled.clone(),
                             reversed].concat(),
                        ] {
                            assert_eq!(
                                BambooStalkSegment::
                                    from_bedrock_states(
                                        &case),
                                None,
                                "duplicated trio \
                                 {ctx} order \
                                 {order:?}");
                        }
                        // Near-miss spellings are
                        // unknown keys: as an extra
                        // at any position, and as a
                        // rename of any known key
                        // (unknown plus missing).
                        for key in [
                            " age_bit", "age_bit ",
                            "AGE_BIT", "age-bit",
                            "minecraft:age_bit",
                            "bamboo_leaf_sizes",
                            "bamboo_leaf_size ",
                            "Bamboo_stalk_thickness",
                            "bamboo-stalk-thickness",
                            "", "age", "leaves",
                            "thickness", "bamboo_leaf",
                            " bamboo_leaf_size",
                            "bamboo_stalk_thickness ",
                            "\tage_bit", "age_bit\n",
                        ] {
                            for at in
                                0..=shuffled.len()
                            {
                                let mut extra =
                                    shuffled.clone();
                                extra.insert(
                                    at,
                                    (key.to_string(),
                                     StateValue::Int(
                                         stage)));
                                assert_eq!(
                                    BambooStalkSegment::
                                        from_bedrock_states(
                                            &extra),
                                    None,
                                    "near-miss \
                                     {key:?} extra \
                                     at {at} {ctx} \
                                     order {order:?}");
                            }
                            for at in
                                0..shuffled.len()
                            {
                                let mut renamed =
                                    shuffled.clone();
                                renamed[at].0 =
                                    key.to_string();
                                assert_eq!(
                                    BambooStalkSegment::
                                        from_bedrock_states(
                                            &renamed),
                                    None,
                                    "near-miss \
                                     {key:?} rename \
                                     at {at} {ctx} \
                                     order {order:?}");
                            }
                        }
                        // Bogus values reject in
                        // place, at whichever
                        // position the key sits in
                        // this order.
                        for (key, value) in [
                            ("age_bit",
                             StateValue::Int(-1)),
                            ("age_bit",
                             StateValue::Int(2)),
                            ("age_bit", StateValue::Int(
                                i64::MIN)),
                            ("age_bit", StateValue::Int(
                                i64::MAX)),
                            ("age_bit",
                             StateValue::Str(
                                 "0".into())),
                            ("age_bit",
                             StateValue::Str(
                                 "1".into())),
                            ("bamboo_leaf_size",
                             StateValue::Int(0)),
                            ("bamboo_leaf_size",
                             StateValue::Int(2)),
                            ("bamboo_leaf_size",
                             StateValue::Str(
                                 "none".into())),
                            ("bamboo_leaf_size",
                             StateValue::Str(
                                 "small".into())),
                            ("bamboo_leaf_size",
                             StateValue::Str(
                                 "large".into())),
                            ("bamboo_leaf_size",
                             StateValue::Str(
                                 "No_leaves".into())),
                            ("bamboo_leaf_size",
                             StateValue::Str(
                                 "no_leaves ".into())),
                            ("bamboo_stalk_thickness",
                             StateValue::Int(0)),
                            ("bamboo_stalk_thickness",
                             StateValue::Int(1)),
                            ("bamboo_stalk_thickness",
                             StateValue::Str(
                                 "Thin".into())),
                            ("bamboo_stalk_thickness",
                             StateValue::Str(
                                 "thick ".into())),
                            ("bamboo_stalk_thickness",
                             StateValue::Str(
                                 "age".into())),
                            ("age_bit",
                             StateValue::Str(
                                 "".into())),
                            ("age_bit",
                             StateValue::Str(
                                 "true".into())),
                            ("age_bit",
                             StateValue::Str(
                                 "00".into())),
                            ("age_bit",
                             StateValue::Str(
                                 "+1".into())),
                            ("age_bit",
                             StateValue::Str(
                                 " 1".into())),
                            ("age_bit",
                             StateValue::Str(
                                 "thin".into())),
                            ("age_bit",
                             StateValue::Str(
                                 "no_leaves".into())),
                            ("bamboo_leaf_size",
                             StateValue::Int(-1)),
                            ("bamboo_leaf_size",
                             StateValue::Int(
                                 i64::MAX)),
                            ("bamboo_leaf_size",
                             StateValue::Str(
                                 "".into())),
                            ("bamboo_leaf_size",
                             StateValue::Str(
                                 "no_leaf".into())),
                            ("bamboo_leaf_size",
                             StateValue::Str(
                                 "small_leaf".into())),
                            ("bamboo_leaf_size",
                             StateValue::Str(
                                 "large_leaf".into())),
                            ("bamboo_leaf_size",
                             StateValue::Str(
                                 " small_leaves"
                                     .into())),
                            ("bamboo_leaf_size",
                             StateValue::Str(
                                 "SMALL_LEAVES"
                                     .into())),
                            ("bamboo_leaf_size",
                             StateValue::Str(
                                 "no-leaves".into())),
                            ("bamboo_leaf_size",
                             StateValue::Str(
                                 "thin".into())),
                            ("bamboo_leaf_size",
                             StateValue::Str(
                                 "thick".into())),
                            ("bamboo_stalk_thickness",
                             StateValue::Int(-1)),
                            ("bamboo_stalk_thickness",
                             StateValue::Int(2)),
                            ("bamboo_stalk_thickness",
                             StateValue::Int(
                                 i64::MIN)),
                            ("bamboo_stalk_thickness",
                             StateValue::Str(
                                 "".into())),
                            ("bamboo_stalk_thickness",
                             StateValue::Str(
                                 " thick".into())),
                            ("bamboo_stalk_thickness",
                             StateValue::Str(
                                 "THICK".into())),
                            ("bamboo_stalk_thickness",
                             StateValue::Str(
                                 "thinn".into())),
                            ("bamboo_stalk_thickness",
                             StateValue::Str(
                                 "no_leaves".into())),
                            ("bamboo_stalk_thickness",
                             StateValue::Str(
                                 "large_leaves"
                                     .into())),
                        ] {
                            let at = shuffled.iter()
                                .position(|(k, _)| {
                                    k.as_str() == key
                                })
                                .expect("trio key");
                            let mut bogus =
                                shuffled.clone();
                            bogus[at].1 = value;
                            assert_eq!(
                                BambooStalkSegment::
                                    from_bedrock_states(
                                        &bogus),
                                None,
                                "bogus {key} {ctx} \
                                 order {order:?}");
                        }
                        // Re-emit: parsing any order
                        // and emitting again gives
                        // back the canonical cell.
                        let reparsed =
                            BambooStalkSegment::
                                from_bedrock_states(
                                    &shuffled)
                                .expect("roundtrip");
                        let recell =
                            reparsed.cell((8, 64, 8));
                        assert_eq!(recell.pos,
                                   (8, 64, 8));
                        assert_eq!(recell.name,
                                   "minecraft:bamboo");
                        assert_eq!(
                            recell.bedrock_states,
                            trio.clone(),
                            "re-emit {ctx} \
                             order {order:?}");
                        // A proper subset padded
                        // back to three entries is
                        // still no segment: neither
                        // repeating a present entry
                        // (or an unknown, for the
                        // empty subset) nor filling
                        // with unknown keys rescues
                        // the missing axes.
                        for mask in 0..7usize {
                            let subset: Vec<_> =
                                shuffled.iter()
                                    .enumerate()
                                    .filter(|(i, _)| {
                                        mask & (1 << i)
                                            != 0
                                    })
                                    .map(|(_, e)| {
                                        e.clone()
                                    })
                                    .collect();
                            let filler =
                                subset.first().cloned()
                                    .unwrap_or((
                                        "extra"
                                            .to_string(),
                                        StateValue::Int(
                                            stage)));
                            let mut padded =
                                subset.clone();
                            while padded.len() < 3 {
                                padded.push(
                                    filler.clone());
                            }
                            assert_eq!(
                                BambooStalkSegment::
                                    from_bedrock_states(
                                        &padded),
                                None,
                                "padded subset \
                                 {mask:03b} {ctx} \
                                 order {order:?}");
                            let mut filled =
                                subset;
                            while filled.len() < 3 {
                                filled.push((
                                    "extra"
                                        .to_string(),
                                    StateValue::Int(
                                        stage)));
                            }
                            assert_eq!(
                                BambooStalkSegment::
                                    from_bedrock_states(
                                        &filled),
                                None,
                                "filled subset \
                                 {mask:03b} {ctx} \
                                 order {order:?}");
                        }
                        // Subset padding, exhaustively:
                        // the append-only pins above use
                        // the subset's first entry (or
                        // one unknown) as filler, so a
                        // parser that rejected only a
                        // trailing repeat, or only a
                        // repeat of the first key, would
                        // pass. Here every proper subset
                        // is padded back to three entries
                        // by inserting, at any positions,
                        // any mix of repeats of any
                        // present entry and unknown
                        // fillers (either unknown key,
                        // either value type); every such
                        // case still rejects, so no
                        // filler choice or position
                        // rescues a missing axis.
                        for mask in 0..7usize {
                            let subset: Vec<_> =
                                shuffled.iter()
                                    .enumerate()
                                    .filter(|(i, _)| {
                                        mask & (1 << i)
                                            != 0
                                    })
                                    .map(|(_, e)| {
                                        e.clone()
                                    })
                                    .collect();
                            let mut pool =
                                subset.clone();
                            pool.push((
                                "extra".to_string(),
                                StateValue::Int(stage)));
                            pool.push((
                                "age_bits".to_string(),
                                StateValue::Str(
                                    "x".into())));
                            let mut cases =
                                vec![subset.clone()];
                            for _ in subset.len()..3 {
                                let mut next =
                                    Vec::new();
                                for case in &cases {
                                    for filler in &pool {
                                        for at in
                                            0..=case.len()
                                        {
                                            let mut padded =
                                                case.clone();
                                            padded.insert(
                                                at,
                                                filler
                                                    .clone());
                                            next.push(
                                                padded);
                                        }
                                    }
                                }
                                cases = next;
                            }
                            for case in cases {
                                assert_eq!(
                                    case.len(), 3);
                                assert_eq!(
                                    BambooStalkSegment::
                                        from_bedrock_states(
                                            &case),
                                    None,
                                    "exhaustive padded \
                                     subset {mask:03b} \
                                     {case:?} {ctx} \
                                     order {order:?}");
                            }
                            // A pair subset completed
                            // with the missing axis --
                            // but an alternate valid
                            // value for it -- parses
                            // to exactly the segment
                            // that axis describes,
                            // inserted at any
                            // position: the subset
                            // carries no memory of
                            // the emitting segment,
                            // so the completed parse
                            // is neither the original
                            // nor a default.
                            if subset.len() == 2 {
                                let missing = trio
                                    .iter()
                                    .find(|(key, _)| {
                                        !subset.iter()
                                            .any(|(k, _)| {
                                                k == key
                                            })
                                    })
                                    .expect(
                                        "missing axis");
                                let (alt, want_alt) =
                                    match missing
                                        .0.as_str()
                                    {
                                    "age_bit" => (
                                        StateValue::Int(
                                            1 - stage),
                                        seg(leaf, thick,
                                            1 - stage)),
                                    "bamboo_leaf_size" => {
                                        let alt_leaf =
                                            if leaf
                                                == NoLeaves
                                            {
                                                SmallLeaves
                                            } else {
                                                NoLeaves
                                            };
                                        (StateValue::Str(
                                             alt_leaf
                                                 .bedrock_str()
                                                 .into()),
                                         seg(alt_leaf,
                                             thick,
                                             stage))
                                    }
                                    _ => (
                                        StateValue::Str(
                                            if thick {
                                                "thin"
                                            } else {
                                                "thick"
                                            }
                                            .into()),
                                        seg(leaf, !thick,
                                            stage)),
                                };
                                assert_ne!(
                                    want_alt, want);
                                for at in
                                    0..=subset.len()
                                {
                                    let mut completed =
                                        subset.clone();
                                    completed.insert(
                                        at,
                                        (missing
                                             .0
                                             .clone(),
                                         alt.clone()));
                                    assert_eq!(
                                        BambooStalkSegment::
                                            from_bedrock_states(
                                                &completed),
                                        Some(want_alt),
                                        "subset \
                                         completed {} \
                                         at {at} {ctx} \
                                         order \
                                         {order:?}",
                                        missing.0);
                                }
                            }
                        }
                        // Valid values swapped
                        // between two keys reject:
                        // no axis accepts another
                        // axis's value, mistyped
                        // or not.
                        for (i, j) in
                            [(0, 1), (0, 2), (1, 2)]
                        {
                            let mut swapped =
                                shuffled.clone();
                            let v = swapped[i]
                                .1.clone();
                            swapped[i].1 =
                                swapped[j].1.clone();
                            swapped[j].1 = v;
                            assert_eq!(
                                BambooStalkSegment::
                                    from_bedrock_states(
                                        &swapped),
                                None,
                                "value swap {i},{j} \
                                 {ctx} order \
                                 {order:?}");
                        }
                    }
                    assert_eq!(orders, 6, "{ctx}");
                    // Donor swap, subset impostors and
                    // re-emit, tied together: the pins
                    // above re-emit only the intact
                    // trio at its own position, complete
                    // a pair subset only with an
                    // alternate value (never checking
                    // what the completed segment then
                    // emits), pad subsets only with
                    // plain unknowns/repeats, and swap
                    // only values pairwise. Here a
                    // donor segment differing on every
                    // axis supplies the missing entry
                    // of each pair subset at any
                    // position: the parse is exactly
                    // the one-axis hybrid (neither
                    // parent), re-emitting it at a new
                    // position reproduces the hybrid
                    // states canonically (only pos
                    // moves), and a second
                    // parse/re-emit cycle is a fixed
                    // point. The same pair completed
                    // instead by an impostor -- a
                    // namespaced/cased/padded/Java
                    // spelling of the missing key
                    // carrying its correct value, or
                    // the correct key carrying a
                    // Java/mistyped/out-of-range
                    // value -- rejects at every
                    // position, so no normalising
                    // parser rescues a subset. Key
                    // swaps (values left in place) and
                    // both 3-rotations of keys and of
                    // values reject too: no axis is
                    // read by position or by type.
                    let donor_leaf = if leaf == NoLeaves {
                        SmallLeaves
                    } else {
                        NoLeaves
                    };
                    let donor =
                        seg(donor_leaf, !thick, 1 - stage);
                    let donor_trio =
                        donor.cell((8, 64, 8))
                            .bedrock_states;
                    for axis in 0..3 {
                        let hybrid = match axis {
                            0 => seg(leaf, thick,
                                     1 - stage),
                            1 => seg(donor_leaf, thick,
                                     stage),
                            _ => seg(leaf, !thick, stage),
                        };
                        assert_ne!(hybrid, want,
                                   "hybrid {axis} {ctx}");
                        assert_ne!(hybrid, donor,
                                   "hybrid donor \
                                    {axis} {ctx}");
                        let pair: Vec<_> = trio.iter()
                            .enumerate()
                            .filter(|(i, _)| *i != axis)
                            .map(|(_, e)| e.clone())
                            .collect();
                        assert_eq!(pair.len(), 2);
                        let mut hybrid_states =
                            trio.clone();
                        hybrid_states[axis] =
                            donor_trio[axis].clone();
                        for at in 0..=pair.len() {
                            let mut completed =
                                pair.clone();
                            completed.insert(
                                at,
                                donor_trio[axis]
                                    .clone());
                            let got =
                                BambooStalkSegment::
                                    from_bedrock_states(
                                        &completed)
                                    .expect(
                                        "donor-completed \
                                         subset");
                            assert_eq!(
                                got, hybrid,
                                "donor swap axis \
                                 {axis} at {at} \
                                 {ctx}");
                            let recell =
                                got.cell((-3, 70, 11));
                            assert_eq!(recell.pos,
                                       (-3, 70, 11));
                            assert_eq!(
                                recell.name,
                                "minecraft:bamboo");
                            assert_eq!(
                                recell.bedrock_states,
                                hybrid_states,
                                "hybrid re-emit \
                                 axis {axis} at \
                                 {at} {ctx}");
                            let again =
                                BambooStalkSegment::
                                    from_bedrock_states(
                                        &recell
                                            .bedrock_states)
                                    .expect(
                                        "re-emit \
                                         reparse");
                            assert_eq!(
                                again, hybrid,
                                "re-emit reparse \
                                 axis {axis} {ctx}");
                            assert_eq!(
                                again.cell((8, 64, 8))
                                    .bedrock_states,
                                hybrid_states,
                                "second re-emit \
                                 axis {axis} {ctx}");
                        }
                        let impostors:
                            Vec<(String, StateValue)> =
                            match axis {
                            0 => vec![
                                ("minecraft:age_bit"
                                     .into(),
                                 trio[0].1.clone()),
                                ("AGE_BIT".into(),
                                 trio[0].1.clone()),
                                (" age_bit".into(),
                                 trio[0].1.clone()),
                                ("age".into(),
                                 trio[0].1.clone()),
                                ("age_bit".into(),
                                 StateValue::Str(
                                     stage.to_string())),
                                ("age_bit".into(),
                                 StateValue::Int(2)),
                            ],
                            1 => vec![
                                ("minecraft:\
                                  bamboo_leaf_size"
                                     .into(),
                                 trio[1].1.clone()),
                                ("BAMBOO_LEAF_SIZE"
                                     .into(),
                                 trio[1].1.clone()),
                                ("leaves".into(),
                                 trio[1].1.clone()),
                                ("bamboo_leaf_size "
                                     .into(),
                                 trio[1].1.clone()),
                                ("bamboo_leaf_size"
                                     .into(),
                                 StateValue::Str(
                                     "large".into())),
                                ("bamboo_leaf_size"
                                     .into(),
                                 StateValue::Int(2)),
                            ],
                            _ => vec![
                                ("minecraft:\
                                  bamboo_stalk_\
                                  thickness".into(),
                                 trio[2].1.clone()),
                                ("Bamboo_Stalk_\
                                  Thickness".into(),
                                 trio[2].1.clone()),
                                ("thickness".into(),
                                 trio[2].1.clone()),
                                (" bamboo_stalk_\
                                  thickness".into(),
                                 trio[2].1.clone()),
                                ("bamboo_stalk_\
                                  thickness".into(),
                                 StateValue::Str(
                                     "Thick".into())),
                                ("bamboo_stalk_\
                                  thickness".into(),
                                 StateValue::Int(1)),
                            ],
                        };
                        for impostor in impostors {
                            for at in 0..=pair.len() {
                                let mut completed =
                                    pair.clone();
                                completed.insert(
                                    at,
                                    impostor.clone());
                                assert_eq!(
                                    BambooStalkSegment::
                                        from_bedrock_states(
                                            &completed),
                                    None,
                                    "subset impostor \
                                     {impostor:?} \
                                     axis {axis} at \
                                     {at} {ctx}");
                            }
                        }
                    }
                    for (i, j) in
                        [(0, 1), (0, 2), (1, 2)]
                    {
                        let mut key_swapped =
                            trio.clone();
                        let key =
                            key_swapped[i].0.clone();
                        key_swapped[i].0 =
                            key_swapped[j].0.clone();
                        key_swapped[j].0 = key;
                        assert_eq!(
                            BambooStalkSegment::
                                from_bedrock_states(
                                    &key_swapped),
                            None,
                            "key swap {i},{j} {ctx}");
                    }
                    for shift in [1, 2] {
                        let mut value_rotated =
                            trio.clone();
                        let mut key_rotated =
                            trio.clone();
                        for i in 0..3 {
                            value_rotated[i].1 =
                                trio[(i + shift) % 3]
                                    .1.clone();
                            key_rotated[i].0 =
                                trio[(i + shift) % 3]
                                    .0.clone();
                        }
                        assert_eq!(
                            BambooStalkSegment::
                                from_bedrock_states(
                                    &value_rotated),
                            None,
                            "value rotation \
                             {shift} {ctx}");
                        assert_eq!(
                            BambooStalkSegment::
                                from_bedrock_states(
                                    &key_rotated),
                            None,
                            "key rotation \
                             {shift} {ctx}");
                    }
                    parsed.push(want);
                }
            }
        }
        assert_eq!(combos, 12);
        // No axis collapses: the twelve parsed
        // segments are pairwise distinct.
        parsed.sort_by_key(|s| {
            (s.thick, s.stage,
             s.leaf_size.bedrock_str())
        });
        parsed.dedup();
        assert_eq!(parsed.len(), 12);
    }
    #[test]
    fn segment_state_parser_unicode_exactness() {
        use BambooLeafSize::*;
        // The pins above cover ASCII padding/casing
        // and Java spellings; exactness is bytewise,
        // so no Unicode whitespace is trimmed, no
        // invisible/format character is stripped,
        // and no confusable is normalised either.
        // For every leaf x thickness x stage trio,
        // each decoration (NBSP, thin/ideographic
        // space, zero-width space, BOM, soft hyphen,
        // NUL) prefixed, suffixed or embedded in
        // any key rejects both as a rename of that
        // key and as an extra beside the intact
        // trio, and in either string value rejects
        // in place. Cyrillic/fullwidth confusables
        // in keys and values reject the same way.
        // A normalising/trimming parser that
        // rescued any of these would invent a
        // segment the Bedrock states never spelled.
        let decorations = [
            "\u{a0}", "\u{2009}", "\u{3000}",
            "\u{200b}", "\u{feff}", "\u{ad}", "\0",
        ];
        let mut cases = 0usize;
        for (leaf, leaf_str) in [
            (NoLeaves, "no_leaves"),
            (SmallLeaves, "small_leaves"),
            (LargeLeaves, "large_leaves"),
        ] {
            for (thick, thick_str) in
                [(false, "thin"), (true, "thick")]
            {
                for stage in [0, 1] {
                    let want = seg(leaf, thick, stage);
                    let trio = vec![
                        ("age_bit".to_string(),
                         StateValue::Int(stage)),
                        ("bamboo_leaf_size".to_string(),
                         StateValue::Str(
                             leaf_str.into())),
                        ("bamboo_stalk_thickness"
                             .to_string(),
                         StateValue::Str(
                             thick_str.into())),
                    ];
                    assert_eq!(
                        BambooStalkSegment::
                            from_bedrock_states(&trio),
                        Some(want),
                        "control {leaf_str} \
                         {thick_str} {stage}");
                    for deco in decorations {
                        for at in 0..trio.len() {
                            let key = &trio[at].0;
                            for mutated in [
                                format!("{deco}{key}"),
                                format!("{key}{deco}"),
                                format!(
                                    "{}{deco}{}",
                                    &key[..1],
                                    &key[1..]),
                            ] {
                                let mut case =
                                    trio.clone();
                                case[at].0 =
                                    mutated.clone();
                                assert_eq!(
                                    BambooStalkSegment::
                                        from_bedrock_states(
                                            &case),
                                    None,
                                    "decorated key \
                                     {mutated:?} at \
                                     {at}");
                                let mut extra =
                                    trio.clone();
                                extra.insert(at, (
                                    mutated,
                                    trio[at].1.clone()));
                                assert_eq!(
                                    BambooStalkSegment::
                                        from_bedrock_states(
                                            &extra),
                                    None,
                                    "decorated extra \
                                     at {at}");
                                cases += 2;
                            }
                            if let StateValue::Str(v) =
                                &trio[at].1
                            {
                                for mutated in [
                                    format!("{deco}{v}"),
                                    format!("{v}{deco}"),
                                    format!(
                                        "{}{deco}{}",
                                        &v[..1],
                                        &v[1..]),
                                ] {
                                    let mut case =
                                        trio.clone();
                                    case[at].1 =
                                        StateValue::Str(
                                            mutated);
                                    assert_eq!(
                                        BambooStalkSegment::
                                            from_bedrock_states(
                                                &case),
                                        None,
                                        "decorated \
                                         value at {at}");
                                    cases += 1;
                                }
                            }
                        }
                    }
                    // Confusables: Cyrillic a/e/i
                    // and fullwidth underscore look
                    // like the ASCII spellings but
                    // are different states.
                    let confusable = vec![
                        (0usize,
                         "\u{430}ge_bit".to_string(),
                         StateValue::Int(stage)),
                        (0, "age\u{ff3f}bit".into(),
                         StateValue::Int(stage)),
                        (1,
                         "bamboo\u{ff3f}leaf_size"
                             .into(),
                         StateValue::Str(
                             leaf_str.into())),
                        (1, trio[1].0.clone(),
                         StateValue::Str(
                             leaf_str.replacen(
                                 'e', "\u{435}", 1))),
                        (2,
                         "bamboo_stalk_thickn\u{435}ss"
                             .into(),
                         StateValue::Str(
                             thick_str.into())),
                        (2, trio[2].0.clone(),
                         StateValue::Str(
                             thick_str.replacen(
                                 'i', "\u{456}", 1))),
                    ];
                    for (at, key, value) in confusable
                    {
                        let mut case = trio.clone();
                        case[at] =
                            (key.clone(), value.clone());
                        assert_eq!(
                            BambooStalkSegment::
                                from_bedrock_states(
                                    &case),
                            None,
                            "confusable {key:?} \
                             at {at}");
                        let mut extra = trio.clone();
                        extra.insert(at, (key, value));
                        assert_eq!(
                            BambooStalkSegment::
                                from_bedrock_states(
                                    &extra),
                            None,
                            "confusable extra at {at}");
                        cases += 2;
                    }
                }
            }
        }
        // 12 trios x (7 decorations x 3 keys x
        // (3 renames + 3 extras) + 7 x 2 string
        // values x 3 placements + 6 confusables
        // x 2) = 12 x 180; pin the sweep size so
        // a shrunk loop cannot pass silently.
        assert_eq!(cases, 2160);
    }
}

/// Horizon bamboo stalk random tick, copied then
/// harmonized (`crates/horizon-world/src/level/tick.rs`
/// `Class::BambooStalk` arm + `bamboo_grow`): one
/// growth step for the ticked segment, NOT the
/// bone-meal helper above (no count roll, no build
/// height; instead the 1/3 roll and light gate).
///
/// `segments` is the contiguous stalk bottom..=ticked
/// segment (so `segments.len()` is Horizon's
/// `bamboo_height_below(pos) + 1`; a sapling below the
/// bottom segment is not a segment), `bottom` its
/// lowest position. `above_empty` is Horizon's
/// `is_empty_block(above)` and `above_brightness` its
/// `raw_brightness(above, 0)`; both are caller reads
/// (world reads draw no RNG, so passing them as values
/// does not move any roll). Draw order is Horizon's:
/// a stage-1 (or otherwise non-zero-stage) top draws
/// nothing, and neither does a stalk carrying an
/// out-of-range stage on any segment (boundary
/// fail-close, `stage_is_valid` -- demotion would
/// otherwise preserve it into an invalid `age_bit`
/// write); a stage-0 top draws `rand_int_3` FIRST,
/// before the empty/light/height gates are judged, so
/// a blocked, dim or 16-tall stalk still consumes the
/// roll; only roll 0 grows. `next_float` (the stage
/// roll) is drawn only inside `bamboo_grow` at height
/// >= 11, including height 15 where stage 1 is forced.
///
/// Per step the new segment's leaves come from the
/// segment BELOW the top: small when that segment is
/// absent or leafless, otherwise large — and then,
/// when a segment sits below that one, the crown
/// demotes in Horizon write order (below-top to
/// small, below-that to none) before the new segment
/// is written above the top. Demotion rewrites only
/// `bamboo_leaf_size`: each demoted segment keeps its
/// own thickness and stage exactly, and the top
/// segment itself is never rewritten. The new segment
/// is thick iff the top was thick or the stalk is
/// already 3+ tall (below-two is bamboo), and stage 1
/// iff height is 15 or (height >= 11 and the float
/// roll is below 0.25) — spelled as Horizon's exact
/// `(height < 11 || roll >= 0.25) && height != 15`
/// stage-0 test, so a NaN roll also yields stage 1.
///
/// Integrator wiring (owed, outside this file): call
/// from `block_tick.rs`'s bamboo random-tick arm in
/// place of the local `column_grow` bamboo duplicate
/// (delete that duplicate in the wiring change, one
/// output owner). Gather segments bottom..=ticked via
/// `BambooStalkSegment::from_bedrock_states` and fail
/// closed on an unparsable segment rather than
/// defaulting its states (an unparsable top therefore
/// draws no roll — a stated limit of the boundary,
/// where Horizon always has a real state); pass
/// `above_empty` = above cell is air, the caller's
/// light above as `above_brightness`, and RNG closures
/// for `rand_int(3)` / `next_float` WITHOUT pre-rolling
/// either. Apply `Some(writes)` in order, firing the
/// neighbour update per written cell; `None` writes
/// nothing. The sapling random-tick arm stays the
/// caller's (it writes the segment above the sapling);
/// the conversion of the sapling itself is
/// `bamboo_sapling_neighbor_update` below.
pub(crate) fn bamboo_random_tick_growth(
    bottom: (i32, i32, i32),
    segments: &[BambooStalkSegment],
    above_empty: bool,
    above_brightness: i32,
    mut rand_int_3: impl FnMut() -> u32,
    mut next_float: impl FnMut() -> f32,
) -> Option<Vec<BambooCell>> {
    let top = *segments.last()?;
    if top.stage != 0
        || !segments.iter().all(|seg| seg.stage_is_valid())
    {
        return None;
    }
    // Vanilla's roll comes first, before the
    // empty/light/height gates.
    let roll_pass = rand_int_3() == 0;
    let height = segments.len();
    if !above_empty || above_brightness < 9
        || height >= 16 || !roll_pass
    {
        return None;
    }
    let top_y = bottom.1 as i64 + height as i64 - 1;
    let growth_y = i32::try_from(top_y + 1).ok()?;
    let below = segments.len().checked_sub(2)
        .map(|i| segments[i]);
    let below_two = segments.len().checked_sub(3)
        .map(|i| segments[i]);
    let leaf_size = match below {
        Some(b) if b.leaf_size
            != BambooLeafSize::NoLeaves =>
        {
            BambooLeafSize::LargeLeaves
        }
        _ => BambooLeafSize::SmallLeaves,
    };
    let mut writes = Vec::new();
    if leaf_size == BambooLeafSize::LargeLeaves
        && below_two.is_some()
    {
        // Demote the crown, preserving each segment's
        // thickness and stage; Horizon writes both
        // cells even when a leaf size is unchanged
        // (small -> small), below-top first.
        let demoted = below.expect("leafy below")
            .demoted_to(BambooLeafSize::SmallLeaves);
        writes.push(demoted.cell(
            (bottom.0, (top_y - 1) as i32, bottom.2)));
        let demoted = below_two.expect("checked above")
            .demoted_to(BambooLeafSize::NoLeaves);
        writes.push(demoted.cell(
            (bottom.0, (top_y - 2) as i32, bottom.2)));
    }
    let stage = if height < 11 {
        0
    } else if next_float() >= 0.25 && height != 15 {
        0
    } else {
        1
    };
    let grown = BambooStalkSegment {
        leaf_size,
        thick: top.thick || below_two.is_some(),
        stage,
    };
    writes.push(grown.cell((bottom.0, growth_y, bottom.2)));
    Some(writes)
}

/// Outcome of one neighbour update on a
/// `minecraft:bamboo_sapling` (Horizon
/// `crates/horizon-world/src/level/shapes.rs`
/// `Class::BambooSapling` updateShape arm).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum BambooSaplingNeighborUpdate {
    /// Cannot survive on the block below: Horizon
    /// returns air. Drop handling stays the caller's
    /// (its generic pop branch), as in Horizon where
    /// the shape update itself drops nothing.
    PopToAir,
    /// A bamboo stalk segment sits above: the sapling
    /// converts in place to the DEFAULT stalk state
    /// (thin, no leaves, stage 0) — never inheriting
    /// the above segment's leaf size, thickness or
    /// stage. This is what turns the sapling into the
    /// base segment once growth/placement puts bamboo
    /// above it.
    Convert(BambooCell),
    /// Survives and no bamboo above: Horizon's
    /// `sup!()` fallthrough, state unchanged.
    Unchanged,
}

/// Sapling neighbour-update conversion, copied then
/// harmonized (see `BambooSaplingNeighborUpdate`):
/// survival is judged FIRST, so an unsupported sapling
/// pops to air even with bamboo above; only a
/// surviving sapling with bamboo directly above
/// (`dir == Direction::Up` and the neighbour is
/// `minecraft:bamboo`, folded into
/// `neighbor_above_is_bamboo` by the caller) converts.
///
/// Integrator wiring (owed, outside this file): in
/// `block_tick.rs` `neighbor_update`, which carries no
/// direction, handle `bamboo_sapling` before the
/// generic `can_survive` pop branch: feed that same
/// survival verdict and `above.short() == "bamboo"`;
/// `Convert(cell)` writes the cell at the sapling
/// position and fires `on_block_changed` (no drop),
/// `PopToAir` falls into the existing pop-with-drops
/// branch, `Unchanged` does nothing. Checking the
/// above cell on every neighbour update is outcome-
/// equivalent to Horizon's per-direction updateShape:
/// conversion removes the sapling, so it cannot
/// re-fire.
pub(crate) fn bamboo_sapling_neighbor_update(
    pos: (i32, i32, i32),
    can_survive: bool,
    neighbor_above_is_bamboo: bool,
) -> BambooSaplingNeighborUpdate {
    if !can_survive {
        return BambooSaplingNeighborUpdate::PopToAir;
    }
    if neighbor_above_is_bamboo {
        let default_stalk = BambooStalkSegment {
            leaf_size: BambooLeafSize::NoLeaves,
            thick: false,
            stage: 0,
        };
        return BambooSaplingNeighborUpdate::Convert(
            default_stalk.cell(pos));
    }
    BambooSaplingNeighborUpdate::Unchanged
}


/// Horizon bamboo-sapling bone meal, copied then
/// harmonized (`crates/horizon-world/src/level/
/// bonemeal.rs` `Kind::BambooSapling` validity +
/// perform, and `level/tick.rs`
/// `bamboo_sapling_grow`): valid iff the sapling
/// and the cell above are inside build height and
/// the cell above is air; growth writes ONE bamboo
/// segment above the sapling (default stalk with
/// small leaves: thin, stage 0), leaving the
/// sapling cell itself in place for the neighbour
/// update to convert. There is no RNG in this arm
/// -- in particular not the stalk arm's 1-2 count
/// roll -- so this helper takes no RNG closures at
/// all and an invalid target cannot draw.
///
/// `build_height` is `(min_y, max_y_exclusive)`,
/// as in `bamboo_stalk_bonemeal`. The build-height
/// gate runs FIRST, before probing the cell above:
/// a sapling below `min_y` (whose growth cell can
/// still land inside), a sapling at `max_y`, and a
/// sapling at `max_y - 1` (growth cell at `max_y`)
/// all return `None` with `is_empty_at_y` never
/// called, so the caller must not spend the bone
/// meal and no out-of-build cell is ever read.
/// Only then is the growth cell probed, exactly
/// once. (Horizon's validity spells air before
/// build height; at this boundary the gate-first
/// order is the pinned contract, outcome-identical
/// for every in-build target.)
///
/// Wired: `features::sapling_bonemeal_growth`
/// reaches this helper through
/// `sapling_bonemeal_dispatch`; the former
/// stalk-helper feeding of the sapling is deleted
/// -- one output owner for the sapling decision.
pub(crate) fn bamboo_sapling_bonemeal(
    pos: (i32, i32, i32),
    build_height: (i32, i32),
    mut is_empty_at_y: impl FnMut(i32) -> bool,
) -> Option<BambooCell> {
    let (min_y, max_y) = (build_height.0 as i64,
                          build_height.1 as i64);
    let y = pos.1 as i64;
    // Sapling and growth cell inside build height,
    // judged before any probe above (see doc).
    if y < min_y || y + 1 >= max_y {
        return None;
    }
    let growth_y = (y + 1) as i32;
    if !is_empty_at_y(growth_y) {
        return None;
    }
    let grown = BambooStalkSegment {
        leaf_size: BambooLeafSize::SmallLeaves,
        thick: false,
        stage: 0,
    };
    Some(grown.cell((pos.0, growth_y, pos.2)))
}

/// Bone-meal dispatch for a sapling-shaped target:
/// the explicit `bamboo_sapling` arm is judged
/// FIRST, before generic `_sapling` growth, and an
/// invalid bamboo target is terminal -- it must
/// never fall through to the generic arm, where it
/// would be spent as a tree sapling and grow
/// nothing (no tree species matches bamboo).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum SaplingBonemealDispatch {
    /// Valid bamboo sapling: stamp this one segment
    /// above it and spend the meal.
    Bamboo(BambooCell),
    /// Generic tree sapling: growth (and its spend
    /// gates) stays the caller's.
    GenericSapling,
    /// Not a valid target here: spend nothing.
    /// Covers a blocked / out-of-build bamboo
    /// sapling exactly like a non-sapling name.
    Invalid,
}

/// Explicit-before-generic sapling bone-meal
/// dispatch (see `SaplingBonemealDispatch`).
/// Names are exact: bare or `minecraft:`-prefixed,
/// lowercase only -- `custom:bamboo_sapling`,
/// `Bamboo_sapling` and friends are `Invalid`, not
/// folded into either arm. Only the explicit arm
/// may probe `is_empty_at_y` (through
/// `bamboo_sapling_bonemeal`, whose build-height
/// gate runs before the probe); generic and
/// invalid names never probe, so no invalid target
/// spends or reads the cell above.
///
/// The generic arm is the exact vanilla tree
/// sapling set (registry sapling list), not any
/// `_sapling` suffix: Horizon judges validity by
/// block class (`Class::Sapling` vs
/// `Class::BambooSapling`), so an invented or
/// potted `*_sapling` name is `Invalid` here and
/// spends nothing, never generic tree growth.
///
/// Wired: `features::sapling_bonemeal_growth`
/// delegates its name decision to this dispatch
/// (its local `rsplit(':')` match and stalk-helper
/// feeding are deleted); `Bamboo(cell)` maps to
/// its `Bamboo(vec![cell])`, `GenericSapling` to
/// `Tree` (after the caller's build-height gate),
/// and `Invalid` to `None` (caller `Pass`,
/// meal kept) -- one output owner for the
/// bamboo-vs-generic decision.
pub(crate) fn sapling_bonemeal_dispatch(
    name: &str,
    pos: (i32, i32, i32),
    build_height: (i32, i32),
    is_empty_at_y: impl FnMut(i32) -> bool,
) -> SaplingBonemealDispatch {
    let short = name
        .strip_prefix("minecraft:").unwrap_or(name);
    // Exact spelling only: any remaining namespace
    // colon is a different (invalid) target.
    if short.contains(':') {
        return SaplingBonemealDispatch::Invalid;
    }
    match short {
        // Explicit bamboo arm, before generic: an
        // invalid bamboo sapling ends here as
        // `Invalid`, never as generic growth.
        "bamboo_sapling" => {
            match bamboo_sapling_bonemeal(
                pos, build_height, is_empty_at_y)
            {
                Some(cell) =>
                    SaplingBonemealDispatch::Bamboo(cell),
                None => SaplingBonemealDispatch::Invalid,
            }
        }
        // Generic arm: exact vanilla tree saplings
        // only (see doc); suffix lookalikes, potted
        // forms and invented species fall through
        // to `Invalid` and spend nothing.
        "oak_sapling" | "spruce_sapling"
        | "birch_sapling" | "jungle_sapling"
        | "acacia_sapling" | "dark_oak_sapling"
        | "cherry_sapling" | "pale_oak_sapling" => {
            SaplingBonemealDispatch::GenericSapling
        }
        _ => SaplingBonemealDispatch::Invalid,
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod bamboo_random_tick_tests {
    use super::*;
    use std::cell::Cell;

    fn seg(
        leaf_size: BambooLeafSize,
        thick: bool,
        stage: i64,
    ) -> BambooStalkSegment {
        BambooStalkSegment { leaf_size, thick, stage }
    }

    fn no_float() -> f32 {
        panic!("stage float drawn below height 11")
    }

    #[test]
    fn growth_demotes_below_segments_preserving_state() {
        use BambooLeafSize::*;
        // Below-top leafy: new segment large, crown
        // demotes below-top -> small, below-that ->
        // none, in that write order, each keeping its
        // own thickness/stage; the top (large/thin/0
        // at y 66) is never rewritten. New segment is
        // thick from the 3-tall stalk under a thin top.
        let stalk = [
            seg(SmallLeaves, true, 1),
            seg(LargeLeaves, false, 1),
            seg(LargeLeaves, false, 0),
        ];
        let out = bamboo_random_tick_growth(
            (8, 64, 8), &stalk, true, 15, || 0, no_float)
            .expect("roll passes");
        assert_eq!(out, vec![
            seg(SmallLeaves, false, 1).cell((8, 65, 8)),
            seg(NoLeaves, true, 1).cell((8, 64, 8)),
            seg(LargeLeaves, true, 0).cell((8, 67, 8)),
        ]);
        // Exact Bedrock spelling of the grown segment.
        assert_eq!(out[2].name, "minecraft:bamboo");
        assert_eq!(out[2].bedrock_states, vec![
            ("age_bit".to_string(), StateValue::Int(0)),
            ("bamboo_leaf_size".to_string(),
             StateValue::Str("large_leaves".into())),
            ("bamboo_stalk_thickness".to_string(),
             StateValue::Str("thick".into())),
        ]);
    }

    #[test]
    fn leaf_and_thickness_cases_without_demotion() {
        use BambooLeafSize::*;
        // One segment (e.g. on a sapling): small
        // leaves, thickness follows the top alone.
        for (thick, want) in [(false, false), (true, true)] {
            let out = bamboo_random_tick_growth(
                (1, 10, 2), &[seg(LargeLeaves, thick, 0)],
                true, 9, || 0, no_float)
                .expect("roll passes");
            assert_eq!(out, vec![
                seg(SmallLeaves, want, 0).cell((1, 11, 2))]);
        }
        // Leafless below-top: small new segment, no
        // demotion writes even at height 3.
        let stalk = [
            seg(LargeLeaves, true, 0),
            seg(NoLeaves, true, 0),
            seg(LargeLeaves, false, 0),
        ];
        let out = bamboo_random_tick_growth(
            (1, 10, 2), &stalk, true, 9, || 0, no_float)
            .expect("roll passes");
        assert_eq!(out, vec![
            seg(SmallLeaves, true, 0).cell((1, 13, 2))]);
        // Two segments, leafy below: large new
        // segment, nothing below that to demote, and
        // still thin under a thin top (not yet 3 tall).
        let stalk = [
            seg(SmallLeaves, true, 1),
            seg(SmallLeaves, false, 0),
        ];
        let out = bamboo_random_tick_growth(
            (1, 10, 2), &stalk, true, 9, || 0, no_float)
            .expect("roll passes");
        assert_eq!(out, vec![
            seg(LargeLeaves, false, 0).cell((1, 12, 2))]);
    }

    #[test]
    fn roll_drawn_before_gates_stage1_draws_nothing() {
        use BambooLeafSize::*;
        let rolls = Cell::new(0);
        let mut run = |stalk: &[BambooStalkSegment],
                       empty: bool, light: i32, roll: u32| {
            bamboo_random_tick_growth(
                (0, 64, 0), stalk, empty, light,
                || { rolls.set(rolls.get() + 1); roll },
                no_float)
        };
        let one = [seg(SmallLeaves, false, 0)];
        // Blocked above, dim (8 < 9), failed rolls and
        // a 16-tall stalk all still consume the roll.
        assert_eq!(run(&one, false, 15, 0), None);
        assert_eq!(run(&one, true, 8, 0), None);
        assert_eq!(run(&one, true, 15, 1), None);
        assert_eq!(run(&one, true, 15, 2), None);
        assert_eq!(run(&[seg(NoLeaves, true, 0); 16],
                       true, 15, 0), None);
        assert_eq!(rolls.get(), 5);
        // Stage-1 top and empty stalk draw nothing.
        assert_eq!(run(&[seg(LargeLeaves, true, 1)],
                       true, 15, 0), None);
        assert_eq!(run(&[], true, 15, 0), None);
        assert_eq!(rolls.get(), 5);
        // Light exactly 9 passes.
        assert!(run(&one, true, 9, 0).is_some());
        assert_eq!(rolls.get(), 6);
    }

    #[test]
    fn crown_demotion_gated_after_roll_preserves_state() {
        use BambooLeafSize::*;
        // Crown-eligible stalk with distinct
        // thickness/stage on each demoted segment:
        // below-top is already small (Horizon still
        // rewrites it), below-that is large.
        let stalk = [
            seg(LargeLeaves, false, 0),
            seg(SmallLeaves, true, 1),
            seg(LargeLeaves, false, 0),
        ];
        let rolls = Cell::new(0);
        let mut run = |stalk: &[BambooStalkSegment],
                       empty: bool, light: i32, roll: u32| {
            bamboo_random_tick_growth(
                (4, 64, -3), stalk, empty, light,
                || { rolls.set(rolls.get() + 1); roll },
                no_float)
        };
        // Every gate is judged after the roll, so a
        // blocked, dim or failed-roll tick consumes
        // exactly one roll and returns no demotion
        // writes at all.
        assert_eq!(run(&stalk, false, 15, 0), None);
        assert_eq!(run(&stalk, true, 8, 0), None);
        assert_eq!(run(&stalk, true, 15, 1), None);
        assert_eq!(run(&stalk, true, 15, 2), None);
        assert_eq!(rolls.get(), 4);
        // A 16-tall crown-eligible stalk likewise
        // consumes the roll before the height gate.
        let mut tall = [seg(NoLeaves, true, 0); 16];
        tall[13] = seg(LargeLeaves, false, 0);
        tall[14] = seg(SmallLeaves, true, 1);
        tall[15] = seg(LargeLeaves, false, 0);
        assert_eq!(run(&tall, true, 15, 0), None);
        assert_eq!(rolls.get(), 5);
        // Stage-1 top draws no roll and demotes
        // nothing, however leafy the crown below is.
        let stage1 = [
            seg(LargeLeaves, false, 0),
            seg(SmallLeaves, true, 1),
            seg(LargeLeaves, false, 1),
        ];
        assert_eq!(run(&stage1, true, 15, 0), None);
        assert_eq!(rolls.get(), 5);
        // Passing roll + gates: demotion writes
        // below-top (small -> small) then below-that
        // (large -> none), each preserving its own
        // thickness/stage; top itself unwritten and
        // grown segment large/thick/stage-0 above it.
        assert_eq!(run(&stalk, true, 9, 0), Some(vec![
            seg(SmallLeaves, true, 1).cell((4, 65, -3)),
            seg(NoLeaves, false, 0).cell((4, 64, -3)),
            seg(LargeLeaves, true, 0).cell((4, 67, -3)),
        ]));
        assert_eq!(rolls.get(), 6);
    }

    #[test]
    fn stage_float_only_from_height_11() {
        use BambooLeafSize::*;
        // Height 10: no float, stage 0.
        let out = bamboo_random_tick_growth(
            (0, 64, 0), &[seg(NoLeaves, true, 0); 10],
            true, 15, || 0, no_float)
            .expect("roll passes");
        assert_eq!(out.last().unwrap(),
                   &seg(SmallLeaves, true, 0).cell((0, 74, 0)));
        // Height 11: roll exactly 0.25 keeps stage 0,
        // below it (and NaN, per Horizon's >= spelling)
        // gives stage 1; float drawn once per growth.
        for (roll, stage) in
            [(0.25, 0), (0.249, 1), (f32::NAN, 1)] {
            let draws = Cell::new(0);
            let out = bamboo_random_tick_growth(
                (0, 64, 0), &[seg(NoLeaves, true, 0); 11],
                true, 15, || 0,
                || { draws.set(draws.get() + 1); roll })
                .expect("roll passes");
            assert_eq!(draws.get(), 1, "roll {roll}");
            assert_eq!(out.last().unwrap(),
                       &seg(SmallLeaves, true, stage)
                           .cell((0, 75, 0)), "roll {roll}");
        }
        // Height 15: stage 1 forced, float still drawn.
        let draws = Cell::new(0);
        let out = bamboo_random_tick_growth(
            (0, 64, 0), &[seg(NoLeaves, true, 0); 15],
            true, 15, || 0,
            || { draws.set(draws.get() + 1); 0.99 })
            .expect("roll passes");
        assert_eq!(draws.get(), 1);
        assert_eq!(out.last().unwrap(),
                   &seg(SmallLeaves, true, 1).cell((0, 79, 0)));
    }

    #[test]
    fn sapling_neighbor_update_conversion_and_precedence() {
        use BambooLeafSize::*;
        // Surviving sapling with bamboo above converts
        // to the default stalk (thin/no_leaves/stage 0)
        // at its own position, whatever the segment
        // above looks like.
        assert_eq!(
            bamboo_sapling_neighbor_update((3, 64, -2), true, true),
            BambooSaplingNeighborUpdate::Convert(
                seg(NoLeaves, false, 0).cell((3, 64, -2))));
        // Surviving, nothing above: unchanged.
        assert_eq!(
            bamboo_sapling_neighbor_update((3, 64, -2), true, false),
            BambooSaplingNeighborUpdate::Unchanged);
        // Survival judged first: unsupported pops to
        // air even with bamboo above.
        assert_eq!(
            bamboo_sapling_neighbor_update((3, 64, -2), false, true),
            BambooSaplingNeighborUpdate::PopToAir);
        assert_eq!(
            bamboo_sapling_neighbor_update((3, 64, -2), false, false),
            BambooSaplingNeighborUpdate::PopToAir);
    }
    #[test]
    fn sapling_bonemeal_build_gate_before_probe_no_rng() {
        use BambooLeafSize::*;
        // No RNG parameters exist to draw from; the
        // probe counter pins the gate order. Sapling
        // below min_y (growth cell -64 still inside),
        // sapling at max_y (320, exclusive), and
        // sapling at max_y - 1 (growth cell at max_y)
        // all return None before probing above.
        for pos in [(8, -65, 8), (8, 320, 8),
                    (8, 319, 8), (8, 400, 8)] {
            let probes = Cell::new(0);
            assert_eq!(bamboo_sapling_bonemeal(
                pos, (-64, 320),
                |_| { probes.set(probes.get() + 1);
                      true }),
                None, "{pos:?}");
            assert_eq!(probes.get(), 0, "{pos:?}");
        }
        // In-build edges spend: sapling at min_y and
        // growth cell at max_y - 1, exactly one probe
        // of the growth cell, one small-leaves thin
        // stage-0 segment above, sapling untouched.
        for (pos, growth_y) in
            [((8, -64, 8), -63), ((8, 318, 8), 319),
             ((8, 64, 8), 65)]
        {
            let seen = std::cell::RefCell::new(Vec::new());
            let out = bamboo_sapling_bonemeal(
                pos, (-64, 320),
                |y| { seen.borrow_mut().push(y); true })
                .expect("in-build sapling grows");
            assert_eq!(*seen.borrow(), vec![growth_y]);
            assert_eq!(out,
                seg(SmallLeaves, false, 0)
                    .cell((8, growth_y, 8)));
        }
        // Blocked above: probed once, still None.
        let probes = Cell::new(0);
        assert_eq!(bamboo_sapling_bonemeal(
            (8, 64, 8), (-64, 320),
            |_| { probes.set(probes.get() + 1); false }),
            None);
        assert_eq!(probes.get(), 1);
    }

    #[test]
    fn sapling_dispatch_explicit_before_generic_invalid_spends_nothing() {
        use BambooLeafSize::*;
        use SaplingBonemealDispatch::*;
        // Explicit arm wins over generic `_sapling`:
        // bare and prefixed bamboo grow the one
        // small-leaves thin stage-0 segment above,
        // probing exactly the growth cell once.
        for name in ["bamboo_sapling",
                     "minecraft:bamboo_sapling"] {
            let seen = std::cell::RefCell::new(Vec::new());
            assert_eq!(sapling_bonemeal_dispatch(
                name, (8, 64, 8), (-64, 320),
                |y| { seen.borrow_mut().push(y); true }),
                Bamboo(seg(SmallLeaves, false, 0)
                    .cell((8, 65, 8))), "{name}");
            assert_eq!(*seen.borrow(), vec![65], "{name}");
        }
        // Invalid bamboo is terminal `Invalid` --
        // never generic growth, so the meal is not
        // spent: blocked above probes once, out of
        // build height (below min, growth at max,
        // sapling at max) probes never.
        let probes = Cell::new(0);
        assert_eq!(sapling_bonemeal_dispatch(
            "bamboo_sapling", (8, 64, 8), (-64, 320),
            |_| { probes.set(probes.get() + 1); false }),
            Invalid);
        assert_eq!(probes.get(), 1);
        for pos in [(8, -65, 8), (8, 319, 8),
                    (8, 320, 8)] {
            let probes = Cell::new(0);
            assert_eq!(sapling_bonemeal_dispatch(
                "minecraft:bamboo_sapling", pos,
                (-64, 320),
                |_| { probes.set(probes.get() + 1);
                      true }),
                Invalid, "{pos:?}");
            assert_eq!(probes.get(), 0, "{pos:?}");
        }
        // Generic arm still owns every real tree
        // sapling, bare and prefixed, and never
        // probes above (its spend gates stay the
        // caller's).
        for name in ["oak_sapling", "spruce_sapling",
                     "birch_sapling", "jungle_sapling",
                     "acacia_sapling",
                     "dark_oak_sapling",
                     "minecraft:cherry_sapling",
                     "minecraft:pale_oak_sapling"] {
            let probes = Cell::new(0);
            assert_eq!(sapling_bonemeal_dispatch(
                name, (8, 64, 8), (-64, 320),
                |_| { probes.set(probes.get() + 1);
                      false }),
                GenericSapling, "{name}");
            assert_eq!(probes.get(), 0, "{name}");
        }
        // Near-miss spellings fold into neither arm:
        // foreign/double namespaces, case, plural,
        // trailing space, bare suffix and non-
        // saplings are all `Invalid`, unprobed.
        for name in ["custom:bamboo_sapling",
                     "minecraft:minecraft:bamboo_sapling",
                     ":bamboo_sapling", "Bamboo_sapling",
                     "minecraft:Bamboo_sapling",
                     "bamboo_saplings", "bamboo_sapling ",
                     " bamboo_sapling", "_sapling",
                     "minecraft:stone", "bamboo", "",
                     // Suffix lookalikes are not tree
                     // saplings: invented species and
                     // potted forms spend nothing.
                     "foo_sapling", "a_sapling",
                     "mangrove_sapling",
                     "potted_oak_sapling",
                     "minecraft:potted_bamboo_sapling"] {
            let probes = Cell::new(0);
            assert_eq!(sapling_bonemeal_dispatch(
                name, (8, 64, 8), (-64, 320),
                |_| { probes.set(probes.get() + 1);
                      true }),
                Invalid, "{name:?}");
            assert_eq!(probes.get(), 0, "{name:?}");
        }
    }

    #[test]
    fn dispenser_refusal_identity_across_bamboo_arms() {
        use BambooLeafSize::*;
        use SaplingBonemealDispatch::*;
        // Refusal identity for a bone-meal caller
        // (hand or dispenser): every refusal reason
        // in every bamboo arm must arrive as the
        // SAME value -- dispatch `Invalid`, helper
        // `None` -- never a reason-shaped variant a
        // caller could spend on, and never the
        // generic-sapling arm. The pins above assert
        // each case against the literal; this pins
        // the collected refusals against EACH
        // OTHER (equality, clone, Debug spelling),
        // against both spendable identities, and
        // against success-with-no-writes, which is
        // `Some(vec![])` and must not collapse into
        // the refusal identity (that target spends).
        let probes = Cell::new(0);
        let mut refusals = vec![sapling_bonemeal_dispatch(
            "bamboo_sapling", (8, 64, 8), (-64, 320),
            |_| { probes.set(probes.get() + 1); false })];
        // Out-of-build bamboo, near-miss spellings
        // and non-saplings refuse unprobed: only the
        // blocked case above read the cell above.
        for (name, pos) in [
            ("minecraft:bamboo_sapling", (8, 319, 8)),
            ("minecraft:bamboo_sapling", (8, -65, 8)),
            ("custom:bamboo_sapling", (8, 64, 8)),
            ("Bamboo_sapling", (8, 64, 8)),
            ("bamboo_saplings", (8, 64, 8)),
            ("minecraft:stone", (8, 64, 8)),
            ("", (8, 64, 8)),
        ] {
            refusals.push(sapling_bonemeal_dispatch(
                name, pos, (-64, 320),
                |_| { probes.set(probes.get() + 1);
                      true }));
        }
        assert_eq!(probes.get(), 1);
        for refusal in &refusals {
            assert_eq!(refusal, &Invalid);
            assert_eq!(refusal, &refusals[0]);
            assert_eq!(refusal.clone(), Invalid);
            assert_eq!(format!("{refusal:?}"), "Invalid");
            assert_ne!(refusal, &GenericSapling);
        }
        assert!(refusals.windows(2)
            .all(|pair| pair[0] == pair[1]));
        // Both spendable dispatch identities are
        // distinct from the refusal and each other.
        let valid = sapling_bonemeal_dispatch(
            "bamboo_sapling", (8, 64, 8), (-64, 320),
            |_| true);
        assert!(matches!(&valid, Bamboo(_)));
        assert_ne!(valid, Invalid);
        assert_ne!(valid, GenericSapling);
        assert_ne!(GenericSapling, Invalid);
        // Stalk arm: empty, overfull, stage-1 top,
        // growth cell at max_y and blocked growth
        // cell are one identical `None`, drawing
        // neither RNG closure (both panic).
        let stalk_refusals = vec![
            bamboo_stalk_bonemeal(
                (0, 64, 0), &[], (-64, 320), |_| true,
                || panic!("count drawn on refusal"),
                no_float),
            bamboo_stalk_bonemeal(
                (0, 64, 0),
                &[seg(NoLeaves, true, 0); 16],
                (-64, 320), |_| true,
                || panic!("count drawn on refusal"),
                no_float),
            bamboo_stalk_bonemeal(
                (0, 64, 0), &[seg(LargeLeaves, true, 1)],
                (-64, 320), |_| true,
                || panic!("count drawn on refusal"),
                no_float),
            bamboo_stalk_bonemeal(
                (0, 64, 0), &[seg(SmallLeaves, false, 0)],
                (-64, 65), |_| true,
                || panic!("count drawn on refusal"),
                no_float),
            bamboo_stalk_bonemeal(
                (0, 64, 0), &[seg(SmallLeaves, false, 0)],
                (-64, 320), |_| false,
                || panic!("count drawn on refusal"),
                no_float),
        ];
        for refusal in &stalk_refusals {
            assert_eq!(refusal, &None);
            assert_eq!(refusal, &stalk_refusals[0]);
            assert_eq!(format!("{refusal:?}"), "None");
        }
        // Sapling helper refusals carry the same
        // `None` identity (blocked and out-of-build).
        assert_eq!(bamboo_sapling_bonemeal(
            (8, 64, 8), (-64, 320), |_| false), None);
        assert_eq!(format!("{:?}", bamboo_sapling_bonemeal(
            (8, 319, 8), (-64, 320), |_| true)), "None");
        // Success with zero writes is NOT a refusal:
        // validity saw the growth cell empty, it
        // filled before the perform re-check, so the
        // caller spends -- `Some(vec![])`, count
        // drawn once, distinct from every `None`.
        let flips = Cell::new(0);
        let counts = Cell::new(0);
        let spent = bamboo_stalk_bonemeal(
            (0, 64, 0), &[seg(NoLeaves, true, 0)],
            (-64, 320),
            |_| { flips.set(flips.get() + 1);
                  flips.get() == 1 },
            || { counts.set(counts.get() + 1); 0 },
            no_float);
        assert_eq!(spent, Some(Vec::new()));
        assert_ne!(spent, None);
        assert_eq!((flips.get(), counts.get()), (2, 1));
    }

    #[test]
    fn roll_before_gates_crown_and_sapling_survival_chain() {
        use BambooLeafSize::*;
        // Height 11 is float-eligible AND crown-
        // eligible: below-top already small/thick/
        // stage 1, below-that large/thin/stage 0.
        let mut stalk = vec![seg(NoLeaves, true, 0); 11];
        stalk[8] = seg(LargeLeaves, false, 0);
        stalk[9] = seg(SmallLeaves, true, 1);
        stalk[10] = seg(LargeLeaves, false, 0);
        let rolls = Cell::new(0);
        let floats = Cell::new(0);
        let mut run = |bottom: (i32, i32, i32),
                       stalk: &[BambooStalkSegment],
                       empty: bool, light: i32, roll: u32| {
            bamboo_random_tick_growth(
                bottom, stalk, empty, light,
                || { rolls.set(rolls.get() + 1); roll },
                || { floats.set(floats.get() + 1); 0.1 })
        };
        // Roll is drawn BEFORE the empty/light/roll
        // gates: each gated tick consumes exactly one
        // roll, draws no stage float, and emits no
        // crown-demotion writes.
        for (empty, light, roll) in
            [(false, 15, 0), (true, 8, 0),
             (true, 15, 1), (true, 15, 2)]
        {
            assert_eq!(
                run((2, 64, -1), &stalk, empty, light, roll),
                None, "empty={empty} light={light} roll={roll}");
        }
        assert_eq!(rolls.get(), 4);
        assert_eq!(floats.get(), 0);
        // Passing roll + gates (light exactly 9):
        // crown demotes below-top (small -> small,
        // still rewritten) then below-that (large ->
        // none), each preserving thickness/stage, top
        // unwritten; grown segment large/thick, stage
        // 1 from the single float roll 0.1 < 0.25.
        assert_eq!(run((2, 64, -1), &stalk, true, 9, 0),
            Some(vec![
                seg(SmallLeaves, true, 1).cell((2, 73, -1)),
                seg(NoLeaves, false, 0).cell((2, 72, -1)),
                seg(LargeLeaves, true, 1).cell((2, 75, -1)),
            ]));
        assert_eq!(rolls.get(), 5);
        assert_eq!(floats.get(), 1);
        // Sapling survival chain: a lone segment above
        // a sapling counts height 1 (the sapling is
        // not a segment), so growth is small/thin with
        // no demotion and no float; the sapling below
        // then converts only if it can survive --
        // survival is judged first, so an unsupported
        // sapling pops to air despite bamboo above.
        assert_eq!(
            run((2, 65, -1), &[seg(NoLeaves, false, 0)],
                true, 15, 0),
            Some(vec![
                seg(SmallLeaves, false, 0).cell((2, 66, -1))]));
        assert_eq!(floats.get(), 1);
        assert_eq!(
            bamboo_sapling_neighbor_update((2, 64, -1), true, true),
            BambooSaplingNeighborUpdate::Convert(
                seg(NoLeaves, false, 0).cell((2, 64, -1))));
        assert_eq!(
            bamboo_sapling_neighbor_update((2, 64, -1), false, true),
            BambooSaplingNeighborUpdate::PopToAir);
    }

    #[test]
    fn roll_gate_counters_per_gate_crown_sapling_chain() {
        use BambooLeafSize::*;
        // Per-gate counters (not just an aggregate):
        // every gated tick on a crown- and float-
        // eligible stalk must consume exactly one
        // 1/3 roll, draw no stage float, and emit no
        // crown-demotion writes -- proving the roll
        // is pinned BEFORE the empty/light/height/
        // roll gates are judged.
        let mut stalk = vec![seg(NoLeaves, true, 0); 11];
        stalk[8] = seg(LargeLeaves, false, 0);
        stalk[9] = seg(SmallLeaves, true, 1);
        stalk[10] = seg(LargeLeaves, false, 0);
        let mut tall = vec![seg(NoLeaves, true, 0); 16];
        tall[13] = seg(LargeLeaves, false, 0);
        tall[14] = seg(SmallLeaves, true, 1);
        tall[15] = seg(LargeLeaves, false, 0);
        let rolls = Cell::new(0);
        let floats = Cell::new(0);
        let events = std::cell::RefCell::new(Vec::new());
        let mut run = |bottom: (i32, i32, i32),
                       stalk: &[BambooStalkSegment],
                       empty: bool, light: i32, roll: u32| {
            bamboo_random_tick_growth(
                bottom, stalk, empty, light,
                || { rolls.set(rolls.get() + 1);
                     events.borrow_mut().push("roll");
                     roll },
                || { floats.set(floats.get() + 1);
                     events.borrow_mut().push("float");
                     0.1 })
        };
        // Blocked, dim, failed-roll (1 and 2) and
        // 16-tall gates, each checked individually.
        for (case, stalk_ref, empty, light, roll) in [
            ("blocked", &stalk[..], false, 15, 0),
            ("dim", &stalk[..], true, 8, 0),
            ("roll1", &stalk[..], true, 15, 1),
            ("roll2", &stalk[..], true, 15, 2),
            ("height16", &tall[..], true, 15, 0),
        ] {
            let (r0, f0) = (rolls.get(), floats.get());
            assert_eq!(
                run((2, 64, -1), stalk_ref, empty, light, roll),
                None, "{case}");
            assert_eq!(rolls.get(), r0 + 1, "{case} roll");
            assert_eq!(floats.get(), f0, "{case} float");
        }
        assert_eq!(*events.borrow(), vec!["roll"; 5]);
        // Stage-1 top and empty stalk draw neither.
        let mut stage1 = stalk.clone();
        stage1[10] = seg(LargeLeaves, false, 1);
        assert_eq!(run((2, 64, -1), &stage1, true, 15, 0), None);
        assert_eq!(run((2, 64, -1), &[], true, 15, 0), None);
        assert_eq!((rolls.get(), floats.get()), (5, 0));
        // Passing tick: one roll then one float, in
        // that order; crown demotes below-top then
        // below-that, grown segment stage 1 (0.1).
        assert_eq!(run((2, 64, -1), &stalk, true, 9, 0),
            Some(vec![
                seg(SmallLeaves, true, 1).cell((2, 73, -1)),
                seg(NoLeaves, false, 0).cell((2, 72, -1)),
                seg(LargeLeaves, true, 1).cell((2, 75, -1)),
            ]));
        assert_eq!((rolls.get(), floats.get()), (6, 1));
        assert_eq!(events.borrow()[5..], ["roll", "float"]);
        // Sapling chain: lone segment above a sapling
        // grows with one roll and no float; the
        // neighbour-update conversion/pop/unchanged
        // decisions then draw neither counter.
        assert_eq!(
            run((2, 65, -1), &[seg(NoLeaves, false, 0)],
                true, 15, 0),
            Some(vec![
                seg(SmallLeaves, false, 0).cell((2, 66, -1))]));
        assert_eq!((rolls.get(), floats.get()), (7, 1));
        assert_eq!(
            bamboo_sapling_neighbor_update((2, 64, -1), true, true),
            BambooSaplingNeighborUpdate::Convert(
                seg(NoLeaves, false, 0).cell((2, 64, -1))));
        assert_eq!(
            bamboo_sapling_neighbor_update((2, 64, -1), false, true),
            BambooSaplingNeighborUpdate::PopToAir);
        assert_eq!(
            bamboo_sapling_neighbor_update((2, 64, -1), true, false),
            BambooSaplingNeighborUpdate::Unchanged);
        assert_eq!((rolls.get(), floats.get()), (7, 1));
        assert_eq!(events.borrow().len(), 8);
    }

    #[test]
    fn sapling_roll_counters_chain_bonemeal_convert_grow_stage1() {
        use BambooLeafSize::*;
        use SaplingBonemealDispatch::*;
        // One sapling lifecycle, counters chained end
        // to end: dispatch probes, neighbour-update
        // conversion, gated and passing random-tick
        // rolls, the height-11 stage float, and the
        // stage-1 stop. The sapling arms take no RNG,
        // so rolls/floats must stay at zero until the
        // first stalk tick; every tick after that
        // spends exactly one roll, and the float is
        // spent only by the passing height-11 tick.
        let probes = Cell::new(0);
        let rolls = Cell::new(0);
        let floats = Cell::new(0);
        let events = std::cell::RefCell::new(Vec::new());
        // Surviving sapling, nothing above yet.
        assert_eq!(
            bamboo_sapling_neighbor_update(
                (8, 64, 8), true, false),
            BambooSaplingNeighborUpdate::Unchanged);
        // Blocked dispatch probes once and is terminal
        // Invalid; out-of-build dispatch probes never.
        assert_eq!(sapling_bonemeal_dispatch(
            "bamboo_sapling", (8, 64, 8), (-64, 320),
            |_| { probes.set(probes.get() + 1); false }),
            Invalid);
        assert_eq!(sapling_bonemeal_dispatch(
            "minecraft:bamboo_sapling", (8, 319, 8),
            (-64, 320),
            |_| { probes.set(probes.get() + 1); true }),
            Invalid);
        assert_eq!(probes.get(), 1);
        assert_eq!((rolls.get(), floats.get()), (0, 0));
        // Valid dispatch: one more probe, the small-
        // leaves thin stage-0 segment above the sapling.
        let grown = match sapling_bonemeal_dispatch(
            "minecraft:bamboo_sapling", (8, 64, 8),
            (-64, 320),
            |y| { probes.set(probes.get() + 1);
                  assert_eq!(y, 65); true }) {
            Bamboo(cell) => cell,
            other => panic!("expected Bamboo, got {other:?}"),
        };
        assert_eq!(grown,
            seg(SmallLeaves, false, 0).cell((8, 65, 8)));
        assert_eq!(probes.get(), 2);
        // Conversion of the sapling itself (survival
        // first: the unsupported twin pops despite
        // bamboo above), still no RNG spent.
        let base = match bamboo_sapling_neighbor_update(
            (8, 64, 8), true, true) {
            BambooSaplingNeighborUpdate::Convert(cell) =>
                cell,
            other => panic!("expected Convert, got {other:?}"),
        };
        assert_eq!(base,
            seg(NoLeaves, false, 0).cell((8, 64, 8)));
        assert_eq!(
            bamboo_sapling_neighbor_update(
                (9, 64, 8), false, true),
            BambooSaplingNeighborUpdate::PopToAir);
        assert_eq!((rolls.get(), floats.get()), (0, 0));
        let parse = |cell: &BambooCell| {
            BambooStalkSegment::from_bedrock_states(
                &cell.bedrock_states).expect("stalk cell")
        };
        let mut segments = vec![parse(&base), parse(&grown)];
        let mut run = |stalk: &[BambooStalkSegment],
                       empty: bool, light: i32, roll: u32| {
            bamboo_random_tick_growth(
                (8, 64, 8), stalk, empty, light,
                || { rolls.set(rolls.get() + 1);
                     events.borrow_mut().push("roll");
                     roll },
                || { floats.set(floats.get() + 1);
                     events.borrow_mut().push("float");
                     0.1 })
        };
        // Gated ticks on the 2-tall stalk: blocked,
        // dim, and both failed rolls each spend
        // exactly one roll and no float.
        for (empty, light, roll) in
            [(false, 15, 0), (true, 8, 0),
             (true, 15, 1), (true, 15, 2)]
        {
            let r0 = rolls.get();
            assert_eq!(run(&segments, empty, light, roll),
                       None);
            assert_eq!(rolls.get(), r0 + 1);
            assert_eq!(floats.get(), 0);
        }
        assert_eq!(rolls.get(), 4);
        // Passing ticks grow height 2 -> 11 applying
        // every write (demotions included): one roll
        // each, no float below height 11, one write
        // at height 2 then three (crown demotion
        // pair + grown segment) from height 3.
        while segments.len() < 11 {
            let height = segments.len();
            let r0 = rolls.get();
            let writes = run(&segments, true, 15, 0)
                .expect("passing roll grows");
            assert_eq!(rolls.get(), r0 + 1,
                       "height {height} roll");
            assert_eq!(floats.get(), 0,
                       "height {height} float");
            assert_eq!(writes.len(),
                       if height == 2 { 1 } else { 3 },
                       "height {height} writes");
            assert_eq!(writes.last().unwrap().pos,
                       (8, 64 + height as i32, 8));
            for cell in &writes {
                assert_eq!(cell.name, "minecraft:bamboo");
                let idx = (cell.pos.1 - 64) as usize;
                if idx == segments.len() {
                    segments.push(parse(cell));
                } else {
                    segments[idx] = parse(cell);
                }
            }
        }
        assert_eq!(segments.len(), 11);
        assert_eq!(rolls.get(), 13);
        // Height 11, failed roll: roll spent, the
        // stage float is NOT drawn behind the gate.
        assert_eq!(run(&segments, true, 15, 1), None);
        assert_eq!((rolls.get(), floats.get()), (14, 0));
        // Passing height-11 tick: one roll then the
        // single float (0.1 < 0.25 -> stage 1).
        let writes = run(&segments, true, 15, 0)
            .expect("passing roll grows");
        assert_eq!((rolls.get(), floats.get()), (15, 1));
        assert_eq!(writes.len(), 3);
        assert_eq!(writes.last().unwrap(),
                   &seg(LargeLeaves, true, 1)
                       .cell((8, 75, 8)));
        for cell in &writes {
            let idx = (cell.pos.1 - 64) as usize;
            if idx == segments.len() {
                segments.push(parse(cell));
            } else {
                segments[idx] = parse(cell);
            }
        }
        assert_eq!(segments.len(), 12);
        assert_eq!(segments[11].stage, 1);
        // Stage-1 top stops the chain drawing neither
        // counter, however the roll would have landed.
        assert_eq!(run(&segments, true, 15, 0), None);
        assert_eq!((probes.get(), rolls.get(),
                    floats.get()), (2, 15, 1));
        // Event order for the whole chain: fifteen
        // rolls, then the one float, nothing else.
        let events = events.borrow();
        assert_eq!(events.len(), 16);
        assert!(events[..15].iter().all(|e| *e == "roll"));
        assert_eq!(events[15], "float");
    }

    #[test]
    fn crown_demotion_leaf_factorial_and_stage_boundary() {
        use BambooLeafSize::*;
        // Exhaustive crown inputs the spot cases miss:
        // every below-top leaf size x every below-that
        // leaf size, with thickness/stage assignments
        // swapped between the two demoted segments so a
        // preservation swap cannot pass. The top is
        // leafless/thin/stage-0 throughout: its leaf
        // size must not drive the grown segment, and
        // it is never rewritten (exact write vecs).
        // Demotion fires iff below-top is leafy (small
        // or large) at height 3 -- including the
        // unchanged rewrites small -> small below-top
        // and no_leaves -> no_leaves below-that -- in
        // below-top, below-that, grown write order;
        // a leafless below-top grows small with no
        // demotion writes whatever sits below it. The
        // grown segment is thick from the 3-tall stalk
        // under a thin top in every case.
        let rolls = Cell::new(0);
        let mut cases = 0;
        for below_leaf in [NoLeaves, SmallLeaves, LargeLeaves] {
            for below_two_leaf in
                [NoLeaves, SmallLeaves, LargeLeaves]
            {
                for swapped in [false, true] {
                    let (below_state, below_two_state) =
                        if swapped {
                            ((false, 0), (true, 1))
                        } else {
                            ((true, 1), (false, 0))
                        };
                    let stalk = [
                        seg(below_two_leaf,
                            below_two_state.0,
                            below_two_state.1),
                        seg(below_leaf, below_state.0,
                            below_state.1),
                        seg(NoLeaves, false, 0),
                    ];
                    let out = bamboo_random_tick_growth(
                        (4, 64, -3), &stalk, true, 15,
                        || { rolls.set(rolls.get() + 1); 0 },
                        no_float)
                        .expect("roll passes");
                    let grown_leaf = if below_leaf == NoLeaves {
                        SmallLeaves
                    } else {
                        LargeLeaves
                    };
                    let grown = seg(grown_leaf, true, 0)
                        .cell((4, 67, -3));
                    let want = if below_leaf == NoLeaves {
                        vec![grown]
                    } else {
                        vec![
                            seg(SmallLeaves, below_state.0,
                                below_state.1)
                                .cell((4, 65, -3)),
                            seg(NoLeaves, below_two_state.0,
                                below_two_state.1)
                                .cell((4, 64, -3)),
                            grown,
                        ]
                    };
                    assert_eq!(out, want,
                        "below {below_leaf:?} below_two \
                         {below_two_leaf:?} swapped {swapped}");
                    cases += 1;
                }
            }
        }
        assert_eq!((cases, rolls.get()), (18, 18));
        // Same crown across the stage boundary: at
        // height 14 a float of exactly 0.25 keeps the
        // grown segment stage 0, at height 15 stage 1
        // is forced even on a 0.99 float (still drawn
        // exactly once) -- and the demotion pair is
        // identical either way, below-top small ->
        // small then below-that large -> none, each
        // preserving thickness/stage, top unwritten.
        for (height, float_roll, stage) in
            [(14usize, 0.25f32, 0i64), (15, 0.99, 1)]
        {
            let mut stalk = vec![seg(NoLeaves, true, 0); height];
            stalk[height - 3] = seg(LargeLeaves, false, 0);
            stalk[height - 2] = seg(SmallLeaves, true, 1);
            stalk[height - 1] = seg(LargeLeaves, false, 0);
            let floats = Cell::new(0);
            let out = bamboo_random_tick_growth(
                (4, 64, -3), &stalk, true, 15,
                || { rolls.set(rolls.get() + 1); 0 },
                || { floats.set(floats.get() + 1); float_roll })
                .expect("roll passes");
            let top_y = 64 + height as i32 - 1;
            assert_eq!(out, vec![
                seg(SmallLeaves, true, 1)
                    .cell((4, top_y - 1, -3)),
                seg(NoLeaves, false, 0)
                    .cell((4, top_y - 2, -3)),
                seg(LargeLeaves, true, stage)
                    .cell((4, top_y + 1, -3)),
            ], "height {height}");
            assert_eq!(floats.get(), 1, "height {height}");
        }
        assert_eq!(rolls.get(), 20);
    }
}

/// Player placement of the bamboo item, copied then
/// harmonized (Horizon
/// `crates/horizon-world/src/level/place.rs`
/// `Class::BambooStalk` arm of `getStateForPlacement`):
/// decide the exact cell a placement writes at `pos`,
/// or `None` when Horizon refuses the placement (the
/// caller then fails the use and consumes nothing).
///
/// Horizon's order, verbatim in effect:
/// 1. a fluid in the target cell refuses;
/// 2. support below outside `supports_bamboo` (the
///    canonical `SOILS` set plus bamboo/sapling
///    self-stack, `bamboo_survives_on`) refuses;
/// 3. a sapling below places the DEFAULT stalk
///    (thin, no leaves, `age_bit` 0) above it;
/// 4. a stalk below places a default stalk whose
///    thickness alone is inherited from below
///    (Java `age` > 0 -> thick; leaf size and stage
///    are never inherited);
/// 5. soil below with a stalk directly above places
///    a default stalk inheriting thickness from the
///    stalk ABOVE (filling the gap under a stalk);
/// 6. otherwise soil below creates a
///    `minecraft:bamboo_sapling` (`age_bit` 0) --
///    the sapling-creation arm a plain
///    place-the-item-block path misses.
///
/// `clicked_face` is the Bedrock face the player
/// clicked (0 = bottom, 1 = top, 2..=5 = sides).
/// Horizon chooses the state from the resolved
/// placement position's below/above cells alone --
/// the face only decided where `pos` is (top of a
/// stalk lands in arm 4, top of soil in arm 6, a
/// side click beside a stalk over soil in arm 6) --
/// so the face is validated (`0..=5`, else refuse)
/// but never overrides the support arms: inventing
/// a side/bottom refusal would break vanilla
/// placements whose support is legal. Names may be
/// bare or `minecraft:`-prefixed (exact lowercase
/// only) and Bedrock `dirt_with_roots` aliases
/// `rooted_dirt`, as in the terrain reader above;
/// every other spelling is unsupported, not folded.
///
/// Fail-closed boundary: a bamboo cell below OR
/// above whose Bedrock states do not parse exactly
/// (`BambooStalkSegment::from_bedrock_states`)
/// refuses the placement instead of defaulting its
/// thickness -- including an above stalk arm 3/4
/// would not read in Horizon, where a real state
/// always exists; at this boundary an unparseable
/// neighbour is corrupt input, never a thin stalk.
///
/// Integrator wiring (owed, outside this file): in
/// the server placement arm for the
/// `minecraft:bamboo` item, resolve the clicked
/// face to `pos` (replaceable-target and
/// may-build gates stay the caller's), read the
/// target fluid, the below/above names and their
/// exact states, and call this helper; `None`
/// fails the use without consuming, `Some(cell)`
/// writes `cell` at `pos` through the strict
/// runtime mapping (never `set_block_named`, which
/// would place a plain stalk on soil and lose both
/// the sapling and the inherited thickness), then
/// fires the neighbour update so a sapling below
/// converts via `bamboo_sapling_neighbor_update`.
/// Delete/reconcile the local bamboo duplicate in
/// `items.rs` (`soil_supports` bamboo row, which
/// also misses `suspicious_sand`) in that wiring
/// change: one output owner for this decision.
pub(crate) fn bamboo_player_placed_cell(
    pos: (i32, i32, i32),
    clicked_face: i64,
    target_in_fluid: bool,
    below_name: &str,
    below_states: &[(String, StateValue)],
    above_name: &str,
    above_states: &[(String, StateValue)],
) -> Option<BambooCell> {
    // Horizon order, step 1: fluid in the target
    // cell refuses before support or any thickness
    // inheritance is even consulted.
    if target_in_fluid {
        return None;
    }
    // Bedrock-boundary face validation (not a
    // Horizon arm): an unresolvable face refuses
    // before the support check below.
    if !(0..=5).contains(&clicked_face) {
        return None;
    }
    fn short(name: &str) -> &str {
        let name = name
            .strip_prefix("minecraft:").unwrap_or(name);
        match name {
            "dirt_with_roots" => "rooted_dirt",
            other => other,
        }
    }
    let below = short(below_name);
    let above = short(above_name);
    // Step 2: unsupported below refuses before
    // parsing/inheriting thickness from either
    // neighbour (a thick stalk above cannot rescue
    // illegal support).
    if !bamboo_survives_on(below) {
        return None;
    }
    // Parse every bamboo neighbour up front so an
    // unparseable one fails closed (see doc), even
    // when the arm taken would not read it.
    let below_stalk = if below == "bamboo" {
        Some(BambooStalkSegment::from_bedrock_states(
            below_states)?)
    } else {
        None
    };
    let above_stalk = if above == "bamboo" {
        Some(BambooStalkSegment::from_bedrock_states(
            above_states)?)
    } else {
        None
    };
    let stalk = |thick: bool| {
        BambooStalkSegment {
            leaf_size: BambooLeafSize::NoLeaves,
            thick,
            stage: 0,
        }
        .cell(pos)
    };
    // Thickness-source precedence: a sapling below
    // forces the thin default (arm 3), else the stalk
    // below wins (arm 4), else -- soil below only --
    // the stalk above (arm 5). A sapling ABOVE is
    // never a source: the explicit name gate keeps
    // that structural even if neighbour parsing ever
    // widens beyond stalk cells, so states riding on
    // a sapling above can never be inherited.
    let inherited_thick = if below == "bamboo_sapling" {
        Some(false)
    } else if let Some(segment) = below_stalk {
        Some(segment.thick)
    } else if above == "bamboo" {
        above_stalk.map(|segment| segment.thick)
    } else {
        None
    };
    if let Some(thick) = inherited_thick {
        Some(stalk(thick))
    } else {
        // Arm 6: sapling creation on soil.
        Some(BambooCell {
            pos,
            name: "minecraft:bamboo_sapling",
            bedrock_states: vec![(
                "age_bit".into(), StateValue::Int(0))],
        })
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod bamboo_player_placement_tests {
    use super::*;

    fn stalk_states(
        leaf_size: &str,
        thickness: &str,
        stage: i64,
    ) -> Vec<(String, StateValue)> {
        vec![
            ("age_bit".into(), StateValue::Int(stage)),
            ("bamboo_leaf_size".into(),
             StateValue::Str(leaf_size.into())),
            ("bamboo_stalk_thickness".into(),
             StateValue::Str(thickness.into())),
        ]
    }

    fn placed(
        face: i64,
        below: &str,
        below_states: &[(String, StateValue)],
        above: &str,
        above_states: &[(String, StateValue)],
    ) -> Option<BambooCell> {
        bamboo_player_placed_cell(
            (3, 64, -2), face, false,
            below, below_states, above, above_states)
    }

    fn sapling() -> BambooCell {
        BambooCell {
            pos: (3, 64, -2),
            name: "minecraft:bamboo_sapling",
            bedrock_states: vec![(
                "age_bit".into(), StateValue::Int(0))],
        }
    }

    fn default_stalk(thick: bool) -> BambooCell {
        BambooStalkSegment {
            leaf_size: BambooLeafSize::NoLeaves,
            thick,
            stage: 0,
        }
        .cell((3, 64, -2))
    }

    #[test]
    fn sapling_created_on_every_soil_any_face() {
        // Arm 6 on the whole canonical soil set,
        // bare and prefixed, every clicked face:
        // the face resolved `pos`, support decides.
        for soil in SOILS {
            for face in 0..=5 {
                assert_eq!(
                    placed(face, soil, &[],
                           "minecraft:air", &[]),
                    Some(sapling()),
                    "soil {soil} face {face}");
            }
            assert_eq!(
                placed(1, &format!("minecraft:{soil}"),
                       &[], "air", &[]),
                Some(sapling()), "soil {soil}");
        }
        // Bedrock rooted-dirt spelling aliases in.
        assert_eq!(
            placed(1, "minecraft:dirt_with_roots", &[],
                   "air", &[]),
            Some(sapling()));
        // Exact sapling spelling, age_bit explicit.
        let cell = placed(1, "grass_block", &[],
                          "air", &[]).unwrap();
        assert_eq!(cell.name, "minecraft:bamboo_sapling");
        assert_eq!(cell.bedrock_states, vec![(
            "age_bit".to_string(), StateValue::Int(0))]);
    }

    #[test]
    fn stalk_inherits_thickness_only() {
        // Arm 4: thin stays thin, thick stays thick;
        // the below segment's leaves/stage never
        // carry into the placed segment.
        for (thickness, thick) in
            [("thin", false), ("thick", true)]
        {
            let below = stalk_states(
                "large_leaves", thickness, 1);
            assert_eq!(
                placed(1, "minecraft:bamboo", &below,
                       "air", &[]),
                Some(default_stalk(thick)),
                "thickness {thickness}");
        }
        // Exact placed-stalk spelling.
        let below = stalk_states("small_leaves", "thick", 0);
        let cell = placed(1, "bamboo", &below, "air", &[])
            .unwrap();
        assert_eq!(cell.name, "minecraft:bamboo");
        assert_eq!(cell.bedrock_states, vec![
            ("age_bit".to_string(), StateValue::Int(0)),
            ("bamboo_leaf_size".to_string(),
             StateValue::Str("no_leaves".into())),
            ("bamboo_stalk_thickness".to_string(),
             StateValue::Str("thick".into())),
        ]);
        // Arm 3: on a sapling the placed stalk is
        // the thin default, even under a thick
        // stalk above.
        let above = stalk_states("large_leaves", "thick", 1);
        assert_eq!(
            placed(1, "minecraft:bamboo_sapling", &[],
                   "minecraft:bamboo", &above),
            Some(default_stalk(false)));
        // Arm 5: soil below with a stalk above
        // inherits thickness from above, both ways.
        for (thickness, thick) in
            [("thin", false), ("thick", true)]
        {
            let above = stalk_states(
                "large_leaves", thickness, 1);
            assert_eq!(
                placed(2, "dirt", &[],
                       "minecraft:bamboo", &above),
                Some(default_stalk(thick)),
                "above thickness {thickness}");
        }
    }

    #[test]
    fn unsupported_fluid_and_bad_face_refuse() {
        // Arm 2: non-support below refuses, even
        // with a stalk above to inherit from.
        let above = stalk_states("no_leaves", "thick", 0);
        for below in ["stone", "farmland", "soul_soil",
                      "crimson_nylium", "air", "water",
                      "bamboo_saplings", "Bamboo",
                      "Minecraft:dirt", "minecraft:Dirt",
                      " dirt", ""] {
            assert_eq!(
                placed(1, below, &[],
                       "minecraft:bamboo", &above),
                None, "below {below:?}");
        }
        // Arm 1: fluid in the target refuses on
        // otherwise legal soil and stalk support.
        for below in ["dirt", "bamboo_sapling"] {
            assert_eq!(
                bamboo_player_placed_cell(
                    (3, 64, -2), 1, true,
                    below, &[], "air", &[]),
                None, "below {below}");
        }
        // Faces outside the Bedrock 0..=5 range
        // refuse instead of placing.
        for face in [-1, 6, i64::MIN, i64::MAX] {
            assert_eq!(
                placed(face, "dirt", &[], "air", &[]),
                None, "face {face}");
        }
    }

    #[test]
    fn unparseable_bamboo_neighbour_fails_closed() {
        // Missing, bogus and mistyped states on the
        // stalk below refuse: no defaulted thin
        // stalk over a corrupt segment.
        let good = stalk_states("no_leaves", "thick", 0);
        let mut bogus = good.clone();
        bogus[2].1 = StateValue::Str("wide".into());
        let mut mistyped = good.clone();
        mistyped[2].1 = StateValue::Int(1);
        let mut bad_stage = good.clone();
        bad_stage[0].1 = StateValue::Int(2);
        for states in [&good[..2], &bogus[..],
                       &mistyped[..], &bad_stage[..]] {
            assert_eq!(
                placed(1, "bamboo", states, "air", &[]),
                None, "states {states:?}");
            // Same above soil (arm 5 inheritance).
            assert_eq!(
                placed(1, "dirt", &[],
                       "bamboo", states),
                None, "above states {states:?}");
            // And above a sapling/stalk, where the
            // arm taken would not read it: corrupt
            // input still refuses (see fn doc).
            assert_eq!(
                placed(1, "bamboo_sapling", &[],
                       "bamboo", states),
                None, "sapling states {states:?}");
            assert_eq!(
                placed(1, "bamboo", &good,
                       "bamboo", states),
                None, "stalk states {states:?}");
        }
        // A non-bamboo above cell's states are not
        // parsed at all: sapling creation proceeds.
        assert_eq!(
            placed(1, "dirt", &[], "stone", &bogus),
            Some(sapling()));
    }

    #[test]
    fn thickness_inheritance_below_above_sapling_above_not_source(
    ) {
        // Below beats above, full factorial: every
        // below thickness x above thickness places
        // the BELOW thickness; leaf size and stage
        // of either neighbour never carry.
        for (below_t, below_thick) in
            [("thin", false), ("thick", true)]
        {
            for (above_t, _) in
                [("thin", false), ("thick", true)]
            {
                let below = stalk_states(
                    "large_leaves", below_t, 1);
                let above = stalk_states(
                    "small_leaves", above_t, 1);
                assert_eq!(
                    placed(1, "minecraft:bamboo", &below,
                           "minecraft:bamboo", &above),
                    Some(default_stalk(below_thick)),
                    "below {below_t} above {above_t}");
            }
        }
        // Above is a source only over soil (arm 5),
        // both ways, prefixed spellings included.
        for (above_t, thick) in
            [("thin", false), ("thick", true)]
        {
            let above = stalk_states(
                "large_leaves", above_t, 1);
            for soil in ["dirt", "minecraft:grass_block",
                         "minecraft:dirt_with_roots"] {
                assert_eq!(
                    placed(2, soil, &[],
                           "minecraft:bamboo", &above),
                    Some(default_stalk(thick)),
                    "soil {soil} above {above_t}");
            }
        }
        // A sapling above is NOT a source: over soil
        // it still creates a sapling (arm 6), never a
        // stalk -- bare/prefixed, with no states, and
        // with thick (or bogus) stalk states riding
        // on the sapling cell, which are never read.
        let thick_states =
            stalk_states("large_leaves", "thick", 1);
        let bogus_states = vec![(
            "bamboo_stalk_thickness".to_string(),
            StateValue::Str("wide".into()))];
        for soil in ["dirt", "minecraft:podzol",
                     "minecraft:dirt_with_roots"] {
            for sapling_above in
                ["bamboo_sapling",
                 "minecraft:bamboo_sapling"]
            {
                for states in
                    [&[][..], &thick_states[..],
                     &bogus_states[..]]
                {
                    assert_eq!(
                        placed(1, soil, &[],
                               sapling_above, states),
                        Some(sapling()),
                        "soil {soil} above \
                         {sapling_above} {states:?}");
                }
            }
        }
        // Sapling above cannot override a stalk
        // below either way, nor thicken the thin
        // default over a sapling below.
        for (below_t, thick) in
            [("thin", false), ("thick", true)]
        {
            let below = stalk_states(
                "no_leaves", below_t, 0);
            assert_eq!(
                placed(1, "bamboo", &below,
                       "minecraft:bamboo_sapling",
                       &thick_states),
                Some(default_stalk(thick)),
                "below {below_t} sapling above");
        }
        assert_eq!(
            placed(1, "minecraft:bamboo_sapling", &[],
                   "minecraft:bamboo_sapling",
                   &thick_states),
            Some(default_stalk(false)));
    }

    #[test]
    fn fluid_then_support_precede_thickness() {
        // Refusal order pinned against Horizon
        // place.rs BambooStalk: (1) target fluid,
        // (2) support below, only then thickness
        // inheritance (below stalk before above).
        // Every refused case is paired with the dry/
        // supported control proving the same setup
        // would otherwise inherit thick.
        let thick = stalk_states("large_leaves", "thick", 1);
        let thin = stalk_states("small_leaves", "thin", 1);
        let wet = |face, below, bs, above, ab| {
            bamboo_player_placed_cell(
                (3, 64, -2), face, true,
                below, bs, above, ab)
        };
        // (1) Fluid refuses on every face even over
        // a thick stalk (arm 4) ...
        for face in 0..=5 {
            assert_eq!(
                wet(face, "bamboo", &thick, "air", &[]),
                None, "wet face {face}");
            assert_eq!(
                placed(face, "bamboo", &thick,
                       "air", &[]),
                Some(default_stalk(true)),
                "dry face {face}");
        }
        // ... over soil under a thick stalk (arm 5),
        // over a sapling under a thick stalk (arm 3),
        // and combined with unsupported support, an
        // unparseable neighbour, or a bad face: the
        // fluid refusal never lets inheritance run.
        assert_eq!(
            wet(1, "dirt", &[], "bamboo", &thick), None);
        assert_eq!(
            placed(1, "dirt", &[], "bamboo", &thick),
            Some(default_stalk(true)));
        assert_eq!(
            wet(1, "bamboo_sapling", &[],
                "bamboo", &thick),
            None);
        assert_eq!(
            wet(1, "stone", &[], "bamboo", &thick),
            None);
        assert_eq!(
            wet(1, "bamboo", &thick[..2], "air", &[]),
            None);
        assert_eq!(wet(6, "dirt", &[], "air", &[]), None);
        // (2) Dry but unsupported below refuses even
        // with a thick stalk above to inherit from,
        // and thick states riding on the unsupported
        // cell itself are never read as a stalk.
        for below in ["stone", "air", "water",
                      "farmland"] {
            assert_eq!(
                placed(1, below, &thick,
                       "bamboo", &thick),
                None, "below {below}");
        }
        // Inheritance precedence: below stalk (arm 4)
        // beats above stalk (arm 5) both ways; leaf
        // size/stage of either neighbour never carry.
        assert_eq!(
            placed(1, "bamboo", &thin, "bamboo", &thick),
            Some(default_stalk(false)));
        assert_eq!(
            placed(1, "bamboo", &thick, "bamboo", &thin),
            Some(default_stalk(true)));
        // A sapling ABOVE is not an inheritance
        // source: soil below still creates a sapling
        // (arm 6), it does not place a stalk.
        assert_eq!(
            placed(1, "dirt", &[],
                   "minecraft:bamboo_sapling", &[]),
            Some(sapling()));
    }

    #[test]
    fn sapling_below_converts_after_placement() {
        // Chain the integrator doc prescribes: place
        // on a sapling (arm 3), write the cell, then
        // fire the neighbour update on the sapling
        // below. The conversion flag is derived from
        // the placed cell itself, never assumed, and
        // the sapling converts in place at its own
        // position to the default thin stalk.
        let sapling_pos = (3, 63, -2);
        let converted = BambooStalkSegment {
            leaf_size: BambooLeafSize::NoLeaves,
            thick: false,
            stage: 0,
        }
        .cell(sapling_pos);
        for below in
            ["bamboo_sapling", "minecraft:bamboo_sapling"]
        {
            let cell = placed(1, below, &[], "air", &[])
                .expect("stalk places on sapling");
            assert_eq!(cell, default_stalk(false));
            assert_eq!(
                bamboo_sapling_neighbor_update(
                    sapling_pos, true,
                    cell.name == "minecraft:bamboo"),
                BambooSaplingNeighborUpdate::Convert(
                    converted.clone()),
                "below {below}");
        }
        // Exact converted spelling at the sapling
        // cell, one below the placed stalk.
        assert_eq!(converted.pos, sapling_pos);
        assert_eq!(converted.name, "minecraft:bamboo");
        assert_eq!(converted.bedrock_states, vec![
            ("age_bit".to_string(), StateValue::Int(0)),
            ("bamboo_leaf_size".to_string(),
             StateValue::Str("no_leaves".into())),
            ("bamboo_stalk_thickness".to_string(),
             StateValue::Str("thin".into())),
        ]);
        // A refused placement writes no bamboo above
        // the sapling, so the same neighbour update
        // leaves a surviving sapling unchanged: no
        // conversion without the placed stalk.
        let refused = bamboo_player_placed_cell(
            (3, 64, -2), 1, true,
            "bamboo_sapling", &[], "air", &[]);
        assert_eq!(refused, None);
        assert_eq!(
            bamboo_sapling_neighbor_update(
                sapling_pos, true,
                refused.as_ref().is_some_and(
                    |cell| cell.name
                        == "minecraft:bamboo")),
            BambooSaplingNeighborUpdate::Unchanged);
        // Survival precedence survives the chain:
        // placement never judges the sapling's own
        // support, so an unsupported sapling pops
        // even with the just-placed stalk above it.
        let cell = placed(1, "bamboo_sapling", &[],
                          "air", &[])
            .expect("stalk places on sapling");
        assert_eq!(
            bamboo_sapling_neighbor_update(
                sapling_pos, false,
                cell.name == "minecraft:bamboo"),
            BambooSaplingNeighborUpdate::PopToAir);
    }

    #[test]
    fn fluid_face_support_order_exhaustive_neighbours() {
        // Full neighbour matrix, expected value derived
        // from the documented Horizon order alone:
        // fluid, then face validity, then support,
        // then fail-closed neighbour parsing, then
        // thickness (sapling-below thin default, else
        // stalk below, else -- soil only -- stalk
        // above, else sapling creation). A sapling or
        // non-bamboo above is never a thickness source,
        // whatever states ride on it; neighbour leaf
        // size/stage never carry (default_stalk pins
        // no_leaves + stage 0 in every stalk outcome).
        #[derive(Clone, Copy, PartialEq)]
        enum Below { Soil, Sapling, Thin, Thick,
                     Unsupported, Corrupt }
        #[derive(Clone, Copy, PartialEq)]
        enum Above { Air, Stone, Sapling, Thin, Thick,
                     Corrupt }
        let thick = stalk_states("large_leaves", "thick", 1);
        let thin = stalk_states("small_leaves", "thin", 1);
        let mut corrupt = thick.clone();
        corrupt[2].1 = StateValue::Str("wide".into());
        let belows: [(&str, &str, &[(String, StateValue)],
                      Below); 6] = [
            ("soil", "minecraft:dirt", &[], Below::Soil),
            ("sapling", "minecraft:bamboo_sapling", &[],
             Below::Sapling),
            ("thin", "minecraft:bamboo", &thin, Below::Thin),
            ("thick", "bamboo", &thick, Below::Thick),
            // Thick states on unsupported support are
            // never read as a stalk below.
            ("stone", "minecraft:stone", &thick,
             Below::Unsupported),
            ("corrupt", "minecraft:bamboo", &corrupt,
             Below::Corrupt),
        ];
        let aboves: [(&str, &str, &[(String, StateValue)],
                      Above); 6] = [
            ("air", "minecraft:air", &[], Above::Air),
            ("stone", "stone", &thick, Above::Stone),
            ("sapling", "minecraft:bamboo_sapling", &thick,
             Above::Sapling),
            ("thin", "bamboo", &thin, Above::Thin),
            ("thick", "minecraft:bamboo", &thick,
             Above::Thick),
            ("corrupt", "minecraft:bamboo", &corrupt,
             Above::Corrupt),
        ];
        let mut cases = 0usize;
        for fluid in [false, true] {
            for face in [-1, 0, 1, 2, 3, 4, 5, 6] {
                for (bl, bn, bs, below) in belows {
                    for (al, an, as_, above) in aboves {
                        // Order: fluid and bad face refuse
                        // before support; unsupported or
                        // corrupt below refuses before any
                        // inheritance; a corrupt stalk
                        // above fails closed even where
                        // the arm taken would not read it.
                        let want = if fluid
                            || !(0..=5).contains(&face)
                            || matches!(below,
                                Below::Unsupported
                                | Below::Corrupt)
                            || above == Above::Corrupt
                        {
                            None
                        } else {
                            match below {
                                Below::Sapling =>
                                    Some(default_stalk(false)),
                                Below::Thin =>
                                    Some(default_stalk(false)),
                                Below::Thick =>
                                    Some(default_stalk(true)),
                                Below::Soil => match above {
                                    Above::Thin =>
                                        Some(default_stalk(false)),
                                    Above::Thick =>
                                        Some(default_stalk(true)),
                                    _ => Some(sapling()),
                                },
                                Below::Unsupported
                                | Below::Corrupt =>
                                    unreachable!(),
                            }
                        };
                        assert_eq!(
                            bamboo_player_placed_cell(
                                (3, 64, -2), face, fluid,
                                bn, bs, an, as_),
                            want,
                            "fluid {fluid} face {face} \
                             below {bl} above {al}");
                        cases += 1;
                    }
                }
            }
        }
        // 2 fluid x 8 faces x 6 below x 6 above: pin
        // the matrix size so a dropped arm cannot
        // silently shrink the exhaustiveness.
        assert_eq!(cases, 576);
        // Every canonical soil (plus the Bedrock
        // rooted-dirt alias) behaves as Below::Soil
        // for every face and above-source kind, bare
        // and prefixed: stalk above lends thickness,
        // sapling/air above create a sapling.
        for soil in SOILS.iter().copied()
            .chain(["dirt_with_roots"])
        {
            for name in [soil.to_string(),
                         format!("minecraft:{soil}")] {
                for face in 0..=5 {
                    for (an, as_, want) in [
                        ("air", &[][..], sapling()),
                        ("minecraft:bamboo_sapling",
                         &thick[..], sapling()),
                        ("minecraft:bamboo", &thin[..],
                         default_stalk(false)),
                        ("bamboo", &thick[..],
                         default_stalk(true)),
                    ] {
                        assert_eq!(
                            placed(face, &name, &[],
                                   an, as_),
                            Some(want),
                            "soil {name} face {face} \
                             above {an}");
                    }
                }
            }
        }
    }

    #[test]
    fn placement_unknown_state_key_fails_closed() {
        // An unknown extra state key on a bamboo
        // neighbour is corrupt input, never an
        // ignorable decoration: placement refuses
        // instead of inheriting thickness from the
        // otherwise-valid stalk. Near-miss spellings
        // of the three real keys (plural, cased,
        // padded, prefixed), bare aliases and the
        // empty key all count as unknown, whatever
        // value they carry and wherever they sit in
        // the state list -- below (arm 4), above soil
        // (arm 5), and above a sapling/stalk where
        // the arm taken would not read the above
        // cell at all. Controls first: the same
        // neighbours without the extra key place.
        let thick = stalk_states("large_leaves", "thick", 1);
        let thin = stalk_states("small_leaves", "thin", 1);
        assert_eq!(
            placed(1, "minecraft:bamboo", &thick,
                   "air", &[]),
            Some(default_stalk(true)));
        assert_eq!(
            placed(1, "dirt", &[],
                   "minecraft:bamboo", &thick),
            Some(default_stalk(true)));
        assert_eq!(
            placed(1, "bamboo_sapling", &[],
                   "minecraft:bamboo", &thick),
            Some(default_stalk(false)));
        assert_eq!(
            placed(1, "bamboo", &thin,
                   "minecraft:bamboo", &thick),
            Some(default_stalk(false)));
        let unknown_keys = [
            "unknown_state", "", "age_bits", "Age_bit",
            " age_bit", "age_bit ", "minecraft:age_bit",
            "bamboo_leaf_sizes",
            "bamboo_stalk_thicknesses",
            "Bamboo_Stalk_Thickness", "thickness",
            "leaf_size", "stage",
        ];
        let unknown_values = [
            StateValue::Int(0),
            StateValue::Int(1),
            StateValue::Str("thick".into()),
            StateValue::Str(String::new()),
        ];
        let mut cases = 0usize;
        for key in unknown_keys {
            // The unknown key alone on a stalk (the
            // three real keys missing too) refuses in
            // either neighbour slot.
            let sole = vec![(
                key.to_string(), StateValue::Int(0))];
            assert_eq!(
                placed(1, "bamboo", &sole, "air", &[]),
                None, "sole unknown below {key:?}");
            assert_eq!(
                placed(1, "dirt", &[], "bamboo", &sole),
                None, "sole unknown above {key:?}");
            for value in &unknown_values {
                for at in 0..=thick.len() {
                    let mut corrupt = thick.clone();
                    corrupt.insert(
                        at, (key.to_string(), value.clone()));
                    for (below, bs, above, ab) in [
                        ("minecraft:bamboo", &corrupt[..],
                         "air", &[][..]),
                        ("dirt", &[][..],
                         "minecraft:bamboo", &corrupt[..]),
                        ("bamboo_sapling", &[][..],
                         "minecraft:bamboo", &corrupt[..]),
                        ("bamboo", &thin[..],
                         "minecraft:bamboo", &corrupt[..]),
                        ("minecraft:bamboo", &corrupt[..],
                         "minecraft:bamboo", &corrupt[..]),
                    ] {
                        assert_eq!(
                            placed(1, below, bs, above, ab),
                            None,
                            "unknown key {key:?} value                              {value:?} at {at} below                              {below} above {above}");
                        cases += 1;
                    }
                }
            }
        }
        // 13 keys x 4 values x 4 positions x 5 slots:
        // pin the matrix so it cannot silently shrink.
        assert_eq!(cases, 13 * 4 * 4 * 5);
        // Every clicked face refuses too, below and
        // above: the face never rescues a corrupt
        // neighbour.
        let mut corrupt = thick.clone();
        corrupt.push((
            "unknown_state".into(), StateValue::Int(0)));
        for face in 0..=5 {
            assert_eq!(
                placed(face, "bamboo", &corrupt,
                       "air", &[]),
                None, "unknown below face {face}");
            assert_eq!(
                placed(face, "dirt", &[],
                       "bamboo", &corrupt),
                None, "unknown above face {face}");
        }
        // The same unknown-bearing states riding on a
        // NON-stalk cell are never parsed: soil still
        // creates a sapling and a sapling above is
        // still not a thickness source. The gate is
        // the stalk parse, not a global state ban.
        assert_eq!(
            placed(1, "dirt", &corrupt, "air", &[]),
            Some(sapling()));
        assert_eq!(
            placed(1, "dirt", &[],
                   "minecraft:bamboo_sapling", &corrupt),
            Some(sapling()));
    }

    #[test]
    fn thickness_inheritance_factorial_state_order_and_chain(
    ) {
        // Inheritance pin beyond the fixed leaf/stage
        // combos above: thickness alone is inherited,
        // for EVERY source leaf size x stage, in
        // EVERY neighbour state-list order, from
        // either source slot -- stalk below (arm 4,
        // against an opposite-thickness stalk above)
        // and stalk above soil (arm 5) -- bare and
        // prefixed. A parser keyed on state position,
        // or leaf/stage leaking into the thickness
        // decision (thin+stage-1 thickening, or
        // thick+stage-0 thinning), fails here while
        // passing the fixed-combo pins. The placed
        // cell is always the exact default segment
        // (no_leaves, stage 0) carrying only the
        // inherited thickness, and the neighbour
        // state list is never mutated.
        let mut cases = 0usize;
        for (thickness, thick) in
            [("thin", false), ("thick", true)]
        {
            for leaf in ["no_leaves", "small_leaves",
                         "large_leaves"]
            {
                for stage in [0, 1] {
                    let base =
                        stalk_states(leaf, thickness, stage);
                    for order in
                        [[0, 1, 2], [0, 2, 1], [1, 0, 2],
                         [1, 2, 0], [2, 0, 1], [2, 1, 0]]
                    {
                        let states: Vec<_> = order
                            .iter()
                            .map(|&i| base[i].clone())
                            .collect();
                        let before = states.clone();
                        let opposite = stalk_states(
                            "large_leaves",
                            if thick { "thin" }
                            else { "thick" },
                            1 - stage);
                        for name in
                            ["bamboo", "minecraft:bamboo"]
                        {
                            assert_eq!(
                                placed(1, name, &states,
                                       "minecraft:bamboo",
                                       &opposite),
                                Some(default_stalk(thick)),
                                "below {name} {thickness} \
                                 {leaf} stage {stage} \
                                 order {order:?}");
                            assert_eq!(
                                placed(2, "dirt", &[],
                                       name, &states),
                                Some(default_stalk(thick)),
                                "above {name} {thickness} \
                                 {leaf} stage {stage} \
                                 order {order:?}");
                            cases += 2;
                        }
                        assert_eq!(states, before,
                            "neighbour states mutated");
                    }
                }
            }
        }
        // 2 thickness x 3 leaf x 2 stage x 6 orders
        // x 2 spellings x 2 source slots.
        assert_eq!(cases, 2 * 3 * 2 * 6 * 2 * 2);
        // Chained placement: each placed cell must
        // itself be readable as the next thickness
        // source, so thickness propagates unchanged
        // up a player-built column (arm 4 repeated)
        // and down a gap-fill column (arm 5
        // repeated), resetting leaf/stage at every
        // generation. A placed spelling the parser
        // could not re-read, or one that drifted
        // thickness after one hop, fails here.
        for (thickness, thick) in
            [("thin", false), ("thick", true)]
        {
            let want_at = |pos| {
                BambooStalkSegment {
                    leaf_size: BambooLeafSize::NoLeaves,
                    thick,
                    stage: 0,
                }
                .cell(pos)
            };
            let mut below_name = "minecraft:bamboo";
            let mut below_states = stalk_states(
                "large_leaves", thickness, 1);
            for generation in 1..=8i32 {
                let pos = (3, 64 + generation, -2);
                let cell = bamboo_player_placed_cell(
                    pos, 1, false,
                    below_name, &below_states,
                    "air", &[])
                    .expect("chain places upward");
                assert_eq!(cell, want_at(pos),
                    "up {thickness} gen {generation}");
                assert_eq!(
                    BambooStalkSegment::from_bedrock_states(
                        &cell.bedrock_states),
                    Some(BambooStalkSegment {
                        leaf_size:
                            BambooLeafSize::NoLeaves,
                        thick,
                        stage: 0,
                    }),
                    "placed cell re-reads {thickness}");
                below_name = cell.name;
                below_states = cell.bedrock_states;
            }
            let mut above_states = stalk_states(
                "large_leaves", thickness, 1);
            for generation in 1..=8i32 {
                let pos = (3, 64 - generation, -2);
                let cell = bamboo_player_placed_cell(
                    pos, 1, false,
                    "dirt", &[],
                    "minecraft:bamboo", &above_states)
                    .expect("chain places downward");
                assert_eq!(cell, want_at(pos),
                    "down {thickness} gen {generation}");
                above_states = cell.bedrock_states;
            }
        }
        // A sapling below breaks a thick chain: the
        // stalk placed on it is thin (arm 3) even
        // under a thick stalk above, and every
        // segment chained on that placed cell stays
        // thin -- thickness never resurrects.
        let thick_above =
            stalk_states("large_leaves", "thick", 1);
        let first = placed(
            1, "minecraft:bamboo_sapling", &[],
            "minecraft:bamboo", &thick_above)
            .expect("stalk places on sapling");
        assert_eq!(first, default_stalk(false));
        let mut below_name = first.name;
        let mut below_states = first.bedrock_states;
        for generation in 1..=4i32 {
            let pos = (3, 64 + generation, -2);
            let cell = bamboo_player_placed_cell(
                pos, 1, false,
                below_name, &below_states, "air", &[])
                .expect("thin chain places");
            assert_eq!(
                cell,
                BambooStalkSegment {
                    leaf_size: BambooLeafSize::NoLeaves,
                    thick: false,
                    stage: 0,
                }
                .cell(pos),
                "sapling-broken chain gen {generation}");
            below_name = cell.name;
            below_states = cell.bedrock_states;
        }
    }

    #[test]
    fn fluid_face_support_thickness_neighbour_leaks_extremes() {
        // Order pins the exhaustive matrix cannot show:
        // (a) states riding on a NON-stalk neighbour are
        // never parsed and never leak thickness -- soil
        // or sapling below carrying valid-thick or bogus
        // stalk states still follows its own arm, and a
        // sapling/stone above carrying them is still not
        // a thickness source; (b) extreme faces refuse
        // across every fluid/support/thickness combo;
        // (c) every corrupt-stalk variant (missing,
        // duplicated, extra key, mistyped, bad stage)
        // fails closed below AND above, even where the
        // arm taken would not read it, while the same
        // variant riding on a non-stalk cell is ignored.
        // Fluid/bad-face refusals are total: no support
        // or thickness combination rescues them.
        let thick = stalk_states("large_leaves", "thick", 1);
        let thin = stalk_states("small_leaves", "thin", 1);
        let bogus = vec![(
            "bamboo_stalk_thickness".to_string(),
            StateValue::Str("wide".into()))];
        for riding in [&[][..], &thick[..], &bogus[..]] {
            for face in 0..=5 {
                // Soil below + riding states: arm 5/6
                // decided by the cell ABOVE alone.
                assert_eq!(
                    placed(face, "dirt", riding,
                           "bamboo", &thick),
                    Some(default_stalk(true)),
                    "soil riding {riding:?} face {face}");
                assert_eq!(
                    placed(face, "dirt", riding,
                           "air", &[]),
                    Some(sapling()),
                    "soil riding {riding:?} face {face}");
                // Sapling below + riding states: thin
                // default (arm 3), never thickened.
                assert_eq!(
                    placed(face, "bamboo_sapling", riding,
                           "bamboo", &thick),
                    Some(default_stalk(false)),
                    "sapling riding {riding:?} face {face}");
                // Non-stalk above + riding states over
                // soil: sapling creation, not a stalk.
                for above in ["bamboo_sapling", "stone"] {
                    assert_eq!(
                        placed(face, "dirt", &[],
                               above, riding),
                        Some(sapling()),
                        "above {above} riding {riding:?}");
                }
                // Fluid refuses every one of these
                // otherwise-legal placements.
                assert_eq!(
                    bamboo_player_placed_cell(
                        (3, 64, -2), face, true,
                        "dirt", riding, "bamboo", &thick),
                    None, "wet face {face}");
            }
        }
        // Extreme/invalid faces: total refusal over
        // fluid x support x thickness neighbours.
        let mut cases = 0usize;
        for face in [i64::MIN, -2, -1, 6, 7, i64::MAX] {
            for fluid in [false, true] {
                for (below, bs) in [
                    ("dirt", &[][..]),
                    ("bamboo_sapling", &[][..]),
                    ("bamboo", &thin[..]),
                    ("bamboo", &thick[..]),
                    ("stone", &thick[..]),
                ] {
                    for (above, ab) in [
                        ("air", &[][..]),
                        ("bamboo", &thick[..]),
                        ("bamboo_sapling", &thick[..]),
                    ] {
                        assert_eq!(
                            bamboo_player_placed_cell(
                                (3, 64, -2), face, fluid,
                                below, bs, above, ab),
                            None,
                            "face {face} fluid {fluid} \
                             below {below} above {above}");
                        cases += 1;
                    }
                }
            }
        }
        assert_eq!(cases, 6 * 2 * 5 * 3);
        // Corrupt stalk variants fail closed in either
        // neighbour slot; ignored on non-stalk cells.
        let mut duplicate = thick.clone();
        duplicate.push((
            "bamboo_stalk_thickness".into(),
            StateValue::Str("thick".into())));
        let mut extra = thick.clone();
        extra.push(("unknown_state".into(),
                    StateValue::Int(0)));
        let mut mistyped_leaf = thick.clone();
        mistyped_leaf[1].1 = StateValue::Int(1);
        let mut bad_stage = thick.clone();
        bad_stage[0].1 = StateValue::Int(-1);
        let variants: Vec<&[(String, StateValue)]> = vec![
            &thick[..2], &duplicate, &extra,
            &mistyped_leaf, &bad_stage, &bogus,
        ];
        for v in variants {
            // Below: no defaulted thickness.
            assert_eq!(
                placed(1, "bamboo", v, "air", &[]),
                None, "corrupt below {v:?}");
            // Above soil (arm 5), above sapling (arm 3
            // would not read it) and above a valid
            // thick stalk (arm 4): still refused.
            assert_eq!(
                placed(1, "dirt", &[], "bamboo", v),
                None, "corrupt above soil {v:?}");
            assert_eq!(
                placed(1, "bamboo_sapling", &[],
                       "bamboo", v),
                None, "corrupt above sapling {v:?}");
            assert_eq!(
                placed(1, "bamboo", &thick, "bamboo", v),
                None, "corrupt above stalk {v:?}");
            // Same bytes on non-stalk cells: ignored,
            // thickness comes only from the real stalk
            // neighbour (or sapling creation).
            assert_eq!(
                placed(1, "dirt", v, "bamboo", &thick),
                Some(default_stalk(true)),
                "variant on soil {v:?}");
            assert_eq!(
                placed(1, "dirt", &[],
                       "bamboo_sapling", v),
                Some(sapling()),
                "variant on sapling above {v:?}");
        }
    }
}

/// Invalid-stage fail-close pins for both growth
/// helpers: `from_bedrock_states` admits only stage
/// 0/1, but the segment fields are crate-visible,
/// so a directly constructed segment could carry
/// stage -1/2/... into crown demotion, which
/// preserves stage verbatim -- stamping an invalid
/// `age_bit`. Both helpers must refuse the whole
/// stalk, wherever the corrupt segment sits, with
/// no probe and no RNG draw (bone meal not spent,
/// random-tick roll not consumed).
#[cfg(all(test, feature = "g1-tests"))]
mod bamboo_invalid_stage_tests {
    use super::*;
    use std::cell::Cell;

    fn seg(stage: i64) -> BambooStalkSegment {
        BambooStalkSegment {
            leaf_size: BambooLeafSize::LargeLeaves,
            thick: true,
            stage,
        }
    }

    #[test]
    fn invalid_stage_anywhere_fails_closed_no_rng() {
        // Corrupt segment at bottom (demoted to
        // none), middle (demoted to small), top,
        // and below the crown in a taller stalk
        // (never rewritten -- still refused, as the
        // caller's parse of any segment would be).
        for bad_stage in [-1, 2, i64::MIN, i64::MAX] {
            for at in 0..4 {
                let mut stalk = [seg(0), seg(0), seg(0), seg(0)];
                stalk[at] = seg(bad_stage);
                let probes = Cell::new(0);
                assert_eq!(
                    bamboo_stalk_bonemeal(
                        (8, 64, 8), &stalk, (-64, 320),
                        |_| {
                            probes.set(probes.get() + 1);
                            true
                        },
                        || panic!("count drawn, bad stage"),
                        || panic!("float drawn, bad stage")),
                    None,
                    "bonemeal stage {bad_stage} at {at}");
                assert_eq!(probes.get(), 0,
                           "bonemeal stage {bad_stage} at {at}");
                let rolls = Cell::new(0);
                assert_eq!(
                    bamboo_random_tick_growth(
                        (8, 64, 8), &stalk, true, 15,
                        || { rolls.set(rolls.get() + 1); 0 },
                        || panic!("float drawn, bad stage")),
                    None,
                    "random tick stage {bad_stage} at {at}");
                assert_eq!(rolls.get(), 0,
                           "random tick stage {bad_stage} at {at}");
            }
        }
        // Valid stages 0/1 below a stage-0 top still
        // grow in both helpers (no blanket refusal):
        // demotion preserves the stage-1 segments.
        let stalk = [seg(1), seg(1), seg(0)];
        assert!(bamboo_stalk_bonemeal(
            (8, 64, 8), &stalk, (-64, 320),
            |_| true, || 0,
            || panic!("float drawn below height 11"))
            .is_some());
        assert!(bamboo_random_tick_growth(
            (8, 64, 8), &stalk, true, 15, || 0,
            || panic!("float drawn below height 11"))
            .is_some());
    }
}
