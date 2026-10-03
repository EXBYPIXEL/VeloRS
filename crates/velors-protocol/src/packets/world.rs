//! World and spawn-sequence packets (protocol 766): chunk streaming, radius
//! negotiation, biome/creative registries, time, and the spawn handshake.
//!
//! Layouts per minecraft-data 1.21.50 and pmmp. Server-sent packets carry the
//! data the client needs to render an empty world; client-sent packets
//! (`RequestChunkRadius`, `SetLocalPlayerAsInitialized`, `PlayerAction`) are
//! decoded to drive the spawn state machine.

use std::io::{Read, Write};

use super::GamePacket;
use super::types::SignedBlockPos;
use crate::codec::{self, CodecError};

/// Streams one chunk column's data to the client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelChunk {
    /// Chunk X.
    pub x: i32,
    /// Chunk Z.
    pub z: i32,
    /// Dimension (0 overworld).
    pub dimension: i32,
    /// Number of subchunks encoded in `payload`.
    pub sub_chunk_count: u32,
    /// The encoded chunk payload (subchunks + biomes + border + block entities).
    pub payload: Vec<u8>,
}

impl GamePacket for LevelChunk {
    const ID: u32 = 58;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_var_i32(w, self.x)?;
        codec::write_var_i32(w, self.z)?;
        codec::write_var_i32(w, self.dimension)?;
        codec::write_var_u32(w, self.sub_chunk_count)?;
        codec::write_bool(w, false)?; // cache disabled
        codec::write_var_u32(w, self.payload.len() as u32)?;
        Ok(w.write_all(&self.payload)?)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        let x = codec::read_var_i32(r)?;
        let z = codec::read_var_i32(r)?;
        let dimension = codec::read_var_i32(r)?;
        let sub_chunk_count = codec::read_var_u32(r)?;
        // We never encode the -1/-2 request modes, so there is no highest count.
        let cache_enabled = codec::read_bool(r)?;
        if cache_enabled {
            let hashes = codec::read_var_u32(r)?;
            for _ in 0..hashes {
                let _ = codec::read_u64_le(r)?;
            }
        }
        let payload = codec::read_byte_array(r, "chunk payload")?;
        Ok(Self {
            x,
            z,
            dimension,
            sub_chunk_count,
            payload,
        })
    }
}

/// Client request for a chunk radius (view distance in chunks).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequestChunkRadius {
    /// Requested radius.
    pub chunk_radius: i32,
    /// Client's maximum radius.
    pub max_radius: u8,
}

impl GamePacket for RequestChunkRadius {
    const ID: u32 = 69;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_var_i32(w, self.chunk_radius)?;
        codec::write_u8(w, self.max_radius)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        Ok(Self {
            chunk_radius: codec::read_var_i32(r)?,
            max_radius: codec::read_u8(r)?,
        })
    }
}

/// Server's granted chunk radius.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkRadiusUpdated {
    /// Granted radius.
    pub chunk_radius: i32,
}

impl GamePacket for ChunkRadiusUpdated {
    const ID: u32 = 70;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_var_i32(w, self.chunk_radius)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        Ok(Self {
            chunk_radius: codec::read_var_i32(r)?,
        })
    }
}

/// Tells the client which area chunks are being published around.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkChunkPublisherUpdate {
    /// Center block position (signed form, all ZigZag).
    pub position: SignedBlockPos,
    /// Radius in blocks.
    pub radius: u32,
}

impl GamePacket for NetworkChunkPublisherUpdate {
    const ID: u32 = 121;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        self.position.encode(w)?;
        codec::write_var_u32(w, self.radius)?;
        codec::write_u32_le(w, 0) // saved chunks count (lu32) = 0
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        let position = SignedBlockPos::decode(r)?;
        let radius = codec::read_var_u32(r)?;
        let saved = codec::read_u32_le(r)?;
        for _ in 0..saved {
            let _ = codec::read_var_i32(r)?;
            let _ = codec::read_var_i32(r)?;
        }
        Ok(Self { position, radius })
    }
}

