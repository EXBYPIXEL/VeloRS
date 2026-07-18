//! Chunk columns and their `LevelChunk` network payload.
//!
//! Payload layout per gophertunnel `chunk.NetworkEncode` / pmmp
//! `ChunkSerializer`: `sub_chunk_count` encoded subchunks, then one biome
//! paletted-storage per section of world height, then a border-block byte
//! (0), then block-entity NBT (none here). Subchunks use format v9:
//! `[9][storage_count][y_index]` + block storages.

use crate::palette::Section;

/// Overworld build range: y ∈ [-64, 320), i.e. 24 sections.
pub const OVERWORLD_MIN_Y: i32 = -64;
/// Number of 16-block sections spanning the overworld height.
pub const OVERWORLD_SECTIONS: usize = 24;
/// Subchunk storage format version.
const SUBCHUNK_VERSION: u8 = 9;

/// A single 16×16×16 block section.
#[derive(Debug, Clone)]
pub struct SubChunk {
    /// Block storage (a network paletted storage of runtime ids).
    pub blocks: Section,
}

/// A full-height chunk column at `(x, z)` chunk coordinates.
#[derive(Debug, Clone)]
pub struct Chunk {
    /// Chunk X (block X >> 4).
    pub x: i32,
    /// Chunk Z (block Z >> 4).
    pub z: i32,
    /// Lowest section's world Y.
    pub min_y: i32,
    /// Present subchunks, bottom-up; `None` = empty (air).
    subchunks: Vec<Option<SubChunk>>,
    /// One biome section per column section.
    biomes: Vec<Section>,
}

impl Chunk {
    /// An empty overworld column: all air, a single default biome.
    pub fn empty_overworld(x: i32, z: i32, biome: velors_registry::BiomeId) -> Self {
        Self {
            x,
            z,
            min_y: OVERWORLD_MIN_Y,
            subchunks: vec![None; OVERWORLD_SECTIONS],
            biomes: (0..OVERWORLD_SECTIONS)
                .map(|_| Section::uniform(biome.0))
                .collect(),
        }
    }

    /// Rebuilds a column from loaded parts. `biomes` is padded/truncated to the
    /// section count (missing disk biome data falls back to plains).
    pub fn from_parts(
        x: i32,
        z: i32,
        min_y: i32,
        subchunks: Vec<Option<SubChunk>>,
        mut biomes: Vec<Section>,
    ) -> Self {
        biomes.resize_with(subchunks.len(), || {
            Section::uniform(velors_registry::biome::DEFAULT.0)
        });
        Self {
            x,
            z,
            min_y,
            subchunks,
            biomes,
        }
    }

    /// Number of sections in this column.
    pub fn section_count(&self) -> usize {
        self.subchunks.len()
    }

    /// Replaces the subchunk at section index `section` (0 = bottom).
    pub fn set_subchunk(&mut self, section: usize, sub: SubChunk) {
        self.subchunks[section] = Some(sub);
    }

    /// The subchunk at a section index, if present (not all-air).
    pub fn subchunk(&self, section: usize) -> Option<&SubChunk> {
        self.subchunks.get(section).and_then(Option::as_ref)
    }

    /// All sections bottom-up (`None` = all air).
    pub fn subchunk_entries(&self) -> &[Option<SubChunk>] {
        &self.subchunks
    }

    /// The per-section biome storages, bottom-up.
    pub fn biome_sections(&self) -> &[Section] {
        &self.biomes
    }

    /// The block runtime id at chunk-local `x`/`z` (0–15) and world `y`.
    ///
    /// Returns `None` outside the build range; absent sections read as air.
    pub fn block(&self, x: usize, y: i32, z: usize) -> Option<u32> {
        let section = usize::try_from((y - self.min_y) >> 4).ok()?;
        if section >= self.subchunks.len() || x > 15 || z > 15 {
            return None;
        }
        let local_y = (y - self.min_y) as usize & 15;
        Some(match &self.subchunks[section] {
            Some(sub) => sub.blocks.get(x, local_y, z),
            None => velors_registry::block::AIR.0,
        })
    }

    /// Sets the block at chunk-local `x`/`z` and world `y`; creates the
    /// section if it was all-air. Returns `false` outside the build range.
    pub fn set_block(&mut self, x: usize, y: i32, z: usize, value: u32) -> bool {
        let Ok(section) = usize::try_from((y - self.min_y) >> 4) else {
            return false;
        };
        if section >= self.subchunks.len() || x > 15 || z > 15 {
            return false;
        }
        let local_y = (y - self.min_y) as usize & 15;
        let sub = self.subchunks[section].get_or_insert_with(|| SubChunk {
            blocks: Section::uniform(velors_registry::block::AIR.0),
        });
        sub.blocks.set(x, local_y, z, value);
        true
    }

    /// The number of subchunks sent — highest non-empty section index + 1.
    ///
    /// Empty columns send 0 subchunks (the client renders air) but still carry
    /// biome data, per the `LevelChunk` format.
    pub fn sent_subchunk_count(&self) -> usize {
        self.subchunks
            .iter()
            .rposition(Option::is_some)
            .map_or(0, |i| i + 1)
    }

    /// Encodes the `LevelChunk` payload (the packet's `ByteArray` field).
    pub fn encode_payload(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(256);
        let sent = self.sent_subchunk_count();

        for section in 0..sent {
            let y_index = i8::try_from(self.min_y >> 4).unwrap_or(-4) + section as i8;
            out.push(SUBCHUNK_VERSION);
            out.push(1); // one block storage
            out.push(y_index as u8);
            // An air section still needs a storage entry when a higher section
            // is present above it within `sent`.
            match &self.subchunks[section] {
                Some(sub) => sub.blocks.encode(&mut out),
                None => Section::uniform(velors_registry::block::AIR.0).encode(&mut out),
            }
        }

        // Biome sections (always the full column height).
        for biome in &self.biomes {
            biome.encode(&mut out);
        }

        out.push(0); // border block count
        // No block entities.
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use velors_registry::biome;

    #[test]
    fn empty_column_sends_zero_subchunks_with_biomes() {
        let chunk = Chunk::empty_overworld(0, 0, biome::DEFAULT);
        assert_eq!(chunk.sent_subchunk_count(), 0);

        let payload = chunk.encode_payload();
        // 24 uniform biome sections (2 bytes each: header 0x01 + 1-byte value)
        // then the border byte. Plains id (1) zigzags to a single byte.
        let expected = OVERWORLD_SECTIONS * 2 + 1;
        assert_eq!(
            payload.len(),
            expected,
            "void payload is biomes + border only"
        );
        assert_eq!(*payload.last().unwrap(), 0, "border block count");
    }

    #[test]
    fn subchunk_count_tracks_highest_present_section() {
        let mut chunk = Chunk::empty_overworld(1, 2, biome::DEFAULT);
        chunk.set_subchunk(
            4,
            SubChunk {
                blocks: Section::uniform(velors_registry::block::AIR.0),
            },
        );
        assert_eq!(chunk.sent_subchunk_count(), 5, "sections 0..=4 are sent");

        // Each sent subchunk is a 3-byte v9 header + a single-value air storage.
        let mut air_storage = Vec::new();
        Section::uniform(velors_registry::block::AIR.0).encode(&mut air_storage);
        let per_subchunk = 3 + air_storage.len();
        let expected = 5 * per_subchunk + OVERWORLD_SECTIONS * 2 + 1;
        assert_eq!(chunk.encode_payload().len(), expected);
    }
}
