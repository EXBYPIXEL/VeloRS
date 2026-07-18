//! Disk (LevelDB record) codecs for subchunks, 3D biomes, and finalization.
//!
//! Formats per pmmp `LevelDB::deserializeSubChunkData`/`serializeBlockPalette`
//! and dragonfly `chunk.Encode`/`diskEncoding`: subchunk records are
//! `[version][storage_count][y_index]` (v9) with disk paletted storages whose
//! block palettes are LittleEndian-NBT `{name, states, version}` compounds;
//! the `Data3D` record is a 512-byte heightmap then one biome storage per
//! section with LE `u32` palettes and a `0x7F` "same as previous" marker.

use std::io::Read;

use velors_nbt::{Compound, Value, Variant};
use velors_registry::BlockTable;

use crate::chunk::Chunk;
use crate::error::WorldError;
use crate::palette::Section;

/// Subchunk storage format version written to disk (matches vanilla/network).
pub const SUBCHUNK_VERSION: u8 = 9;
/// Chunk version written to disk: pmmp `ChunkVersion::v1_21_40`, the current
/// version for 1.21.40–1.21.50 saves.
pub const CHUNK_VERSION: u8 = 41;
/// Oldest chunk version with the 1.18.30+ layout this codec reads directly.
pub const MIN_CHUNK_VERSION: u8 = 40;
/// Finalization state: fully generated and populated (vanilla writes this).
pub const FINALIZATION_DONE: u32 = 2;

/// The disk header bits value marking "same palette as the previous section".
const REPEAT_PREVIOUS_BITS: u8 = 0x7F;
/// Data3D leads with a 16×16 LE `u16` heightmap the game recomputes anyway.
const HEIGHTMAP_BYTES: usize = 512;

/// Encodes one subchunk record (format v9, single block layer).
pub fn encode_subchunk(blocks: &Section, y_index: i8, table: &BlockTable) -> Vec<u8> {
    let mut out = Vec::with_capacity(1024);
    out.push(SUBCHUNK_VERSION);
    out.push(1); // storage layers
    out.push(y_index as u8);
    blocks.encode_disk(&mut out, &mut |buf, runtime_id| {
        let root = block_state_nbt(runtime_id, table);
        buf.extend_from_slice(&velors_nbt::to_bytes(&root, Variant::LittleEndian));
    });
    out
}

/// Serializes a runtime id as its canonical disk NBT.
fn block_state_nbt(runtime_id: u32, table: &BlockTable) -> Compound {
    // A runtime id outside the table can only come from a code bug (ids enter
    // the world through the same table); persist it as the update! block
    // rather than corrupting the save with an invalid entry.
    let state = table
        .state(velors_registry::RuntimeId(runtime_id))
        .or_else(|| {
            table
                .first_state_id("info_update")
                .and_then(|id| table.state(id))
        })
        .expect("block table has info_update");
    let mut root = Compound::new();
    root.insert(
        "name".into(),
        Value::String(format!("minecraft:{}", state.name)),
    );
    root.insert("states".into(), Value::Compound(state.states.clone()));
    root.insert("version".into(), Value::Int(state.version));
    root
}

/// Decodes one subchunk record. Returns the section's y index byte when the
/// record carried one (v9) and the block storage (layer 0; extra layers such
/// as waterlogging are ignored until liquids land).
pub fn decode_subchunk(
    data: &[u8],
    table: &BlockTable,
) -> Result<(Option<i8>, Section), WorldError> {
    let mut r = data;
    let version = read_u8(&mut r, "subchunk")?;
    let (storage_count, y_index) = match version {
        1 => (1, None),
        8 => (read_u8(&mut r, "subchunk")?, None),
        9 => {
            let count = read_u8(&mut r, "subchunk")?;
            let y = read_u8(&mut r, "subchunk")? as i8;
            (count, Some(y))
        }
        other => {
            return Err(WorldError::UnsupportedVersion {
                what: "subchunk",
                version: i64::from(other),
            });
        }
    };
    if storage_count == 0 {
        return Err(WorldError::corrupt("subchunk", "zero storage layers"));
    }

    let mut first = None;
    for layer in 0..storage_count {
        let storage = decode_block_storage(&mut r, table)?;
        if layer == 0 {
            first = Some(storage);
        }
    }
    Ok((y_index, first.expect("layer 0 decoded")))
}

