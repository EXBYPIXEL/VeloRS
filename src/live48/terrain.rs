//! live48 lane: vendored Horizon noise terrain fill
//! (`crates/horizon-world/src/worldgen/terrain.rs`, 1,222 lines:
//! `fill_noise`, `TerrainChunk`, `TerrainAquifer`,
//! `TerrainBlockStates`, `TerrainError`).
//!
//! LIVE on the caves-on path (header-truth re-grep
//! 2026-12-16; supersedes the old mounted-not-live header).
//! `src/live48/mod.rs:39` declares `pub mod terrain;` and
//! `src/lib.rs:227` declares `pub mod live48;`, and
//! `Gen::generate` (`src/worldgen.rs:11625`) calls
//! `fill_into` (`src/worldgen.rs:11773`) on
//! material_stage's staged chunk whenever `options.caves`
//! is on — Horizon's `fill_noise` over the live density
//! grid + aquifer, in material_stage sentinel ids, before
//! `stage::build_surface` (`src/worldgen.rs:11805`). The
//! local per-cell density-cave seeding loop is deleted
//! from that path. That is a production caller/output
//! effect, not a fully-live/vanilla proof: the limits and
//! measurements below still stand, and this lane ran no
//! cargo, so even the run4 failure named below is only
//! addressed in source until a rerun proves it.
//! Caves-off now runs the same fill: `density.rs` exposes
//! a caves-off root (slid sloped cheese, no cave terms)
//! and `fill_into_no_caves` fills it with a sea-level
//! aquifer (solid to the column surface, sea water above,
//! no aquifer pockets); the local heightfield seed
//! duplicate is deleted, and a fill error retries through
//! that same no-caves fill on a fresh chunk (logged). Column heights/biomes/top_y still come
//! from `cols`, not the fill's WG heightmaps. Output changed
//! by design when this landed (fallback columns, bottom five
//! layers, above-surface aquifer pockets — see below);
//! golden hashes must be re-pinned from printed actuals, a
//! BDS 1.21.50 diff is owed, and none of this is
//! phone-verified. (This lane edits only this file and runs
//! no cargo.)
//!
//! What this file is: the Bedrock boundary adapter that runs
//! Horizon's own `fill_noise` walk (Z/X/descending-Y visit,
//! positive-density solid runs, aquifer skip rules, OceanFloorWg
//! / WorldSurfaceWg heightmap updates, fluid postprocessing
//! marks) over a synthetic five-state Java registry
//! (air/void_air/stone/water/lava, the same sentinel-registry
//! pattern `features.rs` uses), feeding it the two Horizon
//! outputs the live pipeline already produces:
//! - final density: `crate::density::ChunkDensity`, the grid
//!   `DensityEngine::chunk_with_beardifier` volume-samples from
//!   the Horizon-compiled `final_density` root (beardifier
//!   already bound at sampling time), re-presented through a
//!   `DensitySampler` that only reads grid cells; and
//! - aquifer: `DensityEngine::aquifer_substance`, Horizon's
//!   `NoiseBasedAquifer` behind `AquiferCache`, translated from
//!   its `AquiferFluid` enum to sentinel ids (never raw ids:
//!   `density.rs` sentinels are water=0/lava=1/air=2, this
//!   registry's are air=0/void_air=1/stone=2/water=3/lava=4).
//! Two entry shapes: `fill_into` runs the fill directly on a
//! caller-owned `TerrainChunk` in that chunk's own sentinel
//! ids (the production shape, and the one `Gen::generate`
//! actually calls: its staged
//! material_stage chunk, whose surface walk then runs on the
//! filled chunk exactly as vanilla orders fill -> surface,
//! with heightmaps and fluid postprocessing marks already on
//! the chunk); `fill_chunk` runs it on this file's five-state
//! registry and extraction maps sentinel ids to Bedrock
//! runtime ids through the caller's closure, returning blocks
//! in `ChunkData` index order, the fluid-update positions
//! `fill_noise` marked, and both WG heightmaps (column index
//! `lx*16+lz`, as in `worldgen`).
//!
//! Honest seam: this is not `generator.rs`'s shared-graph call.
//! `fill_noise` documents that aquifer and final density must
//! share one prepared `SamplerContext`; here both inputs ignore
//! the passed context (density was sampled earlier under its
//! beardifier context, the aquifer samples under `AquiferCache`'s
//! own context, and `density.rs` warns those graphs' cache ids
//! must not cross). The context passed below is therefore
//! `SamplerContext::sparse()`, which forces the bulk
//! `sample_volume` path over the pre-sampled grid and tiles no
//! graph. The fill walk, heightmaps and postprocessing are
//! Horizon's; density and aquifer stay Horizon-live through
//! `density.rs`; only the re-presentation is local.
//!
//! Wholesale `fill_noise` contract (pass5, still the terms
//! the live caller above runs under; the vendored
//! walk's own terms, enforced here before any write so the
//! integrator cannot silently breach them):
//! - Pre: target chunk is fresh at exactly `(cx, cz)` over
//!   `MIN_Y..=MAX_Y`: every stored state is the registry's
//!   air (palette scan, not `filled_sections`: that counts
//!   air-classified states, so a chunk seeded with
//!   void_air/cave_air reads all-air yet would keep those
//!   states in every cell the aquifer leaves air, surfacing
//!   once a later write makes the section non-empty), empty
//!   postprocessing, no scheduled block/fluid ticks, no
//!   below-zero retrogen, generation stage at most `Biomes`
//!   (vendored `generator.rs` fills at `Biomes` and only
//!   reaches `Terrain` after surface; material_stage's
//!   staged chunk is `Biomes`), no non-WG heightmaps, WG
//!   heightmaps absent or all-`MIN_Y`. `fill_with_into`
//!   rejects anything else (`InvalidVolume` for
//!   position/height, `InvalidState` for non-fresh/bad ids)
//!   before sampling or asking the aquifer. This is
//!   load-bearing, not tidiness: the walk never writes air
//!   cells, never clears marks/ticks, and only updates the
//!   two WG maps from their current bounds, so a seeded/
//!   primed/re-filled chunk would keep stale blocks, marks,
//!   ticks and heights. (An all-air result may be re-filled
//!   if its stage/ticks are still fresh: it is still fresh
//!   by the checks above.) `fill_into` additionally requires
//!   `TerrainIds` to be exactly the chunk registry's
//!   air/stone/water/lava defaults (read through section
//!   0's registry), not merely classifying states: swapped
//!   water/lava both classify fluid and a cave_air `air`
//!   is not the registry air the walk skips writing, so
//!   classification alone let both through silently.
//!   Classification is still checked second, in case the
//!   caller's `TerrainBlockStates` misclassifies a default.
//!   `fill_chunk` likewise rejects a registry whose
//!   air/void_air/stone/water/lava defaults are not this
//!   file's sentinel ids, and both grid entry points reject
//!   a `ChunkDensity` for another chunk instead of
//!   debug-asserting it. Error precedence: `fill_into`
//!   grid, then freshness, then ids; `fill_chunk` grid,
//!   then registry; `fill_with_into` freshness, then
//!   default-block classification (the generic seam keeps
//!   classification only: its default need not be named
//!   stone, unlike `TerrainIds`).
//! - Decision per cell, on the `f32` the vendored buffer
//!   holds (the grid itself stores `f32`; `density()` widens
//!   to `f64` and `GridSampler` casts back exactly, so no
//!   value changes sign or underflows in re-presentation):
//!   density `> 0` is the default stone, aquifer
//!   not asked (`note_skipped` only); density `<= 0` (zero
//!   included) and NaN (neither `> 0` nor `<= 0`; the walk's
//!   `solid` test is `> 0.0` alone) are the aquifer's
//!   answer, where `None` also means stone and `Some(air)`
//!   leaves the fresh cell air. A fluid answer is written
//!   and marked for postprocessing iff the aquifer then
//!   says schedule and the state classifies `has_fluid`.
//!   Aquifer answers must be ids of the chunk's registry
//!   (registry air/default block/non-air fluids); an id
//!   outside the registry fails mid-fill at the write.
//!   Any other stored state fails `fill_with_into` as
//!   `InvalidState` on a post-fill palette scan. That scan
//!   is load-bearing for air-classified non-answers
//!   (void_air/cave_air): cell reads cannot see them,
//!   because storage's air-classified `non_air` shortcut
//!   collapses such a section to plain air. This is the
//!   run4 `fill_with_rejects_void_air_aquifer_answer`
//!   failure (`unwrap_err` on `Ok`): the scan plus its
//!   `fill_with_into` sibling address it in source, but no
//!   rerun has been claimed here. On the `fill_chunk` path
//!   extraction palette-scans likewise, so any
//!   in-registry non-answer (void_air, or an extra state
//!   of a fuller registry) fails as `InvalidState`
//!   instead of reading back as air. The storage shortcut
//!   itself is horizon-world's to fix (identity-exact
//!   `non_air`); this boundary rejects what it would hide,
//!   it does not repair reads for other `TerrainChunk`
//!   callers.
//! - Errors: density is bulk-sampled before writes, so a
//!   sampler error leaves blocks untouched (WG maps may
//!   have been ensured). An aquifer/write error mid-fill
//!   retains earlier writes and marks: no rollback, in the
//!   vendored walk or here. On any `Err` the caller must
//!   discard the chunk, never surface-walk it.
//! - Post (success): every cell decided as above, both WG
//!   heightmaps maintained, marks appended to their
//!   per-section lists in visit order (z, then x, then
//!   descending y; `fill_chunk` extraction therefore
//!   returns them section-major, not global visit order),
//!   generation stage and scheduled ticks untouched, no
//!   other heightmap created. Surface/bedrock/deepslate
//!   remain the walk after it.
//! - Chunk origin wraps (`cx.wrapping_shl(4)`), matching
//!   the vendored volume check; real chunk coordinates are
//!   far inside that, but no debug-overflow panic either.
//!
//! Grep proof (header-truth re-grep 2026-12-16):
//! - `grep -rn "live48::terrain|fill_into|TerrainIds" src/`
//!   outside this file hits exactly one production call:
//!   `src/worldgen.rs:11773` `fill_into` with
//!   `TerrainIds` at `:11776`, inside `Gen::generate`
//!   (`:11625`) under `if self.options.caves` (`:11771`).
//!   The remaining hits are comments only:
//!   worldgen.rs:759, :2606, :11669, :11709;
//!   density.rs:302; live48/feature_region.rs:139;
//!   live48/material_stage.rs:77. (feature_region's own
//!   line reference for that caller is stale; its live
//!   claim is not.) `fill_chunk` / `terrain_registry` /
//!   `BaseFill` / `BaseBlock` / `fill_with` have no
//!   production caller and are test-only (`g6-tests`);
//!   `fill_with_into` is `pub(crate)`, reached only via
//!   `fill_into`, the only live entry point.
//! - `grep -rn "fill_noise" src/` outside `src/live48/`
//!   hits only worldgen.rs comments (:761, :2606,
//!   :11710, :11718, :11731) describing this fill; the
//!   vendored walk itself is reached only through this
//!   file.
//! - `grep -rn "TerrainChunk" src/` outside `src/live48/`
//!   returns only worldgen.rs comment lines (:93, :134,
//!   :11668). The live `TerrainChunk` is material_stage's
//!   staged chunk, filled by `fill_into` above (caves on)
//!   or `fill_into_no_caves` (caves off / fill-error retry),
//!   then surface-walked.
//! - The live wrapper exposes no raw roots to hand `fill_noise`
//!   directly: `DensityEngine`'s public surface is
//!   `chunk_with_beardifier -> ChunkDensity` (grid field
//!   private, `density(lx,y,lz)` reads) and
//!   `aquifer_substance(&mut AquiferCache, x, y, z, density) ->
//!   AquiferResult`; `HorizonAquifer`, `AquiferCache`'s fields
//!   and the aquifer context are private to `density.rs`, and
//!   its `DensitySampler` wrapper does not implement
//!   `horizon_core::density::DensitySampler`. Hence the adapter
//!   shape above instead of a direct root/aquifer hand-off.
//!
//! Wiring as landed (shared files, already done — this is
//! the record, not a to-do): in `Gen::generate`
//! (`src/worldgen.rs:11625`), `density_grid` comes from
//! `self.chunk_density(cx, cz)` (`:11657`, hence
//! `DensityEngine::chunk_with_beardifier` on
//! `self.density`), `staged` from
//! `stage::new_overworld_chunk(cx, cz)` (`:11688`, fresh,
//! stage `Biomes`), and the column loop (`:11693-11707`)
//! fills only heights/biomes/cave_biomes/walk_biomes/
//! top_y (it no longer seeds cells on the caves-on path);
//! then, caves on (`:11771-11794`):
//! ```ignore
//! let engine = self.density.clone();
//! if let Err(e) = crate::live48::terrain::fill_into(
//!     &mut staged, cx, cz, &density_grid, &engine,
//!     &mut self.aquifer_cache,
//!     crate::live48::terrain::TerrainIds {
//!         air: stage::AIR,     // material_stage id 23
//!         stone: stage::STONE, // material_stage id 16
//!         water: stage::WATER, // material_stage id 22
//!         lava: stage::LAVA,   // material_stage id 29
//!     })
//! {
//!     // log, discard the partial chunk, rebuild fresh,
//!     // fill_into_no_caves retry over the same grid
//! }
//! ```
//! Grid and aquifer engine are the same `self.density`
//! there, which matters: `ChunkDensity` carries no engine
//! identity this file could check, so `fill_into` /
//! `fill_chunk` require the grid and `engine` to come
//! from one `DensityEngine` as a caller precondition.
//! The ids are material_stage's, NOT this file's
//! five-state sentinels. Caves off and the fill-`Err`
//! retry both take `fill_into_no_caves` on a fresh chunk,
//! per the contract above. Fluid postprocessing marks land on `staged`,
//! so the existing post-walk
//! `stage::postprocessing_positions(&staged)` merge into
//! `aquifer_fluid_updates` (worldgen.rs:11844-11845, and
//! its prune to final water/lava at :11909-11915)
//! covers aquifer fluids with no new queue; neither the
//! live material_stage wrapper nor the vendored walk clears
//! postprocessing marks on this path, so fill marks survive
//! the walk. Heightmaps likewise land on `staged`; the
//! vendored walk primes WorldSurfaceWg only when it is
//! absent, so it reads the fill-maintained map as-is —
//! equal to priming from the same blocks iff the vendored
//! fill maintains it correctly, which is exactly what the
//! golden/BDS diff below must show. The chunk's generation
//! stage stays `Biomes`, isolating the fill. Everything
//! after the walk is unchanged: runtime extraction, overlay
//! stamping, `freeze_top_layer`, validation, `fix_chunk`,
//! prune, `truncate`. Heights/biomes/top_y stay on `cols`
//! (adopting the fill's WG heightmaps as the height
//! authority remains a separate coordinator decision, not
//! taken silently). `fill_chunk`/`terrain_registry` are
//! test-only extraction seams; production does not pay
//! for a second chunk plus 98,304-cell extract/seed
//! round-trip.
//!
//! Still open (decisions taken are recorded as taken; do
//! not re-block the landed wiring on them, and do not claim
//! past the measurements still owed):
//! - Column-height authority: DECIDED for this wiring —
//!   heights stay on `cols`. `col.height` is already the
//!   density authority's own surface: `chunk_columns`
//!   (worldgen.rs:2209) takes it from the same grid's
//!   `surface_heights()`, clamped into the column (a no-op
//!   for grid heights), falling back to the preliminary
//!   surface level (or `MIN_Y` when that finds nothing)
//!   only when a column has no solid density cell at all.
//!   The deltas of
//!   the landed fill over the old local loop are exactly:
//!   (a) fallback columns — local stamped stone up to the
//!   preliminary height plus sea water, the fill asks the
//!   aquifer for every cell, so the column can come back
//!   air/water/lava and lose the surface-walk/overlay anchor
//!   `col.height` promised; (b) the bottom five layers
//!   (`y <= MIN_Y + 4`) — local never carved there, the fill
//!   does (aquifer lava/air under the bedrock the walk then
//!   skins); (c) above-surface non-positive cells — local
//!   stamped unconditional sea water to y=62 and air above,
//!   the fill lets the aquifer override (Solid pockets
//!   become floating stone, fluid pockets replace sea
//!   water, as vanilla); and (d) caves-off, next bullet.
//!   Decoration and structure overlays are computed before
//!   the fill against the column heights, so (a)/(c) can
//!   float or bury features anchored there. These are live
//!   by design now, not hypothetical: adopting them still
//!   needs the BDS 1.21.50 diff, and golden payload hashes
//!   moved by design — re-pin from printed actuals, never
//!   weaken. Until that diff + EXBY's phone test pass, do
//!   not call the result vanilla.
//! - `options.caves = false`: RESOLVED — density.rs
//!   gained a caves-off root (slid sloped cheese; no
//!   entrances/carved/noodle) sampled by `chunk_density`
//!   when the toggle is off, and `fill_into_no_caves`
//!   fills it with a sea-level aquifer, so the toggle
//!   keeps its no-cave/no-aquifer meaning and the local
//!   heightfield seed duplicate is deleted. Caves-off
//!   output changes by design (density shape, not a
//!   heightfield); golden re-pin + BDS diff owed.
//! - Aquifer call volume: still unmeasured. The adapter
//!   cannot claim `sign_only` or `air_above_y` (the wrapper
//!   exposes neither; vendored `NoiseBasedAquifer::
//!   air_above_y` exists but is private behind
//!   `AquiferCache`), so `fill_noise` asks the aquifer for
//!   every non-positive cell, including open air and ocean,
//!   where the old local fill asked only for cave cells
//!   below the surface. That is vanilla's visit pattern and
//!   it is now the production pattern on the caves-on path,
//!   but per-chunk cost through `aquifer_substance` (cache
//!   lookup + context key check per cell) is unmeasured;
//!   this lane ran no cargo/bench. Exposing `air_above_y`
//!   from `density.rs` is the obvious follow-up if the
//!   bench hurts.
//! - Surface stage is not a blocker: material_stage's
//!   `build_surface` walk is the live surface authority in
//!   `Gen::generate`. Wiring this file deleted only the
//!   local seeding loop in front of it on the caves-on
//!   path; do not claim the walk changed because the fill
//!   did.