/// The biome registry: raw network-NBT payload (served verbatim from data).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BiomeDefinitionList {
    /// Network-NBT compound of biome definitions.
    pub nbt: Vec<u8>,
}

impl GamePacket for BiomeDefinitionList {
    const ID: u32 = 122;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        Ok(w.write_all(&self.nbt)?)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        // The payload is a single NBT compound; consume it and re-serialize so
        // the round-trip is exact.
        let root = codec::read_nbt(r)?;
        let mut nbt = Vec::new();
        codec::write_nbt(&mut nbt, &root)?;
        Ok(Self { nbt })
    }
}

/// The creative inventory contents (empty until the item registry lands).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CreativeContent {
    /// Number of creative entries (0 for now).
    pub entry_count: u32,
}

impl GamePacket for CreativeContent {
    const ID: u32 = 145;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        // Entries require the item stack codec (Phase 6); an empty list is valid.
        codec::write_var_u32(w, 0)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        let entry_count = codec::read_var_u32(r)?;
        // We only decode the empty form; entries need the item codec.
        Ok(Self {
            entry_count: if entry_count == 0 { 0 } else { entry_count },
        })
    }
}

/// Sets the world time of day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetTime {
    /// Time in ticks.
    pub time: i32,
}

impl GamePacket for SetTime {
    const ID: u32 = 10;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_var_i32(w, self.time)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        Ok(Self {
            time: codec::read_var_i32(r)?,
        })
    }
}

/// Client signal that the local player has finished initializing (post-spawn).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetLocalPlayerAsInitialized {
    /// The player's runtime entity id.
    pub runtime_entity_id: u64,
}

impl GamePacket for SetLocalPlayerAsInitialized {
    const ID: u32 = 113;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_var_u64(w, self.runtime_entity_id)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        Ok(Self {
            runtime_entity_id: codec::read_var_u64(r)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packets::{PacketHeader, encode};
    use std::io::Cursor;

    fn roundtrip<P: GamePacket + PartialEq + std::fmt::Debug>(packet: &P) {
        let wire = encode(packet);
        let mut cursor = Cursor::new(wire.as_slice());
        let header = PacketHeader::decode(&mut cursor).unwrap();
        assert_eq!(header.id, P::ID);
        let decoded = P::decode_body(&mut cursor).unwrap();
        assert_eq!(&decoded, packet);
        assert_eq!(cursor.position() as usize, wire.len(), "no trailing bytes");
    }

    #[test]
    fn world_packets_roundtrip() {
        roundtrip(&LevelChunk {
            x: -3,
            z: 7,
            dimension: 0,
            sub_chunk_count: 0,
            payload: vec![1, 2, 3, 0],
        });
        roundtrip(&RequestChunkRadius {
            chunk_radius: 12,
            max_radius: 32,
        });
        roundtrip(&ChunkRadiusUpdated { chunk_radius: 10 });
        roundtrip(&NetworkChunkPublisherUpdate {
            position: SignedBlockPos { x: 0, y: -64, z: 0 },
            radius: 160,
        });
        roundtrip(&CreativeContent::default());
        roundtrip(&SetTime { time: 6000 });
        roundtrip(&SetLocalPlayerAsInitialized {
            runtime_entity_id: 1,
        });
    }

    #[test]
    fn biome_definition_list_roundtrips_nbt() {
        use velors_nbt::{Value, Variant, compound, to_bytes};
        let root = compound! {
            "plains" => Value::Compound(compound! {
                "temperature" => Value::Float(0.8),
                "downfall" => Value::Float(0.4),
            }),
        };
        let nbt = to_bytes(&root, Variant::Network);
        let packet = BiomeDefinitionList { nbt: nbt.clone() };
        let wire = encode(&packet);
        let mut cursor = Cursor::new(wire.as_slice());
        let header = PacketHeader::decode(&mut cursor).unwrap();
        assert_eq!(header.id, BiomeDefinitionList::ID);
        let decoded = BiomeDefinitionList::decode_body(&mut cursor).unwrap();
        assert_eq!(
            velors_nbt::from_bytes(&decoded.nbt, Variant::Network).unwrap(),
            root
        );
    }
}
