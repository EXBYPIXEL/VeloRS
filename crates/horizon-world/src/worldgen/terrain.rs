//! Noise-stage chunk filling. Material rules, structures and chunk lifecycle are
//! separate stages; this module does not produce a complete generated chunk.
use super::aquifer::{
    AquiferBlockStates, AquiferError, DisabledAquifer, FluidPicker, NoiseBasedAquifer,
};
use crate::{
    chunk::BlockSection,
    heightmap::{Heightmap, HeightmapChunk, HeightmapError, HeightmapState, HeightmapType},
    registry::{BlockRegistry, BlockStateId},
};
use horizon_core::{
    density::{DensitySampler, SampleError, SamplerContext},
    noise::DensityVolume,
    position::{BlockPos, ChunkPos},
    random::PositionalRandom,
    ticks::ProtoChunkTicks,
};
use std::{cell::RefCell, io};

thread_local! {
    static SCRATCH_DENSITY: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
}

pub(crate) fn release_scratch() {
    let _ = SCRATCH_DENSITY.try_with(|scratch| {
        if let Ok(mut guard) = scratch.try_borrow_mut() {
            *guard = Vec::new();
        }
    });
}

/// Behavior and resolved tags for every state in the chunk's immutable registry.
pub trait TerrainBlockStates {
    type State: HeightmapState;
    fn heightmap_state(&self, id: BlockStateId) -> Self::State;
}

pub trait TerrainAquifer {
    /// Whether all non-positive densities give the same answer at a fixed position.
    fn sign_only(&self) -> bool {
        false
    }
    fn compute_substance(
        &mut self,
        context: &mut SamplerContext,
        position: [i32; 3],
        density: f64,
    ) -> Result<Option<BlockStateId>, AquiferError>;
    fn should_schedule_fluid_update(&self) -> bool;
    /// The y above which every non-positive density is the aquifer's air. The
    /// fill skips those blocks without asking the aquifer; `None` keeps the
    /// per-block call for aquifers whose global fluid can vary with x/z.
    fn air_above_y(&self) -> Option<i32> {
        None
    }
    /// The fill decided this block without the aquifer (positive density or air
    /// above its skip height). Both old paths cleared the pending fluid update.
    fn note_skipped(&mut self) {}
}
impl<P: FluidPicker> TerrainAquifer for DisabledAquifer<P> {
    fn sign_only(&self) -> bool {
        true
    }
    fn compute_substance(
        &mut self,
        _: &mut SamplerContext,
        position: [i32; 3],
        density: f64,
    ) -> Result<Option<BlockStateId>, AquiferError> {
        Ok(DisabledAquifer::compute_substance(self, position, density))
    }
    fn should_schedule_fluid_update(&self) -> bool {
        false
    }
    fn air_above_y(&self) -> Option<i32> {
        DisabledAquifer::air_above_y(self)
    }
}
impl<P: FluidPicker, F: PositionalRandom, B: AquiferBlockStates> TerrainAquifer
    for NoiseBasedAquifer<P, F, B>
{
    fn compute_substance(
        &mut self,
        context: &mut SamplerContext,
        position: [i32; 3],
        density: f64,
    ) -> Result<Option<BlockStateId>, AquiferError> {
        NoiseBasedAquifer::compute_substance(self, context, position, density)
    }
    fn should_schedule_fluid_update(&self) -> bool {
        NoiseBasedAquifer::should_schedule_fluid_update(self)
    }
    fn air_above_y(&self) -> Option<i32> {
        NoiseBasedAquifer::air_above_y(self)
    }
    fn note_skipped(&mut self) {
        NoiseBasedAquifer::note_skipped(self);
    }
}

#[derive(Debug)]
pub enum TerrainError {
    Storage(io::Error),
    Heightmap(HeightmapError),
    Sample(SampleError),
    Aquifer(AquiferError),
    MissingAir,
    InvalidState,
    InvalidVolume,
    OutsideBuildHeight,
}
impl std::fmt::Display for TerrainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for TerrainError {}
impl From<io::Error> for TerrainError {
    fn from(value: io::Error) -> Self {
        Self::Storage(value)
    }
}
impl From<HeightmapError> for TerrainError {
    fn from(value: HeightmapError) -> Self {
        Self::Heightmap(value)
    }
}
impl From<SampleError> for TerrainError {
    fn from(value: SampleError) -> Self {
        Self::Sample(value)
    }
}
impl From<AquiferError> for TerrainError {
    fn from(value: AquiferError) -> Self {
        Self::Aquifer(value)
    }
}

/// Resident registry-backed sections, optional heightmaps and ordered per-section
/// fluid postprocessing offsets for the noise and surface generation stages.
pub struct TerrainChunk<'r, B: TerrainBlockStates> {
    stage: PreLightChunkStage,
    below_zero_retrogen: Option<crate::retrogen::BelowZeroRetrogen>,
    position: ChunkPos,
    blocks: TerrainBlocks<'r, B>,
    heightmaps: [Option<Heightmap>; 6],
    postprocessing: Vec<Vec<u16>>,
    block_ticks: ProtoChunkTicks,
    fluid_ticks: ProtoChunkTicks,
}
/// The persisted generation statuses before lighting initialization. This models
/// status-dependent storage and upgrade cleanup, not scheduling, lighting or
/// save-dirty notifications.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PreLightChunkStage {
    #[default]
    Empty,
    StructureStarts,
    StructureReferences,
    Biomes,
    Terrain,
    Features,
}
impl PreLightChunkStage {
    pub const ALL: [Self; 6] = [
        Self::Empty,
        Self::StructureStarts,
        Self::StructureReferences,
        Self::Biomes,
        Self::Terrain,
        Self::Features,
    ];
    pub fn status(self) -> crate::chunk_status::ChunkStatus {
        crate::chunk_status::ChunkStatus::ALL[self as usize]
    }
    pub fn name(self) -> &'static str {
        self.status().name().strip_prefix("minecraft:").unwrap()
    }
    pub fn heightmaps(self) -> &'static [HeightmapType] {
        self.status().heightmaps()
    }
}
struct TerrainBlocks<'r, B: TerrainBlockStates> {
    min_y: i32,
    height: i32,
    sections: Vec<BlockSection<'r>>,
    non_air: Vec<u16>,
    /// Stored air-family variants (void/cave air, not the default air) per
    /// section. `fill_run` counts additions from the default air state it is
    /// handed, so a solid run over a variant cell would leave `non_air`
    /// short; `fill_solid_run` checks this before taking that fast path.
    air_variants: Vec<u16>,
    registry: &'r BlockRegistry,
    properties: B,
    air: BlockStateId,
    void_air: BlockStateId,
}
impl<B: TerrainBlockStates> HeightmapChunk for TerrainBlocks<'_, B> {
    type State = B::State;
    fn min_y(&self) -> i32 {
        self.min_y
    }
    fn height(&self) -> i32 {
        self.height
    }
    fn highest_section_y(&self) -> i32 {
        self.non_air
            .iter()
            .rposition(|&count| count != 0)
            .map_or(self.min_y, |i| self.min_y + i as i32 * 16)
    }
    fn block_state(&self, x: i32, y: i32, z: i32) -> B::State {
        self.properties.heightmap_state(self.block(x, y, z))
    }
}
impl<B: TerrainBlockStates> TerrainBlocks<'_, B> {
    #[inline]
    fn section_index(&self, y: i32) -> Option<usize> {
        // `min_y` and `height` are validated by `Heightmap::new` (-2032..=2031,
        // 16..=4064), so `y.wrapping_sub(min_y) as u32 < height as u32` holds
        // for all `y: i32` iff `min_y <= y < min_y + height`.
        let dy = y.wrapping_sub(self.min_y) as u32;
        (dy < self.height as u32).then_some((dy >> 4) as usize)
    }
    #[inline]
    fn block(&self, x: i32, y: i32, z: i32) -> BlockStateId {
        let Some(section) = self.section_index(y) else {
            return self.void_air;
        };
        if self.non_air[section] == 0 {
            return self.air;
        }
        self.sections[section].state(local_index(x, y, z))
    }
    /// Whether every cell of `section` already holds the default air
    /// state. A section counted empty may still store air-family variants
    /// (void/cave air) that reads collapse to air until a non-air block
    /// lands in the section and exposes them again, so the count alone
    /// does not prove an air write is a no-op.
    fn uniform_air(&self, section: usize) -> bool {
        self.non_air[section] == 0
            && self.sections[section].uniform_state() == Some(self.air)
    }
    /// Every state of section `index` in `local_index` order, as `block`
    /// reads them one by one.
    fn section_states(&self, index: usize, out: &mut [u32; 4096]) {
        if self.non_air[index] == 0 {
            out.fill(self.air.0);
        } else {
            self.sections[index].fill_states(out);
        }
    }
}
#[inline]
fn local_index(x: i32, y: i32, z: i32) -> usize {
    (((y & 15) << 8) | ((z & 15) << 4) | (x & 15)) as usize
}

/// `TerrainChunk::worldgen_column_bounds`, indexed by `HeightmapType`.
pub(crate) type ColumnBounds = [i32; HeightmapType::ALL.len()];