use crate::density::{AquiferCache, AquiferFluid, ChunkDensity, DensityEngine};
use crate::config::SEA_LEVEL;
use crate::worldgen::{MAX_Y, MIN_Y, SUBCHUNKS};
use horizon_core::{
    density::{DensitySampler, SampleError, SamplerContext},
    noise::{DensityError, DensityVolume},
};
#[cfg(all(test, feature = "g6-tests"))]
use horizon_core::position::ChunkPos;
#[cfg(all(test, feature = "g6-tests"))]
use horizon_world::registry::BlockRegistry;
use horizon_world::{
    heightmap::{HeightmapState, HeightmapType},
    registry::BlockStateId,
    worldgen::{
        aquifer::AquiferError,
        terrain::{
            fill_noise, PreLightChunkStage, TerrainAquifer, TerrainBlockStates,
            TerrainChunk, TerrainError,
        },
    },
};

/// Full overworld height the fill volume spans (`MIN_Y..=MAX_Y`).
const HEIGHT: i32 = MAX_Y - MIN_Y + 1;

// Extraction walks `SUBCHUNKS` sections of the same column;
// if the world height ever stops matching, fail at compile
// time instead of extracting a short/long chunk.
const _: () = assert!(HEIGHT == SUBCHUNKS as i32 * 16);

// Sentinel states in [`terrain_registry`], in build order. A
// test pins each id to the registry's own default-state lookup
// so reordering the state list cannot silently remap fluids.
#[cfg(all(test, feature = "g6-tests"))]
const AIR: BlockStateId = BlockStateId(0);
#[cfg(all(test, feature = "g6-tests"))]
const VOID_AIR: BlockStateId = BlockStateId(1);
#[cfg(all(test, feature = "g6-tests"))]
const STONE: BlockStateId = BlockStateId(2);
#[cfg(all(test, feature = "g6-tests"))]
const WATER: BlockStateId = BlockStateId(3);
#[cfg(all(test, feature = "g6-tests"))]
const LAVA: BlockStateId = BlockStateId(4);

/// One base-terrain cell as `fill_noise` decided it, before
/// Bedrock runtime mapping. `Stone` is the fill's default
/// block (the surface post-pass re-skins it); there is no
/// deepslate/bedrock/top/filler here by design (see header).
#[cfg(all(test, feature = "g6-tests"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BaseBlock {
    Air,
    Stone,
    Water,
    Lava,
}

