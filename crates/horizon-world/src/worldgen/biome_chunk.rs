//! Quart-resolution biome storage and section-atomic noise-biome filling.
use crate::heightmap::{Heightmap, HeightmapError, HeightmapType};
#[cfg(test)]
use horizon_core::biome::BiomeZoom;
use horizon_core::{
    biome::noise_quart_axis,
    position::{BlockPos, ChunkPos},
};
use super::biome::BiomeId;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug)]
pub struct BiomeChunk<T> {
    position: ChunkPos,
    min_y: i32,
    height: i32,
    sections: Vec<[T; 64]>,
}
#[derive(Debug, PartialEq, Eq)]
pub enum BiomeFillError<E> {
    InvalidBounds,
    Resolve(E),
}
impl<E: std::fmt::Display> std::fmt::Display for BiomeFillError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidBounds => f.write_str("biome generation bounds are outside the chunk"),
            Self::Resolve(error) => error.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for BiomeFillError<E> {}
impl<T: Clone> BiomeChunk<T> {
    /// The heap bytes of its quart cells.
    pub fn heap_bytes(&self) -> usize {
        self.sections.capacity() * std::mem::size_of::<[T; 64]>()
    }
    /// A chunk's biome values use the same supported vertical bounds as terrain.
    /// Each section stores a dense 4×4×4 array; palette/network codecs are separate.
    pub fn new(
        position: ChunkPos,
        min_y: i32,
        height: i32,
        default: T,
    ) -> Result<Self, HeightmapError> {
        Heightmap::new(HeightmapType::WorldSurfaceWg, min_y, height)?;
        Ok(Self {
            position,
            min_y,
            height,
            sections: (0..height / 16)
                .map(|_| std::array::from_fn(|_| default.clone()))
                .collect(),
        })
    }
    /// The chunk coordinates of this biome chunk.
    #[inline]
    pub fn position(&self) -> ChunkPos {
        self.position
    }
    /// The lowest block Y stored by this biome chunk.
    #[inline]
    pub(crate) fn min_y(&self) -> i32 {
        self.min_y
    }
    /// The vertical block span stored by this biome chunk.
    #[inline]
    pub(crate) fn height(&self) -> i32 {
        self.height
    }
    pub fn section(&self, index: usize) -> Option<&[T; 64]> {
        self.sections.get(index)
    }
    /// Vanilla clamps quart Y to the chunk and wraps X/Z to the local 4×4 grid.
    /// The caller is responsible for selecting the chunk containing X/Z.
    pub fn noise_biome(&self, quart: [i32; 3]) -> &T {
        let bottom = self.min_y >> 2;
        let y = quart[1].clamp(bottom, bottom + (self.height >> 2) - 1);
        let section = ((y - bottom) >> 2) as usize;
        &self.sections[section][index(quart[0], y, quart[2])]
    }
    /// The quart Ys `noise_biome` clamps to: the lowest and the highest.
    pub fn quart_range(&self) -> (i32, i32) {
        let bottom = self.min_y >> 2;
        (bottom, bottom + (self.height >> 2) - 1)
    }
    /// Fill the sections intersecting inclusive generation bounds. Sections are
    /// visited bottom to top; each resolver sees X/Y/Z loop order. A failed
    /// section retains its previous values while earlier sections stay committed.
    /// This does not decorate the resolver with blending or below-zero retrogen.
    pub fn fill<E>(
        &mut self,
        min_y: i32,
        max_y: i32,
        mut resolve: impl FnMut([i32; 3]) -> Result<T, E>,
    ) -> Result<(), BiomeFillError<E>> {
        self.fill_using_chunk(min_y, max_y, |quart, _| resolve(quart))
    }
    /// Decorate candidate sampling with the pinned below-zero biome policy.
    /// `upgrading` is captured once for this fill, as at native resolver creation.
    /// Keys describe holder identity; unkeyed/direct values must return `None`.
    pub fn fill_with_retrogen<E>(
        &mut self,
        min_y: i32,
        max_y: i32,
        upgrading: bool,
        resolve: impl FnMut([i32; 3]) -> Result<T, E>,
        biome_key: impl Fn(&T) -> Option<&str>,
    ) -> Result<(), BiomeFillError<E>> {
        let mut resolver = crate::retrogen::RetrogenBiomeResolver::new(upgrading, resolve);
        self.fill_using_chunk(min_y, max_y, |quart, chunk| {
            resolver.sample(quart, &biome_key, |old| Ok(chunk.noise_biome(old).clone()))
        })
    }
    fn fill_using_chunk<E>(
        &mut self,
        min_y: i32,
        max_y: i32,
        mut resolve: impl FnMut([i32; 3], &Self) -> Result<T, E>,
    ) -> Result<(), BiomeFillError<E>> {
        if min_y < self.min_y || max_y >= self.min_y + self.height || min_y > max_y {
            return Err(BiomeFillError::InvalidBounds);
        }
        for section_y in (min_y >> 4)..=(max_y >> 4) {
            let section = (section_y - (self.min_y >> 4)) as usize;
            let mut values = self.sections[section].clone();
            fill_section(self.position, section_y, &mut values, |quart| {
                resolve(quart, self)
            })
            .map_err(BiomeFillError::Resolve)?;
            self.sections[section] = values;
        }
        Ok(())
    }
}
/// `LevelChunkSection.fillBiomesFromNoise`: resolve a section in x, y, z order.
pub fn fill_section<T, E>(
    position: ChunkPos,
    section_y: i32,
    values: &mut [T; 64],
    mut resolve: impl FnMut([i32; 3]) -> Result<T, E>,
) -> Result<(), E> {
    let x = position.x.wrapping_shl(4) >> 2;
    let z = position.z.wrapping_shl(4) >> 2;
    for dx in 0..4 {
        for dy in 0..4 {
            for dz in 0..4 {
                let quart = [
                    x.wrapping_add(dx),
                    section_y.wrapping_shl(2).wrapping_add(dy),
                    z.wrapping_add(dz),
                ];
                values[index(dx, dy, dz)] = resolve(quart)?;
            }
        }
    }
    Ok(())
}
fn index(x: i32, y: i32, z: i32) -> usize {
    (((y & 3) << 4) | ((z & 3) << 2) | (x & 3)) as usize
}

