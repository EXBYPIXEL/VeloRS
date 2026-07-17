//! World representation and chunk network encoding.
//!
//! Phase 3 delivers the in-memory chunk column and its `LevelChunk` payload
//! (paletted subchunks + biomes), enough to stream an empty world to a client.
//! LevelDB persistence and world generation attach in Phases 4–5.

#![deny(missing_docs)]

pub mod chunk;
pub mod palette;

pub use chunk::{Chunk, OVERWORLD_MIN_Y, OVERWORLD_SECTIONS, SubChunk};
pub use palette::Section;