#[cfg(all(test, feature = "g6-tests"))]
fn base_block(id: BlockStateId) -> Option<BaseBlock> {
    match id {
        AIR => Some(BaseBlock::Air),
        STONE => Some(BaseBlock::Stone),
        WATER => Some(BaseBlock::Water),
        LAVA => Some(BaseBlock::Lava),
        // VOID_AIR (written by a misbehaving aquifer, never by
        // the adapter) and any extra state of a fuller registry
        // are not base-fill answers; extraction rejects them
        // instead of silently reading them back as air.
        _ => None,
    }
}

/// The five-state Java registry `TerrainChunk`/`fill_noise`
/// need. Not a block table: no Bedrock name resolves through
/// it. Build once and reuse.
#[cfg(all(test, feature = "g6-tests"))]
pub fn terrain_registry() -> BlockRegistry {
    use horizon_core::nbt::Tag;
    let state = |id: &str| Tag::compound([("id", Tag::String(id.into()))]);
    BlockRegistry::from_nbt(&Tag::compound([
        ("DataVersion", Tag::Int(horizon_world::DATA_VERSION)),
        (
            "states",
            Tag::List(vec![
                state("minecraft:air"),
                state("minecraft:void_air"),
                state("minecraft:stone"),
                state("minecraft:water"),
                state("minecraft:lava"),
            ]),
        ),
        (
            "defaults",
            Tag::compound([
                ("minecraft:air", Tag::Int(AIR.0 as i32)),
                ("minecraft:void_air", Tag::Int(VOID_AIR.0 as i32)),
                ("minecraft:stone", Tag::Int(STONE.0 as i32)),
                ("minecraft:water", Tag::Int(WATER.0 as i32)),
                ("minecraft:lava", Tag::Int(LAVA.0 as i32)),
            ]),
        ),
    ]))
    .expect("synthetic terrain registry is valid")
}

/// Heightmap classification of the sentinel states, mirroring
/// the vendored generator's per-state flags: fluids carry
/// `has_fluid` and do not block motion (OceanFloorWg reads
/// motion, WorldSurfaceWg reads non-air, so water raises only
/// the latter, as in vanilla).
#[derive(Clone, Copy)]
#[cfg(all(test, feature = "g6-tests"))]
struct SentinelState(BlockStateId);

#[cfg(all(test, feature = "g6-tests"))]
impl HeightmapState for SentinelState {
    fn is_air(self) -> bool {
        self.0 == AIR || self.0 == VOID_AIR
    }
    fn is_air_block(self) -> bool {
        self.0 == AIR
    }
    fn has_fluid(self) -> bool {
        self.0 == WATER || self.0 == LAVA
    }
    fn blocks_motion_in_heightmap(self) -> bool {
        self.0 == STONE
    }
    fn blocks_motion_in_heightmap_no_leaves(self) -> bool {
        self.0 == STONE
    }
}

#[cfg(all(test, feature = "g6-tests"))]
struct SentinelStates;

#[cfg(all(test, feature = "g6-tests"))]
impl TerrainBlockStates for SentinelStates {
    type State = SentinelState;
    fn heightmap_state(&self, id: BlockStateId) -> SentinelState {
        SentinelState(id)
    }
}

/// `DensitySampler` over an already-sampled [`ChunkDensity`]
/// grid. Reads only; the Horizon graph, beardifier binding
/// and cell interpolation already happened in `density.rs`.
struct GridSampler<'a> {
    grid: &'a ChunkDensity,
}

impl std::fmt::Debug for GridSampler<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GridSampler")
            .field("cx", &self.grid.cx)
            .field("cz", &self.grid.cz)
            .finish()
    }
}

impl DensitySampler for GridSampler<'_> {
    fn sample_value(
        &self,
        _context: &mut SamplerContext,
        position: [i32; 3],
    ) -> Result<f32, SampleError> {
        let lx = position[0].wrapping_sub(self.grid.cx.wrapping_shl(4));
        let lz = position[2].wrapping_sub(self.grid.cz.wrapping_shl(4));
        if !(0..16).contains(&lx)
            || !(0..16).contains(&lz)
            || !(MIN_Y..=MAX_Y).contains(&position[1])
        {
            // Unreachable from `fill_noise` over this chunk's
            // volume; air rather than a panic mid-generation.
            debug_assert!(false, "grid sampler outside its chunk");
            return Ok(-1.0);
        }
        Ok(self.grid.density(lx, position[1], lz) as f32)
    }

    /// Bulk path `fill_noise` actually takes (sparse context
    /// -> `sample_terrain` -> `sample_volume`): the trait
    /// default re-derives every world position through
    /// `visit`/`block()` and re-checks bounds per cell. For
    /// the exact chunk volume this adapter is built for, fill
    /// column-contiguous slices directly from the grid
    /// (buffer index `(lz*16+lx)*HEIGHT + (y-MIN_Y)`, the
    /// vendored `col_base` layout); any other volume keeps
    /// the default visit order via `sample_value`, so values
    /// are identical either way (pinned by test).
    fn sample_volume(
        &self,
        context: &mut SamplerContext,
        buffer: &mut [f32],
        volume: DensityVolume,
    ) -> Result<(), SampleError> {
        if buffer.len() < volume.size() {
            // The trait contract rejects a short buffer
            // before writes; a longer buffer's tail is
            // left untouched, as the default path leaves it.
            return Err(DensityError::BufferTooShort.into());
        }
        let exact = volume.sizes() == [16, HEIGHT as usize, 16]
            && volume.steps() == [1; 3]
            && volume.minimum()
                == [
                    self.grid.cx.wrapping_shl(4),
                    MIN_Y,
                    self.grid.cz.wrapping_shl(4),
                ];
        if exact {
            for lz in 0..16i32 {
                for lx in 0..16i32 {
                    let base =
                        (lx as usize + lz as usize * 16) * HEIGHT as usize;
                    for iy in 0..HEIGHT {
                        buffer[base + iy as usize] =
                            self.grid.density(lx, MIN_Y + iy, lz) as f32;
                    }
                }
            }
            return Ok(());
        }
        let [sx, sy, sz] = volume.sizes();
        let minimum = volume.minimum();
        let steps = volume.steps();
        let mut index = 0usize;
        for z in 0..sz {
            for x in 0..sx {
                for y in 0..sy {
                    let position = [
                        minimum[0]
                            .wrapping_add((x as i32).wrapping_mul(steps[0])),
                        minimum[1]
                            .wrapping_add((y as i32).wrapping_mul(steps[1])),
                        minimum[2]
                            .wrapping_add((z as i32).wrapping_mul(steps[2])),
                    ];
                    buffer[index] =
                        self.sample_value(context, position)?;
                    index += 1;
                }
            }
        }
        Ok(())
    }
}

/// The four sentinel ids the fill writes, in the target
/// chunk's own registry. Production passes material_stage's
/// `AIR`/`STONE`/`WATER`/`LAVA` (its registry defaults are
/// its sentinel indexes, so they pass exactly); `fill_chunk`
/// passes this file's five-state ids. `fill_into` enforces
/// that the ids are that registry's defaults for
/// air/stone/water/lava and classify as such (postprocessing
/// marks key off `has_fluid`), rejecting anything else
/// before a write instead of silently skewing marks and
/// heightmaps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerrainIds {
    pub air: BlockStateId,
    /// Default block for positive density / aquifer `Solid`.
    pub stone: BlockStateId,
    pub water: BlockStateId,
    pub lava: BlockStateId,
}

#[cfg(all(test, feature = "g6-tests"))]
const SENTINEL_IDS: TerrainIds = TerrainIds {
    air: AIR,
    stone: STONE,
    water: WATER,
    lava: LAVA,
};

/// `TerrainAquifer` over the live `DensityEngine` aquifer.
/// `pending_schedule` is the last `compute_substance` result's
/// `schedule_update`: `fill_noise` reads
/// `should_schedule_fluid_update` only immediately after that
/// call (and only for a fluid state), and `note_skipped`
/// clears it on the solid/air-skip paths, so it can never be
/// read for a different block than the one that set it.
struct AquiferAdapter<'a> {
    engine: &'a DensityEngine,
    cache: &'a mut AquiferCache,
    ids: TerrainIds,
    pending_schedule: bool,
}

impl TerrainAquifer for AquiferAdapter<'_> {
    // `sign_only` stays false and `air_above_y` stays `None`:
    // the `density.rs` wrapper exposes neither, and claiming
    // either without proof would skip aquifer answers vanilla
    // asks for (see header, aquifer call volume).
    fn compute_substance(
        &mut self,
        _context: &mut SamplerContext,
        position: [i32; 3],
        density: f64,
    ) -> Result<Option<BlockStateId>, AquiferError> {
        let result = self.engine.aquifer_substance(
            self.cache,
            position[0],
            position[1],
            position[2],
            density,
        );
        self.pending_schedule = result.schedule_update;
        Ok(match result.fluid {
            // Horizon's `None`: density/barrier pressure keeps
            // the default solid block.
            AquiferFluid::Solid => None,
            AquiferFluid::Air => Some(self.ids.air),
            AquiferFluid::Water => Some(self.ids.water),
            AquiferFluid::Lava => Some(self.ids.lava),
        })
    }
    fn should_schedule_fluid_update(&self) -> bool {
        self.pending_schedule
    }
    fn note_skipped(&mut self) {
        self.pending_schedule = false;
    }
}

/// Grid/chunk geometry agreement, as an error in every build
/// profile: a mismatched grid would otherwise fill this chunk
/// with a neighbour's density (see header contract).
fn check_grid(grid: &ChunkDensity, cx: i32, cz: i32) -> Result<(), TerrainError> {
    if (grid.cx, grid.cz) == (cx, cz) {
        Ok(())
    } else {
        Err(TerrainError::InvalidVolume)
    }
}

/// The default block must classify as the stone it stands
/// for: an air/fluid default silently disables the walk's
/// solid runs and heightmap opacity (see header contract).
fn check_default<B: TerrainBlockStates>(
    chunk: &TerrainChunk<'_, B>,
    default_block: BlockStateId,
) -> Result<(), TerrainError> {
    let state = chunk.block_properties(default_block);
    if !state.is_air()
        && !state.is_air_block()
        && !state.has_fluid()
        && state.blocks_motion_in_heightmap()
        && state.blocks_motion_in_heightmap_no_leaves()
    {
        Ok(())
    } else {
        Err(TerrainError::InvalidState)
    }
}

