//! Game packet definitions for the native protocol version.
//!
//! Layouts per pmmp/BedrockProtocol, cross-checked against minecraft-data's
//! 1.21.50 (protocol 766) dump and CloudburstMC/Protocol. Only the login-flow
//! packets exist yet; world/gameplay packets arrive with their phases.

mod gameplay;
mod login_flow;
mod start_game;
pub mod types;
mod world;

pub use gameplay::{
    InventoryAction, InventoryTransaction, ItemStackWrapper, MovePlayer, PlayerAction,
    PlayerAuthInput, ReleaseItemData, TransactionData, UpdateBlock, UseItemData,
    UseItemOnEntityData, action_source, move_mode, player_action, update_flags, use_item_action,
};
pub use login_flow::*;
pub use start_game::{GameRule, GameRuleValue, ItemTypeEntry, StartGame};
pub use types::{BlockPos, SignedBlockPos, Vec2f, Vec3f};
pub use world::{
    BiomeDefinitionList, ChunkRadiusUpdated, CreativeContent, LevelChunk,
    NetworkChunkPublisherUpdate, RequestChunkRadius, SetLocalPlayerAsInitialized, SetTime,
};

use std::io::{Read, Write};

use crate::codec::{self, CodecError};

/// A Bedrock game packet with the native-version wire layout.
pub trait GamePacket: Sized {
    /// Packet id (the low 10 bits of the header VarUInt).
    const ID: u32;

    /// Encodes the body (everything after the header).
    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError>;
    /// Decodes the body.
    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError>;
}

/// The decoded VarUInt game-packet header: id plus split-screen sub-client ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PacketHeader {
    /// Packet id.
    pub id: u32,
    /// Sending sub-client (0 for the main player).
    pub sender_sub_id: u8,
    /// Target sub-client.
    pub target_sub_id: u8,
}

impl PacketHeader {
    /// Reads a header VarUInt.
    pub fn decode<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        let raw = codec::read_var_u32(r)?;
        Ok(Self {
            id: raw & 0x3FF,
            sender_sub_id: ((raw >> 10) & 0x3) as u8,
            target_sub_id: ((raw >> 12) & 0x3) as u8,
        })
    }

    /// Writes a header VarUInt.
    pub fn encode<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        let raw = (self.id & 0x3FF)
            | (u32::from(self.sender_sub_id & 0x3) << 10)
            | (u32::from(self.target_sub_id & 0x3) << 12);
        codec::write_var_u32(w, raw)
    }
}

/// Encodes a packet with its header into a standalone buffer.
pub fn encode<P: GamePacket>(packet: &P) -> Vec<u8> {
    let mut out = Vec::with_capacity(64);
    let header = PacketHeader {
        id: P::ID,
        sender_sub_id: 0,
        target_sub_id: 0,
    };
    // Writing to a Vec cannot fail.
    let _ = header.encode(&mut out);
    let _ = packet.encode_body(&mut out);
    out
}

/// Decodes a packet body after [`PacketHeader::decode`] consumed the header.
pub fn decode_body<P: GamePacket, R: Read>(r: &mut R) -> Result<P, CodecError> {
    P::decode_body(r)
}
