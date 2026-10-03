//! Block palette constants for the 1.21.50 canonical block states.
//!
//! Runtime ids are indices into Mojang's canonical block-state palette (the
//! order in PrismarineJS/minecraft-data's `blockStates.json` for 1.21.50, which
//! mirrors `canonical_block_states.nbt`). Phase 3 needs only the air id and the
//! palette size; the full name/state ↔ runtime-id table (for block placement and
//! LevelDB storage) is generated in Phase 4.

/// A block state's network runtime id (index into the canonical palette).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct RuntimeId(pub u32);

/// `minecraft:air` — the fill block for empty subchunks and void columns.
///
/// Index of `air` in the 1.21.50 canonical palette.
pub const AIR: RuntimeId = RuntimeId(11_996);

/// `minecraft:stone` (stateless) in the 1.21.50 canonical palette.
pub const STONE: RuntimeId = RuntimeId(2403);

/// `minecraft:grass_block` in the 1.21.50 canonical palette.
pub const GRASS_BLOCK: RuntimeId = RuntimeId(10_539);

/// `minecraft:bedrock` (`infiniburn_bit=0`) in the 1.21.50 canonical palette.
pub const BEDROCK: RuntimeId = RuntimeId(12_537);

/// Number of block states in the 1.21.50 canonical palette.
pub const BLOCK_STATE_COUNT: u32 = 15_162;
