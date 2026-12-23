//! live48 lane: resident feature region (`TerrainRegion` +
//! `TerrainFeatureAccess`) — Bedrock-side wrapper over the vendored
//! Horizon code, read not copied.
//!
//! Vendored source: `crates/horizon-world/src/worldgen/
//! feature_region.rs` (830 lines at last count; counts drift). It owns a
//! set of resident pre-light `TerrainChunk`s (sorted by chunk x then
//! z, grid/sparse index, 1..=4096 chunks, one shared registry /
//! min_y / height) and answers the feature/placement queries over
//! them: `block`, `scan_column`, `biome_at`/`noise_biome` (gated on
//! the chunk's generated status), `set_block_worldgen` (storage
//! only), scheduled block/fluid ticks into the chunks' proto tick
//! containers, and a `PlacementContext` impl (fluid state / water /
//! block tags only after `with_block_bindings`, heightmaps primed on
//! demand, `layer_block`, sea level, world seed, postprocessing
//! marks). `TerrainFeatureAccess` is the `FeatureWorld` +
//! `PlacementContext` face: every write goes through a caller
//! closure `(region, pos, state, flags) -> Result<bool, RegionError>`
//! after the optional `GenerationWriteZone` radius and upgrade-height
//! gates (`with_write_zone` / `with_upgrade_height` /
//! `with_upgrade_center`); destruction is an air replacement through
//! that same closure. Storage alone implements no neighbour updates,
//! block entities, POIs or lighting — the write closure owns those
//! effects, exactly as the vendored header states.
//!
//! What this file adds: no re-exports (callers name vendored types
//! through `horizon_world` directly), a
//! thin `FeatureRegion` newtype whose constructors/accessors delegate
//! 1:1 (no reimplemented indexing, heightmap, tick or tag logic), a
//! `PlacementContext` impl delegating exactly the methods
//! `TerrainRegion` itself overrides (all other trait methods keep
//! the trait defaults, identical to using the vendored type
//! directly), `access*` constructors for `TerrainFeatureAccess`, and
//! the storage-only write closure for callers that want vanilla
//! worldgen semantics with no extra effects. `FeatureRegion` does
//! NOT implement `FeatureWorld`: neither does vendored
//! `TerrainRegion` — feature bodies take the `access*` value.
//!
//! LIVE, bounded slice only (re-grep of the live tree,
//! 2026-12-18, docs/snapshots excluded; not phone-proven):
//!
//! - `run_bounded_cell_region` has a production caller:
//!   `run_cell_feature` in `src/features.rs` (behind the
//!   ore / scattered-ore / replace-blob bodies). Horizon's
//!   feature bodies run over resident `TerrainChunk`s in the
//!   synthetic air/stone registry those bodies already decode
//!   against; recorded writes are the output the caller
//!   stamps. The local `HorizonCellWorld` duplicate this
//!   replaced is deleted. The body runs over
//!   `RecordedFeatureWorld`, which intercepts every write
//!   path (`set_block`, `set_section_block` — the path
//!   vendored `OreFeature::place` writes exclusively
//!   through — `set_chunk_block`, destroy via the closure)
//!   and records each accepted write once, in order,
//!   duplicates included. The former lossy entry that
//!   handed bodies the bare vendored access (section/chunk
//!   writes landed in resident storage, bypassed the
//!   recording closure, and ore cells were dropped with
//!   the chunks) is deleted; there is one bounded entry
//!   and one write-recording owner.
//! - The bridge index authority is live: `BRIDGE_MIN_Y` /
//!   `BRIDGE_HEIGHT` / `checked_bridge_block_index` in
//!   `worldgen::ChunkData::{block_at,set_block}`
//!   (`src/worldgen.rs:17081`, `:17121`, `:17126`, `:17137`),
//!   `bridge_block_index` / checked form in the structure
//!   overlay and biome subchunk storage
//!   (`src/worldgen.rs:17511`, `:17530`, `:20583`, `:20701`),
//!   dimension chunk/biome storage (`src/dimensions.rs:6981`,
//!   `:7091`) and the biome-override storage
//!   (`src/server.rs:2172`, `:2180`). The local duplicate
//!   cell-index formulas at those sites are deleted.
//!
//! NOT live: the full-volume entry (`assemble_resident_region`
//! / `run_resident_region` / `finish_resident_region`,
//! `import_chunk` / `export_chunk`, `neighbourhood_specs`)
//! has zero production callers. It is compile-enforced
//! test-support only: every parked item below (full-volume
//! entry, import/export/specs/output, `RuntimeIdTable` +
//! coverage, the delegating `FeatureRegion` methods beyond
//! `new`/`with_bounds`/`access`, and its `Deref`/
//! `PlacementContext` impls) is `#[cfg(test)]`, so none of
//! it exists in a production build or can gain a production
//! caller by accident; the integrator must deliberately
//! un-gate and re-publish it in the wiring change. The
//! bounded live path's own helpers (`FeatureRegion`,
//! `storage_write`, `recorded_effects`) are private for the
//! same reason: their only callers are inside this module. The Bedrock-runtime-id <-> Java
//! `BlockStateId` table gap is now closed in this file:
//! `RuntimeIdTable::build` extracts both directions from
//! data already in the tree (the Bedrock registry in
//! `data/block_registry.txt` via `crate::registry`, whose
//! strict Bedrock<->Horizon state translator is the single
//! owner) against whatever Java [`BlockRegistry`] the
//! caller supplies, with coverage/loss counted, never
//! fabricated. The table is bound to that registry by a
//! state-order fingerprint: `run_resident_region_with_table`
//! refuses a different registry (whose `BlockStateId`s would
//! silently mean other blocks) and a registry whose air
//! does not round-trip, both before any cell is read, and
//! supplies the mapping closures itself so they cannot be
//! paired with the wrong table. Exact remaining blocker
//! (integrator-owned shared files, not this lane): the
//! vanilla bundle is now fetched locally (`worldgen-bundle/`,
//! `horizon-resources/facts.json`, `.local-bundle/` on disk,
//! 2026-12-18; all gitignored fetch-at-install, never
//! redistributed), but no production code builds a real
//! Java registry from it to build that table against (only
//! synthetic registries are constructed in `src/`), no
//! production `TerrainBlockStates` over whole live chunks
//! (the `CellStates` in `features.rs` covers only the
//! bounded synthetic registry), and no resident 3x3
//! neighbourhood assembly over `worldgen::ChunkData` exist
//! in `src/`. Until
//! the integrator supplies those inputs and wires one call
//! in `worldgen`/`features`/`dimensions`, whole-chunk
//! feature placement does not run on a region — do not
//! count this file as that wiring, and no PASS/vanilla
//! claim is made here.
//!
//! Duplicate status: `HorizonVegWorld` (`src/features.rs:3560`,
//! live callers `:6126`, `:6285`; lines drift) still duplicates the
//! region's query surface for vegetation/fungus placement
//! against a synthetic registry and is NOT deletable today
//! (a `TerrainRegion` cannot read Bedrock block names);
//! deleting it before the bridge above lands would break
//! live generation, keeping both after would leave two
//! feature-world authorities. Write recording is no
//! longer a reason to keep it: the duplicate records
//! `set_block` + `set_section_block` + destroy into its
//! overlay/writes, and `RecordedFeatureWorld` now records
//! the same three paths (plus `set_chunk_block`) over the
//! resident region, so the integrator can migrate the
//! write side without losing section writes. Tick /
//! postprocessing capture is likewise closed here:
//! `RecordedFeatureWorld` records every accepted
//! `schedule_block_tick` / `schedule_fluid_tick` /
//! `mark_postprocessing` (see `RecordedFeatureEffects`)
//! instead of leaving them only in proto containers the
//! bounded entry drops with the region; the production
//! bounded entry now returns them beside the writes
//! (third tuple element); stamping them is still
//! integrator-owned (shared file), so those effects are
//! returned, not yet stamped. The fields stay
//! module-private, but `pub(crate)` slice accessors
//! (`block_ticks` / `fluid_ticks` / `postprocessing`)
//! plus `is_empty` / `counts` are the read surface, so
//! the integrator can stamp in call order without this
//! file re-publishing mutable fields. The sole
//! production caller `run_cell_feature` in
//! `src/features.rs` destructures the 3-tuple
//! `Ok((_placed, writes, effects))` and logs unstamped
//! effects via `is_empty` / `counts` instead of dropping
//! them silently (re-grep 2026-12-18; the earlier
//! 2-tuple mismatch is resolved integrator-side).
//! Wave-2 demote (compile-enforced, zero external
//! readers at re-grep): the test-only `BridgeError`
//! variants (`UnmappedRuntime`, `UnmappedState`,
//! `StateOutsideRegistry`, `RegistryMismatch`,
//! `AirNotMapped`) plus the `pub(crate)` fields/methods
//! of the `#[cfg(test)]` resident/table types are
//! `#[cfg(test)]`/private, so production keeps only
//! `InvalidVolume`/`Terrain`. The remaining deletion
//! blocker is the query surface (name reads,
//! survives/sturdy, seed/sea/freeze), not feature-write
//! or tick/postprocessing capture. Even vendored,
//! `TerrainFeatureAccess` is constructed only through this
//! file's `access*` / bounded entry in production;
//! `generator_decoration.rs` wraps a bare `TerrainRegion`
//! in its own `World` type.
//!
//! Integrator wiring, once the blocked inputs exist (first
//! un-gate the `#[cfg(test)]` items and re-publish them;
//! then one call; `storage_write` or an effects closure as `write`,
//! output chunks matched by position, persist the advanced
//! tick clock; any error aborts with no partial output):
//! ```ignore
//! use crate::live48::feature_region::{
//!     neighbourhood_specs, run_resident_region_with_table,
//!     storage_write, RuntimeIdTable, BRIDGE_HEIGHT, BRIDGE_MIN_Y,
//! };
//! let table = RuntimeIdTable::build(&registry); // once
//! let specs = neighbourhood_specs(center, 1, stage).unwrap();
//! let (placed, output) = run_resident_region_with_table(
//!     &specs, BRIDGE_MIN_Y, BRIDGE_HEIGHT, &registry, &table,
//!     &properties, generation, Some(&bindings), Some(seed),
//!     Some((game_time, next_tick_order)), Some((center, 1)),
//!     |pos, lx, y, lz| chunk_at(pos).block_at(lx, y, lz),
//!     storage_write,
//!     |world| place_features(world),
//! )?;
//! ```

use horizon_core::position::ChunkPos;
#[cfg(test)]
use horizon_core::position::BlockPos;
use horizon_world::{
    heightmap::HeightmapType,
    registry::{BlockRegistry, BlockStateId},
    worldgen::{
        anchor::WorldGenerationContext,
        feature::FeatureWorld,
        feature_region::{RegionError, TerrainFeatureAccess, TerrainRegion},
        placement::{LayerBlock, PlacementContext, PlacementQueryError},
        terrain::{PreLightChunkStage, TerrainBlockStates, TerrainChunk, TerrainError},
    },
};
#[cfg(test)]
use horizon_world::{
    tick_data::TickKind,
    worldgen::{
        biome_chunk::BiomeRegion,
        block_feature::FeatureBlockBindings,
        write_zone::{GenerationWriteZone, UpgradeWriteHeight},
    },
};

/// Storage-only write policy for [`FeatureRegion::access`]: the
/// vendored `set_block_worldgen` (proto-chunk write + its
/// heightmaps, no neighbour/block-entity/POI/light effects).
/// Returns `true` when storage accepted the write, including the
/// vendored out-of-build-height void-air no-op. Callers needing
/// effects pass their own closure instead; flags reach it verbatim.
fn storage_write<'r, B: TerrainBlockStates>(
    region: &mut TerrainRegion<'r, B>,
    position: [i32; 3],
    state: BlockStateId,
    _flags: i32,
) -> Result<bool, RegionError> {
    region.set_block_worldgen(position, state)?;
    Ok(true)
}

/// Bedrock-side handle on a vendored [`TerrainRegion`]. Every method
/// delegates; see the module header for the live bounded
/// slice and what blocks whole-chunk production use.
struct FeatureRegion<'r, B: TerrainBlockStates> {
    inner: TerrainRegion<'r, B>,
}

impl<'r, B: TerrainBlockStates> FeatureRegion<'r, B> {
    /// Wrap resident chunks. Vendored preconditions, unchanged:
    /// 1..=4096 chunks, unique positions, identical min_y / height /
    /// registry pointer, else `RegionError::InvalidChunks`. Chunks
    /// are sorted by x then z inside the region.
    fn new(
        chunks: Vec<TerrainChunk<'r, B>>,
        generation: WorldGenerationContext,
    ) -> Result<Self, RegionError> {
        Ok(Self {
            inner: TerrainRegion::new(chunks, generation)?,
        })
    }

    /// Report dimension bounds to feature bodies instead of the
    /// resident window (see vendored `with_bounds`).
    fn with_bounds(self, min_y: i32, max_y: i32) -> Self {
        Self {
            inner: self.inner.with_bounds(min_y, max_y),
        }
    }

    /// Bind fluid/tag query tables. The bindings' registry must be
    /// the chunks' registry (pointer identity), else
    /// `RegionError::InvalidBindings`. Without this, `fluid_state` /
    /// `water_at` / `block_matches_tag` answer
    /// `PlacementQueryError::Unavailable`, as vendored.
    #[cfg(test)]
    fn with_block_bindings(
        self,
        bindings: &FeatureBlockBindings<'r>,
    ) -> Result<Self, RegionError> {
        Ok(Self {
            inner: self.inner.with_block_bindings(bindings)?,
        })
    }

    /// World seed for seed-derived features (`world_seed` query).
    #[cfg(test)]
    fn with_world_seed(self, seed: i64) -> Self {
        Self {
            inner: self.inner.with_world_seed(seed),
        }
    }

    /// Owning world's game time and next scheduled-tick order.
    #[cfg(test)]
    fn with_tick_clock(self, game_time: i64, next_tick_order: i64) -> Self {
        Self {
            inner: self.inner.with_tick_clock(game_time, next_tick_order),
        }
    }

    /// `(game_time, next_tick_order)`; read back after placement so
    /// the caller persists the advanced tick order.
    #[cfg(test)]
    fn tick_clock(&self) -> (i64, i64) {
        self.inner.tick_clock()
    }

    /// Schedule a raw block/fluid tick into the containing chunk's
    /// proto tick container (`RegionError::MissingChunk` outside the
    /// region). Tick identities are default block-state ids / fluid
    /// discriminants, per the vendored contract.
    #[cfg(test)]
    fn schedule_tick(
        &mut self,
        kind: TickKind,
        tick: horizon_core::ticks::ScheduledTick,
    ) -> Result<bool, RegionError> {
        self.inner.schedule_tick(kind, tick)
    }