/// Distinct biome ids present in one or more chunks, ascending.
///
/// This is the single owner of the present-biome bitset the generator
/// (possible biomes over a 3x3 neighbourhood) and decoration
/// (`chunk_biomes`) both need; neither re-derives it locally. Ordinary
/// registry ids fit in the stack array; a sparse spill (keyed by word
/// index) keeps unusually large modded registries exact without
/// changing ascending order — and without allocating a word for every
/// id between the stack array and one far-out id, so a single corrupt
/// or modded `BiomeId(u32::MAX)` in a resident chunk cannot force a
/// ~512 MiB zeroed spill on the decoration `present_ids` path.
#[derive(Clone, Debug)]
pub struct PresentBiomeIds {
    seen: [u64; 128],
    spill: BTreeMap<usize, u64>,
    merged: Vec<u64>,
}
impl Default for PresentBiomeIds {
    fn default() -> Self {
        Self::new()
    }
}
impl PresentBiomeIds {
    pub fn new() -> Self {
        Self {
            seen: [0; 128],
            spill: BTreeMap::new(),
            merged: Vec::new(),
        }
    }
    /// Fold every quart of `chunk` into the set. Consecutive equal
    /// quarts (the common case inside a section) skip the bit update.
    pub fn include(&mut self, chunk: &BiomeChunk<BiomeId>) {
        self.merged.clear();
        let mut last = None;
        for values in &chunk.sections {
            for &id in values {
                if last == Some(id) {
                    continue;
                }
                last = Some(id);
                let word = id.0 as usize / 64;
                if let Some(bits) = self.seen.get_mut(word) {
                    *bits |= 1 << (id.0 % 64);
                } else {
                    *self.spill.entry(word).or_insert(0) |= 1 << (id.0 % 64);
                }
            }
        }
    }
    /// The bitset words, stack array first then spill, for callers
    /// that test membership by id instead of iterating the ids. The
    /// contiguous slice necessarily spans up to the highest spill
    /// word; registry-bounded callers (the generator) never pay for
    /// more than their registry, and `finish`/`present_ids` stay
    /// sparse for far-out ids.
    pub fn words(&mut self) -> &[u64] {
        if self.spill.is_empty() {
            return &self.seen;
        }
        if self.merged.is_empty() {
            let highest = *self.spill.keys().next_back().expect("spill is non-empty");
            self.merged = vec![0; highest + 1];
            self.merged[..self.seen.len()].copy_from_slice(&self.seen);
            for (&word, &bits) in &self.spill {
                self.merged[word] = bits;
            }
        }
        &self.merged
    }
    /// The distinct ids, ascending (registry order is not implied).
    pub fn finish(self) -> Vec<BiomeId> {
        let count = self
            .seen
            .iter()
            .chain(self.spill.values())
            .map(|bits| bits.count_ones() as usize)
            .sum();
        let mut out = Vec::with_capacity(count);
        // Spill words all sit past the stack array and the map keeps
        // them ordered, so one ascending pass covers both stores.
        let words = self
            .seen
            .iter()
            .enumerate()
            .map(|(word, &bits)| (word, bits))
            .chain(self.spill.iter().map(|(&word, &bits)| (word, bits)));
        for (word, mut bits) in words {
            while bits != 0 {
                out.push(BiomeId(word as u32 * 64 + bits.trailing_zeros()));
                bits &= bits - 1;
            }
        }
        out
    }
}
impl BiomeChunk<BiomeId> {
    /// Distinct biome ids stored anywhere in this chunk, ascending.
    pub fn present_ids(&self) -> Vec<BiomeId> {
        let mut present = PresentBiomeIds::new();
        present.include(self);
        present.finish()
    }
}

