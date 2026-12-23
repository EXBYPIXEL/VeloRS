//! live48 lane: Bedrock boundary for the vendored Horizon
//! surface stage (`crates/horizon-world/src/worldgen/
//! material_stage.rs`), i.e. the FULL per-block surface
//! walk, replacing the top/filler-only evaluation the
//! column fill used to do.
//!
//! PASS 3 AUDIT (2026-12-16; grep, no cargo in this lane).
//! The earlier header said NOT LIVE / no caller / module
//! undeclared; that is stale and is deleted so nobody
//! re-wires this a second time. Actual caller:
//! `src/worldgen.rs` (7,816 lines at audit time) declares
//! the walk state on `Gen` (`surface_walk_rule`,
//! `surface_shared`, `surface_extensions` built via
//! [`extensions`] from `material_extensions::
//! root_positional`/`vanilla_noises`), and `Gen::generate`
//! seeds [`new_overworld_chunk`] with only the
//! noise/aquifer result (stone / aquifer air-water-lava /
//! sea water to y=62), runs [`build_surface`] once with
//! positional `WalkQueries` (per-column biome,
//! `melts_frozen_ocean`) and [`PreliminaryLevelSampler`]
//! over `DensityEngine::preliminary_surface_level`, then
//! extracts every cell via [`block_name`] and merges
//! [`postprocessing_positions`] into the fluid-update
//! queue. `pub mod material_stage;` is declared in
//! `src/live48/mod.rs`. Wired in source is NOT verified:
//! this lane ran no cargo and no phone test, golden
//! hashes/BDS diff are still owed by the integrator, and
//! nothing here claims the walk correct in game.
//!
//! PASS 4 CALLER HARDENING (2026-12-16; grep, no cargo).
//! Caller re-checked in `src/worldgen.rs`: still the one
//! production `stage::build_surface(` in `Gen::generate`,
//! seeding only STONE/WATER/LAVA, extracting via
//! `chunk_block`/`block_name`, merging
//! `postprocessing_positions`; every `block("minecraft:*")`
//! name in `surface_material_rule_impl` is in
//! [`BLOCK_NAMES`] (noise names `minecraft:surface*` are
//! not blocks). Hardened here without changing the caller
//! API: [`build_surface`] now rejects bad write bounds, a
//! degenerate generation context and rule block ids
//! outside [`BLOCK_NAMES`] (or an unbounded/cyclic rule
//! tree) BEFORE the vendored walk mutates the chunk or
//! compiles into the shared slot, so a rejected call
//! leaves both untouched for the caller's degraded
//! extraction; [`new_chunk`] rejects chunk coordinates
//! whose block origin would overflow `i32` (the caller
//! computes `cx * 16` itself); postprocessing dedup is
//! hash-based, not quadratic in fluid marks. Also fixed
//! a pass-3 test that built a chunk at `min_y = -60`:
//! vendored `Heightmap::new` requires `min_y % 16 == 0`,
//! so that chunk can never exist and the test could only
//! fail at construction. Still NOT verified: no cargo,
//! no phone test, no golden/BDS diff in this lane.
//!
//! PASS 5 VEIN TABLE (2026-12-16; grep, no cargo).
//! `features::horizon_large_ore_vein_rules` is caller-ready
//! but its contract (features.rs:1867-1879) names this lane:
//! the sentinel table did not carry the six large-vein
//! block names, so an `OreVein` rule built from them could
//! not be validated/written/extracted by this walk at all
//! ([`validate_rule`] would reject any id invented for
//! them). Ids 33..=38 now append copper_ore /
//! raw_copper_block / granite and deepslate_iron_ore /
//! raw_iron_block / tuff (existing ids 0..=32 unchanged,
//! so carving/terrain id assumptions hold), with
//! [`LARGE_COPPER_VEIN_IDS`]/[`LARGE_IRON_VEIN_IDS`] in the
//! [ore, raw, filler] order that builder takes. This does
//! NOT splice the veins into the production rule: that is
//! the worldgen integrator patch returned by this lane
//! (insert after above-preliminary-surface, before the
//! deepslate gradient, with `density::vein_samplers()`).
//! Until it lands the walk's output is unchanged.
//!
//! PASS 7 VEIN SPLICE (2026-12-16; grep, no cargo).
//! The pass-5/6 vein splice has landed: worldgen builds
//! the walk rule with `density.vein_samplers()` from the
//! same density graph and inserts
//! `features::horizon_large_ore_vein_rules` with
//! [`LARGE_COPPER_VEIN_IDS`]/[`LARGE_IRON_VEIN_IDS`]
//! after AbovePreliminarySurface, before the
//! bedrock/deepslate gradients (vanilla order). Census/
//! BDS diff + phone test still owed; no vein claim yet.
//!
//! PASS 6 CALLER + VALIDATION (2026-12-16; grep, no cargo).
//! Caller moved on from pass 3/4: `Gen::generate`
//! (`src/worldgen.rs`, 17,450 lines at audit) now fills
//! the staged chunk via `live48::terrain::fill_into`
//! (Horizon `fill_noise` over the live density grid +
//! aquifer, sentinel ids) when caves are on, and
//! `fill_into_no_caves` over the caves-off density root
//! when off (also the logged fill-error retry; partial
//! chunk discarded, fresh chunk refilled).
//! Still exactly one production `stage::build_surface(`
//! call site, still extracting via `chunk_block`/
//! `block_name` and merging `postprocessing_positions`.
//! The pass-5 vein splice has NOT landed: grep finds
//! `horizon_large_ore_vein_rules(` only at its definition
//! and its own features test, no worldgen caller, so no
//! large veins in output yet (features' contract comment
//! saying this table lacks the six names is stale; ids
//! 33..=38 are here). Hardened in-file: [`validate_rule`]
//! now also mirrors the vendored compile limits it
//! previously let through to a mid-prepare error -- rule
//! and condition nesting depth (vendored cap 256,
//! including `Reference`/`Not`/`BiomeTag` hops), biome/
//! noise/gradient identifier shape, noise thresholds
//! (NaN or min > max; infinities stay legal, production
//! uses `f64::INFINITY`), and `OreVein` fields
//! (`raw_ore_chance` finite in 0..=1, `positive_y`
//! ordered; vendored silently never/always places raw
//! ore or empties the vein otherwise). Rejection still
//! happens before the walk, chunk and shared slot
//! untouched. Still NOT verified: no cargo, no phone
//! test, no golden/BDS diff in this lane; source-live
//! is not fully live.
//!
//! DOUBLE-STAMP CHECK (pass 3, grep over `src/`):
//! - Exactly one production call site:
//!   `stage::build_surface(` in `Gen::generate`. No other
//!   `build_surface`/`build_surface_once` caller exists
//!   outside this file's tests.
//! - Extension hooks run only inside that walk: no
//!   `BedrockMaterialExtensions` use and no
//!   `.eroded_badlands(`/`.frozen_ocean(` call exists
//!   outside `src/live48/material_extensions.rs` itself
//!   (worldgen takes only its root/noises), so
//!   pillars/icebergs cannot stamp twice from both lanes.
//! - `grep -n iceberg src/worldgen.rs` hits only comments
//!   and the melt predicate: the local decorate_chunk
//!   iceberg disc is gone, as is the local
//!   top/filler/band/sandstone/deepslate/bedrock fill
//!   ladder (those branches live in the caller's
//!   `surface_material_rule_walk`).
//! - Remaining second-authority risk, honestly:
//!   `surface_profile`/`terrain_block_name` still exist
//!   in worldgen for single-block readers (decoration,
//!   tree/disk placement, structures terrain reads). They
//!   do not stamp the fill, but their answers can disagree
//!   with the staged chunk until those readers read it.
//!   The merged overlay (carvers/decoration/structures)
//!   still stamps after the walk and `freeze_top_layer`
//!   after that; that is the caller's order to split to
//!   vanilla (noise, surface, carvers, features), not a
//!   second surface walk.
//!
//! Vendored real API (what this wrapper actually calls):
//! `material_stage::build_surface_shared(chunk, rule,
//! shared, inputs, extensions)`. It walks every column of
//! a `TerrainChunk` descending Y from the `WorldSurfaceWg`
//! top, classifying air/fluid/solid through
//! `TerrainBlockStates`, maintaining stone_above (reset
//! by air, not fluid), stone_below, water_height, steep
//! gradient, surface depth/secondary and biome through
//! `MaterialSurfaceQueries`, and the minimum surface
//! level `floor(preliminary) + surface_depth - 8`. The
//! rule compiles once into `CompiledSurfaceRule`, reused
//! through `shared` (one slot per Gen/seed, never across
//! seeds). Extension hooks run inside the walk:
//! eroded-badlands pillars before the column's rule walk,
//! frozen-ocean icebergs after it, gated on
//! `biome(position)` at the column top (leave
//! `possible_biome_ids` at its default; a wrong hint
//! skips real pillars). Writes update the stage
//! heightmaps, fluid writes are marked postprocessing,
//! failures keep prior writes. `SurfaceInputs` needs the
//! generation context, the chunk `DensityVolume` (built
//! here from the chunk, as vendored `generator.rs` does),
//! the root positional, the queries, a preliminary LEVEL
//! sampler, a `SamplerContext`, and inclusive write
//! bounds inside the chunk.
//!
//! What this file adds is only the Bedrock boundary, no
//! rule evaluation of its own:
//! - [`BLOCK_NAMES`]: sentinel state table. Ids 0..=22
//!   keep the old `SURFACE_BLOCKS` order (0..=6 the clay
//!   bands Horizon's `Bandlands` returns directly); ids
//!   23.. are appended input/extension/rule states (air,
//!   void_air, deepslate, bedrock, sandstone,
//!   red_sandstone, lava, clay, moss_block,
//!   dripstone_block, then the six large-vein states
//!   33..=38, pass 5). Pass 3 re-checked the caller's
//!   walk rule: every `minecraft:*` block name it passes
//!   to `block_id` is in this table.
//! - [`sentinel_registry`]: a real Horizon `BlockRegistry`
//!   over that table (one default state per name), because
//!   `TerrainChunk::new` requires `minecraft:air` /
//!   `minecraft:void_air` defaults and validates writes.
//!   Classification by [`SentinelBlockStates`]: powder
//!   snow is solid for the walk but not motion-blocking;
//!   water/lava carry fluid and are not motion-blocking
//!   (heightmap predicates add fluid back where vanilla
//!   does).
//! - Chunk seeding/extraction ([`new_chunk`],
//!   [`seed_block`], [`chunk_block`],
//!   [`postprocessing_positions`]) and the walk entry
//!   points ([`build_surface`], [`build_surface_once`]).
//!   Pass 3: seeding/reading validate chunk-local x/z
//!   instead of silently wrapping through the vendored
//!   `& 15` local index, and postprocessing decode is
//!   correct for a `min_y` that is not a multiple of 16.
//! - [`PreliminaryLevelSampler`]: adapts an
//!   `Fn(x, z) -> i32` preliminary LEVEL to the
//!   `Arc<dyn DensitySampler>` the stage binds, clamped
//!   to -320..=320 (vanilla's `i32::MAX` no-surface
//!   sentinel, or a bogus `i32::MIN`, would wrap the
//!   minimum-level arithmetic). It re-scans per plane
//!   sample (16x16 per chunk, quart-snapped inside the
//!   scan); profile before optimising.