/// Caller ids must be exactly the chunk registry's
/// air/stone/water/lava defaults (via section 0's registry;
/// `TerrainChunk::registry` itself is crate-private to
/// horizon-world) and classify as such in the chunk's own
/// classification. Exactness is load-bearing: swapped
/// water/lava both classify fluid, and an `air` that is
/// not the registry air (cave_air) would be written into
/// every aquifer-air cell instead of skipped, both without
/// any write failing. Distinctness is kept in case a
/// registry aliases two defaults to one id.
fn check_ids<B: TerrainBlockStates>(
    chunk: &TerrainChunk<'_, B>,
    ids: TerrainIds,
) -> Result<(), TerrainError> {
    let Some(section) = chunk.section(0) else {
        return Err(TerrainError::InvalidState);
    };
    let registry = section.registry();
    let exact = registry.default_state("minecraft:air") == Some(ids.air)
        && registry.default_state("minecraft:stone") == Some(ids.stone)
        && registry.default_state("minecraft:water") == Some(ids.water)
        && registry.default_state("minecraft:lava") == Some(ids.lava);
    let all = [ids.air, ids.stone, ids.water, ids.lava];
    let distinct = all
        .iter()
        .enumerate()
        .all(|(i, id)| !all[..i].contains(id));
    let air = chunk.block_properties(ids.air);
    let fluid = |id: BlockStateId| {
        let state = chunk.block_properties(id);
        // Plain water/lava, not a waterlogged solid: a
        // motion-blocking fluid would raise OceanFloorWg,
        // which vanilla fluids never do.
        state.has_fluid()
            && !state.is_air()
            && !state.is_air_block()
            && !state.blocks_motion_in_heightmap()
            && !state.blocks_motion_in_heightmap_no_leaves()
    };
    if exact
        && distinct
        && air.is_air()
        && air.is_air_block()
        && !air.has_fluid()
        && !air.blocks_motion_in_heightmap()
        && !air.blocks_motion_in_heightmap_no_leaves()
        && check_default(chunk, ids.stone).is_ok()
        && fluid(ids.water)
        && fluid(ids.lava)
    {
        Ok(())
    } else {
        Err(TerrainError::InvalidState)
    }
}

/// Fresh-chunk precondition of the wholesale contract (see
/// header): exact position/height, every stored state the
/// registry air, stage at most `Biomes`, no retrogen/ticks/
/// marks, and no heightmap state the walk would leave
/// stale. Checked before sampling, so rejection costs no
/// aquifer calls and leaves the chunk exactly as handed
/// over.
fn check_fresh<B: TerrainBlockStates>(
    chunk: &TerrainChunk<'_, B>,
    cx: i32,
    cz: i32,
) -> Result<(), TerrainError> {
    let pos = chunk.position();
    if (pos.x, pos.z) != (cx, cz) || chunk.min_y() != MIN_Y || chunk.height() != HEIGHT {
        return Err(TerrainError::InvalidVolume);
    }
    // Stage past `Biomes`, retrogen, or scheduled ticks mean
    // work already ran on this chunk; the fill clears none
    // of it (see header contract).
    if !matches!(
        chunk.generation_stage(),
        PreLightChunkStage::Empty
            | PreLightChunkStage::StructureStarts
            | PreLightChunkStage::StructureReferences
            | PreLightChunkStage::Biomes
    ) || chunk.is_upgrading()
        || chunk.block_ticks().count() != 0
        || chunk.fluid_ticks().count() != 0
        || chunk.postprocessing().iter().any(|marks| !marks.is_empty())
    {
        return Err(TerrainError::InvalidState);
    }
    // Every stored state must be the registry air. Palette
    // scan (`any_state` skips unused slots), not
    // `filled_sections`: that counts air-classified states,
    // so stored void_air/cave_air would pass while reading
    // as air, then surface once a write un-empties the
    // section. Height is checked above, so all sections
    // exist; a missing one is invalid state, not fresh.
    let Some(registry_air) = chunk
        .section(0)
        .and_then(|section| section.registry().default_state("minecraft:air"))
    else {
        return Err(TerrainError::InvalidState);
    };
    for index in 0..(HEIGHT / 16) as usize {
        match chunk.section(index) {
            Some(section) if !section.any_state(|state| state != registry_air) => {}
            _ => return Err(TerrainError::InvalidState),
        }
    }
    for kind in HeightmapType::ALL {
        let Some(map) = chunk.heightmap(kind) else {
            continue;
        };
        // The walk maintains only the two WG maps, from
        // their current bounds; any other map, or a WG map
        // already above the floor, would survive stale.
        if !matches!(
            kind,
            HeightmapType::OceanFloorWg | HeightmapType::WorldSurfaceWg
        ) {
            return Err(TerrainError::InvalidState);
        }
        for lx in 0..16 {
            for lz in 0..16 {
                if !matches!(map.first_available(lx, lz), Ok(y) if y == MIN_Y) {
                    return Err(TerrainError::InvalidState);
                }
            }
        }
    }
    Ok(())
}

/// Result of one chunk's base fill, in Bedrock terms.
#[cfg(all(test, feature = "g6-tests"))]
#[derive(Debug)]
pub struct BaseFill {
    /// Runtime ids (via the caller's mapping closure), index
    /// `sub*4096 | lx<<8 | lz<<4 | ly` as in
    /// `worldgen::ChunkData::blocks`, all `SUBCHUNKS` present
    /// (the caller truncates as today).
    pub blocks: Vec<i32>,
    /// World positions `fill_noise` marked for fluid
    /// postprocessing (`shouldScheduleFluidUpdate` fluids),
    /// section-major (each section's marks in visit order).
    /// A standalone caller feeds these into its fluid-update
    /// queue and prunes to final water/lava cells itself;
    /// production never builds a `BaseFill` (see header).
    pub fluid_updates: Vec<(i32, i32, i32)>,
    /// `OceanFloorWg` first-available y per column
    /// (`lx*16+lz`): one above the highest motion-blocking
    /// (stone) cell, `MIN_Y` when a column has none.
    pub ocean_floor_wg: [i32; 256],
    /// `WorldSurfaceWg` first-available y per column
    /// (`lx*16+lz`): one above the highest non-air cell
    /// (fluids included), `MIN_Y` when a column is all air.
    pub world_surface_wg: [i32; 256],
}

/// Run Horizon's `fill_noise` for chunk `(cx, cz)` over the
/// live density grid + aquifer, mapping sentinel cells to
/// Bedrock runtime ids with `map`. Standalone extraction;
/// production wiring calls `fill_into` instead (see header).
/// `grid` and `engine` must come from one `DensityEngine`
/// (the grid carries no engine identity to check against).
/// See the header for what it does not do (surface,
/// bedrock, deepslate, ice) and the limits still owed.
#[cfg(all(test, feature = "g6-tests"))]
pub fn fill_chunk(
    registry: &BlockRegistry,
    cx: i32,
    cz: i32,
    grid: &ChunkDensity,
    engine: &DensityEngine,
    cache: &mut AquiferCache,
    map: impl Fn(BaseBlock) -> i32,
) -> Result<BaseFill, TerrainError> {
    check_grid(grid, cx, cz)?;
    let sampler = GridSampler { grid };
    let mut aquifer = AquiferAdapter {
        engine,
        cache,
        ids: SENTINEL_IDS,
        pending_schedule: false,
    };
    fill_with(registry, cx, cz, &sampler, &mut aquifer, map)
}

/// Run Horizon's `fill_noise` directly on a caller-owned
/// chunk (production shape, see header wiring): the chunk
/// must be fresh/all-air at `(cx, cz)` over `MIN_Y..=MAX_Y`
/// in a registry where `ids` are the air/stone/water/lava
/// defaults. Blocks, both WG heightmaps and fluid
/// postprocessing marks land on `chunk`; nothing is
/// extracted. Position/height/freshness/`ids`/grid breaches
/// are rejected before any write or aquifer call (header
/// contract); a mid-fill error leaves partial writes, so
/// discard the chunk on any `Err`.
pub fn fill_into<B: TerrainBlockStates>(
    chunk: &mut TerrainChunk<'_, B>,
    cx: i32,
    cz: i32,
    grid: &ChunkDensity,
    engine: &DensityEngine,
    cache: &mut AquiferCache,
    ids: TerrainIds,
) -> Result<(), TerrainError> {
    check_grid(grid, cx, cz)?;
    check_fresh(chunk, cx, cz)?;
    check_ids(chunk, ids)?;
    let sampler = GridSampler { grid };
    let mut aquifer = AquiferAdapter {
        engine,
        cache,
        ids,
        pending_schedule: false,
    };
    fill_with_into(chunk, cx, cz, &sampler, &mut aquifer, ids.stone)
}

/// Caves-off aquifer: no aquifer pockets at all. A
/// non-positive cell at/below its column's density surface
/// stays the default solid (`None`), so sloped-cheese
/// pockets underground never open; above the surface it is
/// sea water up to `SEA_LEVEL - 1` and air above -- exactly
/// the old heightfield seed's fluid rule, now decided
/// inside Horizon's fill over the caves-off density grid
/// instead of by a local seeding loop. No postprocessing
/// marks (the seed queued none).
struct SeaLevelAquifer<'a> {
    grid: &'a ChunkDensity,
    ids: TerrainIds,
}

impl TerrainAquifer for SeaLevelAquifer<'_> {
    fn compute_substance(
        &mut self,
        _context: &mut SamplerContext,
        position: [i32; 3],
        _density: f64,
    ) -> Result<Option<BlockStateId>, AquiferError> {
        let lx = position[0].wrapping_sub(self.grid.cx.wrapping_shl(4));
        let lz = position[2].wrapping_sub(self.grid.cz.wrapping_shl(4));
        let surface = if (0..16).contains(&lx) && (0..16).contains(&lz) {
            self.grid.surface_height(lx, lz)
        } else {
            None
        };
        Ok(match surface {
            Some(surface) if position[1] <= surface => None,
            _ if position[1] < SEA_LEVEL => Some(self.ids.water),
            _ => Some(self.ids.air),
        })
    }
    fn should_schedule_fluid_update(&self) -> bool {
        false
    }
    fn note_skipped(&mut self) {}
}

/// [`fill_into`] for `options.caves = false`: same Horizon
/// `fill_noise` walk and freshness/id contract, over the
/// caves-off density grid (`DensityEngine::
/// chunk_with_beardifier_caves(.., false)`) with
/// [`SeaLevelAquifer`] instead of the live aquifer, so the
/// toggle keeps its no-cave/no-aquifer meaning without a
/// local heightfield seeding authority. Also the degraded
/// retry when the caves-on fill errors: over a caves-on
/// grid it fills pockets solid/sea instead of discarding
/// the chunk to a second fill authority.
pub fn fill_into_no_caves<B: TerrainBlockStates>(
    chunk: &mut TerrainChunk<'_, B>,
    cx: i32,
    cz: i32,
    grid: &ChunkDensity,
    ids: TerrainIds,
) -> Result<(), TerrainError> {
    check_grid(grid, cx, cz)?;
    check_fresh(chunk, cx, cz)?;
    check_ids(chunk, ids)?;
    let sampler = GridSampler { grid };
    let mut aquifer = SeaLevelAquifer { grid, ids };
    fill_with_into(chunk, cx, cz, &sampler, &mut aquifer, ids.stone)
}

