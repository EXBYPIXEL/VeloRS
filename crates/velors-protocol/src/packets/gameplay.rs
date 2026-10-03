//! Gameplay packets for block interaction (protocol 766): block updates,
//! player actions, and inventory transactions.
//!
//! Layouts per pmmp BedrockProtocol 35.0.3+bedrock-1.21.50 (`UpdateBlockPacket`,
//! `PlayerActionPacket`, `InventoryTransactionPacket` and its transaction-data
//! types). The item stack here is the legacy transaction wire form; the full
//! item registry and stack-request pipeline land in Phase 6.

use std::io::{Read, Write};

use super::GamePacket;
use super::types::{BlockPos, Vec2f, Vec3f};
use crate::codec::{self, CodecError};

/// Server-authoritative movement input (protocol 766, id 144), sent every
/// client tick. Velors decodes the leading movement fields it acts on —
/// rotation, position (the client sends *eye* position), move vector and head
/// yaw; the input bitset and item/stack/vehicle tails are left unparsed until
/// those systems are wired (a partial decode is safe: each packet is
/// length-delimited by the batch splitter).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerAuthInput {
    /// Pitch (`x`) and yaw (`z`), degrees.
    pub rotation: Vec2f,
    /// Absolute eye-level player position (subtract 1.62 for feet).
    pub position: Vec3f,
    /// Analog move intent (`x` strafe, `z` forward), −1..=1.
    pub move_vector: Vec2f,
    /// Head yaw, degrees.
    pub head_yaw: f32,
}

impl GamePacket for PlayerAuthInput {
    const ID: u32 = 144;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        self.rotation.encode(w)?;
        self.position.encode(w)?;
        self.move_vector.encode(w)?;
        codec::write_f32_le(w, self.head_yaw)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        Ok(Self {
            rotation: Vec2f::decode(r)?,
            position: Vec3f::decode(r)?,
            move_vector: Vec2f::decode(r)?,
            head_yaw: codec::read_f32_le(r)?,
        })
    }
}

/// `MovePlayer` position modes.
pub mod move_mode {
    /// Ordinary interpolated move.
    pub const NORMAL: u8 = 0;
    /// Snap the client hard to this position (used for anti-cheat corrections).
    pub const RESET: u8 = 1;
    /// Teleport.
    pub const TELEPORT: u8 = 2;
    /// Rotation only.
    pub const ROTATION: u8 = 3;
}

/// Moves or corrects a player entity (protocol 766, id 19). The server sends
/// this with [`move_mode::RESET`] to snap a client back after a rejected move.
/// Position is at *eye* level (feet + 1.62), matching what the client sends.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MovePlayer {
    /// The moved player's runtime entity id.
    pub runtime_id: u64,
    /// Eye-level position.
    pub position: Vec3f,
    /// Pitch (`x`) and yaw (`z`), degrees.
    pub rotation: Vec2f,
    /// Head yaw, degrees.
    pub head_yaw: f32,
    /// Position mode (see [`move_mode`]).
    pub mode: u8,
    /// Whether the player is on the ground.
    pub on_ground: bool,
    /// Ridden entity runtime id (0 = none).
    pub riding_runtime_id: u64,
    /// Server tick.
    pub tick: u64,
}

impl GamePacket for MovePlayer {
    const ID: u32 = 19;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_var_u64(w, self.runtime_id)?;
        self.position.encode(w)?;
        self.rotation.encode(w)?;
        codec::write_f32_le(w, self.head_yaw)?;
        codec::write_u8(w, self.mode)?;
        codec::write_bool(w, self.on_ground)?;
        codec::write_var_u64(w, self.riding_runtime_id)?;
        codec::write_var_u64(w, self.tick)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        Ok(Self {
            runtime_id: codec::read_var_u64(r)?,
            position: Vec3f::decode(r)?,
            rotation: Vec2f::decode(r)?,
            head_yaw: codec::read_f32_le(r)?,
            mode: codec::read_u8(r)?,
            on_ground: codec::read_bool(r)?,
            riding_runtime_id: codec::read_var_u64(r)?,
            tick: codec::read_var_u64(r)?,
        })
    }
}

