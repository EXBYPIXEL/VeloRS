//! Lane 48 `cave`: Bedrock wrapper over the vendored Horizon
//! cave/canyon carvers (`horizon_world::worldgen::carver`,
//! `crates/horizon-world/src/worldgen/carver.rs` +
//! `carver/{canyon,generation}.rs`) plus the spawner/loot
//! recording adapter for Horizon's cave feature trio
//! (lake / monster room / geode,
//! `crates/horizon-world/src/worldgen/cave.rs`). The carve
//! itself is Horizon's own `CaveCarver`/`CanyonCarver::carve`
//! and `generate_carving_mask` — nothing here reimplements a
//! tunnel walk. Bedrock adaptation is only: vanilla datapack
//! configs, absolute-anchor y providers, the overworld
//! generation context (min_y -64, height 384, sea level 63),
//! mask bounds matching Horizon's non-upgrading mask
//! (-63..=312), and expanding mask columns to world cells.
//! Density caves (cheese/spaghetti/noodle) are
//! `src/density.rs`; cave-biome choice/decoration is
//! `src/worldgen.rs`; neither is this file.
//!
//! # Production callers (grep-verified 2026-12-16)
//!
//! - Carving mask LIVE: worldgen `Gen::carving_mask`
//!   calls `crate::live48::cave::horizon_carving_mask`
//!   directly (cached per chunk); the underground pass
//!   (gated `options.caves`) applies it via
//!   `live48::carving::apply_mask_bedrock`, stamping
//!   carved cells into the chunk overlay. The trio
//!   (cave, cave_extra_underground, canyon) runs at every
//!   origin in that ordinal order (seed+index per carver,
//!   as Horizon does). `src/features.rs` re-exports this
//!   module's carver API for features-internal and
//!   live48-sibling users; the duplicates that lived there
//!   are deleted (re-export only, one output owner).
//! - Spawner/loot adapter LIVE: `src/features.rs` wraps
//!   `CaveSideEffectWorld` in the configured and placed
//!   `_with_effects` entries (placed via
//!   `place_with_cave_side_effects`). The cave-trio
//!   presets `horizon_lake_cells` /
//!   `horizon_monster_room_cells` /
//!   `horizon_amethyst_geode_cells` are called from
//!   worldgen `place_cave_trio_attempts` (itself called
//!   from `underground_features_uncached`); cells stamp
//!   via `stamp_cave_trio_cells` and effects queue via
//!   `apply_feature_side_effects`, pruned in `generate`
//!   to final mob_spawner/chest cells and stamped into
//!   the per-chunk carry (`stamp_chunk_spawner_loot`).
//!   Plain `horizon_configured_feature_cells{,_with,_in}`
//!   / `horizon_placed_feature_cells{,_in}` entries ERROR
//!   on recorded spawner/loot instead of discarding them
//!   (`reject_discarded_spawner_loot`); the cave trio
//!   must keep using the presets / `_with_effects`
//!   entries.
//! - Server drain LIVE (2026-12-16, G2 cave lane):
//!   server `materialise_chunk` calls
//!   `drain_cave_spawner_loot` before
//!   `scan_chunk_block_entities`; it drains
//!   `worldgen::take_chunk_spawner_loot`, re-checks the
//!   live block + player edits, claims the spawner cell
//!   and stamps the exact recorded mob (restart
//!   re-derivation via the persisted `cave-spawner/...`
//!   materialised-records key), and stamps the exact
//!   loot table+seed on the chest. The scan defaults
//!   (zombie / simple_dungeon derived seed) no longer
//!   win on monster-room cells.
//! - Delegation completeness machine-checked against the
//!   vendored traits: all 52 `PlacementContext` methods
//!   (trait total minus `fmt`) and all 3 `FeatureWorld`
//!   methods are overridden here, so no trait default can
//!   silently replace an inner-world override.
//!
//! # Remaining gaps (outside this file; do not claim live)
//!
//! 1. Biome-based carver selection: the per-biome lists
//!    are now transcribed in this file
//!    (`biome_carver_kinds`, from the local vanilla
//!    bundle's `biomes.json`, 2026-12-18). All 56
//!    overworld biomes list the identical trio in the
//!    identical ordinal order, so production's
//!    trio-at-every-origin mask already IS the vanilla
//!    overworld selection; wiring per-origin selection
//!    (`horizon_carving_mask_for_origins` + prebuilt
//!    per-biome lists) would change no overworld output.
//!    What remains outside this file: nether/end
//!    dimension carving (5 nether biomes list only
//!    `minecraft:nether_cave`, not yet buildable here —
//!    see `OVERWORLD_CARVER_BIOMES`; 6 end biomes list
//!    none). Version pin owed: the bundle's
//!    `cave_extra_underground` omits
//!    `start_vertical_radius_multiplier` (Horizon
//!    default constant 1.0, no draw) while
//!    `CAVE_EXTRA_CARVER` carries the older datapack's
//!    uniform 0.5..1.0 (one draw per start); changing it
//!    alters mask output/goldens, so it is an
//!    integrator version decision, not done silently.
//! 2. Block ticks / postprocessing from cave-trio
//!    effects stamp into the per-chunk carry
//!    (`take_chunk_feature_effects`) in `generate`
//!    and drain in server `materialise_chunk`
//!    (ticks scheduled, marks neighbour-updated).
//! 3. Cargo/phone verification owed by coordinator/EXBY;
//!    no phone-proven claim applies to this lane yet.
//!
//! # Why the trio goes through the dispatcher
//!
//! The vendored `worldgen::cave` trio is BLOCKED for direct
//! wrapping: `LakeFeature` (cave.rs:64) has
//! `pub(crate) fn decode` (:73) and `pub(crate) fn place`
//! (:108); `MonsterRoomFeature` (:268) has `pub(crate) fn
//! new` (:272) and `pub(crate) fn place` (:280);
//! `GeodeFeature` (:435) has `pub(crate) fn decode` (:468)
//! and `pub(crate) fn place` (:568). The structs are `pub`,
//! their constructors and placement are not reachable from
//! this crate. The only route in is Horizon's
//! configured-feature dispatcher (`feature_graph.rs:618,
//! 625,629` decode `minecraft:lake` /
//! `minecraft:monster_room` / `minecraft:geode`), which
//! `src/features.rs` wraps (entries above). Without the
//! adapter in this file that route loses the dungeon:
//! `HorizonVegWorld` overrides NEITHER side-effect hook,
//! so the trait defaults in vendored
//! `placement/context.rs` decide: `configure_spawner`
//! (:112) defaults to `Ok(())` — the dungeon's mob choice
//! (cave.rs:378-379) is SILENTLY DROPPED, spawner cell
//! still placed; `set_block_entity_loot_table` (:138)
//! defaults to `Err(Unavailable)`, and
//! `MonsterRoomFeature::place` propagates it (cave.rs:369
//! `.map_err(query)?`) — so a dungeon whose chest
//! placement qualifies (walls == 1) ERRORS OUT ENTIRELY
//! and the spawner write (cave.rs:377) is never reached.
//! `CaveSideEffectWorld<W>` records both hooks instead
//! (`configure_spawner` -> `SpawnerAssignment`;
//! `set_block_entity_loot_table` -> `LootAssignment` with
//! the seed drawn as exactly one `next_long`, matching
//! the vendored container-present path), and
//! `place_with_cave_side_effects` places a decoded cave
//! feature only through the recording world, rolling back
//! effects recorded by a placement that returns `Err`.
//!
//! # Caller-contract hardening (output-preserving)
//!
//! Config builders reject the shapes Horizon's own
//! `from_json` rejects (probability outside 0..=1 / NaN /
//! -0.0, inverted or non-finite ranges, negative count,
//! `width_smoothness < 1`, trapezoid plateau outside
//! `0..=max-min`, blank/whitespace-padded kind, y anchors
//! outside Horizon's vertical-anchor codec range
//! `-2032..=2031`) with a
//! named panic instead of building a carver that silently
//! never/always starts or samples inverted providers;
//! `large_feature_random` asserts the ordinal `index >=
//! 0`; `carving_mask_cells` uses checked chunk arithmetic
//! (same panic in debug and release, no wrapped
//! coordinates) and preallocates; the side-effect adapter
//! rejects entity/table ids that are not strict
//! namespaced resource locations (loot rejection draws
//! NO seed), coalesces a repeated
//! assignment at one position last-wins (the block-entity
//! semantics a caller stamping in order would get), and
//! gains `take_effects` so a reused world cannot
//! double-stamp.

use std::sync::{Arc, OnceLock};

use horizon_core::carving::{CarvingMask, CarvingMaskError};
use horizon_core::position::ChunkPos;
use horizon_core::random::{LegacyRandom, RandomSource};
use horizon_world::worldgen::anchor::{
    VerticalAnchor, WorldGenerationContext,
};
use horizon_world::worldgen::carver::{
    CanyonCarver, CanyonShape, CarverError, CaveCarver,
    MaskGenerationError, WorldCarver,
};
use horizon_world::worldgen::height_provider::HeightProvider;
use horizon_world::worldgen::value_provider::{
    FloatProvider, IntProvider,
};

/// Overworld build floor; must stay `worldgen::MIN_Y`.
pub const MIN_Y: i32 = -64;
/// Overworld build height (y -64..=319).
pub const HEIGHT: i32 = 384;
/// Vanilla sea-level datum; must stay `config::SEA_LEVEL`
/// (top water block is y=62).
pub const SEA_LEVEL: i32 = 63;

/// Cave carver kinds with vanilla probabilities / y ranges
/// (docs/config/test table; the builders below use the full
/// configs, whose probability/y values these mirror — a test
/// pins the two together).
pub struct CarverConfig {
    pub kind: &'static str,
    pub probability: f64,
    pub y_lo: i32,
    pub y_hi: i32,
}

pub const CARVERS: &[CarverConfig] = &[
    CarverConfig { kind: "cave", probability: 0.15, y_lo: -56, y_hi: 180 },
    CarverConfig { kind: "cave_extra_underground", probability: 0.07, y_lo: -56, y_hi: 47 },
    CarverConfig { kind: "canyon", probability: 0.01, y_lo: 10, y_hi: 67 },
];

/// Vanilla `setLargeFeatureSeed`: per-origin-chunk carver
/// stream. `index` is the carver's ordinal in the biome's
/// carver list; each index uses seed+index across the 17x17
/// origin neighbourhood. Direct Horizon call
/// (`horizon_world::worldgen::carver::large_feature_random`);
/// Bedrock adaptation is only the seed+index fold. Returns
/// Horizon's own stream type; every consumer here is
/// `RandomSource`-generic, so no wrapper is needed.
///
/// # Panics
/// `index` is a carver ordinal (0-based position in the
/// biome's carver list, as `generate_carving_mask`
/// enumerates it); a negative index is a caller bug and
/// panics instead of silently seeding a stream no
/// vanilla ordinal produces.
pub fn large_feature_random(
    world_seed: i64,
    chunk_x: i32,
    chunk_z: i32,
    index: i64,
) -> LegacyRandom {
    assert!(
        index >= 0,
        "large_feature_random index must be a carver ordinal >= 0, got {index}"
    );
    horizon_world::worldgen::carver::large_feature_random(
        world_seed.wrapping_add(index),
        ChunkPos::new(chunk_x, chunk_z),
    )
}

