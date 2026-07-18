//! The live world: cached chunk columns over LevelDB storage, block access
//! with dirty tracking, and the void generator for missing chunks.
//!
//! Chunk record layout on save follows pmmp `LevelDB::saveChunk` and
//! dragonfly `storeColumn`: version + subchunk records + `Data3D` +
//! finalization, written as one batch.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use velors_registry::{BiomeId, RuntimeId, biome, block};

use crate::chunk::{Chunk, OVERWORLD_MIN_Y, OVERWORLD_SECTIONS, SubChunk};
use crate::db::Db;
use crate::disk;
use crate::error::WorldError;
use crate::key;
use crate::level_dat::LevelDat;
use crate::palette::Section;

/// Persistent chunk storage for one dimension of a world directory.
pub struct WorldStorage {
    db: Db,
    dimension: i32,
}

impl WorldStorage {
    /// Opens (creating if missing) the `db/` LevelDB under `world_dir`.
    pub fn open(world_dir: &Path, dimension: i32) -> Result<Self, WorldError> {
        let db_dir = world_dir.join("db");
        std::fs::create_dir_all(&db_dir)?;
        Ok(Self {
            db: Db::open(&db_dir)?,
            dimension,
        })
    }

    /// Loads the chunk at `(x, z)`, or `None` when it was never generated.
    pub fn load_chunk(&self, x: i32, z: i32) -> Result<Option<Chunk>, WorldError> {
        let version_record = self
            .db
            .get(&key::chunk_key(x, z, self.dimension, key::TAG_VERSION))?
            .or(self
                .db
                .get(&key::chunk_key(x, z, self.dimension, key::TAG_VERSION_OLD))?);
        let Some(version_record) = version_record else {
            return Ok(None);
        };
        let version = *version_record.first().unwrap_or(&0);
        if version < disk::MIN_CHUNK_VERSION {
            return Err(WorldError::UnsupportedVersion {
                what: "chunk",
                version: i64::from(version),
            });
        }

        let table = velors_registry::BlockTable::global();
        let min_section = OVERWORLD_MIN_Y >> 4;
        let mut subchunks: Vec<Option<SubChunk>> = vec![None; OVERWORLD_SECTIONS];
        for (index, slot) in subchunks.iter_mut().enumerate() {
            let y_index = (min_section + index as i32) as i8;
            let record = self
                .db
                .get(&key::subchunk_key(x, z, self.dimension, y_index))?;
            if let Some(record) = record {
                let (_, blocks) = disk::decode_subchunk(&record, table)?;
                *slot = Some(SubChunk { blocks });
            }
        }

        let biomes = match self
            .db
            .get(&key::chunk_key(x, z, self.dimension, key::TAG_DATA_3D))?
        {
            Some(data) => disk::decode_data3d(&data, OVERWORLD_SECTIONS)?,
            None => Vec::new(),
        };

        Ok(Some(Chunk::from_parts(
            x,
            z,
            OVERWORLD_MIN_Y,
            subchunks,
            biomes,
        )))
    }

    /// Writes the chunk's version, subchunks, biomes, and finalization as one
    /// batch. All-air sections delete their record (pmmp `saveChunk`).
    pub fn save_chunk(&self, chunk: &Chunk) -> Result<(), WorldError> {
        let table = velors_registry::BlockTable::global();
        let (x, z) = (chunk.x, chunk.z);
        let min_section = chunk.min_y >> 4;

        let mut batch: Vec<(Vec<u8>, Option<Vec<u8>>)> = Vec::new();
        batch.push((
            key::chunk_key(x, z, self.dimension, key::TAG_VERSION),
            Some(vec![disk::CHUNK_VERSION]),
        ));
        for (index, entry) in chunk.subchunk_entries().iter().enumerate() {
            let y_index = (min_section + index as i32) as i8;
            let record_key = key::subchunk_key(x, z, self.dimension, y_index);
            match entry {
                Some(sub)
                    if !(sub.blocks.is_uniform() && sub.blocks.get(0, 0, 0) == block::AIR.0) =>
                {
                    batch.push((
                        record_key,
                        Some(disk::encode_subchunk(&sub.blocks, y_index, table)),
                    ));
                }
                _ => batch.push((record_key, None)),
            }
        }
        batch.push((
            key::chunk_key(x, z, self.dimension, key::TAG_DATA_3D),
            Some(disk::encode_data3d(chunk)),
        ));
        batch.push((
            key::chunk_key(x, z, self.dimension, key::TAG_FINALIZATION),
            Some(disk::encode_finalization(disk::FINALIZATION_DONE)),
        ));
        self.db.write_batch(batch)
    }