/// Tells clients a block changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpdateBlock {
    /// The changed block's position.
    pub position: BlockPos,
    /// New block state runtime id.
    pub block_runtime_id: u32,
    /// Update flags (see [`update_flags`]).
    pub flags: u32,
    /// Storage layer (0 normal, 1 liquid).
    pub layer: u32,
}

/// `UpdateBlock` flag bits.
pub mod update_flags {
    /// Update neighbor blocks too.
    pub const NEIGHBORS: u32 = 0b0001;
    /// Send the change to network observers (the standard flag).
    pub const NETWORK: u32 = 0b0010;
}

impl GamePacket for UpdateBlock {
    const ID: u32 = 21;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        self.position.encode(w)?;
        codec::write_var_u32(w, self.block_runtime_id)?;
        codec::write_var_u32(w, self.flags)?;
        codec::write_var_u32(w, self.layer)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        Ok(Self {
            position: BlockPos::decode(r)?,
            block_runtime_id: codec::read_var_u32(r)?,
            flags: codec::read_var_u32(r)?,
            layer: codec::read_var_u32(r)?,
        })
    }
}

/// Client action notifications (start/stop breaking, jumping, respawn, ...).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerAction {
    /// The acting player's runtime entity id.
    pub actor_runtime_id: u64,
    /// Action id (see [`player_action`]).
    pub action: i32,
    /// Targeted block position.
    pub position: BlockPos,
    /// Result position (block placement prediction).
    pub result_position: BlockPos,
    /// Targeted block face.
    pub face: i32,
}

/// `PlayerAction` action ids used by the block-breaking flow.
pub mod player_action {
    /// Started breaking a block (survival swing).
    pub const START_BREAK: i32 = 0;
    /// Aborted breaking.
    pub const ABORT_BREAK: i32 = 1;
    /// Finished the breaking animation.
    pub const STOP_BREAK: i32 = 2;
    /// Creative-mode instant block destroy.
    pub const CREATIVE_PLAYER_DESTROY_BLOCK: i32 = 13;
    /// Client predicts this block will be destroyed.
    pub const PREDICT_DESTROY_BLOCK: i32 = 26;
    /// Client continues destroying (crack progress).
    pub const CONTINUE_DESTROY_BLOCK: i32 = 27;
}

impl GamePacket for PlayerAction {
    const ID: u32 = 36;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_var_u64(w, self.actor_runtime_id)?;
        codec::write_var_i32(w, self.action)?;
        self.position.encode(w)?;
        self.result_position.encode(w)?;
        codec::write_var_i32(w, self.face)
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        Ok(Self {
            actor_runtime_id: codec::read_var_u64(r)?,
            action: codec::read_var_i32(r)?,
            position: BlockPos::decode(r)?,
            result_position: BlockPos::decode(r)?,
            face: codec::read_var_i32(r)?,
        })
    }
}

/// The legacy transaction-wire item stack (`getItemStackWrapper`).
///
/// Enough to identify what the client believes it is holding; NBT extra data
/// is carried opaquely.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ItemStackWrapper {
    /// Item network id; 0 = empty stack (no further fields on the wire).
    pub network_id: i32,
    /// Stack size.
    pub count: u16,
    /// Item metadata value.
    pub meta: u32,
    /// Server-authoritative stack net id, when the client sent one.
    pub stack_net_id: Option<i32>,
    /// Runtime id of the block this item places, or 0.
    pub block_runtime_id: i32,
    /// Opaque extra data blob (NBT + can-place/can-break lists).
    pub extra_data: Vec<u8>,
}

impl ItemStackWrapper {
    /// Encodes the stack.
    pub fn encode<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_var_i32(w, self.network_id)?;
        if self.network_id == 0 {
            return Ok(());
        }
        codec::write_u16_le(w, self.count)?;
        codec::write_var_u32(w, self.meta)?;
        codec::write_bool(w, self.stack_net_id.is_some())?;
        if let Some(id) = self.stack_net_id {
            codec::write_var_i32(w, id)?;
        }
        codec::write_var_i32(w, self.block_runtime_id)?;
        codec::write_var_u32(w, self.extra_data.len() as u32)?;
        Ok(w.write_all(&self.extra_data)?)
    }

    /// Decodes the stack.
    pub fn decode<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        let network_id = codec::read_var_i32(r)?;
        if network_id == 0 {
            return Ok(Self::default());
        }
        let count = codec::read_u16_le(r)?;
        let meta = codec::read_var_u32(r)?;
        let stack_net_id = if codec::read_bool(r)? {
            Some(codec::read_var_i32(r)?)
        } else {
            None
        };
        let block_runtime_id = codec::read_var_i32(r)?;
        let extra_data = codec::read_byte_array(r, "item extra data")?;
        Ok(Self {
            network_id,
            count,
            meta,
            stack_net_id,
            block_runtime_id,
            extra_data,
        })
    }
}