use std::sync::{Arc, OnceLock};

use horizon_core::{
    density::{DensitySampler, SampleError, SamplerContext},
    nbt::Tag,
    noise::DensityVolume,
    position::ChunkPos,
    random::{PositionalRandom, RandomSource},
};
use horizon_world::{
    heightmap::{HeightmapState, HeightmapType},
    registry::{BlockRegistry, BlockStateId},
    worldgen::{
        anchor::WorldGenerationContext,
        material_condition::{
            CompiledSurfaceRule, MaterialCondition, MaterialSurfaceQueries,
        },
        material_extensions::{ExtensionBlocks, ExtensionNoises, MaterialExtensions},
        material_stage::{build_surface_shared, SurfaceError, SurfaceInputs},
        terrain::{PreLightChunkStage, TerrainBlockStates, TerrainChunk, TerrainError},
    },
};

/// Re-exported so the integrator need not name `horizon-world`
/// for the rule/queries/extension types this boundary takes.
pub use horizon_world::worldgen::{
    material_condition::MaterialRule,
    material_extensions::MaterialExtensions as HorizonMaterialExtensions,
};

/// Overworld generation column this server targets
/// (Bedrock 1.21.50): min_y -64, height 384, sea level 63.
pub const MIN_Y: i32 = -64;
pub const HEIGHT: i32 = 384;
pub const MAX_Y: i32 = MIN_Y + HEIGHT - 1;
pub const SEA_LEVEL: i32 = 63;
pub const OVERWORLD_GENERATION: WorldGenerationContext =
    WorldGenerationContext::new(MIN_Y, HEIGHT, SEA_LEVEL);

/// Sentinel state table; index = `BlockStateId`. Ids 0..=22
/// keep the existing `SURFACE_BLOCKS` order in
/// `src/worldgen.rs` (0..=6 clay bands, in
/// `ClayBandBlocks` field order; plain terracotta is
/// `hardened_clay` and the full snow block is `snow` on
/// Bedrock). Ids 23.. are appended for the full walk;
/// 33..=38 are the large copper/iron vein states (pass 5),
/// appended so no existing id moves.
pub const BLOCK_NAMES: &[&str] = &[
    "minecraft:hardened_clay",      // 0 clay band
    "minecraft:orange_terracotta",  // 1 clay band
    "minecraft:yellow_terracotta",  // 2 clay band
    "minecraft:brown_terracotta",   // 3 clay band
    "minecraft:red_terracotta",     // 4 clay band
    "minecraft:white_terracotta",   // 5 clay band
    "minecraft:light_gray_terracotta", // 6 clay band
    "minecraft:grass_block",        // 7
    "minecraft:dirt",               // 8
    "minecraft:coarse_dirt",        // 9
    "minecraft:podzol",             // 10
    "minecraft:mycelium",           // 11
    "minecraft:mud",                // 12
    "minecraft:sand",               // 13
    "minecraft:red_sand",           // 14
    "minecraft:gravel",             // 15
    "minecraft:stone",              // 16
    "minecraft:snow",               // 17 full snow block
    "minecraft:powder_snow",        // 18
    "minecraft:packed_ice",         // 19
    "minecraft:ice",                // 20
    "minecraft:calcite",            // 21
    "minecraft:water",              // 22
    "minecraft:air",                // 23
    "minecraft:void_air",           // 24
    "minecraft:deepslate",          // 25
    "minecraft:bedrock",            // 26
    "minecraft:sandstone",          // 27
    "minecraft:red_sandstone",      // 28
    "minecraft:lava",               // 29
    "minecraft:clay",               // 30
    "minecraft:moss_block",         // 31
    "minecraft:dripstone_block",    // 32
    "minecraft:copper_ore",         // 33 large copper vein ore
    "minecraft:raw_copper_block",   // 34 large copper vein raw
    "minecraft:granite",            // 35 large copper vein filler
    "minecraft:deepslate_iron_ore", // 36 large iron vein ore
    "minecraft:raw_iron_block",     // 37 large iron vein raw
    "minecraft:tuff",               // 38 large iron vein filler
];

pub const STONE: BlockStateId = BlockStateId(16);
pub(crate) const SNOW: BlockStateId = BlockStateId(17);
pub(crate) const PACKED_ICE: BlockStateId = BlockStateId(19);
pub const WATER: BlockStateId = BlockStateId(22);
pub const AIR: BlockStateId = BlockStateId(23);
pub const VOID_AIR: BlockStateId = BlockStateId(24);
pub(crate) const DEEPSLATE: BlockStateId = BlockStateId(25);
pub(crate) const BEDROCK: BlockStateId = BlockStateId(26);
pub(crate) const SANDSTONE: BlockStateId = BlockStateId(27);
pub(crate) const RED_SANDSTONE: BlockStateId = BlockStateId(28);
pub const LAVA: BlockStateId = BlockStateId(29);
pub(crate) const COPPER_ORE: BlockStateId = BlockStateId(33);
pub(crate) const RAW_COPPER_BLOCK: BlockStateId = BlockStateId(34);
pub(crate) const GRANITE: BlockStateId = BlockStateId(35);
pub(crate) const DEEPSLATE_IRON_ORE: BlockStateId = BlockStateId(36);
pub(crate) const RAW_IRON_BLOCK: BlockStateId = BlockStateId(37);
pub(crate) const TUFF: BlockStateId = BlockStateId(38);