/// Resident biome sections shared by decoration selection and block biome zoom.
/// The seed is already obfuscated, as for `BiomeZoom` and the client protocol.
pub struct BiomeRegion<T> {
    chunks: BTreeMap<(i32, i32), BiomeChunk<T>>,
    /// Obfuscated biome seed for the vendored zoom. `BiomeZoom` is
    /// test-support-only in horizon-core (vendored, not Bedrock-live),
    /// so production builds store the seed plainly and answer block
    /// lookups from the stored noise quart; tests construct the zoom.
    obfuscated_seed: i64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BiomeRegionError {
    InvalidChunks,
    MissingChunk(ChunkPos),
}
impl std::fmt::Display for BiomeRegionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for BiomeRegionError {}
impl<T: Clone> BiomeRegion<T> {
    pub fn new(chunks: Vec<BiomeChunk<T>>, obfuscated_seed: i64) -> Result<Self, BiomeRegionError> {
        if chunks.is_empty() || chunks.len() > 4096 {
            return Err(BiomeRegionError::InvalidChunks);
        }
        let min = chunks[0].min_y;
        let height = chunks[0].height;
        let mut stored = BTreeMap::new();
        for chunk in chunks {
            if chunk.min_y != min || chunk.height != height {
                return Err(BiomeRegionError::InvalidChunks);
            }
            if stored
                .insert((chunk.position.x, chunk.position.z), chunk)
                .is_some()
            {
                return Err(BiomeRegionError::InvalidChunks);
            }
        }
        Ok(Self {
            chunks: stored,
            obfuscated_seed,
        })
    }
    pub fn chunk(&self, p: ChunkPos) -> Result<&BiomeChunk<T>, BiomeRegionError> {
        self.chunks
            .get(&(p.x, p.z))
            .ok_or(BiomeRegionError::MissingChunk(p))
    }
    pub fn chunk_mut(&mut self, p: ChunkPos) -> Result<&mut BiomeChunk<T>, BiomeRegionError> {
        self.chunks
            .get_mut(&(p.x, p.z))
            .ok_or(BiomeRegionError::MissingChunk(p))
    }
    pub fn noise_biome(&self, quart: [i32; 3]) -> Result<&T, BiomeRegionError> {
        Ok(self
            .chunk(ChunkPos::new(quart[0] >> 2, quart[2] >> 2))?
            .noise_biome(quart))
    }
    pub fn biome(&self, block: BlockPos) -> Result<&T, BiomeRegionError> {
        self.noise_biome(self.quart_at_block(block))
    }
    pub fn quart_at_block(&self, block: BlockPos) -> [i32; 3] {
        #[cfg(test)]
        {
            BiomeZoom::new(self.obfuscated_seed).quart_at_block(block)
        }
        #[cfg(not(test))]
        {
            // Production fallback: the vendored zoom is test-support
            // only; the stored noise quart is the honest answer here.
            [
                noise_quart_axis(block.x),
                noise_quart_axis(block.y),
                noise_quart_axis(block.z),
            ]
        }
    }
    #[cfg(test)]
    pub fn zoom(&self) -> BiomeZoom {
        BiomeZoom::new(self.obfuscated_seed)
    }
    pub fn obfuscated_seed(&self) -> i64 {
        self.obfuscated_seed
    }
    /// Distinct values currently stored anywhere in the chunk. The result is
    /// sorted by biome identity; callers must not use this order as registry order.
    pub fn present_in_chunk(&self, p: ChunkPos) -> Result<Vec<T>, BiomeRegionError>
    where
        T: Ord,
    {
        Ok(self
            .chunk(p)?
            .sections
            .iter()
            .flatten()
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(pos: ChunkPos, fill: BiomeId) -> BiomeChunk<BiomeId> {
        BiomeChunk::new(pos, -64, 64, fill).unwrap()
    }

    #[test]
    fn present_ids_are_distinct_and_ascending() {
        let mut c = chunk(ChunkPos::new(0, 0), BiomeId(9));
        c.sections[0][0] = BiomeId(3);
        c.sections[0][1] = BiomeId(3);
        c.sections[1][63] = BiomeId(65);
        assert_eq!(c.present_ids(), [BiomeId(3), BiomeId(9), BiomeId(65)]);
    }

    #[test]
    fn present_ids_spill_past_the_stack_bitset() {
        let mut present = PresentBiomeIds::new();
        present.include(&chunk(ChunkPos::new(0, 0), BiomeId(8192)));
        present.include(&chunk(ChunkPos::new(1, 0), BiomeId(1)));
        assert_eq!(present.words()[128], 1);
        assert_eq!(present.finish(), [BiomeId(1), BiomeId(8192)]);
    }

    #[test]
    fn present_ids_far_out_id_stays_sparse_and_ascending() {
        // One far-out id must not allocate a word per id below it:
        // the spill holds a single sparse entry, and `present_ids`
        // (the decoration path) never materializes the gap.
        let mut present = PresentBiomeIds::new();
        present.include(&chunk(ChunkPos::new(0, 0), BiomeId(u32::MAX)));
        present.include(&chunk(ChunkPos::new(1, 0), BiomeId(8192)));
        present.include(&chunk(ChunkPos::new(2, 0), BiomeId(1)));
        assert_eq!(present.spill.len(), 2);
        assert_eq!(
            present.finish(),
            [BiomeId(1), BiomeId(8192), BiomeId(u32::MAX)]
        );
        assert_eq!(
            chunk(ChunkPos::new(0, 0), BiomeId(u32::MAX)).present_ids(),
            [BiomeId(u32::MAX)]
        );
    }
}