/// One slot-change entry in a legacy inventory transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventoryAction {
    /// Action source type (0 container, 2 world, 3 creative, 99999 todo).
    pub source_type: u32,
    /// Window id (container/todo sources).
    pub window_id: i32,
    /// Source flags (world source).
    pub source_flags: u32,
    /// Affected slot.
    pub inventory_slot: u32,
    /// Item previously in the slot (client's view).
    pub old_item: ItemStackWrapper,
    /// Item now in the slot (client's view).
    pub new_item: ItemStackWrapper,
}

/// Inventory-action source types.
pub mod action_source {
    /// A normal container window.
    pub const CONTAINER: u32 = 0;
    /// The world (item drop/pickup).
    pub const WORLD: u32 = 2;
    /// The creative inventory.
    pub const CREATIVE: u32 = 3;
    /// Not-yet-implemented windows (crafting internals).
    pub const TODO: u32 = 99_999;
}

impl InventoryAction {
    fn encode<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_var_u32(w, self.source_type)?;
        match self.source_type {
            action_source::CONTAINER | action_source::TODO => {
                codec::write_var_i32(w, self.window_id)?;
            }
            action_source::WORLD => codec::write_var_u32(w, self.source_flags)?,
            _ => {}
        }
        codec::write_var_u32(w, self.inventory_slot)?;
        self.old_item.encode(w)?;
        self.new_item.encode(w)
    }

    fn decode<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        let source_type = codec::read_var_u32(r)?;
        let mut window_id = 0;
        let mut source_flags = 0;
        match source_type {
            action_source::CONTAINER | action_source::TODO => {
                window_id = codec::read_var_i32(r)?;
            }
            action_source::WORLD => source_flags = codec::read_var_u32(r)?,
            action_source::CREATIVE => {}
            other => {
                return Err(CodecError::UnknownDiscriminant {
                    what: "inventory action source type",
                    value: i64::from(other),
                });
            }
        }
        Ok(Self {
            source_type,
            window_id,
            source_flags,
            inventory_slot: codec::read_var_u32(r)?,
            old_item: ItemStackWrapper::decode(r)?,
            new_item: ItemStackWrapper::decode(r)?,
        })
    }
}

/// `UseItem` transaction payload: clicking a block or the air with an item.
#[derive(Debug, Clone, PartialEq)]
pub struct UseItemData {
    /// 0 = click block (place), 1 = click air, 2 = break block.
    pub action_type: u32,
    /// Client-side input trigger (0 unknown, 1 press, 2 hold).
    pub trigger_type: u32,
    /// Clicked block position.
    pub block_position: BlockPos,
    /// Clicked face.
    pub face: i32,
    /// Hotbar slot in use.
    pub hotbar_slot: i32,
    /// Item the client believes it is holding.
    pub item_in_hand: ItemStackWrapper,
    /// Player position at click time.
    pub player_position: Vec3f,
    /// Click position within the block.
    pub click_position: Vec3f,
    /// Runtime id of the clicked block (client's view).
    pub block_runtime_id: u32,
    /// Client's predicted interaction result (0 success, 1 failure).
    pub client_interact_prediction: u32,
}

/// `UseItem` action types.
pub mod use_item_action {
    /// Click on a block: placement or interaction.
    pub const CLICK_BLOCK: u32 = 0;
    /// Click the air (throw/eat/aim).
    pub const CLICK_AIR: u32 = 1;
    /// Break the targeted block.
    pub const BREAK_BLOCK: u32 = 2;
}

