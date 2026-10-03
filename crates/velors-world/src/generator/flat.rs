//! The superflat generator: bedrock, two dirt layers, grass — the classic
//! `2;7,2x3,2;1` preset (Nukkit `Flat`, pmmp `Flat`), laid at the bottom of
//! the modern build range like BDS flat worlds (grass surface at y = -61).

use velors_registry::{BlockTable, biome, block};

use super::ChunkGenerator;
use crate::chunk::{Chunk, OVERWORLD_MIN_Y, SubChunk};
use crate::palette::Section;

/// See module docs.
pub struct FlatGenerator {
    dirt: u32,
    grass: u32,
}

/// World Y of the grass surface layer.
pub const SURFACE_Y: i32 = OVERWORLD_MIN_Y + 3;

impl FlatGenerator {
    /// Creates the generator, resolving its block states once.
    pub fn new() -> Self {
        let table = BlockTable::global();
        let resolve = |name: &str| table.first_state_id(name).unwrap_or(block::STONE).0;
        Self {
            dirt: resolve("dirt"),
            grass: block::GRASS_BLOCK.0,
        }
    }
}

impl Default for FlatGenerator {
    fn default() -> Self {
        Self::new()
    }
}

impl ChunkGenerator for FlatGenerator {
    fn name(&self) -> &'static str {
        "flat"
    }

    fn generate(&self, x: i32, z: i32) -> Chunk {
        let mut chunk = Chunk::empty_overworld(x, z, biome::DEFAULT);
        let mut blocks = Section::uniform(block::AIR.0);
        for bx in 0..16 {
            for bz in 0..16 {
                blocks.set(bx, 0, bz, block::BEDROCK.0);
                blocks.set(bx, 1, bz, self.dirt);
                blocks.set(bx, 2, bz, self.dirt);
                blocks.set(bx, 3, bz, self.grass);
            }
        }
        chunk.set_subchunk(0, SubChunk { blocks });
        chunk
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_match_the_classic_preset() {
        let generator = FlatGenerator::new();
        let chunk = generator.generate(3, -2);
        assert_eq!(chunk.block(0, OVERWORLD_MIN_Y, 0), Some(block::BEDROCK.0));
        assert_eq!(chunk.block(5, SURFACE_Y, 9), Some(block::GRASS_BLOCK.0));
        assert_eq!(chunk.block(5, SURFACE_Y + 1, 9), Some(block::AIR.0));
        // Every chunk is identical — the definition of superflat.
        let other = generator.generate(100, 100);
        assert_eq!(other.encode_payload(), chunk.encode_payload());
    }
}
