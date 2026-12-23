//! Exclusive bulk access to resident sections, bypassing chunk heightmap writes.
//!
//! Horizon copy: this is `BulkSectionAccess` harmonized to Bedrock's resident
//! terrain. The acquired-section cache is keyed by the packed section
//! position and the most recent section is kept separately, exactly as the
//! Java body does; reads outside the vertical range answer air, writes there
//! are dropped, and section reads/writes touch section storage only (no
//! heightmap, POI, light or neighbor effects). Rust sections carry no
//! acquire/release reference count, so `close` only drops the cache.
//!
//! Production worlds that own a [`TerrainRegion`] embed a
//! [`BulkSectionCache`] and delegate their section reads/writes here, so this
//! module is the single owner of resident bulk-section output;
//! [`TerrainBulkAccess`] is the borrowing face for a caller that holds the
//! region itself. Write permissions (write zone, upgrade height, full-chunk
//! policy) stay with the owning world, as in vanilla: `BulkSectionAccess`
//! itself checks none of them.
use super::{
    feature_region::{RegionError, TerrainRegion},
    placement::{PlacementContext, PlacementQueryError},
    terrain::{TerrainBlockStates, TerrainError},
};
use crate::{heightmap::HeightmapType, registry::BlockStateId};
use horizon_core::{
    fast_hash::FxHashMap,
    position::{BlockPos, SectionPos},
};

/// The acquired-section cache of one bulk access, without the region: worlds
/// that own their region embed this and pass the region to each call. A cache
/// is bound to the first region it resolves against (its vertical range and
/// air state are read from that region) until [`BulkSectionCache::close`]
/// releases it; only then may it be reused against another region.
#[derive(Default)]
pub struct BulkSectionCache {
    /// `(min_y, height, air)` from the bound region.
    bounds: Option<(i32, i32, BlockStateId)>,
    /// Acquired sections by packed section key. FxHash, not a tree map:
    /// alternating-section accesses (ore veins, structure processors)
    /// miss the one-entry `last` cache and land here every time, and
    /// nothing iterates this map, so bucket order carries no meaning.
    acquired: FxHashMap<i64, SectionPos>,
    last: Option<(i64, SectionPos)>,
}

impl BulkSectionCache {
    pub fn new() -> Self {
        Self::default()
    }

    fn ensure<B: TerrainBlockStates>(
        &mut self,
        region: &TerrainRegion<'_, B>,
    ) -> Result<(i32, i32, BlockStateId), RegionError> {
        if let Some(bounds) = self.bounds {
            return Ok(bounds);
        }
        let first = region.chunks().next().ok_or(RegionError::InvalidChunks)?;
        let bounds = (
            first.min_y(),
            first.height(),
            first
                .registry()
                .default_state("minecraft:air")
                .ok_or(RegionError::InvalidChunks)?,
        );
        self.bounds = Some(bounds);
        Ok(bounds)
    }

    fn resolve<B: TerrainBlockStates>(
        &mut self,
        region: &TerrainRegion<'_, B>,
        position: [i32; 3],
    ) -> Result<Option<SectionPos>, RegionError> {
        let (min_y, height, _) = self.ensure(region)?;
        // Resident storage sections start at `min_y`, which need not be
        // section-aligned: the section index is `(y - min_y) >> 4`, not
        // `section_y - (min_y >> 4)`. The latter admitted writes below
        // `min_y` into the first section (overwriting a higher cell that
        // shares its local index) and dropped the top of the range.
        // A trailing partial section has no storage, so it is outside too.
        let dy = position[1].wrapping_sub(min_y) as u32;
        let index = (dy >> 4) as i32;
        if dy >= height as u32 || index >= height / 16 {
            return Ok(None);
        }
        let at = BlockPos::new(position[0], position[1], position[2]).section();
        // Normalize the cached section's Y to the storage index so every
        // position in one resident section acquires the same section.
        // `SectionPos::new` is crate-private to horizon-core in
        // production; the public fields spell the identical value.
        let section = SectionPos {
            x: at.x,
            y: (min_y >> 4).wrapping_add(index),
            z: at.z,
        };
        let key = section.pack();
        if let Some((last, section)) = self.last
            && last == key
        {
            return Ok(Some(section));
        }
        let cached = if let Some(cached) = self.acquired.get(&key) {
            *cached
        } else {
            // Missing chunks do not enter the cache. Preserve packed-key
            // aliasing at coordinates beyond the signed section-coordinate
            // bit width: an aliased position resolves to the section first
            // acquired under its key, resident or not at its own chunk.
            region.chunk(section.x, section.z)?;
            self.acquired.insert(key, section);
            section
        };
        self.last = Some((key, cached));
        Ok(Some(cached))
    }