/// Large-vein sentinel ids in the [ore, raw-ore, filler]
/// order `features::horizon_large_ore_vein_rules` takes
/// (its `LARGE_COPPER_VEIN_BLOCKS`/`LARGE_IRON_VEIN_BLOCKS`
/// name lists, same order). The integrator passes these
/// verbatim; no second name->id lookup in worldgen.
pub const LARGE_COPPER_VEIN_IDS: [BlockStateId; 3] =
    [COPPER_ORE, RAW_COPPER_BLOCK, GRANITE];
pub const LARGE_IRON_VEIN_IDS: [BlockStateId; 3] =
    [DEEPSLATE_IRON_ORE, RAW_IRON_BLOCK, TUFF];

/// Sentinel id for a Bedrock block name, if this stage can
/// read or write it. Rule construction should use this (or
/// the constants above) instead of a second local table.
pub fn block_id(name: &str) -> Option<BlockStateId> {
    BLOCK_NAMES
        .iter()
        .position(|&n| n == name)
        .map(|i| BlockStateId(i as u32))
}

/// Bedrock block name for a sentinel id, for extraction
/// into Bedrock runtime ids. `None` is a bug in the caller
/// (the registry only contains [`BLOCK_NAMES`]).
pub fn block_name(id: BlockStateId) -> Option<&'static str> {
    BLOCK_NAMES.get(id.0 as usize).copied()
}

/// Heightmap/walk classification of one sentinel state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SentinelState(pub u32);

impl HeightmapState for SentinelState {
    fn is_air(self) -> bool {
        self.0 == AIR.0 || self.0 == VOID_AIR.0
    }
    fn is_air_block(self) -> bool {
        self.0 == AIR.0
    }
    fn has_fluid(self) -> bool {
        self.0 == WATER.0 || self.0 == LAVA.0
    }
    fn blocks_motion_in_heightmap(self) -> bool {
        // Solid blocks except powder snow (entities sink
        // through it) and the fluids (heightmap predicates
        // add fluid back for MotionBlocking). Unknown ids
        // classify solid, matching vendored generator's
        // default; the registry rejects writing them anyway.
        !self.is_air() && !self.has_fluid() && self.0 != 18
    }
    fn blocks_motion_in_heightmap_no_leaves(self) -> bool {
        self.blocks_motion_in_heightmap()
    }
}

/// `TerrainBlockStates` over [`BLOCK_NAMES`].
#[derive(Clone, Copy, Debug, Default)]
pub struct SentinelBlockStates;

impl TerrainBlockStates for SentinelBlockStates {
    type State = SentinelState;
    fn heightmap_state(&self, id: BlockStateId) -> SentinelState {
        SentinelState(id.0)
    }
}

/// The one immutable registry over [`BLOCK_NAMES`], built
/// once. `TerrainChunk` borrows it; `'static` keeps chunk
/// construction free of registry plumbing in `Gen`.
pub(crate) fn sentinel_registry() -> &'static BlockRegistry {
    static REGISTRY: OnceLock<BlockRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let states = BLOCK_NAMES
            .iter()
            .map(|name| Tag::compound([("id", Tag::String((*name).into()))]))
            .collect::<Vec<_>>();
        let defaults: Vec<(&str, Tag)> = BLOCK_NAMES
            .iter()
            .enumerate()
            .map(|(id, name)| (*name, Tag::Int(id as i32)))
            .collect::<Vec<_>>();
        BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(horizon_world::DATA_VERSION)),
            ("states", Tag::List(states)),
            ("defaults", Tag::compound(defaults)),
        ]))
        .expect("sentinel block registry is well-formed")
    })
}

/// A terrain chunk in sentinel states, ready to seed and
/// walk. Stage is `Biomes`, as vendored `generator.rs`
/// sets it before the surface stage; the walk primes
/// `WorldSurfaceWg` itself.
pub type SurfaceChunk = TerrainChunk<'static, SentinelBlockStates>;

#[derive(Debug)]
pub enum SurfaceStageError {
    Surface(SurfaceError),
    Terrain(TerrainError),
    /// A state outside [`BLOCK_NAMES`] was seeded, or the
    /// rule would write one.
    InvalidBlock(BlockStateId),
    /// Write bounds / volume outside the chunk, a chunk
    /// coordinate whose block origin overflows `i32`, or
    /// a degenerate generation context.
    InvalidBounds,
    /// Rule tree too large / cyclic to validate safely.
    InvalidRule(&'static str),
}

impl std::fmt::Display for SurfaceStageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for SurfaceStageError {}
impl From<SurfaceError> for SurfaceStageError {
    fn from(e: SurfaceError) -> Self {
        Self::Surface(e)
    }
}
impl From<TerrainError> for SurfaceStageError {
    fn from(e: TerrainError) -> Self {
        Self::Terrain(e)
    }
}

/// Fresh all-air chunk at (`cx`, `cz`) over `min_y..min_y+height`.
/// `min_y`/`height` must satisfy the vendored heightmap
/// bounds (multiples of 16, `min_y` in -2032..=2031,
/// height in 16..=4064, top at most 2032) or construction
/// errors. Chunk coordinates whose block origin
/// (`cx * 16 ..= cx * 16 + 15`) would overflow `i32` are
/// rejected here instead of wrapping in the noise volume
/// / postprocessing decode (the caller computes `cx * 16`
/// itself and would panic in debug / wrap in release).
pub fn new_chunk(cx: i32, cz: i32, min_y: i32, height: i32) -> Result<SurfaceChunk, SurfaceStageError> {
    let origin_ok = |c: i32| {
        i64::from(c) * 16 >= i64::from(i32::MIN)
            && i64::from(c) * 16 + 15 <= i64::from(i32::MAX)
    };
    if !origin_ok(cx) || !origin_ok(cz) {
        return Err(SurfaceStageError::InvalidBounds);
    }
    let mut chunk = TerrainChunk::new(
        ChunkPos::new(cx, cz),
        min_y,
        height,
        sentinel_registry(),
        SentinelBlockStates,
    )?;
    chunk.set_generation_stage(PreLightChunkStage::Biomes);
    Ok(chunk)
}

/// Fresh all-air overworld chunk (MIN_Y..=MAX_Y).
pub fn new_overworld_chunk(cx: i32, cz: i32) -> Result<SurfaceChunk, SurfaceStageError> {
    new_chunk(cx, cz, MIN_Y, HEIGHT)
}

/// Seed one input cell (noise/aquifer result) before the
/// walk. `lx`/`lz` are chunk-local 0..16, `y` absolute.
/// Air need not be seeded. Heightmaps are deliberately not
/// maintained here; the walk primes what it reads.
pub fn seed_block(
    chunk: &mut SurfaceChunk,
    lx: i32,
    y: i32,
    lz: i32,
    id: BlockStateId,
) -> Result<(), SurfaceStageError> {
    if block_name(id).is_none() {
        return Err(SurfaceStageError::InvalidBlock(id));
    }
    // The vendored local index masks x/z with `& 15`, so an
    // out-of-local seed would silently wrap into the wrong
    // column; reject it (and out-of-height y) instead.
    if !(0..16).contains(&lx)
        || !(0..16).contains(&lz)
        || i64::from(y) < i64::from(chunk.min_y())
        || i64::from(y) >= i64::from(chunk.min_y()) + i64::from(chunk.height())
    {
        return Err(SurfaceStageError::InvalidBounds);
    }
    chunk.set_block_raw(lx, y, lz, id)?;
    Ok(())
}

/// Read one cell after the walk (`lx`/`lz` local, `y`
/// absolute; outside the height reads void air).
pub fn chunk_block(chunk: &SurfaceChunk, lx: i32, y: i32, lz: i32) -> BlockStateId {
    // Same `& 15` wrap hazard as seeding: an out-of-local
    // read is void air, never a wrapped neighbour column.
    if !(0..16).contains(&lx) || !(0..16).contains(&lz) {
        return VOID_AIR;
    }
    chunk.block(lx, y, lz)
}

/// World positions the walk marked for fluid
/// postprocessing (fluid writes), in section order,
/// deduplicated. The integrator merges these into the
/// same fluid-update queue aquifer boundary fluids use;
/// dropping them leaves surface water/lava un-ticked.
pub fn postprocessing_positions(chunk: &SurfaceChunk) -> Vec<(i32, i32, i32)> {
    let pos = chunk.position();
    // Hash dedup, first-occurrence order kept: a fluid-heavy
    // chunk can carry tens of thousands of marks, where a
    // linear `contains` scan per mark is quadratic.
    let total: usize = chunk.postprocessing().iter().map(Vec::len).sum();
    let mut seen = std::collections::HashSet::with_capacity(total);
    let mut out = Vec::new();
    for (section, marks) in chunk.postprocessing().iter().enumerate() {
        for &mark in marks {
            let x = pos.x.wrapping_shl(4) + i32::from(mark & 15);
            // Marks store `y & 15`, not the offset within the
            // section; the two differ when min_y is not a
            // multiple of 16, so rotate back from the section
            // base instead of adding the raw nibble. (Chunk
            // construction currently requires a multiple-of-16
            // min_y, so this is defence, not a live path.)
            let base = chunk.min_y() + section as i32 * 16;
            let y = base + ((i32::from((mark >> 4) & 15) - (base & 15)) & 15);
            let z = pos.z.wrapping_shl(4) + i32::from((mark >> 8) & 15);
            if seen.insert((x, y, z)) {
                out.push((x, y, z));
            }
        }
    }
    out
}

/// Extension hooks bound as vendored `generator.rs` binds
/// them, over sentinel blocks: default stone (pillar
/// writes are pre-surface stone the rule then skins),
/// water, packed ice, full snow block. `sea_level` is
/// clamped to the heightmap-representable -2032..=2032 so
/// a bogus caller value cannot wrap the iceberg column
/// arithmetic; the production caller passes 63.
pub fn extensions<P: PositionalRandom>(
    root: P,
    noises: ExtensionNoises,
    sea_level: i32,
) -> MaterialExtensions<P> {
    MaterialExtensions::new(
        root,
        ExtensionBlocks {
            default: STONE,
            water: WATER,
            packed_ice: PACKED_ICE,
            snow: SNOW,
        },
        noises,
        sea_level.clamp(-2032, 2032),
    )
}

/// Preliminary-surface LEVEL as a density sampler: sample
/// at (x, y, z) is `level(x, z)` clamped to -320..=320
/// (see header for why the clamp is load-bearing). The
/// closure must be
/// the real preliminary scan, not a column height: the
/// stage derives the minimum surface level from it and
/// AbovePreliminarySurface branches on it.
pub struct PreliminaryLevelSampler<F> {
    level: F,
}

impl<F> PreliminaryLevelSampler<F> {
    pub fn new(level: F) -> Self {
        Self { level }
    }
    pub fn arc(level: F) -> Arc<dyn DensitySampler>
    where
        F: Fn(i32, i32) -> i32 + Send + Sync + 'static,
    {
        Arc::new(Self::new(level))
    }
}

impl<F> std::fmt::Debug for PreliminaryLevelSampler<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreliminaryLevelSampler").finish()
    }
}