/// [`fill_into`] over explicit sampler/aquifer inputs: the
/// seam tests drive, and where a future density lane hands
/// over raw Horizon roots if it exposes them (shared-context
/// contract then actually in force; see header seam note).
/// `aquifer` must answer in the chunk registry's ids and
/// `default_block` is its stone. The chunk must be fresh
/// (header contract); breaches are rejected before sampling.
pub(crate) fn fill_with_into<B: TerrainBlockStates>(
    chunk: &mut TerrainChunk<'_, B>,
    cx: i32,
    cz: i32,
    final_density: &dyn DensitySampler,
    aquifer: &mut dyn TerrainAquifer,
    default_block: BlockStateId,
) -> Result<(), TerrainError> {
    check_fresh(chunk, cx, cz)?;
    check_default(chunk, default_block)?;
    let volume = DensityVolume::new(
        [16, HEIGHT, 16],
        [cx.wrapping_shl(4), MIN_Y, cz.wrapping_shl(4)],
        [1, 1, 1],
    )
    .map_err(|_| TerrainError::InvalidVolume)?;
    // Sparse: no graph to tile and both production inputs
    // ignore the context (see header); forces the bulk
    // `sample_volume` path over the volume.
    let mut context = SamplerContext::sparse();
    fill_noise(
        chunk,
        volume,
        final_density,
        &mut context,
        aquifer,
        default_block,
    )?;
    // Reject non-answers the aquifer wrote: only the
    // registry air, the default block, and plain fluids
    // may be stored (header contract), so a dirt/other-
    // solid, waterlogged, or void_air/cave_air answer
    // fails here instead of reaching the surface walk.
    // Storage cannot be asked cell by cell here:
    // horizon-world's `non_air` counter counts
    // air-*classified* cells, so a section holding only
    // void_air/cave_air reads back as plain air through
    // `block`/`section_states` (TEST4 tail §4) and the
    // silent void_air -> air mapping this boundary forbids
    // would pass. The palette scan is identity-exact
    // (`any_state` skips unused slots, counts are per
    // state), and `check_fresh` proved no such state was
    // stored before the fill, so one present now is the
    // aquifer's. Same scan `check_fresh` runs pre-fill,
    // mirrored post-fill; on `Err` the caller discards the
    // chunk (header contract), writes/marks not rolled back.
    // This does not fix the storage shortcut itself: other
    // `TerrainChunk` readers still collapse stored
    // void_air/cave_air to air until horizon-world makes
    // `non_air` identity-exact.
    for index in 0..(HEIGHT / 16) as usize {
        let Some(section) = chunk.section(index) else {
            return Err(TerrainError::InvalidState);
        };
        if section.any_state(|state| {
            if state == default_block {
                return false;
            }
            let properties = chunk.block_properties(state);
            let plain_fluid = properties.has_fluid()
                && !properties.is_air()
                && !properties.is_air_block()
                && !properties.blocks_motion_in_heightmap()
                && !properties.blocks_motion_in_heightmap_no_leaves();
            !properties.is_air_block() && !plain_fluid
        }) {
            return Err(TerrainError::InvalidState);
        }
    }
    Ok(())
}

/// [`fill_chunk`] over explicit sampler/aquifer inputs: the
/// seam tests drive with vendored samplers, and the place a
/// future density lane would hand over raw Horizon roots if
/// it exposes them (with the shared-context contract then
/// actually in force, unlike the grid adapter above).
#[cfg(all(test, feature = "g6-tests"))]
pub fn fill_with(
    registry: &BlockRegistry,
    cx: i32,
    cz: i32,
    final_density: &dyn DensitySampler,
    aquifer: &mut dyn TerrainAquifer,
    map: impl Fn(BaseBlock) -> i32,
) -> Result<BaseFill, TerrainError> {
    // Extraction and `SentinelStates` speak this file's ids;
    // a registry where they name other blocks would mis-map
    // every cell, so require the sentinel defaults exactly
    // (a fuller registry is fine iff its defaults coincide).
    for (name, id) in [
        ("minecraft:air", AIR),
        ("minecraft:void_air", VOID_AIR),
        ("minecraft:stone", STONE),
        ("minecraft:water", WATER),
        ("minecraft:lava", LAVA),
    ] {
        if registry.default_state(name) != Some(id) {
            return Err(TerrainError::InvalidState);
        }
    }
    let mut chunk = TerrainChunk::new(
        ChunkPos::new(cx, cz),
        MIN_Y,
        HEIGHT,
        registry,
        SentinelStates,
    )?;
    fill_with_into(&mut chunk, cx, cz, final_density, aquifer, STONE)?;

    // Extract section by section into ChunkData index order.
    // `section_states` order is `(ly<<8)|(lz<<4)|lx`.
    let mut blocks = vec![map(BaseBlock::Air); SUBCHUNKS * 4096];
    let mut states = [0u32; 4096];
    for sub in 0..SUBCHUNKS {
        // Palette first, cells second: `section_states`
        // fills an air-classified-only section with plain
        // air (see `fill_with_into`), so a non-base state
        // stored there (void_air, or an extra state of a
        // fuller registry) is invisible in `states` yet
        // present, count-exact, in the palette. Reject any
        // stored state `base_block` does not map, instead
        // of silently extracting it as air.
        match chunk.section(sub) {
            Some(section)
                if !section
                    .any_state(|state| base_block(state).is_none()) => {}
            Some(_) => return Err(TerrainError::InvalidState),
            None => return Err(TerrainError::InvalidVolume),
        }
        let y = MIN_Y + sub as i32 * 16;
        if !chunk.section_states(y, &mut states) {
            return Err(TerrainError::InvalidVolume);
        }
        for ly in 0..16usize {
            for lz in 0..16usize {
                for lx in 0..16usize {
                    let id = BlockStateId(states[(ly << 8) | (lz << 4) | lx]);
                    let Some(block) = base_block(id) else {
                        return Err(TerrainError::InvalidState);
                    };
                    blocks[sub * 4096 | lx << 8 | lz << 4 | ly] =
                        map(block);
                }
            }
        }
    }

    // Decode postprocessing marks: per section, packed
    // `(x&15) | ((y&15)<<4) | ((z&15)<<8)` (terrain.rs
    // `mark_postprocessing`). Marks store `y & 15`, not the
    // offset within the section; rotate back from the
    // section base as material_stage's decode does, so the
    // result stays right if `MIN_Y` ever stops being a
    // multiple of 16 (it is -64 today).
    let mut fluid_updates = Vec::new();
    for (sub, marks) in chunk.postprocessing().iter().enumerate() {
        let base = MIN_Y + sub as i32 * 16;
        for &mark in marks {
            fluid_updates.push((
                cx.wrapping_shl(4) + i32::from(mark & 15),
                base + ((i32::from((mark >> 4) & 15) - (base & 15)) & 15),
                cz.wrapping_shl(4) + i32::from((mark >> 8) & 15),
            ));
        }
    }

    let heightmap = |kind: HeightmapType| {
        let mut out = [MIN_Y; 256];
        if let Some(map) = chunk.heightmap(kind) {
            for lx in 0..16i32 {
                for lz in 0..16i32 {
                    out[(lx * 16 + lz) as usize] =
                        map.first_available(lx, lz).unwrap_or(MIN_Y);
                }
            }
        }
        out
    };

    Ok(BaseFill {
        blocks,
        fluid_updates,
        ocean_floor_wg: heightmap(HeightmapType::OceanFloorWg),
        world_surface_wg: heightmap(HeightmapType::WorldSurfaceWg),
    })
}

#[cfg(all(test, feature = "g6-tests"))]
mod tests {
    use super::*;
    use horizon_core::density::ConstantSampler;

    // Distinct fake runtime ids so a mapping slip is visible.
    fn map(block: BaseBlock) -> i32 {
        match block {
            BaseBlock::Air => 10,
            BaseBlock::Stone => 11,
            BaseBlock::Water => 12,
            BaseBlock::Lava => 13,
        }
    }

    fn count(fill: &BaseFill, runtime: i32) -> usize {
        fill.blocks.iter().filter(|&&b| b == runtime).count()
    }

    /// Aquifer stub: `fluid` below `water_below` (when set),
    /// air otherwise; `solid` answers `None` (default stone)
    /// instead. Scheduling defaults on so postprocessing
    /// marks are observable.
    struct StubAquifer {
        calls: usize,
        water_below: Option<i32>,
        air: BlockStateId,
        fluid: BlockStateId,
        solid: bool,
        schedule: bool,
        /// 1-indexed call that fails instead of answering.
        fail_after: Option<usize>,
    }

    impl Default for StubAquifer {
        fn default() -> Self {
            Self {
                calls: 0,
                water_below: None,
                air: AIR,
                fluid: WATER,
                solid: false,
                schedule: true,
                fail_after: None,
            }
        }
    }

    impl TerrainAquifer for StubAquifer {
        fn compute_substance(
            &mut self,
            _context: &mut SamplerContext,
            position: [i32; 3],
            _density: f64,
        ) -> Result<Option<BlockStateId>, AquiferError> {
            self.calls += 1;
            if self.fail_after == Some(self.calls) {
                return Err(AquiferError::InvalidGrid);
            }
            if self.solid {
                return Ok(None);
            }
            Ok(Some(match self.water_below {
                Some(level) if position[1] < level => self.fluid,
                _ => self.air,
            }))
        }
        fn should_schedule_fluid_update(&self) -> bool {
            self.schedule
        }
    }

    #[test]
    fn sentinel_ids_match_registry_defaults() {
        let registry = terrain_registry();
        for (name, id) in [
            ("minecraft:air", AIR),
            ("minecraft:void_air", VOID_AIR),
            ("minecraft:stone", STONE),
            ("minecraft:water", WATER),
            ("minecraft:lava", LAVA),
        ] {
            assert_eq!(registry.default_state(name), Some(id), "{name}");
        }
    }