/// `UseItemOnEntity` transaction payload.
#[derive(Debug, Clone, PartialEq)]
pub struct UseItemOnEntityData {
    /// Targeted entity's runtime id.
    pub actor_runtime_id: u64,
    /// 0 = interact, 1 = attack.
    pub action_type: u32,
    /// Hotbar slot in use.
    pub hotbar_slot: i32,
    /// Item the client believes it is holding.
    pub item_in_hand: ItemStackWrapper,
    /// Player position.
    pub player_position: Vec3f,
    /// Click position.
    pub click_position: Vec3f,
}

/// `ReleaseItem` transaction payload (bow release, eating finish).
#[derive(Debug, Clone, PartialEq)]
pub struct ReleaseItemData {
    /// 0 = release, 1 = consume.
    pub action_type: u32,
    /// Hotbar slot in use.
    pub hotbar_slot: i32,
    /// Item the client believes it is holding.
    pub item_in_hand: ItemStackWrapper,
    /// Player head position.
    pub head_position: Vec3f,
}

/// The typed payload of an inventory transaction.
#[derive(Debug, Clone, PartialEq)]
pub enum TransactionData {
    /// Type 0: plain slot changes (drops, inventory moves).
    Normal,
    /// Type 1: client/server mismatch resync request (never carries actions).
    Mismatch,
    /// Type 2: item used on a block or the air.
    UseItem(UseItemData),
    /// Type 3: item used on an entity.
    UseItemOnEntity(UseItemOnEntityData),
    /// Type 4: item released.
    ReleaseItem(ReleaseItemData),
}

impl TransactionData {
    fn type_id(&self) -> u32 {
        match self {
            Self::Normal => 0,
            Self::Mismatch => 1,
            Self::UseItem(_) => 2,
            Self::UseItemOnEntity(_) => 3,
            Self::ReleaseItem(_) => 4,
        }
    }
}

/// The legacy inventory transaction (block place/break still rides this).
#[derive(Debug, Clone, PartialEq)]
pub struct InventoryTransaction {
    /// Legacy item-stack request id (0 = none).
    pub legacy_request_id: i32,
    /// Slot changes claimed by the client.
    pub actions: Vec<InventoryAction>,
    /// The typed transaction payload.
    pub data: TransactionData,
}

/// Cap on client-declared list lengths, against allocation bombs.
const MAX_LIST_LEN: u32 = 4096;

fn checked_len<R: Read>(r: &mut R, what: &'static str) -> Result<u32, CodecError> {
    let len = codec::read_var_u32(r)?;
    if len > MAX_LIST_LEN {
        return Err(CodecError::LengthCap {
            what,
            got: len as usize,
            cap: MAX_LIST_LEN as usize,
        });
    }
    Ok(len)
}