impl<F: Fn(i32, i32) -> i32 + Send + Sync> DensitySampler for PreliminaryLevelSampler<F> {
    fn sample_value(
        &self,
        _context: &mut SamplerContext,
        position: [i32; 3],
    ) -> Result<f32, SampleError> {
        Ok((self.level)(position[0], position[2]).clamp(-320, 320) as f32)
    }
}

/// Compiled-rule cache slot: one per generation worker /
/// seed, starts `None`, filled by the first chunk. The
/// vendored cache is keyed by generation context only,
/// NOT by rule identity: reusing a filled slot with a
/// different rule (same generation) silently walks the
/// cached rule. Reset the slot to `None` whenever the
/// rule or seed changes; the production caller keeps one
/// rule per `Gen`, so it never re-keys.
pub type SharedSurfaceRule<R> = Option<CompiledSurfaceRule<R>>;

/// Everything one chunk's walk needs besides the chunk,
/// the rule, the shared compiled rule and the extensions.
/// Mirrors vendored `SurfaceInputs` minus the noise
/// volume, which is derived from the chunk (see header).
pub struct SurfaceStageInputs<'a, R: RandomSource, S: MaterialSurfaceQueries> {
    pub generation: WorldGenerationContext,
    pub root: R::Positional,
    pub surface: S,
    pub preliminary_surface: Arc<dyn DensitySampler>,
    pub density_context: &'a mut SamplerContext,
    /// Inclusive write bounds, inside the chunk height.
    pub write_min_y: i32,
    pub write_max_y: i32,
}

/// Vendored compile caps (`CompiledRule::compile` /
/// `Compiled::compile` in horizon-world): nesting depth
/// and total rule nodes. Mirrored here so a rule the
/// vendored compiler would reject -- or silently
/// mis-place, for `OreVein` fields -- is refused at this
/// boundary, before the walk, with chunk and shared slot
/// untouched, instead of as a prepare error the caller
/// can only log and extract unskinned terrain from.
const MAX_RULE_DEPTH: usize = 256;
const MAX_RULE_NODES: usize = 65_536;

/// Identifier shape the vendored compiler accepts, owned by
/// horizon-core `Identifier::parse`: optional `namespace:` (empty
/// means minecraft), then a path; lowercase/digit/`_.-`, plus `/`
/// in the path, and the `..` namespace refused as vanilla refuses it.
fn valid_identifier(name: &str) -> bool {
    horizon_core::identifier::Identifier::parse(name).is_ok()
}

/// Validate one condition tree at vendored compile depth
/// `depth` (the owning rule node compiles its condition
/// at depth + 1). Iterative, sharing the caller's visit
/// budget, so a cyclic condition `Reference` errors
/// instead of recursing forever.
fn validate_condition(
    condition: &MaterialCondition,
    depth: usize,
    visited: &mut usize,
) -> Result<(), SurfaceStageError> {
    let mut stack: Vec<(&MaterialCondition, usize)> = vec![(condition, depth)];
    while let Some((node, depth)) = stack.pop() {
        *visited += 1;
        if *visited > MAX_RULE_NODES {
            return Err(SurfaceStageError::InvalidRule(
                "rule tree exceeds node cap (cyclic Reference?)",
            ));
        }
        if depth >= MAX_RULE_DEPTH {
            return Err(SurfaceStageError::InvalidRule(
                "material condition depth exceeds vendored cap",
            ));
        }
        match node {
            MaterialCondition::Not(inner) => stack.push((inner, depth + 1)),
            MaterialCondition::Reference(reference) => {
                stack.push((reference.value(), depth + 1));
            }
            MaterialCondition::BiomeTag(tag) => {
                // Vendored recompiles the tag as a Biome
                // condition one level deeper.
                if depth + 1 >= MAX_RULE_DEPTH {
                    return Err(SurfaceStageError::InvalidRule(
                        "material condition depth exceeds vendored cap",
                    ));
                }
                if !tag.members().iter().all(|name| valid_identifier(name)) {
                    return Err(SurfaceStageError::InvalidRule(
                        "biome tag member is not a valid identifier",
                    ));
                }
            }
            MaterialCondition::Biome(names) => {
                if !names.iter().all(|name| valid_identifier(name)) {
                    return Err(SurfaceStageError::InvalidRule(
                        "biome name is not a valid identifier",
                    ));
                }
            }
            MaterialCondition::NoiseThreshold { noise, min, max, .. } => {
                if !valid_identifier(noise) {
                    return Err(SurfaceStageError::InvalidRule(
                        "noise name is not a valid identifier",
                    ));
                }
                // NaN compares false against every sample
                // and min > max matches nothing: both are
                // silent never-match branches, not rules.
                // Infinities are legal (production thresholds
                // use f64::INFINITY as the open end).
                if min.is_nan() || max.is_nan() || min > max {
                    return Err(SurfaceStageError::InvalidRule(
                        "noise threshold is NaN or inverted",
                    ));
                }
            }
            MaterialCondition::VerticalGradient { random_name, .. } => {
                if !valid_identifier(random_name) {
                    return Err(SurfaceStageError::InvalidRule(
                        "gradient random name is not a valid identifier",
                    ));
                }
            }
            MaterialCondition::Hole
            | MaterialCondition::Steep
            | MaterialCondition::Temperature
            | MaterialCondition::AbovePreliminarySurface
            | MaterialCondition::YAbove { .. }
            | MaterialCondition::Water { .. }
            | MaterialCondition::StoneDepth { .. } => {}
        }
    }
    Ok(())
}