    #[test]
    fn all_solid_density_fills_stone_without_aquifer_calls() {
        let registry = terrain_registry();
        let sampler = ConstantSampler(1.0);
        let mut aquifer = StubAquifer::default();
        let fill = fill_with(&registry, 3, -2, &sampler, &mut aquifer, map)
            .unwrap();
        // Positive density is decided by the fill itself
        // (solid runs + note_skipped); the aquifer is never
        // asked, as in the vendored fill.
        assert_eq!(aquifer.calls, 0);
        assert_eq!(count(&fill, 11), SUBCHUNKS * 4096);
        assert!(fill.fluid_updates.is_empty());
        assert!(fill.ocean_floor_wg.iter().all(|&y| y == MAX_Y + 1));
        assert!(fill.world_surface_wg.iter().all(|&y| y == MAX_Y + 1));
    }

    #[test]
    fn all_air_density_lets_aquifer_place_sea_water() {
        let registry = terrain_registry();
        let sampler = ConstantSampler(-1.0);
        let mut aquifer = StubAquifer {
            water_below: Some(63),
            ..StubAquifer::default()
        };
        let fill = fill_with(&registry, 0, 0, &sampler, &mut aquifer, map)
            .unwrap();
        // Water y in MIN_Y..=62 (127 layers), air above; every
        // non-positive cell is asked (no air_above_y claim).
        assert_eq!(aquifer.calls, SUBCHUNKS * 4096);
        assert_eq!(count(&fill, 12), 127 * 256);
        assert_eq!(count(&fill, 10), (HEIGHT as usize - 127) * 256);
        // Every placed fluid scheduled an update, decoded back
        // to world positions inside this chunk and below 63.
        assert_eq!(fill.fluid_updates.len(), 127 * 256);
        assert!(fill
            .fluid_updates
            .iter()
            .all(|&(x, y, z)| (0..16).contains(&x)
                && (MIN_Y..63).contains(&y)
                && (0..16).contains(&z)));
        // Water raises WorldSurfaceWg only, not OceanFloorWg.
        assert!(fill.world_surface_wg.iter().all(|&y| y == 63));
        assert!(fill.ocean_floor_wg.iter().all(|&y| y == MIN_Y));
    }

    #[derive(Debug)]
    struct HalfSampler;

    impl DensitySampler for HalfSampler {
        fn sample_value(
            &self,
            _context: &mut SamplerContext,
            position: [i32; 3],
        ) -> Result<f32, SampleError> {
            Ok(if position[1] < 0 { 1.0 } else { -1.0 })
        }
    }

    #[test]
    fn density_sign_boundary_is_the_surface() {
        let registry = terrain_registry();
        let mut aquifer = StubAquifer::default();
        let fill = fill_with(&registry, -1, 5, &HalfSampler, &mut aquifer, map)
            .unwrap();
        // Stone MIN_Y..=-1 (64 layers), air above; block_at
        // index order spot-check at both sides of y=0.
        assert_eq!(count(&fill, 11), 64 * 256);
        let at = |lx: usize, y: i32, lz: usize| {
            let sub = ((y - MIN_Y) / 16) as usize;
            let ly = ((y - MIN_Y) % 16) as usize;
            fill.blocks[sub * 4096 | lx << 8 | lz << 4 | ly]
        };
        assert_eq!(at(0, -1, 0), 11);
        assert_eq!(at(15, -64, 15), 11);
        assert_eq!(at(0, 0, 0), 10);
        assert_eq!(at(15, MAX_Y, 15), 10);
        assert!(fill.ocean_floor_wg.iter().all(|&y| y == 0));
        assert!(fill.world_surface_wg.iter().all(|&y| y == 0));
        assert!(fill.fluid_updates.is_empty());
    }

    /// Caller-registry ids offset by a dummy state, as
    /// material_stage's are: air=0 void_air=1 dirt=2
    /// stone=3 water=4 lava=5.
    #[derive(Clone, Copy)]
    struct OffsetState(BlockStateId);

    impl HeightmapState for OffsetState {
        fn is_air(self) -> bool {
            (self.0).0 < 2
        }
        fn is_air_block(self) -> bool {
            (self.0).0 == 0
        }
        fn has_fluid(self) -> bool {
            (self.0).0 == 4 || (self.0).0 == 5
        }
        fn blocks_motion_in_heightmap(self) -> bool {
            (self.0).0 == 3
        }
        fn blocks_motion_in_heightmap_no_leaves(self) -> bool {
            (self.0).0 == 3
        }
    }

    struct OffsetStates;

    impl TerrainBlockStates for OffsetStates {
        type State = OffsetState;
        fn heightmap_state(&self, id: BlockStateId) -> OffsetState {
            OffsetState(id)
        }
    }