/// Full vanilla cave-carver config (datapack
/// `worldgen/carver/cave` and `cave_extra_underground`; only
/// probability/y/count differ).
#[derive(Clone, Copy, Debug)]
pub struct CaveCarverConfig {
    pub kind: &'static str,
    pub probability: f32,
    pub y_lo: i32,
    pub y_hi: i32,
    pub count_max: i32,
    pub weird_thickness_bias: bool,
    pub start_vertical_radius: (f32, f32),
}
pub const CAVE_CARVER: CaveCarverConfig = CaveCarverConfig {
    kind: "cave", probability: 0.15, y_lo: -56, y_hi: 180,
    count_max: 14, weird_thickness_bias: true,
    start_vertical_radius: (1.0, 1.0),
};
pub const CAVE_EXTRA_CARVER: CaveCarverConfig = CaveCarverConfig {
    kind: "cave_extra_underground", probability: 0.07,
    y_lo: -56, y_hi: 47, count_max: 14,
    weird_thickness_bias: true,
    start_vertical_radius: (0.5, 1.0),
};
/// Vanilla canyon config (datapack `worldgen/carver/canyon`).
#[derive(Clone, Copy, Debug)]
pub struct CanyonCarverConfig {
    pub probability: f32,
    pub y_lo: i32,
    pub y_hi: i32,
    pub vertical_rotation: (f32, f32),
    pub distance_factor: (f32, f32),
    pub thickness: (f32, f32, f32),
    pub width_smoothness: i32,
    pub horizontal_radius_factor: (f32, f32),
    pub vertical_radius_default_factor: f32,
    pub vertical_radius_center_factor: f32,
    pub y_scale: f32,
}
pub const CANYON_CARVER: CanyonCarverConfig = CanyonCarverConfig {
    probability: 0.01, y_lo: 10, y_hi: 67,
    vertical_rotation: (-0.125, 0.125),
    distance_factor: (0.75, 1.0),
    thickness: (0.0, 6.0, 2.0),
    width_smoothness: 3,
    horizontal_radius_factor: (0.75, 1.0),
    vertical_radius_default_factor: 1.0,
    vertical_radius_center_factor: 0.0,
    y_scale: 3.0,
};

/// Bedrock overworld generation context for Horizon providers
/// and carvers.
pub fn bedrock_carver_context() -> WorldGenerationContext {
    WorldGenerationContext::new(MIN_Y, HEIGHT, SEA_LEVEL)
}

fn height_uniform_provider(min: i32, max: i32) -> HeightProvider {
    HeightProvider::Uniform {
        min: VerticalAnchor::Absolute(min),
        max: VerticalAnchor::Absolute(max),
    }
}

fn float_uniform(min: f32, max: f32) -> FloatProvider {
    FloatProvider::Uniform { min, max }
}

/// Caller-contract checks mirroring the vendored
/// `CaveCarver::from_json` / `CanyonCarver::from_json`
/// rejections (carver.rs / carver/canyon.rs): a config
/// Horizon would refuse to decode must not become a
/// carver here that silently never starts (NaN
/// probability: `next_float() <= NaN` is always false),
/// always starts (probability > 1), or samples an
/// inverted/non-finite provider. Panics name the field;
/// every vanilla config above passes unchanged.
fn assert_probability(who: &str, probability: f32) {
    assert!(
        (0.0..=1.0).contains(&probability)
            && !probability.is_sign_negative(),
        "{who} carver probability must be in 0.0..=1.0, got {probability}"
    );
}

fn assert_y_range(who: &str, y_lo: i32, y_hi: i32) {
    assert!(
        y_lo <= y_hi,
        "{who} carver y range inverted: {y_lo}..={y_hi}"
    );
    // The y provider is built from absolute anchors, and
    // Horizon's anchor codec (`VerticalAnchor::from_json`)
    // only decodes `-2032..=2031`: a config outside that
    // is a shape the decoder rejects, so the builder must
    // refuse it too instead of minting a carver no datapack
    // could express (and whose start y can sit arbitrarily
    // far outside the generation height it carves into).
    assert!(
        (VerticalAnchor::CODEC_MIN..=VerticalAnchor::CODEC_MAX)
            .contains(&y_lo)
            && (VerticalAnchor::CODEC_MIN
                ..=VerticalAnchor::CODEC_MAX)
                .contains(&y_hi),
        "{who} carver y range {y_lo}..={y_hi} outside          vertical-anchor codec range {}..={}",
        VerticalAnchor::CODEC_MIN,
        VerticalAnchor::CODEC_MAX
    );
}

fn assert_float_range(who: &str, field: &str, range: (f32, f32)) {
    assert!(
        range.0.is_finite()
            && range.1.is_finite()
            && range.0 <= range.1,
        "{who} carver {field} must be a finite ordered range, got {range:?}"
    );
}

/// Horizon's own cave carver built from a vanilla config here.
/// Provider shapes mirror the datapack: count
/// very_biased_to_bottom 0..=count_max, thickness trapezoid
/// 0..3 plateau 1, room multiplier uniform 0.1..0.9,
/// horizontal 0.7..1.4, vertical 0.8..1.3, floor -1..-0.4; a
/// degenerate start-vertical range becomes a constant
/// provider (no draw), matching vanilla.
///
/// # Panics
/// On a config Horizon's decoder would reject (see
/// `assert_probability`): probability outside 0..=1,
/// inverted y range or y anchors outside the
/// vertical-anchor codec range `-2032..=2031`,
/// negative `count_max`, blank or
/// whitespace-padded `kind`,
/// or a non-finite/inverted/negative start-vertical
/// radius range.
pub fn horizon_cave_carver(cfg: &CaveCarverConfig) -> CaveCarver {
    assert!(
        !cfg.kind.is_empty()
            && cfg
                .kind
                .bytes()
                .all(|b| b.is_ascii_lowercase()
                    || b.is_ascii_digit()
                    || b == b'_'),
        "cave carver kind must be a bare id, got {:?}",
        cfg.kind
    );
    assert_probability(cfg.kind, cfg.probability);
    assert_y_range(cfg.kind, cfg.y_lo, cfg.y_hi);
    assert!(
        cfg.count_max >= 0,
        "{} carver count_max must be >= 0, got {}",
        cfg.kind, cfg.count_max
    );
    assert_float_range(
        cfg.kind,
        "start_vertical_radius",
        cfg.start_vertical_radius,
    );
    assert!(
        cfg.start_vertical_radius.0 >= 0.0,
        "{} carver start_vertical_radius must be >= 0, got {:?}",
        cfg.kind, cfg.start_vertical_radius
    );
    let start_vertical = if cfg.start_vertical_radius.0
        == cfg.start_vertical_radius.1
    {
        FloatProvider::Constant(cfg.start_vertical_radius.0)
    } else {
        float_uniform(
            cfg.start_vertical_radius.0,
            cfg.start_vertical_radius.1,
        )
    };
    CaveCarver {
        probability: cfg.probability,
        y: height_uniform_provider(cfg.y_lo, cfg.y_hi),
        count: IntProvider::VeryBiasedToBottom {
            min: 0,
            max: cfg.count_max,
        },
        thickness: FloatProvider::Trapezoid {
            min: 0.0,
            max: 3.0,
            plateau: 1.0,
        },
        weird_thickness_bias: cfg.weird_thickness_bias,
        room_vertical_radius_multiplier: float_uniform(0.1, 0.9),
        horizontal_radius_multiplier: float_uniform(0.7, 1.4),
        vertical_radius_multiplier: float_uniform(0.8, 1.3),
        start_vertical_radius_multiplier: start_vertical,
        floor_level: float_uniform(-1.0, -0.4),
    }
}

/// Horizon's own canyon carver built from the vanilla config
/// here (y_scale is a constant provider, so no draw).
///
/// # Panics
/// On a config Horizon's decoder would reject:
/// probability outside 0..=1, inverted y range or y
/// anchors outside the vertical-anchor codec range
/// `-2032..=2031`, `width_smoothness < 1`
/// (vendored `int_range` floor;
/// the carve draws `next_int_bound(width_smoothness)`),
/// non-finite/inverted provider ranges, negative
/// thickness/distance/horizontal factors, a trapezoid
/// plateau outside `0..=max-min`, or non-finite/negative
/// radius factors and `y_scale`.
pub fn horizon_canyon_carver(cfg: &CanyonCarverConfig) -> CanyonCarver {
    assert_probability("canyon", cfg.probability);
    assert_y_range("canyon", cfg.y_lo, cfg.y_hi);
    assert!(
        cfg.width_smoothness >= 1,
        "canyon carver width_smoothness must be >= 1, got {}",
        cfg.width_smoothness
    );
    assert_float_range(
        "canyon",
        "vertical_rotation",
        cfg.vertical_rotation,
    );
    assert_float_range(
        "canyon",
        "distance_factor",
        cfg.distance_factor,
    );
    assert_float_range(
        "canyon",
        "horizontal_radius_factor",
        cfg.horizontal_radius_factor,
    );
    let (t_min, t_max, t_plateau) = cfg.thickness;
    assert!(
        t_min.is_finite()
            && t_max.is_finite()
            && t_plateau.is_finite()
            && t_min >= 0.0
            && t_min <= t_max
            && (0.0..=t_max - t_min).contains(&t_plateau),
        "canyon carver thickness must be finite with 0 <= min <= max \
         and plateau in 0..=max-min, got {:?}",
        cfg.thickness
    );
    assert!(
        cfg.distance_factor.0 >= 0.0
            && cfg.horizontal_radius_factor.0 >= 0.0,
        "canyon carver distance/horizontal factors must be >= 0, \
         got {:?} / {:?}",
        cfg.distance_factor, cfg.horizontal_radius_factor
    );
    for (field, value) in [
        (
            "vertical_radius_default_factor",
            cfg.vertical_radius_default_factor,
        ),
        (
            "vertical_radius_center_factor",
            cfg.vertical_radius_center_factor,
        ),
        ("y_scale", cfg.y_scale),
    ] {
        assert!(
            value.is_finite() && value >= 0.0,
            "canyon carver {field} must be finite and >= 0, got {value}"
        );
    }
    CanyonCarver {
        probability: cfg.probability,
        y: height_uniform_provider(cfg.y_lo, cfg.y_hi),
        vertical_rotation: float_uniform(
            cfg.vertical_rotation.0,
            cfg.vertical_rotation.1,
        ),
        shape: CanyonShape {
            distance_factor: float_uniform(
                cfg.distance_factor.0,
                cfg.distance_factor.1,
            ),
            thickness: FloatProvider::Trapezoid {
                min: cfg.thickness.0,
                max: cfg.thickness.1,
                plateau: cfg.thickness.2,
            },
            width_smoothness: cfg.width_smoothness,
            horizontal_radius_factor: float_uniform(
                cfg.horizontal_radius_factor.0,
                cfg.horizontal_radius_factor.1,
            ),
            vertical_radius_default_factor:
                cfg.vertical_radius_default_factor,
            vertical_radius_center_factor:
                cfg.vertical_radius_center_factor,
            y_scale: FloatProvider::Constant(cfg.y_scale),
        },
    }
}

/// The vanilla overworld carver trio as Horizon
/// `WorldCarver`s, in datapack ordinal order (cave,
/// cave_extra_underground, canyon) for
/// `generate_carving_mask` seed+index streams. Built
/// once and shared: the production caller
/// (`horizon_carving_mask`, per chunk) previously
/// rebuilt all three carvers and their providers on
/// every chunk. Carvers are immutable behind `Arc`
/// (no interior mutability in the vendored types), so
/// sharing them changes no output or RNG draw.
pub fn horizon_world_carvers() -> Vec<Arc<WorldCarver>> {
    static TRIO: OnceLock<Vec<Arc<WorldCarver>>> =
        OnceLock::new();
    TRIO.get_or_init(|| {
        vec![
            Arc::new(WorldCarver::Cave(
                horizon_cave_carver(&CAVE_CARVER),
            )),
            Arc::new(WorldCarver::Cave(
                horizon_cave_carver(&CAVE_EXTRA_CARVER),
            )),
            Arc::new(WorldCarver::Canyon(
                horizon_canyon_carver(&CANYON_CARVER),
            )),
        ]
    })
    .clone()
}

/// One vanilla overworld carver by datapack kind, with
/// or without the `minecraft:` prefix (`cave`,
/// `cave_extra_underground`, `canyon`). `None` for any
/// other id — a biome listing an unknown/custom carver
/// must fail loudly at the caller, never silently carve
/// with a substitute. Returns the shared cached carver
/// (same `Arc` as the trio entry, so a biome list built
/// from kinds and the live trio can never drift apart);
/// still prebuild per-biome lists once (see
/// `horizon_world_carvers_for_kinds`), do not rebuild
/// per origin chunk.
pub fn horizon_carver_for_kind(
    kind: &str,
) -> Option<Arc<WorldCarver>> {
    let index = match kind
        .strip_prefix("minecraft:")
        .unwrap_or(kind)
    {
        "cave" => 0,
        "cave_extra_underground" => 1,
        "canyon" => 2,
        _ => return None,
    };
    Some(horizon_world_carvers()[index].clone())
}