    /// `BulkSectionAccess.getSection(pos) != null`; acquires the section.
    pub fn has_section<B: TerrainBlockStates>(
        &mut self,
        region: &TerrainRegion<'_, B>,
        position: [i32; 3],
    ) -> Result<bool, RegionError> {
        Ok(self.resolve(region, position)?.is_some())
    }

    pub fn acquired_section_count(&self) -> usize {
        self.acquired.len()
    }

    /// `BulkSectionAccess.close`: release every acquired section. Resident
    /// sections have no reference count to drop, so this only clears the
    /// cache; a later call re-acquires.
    pub fn close(&mut self) {
        self.acquired.clear();
        self.last = None;
        // Release the region binding too: keeping the first region's
        // bounds would silently drop or misplace accesses against a
        // later region with a different vertical range.
        self.bounds = None;
    }

    /// Direct section read: `None` outside the vertical range, and cave/void
    /// air is retained in an otherwise all-air section (the chunk-level read
    /// collapses it to air; the section does not).
    pub fn section_block<B: TerrainBlockStates>(
        &mut self,
        region: &TerrainRegion<'_, B>,
        position: [i32; 3],
    ) -> Result<Option<BlockStateId>, RegionError> {
        let Some(section) = self.resolve(region, position)? else {
            return Ok(None);
        };
        let (min_y, _, _) = self.ensure(region)?;
        let index = section.y.wrapping_sub(min_y >> 4) as usize;
        let pos = BlockPos::new(position[0], position[1], position[2]);
        region
            .chunk(section.x, section.z)?
            .section(index)
            .ok_or(RegionError::InvalidChunks)?
            .get(pos.section_index())
            .map(Some)
            .map_err(|e| TerrainError::from(e).into())
    }

    /// `BulkSectionAccess.getBlockState`: air outside the vertical range,
    /// without a chunk lookup there.
    pub fn block<B: TerrainBlockStates>(
        &mut self,
        region: &TerrainRegion<'_, B>,
        position: [i32; 3],
    ) -> Result<BlockStateId, RegionError> {
        let (_, _, air) = self.ensure(region)?;
        Ok(self.section_block(region, position)?.unwrap_or(air))
    }

    /// `BulkSectionAccess.setBlockState`: raw section mutation only, dropped
    /// outside the vertical range. The write lands in the acquired section,
    /// so a packed-key alias writes the cached chunk at the position's local
    /// coordinates. Returns the previous state, or `None` when dropped.
    pub fn set_block<B: TerrainBlockStates>(
        &mut self,
        region: &mut TerrainRegion<'_, B>,
        position: [i32; 3],
        state: BlockStateId,
    ) -> Result<Option<BlockStateId>, RegionError> {
        let Some(section) = self.resolve(region, position)? else {
            return Ok(None);
        };
        // X/Z land in the acquired (possibly packed-key-aliased) chunk at
        // the position's local coordinates; Y stays the position's own,
        // because resident section storage is indexed from `min_y`, not
        // from the section-aligned origin.
        let at = [
            section.min_block_x().wrapping_add(position[0] & 15),
            position[1],
            section.min_block_z().wrapping_add(position[2] & 15),
        ];
        Ok(Some(
            region
                .chunk_mut(section.x, section.z)?
                .set_block_raw(at[0], at[1], at[2], state)?,
        ))
    }
}

/// Borrowing bulk access over one resident region, for callers that hold the
/// region rather than embedding a [`BulkSectionCache`] in their world.
pub struct TerrainBulkAccess<'a, 'r, B: TerrainBlockStates> {
    region: &'a mut TerrainRegion<'r, B>,
    cache: BulkSectionCache,
}

impl<'a, 'r, B: TerrainBlockStates> TerrainBulkAccess<'a, 'r, B> {
    pub fn new(region: &'a mut TerrainRegion<'r, B>) -> Result<Self, RegionError> {
        let mut cache = BulkSectionCache::new();
        cache.ensure(region)?;
        Ok(Self { region, cache })
    }

    pub fn has_section(&mut self, position: [i32; 3]) -> Result<bool, RegionError> {
        self.cache.has_section(self.region, position)
    }

    pub fn acquired_section_count(&self) -> usize {
        self.cache.acquired_section_count()
    }

    pub fn close(&mut self) {
        self.cache.close();
    }

    pub fn section_block(
        &mut self,
        position: [i32; 3],
    ) -> Result<Option<BlockStateId>, RegionError> {
        self.cache.section_block(self.region, position)
    }

    /// Direct section reads retain cave/void air in otherwise all-air
    /// sections. Positions outside the vertical range return AIR without a
    /// chunk lookup.
    pub fn block(&mut self, position: [i32; 3]) -> Result<BlockStateId, RegionError> {
        self.cache.block(self.region, position)
    }

