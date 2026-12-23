//! Resident pre-light chunks shared by modifier queries and feature mutations.
//! The caller supplies world write policy/effects; storage alone cannot implement
//! neighbor updates, block entities, POIs or lighting.
//!
//! Authority: `TerrainFeatureAccess` is the sole feature-world output owner in
//! this module (the only `FeatureWorld` impl; every block write and
//! tick/postprocessing effect it exposes is gated by its write zone /
//! upgrade height and, for `set_block`, the caller's
//! write closure). `TerrainRegion` is storage plus a query/tick delegate only:
//! it is NOT a feature-world authority and must not be handed to feature or
//! placement bodies as one. QUEUED (integrator, shared callers): two parallel
//! feature-write authorities still run live outside `TerrainFeatureAccess` —
//! the name-based `HorizonVegWorld` in `src/features.rs` (vegetation
//! placement) and `generator_decoration::World`, whose own `FeatureWorld`
//! impl writes through `TerrainRegion::set_block_worldgen` directly (with its
//! block-entity/postprocessing/full-chunk effects) instead of this access.
//! Deleting either needs shared-caller migration onto
//! `TerrainFeatureAccess`, so neither is removed here and this module alone
//! does not make feature output single-owner end to end. Live production
//! callers of this module today: `generator_decoration` builds the resident
//! `TerrainRegion` for decoration, and the root crate's `live48` wrapper /
//! `src/features.rs` cell features run bodies over `TerrainFeatureAccess`.
use super::{
    anchor::WorldGenerationContext,
    biome_chunk::{BiomeRegion, BiomeRegionError},
    bulk_section::BulkSectionCache,
    feature::FeatureWorld,
    placement::{LayerBlock, PlacementContext, PlacementQueryError},
    terrain::{TerrainBlockStates, TerrainChunk, TerrainError},
};
use crate::{
    fluid::FluidKind,
    heightmap::{HeightmapState, HeightmapType},
    registry::BlockStateId,
    tick_data::TickKind,
};
use horizon_core::{
    position::BlockPos,
    ticks::{
        ProtoChunkTicks, ScheduledTick, TickPriority, TickTypeId, WorldGenTickAccess,
        WorldGenTickContainers,
    },
};
use std::{collections::HashMap, sync::Arc};

struct RegionBlockQueries {
    fluids: super::fluid_predicate::FluidPredicateBindings,
    tags: Arc<super::block_feature::BoundTags>,
}

/// Bedrock tag-query spellings (`swords`, `:swords`, `#swords`,
/// `#minecraft:swords`) for the canonical stored key. Exact stored keys
/// win at lookup; foreign namespaces are never rewritten to vanilla.
fn canonical_tag_query(tag: &str) -> std::borrow::Cow<'_, str> {
    let tag = tag.strip_prefix('#').unwrap_or(tag);
    if let Some(bare) = tag.strip_prefix(':') {
        if !bare.is_empty() && !bare.contains(':') {
            return format!("minecraft:{bare}").into();
        }
    } else if !tag.is_empty() && !tag.contains(':') {
        return format!("minecraft:{tag}").into();
    }
    tag.into()
}

/// The tick identity of the block owning `state`: its registry block
/// index (the ordinal of its contiguous name run in the state table,
/// exactly how `level::states::StateTable` assigns `BlockId`), NOT the
/// runtime id of any of its states. Live block ticks dedupe and fire
/// by that block index, so storing a default-state runtime id here
/// would schedule a tick no live block ever matches. `None` for a
/// state outside the registry or a block index past `BlockId`'s `u16`
/// range (a registry the live level would refuse), so callers error
/// instead of storing a fabricated identity. The scan is O(state id);
/// `schedule_block_tick` caches it per recent state.
fn block_tick_type(
    registry: &crate::registry::BlockRegistry,
    state: BlockStateId,
) -> Option<TickTypeId> {
    registry.state(state)?;
    let mut block_index = 0u32;
    let mut previous: Option<&str> = None;
    for id in 0..=state.0 {
        let name = registry.state(BlockStateId(id))?.name.as_str();
        if previous.is_some_and(|previous| previous != name) {
            block_index += 1;
        }
        previous = Some(name);
    }
    (block_index <= u32::from(u16::MAX)).then_some(TickTypeId(block_index))
}

/// Recent-state tick identities kept by `schedule_block_tick`, oldest
/// first. Bounded so the linear lookup stays trivial; a miss costs the
/// O(state id) registry scan in `block_tick_type`, so eviction must not
/// discard the whole cache: with more distinct blocks than the bound
/// scheduling in rotation, clear-on-full made every call miss and
/// rescan. Evict only the least recently used entry instead, and
/// promote hits so a hot block is never the one evicted.
const TICK_TYPE_CACHE: usize = 16;

fn cached_tick_type(
    cache: &mut Vec<(BlockStateId, TickTypeId)>,
    state: BlockStateId,
) -> Option<TickTypeId> {
    let position = cache.iter().position(|(known, _)| *known == state)?;
    let entry = cache.remove(position);
    cache.push(entry);
    Some(entry.1)
}

fn remember_tick_type(
    cache: &mut Vec<(BlockStateId, TickTypeId)>,
    state: BlockStateId,
    tick_type: TickTypeId,
) {
    if cached_tick_type(cache, state).is_some() {
        return;
    }
    if cache.len() >= TICK_TYPE_CACHE {
        cache.remove(0);
    }
    cache.push((state, tick_type));
}

/// Single Bedrock layer classification: bare and `minecraft:` spellings
/// of water/lava/bedrock classify alike; foreign namespaces do not.
fn bedrock_layer_block(name: &str, is_air: bool) -> LayerBlock {
    let bare = name.strip_prefix("minecraft:").unwrap_or(name);
    if is_air || (!bare.contains(':') && matches!(bare, "water" | "lava")) {
        LayerBlock::Empty
    } else if bare == "bedrock" {
        LayerBlock::Bedrock
    } else {
        LayerBlock::Ground
    }
}