/// One biome's ordered carver list from its datapack
/// ids, order and repeats preserved (each position is
/// the ordinal whose seed+index stream Horizon uses, so
/// reordering or deduplicating would change output).
/// `None` if any id is unknown. An empty list is valid:
/// that biome carves nothing.
pub fn horizon_world_carvers_for_kinds(
    kinds: &[&str],
) -> Option<Vec<Arc<WorldCarver>>> {
    kinds
        .iter()
        .map(|kind| horizon_carver_for_kind(kind))
        .collect()
}

/// Vanilla per-biome carver lists, transcribed
/// 2026-12-18 from the local vanilla bundle
/// (`worldgen-bundle/biomes.json`, fetch-at-install data,
/// not redistributed; only the biome/carver ids are
/// transcribed here). All 56 overworld biomes list the
/// same trio in the same ordinal order, so production's
/// trio-at-every-origin mask is already the vanilla
/// overworld selection — no per-origin swap changes
/// overworld output. The 5 nether biomes list only
/// `minecraft:nether_cave` (a bare id in the datapack,
/// normalised to a one-element list here) and the 6 end
/// biomes list none. `nether_cave` is NOT buildable via
/// `horizon_carver_for_kind` yet: its datapack providers
/// (constant floor/multipliers, thickness trapezoid
/// 0..6 plateau 2, count 0..=9, y absolute 0..below_top 1)
/// do not fit `CaveCarverConfig`'s overworld provider
/// shapes and it needs the nether generation context,
/// so it stays an integrator/dimension-lane item rather
/// than a fabricated overworld-shaped substitute.
pub const OVERWORLD_CARVER_BIOMES: &[&str] = &[
    "badlands", "bamboo_jungle", "beach", "birch_forest",
    "cherry_grove", "cold_ocean", "dappled_forest",
    "dark_forest", "deep_cold_ocean", "deep_dark",
    "deep_frozen_ocean", "deep_lukewarm_ocean",
    "deep_ocean", "desert", "dripstone_caves",
    "eroded_badlands", "flower_forest", "forest",
    "frozen_ocean", "frozen_peaks", "frozen_river",
    "grove", "ice_spikes", "jagged_peaks", "jungle",
    "lukewarm_ocean", "lush_caves", "mangrove_swamp",
    "meadow", "mushroom_fields", "ocean",
    "old_growth_birch_forest", "old_growth_pine_taiga",
    "old_growth_spruce_taiga", "pale_garden", "plains",
    "river", "savanna", "savanna_plateau", "snowy_beach",
    "snowy_plains", "snowy_slopes", "snowy_taiga",
    "sparse_jungle", "stony_peaks", "stony_shore",
    "sulfur_caves", "sunflower_plains", "swamp", "taiga",
    "warm_ocean", "windswept_forest",
    "windswept_gravelly_hills", "windswept_hills",
    "windswept_savanna", "wooded_badlands",
];
/// Nether biomes: datapack carvers = `minecraft:nether_cave`.
pub const NETHER_CARVER_BIOMES: &[&str] = &[
    "basalt_deltas", "crimson_forest", "nether_wastes",
    "soul_sand_valley", "warped_forest",
];
/// End biomes: datapack carvers = empty list.
pub const END_CARVER_BIOMES: &[&str] = &[
    "end_barrens", "end_highlands", "end_midlands",
    "small_end_islands", "the_end", "the_void",
];

const OVERWORLD_BIOME_CARVERS: &[&str] = &[
    "minecraft:cave",
    "minecraft:cave_extra_underground",
    "minecraft:canyon",
];
const NETHER_BIOME_CARVERS: &[&str] = &["minecraft:nether_cave"];

/// One vanilla biome's ordered datapack carver ids, with
/// or without the `minecraft:` prefix on the biome id.
/// `None` for any other biome (custom/unknown ids must
/// fail loudly at the caller, never silently inherit the
/// overworld trio); `Some(&[])` for end biomes, which
/// carve nothing. Feed the result to
/// `horizon_world_carvers_for_kinds` (overworld/end
/// resolve today; nether returns `None` there until the
/// `nether_cave` config lands, see above).
pub fn biome_carver_kinds(
    biome: &str,
) -> Option<&'static [&'static str]> {
    let bare = biome.strip_prefix("minecraft:").unwrap_or(biome);
    if bare.contains(':') {
        return None;
    }
    if OVERWORLD_CARVER_BIOMES.contains(&bare) {
        Some(OVERWORLD_BIOME_CARVERS)
    } else if NETHER_CARVER_BIOMES.contains(&bare) {
        Some(NETHER_BIOME_CARVERS)
    } else if END_CARVER_BIOMES.contains(&bare) {
        Some(&[])
    } else {
        None
    }
}

/// Carve one origin chunk into `target` with Horizon's
/// carver: rolls `is_start_chunk` on `rng` (the caller
/// supplies the large-feature stream, e.g.
/// `large_feature_random`), and on a start calls Horizon's
/// `carve` directly. Returns the mask (empty when the start
/// roll fails), bounded like Horizon's non-upgrading
/// generation mask: y in -63..=312. Generic over the stream
/// so the features.rs `LegacyRandom` wrapper and the vendored
/// stream both pass unchanged.
pub fn horizon_carve_origin<R: RandomSource>(
    carver: &WorldCarver,
    rng: &mut R,
    target: (i32, i32),
    origin: (i32, i32),
) -> Result<CarvingMask, CarverError<CarvingMaskError>> {
    let mut mask = CarvingMask::new(MIN_Y + 1, MIN_Y + HEIGHT - 1 - 7)
        .expect("overworld mask bounds are valid");
    if carver.is_start_chunk(rng) {
        carver.carve(
            bedrock_carver_context(),
            rng,
            ChunkPos::new(target.0, target.1),
            ChunkPos::new(origin.0, origin.1),
            &mut mask,
        )?;
    }
    Ok(mask)
}

/// Full vanilla carving mask for one target chunk, direct
/// Horizon `generate_carving_mask` over the 17x17 origin
/// neighbourhood with the overworld trio at every origin.
/// That is the vanilla selection for every overworld
/// biome (`biome_carver_kinds`: all 56 list this trio in
/// this order); probabilities/ordinals are vanilla.
pub fn horizon_carving_mask(
    world_seed: i64,
    target: (i32, i32),
) -> Result<CarvingMask, MaskGenerationError<std::convert::Infallible>> {
    let carvers = horizon_world_carvers();
    horizon_carving_mask_for_origins(world_seed, target, |_origin| {
        Ok::<_, std::convert::Infallible>(carvers.as_slice())
    })
}

/// Biome-selected carving mask for one target chunk:
/// direct Horizon `generate_carving_mask` over the
/// 17x17 origin neighbourhood (dx outer, dz inner, both
/// -8..=8), where `select` returns each origin chunk's
/// ordered carver list — in vanilla, the carvers of the
/// biome at that origin (quart Y=0), prebuilt per biome
/// via `horizon_world_carvers_for_kinds`. Ordinal
/// seed+index streams and repeated entries behave
/// exactly as Horizon; an empty slice carves nothing
/// from that origin; a `select` error aborts with
/// `MaskGenerationError::Source` and no partial mask.
/// Bedrock adaptation is only the overworld context and
/// the `(x, z)` origin shape. Caller-ready, NOT live:
/// production still calls `horizon_carving_mask` (trio
/// at every origin) until worldgen supplies its biome
/// resolver here.
pub fn horizon_carving_mask_for_origins<'a, E>(
    world_seed: i64,
    target: (i32, i32),
    mut select: impl FnMut(
        (i32, i32),
    ) -> Result<&'a [Arc<WorldCarver>], E>,
) -> Result<CarvingMask, MaskGenerationError<E>> {
    horizon_world::worldgen::carver::generate_carving_mask(
        world_seed,
        ChunkPos::new(target.0, target.1),
        bedrock_carver_context(),
        false,
        |origin| select((origin.x, origin.z)),
    )
}

/// Expand a carving mask to Bedrock world cells in `target`
/// (mask columns are chunk-local x/z with inclusive y runs).
/// Order is Horizon's packed column order; cells are unique.
///
/// # Panics
/// If `target` is so far from origin that a world
/// coordinate leaves `i32` (`|chunk| > i32::MAX / 16`):
/// checked arithmetic panics identically in debug and
/// release instead of wrapping to the opposite side of
/// the world in release. Real chunk coordinates are
/// nowhere near this; it is a caller-bug guard.
pub fn carving_mask_cells(
    mask: &CarvingMask,
    target: (i32, i32),
) -> Vec<(i32, i32, i32)> {
    let base = (
        target.0.checked_mul(16).expect(
            "carving_mask_cells target chunk x out of i32 world range",
        ),
        target.1.checked_mul(16).expect(
            "carving_mask_cells target chunk z out of i32 world range",
        ),
    );
    let mut cells =
        Vec::with_capacity(carving_mask_cell_count(mask));
    for column in mask.columns() {
        let x = base.0.checked_add(column.x).expect(
            "carving_mask_cells cell x out of i32 world range",
        );
        let z = base.1.checked_add(column.z).expect(
            "carving_mask_cells cell z out of i32 world range",
        );
        for y in column.min_y..=column.max_y {
            cells.push((x, y, z));
        }
    }
    cells
}

/// Carved-cell count of a mask without expanding it.
/// The mask owns the count (`CarvingMask::cell_count`, a
/// popcount of its visible packed words); this wrapper
/// keeps the Bedrock-side name its callers use, with no
/// second traversal of the mask's columns here.
pub fn carving_mask_cell_count(mask: &CarvingMask) -> usize {
    mask.cell_count()
}

/// One spawner configuration Horizon requested: the mob
/// `MonsterRoomFeature::place` drew (vendored cave.rs:378,
/// skeleton/zombie/zombie/spider) for the spawner block it
/// had just written and re-read at `pos` (cave.rs:376-379).
/// The caller stamps it as the spawner block entity's mob;
/// nothing here rolls or spawns anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpawnerAssignment {
    pub pos: (i32, i32, i32),
    /// Namespaced entity id, verbatim from Horizon
    /// (e.g. `minecraft:zombie`).
    pub entity: String,
}

/// One loot-table assignment Horizon requested for a
/// container it had just placed (monster room:
/// `minecraft:chests/simple_dungeon`, vendored
/// cave.rs:369). `seed` is the `random.next_long()` the
/// vendored worlds draw when the container is present
/// (`RandomizableContainer.setBlockEntityLootTable`);
/// the caller stores table+seed on the chest block
/// entity and the existing loot roll path does the rest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LootAssignment {
    pub pos: (i32, i32, i32),
    pub table: String,
    pub seed: i64,
}

/// Every block-entity side effect a cave feature
/// requested during one placement, in first-request
/// order. Empty for lake/geode (they request neither
/// hook). At most one assignment per position per kind:
/// a repeated request at the same position replaces
/// the earlier one in place (last-wins, the semantics
/// of writing the block entity twice), so stamping
/// this set in order and stamping it as a map agree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CaveSideEffects {
    pub spawners: Vec<SpawnerAssignment>,
    pub loot: Vec<LootAssignment>,
}

impl CaveSideEffects {
    pub fn is_empty(&self) -> bool {
        self.spawners.is_empty() && self.loot.is_empty()
    }

    /// The recorded spawner assignment at `pos`, if any.
    /// Drain-side override lookup: a position present
    /// here must stamp this exact mob instead of any
    /// scan/structure default for the same cell.
    pub fn spawner_at(
        &self,
        pos: (i32, i32, i32),
    ) -> Option<&SpawnerAssignment> {
        self.spawners.iter().find(|a| a.pos == pos)
    }

    /// The recorded loot assignment at `pos`, if any
    /// (exact table+seed; see `spawner_at`).
    pub fn loot_at(
        &self,
        pos: (i32, i32, i32),
    ) -> Option<&LootAssignment> {
        self.loot.iter().find(|a| a.pos == pos)
    }
}