    /// Raw section mutation: no chunk heightmap, POI, light or neighbor
    /// effects. The caller is responsible for checking the region's write
    /// permissions.
    pub fn set_block(
        &mut self,
        position: [i32; 3],
        state: BlockStateId,
    ) -> Result<Option<BlockStateId>, RegionError> {
        self.cache.set_block(self.region, position, state)
    }

    /// The chunk-level read, for callers mixing bulk writes with ordinary
    /// region queries: all-air sections collapse to air here.
    pub fn world_block(&self, position: [i32; 3]) -> Result<BlockStateId, RegionError> {
        self.region.block(position)
    }

    pub fn height(
        &mut self,
        kind: HeightmapType,
        x: i32,
        z: i32,
    ) -> Result<i32, PlacementQueryError> {
        self.region.height(kind, x, z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heightmap::HeightmapState;
    use crate::registry::BlockRegistry;
    use crate::worldgen::anchor::WorldGenerationContext;
    use crate::worldgen::terrain::TerrainChunk;
    use horizon_core::{nbt::Tag, position::ChunkPos};

    const AIR: BlockStateId = BlockStateId(0);
    const CAVE_AIR: BlockStateId = BlockStateId(1);
    const STONE: BlockStateId = BlockStateId(3);

    #[derive(Clone, Copy)]
    struct State(u32);
    impl HeightmapState for State {
        fn is_air(self) -> bool {
            self.0 < 3
        }
        fn is_air_block(self) -> bool {
            self.0 == 0
        }
        fn has_fluid(self) -> bool {
            false
        }
        fn blocks_motion_in_heightmap(self) -> bool {
            self.0 == 3
        }
        fn blocks_motion_in_heightmap_no_leaves(self) -> bool {
            self.0 == 3
        }
    }
    struct Properties;
    impl TerrainBlockStates for Properties {
        type State = State;
        fn heightmap_state(&self, id: BlockStateId) -> State {
            State(id.0)
        }
    }

    fn with_region(f: impl FnOnce(&mut TerrainRegion<'_, Properties>)) {
        with_region_bounds(0, 32, f);
    }

    fn with_region_bounds(
        min_y: i32,
        height: i32,
        f: impl FnOnce(&mut TerrainRegion<'_, Properties>),
    ) {
        let registry = BlockRegistry::from_nbt(&Tag::compound([
            ("DataVersion", Tag::Int(crate::DATA_VERSION)),
            (
                "states",
                Tag::List(vec![
                    Tag::compound([("id", Tag::String("minecraft:air".into()))]),
                    Tag::compound([("id", Tag::String("minecraft:cave_air".into()))]),
                    Tag::compound([("id", Tag::String("minecraft:void_air".into()))]),
                    Tag::compound([("id", Tag::String("minecraft:stone".into()))]),
                ]),
            ),
            (
                "defaults",
                Tag::compound([
                    ("minecraft:air", Tag::Int(0)),
                    ("minecraft:cave_air", Tag::Int(1)),
                    ("minecraft:void_air", Tag::Int(2)),
                    ("minecraft:stone", Tag::Int(3)),
                ]),
            ),
        ]))
        .unwrap();
        let chunk =
            TerrainChunk::new(ChunkPos::new(0, 0), min_y, height, &registry, Properties).unwrap();
        let mut region =
            TerrainRegion::new(vec![chunk], WorldGenerationContext::new(min_y, height, 0)).unwrap();
        f(&mut region);
    }

    #[test]
    fn section_reads_retain_cave_air_and_outside_range_is_air() {
        with_region(|region| {
            let mut cache = BulkSectionCache::new();
            assert_eq!(cache.set_block(region, [2, 2, 2], CAVE_AIR).ok(), Some(Some(AIR)));
            // The section keeps cave air; the chunk-level read collapses it.
            assert_eq!(cache.section_block(region, [2, 2, 2]).ok(), Some(Some(CAVE_AIR)));
            assert_eq!(region.block([2, 2, 2]).ok(), Some(AIR));
            // Outside the vertical range: no section, air read, dropped write.
            assert_eq!(cache.section_block(region, [2, -1, 2]).ok(), Some(None));
            assert_eq!(cache.block(region, [2, 32, 2]).ok(), Some(AIR));
            assert_eq!(cache.set_block(region, [2, 32, 2], STONE).ok(), Some(None));
            assert_eq!(cache.acquired_section_count(), 1);
        });
    }

    #[test]
    fn missing_chunks_are_not_cached_and_close_releases() {
        with_region(|region| {
            let mut cache = BulkSectionCache::new();
            assert!(matches!(
                cache.block(region, [16, 0, 0]),
                Err(RegionError::MissingChunk([1, 0]))
            ));
            assert_eq!(cache.acquired_section_count(), 0);
            assert_eq!(cache.has_section(region, [0, 0, 0]).ok(), Some(true));
            assert_eq!(cache.has_section(region, [0, 16, 0]).ok(), Some(true));
            assert_eq!(cache.acquired_section_count(), 2);
            cache.close();
            assert_eq!(cache.acquired_section_count(), 0);
            assert_eq!(cache.has_section(region, [0, 0, 0]).ok(), Some(true));
            assert_eq!(cache.acquired_section_count(), 1);
        });
    }

    #[test]
    fn packed_key_alias_writes_the_acquired_section() {
        with_region(|region| {
            let mut cache = BulkSectionCache::new();
            assert_eq!(cache.set_block(region, [1, 1, 1], STONE).ok(), Some(Some(AIR)));
            // Section x differs by the packed key's 22-bit period, so this
            // position aliases the acquired section at chunk (0, 0) even
            // though its own chunk is not resident.
            let alias = [(1 << 22) * 16 + 1, 1, 1];
            assert_eq!(cache.block(region, alias).ok(), Some(STONE));
            assert_eq!(cache.set_block(region, alias, AIR).ok(), Some(Some(STONE)));
            assert_eq!(region.block([1, 1, 1]).ok(), Some(AIR));
            assert_eq!(cache.acquired_section_count(), 1);
        });
    }

    #[test]
    fn unaligned_min_y_uses_resident_storage_bounds() {
        with_region_bounds(-60, 32, |region| {
            let mut cache = BulkSectionCache::new();
            // Below min_y but inside its aligned section: dropped, and it
            // must not overwrite the cell sharing its local index (y=-48).
            assert_eq!(cache.set_block(region, [1, -64, 1], STONE).ok(), Some(None));
            assert_eq!(region.block([1, -48, 1]).ok(), Some(AIR));
            assert_eq!(cache.block(region, [1, -64, 1]).ok(), Some(AIR));
            // Both ends of the resident range are reachable, in the same
            // cells the chunk-level read sees.
            assert_eq!(cache.set_block(region, [1, -60, 1], STONE).ok(), Some(Some(AIR)));
            assert_eq!(cache.set_block(region, [1, -29, 1], STONE).ok(), Some(Some(AIR)));
            assert_eq!(region.block([1, -60, 1]).ok(), Some(STONE));
            assert_eq!(region.block([1, -29, 1]).ok(), Some(STONE));
            assert_eq!(cache.block(region, [1, -28, 1]).ok(), Some(AIR));
            assert_eq!(cache.acquired_section_count(), 2);
            // After close the cache rebinds to another region's bounds
            // instead of keeping this region's vertical range.
            cache.close();
            with_region(|other| {
                assert_eq!(cache.set_block(other, [1, 1, 1], STONE).ok(), Some(Some(AIR)));
                assert_eq!(cache.block(other, [1, -60, 1]).ok(), Some(AIR));
            });
        });
    }

    #[test]
    fn alternating_sections_stay_acquired_across_the_cache() {
        // Sixteen sections in one column, written and read back in an
        // order that misses the one-entry last-section cache on nearly
        // every access: each section must stay acquired under its packed
        // key, and a packed-key alias must still hit the same entry
        // after the cache has grown.
        with_region_bounds(0, 256, |region| {
            let mut cache = BulkSectionCache::new();
            for section in (0..16).step_by(2).chain((1..16).step_by(2)) {
                let y = section * 16 + 1;
                assert_eq!(cache.set_block(region, [1, y, 1], STONE).ok(), Some(Some(AIR)));
            }
            assert_eq!(cache.acquired_section_count(), 16);
            for section in (0..16).rev() {
                let y = section * 16 + 1;
                assert_eq!(cache.block(region, [1, y, 1]).ok(), Some(STONE));
                assert_eq!(cache.block(region, [1, y + 1, 1]).ok(), Some(AIR));
            }
            assert_eq!(cache.acquired_section_count(), 16);
            let alias = [(1 << 22) * 16 + 1, 1, 1];
            assert_eq!(cache.block(region, alias).ok(), Some(STONE));
            assert_eq!(cache.acquired_section_count(), 16);
            cache.close();
            assert_eq!(cache.acquired_section_count(), 0);
        });
    }

    #[test]
    fn borrowing_access_delegates_to_the_cache() {
        with_region(|region| {
            let mut bulk = TerrainBulkAccess::new(region).unwrap();
            assert_eq!(bulk.set_block([0, 1, 0], STONE).ok(), Some(Some(AIR)));
            assert_eq!(bulk.block([0, 1, 0]).ok(), Some(STONE));
            assert_eq!(bulk.world_block([0, 1, 0]).ok(), Some(STONE));
            // The raw write did not touch heightmaps; priming reads storage.
            assert_eq!(bulk.height(HeightmapType::OceanFloorWg, 0, 0), Ok(2));
            assert_eq!(bulk.acquired_section_count(), 1);
            bulk.close();
            assert_eq!(bulk.acquired_section_count(), 0);
        });
    }
}