    /// Forces database contents to disk.
    pub fn flush(&self) -> Result<(), WorldError> {
        self.db.flush()
    }
}

/// The built-in generator used for chunks missing from storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Generator {
    /// An empty void; the spawn chunk gets a stone platform to stand on.
    Void,
}

/// The Y of the platform's surface block layer in a void world.
pub const VOID_PLATFORM_Y: i32 = 64;

struct CachedChunk {
    chunk: Chunk,
    dirty: bool,
}

/// A loaded world: level.dat, cached chunks, storage, and block access.
pub struct World {
    level_dat: LevelDat,
    level_dat_path: Option<PathBuf>,
    storage: Option<WorldStorage>,
    generator: Generator,
    biome: BiomeId,
    chunks: HashMap<(i32, i32), CachedChunk>,
}

impl World {
    /// Opens (creating if missing) the world at `dir`.
    pub fn open(dir: &Path, name: &str, seed: i64) -> Result<Self, WorldError> {
        std::fs::create_dir_all(dir)?;
        let level_dat_path = dir.join("level.dat");
        let level_dat = if level_dat_path.exists() {
            LevelDat::load(&level_dat_path)?
        } else {
            let dat = LevelDat::create(name, seed);
            dat.save(&level_dat_path)?;
            dat
        };
        Ok(Self {
            level_dat,
            level_dat_path: Some(level_dat_path),
            storage: Some(WorldStorage::open(dir, key::DIMENSION_OVERWORLD)?),
            generator: Generator::Void,
            biome: biome::DEFAULT,
            chunks: HashMap::new(),
        })
    }

    /// An unpersisted in-memory world (tests, `--no-save` style usage).
    pub fn in_memory(name: &str, seed: i64) -> Self {
        Self {
            level_dat: LevelDat::create(name, seed),
            level_dat_path: None,
            storage: None,
            generator: Generator::Void,
            biome: biome::DEFAULT,
            chunks: HashMap::new(),
        }
    }

    /// The world metadata.
    pub fn level_dat(&self) -> &LevelDat {
        &self.level_dat
    }

    /// The chunk at `(x, z)`, loading from storage or generating as needed.
    pub fn chunk(&mut self, x: i32, z: i32) -> Result<&Chunk, WorldError> {
        self.load_or_generate(x, z)?;
        Ok(&self.chunks[&(x, z)].chunk)
    }

    fn load_or_generate(&mut self, x: i32, z: i32) -> Result<(), WorldError> {
        if self.chunks.contains_key(&(x, z)) {
            return Ok(());
        }
        let loaded = match &self.storage {
            Some(storage) => storage.load_chunk(x, z)?,
            None => None,
        };
        let (chunk, dirty) = match loaded {
            Some(chunk) => (chunk, false),
            // Freshly generated chunks are dirty so a save persists them.
            None => (self.generate(x, z), true),
        };
        self.chunks.insert((x, z), CachedChunk { chunk, dirty });
        Ok(())
    }

    fn generate(&self, x: i32, z: i32) -> Chunk {
        let mut chunk = Chunk::empty_overworld(x, z, self.biome);
        match self.generator {
            Generator::Void => {
                if x == 0 && z == 0 {
                    let mut blocks = Section::uniform(block::AIR.0);
                    for bx in 0..16 {
                        for bz in 0..16 {
                            blocks.set(bx, 0, bz, block::STONE.0);
                        }
                    }
                    let section = ((VOID_PLATFORM_Y - OVERWORLD_MIN_Y) >> 4) as usize;
                    chunk.set_subchunk(section, SubChunk { blocks });
                }
            }
        }
        chunk
    }

    /// The block at world coordinates, or `None` outside the build range.
    pub fn block(&mut self, x: i32, y: i32, z: i32) -> Result<Option<RuntimeId>, WorldError> {
        let (cx, cz) = (x >> 4, z >> 4);
        self.load_or_generate(cx, cz)?;
        let chunk = &self.chunks[&(cx, cz)].chunk;
        Ok(chunk
            .block((x & 15) as usize, y, (z & 15) as usize)
            .map(RuntimeId))
    }