/// A recorded spawner/loot id must be exactly the
/// namespaced resource location Horizon passes
/// (`minecraft:zombie`,
/// `minecraft:chests/simple_dungeon`): one `:`, namespace
/// `[a-z0-9_.-]+`, path `[a-z0-9_./-]+` with no empty,
/// `.` or `..` segment — Java `ResourceLocation`'s
/// grammar. Anything else (bare `zombie`, `minecraft:`,
/// uppercase, control/non-ASCII whitespace, a second
/// `:`) is a caller bug and recording it verbatim would
/// stamp a phantom assignment no registry resolves.
fn valid_recorded_id(id: &str) -> bool {
    // Charset/namespace rules are `Identifier`'s alone (including the
    // lone `..` namespace refusal); only the segment constraint is local.
    horizon_core::identifier::Identifier::parse_namespaced(id).is_some_and(|parsed| {
        parsed
            .path()
            .split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
    })
}

/// Recording adapter over any Horizon placement world:
/// delegates every `FeatureWorld`/`PlacementContext`
/// query and write to `inner` unchanged, except the two
/// block-entity hooks `HorizonVegWorld` leaves at
/// their trait defaults (module header: spawner silently
/// dropped, loot `Err(Unavailable)` aborting the whole
/// dungeon). Those two are recorded into
/// [`CaveSideEffects`] and answered `Ok(())`, and are NOT
/// forwarded — an inner world that also applied them
/// would double-apply once the caller stamps the
/// recorded assignments.
///
/// Loot seed semantics match the vendored worlds
/// (`level/feature_world.rs:208`,
/// `generator_decoration.rs:1277`): exactly one
/// `next_long` drawn from the feature stream. The
/// vendored check "only when a randomizable container is
/// actually there" is the feature's own guarantee on
/// this route: `MonsterRoomFeature` calls the hook only
/// after writing the chest into a cell it verified was
/// air (cave.rs:358-370), so the container is there and
/// the draw must happen to keep the stream in vanilla
/// lockstep (the spawner mob draw follows it).
/// `configure_spawner` likewise is only called after the
/// feature re-read its spawner block at the origin
/// (cave.rs:377-379). A hypothetical caller invoking
/// either hook without the block present would record a
/// phantom assignment where vendored code no-ops; the
/// cave trio never does.
pub struct CaveSideEffectWorld<W> {
    inner: W,
    effects: CaveSideEffects,
}

impl<W> CaveSideEffectWorld<W> {
    pub fn new(inner: W) -> Self {
        Self {
            inner,
            effects: CaveSideEffects::default(),
        }
    }

    pub fn inner(&self) -> &W {
        &self.inner
    }

    /// Mutable access to the inner world for reading
    /// back its recorded writes. Calling the inner
    /// world's own `configure_spawner` /
    /// `set_block_entity_loot_table` through this
    /// bypasses recording (and, for a `HorizonVegWorld`,
    /// reinstates the drop/error defaults) — features
    /// must always be placed through the wrapper itself.
    pub fn inner_mut(&mut self) -> &mut W {
        &mut self.inner
    }

    /// Assignments recorded so far (also mid-placement).
    /// After a placement that returned `Err` through
    /// `place_with_cave_side_effects`, that placement's
    /// assignments have been rolled back; what remains
    /// is only what earlier successful placements (or
    /// direct hook calls) recorded and nobody took yet.
    pub fn effects(&self) -> &CaveSideEffects {
        &self.effects
    }

    /// Drain the recorded assignments, leaving the world
    /// reusable for the next placement. A caller that
    /// wraps one world for several features MUST take
    /// (or `into_parts`) after each placement it stamps:
    /// effects accumulate otherwise, and stamping the
    /// accumulated set again would re-apply earlier
    /// spawner/loot assignments.
    pub fn take_effects(&mut self) -> CaveSideEffects {
        std::mem::take(&mut self.effects)
    }

    /// Unwrap after placement: the inner world (whose
    /// recorded writes the caller stamps) plus every
    /// side effect Horizon requested through it.
    pub fn into_parts(self) -> (W, CaveSideEffects) {
        (self.inner, self.effects)
    }
}

impl<W: horizon_world::worldgen::feature::FeatureWorld>
    horizon_world::worldgen::feature::FeatureWorld
    for CaveSideEffectWorld<W>
{
    type Error = W::Error;

    fn block(
        &mut self,
        position: [i32; 3],
    ) -> Result<horizon_world::registry::BlockStateId, Self::Error>
    {
        self.inner.block(position)
    }

    fn scan_column(
        &mut self,
        position: [i32; 3],
        step: i32,
        limit: i32,
        keep: impl FnMut(horizon_world::registry::BlockStateId) -> bool,
    ) -> Result<i32, Self::Error> {
        self.inner.scan_column(position, step, limit, keep)
    }

    fn set_block(
        &mut self,
        position: [i32; 3],
        state: horizon_world::registry::BlockStateId,
        flags: i32,
    ) -> Result<bool, Self::Error> {
        self.inner.set_block(position, state, flags)
    }
}

impl<W: horizon_world::worldgen::placement::PlacementContext>
    horizon_world::worldgen::placement::PlacementContext
    for CaveSideEffectWorld<W>
{
    // The two hooks this adapter exists for: record,
    // never drop, never error, never forward.
    fn configure_spawner(
        &mut self,
        position: [i32; 3],
        entity: &str,
    ) -> Result<
        (),
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        // An empty/blank or whitespace-bearing id can
        // only be a caller bug (Horizon passes a
        // namespaced mob id); recording it verbatim would
        // stamp a phantom spawner mob later.
        if !valid_recorded_id(entity) {
            return Err(
                horizon_world::worldgen::placement::PlacementQueryError::Failed(
                    "configure_spawner entity id must be a bare namespaced id"
                        .to_string(),
                ),
            );
        }
        let assignment = SpawnerAssignment {
            pos: (position[0], position[1], position[2]),
            entity: entity.to_string(),
        };
        match self
            .effects
            .spawners
            .iter_mut()
            .find(|a| a.pos == assignment.pos)
        {
            Some(existing) => *existing = assignment,
            None => self.effects.spawners.push(assignment),
        }
        Ok(())
    }

    fn set_block_entity_loot_table(
        &mut self,
        position: [i32; 3],
        table: &str,
        random: &mut impl RandomSource,
    ) -> Result<
        (),
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        // Reject before the seed draw: an invalid table
        // id is a caller bug, and drawing would shift
        // the feature stream for a placement that is
        // about to error out anyway.
        if !valid_recorded_id(table) {
            return Err(
                horizon_world::worldgen::placement::PlacementQueryError::Failed(
                    "set_block_entity_loot_table table id must be a bare namespaced id"
                        .to_string(),
                ),
            );
        }
        let seed = random.next_long();
        let assignment = LootAssignment {
            pos: (position[0], position[1], position[2]),
            table: table.to_string(),
            seed,
        };
        match self
            .effects
            .loot
            .iter_mut()
            .find(|a| a.pos == assignment.pos)
        {
            Some(existing) => *existing = assignment,
            None => self.effects.loot.push(assignment),
        }
        Ok(())
    }

    // Everything below delegates to `inner` verbatim, so
    // wrapping a world changes no query answer, write, or
    // RNG draw other than the two hooks above. (Trait
    // defaults that compose other methods —
    // `section_block`, `set_chunk_block`,
    // `inside/outside_build_height`, `predicate_generation`
    // — are delegated too, not recomposed, in case the
    // inner world overrides them.)
    fn update_shape_at_face(
        &mut self,
        position: [i32; 3],
        direction: horizon_core::geometry::Direction,
        flags: i32,
    ) -> Result<
        (),
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner
            .update_shape_at_face(position, direction, flags)
    }

    fn update_from_neighbour_shapes(
        &mut self,
        position: [i32; 3],
        flags: i32,
    ) -> Result<
        (),
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner
            .update_from_neighbour_shapes(position, flags)
    }

    fn ensure_can_write(
        &mut self,
        position: [i32; 3],
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.ensure_can_write(position)
    }

    fn section_block(
        &mut self,
        position: [i32; 3],
    ) -> Result<
        Option<horizon_world::registry::BlockStateId>,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.section_block(position)
    }

    fn set_section_block(
        &mut self,
        position: [i32; 3],
        state: horizon_world::registry::BlockStateId,
    ) -> Result<
        (),
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.set_section_block(position, state)
    }

    fn set_chunk_block(
        &mut self,
        position: [i32; 3],
        state: horizon_world::registry::BlockStateId,
    ) -> Result<
        (),
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.set_chunk_block(position, state)
    }

    fn collision_full_block(
        &mut self,
        state: horizon_world::registry::BlockStateId,
        position: [i32; 3],
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.collision_full_block(state, position)
    }

    fn spawn_end_crystal(
        &mut self,
        position: [f64; 3],
        yaw: f32,
        beam_target: Option<[i32; 3]>,
        invulnerable: bool,
    ) -> Result<
        (),
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.spawn_end_crystal(
            position,
            yaw,
            beam_target,
            invulnerable,
        )
    }

    fn world_seed(
        &mut self,
    ) -> Result<
        i64,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.world_seed()
    }

    fn store_beehive_occupants(
        &mut self,
        position: [i32; 3],
        ticks_in_hive: &[i32],
    ) -> Result<
        (),
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner
            .store_beehive_occupants(position, ticks_in_hive)
    }

    fn state_collision_empty(
        &mut self,
        state: horizon_world::registry::BlockStateId,
        position: [i32; 3],
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.state_collision_empty(state, position)
    }

    fn configure_end_gateway(
        &mut self,
        position: [i32; 3],
        exit: [i32; 3],
        exact: bool,
    ) -> Result<
        (),
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner
            .configure_end_gateway(position, exit, exact)
    }

    fn biome_should_freeze(
        &mut self,
        biome: horizon_world::worldgen::biome::BiomeId,
        position: [i32; 3],
        require_edge: bool,
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner
            .biome_should_freeze(biome, position, require_edge)
    }

    fn biome_should_snow(
        &mut self,
        biome: horizon_world::worldgen::biome::BiomeId,
        position: [i32; 3],
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.biome_should_snow(biome, position)
    }

    fn block_brightness(
        &mut self,
        position: [i32; 3],
    ) -> Result<
        i32,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.block_brightness(position)
    }

    fn fluid_state(
        &mut self,
        position: [i32; 3],
    ) -> Result<
        horizon_world::fluid::FluidState,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.fluid_state(position)
    }

    fn destroy_block_without_entity(
        &mut self,
        position: [i32; 3],
        drop_resources: bool,
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner
            .destroy_block_without_entity(position, drop_resources)
    }

    fn sea_level(
        &mut self,
    ) -> Result<
        i32,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.sea_level()
    }

    fn schedule_fluid_tick(
        &mut self,
        position: [i32; 3],
        fluid: horizon_world::fluid::FluidKind,
        delay: i32,
    ) -> Result<
        (),
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner
            .schedule_fluid_tick(position, fluid, delay)
    }

    fn mark_postprocessing(
        &mut self,
        position: [i32; 3],
    ) -> Result<
        (),
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.mark_postprocessing(position)
    }

    fn water_at(
        &mut self,
        position: [i32; 3],
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.water_at(position)
    }

    fn can_occlude(
        &mut self,
        state: horizon_world::registry::BlockStateId,
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.can_occlude(state)
    }

    fn attachment_at(
        &mut self,
        position: [i32; 3],
        direction: horizon_core::geometry::Direction,
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.attachment_at(position, direction)
    }

    fn next_world_boolean(
        &mut self,
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.next_world_boolean()
    }

    fn next_world_float(
        &mut self,
    ) -> Result<
        f32,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.next_world_float()
    }

    fn next_world_int(
        &mut self,
        bound: i32,
    ) -> Result<
        i32,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.next_world_int(bound)
    }

    fn schedule_block_tick(
        &mut self,
        position: [i32; 3],
        block: horizon_world::registry::BlockStateId,
        delay: i32,
    ) -> Result<
        (),
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner
            .schedule_block_tick(position, block, delay)
    }

    fn block_survives(
        &mut self,
        state: horizon_world::registry::BlockStateId,
        position: [i32; 3],
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.block_survives(state, position)
    }

    fn state_face_sturdy(
        &mut self,
        state: horizon_world::registry::BlockStateId,
        position: [i32; 3],
        direction: horizon_core::geometry::Direction,
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner
            .state_face_sturdy(state, position, direction)
    }

    fn face_sturdy(
        &mut self,
        position: [i32; 3],
        direction: horizon_core::geometry::Direction,
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.face_sturdy(position, direction)
    }

    fn center_sturdy(
        &mut self,
        position: [i32; 3],
        direction: horizon_core::geometry::Direction,
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.center_sturdy(position, direction)
    }

    fn unobstructed_block(
        &mut self,
        position: [i32; 3],
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.unobstructed_block(position)
    }

    fn noise_biome_is(
        &mut self,
        quart: [i32; 3],
        id: &str,
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.noise_biome_is(quart, id)
    }

    fn biome_identity(
        &mut self,
        position: [i32; 3],
    ) -> Result<
        horizon_world::worldgen::biome::BiomeId,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.biome_identity(position)
    }

    fn top_feature(
        &self,
    ) -> Option<
        horizon_world::worldgen::feature_sort::FeatureIdentity,
    > {
        self.inner.top_feature()
    }

    fn biome_allows_feature(
        &mut self,
        position: [i32; 3],
        feature: horizon_world::worldgen::feature_sort::FeatureIdentity,
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.biome_allows_feature(position, feature)
    }

    fn block_state(
        &mut self,
        position: [i32; 3],
    ) -> Result<
        horizon_world::registry::BlockStateId,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.block_state(position)
    }

    fn block_matches_tag(
        &mut self,
        position: [i32; 3],
        tag: &str,
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.block_matches_tag(position, tag)
    }

    fn max_y(
        &mut self,
    ) -> Result<
        i32,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.max_y()
    }

    fn inside_build_height(
        &mut self,
        position: [i32; 3],
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.inside_build_height(position)
    }

    fn outside_build_height(
        &mut self,
        y: i32,
    ) -> Result<
        bool,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.outside_build_height(y)
    }

    fn layer_block(
        &mut self,
        position: [i32; 3],
    ) -> Result<
        horizon_world::worldgen::placement::LayerBlock,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.layer_block(position)
    }

    fn add_entity(
        &mut self,
        nbt: horizon_core::nbt::Compound,
    ) -> Result<
        (),
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.add_entity(nbt)
    }

    fn set_block_entity(
        &mut self,
        position: [i32; 3],
        nbt: horizon_core::nbt::Compound,
    ) -> Result<
        (),
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.set_block_entity(position, nbt)
    }

    fn generation(&self) -> WorldGenerationContext {
        self.inner.generation()
    }

    fn block_registry(
        &self,
    ) -> Option<&horizon_world::registry::BlockRegistry> {
        self.inner.block_registry()
    }

    fn predicate_generation(
        &mut self,
    ) -> Result<
        WorldGenerationContext,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.predicate_generation()
    }

    fn min_y(
        &mut self,
    ) -> Result<
        i32,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.min_y()
    }

    fn height(
        &mut self,
        kind: horizon_world::heightmap::HeightmapType,
        x: i32,
        z: i32,
    ) -> Result<
        i32,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.height(kind, x, z)
    }

    fn any_height_at_least(
        &mut self,
        kind: horizon_world::heightmap::HeightmapType,
        corner: [i32; 2],
        size: i32,
        y: i32,
    ) -> Result<
        Option<bool>,
        horizon_world::worldgen::placement::PlacementQueryError,
    > {
        self.inner.any_height_at_least(kind, corner, size, y)
    }
}

