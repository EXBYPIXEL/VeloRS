//! Bedrock LevelDB chunk record keys.
//!
//! Layout per pmmp `ChunkDataKey`/`LevelDB::chunkIndex` and dragonfly
//! `mcdb/keys.go`: LE `i32` chunk X, LE `i32` chunk Z, then LE `i32` dimension
//! *only* for non-overworld dimensions, then a one-byte record tag; subchunk
//! records append the section's world Y index as a truncated signed byte.

/// Heightmap + 3D biomes (`Data3D`), since 1.18.
pub const TAG_DATA_3D: u8 = 0x2B;
/// Chunk format version (single byte), current key since 1.16.100.
pub const TAG_VERSION: u8 = 0x2C;
/// One subchunk's block storages; key carries the Y index byte.
pub const TAG_SUBCHUNK: u8 = 0x2F;
/// Concatenated block-entity NBT compounds (LittleEndian variant).
pub const TAG_BLOCK_ENTITIES: u8 = 0x31;
/// Concatenated entity NBT compounds (legacy storage).
pub const TAG_ENTITIES: u8 = 0x32;
/// Generation state; vanilla writes LE `u32` 2 (fully finalized).
pub const TAG_FINALIZATION: u8 = 0x36;
/// Pre-1.16.100 chunk version key; still read for compatibility.
pub const TAG_VERSION_OLD: u8 = 0x76;

/// The overworld dimension id (its keys omit the dimension field).
pub const DIMENSION_OVERWORLD: i32 = 0;

/// A per-chunk record key.
pub fn chunk_key(x: i32, z: i32, dimension: i32, tag: u8) -> Vec<u8> {
    let mut key = Vec::with_capacity(13);
    key.extend_from_slice(&x.to_le_bytes());
    key.extend_from_slice(&z.to_le_bytes());
    if dimension != DIMENSION_OVERWORLD {
        key.extend_from_slice(&dimension.to_le_bytes());
    }
    key.push(tag);
    key
}

/// A subchunk record key; `y_index` is the section's world Y (block Y >> 4),
/// negative for below-zero sections (stored as the truncated byte).
pub fn subchunk_key(x: i32, z: i32, dimension: i32, y_index: i8) -> Vec<u8> {
    let mut key = chunk_key(x, z, dimension, TAG_SUBCHUNK);
    key.push(y_index as u8);
    key
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overworld_keys_omit_the_dimension() {
        let key = chunk_key(1, -2, DIMENSION_OVERWORLD, TAG_VERSION);
        assert_eq!(
            key,
            [1, 0, 0, 0, 0xFE, 0xFF, 0xFF, 0xFF, 0x2C],
            "LE x, LE z, tag"
        );
    }

    #[test]
    fn nether_keys_carry_the_dimension() {
        let key = chunk_key(0, 0, 1, TAG_DATA_3D);
        assert_eq!(key.len(), 13);
        assert_eq!(&key[8..12], &[1, 0, 0, 0]);
        assert_eq!(key[12], 0x2B);
    }

    #[test]
    fn subchunk_keys_truncate_negative_sections() {
        // Overworld floor: section -4 -> byte 0xFC (pmmp `chr($y & 0xff)`).
        let key = subchunk_key(0, 0, DIMENSION_OVERWORLD, -4);
        assert_eq!(key[8], TAG_SUBCHUNK);
        assert_eq!(key[9], 0xFC);
    }
}