    /// Release the resident chunks, ordered by x then z; match them
    /// back to caller chunks by position.
    #[cfg(test)]
    fn into_chunks(self) -> Vec<TerrainChunk<'r, B>> {
        self.inner.into_chunks()
    }

    #[cfg(test)]
    fn chunks(&self) -> impl Iterator<Item = &TerrainChunk<'r, B>> {
        self.inner.chunks()
    }

    #[cfg(test)]
    fn chunk(&self, x: i32, z: i32) -> Result<&TerrainChunk<'r, B>, RegionError> {
        self.inner.chunk(x, z)
    }

    #[cfg(test)]
    fn chunk_mut(
        &mut self,
        x: i32,
        z: i32,
    ) -> Result<&mut TerrainChunk<'r, B>, RegionError> {
        self.inner.chunk_mut(x, z)
    }

    /// Block state at a world position; `MissingChunk` when the
    /// containing chunk is not resident.
    #[cfg(test)]
    fn block(&self, position: [i32; 3]) -> Result<BlockStateId, RegionError> {
        self.inner.block(position)
    }

    /// Column walk within one chunk (vendored `scan_column`).
    #[cfg(test)]
    fn scan_column(
        &self,
        position: [i32; 3],
        step: i32,
        limit: i32,
        keep: impl FnMut(BlockStateId) -> bool,
    ) -> Result<i32, RegionError> {
        self.inner.scan_column(position, step, limit, keep)
    }

    /// Biome at a block position, gated on the containing chunk
    /// having reached the biomes stage (`BiomesNotGenerated`).
    #[cfg(test)]
    fn biome_at<'b, T: Clone>(
        &self,
        biomes: &'b BiomeRegion<T>,
        position: BlockPos,
    ) -> Result<&'b T, RegionError> {
        self.inner.biome_at(biomes, position)
    }

    /// Biome at a quart position, same stage gate as `biome_at`.
    #[cfg(test)]
    fn noise_biome<'b, T: Clone>(
        &self,
        biomes: &'b BiomeRegion<T>,
        quart: [i32; 3],
    ) -> Result<&'b T, RegionError> {
        self.inner.noise_biome(biomes, quart)
    }

    /// Storage mutation only; write policy/effects belong to the
    /// `access*` closure (or the caller around this call).
    #[cfg(test)]
    fn set_block_worldgen(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
    ) -> Result<BlockStateId, RegionError> {
        self.inner.set_block_worldgen(position, state)
    }

    /// The vendored region itself, for APIs that name it directly
    /// (e.g. `TerrainBulkAccess::new`).
    #[cfg(test)]
    fn inner(&self) -> &TerrainRegion<'r, B> {
        &self.inner
    }

    #[cfg(test)]
    fn inner_mut(&mut self) -> &mut TerrainRegion<'r, B> {
        &mut self.inner
    }

    #[cfg(test)]
    fn into_inner(self) -> TerrainRegion<'r, B> {
        self.inner
    }

    /// `FeatureWorld` + `PlacementContext` face with no write gates.
    /// `write` owns mutation policy/effects and receives every
    /// update flag verbatim; [`storage_write`] is the no-effects
    /// policy.
    fn access<F>(&mut self, write: F) -> TerrainFeatureAccess<'_, 'r, B, F>
    where
        F: FnMut(&mut TerrainRegion<'r, B>, [i32; 3], BlockStateId, i32) -> Result<bool, RegionError>,
    {
        TerrainFeatureAccess::new(&mut self.inner, write)
    }

    /// As [`access`](Self::access), with the horizontal write radius
    /// around `center` applied before the write closure runs
    /// (vanilla decoration: radius 1 over the 3x3 neighbourhood).
    #[cfg(test)]
    fn access_in_zone<F>(
        &mut self,
        center: ChunkPos,
        radius: i32,
        write: F,
    ) -> TerrainFeatureAccess<'_, 'r, B, F>
    where
        F: FnMut(&mut TerrainRegion<'r, B>, [i32; 3], BlockStateId, i32) -> Result<bool, RegionError>,
    {
        TerrainFeatureAccess::new(&mut self.inner, write)
            .with_write_zone(GenerationWriteZone::new(center, radius))
    }

    /// As [`access_in_zone`](Self::access_in_zone), plus the upgrade
    /// write-height gate read live from the resident centre chunk
    /// (`RegionError::MissingChunk` when `center` is not resident).
    #[cfg(test)]
    fn access_upgrading<F>(
        &mut self,
        center: ChunkPos,
        radius: i32,
        write: F,
    ) -> Result<TerrainFeatureAccess<'_, 'r, B, F>, RegionError>
    where
        F: FnMut(&mut TerrainRegion<'r, B>, [i32; 3], BlockStateId, i32) -> Result<bool, RegionError>,
    {
        TerrainFeatureAccess::new(&mut self.inner, write)
            .with_write_zone(GenerationWriteZone::new(center, radius))
            .with_upgrade_center(center)
    }

    /// As [`access`](Self::access), with an explicit upgrade height
    /// interval instead of the centre chunk's live state.
    #[cfg(test)]
    fn access_with_upgrade_height<F>(
        &mut self,
        height: UpgradeWriteHeight,
        write: F,
    ) -> TerrainFeatureAccess<'_, 'r, B, F>
    where
        F: FnMut(&mut TerrainRegion<'r, B>, [i32; 3], BlockStateId, i32) -> Result<bool, RegionError>,
    {
        TerrainFeatureAccess::new(&mut self.inner, write).with_upgrade_height(height)
    }
}

#[cfg(test)]
impl<'r, B: TerrainBlockStates> std::ops::Deref for FeatureRegion<'r, B> {
    type Target = TerrainRegion<'r, B>;
    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

#[cfg(test)]
impl<B: TerrainBlockStates> std::ops::DerefMut for FeatureRegion<'_, B> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

/// Delegates exactly the methods vendored `TerrainRegion`
/// overrides; every other `PlacementContext` method keeps the trait
/// default, so placement chains see identical answers through this
/// wrapper and through the vendored type.
#[cfg(test)]
impl<B: TerrainBlockStates> PlacementContext for FeatureRegion<'_, B> {
    fn block_registry(&self) -> Option<&horizon_world::registry::BlockRegistry> {
        self.inner.block_registry()
    }
    fn fluid_state(
        &mut self,
        position: [i32; 3],
    ) -> Result<horizon_world::fluid::FluidState, PlacementQueryError> {
        self.inner.fluid_state(position)
    }
    fn water_at(&mut self, position: [i32; 3]) -> Result<bool, PlacementQueryError> {
        self.inner.water_at(position)
    }
    fn block_matches_tag(
        &mut self,
        position: [i32; 3],
        tag: &str,
    ) -> Result<bool, PlacementQueryError> {
        self.inner.block_matches_tag(position, tag)
    }
    fn schedule_block_tick(
        &mut self,
        position: [i32; 3],
        block: BlockStateId,
        delay: i32,
    ) -> Result<(), PlacementQueryError> {
        self.inner.schedule_block_tick(position, block, delay)
    }
    fn schedule_fluid_tick(
        &mut self,
        position: [i32; 3],
        fluid: horizon_world::fluid::FluidKind,
        delay: i32,
    ) -> Result<(), PlacementQueryError> {
        self.inner.schedule_fluid_tick(position, fluid, delay)
    }
    fn sea_level(&mut self) -> Result<i32, PlacementQueryError> {
        self.inner.sea_level()
    }
    fn world_seed(&mut self) -> Result<i64, PlacementQueryError> {
        self.inner.world_seed()
    }
    fn mark_postprocessing(&mut self, position: [i32; 3]) -> Result<(), PlacementQueryError> {
        self.inner.mark_postprocessing(position)
    }
    fn generation(&self) -> WorldGenerationContext {
        self.inner.generation()
    }
    fn block_state(&mut self, position: [i32; 3]) -> Result<BlockStateId, PlacementQueryError> {
        self.inner.block_state(position)
    }
    fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
        self.inner.min_y()
    }
    fn max_y(&mut self) -> Result<i32, PlacementQueryError> {
        self.inner.max_y()
    }
    fn height(
        &mut self,
        kind: HeightmapType,
        x: i32,
        z: i32,
    ) -> Result<i32, PlacementQueryError> {
        self.inner.height(kind, x, z)
    }
    fn layer_block(&mut self, position: [i32; 3]) -> Result<LayerBlock, PlacementQueryError> {
        self.inner.layer_block(position)
    }
}

/// Bedrock build volume the bridge must be fed, pinned here
/// because this stage-A file cannot import `crate::worldgen`:
/// `MIN_Y = -64`, `MAX_Y = 319` there, so height is 384. The
/// integrator asserts these equal the worldgen constants at the
/// call site (the live `block_at`/`set_block` already
/// `debug_assert` that equality); every resident chunk must
/// share this pair or `TerrainRegion::new` rejects the set
/// (`InvalidChunks`). The `WorldGenerationContext` need NOT
/// agree: vendored `TerrainRegion::new` combines it with the
/// chunk volume (`with_generator`: max of minima, min of
/// heights), so a generator volume wider than the resident
/// volume is clamped, not rejected.
pub(crate) const BRIDGE_MIN_Y: i32 = -64;
pub(crate) const BRIDGE_HEIGHT: i32 = 384;

/// Why a bridge crossing failed. Mapping gaps are hard errors by
/// contract: an unmapped runtime id or state is never silently
/// substituted with air/default, because that would delete live
/// blocks (import) or feature writes (export) without a trace.
#[derive(Debug)]
pub(crate) enum BridgeError {
    /// `state_for_runtime` returned `None`; `at` is `[lx, y, lz]`
    /// (local x/z, world y) of the first offending cell.
    #[cfg(test)]
    UnmappedRuntime { runtime: i32, at: [i32; 3] },
    /// `runtime_for_state` returned `None`; same `at` convention.
    #[cfg(test)]
    UnmappedState { state: BlockStateId, at: [i32; 3] },
    /// `state_for_runtime` returned a state the registry does not
    /// contain. Vendored section storage rejects such a state,
    /// but only as an untyped io error; this check names the
    /// runtime id and cell instead. `runtime` is the id that
    /// mapped to it; `at` as above.
    #[cfg(test)]
    StateOutsideRegistry {
        runtime: i32,
        state: BlockStateId,
        at: [i32; 3],
    },
    /// Volume outside the vendored heightmap bounds, checked
    /// before any cell is read: `min_y` a multiple of 16 in
    /// `-2032..=2031`, `height` a multiple of 16 in `16..=4064`,
    /// `min_y + height <= 2032`. Mirrors `Heightmap::new`
    /// exactly, so an unusable volume is always this variant,
    /// never a leaked `Terrain(Heightmap(InvalidBounds))`.
    InvalidVolume { min_y: i32, height: i32 },
    /// A `RuntimeIdTable` was paired with a Java registry
    /// other than the one it was built against (fingerprint
    /// mismatch): its `BlockStateId`s would name different
    /// blocks in that registry, so the run is refused before
    /// any cell is read instead of importing/exporting the
    /// wrong blocks silently.
    #[cfg(test)]
    RegistryMismatch {
        table_java_states: usize,
        registry_states: usize,
    },
    /// The table's registry has no default `minecraft:air`
    /// state round-tripping to the Bedrock air runtime id
    /// (absent, or mapped elsewhere): import skips only
    /// default-air cells and export must emit the air
    /// runtime for them, so no resident run may start.
    #[cfg(test)]
    AirNotMapped,
    /// Vendored terrain failure (registry without air/void_air,
    /// heightmap priming).
    Terrain(TerrainError),
}

impl std::fmt::Display for BridgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            #[cfg(test)]
            Self::UnmappedRuntime { runtime, at } => {
                write!(f, "no Java state for Bedrock runtime id {runtime} at {at:?}")
            }
            #[cfg(test)]
            Self::UnmappedState { state, at } => {
                write!(f, "no Bedrock runtime id for Java state {state:?} at {at:?}")
            }
            #[cfg(test)]
            Self::StateOutsideRegistry { runtime, state, at } => {
                write!(
                    f,
                    "Bedrock runtime id {runtime} mapped to Java state {state:?} \
                     outside the registry at {at:?}"
                )
            }
            Self::InvalidVolume { min_y, height } => {
                write!(f, "invalid bridge volume min_y={min_y} height={height}")
            }
            #[cfg(test)]
            Self::RegistryMismatch {
                table_java_states,
                registry_states,
            } => {
                write!(
                    f,
                    "runtime-id table built for a {table_java_states}-state Java \
                     registry paired with a {registry_states}-state registry"
                )
            }
            #[cfg(test)]
            Self::AirNotMapped => {
                write!(
                    f,
                    "Java registry air does not round-trip to the Bedrock air runtime id"
                )
            }
            Self::Terrain(e) => write!(f, "terrain bridge failure: {e}"),
        }
    }
}

impl std::error::Error for BridgeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Terrain(e) => Some(e),
            _ => None,
        }
    }
}

impl From<TerrainError> for BridgeError {
    fn from(value: TerrainError) -> Self {
        Self::Terrain(value)
    }
}

/// Index of one cell in exported blocks: the live `ChunkData`
/// order, `sub * 4096 | lx << 8 | lz << 4 | ly` with
/// `sub = (y - min_y) / 16`, `ly = (y - min_y) % 16`.
///
/// # Panics
/// On `lx`/`lz` outside `0..16`, `y < min_y`, or a `y - min_y`
/// that overflows `i32`/`usize` arithmetic: unchecked, those
/// silently alias a different cell (`lx = 16` is the next
/// subchunk's first cell, `lz = 16` the next column, a wrapped
/// `dy` lands in a low subchunk), so misuse is a loud panic,
/// never a wrong-but-plausible index. Callers with untrusted
/// coordinates use [`checked_bridge_block_index`], which also
/// bounds `y` by the volume height (this form cannot: it is not
/// given one).
pub(crate) fn bridge_block_index(min_y: i32, lx: i32, y: i32, lz: i32) -> usize {
    let dy = y
        .checked_sub(min_y)
        .filter(|&dy| dy >= 0)
        .map(|dy| dy as usize)
        .filter(|_| (0..16).contains(&lx) && (0..16).contains(&lz));
    let Some(dy) = dy else {
        panic!("bridge cell out of contract: min_y={min_y} lx={lx} y={y} lz={lz}");
    };
    (dy / 16)
        .checked_mul(4096)
        .and_then(|base| base.checked_add((lx as usize) << 8 | (lz as usize) << 4 | (dy % 16)))
        .unwrap_or_else(|| {
            panic!("bridge cell out of contract: min_y={min_y} lx={lx} y={y} lz={lz}")
        })
}

/// The one bridge-volume authority: `Some(top)` iff the volume
/// is inside the vendored heightmap bounds (see
/// [`BridgeError::InvalidVolume`]). Import, assemble and the
/// checked index all gate on this, so no path admits a volume
/// another path rejects.
fn valid_bridge_volume(min_y: i32, height: i32) -> Option<i32> {
    min_y.checked_add(height).filter(|&top| {
        (-2032..=2031).contains(&min_y)
            && min_y % 16 == 0
            && (16..=4064).contains(&height)
            && height % 16 == 0
            && top <= 2032
    })
}

/// [`bridge_block_index`] with full bounds: `None` unless
/// `lx, lz in 0..16`, the volume itself is a valid bridge
/// volume (section-aligned `min_y`, `height` a multiple of 16
/// in `16..=4064`, top `<= 2032` — a partial top section has
/// no exported cells, and an unaligned/oversized volume has
/// no exported `blocks` at all, so admitting its rows would
/// index past, or resize live storage toward, a fiction), and
/// `min_y <= y < min_y + height`. The result is then always
/// `< (height / 16) * 4096`, the exported block count.
pub(crate) fn checked_bridge_block_index(
    min_y: i32,
    height: i32,
    lx: i32,
    y: i32,
    lz: i32,
) -> Option<usize> {
    if !(0..16).contains(&lx)
        || !(0..16).contains(&lz)
        || valid_bridge_volume(min_y, height).is_none()
    {
        return None;
    }
    let dy = y.checked_sub(min_y)?;
    if dy < 0 || dy >= height {
        return None;
    }
    Some(bridge_block_index(min_y, lx, y, lz))
}

/// Import one live chunk into resident form. Contract:
///
/// - `runtime_at(lx, y, lz)` reads the live chunk (local x/z,
///   world y); over `ChunkData` that is `block_at`, whose
///   truncated storage already reads air above the stored range,
///   so the full volume is always readable.
/// - `state_for_runtime` is total over every runtime id present,
///   maps the Bedrock air runtime to the registry's default
///   `minecraft:air` state (only those cells are skipped; the
///   fresh chunk is already air — `cave_air`/`void_air` results
///   are written to section storage verbatim, but vanilla
///   proto-chunk reads collapse an all-air section to default
///   air, so a cave/void cell reads and exports back as air
///   unless its section also holds a non-air block), and returns
///   only states the registry contains. `None` aborts the whole
///   import with [`BridgeError::UnmappedRuntime`], a foreign
///   state with [`BridgeError::StateOutsideRegistry`] — no
///   partial chunk escapes either way.
/// - `runtime_at` must be pure and is called once per cell
///   (`height * 256` times), in `y`, then `lx`, then `lz`
///   order; the first failing cell in that order is the one
///   the error names. `state_for_runtime` is memoized per
///   distinct runtime id within the chunk (a resident volume
///   repeats a few hundred ids over ~98k cells, and the
///   production mapping is a hash-table lookup), so it is
///   called once per distinct id, at that id's first cell in
///   walk order — a failure still names that first cell, and
///   a stateful mapping that would answer differently later
///   cannot import an inconsistent chunk: the first answer
///   is the one every cell with that id gets.
/// - Cells are written storage-only (`set_block_raw`): no
///   neighbour updates, block entities, POIs or lighting, exactly
///   the vendored proto-chunk semantics. Afterwards the stage's
///   heightmaps are primed from the filled storage and only then
///   is `stage` assigned, so later `set_block_worldgen` writes
///   maintain the maps that stage owns and `biome_at`'s stage
///   gate sees the caller's declared stage. Declaring a stage
///   the live chunk has not reached is a caller lie this function
///   cannot detect.
/// - The imported chunk starts with empty scheduled-tick and
///   postprocessing containers and no block entities: the live
///   side's pending ticks/marks are not carried in (mirroring
///   the export side, where draining them is caller-owned), so
///   a caller that needs them re-schedules/re-marks after
///   import.
/// - All chunks of one region must be imported over the same
///   registry pointer, `min_y` and `height` (see
///   [`BRIDGE_MIN_Y`]); the bindings passed to
///   [`FeatureRegion::with_block_bindings`] must share that
///   registry too.
#[cfg(test)]
fn import_chunk<'r, B: TerrainBlockStates>(
    position: ChunkPos,
    min_y: i32,
    height: i32,
    registry: &'r BlockRegistry,
    properties: B,
    stage: PreLightChunkStage,
    mut runtime_at: impl FnMut(i32, i32, i32) -> i32,
    mut state_for_runtime: impl FnMut(i32) -> Option<BlockStateId>,
) -> Result<TerrainChunk<'r, B>, BridgeError> {
    // Mirror Heightmap::new's bounds exactly (see InvalidVolume):
    // validating here keeps every unusable volume in one variant
    // and guarantees neither closure runs for a rejected volume.
    let top = valid_bridge_volume(min_y, height)
        .ok_or(BridgeError::InvalidVolume { min_y, height })?;
    let mut chunk = TerrainChunk::new(position, min_y, height, registry, properties)?;
    let air = registry
        .default_state("minecraft:air")
        .ok_or(BridgeError::Terrain(TerrainError::MissingAir))?;
    // Memoized per distinct runtime id (see the contract
    // above): only successes are cached, a failure aborts at
    // its first cell anyway. The foreign-state check runs
    // once per distinct id for the same reason.
    let mut mapped: std::collections::HashMap<i32, BlockStateId> =
        std::collections::HashMap::new();
    for y in min_y..top {
        for lx in 0..16 {
            for lz in 0..16 {
                let runtime = runtime_at(lx, y, lz);
                let state = match mapped.get(&runtime) {
                    Some(&state) => state,
                    None => {
                        let state =
                            state_for_runtime(runtime).ok_or(BridgeError::UnmappedRuntime {
                                runtime,
                                at: [lx, y, lz],
                            })?;
                        if registry.state(state).is_none() {
                            return Err(BridgeError::StateOutsideRegistry {
                                runtime,
                                state,
                                at: [lx, y, lz],
                            });
                        }
                        mapped.insert(runtime, state);
                        state
                    }
                };
                if state != air {
                    chunk.set_block_raw(lx, y, lz, state)?;
                }
            }
        }
    }
    chunk.prime_heightmaps(stage.heightmaps())?;
    chunk.set_generation_stage(stage);
    Ok(chunk)
}

