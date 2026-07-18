//! World representation, chunk codecs, and Bedrock LevelDB persistence.
//!
//! Phase 3 delivered the in-memory chunk column and its `LevelChunk` network
//! payload; Phase 4 adds the disk side: the Mojang-flavored LevelDB (zlib-raw
//! block compression), chunk record keys, NBT-paletted subchunk records,
//! `Data3D` biomes, `level.dat`, and a [`World`] with cached chunks, block
//! get/set, dirty tracking, and save. Real terrain generation lands in
//! Phase 5.

#![deny(missing_docs)]

pub mod chunk;
pub mod db;
pub mod disk;
pub mod error;
pub mod generator;
pub mod key;
pub mod level_dat;
pub mod palette;
pub mod world;

pub use chunk::{Chunk, OVERWORLD_MIN_Y, OVERWORLD_SECTIONS, SubChunk};
pub use error::WorldError;
pub use generator::{ChunkGenerator, GeneratorSettings};
pub use level_dat::LevelDat;
pub use palette::Section;
pub use world::{GenerationOptions, VOID_PLATFORM_Y, World, WorldStorage};