impl<'r, B: TerrainBlockStates> TerrainChunk<'r, B> {
    /// Its heap bytes by part (`horizon-ctl memory`; scheduled ticks not
    /// counted): packed block storage, the sections' palettes and lists,
    /// heightmaps, and the rest (post-processing marks, non-air counts).
    pub fn heap_bytes(&self) -> [usize; 4] {
        let blocks = &self.blocks;
        let [mut storage, mut lists] = [
            0,
            blocks.sections.capacity() * std::mem::size_of::<BlockSection<'_>>(),
        ];
        for section in &blocks.sections {
            let [s, l] = section.heap_bytes();
            storage += s;
            lists += l;
        }
        [
            storage,
            lists,
            self.heightmaps
                .iter()
                .flatten()
                .map(Heightmap::heap_bytes)
                .sum(),
            blocks.non_air.capacity() * std::mem::size_of::<u16>()
                + blocks.air_variants.capacity() * std::mem::size_of::<u16>()
                + self.postprocessing.capacity() * std::mem::size_of::<Vec<u16>>()
                + self
                    .postprocessing
                    .iter()
                    .map(|p| p.capacity() * std::mem::size_of::<u16>())
                    .sum::<usize>(),
        ]
    }
    /// How many of its sections pack their blocks at each bit width (index
    /// = bits, 0 = a single state).
    pub fn storage_bits(&self) -> [usize; 16] {
        let mut bits = [0; 16];
        for section in &self.blocks.sections {
            bits[usize::from(section.storage_bits()).min(15)] += 1;
        }
        bits
    }
    pub fn new(
        position: ChunkPos,
        min_y: i32,
        height: i32,
        registry: &'r BlockRegistry,
        properties: B,
    ) -> Result<Self, TerrainError> {
        // Share the heightmap's supported range and fail before allocating sections.
        Heightmap::new(HeightmapType::WorldSurfaceWg, min_y, height)?;
        let air = registry
            .default_state("minecraft:air")
            .ok_or(TerrainError::MissingAir)?;
        let void_air = registry
            .default_state("minecraft:void_air")
            .ok_or(TerrainError::MissingAir)?;
        let section_count = (height / 16) as usize;
        let sections = (0..section_count)
            .map(|_| BlockSection::uniform(air, registry))
            .collect::<io::Result<Vec<_>>>()?;
        Ok(Self {
            stage: PreLightChunkStage::Empty,
            below_zero_retrogen: None,
            position,
            blocks: TerrainBlocks {
                min_y,
                height,
                sections,
                non_air: vec![0; section_count],
                air_variants: vec![0; section_count],
                registry,
                properties,
                air,
                void_air,
            },
            heightmaps: std::array::from_fn(|_| None),
            postprocessing: vec![Vec::new(); section_count],
            block_ticks: ProtoChunkTicks::default(),
            fluid_ticks: ProtoChunkTicks::default(),
        })
    }
    pub(crate) fn registry(&self) -> &BlockRegistry {
        self.blocks.registry
    }
    /// The indexes of the sections holding a block other than air
    /// (`LevelChunkSection.hasOnlyAir`, negated).
    pub fn filled_sections(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.blocks.non_air.len()).filter(|&i| self.blocks.non_air[i] != 0)
    }
    pub fn highest_filled_section_index(&self) -> Option<usize> {
        self.blocks.non_air.iter().rposition(|&count| count != 0)
    }
    pub fn block_properties(&self, state: BlockStateId) -> B::State {
        self.blocks.properties.heightmap_state(state)
    }
    pub fn same_block(&self, left: BlockStateId, right: BlockStateId) -> bool {
        self.blocks
            .registry
            .state(left)
            .zip(self.blocks.registry.state(right))
            .is_some_and(|(left, right)| left.name == right.name)
    }
    pub fn generation_stage(&self) -> PreLightChunkStage {
        self.stage
    }
    /// Retained old terrain may already have completed stages that the new
    /// below-zero generation has not reached. Biome reads use this status.
    pub fn highest_generated_status(&self) -> crate::chunk_status::ChunkStatus {
        self.below_zero_retrogen
            .as_ref()
            .map_or(self.stage.status(), |data| {
                self.stage.status().max(data.target_status())
            })
    }
    /// Changing status alone does not prime or clear any heightmaps. Native
    /// persisted-status assignment also permits earlier statuses. Reaching an
    /// installed upgrade target clears its metadata; save-dirty tracking is separate.
    pub fn set_generation_stage(&mut self, stage: PreLightChunkStage) {
        self.stage = stage;
        if self
            .below_zero_retrogen
            .as_ref()
            .is_some_and(|data| stage.status().is_or_after(data.target_status()))
        {
            self.below_zero_retrogen = None;
        }
    }
    pub fn below_zero_retrogen(&self) -> Option<&crate::retrogen::BelowZeroRetrogen> {
        self.below_zero_retrogen.as_ref()
    }
    /// Installation alone does not compare the target with the current status.
    /// A subsequent persisted-stage assignment performs completion cleanup.
    pub fn set_below_zero_retrogen(&mut self, data: Option<crate::retrogen::BelowZeroRetrogen>) {
        self.below_zero_retrogen = data;
    }
    pub fn is_upgrading(&self) -> bool {
        self.below_zero_retrogen.is_some()
    }
    /// Generation minimum Y and height. Storage bounds remain unchanged.
    pub fn height_for_generation(&self) -> (i32, i32) {
        if self.is_upgrading() {
            (-64, 64)
        } else {
            (self.min_y(), self.height())
        }
    }
    /// ProtoChunk writes before lighting. The current stage selects heightmaps;
    /// missing maps are primed after existing maps are updated.
    pub fn set_block_worldgen(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        state: BlockStateId,
    ) -> Result<BlockStateId, TerrainError> {
        let Some(section) = self.blocks.section_index(y) else {
            return Ok(self.blocks.void_air);
        };
        if state == self.blocks.air && self.blocks.uniform_air(section) {
            // The write itself changes nothing, but the stage's missing
            // maps are still primed, as on the general path below: returning
            // at once left them absent until some later non-air write, so a
            // caller reading a stage heightmap after only air writes (over
            // terrain placed by raw writes, say) found no map at all.
            let mut missing = [HeightmapType::WorldSurfaceWg; 6];
            let mut missing_len = 0usize;
            for &kind in self.stage.heightmaps() {
                if self.heightmaps[kind as usize].is_none() {
                    missing[missing_len] = kind;
                    missing_len += 1;
                }
            }
            if missing_len > 0 {
                self.prime_heightmaps(&missing[..missing_len])?;
            }
            return Ok(state);
        }
        let previous = self.set_block_raw(x, y, z, state)?;
        let (lx, lz) = (x & 15, z & 15);
        let properties = self.blocks.properties.heightmap_state(state);
        let mut missing = [HeightmapType::WorldSurfaceWg; 6];
        let mut missing_len = 0usize;
        for &kind in self.stage.heightmaps() {
            match self.heightmaps[kind as usize].as_mut() {
                // `Heightmap::update` would return at once: `set_block_raw`
                // already validated `state` against the registry.
                Some(map) if map.below_update(&self.blocks, lx, y, lz) => {}
                Some(map) => {
                    map.update(&self.blocks, lx, y, lz, properties)?;
                }
                None => {
                    missing[missing_len] = kind;
                    missing_len += 1;
                }
            }
        }
        if missing_len > 0 {
            self.prime_heightmaps(&missing[..missing_len])?;
        }
        Ok(previous)
    }
    /// Per stage heightmap (indexed by `HeightmapType`), the highest y at
    /// which a write cannot change it in column `x`, `z`: its first available
    /// y - 2 (`Heightmap::update`). `None` when a stage map is missing.
    pub(crate) fn worldgen_column_bounds(&self, x: i32, z: i32) -> Option<ColumnBounds> {
        let mut bounds = [i32::MAX; HeightmapType::ALL.len()];
        for &kind in self.stage.heightmaps() {
            bounds[kind as usize] = self
                .heightmap(kind)?
                .first_available(x & 15, z & 15)
                .ok()?
                .wrapping_sub(2);
        }
        Some(bounds)
    }
    /// `set_block_worldgen` for writes in one column, with that column's
    /// `worldgen_column_bounds`: updates at or below a map's bound, which
    /// change nothing, are not made. Refreshes `bounds` when a map changes.
    pub(crate) fn set_block_worldgen_column(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        state: BlockStateId,
        bounds: &mut Option<ColumnBounds>,
    ) -> Result<BlockStateId, TerrainError> {
        let Some(limits) = bounds else {
            // A missing map is primed by the general path.
            let previous = self.set_block_worldgen(x, y, z, state)?;
            *bounds = self.worldgen_column_bounds(x, z);
            return Ok(previous);
        };
        let Some(section) = self.blocks.section_index(y) else {
            return Ok(self.blocks.void_air);
        };
        if state == self.blocks.air && self.blocks.uniform_air(section) {
            return Ok(state);
        }
        // `BlockSection::set` rejects a state outside the registry first.
        let previous = self.set_block_raw(x, y, z, state)?;
        let (x, z) = (x & 15, z & 15);
        let properties = self.blocks.properties.heightmap_state(state);
        for &kind in self.stage.heightmaps() {
            if y <= limits[kind as usize] {
                continue;
            }
            let map = self.heightmaps[kind as usize]
                .as_mut()
                .expect("bounds are taken from present maps");
            if map.update(&self.blocks, x, y, z, properties)? {
                limits[kind as usize] = map.first_available(x, z)?.wrapping_sub(2);
            }
        }
        Ok(previous)
    }
    /// Whether writing `state` at every y of a run changes the stage's
    /// heightmaps as writing it at the run's top y alone does: an opaque block
    /// raises a map only at the y written (`Heightmap::update` returns below
    /// `first_available - 2`), and no fluid waits for post-processing.
    pub(crate) fn stage_heightmaps_opaque(&self, state: BlockStateId) -> bool {
        let properties = self.blocks.properties.heightmap_state(state);
        !properties.has_fluid()
            && self
                .stage
                .heightmaps()
                .iter()
                .all(|&kind| kind.is_opaque(properties))
    }
    pub fn position(&self) -> ChunkPos {
        self.position
    }
    pub fn min_y(&self) -> i32 {
        self.blocks.min_y
    }
    pub fn height(&self) -> i32 {
        self.blocks.height
    }
    pub fn highest_section_y(&self) -> i32 {
        self.blocks.highest_section_y()
    }
    /// ProtoChunk reads collapse an all-air section to its default AIR state.
    #[inline]
    pub fn block(&self, x: i32, y: i32, z: i32) -> BlockStateId {
        self.blocks.block(x, y, z)
    }
    /// The states of the 16-block section starting at block `y` (a multiple
    /// of 16 inside this chunk), in `(y << 8) | (z << 4) | x` order, read in
    /// one pass; false (and `out` untouched) when `y` is not such a start.
    pub fn section_states(&self, y: i32, out: &mut [u32; 4096]) -> bool {
        match self.blocks.section_index(y) {
            Some(index) if y & 15 == 0 => {
                self.blocks.section_states(index, out);
                true
            }
            _ => false,
        }
    }
    /// `FeatureWorld::scan_column` in this chunk: an all-air or one-state
    /// section is tested once, a mixed one read without looking the section
    /// up per block.
    pub fn scan_column(
        &self,
        [x, mut y, z]: [i32; 3],
        step: i32,
        mut limit: i32,
        mut keep: impl FnMut(BlockStateId) -> bool,
    ) -> i32 {
        debug_assert!(step == 1 || step == -1);
        let blocks = &self.blocks;
        while limit > 0 {
            let Some(section) = blocks.section_index(y) else {
                // Every block outside the build height reads as void air, so
                // the whole stretch up to the chunk (or the limit, when the
                // walk heads away from it) is one run, tested once like an
                // all-air section instead of once per block.
                let top = i64::from(blocks.min_y) + i64::from(blocks.height);
                let run = if i64::from(y) < i64::from(blocks.min_y) {
                    if step > 0 {
                        i64::from(blocks.min_y) - i64::from(y)
                    } else {
                        i64::from(limit)
                    }
                } else if step < 0 {
                    i64::from(y) - (top - 1)
                } else {
                    i64::from(limit)
                }
                .min(i64::from(limit)) as i32;
                if !keep(blocks.void_air) {
                    return y;
                }
                y = y.wrapping_add(step * run);
                limit -= run;
                continue;
            };
            // Blocks from y to this section's end in the walk's direction.
            let within = (y - blocks.min_y) & 15;
            let run = if step > 0 { 16 - within } else { within + 1 }.min(limit);
            limit -= run;
            if blocks.non_air[section] == 0 {
                if !keep(blocks.air) {
                    return y;
                }
                y = y.wrapping_add(step * run);
                continue;
            }
            // A one-state section (a full stone section underground, say)
            // reads as that state at every y, and `keep` depends only on
            // the state, so the whole run is one test like an all-air
            // section instead of one palette decode and `keep` call per
            // block. A refusal still stops at the run's first block, the
            // same y the per-block walk stopped at. The all-air branch
            // above runs first, so a stored air-family variant section
            // keeps reading as the default air here.
            if let Some(state) = blocks.sections[section].uniform_state() {
                if !keep(state) {
                    return y;
                }
                y = y.wrapping_add(step * run);
                continue;
            }
            let storage = &blocks.sections[section];
            for _ in 0..run {
                if !keep(storage.state(local_index(x, y, z))) {
                    return y;
                }
                y = y.wrapping_add(step);
            }
        }
        y
    }
    /// The blocks of column `x`, `z` from `low` up to `high`, as maximal
    /// `visit(state, count)` runs: consecutive blocks holding the same
    /// state are one visit, whether they come from an all-air or one-state
    /// section, a mixed section's storage, or a stretch outside the build
    /// height (all void air), and a run crossing a section boundary is
    /// still one visit. The same states `block` reads.
    pub(crate) fn column_runs(
        &self,
        x: i32,
        z: i32,
        low: i32,
        high: i32,
        mut visit: impl FnMut(BlockStateId, usize),
    ) {
        let blocks = &self.blocks;
        // The run being accumulated; flushed only when the state changes
        // or the walk ends, so equal neighbours merge across the segment
        // boundaries below instead of costing a visit (and the caller's
        // per-visit work) each.
        let mut pending: Option<(BlockStateId, usize)> = None;
        let mut push = |state: BlockStateId, count: usize| match pending {
            Some((held, total)) if held == state => pending = Some((held, total + count)),
            Some((held, total)) => {
                visit(held, total);
                pending = Some((state, count));
            }
            None => pending = Some((state, count)),
        };
        let mut y = low;
        while y <= high {
            let Some(section) = blocks.section_index(y) else {
                // Every block outside the build height reads as void air,
                // so the whole stretch up to the chunk (or `high`, when it
                // starts above the chunk) is one run, visited once like an
                // all-air section instead of once per block: an unclamped
                // range far outside the chunk otherwise costs a visit (and
                // the caller's per-visit work) per block of void.
                let end = if y < blocks.min_y {
                    high.min(blocks.min_y - 1)
                } else {
                    high
                };
                push(
                    blocks.void_air,
                    (i64::from(end) - i64::from(y) + 1) as usize,
                );
                if end == i32::MAX {
                    break;
                }
                y = end + 1;
                continue;
            };
            // To this section's top, or `high`.
            let end = y.wrapping_add(15 - ((y - blocks.min_y) & 15)).min(high);
            let run = (end - y + 1) as usize;
            if blocks.non_air[section] == 0 {
                push(blocks.air, run);
            } else if let Some(state) = blocks.sections[section].uniform_state() {
                push(state, run);
            } else {
                // A mixed section's column still holds runs of one state
                // (the stone under the surface, the air over it); group
                // them here instead of visiting every block singly.
                let storage = &blocks.sections[section];
                let mut held = storage.state(local_index(x, y, z));
                let mut count = 1usize;
                for y in y + 1..=end {
                    let state = storage.state(local_index(x, y, z));
                    if state == held {
                        count += 1;
                    } else {
                        push(held, count);
                        held = state;
                        count = 1;
                    }
                }
                push(held, count);
            }
            if end == i32::MAX {
                break;
            }
            y = end + 1;
        }
        drop(push);
        if let Some((state, count)) = pending {
            visit(state, count);
        }
    }
    pub fn section(&self, index: usize) -> Option<&BlockSection<'r>> {
        self.blocks.sections.get(index)
    }
    pub fn heightmap(&self, kind: HeightmapType) -> Option<&Heightmap> {
        self.heightmaps[kind as usize].as_ref()
    }
    pub fn block_ticks(&self) -> &ProtoChunkTicks {
        &self.block_ticks
    }
    pub fn block_ticks_mut(&mut self) -> &mut ProtoChunkTicks {
        &mut self.block_ticks
    }
    pub fn fluid_ticks(&self) -> &ProtoChunkTicks {
        &self.fluid_ticks
    }
    pub fn fluid_ticks_mut(&mut self) -> &mut ProtoChunkTicks {
        &mut self.fluid_ticks
    }
    pub fn postprocessing(&self) -> &[Vec<u16>] {
        &self.postprocessing
    }

    pub fn ensure_heightmap(&mut self, kind: HeightmapType) -> &mut Heightmap {
        self.heightmaps[kind as usize].get_or_insert_with(|| {
            Heightmap::new(kind, self.blocks.min_y, self.blocks.height)
                .expect("validated chunk range")
        })
    }
    /// Section write only. The caller chooses which generation-stage maps to update.
    pub fn set_block_raw(
        &mut self,
        x: i32,
        y: i32,
        z: i32,
        state: BlockStateId,
    ) -> Result<BlockStateId, TerrainError> {
        let section = self
            .blocks
            .section_index(y)
            .ok_or(TerrainError::OutsideBuildHeight)?;
        let old = self.blocks.sections[section].set(local_index(x, y, z), state)?;
        if old == state {
            // Rewriting the held state changes neither count; skip the two
            // property lookups that would only re-derive that.
            return Ok(old);
        }
        let old_air = self.blocks.properties.heightmap_state(old).is_air();
        let new_air = self.blocks.properties.heightmap_state(state).is_air();
        if old_air && !new_air {
            self.blocks.non_air[section] += 1;
        } else if !old_air && new_air {
            self.blocks.non_air[section] -= 1;
        }
        let old_variant = old_air && old != self.blocks.air;
        let new_variant = new_air && state != self.blocks.air;
        if old_variant && !new_variant {
            self.blocks.air_variants[section] -= 1;
        } else if !old_variant && new_variant {
            self.blocks.air_variants[section] += 1;
        }
        Ok(old)
    }
    /// Write a vertical run of one state from `y_top` downward. Returns how
    /// many blocks changed from air; section non-air counts are updated here
    /// and the caller owns the heightmaps. A run reaching outside the chunk
    /// is rejected before any block is written, not after its upper part.
    pub fn fill_solid_run(
        &mut self,
        x: i32,
        y_top: i32,
        z: i32,
        len: i32,
        state: BlockStateId,
    ) -> Result<u16, TerrainError> {
        if len <= 0 {
            return Ok(0);
        }
        // Validate the whole run up front: checking each section as the
        // loop reaches it wrote the upper sections of a run that extends
        // below the chunk and only then failed, leaving a partial fill
        // behind the error.
        let bottom = i64::from(y_top) - i64::from(len) + 1;
        if self.blocks.section_index(y_top).is_none() || bottom < i64::from(self.blocks.min_y) {
            return Err(TerrainError::OutsideBuildHeight);
        }
        if self.blocks.properties.heightmap_state(state).is_air() {
            // `fill_run` reports only air-to-solid additions, so an
            // air-family run over solid blocks would leave the sections'
            // non-air counts stale and the emptied sections looking filled.
            // Clear it per block, which maintains the counts.
            for y in (bottom as i32..=y_top).rev() {
                self.set_block_raw(x, y, z, state)?;
            }
            return Ok(0);
        }
        let air = self.blocks.air;
        let mut added = 0u16;
        let mut top = y_top;
        let mut left = len;
        while left > 0 {
            let section = self
                .blocks
                .section_index(top)
                .ok_or(TerrainError::OutsideBuildHeight)?;
            let local_top = top & 15;
            let take = (local_top + 1).min(left);
            let local_start = local_top - take + 1;
            // `fill_run` counts only cells that held the default air, so a
            // segment overwriting a stored air-family variant (void/cave
            // air) would undercount `non_air` and the filled section could
            // keep reading as empty. Write such a segment per block, which
            // maintains both counts; a variant elsewhere in the section
            // does not force the slow path.
            let variant_in_segment = self.blocks.air_variants[section] > 0
                && (top - take + 1..=top).any(|y| {
                    let old = self.blocks.sections[section].state(local_index(x, y, z));
                    old != air
                        && old != state
                        && self.blocks.properties.heightmap_state(old).is_air()
                });
            let now = if variant_in_segment {
                let mut now = 0u16;
                for y in (top - take + 1..=top).rev() {
                    let old = self.set_block_raw(x, y, z, state)?;
                    if self.blocks.properties.heightmap_state(old).is_air() {
                        now += 1;
                    }
                }
                now
            } else {
                let now = self.blocks.sections[section].fill_run(
                    x & 15,
                    local_start,
                    z & 15,
                    take,
                    state,
                    air,
                )?;
                self.blocks.non_air[section] =
                    self.blocks.non_air[section].saturating_add(now);
                now
            };
            added = added.saturating_add(now);
            top -= take;
            left -= take;
        }
        Ok(added)
    }
    pub fn update_heightmap(
        &mut self,
        kind: HeightmapType,
        x: i32,
        y: i32,
        z: i32,
        state: BlockStateId,
    ) -> Result<bool, TerrainError> {
        if self.blocks.registry.state(state).is_none() {
            return Err(TerrainError::InvalidState);
        }
        self.ensure_heightmap(kind);
        let state = self.blocks.properties.heightmap_state(state);
        Ok(self.heightmaps[kind as usize]
            .as_mut()
            .unwrap()
            .update(&self.blocks, x, y, z, state)?)
    }
    pub fn prime_heightmaps(&mut self, kinds: &[HeightmapType]) -> Result<(), TerrainError> {
        let mut order = [0usize; 6];
        let mut len = 0usize;
        for &kind in kinds {
            self.ensure_heightmap(kind);
            let key = kind as usize;
            if !order[..len].contains(&key) {
                order[len] = key;
                len += 1;
            }
        }
        if len == 0 {
            return Ok(());
        }
        let mut slots = self.heightmaps.each_mut().map(Option::as_mut);
        match len {
            1 => Heightmap::prime(&self.blocks, &mut [slots[order[0]].take().unwrap()])?,
            2 => Heightmap::prime(
                &self.blocks,
                &mut [
                    slots[order[0]].take().unwrap(),
                    slots[order[1]].take().unwrap(),
                ],
            )?,
            3 => Heightmap::prime(
                &self.blocks,
                &mut [
                    slots[order[0]].take().unwrap(),
                    slots[order[1]].take().unwrap(),
                    slots[order[2]].take().unwrap(),
                ],
            )?,
            4 => Heightmap::prime(
                &self.blocks,
                &mut [
                    slots[order[0]].take().unwrap(),
                    slots[order[1]].take().unwrap(),
                    slots[order[2]].take().unwrap(),
                    slots[order[3]].take().unwrap(),
                ],
            )?,
            5 => Heightmap::prime(
                &self.blocks,
                &mut [
                    slots[order[0]].take().unwrap(),
                    slots[order[1]].take().unwrap(),
                    slots[order[2]].take().unwrap(),
                    slots[order[3]].take().unwrap(),
                    slots[order[4]].take().unwrap(),
                ],
            )?,
            _ => Heightmap::prime(
                &self.blocks,
                &mut [
                    slots[order[0]].take().unwrap(),
                    slots[order[1]].take().unwrap(),
                    slots[order[2]].take().unwrap(),
                    slots[order[3]].take().unwrap(),
                    slots[order[4]].take().unwrap(),
                    slots[order[5]].take().unwrap(),
                ],
            )?,
        }
        Ok(())
    }
    /// Before replaying a saved chunk's `PostProcessing` lists.
    pub fn clear_postprocessing(&mut self) {
        self.postprocessing.iter_mut().for_each(Vec::clear);
    }
    /// Preserves duplicates and insertion order, as ProtoChunk does.
    pub fn mark_postprocessing(&mut self, x: i32, y: i32, z: i32) {
        if let Some(section) = self.blocks.section_index(y) {
            self.postprocessing[section]
                .push(BlockPos::new(x, y, z).pack_offset_coordinates());
        }
    }
}