/// One chunk crossing back to the live side. `blocks` is the full
/// volume in [`bridge_block_index`] order (the caller truncates
/// to `ChunkData`'s stored subchunks and recomputes `heights` /
/// `top_y`); `postprocessing` is the resident chunk's per-section
/// fluid marks, verbatim, one entry per section
/// (`postprocessing.len() == height / 16 == blocks.len() / 4096`).
/// `min_y` / `height` / `stage` are the resident chunk's own, so
/// the export stays self-describing (checked indexing, stage
/// round-trip on re-import) without the caller tracking them
/// beside it; for the live volume they must equal
/// [`BRIDGE_MIN_Y`] / [`BRIDGE_HEIGHT`].
/// Deliberately NOT carried, caller-owned:
/// Bedrock biomes (the region never held them; `ChunkData` keeps
/// its own), scheduled ticks (drain `block_ticks_mut` /
/// `fluid_ticks_mut` and persist the region's `tick_clock()`
/// before dropping the chunks), and any block-entity/POI/light
/// effects of feature writes (the `access*` write closure owned
/// those at write time).
#[derive(Debug)]
#[cfg(test)]
struct ExportedChunk {
    position: ChunkPos,
    min_y: i32,
    height: i32,
    stage: PreLightChunkStage,
    blocks: Vec<i32>,
    postprocessing: Vec<Vec<u16>>,
}

/// Export one resident chunk. `runtime_for_state` must be total
/// over every state present, including states feature writes
/// produced, and pure; it is memoized per distinct state
/// within the chunk (called once per distinct state, at that
/// state's first cell in `y`/`lx`/`lz` walk order, so the
/// first failing cell in that order is still the one the
/// error names, and a stateful mapping cannot export one
/// state as two runtime ids); `None` aborts with
/// [`BridgeError::UnmappedState`] rather than dropping the
/// write, and no partial export escapes. Round-trip law the integrator
/// owes: `runtime_for_state(state_for_runtime(r)) == r` for every
/// runtime id imported, and the converse for states written; any
/// lossy state-property collapse in the mapping table must be
/// declared there, not hidden by this walk. The one collapse this
/// walk cannot avoid is vanilla's own: cave/void air in an
/// otherwise all-air section reads back as default air (see
/// [`import_chunk`]), so those cells export as the air runtime.
#[cfg(test)]
fn export_chunk<B: TerrainBlockStates>(
    chunk: &TerrainChunk<'_, B>,
    mut runtime_for_state: impl FnMut(BlockStateId) -> Option<i32>,
) -> Result<ExportedChunk, BridgeError> {
    let (min_y, height) = (chunk.min_y(), chunk.height());
    let mut blocks = vec![0i32; (height as usize / 16) * 4096];
    // Memoized per distinct state (see the contract above);
    // only successes are cached, a failure aborts at its
    // first cell anyway.
    let mut mapped: std::collections::HashMap<BlockStateId, i32> =
        std::collections::HashMap::new();
    // One bulk read per section (`section_states` answers
    // exactly what `block` reads cell by cell, all-air
    // collapse included) instead of a section lookup per
    // cell; the walk order below is unchanged, so the first
    // failing cell is the same. A chunk whose sections do
    // not start on a multiple of 16 (outside the bridge
    // volume contract) falls back to per-cell reads.
    let mut section = [0u32; 4096];
    for section_y in (min_y..min_y + height).step_by(16) {
        let bulk = chunk.section_states(section_y, &mut section);
        for y in section_y..(section_y + 16).min(min_y + height) {
            for lx in 0..16 {
                for lz in 0..16 {
                    let state = if bulk {
                        BlockStateId(section[(((y & 15) << 8) | (lz << 4) | lx) as usize])
                    } else {
                        chunk.block(lx, y, lz)
                    };
                    let runtime = match mapped.get(&state) {
                        Some(&runtime) => runtime,
                        None => {
                            let runtime =
                                runtime_for_state(state).ok_or(BridgeError::UnmappedState {
                                    state,
                                    at: [lx, y, lz],
                                })?;
                            mapped.insert(state, runtime);
                            runtime
                        }
                    };
                    blocks[bridge_block_index(min_y, lx, y, lz)] = runtime;
                }
            }
        }
    }
    Ok(ExportedChunk {
        position: chunk.position(),
        min_y,
        height,
        stage: chunk.generation_stage(),
        blocks,
        postprocessing: chunk.postprocessing().to_vec(),
    })
}

/// One resident chunk the caller wants in a region: where it is
/// and the generation stage the live chunk has actually reached
/// (see [`import_chunk`] — declaring a stage not reached is a
/// caller lie the bridge cannot detect).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg(test)]
struct RegionChunkSpec {
    position: ChunkPos,
    stage: PreLightChunkStage,
}

/// Specs for the square neighbourhood of `radius` around
/// `center` (vanilla decoration: radius 1, the resident 3x3),
/// all at `stage`, ordered x then z — the exact spec set
/// [`run_resident_region`] / [`assemble_resident_region`] want,
/// so the integrator never hand-builds positions. `None` for a
/// negative radius, a radius whose square would exceed the
/// vendored 4096-chunk region cap (radius > 31), or a
/// neighbourhood overflowing `i32` chunk coordinates — never a
/// wrapped/aliased position. Per-chunk stages that differ from
/// the centre's must be patched into the returned specs by the
/// caller (declaring an unreached stage is a caller lie, see
/// [`import_chunk`]).
#[cfg(test)]
fn neighbourhood_specs(
    center: ChunkPos,
    radius: i32,
    stage: PreLightChunkStage,
) -> Option<Vec<RegionChunkSpec>> {
    if !(0..=31).contains(&radius) {
        return None;
    }
    let mut specs = Vec::with_capacity(((2 * radius + 1) * (2 * radius + 1)) as usize);
    for dx in -radius..=radius {
        for dz in -radius..=radius {
            specs.push(RegionChunkSpec {
                position: ChunkPos::new(
                    center.x.checked_add(dx)?,
                    center.z.checked_add(dz)?,
                ),
                stage,
            });
        }
    }
    Some(specs)
}

/// Output state of a finished resident region: every chunk
/// exported back to Bedrock runtime ids (x-then-z order, match
/// by `position`; see [`ExportedChunk`] for what is deliberately
/// NOT carried) plus the region's `(game_time, next_tick_order)`
/// after placement, for the caller to persist.
#[derive(Debug)]
#[cfg(test)]
struct ResidentRegionOutput {
    chunks: Vec<ExportedChunk>,
    tick_clock: (i64, i64),
}

/// Why a resident-region run failed. Either arm aborts the whole
/// run with NO partial output: a half-imported region or a
/// half-exported chunk set must never reach live generation.
#[derive(Debug)]
pub(crate) enum RegionRunError {
    /// Bridge crossing failed (unmapped id/state, foreign state,
    /// invalid volume, vendored terrain failure).
    Bridge(BridgeError),
    /// Vendored region rejected the set/bindings, or the feature
    /// body / write closure returned this error.
    Region(RegionError),
}

impl std::fmt::Display for RegionRunError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bridge(e) => write!(f, "resident region bridge failure: {e}"),
            Self::Region(e) => write!(f, "resident region failure: {e}"),
        }
    }
}

impl std::error::Error for RegionRunError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Bridge(e) => Some(e),
            Self::Region(e) => Some(e),
        }
    }
}

impl From<BridgeError> for RegionRunError {
    fn from(value: BridgeError) -> Self {
        Self::Bridge(value)
    }
}

impl From<RegionError> for RegionRunError {
    fn from(value: RegionError) -> Self {
        Self::Region(value)
    }
}

/// Assemble a resident region from live chunks in one call:
/// validate the spec set, [`import_chunk`] each spec over the
/// shared registry/volume, then bind bindings / world seed /
/// tick clock when supplied. `runtime_at(position, lx, y, lz)`
/// reads the live chunk at `position` (local x/z, world y);
/// both mapping closures obey the [`import_chunk`] purity and
/// totality contract. An empty, oversized (>4096) or
/// duplicate-position spec set is `Region(InvalidChunks)`, an
/// invalid volume is `Bridge(InvalidVolume)`, and bindings over
/// a different registry than `registry` are
/// `Region(InvalidBindings)` — all BEFORE any cell is read,
/// mirroring the vendored region's own preconditions instead
/// of importing every chunk only to reject the set (the
/// closures may be stateful readers; a doomed assemble must
/// not consume them). Spec order does not matter; the region
/// sorts x-then-z.
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
fn assemble_resident_region<'r, B: TerrainBlockStates + Clone>(
    specs: &[RegionChunkSpec],
    min_y: i32,
    height: i32,
    registry: &'r BlockRegistry,
    properties: &B,
    generation: WorldGenerationContext,
    bindings: Option<&FeatureBlockBindings<'r>>,
    world_seed: Option<i64>,
    tick_clock: Option<(i64, i64)>,
    mut runtime_at: impl FnMut(ChunkPos, i32, i32, i32) -> i32,
    mut state_for_runtime: impl FnMut(i32) -> Option<BlockStateId>,
) -> Result<FeatureRegion<'r, B>, RegionRunError> {
    if specs.is_empty() || specs.len() > 4096 {
        return Err(RegionError::InvalidChunks.into());
    }
    let mut positions: Vec<(i32, i32)> =
        specs.iter().map(|s| (s.position.x, s.position.z)).collect();
    positions.sort_unstable();
    if positions.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(RegionError::InvalidChunks.into());
    }
    if valid_bridge_volume(min_y, height).is_none() {
        return Err(BridgeError::InvalidVolume { min_y, height }.into());
    }
    if let Some(bindings) = bindings {
        if !std::ptr::eq(bindings.registry(), registry) {
            return Err(RegionError::InvalidBindings.into());
        }
    }
    let mut chunks = Vec::with_capacity(specs.len());
    for spec in specs {
        chunks.push(import_chunk(
            spec.position,
            min_y,
            height,
            registry,
            properties.clone(),
            spec.stage,
            |lx, y, lz| runtime_at(spec.position, lx, y, lz),
            &mut state_for_runtime,
        )?);
    }
    let mut region = FeatureRegion::new(chunks, generation)?;
    if let Some(bindings) = bindings {
        region = region.with_block_bindings(bindings)?;
    }
    if let Some(seed) = world_seed {
        region = region.with_world_seed(seed);
    }
    if let Some((game_time, next_tick_order)) = tick_clock {
        region = region.with_tick_clock(game_time, next_tick_order);
    }
    Ok(region)
}

/// Finish a resident region: export every chunk back to Bedrock
/// runtime ids (x-then-z order) and capture the advanced tick
/// clock. `runtime_for_state` obeys the [`export_chunk`]
/// purity/totality contract; one unmapped state aborts with no
/// partial output, so a feature write is never silently dropped.
#[cfg(test)]
fn finish_resident_region<B: TerrainBlockStates>(
    region: FeatureRegion<'_, B>,
    mut runtime_for_state: impl FnMut(BlockStateId) -> Option<i32>,
) -> Result<ResidentRegionOutput, BridgeError> {
    let tick_clock = region.tick_clock();
    let mut chunks = Vec::new();
    for chunk in region.into_chunks() {
        chunks.push(export_chunk(&chunk, &mut runtime_for_state)?);
    }
    Ok(ResidentRegionOutput { chunks, tick_clock })
}

/// The production entry: assemble a resident region, run one
/// feature body over its `FeatureWorld` + `PlacementContext`
/// face, and export the output state — the whole
/// import → place → export round trip in one call, so the
/// integrator supplies inputs only and cannot forget the tick
/// clock, the export order, or a hard-error arm.
///
/// `write_zone` is `(center, radius)` for the vanilla
/// decoration gate (radius 1 over the 3x3 neighbourhood), or
/// `None` for ungated writes; `write` owns mutation
/// policy/effects ([`storage_write`] for none). `run` receives
/// the access face and returns the body's own result beside
/// the output state. Any failure — bridge, region, write
/// closure, or `run` itself — aborts with [`RegionRunError`]
/// and no partial output escapes. Scheduled ticks / block
/// entities / POIs / lighting remain caller-owned exactly as
/// [`ExportedChunk`] documents; this entry does not invent
/// them. Still zero production callers (see module header):
/// wiring this into live generation is the integrator's call
/// site, not a claim made here.
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
fn run_resident_region<'r, B, T, Write, Run>(
    specs: &[RegionChunkSpec],
    min_y: i32,
    height: i32,
    registry: &'r BlockRegistry,
    properties: &B,
    generation: WorldGenerationContext,
    bindings: Option<&FeatureBlockBindings<'r>>,
    world_seed: Option<i64>,
    tick_clock: Option<(i64, i64)>,
    write_zone: Option<(ChunkPos, i32)>,
    runtime_at: impl FnMut(ChunkPos, i32, i32, i32) -> i32,
    state_for_runtime: impl FnMut(i32) -> Option<BlockStateId>,
    runtime_for_state: impl FnMut(BlockStateId) -> Option<i32>,
    write: Write,
    run: Run,
) -> Result<(T, ResidentRegionOutput), RegionRunError>
where
    B: TerrainBlockStates + Clone,
    Write: FnMut(&mut TerrainRegion<'r, B>, [i32; 3], BlockStateId, i32) -> Result<bool, RegionError>,
    Run: FnOnce(&mut TerrainFeatureAccess<'_, 'r, B, Write>) -> Result<T, RegionError>,
{
    let mut region = assemble_resident_region(
        specs,
        min_y,
        height,
        registry,
        properties,
        generation,
        bindings,
        world_seed,
        tick_clock,
        runtime_at,
        state_for_runtime,
    )?;
    let value = {
        let mut world = match write_zone {
            Some((center, radius)) => region.access_in_zone(center, radius, write),
            None => region.access(write),
        };
        run(&mut world)?
    };
    let output = finish_resident_region(region, runtime_for_state)?;
    Ok((value, output))
}


/// Assemble the resident region both bounded entries run
/// over: resident `TerrainChunk`s covering `bbox`
/// (inclusive `[x0,y0,z0]..=[x1,y1,z1]`), filled only at
/// bbox cells from `state_at` (`None` = air), heightmaps
/// primed at the features stage, dimension bounds reported
/// to the body via `with_bounds`. Cells outside `bbox`
/// read as air; the caller must size `bbox` to cover every
/// read/write the body makes. A bbox spanning more than
/// the vendored 4096-chunk region cap is
/// `Region(InvalidChunks)` BEFORE any chunk is allocated
/// or `state_at` is called — assembling first and letting
/// `TerrainRegion::new` reject the set afterwards would
/// allocate (and read) an unbounded resident volume for a
/// call that can never run. A section-aligned y window
/// outside the bridge-volume bounds is likewise
/// `Bridge(InvalidVolume)` before any allocation/read.
/// `state_at` runs exactly once per bbox cell (the chunk
/// partition neither drops nor repeats a cell, negative
/// coordinates included); a state outside `registry`
/// aborts assembly with `Bridge(Terrain(..))` before the
/// body runs, never a silently substituted cell.
#[allow(clippy::too_many_arguments)]
fn assemble_bounded_region<'r, B>(
    registry: &'r BlockRegistry,
    properties: &B,
    generation: WorldGenerationContext,
    dim_min_y: i32,
    dim_max_y: i32,
    bbox: ([i32; 3], [i32; 3]),
    mut state_at: impl FnMut(i32, i32, i32) -> Option<BlockStateId>,
) -> Result<FeatureRegion<'r, B>, RegionRunError>
where
    B: TerrainBlockStates + Clone,
{
    let ([x0, y0, z0], [x1, y1, z1]) = bbox;
    if x0 > x1 || y0 > y1 || z0 > z1 || dim_min_y > dim_max_y {
        return Err(RegionError::InvalidChunks.into());
    }
    // Chunk-span cap first (i64: spans near the i32
    // extremes must error, not wrap under the cap).
    let span_x = i64::from(x1 >> 4) - i64::from(x0 >> 4) + 1;
    let span_z = i64::from(z1 >> 4) - i64::from(z0 >> 4) + 1;
    if span_x.checked_mul(span_z).is_none_or(|n| n > 4096) {
        return Err(RegionError::InvalidChunks.into());
    }
    // Resident window: section-aligned around the bbox, NOT
    // clipped to the dimension. Shell spill above the roof /
    // below the floor must be storable (the caller gates it),
    // and a dimension whose span is not a section multiple
    // (0..=4096, 0..=2) still needs a valid chunk height.
    // The dimension bounds are reported to the body via
    // `with_bounds` below, so clamping/descent semantics are
    // the dimension's, not the window's. i64 math: bbox edges
    // near the i32 extremes must error, not wrap.
    let win_min = i64::from(y0).div_euclid(16) * 16;
    // Signed `div_ceil` is unstable (`int_roundings`);
    // `(y + 16).div_euclid(16) * 16` is exactly
    // `ceil((y + 1) / 16) * 16` for every y.
    let win_top = (i64::from(y1) + 16).div_euclid(16) * 16;
    let height = win_top - win_min;
    let (Ok(win_min), Ok(height)) =
        (i32::try_from(win_min), i32::try_from(height))
    else {
        return Err(RegionError::InvalidChunks.into());
    };
    // Same one bridge-volume authority as import/assemble/
    // checked index: a window outside the vendored
    // heightmap bounds (oversized height, min_y beyond
    // -2032..=2031, top past 2032) is InvalidVolume BEFORE
    // any chunk allocation or state_at call, never a leaked
    // Terrain(Heightmap(..)) from TerrainChunk::new. The
    // returned top also bounds win_min + height, so a bbox
    // edge at i32::MAX errors here instead of overflowing
    // that addition (panic in debug, wrap in release).
    let Some(win_top) = valid_bridge_volume(win_min, height) else {
        return Err(BridgeError::InvalidVolume {
            min_y: win_min,
            height,
        }
        .into());
    };
    let mut chunks = Vec::with_capacity((span_x * span_z) as usize);
    for cx in (x0 >> 4)..=(x1 >> 4) {
        for cz in (z0 >> 4)..=(z1 >> 4) {
            let mut chunk = TerrainChunk::new(
                ChunkPos::new(cx, cz),
                win_min,
                height,
                registry,
                properties.clone(),
            )
            .map_err(BridgeError::from)?;
            for x in x0.max(cx * 16)..=x1.min(cx * 16 + 15) {
                for z in z0.max(cz * 16)..=z1.min(cz * 16 + 15) {
                    for y in y0.max(win_min)..=y1.min(win_top - 1) {
                        if let Some(state) = state_at(x, y, z) {
                            chunk
                                .set_block_raw(x, y, z, state)
                                .map_err(BridgeError::from)?;
                        }
                    }
                }
            }
            chunk
                .prime_heightmaps(
                    PreLightChunkStage::Features.heightmaps(),
                )
                .map_err(BridgeError::from)?;
            chunk.set_generation_stage(PreLightChunkStage::Features);
            chunks.push(chunk);
        }
    }
    Ok(FeatureRegion::new(chunks, generation)?
        .with_bounds(dim_min_y, dim_max_y))
}