fn decode_block_storage(r: &mut &[u8], table: &BlockTable) -> Result<Section, WorldError> {
    let header = read_u8(r, "block storage")?;
    let bits = header >> 1;
    Section::decode_disk(bits, r, &mut |r| {
        let root = velors_nbt::read_root(r, Variant::LittleEndian).map_err(|e| e.to_string())?;
        Ok(runtime_id_for(&root, table).0)
    })
    .map_err(|detail| WorldError::corrupt("block storage", detail))
}

/// Maps a disk block-state compound to a runtime id.
///
/// Unknown states (removed blocks, newer versions, third-party data) resolve
/// to the vanilla `info_update` placeholder rather than failing the chunk,
/// matching pmmp's unknown-block handling.
fn runtime_id_for(root: &Compound, table: &BlockTable) -> velors_registry::RuntimeId {
    let states = match root.get("states") {
        Some(Value::Compound(states)) => states.clone(),
        _ => Compound::new(),
    };
    if let Some(Value::String(name)) = root.get("name")
        && let Some(id) = table.runtime_id(name, &states)
    {
        return id;
    }
    table
        .first_state_id("info_update")
        .unwrap_or(velors_registry::block::AIR)
}

/// Encodes the `Data3D` record: zeroed heightmap + per-section biome storages.
pub fn encode_data3d(chunk: &Chunk) -> Vec<u8> {
    let mut out = vec![0u8; HEIGHTMAP_BYTES];
    for biome in chunk.biome_sections() {
        biome.encode_disk(&mut out, &mut |buf, id| {
            buf.extend_from_slice(&id.to_le_bytes());
        });
    }
    out
}

/// Decodes the `Data3D` record into per-section biome storages.
///
/// Reads up to `section_count` storages, honoring the `0x7F` "same as
/// previous" marker; vanilla saves may append superfluous storages, which are
/// ignored, or omit trailing ones, which fall back to the last palette.
pub fn decode_data3d(data: &[u8], section_count: usize) -> Result<Vec<Section>, WorldError> {
    if data.len() < HEIGHTMAP_BYTES {
        return Err(WorldError::corrupt(
            "Data3D",
            format!("only {} bytes, heightmap needs 512", data.len()),
        ));
    }
    let mut r = &data[HEIGHTMAP_BYTES..];

    let mut sections: Vec<Section> = Vec::with_capacity(section_count);
    while sections.len() < section_count && !r.is_empty() {
        let header = read_u8(&mut r, "biome storage")?;
        let bits = header >> 1;
        let decoded = if bits == REPEAT_PREVIOUS_BITS {
            sections
                .last()
                .cloned()
                .ok_or_else(|| WorldError::corrupt("Data3D", "repeat marker with no previous"))?
        } else {
            Section::decode_disk(bits, &mut r, &mut |r| {
                let mut buf = [0u8; 4];
                r.read_exact(&mut buf).map_err(|e| e.to_string())?;
                Ok(u32::from_le_bytes(buf))
            })
            .map_err(|detail| WorldError::corrupt("biome storage", detail))?
        };
        sections.push(decoded);
    }

    // Short data: repeat the last known palette upward (old saves wrote 25
    // storages for 24 sections, some tools write fewer).
    let filler = sections
        .last()
        .cloned()
        .unwrap_or_else(|| Section::uniform(velors_registry::biome::DEFAULT.0));
    sections.resize_with(section_count, || filler.clone());
    Ok(sections)
}

/// Encodes the finalization record (LE `u32`, per observed vanilla saves).
pub fn encode_finalization(state: u32) -> Vec<u8> {
    state.to_le_bytes().to_vec()
}

/// Decodes a finalization record: vanilla writes LE `u32`, pmmp a single byte.
pub fn decode_finalization(data: &[u8]) -> Option<u32> {
    match data.len() {
        1 => Some(u32::from(data[0])),
        4 => Some(u32::from_le_bytes(data.try_into().ok()?)),
        _ => None,
    }
}