/// Every block id the rule can write must be a sentinel
/// state, checked before the walk: an out-of-table id
/// would otherwise fail mid-walk at the registry write,
/// after earlier columns were already skinned (the caller
/// then extracts a half-walked chunk). Iterative with
/// visit and depth caps mirroring vendored compilation,
/// so a cyclic `Reference` rule errors instead of
/// recursing forever in validation or compilation.
/// The production rule is a few hundred nodes, shallow.
fn validate_rule(rule: &MaterialRule) -> Result<(), SurfaceStageError> {
    let mut stack: Vec<(&MaterialRule, usize)> = vec![(rule, 0)];
    let mut visited = 0usize;
    while let Some((node, depth)) = stack.pop() {
        visited += 1;
        if visited > MAX_RULE_NODES {
            return Err(SurfaceStageError::InvalidRule(
                "rule tree exceeds node cap (cyclic Reference?)",
            ));
        }
        if depth >= MAX_RULE_DEPTH {
            return Err(SurfaceStageError::InvalidRule(
                "material rule depth exceeds vendored cap",
            ));
        }
        match node {
            MaterialRule::Block(id) => {
                if block_name(*id).is_none() {
                    return Err(SurfaceStageError::InvalidBlock(*id));
                }
            }
            MaterialRule::Reference(inner) => stack.push((inner, depth + 1)),
            MaterialRule::OreVein {
                ore,
                raw_ore,
                filler,
                raw_ore_chance,
                positive_y,
                ..
            } => {
                for id in [*ore, *raw_ore, *filler] {
                    if block_name(id).is_none() {
                        return Err(SurfaceStageError::InvalidBlock(id));
                    }
                }
                // Vendored rolls `next_float() < chance`
                // unchecked: NaN/negative never places raw
                // ore, > 1 always does, and an inverted
                // positive_y silently empties the vein in
                // specialisation. None of those is a rule
                // anyone meant to splice in.
                if !raw_ore_chance.is_finite() || !(0.0..=1.0).contains(raw_ore_chance) {
                    return Err(SurfaceStageError::InvalidRule(
                        "ore vein raw_ore_chance outside 0..=1",
                    ));
                }
                if positive_y[0] > positive_y[1] {
                    return Err(SurfaceStageError::InvalidRule(
                        "ore vein positive_y is inverted",
                    ));
                }
            }
            MaterialRule::Sequence(rules) => {
                stack.extend(rules.iter().map(|rule| (rule, depth + 1)));
            }
            MaterialRule::Condition { if_true, then_run } => {
                validate_condition(if_true, depth + 1, &mut visited)?;
                stack.push((then_run, depth + 1));
            }
            // Bandlands writes the clay bands, ids 0..=6.
            MaterialRule::Bandlands => {}
        }
    }
    Ok(())
}

/// Run the full vendored surface walk over a seeded chunk:
/// every column, descending Y, rule + extension hooks,
/// heightmaps and fluid postprocessing maintained by
/// Horizon. This is the replacement for the top/filler
/// two-point evaluation; there is no local fallback.
pub fn build_surface<R: RandomSource, S: MaterialSurfaceQueries>(
    chunk: &mut SurfaceChunk,
    rule: &MaterialRule,
    shared: &mut SharedSurfaceRule<R>,
    inputs: SurfaceStageInputs<'_, R, S>,
    extensions: &MaterialExtensions<R::Positional>,
) -> Result<(), SurfaceStageError>
where
    R::Positional: Clone,
{
    // Reject caller-contract violations before the vendored
    // walk mutates the chunk or compiles into `shared`: on
    // these errors both are untouched, so the caller can
    // extract the seeded terrain and reuse the slot. (The
    // vendored walk also checks write bounds, but only
    // after this boundary has handed it the chunk; the
    // generation/rule checks are this file's alone. A
    // generation context differing from the chunk bounds
    // is NOT rejected: vanilla's flat-world context does
    // exactly that.)
    let chunk_min = i64::from(chunk.min_y());
    let chunk_max = chunk_min + i64::from(chunk.height()) - 1;
    if inputs.write_min_y > inputs.write_max_y
        || i64::from(inputs.write_min_y) < chunk_min
        || i64::from(inputs.write_max_y) > chunk_max
        || inputs.generation.height <= 0
        || inputs
            .generation
            .min_y
            .checked_add(inputs.generation.height)
            .is_none()
    {
        return Err(SurfaceStageError::InvalidBounds);
    }
    validate_rule(rule)?;
    let pos = chunk.position();
    let noise_volume = DensityVolume::new(
        [16, chunk.height(), 16],
        [pos.x.wrapping_shl(4), chunk.min_y(), pos.z.wrapping_shl(4)],
        [1; 3],
    )
    .map_err(|_| SurfaceStageError::InvalidBounds)?;
    build_surface_shared(
        chunk,
        rule,
        shared,
        SurfaceInputs {
            generation: inputs.generation,
            noise_volume,
            root: inputs.root,
            surface: inputs.surface,
            preliminary_surface: inputs.preliminary_surface,
            density_context: inputs.density_context,
            write_min_y: inputs.write_min_y,
            write_max_y: inputs.write_max_y,
        },
        extensions,
    )?;
    // The walk primes WorldSurfaceWg; assert the contract
    // the extractor/height logic relies on rather than
    // re-deriving tops locally.
    debug_assert!(chunk.heightmap(HeightmapType::WorldSurfaceWg).is_some());
    Ok(())
}

/// [`build_surface`] compiling the rule fresh for one
/// chunk. Production generation should keep a
/// [`SharedSurfaceRule`] per worker instead; this exists
/// for tests and one-off chunks.
#[cfg(all(test, feature = "g4-tests"))]
pub fn build_surface_once<R: RandomSource, S: MaterialSurfaceQueries>(
    chunk: &mut SurfaceChunk,
    rule: &MaterialRule,
    inputs: SurfaceStageInputs<'_, R, S>,
    extensions: &MaterialExtensions<R::Positional>,
) -> Result<(), SurfaceStageError>
where
    R::Positional: Clone,
{
    let mut shared = None;
    build_surface(chunk, rule, &mut shared, inputs, extensions)
}

#[cfg(all(test, feature = "g4-tests"))]
mod tests {
    use super::*;
    use horizon_core::{
        noise::{NanRange, Noise},
        position::BlockPos,
        random::LegacyRandom,
    };
    use horizon_world::worldgen::material_condition::{
        MaterialCondition, MaterialRuleError,
    };

    #[test]
    fn sentinel_table_keeps_existing_ids_and_registry_defaults() {
        // Ids 0..=22 are the live SURFACE_BLOCKS order; the
        // clay bands Horizon returns directly are 0..=6.
        assert_eq!(BLOCK_NAMES[0], "minecraft:hardened_clay");
        assert_eq!(BLOCK_NAMES[6], "minecraft:light_gray_terracotta");
        assert_eq!(BLOCK_NAMES[7], "minecraft:grass_block");
        assert_eq!(BLOCK_NAMES[16], "minecraft:stone");
        assert_eq!(BLOCK_NAMES[22], "minecraft:water");
        assert_eq!(block_id("minecraft:stone"), Some(STONE));
        assert_eq!(block_name(WATER), Some("minecraft:water"));
        assert_eq!(block_id("minecraft:netherrack"), None);
        let registry = sentinel_registry();
        assert_eq!(registry.len(), BLOCK_NAMES.len());
        assert_eq!(registry.default_state("minecraft:air"), Some(AIR));
        assert_eq!(registry.default_state("minecraft:void_air"), Some(VOID_AIR));
        for (i, name) in BLOCK_NAMES.iter().enumerate() {
            assert_eq!(
                registry.default_state(name),
                Some(BlockStateId(i as u32)),
                "{name}"
            );
        }
    }