/// The write closure both bounded entries hand the vendored
/// access: `storage_write`, recording every accepted write
/// into the shared sink in call order. This closure alone
/// does NOT see `set_section_block` / `set_chunk_block`
/// writes (the vendored access applies those straight to
/// resident storage) — [`RecordedFeatureWorld`] records
/// those two paths into the same sink.
type BoundedWriteSink<'r, B> = Box<
    dyn FnMut(
        &mut TerrainRegion<'r, B>,
        [i32; 3],
        BlockStateId,
        i32,
    ) -> Result<bool, RegionError>,
>;

/// Shared recorded-write sink: the closure path and the two
/// direct-storage paths (`set_section_block` /
/// `set_chunk_block`) all append here, in call order,
/// duplicates included.
type RecordedWrites =
    std::rc::Rc<std::cell::RefCell<Vec<([i32; 3], BlockStateId)>>>;

/// The one recording funnel for every feature-write path in
/// this file — sink closure and both direct-storage hooks
/// call this, so no path can record (or skip) a write
/// differently from the others.
fn record_write(writes: &RecordedWrites, position: [i32; 3], state: BlockStateId) {
    writes.borrow_mut().push((position, state));
}

fn recording_sink<'r, B: TerrainBlockStates>(
    writes: RecordedWrites,
) -> BoundedWriteSink<'r, B> {
    Box::new(
        move |region: &mut TerrainRegion<'r, B>,
              pos: [i32; 3],
              state: BlockStateId,
              flags: i32|
              -> Result<bool, RegionError> {
            let ok = storage_write(region, pos, state, flags)?;
            if ok {
                record_write(&writes, pos, state);
            }
            Ok(ok)
        },
    )
}

/// Single-owner recorded feature world over the vendored
/// access (the production bounded-entry world): every
/// write path a feature body can take is recorded exactly
/// once, in call order, duplicates included —
///
/// - `FeatureWorld::set_block` and
///   `destroy_block_without_entity` (an air replacement
///   through the write closure; destroying air records
///   nothing and answers `false`, vendored semantics)
///   record through the shared sink closure;
/// - `PlacementContext::set_section_block` (the path
///   vendored `OreFeature::place` writes through, and the
///   one the deleted lossy entry silently dropped) and
///   `set_chunk_block` are intercepted here and recorded
///   after the vendored access accepts them.
///
/// Accepted `schedule_block_tick` / `schedule_fluid_tick`
/// / `mark_postprocessing` calls are likewise recorded
/// once, in call order, duplicates included, in
/// [`RecordedFeatureEffects`] (readable mid-placement via
/// `recorded_effects`): delegating them only into the
/// resident chunks' proto tick / postprocessing
/// containers lost them when the bounded entry dropped
/// the region and returned writes alone — the duplicate
/// world records these effects, so losing them here kept
/// it the sole effects authority. The proto containers
/// still receive them (vendored semantics unchanged) but
/// are dropped with the bounded region, so the recorded
/// effects are the single output owner; a caller must not
/// also drain a resident region it kept by other means
/// for the same placement. A rejected (`Err`) tick/mark
/// records nothing.
///
/// A write the access rejects with `Err` (non-resident
/// chunk) records nothing. The bounded entries build this
/// world ungated (no write zone / upgrade height), so an
/// accepted section/chunk write is never a gate-dropped
/// no-op here; a section/chunk write outside the resident
/// vertical window is dropped by resident storage yet
/// still recorded as requested, exactly as the closure
/// path records `storage_write`'s out-of-build-height
/// no-op — the caller gates shell spill either way.
/// Every query delegates to the vendored access verbatim
/// (exactly the methods it overrides; all other trait
/// methods keep the trait defaults, identical to using
/// the vendored access directly). There is deliberately
/// no `inner_mut`: handing out the vendored access would
/// reopen the unrecorded section-write path this type
/// exists to close.
/// Side effects a feature body requested through
/// [`RecordedFeatureWorld`], in call order, duplicates
/// included: `(position, scheduled state, delay)` block
/// ticks (state verbatim as requested; the resident
/// region normalizes its proto copy to the block's
/// default state), `(position, fluid, delay)` fluid
/// ticks, and postprocessing mark positions. Only
/// accepted calls are recorded.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RecordedFeatureEffects {
    // Fields module-private; outside readers use
    // `is_empty`/`counts` plus the slice accessors below
    // (the bounded caller logs unstamped effects instead
    // of dropping them silently; the integrator stamps
    // through the slices in call order).
    block_ticks: Vec<([i32; 3], BlockStateId, i32)>,
    fluid_ticks: Vec<([i32; 3], horizon_world::fluid::FluidKind, i32)>,
    postprocessing: Vec<[i32; 3]>,
}

impl RecordedFeatureEffects {
    /// No tick/postprocessing effect was requested. The
    /// production bounded caller (`features::run_cell_feature`)
    /// checks this so requested effects are never dropped
    /// silently.
    pub(crate) fn is_empty(&self) -> bool {
        self.block_ticks.is_empty()
            && self.fluid_ticks.is_empty()
            && self.postprocessing.is_empty()
    }

    /// `(block_ticks, fluid_ticks, postprocessing)` counts,
    /// for the caller's unstamped-effects log line.
    pub(crate) fn counts(&self) -> (usize, usize, usize) {
        (self.block_ticks.len(), self.fluid_ticks.len(),
         self.postprocessing.len())
    }

    /// Accepted block ticks `(position, state, delay)` in
    /// call order, duplicates included — the stamp surface
    /// for the integrator; fields stay module-private so
    /// recording order cannot be rewritten from outside.
    pub(crate) fn block_ticks(
        &self,
    ) -> &[([i32; 3], BlockStateId, i32)] {
        &self.block_ticks
    }

    /// Accepted fluid ticks `(position, fluid, delay)` in
    /// call order, duplicates included.
    pub(crate) fn fluid_ticks(
        &self,
    ) -> &[([i32; 3], horizon_world::fluid::FluidKind, i32)] {
        &self.fluid_ticks
    }

    /// Accepted postprocessing mark positions in call
    /// order, duplicates included.
    pub(crate) fn postprocessing(&self) -> &[[i32; 3]] {
        &self.postprocessing
    }
}

pub(crate) struct RecordedFeatureWorld<'a, 'r, B: TerrainBlockStates> {
    inner: TerrainFeatureAccess<'a, 'r, B, BoundedWriteSink<'r, B>>,
    writes: RecordedWrites,
    effects: RecordedFeatureEffects,
}

impl<B: TerrainBlockStates> RecordedFeatureWorld<'_, '_, B> {
    /// Tick/postprocessing effects recorded so far, in
    /// call order (also mid-placement, for wrappers that
    /// stamp per feature; the bounded entry also returns
    /// the final effects beside the writes).
    fn recorded_effects(&self) -> RecordedFeatureEffects {
        self.effects.clone()
    }
}

impl<B: TerrainBlockStates> FeatureWorld for RecordedFeatureWorld<'_, '_, B> {
    type Error = RegionError;
    fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, RegionError> {
        self.inner.block(position)
    }
    fn scan_column(
        &mut self,
        position: [i32; 3],
        step: i32,
        limit: i32,
        keep: impl FnMut(BlockStateId) -> bool,
    ) -> Result<i32, RegionError> {
        self.inner.scan_column(position, step, limit, keep)
    }
    fn set_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
        flags: i32,
    ) -> Result<bool, RegionError> {
        // Recorded by the sink closure, not here: recording
        // in both places would double every closure write.
        self.inner.set_block(position, state, flags)
    }
}

/// Delegates exactly the methods vendored
/// `TerrainFeatureAccess` overrides, intercepting only
/// the two direct-storage write hooks for recording.
impl<B: TerrainBlockStates> PlacementContext for RecordedFeatureWorld<'_, '_, B> {
    fn block_registry(&self) -> Option<&BlockRegistry> {
        self.inner.block_registry()
    }
    fn destroy_block_without_entity(
        &mut self,
        position: [i32; 3],
        drop_resources: bool,
    ) -> Result<bool, PlacementQueryError> {
        // Air replacement through the write closure, so the
        // sink records it; no second record here.
        self.inner
            .destroy_block_without_entity(position, drop_resources)
    }
    fn fluid_state(
        &mut self,
        position: [i32; 3],
    ) -> Result<horizon_world::fluid::FluidState, PlacementQueryError> {
        self.inner.fluid_state(position)
    }
    fn ensure_can_write(
        &mut self,
        position: [i32; 3],
    ) -> Result<bool, PlacementQueryError> {
        self.inner.ensure_can_write(position)
    }
    fn section_block(
        &mut self,
        position: [i32; 3],
    ) -> Result<Option<BlockStateId>, PlacementQueryError> {
        self.inner.section_block(position)
    }
    fn set_section_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
    ) -> Result<(), PlacementQueryError> {
        self.inner.set_section_block(position, state)?;
        record_write(&self.writes, position, state);
        Ok(())
    }
    fn set_chunk_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
    ) -> Result<(), PlacementQueryError> {
        self.inner.set_chunk_block(position, state)?;
        record_write(&self.writes, position, state);
        Ok(())
    }
    fn water_at(&mut self, position: [i32; 3]) -> Result<bool, PlacementQueryError> {
        self.inner.water_at(position)
    }
    fn block_matches_tag(
        &mut self,
        position: [i32; 3],
        tag: &str,
    ) -> Result<bool, PlacementQueryError> {
        self.inner.block_matches_tag(position, tag)
    }
    fn schedule_block_tick(
        &mut self,
        position: [i32; 3],
        block: BlockStateId,
        delay: i32,
    ) -> Result<(), PlacementQueryError> {
        self.inner.schedule_block_tick(position, block, delay)?;
        self.effects.block_ticks.push((position, block, delay));
        Ok(())
    }
    fn schedule_fluid_tick(
        &mut self,
        position: [i32; 3],
        fluid: horizon_world::fluid::FluidKind,
        delay: i32,
    ) -> Result<(), PlacementQueryError> {
        self.inner.schedule_fluid_tick(position, fluid, delay)?;
        self.effects.fluid_ticks.push((position, fluid, delay));
        Ok(())
    }
    fn sea_level(&mut self) -> Result<i32, PlacementQueryError> {
        self.inner.sea_level()
    }
    fn world_seed(&mut self) -> Result<i64, PlacementQueryError> {
        self.inner.world_seed()
    }
    fn mark_postprocessing(
        &mut self,
        position: [i32; 3],
    ) -> Result<(), PlacementQueryError> {
        self.inner.mark_postprocessing(position)?;
        self.effects.postprocessing.push(position);
        Ok(())
    }
    fn generation(&self) -> WorldGenerationContext {
        self.inner.generation()
    }
    fn block_state(
        &mut self,
        position: [i32; 3],
    ) -> Result<BlockStateId, PlacementQueryError> {
        self.inner.block_state(position)
    }
    fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
        self.inner.min_y()
    }
    fn max_y(&mut self) -> Result<i32, PlacementQueryError> {
        self.inner.max_y()
    }
    fn height(
        &mut self,
        kind: HeightmapType,
        x: i32,
        z: i32,
    ) -> Result<i32, PlacementQueryError> {
        self.inner.height(kind, x, z)
    }
    fn layer_block(
        &mut self,
        position: [i32; 3],
    ) -> Result<LayerBlock, PlacementQueryError> {
        self.inner.layer_block(position)
    }
}

/// Production bounded resident entry: assemble resident
/// `TerrainChunk`s covering `bbox` (see
/// `assemble_bounded_region`), run `run` over
/// [`RecordedFeatureWorld`], and return its result plus
/// every write — `set_block`, `set_section_block` (the
/// vendored `OreFeature::place` path), `set_chunk_block`
/// and destroy — recorded once, in call order, duplicates
/// included, plus every accepted tick/postprocessing
/// effect as the third element: the output the caller
/// stamps, with no
/// parallel unrecorded write path left for a duplicate
/// feature world to own. The y window is section-aligned
/// around the bbox, so `outside_build_height` answers
/// match the dimension for every cell inside `bbox`.
/// Any error aborts with no partial output. Sole bounded
/// entry: the former lossy variant that handed bodies the
/// bare vendored access (section/chunk writes bypassed
/// recording and ore cells were dropped) is deleted.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_bounded_cell_region<'r, B, T, Run>(
    registry: &'r BlockRegistry,
    properties: &B,
    generation: WorldGenerationContext,
    dim_min_y: i32,
    dim_max_y: i32,
    bbox: ([i32; 3], [i32; 3]),
    state_at: impl FnMut(i32, i32, i32) -> Option<BlockStateId>,
    run: Run,
) -> Result<
    (T, Vec<([i32; 3], BlockStateId)>, RecordedFeatureEffects),
    RegionRunError,
>
where
    B: TerrainBlockStates + Clone,
    Run: FnOnce(&mut RecordedFeatureWorld<'_, 'r, B>) -> Result<T, RegionError>,
{
    let mut region = assemble_bounded_region(
        registry, properties, generation, dim_min_y, dim_max_y, bbox, state_at,
    )?;
    let writes = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let (value, effects) = {
        let mut world = RecordedFeatureWorld {
            inner: region.access(recording_sink(writes.clone())),
            writes: writes.clone(),
            effects: RecordedFeatureEffects::default(),
        };
        let value = run(&mut world)?;
        // Drain before the region/world drop: returning
        // writes alone lost every tick/postprocessing
        // effect the body requested (proto containers die
        // with the bounded region).
        (value, world.recorded_effects())
    };
    let writes = writes.borrow().clone();
    Ok((value, writes, effects))
}

/// Coverage of a [`RuntimeIdTable`] build: every count is
/// measured over the two registries actually supplied, so a
/// caller can refuse to wire a table whose gaps would abort
/// imports/exports mid-generation. Nothing here is a vanilla
/// claim: unmapped/lossy entries are the honest remainder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg(test)]
struct RuntimeIdCoverage {
    /// Canonical Bedrock states walked (`Registry::state_count`).
    bedrock_states: usize,
    /// Bedrock states whose runtime id maps into the Java registry.
    bedrock_mapped: usize,
    /// Bedrock states with no Java state in the supplied
    /// registry (`bedrock_states - bedrock_mapped`).
    bedrock_unmapped_states: usize,
    /// Distinct Bedrock runtime ids in the forward table
    /// (at most `bedrock_mapped`; less when runtime hashes
    /// collide or repeat).
    bedrock_mapped_runtimes: usize,
    /// Distinct Bedrock block names with at least one unmapped
    /// state (Bedrock-only ids, or Java states the supplied
    /// registry does not contain), sorted.
    bedrock_unmapped_blocks: Vec<String>,
    /// Bedrock runtime hashes shared by two different canonical
    /// states; the first in registry order wins, matching
    /// `Registry::by_hash`.
    bedrock_hash_collisions: usize,
    /// Mapped Bedrock states whose Java state exports back to a
    /// different runtime id (documented property drops in
    /// `crate::registry`, e.g. Bedrock-only state bits). The
    /// integrator must declare this collapse; it is not hidden.
    bedrock_roundtrip_lossy: usize,
    /// States in the supplied Java registry.
    java_states: usize,
    /// Java states exporting to a Bedrock runtime id.
    java_mapped: usize,
    /// Java states with no Bedrock runtime id
    /// (`java_states - java_mapped`); a feature write of one
    /// aborts export hard.
    java_unmapped_states: usize,
    /// Distinct Java block names with at least one unmapped
    /// state (Java-only blocks/properties), sorted.
    java_unmapped_blocks: Vec<String>,
    /// Default `minecraft:air` exists in the Java registry
    /// and round-trips to the Bedrock air runtime id both
    /// ways; required before any resident run (see
    /// [`BridgeError::AirNotMapped`]).
    air_roundtrip: bool,
    /// Mapped Java states whose runtime id imports back to a
    /// different Java state (Java-only properties Bedrock
    /// cannot carry, e.g. `waterlogged=true` collapsing to the
    /// dry state, or `cave_air`/`void_air`, which the tree's
    /// registry owner maps onto the single Bedrock air id).
    java_roundtrip_lossy: usize,
}