fn read_u8(r: &mut &[u8], what: &'static str) -> Result<u8, WorldError> {
    let mut buf = [0u8; 1];
    r.read_exact(&mut buf)
        .map_err(|_| WorldError::corrupt(what, "truncated"))?;
    Ok(buf[0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use velors_registry::{biome, block};

    fn table() -> &'static BlockTable {
        BlockTable::global()
    }

    #[test]
    fn subchunk_roundtrips_through_nbt_palettes() {
        let mut blocks = Section::uniform(block::AIR.0);
        for x in 0..16 {
            for z in 0..16 {
                blocks.set(x, 0, z, block::BEDROCK.0);
                blocks.set(x, 1, z, block::STONE.0);
            }
        }
        blocks.set(8, 2, 8, block::GRASS_BLOCK.0);

        let encoded = encode_subchunk(&blocks, -4, table());
        assert_eq!(encoded[0], SUBCHUNK_VERSION);
        assert_eq!(encoded[1], 1, "one storage layer");
        assert_eq!(encoded[2], 0xFC, "y index -4");
        assert_eq!(encoded[3] & 1, 0, "disk header has the network bit clear");

        let (y_index, decoded) = decode_subchunk(&encoded, table()).unwrap();
        assert_eq!(y_index, Some(-4));
        assert_eq!(decoded.get(0, 0, 0), block::BEDROCK.0);
        assert_eq!(decoded.get(5, 1, 9), block::STONE.0);
        assert_eq!(decoded.get(8, 2, 8), block::GRASS_BLOCK.0);
        assert_eq!(decoded.get(8, 3, 8), block::AIR.0);
    }

    #[test]
    fn unknown_disk_states_become_the_update_block() {
        // Handcraft a v9 record with a 0-bit palette holding a bogus block.
        let mut root = Compound::new();
        root.insert("name".into(), Value::String("velors:not_real".into()));
        root.insert("states".into(), Value::Compound(Compound::new()));
        root.insert("version".into(), Value::Int(1));
        let mut record = vec![9, 1, 0, 0]; // v9, 1 layer, y 0, header 0 bpb
        record.extend_from_slice(&velors_nbt::to_bytes(&root, Variant::LittleEndian));

        let (_, decoded) = decode_subchunk(&record, table()).unwrap();
        let expected = table().first_state_id("info_update").unwrap().0;
        assert_eq!(decoded.get(0, 0, 0), expected);
    }

    #[test]
    fn legacy_subchunk_versions_are_rejected_not_panicked() {
        assert!(matches!(
            decode_subchunk(&[0, 1, 2, 3], table()),
            Err(WorldError::UnsupportedVersion { .. })
        ));
        assert!(decode_subchunk(&[], table()).is_err());
        assert!(decode_subchunk(&[9], table()).is_err());
    }

    #[test]
    fn data3d_roundtrips_and_honors_the_repeat_marker() {
        let chunk = Chunk::empty_overworld(0, 0, biome::DEFAULT);
        let encoded = encode_data3d(&chunk);
        assert_eq!(&encoded[..HEIGHTMAP_BYTES], &[0u8; HEIGHTMAP_BYTES][..]);

        let sections = decode_data3d(&encoded, chunk.section_count()).unwrap();
        assert_eq!(sections.len(), chunk.section_count());
        assert!(sections.iter().all(|s| s.get(0, 0, 0) == biome::DEFAULT.0));

        // A stream using the repeat marker for sections 1.. decodes too.
        let mut marked = vec![0u8; HEIGHTMAP_BYTES];
        Section::uniform(biome::DEFAULT.0).encode_disk(&mut marked, &mut |buf, id| {
            buf.extend_from_slice(&id.to_le_bytes());
        });
        for _ in 1..24 {
            marked.push(REPEAT_PREVIOUS_BITS << 1);
        }
        let sections = decode_data3d(&marked, 24).unwrap();
        assert_eq!(sections.len(), 24);
        assert!(sections.iter().all(|s| s.get(3, 3, 3) == biome::DEFAULT.0));
    }

    #[test]
    fn finalization_reads_both_widths() {
        assert_eq!(decode_finalization(&encode_finalization(2)), Some(2));
        assert_eq!(decode_finalization(&[2]), Some(2), "pmmp single byte");
        assert_eq!(decode_finalization(&[]), None);
    }
}