    #[test]
    fn sentinel_classification_air_fluid_solid() {
        let props = SentinelBlockStates;
        let state = |id| props.heightmap_state(id);
        assert!(state(AIR).is_air() && state(AIR).is_air_block());
        assert!(state(VOID_AIR).is_air() && !state(VOID_AIR).is_air_block());
        assert!(state(WATER).has_fluid() && !state(WATER).blocks_motion_in_heightmap());
        assert!(state(LAVA).has_fluid());
        assert!(state(STONE).blocks_motion_in_heightmap());
        // Powder snow: solid for the walk, not motion-blocking.
        let powder = block_id("minecraft:powder_snow").unwrap();
        assert!(!state(powder).is_air() && !state(powder).has_fluid());
        assert!(!state(powder).blocks_motion_in_heightmap());
    }

    #[derive(Debug)]
    struct ConstNoise(f32);
    impl Noise for ConstNoise {
        fn range(&self) -> Result<[f32; 2], NanRange> {
            Ok([self.0, self.0])
        }
        fn get2(&self, _: f64, _: f64) -> f32 {
            self.0
        }
        fn get3(&self, _: f64, _: f64, _: f64) -> f32 {
            self.0
        }
    }

    fn test_extensions(
        root: <LegacyRandom as RandomSource>::Positional,
    ) -> MaterialExtensions<<LegacyRandom as RandomSource>::Positional> {
        let noise: Arc<dyn Noise> = Arc::new(ConstNoise(0.0));
        extensions(
            root,
            ExtensionNoises {
                badlands_surface: Arc::clone(&noise),
                badlands_pillar: Arc::clone(&noise),
                badlands_roof: Arc::clone(&noise),
                iceberg_surface: Arc::clone(&noise),
                iceberg_pillar: Arc::clone(&noise),
                iceberg_roof: Arc::clone(&noise),
            },
            0,
        )
    }

    /// Plains everywhere, surface depth 3: under_floor then
    /// covers stone_above <= 1 + 3, i.e. top + 3 filler.
    struct PlainsQueries;
    impl MaterialSurfaceQueries for PlainsQueries {
        fn biome(&mut self, _: BlockPos) -> Result<Option<Arc<str>>, MaterialRuleError> {
            Ok(Some(Arc::from("minecraft:plains")))
        }
        fn surface_depth(&mut self, _: i32, _: i32) -> i32 {
            3
        }
        fn surface_secondary(&mut self, _: i32, _: i32) -> f64 {
            0.0
        }
    }

    fn grass_over_dirt_rule() -> MaterialRule {
        let stone_depth = |add_surface_depth| MaterialCondition::StoneDepth {
            offset: 0,
            add_surface_depth,
            secondary_depth_range: 0,
            ceiling: false,
        };
        MaterialRule::Sequence(vec![
            MaterialRule::Condition {
                if_true: stone_depth(false),
                then_run: Box::new(MaterialRule::Block(
                    block_id("minecraft:grass_block").unwrap(),
                )),
            },
            MaterialRule::Condition {
                if_true: stone_depth(true),
                then_run: Box::new(MaterialRule::Block(
                    block_id("minecraft:dirt").unwrap(),
                )),
            },
        ])
    }

    /// The full walk, not top/filler: a cave air gap splits
    /// the column into two solid runs and BOTH get a grass
    /// floor with depth-many dirt under it, stone below
    /// that. The old two-point evaluation could only ever
    /// skin the column top.
    #[test]
    fn full_walk_skins_every_solid_run_not_just_column_top() {
        let mut chunk = new_chunk(0, 0, -64, 128).unwrap();
        for lx in 0..16 {
            for lz in 0..16 {
                for y in -64..=0 {
                    seed_block(&mut chunk, lx, y, lz, STONE).unwrap();
                }
                // Air gap y=1..=4 (cave), solid run above it.
                for y in 5..=10 {
                    seed_block(&mut chunk, lx, y, lz, STONE).unwrap();
                }
            }
        }
        let root = LegacyRandom::new(99).fork_positional();
        let extensions = test_extensions(root);
        let mut context = SamplerContext::default();
        let mut shared: SharedSurfaceRule<LegacyRandom> = None;
        build_surface(
            &mut chunk,
            &grass_over_dirt_rule(),
            &mut shared,
            SurfaceStageInputs::<LegacyRandom, PlainsQueries> {
                generation: WorldGenerationContext::new(-64, 128, 0),
                root,
                surface: PlainsQueries,
                preliminary_surface: PreliminaryLevelSampler::arc(|_, _| -100),
                density_context: &mut context,
                write_min_y: -64,
                write_max_y: 63,
            },
            &extensions,
        )
        .unwrap();
        assert!(shared.is_some(), "rule compiled into the shared slot");
        let grass = block_id("minecraft:grass_block").unwrap();
        let dirt = block_id("minecraft:dirt").unwrap();
        for (lx, lz) in [(0, 0), (15, 15), (3, 11)] {
            assert_eq!(chunk_block(&chunk, lx, 10, lz), grass);
            for y in 7..=9 {
                assert_eq!(chunk_block(&chunk, lx, y, lz), dirt, "y={y}");
            }
            for y in 5..=6 {
                assert_eq!(chunk_block(&chunk, lx, y, lz), STONE, "y={y}");
            }
            for y in 1..=4 {
                assert_eq!(chunk_block(&chunk, lx, y, lz), AIR, "y={y}");
            }
            assert_eq!(chunk_block(&chunk, lx, 0, lz), grass);
            for y in -3..=-1 {
                assert_eq!(chunk_block(&chunk, lx, y, lz), dirt, "y={y}");
            }
            assert_eq!(chunk_block(&chunk, lx, -4, lz), STONE);
            assert_eq!(chunk_block(&chunk, lx, 11, lz), AIR);
        }
    }

    #[test]
    fn preliminary_sampler_caps_no_surface_sentinel() {
        let sampler = PreliminaryLevelSampler::new(|_, _| i32::MAX);
        let mut context = SamplerContext::default();
        assert_eq!(sampler.sample_value(&mut context, [8, 0, -8]).unwrap(), 320.0);
        let sampler = PreliminaryLevelSampler::new(|x, z| x + z);
        assert_eq!(sampler.sample_value(&mut context, [8, 99, -8]).unwrap(), 0.0);
        let sampler = PreliminaryLevelSampler::new(|_, _| i32::MIN);
        assert_eq!(sampler.sample_value(&mut context, [8, 0, -8]).unwrap(), -320.0);
    }

    #[test]
    fn invalid_seed_and_write_bounds_are_errors_not_panics() {
        let mut chunk = new_chunk(0, 0, -64, 128).unwrap();
        assert!(matches!(
            seed_block(&mut chunk, 0, 0, 0, BlockStateId(999)),
            Err(SurfaceStageError::InvalidBlock(_))
        ));
        // Out-of-local seeds must not wrap into column 0/15,
        // and out-of-height seeds are errors, not writes.
        for (lx, y, lz) in [(16, 0, 0), (-1, 0, 0), (0, 0, 16), (0, 64, 0), (0, -65, 0)] {
            assert!(matches!(
                seed_block(&mut chunk, lx, y, lz, STONE),
                Err(SurfaceStageError::InvalidBounds)
            ), "seed {lx},{y},{lz}");
        }
        assert_eq!(chunk_block(&chunk, 0, 0, 0), AIR);
        assert_eq!(chunk_block(&chunk, 16, 0, 0), VOID_AIR);
        assert_eq!(chunk_block(&chunk, 0, 0, -1), VOID_AIR);
        let root = LegacyRandom::new(1).fork_positional();
        let extensions = test_extensions(root);
        let mut context = SamplerContext::default();
        let result = build_surface_once(
            &mut chunk,
            &MaterialRule::Block(STONE),
            SurfaceStageInputs::<LegacyRandom, PlainsQueries> {
                generation: WorldGenerationContext::new(-64, 128, 0),
                root,
                surface: PlainsQueries,
                preliminary_surface: PreliminaryLevelSampler::arc(|_, _| 0),
                density_context: &mut context,
                write_min_y: -65,
                write_max_y: 63,
            },
            &extensions,
        );
        assert!(result.is_err());
    }