    /// Sets the block at world coordinates; returns `false` outside the build
    /// range. The chunk is marked dirty for the next save.
    pub fn set_block(&mut self, x: i32, y: i32, z: i32, id: RuntimeId) -> Result<bool, WorldError> {
        let (cx, cz) = (x >> 4, z >> 4);
        self.load_or_generate(cx, cz)?;
        let cached = self.chunks.get_mut(&(cx, cz)).expect("just loaded");
        let changed = cached
            .chunk
            .set_block((x & 15) as usize, y, (z & 15) as usize, id.0);
        if changed {
            cached.dirty = true;
        }
        Ok(changed)
    }

    /// Saves dirty chunks and level.dat; returns how many chunks were written.
    pub fn save(&mut self) -> Result<usize, WorldError> {
        let Some(storage) = &self.storage else {
            return Ok(0);
        };
        let mut written = 0;
        for cached in self.chunks.values_mut() {
            if cached.dirty {
                storage.save_chunk(&cached.chunk)?;
                cached.dirty = true; // keep set until the flush below succeeds
                written += 1;
            }
        }
        storage.flush()?;
        for cached in self.chunks.values_mut() {
            cached.dirty = false;
        }
        if let Some(path) = &self.level_dat_path {
            self.level_dat.save(path)?;
        }
        Ok(written)
    }

    /// Number of chunks currently cached in memory.
    pub fn loaded_chunks(&self) -> usize {
        self.chunks.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn void_generator_builds_the_spawn_platform() {
        let mut world = World::in_memory("test", 1);
        let stone = world.block(8, VOID_PLATFORM_Y, 8).unwrap().unwrap();
        assert_eq!(stone, block::STONE);
        let air = world.block(8, VOID_PLATFORM_Y + 1, 8).unwrap().unwrap();
        assert_eq!(air, block::AIR);
        // Non-spawn chunks are pure void.
        let far = world.block(160, VOID_PLATFORM_Y, 160).unwrap().unwrap();
        assert_eq!(far, block::AIR);
    }

    #[test]
    fn out_of_range_blocks_are_none_not_panic() {
        let mut world = World::in_memory("test", 1);
        assert_eq!(world.block(0, -65, 0).unwrap(), None);
        assert_eq!(world.block(0, 320, 0).unwrap(), None);
        assert!(!world.set_block(0, 320, 0, block::STONE).unwrap());
    }

    #[test]
    fn blocks_persist_across_a_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let world_dir = dir.path().join("world");

        {
            let mut world = World::open(&world_dir, "persist", 42).unwrap();
            assert!(world.set_block(3, 100, -7, block::GRASS_BLOCK).unwrap());
            assert!(world.set_block(3, -60, -7, block::BEDROCK).unwrap());
            // Overwrite part of the generated platform too.
            assert!(world.set_block(0, VOID_PLATFORM_Y, 0, block::AIR).unwrap());
            assert!(world.save().unwrap() >= 2);
        }

        let mut world = World::open(&world_dir, "persist", 42).unwrap();
        assert_eq!(world.level_dat().name(), "persist");
        assert_eq!(world.level_dat().seed(), 42);
        assert_eq!(
            world.block(3, 100, -7).unwrap().unwrap(),
            block::GRASS_BLOCK,
            "placed block survives"
        );
        assert_eq!(
            world.block(3, -60, -7).unwrap().unwrap(),
            block::BEDROCK,
            "negative-y block survives"
        );
        assert_eq!(
            world.block(0, VOID_PLATFORM_Y, 0).unwrap().unwrap(),
            block::AIR,
            "broken platform block stays broken"
        );
        assert_eq!(
            world.block(8, VOID_PLATFORM_Y, 8).unwrap().unwrap(),
            block::STONE,
            "untouched platform remains"
        );
    }

    #[test]
    fn unchanged_chunks_are_not_rewritten() {
        let dir = tempfile::tempdir().unwrap();
        let world_dir = dir.path().join("world");
        let mut world = World::open(&world_dir, "w", 1).unwrap();
        let _ = world.chunk(0, 0).unwrap();
        assert_eq!(world.save().unwrap(), 1, "generated chunk saved once");
        assert_eq!(world.save().unwrap(), 0, "clean chunks skipped");
        world.set_block(1, 70, 1, block::STONE).unwrap();
        assert_eq!(world.save().unwrap(), 1, "dirtied chunk saved again");
    }
}