/// Place one decoded configured feature (lake /
/// monster_room / geode from Horizon's dispatcher)
/// through the recording world, so its spawner/loot
/// requests land in `world.effects()` instead of the
/// trait defaults. Direct Horizon call
/// (`FeatureDefinition::place`); the wrapper type in the
/// signature is the guarantee — there is no overload
/// that places a cave feature into a bare world here.
///
/// Caller contract: stamp `world.effects()` (via
/// `take_effects` / `into_parts`) only on `Ok`, together
/// with the inner world's writes from the same
/// placement. On `Err` the effects recorded by THIS
/// placement are rolled back — including restoring any
/// earlier assignment it overwrote at the same position
/// — because the caller discards the inner overlay on
/// error and must not stamp spawner/loot for cells that
/// never land. Effects accumulated by earlier
/// successful placements are preserved. The inner
/// world's own partial writes are NOT rolled back here;
/// discarding them stays the caller's job, exactly as
/// with the bare features route.
pub fn place_with_cave_side_effects<
    W: horizon_world::worldgen::feature::FeatureWorld
        + horizon_world::worldgen::placement::PlacementContext,
>(
    feature: &horizon_world::worldgen::feature_graph::FeatureDefinition,
    world: &mut CaveSideEffectWorld<W>,
    random: &mut impl RandomSource,
    origin: [i32; 3],
    blocks: horizon_world::worldgen::feature::FeatureBlocks,
) -> Result<
    bool,
    horizon_world::worldgen::feature_graph::FeatureExecutionError<
        W::Error,
    >,
> {
    let snapshot = world.effects.clone();
    match feature.place(world, random, origin, blocks) {
        Ok(placed) => Ok(placed),
        Err(error) => {
            world.effects = snapshot;
            Err(error)
        }
    }
}