    #[test]
    fn postprocessing_positions_decode_world_coords() {
        let mut chunk = new_chunk(2, -1, -64, 128).unwrap();
        chunk.mark_postprocessing(3, 10, 5);
        chunk.mark_postprocessing(3, 10, 5);
        chunk.mark_postprocessing(0, -64, 15);
        // Section order, not insertion order: marks are stored
        // per section (y=-64 is section 0, y=10 section 4), so
        // cross-section insertion order is unrecoverable and
        // is not the contract; the duplicate collapses.
        assert_eq!(
            postprocessing_positions(&chunk),
            vec![(32, -64, -1), (35, 10, -11)]
        );
        // min_y not a multiple of 16 cannot be constructed:
        // vendored Heightmap::new rejects it, so the odd
        // decode path in postprocessing_positions is
        // defence only. Pin that instead of building the
        // impossible chunk (pass-3 test did, and could only
        // fail at construction).
        assert!(new_chunk(0, 0, -60, 128).is_err());
        assert!(new_chunk(0, 0, -64, 120).is_err());
        assert!(new_chunk(0, 0, -64, 0).is_err());
    }

    #[test]
    fn sentinel_table_unique_and_constants_match_names() {
        // A duplicated name would make block_id/block_name
        // ambiguous and collide in the registry defaults.
        for (i, name) in BLOCK_NAMES.iter().enumerate() {
            assert!(name.starts_with("minecraft:"), "{name}");
            assert_eq!(block_id(name), Some(BlockStateId(i as u32)), "{name}");
            assert_eq!(block_name(BlockStateId(i as u32)), Some(*name));
        }
        for (id, name) in [
            (STONE, "minecraft:stone"),
            (SNOW, "minecraft:snow"),
            (PACKED_ICE, "minecraft:packed_ice"),
            (WATER, "minecraft:water"),
            (AIR, "minecraft:air"),
            (VOID_AIR, "minecraft:void_air"),
            (DEEPSLATE, "minecraft:deepslate"),
            (BEDROCK, "minecraft:bedrock"),
            (SANDSTONE, "minecraft:sandstone"),
            (RED_SANDSTONE, "minecraft:red_sandstone"),
            (LAVA, "minecraft:lava"),
            (COPPER_ORE, "minecraft:copper_ore"),
            (RAW_COPPER_BLOCK, "minecraft:raw_copper_block"),
            (GRANITE, "minecraft:granite"),
            (DEEPSLATE_IRON_ORE, "minecraft:deepslate_iron_ore"),
            (RAW_IRON_BLOCK, "minecraft:raw_iron_block"),
            (TUFF, "minecraft:tuff"),
        ] {
            assert_eq!(block_id(name), Some(id), "{name}");
        }
        assert_eq!(block_name(BlockStateId(BLOCK_NAMES.len() as u32)), None);
        assert_eq!(block_id("stone"), None);
        assert_eq!(block_id(""), None);
    }

    #[test]
    fn extreme_chunk_coords_rejected_not_wrapped() {
        // Block origin cx*16..=cx*16+15 must fit i32.
        assert!(matches!(
            new_chunk(i32::MAX / 16 + 1, 0, -64, 16),
            Err(SurfaceStageError::InvalidBounds)
        ));
        assert!(matches!(
            new_chunk(0, i32::MIN / 16 - 1, -64, 16),
            Err(SurfaceStageError::InvalidBounds)
        ));
        assert!(new_chunk(i32::MAX / 16, i32::MIN / 16, -64, 16).is_ok());
        // Reads outside the height are void air, never a wrap.
        let chunk = new_chunk(0, 0, -64, 128).unwrap();
        assert_eq!(chunk_block(&chunk, 0, 64, 0), VOID_AIR);
        assert_eq!(chunk_block(&chunk, 0, -65, 0), VOID_AIR);
        assert_eq!(chunk_block(&chunk, 0, i32::MAX, 0), VOID_AIR);
    }

    /// Pass-4 pre-validation: bad bounds / generation / rule
    /// ids are rejected before the walk, leaving the seeded
    /// chunk and the shared slot untouched for the caller's
    /// degraded extraction and next chunk.
    #[test]
    fn rejected_walk_leaves_chunk_and_shared_untouched() {
        let root = LegacyRandom::new(7).fork_positional();
        let extensions = test_extensions(root);
        let attempt = |rule: &MaterialRule,
                       generation: WorldGenerationContext,
                       write_min_y: i32,
                       write_max_y: i32|
         -> (Result<(), SurfaceStageError>, SurfaceChunk, bool) {
            let mut chunk = new_chunk(0, 0, -64, 128).unwrap();
            seed_block(&mut chunk, 0, 0, 0, STONE).unwrap();
            let mut context = SamplerContext::default();
            let mut shared: SharedSurfaceRule<LegacyRandom> = None;
            let result = build_surface(
                &mut chunk,
                rule,
                &mut shared,
                SurfaceStageInputs::<LegacyRandom, PlainsQueries> {
                    generation,
                    root,
                    surface: PlainsQueries,
                    preliminary_surface: PreliminaryLevelSampler::arc(|_, _| 0),
                    density_context: &mut context,
                    write_min_y,
                    write_max_y,
                },
                &extensions,
            );
            (result, chunk, shared.is_some())
        };
        let ok_generation = WorldGenerationContext::new(-64, 128, 0);
        // Write bounds inverted / above the chunk top.
        for (lo, hi) in [(10, -10), (-64, 64), (-65, 63)] {
            let (result, chunk, shared_filled) =
                attempt(&MaterialRule::Block(STONE), ok_generation, lo, hi);
            assert!(
                matches!(result, Err(SurfaceStageError::InvalidBounds)),
                "bounds {lo}..={hi}"
            );
            assert_eq!(chunk_block(&chunk, 0, 0, 0), STONE);
            assert!(!shared_filled);
        }
        // Degenerate generation context.
        let (result, chunk, shared_filled) = attempt(
            &MaterialRule::Block(STONE),
            WorldGenerationContext::new(-64, 0, 0),
            -64,
            63,
        );
        assert!(matches!(result, Err(SurfaceStageError::InvalidBounds)));
        assert_eq!(chunk_block(&chunk, 0, 0, 0), STONE);
        assert!(!shared_filled);
        // Rule writing a non-sentinel id, nested in a sequence.
        let bad_rule = MaterialRule::Sequence(vec![
            MaterialRule::Block(block_id("minecraft:grass_block").unwrap()),
            MaterialRule::Block(BlockStateId(999)),
        ]);
        let (result, chunk, shared_filled) =
            attempt(&bad_rule, ok_generation, -64, 63);
        assert!(matches!(
            result,
            Err(SurfaceStageError::InvalidBlock(BlockStateId(999)))
        ));
        assert_eq!(chunk_block(&chunk, 0, 0, 0), STONE);
        assert!(!shared_filled);
    }