#[derive(Debug)]
pub enum RegionError {
    InvalidChunks,
    InvalidBindings,
    InvalidTickState(BlockStateId),
    MissingChunk([i32; 2]),
    Terrain(TerrainError),
    Biome(BiomeRegionError),
    BiomesNotGenerated([i32; 2]),
}
impl std::fmt::Display for RegionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for RegionError {}
impl From<TerrainError> for RegionError {
    fn from(error: TerrainError) -> Self {
        Self::Terrain(error)
    }
}
impl From<RegionError> for PlacementQueryError {
    fn from(error: RegionError) -> Self {
        Self::Failed(error.to_string())
    }
}
pub struct TerrainRegion<'r, B: TerrainBlockStates> {
    /// Ordered by X then Z.
    chunks: Vec<TerrainChunk<'r, B>>,
    /// Each chunk's index in `chunks`: every block access looks one up.
    index: ChunkIndex,
    min_y: i32,
    height: i32,
    /// Bounds reported to placement/feature bodies. Defaults to the
    /// resident chunk window; a bounded window that section-aligns
    /// around a feature bbox (and so extends past the dimension, for
    /// shell spill above the roof / below the floor) reports the
    /// dimension's own bounds instead, so origin clamping and the
    /// descent floor keep vanilla semantics.
    bounds: (i32, i32),
    generation: WorldGenerationContext,
    sea_level: i32,
    game_time: i64,
    next_tick_order: i64,
    block_queries: Option<RegionBlockQueries>,
    world_seed: Option<i64>,
    /// `schedule_block_tick`'s recent states and their blocks' tick
    /// identities (registry block indices; see `block_tick_type`).
    tick_types: Vec<(BlockStateId, TickTypeId)>,
}
/// Where each chunk of a region sits in its list: a grid over the chunks'
/// bounding box while it is small (the usual square of neighbours), else a
/// map (chunks spread far apart).
enum ChunkIndex {
    Grid {
        origin: (i32, i32),
        columns: i64,
        rows: i64,
        /// Row by row from `origin`; `u32::MAX` where no chunk is.
        cells: Vec<u32>,
    },
    Sparse(HashMap<(i32, i32), u32>),
}
impl ChunkIndex {
    /// The largest grid, in chunk columns.
    const GRID_CELLS: i64 = 1 << 20;
    /// `None` when two chunks share a position.
    fn new(positions: &[(i32, i32)]) -> Option<Self> {
        let x0 = positions.iter().map(|p| p.0).min()?;
        let z0 = positions.iter().map(|p| p.1).min()?;
        let columns = i64::from(positions.iter().map(|p| p.0).max()?) - i64::from(x0) + 1;
        let rows = i64::from(positions.iter().map(|p| p.1).max()?) - i64::from(z0) + 1;
        // Chunk coordinates span the full i32 range, so the bounding-box
        // volume can overflow i64; an unchecked product could wrap under
        // GRID_CELLS and size the grid far below the cell indices below.
        let grid_cells = columns
            .checked_mul(rows)
            .filter(|&cells| cells <= Self::GRID_CELLS);
        let Some(grid_cells) = grid_cells else {
            let mut map = HashMap::with_capacity(positions.len());
            for (i, &p) in positions.iter().enumerate() {
                if map.insert(p, i as u32).is_some() {
                    return None;
                }
            }
            return Some(Self::Sparse(map));
        };
        let mut cells = vec![u32::MAX; grid_cells as usize];
        for (i, &(x, z)) in positions.iter().enumerate() {
            let cell = (i64::from(z) - i64::from(z0)) * columns + (i64::from(x) - i64::from(x0));
            let cell = &mut cells[cell as usize];
            if *cell != u32::MAX {
                return None;
            }
            *cell = i as u32;
        }
        Some(Self::Grid {
            origin: (x0, z0),
            columns,
            rows,
            cells,
        })
    }
    #[inline]
    fn get(&self, x: i32, z: i32) -> Option<usize> {
        match self {
            Self::Grid {
                origin,
                columns,
                rows,
                cells,
            } => {
                let (dx, dz) = (
                    i64::from(x) - i64::from(origin.0),
                    i64::from(z) - i64::from(origin.1),
                );
                if !(0..*columns).contains(&dx) || !(0..*rows).contains(&dz) {
                    return None;
                }
                match cells[(dz * columns + dx) as usize] {
                    u32::MAX => None,
                    i => Some(i as usize),
                }
            }
            Self::Sparse(map) => map.get(&(x, z)).map(|&i| i as usize),
        }
    }
}
impl<'r, B: TerrainBlockStates> TerrainRegion<'r, B> {
    pub fn new(
        chunks: Vec<TerrainChunk<'r, B>>,
        generator: WorldGenerationContext,
    ) -> Result<Self, RegionError> {
        if chunks.is_empty() || chunks.len() > 4096 {
            return Err(RegionError::InvalidChunks);
        }
        let first = &chunks[0];
        let (min_y, height, registry) = (first.min_y(), first.height(), first.registry());
        if chunks.iter().any(|c| {
            c.min_y() != min_y || c.height() != height || !std::ptr::eq(c.registry(), registry)
        }) {
            return Err(RegionError::InvalidChunks);
        }
        let mut chunks = chunks;
        chunks.sort_by_key(|c| (c.position().x, c.position().z));
        let positions: Vec<(i32, i32)> = chunks
            .iter()
            .map(|c| (c.position().x, c.position().z))
            .collect();
        let index = ChunkIndex::new(&positions).ok_or(RegionError::InvalidChunks)?;
        // Reject an empty or overflowing vertical volume instead of
        // reporting wrapped/inverted bounds to placement bodies.
        let max_y = (height > 0)
            .then(|| min_y.checked_add(height - 1))
            .flatten()
            .ok_or(RegionError::InvalidChunks)?;
        Ok(Self {
            chunks,
            index,
            sea_level: generator.sea_level,
            game_time: 0,
            next_tick_order: 0,
            block_queries: None,
            world_seed: None,
            tick_types: Vec::new(),
            min_y,
            height,
            bounds: (min_y, max_y),
            generation: WorldGenerationContext::with_generator(
                min_y,
                height,
                generator.min_y,
                generator.height,
                generator.sea_level,
            ),
        })
    }
    /// Report `min_y..=max_y` as the world bounds to placement and
    /// feature bodies, instead of the resident chunk window. Storage
    /// still covers exactly the resident chunks; only the reported
    /// bounds (origin clamping, descent floor) change. An inverted
    /// (`min_y > max_y`) range is rejected, keeping the resident bounds.
    pub fn with_bounds(mut self, min_y: i32, max_y: i32) -> Self {
        if min_y <= max_y {
            self.bounds = (min_y, max_y);
        }
        self
    }
    /// Bind an immutable snapshot of fluid states and resolved block/fluid tags.
    /// Tables are shared with configured features; registry identities must match.
    pub fn with_block_bindings(
        mut self,
        bindings: &super::block_feature::FeatureBlockBindings<'r>,
    ) -> Result<Self, RegionError> {
        if !std::ptr::eq(self.chunks[0].registry(), bindings.registry()) {
            return Err(RegionError::InvalidBindings);
        }
        self.block_queries = Some(RegionBlockQueries {
            fluids: bindings.fluids.clone(),
            tags: bindings.tags.clone(),
        });
        Ok(self)
    }
    /// Supply the world seed (WorldGenLevel.getSeed) for seed-derived features.
    pub fn with_world_seed(mut self, seed: i64) -> Self {
        self.world_seed = Some(seed);
        self
    }
    /// Supply the owning world's current time and region-local next tick order.
    pub fn with_tick_clock(mut self, game_time: i64, next_tick_order: i64) -> Self {
        self.game_time = game_time;
        self.next_tick_order = next_tick_order;
        self
    }
    pub fn tick_clock(&self) -> (i64, i64) {
        (self.game_time, self.next_tick_order)
    }
    /// Raw tick identities are registry block indices (`BlockId`, the
    /// identity live block ticks compare against) for block ticks and
    /// `FluidKind` discriminants for fluid ticks, in separate namespaces.
    /// A default *state* runtime id is a different namespace and must
    /// never be stored as a block tick identity.
    pub fn schedule_tick(
        &mut self,
        kind: TickKind,
        tick: ScheduledTick,
    ) -> Result<bool, RegionError> {
        WorldGenTickAccess::new(RegionTickContainers { region: self, kind }).schedule(tick)
    }
    fn request_tick(
        &mut self,
        kind: TickKind,
        position: [i32; 3],
        tick_type: TickTypeId,
        delay: i32,
    ) -> Result<(), RegionError> {
        let tick = ScheduledTick {
            kind: tick_type,
            pos: BlockPos::new(position[0], position[1], position[2]),
            trigger_tick: self.game_time.wrapping_add(i64::from(delay)),
            priority: TickPriority::Normal,
            sub_tick_order: self.next_tick_order,
        };
        // Consume the sub-tick order only once the tick is stored: a
        // failed schedule (e.g. a non-resident chunk inside the write
        // zone) stores nothing, and neither does a duplicate the tick
        // container dedupes (`schedule` reports `false`), so neither
        // may leave a gap in the order sequence handed to later ticks.
        if self.schedule_tick(kind, tick)? {
            self.next_tick_order = self.next_tick_order.wrapping_add(1);
        }
        Ok(())
    }
    /// Release the resident chunks, ordered by X then Z; match them by position.
    pub fn into_chunks(self) -> Vec<TerrainChunk<'r, B>> {
        self.chunks
    }
    pub fn chunks(&self) -> impl Iterator<Item = &TerrainChunk<'r, B>> {
        self.chunks.iter()
    }
    #[inline]
    fn index(&self, x: i32, z: i32) -> Option<usize> {
        self.index.get(x, z)
    }
    #[inline]
    pub fn chunk(&self, x: i32, z: i32) -> Result<&TerrainChunk<'r, B>, RegionError> {
        match self.index(x, z) {
            Some(i) => Ok(&self.chunks[i]),
            None => Err(RegionError::MissingChunk([x, z])),
        }
    }
    pub fn chunk_mut(&mut self, x: i32, z: i32) -> Result<&mut TerrainChunk<'r, B>, RegionError> {
        match self.index(x, z) {
            Some(i) => Ok(&mut self.chunks[i]),
            None => Err(RegionError::MissingChunk([x, z])),
        }
    }
    #[inline]
    pub fn block(&self, [x, y, z]: [i32; 3]) -> Result<BlockStateId, RegionError> {
        Ok(self.chunk(x >> 4, z >> 4)?.block(x, y, z))
    }
    /// `FeatureWorld::scan_column` within one chunk's column.
    pub fn scan_column(
        &self,
        [x, y, z]: [i32; 3],
        step: i32,
        limit: i32,
        keep: impl FnMut(BlockStateId) -> bool,
    ) -> Result<i32, RegionError> {
        Ok(self
            .chunk(x >> 4, z >> 4)?
            .scan_column([x, y, z], step, limit, keep))
    }
    /// Level-style biome lookup checks the selected chunk's generation status
    /// before reading its palette. Raw biome storage remains independently
    /// accessible for generation itself. Retained upgrade status permits reading
    /// old biomes before the new generation reaches the biome stage.
    pub fn biome_at<'b, T: Clone>(
        &self,
        biomes: &'b BiomeRegion<T>,
        position: BlockPos,
    ) -> Result<&'b T, RegionError> {
        self.noise_biome(biomes, biomes.quart_at_block(position))
    }
    pub fn noise_biome<'b, T: Clone>(
        &self,
        biomes: &'b BiomeRegion<T>,
        quart: [i32; 3],
    ) -> Result<&'b T, RegionError> {
        let chunk = self.chunk(quart[0] >> 2, quart[2] >> 2)?;
        if chunk.highest_generated_status() < crate::chunk_status::ChunkStatus::Biomes {
            return Err(RegionError::BiomesNotGenerated([
                quart[0] >> 2,
                quart[2] >> 2,
            ]));
        }
        biomes.noise_biome(quart).map_err(RegionError::Biome)
    }
    /// Storage mutation only. World code must apply its write permissions,
    /// block-entity/POI effects and postprocessing around this operation.
    pub fn set_block_worldgen(
        &mut self,
        [x, y, z]: [i32; 3],
        state: BlockStateId,
    ) -> Result<BlockStateId, RegionError> {
        Ok(self
            .chunk_mut(x >> 4, z >> 4)?
            .set_block_worldgen(x, y, z, state)?)
    }
}
struct RegionTickContainers<'a, 'r, B: TerrainBlockStates> {
    region: &'a mut TerrainRegion<'r, B>,
    kind: TickKind,
}
impl<B: TerrainBlockStates> WorldGenTickContainers for RegionTickContainers<'_, '_, B> {
    type Container = ProtoChunkTicks;
    type Error = RegionError;
    fn container_at(&mut self, p: BlockPos) -> Result<&mut ProtoChunkTicks, RegionError> {
        let chunk = self.region.chunk_mut(p.x >> 4, p.z >> 4)?;
        Ok(match self.kind {
            TickKind::Block => chunk.block_ticks_mut(),
            TickKind::Fluid => chunk.fluid_ticks_mut(),
        })
    }
}
/// Query/tick delegate for `TerrainFeatureAccess` and decoration wrappers.
/// Non-authoritative: no `FeatureWorld`, no block-write method, and the
/// trait's write hooks (`set_section_block`/`set_chunk_block`) keep their
/// `Unavailable` defaults here, so this impl cannot stamp feature output.
/// Feature bodies must go through `TerrainFeatureAccess`, the sole owner.
impl<B: TerrainBlockStates> PlacementContext for TerrainRegion<'_, B> {
    fn block_registry(&self) -> Option<&crate::registry::BlockRegistry> {
        self.chunks.first().map(|chunk| chunk.registry())
    }
    fn fluid_state(
        &mut self,
        position: [i32; 3],
    ) -> Result<crate::fluid::FluidState, PlacementQueryError> {
        let queries = self
            .block_queries
            .as_ref()
            .ok_or(PlacementQueryError::Unavailable)?;
        let state = self.block(position)?;
        queries
            .fluids
            .state(state)
            .ok_or_else(|| PlacementQueryError::Failed("fluid state outside bound registry".into()))
    }
    fn water_at(&mut self, position: [i32; 3]) -> Result<bool, PlacementQueryError> {
        let queries = self
            .block_queries
            .as_ref()
            .ok_or(PlacementQueryError::Unavailable)?;
        Ok(queries
            .fluids
            .state_matches_tag(self.block(position)?, "minecraft:water"))
    }
    fn block_matches_tag(
        &mut self,
        position: [i32; 3],
        tag: &str,
    ) -> Result<bool, PlacementQueryError> {
        let queries = self
            .block_queries
            .as_ref()
            .ok_or(PlacementQueryError::Unavailable)?;
        let state = self.block(position)?;
        // Exact stored key first, then the Bedrock canonical spelling.
        let states = queries
            .tags
            .get(tag)
            .or_else(|| queries.tags.get(canonical_tag_query(tag).as_ref()));
        Ok(states.is_some_and(|states| states.contains(&state)))
    }

    fn schedule_block_tick(
        &mut self,
        position: [i32; 3],
        block: BlockStateId,
        delay: i32,
    ) -> Result<(), PlacementQueryError> {
        let tick_type = match cached_tick_type(&mut self.tick_types, block) {
            Some(tick_type) => tick_type,
            None => {
                // One tick identity per block, separate from fluids:
                // the registry block index, not a state runtime id.
                // Registry construction already guarantees every named
                // block a default, so state existence is the real gate.
                let tick_type = block_tick_type(self.chunks[0].registry(), block)
                    .ok_or(RegionError::InvalidTickState(block))?;
                remember_tick_type(&mut self.tick_types, block, tick_type);
                tick_type
            }
        };
        self.request_tick(TickKind::Block, position, tick_type, delay)
            .map_err(Into::into)
    }
    fn schedule_fluid_tick(
        &mut self,
        position: [i32; 3],
        fluid: FluidKind,
        delay: i32,
    ) -> Result<(), PlacementQueryError> {
        self.request_tick(
            TickKind::Fluid,
            position,
            TickTypeId(fluid.tick_id()),
            delay,
        )
        .map_err(Into::into)
    }

    fn sea_level(&mut self) -> Result<i32, PlacementQueryError> {
        Ok(self.sea_level)
    }
    fn world_seed(&mut self) -> Result<i64, PlacementQueryError> {
        self.world_seed.ok_or(PlacementQueryError::Unavailable)
    }

    fn mark_postprocessing(&mut self, [x, y, z]: [i32; 3]) -> Result<(), PlacementQueryError> {
        self.chunk_mut(x >> 4, z >> 4)?.mark_postprocessing(x, y, z);
        Ok(())
    }
    fn generation(&self) -> WorldGenerationContext {
        self.generation
    }
    fn block_state(&mut self, position: [i32; 3]) -> Result<BlockStateId, PlacementQueryError> {
        self.block(position).map_err(Into::into)
    }
    fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
        Ok(self.bounds.0)
    }
    fn max_y(&mut self) -> Result<i32, PlacementQueryError> {
        Ok(self.bounds.1)
    }
    fn height(&mut self, kind: HeightmapType, x: i32, z: i32) -> Result<i32, PlacementQueryError> {
        let chunk = self.chunk_mut(x >> 4, z >> 4)?;
        if chunk.heightmap(kind).is_none() {
            chunk.prime_heightmaps(&[kind]).map_err(RegionError::from)?;
        }
        chunk
            .heightmap(kind)
            .ok_or_else(|| {
                PlacementQueryError::Failed("heightmap unavailable after priming".into())
            })?
            .first_available(x & 15, z & 15)
            .map_err(|e| RegionError::from(TerrainError::from(e)).into())
    }
    fn layer_block(&mut self, position: [i32; 3]) -> Result<LayerBlock, PlacementQueryError> {
        let chunk = self.chunk(position[0] >> 4, position[2] >> 4)?;
        let state = chunk.block(position[0], position[1], position[2]);
        let name = &chunk
            .registry()
            .state(state)
            .ok_or_else(|| {
                PlacementQueryError::Failed(format!("unregistered chunk state {}", state.0))
            })?
            .name;
        Ok(bedrock_layer_block(
            name,
            chunk.block_properties(state).is_air(),
        ))
    }
}
/// Gives feature algorithms and placement queries one region. All update flags
/// reach the supplied write function, which owns world mutation policy/effects.
pub struct TerrainFeatureAccess<'a, 'r, B: TerrainBlockStates, F> {
    region: &'a mut TerrainRegion<'r, B>,
    /// Resident bulk-section reads/writes delegate to `bulk_section`, the
    /// single owner; this access only applies its write gates around them.
    bulk: BulkSectionCache,
    write: F,
    write_zone: Option<super::write_zone::GenerationWriteZone>,
    upgrade_height: UpgradeHeightPolicy,
}
enum UpgradeHeightPolicy {
    Unrestricted,
    Fixed(super::write_zone::UpgradeWriteHeight),
    Center(horizon_core::position::ChunkPos),
}
impl<'a, 'r, B: TerrainBlockStates, F> TerrainFeatureAccess<'a, 'r, B, F> {
    pub fn new(region: &'a mut TerrainRegion<'r, B>, write: F) -> Self {
        Self {
            region,
            bulk: BulkSectionCache::new(),
            write,
            write_zone: None,
            upgrade_height: UpgradeHeightPolicy::Unrestricted,
        }
    }
    /// Apply the horizontal write radius before invoking mutation policy/effects.
    pub fn with_write_zone(mut self, zone: super::write_zone::GenerationWriteZone) -> Self {
        self.write_zone = Some(zone);
        self
    }
    /// Use an explicit height interval. For live generation lifecycle state,
    /// prefer `with_upgrade_center`, which observes changes made by callbacks.
    pub fn with_upgrade_height(mut self, height: super::write_zone::UpgradeWriteHeight) -> Self {
        self.upgrade_height = UpgradeHeightPolicy::Fixed(height);
        self
    }
    /// Read the resident center chunk's upgrade state before each write. The
    /// target chunk's upgrade state does not select the region's write height.
    /// Horizontal write radius is configured independently with `with_write_zone`.
    pub fn with_upgrade_center(
        mut self,
        center: horizon_core::position::ChunkPos,
    ) -> Result<Self, RegionError> {
        self.region.chunk(center.x, center.z)?;
        self.upgrade_height = UpgradeHeightPolicy::Center(center);
        Ok(self)
    }
}
impl<'r, B: TerrainBlockStates, F> TerrainFeatureAccess<'_, 'r, B, F>
where
    F: FnMut(&mut TerrainRegion<'r, B>, [i32; 3], BlockStateId, i32) -> Result<bool, RegionError>,
{
    fn write_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
        flags: i32,
    ) -> Result<bool, RegionError> {
        if !self.can_write(position)? {
            return Ok(false);
        }
        (self.write)(self.region, position, state, flags)
    }
}
impl<'r, B: TerrainBlockStates, F> TerrainFeatureAccess<'_, 'r, B, F> {
    /// WorldGenRegion.ensureCanWrite without its diagnostic logging.
    fn can_write(&mut self, position: [i32; 3]) -> Result<bool, RegionError> {
        if self.write_zone.is_some_and(|zone| {
            !zone.contains_block(BlockPos::new(position[0], position[1], position[2]))
        }) {
            return Ok(false);
        }
        let height = match self.upgrade_height {
            UpgradeHeightPolicy::Unrestricted => None,
            UpgradeHeightPolicy::Fixed(height) => Some(height),
            UpgradeHeightPolicy::Center(center) => {
                let chunk = self.region.chunk(center.x, center.z)?;
                chunk.is_upgrading().then(|| {
                    let (min_y, height) = chunk.height_for_generation();
                    super::write_zone::UpgradeWriteHeight::new(min_y, height)
                })
            }
        };
        Ok(height.is_none_or(|height| height.contains(position[1])))
    }
}
impl<'r, B: TerrainBlockStates, F> PlacementContext for TerrainFeatureAccess<'_, 'r, B, F>
where
    F: FnMut(&mut TerrainRegion<'r, B>, [i32; 3], BlockStateId, i32) -> Result<bool, RegionError>,
{
    fn block_registry(&self) -> Option<&crate::registry::BlockRegistry> {
        self.region.block_registry()
    }
    fn destroy_block_without_entity(
        &mut self,
        position: [i32; 3],
        _drop_resources: bool,
    ) -> Result<bool, PlacementQueryError> {
        // WorldGenRegion destruction is an air replacement through its write
        // policy. It does not evaluate drops, unlike live-level destruction.
        // Gate first, like `set_block`/`set_section_block`: a destroy spilling
        // outside the write zone / upgrade height is refused (`false`), even
        // when its chunk is not resident, instead of aborting the feature
        // body with `MissingChunk` for a write that would never happen.
        if !self.can_write(position)? {
            return Ok(false);
        }
        let chunk = self.region.chunk(position[0] >> 4, position[2] >> 4)?;
        let state = chunk.block(position[0], position[1], position[2]);
        if chunk.block_properties(state).is_air() {
            return Ok(false);
        }
        let air = chunk.registry().default_state("minecraft:air").ok_or_else(|| {
            PlacementQueryError::Failed("registry has no minecraft:air state".into())
        })?;
        self.write_block(position, air, 3).map_err(Into::into)
    }

    fn fluid_state(
        &mut self,
        position: [i32; 3],
    ) -> Result<crate::fluid::FluidState, PlacementQueryError> {
        self.region.fluid_state(position)
    }
    fn ensure_can_write(&mut self, position: [i32; 3]) -> Result<bool, PlacementQueryError> {
        self.can_write(position).map_err(Into::into)
    }
    fn section_block(
        &mut self,
        position: [i32; 3],
    ) -> Result<Option<BlockStateId>, PlacementQueryError> {
        // BulkSectionAccess read, owned by `bulk_section`: None outside the
        // section range, cave/void air retained inside it.
        self.bulk
            .section_block(self.region, position)
            .map_err(Into::into)
    }
    fn set_section_block(
        &mut self,
        [x, y, z]: [i32; 3],
        state: BlockStateId,
    ) -> Result<(), PlacementQueryError> {
        // Same write gate as `FeatureWorld::set_block`: a raw section write
        // must not bypass the write zone / upgrade height (parallel output
        // authority). Outside the gate it is dropped, like a refused
        // `set_block`, instead of stamping storage directly.
        if !self.can_write([x, y, z])? {
            return Ok(());
        }
        self.bulk.set_block(self.region, [x, y, z], state)?;
        Ok(())
    }
    /// ProtoChunk.setBlockState: the section and the stage's heightmaps.
    fn set_chunk_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
    ) -> Result<(), PlacementQueryError> {
        // Gated like `set_section_block`/`set_block`; see above.
        if !self.can_write(position)? {
            return Ok(());
        }
        self.region.set_block_worldgen(position, state)?;
        Ok(())
    }
    fn water_at(&mut self, position: [i32; 3]) -> Result<bool, PlacementQueryError> {
        self.region.water_at(position)
    }
    fn block_matches_tag(
        &mut self,
        position: [i32; 3],
        tag: &str,
    ) -> Result<bool, PlacementQueryError> {
        self.region.block_matches_tag(position, tag)
    }

    fn schedule_block_tick(
        &mut self,
        position: [i32; 3],
        block: BlockStateId,
        delay: i32,
    ) -> Result<(), PlacementQueryError> {
        // WorldGenRegion.scheduleBlockTick drops requests outside
        // `ensureCanWrite`, like `set_block`: a tick spilling into a
        // resident neighbour outside the write zone / upgrade height
        // must not be stored there (nor consume a sub-tick order), and
        // one aimed at a non-resident chunk outside the gate is dropped
        // instead of aborting the feature body with `MissingChunk`.
        if !self.can_write(position)? {
            return Ok(());
        }
        self.region.schedule_block_tick(position, block, delay)
    }
    fn schedule_fluid_tick(
        &mut self,
        position: [i32; 3],
        fluid: FluidKind,
        delay: i32,
    ) -> Result<(), PlacementQueryError> {
        // Gated like `schedule_block_tick`; see above.
        if !self.can_write(position)? {
            return Ok(());
        }
        self.region.schedule_fluid_tick(position, fluid, delay)
    }

    fn sea_level(&mut self) -> Result<i32, PlacementQueryError> {
        self.region.sea_level()
    }
    fn world_seed(&mut self) -> Result<i64, PlacementQueryError> {
        self.region.world_seed()
    }

    fn mark_postprocessing(&mut self, position: [i32; 3]) -> Result<(), PlacementQueryError> {
        // WorldGenRegion.markPosForPostprocessing is gated the same
        // way; see `schedule_block_tick`.
        if !self.can_write(position)? {
            return Ok(());
        }
        self.region.mark_postprocessing(position)
    }
    fn generation(&self) -> WorldGenerationContext {
        self.region.generation()
    }
    fn block_state(&mut self, position: [i32; 3]) -> Result<BlockStateId, PlacementQueryError> {
        self.region.block_state(position)
    }
    fn min_y(&mut self) -> Result<i32, PlacementQueryError> {
        self.region.min_y()
    }
    fn max_y(&mut self) -> Result<i32, PlacementQueryError> {
        self.region.max_y()
    }
    fn height(&mut self, kind: HeightmapType, x: i32, z: i32) -> Result<i32, PlacementQueryError> {
        self.region.height(kind, x, z)
    }
    fn layer_block(&mut self, position: [i32; 3]) -> Result<LayerBlock, PlacementQueryError> {
        self.region.layer_block(position)
    }
}
impl<'r, B: TerrainBlockStates, F> FeatureWorld for TerrainFeatureAccess<'_, 'r, B, F>
where
    F: FnMut(&mut TerrainRegion<'r, B>, [i32; 3], BlockStateId, i32) -> Result<bool, RegionError>,
{
    type Error = RegionError;
    fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, Self::Error> {
        self.region.block(position)
    }
    fn scan_column(
        &mut self,
        position: [i32; 3],
        step: i32,
        limit: i32,
        keep: impl FnMut(BlockStateId) -> bool,
    ) -> Result<i32, Self::Error> {
        self.region.scan_column(position, step, limit, keep)
    }
    fn set_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
        flags: i32,
    ) -> Result<bool, Self::Error> {
        self.write_block(position, state, flags)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        bedrock_layer_block, block_tick_type, cached_tick_type, canonical_tag_query,
        remember_tick_type, LayerBlock, TICK_TYPE_CACHE,
    };
    use crate::registry::{BlockRegistry, BlockStateId};
    use horizon_core::{
        nbt::{Compound, JavaString, Tag},
        ticks::TickTypeId,
    };

    #[test]
    fn bedrock_tag_spellings_canonicalize() {
        for spelling in ["swords", ":swords", "#swords", "#minecraft:swords"] {
            assert_eq!(&*canonical_tag_query(spelling), "minecraft:swords");
        }
        assert_eq!(&*canonical_tag_query("#custom:swords"), "custom:swords");
        assert_eq!(&*canonical_tag_query(""), "");
    }

    #[test]
    fn block_tick_identity_is_block_index_not_state_runtime_id() {
        fn state(name: &str, properties: &[(&str, &str)]) -> Tag {
            let mut map = Compound::new();
            map.insert(JavaString::from("id"), Tag::String(name.into()));
            if !properties.is_empty() {
                let mut props = Compound::new();
                for (key, value) in properties {
                    props.insert(JavaString::from(*key), Tag::String((*value).into()));
                }
                map.insert(JavaString::from("properties"), Tag::Compound(props));
            }
            Tag::Compound(map)
        }
        // air=state 0/block 0, slab states 1..=2/block 1 (default is the
        // top state, runtime id 2), stone=state 3/block 2. Storing the
        // default-state runtime id would give slab 2 and stone 3, which
        // no live block tick (keyed by block index) would ever match.
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    state("minecraft:air", &[]),
                    state("minecraft:oak_slab", &[("type", "bottom")]),
                    state("minecraft:oak_slab", &[("type", "top")]),
                    state("minecraft:stone", &[]),
                ]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:air", Tag::Int(0)),
                    ("minecraft:oak_slab", Tag::Int(2)),
                    ("minecraft:stone", Tag::Int(3)),
                ]),
            ),
        ]))
        .unwrap();
        assert_eq!(block_tick_type(&registry, BlockStateId(0)), Some(TickTypeId(0)));
        assert_eq!(block_tick_type(&registry, BlockStateId(1)), Some(TickTypeId(1)));
        assert_eq!(block_tick_type(&registry, BlockStateId(2)), Some(TickTypeId(1)));
        assert_eq!(block_tick_type(&registry, BlockStateId(3)), Some(TickTypeId(2)));
        assert_eq!(block_tick_type(&registry, BlockStateId(4)), None);
    }

    #[test]
    fn tick_type_cache_evicts_oldest_not_everything() {
        // Regression: clear-on-full dropped every entry when the 17th
        // distinct block arrived, so rotating over >16 blocks rescanned
        // the registry on every schedule. Only the LRU entry may go,
        // and a hit promotes its entry out of eviction range.
        let mut cache = Vec::new();
        for id in 0..TICK_TYPE_CACHE as u32 {
            remember_tick_type(&mut cache, BlockStateId(id), TickTypeId(id));
        }
        assert_eq!(
            cached_tick_type(&mut cache, BlockStateId(0)),
            Some(TickTypeId(0))
        );
        let extra = TICK_TYPE_CACHE as u32;
        remember_tick_type(&mut cache, BlockStateId(extra), TickTypeId(extra));
        assert_eq!(cache.len(), TICK_TYPE_CACHE);
        // Block 1 was least recently used; the promoted block 0 and the
        // untouched block 2 survive (both were lost under clear-on-full).
        assert_eq!(cached_tick_type(&mut cache, BlockStateId(1)), None);
        assert_eq!(
            cached_tick_type(&mut cache, BlockStateId(0)),
            Some(TickTypeId(0))
        );
        assert_eq!(
            cached_tick_type(&mut cache, BlockStateId(2)),
            Some(TickTypeId(2))
        );
        assert_eq!(
            cached_tick_type(&mut cache, BlockStateId(extra)),
            Some(TickTypeId(extra))
        );
        // Re-remembering a known state neither duplicates nor evicts.
        remember_tick_type(&mut cache, BlockStateId(extra), TickTypeId(extra));
        assert_eq!(cache.len(), TICK_TYPE_CACHE);
    }

    #[test]
    fn bedrock_layer_names_classify_bare_and_namespaced() {
        for name in ["water", "minecraft:water", "lava", "minecraft:lava"] {
            assert_eq!(bedrock_layer_block(name, false), LayerBlock::Empty);
        }
        for name in ["bedrock", "minecraft:bedrock"] {
            assert_eq!(bedrock_layer_block(name, false), LayerBlock::Bedrock);
        }
        assert_eq!(
            bedrock_layer_block("custom:bedrock", false),
            LayerBlock::Ground
        );
        assert_eq!(bedrock_layer_block("stone", true), LayerBlock::Empty);
        assert_eq!(bedrock_layer_block("stone", false), LayerBlock::Ground);
    }

    #[test]
    fn destroy_outside_write_zone_is_refused_not_missing_chunk() {
        use super::{RegionError, TerrainFeatureAccess, TerrainRegion};
        use crate::{
            heightmap::HeightmapState,
            worldgen::{
                anchor::WorldGenerationContext,
                placement::PlacementContext,
                terrain::{TerrainBlockStates, TerrainChunk},
                write_zone::GenerationWriteZone,
            },
        };
        use horizon_core::position::ChunkPos;

        #[derive(Clone, Copy)]
        struct State(u32);
        impl HeightmapState for State {
            fn is_air(self) -> bool {
                self.0 == 0
            }
            fn is_air_block(self) -> bool {
                self.0 == 0
            }
            fn has_fluid(self) -> bool {
                false
            }
            fn blocks_motion_in_heightmap(self) -> bool {
                self.0 != 0
            }
            fn blocks_motion_in_heightmap_no_leaves(self) -> bool {
                self.0 != 0
            }
        }
        struct Properties;
        impl TerrainBlockStates for Properties {
            type State = State;
            fn heightmap_state(&self, id: BlockStateId) -> State {
                State(id.0)
            }
        }

        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    Tag::compound([("id", Tag::String("minecraft:air".into()))]),
                    Tag::compound([("id", Tag::String("minecraft:stone".into()))]),
                ]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:air", Tag::Int(0)),
                    ("minecraft:stone", Tag::Int(1)),
                ]),
            ),
        ]))
        .unwrap();
        let chunk = TerrainChunk::new(ChunkPos::new(0, 0), 0, 32, &registry, Properties).unwrap();
        let mut region =
            TerrainRegion::new(vec![chunk], WorldGenerationContext::new(0, 32, 0)).unwrap();
        let mut writes = Vec::new();
        let mut access = TerrainFeatureAccess::new(
            &mut region,
            |_: &mut TerrainRegion<'_, Properties>,
             position: [i32; 3],
             state: BlockStateId,
             flags: i32|
             -> Result<bool, RegionError> {
                writes.push((position, state, flags));
                Ok(true)
            },
        )
        .with_write_zone(GenerationWriteZone::new(ChunkPos::new(0, 0), 0));
        // Chunk (1, 0) is not resident and outside the radius-0 zone:
        // refused like a gated `set_block`, not a `MissingChunk` error.
        assert_eq!(
            access.destroy_block_without_entity([16, 1, 0], true).ok(),
            Some(false)
        );
        // Inside the zone, air still destroys nothing and writes nothing.
        assert_eq!(
            access.destroy_block_without_entity([1, 1, 1], true).ok(),
            Some(false)
        );
        drop(access);
        assert!(writes.is_empty());
    }

    #[test]
    fn tick_and_postprocessing_outside_write_zone_are_dropped() {
        use super::{RegionError, TerrainFeatureAccess, TerrainRegion};
        use crate::{
            fluid::FluidKind,
            heightmap::HeightmapState,
            worldgen::{
                anchor::WorldGenerationContext,
                placement::PlacementContext,
                terrain::{TerrainBlockStates, TerrainChunk},
                write_zone::GenerationWriteZone,
            },
        };
        use horizon_core::position::ChunkPos;

        #[derive(Clone, Copy)]
        struct State(u32);
        impl HeightmapState for State {
            fn is_air(self) -> bool {
                self.0 == 0
            }
            fn is_air_block(self) -> bool {
                self.0 == 0
            }
            fn has_fluid(self) -> bool {
                false
            }
            fn blocks_motion_in_heightmap(self) -> bool {
                self.0 != 0
            }
            fn blocks_motion_in_heightmap_no_leaves(self) -> bool {
                self.0 != 0
            }
        }
        struct Properties;
        impl TerrainBlockStates for Properties {
            type State = State;
            fn heightmap_state(&self, id: BlockStateId) -> State {
                State(id.0)
            }
        }

        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    Tag::compound([("id", Tag::String("minecraft:air".into()))]),
                    Tag::compound([("id", Tag::String("minecraft:stone".into()))]),
                ]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:air", Tag::Int(0)),
                    ("minecraft:stone", Tag::Int(1)),
                ]),
            ),
        ]))
        .unwrap();
        let chunks = [(0, 0), (1, 0)]
            .map(|(x, z)| {
                TerrainChunk::new(ChunkPos::new(x, z), 0, 32, &registry, Properties).unwrap()
            })
            .into_iter()
            .collect();
        let mut region =
            TerrainRegion::new(chunks, WorldGenerationContext::new(0, 32, 0)).unwrap();
        let mut access = TerrainFeatureAccess::new(
            &mut region,
            |_: &mut TerrainRegion<'_, Properties>,
             _: [i32; 3],
             _: BlockStateId,
             _: i32|
             -> Result<bool, RegionError> { Ok(true) },
        )
        .with_write_zone(GenerationWriteZone::new(ChunkPos::new(0, 0), 0));
        // Chunk (1, 0) is resident but outside the radius-0 zone, and
        // chunk (2, 0) is not resident at all: both are dropped like a
        // gated `set_block`, neither stored nor a `MissingChunk` error.
        for position in [[16, 1, 0], [32, 1, 0]] {
            access
                .schedule_block_tick(position, BlockStateId(1), 1)
                .unwrap();
            access
                .schedule_fluid_tick(position, FluidKind::Water, 1)
                .unwrap();
            access.mark_postprocessing(position).unwrap();
        }
        // Inside the zone the same effects still land.
        access
            .schedule_block_tick([1, 1, 1], BlockStateId(1), 1)
            .unwrap();
        access
            .schedule_fluid_tick([1, 1, 1], FluidKind::Water, 1)
            .unwrap();
        access.mark_postprocessing([1, 1, 1]).unwrap();
        drop(access);

        // Only the two inside-zone ticks consumed a sub-tick order.
        assert_eq!(region.tick_clock(), (0, 2));
        let neighbour = region.chunk(1, 0).unwrap();
        assert_eq!(neighbour.block_ticks().count(), 0);
        assert_eq!(neighbour.fluid_ticks().count(), 0);
        assert!(neighbour.postprocessing().iter().all(Vec::is_empty));
        let centre = region.chunk(0, 0).unwrap();
        assert_eq!(centre.block_ticks().count(), 1);
        assert_eq!(centre.fluid_ticks().count(), 1);
        assert_eq!(
            centre.postprocessing().iter().map(Vec::len).sum::<usize>(),
            1
        );
    }

    #[test]
    fn failed_tick_schedule_consumes_no_sub_tick_order() {
        use super::TerrainRegion;
        use crate::{
            fluid::FluidKind,
            heightmap::HeightmapState,
            worldgen::{
                anchor::WorldGenerationContext,
                placement::PlacementContext,
                terrain::{TerrainBlockStates, TerrainChunk},
            },
        };
        use horizon_core::position::ChunkPos;

        #[derive(Clone, Copy)]
        struct State(u32);
        impl HeightmapState for State {
            fn is_air(self) -> bool {
                self.0 == 0
            }
            fn is_air_block(self) -> bool {
                self.0 == 0
            }
            fn has_fluid(self) -> bool {
                false
            }
            fn blocks_motion_in_heightmap(self) -> bool {
                self.0 != 0
            }
            fn blocks_motion_in_heightmap_no_leaves(self) -> bool {
                self.0 != 0
            }
        }
        struct Properties;
        impl TerrainBlockStates for Properties {
            type State = State;
            fn heightmap_state(&self, id: BlockStateId) -> State {
                State(id.0)
            }
        }

        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    Tag::compound([("id", Tag::String("minecraft:air".into()))]),
                    Tag::compound([("id", Tag::String("minecraft:stone".into()))]),
                ]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:air", Tag::Int(0)),
                    ("minecraft:stone", Tag::Int(1)),
                ]),
            ),
        ]))
        .unwrap();
        let chunk = TerrainChunk::new(ChunkPos::new(0, 0), 0, 32, &registry, Properties).unwrap();
        let mut region =
            TerrainRegion::new(vec![chunk], WorldGenerationContext::new(0, 32, 0)).unwrap();
        // Chunk (1, 0) is not resident: both schedules fail and store
        // nothing, so neither may consume a sub-tick order (previously
        // the counter advanced before the failing schedule, leaving a
        // gap for every later tick).
        assert!(region.schedule_block_tick([16, 1, 0], BlockStateId(1), 1).is_err());
        assert!(region.schedule_fluid_tick([16, 1, 0], FluidKind::Water, 1).is_err());
        assert_eq!(region.tick_clock(), (0, 0));
        // The first stored tick then takes order 0 and consumes exactly one.
        region.schedule_block_tick([1, 1, 1], BlockStateId(1), 1).unwrap();
        assert_eq!(region.tick_clock(), (0, 1));
        assert_eq!(region.chunk(0, 0).unwrap().block_ticks().count(), 1);
        // A duplicate of that tick is deduped by the container and
        // stores nothing, so it too must consume no sub-tick order
        // (previously the ignored `false` from `schedule` still
        // advanced the counter, leaving a gap).
        region.schedule_block_tick([1, 1, 1], BlockStateId(1), 1).unwrap();
        assert_eq!(region.tick_clock(), (0, 1));
        assert_eq!(region.chunk(0, 0).unwrap().block_ticks().count(), 1);
    }
}