/// Evaluate final density in bulk before writes, then visit Z/X/descending Y.
/// The aquifer and final density must share this already prepared sampler context.
/// Failures retain earlier writes and aquifer/cache state; there is no rollback.
/// Regular gameplay only: developer preliminary-surface markers are not applied.
pub fn fill_noise<B: TerrainBlockStates>(
    chunk: &mut TerrainChunk<'_, B>,
    volume: DensityVolume,
    final_density: &dyn DensitySampler,
    context: &mut SamplerContext,
    aquifer: &mut (impl TerrainAquifer + ?Sized),
    default_block: BlockStateId,
) -> Result<(), TerrainError> {
    let size = volume.size();
    let mut run_with = |scratch: &mut Vec<f32>| {
        if scratch.len() < size {
            scratch.resize(size, 0.0);
        }
        scratch[..size].fill(0.0);
        fill_noise_inner(
            chunk,
            volume,
            final_density,
            context,
            aquifer,
            default_block,
            &mut scratch[..size],
        )
    };
    match SCRATCH_DENSITY.try_with(|cell| {
        cell.try_borrow_mut()
            .map(|mut scratch| run_with(&mut scratch))
    }) {
        Ok(Ok(res)) => res,
        _ => {
            let mut local = Vec::new();
            run_with(&mut local)
        }
    }
}