    /// Pass 5: the six large-vein states the features
    /// builder needs are in the table at appended ids
    /// (0..=32 unmoved), classify solid/motion-blocking
    /// like the stone they replace, round-trip through
    /// seed/extract, and an OreVein rule over them passes
    /// pre-validation while a non-sentinel vein id is
    /// rejected before the walk.
    #[test]
    fn large_vein_blocks_in_table_and_rule_validates() {
        assert_eq!(BLOCK_NAMES.len(), 39);
        assert_eq!(BLOCK_NAMES[32], "minecraft:dripstone_block");
        let copper = [
            "minecraft:copper_ore",
            "minecraft:raw_copper_block",
            "minecraft:granite",
        ];
        let iron = [
            "minecraft:deepslate_iron_ore",
            "minecraft:raw_iron_block",
            "minecraft:tuff",
        ];
        for (ids, names) in [
            (LARGE_COPPER_VEIN_IDS, copper),
            (LARGE_IRON_VEIN_IDS, iron),
        ] {
            for (id, name) in ids.into_iter().zip(names) {
                assert_eq!(block_id(name), Some(id), "{name}");
                assert_eq!(block_name(id), Some(name));
                let state = SentinelBlockStates.heightmap_state(id);
                assert!(!state.is_air() && !state.has_fluid(), "{name}");
                assert!(state.blocks_motion_in_heightmap(), "{name}");
                assert!(
                    state.blocks_motion_in_heightmap_no_leaves(),
                    "{name}"
                );
            }
        }
        assert_eq!(LARGE_COPPER_VEIN_IDS[0], BlockStateId(33));
        assert_eq!(LARGE_IRON_VEIN_IDS[2], BlockStateId(38));
        // Seed/extract round-trip (the walk writes these,
        // the caller extracts by name to a Bedrock runtime).
        let mut chunk = new_chunk(0, 0, -64, 128).unwrap();
        seed_block(&mut chunk, 1, -40, 2, TUFF).unwrap();
        seed_block(&mut chunk, 1, 25, 2, COPPER_ORE).unwrap();
        assert_eq!(chunk_block(&chunk, 1, -40, 2), TUFF);
        assert_eq!(
            block_name(chunk_block(&chunk, 1, 25, 2)),
            Some("minecraft:copper_ore")
        );
        // OreVein over the vein ids validates; swapping in
        // a non-sentinel ore id does not.
        let vein = |ids: [BlockStateId; 3]| MaterialRule::OreVein {
            ore: ids[0],
            raw_ore: ids[1],
            filler: ids[2],
            raw_ore_chance: 0.02,
            density: PreliminaryLevelSampler::arc(|_, _| 0),
            richness: PreliminaryLevelSampler::arc(|_, _| 0),
            filler_gap: PreliminaryLevelSampler::arc(|_, _| 0),
            positive_y: [0, 50],
        };
        assert!(validate_rule(&MaterialRule::Sequence(vec![
            vein(LARGE_COPPER_VEIN_IDS),
            vein(LARGE_IRON_VEIN_IDS),
        ]))
        .is_ok());
        assert!(matches!(
            validate_rule(&vein([BlockStateId(999), RAW_COPPER_BLOCK, GRANITE])),
            Err(SurfaceStageError::InvalidBlock(BlockStateId(999)))
        ));
    }

    /// The production caller reuses one shared slot across
    /// chunks of a Gen; the second chunk must walk with the
    /// cached compilation and still skin correctly.
    #[test]
    fn shared_slot_reused_across_chunks() {
        let root = LegacyRandom::new(99).fork_positional();
        let extensions = test_extensions(root);
        let mut shared: SharedSurfaceRule<LegacyRandom> = None;
        for cx in [0, 1] {
            let mut chunk = new_chunk(cx, 0, -64, 128).unwrap();
            for lx in 0..16 {
                for lz in 0..16 {
                    for y in -64..=0 {
                        seed_block(&mut chunk, lx, y, lz, STONE).unwrap();
                    }
                }
            }
            let mut context = SamplerContext::default();
            build_surface(
                &mut chunk,
                &grass_over_dirt_rule(),
                &mut shared,
                SurfaceStageInputs::<LegacyRandom, PlainsQueries> {
                    generation: WorldGenerationContext::new(-64, 128, 0),
                    root,
                    surface: PlainsQueries,
                    preliminary_surface: PreliminaryLevelSampler::arc(|_, _| -100),
                    density_context: &mut context,
                    write_min_y: -64,
                    write_max_y: 63,
                },
                &extensions,
            )
            .unwrap();
            assert!(shared.is_some());
            assert_eq!(
                chunk_block(&chunk, 0, 0, 0),
                block_id("minecraft:grass_block").unwrap(),
                "chunk cx={cx}"
            );
        }
    }

    /// Pass 6: rules vendored compilation would reject, or
    /// silently mis-place, are refused by pre-validation --
    /// nesting past the vendored depth cap (rule and
    /// condition), bad identifiers, NaN/inverted noise
    /// thresholds, and out-of-range OreVein fields -- while
    /// the shapes production actually uses (open-ended
    /// threshold, 0.02 raw chance, ordered vein y) pass.
    #[test]
    fn validate_rule_mirrors_vendored_compile_limits() {
        let block = || MaterialRule::Block(STONE);
        let cond_rule = |condition: MaterialCondition| MaterialRule::Condition {
            if_true: condition,
            then_run: Box::new(block()),
        };
        // Rule nesting: 300 single-child sequences.
        let mut deep = block();
        for _ in 0..300 {
            deep = MaterialRule::Sequence(vec![deep]);
        }
        assert!(matches!(
            validate_rule(&deep),
            Err(SurfaceStageError::InvalidRule(_))
        ));
        // Condition nesting: 300 Not hops.
        let mut condition = MaterialCondition::Hole;
        for _ in 0..300 {
            condition = MaterialCondition::Not(Box::new(condition));
        }
        assert!(matches!(
            validate_rule(&cond_rule(condition)),
            Err(SurfaceStageError::InvalidRule(_))
        ));
        // Identifiers vendored codec::identifier rejects.
        for bad in [
            MaterialCondition::Biome(vec!["Minecraft:Plains".into()]),
            MaterialCondition::NoiseThreshold {
                noise: "minecraft:Surface".into(),
                min: 0.0,
                max: 1.0,
                is_3d: false,
            },
            MaterialCondition::VerticalGradient {
                random_name: "minecraft:bedrock floor".into(),
                true_at_and_below:
                    horizon_world::worldgen::anchor::VerticalAnchor::Absolute(-63),
                false_at_and_above:
                    horizon_world::worldgen::anchor::VerticalAnchor::Absolute(-59),
            },
        ] {
            assert!(
                matches!(
                    validate_rule(&cond_rule(bad)),
                    Err(SurfaceStageError::InvalidRule(_))
                ),
                "bad identifier must be rejected"
            );
        }
        // Noise thresholds: NaN / inverted rejected, the
        // production open-ended shape accepted.
        for (min, max) in [(f64::NAN, 1.0), (0.0, f64::NAN), (1.0, -1.0)] {
            assert!(matches!(
                validate_rule(&cond_rule(MaterialCondition::NoiseThreshold {
                    noise: "minecraft:surface".into(),
                    min,
                    max,
                    is_3d: false,
                })),
                Err(SurfaceStageError::InvalidRule(_))
            ));
        }
        assert!(validate_rule(&cond_rule(MaterialCondition::NoiseThreshold {
            noise: "minecraft:surface".into(),
            min: 0.12121212121212122,
            max: f64::INFINITY,
            is_3d: false,
        }))
        .is_ok());
        assert!(validate_rule(&cond_rule(MaterialCondition::Biome(vec![
            "minecraft:plains".into(),
        ])))
        .is_ok());
        // OreVein fields: chance outside 0..=1 (incl. NaN)
        // and inverted positive_y rejected; the features
        // builder's shape (0.02, copper 0..=50) accepted.
        let vein = |raw_ore_chance: f32, positive_y: [i32; 2]| MaterialRule::OreVein {
            ore: COPPER_ORE,
            raw_ore: RAW_COPPER_BLOCK,
            filler: GRANITE,
            raw_ore_chance,
            density: PreliminaryLevelSampler::arc(|_, _| 0),
            richness: PreliminaryLevelSampler::arc(|_, _| 0),
            filler_gap: PreliminaryLevelSampler::arc(|_, _| 0),
            positive_y,
        };
        for (chance, y) in [
            (f32::NAN, [0, 50]),
            (-0.1, [0, 50]),
            (1.5, [0, 50]),
            (0.02, [50, 0]),
        ] {
            assert!(
                matches!(
                    validate_rule(&vein(chance, y)),
                    Err(SurfaceStageError::InvalidRule(_))
                ),
                "vein chance={chance} y={y:?}"
            );
        }
        assert!(validate_rule(&vein(0.02, [0, 50])).is_ok());
        assert!(validate_rule(&vein(0.0, [i32::MIN, i32::MAX])).is_ok());
        assert!(validate_rule(&vein(1.0, [-60, -8])).is_ok());
    }
}