#[cfg(all(test, feature = "g2-tests"))]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn constants_match_bedrock_overworld() {
        assert_eq!(MIN_Y, crate::worldgen::MIN_Y);
        assert_eq!(SEA_LEVEL, crate::config::SEA_LEVEL);
        assert_eq!(MIN_Y + HEIGHT - 1, crate::worldgen::MAX_Y);
        let ctx = bedrock_carver_context();
        assert_eq!(ctx.min_y, MIN_Y);
        assert_eq!(ctx.height, 384);
        assert_eq!(ctx.sea_level, SEA_LEVEL);
    }

    #[test]
    fn table_mirrors_full_configs() {
        assert_eq!(CARVERS.len(), 3);
        let full = [
            (CAVE_CARVER.kind, CAVE_CARVER.probability,
             CAVE_CARVER.y_lo, CAVE_CARVER.y_hi),
            (CAVE_EXTRA_CARVER.kind, CAVE_EXTRA_CARVER.probability,
             CAVE_EXTRA_CARVER.y_lo, CAVE_EXTRA_CARVER.y_hi),
            ("canyon", CANYON_CARVER.probability,
             CANYON_CARVER.y_lo, CANYON_CARVER.y_hi),
        ];
        for (row, (kind, probability, y_lo, y_hi)) in
            CARVERS.iter().zip(full)
        {
            assert_eq!(row.kind, kind);
            assert_eq!(row.probability as f32, probability);
            assert_eq!((row.y_lo, row.y_hi), (y_lo, y_hi));
        }
    }

    #[test]
    fn config_to_horizon_carver_keeps_vanilla_values() {
        let cave = horizon_cave_carver(&CAVE_CARVER);
        assert_eq!(cave.probability, 0.15);
        assert_eq!(cave.count.bounds(), [0, 14]);
        assert_eq!(cave.thickness.bounds(), [0.0, 3.0]);
        assert_eq!(cave.floor_level.bounds(), [-1.0, -0.4]);
        assert!(cave.weird_thickness_bias);
        // Degenerate start-vertical range = constant, no draw.
        assert_eq!(
            cave.start_vertical_radius_multiplier.bounds(),
            [1.0, 1.0]
        );
        let extra = horizon_cave_carver(&CAVE_EXTRA_CARVER);
        assert_eq!(extra.probability, 0.07);
        assert_eq!(
            extra.start_vertical_radius_multiplier.bounds(),
            [0.5, 1.0]
        );
        let canyon = horizon_canyon_carver(&CANYON_CARVER);
        assert_eq!(canyon.probability, 0.01);
        assert_eq!(canyon.shape.thickness.bounds(), [0.0, 6.0]);
        assert_eq!(canyon.shape.width_smoothness, 3);
        assert_eq!(canyon.shape.y_scale.bounds(), [3.0, 3.0]);
        assert_eq!(horizon_world_carvers().len(), 3);
    }

    #[test]
    fn large_feature_stream_is_horizons_seed_plus_index() {
        let mut a = large_feature_random(42, -3, 5, 2);
        let mut b =
            horizon_world::worldgen::carver::large_feature_random(
                44,
                ChunkPos::new(-3, 5),
            );
        for _ in 0..64 {
            assert_eq!(a.next_long(), b.next_long());
        }
    }

    #[test]
    fn forced_cave_carve_deterministic_bounded_unique() {
        let mut cfg = CAVE_CARVER;
        cfg.probability = 1.0;
        let carver = WorldCarver::Cave(horizon_cave_carver(&cfg));
        let mut carved = 0usize;
        for seed in 0..40i64 {
            let mut rng = large_feature_random(seed, 2, -1, 0);
            let mask = horizon_carve_origin(
                &carver, &mut rng, (2, -1), (2, -1),
            )
            .unwrap();
            let mut rng = large_feature_random(seed, 2, -1, 0);
            let again = horizon_carve_origin(
                &carver, &mut rng, (2, -1), (2, -1),
            )
            .unwrap();
            assert_eq!(
                mask.columns().collect::<Vec<_>>(),
                again.columns().collect::<Vec<_>>()
            );
            assert_eq!(mask.min_y(), -63);
            assert_eq!(mask.max_y(), 312);
            let cells = carving_mask_cells(&mask, (2, -1));
            assert_eq!(cells.len(), carving_mask_cell_count(&mask));
            let uniq: HashSet<_> = cells.iter().collect();
            assert_eq!(uniq.len(), cells.len());
            assert!(cells.iter().all(|c| {
                (32..48).contains(&c.0)
                    && (-63..=312).contains(&c.1)
                    && (-16..0).contains(&c.2)
            }), "{cells:?}");
            carved += cells.len();
        }
        assert!(carved > 0, "forced cave carver carved nothing");
    }

    #[test]
    fn forced_canyon_carves_and_zero_probability_never_starts() {
        let mut cfg = CANYON_CARVER;
        cfg.probability = 1.0;
        let carver = WorldCarver::Canyon(horizon_canyon_carver(&cfg));
        let mut carved = 0usize;
        for seed in 0..20i64 {
            let mut rng = large_feature_random(seed, 0, 0, 2);
            let mask = horizon_carve_origin(
                &carver, &mut rng, (0, 0), (0, 0),
            )
            .unwrap();
            carved += carving_mask_cell_count(&mask);
        }
        assert!(carved > 0, "forced canyon carver carved nothing");

        let mut cfg = CAVE_CARVER;
        cfg.probability = 0.0;
        let never = WorldCarver::Cave(horizon_cave_carver(&cfg));
        let mut empty = 0;
        for seed in 0..40i64 {
            let mut rng = large_feature_random(seed, 0, 0, 0);
            let mask = horizon_carve_origin(
                &never, &mut rng, (0, 0), (0, 0),
            )
            .unwrap();
            if mask.is_empty() {
                empty += 1;
            }
        }
        assert!(empty >= 39, "p=0 carved in {empty}/40");
    }

    #[test]
    fn full_mask_deterministic_bounded_nonempty() {
        // Same seed/chunk the live worldgen test pins;
        // the wired mask must not drift.
        let mask = horizon_carving_mask(42, (0, 0)).unwrap();
        let again = horizon_carving_mask(42, (0, 0)).unwrap();
        assert_eq!(
            mask.columns().collect::<Vec<_>>(),
            again.columns().collect::<Vec<_>>()
        );
        assert!(!mask.is_empty());
        let cells = carving_mask_cells(&mask, (0, 0));
        assert_eq!(cells.len(), carving_mask_cell_count(&mask));
        assert!(cells.iter().all(|c| {
            (0..16).contains(&c.0)
                && (-63..=312).contains(&c.1)
                && (0..16).contains(&c.2)
        }));
    }

    #[test]
    fn wired_mask_matches_vendored_trio_and_tables() {
        // Group B wiring (2026-12-16): worldgen's production
        // caller names this module directly and the
        // features.rs duplicates are deleted (re-export
        // only), so the old extraction-equivalence pin
        // would compare this file against itself. Retargeted
        // at the vendored source + the vanilla tables, same
        // seeds/targets and assertion strength.
        for (seed, target) in
            [(42i64, (0, 0)), (-7, (3, -2)), (20261214, (-5, 9))]
        {
            let here = horizon_carving_mask(seed, target).unwrap();
            let carvers = horizon_world_carvers();
            let orig = horizon_world::worldgen::carver::
                generate_carving_mask(
                    seed,
                    ChunkPos::new(target.0, target.1),
                    bedrock_carver_context(),
                    false,
                    |_origin| Ok::<_, std::convert::Infallible>(
                        carvers.as_slice()),
                )
                .unwrap();
            assert_eq!(
                here.columns().collect::<Vec<_>>(),
                orig.columns().collect::<Vec<_>>(),
                "mask drift seed={seed} target={target:?}"
            );
            assert_eq!(
                carving_mask_cells(&here, target).len(),
                carving_mask_cell_count(&here)
            );
            assert_eq!(
                carving_mask_cell_count(&here),
                carving_mask_cell_count(&orig)
            );
        }
        // Stream: seed+index fold over Horizon's own
        // large-feature stream, draw for draw.
        let mut a = large_feature_random(42, -3, 5, 2);
        let mut b = horizon_world::worldgen::carver::
            large_feature_random(44, ChunkPos::new(-3, 5));
        for _ in 0..64 {
            assert_eq!(a.next_long(), b.next_long());
        }
        // Context + table identity against the full
        // configs the builders consume.
        let ctx = bedrock_carver_context();
        assert_eq!(
            (ctx.min_y, ctx.height, ctx.sea_level),
            (-64, 384, 63)
        );
        assert_eq!(CARVERS.len(), 3);
        let full = [
            (CAVE_CARVER.kind, CAVE_CARVER.probability,
             CAVE_CARVER.y_lo, CAVE_CARVER.y_hi),
            (CAVE_EXTRA_CARVER.kind,
             CAVE_EXTRA_CARVER.probability,
             CAVE_EXTRA_CARVER.y_lo, CAVE_EXTRA_CARVER.y_hi),
            ("canyon", CANYON_CARVER.probability,
             CANYON_CARVER.y_lo, CANYON_CARVER.y_hi),
        ];
        for (row, orig) in CARVERS.iter().zip(full) {
            assert_eq!(row.kind, orig.0);
            // Table is f64, configs f32: compare in f32
            // (0.15f64 != f64::from(0.15f32)).
            assert_eq!(row.probability as f32, orig.1);
            assert_eq!((row.y_lo, row.y_hi), (orig.2, orig.3));
        }
        assert_eq!(horizon_world_carvers().len(), 3);
    }

    #[test]
    fn biome_selected_mask_caller_contract() {
        // Kind lookup: bare + namespaced ids, unknown
        // rejected, order/repeats preserved, empty valid.
        assert!(horizon_carver_for_kind("cave").is_some());
        assert!(
            horizon_carver_for_kind("minecraft:canyon").is_some()
        );
        assert!(
            horizon_carver_for_kind("minecraft:nether_cave")
                .is_none()
        );
        assert!(horizon_carver_for_kind("").is_none());
        let trio = horizon_world_carvers_for_kinds(&[
            "minecraft:cave",
            "cave_extra_underground",
            "minecraft:canyon",
        ])
        .unwrap();
        assert_eq!(trio.len(), 3);
        assert_eq!(
            horizon_world_carvers_for_kinds(&["cave", "cave"])
                .unwrap()
                .len(),
            2
        );
        assert!(
            horizon_world_carvers_for_kinds(&[])
                .unwrap()
                .is_empty()
        );
        assert!(
            horizon_world_carvers_for_kinds(&["cave", "bogus"]).is_none()
        );

        // Selecting the trio at every origin reproduces
        // the live mask cell-for-cell, and the selector
        // sees all 289 origins in dx-outer/dz-inner order.
        let mut seen: Vec<(i32, i32)> = Vec::new();
        let selected = horizon_carving_mask_for_origins(
            42,
            (3, -2),
            |origin| {
                seen.push(origin);
                Ok::<_, std::convert::Infallible>(trio.as_slice())
            },
        )
        .unwrap();
        let live = horizon_carving_mask(42, (3, -2)).unwrap();
        assert_eq!(
            selected.columns().collect::<Vec<_>>(),
            live.columns().collect::<Vec<_>>()
        );
        assert_eq!(seen.len(), 289);
        assert_eq!(seen.first(), Some(&(-5, -10)));
        assert_eq!(seen[1], (-5, -9));
        assert_eq!(seen.last(), Some(&(11, 6)));

        // Empty selection everywhere: bounded empty mask.
        let none: Vec<Arc<WorldCarver>> = Vec::new();
        let empty = horizon_carving_mask_for_origins(42, (0, 0), |_| {
            Ok::<_, std::convert::Infallible>(none.as_slice())
        })
        .unwrap();
        assert!(empty.is_empty());
        assert_eq!((empty.min_y(), empty.max_y()), (-63, 312));

        // Selector error aborts as Source, no partial mask.
        let err = horizon_carving_mask_for_origins(
            42,
            (0, 0),
            |origin| {
                if origin == (0, 0) {
                    Err("no biome")
                } else {
                    Ok(trio.as_slice())
                }
            },
        )
        .unwrap_err();
        assert!(matches!(
            err,
            MaskGenerationError::Source("no biome")
        ));
    }

    #[test]
    fn biome_carver_kinds_match_vanilla_bundle_lists() {
        // Transcribed 2026-12-18 from worldgen-bundle
        // biomes.json: 56 overworld / 5 nether / 6 end,
        // disjoint, sorted, no duplicates.
        assert_eq!(OVERWORLD_CARVER_BIOMES.len(), 56);
        assert_eq!(NETHER_CARVER_BIOMES.len(), 5);
        assert_eq!(END_CARVER_BIOMES.len(), 6);
        let mut all: Vec<&str> = OVERWORLD_CARVER_BIOMES
            .iter()
            .chain(NETHER_CARVER_BIOMES)
            .chain(END_CARVER_BIOMES)
            .copied()
            .collect();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 67);
        for list in [
            OVERWORLD_CARVER_BIOMES,
            NETHER_CARVER_BIOMES,
            END_CARVER_BIOMES,
        ] {
            assert!(list.windows(2).all(|w| w[0] < w[1]));
        }

        // Every overworld biome: the trio, in CARVERS
        // ordinal order, resolving to the shared carvers.
        let trio_kinds: Vec<String> = CARVERS
            .iter()
            .map(|c| format!("minecraft:{}", c.kind))
            .collect();
        for biome in OVERWORLD_CARVER_BIOMES {
            for id in [biome.to_string(), format!("minecraft:{biome}")] {
                let kinds = biome_carver_kinds(&id).unwrap();
                assert_eq!(kinds.len(), trio_kinds.len());
                assert!(kinds
                    .iter()
                    .zip(&trio_kinds)
                    .all(|(a, b)| a == b));
                assert_eq!(
                    horizon_world_carvers_for_kinds(kinds)
                        .unwrap()
                        .len(),
                    3
                );
            }
        }
        // Nether: nether_cave only, not yet buildable.
        for biome in NETHER_CARVER_BIOMES {
            let kinds = biome_carver_kinds(biome).unwrap();
            assert_eq!(kinds, ["minecraft:nether_cave"]);
            assert!(horizon_world_carvers_for_kinds(kinds).is_none());
        }
        // End: valid empty list, resolves to no carvers.
        for biome in END_CARVER_BIOMES {
            let kinds = biome_carver_kinds(biome).unwrap();
            assert!(kinds.is_empty());
            assert!(horizon_world_carvers_for_kinds(kinds)
                .unwrap()
                .is_empty());
        }
        // Unknown/custom ids fail loudly, never inherit.
        for bad in ["", "minecraft:", "other:plains", "plains2"] {
            assert!(biome_carver_kinds(bad).is_none(), "{bad}");
        }
    }

    /// Inner world shaped like features' `HorizonVegWorld`
    /// for the two hooks: it does NOT override
    /// `configure_spawner` / `set_block_entity_loot_table`,
    /// so bare it reproduces the trait-default loss (mob dropped,
    /// loot `Err(Unavailable)`); wrapped it must record
    /// both. Queries/writes are stubbed with recognisable
    /// values to pin delegation.
    struct StubWorld {
        writes: Vec<([i32; 3], u32, i32)>,
    }

    impl horizon_world::worldgen::feature::FeatureWorld
        for StubWorld
    {
        type Error = std::convert::Infallible;
        fn block(
            &mut self,
            _position: [i32; 3],
        ) -> Result<
            horizon_world::registry::BlockStateId,
            Self::Error,
        > {
            Ok(horizon_world::registry::BlockStateId(7))
        }
        fn set_block(
            &mut self,
            position: [i32; 3],
            state: horizon_world::registry::BlockStateId,
            flags: i32,
        ) -> Result<bool, Self::Error> {
            self.writes.push((position, state.0, flags));
            Ok(true)
        }
    }

    impl horizon_world::worldgen::placement::PlacementContext
        for StubWorld
    {
        fn generation(&self) -> WorldGenerationContext {
            bedrock_carver_context()
        }
        fn min_y(
            &mut self,
        ) -> Result<
            i32,
            horizon_world::worldgen::placement::PlacementQueryError,
        > {
            Ok(MIN_Y)
        }
        fn max_y(
            &mut self,
        ) -> Result<
            i32,
            horizon_world::worldgen::placement::PlacementQueryError,
        > {
            Ok(MIN_Y + HEIGHT - 1)
        }
        fn height(
            &mut self,
            _kind: horizon_world::heightmap::HeightmapType,
            _x: i32,
            _z: i32,
        ) -> Result<
            i32,
            horizon_world::worldgen::placement::PlacementQueryError,
        > {
            Ok(64)
        }
        fn sea_level(
            &mut self,
        ) -> Result<
            i32,
            horizon_world::worldgen::placement::PlacementQueryError,
        > {
            Ok(SEA_LEVEL)
        }
        fn block_state(
            &mut self,
            _position: [i32; 3],
        ) -> Result<
            horizon_world::registry::BlockStateId,
            horizon_world::worldgen::placement::PlacementQueryError,
        > {
            Ok(horizon_world::registry::BlockStateId(7))
        }
    }

    #[test]
    fn bare_stub_reproduces_spawner_loot_loss() {
        // The pre-adapter shape (HorizonVegWorld today):
        // spawner hook "succeeds" and drops the mob, loot
        // hook errors — the dungeon-aborting default.
        use horizon_world::worldgen::placement::{
            PlacementContext, PlacementQueryError,
        };
        let mut world = StubWorld { writes: Vec::new() };
        assert_eq!(
            world.configure_spawner([1, 2, 3], "minecraft:zombie"),
            Ok(())
        );
        let mut rng = large_feature_random(42, 0, 0, 0);
        assert_eq!(
            world.set_block_entity_loot_table(
                [1, 2, 3],
                "minecraft:chests/simple_dungeon",
                &mut rng,
            ),
            Err(PlacementQueryError::Unavailable)
        );
    }

    #[test]
    fn wrapper_records_spawner_and_loot_with_one_seed_draw() {
        use horizon_world::worldgen::placement::PlacementContext;
        let mut world = CaveSideEffectWorld::new(StubWorld {
            writes: Vec::new(),
        });
        assert!(world.effects().is_empty());
        world
            .configure_spawner([10, -20, 30], "minecraft:spider")
            .unwrap();
        // Seed = exactly one next_long from the stream,
        // and the stream advances by exactly that draw
        // (vanilla lockstep for the mob draw after it).
        let mut rng = large_feature_random(42, 0, 0, 0);
        let mut reference = large_feature_random(42, 0, 0, 0);
        let expected_seed = reference.next_long();
        world
            .set_block_entity_loot_table(
                [11, -20, 31],
                "minecraft:chests/simple_dungeon",
                &mut rng,
            )
            .unwrap();
        assert_eq!(rng.next_long(), reference.next_long());
        let (inner, effects) = world.into_parts();
        assert!(inner.writes.is_empty());
        assert_eq!(
            effects.spawners,
            vec![SpawnerAssignment {
                pos: (10, -20, 30),
                entity: "minecraft:spider".to_string(),
            }]
        );
        assert_eq!(
            effects.loot,
            vec![LootAssignment {
                pos: (11, -20, 31),
                table: "minecraft:chests/simple_dungeon"
                    .to_string(),
                seed: expected_seed,
            }]
        );
        assert!(!effects.is_empty());
    }

    #[test]
    fn wrapper_delegates_queries_and_writes_unchanged() {
        use horizon_world::worldgen::feature::FeatureWorld;
        use horizon_world::worldgen::placement::PlacementContext;
        let mut world = CaveSideEffectWorld::new(StubWorld {
            writes: Vec::new(),
        });
        assert_eq!(world.min_y().unwrap(), MIN_Y);
        assert_eq!(world.max_y().unwrap(), MIN_Y + HEIGHT - 1);
        assert_eq!(
            world
                .height(
                    horizon_world::heightmap::HeightmapType::WorldSurface,
                    3,
                    4,
                )
                .unwrap(),
            64
        );
        assert_eq!(world.sea_level().unwrap(), SEA_LEVEL);
        assert_eq!(world.generation().min_y, MIN_Y);
        assert_eq!(
            world.block_state([0, 0, 0]).unwrap().0,
            7
        );
        assert_eq!(world.block([0, 0, 0]).unwrap().0, 7);
        // Composed defaults still resolve through the
        // inner world's bounds, not the trait's.
        assert!(world.inside_build_height([0, 0, 0]).unwrap());
        assert!(world.outside_build_height(10_000).unwrap());
        world
            .set_block(
                [1, 2, 3],
                horizon_world::registry::BlockStateId(9),
                2,
            )
            .unwrap();
        assert_eq!(
            world.inner().writes,
            vec![([1, 2, 3], 9, 2)]
        );
        assert!(world.effects().is_empty());
    }

    #[test]
    fn place_helper_runs_feature_through_recording_world() {
        // No-op feature: decodes without bindings, places
        // true, requests no side effects. Pins the helper
        // signature against Horizon's dispatcher types;
        // monster_room itself needs the features palette
        // bindings (module header: dispatcher route).
        let feature = horizon_world::worldgen::feature_graph::FeatureDefinition::from_json(
            "{\"type\":\"minecraft:no_op\"}",
        )
        .unwrap();
        let mut world = CaveSideEffectWorld::new(StubWorld {
            writes: Vec::new(),
        });
        let mut rng = large_feature_random(7, 1, 1, 0);
        let blocks =
            horizon_world::worldgen::feature::FeatureBlocks {
                air: horizon_world::registry::BlockStateId(0),
                stone: horizon_world::registry::BlockStateId(1),
                cobblestone:
                    horizon_world::registry::BlockStateId(2),
                end_stone:
                    horizon_world::registry::BlockStateId(3),
                obsidian:
                    horizon_world::registry::BlockStateId(4),
            };
        let placed = place_with_cave_side_effects(
            &feature,
            &mut world,
            &mut rng,
            [0, 64, 0],
            blocks,
        )
        .unwrap();
        assert!(placed);
        assert!(world.effects().is_empty());
        assert!(world.inner().writes.is_empty());
    }

    // ---- Caller-contract hardening ----

    #[test]
    #[should_panic(expected = "carver ordinal")]
    fn large_feature_random_rejects_negative_index() {
        let _ = large_feature_random(42, 0, 0, -1);
    }

    #[test]
    fn invalid_cave_configs_panic_named() {
        // Each mutation is a shape Horizon's from_json
        // rejects; the builder must refuse it too rather
        // than build a silently never/always-start carver.
        for mutate in [
            (|c: &mut CaveCarverConfig| c.probability = f32::NAN)
                as fn(&mut CaveCarverConfig),
            |c| c.probability = 1.5,
            |c| c.probability = -0.0,
            |c| c.y_lo = c.y_hi + 1,
            // Outside Horizon's vertical-anchor codec
            // range (-2032..=2031): from_json rejects
            // these anchors, so the builder must too.
            |c| c.y_lo = VerticalAnchor::CODEC_MIN - 1,
            |c| c.y_hi = VerticalAnchor::CODEC_MAX + 1,
            |c| c.count_max = -1,
            |c| c.kind = "",
            |c| c.kind = " cave",
            |c| c.kind = "cave extra",
            |c| c.kind = "CAVE",
            |c| c.kind = "minecraft:cave",
            |c| c.start_vertical_radius = (1.0, 0.5),
            |c| c.start_vertical_radius = (-1.0, 1.0),
            |c| c.start_vertical_radius = (0.5, f32::INFINITY),
        ] {
            let mut cfg = CAVE_CARVER;
            mutate(&mut cfg);
            assert!(
                std::panic::catch_unwind(|| {
                    horizon_cave_carver(&cfg)
                })
                .is_err(),
                "accepted invalid cave config {cfg:?}"
            );
        }
        // Boundary-valid configs still build (the forced
        // tests above rely on probability 0.0 and 1.0).
        for probability in [0.0, 1.0] {
            let mut cfg = CAVE_CARVER;
            cfg.probability = probability;
            assert_eq!(
                horizon_cave_carver(&cfg).probability,
                probability
            );
        }
    }

    #[test]
    fn invalid_canyon_configs_panic_named() {
        for mutate in [
            (|c: &mut CanyonCarverConfig| {
                c.probability = f32::NAN
            }) as fn(&mut CanyonCarverConfig),
            |c| c.probability = -0.1,
            |c| c.y_lo = c.y_hi + 1,
            |c| c.y_lo = VerticalAnchor::CODEC_MIN - 1,
            |c| c.y_hi = VerticalAnchor::CODEC_MAX + 1,
            |c| c.width_smoothness = 0,
            |c| c.vertical_rotation = (0.125, -0.125),
            |c| c.distance_factor = (-0.5, 1.0),
            |c| c.thickness = (0.0, 6.0, 7.0),
            |c| c.thickness = (-1.0, 6.0, 2.0),
            |c| c.horizontal_radius_factor = (0.75, f32::NAN),
            |c| c.y_scale = -3.0,
            |c| c.vertical_radius_center_factor = f32::INFINITY,
        ] {
            let mut cfg = CANYON_CARVER;
            mutate(&mut cfg);
            assert!(
                std::panic::catch_unwind(|| {
                    horizon_canyon_carver(&cfg)
                })
                .is_err(),
                "accepted invalid canyon config {cfg:?}"
            );
        }
        assert_eq!(
            horizon_canyon_carver(&CANYON_CARVER).probability,
            0.01
        );
    }

    #[test]
    fn y_anchors_at_codec_bounds_still_build() {
        // The codec range is inclusive: anchors exactly at
        // -2032 / 2031 decode in Horizon, so both builders
        // must accept them (only outside is rejected).
        let mut cave = CAVE_CARVER;
        cave.y_lo = VerticalAnchor::CODEC_MIN;
        cave.y_hi = VerticalAnchor::CODEC_MAX;
        assert_eq!(horizon_cave_carver(&cave).probability, 0.15);
        let mut canyon = CANYON_CARVER;
        canyon.y_lo = VerticalAnchor::CODEC_MIN;
        canyon.y_hi = VerticalAnchor::CODEC_MAX;
        assert_eq!(horizon_canyon_carver(&canyon).probability, 0.01);
        // And the decoder agrees the next step out is invalid:
        // an absolute anchor at CODEC_MAX + 1 does not decode.
        assert!(
            VerticalAnchor::from_json(&format!(
                "{{\"absolute\":{}}}",
                VerticalAnchor::CODEC_MAX + 1
            ))
            .is_err()
        );
    }

    #[test]
    #[should_panic(expected = "out of i32 world range")]
    fn mask_cells_reject_wrapping_target_chunk() {
        let mut mask = CarvingMask::new(-63, 312).unwrap();
        mask.carve(0, 0, 0).unwrap();
        // i32::MAX / 16 + 1 chunks: chunk*16 wraps in
        // release arithmetic; must panic instead.
        let _ = carving_mask_cells(&mask, (i32::MAX / 16 + 1, 0));
    }

    #[test]
    fn empty_mask_expands_to_nothing() {
        let mask = CarvingMask::new(-63, 312).unwrap();
        assert_eq!(carving_mask_cell_count(&mask), 0);
        assert!(carving_mask_cells(&mask, (-3, 5)).is_empty());
        // Negative chunk coordinates expand below origin.
        let mut mask = CarvingMask::new(-63, 312).unwrap();
        mask.carve(15, -63, 0).unwrap();
        assert_eq!(
            carving_mask_cells(&mask, (-1, -1)),
            vec![(-1, -63, -16)]
        );
        assert_eq!(carving_mask_cell_count(&mask), 1);
    }

    #[test]
    fn wrapper_rejects_empty_ids_and_coalesces_repeats() {
        use horizon_world::worldgen::placement::PlacementContext;
        let mut world = CaveSideEffectWorld::new(StubWorld {
            writes: Vec::new(),
        });
        assert!(world
            .configure_spawner([1, 2, 3], "")
            .is_err());
        assert!(world
            .configure_spawner([1, 2, 3], "  ")
            .is_err());
        // Whitespace-bearing ids are rejected verbatim,
        // never trimmed into a different assignment.
        assert!(world
            .configure_spawner([1, 2, 3], " minecraft:zombie")
            .is_err());
        assert!(world
            .configure_spawner([1, 2, 3], "minecraft:zom bie")
            .is_err());
        // Not resource locations: no namespace, empty
        // namespace/path, second colon, uppercase,
        // non-ASCII whitespace, empty path segment.
        for bad in [
            "zombie",
            ":zombie",
            "minecraft:",
            "minecraft:a:b",
            "Minecraft:zombie",
            "minecraft:Zombie",
            "minecraft:zom\u{a0}bie",
            "minecraft:chests//simple_dungeon",
            "minecraft:/zombie",
            "minecraft:../zombie",
        ] {
            assert!(
                world.configure_spawner([1, 2, 3], bad).is_err(),
                "accepted bad spawner id {bad:?}"
            );
        }
        // A mod-namespaced id stays valid.
        world
            .configure_spawner([9, 9, 9], "example_mod:deep_mob-2")
            .unwrap();
        assert_eq!(
            world.effects().spawner_at((9, 9, 9)).unwrap().entity,
            "example_mod:deep_mob-2"
        );
        assert!(world.effects().spawner_at((1, 2, 3)).is_none());
        assert!(world.effects().loot_at((9, 9, 9)).is_none());
        // Drain it so the coalescing assertions below see
        // only their own records.
        let _ = world.take_effects();
        // Loot rejection draws no seed: stream untouched.
        let mut rng = large_feature_random(42, 0, 0, 0);
        let mut reference = large_feature_random(42, 0, 0, 0);
        assert!(world
            .set_block_entity_loot_table([1, 2, 3], "", &mut rng)
            .is_err());
        assert!(world
            .set_block_entity_loot_table(
                [1, 2, 3],
                "minecraft:chests/simple_dungeon ",
                &mut rng,
            )
            .is_err());
        assert_eq!(rng.next_long(), reference.next_long());
        assert!(world.effects().is_empty());

        // Repeated assignment at one position: last wins,
        // one entry, first-request order kept.
        world
            .configure_spawner([1, 2, 3], "minecraft:zombie")
            .unwrap();
        world
            .configure_spawner([4, 5, 6], "minecraft:spider")
            .unwrap();
        world
            .configure_spawner([1, 2, 3], "minecraft:skeleton")
            .unwrap();
        world
            .set_block_entity_loot_table(
                [1, 2, 3],
                "minecraft:chests/simple_dungeon",
                &mut rng,
            )
            .unwrap();
        let first_seed = world.effects().loot[0].seed;
        world
            .set_block_entity_loot_table(
                [1, 2, 3],
                "minecraft:chests/simple_dungeon",
                &mut rng,
            )
            .unwrap();
        let effects = world.effects();
        assert_eq!(effects.spawners.len(), 2);
        assert_eq!(effects.spawners[0].pos, (1, 2, 3));
        assert_eq!(effects.spawners[0].entity, "minecraft:skeleton");
        assert_eq!(effects.spawners[1].entity, "minecraft:spider");
        assert_eq!(effects.loot.len(), 1);
        assert_ne!(effects.loot[0].seed, first_seed);
    }

    #[test]
    fn take_effects_drains_for_world_reuse() {
        use horizon_world::worldgen::placement::PlacementContext;
        let mut world = CaveSideEffectWorld::new(StubWorld {
            writes: Vec::new(),
        });
        world
            .configure_spawner([1, 2, 3], "minecraft:zombie")
            .unwrap();
        let taken = world.take_effects();
        assert_eq!(taken.spawners.len(), 1);
        assert!(world.effects().is_empty());
        // Second drain is empty, not a re-stamp of the first.
        assert!(world.take_effects().is_empty());
        world
            .configure_spawner([4, 5, 6], "minecraft:spider")
            .unwrap();
        let (inner, effects) = world.into_parts();
        assert!(inner.writes.is_empty());
        assert_eq!(effects.spawners.len(), 1);
        assert_eq!(effects.spawners[0].entity, "minecraft:spider");
    }

    #[test]
    fn trio_is_cached_and_kind_lookup_shares_it() {
        // Per-chunk production calls must not rebuild the
        // carvers: same Arc allocations across calls, and
        // kind lookup returns the trio entries themselves.
        let a = horizon_world_carvers();
        let b = horizon_world_carvers();
        assert_eq!(a.len(), 3);
        for (x, y) in a.iter().zip(&b) {
            assert!(Arc::ptr_eq(x, y));
        }
        for (index, kind) in [
            "cave",
            "minecraft:cave_extra_underground",
            "canyon",
        ]
        .iter()
        .enumerate()
        {
            assert!(Arc::ptr_eq(
                &horizon_carver_for_kind(kind).unwrap(),
                &a[index],
            ));
        }
        assert!(horizon_carver_for_kind("other:cave").is_none());
        assert!(horizon_carver_for_kind("minecraft:").is_none());
        for bad in [
            " cave",
            "cave ",
            "CAVE",
            "minecraft:minecraft:cave",
            "minecraft:cave:extra",
        ] {
            assert!(
                horizon_carver_for_kind(bad).is_none(),
                "accepted bad carver kind {bad:?}"
            );
        }
    }

    #[test]
    fn builders_match_horizon_from_json_vanilla_datapack() {
        // Harmonization pin: the hand-built configs must
        // equal what Horizon's own decoder produces from
        // the vanilla datapack JSON, provider bounds and
        // carved mask alike (same stream, same origin).
        let cave_json = |probability: f64, y_hi: i32,
                         start: &str| {
            format!(
                "{{\"type\":\"minecraft:cave\",\
                 \"probability\":{probability},\
                 \"y\":{{\"type\":\"minecraft:uniform\",\
                 \"min_inclusive\":{{\"absolute\":-56}},\
                 \"max_inclusive\":{{\"absolute\":{y_hi}}}}},\
                 \"count\":{{\"type\":\
                 \"minecraft:very_biased_to_bottom\",\
                 \"min_inclusive\":0,\"max_inclusive\":14}},\
                 \"thickness\":{{\"type\":\
                 \"minecraft:trapezoid\",\"min\":0.0,\
                 \"max\":3.0,\"plateau\":1.0}},\
                 \"weird_thickness_bias\":true,\
                 \"room_vertical_radius_multiplier\":\
                 {{\"type\":\"minecraft:uniform\",\
                 \"min_inclusive\":0.1,\
                 \"max_exclusive\":0.9}},\
                 \"horizontal_radius_multiplier\":\
                 {{\"type\":\"minecraft:uniform\",\
                 \"min_inclusive\":0.7,\
                 \"max_exclusive\":1.4}},\
                 \"vertical_radius_multiplier\":\
                 {{\"type\":\"minecraft:uniform\",\
                 \"min_inclusive\":0.8,\
                 \"max_exclusive\":1.3}},{start}\
                 \"floor_level\":{{\"type\":\
                 \"minecraft:uniform\",\
                 \"min_inclusive\":-1.0,\
                 \"max_exclusive\":-0.4}}}}"
            )
        };
        let decoded = [
            (
                horizon_cave_carver(&CAVE_CARVER),
                CaveCarver::from_json(&cave_json(0.15, 180, ""))
                    .unwrap(),
            ),
            (
                horizon_cave_carver(&CAVE_EXTRA_CARVER),
                CaveCarver::from_json(&cave_json(
                    0.07,
                    47,
                    "\"start_vertical_radius_multiplier\":\
                     {\"type\":\"minecraft:uniform\",\
                     \"min_inclusive\":0.5,\
                     \"max_exclusive\":1.0},",
                ))
                .unwrap(),
            ),
        ];
        for (built, json) in decoded {
            assert_eq!(built.probability, json.probability);
            assert_eq!(built.count.bounds(), json.count.bounds());
            assert_eq!(
                built.thickness.bounds(),
                json.thickness.bounds()
            );
            assert_eq!(
                built.weird_thickness_bias,
                json.weird_thickness_bias
            );
            assert_eq!(
                built.room_vertical_radius_multiplier.bounds(),
                json.room_vertical_radius_multiplier.bounds()
            );
            assert_eq!(
                built.horizontal_radius_multiplier.bounds(),
                json.horizontal_radius_multiplier.bounds()
            );
            assert_eq!(
                built.vertical_radius_multiplier.bounds(),
                json.vertical_radius_multiplier.bounds()
            );
            assert_eq!(
                built.start_vertical_radius_multiplier.bounds(),
                json.start_vertical_radius_multiplier.bounds()
            );
            assert_eq!(
                built.floor_level.bounds(),
                json.floor_level.bounds()
            );
            // y provider + whole carve: identical draws.
            let ctx = bedrock_carver_context();
            let mut a = large_feature_random(9, 0, 0, 0);
            let mut b = large_feature_random(9, 0, 0, 0);
            for _ in 0..64 {
                assert_eq!(
                    built.y.sample(&mut a, ctx).unwrap(),
                    json.y.sample(&mut b, ctx).unwrap()
                );
            }
            let built = WorldCarver::Cave(built);
            let json = WorldCarver::Cave(json);
            for seed in 0..24i64 {
                let mut a = large_feature_random(seed, 1, -2, 0);
                let mut b = large_feature_random(seed, 1, -2, 0);
                let ma = horizon_carve_origin(
                    &built, &mut a, (1, -2), (1, -2),
                )
                .unwrap();
                let mb = horizon_carve_origin(
                    &json, &mut b, (1, -2), (1, -2),
                )
                .unwrap();
                assert_eq!(
                    ma.columns().collect::<Vec<_>>(),
                    mb.columns().collect::<Vec<_>>()
                );
                assert_eq!(a.next_long(), b.next_long());
            }
        }
        let canyon = CanyonCarver::from_json(
            "{\"type\":\"minecraft:canyon\",\
             \"probability\":0.01,\
             \"y\":{\"type\":\"minecraft:uniform\",\
             \"min_inclusive\":{\"absolute\":10},\
             \"max_inclusive\":{\"absolute\":67}},\
             \"vertical_rotation\":{\"type\":\
             \"minecraft:uniform\",\"min_inclusive\":-0.125,\
             \"max_exclusive\":0.125},\
             \"shape\":{\"distance_factor\":{\"type\":\
             \"minecraft:uniform\",\"min_inclusive\":0.75,\
             \"max_exclusive\":1.0},\
             \"thickness\":{\"type\":\"minecraft:trapezoid\",\
             \"min\":0.0,\"max\":6.0,\"plateau\":2.0},\
             \"width_smoothness\":3,\
             \"horizontal_radius_factor\":{\"type\":\
             \"minecraft:uniform\",\"min_inclusive\":0.75,\
             \"max_exclusive\":1.0},\
             \"vertical_radius_default_factor\":1.0,\
             \"vertical_radius_center_factor\":0.0,\
             \"y_scale\":3.0}}",
        )
        .unwrap();
        let built = horizon_canyon_carver(&CANYON_CARVER);
        assert_eq!(built.probability, canyon.probability);
        assert_eq!(
            built.vertical_rotation.bounds(),
            canyon.vertical_rotation.bounds()
        );
        assert_eq!(
            built.shape.distance_factor.bounds(),
            canyon.shape.distance_factor.bounds()
        );
        assert_eq!(
            built.shape.thickness.bounds(),
            canyon.shape.thickness.bounds()
        );
        assert_eq!(
            built.shape.width_smoothness,
            canyon.shape.width_smoothness
        );
        assert_eq!(
            built.shape.horizontal_radius_factor.bounds(),
            canyon.shape.horizontal_radius_factor.bounds()
        );
        assert_eq!(
            built.shape.vertical_radius_default_factor,
            canyon.shape.vertical_radius_default_factor
        );
        assert_eq!(
            built.shape.vertical_radius_center_factor,
            canyon.shape.vertical_radius_center_factor
        );
        assert_eq!(
            built.shape.y_scale.bounds(),
            canyon.shape.y_scale.bounds()
        );
        let built = WorldCarver::Canyon(built);
        let json = WorldCarver::Canyon(canyon);
        for seed in 0..24i64 {
            let mut a = large_feature_random(seed, 0, 0, 2);
            let mut b = large_feature_random(seed, 0, 0, 2);
            let ma = horizon_carve_origin(
                &built, &mut a, (0, 0), (0, 0),
            )
            .unwrap();
            let mb = horizon_carve_origin(
                &json, &mut b, (0, 0), (0, 0),
            )
            .unwrap();
            assert_eq!(
                ma.columns().collect::<Vec<_>>(),
                mb.columns().collect::<Vec<_>>()
            );
            assert_eq!(a.next_long(), b.next_long());
        }
    }

    #[test]
    fn failed_placement_preserves_prior_effects() {
        use horizon_world::worldgen::placement::PlacementContext;
        // Sequence whose only placed feature carries a
        // biome placement modifier: the stub world has no
        // top feature, so placement errors
        // (MissingTopFeature) without recording anything.
        // Prior accumulated effects must survive exactly;
        // rollback of effects recorded BY a failing
        // placement needs a bindings-backed feature
        // (monster_room/bonus_chest) and is pinned by the
        // snapshot in place_with_cave_side_effects, not
        // unit-testable here without the features palette.
        let feature = horizon_world::worldgen::feature_graph::FeatureDefinition::from_json(
            "{\"type\":\"minecraft:sequence\",\"features\":[\
             {\"feature\":{\"type\":\"minecraft:no_op\"},\
              \"placement\":[{\"type\":\"minecraft:biome\"}]}]}",
        )
        .unwrap();
        let mut world = CaveSideEffectWorld::new(StubWorld {
            writes: Vec::new(),
        });
        world
            .configure_spawner([1, 2, 3], "minecraft:zombie")
            .unwrap();
        let before = world.effects().clone();
        let mut rng = large_feature_random(7, 1, 1, 0);
        let blocks =
            horizon_world::worldgen::feature::FeatureBlocks {
                air: horizon_world::registry::BlockStateId(0),
                stone: horizon_world::registry::BlockStateId(1),
                cobblestone:
                    horizon_world::registry::BlockStateId(2),
                end_stone:
                    horizon_world::registry::BlockStateId(3),
                obsidian:
                    horizon_world::registry::BlockStateId(4),
            };
        assert!(place_with_cave_side_effects(
            &feature,
            &mut world,
            &mut rng,
            [0, 64, 0],
            blocks,
        )
        .is_err());
        assert_eq!(world.effects(), &before);
    }
}