/// Bedrock runtime id <-> Java [`BlockStateId`] table for one
/// Java registry, extracted from data already in the tree —
/// no vanilla value is invented here:
///
/// - Forward: every canonical Bedrock state in
///   `crate::registry` (extracted from
///   `data/block_registry.txt`, PocketMine BedrockData
///   1.21.50) is translated by that module's strict
///   `bedrock_runtime_to_horizon` owner and resolved in the
///   supplied Java registry via `BlockRegistry::resolve`,
///   which fills Java-only properties from the registry's own
///   default state and rejects unknown properties / invalid
///   values. A state the translator refuses (Bedrock-only id)
///   or the Java registry does not contain stays unmapped:
///   [`state_for_runtime`](Self::state_for_runtime) returns
///   `None`, so [`import_chunk`] aborts hard instead of
///   substituting air.
/// - Reverse: every state of the supplied Java registry is
///   translated by the strict `horizon_block_state_to_bedrock`
///   owner; states it refuses (Java-only blocks/properties)
///   stay `None`, so [`export_chunk`] aborts hard instead of
///   dropping a feature write. States the owner collapses
///   onto a shared Bedrock id (`cave_air`/`void_air` onto
///   air) export to that id and are counted in
///   `java_roundtrip_lossy`, never hidden.
///
/// Build once per Java registry (walks both registries) and
/// run through `run_resident_region_with_table`, which
/// verifies the registry is the one this table was built
/// against (fingerprint over every state in id order plus
/// every block's default id — a rebuilt registry with the
/// same states in the same order matches, any reordering
/// does not) and supplies the mapping closures itself.
/// Still zero production callers: the tree has no real Java
/// registry bundle to build against yet (see module
/// header) — this closes the table gap, not the wiring.
#[cfg(test)]
struct RuntimeIdTable {
    state_for_runtime: std::collections::HashMap<i32, BlockStateId>,
    runtime_for_state: Vec<Option<i32>>,
    coverage: RuntimeIdCoverage,
    registry_fingerprint: u64,
}

