//! The void generator: empty air columns with a stone platform at the spawn
//! chunk so players have somewhere to stand (lobby servers, tests).

use velors_registry::{biome, block};

use super::ChunkGenerator;
use crate::chunk::{Chunk, OVERWORLD_MIN_Y, SubChunk};
use crate::palette::Section;

/// The world Y of the spawn platform's surface layer.
pub const PLATFORM_Y: i32 = 64;

/// See module docs.
pub struct VoidGenerator;

impl VoidGenerator {
    /// Creates the generator (stateless).
    pub fn new() -> Self {
        Self
    }
}

impl Default for VoidGenerator {
    fn default() -> Self {
        Self::new()
    }
}

impl ChunkGenerator for VoidGenerator {
    fn name(&self) -> &'static str {
        "void"
    }

    fn generate(&self, x: i32, z: i32) -> Chunk {
        let mut chunk = Chunk::empty_overworld(x, z, biome::DEFAULT);
        if x == 0 && z == 0 {
            let mut blocks = Section::uniform(block::AIR.0);
            for bx in 0..16 {
                for bz in 0..16 {
                    blocks.set(bx, 0, bz, block::STONE.0);
                }
            }
            let section = ((PLATFORM_Y - OVERWORLD_MIN_Y) >> 4) as usize;
            chunk.set_subchunk(section, SubChunk { blocks });
        }
        chunk
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spawn_chunk_has_the_platform_and_others_are_empty() {
        let generator = VoidGenerator::new();
        let spawn = generator.generate(0, 0);
        assert_eq!(spawn.block(8, PLATFORM_Y, 8), Some(block::STONE.0));
        assert_eq!(spawn.block(8, PLATFORM_Y + 1, 8), Some(block::AIR.0));
        let far = generator.generate(10, -10);
        assert_eq!(far.sent_subchunk_count(), 0);
    }
}