impl GamePacket for InventoryTransaction {
    const ID: u32 = 30;

    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_var_i32(w, self.legacy_request_id)?;
        if self.legacy_request_id != 0 {
            codec::write_var_u32(w, 0)?; // no changed-slots entries
        }
        codec::write_var_u32(w, self.data.type_id())?;
        codec::write_var_u32(w, self.actions.len() as u32)?;
        for action in &self.actions {
            action.encode(w)?;
        }
        match &self.data {
            TransactionData::Normal | TransactionData::Mismatch => Ok(()),
            TransactionData::UseItem(d) => {
                codec::write_var_u32(w, d.action_type)?;
                codec::write_var_u32(w, d.trigger_type)?;
                d.block_position.encode(w)?;
                codec::write_var_i32(w, d.face)?;
                codec::write_var_i32(w, d.hotbar_slot)?;
                d.item_in_hand.encode(w)?;
                d.player_position.encode(w)?;
                d.click_position.encode(w)?;
                codec::write_var_u32(w, d.block_runtime_id)?;
                codec::write_var_u32(w, d.client_interact_prediction)
            }
            TransactionData::UseItemOnEntity(d) => {
                codec::write_var_u64(w, d.actor_runtime_id)?;
                codec::write_var_u32(w, d.action_type)?;
                codec::write_var_i32(w, d.hotbar_slot)?;
                d.item_in_hand.encode(w)?;
                d.player_position.encode(w)?;
                d.click_position.encode(w)
            }
            TransactionData::ReleaseItem(d) => {
                codec::write_var_u32(w, d.action_type)?;
                codec::write_var_i32(w, d.hotbar_slot)?;
                d.item_in_hand.encode(w)?;
                d.head_position.encode(w)
            }
        }
    }

    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        let legacy_request_id = codec::read_var_i32(r)?;
        if legacy_request_id != 0 {
            // Changed-slots hack entries: consumed, not used (Phase 6 territory).
            let count = checked_len(r, "changed slots")?;
            for _ in 0..count {
                let _container_id = codec::read_u8(r)?;
                let slots = checked_len(r, "changed slot indexes")?;
                for _ in 0..slots {
                    let _ = codec::read_u8(r)?;
                }
            }
        }

        let transaction_type = codec::read_var_u32(r)?;
        let action_count = checked_len(r, "inventory actions")?;
        let mut actions = Vec::with_capacity(action_count.min(64) as usize);
        for _ in 0..action_count {
            actions.push(InventoryAction::decode(r)?);
        }

        let data = match transaction_type {
            0 => TransactionData::Normal,
            1 => TransactionData::Mismatch,
            2 => TransactionData::UseItem(UseItemData {
                action_type: codec::read_var_u32(r)?,
                trigger_type: codec::read_var_u32(r)?,
                block_position: BlockPos::decode(r)?,
                face: codec::read_var_i32(r)?,
                hotbar_slot: codec::read_var_i32(r)?,
                item_in_hand: ItemStackWrapper::decode(r)?,
                player_position: Vec3f::decode(r)?,
                click_position: Vec3f::decode(r)?,
                block_runtime_id: codec::read_var_u32(r)?,
                client_interact_prediction: codec::read_var_u32(r)?,
            }),
            3 => TransactionData::UseItemOnEntity(UseItemOnEntityData {
                actor_runtime_id: codec::read_var_u64(r)?,
                action_type: codec::read_var_u32(r)?,
                hotbar_slot: codec::read_var_i32(r)?,
                item_in_hand: ItemStackWrapper::decode(r)?,
                player_position: Vec3f::decode(r)?,
                click_position: Vec3f::decode(r)?,
            }),
            4 => TransactionData::ReleaseItem(ReleaseItemData {
                action_type: codec::read_var_u32(r)?,
                hotbar_slot: codec::read_var_i32(r)?,
                item_in_hand: ItemStackWrapper::decode(r)?,
                head_position: Vec3f::decode(r)?,
            }),
            other => {
                return Err(CodecError::UnknownDiscriminant {
                    what: "inventory transaction type",
                    value: i64::from(other),
                });
            }
        };

        Ok(Self {
            legacy_request_id,
            actions,
            data,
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
        assert_eq!(
            cursor.position() as usize,
            wire.len(),
            "no trailing bytes after decode"
        );
    }

    fn stone_in_hand() -> ItemStackWrapper {
        ItemStackWrapper {
            network_id: 1,
            count: 64,
            meta: 0,
            stack_net_id: Some(5),
            block_runtime_id: 2403,
            extra_data: vec![0x00, 0x00], // empty NBT marker + no can-place/break
        }
    }

    #[test]
    fn update_block_roundtrips_including_negative_y() {
        roundtrip(&UpdateBlock {
            position: BlockPos {
                x: -3,
                y: -64,
                z: 17,
            },
            block_runtime_id: 2403,
            flags: update_flags::NETWORK | update_flags::NEIGHBORS,
            layer: 0,
        });
    }

    #[test]
    fn player_action_roundtrips() {
        roundtrip(&PlayerAction {
            actor_runtime_id: 1,
            action: player_action::START_BREAK,
            position: BlockPos { x: 5, y: 64, z: -5 },
            result_position: BlockPos { x: 5, y: 65, z: -5 },
            face: 1,
        });
    }

    #[test]
    fn player_auth_input_roundtrips_leading_fields() {
        roundtrip(&PlayerAuthInput {
            rotation: Vec2f { x: -12.5, z: 90.0 },
            position: Vec3f {
                x: 1.5,
                y: 67.62,
                z: -8.25,
            },
            move_vector: Vec2f { x: 0.0, z: 1.0 },
            head_yaw: 88.0,
        });
    }

    #[test]
    fn move_player_roundtrips() {
        roundtrip(&MovePlayer {
            runtime_id: 1,
            position: Vec3f {
                x: 0.5,
                y: 67.62,
                z: 0.5,
            },
            rotation: Vec2f { x: 0.0, z: 180.0 },
            head_yaw: 180.0,
            mode: move_mode::RESET,
            on_ground: true,
            riding_runtime_id: 0,
            tick: 0,
        });
    }

    #[test]
    fn use_item_transaction_roundtrips() {
        roundtrip(&InventoryTransaction {
            legacy_request_id: 0,
            actions: vec![InventoryAction {
                source_type: action_source::CONTAINER,
                window_id: 0,
                source_flags: 0,
                inventory_slot: 3,
                old_item: stone_in_hand(),
                new_item: ItemStackWrapper::default(),
            }],
            data: TransactionData::UseItem(UseItemData {
                action_type: use_item_action::CLICK_BLOCK,
                trigger_type: 1,
                block_position: BlockPos { x: 1, y: 64, z: 2 },
                face: 1,
                hotbar_slot: 3,
                item_in_hand: stone_in_hand(),
                player_position: Vec3f {
                    x: 0.5,
                    y: 66.62,
                    z: 0.5,
                },
                click_position: Vec3f {
                    x: 0.5,
                    y: 1.0,
                    z: 0.5,
                },
                block_runtime_id: 10_539,
                client_interact_prediction: 0,
            }),
        });
    }

    #[test]
    fn break_block_transaction_roundtrips() {
        roundtrip(&InventoryTransaction {
            legacy_request_id: 0,
            actions: Vec::new(),
            data: TransactionData::UseItem(UseItemData {
                action_type: use_item_action::BREAK_BLOCK,
                trigger_type: 0,
                block_position: BlockPos { x: 0, y: 64, z: 0 },
                face: 1,
                hotbar_slot: 0,
                item_in_hand: ItemStackWrapper::default(),
                player_position: Vec3f {
                    x: 0.5,
                    y: 66.62,
                    z: 0.5,
                },
                click_position: Vec3f {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                block_runtime_id: 2403,
                client_interact_prediction: 0,
            }),
        });
    }

    #[test]
    fn other_transaction_variants_roundtrip() {
        roundtrip(&InventoryTransaction {
            legacy_request_id: 0,
            actions: Vec::new(),
            data: TransactionData::UseItemOnEntity(UseItemOnEntityData {
                actor_runtime_id: 9,
                action_type: 1,
                hotbar_slot: 0,
                item_in_hand: ItemStackWrapper::default(),
                player_position: Vec3f {
                    x: 1.0,
                    y: 2.0,
                    z: 3.0,
                },
                click_position: Vec3f {
                    x: 0.1,
                    y: 0.2,
                    z: 0.3,
                },
            }),
        });
        roundtrip(&InventoryTransaction {
            legacy_request_id: 0,
            actions: Vec::new(),
            data: TransactionData::ReleaseItem(ReleaseItemData {
                action_type: 0,
                hotbar_slot: 2,
                item_in_hand: stone_in_hand(),
                head_position: Vec3f {
                    x: 0.5,
                    y: 68.0,
                    z: 0.5,
                },
            }),
        });
    }

    #[test]
    fn malformed_transactions_error_cleanly() {
        // Unknown transaction type.
        let mut body = Vec::new();
        codec::write_var_i32(&mut body, 0).unwrap();
        codec::write_var_u32(&mut body, 7).unwrap(); // bogus type
        codec::write_var_u32(&mut body, 0).unwrap();
        assert!(InventoryTransaction::decode_body(&mut Cursor::new(body.as_slice())).is_err());

        // Absurd action count must not allocate/loop unbounded.
        let mut body = Vec::new();
        codec::write_var_i32(&mut body, 0).unwrap();
        codec::write_var_u32(&mut body, 0).unwrap();
        codec::write_var_u32(&mut body, u32::MAX).unwrap();
        assert!(InventoryTransaction::decode_body(&mut Cursor::new(body.as_slice())).is_err());

        // Truncated input.
        assert!(InventoryTransaction::decode_body(&mut Cursor::new(&[0x00][..])).is_err());
    }
}