/// FNV-1a over the registry's state identities in id order
/// and its block defaults in name order. Identity only:
/// two registries with the same fingerprint assign the
/// same `BlockStateId` to the same state and default,
/// which is exactly what pairing a table with a registry
/// requires; behaviour tables are not fingerprinted (the
/// table carries no behaviour).
#[cfg(test)]
fn registry_fingerprint(java: &BlockRegistry) -> u64 {
    fn mix(hash: &mut u64, bytes: &[u8]) {
        for &byte in bytes {
            *hash ^= u64::from(byte);
            *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        // Field separator so ("ab","c") != ("a","bc").
        *hash ^= 0xff;
        *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    mix(&mut hash, &(java.len() as u64).to_le_bytes());
    for index in 0..java.len() {
        let Some(state) = java.state(BlockStateId(index as u32)) else {
            mix(&mut hash, b"<missing>");
            continue;
        };
        mix(&mut hash, state.name.as_bytes());
        for (key, value) in state.properties.iter() {
            mix(&mut hash, key.as_bytes());
            mix(&mut hash, value.as_bytes());
        }
    }
    let mut names: Vec<&str> = java.block_names().collect();
    names.sort_unstable();
    for name in names {
        mix(&mut hash, name.as_bytes());
        let default = java
            .default_state(name)
            .map_or(u64::MAX, |id| u64::from(id.0));
        mix(&mut hash, &default.to_le_bytes());
    }
    hash
}

/// Live air round-trip over the actual maps (never the stored
/// coverage flag): default `minecraft:air` must import from
/// and export to the Bedrock air runtime id.
#[cfg(test)]
fn air_roundtrips(
    java: &BlockRegistry,
    state_for_runtime: &std::collections::HashMap<i32, BlockStateId>,
    runtime_for_state: &[Option<i32>],
) -> bool {
    let air_runtime = crate::registry::air_hash();
    java.default_state("minecraft:air").is_some_and(|air| {
        state_for_runtime.get(&air_runtime).copied() == Some(air)
            && runtime_for_state.get(air.0 as usize).copied().flatten() == Some(air_runtime)
    })
}

#[cfg(test)]
impl RuntimeIdTable {
    fn build(java: &BlockRegistry) -> Self {
        let bedrock = crate::registry::registry();
        let mut coverage = RuntimeIdCoverage {
            bedrock_states: bedrock.state_count,
            java_states: java.len(),
            ..RuntimeIdCoverage::default()
        };
        // Forward: Bedrock runtime id -> Java state.
        let mut state_for_runtime: std::collections::HashMap<i32, BlockStateId> =
            std::collections::HashMap::new();
        let mut unmapped_blocks: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();
        for name in &bedrock.block_order {
            let Some(def) = bedrock.block(name) else {
                continue;
            };
            for &runtime in &def.hashes {
                let mapped = bedrock
                    .bedrock_runtime_to_horizon(runtime)
                    .and_then(|horizon| {
                        let mut properties =
                            horizon_world::block_state_properties::BlockProperties::new();
                        for (key, value) in horizon.props {
                            properties.insert(key, value);
                        }
                        java.resolve(&horizon_world::chunk::BlockState {
                            name: horizon.name,
                            properties,
                        })
                        .ok()
                    });
                match mapped {
                    Some(state) => {
                        coverage.bedrock_mapped += 1;
                        match state_for_runtime.entry(runtime) {
                            std::collections::hash_map::Entry::Vacant(slot) => {
                                slot.insert(state);
                            }
                            std::collections::hash_map::Entry::Occupied(slot) => {
                                if *slot.get() != state {
                                    coverage.bedrock_hash_collisions += 1;
                                }
                            }
                        }
                    }
                    None => {
                        unmapped_blocks.insert(name.clone());
                    }
                }
            }
        }
        coverage.bedrock_unmapped_blocks = unmapped_blocks.into_iter().collect();
        coverage.bedrock_unmapped_states =
            coverage.bedrock_states.saturating_sub(coverage.bedrock_mapped);
        coverage.bedrock_mapped_runtimes = state_for_runtime.len();
        // Reverse: Java state -> Bedrock runtime id.
        let mut runtime_for_state: Vec<Option<i32>> = Vec::with_capacity(java.len());
        let mut java_unmapped_blocks: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();
        for index in 0..java.len() {
            let runtime = java.state(BlockStateId(index as u32)).and_then(|state| {
                let horizon = crate::registry::HorizonBlockState {
                    name: state.name.clone(),
                    props: state
                        .properties
                        .iter()
                        .map(|(key, value)| (key.clone(), value.clone()))
                        .collect(),
                };
                bedrock
                    .horizon_block_state_to_bedrock(&horizon)
                    .map(|bedrock_state| bedrock_state.runtime_id)
            });
            if runtime.is_some() {
                coverage.java_mapped += 1;
            } else if let Some(state) = java.state(BlockStateId(index as u32)) {
                java_unmapped_blocks.insert(state.name.clone());
            }
            runtime_for_state.push(runtime);
        }
        coverage.java_unmapped_states =
            coverage.java_states.saturating_sub(coverage.java_mapped);
        coverage.java_unmapped_blocks = java_unmapped_blocks.into_iter().collect();
        // Air is the one state every resident run depends on
        // (import skips only default-air cells, export emits
        // the air runtime for them): measured here so the
        // run entry can refuse up front, not mid-chunk.
        coverage.air_roundtrip =
            air_roundtrips(java, &state_for_runtime, &runtime_for_state);
        // Round-trip loss, both directions, counted not hidden.
        coverage.bedrock_roundtrip_lossy = state_for_runtime
            .iter()
            .filter(|(&runtime, &state)| {
                runtime_for_state.get(state.0 as usize).copied().flatten() != Some(runtime)
            })
            .count();
        coverage.java_roundtrip_lossy = runtime_for_state
            .iter()
            .enumerate()
            .filter(|(index, runtime)| {
                runtime.is_some_and(|runtime| {
                    state_for_runtime.get(&runtime).copied()
                        != Some(BlockStateId(*index as u32))
                })
            })
            .count();
        Self {
            state_for_runtime,
            runtime_for_state,
            coverage,
            registry_fingerprint: registry_fingerprint(java),
        }
    }

    /// True iff `java` assigns the same `BlockStateId` to
    /// every state/default as the registry this table was
    /// built against (see `registry_fingerprint`).
    fn matches_registry(&self, java: &BlockRegistry) -> bool {
        java.len() == self.coverage.java_states
            && registry_fingerprint(java) == self.registry_fingerprint
    }

    /// Stored coverage must agree with the maps it describes:
    /// counts, sorted/deduped unmapped-name lists, in-range
    /// forward ids and both round-trip-loss counts are
    /// recomputed, so a stale or hand-edited coverage record
    /// can never pass the wiring gate on its own say-so.
    fn coverage_consistent(&self) -> bool {
        let c = &self.coverage;
        let sorted = |names: &[String]| names.windows(2).all(|w| w[0] < w[1]);
        let java_mapped = self.runtime_for_state.iter().flatten().count();
        let bedrock_lossy = self
            .state_for_runtime
            .iter()
            .filter(|(&runtime, &state)| {
                self.runtime_for_state.get(state.0 as usize).copied().flatten() != Some(runtime)
            })
            .count();
        let java_lossy = self
            .runtime_for_state
            .iter()
            .enumerate()
            .filter(|(index, runtime)| {
                runtime.is_some_and(|runtime| {
                    self.state_for_runtime.get(&runtime).copied()
                        != Some(BlockStateId(*index as u32))
                })
            })
            .count();
        self.runtime_for_state.len() == c.java_states
            && c.java_mapped == java_mapped
            && c.java_states.checked_sub(c.java_mapped) == Some(c.java_unmapped_states)
            && (c.java_unmapped_states == 0) == c.java_unmapped_blocks.is_empty()
            && c.bedrock_mapped_runtimes == self.state_for_runtime.len()
            && c.bedrock_mapped_runtimes <= c.bedrock_mapped
            && c.bedrock_hash_collisions <= c.bedrock_mapped - c.bedrock_mapped_runtimes
            && c.bedrock_states.checked_sub(c.bedrock_mapped)
                == Some(c.bedrock_unmapped_states)
            && c.bedrock_roundtrip_lossy == bedrock_lossy
            && c.java_roundtrip_lossy == java_lossy
            && sorted(&c.bedrock_unmapped_blocks)
            && sorted(&c.java_unmapped_blocks)
            && self
                .state_for_runtime
                .values()
                .all(|state| (state.0 as usize) < c.java_states)
    }

    /// Gate for pairing this table with `java` in a resident
    /// run: fingerprint mismatch, coverage that disagrees
    /// with the maps, or air that does not round-trip when
    /// recomputed live (the stored flag is never trusted)
    /// is a hard error before any cell is read.
    fn validate_for(&self, java: &BlockRegistry) -> Result<(), BridgeError> {
        if !self.matches_registry(java) || !self.coverage_consistent() {
            return Err(BridgeError::RegistryMismatch {
                table_java_states: self.coverage.java_states,
                registry_states: java.len(),
            });
        }
        if !air_roundtrips(java, &self.state_for_runtime, &self.runtime_for_state) {
            return Err(BridgeError::AirNotMapped);
        }
        if !self.coverage.air_roundtrip {
            // Maps round-trip but the recorded coverage says
            // otherwise: the record is stale, refuse pairing.
            return Err(BridgeError::RegistryMismatch {
                table_java_states: self.coverage.java_states,
                registry_states: java.len(),
            });
        }
        Ok(())
    }

    /// `state_for_runtime` closure for [`import_chunk`] /
    /// [`run_resident_region`]: `None` for a runtime id with
    /// no Java state in the supplied registry (hard error at
    /// the bridge, never air substitution).
    fn state_for_runtime(&self, runtime: i32) -> Option<BlockStateId> {
        self.state_for_runtime.get(&runtime).copied()
    }

    /// `runtime_for_state` closure for [`export_chunk`] /
    /// [`run_resident_region`]: `None` for a Java state with
    /// no Bedrock runtime id (hard error at the bridge, never
    /// a dropped write).
    fn runtime_for_state(&self, state: BlockStateId) -> Option<i32> {
        self.runtime_for_state.get(state.0 as usize).copied().flatten()
    }

    fn coverage(&self) -> &RuntimeIdCoverage {
        &self.coverage
    }
}

/// [`run_resident_region`] with the mapping closures taken
/// from `table` — the integrator entry once a real Java
/// registry exists: supply the registry, its table, and
/// the live-chunk reader; the table/registry pairing and
/// air round-trip are validated before any cell is read
/// ([`RuntimeIdTable::validate_for`]), so a stale table
/// from another registry build can never import/export
/// wrong blocks. Everything else (write zone, tick clock,
/// no partial output, caller-owned ticks/entities) is
/// exactly [`run_resident_region`]'s contract. Still zero
/// production callers (module header blocker unchanged).
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
fn run_resident_region_with_table<'r, B, T, Write, Run>(
    specs: &[RegionChunkSpec],
    min_y: i32,
    height: i32,
    registry: &'r BlockRegistry,
    table: &RuntimeIdTable,
    properties: &B,
    generation: WorldGenerationContext,
    bindings: Option<&FeatureBlockBindings<'r>>,
    world_seed: Option<i64>,
    tick_clock: Option<(i64, i64)>,
    write_zone: Option<(ChunkPos, i32)>,
    runtime_at: impl FnMut(ChunkPos, i32, i32, i32) -> i32,
    write: Write,
    run: Run,
) -> Result<(T, ResidentRegionOutput), RegionRunError>
where
    B: TerrainBlockStates + Clone,
    Write: FnMut(&mut TerrainRegion<'r, B>, [i32; 3], BlockStateId, i32) -> Result<bool, RegionError>,
    Run: FnOnce(&mut TerrainFeatureAccess<'_, 'r, B, Write>) -> Result<T, RegionError>,
{
    table.validate_for(registry)?;
    run_resident_region(
        specs,
        min_y,
        height,
        registry,
        properties,
        generation,
        bindings,
        world_seed,
        tick_clock,
        write_zone,
        runtime_at,
        |runtime| table.state_for_runtime(runtime),
        |state| table.runtime_for_state(state),
        write,
        run,
    )
}

#[cfg(all(test, feature = "g3-tests"))]
mod tests {
    use super::*;
    use horizon_core::nbt::Tag;
    use horizon_world::{
        heightmap::HeightmapState,
        registry::BlockRegistry,
        worldgen::feature::FeatureWorld,
    };

    // Synthetic registry in the same shape src/features.rs already
    // binds against: air 0, stone 1, cave_air 2, void_air 3.
    const AIR: BlockStateId = BlockStateId(0);
    const STONE: BlockStateId = BlockStateId(1);

    fn registry() -> BlockRegistry {
        let state = |id: &str| Tag::compound([("id", Tag::String(id.into()))]);
        BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(horizon_world::DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    state("minecraft:air"),
                    state("minecraft:stone"),
                    state("minecraft:cave_air"),
                    state("minecraft:void_air"),
                ]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:air", Tag::Int(0)),
                    ("minecraft:stone", Tag::Int(1)),
                    ("minecraft:cave_air", Tag::Int(2)),
                    ("minecraft:void_air", Tag::Int(3)),
                ]),
            ),
        ]))
        .expect("synthetic registry is valid")
    }

    #[derive(Clone, Copy)]
    struct State(BlockStateId);
    impl HeightmapState for State {
        fn is_air(self) -> bool {
            self.0 != STONE
        }
        fn is_air_block(self) -> bool {
            self.0 == AIR
        }
        fn has_fluid(self) -> bool {
            false
        }
        fn blocks_motion_in_heightmap(self) -> bool {
            self.0 == STONE
        }
        fn blocks_motion_in_heightmap_no_leaves(self) -> bool {
            self.0 == STONE
        }
    }
    #[derive(Clone, Copy)]
    struct Properties;
    impl TerrainBlockStates for Properties {
        type State = State;
        fn heightmap_state(&self, id: BlockStateId) -> State {
            State(id)
        }
    }

    fn chunk<'r>(registry: &'r BlockRegistry, x: i32, z: i32) -> TerrainChunk<'r, Properties> {
        TerrainChunk::new(ChunkPos::new(x, z), 0, 32, registry, Properties)
            .expect("test chunk is valid")
    }

    fn generation() -> WorldGenerationContext {
        WorldGenerationContext::new(0, 32, 10)
    }

    #[test]
    fn empty_and_duplicate_chunks_are_invalid() {
        let registry = registry();
        assert!(matches!(
            FeatureRegion::<Properties>::new(Vec::new(), generation()),
            Err(RegionError::InvalidChunks)
        ));
        let dup = vec![chunk(&registry, 0, 0), chunk(&registry, 0, 0)];
        assert!(matches!(
            FeatureRegion::new(dup, generation()),
            Err(RegionError::InvalidChunks)
        ));
    }

    #[test]
    fn chunks_sort_by_x_then_z_and_missing_chunk_errors() {
        let registry = registry();
        let region = FeatureRegion::new(
            vec![
                chunk(&registry, 1, 0),
                chunk(&registry, 0, 1),
                chunk(&registry, 0, 0),
            ],
            generation(),
        )
        .unwrap();
        let positions: Vec<(i32, i32)> = region
            .chunks()
            .map(|c| (c.position().x, c.position().z))
            .collect();
        assert_eq!(positions, vec![(0, 0), (0, 1), (1, 0)]);
        assert!(matches!(
            region.block([32, 0, 0]),
            Err(RegionError::MissingChunk([2, 0]))
        ));
        let released: Vec<(i32, i32)> = region
            .into_chunks()
            .iter()
            .map(|c| (c.position().x, c.position().z))
            .collect();
        assert_eq!(released, positions);
    }

    #[test]
    fn write_zone_gates_feature_writes() {
        let registry = registry();
        let mut region = FeatureRegion::new(
            vec![chunk(&registry, 0, 0), chunk(&registry, 1, 0)],
            generation(),
        )
        .unwrap();
        {
            let mut world = region.access_in_zone(ChunkPos::new(0, 0), 0, storage_write);
            assert!(world.set_block([1, 5, 1], STONE, 3).unwrap());
            // Chunk (1,0) is resident but outside the radius-0 zone.
            assert!(!world.set_block([17, 5, 1], STONE, 3).unwrap());
            assert_eq!(world.block([1, 5, 1]).unwrap(), STONE);
            assert_eq!(world.block([17, 5, 1]).unwrap(), AIR);
        }
        assert_eq!(region.block([1, 5, 1]).unwrap(), STONE);
    }

    #[test]
    fn placement_context_delegates_to_region() {
        let registry = registry();
        let mut region = FeatureRegion::new(vec![chunk(&registry, 0, 0)], generation())
            .unwrap()
            .with_world_seed(42)
            .with_tick_clock(100, 7);
        region.set_block_worldgen([1, 5, 1], STONE).unwrap();
        assert_eq!(region.min_y().unwrap(), 0);
        assert_eq!(region.max_y().unwrap(), 31);
        assert_eq!(region.sea_level().unwrap(), 10);
        assert_eq!(region.world_seed().unwrap(), 42);
        assert_eq!(
            region.height(HeightmapType::WorldSurface, 1, 1).unwrap(),
            6
        );
        assert_eq!(region.layer_block([1, 5, 1]).unwrap(), LayerBlock::Ground);
        assert_eq!(region.layer_block([1, 6, 1]).unwrap(), LayerBlock::Empty);
        // No bindings bound: fluid/tag queries stay Unavailable.
        assert!(matches!(
            region.water_at([1, 5, 1]),
            Err(PlacementQueryError::Unavailable)
        ));
        region.schedule_block_tick([1, 5, 1], STONE, 2).unwrap();
        assert_eq!(region.tick_clock(), (100, 8));
    }

    #[test]
    fn bindings_must_share_the_chunk_registry() {
        let make_registry = registry;
        let registry = make_registry();
        let other = make_registry();
        let bindings =
            FeatureBlockBindings::new(&other, std::collections::BTreeSet::new()).unwrap();
        let region = FeatureRegion::new(vec![chunk(&registry, 0, 0)], generation()).unwrap();
        assert!(matches!(
            region.with_block_bindings(&bindings),
            Err(RegionError::InvalidBindings)
        ));
        let bindings =
            FeatureBlockBindings::new(&registry, std::collections::BTreeSet::new()).unwrap();
        let mut region = FeatureRegion::new(vec![chunk(&registry, 0, 0)], generation())
            .unwrap()
            .with_block_bindings(&bindings)
            .unwrap();
        assert!(!region.water_at([1, 5, 1]).unwrap());
    }

    #[test]
    fn upgrade_gates_and_storage_write_edges() {
        let registry = registry();
        let mut region = FeatureRegion::new(vec![chunk(&registry, 0, 0)], generation()).unwrap();
        // Centre chunk must be resident for the live upgrade gate.
        assert!(matches!(
            region.access_upgrading(ChunkPos::new(1, 0), 1, storage_write),
            Err(RegionError::MissingChunk([1, 0]))
        ));
        {
            // Explicit upgrade interval [0, 8): y=5 writes, y=9 is gated
            // to Ok(false) before the closure, storage untouched.
            let mut world = region
                .access_with_upgrade_height(UpgradeWriteHeight::new(0, 8), storage_write);
            assert!(world.set_block([1, 5, 1], STONE, 3).unwrap());
            assert!(!world.set_block([1, 9, 1], STONE, 3).unwrap());
            assert_eq!(world.block([1, 9, 1]).unwrap(), AIR);
            // y=40 is outside the upgrade interval too, so the
            // gate answers Ok(false) before the closure ever sees
            // the out-of-build-height write.
            assert!(!world.set_block([1, 40, 1], STONE, 3).unwrap());
            // Non-resident chunk is an error, not a gated false.
            assert!(matches!(
                world.set_block([17, 5, 1], STONE, 3),
                Err(RegionError::MissingChunk([1, 0]))
            ));
        }
        {
            // Ungated, the same out-of-build-height write reaches
            // storage and is the vendored void-air no-op:
            // storage_write reports Ok(true), nothing is stored.
            let mut world = region.access(storage_write);
            assert!(world.set_block([1, 40, 1], STONE, 3).unwrap());
            assert_eq!(world.block([1, 40, 1]).unwrap(), BlockStateId(3));
        }
        assert_eq!(region.block([1, 5, 1]).unwrap(), STONE);
    }

    #[test]
    fn scan_column_walks_within_resident_chunk_only() {
        let registry = registry();
        let mut region = FeatureRegion::new(vec![chunk(&registry, 0, 0)], generation()).unwrap();
        region.set_block_worldgen([1, 5, 1], STONE).unwrap();
        // Down from y=10 keeping air stops on the stone at y=5.
        assert_eq!(
            region.scan_column([1, 10, 1], -1, 32, |s| s == AIR).unwrap(),
            5
        );
        assert!(matches!(
            region.scan_column([17, 10, 1], -1, 32, |_| true),
            Err(RegionError::MissingChunk([1, 0]))
        ));
    }
    // Bridge contract tests: synthetic Bedrock runtime ids far
    // from the Java BlockStateId values, so a pass proves the
    // mapping closures really ran (no identity shortcut).
    const RUNTIME_AIR: i32 = 100;
    const RUNTIME_STONE: i32 = 200;

    fn state_for_runtime(runtime: i32) -> Option<BlockStateId> {
        match runtime {
            RUNTIME_AIR => Some(AIR),
            RUNTIME_STONE => Some(STONE),
            _ => None,
        }
    }

    fn runtime_for_state(state: BlockStateId) -> Option<i32> {
        match state {
            AIR => Some(RUNTIME_AIR),
            STONE => Some(RUNTIME_STONE),
            _ => None,
        }
    }

    #[test]
    fn bridge_volume_constants_match_bedrock_range() {
        // worldgen MIN_Y=-64, MAX_Y=319 (stage-A file cannot
        // import them; the integrator asserts equality).
        assert_eq!(BRIDGE_HEIGHT, 319 - BRIDGE_MIN_Y + 1);
        assert_eq!(BRIDGE_HEIGHT % 16, 0);
        assert_eq!(bridge_block_index(-64, 1, -64, 2), 1 << 8 | 2 << 4);
        assert_eq!(
            bridge_block_index(-64, 0, -48, 0),
            4096,
            "second subchunk starts at 4096"
        );
    }

    #[test]
    fn bridge_import_export_round_trip_preserves_cells() {
        let registry = registry();
        let chunk = import_chunk(
            ChunkPos::new(2, -1),
            0,
            32,
            &registry,
            Properties,
            PreLightChunkStage::Terrain,
            |lx, y, lz| {
                if (lx, y, lz) == (1, 5, 1) || (lx, y, lz) == (15, 31, 15) {
                    RUNTIME_STONE
                } else {
                    RUNTIME_AIR
                }
            },
            state_for_runtime,
        )
        .unwrap();
        assert_eq!(chunk.generation_stage(), PreLightChunkStage::Terrain);
        assert!(
            chunk.heightmap(HeightmapType::WorldSurface).is_some(),
            "stage heightmaps primed at import"
        );
        let exported = export_chunk(&chunk, runtime_for_state).unwrap();
        assert_eq!((exported.position.x, exported.position.z), (2, -1));
        assert_eq!(
            (exported.min_y, exported.height, exported.stage),
            (0, 32, PreLightChunkStage::Terrain),
            "export carries its volume and stage for re-import"
        );
        assert_eq!(exported.blocks.len(), 2 * 4096);
        assert_eq!(exported.postprocessing.len(), exported.blocks.len() / 4096);
        assert_eq!(
            exported.blocks[bridge_block_index(0, 1, 5, 1)],
            RUNTIME_STONE
        );
        assert_eq!(
            exported.blocks[bridge_block_index(0, 15, 31, 15)],
            RUNTIME_STONE
        );
        assert_eq!(
            exported.blocks.iter().filter(|&&r| r != RUNTIME_AIR).count(),
            2,
            "every other cell round-trips as air runtime"
        );
    }

    #[test]
    fn bridge_mapping_gaps_are_hard_errors() {
        let registry = registry();
        // Unmapped runtime id at one cell aborts the import.
        let err = import_chunk(
            ChunkPos::new(0, 0),
            0,
            32,
            &registry,
            Properties,
            PreLightChunkStage::Terrain,
            |lx, y, lz| if (lx, y, lz) == (3, 7, 3) { 999 } else { RUNTIME_AIR },
            state_for_runtime,
        );
        assert!(matches!(
            err,
            Err(BridgeError::UnmappedRuntime {
                runtime: 999,
                at: [3, 7, 3]
            })
        ));
        // Unmapped state on export aborts instead of dropping it.
        let mut chunk = import_chunk(
            ChunkPos::new(0, 0),
            0,
            32,
            &registry,
            Properties,
            PreLightChunkStage::Terrain,
            |_, _, _| RUNTIME_AIR,
            state_for_runtime,
        )
        .unwrap();
        chunk.set_block_raw(1, 5, 1, STONE).unwrap();
        let err = export_chunk(&chunk, |state| {
            if state == AIR {
                Some(RUNTIME_AIR)
            } else {
                None
            }
        });
        assert!(matches!(
            err,
            Err(BridgeError::UnmappedState {
                state: STONE,
                at: [1, 5, 1]
            })
        ));
        // Volume must be a positive multiple of 16.
        for height in [0, -16, 24] {
            assert!(matches!(
                import_chunk(
                    ChunkPos::new(0, 0),
                    0,
                    height,
                    &registry,
                    Properties,
                    PreLightChunkStage::Terrain,
                    |_, _, _| RUNTIME_AIR,
                    state_for_runtime,
                ),
                Err(BridgeError::InvalidVolume { .. })
            ));
        }
    }

    #[test]
    fn bridge_checked_index_bounds_every_axis() {
        assert_eq!(
            checked_bridge_block_index(-64, 384, 1, -64, 2),
            Some(bridge_block_index(-64, 1, -64, 2))
        );
        assert_eq!(
            checked_bridge_block_index(-64, 384, 15, 319, 15),
            Some(384 / 16 * 4096 - 1),
            "last cell of the Bedrock volume is the last index"
        );
        for (lx, y, lz) in [(16, 0, 0), (-1, 0, 0), (0, 0, 16), (0, -65, 0), (0, 320, 0)] {
            assert_eq!(checked_bridge_block_index(-64, 384, lx, y, lz), None);
        }
        assert_eq!(checked_bridge_block_index(0, 0, 0, 0, 0), None);
        // A partial top section has no exported cells: rows in it
        // must not index past `blocks`.
        assert_eq!(checked_bridge_block_index(0, 24, 0, 20, 0), None);
        assert_eq!(checked_bridge_block_index(0, 17, 0, 16, 0), None);
        assert_eq!(checked_bridge_block_index(0, -16, 0, 0, 0), None);
        assert_eq!(checked_bridge_block_index(-64, 384, 0, i32::MAX, 0), None);
        // Invalid volumes have no exported blocks: unaligned
        // min_y, out-of-range min_y/height, top above 2032.
        for (min_y, height, y) in [
            (8, 32, 8),
            (-2048, 16, -2048),
            (0, 4080, 0),
            (2016, 32, 2016),
        ] {
            assert_eq!(
                checked_bridge_block_index(min_y, height, 0, y, 0),
                None,
                "min_y={min_y} height={height}"
            );
        }
    }

    #[test]
    #[should_panic(expected = "bridge cell out of contract")]
    fn bridge_unchecked_index_panics_instead_of_aliasing() {
        // lx=16 would silently alias the next subchunk's first cell.
        let _ = bridge_block_index(0, 16, 0, 0);
    }

    #[test]
    #[should_panic(expected = "bridge cell out of contract")]
    fn bridge_unchecked_index_panics_on_overflow_instead_of_wrapping() {
        // y - min_y overflows i32; wrapping would alias a low cell.
        let _ = bridge_block_index(-2032, 0, i32::MAX, 0);
    }

    #[test]
    fn bridge_volume_bounds_mirror_heightmap_and_skip_closures() {
        let registry = registry();
        // Unaligned min_y, out-of-range min_y/height, top above
        // 2032, and overflowing top: all one variant, and the
        // panicking reader proves no cell is read first.
        for (min_y, height) in [
            (8, 32),
            (-2048, 16),
            (2032, 16),
            (0, 4080),
            (2016, 32),
            (i32::MAX - 15, 32),
        ] {
            assert!(
                matches!(
                    import_chunk(
                        ChunkPos::new(0, 0),
                        min_y,
                        height,
                        &registry,
                        Properties,
                        PreLightChunkStage::Terrain,
                        |_, _, _| panic!("rejected volume must not be read"),
                        state_for_runtime,
                    ),
                    Err(BridgeError::InvalidVolume { .. })
                ),
                "min_y={min_y} height={height}"
            );
        }
        // Both vendored extremes are usable volumes.
        for min_y in [-2032, 2016] {
            let chunk = import_chunk(
                ChunkPos::new(0, 0),
                min_y,
                16,
                &registry,
                Properties,
                PreLightChunkStage::Terrain,
                |_, _, _| RUNTIME_AIR,
                state_for_runtime,
            )
            .unwrap();
            assert_eq!((chunk.min_y(), chunk.height()), (min_y, 16));
        }
    }

    #[test]
    fn bridge_foreign_state_is_hard_error_and_cave_air_survives() {
        let registry = registry();
        // Section storage would store BlockStateId(9999) silently;
        // the bridge must refuse it, naming runtime and cell.
        let err = import_chunk(
            ChunkPos::new(0, 0),
            0,
            32,
            &registry,
            Properties,
            PreLightChunkStage::Terrain,
            |lx, y, lz| if (lx, y, lz) == (2, 6, 2) { 777 } else { RUNTIME_AIR },
            |runtime| match runtime {
                RUNTIME_AIR => Some(AIR),
                777 => Some(BlockStateId(9999)),
                _ => None,
            },
        );
        assert!(matches!(
            err,
            Err(BridgeError::StateOutsideRegistry {
                runtime: 777,
                state: BlockStateId(9999),
                at: [2, 6, 2]
            })
        ));
        // Only default air is skipped on import: cave_air is
        // written to section storage. In a section that also
        // holds a non-air block it reads and exports back as its
        // own runtime, never collapsed by the bridge.
        const CAVE_AIR: BlockStateId = BlockStateId(2);
        let chunk = import_chunk(
            ChunkPos::new(0, 0),
            0,
            32,
            &registry,
            Properties,
            PreLightChunkStage::Terrain,
            |lx, y, lz| match (lx, y, lz) {
                (1, 5, 1) => 300,
                (2, 5, 2) => RUNTIME_STONE,
                _ => RUNTIME_AIR,
            },
            |runtime| match runtime {
                RUNTIME_AIR => Some(AIR),
                RUNTIME_STONE => Some(STONE),
                300 => Some(CAVE_AIR),
                _ => None,
            },
        )
        .unwrap();
        assert_eq!(chunk.block(1, 5, 1), CAVE_AIR);
        let exported = export_chunk(&chunk, |state| match state {
            AIR => Some(RUNTIME_AIR),
            STONE => Some(RUNTIME_STONE),
            CAVE_AIR => Some(300),
            _ => None,
        })
        .unwrap();
        assert_eq!(exported.blocks[bridge_block_index(0, 1, 5, 1)], 300);
        assert_eq!(
            exported.blocks[bridge_block_index(0, 2, 5, 2)],
            RUNTIME_STONE
        );
        // Vanilla proto-chunk collapse, pinned: cave_air alone in
        // an otherwise all-air section reads back as default air
        // (the vendored non-air count is is_air-based, exactly
        // like Java's hasOnlyAir), so it exports as air runtime.
        // This is the resident chunk's semantics, not a bridge
        // substitution: the mapping closures above prove the
        // bridge itself never rewrites cave_air.
        let chunk = import_chunk(
            ChunkPos::new(0, 0),
            0,
            32,
            &registry,
            Properties,
            PreLightChunkStage::Terrain,
            |lx, y, lz| if (lx, y, lz) == (1, 5, 1) { 300 } else { RUNTIME_AIR },
            |runtime| match runtime {
                RUNTIME_AIR => Some(AIR),
                300 => Some(CAVE_AIR),
                _ => None,
            },
        )
        .unwrap();
        assert_eq!(chunk.block(1, 5, 1), AIR);
        let exported = export_chunk(&chunk, runtime_for_state).unwrap();
        assert_eq!(
            exported.blocks[bridge_block_index(0, 1, 5, 1)],
            RUNTIME_AIR
        );
    }

    #[test]
    fn bridge_first_error_is_lowest_cell_in_walk_order() {
        let registry = registry();
        let reads = std::cell::Cell::new(0usize);
        // Two unmapped cells: y is the outer axis, so the y=3
        // cell fails first even at the far corner, after exactly
        // the cells before it in y/lx/lz order were read.
        let err = import_chunk(
            ChunkPos::new(0, 0),
            0,
            32,
            &registry,
            Properties,
            PreLightChunkStage::Terrain,
            |lx, y, lz| {
                reads.set(reads.get() + 1);
                match (lx, y, lz) {
                    (15, 3, 15) => 999,
                    (0, 4, 0) => 888,
                    _ => RUNTIME_AIR,
                }
            },
            state_for_runtime,
        );
        assert!(matches!(
            err,
            Err(BridgeError::UnmappedRuntime {
                runtime: 999,
                at: [15, 3, 15]
            })
        ));
        assert_eq!(reads.get(), 3 * 256 + 15 * 16 + 16);
    }

    #[test]
    fn bridge_error_source_chains_only_terrain() {
        use std::error::Error as _;
        let terrain = BridgeError::from(TerrainError::MissingAir);
        assert!(terrain.source().is_some());
        let unmapped = BridgeError::UnmappedRuntime {
            runtime: 1,
            at: [0, 0, 0],
        };
        assert!(unmapped.source().is_none());
        assert!(unmapped.to_string().contains("runtime id 1"));
    }

    #[test]
    fn bridge_region_write_exports_back_by_position() {
        let registry = registry();
        let import = |x: i32| {
            import_chunk(
                ChunkPos::new(x, 0),
                0,
                32,
                &registry,
                Properties,
                PreLightChunkStage::Terrain,
                |_, _, _| RUNTIME_AIR,
                state_for_runtime,
            )
            .unwrap()
        };
        // Deliberately unsorted: region sorts, export matches by
        // position, and the radius-0 zone keeps the neighbour
        // chunk untouched.
        let mut region = FeatureRegion::new(vec![import(1), import(0)], generation()).unwrap();
        {
            let mut world = region.access_in_zone(ChunkPos::new(0, 0), 0, storage_write);
            assert!(world.set_block([1, 5, 1], STONE, 3).unwrap());
            assert!(!world.set_block([17, 5, 1], STONE, 3).unwrap());
        }
        let mut exported: Vec<ExportedChunk> = region
            .into_chunks()
            .iter()
            .map(|c| export_chunk(c, runtime_for_state).unwrap())
            .collect();
        exported.sort_by_key(|e| e.position.x);
        assert_eq!(
            exported[0].blocks[bridge_block_index(0, 1, 5, 1)],
            RUNTIME_STONE,
            "feature write crossed back to the centre chunk"
        );
        assert!(
            exported[1].blocks.iter().all(|&r| r == RUNTIME_AIR),
            "gated neighbour chunk exports unchanged"
        );
    }

    fn spec(x: i32, z: i32) -> RegionChunkSpec {
        RegionChunkSpec {
            position: ChunkPos::new(x, z),
            stage: PreLightChunkStage::Terrain,
        }
    }

    #[test]
    fn run_resident_region_round_trips_write_zone_seed_and_tick_clock() {
        let registry = registry();
        // Unsorted specs, one pre-existing stone in the neighbour
        // chunk: output must come back x-then-z, the radius-0
        // zone must keep the feature write in the centre chunk,
        // and seed/tick state must survive the round trip.
        let specs = [spec(1, 0), spec(0, 0)];
        let (placed, output) = run_resident_region(
            &specs,
            0,
            32,
            &registry,
            &Properties,
            generation(),
            None,
            Some(42),
            Some((100, 7)),
            Some((ChunkPos::new(0, 0), 0)),
            |pos, lx, y, lz| {
                if pos == ChunkPos::new(1, 0) && (lx, y, lz) == (2, 3, 2) {
                    RUNTIME_STONE
                } else {
                    RUNTIME_AIR
                }
            },
            state_for_runtime,
            runtime_for_state,
            storage_write,
            |world| {
                assert_eq!(world.world_seed().unwrap(), 42);
                let inside = world.set_block([1, 5, 1], STONE, 3)?;
                let gated = world.set_block([17, 5, 1], STONE, 3)?;
                world.schedule_block_tick([1, 5, 1], STONE, 2).unwrap();
                Ok((inside, gated))
            },
        )
        .unwrap();
        assert_eq!(placed, (true, false), "zone gates the neighbour write");
        assert_eq!(output.tick_clock, (100, 8), "scheduled tick advanced order");
        let positions: Vec<(i32, i32)> = output
            .chunks
            .iter()
            .map(|c| (c.position.x, c.position.z))
            .collect();
        assert_eq!(positions, vec![(0, 0), (1, 0)], "export sorted x-then-z");
        assert_eq!(
            output.chunks[0].blocks[bridge_block_index(0, 1, 5, 1)],
            RUNTIME_STONE,
            "feature write exported in centre chunk"
        );
        assert_eq!(
            output.chunks[1].blocks[bridge_block_index(0, 2, 3, 2)],
            RUNTIME_STONE,
            "pre-existing neighbour cell round-tripped"
        );
        assert_eq!(
            output.chunks[1].blocks[bridge_block_index(0, 1, 5, 1)],
            RUNTIME_AIR,
            "gated write never reached neighbour storage"
        );
        assert_eq!(
            output.chunks.iter().map(|c| c.stage).collect::<Vec<_>>(),
            vec![PreLightChunkStage::Terrain; 2]
        );
    }

    #[test]
    fn assemble_rejects_empty_and_duplicate_specs_before_reading_cells() {
        let registry = registry();
        for specs in [Vec::new(), vec![spec(0, 0), spec(0, 0)]] {
            let err = assemble_resident_region(
                &specs,
                0,
                32,
                &registry,
                &Properties,
                generation(),
                None,
                None,
                None,
                |_, _, _, _| panic!("rejected spec set must not be read"),
                state_for_runtime,
            );
            assert!(matches!(
                err,
                Err(RegionRunError::Region(RegionError::InvalidChunks))
            ));
        }
    }

    #[test]
    fn assemble_rejects_volume_and_bindings_before_reading_cells() {
        let other = registry();
        let registry = registry();
        let foreign =
            FeatureBlockBindings::new(&other, std::collections::BTreeSet::new()).unwrap();
        let specs = [spec(0, 0)];
        // Invalid volume: Bridge arm, reader never runs.
        let err = assemble_resident_region(
            &specs,
            8,
            32,
            &registry,
            &Properties,
            generation(),
            None,
            None,
            None,
            |_, _, _, _| panic!("invalid volume must not be read"),
            state_for_runtime,
        );
        assert!(matches!(
            err,
            Err(RegionRunError::Bridge(BridgeError::InvalidVolume {
                min_y: 8,
                height: 32
            }))
        ));
        // Bindings over another registry: Region arm, reader
        // never runs (previously this failed only after every
        // chunk had been imported).
        let err = assemble_resident_region(
            &specs,
            0,
            32,
            &registry,
            &Properties,
            generation(),
            Some(&foreign),
            None,
            None,
            |_, _, _, _| panic!("foreign bindings must not be read"),
            state_for_runtime,
        );
        assert!(matches!(
            err,
            Err(RegionRunError::Region(RegionError::InvalidBindings))
        ));
        // Oversized spec set (>4096): rejected before reading.
        let many: Vec<RegionChunkSpec> = (0..4097).map(|i| spec(i, 0)).collect();
        let err = assemble_resident_region(
            &many,
            0,
            32,
            &registry,
            &Properties,
            generation(),
            None,
            None,
            None,
            |_, _, _, _| panic!("oversized spec set must not be read"),
            state_for_runtime,
        );
        assert!(matches!(
            err,
            Err(RegionRunError::Region(RegionError::InvalidChunks))
        ));
    }

    #[test]
    fn run_resident_region_errors_abort_with_no_partial_output() {
        let registry = registry();
        let specs = [spec(0, 0)];
        // Feature body error: Region arm, no output value at all.
        let err = run_resident_region(
            &specs,
            0,
            32,
            &registry,
            &Properties,
            generation(),
            None,
            None,
            None,
            None,
            |_, _, _, _| RUNTIME_AIR,
            state_for_runtime,
            runtime_for_state,
            storage_write,
            |_world| Err::<(), _>(RegionError::MissingChunk([9, 9])),
        );
        assert!(matches!(
            err,
            Err(RegionRunError::Region(RegionError::MissingChunk([9, 9])))
        ));
        // Unmapped export state (feature wrote stone, mapping has
        // no runtime for it): Bridge arm, write not dropped.
        let err = run_resident_region(
            &specs,
            0,
            32,
            &registry,
            &Properties,
            generation(),
            None,
            None,
            None,
            None,
            |_, _, _, _| RUNTIME_AIR,
            state_for_runtime,
            |state| if state == AIR { Some(RUNTIME_AIR) } else { None },
            storage_write,
            |world| world.set_block([1, 5, 1], STONE, 3),
        );
        assert!(matches!(
            err,
            Err(RegionRunError::Bridge(BridgeError::UnmappedState {
                state: STONE,
                at: [1, 5, 1]
            }))
        ));
        // Unmapped import runtime: Bridge arm before any feature runs.
        let err = run_resident_region(
            &specs,
            0,
            32,
            &registry,
            &Properties,
            generation(),
            None,
            None,
            None,
            None,
            |_, lx, y, lz| if (lx, y, lz) == (0, 0, 0) { 999 } else { RUNTIME_AIR },
            state_for_runtime,
            runtime_for_state,
            storage_write,
            |_world| -> Result<(), RegionError> {
                panic!("feature must not run after failed import")
            },
        );
        assert!(matches!(
            err,
            Err(RegionRunError::Bridge(BridgeError::UnmappedRuntime {
                runtime: 999,
                at: [0, 0, 0]
            }))
        ));
    }

    #[test]
    fn neighbourhood_specs_bounds_overflow_and_centre() {
        let specs =
            neighbourhood_specs(ChunkPos::new(3, -2), 1, PreLightChunkStage::Terrain).unwrap();
        assert_eq!(specs.len(), 9);
        assert_eq!(specs[0].position, ChunkPos::new(2, -3));
        assert_eq!(specs[4].position, ChunkPos::new(3, -2), "centre resident");
        assert_eq!(specs[8].position, ChunkPos::new(4, -1));
        assert!(specs.iter().all(|s| s.stage == PreLightChunkStage::Terrain));
        assert_eq!(
            neighbourhood_specs(ChunkPos::new(0, 0), 0, PreLightChunkStage::Terrain)
                .unwrap()
                .len(),
            1
        );
        for radius in [-1, 32] {
            assert!(
                neighbourhood_specs(ChunkPos::new(0, 0), radius, PreLightChunkStage::Terrain)
                    .is_none()
            );
        }
        assert!(neighbourhood_specs(
            ChunkPos::new(i32::MAX, 0),
            1,
            PreLightChunkStage::Terrain
        )
        .is_none());
    }

    #[test]
    fn runtime_id_table_extracts_from_bedrock_registry_data() {
        // Synthetic Java registry (air/stone/cave_air/void_air):
        // the table must extract air/stone from the tree's real
        // Bedrock registry data, collapse cave/void air onto
        // the air id exactly as the registry owner does, and
        // never fabricate a runtime id.
        let java = registry();
        let table = RuntimeIdTable::build(&java);
        let bedrock = crate::registry::registry();
        let air_runtime = crate::registry::air_hash();
        let stone_runtime = bedrock
            .runtime_id_strict("minecraft:stone", &[])
            .expect("stone is a canonical Bedrock state");
        assert_eq!(table.state_for_runtime(air_runtime), Some(AIR));
        assert_eq!(table.state_for_runtime(stone_runtime), Some(STONE));
        assert_eq!(table.runtime_for_state(AIR), Some(air_runtime));
        assert_eq!(table.runtime_for_state(STONE), Some(stone_runtime));
        // cave_air/void_air collapse onto the single Bedrock
        // air id in the tree's registry owner: they export as
        // air, import back as default air, and the collapse
        // is counted lossy below, not hidden.
        assert_eq!(table.runtime_for_state(BlockStateId(2)), Some(air_runtime));
        assert_eq!(table.runtime_for_state(BlockStateId(3)), Some(air_runtime));
        assert_eq!(table.state_for_runtime(i32::MAX), None);
        assert_eq!(table.runtime_for_state(BlockStateId(9999)), None);
        let coverage = table.coverage();
        assert_eq!(coverage.bedrock_states, bedrock.state_count);
        assert!(coverage.bedrock_states > 10_000);
        // Only air/stone exist in the synthetic Java registry,
        // so nearly every Bedrock state is honestly unmapped.
        assert!(coverage.bedrock_mapped >= 2);
        assert!(coverage.bedrock_mapped < coverage.bedrock_states);
        assert!(!coverage.bedrock_unmapped_blocks.is_empty());
        assert_eq!(coverage.java_states, 4);
        assert_eq!(coverage.java_mapped, 4);
        // cave_air + void_air import back as default air.
        assert_eq!(coverage.java_roundtrip_lossy, 2);
        assert_eq!(
            coverage.bedrock_unmapped_states,
            coverage.bedrock_states - coverage.bedrock_mapped
        );
        assert!(
            coverage.bedrock_mapped_runtimes + coverage.bedrock_hash_collisions
                <= coverage.bedrock_mapped
        );
        assert_eq!(coverage.java_unmapped_states, 0);
        assert!(coverage.java_unmapped_blocks.is_empty());
        assert!(coverage.air_roundtrip, "air round-trips both ways");
        assert!(table.matches_registry(&java));
        assert!(table.validate_for(&java).is_ok());
        // A rebuilt registry with identical states in
        // identical order is the same authority: matches.
        assert!(table.matches_registry(&registry()));
    }

    fn registry_with_order(ids: &[&str]) -> BlockRegistry {
        let state = |id: &str| Tag::compound([("id", Tag::String(id.into()))]);
        let defaults: Vec<(&str, Tag)> = ids
            .iter()
            .enumerate()
            .map(|(index, id)| (*id, Tag::Int(index as i32)))
            .collect();
        BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(horizon_world::DATA_VERSION)),
            (
                "states",
                Tag::List(ids.iter().map(|id| state(id)).collect()),
            ),
            ("defaults", Tag::compound(defaults)),
        ]))
        .expect("synthetic registry is valid")
    }

    #[test]
    fn runtime_id_table_refuses_reordered_registry_before_reading() {
        let java = registry();
        let table = RuntimeIdTable::build(&java);
        // Same blocks, stone/air ids swapped: every
        // BlockStateId in the table would name the wrong
        // block, so the pairing must be refused even though
        // the state count is identical.
        let reordered = registry_with_order(&[
            "minecraft:stone",
            "minecraft:air",
            "minecraft:cave_air",
            "minecraft:void_air",
        ]);
        assert!(!table.matches_registry(&reordered));
        assert!(matches!(
            table.validate_for(&reordered),
            Err(BridgeError::RegistryMismatch {
                table_java_states: 4,
                registry_states: 4
            })
        ));
        let specs = [spec(0, 0)];
        let err = run_resident_region_with_table(
            &specs,
            0,
            32,
            &reordered,
            &table,
            &Properties,
            generation(),
            None,
            None,
            None,
            None,
            |_, _, _, _| panic!("mismatched registry must not be read"),
            storage_write,
            |_world| -> Result<(), RegionError> {
                panic!("feature must not run on a mismatched table")
            },
        );
        assert!(matches!(
            err,
            Err(RegionRunError::Bridge(BridgeError::RegistryMismatch { .. }))
        ));
    }

    #[test]
    fn runtime_id_table_without_air_refuses_run_before_reading() {
        // No minecraft:air at all: nothing is fabricated to
        // fill it, coverage says so, and the run entry
        // refuses before reading a cell.
        let java = registry_with_order(&["minecraft:stone"]);
        let table = RuntimeIdTable::build(&java);
        assert!(!table.coverage().air_roundtrip);
        assert!(
            table
                .coverage()
                .bedrock_unmapped_blocks
                .iter()
                .any(|name| name == "minecraft:air")
        );
        assert!(matches!(
            table.validate_for(&java),
            Err(BridgeError::AirNotMapped)
        ));
        let specs = [spec(0, 0)];
        let err = run_resident_region_with_table(
            &specs,
            0,
            32,
            &java,
            &table,
            &Properties,
            generation(),
            None,
            None,
            None,
            None,
            |_, _, _, _| panic!("air-less registry must not be read"),
            storage_write,
            |_world| -> Result<(), RegionError> {
                panic!("feature must not run without air")
            },
        );
        assert!(matches!(
            err,
            Err(RegionRunError::Bridge(BridgeError::AirNotMapped))
        ));
    }

    #[test]
    fn run_resident_region_with_table_round_trips_real_runtime_ids() {
        // End to end over the tree's real Bedrock registry
        // data: live cells carry real air/stone runtime ids,
        // the feature writes stone, export returns the real
        // stone runtime — no synthetic mapping closures.
        let java = registry();
        let table = RuntimeIdTable::build(&java);
        let air_runtime = crate::registry::air_hash();
        let stone_runtime = crate::registry::registry()
            .runtime_id_strict("minecraft:stone", &[])
            .expect("stone is a canonical Bedrock state");
        let specs = [spec(0, 0)];
        let (placed, output) = run_resident_region_with_table(
            &specs,
            0,
            32,
            &java,
            &table,
            &Properties,
            generation(),
            None,
            Some(42),
            Some((100, 7)),
            Some((ChunkPos::new(0, 0), 0)),
            |_, lx, y, lz| {
                if (lx, y, lz) == (2, 3, 2) {
                    stone_runtime
                } else {
                    air_runtime
                }
            },
            storage_write,
            |world| world.set_block([1, 5, 1], STONE, 3),
        )
        .unwrap();
        assert!(placed);
        assert_eq!(output.chunks.len(), 1);
        let blocks = &output.chunks[0].blocks;
        assert_eq!(blocks[bridge_block_index(0, 1, 5, 1)], stone_runtime);
        assert_eq!(
            blocks[bridge_block_index(0, 2, 3, 2)],
            stone_runtime,
            "pre-existing stone round-tripped"
        );
        assert_eq!(
            blocks.iter().filter(|&&r| r != air_runtime).count(),
            2,
            "every other cell exports as the real air runtime"
        );
    }

    fn registry_with_log(axes: &[&str], log_default: i32) -> BlockRegistry {
        let mut states = vec![Tag::compound([("id", Tag::String("minecraft:air".into()))])];
        for axis in axes {
            states.push(Tag::compound([
                ("id", Tag::String("minecraft:oak_log".into())),
                (
                    "properties",
                    Tag::compound([("axis", Tag::String((*axis).into()))]),
                ),
            ]));
        }
        BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(horizon_world::DATA_VERSION)),
            ("states", Tag::List(states)),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:air", Tag::Int(0)),
                    ("minecraft:oak_log", Tag::Int(log_default)),
                ]),
            ),
        ]))
        .expect("synthetic log registry is valid")
    }

    #[test]
    fn runtime_id_table_fingerprint_covers_properties_and_defaults() {
        // Same names, same order, same state count: only a
        // property value differs, so ids would name a
        // different state. The fingerprint must refuse it.
        let java = registry_with_log(&["x"], 1);
        let table = RuntimeIdTable::build(&java);
        assert!(table.validate_for(&java).is_ok());
        let other_value = registry_with_log(&["z"], 1);
        assert!(!table.matches_registry(&other_value));
        assert!(matches!(
            table.validate_for(&other_value),
            Err(BridgeError::RegistryMismatch { .. })
        ));
        // Identical states in identical order, only the
        // block default moved: resolve() would fill omitted
        // properties from a different state, so refuse too.
        let two = registry_with_log(&["x", "y"], 1);
        let table = RuntimeIdTable::build(&two);
        let moved_default = registry_with_log(&["x", "y"], 2);
        assert!(!table.matches_registry(&moved_default));
        assert!(matches!(
            table.validate_for(&moved_default),
            Err(BridgeError::RegistryMismatch { .. })
        ));
        assert!(table.validate_for(&registry_with_log(&["x", "y"], 1)).is_ok());
    }

    #[test]
    fn runtime_id_table_validation_never_trusts_stored_coverage() {
        let java = registry();
        // Inflated mapped count: coverage disagrees with maps.
        let mut table = RuntimeIdTable::build(&java);
        table.coverage.java_mapped += 1;
        assert!(matches!(
            table.validate_for(&java),
            Err(BridgeError::RegistryMismatch { .. })
        ));
        // Forward id outside the registry, counts adjusted
        // so only the in-range check can refuse it.
        let mut table = RuntimeIdTable::build(&java);
        table.state_for_runtime.insert(i32::MIN, BlockStateId(9999));
        table.coverage.bedrock_mapped += 1;
        table.coverage.bedrock_mapped_runtimes += 1;
        table.coverage.bedrock_unmapped_states -= 1;
        table.coverage.bedrock_roundtrip_lossy += 1;
        assert!(matches!(
            table.validate_for(&java),
            Err(BridgeError::RegistryMismatch { .. })
        ));
        // Air-less registry with the stored flag forged true:
        // live recomputation still refuses with AirNotMapped.
        let airless = registry_with_order(&["minecraft:stone"]);
        let mut table = RuntimeIdTable::build(&airless);
        table.coverage.air_roundtrip = true;
        assert!(matches!(
            table.validate_for(&airless),
            Err(BridgeError::AirNotMapped)
        ));
        // Round-tripping maps with the stored flag forged
        // false: stale record, refused as a mismatch.
        let mut table = RuntimeIdTable::build(&java);
        table.coverage.air_roundtrip = false;
        assert!(matches!(
            table.validate_for(&java),
            Err(BridgeError::RegistryMismatch { .. })
        ));
    }

    #[test]
    fn bridge_mapping_closures_run_once_per_distinct_id() {
        // Memoization contract: over a full 32-high volume
        // (8192 cells, two distinct ids/states) each mapping
        // closure runs once per distinct id/state, not per
        // cell, and the round trip is unchanged.
        let registry = registry();
        let import_calls = std::cell::Cell::new(0usize);
        let chunk = import_chunk(
            ChunkPos::new(0, 0),
            0,
            32,
            &registry,
            Properties,
            PreLightChunkStage::Terrain,
            |lx, y, lz| {
                if (lx + y + lz) % 3 == 0 {
                    RUNTIME_STONE
                } else {
                    RUNTIME_AIR
                }
            },
            |runtime| {
                import_calls.set(import_calls.get() + 1);
                state_for_runtime(runtime)
            },
        )
        .unwrap();
        assert_eq!(import_calls.get(), 2, "once per distinct runtime id");
        let export_calls = std::cell::Cell::new(0usize);
        let exported = export_chunk(&chunk, |state| {
            export_calls.set(export_calls.get() + 1);
            runtime_for_state(state)
        })
        .unwrap();
        assert_eq!(export_calls.get(), 2, "once per distinct state");
        assert_eq!(
            exported.blocks[bridge_block_index(0, 0, 0, 0)],
            RUNTIME_STONE
        );
        assert_eq!(
            exported.blocks[bridge_block_index(0, 1, 0, 0)],
            RUNTIME_AIR
        );
        // A mapping failure still names its first cell in
        // walk order, memoized successes notwithstanding.
        let err = import_chunk(
            ChunkPos::new(0, 0),
            0,
            32,
            &registry,
            Properties,
            PreLightChunkStage::Terrain,
            |lx, y, lz| {
                if (lx, y, lz) == (3, 2, 1) || (lx, y, lz) == (0, 5, 0) {
                    999
                } else {
                    RUNTIME_AIR
                }
            },
            state_for_runtime,
        );
        assert!(matches!(
            err,
            Err(BridgeError::UnmappedRuntime {
                runtime: 999,
                at: [3, 2, 1]
            })
        ));
    }

    #[test]
    fn bounded_recorded_world_records_every_write_path_in_order() {
        // Production contract (sole bounded entry):
        // set_block (closure), set_section_block (ore
        // path), set_chunk_block and destroy each record
        // exactly once, interleaved in call order,
        // duplicates kept; a rejected write (non-resident
        // chunk) and destroying air record nothing. This
        // is the ore-write path the deleted lossy entry
        // dropped.
        let registry = registry();
        let ((), writes, effects) = run_bounded_cell_region(
            &registry,
            &Properties,
            generation(),
            0,
            31,
            ([0, 0, 0], [15, 15, 15]),
            |_, _, _| None,
            |world| {
                world.set_block([1, 5, 1], STONE, 3)?;
                world
                    .set_section_block([2, 5, 1], STONE)
                    .map_err(|_| RegionError::InvalidChunks)?;
                world
                    .set_chunk_block([3, 5, 1], STONE)
                    .map_err(|_| RegionError::InvalidChunks)?;
                // Duplicate cell, second write: kept, as the
                // duplicate world kept it.
                world.set_block([1, 5, 1], STONE, 3)?;
                // Stone-into-stone section write (the synthetic
                // ore case): recorded even though storage does
                // not change, so no diff is needed to see it.
                world
                    .set_section_block([1, 5, 1], STONE)
                    .map_err(|_| RegionError::InvalidChunks)?;
                // Destroy records the air replacement once;
                // destroying the now-air cell records nothing.
                assert!(world
                    .destroy_block_without_entity([2, 5, 1], false)
                    .map_err(|_| RegionError::InvalidChunks)?);
                assert!(!world
                    .destroy_block_without_entity([2, 5, 1], false)
                    .map_err(|_| RegionError::InvalidChunks)?);
                // Non-resident chunk: error, no record.
                assert!(world.set_section_block([64, 5, 1], STONE).is_err());
                assert!(world.set_block([64, 5, 1], STONE, 3).is_err());
                // Reads see section/chunk writes immediately.
                assert_eq!(world.block([3, 5, 1])?, STONE);
                assert_eq!(world.block([2, 5, 1])?, AIR);
                Ok::<(), RegionError>(())
            },
        )
        .unwrap();
        assert!(effects.is_empty());
        assert_eq!(
            writes,
            vec![
                ([1, 5, 1], STONE),
                ([2, 5, 1], STONE),
                ([3, 5, 1], STONE),
                ([1, 5, 1], STONE),
                ([1, 5, 1], STONE),
                ([2, 5, 1], AIR),
            ]
        );
    }

    #[test]
    fn bounded_recorded_world_records_tick_and_postprocessing_effects() {
        // Defect: tick/postprocessing calls delegated only
        // into proto containers the bounded entry drops
        // with the region, so effects vanished while only
        // writes returned (the duplicate world records
        // them). Accepted calls now record once, in order,
        // duplicates kept; rejected (non-resident) calls
        // record nothing, and the entry returns the final
        // effects beside the writes (no in-closure drain
        // needed, nothing lost with the dropped region).
        let registry = registry();
        let ((), writes, effects) = run_bounded_cell_region(
            &registry,
            &Properties,
            generation(),
            0,
            31,
            ([0, 0, 0], [15, 15, 15]),
            |_, _, _| None,
            |world| {
                world
                    .schedule_block_tick([1, 5, 1], STONE, 7)
                    .map_err(|_| RegionError::InvalidChunks)?;
                world
                    .schedule_fluid_tick(
                        [2, 5, 1],
                        horizon_world::fluid::FluidKind::Water,
                        3,
                    )
                    .map_err(|_| RegionError::InvalidChunks)?;
                world
                    .mark_postprocessing([3, 5, 1])
                    .map_err(|_| RegionError::InvalidChunks)?;
                world
                    .mark_postprocessing([3, 5, 1])
                    .map_err(|_| RegionError::InvalidChunks)?;
                assert!(world.schedule_block_tick([64, 5, 1], STONE, 1).is_err());
                assert!(world
                    .schedule_fluid_tick(
                        [64, 5, 1],
                        horizon_world::fluid::FluidKind::Water,
                        1,
                    )
                    .is_err());
                assert!(world.mark_postprocessing([64, 5, 1]).is_err());
                // Mid-placement read agrees with what the
                // entry returns after the run.
                assert!(!world.recorded_effects().is_empty());
                Ok::<(), RegionError>(())
            },
        )
        .unwrap();
        assert!(writes.is_empty());
        assert_eq!(
            effects,
            RecordedFeatureEffects {
                block_ticks: vec![([1, 5, 1], STONE, 7)],
                fluid_ticks: vec![(
                    [2, 5, 1],
                    horizon_world::fluid::FluidKind::Water,
                    3
                )],
                postprocessing: vec![[3, 5, 1], [3, 5, 1]],
            }
        );
        // The pub(crate) stamp surface reads back exactly
        // what was recorded, in order, duplicates kept;
        // rejected calls above appear in none of them.
        assert_eq!(effects.counts(), (1, 1, 2));
        assert_eq!(
            effects.block_ticks(),
            &[([1, 5, 1], STONE, 7)][..]
        );
        assert_eq!(
            effects.fluid_ticks(),
            &[(
                [2, 5, 1],
                horizon_world::fluid::FluidKind::Water,
                3
            )][..]
        );
        assert_eq!(
            effects.postprocessing(),
            &[[3, 5, 1], [3, 5, 1]][..]
        );
        assert!(RecordedFeatureEffects::default().is_empty());
        assert_eq!(
            RecordedFeatureEffects::default().counts(),
            (0, 0, 0)
        );
    }

    #[test]
    fn bounded_region_rejects_overspan_bbox_before_reading_cells() {
        // 65x65 chunks > 4096 cap: InvalidChunks before any
        // chunk allocation or state_at call.
        let registry = registry();
        let reads = std::cell::Cell::new(0usize);
        let err = run_bounded_cell_region(
            &registry,
            &Properties,
            generation(),
            0,
            31,
            ([0, 0, 0], [65 * 16 - 1, 15, 65 * 16 - 1]),
            |_, _, _| {
                reads.set(reads.get() + 1);
                None
            },
            |_| Ok::<(), RegionError>(()),
        );
        assert!(matches!(
            err,
            Err(RegionRunError::Region(RegionError::InvalidChunks))
        ));
        assert_eq!(reads.get(), 0, "no cell read for a doomed bbox");
    }

    #[test]
    fn bounded_region_rejects_inverted_bbox_and_dim_bounds_before_reading_cells() {
        // Existing assemble_bounded_region guard, previously
        // untested on the bounded entry: any inverted bbox
        // axis or inverted dimension bounds is InvalidChunks
        // before state_at is ever called (no chunk built
        // from a doomed window).
        let registry = registry();
        for (dim_min_y, dim_max_y, bbox) in [
            (0, 31, ([15, 0, 0], [0, 15, 15])),
            (0, 31, ([0, 15, 0], [15, 0, 15])),
            (0, 31, ([0, 0, 15], [15, 15, 0])),
            (31, 0, ([0, 0, 0], [15, 15, 15])),
        ] {
            let reads = std::cell::Cell::new(0usize);
            let err = run_bounded_cell_region(
                &registry,
                &Properties,
                generation(),
                dim_min_y,
                dim_max_y,
                bbox,
                |_, _, _| {
                    reads.set(reads.get() + 1);
                    None
                },
                |_| Ok::<(), RegionError>(()),
            );
            assert!(matches!(
                err,
                Err(RegionRunError::Region(RegionError::InvalidChunks))
            ));
            assert_eq!(reads.get(), 0, "no cell read for inverted {bbox:?}");
        }
    }

    #[test]
    fn bounded_region_closure_error_aborts_with_no_partial_output() {
        // A body that writes then errors: the entry returns
        // the error verbatim, so no writes/effects tuple is
        // handed back for the caller to stamp partially.
        let registry = registry();
        let err = run_bounded_cell_region(
            &registry,
            &Properties,
            generation(),
            0,
            31,
            ([0, 0, 0], [15, 15, 15]),
            |_, _, _| None,
            |world| {
                world.set_block([1, 5, 1], STONE, 3)?;
                world
                    .mark_postprocessing([1, 5, 1])
                    .map_err(|_| RegionError::InvalidChunks)?;
                Err::<(), RegionError>(RegionError::InvalidChunks)
            },
        );
        assert!(matches!(
            err,
            Err(RegionRunError::Region(RegionError::InvalidChunks))
        ));
    }

    #[test]
    fn bounded_region_rejects_invalid_volume_before_reading_cells() {
        // The bounded window gates on the same
        // valid_bridge_volume authority as import: an
        // oversized height and a bbox edge at i32::MAX are
        // Bridge(InvalidVolume) with zero cell reads — not a
        // leaked Terrain(Heightmap(..)), and not an overflow
        // computing win_min + height.
        let registry = registry();
        for bbox in [
            ([0, 0, 0], [15, 8191, 15]),
            ([0, i32::MAX, 0], [15, i32::MAX, 15]),
            ([0, 100_000, 0], [15, 100_015, 15]),
        ] {
            let reads = std::cell::Cell::new(0usize);
            let err = run_bounded_cell_region(
                &registry,
                &Properties,
                generation(),
                0,
                31,
                bbox,
                |_, _, _| {
                    reads.set(reads.get() + 1);
                    None
                },
                |_| Ok::<(), RegionError>(()),
            );
            assert!(
                matches!(
                    err,
                    Err(RegionRunError::Bridge(
                        BridgeError::InvalidVolume { .. }
                    ))
                ),
                "bbox {bbox:?} must be InvalidVolume"
            );
            assert_eq!(reads.get(), 0, "no cell read for {bbox:?}");
        }
    }

    #[test]
    fn bounded_region_negative_multi_chunk_bbox_reads_each_cell_once() {
        // Uncovered edge: every other bounded test uses a
        // single non-negative chunk, but production bboxes
        // cross chunk borders at negative x/z and spill
        // below the dimension floor (ore origin-16 at
        // min_y). The chunk partition must read each bbox
        // cell exactly once, resident reads must see the
        // filled corner cells, and writes at negative /
        // below-floor positions must record verbatim for
        // the caller to gate.
        let registry = registry();
        let bbox = ([-17, -9, -1], [0, 7, 16]);
        let reads = std::cell::RefCell::new(Vec::new());
        let ((), writes, effects) = run_bounded_cell_region(
            &registry,
            &Properties,
            generation(),
            0,
            31,
            bbox,
            |x, y, z| {
                reads.borrow_mut().push([x, y, z]);
                ([x, y, z] == [-17, -9, -1] || [x, y, z] == [0, 7, 16])
                    .then_some(STONE)
            },
            |world| {
                assert_eq!(world.block([-17, -9, -1])?, STONE);
                assert_eq!(world.block([0, 7, 16])?, STONE);
                assert_eq!(world.block([-16, 0, 0])?, AIR);
                world
                    .set_section_block([-17, -9, -1], STONE)
                    .map_err(|_| RegionError::InvalidChunks)?;
                world.set_block([0, 7, 16], STONE, 3)?;
                Ok::<(), RegionError>(())
            },
        )
        .unwrap();
        assert!(effects.is_empty());
        assert_eq!(
            writes,
            vec![([-17, -9, -1], STONE), ([0, 7, 16], STONE)]
        );
        let mut got = reads.into_inner();
        got.sort_unstable();
        let mut want = Vec::new();
        for x in bbox.0[0]..=bbox.1[0] {
            for y in bbox.0[1]..=bbox.1[1] {
                for z in bbox.0[2]..=bbox.1[2] {
                    want.push([x, y, z]);
                }
            }
        }
        want.sort_unstable();
        assert_eq!(got, want, "each bbox cell read exactly once");
    }
}
