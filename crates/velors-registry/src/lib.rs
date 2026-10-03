//! Static, version-pinned game data for Minecraft Bedrock 1.21.50.
//!
//! Data is derived from PrismarineJS/minecraft-data and GeyserMC mappings for
//! the pinned protocol version (see [`velors_protocol::version`] in the server).
//! Phase 3 exposes the biome table and block-palette constants needed to spawn a
//! player into an empty world; item and full block registries follow in later
//! phases.

#![deny(missing_docs)]

pub mod biome;
pub mod block;
pub mod block_table;
pub mod item;

pub use biome::{BiomeId, definition_list_nbt};
pub use block::RuntimeId;
pub use block_table::{BlockState, BlockTable};
pub use item::{ItemTable, ItemType, ItemTypeEntry};