fn fill_noise_inner<B: TerrainBlockStates>(
    chunk: &mut TerrainChunk<'_, B>,
    volume: DensityVolume,
    final_density: &dyn DensitySampler,
    context: &mut SamplerContext,
    aquifer: &mut (impl TerrainAquifer + ?Sized),
    default_block: BlockStateId,
    density: &mut [f32],
) -> Result<(), TerrainError> {
    let [sx, sy, sz] = volume.sizes();
    let [bx, by, bz] = volume.minimum();
    if sx != 16
        || sz != 16
        || volume.steps() != [1; 3]
        || bx != chunk.position.x.wrapping_shl(4)
        || bz != chunk.position.z.wrapping_shl(4)
        || by < chunk.min_y()
        || i64::from(by) + sy as i64 > i64::from(chunk.min_y()) + i64::from(chunk.height())
        || chunk.blocks.registry.state(default_block).is_none()
    {
        return Err(TerrainError::InvalidVolume);
    }
    chunk.ensure_heightmap(HeightmapType::OceanFloorWg);
    chunk.ensure_heightmap(HeightmapType::WorldSurfaceWg);
    let air_above = aquifer.air_above_y();
    let limit = if aquifer.sign_only() {
        i32::MIN
    } else {
        air_above.unwrap_or(i32::MAX)
    };
    context.sample_terrain(final_density, density, volume, limit)?;
    let default_props = chunk.blocks.properties.heightmap_state(default_block);
    const MAPS: [HeightmapType; 2] = [HeightmapType::OceanFloorWg, HeightmapType::WorldSurfaceWg];
    let default_opaque = MAPS.map(|kind| kind.is_opaque(default_props));
    // A default block may be written as a run, asking neither the aquifer nor
    // the heightmaps below the run's top, only when it is opaque for both
    // maps: an opaque write can only raise a map, at the y written. A
    // non-opaque default (one that does not block motion, for OceanFloorWg)
    // instead rescans downward and can lower a map when its per-block update
    // lands at `first_available - 1`; a top-only run update misses that y
    // whenever the run starts above it, leaving the stale height in place.
    // Such defaults (the air family included, which WorldSurfaceWg never
    // counts as opaque) take the per-block path below.
    let solid_runs = default_block != chunk.blocks.air
        && !default_props.has_fluid()
        && default_opaque.iter().all(|&opaque| opaque);
    for z in 0..sz {
        let world_z = bz.wrapping_add(z as i32);
        for x in 0..sx {
            let world_x = bx.wrapping_add(x as i32);
            let col_base = (x + z * sx) * sy;
            let col_density = &density[col_base..col_base + sy];
            // Heightmap updates at or below first-available - 2 are no-ops. In a
            // top-down vertical sweep, once an opaque block updates first-available
            // to world_y + 1, all lower blocks have world_y <= bound and can be
            // skipped entirely.
            let mut bounds = MAPS.map(|kind| {
                chunk.heightmaps[kind as usize]
                    .as_ref()
                    .expect("ensured heightmap")
                    .first_available(x as i32, z as i32)
                    .map(|first| first.wrapping_sub(2))
            });
            let mut y = sy;
            while y > 0 {
                y -= 1;
                let world_y = by.wrapping_add(y as i32);
                let value = col_density[y];
                // A positive-density run is entirely the default block. Write it
                // through the section once instead of per block; the heightmap
                // only changes at the run's top.
                if solid_runs && value > 0.0 {
                    let mut run = 1usize;
                    while run <= y && col_density[y - run] > 0.0 {
                        run += 1;
                    }
                    aquifer.note_skipped();
                    chunk.fill_solid_run(x as i32, world_y, z as i32, run as i32, default_block)?;
                    for (slot, kind) in MAPS.into_iter().enumerate() {
                        if let Ok(current) = bounds[slot]
                            && (world_y <= current
                                || (!default_opaque[slot] && world_y != current.wrapping_add(1)))
                        {
                            continue;
                        }
                        let map = chunk.heightmaps[kind as usize]
                            .as_mut()
                            .expect("ensured heightmap");
                        if map.update(&chunk.blocks, x as i32, world_y, z as i32, default_props)? {
                            bounds[slot] = map
                                .first_available(x as i32, z as i32)
                                .map(|first| first.wrapping_sub(2));
                        }
                    }
                    y -= run - 1;
                    continue;
                }
                // The aquifer answers `None` for positive density, which the fill
                // writes as the default block, and air above its skip/fluid level.
                // Both are decided here so the per-block call is not made at all,
                // with the same pending-update side effect the call had.
                let solid = value > 0.0;
                if solid {
                    aquifer.note_skipped();
                }
                let state = if solid {
                    default_block
                } else if value <= 0.0
                    && let Some(limit) = air_above.filter(|&limit| world_y > limit)
                {
                    // Air above the aquifer's level, and so is the run of
                    // non-positive densities below that stays above it: nothing is
                    // written for them and `note_skipped` only clears a flag, so
                    // one call covers the run. A NaN is neither positive nor
                    // non-positive, so the `air_above_y` contract does not cover
                    // it: it ends the run below and the aquifer decides it
                    // itself, as it does at or below the level.
                    let mut run = 1usize;
                    while run <= y
                        && col_density[y - run] <= 0.0
                        && world_y.wrapping_sub(run as i32) > limit
                    {
                        run += 1;
                    }
                    aquifer.note_skipped();
                    y -= run - 1;
                    continue;
                } else {
                    aquifer
                        .compute_substance(context, [world_x, world_y, world_z], f64::from(value))?
                        .unwrap_or(default_block)
                };
                if state == chunk.blocks.air {
                    continue;
                }
                chunk.set_block_raw(x as i32, world_y, z as i32, state)?;
                let props = chunk.blocks.properties.heightmap_state(state);
                for (slot, kind) in MAPS.into_iter().enumerate() {
                    if let Ok(current) = bounds[slot]
                        && (world_y <= current
                            || (!kind.is_opaque(props) && world_y != current.wrapping_add(1)))
                    {
                        continue;
                    }
                    let map = chunk.heightmaps[kind as usize]
                        .as_mut()
                        .expect("ensured heightmap");
                    if map.update(&chunk.blocks, x as i32, world_y, z as i32, props)? {
                        bounds[slot] = map
                            .first_available(x as i32, z as i32)
                            .map(|first| first.wrapping_sub(2));
                    }
                }
                if aquifer.should_schedule_fluid_update() && props.has_fluid() {
                    chunk.mark_postprocessing(world_x, world_y, world_z);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worldgen::aquifer::FluidPicker;
    use horizon_core::density::ConstantSampler;
    use horizon_core::nbt::Tag;

    #[derive(Clone, Copy)]
    struct State(u32);
    impl HeightmapState for State {
        fn is_air(self) -> bool {
            self.0 < 2
        }
        fn is_air_block(self) -> bool {
            self.0 == 0
        }
        fn has_fluid(self) -> bool {
            self.0 == 3
        }
        fn blocks_motion_in_heightmap(self) -> bool {
            self.0 == 2
        }
        fn blocks_motion_in_heightmap_no_leaves(self) -> bool {
            self.0 == 2
        }
    }
    struct Properties;
    impl TerrainBlockStates for Properties {
        type State = State;
        fn heightmap_state(&self, id: BlockStateId) -> Self::State {
            State(id.0)
        }
    }
    #[derive(Debug)]
    struct TestPicker;
    impl FluidPicker for TestPicker {
        fn compute(&self, _: [i32; 3]) -> crate::worldgen::aquifer::FluidStatus {
            crate::worldgen::aquifer::FluidStatus {
                level: -64,
                state: BlockStateId(3),
            }
        }
    }

    fn test_registry() -> BlockRegistry {
        BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    Tag::compound([("id", Tag::String("minecraft:air".into()))]),
                    Tag::compound([("id", Tag::String("minecraft:void_air".into()))]),
                    Tag::compound([("id", Tag::String("minecraft:stone".into()))]),
                    Tag::compound([("id", Tag::String("minecraft:water".into()))]),
                    Tag::compound([("id", Tag::String("minecraft:torch".into()))]),
                ]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:air", Tag::Int(0)),
                    ("minecraft:void_air", Tag::Int(1)),
                    ("minecraft:stone", Tag::Int(2)),
                    ("minecraft:water", Tag::Int(3)),
                    ("minecraft:torch", Tag::Int(4)),
                ]),
            ),
        ]))
        .unwrap()
    }

    #[test]
    fn fill_noise_poisoned_scratch_does_not_leak() {
        let registry = test_registry();
        let volume = DensityVolume::new([16, 384, 16], [0, -64, 0], [1, 1, 1]).unwrap();
        let sampler = ConstantSampler(1.0);
        let mut context = SamplerContext::sparse();

        let mut chunk_clean =
            TerrainChunk::new(ChunkPos::new(0, 0), -64, 384, &registry, Properties).unwrap();
        let mut aquifer_clean = DisabledAquifer::new(TestPicker, BlockStateId(0));
        fill_noise(
            &mut chunk_clean,
            volume,
            &sampler,
            &mut context,
            &mut aquifer_clean,
            BlockStateId(2),
        )
        .unwrap();

        // Deliberately poison the thread-local scratch buffer with NaN
        SCRATCH_DENSITY.with_borrow_mut(|scratch| {
            scratch.fill(f32::NAN);
        });

        let mut chunk_poisoned =
            TerrainChunk::new(ChunkPos::new(0, 0), -64, 384, &registry, Properties).unwrap();
        let mut aquifer_poisoned = DisabledAquifer::new(TestPicker, BlockStateId(0));
        fill_noise(
            &mut chunk_poisoned,
            volume,
            &sampler,
            &mut context,
            &mut aquifer_poisoned,
            BlockStateId(2),
        )
        .unwrap();

        for (sec1, sec2) in chunk_clean
            .blocks
            .sections
            .iter()
            .zip(&chunk_poisoned.blocks.sections)
        {
            for idx in 0..4096 {
                assert_eq!(sec1.get(idx).unwrap(), sec2.get(idx).unwrap());
            }
        }
        for (h1, h2) in chunk_clean
            .heightmaps
            .iter()
            .zip(&chunk_poisoned.heightmaps)
        {
            assert_eq!(
                h1.as_ref().map(|m| m.raw_data()),
                h2.as_ref().map(|m| m.raw_data())
            );
        }
    }

    #[test]
    fn fill_noise_heightmap_matches_top_down_surface() {
        let registry = test_registry();
        let volume = DensityVolume::new([16, 384, 16], [0, -64, 0], [1, 1, 1]).unwrap();
        let sampler = ConstantSampler(1.0);
        let mut context = SamplerContext::sparse();

        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), -64, 384, &registry, Properties).unwrap();
        let mut aquifer = DisabledAquifer::new(TestPicker, BlockStateId(0));
        fill_noise(
            &mut chunk,
            volume,
            &sampler,
            &mut context,
            &mut aquifer,
            BlockStateId(2),
        )
        .unwrap();

        let ocean_floor = chunk.heightmaps[HeightmapType::OceanFloorWg as usize]
            .as_ref()
            .unwrap();
        let world_surface = chunk.heightmaps[HeightmapType::WorldSurfaceWg as usize]
            .as_ref()
            .unwrap();
        for z in 0..16 {
            for x in 0..16 {
                assert_eq!(ocean_floor.first_available(x, z).unwrap(), 320);
                assert_eq!(world_surface.first_available(x, z).unwrap(), 320);
            }
        }
    }


    #[test]
    fn fill_noise_non_opaque_default_lowers_ocean_floor_like_per_block() {
        // The torch (id 4) is opaque for WorldSurfaceWg (!is_air) but not for
        // OceanFloorWg (it does not block motion). Writing it over the stone
        // that set the ocean floor must lower that map, as the per-block
        // top-down update does at `first_available - 1`; the solid-run path
        // updated only the run's top and left the stale height behind.
        let registry = test_registry();
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), 0, 16, &registry, Properties).unwrap();
        chunk.set_block_raw(0, 5, 0, BlockStateId(2)).unwrap();
        chunk
            .prime_heightmaps(&[HeightmapType::OceanFloorWg, HeightmapType::WorldSurfaceWg])
            .unwrap();
        let ocean = |chunk: &TerrainChunk<'_, Properties>| {
            chunk.heightmaps[HeightmapType::OceanFloorWg as usize]
                .as_ref()
                .unwrap()
                .first_available(0, 0)
                .unwrap()
        };
        assert_eq!(ocean(&chunk), 6);

        let volume = DensityVolume::new([16, 16, 16], [0, 0, 0], [1, 1, 1]).unwrap();
        let sampler = ConstantSampler(1.0);
        let mut context = SamplerContext::sparse();
        let mut aquifer = DisabledAquifer::new(TestPicker, BlockStateId(0));
        fill_noise(
            &mut chunk,
            volume,
            &sampler,
            &mut context,
            &mut aquifer,
            BlockStateId(4),
        )
        .unwrap();

        assert_eq!(chunk.block(0, 15, 0), BlockStateId(4));
        assert_eq!(chunk.block(0, 5, 0), BlockStateId(4));
        assert_eq!(chunk.blocks.non_air[0], 4096);
        // Lowered past the replaced stone, exactly as per-block updates leave
        // it; the world surface still rises to the top of the fill.
        assert_eq!(ocean(&chunk), 0);
        let world_surface = chunk.heightmaps[HeightmapType::WorldSurfaceWg as usize]
            .as_ref()
            .unwrap();
        assert_eq!(world_surface.first_available(0, 0).unwrap(), 16);
        assert_eq!(world_surface.first_available(1, 1).unwrap(), 16);
    }

    #[test]
    #[ignore = "benchmark"]
    fn benchmark_fill_noise() {
        use std::time::Instant;
        let registry = test_registry();

        let volume = DensityVolume::new([16, 384, 16], [0, -64, 0], [1, 1, 1]).unwrap();
        let sampler = ConstantSampler(1.0);
        let mut context = SamplerContext::sparse();

        let iters = 50;
        let start = Instant::now();
        for _ in 0..iters {
            let mut chunk =
                TerrainChunk::new(ChunkPos::new(0, 0), -64, 384, &registry, Properties).unwrap();
            let mut aquifer = DisabledAquifer::new(TestPicker, BlockStateId(0));
            fill_noise(
                &mut chunk,
                volume,
                &sampler,
                &mut context,
                &mut aquifer,
                BlockStateId(2),
            )
            .unwrap();
        }
        let elapsed = start.elapsed();
        println!(
            "benchmark_fill_noise ({} chunks, 384 height): {:?} total, {:.2} ms/chunk",
            iters,
            elapsed,
            elapsed.as_secs_f64() * 1000.0 / iters as f64
        );
    }

    #[test]
    fn release_scratch_inside_fill_noise_callback_does_not_panic() {
        struct ReleasingAquifer {
            released: usize,
        }
        impl TerrainAquifer for ReleasingAquifer {
            fn compute_substance(
                &mut self,
                _: &mut SamplerContext,
                _: [i32; 3],
                _: f64,
            ) -> Result<Option<BlockStateId>, AquiferError> {
                release_scratch();
                self.released += 1;
                Ok(None)
            }
            fn should_schedule_fluid_update(&self) -> bool {
                false
            }
        }

        let registry = test_registry();
        let volume = DensityVolume::new([16, 16, 16], [0, 0, 0], [1, 1, 1]).unwrap();
        let sampler = ConstantSampler(-1.0);
        let mut context = SamplerContext::sparse();
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), 0, 16, &registry, Properties).unwrap();
        let mut aquifer = ReleasingAquifer { released: 0 };
        fill_noise(
            &mut chunk,
            volume,
            &sampler,
            &mut context,
            &mut aquifer,
            BlockStateId(2),
        )
        .unwrap();
        assert!(aquifer.released > 0);
        // Once fill_noise finishes, a subsequent release_scratch drops the retained buffer.
        release_scratch();
        let cap_after = SCRATCH_DENSITY.with_borrow(|scratch| scratch.capacity());
        assert_eq!(cap_after, 0);
    }

    #[test]
    fn fill_solid_run_crosses_sections_and_counts_only_new_non_air() {
        let registry = test_registry();
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), 0, 32, &registry, Properties).unwrap();
        let stone = BlockStateId(2);
        // y 20 down to y 9: crosses the section boundary at y 16.
        assert_eq!(chunk.fill_solid_run(3, 20, 5, 12, stone).unwrap(), 12);
        for y in 9..=20 {
            assert_eq!(chunk.block(3, y, 5), stone, "y {y}");
        }
        assert_eq!(chunk.block(3, 8, 5), BlockStateId(0));
        assert_eq!(chunk.block(3, 21, 5), BlockStateId(0));
        assert_eq!(chunk.filled_sections().collect::<Vec<_>>(), vec![0, 1]);
        assert_eq!(chunk.highest_filled_section_index(), Some(1));
        // Rewriting the same run adds no non-air blocks.
        assert_eq!(chunk.fill_solid_run(3, 20, 5, 12, stone).unwrap(), 0);
    }

    #[test]
    fn fill_solid_run_rejects_out_of_chunk_run_without_partial_write() {
        let registry = test_registry();
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), 0, 32, &registry, Properties).unwrap();
        let stone = BlockStateId(2);
        // y 20 down 25 blocks reaches y -4, below the chunk: nothing at all
        // may be written, including the in-chunk upper part.
        assert!(matches!(
            chunk.fill_solid_run(3, 20, 5, 25, stone),
            Err(TerrainError::OutsideBuildHeight)
        ));
        assert_eq!(chunk.filled_sections().count(), 0);
        for y in 0..32 {
            assert_eq!(chunk.block(3, y, 5), BlockStateId(0), "y {y}");
        }
        // An air-family run over solid blocks empties the sections again:
        // their non-air counts must fall, not stay at the stone count.
        assert_eq!(chunk.fill_solid_run(3, 20, 5, 12, stone).unwrap(), 12);
        assert_eq!(chunk.fill_solid_run(3, 20, 5, 12, BlockStateId(0)).unwrap(), 0);
        assert_eq!(chunk.filled_sections().count(), 0);
        assert_eq!(chunk.highest_filled_section_index(), None);
        assert_eq!(chunk.fill_solid_run(3, 20, 5, 12, stone).unwrap(), 12);
        // Void air (id 1) is air-family too.
        assert_eq!(chunk.fill_solid_run(3, 20, 5, 12, BlockStateId(1)).unwrap(), 0);
        assert_eq!(chunk.filled_sections().count(), 0);
        assert_eq!(chunk.block(3, 20, 5), BlockStateId(0));
    }

    #[test]
    fn fill_solid_run_over_air_family_variant_counts_the_new_block() {
        // Regression: `fill_run` counts additions from the default air
        // state only, so a solid run overwriting a stored void-air cell
        // added nothing to the section's non-air count and the section
        // kept reading as empty, hiding the stone just written.
        let registry = test_registry();
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), 0, 32, &registry, Properties).unwrap();
        let stone = BlockStateId(2);
        chunk.set_block_raw(3, 20, 5, BlockStateId(1)).unwrap();
        chunk.set_block_raw(3, 9, 5, BlockStateId(1)).unwrap();
        assert_eq!(chunk.filled_sections().count(), 0);
        // A variant elsewhere in the section does not change the count of
        // a run over plain air in another column.
        assert_eq!(chunk.fill_solid_run(4, 20, 5, 1, stone).unwrap(), 1);
        assert_eq!(chunk.block(4, 20, 5), stone);
        // y 20 down to y 9 crosses a section boundary and overwrites both
        // void-air cells: all 12 blocks are new non-air.
        assert_eq!(chunk.fill_solid_run(3, 20, 5, 12, stone).unwrap(), 12);
        for y in 9..=20 {
            assert_eq!(chunk.block(3, y, 5), stone, "y {y}");
        }
        assert_eq!(chunk.blocks.non_air, vec![7, 6]);
        assert_eq!(chunk.blocks.air_variants, vec![0, 0]);
        assert_eq!(chunk.filled_sections().collect::<Vec<_>>(), vec![0, 1]);
        // Rewriting the same run adds nothing, and clearing it with void
        // air then refilling counts every block again.
        assert_eq!(chunk.fill_solid_run(3, 20, 5, 12, stone).unwrap(), 0);
        assert_eq!(chunk.fill_solid_run(3, 20, 5, 12, BlockStateId(1)).unwrap(), 0);
        assert_eq!(chunk.blocks.air_variants, vec![7, 5]);
        assert_eq!(chunk.fill_solid_run(3, 20, 5, 12, stone).unwrap(), 12);
        assert_eq!(chunk.blocks.non_air, vec![7, 6]);
        assert_eq!(chunk.block(3, 20, 5), stone);
    }

    #[test]
    fn scan_column_and_column_runs_agree_with_block_reads() {
        let registry = test_registry();
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), 0, 32, &registry, Properties).unwrap();
        let stone = BlockStateId(2);
        chunk.set_block_raw(1, 10, 2, stone).unwrap();
        // Walking down through air stops on the stone.
        assert_eq!(
            chunk.scan_column([1, 15, 2], -1, 16, |state| state == BlockStateId(0)),
            10
        );
        // Walking up from below with a short limit runs out of steps.
        assert_eq!(
            chunk.scan_column([1, 0, 2], 1, 5, |state| state == BlockStateId(0)),
            5
        );
        let mut runs = Vec::new();
        chunk.column_runs(1, 2, 8, 12, |state, count| runs.push((state, count)));
        // A mixed section's equal neighbours are one maximal run.
        assert_eq!(
            runs,
            vec![(BlockStateId(0), 2), (stone, 1), (BlockStateId(0), 2)]
        );
    }

    #[test]
    fn scan_column_tests_outside_build_height_once_per_run() {
        // Regression: the void-air stretch outside the chunk was walked one
        // block (and one `keep` call) at a time, unlike an all-air section.
        // `keep` depends only on the state, so each outside stretch is one
        // run; the stopping y must stay exactly where the per-block walk
        // stopped.
        use std::cell::Cell;
        let registry = test_registry();
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), 0, 32, &registry, Properties).unwrap();
        chunk.set_block_raw(1, 10, 2, BlockStateId(2)).unwrap();
        let calls = Cell::new(0usize);
        let keep = || {
            |state: BlockStateId| {
                calls.set(calls.get() + 1);
                state != BlockStateId(2)
            }
        };
        // Down from far above the chunk: one void run (y 100..=32), one
        // all-air section (31..=16), then the mixed section block by block
        // (15..=11 air, refused at the stone on 10).
        assert_eq!(chunk.scan_column([1, 100, 2], -1, 200, keep()), 10);
        assert_eq!(calls.get(), 1 + 1 + 6);
        // Refused void air stops at the first outside block, as before.
        assert_eq!(
            chunk.scan_column([1, 100, 2], -1, 200, |state| state != BlockStateId(1)),
            100
        );
        // Up from below an empty chunk, through both sections and out the
        // top: void, section, section, void — four tests for 100 blocks.
        let empty =
            TerrainChunk::new(ChunkPos::new(0, 0), 0, 32, &registry, Properties).unwrap();
        calls.set(0);
        assert_eq!(empty.scan_column([3, -50, 2], 1, 100, keep()), 50);
        assert_eq!(calls.get(), 4);
        // Heading away from the chunk never re-enters it: one void run
        // consumes the whole limit in either direction.
        calls.set(0);
        assert_eq!(empty.scan_column([3, -5, 2], -1, 40, keep()), -45);
        assert_eq!(empty.scan_column([3, 40, 2], 1, 40, keep()), 80);
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn scan_column_tests_uniform_section_once_per_run() {
        // Regression: a one-state section was walked one block (one palette
        // decode and one `keep` call) at a time, unlike an all-air section
        // and unlike `column_runs`. `keep` depends only on the state, so
        // each uniform run is one test; the stopping y must stay exactly
        // where the per-block walk stopped.
        use std::cell::Cell;
        let registry = test_registry();
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), 0, 32, &registry, Properties).unwrap();
        let stone = BlockStateId(2);
        // Fill the upper section (y 16..=31) solid in every column so it
        // collapses to one state; the lower section stays mixed.
        for z in 0..16 {
            for x in 0..16 {
                assert_eq!(chunk.fill_solid_run(x, 31, z, 16, stone).unwrap(), 16);
            }
        }
        chunk.set_block_raw(1, 10, 2, stone).unwrap();
        assert_eq!(chunk.blocks.sections[1].uniform_state(), Some(stone));
        assert_eq!(chunk.blocks.non_air[1], 4096);
        let calls = Cell::new(0usize);
        let keep_stone = || {
            |state: BlockStateId| {
                calls.set(calls.get() + 1);
                state == stone
            }
        };
        // Down through the uniform section (one test), then the mixed
        // section refuses at its first air block, y 15.
        assert_eq!(chunk.scan_column([1, 31, 2], -1, 32, keep_stone()), 15);
        assert_eq!(calls.get(), 2);
        // Up through the whole uniform section: one test for 16 blocks.
        calls.set(0);
        assert_eq!(chunk.scan_column([1, 16, 2], 1, 16, keep_stone()), 32);
        assert_eq!(calls.get(), 1);
        // A limit ending inside the uniform section is still one test and
        // lands exactly `limit` blocks from the start.
        calls.set(0);
        assert_eq!(chunk.scan_column([1, 20, 2], -1, 3, keep_stone()), 17);
        assert_eq!(calls.get(), 1);
        // Refused uniform state stops at the first block, as before.
        calls.set(0);
        assert_eq!(
            chunk.scan_column([1, 31, 2], -1, 32, |state| {
                calls.set(calls.get() + 1);
                state == BlockStateId(0)
            }),
            31
        );
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn column_runs_coalesces_outside_build_height_into_one_run() {
        // Regression: the void-air stretch outside the chunk was visited
        // one block at a time, unlike an all-air section, so a range
        // reaching far past the build height cost a visit per void block.
        // The visited states and counts must stay exactly the per-block
        // walk's, only grouped.
        let registry = test_registry();
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), 0, 32, &registry, Properties).unwrap();
        chunk.set_block_raw(1, 10, 2, BlockStateId(2)).unwrap();
        let mut runs = Vec::new();
        chunk.column_runs(1, 2, -100, 100, |state, count| runs.push((state, count)));
        // Void below (-100..=-1), the mixed section's air and stone
        // (0..=15), its trailing air merged with the all-air section
        // (11..=31), void above (32..=100): 5 visits for 201 blocks.
        assert_eq!(
            runs,
            vec![
                (BlockStateId(1), 100),
                (BlockStateId(0), 10),
                (BlockStateId(2), 1),
                (BlockStateId(0), 21),
                (BlockStateId(1), 69),
            ]
        );
        assert_eq!(runs.iter().map(|&(_, count)| count).sum::<usize>(), 201);
        // A range entirely outside the chunk is a single void run on
        // either side, however far out it reaches.
        for (low, high, count) in [(-50, -40, 11), (40, 50, 11), (i32::MAX - 4, i32::MAX, 5)] {
            let mut runs = Vec::new();
            chunk.column_runs(1, 2, low, high, |state, count| runs.push((state, count)));
            assert_eq!(runs, vec![(BlockStateId(1), count)], "{low}..={high}");
        }
    }

    #[test]
    fn column_runs_visits_maximal_runs_across_mixed_sections() {
        // Regression: a mixed section was visited one block at a time, so
        // a column of solid stone under the surface cost a visit (and the
        // caller's per-visit work) per block, and equal runs meeting at a
        // section boundary were visited twice. The expanded runs must stay
        // exactly the per-block reads, only grouped maximally.
        let registry = test_registry();
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), 0, 32, &registry, Properties).unwrap();
        let stone = BlockStateId(2);
        for y in (2..=9).chain(11..=20) {
            chunk.set_block_raw(1, y, 2, stone).unwrap();
        }
        chunk.set_block_raw(1, 10, 2, BlockStateId(4)).unwrap();
        let mut runs = Vec::new();
        chunk.column_runs(1, 2, 0, 31, |state, count| runs.push((state, count)));
        // The stone run y 11..=20 crosses the section boundary at y 16
        // and is still one visit; no two neighbouring runs share a state.
        assert_eq!(
            runs,
            vec![
                (BlockStateId(0), 2),
                (stone, 8),
                (BlockStateId(4), 1),
                (stone, 10),
                (BlockStateId(0), 11),
            ]
        );
        let mut y = 0;
        for (state, count) in runs {
            for _ in 0..count {
                assert_eq!(chunk.block(1, y, 2), state, "y {y}");
                y += 1;
            }
        }
        assert_eq!(y, 32);
        // An empty range visits nothing; a one-block range visits it once.
        let mut runs = Vec::new();
        chunk.column_runs(1, 2, 10, 9, |state, count| runs.push((state, count)));
        assert!(runs.is_empty());
        chunk.column_runs(1, 2, 10, 10, |state, count| runs.push((state, count)));
        assert_eq!(runs, vec![(BlockStateId(4), 1)]);
    }

    #[test]
    fn fill_noise_rejects_volume_outside_chunk_and_unknown_default() {
        let registry = test_registry();
        let sampler = ConstantSampler(1.0);
        let mut context = SamplerContext::sparse();
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), 0, 16, &registry, Properties).unwrap();
        let mut aquifer = DisabledAquifer::new(TestPicker, BlockStateId(0));
        // Volume belongs to chunk (1, 0), not this chunk.
        let shifted = DensityVolume::new([16, 16, 16], [16, 0, 0], [1, 1, 1]).unwrap();
        assert!(matches!(
            fill_noise(
                &mut chunk,
                shifted,
                &sampler,
                &mut context,
                &mut aquifer,
                BlockStateId(2),
            ),
            Err(TerrainError::InvalidVolume)
        ));
        // Default block outside the registry is rejected before any write.
        let volume = DensityVolume::new([16, 16, 16], [0, 0, 0], [1, 1, 1]).unwrap();
        assert!(matches!(
            fill_noise(
                &mut chunk,
                volume,
                &sampler,
                &mut context,
                &mut aquifer,
                BlockStateId(99),
            ),
            Err(TerrainError::InvalidVolume)
        ));
        assert_eq!(chunk.filled_sections().count(), 0);
    }

    #[test]
    fn air_write_clears_stored_air_family_variant_in_empty_section() {
        // Regression: the empty-section air shortcut skipped the write
        // entirely, leaving a stored void-air cell in place. Reads collapse
        // it to air while the section counts empty, but a later non-air
        // block in the section exposed the void air again instead of the
        // air that was written over it.
        let registry = test_registry();
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), 0, 32, &registry, Properties).unwrap();
        chunk.set_block_raw(0, 5, 0, BlockStateId(1)).unwrap();
        assert_eq!(chunk.block(0, 5, 0), BlockStateId(0));
        chunk.set_block_worldgen(0, 5, 0, BlockStateId(0)).unwrap();
        chunk.set_block_raw(1, 5, 0, BlockStateId(2)).unwrap();
        assert_eq!(chunk.block(0, 5, 0), BlockStateId(0));

        // The column path has the same shortcut and the same obligation.
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), 0, 32, &registry, Properties).unwrap();
        chunk.set_block_raw(0, 5, 0, BlockStateId(1)).unwrap();
        chunk
            .prime_heightmaps(&[HeightmapType::WorldSurfaceWg, HeightmapType::OceanFloorWg])
            .unwrap();
        let mut bounds = chunk.worldgen_column_bounds(0, 0);
        assert!(bounds.is_some());
        chunk
            .set_block_worldgen_column(0, 5, 0, BlockStateId(0), &mut bounds)
            .unwrap();
        chunk.set_block_raw(1, 5, 0, BlockStateId(2)).unwrap();
        assert_eq!(chunk.block(0, 5, 0), BlockStateId(0));
    }

    #[test]
    fn air_write_to_uniform_air_section_still_primes_stage_heightmaps() {
        // Regression: the uniform-air shortcut returned before priming, so
        // the stage's heightmaps stayed missing after an air write that
        // changed no block, unlike every other in-height write.
        let registry = test_registry();
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), 0, 32, &registry, Properties).unwrap();
        chunk.set_generation_stage(PreLightChunkStage::Terrain);
        assert!(!PreLightChunkStage::Terrain.heightmaps().is_empty());
        for &kind in PreLightChunkStage::Terrain.heightmaps() {
            assert!(chunk.heightmap(kind).is_none());
        }
        // Raw terrain the primed maps must reflect, in the lower section;
        // the air write lands in the still-uniform upper section.
        chunk.set_block_raw(1, 10, 1, BlockStateId(2)).unwrap();
        assert_eq!(
            chunk
                .set_block_worldgen(0, 20, 0, BlockStateId(0))
                .unwrap(),
            BlockStateId(0)
        );
        for &kind in PreLightChunkStage::Terrain.heightmaps() {
            let map = chunk.heightmap(kind).expect("stage heightmap primed");
            assert_eq!(map.first_available(0, 0).unwrap(), 0, "kind {}", kind as usize);
            assert_eq!(map.first_available(1, 1).unwrap(), 11, "kind {}", kind as usize);
        }
    }

    #[test]
    fn fill_noise_nan_density_is_decided_by_aquifer_not_air_skip() {
        // Regression: `air_above_y` only promises air for non-positive
        // densities, but a NaN (neither `> 0.0` nor `<= 0.0`) above the
        // level took the air-skip run and the aquifer was never asked,
        // unlike the same NaN at or below the level.
        struct CountingAquifer {
            calls: usize,
        }
        impl TerrainAquifer for CountingAquifer {
            fn compute_substance(
                &mut self,
                _: &mut SamplerContext,
                _: [i32; 3],
                density: f64,
            ) -> Result<Option<BlockStateId>, AquiferError> {
                self.calls += 1;
                // Stone for every density it is actually asked about, so a
                // skipped block is visible as the air it stayed.
                let _ = density;
                Ok(Some(BlockStateId(2)))
            }
            fn should_schedule_fluid_update(&self) -> bool {
                false
            }
            fn air_above_y(&self) -> Option<i32> {
                Some(0)
            }
        }
        let registry = test_registry();
        let volume = DensityVolume::new([16, 16, 16], [0, 0, 0], [1, 1, 1]).unwrap();
        let mut context = SamplerContext::sparse();

        // NaN everywhere: no block may be skipped, above the level included.
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), 0, 16, &registry, Properties).unwrap();
        let mut aquifer = CountingAquifer { calls: 0 };
        fill_noise(
            &mut chunk,
            volume,
            &ConstantSampler(f32::NAN),
            &mut context,
            &mut aquifer,
            BlockStateId(2),
        )
        .unwrap();
        assert_eq!(aquifer.calls, 4096);
        assert_eq!(chunk.block(0, 15, 0), BlockStateId(2));
        assert_eq!(chunk.blocks.non_air[0], 4096);

        // Non-positive above the level still takes the skip run: only the
        // y == 0 layer, at the level, reaches the aquifer.
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), 0, 16, &registry, Properties).unwrap();
        let mut aquifer = CountingAquifer { calls: 0 };
        fill_noise(
            &mut chunk,
            volume,
            &ConstantSampler(-1.0),
            &mut context,
            &mut aquifer,
            BlockStateId(2),
        )
        .unwrap();
        assert_eq!(aquifer.calls, 256);
        assert_eq!(chunk.block(0, 0, 0), BlockStateId(2));
        assert_eq!(chunk.block(0, 1, 0), BlockStateId(0));
        assert_eq!(chunk.blocks.non_air[0], 256);
    }

    #[test]
    fn set_block_raw_rewriting_same_state_keeps_counts() {
        // Guards the same-state shortcut in `set_block_raw`: rewriting the
        // held state returns it and moves neither count, for a solid block
        // and for a stored air-family variant alike.
        let registry = test_registry();
        let mut chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), 0, 32, &registry, Properties).unwrap();
        chunk.set_block_raw(1, 10, 1, BlockStateId(2)).unwrap();
        chunk.set_block_raw(2, 10, 1, BlockStateId(1)).unwrap();
        assert_eq!(chunk.blocks.non_air, vec![1, 0]);
        assert_eq!(chunk.blocks.air_variants, vec![1, 0]);
        assert_eq!(
            chunk.set_block_raw(1, 10, 1, BlockStateId(2)).unwrap(),
            BlockStateId(2)
        );
        assert_eq!(
            chunk.set_block_raw(2, 10, 1, BlockStateId(1)).unwrap(),
            BlockStateId(1)
        );
        assert_eq!(chunk.blocks.non_air, vec![1, 0]);
        assert_eq!(chunk.blocks.air_variants, vec![1, 0]);
    }
}
