//! Feature placement: Horizon bodies behind a Bedrock-shaped
//! pure-cell API, plus the local audit/fix pass. Nothing here
//! stamps a chunk; attempt counts, biome gates and density stay
//! the caller's (several local/BDS-unverified, per-entry docs).
//! Mounted/called is NOT phone-verified, vanilla-identical or
//! BDS parity; compile + supervisor + EXBY phone test gate any
//! complete/vanilla claim. Bedrock generation is closed-source:
//! tables follow documented Java/Bedrock-shared data and observed
//! Bedrock behaviour, not byte-for-byte Mojang code. Horizon is
//! Java-shaped (FeatureWorld/BlockStateId vs Bedrock runtime
//! hashes), so bodies are harmonised, not verbatim transplants.
//!
//! LIVE in generation (production caller outside this file):
//! `ore_blob_cells`, `scattered_ore_cells`,
//! `ore_air_exposure_keep`, `valid_tree_pos`,
//! `fallen_tree_cells_sampled` (adapted, live), `fix_chunk`,
//! `LegacyRandom`, placed-feature placement
//! (`horizon_placement_positions` + modifier builders, worldgen
//! `placed_positions`), and the configured dispatcher
//! `horizon_configured_feature_cells{,_in}` (dimensions nether
//! fungus uses `_in`; live48 tree/vegetation/disk/block-pile/
//! vines/dripstone/root-system/block-column/projected delegate
//! to it; `_with`/`_with_effects`/`_in_with_effects` live only
//! as internal delegates). Carving mask is live but worldgen
//! names `live48::cave::horizon_carving_mask` directly; this
//! file's re-export is not the production path.
//! LIVE presets (direct worldgen/dimensions caller):
//! `horizon_bamboo_cells` (caller supplies `surface_y`),
//! `bedrock_melon_pile_cells`, `horizon_huge_mushroom_cells`,
//! `horizon_coral_cells`, `horizon_tree_stamp_cells` (preset
//! JSON via `horizon_tree_feature_json`, also live48 root-system
//! azalea), gated disk bundles
//! `horizon_underwater_disk_placement_on` /
//! `horizon_mangrove_disk_placement_on` (worldgen stamps
//! outcome + queues postprocessing marks bounds-filtered
//! via `stamp_disk_placement`), cave trio `horizon_lake_cells` /
//! `horizon_monster_room_cells` / `horizon_amethyst_geode_cells`,
//! `horizon_sculk_patch_cells_with_effects`,
//! `horizon_glowstone_cluster_cells_in`,
//! `horizon_chorus_cells_in` (End bounds), and
//! `horizon_replace_blob_cells_in` (nether, via live48).
//! LIVE via decoration attempts worldgen calls:
//! `decoration_moss_patch_attempts`,
//! `decoration_multiface_attempts`,
//! `decoration_hay_pile_attempt`,
//! `decoration_rooted_azalea_attempts` (cave-vegetation stream,
//! stampable-gated), `decoration_vines_attempts` (lush-cave row
//! only; jungle row omitted, conflicting y/fixup semantics).
//! Snow has no entry here: structures' village route calls
//! live48 `horizon_snow_pile_cells_gated`.
//!
//! CALLER-READY, not live however complete the Horizon body:
//! plain disk bundle/effects entries
//! (`horizon_disk_placement_on`,
//! `horizon_disk_cells_on_with_effects`, test-only;
//! generation runs the gated bundles above, marks queued)
//! + gate/overlay re-exports (worldgen names live48 disk's
//! gates/overlays directly, not these re-exports),
//! `horizon_large_ore_vein_rules` (needs worldgen surface splice
//! + live48 material_stage vein names),
//! `decoration_spring_attempts` /
//! `decoration_spring_boundary_attempts` (spring is live via
//! worldgen calling live48 `place_spring_boundary` directly,
//! water only, lava unwired; `SPRING_LEGACY_RULE_*` deliberately
//! unmapped, engine-internal attempt data not in-repo),
//! `horizon_placed_feature_cells{,_with_effects,_in,
//! _in_with_effects}`, `horizon_tree_cells`,
//! `horizon_fallen_tree_cells`, and plain convenience forms
//! whose `_on`/`_faces`/`_in`/`_with_effects` sibling is live:
//! `horizon_moss_patch_cells`, `horizon_multiface_cells`,
//! `horizon_disk_cells`, `horizon_sculk_patch_cells`,
//! `horizon_glowstone_cluster_cells`, `horizon_chorus_cells`,
//! `horizon_replace_blob_cells`.
//!
//! Guards (all before any RNG draw / block read, in-bounds
//! cells/RNG unchanged): configured/placed cores and direct
//! presets (ore/scattered/replace-blob/bamboo/fallen) reject
//! inverted, i32-extreme or overspan (>4096) dimension bounds
//! and origins within 4096 of an i32 extreme (Horizon walks do
//! unchecked `origin +- reach`); `Vec`-returning entries answer
//! empty, placement entries return `PlacementPositionsError`
//! (`InvalidOrigin`/`InvalidModifier`, never Horizon's
//! `WorkLimit`). Modifier trees are validated whole against
//! Horizon's decode bounds plus decode gaps (`Fixed` positions,
//! `i32::MIN` predicate offset, negative plateau/inner,
//! non-finite clamped-normal, inverted absolute anchors);
//! relative anchors and context-returned heights stay the
//! caller's contract. `LegacyRandom` provider helpers panic on
//! invalid bounds (Java-throws surface). `audit_names` /
//! `audit_chunk` cap `top_y` at the overworld column top
//! (`MIN_Y + 383`); `fix_chunk` inherits it. Fallen-tree sampled
//! length outside 0..=16 is rejected (direction+length draws
//! already spent, gap draw not).
//!
//! Adapter notes: ore/scattered/replace-blob run Horizon's own
//! `place` against a four-state synthetic registry (air/stone/
//! cave_air/void_air); caller filters by real target block and
//! rolls `ore_air_exposure_keep` per cell. The vegetation
//! palette binds Java property sets + Bedrock aliases
//! (`veg_state_id`); worldgen's local clay-pool/dripleaf/
//! cave-vine/spore-blossom puts are still local — unblocking
//! the palette did not wire them. Dispatcher records
//! `schedule_block_tick`/`schedule_fluid_tick`/
//! `mark_postprocessing` and cave spawner/loot assignments
//! (`HorizonFeatureSideEffects`, last-wins merge, never
//! overwrite); plain entries discard ticks/marks explicitly and
//! error on recorded spawner/loot. `glowstone_blob` rewrites to
//! Horizon's `random_neighbor_spread` with the empty-above-origin
//! guard restored; nested forms error. Glowstone y draw is
//! mirrored vs old Java `-nextInt(12)` (same range/distribution/
//! draw count, not per-draw identical). Audit rules are generous
//! where name-only checks cannot read facing/state, so legit
//! generated instances should pass; Bedrock spellings sit beside
//! Java ones. Local duplicates Horizon replaces are deleted
//! (leaf-distance, tree decorators, block-blob, bamboo/moss/
//! mushroom/multiface/coral JSON, snow/bamboo-column attempts);
//! `live48::block_blob` is the sole block-blob body.
use std::collections::{HashMap, HashSet};

use crate::registry::registry;
use crate::worldgen::{ChunkData, MIN_Y};

/// Vanilla sea-level datum; top water block is y=62.
pub const SEA_LEVEL: i32 = 63;

// ---------------------------------------------------------------------------
// Vanilla feature tables
// ---------------------------------------------------------------------------

/// One ore batch: (ore, attempts/chunk, vein size, y_lo, y_hi,
/// triangle peak, air-exposure discard chance, biome gate).
/// Mirrors `worldgen::ORE_BATCHES` (vanilla ore distribution).
pub struct OreBatch {
    pub ore: &'static str,
    pub attempts: i32,
    pub size: i32,
    pub y_lo: i32,
    pub y_hi: i32,
    pub peak: Option<i32>,
    pub air_discard: f64,
    pub biome_gate: Option<&'static str>,
}

pub const ORE_BATCHES: &[OreBatch] = &[
    OreBatch { ore: "coal_ore", attempts: 20, size: 17, y_lo: 0, y_hi: 192, peak: Some(96), air_discard: 0.5, biome_gate: None },
    OreBatch { ore: "coal_ore", attempts: 30, size: 17, y_lo: 136, y_hi: 320, peak: None, air_discard: 0.0, biome_gate: None },
    OreBatch { ore: "copper_ore", attempts: 16, size: 10, y_lo: -16, y_hi: 112, peak: Some(48), air_discard: 0.0, biome_gate: None },
    OreBatch { ore: "iron_ore", attempts: 10, size: 4, y_lo: -64, y_hi: 72, peak: None, air_discard: 0.0, biome_gate: None },
    OreBatch { ore: "iron_ore", attempts: 10, size: 10, y_lo: -24, y_hi: 56, peak: Some(16), air_discard: 0.0, biome_gate: None },
    OreBatch { ore: "iron_ore", attempts: 90, size: 9, y_lo: 80, y_hi: 320, peak: Some(232), air_discard: 0.0, biome_gate: None },
    OreBatch { ore: "gold_ore", attempts: 4, size: 9, y_lo: -64, y_hi: 32, peak: Some(-16), air_discard: 0.5, biome_gate: None },
    OreBatch { ore: "gold_ore", attempts: 50, size: 9, y_lo: 32, y_hi: 256, peak: None, air_discard: 0.0, biome_gate: Some("badlands") },
    OreBatch { ore: "redstone_ore", attempts: 4, size: 8, y_lo: -64, y_hi: 15, peak: None, air_discard: 0.0, biome_gate: None },
    OreBatch { ore: "redstone_ore", attempts: 8, size: 8, y_lo: -96, y_hi: -32, peak: Some(-64), air_discard: 0.0, biome_gate: None },
    OreBatch { ore: "lapis_ore", attempts: 2, size: 7, y_lo: -32, y_hi: 32, peak: Some(0), air_discard: 0.0, biome_gate: None },
    OreBatch { ore: "lapis_ore", attempts: 4, size: 7, y_lo: -64, y_hi: 64, peak: None, air_discard: 1.0, biome_gate: None },
    OreBatch { ore: "diamond_ore", attempts: 7, size: 4, y_lo: -144, y_hi: 16, peak: Some(-64), air_discard: 0.5, biome_gate: None },
    OreBatch { ore: "diamond_ore", attempts: 4, size: 8, y_lo: -144, y_hi: 16, peak: Some(-64), air_discard: 1.0, biome_gate: None },
    OreBatch { ore: "diamond_ore", attempts: 2, size: 8, y_lo: -64, y_hi: -4, peak: None, air_discard: 0.5, biome_gate: None },
    OreBatch { ore: "emerald_ore", attempts: 100, size: 3, y_lo: -16, y_hi: 320, peak: Some(232), air_discard: 0.0, biome_gate: Some("mountains") },
    // gold_lower: 0.5 tries/chunk in worldgen (gate rolls the half).
    OreBatch { ore: "gold_ore", attempts: 1, size: 9, y_lo: -64, y_hi: -48, peak: None, air_discard: 0.5, biome_gate: Some("gold_lower_half") },
    OreBatch { ore: "infested_stone", attempts: 14, size: 8, y_lo: 0, y_hi: 64, peak: None, air_discard: 0.0, biome_gate: Some("mountains") },
];

/// Rough expected ore blocks per chunk for a batch (veins lose
/// blocks to air/caves/discard; used for metric sanity ranges).
pub fn expected_ore_blocks(batch: &OreBatch) -> f64 {
    batch.attempts as f64 * batch.size as f64
        * (1.0 - batch.air_discard * 0.5) * 0.55
}

// Stone blobs (granite/diorite/andesite/tuff/dirt/gravel)
// have no table here: worldgen's live `BLOBS` table drives
// Horizon's `ore_blob_cells` at vanilla sizes 64/33. The
// calibrated ellipsoid radii table that duplicated that
// (zero callers) was deleted 2026-12-16.

// ---------------------------------------------------------------------------
// Legacy RNG + vanilla carver configs. The carve itself is
// Horizon's mask API below (live via worldgen); the adapted
// ellipsoid step walks that duplicated it had zero callers
// and were deleted 2026-12-16.
// ---------------------------------------------------------------------------

/// Java `java.util.Random` 48-bit LCG — vanilla carver/feature
/// streams. Single owner: Horizon's own
/// `horizon_core::random::LegacyRandom`, re-exported here so
/// existing `crate::features::LegacyRandom` paths name the
/// Horizon type directly (the local wrapper duplicate was
/// deleted 2026-12-16; stream is draw-for-draw identical).
/// Bedrock adaptation lives in `LegacyRandomExt` below:
/// panic-on-non-positive-bound (Java `nextInt` throws, Horizon
/// returns `InvalidBound`) plus provider helpers that panic
/// before any draw on out-of-decode-bounds inputs.
pub use horizon_core::random::{LegacyPositionalRandom, LegacyRandom};

/// Bedrock provider/bound helpers over Horizon's stream.
pub trait LegacyRandomExt {
    fn next_int_bound_panic(&mut self, bound: i32) -> i32;
    fn uniform_f32(&mut self, min: f32, max: f32) -> f32;
    fn trapezoid_f32(&mut self, min: f32, max: f32, plateau: f32) -> f32;
    fn very_biased_to_bottom(&mut self, min: i32, max: i32) -> i32;
    fn clamped_normal_f32(&mut self, mean: f32, deviation: f32,
                              min: f32, max: f32) -> f32;
    fn uniform_i32(&mut self, min: i32, max: i32) -> i32;
    fn biased_to_bottom(&mut self, min: i32, max: i32) -> i32;
    fn trapezoid_i32(&mut self, min: i32, max: i32,
                         plateau: i32) -> i32;
    fn clamped_normal_i32(&mut self, mean: f32, deviation: f32,
                              min: i32, max: i32) -> i32;
    fn height_uniform(&mut self, min: i32, max: i32) -> i32;
    fn height_trapezoid(&mut self, min: i32, max: i32,
                            plateau: i32) -> i32;
    fn height_very_biased_to_bottom(&mut self, min: i32,
                                        max: i32, inner: i32) -> i32;
}

/// Panic before any draw unless `min..=max` is a
/// non-inverted span expressible as a positive
/// bounded-draw bound (`max - min + 1` within
/// `1..=i32::MAX`); Horizon alone would wrap an
/// inverted/over-wide span into a bogus bound.
fn assert_provider_span(name: &str, min: i32, max: i32) {
    let span = i64::from(max) - i64::from(min) + 1;
    assert!(
        (1..=i64::from(i32::MAX)).contains(&span),
        "{name} provider bounds {min}..={max} \
         inverted/span-overflowing");
}

/// Panic before any draw unless mean/deviation are
/// finite and deviation is non-negative (NaN/inf
/// would propagate through the Gaussian sample).
fn assert_clamped_normal(
    name: &str, mean: f32, deviation: f32,
) {
    assert!(
        mean.is_finite() && deviation.is_finite()
            && deviation >= 0.0,
        "{name} provider mean {mean} deviation \
         {deviation} not finite/non-negative");
}

impl LegacyRandomExt for LegacyRandom {
    /// Java `nextInt(bound)`, bound > 0.
    fn next_int_bound_panic(&mut self, bound: i32) -> i32 {
        horizon_core::random::RandomSource::next_int_bound(
            self, bound)
            .expect("bound must be positive")
    }
    /// Vanilla uniform float provider (direct
    /// Horizon sample). Panics before any draw
    /// unless both bounds are finite, `min <
    /// max` (Horizon's decode bound) and the
    /// range itself is finite.
    fn uniform_f32(&mut self, min: f32, max: f32) -> f32 {
        assert!(
            min.is_finite() && max.is_finite()
                && min < max
                && (max - min).is_finite(),
            "uniform float provider bounds \
             {min}..{max} not \
             finite/increasing");
        horizon_world::worldgen::value_provider::FloatProvider::Uniform {
            min, max,
        }
        .sample(self)
    }
    /// Vanilla trapezoid float provider (direct Horizon
    /// `value_provider::FloatProvider::Trapezoid` sample).
    /// Panics before any draw unless bounds and
    /// plateau are finite, `min <= max` and the
    /// plateau lies inside the finite range
    /// (a negative plateau is Horizon's decode
    /// gap and samples outside the range).
    fn trapezoid_f32(&mut self, min: f32, max: f32, plateau: f32) -> f32 {
        assert!(
            min.is_finite() && max.is_finite()
                && plateau.is_finite()
                && min <= max
                && (max - min).is_finite()
                && (0.0..=(max - min)).contains(&plateau),
            "trapezoid float provider bounds \
             {min}..={max} plateau \
             {plateau} outside the \
             finite range");
        horizon_world::worldgen::value_provider::FloatProvider::Trapezoid {
            min, max, plateau,
        }
        .sample(self)
    }
    /// Vanilla very_biased_to_bottom int provider (direct Horizon
    /// `value_provider::IntProvider::VeryBiasedToBottom` sample):
    /// three nested bounded draws, strongly favouring `min`
    /// (carver count). Panics before any draw on
    /// inverted or span-overflowing bounds
    /// (`assert_provider_span`).
    fn very_biased_to_bottom(&mut self, min: i32, max: i32) -> i32 {
        assert_provider_span(
            "very_biased_to_bottom", min, max);
        horizon_world::worldgen::value_provider::IntProvider::VeryBiasedToBottom {
            min, max,
        }
        .sample(self)
        .expect("bound must be positive")
    }
    /// Vanilla clamped_normal float provider (direct Horizon
    /// `FloatProvider::ClampedNormal` sample, Gaussian draw).
    /// Panics before any draw unless mean,
    /// deviation and bounds are finite,
    /// deviation >= 0 and `min <= max`.
    fn clamped_normal_f32(&mut self, mean: f32, deviation: f32,
                              min: f32, max: f32) -> f32 {
        assert_clamped_normal(
            "clamped_normal float", mean, deviation);
        assert!(
            min.is_finite() && max.is_finite()
                && min <= max,
            "clamped_normal float provider \
             bounds {min}..={max} not \
             finite/increasing");
        horizon_world::worldgen::value_provider::FloatProvider::ClampedNormal {
            mean, deviation, min, max,
        }
        .sample(self)
    }
    /// Vanilla uniform int provider, inclusive (direct Horizon
    /// `IntProvider::Uniform` sample). Panics
    /// before any draw on inverted or
    /// span-overflowing bounds.
    fn uniform_i32(&mut self, min: i32, max: i32) -> i32 {
        assert_provider_span("uniform int", min, max);
        horizon_world::worldgen::value_provider::IntProvider::Uniform {
            min, max,
        }
        .sample(self)
        .expect("bound must be positive")
    }
    /// Vanilla biased_to_bottom int provider (direct Horizon
    /// `IntProvider::BiasedToBottom` sample).
    /// Panics before any draw on inverted or
    /// span-overflowing bounds.
    fn biased_to_bottom(&mut self, min: i32, max: i32) -> i32 {
        assert_provider_span(
            "biased_to_bottom", min, max);
        horizon_world::worldgen::value_provider::IntProvider::BiasedToBottom {
            min, max,
        }
        .sample(self)
        .expect("bound must be positive")
    }
    /// Vanilla trapezoid int provider (direct Horizon
    /// `IntProvider::Trapezoid` sample; ore y placement).
    /// Panics before any draw on inverted or
    /// span-overflowing bounds, or a plateau
    /// outside `0..=span` (negative plateau is
    /// Horizon's decode gap).
    fn trapezoid_i32(&mut self, min: i32, max: i32,
                         plateau: i32) -> i32 {
        assert_provider_span("trapezoid int", min, max);
        assert!(
            plateau >= 0
                && i64::from(plateau)
                    <= i64::from(max) - i64::from(min),
            "trapezoid int provider plateau \
             {plateau} outside 0..=span \
             of {min}..={max}");
        horizon_world::worldgen::value_provider::IntProvider::Trapezoid {
            min, max, plateau,
        }
        .sample(self)
        .expect("bound must be positive")
    }
    /// Vanilla clamped_normal int provider (direct Horizon
    /// `IntProvider::ClampedNormal` sample).
    /// Panics before any draw unless mean and
    /// deviation are finite, deviation >= 0
    /// and `min <= max`.
    fn clamped_normal_i32(&mut self, mean: f32, deviation: f32,
                              min: i32, max: i32) -> i32 {
        assert_clamped_normal(
            "clamped_normal int", mean, deviation);
        assert!(
            min <= max,
            "clamped_normal int provider \
             bounds {min}..={max} inverted");
        horizon_world::worldgen::value_provider::IntProvider::ClampedNormal {
            mean, deviation, min, max,
        }
        .sample(self)
        .expect("bound must be positive")
    }
    /// Vanilla uniform height provider over absolute anchors
    /// (direct Horizon `HeightProvider::Uniform` sample in the
    /// Bedrock overworld context; carver/ore y placement).
    /// Panics before any draw on inverted or
    /// span-overflowing bounds (Horizon alone
    /// silently returns `min` when inverted).
    fn height_uniform(&mut self, min: i32, max: i32) -> i32 {
        assert_provider_span(
            "uniform height", min, max);
        use horizon_world::worldgen::anchor::VerticalAnchor;
        horizon_world::worldgen::height_provider::HeightProvider::Uniform {
            min: VerticalAnchor::Absolute(min),
            max: VerticalAnchor::Absolute(max),
        }
        .sample(self, bedrock_carver_context())
        .expect("bound must be positive")
    }
    /// Vanilla trapezoid height provider over absolute anchors
    /// (direct Horizon `HeightProvider::Trapezoid` sample).
    /// Panics before any draw on inverted or
    /// span-overflowing bounds or a negative
    /// plateau; a plateau at or above the span
    /// stays allowed (Horizon's uniform
    /// branch, as in the modifier validator).
    fn height_trapezoid(&mut self, min: i32, max: i32,
                            plateau: i32) -> i32 {
        assert_provider_span(
            "trapezoid height", min, max);
        assert!(
            plateau >= 0,
            "trapezoid height provider \
             plateau {plateau} below 0");
        use horizon_world::worldgen::anchor::VerticalAnchor;
        horizon_world::worldgen::height_provider::HeightProvider::Trapezoid {
            min: VerticalAnchor::Absolute(min),
            max: VerticalAnchor::Absolute(max),
            plateau,
        }
        .sample(self, bedrock_carver_context())
        .expect("bound must be positive")
    }
    /// Vanilla very_biased_to_bottom height provider over
    /// absolute anchors (direct Horizon
    /// `HeightProvider::VeryBiasedToBottom` sample).
    /// Panics before any draw on inverted or
    /// span-overflowing bounds or `inner < 1`
    /// (Horizon's decode bound); a large
    /// positive inner stays allowed and
    /// returns `min` with no draw.
    fn height_very_biased_to_bottom(&mut self, min: i32,
                                        max: i32, inner: i32) -> i32 {
        assert_provider_span(
            "very_biased_to_bottom height",
            min, max);
        assert!(
            inner >= 1,
            "very_biased_to_bottom height \
             provider inner {inner} \
             below 1");
        use horizon_world::worldgen::anchor::VerticalAnchor;
        horizon_world::worldgen::height_provider::HeightProvider::VeryBiasedToBottom {
            min: VerticalAnchor::Absolute(min),
            max: VerticalAnchor::Absolute(max),
            inner,
        }
        .sample(self, bedrock_carver_context())
        .expect("bound must be positive")
    }
}

// Carver configs/builders/mask API live in
// `crate::live48::cave` (group B wiring, 2026-12-16: the
// local duplicates that lived here are deleted; worldgen's
// production caller names live48::cave directly). This
// re-export keeps features-internal users (LegacyRandom
// height helpers, placement) and live48 sibling users of
// `crate::features::bedrock_carver_context` compiling
// unchanged. Note `large_feature_random` now returns
// Horizon's own LegacyRandom stream, the same type
// re-exported above; every consumer is RandomSource-generic.
pub use crate::live48::cave::{
    bedrock_carver_context, carving_mask_cell_count,
    carving_mask_cells, horizon_canyon_carver,
    horizon_carve_origin, horizon_carving_mask,
    horizon_cave_carver, horizon_world_carvers,
    large_feature_random, CanyonCarverConfig, CarverConfig,
    CaveCarverConfig, CANYON_CARVER, CARVERS, CAVE_CARVER,
    CAVE_EXTRA_CARVER,
};

// ---------------------------------------------------------------------------
// Ore / blob feature placement: direct Horizon `place` calls
// (ore_feature.rs / replace_blobs.rs; block-blob's body is
// live48::block_blob, not here) + large
// veins. The adapted sphere-chain and scattered walks that
// lived here are deleted; Horizon's own code computes the
// cells, draw-for-draw on the caller's stream. Ore and
// scattered-ore are live via worldgen, replace-blobs
// `_in` live via dimensions/live48; block-blob's
// duplicate here is deleted — `live48::block_blob` is
// the sole production body (worldgen forest rock).
//
// Boundary adaptation only: Horizon features decode against a
// Java block registry and write Java `BlockStateId`s into a
// `FeatureWorld`. Bedrock has neither, so the registry below
// is synthetic (air/stone/cave_air/void_air — every name the
// bindings themselves require) and the world is virtual
// stone/predicate recording Horizon's writes as Bedrock
// cells. Ore's configured target is phase-A
// `block_match minecraft:stone` into stone (live48
// rule_test geometry JSON; output/RNG-identical in the
// all-stone virtual world, phase B/C real targets not
// wired) and discard is 0, preserving the pure-cell
// contract: ore callers filter by the real target block
// (base stone / deepslate / blob) and apply
// `ore_air_exposure_keep` per cell; blob callers pass a
// terrain predicate and get stamp-ready cells. Nothing
// here stamps a chunk; worldgen owns that, as with the
// carving mask.
// ---------------------------------------------------------------------------

/// Stone in the synthetic registry below (states are built in
/// air/stone/cave_air/void_air order; a test pins this id to
/// the registry's own default-state lookup).
const HORIZON_FEATURE_STONE:
    horizon_world::registry::BlockStateId =
    horizon_world::registry::BlockStateId(1);
/// Air in the synthetic registry (first state built).
const HORIZON_FEATURE_AIR:
    horizon_world::registry::BlockStateId =
    horizon_world::registry::BlockStateId(0);

/// The four-state Java registry Horizon's feature bindings
/// need, built once per generation thread and shared by
/// every cell-feature run on it. Not a block table: no
/// Bedrock name ever resolves through it, it only lets
/// `FeatureBlockBindings` decode the configured features
/// below. Rebuilding it per call re-ran the NBT build +
/// `from_nbt` parse/validation on every ore/scattered/
/// replace-blob attempt (hundreds per chunk); the registry
/// data is immutable and its only interior state is
/// deterministic lookup caches, so sharing one instance
/// across runs changes no cells and no RNG draws (pinned
/// by `bh_feature_registry_cached_per_thread`).
fn horizon_feature_registry() -> std::rc::Rc<
    horizon_world::registry::BlockRegistry>
{
    thread_local! {
        static REGISTRY: std::cell::RefCell<Option<
            std::rc::Rc<
                horizon_world::registry::BlockRegistry>>> =
            const { std::cell::RefCell::new(None) };
    }
    REGISTRY.with(|cell| {
        if let Some(registry) = cell.borrow().as_ref() {
            return registry.clone();
        }
        let registry = std::rc::Rc::new(
            build_horizon_feature_registry());
        *cell.borrow_mut() = Some(registry.clone());
        registry
    })
}

fn build_horizon_feature_registry()
    -> horizon_world::registry::BlockRegistry
{
    use horizon_core::nbt::Tag;
    let state = |id: &str| {
        Tag::compound([("id", Tag::String(id.into()))])
    };
    horizon_world::registry::BlockRegistry::from_nbt(
        &Tag::compound([
            ("DataVersion",
             Tag::Int(horizon_world::DATA_VERSION)),
            ("states", Tag::List(vec![
                state("minecraft:air"),
                state("minecraft:stone"),
                state("minecraft:cave_air"),
                state("minecraft:void_air"),
            ])),
            ("defaults", Tag::compound([
                ("minecraft:air", Tag::Int(0)),
                ("minecraft:stone", Tag::Int(1)),
                ("minecraft:cave_air", Tag::Int(2)),
                ("minecraft:void_air", Tag::Int(3)),
            ])),
        ]))
        .expect("synthetic feature registry is valid")
}

/// Decode one configured Horizon feature against the
/// synthetic registry. Panics only on a bug in the JSON
/// literals below (fixed shapes, validated by tests), never
/// on caller input: sizes/radii are range-checked before
/// they reach the format string.
fn horizon_feature_bindings<R>(
    f: impl FnOnce(
        &horizon_world::worldgen::block_feature::
            FeatureBlockBindings<'_>,
    ) -> R,
) -> R {
    let registry = horizon_feature_registry();
    let bindings =
        horizon_world::worldgen::block_feature::
            FeatureBlockBindings::new(
                &registry, std::collections::BTreeSet::new())
            .expect("synthetic feature bindings are valid");
    f(&bindings)
}

/// Resident-region cell world (integrator wiring,
/// 2026-12-16): Horizon's ore/scattered/replace-blob bodies
/// run over `live48::feature_region::run_bounded_cell_region`
/// — resident `TerrainChunk`s in the synthetic registry,
/// filled stone exactly where the caller's predicate holds
/// (all-stone for ore, so the ocean-floor gate passes
/// without consuming RNG, as the deleted local
/// `HorizonCellWorld` duplicate answered). Bodies receive
/// the recorded world, so section/chunk writes (the ore
/// path) are recorded too, not just closure writes;
/// recorded writes are the cells, in Horizon's order.
#[derive(Clone, Copy)]
struct CellStates;
impl horizon_world::heightmap::HeightmapState for CellState {
    fn is_air(self) -> bool { self.0 != HORIZON_FEATURE_STONE }
    fn is_air_block(self) -> bool { self.0 == HORIZON_FEATURE_AIR }
    fn has_fluid(self) -> bool { false }
    fn blocks_motion_in_heightmap(self) -> bool {
        self.0 == HORIZON_FEATURE_STONE
    }
    fn blocks_motion_in_heightmap_no_leaves(self) -> bool {
        self.0 == HORIZON_FEATURE_STONE
    }
}
#[derive(Clone, Copy)]
struct CellState(horizon_world::registry::BlockStateId);
impl horizon_world::worldgen::terrain::TerrainBlockStates
    for CellStates
{
    type State = CellState;
    fn heightmap_state(
        &self,
        id: horizon_world::registry::BlockStateId,
    ) -> CellState {
        CellState(id)
    }
}

/// Run one Horizon feature body over a bounded resident
/// region; `is_stone` fills the bbox, recorded writes are
/// returned as cells. A region/body error yields no cells
/// (the bounded bbox covers every read/write of the three
/// bodies below; an error is a bug, logged, never a
/// fabricated placement).
fn run_cell_feature<F>(
    min_y: i32,
    max_y: i32,
    bbox: ([i32; 3], [i32; 3]),
    is_stone: impl Fn(i32, i32, i32) -> bool,
    body: F,
) -> Vec<(i32, i32, i32)>
where
    F: for<'r> FnOnce(
        &mut crate::live48::feature_region::RecordedFeatureWorld<
            '_,
            'r,
            CellStates,
        >,
    ) -> Result<
        bool,
        horizon_world::worldgen::feature_region::RegionError,
    >,
{
    let registry = horizon_feature_registry();
    match crate::live48::feature_region::run_bounded_cell_region(
        &registry,
        &CellStates,
        bedrock_carver_context(),
        min_y,
        max_y,
        bbox,
        |x, y, z| {
            is_stone(x, y, z).then_some(HORIZON_FEATURE_STONE)
        },
        body,
    ) {
        Ok((_placed, writes, effects)) => {
            // Tick/postprocessing effects have no stamp path
            // in this bounded caller yet (cells are the only
            // output it returns): never drop them silently.
            if !effects.is_empty() {
                let (block_ticks, fluid_ticks, postprocessing) =
                    effects.counts();
                eprintln!(
                    "resident cell feature requested unstamped \
                     effects: {block_ticks} block ticks, \
                     {fluid_ticks} fluid ticks, \
                     {postprocessing} postprocessing marks");
            }
            writes
                .into_iter()
                .map(|(pos, _state)| (pos[0], pos[1], pos[2]))
                .collect()
        }
        Err(e) => {
            eprintln!("resident cell feature failed: {e}");
            Vec::new()
        }
    }
}

thread_local! {
    /// Decoded Horizon features, cached per generation
    /// thread (bindings/registry are rebuilt only on a cache
    /// miss; at most 65 sizes per ore kind). No locking, no
    /// sharing, no state that outlives the thread.
    static HORIZON_ORE_FEATURES: std::cell::RefCell<
        HashMap<i32,
            horizon_world::worldgen::ore_feature::OreFeature>>
        = std::cell::RefCell::new(HashMap::new());
    static HORIZON_SCATTERED_FEATURES: std::cell::RefCell<
        HashMap<i32, horizon_world::worldgen::ore_feature::
            ScatteredOreFeature>>
        = std::cell::RefCell::new(HashMap::new());
    static HORIZON_REPLACE_BLOB_FEATURES: std::cell::RefCell<
        HashMap<(i32, i32), horizon_world::worldgen::
            replace_blobs::ReplaceBlobsFeature>>
        = std::cell::RefCell::new(HashMap::new());
}

fn horizon_ore_feature(size: i32)
    -> horizon_world::worldgen::ore_feature::OreFeature
{
    HORIZON_ORE_FEATURES.with(|cache| {
        if let Some(feature) = cache.borrow().get(&size) {
            return feature.clone();
        }
        // Phase A (live48 rule_test): block_match stone
        // into stone; identical cells/RNG in all-stone
        // world, caller filtering unchanged.
        let json = crate::live48::rule_test::
            geometry_ore_feature_json(size)
            .expect("ore size bound checked by caller");
        let feature = horizon_feature_bindings(|bindings| {
            horizon_world::worldgen::ore_feature::OreFeature::
                from_json(&json, bindings)
                .expect("ore feature JSON is valid")
        });
        cache.borrow_mut().insert(size, feature.clone());
        feature
    })
}

fn horizon_scattered_ore_feature(size: i32)
    -> horizon_world::worldgen::ore_feature::ScatteredOreFeature
{
    HORIZON_SCATTERED_FEATURES.with(|cache| {
        if let Some(feature) = cache.borrow().get(&size) {
            return feature.clone();
        }
        let json = crate::live48::rule_test::
            geometry_scattered_ore_feature_json(size)
            .expect("ore size bound checked by caller");
        let feature = horizon_feature_bindings(|bindings| {
            horizon_world::worldgen::ore_feature::
                ScatteredOreFeature::from_json(&json, bindings)
                .expect("scattered ore feature JSON is valid")
        });
        cache.borrow_mut().insert(size, feature.clone());
        feature
    })
}

/// Vanilla `minecraft:ore` blob cells, computed by
/// Horizon's own `OreFeature::place` (sphere chain along a
/// random horizontal segment, first-hit dedup, Horizon's
/// cell order) on the caller's stream. `size` is the
/// configured vein size (coal 17, diamond small 4, ...).
/// The caller filters cells by target block (base stone /
/// blob) and applies `ore_air_exposure_keep` per cell.
/// Sizes outside Horizon's decode bound 1..=64 return no
/// cells and consume no RNG, as before. An origin
/// within 4096 of an i32 extreme does the same
/// (direct-preset audit 2026-12-16: this entry
/// bypasses the dispatcher, so Horizon's sphere
/// chain got the edge origin unchecked).
pub fn ore_blob_cells(size: i32, origin: (i32, i32, i32),
                      rng: &mut LegacyRandom) -> Vec<(i32, i32, i32)> {
    if !(1..=64).contains(&size)
        || validate_feature_origin(origin).is_err()
    {
        return Vec::new();
    }
    let feature = horizon_ore_feature(size);
    // Bounded resident region, all-stone: vein spans at
    // most 26x14x26 around the origin (vendored bound).
    run_cell_feature(
        MIN_Y,
        MIN_Y + 383,
        (
            [origin.0 - 16, origin.1 - 16, origin.2 - 16],
            [origin.0 + 16, origin.1 + 16, origin.2 + 16],
        ),
        |_, _, _| true,
        |world| {
            feature
                .place(world, rng, [origin.0, origin.1, origin.2])
                .map_err(|_| horizon_world::worldgen::feature_region::RegionError::InvalidChunks)
        },
    )
}

/// Vanilla `minecraft:scattered_ore` cells (emerald),
/// computed by Horizon's own `ScatteredOreFeature::place`:
/// a random count up to `size`, each attempt spread wider
/// than the last (spread = min(attempt, 7), triangular
/// offset per axis). Duplicate cells are preserved, as
/// Horizon writes each attempt; the caller filters by
/// target block and rolls discard per cell. Sizes outside
/// Horizon's decode bound 0..=64 return no cells and
/// consume no RNG, as before; so does an origin
/// within 4096 of an i32 extreme (direct-preset
/// audit 2026-12-16, as `ore_blob_cells`).
pub fn scattered_ore_cells(size: i32, origin: (i32, i32, i32),
                           rng: &mut LegacyRandom)
    -> Vec<(i32, i32, i32)>
{
    if !(0..=64).contains(&size)
        || validate_feature_origin(origin).is_err()
    {
        return Vec::new();
    }
    let feature = horizon_scattered_ore_feature(size);
    run_cell_feature(
        MIN_Y,
        MIN_Y + 383,
        (
            [origin.0 - 10, origin.1 - 10, origin.2 - 10],
            [origin.0 + 10, origin.1 + 10, origin.2 + 10],
        ),
        |_, _, _| true,
        |world| {
            feature
                .place(world, rng, [origin.0, origin.1, origin.2])
                .map_err(|_| horizon_world::worldgen::feature_region::RegionError::InvalidChunks)
        },
    )
}

// G1 integrator: `horizon_block_blob_cells{,_on}` duplicate
// deleted — live48::block_blob is the sole production body
// (forest_rock_chunk_attempt via worldgen decorate_forest_rock).
/// Vanilla `minecraft:replace_blobs` cells (basalt /
/// blackstone-style Manhattan-shell replacement),
/// computed by Horizon's own `ReplaceBlobsFeature::place`
/// against real terrain: Horizon clamps `origin` to
/// `min_y + 1..=max_y`, descends to the first
/// `is_target` cell (so a heightmap/air origin above
/// netherrack is correct input), samples a uniform
/// radius in `radius_min..=radius_max` per axis, and
/// replaces only target cells in the shell. Returned
/// cells are stamp-ready — no caller target filtering.
/// `min_y`/`max_y` are the dimension's build bounds
/// (nether callers must not pass overworld bounds: an
/// origin at or below `min_y + 1` places nothing, as in
/// vanilla). Invalid radii, inverted/extreme/
/// overspan bounds, or an origin within 4096 of
/// an i32 extreme return no cells, consume no
/// RNG and never call `is_target` (direct-preset
/// audit 2026-12-16: only inverted bounds were
/// checked, so the descent could walk a garbage
/// span and the shell an edge origin). LIVE in
/// the nether:
/// dimensions `nether_decorate` ->
/// live48 `nether_replace_blob_stamps_borrowing` ->
/// borrowing cells -> `replace_blob_cells_with_
/// radius` -> this entry (module ledger); try
/// counts/radius there are Java placed-feature data,
/// not Bedrock-verified.
pub fn horizon_replace_blob_cells_in<F>(
    origin: (i32, i32, i32),
    radius_min: i32, radius_max: i32,
    rng: &mut LegacyRandom,
    min_y: i32, max_y: i32,
    is_target: F,
) -> Vec<(i32, i32, i32)>
where
    F: Fn(i32, i32, i32) -> bool + 'static,
{
    if radius_min < 0 || radius_max > 12
        || radius_min > radius_max
        || validate_dimension_bounds(min_y, max_y)
            .is_err()
        || validate_feature_origin(origin).is_err()
        // Degenerate span: Horizon's clamp range
        // min_y + 1..=max_y is empty, so it places
        // nothing and probes/draws nothing. Guarded
        // here because the descent scan below clamps
        // into that range (clamp panics when empty).
        || max_y <= min_y
        // At/below the floor: Horizon's clamped
        // origin lands on min_y + 1 and its floor
        // rule places nothing, probing/drawing
        // nothing (also keeps the bbox below from
        // inverting for edge-margin origins).
        || origin.1 <= min_y + 1
    {
        return Vec::new();
    }
    let feature = HORIZON_REPLACE_BLOB_FEATURES.with(|cache| {
        let key = (radius_min, radius_max);
        if let Some(feature) = cache.borrow().get(&key) {
            return feature.clone();
        }
        let json = format!(
            "{{\"target\":{{\"id\":\"minecraft:stone\"}},\"state\":{{\"id\":\"minecraft:stone\"}},\"radius\":{{\"type\":\"minecraft:uniform\",\"min_inclusive\":{radius_min},\"max_inclusive\":{radius_max}}}}}");
        let feature = horizon_feature_bindings(|bindings| {
            horizon_world::worldgen::replace_blobs::
                ReplaceBlobsFeature::from_json(&json, bindings)
                .expect("replace blobs feature JSON is valid")
        });
        cache.borrow_mut().insert(key, feature.clone());
        feature
    });
    // Bbox bottom: Horizon's descent stops at the first
    // target cell at/below the origin (clamped to
    // min_y + 1..=max_y); scan the same column so the
    // resident window covers descent + shell (radius <= 12).
    let start_y = origin.1.clamp(min_y + 1, max_y);
    let mut descent_y = start_y;
    while descent_y > min_y + 1 && !is_target(origin.0, descent_y, origin.2) {
        descent_y -= 1;
    }
    // Bbox y is the shell's reach around the descent
    // centre (radius <= 12), NOT around the origin: a
    // 4,096-span descent would otherwise size the
    // resident window past the vanilla heightmap bounds
    // (height <= 4064, top <= 2032) and the region would
    // fail to build. Cells above the centre on the
    // descent column are non-target by construction
    // (the scan above found the first target), and the
    // resident chunk reads outside its window as
    // void_air -- also non-target -- so Horizon's own
    // descent replays identically.
    run_cell_feature(
        min_y,
        max_y,
        (
            [
                origin.0 - 13,
                (descent_y - 13).max(min_y - 13),
                origin.2 - 13,
            ],
            [
                origin.0 + 13,
                (descent_y + 13).min(max_y + 13),
                origin.2 + 13,
            ],
        ),
        is_target,
        |world| {
            feature
                .place(world, rng, [origin.0, origin.1, origin.2])
                .map_err(|_| horizon_world::worldgen::feature_region::RegionError::InvalidChunks)
        },
    )
}

/// Replace-blob shell with target already resolved:
/// `origin` must be a target cell itself and every
/// shell cell is returned (caller filters by target).
/// Overworld bounds. Prefer
/// `horizon_replace_blob_cells_in` for real terrain,
/// especially in the nether.
pub fn horizon_replace_blob_cells(
    origin: (i32, i32, i32),
    radius_min: i32, radius_max: i32,
    rng: &mut LegacyRandom,
) -> Vec<(i32, i32, i32)> {
    horizon_replace_blob_cells_in(
        origin, radius_min, radius_max, rng,
        MIN_Y, MIN_Y + 383, |_, _, _| true)
}

/// Per-block air-exposure discard (vanilla OreFeature /
/// ScatteredOreFeature): discard 0 keeps everything without a
/// roll; discard 1 removes every exposed block without a roll;
/// in between, a roll >= discard skips the exposure test.
/// `exposed` = any of the 6 neighbours is air/cave_air/void_air.
pub fn ore_air_exposure_keep(discard: f64, exposed: bool,
                             rng: &mut LegacyRandom) -> bool {
    if discard <= 0.0 {
        return true;
    }
    // Horizon compares in f32 (discard is an f32 config value);
    // comparing the f32 roll widened to f64 against an f64
    // 0.7 flips borderline rolls vs vanilla's 0.7f32.
    if discard < 1.0 && rng.next_float() >= discard as f32 {
        return true;
    }
    !exposed
}

/// Dripstone-caves copper uses the large configured feature
/// (size 20 instead of 10); worldgen already special-cases it.
pub const DRIPSTONE_COPPER_SIZE: i32 = 20;
/// Large diamond vein (placed feature ore_diamond_large):
/// rarity 1/9 chunks, size 12, discard 0.7, triangle -144..16.
pub const DIAMOND_LARGE: (i32, i32, f64) = (9, 12, 0.7);

/// Large copper/iron ore veins: caller-ready Horizon
/// surface (2026-12-16, features.rs only; no cargo in
/// this lane). These are not placed features: vanilla
/// runs them in the surface material rule, driven by
/// the noise-router `vein_toggle` / `vein_ridged` /
/// `vein_gap` roots that `density::DensityEngine::
/// vein_samplers` now compiles dark. Horizon's own
/// `MaterialRule::OreVein` does the placement rolls
/// (positional `minecraft:ore` stream: density roll,
/// richness roll, 2% raw-ore roll, in that order);
/// what was missing was the vanilla transform from
/// the three router roots to that node's
/// density/richness/filler_gap inputs, which is what
/// `horizon_large_ore_vein_rules` builds:
/// - density: 0.3 (70% of vein-body blocks unchanged)
///   where `vein_ridged < 0` and the signed toggle
///   passes the y threshold, else 0. Copper needs
///   toggle >= threshold in y 0..=50, iron toggle
///   <= -threshold in y -60..=-8; the threshold is
///   0.6 at either y limit, falling linearly to 0.4
///   twenty blocks in and flat beyond (the thick
///   bands y 20..=30 / -40..=-28).
/// - richness: |toggle| clamped-mapped 0.4..0.6 ->
///   0.1..0.3 (ore share of the replaced blocks).
/// - filler_gap: `-(vein_gap + 0.3)`, because Horizon
///   places ore only where filler_gap < 0 and vanilla
///   places filler where vein_gap <= -0.3.
/// The adapted local model that sat here
/// (`LargeVein`/`COPPER_VEIN`/`IRON_VEIN`/
/// `large_vein_cell`, y-taper probability + richness
/// in [0,1]) had zero production callers and is
/// deleted, as density's V2 note required; nothing
/// else in `src/` named it.
///
/// Caller contract (worldgen/material lane, NOT live
/// until it lands): pass `vein_samplers()` from the
/// same density graph whose context the material
/// worker samples in, and sentinel ids for
/// `LARGE_COPPER_VEIN_BLOCKS` / `LARGE_IRON_VEIN_
/// BLOCKS` in [ore, raw, filler] order — live48
/// material_stage's table does not carry those six
/// names yet, so that lane adds them before this can
/// be inserted. Insert both rules in the surface
/// sequence after the above-preliminary-surface
/// branch and before the deepslate gradient (vanilla
/// order; Horizon's synthetic rule mirrors it), so
/// vein filler/ore override stone/deepslate but not
/// the surface top/filler. Compile + census/BDS diff
/// + EXBY phone test owed; no vein claim until then.
pub const LARGE_COPPER_VEIN_Y: [i32; 2] = [0, 50];
pub const LARGE_IRON_VEIN_Y: [i32; 2] = [-60, -8];
/// [ore, raw-ore block, filler], Bedrock names.
pub const LARGE_COPPER_VEIN_BLOCKS: [&str; 3] = [
    "minecraft:copper_ore",
    "minecraft:raw_copper_block",
    "minecraft:granite",
];
/// [ore, raw-ore block, filler], Bedrock names.
pub const LARGE_IRON_VEIN_BLOCKS: [&str; 3] = [
    "minecraft:deepslate_iron_ore",
    "minecraft:raw_iron_block",
    "minecraft:tuff",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LargeVeinKind {
    Copper,
    Iron,
}
impl LargeVeinKind {
    fn y_range(self) -> [i32; 2] {
        match self {
            Self::Copper => LARGE_COPPER_VEIN_Y,
            Self::Iron => LARGE_IRON_VEIN_Y,
        }
    }
}

/// Signed-toggle magnitude a vein needs at `y`:
/// 0.6 at the y limits, 0.4 from twenty blocks in.
/// `None` outside the vein's y range.
fn large_vein_threshold(kind: LargeVeinKind, y: i32)
    -> Option<f32>
{
    let [lo, hi] = kind.y_range();
    if y < lo || y > hi {
        return None;
    }
    let edge = (y - lo).min(hi - y).min(20);
    // Division, not 0.6 - 0.01 * edge: the
    // endpoints must round to exactly 0.6f32 /
    // 0.4f32 so a toggle at the threshold passes.
    Some((60 - edge) as f32 / 100.0)
}

/// Horizon `OreVein` density input: 0.3 inside the
/// vein body, 0 outside it (density <= 0 places
/// nothing and draws no random, as in vanilla).
fn large_vein_density(kind: LargeVeinKind, y: i32,
                      toggle: f32, ridged: f32) -> f32
{
    let Some(threshold) = large_vein_threshold(kind, y)
    else {
        return 0.0;
    };
    let signed = match kind {
        LargeVeinKind::Copper => toggle,
        LargeVeinKind::Iron => -toggle,
    };
    if ridged < 0.0 && signed >= threshold {
        0.3
    } else {
        0.0
    }
}

/// Horizon `OreVein` richness input: |toggle|
/// clamped-mapped 0.4..0.6 -> 0.1..0.3 (unit slope).
fn large_vein_richness(toggle: f32) -> f32 {
    0.1 + (toggle.abs().clamp(0.4, 0.6) - 0.4)
}

/// Horizon `OreVein` filler_gap input: negative
/// exactly where vanilla allows ore (vein_gap >
/// -0.3); zero at vein_gap = -0.3 keeps filler,
/// matching vanilla's `<= -0.3` filler rule.
fn large_vein_filler_gap(gap: f32) -> f32 {
    -(gap + 0.3)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LargeVeinPart {
    Density(LargeVeinKind),
    Richness,
    FillerGap,
}

/// One transformed vein input over the density
/// graph's router roots. Sampling forwards the
/// caller's context untouched: the roots belong to
/// that graph, so the material worker's context is
/// the only correct one (see `OreVeinSamplers`).
#[derive(Debug)]
struct LargeVeinSampler {
    part: LargeVeinPart,
    toggle: std::sync::Arc<
        dyn horizon_core::density::DensitySampler>,
    ridged: std::sync::Arc<
        dyn horizon_core::density::DensitySampler>,
    gap: std::sync::Arc<
        dyn horizon_core::density::DensitySampler>,
}
impl horizon_core::density::DensitySampler
    for LargeVeinSampler
{
    fn sample_value(
        &self,
        context: &mut horizon_core::density::SamplerContext,
        position: [i32; 3],
    ) -> Result<f32, horizon_core::density::SampleError> {
        Ok(match self.part {
            LargeVeinPart::Density(kind) => {
                // Outside the y range the density is 0
                // whatever the roots say; do not sample
                // them (the bound rows already clip the
                // volume, this covers scalar probes).
                if large_vein_threshold(kind, position[1])
                    .is_none()
                {
                    0.0
                } else {
                    large_vein_density(
                        kind, position[1],
                        self.toggle
                            .sample_value(context, position)?,
                        self.ridged
                            .sample_value(context, position)?)
                }
            }
            LargeVeinPart::Richness => large_vein_richness(
                self.toggle.sample_value(context, position)?),
            LargeVeinPart::FillerGap => large_vein_filler_gap(
                self.gap.sample_value(context, position)?),
        })
    }
    fn pointwise_inputs(
        &self,
    ) -> Option<Vec<&std::sync::Arc<
        dyn horizon_core::density::DensitySampler>>>
    {
        // Each value depends only on its own position
        // (y threshold) and the named roots there.
        Some(match self.part {
            LargeVeinPart::Density(_) =>
                vec![&self.toggle, &self.ridged],
            LargeVeinPart::Richness => vec![&self.toggle],
            LargeVeinPart::FillerGap => vec![&self.gap],
        })
    }
}

/// The two vanilla large-vein rules, copper first,
/// ready to splice into the surface material
/// sequence (caller contract above). `copper` /
/// `iron` are the caller's sentinel ids for
/// `LARGE_COPPER_VEIN_BLOCKS` / `LARGE_IRON_VEIN_
/// BLOCKS`. Richness and filler_gap samplers are
/// shared between the two rules (both transforms
/// are sign-free); only density differs.
pub fn horizon_large_ore_vein_rules(
    samplers: &crate::density::OreVeinSamplers,
    copper: [horizon_world::registry::BlockStateId; 3],
    iron: [horizon_world::registry::BlockStateId; 3],
) -> [horizon_world::worldgen::material_condition::
      MaterialRule; 2]
{
    use horizon_world::worldgen::material_condition::
        MaterialRule;
    let part = |part: LargeVeinPart| {
        std::sync::Arc::new(LargeVeinSampler {
            part,
            toggle: samplers.toggle.clone(),
            ridged: samplers.ridged.clone(),
            gap: samplers.gap.clone(),
        }) as std::sync::Arc<
            dyn horizon_core::density::DensitySampler>
    };
    let richness = part(LargeVeinPart::Richness);
    let filler_gap = part(LargeVeinPart::FillerGap);
    [
        MaterialRule::OreVein {
            ore: copper[0],
            raw_ore: copper[1],
            filler: copper[2],
            raw_ore_chance: 0.02,
            density: part(LargeVeinPart::Density(
                LargeVeinKind::Copper)),
            richness: richness.clone(),
            filler_gap: filler_gap.clone(),
            positive_y: LARGE_COPPER_VEIN_Y,
        },
        MaterialRule::OreVein {
            ore: iron[0],
            raw_ore: iron[1],
            filler: iron[2],
            raw_ore_chance: 0.02,
            density: part(LargeVeinPart::Density(
                LargeVeinKind::Iron)),
            richness,
            filler_gap,
            positive_y: LARGE_IRON_VEIN_Y,
        },
    ]
}

/// Vanilla decoration steps in order (GenerationStep.Decoration).
/// Ores/blobs run at underground_ores, cave decoration at
/// underground_decoration, trees/vegetation at
/// vegetal_decoration, snow/ice freeze last. Carvers run before
/// all decoration; large veins are part of noise terrain.
pub use crate::live48::generator_structures::DECORATION_STEPS;


// ---------------------------------------------------------------------------
// Placed-feature modifier chains: direct Horizon calls.
// Live via worldgen's `placed_positions` (module ledger);
// world-query chains additionally need its context via
// `horizon_placement_positions_in` (zero external callers).
// Horizon exposes placement publicly (`worldgen::placement::
// PlacementModifier` + `FeaturePlacer`), unlike tree/ore
// `place`, so there is no reason to hand-roll count /
// in_square / rarity / height_range rolls (and their RNG
// order) in Bedrock code. Pure modifiers (count, in_square,
// rarity, random_chance, offset, cuboid, fixed, noise count,
// height_range) run against the Bedrock generation context;
// world-query modifiers (heightmap, biome, block_predicate,
// surface_*, environment_scan, count_on_every_layer) need a
// real `PlacementContext` from the worldgen lane via
// `horizon_placement_positions_in` — with the pure context
// they return Horizon's `PlacementQueryError::Unavailable`
// (or MissingTopFeature for biome), never a guessed position.
// ---------------------------------------------------------------------------

pub use horizon_world::worldgen::placement::{
    FeaturePlacementError, PlacementModifier,
};

/// Failure of `horizon_placement_positions{,_in}`.
/// Horizon's `FeaturePlacementError` has no
/// invalid-origin or invalid-modifier
/// variant, and returning its `WorkLimit`
/// for a garbage origin or modifier would
/// lie about what failed (preset audit
/// 2026-12-16), so those rejections are
/// this file's own variants and Horizon's
/// error is wrapped unchanged — callers
/// can still tell a world query failure
/// from a rejected origin/modifier.
#[derive(Debug)]
pub enum PlacementPositionsError {
    /// Origin within 4096 of an i32 extreme
    /// (the dispatcher presets' margin,
    /// `validate_feature_origin`): Horizon's
    /// modifier arithmetic (`origin + 15` in
    /// in_square, offset/scan steps) is
    /// unchecked, so the chain is refused
    /// before any RNG draw or context query.
    InvalidOrigin((i32, i32, i32)),
    /// Modifier tree carrying a value
    /// outside the bounds Horizon decode
    /// enforces (or a `Fixed` position
    /// within the origin margin of an i32
    /// extreme, which decode leaves
    /// unbounded): direct construction
    /// bypassed decode, so the chain is
    /// refused atomically, before any RNG
    /// draw or context query, instead of
    /// overflowing/wrapping mid-chain. The
    /// payload names the bound that failed.
    InvalidModifier(&'static str),
    /// Horizon's own placement failure
    /// (random bound, world query, work
    /// limit), passed through as-is.
    Horizon(
        FeaturePlacementError<std::convert::Infallible>),
}
impl std::fmt::Display for PlacementPositionsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>)
        -> std::fmt::Result
    {
        match self {
            Self::InvalidOrigin(origin) => write!(
                f, "placement origin {origin:?} within \
                    {FEATURE_ORIGIN_EDGE_MARGIN} of an \
                    i32 extreme"),
            Self::InvalidModifier(reason) => write!(
                f, "placement modifier rejected: \
                    {reason}"),
            Self::Horizon(e) => write!(f, "{e}"),
        }
    }
}
impl std::error::Error for PlacementPositionsError {
    fn source(&self)
        -> Option<&(dyn std::error::Error + 'static)>
    {
        match self {
            Self::InvalidOrigin(_)
            | Self::InvalidModifier(_) => None,
            Self::Horizon(e) => Some(e),
        }
    }
}
impl From<FeaturePlacementError<std::convert::Infallible>>
    for PlacementPositionsError
{
    fn from(
        e: FeaturePlacementError<std::convert::Infallible>,
    ) -> Self {
        Self::Horizon(e)
    }
}

/// Shared origin gate for the two placement
/// entries: same 4096 i32-edge margin as the
/// dispatcher presets, checked before the
/// chain draws or queries anything.
fn validate_placement_origin(
    origin: (i32, i32, i32),
) -> Result<(), PlacementPositionsError> {
    validate_feature_origin(origin)
        .map_err(|_| {
            PlacementPositionsError::InvalidOrigin(origin)
        })
}

/// Modifier-tree bound for the two placement
/// entries (preset audit 2026-12-16): a
/// caller constructing `PlacementModifier`
/// values directly bypasses every bound
/// Horizon's decoder enforces, and a decoded
/// `Fixed` position is unbounded, so an
/// `Offset`/`Fixed`/`HeightRange` value at
/// an i32 extreme reached Horizon's
/// wrapping modifier arithmetic mid-chain
/// and emitted/queried a wrapped position
/// instead of erroring. The whole tree is
/// therefore validated before any RNG draw
/// or context query, against Horizon's own
/// decode bounds — offset and predicate
/// offsets -16..=16, count 0..=4096, layer
/// count 0..=256, cuboid sizes 1..=16, scan
/// steps 1..=32, rarity >= 1, random chance
/// 0..=1, vertical anchors -2032..=2031
/// (the anchor codec), nesting depth 256 —
/// plus the decode gaps: `Fixed` positions
/// keep the origin's 4096 i32-edge margin,
/// a predicate offset of `i32::MIN` (passed
/// by the codec's `wrapping_abs` check) is
/// rejected, and negative trapezoid plateau
/// / biased-to-bottom inner < 1 (whose
/// sampling arithmetic wraps) are rejected.
/// Two more silent-garbage shapes decode
/// also passes are rejected the same way
/// (modifier float/absolute audit
/// 2026-12-16, mirroring the direct
/// provider helpers): a clamped-normal
/// int provider with non-finite mean /
/// deviation or negative deviation
/// (sampling silently clamps to a bound),
/// and inverted absolute anchor pairs on
/// height providers / the height-range
/// predicate (silently `min` with no
/// draw / always false). Relative
/// anchors keep the context contract
/// below; their resolved order cannot
/// be judged here.
/// Cumulative per-axis displacement/reach
/// along the chain (query offsets counted
/// conservatively, `RandomlySelected`
/// branches unioned, resets not credited)
/// must stay inside that margin, so with a
/// margin-valid origin no position computed
/// mid-chain wraps or touches an extreme.
/// Payloads Horizon's arithmetic handles
/// without wrapping and decode leaves
/// unbounded stay allowed: `SurfaceRelative`
/// bounds (i64 compare; `i32::MIN`/`MAX`
/// are its decoded defaults),
/// `SurfaceWaterDepth` (wrapping compare),
/// noise-count payloads (saturating cast,
/// then Horizon's own work limit), rarity
/// up to `i32::MAX`, and large positive
/// plateau/inner (uniform / return-min
/// branches). Heights returned by a caller
/// context and non-absolute anchors
/// resolving against its generation bounds
/// remain that context's contract.
fn validate_placement_modifiers(
    modifiers: &[PlacementModifier],
) -> Result<(), PlacementPositionsError> {
    let mut reach = [[0_i64; 2]; 3];
    for modifier in modifiers {
        validate_placement_modifier(
            modifier, 0, &mut reach)?;
    }
    Ok(())
}

fn invalid_modifier(
    reason: &'static str,
) -> PlacementPositionsError {
    PlacementPositionsError::InvalidModifier(reason)
}

/// Add one modifier's per-axis displacement
/// interval to the chain reach and refuse
/// once it would leave the origin margin
/// (strictly inside, so a computed position
/// never touches an i32 extreme).
fn add_placement_reach(
    reach: &mut [[i64; 2]; 3],
    delta: [[i64; 2]; 3],
) -> Result<(), PlacementPositionsError> {
    let cap = i64::from(FEATURE_ORIGIN_EDGE_MARGIN) - 1;
    for axis in 0..3 {
        reach[axis][0] += delta[axis][0];
        reach[axis][1] += delta[axis][1];
        if reach[axis][0] < -cap || reach[axis][1] > cap {
            return Err(invalid_modifier(
                "cumulative modifier displacement \
                 exceeds the origin edge margin"));
        }
    }
    Ok(())
}

fn validate_placement_modifier(
    modifier: &PlacementModifier,
    depth: usize,
    reach: &mut [[i64; 2]; 3],
) -> Result<(), PlacementPositionsError> {
    if depth > 256 {
        return Err(invalid_modifier(
            "modifier tree deeper than the \
             decode depth bound"));
    }
    match modifier {
        // No position arithmetic of their own
        // beyond the context's answer, or
        // payloads handled without wrapping
        // (see `validate_placement_modifiers`).
        PlacementModifier::Biome
        | PlacementModifier::Heightmap(_)
        | PlacementModifier::SurfaceRelative { .. }
        | PlacementModifier::SurfaceWaterDepth(_)
        | PlacementModifier::NoiseBasedCount { .. }
        | PlacementModifier::NoiseThresholdCount {
            ..
        } => Ok(()),
        PlacementModifier::BlockPredicate(predicate) => {
            validate_block_predicate(
                predicate, depth, reach)
        }
        PlacementModifier::EnvironmentScan {
            upwards,
            target,
            allowed,
            max_steps,
        } => {
            if !(1..=32).contains(max_steps) {
                return Err(invalid_modifier(
                    "environment scan max_steps \
                     outside 1..=32"));
            }
            validate_block_predicate(
                target, depth, reach)?;
            validate_block_predicate(
                allowed, depth, reach)?;
            let steps = i64::from(*max_steps);
            add_placement_reach(reach, [
                [0, 0],
                if *upwards {
                    [0, steps]
                } else {
                    [-steps, 0]
                },
                [0, 0],
            ])
        }
        PlacementModifier::Count(provider) => {
            validate_int_provider_in(
                provider, 0, 4096, depth,
                "count provider bounds outside \
                 0..=4096")
        }
        PlacementModifier::CountOnEveryLayer(
            provider,
        ) => {
            validate_int_provider_in(
                provider, 0, 256, depth,
                "layer count provider bounds \
                 outside 0..=256")?;
            add_placement_reach(
                reach, [[0, 15], [0, 0], [0, 15]])
        }
        PlacementModifier::InSquare => {
            add_placement_reach(
                reach, [[0, 15], [0, 0], [0, 15]])
        }
        PlacementModifier::Cuboid {
            xz_size, y_size, ..
        } => {
            validate_int_provider_in(
                xz_size, 1, 16, depth,
                "cuboid xz_size bounds outside \
                 1..=16")?;
            validate_int_provider_in(
                y_size, 1, 16, depth,
                "cuboid y_size bounds outside \
                 1..=16")?;
            let xz = i64::from(xz_size.bounds()[1]);
            let y = i64::from(y_size.bounds()[1]);
            add_placement_reach(
                reach, [[0, xz], [0, y], [0, xz]])
        }
        PlacementModifier::Offset(providers) => {
            let mut delta = [[0_i64; 2]; 3];
            for (axis, provider) in
                providers.iter().enumerate()
            {
                validate_int_provider_in(
                    provider, -16, 16, depth,
                    "offset provider bounds \
                     outside -16..=16")?;
                let bounds = provider.bounds();
                delta[axis] = [
                    i64::from(bounds[0]),
                    i64::from(bounds[1]),
                ];
            }
            add_placement_reach(reach, delta)
        }
        PlacementModifier::HeightRange(height) => {
            validate_height_provider(height, depth)
        }
        PlacementModifier::Rarity(chance) => {
            if *chance < 1 {
                Err(invalid_modifier(
                    "rarity chance below 1"))
            } else {
                Ok(())
            }
        }
        PlacementModifier::RandomChance(chance) => {
            if !(0.0..=1.0).contains(chance)
                || chance.is_sign_negative()
            {
                Err(invalid_modifier(
                    "random chance outside 0..=1"))
            } else {
                Ok(())
            }
        }
        PlacementModifier::Fixed(positions) => {
            for position in positions {
                validate_feature_origin((
                    position[0], position[1],
                    position[2],
                ))
                .map_err(|_| {
                    invalid_modifier(
                        "fixed position too close \
                         to an i32 extreme")
                })?;
            }
            Ok(())
        }
        PlacementModifier::RandomlySelected(
            placements,
        ) => {
            // Only one branch runs: union the
            // branch reaches, never sum them.
            let mut union = *reach;
            for placement in placements {
                let mut branch = *reach;
                validate_placement_modifier(
                    placement, depth + 1,
                    &mut branch)?;
                for axis in 0..3 {
                    union[axis][0] =
                        union[axis][0].min(branch[axis][0]);
                    union[axis][1] =
                        union[axis][1].max(branch[axis][1]);
                }
            }
            *reach = union;
            Ok(())
        }
    }
}

/// Int provider whose sampled value must
/// stay in `lo..=hi` (Horizon decode's
/// provider-bounds check), with the
/// provider tree itself structurally sound
/// so sampling it cannot wrap first (a
/// clamped source may legitimately be wider
/// than the clamp, but not span-wrapping).
fn validate_int_provider_in(
    provider: &horizon_world::worldgen::
        value_provider::IntProvider,
    lo: i32,
    hi: i32,
    depth: usize,
    reason: &'static str,
) -> Result<(), PlacementPositionsError> {
    validate_int_provider(provider, depth)?;
    let bounds = provider.bounds();
    if bounds[0] < lo || bounds[1] > hi {
        return Err(invalid_modifier(reason));
    }
    Ok(())
}

fn validate_int_provider(
    provider: &horizon_world::worldgen::
        value_provider::IntProvider,
    depth: usize,
) -> Result<(), PlacementPositionsError> {
    use horizon_world::worldgen::value_provider::
        IntProvider;
    if depth > 256 {
        return Err(invalid_modifier(
            "int provider tree deeper than the \
             decode depth bound"));
    }
    match provider {
        IntProvider::Weighted(list) => {
            for (entry, _) in list.entries() {
                validate_int_provider(entry, depth + 1)?;
            }
            Ok(())
        }
        IntProvider::Constant(_) => Ok(()),
        IntProvider::Uniform { min, max }
        | IntProvider::BiasedToBottom { min, max }
        | IntProvider::VeryBiasedToBottom {
            min, max,
        } => validate_int_provider_span(*min, *max),
        IntProvider::Trapezoid {
            min, max, plateau,
        } => {
            validate_int_provider_span(*min, *max)?;
            if *plateau < 0
                || i64::from(*plateau)
                    > i64::from(*max) - i64::from(*min)
            {
                return Err(invalid_modifier(
                    "trapezoid plateau outside \
                     0..=provider span"));
            }
            Ok(())
        }
        IntProvider::Clamped {
            source, min, max,
        } => {
            if min > max {
                return Err(invalid_modifier(
                    "clamped provider min above max"));
            }
            validate_int_provider(source, depth + 1)
        }
        IntProvider::ClampedNormal {
            mean, deviation, min, max,
        } => {
            // Decode's float parse accepts
            // `1e999` as infinity and never
            // checks the deviation sign, so
            // both reach sampling, where a
            // non-finite value silently
            // clamps to a bound instead of
            // drawing (the direct helper
            // `clamped_normal_i32` already
            // panics on exactly this).
            if !mean.is_finite()
                || !deviation.is_finite()
                || *deviation < 0.0
            {
                return Err(invalid_modifier(
                    "clamped normal provider mean \
                     or deviation not \
                     finite/non-negative"));
            }
            if min > max {
                Err(invalid_modifier(
                    "clamped normal provider min \
                     above max"))
            } else {
                Ok(())
            }
        }
    }
}

/// Sampling draws `next_int_bound(span + 1)`
/// in wrapping i32 arithmetic, so an
/// inverted or i32-spanning provider must
/// be refused before the draw, not after.
fn validate_int_provider_span(
    min: i32,
    max: i32,
) -> Result<(), PlacementPositionsError> {
    if min > max {
        return Err(invalid_modifier(
            "int provider min above max"));
    }
    if i64::from(max) - i64::from(min)
        >= i64::from(i32::MAX)
    {
        return Err(invalid_modifier(
            "int provider span overflows the \
             sampling bound"));
    }
    Ok(())
}

fn validate_height_provider(
    height: &horizon_world::worldgen::
        height_provider::HeightProvider,
    depth: usize,
) -> Result<(), PlacementPositionsError> {
    use horizon_world::worldgen::height_provider::
        HeightProvider;
    if depth > 256 {
        return Err(invalid_modifier(
            "height provider tree deeper than \
             the decode depth bound"));
    }
    match height {
        HeightProvider::Weighted(list) => {
            for (entry, _) in list.entries() {
                validate_height_provider(
                    entry, depth + 1)?;
            }
            Ok(())
        }
        HeightProvider::Constant(anchor) => {
            validate_vertical_anchor(*anchor)
        }
        HeightProvider::Uniform { min, max } => {
            validate_anchor_pair(*min, *max)
        }
        HeightProvider::BiasedToBottom {
            min, max, inner,
        }
        | HeightProvider::VeryBiasedToBottom {
            min, max, inner,
        } => {
            validate_anchor_pair(*min, *max)?;
            if *inner < 1 {
                return Err(invalid_modifier(
                    "biased height inner below 1"));
            }
            Ok(())
        }
        HeightProvider::Trapezoid {
            min, max, plateau,
        } => {
            validate_anchor_pair(*min, *max)?;
            if *plateau < 0 {
                return Err(invalid_modifier(
                    "height trapezoid plateau \
                     below 0"));
            }
            Ok(())
        }
    }
}

/// Anchor pair of a height provider /
/// height-range predicate: codec range on
/// both, plus the order check decode
/// never makes. When both anchors are
/// absolute the resolved order is known
/// here, and inverted bounds are silent
/// garbage in Horizon (height sampling
/// returns `min` with no draw; the
/// predicate is always false), so they
/// reject like the direct height helpers
/// panic. A relative anchor resolves
/// against the caller's context, so any
/// pair involving one keeps that
/// contract and is not judged here.
fn validate_anchor_pair(
    min: horizon_world::worldgen::anchor::
        VerticalAnchor,
    max: horizon_world::worldgen::anchor::
        VerticalAnchor,
) -> Result<(), PlacementPositionsError> {
    use horizon_world::worldgen::anchor::
        VerticalAnchor;
    validate_vertical_anchor(min)?;
    validate_vertical_anchor(max)?;
    if let (VerticalAnchor::Absolute(lo),
            VerticalAnchor::Absolute(hi)) =
        (min, max)
    {
        if lo > hi {
            return Err(invalid_modifier(
                "absolute height anchor min \
                 above max"));
        }
    }
    Ok(())
}

/// The anchor codec's own range, applied to
/// every anchor kind: an absolute anchor is
/// then a sane y by construction, and a
/// relative anchor's offset cannot push a
/// sane context bound to an extreme.
fn validate_vertical_anchor(
    anchor: horizon_world::worldgen::anchor::
        VerticalAnchor,
) -> Result<(), PlacementPositionsError> {
    // The codec range has one owner: the Horizon anchor module.
    anchor.validate_codec().map_err(|_| {
        invalid_modifier(
            "height anchor outside the codec \
             range -2032..=2031")
    })
}

fn validate_block_predicate(
    predicate: &horizon_world::worldgen::
        block_predicate::BlockPredicate,
    depth: usize,
    reach: &mut [[i64; 2]; 3],
) -> Result<(), PlacementPositionsError> {
    use horizon_world::worldgen::block_predicate::
        BlockPredicate;
    if depth > 256 {
        return Err(invalid_modifier(
            "block predicate tree deeper than \
             the decode depth bound"));
    }
    match predicate {
        BlockPredicate::True
        | BlockPredicate::MatchingBiomes(_) => Ok(()),
        BlockPredicate::WouldSurvive { offset, .. }
        | BlockPredicate::HasSturdyFace {
            offset, ..
        }
        | BlockPredicate::Property { offset, .. }
        | BlockPredicate::MatchingFluids {
            offset, ..
        }
        | BlockPredicate::MatchingBlocks {
            offset, ..
        }
        | BlockPredicate::MatchingBlockTag {
            offset, ..
        }
        | BlockPredicate::Unobstructed(offset)
        | BlockPredicate::InsideWorldBounds(offset) => {
            validate_predicate_offset(offset, reach)
        }
        BlockPredicate::HeightRange { min, max } => {
            validate_anchor_pair(*min, *max)
        }
        BlockPredicate::Volume {
            min, max, predicate,
        } => {
            let mut delta = [[0_i64; 2]; 3];
            for axis in 0..3 {
                if !(-16..=16).contains(&min[axis])
                    || !(-16..=16).contains(&max[axis])
                    || min[axis] > max[axis]
                {
                    return Err(invalid_modifier(
                        "volume predicate bounds \
                         outside -16..=16"));
                }
                delta[axis] = [
                    i64::from(min[axis]),
                    i64::from(max[axis]),
                ];
            }
            add_placement_reach(reach, delta)?;
            validate_block_predicate(
                predicate, depth + 1, reach)
        }
        BlockPredicate::Not(inner) => {
            validate_block_predicate(
                inner, depth + 1, reach)
        }
        BlockPredicate::All(list)
        | BlockPredicate::Any(list) => {
            for child in list {
                validate_block_predicate(
                    child, depth + 1, reach)?;
            }
            Ok(())
        }
    }
}

/// Predicate query offset, decode bound
/// -16..=16 per axis — checked directly,
/// not via `wrapping_abs`, so `i32::MIN`
/// (which the codec passes) is refused.
fn validate_predicate_offset(
    offset: &[i32; 3],
    reach: &mut [[i64; 2]; 3],
) -> Result<(), PlacementPositionsError> {
    if offset.iter().any(|v| !(-16..=16).contains(v)) {
        return Err(invalid_modifier(
            "block predicate offset outside \
             -16..=16"));
    }
    add_placement_reach(reach, [
        [i64::from(offset[0]); 2],
        [i64::from(offset[1]); 2],
        [i64::from(offset[2]); 2],
    ])
}

/// Run a placed-feature modifier chain through Horizon's own
/// `FeaturePlacer` (ordered, one modifier fully before its
/// descendants, vanilla RNG order) and collect the emitted
/// positions. `origin` is the chunk origin (x/z multiples of
/// 16, y usually 0) as in vanilla placed features. An
/// origin within 4096 of an i32 extreme errors
/// (`PlacementPositionsError::InvalidOrigin`)
/// and a modifier tree carrying an extreme /
/// out-of-decode-bounds value errors
/// (`PlacementPositionsError::InvalidModifier`,
/// `validate_placement_modifiers`), both
/// before any RNG draw. LIVE via worldgen
/// `placed_positions`, which only
/// `unwrap_or_default`s the result.
pub fn horizon_placement_positions(
    modifiers: &[PlacementModifier],
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
) -> Result<Vec<(i32, i32, i32)>,
            PlacementPositionsError>
{
    validate_placement_origin(origin)?;
    validate_placement_modifiers(modifiers)?;
    let mut placer =
        horizon_world::worldgen::placement::FeaturePlacer::new();
    let mut out = Vec::new();
    placer.place(modifiers, bedrock_carver_context(), rng,
                 [origin.0, origin.1, origin.2],
                 |_, pos| {
                     out.push((pos[0], pos[1], pos[2]));
                     Ok::<bool, std::convert::Infallible>(true)
                 })?;
    Ok(out)
}

/// Same chain against a caller-supplied world context (the
/// worldgen lane's heightmap/biome/block queries), direct
/// Horizon `FeaturePlacer::place_in`. Same origin
/// and modifier-tree gates as
/// `horizon_placement_positions`, before any
/// RNG draw or context query. Caller-ready:
/// zero external callers, not live.
pub fn horizon_placement_positions_in<C>(
    modifiers: &[PlacementModifier],
    context: &mut C,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
) -> Result<Vec<(i32, i32, i32)>,
            PlacementPositionsError>
where
    C: horizon_world::worldgen::placement::PlacementContext,
{
    validate_placement_origin(origin)?;
    validate_placement_modifiers(modifiers)?;
    let mut placer =
        horizon_world::worldgen::placement::FeaturePlacer::new();
    let mut out = Vec::new();
    placer.place_in(modifiers, context, rng,
                    [origin.0, origin.1, origin.2],
                    |_, pos| {
                        out.push((pos[0], pos[1], pos[2]));
                        Ok::<bool, std::convert::Infallible>(true)
                    })?;
    Ok(out)
}

/// Decode one vanilla placement modifier JSON object with
/// Horizon's own decoder (datapack placed features).
pub fn horizon_placement_modifier(
    json: &str,
) -> Result<PlacementModifier,
            horizon_world::worldgen::DecodeError>
{
    PlacementModifier::from_json(json)
}

/// `minecraft:count` with a constant count provider.
pub fn placement_count(n: i32) -> PlacementModifier {
    PlacementModifier::Count(
        horizon_world::worldgen::value_provider::IntProvider::Constant(n))
}
/// `minecraft:rarity_filter` (1-in-`chance` chunks).
pub fn placement_rarity(chance: i32) -> PlacementModifier {
    PlacementModifier::Rarity(chance)
}
/// `minecraft:random_chance`.
pub fn placement_random_chance(chance: f32) -> PlacementModifier {
    PlacementModifier::RandomChance(chance)
}
/// `minecraft:height_range`, uniform absolute anchors.
pub fn placement_height_uniform(min: i32, max: i32)
    -> PlacementModifier
{
    use horizon_world::worldgen::anchor::VerticalAnchor;
    PlacementModifier::HeightRange(
        horizon_world::worldgen::height_provider::HeightProvider::Uniform {
            min: VerticalAnchor::Absolute(min),
            max: VerticalAnchor::Absolute(max),
        })
}
/// `minecraft:height_range`, trapezoid absolute anchors
/// (Java triangle distribution is plateau 0; Bedrock ore
/// peak-triangle batches are NOT this — see below).
pub fn placement_height_trapezoid(min: i32, max: i32, plateau: i32)
    -> PlacementModifier
{
    use horizon_world::worldgen::anchor::VerticalAnchor;
    PlacementModifier::HeightRange(
        horizon_world::worldgen::height_provider::HeightProvider::Trapezoid {
            min: VerticalAnchor::Absolute(min),
            max: VerticalAnchor::Absolute(max),
            plateau,
        })
}

/// Vanilla placed-ore chain prefix: count, in_square,
/// height_range. The trailing `minecraft:biome` modifier is
/// the caller's (it needs the top-feature/biome context;
/// `batch.biome_gate` is the Bedrock gate today). Returns
/// `None` for peak-triangle batches: their Bedrock
/// distribution is an off-centre peak form that Horizon's
/// symmetric trapezoid height provider cannot express, so
/// claiming this chain for them would silently change both
/// the distribution and the RNG stream — those batches keep
/// the worldgen lane's calibrated triangle sampler.
pub fn ore_placement_modifiers(batch: &OreBatch)
    -> Option<Vec<PlacementModifier>>
{
    if batch.peak.is_some() {
        return None;
    }
    Some(vec![
        placement_count(batch.attempts),
        PlacementModifier::InSquare,
        placement_height_uniform(batch.y_lo, batch.y_hi),
    ])
}

/// Vanilla placed-tree chain prefix: count or rarity, then
/// in_square. The vanilla suffix (surface_water_depth_filter,
/// heightmap OCEAN_FLOOR, biome) needs world queries: append
/// those modifiers and run the full chain through
/// `horizon_placement_positions_in` with the worldgen lane's
/// context. Exactly one of `count`/`rarity` is vanilla; both
/// given applies count first, then rarity per position.
pub fn tree_placement_modifiers(
    count: Option<horizon_world::worldgen::value_provider::IntProvider>,
    rarity: Option<i32>,
) -> Vec<PlacementModifier> {
    let mut out = Vec::new();
    if let Some(count) = count {
        out.push(PlacementModifier::Count(count));
    }
    if let Some(rarity) = rarity {
        out.push(PlacementModifier::Rarity(rarity));
    }
    out.push(PlacementModifier::InSquare);
    out
}


// ---------------------------------------------------------------------------
// Trees: fallen trees (adapted sampled body, live via
// worldgen) + valid_tree_pos. Leaf-distance and decorator
// chances are Horizon's own inside the configured-tree
// wrappers below; the local leaf_distances* bodies and
// TREE_DECORATORS table that duplicated them (zero
// external callers) were deleted 2026-12-16.
// ---------------------------------------------------------------------------

/// Single owner of the non-leaf, non-sapling members
/// of the palette `minecraft:replaceable_by_trees`
/// tag (`veg_tags` below binds exactly this list, in
/// this order) and of the name set `valid_tree_pos`
/// accepts. The local copies that lived in `veg_tags`
/// and in `valid_tree_pos`'s hand list, plus the audit
/// `FLOWERS` table duplicating `SMALL_FLOWERS`, are
/// deleted (R44b, 2026-12-17); every set is unchanged
/// — the nine tag members the adapted fallen-tree
/// predicate does not accept and the two Bedrock
/// aliases it does are named explicitly in
/// `valid_tree_pos` and test-pinned, so the remaining
/// divergence is visible instead of silent drift.
/// Whether those nine belong in the predicate (the
/// Horizon body reads the tag as bound here) is a
/// BDS/datapack question this dedup does not settle.
const REPLACEABLE_BY_TREES_EXTRA: &[&str] = &[
    "short_grass", "tall_grass", "fern", "large_fern",
    "dead_bush", "bush", "short_dry_grass",
    "tall_dry_grass", "firefly_bush", "cactus_flower",
    "vine", "glow_lichen", "hanging_roots",
    "pale_hanging_moss", "snow_layer", "water",
    "mangrove_propagule", "moss_carpet",
    "pale_moss_carpet", "pink_petals", "leaf_litter",
    "wildflowers", "dandelion", "poppy", "blue_orchid",
    "allium", "azure_bluet", "red_tulip",
    "orange_tulip", "white_tulip", "pink_tulip",
    "oxeye_daisy", "cornflower", "lily_of_the_valley",
    "wither_rose", "torchflower", "eyeblossom",
    "closed_eyeblossom", "open_eyeblossom",
    "sunflower", "lilac", "rose_bush", "peony",
    "pitcher_plant", "azalea", "flowering_azalea",
    "small_dripleaf", "big_dripleaf",
    "big_dripleaf_stem", "cave_vines",
    "cave_vines_plant", "spore_blossom",
];

/// Vanilla `minecraft:small_flowers` members: single
/// owner for the palette tag (`veg_tags`) and the
/// audit flower predicate (`is_flower`).
const SMALL_FLOWERS: &[&str] = &[
    "dandelion", "poppy", "blue_orchid", "allium",
    "azure_bluet", "red_tulip", "orange_tulip",
    "white_tulip", "pink_tulip", "oxeye_daisy",
    "cornflower", "lily_of_the_valley", "wither_rose",
    "torchflower", "eyeblossom", "closed_eyeblossom",
    "open_eyeblossom",
];

/// Audit flower set: small flowers plus the two
/// ground-cover members. NOT `pitcher_plant`
/// (two-high; tall-plant arm in `audit_names` — as a
/// member its upper half, below = itself, failed the
/// soil test and `fix_chunk` pruned it) and NOT
/// `cactus_flower` (grows on cactus, not soil; own
/// arm there).
fn is_flower(s: &str) -> bool {
    SMALL_FLOWERS.contains(&s)
        || matches!(s, "wildflowers" | "firefly_bush")
}

/// Vanilla `replaceable_by_trees` + air: a tree trunk/foliage
/// cell may overwrite these, nothing else. Horizon
/// (`tree_blocks::valid_tree_pos`) is exactly
/// `AIR | REPLACEABLE_BY_TREES`; the names below are that tag's
/// Bedrock members (leaves via the `#leaves` sub-tag). Audit
/// fix: `mangrove_roots` is not a leaves block and not in the
/// tag (root placers use their own `can_grow_through` set), so
/// it must not be overwritten just because `is_leaves` counts
/// it as canopy for support checks; small flowers and the
/// 1.21.5 ground-cover plants are tag members and were missing.
/// Preset audit 2026-12-16: `azalea` / `flowering_azalea`
/// are tag members too (the palette tag below lists them)
/// and were missing here, so a fallen-tree log could not
/// overwrite an azalea bush the Horizon body would.
pub fn valid_tree_pos(name: &str) -> bool {
    is_air(name)
        || (is_leaves(name) && name != "mangrove_roots")
        // Bedrock registry aliases the Java tag list
        // does not carry.
        || matches!(name, "deadbush" | "flowing_water")
        || (REPLACEABLE_BY_TREES_EXTRA.contains(&name)
            // Tag members this adapted predicate has
            // never accepted (see the const's doc):
            // `dead_bush` is the Java spelling of the
            // alias above; the rest are palette-tag
            // members whose fallen-tree overwrite is
            // unproven against BDS/datapack data.
            && !matches!(name, "dead_bush"
                | "cactus_flower" | "pitcher_plant"
                | "small_dripleaf" | "big_dripleaf"
                | "big_dripleaf_stem" | "cave_vines"
                | "cave_vines_plant" | "spore_blossom"))
        || name.ends_with("_sapling")
}

/// Horizon-order fallen tree: stump decorators are the caller's
/// (run them before this call), then direction is drawn, then
/// `sample_length` (the configured `log_length` provider), then
/// the gap — exactly `tree/fallen.rs::place`. Log decorators run
/// on the returned log cells afterwards. An origin
/// within 4096 of an i32 extreme returns no logs
/// before any draw or predicate call, and a
/// sampled length outside 0..=16 (the bound
/// `horizon_fallen_tree_feature_json` enforces)
/// returns no logs after the direction/length
/// draws but before the gap draw (direct-preset
/// audit 2026-12-16: `origin + gap`, `origin.y + 1`
/// and the log walk are unchecked, and a huge
/// sampled length looped until it overflowed).
pub fn fallen_tree_cells_sampled<V: Fn(i32, i32, i32) -> bool,
                                 S: Fn(i32, i32, i32) -> bool>(
    origin: (i32, i32, i32),
    sample_length: impl FnOnce(&mut LegacyRandom) -> i32,
    rng: &mut LegacyRandom, valid: V, sturdy_below: S,
) -> ((i32, i32, i32), Vec<(i32, i32, i32)>) {
    if validate_feature_origin(origin).is_err() {
        return (origin, Vec::new());
    }
    let dirs = [(0, -1), (1, 0), (0, 1), (-1, 0)]; // N E S W
    let dir = dirs[rng.next_int_bound_panic(4) as usize];
    let log_length = sample_length(rng);
    if !(0..=16).contains(&log_length) {
        return (origin, Vec::new());
    }
    fallen_tree_rest(origin, log_length, dir, rng, valid, sturdy_below)
}

fn fallen_tree_rest<V: Fn(i32, i32, i32) -> bool,
                    S: Fn(i32, i32, i32) -> bool>(
    origin: (i32, i32, i32), log_length: i32, (dx, dz): (i32, i32),
    rng: &mut LegacyRandom, valid: V, sturdy_below: S,
) -> ((i32, i32, i32), Vec<(i32, i32, i32)>) {
    let length = log_length - 2;
    let gap = 2 + rng.next_int_bound_panic(2);
    let mut start = (origin.0 + dx * gap, origin.1 + 1,
                     origin.2 + dz * gap);
    for _ in 0..6 {
        if valid(start.0, start.1, start.2)
            && sturdy_below(start.0, start.1, start.2)
        {
            break;
        }
        start.1 -= 1;
    }
    let mut cells = Vec::new();
    if length > 0 {
        let mut unsupported_run = 0;
        let mut p = start;
        let mut ok = true;
        for _ in 0..length {
            if !valid(p.0, p.1, p.2) {
                ok = false;
                break;
            }
            if sturdy_below(p.0, p.1, p.2) {
                unsupported_run = 0;
            } else {
                unsupported_run += 1;
                if unsupported_run > 2 {
                    ok = false;
                    break;
                }
            }
            cells.push(p);
            p = (p.0 + dx, p.1, p.2 + dz);
        }
        if !ok {
            cells.clear();
        }
    }
    (origin, cells)
}

// ---------------------------------------------------------------------------
// Tree / vegetation placement: direct Horizon calls (wave 2).
//
// Correction to the lanes above: `TreeFeature::place` /
// `FallenTreeFeature::place` / vegetation `place` are
// `pub(crate)` in horizon-world, but the configured-feature
// dispatcher is public —
// `horizon_world::worldgen::feature_graph::FeatureDefinition::
// from_json_with_blocks` + `place`, and the placed-feature
// twin `PlacedFeatureDefinition` (placement modifiers
// included). That dispatcher reaches Horizon's own tree,
// fallen-tree, vegetation-patch (plain + waterlogged), coral,
// huge-mushroom, multiface-growth, huge-fungus, root-system,
// bamboo, vines, chorus, simple-block, block-pile, disk and
// block-column code, leaf-distance update included, so
// tree/vegetation placement no longer needs the adapted
// walks. The adapted `fallen_tree_cells_sampled` above
// stays for its live worldgen caller; new callers should
// prefer the Horizon entries here
// (preset liveness is per-entry in the module ledger:
// most are now wired; plain convenience forms and
// tree/fallen wrappers remain caller-ready; the
// bamboo-column pair is deleted, ledger).
//
// Bedrock boundary (same shape as the ore lane): Horizon
// decodes against a Java block registry and writes Java
// `BlockStateId`s into a `FeatureWorld`. The registry below
// is a synthetic vegetation palette (every log/leaf species
// with axis/distance/persistent/waterlogged states, soils,
// plants, corals, the mandatory 162 pale-moss-carpet states
// `BlockPlacementBindings` binds, ...), with the tags
// Horizon's `TreeBlocks` classification reads (leaves, logs,
// replaceable_by_trees, prevents_nearby_leaf_decay, ...),
// block-property flags (solid/replaceable/liquid/
// solid-render via a full-cube occlusion shape) and the
// state-provider / placement bindings tree decoding
// requires. The world adapter reads the caller's block
// names (short or `minecraft:`-prefixed; absent = air;
// unknown = stone, a conservative obstacle — pre-map names
// outside the palette), records every Horizon write in
// order, and answers heightmap / sturdy-face / survival /
// attachment queries from those names. Writes are returned
// as Bedrock cells (short name + Java property pairs, e.g.
// leaf `distance`, log `axis`); the caller stamps them in
// order (later writes win, as in Horizon) and maps
// properties to Bedrock states. Nothing here stamps a
// chunk; worldgen owns that, as with the carving mask.
//
// Honest limits: existing-block properties are not read
// (a pre-existing leaf reads as distance 7, non-persistent,
// dry), survival/sturdy answers are name-based
// approximations of vanilla shapes, and a configured
// feature naming a block outside the palette fails decode
// with Horizon's error instead of placing. Tree presets
// carry the trunk/foliage/size/below-trunk values of
// worldgen's vanilla tree table; cherry/mangrove/pale-oak
// decorator probabilities and the moss-patch numbers are
// best-known vanilla values, not datapack-verified.
// ---------------------------------------------------------------------------

/// One Horizon write, as a Bedrock cell: short block name
/// plus the Java state properties Horizon set (empty for
/// property-less blocks). Stamp in order; later wins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HorizonPlacedCell {
    pub pos: (i32, i32, i32),
    pub name: &'static str,
    pub properties: Vec<(&'static str, &'static str)>,
}

/// Result of one Horizon feature placement: Horizon's
/// own success flag plus every write it made, in order
/// (a failed tree can still have written roots/decorators
/// before rejecting, exactly as in Horizon).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HorizonFeatureOutcome {
    pub placed: bool,
    pub cells: Vec<HorizonPlacedCell>,
}

impl HorizonFeatureOutcome {
    /// Final cell per position (last write wins), sorted
    /// by position — for callers that stamp a set, not a
    /// sequence.
    pub fn final_cells(&self) -> Vec<HorizonPlacedCell> {
        // Borrow through the map and clone only the
        // surviving cell per position: overwritten
        // writes (leaf-distance updates, decorator
        // re-stamps) used to clone their property
        // Vecs too, only to be dropped by the next
        // insert at the same position.
        let mut by_pos: std::collections::BTreeMap<
            (i32, i32, i32), &HorizonPlacedCell> =
            std::collections::BTreeMap::new();
        for cell in &self.cells {
            by_pos.insert(cell.pos, cell);
        }
        by_pos.into_values().cloned().collect()
    }
    /// Count of final cells with this short name.
    pub fn count(&self, name: &str) -> usize {
        // Last write wins, so scan backwards and
        // count a position only the first time it is
        // seen: no BTreeMap build and no cell/property
        // clones for what is only a tally (the old
        // body materialised `final_cells()` whole).
        let mut seen: HashSet<(i32, i32, i32)> =
            HashSet::with_capacity(self.cells.len());
        self.cells.iter().rev()
            .filter(|c| seen.insert(c.pos) && c.name == name)
            .count()
    }
}

/// One `schedule_block_tick` Horizon made during a
/// feature placement: position, short block name of
/// the scheduled state, and delay in ticks from the
/// stamping tick. The caller that stamps the cells
/// must schedule it exactly once (and only for cells
/// it actually stamped); cell count is not tick
/// count (live48 simple_block schedule contract).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduledBlockTick {
    pub pos: (i32, i32, i32),
    pub block: &'static str,
    pub delay: i32,
}

/// One `schedule_fluid_tick` Horizon made during a
/// feature placement. `fluid` is the Bedrock short
/// name (`"water"` / `"lava"`, flowing variants keep
/// their `flowing_` prefix). The palette has no mod
/// fluids, so Horizon's mod-fluid kinds cannot arise
/// through this dispatcher; they are still recorded
/// (as `"water"`) rather than dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduledFluidTick {
    pub pos: (i32, i32, i32),
    pub fluid: &'static str,
    pub delay: i32,
}

/// One spawner assignment in a drain-ready effects
/// set: `pos` + namespaced `entity` id verbatim from
/// Horizon (e.g. `minecraft:zombie`). Re-exported so
/// the worldgen/server drain names the type from
/// `features` (the queue's owner) instead of reaching
/// into `live48::cave`; identical type, no conversion
/// (and no field) is lost at the boundary.
pub use crate::live48::cave::SpawnerAssignment
    as FeatureSpawnerAssignment;
/// One loot assignment in a drain-ready effects set:
/// `pos` + namespaced `table` id + the exact `seed`
/// (`next_long`) Horizon drew. Same re-export
/// contract as [`FeatureSpawnerAssignment`].
pub use crate::live48::cave::LootAssignment
    as FeatureLootAssignment;

/// Side effects Horizon requested while placing a
/// feature, in call order: scheduled block/fluid
/// ticks, postprocessing marks and block-entity
/// spawner/loot assignments (vanilla runs
/// postprocessing for e.g. sculk vein / disk cells
/// after decoration; a caller with no postprocessing
/// pass must still not pretend the marks happened —
/// they are reported, not applied here). This is the
/// exact set worldgen queues for
/// `take_feature_side_effects`; drain it whole or
/// via `take_spawners` / `take_loot`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HorizonFeatureSideEffects {
    pub block_ticks: Vec<ScheduledBlockTick>,
    pub fluid_ticks: Vec<ScheduledFluidTick>,
    pub postprocessing: Vec<(i32, i32, i32)>,
    /// Spawner mob assignments Horizon requested
    /// (monster room), recorded by
    /// `live48::cave::CaveSideEffectWorld`; stamp as
    /// the spawner block entity's mob at `pos`.
    /// At most one per position (last-wins, see
    /// `absorb_cave_side_effects`).
    pub spawners: Vec<FeatureSpawnerAssignment>,
    /// Loot-table assignments Horizon requested
    /// (monster-room chest:
    /// `minecraft:chests/simple_dungeon` + the one
    /// `next_long` seed Horizon drew); stamp table+seed
    /// on the chest block entity at `pos`.
    /// At most one per position (last-wins).
    pub loot: Vec<FeatureLootAssignment>,
}

impl HorizonFeatureSideEffects {
    /// Nothing recorded in any lane.
    pub fn is_empty(&self) -> bool {
        self.block_ticks.is_empty()
            && self.fluid_ticks.is_empty()
            && self.postprocessing.is_empty()
            && self.spawners.is_empty()
            && self.loot.is_empty()
    }

    /// Drain only the spawner assignments (pos +
    /// entity, call order), leaving ticks/marks/loot
    /// queued. A second drain returns empty, so a
    /// drainer can never stamp one mob twice.
    pub fn take_spawners(&mut self)
        -> Vec<FeatureSpawnerAssignment>
    {
        std::mem::take(&mut self.spawners)
    }

    /// Drain only the loot assignments (pos + table
    /// + seed, call order), leaving the rest queued.
    /// A second drain returns empty.
    pub fn take_loot(&mut self)
        -> Vec<FeatureLootAssignment>
    {
        std::mem::take(&mut self.loot)
    }

    /// Merge the cave wrapper's recorded spawner/loot
    /// into this set. Merge, never assign: an
    /// assignment already recorded here must not be
    /// overwritten away by the cave set (the old
    /// `effects.spawners = cave.spawners` dropped any
    /// inner recording wholesale). A repeated position
    /// replaces in place (last-wins block-entity
    /// semantics, matching `live48::cave` and
    /// worldgen's queue), so the drained set holds at
    /// most one spawner and one loot per position.
    pub fn absorb_cave_side_effects(
        &mut self,
        cave: crate::live48::cave::CaveSideEffects,
    ) {
        for spawner in cave.spawners {
            match self.spawners.iter_mut()
                .find(|a| a.pos == spawner.pos)
            {
                Some(slot) => *slot = spawner,
                None => self.spawners.push(spawner),
            }
        }
        for loot in cave.loot {
            match self.loot.iter_mut()
                .find(|a| a.pos == loot.pos)
            {
                Some(slot) => *slot = loot,
                None => self.loot.push(loot),
            }
        }
    }

    /// Plain (cells-only) entries call this before
    /// discarding effects: ticks/marks are their
    /// documented discard, but a spawner mob or loot
    /// table+seed has no cells-only representation —
    /// dropping it stamps a mob-less spawner /
    /// loot-less chest with no signal. Error instead,
    /// naming the `_with_effects` route, so the loss
    /// can never happen silently. (No production
    /// caller dispatches a monster room through a
    /// plain entry; worldgen uses the preset.)
    fn reject_discarded_spawner_loot(
        &self, entry: &str,
    ) -> Result<(), String> {
        if self.spawners.is_empty() && self.loot.is_empty() {
            return Ok(());
        }
        Err(format!(
            "{entry} would discard {} spawner and {} loot assignment(s); use the _with_effects entry (or horizon_monster_room_cells) and stamp/drain the effects",
            self.spawners.len(), self.loot.len()))
    }
}

// Palette block classes (property flags + occlusion shape).
const VEG_FULL: u8 = 1; // solid + can-occlude + full shape
const VEG_REPLACEABLE: u8 = 2;
const VEG_LIQUID: u8 = 4;
const VEG_SOLID: u8 = 8; // force-solid, no occlusion

type VegProps = &'static [(&'static str, &'static [&'static str])];
const VEG_NONE: VegProps = &[];
const VEG_AXIS: VegProps = &[("axis", &["y", "x", "z"])];
const VEG_LEAF: VegProps = &[
    ("distance", &["7", "1", "2", "3", "4", "5", "6"]),
    ("persistent", &["false", "true"]),
    ("waterlogged", &["false", "true"]),
];
const VEG_SNOWY: VegProps = &[("snowy", &["false", "true"])];
const VEG_WATERLOGGED: VegProps =
    &[("waterlogged", &["false", "true"])];
const VEG_HALF: VegProps = &[("half", &["lower", "upper"])];
const VEG_FACING: VegProps =
    &[("facing", &["north", "south", "west", "east"])];
const VEG_FACING_WL: VegProps = &[
    ("facing", &["north", "south", "west", "east"]),
    ("waterlogged", &["false", "true"]),
];
/// Six-direction facing (amethyst buds/cluster: vanilla
/// default `facing=up`; Horizon's geode only reorients
/// a bud when `facing` has all 6 values).
const VEG_FACING6_WL: VegProps = &[
    ("facing", &["up", "down", "north", "south",
                 "east", "west"]),
    ("waterlogged", &["false", "true"]),
];
const VEG_AGE16: VegProps = &[("age", &[
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10",
    "11", "12", "13", "14", "15",
])];
/// Weeping/twisting vines: vanilla age 0..=25 (Horizon
/// writes the hanging tip at 23..=25); AGE16 here made
/// `with(age=23..25)` InvalidState and deleted the whole
/// crimson huge_fungus stamp.
const VEG_AGE26: VegProps = &[("age", &[
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10",
    "11", "12", "13", "14", "15", "16", "17", "18", "19",
    "20", "21", "22", "23", "24", "25",
])];
const VEG_LEVEL: VegProps = &[("level", &[
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10",
    "11", "12", "13", "14", "15",
])];
const VEG_MULTIFACE: VegProps = &[
    ("down", &["false", "true"]),
    ("east", &["false", "true"]),
    ("north", &["false", "true"]),
    ("south", &["false", "true"]),
    ("up", &["false", "true"]),
    ("waterlogged", &["false", "true"]),
    ("west", &["false", "true"]),
];
const VEG_VINE: VegProps = &[
    ("east", &["false", "true"]),
    ("north", &["false", "true"]),
    ("south", &["false", "true"]),
    ("up", &["false", "true"]),
    ("west", &["false", "true"]),
];
const VEG_MUSHROOM_BLOCK: VegProps = &[
    ("down", &["true", "false"]),
    ("east", &["true", "false"]),
    ("north", &["true", "false"]),
    ("south", &["true", "false"]),
    ("up", &["true", "false"]),
    ("west", &["true", "false"]),
];

/// Static palette rows: (short name, properties, class).
/// Default state = first value of every property. Species
/// logs/leaves/wood/saplings are added programmatically in
/// `build_veg_palette`.
const VEG_BLOCKS: &[(&str, VegProps, u8)] = &[
    ("air", VEG_NONE, VEG_REPLACEABLE),
    ("cave_air", VEG_NONE, VEG_REPLACEABLE),
    ("void_air", VEG_NONE, VEG_REPLACEABLE),
    ("stone", VEG_NONE, VEG_FULL),
    ("cobblestone", VEG_NONE, VEG_FULL),
    ("mossy_cobblestone", VEG_NONE, VEG_FULL),
    ("granite", VEG_NONE, VEG_FULL),
    ("diorite", VEG_NONE, VEG_FULL),
    ("andesite", VEG_NONE, VEG_FULL),
    // Polished / deepslate-brick family: BDS moss-patch
    // replaceable and sculk-vein can_be_placed_on lists
    // name these; palette-absent, live48 vegetation had
    // to omit them (its pass-6 header) and a reader
    // answering them read as stone.
    ("polished_granite", VEG_NONE, VEG_FULL),
    ("polished_diorite", VEG_NONE, VEG_FULL),
    ("polished_andesite", VEG_NONE, VEG_FULL),
    ("cobbled_deepslate", VEG_NONE, VEG_FULL),
    ("polished_deepslate", VEG_NONE, VEG_FULL),
    ("deepslate_bricks", VEG_NONE, VEG_FULL),
    ("cracked_deepslate_bricks", VEG_NONE, VEG_FULL),
    ("deepslate_tiles", VEG_NONE, VEG_FULL),
    ("cracked_deepslate_tiles", VEG_NONE, VEG_FULL),
    ("tuff", VEG_NONE, VEG_FULL),
    ("calcite", VEG_NONE, VEG_FULL),
    ("deepslate", VEG_AXIS, VEG_FULL),
    ("bedrock", VEG_NONE, VEG_FULL),
    ("obsidian", VEG_NONE, VEG_FULL),
    ("end_stone", VEG_NONE, VEG_FULL),
    ("netherrack", VEG_NONE, VEG_FULL),
    ("soul_sand", VEG_NONE, VEG_FULL),
    ("soul_soil", VEG_NONE, VEG_FULL),
    ("basalt", VEG_AXIS, VEG_FULL),
    ("smooth_basalt", VEG_NONE, VEG_FULL),
    ("blackstone", VEG_NONE, VEG_FULL),
    ("glowstone", VEG_NONE, VEG_FULL),
    ("magma_block", VEG_NONE, VEG_FULL),
    ("bone_block", VEG_AXIS, VEG_FULL),
    ("dripstone_block", VEG_NONE, VEG_FULL),
    ("pointed_dripstone", &[
        ("thickness", &["tip", "tip_merge", "frustum",
                        "middle", "base"]),
        ("vertical_direction", &["up", "down"]),
        ("waterlogged", &["false", "true"]),
    ], VEG_SOLID),
    ("amethyst_block", VEG_NONE, VEG_FULL),
    ("budding_amethyst", VEG_NONE, VEG_FULL),
    ("amethyst_cluster", VEG_FACING6_WL, VEG_SOLID),
    ("large_amethyst_bud", VEG_FACING6_WL, VEG_SOLID),
    ("medium_amethyst_bud", VEG_FACING6_WL, VEG_SOLID),
    ("small_amethyst_bud", VEG_FACING6_WL, VEG_SOLID),
    ("sculk", VEG_NONE, VEG_FULL),
    ("sculk_catalyst", &[("bloom", &["false", "true"])],
     VEG_FULL),
    ("sculk_shrieker", &[
        ("can_summon", &["false", "true"]),
        ("shrieking", &["false", "true"]),
        ("waterlogged", &["false", "true"]),
    ], VEG_FULL),
    ("sculk_sensor", &[
        ("power", &["0", "1", "2", "3", "4", "5", "6", "7",
                    "8", "9", "10", "11", "12", "13", "14",
                    "15"]),
        ("sculk_sensor_phase", &["inactive", "active",
                                 "cooldown"]),
        ("waterlogged", &["false", "true"]),
    ], VEG_SOLID),
    ("chest", &[
        ("facing", &["north", "south", "west", "east"]),
        ("type", &["single", "left", "right"]),
        ("waterlogged", &["false", "true"]),
    ], VEG_SOLID),
    ("spawner", VEG_NONE, VEG_FULL),
    ("water", VEG_LEVEL, VEG_LIQUID | VEG_REPLACEABLE),
    ("lava", VEG_LEVEL, VEG_LIQUID),
    ("ice", VEG_NONE, VEG_FULL),
    ("packed_ice", VEG_NONE, VEG_FULL),
    ("blue_ice", VEG_NONE, VEG_FULL),
    ("snow_block", VEG_NONE, VEG_FULL),
    ("snow_layer", &[("layers", &["1", "2", "3", "4", "5",
                                   "6", "7", "8"])],
     VEG_REPLACEABLE),
    ("powder_snow", VEG_NONE, VEG_SOLID),
    // Soils / ground.
    ("dirt", VEG_NONE, VEG_FULL),
    ("grass_block", VEG_SNOWY, VEG_FULL),
    ("podzol", VEG_SNOWY, VEG_FULL),
    ("mycelium", VEG_SNOWY, VEG_FULL),
    ("coarse_dirt", VEG_NONE, VEG_FULL),
    ("rooted_dirt", VEG_NONE, VEG_FULL),
    ("moss_block", VEG_NONE, VEG_FULL),
    ("pale_moss_block", VEG_NONE, VEG_FULL),
    ("mud", VEG_NONE, VEG_FULL),
    ("muddy_mangrove_roots", VEG_AXIS, VEG_FULL),
    ("mangrove_roots", VEG_WATERLOGGED, VEG_SOLID),
    ("clay", VEG_NONE, VEG_FULL),
    ("sand", VEG_NONE, VEG_FULL),
    ("red_sand", VEG_NONE, VEG_FULL),
    ("gravel", VEG_NONE, VEG_FULL),
    ("farmland", &[("moisture", &["0", "1", "2", "3", "4",
                                   "5", "6", "7"])],
     VEG_FULL),
    ("dirt_path", VEG_NONE, VEG_FULL),
    ("crimson_nylium", VEG_NONE, VEG_FULL),
    ("warped_nylium", VEG_NONE, VEG_FULL),
    ("sponge", VEG_NONE, VEG_FULL),
    ("wet_sponge", VEG_NONE, VEG_FULL),
    ("pumpkin", VEG_NONE, VEG_FULL),
    ("melon", VEG_NONE, VEG_FULL),
    ("hay_block", VEG_AXIS, VEG_FULL),
    ("mushroom_stem", VEG_AXIS, VEG_FULL),
    ("brown_mushroom_block", VEG_MUSHROOM_BLOCK, VEG_FULL),
    ("red_mushroom_block", VEG_MUSHROOM_BLOCK, VEG_FULL),
    ("shroomlight", VEG_NONE, VEG_FULL),
    ("nether_wart_block", VEG_NONE, VEG_FULL),
    ("warped_wart_block", VEG_NONE, VEG_FULL),
    // Tree-attached / decorator blocks.
    ("vine", VEG_VINE, VEG_REPLACEABLE),
    ("glow_lichen", VEG_MULTIFACE, VEG_REPLACEABLE),
    ("sculk_vein", VEG_MULTIFACE, VEG_REPLACEABLE),
    ("resin_clump", VEG_MULTIFACE, VEG_REPLACEABLE),
    // Lush-cave plants (palette lane 2026-12-16: these
    // rows were missing, so worldgen's clay-pool /
    // dripleaf / cave-vine / spore-blossom puts stayed
    // local and any configured feature naming them
    // failed Horizon decode, while a reader answering
    // their Bedrock names read as stone). Java property
    // sets; defaults are the first value of each.
    ("small_dripleaf", &[
        ("facing", &["north", "south", "west", "east"]),
        ("half", &["lower", "upper"]),
        ("waterlogged", &["false", "true"]),
    ], VEG_REPLACEABLE),
    ("big_dripleaf", &[
        ("facing", &["north", "south", "west", "east"]),
        ("tilt", &["none", "unstable", "partial", "full"]),
        ("waterlogged", &["false", "true"]),
    ], VEG_REPLACEABLE),
    ("big_dripleaf_stem", VEG_FACING_WL, VEG_REPLACEABLE),
    // Age carries "26" past the Java max 25: BDS
    // `cave_vine_feature.json` draws head age
    // Uniform(17, 26), and Horizon's randomized_int
    // provider rejects a drawn value with no palette
    // state (InvalidPropertyValue, whole feature
    // lost). The extra state accepts the draw;
    // `HorizonVegWorld::outcome` clamps it back to
    // "25" so no cell leaving this path carries an
    // age past the Java/Bedrock max.
    ("cave_vines", &[
        ("age", &[
            "0", "1", "2", "3", "4", "5", "6", "7", "8",
            "9", "10", "11", "12", "13", "14", "15", "16",
            "17", "18", "19", "20", "21", "22", "23",
            "24", "25", "26",
        ]),
        ("berries", &["false", "true"]),
    ], VEG_REPLACEABLE),
    ("cave_vines_plant", &[("berries", &["false", "true"])],
     VEG_REPLACEABLE),
    ("spore_blossom", VEG_NONE, VEG_REPLACEABLE),
    ("cocoa", &[
        ("age", &["0", "1", "2"]),
        ("facing", &["north", "south", "west", "east"]),
    ], VEG_SOLID),
    ("bee_nest", VEG_FACING, VEG_FULL),
    ("beehive", &[
        ("facing", &["north", "south", "west", "east"]),
        ("honey_level", &["0", "1", "2", "3", "4", "5"]),
    ], VEG_FULL),
    ("mangrove_propagule", &[
        ("age", &["0", "1", "2", "3", "4"]),
        ("hanging", &["false", "true"]),
        ("stage", &["0", "1"]),
        ("waterlogged", &["false", "true"]),
    ], VEG_REPLACEABLE),
    ("hanging_roots", VEG_WATERLOGGED, VEG_REPLACEABLE),
    ("pale_hanging_moss", &[("tip", &["false", "true"])],
     VEG_REPLACEABLE),
    ("creaking_heart", &[
        ("axis", &["y", "x", "z"]),
        ("creaking_heart_state",
         &["inactive", "dormant", "awake"]),
        ("natural", &["false", "true"]),
    ], VEG_FULL),
    ("shelf_mushroom", &[
        ("facing", &["north", "south", "west", "east"]),
        ("waterlogged", &["false", "true"]),
    ], VEG_SOLID),
    ("moss_carpet", VEG_NONE, VEG_REPLACEABLE),
    ("pink_petals", &[
        ("facing", &["north", "south", "west", "east"]),
        ("flower_amount", &["1", "2", "3", "4"]),
    ], VEG_REPLACEABLE),
    ("leaf_litter", &[
        ("facing", &["north", "south", "west", "east"]),
        ("segment_amount", &["1", "2", "3", "4"]),
    ], VEG_REPLACEABLE),
    ("wildflowers", &[
        ("facing", &["north", "south", "west", "east"]),
        ("flower_amount", &["1", "2", "3", "4"]),
    ], VEG_REPLACEABLE),
    // Ground plants.
    ("short_grass", VEG_NONE, VEG_REPLACEABLE),
    ("tall_grass", VEG_HALF, VEG_REPLACEABLE),
    ("fern", VEG_NONE, VEG_REPLACEABLE),
    ("large_fern", VEG_HALF, VEG_REPLACEABLE),
    ("dead_bush", VEG_NONE, VEG_REPLACEABLE),
    ("bush", VEG_NONE, VEG_REPLACEABLE),
    ("short_dry_grass", VEG_NONE, VEG_REPLACEABLE),
    ("tall_dry_grass", VEG_NONE, VEG_REPLACEABLE),
    ("firefly_bush", VEG_NONE, VEG_REPLACEABLE),
    ("cactus_flower", VEG_NONE, VEG_REPLACEABLE),
    ("azalea", VEG_NONE, VEG_REPLACEABLE),
    ("flowering_azalea", VEG_NONE, VEG_REPLACEABLE),
    ("dandelion", VEG_NONE, VEG_REPLACEABLE),
    ("poppy", VEG_NONE, VEG_REPLACEABLE),
    ("blue_orchid", VEG_NONE, VEG_REPLACEABLE),
    ("allium", VEG_NONE, VEG_REPLACEABLE),
    ("azure_bluet", VEG_NONE, VEG_REPLACEABLE),
    ("red_tulip", VEG_NONE, VEG_REPLACEABLE),
    ("orange_tulip", VEG_NONE, VEG_REPLACEABLE),
    ("white_tulip", VEG_NONE, VEG_REPLACEABLE),
    ("pink_tulip", VEG_NONE, VEG_REPLACEABLE),
    ("oxeye_daisy", VEG_NONE, VEG_REPLACEABLE),
    ("cornflower", VEG_NONE, VEG_REPLACEABLE),
    ("lily_of_the_valley", VEG_NONE, VEG_REPLACEABLE),
    ("wither_rose", VEG_NONE, VEG_REPLACEABLE),
    ("torchflower", VEG_NONE, VEG_REPLACEABLE),
    ("eyeblossom", VEG_NONE, VEG_REPLACEABLE),
    ("closed_eyeblossom", VEG_NONE, VEG_REPLACEABLE),
    ("open_eyeblossom", VEG_NONE, VEG_REPLACEABLE),
    ("sunflower", VEG_HALF, VEG_REPLACEABLE),
    ("lilac", VEG_HALF, VEG_REPLACEABLE),
    ("rose_bush", VEG_HALF, VEG_REPLACEABLE),
    ("peony", VEG_HALF, VEG_REPLACEABLE),
    ("pitcher_plant", &[
        ("age", &["0", "1", "2", "3", "4"]),
        ("half", &["lower", "upper"]),
    ], VEG_REPLACEABLE),
    ("sweet_berry_bush", &[("age", &["0", "1", "2", "3"])],
     VEG_REPLACEABLE),
    ("brown_mushroom", VEG_NONE, VEG_REPLACEABLE),
    ("red_mushroom", VEG_NONE, VEG_REPLACEABLE),
    ("crimson_fungus", VEG_NONE, VEG_REPLACEABLE),
    ("warped_fungus", VEG_NONE, VEG_REPLACEABLE),
    ("nether_sprouts", VEG_NONE, VEG_REPLACEABLE),
    ("crimson_roots", VEG_NONE, VEG_REPLACEABLE),
    ("warped_roots", VEG_NONE, VEG_REPLACEABLE),
    ("weeping_vines", VEG_AGE26, VEG_REPLACEABLE),
    ("weeping_vines_plant", VEG_NONE, VEG_REPLACEABLE),
    ("twisting_vines", VEG_AGE26, VEG_REPLACEABLE),
    ("twisting_vines_plant", VEG_NONE, VEG_REPLACEABLE),
    ("nether_wart", &[("age", &["0", "1", "2", "3"])],
     VEG_REPLACEABLE),
    ("cactus", VEG_AGE16, VEG_SOLID),
    ("sugar_cane", VEG_AGE16, VEG_REPLACEABLE),
    ("bamboo", &[
        ("age", &["0", "1"]),
        ("leaves", &["none", "small", "large"]),
        ("stage", &["0", "1"]),
    ], VEG_REPLACEABLE),
    ("bamboo_sapling", VEG_NONE, VEG_REPLACEABLE),
    ("chorus_plant", &[
        ("down", &["false", "true"]),
        ("east", &["false", "true"]),
        ("north", &["false", "true"]),
        ("south", &["false", "true"]),
        ("up", &["false", "true"]),
        ("west", &["false", "true"]),
    ], VEG_SOLID),
    ("chorus_flower", &[("age", &["0", "1", "2", "3", "4",
                                   "5"])], VEG_SOLID),
    // Underwater vegetation.
    ("seagrass", VEG_NONE, VEG_REPLACEABLE),
    ("tall_seagrass", VEG_HALF, VEG_REPLACEABLE),
    ("kelp", &[("age", &[
        "0", "1", "2", "3", "4", "5", "6", "7", "8", "9",
        "10", "11", "12", "13", "14", "15", "16", "17",
        "18", "19", "20", "21", "22", "23", "24", "25",
    ])], VEG_REPLACEABLE),
    ("kelp_plant", VEG_NONE, VEG_REPLACEABLE),
    ("lily_pad", VEG_NONE, VEG_REPLACEABLE),
    ("bubble_column", &[("drag", &["false", "true"])],
     VEG_REPLACEABLE),
    ("fire", &[
        ("age", &["0", "1", "2", "3", "4", "5", "6", "7",
                   "8", "9", "10", "11", "12", "13", "14",
                   "15"]),
        ("east", &["false", "true"]),
        ("north", &["false", "true"]),
        ("south", &["false", "true"]),
        ("up", &["false", "true"]),
        ("west", &["false", "true"]),
    ], VEG_REPLACEABLE),
    ("soul_fire", VEG_NONE, VEG_REPLACEABLE),
];

/// Tree species with log/leaves/wood/sapling in the palette.
const VEG_SPECIES: &[&str] = &[
    "oak", "birch", "spruce", "jungle", "acacia",
    "dark_oak", "pale_oak", "cherry", "mangrove",
];

struct VegPalette {
    /// (short name, properties) per state id, in registry
    /// order — the ids decoded Horizon features carry.
    states: Vec<(&'static str,
                 Vec<(&'static str, &'static str)>)>,
    flags: Vec<u8>,
    /// `palette_state_sturdy` answer per state id,
    /// precomputed once at build: the height scan and
    /// the sturdy/attachment queries ask per cell, and
    /// recomputing it formatted `name[k=v,...]` (three
    /// allocations) and re-parsed it on every call.
    sturdy: Vec<bool>,
    /// `palette_state_face_sturdy` answer per state id
    /// (sturdy, except dirt/grass path).
    face_sturdy: Vec<bool>,
    defaults: HashMap<&'static str, u32>,
    by_name: HashMap<&'static str, Vec<u32>>,
    /// `defaults["air"]` / `defaults["stone"]`,
    /// cached as fields: `read_id` answers every
    /// absent cell (the common case in sparse
    /// snapshots and height scans) with air and
    /// every unknown name with stone, and each
    /// answer used to pay a `HashMap<&str, _>`
    /// string hash for a constant id.
    air_id: u32,
    stone_id: u32,
    /// `defaults["snow_layer"]` /
    /// `defaults["snow_block"]`, cached as fields
    /// like air/stone: `veg_state_id` answers every
    /// snow read (full layers as the block, fewer/
    /// bare as the layer) and every malformed name
    /// (the layer sentinel) with one of these
    /// constant ids, and each answer used to pay a
    /// `HashMap<&str, _>` string hash for it.
    snow_layer_id: u32,
    snow_block_id: u32,
}

fn build_veg_palette() -> VegPalette {
    let mut rows: Vec<(&'static str, VegProps, u8)> =
        VEG_BLOCKS.to_vec();
    // Species rows need leaked names (built once per
    // thread, a few dozen short strings).
    let leak = |s: String| -> &'static str {
        Box::leak(s.into_boxed_str())
    };
    for species in VEG_SPECIES {
        rows.push((leak(format!("{species}_log")),
                   VEG_AXIS, VEG_FULL));
        rows.push((leak(format!("{species}_wood")),
                   VEG_AXIS, VEG_FULL));
        rows.push((leak(format!("stripped_{species}_log")),
                   VEG_AXIS, VEG_FULL));
        rows.push((leak(format!("{species}_leaves")),
                   VEG_LEAF, 0));
        rows.push((leak(format!("{species}_sapling")),
                   &[("stage", &["0", "1"])],
                   VEG_REPLACEABLE));
    }
    for name in ["azalea_leaves", "flowering_azalea_leaves"] {
        rows.push((name, VEG_LEAF, 0));
    }
    for name in ["crimson_stem", "warped_stem",
                 "crimson_hyphae", "warped_hyphae",
                 "stripped_crimson_stem",
                 "stripped_warped_stem"] {
        rows.push((name, VEG_AXIS, VEG_FULL));
    }
    for coral in ["tube", "brain", "bubble", "fire", "horn"] {
        rows.push((leak(format!("{coral}_coral_block")),
                   VEG_NONE, VEG_FULL));
        rows.push((leak(format!("dead_{coral}_coral_block")),
                   VEG_NONE, VEG_FULL));
        rows.push((leak(format!("{coral}_coral")),
                   VEG_WATERLOGGED, VEG_REPLACEABLE));
        rows.push((leak(format!("dead_{coral}_coral")),
                   VEG_WATERLOGGED, VEG_REPLACEABLE));
        rows.push((leak(format!("{coral}_coral_fan")),
                   VEG_WATERLOGGED, VEG_REPLACEABLE));
        rows.push((leak(format!("dead_{coral}_coral_fan")),
                   VEG_WATERLOGGED, VEG_REPLACEABLE));
        rows.push((leak(format!("{coral}_coral_wall_fan")),
                   VEG_FACING_WL, VEG_REPLACEABLE));
        rows.push((leak(format!("dead_{coral}_coral_wall_fan")),
                   VEG_FACING_WL, VEG_REPLACEABLE));
    }
    // Pale moss carpet: all 2*3^4 states, mandatory for
    // BlockPlacementBindings even when never placed.
    let mut states = Vec::new();
    let mut flags = Vec::new();
    let mut defaults: HashMap<&'static str, u32> =
        HashMap::new();
    let mut by_name: HashMap<&'static str, Vec<u32>> =
        HashMap::new();
    let push = |name: &'static str,
                    props: Vec<(&'static str, &'static str)>,
                    class: u8,
                    is_default: bool,
                    states: &mut Vec<(&'static str,
                        Vec<(&'static str, &'static str)>)>,
                    flags: &mut Vec<u8>,
                    defaults: &mut HashMap<&'static str, u32>,
                    by_name: &mut HashMap<&'static str,
                        Vec<u32>>| {
        let id = states.len() as u32;
        if is_default {
            defaults.entry(name).or_insert(id);
        }
        by_name.entry(name).or_default().push(id);
        states.push((name, props));
        flags.push(class);
    };
    for (name, props, class) in rows {
        // Cartesian product, first value of each property
        // is the default state.
        let mut combos: Vec<Vec<(&'static str,
                                 &'static str)>> =
            vec![Vec::new()];
        for (key, values) in props {
            let mut next = Vec::new();
            for combo in &combos {
                for value in *values {
                    let mut c = combo.clone();
                    c.push((key, value));
                    next.push(c);
                }
            }
            combos = next;
        }
        for combo in combos {
            let is_default = combo.iter().zip(props.iter())
                .all(|((_, v), (_, values))| *v == values[0]);
            push(name, combo, class, is_default,
                 &mut states, &mut flags, &mut defaults,
                 &mut by_name);
        }
    }
    for bottom in ["true", "false"] {
        for code in 0..81usize {
            let mut n = code;
            let mut props = vec![("bottom", bottom)];
            for side in ["north", "east", "south", "west"] {
                props.push((side,
                    ["none", "low", "tall"][n % 3]));
                n /= 3;
            }
            let is_default = bottom == "true" && code == 0;
            push("pale_moss_carpet", props, VEG_REPLACEABLE,
                 is_default, &mut states, &mut flags,
                 &mut defaults, &mut by_name);
        }
    }
    let sturdy: Vec<bool> = states.iter()
        .map(|(name, props)| {
            palette_state_sturdy_uncached(name, props)
        }).collect();
    let face_sturdy: Vec<bool> = states.iter()
        .zip(&sturdy)
        .map(|((name, _), &sturdy)| {
            sturdy && !matches!(*name,
                "dirt_path" | "grass_path")
        }).collect();
    let air_id = defaults["air"];
    let stone_id = defaults["stone"];
    let snow_layer_id = defaults["snow_layer"];
    let snow_block_id = defaults["snow_block"];
    VegPalette {
        states, flags, sturdy, face_sturdy,
        defaults, by_name, air_id, stone_id,
        snow_layer_id, snow_block_id,
    }
}

thread_local! {
    static VEG_PALETTE: std::cell::RefCell<
        Option<std::rc::Rc<VegPalette>>> =
        const { std::cell::RefCell::new(None) };
    // `Rc` values: a cache hit used to deep-clone
    // the whole decoded definition (nested configs,
    // strings, vecs -- a tree definition is the big
    // one) on every dispatch, per attempt per chunk,
    // only for callers to read it through `&`. The
    // definition is immutable after decode and every
    // consumer takes `&FeatureDefinition` /
    // `&PlacedFeatureDefinition` (deref coercion /
    // autoderef), so sharing the one cached decode
    // behind `Rc` is exact; a hit is now a refcount
    // bump. Thread-local, like the palette, so no
    // atomic refcount is paid either.
    static VEG_FEATURES: std::cell::RefCell<HashMap<String,
        std::rc::Rc<horizon_world::worldgen::
            feature_graph::FeatureDefinition>>> =
        std::cell::RefCell::new(HashMap::new());
    static VEG_PLACED_FEATURES: std::cell::RefCell<
        HashMap<String,
            std::rc::Rc<horizon_world::worldgen::
                feature_graph::PlacedFeatureDefinition>>> =
        std::cell::RefCell::new(HashMap::new());
}

fn veg_palette() -> std::rc::Rc<VegPalette> {
    VEG_PALETTE.with(|cell| {
        if let Some(palette) = cell.borrow().as_ref() {
            return palette.clone();
        }
        let palette =
            std::rc::Rc::new(build_veg_palette());
        *cell.borrow_mut() = Some(palette.clone());
        palette
    })
}

/// Sturdy classification for an external adapter
/// name+state answer (`snow_layer[layers=8]`, bare
/// `stone`, `minecraft:hay_block[axis=y]`), split by
/// live48 `parse_pile_reader_name_state`. Malformed
/// bracket form fails closed: non-sturdy, never the
/// stone default. Snow (`snow` / `snow_layer`) is
/// sturdy only at a full 8 layers (Java `layers=8`,
/// Bedrock `height=7`); bare or fewer-layer snow is
/// not support. This is the solid answer
/// (heightmap/survives/collision): dirt path
/// still blocks motion here, and only the
/// face-sturdy query below refuses it. Other
/// names keep the name-based `is_sturdy` rule,
/// leaves excluded as before.
fn adapter_name_state_sturdy(name: &str) -> bool {
    let Some((short, state)) = crate::live48::
        block_pile::parse_pile_reader_name_state(name)
    else {
        return false;
    };
    if matches!(short, "snow" | "snow_layer") {
        return state.is_some_and(|state| {
            state.split(',').any(|kv| {
                kv == "layers=8" || kv == "height=7"
            })
        });
    }
    is_sturdy(short) && !short.ends_with("_leaves")
}

/// Sturdy classification for a palette state id: the
/// state's name+properties go through
/// `adapter_name_state_sturdy`, so an overlay
/// `snow_layer[layers=8]` supports and fewer layers
/// do not. An unknown state id fails closed
/// (non-sturdy), never sturdy stone.
fn palette_state_sturdy(
    palette: &VegPalette, id: u32,
) -> bool {
    palette.sturdy.get(id as usize)
        .copied().unwrap_or(false)
}

/// The one name+state sturdy classifier, run once per
/// palette state at build time to fill
/// `VegPalette::sturdy`; per-cell queries read the
/// table instead of re-formatting and re-parsing
/// `name[k=v,...]` on every call.
fn palette_state_sturdy_uncached(
    name: &str, props: &[(&str, &str)],
) -> bool {
    if props.is_empty() {
        return adapter_name_state_sturdy(name);
    }
    let state = props.iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>().join(",");
    adapter_name_state_sturdy(
        &format!("{name}[{state}]"))
}

/// Face-sturdy classification for a palette state
/// id: `palette_state_sturdy` (solid / heightmap /
/// collision) except dirt path, whose 15/16-high
/// shape has no full sturdy face in vanilla.
/// Horizon's block_pile walk is
/// `isFaceSturdy(below, UP) || (is(DIRT_PATH) &&
/// nextBoolean())`, so answering path as
/// face-sturdy short-circuited the coin flip and
/// every pile stood on path like stone (dirt_path
/// cell counts exactly equalled the stone/grass
/// controls). Heightmap, survives and collision
/// keep the solid answer above; only face queries
/// (`state_face_sturdy`, attachment) use this.
fn palette_state_face_sturdy(
    palette: &VegPalette, id: u32,
) -> bool {
    palette.face_sturdy.get(id as usize)
        .copied().unwrap_or(false)
}

/// Palette state id for a caller block name (short or
/// `minecraft:`-prefixed, a few Bedrock aliases,
/// optional `[state]`). The name+state is split by
/// live48 `parse_pile_reader_name_state`: malformed
/// form fails closed to the non-sturdy `snow_layer`
/// sentinel, never stone; snow is sturdy only at a
/// full 8 layers, answered as palette `snow_block`
/// (fewer/bare as `snow_layer`), so name-only readers
/// cannot re-read full snow as the layer or a thin
/// layer as support. A well-formed state matching a
/// palette state resolves to that exact state;
/// otherwise the short name's default applies.
/// Unknown well-formed names still read as stone
/// (conservative obstacle).
fn veg_state_id(palette: &VegPalette, name: &str) -> u32 {
    let Some((short, state)) = crate::live48::
        block_pile::parse_pile_reader_name_state(name)
    else {
        return palette.snow_layer_id;
    };
    if matches!(short, "snow" | "snow_layer") {
        // The snow arm of `adapter_name_state_sturdy`
        // on the state already parsed above: that
        // call re-parsed the whole name+state only
        // to re-derive this same `state`, and the
        // answer then paid a `defaults[..]` string
        // hash for a constant id (now the cached
        // fields, as for air/stone). Same verdict:
        // full snow (Java `layers=8`, Bedrock
        // `height=7`) is the block, else the layer.
        let full = state.is_some_and(|state| {
            state.split(',').any(|kv| {
                kv == "layers=8" || kv == "height=7"
            })
        });
        return if full {
            palette.snow_block_id
        } else {
            palette.snow_layer_id
        };
    }
    let short = match short {
        "deadbush" => "dead_bush",
        "waterlily" => "lily_pad",
        "reeds" => "sugar_cane",
        "grass" => "short_grass",
        "flowing_water" => "water",
        "flowing_lava" => "lava",
        // Bedrock name for Java `spawner` (worldgen's
        // local dungeon stamps `mob_spawner`).
        "mob_spawner" => "spawner",
        // Bedrock names for palette blocks; unaliased
        // they read as stone (snow layer / flowering
        // azalea leaves as a full obstacle).
        "grass_path" => "dirt_path",
        "melon_block" => "melon",
        "azalea_leaves_flowered" =>
            "flowering_azalea_leaves",
        // Bedrock lush-cave names for the palette rows
        // above; unaliased they read as stone (a cave
        // vine as a full obstacle). The berries bit is
        // not carried by the name-only reader, so the
        // aliased cell reads berries=false (the Java
        // default) — classification only, never stamped.
        "small_dripleaf_block" => "small_dripleaf",
        "cave_vines_body_with_berries" =>
            "cave_vines_plant",
        "cave_vines_head_with_berries" => "cave_vines",
        other => other,
    };
    // Bare air/stone are the bulk of snapshot reads;
    // their ids are palette fields, not a string-hash
    // lookup. A `[state]` form still takes the exact
    // path below (and lands on the same default).
    if state.is_none() {
        match short {
            "air" => return palette.air_id,
            "stone" => return palette.stone_id,
            _ => {}
        }
    }
    if let Some(state) = state {
        if let Some(ids) = palette.by_name.get(short) {
            let wanted: Vec<(&str, &str)> = state
                .split(',')
                .filter_map(|kv| kv.split_once('='))
                .collect();
            if let Some(id) = ids.iter().copied()
                .find(|id| {
                    wanted.iter().all(|(key, value)| {
                        palette.states[*id as usize].1
                            .iter().any(|(k, v)| {
                                k == key && v == value
                            })
                    })
                })
            {
                return id;
            }
        }
    }
    palette.defaults.get(short).copied()
        .unwrap_or(palette.stone_id)
}

/// Tags Horizon's tree/vegetation classification and
/// datapack predicates read, over palette blocks only.
/// Built once per process: `block_matches_tag` asks per
/// placement-predicate cell, and rebuilding the whole
/// map (~200 formatted strings) on every query dwarfed
/// the lookup it fed.
fn veg_tags() -> &'static std::collections::BTreeMap<
    String, Vec<String>>
{
    static TAGS: std::sync::OnceLock<
        std::collections::BTreeMap<String,
            Vec<String>>> =
        std::sync::OnceLock::new();
    TAGS.get_or_init(build_veg_tags)
}

fn build_veg_tags() -> std::collections::BTreeMap<
    String, Vec<String>>
{
    let names = |list: &[&str]| -> Vec<String> {
        list.iter().map(|n| format!("minecraft:{n}"))
            .collect()
    };
    let mut leaves: Vec<String> = VEG_SPECIES.iter()
        .map(|s| format!("minecraft:{s}_leaves")).collect();
    leaves.push("minecraft:azalea_leaves".into());
    leaves.push("minecraft:flowering_azalea_leaves".into());
    let mut logs: Vec<String> = Vec::new();
    for s in VEG_SPECIES {
        logs.push(format!("minecraft:{s}_log"));
        logs.push(format!("minecraft:{s}_wood"));
        logs.push(format!("minecraft:stripped_{s}_log"));
    }
    for n in ["crimson_stem", "warped_stem",
              "crimson_hyphae", "warped_hyphae",
              "stripped_crimson_stem",
              "stripped_warped_stem", "mushroom_stem"] {
        logs.push(format!("minecraft:{n}"));
    }
    let mut replaceable_by_trees = leaves.clone();
    replaceable_by_trees
        .extend(names(REPLACEABLE_BY_TREES_EXTRA));
    for s in VEG_SPECIES {
        replaceable_by_trees
            .push(format!("minecraft:{s}_sapling"));
    }
    let mut tags = std::collections::BTreeMap::new();
    tags.insert("minecraft:leaves".into(), leaves);
    tags.insert("minecraft:logs".into(), logs.clone());
    tags.insert(
        "minecraft:prevents_nearby_leaf_decay".into(), logs);
    tags.insert("minecraft:replaceable_by_trees".into(),
                replaceable_by_trees);
    tags.insert("minecraft:replaceable_by_mushrooms".into(),
        names(&["short_grass", "fern", "dead_bush", "vine",
                "snow_layer", "brown_mushroom",
                "red_mushroom", "dandelion", "poppy"]));
    tags.insert("minecraft:base_stone_overworld".into(),
        names(&["stone", "granite", "diorite", "andesite",
                "tuff", "deepslate"]));
    tags.insert("minecraft:features_cannot_replace".into(),
        names(&["bedrock", "spawner", "chest"]));
    // Geode invalid blocks (palette subset of the
    // vanilla tag; air is checked separately by
    // Horizon's GeodeFeature).
    tags.insert("minecraft:geode_invalid_blocks".into(),
        names(&["bedrock", "water", "lava", "ice",
                "packed_ice", "blue_ice"]));
    tags.insert("minecraft:fire".into(),
                names(&["fire", "soul_fire"]));
    tags.insert(
        "minecraft:beneath_bamboo_podzol_replaceable".into(),
        names(&["grass_block", "dirt", "podzol",
                "coarse_dirt", "rooted_dirt", "moss_block"]));
    tags.insert("minecraft:dirt".into(),
        names(&["dirt", "grass_block", "podzol",
                "coarse_dirt", "mycelium", "rooted_dirt",
                "moss_block", "pale_moss_block", "mud",
                "muddy_mangrove_roots"]));
    tags.insert("minecraft:sand".into(),
                names(&["sand", "red_sand"]));
    tags.insert("minecraft:small_flowers".into(),
                names(SMALL_FLOWERS));
    tags.insert("minecraft:tall_flowers".into(),
        names(&["sunflower", "lilac", "rose_bush",
                "peony", "pitcher_plant"]));
    let saplings: Vec<String> = VEG_SPECIES.iter()
        .map(|s| format!("minecraft:{s}_sapling")).collect();
    tags.insert("minecraft:saplings".into(), saplings);
    // Chorus: Horizon's ChorusPlantFeature reads its
    // support set from this tag and places nothing when
    // it is unbound (vanilla members: end_stone; the
    // flower's support is chorus_plant itself).
    tags.insert("minecraft:supports_chorus_plant".into(),
                names(&["end_stone"]));
    tags.insert("minecraft:supports_chorus_flower".into(),
                names(&["chorus_plant"]));
    // Sculk: Horizon's SculkPatchFeature::decode reads
    // these three tags and defaults each to the empty
    // set when unbound — unbound, place_sculk could
    // never convert a support block and growth had no
    // inhibitors. Members are the palette subset of
    // the vanilla tags (base-stone-overworld + dirt
    // family + clay/gravel/sand; world-gen variant is
    // the same set here — datapack/BDS verification
    // owed before claiming the full vanilla lists,
    // and palette-missing members cannot be named).
    // Inhibitors are the sensor/shrieker growth
    // blockers (can_place_growth counts 3 in its box).
    let sculk_replaceable = names(&[
        "stone", "granite", "diorite", "andesite",
        "tuff", "deepslate", "dirt", "grass_block",
        "podzol", "coarse_dirt", "mycelium",
        "rooted_dirt", "moss_block", "pale_moss_block",
        "mud", "muddy_mangrove_roots", "clay",
        "gravel", "sand", "red_sand", "snow_block",
        "powder_snow", "calcite", "dripstone_block",
    ]);
    tags.insert("minecraft:sculk_replaceable".into(),
                sculk_replaceable.clone());
    tags.insert(
        "minecraft:sculk_replaceable_world_gen".into(),
        sculk_replaceable);
    tags.insert(
        "minecraft:sculk_growth_inhibitors".into(),
        names(&["sculk_sensor", "sculk_shrieker"]));
    tags
}

/// Build the synthetic registry + full feature bindings
/// (state providers, block properties, placement) over the
/// palette. Rebuilt per decode cache miss; decoded
/// features are cached per thread by JSON.
fn veg_bindings<R>(
    f: impl FnOnce(
        &horizon_world::worldgen::block_feature::
            FeatureBlockBindings<'_>,
    ) -> R,
) -> R {
    use horizon_core::nbt::Tag;
    let palette = veg_palette();
    let states: Vec<Tag> = palette.states.iter()
        .map(|(name, props)| {
            let mut entries = vec![
                ("id", Tag::String(
                    format!("minecraft:{name}")
                        .as_str().into())),
            ];
            if !props.is_empty() {
                entries.push(("properties", Tag::compound(
                    props.iter().map(|(k, v)| {
                        (*k, Tag::String((*v).into()))
                    }))));
            }
            Tag::compound(entries)
        }).collect();
    let defaults: horizon_core::nbt::Compound =
        palette.defaults.iter().map(|(name, id)| {
            (format!("minecraft:{name}").as_str().into(),
             Tag::Int(*id as i32))
        }).collect();
    let registry =
        horizon_world::registry::BlockRegistry::from_nbt(
            &Tag::compound([
                ("DataVersion",
                 Tag::Int(horizon_world::DATA_VERSION)),
                ("states", Tag::List(states.clone())),
                ("defaults", Tag::Compound(defaults)),
            ]))
            .expect("vegetation palette registry is valid");
    // Two shapes: empty, and the full cube (solid-render /
    // occlusion for VEG_FULL blocks).
    let shape = |full: bool| {
        let coords = if full {
            vec![0.0f64.to_bits() as i64,
                 1.0f64.to_bits() as i64]
        } else {
            vec![0]
        };
        Tag::compound([
            ("x", Tag::LongArray(coords.clone())),
            ("y", Tag::LongArray(coords.clone())),
            ("z", Tag::LongArray(coords)),
            ("occupied", Tag::ByteArray(
                if full { vec![1] } else { vec![] })),
            ("cube", Tag::Byte(i8::from(full))),
            ("cube_axes", Tag::Byte(if full { 7 } else { 0 })),
            ("discrete_min", Tag::IntArray(vec![0; 3])),
            ("discrete_max", Tag::IntArray(
                vec![i32::from(full); 3])),
        ])
    };
    let cached: Vec<i32> = palette.flags.iter()
        .map(|class| i32::from(class & VEG_FULL != 0))
        .collect();
    let collision_tag = Tag::compound([
        ("DataVersion",
         Tag::Int(horizon_world::DATA_VERSION)),
        ("states", Tag::List(states.clone())),
        ("shapes", Tag::List(vec![shape(false), shape(true)])),
        ("cached_shapes", Tag::IntArray(cached)),
    ]);
    let collisions =
        horizon_world::collision::CachedCollisionRegistry::
            from_nbt(&collision_tag, &registry)
            .expect("vegetation palette collisions are valid");
    let mut block_flags: horizon_core::nbt::Compound =
        std::collections::BTreeMap::new();
    for (name, ids) in &palette.by_name {
        let class = palette.flags[ids[0] as usize];
        // BlockDefinitionProperties bits: 1 force-solid-on,
        // 2 force-solid-off, 4 replaceable, 8 liquid,
        // 16 can-occlude.
        let mut bits = 0i8;
        if class & VEG_FULL != 0 {
            bits |= 1 | 16;
        }
        if class & VEG_SOLID != 0 {
            bits |= 1;
        }
        if class & VEG_REPLACEABLE != 0 {
            bits |= 4;
        }
        if class & VEG_LIQUID != 0 {
            bits |= 8;
        }
        if *name == "air" || *name == "cave_air"
            || *name == "void_air"
            || name.ends_with("_leaves")
        {
            bits |= 2;
        }
        block_flags.insert(
            format!("minecraft:{name}").as_str().into(),
            Tag::Byte(bits));
    }
    let properties =
        horizon_world::block_properties::
            BlockPropertiesRegistry::from_nbt(
                &Tag::compound([
                    ("DataVersion",
                     Tag::Int(horizon_world::DATA_VERSION)),
                    ("states", Tag::List(states)),
                    ("blocks", Tag::Compound(block_flags)),
                    ("occlusion", collision_tag),
                ]),
                &collisions)
            .expect("vegetation palette properties are valid");
    let tags = veg_tags();
    // Horizon's own integer-property classification (block_feature.rs, the
    // one owner): it must not be empty, or `randomized_int` providers stamp
    // palette defaults and consume no RNG.
    let integers = horizon_world::worldgen::block_feature::integer_properties(&registry);
    let providers = horizon_world::worldgen::state_provider::
        StateProviderBindings::new(
            &registry, integers.clone(), tags)
        .expect("vegetation state providers are valid")
        .with_block_properties(&properties)
        .expect("vegetation provider properties are valid");
    let catalog = horizon_world::worldgen::state_provider::
        StateProviderCatalog::from_resources(
            &std::collections::BTreeMap::new())
        .expect("empty provider catalog is valid");
    let double_plants: std::collections::BTreeSet<String> = [
        "tall_grass", "large_fern", "sunflower", "lilac",
        "rose_bush", "peony", "pitcher_plant",
        "tall_seagrass", "small_dripleaf",
    ].iter().map(|n| format!("minecraft:{n}")).collect();
    let mossy_carpets: std::collections::BTreeSet<String> =
        ["minecraft:pale_moss_carpet".to_string()]
            .into_iter().collect();
    let placement = horizon_world::block_placement::
        BlockPlacementBindings::new(
            &registry, &properties, &double_plants,
            &mossy_carpets)
        .expect("vegetation placement bindings are valid");
    let bindings = horizon_world::worldgen::block_feature::
        FeatureBlockBindings::with_tags(
            &registry, integers, tags)
        .expect("vegetation feature bindings are valid")
        .with_block_properties(&properties)
        .expect("vegetation binding properties are valid")
        .with_state_providers(providers, catalog, placement)
        .expect("vegetation binding providers are valid");
    f(&bindings)
}

/// Cap for each decoded-feature cache below. The
/// configured/placed entries take caller-supplied JSON,
/// so distinct strings are unbounded (even whitespace
/// variants of one feature): without a cap every decode
/// retained its full JSON key + definition for the
/// thread's life, growing without limit over a server's
/// life. On overflow the cache clears and the
/// working set re-caches, so memory stays bounded
/// and a flood of
/// distinct JSON can only cost re-decodes, never growth.
const VEG_FEATURE_CACHE_CAP: usize = 256;

fn veg_cache_insert<K: std::hash::Hash + Eq, V>(
    cache: &mut HashMap<K, V>, key: K, value: V,
) {
    if cache.len() >= VEG_FEATURE_CACHE_CAP
        && !cache.contains_key(&key)
    {
        cache.clear();
    }
    cache.insert(key, value);
}

fn veg_feature(json: &str) -> Result<
    std::rc::Rc<horizon_world::worldgen::feature_graph::
        FeatureDefinition>,
    String,
> {
    VEG_FEATURES.with(|cache| {
        if let Some(feature) = cache.borrow().get(json) {
            return Ok(feature.clone());
        }
        let feature = std::rc::Rc::new(
            veg_bindings(|bindings| {
                horizon_world::worldgen::feature_graph::
                    FeatureDefinition::from_json_with_blocks(
                        json, bindings)
            }).map_err(|e| e.to_string())?);
        veg_cache_insert(&mut cache.borrow_mut(),
            json.to_string(), feature.clone());
        Ok(feature)
    })
}

fn veg_placed_feature(json: &str) -> Result<
    std::rc::Rc<horizon_world::worldgen::feature_graph::
        PlacedFeatureDefinition>,
    String,
> {
    VEG_PLACED_FEATURES.with(|cache| {
        if let Some(feature) = cache.borrow().get(json) {
            return Ok(feature.clone());
        }
        let feature = std::rc::Rc::new(
            veg_bindings(|bindings| {
                horizon_world::worldgen::feature_graph::
                    PlacedFeatureDefinition::
                        from_json_with_blocks(
                            json, bindings)
            }).map_err(|e| e.to_string())?);
        veg_cache_insert(&mut cache.borrow_mut(),
            json.to_string(), feature.clone());
        Ok(feature)
    })
}

/// Caller world adapter: reads block names, records
/// Horizon writes over an overlay (so later reads in the
/// same feature see earlier writes, as in Horizon).
struct HorizonVegWorld<'a> {
    palette: std::rc::Rc<VegPalette>,
    block: &'a dyn Fn(i32, i32, i32) -> Option<&'static str>,
    height: Option<&'a dyn Fn(i32, i32) -> i32>,
    overlay: HashMap<(i32, i32, i32), u32>,
    writes: Vec<((i32, i32, i32), u32)>,
    effects: HorizonFeatureSideEffects,
    min_y: i32,
    max_y: i32,
    sea_level: i32,
    world_seed: i64,
    world_rng: u64,
    /// Caller biome freeze answer for lake surface ice
    /// (this adapter has no biome source; generic
    /// entries pass false, the lake preset takes it
    /// from its caller).
    should_freeze: bool,
}

impl HorizonVegWorld<'_> {
    /// PlacementContext world-random stream (vanilla
    /// `next_world_*`): a seeded LCG, not the constant
    /// true/0/0 this adapter used to return (which biased
    /// every feature reading it). Deterministic per
    /// `world_seed`; not the caller's feature stream.
    fn next_world_u64(&mut self) -> u64 {
        self.world_rng = self.world_rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.world_rng >> 11
    }
}

impl HorizonVegWorld<'_> {
    fn read_id(&self, x: i32, y: i32, z: i32) -> u32 {
        // Before the first write (placement
        // predicates, the height scan) the overlay
        // is empty, yet `get` still hashed the
        // position tuple on every read; skip the
        // hash until a write exists. Absent cells
        // answer the cached air id, not a
        // `defaults["air"]` string-hash lookup.
        if !self.overlay.is_empty() {
            if let Some(id) = self.overlay.get(&(x, y, z)) {
                return *id;
            }
        }
        match (self.block)(x, y, z) {
            None => self.palette.air_id,
            Some(name) => veg_state_id(&self.palette, name),
        }
    }
    fn read_name(&self, x: i32, y: i32, z: i32)
        -> &'static str
    {
        self.palette.states
            [self.read_id(x, y, z) as usize].0
    }
    fn write(&mut self, pos: [i32; 3], state: u32) {
        let key = (pos[0], pos[1], pos[2]);
        self.overlay.insert(key, state);
        self.writes.push((key, state));
    }
    fn outcome(&self, placed: bool) -> HorizonFeatureOutcome {
        HorizonFeatureOutcome {
            placed,
            cells: self.writes.iter().map(|(pos, id)| {
                let (name, props) =
                    &self.palette.states[*id as usize];
                // Cave-vine clamp (palette row): the
                // BDS Uniform(17, 26) head-age draw is
                // accepted by the palette's extra "26"
                // state, but 25 is the Java/Bedrock
                // max, so a drawn 26 leaves here as
                // 25 (absorbing both draws, berries
                // untouched). Every other property
                // passes through exactly as written.
                let properties = if *name == "cave_vines" {
                    props.iter().map(|&(key, value)| {
                        if key == "age" && value == "26" {
                            (key, "25")
                        } else {
                            (key, value)
                        }
                    }).collect()
                } else {
                    props.clone()
                };
                HorizonPlacedCell {
                    pos: *pos,
                    name,
                    properties,
                }
            }).collect(),
        }
    }
    fn outcome_with_effects(
        &self, placed: bool,
    ) -> (HorizonFeatureOutcome, HorizonFeatureSideEffects) {
        (self.outcome(placed), self.effects.clone())
    }
    /// Survival approximation (see section doc);
    /// sturdy neighbours are name+state answers via
    /// `palette_state_sturdy`/`adapter_name_state_sturdy`
    /// (overlay `snow_layer[layers=8]` supports, fewer
    /// layers and malformed external names do not).
    fn survives(&self, state: u32, pos: [i32; 3]) -> bool {
        let name = self.palette.states[state as usize].0;
        // Neighbour-free verdicts first: these arms
        // used to pay five caller reads (below/above/
        // here, then below/above again for sturdy)
        // before answering, and computed `pos[1] +- 1`
        // even at an i32 y extreme, where that
        // overflowed for a block that survives
        // anywhere. No read, no neighbour arithmetic.
        if is_air(name) || crate::live48::fluid_predicate::bedrock_is_water_or_flowing_water(name) || name == "lava" {
            return true;
        }
        // Full / log / leaf blocks survive anywhere.
        let class = self.palette.flags[state as usize];
        if class & (VEG_FULL | VEG_SOLID) != 0
            || name.ends_with("_leaves")
            || matches!(name, "vine" | "glow_lichen"
                        | "sculk_vein" | "resin_clump")
        {
            return true;
        }
        // One read per neighbour: name and sturdy
        // come from the same state id. Reading the
        // cell twice (name, then id) doubled the
        // overlay hash + caller closure +
        // `veg_state_id` resolve per neighbour, and
        // a stateful caller closure could answer
        // the two reads differently, so the name
        // arm and the sturdy arm judged different
        // blocks. `here` is read only by the
        // seagrass/coral arms below.
        let below_id =
            self.read_id(pos[0], pos[1] - 1, pos[2]);
        let above_id =
            self.read_id(pos[0], pos[1] + 1, pos[2]);
        let below = self.palette.states[below_id as usize].0;
        let above = self.palette.states[above_id as usize].0;
        let below_sturdy =
            palette_state_sturdy(&self.palette, below_id);
        let above_sturdy =
            palette_state_sturdy(&self.palette, above_id);
        match name {
            "hanging_roots" | "pale_hanging_moss"
            | "spore_blossom" => {
                above_sturdy || above.ends_with("_leaves")
            }
            // GrowingPlant (native can_survive): the cell
            // above may be the head OR the body, not only
            // a sturdy block. The head name is non-sturdy,
            // so a body segment under a head was rejected
            // here (the body name only passed by omission
            // from `is_non_sturdy`).
            "weeping_vines" | "weeping_vines_plant" => {
                matches!(above, "weeping_vines"
                         | "weeping_vines_plant")
                    || above_sturdy
                    || above.ends_with("_leaves")
            }
            // Cave vines hang from a sturdy ceiling or
            // from the vine cell above them.
            "cave_vines" | "cave_vines_plant" => {
                above_sturdy
                    || matches!(above, "cave_vines"
                                | "cave_vines_plant")
            }
            "mangrove_propagule" => {
                SOIL.contains(&below) || below == "mud"
                    || above_sturdy
                    || above.ends_with("_leaves")
            }
            "lily_pad" => crate::live48::fluid_predicate::bedrock_is_water_or_flowing_water(below),
            "seagrass" | "tall_seagrass" | "kelp"
            | "kelp_plant" => {
                crate::live48::fluid_predicate::bedrock_is_water_or_flowing_water(self.read_name(pos[0], pos[1], pos[2])) || crate::live48::fluid_predicate::bedrock_is_water_or_flowing_water(below)
                    || below == name || below_sturdy
            }
            "cactus" => {
                matches!(below, "cactus" | "sand"
                         | "red_sand")
            }
            // Native can_survive (`reeds` arm): stacked
            // cane always survives; a base cell needs a
            // native soil below AND water / frosted ice
            // horizontally adjacent to that GROUND block
            // (same y as the soil, not beside the cane).
            // The old arm checked soil only (and the
            // wider shared SOIL), so dry-shore cane the
            // native rule pops was admitted here.
            // `frosted_ice` has no palette row yet, so it
            // currently reads as stone and cannot match;
            // waterlogged neighbours are likewise
            // invisible to this name-only reader.
            "sugar_cane" => {
                below == "sugar_cane"
                    || (matches!(below, "sand" | "red_sand"
                                 | "dirt" | "grass_block"
                                 | "podzol" | "coarse_dirt"
                                 | "mud" | "moss_block")
                        && [(1, 0), (-1, 0), (0, 1), (0, -1)]
                            .iter().any(|&(dx, dz)| {
                                matches!(
                                    self.read_name(
                                        pos[0] + dx,
                                        pos[1] - 1,
                                        pos[2] + dz),
                                    "water" | "frosted_ice")
                            }))
            }
            "bamboo" | "bamboo_sapling" => {
                bamboo_soil_ok(below)
            }
            "brown_mushroom" | "red_mushroom"
            | "crimson_fungus" | "warped_fungus" => {
                below_sturdy
            }
            "nether_wart" => below == "soul_sand",
            "chorus_flower" => {
                matches!(below, "chorus_plant" | "end_stone")
            }
            _ if name.ends_with("_coral")
                || name.contains("_coral_fan") => {
                crate::live48::fluid_predicate::bedrock_is_water_or_flowing_water(self.read_name(pos[0], pos[1], pos[2])) && below_sturdy
            }
            _ => {
                // Double-plant upper half, else soil/sturdy
                // ground (flowers, grass, saplings, carpets,
                // petals, litter, azalea, ...).
                below == name || SOIL.contains(&below)
                    || below_sturdy
            }
        }
    }
}

impl horizon_world::worldgen::feature::FeatureWorld
    for HorizonVegWorld<'_>
{
    type Error = std::convert::Infallible;
    fn block(&mut self, position: [i32; 3]) -> Result<
        horizon_world::registry::BlockStateId, Self::Error>
    {
        Ok(horizon_world::registry::BlockStateId(
            self.read_id(position[0], position[1],
                         position[2])))
    }
    fn set_block(
        &mut self, position: [i32; 3],
        state: horizon_world::registry::BlockStateId,
        _flags: i32,
    ) -> Result<bool, Self::Error> {
        self.write(position, state.0);
        Ok(true)
    }
}

impl horizon_world::worldgen::placement::PlacementContext
    for HorizonVegWorld<'_>
{
    fn generation(&self)
        -> horizon_world::worldgen::anchor::
            WorldGenerationContext
    {
        bedrock_carver_context()
    }
    fn min_y(&mut self) -> Result<i32,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        Ok(self.min_y)
    }
    fn max_y(&mut self) -> Result<i32,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        Ok(self.max_y)
    }
    fn height(
        &mut self,
        kind: horizon_world::heightmap::HeightmapType,
        x: i32, z: i32,
    ) -> Result<i32,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        use horizon_world::heightmap::HeightmapType as H;
        if let Some(height) = self.height {
            return Ok(height(x, z));
        }
        // Scan the caller's column (overlay included).
        let mut y = self.max_y;
        while y >= self.min_y {
            // Name+state sturdy via the adapter (overlay
            // `snow_layer[layers=8]` blocks, fewer layers
            // and malformed external names fail closed);
            // leaves still block motion except in the
            // no-leaves heightmap, as before.
            let id = self.read_id(x, y, z);
            let name = self.palette.states[id as usize].0;
            let sturdy =
                palette_state_sturdy(&self.palette, id);
            let leaves = name.ends_with("_leaves");
            let hit = match kind {
                H::WorldSurface | H::WorldSurfaceWg => {
                    !is_air(name)
                }
                H::OceanFloor | H::OceanFloorWg => {
                    sturdy || leaves
                }
                H::MotionBlocking => {
                    sturdy || leaves || crate::live48::fluid_predicate::bedrock_is_water_or_flowing_water(name)
                        || name == "lava"
                }
                H::MotionBlockingNoLeaves => {
                    sturdy || crate::live48::fluid_predicate::bedrock_is_water_or_flowing_water(name)
                        || name == "lava"
                }
            };
            if hit {
                return Ok(y + 1);
            }
            y -= 1;
        }
        Ok(self.min_y)
    }
    fn block_state(&mut self, position: [i32; 3]) -> Result<
        horizon_world::registry::BlockStateId,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        Ok(horizon_world::registry::BlockStateId(
            self.read_id(position[0], position[1],
                         position[2])))
    }
    fn set_section_block(
        &mut self, position: [i32; 3],
        state: horizon_world::registry::BlockStateId,
    ) -> Result<(),
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        self.write(position, state.0);
        Ok(())
    }
    fn state_face_sturdy(
        &mut self,
        state: horizon_world::registry::BlockStateId,
        _position: [i32; 3],
        _direction: horizon_core::geometry::Direction,
    ) -> Result<bool,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        Ok(palette_state_face_sturdy(
            &self.palette, state.0))
    }
    fn face_sturdy(
        &mut self, position: [i32; 3],
        direction: horizon_core::geometry::Direction,
    ) -> Result<bool,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        let id = self.read_id(position[0], position[1],
                              position[2]);
        self.state_face_sturdy(
            horizon_world::registry::BlockStateId(id),
            position, direction)
    }
    fn center_sturdy(
        &mut self, position: [i32; 3],
        direction: horizon_core::geometry::Direction,
    ) -> Result<bool,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        self.face_sturdy(position, direction)
    }
    fn block_survives(
        &mut self,
        state: horizon_world::registry::BlockStateId,
        position: [i32; 3],
    ) -> Result<bool,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        Ok(self.survives(state.0, position))
    }
    fn attachment_at(
        &mut self, position: [i32; 3],
        direction: horizon_core::geometry::Direction,
    ) -> Result<bool,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        let n = direction.normal();
        let id = self.read_id(
            position[0] + n[0], position[1] + n[1],
            position[2] + n[2]);
        Ok(palette_state_face_sturdy(
            &self.palette, id))
    }
    fn block_matches_tag(
        &mut self, position: [i32; 3], tag: &str,
    ) -> Result<bool,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        let name = self.read_name(
            position[0], position[1], position[2]);
        // Canonical `minecraft:<tag>` (the datapack
        // form) is already a cached-map key, and
        // `qualified` maps every such key to itself
        // (pinned by test), so only a non-canonical
        // spelling pays its allocating normalization.
        let members = veg_tags().get(tag).or_else(|| {
            veg_tags().get(
                &horizon_items::recipe_sources::
                    qualified(tag))
        });
        Ok(members.is_some_and(|members| {
            members.iter().any(|m| {
                m.strip_prefix("minecraft:") == Some(name)
            })
        }))
    }
    fn water_at(&mut self, position: [i32; 3])
        -> Result<bool,
            horizon_world::worldgen::placement::
                PlacementQueryError>
    {
        // live48 fluid_predicate (audited SAFE site): fluid-state
        // question, kelp/seagrass/bubble_column answer water.
        Ok(crate::live48::fluid_predicate::bedrock_is_water_family(
            self.read_name(position[0], position[1], position[2])))
    }
    fn sea_level(&mut self) -> Result<i32,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        Ok(self.sea_level)
    }
    fn world_seed(&mut self) -> Result<i64,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        Ok(self.world_seed)
    }
    fn block_brightness(&mut self, _position: [i32; 3])
        -> Result<i32,
            horizon_world::worldgen::placement::
                PlacementQueryError>
    {
        Ok(15)
    }
    fn can_occlude(
        &mut self,
        state: horizon_world::registry::BlockStateId,
    ) -> Result<bool,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        Ok(self.palette.flags.get(state.0 as usize)
            .is_some_and(|c| c & VEG_FULL != 0))
    }
    fn collision_full_block(
        &mut self,
        state: horizon_world::registry::BlockStateId,
        _position: [i32; 3],
    ) -> Result<bool,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        self.can_occlude(state)
    }
    fn state_collision_empty(
        &mut self,
        state: horizon_world::registry::BlockStateId,
        _position: [i32; 3],
    ) -> Result<bool,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        Ok(!palette_state_sturdy(
            &self.palette, state.0))
    }
    fn unobstructed_block(&mut self, position: [i32; 3])
        -> Result<bool,
            horizon_world::worldgen::placement::
                PlacementQueryError>
    {
        let id = self.read_id(
            position[0], position[1], position[2]);
        Ok(!palette_state_sturdy(&self.palette, id))
    }
    fn layer_block(&mut self, position: [i32; 3]) -> Result<
        horizon_world::worldgen::placement::LayerBlock,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        use horizon_world::worldgen::placement::LayerBlock;
        let name = self.read_name(
            position[0], position[1], position[2]);
        Ok(if is_air(name) || crate::live48::fluid_predicate::bedrock_is_water_or_flowing_water(name)
            || name == "lava" {
            LayerBlock::Empty
        } else if name == "bedrock" {
            LayerBlock::Bedrock
        } else {
            LayerBlock::Ground
        })
    }
    fn mark_postprocessing(&mut self, position: [i32; 3])
        -> Result<(),
            horizon_world::worldgen::placement::
                PlacementQueryError>
    {
        self.effects.postprocessing.push(
            (position[0], position[1], position[2]));
        Ok(())
    }
    fn schedule_fluid_tick(
        &mut self, position: [i32; 3],
        fluid: horizon_world::fluid::FluidKind,
        delay: i32,
    ) -> Result<(),
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        use horizon_world::fluid::FluidKind;
        // Mod fluids cannot arise from this palette;
        // map by source-ness to water so the tick is
        // recorded, never silently dropped.
        let name = match fluid {
            FluidKind::FlowingWater => "flowing_water",
            FluidKind::Water | FluidKind::Mod(_)
            | FluidKind::ModFlowing(_) => "water",
            FluidKind::FlowingLava => "flowing_lava",
            FluidKind::Lava => "lava",
            FluidKind::Empty => "air",
        };
        self.effects.fluid_ticks.push(ScheduledFluidTick {
            pos: (position[0], position[1], position[2]),
            fluid: name,
            delay,
        });
        Ok(())
    }
    fn schedule_block_tick(
        &mut self, position: [i32; 3],
        block: horizon_world::registry::BlockStateId,
        delay: i32,
    ) -> Result<(),
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        // Unknown state id (cannot happen for palette
        // states; Horizon schedules the placed block's
        // default) reads as stone, the adapter's
        // unknown-name convention — never dropped.
        let name = self.palette.states
            .get(block.0 as usize).map(|s| s.0)
            .unwrap_or("stone");
        self.effects.block_ticks.push(ScheduledBlockTick {
            pos: (position[0], position[1], position[2]),
            block: name,
            delay,
        });
        Ok(())
    }
    fn biome_identity(&mut self, _position: [i32; 3])
        -> Result<horizon_world::worldgen::biome::BiomeId,
            horizon_world::worldgen::placement::
                PlacementQueryError>
    {
        // No biome source in this adapter (biome choice
        // stays the caller's, as with carvers); a fixed
        // id so lake freeze checks reach
        // `biome_should_freeze` instead of erroring the
        // whole placement `Unavailable`.
        Ok(horizon_world::worldgen::biome::BiomeId(0))
    }
    fn biome_should_freeze(
        &mut self,
        _biome: horizon_world::worldgen::biome::BiomeId,
        _position: [i32; 3],
        _require_edge: bool,
    ) -> Result<bool,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        Ok(self.should_freeze)
    }
    fn next_world_boolean(&mut self) -> Result<bool,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        Ok(self.next_world_u64() & 1 == 0)
    }
    fn fluid_state(&mut self, position: [i32; 3])
        -> Result<horizon_world::fluid::FluidState,
            horizon_world::worldgen::placement::
                PlacementQueryError>
    {
        // live48 fluid_predicate: the vendored FluidState itself
        // (amount/falling preserved, lava is lava -- the old body
        // collapsed every wet cell to WATER and lava to EMPTY).
        Ok(crate::live48::fluid_predicate::bedrock_fluid_state(
            self.read_name(position[0], position[1], position[2]),
            0, false))
    }
    fn next_world_float(&mut self) -> Result<f32,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        Ok((self.next_world_u64() >> 29) as f32
            / (1u64 << 24) as f32)
    }
    fn next_world_int(&mut self, bound: i32) -> Result<i32,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        if bound <= 1 {
            return Ok(0);
        }
        Ok((self.next_world_u64() % bound as u64) as i32)
    }
    fn destroy_block_without_entity(
        &mut self, position: [i32; 3],
        _drop_resources: bool,
    ) -> Result<bool,
        horizon_world::worldgen::placement::
            PlacementQueryError>
    {
        let air = self.palette.air_id;
        self.write(position, air);
        Ok(true)
    }
}

fn veg_feature_blocks(palette: &VegPalette)
    -> horizon_world::worldgen::feature::FeatureBlocks
{
    let id = |name: &str| {
        horizon_world::registry::BlockStateId(
            palette.defaults[name])
    };
    horizon_world::worldgen::feature::FeatureBlocks {
        air: id("air"),
        stone: id("stone"),
        cobblestone: id("cobblestone"),
        end_stone: id("end_stone"),
        obsidian: id("obsidian"),
    }
}

/// Horizon feature JSON the glowstone-cluster arm
/// rewrites `minecraft:glowstone_blob` to: Horizon's
/// own `random_neighbor_spread` with the vanilla
/// glowstone numbers (1500 attempts, xz trapezoid
/// -7..=7 plateau 0 = `nextInt(8) - nextInt(8)`, y
/// uniform -11..=0, air-only, exactly one glowstone
/// neighbour — Horizon's spread rule). The
/// empty-above-origin guard is NOT in this JSON (the
/// spread feature has none); it lives in the
/// dispatcher arm / preset below, so passing this JSON
/// straight to `horizon_configured_feature_cells`
/// places guardless — use
/// `horizon_glowstone_cluster_cells{,_in}` or a
/// `glowstone_blob` configured/placed JSON instead.
pub fn horizon_glowstone_cluster_feature_json()
    -> &'static str
{
    "{\"type\":\"minecraft:random_neighbor_spread\",\
      \"block\":{\"type\":\"minecraft:simple\",\"state\":\
       {\"id\":\"minecraft:glowstone\"}},\
      \"accepted_neighbors\":\"minecraft:glowstone\",\
      \"can_replace\":{\"type\":\
       \"minecraft:matching_blocks\",\"blocks\":\
       [\"minecraft:air\",\"minecraft:cave_air\",\
        \"minecraft:void_air\"]},\
      \"attempts\":1500,\
      \"xz_offset\":{\"type\":\"minecraft:trapezoid\",\
       \"min\":-7,\"max\":7,\"plateau\":0},\
      \"y_offset\":{\"type\":\"minecraft:uniform\",\
       \"min_inclusive\":-11,\"max_inclusive\":0}}"
}

fn is_glowstone_blob_object(
    value: &serde_json::Value,
) -> bool {
    matches!(
        value.get("type").and_then(|t| t.as_str()),
        Some("minecraft:glowstone_blob"
             | "glowstone_blob"))
}

/// `glowstone_blob` carries no configuration in
/// vanilla; any key beside `type` is a caller bug and
/// errors instead of being silently dropped by the
/// rewrite.
fn validate_glowstone_blob_object(
    value: &serde_json::Value,
) -> Result<(), String> {
    match value.as_object() {
        Some(object) if object.len() == 1 => Ok(()),
        _ => Err(
            "minecraft:glowstone_blob takes no config \
             keys beside \"type\"".to_string()),
    }
}

fn json_contains_glowstone_blob(
    value: &serde_json::Value,
) -> bool {
    if is_glowstone_blob_object(value) {
        return true;
    }
    match value {
        serde_json::Value::Object(object) => object
            .values()
            .any(json_contains_glowstone_blob),
        serde_json::Value::Array(values) => values
            .iter()
            .any(json_contains_glowstone_blob),
        _ => false,
    }
}

/// Configured-feature arm: `Some(Ok(()))` = top-level
/// `glowstone_blob`, rewrite + guard; `Some(Err)` =
/// glowstone with config keys; `None` = not glowstone
/// (including unparseable JSON, which Horizon's own
/// decode then errors on, unchanged).
fn glowstone_blob_configured_arm(
    json: &str,
) -> Option<Result<(), String>> {
    let value: serde_json::Value =
        serde_json::from_str(json).ok()?;
    if !is_glowstone_blob_object(&value) {
        return None;
    }
    Some(validate_glowstone_blob_object(&value))
}

/// Placed-feature arm: a top-level placed feature
/// whose `feature` is `glowstone_blob` is rewritten to
/// the Horizon spread feature with vanilla's
/// empty-above guard appended as Horizon's own
/// `block_predicate_filter` (air/cave_air/void_air at
/// offset [0,1,0]) last in the placement chain, so it
/// runs per attempt origin after every caller modifier
/// and consumes no RNG, exactly where vanilla checks
/// it. A `glowstone_blob` nested anywhere else
/// (sequence/selector/cap/...) errors: there is no
/// per-attempt guard to attach there, and placing it
/// guardless would weaken vanilla.
fn glowstone_blob_placed_arm(
    json: &str,
) -> Option<Result<String, String>> {
    let mut value: serde_json::Value =
        serde_json::from_str(json).ok()?;
    let top = value.get("feature")
        .is_some_and(is_glowstone_blob_object);
    if !top {
        if json_contains_glowstone_blob(&value) {
            return Some(Err(
                "minecraft:glowstone_blob nested inside \
                 another feature has no empty-above \
                 guard; use it as the top-level placed \
                 feature or horizon_glowstone_cluster_\
                 cells".to_string()));
        }
        return None;
    }
    let feature = value.get("feature")
        .expect("top checked above").clone();
    if let Err(error) =
        validate_glowstone_blob_object(&feature)
    {
        return Some(Err(error));
    }
    let spread: serde_json::Value = serde_json::from_str(
        horizon_glowstone_cluster_feature_json())
        .expect("glowstone spread JSON is valid");
    let guard = serde_json::json!({
        "type": "minecraft:block_predicate_filter",
        "predicate": {
            "type": "minecraft:matching_blocks",
            "blocks": ["minecraft:air",
                       "minecraft:cave_air",
                       "minecraft:void_air"],
            "offset": [0, 1, 0],
        },
    });
    let object = value.as_object_mut()
        .expect("placed feature with a feature key");
    object.insert("feature".to_string(), spread);
    match object.get_mut("placement")
        .and_then(|p| p.as_array_mut())
    {
        Some(placement) => placement.push(guard),
        None => return Some(Err(
            "placed minecraft:glowstone_blob requires \
             a placement array".to_string())),
    }
    Some(serde_json::to_string(&value)
        .map_err(|e| e.to_string()))
}

/// Vanilla `isEmptyBlock(origin.above())` for the
/// glowstone guard, over the caller block names
/// (`None` = air, short or `minecraft:`-prefixed).
fn glowstone_above_empty(
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    origin: (i32, i32, i32),
) -> bool {
    match block(origin.0, origin.1.wrapping_add(1),
                origin.2)
    {
        None => true,
        Some(name) => is_air(
            name.strip_prefix("minecraft:")
                .unwrap_or(name)),
    }
}

/// Largest dimension span (`max_y - min_y`) the
/// `*_in` dispatcher entries accept: the same cap
/// live48 projected's `check_bounds` uses (Horizon
/// dimension height is at most 4064, so no real
/// dimension — overworld span 383, nether 127, end
/// 255 — is rejected). Without it a garbage bounds
/// pair made the adapter's heightmap scan walk the
/// whole span (and `y + 1` overflow at `i32::MAX`)
/// instead of erroring before any RNG draw (preset
/// audit 2026-12-16; only the inverted case was
/// checked).
const MAX_FEATURE_DIMENSION_SPAN: i32 = 4096;

/// Dimension-bounds validation shared by the
/// configured/placed `*_in` cores (so the glowstone
/// and chorus presets inherit it): inverted,
/// i32-extreme-touching (the adapter reads one cell
/// below/above the bounds) and overspan bounds
/// error before any RNG draw.
fn validate_dimension_bounds(
    min_y: i32, max_y: i32,
) -> Result<(), String> {
    if min_y > max_y {
        return Err(format!(
            "inverted dimension bounds {min_y} > {max_y}"));
    }
    if min_y == i32::MIN || max_y == i32::MAX {
        return Err(format!(
            "dimension bounds {min_y}..={max_y} touch \
             the i32 extremes"));
    }
    if i64::from(max_y) - i64::from(min_y)
        > i64::from(MAX_FEATURE_DIMENSION_SPAN)
    {
        return Err(format!(
            "dimension span {min_y}..={max_y} exceeds \
             {MAX_FEATURE_DIMENSION_SPAN}"));
    }
    Ok(())
}

/// Margin from the i32 extremes a feature origin
/// must keep: Horizon's feature walks (lake
/// +-8, geode gen offset +-16 plus wall/radius,
/// mangrove roots, sculk cursors) and this
/// adapter's neighbour reads (`survives` /
/// `attachment_at` at `pos +- 1`) all do
/// unchecked `origin +- reach` arithmetic, so an
/// origin at the edge panicked (debug) / wrapped
/// (release) instead of erroring before any RNG
/// draw (preset audit 2026-12-16; dimension
/// bounds were checked, the origin was not).
/// 4096 is the dimension-span cap above and far
/// beyond every preset's reach; no real world
/// coordinate (world border ~30M) is rejected.
const FEATURE_ORIGIN_EDGE_MARGIN: i32 = 4096;

/// Origin validation shared by the configured/
/// placed dispatcher cores (so every preset
/// routing through them inherits it), the bamboo
/// preset, which bypasses the dispatcher, and
/// worldgen's direct `decorate_bamboo` path
/// (which bypasses the `horizon_bamboo_cells`
/// wrapper for the `BambooOutcome` stamp report).
/// Single owner of the origin-edge margin:
/// `pub(crate)` so worldgen calls this instead
/// of mirroring the check locally.
pub(crate) fn validate_feature_origin(
    origin: (i32, i32, i32),
) -> Result<(), String> {
    let lo = i32::MIN + FEATURE_ORIGIN_EDGE_MARGIN;
    let hi = i32::MAX - FEATURE_ORIGIN_EDGE_MARGIN;
    if [origin.0, origin.1, origin.2]
        .iter()
        .any(|c| !(lo..=hi).contains(c))
    {
        return Err(format!(
            "feature origin {origin:?} within \
             {FEATURE_ORIGIN_EDGE_MARGIN} of an i32 \
             extreme"));
    }
    Ok(())
}

const BLOCK_BLOB_REJECTED: &str =
    "minecraft:block_blob is not dispatched \
     here: live48::block_blob is the sole \
     owner (forest_rock via worldgen \
     decorate_forest_rock -> \
     forest_rock_chunk_attempt)";
const BLOCK_PILE_REJECTED: &str =
    "minecraft:block_pile is not dispatched \
     here: live48::block_pile is the sole \
     owner (pile_melon/pile_hay via \
     worldgen decorate_melon/\
     decorate_pile_hay, pile_snow via \
     structures village)";

/// Fail-closed pile/blob pin over the source JSON
/// (G1, 2026-12-16): the decoded guard below cannot
/// see inside Horizon's private-field containers
/// (root-system tree, vegetation-patch vegetation,
/// coral feature, tree-decorator patch — the
/// accessor seam returns `None` there), so a
/// `block_pile` / `block_blob` nested in one would
/// stamp beside `live48::block_pile` /
/// `live48::block_blob`. Both dispatcher cores run
/// this before decode (hence before any RNG draw
/// or block read): any object with a `type` entry
/// naming block_pile/block_blob, at any depth,
/// errors with the same single-owner message as
/// the decoded arms. Type spellings mirror
/// Horizon's identifier normalization (bare and
/// empty-namespace forms decode as `minecraft:`),
/// and unicode escapes in the key, value or colon
/// decode before comparison, as in serde_json and
/// Horizon. The scan is duplicate-preserving
/// (iterative, no recursion depth cap): EVERY
/// `type` entry in an object counts, either order,
/// so a pile/blob first entry hidden behind a
/// benign duplicate `type` — which a last-wins
/// `serde_json::Value` / BTreeMap collapse would
/// erase — rejects exactly like benign-first.
/// `block_pile_owner` lifts only the root
/// block_pile object itself (the live48 owner
/// entry's own top-level pile JSON) and only when
/// that pile is the root object's SOLE `type`
/// entry; a duplicate `type` at the root, a pile
/// nested at any depth below the root, and
/// block_blob anywhere (blob takes precedence
/// over pile when both appear) still reject.
/// Unparseable JSON passes through: Horizon's own
/// decode then errors unchanged, as with the
/// glowstone arm; pile/blob text inside a string
/// value is not a member and does not reject.
/// Rejecting the private containers wholesale
/// instead would break production tree/
/// vegetation-patch/coral/root-system dispatch;
/// this pin rejects only an actual hidden
/// pile/blob. (A `type` key with these values in
/// a non-feature context would also reject — no
/// such vanilla context exists, and fail-closed
/// is the point.)
fn reject_pile_blob_json(
    json: &str,
    block_pile_owner: bool,
) -> Result<(), String> {
    let bytes = json.as_bytes();
    let mut pos = 0usize;
    let mut stack: Vec<PileBlobFrame> = Vec::new();
    let mut root_done = false;
    let mut any_blob = false;
    let mut pile_violation = false;
    loop {
        pile_blob_skip_ws(bytes, &mut pos);
        if root_done {
            if pos != bytes.len() {
                // Trailing garbage: unparseable,
                // Horizon decode errors unchanged.
                return Ok(());
            }
            if any_blob {
                return Err(
                    BLOCK_BLOB_REJECTED.to_string());
            }
            if pile_violation {
                return Err(
                    BLOCK_PILE_REJECTED.to_string());
            }
            return Ok(());
        }
        // What the innermost open container (or the
        // root) expects next, as a state byte:
        // K key-or-}, k key, : colon, V value,
        // v value-or-], , comma-or-close.
        let expect = match stack.last() {
            None => b'V',
            Some(PileBlobFrame::Object {
                state, ..
            }) => *state,
            Some(PileBlobFrame::Array { state }) => {
                *state
            }
        };
        let top_is_object = matches!(
            stack.last(),
            Some(PileBlobFrame::Object { .. }));
        let Some(&byte) = bytes.get(pos) else {
            // Truncated: unparseable, pass through.
            return Ok(());
        };
        match (expect, byte) {
            (b'K' | b',', b'}') if top_is_object => {
                pos += 1;
                if let Some(PileBlobFrame::Object {
                    root, type_count, pile, ..
                }) = stack.pop()
                {
                    // Owner lift is root-only and
                    // sole-`type` only: children were
                    // scanned as their own frames, so
                    // a pile nested inside (or beside)
                    // the owner's top-level pile, and
                    // a root pile shadowed by any
                    // duplicate `type`, still reject.
                    if pile && !(root
                        && block_pile_owner
                        && type_count == 1)
                    {
                        pile_violation = true;
                    }
                }
                pile_blob_value_done(
                    &mut stack, &mut root_done);
            }
            (b'v' | b',', b']') if !top_is_object
                && !stack.is_empty() =>
            {
                pos += 1;
                stack.pop();
                pile_blob_value_done(
                    &mut stack, &mut root_done);
            }
            (b'K' | b'k', b'"') => {
                let Some(key) = pile_blob_scan_string(
                    bytes, &mut pos)
                else {
                    return Ok(());
                };
                if let Some(PileBlobFrame::Object {
                    type_count, state, key_is_type,
                    ..
                }) = stack.last_mut()
                {
                    *key_is_type = key == "type";
                    if *key_is_type {
                        *type_count += 1;
                    }
                    *state = b':';
                }
            }
            (b':', b':') => {
                pos += 1;
                match stack.last_mut() {
                    Some(PileBlobFrame::Object {
                        state, ..
                    }) => *state = b'V',
                    _ => return Ok(()),
                }
            }
            (b',', b',') => {
                pos += 1;
                match stack.last_mut() {
                    Some(PileBlobFrame::Object {
                        state, ..
                    }) => *state = b'k',
                    Some(PileBlobFrame::Array {
                        state,
                    }) => *state = b'V',
                    None => return Ok(()),
                }
            }
            (b'V' | b'v', _) => match byte {
                b'{' => {
                    pos += 1;
                    // An array root is never the
                    // owner's pile: only a root
                    // object frame carries `root`.
                    let root = stack.is_empty();
                    stack.push(PileBlobFrame::Object {
                        root,
                        type_count: 0,
                        pile: false,
                        state: b'K',
                        key_is_type: false,
                    });
                }
                b'[' => {
                    pos += 1;
                    stack.push(PileBlobFrame::Array {
                        state: b'v',
                    });
                }
                b'"' => {
                    let Some(text) =
                        pile_blob_scan_string(
                            bytes, &mut pos)
                    else {
                        return Ok(());
                    };
                    if let Some(
                        PileBlobFrame::Object {
                            pile, key_is_type, ..
                        }) = stack.last_mut()
                    {
                        if *key_is_type {
                            match text.as_str() {
                                "minecraft:block_blob"
                                | "block_blob"
                                | ":block_blob" => {
                                    any_blob = true;
                                }
                                "minecraft:block_pile"
                                | "block_pile"
                                | ":block_pile" => {
                                    *pile = true;
                                }
                                _ => {}
                            }
                        }
                    }
                    pile_blob_value_done(
                        &mut stack, &mut root_done);
                }
                b't' => {
                    if !pile_blob_scan_literal(
                        bytes, &mut pos, b"true")
                    {
                        return Ok(());
                    }
                    pile_blob_value_done(
                        &mut stack, &mut root_done);
                }
                b'f' => {
                    if !pile_blob_scan_literal(
                        bytes, &mut pos, b"false")
                    {
                        return Ok(());
                    }
                    pile_blob_value_done(
                        &mut stack, &mut root_done);
                }
                b'n' => {
                    if !pile_blob_scan_literal(
                        bytes, &mut pos, b"null")
                    {
                        return Ok(());
                    }
                    pile_blob_value_done(
                        &mut stack, &mut root_done);
                }
                b'-' | b'0'..=b'9' => {
                    if !pile_blob_scan_number(
                        bytes, &mut pos)
                    {
                        return Ok(());
                    }
                    pile_blob_value_done(
                        &mut stack, &mut root_done);
                }
                _ => return Ok(()),
            },
            _ => return Ok(()),
        }
    }
}

/// One open container in the duplicate-preserving
/// pile/blob scan. `state` is the expect byte
/// documented in `reject_pile_blob_json`.
enum PileBlobFrame {
    Object {
        root: bool,
        type_count: usize,
        pile: bool,
        state: u8,
        key_is_type: bool,
    },
    Array {
        state: u8,
    },
}

fn pile_blob_value_done(
    stack: &mut Vec<PileBlobFrame>,
    root_done: &mut bool,
) {
    match stack.last_mut() {
        Some(PileBlobFrame::Object { state, .. }) => {
            *state = b',';
        }
        Some(PileBlobFrame::Array { state }) => {
            *state = b',';
        }
        None => *root_done = true,
    }
}

fn pile_blob_skip_ws(bytes: &[u8], pos: &mut usize) {
    while matches!(
        bytes.get(*pos),
        Some(b' ' | b'\t' | b'\n' | b'\r'))
    {
        *pos += 1;
    }
}

fn pile_blob_scan_literal(
    bytes: &[u8],
    pos: &mut usize,
    literal: &[u8],
) -> bool {
    if bytes.get(*pos..*pos + literal.len())
        == Some(literal)
    {
        *pos += literal.len();
        true
    } else {
        false
    }
}

fn pile_blob_scan_number(
    bytes: &[u8],
    pos: &mut usize,
) -> bool {
    if bytes.get(*pos) == Some(&b'-') {
        *pos += 1;
    }
    match bytes.get(*pos) {
        Some(b'0') => *pos += 1,
        Some(b'1'..=b'9') => {
            while matches!(
                bytes.get(*pos), Some(b'0'..=b'9'))
            {
                *pos += 1;
            }
        }
        _ => return false,
    }
    if bytes.get(*pos) == Some(&b'.') {
        *pos += 1;
        if !matches!(
            bytes.get(*pos), Some(b'0'..=b'9'))
        {
            return false;
        }
        while matches!(
            bytes.get(*pos), Some(b'0'..=b'9'))
        {
            *pos += 1;
        }
    }
    if matches!(bytes.get(*pos), Some(b'e' | b'E')) {
        *pos += 1;
        if matches!(
            bytes.get(*pos), Some(b'+' | b'-'))
        {
            *pos += 1;
        }
        if !matches!(
            bytes.get(*pos), Some(b'0'..=b'9'))
        {
            return false;
        }
        while matches!(
            bytes.get(*pos), Some(b'0'..=b'9'))
        {
            *pos += 1;
        }
    }
    true
}

fn pile_blob_scan_hex4(
    bytes: &[u8],
    pos: &mut usize,
) -> Option<u32> {
    let mut value = 0u32;
    for _ in 0..4 {
        let byte = *bytes.get(*pos)?;
        *pos += 1;
        value = value * 16 + match byte {
            b'0'..=b'9' => u32::from(byte - b'0'),
            b'a'..=b'f' => {
                u32::from(byte - b'a') + 10
            }
            b'A'..=b'F' => {
                u32::from(byte - b'A') + 10
            }
            _ => return None,
        };
    }
    Some(value)
}

/// Scan one JSON string, decoding escapes
/// (including `\uXXXX` surrogate pairs) exactly
/// as serde_json does; `None` is unparseable and
/// the pin passes through to Horizon's decode.
fn pile_blob_scan_string(
    bytes: &[u8],
    pos: &mut usize,
) -> Option<String> {
    if bytes.get(*pos) != Some(&b'"') {
        return None;
    }
    *pos += 1;
    let mut out = String::new();
    loop {
        let byte = *bytes.get(*pos)?;
        *pos += 1;
        match byte {
            b'"' => return Some(out),
            b'\\' => {
                let escape = *bytes.get(*pos)?;
                *pos += 1;
                match escape {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000c}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let hi = pile_blob_scan_hex4(
                            bytes, pos)?;
                        if (0xD800..0xDC00)
                            .contains(&hi)
                        {
                            if bytes.get(*pos)
                                != Some(&b'\\')
                                || bytes.get(*pos + 1)
                                    != Some(&b'u')
                            {
                                return None;
                            }
                            *pos += 2;
                            let lo =
                                pile_blob_scan_hex4(
                                    bytes, pos)?;
                            if !(0xDC00..0xE000)
                                .contains(&lo)
                            {
                                return None;
                            }
                            out.push(char::from_u32(
                                0x10000
                                    + ((hi - 0xD800)
                                        << 10)
                                    + (lo - 0xDC00),
                            )?);
                        } else if (0xDC00..0xE000)
                            .contains(&hi)
                        {
                            return None;
                        } else {
                            out.push(
                                char::from_u32(hi)?);
                        }
                    }
                    _ => return None,
                }
            }
            0x00..=0x1F => return None,
            _ => {
                // One UTF-8 char; the input is a
                // `&str`, so the sequence is valid.
                let width = if byte < 0x80 {
                    1
                } else if byte >> 5 == 0b110 {
                    2
                } else if byte >> 4 == 0b1110 {
                    3
                } else if byte >> 3 == 0b11110 {
                    4
                } else {
                    return None;
                };
                let start = *pos - 1;
                let text = std::str::from_utf8(
                    bytes.get(start..start + width)?)
                .ok()?;
                out.push_str(text);
                *pos = start + width;
            }
        }
    }
}

/// Placement-chain guard for a decoded feature graph
/// (G1 second-owner check, 2026-12-16): datapack JSON
/// reaches G1 types (`minecraft:bamboo` / `blue_ice` /
/// `block_blob` / `block_pile` / `block_column`) through
/// Horizon's `feature_graph` dispatcher, and a placed
/// chain's modifiers move the origin after
/// `validate_feature_origin` checked it — a decoded
/// `fixed_placement` position is unbounded, and a long
/// offset chain's cumulative reach exceeds the 4096
/// margin — so the graph's every reachable placement
/// chain runs the same `validate_placement_modifiers`
/// guard `horizon_placement_positions` runs, before
/// any RNG draw or block read. Reachable = the placed
/// entry's own chain plus the public nested forms
/// (pillar cap, weighted/sequence/overlay/boolean/
/// random/chance choices), walked through
/// horizon-world's accessor seam
/// (`nested_placed_features` /
/// `nested_configured_features`, exhaustive upstream
/// so a new public nested form cannot slip past a
/// local hand-match). The seam returns `None` for
/// Horizon's private-field containers (root-system
/// tree, vegetation-patch vegetation, coral
/// feature, tree-decorator patch): their nested
/// placement chains still cannot be inspected here
/// (that residual stands), but a pile/blob hidden
/// inside one is closed by the fail-closed JSON pin
/// below (`reject_pile_blob_json`, run by both
/// dispatcher cores before decode), so `None` here
/// is provably pile/blob-free, never read as
/// "no children" for placement purposes.
///
/// Forest-rock single owner (G1, 2026-12-16): a
/// decoded `minecraft:block_blob` anywhere this
/// guard can reach (configured top-level, placed
/// top-level, public nested choices, pillar cap)
/// is rejected before any RNG draw or block read,
/// so Horizon's generic `feature_graph` BlockBlob
/// arm is unreachable through this dispatcher and
/// no second stamp logic lives here.
/// `live48::block_blob` is the sole owner:
/// production forest_rock already routes there
/// (worldgen `decorate_forest_rock` ->
/// `forest_rock_chunk_attempt`, rarity/biome/
/// ground composition included). Routing a
/// configured block_blob through live48 from here
/// is not possible without inventing a second
/// entry: live48 exposes no origin-level
/// block-blob call (its cells helpers are
/// private), and its chunk attempt would corrupt
/// configured-feature semantics (extra rarity +
/// in-square + biome draws). A block_blob nested
/// inside a private-field type is rejected by the
/// JSON pin before decode, same message.
///
/// Block-pile single owner (G1, 2026-12-16): same
/// rejection for a decoded `minecraft:block_pile`
/// (vanilla `pile_snow` / `pile_melon` / `pile_hay`)
/// anywhere this guard can reach, before any RNG
/// draw or block read, so Horizon's generic
/// `feature_graph` BlockPile arm cannot stamp a
/// second snow/melon/hay pile beside
/// `live48::block_pile` (production: structures'
/// village route -> live48 gated snow entry,
/// worldgen `decorate_melon` -> combined melon
/// attempt,
/// `decorate_pile_hay` ->
/// `decoration_hay_pile_attempt`; rarity/biome/
/// reader-remap/ceiling-clip composition included
/// there, absent here). The pile state provider is
/// private in horizon-world (no accessor), so the
/// rejection is state-blind like block_blob's: a
/// pile of any other block is rejected too, and
/// must route through live48's generic pile body
/// (`horizon_block_pile_cells(state)`), never this
/// dispatcher. Unlike block_blob, live48's pile
/// body itself runs Horizon's BlockPile arm
/// through this dispatcher, so the owner enters
/// via `horizon_configured_feature_cells_in_pile_owner`
/// (`block_pile_owner = true` below), which lifts
/// ONLY this arm at the top level; every other
/// guard (placement, origin, block_blob) still
/// applies on that entry. The JSON pin and this
/// decoded guard lift only that top-level pile
/// (the owner's own pile JSON is the root object;
/// the entry is `pub(crate)` live48-only): a pile
/// nested under any accessor-exposed or
/// private-field form still rejects there, and
/// block_blob is never lifted.
fn validate_placed_feature_graph(
    placed: &horizon_world::worldgen::feature_graph::
        PlacedFeatureDefinition,
) -> Result<(), String> {
    validate_placement_modifiers(&placed.placement)
        .map_err(|e| e.to_string())?;
    // A placed wrapper never lifts: the pile-owner
    // lift covers only the root configured pile
    // object itself (live48's own top-level pile
    // JSON through the configured owner entry), so
    // a pile at `placed.feature` -- or nested under
    // it at any depth -- always rejects here, and
    // block_blob is never lifted anywhere. There
    // is deliberately no owner parameter on this
    // path for a future caller to pass `true` to.
    validate_feature_graph(&placed.feature, false)
}

fn validate_feature_graph(
    feature: &horizon_world::worldgen::feature_graph::
        FeatureDefinition,
    block_pile_owner: bool,
) -> Result<(), String> {
    use horizon_world::worldgen::feature_graph::
        FeatureDefinition as F;
    match feature {
        // Forest-rock single owner (see
        // `validate_placed_feature_graph` doc):
        // never let the generic dispatcher stamp a
        // block_blob beside live48::block_blob.
        F::BlockBlob(_) => {
            Err(BLOCK_BLOB_REJECTED.to_string())
        }
        // Block-pile single owner (see
        // `validate_placed_feature_graph` doc):
        // never let the generic dispatcher stamp a
        // snow/melon/hay pile beside
        // live48::block_pile. Only the owner's own
        // entry (`block_pile_owner`) reaches
        // Horizon's BlockPile arm.
        F::BlockPile(_) if !block_pile_owner => {
            Err(BLOCK_PILE_REJECTED.to_string())
        }
        _ => {
            // Accessor seam: every public nested
            // placed form (pillar cap, weighted/
            // sequence/overlay/boolean/random/
            // chance choices) and nested configured
            // form, exhaustive upstream. `None` is a
            // private-field container (root-system /
            // vegetation-patch / coral placed, tree /
            // fallen-tree configured): its nested
            // placement chain stays uninspectable
            // (residual, see doc), but pile/blob
            // inside it was already rejected by
            // `reject_pile_blob_json` in both
            // dispatcher cores before decode, so
            // skipping it here cannot stamp a second
            // pile/blob. The owner lift is
            // top-level only and does not descend
            // through this accessor walk: a nested
            // pile rejects even on the owner entry.
            if let Some(nested) =
                feature.nested_placed_features()
            {
                for placed in nested {
                    validate_placed_feature_graph(
                        placed)?;
                }
            }
            if let Some(nested) =
                feature.nested_configured_features()
            {
                for configured in nested {
                    validate_feature_graph(
                        configured, false)?;
                }
            }
            Ok(())
        }
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod nested_pile_blob_pin_tests {
    use super::*;

    #[test]
    fn bh_pile_blob_private_nested_rejected() {
        // Pile/blob hidden in Horizon's private-field
        // containers (vegetation-patch
        // vegetation_feature, root-system tree,
        // coral feature, tree-decorator patch) must
        // reject before decode/RNG, same single-owner
        // message as the decoded arms; the containers
        // themselves stay dispatchable when clean.
        let pile = r#"{"type":"minecraft:block_pile","state_provider":{"type":"minecraft:simple","state":{"id":"minecraft:hay_block","properties":{"axis":"y"}}}}"#;
        let blob = r#"{"type":"minecraft:block_blob","state":{"id":"minecraft:stone"},"can_place_on":{"type":"minecraft:matching_blocks","blocks":"minecraft:stone"}}"#;
        let placed = |f: &str| format!(
            r#"{{"feature":{f},"placement":[]}}"#);
        let veg_patch = |inner: String| format!(
            r#"{{"type":"minecraft:vegetation_patch","vegetation_feature":{inner}}}"#);
        for (json, needle) in [
            (veg_patch(placed(pile)),
             "live48::block_pile"),
            (format!(
                r#"{{"type":"minecraft:root_system","tree":{}}}"#,
                placed(blob)),
             "live48::block_blob"),
            (format!(
                r#"{{"type":"minecraft:coral_tree","feature":{}}}"#,
                placed(pile)),
             "live48::block_pile"),
            // Tree-decorator patch shape (configured,
            // unplaced) and bare type spelling, which
            // Horizon's identifier normalization
            // decodes as minecraft:block_blob.
            (format!(
                r#"{{"type":"minecraft:tree","decorators":[{{"type":"minecraft:pale_moss_patch","patch":{{"type":"block_blob"}}}}]}}"#),
             "live48::block_blob"),
        ] {
            let err = reject_pile_blob_json(&json, false)
                .expect_err("private-nested pile/blob");
            assert!(err.contains(needle), "{err}");
            // Owner lift is root-only: a pile/blob
            // nested in a private container rejects
            // on the owner entry too, never lifted.
            assert!(reject_pile_blob_json(&json, true)
                .is_err());
        }
        // Clean private container passes the pin.
        reject_pile_blob_json(
            &veg_patch(placed(
                r#"{"type":"minecraft:simple_block","to_place":{"type":"minecraft:simple","state":{"id":"minecraft:short_grass"}}}"#)),
            false)
        .expect("clean vegetation_patch");
        // The owner's own root pile JSON is the one
        // lift: passes the owner pin, rejects the
        // generic pin.
        reject_pile_blob_json(pile, true)
            .expect("owner root pile");
        assert!(reject_pile_blob_json(pile, false)
            .is_err());
        // Entry wiring: configured dispatch rejects
        // the hidden pile before decode, RNG intact.
        let ground = |_x: i32, y: i32, _z: i32| {
            (y == 63).then_some("minecraft:grass_block")
        };
        let mut rng = LegacyRandom::new(5);
        let err = horizon_configured_feature_cells(
            &veg_patch(placed(pile)),
            (8, 64, 8), &mut rng, ground)
            .expect_err("hidden pile dispatch");
        assert!(err.contains("live48::block_pile"),
                "{err}");
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(5).next_long());
        // Owner entry wiring: the hidden pile
        // rejects there too (root-only lift),
        // before decode, RNG intact.
        let mut rng = LegacyRandom::new(5);
        let err =
            horizon_configured_feature_cells_in_pile_owner(
                &veg_patch(placed(pile)), (8, 64, 8),
                &mut rng, &ground, None,
                MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
            .expect_err("owner hidden pile dispatch");
        assert!(err.contains("live48::block_pile"),
                "{err}");
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(5).next_long());
    }

    #[test]
    fn bh_pile_blob_owner_lift_root_only_never_blob() {
        // Root-only lift, pinned at its edges: the
        // owner flag lifts the root pile object and
        // nothing else -- a root blob, a pile/blob
        // nested inside the owner's own root pile, an
        // array-root pile/blob, and a pile in a
        // fallen-tree decorator patch (private-field,
        // accessor `None`) all reject on the owner
        // pin too. Entry wiring: placed dispatch
        // rejects a private-nested blob, and the
        // owner entry rejects a root blob and a blob
        // nested in its root pile, RNG intact.
        let pile = r#"{"type":"minecraft:block_pile","state_provider":{"type":"minecraft:simple","state":{"id":"minecraft:hay_block","properties":{"axis":"y"}}}}"#;
        let blob = r#"{"type":"minecraft:block_blob","state":{"id":"minecraft:stone"},"can_place_on":{"type":"minecraft:matching_blocks","blocks":"minecraft:stone"}}"#;
        let root_pile_with = |inner: &str| format!(
            r#"{{"type":"minecraft:block_pile","state_provider":{{"type":"minecraft:simple","state":{{"id":"minecraft:hay_block","properties":{{"axis":"y"}}}}}},"nested":{inner}}}"#);
        for (json, needle) in [
            (blob.to_string(), "live48::block_blob"),
            (root_pile_with(pile), "live48::block_pile"),
            (root_pile_with(blob), "live48::block_blob"),
            (format!("[{pile}]"), "live48::block_pile"),
            (format!("[{blob}]"), "live48::block_blob"),
            (format!(
                r#"{{"type":"minecraft:fallen_tree","log_decorators":[{{"type":"minecraft:pale_moss_patch","patch":{pile}}}]}}"#),
             "live48::block_pile"),
        ] {
            for owner in [false, true] {
                let err = reject_pile_blob_json(&json, owner)
                    .expect_err("never-lifted pile/blob");
                assert!(err.contains(needle),
                        "owner={owner} {err}");
            }
        }
        let ground = |_x: i32, y: i32, _z: i32| {
            (y == 63).then_some("minecraft:grass_block")
        };
        // Placed entry: blob hidden in a private
        // vegetation-patch container rejects pre-decode.
        let placed_hidden_blob = format!(
            r#"{{"feature":{{"type":"minecraft:vegetation_patch","vegetation_feature":{{"feature":{blob},"placement":[]}}}},"placement":[]}}"#);
        let mut rng = LegacyRandom::new(5);
        let err = horizon_placed_feature_cells(
            &placed_hidden_blob, (8, 64, 8), &mut rng, ground)
            .expect_err("placed hidden blob dispatch");
        assert!(err.contains("live48::block_blob"), "{err}");
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(5).next_long());
        // Owner entry: blob is never lifted, at the
        // root or nested inside the owner's root pile.
        for json in [blob.to_string(), root_pile_with(blob)] {
            let mut rng = LegacyRandom::new(5);
            let err =
                horizon_configured_feature_cells_in_pile_owner(
                    &json, (8, 64, 8), &mut rng, &ground, None,
                    MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
                .expect_err("owner blob dispatch");
            assert!(err.contains("live48::block_blob"),
                    "{err}");
            assert_eq!(rng.next_long(),
                       LegacyRandom::new(5).next_long());
        }
    }

    #[test]
    fn bh_pile_blob_owner_lift_placed_array_decorator() {
        // Root-only lift, remaining edges: a placed
        // wrapper around the pile (the lift is the
        // root CONFIGURED object only), a pile/blob
        // nested in an array inside the owner's root
        // pile, bare/empty-namespace spellings nested
        // in the root pile, a pile/blob directly in a
        // tree/fallen-tree decorator array or a
        // decorator patch, and doubly-array-nested
        // pile/blob all reject on the owner pin too;
        // a bare-spelling root blob is never lifted,
        // while a bare-spelling root pile is the same
        // feature the owner lift exists for. Decoded
        // guard: owner lifts the decoded root pile
        // only, never a decoded blob, and the placed
        // graph validator has no lift at all. Entry
        // wiring: owner entry rejects the placed
        // wrapper and the root pile carrying a second
        // pile, RNG intact.
        let pile = r#"{"type":"minecraft:block_pile","state_provider":{"type":"minecraft:simple","state":{"id":"minecraft:hay_block","properties":{"axis":"y"}}}}"#;
        let blob = r#"{"type":"minecraft:block_blob","state":{"id":"minecraft:stone"},"can_place_on":{"type":"minecraft:matching_blocks","blocks":"minecraft:stone"}}"#;
        let root_pile_with = |inner: &str| format!(
            r#"{{"type":"minecraft:block_pile","state_provider":{{"type":"minecraft:simple","state":{{"id":"minecraft:hay_block","properties":{{"axis":"y"}}}}}},"nested":{inner}}}"#);
        for (json, needle) in [
            (format!(
                r#"{{"feature":{pile},"placement":[]}}"#),
             "live48::block_pile"),
            (format!(
                r#"{{"feature":{blob},"placement":[]}}"#),
             "live48::block_blob"),
            (root_pile_with(&format!("[{pile}]")),
             "live48::block_pile"),
            (root_pile_with(&format!("[{blob}]")),
             "live48::block_blob"),
            (root_pile_with(r#"{"type":"block_pile"}"#),
             "live48::block_pile"),
            (root_pile_with(r#"{"type":":block_blob"}"#),
             "live48::block_blob"),
            (format!(
                r#"{{"type":"minecraft:tree","decorators":[{pile}]}}"#),
             "live48::block_pile"),
            (format!(
                r#"{{"type":"minecraft:tree","decorators":[{blob}]}}"#),
             "live48::block_blob"),
            (format!(
                r#"{{"type":"minecraft:fallen_tree","log_decorators":[{pile}]}}"#),
             "live48::block_pile"),
            (format!(
                r#"{{"type":"minecraft:fallen_tree","log_decorators":[{{"type":"minecraft:pale_moss_patch","patch":{blob}}}]}}"#),
             "live48::block_blob"),
            (format!("[[{pile}]]"), "live48::block_pile"),
            (format!("[[{blob}]]"), "live48::block_blob"),
            (r#"{"type":"block_blob"}"#.to_string(),
             "live48::block_blob"),
            (r#"{"type":":block_blob"}"#.to_string(),
             "live48::block_blob"),
        ] {
            for owner in [false, true] {
                let err = reject_pile_blob_json(&json, owner)
                    .expect_err("never-lifted pile/blob");
                assert!(err.contains(needle),
                        "owner={owner} {err}");
            }
        }
        // Bare root pile = the owner's own feature
        // under Horizon's identifier normalization:
        // lifted on the owner pin, rejected generic.
        reject_pile_blob_json(r#"{"type":":block_pile"}"#, true)
            .expect("owner bare root pile");
        assert!(reject_pile_blob_json(
            r#"{"type":":block_pile"}"#, false).is_err());
        // Decoded guard pins, independent of the JSON
        // pin: root pile lifts for the owner only,
        // blob never, placed graph never.
        let pile_feature = veg_feature(pile)
            .expect("decode root pile");
        validate_feature_graph(&pile_feature, true)
            .expect("owner decoded root pile");
        assert!(validate_feature_graph(&pile_feature, false)
            .expect_err("generic decoded pile")
            .contains("live48::block_pile"));
        let blob_feature = veg_feature(blob)
            .expect("decode root blob");
        assert!(validate_feature_graph(&blob_feature, true)
            .expect_err("owner decoded blob")
            .contains("live48::block_blob"));
        let placed_pile = veg_placed_feature(&format!(
            r#"{{"feature":{pile},"placement":[]}}"#))
            .expect("decode placed pile");
        assert!(validate_placed_feature_graph(&placed_pile)
            .expect_err("placed pile never lifts")
            .contains("live48::block_pile"));
        // Owner entry wiring: placed wrapper and a
        // second pile inside the root pile reject
        // before decode, RNG intact.
        let ground = |_x: i32, y: i32, _z: i32| {
            (y == 63).then_some("minecraft:grass_block")
        };
        for json in [
            format!(r#"{{"feature":{pile},"placement":[]}}"#),
            root_pile_with(pile),
        ] {
            let mut rng = LegacyRandom::new(5);
            let err =
                horizon_configured_feature_cells_in_pile_owner(
                    &json, (8, 64, 8), &mut rng, &ground, None,
                    MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
                .expect_err("owner non-root pile dispatch");
            assert!(err.contains("live48::block_pile"),
                    "{err}");
            assert_eq!(rng.next_long(),
                       LegacyRandom::new(5).next_long());
        }
    }

    #[test]
    fn bh_pile_blob_bare_spelling_generic_dispatch_rejected() {
        // Horizon's identifier normalization decodes
        // bare and empty-namespace type spellings as
        // `minecraft:` (density::identifier), so the
        // generic configured/placed dispatchers must
        // reject those spellings of block_blob /
        // block_pile exactly like the namespaced
        // form: before any RNG draw, naming the
        // live48 sole owner. (Namespaced top-level,
        // placed and nested forms are pinned by
        // bh_block_{blob,pile}_generic_dispatch_
        // rejected; private-nested forms above.)
        let ground = |_x: i32, y: i32, _z: i32| {
            (y == 63).then_some("minecraft:grass_block")
        };
        let blob = |kind: &str| format!(
            r#"{{"type":"{kind}","state":{{"id":"minecraft:stone"}},"can_place_on":{{"type":"minecraft:matching_blocks","blocks":"minecraft:stone"}}}}"#);
        let pile = |kind: &str| format!(
            r#"{{"type":"{kind}","state_provider":{{"type":"minecraft:simple","state":{{"id":"minecraft:hay_block","properties":{{"axis":"y"}}}}}}}}"#);
        for (json, needle) in [
            (blob("block_blob"), "live48::block_blob"),
            (blob(":block_blob"), "live48::block_blob"),
            (pile("block_pile"), "live48::block_pile"),
            (pile(":block_pile"), "live48::block_pile"),
        ] {
            // Configured top-level.
            let mut rng = LegacyRandom::new(5);
            let err = horizon_configured_feature_cells(
                &json, (8, 64, 8), &mut rng, ground)
                .expect_err("bare-spelling configured");
            assert!(err.contains(needle), "{err}");
            assert_eq!(rng.next_long(),
                       LegacyRandom::new(5).next_long());
            // Placed top-level.
            let placed = format!(
                r#"{{"feature":{json},"placement":[]}}"#);
            let mut rng = LegacyRandom::new(5);
            let err = horizon_placed_feature_cells(
                &placed, (8, 64, 8), &mut rng, ground)
                .expect_err("bare-spelling placed");
            assert!(err.contains(needle), "{err}");
            assert_eq!(rng.next_long(),
                       LegacyRandom::new(5).next_long());
        }
    }

    #[test]
    fn bh_pile_blob_normalized_nested_owner_root() {
        // Normalized spellings at every depth: bare
        // and empty-namespace pile/blob nested in a
        // private-field container, unicode-escaped
        // type key/value/colon (serde_json and
        // Horizon both decode the escapes before
        // identifier normalization), and a duplicate
        // `type` key whose last value is pile/blob
        // (last-wins in both the pin's Value and
        // Horizon's BTreeMap Object) all reject on
        // the generic pin AND the owner pin: the
        // owner lift is the root pile object only,
        // never a nested/normalized second pile and
        // never a blob. Entry wiring: generic
        // configured dispatch rejects a private-
        // nested bare pile pre-decode, RNG intact;
        // the owner entry stamps a bare/empty-
        // namespace ROOT pile (same feature under
        // normalization) while generic rejects it,
        // and rejects bare/empty-namespace root
        // blob and a bare pile nested in its root.
        let pile = |kind: &str| format!(
            r#"{{"type":"{kind}","state_provider":{{"type":"minecraft:simple","state":{{"id":"minecraft:hay_block","properties":{{"axis":"y"}}}}}}}}"#);
        let blob = |kind: &str| format!(
            r#"{{"type":"{kind}","state":{{"id":"minecraft:stone"}},"can_place_on":{{"type":"minecraft:matching_blocks","blocks":"minecraft:stone"}}}}"#);
        let placed = |f: &str| format!(
            r#"{{"feature":{f},"placement":[]}}"#);
        let veg_patch = |inner: String| format!(
            r#"{{"type":"minecraft:vegetation_patch","vegetation_feature":{inner}}}"#);
        let root_pile_with = |inner: &str| format!(
            r#"{{"type":"minecraft:block_pile","state_provider":{{"type":"minecraft:simple","state":{{"id":"minecraft:hay_block","properties":{{"axis":"y"}}}}}},"nested":{inner}}}"#);
        for (json, needle) in [
            (veg_patch(placed(&pile("block_pile"))),
             "live48::block_pile"),
            (veg_patch(placed(&blob(":block_blob"))),
             "live48::block_blob"),
            (format!(
                r#"{{"type":"minecraft:tree","decorators":[{{"type":"minecraft:pale_moss_patch","patch":{}}}]}}"#,
                pile(":block_pile")),
             "live48::block_pile"),
            (r#"{"type":"minecraft:block\u005fpile"}"#
                .to_string(),
             "live48::block_pile"),
            (r#"{"ty\u0070e":"block_blob"}"#.to_string(),
             "live48::block_blob"),
            (root_pile_with(
                r#"{"type":"minecraft\u003ablock_blob"}"#),
             "live48::block_blob"),
            (r#"{"type":"minecraft:simple_block","type":"minecraft:block_pile"}"#
                .to_string(),
             "live48::block_pile"),
            (root_pile_with(
                r#"{"type":"minecraft:simple_block","type":":block_blob"}"#),
             "live48::block_blob"),
        ] {
            for owner in [false, true] {
                let err = reject_pile_blob_json(&json, owner)
                    .expect_err("normalized nested pile/blob");
                assert!(err.contains(needle),
                        "owner={owner} {err}");
            }
        }
        let ground = |_x: i32, y: i32, _z: i32| {
            (y == 63).then_some("minecraft:grass_block")
        };
        // Generic entry: private-nested bare pile.
        let mut rng = LegacyRandom::new(5);
        let err = horizon_configured_feature_cells(
            &veg_patch(placed(&pile("block_pile"))),
            (8, 64, 8), &mut rng, ground)
            .expect_err("nested bare pile dispatch");
        assert!(err.contains("live48::block_pile"),
                "{err}");
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(5).next_long());
        // Root pile, bare/empty-namespace: generic
        // rejects (RNG intact), owner stamps.
        for kind in ["block_pile", ":block_pile"] {
            let json = pile(kind);
            let mut rng = LegacyRandom::new(5);
            let err = horizon_configured_feature_cells(
                &json, (8, 64, 8), &mut rng, ground)
                .expect_err("generic root pile spelling");
            assert!(err.contains("live48::block_pile"),
                    "{err}");
            assert_eq!(rng.next_long(),
                       LegacyRandom::new(5).next_long());
            let mut any_cells = false;
            for seed in 0..32i64 {
                let out =
                    horizon_configured_feature_cells_in_pile_owner(
                        &json, (8, 64, 8),
                        &mut LegacyRandom::new(seed),
                        &ground, None,
                        MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
                    .expect("owner root pile spelling");
                any_cells |= !out.cells.is_empty();
            }
            assert!(any_cells, "{kind}: owner placed none");
        }
        // Owner entry: root blob any spelling and a
        // bare pile nested in the root pile reject,
        // RNG intact (blob never lifted, lift
        // root-only).
        for (json, needle) in [
            (blob("block_blob"), "live48::block_blob"),
            (blob(":block_blob"), "live48::block_blob"),
            (root_pile_with(&pile("block_pile")),
             "live48::block_pile"),
        ] {
            let mut rng = LegacyRandom::new(5);
            let err =
                horizon_configured_feature_cells_in_pile_owner(
                    &json, (8, 64, 8), &mut rng, &ground,
                    None, MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
                .expect_err("owner non-root pile/blob");
            assert!(err.contains(needle), "{err}");
            assert_eq!(rng.next_long(),
                       LegacyRandom::new(5).next_long());
        }
    }

    #[test]
    fn bh_pile_blob_unicode_duplicate_type_nested_rejected() {
        // Duplicate `type` entries with
        // unicode-escaped key/value/colon
        // spellings, nested in a private-field
        // container: EVERY occurrence counts,
        // either order. A pile/blob first entry
        // behind a benign duplicate `type` (which
        // a last-wins Value/BTreeMap collapse
        // would hide) rejects exactly like
        // benign-first, on the generic and owner
        // pins; the owner lift is a sole root
        // `type` entry only, so a root pile with
        // any duplicate `type` rejects on the
        // owner pin too. Clean duplicates and
        // pile/blob text inside a string value
        // pass the pin (members only), and
        // unparseable JSON passes through to
        // Horizon's decode. Entry wiring: generic
        // configured, owner and placed dispatch
        // reject pre-decode, RNG intact.
        let placed = |f: &str| format!(
            r#"{{"feature":{f},"placement":[]}}"#);
        let veg_patch = |inner: String| format!(
            r#"{{"type":"minecraft:vegetation_patch","vegetation_feature":{inner}}}"#);
        let dup_pile_first =
            r#"{"ty\u0070e":"minecraft:block_pile","type":"minecraft:simple_block"}"#;
        let dup_pile_last =
            r#"{"type":"minecraft:simple_block","type":"minecraft:block\u005fpile"}"#;
        let dup_blob_first =
            r#"{"type":"minecraft\u003ablock_blob","ty\u0070e":"minecraft:simple_block"}"#;
        let dup_blob_last =
            r#"{"type":"minecraft:simple_block","type":":block_blob"}"#;
        for (json, needle) in [
            (veg_patch(placed(dup_pile_first)),
             "live48::block_pile"),
            (veg_patch(placed(dup_pile_last)),
             "live48::block_pile"),
            (veg_patch(placed(dup_blob_first)),
             "live48::block_blob"),
            (veg_patch(placed(dup_blob_last)),
             "live48::block_blob"),
            (dup_pile_first.to_string(),
             "live48::block_pile"),
            (dup_pile_last.to_string(),
             "live48::block_pile"),
            (r#"{"type":"minecraft:block_pile","type":"minecraft:block_pile"}"#
                .to_string(),
             "live48::block_pile"),
        ] {
            for owner in [false, true] {
                let err = reject_pile_blob_json(
                    &json, owner)
                    .expect_err(
                        "unicode duplicate type pile/blob");
                assert!(err.contains(needle),
                        "owner={owner} {err}");
            }
        }
        reject_pile_blob_json(
            &veg_patch(placed(
                r#"{"type":"minecraft:simple_block","type":"minecraft:simple_block"}"#)),
            false)
        .expect("clean duplicate type");
        reject_pile_blob_json(
            r#"{"type":"minecraft:simple_block","note":"{\"type\":\"minecraft:block_pile\"}"}"#,
            false)
        .expect("string-value type text");
        reject_pile_blob_json(
            r#"{"type":"minecraft:block_pile","#,
            false)
        .expect("unparseable pass-through");
        let ground = |_x: i32, y: i32, _z: i32| {
            (y == 63).then_some("minecraft:grass_block")
        };
        // Generic configured: nested duplicate
        // pile first rejects pre-decode.
        let mut rng = LegacyRandom::new(5);
        let err = horizon_configured_feature_cells(
            &veg_patch(placed(dup_pile_first)),
            (8, 64, 8), &mut rng, ground)
            .expect_err("nested dup pile dispatch");
        assert!(err.contains("live48::block_pile"),
                "{err}");
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(5).next_long());
        // Owner entry: nested duplicate blob and
        // root duplicate pile reject pre-decode.
        for (json, needle) in [
            (veg_patch(placed(dup_blob_first)),
             "live48::block_blob"),
            (dup_pile_first.to_string(),
             "live48::block_pile"),
        ] {
            let mut rng = LegacyRandom::new(5);
            let err =
                horizon_configured_feature_cells_in_pile_owner(
                    &json, (8, 64, 8), &mut rng,
                    &ground, None,
                    MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
                .expect_err("owner dup pile/blob dispatch");
            assert!(err.contains(needle), "{err}");
            assert_eq!(rng.next_long(),
                       LegacyRandom::new(5).next_long());
        }
        // Placed entry: duplicate blob nested in
        // the private container rejects pre-decode.
        let mut rng = LegacyRandom::new(5);
        let err = horizon_placed_feature_cells(
            &placed(&veg_patch(placed(dup_blob_last))),
            (8, 64, 8), &mut rng, ground)
            .expect_err("placed nested dup blob dispatch");
        assert!(err.contains("live48::block_blob"),
                "{err}");
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(5).next_long());
    }

    #[test]
    fn bh_pile_blob_unicode_nested_rejected() {
        // Single `type` entry, unicode-escaped in
        // key, value, colon or underscore (upper-
        // and lower-case hex), nested in a
        // private-field container, a decorator
        // patch, an array, or the owner's own root
        // pile: serde_json decodes the escapes
        // before Horizon's identifier
        // normalization, so the pin rejects exactly
        // like the plain spelling, generic AND
        // owner (lift is the sole root pile only,
        // blob never), blob taking precedence when
        // both appear. A clean unicode-escaped
        // benign nested type and pile text inside
        // a string value pass the pin. Entry
        // wiring: generic, owner and placed
        // dispatch reject a nested unicode
        // pile/blob pre-decode, RNG intact; the
        // owner entry stamps a unicode-escaped
        // root pile while generic rejects it.
        let placed = |f: &str| format!(
            r#"{{"feature":{f},"placement":[]}}"#);
        let veg_patch = |inner: String| format!(
            r#"{{"type":"minecraft:vegetation_patch","vegetation_feature":{inner}}}"#);
        let root_pile_with = |inner: &str| format!(
            r#"{{"type":"minecraft:block_pile","state_provider":{{"type":"minecraft:simple","state":{{"id":"minecraft:hay_block","properties":{{"axis":"y"}}}}}},"nested":{inner}}}"#);
        let moss_patch = |inner: &str| format!(
            r#"{{"type":"minecraft:pale_moss_patch","patch":{inner}}}"#);
        for (json, needle) in [
            (veg_patch(placed(
                r#"{"ty\u0070e":"minecraft:block_pile"}"#)),
             "live48::block_pile"),
            (veg_patch(placed(
                r#"{"type":"minecraft:block\u005Fpile"}"#)),
             "live48::block_pile"),
            (format!(
                r#"{{"type":"minecraft:root_system","tree":{}}}"#,
                placed(
                    r#"{"type":"minecraft\u003Ablock_blob"}"#)),
             "live48::block_blob"),
            (format!(
                r#"{{"type":"minecraft:coral_tree","feature":{}}}"#,
                placed(
                    r#"{"\u0074ype":"\u0062lock_blob"}"#)),
             "live48::block_blob"),
            (format!(
                r#"{{"type":"minecraft:tree","decorators":[{}]}}"#,
                moss_patch(
                    r#"{"type":"\u003ablock_pile"}"#)),
             "live48::block_pile"),
            (format!(
                r#"{{"type":"minecraft:fallen_tree","log_decorators":[{}]}}"#,
                moss_patch(
                    r#"{"type":"mine\u0063raft:block_blob"}"#)),
             "live48::block_blob"),
            (root_pile_with(
                r#"{"ty\u0070e":"block_pile"}"#),
             "live48::block_pile"),
            (root_pile_with(
                r#"{"type":":block\u005fblob"}"#),
             "live48::block_blob"),
            (r#"[[{"type":"minecraft:block\u005fpile"}]]"#
                .to_string(),
             "live48::block_pile"),
            (r#"[[{"type":"minecraft\u003ablock_blob"}]]"#
                .to_string(),
             "live48::block_blob"),
            // Both present: blob takes precedence.
            (r#"[{"type":"minecraft:block\u005fpile"},{"ty\u0070e":"block_blob"}]"#
                .to_string(),
             "live48::block_blob"),
        ] {
            for owner in [false, true] {
                let err = reject_pile_blob_json(
                    &json, owner)
                    .expect_err(
                        "unicode nested pile/blob");
                assert!(err.contains(needle),
                        "owner={owner} {err}");
            }
        }
        // Clean controls: benign unicode-escaped
        // nested type, and pile text that is only
        // a string value, are not members.
        for owner in [false, true] {
            reject_pile_blob_json(
                &veg_patch(placed(
                    r#"{"ty\u0070e":"minecraft:simple\u005fblock"}"#)),
                owner)
            .expect("clean unicode nested type");
        }
        reject_pile_blob_json(
            r#"{"type":"minecraft:simple_block","note":"{\"ty\u0070e\":\"minecraft:block_pile\"}"}"#,
            false)
        .expect("string-value unicode type text");
        // Sole lift, unicode spelling: the root
        // pile object itself, owner pin only.
        let root_pile =
            r#"{"ty\u0070e":"minecraft:block\u005fpile","state_provider":{"type":"minecraft:simple","state":{"id":"minecraft:hay_block","properties":{"axis":"y"}}}}"#;
        reject_pile_blob_json(root_pile, true)
            .expect("owner unicode root pile");
        assert!(reject_pile_blob_json(root_pile, false)
            .expect_err("generic unicode root pile")
            .contains("live48::block_pile"));
        let ground = |_x: i32, y: i32, _z: i32| {
            (y == 63).then_some("minecraft:grass_block")
        };
        // Generic entry: nested unicode pile and
        // the unicode root pile reject pre-decode.
        for json in [
            veg_patch(placed(
                r#"{"ty\u0070e":"minecraft:block_pile"}"#)),
            root_pile.to_string(),
        ] {
            let mut rng = LegacyRandom::new(5);
            let err = horizon_configured_feature_cells(
                &json, (8, 64, 8), &mut rng, ground)
                .expect_err(
                    "generic unicode pile dispatch");
            assert!(err.contains("live48::block_pile"),
                    "{err}");
            assert_eq!(rng.next_long(),
                       LegacyRandom::new(5).next_long());
        }
        // Owner entry: unicode blob nested in its
        // root pile rejects pre-decode, RNG intact.
        let mut rng = LegacyRandom::new(5);
        let err =
            horizon_configured_feature_cells_in_pile_owner(
                &root_pile_with(
                    r#"{"type":":block\u005fblob"}"#),
                (8, 64, 8), &mut rng, &ground, None,
                MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
            .expect_err("owner unicode nested blob");
        assert!(err.contains("live48::block_blob"),
                "{err}");
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(5).next_long());
        // Placed entry: unicode blob nested in the
        // private container rejects pre-decode.
        let mut rng = LegacyRandom::new(5);
        let err = horizon_placed_feature_cells(
            &placed(&veg_patch(placed(
                r#"{"\u0074ype":"\u0062lock_blob"}"#))),
            (8, 64, 8), &mut rng, ground)
            .expect_err("placed unicode nested blob");
        assert!(err.contains("live48::block_blob"),
                "{err}");
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(5).next_long());
        // Owner entry stamps the unicode-escaped
        // root pile (same feature after decode).
        let mut any_cells = false;
        for seed in 0..32i64 {
            let out =
                horizon_configured_feature_cells_in_pile_owner(
                    root_pile, (8, 64, 8),
                    &mut LegacyRandom::new(seed),
                    &ground, None,
                    MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
                .expect("owner unicode root pile stamp");
            any_cells |= !out.cells.is_empty();
        }
        assert!(any_cells, "owner unicode pile placed none");
    }

    #[test]
    fn bh_pile_blob_owner_lift_root_only_nested_decorator() {
        // Owner lift is the root pile object ONLY:
        // a pile/blob nested in a decorator --
        // inside the owner's own root pile, in a
        // fallen-tree stump_decorators array or its
        // pale-moss patch, or doubly nested
        // (decorator patch holding a tree/fallen
        // tree whose own decorators hold the
        // pile/blob) -- rejects on the generic AND
        // owner pins, never lifted. The bare root
        // pile alone is the sole lift. Entry
        // wiring: owner dispatch rejects the root
        // pile carrying a decorator-nested pile and
        // a stump-decorator blob, generic dispatch
        // rejects a decorator-patch pile, all
        // pre-decode with RNG intact.
        let pile = r#"{"type":"minecraft:block_pile","state_provider":{"type":"minecraft:simple","state":{"id":"minecraft:hay_block","properties":{"axis":"y"}}}}"#;
        let blob = r#"{"type":"minecraft:block_blob","state":{"id":"minecraft:stone"},"can_place_on":{"type":"minecraft:matching_blocks","blocks":"minecraft:stone"}}"#;
        let root_pile_with = |inner: &str| format!(
            r#"{{"type":"minecraft:block_pile","state_provider":{{"type":"minecraft:simple","state":{{"id":"minecraft:hay_block","properties":{{"axis":"y"}}}}}},"nested":{inner}}}"#);
        let tree_decorators = |inner: &str| format!(
            r#"{{"type":"minecraft:tree","decorators":[{inner}]}}"#);
        let stump_decorators = |inner: &str| format!(
            r#"{{"type":"minecraft:fallen_tree","stump_decorators":[{inner}]}}"#);
        let moss_patch = |inner: &str| format!(
            r#"{{"type":"minecraft:pale_moss_patch","patch":{inner}}}"#);
        for (json, needle) in [
            (root_pile_with(&tree_decorators(pile)),
             "live48::block_pile"),
            (root_pile_with(
                &tree_decorators(&moss_patch(blob))),
             "live48::block_blob"),
            (stump_decorators(pile),
             "live48::block_pile"),
            (stump_decorators(blob),
             "live48::block_blob"),
            (stump_decorators(&moss_patch(pile)),
             "live48::block_pile"),
            (stump_decorators(&moss_patch(blob)),
             "live48::block_blob"),
            (tree_decorators(
                &moss_patch(&tree_decorators(pile))),
             "live48::block_pile"),
            (tree_decorators(
                &moss_patch(&stump_decorators(blob))),
             "live48::block_blob"),
        ] {
            for owner in [false, true] {
                let err = reject_pile_blob_json(
                    &json, owner)
                    .expect_err(
                        "nested-decorator pile/blob");
                assert!(err.contains(needle),
                        "owner={owner} {err}");
            }
        }
        // Sole lift: the root pile object itself.
        reject_pile_blob_json(pile, true)
            .expect("owner root pile lift");
        assert!(reject_pile_blob_json(pile, false)
            .is_err());
        let ground = |_x: i32, y: i32, _z: i32| {
            (y == 63).then_some("minecraft:grass_block")
        };
        // Owner entry: decorator-nested pile inside
        // its root pile, and stump-decorator blob,
        // reject pre-decode, RNG intact.
        for (json, needle) in [
            (root_pile_with(&tree_decorators(pile)),
             "live48::block_pile"),
            (stump_decorators(&moss_patch(blob)),
             "live48::block_blob"),
        ] {
            let mut rng = LegacyRandom::new(5);
            let err =
                horizon_configured_feature_cells_in_pile_owner(
                    &json, (8, 64, 8), &mut rng,
                    &ground, None,
                    MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
                .expect_err(
                    "owner nested-decorator dispatch");
            assert!(err.contains(needle), "{err}");
            assert_eq!(rng.next_long(),
                       LegacyRandom::new(5).next_long());
        }
        // Generic entry: decorator-patch pile
        // rejects pre-decode, RNG intact.
        let mut rng = LegacyRandom::new(5);
        let err = horizon_configured_feature_cells(
            &tree_decorators(&moss_patch(pile)),
            (8, 64, 8), &mut rng, ground)
            .expect_err("generic nested-decorator dispatch");
        assert!(err.contains("live48::block_pile"),
                "{err}");
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(5).next_long());
    }
}

/// Run one configured feature (datapack JSON, e.g.
/// `minecraft:tree`, `minecraft:fallen_tree`,
/// `minecraft:vegetation_patch`, `minecraft:huge_red_mushroom`,
/// `minecraft:multiface_growth`, `minecraft:bamboo`,
/// `minecraft:simple_block`, `minecraft:glowstone_blob`
/// via the glowstone-cluster arm, ...) through Horizon's
/// own dispatcher at `origin`, reading existing blocks from
/// `block` (short or `minecraft:`-prefixed name, `None` =
/// air; the closure must answer terrain, not just an
/// overlay, for ground/support checks). Decoded features
/// are cached per thread by JSON. Errors are Horizon's
/// decode/execution errors as text (unknown block outside
/// the palette, malformed JSON, ...); on execution error
/// no cells are returned.
pub fn horizon_configured_feature_cells(
    json: &str,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    horizon_configured_feature_cells_with(
        json, origin, rng, &block, None)
}

/// `horizon_configured_feature_cells` with a caller
/// surface-height function (first air y per column) for
/// heightmap queries, instead of scanning `block`.
/// Overworld bounds/sea level, seed 0 — see
/// `horizon_configured_feature_cells_in` for other
/// dimensions. Zero external callers; live only as
/// the internal delegate of the plain entry (ledger).
pub fn horizon_configured_feature_cells_with(
    json: &str,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    height: Option<&dyn Fn(i32, i32) -> i32>,
) -> Result<HorizonFeatureOutcome, String> {
    horizon_configured_feature_cells_in(
        json, origin, rng, block, height,
        MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
}

/// Configured feature with explicit dimension bounds,
/// sea level and world seed (nether/end callers must not
/// run with the overworld values the plain entry uses:
/// generation-depth, heightmap scan and sea-level
/// queries read them). Inverted/extreme/overspan
/// bounds and an origin within 4096 of an i32
/// extreme error before any RNG draw
/// (`validate_dimension_bounds` /
/// `validate_feature_origin`). LIVE: dimensions nether fungus and
/// live48 vegetation/disk/block-pile/vines/projected/
/// block-column call this entry (module ledger).
#[allow(clippy::too_many_arguments)]
pub fn horizon_configured_feature_cells_in(
    json: &str,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    height: Option<&dyn Fn(i32, i32) -> i32>,
    min_y: i32, max_y: i32, sea_level: i32, world_seed: i64,
) -> Result<HorizonFeatureOutcome, String> {
    // Plain entry: ticks/marks are recorded by the
    // adapter and explicitly discarded here — callers
    // whose feature schedules ticks (simple_block
    // `schedule_tick`) or marks postprocessing (sculk
    // vein, disk) must use the `_with_effects` entry.
    // Spawner/loot are NOT discardable: a monster
    // room through here errors instead of silently
    // stamping a mob-less spawner / loot-less chest.
    let (outcome, effects) =
        horizon_configured_feature_cells_in_with_effects(
            json, origin, rng, block, height,
            min_y, max_y, sea_level, world_seed)?;
    effects.reject_discarded_spawner_loot(
        "horizon_configured_feature_cells_in")?;
    Ok(outcome)
}

/// `horizon_configured_feature_cells_in` plus the
/// side effects Horizon requested (scheduled ticks,
/// postprocessing marks, spawner/loot assignments)
/// in call order. On execution error nothing is
/// returned, effects included. Lake surface ice
/// never forms through this entry (no biome source;
/// `horizon_lake_cells` takes the caller's freeze
/// answer).
#[allow(clippy::too_many_arguments)]
pub fn horizon_configured_feature_cells_in_with_effects(
    json: &str,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    height: Option<&dyn Fn(i32, i32) -> i32>,
    min_y: i32, max_y: i32, sea_level: i32, world_seed: i64,
) -> Result<(HorizonFeatureOutcome,
             HorizonFeatureSideEffects), String> {
    horizon_configured_feature_cells_in_effects_freeze(
        json, origin, rng, block, height,
        min_y, max_y, sea_level, world_seed, false,
        false)
}

/// Owner-only configured dispatch for
/// `live48::block_pile`: identical to
/// `horizon_configured_feature_cells_in` except the
/// block-pile single-owner rejection is lifted
/// for the root/top-level pile of this call only
/// (a nested pile still rejects), because
/// live48's pile body is
/// Horizon's BlockPile arm run through this
/// dispatcher (reader remap, ceiling clip and hay
/// axis restamp live in live48 around this entry).
/// `pub(crate)`: no generic/datapack caller may use
/// it — snow/melon/hay piles enter only through
/// live48's presets/gated entry. Every other guard
/// still applies (bounds, origin, placement graph,
/// block_blob rejection, spawner/loot discard).
/// Wired: live48/block_pile.rs
/// `horizon_block_pile_cells_in` calls this entry
/// (import + call on disk); the generic `_in`
/// entry rejects its pile JSON, naming
/// `live48::block_pile` as sole owner.
#[allow(clippy::too_many_arguments)]
pub(crate) fn horizon_configured_feature_cells_in_pile_owner(
    json: &str,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    height: Option<&dyn Fn(i32, i32) -> i32>,
    min_y: i32, max_y: i32, sea_level: i32, world_seed: i64,
) -> Result<HorizonFeatureOutcome, String> {
    let (outcome, effects) =
        horizon_configured_feature_cells_in_effects_freeze(
            json, origin, rng, block, height,
            min_y, max_y, sea_level, world_seed, false,
            true)?;
    effects.reject_discarded_spawner_loot(
        "horizon_configured_feature_cells_in_pile_owner")?;
    Ok(outcome)
}

/// Internal freeze-aware configured dispatch (lake
/// preset). The adapter world is always wrapped in
/// `live48::cave::CaveSideEffectWorld` and placed via
/// `place_with_cave_side_effects`, so spawner/loot
/// hooks are recorded (never the trait defaults:
/// dropped mob / `Err(Unavailable)` loot abort) and an
/// `Err` placement rolls its cave effects back with
/// the discarded overlay.
#[allow(clippy::too_many_arguments)]
fn horizon_configured_feature_cells_in_effects_freeze(
    json: &str,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    height: Option<&dyn Fn(i32, i32) -> i32>,
    min_y: i32, max_y: i32, sea_level: i32, world_seed: i64,
    should_freeze: bool,
    block_pile_owner: bool,
) -> Result<(HorizonFeatureOutcome,
             HorizonFeatureSideEffects), String> {
    validate_dimension_bounds(min_y, max_y)?;
    validate_feature_origin(origin)?;
    // Glowstone-cluster arm (nether lane 2): Horizon
    // has no `glowstone_blob` dispatcher arm, so a
    // top-level one rewrites to its
    // `random_neighbor_spread` body here, with
    // vanilla's empty-above-origin guard checked
    // first — rejection places nothing and consumes
    // no RNG, as in vanilla.
    let json = match glowstone_blob_configured_arm(json) {
        Some(Ok(())) => {
            if !glowstone_above_empty(block, origin) {
                return Ok((
                    HorizonFeatureOutcome::default(),
                    HorizonFeatureSideEffects::default()));
            }
            horizon_glowstone_cluster_feature_json()
        }
        Some(Err(error)) => return Err(error),
        None => json,
    };
    reject_pile_blob_json(json, block_pile_owner)?;
    let feature = veg_feature(json)?;
    validate_feature_graph(&feature,
                           block_pile_owner)?;
    let palette = veg_palette();
    let blocks = veg_feature_blocks(&palette);
    let mut world = crate::live48::cave::
        CaveSideEffectWorld::new(HorizonVegWorld {
            palette, block, height,
            overlay: HashMap::new(), writes: Vec::new(),
            effects: HorizonFeatureSideEffects::default(),
            min_y, max_y, sea_level, world_seed,
            world_rng: (world_seed as u64)
                ^ 0x9E37_79B9_7F4A_7C15,
            should_freeze,
        });
    let placed = crate::live48::cave::
        place_with_cave_side_effects(
            &feature, &mut world, rng,
            [origin.0, origin.1, origin.2], blocks)
        .map_err(|e| e.to_string())?;
    let (inner, cave) = world.into_parts();
    let (outcome, mut effects) =
        inner.outcome_with_effects(placed);
    effects.absorb_cave_side_effects(cave);
    Ok((outcome, effects))
}

/// Overworld-bounds configured feature with side
/// effects — the simple_block `schedule_tick` path
/// (live48 simple_block step 5): a placed chain's
/// per-attempt origins are not recoverable from the
/// outcome alone, these recorded ticks are.
pub fn horizon_configured_feature_cells_with_effects(
    json: &str,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<(HorizonFeatureOutcome,
             HorizonFeatureSideEffects), String> {
    horizon_configured_feature_cells_in_with_effects(
        json, origin, rng, &block, None,
        MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
}

/// Run one placed feature (datapack JSON:
/// `{"feature": {...}, "placement": [...]}`) through
/// Horizon's dispatcher + `FeaturePlacer` modifier chain.
/// Heightmap/biome modifiers resolve against `block`
/// (biome modifiers fail with Horizon's error — biome
/// selection stays the caller's, as with carvers).
/// A top-level `minecraft:glowstone_blob` feature is
/// the glowstone-cluster arm (rewrite + empty-above
/// guard filter, see `glowstone_blob_placed_arm`);
/// nested `glowstone_blob` errors instead of placing
/// guardless.
pub fn horizon_placed_feature_cells(
    json: &str,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    // Plain entry discards recorded ticks/marks;
    // spawner/loot error instead of dropping (see
    // `reject_discarded_spawner_loot`).
    let (outcome, effects) =
        horizon_placed_feature_cells_with_effects(
            json, origin, rng, block)?;
    effects.reject_discarded_spawner_loot(
        "horizon_placed_feature_cells")?;
    Ok(outcome)
}

/// Placed feature plus recorded side effects. This
/// is the entry a `schedule_tick` simple_block
/// placed chain must use: each successful attempt's
/// tick (origin + delay 1) is recorded by Horizon
/// itself, so no tick is reconstructed from cells.
/// Overworld bounds/sea level, seed 0 — nether/end
/// placed chains use the `_in` entry below, exactly
/// as configured chains do.
pub fn horizon_placed_feature_cells_with_effects(
    json: &str,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<(HorizonFeatureOutcome,
             HorizonFeatureSideEffects), String> {
    horizon_placed_feature_cells_in_with_effects(
        json, origin, rng, &block, None,
        MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
}

/// Placed feature with explicit dimension bounds,
/// sea level and world seed, discarding side
/// effects. Caller-ready, NOT live: zero external
/// callers (preset audit 2026-12-16; the configured
/// twin is live via dimensions/live48, this placed
/// twin had no dimension form, so a nether/end
/// placed chain — glowstone_blob, huge_fungus,
/// chorus — could only run with overworld bounds,
/// sea level and seed 0). Inverted/extreme/overspan
/// bounds and an origin within 4096 of an i32
/// extreme error before any RNG draw.
#[allow(clippy::too_many_arguments)]
pub fn horizon_placed_feature_cells_in(
    json: &str,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    height: Option<&dyn Fn(i32, i32) -> i32>,
    min_y: i32, max_y: i32, sea_level: i32, world_seed: i64,
) -> Result<HorizonFeatureOutcome, String> {
    let (outcome, effects) =
        horizon_placed_feature_cells_in_with_effects(
            json, origin, rng, block, height,
            min_y, max_y, sea_level, world_seed)?;
    effects.reject_discarded_spawner_loot(
        "horizon_placed_feature_cells_in")?;
    Ok(outcome)
}

/// [`horizon_placed_feature_cells_in`] plus the
/// side effects Horizon requested, in call order.
/// The glowstone-cluster arm and the cave
/// spawner/loot recording apply exactly as in the
/// overworld entry; only the adapter's dimension
/// bounds/sea level/seed (heightmap scan,
/// generation-depth, lake freeze, geode noise,
/// world-random stream) move to the caller's
/// dimension. On execution error nothing is
/// returned, effects included.
#[allow(clippy::too_many_arguments)]
pub fn horizon_placed_feature_cells_in_with_effects(
    json: &str,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    height: Option<&dyn Fn(i32, i32) -> i32>,
    min_y: i32, max_y: i32, sea_level: i32, world_seed: i64,
) -> Result<(HorizonFeatureOutcome,
             HorizonFeatureSideEffects), String> {
    validate_dimension_bounds(min_y, max_y)?;
    validate_feature_origin(origin)?;
    // Glowstone-cluster arm, placed form (see
    // `glowstone_blob_placed_arm`).
    let rewritten;
    let json = match glowstone_blob_placed_arm(json) {
        Some(Ok(arm)) => {
            rewritten = arm;
            rewritten.as_str()
        }
        Some(Err(error)) => return Err(error),
        None => json,
    };
    reject_pile_blob_json(json, false)?;
    let feature = veg_placed_feature(json)?;
    validate_placed_feature_graph(&feature)?;
    let palette = veg_palette();
    let blocks = veg_feature_blocks(&palette);
    // Same recording wrapper as the configured entry:
    // a placed monster_room/lake/geode chain records
    // spawner/loot instead of dropping/erroring them.
    // Fresh world per call, so an `Err` placement's
    // effects are discarded with it, never returned.
    let mut world = crate::live48::cave::
        CaveSideEffectWorld::new(HorizonVegWorld {
            palette, block, height,
            overlay: HashMap::new(), writes: Vec::new(),
            effects: HorizonFeatureSideEffects::default(),
            min_y, max_y, sea_level, world_seed,
            world_rng: (world_seed as u64)
                ^ 0x9E37_79B9_7F4A_7C15,
            should_freeze: false,
        });
    let placed = feature.place(
        &mut world, rng, [origin.0, origin.1, origin.2],
        blocks).map_err(|e| e.to_string())?;
    let (inner, cave) = world.into_parts();
    let (outcome, mut effects) =
        inner.outcome_with_effects(placed);
    effects.absorb_cave_side_effects(cave);
    Ok((outcome, effects))
}


// ---------------------------------------------------------------------------
// Cave trio presets: lake / monster room / amethyst
// geode through Horizon's dispatcher (the vendored
// `worldgen::cave` features are `pub(crate)`; the
// configured-feature dispatcher is the only route in).
// Every preset returns cells AND side effects: stamp
// both, or a dungeon loses its spawner mob / chest
// loot. Attempt counts, y ranges and biome gates stay
// the caller's (worldgen), exactly as with the other
// presets. LIVE: worldgen place_cave_trio_attempts
// calls all three (module ledger).
// ---------------------------------------------------------------------------

/// Configured-feature JSON for a vanilla lake
/// (`lake_lava` / water lake): fluid + stone barrier,
/// predicates keep the feature off
/// `features_cannot_replace` (bedrock/spawner/chest)
/// for placement, air/fluid replacement and barrier
/// replacement alike — Horizon's edge/solid/liquid
/// checks do the rest. `None` for a fluid other than
/// `"water"` / `"lava"` (validated before any RNG
/// draw; never interpolated unchecked).
pub fn horizon_lake_feature_json(fluid: &str)
    -> Option<String>
{
    if !matches!(fluid, "water" | "lava") {
        return None;
    }
    let keep = "{\"type\":\"minecraft:not\",\"predicate\":\
        {\"type\":\"minecraft:matching_block_tag\",\
         \"tag\":\"minecraft:features_cannot_replace\"}}";
    Some(format!(
        "{{\"type\":\"minecraft:lake\",\
          \"fluid\":{{\"type\":\"minecraft:simple\",\
           \"state\":{{\"id\":\"minecraft:{fluid}\"}}}} ,\
          \"barrier\":{{\"type\":\"minecraft:simple\",\
           \"state\":{{\"id\":\"minecraft:stone\"}}}},\
          \"can_place_feature\":{keep},\
          \"can_replace_with_air_or_fluid\":{keep},\
          \"can_replace_with_barrier\":{keep}}}"))
}

/// Place a vanilla lake at `origin` (Horizon offsets
/// the 16x8x16 volume by (-8,-4,-8); fluid surface is
/// `origin.1`). `should_freeze` is the caller's biome
/// answer for water-surface ice (ignored for lava,
/// as in Horizon). Recorded block ticks (cave-air
/// above the fluid) and postprocessing marks come
/// back in the effects; spawners/loot are always
/// empty for a lake. Invalid fluid errors before any
/// RNG draw. LIVE via worldgen cave trio (ledger).
pub fn horizon_lake_cells(
    fluid: &str,
    origin: (i32, i32, i32),
    should_freeze: bool,
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<(HorizonFeatureOutcome,
             HorizonFeatureSideEffects), String> {
    let json = horizon_lake_feature_json(fluid)
        .ok_or_else(|| format!(
            "lake fluid must be water or lava, got {fluid:?}"))?;
    horizon_configured_feature_cells_in_effects_freeze(
        &json, origin, rng, &block, None,
        MIN_Y, MIN_Y + 383, SEA_LEVEL, 0, should_freeze,
        false)
}

/// Place a vanilla monster room (dungeon) at
/// `origin` (spawner cell) through Horizon's
/// `MonsterRoomFeature`: cobble/mossy shell, cave-air
/// interior, up to two loot chests, spawner mob draw
/// (skeleton/zombie/zombie/spider). The effects carry
/// the spawner assignment at `origin` and one loot
/// assignment (`minecraft:chests/simple_dungeon` +
/// drawn seed) per placed chest — stamp cells and
/// effects together; the plain configured entry
/// discards the assignments. A room whose floor/
/// ceiling/hole checks fail returns `placed: false`
/// with no cells and no effects. LIVE via worldgen
/// cave trio (module ledger).
pub fn horizon_monster_room_cells(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<(HorizonFeatureOutcome,
             HorizonFeatureSideEffects), String> {
    horizon_configured_feature_cells_with_effects(
        "{\"type\":\"minecraft:monster_room\"}",
        origin, rng, block)
}

/// Configured-feature JSON for the vanilla amethyst
/// geode: air filling, amethyst inner layer with
/// budding-amethyst alternate (0.083, placements
/// require the alternate), calcite middle, smooth
/// basalt outer, bud/cluster inner placements, crack
/// 0.95 / base 2.0 / offset 2, potential placements
/// 0.35, layers 1.7/2.2/3.2/4.2, outer-wall 4..=6,
/// distribution points 3..=4, point offset 1..=2,
/// gen offset -16..=16, noise 0.05, invalid threshold
/// 1, `features_cannot_replace` cannot-replace and
/// `geode_invalid_blocks` invalid sets. (Bedrock's
/// geode feature file carries the same blocks/chances
/// with wider Bedrock ranges; Horizon's dispatcher
/// is Java-shaped, so the Java values drive it —
/// BDS-diff owed before claiming Bedrock parity.)
pub fn horizon_amethyst_geode_feature_json() -> String {
    let provider = |name: &str| format!(
        "{{\"type\":\"minecraft:simple\",\"state\":\
          {{\"id\":\"minecraft:{name}\"}}}}");
    format!(
        "{{\"type\":\"minecraft:geode\",\"blocks\":{{\
          \"filling_provider\":{},\
          \"inner_layer_provider\":{},\
          \"alternate_inner_layer_provider\":{},\
          \"middle_layer_provider\":{},\
          \"outer_layer_provider\":{},\
          \"inner_placements\":[\
           {{\"id\":\"minecraft:small_amethyst_bud\"}},\
           {{\"id\":\"minecraft:medium_amethyst_bud\"}},\
           {{\"id\":\"minecraft:large_amethyst_bud\"}},\
           {{\"id\":\"minecraft:amethyst_cluster\"}}],\
          \"cannot_replace\":\
           \"#minecraft:features_cannot_replace\",\
          \"invalid_blocks\":\
           \"#minecraft:geode_invalid_blocks\"}},\
         \"layers\":{{\"filling\":1.7,\"inner_layer\":2.2,\
          \"middle_layer\":3.2,\"outer_layer\":4.2}},\
         \"crack\":{{\"generate_crack_chance\":0.95,\
          \"base_crack_size\":2.0,\"crack_point_offset\":2}},\
         \"use_potential_placements_chance\":0.35,\
         \"use_alternate_layer0_chance\":0.083,\
         \"placements_require_layer0_alternate\":true,\
         \"outer_wall_distance\":{{\"type\":\
          \"minecraft:uniform\",\"min_inclusive\":4,\
          \"max_inclusive\":6}},\
         \"distribution_points\":{{\"type\":\
          \"minecraft:uniform\",\"min_inclusive\":3,\
          \"max_inclusive\":4}},\
         \"point_offset\":{{\"type\":\"minecraft:uniform\",\
          \"min_inclusive\":1,\"max_inclusive\":2}},\
         \"min_gen_offset\":-16,\"max_gen_offset\":16,\
         \"noise_multiplier\":0.05,\
         \"invalid_blocks_threshold\":1}}",
        provider("air"), provider("amethyst_block"),
        provider("budding_amethyst"), provider("calcite"),
        provider("smooth_basalt"))
}

/// Place a vanilla amethyst geode at `origin`
/// through Horizon's `GeodeFeature`. `world_seed`
/// feeds Horizon's geode noise (it reads the world
/// seed, not the feature stream), so callers must
/// pass the real seed — seed 0 geodes would repeat
/// one noise field everywhere. Fluid ticks beside a
/// crack come back in the effects; spawners/loot are
/// always empty. LIVE via worldgen cave trio (ledger).
pub fn horizon_amethyst_geode_cells(
    origin: (i32, i32, i32),
    world_seed: i64,
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<(HorizonFeatureOutcome,
             HorizonFeatureSideEffects), String> {
    horizon_configured_feature_cells_in_with_effects(
        &horizon_amethyst_geode_feature_json(),
        origin, rng, &block, None,
        MIN_Y, MIN_Y + 383, SEA_LEVEL, world_seed)
}

// ---------------------------------------------------------------------------
// Glowstone cluster preset (nether lane 2): one vanilla
// cluster attempt through the dispatcher arm above.
// LIVE: dimensions stamp_nether_glowstone_cluster
// calls the `_in` entry (module ledger); density/BDS
// diff at that swap remains owed, not vanilla-claimed.
// ---------------------------------------------------------------------------

/// One vanilla glowstone cluster attempt at `origin`
/// in a dimension with build bounds `min_y..=max_y`
/// (nether callers pass nether bounds, not the
/// overworld's), placed by Horizon's
/// `random_neighbor_spread` via the
/// `glowstone_blob` dispatcher arm: guard
/// empty-above-origin (rejection = `placed: false`,
/// no cells, no RNG drawn), seed glowstone at
/// `origin`, then 1500 spread attempts over
/// origin ±7 x/z and origin.y-11..=origin.y, into air
/// only, each accepted cell touching exactly one
/// glowstone (Horizon's rule; pre-existing glowstone
/// from `block` counts as a neighbour). Horizon sets
/// the origin unconditionally once the guard passes,
/// as vanilla does — `origin` must be the air seed
/// cell the caller wants, with air above it, not the
/// ceiling cell itself. `block` must answer real
/// terrain + already-stamped overlay over
/// origin ±8 x/z and origin.y-12..=origin.y+1 (spread
/// cells plus their neighbour/guard reads); a snapshot
/// reading air outside a smaller box grows the cluster
/// through walls the real terrain would block. Stamp
/// `final_cells()` as `minecraft:glowstone`.
/// Attempt contract: ONE cluster at the caller's
/// origin on the caller's stream — attempt count,
/// height range, rarity and biome gate stay the
/// caller's (dimensions); no placed-feature density
/// is owned or invented here, and swapping the local
/// loop for this moves glowstone density, so BDS diff
/// is owed at the swap. Inverted/extreme/overspan
/// bounds and an origin within 4096 of an i32
/// extreme error before any RNG draw.
pub fn horizon_glowstone_cluster_cells_in(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
    min_y: i32, max_y: i32,
) -> Result<HorizonFeatureOutcome, String> {
    // Sea level / world seed are unused by this
    // feature; `min_y` keeps a nether caller off the
    // overworld sea datum.
    horizon_configured_feature_cells_in(
        "{\"type\":\"minecraft:glowstone_blob\"}",
        origin, rng, &block, None,
        min_y, max_y, min_y, 0)
}

/// [`horizon_glowstone_cluster_cells_in`] with
/// overworld bounds. Nether callers must use the
/// `_in` entry with nether bounds.
pub fn horizon_glowstone_cluster_cells(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    horizon_glowstone_cluster_cells_in(
        origin, rng, block, MIN_Y, MIN_Y + 383)
}

fn veg_int_provider(range: (i32, i32)) -> String {
    if range.0 == range.1 {
        range.0.to_string()
    } else {
        format!("{{\"type\":\"minecraft:uniform\",\
                 \"min_inclusive\":{},\"max_inclusive\":{}}}",
                range.0, range.1)
    }
}

/// Short block name safe to interpolate into configured-
/// feature JSON (no quotes/braces/namespace injection).
fn veg_valid_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|b| {
        b.is_ascii_lowercase() || b.is_ascii_digit()
            || matches!(b, b'_' | b'/')
    })
}

fn veg_simple_provider(name: &str) -> String {
    format!("{{\"type\":\"minecraft:simple\",\"state\":\
             {{\"id\":\"minecraft:{name}\"}}}}")
}

/// Configured-feature JSON for a vanilla tree kind (the
/// species/variant names worldgen's tree table uses:
/// oak, oak_fancy, oak_beehive, oak_swamp, birch,
/// birch_beehive, birch_tall, spruce, pine, spruce_big,
/// pine_big, jungle, jungle_big, jungle_bush, acacia,
/// dark_oak, pale_oak, cherry, mangrove, mangrove_tall,
/// azalea). `None` for an unknown kind. Trunk/foliage/
/// size/below-trunk values mirror worldgen's vanilla
/// table; see the section doc for decorator caveats.
pub fn horizon_tree_feature_json(kind: &str)
    -> Option<String>
{
    // (log, leaves, trunk, base, rand_a, rand_b, foliage,
    //  radius, offset, height, attempts, decorators,
    //  below, size) — worldgen::tree_config values.
    type Row = (&'static str, &'static str, &'static str,
                i32, i32, i32, &'static str, (i32, i32),
                (i32, i32), (i32, i32), i32, String,
                &'static str, (i32, i32, i32, i32));
    let beehive = |p: &str| format!(
        "{{\"type\":\"minecraft:beehive\",\
          \"probability\":{p}}}");
    let (log, leaves, trunk, base, rand_a, rand_b, foliage,
         radius, offset, height, attempts, decorators,
         below, size): Row = match kind {
        "oak" => ("oak_log", "oak_leaves", "straight",
                  4, 2, 0, "blob", (2, 2), (0, 0), (3, 3), 0,
                  beehive("0.002"), "dirt", (1, 0, 1, 4)),
        "oak_fancy" => ("oak_log", "oak_leaves", "fancy",
                  3, 11, 0, "fancy", (2, 2), (4, 4), (4, 4),
                  0, String::new(), "dirt", (1, 0, 2, 4)),
        "oak_beehive" => ("oak_log", "oak_leaves",
                  "straight", 4, 2, 0, "blob", (2, 2),
                  (0, 0), (3, 3), 0, beehive("0.05"),
                  "dirt", (1, 0, 1, 4)),
        "oak_swamp" => ("oak_log", "oak_leaves",
                  "straight", 5, 3, 0, "blob", (3, 3),
                  (0, 0), (3, 3), 0,
                  String::from("{\"type\":\"minecraft:leave_vine\",\
                    \"probability\":0.25}"),
                  "dirt", (1, 0, 1, 4)),
        "birch" => ("birch_log", "birch_leaves",
                  "straight", 5, 2, 0, "blob", (2, 2),
                  (0, 0), (3, 3), 0, beehive("0.002"),
                  "dirt", (1, 0, 1, 4)),
        "birch_beehive" => ("birch_log", "birch_leaves",
                  "straight", 5, 2, 0, "blob", (2, 2),
                  (0, 0), (3, 3), 0, beehive("0.05"),
                  "dirt", (1, 0, 1, 4)),
        "birch_tall" => ("birch_log", "birch_leaves",
                  "straight", 5, 2, 6, "blob", (2, 2),
                  (0, 0), (3, 3), 0, beehive("0.002"),
                  "dirt", (1, 0, 1, 4)),
        "spruce" => ("spruce_log", "spruce_leaves",
                  "straight", 5, 2, 1, "spruce", (2, 3),
                  (0, 2), (1, 2), 0, String::new(), "dirt",
                  (2, 0, 1, 4)),
        "pine" => ("spruce_log", "spruce_leaves",
                  "straight", 6, 4, 0, "pine", (1, 1),
                  (0, 0), (3, 4), 0, String::new(), "dirt",
                  (1, 0, 1, 4)),
        "spruce_big" | "pine_big" => (
                  "spruce_log", "spruce_leaves", "giant",
                  13, 2, 14, "mega_pine", (0, 0), (0, 0),
                  if kind == "spruce_big" { (13, 17) }
                  else { (3, 7) },
                  0,
                  String::from("{\"type\":\"minecraft:alter_ground\",\
                    \"provider\":{\"type\":\
                    \"minecraft:rule_based\",\"rules\":[{\
                    \"if_true\":{\"type\":\
                    \"minecraft:matching_blocks\",\"blocks\":\
                    [\"minecraft:grass_block\",\
                     \"minecraft:dirt\",\"minecraft:podzol\",\
                     \"minecraft:coarse_dirt\",\
                     \"minecraft:mycelium\",\
                     \"minecraft:moss_block\"]},\"then\":\
                    {\"type\":\"minecraft:weighted\",\
                    \"entries\":[{\"data\":{\"id\":\
                    \"minecraft:podzol\"},\"weight\":1},\
                    {\"data\":{\"id\":\
                    \"minecraft:coarse_dirt\"},\
                    \"weight\":1},{\"data\":{\"id\":\
                    \"minecraft:rooted_dirt\"},\
                    \"weight\":1}]}}]}}"),
                  // (worldgen alter-ground: soil tops ->
                  // podzol/coarse/rooted equal shares)
                  "podzol", (1, 0, 2, 6)),
        "jungle" => ("jungle_log", "jungle_leaves",
                  "straight", 4, 8, 0, "blob", (2, 2),
                  (0, 0), (3, 3), 0,
                  String::from("{\"type\":\"minecraft:cocoa\",\
                    \"probability\":0.2},\
                   {\"type\":\"minecraft:trunk_vine\"},\
                   {\"type\":\"minecraft:leave_vine\",\
                    \"probability\":0.25}"),
                  "dirt", (1, 0, 1, 4)),
        "jungle_big" => ("jungle_log", "jungle_leaves",
                  "mega_jungle", 10, 2, 19, "jungle",
                  (2, 2), (0, 0), (2, 2), 0,
                  String::from("{\"type\":\"minecraft:trunk_vine\"},\
                   {\"type\":\"minecraft:leave_vine\",\
                    \"probability\":0.25}"),
                  "dirt", (1, 0, 2, 6)),
        "jungle_bush" => ("jungle_log", "oak_leaves",
                  "straight", 1, 0, 0, "bush", (2, 2),
                  (1, 1), (2, 2), 0, String::new(), "dirt",
                  (1, 0, 1, 1)),
        "acacia" => ("acacia_log", "acacia_leaves",
                  "forking", 5, 2, 2, "acacia", (2, 2),
                  (0, 0), (0, 0), 0, String::new(), "dirt",
                  (1, 0, 1, 4)),
        "dark_oak" => ("dark_oak_log", "dark_oak_leaves",
                  "dark_oak", 6, 2, 1, "dark_oak", (0, 0),
                  (0, 0), (4, 4), 0, String::new(), "dirt",
                  (1, 0, 1, 6)),
        "pale_oak" => ("pale_oak_log", "pale_oak_leaves",
                  "dark_oak", 6, 2, 1, "dark_oak", (0, 0),
                  (0, 0), (4, 4), 0,
                  String::from("{\"type\":\"minecraft:pale_moss\",\
                    \"leaves_probability\":0.5,\
                    \"trunk_probability\":0.5,\
                    \"ground_probability\":0.5},\
                   {\"type\":\"minecraft:creaking_heart\",\
                    \"probability\":0.1}"),
                  "dirt", (1, 0, 1, 6)),
        "cherry" => ("cherry_log", "cherry_leaves",
                  "cherry", 7, 1, 0, "cherry", (4, 4),
                  (0, 0), (5, 5), 0,
                  format!("{},\
                    {{\"type\":\"minecraft:place_on_ground\",\
                     \"tries\":96,\"radius\":5,\"height\":1,\
                     \"block_state_provider\":\
                     {{\"type\":\"minecraft:weighted\",\
                      \"entries\":[{{\"data\":{{\"id\":\
                      \"minecraft:pink_petals\"}},\
                      \"weight\":1}}]}}}}",
                      beehive("0.05")),
                  "dirt", (1, 0, 1, 4)),
        "mangrove" | "mangrove_tall" => (
                  "mangrove_log", "mangrove_leaves",
                  "upwards_branching",
                  if kind == "mangrove" { 2 } else { 4 },
                  1, if kind == "mangrove" { 4 } else { 9 },
                  "random_spread", (3, 3), (0, 0), (2, 2),
                  70,
                  format!(
                    "{{\"type\":\"minecraft:leave_vine\",\
                      \"probability\":0.125}},\
                     {{\"type\":\
                      \"minecraft:attached_to_leaves\",\
                      \"probability\":0.14,\
                      \"exclusion_radius_xz\":1,\
                      \"exclusion_radius_y\":1,\
                      \"required_empty_blocks\":1,\
                      \"directions\":[\"down\"],\
                      \"block_provider\":\
                      {{\"type\":\"minecraft:weighted\",\
                       \"entries\":[{{\"data\":{{\"id\":\
                       \"minecraft:mangrove_propagule\",\
                       \"properties\":{{\"age\":\"4\",\
                       \"hanging\":\"true\"}}}},\
                       \"weight\":1}}]}}}},{}",
                    beehive("0.01")),
                  "dirt", (1, 0, 1, 4)),
        "azalea" => ("oak_log", "azalea_leaves",
                  "bending", 4, 2, 0, "random_spread",
                  (3, 3), (0, 0), (2, 2), 50, String::new(),
                  "rooted_dirt", (1, 0, 1, 4)),
        _ => return None,
    };
    let trunk_extra = match trunk {
        "bending" => ",\"min_height_for_leaves\":1,\
            \"bend_length\":{\"type\":\"minecraft:uniform\",\
            \"min_inclusive\":1,\"max_inclusive\":2}"
            .to_string(),
        "upwards_branching" => ",\"extra_branch_steps\":\
            {\"type\":\"minecraft:uniform\",\
            \"min_inclusive\":1,\"max_inclusive\":2},\
            \"place_branch_per_log_probability\":0.5,\
            \"extra_branch_length\":\
            {\"type\":\"minecraft:uniform\",\
            \"min_inclusive\":0,\"max_inclusive\":1},\
            \"can_grow_through\":\
            [\"minecraft:mangrove_leaves\",\
             \"minecraft:mangrove_propagule\"]"
            .to_string(),
        "cherry" => ",\"branch_count\":\
            {\"type\":\"minecraft:uniform\",\
            \"min_inclusive\":1,\"max_inclusive\":3},\
            \"branch_horizontal_length\":\
            {\"type\":\"minecraft:uniform\",\
            \"min_inclusive\":2,\"max_inclusive\":4},\
            \"branch_start_offset_from_top\":\
            {\"type\":\"minecraft:uniform\",\
            \"min_inclusive\":-4,\"max_inclusive\":-3},\
            \"branch_end_offset_from_top\":\
            {\"type\":\"minecraft:uniform\",\
            \"min_inclusive\":-1,\"max_inclusive\":0}"
            .to_string(),
        _ => String::new(),
    };
    let foliage_extra = match foliage {
        "blob" | "fancy" | "bush" | "jungle" => {
            format!(",\"height\":{}", height.0)
        }
        "spruce" => format!(",\"trunk_height\":{}",
                            veg_int_provider(height)),
        "pine" => format!(",\"height\":{}",
                          veg_int_provider(height)),
        "mega_pine" => format!(",\"crown_height\":{}",
                               veg_int_provider(height)),
        "random_spread" => format!(
            ",\"foliage_height\":{},\
             \"leaf_placement_attempts\":{attempts}",
            veg_int_provider(height)),
        "cherry" => format!(
            ",\"height\":{},\
             \"wide_bottom_layer_hole_chance\":0.25,\
             \"corner_hole_chance\":0.25,\
             \"hanging_leaves_chance\":0.16,\
             \"hanging_leaves_extension_chance\":0.25",
            veg_int_provider(height)),
        _ => String::new(),
    };
    let root_placer = if trunk == "upwards_branching" {
        ",\"root_placer\":{\"type\":\
         \"minecraft:mangrove_root_placer\",\
         \"trunk_offset_y\":{\"type\":\"minecraft:uniform\",\
         \"min_inclusive\":1,\"max_inclusive\":2},\
         \"root_provider\":{\"type\":\"minecraft:simple\",\
         \"state\":{\"id\":\"minecraft:mangrove_roots\"}},\
         \"above_root_placement\":{\
         \"above_root_provider\":{\"type\":\
         \"minecraft:simple\",\"state\":{\"id\":\
         \"minecraft:moss_carpet\"}},\
         \"above_root_placement_chance\":0.5},\
         \"mangrove_root_placement\":{\
         \"can_grow_through\":[\"minecraft:mangrove_roots\",\
         \"minecraft:moss_carpet\",\"minecraft:vine\",\
         \"minecraft:mangrove_propagule\",\
         \"minecraft:snow_layer\"],\
         \"muddy_roots_in\":[\"minecraft:mud\"],\
         \"muddy_roots_provider\":{\"type\":\
         \"minecraft:simple\",\"state\":{\"id\":\
         \"minecraft:muddy_mangrove_roots\"}},\
         \"max_root_width\":3,\"max_root_length\":15,\
         \"random_skew_chance\":0.2}}"
    } else {
        ""
    };
    // Pale-oak ground patch: Horizon's pale_moss decorator
    // reads the nested feature from this key.
    let ground_patch = if kind == "pale_oak" {
        ",\"horizon:pale_moss_patch\":{\"type\":\
         \"minecraft:vegetation_patch\",\"surface\":\"floor\",\
         \"depth\":{\"type\":\"minecraft:uniform\",\
         \"min_inclusive\":1,\"max_inclusive\":2},\
         \"extra_bottom_block_chance\":0.15,\
         \"vertical_range\":5,\"vegetation_chance\":0.8,\
         \"xz_radius\":{\"type\":\"minecraft:uniform\",\
         \"min_inclusive\":4,\"max_inclusive\":7},\
         \"extra_edge_column_chance\":0.3,\
         \"ground_state\":{\"type\":\"minecraft:simple\",\
         \"state\":{\"id\":\"minecraft:pale_moss_block\"}},\
         \"replaceable\":[\"minecraft:dirt\",
         \"minecraft:grass_block\",\"minecraft:stone\",
         \"minecraft:pale_moss_block\"],
         \"vegetation_feature\":{\"placement\":[],
         \"feature\":{\"type\":
         \"minecraft:simple_block\",\"to_place\":
         {\"type\":\"minecraft:weighted\",\"entries\":
         [{\"data\":{\"id\":
         \"minecraft:pale_moss_carpet\"},
         \"weight\":1}]}}}}"
    } else {
        ""
    };
    // Worldgen max-free-height: trunk-vine trees ignore
    // vines when clipping (jungle / mega jungle); every
    // other kind does not. Was hardcoded false.
    let ignore_vines = matches!(kind, "jungle" | "jungle_big");
    // Worldgen azalea body rolls ~30% flowering leaves
    // per tree; a weighted provider is the configured-
    // feature shape of that (7:3), simple azalea_leaves
    // silently dropped the flowering variant.
    let foliage_provider = if kind == "azalea" {
        String::from(
            "{\"type\":\"minecraft:weighted\",\"entries\":\
             [{\"data\":{\"id\":\"minecraft:azalea_leaves\"},\
               \"weight\":7},\
              {\"data\":{\"id\":\
               \"minecraft:flowering_azalea_leaves\"},\
               \"weight\":3}]}")
    } else {
        veg_simple_provider(leaves)
    };
    Some(format!(
        "{{\"type\":\"minecraft:tree\",\
         \"trunk_provider\":{},\
         \"trunk_placer\":{{\"type\":\
         \"minecraft:{trunk}_trunk_placer\",\
         \"base_height\":{base},\"height_rand_a\":{rand_a},\
         \"height_rand_b\":{rand_b}{trunk_extra}}},\
         \"foliage_provider\":{},\
         \"foliage_placer\":{{\"type\":\
         \"minecraft:{foliage}_foliage_placer\",\
         \"radius\":{},\"offset\":{}{foliage_extra}}},\
         \"minimum_size\":{{\"type\":\
         \"minecraft:two_layers_feature_size\",\
         \"limit\":{},\"lower_size\":{},\"upper_size\":{},\
         \"min_clipped_height\":{}}},\
         \"decorators\":[{decorators}],\
         \"ignore_vines\":{ignore_vines},\
         \"below_trunk_provider\":{{\"type\":\
         \"minecraft:rule_based\",\"rules\":[{{\"if_true\":\
         {{\"type\":\"minecraft:not\",\"predicate\":\
         {{\"type\":\"minecraft:matching_blocks\",\
         \"blocks\":[\"minecraft:{below}\",\
         \"minecraft:grass_block\",\"minecraft:dirt\"]}}}},\
         \"then\":{}}}]}}{root_placer}{ground_patch}}}",
        veg_simple_provider(log),
        foliage_provider,
        veg_int_provider(radius),
        veg_int_provider(offset),
        size.0, size.1, size.2, size.3,
        veg_simple_provider(below),
    ))
}

/// Place a vanilla tree kind with Horizon's own
/// `TreeFeature` (trunk/foliage placers, decorators,
/// leaf-distance update) at `origin` (trunk base).
/// `None` for an unknown kind. NOT live: zero external
/// callers (module ledger).
pub fn horizon_tree_cells(
    kind: &str,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Option<Result<HorizonFeatureOutcome, String>> {
    let json = horizon_tree_feature_json(kind)?;
    Some(horizon_configured_feature_cells(
        &json, origin, rng, block))
}

/// Configured-feature JSON for a fallen tree of `log`
/// (short name, e.g. "oak_log") with uniform log length
/// and caller decorator JSON (datapack decorator
/// objects, comma-joined; empty = none). `None` for
/// an invalid log name, a length outside Horizon's
/// decode bound 0..=16 (a longer length built JSON
/// that could only ever decode-error),
/// or decorator text that is not exactly a
/// comma-joined list of JSON objects — validated
/// before interpolation, never spliced unchecked
/// (preset audit 2026-12-16: this builder was the
/// one preset JSON entry interpolating caller text
/// raw, so a decorator string could close the array
/// and rewrite the configured feature).
pub fn horizon_fallen_tree_feature_json(
    log: &str,
    length: (i32, i32),
    stump_decorators: &str,
    log_decorators: &str,
) -> Option<String> {
    fn decorator_list(text: &str) -> bool {
        if text.trim().is_empty() {
            return true;
        }
        // Exactly the array this text will sit in:
        // every element must be a decorator object,
        // so nothing can break out of the list.
        serde_json::from_str::<serde_json::Value>(
            &format!("[{text}]"))
            .ok()
            .and_then(|value| {
                value.as_array().cloned()
            })
            .is_some_and(|items| {
                items.iter().all(|item| item.is_object())
            })
    }
    if !veg_valid_name(log) || length.0 < 0
        || length.1 > 16 || length.0 > length.1
        || !decorator_list(stump_decorators)
        || !decorator_list(log_decorators)
    {
        return None;
    }
    Some(format!(
        "{{\"type\":\"minecraft:fallen_tree\",\
         \"trunk_provider\":{},\"log_length\":{},\
         \"stump_decorators\":[{stump_decorators}],\
         \"log_decorators\":[{log_decorators}]}}",
        veg_simple_provider(log),
        veg_int_provider(length),
    ))
}

/// Place a fallen tree with Horizon's own
/// `FallenTreeFeature` (stump, gap, ground-drop, sturdy
/// run, axis logs) at `origin`. NOT live: zero external
/// callers; worldgen's live fallen tree is the adapted
/// `fallen_tree_cells_sampled` (module ledger).
pub fn horizon_fallen_tree_cells(
    log: &str,
    length: (i32, i32),
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    let Some(json) = horizon_fallen_tree_feature_json(
        log, length, "", "") else {
        return Err(format!(
            "invalid fallen tree log/length {log:?} {length:?}"));
    };
    horizon_configured_feature_cells(&json, origin, rng, block)
}

/// Moss / pale-moss vegetation patch, placed by
/// `crate::live48::vegetation::horizon_moss_patch_cells`
/// (Horizon `VegetationPatchFeature`; `waterlogged`
/// selects the waterlogged variant). The local JSON
/// duplicate that lived here was deleted in the same
/// change; numbers/provenance are live48 vegetation's
/// (best-known vanilla, not datapack-verified).
/// Attempt contract: ONE patch attempt at the
/// caller's `origin` on the caller's stream — this
/// entry owns no attempt count, density, rarity,
/// biome gate or origin choice, and none is invented
/// here. The caller (worldgen lush-cave/pale-garden
/// decoration, module header blocker) must supply
/// attempts from a datapack/BDS-checked placed
/// feature, snapshot terrain, and stamping. This
/// plain floor form has zero external callers; the
/// live path is `decoration_moss_patch_attempts` ->
/// `horizon_moss_patch_cells_on` (module ledger).
pub fn horizon_moss_patch_cells(
    pale: bool,
    waterlogged: bool,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    horizon_moss_patch_cells_on(
        pale, waterlogged, PatchSurface::Floor,
        origin, rng, block)
}

/// Which cave surface a moss patch grows from,
/// re-exported so the worldgen cave caller names one
/// type (live48 vegetation's).
pub use crate::live48::vegetation::PatchSurface;

/// Moss / pale-moss patch on an explicit `surface`:
/// `Floor` is `horizon_moss_patch_cells`; `Ceiling`
/// is the lush-cave ceiling moss (ground converted
/// above the origin air cell) through live48's
/// `moss_patch_config` with only `surface` overridden
/// — same Horizon `VegetationPatchFeature`, same
/// numbers, no second preset. Ceiling vegetation
/// (carpet/grass/azalea) mostly fails survival
/// hanging under a ceiling in Horizon's body; the
/// ground conversion is the effect to stamp, do not
/// quote ceiling carpet. Production caller:
/// `decoration_moss_patch_attempts` below.
#[allow(clippy::too_many_arguments)]
pub fn horizon_moss_patch_cells_on(
    pale: bool,
    waterlogged: bool,
    surface: PatchSurface,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    let mut config =
        crate::live48::vegetation::moss_patch_config(
            pale, waterlogged);
    config.surface = surface;
    crate::live48::vegetation::
        horizon_vegetation_patch_cells(
            &config, origin, rng, block)
}

/// Huge mushroom, placed by
/// `crate::live48::vegetation::
/// horizon_huge_mushroom_cells` (Horizon
/// `HugeMushroomFeature` with the `can_place_on`
/// predicate the deleted local preset omitted, which
/// made every local call a decode error). Origin is
/// the first stem cell; ground is the cell below.
/// LIVE: worldgen decorate_giant_mushroom calls this
/// entry (module ledger).
pub fn horizon_huge_mushroom_cells(
    red: bool,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    crate::live48::vegetation::horizon_huge_mushroom_cells(
        red, origin, rng, block)
}

/// Coral tree (`claw` false) / coral claw, placed by
/// `crate::live48::vegetation::horizon_coral_cells`
/// (Horizon `CoralFeature` over weighted coral blocks,
/// water-gated). Origin must read as water; a dry
/// origin places nothing. No local preset existed to
/// delete. LIVE: worldgen decorate_vegetation
/// warm-ocean arm calls this entry (module ledger);
/// its gate/density stay local, BDS-unverified.
pub fn horizon_coral_cells(
    claw: bool,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    crate::live48::vegetation::horizon_coral_cells(
        claw, origin, rng, block)
}

/// Bamboo stalk + podzol patch, placed by
/// `crate::live48::bamboo::horizon_bamboo_place`
/// (direct vendored Horizon `BambooFeature::place`;
/// `podzol_probability` is the vanilla probability
/// field, value still owed a datapack check). The
/// local configured-feature JSON duplicate that lived
/// here was deleted in the same change. Origin is the
/// first air cell above the surface. Horizon's
/// WorldSurface first-air y per podzol-disc column is
/// the caller's explicit `surface_y` (option A:
/// worldgen scans it overlay-first per disc column —
/// the exact first-air y of its overlay-first reader,
/// water filling to sea level, so earlier attempts'
/// overlay stalks raise the disc surface and overlay
/// air carved into the top lowers it; the old scan
/// of `block` from the origin height is deleted, so
/// a sparse origin far above the surface no longer
/// scans per disc column here).
/// Returned cells carry live48's Bedrock name/states
/// VERBATIM (`minecraft:bamboo` with `age_bit` /
/// `bamboo_leaf_size` / `bamboo_stalk_thickness`,
/// `minecraft:podzol`), in Horizon's write order
/// (cap overwrites last, later wins), so worldgen's
/// `stamp_feature_cells` -> `put_states` stamps the
/// exact Bedrock runtime hash. The old round-trip
/// back to Java `age`/`leaves`/`stage` is deleted:
/// `registry::runtime_id` reads Bedrock keys only,
/// so Java keys fell through to the default state
/// and every stalk stamped thin/no_leaves. LIVE
/// caller: worldgen `decorate_bamboo` density-
/// contract loops (dense bamboo jungle + hills,
/// sparse jungle/sparse/hills; the deleted
/// `r < 0.22 && soil_ok` vegetation arm and the
/// plain-column site are gone, the hand loop in
/// worldgen is the sole attempt-loop owner).
/// Podzol probability comes from the live48
/// contract per arm (0.2 dense, 0.0 sparse);
/// density is datapack/BDS-unverified — not
/// claimed vanilla.
pub fn horizon_bamboo_cells(
    podzol_probability: f32,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
    surface_y: impl Fn(i32, i32) -> i32,
) -> Result<HorizonFeatureOutcome, String> {
    // This preset bypasses the dispatcher cores,
    // so it runs their origin-edge check itself
    // (preset audit 2026-12-16): Horizon's stalk/
    // podzol-disc walks do unchecked origin
    // arithmetic in x/z.
    validate_feature_origin(origin)?;
    let outcome = crate::live48::bamboo::horizon_bamboo_place(
        podzol_probability, origin, rng, &block, surface_y)?;
    // Bedrock cells verbatim (doc above): only the
    // state VALUES are re-spelled as &'static str for
    // HorizonPlacedCell; keys/values are live48's
    // Bedrock ones, never Java age/leaves/stage.
    // Unknown names/states drop rather than invent.
    let mut cells = Vec::with_capacity(outcome.cells.len());
    for cell in outcome.cells {
        if !matches!(cell.name,
                     "minecraft:bamboo" | "minecraft:podzol") {
            continue;
        }
        let mut properties = Vec::new();
        for (key, value) in &cell.bedrock_states {
            use crate::registry::StateValue;
            match (key.as_str(), value) {
                ("age_bit", StateValue::Int(0)) =>
                    properties.push(("age_bit", "0")),
                ("age_bit", StateValue::Int(_)) =>
                    properties.push(("age_bit", "1")),
                ("bamboo_leaf_size",
                 StateValue::Str(size)) =>
                    properties.push(("bamboo_leaf_size",
                        match size.as_str() {
                            "small_leaves" => "small_leaves",
                            "large_leaves" => "large_leaves",
                            _ => "no_leaves",
                        })),
                ("bamboo_stalk_thickness",
                 StateValue::Str(thickness)) =>
                    properties.push((
                        "bamboo_stalk_thickness",
                        if thickness == "thick" {
                            "thick"
                        } else {
                            "thin"
                        })),
                _ => {}
            }
        }
        cells.push(HorizonPlacedCell {
            pos: cell.pos, name: cell.name, properties,
        });
    }
    Ok(HorizonFeatureOutcome {
        placed: outcome.placed, cells,
    })
}

/// Bone-meal growth decision for a sapling-shaped
/// target. `Bamboo` carries the exact cells to stamp
/// (in order); `Tree` is the generic tree-sapling
/// growth the caller already owns; `None` is not a
/// valid target here, so the meal must not be spent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaplingBonemealGrowth {
    Bamboo(Vec<HorizonPlacedCell>),
    Tree,
    None,
}

/// Bone meal on a sapling: the explicit
/// `bamboo_sapling` arm comes FIRST, before the
/// generic `_sapling` arm. Captured by the generic
/// arm it was spent as a tree sapling and grew
/// nothing (no tree species matches bamboo); the
/// generic arm below therefore no longer handles
/// bamboo at all. Horizon keeps the kinds separate
/// the same way (`Kind::BambooSapling` vs
/// `Kind::Sapling` in horizon-world bonemeal.rs):
/// valid iff the sapling and the cell above are
/// inside build height and the cell above is air,
/// and growth writes one bamboo segment
/// above the sapling (`bamboo_sapling_grow`, small
/// leaves), leaving the sapling cell itself in
/// place. That write is produced by the live48
/// `sapling_bonemeal_dispatch` explicit arm
/// (`bamboo_sapling_bonemeal`); the former
/// stalk-helper feeding of the sapling as a
/// one-segment stalk is deleted, so the stalk
/// 1-2 roll cannot add a second segment here. Origin-edge gate is
/// the single owner `validate_feature_origin`
/// (`pub(crate)`; no local/worldgen mirror of the
/// 4096 margin in this arm): an extreme-axis pos
/// is `None` before probing above, so no stamped
/// cell can carry an i32-edge x/z to the caller.
/// `is_empty_at_y`
/// answers air for the growth cell in the sapling's
/// column; `build_height` is `(min_y,
/// max_y_exclusive)`. Invalid bamboo target (blocked
/// or out of build height) returns `None`: do not
/// spend. The generic arm applies the same
/// origin-edge and build-height bounds (and rejects
/// `potted_*_sapling`, which the suffix alone would
/// capture as a tree), so an invalid generic target
/// is likewise `None` and spends nothing; only an
/// in-bounds tree sapling returns `Tree`.
/// Caller wiring (block_tick/server bonemeal
/// arms) is the integrator's shared-caller lane;
/// this entry is the single owner of the
/// bamboo-vs-generic decision.
pub fn sapling_bonemeal_growth(
    name: &str,
    pos: (i32, i32, i32),
    build_height: (i32, i32),
    is_empty_at_y: impl FnMut(i32) -> bool,
) -> SaplingBonemealGrowth {
    use crate::live48::bamboo::{
        sapling_bonemeal_dispatch,
        SaplingBonemealDispatch,
    };
    use crate::registry::StateValue;
    // Origin-edge gate first, for every name: an
    // extreme-axis pos is `None` before any probe
    // above, so no stamped cell can carry an
    // i32-edge x/z to the caller.
    if validate_feature_origin(pos).is_err() {
        return SaplingBonemealGrowth::None;
    }
    // Name decision is live48's dispatch (explicit
    // bamboo arm before generic, exact spellings
    // only); the local `rsplit(':')` match and the
    // stalk-helper feeding of the sapling are
    // deleted -- one output owner.
    match sapling_bonemeal_dispatch(
        name, pos, build_height, is_empty_at_y)
    {
        SaplingBonemealDispatch::Bamboo(cell) => {
            let mut properties = Vec::new();
            for (key, value) in &cell.bedrock_states {
                match (key.as_str(), value) {
                    ("age_bit", StateValue::Int(0)) =>
                        properties.push(("age_bit", "0")),
                    ("age_bit", StateValue::Int(_)) =>
                        properties.push(("age_bit", "1")),
                    ("bamboo_leaf_size",
                     StateValue::Str(size)) =>
                        properties.push((
                            "bamboo_leaf_size",
                            match size.as_str() {
                                "small_leaves" =>
                                    "small_leaves",
                                "large_leaves" =>
                                    "large_leaves",
                                _ => "no_leaves",
                            })),
                    ("bamboo_stalk_thickness",
                     StateValue::Str(thickness)) =>
                        properties.push((
                            "bamboo_stalk_thickness",
                            if thickness == "thick" {
                                "thick"
                            } else {
                                "thin"
                            })),
                    _ => {}
                }
            }
            SaplingBonemealGrowth::Bamboo(vec![
                HorizonPlacedCell {
                    pos: cell.pos, name: cell.name,
                    properties,
                }])
        }
        // Generic tree saplings: the caller's gates
        // still apply -- potted forms (which the
        // suffix alone would capture) and targets
        // outside build height (incl. empty/inverted
        // bounds) are `None` and spend nothing; only
        // an in-bounds tree sapling returns `Tree`.
        SaplingBonemealDispatch::GenericSapling => {
            let short = name
                .strip_prefix("minecraft:")
                .unwrap_or(name);
            if short.starts_with("potted_")
                || pos.1 < build_height.0
                || pos.1 >= build_height.1
            {
                SaplingBonemealGrowth::None
            } else {
                SaplingBonemealGrowth::Tree
            }
        }
        SaplingBonemealDispatch::Invalid =>
            SaplingBonemealGrowth::None,
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod sapling_bonemeal_tests {
    use super::*;

    #[test]
    fn bamboo_sapling_not_shadowed_by_generic() {
        for name in ["bamboo_sapling",
                     "minecraft:bamboo_sapling"] {
            let out = sapling_bonemeal_growth(
                name, (8, 64, 8), (-64, 320), |_| true);
            let SaplingBonemealGrowth::Bamboo(cells) =
                out else {
                panic!("{name} must take bamboo arm");
            };
            // Exactly one segment above the sapling,
            // small leaves, thin, stage 0; the sapling
            // cell itself is not rewritten.
            assert_eq!(cells.len(), 1);
            assert_eq!(cells[0].pos, (8, 65, 8));
            assert_eq!(cells[0].name, "minecraft:bamboo");
            assert!(cells[0].properties.contains(
                &("bamboo_leaf_size", "small_leaves")));
            assert!(cells[0].properties.contains(
                &("bamboo_stalk_thickness", "thin")));
            assert!(cells[0].properties.contains(
                &("age_bit", "0")));
        }
        // Blocked above / out of build height: invalid
        // target, meal not spent.
        assert_eq!(sapling_bonemeal_growth(
            "bamboo_sapling", (8, 64, 8), (-64, 320),
            |_| false), SaplingBonemealGrowth::None);
        assert_eq!(sapling_bonemeal_growth(
            "bamboo_sapling", (8, 64, 8), (-64, 65),
            |_| true), SaplingBonemealGrowth::None);
        assert_eq!(sapling_bonemeal_growth(
            "minecraft:bamboo_sapling", (8, 64, 8),
            (-64, 320), |_| false),
            SaplingBonemealGrowth::None);
        // Sapling below min_y: growth cell (-64) is
        // inside, but the target is not -- invalid,
        // meal not spent, cell above never probed.
        let probes = std::cell::Cell::new(0);
        assert_eq!(sapling_bonemeal_growth(
            "bamboo_sapling", (8, -65, 8), (-64, 320),
            |_| { probes.set(probes.get() + 1); true }),
            SaplingBonemealGrowth::None);
        assert_eq!(probes.get(), 0);
        // Top boundary: growth at max-1 spends,
        // growth at max (exclusive) does not.
        let SaplingBonemealGrowth::Bamboo(cells) =
            sapling_bonemeal_growth(
                "bamboo_sapling", (8, 318, 8),
                (-64, 320), |_| true) else {
            panic!("growth at max-1 must spend");
        };
        assert_eq!(cells.len(), 1);
        assert_eq!(cells[0].pos, (8, 319, 8));
        assert_eq!(sapling_bonemeal_growth(
            "bamboo_sapling", (8, 319, 8), (-64, 320),
            |_| true), SaplingBonemealGrowth::None);
        // Origin-edge bounds pin (single owner
        // `validate_feature_origin`, 4096 margin):
        // inclusive at lo/hi on x and z, rejected
        // one past either edge with no probe above.
        let lo = i32::MIN + 4096;
        let hi = i32::MAX - 4096;
        for pos in [(lo, 64, 8), (hi, 64, 8),
                    (8, 64, lo), (8, 64, hi)] {
            let SaplingBonemealGrowth::Bamboo(cells) =
                sapling_bonemeal_growth(
                    "bamboo_sapling", pos, (-64, 320),
                    |_| true) else {
                panic!("edge-inclusive {pos:?} must spend");
            };
            assert_eq!(cells[0].pos,
                       (pos.0, 65, pos.2));
        }
        for pos in [(lo - 1, 64, 8), (hi + 1, 64, 8),
                    (8, 64, lo - 1), (8, 64, hi + 1),
                    (i32::MIN, 64, 8), (i32::MAX, 64, 8)] {
            let probes = std::cell::Cell::new(0);
            assert_eq!(sapling_bonemeal_growth(
                "bamboo_sapling", pos, (-64, 320),
                |_| { probes.set(probes.get() + 1);
                      true }),
                SaplingBonemealGrowth::None, "{pos:?}");
            assert_eq!(probes.get(), 0, "{pos:?}");
        }
        // Generic arm still owns real tree saplings.
        assert_eq!(sapling_bonemeal_growth(
            "minecraft:oak_sapling", (8, 64, 8),
            (-64, 320), |_| true),
            SaplingBonemealGrowth::Tree);
        assert_eq!(sapling_bonemeal_growth(
            "minecraft:stone", (8, 64, 8), (-64, 320),
            |_| true), SaplingBonemealGrowth::None);
        // Bottom boundary: sapling at min_y spends,
        // growth cell one above it.
        let SaplingBonemealGrowth::Bamboo(cells) =
            sapling_bonemeal_growth(
                "bamboo_sapling", (8, -64, 8),
                (-64, 320), |_| true) else {
            panic!("sapling at min_y must spend");
        };
        assert_eq!(cells[0].pos, (8, -63, 8));
        // Empty/inverted build height: invalid for
        // both arms, nothing spent, bamboo cell
        // above never probed.
        for bounds in [(64, 64), (65, 64), (320, -64)] {
            let probes = std::cell::Cell::new(0);
            assert_eq!(sapling_bonemeal_growth(
                "bamboo_sapling", (8, 64, 8), bounds,
                |_| { probes.set(probes.get() + 1);
                      true }),
                SaplingBonemealGrowth::None, "{bounds:?}");
            assert_eq!(probes.get(), 0, "{bounds:?}");
            assert_eq!(sapling_bonemeal_growth(
                "minecraft:oak_sapling", (8, 64, 8),
                bounds, |_| true),
                SaplingBonemealGrowth::None, "{bounds:?}");
        }
        // Generic arm bounds pin: in-bounds tree
        // sapling spends (min_y and max-1), below
        // min / at max / origin-edge / potted forms
        // are invalid and spend nothing. Potted
        // bamboo in particular must not be captured
        // by the generic suffix arm.
        for y in [-64, 319] {
            assert_eq!(sapling_bonemeal_growth(
                "minecraft:oak_sapling", (8, y, 8),
                (-64, 320), |_| true),
                SaplingBonemealGrowth::Tree, "y={y}");
        }
        for (name, pos) in [
            ("minecraft:oak_sapling", (8, -65, 8)),
            ("minecraft:oak_sapling", (8, 320, 8)),
            ("minecraft:oak_sapling", (lo - 1, 64, 8)),
            ("minecraft:oak_sapling", (8, 64, hi + 1)),
            ("potted_bamboo_sapling", (8, 64, 8)),
            ("minecraft:potted_bamboo_sapling",
             (8, 64, 8)),
            ("minecraft:potted_oak_sapling", (8, 64, 8)),
        ] {
            assert_eq!(sapling_bonemeal_growth(
                name, pos, (-64, 320), |_| true),
                SaplingBonemealGrowth::None,
                "{name} {pos:?}");
        }
        // Potted forms under empty/inverted generic
        // bounds: still `None` (meal not spent), and
        // the cell above is never probed.
        for name in ["potted_bamboo_sapling",
                     "minecraft:potted_bamboo_sapling",
                     "potted_oak_sapling",
                     "minecraft:potted_oak_sapling"] {
            for bounds in [(64, 64), (65, 64),
                           (320, -64)] {
                let probes = std::cell::Cell::new(0);
                assert_eq!(sapling_bonemeal_growth(
                    name, (8, 64, 8), bounds,
                    |_| { probes.set(probes.get() + 1);
                          true }),
                    SaplingBonemealGrowth::None,
                    "{name} {bounds:?}");
                assert_eq!(probes.get(), 0,
                           "{name} {bounds:?}");
            }
        }
        // Potted rejection is not bounds-dependent:
        // at positions where a generic sapling would
        // spend (build-height edges, origin-edge
        // inclusive, custom-bounds edges) every
        // potted form still returns `None`, and the
        // cell above is never probed.
        for name in ["potted_oak_sapling",
                     "minecraft:potted_oak_sapling",
                     "potted_spruce_sapling",
                     "minecraft:potted_cherry_sapling"] {
            for (pos, bounds) in [
                ((8, -64, 8), (-64, 320)),
                ((8, 319, 8), (-64, 320)),
                ((lo, 64, 8), (-64, 320)),
                ((hi, 64, 8), (-64, 320)),
                ((8, 64, lo), (-64, 320)),
                ((8, 64, hi), (-64, 320)),
                ((8, 0, 8), (0, 256)),
                ((8, 255, 8), (0, 256)),
            ] {
                let probes = std::cell::Cell::new(0);
                assert_eq!(sapling_bonemeal_growth(
                    name, pos, bounds,
                    |_| { probes.set(probes.get() + 1);
                          true }),
                    SaplingBonemealGrowth::None,
                    "{name} {pos:?} {bounds:?}");
                assert_eq!(probes.get(), 0,
                           "{name} {pos:?}");
            }
        }
        // Contrast: an unpotted generic sapling at
        // those custom-bounds edges does spend, so
        // the `None`s above are the potted gate,
        // not the bounds.
        for y in [0, 255] {
            assert_eq!(sapling_bonemeal_growth(
                "minecraft:oak_sapling", (8, y, 8),
                (0, 256), |_| true),
                SaplingBonemealGrowth::Tree, "y={y}");
        }
    }
}

/// Chorus plant (Horizon `ChorusPlantFeature`) in a
/// dimension with build bounds `min_y..=max_y` (End
/// callers pass End bounds, not the overworld's).
/// LIVE: dimensions `end_decorate` -> `chorus_tree`
/// calls this entry with End bounds 0..=255 (its
/// local minimal-registry chorus is deleted;
/// `veg_tags` binds `minecraft:supports_chorus_
/// plant` and `supports_chorus_flower`, so this
/// entry places on end stone; attempt count/gate,
/// overlay snapshot and Bedrock name collapse stay
/// that caller's). Origin is the root
/// cell above end stone; support and empty-
/// neighbour tests are Horizon's. Stamp
/// `final_cells()` collapsing `chorus_plant`
/// connection properties and `chorus_flower` age
/// to the single Bedrock blocks. Inverted/extreme/
/// overspan bounds and an origin within 4096 of
/// an i32 extreme error before any RNG draw.
pub fn horizon_chorus_cells_in(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
    min_y: i32, max_y: i32,
) -> Result<HorizonFeatureOutcome, String> {
    // Sea level / world seed are unused by this
    // feature; `min_y` keeps an End caller off the
    // overworld sea datum (glowstone `_in` shape).
    horizon_configured_feature_cells_in(
        "{\"type\":\"minecraft:chorus_plant\"}",
        origin, rng, &block, None,
        min_y, max_y, min_y, 0)
}

/// [`horizon_chorus_cells_in`] with overworld
/// bounds. End callers must use the `_in` entry
/// with End bounds.
pub fn horizon_chorus_cells(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    horizon_chorus_cells_in(
        origin, rng, block, MIN_Y, MIN_Y + 383)
}

/// Multiface growth (glow lichen / sculk vein) on the
/// given `can_be_placed_on` short block names, placed
/// by `crate::live48::vegetation::
/// horizon_multiface_cells` (Horizon
/// `MultifaceGrowthFeature`, search range 20, the
/// block's vanilla faces/spread: glow lichen
/// ceiling+wall at 0.5, sculk vein all faces at 1.0 —
/// live48 vegetation pass 6; this wrapper previously
/// forced all faces at 0.5, halving vein spread and
/// letting lichen grow on floors).
/// Empty/invalid names error before any RNG draw.
/// Attempt contract: ONE growth attempt at the
/// caller's `origin` on the caller's stream — no
/// attempt count, density, rarity or biome gate is
/// owned or invented here. Caller must supply
/// datapack/BDS-checked cave attempts (glow lichen /
/// sculk vein), snapshot terrain and stamping; no
/// local placement exists to delete. This plain
/// default-faces form has zero external callers; the
/// live path is `decoration_multiface_attempts` ->
/// `horizon_multiface_cells_faces` (module ledger).
pub fn horizon_multiface_cells(
    block_name: &str,
    can_be_placed_on: &[&str],
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    crate::live48::vegetation::horizon_multiface_cells(
        block_name, can_be_placed_on, origin, rng, block)
}

/// Multiface attachment faces, re-exported so the
/// worldgen cave caller names one type (live48
/// vegetation's; at least one face must be set).
pub use crate::live48::vegetation::MultifaceFaces;

/// Multiface growth restricted to `faces` (e.g.
/// wall-only glow lichen, floor-only sculk vein),
/// search range 20 and the block's vanilla spread
/// chance (`multiface_default_spread`: lichen 0.5,
/// vein 1.0 — hardcoded 0.5 here halved production
/// sculk-vein spread until 2026-12-16; golden re-pin
/// owed in worldgen). Faces stay the caller's: a
/// caller passing `MultifaceFaces::ALL` for glow
/// lichen still grows it on floors, where
/// `multiface_default_faces` is the vanilla set.
/// Invalid block (only
/// `glow_lichen` / `sculk_vein` are placeable on
/// this route), empty/duplicate `can_be_placed_on`
/// or an all-false face set error before any RNG
/// draw (live48 validation). Production caller:
/// `decoration_multiface_attempts` below.
#[allow(clippy::too_many_arguments)]
pub fn horizon_multiface_cells_faces(
    block_name: &str,
    can_be_placed_on: &[&str],
    faces: MultifaceFaces,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    crate::live48::vegetation::
        horizon_multiface_cells_with_faces(
            block_name, can_be_placed_on, 20,
            crate::live48::vegetation::
                multiface_default_spread(block_name),
            faces, origin, rng, block)
}

/// `minecraft:sculk_patch` parameters, named as in
/// the configured-feature JSON Horizon's
/// `SculkPatchFeature::decode` reads. Ranges are the
/// vendored decode bounds; out-of-range errors before
/// any RNG draw. No `Default`: the vanilla deep-dark
/// / ancient-city values are datapack data that does
/// not ship in this tree, so none is invented here —
/// the caller supplies datapack/BDS-checked numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SculkPatchParams {
    pub charge_count: i32,
    pub amount_per_charge: i32,
    pub spread_attempts: i32,
    pub growth_rounds: i32,
    pub spread_rounds: i32,
}

impl SculkPatchParams {
    fn validate(&self) -> Result<(), String> {
        for (name, value, lo, hi) in [
            ("charge_count", self.charge_count, 1, 32),
            ("amount_per_charge",
             self.amount_per_charge, 1, 500),
            ("spread_attempts", self.spread_attempts, 1, 64),
            ("growth_rounds", self.growth_rounds, 0, 8),
            ("spread_rounds", self.spread_rounds, 0, 8),
        ] {
            if !(lo..=hi).contains(&value) {
                return Err(format!(
                    "invalid sculk_patch {name} {value}"));
            }
        }
        Ok(())
    }
    fn json(&self) -> String {
        format!(
            "{{\"type\":\"minecraft:sculk_patch\",\
             \"charge_count\":{},\
             \"amount_per_charge\":{},\
             \"spread_attempts\":{},\
             \"growth_rounds\":{},\
             \"spread_rounds\":{}}}",
            self.charge_count, self.amount_per_charge,
            self.spread_attempts, self.growth_rounds,
            self.spread_rounds)
    }
}

/// One sculk patch (Horizon `SculkPatchFeature`: the
/// worldgen SculkSpreader — sculk conversion, vein
/// spread, sensor/shrieker growth with inhibitor
/// suppression) at `origin`, with recorded side
/// effects (vein writes mark postprocessing).
/// Origin must read as air/water beside a full block,
/// or as sculk/vein itself, or Horizon places
/// nothing. `block` must answer real terrain around
/// the origin (cursors walk up to 12 blocks away,
/// growth checks a 9x3x9 inhibitor box) — a snapshot
/// that reads air outside a small box will grow
/// sensors the real terrain would inhibit.
/// Attempt contract: ONE patch at the caller's
/// origin on the caller's stream; biome gate,
/// attempt count and `params` are the caller's.
/// LIVE: worldgen place_sculk_patch_attempts calls
/// this entry (module ledger); counts/density are
/// that caller's, BDS diff owed, not vanilla-claimed.
pub fn horizon_sculk_patch_cells_with_effects(
    params: SculkPatchParams,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<(HorizonFeatureOutcome,
             HorizonFeatureSideEffects), String> {
    params.validate()?;
    horizon_configured_feature_cells_with_effects(
        &params.json(), origin, rng, block)
}

/// [`horizon_sculk_patch_cells_with_effects`]
/// discarding side effects. Prefer the effects
/// entry: vein postprocessing marks are part of
/// vanilla placement, not decoration trivia.
pub fn horizon_sculk_patch_cells(
    params: SculkPatchParams,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    let (outcome, effects) =
        horizon_sculk_patch_cells_with_effects(
            params, origin, rng, block)?;
    effects.reject_discarded_spawner_loot(
        "horizon_sculk_patch_cells")?;
    Ok(outcome)
}

/// Disk preset kinds, re-exported so the worldgen disk
/// caller names one type (`DiskKind::attempts` /
/// `bedrock_name` are live48 disk's).
pub(crate) use crate::live48::disk::DiskKind;
/// Checked disk outcome+postprocessing bundle,
/// re-exported for the same caller: LIVE, worldgen
/// `stamp_disk_placement` stamps the gated bundles'
/// outcome and queues their marks bounds-filtered.
pub(crate) use crate::live48::disk::DiskPlacement;
/// Disk caller gates + overlay whitelists, re-exported
/// for the same caller: live48 disk's pinned forms
/// (dry-shore / mangrove column gates, overlay name
/// whitelists). These re-exports are NOT the production
/// path: worldgen's snapshot readers name
/// `crate::live48::disk::{underwater,mangrove}_*`
/// directly (same bodies, live there).
#[allow(unused_imports)]
pub(crate) use crate::live48::disk::{
    mangrove_column_gated, mangrove_origin_ok,
    mangrove_overlay_name, underwater_column_gated,
    underwater_overlay_name,
};
/// Tree stamp result, re-exported for the worldgen
/// tree caller (spacing reservation reads `placed`).
pub use crate::live48::tree::TreeStamp;

/// Vanilla `pile_melon` (jungle), placed by
/// `crate::live48::block_pile::horizon_melon_pile_cells`.
/// Cells are named `melon`; stamp as
/// `minecraft:melon_block`. LIVE caller: worldgen
/// `decorate_melon` (its own decoration-plan row,
/// BDS `jungle_after_surface_melon_feature` attempt
/// model, radius-3 snapshot, `stamp_feature_outcome`);
/// the deleted `r < 0.44` vegetation scan arm and the
/// local single-cell melon put are gone. Density is
/// datapack/BDS-unverified — not claimed vanilla.
pub fn bedrock_melon_pile_cells(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    crate::live48::block_pile::horizon_melon_pile_cells(
        origin, rng, block)
}

/// Vanilla `pile_hay` (plains/village), placed by
/// `crate::live48::block_pile::horizon_hay_pile_cells`.
/// Cells are named `hay_block` with `axis=y`; stamp as
/// `minecraft:hay_block` with `pillar_axis=y`.
/// Attempt contract: ONE pile attempt at the
/// caller's `origin` on the caller's stream — no
/// attempt count, density, rarity or biome/village
/// gate is owned or invented here. Caller must
/// supply datapack/BDS-checked plains/village
/// attempts, snapshot terrain and stamping. LIVE
/// via `decoration_hay_pile_attempt` below, which
/// worldgen's `decorate_pile_hay` calls (module
/// ledger); zero direct external callers.
pub fn bedrock_hay_pile_cells(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    crate::live48::block_pile::horizon_hay_pile_cells(
        origin, rng, block)
}

// ---------------------------------------------------------------------------
// Decoration attempts: block pile (hay)
// (2026-12-16, features.rs lane). The bamboo-column
// attempt that sat beside these is DELETED
// (2026-12-16): zero external callers, no vanilla
// site remains (worldgen `decorate_bamboo` runs
// Horizon's `BambooFeature` for both arms), and
// rewiring it would double sparse stalks; the
// live48 block-column body itself is untouched.
//
// The hay preset body above is Horizon's; what was
// missing for decoration was the placed-feature
// attempt around it. This entry owns that attempt
// in vanilla placed-feature order — rarity_filter,
// then in_square (Horizon `FeaturePlacer` via
// `horizon_placement_positions`, no hand-rolled
// rolls), then the caller's biome/soil gate, then
// the preset at the surface origin — so the worldgen
// decoration lane wires the feature with one call
// plus its snapshot/stamp, instead of re-composing
// (and re-ordering) the draws. `rarity` is the
// placed feature's 1-in-`rarity` chunk chance and
// stays caller-supplied: no datapack/BDS pile_hay
// count is in-repo, so none is invented here (same
// rule as the hay attempt contract above).
//
// Caller contract: `column(lx, lz)` answers the
// surface height of that chunk column, or `None`
// when its biome/soil gate rejects the attempt
// (plains/village for hay); it is only consulted
// after rarity + in_square pass, matching vanilla
// biome-filter-last order. `block` must answer real
// terrain + overlay around the chosen origin
// (pile: origin +-3 in x/z, support layer
// origin.y-1 through origin.y+1) — pre-snapshot
// the chunk margin or pass a
// live reader; a missing cell reads as air.
// Stamp `outcome.final_cells()` in order through
// the generic stamp (`melon` -> `melon_block`,
// `hay_block` axis -> `pillar_axis`). On `Err`
// stamp nothing; never fall back to a local pile
// loop — none exists in this file or worldgen for
// hay (grep 2026-12-16; jungle bamboo is
// `horizon_bamboo_cells`), so there is no local
// loop to delete, and adding one would resurrect
// the duplicate this replaces.
//
// Liveness, honestly: worldgen calls the hay
// entry (`decorate_pile_hay`) — LIVE in generation,
// but NOT vanilla density and NOT phone-verified.
// There is no snow entry here (deleted
// 2026-12-16) and no worldgen snow decoration
// route (also deleted): structures' village
// route calls live48's gated snow entry, the
// single snow gate; do not add a second one.
// ---------------------------------------------------------------------------

/// One decoration attempt that passed rarity +
/// in_square + the caller's column gate: the surface
/// `origin` the preset ran at and Horizon's outcome
/// (which may still be unplaced, e.g. no sturdy
/// support). `None` from the attempt entries means
/// rarity or the column gate rejected the chunk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecorationAttempt {
    pub origin: (i32, i32, i32),
    pub outcome: HorizonFeatureOutcome,
}

/// Checked chunk origin for the decoration
/// attempt helpers: `cx * 16` must not overflow,
/// the in_square span (`origin + 15`, Horizon's
/// unchecked addition) must stay in range, and
/// the origin must keep the dispatcher's
/// i32-edge margin so the preset placed from
/// any in_square cell cannot overflow its reach
/// arithmetic (preset audit 2026-12-16: only
/// `cx * 16` was checked, so the largest
/// mul-valid chunk still overflowed in_square,
/// and the most negative chunk handed the
/// preset an origin at the i32 edge). Errors
/// before any RNG draw.
fn decoration_chunk_origin(
    cx: i32,
    cz: i32,
    label: &str,
) -> Result<(i32, i32), String> {
    let origin = (|| {
        let ox = cx.checked_mul(16)?;
        let oz = cz.checked_mul(16)?;
        let hi_x = ox.checked_add(15)?;
        let hi_z = oz.checked_add(15)?;
        validate_feature_origin((ox, 0, oz)).ok()?;
        validate_feature_origin((hi_x, 0, hi_z)).ok()?;
        Some((ox, oz))
    })();
    origin.ok_or_else(|| {
        format!("invalid {label} chunk {cx},{cz}")
    })
}

/// Shared rarity + in_square + column-gate prefix.
/// Invalid rarity/chunk errors before any RNG draw.
fn decoration_attempt_origin(
    cx: i32,
    cz: i32,
    rarity: i32,
    rng: &mut LegacyRandom,
    column: impl Fn(i32, i32) -> Option<i32>,
) -> Result<Option<(i32, i32, i32)>, String> {
    if rarity < 1 {
        return Err(format!(
            "invalid decoration rarity {rarity}"));
    }
    // Checked chunk origin, as in
    // `decoration_cave_positions` (see
    // `decoration_chunk_origin`).
    let (ox, oz) =
        decoration_chunk_origin(cx, cz, "decoration")?;
    let modifiers = [
        placement_rarity(rarity),
        PlacementModifier::InSquare,
    ];
    let positions = horizon_placement_positions(
        &modifiers, (ox, 0, oz), rng)
        .map_err(|e| format!("decoration placement: {e:?}"))?;
    let Some(&(x, _y, z)) = positions.first() else {
        return Ok(None);
    };
    let Some(height) = column(x - ox, z - oz)
    else {
        return Ok(None);
    };
    let Some(y) = height.checked_add(1) else {
        return Err(format!(
            "invalid decoration column height {height}"));
    };
    Ok(Some((x, y, z)))
}

/// Vanilla `pile_hay` decoration attempt (plains/
/// village gate is the caller's `column`): runs the
/// `bedrock_hay_pile_cells` preset itself (preset
/// audit 2026-12-16: this attempt previously routed
/// through the generic block-pile attempt pinned to
/// `"hay_block"`, leaving the preset caller-ready
/// while its exact body ran in production; live48's
/// hay entry IS the generic entry at `"hay_block"`,
/// so cells, order and RNG draws are unchanged).
/// Cells stamp as `minecraft:hay_block` with
/// `pillar_axis=y`. See the section contract above.
pub fn decoration_hay_pile_attempt(
    cx: i32,
    cz: i32,
    rarity: i32,
    rng: &mut LegacyRandom,
    column: impl Fn(i32, i32) -> Option<i32>,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<Option<DecorationAttempt>, String> {
    // Same pre-draw validation the deleted generic
    // attempt ran, so a bad preset state errors
    // before rarity/in_square consume the stream.
    crate::live48::block_pile::block_pile_feature_json(
        "hay_block")?;
    let Some(origin) = decoration_attempt_origin(
        cx, cz, rarity, rng, column)? else {
        return Ok(None);
    };
    let outcome =
        bedrock_hay_pile_cells(origin, rng, block)?;
    Ok(Some(DecorationAttempt { origin, outcome }))
}

#[cfg(all(test, feature = "core-tests"))]
mod hay_json_pin_tests {
    // Reciprocal pin (G1 integrator): features.rs
    // side of live48::block_pile's
    // `hay_json_axis_explicit_byte_matches_features`.
    // The hay JSON this attempt validates pre-draw
    // must byte-match the pile_hay literal spelled
    // in this file's pile tests, with the axis
    // explicit in the JSON itself
    // (`"properties":{"axis":"y"}`), never left to
    // the veg palette default value order. Byte
    // equality, not parsed-JSON equality: any
    // whitespace/key-order/brace drift fails here.
    #[test]
    fn hay_json_byte_matches_live48_axis_explicit() {
        let json = crate::live48::block_pile::
            block_pile_feature_json("hay_block")
            .expect("hay pile JSON");
        assert_eq!(
            json.as_bytes(),
            br#"{"type":"minecraft:block_pile","state_provider":{"type":"minecraft:simple","state":{"id":"minecraft:hay_block","properties":{"axis":"y"}}}}"#.as_slice(),
            "hay JSON must byte-match live48");
        assert!(json.contains(
            r#""properties":{"axis":"y"}"#));
        assert_eq!(json.matches("\"axis\"").count(), 1);
    }
}

#[cfg(all(test, feature = "core-tests"))]
mod snow_preset_deleted_pin_tests {
    // G1 integrator grep pin (2026-12-16): the
    // former test-only snow attempt + snow preset
    // wrapper in this file stay DELETED. Production
    // snow is structures' village route into live48's
    // gated entry -- the single snow gate; a second
    // features.rs snow route would double-stamp
    // beside it. Needles are concat!-split so this
    // pin cannot match itself. Zero callers of the
    // deleted names repo-wide was grep-verified in
    // the same lane (src+crates+tests); this pin
    // guards the definitions/wrapper call here,
    // where a resurrection would land.
    #[test]
    fn snow_attempt_and_preset_stay_deleted() {
        let src = include_str!("features.rs");
        for needle in [
            concat!("fn decoration_", "snow"),
            concat!("fn bedrock_", "snow"),
            concat!("fn decoration_block_", "pile_attempt"),
            concat!("block_pile::horizon_", "snow"),
            concat!("block_pile_feature_json(\"", "snow"),
        ] {
            assert_eq!(
                src.matches(needle).count(), 0,
                "deleted snow route resurfaced: {needle}");
        }
        // The surviving pile routes stay exactly the
        // melon/hay preset wrappers + hay attempt.
        for kept in [
            concat!("fn bedrock_melon_", "pile_cells"),
            concat!("fn bedrock_hay_", "pile_cells"),
            concat!("fn decoration_hay_", "pile_attempt"),
        ] {
            assert_eq!(
                src.matches(kept).count(), 1,
                "kept pile route drifted: {kept}");
        }
    }

    #[test]
    fn generic_pile_blob_snow_melon_hay_names_rejected() {
        use super::*;
        // G1 integrator pin (2026-12-16): generic
        // dispatch must reject block_pile AND
        // block_blob for every snow/melon/hay state
        // name -- canonical pile ids (snow_layer /
        // melon / hay_block) and their alias
        // spellings (snow / snow_block /
        // melon_block / hay) -- configured and
        // placed (behind RNG-drawing modifiers)
        // alike, with the exact sole-owner error,
        // before any RNG draw or block read.
        // Rejection is state-blind and pre-decode
        // (`reject_pile_blob_json` in both cores),
        // so no name spelling can route a second
        // snow/melon/hay stamp beside
        // live48::block_pile / live48::block_blob;
        // production piles enter only via worldgen
        // decorate_melon / decorate_pile_hay and
        // structures' village snow route into live48.
        let drawing = concat!(
            r#"[{"type":"minecraft:count","count":8},"#,
            r#"{"type":"minecraft:in_square"}]"#);
        let mut cases: Vec<(String, &str)> = Vec::new();
        for name in ["snow", "snow_layer",
                     "snow_block", "melon",
                     "melon_block", "hay",
                     "hay_block"] {
            cases.push((format!(
                r#"{{"type":"minecraft:block_pile","state_provider":{{"type":"minecraft:simple","state":{{"id":"minecraft:{name}"}}}}}}"#),
                BLOCK_PILE_REJECTED));
            cases.push((format!(
                r#"{{"type":"minecraft:block_blob","state":{{"id":"minecraft:{name}"}},"can_place_on":{{"type":"minecraft:matching_blocks","blocks":"minecraft:{name}"}}}}"#),
                BLOCK_BLOB_REJECTED));
        }
        // Axis-explicit hay pile (the pile_hay
        // literal) rejects exactly like the bare
        // hay_block name above.
        cases.push((
            r#"{"type":"minecraft:block_pile","state_provider":{"type":"minecraft:simple","state":{"id":"minecraft:hay_block","properties":{"axis":"y"}}}}"#
                .to_string(),
            BLOCK_PILE_REJECTED));
        for (json, expected) in &cases {
            for placed in [false, true] {
                let entry = if placed {
                    format!(
                        r#"{{"feature":{json},"placement":{drawing}}}"#)
                } else {
                    json.clone()
                };
                let reads = std::cell::Cell::new(0);
                let block =
                    |_x: i32, y: i32, _z: i32| {
                        reads.set(reads.get() + 1);
                        (y == 63).then_some(
                            "minecraft:grass_block")
                    };
                let mut rng = LegacyRandom::new(5);
                let err = if placed {
                    horizon_placed_feature_cells(
                        &entry, (8, 64, 8), &mut rng,
                        block)
                        .expect_err("placed pile/blob")
                } else {
                    horizon_configured_feature_cells(
                        &entry, (8, 64, 8), &mut rng,
                        block)
                        .expect_err(
                            "configured pile/blob")
                };
                assert_eq!(err, *expected,
                           "{entry}");
                assert_eq!(reads.get(), 0,
                    "block read before rejection: \
                     {entry}");
                let mut expect =
                    LegacyRandom::new(5);
                assert_eq!(rng.next_long(),
                           expect.next_long(),
                    "RNG draw before rejection: \
                     {entry}");
            }
        }
    }

    #[test]
    fn generic_pile_blob_snow_melon_hay_all_entries_rejected() {
        use super::*;
        // G1 integrator pin (2026-12-16): the
        // names pin above covers only the plain
        // configured/placed entries, and the
        // all-entries blob pin elsewhere is
        // stone-only, so a snow/melon/hay pile or
        // blob routed through a dimension-bounds
        // (`_in`), height-reader (`_with`) or
        // side-effects (`_with_effects`) generic
        // entry could stamp beside
        // live48::block_pile / live48::block_blob
        // unpinned. Every generic entry (the
        // pub(crate) pile-owner entry is NOT
        // generic: it intentionally runs the root
        // pile for live48) must reject the three
        // vanilla pile states as block_pile AND
        // as block_blob, configured and placed
        // (behind RNG-drawing + heightmap
        // modifiers), with the exact sole-owner
        // error, before any RNG draw, block read
        // or height query.
        let drawing = concat!(
            r#"[{"type":"minecraft:count","count":8},"#,
            r#"{"type":"minecraft:in_square"},"#,
            r#"{"type":"minecraft:heightmap","#,
            r#""heightmap":"MOTION_BLOCKING"}]"#);
        let states = [
            r#"{"id":"minecraft:snow_layer"}"#,
            r#"{"id":"minecraft:melon"}"#,
            concat!(
                r#"{"id":"minecraft:hay_block","#,
                r#""properties":{"axis":"y"}}"#),
        ];
        let mut cases: Vec<(String, &str)> = Vec::new();
        for state in states {
            cases.push((format!(
                concat!(
                    r#"{{"type":"minecraft:block_pile","#,
                    r#""state_provider":{{"type":"#,
                    r#""minecraft:simple","state":{state}}}}}"#),
                state = state),
                BLOCK_PILE_REJECTED));
            cases.push((format!(
                concat!(
                    r#"{{"type":"minecraft:block_blob","#,
                    r#""state":{state},"can_place_on":{{"#,
                    r#""type":"minecraft:matching_blocks","#,
                    r#""blocks":"minecraft:grass_block"}}}}"#),
                state = state),
                BLOCK_BLOB_REJECTED));
        }
        for (json, expected) in &cases {
            let placed_json = format!(
                r#"{{"feature":{json},"placement":{drawing}}}"#);
            // Entries: 0 configured, 1 configured
            // `_with`, 2 configured `_in`,
            // 3 configured `_with_effects`,
            // 4 configured `_in_with_effects`,
            // 5 placed, 6 placed `_with_effects`,
            // 7 placed `_in`,
            // 8 placed `_in_with_effects`.
            for entry in 0..9 {
                let input = if entry >= 5 {
                    &placed_json
                } else {
                    json
                };
                let reads = std::cell::Cell::new(0);
                let heights = std::cell::Cell::new(0);
                let block =
                    |_x: i32, y: i32, _z: i32| {
                        reads.set(reads.get() + 1);
                        (y == 63).then_some(
                            "minecraft:grass_block")
                    };
                let height = |_x: i32, _z: i32| {
                    heights.set(heights.get() + 1);
                    64
                };
                let mut rng = LegacyRandom::new(5);
                let err = match entry {
                    0 => horizon_configured_feature_cells(
                        input, (8, 64, 8), &mut rng,
                        block)
                        .expect_err("configured"),
                    1 => horizon_configured_feature_cells_with(
                        input, (8, 64, 8), &mut rng,
                        &block, Some(&height))
                        .expect_err("configured_with"),
                    2 => horizon_configured_feature_cells_in(
                        input, (8, 64, 8), &mut rng,
                        &block, Some(&height), MIN_Y,
                        MIN_Y + 383, SEA_LEVEL, 0)
                        .expect_err("configured_in"),
                    3 => horizon_configured_feature_cells_with_effects(
                        input, (8, 64, 8), &mut rng,
                        block)
                        .err().expect(
                            "configured_with_effects"),
                    4 => horizon_configured_feature_cells_in_with_effects(
                        input, (8, 64, 8), &mut rng,
                        &block, Some(&height), MIN_Y,
                        MIN_Y + 383, SEA_LEVEL, 0)
                        .err().expect(
                            "configured_in_with_effects"),
                    5 => horizon_placed_feature_cells(
                        input, (8, 64, 8), &mut rng,
                        block)
                        .expect_err("placed"),
                    6 => horizon_placed_feature_cells_with_effects(
                        input, (8, 64, 8), &mut rng,
                        block)
                        .err().expect(
                            "placed_with_effects"),
                    7 => horizon_placed_feature_cells_in(
                        input, (8, 64, 8), &mut rng,
                        &block, Some(&height), MIN_Y,
                        MIN_Y + 383, SEA_LEVEL, 0)
                        .expect_err("placed_in"),
                    _ => horizon_placed_feature_cells_in_with_effects(
                        input, (8, 64, 8), &mut rng,
                        &block, Some(&height), MIN_Y,
                        MIN_Y + 383, SEA_LEVEL, 0)
                        .err().expect(
                            "placed_in_with_effects"),
                };
                assert_eq!(err, *expected,
                    "entry {entry} {input}");
                assert_eq!(reads.get(), 0,
                    "block read before rejection: \
                     entry {entry} {input}");
                assert_eq!(heights.get(), 0,
                    "height query before rejection: \
                     entry {entry} {input}");
                let mut expect =
                    LegacyRandom::new(5);
                assert_eq!(rng.next_long(),
                           expect.next_long(),
                    "RNG draw before rejection: \
                     entry {entry} {input}");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Decoration attempts: moss patch + multiface
// (2026-12-16, features.rs vegetation lane).
//
// Production callers for the moss-patch / multiface
// presets above, in vanilla placed-feature order:
// count, then in_square, then height_range (uniform)
// — Horizon's `FeaturePlacer` via
// `horizon_placement_positions`, no hand-rolled
// rolls — then the caller's environment scan / biome
// gate per position, then Horizon's preset body at
// the scanned origin on the same stream. One call
// per chunk per feature; the worldgen cave lane
// supplies the scan, the snapshot reader and
// stamping (`stamp_feature_outcome` over
// `outcome.final_cells()`, in attempt order, so a
// later patch reads earlier stamps only if its
// reader is live — a frozen snapshot is also valid
// and matches vanilla's write-through only
// approximately; say which at the call site).
//
// Density, honestly: no BDS/datapack placed-feature
// count for moss_patch / glow_lichen / sculk_vein /
// pale_moss_patch is in-repo (checked 2026-12-16:
// `data/` + `datapacks/` carry block/item/biome
// tables only, no placed features), so `attempts`
// and `y_range` stay caller-supplied and no vanilla
// count is invented here — same rule as the
// hay attempt above. The one in-repo
// BDS datum is a density target, not an attempt
// count: worldgen's lush-cave block records BDS
// lush-underground seeds at moss_block ~270-340 and
// clay ~429 per chunk; the wiring lane calibrates
// `attempts` against that diff and re-pins goldens,
// it does not read a count off it. Preset numbers
// (patch radius/depth/chances, multiface search 20 /
// per-block spread) are live48 vegetation's best-known
// vanilla values, not datapack-verified.
//
// Caller contract: `scan(x, y, z)` is the
// environment-scan + biome gate (vanilla order:
// after placement draws). For moss it returns the
// air cell the patch scan starts from — floor:
// solid replaceable ground below; ceiling: solid
// ground above — or `None` to reject (wrong cave
// biome, no surface in range). For multiface it
// must return an air/water cell already beside a
// `can_be_placed_on` face on an allowed side:
// Horizon's `search_range` only retries the same
// neighbour cell, it is not a scan distance, so
// random cave air places almost nothing. `block`
// must answer real short names over the preset's
// reach (moss: origin +-8 x/z, +-8 y; multiface:
// origin +-3 all axes — live48
// `vegetation_patch_reach` / `MULTIFACE_REACH`);
// unknown names read as `"stone"` in the palette
// (moss-replaceable, multiface-placeable), so a
// heightfield snapshot that invents stone/air
// outside its box silently truncates or invents
// ground — cave attempts need a carved/overlay
// snapshot. On `Err` stamp nothing; never fall
// back to worldgen's local lush moss rolls — the
// wiring commit deletes those puts (clay pools /
// dripleaf / cave vines / spore blossom in the same
// block stay local, palette-blocked).
//
// Liveness, honestly: worldgen now calls these
// entries (place_cave_vegetation_attempts lush/drip-
// stone arms + decorate_pale_moss_patch) — LIVE in
// chunk generation, but NOT vanilla density and NOT
// phone-verified.
// ---------------------------------------------------------------------------

/// Safety bound on caller-supplied cave attempts per
/// chunk (runaway guard, not a vanilla count: every
/// known vanilla cave placed feature is in the
/// hundreds). Above it the attempt errors before
/// any RNG draw instead of looping.
pub const MAX_CAVE_VEGETATION_ATTEMPTS: i32 = 4096;

/// Shared count + in_square + height_range prefix
/// for cave vegetation attempts. Invalid
/// attempts/y-range/chunk error before any RNG draw.
fn decoration_cave_positions(
    cx: i32,
    cz: i32,
    attempts: i32,
    y_range: (i32, i32),
    rng: &mut LegacyRandom,
) -> Result<Vec<(i32, i32, i32)>, String> {
    if !(0..=MAX_CAVE_VEGETATION_ATTEMPTS)
        .contains(&attempts)
        || y_range.0 > y_range.1
        || y_range.0 < MIN_Y
        || y_range.1 > MIN_Y + 383
    {
        return Err(format!(
            "invalid cave vegetation attempts/y_range \
             {attempts} {y_range:?}"));
    }
    let (ox, oz) = decoration_chunk_origin(
        cx, cz, "cave vegetation")?;
    if attempts == 0 {
        return Ok(Vec::new());
    }
    let modifiers = [
        placement_count(attempts),
        PlacementModifier::InSquare,
        placement_height_uniform(y_range.0, y_range.1),
    ];
    horizon_placement_positions(
        &modifiers, (ox, 0, oz), rng)
        .map_err(|e| format!("cave placement: {e:?}"))
}

/// Moss / pale-moss patch decoration attempts for
/// one chunk: `attempts` count/in_square/height
/// positions, each environment-scanned by `scan`
/// (lush-cave floor/ceiling, pale-garden floor),
/// each surviving origin placed by Horizon's
/// `VegetationPatchFeature` via
/// `horizon_moss_patch_cells_on`. Returns one
/// `DecorationAttempt` per scanned origin (outcome
/// may still be unplaced); scan-rejected positions
/// return nothing but their placement draws already
/// happened, in vanilla order. See the section
/// contract above.
#[allow(clippy::too_many_arguments)]
pub fn decoration_moss_patch_attempts(
    pale: bool,
    waterlogged: bool,
    surface: PatchSurface,
    cx: i32,
    cz: i32,
    attempts: i32,
    y_range: (i32, i32),
    rng: &mut LegacyRandom,
    scan: impl Fn(i32, i32, i32) -> Option<(i32, i32, i32)>,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<Vec<DecorationAttempt>, String> {
    // Validate the preset config before placement
    // draws, so a bad config consumes no stream
    // (live48 rule; the preset re-validates).
    let mut config =
        crate::live48::vegetation::moss_patch_config(
            pale, waterlogged);
    config.surface = surface;
    crate::live48::vegetation::
        vegetation_patch_feature_json(&config)?;
    let positions = decoration_cave_positions(
        cx, cz, attempts, y_range, rng)?;
    let mut out = Vec::new();
    for (x, y, z) in positions {
        let Some(origin) = scan(x, y, z) else {
            continue;
        };
        let outcome = horizon_moss_patch_cells_on(
            pale, waterlogged, surface, origin, rng,
            &block)?;
        out.push(DecorationAttempt { origin, outcome });
    }
    Ok(out)
}

/// Multiface decoration attempts for one chunk
/// (glow lichen in lush/dripstone caves, sculk vein
/// in deep dark): `attempts`
/// count/in_square/height positions, each
/// environment-scanned by `scan` to an air/water
/// cell beside a `can_be_placed_on` face, each
/// surviving origin placed by Horizon's
/// `MultifaceGrowthFeature` via
/// `horizon_multiface_cells_faces`. Invalid
/// block/faces/`can_be_placed_on` error before any
/// RNG draw. See the section contract above.
#[allow(clippy::too_many_arguments)]
pub fn decoration_multiface_attempts(
    block_name: &str,
    can_be_placed_on: &[&str],
    faces: MultifaceFaces,
    cx: i32,
    cz: i32,
    attempts: i32,
    y_range: (i32, i32),
    rng: &mut LegacyRandom,
    scan: impl Fn(i32, i32, i32) -> Option<(i32, i32, i32)>,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<Vec<DecorationAttempt>, String> {
    // Validate before placement draws (live48 rule;
    // the preset re-validates at placement).
    crate::live48::vegetation::
        multiface_feature_json_with_faces(
            block_name, can_be_placed_on, 20,
            crate::live48::vegetation::
                multiface_default_spread(block_name),
            faces)?;
    let positions = decoration_cave_positions(
        cx, cz, attempts, y_range, rng)?;
    let mut out = Vec::new();
    for (x, y, z) in positions {
        let Some(origin) = scan(x, y, z) else {
            continue;
        };
        let outcome = horizon_multiface_cells_faces(
            block_name, can_be_placed_on, faces,
            origin, rng, &block)?;
        out.push(DecorationAttempt { origin, outcome });
    }
    Ok(out)
}

/// Rooted-azalea (root-system) decoration attempts
/// for one chunk (2026-12-16, features.rs tree lane):
/// the production caller for
/// `crate::live48::root_system`, which until now had
/// zero callers outside its own file (mounted, not
/// live). Same placed-feature order as the moss /
/// multiface attempts above: count, in_square,
/// height_range via Horizon's `FeaturePlacer`
/// (`decoration_cave_positions`), then the caller's
/// environment scan / lush-cave biome gate per
/// position, then Horizon's `RootSystemFeature` body
/// (`horizon_rooted_azalea_cells`: rooted-dirt column
/// up from the cave origin, hanging roots below it,
/// nested azalea tree on the grass surface above) on
/// the same stream. No local rooted-azalea body
/// existed to delete; the surface `azalea` tree
/// preset stays the nested tree this feature places.
///
/// Caller contract: `scan(x, y, z)` returns the cave
/// air cell the root column rises from (lush-cave
/// floor air), or `None` to reject (wrong biome, no
/// cave floor in range); placement draws already
/// happened, in vanilla order. `block` must answer
/// real short names over the whole origin column and
/// the root/canopy neighbourhood (live48 root_system
/// header: origin +- root radius x/z, cave origin up
/// through the surface tree), not just an overlay or
/// the origin chunk — a heightfield snapshot that
/// invents stone/air outside its box truncates the
/// column scan. `attempts` / `y_range` stay
/// caller-supplied: no BDS/datapack placed-feature
/// count for `rooted_azalea_tree` is in-repo, so no
/// vanilla count is invented here (same rule as the
/// moss/multiface attempts).
///
/// Stamping, adapted at this call site (the live48
/// file is untouched): only outcomes
/// `rooted_azalea_stampable` accepts are returned —
/// Horizon's `placed` flag alone is true for every
/// air origin, including no-tree scans, and a
/// rejected nested tree can leave partial cells, so
/// non-stampable outcomes are discarded whole (their
/// draws stay consumed). Returned cells are final
/// cells converted to Bedrock names/properties via
/// live48's `rooted_azalea_bedrock_name` /
/// `rooted_azalea_bedrock_cell_property`
/// (`rooted_dirt` -> `minecraft:dirt_with_roots`,
/// `flowering_azalea_leaves` ->
/// `minecraft:azalea_leaves_flowered`, `axis` ->
/// `pillar_axis`, Java-only leaf/hanging-roots states
/// dropped), air writes dropped, so the worldgen
/// stamp path (`stamp_vegetation_attempts` ->
/// `stamp_feature_cells`) writes them as-is. Every
/// cell is preflighted: an unmapped name errors the
/// whole call and the caller stamps nothing — never
/// a stone fallback.
///
/// Liveness, honestly: LIVE in generation —
/// worldgen's `place_cave_vegetation_attempts` calls
/// this entry after the multiface attempts with its
/// scan/snapshot and stamps the returned attempts
/// (2026-12-16). Attempt density is that caller's
/// transcribed BDS rule, not verified against
/// 1.21.50, and nothing here is phone-verified.
#[allow(clippy::too_many_arguments)]
pub fn decoration_rooted_azalea_attempts(
    cx: i32,
    cz: i32,
    attempts: i32,
    y_range: (i32, i32),
    rng: &mut LegacyRandom,
    scan: impl Fn(i32, i32, i32) -> Option<(i32, i32, i32)>,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<Vec<DecorationAttempt>, String> {
    // Validate the preset before placement draws, so
    // a bad config consumes no stream (live48 rule;
    // the preset re-validates at placement).
    crate::live48::root_system::
        horizon_root_system_feature_json(
            &crate::live48::root_system::ROOTED_AZALEA)?;
    let positions = decoration_cave_positions(
        cx, cz, attempts, y_range, rng)?;
    let mut out = Vec::new();
    for (x, y, z) in positions {
        let Some(origin) = scan(x, y, z) else {
            continue;
        };
        let outcome = crate::live48::root_system::
            horizon_rooted_azalea_cells(
                origin, rng, &block)?;
        if !crate::live48::root_system::
            rooted_azalea_stampable(&outcome)
        {
            continue;
        }
        let mut cells = Vec::new();
        for cell in outcome.final_cells() {
            if matches!(cell.name,
                        "air" | "cave_air" | "void_air")
            {
                continue;
            }
            let name = crate::live48::root_system::
                rooted_azalea_bedrock_name(cell.name)
                .ok_or_else(|| format!(
                    "rooted azalea cell {} has no \
                     Bedrock name", cell.name))?;
            let mut properties = Vec::new();
            for &(key, value) in &cell.properties {
                match crate::live48::root_system::
                    rooted_azalea_bedrock_cell_property(
                        cell.name, key, value)
                {
                    Some(Some(pair)) => properties.push(pair),
                    Some(None) => {}
                    None => return Err(format!(
                        "rooted azalea cell {} property \
                         {key}={value} is preset drift",
                        cell.name)),
                }
            }
            cells.push(HorizonPlacedCell {
                pos: cell.pos, name, properties,
            });
        }
        out.push(DecorationAttempt {
            origin,
            outcome: HorizonFeatureOutcome {
                placed: true, cells,
            },
        });
    }
    Ok(out)
}

/// Transcribed Bedrock legacy-springs rule (read
/// 2026-12-16 from the in-repo BDS packs under
/// `tools/bds-compare/bds/`; the ONLY springs rule
/// in-tree — grep of every pack's `feature_rules/`
/// plus `definitions/` hits just this file, and no
/// 1.21.50 pack override exists, so this is the
/// last-override row, NOT 1.21.50-verified):
/// `definitions/feature_rules/
/// overworld_surface_springs_feature.json`
/// (format 1.13.0, `surface_pass`, biome tag
/// `overworld` OR `overworld_generation`,
/// iterations 1 at x=y=z=0, places
/// `minecraft:legacy:springs_feature`). These are
/// provenance constants for the wiring lane, not
/// defaults this file applies: the single iteration
/// hands the whole chunk to the engine-internal
/// legacy feature, so it carries NO attempt count,
/// height range or fluid split to map onto
/// `decoration_spring_attempts` — reading
/// `iterations: 1` as one spring attempt per chunk
/// would invent a rate. The internal attempts stay
/// a BDS-harvest question (worldgen header: "only
/// source is the legacy springs rule with no
/// attempt data").
pub const SPRING_LEGACY_RULE_ITERATIONS: i32 = 1;
pub const SPRING_LEGACY_RULE_ORIGIN: (i32, i32, i32) =
    (0, 0, 0);
pub const SPRING_LEGACY_RULE_PLACES: &str =
    "minecraft:legacy:springs_feature";
pub const SPRING_LEGACY_RULE_BIOME_TAGS: [&str; 2] =
    ["overworld", "overworld_generation"];

/// Fluid-spring (`spring_water` / `spring_lava_*`)
/// decoration attempts for one chunk (2026-12-16,
/// features.rs placed-feature lane; boundary core
/// added in the preset audit fix the same day).
/// Same placed-feature order as the moss / multiface
/// / rooted-azalea attempts above: count, in_square,
/// height_range via Horizon's `FeaturePlacer`
/// (`decoration_cave_positions`), then the caller's
/// biome gate per position, then Horizon's own
/// `SpringFeature::place` cavity check via
/// `live48::spring::place_spring_boundary` — the
/// exact entry worldgen's live water-spring path
/// runs — at the surviving origin. The body draws
/// no RNG, so the placement stream is exactly the
/// modifier chain's. No local spring body existed
/// to delete.
///
/// Caller contract: `config` + `valid_blocks` are
/// the configured feature (water: `SpringConfig::
/// water()` + `SPRING_WATER_VALID_BLOCKS`; lava
/// lists are datapack data live48 deliberately does
/// not guess, so the caller supplies its dimension's
/// list — none is invented here). `attempts` /
/// `y_range` likewise stay caller-supplied: the only
/// in-repo BDS springs row is the legacy rule
/// transcribed above (`SPRING_LEGACY_RULE_*`), whose
/// 1 iteration at (0,0,0) delegates to the
/// engine-internal feature and carries no attempt
/// count or height range, and no datapack placed
/// count/height for `spring_water` /
/// `spring_lava_overworld` / `spring_lava_frozen` /
/// nether springs is in-repo, so no vanilla rate is
/// invented here (same rule as
/// the moss/multiface/rooted-azalea attempts); the
/// wiring lane calibrates them against a BDS diff.
/// `gate(x, y, z)` is the biome filter (vanilla
/// order: after placement draws); return `false` to
/// reject. `block` must answer real short names at
/// each origin and its six neighbours — live48
/// spring's header warns a heightfield snapshot
/// (stone below the column top) hides the cave air
/// the cavity check counts as its hole, so springs
/// need the merged carved/overlay reader, not
/// `feature_snapshot`; a missing cell reads as air.
/// Invalid config/`valid_blocks`/`attempts`/`y_range`
/// error before any RNG draw.
///
/// Stamping is the caller's, per live48 spring's
/// drain contract: prefer
/// `decoration_spring_boundary_attempts`, whose
/// `SpringBoundaryOutput` carries stamp + write
/// flags + fluid tick as one value (`apply` consumes
/// both halves together, so neither can be dropped);
/// the plain form below returns only the placement
/// half. Either way pair it with the
/// per-generate `requeue_fluid_source_runtimes` over
/// the final merged overlay, or a decoration-cache
/// hit stamps the source with no fluid tick (cache
/// hole, spring header iv). Duplicate origins are
/// not deduplicated (vanilla does not): with a frozen
/// reader the same placement can repeat; stamping is
/// idempotent and the queue dedupes. A later attempt
/// reads an earlier spring only if `block` is live.
///
/// Liveness, honestly: spring IS live in generation
/// for water, but through worldgen's own step-8
/// `decorate_fluid_springs` calling live48
/// `place_spring_boundary` directly (documented-
/// default attempts/y, no biome gate, vegetation-
/// snapshot reader — limits named at that call
/// site), NOT through these entries, which have
/// zero external callers. They stay caller-ready
/// for the gated/lava caller worldgen does not have
/// yet; claiming them live would double-count the
/// worldgen path. NOT phone-verified.
#[allow(clippy::too_many_arguments)]
#[cfg(all(test, feature = "core-tests"))]
pub fn decoration_spring_boundary_attempts(
    config: crate::live48::spring::SpringConfig,
    valid_blocks: &[&str],
    cx: i32,
    cz: i32,
    attempts: i32,
    y_range: (i32, i32),
    rng: &mut LegacyRandom,
    gate: impl Fn(i32, i32, i32) -> bool,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<Vec<crate::live48::spring::
        SpringBoundaryOutput>, String>
{
    // Validate the configured feature before
    // placement draws, so a bad config consumes no
    // stream (live48 rule). Horizon's cavity check
    // counts five neighbours (west/east/north/south/
    // below), so rock/hole counts outside 0..=5 can
    // never place and are config errors, not silent
    // no-ops. `valid_blocks` must be non-empty and
    // carry no air/fluid name: live48's three-cell
    // classification assumes it (air spelling wins
    // over listing, fluid reads as other).
    if !(0..=5).contains(&config.rock_count)
        || !(0..=5).contains(&config.hole_count)
        || valid_blocks.is_empty()
        || valid_blocks.iter().any(|name| {
            matches!(
                name.strip_prefix("minecraft:")
                    .unwrap_or(name),
                "air" | "cave_air" | "void_air"
                    | "water" | "lava"
                    | "flowing_water" | "flowing_lava")
        })
    {
        return Err(format!(
            "invalid spring config {config:?} \
             valid_blocks {valid_blocks:?}"));
    }
    let positions = decoration_cave_positions(
        cx, cz, attempts, y_range, rng)?;
    let mut out = Vec::new();
    for (x, y, z) in positions {
        if !gate(x, y, z) {
            continue;
        }
        if let Some(output) = crate::live48::spring::
            place_spring_boundary(
                [x, y, z], config, |px, py, pz| {
                    crate::live48::spring::classify_name(
                        block(px, py, pz)
                            .unwrap_or("air"),
                        valid_blocks)
                })
        {
            out.push(output);
        }
    }
    Ok(out)
}

/// [`decoration_spring_boundary_attempts`] returning
/// only the placement half of each boundary output.
/// Delegates to the boundary core, so validation,
/// placement draws, gate order and positions are
/// identical (test-pinned); new callers should take
/// the boundary form so stamp + fluid tick cannot
/// be split.
#[allow(clippy::too_many_arguments)]
#[cfg(all(test, feature = "core-tests"))]
pub fn decoration_spring_attempts(
    config: crate::live48::spring::SpringConfig,
    valid_blocks: &[&str],
    cx: i32,
    cz: i32,
    attempts: i32,
    y_range: (i32, i32),
    rng: &mut LegacyRandom,
    gate: impl Fn(i32, i32, i32) -> bool,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<Vec<crate::live48::spring::SpringPlacement>, String>
{
    Ok(decoration_spring_boundary_attempts(
        config, valid_blocks, cx, cz, attempts,
        y_range, rng, gate, block)?
        .into_iter()
        .map(|output| output.placement)
        .collect())
}

/// Transcribed Bedrock placed-vine rows (read
/// 2026-12-16 from the in-repo BDS packs under
/// `tools/bds-compare/bds/`; last-override in the
/// shipped packs, NOT 1.21.50-verified). These are
/// provenance constants for the wiring lane, not
/// defaults this file applies: extent inclusivity
/// (`[0, 16]` vs in_square's 16 cells), biome-tag
/// membership (`jungle` / `lush_caves`), and the
/// engine bodies (`minecraft:vines_feature` /
/// `minecraft:vines_single_face_feature`, no JSON
/// in-tree) vs Horizon's Java `minecraft:vines`
/// probe are unresolved, so mapping iterations
/// onto Java count semantics silently would
/// overclaim. Jungle: `vanilla_1.18.0/feature_
/// rules/jungle_after_surface_vines_feature.json`
/// (format 1.13.0, after_surface_pass, tag
/// `jungle`, xzy, x/z uniform [0,16], y =
/// `query.heightmap(...)`, places fixup scatter
/// -> `vines_feature`); the undated `definitions/`
/// copy conflicts (xyz, y = 64) — heightmap vs 64
/// is a BDS-harvest question, not picked here.
/// Lush: `vanilla_1.18.10/feature_rules/lush_
/// caves_after_surface_vines_feature.json`
/// (format 1.16.0, after_surface_pass, tag
/// `lush_caves`, x/z uniform [0,16], y uniform
/// [-64,256], places `vines_single_face_feature`
/// directly; the 1.18.0 scatter-10 hop is
/// superseded, do not wire both). Jungle fixup hop:
/// `definitions/features/
/// fixup_vines_position_feature.json` (format
/// 1.13.0, `minecraft:scatter_feature`, iterations
/// 1, x=8, y=0, z=8, `project_input_to_floor:
/// false`, places `minecraft:vines_feature`) — the
/// constant x/z=8 offsets are transcribed, not
/// interpreted: whether scatter offsets add to the
/// rule-drawn origin (and how that composes with
/// the [0,16] extent) is unresolved in-repo, so
/// `decoration_vines_attempts` does not apply them.
/// Pack-layering proof (2026-12-16 grep of every
/// pack under `tools/bds-compare/bds/`): the jungle
/// rule's last override is vanilla_1.18.0, the lush
/// rule's vanilla_1.18.10, and neither has a
/// 1.21.50-pack override — inherited rows, not
/// 1.21.50-verified.
pub const VINES_JUNGLE_ITERATIONS: i32 = 50;
pub const VINES_JUNGLE_FIXUP_ITERATIONS: i32 = 1;
pub const VINES_JUNGLE_FIXUP_OFFSET: (i32, i32, i32) =
    (8, 0, 8);
pub const VINES_LUSH_CAVE_ATTEMPTS: i32 = 256;
pub const VINES_LUSH_CAVE_Y_RANGE: (i32, i32) = (-64, 256);

/// Vine (`minecraft:vines`) decoration attempts
/// for one chunk (2026-12-16, features.rs vines
/// lane): the production caller for
/// `crate::live48::vines`, which until now had
/// only this file's smoke test. Same placed-
/// feature order as the moss / multiface /
/// rooted-azalea / spring attempts above: count,
/// in_square, height_range via Horizon's
/// `FeaturePlacer` (`decoration_cave_positions`),
/// then the caller's `scan` per position, then
/// Horizon's own `VinesFeature::place` probe
/// (Up, North, South, West, East; air origin; one
/// single-face cell; no RNG) via
/// `live48::vines::try_place_vine`. No local vine
/// body existed to delete; the tree trunk/leave-
/// vine decorators in the tree preset JSON are a
/// different live mechanism and stay untouched.
///
/// Caller contract: `attempts` / `y_range` stay
/// caller-supplied — the transcribed BDS rows
/// above (`VINES_JUNGLE_ITERATIONS` heightmap-
/// anchored, `VINES_LUSH_CAVE_*` uniform-y) are
/// the sourced starting values, but their extent/
/// biome-tag/engine-body semantics are unresolved
/// (see constants), so no vanilla rate is baked
/// in or auto-applied here. `scan(x, y, z)` is
/// the biome gate + origin anchor (vanilla order:
/// after placement draws): lush identity
/// `Some((x, y, z))`, jungle heightmap anchor
/// `Some((x, heightmap_y, z))` ignoring the drawn
/// y, `None` to reject. `block` must answer real
/// short names at each origin and its five probe
/// neighbours (terrain + overlay, not just an
/// overlay; unknown names read as stone in the
/// palette, so an unknown neighbour attaches);
/// `None` = air. Adapter limit, honestly:
/// attachment is name-based sturdy-and-not-leaves,
/// so a leaf or vine neighbour never attaches
/// through this entry (live48 vines header).
/// Invalid `attempts`/`y_range`/chunk error
/// before any RNG draw; a scan origin outside
/// overworld bounds errors from `try_place_vine`
/// (draws already spent, stamp nothing).
///
/// Stamping is the caller's, per live48 vines:
/// stamp `live48::vines::VINE_BEDROCK_NAME` at
/// `placement.pos` with `vine_direction_bits` =
/// `placement.bedrock_bits()` (Up/hanging = 0, no
/// `wall_post_bit`). Only placed vines are
/// returned; duplicates are not deduplicated
/// (vanilla does not), and a later attempt reads
/// an earlier vine only if `block` is live —
/// with a frozen reader vine-on-vine never
/// attaches anyway (adapter limit above).
///
/// Liveness, honestly: LIVE for the lush-cave
/// row (worldgen `place_cave_vegetation_attempts`
/// runs it last, `VINES_LUSH_CAVE_*`, lush gate,
/// `stamp_vine_placements`); the jungle row is
/// still omitted (conflicting y + fixup
/// semantics above, not picked silently). NOT
/// phone-verified.
#[allow(clippy::too_many_arguments)]
pub fn decoration_vines_attempts(
    cx: i32,
    cz: i32,
    attempts: i32,
    y_range: (i32, i32),
    rng: &mut LegacyRandom,
    scan: impl Fn(i32, i32, i32) -> Option<(i32, i32, i32)>,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<Vec<crate::live48::vines::VinePlacement>, String>
{
    let positions = decoration_cave_positions(
        cx, cz, attempts, y_range, rng)?;
    let mut out = Vec::new();
    for (x, y, z) in positions {
        let Some(origin) = scan(x, y, z) else {
            continue;
        };
        if let Some(placement) =
            crate::live48::vines::try_place_vine(
                origin, rng, &block)?
        {
            out.push(placement);
        }
    }
    Ok(out)
}

/// Underwater/mangrove disk of `kind` at `origin`
/// (floor level), placed by
/// `crate::live48::disk::horizon_disk_cells` (Horizon
/// `DiskFeature` via this file's dispatcher; radius
/// draws from `rng`, so the worldgen caller must pass
/// its `feature_rng`, not the PyRandom decor stream).
/// No local preset existed to delete. Cells carry the
/// Java short name (`sand` / `clay` / `gravel` /
/// `grass_block`); the live stamp path prefixes it
/// (`stamp_feature_outcome`), so `kind.bedrock_name()`
/// is only the explicit mapping for a manual stamper,
/// not what generation calls. Horizon's disk
/// postprocessing marks are discarded on this plain
/// path (plain configured dispatcher). Test-only, zero
/// production callers; the live paths are the gated
/// bundles `horizon_underwater_disk_placement_on` /
/// `horizon_mangrove_disk_placement_on` below
/// (module ledger).
#[cfg(all(test, feature = "core-tests"))]
pub(crate) fn horizon_disk_cells(
    kind: DiskKind,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    crate::live48::disk::horizon_disk_cells(
        kind, origin, rng, block)
}

/// [`horizon_disk_cells`] over a captured
/// `live48::disk::DiskTerrain` snapshot (the worldgen
/// shape, whose reader needs `&mut Gen` while the
/// feature reader is `Fn`). Test-only cells form, zero
/// production callers: generation runs the gated
/// bundles below, which queue Horizon's disk
/// postprocessing marks; this form discards them and
/// stays only as the tests' cells-only oracle
/// (module ledger).
#[cfg(all(test, feature = "core-tests"))]
pub(crate) fn horizon_disk_cells_on(
    kind: DiskKind,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    terrain: &crate::live48::disk::DiskTerrain,
) -> Result<HorizonFeatureOutcome, String> {
    crate::live48::disk::horizon_disk_cells_on(
        kind, origin, rng, terrain)
}

/// [`horizon_disk_cells_on`] plus Horizon's checked
/// postprocessing marks for the same attempt, as one
/// [`DiskPlacement`] (live48 disk's bundle, derived
/// and proven against the pre-placement snapshot
/// before the caller stamps anything). Caller
/// contract (as the gated bundles run it): stamp
/// `placement.outcome` exactly as today, and queue
/// `placement.postprocessing` bounds-filtered for
/// the chunk/dimension (marks are sorted/deduped,
/// not bounds-filtered); on `Err` stamp and queue
/// nothing and log it as a wiring bug. Snapshot
/// mismatch errors before any RNG draw, identical
/// validation/RNG/outcome to `horizon_disk_cells_on`
/// (test-pinned below). Test-only, zero production
/// callers: both worldgen disk sites run the gated
/// bundles below instead (same bundle + origin gate,
/// marks queued), so this ungated form is only the
/// tests' oracle (module ledger).
#[cfg(all(test, feature = "core-tests"))]
pub(crate) fn horizon_disk_placement_on(
    kind: DiskKind,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    terrain: &crate::live48::disk::DiskTerrain,
) -> Result<DiskPlacement, String> {
    crate::live48::disk::horizon_disk_placement_on(
        kind, origin, rng, terrain)
}

/// [`horizon_disk_cells_on`] plus Horizon's recorded
/// side effects for the same attempt (live48 disk's
/// `_with_effects` snapshot entry, exposed through
/// this file because worldgen already imports its
/// disk entries from here): stamp the outcome exactly
/// as the live gated bundles do, then queue/apply
/// `effects` bounds-filtered (worldgen
/// `apply_feature_side_effects`, as the sculk/cave
/// callers do). `effects.postprocessing` is Horizon's
/// recorded mark order (not sorted/deduplicated);
/// [`horizon_disk_placement_on`] is the same attempt
/// as a sorted/deduplicated bundle. Snapshot mismatch
/// errors before any RNG draw. Test-only, zero
/// production callers: generation runs the gated
/// bundles below and queues the marks (module ledger).
#[cfg(all(test, feature = "core-tests"))]
pub(crate) fn horizon_disk_cells_on_with_effects(
    kind: DiskKind,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    terrain: &crate::live48::disk::DiskTerrain,
) -> Result<
    (HorizonFeatureOutcome, HorizonFeatureSideEffects),
    String,
> {
    crate::live48::disk::horizon_disk_cells_on_with_effects(
        kind, origin, rng, terrain)
}

/// Mangrove grass disk with the origin biome filter
/// applied structurally (live48 disk's gated entry):
/// `origin_is_mangrove` / `origin_height` describe the
/// ORIGIN column the attempt landed on, NOT the chunk
/// centre the caller already gated on — passing the
/// centre would make the gate a no-op. A gated origin
/// (non-mangrove or submerged) returns an empty
/// placement WITHOUT drawing the radius, matching
/// vanilla's biome-filter-before-configured-feature
/// order; ungated, this is exactly
/// [`horizon_disk_placement_on`] for `DiskKind::Grass`,
/// marks included. LIVE: worldgen's mangrove site
/// calls this with the origin column's biome/height
/// (no chunk-centre gate; reader keeps the per-column
/// neighbour gates) and `stamp_disk_placement` stamps
/// the outcome + queues the marks bounds-filtered; on
/// `Err` it stamps/queues nothing and logs (module
/// ledger). `pub(crate)`: its types are crate-private,
/// worldgen is the only caller.
pub(crate) fn horizon_mangrove_disk_placement_on(
    origin_is_mangrove: bool,
    origin_height: i32,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    terrain: &crate::live48::disk::DiskTerrain,
) -> Result<DiskPlacement, String> {
    crate::live48::disk::horizon_mangrove_disk_placement_on(
        origin_is_mangrove, origin_height, origin, rng,
        terrain)
}

/// Underwater disk (Sand/Clay/Gravel) with the
/// dry-origin gate applied structurally (live48
/// disk's gated entry, mirroring
/// [`horizon_mangrove_disk_placement_on`]):
/// `origin_floor` is the origin column's floor height;
/// at or above `SEA_LEVEL - 1` the attempt is gated
/// out empty with no radius draw. `DiskKind::Grass`
/// here is a wiring bug and errors before any RNG
/// draw, as does a snapshot mismatch; ungated, this
/// is exactly [`horizon_disk_placement_on`], marks
/// included. LIVE: worldgen's underwater site calls
/// this per attempt (swamp/mangrove-swamp origin skip
/// stays in that caller for non-clay kinds) and
/// `stamp_disk_placement` stamps the outcome + queues
/// the marks bounds-filtered; on `Err` it
/// stamps/queues nothing and logs (module ledger).
/// `pub(crate)`: its types are crate-private, worldgen
/// is the only caller.
pub(crate) fn horizon_underwater_disk_placement_on(
    kind: DiskKind,
    origin_floor: i32,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    terrain: &crate::live48::disk::DiskTerrain,
) -> Result<DiskPlacement, String> {
    crate::live48::disk::horizon_underwater_disk_placement_on(
        kind, origin_floor, origin, rng, terrain)
}

/// Place one tree of `kind` at `origin` (trunk base)
/// through `crate::live48::tree::stamp_tree` and
/// collect its stamped Bedrock cells: only a
/// `placed == true` outcome stamps, final cell per
/// position, air skipped, names `minecraft:`-prefixed
/// Bedrock names (including `minecraft:dirt_with_roots`
/// for azalea/alter-ground rooted_dirt) with Bedrock-ready
/// properties (`axis` -> `pillar_axis`, leaf
/// distance/persistent/waterlogged dropped) — unlike
/// `horizon_tree_cells`, whose cells are short Java
/// names for the dispatcher boundary. `None` = unknown
/// kind (no RNG drawn); `Err` = Horizon decode/
/// execution error, nothing stamped. The caller stamps
/// the returned cells (e.g. `put_states`, clipping to
/// chunk bounds) and reserves spacing only on
/// `TreeStamp::placed`. LIVE: worldgen `Gen::tree`
/// calls this entry, keeping its guards/policy
/// (module ledger). `horizon_tree_cells` above stays
/// caller-ready; live48 tree consumes the preset JSON
/// (`horizon_tree_feature_json`) + dispatcher, not
/// that wrapper.
pub fn horizon_tree_stamp_cells(
    kind: &str,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Option<Result<(TreeStamp, Vec<HorizonPlacedCell>), String>> {
    let mut stamped = Vec::new();
    let result = crate::live48::tree::stamp_tree(
        kind, origin, rng, block,
        |pos, name, properties| {
            stamped.push(HorizonPlacedCell {
                pos, name,
                properties: properties.to_vec(),
            });
        })?;
    Some(result.map(|stamp| (stamp, stamped)))
}

// ---------------------------------------------------------------------------
// Placement / support rules
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IssueKind {
    GravityFloating,
    UnsupportedPlant,
    DryUnderwater,
    FloatingLog,
    FloatingLeaves,
    HangingUnsupported,
    AdjacentUnsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Issue {
    pub lx: i32,
    pub y: i32,
    pub lz: i32,
    pub kind: IssueKind,
}

const SOIL: &[&str] = &[
    "grass_block", "dirt", "podzol", "mycelium", "coarse_dirt",
    // Bedrock registry name is `dirt_with_roots`; the Java
    // name stays for name-grid callers/tests.
    "rooted_dirt", "dirt_with_roots", "moss_block",
    "pale_moss_block", "mud",
    "muddy_mangrove_roots", "farmland", "grass_path", "dirt_path",
];

/// Bamboo/bamboo-sapling support: single owner is
/// `live48::bamboo::bamboo_survives_on` (now
/// `pub(crate)`; own stalk + canonical SOILS incl.
/// both suspicious members, farmland/grass_path/
/// dirt_path rejected). No local soil list here any
/// more — the former duplicate (matches + shared
/// SOIL minus path/farmland) is deleted so the audit
/// arm and `survives` cannot drift from live48.
/// This wrapper only alias-normalises the Bedrock
/// registry spelling `dirt_with_roots` to
/// `rooted_dirt`, as that predicate's contract
/// requires of callers (it folds no spelling itself;
/// audit/survives grids carry the Bedrock name, and
/// the deleted duplicate admitted it via SOIL).
fn bamboo_soil_ok(below: &str) -> bool {
    crate::live48::bamboo::bamboo_survives_on(
        match below {
            "dirt_with_roots" => "rooted_dirt",
            other => other,
        })
}

fn is_air(s: &str) -> bool {
    matches!(s, "air" | "cave_air" | "void_air" | "")
}
fn is_log(s: &str) -> bool {
    // Stem is an explicit list, not the `_stem` suffix:
    // the suffix also matched `melon_stem` /
    // `pumpkin_stem` (and their attached forms) and
    // `big_dripleaf_stem`, so crop stems read as trunks
    // — the crop arm in `audit_names` was unreachable
    // for them (a stem on grass or floating beside a
    // wall passed the log component pass), they counted
    // as logs in `audit_chunk`, supported neighbouring
    // canopy/cap components, and seeded leaf-decay
    // distance 0. `mushroom_stem` stays: it is the
    // huge-mushroom trunk the cap component rests on.
    s.ends_with("_log") || s.ends_with("_wood")
        || s.ends_with("_hyphae") || s == "bamboo_block"
        || s == "stripped_bamboo_block"
        || matches!(s, "crimson_stem" | "warped_stem"
            | "stripped_crimson_stem"
            | "stripped_warped_stem" | "mushroom_stem")
}
fn is_leaves(s: &str) -> bool {
    s.ends_with("_leaves") || s == "azalea_leaves_flowered"
        || s == "mangrove_roots"
}
/// Huge-mushroom / huge-fungus canopy blocks: the cap
/// analogue of leaves. A detached cap (stem/trunk
/// clipped away) floated through the component pass
/// because it only knew logs and leaves.
fn is_cap(s: &str) -> bool {
    matches!(s, "red_mushroom_block" | "brown_mushroom_block"
             | "nether_wart_block" | "warped_wart_block"
             | "shroomlight")
}
/// Connector families: fences, fence gates, walls,
/// glass panes and iron bars. They survive by
/// connecting to a sturdy block or to each other
/// (fence run, gate between fences, window pane
/// between wall blocks, stacked wall/pane); a lone
/// cell in open air is a clipped structure fragment.
/// Registry spellings: bare `fence_gate` beside
/// `*_fence_gate`, `*_fence`, `*_wall` (every
/// registry `*_wall` is a wall block; `wall_banner`
/// ends in `_banner`), `*_glass_pane`, `iron_bars`.
fn is_connector(s: &str) -> bool {
    s == "fence_gate" || s == "iron_bars"
        || s.ends_with("_fence") || s.ends_with("_fence_gate")
        || s.ends_with("_wall") || s.ends_with("_glass_pane")
}
fn is_solid(s: &str) -> bool {
    !is_air(s) && !crate::live48::fluid_predicate::bedrock_is_water_or_flowing_water(s)
        && !matches!(s, "lava" | "flowing_lava")
}
/// Blocks with no sturdy face: they cannot support a torch, rail,
/// carpet, falling block, vine, ... Vanilla support tests use the
/// sturdy-face shape, not "not air" — the old `is_solid` let a
/// torch hang on a flower and sand rest on a sapling.
fn is_non_sturdy(s: &str) -> bool {
    is_air(s) || crate::live48::fluid_predicate::bedrock_is_water_or_flowing_water(s)
        || matches!(s, "lava" | "flowing_lava" | "short_grass"
            | "tall_grass" | "fern" | "large_fern" | "deadbush"
            | "snow_layer" | "moss_carpet" | "pale_moss_carpet"
            | "leaf_litter" | "pink_petals" | "vine" | "cave_vines"
            | "cave_vines_body_with_berries"
            | "cave_vines_head_with_berries" | "weeping_vines"
            | "twisting_vines" | "hanging_roots" | "pale_hanging_moss"
            | "seagrass" | "tall_seagrass" | "kelp" | "waterlily"
            | "reeds" | "bamboo" | "bamboo_sapling" | "cocoa"
            // Java spellings of the Bedrock names above
            // (palette/survives names): without them a
            // torch/sand resting on one read it as
            // sturdy support.
            | "cave_vines_plant" | "weeping_vines_plant"
            | "twisting_vines_plant" | "kelp_plant"
            | "lily_pad" | "sugar_cane" | "dead_bush"
            | "small_dripleaf" | "big_dripleaf_stem"
            | "torch" | "soul_torch" | "redstone_torch"
            | "unlit_redstone_torch" | "lantern" | "soul_lantern"
            // Bedrock registry names: `web` (cobweb),
            // `trip_wire`, `portal` (nether portal),
            // `frame`/`glow_frame` (item frames) — the
            // Java spellings alone never matched a real
            // chunk, so those blocks read as sturdy.
            | "lever" | "tripwire" | "trip_wire"
            | "tripwire_hook" | "cobweb" | "web"
            | "frame" | "glow_frame"
            | "sweet_berry_bush" | "brown_mushroom" | "red_mushroom"
            | "azalea" | "flowering_azalea" | "mangrove_propagule"
            | "small_dripleaf_block" | "big_dripleaf" | "glow_lichen"
            | "sculk_vein" | "resin_clump" | "spore_blossom"
            | "bush" | "short_dry_grass" | "tall_dry_grass"
            | "pitcher_plant" | "cactus_flower"
            | "sculk_sensor" | "calibrated_sculk_sensor"
            | "sculk_shrieker" | "campfire" | "soul_campfire"
            | "end_rod" | "lightning_rod" | "chain"
            | "redstone_wire"
            | "frogspawn" | "fire" | "soul_fire"
            | "nether_portal" | "portal"
            | "end_portal" | "end_gateway" | "light_block"
            | "structure_void" | "bubble_column" | "powder_snow"
            // Crops, redstone dust/components, sculk
            // sensor/shrieker (catalyst is a full cube and
            // stays sturdy), banners, bell, chain, end rod
            // and bed have no sturdy face either: a torch
            // or falling block resting on one is floating.
            | "wheat" | "carrots" | "potatoes" | "beetroot"
            | "melon_stem" | "pumpkin_stem" | "torchflower_crop"
            | "pitcher_crop"
            | "powered_repeater" | "unpowered_repeater"
            | "powered_comparator" | "unpowered_comparator"
            | "daylight_detector" | "daylight_detector_inverted"
            | "standing_banner" | "wall_banner"
            | "bell" | "bed")
        || is_flower(s) || s.ends_with("_sapling")
        // Doors have no sturdy face; trapdoors keep one
        // (igloo carpet rests on a closed trapdoor, and
        // name-only audit cannot read half/open state).
        || (s.ends_with("_door") && !s.ends_with("_trapdoor"))
        || s.ends_with("_carpet") || s.ends_with("_button")
        || s.ends_with("_pressure_plate") || s.ends_with("_candle")
        || s.ends_with("_coral") || s.ends_with("_coral_fan")
        || s.ends_with("_coral_wall_fan")
        // Every sign spelling ends `_sign`: Java
        // standing `oak_sign` (never
        // `*_standing_sign`), `*_wall_sign` /
        // `*_hanging_sign`, and bare Bedrock
        // `standing_sign` / `wall_sign` /
        // `hanging_sign`. The old three suffixes
        // missed the standing forms entirely, so
        // a sign read as sturdy support.
        || s.ends_with("_sign")
        || matches!(s, "rail" | "golden_rail" | "detector_rail"
            | "activator_rail")
        // Small families that still read as sturdy
        // support: a torch/snow layer/falling block
        // resting on a ladder, cactus, chorus, nether
        // plant, dripstone spike, amethyst bud/cluster,
        // sea pickle, egg, pot, cake, skull/head,
        // brewing stand or conduit is floating, and a
        // pane/bars/gate face holds nothing up either
        // (gate like a door; fence/wall posts stay
        // sturdy — village torches sit on them).
        || matches!(s, "ladder" | "cactus" | "chorus_plant"
            | "chorus_flower" | "crimson_fungus" | "warped_fungus"
            | "crimson_roots" | "warped_roots" | "nether_sprouts"
            | "nether_wart" | "pointed_dripstone"
            | "amethyst_cluster" | "sea_pickle" | "turtle_egg"
            | "sniffer_egg" | "dragon_egg" | "flower_pot" | "cake"
            | "brewing_stand" | "conduit" | "iron_bars"
            | "fence_gate")
        || s.ends_with("_fence_gate") || s.ends_with("_glass_pane")
        || s.ends_with("_amethyst_bud") || s.ends_with("_candle_cake")
        || s.ends_with("_skull") || s.ends_with("_head")
        || s.starts_with("potted_")
}
/// A face another block can attach to / rest on.
fn is_sturdy(s: &str) -> bool {
    !is_non_sturdy(s)
}
fn is_gravity(s: &str) -> bool {
    matches!(s, "sand" | "red_sand" | "gravel" | "suspicious_sand"
        | "suspicious_gravel" | "powder_snow" | "anvil"
        | "chipped_anvil" | "damaged_anvil" | "deprecated_anvil"
        | "dragon_egg")
        || s.ends_with("_concrete_powder")
}
/// Bulk terrain/fluid names that hit NO arm of the
/// `audit_names` main scan (not gravity, log, leaves,
/// cap, plant, hanging, connector, or any suffix arm:
/// `_sapling`, `_coral*`, `_door`, `_sign`, ...),
/// so the scan's verdict for them is always `None`.
/// They are the overwhelming majority of a generated
/// chunk's non-air cells (stone/deepslate/dirt/water
/// volume), yet each one used to fall through the
/// whole ~50-arm string-compare chain, neighbour
/// reads included, per chunk and per `fix_chunk`
/// cascade iteration. The main scan now skips them
/// up front; neighbour/support reads still see the
/// real name in the snapshot grid, so support
/// semantics are unchanged. A name may only be added
/// here after checking it against every arm of that
/// chain (exact, suffix and helper arms alike) — the
/// regression test below pins each listed name
/// floating unsupported (no issue) beside flagged
/// controls (sand, vine, fence, seagrass, log).
/// The nether/deep-dark/village bulk below
/// (`magma` is the Bedrock spelling beside Java
/// `magma_block`; nylium is the nether-forest
/// surface, `sculk` the deep-dark floor, planks
/// the village-house volume) was missing, so
/// those cells still fell through the whole
/// chain per chunk/cascade for a `None` verdict;
/// none of them is gravity/log/leaves/cap/plant/
/// connector or matches any suffix arm (`_planks`
/// included), and neighbour reads still see the
/// real name, so support semantics are unchanged.
fn is_audit_inert(s: &str) -> bool {
    matches!(s, "stone" | "deepslate" | "cobbled_deepslate"
        | "polished_deepslate" | "deepslate_bricks"
        | "deepslate_tiles" | "granite" | "diorite"
        | "andesite" | "polished_granite"
        | "polished_diorite" | "polished_andesite"
        | "tuff" | "calcite" | "bone_block" | "sculk"
        | "crimson_nylium" | "warped_nylium" | "magma"
        | "dripstone_block" | "smooth_stone"
        | "cobblestone" | "mossy_cobblestone"
        | "stone_bricks" | "mossy_stone_bricks"
        | "cracked_stone_bricks" | "chiseled_stone_bricks"
        | "bedrock" | "obsidian" | "crying_obsidian"
        | "blackstone" | "basalt" | "smooth_basalt"
        | "netherrack" | "soul_sand" | "soul_soil"
        | "magma_block" | "glowstone" | "end_stone"
        | "dirt" | "coarse_dirt" | "grass_block"
        | "podzol" | "mycelium" | "rooted_dirt"
        | "dirt_with_roots" | "moss_block"
        | "pale_moss_block" | "mud" | "clay"
        | "sandstone" | "red_sandstone" | "terracotta"
        | "hardened_clay" | "snow" | "ice"
        | "packed_ice" | "blue_ice" | "water"
        | "flowing_water" | "lava" | "flowing_lava"
        | "glass" | "tinted_glass" | "quartz_block"
        | "prismarine" | "dark_prismarine"
        | "sea_lantern")
        || s.ends_with("_planks")
}

/// Audit a name grid. `name(lx, y, lz)` returns the short block
/// name ("grass_block", "air", ...); out-of-chunk columns should
/// return "air" (border blocks get the benefit of the doubt for
/// horizontal-support rules, matching worldgen's validator).
/// `top_y` is capped at the overworld column top
/// (`MIN_Y + 383`): a larger caller value names no chunk
/// content, and scanning to it (with `y + 1` reads at the
/// i32 edge) hung/panicked instead of auditing.
pub fn audit_names<F: Fn(i32, i32, i32) -> &'static str>(
    name_fn: F, top_y: i32,
) -> Vec<Issue> {
    let top_y = top_y.min(MIN_Y + 383);
    if top_y <= MIN_Y {
        // Every pass below scans `MIN_Y + 1..=top_y`,
        // which is empty here; answer without a
        // single name read, as before.
        return Vec::new();
    }
    // Snapshot the whole queried domain once, then
    // serve every pass from the array. The passes
    // below re-read each cell many times (main scan
    // plus below/above/horizontal neighbours, three
    // component scans with 26-neighbour walks, two
    // leaf-decay scans), and the live `fix_chunk`
    // closure pays a `block_at` index computation
    // plus a HashMap lookup per read -- hundreds
    // of thousands of hashed reads per generated
    // chunk, repeated per cascade iteration. The
    // domain
    // every pass can name is x/z in -1..=16 (border
    // neighbours) and y in MIN_Y..=top_y + 1
    // (below the lowest scanned cell, above the
    // highest), so one read per domain cell is
    // exact: same names, same issues, no re-reads.
    let height = (top_y - MIN_Y + 2) as usize;
    let mut grid: Vec<&'static str> =
        Vec::with_capacity(height * 18 * 18);
    for y in MIN_Y..=top_y + 1 {
        for lx in -1..=16i32 {
            for lz in -1..=16i32 {
                grid.push(name_fn(lx, y, lz));
            }
        }
    }
    let name = |lx: i32, y: i32, lz: i32| -> &'static str {
        grid[(((y - MIN_Y) as usize * 18
            + (lx + 1) as usize) * 18)
            + (lz + 1) as usize]
    };
    let mut issues = Vec::new();
    // Category bitmask per scanned cell, filled by
    // the main scan below (which already visits
    // every scanned cell and already pays the
    // air/inert test): bit 0 = log, 1 = leaves,
    // 2 = mushroom/fungus cap, 3 = decay-conducting
    // leaf block (leaves except `mangrove_roots`).
    // The component and leaf-decay passes used to
    // re-classify every scanned cell by string
    // (`is_log`/`is_leaves`/`is_cap` suffix and
    // exact-match chains) in three category scans
    // plus two decay scans -- five full string
    // classifications per cell per audit, per
    // generated chunk and per `fix_chunk` cascade
    // iteration, almost all of them on air/bulk
    // terrain. Air and audit-inert names are none
    // of log/leaves/cap (the inert regression test
    // pins each floating unsupported, which a
    // log/leaves/cap member would flag), so their
    // mask stays 0 without a classification; every
    // other name is classified exactly once here.
    // Traversal, support and issue order in the
    // passes below are unchanged: they read the
    // same truth values from the mask.
    let scan_cells =
        (top_y - MIN_Y) as usize * 16 * 16;
    let cell_idx = |x: i32, y: i32, z: i32| {
        (((y - MIN_Y - 1) as usize * 16)
            + x as usize) * 16 + z as usize
    };
    let mut cats = vec![0u8; scan_cells];
    for y in MIN_Y + 1..=top_y {
        for lx in 0..16i32 {
            for lz in 0..16i32 {
                let s = name(lx, y, lz);
                if is_air(s) || is_audit_inert(s) {
                    // Inert bulk (stone/dirt/water/...):
                    // no main-scan arm can flag it, so
                    // skip the neighbour reads and the
                    // whole arm chain. Component/decay
                    // passes below still classify it
                    // themselves (never log/leaves/cap).
                    continue;
                }
                let mut cat_bits = 0u8;
                if is_log(s) {
                    cat_bits |= 1;
                }
                if is_leaves(s) {
                    cat_bits |= 2;
                    if s != "mangrove_roots" {
                        cat_bits |= 8;
                    }
                }
                if is_cap(s) {
                    cat_bits |= 4;
                }
                cats[cell_idx(lx, y, lz)] = cat_bits;
                let below = name(lx, y - 1, lz);
                let above = name(lx, y + 1, lz);
                let border = lx == 0 || lx == 15 || lz == 0 || lz == 15;
                let horiz = [name(lx + 1, y, lz), name(lx - 1, y, lz),
                             name(lx, y, lz + 1), name(lx, y, lz - 1)];
                let kind = if is_gravity(s) {
                    // Falling blocks (sand/gravel/powder snow/anvil/
                    // dragon egg/concrete powder) need a sturdy
                    // face below, not just any non-air block.
                    (!is_sturdy(below) && below != s)
                        .then_some(IssueKind::GravityFloating)
                } else if is_log(s) || is_leaves(s) || is_cap(s) {
                    // Component pass below: a whole detached trunk
                    // or canopy is floating even though every block
                    // touches its neighbour (the old lone-block test
                    // passed a canopy whose trunk was cut away).
                    None
                } else if matches!(s, "short_grass" | "fern" | "deadbush"
                                   | "dead_bush"
                                   | "sweet_berry_bush" | "brown_mushroom"
                                   | "red_mushroom" | "pink_petals"
                                   | "azalea" | "flowering_azalea"
                                   | "small_dripleaf_block" | "small_dripleaf" | "moss_carpet"
                                   | "pale_moss_carpet" | "leaf_litter"
                                   | "bush" | "short_dry_grass"
                                   | "tall_dry_grass")
                    || is_flower(s)
                    // Exact-match exclusion: bamboo_sapling
                    // belongs to the bamboo arm below (sand/
                    // gravel are valid bamboo soil); captured
                    // here it was SOIL-only, so fix_chunk
                    // deleted generated bamboo saplings on
                    // sand/gravel. potted_bamboo_sapling
                    // still lands here (pot rule inside).
                    || (s.ends_with("_sapling")
                        && s != "bamboo_sapling")
                {
                    let ok = if s.starts_with("potted_") {
                        // Flower pot: any sturdy floor (table,
                        // planks), not soil — `potted_*_sapling`
                        // matched the sapling suffix and village
                        // pots were pruned.
                        is_sturdy(below)
                    } else if matches!(s, "deadbush" | "dead_bush") {
                        matches!(below, "sand" | "red_sand" | "terracotta"
                                 | "hardened_clay")
                            || SOIL.contains(&below)
                    } else if matches!(s, "moss_carpet"
                                       | "pale_moss_carpet" | "leaf_litter") {
                        is_solid(below)
                    } else if matches!(s, "brown_mushroom"
                                       | "red_mushroom") {
                        SOIL.contains(&below)
                            || matches!(below, "stone" | "deepslate"
                                        | "netherrack" | "sculk"
                                        | "soul_soil")
                    } else if matches!(s, "small_dripleaf_block"
                                       | "small_dripleaf") {
                        SOIL.contains(&below) || below == "clay"
                    } else {
                        SOIL.contains(&below)
                    };
                    (!ok).then_some(IssueKind::UnsupportedPlant)
                } else if s == "cactus_flower" {
                    // Grows on top of cactus (block_tick
                    // column_grow stamps it there); soil
                    // below is not support.
                    (below != "cactus")
                        .then_some(IssueKind::UnsupportedPlant)
                } else if matches!(s, "tall_grass" | "large_fern"
                                   | "sunflower" | "lilac" | "rose_bush"
                                   | "peony" | "pitcher_plant") {
                    (below != s && !SOIL.contains(&below))
                        .then_some(IssueKind::UnsupportedPlant)
                } else if s == "snow_layer" {
                    (!is_sturdy(below) || below == "snow_layer")
                        .then_some(IssueKind::UnsupportedPlant)
                } else if s == "cactus" {
                    // Adjacent *sturdy* block breaks cactus; a
                    // neighbouring flower/grass does not (the old
                    // is_solid test removed cactus next to grass).
                    (!matches!(below, "sand" | "red_sand" | "cactus")
                     || horiz.iter().any(|n| is_sturdy(n)))
                        .then_some(IssueKind::UnsupportedPlant)
                } else if matches!(s, "reeds" | "sugar_cane") {
                    (!matches!(below, "reeds" | "sugar_cane")
                     && (!SOIL.contains(&below)
                         && !matches!(below, "sand" | "red_sand" | "clay")
                         || (!border && ![(1, 0), (-1, 0), (0, 1), (0, -1)]
                             .iter().any(|&(dx, dz)| {
                                 crate::live48::fluid_predicate::bedrock_is_water_or_flowing_water(name(lx + dx, y - 1, lz + dz))
                             }))))
                        .then_some(IssueKind::UnsupportedPlant)
                } else if s == "bamboo" || s == "bamboo_sapling" {
                    (!bamboo_soil_ok(below))
                        .then_some(IssueKind::UnsupportedPlant)
                } else if matches!(s, "seagrass" | "kelp"
                                   | "kelp_plant" | "tall_seagrass")
                    || (s.ends_with("_coral") && !s.starts_with("dead_"))
                    || (s.ends_with("_coral_fan")
                        && !s.starts_with("dead_"))
                    || (s.ends_with("_coral_wall_fan")
                        && !s.starts_with("dead_"))
                {
                    // Dry-seagrass bug + floating underwater plant:
                    // live underwater flora needs water at/above it
                    // (below sea level) and a sturdy block, soil,
                    // sand/gravel or its own stalk below. A kelp
                    // column mid-water passed the old test.
                    let supported = is_sturdy(below) || below == s
                        || matches!(below, "kelp" | "kelp_plant"
                            | "seagrass" | "tall_seagrass")
                        || s.ends_with("_coral_wall_fan")
                            && horiz.iter().any(|n| is_sturdy(n));
                    (y >= SEA_LEVEL || !supported)
                        .then_some(IssueKind::DryUnderwater)
                } else if s.starts_with("dead_")
                    && (s.ends_with("_coral")
                        || s.ends_with("_coral_fan")
                        || s.ends_with("_coral_wall_fan"))
                {
                    // Dead coral is exempt from the dry test
                    // (it survives out of water) but still
                    // needs support: sturdy below, or a
                    // sturdy wall for the wall fan. Floating
                    // dead coral passed before.
                    let ok = is_sturdy(below)
                        || (s.ends_with("_coral_wall_fan")
                            && (border
                                || horiz.iter()
                                    .any(|n| is_sturdy(n))));
                    (!ok).then_some(IssueKind::AdjacentUnsupported)
                } else if s == "sea_pickle" {
                    // Pickles generate on coral blocks / sand /
                    // gravel under water; a pickle in mid-water or
                    // above sea level is a placement bug.
                    (y >= SEA_LEVEL
                     || !(is_sturdy(below)))
                        .then_some(IssueKind::DryUnderwater)
                } else if s.ends_with("_coral_block")
                    && !s.starts_with("dead_")
                {
                    (y >= SEA_LEVEL).then_some(IssueKind::DryUnderwater)
                } else if matches!(s, "waterlily" | "lily_pad"
                                   | "frogspawn") {
                    (!crate::live48::fluid_predicate::bedrock_is_water_or_flowing_water(below)).then_some(IssueKind::DryUnderwater)
                } else if s == "vine" {
                    // Vine clings to a sturdy side face, hangs
                    // from a sturdy ceiling (`up` face, in
                    // VEG_VINE) or from vine above; resting on
                    // the ground is not support. The ceiling
                    // arm was missing, so a vine column hanging
                    // under a canopy/overhang with no side
                    // contact was flagged and `fix_chunk`
                    // pruned its top cell (then the next on
                    // the following pass).
                    let ok = border
                        || horiz.iter().any(|n| is_sturdy(n))
                        || is_sturdy(above)
                        || above == "vine";
                    (!ok).then_some(IssueKind::HangingUnsupported)
                } else if s == "cocoa" {
                    // Cocoa only grows on the side of jungle log/wood.
                    let ok = border || horiz.iter().any(|n|
                        matches!(*n, "jungle_log" | "jungle_wood"
                            | "stripped_jungle_log"
                            | "stripped_jungle_wood"));
                    (!ok).then_some(IssueKind::HangingUnsupported)
                } else if s == "bee_nest" || s == "beehive" {
                    // Generated nests hang under / sit against the
                    // trunk or canopy; a nest in open air is a
                    // decorator that lost its tree.
                    let ok = border || is_log(above) || is_leaves(above)
                        || horiz.iter().any(|n| is_log(n) || is_leaves(n))
                        || is_sturdy(below);
                    (!ok).then_some(IssueKind::HangingUnsupported)
                } else if matches!(s, "cave_vines" | "cave_vines_plant"
                                   | "cave_vines_body_with_berries"
                                   | "cave_vines_head_with_berries"
                                   | "weeping_vines" | "weeping_vines_plant"
                                   | "hanging_roots"
                                   | "spore_blossom" | "pale_hanging_moss")
                {
                    // Hanging families: sturdy block (or the same
                    // plant) directly above. Side/below contact
                    // does not hold them up.
                    let ok = is_sturdy(above) || above == s
                        || matches!(above, "cave_vines" | "cave_vines_plant"
                            | "cave_vines_body_with_berries"
                            | "cave_vines_head_with_berries"
                            | "weeping_vines" | "weeping_vines_plant"
                            | "rooted_dirt" | "dirt_with_roots"
                            | "pale_oak_leaves" | "pale_oak_log");
                    (!ok).then_some(IssueKind::HangingUnsupported)
                } else if matches!(s, "twisting_vines"
                                   | "twisting_vines_plant") {
                    let ok = matches!(below, "twisting_vines"
                                      | "twisting_vines_plant")
                        || matches!(below, "warped_nylium"
                            | "warped_wart_block" | "netherrack"
                            | "soul_soil" | "soul_sand");
                    (!ok).then_some(IssueKind::UnsupportedPlant)
                } else if matches!(s, "torch" | "soul_torch"
                                   | "redstone_torch"
                                   | "unlit_redstone_torch"
                                   | "colored_torch_blue"
                                   | "colored_torch_green"
                                   | "colored_torch_purple"
                                   | "colored_torch_red" | "lever"
                                   | "tripwire_hook")
                {
                    // EXBY's floating village torches: a torch/lever
                    // needs a sturdy floor or wall face. Name-only
                    // audit cannot read facing, so any sturdy
                    // neighbour (floor/wall) passes; open air fails.
                    let ok = border || is_sturdy(below)
                        || horiz.iter().any(|n| is_sturdy(n));
                    (!ok).then_some(IssueKind::HangingUnsupported)
                } else if s == "lantern" || s == "soul_lantern" {
                    // Standing on a floor or hanging from a ceiling.
                    let ok = is_sturdy(below) || is_sturdy(above);
                    (!ok).then_some(IssueKind::HangingUnsupported)
                } else if s.ends_with("_wall_sign")
                    || s == "wall_sign"
                    || s == "ladder" || s.ends_with("_button")
                {
                    let ok = border
                        || horiz.iter().any(|n| is_sturdy(n))
                        || (s.ends_with("_button")
                            && (is_sturdy(below) || is_sturdy(above)));
                    (!ok).then_some(IssueKind::HangingUnsupported)
                } else if s.ends_with("_hanging_sign")
                    || s == "hanging_sign" {
                    let ok = is_sturdy(above)
                        || horiz.iter().any(|n| is_sturdy(n));
                    (!ok).then_some(IssueKind::HangingUnsupported)
                // Remaining `_sign` here is the
                // standing form (`oak_sign` /
                // bare `standing_sign`): wall and
                // hanging signs are captured by
                // the two arms above. The old
                // `_standing_sign` suffix matched
                // neither spelling, so a floating
                // standing sign passed the audit.
                } else if s.ends_with("_sign")
                    || s.ends_with("_carpet")
                    || s.ends_with("_pressure_plate")
                    || matches!(s, "rail" | "golden_rail"
                        | "detector_rail" | "activator_rail"
                        | "flower_pot" | "turtle_egg" | "sniffer_egg"
                        | "cake" | "candle_cake" | "decorated_pot"
                        | "brewing_stand")
                    || s.ends_with("_bed")
                    // Coloured candle cakes end
                    // `_candle_cake`, not `_candle`:
                    // the old `_candle && !_candle_cake`
                    // test could never match them (a
                    // name cannot end in both), so a
                    // floating `white_candle_cake`
                    // passed while plain `candle_cake`
                    // above was flagged.
                    || s.ends_with("_candle")
                    || s.ends_with("_candle_cake")
                    || s.ends_with("_skull") || s.ends_with("_head")
                {
                    // Floor-standing attachments: floating rails /
                    // carpets / plates / signs are structure bugs.
                    // (Carpet on a fence/slab still has sturdy below;
                    // moss/pale-moss carpet handled as plants above
                    // only via SOIL test — they also end _carpet,
                    // so this arm must stay after that one, which
                    // it is: plant arm matches them first.)
                    let wall_head = (s.ends_with("_skull")
                        || s.ends_with("_head"))
                        && horiz.iter().any(|n| is_sturdy(n));
                    (!is_sturdy(below) && !wall_head)
                        .then_some(IssueKind::AdjacentUnsupported)
                } else if s == "resin_clump" {
                    let ok = border
                        || horiz.iter().chain([&above, &below])
                            .any(|n| matches!(*n, "pale_oak_log"
                                | "pale_oak_wood" | "pale_oak_leaves"
                                | "creaking_heart"));
                    (!ok).then_some(IssueKind::AdjacentUnsupported)
                } else if s == "mangrove_propagule" {
                    (!is_leaves(above) && above != "mangrove_propagule"
                     && !SOIL.contains(&below)
                     && !matches!(below, "sand" | "clay" | "mud"))
                        .then_some(IssueKind::UnsupportedPlant)
                } else if s == "pointed_dripstone" {
                    (above != "dripstone_block"
                     && below != "dripstone_block"
                     && above != "pointed_dripstone"
                     && below != "pointed_dripstone"
                     && !is_sturdy(above) && !is_sturdy(below))
                        .then_some(IssueKind::AdjacentUnsupported)
                } else if matches!(s, "glow_lichen" | "sculk_vein") {
                    (!border
                     && !horiz.iter().any(|n| is_sturdy(n))
                     && !is_sturdy(above) && !is_sturdy(below))
                        .then_some(IssueKind::AdjacentUnsupported)
                } else if s.ends_with("_amethyst_bud")
                    || s == "amethyst_cluster"
                {
                    let adjacent = horiz.iter().chain([&above, &below])
                        .any(|n| *n == "amethyst_block"
                             || *n == "budding_amethyst");
                    (!border && !adjacent)
                        .then_some(IssueKind::AdjacentUnsupported)
                } else if matches!(s, "chorus_plant" | "chorus_flower") {
                    (below != "end_stone" && below != "chorus_plant"
                     && !horiz.iter().any(|n| *n == "chorus_plant"))
                        .then_some(IssueKind::UnsupportedPlant)
                } else if s == "nether_wart" {
                    (below != "soul_sand")
                        .then_some(IssueKind::UnsupportedPlant)
                } else if matches!(s, "crimson_fungus" | "warped_fungus"
                                   | "crimson_roots" | "warped_roots"
                                   | "nether_sprouts") {
                    (!matches!(below, "crimson_nylium" | "warped_nylium"
                               | "netherrack" | "soul_soil"
                               | "soul_sand"))
                        .then_some(IssueKind::UnsupportedPlant)
                } else if s == "wall_banner"
                    || s.ends_with("_wall_banner") {
                    let ok = border
                        || horiz.iter().any(|n| is_sturdy(n));
                    (!ok).then_some(IssueKind::HangingUnsupported)
                } else if s == "lightning_rod" {
                    // Attaches to any sturdy face.
                    let ok = border || is_sturdy(below)
                        || is_sturdy(above)
                        || horiz.iter().any(|n| is_sturdy(n));
                    (!ok).then_some(IssueKind::AdjacentUnsupported)
                } else if s == "creaking_heart" {
                    // Generated embedded in a pale-oak trunk:
                    // a log neighbour or a sturdy floor. A
                    // lone floating heart is a lost tree.
                    let ok = border || is_sturdy(below)
                        || horiz.iter().chain([&above])
                            .any(|n| is_log(n));
                    (!ok).then_some(IssueKind::AdjacentUnsupported)
                } else if matches!(s, "big_dripleaf"
                                   | "big_dripleaf_stem") {
                    // Leaf rests on its stem (the old arm
                    // flagged that legit column); a stem
                    // rests on stem/soil/clay/water, and a
                    // floating stem had no arm at all.
                    (!matches!(below, "big_dripleaf"
                               | "big_dripleaf_stem")
                     && !SOIL.contains(&below)
                     && below != "clay" && !crate::live48::fluid_predicate::bedrock_is_water_or_flowing_water(below))
                        .then_some(IssueKind::UnsupportedPlant)
                } else if matches!(s, "wheat" | "carrots" | "potatoes"
                                   | "beetroot" | "melon_stem"
                                   | "pumpkin_stem" | "torchflower_crop"
                                   | "pitcher_crop")
                {
                    // Village farm crops had no arm at all: a
                    // crop whose farmland was carved/clipped
                    // away floated through fix_chunk. Vanilla
                    // crops survive only on farmland (pitcher
                    // crop's upper half on its lower half).
                    (below != "farmland"
                     && !(s == "pitcher_crop" && below == s))
                        .then_some(IssueKind::UnsupportedPlant)
                } else if matches!(s, "sculk_sensor"
                                   | "calibrated_sculk_sensor"
                                   | "sculk_shrieker" | "sculk_catalyst"
                                   | "redstone_wire" | "powered_repeater"
                                   | "unpowered_repeater"
                                   | "powered_comparator"
                                   | "unpowered_comparator"
                                   | "daylight_detector"
                                   | "daylight_detector_inverted"
                                   | "standing_banner"
                                   | "campfire" | "soul_campfire" | "bed")
                {
                    // Floor attachments with no arm before:
                    // deep-dark sculk devices, temple/village
                    // redstone, banners, campfires and beds
                    // all need a sturdy floor in vanilla.
                    (!is_sturdy(below))
                        .then_some(IssueKind::AdjacentUnsupported)
                } else if s.ends_with("_door")
                    && !s.ends_with("_trapdoor") {
                    // Lower half on a sturdy floor, upper half
                    // on the lower half (name-only: any door
                    // below counts, species/state unread;
                    // trapdoors have their own arm below —
                    // `_trapdoor` also ends in `_door`).
                    (!is_sturdy(below)
                     && !(below.ends_with("_door")
                          && !below.ends_with("_trapdoor")))
                        .then_some(IssueKind::AdjacentUnsupported)
                } else if s.contains("trapdoor") {
                    // Name-only audit cannot read facing/half:
                    // any sturdy neighbour (floor, wall or
                    // ceiling mount) passes, open air fails.
                    let ok = border || is_sturdy(below)
                        || is_sturdy(above)
                        || horiz.iter().any(|n| is_sturdy(n));
                    (!ok).then_some(IssueKind::AdjacentUnsupported)
                } else if matches!(s, "bell" | "end_rod") {
                    // Bell mounts floor/ceiling/wall; end rod
                    // points from any sturdy face. Open air
                    // is a structure that lost its mount.
                    let ok = border || is_sturdy(below)
                        || is_sturdy(above)
                        || horiz.iter().any(|n| is_sturdy(n));
                    (!ok).then_some(IssueKind::HangingUnsupported)
                } else if s == "tripwire" || s == "trip_wire" {
                    // Jungle-temple string spans air between
                    // its hooks: a tripwire/hook neighbour is
                    // support, a sturdy floor also passes.
                    // (Bedrock registry name: `trip_wire`.)
                    let ok = border || is_sturdy(below)
                        || horiz.iter().any(|n| matches!(*n,
                            "tripwire" | "trip_wire"
                            | "tripwire_hook"));
                    (!ok).then_some(IssueKind::AdjacentUnsupported)
                } else if s == "chain" {
                    // Bastion/mineshaft chains hang from a
                    // sturdy ceiling or the chain above, stand
                    // on a sturdy floor / chain below, or run
                    // horizontally between chain/wall cells.
                    let ok = is_sturdy(above) || above == "chain"
                        || is_sturdy(below) || below == "chain"
                        || horiz.iter().any(|n| *n == "chain"
                            || is_sturdy(n));
                    (!ok).then_some(IssueKind::HangingUnsupported)
                } else if s == "scaffolding" {
                    // Generous name-only rule (vanilla support
                    // distance is state this audit cannot
                    // read): sturdy floor, scaffolding below,
                    // a wall it hangs on, or a scaffolding
                    // neighbour it bridges from. A lone
                    // floating cell still fails.
                    let ok = is_sturdy(below)
                        || below == "scaffolding"
                        || horiz.iter().any(|n| *n == "scaffolding"
                            || is_sturdy(n));
                    (!ok).then_some(IssueKind::AdjacentUnsupported)
                } else if matches!(s, "fire" | "soul_fire") {
                    // Ruined-portal / fortress fire had no
                    // arm: a flame whose floor was carved
                    // away floated through fix_chunk. Generous
                    // name-only rule (flammability/infiniburn
                    // tables are not read here): a sturdy
                    // floor (netherrack, soul soil, brick) or
                    // a log/leaves neighbour it is burning
                    // against passes; open air fails.
                    let ok = is_sturdy(below)
                        || horiz.iter().chain([&above])
                            .any(|n| is_log(n) || is_leaves(n));
                    (!ok).then_some(IssueKind::HangingUnsupported)
                } else if matches!(s, "portal" | "nether_portal"
                                   | "end_portal" | "end_gateway")
                {
                    // Portal cells survive only inside their
                    // frame: an obsidian / end-portal-frame /
                    // bedrock neighbour, or another portal
                    // cell of the same sheet (interior cells
                    // touch only portal). A lone fragment
                    // left by clipping is flagged; border
                    // cells get the benefit of the doubt
                    // (frame may sit in the neighbour chunk).
                    // Bedrock registry name: `portal`.
                    let frame = match s {
                        "end_portal" => "end_portal_frame",
                        "end_gateway" => "bedrock",
                        _ => "obsidian",
                    };
                    let ok = border
                        || horiz.iter().chain([&above, &below])
                            .any(|n| *n == frame || *n == s
                                || *n == "crying_obsidian");
                    (!ok).then_some(IssueKind::AdjacentUnsupported)
                } else if s == "bubble_column" {
                    // Ocean bubble columns chain from soul
                    // sand / magma (Bedrock: `magma`) through
                    // water; a column cell with no water,
                    // column or source block above/below is
                    // a clipped fragment.
                    let ok = matches!(below, "bubble_column"
                                      | "soul_sand" | "magma"
                                      | "magma_block")
                        || crate::live48::fluid_predicate::bedrock_is_water_or_flowing_water(below)
                        || above == "bubble_column"
                        || crate::live48::fluid_predicate::bedrock_is_water_or_flowing_water(above);
                    (!ok).then_some(IssueKind::DryUnderwater)
                } else if matches!(s, "web" | "cobweb"
                                   | "frame" | "glow_frame")
                {
                    // Mineshaft/stronghold webs and structure
                    // item frames (Bedrock: `web`, `frame`,
                    // `glow_frame`) attach to a sturdy face
                    // on some side; name-only audit cannot
                    // read facing, so any sturdy neighbour
                    // passes and a lone floating cell fails.
                    let ok = border || is_sturdy(below)
                        || is_sturdy(above)
                        || horiz.iter().any(|n| is_sturdy(n));
                    (!ok).then_some(IssueKind::HangingUnsupported)
                } else if is_connector(s) {
                    // Fences, fence gates, walls, glass
                    // panes and iron bars had no arm: a
                    // lone cell left by structure clipping
                    // floated through fix_chunk. Generous
                    // name-only rule (connection state is
                    // unread): a sturdy neighbour on any
                    // side (ground, window frame, ceiling)
                    // or another connector neighbour
                    // (fence run, gate between fences,
                    // stacked wall/pane/bars) passes;
                    // open air fails. Border cells get the
                    // benefit of the doubt (the run may
                    // continue in the neighbour chunk).
                    let ok = border || is_sturdy(below)
                        || is_sturdy(above)
                        || is_connector(below)
                        || is_connector(above)
                        || horiz.iter().any(|n| is_sturdy(n)
                            || is_connector(n));
                    (!ok).then_some(IssueKind::AdjacentUnsupported)
                } else {
                    None
                };
                if let Some(kind) = kind {
                    issues.push(Issue { lx, y, lz, kind });
                }
            }
        }
    }
    // Component pass: detached trunk / canopy. Connectivity is
    // 26-neighbour because fancy/acacia/cherry branch logs and
    // random-spread mangrove leaves touch the trunk only
    // diagonally. A component touching the chunk border is
    // exempt — its trunk/ground may live in the neighbour chunk.
    let in_bounds = |x: i32, y: i32, z: i32| {
        (0..16).contains(&x) && (0..16).contains(&z)
            && y > MIN_Y && y <= top_y
    };
    // Categories: 0 = log, 1 = leaves, 2 = mushroom/
    // fungus cap; membership is the `cats` bit
    // `1 << cat` filled by the main scan.
    // Visited/reached marks for the component and
    // leaf-decay passes are one dense bool array
    // indexed by scanned cell, cleared between
    // passes, not hashed coordinate sets or a fresh
    // allocation per category: this audit runs per
    // generated chunk and per `fix_chunk` cascade
    // iteration, and the old `HashSet`/`HashMap`
    // hashed every scanned cell in each of the
    // three category scans (the `seen.contains`
    // check ran before the member test, so even
    // air/stone cells paid a hash). Marking still
    // happens on pop (component) / on enqueue
    // (decay), so traversal order and the emitted
    // issue order are unchanged.
    let mut seen = vec![false; scan_cells];
    for cat in [0u8, 1, 2] {
        seen.fill(false);
        for y in MIN_Y + 1..=top_y {
            for lx in 0..16i32 {
                for lz in 0..16i32 {
                    let idx = cell_idx(lx, y, lz);
                    if cats[idx] & (1 << cat) == 0
                        || seen[idx]
                    {
                        continue;
                    }
                    let mut stack = vec![(lx, y, lz)];
                    let mut cells = Vec::new();
                    let (mut border_touch, mut supported) = (false, false);
                    while let Some((x, cy, z)) = stack.pop() {
                        let idx = cell_idx(x, cy, z);
                        if seen[idx] {
                            continue;
                        }
                        seen[idx] = true;
                        cells.push((x, cy, z));
                        if x == 0 || x == 15 || z == 0 || z == 15 {
                            border_touch = true;
                        }
                        if cat == 0 {
                            let below = name(x, cy - 1, z);
                            // Ground/structure under any log, a
                            // mangrove root column, or a beam end
                            // embedded in a sturdy wall.
                            if (is_sturdy(below) && !is_log(below)
                                && !is_leaves(below))
                                || below == "mangrove_roots"
                                || [(1, 0), (-1, 0), (0, 1), (0, -1)]
                                    .iter().any(|&(dx, dz)| {
                                        let n = name(x + dx, cy, z + dz);
                                        is_sturdy(n) && !is_log(n)
                                            && !is_leaves(n)
                                    })
                            {
                                supported = true;
                            }
                        }
                        if cat == 2 {
                            // Cap support besides a stem/trunk
                            // neighbour (scan below): terrain
                            // wart resting on nylium/netherrack,
                            // a ceiling blob, or a bastion wall.
                            let below = name(x, cy - 1, z);
                            let above = name(x, cy + 1, z);
                            if (is_sturdy(below) && !is_cap(below))
                                || (is_sturdy(above)
                                    && !is_cap(above))
                                || [(1, 0), (-1, 0), (0, 1), (0, -1)]
                                    .iter().any(|&(dx, dz)| {
                                        let n = name(x + dx, cy, z + dz);
                                        is_sturdy(n) && !is_cap(n)
                                    })
                            {
                                supported = true;
                            }
                        }
                        for dx in -1..=1 {
                            for dy in -1..=1 {
                                for dz in -1..=1 {
                                    if dx == 0 && dy == 0 && dz == 0 {
                                        continue;
                                    }
                                    let (nx, ny, nz) =
                                        (x + dx, cy + dy, z + dz);
                                    if !in_bounds(nx, ny, nz) {
                                        continue;
                                    }
                                    let n_idx =
                                        cell_idx(nx, ny, nz);
                                    if cat != 0
                                        && cats[n_idx] & 1 != 0
                                    {
                                        supported = true;
                                    }
                                    if cats[n_idx] & (1 << cat)
                                        != 0
                                    {
                                        stack.push((nx, ny, nz));
                                    }
                                }
                            }
                        }
                    }
                    if !supported && !border_touch {
                        let kind = match cat {
                            0 => IssueKind::FloatingLog,
                            1 => IssueKind::FloatingLeaves,
                            _ => IssueKind::AdjacentUnsupported,
                        };
                        for (x, cy, z) in cells {
                            issues.push(Issue { lx: x, y: cy, lz: z, kind });
                        }
                    }
                }
            }
        }
    }
    // Leaf-decay distance (vanilla): leaves more than 7 steps
    // (6-neighbour, through leaves) from any log decay. Giant
    // spruce/jungle canopies placed tips beyond that; prune
    // them here so they never render floating. Canopy overhang
    // is only stamped into the trunk's chunk, so border leaves
    // with no in-chunk log within 7 are decay, not overhang.
    // `mangrove_roots` is not a leaves block: it has no distance
    // property, never decays, and does not conduct distance
    // (Horizon `leaf_distance` is None for it) — a root column
    // hanging >7 below the trunk must survive this pass.
    {
        use std::collections::VecDeque;
        // Only reachability was ever read from the
        // old distance map (the distance itself rides
        // in the queue), so the shared dense bool
        // array is exact and hash-free. Log seeds are
        // `cats` bit 0, conducting leaf blocks bit 3.
        seen.fill(false);
        let reached = &mut seen;
        let mut queue: VecDeque<((i32, i32, i32), u32)> = VecDeque::new();
        for y in MIN_Y + 1..=top_y {
            for lx in 0..16i32 {
                for lz in 0..16i32 {
                    if cats[cell_idx(lx, y, lz)] & 1 != 0 {
                        queue.push_back(((lx, y, lz), 0));
                    }
                }
            }
        }
        while let Some((pos, d)) = queue.pop_front() {
            if d >= 7 {
                continue;
            }
            for (dx, dy, dz) in [(1, 0, 0), (-1, 0, 0), (0, 1, 0),
                                  (0, -1, 0), (0, 0, 1), (0, 0, -1)] {
                let n = (pos.0 + dx, pos.1 + dy, pos.2 + dz);
                if in_bounds(n.0, n.1, n.2)
                    && cats[cell_idx(n.0, n.1, n.2)] & 8 != 0
                    && !reached[cell_idx(n.0, n.1, n.2)]
                {
                    reached[cell_idx(n.0, n.1, n.2)] = true;
                    queue.push_back((n, d + 1));
                }
            }
        }
        for y in MIN_Y + 1..=top_y {
            for lx in 0..16i32 {
                for lz in 0..16i32 {
                    if cats[cell_idx(lx, y, lz)] & 8 != 0
                        && !reached[cell_idx(lx, y, lz)]
                    {
                        issues.push(Issue {
                            lx, y, lz, kind: IssueKind::FloatingLeaves,
                        });
                    }
                }
            }
        }
    }
    // One issue per (cell, kind): a detached canopy is flagged
    // by both the component pass and the decay pass, which
    // double-counted metrics and `fix_chunk` removals.
    let mut seen: HashSet<(i32, i32, i32, IssueKind)> = HashSet::new();
    issues.retain(|i| seen.insert((i.lx, i.y, i.lz, i.kind)));
    issues
}

// ---------------------------------------------------------------------------
// Chunk metrics + fix pass
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct ChunkMetrics {
    pub issues: usize,
    pub gravity_floating: usize,
    pub dry_underwater: usize,
    pub unsupported_plants: usize,
    pub floating_logs: usize,
    pub floating_leaves: usize,
    pub hanging_unsupported: usize,
    pub adjacent_unsupported: usize,
    /// Ore block counts by short name (incl. deepslate variants
    /// folded into the base ore name).
    pub ores: HashMap<&'static str, usize>,
    pub logs: usize,
    pub leaves: usize,
    /// Air fraction below the surface height (cave volume proxy).
    pub cave_air_fraction: f64,
}

fn short(name: &str) -> &'static str {
    // Interned once per distinct short name for the
    // process. `name_map` runs on every `audit_chunk`
    // and once per `fix_chunk` (the latter live per
    // generated chunk), so leaking
    // here per call -- as this did, despite the old
    // comment claiming a caller cache that did not
    // exist -- leaked one string per distinct runtime
    // id per call, unbounded over a server's life.
    // The cache bounds the leak to distinct block
    // names (<= 1253), as originally claimed.
    let s = name.strip_prefix("minecraft:").unwrap_or(name);
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<HashMap<String, &'static str>>> =
        std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(
        || std::sync::Mutex::new(HashMap::new()));
    let mut guard = cache.lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(&cached) = guard.get(s) {
        return cached;
    }
    let leaked: &'static str =
        Box::leak(s.to_string().into_boxed_str());
    guard.insert(s.to_string(), leaked);
    leaked
}

fn name_map(chunk: &ChunkData) -> HashMap<i32, &'static str> {
    let reg = registry();
    let mut map: HashMap<i32, &'static str> = HashMap::new();
    // Stored blocks come in long same-id runs (air
    // above the surface, stone/deepslate below), and
    // this runs once per `audit_chunk` / `fix_chunk`
    // on every stored block. A consecutive repeat is
    // already in the map from its run's first cell,
    // so skip it instead of paying a HashMap entry
    // hash per cell; non-consecutive repeats still
    // go through `entry` as before. The resulting
    // map is identical.
    let mut last: Option<i32> = None;
    for &rt in &chunk.blocks {
        if last == Some(rt) {
            continue;
        }
        last = Some(rt);
        map.entry(rt).or_insert_with(|| {
            reg.by_hash.get(&rt).map(|(n, _)| short(n)).unwrap_or("air")
        });
    }
    map
}

pub fn audit_chunk(chunk: &ChunkData) -> ChunkMetrics {
    let names = name_map(chunk);
    let name_of = |lx: i32, y: i32, lz: i32| -> &'static str {
        if !(0..16).contains(&lx) || !(0..16).contains(&lz) {
            return "air";
        }
        names.get(&chunk.block_at(lx, y, lz)).copied().unwrap_or("air")
    };
    // Same column-top cap as `audit_names`: `top_y` is a
    // pub field, and the metrics loop below must not scan
    // past the overworld column on a garbage value.
    let top_y = chunk.top_y.min(MIN_Y + 383);
    let issues = audit_names(name_of, top_y);
    let mut m = ChunkMetrics {
        issues: issues.len(),
        ..Default::default()
    };
    for issue in &issues {
        match issue.kind {
            IssueKind::GravityFloating => m.gravity_floating += 1,
            IssueKind::DryUnderwater => m.dry_underwater += 1,
            IssueKind::UnsupportedPlant => m.unsupported_plants += 1,
            IssueKind::FloatingLog => m.floating_logs += 1,
            IssueKind::FloatingLeaves => m.floating_leaves += 1,
            IssueKind::HangingUnsupported => m.hanging_unsupported += 1,
            IssueKind::AdjacentUnsupported => m.adjacent_unsupported += 1,
        }
    }
    let (mut below_total, mut below_air) = (0usize, 0usize);
    for lx in 0..16i32 {
        for lz in 0..16i32 {
            let h = chunk.heights[(lx * 16 + lz) as usize];
            for y in MIN_Y..=top_y {
                let s = name_of(lx, y, lz);
                if is_log(s) {
                    m.logs += 1;
                } else if is_leaves(s) {
                    m.leaves += 1;
                }
                if s.ends_with("_ore") {
                    let base = s.strip_prefix("deepslate_").unwrap_or(s);
                    *m.ores.entry(base).or_default() += 1;
                }
                if y < h.saturating_sub(2) {
                    below_total += 1;
                    if is_air(s) {
                        below_air += 1;
                    }
                }
            }
        }
    }
    m.cave_air_fraction = if below_total > 0 {
        below_air as f64 / below_total as f64
    } else {
        0.0
    };
    m
}

/// Remove every flagged block (set to air). Returns removed count.
/// Run as the final generation pass; iterate so cascades
/// (plant on a removed floating log, etc.) also clear.
pub fn fix_chunk(chunk: &mut ChunkData) -> usize {
    let air = crate::registry::air_hash();
    // Built once, not per cascade iteration: the
    // loop only ever writes `air`, so every other
    // runtime id present keeps its name, ids that
    // vanish are never looked up again, and `air`
    // itself resolves to "air" either through the
    // map (when already present) or through the
    // closure's default (when the first removal
    // introduces it). Rebuilding re-scanned every
    // stored block (~40k HashMap entries on a
    // surface chunk) plus a `short` mutex/hash per
    // distinct id, up to three extra times per
    // generated chunk, for an identical map.
    let names = name_map(chunk);
    let mut removed = 0;
    for _ in 0..4 {
        let issues = {
            let name_of = |lx: i32, y: i32, lz: i32| -> &'static str {
                if !(0..16).contains(&lx) || !(0..16).contains(&lz) {
                    return "air";
                }
                names.get(&chunk.block_at(lx, y, lz))
                    .copied().unwrap_or("air")
            };
            audit_names(name_of, chunk.top_y)
        };
        if issues.is_empty() {
            break;
        }
        for issue in &issues {
            chunk.set_block(issue.lx, issue.y, issue.lz, air);
            removed += 1;
        }
    }
    removed
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;
    use crate::worldgen::generate_chunk;

    fn grid(cells: &[((i32, i32, i32), &'static str)])
        -> impl Fn(i32, i32, i32) -> &'static str
    {
        let map: HashMap<(i32, i32, i32), &'static str> =
            cells.iter().copied().collect();
        move |x, y, z| map.get(&(x, y, z)).copied().unwrap_or("air")
    }

    fn survives_at(
        cells: &[((i32, i32, i32), &'static str)],
        name: &str, pos: [i32; 3],
    ) -> bool {
        let map: HashMap<(i32, i32, i32), &'static str> =
            cells.iter().copied().collect();
        let block = move |x: i32, y: i32, z: i32| {
            map.get(&(x, y, z)).copied()
        };
        let world = HorizonVegWorld {
            palette: veg_palette(), block: &block,
            height: None, overlay: HashMap::new(),
            writes: Vec::new(),
            effects: HorizonFeatureSideEffects::default(),
            min_y: MIN_Y, max_y: MIN_Y + 383,
            sea_level: SEA_LEVEL, world_seed: 0,
            world_rng: 0, should_freeze: false,
        };
        world.survives(world.palette.defaults[name], pos)
    }

    #[test]
    fn survives_neighbour_free_arms_read_nothing() {
        // Regression (bug + speed): `survives` read
        // below/above/here, then below/above again
        // for sturdy -- five caller reads -- before
        // the air/full/vine verdicts that need no
        // neighbour, computing `pos[1] +- 1` even at
        // an i32 y extreme (overflow for a block
        // that survives anywhere). The duplicate
        // reads also let a stateful caller closure
        // answer name and sturdy for different
        // blocks. Now neighbour-free arms read
        // nothing at any y, and a neighbour arm
        // reads each neighbour exactly once (name
        // and sturdy from the same state id), with
        // no `here` read outside seagrass/coral.
        let reads = std::cell::Cell::new(0usize);
        let block = |_: i32, y: i32, _: i32| {
            reads.set(reads.get() + 1);
            (y == 63).then_some("soul_sand")
        };
        let world = HorizonVegWorld {
            palette: veg_palette(), block: &block,
            height: None, overlay: HashMap::new(),
            writes: Vec::new(),
            effects: HorizonFeatureSideEffects::default(),
            min_y: MIN_Y, max_y: MIN_Y + 383,
            sea_level: SEA_LEVEL, world_seed: 0,
            world_rng: 0, should_freeze: false,
        };
        for (name, pos) in [
            ("air", [0, i32::MAX, 0]),
            ("stone", [0, i32::MIN, 0]),
            ("vine", [0, i32::MAX, 0]),
            ("glow_lichen", [0, i32::MIN, 0]),
        ] {
            assert!(world.survives(
                world.palette.defaults[name], pos),
                "{name} survives anywhere");
        }
        assert_eq!(reads.get(), 0,
                   "neighbour-free arms read nothing");
        // Neighbour arm, verdict unchanged: wart on
        // soul sand survives, on air it does not,
        // each judged from one read per neighbour.
        assert!(world.survives(
            world.palette.defaults["nether_wart"],
            [0, 64, 0]));
        assert_eq!(reads.get(), 2,
                   "below + above, once each, no here");
        assert!(!world.survives(
            world.palette.defaults["nether_wart"],
            [0, 65, 0]));
        assert_eq!(reads.get(), 4);
        // Seagrass still reads its own cell (water
        // here is support) on top of the neighbours.
        assert!(survives_at(
            &[((0, 60, 0), "water")],
            "seagrass", [0, 60, 0]));
        assert!(!survives_at(&[], "seagrass", [0, 60, 0]));
    }

    #[test]
    fn veg_feature_cache_insert_is_bounded() {
        // Regression: VEG_FEATURES / VEG_PLACED_FEATURES
        // keyed by caller-supplied JSON with no cap, so
        // distinct (even whitespace-only variants of one)
        // feature strings retained key + decoded
        // definition for the thread's life, unbounded.
        // Overflow clears, then the working set
        // re-caches; length never exceeds the cap.
        let mut cache: HashMap<String, usize> =
            HashMap::new();
        for i in 0..(VEG_FEATURE_CACHE_CAP * 3 + 7) {
            veg_cache_insert(&mut cache,
                format!("feature-{i}"), i);
            assert!(cache.len() <= VEG_FEATURE_CACHE_CAP,
                    "len {} at {i}", cache.len());
        }
        // The newest entry survives its own insert.
        let last = VEG_FEATURE_CACHE_CAP * 3 + 6;
        assert_eq!(cache.get(&format!("feature-{last}")),
                   Some(&last));
        // Fill exactly to the cap: re-inserting a
        // present key must not clear the working set,
        // while one new key clears down to itself.
        for i in cache.len()..VEG_FEATURE_CACHE_CAP {
            veg_cache_insert(&mut cache,
                format!("fill-{i}"), i);
        }
        assert_eq!(cache.len(), VEG_FEATURE_CACHE_CAP);
        veg_cache_insert(&mut cache,
            format!("feature-{last}"), last);
        assert_eq!(cache.len(), VEG_FEATURE_CACHE_CAP);
        veg_cache_insert(&mut cache,
            "one-new-key".to_string(), 0);
        assert_eq!(cache.len(), 1);
        assert!(cache.contains_key("one-new-key"));
    }

    #[test]
    fn veg_feature_cache_hit_shares_one_decode() {
        // Regression (speed): a cache hit deep-cloned
        // the whole decoded definition on every
        // dispatch (per attempt per chunk), though
        // every consumer only reads it through `&`.
        // Hits now share the one cached decode behind
        // `Rc`: same allocation, refcount bump only.
        // A distinct JSON still decodes separately,
        // and the shared definition still validates
        // through the `&` consumers exactly as the
        // owned clone did.
        let pile = r#"{"type":"minecraft:block_pile","state_provider":{"type":"minecraft:simple","state":{"id":"minecraft:hay_block","properties":{"axis":"y"}}}}"#;
        let first = veg_feature(pile).expect("decode pile");
        let second = veg_feature(pile).expect("cached pile");
        assert!(std::rc::Rc::ptr_eq(&first, &second),
                "cache hit must share, not deep-clone");
        assert!(std::rc::Rc::strong_count(&first) >= 3,
                "cache + both handles hold the decode");
        validate_feature_graph(&second, true)
            .expect("shared pile validates for owner");
        let blob = r#"{"type":"minecraft:block_blob","state":{"id":"minecraft:stone"},"can_place_on":{"type":"minecraft:matching_blocks","blocks":"minecraft:stone"}}"#;
        let other = veg_feature(blob).expect("decode blob");
        assert!(!std::rc::Rc::ptr_eq(&first, &other),
                "distinct JSON, distinct decode");
        let placed_json =
            format!(r#"{{"feature":{pile},"placement":[]}}"#);
        let placed_first = veg_placed_feature(&placed_json)
            .expect("decode placed pile");
        let placed_second = veg_placed_feature(&placed_json)
            .expect("cached placed pile");
        assert!(std::rc::Rc::ptr_eq(
            &placed_first, &placed_second),
            "placed cache hit must share, not deep-clone");
    }

    #[test]
    fn weeping_vine_body_and_head_survive_on_each_other() {
        // Native GrowingPlant: attached cell above may
        // be head or body. Body under a head was the
        // rejection (head name is non-sturdy).
        for name in ["weeping_vines", "weeping_vines_plant"] {
            for above in ["weeping_vines",
                          "weeping_vines_plant",
                          "nether_wart_block"] {
                assert!(survives_at(
                    &[((0, 65, 0), above)], name, [0, 64, 0]),
                    "{name} under {above}");
            }
            assert!(!survives_at(&[], name, [0, 64, 0]),
                    "{name} under air");
            assert!(!survives_at(
                &[((0, 65, 0), "twisting_vines")],
                name, [0, 64, 0]), "{name} under twisting");
        }
    }

    #[test]
    fn sugar_cane_needs_water_beside_ground() {
        // Base on native soil + water at soil level.
        assert!(survives_at(
            &[((0, 62, 0), "sand"), ((1, 62, 0), "water")],
            "sugar_cane", [0, 63, 0]));
        assert!(survives_at(
            &[((0, 62, 0), "mud"),
              ((0, 62, -1), "flowing_water")],
            "sugar_cane", [0, 63, 0]));
        // Dry soil: old soil-only arm admitted this.
        assert!(!survives_at(
            &[((0, 62, 0), "sand")],
            "sugar_cane", [0, 63, 0]));
        // Water beside the cane (one above soil) or
        // diagonally below does not count.
        assert!(!survives_at(
            &[((0, 62, 0), "sand"), ((1, 63, 0), "water")],
            "sugar_cane", [0, 63, 0]));
        assert!(!survives_at(
            &[((0, 63, 0), "sand"), ((1, 62, 0), "water")],
            "sugar_cane", [0, 64, 0]));
        // Non-native soil (shared SOIL only) pops
        // natively even with water beside it.
        assert!(!survives_at(
            &[((0, 62, 0), "farmland"),
              ((1, 62, 0), "water")],
            "sugar_cane", [0, 63, 0]));
        // Stacked cane needs no water (reeds alias too).
        assert!(survives_at(
            &[((0, 63, 0), "sugar_cane")],
            "sugar_cane", [0, 64, 0]));
        assert!(survives_at(
            &[((0, 63, 0), "reeds")],
            "sugar_cane", [0, 64, 0]));
    }

    #[test]
    fn floating_tree_and_dry_seagrass_flagged() {
        let g = grid(&[
            ((8, 80, 8), "oak_log"),
            ((8, 81, 8), "oak_log"),
            ((4, 70, 4), "seagrass"),
            ((5, 60, 5), "sand"),
            ((6, 64, 6), "short_grass"),
            ((7, 64, 7), "grass_block"),
            ((7, 65, 7), "short_grass"),
        ]);
        let issues = audit_names(g, 90);
        let kinds: Vec<IssueKind> = issues.iter().map(|i| i.kind).collect();
        assert!(kinds.contains(&IssueKind::FloatingLog), "{issues:?}");
        assert!(kinds.contains(&IssueKind::DryUnderwater), "{issues:?}");
        assert!(kinds.contains(&IssueKind::GravityFloating), "{issues:?}");
        assert!(kinds.contains(&IssueKind::UnsupportedPlant), "{issues:?}");
        // Both floating trunk logs are flagged, not just the base.
        assert_eq!(issues.len(), 5, "{issues:?}");
    }

    #[test]
    fn audit_java_plant_spellings_flagged_not_sturdy() {
        // Regression: audit arms knew only the
        // Bedrock spellings (reeds/waterlily/
        // deadbush/small_dripleaf_block), so the
        // Java/palette spellings beside them
        // (sugar_cane/lily_pad/dead_bush/
        // small_dripleaf, plus kelp_plant and the
        // cave/weeping/twisting vine bodies) hit no
        // arm: a floating cell passed `audit_names`
        // and `fix_chunk` kept it, and each read as
        // sturdy support in `is_non_sturdy`. A big
        // dripleaf leaf on its stem was flagged
        // (stem was not accepted support) while a
        // floating stem passed. Supported controls
        // stay clean, so legit columns are not
        // pruned by the new arms.
        for name in ["sugar_cane", "lily_pad", "dead_bush",
                     "small_dripleaf", "kelp_plant",
                     "cave_vines_plant",
                     "weeping_vines_plant",
                     "twisting_vines_plant",
                     "big_dripleaf_stem"] {
            assert!(is_non_sturdy(name), "{name} not sturdy");
            let issues = audit_names(
                grid(&[((8, 60, 8), name)]), 90);
            assert_eq!(issues.len(), 1,
                       "floating {name}: {issues:?}");
            assert_eq!((issues[0].lx, issues[0].y,
                        issues[0].lz), (8, 60, 8));
        }
        // Supported: cane on soil with water beside
        // the ground, lily pad on water, dead bush /
        // small dripleaf on soil/clay, kelp body on
        // stone below sea level, vine bodies under
        // stone, twisting body on nylium, dripleaf
        // leaf on stem on clay.
        for cells in [
            vec![((8, 79, 8), "grass_block"),
                 ((9, 79, 8), "water"),
                 ((8, 80, 8), "sugar_cane")],
            vec![((8, 61, 8), "water"),
                 ((8, 62, 8), "lily_pad")],
            vec![((8, 79, 8), "grass_block"),
                 ((8, 80, 8), "dead_bush")],
            vec![((8, 79, 8), "clay"),
                 ((8, 80, 8), "small_dripleaf")],
            vec![((8, 59, 8), "stone"),
                 ((8, 60, 8), "kelp_plant")],
            vec![((8, 81, 8), "stone"),
                 ((8, 80, 8), "cave_vines_plant")],
            vec![((8, 81, 8), "stone"),
                 ((8, 80, 8), "weeping_vines_plant")],
            vec![((8, 79, 8), "warped_nylium"),
                 ((8, 80, 8), "twisting_vines_plant")],
            vec![((8, 78, 8), "clay"),
                 ((8, 79, 8), "big_dripleaf_stem"),
                 ((8, 80, 8), "big_dripleaf")],
        ] {
            let issues = audit_names(grid(&cells), 90);
            assert!(issues.is_empty(),
                    "supported {cells:?}: {issues:?}");
        }
    }

    #[test]
    fn audit_standing_and_bare_signs_flagged_not_sturdy() {
        // Regression: standing signs are `oak_sign`
        // (Java) / bare `standing_sign` (Bedrock),
        // never `*_standing_sign`, so the old suffix
        // matched neither -- a floating standing
        // sign passed `audit_names`/`fix_chunk`, and
        // every sign spelling read as sturdy support
        // in `is_non_sturdy`. Bare Bedrock
        // `wall_sign` / `hanging_sign` likewise
        // missed their arms (`*_wall_sign` /
        // `*_hanging_sign` only).
        for (name, kind) in [
            ("oak_sign", IssueKind::AdjacentUnsupported),
            ("standing_sign",
             IssueKind::AdjacentUnsupported),
            ("oak_wall_sign",
             IssueKind::HangingUnsupported),
            ("wall_sign", IssueKind::HangingUnsupported),
            ("oak_hanging_sign",
             IssueKind::HangingUnsupported),
            ("oak_wall_hanging_sign",
             IssueKind::HangingUnsupported),
            ("hanging_sign",
             IssueKind::HangingUnsupported),
        ] {
            assert!(!is_sturdy(name), "{name} sturdy");
            let issues = audit_names(
                grid(&[((8, 70, 8), name)]), 72);
            assert_eq!(issues.len(), 1, "{name}: {issues:?}");
            assert_eq!(issues[0].kind, kind, "{name}");
            assert_eq!(
                (issues[0].lx, issues[0].y, issues[0].lz),
                (8, 70, 8), "{name}");
        }
        // Supported signs still pass: standing on a
        // floor, wall sign against a wall, hanging
        // sign under a ceiling.
        for cells in [
            vec![((8, 69, 8), "stone"),
                 ((8, 70, 8), "oak_sign")],
            vec![((8, 69, 8), "stone"),
                 ((8, 70, 8), "standing_sign")],
            vec![((9, 70, 8), "stone"),
                 ((8, 70, 8), "wall_sign")],
            vec![((8, 71, 8), "stone"),
                 ((8, 70, 8), "hanging_sign")],
        ] {
            let issues = audit_names(grid(&cells), 72);
            assert!(issues.is_empty(), "{cells:?}: {issues:?}");
        }
        // A sign is not support: sand resting on a
        // (supported) standing sign is floating.
        let issues = audit_names(grid(&[
            ((8, 69, 8), "stone"),
            ((8, 70, 8), "oak_sign"),
            ((8, 71, 8), "sand"),
        ]), 72);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].kind,
                   IssueKind::GravityFloating);
        assert_eq!(
            (issues[0].lx, issues[0].y, issues[0].lz),
            (8, 71, 8));
    }

    #[test]
    fn audit_inert_bulk_names_never_flagged() {
        // Regression (speed): bulk terrain/fluid cells
        // fell through the whole main-scan arm chain
        // per chunk / fix_chunk cascade. They now skip
        // it via `is_audit_inert`, which is exact only
        // if every listed name hits no arm — pin each
        // one floating unsupported in open air (any
        // arm that could flag it would), beside
        // controls that must still flag, and inert
        // blocks still counting as support below
        // their neighbours.
        for name in [
            "stone", "deepslate", "cobbled_deepslate",
            "polished_deepslate", "deepslate_bricks",
            "deepslate_tiles", "granite", "diorite",
            "andesite", "tuff", "calcite",
            "dripstone_block", "smooth_stone",
            "cobblestone", "mossy_cobblestone",
            "stone_bricks", "mossy_stone_bricks",
            "cracked_stone_bricks",
            "chiseled_stone_bricks", "bedrock",
            "obsidian", "crying_obsidian", "blackstone",
            "basalt", "smooth_basalt", "netherrack",
            "soul_sand", "soul_soil", "magma_block",
            "glowstone", "end_stone", "dirt",
            "coarse_dirt", "grass_block", "podzol",
            "mycelium", "rooted_dirt", "dirt_with_roots",
            "moss_block", "pale_moss_block", "mud",
            "clay", "sandstone", "red_sandstone",
            "terracotta", "hardened_clay", "snow",
            "ice", "packed_ice", "blue_ice", "water",
            "flowing_water", "lava", "flowing_lava",
            "glass", "tinted_glass", "quartz_block",
            "prismarine", "dark_prismarine",
            "sea_lantern",
            // Nether/deep-dark/village bulk added
            // later: Bedrock `magma`, nylium surface,
            // sculk floor, polished stone, bone
            // block, and every planks species (the
            // `_planks` suffix arm).
            "polished_granite", "polished_diorite",
            "polished_andesite", "bone_block", "sculk",
            "crimson_nylium", "warped_nylium", "magma",
            "oak_planks", "spruce_planks",
            "birch_planks", "jungle_planks",
            "acacia_planks", "dark_oak_planks",
            "mangrove_planks", "cherry_planks",
            "pale_oak_planks", "bamboo_planks",
            "crimson_planks", "warped_planks",
        ] {
            assert!(is_audit_inert(name), "{name}");
            let issues = audit_names(
                grid(&[((8, 70, 8), name)]), 72);
            assert!(issues.is_empty(), "{name}: {issues:?}");
        }
        // Near-miss names stay out of the fast path:
        // gravity, connector, hanging, dry and
        // component arms must still see them.
        for name in ["sand", "gravel", "oak_fence",
                     "vine", "seagrass", "oak_log",
                     "snow_layer", "dead_brain_coral",
                     // Near misses of the added bulk:
                     // sculk vein/sensor, nether fungus
                     // and the wart cap keep their arms.
                     "sculk_vein", "sculk_sensor",
                     "crimson_fungus", "nether_wart_block",
                     "oak_sapling", "oak_door"] {
            assert!(!is_audit_inert(name), "{name}");
        }
        // Added inert names still count as support
        // below their neighbours (snapshot grid
        // keeps the real name): sand resting on
        // planks / sculk / magma is not floating.
        for below in ["oak_planks", "sculk", "magma",
                      "crimson_nylium"] {
            let issues = audit_names(grid(&[
                ((8, 69, 8), below),
                ((8, 70, 8), "sand"),
            ]), 72);
            assert!(issues.is_empty(),
                    "{below}: {issues:?}");
        }
        let g = grid(&[
            ((4, 70, 4), "sand"),
            ((6, 70, 6), "oak_fence"),
            ((8, 70, 8), "vine"),
            ((10, 70, 10), "seagrass"),
            ((12, 70, 12), "oak_log"),
            // Inert support still supports: plant on
            // grass_block, sand resting on stone.
            ((7, 69, 7), "grass_block"),
            ((7, 70, 7), "short_grass"),
            ((9, 69, 9), "stone"),
            ((9, 70, 9), "sand"),
        ]);
        let issues = audit_names(g, 72);
        let flagged: Vec<(i32, i32, i32, IssueKind)> =
            issues.iter()
                .map(|i| (i.lx, i.y, i.lz, i.kind)).collect();
        assert_eq!(flagged, vec![
            (4, 70, 4, IssueKind::GravityFloating),
            (6, 70, 6, IssueKind::AdjacentUnsupported),
            (8, 70, 8, IssueKind::HangingUnsupported),
            (10, 70, 10, IssueKind::DryUnderwater),
            (12, 70, 12, IssueKind::FloatingLog),
        ], "{issues:?}");
    }

    #[test]
    fn audit_names_reads_each_domain_cell_once() {
        // Regression (speed): the audit passes used to
        // re-read every cell through the caller's
        // closure -- main scan + neighbours, three
        // component scans, two leaf-decay scans -- and
        // the live fix_chunk closure pays block_at +
        // a HashMap lookup per read, per generated
        // chunk and per cascade iteration. The audit
        // must snapshot its queried domain (x/z
        // -1..=16, y MIN_Y..=top_y + 1) with exactly
        // one read per domain cell, and still flag
        // the same issues, including ones decided by
        // border / above-top / below-scan reads.
        use std::cell::Cell;
        let reads = Cell::new(0usize);
        let cells: HashMap<(i32, i32, i32), &'static str> = [
            // Floating trunk: component + decay passes.
            ((8, 80, 8), "oak_log"),
            ((8, 81, 8), "oak_log"),
            // Gravity block on the lowest scanned row:
            // its support read is y = MIN_Y.
            ((4, MIN_Y + 1, 4), "sand"),
            // Border cacti broken only by the sturdy
            // neighbour outside the chunk (x = -1 and
            // z = 16 reads; the cactus arm has no
            // border exemption).
            ((0, 62, 8), "stone"),
            ((0, 63, 8), "sand"),
            ((0, 64, 8), "cactus"),
            ((-1, 64, 8), "stone"),
            ((8, 62, 15), "stone"),
            ((8, 63, 15), "sand"),
            ((8, 64, 15), "cactus"),
            ((8, 64, 16), "stone"),
            // Hanging roots on the top scanned row,
            // held only by the block above top_y.
            ((12, 91, 12), "stone"),
            ((12, 90, 12), "hanging_roots"),
        ].into_iter().collect();
        let issues = audit_names(|x, y, z| {
            reads.set(reads.get() + 1);
            cells.get(&(x, y, z)).copied().unwrap_or("air")
        }, 90);
        assert_eq!(reads.get(),
                   (90 - MIN_Y + 2) as usize * 18 * 18,
                   "one read per domain cell");
        let flagged: Vec<(i32, i32, i32, IssueKind)> =
            issues.iter()
                .map(|i| (i.lx, i.y, i.lz, i.kind)).collect();
        assert_eq!(flagged, vec![
            (4, MIN_Y + 1, 4, IssueKind::GravityFloating),
            (0, 64, 8, IssueKind::UnsupportedPlant),
            (8, 64, 15, IssueKind::UnsupportedPlant),
            (8, 80, 8, IssueKind::FloatingLog),
            (8, 81, 8, IssueKind::FloatingLog),
        ], "{issues:?}");
        // Empty scan range: no reads at all, as before.
        reads.set(0);
        let issues = audit_names(|_, _, _| {
            reads.set(reads.get() + 1);
            "stone"
        }, MIN_Y);
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(reads.get(), 0);
    }

    #[test]
    fn audit_component_and_decay_passes_exact_issues() {
        // Regression (speed): the component passes'
        // visited set and the leaf-decay distance map
        // were hashed coordinate collections probed
        // for every scanned cell; they are now dense
        // bool arrays indexed by cell. Pin the exact
        // issue list (cells, kinds, order, dedup) so
        // the swap cannot drift: detached log, detached
        // leaves (flagged by component AND decay,
        // reported once), detached mushroom cap, a
        // leaf chain whose 8th leaf decays while the
        // 7th survives, and a mangrove-root column
        // that neither decays nor conducts distance
        // to the leaf above it.
        let mut cells: Vec<((i32, i32, i32), &'static str)> =
            vec![
                // Detached trunk.
                ((8, 80, 8), "oak_log"),
                // Detached canopy pair.
                ((4, 90, 4), "oak_leaves"),
                ((5, 90, 4), "oak_leaves"),
                // Detached huge-mushroom cap.
                ((12, 70, 12), "red_mushroom_block"),
                // Supported trunk + leaf chain east:
                // x=3..=9 within decay distance 1..=7,
                // x=10 at distance 8 decays.
                ((2, 63, 2), "grass_block"),
                ((2, 64, 2), "oak_log"),
                // Supported trunk + root column; the
                // leaf on top is cut off from decay
                // distance by the roots.
                ((13, 63, 13), "grass_block"),
                ((13, 64, 13), "oak_log"),
                ((13, 74, 13), "oak_leaves"),
            ];
        for x in 3..=10 {
            cells.push(((x, 64, 2), "oak_leaves"));
        }
        for y in 65..=73 {
            cells.push(((13, y, 13), "mangrove_roots"));
        }
        let issues = audit_names(grid(&cells), 95);
        let flagged: Vec<(i32, i32, i32, IssueKind)> =
            issues.iter()
                .map(|i| (i.lx, i.y, i.lz, i.kind)).collect();
        assert_eq!(flagged, vec![
            (8, 80, 8, IssueKind::FloatingLog),
            (4, 90, 4, IssueKind::FloatingLeaves),
            (5, 90, 4, IssueKind::FloatingLeaves),
            (12, 70, 12, IssueKind::AdjacentUnsupported),
            (10, 64, 2, IssueKind::FloatingLeaves),
            (13, 74, 13, IssueKind::FloatingLeaves),
        ], "{issues:?}");
    }

    #[test]
    fn audit_category_mask_explicit_list_names() {
        // Regression (speed): the component/decay
        // passes read a per-cell category bitmask
        // (log/leaves/cap/leaf-block) filled once by
        // the main scan instead of re-classifying
        // every cell by string in five scans. Pin the
        // explicit-list names a suffix-only mask
        // would miss, in exact issue order:
        // `mushroom_stem` is a log (detached: flagged,
        // and it supports the cap above it),
        // `azalea_leaves_flowered` is a conducting
        // leaf block (detached: flagged once; beside
        // mangrove roots it is component-supported
        // yet decay-unreached, since roots conduct
        // no distance), `shroomlight` is a cap, and
        // inert stone stays mask-0 while still
        // supporting the log resting on it.
        let g = grid(&[
            ((8, 80, 8), "mushroom_stem"),
            ((8, 81, 8), "red_mushroom_block"),
            ((2, 63, 2), "grass_block"),
            ((2, 64, 2), "warped_stem"),
            ((3, 64, 2), "mangrove_roots"),
            ((4, 64, 2), "azalea_leaves_flowered"),
            ((12, 90, 12), "azalea_leaves_flowered"),
            ((5, 90, 5), "shroomlight"),
            ((11, 69, 11), "stone"),
            ((11, 70, 11), "oak_log"),
        ]);
        let issues = audit_names(g, 95);
        let flagged: Vec<(i32, i32, i32, IssueKind)> =
            issues.iter()
                .map(|i| (i.lx, i.y, i.lz, i.kind)).collect();
        assert_eq!(flagged, vec![
            (8, 80, 8, IssueKind::FloatingLog),
            (12, 90, 12, IssueKind::FloatingLeaves),
            (5, 90, 5, IssueKind::AdjacentUnsupported),
            (4, 64, 2, IssueKind::FloatingLeaves),
        ], "{issues:?}");
    }

    #[test]
    fn supported_features_pass() {
        let g = grid(&[
            ((8, 63, 8), "grass_block"),
            ((8, 64, 8), "oak_log"),
            ((8, 65, 8), "oak_log"),
            ((7, 66, 8), "oak_leaves"),
            ((8, 66, 8), "oak_leaves"),
            ((4, 49, 4), "stone"),
            ((4, 50, 4), "sand"),
            ((4, 51, 4), "seagrass"),
            ((4, 52, 4), "water"),
            ((5, 62, 5), "stone"),
            ((5, 63, 5), "sand"),
            ((5, 64, 5), "cactus"),
            ((6, 62, 6), "water"),
            ((6, 63, 6), "waterlily"),
        ]);
        let issues = audit_names(g, 80);
        assert!(issues.is_empty(), "{issues:?}");
    }

    #[test]
    fn bamboo_sapling_audit_soil() {
        // bamboo_sapling must reach the bamboo arm, not
        // the generic _sapling arm: sand/gravel are
        // valid bamboo soil (fix_chunk deleted generated
        // saplings there), stone is not, and farmland /
        // paths are not bamboo soil despite sitting in
        // the shared SOIL. Stalk shares the same rule.
        let g = grid(&[
            ((2, 62, 8), "stone"), ((2, 63, 8), "sand"),
            ((2, 64, 8), "bamboo_sapling"),
            ((3, 62, 8), "stone"), ((3, 63, 8), "gravel"),
            ((3, 64, 8), "bamboo_sapling"),
            ((4, 63, 8), "dirt"),
            ((4, 64, 8), "bamboo_sapling"),
            ((5, 63, 8), "stone"),
            ((5, 64, 8), "bamboo_sapling"),
            ((6, 63, 8), "farmland"),
            ((6, 64, 8), "bamboo_sapling"),
            ((7, 63, 8), "dirt_path"),
            ((7, 64, 8), "bamboo"),
            ((8, 63, 8), "grass_path"),
            ((8, 64, 8), "bamboo"),
            ((9, 62, 8), "stone"), ((9, 63, 8), "sand"),
            ((9, 64, 8), "bamboo"),
            ((10, 62, 8), "dirt"), ((10, 63, 8), "bamboo"),
            ((10, 64, 8), "bamboo_sapling"),
            // Suspicious soils (live48 SOILS): stone
            // under each so the gravity arm stays quiet.
            ((11, 62, 8), "stone"),
            ((11, 63, 8), "suspicious_sand"),
            ((11, 64, 8), "bamboo_sapling"),
            ((12, 62, 8), "stone"),
            ((12, 63, 8), "suspicious_gravel"),
            ((12, 64, 8), "bamboo"),
        ]);
        let issues = audit_names(g, 80);
        let flagged: Vec<i32> = issues.iter()
            .filter(|i| i.kind == IssueKind::UnsupportedPlant)
            .map(|i| i.lx).collect();
        assert_eq!(flagged, vec![5, 6, 7, 8], "{issues:?}");
        assert_eq!(issues.len(), 4, "{issues:?}");
        // survives path shares the helper.
        assert!(bamboo_soil_ok("sand"));
        assert!(bamboo_soil_ok("gravel"));
        assert!(bamboo_soil_ok("dirt"));
        // Exhaustive pin: exactly the 15 live48::bamboo
        // SOILS (incl. both suspicious members, which a
        // former local duplicate missed), each once,
        // delegated -- bamboo_soil_ok must agree with
        // live48::bamboo::bamboo_survives_on on every
        // candidate below, so no local list can drift.
        const SOILS15: [&str; 15] = [
            "grass_block", "dirt", "podzol",
            "coarse_dirt", "rooted_dirt", "moss_block",
            "mycelium", "mud", "pale_moss_block",
            "muddy_mangrove_roots", "sand", "red_sand",
            "suspicious_sand", "gravel",
            "suspicious_gravel",
        ];
        for (i, soil) in SOILS15.iter().enumerate() {
            assert!(!SOILS15[..i].contains(soil),
                    "dup {soil}");
            assert!(bamboo_soil_ok(soil), "{soil}");
            assert!(crate::live48::bamboo::
                    bamboo_survives_on(soil), "{soil}");
        }
        // Self-stack (live48 rule, not a soil) and the
        // sole local alias normalisation.
        for below in ["bamboo", "bamboo_sapling",
                      "dirt_with_roots"] {
            assert!(bamboo_soil_ok(below), "{below}");
        }
        assert!(crate::live48::bamboo::
                bamboo_survives_on("bamboo"));
        assert!(crate::live48::bamboo::
                bamboo_survives_on("bamboo_sapling"));
        // Negatives: shared-SOIL-only / sturdy / air /
        // prefixed names fail closed, in lockstep.
        for below in ["stone", "farmland", "grass_path",
                      "dirt_path", "air", "", "clay",
                      "terracotta", "soul_sand",
                      "minecraft:dirt",
                      "minecraft:suspicious_sand"] {
            assert!(!bamboo_soil_ok(below), "{below}");
            assert_eq!(bamboo_soil_ok(below),
                       crate::live48::bamboo::
                       bamboo_survives_on(below),
                       "{below}");
        }
    }

    #[test]
    fn generated_chunks_have_no_floating_after_fix() {
        let (mut total_removed, mut ores, mut cave) = (0, 0, 0.0);
        let n = 6;
        for i in 0..n {
            let mut chunk = generate_chunk(i * 7 - 10, i * 3 + 2, 42);
            let before = audit_chunk(&chunk);
            total_removed += fix_chunk(&mut chunk);
            let after = audit_chunk(&chunk);
            assert_eq!(after.gravity_floating, 0, "chunk {i}: {before:?}");
            assert_eq!(after.dry_underwater, 0, "chunk {i}");
            assert_eq!(after.unsupported_plants, 0, "chunk {i}");
            assert_eq!(after.floating_logs, 0, "chunk {i}");
            ores += after.ores.values().sum::<usize>();
            cave += after.cave_air_fraction;
        }
        // Metrics sanity: ores present, caves exist but not hollow.
        assert!(ores > 100, "ores={ores}");
        let cave = cave / n as f64;
        assert!((0.005..0.25).contains(&cave), "cave fraction {cave}");
        println!("removed={total_removed} ores={ores} cave={cave:.3}");
    }

    #[test]
    fn short_name_interned_once_not_leaked_per_audit() {
        // Regression: `short` leaked a fresh string on
        // every call, and `name_map` calls it per
        // distinct runtime id on every audit/fix pass,
        // so generation leaked without bound. The
        // namespaced and bare spellings of one block
        // must now resolve to the one interned string.
        let a = short("minecraft:stone");
        let b = short("stone");
        assert_eq!(a, "stone");
        assert!(std::ptr::eq(a, b),
                "short name must be interned, not re-leaked");
        assert!(!std::ptr::eq(a, short("minecraft:dirt")));
    }

    #[test]
    fn name_map_run_skip_keeps_every_distinct_id() {
        // Regression (speed): `name_map` hashed a
        // HashMap entry for every stored block,
        // including each cell of a long same-id run.
        // The consecutive-repeat skip must keep the
        // exact same map: run members, a later
        // non-consecutive repeat of an earlier id,
        // and an unknown id (air fallback) all
        // resolve once, and an empty chunk maps empty.
        let reg = registry();
        let stone = reg.runtime_id("minecraft:stone", &[]);
        let dirt = reg.runtime_id("minecraft:dirt", &[]);
        let unknown = (0..)
            .find(|c| !reg.by_hash.contains_key(c))
            .unwrap();
        let mut chunk = ChunkData {
            cx: 0, cz: 0, seed: 0,
            blocks: vec![stone, stone, stone, dirt, dirt,
                         stone, unknown, unknown],
            heights: [0; 256], biomes: [0; 256],
            cave_quarts: vec![None; 1536]
                .into_boxed_slice().try_into().unwrap(),
            top_y: 90,
        };
        let map = name_map(&chunk);
        assert_eq!(map.len(), 3);
        assert_eq!(map.get(&stone), Some(&"stone"));
        assert_eq!(map.get(&dirt), Some(&"dirt"));
        assert_eq!(map.get(&unknown), Some(&"air"));
        chunk.blocks.clear();
        assert!(name_map(&chunk).is_empty());
    }

    #[test]
    fn fix_chunk_cascade_reuses_one_name_map() {
        // Regression (speed): `fix_chunk` rebuilt
        // `name_map` on every cascade iteration --
        // a full stored-block scan plus per-distinct
        // `short` lookups -- although the loop only
        // writes air, so the map cannot change. The
        // hoisted map must still drive the cascade:
        // the floating log goes in pass 1, the snow
        // layer it supported only becomes unsupported
        // in pass 2, and the supported column (whose
        // names resolve through the same map) stays.
        let reg = registry();
        let id = |name: &str| reg.runtime_id(name, &[]);
        let mut chunk = ChunkData {
            cx: 0, cz: 0, seed: 0,
            blocks: Vec::new(),
            heights: [0; 256], biomes: [0; 256],
            cave_quarts: vec![None; 1536]
                .into_boxed_slice().try_into().unwrap(),
            top_y: 90,
        };
        chunk.set_block(8, 80, 8, id("minecraft:oak_log"));
        chunk.set_block(8, 81, 8, id("minecraft:snow_layer"));
        chunk.set_block(4, 62, 4, id("minecraft:stone"));
        chunk.set_block(4, 63, 4, id("minecraft:sand"));
        chunk.set_block(4, 64, 4, id("minecraft:snow_layer"));
        assert_eq!(fix_chunk(&mut chunk), 2);
        let air = crate::registry::air_hash();
        assert_eq!(chunk.block_at(8, 80, 8), air);
        assert_eq!(chunk.block_at(8, 81, 8), air);
        assert_eq!(chunk.block_at(4, 62, 4),
                   id("minecraft:stone"));
        assert_eq!(chunk.block_at(4, 63, 4),
                   id("minecraft:sand"));
        assert_eq!(chunk.block_at(4, 64, 4),
                   id("minecraft:snow_layer"));
        // Settled: a second fix pass removes nothing.
        assert_eq!(fix_chunk(&mut chunk), 0);
    }

    #[test]
    fn ore_table_sane() {
        for b in ORE_BATCHES {
            assert!(b.attempts > 0 && b.size > 0);
            assert!(b.y_lo < b.y_hi);
            assert!(expected_ore_blocks(b) > 0.0);
        }
        assert_eq!(CARVERS.len(), 3);
    }

    #[test]
    fn cold_surface_support() {
        // freeze_top_layer output must survive the audit: snow
        // layer on spruce canopy and on packed ice, pointed
        // dripstone stacked on a dripstone_block base (floor
        // stalagmite and ceiling stalactite), moss carpet on
        // moss block.
        let g = grid(&[
            ((8, 69, 8), "grass_block"),
            ((8, 70, 8), "spruce_log"),
            ((8, 71, 8), "spruce_leaves"),
            ((7, 71, 8), "spruce_leaves"),
            ((8, 72, 8), "snow_layer"),
            ((4, 62, 4), "packed_ice"),
            ((4, 63, 4), "snow_layer"),
            ((5, 40, 5), "dripstone_block"),
            ((5, 41, 5), "pointed_dripstone"),
            ((5, 42, 5), "pointed_dripstone"),
            ((6, 50, 6), "dripstone_block"),
            ((6, 49, 6), "pointed_dripstone"),
            ((6, 48, 6), "pointed_dripstone"),
            ((9, 30, 9), "moss_block"),
            ((9, 31, 9), "moss_carpet"),
        ]);
        let issues = audit_names(g, 90);
        assert!(issues.is_empty(), "{issues:?}");
    }
    #[test]
    fn ceiling_vine_not_pruned() {
        // Vine hanging from a sturdy ceiling (`up` face) with
        // no side contact, plus the chain below it, survives
        // the audit; so does one under leaves. Floating,
        // ground-resting and under-a-non-sturdy-block vines
        // are still flagged (no weakening).
        let g = grid(&[
            ((8, 70, 8), "stone"),
            ((8, 69, 8), "vine"),
            ((8, 68, 8), "vine"),
            ((8, 67, 8), "vine"),
            ((5, 70, 5), "oak_leaves"),
            ((5, 69, 5), "vine"),
            // Side-clinging vine still passes.
            ((3, 64, 3), "oak_log"),
            ((4, 64, 3), "vine"),
            // Still pruned: floating, on the ground only,
            // under a torch (non-sturdy above).
            ((11, 70, 11), "vine"),
            ((12, 63, 12), "stone"),
            ((12, 64, 12), "vine"),
            ((13, 70, 13), "torch"),
            ((13, 69, 13), "vine"),
        ]);
        let issues = audit_names(g, 90);
        let at = |x: i32, y: i32, z: i32| {
            issues.iter().any(|i| (i.lx, i.y, i.lz) == (x, y, z)
                && i.kind == IssueKind::HangingUnsupported)
        };
        assert!(!at(8, 69, 8) && !at(8, 68, 8) && !at(8, 67, 8),
            "{issues:?}");
        assert!(!at(5, 69, 5) && !at(4, 64, 3), "{issues:?}");
        assert!(at(11, 70, 11) && at(12, 64, 12) && at(13, 69, 13),
            "{issues:?}");
    }
    #[test]
    fn bh_lane7_floating_attachments_and_detached_canopy() {
        let g = grid(&[
            // Floating torch / lantern / rail / carpet (EXBY bug).
            ((8, 70, 8), "torch"),
            ((4, 70, 4), "lantern"),
            ((5, 70, 5), "rail"),
            ((6, 70, 6), "white_carpet"),
            // Supported: wall torch, hanging lantern, rail on stone.
            ((8, 63, 10), "stone"),
            ((8, 64, 10), "torch"),
            ((9, 65, 10), "oak_planks"),
            ((9, 64, 10), "lantern"),
            ((10, 63, 10), "stone"),
            ((10, 64, 10), "rail"),
            // Detached canopy blob (no trunk anywhere near).
            ((12, 80, 12), "oak_leaves"),
            ((13, 80, 12), "oak_leaves"),
            ((12, 81, 12), "oak_leaves"),
            // Cocoa on oak (wrong species) vs jungle log.
            ((3, 64, 12), "oak_log"),
            ((4, 64, 12), "cocoa"),
            ((3, 64, 13), "jungle_log"),
            ((4, 64, 13), "cocoa"),
            // Kelp floating mid-water; kelp on sand passes.
            ((7, 50, 3), "kelp"),
            ((7, 40, 4), "sand"),
            ((7, 41, 4), "kelp"),
            // Cactus next to grass passes; next to stone fails.
            ((11, 63, 3), "sand"),
            ((11, 64, 3), "cactus"),
            ((12, 64, 3), "short_grass"),
            ((11, 63, 5), "sand"),
            ((11, 64, 5), "cactus"),
            ((12, 64, 5), "stone"),
            // Sand resting on a flower falls; powder snow stack ok.
            ((2, 63, 2), "poppy"),
            ((2, 64, 2), "sand"),
            ((2, 63, 4), "grass_block"),
            ((2, 64, 4), "powder_snow"),
            ((2, 65, 4), "powder_snow"),
        ]);
        let issues = audit_names(g, 90);
        let at = |x: i32, y: i32, z: i32| {
            issues.iter().any(|i| (i.lx, i.y, i.lz) == (x, y, z))
        };
        assert!(at(8, 70, 8) && at(4, 70, 4) && at(5, 70, 5)
            && at(6, 70, 6), "{issues:?}");
        assert!(!at(8, 64, 10) && !at(9, 64, 10) && !at(10, 64, 10),
            "{issues:?}");
        // Whole detached canopy flagged, not just isolated leaves.
        assert!(at(12, 80, 12) && at(13, 80, 12) && at(12, 81, 12),
            "{issues:?}");
        assert!(at(4, 64, 12) && !at(4, 64, 13), "{issues:?}");
        assert!(at(7, 50, 3) && !at(7, 41, 4), "{issues:?}");
        assert!(!at(11, 64, 3) && at(11, 64, 5), "{issues:?}");
        assert!(at(2, 64, 2) && !at(2, 65, 4), "{issues:?}");
    }

    #[test]
    fn bh_lane7_legacy_random_and_carvers() {
        // Java Random(42).nextInt() == -1170105035 (known vector);
        // next_int_bound(2^31) is not a legal bound, so check the
        // raw stream via next_long determinism + float range.
        let mut a = LegacyRandom::new(42);
        let mut b = LegacyRandom::new(42);
        for _ in 0..100 {
            assert_eq!(a.next_long(), b.next_long());
        }
        let mut r = LegacyRandom::new(7);
        for _ in 0..1000 {
            let f = r.next_float();
            assert!((0.0..1.0).contains(&f));
            assert!((0..14).contains(&r.next_int_bound_panic(14)));
            assert!((0..=14).contains(&r.very_biased_to_bottom(0, 14)));
            let t = r.trapezoid_f32(0.0, 3.0, 1.0);
            assert!((0.0..=3.0).contains(&t), "{t}");
        }
        // Very-biased count: mean far below uniform mean (7).
        let mut r = LegacyRandom::new(1234);
        let mean: f64 = (0..4000)
            .map(|_| r.very_biased_to_bottom(0, 14) as f64)
            .sum::<f64>() / 4000.0;
        assert!(mean < 2.5, "count mean {mean}");
        // Config sanity vs datapack values.
        assert_eq!(CAVE_CARVER.probability, 0.15);
        assert_eq!(CAVE_EXTRA_CARVER.probability, 0.07);
        assert_eq!(CANYON_CARVER.probability, 0.01);
        assert_eq!(CARVERS.len(), 3);
    }

    #[test]
    fn bh_lanek_horizon_rng_and_providers() {
        // Wrapper stream is Horizon's stream, draw for draw.
        use horizon_core::random::RandomSource as _;
        let mut a = LegacyRandom::new(-7179544617146600325);
        let mut b = horizon_core::random::LegacyRandom::new(
            -7179544617146600325);
        for _ in 0..256 {
            assert_eq!(a.next_long(), b.next_long());
            assert_eq!(a.next_float(), b.next_float());
            assert_eq!(a.next_double(), b.next_double());
            assert_eq!(a.next_int_bound_panic(97),
                       b.next_int_bound(97).unwrap());
        }
        // Providers sample through horizon-world value_provider.
        let mut a = LegacyRandom::new(123);
        let mut b = LegacyRandom::new(123);
        for _ in 0..64 {
            assert_eq!(a.uniform_f32(0.7, 1.4),
                horizon_world::worldgen::value_provider::FloatProvider::Uniform {
                    min: 0.7, max: 1.4,
                }.sample(&mut b));
            assert_eq!(a.trapezoid_f32(0.0, 3.0, 1.0),
                horizon_world::worldgen::value_provider::FloatProvider::Trapezoid {
                    min: 0.0, max: 3.0, plateau: 1.0,
                }.sample(&mut b));
            assert_eq!(a.very_biased_to_bottom(0, 14),
                horizon_world::worldgen::value_provider::IntProvider::VeryBiasedToBottom {
                    min: 0, max: 14,
                }.sample(&mut b).unwrap());
        }
        // Positional factory (BH-lane6 wrapper) mints Horizon's
        // streams, re-wrapped: at/from_seed/from_hash_of agree
        // draw-for-draw with the Horizon factory.
        {
            use horizon_core::random::PositionalRandom as _;
            let mut a = LegacyRandom::new(7);
            let mut b = horizon_core::random::LegacyRandom::new(7);
            let pa = a.fork_positional();
            let pb = b.fork_positional();
            let pos = horizon_core::position::BlockPos::new(10, 64, -20);
            assert_eq!(pa.at(pos).next_long(), pb.at(pos).next_long());
            assert_eq!(pa.from_seed(42).next_long(),
                       pb.from_seed(42).next_long());
            assert_eq!(pa.from_hash_of("minecraft:ore").next_long(),
                       pb.from_hash_of("minecraft:ore").next_long());
            let utf16: Vec<u16> = "minecraft:tree".encode_utf16().collect();
            assert_eq!(pa.from_hash_of_utf16(&utf16).next_long(),
                       pb.from_hash_of_utf16(&utf16).next_long());
        }
        // Large-feature stream is Horizon's carver stream.
        let mut a = large_feature_random(42, -3, 5, 2);
        let mut b = horizon_world::worldgen::carver::large_feature_random(
            44, horizon_world::worldgen::structure_terrain::ChunkPos::new(-3, 5));
        for _ in 0..64 {
            assert_eq!(a.next_long(), b.next_long());
        }
    }

    #[test]
    fn bh_lane7_ore_blob_scattered_and_veins() {
        // Sphere-chain blob: size 17 coal gives a vein of roughly
        // vein-size blocks, never an ellipsoid of hundreds, and
        // cells are deduplicated.
        let mut total = 0usize;
        for seed in 0..40i64 {
            let mut rng = LegacyRandom::new(seed);
            let cells = ore_blob_cells(17, (8, 40, 8), &mut rng);
            let uniq: HashSet<_> = cells.iter().collect();
            assert_eq!(uniq.len(), cells.len());
            assert!(cells.len() < 80, "coal blob {}", cells.len());
            total += cells.len();
        }
        let mean = total as f64 / 40.0;
        assert!((5.0..45.0).contains(&mean), "coal mean {mean}");
        // Diamond small (size 4) stays small.
        let mut rng = LegacyRandom::new(3);
        assert!(ore_blob_cells(4, (8, -50, 8), &mut rng).len() <= 12);
        assert!(ore_blob_cells(0, (0, 0, 0), &mut rng).is_empty());
        // Scattered emerald: at most size cells, near origin.
        for seed in 0..40i64 {
            let mut rng = LegacyRandom::new(seed * 31);
            let cells = scattered_ore_cells(3, (100, 200, 100), &mut rng);
            assert!(cells.len() <= 3);
            assert!(cells.iter().all(|c| (c.0 - 100).abs() <= 7
                && (c.1 - 200).abs() <= 7 && (c.2 - 100).abs() <= 7));
        }
        // Per-block discard: 0 keeps exposed, 1 drops exposed,
        // 0.5 keeps roughly half of exposed blocks (not whole vein).
        let mut rng = LegacyRandom::new(11);
        assert!(ore_air_exposure_keep(0.0, true, &mut rng));
        assert!(!ore_air_exposure_keep(1.0, true, &mut rng));
        assert!(ore_air_exposure_keep(1.0, false, &mut rng));
        let kept = (0..2000)
            .filter(|_| ore_air_exposure_keep(0.5, true, &mut rng))
            .count();
        assert!((800..1200).contains(&kept), "kept {kept}/2000");
        // Large veins: vanilla router transforms.
        // Threshold 0.6 at the y limits, 0.4 in the
        // thick band, none outside the range.
        assert_eq!(large_vein_threshold(
            LargeVeinKind::Copper, -1), None);
        assert_eq!(large_vein_threshold(
            LargeVeinKind::Copper, 0), Some(0.6));
        assert_eq!(large_vein_threshold(
            LargeVeinKind::Copper, 25), Some(0.4));
        assert_eq!(large_vein_threshold(
            LargeVeinKind::Copper, 50), Some(0.6));
        assert_eq!(large_vein_threshold(
            LargeVeinKind::Iron, -60), Some(0.6));
        assert_eq!(large_vein_threshold(
            LargeVeinKind::Iron, -34), Some(0.4));
        assert_eq!(large_vein_threshold(
            LargeVeinKind::Iron, -7), None);
        // Density 0.3 only inside the body: signed
        // toggle past threshold and ridged negative.
        assert_eq!(large_vein_density(
            LargeVeinKind::Copper, 25, 0.5, -0.1), 0.3);
        assert_eq!(large_vein_density(
            LargeVeinKind::Copper, 25, 0.39, -0.1), 0.0);
        assert_eq!(large_vein_density(
            LargeVeinKind::Copper, 0, 0.5, -0.1), 0.0);
        assert_eq!(large_vein_density(
            LargeVeinKind::Copper, 25, 0.5, 0.0), 0.0);
        assert_eq!(large_vein_density(
            LargeVeinKind::Iron, -34, -0.5, -0.1), 0.3);
        assert_eq!(large_vein_density(
            LargeVeinKind::Iron, -34, 0.5, -0.1), 0.0);
        // Richness |toggle| 0.4..0.6 -> 0.1..0.3,
        // clamped outside; filler_gap sign flips at
        // vein_gap = -0.3 (filler at and below it).
        assert!((large_vein_richness(0.4) - 0.1).abs()
                < 1e-6);
        assert!((large_vein_richness(-0.5) - 0.2).abs()
                < 1e-6);
        assert!((large_vein_richness(0.9) - 0.3).abs()
                < 1e-6);
        assert!(large_vein_filler_gap(-0.29) < 0.0);
        assert_eq!(large_vein_filler_gap(-0.3), 0.0);
        assert!(large_vein_filler_gap(-0.31) > 0.0);
        // Builder: two Horizon OreVein rules, copper
        // first, vanilla y bounds and 2% raw chance,
        // density sampling through the transform.
        #[derive(Debug)]
        struct ConstSampler(f32);
        impl horizon_core::density::DensitySampler
            for ConstSampler
        {
            fn sample_value(
                &self,
                _context: &mut horizon_core::density::
                    SamplerContext,
                _position: [i32; 3],
            ) -> Result<f32,
                        horizon_core::density::SampleError>
            {
                Ok(self.0)
            }
        }
        let const_sampler = |value: f32| {
            std::sync::Arc::new(ConstSampler(value))
                as std::sync::Arc<
                    dyn horizon_core::density::DensitySampler>
        };
        let samplers = crate::density::OreVeinSamplers {
            toggle: const_sampler(0.5),
            ridged: const_sampler(-0.1),
            gap: const_sampler(0.0),
        };
        use horizon_world::registry::BlockStateId;
        let rules = horizon_large_ore_vein_rules(
            &samplers,
            [BlockStateId(1), BlockStateId(2),
             BlockStateId(3)],
            [BlockStateId(4), BlockStateId(5),
             BlockStateId(6)]);
        use horizon_world::worldgen::material_condition::
            MaterialRule;
        let mut context =
            horizon_core::density::SamplerContext::default();
        for (rule, y, want_density) in [
            (&rules[0], 25, 0.3),
            (&rules[0], 0, 0.0),
            // Toggle is copper-signed here, so the
            // iron rule places nothing.
            (&rules[1], -34, 0.0),
        ] {
            let MaterialRule::OreVein {
                raw_ore_chance, density, richness,
                filler_gap, positive_y, ..
            } = rule else {
                panic!("large vein rule is OreVein");
            };
            assert_eq!(*raw_ore_chance, 0.02);
            assert!(positive_y[0] <= y && y <= positive_y[1]);
            use horizon_core::density::DensitySampler
                as _;
            assert_eq!(density.sample_value(
                &mut context, [0, y, 0]).unwrap(),
                want_density);
            assert!((richness.sample_value(
                &mut context, [0, y, 0]).unwrap() - 0.2)
                .abs() < 1e-6);
            assert!(filler_gap.sample_value(
                &mut context, [0, y, 0]).unwrap() < 0.0);
        }
        assert_eq!(LARGE_COPPER_VEIN_BLOCKS[2],
                   "minecraft:granite");
        assert_eq!(LARGE_IRON_VEIN_BLOCKS[0],
                   "minecraft:deepslate_iron_ore");
        assert_eq!(DECORATION_STEPS.len(), 11);
        assert_eq!(DECORATION_STEPS[6], "underground_ores");
        assert_eq!(DECORATION_STEPS[9], "vegetal_decoration");
    }

    #[test]
    fn bh_lane7_fallen_tree_sampled() {
        // Flat ground at y=63 (sturdy below y=64 cells).
        let valid = |_: i32, _: i32, _: i32| true;
        let ground = |_: i32, y: i32, _: i32| y == 64;
        let mut placed = 0;
        for seed in 0..60i64 {
            let mut rng = LegacyRandom::new(seed);
            let (stump, logs) = fallen_tree_cells_sampled(
                (100, 64, 100), |_| 6, &mut rng, valid, ground);
            assert_eq!(stump, (100, 64, 100));
            if !logs.is_empty() {
                placed += 1;
                assert_eq!(logs.len(), 4, "log_length 6 -> 4 logs");
                assert!(logs.iter().all(|c| c.1 == 64));
                // Straight cardinal line, gap 2-3 from stump.
                let d0 = (logs[0].0 - 100).abs() + (logs[0].2 - 100).abs();
                assert!((2..=3).contains(&d0), "{logs:?}");
            }
        }
        assert!(placed > 30, "placed {placed}/60");
        // No ground anywhere: log rejected, stump remains.
        let mut rng = LegacyRandom::new(1);
        let (_, logs) = fallen_tree_cells_sampled(
            (0, 64, 0), |_| 6, &mut rng, valid, |_, _, _| false);
        assert!(logs.is_empty());
        assert!(valid_tree_pos("oak_leaves"));
        assert!(valid_tree_pos("short_grass"));
        assert!(!valid_tree_pos("stone"));
    }

    #[test]
    fn bh_tree_feature_audit_vs_horizon() {
        // valid_tree_pos = air | replaceable_by_trees (Horizon
        // tree_blocks): roots/log/stone never overwritten,
        // flowers + ground cover are tag members.
        assert!(!valid_tree_pos("mangrove_roots"));
        assert!(!valid_tree_pos("oak_log"));
        assert!(!valid_tree_pos("bee_nest"));
        assert!(valid_tree_pos("dandelion"));
        assert!(valid_tree_pos("leaf_litter"));
        assert!(valid_tree_pos("moss_carpet"));
        assert!(valid_tree_pos("oak_sapling"));
        // R44b single-owner pin: every palette-tag
        // extra is accepted except the nine named
        // divergences; Bedrock aliases stay accepted;
        // the audit flower set keeps its exclusions.
        for name in REPLACEABLE_BY_TREES_EXTRA {
            let diverged = matches!(*name, "dead_bush"
                | "cactus_flower" | "pitcher_plant"
                | "small_dripleaf" | "big_dripleaf"
                | "big_dripleaf_stem" | "cave_vines"
                | "cave_vines_plant" | "spore_blossom");
            assert_eq!(valid_tree_pos(name), !diverged,
                       "{name}");
        }
        assert!(valid_tree_pos("deadbush"));
        assert!(valid_tree_pos("flowing_water"));
        assert!(is_flower("wildflowers"));
        assert!(is_flower("firefly_bush"));
        assert!(!is_flower("pitcher_plant"));
        assert!(!is_flower("cactus_flower"));
        let tags = veg_tags();
        assert_eq!(tags["minecraft:small_flowers"].len(),
                   SMALL_FLOWERS.len());
        assert!(tags["minecraft:replaceable_by_trees"]
            .iter()
            .any(|n| n == "minecraft:spore_blossom"));
        // Fallen RNG order: direction, length sample, gap.
        // Manual stream with the same draws must agree cell-
        // for-cell and leave the stream at the same point.
        for seed in 0..40i64 {
            let valid = |_: i32, _: i32, _: i32| true;
            let ground = |_: i32, y: i32, _: i32| y == 64;
            let mut a = LegacyRandom::new(seed);
            let (_, logs_a) = fallen_tree_cells_sampled(
                (100, 64, 100),
                |r: &mut LegacyRandom| r.uniform_i32(4, 8),
                &mut a, valid, ground);
            let mut b = LegacyRandom::new(seed);
            let dirs = [(0, -1), (1, 0), (0, 1), (-1, 0)];
            let (dx, dz) = dirs[b.next_int_bound_panic(4) as usize];
            let length = b.uniform_i32(4, 8) - 2;
            let gap = 2 + b.next_int_bound_panic(2);
            let expect: Vec<_> = (0..length.max(0))
                .map(|i| (100 + dx * (gap + i), 64,
                          100 + dz * (gap + i)))
                .collect();
            assert_eq!(logs_a, expect, "seed {seed}");
            assert_eq!(a.next_long(), b.next_long(), "seed {seed}");
        }
        // Detached canopy: exactly one issue per leaf cell
        // (component + decay passes must not double-count).
        let g = grid(&[
            ((8, 80, 8), "oak_leaves"),
            ((8, 81, 8), "oak_leaves"),
            ((7, 80, 8), "oak_leaves"),
        ]);
        let issues = audit_names(g, 90);
        assert_eq!(issues.len(), 3, "{issues:?}");
        assert!(issues.iter()
            .all(|i| i.kind == IssueKind::FloatingLeaves));
        // Mangrove root column hanging >7 below its log: no
        // decay pruning, and roots don't conduct distance to
        // a leaf beyond them.
        let mut cells: Vec<((i32, i32, i32), &'static str)> =
            vec![((8, 72, 8), "mangrove_log")];
        for y in 62..72 {
            cells.push(((8, y, 8), "mangrove_roots"));
        }
        cells.push(((8, 61, 8), "mangrove_leaves"));
        let issues = audit_names(grid(&cells), 90);
        assert!(!issues.iter().any(|i| i.y >= 62), "{issues:?}");
        assert!(issues.iter().any(|i| i.y == 61
            && i.kind == IssueKind::FloatingLeaves), "{issues:?}");
    }

    #[test]
    fn bh_direct_horizon_providers_and_carvers() {
        use horizon_world::worldgen::carver::WorldCarver;
        use horizon_world::worldgen::value_provider::{
            FloatProvider, IntProvider,
        };
        // New provider helpers sample Horizon's providers
        // draw-for-draw on the same stream.
        let mut a = LegacyRandom::new(777);
        let mut b = LegacyRandom::new(777);
        for _ in 0..64 {
            assert_eq!(a.uniform_i32(-64, 320),
                IntProvider::Uniform { min: -64, max: 320 }
                    .sample(&mut b).unwrap());
            assert_eq!(a.biased_to_bottom(0, 14),
                IntProvider::BiasedToBottom { min: 0, max: 14 }
                    .sample(&mut b).unwrap());
            assert_eq!(a.trapezoid_i32(-144, 16, 0),
                IntProvider::Trapezoid {
                    min: -144, max: 16, plateau: 0,
                }.sample(&mut b).unwrap());
            assert_eq!(a.clamped_normal_f32(0.0, 1.0, -2.0, 2.0),
                FloatProvider::ClampedNormal {
                    mean: 0.0, deviation: 1.0, min: -2.0, max: 2.0,
                }.sample(&mut b));
            assert_eq!(a.clamped_normal_i32(8.0, 2.0, 0, 16),
                IntProvider::ClampedNormal {
                    mean: 8.0, deviation: 2.0, min: 0, max: 16,
                }.sample(&mut b).unwrap());
            let y = a.height_uniform(-56, 180);
            assert!((-56..=180).contains(&y));
            let _ = b.height_uniform(-56, 180);
            let y = a.height_trapezoid(-64, 64, 0);
            assert!((-64..=64).contains(&y));
            let _ = b.height_trapezoid(-64, 64, 0);
            let y = a.height_very_biased_to_bottom(-64, 16, 8);
            assert!((-64..=16).contains(&y));
            let _ = b.height_very_biased_to_bottom(-64, 16, 8);
            assert_eq!(a.next_long(), b.next_long(),
                "provider helpers must not drift the stream");
        }
        // Config -> Horizon carver mapping keeps vanilla values.
        let cave = horizon_cave_carver(&CAVE_CARVER);
        assert_eq!(cave.probability, 0.15);
        assert_eq!(cave.count.bounds(), [0, 14]);
        assert_eq!(cave.thickness.bounds(), [0.0, 3.0]);
        assert_eq!(cave.floor_level.bounds(), [-1.0, -0.4]);
        assert!(cave.weird_thickness_bias);
        assert_eq!(
            horizon_cave_carver(&CAVE_EXTRA_CARVER).probability, 0.07);
        let canyon = horizon_canyon_carver(&CANYON_CARVER);
        assert_eq!(canyon.probability, 0.01);
        assert_eq!(canyon.shape.thickness.bounds(), [0.0, 6.0]);
        assert_eq!(canyon.shape.width_smoothness, 3);
        assert_eq!(canyon.shape.y_scale.bounds(), [3.0, 3.0]);
        assert_eq!(horizon_world_carvers().len(), 3);
        assert_eq!(bedrock_carver_context().min_y, MIN_Y);
        assert_eq!(bedrock_carver_context().height, 384);

        // Direct Horizon carve, probability forced to 1:
        // deterministic mask, cells inside target chunk and
        // mask y bounds, expansion unique and count-consistent.
        let mut cfg = CAVE_CARVER;
        cfg.probability = 1.0;
        let carver = WorldCarver::Cave(horizon_cave_carver(&cfg));
        let mut carved = 0usize;
        for seed in 0..40i64 {
            let mut rng = large_feature_random(seed, 2, -1, 0);
            let mask = horizon_carve_origin(
                &carver, &mut rng, (2, -1), (2, -1)).unwrap();
            let mut rng = large_feature_random(seed, 2, -1, 0);
            let again = horizon_carve_origin(
                &carver, &mut rng, (2, -1), (2, -1)).unwrap();
            assert_eq!(
                mask.columns().collect::<Vec<_>>(),
                again.columns().collect::<Vec<_>>());
            let cells = carving_mask_cells(&mask, (2, -1));
            assert_eq!(cells.len(), carving_mask_cell_count(&mask));
            let uniq: HashSet<_> = cells.iter().collect();
            assert_eq!(uniq.len(), cells.len());
            assert!(cells.iter().all(|c|
                (32..48).contains(&c.0)
                && (-63..=312).contains(&c.1)
                && (-16..0).contains(&c.2)), "{cells:?}");
            carved += cells.len();
        }
        assert!(carved > 0, "forced cave carver carved nothing");

        // Canyon direct carve likewise (width factors are
        // Horizon's internal stream now, not a caller pass).
        let mut cfg = CANYON_CARVER;
        cfg.probability = 1.0;
        let carver = WorldCarver::Canyon(horizon_canyon_carver(&cfg));
        let mut carved = 0usize;
        for seed in 0..20i64 {
            let mut rng = large_feature_random(seed, 0, 0, 2);
            let mask = horizon_carve_origin(
                &carver, &mut rng, (0, 0), (0, 0)).unwrap();
            carved += carving_mask_cell_count(&mask);
        }
        assert!(carved > 0, "forced canyon carver carved nothing");

        // Start roll: probability 1 always starts, and a failed
        // roll leaves an empty mask without carving.
        let mut rng = LegacyRandom::new(1);
        assert!(carver.is_start_chunk(&mut rng));
        let mut cfg = CAVE_CARVER;
        cfg.probability = 0.0;
        let never = WorldCarver::Cave(horizon_cave_carver(&cfg));
        let mut empty = 0;
        for seed in 0..40i64 {
            let mut rng = large_feature_random(seed, 0, 0, 0);
            let mask = horizon_carve_origin(
                &never, &mut rng, (0, 0), (0, 0)).unwrap();
            if mask.is_empty() { empty += 1; }
        }
        assert!(empty >= 39, "p=0 carved in {empty}/40");

        // Full 17x17 Horizon mask: deterministic, bounded,
        // and non-empty for ordinary seeds.
        let mask = horizon_carving_mask(42, (0, 0)).unwrap();
        let again = horizon_carving_mask(42, (0, 0)).unwrap();
        assert_eq!(
            mask.columns().collect::<Vec<_>>(),
            again.columns().collect::<Vec<_>>());
        assert!(!mask.is_empty());
        let cells = carving_mask_cells(&mask, (0, 0));
        assert_eq!(cells.len(), carving_mask_cell_count(&mask));
        assert!(cells.iter().all(|c|
            (0..16).contains(&c.0)
            && (-63..=312).contains(&c.1)
            && (0..16).contains(&c.2)));
    }

    #[test]
    fn bh_direct_provider_helpers_reject_garbage() {
        // Provider audit 2026-12-16: every
        // direct helper validates before any
        // draw. Garbage that previously drew
        // and wrapped (inverted int range
        // whose span wraps positive), sampled
        // outside its range (negative
        // trapezoid plateau), silently
        // returned `min` (inverted height) or
        // propagated NaN/inf (floats) now
        // panics with the stream untouched.
        let bad: Vec<Box<dyn Fn(&mut LegacyRandom)>> =
            vec![
                Box::new(|r| { r.uniform_i32(10, 0); }),
                Box::new(|r| {
                    r.uniform_i32(i32::MAX, i32::MIN);
                }),
                Box::new(|r| {
                    r.uniform_i32(i32::MIN, i32::MAX);
                }),
                Box::new(|r| { r.uniform_i32(0, i32::MAX); }),
                Box::new(|r| {
                    r.biased_to_bottom(i32::MAX, i32::MIN);
                }),
                Box::new(|r| {
                    r.very_biased_to_bottom(
                        i32::MAX, i32::MIN);
                }),
                Box::new(|r| { r.trapezoid_i32(0, 10, -1); }),
                Box::new(|r| { r.trapezoid_i32(0, 10, 11); }),
                Box::new(|r| { r.trapezoid_i32(10, 0, 0); }),
                Box::new(|r| {
                    r.clamped_normal_i32(0.0, 1.0, 10, 0);
                }),
                Box::new(|r| {
                    r.clamped_normal_i32(
                        f32::NAN, 1.0, 0, 10);
                }),
                Box::new(|r| {
                    r.clamped_normal_i32(0.0, -1.0, 0, 10);
                }),
                Box::new(|r| {
                    r.clamped_normal_i32(
                        0.0, f32::INFINITY, 0, 10);
                }),
                Box::new(|r| { r.uniform_f32(1.0, 1.0); }),
                Box::new(|r| { r.uniform_f32(2.0, 1.0); }),
                Box::new(|r| {
                    r.uniform_f32(f32::NAN, 1.0);
                }),
                Box::new(|r| {
                    r.uniform_f32(0.0, f32::INFINITY);
                }),
                Box::new(|r| {
                    r.uniform_f32(-3.0e38, 3.0e38);
                }),
                Box::new(|r| {
                    r.trapezoid_f32(0.0, 3.0, -0.5);
                }),
                Box::new(|r| {
                    r.trapezoid_f32(0.0, 3.0, 3.5);
                }),
                Box::new(|r| {
                    r.trapezoid_f32(3.0, 0.0, 0.0);
                }),
                Box::new(|r| {
                    r.trapezoid_f32(0.0, 3.0, f32::NAN);
                }),
                Box::new(|r| {
                    r.clamped_normal_f32(0.0, 1.0, 2.0, -2.0);
                }),
                Box::new(|r| {
                    r.clamped_normal_f32(
                        f32::NAN, 1.0, -2.0, 2.0);
                }),
                Box::new(|r| {
                    r.clamped_normal_f32(0.0, -1.0, -2.0, 2.0);
                }),
                Box::new(|r| { r.height_uniform(10, -10); }),
                Box::new(|r| {
                    r.height_uniform(i32::MIN, i32::MAX);
                }),
                Box::new(|r| {
                    r.height_trapezoid(-64, 64, -1);
                }),
                Box::new(|r| {
                    r.height_trapezoid(64, -64, 0);
                }),
                Box::new(|r| {
                    r.height_very_biased_to_bottom(
                        -64, 16, 0);
                }),
                Box::new(|r| {
                    r.height_very_biased_to_bottom(
                        -64, 16, -5);
                }),
                Box::new(|r| {
                    r.height_very_biased_to_bottom(
                        16, -64, 1);
                }),
            ];
        for (i, call) in bad.iter().enumerate() {
            let mut rng = LegacyRandom::new(99);
            let result = std::panic::catch_unwind(
                std::panic::AssertUnwindSafe(|| {
                    call(&mut rng)
                }));
            assert!(result.is_err(),
                "garbage case {i} accepted");
            assert_eq!(rng.next_long(),
                LegacyRandom::new(99).next_long(),
                "garbage case {i} drew first");
        }
        // Allowed edges stay allowed, in range:
        // widest legal int span, plateau at
        // the span, degenerate ranges, and the
        // height branches the modifier lane
        // deliberately kept (plateau above the
        // span = uniform; huge inner = `min`,
        // no draw).
        let mut rng = LegacyRandom::new(7);
        assert!((0..=(i32::MAX - 1))
            .contains(&rng.uniform_i32(0, i32::MAX - 1)));
        assert!((0..=10)
            .contains(&rng.trapezoid_i32(0, 10, 10)));
        assert_eq!(rng.trapezoid_i32(5, 5, 0), 5);
        assert_eq!(rng.biased_to_bottom(4, 4), 4);
        assert_eq!(rng.very_biased_to_bottom(4, 4), 4);
        assert_eq!(rng.trapezoid_f32(2.0, 2.0, 0.0), 2.0);
        assert_eq!(
            rng.clamped_normal_i32(8.0, 0.0, 0, 16), 8);
        assert!((-64..=64).contains(
            &rng.height_trapezoid(-64, 64, i32::MAX)));
        let mut rng = LegacyRandom::new(7);
        assert_eq!(
            rng.height_very_biased_to_bottom(
                -64, 16, i32::MAX),
            -64);
        assert_eq!(rng.next_long(),
            LegacyRandom::new(7).next_long(),
            "huge inner must draw nothing");
    }

    #[test]
    fn bh_placement_chain_direct_horizon() {
        // Count + in_square + height_range through Horizon's
        // FeaturePlacer: exact count, positions inside the
        // origin chunk and y range, deterministic per seed,
        // and draw-for-draw equal to a manual Horizon chain.
        let batch = ORE_BATCHES.iter()
            .find(|b| b.peak.is_none() && b.attempts == 10)
            .expect("uniform ore batch");
        let mods = ore_placement_modifiers(batch).unwrap();
        assert_eq!(mods.len(), 3);
        let mut rng = LegacyRandom::new(42);
        let pos = horizon_placement_positions(
            &mods, (32, 0, -16), &mut rng).unwrap();
        assert_eq!(pos.len(), batch.attempts as usize);
        assert!(pos.iter().all(|c|
            (32..48).contains(&c.0)
            && (batch.y_lo..=batch.y_hi).contains(&c.1)
            && (-16..0).contains(&c.2)), "{pos:?}");
        let mut rng = LegacyRandom::new(42);
        assert_eq!(pos, horizon_placement_positions(
            &mods, (32, 0, -16), &mut rng).unwrap());
        // Peak-triangle batches are honestly not expressible
        // as a Horizon trapezoid chain.
        assert!(ORE_BATCHES.iter().filter(|b| b.peak.is_some())
            .all(|b| ore_placement_modifiers(b).is_none()));
        // Rarity 1 always emits; random_chance 0 never does;
        // tree prefix = count then in_square.
        let mods = tree_placement_modifiers(
            Some(horizon_world::worldgen::value_provider::IntProvider::Constant(3)),
            None);
        let mut rng = LegacyRandom::new(7);
        let pos = horizon_placement_positions(
            &mods, (0, 64, 0), &mut rng).unwrap();
        assert_eq!(pos.len(), 3);
        assert!(pos.iter().all(|c| c.1 == 64
            && (0..16).contains(&c.0) && (0..16).contains(&c.2)));
        let mut rng = LegacyRandom::new(7);
        assert_eq!(horizon_placement_positions(
            &[placement_rarity(1)], (0, 64, 0), &mut rng)
            .unwrap(), vec![(0, 64, 0)]);
        let mut rng = LegacyRandom::new(7);
        assert!(horizon_placement_positions(
            &[placement_random_chance(0.0)], (0, 64, 0), &mut rng)
            .unwrap().is_empty());
        // World-query modifier with the pure context errors
        // (Horizon Unavailable), never guesses a height.
        let mut rng = LegacyRandom::new(7);
        assert!(horizon_placement_positions(
            &[PlacementModifier::Heightmap(
                horizon_world::heightmap::HeightmapType::OceanFloor)],
            (0, 0, 0), &mut rng).is_err());
        // Datapack JSON decodes via Horizon and runs.
        let m = horizon_placement_modifier(
            r#"{"type":"minecraft:in_square"}"#).unwrap();
        let mut rng = LegacyRandom::new(1);
        let pos = horizon_placement_positions(
            &[m], (16, 70, 16), &mut rng).unwrap();
        assert_eq!(pos.len(), 1);
        assert!((16..32).contains(&pos[0].0)
            && (16..32).contains(&pos[0].2));
    }

    #[test]
    fn bh_ore_bounds() {
        // Ore size bounds (Horizon decode 0..=64): no panic,
        // no giant allocation, no RNG draw consumed.
        let mut rng = LegacyRandom::new(3);
        assert!(ore_blob_cells(0, (0, 0, 0), &mut rng).is_empty());
        assert!(ore_blob_cells(65, (0, 0, 0), &mut rng).is_empty());
        assert!(scattered_ore_cells(-1, (0, 0, 0), &mut rng)
            .is_empty());
        assert!(scattered_ore_cells(65, (0, 0, 0), &mut rng)
            .is_empty());
        let mut fresh = LegacyRandom::new(3);
        assert_eq!(rng.next_long(), fresh.next_long());
    }

    #[test]
    fn bh_feature_registry_cached_per_thread() {
        // Speed regression pin: the synthetic registry is
        // built once per thread, not re-parsed from NBT on
        // every ore/scattered/replace-blob attempt.
        let first = horizon_feature_registry();
        let second = horizon_feature_registry();
        assert!(std::rc::Rc::ptr_eq(&first, &second));
        assert_eq!(
            first.default_state("minecraft:stone"),
            Some(HORIZON_FEATURE_STONE));
        // Sharing it across runs leaks no state between
        // them: interleaved bodies on one stream match
        // the same sequence replayed from scratch, cells
        // and RNG position alike.
        let run = |rng: &mut LegacyRandom| {
            (ore_blob_cells(17, (8, 40, 8), rng),
             scattered_ore_cells(3, (0, 200, 0), rng),
             horizon_replace_blob_cells(
                 (4, 64, 4), 2, 2, rng))
        };
        let mut a = LegacyRandom::new(42);
        let first_run = run(&mut a);
        let mut b = LegacyRandom::new(42);
        assert_eq!(first_run, run(&mut b));
        let tail = a.next_long();
        assert_eq!(tail, b.next_long());
        // A later run on the same thread (registry long
        // cached) still replays identically.
        let mut c = LegacyRandom::new(42);
        assert_eq!(first_run, run(&mut c));
        assert_eq!(tail, c.next_long());
    }

    #[test]
    fn bh_direct_horizon_feature_placement() {
        // Synthetic registry: the hard-coded stone id is the
        // registry's own default stone state.
        assert_eq!(
            horizon_feature_registry()
                .default_state("minecraft:stone"),
            Some(HORIZON_FEATURE_STONE));
        // Ore cells are Horizon's place output: deterministic
        // per stream, deduplicated, bounded around the origin,
        // and the stream advances exactly as a second run.
        for seed in 0..40i64 {
            let mut a = LegacyRandom::new(seed);
            let cells = ore_blob_cells(17, (8, 40, 8), &mut a);
            let mut b = LegacyRandom::new(seed);
            assert_eq!(cells,
                ore_blob_cells(17, (8, 40, 8), &mut b));
            assert_eq!(a.next_long(), b.next_long());
            let uniq: HashSet<_> = cells.iter().collect();
            assert_eq!(uniq.len(), cells.len());
            assert!(cells.iter().all(|c|
                (c.0 - 8).abs() <= 6 && (c.1 - 40).abs() <= 6
                && (c.2 - 8).abs() <= 6), "{cells:?}");
        }
        // Scattered: deterministic, at most size cells.
        let mut a = LegacyRandom::new(9);
        let cells = scattered_ore_cells(3, (0, 200, 0), &mut a);
        let mut b = LegacyRandom::new(9);
        assert_eq!(cells,
            scattered_ore_cells(3, (0, 200, 0), &mut b));
        assert!(cells.len() <= 3);
        // Replace blobs: radius 0 is exactly the origin;
        // radius 2 is the full Manhattan ball (25 cells);
        // invalid radii consume no RNG.
        let mut rng = LegacyRandom::new(1);
        assert_eq!(
            horizon_replace_blob_cells((4, 64, 4), 0, 0, &mut rng),
            vec![(4, 64, 4)]);
        let cells =
            horizon_replace_blob_cells((4, 64, 4), 2, 2, &mut rng);
        assert_eq!(cells.len(), 25, "{cells:?}");
        assert!(cells.iter().all(|c|
            (c.0 - 4).abs() + (c.1 - 64).abs()
            + (c.2 - 4).abs() <= 2));
        let mut fresh = LegacyRandom::new(1);
        assert!(horizon_replace_blob_cells(
            (0, 64, 0), 3, 2, &mut fresh).is_empty());
        assert!(horizon_replace_blob_cells(
            (0, 64, 0), 0, 13, &mut fresh).is_empty());
        let mut expect = LegacyRandom::new(1);
        assert_eq!(fresh.next_long(), expect.next_long());
        // Replace blobs on real terrain: descent from air
        // to the target plane, shell filtered to targets.
        let mut rng = LegacyRandom::new(1);
        assert_eq!(
            horizon_replace_blob_cells_in(
                (4, 70, 4), 0, 0, &mut rng, 0, 255,
                |_, y, _| y == 63),
            vec![(4, 63, 4)]);
        let cells = horizon_replace_blob_cells_in(
            (4, 70, 4), 1, 1, &mut rng, 0, 255,
            |_, y, _| y == 63);
        assert_eq!(cells.len(), 5, "{cells:?}");
        assert!(cells.iter().all(|c| c.1 == 63));
        // Dimension bounds: at/below min_y + 1 nothing
        // places and no radius draw is consumed (nether
        // floor), where overworld bounds would have placed.
        let mut rng = LegacyRandom::new(1);
        assert!(horizon_replace_blob_cells_in(
            (4, 1, 4), 2, 2, &mut rng, 0, 255,
            |_, _, _| true).is_empty());
        let mut expect = LegacyRandom::new(1);
        assert_eq!(rng.next_long(), expect.next_long());
        assert!(horizon_replace_blob_cells_in(
            (4, 64, 4), 1, 1, &mut rng, 255, 0,
            |_, _, _| true).is_empty());
    }
    #[test]
    fn outcome_final_cells_and_count_last_write_wins() {
        // Regression (speed): `final_cells` cloned
        // every write (property Vec included) into
        // its BTreeMap, overwritten writes included,
        // and `count` materialised that whole Vec
        // just to tally one name. Both now clone /
        // scan only survivors; pin the semantics the
        // swap must keep: last write wins per
        // position in both directions (a name
        // overwritten away counts 0, the overwriting
        // name counts once), final cells sorted by
        // position with the winner's properties.
        let cell = |pos, name, properties| HorizonPlacedCell {
            pos, name, properties,
        };
        let out = HorizonFeatureOutcome {
            placed: true,
            cells: vec![
                cell((2, 64, 2), "oak_leaves",
                     vec![("distance", "7")]),
                cell((1, 64, 1), "oak_log",
                     vec![("axis", "y")]),
                cell((2, 64, 2), "oak_leaves",
                     vec![("distance", "1")]),
                cell((3, 64, 3), "oak_leaves", Vec::new()),
                cell((3, 64, 3), "air", Vec::new()),
                cell((1, 64, 1), "oak_log",
                     vec![("axis", "x")]),
            ],
        };
        assert_eq!(out.count("oak_leaves"), 1);
        assert_eq!(out.count("oak_log"), 1);
        assert_eq!(out.count("air"), 1);
        assert_eq!(out.count("stone"), 0);
        assert_eq!(out.final_cells(), vec![
            cell((1, 64, 1), "oak_log",
                 vec![("axis", "x")]),
            cell((2, 64, 2), "oak_leaves",
                 vec![("distance", "1")]),
            cell((3, 64, 3), "air", Vec::new()),
        ]);
        let empty = HorizonFeatureOutcome::default();
        assert_eq!(empty.count("oak_log"), 0);
        assert!(empty.final_cells().is_empty());
    }

    #[test]
    fn bh_horizon_tree_and_vegetation_caller_ready() {
        // Flat grass ground at y=63, air above.
        let ground = |_x: i32, y: i32, _z: i32| {
            if y < 63 {
                Some("dirt")
            } else if y == 63 {
                Some("grass_block")
            } else {
                None
            }
        };
        // Oak tree via Horizon's TreeFeature: placed, trunk
        // logs + leaves with distance properties, below-
        // trunk dirt, deterministic per stream.
        let mut a = LegacyRandom::new(42);
        let out = horizon_tree_cells(
            "oak", (8, 64, 8), &mut a, ground)
            .expect("oak kind").expect("oak places");
        assert!(out.placed, "{out:?}");
        assert!(out.count("oak_log") >= 4, "{out:?}");
        assert!(out.count("oak_leaves") >= 20, "{out:?}");
        assert!(out.final_cells().iter()
            .filter(|c| c.name == "oak_leaves")
            .all(|c| c.properties.iter().any(|(k, v)|
                *k == "distance"
                && ["1", "2", "3", "4", "5", "6", "7"]
                    .contains(v))), "{out:?}");
        let mut b = LegacyRandom::new(42);
        let again = horizon_tree_cells(
            "oak", (8, 64, 8), &mut b, ground)
            .unwrap().unwrap();
        assert_eq!(out.cells, again.cells);
        assert_eq!(a.next_long(), b.next_long());
        // Every preset kind decodes against the palette
        // (placement may legitimately reject on this
        // ground, decode may not).
        for kind in ["oak", "oak_fancy", "oak_beehive",
                     "oak_swamp", "birch", "birch_beehive",
                     "birch_tall", "spruce", "pine",
                     "spruce_big", "pine_big", "jungle",
                     "jungle_big", "jungle_bush", "acacia",
                     "dark_oak", "pale_oak", "cherry",
                     "mangrove", "mangrove_tall", "azalea"] {
            let mut rng = LegacyRandom::new(7);
            let result = horizon_tree_cells(
                kind, (8, 64, 8), &mut rng, ground)
                .unwrap_or_else(|| panic!("kind {kind}"));
            assert!(result.is_ok(),
                    "{kind}: {:?}", result.err());
        }
        assert!(horizon_tree_cells(
            "nope", (0, 64, 0), &mut LegacyRandom::new(1),
            ground).is_none());
        // Fallen tree via Horizon: stump at origin plus
        // horizontal axis logs on the ground.
        let mut rng = LegacyRandom::new(3);
        let out = horizon_fallen_tree_cells(
            "oak_log", (4, 7), (8, 64, 8), &mut rng, ground)
            .expect("fallen places");
        assert!(out.placed);
        assert!(out.cells.iter().any(|c|
            c.pos == (8, 64, 8) && c.name == "oak_log"));
        assert!(out.final_cells().iter()
            .filter(|c| c.name == "oak_log")
            .any(|c| c.properties.iter().any(|(k, v)|
                *k == "axis" && (*v == "x" || *v == "z"))),
            "{out:?}");
        // Moss patch via Horizon vegetation_patch: ground
        // converted to moss_block, vegetation on top.
        let mut rng = LegacyRandom::new(11);
        let out = horizon_moss_patch_cells(
            false, false, (8, 64, 8), &mut rng, ground)
            .expect("moss patch places");
        assert!(out.placed, "{out:?}");
        assert!(out.count("moss_block") >= 10, "{out:?}");
        // Huge mushroom, bamboo, vines, chorus, multiface
        // smoke: decode + place without error.
        let mut rng = LegacyRandom::new(5);
        let out = horizon_huge_mushroom_cells(
            true, (8, 64, 8), &mut rng, ground)
            .expect("mushroom places");
        assert!(out.count("mushroom_stem") >= 3, "{out:?}");
        assert!(out.count("red_mushroom_block") >= 5,
                "{out:?}");
        let mut rng = LegacyRandom::new(5);
        let out = horizon_bamboo_cells(
            0.2, (8, 64, 8), &mut rng, ground,
            |_x, _z| 64)
            .expect("bamboo places");
        assert!(out.count("minecraft:bamboo") >= 3, "{out:?}");
        let wall = |x: i32, y: i32, _z: i32| {
            if x == 9 && y >= 60 {
                Some("stone")
            } else if y == 63 {
                Some("grass_block")
            } else if y < 63 {
                Some("dirt")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(5);
        let out = crate::live48::vines::horizon_vines_cells(
            (8, 66, 8), &mut rng, wall).expect("vine places");
        assert!(out.placed && out.count("vine") == 1,
                "{out:?}");
        let mut rng = LegacyRandom::new(5);
        let out = horizon_multiface_cells(
            "glow_lichen", &["stone"], (8, 66, 8),
            &mut rng, wall).expect("lichen places");
        assert!(out.count("glow_lichen") >= 1, "{out:?}");
        let end_ground = |_x: i32, y: i32, _z: i32| {
            if y <= 63 { Some("end_stone") } else { None }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_chorus_cells(
            (8, 64, 8), &mut rng, end_ground)
            .expect("chorus places");
        assert!(out.count("chorus_plant") >= 1, "{out:?}");
        // Placed feature: count + in_square + heightmap
        // over a simple_block, through Horizon's placer.
        let mut rng = LegacyRandom::new(9);
        let out = horizon_placed_feature_cells(
            "{\"feature\":{\"type\":\
             \"minecraft:simple_block\",\"to_place\":\
             {\"type\":\"minecraft:simple\",\"state\":\
             {\"id\":\"minecraft:short_grass\"}}},\
             \"placement\":[{\"type\":\"minecraft:count\",\
             \"count\":8},{\"type\":\"minecraft:in_square\"},\
             {\"type\":\"minecraft:heightmap\",\
             \"heightmap\":\"MOTION_BLOCKING_NO_LEAVES\"}]}",
            (0, 0, 0), &mut rng, ground)
            .expect("placed feature places");
        assert!(out.count("short_grass") >= 1, "{out:?}");
        assert!(out.final_cells().iter()
            .all(|c| c.pos.1 == 64), "{out:?}");
        // Wrapper-audit pins (vs worldgen bodies):
        // jungle kinds ignore vines, oak does not; azalea
        // foliage is the weighted flowering provider.
        assert!(horizon_tree_feature_json("jungle").unwrap()
            .contains("\"ignore_vines\":true"));
        assert!(horizon_tree_feature_json("jungle_big")
            .unwrap().contains("\"ignore_vines\":true"));
        assert!(horizon_tree_feature_json("oak").unwrap()
            .contains("\"ignore_vines\":false"));
        assert!(horizon_tree_feature_json("azalea").unwrap()
            .contains("flowering_azalea_leaves"));
        // Pale moss patch: carpet vegetation only, never
        // the lush azalea/grass entries.
        let mut rng = LegacyRandom::new(11);
        let out = horizon_moss_patch_cells(
            true, false, (8, 64, 8), &mut rng, ground)
            .expect("pale moss patch places");
        assert!(out.count("pale_moss_block") >= 1, "{out:?}");
        assert_eq!(out.count("azalea")
            + out.count("flowering_azalea")
            + out.count("short_grass"), 0, "{out:?}");
        // Invalid wrapper inputs error, consuming no RNG.
        let mut rng = LegacyRandom::new(5);
        assert!(horizon_bamboo_cells(
            f32::NAN, (8, 64, 8), &mut rng, ground,
            |_x, _z| 64).is_err());
        assert!(horizon_bamboo_cells(
            1.5, (8, 64, 8), &mut rng, ground,
            |_x, _z| 64).is_err());
        assert!(horizon_multiface_cells(
            "glow_lichen\"}", &["stone"], (8, 66, 8),
            &mut rng, ground).is_err());
        assert!(horizon_fallen_tree_cells(
            "oak_log", (7, 4), (8, 64, 8), &mut rng,
            ground).is_err());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
        // Unknown block in JSON is a decode error, not a
        // panic or silent placement.
        let mut rng = LegacyRandom::new(1);
        assert!(horizon_configured_feature_cells(
            "{\"type\":\"minecraft:simple_block\",\
             \"to_place\":{\"type\":\"minecraft:simple\",\
             \"state\":{\"id\":\"minecraft:no_such_block\"}}}",
            (0, 64, 0), &mut rng, ground).is_err());
    }

    #[test]
    fn bh_live48_block_pile_disk_tree_entries() {
        // Flat grass ground at y=63, air above (live48
        // block_pile/tree fixtures).
        let ground = |_x: i32, y: i32, _z: i32| {
            if y < 63 {
                Some("dirt")
            } else if y == 63 {
                Some("grass_block")
            } else {
                None
            }
        };
        // Melon pile via live48 block_pile: two layers
        // within radius 3, never the old single cell.
        let out = bedrock_melon_pile_cells(
            (0, 64, 0), &mut LegacyRandom::new(42), ground)
            .expect("melon pile places");
        assert!(out.placed && !out.cells.is_empty(), "{out:?}");
        assert!(out.cells.iter().all(|c| c.name == "melon"
            && c.pos.0.abs() <= 3 && c.pos.2.abs() <= 3
            && (64..=65).contains(&c.pos.1)), "{out:?}");
        // Sand disk via live48 disk over a submerged dirt
        // floor (live48 disk fixture): centre column
        // converts through the half-height scan.
        let dirt_floor = |_x: i32, y: i32, _z: i32| {
            if y <= 60 {
                Some("dirt")
            } else if y <= 62 {
                Some("water")
            } else {
                None
            }
        };
        let out = horizon_disk_cells(
            DiskKind::Sand, (0, 60, 0),
            &mut LegacyRandom::new(42), dirt_floor)
            .expect("sand disk places");
        assert!(out.placed && out.count("sand") >= 3, "{out:?}");
        assert_eq!(DiskKind::Sand.config().provider,
                   "sand");
        // Oak via live48 tree stamp: placed, Bedrock
        // names collected, unknown kind is None.
        let (stamp, cells) = horizon_tree_stamp_cells(
            "oak", (8, 64, 8), &mut LegacyRandom::new(42),
            ground)
            .expect("oak kind").expect("oak stamps");
        assert!(stamp.placed && stamp.stamped == cells.len()
            && stamp.skipped_unknown == 0, "{stamp:?}");
        assert!(cells.iter().any(|c|
            c.name == "minecraft:oak_log"), "{cells:?}");
        assert!(horizon_tree_stamp_cells(
            "nope", (0, 64, 0), &mut LegacyRandom::new(1),
            ground).is_none());
        // Coral via live48 vegetation: dry origin places
        // no coral blocks.
        let out = horizon_coral_cells(
            false, (8, 64, 8), &mut LegacyRandom::new(5),
            ground)
            .expect("coral decodes");
        assert!(out.final_cells().iter().all(|c|
            !c.name.ends_with("_coral_block")), "{out:?}");
    }

    #[test]
    fn bh_disk_placement_on_bundle() {
        // Caller-ready bundle (disk audit 2026-12-16):
        // identical outcome/RNG to the live cells-only
        // entry, plus the checked postprocessing marks
        // that entry discards. Submerged dirt floor
        // (live48 disk fixture): converted run heads
        // sit at y=60, so Horizon's mark_above marks
        // the two water cells above them.
        let dirt_floor = |_x: i32, y: i32, _z: i32| {
            if y <= 60 {
                Some("dirt")
            } else if y <= 62 {
                Some("water")
            } else {
                None
            }
        };
        let terrain = crate::live48::disk::DiskTerrain::
            capture(
                DiskKind::Sand.config(), (0, 60, 0),
                dirt_floor);
        let mut rng = LegacyRandom::new(42);
        let placement = horizon_disk_placement_on(
            DiskKind::Sand, (0, 60, 0), &mut rng, &terrain)
            .expect("disk placement bundle");
        let mut rng_on = LegacyRandom::new(42);
        let outcome_on = horizon_disk_cells_on(
            DiskKind::Sand, (0, 60, 0), &mut rng_on,
            &terrain)
            .expect("live cells-only disk");
        assert_eq!(placement.outcome, outcome_on);
        assert!(placement.outcome.placed
            && placement.outcome.count("sand") >= 3,
            "{placement:?}");
        assert_eq!(rng.next_long(), rng_on.next_long());
        assert!(!placement.postprocessing.is_empty(),
            "{placement:?}");
        assert!(placement.postprocessing.iter().all(
            |&(_, y, _)| (61..=62).contains(&y)),
            "{placement:?}");
        let mut sorted = placement.postprocessing.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(placement.postprocessing, sorted);
        // Snapshot mismatch (captured for clay, placed
        // as sand) errors before any RNG draw, exactly
        // like the live entry it would replace.
        let wrong = crate::live48::disk::DiskTerrain::
            capture(
                DiskKind::Clay.config(), (0, 60, 0),
                dirt_floor);
        let mut rng = LegacyRandom::new(7);
        assert!(horizon_disk_placement_on(
            DiskKind::Sand, (0, 60, 0), &mut rng, &wrong)
            .is_err());
        let mut expect = LegacyRandom::new(7);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn bh_disk_gated_placement_entries() {
        // Integrator lane 2026-12-16: live48 disk's
        // origin-gated + recorded-effects entries,
        // exposed through features. Gated origins
        // return empty with NO radius draw; ungated
        // equals the bundle entry on the same stream.
        // LIVE: worldgen's two disk sites run these
        // gated entries + queue marks (module ledger).
        let dirt_floor = |_x: i32, y: i32, _z: i32| {
            if y <= 60 {
                Some("dirt")
            } else if y <= 62 {
                Some("water")
            } else {
                None
            }
        };
        let sand = crate::live48::disk::DiskTerrain::
            capture(
                DiskKind::Sand.config(), (0, 60, 0),
                dirt_floor);
        // Underwater, ungated (floor 60 < SEA_LEVEL-1):
        // identical placement + stream to the bundle.
        let mut rng = LegacyRandom::new(42);
        let gated = horizon_underwater_disk_placement_on(
            DiskKind::Sand, 60, (0, 60, 0), &mut rng,
            &sand)
            .expect("underwater gated entry");
        let mut rng_bundle = LegacyRandom::new(42);
        let bundle = horizon_disk_placement_on(
            DiskKind::Sand, (0, 60, 0), &mut rng_bundle,
            &sand)
            .expect("disk bundle");
        assert_eq!(gated, bundle);
        assert_eq!(rng.next_long(), rng_bundle.next_long());
        // Recorded-effects entry: same outcome, marks
        // equal the bundle's once sorted/deduplicated.
        let mut rng_fx = LegacyRandom::new(42);
        let (outcome_fx, effects) =
            horizon_disk_cells_on_with_effects(
                DiskKind::Sand, (0, 60, 0), &mut rng_fx,
                &sand)
                .expect("disk with-effects entry");
        assert_eq!(outcome_fx, bundle.outcome);
        let mut marks = effects.postprocessing.clone();
        marks.sort_unstable();
        marks.dedup();
        assert_eq!(marks, bundle.postprocessing);
        assert!(effects.block_ticks.is_empty()
            && effects.fluid_ticks.is_empty()
            && effects.spawners.is_empty()
            && effects.loot.is_empty());
        // Underwater, dry origin (floor >= SEA_LEVEL-1):
        // empty, no draw. Grass kind: wiring-bug Err,
        // also no draw.
        for (kind, floor) in
            [(DiskKind::Sand, SEA_LEVEL - 1),
             (DiskKind::Grass, 60)]
        {
            let mut rng = LegacyRandom::new(7);
            let out = horizon_underwater_disk_placement_on(
                kind, floor, (0, 60, 0), &mut rng, &sand);
            if kind == DiskKind::Grass {
                assert!(out.is_err(), "{out:?}");
            } else {
                let out = out.expect("dry-gated disk");
                assert!(!out.outcome.placed
                    && out.outcome.cells.is_empty()
                    && out.postprocessing.is_empty(),
                    "{out:?}");
            }
            let mut expect = LegacyRandom::new(7);
            assert_eq!(rng.next_long(), expect.next_long());
        }
        // Mangrove grass over a mud floor at y=64.
        let mud_floor = |_x: i32, y: i32, _z: i32| {
            if y <= 64 { Some("mud") } else { None }
        };
        let grass = crate::live48::disk::DiskTerrain::
            capture(
                DiskKind::Grass.config(), (0, 64, 0),
                mud_floor);
        let mut rng = LegacyRandom::new(42);
        let gated = horizon_mangrove_disk_placement_on(
            true, 64, (0, 64, 0), &mut rng, &grass)
            .expect("mangrove gated entry");
        let mut rng_bundle = LegacyRandom::new(42);
        let bundle = horizon_disk_placement_on(
            DiskKind::Grass, (0, 64, 0), &mut rng_bundle,
            &grass)
            .expect("mangrove bundle");
        assert_eq!(gated, bundle);
        assert!(gated.outcome.placed
            && gated.outcome.count("grass_block") >= 13,
            "{gated:?}");
        assert_eq!(rng.next_long(), rng_bundle.next_long());
        // Non-mangrove origin and submerged mangrove
        // origin both gate out empty, no radius draw —
        // the behaviour the live centre-gated site does
        // not have yet.
        for (is_mangrove, height) in
            [(false, 64), (true, SEA_LEVEL - 2)]
        {
            let mut rng = LegacyRandom::new(7);
            let out = horizon_mangrove_disk_placement_on(
                is_mangrove, height, (0, 64, 0), &mut rng,
                &grass)
                .expect("gated-out mangrove disk");
            assert!(!out.outcome.placed
                && out.outcome.cells.is_empty()
                && out.postprocessing.is_empty(),
                "{out:?}");
            let mut expect = LegacyRandom::new(7);
            assert_eq!(rng.next_long(), expect.next_long());
        }
        // Gate/overlay re-exports are live48 disk's
        // pinned forms (worldgen readers still open-code
        // them; these pins keep the switch honest).
        assert!(underwater_column_gated(SEA_LEVEL - 1));
        assert!(!underwater_column_gated(SEA_LEVEL - 2));
        assert!(mangrove_column_gated(false, 64));
        assert!(mangrove_column_gated(true, SEA_LEVEL - 2));
        assert!(mangrove_origin_ok(true, 64));
        assert_eq!(underwater_overlay_name("mud"),
                   "minecraft:mud");
        assert_eq!(underwater_overlay_name("stone"),
                   "minecraft:stone");
        assert_eq!(mangrove_overlay_name("mud"),
                   "minecraft:mud");
        assert_eq!(mangrove_overlay_name("water"),
                   "minecraft:stone");
    }

    #[test]
    fn bh_wave5_rule_test_phase_a_and_attempt_contract() {
        // Phase A geometry JSON: block_match stone, no
        // placeholder predicate, size bound enforced.
        for json in [
            crate::live48::rule_test::
                geometry_ore_feature_json(17),
            crate::live48::rule_test::
                geometry_scattered_ore_feature_json(3),
        ] {
            let json = json.expect("in-bound size");
            assert!(json.contains("block_match"), "{json}");
            assert!(json.contains("minecraft:stone"),
                    "{json}");
        }
        assert!(crate::live48::rule_test::
            geometry_ore_feature_json(65).is_none());
        assert!(crate::live48::rule_test::
            geometry_scattered_ore_feature_json(-1)
            .is_none());
        // Ore/scattered geometry still places and is
        // deterministic per stream (phase A is
        // output-neutral in the all-stone world);
        // out-of-bound sizes place nothing, draw none.
        let mut a = LegacyRandom::new(42);
        let cells = ore_blob_cells(17, (8, 32, 8), &mut a);
        assert!(!cells.is_empty());
        let mut b = LegacyRandom::new(42);
        assert_eq!(cells,
                   ore_blob_cells(17, (8, 32, 8), &mut b));
        assert_eq!(a.next_long(), b.next_long());
        let mut a = LegacyRandom::new(42);
        let cells =
            scattered_ore_cells(3, (8, 32, 8), &mut a);
        let mut b = LegacyRandom::new(42);
        assert_eq!(cells, scattered_ore_cells(
            3, (8, 32, 8), &mut b));
        assert_eq!(a.next_long(), b.next_long());
        let mut rng = LegacyRandom::new(1);
        assert!(ore_blob_cells(0, (0, 0, 0), &mut rng)
            .is_empty());
        assert!(scattered_ore_cells(
            65, (0, 0, 0), &mut rng).is_empty());
        let mut expect = LegacyRandom::new(1);
        assert_eq!(rng.next_long(), expect.next_long());
        // Moss/hay/multiface attempt contract: one
        // caller-origin attempt, deterministic per
        // stream; no density is asserted or invented.
        let ground = |_x: i32, y: i32, _z: i32| {
            if y < 63 {
                Some("dirt")
            } else if y == 63 {
                Some("grass_block")
            } else {
                None
            }
        };
        let mut a = LegacyRandom::new(11);
        let moss = horizon_moss_patch_cells(
            false, false, (8, 64, 8), &mut a, ground)
            .expect("moss attempt");
        let mut b = LegacyRandom::new(11);
        assert_eq!(moss.cells, horizon_moss_patch_cells(
            false, false, (8, 64, 8), &mut b, ground)
            .expect("moss attempt").cells);
        assert_eq!(a.next_long(), b.next_long());
        let mut a = LegacyRandom::new(42);
        let hay = bedrock_hay_pile_cells(
            (0, 64, 0), &mut a, ground)
            .expect("hay attempt");
        assert!(hay.placed && !hay.cells.is_empty(),
                "{hay:?}");
        assert!(hay.cells.iter().all(|c|
            c.name == "hay_block"
            && c.pos.0.abs() <= 3 && c.pos.2.abs() <= 3
            && (64..=65).contains(&c.pos.1)), "{hay:?}");
        let mut b = LegacyRandom::new(42);
        assert_eq!(hay.cells, bedrock_hay_pile_cells(
            (0, 64, 0), &mut b, ground)
            .expect("hay attempt").cells);
        assert_eq!(a.next_long(), b.next_long());
        let wall = |x: i32, y: i32, _z: i32| {
            if x == 9 && y >= 60 {
                Some("stone")
            } else if y == 63 {
                Some("grass_block")
            } else if y < 63 {
                Some("dirt")
            } else {
                None
            }
        };
        let mut a = LegacyRandom::new(5);
        let lichen = horizon_multiface_cells(
            "glow_lichen", &["stone"], (8, 66, 8),
            &mut a, wall).expect("multiface attempt");
        assert!(lichen.count("glow_lichen") >= 1,
                "{lichen:?}");
        let mut b = LegacyRandom::new(5);
        assert_eq!(lichen.cells, horizon_multiface_cells(
            "glow_lichen", &["stone"], (8, 66, 8),
            &mut b, wall).expect("multiface attempt")
            .cells);
        assert_eq!(a.next_long(), b.next_long());
        // Invalid multiface input errors, draws no RNG.
        let mut rng = LegacyRandom::new(5);
        assert!(horizon_multiface_cells(
            "glow_lichen", &[], (8, 66, 8), &mut rng,
            wall).is_err());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn bh_decoration_pile_attempts() {
        let ground = |_x: i32, y: i32, _z: i32| {
            if y < 63 {
                Some("dirt")
            } else if y == 63 {
                Some("grass_block")
            } else {
                None
            }
        };
        // Hay attempt, rarity 1: origin inside the
        // chunk on the surface, Horizon pile cells.
        let attempt = decoration_hay_pile_attempt(
            2, -1, 1, &mut LegacyRandom::new(42),
            |_lx, _lz| Some(63), ground)
            .expect("hay attempt")
            .expect("rarity 1 + gate pass");
        assert!((32..48).contains(&attempt.origin.0)
            && (-16..0).contains(&attempt.origin.2)
            && attempt.origin.1 == 64, "{attempt:?}");
        assert!(attempt.outcome.placed
            && !attempt.outcome.cells.is_empty()
            && attempt.outcome.cells.iter().all(|c|
                c.name == "hay_block"
                && (c.pos.0 - attempt.origin.0).abs() <= 3
                && (c.pos.2 - attempt.origin.2).abs() <= 3
                && (64..=65).contains(&c.pos.1)),
            "{attempt:?}");
        // Deterministic per stream.
        let again = decoration_hay_pile_attempt(
            2, -1, 1, &mut LegacyRandom::new(42),
            |_lx, _lz| Some(63), ground)
            .expect("hay attempt").expect("gate pass");
        assert_eq!(attempt, again);
        // Column gate rejects: no attempt, but the
        // rarity/in_square draws still happened
        // (vanilla order), deterministically.
        let mut a = LegacyRandom::new(7);
        assert!(decoration_hay_pile_attempt(
            0, 0, 1, &mut a, |_lx, _lz| None, ground)
            .expect("gated attempt").is_none());
        let mut b = LegacyRandom::new(7);
        assert!(decoration_hay_pile_attempt(
            0, 0, 1, &mut b, |_lx, _lz| None, ground)
            .expect("gated attempt").is_none());
        assert_eq!(a.next_long(), b.next_long());
        // Invalid inputs error before any RNG draw.
        for bad in [
            decoration_hay_pile_attempt(
                0, 0, 0, &mut LegacyRandom::new(5),
                |_lx, _lz| Some(63), ground),
        ] {
            assert!(bad.is_err(), "{bad:?}");
        }
        let mut rng = LegacyRandom::new(5);
        assert!(decoration_hay_pile_attempt(
            0, 0, 0, &mut rng, |_lx, _lz| Some(63), ground)
            .is_err());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn bh_group_e_effects_recording_and_sculk_patch() {
        let ground = |_x: i32, y: i32, _z: i32| {
            if y < 63 {
                Some("dirt")
            } else if y == 63 {
                Some("grass_block")
            } else {
                None
            }
        };
        // simple_block schedule_tick: exactly one block
        // tick at the origin, delay 1, recorded by
        // Horizon — not reconstructed from cells.
        let json = "{\"type\":\"minecraft:simple_block\",\
            \"schedule_tick\":true,\"to_place\":\
            {\"type\":\"minecraft:simple\",\"state\":\
            {\"id\":\"minecraft:poppy\"}}}" ;
        let (out, fx) =
            horizon_configured_feature_cells_with_effects(
                json, (8, 64, 8),
                &mut LegacyRandom::new(5), ground)
            .expect("scheduled poppy places");
        assert!(out.placed && out.count("poppy") == 1,
                "{out:?}");
        assert_eq!(fx.block_ticks, vec![ScheduledBlockTick {
            pos: (8, 64, 8), block: "poppy", delay: 1,
        }]);
        assert!(fx.fluid_ticks.is_empty()
            && fx.postprocessing.is_empty(), "{fx:?}");
        // Unscheduled twin records no tick; plain entry
        // still places (effects discarded explicitly).
        let json = "{\"type\":\"minecraft:simple_block\",\
            \"to_place\":{\"type\":\"minecraft:simple\",\
            \"state\":{\"id\":\"minecraft:poppy\"}}}" ;
        let (_, fx) =
            horizon_configured_feature_cells_with_effects(
                json, (8, 64, 8),
                &mut LegacyRandom::new(5), ground)
            .expect("unscheduled poppy places");
        assert!(fx.block_ticks.is_empty(), "{fx:?}");
        // Placed chain: every successful attempt's tick
        // is recorded at its own origin (the live48
        // simple_block step-5 gap).
        let placed_json = "{\"feature\":{\"type\":\
            \"minecraft:simple_block\",\
            \"schedule_tick\":true,\"to_place\":\
            {\"type\":\"minecraft:simple\",\"state\":\
            {\"id\":\"minecraft:short_grass\"}}},\
            \"placement\":[{\"type\":\"minecraft:count\",\
            \"count\":8},{\"type\":\"minecraft:in_square\"},\
            {\"type\":\"minecraft:heightmap\",\
            \"heightmap\":\"MOTION_BLOCKING_NO_LEAVES\"}]}" ;
        let (out, fx) =
            horizon_placed_feature_cells_with_effects(
                placed_json, (0, 0, 0),
                &mut LegacyRandom::new(9), ground)
            .expect("placed scheduled grass");
        assert!(!fx.block_ticks.is_empty(), "{fx:?}");
        // One tick per successful attempt: at least the
        // distinct final cells (two attempts may share
        // a column), at most the attempt count, and
        // every tick lands on a stamped cell.
        assert!(fx.block_ticks.len()
                >= out.count("short_grass")
                && fx.block_ticks.len() <= 8,
                "{out:?} {fx:?}");
        assert!(fx.block_ticks.iter().all(|t|
            out.final_cells().iter()
                .any(|c| c.pos == t.pos)), "{out:?} {fx:?}");
        assert!(fx.block_ticks.iter().all(|t|
            t.block == "short_grass" && t.delay == 1
            && t.pos.1 == 64
            && (0..16).contains(&t.pos.0)
            && (0..16).contains(&t.pos.2)), "{fx:?}");
        // Sculk patch over a deepslate floor: Horizon's
        // spreader converts replaceable support to
        // sculk and/or spreads vein (impossible while
        // the sculk tags were unbound), vein writes
        // mark postprocessing, deterministic per stream.
        let deep = |_x: i32, y: i32, _z: i32| {
            (y <= 40).then_some("deepslate")
        };
        let params = SculkPatchParams {
            charge_count: 8,
            amount_per_charge: 10,
            spread_attempts: 32,
            growth_rounds: 1,
            spread_rounds: 3,
        };
        let mut a = LegacyRandom::new(42);
        let (out, fx) =
            horizon_sculk_patch_cells_with_effects(
                params, (8, 41, 8), &mut a, deep)
            .expect("sculk patch places");
        assert!(out.placed, "{out:?}");
        assert!(out.count("sculk") + out.count("sculk_vein")
                >= 1, "{out:?}");
        // Air/water finals are discharged vein cells
        // (Horizon on_discharged), not foreign writes.
        assert!(out.final_cells().iter().all(|c|
            matches!(c.name, "sculk" | "sculk_vein"
                     | "sculk_sensor" | "sculk_shrieker"
                     | "air" | "water")),
            "{out:?}");
        assert!(!fx.postprocessing.is_empty(), "{fx:?}");
        let mut b = LegacyRandom::new(42);
        let again = horizon_sculk_patch_cells(
            params, (8, 41, 8), &mut b, deep)
            .expect("sculk patch again");
        assert_eq!(out.cells, again.cells);
        assert_eq!(a.next_long(), b.next_long());
        // Solid origin with no sculk/vein: places
        // nothing (Horizon can_spread_from), no error.
        let out = horizon_sculk_patch_cells(
            params, (8, 40, 8),
            &mut LegacyRandom::new(42), deep)
            .expect("buried origin is a rejection");
        assert!(!out.placed && out.cells.is_empty(),
                "{out:?}");
        // Invalid params error before any RNG draw.
        let mut rng = LegacyRandom::new(5);
        for bad in [
            SculkPatchParams { charge_count: 0, ..params },
            SculkPatchParams { amount_per_charge: 501,
                               ..params },
            SculkPatchParams { spread_rounds: 9, ..params },
        ] {
            assert!(horizon_sculk_patch_cells(
                bad, (8, 41, 8), &mut rng, deep).is_err());
        }
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn bh_nether_glowstone_cluster_dispatcher_arm() {
        // Open cavern air under a netherrack ceiling.
        let cavern = |_x: i32, y: i32, _z: i32| {
            (y >= 80).then_some("netherrack")
        };
        // Preset: one Horizon spread cluster, origin
        // seeded, every cell glowstone inside the
        // vanilla box (xz +-7, y -11..=0), deterministic
        // per stream including the post-draw state.
        let mut a = LegacyRandom::new(42);
        let out = horizon_glowstone_cluster_cells_in(
            (8, 70, 8), &mut a, cavern, 0, 127)
            .expect("glowstone cluster places");
        assert!(out.placed, "{out:?}");
        assert!(out.count("glowstone") >= 5, "{out:?}");
        assert!(out.final_cells().iter().all(|c|
            c.name == "glowstone"
            && (1..=15).contains(&c.pos.0)
            && (59..=70).contains(&c.pos.1)
            && (1..=15).contains(&c.pos.2)), "{out:?}");
        assert!(out.final_cells().iter()
            .any(|c| c.pos == (8, 70, 8)), "{out:?}");
        let mut b = LegacyRandom::new(42);
        let again = horizon_glowstone_cluster_cells_in(
            (8, 70, 8), &mut b, cavern, 0, 127)
            .expect("glowstone cluster again");
        assert_eq!(out.cells, again.cells);
        assert_eq!(a.next_long(), b.next_long());
        // Configured dispatcher arm: the datapack type
        // Horizon itself has no arm for places the
        // identical cluster on the identical stream.
        let via_arm = horizon_configured_feature_cells(
            "{\"type\":\"minecraft:glowstone_blob\"}",
            (8, 70, 8), &mut LegacyRandom::new(42),
            cavern)
            .expect("glowstone_blob arm places");
        assert_eq!(out.cells, via_arm.cells);
        // Guard: solid above the origin rejects with
        // no cells and no RNG drawn (vanilla
        // isEmptyBlock(origin.above())), prefixed
        // names included.
        let capped = |_x: i32, y: i32, _z: i32| {
            (y >= 71).then_some("minecraft:netherrack")
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_glowstone_cluster_cells_in(
            (8, 70, 8), &mut rng, capped, 0, 127)
            .expect("capped origin is a rejection");
        assert!(!out.placed && out.cells.is_empty(),
                "{out:?}");
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
        // Config keys beside `type` error before any
        // RNG draw instead of being silently dropped.
        let mut rng = LegacyRandom::new(5);
        assert!(horizon_configured_feature_cells(
            "{\"type\":\"minecraft:glowstone_blob\",\
             \"attempts\":10}",
            (8, 70, 8), &mut rng, cavern).is_err());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
        // Placed arm: guard filter appended last, so a
        // capped attempt origin emits no cells while an
        // open one clusters.
        let placed_json = "{\"feature\":{\"type\":\
            \"minecraft:glowstone_blob\"},\"placement\":[]}";
        let out = horizon_placed_feature_cells(
            placed_json, (8, 70, 8),
            &mut LegacyRandom::new(42), cavern)
            .expect("placed glowstone places");
        assert!(out.count("glowstone") >= 5, "{out:?}");
        let out = horizon_placed_feature_cells(
            placed_json, (8, 70, 8),
            &mut LegacyRandom::new(42), capped)
            .expect("placed capped glowstone filters");
        assert!(out.cells.is_empty(), "{out:?}");
        // Nested glowstone_blob errors rather than
        // placing guardless.
        assert!(horizon_placed_feature_cells(
            "{\"feature\":{\"type\":\
             \"minecraft:sequence\",\"features\":[\
             {\"feature\":{\"type\":\
              \"minecraft:glowstone_blob\"},\
              \"placement\":[]}]},\"placement\":[]}",
            (8, 70, 8), &mut LegacyRandom::new(42),
            cavern).is_err());
        // Inverted nether bounds error before any draw.
        let mut rng = LegacyRandom::new(5);
        assert!(horizon_glowstone_cluster_cells_in(
            (8, 70, 8), &mut rng, cavern, 127, 0)
            .is_err());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn bh_decoration_moss_multiface_attempts() {
        // Floor moss: count/in_square/height positions
        // scanned onto the floor air cell, Horizon
        // patch converts ground to moss_block.
        let ground = |_x: i32, y: i32, _z: i32| {
            if y < 63 {
                Some("dirt")
            } else if y == 63 {
                Some("grass_block")
            } else {
                None
            }
        };
        let run_moss = |seed: i64| {
            decoration_moss_patch_attempts(
                false, false, PatchSurface::Floor,
                2, -1, 4, (40, 60),
                &mut LegacyRandom::new(seed),
                |x, _y, z| Some((x, 64, z)), ground)
                .expect("moss attempts")
        };
        let attempts = run_moss(42);
        assert_eq!(attempts.len(), 4, "{attempts:?}");
        assert!(attempts.iter().all(|a|
            (32..48).contains(&a.origin.0)
            && (-16..0).contains(&a.origin.2)
            && a.origin.1 == 64), "{attempts:?}");
        assert!(attempts.iter()
            .map(|a| a.outcome.count("moss_block"))
            .sum::<usize>() >= 10, "{attempts:?}");
        // Deterministic per stream, scan included.
        assert_eq!(attempts, run_moss(42));
        // Ceiling moss: ground above the origin cell
        // converts; no floor ground is invented.
        let ceiling = |_x: i32, y: i32, _z: i32| {
            (y >= 65).then_some("stone")
        };
        let attempts = decoration_moss_patch_attempts(
            false, false, PatchSurface::Ceiling,
            0, 0, 2, (40, 60),
            &mut LegacyRandom::new(42),
            |x, _y, z| Some((x, 64, z)), ceiling)
            .expect("ceiling moss attempts");
        assert!(attempts.iter().all(|a|
            a.outcome.final_cells().iter().all(|c|
                c.name != "moss_block" || c.pos.1 >= 65)),
            "{attempts:?}");
        assert!(attempts.iter()
            .map(|a| a.outcome.count("moss_block"))
            .sum::<usize>() >= 1, "{attempts:?}");
        // Scan rejects every position: no attempts,
        // but placement draws still happened
        // (deterministically, vanilla order).
        let mut a = LegacyRandom::new(7);
        assert!(decoration_moss_patch_attempts(
            false, false, PatchSurface::Floor,
            0, 0, 4, (40, 60), &mut a,
            |_x, _y, _z| None, ground)
            .expect("gated moss").is_empty());
        let mut b = LegacyRandom::new(7);
        assert!(decoration_moss_patch_attempts(
            false, false, PatchSurface::Floor,
            0, 0, 4, (40, 60), &mut b,
            |_x, _y, _z| None, ground)
            .expect("gated moss").is_empty());
        assert_eq!(a.next_long(), b.next_long());
        // Multiface: scan lands beside the wall face,
        // Horizon growth writes stamp-ready lichen.
        let wall = |x: i32, y: i32, _z: i32| {
            if x == 9 && y >= 60 {
                Some("stone")
            } else if y == 63 {
                Some("grass_block")
            } else if y < 63 {
                Some("dirt")
            } else {
                None
            }
        };
        let run_lichen = |seed: i64| {
            decoration_multiface_attempts(
                "glow_lichen", &["stone"],
                MultifaceFaces::ALL,
                0, 0, 3, (60, 70),
                &mut LegacyRandom::new(seed),
                |_x, _y, _z| Some((8, 66, 8)), wall)
                .expect("lichen attempts")
        };
        let attempts = run_lichen(5);
        assert_eq!(attempts.len(), 3, "{attempts:?}");
        assert!(attempts.iter()
            .map(|a| a.outcome.count("glow_lichen"))
            .sum::<usize>() >= 1, "{attempts:?}");
        assert_eq!(attempts, run_lichen(5));
        // Zero attempts: empty, no placement draws.
        let mut rng = LegacyRandom::new(5);
        assert!(decoration_multiface_attempts(
            "sculk_vein", &["deepslate"],
            MultifaceFaces::ALL, 0, 0, 0, (0, 10),
            &mut rng, |x, y, z| Some((x, y, z)), wall)
            .expect("zero attempts").is_empty());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
        // Invalid inputs error before any RNG draw:
        // negative/oversized attempts, reversed or
        // out-of-world y-range, non-multiface block,
        // empty can_be_placed_on, all-false faces.
        let mut rng = LegacyRandom::new(5);
        assert!(decoration_moss_patch_attempts(
            false, false, PatchSurface::Floor,
            0, 0, -1, (40, 60), &mut rng,
            |x, y, z| Some((x, y, z)), ground).is_err());
        assert!(decoration_moss_patch_attempts(
            false, false, PatchSurface::Floor,
            0, 0, 1, (60, 40), &mut rng,
            |x, y, z| Some((x, y, z)), ground).is_err());
        assert!(decoration_multiface_attempts(
            "resin_clump", &["stone"],
            MultifaceFaces::ALL, 0, 0, 1, (60, 70),
            &mut rng, |x, y, z| Some((x, y, z)), wall)
            .is_err());
        assert!(decoration_multiface_attempts(
            "glow_lichen", &[], MultifaceFaces::ALL,
            0, 0, 1, (60, 70), &mut rng,
            |x, y, z| Some((x, y, z)), wall).is_err());
        assert!(decoration_multiface_attempts(
            "glow_lichen", &["stone"],
            MultifaceFaces { floor: false,
                             ceiling: false,
                             wall: false },
            0, 0, 1, (60, 70), &mut rng,
            |x, y, z| Some((x, y, z)), wall).is_err());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn bh_palette_lush_plants_and_multiface_defaults() {
        // Palette lane (2026-12-16): lush-cave plants and
        // the polished family decode and place through
        // Horizon's dispatcher instead of failing decode
        // / reading as stone.
        let ground = |_x: i32, y: i32, _z: i32| {
            if y < 63 {
                Some("clay")
            } else if y == 63 {
                Some("moss_block")
            } else {
                None
            }
        };
        let simple = |state: &str| {
            format!(
                "{{\"type\":\"minecraft:simple_block\",\
                 \"to_place\":{{\"type\":\
                 \"minecraft:simple\",\"state\":{state}}}}}")
        };
        let mut rng = LegacyRandom::new(3);
        let out = horizon_configured_feature_cells(
            &simple(
                "{\"id\":\"minecraft:small_dripleaf\",\
                 \"properties\":{\"half\":\"upper\"}}"),
            (8, 64, 8), &mut rng, ground)
            .expect("small_dripleaf decodes");
        assert_eq!(out.count("small_dripleaf"), 1, "{out:?}");
        assert!(out.final_cells()[0].properties.iter()
            .any(|(k, v)| *k == "half" && *v == "upper"),
            "{out:?}");
        // Hanging plants under a stone ceiling.
        let ceiling = |_x: i32, y: i32, _z: i32| {
            (y >= 65).then_some("stone")
        };
        for name in ["cave_vines", "cave_vines_plant",
                     "spore_blossom"] {
            let mut rng = LegacyRandom::new(3);
            let out = horizon_configured_feature_cells(
                &simple(&format!(
                    "{{\"id\":\"minecraft:{name}\"}}")),
                (8, 64, 8), &mut rng, ceiling)
                .unwrap_or_else(|e| {
                    panic!("{name} decodes: {e}")
                });
            assert_eq!(out.count(name), 1, "{name}: {out:?}");
        }
        let mut rng = LegacyRandom::new(3);
        let out = horizon_configured_feature_cells(
            &simple(
                "{\"id\":\"minecraft:big_dripleaf\"}"),
            (8, 64, 8), &mut rng, ground)
            .expect("big_dripleaf decodes");
        assert_eq!(out.count("big_dripleaf"), 1, "{out:?}");
        // Polished names are valid can_be_placed_on
        // members now (BDS moss/vein lists name them).
        let wall = |x: i32, y: i32, _z: i32| {
            if x == 9 && y >= 60 {
                Some("polished_andesite")
            } else if y == 63 {
                Some("grass_block")
            } else if y < 63 {
                Some("dirt")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(5);
        let out = horizon_multiface_cells(
            "glow_lichen", &["polished_andesite"],
            (8, 66, 8), &mut rng, wall)
            .expect("polished wall decodes");
        assert!(out.count("glow_lichen") >= 1, "{out:?}");
        // Multiface defaults: the faces entry runs the
        // block's vanilla spread (vein 1.0, not the old
        // hardcoded 0.5), cell-for-cell vs live48 at
        // that spread on the same stream; the plain
        // entry is live48's default-faces entry.
        let stone_wall = |x: i32, y: i32, _z: i32| {
            if x == 9 && y >= 60 {
                Some("deepslate")
            } else if y == 63 {
                Some("grass_block")
            } else if y < 63 {
                Some("dirt")
            } else {
                None
            }
        };
        let vein = horizon_multiface_cells_faces(
            "sculk_vein", &["deepslate"],
            MultifaceFaces::ALL, (8, 66, 8),
            &mut LegacyRandom::new(5), stone_wall)
            .expect("vein places");
        let vein_ref = crate::live48::vegetation::
            horizon_multiface_cells_with_faces(
                "sculk_vein", &["deepslate"], 20, 1.0,
                MultifaceFaces::ALL, (8, 66, 8),
                &mut LegacyRandom::new(5), stone_wall)
            .expect("vein reference places");
        assert_eq!(vein.cells, vein_ref.cells);
        assert!(vein.count("sculk_vein") >= 1, "{vein:?}");
        let lichen = horizon_multiface_cells(
            "glow_lichen", &["deepslate"], (8, 66, 8),
            &mut LegacyRandom::new(5), stone_wall)
            .expect("lichen places");
        let lichen_ref = crate::live48::vegetation::
            horizon_multiface_cells(
                "glow_lichen", &["deepslate"], (8, 66, 8),
                &mut LegacyRandom::new(5), stone_wall)
            .expect("lichen reference places");
        assert_eq!(lichen.cells, lichen_ref.cells);
        // No floor growth under the vanilla faces: every
        // lichen cell's stamp-ready bits lack the down
        // (floor-attachment) bit 1.
        assert!(lichen.final_cells().iter().all(|c| {
            c.properties.iter()
                .find(|(k, _)| {
                    *k == "multi_face_direction_bits"
                })
                .and_then(|(_, v)| v.parse::<i32>().ok())
                .is_some_and(|bits| bits & 1 == 0)
        }), "{lichen:?}");
    }

    #[test]
    fn bh_cave_vine_drawn_age26_clamped_to_25() {
        // BDS cave-vine head age is Uniform(17, 26)
        // but the Java/Bedrock max is 25: a drawn 26
        // must be accepted by the palette (the old
        // 0..=25 row made Horizon's randomized_int
        // provider fail InvalidPropertyValue and lose
        // the whole feature) and clamped to 25 in
        // the outcome, berries untouched.
        let ceiling = |_x: i32, y: i32, _z: i32| {
            (y >= 65).then_some("stone")
        };
        let provider = |values: &str| {
            format!(
                "{{\"type\":\"minecraft:simple_block\",\
                 \"to_place\":{{\"type\":\
                 \"minecraft:randomized_int\",\"source\":\
                 {{\"type\":\"minecraft:simple\",\
                 \"state\":{{\"id\":\
                 \"minecraft:cave_vines\",\"properties\":\
                 {{\"berries\":\"true\"}}}}}},\
                 \"property\":\"age\",\
                 \"values\":{values}}}}}")
        };
        // Deterministic draws at and past the clamp.
        for (drawn, stamped) in
            [("17", "17"), ("25", "25"), ("26", "25")]
        {
            let out = horizon_configured_feature_cells(
                &provider(drawn), (8, 64, 8),
                &mut LegacyRandom::new(3), ceiling)
                .unwrap_or_else(|e| {
                    panic!("drawn age {drawn} accepted: {e}")
                });
            assert_eq!(out.count("cave_vines"), 1,
                       "drawn {drawn}: {out:?}");
            let cell = &out.final_cells()[0];
            assert!(cell.properties.iter().any(
                |(k, v)| *k == "age" && *v == stamped),
                "drawn {drawn} stamps {stamped}: {out:?}");
            assert!(cell.properties.iter().any(
                |(k, v)| *k == "berries" && *v == "true"),
                "drawn {drawn} keeps berries: {out:?}");
        }
        // The real BDS draw: no seed errors, every
        // stamped age in 17..=25 (26 absorbed by 25).
        let json = provider(
            "{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":17,\"max_inclusive\":26}");
        for seed in 0..256 {
            let out = horizon_configured_feature_cells(
                &json, (8, 64, 8),
                &mut LegacyRandom::new(seed), ceiling)
                .unwrap_or_else(|e| {
                    panic!("seed {seed} uniform draw: {e}")
                });
            let age: i32 = out.final_cells()[0]
                .properties.iter()
                .find(|(k, _)| *k == "age")
                .map(|(_, v)| v.parse().unwrap())
                .expect("head carries age");
            assert!((17..=25).contains(&age),
                    "seed {seed}: stamped age {age}");
        }
    }

    #[test]
    fn bh_decoration_rooted_azalea_attempts() {
        // Cave air below y=40, stone column 40..=62,
        // grass surface at 63, air above (live48
        // root_system's fixture): the column Horizon
        // scans up from the cave origin to the grass.
        let cave = |_x: i32, y: i32, _z: i32| {
            if y < 40 {
                None
            } else if y < 63 {
                Some("stone")
            } else if y == 63 {
                Some("grass_block")
            } else {
                None
            }
        };
        let run = |seed: i64| {
            decoration_rooted_azalea_attempts(
                0, 0, 16, (30, 50),
                &mut LegacyRandom::new(seed),
                |_x, _y, _z| Some((8, 39, 8)), cave)
                .expect("rooted azalea attempts")
        };
        let attempts = run(42);
        assert!(!attempts.is_empty(), "{attempts:?}");
        assert!(attempts.iter()
            .all(|a| a.origin == (8, 39, 8)
                 && a.outcome.placed), "{attempts:?}");
        // Stamp-ready Bedrock cells: rooted-dirt
        // column, oak trunk, hanging roots; no Java
        // short names survive conversion.
        let names: Vec<&str> = attempts.iter()
            .flat_map(|a| a.outcome.final_cells())
            .map(|c| c.name).collect();
        for want in ["minecraft:dirt_with_roots",
                     "minecraft:oak_log",
                     "minecraft:hanging_roots"] {
            assert!(names.contains(&want),
                    "{want} missing from {names:?}");
        }
        assert!(names.iter()
            .all(|n| n.starts_with("minecraft:")),
            "{names:?}");
        assert_eq!(attempts, run(42));
        // Stone surface: Horizon reports placed with
        // zero writes (no grass tree position); the
        // stampable gate discards every attempt whole.
        let stone_surface = |_x: i32, y: i32, _z: i32| {
            if y < 40 {
                None
            } else if y <= 63 {
                Some("stone")
            } else {
                None
            }
        };
        assert!(decoration_rooted_azalea_attempts(
            0, 0, 4, (30, 50),
            &mut LegacyRandom::new(1),
            |_x, _y, _z| Some((8, 39, 8)), stone_surface)
            .expect("stone surface attempts").is_empty());
        // Scan rejects every position: no attempts.
        assert!(decoration_rooted_azalea_attempts(
            0, 0, 4, (30, 50),
            &mut LegacyRandom::new(7),
            |_x, _y, _z| None, cave)
            .expect("gated attempts").is_empty());
        // Invalid attempts error before any RNG draw.
        let mut rng = LegacyRandom::new(5);
        assert!(decoration_rooted_azalea_attempts(
            0, 0, -1, (30, 50), &mut rng,
            |x, y, z| Some((x, y, z)), cave).is_err());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn bh_decoration_spring_attempts() {
        use crate::live48::spring::{
            SpringConfig, SpringFluid,
            SPRING_WATER_VALID_BLOCKS,
        };
        // Transcribed legacy rule, pinned so a silent
        // change is visible; NOT an attempt rate
        // (provenance on the constants).
        assert_eq!(SPRING_LEGACY_RULE_ITERATIONS, 1);
        assert_eq!(SPRING_LEGACY_RULE_ORIGIN, (0, 0, 0));
        assert_eq!(SPRING_LEGACY_RULE_PLACES,
                   "minecraft:legacy:springs_feature");
        assert_eq!(SPRING_LEGACY_RULE_BIOME_TAGS,
                   ["overworld", "overworld_generation"]);
        // Air sheet at y=0, stone above and below:
        // every origin sees 1 rock neighbour (below)
        // and 4 holes (the sides), valid above — a
        // rock-1/hole-4 config places at every
        // attempt, the vanilla water shape (rock 4 /
        // hole 1) at none. Deterministic either way:
        // the body draws no RNG.
        let sheet = |_x: i32, y: i32, _z: i32| {
            if y == 0 { None } else { Some("stone") }
        };
        let config = SpringConfig {
            rock_count: 1, hole_count: 4,
            ..SpringConfig::water()
        };
        let run = |seed: i64| {
            decoration_spring_attempts(
                config, SPRING_WATER_VALID_BLOCKS,
                0, 0, 8, (0, 0),
                &mut LegacyRandom::new(seed),
                |_x, _y, _z| true, sheet)
                .expect("spring attempts")
        };
        let placed = run(42);
        assert_eq!(placed.len(), 8, "{placed:?}");
        assert!(placed.iter().all(|p| p.pos[1] == 0
            && (0..16).contains(&p.pos[0])
            && (0..16).contains(&p.pos[2])
            && p.fluid == SpringFluid::Water
            && p.tick_delay == 0), "{placed:?}");
        assert_eq!(placed, run(42));
        // Vanilla water cavity shape rejects the
        // sheet (4 holes, not 1).
        assert!(decoration_spring_attempts(
            SpringConfig::water(),
            SPRING_WATER_VALID_BLOCKS,
            0, 0, 8, (0, 0),
            &mut LegacyRandom::new(42),
            |_x, _y, _z| true, sheet)
            .expect("vanilla spring attempts")
            .is_empty());
        // Biome gate rejects every position.
        assert!(decoration_spring_attempts(
            config, SPRING_WATER_VALID_BLOCKS,
            0, 0, 8, (0, 0),
            &mut LegacyRandom::new(42),
            |_x, _y, _z| false, sheet)
            .expect("gated spring attempts").is_empty());
        // Invalid config / valid_blocks error before
        // any RNG draw.
        for (bad_config, bad_blocks) in [
            (SpringConfig { rock_count: 6, ..config },
             SPRING_WATER_VALID_BLOCKS),
            (config, &[][..]),
            (config, &["minecraft:water"][..]),
        ] {
            let mut rng = LegacyRandom::new(5);
            assert!(decoration_spring_attempts(
                bad_config, bad_blocks,
                0, 0, 8, (0, 0), &mut rng,
                |_x, _y, _z| true, sheet).is_err());
            let mut expect = LegacyRandom::new(5);
            assert_eq!(rng.next_long(), expect.next_long());
        }
        // Boundary core (preset audit fix): same
        // seed/reader/gate as the plain form, so the
        // placements and the spent RNG stream match
        // exactly, and stamp + fluid tick arrive as
        // one value at the placement cell — the
        // shape worldgen's live water path consumes.
        let mut plain_rng = LegacyRandom::new(42);
        let plain = decoration_spring_attempts(
            config, SPRING_WATER_VALID_BLOCKS,
            0, 0, 8, (0, 0), &mut plain_rng,
            |_x, _y, _z| true, sheet)
            .expect("plain spring attempts");
        let mut boundary_rng = LegacyRandom::new(42);
        let boundary =
            decoration_spring_boundary_attempts(
                config, SPRING_WATER_VALID_BLOCKS,
                0, 0, 8, (0, 0), &mut boundary_rng,
                |_x, _y, _z| true, sheet)
                .expect("boundary spring attempts");
        assert_eq!(plain, boundary.iter()
            .map(|o| o.placement).collect::<Vec<_>>());
        assert_eq!(plain_rng.next_long(),
                   boundary_rng.next_long());
        assert!(boundary.iter().all(|o|
            o.stamp == ((o.placement.pos[0],
                         o.placement.pos[1],
                         o.placement.pos[2]),
                        "minecraft:water")
            && o.fluid_tick == o.stamp.0
            && o.write_flags == o.placement.write_flags
            && o.tick_delay == o.placement.tick_delay),
            "{boundary:?}");
        // Applying one output stamps + queues
        // together; re-applying is idempotent.
        let mut overlay = Vec::new();
        let mut queue = Vec::new();
        assert_eq!(boundary[0].apply(
            &mut overlay, &mut queue), (true, true));
        assert_eq!(overlay, vec![boundary[0].stamp]);
        assert_eq!(queue, vec![boundary[0].fluid_tick]);
        assert_eq!(boundary[0].apply(
            &mut overlay, &mut queue), (false, false));
        // Gate + validation behave identically on
        // the boundary form (no RNG spent on error).
        assert!(decoration_spring_boundary_attempts(
            config, SPRING_WATER_VALID_BLOCKS,
            0, 0, 8, (0, 0),
            &mut LegacyRandom::new(42),
            |_x, _y, _z| false, sheet)
            .expect("gated boundary attempts")
            .is_empty());
        let mut rng = LegacyRandom::new(5);
        assert!(decoration_spring_boundary_attempts(
            SpringConfig { rock_count: 6, ..config },
            SPRING_WATER_VALID_BLOCKS,
            0, 0, 8, (0, 0), &mut rng,
            |_x, _y, _z| true, sheet).is_err());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
        // Lava caller-ready shape: caller supplies
        // the valid list (none invented here); the
        // boundary stamp is the lava source.
        let lava = decoration_spring_boundary_attempts(
            SpringConfig {
                fluid: SpringFluid::Lava,
                requires_block_below: false,
                ..config
            },
            &["minecraft:stone"],
            0, 0, 8, (0, 0),
            &mut LegacyRandom::new(42),
            |_x, _y, _z| true, sheet)
            .expect("lava boundary attempts");
        assert_eq!(lava.len(), 8, "{lava:?}");
        assert!(lava.iter().all(|o|
            o.stamp.1 == "minecraft:lava"
            && o.placement.fluid == SpringFluid::Lava),
            "{lava:?}");
    }

    #[test]
    fn bh_decoration_vines_attempts() {
        use crate::live48::vines::VineFace;
        // Transcribed BDS rows, pinned so a silent
        // rate change is visible (provenance and
        // conflicts on the constants).
        assert_eq!(VINES_JUNGLE_ITERATIONS, 50);
        assert_eq!(VINES_JUNGLE_FIXUP_ITERATIONS, 1);
        assert_eq!(VINES_JUNGLE_FIXUP_OFFSET, (8, 0, 8));
        assert_eq!(VINES_LUSH_CAVE_ATTEMPTS, 256);
        assert_eq!(VINES_LUSH_CAVE_Y_RANGE, (-64, 256));
        // Stone ceiling at y=65, air elsewhere:
        // every y=64 origin attaches Up (first in
        // Horizon's probe order), bits 0. The body
        // draws no RNG, so this is deterministic.
        let ceiling = |_x: i32, y: i32, _z: i32| {
            (y == 65).then_some("stone")
        };
        let run = |seed: i64| {
            decoration_vines_attempts(
                0, 0, 8, (64, 64),
                &mut LegacyRandom::new(seed),
                |x, y, z| Some((x, y, z)), ceiling)
                .expect("vine attempts")
        };
        let placed = run(42);
        assert_eq!(placed.len(), 8, "{placed:?}");
        assert!(placed.iter().all(|p| p.pos.1 == 64
            && (0..16).contains(&p.pos.0)
            && (0..16).contains(&p.pos.2)
            && p.face == VineFace::Up
            && p.bedrock_bits() == 0), "{placed:?}");
        assert_eq!(placed, run(42));
        // Jungle shape: scan anchors y at the
        // caller's heightmap, ignoring the drawn y.
        let anchored = decoration_vines_attempts(
            0, 0, 8, (0, 10),
            &mut LegacyRandom::new(42),
            |x, _y, z| Some((x, 64, z)), ceiling)
            .expect("anchored vine attempts");
        assert_eq!(anchored.len(), 8, "{anchored:?}");
        assert!(anchored.iter().all(|p| p.pos.1 == 64),
                "{anchored:?}");
        // No attaching neighbour / scan rejects all:
        // nothing placed, nothing stamped.
        assert!(decoration_vines_attempts(
            0, 0, 8, (64, 64),
            &mut LegacyRandom::new(42),
            |x, y, z| Some((x, y, z)),
            |_x, _y, _z| None)
            .expect("unsupported vine attempts")
            .is_empty());
        assert!(decoration_vines_attempts(
            0, 0, 8, (64, 64),
            &mut LegacyRandom::new(42),
            |_x, _y, _z| None, ceiling)
            .expect("gated vine attempts").is_empty());
        // Invalid attempts/y_range error before any
        // RNG draw.
        for (attempts, y_range) in
            [(-1, (64, 64)), (8, (65, 64))]
        {
            let mut rng = LegacyRandom::new(5);
            assert!(decoration_vines_attempts(
                0, 0, attempts, y_range, &mut rng,
                |x, y, z| Some((x, y, z)), ceiling)
                .is_err());
            let mut expect = LegacyRandom::new(5);
            assert_eq!(rng.next_long(), expect.next_long());
        }
    }

    #[test]
    fn bh_cave_lake_monster_room_geode_dispatch() {
        fn stone(_x: i32, _y: i32, _z: i32)
            -> Option<&'static str>
        {
            Some("stone")
        }
        // Dungeon fixture: solid stone with one air
        // shaft at x=3..=4, y=0..=1, z=0 — exactly one
        // perimeter hole whether Horizon's xr roll is
        // 2 (perimeter x=3) or 3 (perimeter x=4).
        fn dungeon(x: i32, y: i32, z: i32)
            -> Option<&'static str>
        {
            if (3..=4).contains(&x) && (0..=1).contains(&y)
                && z == 0
            {
                None
            } else {
                Some("stone")
            }
        }
        // Monster room: spawner assignment always
        // recorded (never dropped), loot recorded for
        // at least one seed (never Err(Unavailable)),
        // assignments land on the stamped cells.
        let mut loot_seed = None;
        for seed in 0..64 {
            let (out, fx) = horizon_monster_room_cells(
                (0, 0, 0), &mut LegacyRandom::new(seed),
                dungeon).expect("monster room dispatches");
            assert!(out.placed, "seed {seed}: {out:?}");
            assert_eq!(fx.spawners.len(), 1, "{fx:?}");
            assert_eq!(fx.spawners[0].pos, (0, 0, 0));
            assert!(matches!(
                fx.spawners[0].entity.as_str(),
                "minecraft:skeleton" | "minecraft:zombie"
                    | "minecraft:spider"), "{fx:?}");
            assert_eq!(out.count("spawner"), 1, "{out:?}");
            assert!(out.count("cobblestone")
                + out.count("mossy_cobblestone") > 0,
                "{out:?}");
            for loot in &fx.loot {
                assert_eq!(loot.table,
                    "minecraft:chests/simple_dungeon");
                assert!(out.final_cells().iter().any(|c|
                    c.pos == loot.pos && c.name == "chest"),
                    "{out:?} {fx:?}");
            }
            if !fx.loot.is_empty() && loot_seed.is_none() {
                loot_seed = Some(seed);
            }
        }
        let seed = loot_seed.expect("a seed places a chest");
        // Deterministic per stream, loot seed included.
        // Plain entry must ERROR, not silently drop
        // the spawner/loot (drain-ready lane).
        let mut a = LegacyRandom::new(seed);
        let (out_a, fx_a) = horizon_monster_room_cells(
            (0, 0, 0), &mut a, dungeon).expect("rerun a");
        let mut b = LegacyRandom::new(seed);
        let (out_b, fx_b) = horizon_monster_room_cells(
            (0, 0, 0), &mut b, dungeon).expect("rerun b");
        assert_eq!(out_a.cells, out_b.cells);
        assert_eq!(fx_a, fx_b);
        assert_eq!(a.next_long(), b.next_long());
        let plain_err = horizon_configured_feature_cells(
            "{\"type\":\"minecraft:monster_room\"}",
            (0, 0, 0), &mut LegacyRandom::new(seed),
            dungeon).expect_err(
                "plain entry must not drop spawner/loot");
        assert!(plain_err.contains("spawner")
            && plain_err.contains("_with_effects"),
            "{plain_err}");
        // Placed plain entry: same refusal.
        assert!(horizon_placed_feature_cells(
            "{\"feature\":{\"type\":\
             \"minecraft:monster_room\"},\"placement\":[]}",
            (0, 0, 0), &mut LegacyRandom::new(seed),
            dungeon).is_err());
        // Placed chain records the same assignments.
        let (_, fx) = horizon_placed_feature_cells_with_effects(
            "{\"feature\":{\"type\":\
             \"minecraft:monster_room\"},\"placement\":[]}",
            (0, 0, 0), &mut LegacyRandom::new(seed),
            dungeon).expect("placed monster room");
        assert_eq!(fx.spawners, fx_a.spawners);
        assert_eq!(fx.loot, fx_a.loot);
        // Sealed stone: hole check fails, no cells, no
        // effects (no phantom spawner/loot).
        let (out, fx) = horizon_monster_room_cells(
            (0, 0, 0), &mut LegacyRandom::new(1), stone)
            .expect("sealed monster room");
        assert!(!out.placed && out.cells.is_empty()
            && fx.spawners.is_empty() && fx.loot.is_empty(),
            "{out:?} {fx:?}");

        // Lava lake in solid stone: lava below the
        // surface, cave_air above, cave-air ticks
        // recorded, no spawner/loot.
        let (out, fx) = horizon_lake_cells(
            "lava", (0, 0, 0), false,
            &mut LegacyRandom::new(42), stone)
            .expect("lava lake dispatches");
        assert!(out.placed && out.count("lava") > 0
            && out.count("cave_air") > 0, "{out:?}");
        assert!(!fx.block_ticks.is_empty()
            && fx.spawners.is_empty() && fx.loot.is_empty(),
            "{fx:?}");
        // Water lake: freeze answer drives surface ice.
        let (out, _) = horizon_lake_cells(
            "water", (0, 0, 0), false,
            &mut LegacyRandom::new(42), stone)
            .expect("water lake dispatches");
        assert!(out.placed && out.count("water") > 0
            && out.count("ice") == 0, "{out:?}");
        let (out, _) = horizon_lake_cells(
            "water", (0, 0, 0), true,
            &mut LegacyRandom::new(42), stone)
            .expect("frozen water lake dispatches");
        assert!(out.placed && out.count("ice") > 0,
            "{out:?}");
        // Invalid fluid errors before any RNG draw.
        let mut rng = LegacyRandom::new(5);
        assert!(horizon_lake_cells(
            "milk", (0, 0, 0), false, &mut rng, stone)
            .is_err());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());

        // Amethyst geode in solid stone: all three
        // shell layers present, deterministic per
        // stream + world seed, no spawner/loot.
        let mut a = LegacyRandom::new(42);
        let (out_a, fx_a) = horizon_amethyst_geode_cells(
            (0, 0, 0), 1234, &mut a, stone)
            .expect("geode dispatches");
        assert!(out_a.placed
            && out_a.count("smooth_basalt") > 0
            && out_a.count("calcite") > 0
            && out_a.count("amethyst_block")
                + out_a.count("budding_amethyst") > 0,
            "{out_a:?}");
        assert!(fx_a.spawners.is_empty()
            && fx_a.loot.is_empty(), "{fx_a:?}");
        let mut b = LegacyRandom::new(42);
        let (out_b, fx_b) = horizon_amethyst_geode_cells(
            (0, 0, 0), 1234, &mut b, stone)
            .expect("geode rerun");
        assert_eq!(out_a.cells, out_b.cells);
        assert_eq!(fx_a, fx_b);
        assert_eq!(a.next_long(), b.next_long());
    }

    #[test]
    fn bh_side_effects_drain_ready_merge_and_take() {
        // Drain-ready contract for worldgen's
        // take_feature_side_effects queue: typed
        // pos+entity / pos+table+seed, merge never
        // overwrites, last-wins per position, partial
        // drains leave the rest and never double-stamp.
        use crate::live48::cave::CaveSideEffects;
        let spawner = |pos, entity: &str| {
            FeatureSpawnerAssignment {
                pos, entity: entity.to_string() }
        };
        let loot = |pos, seed| FeatureLootAssignment {
            pos,
            table: "minecraft:chests/simple_dungeon"
                .to_string(),
            seed,
        };
        let mut fx = HorizonFeatureSideEffects {
            spawners: vec![spawner((1, 0, 0),
                "minecraft:zombie")],
            loot: vec![loot((2, 0, 0), 7)],
            ..Default::default()
        };
        assert!(!fx.is_empty());
        assert!(HorizonFeatureSideEffects::default()
            .is_empty());
        // Cave merge: same-pos replaces, new pos
        // appends, pre-existing inner entries survive
        // (the old assignment dropped them wholesale).
        fx.absorb_cave_side_effects(CaveSideEffects {
            spawners: vec![
                spawner((1, 0, 0), "minecraft:spider"),
                spawner((3, 0, 0), "minecraft:skeleton"),
            ],
            loot: vec![loot((4, 0, 0), 42)],
        });
        assert_eq!(fx.spawners, vec![
            spawner((1, 0, 0), "minecraft:spider"),
            spawner((3, 0, 0), "minecraft:skeleton"),
        ]);
        assert_eq!(fx.loot, vec![
            loot((2, 0, 0), 7), loot((4, 0, 0), 42)]);
        // Partial drain: spawners out once, loot stays.
        assert_eq!(fx.take_spawners().len(), 2);
        assert!(fx.take_spawners().is_empty(),
            "second spawner drain must be empty");
        assert_eq!(fx.loot.len(), 2);
        assert_eq!(fx.take_loot()[1].seed, 42);
        assert!(fx.take_loot().is_empty());
        assert!(fx.is_empty());
        // Plain-entry guard: empty passes, either kind
        // alone refuses with counts named.
        assert!(fx.reject_discarded_spawner_loot("x")
            .is_ok());
        fx.loot.push(loot((0, 0, 0), 1));
        let err = fx.reject_discarded_spawner_loot("x")
            .expect_err("loot must not be discarded");
        assert!(err.contains("0 spawner and 1 loot"),
            "{err}");
    }

    #[test]
    fn bh_crimson_huge_fungus_stamp_age26_with_effects() {
        // Regression (2026-12-16): Horizon's crimson
        // huge_fungus hangs weeping vines under the hat
        // and writes the tip as `weeping_vines` with
        // age 23..=25 (`fungus::weeping_vines`). With
        // VEG_AGE16 on that palette row the `with(age)`
        // lookup failed InvalidState and the WHOLE
        // stamp errored — dimensions logged once and
        // stamped nothing. VEG_AGE26 (0..=25, weeping +
        // twisting rows) is the fix; this pins it
        // through the production-shaped path: the exact
        // crimson JSON dimensions' `nether_fungus_tree`
        // builds, nether bounds, via BOTH the plain
        // `_in` entry dimensions calls and the
        // `_in_with_effects` entry whose
        // CaveSideEffectWorld + `absorb_cave_side_
        // effects` merge must coexist with the stamp
        // (identical cells, no phantom spawner/loot).
        // Vines are chance-rolled per hat cell, so run
        // a seed sweep and require the sweep to
        // actually produce age-23..=25 tips — a sweep
        // with no tip would pass even on the broken
        // palette and prove nothing.
        let json = "{\"type\":\"minecraft:huge_fungus\",\
            \"valid_base_block\":{\"id\":\
             \"minecraft:crimson_nylium\"},\
            \"stem_state\":{\"id\":\"minecraft:crimson_stem\",\
             \"properties\":{\"axis\":\"y\"}},\
            \"hat_state\":{\"id\":\
             \"minecraft:nether_wart_block\"},\
            \"decor_state\":{\"id\":\"minecraft:shroomlight\"},\
            \"replaceable_blocks\":{\
             \"type\":\"minecraft:matching_block_tag\",\
             \"tag\":\"minecraft:replaceable_by_mushrooms\"},\
            \"planted\":false}";
        let nylium = |_x: i32, y: i32, _z: i32| {
            (y == 31).then_some("crimson_nylium")
        };
        let mut vine_tips = 0usize;
        let mut wart_cells = 0usize;
        for seed in 0..64i64 {
            let (out, fx) =
                horizon_configured_feature_cells_in_with_effects(
                    json, (8, 32, 8),
                    &mut LegacyRandom::new(seed), &nylium,
                    None, 0, 127, 31, 99)
                    .unwrap_or_else(|e| panic!(
                        "crimson fungus seed {seed} must \
                         stamp, not error: {e}"));
            assert!(out.placed, "seed {seed}: {out:?}");
            assert!(out.count("crimson_stem") >= 1,
                    "seed {seed}: {out:?}");
            assert!(fx.spawners.is_empty()
                    && fx.loot.is_empty(),
                    "seed {seed}: merge invented \
                     spawner/loot: {fx:?}");
            wart_cells += out.count("nether_wart_block");
            for cell in out.final_cells() {
                if cell.name == "weeping_vines" {
                    vine_tips += 1;
                    let age = cell.properties.iter()
                        .find(|(k, _)| *k == "age")
                        .map(|(_, v)| *v);
                    assert!(matches!(age,
                        Some("23" | "24" | "25")),
                        "seed {seed}: vine tip age \
                         must be 23..=25, got {cell:?}");
                }
            }
            // Plain production entry, same seed: the
            // side-effects merge path must not move a
            // single cell or RNG outcome.
            let plain = horizon_configured_feature_cells_in(
                json, (8, 32, 8),
                &mut LegacyRandom::new(seed), &nylium,
                None, 0, 127, 31, 99)
                .unwrap_or_else(|e| panic!(
                    "plain crimson fungus seed {seed}: {e}"));
            assert_eq!(out.cells, plain.cells,
                       "seed {seed}");
        }
        assert!(wart_cells > 0,
                "sweep produced no hat cells");
        assert!(vine_tips > 0,
                "sweep produced no weeping-vine tip; \
                 AGE26 regression unproven");
        // Valid-base gate still Horizon's: crimson
        // fungus on netherrack places nothing.
        let netherrack = |_x: i32, y: i32, _z: i32| {
            (y == 31).then_some("netherrack")
        };
        let out = horizon_configured_feature_cells_in(
            json, (8, 32, 8), &mut LegacyRandom::new(0),
            &netherrack, None, 0, 127, 31, 99)
            .expect("wrong base is a rejection, not error");
        assert!(!out.placed && out.cells.is_empty(),
                "{out:?}");
    }

    #[test]
    fn bh_preset_audit_placed_chorus_in_and_validation() {
        // Placed chain in nether bounds (glowstone arm
        // included): clusters, deterministic, plain
        // `_in` agrees with `_in_with_effects`.
        let cavern = |_x: i32, y: i32, _z: i32| {
            (y >= 80).then_some("netherrack")
        };
        let placed_json = "{\"feature\":{\"type\":\
            \"minecraft:glowstone_blob\"},\"placement\":[]}";
        let mut a = LegacyRandom::new(42);
        let (out, fx) =
            horizon_placed_feature_cells_in_with_effects(
                placed_json, (8, 70, 8), &mut a, &cavern,
                None, 0, 127, 31, 99)
                .expect("placed glowstone in nether bounds");
        assert!(out.placed && out.count("glowstone") >= 5,
                "{out:?}");
        assert!(fx.spawners.is_empty() && fx.loot.is_empty(),
                "{fx:?}");
        let plain = horizon_placed_feature_cells_in(
            placed_json, (8, 70, 8),
            &mut LegacyRandom::new(42), &cavern,
            None, 0, 127, 31, 99)
            .expect("plain placed glowstone in nether");
        assert_eq!(out.cells, plain.cells);
        // Chorus in End bounds places on end stone
        // (palette binds supports_chorus_plant) and
        // nowhere else.
        let end_ground = |_x: i32, y: i32, _z: i32| {
            if y <= 63 { Some("end_stone") } else { None }
        };
        let out = horizon_chorus_cells_in(
            (8, 64, 8), &mut LegacyRandom::new(5),
            end_ground, 0, 255)
            .expect("chorus in End bounds");
        assert!(out.count("chorus_plant") >= 1, "{out:?}");
        let stone_ground = |_x: i32, y: i32, _z: i32| {
            if y <= 63 { Some("stone") } else { None }
        };
        let out = horizon_chorus_cells_in(
            (8, 64, 8), &mut LegacyRandom::new(5),
            stone_ground, 0, 255)
            .expect("chorus on stone is a rejection");
        assert!(out.cells.is_empty(), "{out:?}");
        // Inverted dimension bounds error before any
        // RNG draw, placed and chorus alike.
        let mut rng = LegacyRandom::new(5);
        assert!(horizon_placed_feature_cells_in(
            placed_json, (8, 70, 8), &mut rng, &cavern,
            None, 127, 0, 31, 99).is_err());
        assert!(horizon_chorus_cells_in(
            (8, 64, 8), &mut rng, end_ground, 255, 0)
            .is_err());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
        // Fallen-tree JSON builder validates instead
        // of splicing caller text raw.
        assert!(horizon_fallen_tree_feature_json(
            "oak_log", (4, 7), "", "").is_some());
        // Horizon decode bound for log_length is
        // 0..=16; longer built undecodable JSON.
        assert!(horizon_fallen_tree_feature_json(
            "oak_log", (0, 16), "", "").is_some());
        assert!(horizon_fallen_tree_feature_json(
            "oak_log", (4, 17), "", "").is_none());
        // Azalea bushes are replaceable_by_trees.
        assert!(valid_tree_pos("azalea"));
        assert!(valid_tree_pos("flowering_azalea"));
        assert!(!valid_tree_pos("mangrove_roots"));
        // Bedrock palette aliases resolve to their
        // Java palette block, not the stone fallback.
        let palette = veg_palette();
        for (bedrock, java) in [
            ("grass_path", "dirt_path"),
            ("melon_block", "melon"),
            ("snow", "snow_layer"),
            ("azalea_leaves_flowered",
             "flowering_azalea_leaves"),
        ] {
            assert_eq!(
                veg_state_id(&palette, bedrock),
                palette.defaults[java], "{bedrock}");
        }
        assert!(horizon_fallen_tree_feature_json(
            "oak_log", (4, 7),
            "{\"type\":\"minecraft:beehive\",\
             \"probability\":0.5}", "").is_some());
        for (log, length, stump, log_dec) in [
            ("oak_log\"}", (4, 7), "", ""),
            ("oak_log", (7, 4), "", ""),
            ("oak_log", (-1, 4), "", ""),
            ("oak_log", (4, 7),
             "{}],\"type\":\"minecraft:lake\",\"x\":[{", ""),
            ("oak_log", (4, 7), "", "42"),
            ("oak_log", (4, 7), "\"str\"", ""),
        ] {
            assert!(horizon_fallen_tree_feature_json(
                log, length, stump, log_dec).is_none(),
                "{log} {length:?} {stump} {log_dec}");
        }
        // Decoration attempt: out-of-range chunk
        // errors before any RNG draw (checked origin,
        // as in the cave attempts), and a column
        // height that cannot take +1 errors instead
        // of overflowing.
        let ground = |_x: i32, y: i32, _z: i32| {
            (y == 63).then_some("grass_block")
        };
        let mut rng = LegacyRandom::new(5);
        assert!(decoration_hay_pile_attempt(
            i32::MAX / 16 + 1, 0, 1, &mut rng,
            |_lx, _lz| Some(63), ground).is_err());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
        assert!(decoration_hay_pile_attempt(
            0, 0, 1, &mut LegacyRandom::new(5),
            |_lx, _lz| Some(i32::MAX), ground).is_err());
    }

    #[test]
    fn bh_preset_audit_dimension_bounds_and_bamboo_scan() {
        // Extreme/overspan dimension bounds error
        // before any RNG draw, configured and placed
        // alike (only inverted was checked; the
        // adapter heightmap scan walked the span).
        let ground = |_x: i32, y: i32, _z: i32| {
            (y == 63).then_some("grass_block")
        };
        let json = "{\"type\":\"minecraft:simple_block\",\
            \"to_place\":{\"type\":\"minecraft:simple\",\
            \"state\":{\"id\":\"minecraft:short_grass\"}}}";
        let placed_json = "{\"feature\":{\"type\":\
            \"minecraft:glowstone_blob\"},\"placement\":[]}";
        let mut rng = LegacyRandom::new(5);
        for (min_y, max_y) in [(i32::MIN, 127),
                               (0, i32::MAX),
                               (-64, 5000),
                               (-5000, 0)] {
            assert!(horizon_configured_feature_cells_in(
                json, (8, 64, 8), &mut rng, &ground,
                None, min_y, max_y, SEA_LEVEL, 0).is_err(),
                "{min_y}..={max_y}");
            assert!(horizon_placed_feature_cells_in(
                placed_json, (8, 70, 8), &mut rng,
                &ground, None, min_y, max_y, 31, 99)
                .is_err(), "{min_y}..={max_y}");
        }
        // The glowstone/chorus presets inherit it.
        assert!(horizon_glowstone_cluster_cells_in(
            (8, 70, 8), &mut rng, ground, 0, 5000)
            .is_err());
        assert!(horizon_chorus_cells_in(
            (8, 64, 8), &mut rng, ground, -5000, 0)
            .is_err());
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
        // Sane dimension bounds still place.
        let out = horizon_configured_feature_cells_in(
            json, (8, 64, 8), &mut LegacyRandom::new(5),
            &ground, None, 0, 127, 31, 0)
            .expect("nether bounds place");
        assert_eq!(out.count("short_grass"), 1, "{out:?}");
        // Bamboo: a sparse origin far above the
        // surface must not scan down from the origin
        // height per podzol-disc column. Floating
        // grass under the origin lets the stalk
        // survive; the disc surface is the real
        // ground at y=63, inside the dimension.
        let reads = std::cell::Cell::new(0usize);
        let reader = |x: i32, y: i32, z: i32| {
            reads.set(reads.get() + 1);
            if y == 63 || (x, y, z) == (8, 9999, 8) {
                Some("grass_block")
            } else {
                None
            }
        };
        let out = horizon_bamboo_cells(
            1.0, (8, 10000, 8),
            &mut LegacyRandom::new(5), reader,
            |_x, _z| 64)
            .expect("bamboo at sparse origin");
        assert!(out.placed, "{out:?}");
        assert!(out.count("minecraft:bamboo") >= 3, "{out:?}");
        assert!(out.count("minecraft:podzol") >= 1, "{out:?}");
        assert!(out.final_cells().iter()
            .filter(|c| c.name == "minecraft:podzol")
            .all(|c| c.pos.1 == 63), "{out:?}");
        // No surface scan (option A): the explicit
        // surface_y answers the disc, so reads are
        // only the stalk/survival reads — nowhere
        // near the old per-column scan.
        assert!(reads.get() < 20_000,
                "reads {}", reads.get());
    }

    #[test]
    fn bh_preset_audit_origin_edge_and_chunk_span() {
        // An origin within 4096 of an i32 extreme
        // errors before any RNG draw or block read,
        // configured and placed alike (dimension
        // bounds were checked, the origin was not:
        // Horizon's walks and the adapter's
        // neighbour reads do unchecked origin
        // arithmetic). Presets routing through the
        // dispatcher inherit it; bamboo, which
        // bypasses the dispatcher, checks itself.
        fn ground(_x: i32, y: i32, _z: i32)
            -> Option<&'static str>
        {
            (y == 63).then_some("grass_block")
        }
        let json = "{\"type\":\"minecraft:simple_block\",\
            \"to_place\":{\"type\":\"minecraft:simple\",\
            \"state\":{\"id\":\"minecraft:short_grass\"}}}";
        let placed_json = "{\"feature\":{\"type\":\
            \"minecraft:glowstone_blob\"},\"placement\":[]}";
        let mut rng = LegacyRandom::new(5);
        for origin in [(i32::MAX, 64, 8),
                       (8, i32::MIN, 8),
                       (8, 64, i32::MAX - 4095),
                       (i32::MIN + 4095, 64, 8)] {
            assert!(horizon_configured_feature_cells_in(
                json, origin, &mut rng, &ground,
                None, MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
                .is_err(), "{origin:?}");
            assert!(horizon_placed_feature_cells_in(
                placed_json, origin, &mut rng, &ground,
                None, 0, 127, 31, 99).is_err(),
                "{origin:?}");
        }
        assert!(horizon_lake_cells(
            "water", (i32::MAX, 64, 8), false,
            &mut rng, ground).is_err());
        assert!(horizon_chorus_cells_in(
            (8, 64, i32::MIN), &mut rng, ground, 0, 255)
            .is_err());
        assert!(horizon_bamboo_cells(
            0.2, (8, 64, i32::MIN), &mut rng, ground,
            |_x, _z| 64)
            .is_err());
        // The glowstone guard must not even read
        // the block above an edge origin (it used
        // to wrap `origin.y + 1`).
        let reads = std::cell::Cell::new(0usize);
        let reader = |_x: i32, y: i32, _z: i32| {
            reads.set(reads.get() + 1);
            (y == 63).then_some("grass_block")
        };
        assert!(horizon_glowstone_cluster_cells_in(
            (8, i32::MAX, 8), &mut rng, reader, 0, 127)
            .is_err());
        assert_eq!(reads.get(), 0);
        // Decoration chunk edge: the largest
        // mul-valid chunk overflowed in_square's
        // `origin + 15`, and the most negative
        // chunk handed the preset an edge origin.
        // Both error before placement draws, in
        // the rarity and the cave-count helpers.
        for (cx, cz) in [(i32::MAX / 16, 0),
                         (0, i32::MAX / 16),
                         (i32::MIN / 16, 0),
                         (0, i32::MIN / 16)] {
            assert!(decoration_hay_pile_attempt(
                cx, cz, 1, &mut rng,
                |_lx, _lz| Some(63), ground).is_err(),
                "{cx},{cz}");
            assert!(decoration_moss_patch_attempts(
                false, false, PatchSurface::Floor,
                cx, cz, 1, (0, 64), &mut rng,
                |x, y, z| Some((x, y, z)), ground)
                .is_err(), "{cx},{cz}");
        }
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
        // The margin boundary itself still places:
        // no real coordinate is rejected.
        let out = horizon_configured_feature_cells_in(
            json, (i32::MAX - 4096, 64, 8),
            &mut LegacyRandom::new(5), &ground,
            None, MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
            .expect("margin-boundary origin places");
        assert_eq!(out.count("short_grass"), 1, "{out:?}");
    }

    #[test]
    fn bh_preset_audit_direct_preset_origin_edge() {
        // Direct presets bypassing the dispatcher
        // (ore/scattered/replace-blob/fallen sampled;
        // block-blob's duplicate here is deleted)
        // apply the same 4096
        // origin margin under their Vec contract:
        // empty cells, no RNG draw, no predicate
        // call. Replace-blob bounds get the
        // dispatcher's extreme/overspan check too,
        // and fallen sampled length the JSON
        // builder's 0..=16 bound.
        use std::cell::Cell;
        use std::rc::Rc;
        let mut rng = LegacyRandom::new(5);
        for origin in [(i32::MAX, 64, 8),
                       (8, i32::MIN, 8),
                       (8, 64, i32::MAX - 4095),
                       (i32::MIN + 4095, 64, 8)] {
            assert!(ore_blob_cells(17, origin, &mut rng)
                .is_empty(), "{origin:?}");
            assert!(scattered_ore_cells(3, origin, &mut rng)
                .is_empty(), "{origin:?}");
            assert!(horizon_replace_blob_cells(
                origin, 2, 2, &mut rng).is_empty(),
                "{origin:?}");
            let (stump, logs) = fallen_tree_cells_sampled(
                origin, |_| 6, &mut rng,
                |_, _, _| true, |_, _, _| true);
            assert_eq!(stump, origin);
            assert!(logs.is_empty(), "{origin:?}");
        }
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
        // Predicates are never called on rejection:
        // edge origin (both blob entries) and
        // extreme/overspan replace-blob bounds.
        let calls = Rc::new(Cell::new(0usize));
        let counted = || {
            let calls = Rc::clone(&calls);
            move |_: i32, _: i32, _: i32| {
                calls.set(calls.get() + 1);
                true
            }
        };
        let mut rng = LegacyRandom::new(5);
        assert!(horizon_replace_blob_cells_in(
            (8, 64, i32::MIN), 2, 2, &mut rng, 0, 127,
            counted()).is_empty());
        for (min_y, max_y) in [(i32::MIN, 127),
                               (0, i32::MAX),
                               (-64, 5000),
                               (-5000, 0)] {
            assert!(horizon_replace_blob_cells_in(
                (8, 64, 8), 2, 2, &mut rng,
                min_y, max_y, counted()).is_empty(),
                "{min_y}..={max_y}");
        }
        assert_eq!(calls.get(), 0);
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
        // Fallen length outside 0..=16: no logs,
        // direction draw spent, gap draw not.
        for length in [-1, 17, i32::MAX] {
            let mut rng = LegacyRandom::new(5);
            let (_, logs) = fallen_tree_cells_sampled(
                (100, 64, 100), |_| length, &mut rng,
                |_, _, _| true, |_, y, _| y == 64);
            assert!(logs.is_empty(), "length {length}");
            let mut expect = LegacyRandom::new(5);
            let _ = expect.next_int_bound_panic(4);
            assert_eq!(rng.next_long(), expect.next_long(),
                       "length {length}");
        }
        // Boundary values still place: margin-edge
        // origin (ore + replace radius 0) and the
        // maximum fallen length 16 -> 14 logs.
        let mut rng = LegacyRandom::new(5);
        assert!(!ore_blob_cells(
            17, (i32::MAX - 4096, 40, 8), &mut rng)
            .is_empty());
        assert_eq!(horizon_replace_blob_cells_in(
            (i32::MAX - 4096, 64, 8), 0, 0, &mut rng,
            0, 255, |_, _, _| true),
            vec![(i32::MAX - 4096, 64, 8)]);
        let (_, logs) = fallen_tree_cells_sampled(
            (100, 64, 100), |_| 16,
            &mut LegacyRandom::new(5),
            |_, _, _| true, |_, y, _| y == 64);
        assert_eq!(logs.len(), 14, "{logs:?}");
    }

    #[test]
    fn bh_preset_audit_placement_origin_edge() {
        // The owed placement guard: both entries
        // reject an origin within 4096 of an i32
        // extreme as InvalidOrigin (not Horizon's
        // WorkLimit), before any RNG draw — an
        // in_square chain at the edge overflowed
        // Horizon's unchecked `origin + 15`.
        let mods = [PlacementModifier::InSquare];
        let mut rng = LegacyRandom::new(5);
        for origin in [(i32::MAX, 64, 8),
                       (8, i32::MIN, 8),
                       (8, 64, i32::MAX - 4095),
                       (i32::MIN + 4095, 64, 8)] {
            match horizon_placement_positions(
                &mods, origin, &mut rng) {
                Err(PlacementPositionsError::
                    InvalidOrigin(rejected)) => {
                    assert_eq!(rejected, origin);
                }
                other => panic!(
                    "{origin:?}: {other:?}"),
            }
            let mut context = bedrock_carver_context();
            match horizon_placement_positions_in(
                &mods, &mut context, origin, &mut rng) {
                Err(PlacementPositionsError::
                    InvalidOrigin(rejected)) => {
                    assert_eq!(rejected, origin);
                }
                other => panic!(
                    "_in {origin:?}: {other:?}"),
            }
        }
        // No draw was spent on any rejection.
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
        // Display names the origin, not a work limit.
        let err = horizon_placement_positions(
            &mods, (i32::MAX, 64, 8),
            &mut LegacyRandom::new(5)).unwrap_err();
        let text = err.to_string();
        assert!(text.contains("placement origin")
                && !text.contains("work limit"),
                "{text}");
        // The margin boundary itself still places,
        // both entries, inside the origin square.
        for origin in [(i32::MAX - 4096, 64, 8),
                       (i32::MIN + 4096, 64, 8)] {
            let pos = horizon_placement_positions(
                &mods, origin,
                &mut LegacyRandom::new(5))
                .expect("margin-boundary origin places");
            assert_eq!(pos.len(), 1, "{origin:?}");
            assert!((origin.0..origin.0 + 16)
                        .contains(&pos[0].0)
                    && pos[0].1 == 64
                    && (8..24).contains(&pos[0].2),
                    "{origin:?}: {pos:?}");
            let mut context = bedrock_carver_context();
            let pos_in = horizon_placement_positions_in(
                &mods, &mut context, origin,
                &mut LegacyRandom::new(5))
                .expect("_in margin-boundary places");
            assert_eq!(pos_in, pos, "{origin:?}");
        }
        // Horizon's own failures stay Horizon's:
        // a world-query modifier on the pure
        // context is the wrapped Horizon variant,
        // never InvalidOrigin.
        let heightmap = [PlacementModifier::Heightmap(
            horizon_world::heightmap::HeightmapType::
                OceanFloor)];
        match horizon_placement_positions(
            &heightmap, (0, 0, 0),
            &mut LegacyRandom::new(5)) {
            Err(PlacementPositionsError::Horizon(_)) => {}
            other => panic!("heightmap: {other:?}"),
        }
    }

    #[test]
    fn bh_feature_graph_placement_guard() {
        // G1 second-owner: datapack placed JSON reaches
        // bamboo through feature_graph; a fixed_placement
        // at an i32 extreme must hit the same placement
        // guard as horizon_placement_positions, before
        // any RNG draw — top-level and nested alike.
        let ground = |_x: i32, y: i32, _z: i32| {
            (y == 63).then_some("minecraft:grass_block")
        };
        let bamboo = r#"{"type":"minecraft:bamboo","probability":0.2}"#;
        let fixed = r#"{"type":"minecraft:fixed_placement","positions":[[2147483647,64,8]]}"#;
        // Every G1 type reachable through the dispatcher
        // (bamboo / blue_ice / block_blob / block_pile /
        // block_column), top-level, plus bamboo nested
        // under every public choice form the guard walks
        // (sequence / overlay / simple_random / boolean /
        // chance; weighted + pillar-cap share the same
        // validate_placed_feature_graph recursion).
        // Residual, exact: nested placed features inside
        // private-field types (root-system tree,
        // vegetation-patch vegetation, coral feature)
        // cannot be inspected here — horizon-world
        // accessor owed, not a local scan.
        let g1 = [
            bamboo,
            r#"{"type":"minecraft:blue_ice"}"#,
            r#"{"type":"minecraft:block_blob","state":{"id":"minecraft:stone"},"can_place_on":{"type":"minecraft:matching_blocks","blocks":"minecraft:stone"}}"#,
            r#"{"type":"minecraft:block_pile","state_provider":{"type":"minecraft:simple","state":{"id":"minecraft:hay_block","properties":{"axis":"y"}}}}"#,
            r#"{"type":"minecraft:block_column","layers":[{"height":1,"provider":{"type":"minecraft:simple","state":{"id":"minecraft:stone"}}}],"direction":"up","allowed_placement":{"type":"minecraft:true"},"prioritize_tip":false}"#,
        ];
        let mut cases: Vec<String> = g1.iter().map(|f|
            format!(r#"{{"feature":{f},"placement":[{fixed}]}}"#)
        ).collect();
        let nested =
            format!(r#"{{"feature":{bamboo},"placement":[{fixed}]}}"#);
        let plain =
            format!(r#"{{"feature":{bamboo},"placement":[]}}"#);
        for kind in ["sequence", "overlay",
                     "simple_random_selector"] {
            cases.push(format!(
                r#"{{"feature":{{"type":"minecraft:{kind}","features":[{nested}]}},"placement":[]}}"#));
        }
        cases.push(format!(
            r#"{{"feature":{{"type":"minecraft:random_boolean_selector","feature_true":{nested},"feature_false":{plain}}},"placement":[]}}"#));
        cases.push(format!(
            r#"{{"feature":{{"type":"minecraft:random_selector","features":[{{"feature":{nested},"chance":0.5}}],"default":{plain}}},"placement":[]}}"#));
        for json in cases {
            let mut rng = LegacyRandom::new(5);
            let err = horizon_placed_feature_cells(
                &json, (8, 64, 8), &mut rng, ground)
                .expect_err("extreme fixed placement rejected");
            assert!(err.contains("placement modifier"),
                    "{err}");
            let mut expect = LegacyRandom::new(5);
            assert_eq!(rng.next_long(), expect.next_long());
        }
    }

    #[test]
    fn bh_block_blob_generic_dispatch_rejected() {
        // Forest-rock single owner, order pinned:
        // any generic block_blob (configured,
        // placed behind RNG-drawing / heightmap
        // placement modifiers, nested under a
        // sequence, hidden in a private-field
        // vegetation patch, through the
        // pile-owner entry, which never lifts
        // blob, or through any other public
        // reader entry) rejects with the exact
        // sole-owner message naming
        // live48::block_blob
        // BEFORE any RNG draw, block read, or
        // height query -- the counting readers
        // below must stay at zero, so a late
        // rejection (after modifier draws or a
        // ground probe) fails this pin even if
        // it still errors. Production forest_rock
        // routes via worldgen
        // decorate_forest_rock ->
        // live48::block_blob::forest_rock_chunk_attempt.
        let blob = r#"{"type":"minecraft:block_blob","state":{"id":"minecraft:stone"},"can_place_on":{"type":"minecraft:matching_blocks","blocks":"minecraft:stone"}}"#;
        // Modifiers that would draw RNG (count /
        // in_square) and read height/block
        // (heightmap) if the chain ran first.
        let drawing = r#"[{"type":"minecraft:count","count":8},{"type":"minecraft:in_square"},{"type":"minecraft:heightmap","heightmap":"MOTION_BLOCKING_NO_LEAVES"}]"#;
        let placed_drawing = format!(
            r#"{{"feature":{blob},"placement":{drawing}}}"#);
        let nested = format!(
            r#"{{"feature":{{"type":"minecraft:sequence","features":[{placed_drawing}]}},"placement":{drawing}}}"#);
        let private = format!(
            r#"{{"type":"minecraft:vegetation_patch","vegetation_feature":{{"feature":{blob},"placement":{drawing}}}}}"#);
        // (json, entry): every public reader
        // entry -- 0 configured `_in`, 1 placed
        // `_in`, 2 pile-owner configured,
        // 3 configured `_with` (height),
        // 4/5 `_in_with_effects` configured/
        // placed, 6/7 plain configured/placed,
        // 8/9 plain `_with_effects` configured/
        // placed. Plain entries take no height
        // reader, so their height count is
        // trivially zero; block reads and RNG
        // are still pinned there.
        for (json, entry) in [
            (blob.to_string(), 0),
            (placed_drawing.clone(), 1),
            (nested, 1),
            (private, 0),
            (blob.to_string(), 2),
            (blob.to_string(), 3),
            (blob.to_string(), 4),
            (placed_drawing.clone(), 5),
            (blob.to_string(), 6),
            (placed_drawing.clone(), 7),
            (blob.to_string(), 8),
            (placed_drawing, 9),
        ] {
            let reads = std::cell::Cell::new(0);
            let heights = std::cell::Cell::new(0);
            let block = |_x: i32, y: i32, _z: i32| {
                reads.set(reads.get() + 1);
                (y == 63)
                    .then_some("minecraft:grass_block")
            };
            let height = |_x: i32, _z: i32| {
                heights.set(heights.get() + 1);
                64
            };
            let mut rng = LegacyRandom::new(5);
            let err = match entry {
                0 => horizon_configured_feature_cells_in(
                    &json, (8, 64, 8), &mut rng, &block,
                    Some(&height), MIN_Y, MIN_Y + 383,
                    SEA_LEVEL, 0)
                    .expect_err("configured block_blob"),
                1 => horizon_placed_feature_cells_in(
                    &json, (8, 64, 8), &mut rng, &block,
                    Some(&height), MIN_Y, MIN_Y + 383,
                    SEA_LEVEL, 0)
                    .expect_err("placed block_blob"),
                2 =>
                    horizon_configured_feature_cells_in_pile_owner(
                        &json, (8, 64, 8), &mut rng,
                        &block, Some(&height), MIN_Y,
                        MIN_Y + 383, SEA_LEVEL, 0)
                        .expect_err("pile-owner block_blob"),
                3 => horizon_configured_feature_cells_with(
                    &json, (8, 64, 8), &mut rng,
                    &block, Some(&height))
                    .expect_err(
                        "configured_with block_blob"),
                4 =>
                    horizon_configured_feature_cells_in_with_effects(
                        &json, (8, 64, 8), &mut rng,
                        &block, Some(&height), MIN_Y,
                        MIN_Y + 383, SEA_LEVEL, 0)
                        .err().expect(
                            "configured effects blob"),
                5 =>
                    horizon_placed_feature_cells_in_with_effects(
                        &json, (8, 64, 8), &mut rng,
                        &block, Some(&height), MIN_Y,
                        MIN_Y + 383, SEA_LEVEL, 0)
                        .err().expect(
                            "placed effects blob"),
                6 => horizon_configured_feature_cells(
                    &json, (8, 64, 8), &mut rng, block)
                    .expect_err(
                        "plain configured block_blob"),
                7 => horizon_placed_feature_cells(
                    &json, (8, 64, 8), &mut rng, block)
                    .expect_err(
                        "plain placed block_blob"),
                8 =>
                    horizon_configured_feature_cells_with_effects(
                        &json, (8, 64, 8), &mut rng,
                        block)
                        .err().expect(
                            "plain configured effects"),
                9 =>
                    horizon_placed_feature_cells_with_effects(
                        &json, (8, 64, 8), &mut rng,
                        block)
                        .err().expect(
                            "plain placed effects"),
                _ => unreachable!("entry {entry}"),
            };
            // Exact error text, not just the
            // constant: rewording the sole-owner
            // message must fail this pin.
            assert_eq!(err,
                "minecraft:block_blob is not \
                 dispatched here: \
                 live48::block_blob is the sole \
                 owner (forest_rock via worldgen \
                 decorate_forest_rock -> \
                 forest_rock_chunk_attempt)");
            assert_eq!(err, BLOCK_BLOB_REJECTED);
            assert_eq!(reads.get(), 0,
                "block read before blob rejection");
            assert_eq!(heights.get(), 0,
                "height query before blob rejection");
            let mut expect = LegacyRandom::new(5);
            assert_eq!(rng.next_long(),
                       expect.next_long(),
                       "RNG draw before blob rejection");
        }
    }

    #[test]
    fn bh_block_pile_generic_dispatch_rejected() {
        // Block-pile single owner: any configured
        // block_pile (vanilla pile_snow snow_layer /
        // pile_melon melon / pile_hay hay_block, and
        // state-blind any other block, since the
        // provider state is private in horizon-world)
        // must not stamp through the generic
        // feature_graph arm beside live48::block_pile
        // -- configured, placed and nested alike,
        // before any RNG draw. Production piles route
        // via worldgen decorate_melon /
        // decorate_pile_hay and structures' village
        // snow route into live48, whose body enters
        // through the
        // owner-only entry pinned below.
        let ground = |_x: i32, y: i32, _z: i32| {
            (y == 63).then_some("minecraft:grass_block")
        };
        let pile = |id: &str| format!(
            r#"{{"type":"minecraft:block_pile","state_provider":{{"type":"minecraft:simple","state":{{"id":"minecraft:{id}"}}}}}}"#);
        let hay = r#"{"type":"minecraft:block_pile","state_provider":{"type":"minecraft:simple","state":{"id":"minecraft:hay_block","properties":{"axis":"y"}}}}"#.to_string();
        let placed_hay =
            format!(r#"{{"feature":{hay},"placement":[]}}"#);
        let nested_melon = format!(
            r#"{{"feature":{{"type":"minecraft:sequence","features":[{{"feature":{},"placement":[]}}]}},"placement":[]}}"#,
            pile("melon"));
        for (json, configured) in [
            (pile("snow_layer"), true),
            (pile("melon"), true),
            (hay.clone(), true),
            // State-blind: no generic pile at all.
            (pile("stone"), true),
            (placed_hay, false),
            (nested_melon, false),
        ] {
            let mut rng = LegacyRandom::new(5);
            let err = if configured {
                horizon_configured_feature_cells(
                    &json, (8, 64, 8), &mut rng, ground)
                    .expect_err("configured block_pile")
            } else {
                horizon_placed_feature_cells(
                    &json, (8, 64, 8), &mut rng, ground)
                    .expect_err("placed block_pile")
            };
            // Exact error text, not just the
            // constant: rewording the sole-owner
            // message must fail this pin.
            assert_eq!(err,
                "minecraft:block_pile is not \
                 dispatched here: \
                 live48::block_pile is the sole \
                 owner (pile_melon/pile_hay \
                 via worldgen decorate_melon/\
                 decorate_pile_hay, pile_snow \
                 via structures village)");
            assert_eq!(err, BLOCK_PILE_REJECTED);
            // Rejection spends no RNG.
            let mut expect = LegacyRandom::new(5);
            assert_eq!(rng.next_long(), expect.next_long());
        }
        // Owner entry still runs Horizon's BlockPile
        // arm for the three vanilla pile states
        // (live48's body), and only that arm is
        // lifted: a block_blob through it is still
        // rejected, RNG untouched.
        for json in [pile("snow_layer"), pile("melon"),
                     hay] {
            let mut any_cells = false;
            for seed in 0..32i64 {
                let out =
                    horizon_configured_feature_cells_in_pile_owner(
                        &json, (8, 64, 8),
                        &mut LegacyRandom::new(seed),
                        &ground, None,
                        MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
                    .expect("owner pile dispatch");
                any_cells |= !out.cells.is_empty();
            }
            assert!(any_cells, "{json}: owner placed none");
        }
        let blob = r#"{"type":"minecraft:block_blob","state":{"id":"minecraft:stone"},"can_place_on":{"type":"minecraft:matching_blocks","blocks":"minecraft:stone"}}"#;
        let mut rng = LegacyRandom::new(5);
        let err =
            horizon_configured_feature_cells_in_pile_owner(
                blob, (8, 64, 8), &mut rng, &ground, None,
                MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
            .expect_err("owner entry keeps blob rejection");
        assert_eq!(err, BLOCK_BLOB_REJECTED);
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
        // Owner lift does not descend through the
        // accessor walk: a pile nested under a
        // sequence (public nested form) rejects on
        // the owner entry too, RNG untouched; only
        // the root/top-level pile above is lifted.
        let nested_owner = format!(
            r#"{{"type":"minecraft:sequence","features":[{{"feature":{},"placement":[]}}]}}"#,
            pile("melon"));
        let mut rng = LegacyRandom::new(5);
        let err =
            horizon_configured_feature_cells_in_pile_owner(
                &nested_owner, (8, 64, 8), &mut rng,
                &ground, None,
                MIN_Y, MIN_Y + 383, SEA_LEVEL, 0)
            .expect_err("owner nested pile");
        assert_eq!(err, BLOCK_PILE_REJECTED);
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn bh_preset_audit_placement_modifier_extremes() {
        // Modifier-borne extremes: direct
        // construction bypasses Horizon decode
        // bounds and decoded Fixed positions
        // are unbounded, so both entries must
        // reject the whole tree atomically as
        // InvalidModifier (never WorkLimit),
        // before any RNG draw or context
        // query — even when a drawing modifier
        // precedes the extreme one.
        use horizon_world::worldgen::{
            anchor::VerticalAnchor,
            block_predicate::BlockPredicate,
            height_provider::HeightProvider,
            value_provider::IntProvider,
        };
        let offset = |x: i32| {
            PlacementModifier::Offset([
                IntProvider::Constant(x),
                IntProvider::Constant(0),
                IntProvider::Constant(0),
            ])
        };
        let decoded_fixed = horizon_placement_modifier(
            r#"{"type":"minecraft:fixed_placement","positions":[[2147483647,64,8]]}"#)
            .expect("decoded fixed position");
        let cases: Vec<Vec<PlacementModifier>> = vec![
            vec![PlacementModifier::InSquare,
                 offset(i32::MAX)],
            vec![offset(i32::MIN)],
            vec![offset(17)],
            vec![PlacementModifier::Offset([
                IntProvider::Uniform {
                    min: -16, max: i32::MAX },
                IntProvider::Constant(0),
                IntProvider::Constant(0),
            ])],
            vec![PlacementModifier::Fixed(
                vec![[i32::MAX, 64, 8]])],
            vec![PlacementModifier::Fixed(
                vec![[8, 64, i32::MIN + 4095]])],
            vec![decoded_fixed],
            vec![PlacementModifier::HeightRange(
                HeightProvider::Constant(
                    VerticalAnchor::Absolute(
                        i32::MAX)))],
            vec![placement_height_uniform(
                i32::MIN, 64)],
            vec![PlacementModifier::HeightRange(
                HeightProvider::Uniform {
                    min: VerticalAnchor::AboveBottom(
                        i32::MAX),
                    max: VerticalAnchor::Absolute(64),
                })],
            vec![PlacementModifier::HeightRange(
                HeightProvider::Trapezoid {
                    min: VerticalAnchor::Absolute(0),
                    max: VerticalAnchor::Absolute(64),
                    plateau: -1,
                })],
            vec![PlacementModifier::HeightRange(
                HeightProvider::BiasedToBottom {
                    min: VerticalAnchor::Absolute(0),
                    max: VerticalAnchor::Absolute(64),
                    inner: 0,
                })],
            vec![PlacementModifier::RandomlySelected(
                vec![PlacementModifier::InSquare,
                     offset(17)])],
            vec![placement_count(i32::MAX)],
            vec![PlacementModifier::Cuboid {
                xz_size: IntProvider::Constant(
                    i32::MAX),
                y_size: IntProvider::Constant(1),
                include_edges: true,
                include_interior: true,
            }],
            vec![PlacementModifier::EnvironmentScan {
                upwards: true,
                target: BlockPredicate::True,
                allowed: BlockPredicate::True,
                max_steps: i32::MAX,
            }],
            // The codec's wrapping_abs check
            // passes i32::MIN predicate offsets.
            vec![PlacementModifier::BlockPredicate(
                BlockPredicate::InsideWorldBounds(
                    [i32::MIN, 0, 0]))],
            vec![placement_rarity(0)],
            vec![placement_random_chance(f32::NAN)],
            // Cumulative displacement: 256
            // offsets of 16 leave the margin.
            vec![offset(16); 256],
        ];
        let mut rng = LegacyRandom::new(5);
        for (index, mods) in cases.iter().enumerate() {
            match horizon_placement_positions(
                mods, (0, 64, 0), &mut rng) {
                Err(PlacementPositionsError::
                    InvalidModifier(_)) => {}
                other => panic!(
                    "case {index}: {other:?}"),
            }
            let mut context = bedrock_carver_context();
            match horizon_placement_positions_in(
                mods, &mut context, (0, 64, 0),
                &mut rng) {
                Err(PlacementPositionsError::
                    InvalidModifier(_)) => {}
                other => panic!(
                    "_in case {index}: {other:?}"),
            }
        }
        // No draw was spent on any rejection.
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
        // Display names the modifier bound,
        // not a work limit.
        let err = horizon_placement_positions(
            &[offset(i32::MAX)], (0, 64, 0),
            &mut LegacyRandom::new(5)).unwrap_err();
        let text = err.to_string();
        assert!(text.contains(
                    "placement modifier rejected")
                && !text.contains("work limit"),
                "{text}");
        // Zero context queries on rejection:
        // a heightmap modifier ahead of the
        // extreme one is never reached.
        struct CountingContext {
            queries: std::cell::Cell<usize>,
        }
        impl horizon_world::worldgen::placement::
            PlacementContext for CountingContext
        {
            fn generation(&self)
                -> horizon_world::worldgen::anchor::
                    WorldGenerationContext
            {
                self.queries
                    .set(self.queries.get() + 1);
                bedrock_carver_context()
            }
            fn min_y(&mut self) -> Result<i32,
                horizon_world::worldgen::placement::
                    PlacementQueryError>
            {
                self.queries
                    .set(self.queries.get() + 1);
                Ok(MIN_Y)
            }
            fn height(&mut self,
                _kind: horizon_world::heightmap::
                    HeightmapType,
                _x: i32, _z: i32) -> Result<i32,
                horizon_world::worldgen::placement::
                    PlacementQueryError>
            {
                self.queries
                    .set(self.queries.get() + 1);
                Err(horizon_world::worldgen::
                    placement::PlacementQueryError::
                    Unavailable)
            }
        }
        let mut context = CountingContext {
            queries: std::cell::Cell::new(0),
        };
        let mut rng = LegacyRandom::new(5);
        match horizon_placement_positions_in(
            &[PlacementModifier::Heightmap(
                horizon_world::heightmap::
                    HeightmapType::OceanFloor),
              offset(i32::MAX)],
            &mut context, (0, 64, 0), &mut rng) {
            Err(PlacementPositionsError::
                InvalidModifier(_)) => {}
            other => panic!("counting: {other:?}"),
        }
        assert_eq!(context.queries.get(), 0);
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
        // Boundary-valid values still place,
        // identically through both entries:
        // offset at both decode bounds, fixed
        // at both margin edges, anchors at
        // both codec bounds, cumulative
        // displacement just inside the margin.
        for (mods, origin, want) in [
            (vec![offset(16)], (0, 64, 0),
             vec![(16, 64, 0)]),
            (vec![offset(-16)], (0, 64, 0),
             vec![(-16, 64, 0)]),
            (vec![PlacementModifier::Fixed(
                vec![[i32::MAX - 4096, 64, 8]])],
             (i32::MAX - 4096, 64, 8),
             vec![(i32::MAX - 4096, 64, 8)]),
            (vec![PlacementModifier::Fixed(
                vec![[i32::MIN + 4096, 64, 8]])],
             (i32::MIN + 4096, 64, 8),
             vec![(i32::MIN + 4096, 64, 8)]),
            (vec![placement_height_uniform(
                2031, 2031)], (0, 64, 0),
             vec![(0, 2031, 0)]),
            (vec![placement_height_uniform(
                -2032, -2032)], (0, 64, 0),
             vec![(0, -2032, 0)]),
            (vec![offset(16); 255], (0, 64, 0),
             vec![(4080, 64, 0)]),
        ] {
            let pos = horizon_placement_positions(
                &mods, origin,
                &mut LegacyRandom::new(5))
                .expect("boundary-valid places");
            assert_eq!(&pos, &want, "{mods:?}");
            let mut context = bedrock_carver_context();
            let pos_in = horizon_placement_positions_in(
                &mods, &mut context, origin,
                &mut LegacyRandom::new(5))
                .expect("_in boundary-valid places");
            assert_eq!(&pos_in, &want, "{mods:?}");
        }
        // Decode-bound maxima place: count
        // 4096, cuboid 16 (17^3 cells), scan
        // 32 steps onto a true target, rarity
        // i32::MAX and random chance 1.
        assert_eq!(horizon_placement_positions(
            &[placement_count(4096)], (0, 64, 0),
            &mut LegacyRandom::new(5))
            .expect("count bound places").len(),
            4096);
        assert_eq!(horizon_placement_positions(
            &[PlacementModifier::Cuboid {
                xz_size: IntProvider::Constant(16),
                y_size: IntProvider::Constant(16),
                include_edges: true,
                include_interior: true,
            }], (0, 64, 0),
            &mut LegacyRandom::new(5))
            .expect("cuboid bound places").len(),
            4913);
        assert_eq!(horizon_placement_positions(
            &[PlacementModifier::EnvironmentScan {
                upwards: true,
                target: BlockPredicate::True,
                allowed: BlockPredicate::True,
                max_steps: 32,
            }], (0, 64, 0),
            &mut LegacyRandom::new(5))
            .expect("scan bound places"),
            vec![(0, 64, 0)]);
        assert!(horizon_placement_positions(
            &[placement_rarity(i32::MAX)],
            (0, 64, 0), &mut LegacyRandom::new(5))
            .is_ok());
        assert_eq!(horizon_placement_positions(
            &[placement_random_chance(1.0)],
            (0, 64, 0), &mut LegacyRandom::new(5))
            .expect("chance bound places"),
            vec![(0, 64, 0)]);
        // Horizon's own failures stay wrapped
        // unchanged: heightmap on the pure
        // context, and SurfaceRelative's
        // decoded i32::MIN/MAX sentinel bounds
        // are not rejected as modifiers (the
        // failure is Horizon's world query).
        for mods in [
            vec![PlacementModifier::Heightmap(
                horizon_world::heightmap::
                    HeightmapType::OceanFloor)],
            vec![PlacementModifier::SurfaceRelative {
                heightmap: horizon_world::heightmap::
                    HeightmapType::OceanFloor,
                min: i32::MIN,
                max: i32::MAX,
            }],
        ] {
            match horizon_placement_positions(
                &mods, (0, 64, 0),
                &mut LegacyRandom::new(5)) {
                Err(PlacementPositionsError::
                    Horizon(_)) => {}
                other => panic!("horizon: {other:?}"),
            }
        }
    }

    #[test]
    fn farm_sculk_and_structure_attachments_audited() {
        // Families that had no audit arm: supported
        // instances pass, floating ones are flagged
        // (fix_chunk is live, so both directions matter).
        let g = grid(&[
            // Crops on farmland pass (pitcher upper half
            // on its lower half); floating / soil crops fail.
            ((2, 63, 2), "farmland"), ((2, 64, 2), "wheat"),
            ((3, 63, 2), "farmland"), ((3, 64, 2), "carrots"),
            ((4, 63, 2), "farmland"),
            ((4, 64, 2), "pitcher_crop"),
            ((4, 65, 2), "pitcher_crop"),
            ((5, 64, 2), "potatoes"),
            ((6, 63, 2), "grass_block"),
            ((6, 64, 2), "beetroot"),
            ((7, 63, 2), "farmland"),
            ((7, 64, 2), "melon_stem"),
            ((7, 65, 2), "wheat"),
            // Sculk devices / redstone / campfire / bed on
            // a sturdy floor pass; floating ones fail.
            ((2, 40, 5), "sculk"), ((2, 41, 5), "sculk_sensor"),
            ((3, 40, 5), "sculk"),
            ((3, 41, 5), "sculk_shrieker"),
            ((4, 41, 5), "sculk_catalyst"),
            ((5, 63, 5), "stone"), ((5, 64, 5), "redstone_wire"),
            ((6, 64, 5), "powered_repeater"),
            ((7, 63, 5), "oak_planks"), ((7, 64, 5), "bed"),
            ((8, 64, 5), "campfire"),
            // Door lower on floor + upper on lower pass;
            // floating door, trapdoor, bell, end rod,
            // chain, scaffolding and banner fail, mounted
            // ones pass (incl. horizontal chain, temple
            // tripwire between hooks, wall scaffolding).
            ((2, 63, 9), "oak_planks"),
            ((2, 64, 9), "oak_door"), ((2, 65, 9), "oak_door"),
            ((3, 64, 9), "iron_door"),
            ((4, 64, 9), "stone"), ((5, 64, 9), "oak_trapdoor"),
            ((6, 64, 9), "spruce_trapdoor"),
            ((7, 66, 9), "oak_planks"), ((7, 65, 9), "bell"),
            ((8, 65, 9), "bell"),
            ((9, 63, 9), "purpur_block"),
            ((9, 64, 9), "end_rod"),
            ((10, 64, 9), "end_rod"),
            ((11, 66, 9), "blackstone"), ((11, 65, 9), "chain"),
            ((11, 64, 9), "chain"), ((12, 64, 9), "chain"),
            ((13, 64, 11), "chain"),
            ((2, 64, 12), "stone"), ((3, 64, 12), "scaffolding"),
            ((5, 64, 12), "scaffolding"),
            ((7, 63, 12), "stone"),
            ((7, 64, 12), "standing_banner"),
            ((8, 64, 12), "standing_banner"),
            ((9, 64, 12), "stone"), ((10, 64, 12), "wall_banner"),
            ((12, 64, 12), "wall_banner"),
            ((1, 64, 14), "stone"),
            ((2, 64, 14), "tripwire_hook"),
            ((3, 64, 14), "tripwire"), ((4, 64, 14), "tripwire"),
            ((5, 64, 14), "tripwire_hook"),
            ((6, 64, 14), "stone"),
            ((7, 64, 14), "tripwire"),
            // Non-sturdy: torch on a crop / sensor fails.
            ((2, 65, 2), "torch"),
            ((2, 42, 5), "torch"),
        ]);
        let issues = audit_names(g, 90);
        let at = |x: i32, y: i32, z: i32| {
            issues.iter().any(|i| (i.lx, i.y, i.lz) == (x, y, z))
        };
        for ok in [(2, 64, 2), (3, 64, 2), (4, 64, 2), (4, 65, 2),
                   (7, 64, 2), (2, 41, 5), (3, 41, 5), (5, 64, 5),
                   (7, 64, 5), (2, 64, 9), (2, 65, 9), (5, 64, 9),
                   (7, 65, 9), (9, 64, 9), (11, 65, 9),
                   (11, 64, 9), (12, 64, 9), (3, 64, 12),
                   (7, 64, 12), (10, 64, 12), (3, 64, 14),
                   (4, 64, 14)] {
            assert!(!at(ok.0, ok.1, ok.2), "ok {ok:?}: {issues:?}");
        }
        for bad in [(5, 64, 2), (6, 64, 2), (7, 65, 2),
                    (4, 41, 5), (6, 64, 5), (8, 64, 5),
                    (3, 64, 9), (6, 64, 9), (8, 65, 9),
                    (10, 64, 9), (13, 64, 11), (5, 64, 12),
                    (8, 64, 12), (12, 64, 12), (7, 64, 14),
                    (2, 65, 2), (2, 42, 5)] {
            assert!(at(bad.0, bad.1, bad.2),
                "bad {bad:?}: {issues:?}");
        }
    }

    #[test]
    fn coloured_candle_cake_needs_sturdy_floor() {
        // Regression: `*_candle_cake` does not end in
        // `_candle`, so coloured candle cakes fell
        // through every audit arm and a floating one
        // survived `fix_chunk`, unlike plain
        // `candle_cake` / `*_candle`. Supported
        // instances still pass; a torch on one still
        // fails (non-sturdy, as before).
        let g = grid(&[
            ((2, 63, 2), "stone"),
            ((2, 64, 2), "white_candle_cake"),
            ((2, 65, 2), "torch"),
            ((4, 64, 2), "red_candle_cake"),
            ((6, 64, 2), "light_blue_candle_cake"),
            ((8, 63, 2), "stone"),
            ((8, 64, 2), "candle_cake"),
            ((10, 64, 2), "white_candle"),
        ]);
        let issues = audit_names(g, 90);
        let kind_at = |x: i32, y: i32, z: i32| {
            issues.iter()
                .find(|i| (i.lx, i.y, i.lz) == (x, y, z))
                .map(|i| i.kind)
        };
        assert_eq!(kind_at(2, 64, 2), None, "{issues:?}");
        assert_eq!(kind_at(2, 65, 2),
            Some(IssueKind::HangingUnsupported),
            "{issues:?}");
        for x in [4, 6, 10] {
            assert_eq!(kind_at(x, 64, 2),
                Some(IssueKind::AdjacentUnsupported),
                "x={x}: {issues:?}");
        }
        assert_eq!(kind_at(8, 64, 2), None, "{issues:?}");
    }

    #[test]
    fn crop_and_dripleaf_stems_are_not_logs() {
        // `_stem` suffix in `is_log` made crop stems
        // trunks: the farmland crop arm never ran for
        // them, and they seeded leaf-decay distance.
        for s in ["melon_stem", "pumpkin_stem",
                  "attached_melon_stem",
                  "attached_pumpkin_stem",
                  "big_dripleaf_stem"] {
            assert!(!is_log(s), "{s}");
        }
        for s in ["oak_log", "crimson_stem", "warped_stem",
                  "stripped_crimson_stem",
                  "stripped_warped_stem", "mushroom_stem"] {
            assert!(is_log(s), "{s}");
        }
        let g = grid(&[
            // Stem on grass: not farmland, flagged.
            ((2, 63, 2), "grass_block"),
            ((2, 64, 2), "melon_stem"),
            // Stem on farmland passes.
            ((3, 63, 2), "farmland"),
            ((3, 64, 2), "pumpkin_stem"),
            // Stem floating beside a wall: no log
            // component support to hide behind.
            ((5, 64, 2), "stone"),
            ((6, 64, 2), "melon_stem"),
            // Leaves resting only on a crop stem still
            // decay: the stem is no distance-0 log.
            ((8, 62, 8), "farmland"),
            ((8, 63, 8), "melon_stem"),
            ((8, 64, 8), "oak_leaves"),
            // A real fungus trunk on netherrack passes.
            ((11, 63, 8), "netherrack"),
            ((11, 64, 8), "crimson_stem"),
        ]);
        let issues = audit_names(g, 90);
        let kind_at = |x: i32, y: i32, z: i32| {
            issues.iter()
                .find(|i| (i.lx, i.y, i.lz) == (x, y, z))
                .map(|i| i.kind)
        };
        assert_eq!(kind_at(2, 64, 2),
            Some(IssueKind::UnsupportedPlant), "{issues:?}");
        assert_eq!(kind_at(3, 64, 2), None, "{issues:?}");
        assert_eq!(kind_at(6, 64, 2),
            Some(IssueKind::UnsupportedPlant), "{issues:?}");
        assert_eq!(kind_at(8, 63, 8), None, "{issues:?}");
        assert_eq!(kind_at(8, 64, 8),
            Some(IssueKind::FloatingLeaves), "{issues:?}");
        assert_eq!(kind_at(11, 64, 8), None, "{issues:?}");
    }

    #[test]
    fn cactus_flower_pitcher_potted_dead_coral_heart_audited() {
        let g = grid(&[
            // Cactus flower on cactus passes, on soil fails.
            ((2, 63, 2), "sand"), ((2, 64, 2), "cactus"),
            ((2, 65, 2), "cactus_flower"),
            ((3, 63, 2), "grass_block"),
            ((3, 64, 2), "cactus_flower"),
            // Pitcher plant two-high on soil passes both
            // halves; floating upper half fails.
            ((5, 63, 2), "grass_block"),
            ((5, 64, 2), "pitcher_plant"),
            ((5, 65, 2), "pitcher_plant"),
            ((6, 65, 2), "pitcher_plant"),
            // Potted sapling on planks passes, floating fails.
            ((8, 63, 2), "oak_planks"),
            ((8, 64, 2), "potted_oak_sapling"),
            ((9, 64, 2), "potted_oak_sapling"),
            // Dead coral on stone passes (dry is fine),
            // floating dead coral / wall fan fails, wall
            // fan against stone passes.
            ((2, 64, 5), "stone"),
            ((2, 65, 5), "dead_brain_coral"),
            ((3, 65, 5), "dead_brain_coral"),
            ((4, 65, 5), "stone"),
            ((5, 65, 5), "dead_brain_coral_wall_fan"),
            ((7, 65, 5), "dead_brain_coral_wall_fan"),
            // Creaking heart in a trunk passes, lone fails.
            ((9, 64, 5), "pale_oak_log"),
            ((10, 64, 5), "creaking_heart"),
            ((12, 64, 5), "creaking_heart"),
            // Lightning rod on stone passes, floating fails.
            ((2, 63, 8), "stone"),
            ((2, 64, 8), "lightning_rod"),
            ((3, 64, 8), "lightning_rod"),
            // Torch resting on bush / dry grass fails.
            ((5, 63, 8), "grass_block"), ((5, 64, 8), "bush"),
            ((5, 65, 8), "torch"),
        ]);
        let issues = audit_names(g, 90);
        let at = |x: i32, y: i32, z: i32| {
            issues.iter().any(|i| (i.lx, i.y, i.lz) == (x, y, z))
        };
        for ok in [(2, 65, 2), (5, 64, 2), (5, 65, 2),
                   (8, 64, 2), (2, 65, 5), (5, 65, 5),
                   (10, 64, 5), (2, 64, 8)] {
            assert!(!at(ok.0, ok.1, ok.2), "ok {ok:?}: {issues:?}");
        }
        for bad in [(3, 64, 2), (6, 65, 2), (9, 64, 2),
                    (3, 65, 5), (7, 65, 5), (12, 64, 5),
                    (3, 64, 8), (5, 65, 8)] {
            assert!(at(bad.0, bad.1, bad.2),
                "bad {bad:?}: {issues:?}");
        }
    }

    #[test]
    fn bedrock_names_fire_portal_bubble_web_frame_cap_audited() {
        // Bedrock registry spellings (`web`, `portal`,
        // `trip_wire`, `dirt_with_roots`, `frame`,
        // `magma`) plus the families that had no arm:
        // fire, portals, bubble columns, webs/frames
        // and mushroom/fungus caps. Supported instances
        // pass, floating ones are flagged.
        let g = grid(&[
            // Fire on netherrack / soul soil / against a
            // log passes; floating fire fails.
            ((2, 63, 2), "netherrack"), ((2, 64, 2), "fire"),
            ((4, 64, 2), "fire"),
            ((6, 63, 2), "soul_soil"),
            ((6, 64, 2), "soul_fire"),
            ((8, 63, 2), "dirt"), ((8, 64, 2), "oak_log"),
            ((9, 64, 2), "fire"),
            // Sapling on dirt_with_roots, hanging roots
            // under it.
            ((11, 63, 2), "dirt_with_roots"),
            ((11, 64, 2), "oak_sapling"),
            ((13, 65, 2), "dirt_with_roots"),
            ((13, 64, 2), "hanging_roots"),
            // Portal sheet in an obsidian frame passes
            // (interior cell touches only portal); lone
            // portal / gateway fails, framed end portal
            // and bedrock gateway pass.
            ((2, 64, 5), "obsidian"), ((3, 64, 5), "portal"),
            ((3, 65, 5), "portal"), ((4, 64, 5), "portal"),
            ((7, 64, 5), "portal"),
            ((9, 64, 5), "end_portal_frame"),
            ((10, 64, 5), "end_portal"),
            ((12, 64, 5), "end_gateway"),
            ((13, 64, 5), "end_gateway"),
            ((14, 64, 5), "bedrock"),
            // Bubble columns chained from soul sand /
            // magma pass; a lone column cell fails.
            // Terrain wart on nylium passes.
            ((2, 40, 8), "soul_sand"),
            ((2, 41, 8), "bubble_column"),
            ((2, 42, 8), "bubble_column"),
            ((4, 40, 8), "magma"),
            ((4, 41, 8), "bubble_column"),
            ((6, 41, 8), "bubble_column"),
            ((9, 63, 8), "crimson_nylium"),
            ((9, 64, 8), "nether_wart_block"),
            // Web / frame against stone pass, lone ones
            // fail, and a torch resting on either fails
            // (non-sturdy under their Bedrock names).
            ((2, 64, 11), "stone"), ((3, 64, 11), "web"),
            ((3, 65, 11), "torch"),
            ((5, 64, 11), "web"),
            ((7, 64, 11), "stone"), ((8, 64, 11), "frame"),
            ((8, 65, 11), "torch"),
            ((10, 64, 11), "glow_frame"),
            // trip_wire span between hooks passes; a lone
            // trip_wire fails.
            ((2, 64, 13), "stone"),
            ((3, 64, 13), "tripwire_hook"),
            ((4, 64, 13), "trip_wire"),
            ((5, 64, 13), "trip_wire"),
            ((6, 64, 13), "tripwire_hook"),
            ((7, 64, 13), "stone"),
            ((9, 64, 13), "trip_wire"),
            // Mushroom cap on its stem and fungus cap on
            // its trunk pass; detached caps fail.
            ((2, 67, 2), "dirt"),
            ((2, 68, 2), "mushroom_stem"),
            ((2, 69, 2), "mushroom_stem"),
            ((2, 70, 2), "red_mushroom_block"),
            ((3, 70, 2), "red_mushroom_block"),
            ((6, 70, 2), "brown_mushroom_block"),
            ((7, 70, 2), "brown_mushroom_block"),
            ((13, 67, 8), "warped_nylium"),
            ((13, 68, 8), "warped_stem"),
            ((13, 69, 8), "warped_stem"),
            ((13, 70, 8), "warped_wart_block"),
            ((10, 70, 8), "warped_wart_block"),
            ((11, 70, 8), "shroomlight"),
        ]);
        let issues = audit_names(g, 90);
        let at = |x: i32, y: i32, z: i32| {
            issues.iter().any(|i| (i.lx, i.y, i.lz) == (x, y, z))
        };
        for ok in [(2, 64, 2), (6, 64, 2), (9, 64, 2),
                   (11, 64, 2), (13, 64, 2), (3, 64, 5),
                   (3, 65, 5), (4, 64, 5), (10, 64, 5),
                   (13, 64, 5), (2, 41, 8), (2, 42, 8),
                   (4, 41, 8), (9, 64, 8), (3, 64, 11),
                   (8, 64, 11), (4, 64, 13), (5, 64, 13),
                   (2, 70, 2), (3, 70, 2), (13, 70, 8)] {
            assert!(!at(ok.0, ok.1, ok.2), "ok {ok:?}: {issues:?}");
        }
        for bad in [(4, 64, 2), (7, 64, 5), (12, 64, 5),
                    (6, 41, 8), (5, 64, 11), (3, 65, 11),
                    (10, 64, 11), (8, 65, 11), (9, 64, 13),
                    (6, 70, 2), (7, 70, 2), (10, 70, 8),
                    (11, 70, 8)] {
            assert!(at(bad.0, bad.1, bad.2),
                "bad {bad:?}: {issues:?}");
        }
    }

    #[test]
    fn connectors_and_small_non_sturdy_families_audited() {
        // Connector families (fence/gate/wall/pane/
        // bars) had no arm and the small families
        // below read as sturdy support. Connected /
        // supported instances pass, lone connectors
        // and torches resting on non-sturdy blocks
        // fail (fix_chunk is live, both directions).
        let g = grid(&[
            // Fence run on grass, fence atop fence,
            // gate between fences, torch on the fence
            // post pass; lone fence / gate and a torch
            // on the gate fail.
            ((2, 63, 2), "grass_block"),
            ((2, 64, 2), "oak_fence"),
            ((2, 65, 2), "oak_fence"),
            ((2, 66, 2), "torch"),
            ((3, 64, 2), "oak_fence"),
            ((4, 64, 2), "fence_gate"),
            ((4, 65, 2), "torch"),
            ((5, 64, 2), "spruce_fence"),
            ((7, 64, 2), "oak_fence"),
            ((9, 64, 2), "oak_fence_gate"),
            // Wall on stone + stacked wall pass, lone
            // wall fails; window pane between stone +
            // stacked pane pass, lone pane and a torch
            // on the pane fail; bars against stone
            // pass, lone bars fail.
            ((2, 63, 5), "stone"),
            ((2, 64, 5), "cobblestone_wall"),
            ((2, 65, 5), "cobblestone_wall"),
            ((4, 64, 5), "stone_brick_wall"),
            ((6, 64, 5), "stone"),
            ((7, 64, 5), "glass_pane"),
            ((7, 65, 5), "white_stained_glass_pane"),
            ((7, 66, 5), "torch"),
            ((8, 64, 5), "stone"),
            ((10, 64, 5), "glass_pane"),
            ((12, 63, 5), "stone"),
            ((12, 64, 5), "iron_bars"),
            ((14, 64, 5), "iron_bars"),
            // Supported small blocks pass themselves;
            // a torch resting on any of them fails.
            ((2, 63, 8), "sand"), ((2, 64, 8), "cactus"),
            ((2, 65, 8), "torch"),
            ((4, 64, 8), "stone"), ((5, 64, 8), "ladder"),
            ((5, 65, 8), "torch"),
            ((7, 63, 8), "end_stone"),
            ((7, 64, 8), "chorus_plant"),
            ((7, 65, 8), "torch"),
            ((9, 63, 8), "soul_sand"),
            ((9, 64, 8), "nether_wart"),
            ((9, 65, 8), "torch"),
            ((11, 64, 8), "amethyst_block"),
            ((12, 64, 8), "amethyst_cluster"),
            ((12, 65, 8), "torch"),
            ((13, 63, 8), "stone"),
            ((13, 64, 8), "flower_pot"),
            ((13, 65, 8), "torch"),
            // Snow on a sea pickle, torch on cake /
            // skull / brewing stand / conduit /
            // dripstone spike / dragon egg all fail;
            // the supported blocks themselves pass
            // (conduit has no arm of its own — it
            // legitimately floats in its frame — so
            // only the torch on it is pinned).
            ((2, 40, 11), "stone"),
            ((2, 41, 11), "sea_pickle"),
            ((2, 42, 11), "snow_layer"),
            ((4, 63, 11), "stone"), ((4, 64, 11), "cake"),
            ((4, 65, 11), "torch"),
            ((6, 63, 11), "stone"),
            ((6, 64, 11), "skeleton_skull"),
            ((6, 65, 11), "torch"),
            ((8, 63, 11), "stone"),
            ((8, 64, 11), "brewing_stand"),
            ((8, 65, 11), "torch"),
            ((10, 63, 11), "stone"),
            ((10, 64, 11), "conduit"),
            ((10, 65, 11), "torch"),
            ((12, 63, 11), "dripstone_block"),
            ((12, 64, 11), "pointed_dripstone"),
            ((12, 65, 11), "torch"),
            ((14, 63, 11), "stone"),
            ((14, 64, 11), "dragon_egg"),
            ((14, 65, 11), "torch"),
            // Torch on fungus / turtle egg / candle
            // cake / potted sapling fails too.
            ((2, 63, 13), "crimson_nylium"),
            ((2, 64, 13), "crimson_fungus"),
            ((2, 65, 13), "torch"),
            ((4, 63, 13), "sand"),
            ((4, 64, 13), "turtle_egg"),
            ((4, 65, 13), "torch"),
            ((6, 63, 13), "stone"),
            ((6, 64, 13), "candle_cake"),
            ((6, 65, 13), "torch"),
            ((8, 63, 13), "oak_planks"),
            ((8, 64, 13), "potted_oak_sapling"),
            ((8, 65, 13), "torch"),
        ]);
        let issues = audit_names(g, 90);
        let at = |x: i32, y: i32, z: i32| {
            issues.iter().any(|i| (i.lx, i.y, i.lz) == (x, y, z))
        };
        for ok in [(2, 64, 2), (2, 65, 2), (2, 66, 2),
                   (3, 64, 2), (4, 64, 2), (5, 64, 2),
                   (2, 64, 5), (2, 65, 5), (7, 64, 5),
                   (7, 65, 5), (12, 64, 5), (2, 64, 8),
                   (5, 64, 8), (7, 64, 8), (9, 64, 8),
                   (12, 64, 8), (13, 64, 8), (2, 41, 11),
                   (4, 64, 11), (6, 64, 11), (8, 64, 11),
                   (12, 64, 11), (14, 64, 11), (2, 64, 13),
                   (4, 64, 13), (6, 64, 13), (8, 64, 13)] {
            assert!(!at(ok.0, ok.1, ok.2), "ok {ok:?}: {issues:?}");
        }
        for bad in [(4, 65, 2), (7, 64, 2), (9, 64, 2),
                    (4, 64, 5), (7, 66, 5), (10, 64, 5),
                    (14, 64, 5), (2, 65, 8), (5, 65, 8),
                    (7, 65, 8), (9, 65, 8), (12, 65, 8),
                    (13, 65, 8), (2, 42, 11), (4, 65, 11),
                    (6, 65, 11), (8, 65, 11), (10, 65, 11),
                    (12, 65, 11), (14, 65, 11), (2, 65, 13),
                    (4, 65, 13), (6, 65, 13), (8, 65, 13)] {
            assert!(at(bad.0, bad.1, bad.2),
                "bad {bad:?}: {issues:?}");
        }
    }

    #[test]
    fn sturdy_adapter_snow_state_pins() {
        // Full snow resolves to the sturdy
        // `snow_block` palette default; fewer
        // layers, bare snow, and malformed
        // bracket form fail closed to the
        // non-sturdy `snow_layer` default.
        let palette = veg_palette();
        assert_eq!(
            veg_state_id(
                &palette, "snow_layer[layers=8]"),
            palette.defaults["snow_block"]);
        for name in ["snow_layer[layers=7]",
                     "snow_layer",
                     "snow_layer[layers=8"] {
            assert_eq!(
                veg_state_id(&palette, name),
                palette.defaults["snow_layer"],
                "{name}");
        }
        // Malformed bracket form is never sturdy,
        // even on an otherwise sturdy name.
        assert!(!adapter_name_state_sturdy("stone["));
        // The field-cached snow ids are exactly the
        // `defaults` entries they replace (the snow
        // arm no longer re-parses the name through
        // `adapter_name_state_sturdy` or hashes
        // `defaults[..]` per read), and the
        // malformed sentinel is the layer field.
        assert_eq!(palette.snow_layer_id,
                   palette.defaults["snow_layer"]);
        assert_eq!(palette.snow_block_id,
                   palette.defaults["snow_block"]);
        assert_eq!(veg_state_id(&palette, "stone["),
                   palette.snow_layer_id);
        assert_eq!(
            veg_state_id(
                &palette, "snow_layer[layers=8]"),
            palette.snow_block_id);
    }

    #[test]
    fn veg_tags_and_sturdy_tables_are_cached_once() {
        // Acceleration pins: the tag map is built once
        // per process (not per `block_matches_tag`
        // query), every cached key is already its own
        // `qualified` form (the canonical fast path in
        // `block_matches_tag` relies on it), and the
        // precomputed sturdy tables agree with the
        // uncached name+state classifier on every
        // palette state.
        assert!(std::ptr::eq(veg_tags(), veg_tags()));
        assert!(!veg_tags().is_empty());
        for key in veg_tags().keys() {
            assert_eq!(
                horizon_items::recipe_sources::
                    qualified(key),
                *key, "{key}");
        }
        assert!(veg_tags()["minecraft:leaves"].iter()
            .any(|m| m == "minecraft:oak_leaves"));
        assert!(veg_tags()["minecraft:logs"].iter()
            .any(|m| m == "minecraft:oak_log"));

        let palette = veg_palette();
        assert_eq!(palette.sturdy.len(),
                   palette.states.len());
        assert_eq!(palette.face_sturdy.len(),
                   palette.states.len());
        for (id, (name, props)) in
            palette.states.iter().enumerate()
        {
            let expect =
                palette_state_sturdy_uncached(name, props);
            assert_eq!(
                palette_state_sturdy(&palette, id as u32),
                expect, "{name} {props:?}");
            assert_eq!(
                palette_state_face_sturdy(
                    &palette, id as u32),
                expect && !matches!(*name,
                    "dirt_path" | "grass_path"),
                "face {name} {props:?}");
        }
        // Unknown ids still fail closed, snow keeps
        // its layers, and dirt path is solid but has
        // no sturdy face.
        assert!(!palette_state_sturdy(&palette, u32::MAX));
        assert!(!palette_state_face_sturdy(
            &palette, u32::MAX));
        let snow = |layers: &str| {
            palette.states.iter().position(|(name, props)| {
                *name == "snow_layer"
                    && props.contains(&("layers", layers))
            }).unwrap() as u32
        };
        assert!(palette_state_sturdy(&palette, snow("8")));
        assert!(!palette_state_sturdy(&palette, snow("7")));
        let path = palette.defaults["dirt_path"];
        assert!(palette_state_sturdy(&palette, path));
        assert!(!palette_state_face_sturdy(&palette, path));

        // `block_matches_tag` answers are unchanged
        // for canonical, bare, unnormalized and
        // garbage tag spellings.
        let block = |_: i32, y: i32, _: i32| {
            (y == 63).then_some("oak_leaves")
        };
        let mut world = HorizonVegWorld {
            palette: palette.clone(), block: &block,
            height: None, overlay: HashMap::new(),
            writes: Vec::new(),
            effects: HorizonFeatureSideEffects::default(),
            min_y: MIN_Y, max_y: MIN_Y + 383,
            sea_level: SEA_LEVEL, world_seed: 0,
            world_rng: 0, should_freeze: false,
        };
        let matches_tag = |world: &mut HorizonVegWorld<'_>,
                           tag: &str| {
            <HorizonVegWorld<'_> as
                horizon_world::worldgen::placement::
                    PlacementContext>::block_matches_tag(
                        world, [0, 63, 0], tag).unwrap()
        };
        assert!(matches_tag(&mut world, "minecraft:leaves"));
        assert!(matches_tag(&mut world, "leaves"));
        assert!(matches_tag(
            &mut world, "  MINECRAFT:LEAVES "));
        assert!(!matches_tag(&mut world, "minecraft:logs"));
        assert!(!matches_tag(
            &mut world, "minecraft:leaves:extra"));
        assert!(!matches_tag(
            &mut world, "minecraft:no_such_tag"));
    }

    #[test]
    fn cached_air_stone_ids_match_defaults() {
        // The field-cached ids are exactly the
        // `defaults` entries they replace, and every
        // read path that used the hash lookup keeps
        // its answer: bare/prefixed air and stone,
        // unknown names as stone, malformed bracket
        // form as the snow_layer sentinel, absent
        // cells as air, overlay writes still win.
        let palette = veg_palette();
        assert_eq!(palette.air_id, palette.defaults["air"]);
        assert_eq!(palette.stone_id,
                   palette.defaults["stone"]);
        assert_eq!(veg_state_id(&palette, "air"),
                   palette.air_id);
        assert_eq!(veg_state_id(&palette, "minecraft:air"),
                   palette.air_id);
        assert_eq!(veg_state_id(&palette, "stone"),
                   palette.stone_id);
        assert_eq!(veg_state_id(&palette, "minecraft:stone"),
                   palette.stone_id);
        assert_eq!(veg_state_id(&palette, "no_such_block"),
                   palette.stone_id);
        assert_eq!(veg_state_id(&palette, "stone["),
                   palette.defaults["snow_layer"]);
        let block = |_: i32, _: i32, _: i32|
            -> Option<&'static str> { None };
        let mut world = HorizonVegWorld {
            palette: palette.clone(), block: &block,
            height: None, overlay: HashMap::new(),
            writes: Vec::new(),
            effects: HorizonFeatureSideEffects::default(),
            min_y: MIN_Y, max_y: MIN_Y + 383,
            sea_level: SEA_LEVEL, world_seed: 0,
            world_rng: 0, should_freeze: false,
        };
        assert_eq!(world.read_id(0, 64, 0), palette.air_id);
        world.write([0, 64, 0], palette.stone_id);
        assert_eq!(world.read_id(0, 64, 0),
                   palette.stone_id);
        assert_eq!(world.read_id(1, 64, 0), palette.air_id);
    }

    #[test]
    fn height_survives_snow_state_sturdy() {
        // Overlay palette snow keeps its layers: only
        // layers=8 is sturdy support / a heightmap hit;
        // layers=7 and a malformed external name fail
        // closed in both `survives` and `height`.
        use horizon_world::heightmap::HeightmapType as H;
        let palette = veg_palette();
        let snow = |layers: &str| {
            palette.states.iter().position(|(name, props)| {
                *name == "snow_layer"
                    && props.contains(&("layers", layers))
            }).unwrap() as u32
        };
        for (layers, sturdy) in [("8", true), ("7", false)] {
            let block = |_: i32, y: i32, _: i32| {
                (y == 62).then_some("stone")
            };
            let mut world = HorizonVegWorld {
                palette: palette.clone(), block: &block,
                height: None,
                overlay: HashMap::from([((0, 63, 0),
                                         snow(layers))]),
                writes: Vec::new(),
                effects:
                    HorizonFeatureSideEffects::default(),
                min_y: MIN_Y, max_y: MIN_Y + 383,
                sea_level: SEA_LEVEL, world_seed: 0,
                world_rng: 0, should_freeze: false,
            };
            assert_eq!(
                world.survives(
                    palette.defaults["brown_mushroom"],
                    [0, 64, 0]),
                sturdy, "survives layers={layers}");
            for kind in [H::OceanFloor, H::MotionBlocking,
                         H::MotionBlockingNoLeaves] {
                let height = <HorizonVegWorld<'_> as
                    horizon_world::worldgen::placement::
                        PlacementContext>::height(
                            &mut world, kind, 0, 0).unwrap();
                assert_eq!(height, if sturdy { 64 } else { 63 },
                           "{kind:?} layers={layers}");
            }
        }
        // Malformed external support is never sturdy.
        assert!(!survives_at(
            &[((0, 63, 0), "stone[")],
            "brown_mushroom", [0, 64, 0]));
        assert!(survives_at(
            &[((0, 63, 0), "snow_layer[layers=8]")],
            "brown_mushroom", [0, 64, 0]));
        assert!(!survives_at(
            &[((0, 63, 0), "snow_layer[layers=7]")],
            "brown_mushroom", [0, 64, 0]));
    }

    #[test]
    fn bh_preset_audit_modifier_float_absolute_ranges() {
        // Modifier float/absolute audit: a
        // clamped-normal int provider with
        // non-finite mean/deviation or
        // negative deviation, and inverted
        // absolute anchor pairs on height
        // providers / the height-range
        // predicate, silently clamped /
        // pinned / filtered instead of
        // erroring. Both entries must now
        // reject them atomically as
        // InvalidModifier before any draw,
        // nested forms included; relative
        // anchors and min == max stay valid.
        use horizon_world::worldgen::{
            anchor::VerticalAnchor,
            block_predicate::BlockPredicate,
            height_provider::HeightProvider,
            value_provider::IntProvider,
            weighted::WeightedList,
        };
        let normal = |mean: f32, deviation: f32| {
            PlacementModifier::Count(
                IntProvider::ClampedNormal {
                    mean, deviation,
                    min: 0, max: 4096,
                })
        };
        let biased = |very: bool| {
            let (min, max) = (
                VerticalAnchor::Absolute(64),
                VerticalAnchor::Absolute(0),
            );
            PlacementModifier::HeightRange(
                if very {
                    HeightProvider::VeryBiasedToBottom {
                        min, max, inner: 1,
                    }
                } else {
                    HeightProvider::BiasedToBottom {
                        min, max, inner: 1,
                    }
                })
        };
        let cases: Vec<Vec<PlacementModifier>> = vec![
            vec![normal(f32::NAN, 1.0)],
            vec![normal(f32::INFINITY, 1.0)],
            vec![normal(2.0, f32::NAN)],
            vec![normal(2.0, f32::INFINITY)],
            vec![normal(2.0, -1.0)],
            // Nested: clamped source and
            // weighted entry recurse.
            vec![PlacementModifier::Count(
                IntProvider::Clamped {
                    source: Box::new(
                        IntProvider::ClampedNormal {
                            mean: f32::NAN,
                            deviation: 1.0,
                            min: 0, max: 10,
                        }),
                    min: 0, max: 10,
                })],
            vec![PlacementModifier::Count(
                IntProvider::Weighted(
                    WeightedList::new(vec![(
                        IntProvider::ClampedNormal {
                            mean: 2.0,
                            deviation: -1.0,
                            min: 0, max: 10,
                        },
                        1,
                    )]).expect("weighted list")))],
            // The live builders emit absolute
            // anchors, so their inverted
            // chains reject too.
            vec![placement_height_uniform(64, 0)],
            vec![placement_height_trapezoid(
                64, 0, 0)],
            vec![biased(false)],
            vec![biased(true)],
            vec![PlacementModifier::HeightRange(
                HeightProvider::Weighted(
                    WeightedList::new(vec![(
                        HeightProvider::Uniform {
                            min: VerticalAnchor::
                                Absolute(64),
                            max: VerticalAnchor::
                                Absolute(0),
                        },
                        1,
                    )]).expect("weighted list")))],
            vec![PlacementModifier::BlockPredicate(
                BlockPredicate::HeightRange {
                    min: VerticalAnchor::Absolute(64),
                    max: VerticalAnchor::Absolute(0),
                })],
            // A drawing modifier ahead of the
            // garbage one is never reached.
            vec![PlacementModifier::InSquare,
                 placement_height_uniform(64, 0)],
        ];
        let mut rng = LegacyRandom::new(5);
        for (index, mods) in cases.iter().enumerate() {
            match horizon_placement_positions(
                mods, (0, 64, 0), &mut rng) {
                Err(PlacementPositionsError::
                    InvalidModifier(_)) => {}
                other => panic!(
                    "case {index}: {other:?}"),
            }
            let mut context = bedrock_carver_context();
            match horizon_placement_positions_in(
                mods, &mut context, (0, 64, 0),
                &mut rng) {
                Err(PlacementPositionsError::
                    InvalidModifier(_)) => {}
                other => panic!(
                    "_in case {index}: {other:?}"),
            }
        }
        // No draw was spent on any rejection.
        let mut expect = LegacyRandom::new(5);
        assert_eq!(rng.next_long(), expect.next_long());
        // Boundary-valid forms still place:
        // deviation 0 pins the count, and
        // min == max pins the height.
        assert_eq!(horizon_placement_positions(
            &[normal(2.0, 0.0)], (0, 64, 0),
            &mut LegacyRandom::new(5))
            .expect("zero deviation places"),
            vec![(0, 64, 0), (0, 64, 0)]);
        assert_eq!(horizon_placement_positions(
            &[placement_height_uniform(64, 64)],
            (0, 64, 0), &mut LegacyRandom::new(5))
            .expect("equal anchors place"),
            vec![(0, 64, 0)]);
        // A relative anchor pair is the
        // context's contract, not judged
        // here: above-bottom 10 resolves
        // below absolute 0 in the Bedrock
        // context and places in range.
        let pos = horizon_placement_positions(
            &[PlacementModifier::HeightRange(
                HeightProvider::Uniform {
                    min: VerticalAnchor::AboveBottom(10),
                    max: VerticalAnchor::Absolute(0),
                })],
            (0, 64, 0), &mut LegacyRandom::new(5))
            .expect("relative anchors place");
        assert_eq!(pos.len(), 1);
        assert!((MIN_Y + 10..=0).contains(&pos[0].1),
            "{pos:?}");
    }
}