    fn offset_registry() -> BlockRegistry {
        use horizon_core::nbt::Tag;
        let names = [
            "minecraft:air",
            "minecraft:void_air",
            "minecraft:dirt",
            "minecraft:stone",
            "minecraft:water",
            "minecraft:lava",
        ];
        BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(horizon_world::DATA_VERSION)),
            (
                "states",
                Tag::List(
                    names
                        .iter()
                        .map(|n| {
                            Tag::compound([(
                                "id",
                                Tag::String((*n).into()),
                            )])
                        })
                        .collect(),
                ),
            ),
            (
                "defaults",
                Tag::compound(
                    names
                        .iter()
                        .enumerate()
                        .map(|(i, n)| (*n, Tag::Int(i as i32)))
                        .collect::<Vec<_>>(),
                ),
            ),
        ]))
        .expect("offset registry is valid")
    }

    #[test]
    fn fill_with_into_writes_caller_ids_on_caller_chunk() {
        // The production shape: fill lands on the caller's
        // chunk in the caller's ids (stone=3/water=4 here,
        // not this file's 2/3), heightmaps and fluid marks
        // included, with no extraction round-trip.
        let registry = offset_registry();
        let mut chunk = TerrainChunk::new(
            ChunkPos::new(2, -3),
            MIN_Y,
            HEIGHT,
            &registry,
            OffsetStates,
        )
        .unwrap();
        let sampler = ConstantSampler(-1.0);
        let mut aquifer = StubAquifer {
            water_below: Some(63),
            air: BlockStateId(0),
            fluid: BlockStateId(4),
            ..StubAquifer::default()
        };
        fill_with_into(
            &mut chunk,
            2,
            -3,
            &sampler,
            &mut aquifer,
            BlockStateId(3),
        )
        .unwrap();
        assert_eq!(chunk.block(0, 62, 0), BlockStateId(4));
        assert_eq!(chunk.block(15, MIN_Y, 15), BlockStateId(4));
        assert_eq!(chunk.block(0, 63, 0), BlockStateId(0));
        let marks: usize =
            chunk.postprocessing().iter().map(Vec::len).sum();
        assert_eq!(marks, 127 * 256);
        let surface = chunk
            .heightmap(HeightmapType::WorldSurfaceWg)
            .expect("fill ensures WorldSurfaceWg");
        assert_eq!(surface.first_available(0, 0), Ok(63));
        let floor = chunk
            .heightmap(HeightmapType::OceanFloorWg)
            .expect("fill ensures OceanFloorWg");
        assert_eq!(floor.first_available(0, 0), Ok(MIN_Y));
    }

    #[test]
    fn fill_with_into_rejects_chunk_at_other_position() {
        let registry = terrain_registry();
        let mut chunk = TerrainChunk::new(
            ChunkPos::new(1, 0),
            MIN_Y,
            HEIGHT,
            &registry,
            SentinelStates,
        )
        .unwrap();
        let sampler = ConstantSampler(1.0);
        let mut aquifer = StubAquifer::default();
        let err = fill_with_into(
            &mut chunk,
            0,
            0,
            &sampler,
            &mut aquifer,
            STONE,
        )
        .unwrap_err();
        assert!(matches!(err, TerrainError::InvalidVolume));
        // Freshness check precedes writes: chunk stays all air.
        assert_eq!(chunk.block(0, 0, 0), AIR);
        assert_eq!(aquifer.calls, 0);
    }

    fn fresh_chunk<'r>(
        registry: &'r BlockRegistry,
        cx: i32,
        cz: i32,
    ) -> TerrainChunk<'r, SentinelStates> {
        TerrainChunk::new(ChunkPos::new(cx, cz), MIN_Y, HEIGHT, registry, SentinelStates)
            .unwrap()
    }

    #[test]
    fn zero_density_is_the_aquifers_not_solid() {
        // The sign boundary is strict: `> 0` stone, `<= 0`
        // aquifer, so an exactly-zero column is asked about
        // every cell and can come back sea water.
        let registry = terrain_registry();
        let sampler = ConstantSampler(0.0);
        let mut aquifer = StubAquifer {
            water_below: Some(63),
            ..StubAquifer::default()
        };
        let fill = fill_with(&registry, 0, 0, &sampler, &mut aquifer, map).unwrap();
        assert_eq!(aquifer.calls, SUBCHUNKS * 4096);
        assert_eq!(count(&fill, 12), 127 * 256);
        assert_eq!(count(&fill, 11), 0);
    }

    #[test]
    fn aquifer_none_means_stone_without_fluid_marks() {
        let registry = terrain_registry();
        let sampler = ConstantSampler(-1.0);
        let mut aquifer = StubAquifer {
            solid: true,
            ..StubAquifer::default()
        };
        let fill = fill_with(&registry, 0, 0, &sampler, &mut aquifer, map).unwrap();
        assert_eq!(aquifer.calls, SUBCHUNKS * 4096);
        assert_eq!(count(&fill, 11), SUBCHUNKS * 4096);
        // Schedule was on, but stone is not a fluid: no marks.
        assert!(fill.fluid_updates.is_empty());
        assert!(fill.ocean_floor_wg.iter().all(|&y| y == MAX_Y + 1));
    }

    #[test]
    fn unscheduled_fluid_gets_no_marks_and_lava_maps() {
        let registry = terrain_registry();
        let sampler = ConstantSampler(-1.0);
        let mut aquifer = StubAquifer {
            water_below: Some(63),
            schedule: false,
            ..StubAquifer::default()
        };
        let fill = fill_with(&registry, 0, 0, &sampler, &mut aquifer, map).unwrap();
        assert_eq!(count(&fill, 12), 127 * 256);
        assert!(fill.fluid_updates.is_empty());

        let mut aquifer = StubAquifer {
            water_below: Some(0),
            fluid: LAVA,
            ..StubAquifer::default()
        };
        let fill = fill_with(&registry, 0, 0, &sampler, &mut aquifer, map).unwrap();
        assert_eq!(count(&fill, 13), 64 * 256);
        assert_eq!(fill.fluid_updates.len(), 64 * 256);
        assert!(fill.world_surface_wg.iter().all(|&y| y == 0));
        assert!(fill.ocean_floor_wg.iter().all(|&y| y == MIN_Y));
    }

    #[test]
    fn non_fresh_chunks_are_rejected_before_any_call() {
        let registry = terrain_registry();
        let sampler = ConstantSampler(-1.0);

        // Seeded block: the walk would never clear it where
        // the aquifer answers air.
        let mut chunk = fresh_chunk(&registry, 0, 0);
        chunk.set_block_raw(0, 0, 0, STONE).unwrap();
        let mut aquifer = StubAquifer::default();
        let err = fill_with_into(&mut chunk, 0, 0, &sampler, &mut aquifer, STONE)
            .unwrap_err();
        assert!(matches!(err, TerrainError::InvalidState));
        assert_eq!(aquifer.calls, 0);
        assert_eq!(chunk.block(0, 0, 0), STONE);
        assert!(chunk.heightmap(HeightmapType::WorldSurfaceWg).is_none());

        // Existing mark: the walk appends, never clears.
        let mut chunk = fresh_chunk(&registry, 0, 0);
        chunk.mark_postprocessing(0, 0, 0);
        let err = fill_with_into(&mut chunk, 0, 0, &sampler, &mut aquifer, STONE)
            .unwrap_err();
        assert!(matches!(err, TerrainError::InvalidState));
        assert_eq!(aquifer.calls, 0);

        // Taller chunk containing the volume: previously a
        // silent contract breach, now rejected on height.
        let mut chunk = TerrainChunk::new(
            ChunkPos::new(0, 0),
            MIN_Y,
            HEIGHT + 16,
            &registry,
            SentinelStates,
        )
        .unwrap();
        let err = fill_with_into(&mut chunk, 0, 0, &sampler, &mut aquifer, STONE)
            .unwrap_err();
        assert!(matches!(err, TerrainError::InvalidVolume));
        assert_eq!(aquifer.calls, 0);
    }

    #[test]
    fn primed_wg_maps_are_fresh_but_other_maps_are_not() {
        let registry = terrain_registry();
        let sampler = ConstantSampler(1.0);
        let mut aquifer = StubAquifer::default();

        let mut chunk = fresh_chunk(&registry, 0, 0);
        chunk
            .prime_heightmaps(&[
                HeightmapType::OceanFloorWg,
                HeightmapType::WorldSurfaceWg,
            ])
            .unwrap();
        fill_with_into(&mut chunk, 0, 0, &sampler, &mut aquifer, STONE).unwrap();
        assert_eq!(chunk.block(0, MAX_Y, 0), STONE);

        // A non-WG map would survive the fill stale.
        let mut chunk = fresh_chunk(&registry, 0, 0);
        chunk
            .prime_heightmaps(&[HeightmapType::MotionBlocking])
            .unwrap();
        let err = fill_with_into(&mut chunk, 0, 0, &sampler, &mut aquifer, STONE)
            .unwrap_err();
        assert!(matches!(err, TerrainError::InvalidState));
        assert_eq!(chunk.block(0, 0, 0), AIR);
    }

    #[test]
    fn refill_and_bad_defaults_are_rejected() {
        let registry = terrain_registry();
        let sampler = ConstantSampler(-1.0);
        let mut aquifer = StubAquifer {
            water_below: Some(63),
            ..StubAquifer::default()
        };
        let mut chunk = fresh_chunk(&registry, 0, 0);
        fill_with_into(&mut chunk, 0, 0, &sampler, &mut aquifer, STONE).unwrap();
        let calls = aquifer.calls;
        let marks: usize = chunk.postprocessing().iter().map(Vec::len).sum();
        let err = fill_with_into(&mut chunk, 0, 0, &sampler, &mut aquifer, STONE)
            .unwrap_err();
        assert!(matches!(err, TerrainError::InvalidState));
        assert_eq!(aquifer.calls, calls);
        assert_eq!(
            chunk.postprocessing().iter().map(Vec::len).sum::<usize>(),
            marks
        );

        for bad in [AIR, VOID_AIR, WATER, LAVA] {
            let mut chunk = fresh_chunk(&registry, 0, 0);
            let mut aquifer = StubAquifer::default();
            let err = fill_with_into(&mut chunk, 0, 0, &sampler, &mut aquifer, bad)
                .unwrap_err();
            assert!(matches!(err, TerrainError::InvalidState), "{bad:?}");
            assert_eq!(aquifer.calls, 0);
            assert_eq!(chunk.block(0, 0, 0), AIR);
        }
    }

    #[test]
    fn caller_ids_must_classify_as_named() {
        // Offset registry: air=0 void_air=1 dirt=2 stone=3
        // water=4 lava=5, as in the production-shape test.
        let registry = offset_registry();
        let chunk = TerrainChunk::new(
            ChunkPos::new(0, 0),
            MIN_Y,
            HEIGHT,
            &registry,
            OffsetStates,
        )
        .unwrap();
        let good = TerrainIds {
            air: BlockStateId(0),
            stone: BlockStateId(3),
            water: BlockStateId(4),
            lava: BlockStateId(5),
        };
        assert!(check_ids(&chunk, good).is_ok());
        for bad in [
            TerrainIds { air: BlockStateId(1), ..good },
            TerrainIds { stone: BlockStateId(2), ..good },
            TerrainIds { lava: BlockStateId(4), ..good },
            TerrainIds { water: BlockStateId(3), ..good },
        ] {
            assert!(
                matches!(check_ids(&chunk, bad), Err(TerrainError::InvalidState)),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn fill_with_rejects_a_non_sentinel_registry() {
        let registry = offset_registry();
        let sampler = ConstantSampler(1.0);
        let mut aquifer = StubAquifer::default();
        let err = fill_with(&registry, 0, 0, &sampler, &mut aquifer, map).unwrap_err();
        assert!(matches!(err, TerrainError::InvalidState));
        assert_eq!(aquifer.calls, 0);
    }

    #[test]
    fn extreme_chunk_coords_wrap_like_the_vendored_walk() {
        let registry = terrain_registry();
        let sampler = ConstantSampler(-1.0);
        let mut aquifer = StubAquifer {
            water_below: Some(63),
            ..StubAquifer::default()
        };
        let (cx, cz) = (i32::MAX, i32::MIN);
        let fill = fill_with(&registry, cx, cz, &sampler, &mut aquifer, map).unwrap();
        assert_eq!(count(&fill, 12), 127 * 256);
        assert!(fill.fluid_updates.iter().all(|&(x, _, z)| {
            (0..16).contains(&x.wrapping_sub(cx.wrapping_shl(4)))
                && (0..16).contains(&z.wrapping_sub(cz.wrapping_shl(4)))
        }));
    }

    #[test]
    fn nan_density_goes_to_the_aquifer() {
        // The walk's solid test is `> 0.0` alone: NaN is
        // neither positive nor `<= 0`, yet it is an aquifer
        // decision, never a stone run. (Zero is covered by
        // `zero_density_is_the_aquifers_not_solid` above.)
        let registry = terrain_registry();
        let sampler = ConstantSampler(f32::NAN);
        let mut aquifer = StubAquifer::default();
        let fill =
            fill_with(&registry, 0, 0, &sampler, &mut aquifer, map).unwrap();
        assert_eq!(aquifer.calls, SUBCHUNKS * 4096);
        assert_eq!(count(&fill, 10), SUBCHUNKS * 4096);
        assert!(fill.world_surface_wg.iter().all(|&y| y == MIN_Y));

        // NaN with a `None` (solid) aquifer answer is stone.
        let mut aquifer = StubAquifer {
            solid: true,
            ..StubAquifer::default()
        };
        let fill =
            fill_with(&registry, 0, 0, &sampler, &mut aquifer, map).unwrap();
        assert_eq!(aquifer.calls, SUBCHUNKS * 4096);
        assert_eq!(count(&fill, 11), SUBCHUNKS * 4096);
    }
    #[test]
    fn check_fresh_rejects_stored_void_air() {
        // Stored void_air counts as air for `filled_sections`
        // and reads back as registry air, so only the palette
        // scan catches it; left in, it would survive in every
        // aquifer-air cell.
        let registry = terrain_registry();
        let mut chunk = TerrainChunk::new(
            ChunkPos::new(0, 0),
            MIN_Y,
            HEIGHT,
            &registry,
            SentinelStates,
        )
        .unwrap();
        chunk.set_block_raw(0, 0, 0, VOID_AIR).unwrap();
        assert!(chunk.filled_sections().next().is_none());
        assert_eq!(chunk.block(0, 0, 0), AIR);
        let sampler = ConstantSampler(1.0);
        let mut aquifer = StubAquifer::default();
        let err = fill_with_into(
            &mut chunk,
            0,
            0,
            &sampler,
            &mut aquifer,
            STONE,
        )
        .unwrap_err();
        assert!(matches!(err, TerrainError::InvalidState));
        assert_eq!(aquifer.calls, 0);
    }

    #[test]
    fn check_fresh_rejects_stage_heightmap_and_ticks() {
        use horizon_core::{
            position::BlockPos,
            ticks::{ScheduledTick, TickPriority, TickTypeId},
        };
        let registry = terrain_registry();
        let fresh = || {
            TerrainChunk::new(
                ChunkPos::new(0, 0),
                MIN_Y,
                HEIGHT,
                &registry,
                SentinelStates,
            )
            .unwrap()
        };
        // Production shape stays fresh: Biomes stage with the
        // two WG maps ensured at the floor.
        let mut staged = fresh();
        staged.set_generation_stage(PreLightChunkStage::Biomes);
        staged.ensure_heightmap(HeightmapType::OceanFloorWg);
        staged.ensure_heightmap(HeightmapType::WorldSurfaceWg);
        assert!(check_fresh(&staged, 0, 0).is_ok());

        let mut past_fill = fresh();
        past_fill.set_generation_stage(PreLightChunkStage::Terrain);
        assert!(matches!(
            check_fresh(&past_fill, 0, 0),
            Err(TerrainError::InvalidState)
        ));

        let mut primed = fresh();
        primed.ensure_heightmap(HeightmapType::MotionBlocking);
        assert!(matches!(
            check_fresh(&primed, 0, 0),
            Err(TerrainError::InvalidState)
        ));

        let mut ticked = fresh();
        let _ = ticked.block_ticks_mut().schedule(ScheduledTick {
            kind: TickTypeId(0),
            pos: BlockPos::new(0, 0, 0),
            trigger_tick: 0,
            priority: TickPriority::Normal,
            sub_tick_order: 0,
        });
        assert!(matches!(
            check_fresh(&ticked, 0, 0),
            Err(TerrainError::InvalidState)
        ));
    }

    #[test]
    fn check_ids_rejects_swapped_fluids_and_non_default_ids() {
        // Offset registry defaults: air=0 void_air=1 dirt=2
        // stone=3 water=4 lava=5. Swapped fluids classify
        // identically, so only exact-default checking catches
        // them; void_air as `air` is not the registry air the
        // walk skips writing.
        let registry = offset_registry();
        let chunk = TerrainChunk::new(
            ChunkPos::new(0, 0),
            MIN_Y,
            HEIGHT,
            &registry,
            OffsetStates,
        )
        .unwrap();
        let ids = |air, stone, water, lava| TerrainIds {
            air: BlockStateId(air),
            stone: BlockStateId(stone),
            water: BlockStateId(water),
            lava: BlockStateId(lava),
        };
        assert!(check_ids(&chunk, ids(0, 3, 4, 5)).is_ok());
        for bad in [ids(0, 3, 5, 4), ids(1, 3, 4, 5), ids(0, 2, 4, 5)] {
            assert!(
                matches!(
                    check_ids(&chunk, bad),
                    Err(TerrainError::InvalidState)
                ),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn aquifer_error_mid_fill_retains_writes_and_marks() {
        // Visit order is z, then x, then descending y, so the
        // first column is decided top-down: calls 1..=257 are
        // air (y 319..=63), water starts at call 258 (y 62).
        // Failing call 300 (y 20) retains the 42 water writes
        // and marks before it; nothing rolls back.
        let registry = terrain_registry();
        let mut chunk = TerrainChunk::new(
            ChunkPos::new(0, 0),
            MIN_Y,
            HEIGHT,
            &registry,
            SentinelStates,
        )
        .unwrap();
        let sampler = ConstantSampler(-1.0);
        let mut aquifer = StubAquifer {
            water_below: Some(63),
            fail_after: Some(300),
            ..StubAquifer::default()
        };
        let err = fill_with_into(
            &mut chunk,
            0,
            0,
            &sampler,
            &mut aquifer,
            STONE,
        )
        .unwrap_err();
        assert!(matches!(err, TerrainError::Aquifer(_)));
        assert_eq!(chunk.block(0, 62, 0), WATER);
        assert_eq!(chunk.block(0, 21, 0), WATER);
        assert_eq!(chunk.block(0, 20, 0), AIR);
        assert_eq!(chunk.block(0, MIN_Y, 0), AIR);
        assert_eq!(chunk.block(1, 62, 0), AIR);
        let marks: usize =
            chunk.postprocessing().iter().map(Vec::len).sum();
        assert_eq!(marks, 42);
    }

    #[derive(Debug)]
    struct FailingSampler;

    impl DensitySampler for FailingSampler {
        fn sample_value(
            &self,
            _context: &mut SamplerContext,
            _position: [i32; 3],
        ) -> Result<f32, SampleError> {
            Err(SampleError::CacheIdOutOfRange)
        }
    }

    #[test]
    fn sampler_error_leaves_chunk_unwritten_but_ensures_wg_maps() {
        // Density is bulk-sampled before writes, so a sampler
        // error writes nothing and never asks the aquifer;
        // the walk has already ensured both WG heightmaps.
        let registry = terrain_registry();
        let mut chunk = TerrainChunk::new(
            ChunkPos::new(0, 0),
            MIN_Y,
            HEIGHT,
            &registry,
            SentinelStates,
        )
        .unwrap();
        let mut aquifer = StubAquifer::default();
        let err = fill_with_into(
            &mut chunk,
            0,
            0,
            &FailingSampler,
            &mut aquifer,
            STONE,
        )
        .unwrap_err();
        assert!(matches!(err, TerrainError::Sample(_)));
        assert_eq!(aquifer.calls, 0);
        assert!(chunk.filled_sections().next().is_none());
        assert!(chunk
            .postprocessing()
            .iter()
            .all(|marks| marks.is_empty()));
        for kind in [
            HeightmapType::OceanFloorWg,
            HeightmapType::WorldSurfaceWg,
        ] {
            let map = chunk.heightmap(kind).expect("WG map ensured");
            assert_eq!(map.first_available(0, 0), Ok(MIN_Y));
        }
    }

    #[test]
    fn fill_with_rejects_void_air_aquifer_answer() {
        // void_air is in the registry, so the write succeeds;
        // the fill must still reject it as a non-answer
        // instead of silently mapping it to air. Storage
        // reads an all-void_air section back as plain air
        // (air-classified `non_air` shortcut), so only the
        // palette scans in `fill_with_into`/extraction see
        // it; without them this returned Ok all-air
        // (TEST4 tail §4 panic: `unwrap_err` on Ok).
        let registry = terrain_registry();
        let sampler = ConstantSampler(-1.0);
        let mut aquifer = StubAquifer {
            water_below: Some(63),
            fluid: VOID_AIR,
            ..StubAquifer::default()
        };
        let err = fill_with(&registry, 0, 0, &sampler, &mut aquifer, map)
            .unwrap_err();
        assert!(matches!(err, TerrainError::InvalidState));
    }

    #[test]
    fn fill_with_into_rejects_void_air_aquifer_answer() {
        // Production shape, same non-answer: the caller-owned
        // chunk must not come back Ok holding void_air that
        // reads as air, for the surface walk to keep.
        let registry = terrain_registry();
        let mut chunk = fresh_chunk(&registry, 0, 0);
        let sampler = ConstantSampler(-1.0);
        let mut aquifer = StubAquifer {
            water_below: Some(63),
            fluid: VOID_AIR,
            ..StubAquifer::default()
        };
        let err = fill_with_into(
            &mut chunk,
            0,
            0,
            &sampler,
            &mut aquifer,
            STONE,
        )
        .unwrap_err();
        assert!(matches!(err, TerrainError::InvalidState));
        // The void_air really was stored (palette-exact),
        // while cell reads collapse it to air — the storage
        // shortcut the palette scan exists to see past.
        assert!(chunk
            .section(0)
            .expect("section 0 exists")
            .any_state(|state| state == VOID_AIR));
        assert_eq!(chunk.block(0, MIN_Y, 0), AIR);
    }

    #[test]
    fn fill_with_into_rejects_non_fluid_solid_aquifer_answer() {
        // Offset registry: dirt=2 is a stored solid the
        // aquifer may not answer with (only registry air,
        // the default block, or a plain fluid). When the
        // post-fill scan rejected only air-classified
        // non-answers, this returned Ok and the surface
        // walk kept a dirt ocean floor.
        let registry = offset_registry();
        let mut chunk = TerrainChunk::new(
            ChunkPos::new(0, 0),
            MIN_Y,
            HEIGHT,
            &registry,
            OffsetStates,
        )
        .unwrap();
        let sampler = ConstantSampler(-1.0);
        let mut aquifer = StubAquifer {
            water_below: Some(63),
            air: BlockStateId(0),
            fluid: BlockStateId(2),
            ..StubAquifer::default()
        };
        let err = fill_with_into(
            &mut chunk,
            0,
            0,
            &sampler,
            &mut aquifer,
            BlockStateId(3),
        )
        .unwrap_err();
        assert!(matches!(err, TerrainError::InvalidState));
        // The dirt really was stored before rejection; on
        // Err the caller discards the chunk (no rollback).
        assert_eq!(chunk.block(0, MIN_Y, 0), BlockStateId(2));
    }

    #[test]
    fn grid_sampler_bulk_volume_matches_point_reads() {
        // Production density path: bulk sample_volume over the
        // exact chunk volume must equal per-cell grid reads in
        // vendored buffer order (no transpose), and a short
        // buffer is rejected before any write.
        let engine = crate::density::density_for_seed(0);
        let grid = ChunkDensity::new(&engine, 2, -3);
        let sampler = GridSampler { grid: &grid };
        let volume = DensityVolume::new(
            [16, HEIGHT, 16],
            [2 << 4, MIN_Y, -3 << 4],
            [1, 1, 1],
        )
        .unwrap();
        let mut buffer = vec![f32::NAN; volume.size()];
        let mut context = SamplerContext::sparse();
        sampler
            .sample_volume(&mut context, &mut buffer, volume)
            .unwrap();
        for lz in 0..16i32 {
            for lx in 0..16i32 {
                for iy in 0..HEIGHT {
                    let index = (lx as usize + lz as usize * 16)
                        * HEIGHT as usize
                        + iy as usize;
                    assert_eq!(
                        buffer[index],
                        grid.density(lx, MIN_Y + iy, lz) as f32,
                        "lx={lx} lz={lz} iy={iy}"
                    );
                }
            }
        }
        // Short buffer: the vendored trait contract
        // (check_buffer) rejects with
        // Volume(BufferTooShort) before any write;
        // ExactBufferSizeRequired is only for samplers
        // that also reject a longer buffer, which this
        // adapter is not (tail left untouched, below).
        let mut short = vec![0.0f32; volume.size() - 1];
        assert!(matches!(
            sampler.sample_volume(&mut context, &mut short, volume),
            Err(SampleError::Volume(DensityError::BufferTooShort))
        ));
        assert!(short.iter().all(|&v| v == 0.0));
        let mut long = vec![7.0f32; volume.size() + 1];
        sampler
            .sample_volume(&mut context, &mut long, volume)
            .unwrap();
        assert_eq!(long[volume.size()], 7.0);
    }

    #[test]
    fn fill_into_wrappers_reject_mismatched_grid() {
        // Production entries (`fill_into` caves-on,
        // `fill_into_no_caves` caves-off/degraded retry)
        // check the grid before freshness/ids/writes: a
        // grid sampled for another chunk is
        // InvalidVolume and the chunk stays fresh.
        let registry = terrain_registry();
        let engine = crate::density::density_for_seed(0);
        let grid = ChunkDensity::new(&engine, 2, -3);
        let mut chunk = fresh_chunk(&registry, 0, 0);
        let mut cache = AquiferCache::new();
        let err = fill_into(
            &mut chunk, 0, 0, &grid, &engine, &mut cache,
            SENTINEL_IDS)
            .unwrap_err();
        assert!(matches!(err, TerrainError::InvalidVolume));
        let err = fill_into_no_caves(
            &mut chunk, 0, 0, &grid, SENTINEL_IDS)
            .unwrap_err();
        assert!(matches!(err, TerrainError::InvalidVolume));
        assert_eq!(chunk.block(0, 0, 0), AIR);
        assert!(chunk.filled_sections().next().is_none());
    }
}
