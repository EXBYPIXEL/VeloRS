//! Bedrock protocol 766 (Minecraft 1.21.50) packet builders/parsers,
//! ported byte-for-byte from `minecraft-bedrock-server/server.py`
//! (packet IDs ~103-181, builders ~6972-7831, parsers ~7832-8421,
//! creative/misc builders ~8422-8760, plus the inline login/spawn
//! packets and the effect/title/sound/scoreboard builders ~8884-8960
//! and AvailableCommands/CommandOutput ~9677-9776).
//!
//! Conventions (same as Python):
//! - Builders return the full packet: varuint packet id + payload.
//! - Parsers take the payload *without* the packet id.
//! - Positions in [`PlayerState`] are feet positions; eye offset is
//!   applied only where the wire format is eye-based (+1.621 in
//!   StartGame and in the MoveActorAbsolute broadcast of a *player*
//!   to other players, +1.62 in MovePlayer /
//!   CorrectPlayerMovePrediction). AddPlayer / AddActor /
//!   AddItemActor and MoveActorAbsolute for non-player actors are
//!   feet-based (plus the per-type offset in [`entity_wire_y_offset`]);
//!   sending feet+1.621 there made mobs float ~1.6 blocks, while
//!   sending bare feet for a player made other clients render that
//!   player sunk ~1.62 blocks into the ground.

use crate::codec::{Reader, Writer, EMPTY_NBT};
use crate::config;
use crate::registry::{actor_identifiers_nbt, biome_definitions_nbt, registry};
use velors_core::nbt::BedrockNetworkWriter;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

/// Packet ID constants, identical names/values to server.py.
pub mod ids {
    pub const PK_LOGIN: u64 = 0x01;
    pub const PK_PLAY_STATUS: u64 = 0x02;
    pub const PK_DISCONNECT: u64 = 0x05;
    pub const PK_RESOURCE_PACKS_INFO: u64 = 0x06;
    pub const PK_RESOURCE_PACK_STACK: u64 = 0x07;
    pub const PK_RESOURCE_PACK_CLIENT_RESPONSE: u64 = 0x08;
    pub const PK_TEXT: u64 = 0x09;
    pub const PK_SET_TIME: u64 = 0x0A;
    pub const PK_START_GAME: u64 = 0x0B;
    pub const PK_ADD_PLAYER: u64 = 0x0C;
    pub const PK_ADD_ACTOR: u64 = 0x0D;
    pub const PK_REMOVE_ACTOR: u64 = 0x0E;
    pub const PK_ADD_ITEM_ACTOR: u64 = 0x0F;
    pub const PK_TAKE_ITEM_ACTOR: u64 = 0x11;
    pub const PK_MOVE_ACTOR_ABSOLUTE: u64 = 0x12;
    pub const PK_MOVE_PLAYER: u64 = 0x13;
    pub const PK_UPDATE_BLOCK: u64 = 0x15;
    pub const PK_LEVEL_EVENT: u64 = 0x19;
    pub const PK_BLOCK_EVENT: u64 = 0x1A;
    pub const PK_MOB_EFFECT: u64 = 0x1C;
    pub const PK_UPDATE_ATTRIBUTES: u64 = 0x1D;
    pub const PK_INVENTORY_TRANSACTION: u64 = 0x1E;
    pub const PK_MOB_EQUIPMENT: u64 = 0x1F;
    pub const PK_MOB_ARMOR_EQUIPMENT: u64 = 0x20;
    pub const PK_INTERACT: u64 = 0x21;
    pub const PK_BLOCK_PICK_REQUEST: u64 = 0x22;
    pub const PK_ACTOR_PICK_REQUEST: u64 = 0x23;
    pub const PK_PLAYER_ACTION: u64 = 0x24;
    pub const PK_SET_ACTOR_DATA: u64 = 0x27;
    pub const PK_SET_ACTOR_MOTION: u64 = 0x28;
    pub const PK_SET_ACTOR_LINK: u64 = 0x29;
    pub const PK_SET_HEALTH: u64 = 0x2A;
    pub const PK_SET_SPAWN_POSITION: u64 = 0x2B;
    pub const PK_ANIMATE: u64 = 0x2C;
    pub const PK_RESPAWN: u64 = 0x2D;
    pub const PK_CONTAINER_OPEN: u64 = 0x2E;
    pub const PK_CONTAINER_CLOSE: u64 = 0x2F;
    pub const PK_PLAYER_HOTBAR: u64 = 0x30;
    pub const PK_INVENTORY_CONTENT: u64 = 0x31;
    pub const PK_INVENTORY_SLOT: u64 = 0x32;
    pub const PK_CONTAINER_SET_DATA: u64 = 0x33;
    pub const PK_CRAFTING_DATA: u64 = 0x34;
    pub const PK_BLOCK_ACTOR_DATA: u64 = 0x38;
    pub const PK_LEVEL_CHUNK: u64 = 0x3A;
    pub const PK_SET_DIFFICULTY: u64 = 0x3C;
    pub const PK_CHANGE_DIMENSION: u64 = 0x3D;
    pub const PK_SET_PLAYER_GAME_TYPE: u64 = 0x3E;
    pub const PK_PLAYER_LIST: u64 = 0x3F;
    pub const PK_PLAYER_SKIN: u64 = 0x5D;
    pub const PK_REQUEST_CHUNK_RADIUS: u64 = 0x45;
    pub const PK_CHUNK_RADIUS_UPDATED: u64 = 0x46;
    pub const PK_GAME_RULES_CHANGED: u64 = 0x48;
    pub const PK_BOSS_EVENT: u64 = 0x4A;
    pub const PK_AVAILABLE_COMMANDS: u64 = 0x4C;
    pub const PK_COMMAND_REQUEST: u64 = 0x4D;
    pub const PK_COMMAND_OUTPUT: u64 = 0x4F;
    pub const PK_TRANSFER: u64 = 0x55;
    pub const PK_PLAY_SOUND: u64 = 0x56;
    pub const PK_STOP_SOUND: u64 = 0x57;
    pub const PK_SET_TITLE: u64 = 0x58;
    pub const PK_SET_DEFAULT_GAME_TYPE: u64 = 0x69;
    pub const PK_REMOVE_OBJECTIVE: u64 = 0x6A;
    pub const PK_SET_DISPLAY_OBJECTIVE: u64 = 0x6B;
    pub const PK_SET_SCORE: u64 = 0x6C;
    pub const PK_SET_LOCAL_PLAYER_AS_INITIALIZED: u64 = 0x71;
    pub const PK_UPDATE_SOFT_ENUM: u64 = 0x72;
    pub const PK_SPAWN_PARTICLE_EFFECT: u64 = 0x76;
    pub const PK_AVAILABLE_ACTOR_IDENTIFIERS: u64 = 0x77;
    pub const PK_NETWORK_CHUNK_PUBLISHER_UPDATE: u64 = 0x79;
    pub const PK_BIOME_DEFINITION_LIST: u64 = 0x7A;
    pub const PK_NETWORK_SETTINGS: u64 = 0x8F;
    pub const PK_PLAYER_AUTH_INPUT: u64 = 0x90;
    pub const PK_CREATIVE_CONTENT: u64 = 0x91;
    pub const PK_ITEM_STACK_REQUEST: u64 = 0x93;
    pub const PK_ITEM_STACK_RESPONSE: u64 = 0x94;
    pub const PK_UPDATE_PLAYER_GAME_TYPE: u64 = 0x97;
    pub const PK_CORRECT_PLAYER_MOVE_PREDICTION: u64 = 0xA1;
    pub const PK_REQUEST_ABILITY: u64 = 0xB8;
    pub const PK_UPDATE_ABILITIES: u64 = 0xBB;
    pub const PK_UPDATE_ADVENTURE_SETTINGS: u64 = 0xBC;
    pub const PK_REQUEST_NETWORK_SETTINGS: u64 = 0xC1;
    pub const PK_SERVERBOUND_LOADING_SCREEN: u64 = 0x138;
    pub const PK_COMPLETED_USING_ITEM: u64 = 0x8E;
    pub const PK_LEVEL_SOUND_EVENT: u64 = 0x7B;
    // ActorEvent is defined out of order in Python (after AddActor).
    pub const PK_ACTOR_EVENT: u64 = 0x1B;

    // BH-lane1: protocol-766 IDs that were missing here (PocketMine
    // ProtocolInfo / gophertunnel packet registry). Several were
    // re-declared locally in server.rs (AddPainting 0x16, ModalForm
    // 0x64/0x65, PlayerEnchantOptions 0x92) — coordinator can now
    // import these instead. IDs only where no builder/parser exists
    // yet are marked in PARALLEL_NOTES (BH-lane1) as unwired gaps;
    // nothing here changes the heavy-join stagger.
    pub const PK_SERVER_TO_CLIENT_HANDSHAKE: u64 = 0x03;
    pub const PK_CLIENT_TO_SERVER_HANDSHAKE: u64 = 0x04;
    pub const PK_SERVER_PLAYER_POST_MOVE_POSITION: u64 = 0x10;
    pub const PK_ADD_PAINTING: u64 = 0x16;
    pub const PK_HURT_ARMOR: u64 = 0x26;
    pub const PK_GUI_DATA_PICK_ITEM: u64 = 0x36;
    pub const PK_SET_COMMANDS_ENABLED: u64 = 0x3B;
    pub const PK_SIMPLE_EVENT: u64 = 0x40;
    pub const PK_LEGACY_TELEMETRY_EVENT: u64 = 0x41;
    pub const PK_SPAWN_EXPERIENCE_ORB: u64 = 0x42;
    pub const PK_CLIENTBOUND_MAP_ITEM_DATA: u64 = 0x43;
    pub const PK_MAP_INFO_REQUEST: u64 = 0x44;
    pub const PK_CAMERA: u64 = 0x49;
    pub const PK_SHOW_CREDITS: u64 = 0x4B;
    pub const PK_COMMAND_BLOCK_UPDATE: u64 = 0x4E;
    pub const PK_UPDATE_TRADE: u64 = 0x50;
    pub const PK_UPDATE_EQUIP: u64 = 0x51;
    pub const PK_RESOURCE_PACK_DATA_INFO: u64 = 0x52;
    pub const PK_RESOURCE_PACK_CHUNK_DATA: u64 = 0x53;
    pub const PK_RESOURCE_PACK_CHUNK_REQUEST: u64 = 0x54;
    pub const PK_ADD_BEHAVIOR_TREE: u64 = 0x59;
    pub const PK_STRUCTURE_BLOCK_UPDATE: u64 = 0x5A;
    pub const PK_SHOW_STORE_OFFER: u64 = 0x5B;
    pub const PK_PURCHASE_RECEIPT: u64 = 0x5C;
    pub const PK_SUB_CLIENT_LOGIN: u64 = 0x5E;
    pub const PK_AUTOMATION_CLIENT_CONNECT: u64 = 0x5F;
    pub const PK_SET_LAST_HURT_BY: u64 = 0x60;
    pub const PK_BOOK_EDIT: u64 = 0x61;
    pub const PK_NPC_REQUEST: u64 = 0x62;
    pub const PK_PHOTO_TRANSFER: u64 = 0x63;
    pub const PK_MODAL_FORM_REQUEST: u64 = 0x64;
    pub const PK_MODAL_FORM_RESPONSE: u64 = 0x65;
    pub const PK_SERVER_SETTINGS_REQUEST: u64 = 0x66;
    pub const PK_SERVER_SETTINGS_RESPONSE: u64 = 0x67;
    pub const PK_SHOW_PROFILE: u64 = 0x68;
    pub const PK_LAB_TABLE: u64 = 0x6D;
    pub const PK_UPDATE_BLOCK_SYNCED: u64 = 0x6E;
    pub const PK_MOVE_ACTOR_DELTA: u64 = 0x6F;
    pub const PK_SET_SCOREBOARD_IDENTITY: u64 = 0x70;
    pub const PK_NETWORK_STACK_LATENCY: u64 = 0x73;
    pub const PK_LEVEL_EVENT_GENERIC: u64 = 0x7C;
    pub const PK_LECTERN_UPDATE: u64 = 0x7D;
    pub const PK_CLIENT_CACHE_STATUS: u64 = 0x81;
    pub const PK_ON_SCREEN_TEXTURE_ANIMATION: u64 = 0x82;
    pub const PK_MAP_CREATE_LOCKED_COPY: u64 = 0x83;
    pub const PK_STRUCTURE_TEMPLATE_DATA_REQUEST: u64 = 0x84;
    pub const PK_STRUCTURE_TEMPLATE_DATA_RESPONSE: u64 = 0x85;
    pub const PK_CLIENT_CACHE_BLOB_STATUS: u64 = 0x87;
    pub const PK_CLIENT_CACHE_MISS_RESPONSE: u64 = 0x88;
    pub const PK_EDUCATION_SETTINGS: u64 = 0x89;
    pub const PK_EMOTE: u64 = 0x8A;
    pub const PK_MULTIPLAYER_SETTINGS: u64 = 0x8B;
    pub const PK_SETTINGS_COMMAND: u64 = 0x8C;
    pub const PK_ANVIL_DAMAGE: u64 = 0x8D;
    pub const PK_PLAYER_ENCHANT_OPTIONS: u64 = 0x92;
    pub const PK_PLAYER_ARMOR_DAMAGE: u64 = 0x95;
    pub const PK_CODE_BUILDER: u64 = 0x96;
    pub const PK_EMOTE_LIST: u64 = 0x98;
    pub const PK_DEBUG_INFO: u64 = 0x9B;
    pub const PK_PACKET_VIOLATION_WARNING: u64 = 0x9C;
    pub const PK_MOTION_PREDICTION_HINTS: u64 = 0x9D;
    pub const PK_ANIMATE_ENTITY: u64 = 0x9E;
    pub const PK_CAMERA_SHAKE: u64 = 0x9F;
    pub const PK_PLAYER_FOG: u64 = 0xA0;
    pub const PK_ITEM_REGISTRY: u64 = 0xA2;
    pub const PK_SYNC_ACTOR_PROPERTY: u64 = 0xA5;
    pub const PK_ADD_VOLUME_ENTITY: u64 = 0xA6;
    pub const PK_REMOVE_VOLUME_ENTITY: u64 = 0xA7;
    pub const PK_NPC_DIALOGUE: u64 = 0xA9;
    pub const PK_UPDATE_SUB_CHUNK_BLOCKS: u64 = 0xAC;
    pub const PK_SUB_CHUNK: u64 = 0xAE;
    pub const PK_SUB_CHUNK_REQUEST: u64 = 0xAF;
    pub const PK_PLAYER_START_ITEM_COOLDOWN: u64 = 0xB0;
    pub const PK_SCRIPT_MESSAGE: u64 = 0xB1;
    pub const PK_TICKING_AREAS_LOAD_STATUS: u64 = 0xB3;
    pub const PK_DIMENSION_DATA: u64 = 0xB4;
    pub const PK_CHANGE_MOB_PROPERTY: u64 = 0xB6;
    pub const PK_REQUEST_PERMISSIONS: u64 = 0xB9;
    pub const PK_TOAST_REQUEST: u64 = 0xBA;
    pub const PK_DEATH_INFO: u64 = 0xBD;
    pub const PK_FEATURE_REGISTRY: u64 = 0xBF;
    pub const PK_SERVER_STATS: u64 = 0xC0;
    pub const PK_UPDATE_CLIENT_INPUT_LOCKS: u64 = 0xC4;
    pub const PK_CAMERA_PRESETS: u64 = 0xC6;
    pub const PK_UNLOCKED_RECIPES: u64 = 0xC7;
    pub const PK_CAMERA_INSTRUCTION: u64 = 0x12C;
    pub const PK_TRIM_DATA: u64 = 0x12E;
    pub const PK_OPEN_SIGN: u64 = 0x12F;
    pub const PK_PLAYER_TOGGLE_CRAFTER_SLOT_REQUEST: u64 = 0x132;
    pub const PK_SET_PLAYER_INVENTORY_OPTIONS: u64 = 0x133;
    pub const PK_SET_HUD: u64 = 0x134;
    pub const PK_AWARD_ACHIEVEMENT: u64 = 0x135;
    pub const PK_CLIENTBOUND_CLOSE_FORM: u64 = 0x136;
}
pub use ids::*;

/// Heavy join/dimension packets (black-screen gate): the big
/// catalogues AvailableCommands (76), CreativeContent (145) and
/// CraftingData (52), plus the skin-bearing PlayerList TYPE_ADD
/// (63, action byte 0) and PlayerSkin (93). PlayerList
/// TYPE_REMOVE (63, action 1) is a few bytes and is NOT heavy;
/// a PlayerList with a missing/unknown action byte is treated
/// as TYPE_ADD (fail closed: delay only, never a gate bypass
/// for a truncated skin packet).
/// This is the canonical classification; `server.rs`'s session
/// HeavyGate (`HeavyKind`) mirrors it and should delegate here
/// so the two cannot drift.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeavyPacket {
    /// 76 / 145 / 52: heavy by id alone, whatever the size
    /// (even the 6-byte empty CraftingData: conservative,
    /// delay only).
    Big,
    /// 63 TYPE_ADD (action 0, full skin) or missing/unknown
    /// action (fail closed; only action 1 REMOVE is light).
    PlayerListAdd,
    /// 93: skin-bearing update, gated like PlayerListAdd but
    /// never the pre-spawn own-skin entry.
    PlayerSkin,
}

/// Classify one full packet (varuint header + payload) for
/// the heavy gate. `None` for non-heavy packets and for a
/// truncated/overlong (>5-byte) varuint header. A
/// non-canonical (padded) varuint still classifies by
/// value, as the gate has always done.
///
/// The header is NOT the bare id: bits 0..10 are the packet
/// id, bits 10..12 the sender sub-client and bits 12..14
/// the target sub-client (`codec::Writer::packet_header`).
/// Masking to the id field is load-bearing — matching the
/// whole header value let any heavy packet built with a
/// non-zero sub-client (e.g. CreativeContent header
/// 145 | 1<<10) sail past the gate ungated, exactly the
/// join burst the gate exists to pace. Reserved bits above
/// 14 mask away too (fail closed: delay only).
pub fn heavy_packet_kind(packet: &[u8]) -> Option<HeavyPacket> {
    let mut header: u64 = 0;
    let mut id_len = None;
    for (i, &b) in packet.iter().take(5).enumerate() {
        header |= ((b & 0x7f) as u64) << (7 * i);
        if b & 0x80 == 0 {
            id_len = Some(i + 1);
            break;
        }
    }
    let id = header & 0x3FF;
    match id {
        PK_AVAILABLE_COMMANDS | PK_CREATIVE_CONTENT
        | PK_CRAFTING_DATA if id_len.is_some() => {
            Some(HeavyPacket::Big)
        }
        PK_PLAYER_LIST if id_len.is_some() => match id_len
            .and_then(|n| packet.get(n))
        {
            // Only the exact TYPE_REMOVE action is light.
            Some(1) => None,
            _ => Some(HeavyPacket::PlayerListAdd),
        },
        PK_PLAYER_SKIN if id_len.is_some() => {
            Some(HeavyPacket::PlayerSkin)
        }
        _ => None,
    }
}

/// True if `packet` must go through the heavy gate.
pub fn is_heavy_packet(packet: &[u8]) -> bool {
    heavy_packet_kind(packet).is_some()
}

// ---------------------------------------------------------------------------
// Plain data structs (no server/session dependency)
// ---------------------------------------------------------------------------

// Local tuple spellings, gated crate-private: the single owner of
// position types is `velors_core::position`/`geometry`; these remain
// parallel inside the root crate until integrator rewiring deletes them.
pub(crate) type Vec3 = (f32, f32, f32);
pub(crate) type BlockPos = (i32, i32, i32);
pub type ParseResult<T> = Result<T, String>;

/// Contents of a bundle stack: the stacks stored inside it plus
/// the index of the item currently selected in the bundle UI
/// (-1 = none selected, vanilla's default). `selected` is pure
/// UI state, so equality ignores it (and every inner stack's
/// `stack_id`, recursively): two bundles holding the same
/// items are the same item however the selection sits and
/// whatever ids the inner stacks were built with.
///
/// Canonical form (harmonised with items.rs `store_into` and
/// the containers/crafting `Stack`s): an empty bundle is
/// `ItemStack.bundle == None`; `Some` with empty `items` is
/// tolerated from `bundle_data_mut` but compares equal to
/// `None` (see `ItemStack: PartialEq` / `same_item`).
///
/// WIRE GAP BH77 (do not invent): contents do NOT ride the
/// wire yet — `write_stack_extra` emits the same extra data
/// for a filled bundle as for an empty one and the readers
/// return `bundle: None` (they do strictly validate the
/// extra-data envelope and preserve any LE-NBT compound as
/// `ItemStack.nbt`; see `parse_stack_extra` and the merge
/// prerequisite `velors_core::nbt::bedrock_le_compound_merge_entry`). The client
/// therefore sees an empty bundle; server-side contents
/// survive only where lanes carry `ItemStack.bundle`
/// explicitly.
///
/// In-repo research (wave2, re-checked): NO source in this
/// tree verifies the Bedrock p766 bundle-contents key or
/// layout. Vendored gophertunnel v1.43.0
/// (`tools/gopath/.../minecraft/protocol/writer.go` Item /
/// ItemInstance) verifies only the envelope — lei16 -1,
/// version 1, fixed-LE NBT compound (`nbt.LittleEndian`,
/// generic `map[string]any`), can-place/can-destroy, shield
/// tick — and mentions bundles only as sound events
/// (`level_sound_event.go` BundleInsert/RemoveOne/...).
/// `BundleItems` (`src/persistence.rs`) is this server's own
/// save-file key, never checked against vanilla;
/// `minecraft:bundle_contents` is the Java/Velors data
/// component, not a Bedrock NBT key. PocketMine is not
/// vendored and `tools/bds-compare` holds no bundle capture.
///
/// Exact capture still needed before any key is written
/// (docs/BUNDLE_WIRE.md §5.0): one verified p766 reference
/// for a FILLED bundle — BDS 1.21.50 or gophertunnel-proxy
/// capture of InventoryContent/InventorySlot (and ideally a
/// transaction echo) with raw extra-data bytes, or
/// PocketMine-MP's bundle item-NBT code — answering: key
/// name; list vs compound; inner-item fields + tag types
/// (Name/id, Count, Damage/meta, nested `tag`); nested
/// bundle encoding; whether `selected` rides the wire;
/// empty-bundle encoding (key absent vs empty list);
/// dyed-bundle behaviour; and the block-entity `Items`
/// item-tag shape if it differs. Record source + raw bytes
/// in docs/BUNDLE_WIRE.md, then merge via
/// `velors_core::nbt::bedrock_le_compound_merge_entry` in
/// `write_stack_extra` and
/// extract in `stack_from_id`; replace the pinned test
/// `bh_bundle_wire_gap_is_pinned_not_invented`, never loosen
/// it. A guessed key is at best ignored (still-empty UI,
/// false confidence) and at worst a broken packet.
#[derive(Clone, Debug)]
pub struct BundleData {
    pub items: Vec<ItemStack>,
    pub selected: i32,
}

impl Default for BundleData {
    fn default() -> Self {
        Self { items: Vec::new(), selected: -1 }
    }
}

impl BundleData {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

impl PartialEq for BundleData {
    fn eq(&self, other: &Self) -> bool {
        // `selected` deliberately excluded (see struct doc),
        // and so is every inner stack's `stack_id`: comparing
        // `items` directly would leak those unique ids through
        // `ItemStack: PartialEq`, so two independently built
        // bundles holding identical contents compared unequal.
        bundle_contents_equal(&self.items, &other.items)
    }
}

/// True for the plain and dyed bundle items
/// (`minecraft:bundle`, `minecraft:red_bundle`, ...). A bare
/// un-namespaced name is accepted; other namespaces are not.
/// Case-sensitive (vanilla ids are lowercase) and a degenerate
/// bare `_bundle` suffix with no colour prefix is not a bundle.
pub fn is_bundle_name(name: &str) -> bool {
    let short = match name.strip_prefix("minecraft:") {
        Some(short) => short,
        None if !name.contains(':') => name,
        None => return false,
    };
    short == "bundle"
        || (short.len() > "_bundle".len()
            && short.ends_with("_bundle"))
}

/// Deepest bundle nesting identity will recurse into.
/// Single owner for `ItemStack` bundle identity:
/// `inventory::same_item` delegates here (its copy is
/// gone, nothing to keep in sync). Nesting past the cap
/// compares unequal rather than recursing without bound
/// — never merging is the safe direction (so past the
/// cap even a clone is unequal).
const MAX_BUNDLE_IDENTITY_DEPTH: u32 = 32;

/// Recursive bundle-contents identity — the single
/// implementation for `ItemStack`/`BundleData`
/// (`inventory::same_item` delegates to it via
/// `ItemStack::same_item`): order and inner
/// name/meta/count/NBT/block form matter, empty inner
/// stacks (`count <= 0`) are ignored and
/// `None` == `Some(items=[])` at every level. Inner
/// `stack_id` and bundle `selected` are NOT identity at
/// any depth.
fn bundle_contents_equal(a: &[ItemStack], b: &[ItemStack]) -> bool {
    fn at(a: &[ItemStack], b: &[ItemStack], depth: u32) -> bool {
        if depth > MAX_BUNDLE_IDENTITY_DEPTH {
            return false;
        }
        let mut ai = a.iter().filter(|s| s.count > 0);
        let mut bi = b.iter().filter(|s| s.count > 0);
        loop {
            match (ai.next(), bi.next()) {
                (None, None) => return true,
                (Some(x), Some(y))
                    if x.name == y.name
                        && x.meta == y.meta
                        && x.count == y.count
                        && x.nbt == y.nbt
                        && x.block_runtime_id
                            == y.block_runtime_id
                        && at(x.bundle_items(), y.bundle_items(),
                              depth + 1) => {}
                _ => return false,
            }
        }
    }
    at(a, b, 0)
}

/// Bundle equality with empty-normalisation: `None`,
/// `Some(empty)` and `Some` holding only empty stacks are
/// the same empty bundle; `selected` and inner `stack_id`s
/// are ignored (see `bundle_contents_equal`).
fn bundle_eq(
    a: &Option<Box<BundleData>>,
    b: &Option<Box<BundleData>>,
) -> bool {
    fn items<'a>(d: &'a Option<Box<BundleData>>) -> &'a [ItemStack] {
        match d {
            Some(data) => data.items.as_slice(),
            None => &[],
        }
    }
    bundle_contents_equal(items(a), items(b))
}

#[derive(Clone, Debug)]
pub struct ItemStack {
    pub name: String,
    pub count: i32,
    pub meta: u32,
    pub stack_id: i64,
    /// Catalog block-state form (072-creative): non-zero overrides
    /// the default block runtime id on the wire so walls/slabs/
    /// candles/heads render in their vanilla menu pose.
    pub block_runtime_id: i32,
    /// LE-NBT item data (enchanted book/banner/firework forms);
    /// written as FF FF 01 + NBT in the stack extra data.
    pub nbt: Option<Vec<u8>>,
    /// Bundle contents; `Some` only on bundle stacks that have
    /// been given contents (see `is_bundle_name`). Boxed so the
    /// common non-bundle stack stays small. NOT serialized on
    /// the wire yet (see `BundleData` wire-gap doc): every
    /// local clone/`clone_count` preserves it, every wire
    /// encode/decode round-trip drops it to `None`.
    pub bundle: Option<Box<BundleData>>,
}

impl PartialEq for ItemStack {
    fn eq(&self, other: &Self) -> bool {
        // Derived equality except bundle identity: contents
        // compare empty-normalised with inner `stack_id`s and
        // `selected` ignored (see `bundle_contents_equal`).
        // This stack's own `stack_id` still counts here —
        // merge identity that ignores it is `same_item`.
        self.name == other.name
            && self.count == other.count
            && self.meta == other.meta
            && self.stack_id == other.stack_id
            && self.block_runtime_id == other.block_runtime_id
            && self.nbt == other.nbt
            && bundle_eq(&self.bundle, &other.bundle)
    }
}

impl ItemStack {
    /// Like Python make_stack: fresh stack id from the global counter.
    pub fn new(name: impl Into<String>, count: i32, meta: u32) -> Self {
        Self::with_id(name, count, meta, new_stack_id())
    }
    pub fn with_id(name: impl Into<String>, count: i32, meta: u32, stack_id: i64) -> Self {
        Self { name: name.into(), count, meta, stack_id, block_runtime_id: 0, nbt: None, bundle: None }
    }
    /// Stacks stored inside this bundle; empty for a non-bundle
    /// stack or a bundle with no contents yet.
    pub fn bundle_items(&self) -> &[ItemStack] {
        match &self.bundle {
            Some(data) => &data.items,
            None => &[],
        }
    }
    /// Mutable bundle contents, creating empty contents on first
    /// use. Callers gate on `is_bundle_name(&self.name)`; this
    /// does not check the item actually is a bundle.
    pub fn bundle_data_mut(&mut self) -> &mut BundleData {
        self.bundle.get_or_insert_with(Box::default)
    }
    /// True when this stack holds no bundle contents (`None`
    /// or `Some(empty)`; every non-bundle stack qualifies).
    pub fn bundle_is_empty(&self) -> bool {
        self.bundle.as_deref().map_or(true, BundleData::is_empty)
    }
    /// Clone with a new count. Bundle contents (and NBT) are
    /// preserved verbatim — this is a local round-trip path.
    /// Callers splitting a filled bundle into two stacks must
    /// clear `bundle` on one side themselves (inventory.rs
    /// does), or the contents would be duplicated.
    pub fn clone_count(&self, count: i32) -> Self {
        let mut s = self.clone();
        s.count = count;
        s
    }
    /// Merge identity: name + meta + bundle contents
    /// (empty-normalised; `stack_id` and `selected` ignored
    /// at every nesting depth). Single owner for
    /// `ItemStack` bundle identity — `inventory::same_item`
    /// delegates here (its copy is gone); the separate
    /// containers/crafting `Stack` types keep identity for
    /// their own type. Two bundles holding different items
    /// must never merge, and identical contents built
    /// independently (fresh inner ids) must. This stack's
    /// own NBT is deliberately not identity here
    /// (pre-existing Python semantics; merge lanes gate NBT
    /// separately), but inner stacks' NBT is.
    pub fn same_item(&self, other: &ItemStack) -> bool {
        self.name == other.name && self.meta == other.meta
            && bundle_eq(&self.bundle, &other.bundle)
    }
    pub fn numeric_id(&self) -> i16 {
        registry().item_by_name.get(&self.name).copied().unwrap_or(0)
    }
}

static NEXT_STACK_ID: AtomicI64 = AtomicI64::new(1);

/// Next counter value after handing out `current`, wrapping
/// inside the wire range: every stack-id field in protocol
/// 766 is a Varint32 (see `wire_stack_id`), so an id past
/// `i32::MAX` would be remapped by the writer and the id
/// the client echoes back in ItemStackRequest would no
/// longer match the server's record for that stack. The
/// plain `fetch_add` counter crossed that line after
/// 2.1 billion stack creations in one process lifetime —
/// and kept going into negative ids at `i64::MAX`. Wrap
/// to 1 instead (0 is the empty/no-id form); a counter
/// found outside the range (already past the line) heals
/// back into it rather than handing out remapped ids.
fn stack_id_after(current: i64) -> i64 {
    if (1..i32::MAX as i64).contains(&current) {
        current + 1
    } else if current == i32::MAX as i64 {
        1
    } else {
        2 // hand out 1 for this call (see below), next is 2
    }
}

pub fn new_stack_id() -> i64 {
    let handed_out = NEXT_STACK_ID
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
            Some(stack_id_after(current))
        })
        .unwrap_or(1);
    if (1..=i32::MAX as i64).contains(&handed_out) {
        handed_out
    } else {
        1
    }
}

/// One AnimatedImageData entry from the login JWT.
#[derive(Clone, Debug, Default)]
pub struct SkinAnimationClaim {
    pub image_width: i32,
    pub image_height: i32,
    /// Base64 RGBA pixels, exactly as the client sent them.
    pub image_b64: String,
    pub animation_type: i32,
    pub frames: f32,
    pub expression_type: i32,
}

/// One PersonaPieces entry from the login JWT.
#[derive(Clone, Debug, Default)]
pub struct PersonaPieceClaim {
    pub piece_id: String,
    pub piece_type: String,
    pub pack_id: String,
    pub is_default: bool,
    pub product_id: String,
}

/// One PieceTintColors entry from the login JWT.
#[derive(Clone, Debug, Default)]
pub struct PersonaPieceTintClaim {
    pub piece_type: String,
    pub colors: Vec<String>,
}

/// Skin/client-data claims from the login JWT (fields skin_bytes uses).
///
/// NOTE: in the login ClientData JWT, SkinResourcePatch,
/// SkinGeometryData, SkinGeometryDataEngineVersion and
/// SkinAnimationData are *base64-encoded* documents (gophertunnel
/// login.ClientData, PocketMine ClientDataToSkinDataHelper), while
/// the PlayerList SerializedSkin carries them as raw bytes.
/// skin_bytes() decodes them; forwarding the base64 text verbatim
/// made the client reject the geometry, so the skin only appeared
/// after opening the pause menu (which reloads the local skin).
#[derive(Clone, Debug)]
pub struct SkinClaims {
    pub skin_id: String,
    pub play_fab_id: String,
    pub skin_resource_patch: String,
    pub skin_data_b64: String,
    pub skin_image_width: i32,
    pub skin_image_height: i32,
    pub cape_data_b64: String,
    pub cape_image_width: i32,
    pub cape_image_height: i32,
    pub skin_geometry_data: String,
    pub skin_geometry_data_engine_version: String,
    pub skin_animation_data: String,
    pub cape_id: String,
    pub arm_size: String,
    pub skin_color: String,
    pub device_os: i32,
    pub premium_skin: bool,
    pub persona_skin: bool,
    pub cape_on_classic_skin: bool,
    pub animations: Vec<SkinAnimationClaim>,
    pub persona_pieces: Vec<PersonaPieceClaim>,
    pub piece_tint_colors: Vec<PersonaPieceTintClaim>,
    /// Any other string claims, verbatim.
    pub extra: Vec<(String, String)>,
}

impl Default for SkinClaims {
    fn default() -> Self {
        Self {
            skin_id: String::new(),
            play_fab_id: String::new(),
            skin_resource_patch: String::new(),
            skin_data_b64: String::new(),
            skin_image_width: 0,
            skin_image_height: 0,
            cape_data_b64: String::new(),
            cape_image_width: 0,
            cape_image_height: 0,
            skin_geometry_data: String::new(),
            skin_geometry_data_engine_version: String::new(),
            skin_animation_data: String::new(),
            cape_id: String::new(),
            arm_size: String::new(),
            skin_color: String::new(),
            device_os: 0,
            premium_skin: false,
            persona_skin: false,
            cape_on_classic_skin: false,
            animations: Vec::new(),
            persona_pieces: Vec::new(),
            piece_tint_colors: Vec::new(),
            extra: Vec::new(),
        }
    }
}

/// AIR metadata key (PocketMine EntityMetadataProperties,
/// p766): type 1 short, current air supply in ticks.
pub const META_KEY_AIR: u64 = 7;
/// MAX_AIR metadata key: type 1 short, full air supply.
pub const META_KEY_MAX_AIR: u64 = 42;
/// Full air supply on the wire: 300 ticks = 15 s, the same
/// scale as the survival model (`Player::air_metadata` /
/// `player::MAX_AIR_TICKS`). The old 400/400 hardcode in
/// full metadata showed 20 s of bubbles for a 15 s model
/// and never drained; do not rescale back to 400.
pub const PLAYER_AIR_METADATA_MAX: i16 = 300;

/// Minimal player state the builders need (mirrors Python Session fields).
#[derive(Clone, Debug)]
pub struct PlayerState {
    pub username: String,
    pub uuid: [u8; 16],
    pub runtime_id: i64,
    /// Feet position.
    pub position: Vec3,
    pub velocity: Vec3,
    pub pitch: f32,
    pub yaw: f32,
    pub head_yaw: f32,
    pub on_ground: bool,
    pub sprinting: bool,
    pub sneaking: bool,
    pub flying: bool,
    /// Effective gamemode: 0 survival, 1 creative, 2 adventure, 3 spectator.
    pub gamemode: i32,
    pub op: bool,
    pub selected_slot: usize,
    pub inventory: Vec<Option<ItemStack>>, // 36: 0-8 hotbar, 9-35 main
    pub armor: Vec<Option<ItemStack>>,     // 4
    pub offhand: Vec<Option<ItemStack>>,   // 1
    pub cursor: Option<ItemStack>,
    pub crafting: Vec<Option<ItemStack>>, // 4
    pub health: f32,
    /// (AIR, MAX_AIR) metadata pair for keys 7/42, mirrored
    /// from `Player::air_metadata()` (300-tick scale; air
    /// keeps its negative drown cadence down to -20). The
    /// player lane's `sync_state` owns refreshing this from
    /// the authoritative `air_ticks` before packets build.
    pub air_metadata: (i16, i16),
    pub hunger: f32,
    pub saturation: f32,
    pub exhaustion: f32,
    pub xp_total: i64,
    /// effect name -> amplifier (Python session.effects values[0]).
    pub effects: HashMap<String, i32>,
    /// Live attribute bases by short name ("movement_speed",
    /// "max_health", ...), owned by Velors `attributes::live`:
    /// writes queue the update/sync refresh, absence is the default.
    pub attr_overrides: velors_world::attributes::live::BedrockLiveAttributes,
    /// Refreshed entity dimensions (width, height) mirrored from
    /// `Player::dimensions` by `sync_state`; WIDTH/HEIGHT/SCALE
    /// metadata derive from this, never a hardcoded 0.6/1.8/1.0.
    pub dimensions: (f64, f64),
    pub build_platform: i32,
    pub skin: SkinClaims,
    pub last_auth_tick: u64,
    /// 072-animations pose state (metadata flags): without
    /// these, bow/eat/shield/sleep/swim/glide poses are
    /// invisible to other clients.
    /// Velors living-entity use flags byte (`living_use_flags`:
    /// bit 1 using, bit 2 off hand); packets derive the Bedrock
    /// using-item flag from it, no local boolean duplicate.
    pub use_flags: u8,
    pub blocking: bool,
    pub sleeping: bool,
    pub gliding: bool,
    pub swimming: bool,
    pub crawling: bool,
    pub on_fire: bool,
    pub riding: bool,
    pub bed_position: Option<BlockPos>,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            username: "Player".into(),
            uuid: [0; 16],
            runtime_id: 1,
            position: (8.5, 4.0, 8.5),
            velocity: (0.0, 0.0, 0.0),
            pitch: 0.0,
            yaw: 0.0,
            head_yaw: 0.0,
            on_ground: true,
            sprinting: false,
            sneaking: false,
            flying: false,
            gamemode: 0,
            // Member by default: operator is granted only
            // from ops.txt / an explicit op-all opt-in at
            // login, never by a struct default.
            op: false,
            selected_slot: 0,
            inventory: vec![None; 36],
            armor: vec![None; 4],
            offhand: vec![None; 1],
            cursor: None,
            crafting: vec![None; 4],
            health: 20.0,
            air_metadata: (PLAYER_AIR_METADATA_MAX,
                           PLAYER_AIR_METADATA_MAX),
            hunger: 20.0,
            saturation: 5.0,
            exhaustion: 0.0,
            xp_total: 0,
            effects: HashMap::new(),
            attr_overrides: velors_world::attributes::live::BedrockLiveAttributes::new(),
            dimensions: (0.6, 1.8),
            build_platform: 0,
            skin: SkinClaims::default(),
            last_auth_tick: 0,
            use_flags: 0, blocking: false, sleeping: false,
            gliding: false, swimming: false, crawling: false,
            on_fire: false, riding: false, bed_position: None,
        }
    }
}

impl PlayerState {
    pub fn held_item(&self) -> Option<&ItemStack> {
        self.inventory.get(self.selected_slot % 9).and_then(|s| s.as_ref())
    }
    pub fn effect_level(&self, name: &str) -> i32 {
        self.effects.get(name).map(|a| a.saturating_add(1)).unwrap_or(0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum GameRuleValue {
    Bool(bool),
    Int(i64),
}
impl From<bool> for GameRuleValue {
    fn from(v: bool) -> Self { GameRuleValue::Bool(v) }
}
impl From<i64> for GameRuleValue {
    fn from(v: i64) -> Self { GameRuleValue::Int(v) }
}
impl From<i32> for GameRuleValue {
    fn from(v: i32) -> Self { GameRuleValue::Int(v as i64) }
}

/// All 35 Bedrock 1.21.50 gamerules with vanilla defaults,
/// except `showcoordinates`, which defaults on here so the
/// HUD coordinates show without a manual /gamerule. The eight
/// Bedrock extras (commandblocksenabled, functioncommandlimit,
/// playerssleepingpercentage, recipesunlock, showbordereffect,
/// showdaysplayed, showrecipemessages, showtags — formerly only
/// in commands::BEDROCK_EXTRA_GAMERULES) and dolimitedcrafting
/// live here too, so StartGame/GameRulesChanged sync the full
/// set before any /gamerule set.
pub fn default_gamerules() -> Vec<(String, GameRuleValue)> {
    use GameRuleValue::*;
    [
        ("commandblockoutput", Bool(true)),
        ("commandblocksenabled", Bool(true)),
        ("dodaylightcycle", Bool(true)),
        ("doentitydrops", Bool(true)), ("dofiretick", Bool(true)),
        ("doimmediaterespawn", Bool(false)), ("doinsomnia", Bool(true)),
        ("dolimitedcrafting", Bool(false)),
        ("domobloot", Bool(true)), ("domobspawning", Bool(true)),
        ("dotiledrops", Bool(true)), ("doweathercycle", Bool(true)),
        ("drowningdamage", Bool(true)), ("falldamage", Bool(true)),
        ("firedamage", Bool(true)), ("freezedamage", Bool(true)),
        ("keepinventory", Bool(false)), ("mobgriefing", Bool(true)),
        ("naturalregeneration", Bool(true)), ("pvp", Bool(true)),
        ("recipesunlock", Bool(true)),
        ("respawnblocksexplode", Bool(true)), ("sendcommandfeedback", Bool(true)),
        ("showbordereffect", Bool(true)),
        ("showcoordinates", Bool(true)),
        ("showdaysplayed", Bool(false)),
        ("showdeathmessages", Bool(true)),
        ("showrecipemessages", Bool(true)),
        ("showtags", Bool(true)),
        ("tntexplodes", Bool(true)), ("randomtickspeed", Int(1)),
        ("spawnradius", Int(5)), ("maxcommandchainlength", Int(65536)),
        ("functioncommandlimit", Int(10000)),
        ("playerssleepingpercentage", Int(100)),
    ]
    .iter()
    .map(|(n, v)| (n.to_string(), v.clone()))
    .collect()
}

/// World/level parameters for StartGame (Python server attributes).
#[derive(Clone, Debug)]
pub struct WorldState {
    pub seed: i64,
    pub flat: bool,
    pub gamemode: i32,
    pub difficulty: i32,
    pub spawn: Vec3,
    pub time_of_day: i64,
    /// "clear" | "rain" | "thunder"
    pub weather: String,
    pub hardcore: bool,
    pub gamerules: Vec<(String, GameRuleValue)>,
    pub world_name: String,
}

impl Default for WorldState {
    fn default() -> Self {
        Self {
            seed: config::WORLD_SEED,
            flat: false,
            gamemode: 0,
            difficulty: 1,
            spawn: (8.5, 4.0, 8.5),
            time_of_day: 6000,
            weather: "clear".into(),
            hardcore: false,
            gamerules: default_gamerules(),
            world_name: "velors".into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ItemEntityState {
    pub runtime_id: i64,
    pub stack: Option<ItemStack>,
    pub position: Vec3,
    pub velocity: Vec3,
    pub on_ground: bool,
}

#[derive(Clone, Debug)]
pub struct ActorState {
    pub runtime_id: i64,
    pub kind: String,
    pub position: Vec3,
    pub velocity: Vec3,
    pub pitch: Option<f32>,
    pub yaw: Option<f32>,
    pub head_yaw: Option<f32>,
    /// (name, min, current, max)
    pub attributes: Vec<(String, f32, f32, f32)>,
    /// Pre-encoded metadata entries incl. count varuint (see
    /// entity_metadata_bytes / item_entity_metadata_bytes). Empty = none.
    pub metadata: Vec<u8>,
}

// ---------------------------------------------------------------------------
// Item helpers (Python 7105-7348)
// ---------------------------------------------------------------------------

pub fn resolve_item_name(text: &str) -> Option<String> {
    registry().resolve_item(text)
}

/// Vanilla max stack size. Delegates to the single source,
/// `Registry::max_stack_size` — do not restate the rule here
/// (the old local copy gave 16 to any `*_sign`/`*_banner`
/// suffix, registered or not, disagreeing with the registry
/// on legacy sign/banner block-items).
pub fn max_stack_size(name: &str) -> i32 {
    registry().max_stack_size(name)
}

/// Block placed by an item, or `None` if the item places
/// nothing. Canonical owner: inventory.rs carries a duplicate
/// copy and should re-export this one instead (its only
/// difference was the empty-name guard, now harmonised here).
pub fn item_to_block_name(item_name: &str) -> Option<String> {
    item_to_block_name_cow(item_name).map(Cow::into_owned)
}

/// Borrowed form of [`item_to_block_name`]: the MAP and
/// identity results borrow, only a synthesised candidate
/// (`item.*` / `*_sign`) allocates. Stack writes resolve
/// through this, so a block item costs one resolution and
/// no `String` instead of two resolutions and two strings.
fn item_to_block_name_cow<'a>(
    item_name: &'a str,
) -> Option<Cow<'a, str>> {
    if item_name.is_empty() {
        return None;
    }
    const MAP: &[(&str, &str)] = &[
        ("minecraft:redstone", "minecraft:redstone_wire"),
        ("minecraft:wheat_seeds", "minecraft:wheat"),
        ("minecraft:beetroot_seeds", "minecraft:beetroot"),
        ("minecraft:carrot", "minecraft:carrots"),
        ("minecraft:potato", "minecraft:potatoes"),
        ("minecraft:melon_seeds", "minecraft:melon_stem"),
        ("minecraft:pumpkin_seeds", "minecraft:pumpkin_stem"),
        ("minecraft:torchflower_seeds", "minecraft:torchflower_crop"),
        ("minecraft:pitcher_pod", "minecraft:pitcher_crop"),
        ("minecraft:sweet_berries", "minecraft:sweet_berry_bush"),
        ("minecraft:glow_berries", "minecraft:cave_vines"),
        ("minecraft:cocoa_beans", "minecraft:cocoa"),
        ("minecraft:string", "minecraft:trip_wire"),
        ("minecraft:water_bucket", "minecraft:water"),
        ("minecraft:lava_bucket", "minecraft:lava"),
        ("minecraft:powder_snow_bucket", "minecraft:powder_snow"),
        ("minecraft:sugar_cane", "minecraft:reeds"),
        ("minecraft:snow", "minecraft:snow_layer"),
        ("minecraft:banner", "minecraft:standing_banner"),
        ("minecraft:skull", "minecraft:skeleton_skull"),
        ("minecraft:shulker_box", "minecraft:undyed_shulker_box"),
        ("minecraft:comparator", "minecraft:unpowered_comparator"),
        ("minecraft:repeater", "minecraft:unpowered_repeater"),
        ("minecraft:oak_sign", "minecraft:standing_sign"),
        ("minecraft:dark_oak_sign", "minecraft:darkoak_standing_sign"),
    ];
    if let Some((_, b)) = MAP.iter().find(|(k, _)| *k == item_name) {
        return Some(Cow::Borrowed(b));
    }
    let short = item_name.rsplit(':').next().unwrap_or(item_name);
    if let Some(rest) = short.strip_prefix("item.") {
        let cand = format!("minecraft:{}", rest);
        return if registry().blocks.contains_key(&cand) { Some(Cow::Owned(cand)) } else { None };
    }
    if short.ends_with("_sign") && !short.contains("hanging")
        && !short.ends_with("_standing_sign") && !short.ends_with("_wall_sign")
    {
        let cand = format!("minecraft:{}_standing_sign", &short[..short.len() - 5]);
        return if registry().blocks.contains_key(&cand) { Some(Cow::Owned(cand)) } else { None };
    }
    const NOT_PLACEABLE: &[&str] = &[
        "minecraft:air", "minecraft:fire", "minecraft:soul_fire",
        "minecraft:portal", "minecraft:end_portal", "minecraft:piston_head",
        "minecraft:moving_piston", "minecraft:moving_block",
        "minecraft:flowing_water", "minecraft:flowing_lava",
        "minecraft:water", "minecraft:lava", "minecraft:bubble_column",
        "minecraft:piston_arm_collision", "minecraft:sticky_piston_arm_collision",
    ];
    if NOT_PLACEABLE.contains(&item_name) {
        return None;
    }
    if registry().blocks.contains_key(item_name) {
        return Some(Cow::Borrowed(item_name));
    }
    None
}

pub fn is_placeable_item(item_name: &str) -> bool {
    item_to_block_name_cow(item_name).is_some()
}

/// Placeable items that are not themselves block items
/// (seeds/crops/buckets/...): they place a block but carry
/// no block runtime id of their own on the wire.
const PLACEABLE_NON_BLOCK_ITEMS: &[&str] = &[
    "minecraft:redstone", "minecraft:wheat_seeds",
    "minecraft:beetroot_seeds", "minecraft:carrot",
    "minecraft:potato", "minecraft:melon_seeds",
    "minecraft:pumpkin_seeds", "minecraft:string",
    "minecraft:water_bucket", "minecraft:lava_bucket",
    "minecraft:powder_snow_bucket", "minecraft:cocoa_beans",
    "minecraft:sweet_berries", "minecraft:glow_berries",
    "minecraft:sugar_cane", "minecraft:torchflower_seeds",
    "minecraft:pitcher_pod",
];

pub fn is_block_item(name: &str) -> bool {
    !PLACEABLE_NON_BLOCK_ITEMS.contains(&name)
        && item_to_block_name_cow(name).is_some()
}

pub fn block_runtime_id_for_item(name: &str) -> i32 {
    // One borrowed resolution. This used to resolve twice
    // (`is_block_item`, then `item_to_block_name` again),
    // each rescanning MAP/NOT_PLACEABLE, re-hashing the
    // registry and allocating a `String` — per stack on
    // every inventory/container sync write whose
    // `block_runtime_id` was unset.
    if PLACEABLE_NON_BLOCK_ITEMS.contains(&name) {
        return 0;
    }
    match item_to_block_name_cow(name) {
        Some(block) => registry().runtime_id(&block, &[]),
        None => 0,
    }
}

/// ItemStackExtraData with no NBT / can-place / can-destroy.
pub const EMPTY_EXTRA_DATA: [u8; 10] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

fn write_byte_string(w: &mut Writer, b: &[u8]) {
    w.varuint(b.len() as u64);
    w.bytes(b);
}

/// Extra data for a stack. Shield stacks carry an extra LE i64
/// blocking tick after can-place/can-destroy (gophertunnel protocol
/// 766 Reader.Item); omitting it makes CreativeContent decode EOF.
///
/// BUNDLE WIRE GAP (Supervisor C): `stack.bundle` is NOT
/// serialized here — a filled bundle emits byte-identical
/// extra data to an empty one, so contents are invisible to
/// the client and lost on any wire round-trip (all three
/// stack forms — wrapper/descriptor/plain — share this
/// writer, and all readers return `bundle: None`; they now
/// strictly validate the extra-data envelope and preserve
/// its LE-NBT compound, `parse_stack_extra`, which is the
/// BUNDLE_WIRE §5.2 prerequisite, not the bundle key). The Bedrock
/// bundle NBT key/layout is unverified; do NOT invent one.
/// Until a p766 reference is checked, lanes must carry
/// `ItemStack.bundle` server-side themselves and never
/// rebuild a filled bundle from wire-decoded stacks.
///
/// Serialization audit (packets.rs, every stack path):
/// writers — wrapper (`write_item_wrapper`: InventoryContent/
/// Slot, MobEquipment/armor, AddItemActor, held item),
/// descriptor (`write_item_descriptor`: transactions) and
/// plain (`write_plain_stack`: CreativeContent, CraftingData
/// outputs) ALL funnel through this one function, so the gap
/// has exactly one fix site; readers — wrapper, descriptor,
/// descriptor-variant and plain all funnel through
/// `stack_from_id`, the one extraction site. No other packet
/// carries contents: ItemStackResponse slots are count/id/
/// name/damage only, so a bundle change synced by response
/// alone still needs an InventorySlot/Content resend (which
/// today shows the bundle empty). Recipe outputs are rebuilt
/// from `crafting::Stack` (`write_recipe_output`), dropping
/// bundle and NBT by construction — fine for templates, but
/// a filled-bundle recipe/creative entry can never display
/// contents. `is_bundle_name` is not consulted here: bundle
/// data parked on a non-bundle stack is dropped just as
/// silently. Dual-source hazard once a key exists: a bundle
/// key already inside opaque `stack.nbt` (client-supplied or
/// stamped by another lane) rides through verbatim today
/// while `stack.bundle` says something else — the merge in
/// the fix must reconcile the two, not stack both.
/// Most CanPlaceOn/CanDestroy entries one stack-extra list
/// may carry: the cap `parse_stack_extra` enforces on the
/// reader side, shared here so writer and reader cannot
/// drift apart.
const MAX_STACK_EXTRA_LIST_ENTRIES: usize = 1024;

/// Ids from one CanPlaceOn/CanDestroy list as they may
/// appear on the wire. The lists are decoded from opaque
/// stack NBT, so an entry can be longer than the lei16
/// length field holds: `id.len() as i16` truncated it to a
/// negative length the reader (`parse_stack_extra`)
/// rejects as a bad string length — and a list past
/// `MAX_STACK_EXTRA_LIST_ENTRIES` was emitted whole for
/// the same reader to reject as too many entries. The
/// writer therefore produced extra data its own reader
/// calls malformed (a broken packet for the client).
/// Drop overlong entries and cap the count instead, the
/// same fail-closed shape as the NBT check below; a list
/// already within both bounds is emitted byte-identical.
fn wire_stack_block_ids(
    list: &[String],
) -> impl Iterator<Item = &String> + Clone {
    list.iter()
        .filter(|id| id.len() <= i16::MAX as usize)
        .take(MAX_STACK_EXTRA_LIST_ENTRIES)
}

fn write_stack_extra(w: &mut Writer, stack: &ItemStack) {
    // 072-creative: NBT form = FF FF 01 + LE-NBT, else 00 00; then
    // can-place/can-destroy lists, then shield tick.
    // BH77 prerequisite, fail closed: `stack.nbt` is opaque
    // bytes from several producers, so emit it only when it is
    // exactly one well-formed fixed-LE root compound with at
    // least one entry (gophertunnel writes 00 00 for an empty
    // NBT map). Malformed/trailing/empty NBT degrades to no
    // NBT instead of a broken packet the client rejects; the
    // reader side (`parse_stack_extra`) stays strict.
    let nbt = stack.nbt.as_deref().filter(|nbt| {
        velors_core::nbt::bedrock_le_compound_end(nbt, 0)
            == Ok(nbt.len())
            && velors_core::nbt::bedrock_le_compound_has_entries(nbt)
    });
    let mut extra: Vec<u8> = match nbt {
        Some(nbt) => {
            let mut v = vec![0xFF, 0xFF, 0x01];
            v.extend_from_slice(nbt);
            v
        }
        None => vec![0, 0],
    };
    // CanPlaceOn/CanDestroy lists (u32-LE count, lei16-length
    // strings — the exact shape parse_stack_extra validates),
    // decoded from the stack NBT by velors-command's item
    // module, the single owner of the component compound.
    // Fail-closed there: malformed NBT yields empty lists.
    let components =
        velors_command::item::bedrock_stack_components(nbt);
    for list in [&components.can_place_on, &components.can_destroy] {
        let ids = wire_stack_block_ids(list);
        extra.extend_from_slice(
            &(ids.clone().count() as u32).to_le_bytes());
        for id in ids {
            extra.extend_from_slice(&(id.len() as i16).to_le_bytes());
            extra.extend_from_slice(id.as_bytes());
        }
    }
    if stack.name == "minecraft:shield" {
        extra.extend_from_slice(&0i64.to_le_bytes());
    }
    write_byte_string(w, &extra);
}

/// Wire block runtime id for a stack: catalog form wins (072).
fn stack_block_runtime_id(stack: &ItemStack) -> i32 {
    if stack.block_runtime_id != 0 {
        stack.block_runtime_id
    } else {
        block_runtime_id_for_item(&stack.name)
    }
}

/// Stack network id as it may appear on the wire. Every stack-id
/// field in protocol 766 is a Varint32 (gophertunnel
/// Reader.ItemInstance / StackResponseSlotInfo: `Varint32`), whose
/// reader consumes at most 5 bytes. A wider zigzag varint (e.g.
/// server.rs `container_stack_id`, masked to 46 bits) leaves
/// trailing bytes inside the packet, misaligns everything after
/// it, and the real client disconnects with a broken packet —
/// exactly what happened when an ingredient was placed in a
/// crafting-table grid and sync_container sent the grid contents
/// (0.7.1, EXBY phone + gophertest crafting scenario).
///
/// This guard maps any id into positive i32 range (identity for
/// ids already in 1..=i32::MAX, 0 stays 0) so encoding can never
/// produce a malformed packet. It is a safety net, not the fix
/// for id consistency: callers must generate ids in wire range
/// (mask container_stack_id to 0x7fff_ffff) so the id the client
/// echoes back in ItemStackRequest matches the server's record.
pub fn wire_stack_id(stack_id: i64) -> i64 {
    if stack_id == 0 {
        0
    } else if (1..=i32::MAX as i64).contains(&stack_id) {
        stack_id
    } else {
        (((stack_id as u64) & 0x7fff_fffe) as i64) + 1
    }
}

/// Shared item-send remap hook (the Geyser fallback).
///
/// Every stack this module sends — InventoryContent/Slot
/// (player sync, container sync, UI cursor/crafting),
/// MobEquipment/armour, AddItemActor, transaction
/// descriptors, creative/recipe plain stacks — funnels
/// through `write_stack`/`wire_stack`, so this one hook is
/// the single place a registry-unknown name (a Java
/// spelling such as `minecraft:dirt_path` from loot/Velors)
/// can be remapped to its crosswalk-agreed Bedrock
/// name+meta instead of empty-forming. Before this hook
/// only server-owned slot/equipment sends remapped (their
/// own wrappers); packets/inventory-owned content sends
/// resolved registry-only and silently dropped such stacks.
/// The two sends that do NOT funnel through `write_stack`
/// consult the same hook via `remap_unknown_item`:
/// CraftingData recipe descriptors / furnace inputs /
/// the `recipe_encodable` gate (`recipe_item_id`), and
/// block-entity item NBT (`nbt_item_body`: chest/furnace/
/// brewing/shulker/crafter Items, lectern book, jukebox
/// record, campfire items, chunk BE tail). ItemStackResponse
/// carries no item name/id, so it needs no remap.
///
/// Contract: consulted ONLY when the registry cannot
/// resolve the name — a registered name always wins
/// untouched and the hook is not even called (identity
/// sends pay no clone, e.g. all of CreativeContent).
/// Return the wire `(name, meta)`, or `None` for the empty
/// form; a returned name that still does not resolve also
/// empty-forms (fail closed, never a broken packet). The
/// hook must be pure, idempotent and thread-safe, and must
/// not call packet builders (it runs inside one). Wiring
/// owed (server lane, one adapter fn + one install call):
/// server installs its Geyser adapter over
/// `geyser_wire_item` (crosswalk-Agree pairs only) from
/// `install_geyser_item_table`. Until that lands, and
/// whenever no table is installed, behaviour is exactly
/// the old registry-only send. Installing `None`
/// uninstalls.
pub type ItemWireRemap =
    fn(name: &str, meta: u32) -> Option<(String, u32)>;

static ITEM_WIRE_REMAP: RwLock<Option<ItemWireRemap>> =
    RwLock::new(None);

/// Bumped on every install/uninstall. The CraftingData
/// packet, recipe network-id index and CreativeContent
/// packet are cached, and `recipe_encodable` depends on
/// the hook, so those caches are keyed on this generation
/// and rebuilt after a change instead of serving a packet
/// built under the old hook
/// (install normally happens once at startup, before the
/// HeavyGate-paced CraftingData send, but a late install
/// or a test toggling the hook must not go stale).
static ITEM_WIRE_REMAP_GEN: AtomicU64 = AtomicU64::new(0);

pub fn install_item_wire_remap(remap: Option<ItemWireRemap>) {
    *ITEM_WIRE_REMAP.write().unwrap() = remap;
    ITEM_WIRE_REMAP_GEN.fetch_add(1, Ordering::SeqCst);
}

/// Hook result for a registry-unknown `name`, validated:
/// `Some((wire_name, wire_meta))` only when a hook is
/// installed, it maps the name to a *different* pair, and
/// that pair resolves in the registry. Identity, unknown
/// targets and no hook are all `None` (fail closed). The
/// fn pointer is copied out; the hook never runs under
/// the lock. Callers check the registry first, so a
/// registered name never reaches the hook.
fn remap_unknown_item(name: &str, meta: u32)
    -> Option<(String, u32)>
{
    let remap = *ITEM_WIRE_REMAP.read().unwrap();
    let (wire_name, wire_meta) = remap?(name, meta)?;
    if wire_name == name && wire_meta == meta {
        return None; // still unresolved (e.g. air)
    }
    match registry().item_by_name.get(&wire_name).copied() {
        Some(id) if id != 0 => Some((wire_name, wire_meta)),
        _ => None,
    }
}

/// Stack as it may appear on the wire, or `None` for the
/// empty/air form. An unknown item name resolves to numeric
/// id 0 — which IS air on the wire (gophertunnel
/// Writer.Item/ItemInstance return right after the 0, the
/// reader reads nothing more). Writing the count/meta/
/// extra fields after that 0 desyncs every following field
/// in the packet (one unknown creative entry would corrupt
/// the rest of CreativeContent; one unknown inventory stack
/// the rest of InventoryContent), and the client drops the
/// connection as a broken packet. Fail closed to the empty
/// form instead: a missing item, never a broken packet.
/// The one rescue is [`ItemWireRemap`]: an unknown name
/// the hook maps to a registered Bedrock pair sends as
/// that pair (count/stack-id/NBT preserved; a name change
/// clears `block_runtime_id`, which described the old
/// name's block form, so the pair's own form is derived).
fn wire_stack<'a>(stack: Option<&'a ItemStack>)
    -> Option<(Cow<'a, ItemStack>, i16)>
{
    let s = stack.filter(|s| s.count > 0)?;
    let nid = s.numeric_id();
    if nid != 0 {
        return Some((Cow::Borrowed(s), nid));
    }
    let (name, meta) = remap_unknown_item(&s.name, s.meta)?;
    let mut out = s.clone();
    if out.name != name {
        out.block_runtime_id = 0;
    }
    out.name = name;
    out.meta = meta;
    let nid = out.numeric_id();
    (nid != 0).then_some((Cow::Owned(out), nid))
}

/// The three wire forms of one `ItemStack` (wrapper,
/// descriptor, plain). They differ only in the network-id
/// and block-runtime-id encodings, whether a stack id
/// rides, and the empty form; every other field (count,
/// meta, extra data, unknown-name fail-closed via
/// `wire_stack`) is shared, so `write_stack` below is the
/// single sequencing owner and the named writers are
/// one-line form selectors. Same for `read_stack`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StackWireForm {
    Wrapper,
    Descriptor,
    DescriptorVariant,
    Plain,
}

fn write_stack(w: &mut Writer, stack: Option<&ItemStack>,
               form: StackWireForm) {
    let Some((s, nid)) = wire_stack(stack) else {
        if form == StackWireForm::Descriptor {
            // The descriptor reader always reads the full
            // field set, so air is a full zero descriptor,
            // not a lone 0 (also for unknown names, see
            // `wire_stack`).
            w.lei16(0);
            w.le16(0);
            w.varuint(0);
            w.bool(false);
            w.varuint(0);
            write_byte_string(w, &EMPTY_EXTRA_DATA);
        } else {
            w.varint(0);
        }
        return;
    };
    if form == StackWireForm::Descriptor {
        w.lei16(nid);
    } else {
        w.varint(nid as i64);
    }
    w.le16(s.count.min(0xFFFF) as u16);
    w.varuint(s.meta as u64);
    if form != StackWireForm::Plain {
        w.bool(s.stack_id != 0);
        if s.stack_id != 0 {
            w.varint(wire_stack_id(s.stack_id));
        }
    }
    if form == StackWireForm::Descriptor {
        w.varuint(stack_block_runtime_id(&s) as u32 as u64);
    } else {
        w.varint(stack_block_runtime_id(&s) as i64);
    }
    write_stack_extra(w, &s);
}

fn write_item_wrapper(w: &mut Writer, stack: Option<&ItemStack>) {
    write_stack(w, stack, StackWireForm::Wrapper);
}

/// ItemStackWrapper bytes (InventoryContent/Slot, MobEquipment, ...).
pub fn item_wrapper_bytes(stack: Option<&ItemStack>) -> Vec<u8> {
    let mut w = Writer::new();
    write_item_wrapper(&mut w, stack);
    w.finish()
}

fn write_item_descriptor(w: &mut Writer, stack: Option<&ItemStack>) {
    write_stack(w, stack, StackWireForm::Descriptor);
}

/// NetworkItemStackDescriptor bytes (InventoryTransaction actions).
pub fn item_descriptor_bytes(stack: Option<&ItemStack>) -> Vec<u8> {
    let mut w = Writer::new();
    write_item_descriptor(&mut w, stack);
    w.finish()
}

/// Plain stack without stack id (creative entries / results).
fn write_plain_stack(w: &mut Writer, stack: Option<&ItemStack>) {
    write_stack(w, stack, StackWireForm::Plain);
}

/// Plain stack bytes (creative entries / results).
pub fn item_plain_bytes(stack: Option<&ItemStack>) -> Vec<u8> {
    let mut w = Writer::new();
    write_plain_stack(&mut w, stack);
    w.finish()
}

/// Byte-string stack extra data exactly as every native stack
/// form writes it. Multi-version translation reuses this when it
/// must change only the network id / descriptor framing around a
/// stack; the NBT (including a substitute stack's real-name and
/// original-identity marker), can-place/can-destroy lists and
/// shield tick therefore cannot drift from the native encoder.
pub fn item_stack_extra_bytes(stack: &ItemStack) -> Vec<u8> {
    let mut w = Writer::new();
    write_stack_extra(&mut w, stack);
    w.finish()
}

// ---------------------------------------------------------------------------
// Builders: login / spawn sequence
// ---------------------------------------------------------------------------

fn pkt(pid: u64) -> Writer {
    let mut w = Writer::new();
    w.packet(pid);
    w
}

/// Value as it may appear in a protocol-766 Varint32 field
/// (gophertunnel v1.43.0 `Varint32` reads at most 5 bytes):
/// clamp, so an out-of-range caller value can never emit a
/// 6+-byte zigzag the client rejects as a broken packet.
/// Identity for every in-range value, so wire bytes for
/// existing callers are unchanged.
fn wire_i32(v: i64) -> i64 {
    v.clamp(i32::MIN as i64, i32::MAX as i64)
}

/// Value as it may appear in a protocol-766 Varuint32 field
/// (gophertunnel v1.43.0 `Varuint32`, at most 5 bytes):
/// truncate to 32 bits, exactly the Go field width.
fn wire_u32(v: u64) -> u64 {
    v as u32 as u64
}

/// PlayStatus: BE i32 status (0 login success, 1/2 protocol mismatch,
/// 3 player spawn).
pub fn play_status_packet(status: i32) -> Vec<u8> {
    let mut w = pkt(PK_PLAY_STATUS);
    w.be32(status as u32);
    w.finish()
}

pub fn disconnect_packet(message: &str) -> Vec<u8> {
    let mut w = pkt(PK_DISCONNECT);
    w.varint(0);
    w.bool(false);
    w.string(message);
    w.string("");
    w.finish()
}

pub fn resource_packs_info_packet() -> Vec<u8> {
    let mut w = pkt(PK_RESOURCE_PACKS_INFO);
    w.bool(false);
    w.bool(false);
    w.bool(false);
    w.bytes(&[0u8; 16]); // NIL_UUID
    w.string("");
    w.le16(0);
    w.finish()
}

pub fn experiments_bytes() -> Vec<u8> {
    let mut w = Writer::new();
    w.le32(0);
    w.bool(false);
    w.finish()
}

pub fn resource_pack_stack_packet() -> Vec<u8> {
    let mut w = pkt(PK_RESOURCE_PACK_STACK);
    w.bool(false);
    w.varuint(0);
    w.varuint(0);
    w.string(config::MINECRAFT_VERSION);
    w.bytes(&experiments_bytes());
    w.bool(false);
    w.finish()
}

/// NetworkSettings: compression threshold/algorithm + throttling fields,
/// exactly as Python sends them (threshold 1, zlib, no throttling).
pub fn network_settings_packet() -> Vec<u8> {
    network_settings_packet_with(1)
}

/// NetworkSettings with a configurable compression threshold
/// (network-compression-threshold).
pub fn network_settings_packet_with(threshold: u16) -> Vec<u8> {
    let mut w = pkt(PK_NETWORK_SETTINGS);
    w.le16(threshold);
    w.le16(0);
    w.bool(false);
    w.u8(0);
    w.lef32(0.0);
    w.finish()
}

pub fn biome_definition_list_packet() -> Vec<u8> {
    let mut w = Writer::with_capacity(biome_definitions_nbt().len() + 4);
    w.packet(PK_BIOME_DEFINITION_LIST);
    w.bytes(biome_definitions_nbt());
    w.finish()
}

pub fn available_actor_identifiers_packet() -> Vec<u8> {
    let mut w = Writer::with_capacity(actor_identifiers_nbt().len() + 4);
    w.packet(PK_AVAILABLE_ACTOR_IDENTIFIERS);
    w.bytes(actor_identifiers_nbt());
    w.finish()
}

/// GameRules list. Int values are varuint in StartGame, LE u32 in
/// GameRulesChanged (PocketMine IntGameRule). Sorted by name.
pub fn gamerules_bytes(rules: &[(String, GameRuleValue)], start_game: bool) -> Vec<u8> {
    let mut sorted: Vec<&(String, GameRuleValue)> = rules.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut w = Writer::new();
    w.varuint(sorted.len() as u64);
    for (name, val) in sorted {
        w.string(name);
        w.bool(true); // player-modifiable
        match val {
            GameRuleValue::Bool(b) => {
                w.varuint(1);
                w.bool(*b);
            }
            GameRuleValue::Int(i) => {
                w.varuint(2);
                // Varuint32 in both StartGame and GameRulesChanged
                // (gophertunnel decode error proved LE u32 wrong:
                // the trailing zero bytes read as rule type 0).
                let _ = start_game;
                w.varuint(wire_u32(*i as u64)); // Varuint32 field
            }
        }
    }
    w.finish()
}


/// Server-ready snapshot of the StartGame / LevelSettings fields
/// that map to `server.properties` keys, so packets.rs stops
/// hardcoding values that contradict config.rs (BH config FIX:
/// texture packs were forced `true` against the
/// `texturepack-required=false` default, and client-side chunk
/// generation was forced `false` against the
/// `client-side-chunk-generation-enabled=true` default).
///
/// Field -> property key (wire name in parentheses):
/// - `texture_packs_required` -> `texturepack-required`
///   (TexturePackRequired)
/// - `client_side_chunk_generation` ->
///   `client-side-chunk-generation-enabled` (ClientSideGeneration)
/// - `enable_lan_visibility` -> `enable-lan-visibility`
///   (LANBroadcastEnabled; MultiPlayerGame stays `true`)
/// - `player_permissions` -> `default-player-permission-level`
///   via `op-all-players` (PlayerPermissions: 1 member,
///   2 operator; visitor/member both collapse to member in
///   config, exactly as its parser documents)
/// - `server_chunk_tick_radius` -> `simulation-distance`
///   (BDS alias `tick-distance`, ServerChunkTickRadius)
/// - `chat_restriction` -> `chat-restriction`
///   (ChatRestrictionLevel: None 0, dropped 1, disabled 2)
/// - `disable_player_interactions` ->
///   `disable-player-interaction` (DisablePlayerInteractions)
/// - `server_authoritative_movement` ->
///   `server-authoritative-movement` (PlayerMovementSettings
///   MovementType: client-auth 0, server-auth 1,
///   server-auth-with-rewind 2; gophertunnel p766
///   protocol.PlayerMovementMode*)
/// - `server_authoritative_block_breaking` ->
///   `server-authoritative-block-breaking`
///   (PlayerMovementSettings.ServerAuthoritativeBlockBreaking)
/// - `block_network_ids_are_hashes` ->
///   `block-network-ids-are-hashes` (UseBlockNetworkIDHashes)
/// - `bonus_chest` -> `bonus-chest` (LevelSettings BonusChest;
///   config.rs module docs: BDS-style world-creation key,
///   default false, restart-only; NOT a real BDS property)
///
/// `rewind_history_size` has no BDS property key; it stays 0
/// (the previous hardcoded wire value) unless the server lane
/// overrides it for server-auth-with-rewind — no value is
/// invented here. Fields with no BDS key stay hardcoded in the
/// builders: CommandsEnabled `true` (NOT `allow-cheats`:
/// BDS keeps non-cheat commands usable with cheats off),
/// AchievementsDisabled, broadcast modes, start-with-map
/// (stays `false`; no config key), limited-world width/depth (`max-world-size` is a
/// velors/Java key, not BDS, and its border-diameter semantics
/// are not the limited-world dimensions), and the trailing
/// ServerAuthoritativeSound bool.
///
/// `Default` is exactly `Config::default()` mapped through
/// [`StartGameConfig::from_config`], so the back-compat
/// wrappers ([`start_game_packet`], [`level_settings_bytes`])
/// now encode the config defaults. Against the old hardcoded
/// bytes that changes, at config defaults: TexturePackRequired
/// true->false, ClientSideGeneration false->true,
/// MovementType 0 (client-auth) -> 1 (server-auth),
/// ServerAuthoritativeBlockBreaking true->false, and
/// PlayerPermissions stays 1 (member): only ops.txt /
/// an explicit `op-all-players=true` opt-in grants operator. The movement/permission
/// changes need EXBY's phone test before any claim.
///
/// Exact server.rs swap (send_pre_spawn, currently
/// `start_game_packet(state, &world)`; `crate::packets::*` is
/// already glob-imported there, so no new import):
/// ```ignore
/// let start_cfg =
///     StartGameConfig::from_config(&self.config());
/// // ... in the packets vec:
/// start_game_packet_with(state, &world, &start_cfg),
/// ```
/// Snapshot once per join (not per packet) so a `/reload`
/// mid-join cannot split LevelSettings from the StartGame tail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartGameConfig {
    pub texture_packs_required: bool,
    pub client_side_chunk_generation: bool,
    pub enable_lan_visibility: bool,
    /// Wire PlayerPermissions: 1 member, 2 operator.
    pub player_permissions: i32,
    pub server_chunk_tick_radius: i32,
    pub chat_restriction: config::ChatRestriction,
    pub disable_player_interactions: bool,
    pub server_authoritative_movement:
        config::ServerAuthoritativeMovement,
    /// No BDS key; 0 unless the server lane overrides it.
    pub rewind_history_size: i32,
    pub server_authoritative_block_breaking: bool,
    pub block_network_ids_are_hashes: bool,
    /// LevelSettings BonusChest bool. Snapshotted from the
    /// restart-only `bonus-chest` key; the server.rs
    /// fresh-world placement stamp/persist is still owed
    /// (config.rs module docs), so `true` advertises the
    /// creation toggle but does not by itself place a chest
    /// in an existing world.
    pub bonus_chest: bool,
}

impl Default for StartGameConfig {
    fn default() -> Self {
        Self::from_config(&config::Config::default())
    }
}

impl StartGameConfig {
    /// Snapshot from the live server config: the 18 BDS keys
    /// come through the typed [`config::Config::bds_settings`]
    /// snapshot (never re-parsed strings); permission and tick
    /// radius come from their plain config fields.
    pub fn from_config(cfg: &config::Config) -> Self {
        let bds = cfg.bds_settings();
        Self {
            texture_packs_required: bds.texturepack_required,
            client_side_chunk_generation:
                bds.client_side_chunk_generation_enabled,
            enable_lan_visibility: bds.enable_lan_visibility,
            player_permissions: if cfg.op_all_players {
                2 // operator
            } else {
                1 // member (visitor collapses here, see above)
            },
            server_chunk_tick_radius: cfg.simulation_distance,
            chat_restriction: bds.chat_restriction,
            disable_player_interactions:
                bds.disable_player_interaction,
            server_authoritative_movement:
                bds.server_authoritative_movement,
            rewind_history_size: 0,
            server_authoritative_block_breaking:
                bds.server_authoritative_block_breaking,
            block_network_ids_are_hashes:
                bds.block_network_ids_are_hashes,
            bonus_chest: cfg.bonus_chest_enabled(),
        }
    }

    /// Wire MovementType for PlayerMovementSettings
    /// (gophertunnel p766 PlayerMovementMode*).
    pub(crate) fn movement_type_wire(&self) -> i64 {
        use config::ServerAuthoritativeMovement::*;
        match self.server_authoritative_movement {
            ClientAuth => 0,
            ServerAuth => 1,
            ServerAuthWithRewind => 2,
        }
    }

    /// Wire ChatRestrictionLevel (gophertunnel p766
    /// ChatRestrictionLevel* constants).
    pub(crate) fn chat_restriction_wire(&self) -> u8 {
        use config::ChatRestriction::*;
        match self.chat_restriction {
            None => 0,
            Dropped => 1,
            Disabled => 2,
        }
    }
}

/// Back-compat wrapper: config-default snapshot. Callers with
/// a live config should use [`level_settings_bytes_with`].
pub fn level_settings_bytes(world: &WorldState) -> Vec<u8> {
    level_settings_bytes_with(world, &StartGameConfig::default())
}

pub fn level_settings_bytes_with(
    world: &WorldState,
    cfg: &StartGameConfig,
) -> Vec<u8> {
    let mut w = Writer::new();
    w.le64(world.seed as u64);
    w.le16(0);
    w.string("");
    w.varint(0); // spawn settings
    w.varint(if world.flat { 2 } else { 1 }); // generator
    // Wire GameType renumbering owned by velors-core
    // game_mode (spectator 3 -> 6), never the raw id.
    w.varint(velors_core::game_mode::GameMode::bedrock_id_from_raw_id(
        world.gamemode,
    ) as i64);
    w.bool(world.hardcore); // hardcore
    w.varint(world.difficulty as i64);
    let spawn_block = block_pos_of(world.spawn);
    w.block_pos(spawn_block.0, spawn_block.1, spawn_block.2);
    w.bool(true); // achievements disabled
    w.varint(0);
    w.bool(false);
    w.bool(false); // editor fields
    w.varint(world.time_of_day);
    w.varint(0);
    w.bool(false);
    w.string(""); // edu fields
    w.lef32(if world.weather == "rain" || world.weather == "thunder" { 1.0 } else { 0.0 });
    w.lef32(if world.weather == "thunder" { 1.0 } else { 0.0 });
    w.bool(false); // platform locked content
    w.bool(true); // multiplayer game (always, for a server)
    w.bool(cfg.enable_lan_visibility); // LAN broadcast
    w.varint(4);
    w.varint(4); // broadcast modes: public
    w.bool(true); // commands enabled (not allow-cheats, see StartGameConfig)
    w.bool(cfg.texture_packs_required); // texture packs required
    w.bytes(&gamerules_bytes(&world.gamerules, true));
    w.bytes(&experiments_bytes());
    w.bool(cfg.bonus_chest); // bonus chest (config key)
    w.bool(false); // start with map (no config key)
    w.varint(cfg.player_permissions as i64); // player permissions
    w.lei32(cfg.server_chunk_tick_radius); // server chunk tick radius
    for _ in 0..10 {
        w.bool(false); // locked packs ... mute emotes
    }
    w.string(config::MINECRAFT_VERSION);
    w.lei32(0);
    w.lei32(0); // limited world size
    w.bool(true); // new nether
    w.string("");
    w.string(""); // edu shared uri
    w.bool(false); // experimental override: absent
    w.u8(cfg.chat_restriction_wire()); // chat restriction level
    w.bool(cfg.disable_player_interactions); // disable player interactions
    w.string("");
    w.string("");
    w.string(""); // server/world/scenario identifiers
    w.finish()
}

/// Back-compat wrapper: config-default snapshot. The server
/// lane should snapshot the live config once per join and call
/// [`start_game_packet_with`] (exact swap in [`StartGameConfig`]
/// docs); this wrapper keeps current callers compiling and now
/// encodes the config defaults instead of the old hardcoded
/// contradictions.
pub fn start_game_packet(player: &PlayerState, world: &WorldState) -> Vec<u8> {
    start_game_packet_with(player, world, &StartGameConfig::default())
}

pub fn start_game_packet_with(
    player: &PlayerState,
    world: &WorldState,
    cfg: &StartGameConfig,
) -> Vec<u8> {
    let mut w = Writer::with_capacity(48_000);
    w.packet(PK_START_GAME);
    w.varint(player.runtime_id);
    w.varuint(player.runtime_id as u64);
    w.varint(velors_core::game_mode::GameMode::bedrock_id_from_raw_id(
        player.gamemode,
    ) as i64);
    let (x, y, z) = player.position;
    w.vec3(x, y + 1.621, z); // eye position
    w.lef32(0.0);
    w.lef32(0.0); // pitch, yaw
    w.bytes(&level_settings_bytes_with(world, cfg));
    w.string(""); // level id
    w.string(&world.world_name);
    w.string(""); // premium template id
    w.bool(false); // trial
    w.varint(cfg.movement_type_wire());
    w.varint(cfg.rewind_history_size as i64);
    w.bool(cfg.server_authoritative_block_breaking); // PlayerMovementSettings
    w.le64(0); // current tick
    w.varint(0); // enchantment seed
    w.varuint(0); // block palette (vanilla)
    w.bytes(&registry().item_table_bytes());
    w.string(""); // multiplayer correlation id
    w.bool(true); // new inventory system
    // StartGame game version: Minecraft's version, not the
    // velors release (velors-core `release` never feeds the wire).
    w.string(config::MINECRAFT_VERSION);
    w.bytes(EMPTY_NBT); // player actor properties
    w.le64(0); // block palette checksum
    w.bytes(&[0u8; 16]); // world template id (NIL_UUID)
    w.bool(cfg.client_side_chunk_generation); // client-side chunk gen
    w.bool(cfg.block_network_ids_are_hashes); // block network ids are hashes
    w.bool(false); // server authoritative sound (no BDS key)
    w.finish()
}

pub fn crafting_data_empty_packet() -> Vec<u8> {
    let mut w = pkt(PK_CRAFTING_DATA);
    for _ in 0..4 {
        w.varuint(0);
    }
    w.bool(true);
    w.finish()
}

// ---------------------------------------------------------------------------
// CraftingData (protocol 766) from crate::crafting
//
// Wire format verified against gophertunnel v1.43.0 (= protocol 766)
// in tools/gophertest's module cache:
//   minecraft/protocol/packet/crafting_data.go  (packet layout)
//   minecraft/protocol/recipe.go                (recipe types/fields)
//   minecraft/protocol/writer.go                (Recipe, Item,
//                                                ItemDescriptorCount)
//   minecraft/protocol/item_descriptor.go       (descriptor kinds)
//   minecraft/protocol/io.go                    (Slice = varuint len)
//
// Packet: varuint recipe count + recipes, varuint potion recipes,
// varuint potion-container-change recipes, varuint material reducers,
// bool clear-recipes. Each recipe starts with a varint (zigzag) type:
// 0 shapeless, 1 shaped, 2 furnace, 3 furnace-data, 8 smithing
// transform. ItemDescriptorCount = u8 descriptor kind (0 invalid /
// empty cell, 1 default) + [lei16 network id + lei16 metadata if id
// != 0] + varint count. Outputs are plain Items (write_plain_stack),
// exactly gophertunnel's Writer.Item. Shaped/shapeless carry: string
// recipe id, [varint width/height + width*height descriptors | varuint
// descriptor count + descriptors], varuint output count + outputs,
// 16-byte UUID (zero), string station block (no "minecraft:" prefix),
// varint priority, [bool assume-symmetry], unlock requirement
// (u8 context; 1 = always unlocked, no ingredient list), varuint
// recipe network id (unique, never 0). Furnace recipes are only:
// varint input network id, output Item, string station block.
// Smithing transform: string id, template/base/addition descriptors,
// result Item, string block, varuint network id.
//
// Kind mapping (crate::crafting::RecipeKind -> wire):
//   Shaped     -> 1, block "crafting_table"
//   Shapeless  -> 0, block "crafting_table" (inputs expanded to one
//                 count-1 descriptor per grid cell, matching
//                 crafting::match_grid's multiset semantics)
//   Stonecutting -> 0, block "stonecutter"
//   Smelting/Blasting/Smoking/Campfire -> 2, block
//                 "furnace"/"blast_furnace"/"smoker"/"campfire"
//   Smithing   -> 8, block "smithing_table", inputs are
//                 [template, base, addition] in that order
//
// Known risks / deliberate choices (needs a real-client check):
// - Ingredient metadata is the 32767 wildcard (0.7.0; was exact 0,
//   which made meta-variant ingredients never match client-side).
//   Outputs keep crafting::Stack.meta (0 today, so e.g. dyed
//   bed/banner recipes show the meta-0 variant in the recipe book).
// - assume-symmetry = true for every shaped recipe (vanilla recipe
//   JSON default; also matches match_grid's velorstal mirroring).
// - Empty shaped cells are invalid descriptors with count 0.
// - Potion / potion-container-change / material-reducer lists are
//   empty (brewing is handled server-side in containers); with
//   clear-recipes = true the client drops its built-in potion data.
// - Recipes naming items missing from the registry (numeric id 0),
//   oversized patterns (>3x3) or >9 shapeless cells are skipped
//   rather than sent broken; see crafting_data_stats().
// - Duplicate recipe ids from crate::crafting are made unique with a
//   "_2"/"_3" suffix (ids must be unique across all recipe types).
// ---------------------------------------------------------------------------

fn recipe_item_id(name: &str) -> Option<i16> {
    match registry().item_by_name.get(name).copied() {
        Some(id) if id != 0 => Some(id),
        // Registry-unknown (Java spelling): the Geyser hook
        // may map it to its crosswalk-agreed Bedrock pair.
        // Ingredient descriptors carry wildcard meta and
        // furnace inputs any meta, so only the pair's id is
        // needed here; recipe outputs keep their own meta
        // through `write_plain_stack`/`wire_stack`. Without
        // a hook this is the old registry-only `None` and
        // the recipe is skipped, never sent broken.
        _ => remap_unknown_item(name, 0).and_then(|(wire, _)| {
            registry().item_by_name.get(&wire).copied()
                .filter(|id| *id != 0)
        }),
    }
}

/// One ItemDescriptorCount. None = invalid/empty descriptor.
fn write_recipe_descriptor(w: &mut Writer, name: Option<&str>, count: i32) {
    match name.and_then(recipe_item_id) {
        Some(id) => {
            w.u8(1); // ItemDescriptorDefault
            w.lei16(id);
            // 32767 = wildcard metadata (vanilla): our recipe model
            // is name-based, so exact-0 metadata made meta-variant
            // ingredients (dyed bed/banner, potions) never match
            // client-side in the recipe book.
            w.lei16(32767);
            w.varint(count as i64);
        }
        None => {
            w.u8(0); // ItemDescriptorInvalid
            w.varint(0);
        }
    }
}

fn write_recipe_output(w: &mut Writer, out: &crate::crafting::Stack) {
    let stack = ItemStack::with_id(out.name.clone(), out.count, out.meta, 0);
    write_plain_stack(w, Some(&stack));
}

/// A recipe is only sent if every name it mentions resolves to a real
/// network id and its shape fits the client grid.
fn recipe_encodable(r: &crate::crafting::Recipe) -> bool {
    use crate::crafting::RecipeKind::*;
    if r.output.count <= 0 || recipe_item_id(&r.output.name).is_none() {
        return false;
    }
    match r.kind {
        Shaped => match &r.pattern {
            Some((width, height, cells)) => {
                (1..=3).contains(width)
                    && (1..=3).contains(height)
                    && cells.len() == width * height
                    && cells
                        .iter()
                        .flatten()
                        .all(|n| recipe_item_id(n).is_some())
            }
            None => false,
        },
        Shapeless => {
            // i64 sum: two i32::MAX ingredient counts
            // overflowed the i32 cell total (panic in
            // debug, wrap into the 1..=9 window in
            // release) before the per-input check ran.
            let cells: i64 =
                r.inputs.iter().map(|(_, c)| *c as i64).sum();
            (1..=9).contains(&cells)
                && r.inputs
                    .iter()
                    .all(|(n, c)| *c > 0 && recipe_item_id(n).is_some())
        }
        // Stonecutting encodes through the shapeless arm
        // below, which expands the input count into that
        // many ingredient descriptors: a count of 0 sent
        // an ingredient-less recipe, a negative count
        // cast to a huge varuint descriptor count (the
        // client then reads billions of descriptors --
        // broken packet), and >1 is not a stonecutter
        // recipe at all. Exactly one input item, like
        // every vanilla stonecutting recipe.
        Stonecutting => {
            r.inputs.len() == 1
                && r.inputs[0].1 == 1
                && recipe_item_id(&r.inputs[0].0).is_some()
        }
        Smelting | Blasting | Smoking | Campfire => {
            r.inputs.len() == 1 && recipe_item_id(&r.inputs[0].0).is_some()
        }
        Smithing => {
            r.inputs.len() == 3
                && r.inputs.iter().all(|(n, _)| recipe_item_id(n).is_some())
        }
    }
}

/// Cached CraftingData packet + stats, keyed on
/// `ITEM_WIRE_REMAP_GEN` (see there): a hook install or
/// uninstall rebuilds instead of serving stale bytes.
/// The packet rides an `Arc` so cache hits — above all
/// `crafting_data_stats`, which needs only the counts —
/// never clone the ~256KB packet just to read them
/// (main.rs's warm-up comment already promised stats
/// build "without cloning it"; the old `Vec` cache
/// cloned the whole packet on every stats call).
static CRAFTING_PACKET:
    RwLock<Option<(u64, Arc<Vec<u8>>, usize, usize)>> =
    RwLock::new(None);

fn crafting_data_cached() -> (Arc<Vec<u8>>, usize, usize) {
    use crate::crafting::RecipeKind::*;
    let gen = ITEM_WIRE_REMAP_GEN.load(Ordering::SeqCst);
    if let Some((g, packet, encoded, skipped)) =
        &*CRAFTING_PACKET.read().unwrap()
    {
        if *g == gen {
            return (Arc::clone(packet), *encoded, *skipped);
        }
    }
    let built = {
        let all = crate::crafting::recipes();
        let encodable: Vec<&crate::crafting::Recipe> =
            all.iter().filter(|r| recipe_encodable(r)).collect();
        let skipped = all.len() - encodable.len();

        let mut w = Writer::with_capacity(256_000);
        w.packet(PK_CRAFTING_DATA);
        w.varuint(encodable.len() as u64);
        let mut seen_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut next_network_id: u64 = 1; // must be unique and never 0
        for r in &encodable {
            // Recipe ids must be unique across all types on the wire.
            let mut recipe_id = r.id.clone();
            if !seen_ids.insert(recipe_id.clone()) {
                let mut n = 2;
                loop {
                    recipe_id = format!("{}_{}", r.id, n);
                    if seen_ids.insert(recipe_id.clone()) {
                        break;
                    }
                    n += 1;
                }
            }
            match r.kind {
                Shaped => {
                    let (width, height, cells) = r.pattern.as_ref().unwrap();
                    w.varint(1); // RecipeShaped
                    w.string(&recipe_id);
                    w.varint(*width as i64);
                    w.varint(*height as i64);
                    for cell in cells {
                        write_recipe_descriptor(&mut w, cell.as_deref(), 1);
                    }
                    w.varuint(1); // one output stack
                    write_recipe_output(&mut w, &r.output);
                    w.bytes(&[0u8; 16]); // UUID (unused since CraftingEvent)
                    w.string("crafting_table");
                    w.varint(0); // priority
                    w.bool(true); // assume symmetry
                    w.u8(1); // unlock: always unlocked
                    w.varuint(next_network_id);
                    next_network_id += 1;
                }
                Shapeless | Stonecutting => {
                    w.varint(0); // RecipeShapeless
                    w.string(&recipe_id);
                    let cells: i32 = r.inputs.iter().map(|(_, c)| *c).sum();
                    w.varuint(cells as u64);
                    for (name, count) in &r.inputs {
                        for _ in 0..*count {
                            write_recipe_descriptor(&mut w, Some(name), 1);
                        }
                    }
                    w.varuint(1);
                    write_recipe_output(&mut w, &r.output);
                    w.bytes(&[0u8; 16]);
                    w.string(if r.kind == Stonecutting {
                        "stonecutter"
                    } else {
                        "crafting_table"
                    });
                    w.varint(0);
                    w.u8(1);
                    w.varuint(next_network_id);
                    next_network_id += 1;
                }
                Smelting | Blasting | Smoking | Campfire => {
                    w.varint(2); // RecipeFurnace (any input metadata)
                    w.varint(recipe_item_id(&r.inputs[0].0).unwrap() as i64);
                    write_recipe_output(&mut w, &r.output);
                    w.string(match r.kind {
                        Smelting => "furnace",
                        Blasting => "blast_furnace",
                        Smoking => "smoker",
                        _ => "campfire",
                    });
                }
                Smithing => {
                    w.varint(8); // RecipeSmithingTransform
                    w.string(&recipe_id);
                    for (name, _) in &r.inputs {
                        write_recipe_descriptor(&mut w, Some(name), 1);
                    }
                    write_recipe_output(&mut w, &r.output);
                    w.string("smithing_table");
                    w.varuint(next_network_id);
                    next_network_id += 1;
                }
            }
        }
        w.varuint(0); // potion recipes
        w.varuint(0); // potion container change recipes
        w.varuint(0); // material reducers
        w.bool(true); // clear recipes: only ours are active client-side
        (Arc::new(w.finish()), encodable.len(), skipped)
    };
    // Stored under the generation captured before the
    // build: if the hook changed mid-build, the next call
    // sees a stale generation and rebuilds.
    *CRAFTING_PACKET.write().unwrap() =
        Some((gen, Arc::clone(&built.0), built.1, built.2));
    built
}

/// Full CraftingData packet with every encodable recipe from
/// `crate::crafting` (shaped/shapeless/stonecutting/furnace-family/
/// smithing). Cached; see the encoding/risk notes above.
/// NOTE: server.rs still sends `crafting_data_empty_packet()` in the
/// spawn burst — the integrator should switch it to this packet.
pub fn crafting_data_packet() -> Vec<u8> {
    // The one unavoidable copy: callers own the bytes
    // they send. Stats below pay no such copy.
    (*crafting_data_cached().0).clone()
}

/// (recipes encoded in `crafting_data_packet`, recipes skipped because
/// a name is missing from the registry or the shape cannot be sent).
/// Builds the cached packet on a miss, but never clones it.
pub fn crafting_data_stats() -> (usize, usize) {
    let (_, encoded, skipped) = crafting_data_cached();
    (encoded, skipped)
}

/// Recipe network ids as assigned in `crafting_data_packet`:
/// sequential from 1 over encodable recipes in `crafting::recipes()`
/// order, except furnace-family recipes which carry no network id
/// on the wire. This is the id the client sends back in
/// craft_recipe / craft_recipe_auto stack actions.
fn recipe_network_index()
    -> Arc<Vec<&'static crate::crafting::Recipe>>
{
    use crate::crafting::RecipeKind::*;
    // Generation-keyed like CRAFTING_PACKET: the index must
    // list exactly the recipes the packet built under the
    // same hook carries, or client-sent network ids would
    // resolve to the wrong recipe after a hook change.
    // `Arc`-shared: `recipe_by_network_id` runs on every
    // client craft action, and the old `Vec` cache cloned
    // the whole >800-entry index (an allocation + memcpy)
    // just to read one entry out of it.
    static INDEX: RwLock<Option<(
        u64, Arc<Vec<&'static crate::crafting::Recipe>>)>> =
        RwLock::new(None);
    let gen = ITEM_WIRE_REMAP_GEN.load(Ordering::SeqCst);
    if let Some((g, index)) = &*INDEX.read().unwrap() {
        if *g == gen {
            return Arc::clone(index);
        }
    }
    let built = Arc::new(
        crate::crafting::recipes().iter()
            .filter(|r| recipe_encodable(r))
            .filter(|r| !matches!(r.kind,
                Smelting | Blasting | Smoking | Campfire))
            .collect::<Vec<&'static crate::crafting::Recipe>>());
    *INDEX.write().unwrap() =
        Some((gen, Arc::clone(&built)));
    built
}
/// Resolve a client-sent recipe network id to the recipe
/// (recipe-book click, stonecutter selection, smithing).
pub fn recipe_by_network_id(network_id: u64)
    -> Option<&'static crate::crafting::Recipe>
{
    if network_id == 0 {
        return None;
    }
    recipe_network_index().get((network_id - 1) as usize).copied()
}
/// Network id of a recipe, if it is sent in CraftingData with one.
pub fn recipe_network_id(recipe: &crate::crafting::Recipe) -> Option<u64> {
    recipe_network_index().iter()
        .position(|r| std::ptr::eq(*r, recipe))
        .map(|i| i as u64 + 1)
}

/// UpdateAdventureSettings (0xBC) as sent in the pre-spawn
/// burst. Wire order per gophertunnel v1.43.0 (protocol 766)
/// `UpdateAdventureSettings.Marshal`: NoPvM, NoMvP,
/// ImmutableWorld, ShowNameTags, AutoJump — five bools.
/// There is no NoPvP field in 766 (that belonged to the
/// legacy AdventureSettings packet, id 55, replaced since
/// 1.19.10); the old struct sent no_pvp/no_pvm/no_mvp into
/// the NoPvM/NoMvP/ImmutableWorld slots, so a non-default
/// setting would have frozen the world instead of toggling
/// mob combat. Default bytes are unchanged.
#[derive(Clone, Copy, Debug)]
pub struct AdventureSettings {
    pub no_pvm: bool,
    pub no_mvp: bool,
    pub immutable_world: bool,
    pub show_name_tags: bool,
    pub auto_jump: bool,
}
impl Default for AdventureSettings {
    fn default() -> Self {
        Self { no_pvm: false, no_mvp: false,
               immutable_world: false,
               show_name_tags: true, auto_jump: true }
    }
}
pub fn update_adventure_settings_packet(s: &AdventureSettings) -> Vec<u8> {
    let mut w = pkt(PK_UPDATE_ADVENTURE_SETTINGS);
    w.bool(s.no_pvm);
    w.bool(s.no_mvp);
    w.bool(s.immutable_world);
    w.bool(s.show_name_tags);
    w.bool(s.auto_jump);
    w.finish()
}

pub fn set_spawn_position_packet(spawn: Vec3) -> Vec<u8> {
    let mut w = pkt(PK_SET_SPAWN_POSITION);
    let block = block_pos_of(spawn);
    w.varint(1);
    w.block_pos(block.0, block.1, block.2);
    w.varint(0);
    w.block_pos(block.0, block.1, block.2);
    w.finish()
}

// ---------------------------------------------------------------------------
// Builders: text / time / misc world state
// ---------------------------------------------------------------------------

/// Text packet. source None = system (type 6), Some = chat (type 1).
pub fn text_packet(message: &str, source: Option<&str>) -> Vec<u8> {
    let msg = if message.is_empty() { " " } else { message };
    let mut w = pkt(PK_TEXT);
    match source {
        None => {
            w.u8(6);
            w.bool(false);
            w.string(msg);
        }
        Some(src) => {
            w.u8(1);
            w.bool(false);
            w.string(src);
            w.string(msg);
        }
    }
    w.string("");
    w.string("");
    w.string("");
    w.finish()
}

pub fn set_time_packet(time_of_day: i64) -> Vec<u8> {
    let mut w = pkt(PK_SET_TIME);
    w.varint(wire_i32(time_of_day)); // Varint32
    w.finish()
}

pub fn set_difficulty_packet(difficulty: u64) -> Vec<u8> {
    let mut w = pkt(PK_SET_DIFFICULTY);
    w.varuint(wire_u32(difficulty)); // Varuint32
    w.finish()
}

pub fn game_rules_changed_packet(rules: &[(String, GameRuleValue)]) -> Vec<u8> {
    let mut w = pkt(PK_GAME_RULES_CHANGED);
    w.bytes(&gamerules_bytes(rules, false));
    w.finish()
}

/// `mode` is the internal gamemode id (0-3); the wire
/// GameType renumbering (spectator -> 6) is velors-core
/// game_mode's, applied here so no caller can send raw 3.
pub fn set_player_game_type_packet(mode: i64) -> Vec<u8> {
    let mut w = pkt(PK_SET_PLAYER_GAME_TYPE);
    w.varint(velors_core::game_mode::GameMode::bedrock_id_from_raw_id(
        wire_i32(mode) as i32,
    ) as i64); // Varint32
    w.finish()
}

pub fn update_player_game_type_packet(player: &PlayerState) -> Vec<u8> {
    update_player_game_type_raw(
        velors_core::game_mode::GameMode::bedrock_id_from_raw_id(
            player.gamemode,
        ) as i64,
        player.runtime_id,
    )
}
pub fn update_player_game_type_raw(mode: i64, runtime_id: i64) -> Vec<u8> {
    let mut w = pkt(PK_UPDATE_PLAYER_GAME_TYPE);
    w.varint(wire_i32(mode)); // Varint32; runtime id is Varint64
    w.varint(runtime_id);
    w.varuint(0);
    w.finish()
}

pub fn chunk_radius_updated_packet(radius: i64) -> Vec<u8> {
    let mut w = pkt(PK_CHUNK_RADIUS_UPDATED);
    w.varint(wire_i32(radius)); // Varint32
    w.finish()
}

pub fn network_chunk_publisher_update_packet(position: Vec3, radius_chunks: i64) -> Vec<u8> {
    let mut w = pkt(PK_NETWORK_CHUNK_PUBLISHER_UPDATE);
    let block = block_pos_of(position);
    w.signed_block_pos(block.0, block.1, block.2);
    // Radius is Varuint32 blocks; clamp before the x16 so a
    // negative/huge chunk radius cannot wrap into a 6+-byte
    // varuint or a nonsense publisher radius.
    w.varuint(wire_u32(
        (radius_chunks.clamp(0, (u32::MAX / 16) as i64) * 16) as u64));
    w.le32(0); // saved chunks
    w.finish()
}

pub const LEVEL_EVENT_PARTICLE_DESTROY: i64 = 2001;
pub const LEVEL_EVENT_PARTICLE_PUNCH_BLOCK: i64 = 2014;
pub const LEVEL_EVENT_BLOCK_START_BREAK: i64 = 3600;
pub const LEVEL_EVENT_BLOCK_STOP_BREAK: i64 = 3601;
pub const LEVEL_EVENT_BLOCK_BREAK_SPEED: i64 = 3602;

pub fn level_event_packet(event: i64, pos: Vec3, data: i64) -> Vec<u8> {
    let mut w = pkt(PK_LEVEL_EVENT);
    w.varint(wire_i32(event)); // Varint32
    w.vec3(pos.0, pos.1, pos.2);
    w.varint(wire_i32(data)); // Varint32
    w.finish()
}

/// UpdateBlock flags (gophertunnel update_block.go /
/// PocketMine UpdateBlockPacket): FLAG_NEIGHBORS=1,
/// FLAG_NETWORK=2, FLAG_NOGRAPHIC=4, FLAG_PRIORITY=8.
pub const UPDATE_BLOCK_FLAG_NEIGHBORS: u64 = 1;
pub const UPDATE_BLOCK_FLAG_NETWORK: u64 = 2;
pub const UPDATE_BLOCK_FLAG_NO_GRAPHIC: u64 = 4;
pub const UPDATE_BLOCK_FLAG_PRIORITY: u64 = 8;
/// PocketMine FLAG_ALL: neighbours + network.
pub const UPDATE_BLOCK_FLAGS_ALL: u64 =
    UPDATE_BLOCK_FLAG_NEIGHBORS | UPDATE_BLOCK_FLAG_NETWORK;
/// PocketMine FLAG_ALL_PRIORITY: for player-caused changes and
/// prediction resyncs (door/trapdoor toggle, rejected placement),
/// so the client applies the authoritative state immediately
/// instead of keeping its predicted one.
pub const UPDATE_BLOCK_FLAGS_ALL_PRIORITY: u64 =
    UPDATE_BLOCK_FLAGS_ALL | UPDATE_BLOCK_FLAG_PRIORITY;

pub fn update_block_packet_flags(
    x: i32, y: i32, z: i32, runtime_id: i32, flags: u64,
) -> Vec<u8> {
    let mut w = pkt(PK_UPDATE_BLOCK);
    w.block_pos(x, y, z); // UBlockPos
    w.varuint(runtime_id as u32 as u64);
    w.varuint(wire_u32(flags)); // Varuint32
    w.varuint(0); // data layer
    w.finish()
}

pub fn update_block_packet(x: i32, y: i32, z: i32, runtime_id: i32) -> Vec<u8> {
    update_block_packet_flags(
        x, y, z, runtime_id, UPDATE_BLOCK_FLAGS_ALL)
}

/// UpdateBlock with FLAG_ALL_PRIORITY — use for hand toggles
/// (door/trapdoor/fence gate/lever) and resync_blocks so a
/// client-predicted open/close is reconciled in the same frame.
pub fn update_block_priority_packet(
    x: i32, y: i32, z: i32, runtime_id: i32,
) -> Vec<u8> {
    update_block_packet_flags(
        x, y, z, runtime_id, UPDATE_BLOCK_FLAGS_ALL_PRIORITY)
}

pub fn set_health_packet(health: f32) -> Vec<u8> {
    let mut w = pkt(PK_SET_HEALTH);
    w.varint(wire_i32(health as i64)); // Varint32
    w.finish()
}

/// Respawn states (gophertunnel v1.43.0 p766
/// `packet/respawn.go`): SearchingForSpawn 0,
/// ReadyToSpawn 1, ClientReadyToSpawn 2. No other
/// state exists in 766.
pub const RESPAWN_STATE_SEARCHING: u8 = 0;
pub const RESPAWN_STATE_READY: u8 = 1;
pub const RESPAWN_STATE_CLIENT_READY: u8 = 2;

pub fn respawn_packet(player: &PlayerState, state: u8) -> Vec<u8> {
    respawn_raw(player.position, state, player.runtime_id)
}
pub fn respawn_raw(position: Vec3, state: u8, runtime_id: i64) -> Vec<u8> {
    let mut w = pkt(PK_RESPAWN);
    w.vec3(position.0, position.1, position.2);
    // Strict 766: a phantom state byte is a shape no
    // 766 client sends/expects; fall back to Searching
    // (the harmless first step) instead of emitting it.
    w.u8(if state <= RESPAWN_STATE_CLIENT_READY {
        state
    } else {
        RESPAWN_STATE_SEARCHING
    });
    w.varuint(runtime_id as u64);
    w.finish()
}

pub fn change_dimension_packet(
    dimension: i64,
    position: Vec3,
    respawn: bool,
    loading_screen_id: Option<u32>,
) -> Vec<u8> {
    let mut w = pkt(PK_CHANGE_DIMENSION);
    w.varint(wire_i32(dimension)); // Varint32
    w.vec3(position.0, position.1, position.2);
    w.bool(respawn);
    match loading_screen_id {
        None => w.bool(false),
        Some(id) => {
            w.bool(true);
            w.le32(id)
        }
    };
    w.finish()
}


// ---------------------------------------------------------------------------
// Dimension-change stagger (End/Nether black screen, 0.7.2)
//
// Join black-screen root cause (EXBY testD/E, 2026-12-15): heavy
// packets in one burst while the phone client is on a loading
// screen. change_dimension in server.rs repeated the same shape
// in ONE tick: removals + ChangeDimension + StopSound, chunk
// publisher + 9 LevelChunks, PlayerAction ack + PlayStatus
// PLAYER_SPAWN + PlayerList (own skin, ~19KB) + MovePlayer +
// other players' PlayerList/AddPlayer + every AddItemActor +
// sync_mob_visibility (all mobs in the new dimension). Nothing
// gated on dimension_change_pending, and the client's
// ServerBoundLoadingScreen (0x138) was ignored. Going to the End
// black-screened the phone the same way join used to.
//
// Stagger design (mirrors tick_join_packets: one heavy step
// every 5s after spawn, HeavyGate HEAVY_STAGGER parity;
// essential small packets stay prompt so the loading screen
// can finish):
//   t+0s  Initial: removals + ChangeDimension + StopSound.
//         Nothing else in this batch.
//   t+1s  FirstChunks: NetworkChunkPublisherUpdate + first
//         DIMENSION_FIRST_CHUNK_BUDGET (9) LevelChunks. The
//         remaining chunk queue keeps the normal per-tick
//         budget (flush_all_chunk_queues) — do not flush the
//         whole radius at once. May fire earlier if the client
//         sends ServerBoundLoadingScreen type=Start with the
//         matching loading_screen_id; the 1s timer is the
//         fallback when it never does.
//   then  SpawnAck (immediately after FirstChunks, same step):
//         PlayerAction DIMENSION_CHANGE_ACK (14) + PlayStatus
//         PLAYER_SPAWN + MovePlayer(teleport) + SetActorMotion
//         + SetTime. All small; the client needs these to clear
//         the loading screen.
//   t+5s  OwnPlayerList: PlayerSkin own-skin refresh (heavy;
//         enum name kept for API stability).
//   t+10s WorldActors: other players' PlayerList+AddPlayer,
//         AddItemActor for dimension items, mob visibility.
// Heavy steps (OwnPlayerList, WorldActors) keep >=5s spacing
// (the session HeavyGate floor; enqueueing earlier only left
// them held in the gate queue, it never sped the wire up)
// from ChangeDimension even if the client acks early, exactly
// like the join stagger; a second dimension change (or respawn
// dimension change) cancels/replaces the pending plan, and
// disconnect drops it. dimension_change_pending stays true
// until SpawnAck has been sent AND the client acks (PlayerAction
// 14 or ServerBoundLoadingScreen type=End), whichever the
// integrator can observe; portal ticks must not re-trigger
// while a plan is pending.

/// Block containing a feet position: floor, not truncation.
/// `(-0.5, 49.0, -2.5)` is block `(-1, 49, -3)`; `as i32`
/// truncation would name block `(0, 49, -2)`, one block off
/// on every negative axis — the spawn/publisher packets below
/// must agree with the chunk the client is told to load.
fn block_pos_of(position: Vec3) -> BlockPos {
    (velors_core::jmath::floor_i32(f64::from(position.0)),
     velors_core::jmath::floor_i32(f64::from(position.1)),
     velors_core::jmath::floor_i32(f64::from(position.2)))
}

/// Seconds between heavy dimension-change steps. Equal to
/// server.rs HeavyGate HEAVY_STAGGER (5s): the plan must not
/// enqueue a heavy sooner than the gate could ever send it.
pub const DIMENSION_HEAVY_STAGGER_SECS: u64 = 5;
/// Delay before the first chunk batch after ChangeDimension.
pub const DIMENSION_FIRST_CHUNKS_DELAY_MS: u64 = 1000;
/// LevelChunks in the first dimension-change batch (3x3 around
/// the arrival point, same as join_chunk_budget's floor).
pub const DIMENSION_FIRST_CHUNK_BUDGET: usize = 9;
/// PlayerAction action id: dimension change done/ack.
pub const ACTION_DIMENSION_CHANGE_DONE: i64 = 14;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DimensionChangeStep {
    /// Removals + ChangeDimension + StopSound (t+0).
    Initial,
    /// Publisher update + first chunks, then spawn ack batch.
    FirstChunks,
    /// Own-skin PlayerSkin refresh (heavy, t+5s).
    OwnPlayerList,
    /// Other players, item actors, mob visibility (t+10s).
    WorldActors,
}

impl DimensionChangeStep {
    /// Earliest offset from ChangeDimension, milliseconds.
    pub fn delay_ms(self) -> u64 {
        match self {
            DimensionChangeStep::Initial => 0,
            DimensionChangeStep::FirstChunks => {
                DIMENSION_FIRST_CHUNKS_DELAY_MS
            }
            DimensionChangeStep::OwnPlayerList => {
                DIMENSION_HEAVY_STAGGER_SECS * 1000
            }
            DimensionChangeStep::WorldActors => {
                DIMENSION_HEAVY_STAGGER_SECS * 2000
            }
        }
    }
    pub fn next(self) -> Option<DimensionChangeStep> {
        match self {
            DimensionChangeStep::Initial => {
                Some(DimensionChangeStep::FirstChunks)
            }
            DimensionChangeStep::FirstChunks => {
                Some(DimensionChangeStep::OwnPlayerList)
            }
            DimensionChangeStep::OwnPlayerList => {
                Some(DimensionChangeStep::WorldActors)
            }
            DimensionChangeStep::WorldActors => None,
        }
    }
    /// Heavy steps must never share a batch/tick with another
    /// heavy step or with ChangeDimension itself.
    pub fn is_heavy(self) -> bool {
        matches!(self,
            DimensionChangeStep::OwnPlayerList
            | DimensionChangeStep::WorldActors)
    }
}

/// The full ordered stagger plan for one dimension change.
pub fn dimension_change_plan() -> [DimensionChangeStep; 4] {
    use DimensionChangeStep::*;
    [Initial, FirstChunks, OwnPlayerList, WorldActors]
}

/// Step 0 batch: actor removals, ChangeDimension, StopSound.
/// Send alone; do not append chunks/PlayerList/mob spawns.
pub fn dimension_change_initial_packets(
    removals: Vec<Vec<u8>>,
    dimension: i64,
    position: Vec3,
    respawn: bool,
    loading_screen_id: u32,
) -> Vec<Vec<u8>> {
    let mut packets = removals;
    packets.push(change_dimension_packet(
        dimension, position, respawn, Some(loading_screen_id)));
    packets.push(stop_sound_packet("", true));
    packets
}

/// Spawn-ack batch, sent right after the first chunk batch:
/// PlayerAction ack, PLAYER_SPAWN, teleport MovePlayer,
/// zero motion, world time. Deliberately no PlayerList/skin,
/// no AddPlayer/AddActor — those are the staggered heavy steps.
pub fn dimension_change_spawn_packets(
    player: &PlayerState,
    position: Vec3,
    time_of_day: i64,
    last_auth_tick: u64,
) -> Vec<Vec<u8>> {
    // `position` is authoritative: the caller's PlayerState may
    // still hold the pre-change feet position (or one moved by
    // auth input during the loading screen), so the teleport
    // must not read `player.position`.
    let mut arrived = player.clone();
    arrived.position = position;
    vec![
        player_action_packet(
            player.runtime_id,
            ACTION_DIMENSION_CHANGE_DONE,
            block_pos_of(position),
            0,
        ),
        play_status_packet(3), // PLAYER_SPAWN
        move_player_packet(&arrived, 2, last_auth_tick),
        set_actor_motion_packet(player.runtime_id, (0.0, 0.0, 0.0)),
        set_time_packet(time_of_day),
    ]
}

/// ServerBoundLoadingScreen (client -> server, 0x138):
/// varint32 type (0 unknown, 1 start, 2 end) + optional LE u32
/// loading screen id (gophertunnel
/// packet/server_bound_loading_screen.go).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadingScreenEvent {
    pub kind: i64,
    pub loading_screen_id: Option<u32>,
}
pub const LOADING_SCREEN_UNKNOWN: i64 = 0;
pub const LOADING_SCREEN_START: i64 = 1;
/// Last LoadingScreenType id in 766 (End); the block is
/// Unknown 0, Start 1, End 2 (gophertunnel v1.43.0 p766
/// `packet/server_bound_loading_screen.go`).
pub const LOADING_SCREEN_END: i64 = 2;

pub fn parse_server_bound_loading_screen(
    payload: &[u8],
) -> ParseResult<LoadingScreenEvent> {
    let mut r = Reader::new(payload);
    let kind = rd_varint32(&mut r)? as i64;
    // Strict 766: only 0..=2 exist (see the consts
    // above). Accepting a phantom kind handed the
    // dimension-change handler an event no 766 client
    // sends (same strictness as parse_interact's
    // action check).
    if !(LOADING_SCREEN_UNKNOWN..=LOADING_SCREEN_END)
        .contains(&kind)
    {
        return Err(format!(
            "bad ServerBoundLoadingScreen type {}", kind));
    }
    let has_id = rd_bool(&mut r)?;
    let loading_screen_id = if has_id {
        let b = rd_bytes(&mut r, 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    } else {
        None
    };
    rd_finish(&r, "ServerBoundLoadingScreen")?;
    Ok(LoadingScreenEvent { kind, loading_screen_id })
}

pub fn transfer_packet(address: &str, port: u16) -> Vec<u8> {
    let mut w = pkt(PK_TRANSFER);
    w.string(address);
    w.le16(port);
    w.bool(false);
    w.finish()
}

pub fn update_soft_enum_packet(name: &str, values: &[String]) -> Vec<u8> {
    let mut w = pkt(PK_UPDATE_SOFT_ENUM);
    w.string(name);
    w.varuint(values.len() as u64);
    for v in values {
        w.string(v);
    }
    w.u8(2); // REPLACE
    w.finish()
}

// ---------------------------------------------------------------------------
// Builders: attributes / abilities / metadata
// ---------------------------------------------------------------------------

pub const MOVEMENT_ATTRIBUTE: f32 = 0.10;
pub const SPRINT_MULTIPLIER: f32 = 1.3;
pub const FLIGHT_SPEED_MULTIPLIER: f32 = 0.05;
pub const EYE_HEIGHT: f32 = 1.62;
pub const PLAYER_WIDTH: f32 = 0.6;
pub const PLAYER_HEIGHT: f32 = 1.8;

/// Vanilla XP curve: (level, progress 0..1 to next level).
/// Exact cumulative XP to reach `level` (vanilla curve:
/// to-next is 2L+7 below 16, 5L-38 below 31, 9L-158
/// above). i128 so no level in i64 range overflows and
/// no f64 rounding creeps in — the old f64 form was
/// already off by 8 points at level 123_456_789.
fn xp_total_for_level_i128(level: i128) -> i128 {
    let level = level.max(0);
    if level <= 16 {
        level * level + 6 * level
    } else if level <= 31 {
        (5 * level * level - 81 * level + 720) / 2
    } else {
        (9 * level * level - 325 * level + 4440) / 2
    }
}

pub fn xp_level_and_progress(total: i64) -> (i64, f32) {
    // Closed-form inversion of the cumulative curve, not
    // the old one-level-at-a-time loop: a huge xp_total
    // (corrupt save, plugin add_xp — commands.rs caps
    // only its own path at level 24791) took ~1.43e9
    // iterations at i64::MAX on the next attributes
    // send, hanging the tick. The f64 sqrt only seeds
    // the level; exact i128 correction steps (a handful
    // at most) make the result identical to the loop
    // for every total.
    let total = total.max(0) as i128;
    let t = total as f64;
    let mut level: i128 = if total < 394 {
        // Cumulative at 17; first quadratic region.
        (((36.0 + 4.0 * t).sqrt() - 6.0) / 2.0) as i128
    } else if total < 1628 {
        // Cumulative at 32; second region (its formula
        // overshoots by one level just below 1628, the
        // correction below steps back).
        ((81.0 + (40.0 * t - 7839.0).sqrt()) / 10.0) as i128
    } else {
        ((325.0 + (72.0 * t - 54215.0).sqrt()) / 18.0)
            as i128
    };
    if level < 0 {
        level = 0;
    }
    while xp_total_for_level_i128(level + 1) <= total {
        level += 1;
    }
    while xp_total_for_level_i128(level) > total {
        level -= 1;
    }
    let into = total - xp_total_for_level_i128(level);
    let need = xp_total_for_level_i128(level + 1)
        - xp_total_for_level_i128(level);
    (level as i64, into as f32 / need as f32)
}

pub fn xp_total_for_level(level: i64) -> i64 {
    // Saturate at i64::MAX instead of the old f64 cast:
    // exact for every level whose total fits, monotone
    // above that.
    xp_total_for_level_i128(level as i128)
        .min(i64::MAX as i128) as i64
}

pub fn movement_attribute_value(player: &PlayerState) -> f32 {
    let base = player.attr_overrides.get("movement_speed").copied().unwrap_or(MOVEMENT_ATTRIBUTE);
    let mut value = base * if player.sprinting { SPRINT_MULTIPLIER } else { 1.0 };
    // Speed/Slowness amounts are owned by the stored effect dispatch.
    value *= velors_world::stored_effect_attributes::bedrock_multiplied_total_factor(
        "minecraft:movement_speed",
        &[
            ("speed", player.effect_level("speed")),
            ("slowness", player.effect_level("slowness")),
        ],
    )
    .max(0.0) as f32;
    value
}

pub fn max_health_value(player: &PlayerState) -> f32 {
    player.attr_overrides.get("max_health").copied().unwrap_or(20.0)
        + velors_world::stored_effect_attributes::bedrock_add_value_modifier(
            "minecraft:max_health",
            &[("health_boost", player.effect_level("health_boost"))],
        ) as f32
}

pub fn update_attributes_packet(player: &PlayerState) -> Vec<u8> {
    let ov = |k: &str, d: f32| player.attr_overrides.get(k).copied().unwrap_or(d);
    let (xp_level, xp_progress) = xp_level_and_progress(player.xp_total);
    let attrs: [(&str, f32, f32, f32); 11] = [
        ("minecraft:health", 0.0, max_health_value(player), player.health),
        ("minecraft:follow_range", 0.0, 2048.0, ov("follow_range", 16.0)),
        ("minecraft:knockback_resistance", 0.0, 1.0, ov("knockback_resistance", 0.0)),
        ("minecraft:movement", 0.0, 3.4e38, movement_attribute_value(player)),
        (
            "minecraft:attack_damage",
            0.0,
            3.4e38,
            ov("attack_damage", 1.0)
                + velors_world::stored_effect_attributes::bedrock_attack_damage_modifier(
                    player.effect_level("strength"),
                    player.effect_level("weakness"),
                ) as f32,
        ),
        (
            "minecraft:absorption",
            0.0,
            3.4e38,
            velors_world::stored_effect_attributes::bedrock_add_value_modifier(
                "minecraft:max_absorption",
                &[("absorption", player.effect_level("absorption"))],
            ) as f32,
        ),
        ("minecraft:player.hunger", 0.0, 20.0, player.hunger),
        ("minecraft:player.saturation", 0.0, 20.0, player.saturation),
        ("minecraft:player.exhaustion", 0.0, 40.0, player.exhaustion),
        ("minecraft:player.level", 0.0, 24791.0, xp_level as f32),
        ("minecraft:player.experience", 0.0, 1.0, xp_progress),
    ];
    let mut w = pkt(PK_UPDATE_ATTRIBUTES);
    w.varuint(player.runtime_id as u64);
    w.varuint(attrs.len() as u64);
    for (name, mn, mx, cur) in attrs {
        w.lef32(mn);
        w.lef32(mx);
        w.lef32(cur);
        w.lef32(mn);
        w.lef32(mx);
        w.lef32(cur);
        w.string(name);
        w.varuint(0); // no modifiers
    }
    w.varuint(0); // tick
    w.finish()
}

pub const ABILITY_BUILD: u32 = 0;
pub const ABILITY_MINE: u32 = 1;
pub const ABILITY_DOORS: u32 = 2;
pub const ABILITY_CONTAINERS: u32 = 3;
pub const ABILITY_ATTACK_PLAYERS: u32 = 4;
pub const ABILITY_ATTACK_MOBS: u32 = 5;
pub const ABILITY_OPERATOR: u32 = 6;
pub const ABILITY_TELEPORT: u32 = 7;
pub const ABILITY_INVULNERABLE: u32 = 8;
pub const ABILITY_FLYING: u32 = 9;
pub const ABILITY_ALLOW_FLIGHT: u32 = 10;
pub const ABILITY_INFINITE_RESOURCES: u32 = 11;
pub const ABILITY_LIGHTNING: u32 = 12;
pub const ABILITY_FLY_SPEED: u32 = 13;
pub const ABILITY_WALK_SPEED: u32 = 14;
pub const ABILITY_MUTED: u32 = 15;
pub const ABILITY_WORLD_BUILDER: u32 = 16;
pub const ABILITY_NO_CLIP: u32 = 17;
pub const ABILITY_PRIVILEGED_BUILDER: u32 = 18;

/// UpdateAbilities from the live derivation in
/// `player::PlayerAbilities` (BH139/BH196) — the single
/// encoder for this packet. `operator` drives both permission
/// bytes, as before; speeds ride from the struct so a future
/// per-player fly/walk speed needs no packet change. Server
/// lanes holding a `player::Player` should prefer
/// `update_abilities_packet_with(p.runtime_id(), &p.abilities())`
/// over the `PlayerState` wrapper below.
pub fn update_abilities_packet_with(
    runtime_id: i64,
    abilities: &crate::player::PlayerAbilities,
) -> Vec<u8> {
    let mut w = pkt(PK_UPDATE_ABILITIES);
    write_ability_data(&mut w, runtime_id, abilities);
    w.finish()
}

/// AbilityData body shared by UpdateAbilities and the copy
/// embedded in AddPlayer (gophertunnel protocol/ability.go:
/// LE i64 unique id, player/command permission bytes, u8
/// layer count, then one base layer). AddPlayer used to
/// hardcode visitor permissions, all-false values and zero
/// fly/walk speeds, so every other client saw the joining
/// player as a permissionless visitor whatever their real
/// gamemode/op state; both packets now encode the same
/// derived abilities and cannot drift.
fn write_ability_data(
    w: &mut Writer,
    runtime_id: i64,
    abilities: &crate::player::PlayerAbilities,
) {
    let bool_abilities: [(u32, bool); 17] = [
        (ABILITY_BUILD, abilities.build),
        (ABILITY_MINE, abilities.mine),
        (ABILITY_DOORS, abilities.doors),
        (ABILITY_CONTAINERS, abilities.containers),
        (ABILITY_ATTACK_PLAYERS, abilities.attack_players),
        (ABILITY_ATTACK_MOBS, abilities.attack_mobs),
        (ABILITY_OPERATOR, abilities.operator),
        (ABILITY_TELEPORT, abilities.teleport),
        (ABILITY_INVULNERABLE, abilities.invulnerable),
        (ABILITY_FLYING, abilities.flying),
        (ABILITY_ALLOW_FLIGHT, abilities.allow_flight),
        (ABILITY_INFINITE_RESOURCES, abilities.infinite_resources),
        (ABILITY_LIGHTNING, abilities.lightning),
        (ABILITY_MUTED, abilities.muted),
        (ABILITY_WORLD_BUILDER, abilities.world_builder),
        (ABILITY_NO_CLIP, abilities.no_clip),
        (ABILITY_PRIVILEGED_BUILDER, abilities.privileged_builder),
    ];
    let player_perm: u8 = if abilities.operator { 2 } else { 1 };
    let command_perm: u8 = if abilities.operator { 1 } else { 0 };
    w.lei64(runtime_id);
    w.u8(player_perm);
    w.u8(command_perm);
    w.u8(1); // layer count
    let mut set_abilities: u32 = (1 << ABILITY_FLY_SPEED) | (1 << ABILITY_WALK_SPEED);
    let mut values: u32 = 0;
    for (ability, value) in bool_abilities {
        set_abilities |= 1 << ability;
        if value {
            values |= 1 << ability;
        }
    }
    w.le16(1); // base layer id
    w.le32(set_abilities);
    w.le32(values);
    w.lef32(abilities.fly_speed);
    w.lef32(abilities.walk_speed);
}

/// `PlayerState` wrapper kept for existing callers: derives
/// `PlayerAbilities` through the velors-core `GameMode`
/// owner (see `player_state_abilities`) and delegates to
/// the single encoder above.
pub fn update_abilities_packet(player: &PlayerState) -> Vec<u8> {
    update_abilities_packet_with(
        player.runtime_id, &player_state_abilities(player))
}

/// The one `PlayerState` -> `PlayerAbilities` derivation,
/// shared by UpdateAbilities and AddPlayer's embedded
/// AbilityData (see `write_ability_data`). Mode identity,
/// raw-id normalization and the vanilla ability matrix come
/// from the velors-core owner
/// (`GameMode::bedrock_abilities_from_raw_id`: clamp, then
/// layer — the same normalization `Player::abilities`
/// applies, so spectator flight is forced on and a corrupt
/// persisted id encodes as its clamped mode, never an
/// interact-only legacy set); no raw gamemode id is
/// compared here. Only the constant bits and speeds the
/// owner does not carry are layered on, as in
/// `player::Player::abilities`.
fn player_state_abilities(
    player: &PlayerState,
) -> crate::player::PlayerAbilities {
    use velors_core::game_mode::GameMode;
    let (mode, bedrock) = GameMode::bedrock_abilities_from_raw_id(
        player.gamemode, player.flying, player.op);
    crate::player::PlayerAbilities {
        mode,
        build: bedrock.build,
        mine: bedrock.mine,
        doors: bedrock.doors,
        containers: bedrock.containers,
        attack_players: bedrock.attack_players,
        attack_mobs: bedrock.attack_mobs,
        operator: bedrock.operator,
        teleport: bedrock.teleport,
        invulnerable: bedrock.invulnerable,
        flying: bedrock.flying,
        allow_flight: bedrock.allow_flight,
        infinite_resources: bedrock.infinite_resources,
        lightning: false,
        muted: false,
        world_builder: false,
        no_clip: bedrock.no_clip,
        privileged_builder: false,
        fly_speed: FLIGHT_SPEED_MULTIPLIER,
        walk_speed: MOVEMENT_ATTRIBUTE,
    }
}

/// Entity metadata entries (incl. count) for a player. full=true is the
/// PocketMine syncNetworkData set used for the local player.
pub fn entity_metadata_bytes(player: &PlayerState, full: bool) -> Vec<u8> {
    // FLAGS: CAN_SHOW_NAMETAG=14, BREATHING=35, HAS_COLLISION=48,
    // AFFECTED_BY_GRAVITY=49; SNEAKING=1, SPRINTING=3, CAN_FLY=21,
    // INVISIBLE=5: Velors effect_sync dirty-sync over the player's
    // active effects (invisibility effect), or spectator below.
    let mut flags: i64 = (1 << 14) | (1 << 15) | (1 << 35) | (1i64 << 48) | (1i64 << 49); // 15=ALWAYS_SHOW_NAME
    if velors_world::effect_sync::bedrock_presence(
        player.effects.keys().map(String::as_str), false).invisible
    {
        flags |= 1 << 5;
    }
    if player.sneaking {
        flags |= 1 << 1;
    }
    if player.sprinting {
        flags |= 1 << 3;
    }
    // Mode gates from the velors-core owner, not raw ids:
    // `rules().can_fly` is creative/spectator; spectator is
    // invisible and collision-free. Strict `from_id` keeps
    // an out-of-range persisted id flag-free, exactly as
    // the old `gamemode == 1 || == 3` / `== 3` checks did.
    let mode_rules = velors_core::game_mode::GameMode::from_id(
        player.gamemode,
    )
    .map(|mode| mode.rules());
    if mode_rules.is_some_and(|rules| rules.can_fly) {
        flags |= 1 << 21;
    }
    if mode_rules.is_some_and(|rules| rules.invisible) {
        flags |= 1 << 5;
        flags &= !(1i64 << 48); // spectator: no collision
    }
    // 072-animations pose flags (PMMP numbering).
    if player.on_fire { flags |= 1 << 0; }
    if player.riding { flags |= 1 << 2; }
    if velors_world::living_use_flags::bedrock_using_item(player.use_flags)
        || player.blocking { flags |= 1 << 4; }
    if player.gliding { flags |= 1i64 << 32; }
    if player.swimming { flags |= 1i64 << 57; }
    // Extended word (key 92, bit flag-64): blocking 72,
    // sleeping 76, crawling 114.
    let mut flags_ext: i64 = 0;
    if player.blocking { flags_ext |= 1 << (72 - 64); }
    if player.sleeping { flags_ext |= 1 << (76 - 64); }
    if player.crawling { flags_ext |= 1i64 << (114 - 64); }
    // Single writer, count computed up front (base 5:
    // flags, flags_ext, using, AIR, MAX_AIR; +1 bed entry
    // when sleeping with a bed; +11 in the full form).
    // The old form built an entries Vec plus one heap
    // Vec per encoded value (16-17 allocations for the
    // full form) only to copy them into the final buffer;
    // this is the movement SetActorData resend path, so
    // it now allocates once. Byte order/values unchanged.
    let bed = if player.sleeping {
        player.bed_position
    } else {
        None
    };
    let count = 5 + bed.is_some() as u64
        + if full { 11 } else { 0 };
    let mut w = Writer::with_capacity(
        96 + if full { player.username.len() } else { 0 });
    w.varuint(count);
    w.varuint(0); w.varuint(7); w.varint(flags);
    w.varuint(92); w.varuint(7); w.varint(flags_ext);
    w.varuint(25); w.varuint(0);
    w.u8((velors_world::living_use_flags::bedrock_using_item(
              player.use_flags)
          || player.blocking) as u8);
    if let Some(bed) = bed {
        w.varuint(28); w.varuint(6);
        w.block_pos(bed.0, bed.1, bed.2);
    }
    // AIR / MAX_AIR (keys 7/42, type 1 short) from the
    // player's mirrored `air_metadata` pair on the model's
    // 300-tick scale -- not the old 400/400 hardcode, which
    // pinned the bubble bar full. Sent in BOTH forms, not
    // only `full`: the movement SetActorData (full=false)
    // is the packet re-sent on pose/air changes, so key 7
    // there is what actually drains/refills the bubbles
    // between full syncs, and AddPlayer shows a late
    // joiner the real supply. Defensive clamp mirrors
    // `player::air_metadata_ticks`: air in [-20, max]
    // (negative drown cadence preserved), max in [1, 300]
    // so a corrupt/restored pair cannot reach the wire raw.
    let max_air = player.air_metadata.1
        .clamp(1, PLAYER_AIR_METADATA_MAX);
    let air = player.air_metadata.0.clamp(-20, max_air);
    w.varuint(META_KEY_AIR); w.varuint(1); w.lei16(air);
    w.varuint(META_KEY_MAX_AIR); w.varuint(1);
    w.lei16(max_air);
    if full {
        w.varuint(81); w.varuint(0); w.u8(1);
        // ALWAYS_SHOW_NAMETAG above; HEIGHT, WIDTH, SCALE:
        w.varuint(54); w.varuint(3);
        w.lef32(player.dimensions.1 as f32);
        w.varuint(53); w.varuint(3);
        w.lef32(player.dimensions.0 as f32);
        w.varuint(38); w.varuint(3);
        w.lef32((player.dimensions.1 / 1.8) as f32);
        w.varuint(META_KEY_LEAD_HOLDER_EID);
        w.varuint(META_TYPE_LONG); w.varint(-1);
        w.varuint(META_KEY_OWNER_EID);
        w.varuint(META_TYPE_LONG); w.varint(-1);
        w.varuint(META_KEY_TARGET_EID);
        w.varuint(META_TYPE_LONG); w.varint(0);
        w.varuint(4); w.varuint(4);
        w.string(&player.username); // NAMETAG
        w.varuint(84); w.varuint(4); w.string("");
        // SCORE_TAG above; COLOR, PLAYER_FLAGS:
        // AIR/MAX_AIR (7/42) are written above for both
        // forms from `player.air_metadata` (300 scale).
        w.varuint(3); w.varuint(0); w.u8(0);
        w.varuint(26); w.varuint(0); w.u8(0);
    }
    w.finish()
}

pub fn set_actor_data_packet(player: &PlayerState) -> Vec<u8> {
    let mut w = pkt(PK_SET_ACTOR_DATA);
    w.varuint(player.runtime_id as u64);
    w.bytes(&entity_metadata_bytes(player, true));
    w.varuint(0);
    w.varuint(0); // synced int/float props
    w.varuint(0); // tick
    w.finish()
}

/// CompletedUsingItem (0x8E): ends the local eat/drink/use
/// animation. lei16 item network id + lei32 use method.
pub fn completed_using_item_packet(
    item_network_id: i16, use_method: i32) -> Vec<u8>
{
    let mut w = pkt(PK_COMPLETED_USING_ITEM);
    w.lei16(item_network_id);
    w.lei32(use_method);
    w.finish()
}

pub fn set_actor_data_movement_packet(player: &PlayerState) -> Vec<u8> {
    let mut w = pkt(PK_SET_ACTOR_DATA);
    w.varuint(player.runtime_id as u64);
    w.bytes(&entity_metadata_bytes(player, false));
    w.varuint(0);
    w.varuint(0);
    w.varuint(0);
    w.finish()
}

// ---------------------------------------------------------------------------
// Villager skins (072-villager-skins, worker P): exclusive biome +
// profession clothing, trade-tier badge, baby / zombie villager.
//
// Bedrock client rendering is data-driven from actor metadata
// (PocketMine-MP EntityMetadataProperties / VillagerV2, protocol
// 766 / 1.21.50 values):
//   VARIANT       key 2   int  profession 0..=14 (clothing overlay)
//   MARK_VARIANT  key 43  int  biome type 0..=6 (base clothing/skin)
//   TRADE_TIER    key 101 int  0 novice ..= 4 master (badge)
//   MAX_TRADE_TIER key 102 int 4
//   TRADE_XP      key 103 int  accumulated trade experience
//   SKIN_ID       key 104 int  base skin 0..=5 (zombie: 0..=6)
//   FLAGS         key 0   long BABY = bit 11, CONVERTING = bit 12
// Before this section only VARIANT was sent (entities.rs
// mob_metadata_bytes), so every villager rendered plains clothing
// with no level badge regardless of village biome or trade level.
// These helpers are the single encoder; entities.rs only has to
// call apply_villager_skin_entries (see PARALLEL_NOTES 072).
// ---------------------------------------------------------------------------

pub const META_KEY_FLAGS: u64 = 0;
pub const META_KEY_VARIANT: u64 = 2;
/// Actor-eid metadata keys (PocketMine EntityMetadataProperties,
/// p766; same numbering as animations::meta_key). All three are
/// type-7 long entries and are easy to rotate by accident — the
/// guardian beam bug was exactly that: entities::mob_metadata_bytes
/// wrote the guardian/shulker target under 37, the leash holder
/// under 5, and a constant -1 under 6, so the client read the
/// beam target as the lead holder, the leasher as the owner, and
/// TARGET_EID as permanently cleared (no beam ever drawn).
/// Canonical mapping, do not renumber:
///   OWNER_EID       key 5   tamed/projectile owner, -1 = none
///   TARGET_EID      key 6   guardian/elder/shulker beam target,
///                           -1 = none (player form sends 0)
///   LEAD_HOLDER_EID key 37  leash holder, -1 = none
/// Mob code must go through `apply_actor_eid_entries` (below)
/// instead of open-coding these numbers, so the three keys can
/// only ever move together.
pub const META_KEY_OWNER_EID: u64 = 5;
pub const META_KEY_TARGET_EID: u64 = 6;
pub const META_KEY_LEAD_HOLDER_EID: u64 = 37;
pub const META_KEY_MARK_VARIANT: u64 = 43;
pub const META_KEY_TRADE_TIER: u64 = 101;
pub const META_KEY_MAX_TRADE_TIER: u64 = 102;
pub const META_KEY_TRADE_XP: u64 = 103;
pub const META_KEY_SKIN_ID: u64 = 104;
/// Metadata value type for int entries (zigzag varint).
pub const META_TYPE_INT: u64 = 2;
/// Metadata value type for long entries (flags).
pub const META_TYPE_LONG: u64 = 7;
pub const META_FLAG_BABY: u32 = 11;
pub const META_FLAG_CONVERTING: u32 = 12;
pub const VILLAGER_MAX_TRADE_TIER: i32 = 4;

/// Villager biome clothing type. Discriminants are the exact
/// Bedrock MARK_VARIANT values (PocketMine VillagerV2:
/// plains, desert, jungle, savanna, snow, swamp, taiga) — do not
/// reorder. Note this is NOT village-generation order and NOT
/// alphabetical: jungle=2 and snow=4/swamp=5 are the easy traps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum VillagerBiome {
    #[default]
    Plains = 0,
    Desert = 1,
    Jungle = 2,
    Savanna = 3,
    Snow = 4,
    Swamp = 5,
    Taiga = 6,
}

impl VillagerBiome {
    pub const ALL: [VillagerBiome; 7] = [
        VillagerBiome::Plains, VillagerBiome::Desert,
        VillagerBiome::Jungle, VillagerBiome::Savanna,
        VillagerBiome::Snow, VillagerBiome::Swamp,
        VillagerBiome::Taiga,
    ];

    pub fn mark_variant(self) -> i32 {
        self as i32
    }

    pub fn name(self) -> &'static str {
        match self {
            VillagerBiome::Plains => "plains",
            VillagerBiome::Desert => "desert",
            VillagerBiome::Jungle => "jungle",
            VillagerBiome::Savanna => "savanna",
            VillagerBiome::Snow => "snow",
            VillagerBiome::Swamp => "swamp",
            VillagerBiome::Taiga => "taiga",
        }
    }

    pub fn from_mark_variant(v: i32) -> VillagerBiome {
        VillagerBiome::ALL.get(v.clamp(0, 6) as usize)
            .copied().unwrap_or_default()
    }

    /// Village-type / biome-variant strings as produced by
    /// structures.rs (`plains|desert|savanna|taiga|snowy`) plus
    /// the swamp/jungle types villages never generate in but
    /// breeding / curing / summoning can produce. Unknown names
    /// fall back to plains, the Bedrock default.
    pub fn from_name(name: &str) -> VillagerBiome {
        let short = name.rsplit(':').next().unwrap_or(name);
        match short {
            "desert" | "desert_hills" | "badlands"
            | "eroded_badlands" | "wooded_badlands"
            | "badlands_plateau" => VillagerBiome::Desert,
            "jungle" | "jungle_hills" | "sparse_jungle"
            | "bamboo_jungle" | "bamboo_jungle_hills" => {
                VillagerBiome::Jungle
            }
            "savanna" | "savanna_plateau" | "windswept_savanna"
            | "shattered_savanna" => VillagerBiome::Savanna,
            // structures.rs village type is "snowy"; Bedrock
            // biome type name is "snow".
            "snow" | "snowy" | "snowy_plains" | "ice_plains"
            | "ice_spikes" | "snowy_mountains" | "snowy_beach"
            | "cold_beach" | "snowy_slopes" | "frozen_peaks"
            | "jagged_peaks" | "grove" => VillagerBiome::Snow,
            "swamp" | "mangrove_swamp" | "swampland" => {
                VillagerBiome::Swamp
            }
            "taiga" | "taiga_hills" | "snowy_taiga"
            | "cold_taiga" | "snowy_taiga_hills"
            | "old_growth_pine_taiga" | "old_growth_spruce_taiga"
            | "mega_taiga" => VillagerBiome::Taiga,
            _ => VillagerBiome::Plains,
        }
    }

    /// Bedrock biome id (worldgen::BIOME_* / commands::BIOME_NAMES
    /// numbering) -> villager clothing type, for villagers born /
    /// cured / summoned outside a generated village. Biomes with
    /// no exclusive villager type (forest, ocean, nether, end,
    /// mushroom, cherry, pale garden, ...) use plains, matching
    /// the Bedrock default when no biome type is assigned.
    pub fn from_biome_id(id: i32) -> VillagerBiome {
        match id {
            2 | 17 | 37 | 38 | 39 | 165 => VillagerBiome::Desert,
            21 | 22 | 23 | 48 | 49 => VillagerBiome::Jungle,
            35 | 36 | 163 => VillagerBiome::Savanna,
            // 185 meadow is plains-clothed in vanilla (default
            // arm), despite the altitude.
            12 | 13 | 26 | 140 | 183 | 184 => VillagerBiome::Snow,
            6 | 191 => VillagerBiome::Swamp,
            5 | 19 | 30 | 31 | 32 | 160 => VillagerBiome::Taiga,
            _ => VillagerBiome::Plains,
        }
    }
}

/// Bedrock VARIANT value for a profession id, or None for ids the
/// villager clothing table does not know (e.g. wandering_trader,
/// which has its own actor/texture and must not get a villager
/// profession overlay). Must stay in sync with
/// entities::PROFESSIONS `bedrock_variant` (same 15 values).
pub fn villager_profession_variant(profession: &str) -> Option<i32> {
    let short = profession.rsplit(':').next().unwrap_or(profession);
    Some(match short {
        "none" | "unemployed" => 0,
        "farmer" => 1,
        "fisherman" => 2,
        "shepherd" => 3,
        "fletcher" => 4,
        "librarian" => 5,
        "cartographer" => 6,
        "cleric" => 7,
        "armorer" => 8,
        "weaponsmith" => 9,
        "toolsmith" => 10,
        "butcher" => 11,
        "leatherworker" => 12,
        "mason" => 13,
        "nitwit" => 14,
        _ => return None,
    })
}

/// Deterministic individual base-skin roll (SKIN_ID): stable for a
/// given per-villager seed (entities VillagerState::trade_seed),
/// so the same villager keeps its face across relogs/restarts
/// once the seed is persisted, while a village still shows the
/// vanilla mix instead of six identical clones. Villagers roll
/// 0..=5, zombie villagers 0..=6 (PocketMine SKIN_COUNT 6 / 7).
pub fn villager_skin_id_for_seed(seed: u64, zombie: bool) -> i32 {
    let mut h = seed ^ 0x9E37_79B9_7F4A_7C15;
    h ^= h >> 33;
    h = h.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    h ^= h >> 33;
    (h % if zombie { 7 } else { 6 }) as i32
}

/// Everything the client needs to render one villager /
/// zombie-villager skin. Plain data: entities.rs fills it from
/// Mob + VillagerState, packets.rs owns the wire encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VillagerSkin {
    /// Profession clothing (VARIANT 0..=14).
    pub profession_variant: i32,
    /// Biome clothing (MARK_VARIANT 0..=6).
    pub biome: VillagerBiome,
    /// Trade level 1 novice ..= 5 master (entities level);
    /// encoded on the wire as tier = level - 1.
    pub trade_level: u8,
    /// Accumulated trade XP (TRADE_XP).
    pub trade_xp: i32,
    /// Individual base skin (SKIN_ID), clamped on encode.
    pub skin_id: i32,
    /// Baby: FLAGS bit 11 (scale itself rides SCALE/bbox, which
    /// entities already sends from Mob::scale = 0.5).
    pub baby: bool,
    /// Zombie villager: same profession/biome clothing on the
    /// zombie actor; widens the SKIN_ID clamp to 0..=6.
    pub zombie: bool,
    /// Currently converting (curing zombie villager / zombifying):
    /// FLAGS bit 12, the client shake/flash driver.
    pub converting: bool,
}

impl Default for VillagerSkin {
    fn default() -> Self {
        VillagerSkin {
            profession_variant: 0,
            biome: VillagerBiome::Plains,
            trade_level: 1,
            trade_xp: 0,
            skin_id: 0,
            baby: false,
            zombie: false,
            converting: false,
        }
    }
}

impl VillagerSkin {
    pub fn new(profession: &str, biome: VillagerBiome) -> VillagerSkin {
        VillagerSkin {
            profession_variant: villager_profession_variant(profession)
                .unwrap_or(0),
            biome,
            ..Default::default()
        }
    }

    /// Wire trade tier (badge): 0 novice ..= 4 master. Babies,
    /// unemployed and nitwits still report tier 0; the client
    /// only draws a badge for employed professions, so sending
    /// the tier unconditionally is safe and keeps level-ups a
    /// pure metadata resend.
    pub fn trade_tier(&self) -> i32 {
        (self.trade_level.clamp(1, 5) as i32 - 1)
            .clamp(0, VILLAGER_MAX_TRADE_TIER)
    }

    pub fn clamped_skin_id(&self) -> i32 {
        self.skin_id.clamp(0, if self.zombie { 6 } else { 5 })
    }

    /// FLAGS long with BABY/CONVERTING applied over the caller's
    /// base flags (collision, gravity, nametag, ...). Never
    /// build villager flags from zero: SetActorData replaces the
    /// whole FLAGS value client-side.
    pub fn flags(&self, base_flags: i64) -> i64 {
        let mut flags = base_flags;
        if self.baby {
            flags |= 1i64 << META_FLAG_BABY;
        } else {
            flags &= !(1i64 << META_FLAG_BABY);
        }
        if self.converting {
            flags |= 1i64 << META_FLAG_CONVERTING;
        } else {
            flags &= !(1i64 << META_FLAG_CONVERTING);
        }
        flags
    }
}

/// Metadata entries (key, type, encoded value) — the exact tuple
/// shape entities::mob_metadata_bytes builds — for the villager
/// skin keys only. FLAGS is deliberately not included: the baby /
/// converting bits belong in the caller's existing FLAGS entry
/// (see VillagerSkin::flags), and a second key-0 entry would be
/// ambiguous on the wire.
pub fn villager_skin_metadata_entries(
    skin: &VillagerSkin,
) -> Vec<(u64, u64, Vec<u8>)> {
    let int_entry = |key: u64, v: i32| {
        let mut w = Writer::new();
        w.varint(v as i64);
        (key, META_TYPE_INT, w.finish())
    };
    vec![
        int_entry(META_KEY_VARIANT,
                  skin.profession_variant.clamp(0, 14)),
        int_entry(META_KEY_MARK_VARIANT, skin.biome.mark_variant()),
        int_entry(META_KEY_TRADE_TIER, skin.trade_tier()),
        int_entry(META_KEY_MAX_TRADE_TIER, VILLAGER_MAX_TRADE_TIER),
        int_entry(META_KEY_TRADE_XP, skin.trade_xp.max(0)),
        int_entry(META_KEY_SKIN_ID, skin.clamped_skin_id()),
    ]
}

/// Merge the villager skin entries into an existing metadata
/// entry list, replacing any stale entries for the same keys
/// (entities.rs already pushes VARIANT today; without dedup the
/// client would see key 2 twice). This is the one-line hook for
/// mob_metadata_bytes.
pub fn apply_villager_skin_entries(
    entries: &mut Vec<(u64, u64, Vec<u8>)>,
    skin: &VillagerSkin,
) {
    let fresh = villager_skin_metadata_entries(skin);
    entries.retain(|(key, _, _)| {
        !fresh.iter().any(|(fresh_key, _, _)| fresh_key == key)
    });
    entries.extend(fresh);
}

/// The three actor-eid metadata entries (owner / target /
/// lead holder), in key order, as (key, type, encoded value)
/// tuples — the exact shape entities::mob_metadata_bytes builds.
/// `-1` means "none" for each (the mob convention; the player
/// full form historically sends TARGET_EID 0, left untouched).
pub fn actor_eid_metadata_entries(
    owner_eid: i64,
    target_eid: i64,
    lead_holder_eid: i64,
) -> Vec<(u64, u64, Vec<u8>)> {
    let long_entry = |key: u64, v: i64| {
        let mut w = Writer::new();
        w.varint(v);
        (key, META_TYPE_LONG, w.finish())
    };
    vec![
        long_entry(META_KEY_OWNER_EID, owner_eid),
        long_entry(META_KEY_TARGET_EID, target_eid),
        long_entry(META_KEY_LEAD_HOLDER_EID, lead_holder_eid),
    ]
}

/// Merge the actor-eid entries into an existing metadata entry
/// list, replacing any stale entries for keys 5/6/37 (never
/// duplicating a key). This is the one-line hook for
/// entities::mob_metadata_bytes and the guardian target fix:
/// replace its three open-coded `enc(37, target)` /
/// `enc(5, lead_holder)` / `enc(6, -1)` calls with
/// `apply_actor_eid_entries(&mut entries,
///     e.owner.unwrap_or(-1), target_eid,
///     e.leashed_by.unwrap_or(-1))`
/// where `target_eid` keeps its current guardian/elder/shulker
/// gating. That also starts syncing the real owner (key 5
/// previously carried the leash holder; `Mob::owner` was never
/// sent). Until entities.rs adopts this, the beam target still
/// rides the wrong key — this helper alone changes no mob wire
/// bytes, it only makes the fix a single reviewed call.
pub fn apply_actor_eid_entries(
    entries: &mut Vec<(u64, u64, Vec<u8>)>,
    owner_eid: i64,
    target_eid: i64,
    lead_holder_eid: i64,
) {
    let fresh = actor_eid_metadata_entries(
        owner_eid, target_eid, lead_holder_eid);
    entries.retain(|(key, _, _)| {
        !fresh.iter().any(|(fresh_key, _, _)| fresh_key == key)
    });
    entries.extend(fresh);
}

/// Count-prefixed metadata bytes for AddActor / SetActorData:
/// FLAGS (base + baby/converting) followed by the skin entries.
pub fn villager_metadata_bytes(
    skin: &VillagerSkin,
    base_flags: i64,
) -> Vec<u8> {
    let mut entries: Vec<(u64, u64, Vec<u8>)> = Vec::new();
    let mut w = Writer::new();
    w.varint(skin.flags(base_flags));
    entries.push((META_KEY_FLAGS, META_TYPE_LONG, w.finish()));
    entries.extend(villager_skin_metadata_entries(skin));
    let mut w = Writer::new();
    w.varuint(entries.len() as u64);
    for (key, typ, value) in entries {
        w.varuint(key);
        w.varuint(typ);
        w.bytes(&value);
    }
    w.finish()
}

/// SetActorData (0x27) resending only the villager skin state —
/// profession claimed/lost, biome assigned at spawn, trade
/// level-up badge, baby growth, cure conversion. `base_flags`
/// must be the mob's current full FLAGS value (see
/// VillagerSkin::flags).
pub fn set_actor_data_villager_packet(
    runtime_id: i64,
    skin: &VillagerSkin,
    base_flags: i64,
) -> Vec<u8> {
    let mut w = pkt(PK_SET_ACTOR_DATA);
    w.varuint(runtime_id as u64);
    w.bytes(&villager_metadata_bytes(skin, base_flags));
    w.varuint(0);
    w.varuint(0); // synced int/float props
    w.varuint(0); // tick
    w.finish()
}

// ---------------------------------------------------------------------------
// Builders: skin / player list
// ---------------------------------------------------------------------------

fn skin_image(w: &mut Writer, width: i32, height: i32, data: &[u8]) {
    w.lei32(width);
    w.lei32(height);
    write_byte_string(w, data);
}

/// Decode a login-JWT document claim (resource patch / geometry /
/// engine version / animation data) to the raw bytes SerializedSkin
/// carries. Real clients base64-encode these; a value that already
/// looks like a raw document is passed through untouched.
/// Wire bounds for relayed login-skin material. The skin image
/// itself is already size-checked, but the documents,
/// animations and persona strings around it were relayed
/// unbounded: one login could inflate every PlayerList /
/// PlayerSkin broadcast to all players without limit (the
/// exact burst class the HeavyGate exists to pace). Over-cap
/// material is dropped / replaced by the built-in fallback,
/// never truncated mid-document (a cut JSON geometry is a
/// broken skin, an absent one is a default model).
const MAX_SKIN_DOCUMENT_BYTES: usize = 512 * 1024;
const MAX_SKIN_ANIMATIONS: usize = 16;
const MAX_SKIN_ANIMATION_BYTES: usize = 256 * 1024;
const MAX_SKIN_ID_BYTES: usize = 256;

/// True when a base64 claim could decode to at most
/// `max_bytes` — checked BEFORE decoding, so an oversized
/// claim never allocates its decoded form.
fn b64_within(s: &str, max_bytes: usize) -> bool {
    s.len() <= ((max_bytes + 2) / 3) * 4 + 4
}

fn skin_document(raw: &str) -> Vec<u8> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || !b64_within(trimmed, MAX_SKIN_DOCUMENT_BYTES)
    {
        return Vec::new();
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        if trimmed.len() > MAX_SKIN_DOCUMENT_BYTES {
            return Vec::new();
        }
        return trimmed.as_bytes().to_vec();
    }
    let decoded = base64_decode(trimmed);
    if decoded.len() > MAX_SKIN_DOCUMENT_BYTES {
        return Vec::new();
    }
    if decoded.is_empty() {
        // Not base64 either (e.g. a bare version string): send as-is
        // rather than dropping the field.
        return trimmed.as_bytes().to_vec();
    }
    decoded
}

/// Procedural Steve texture (64x64 classic layout, opaque): the
/// fallback when the login skin is missing/invalid. The old fallback
/// was an all-zero (fully transparent) 64x64 image, which renders as
/// invisible/black instead of a default player. Painted in the
/// standard 64x64 UV layout (head/hat/torso/arms/legs, overlays left
/// transparent) with Steve's colours: brown hair, teal shirt, blue
/// trousers, grey shoes. Not a Mojang texture copy.
pub fn default_steve_skin_data() -> Vec<u8> {
    type Rgba = [u8; 4];
    const SKIN: Rgba = [198, 145, 102, 255];
    const SKIN_DARK: Rgba = [170, 120, 82, 255];
    const HAIR: Rgba = [46, 31, 16, 255];
    const SHIRT: Rgba = [0, 168, 168, 255];
    const SHIRT_DARK: Rgba = [0, 140, 140, 255];
    const PANTS: Rgba = [62, 62, 176, 255];
    const SHOES: Rgba = [104, 104, 104, 255];
    const WHITE: Rgba = [255, 255, 255, 255];
    const IRIS: Rgba = [82, 61, 137, 255];
    const MOUTH: Rgba = [128, 84, 62, 255];
    let mut data = vec![0u8; 64 * 64 * 4];
    let rect = |data: &mut Vec<u8>, x: usize, y: usize, w: usize, h: usize, c: Rgba| {
        for yy in y..y + h {
            for xx in x..x + w {
                let i = (yy * 64 + xx) * 4;
                data[i..i + 4].copy_from_slice(&c);
            }
        }
    };
    // Head (base 0,0; 8x8x8): top/bottom/right/front/left/back.
    rect(&mut data, 8, 0, 8, 8, HAIR); // top
    rect(&mut data, 16, 0, 8, 8, SKIN_DARK); // bottom
    for fx in [0usize, 8, 16, 24] {
        rect(&mut data, fx, 8, 8, 8, SKIN);
        rect(&mut data, fx, 8, 8, 2, HAIR); // hairline
    }
    rect(&mut data, 24, 10, 8, 4, HAIR); // hair down the back
    rect(&mut data, 0, 10, 2, 3, HAIR);
    rect(&mut data, 22, 10, 2, 3, HAIR);
    // Face on the front (8,8): brows, eyes, nose, mouth.
    rect(&mut data, 9, 11, 2, 1, HAIR);
    rect(&mut data, 13, 11, 2, 1, HAIR);
    rect(&mut data, 9, 12, 1, 1, WHITE);
    rect(&mut data, 10, 12, 1, 1, IRIS);
    rect(&mut data, 13, 12, 1, 1, IRIS);
    rect(&mut data, 14, 12, 1, 1, WHITE);
    rect(&mut data, 11, 13, 2, 1, SKIN_DARK); // nose
    rect(&mut data, 10, 14, 4, 1, MOUTH);
    // Hat overlay (base 32,0): hair cap only, face stays clear.
    rect(&mut data, 40, 0, 8, 8, HAIR);
    for fx in [32usize, 40, 48, 56] {
        rect(&mut data, fx, 8, 8, 2, HAIR);
    }
    rect(&mut data, 56, 10, 8, 4, HAIR);
    // Torso (base 16,16; 8 wide, 4 deep, 12 tall): teal shirt.
    rect(&mut data, 20, 16, 8, 4, SHIRT_DARK); // top
    rect(&mut data, 28, 16, 8, 4, PANTS); // bottom
    rect(&mut data, 16, 20, 4, 12, SHIRT_DARK); // right
    rect(&mut data, 20, 20, 8, 12, SHIRT); // front
    rect(&mut data, 28, 20, 4, 12, SHIRT_DARK); // left
    rect(&mut data, 32, 20, 8, 12, SHIRT); // back
    // Limbs (4x4x12) at their 64x64 bases: right leg (0,16),
    // right arm (40,16), left leg (16,48), left arm (32,48).
    let limb = |data: &mut Vec<u8>, bx: usize, by: usize, upper: Rgba, lower: Rgba, split: usize| {
        let r = |data: &mut Vec<u8>, x: usize, y: usize, w: usize, h: usize, c: Rgba| {
            for yy in y..y + h {
                for xx in x..x + w {
                    let i = (yy * 64 + xx) * 4;
                    data[i..i + 4].copy_from_slice(&c);
                }
            }
        };
        r(data, bx + 4, by, 4, 4, upper); // top
        r(data, bx + 8, by, 4, 4, lower); // bottom
        for fx in [bx, bx + 4, bx + 8, bx + 12] {
            r(data, fx, by + 4, 4, split, upper);
            r(data, fx, by + 4 + split, 4, 12 - split, lower);
        }
    };
    limb(&mut data, 0, 16, PANTS, SHOES, 9); // right leg
    limb(&mut data, 16, 48, PANTS, SHOES, 9); // left leg
    limb(&mut data, 40, 16, SHIRT, SKIN, 4); // right arm (sleeve)
    limb(&mut data, 32, 48, SHIRT, SKIN, 4); // left arm (sleeve)
    data
}

/// Accepted skin image sizes (PocketMine Skin::ACCEPTED_SKIN_SIZES
/// plus the 128x64 persona variant clients also send).
const SKIN_SIZES: [(i32, i32); 4] = [(64, 64), (64, 32), (128, 128), (128, 64)];

/// True when the login claims carry a skin texture the client can
/// actually render: a known size whose pixels are not all
/// transparent. Anything else must fall back to Steve instead of
/// relaying garbage the client silently replaces with a default.
pub fn skin_is_usable(skin: &SkinClaims) -> bool {
    if !b64_within(&skin.skin_data_b64, 128 * 128 * 4) {
        return false;
    }
    let data = base64_decode(&skin.skin_data_b64);
    SKIN_SIZES.iter().any(|(w, h)| data.len() == (w * h * 4) as usize)
        && data.chunks_exact(4).any(|px| px[3] != 0)
}

/// One-line skin diagnostic for the login log (server.rs hook):
/// makes the next phone test show exactly what the client sent.
pub fn skin_summary(skin: &SkinClaims) -> String {
    // Bounded like `skin_is_usable`/`skin_bytes`: a diagnostic
    // log line must not allocate the decoded form of an
    // over-cap hostile claim just to print its length.
    let data_len = if b64_within(&skin.skin_data_b64, 128 * 128 * 4) {
        base64_decode(&skin.skin_data_b64).len()
    } else {
        0
    };
    let cape_len = if b64_within(&skin.cape_data_b64, 128 * 64 * 4) {
        base64_decode(&skin.cape_data_b64).len()
    } else {
        0
    };
    let patch = skin_document(&skin.skin_resource_patch);
    format!(
        "skin id={:?} usable={} data={}B {}x{} cape={}B {}x{} patch={}B geom={}B \
         premium={} persona={} pieces={} anims={} arm={:?}",
        skin.skin_id,
        skin_is_usable(skin),
        data_len,
        skin.skin_image_width,
        skin.skin_image_height,
        cape_len,
        skin.cape_image_width,
        skin.cape_image_height,
        patch.len(),
        skin_document(&skin.skin_geometry_data).len(),
        skin.premium_skin,
        skin.persona_skin,
        skin.persona_pieces.len(),
        skin.animations.len(),
        skin.arm_size,
    )
}

/// FullID for SerializedSkin. PocketMine SkinData generates a random
/// UUID here ("this has to be unique or the client will do stupid
/// things"); the very old Python server sent SkinId. Sending "" (the
/// previous velors behaviour) lets the client cache/reject the entry
/// as an already-seen empty skin. Deterministic per skin content:
/// same skin -> same FullID (cache hit on resend), changed skin ->
/// new FullID (client reloads).
///
/// The hash must cover EVERY relayed field, not just
/// id/pixels/patch: a geometry-only, cape-only, animation,
/// arm-size or persona-piece change with the same pixels
/// previously kept the old FullID, so a client that had
/// cached that FullID could keep rendering the old model/
/// cape and never reload. Parts are length-prefixed so
/// field boundaries cannot collide (id "ab" + pixels "c"
/// vs id "a" + pixels "bc").
fn skin_full_id(parts: &[&[u8]]) -> String {
    let mut material = Vec::new();
    for part in parts {
        material.extend_from_slice(
            &(part.len() as u64).to_le_bytes());
        material.extend_from_slice(part);
    }
    let digest = sha1(&material);
    let hex: String = digest.iter().map(|b| format!("{:02x}", b)).collect();
    uuid_to_string(&uuid5_oid(&format!("velors-skin:{}", hex)))
}

/// SerializedSkin encoding from login claims, field order matching
/// gophertunnel v1.43 protocol.Skin.Marshal (protocol 766) and
/// PocketMine ClientDataToSkinDataHelper::fromClientData (which
/// base64-decodes the JWT documents; PlayFabId blanked, FullID a
/// fresh unique UUID, isVerified/PrimaryUser/Override true).
///
/// Missing/invalid login skin -> Steve fallback (valid 64x64
/// texture, geometry.humanoid.custom, wide arms, no
/// cape/persona/premium flags), never a transparent blank.
pub fn skin_bytes(skin: &SkinClaims) -> Vec<u8> {
    let usable = skin_is_usable(skin);
    let (skin_id, skin_w, skin_h, skin_data);
    let mut cape_data = Vec::new();
    let (mut cape_w, mut cape_h) = (0, 0);
    let mut cape_id = String::new();
    let mut cape_on_classic = false;
    let resource_patch;
    let mut geometry_data = Vec::new();
    let mut engine_version = b"1.21.50".to_vec();
    let mut animation_data = Vec::new();
    let arm_size;
    let skin_color;
    let (premium, persona);
    if usable {
        let data = base64_decode(&skin.skin_data_b64);
        // Dimensions missing/wrong but pixels present: infer the
        // known skin size instead of blanking the whole texture.
        let (w, h) = if SKIN_SIZES.contains(&(skin.skin_image_width, skin.skin_image_height))
            && data.len() == (skin.skin_image_width * skin.skin_image_height * 4) as usize
        {
            (skin.skin_image_width, skin.skin_image_height)
        } else {
            *SKIN_SIZES
                .iter()
                .find(|(w, h)| data.len() == (w * h * 4) as usize)
                .unwrap_or(&(64, 64))
        };
        skin_id = if skin.skin_id.is_empty()
            || skin.skin_id.len() > MAX_SKIN_ID_BYTES
        {
            "Standard_Custom".to_string()
        } else {
            skin.skin_id.clone()
        };
        skin_w = w;
        skin_h = h;
        skin_data = data;
        arm_size = if skin.arm_size == "slim" { "slim" } else { "wide" };
        // Cape only when the image is a real cape size; a CapeId
        // without valid pixels makes the client hunt for a cape it
        // cannot render, so drop both together.
        let cape = if b64_within(&skin.cape_data_b64, 128 * 64 * 4) {
            base64_decode(&skin.cape_data_b64)
        } else {
            Vec::new()
        };
        if skin.cape_id.len() <= MAX_SKIN_ID_BYTES
            && [(64, 32), (128, 64)].contains(&(skin.cape_image_width, skin.cape_image_height))
            && cape.len() == (skin.cape_image_width * skin.cape_image_height * 4) as usize
            && cape.chunks_exact(4).any(|px| px[3] != 0)
        {
            cape_w = skin.cape_image_width;
            cape_h = skin.cape_image_height;
            cape_data = cape;
            cape_id = skin.cape_id.clone();
            cape_on_classic = skin.cape_on_classic_skin;
        }
        // Resource patch must be raw JSON naming the default
        // geometry; without a usable one the client cannot build
        // the model at all. A replaced patch also drops the custom
        // geometry data, which would no longer match the named
        // built-in humanoid geometry.
        let patch = skin_document(&skin.skin_resource_patch);
        let patch_ok = patch.starts_with(b"{")
            && patch.windows(9).any(|win| win == b"\"default\"");
        // A patch naming a non-built-in geometry (persona /
        // marketplace model) is only renderable together with
        // its geometry data. If that data is missing, invalid
        // or over the relay cap, relaying the patch alone
        // leaves the client with a model it cannot build --
        // it falls back to a default/Steve look or no model
        // at all, even though the client's own texture was
        // fine. Repair to the built-in humanoid geometry
        // (keeping the client's pixels) in that case.
        let geom = skin_document(&skin.skin_geometry_data);
        let geom_ok = geom.starts_with(b"{");
        let patch_builtin = patch
            .windows(b"geometry.humanoid.custom".len())
            .any(|win| win == b"geometry.humanoid.custom");
        if patch_ok && (patch_builtin || geom_ok) {
            resource_patch = patch;
            if geom_ok {
                geometry_data = geom;
            }
        } else {
            let geometry = if arm_size == "slim" {
                "geometry.humanoid.customSlim"
            } else {
                "geometry.humanoid.custom"
            };
            resource_patch =
                format!("{{\"geometry\":{{\"default\":\"{}\"}}}}", geometry).into_bytes();
        }
        let version = skin_document(&skin.skin_geometry_data_engine_version);
        if !version.is_empty() {
            engine_version = version;
        }
        let anim_doc = skin_document(&skin.skin_animation_data);
        if anim_doc.starts_with(b"{") || anim_doc.starts_with(b"[") {
            animation_data = anim_doc;
        }
        skin_color = if skin.skin_color.is_empty()
            || skin.skin_color.len() > 64
        {
            "#0".to_string()
        } else {
            skin.skin_color.clone()
        };
        premium = skin.premium_skin;
        persona = skin.persona_skin;
    } else {
        // Steve/default fallback: a complete, valid classic skin.
        skin_id = "Standard_Custom".to_string();
        skin_w = 64;
        skin_h = 64;
        skin_data = default_steve_skin_data();
        arm_size = "wide";
        resource_patch =
            br#"{"geometry":{"default":"geometry.humanoid.custom"}}"#.to_vec();
        skin_color = "#b37b62".to_string();
        premium = false;
        persona = false;
    }
    let animations: Vec<(i32, i32, Vec<u8>, &SkinAnimationClaim)> = if usable {
        // Bounded relay: at most MAX_SKIN_ANIMATIONS frames and
        // MAX_SKIN_ANIMATION_BYTES of pixels total, each frame
        // at most 128x128. Excess frames are dropped in order.
        let mut out = Vec::new();
        let mut total_bytes = 0usize;
        for anim in &skin.animations {
            if out.len() >= MAX_SKIN_ANIMATIONS {
                break;
            }
            if !(1..=3).contains(&anim.animation_type)
                || !anim.frames.is_finite()
                || anim.frames <= 0.0
                || !(1..=128).contains(&anim.image_width)
                || !(1..=128).contains(&anim.image_height)
                || !b64_within(&anim.image_b64, 128 * 128 * 4)
            {
                continue;
            }
            let data = base64_decode(&anim.image_b64);
            // Animation types 1..=3 (face/body32/body128) and a
            // positive finite frame count, as login validation
            // in gophertunnel requires.
            if data.len() as i64
                != anim.image_width as i64 * anim.image_height as i64 * 4
                || total_bytes + data.len() > MAX_SKIN_ANIMATION_BYTES
            {
                continue;
            }
            total_bytes += data.len();
            out.push((anim.image_width, anim.image_height, data, anim));
        }
        out
    } else {
        Vec::new()
    };
    // Persona pieces/tints only make sense on a usable persona
    // skin; the Steve fallback carries none. Tint colours are
    // always exactly four on the wire (pad with "#0").
    // Resolved before writing: FullID (mid-packet) hashes
    // them too (see `skin_full_id`).
    let pieces: Vec<&PersonaPieceClaim> = if usable {
        skin.persona_pieces
            .iter()
            .filter(|piece| {
                piece.piece_id.len() <= MAX_SKIN_ID_BYTES
                    && piece.piece_type.len() <= MAX_SKIN_ID_BYTES
                    && piece.pack_id.len() <= MAX_SKIN_ID_BYTES
                    && piece.product_id.len() <= MAX_SKIN_ID_BYTES
            })
            .take(64)
            .collect()
    } else {
        Vec::new()
    };
    let tints: Vec<&PersonaPieceTintClaim> = if usable {
        skin.piece_tint_colors
            .iter()
            .filter(|tint| {
                tint.piece_type.len() <= MAX_SKIN_ID_BYTES
                    && tint.colors.iter().all(|c| c.len() <= 64)
            })
            .take(64)
            .collect()
    } else {
        Vec::new()
    };
    // FullID over all relayed material (see `skin_full_id`):
    // scalars as fixed-width LE, strings/documents/pixels
    // as-is, each part length-prefixed by the helper.
    let full_id = {
        let mut parts: Vec<Vec<u8>> = vec![
            skin_id.clone().into_bytes(),
            resource_patch.clone(),
            skin_w.to_le_bytes().to_vec(),
            skin_h.to_le_bytes().to_vec(),
            skin_data.clone(),
            cape_w.to_le_bytes().to_vec(),
            cape_h.to_le_bytes().to_vec(),
            cape_data.clone(),
            geometry_data.clone(),
            engine_version.clone(),
            animation_data.clone(),
            cape_id.clone().into_bytes(),
            arm_size.as_bytes().to_vec(),
            skin_color.clone().into_bytes(),
            vec![premium as u8, persona as u8,
                 cape_on_classic as u8],
        ];
        for (anim_w, anim_h, data, anim) in &animations {
            parts.push(anim_w.to_le_bytes().to_vec());
            parts.push(anim_h.to_le_bytes().to_vec());
            parts.push(data.clone());
            parts.push(anim.animation_type.to_le_bytes().to_vec());
            parts.push(anim.frames.to_bits().to_le_bytes().to_vec());
            parts.push(anim.expression_type.clamp(0, 1)
                .to_le_bytes().to_vec());
        }
        for piece in &pieces {
            parts.push(piece.piece_id.clone().into_bytes());
            parts.push(piece.piece_type.clone().into_bytes());
            parts.push(piece.pack_id.clone().into_bytes());
            parts.push(vec![piece.is_default as u8]);
            parts.push(piece.product_id.clone().into_bytes());
        }
        for tint in &tints {
            parts.push(tint.piece_type.clone().into_bytes());
            for i in 0..4 {
                parts.push(tint.colors.get(i)
                    .map(|s| s.as_str()).unwrap_or("#0")
                    .as_bytes().to_vec());
            }
        }
        let refs: Vec<&[u8]> =
            parts.iter().map(|p| p.as_slice()).collect();
        skin_full_id(&refs)
    };
    let mut w = Writer::new();
    w.string(&skin_id);
    // PocketMine blanks PlayFabId when relaying a login skin;
    // echoing the client's value back can make the client treat
    // the entry as a marketplace skin it must re-fetch. FullID is
    // the opposite: it must be present and unique (skin_full_id).
    w.string("");
    write_byte_string(&mut w, &resource_patch);
    skin_image(&mut w, skin_w, skin_h, &skin_data);
    w.lei32(animations.len() as i32);
    for (anim_w, anim_h, data, anim) in &animations {
        skin_image(&mut w, *anim_w, *anim_h, data);
        w.lei32(anim.animation_type);
        w.lef32(anim.frames);
        w.lei32(anim.expression_type.clamp(0, 1));
    }
    skin_image(&mut w, cape_w, cape_h, &cape_data);
    write_byte_string(&mut w, &geometry_data);
    write_byte_string(&mut w, &engine_version);
    write_byte_string(&mut w, &animation_data);
    w.string(&cape_id);
    w.string(&full_id);
    w.string(arm_size);
    w.string(&skin_color);
    w.lei32(pieces.len() as i32);
    for piece in &pieces {
        w.string(&piece.piece_id);
        w.string(&piece.piece_type);
        w.string(&piece.pack_id);
        w.bool(piece.is_default);
        w.string(&piece.product_id);
    }
    w.lei32(tints.len() as i32);
    for tint in &tints {
        w.string(&tint.piece_type);
        w.lei32(4);
        for i in 0..4 {
            w.string(tint.colors.get(i).map(|s| s.as_str()).unwrap_or("#0"));
        }
    }
    w.bool(premium);
    w.bool(persona);
    w.bool(cape_on_classic);
    w.bool(true); // PrimaryUser (PocketMine relays login skins as such)
    // OverrideAppearance: true only for a relayed login skin
    // (the client's own). With false the client rejects the
    // PlayerList skin and keeps its locally equipped one
    // (gophertunnel protocol.Skin), which is exactly the
    // "skin appears after pause" symptom; some clients also
    // send OverrideSkin=false in login claims. The Steve
    // fallback is the opposite case: it is a server-made
    // skin, and overriding with it replaces the skin the
    // player actually equipped on their client whenever the
    // login claim was missing/unusable. Fallback therefore
    // does not override -- the local player keeps their own
    // skin, and other clients still get a valid Steve entry
    // to render for that player.
    w.bool(usable);
    w.finish()
}

/// PlayerList TYPE_ADD with the player's (relayed or Steve
/// fallback) skin. TIMING (server.rs hook, 072-skin): the local
/// player's own entry must reach the client BEFORE PLAYER_SPAWN —
/// PocketMine syncPlayerList runs in PreSpawnPacketHandler and the
/// old Python server put player_list_packet in send_pre_spawn,
/// which is when EXBY's skin loaded. Sending the first own entry
/// ~9s after spawn (staggered heavy step 2) leaves the already
/// created local player on the default skin; a late ADD does not
/// re-skin it. Keep the other heavy packets staggered, but put
/// this one back in the pre-spawn burst (it is ~19KB, far smaller
/// than AvailableCommands/CraftingData), and use
/// player_skin_packet for any post-spawn refresh.
pub fn player_list_packet(player: &PlayerState) -> Vec<u8> {
    let mut w = pkt(PK_PLAYER_LIST);
    w.u8(0); // TYPE_ADD
    w.varuint(1);
    w.uuid(&player.uuid);
    w.varint(player.runtime_id);
    w.string(&player.username);
    w.string("");
    w.string(""); // xbox id, platform chat id
    w.lei32(player.build_platform);
    w.bytes(&skin_bytes(&player.skin));
    w.bool(false);
    w.bool(false);
    w.bool(false); // teacher/host/sub-client
    // Skin.Trusted trailer (gophertunnel packet.PlayerList writes it
    // after all entries). PocketMine hardcodes true for relayed
    // login skins; false makes clients fall back to a default skin
    // for custom/imported skins.
    w.bool(true);
    w.finish()
}

/// PlayerSkin (0x5D): the skin *update* packet (PocketMine
/// Human::setSkin broadcast; gophertunnel packet.PlayerSkin).
/// Unlike a late PlayerList ADD, this re-skins a player who is
/// already in the player list, including the local player.
/// Server.rs hooks: send to self right after PLAYER_SPAWN /
/// SetLocalPlayerAsInitialized and after dimension change/respawn
/// (in place of, or in addition to, the PlayerList resend), and
/// broadcast to other players when a skin changes. The entry must
/// already be in the recipient's player list.
/// This carries the same skin payload as PlayerList TYPE_ADD
/// (~19KB at 64x64, ~68KB at 128x128) and id 93 IS gated:
/// `heavy_packet_kind` classifies it `HeavyPacket::PlayerSkin`
/// and server.rs HeavyGate spaces it like any other heavy,
/// with NO pre-spawn exemption (post-spawn refresh only).
/// Callers must still route it through the session outbound
/// queue — never a direct socket send — or the gate is bypassed.
pub fn player_skin_packet(player: &PlayerState) -> Vec<u8> {
    let mut w = pkt(PK_PLAYER_SKIN);
    w.uuid(&player.uuid);
    w.bytes(&skin_bytes(&player.skin));
    w.string(""); // new skin name (unused)
    w.string(""); // old skin name (unused)
    w.bool(true); // Skin.Trusted trailer
    w.finish()
}

pub fn player_list_remove_packet(uuid: &[u8; 16]) -> Vec<u8> {
    let mut w = pkt(PK_PLAYER_LIST);
    w.u8(1); // TYPE_REMOVE
    w.varuint(1);
    w.uuid(uuid);
    w.finish()
}

// ---------------------------------------------------------------------------
// Builders: inventory
// ---------------------------------------------------------------------------

pub const CONTAINER_ARMOR: u8 = 6;
pub const CONTAINER_COMBINED: u8 = 12;
pub const CONTAINER_CRAFTING_INPUT: u8 = 13;
pub const CONTAINER_HOTBAR: u8 = 28;
pub const CONTAINER_INVENTORY: u8 = 29;
pub const CONTAINER_OFFHAND: u8 = 34;
pub const CONTAINER_CURSOR: u8 = 59;
pub const CONTAINER_CREATED_OUTPUT: u8 = 60;
pub const WINDOW_TYPE_INVENTORY: i32 = -1;
pub const WINDOW_ID_UI: u64 = 124;

pub fn container_name(container_id: u8) -> &'static str {
    match container_id {
        0 => "anvil_input", 1 => "anvil_material", 2 => "anvil_result_preview",
        3 => "smithing_input", 4 => "smithing_material",
        5 => "smithing_result_preview", 6 => "armor", 7 => "level_entity",
        8 => "beacon_payment", 9 => "brewing_input", 10 => "brewing_result",
        11 => "brewing_fuel", 12 => "combined_hotbar_inventory",
        13 => "crafting_input", 14 => "crafting_output_preview",
        15 => "recipe_construction", 16 => "recipe_nature", 17 => "recipe_items",
        18 => "recipe_search", 19 => "recipe_search_bar", 20 => "recipe_equipment",
        21 => "recipe_book", 22 => "enchanting_input", 23 => "enchanting_material",
        24 => "furnace_fuel", 25 => "furnace_ingredient", 26 => "furnace_result",
        27 => "horse_equip", 28 => "hotbar", 29 => "inventory",
        30 => "shulker_box", 31 => "trade_ingredient1", 32 => "trade_ingredient2",
        33 => "trade_result_preview", 34 => "offhand",
        35 => "compound_creator_input", 36 => "compound_creator_output_preview",
        37 => "element_constructor_output_preview", 38 => "material_reducer_input",
        39 => "material_reducer_output", 40 => "lab_table_input", 41 => "loom_input",
        42 => "loom_dye", 43 => "loom_material", 44 => "loom_result_preview",
        45 => "blast_furnace_ingredient", 46 => "smoker_ingredient",
        47 => "trade2_ingredient1", 48 => "trade2_ingredient2",
        49 => "trade2_result_preview", 50 => "grindstone_input",
        51 => "grindstone_additional", 52 => "grindstone_result_preview",
        53 => "stonecutter_input", 54 => "stonecutter_result_preview",
        55 => "cartography_input", 56 => "cartography_additional",
        57 => "cartography_result_preview", 58 => "barrel", 59 => "cursor",
        60 => "created_output", 61 => "smithing_template", 62 => "crafter",
        63 => "dynamic", 64 => "recipe_food", 65 => "recipe_blocks",
        66 => "recipe_furnace_items",
        _ => "container",
    }
}

pub fn is_recipe_grid_container(container_id: u8) -> bool {
    matches!(container_id, 15 | 16 | 17 | 18 | 19 | 20 | 21 | 64 | 65 | 66)
}

pub fn full_container_name(container_id: u8) -> [u8; 2] {
    [container_id, 0] // no dynamic id
}

/// FullContainerName with an optional dynamic container id
/// (gophertunnel protocol/container.go: container id byte +
/// optional LE u32 dynamic id; present only for id 63).
pub fn full_container_name_dynamic(container_id: u8,
                                   dynamic_id: Option<u32>)
    -> Vec<u8>
{
    let mut out = vec![container_id];
    match dynamic_id {
        Some(id) => {
            out.push(1);
            out.extend_from_slice(&id.to_le_bytes());
        }
        None => out.push(0),
    }
    out
}

/// InventoryContent (0x31) full form: dynamic id + StorageItem.
/// StorageItem identifies the dynamic container item type (chest
/// vs barrel vs ...); empty for non-dynamic containers.
pub fn inventory_content_packet_storage(
    window_id: u64,
    stacks: &[Option<ItemStack>],
    container_id: u8,
    dynamic_id: Option<u32>,
    storage_item: Option<&ItemStack>,
) -> Vec<u8> {
    let mut w = pkt(PK_INVENTORY_CONTENT);
    w.varuint(wire_u32(window_id)); // Varuint32
    w.varuint(stacks.len() as u64);
    for stack in stacks {
        write_item_wrapper(&mut w, stack.as_ref());
    }
    w.bytes(&full_container_name_dynamic(container_id, dynamic_id));
    write_item_wrapper(&mut w, storage_item);
    w.finish()
}

/// stacks: window 0 = main inventory, 120 = armor, 119 = offhand.
pub fn inventory_content_packet(
    window_id: u64,
    stacks: &[Option<ItemStack>],
    container_id: u8,
) -> Vec<u8> {
    inventory_content_packet_storage(
        window_id, stacks, container_id, None, None)
}

/// InventorySlot (0x32) full form: dynamic id + StorageItem.
pub fn inventory_slot_packet_storage(
    window_id: u64,
    slot: u64,
    stack: Option<&ItemStack>,
    container_id: u8,
    dynamic_id: Option<u32>,
    storage_item: Option<&ItemStack>,
) -> Vec<u8> {
    let mut w = pkt(PK_INVENTORY_SLOT);
    w.varuint(wire_u32(window_id)); // Varuint32
    w.varuint(wire_u32(slot)); // Varuint32
    w.bytes(&full_container_name_dynamic(container_id, dynamic_id));
    write_item_wrapper(&mut w, storage_item);
    write_item_wrapper(&mut w, stack);
    w.finish()
}

pub fn inventory_slot_packet(
    window_id: u64,
    slot: u64,
    stack: Option<&ItemStack>,
    container_id: u8,
) -> Vec<u8> {
    inventory_slot_packet_storage(
        window_id, slot, stack, container_id, None, None)
}

/// StorageItem stack for a dynamic container kind (None = the
/// container is not dynamic / has a named sub-container).
pub fn storage_item_for(kind: crate::containers::ContainerKind)
    -> Option<ItemStack>
{
    kind.storage_item_name()
        .map(|name| ItemStack::with_id(name, 1, 0, 0))
}

/// One InventoryContent packet per named sub-container of `kind`
/// (containers::ContainerKind::sub_containers), slicing `view`
/// (the container's full slot view; 54 for a double chest, whose
/// dynamic container carries all 54 in one packet). This replaces
/// the old single packet that named every station slot after the
/// first sub-container (furnace fuel/result rendered empty).
pub fn container_sync_packets(
    window_id: u64,
    kind: crate::containers::ContainerKind,
    view: &[Option<ItemStack>],
    dynamic_id: Option<u32>,
) -> Vec<Vec<u8>> {
    let storage = storage_item_for(kind);
    kind.sub_containers().iter().map(|&(container_id, first, len)| {
        // Double chest: the dynamic view is 54, not the 27 of one
        // half — send the whole view when it is larger.
        let len = if container_id == 63 && view.len() > len {
            view.len() - first.min(view.len())
        } else {
            len
        };
        let mut stacks: Vec<Option<ItemStack>> = view.iter()
            .skip(first).take(len).cloned().collect();
        stacks.resize(len, None);
        inventory_content_packet_storage(
            window_id, &stacks, container_id,
            if container_id == 63 { dynamic_id } else { None },
            if container_id == 63 { storage.as_ref() } else { None })
    }).collect()
}

/// Player inventory sync with correct FullContainerName ids
/// (combined 12 / armor 6 / offhand 34; the old sync sent
/// anvil_input 0 for everything).
pub fn player_inventory_packets(
    inventory: &[Option<ItemStack>],
    armor: &[Option<ItemStack>],
    offhand: &[Option<ItemStack>],
) -> Vec<Vec<u8>> {
    vec![
        inventory_content_packet(0, inventory, CONTAINER_COMBINED),
        inventory_content_packet(120, armor, CONTAINER_ARMOR),
        inventory_content_packet(119, offhand, CONTAINER_OFFHAND),
    ]
}

pub fn player_hotbar_packet(player: &PlayerState) -> Vec<u8> {
    player_hotbar_raw(player.selected_slot as u64)
}
pub fn player_hotbar_raw(selected_slot: u64) -> Vec<u8> {
    let mut w = pkt(PK_PLAYER_HOTBAR);
    w.varuint(wire_u32(selected_slot)); // Varuint32
    w.u8(0); // window id
    w.bool(true); // select hotbar slot
    w.finish()
}

/// ContainerOpen for an ENTITY container (player inventory,
/// horse, chest minecart/boat, trade): position is (0,0,0) and
/// the last field is the entity's unique id.
pub fn container_open_packet(window_id: u8, window_type: i32, runtime_id: i64) -> Vec<u8> {
    container_open_at_packet(window_id, window_type, (0, 0, 0), runtime_id)
}

/// ContainerOpen (0x2E) raw form: window id byte, window type
/// byte, UBlockPos, varint64 target actor id
/// (gophertunnel container_open.go).
///
/// WARNING (0.7.1 chest root cause): for a BLOCK container the
/// target actor id must be -1 (PocketMine
/// `ContainerOpenPacket::blockInv`, actorUniqueId default -1).
/// Sending the clicking player's runtime id makes the real
/// client treat it as that entity's container and silently
/// ignore the block position — the chest never opens on the
/// phone, while a protocol-level test client that only reads
/// the position field still passes. Use
/// `container_open_block_packet` for every block container;
/// reserve a real id for entity containers only.
// ContainerType byte (gophertunnel v1.43.0 p766
// `protocol/container.go`): Inventory -1 (255 on the
// wire), then Container 0 ..= Crafter 36. Truncating
// an out-of-range i32 wrapped 256 -> 0 (chest) and
// -2 -> 254 (phantom); map anything outside
// -1..=36 to Inventory instead of emitting either.
fn wire_container_type(window_type: i32) -> u8 {
    if window_type == WINDOW_TYPE_INVENTORY
        || (0..=WINDOW_TYPE_CRAFTER as i32).contains(&window_type)
    {
        window_type as u8
    } else {
        WINDOW_TYPE_INVENTORY as u8
    }
}

pub fn container_open_at_packet(
    window_id: u8,
    window_type: i32,
    pos: BlockPos,
    runtime_id: i64,
) -> Vec<u8> {
    let mut w = pkt(PK_CONTAINER_OPEN);
    w.u8(window_id);
    w.u8(wire_container_type(window_type));
    w.block_pos(pos.0, pos.1, pos.2); // UBlockPos
    w.varint(runtime_id);
    w.finish()
}

/// ContainerOpen for a BLOCK container (chest, furnace, ...):
/// real block position + target actor id -1. The position must
/// point to a block entity that actually has a container
/// client-side (send block_actor_data_packet first, and make
/// sure the chunk carried / was followed by its BE data) or
/// the client silently ignores the packet.
pub fn container_open_block_packet(
    window_id: u8,
    window_type: i32,
    pos: BlockPos,
) -> Vec<u8> {
    container_open_at_packet(window_id, window_type, pos, -1)
}

/// BlockEvent (0x1A): UBlockPos + varint event type + varint data
/// (gophertunnel block_event.go). Type 1 = change chest state,
/// data 1 = lid open / 0 = lid closed.
pub fn block_event_packet(pos: BlockPos, event_type: i64,
                          event_data: i64) -> Vec<u8>
{
    let mut w = pkt(PK_BLOCK_EVENT);
    w.block_pos(pos.0, pos.1, pos.2);
    w.varint(wire_i32(event_type)); // Varint32
    w.varint(wire_i32(event_data)); // Varint32
    w.finish()
}
pub fn chest_lid_event_packet(pos: BlockPos, open: bool) -> Vec<u8> {
    block_event_packet(pos, 1, open as i64)
}

/// ContainerSetData (0x33): window id byte + varint key + varint
/// value (furnace/brewing/beacon progress properties).
pub fn container_set_data_packet(window_id: u8, key: i64, value: i64)
    -> Vec<u8>
{
    let mut w = pkt(PK_CONTAINER_SET_DATA);
    w.u8(window_id);
    w.varint(wire_i32(key)); // Varint32
    w.varint(wire_i32(value)); // Varint32
    w.finish()
}

/// Progress-bar ContainerSetData set for an open furnace/brewing/
/// beacon window. Keys per gophertunnel container_set_data.go:
/// furnace tick-count 0, lit-time 1, lit-duration 2, fuel-aux 4;
/// brewing brew-time 0, fuel-amount 1, fuel-total 2. Beacon uses
/// keys 0..=2 for levels/primary/secondary in PocketMine.
pub fn container_data_packets(
    window_id: u8,
    entity: &crate::containers::BlockEntity,
) -> Vec<Vec<u8>> {
    use crate::containers::ContainerKind::*;
    let pairs: Vec<(i64, i64)> = match entity.kind {
        Furnace | BlastFurnace | Smoker => vec![
            (0, entity.cook_progress as i64),
            (1, entity.burn_ticks_left as i64),
            (2, entity.burn_ticks_total as i64),
            (4, 0),
        ],
        BrewingStand => vec![
            (0, entity.brew_ticks_left as i64),
            (1, entity.brew_fuel as i64),
            (2, 20),
        ],
        Beacon => vec![
            (0, entity.beacon_levels as i64),
            (1, entity.beacon_primary as i64),
            (2, entity.beacon_secondary as i64),
        ],
        _ => Vec::new(),
    };
    pairs.into_iter()
        .map(|(k, v)| container_set_data_packet(window_id, k, v))
        .collect()
}


// ---------------------------------------------------------------------------
// BlockActorData (0x38) + block-entity NBT (0.7.0)
//
// Wire format verified against gophertunnel v1.43.0 (protocol 766)
// in tools/gopath:
//   packet/block_actor_data.go  UBlockPos + NBT(NetworkLittleEndian)
//   nbt/encoding.go             network NBT: int32/int64 are zigzag
//                               varints, string/tag-name lengths are
//                               varuints, short is fixed LE i16,
//                               list length is a zigzag-varint int32
//   packet/container_open.go    "The position must point to a block
//                               entity that actually has a container.
//                               If that is not the case, the window
//                               will not be opened and the packet
//                               will be ignored."
// This was the root cause of "chests don't open": no BE data ever
// reached the client (no chunk BE tail, no placement/open send).
//
// NBT field names follow PocketMine-MP tile save data (the Bedrock
// reference velors already mirrors): id/x/y/z/isMovable/CustomName,
// Items list of {Slot byte, Name string, Count byte, Damage short},
// pairx/pairz/pairlead, BurnTime/CookTime shorts, BrewTime short,
// FuelAmount byte, beacon primary/secondary/Levels ints, lectern
// book/page/totalPages, jukebox RecordItem, shulker facing byte,
// sign FrontText/BackText compounds, bed color byte, banner
// Base/Patterns, campfire Item1..4/ItemTime1..4, crafter
// disabled_slots int. Ender chest / beacon / enchanting / lectern /
// jukebox carry no Items list in vanilla (per-player contents,
// payment slot, book/record compounds instead).
// ---------------------------------------------------------------------------

/// One item compound body (no tag/name header): the PocketMine
/// Item::nbtSerialize shape used inside BE Items lists.
fn nbt_item_body(w: &mut BedrockNetworkWriter, slot: Option<usize>,
                 stack: &crate::containers::Stack) {
    if let Some(slot) = slot {
        w.byte("Slot", slot as i8);
    }
    // This send does not funnel through `write_stack`, so
    // consult the Geyser hook directly: a registry-unknown
    // Java spelling writes its crosswalk-agreed Bedrock
    // Name+Damage instead of a name the client cannot
    // resolve. Registered names and no-hook sends are
    // byte-identical to before (unknown names stay
    // verbatim: an NBT name string cannot desync the
    // packet, and slot selection stays Velors's).
    let remapped = match registry()
        .item_by_name.get(&stack.name).copied()
    {
        Some(id) if id != 0 => None,
        _ => remap_unknown_item(&stack.name, stack.meta),
    };
    let (name, meta) = match &remapped {
        Some((name, meta)) => (name.as_str(), *meta),
        None => (stack.name.as_str(), stack.meta),
    };
    w.string("Name", name);
    w.byte("Count", stack.count.clamp(0, 127) as i8);
    w.short("Damage", meta.min(i16::MAX as u32) as i16);
    w.end();
}
fn nbt_items_list(w: &mut BedrockNetworkWriter,
                  slots: &[Option<crate::containers::Stack>]) {
    // Slot-list selection is Velors's (`item_nbt::encode_slot_list`
    // + `is_present_stack`, `ContainerHelper.saveAllItems`): only
    // present stacks are written, empty/air stacks are absent
    // slots, and a slot past the signed-byte `Slot` range is
    // omitted, never wrapped onto another slot. The payload stays
    // Bedrock (`Name`/`Count`/`Damage` in `nbt_item_body`); Java
    // component NBT is not shipped to a Bedrock client. A negative
    // Bedrock count has no Velors stack and is absent, as the old
    // local filter had it.
    fn present<'a>(
        stack: &'a crate::containers::Stack,
    ) -> Option<&'a crate::containers::Stack> {
        let count = u32::try_from(stack.count).ok()?;
        velors_items::item_nbt::is_present_stack(&stack.name, count)
            .then_some(stack)
    }
    let entries = velors_items::item_nbt::encode_slot_list(
        slots,
        present,
        |stack, slot| (slot, stack),
    );
    w.list_start("Items", 10, entries.len());
    for (slot, stack) in entries {
        nbt_item_body(w, Some(slot as usize), stack);
    }
}
fn facing_byte(facing: (i32, i32, i32)) -> i8 {
    match facing {
        (0, -1, 0) => 0, // down
        (0, 1, 0) => 1,  // up
        (0, 0, -1) => 2, // north
        (0, 0, 1) => 3,  // south
        (-1, 0, 0) => 4, // west
        (1, 0, 0) => 5,  // east
        _ => 1,
    }
}

/// Network-NBT compound bytes for a block entity (root compound,
/// empty root name). None for kinds with no Bedrock block entity
/// (anvil/grindstone/loom/... — nothing to send).
pub fn block_entity_nbt_bytes(
    entity: &crate::containers::BlockEntity,
) -> Option<Vec<u8>> {
    use crate::containers::ContainerKind::*;
    let id = entity.kind.block_entity_id()?;
    let mut w = BedrockNetworkWriter::with_capacity(256);
    w.root_compound("");
    w.string("id", id);
    w.int("x", entity.pos.x);
    w.int("y", entity.pos.y);
    w.int("z", entity.pos.z);
    w.byte("isMovable", entity.is_movable as i8);
    if let Some(name) = &entity.custom_name {
        w.string("CustomName", name);
    }
    match entity.kind {
        Chest | TrappedChest => {
            if let Some(partner) = entity.paired_with {
                w.int("pairx", partner.x);
                w.int("pairz", partner.z);
                let lead = (entity.pos.x, entity.pos.z)
                    <= (partner.x, partner.z);
                w.byte("pairlead", lead as i8);
            }
            nbt_items_list(&mut w, &entity.slots);
        }
        Barrel | Hopper | Dispenser | Dropper | Crafter
        | ChiseledBookshelf => {
            nbt_items_list(&mut w, &entity.slots);
            if entity.kind == Crafter {
                w.int("disabled_slots", entity.disabled_slots as i32);
                w.byte("triggered", 0);
                w.int("crafting_ticks_remaining", 0);
            }
            if entity.kind == ChiseledBookshelf {
                w.int("LastInteractedSlot", -1);
            }
        }
        Furnace | BlastFurnace | Smoker => {
            nbt_items_list(&mut w, &entity.slots);
            w.short("BurnTime",
                entity.burn_ticks_left.min(i16::MAX as u32) as i16);
            w.short("CookTime",
                entity.cook_progress.min(i16::MAX as u32) as i16);
            w.short("CookTimeTotal",
                entity.cook_total.min(i16::MAX as u32) as i16);
        }
        BrewingStand => {
            nbt_items_list(&mut w, &entity.slots);
            w.short("BrewTime",
                entity.brew_ticks_left.min(i16::MAX as u32) as i16);
            w.byte("FuelAmount", entity.brew_fuel as i8);
            w.byte("FuelTotal", 20);
        }
        ShulkerBox => {
            nbt_items_list(&mut w, &entity.slots);
            w.byte("facing", facing_byte(entity.facing));
        }
        Beacon => {
            w.int("primary", entity.beacon_primary);
            w.int("secondary", entity.beacon_secondary);
            w.int("Levels", entity.beacon_levels as i32);
        }
        Lectern => {
            if let Some(book) = entity.slots.first()
                .and_then(|s| s.as_ref()).filter(|s| !s.is_empty()) {
                w.compound_start("book");
                nbt_item_body(&mut w, None, book);
            }
            w.int("page", entity.page as i32);
            w.int("totalPages", (entity.page + 1) as i32);
        }
        Jukebox => {
            if let Some(record) = entity.slots.first()
                .and_then(|s| s.as_ref()).filter(|s| !s.is_empty()) {
                w.compound_start("RecordItem");
                nbt_item_body(&mut w, None, record);
            }
        }
        DecoratedPot => {
            if let Some(item) = entity.slots.first()
                .and_then(|s| s.as_ref()).filter(|s| !s.is_empty()) {
                w.compound_start("item");
                nbt_item_body(&mut w, None, item);
            }
            w.list_start("sherds", 8, 0);
        }
        Campfire => {
            for i in 0..4 {
                if let Some(item) = entity.slots.get(i)
                    .and_then(|s| s.as_ref())
                    .filter(|s| !s.is_empty()) {
                    w.compound_start(&format!("Item{}", i + 1));
                    nbt_item_body(&mut w, None, item);
                    // Per-slot campfire timer (plan-2015): each
                    // of the 4 slots cooks on its own clock in
                    // `campfire_timers`; `cook_progress` is the
                    // furnace-family field and is never advanced
                    // for a campfire, so reading it sent the same
                    // (stale/zero) ItemTime for every slot.
                    w.int(&format!("ItemTime{}", i + 1),
                        entity.campfire_timers[i]
                            .min(i32::MAX as u32) as i32);
                }
            }
        }
        Sign => {
            for (key, lines) in [
                ("FrontText", &entity.sign_lines),
                ("BackText", &entity.sign_back_lines),
            ] {
                w.compound_start(key);
                w.string("Text", &lines.join("\n"));
                // Dye colour/glow stamped by the server
                // SignEdit arm (stored dye-id + 1, 0 = undyed
                // black, glow bit above that range);
                // velors-core color is the single owner.
                w.int("SignTextColor",
                    velors_core::color::sign_text_argb(entity.color));
                w.byte("IgnoreLighting",
                    velors_core::color::sign_text_glows(
                        entity.color) as i8);
                w.byte("PersistFormatting", 1);
                w.byte("HideGlowOutline", 0);
                w.end();
            }
            w.byte("IsWaxed",
                velors_core::color::sign_is_waxed(
                    entity.color) as i8);
        }
        Bed => {
            w.byte("color", entity.color as i8);
        }
        Banner => {
            w.int("Base", entity.color as i32);
            // Wire rows from the velors-items banner_layer
            // owner (short pattern code + inverted colour id,
            // unrepresentable entries dropped), same conversion
            // as the item Patterns path; stored entries written
            // verbatim were long ids in the opposite colour.
            let patterns = velors_items::banner_layer::
                bedrock_wire_pattern_entries(&entity.patterns);
            w.list_start("Patterns", 10, patterns.len());
            for (pattern, color) in &patterns {
                w.string("Pattern", pattern);
                w.int("Color", *color as i32);
                w.end();
            }
        }
        // EnderChest (per-player contents), EnchantingTable:
        // BE existence is all the client needs to open the window.
        _ => {}
    }
    w.end();
    Some(w.into_bytes())
}

/// BlockActorData (0x38) from raw NBT bytes: UBlockPos + NBT.
pub fn block_actor_data_packet_raw(pos: BlockPos, nbt: &[u8])
    -> Vec<u8>
{
    let mut w = pkt(PK_BLOCK_ACTOR_DATA);
    w.block_pos(pos.0, pos.1, pos.2); // UBlockPos
    w.bytes(nbt);
    w.finish()
}

/// BlockActorData (0x38) for a container block entity. None when
/// the kind has no Bedrock block entity. Send on placement, right
/// before ContainerOpen, and on content/lid change for viewers.
pub fn block_actor_data_packet(
    entity: &crate::containers::BlockEntity,
) -> Option<Vec<u8>> {
    let nbt = block_entity_nbt_bytes(entity)?;
    Some(block_actor_data_packet_raw(
        (entity.pos.x, entity.pos.y, entity.pos.z), &nbt))
}

/// Chunk-payload block-entity tail: concatenated network-NBT
/// compounds, appended after the border-blocks byte in the
/// LevelChunk raw payload (subchunks, biomes, border blocks, then
/// tile entities — gophertunnel level_chunk.go RawPayload note).
/// Kinds without a BE are skipped.
pub fn chunk_block_entity_tail(
    entities: &[&crate::containers::BlockEntity],
) -> Vec<u8> {
    let mut out = Vec::new();
    for entity in entities {
        if let Some(nbt) = block_entity_nbt_bytes(entity) {
            out.extend_from_slice(&nbt);
        }
    }
    out
}

/// The full, correctly ordered packet sequence to open a BLOCK
/// container on the real client, as ONE batch:
///   1. BlockActorData for the clicked half (+ partner half of a
///      double chest) — the BE must exist client-side first;
///   2. ContainerOpen with the real position and actor id -1
///      (see container_open_block_packet);
///   3. InventoryContent per sub-container (dynamic id +
///      StorageItem for the chest family, 54 slots for a double
///      chest view).
/// Send the returned Vec with a single send_batch so nothing
/// (player-inventory sync, mob equipment, a staggered join
/// packet) can interleave between open and content. Player
/// inventory sync, if wanted, goes in a separate batch AFTER
/// this one. `view` is the full slot view (double chest = 54);
/// `dynamic_id` is required iff kind.is_dynamic_container()
/// (use containers::dynamic_container_id(pos)).
pub fn container_open_block_sequence(
    entity: &crate::containers::BlockEntity,
    partner: Option<&crate::containers::BlockEntity>,
    window_id: u8,
    view: &[Option<ItemStack>],
    dynamic_id: Option<u32>,
) -> Vec<Vec<u8>> {
    let mut packets = Vec::new();
    if let Some(pkt) = block_actor_data_packet(entity) {
        packets.push(pkt);
    }
    if let Some(partner) = partner {
        if let Some(pkt) = block_actor_data_packet(partner) {
            packets.push(pkt);
        }
    }
    packets.push(container_open_block_packet(
        window_id,
        entity.kind.window_type(),
        (entity.pos.x, entity.pos.y, entity.pos.z),
    ));
    packets.extend(container_sync_packets(
        window_id as u64, entity.kind, view, dynamic_id));
    packets
}

pub fn container_close_packet(window_id: u8, window_type: i32, server_initiated: bool) -> Vec<u8> {
    let mut w = pkt(PK_CONTAINER_CLOSE);
    w.u8(window_id);
    w.u8(wire_container_type(window_type));
    w.bool(server_initiated);
    w.finish()
}

/// Cursor (UI slot 0) + 2x2 crafting grid (UI slots 28-31), with
/// their real FullContainerName ids (cursor 59, crafting_input 13;
/// previously both were sent as anvil_input 0).
pub fn ui_inventory_packets(player: &PlayerState) -> Vec<Vec<u8>> {
    let mut packets = vec![inventory_slot_packet(
        WINDOW_ID_UI, 0, player.cursor.as_ref(), CONTAINER_CURSOR)];
    for i in 0..4 {
        let stack = player.crafting.get(i).and_then(|s| s.as_ref());
        packets.push(inventory_slot_packet(
            WINDOW_ID_UI, 28 + i as u64, stack,
            CONTAINER_CRAFTING_INPUT));
    }
    packets
}

pub fn mob_equipment_packet(player: &PlayerState) -> Vec<u8> {
    let slot = (player.selected_slot % 9) as u8;
    mob_equipment_raw(player.runtime_id, player.held_item(), slot, slot, 0)
}
/// MobArmourEquipment (0x20): armor worn by an entity (zombie /
/// skeleton / piglin spawn equipment, other players). Wire order
/// per gophertunnel v1.43.0 `MobArmourEquipment.Marshal`:
/// runtime id, helmet, chestplate, leggings, boots, body items.
pub fn mob_armor_equipment_packet(
    runtime_id: i64,
    armor: &[Option<ItemStack>; 4],
) -> Vec<u8> {
    let mut w = pkt(PK_MOB_ARMOR_EQUIPMENT);
    w.varuint(runtime_id as u64);
    for piece in armor {
        write_item_wrapper(&mut w, piece.as_ref());
    }
    write_item_wrapper(&mut w, None); // body (horse armor etc.)
    w.finish()
}
pub fn mob_equipment_raw(
    runtime_id: i64,
    item: Option<&ItemStack>,
    inv_slot: u8,
    hotbar_slot: u8,
    window_id: u8,
) -> Vec<u8> {
    let mut w = pkt(PK_MOB_EQUIPMENT);
    w.varuint(runtime_id as u64);
    write_item_wrapper(&mut w, item);
    w.u8(inv_slot);
    w.u8(hotbar_slot);
    w.u8(window_id);
    w.finish()
}

// ---------------------------------------------------------------------------
// Builders: movement / actor spawn
// ---------------------------------------------------------------------------

fn rotation_byte(degrees: f32) -> u8 {
    // ByteFloat wraps every 360 degrees; a non-finite
    // angle has no wire form (inf saturated to a
    // garbage byte before), so it reads as 0.
    if !degrees.is_finite() {
        return 0;
    }
    // Round to the nearest of 256 steps, wrapping the
    // top half-step back to 0: casting 256.0 to u8
    // saturates to 255, so angles just below 360 (and
    // just below 0, via rem_euclid) used to snap a full
    // step backwards instead of wrapping to 0.
    ((degrees.rem_euclid(360.0) / 360.0 * 256.0).round() as u16
        % 256) as u8
}

/// Per-type Y offset added to the feet position on the wire in
/// AddActor / AddItemActor / MoveActorAbsolute (measured on vanilla
/// BDS: items 0.125, primed TNT and falling blocks 0.49, boats
/// 0.375, minecarts 0.35, and 0 for mobs, armor stands, XP orbs,
/// arrows and other projectiles).
pub fn entity_wire_y_offset(kind: &str) -> f32 {
    let short = kind.rsplit(':').next().unwrap_or(kind);
    match short {
        "item" => 0.125,
        "tnt" | "falling_block" => 0.49,
        "boat" | "chest_boat" => 0.375,
        "minecart" | "chest_minecart" | "hopper_minecart"
        | "tnt_minecart" | "command_block_minecart" => 0.35,
        _ => 0.0,
    }
}

/// Broadcast a player's movement to other players. Unlike
/// AddPlayer (feet) and MoveActorAbsolute for mobs/items (feet
/// plus [`entity_wire_y_offset`]), the client expects a *player*
/// actor's MoveActorAbsolute position at eye height: it renders
/// the model 1.621 below the wire Y. Sending bare feet here sank
/// every other player ~1.62 blocks into the ground (only the
/// head showed). PocketMine does the same split: Human's
/// `getOffsetPosition` adds 1.621 for movement broadcasts while
/// its AddPlayer sends the feet location.
pub fn move_actor_absolute_packet(player: &PlayerState) -> Vec<u8> {
    let (x, y, z) = player.position;
    move_actor_absolute_raw(
        player.runtime_id,
        (x, y + 1.621, z),
        player.on_ground,
        player.pitch,
        player.yaw,
        player.head_yaw,
    )
}

pub fn move_actor_absolute_raw(
    runtime_id: i64,
    position: Vec3,
    on_ground: bool,
    pitch: f32,
    yaw: f32,
    head_yaw: f32,
) -> Vec<u8> {
    let mut w = pkt(PK_MOVE_ACTOR_ABSOLUTE);
    w.varuint(runtime_id as u64);
    w.u8(if on_ground { 0x01 } else { 0x00 }); // FLAG_GROUND
    w.vec3(position.0, position.1, position.2);
    w.u8(rotation_byte(pitch));
    w.u8(rotation_byte(yaw));
    w.u8(rotation_byte(head_yaw));
    w.finish()
}

/// MovePlayer modes (gophertunnel v1.43.0 p766
/// `packet/move_player.go`): Normal 0, Reset 1,
/// Teleport 2, Rotation 3. TeleportCause/Source
/// LE i32s follow only for Teleport.
pub const MOVE_MODE_NORMAL: u8 = 0;
pub const MOVE_MODE_RESET: u8 = 1;
pub const MOVE_MODE_TELEPORT: u8 = 2;
pub const MOVE_MODE_ROTATION: u8 = 3;

/// Self correction/teleport.
pub fn move_player_packet(player: &PlayerState, mode: u8, tick: u64) -> Vec<u8> {
    // Strict 766: a phantom mode byte (and the
    // teleport-only tail it would desync) is a shape
    // no 766 client expects; fall back to Normal.
    let mode = if mode <= MOVE_MODE_ROTATION {
        mode
    } else {
        MOVE_MODE_NORMAL
    };
    let (x, y, z) = player.position;
    let mut w = pkt(PK_MOVE_PLAYER);
    w.varuint(player.runtime_id as u64);
    w.vec3(x, y + EYE_HEIGHT, z);
    w.lef32(player.pitch);
    w.lef32(player.yaw);
    w.lef32(player.head_yaw);
    w.u8(mode);
    w.bool(player.on_ground);
    w.varuint(0); // riding runtime id
    if mode == MOVE_MODE_TELEPORT {
        w.lei32(0);
        w.lei32(0); // teleport cause/item
    }
    w.varuint(tick);
    w.finish()
}

pub fn correct_player_move_prediction_packet(player: &PlayerState, tick: u64) -> Vec<u8> {
    let (x, y, z) = player.position;
    let (vx, vy, vz) = player.velocity;
    let mut w = pkt(PK_CORRECT_PLAYER_MOVE_PREDICTION);
    w.u8(0);
    w.vec3(x, y + EYE_HEIGHT, z);
    w.vec3(vx, vy, vz);
    w.bool(player.on_ground);
    w.varuint(tick);
    w.finish()
}

pub fn set_actor_motion_packet(runtime_id: i64, velocity: Vec3) -> Vec<u8> {
    let mut w = pkt(PK_SET_ACTOR_MOTION);
    w.varuint(runtime_id as u64);
    w.vec3(velocity.0, velocity.1, velocity.2);
    w.varuint(0);
    w.finish()
}

pub fn add_player_packet(player: &PlayerState) -> Vec<u8> {
    let (x, y, z) = player.position;
    let mut w = pkt(PK_ADD_PLAYER);
    w.uuid(&player.uuid);
    w.string(&player.username);
    w.varuint(player.runtime_id as u64);
    w.string(""); // platform chat id
    w.vec3(x, y, z);
    w.vec3(player.velocity.0, player.velocity.1, player.velocity.2);
    w.lef32(player.pitch);
    w.lef32(player.yaw);
    w.lef32(player.head_yaw);
    write_item_wrapper(&mut w, player.held_item());
    // GameType is Varint32 (gophertunnel add_player.go),
    // not Varint64: clamp so no 6+-byte varint ships.
    w.varint(velors_core::game_mode::GameMode::bedrock_id_from_raw_id(
        player.gamemode,
    ) as i64);
    w.bytes(&entity_metadata_bytes(player, true));
    w.varuint(0);
    w.varuint(0); // PropertySyncData
    // Embedded AbilityData: the player's real derived
    // abilities (same bytes as UpdateAbilities' body), not
    // the old hardcoded visitor/all-false/zero-speed form.
    write_ability_data(
        &mut w, player.runtime_id, &player_state_abilities(player));
    w.varuint(0); // entity links
    w.string("");
    w.lei32(player.build_platform);
    w.finish()
}

pub fn remove_actor_packet(runtime_id: i64) -> Vec<u8> {
    let mut w = pkt(PK_REMOVE_ACTOR);
    w.varint(runtime_id);
    w.finish()
}

pub fn add_actor_packet(entity: &ActorState) -> Vec<u8> {
    let (vx, vy, vz) = entity.velocity;
    let yaw = entity.yaw.unwrap_or_else(|| {
        if vx != 0.0 || vz != 0.0 { (-vx).atan2(vz).to_degrees() } else { 0.0 }
    });
    let pitch = entity
        .pitch
        .unwrap_or_else(|| (-vy).atan2((vx * vx + vz * vz).sqrt()).to_degrees());
    let head_yaw = entity.head_yaw.unwrap_or(yaw);
    let mut w = pkt(PK_ADD_ACTOR);
    w.varint(entity.runtime_id);
    w.varuint(entity.runtime_id as u64);
    w.string(&entity.kind);
    // Feet position + per-type wire offset (see entity_wire_y_offset).
    w.vec3(entity.position.0,
           entity.position.1 + entity_wire_y_offset(&entity.kind),
           entity.position.2);
    w.vec3(vx, vy, vz);
    w.lef32(pitch);
    w.lef32(yaw);
    w.lef32(head_yaw);
    w.lef32(yaw); // body yaw
    w.varuint(entity.attributes.len() as u64);
    for (name, mn, cur, mx) in &entity.attributes {
        w.string(name);
        w.lef32(*mn);
        w.lef32(*cur);
        w.lef32(*mx);
    }
    if entity.metadata.is_empty() {
        w.varuint(0);
    } else {
        w.bytes(&entity.metadata);
    }
    w.varuint(0);
    w.varuint(0); // synced props
    w.varuint(0); // links
    w.finish()
}

pub fn actor_event_packet(runtime_id: i64, event: u8, data: i64) -> Vec<u8> {
    let mut w = pkt(PK_ACTOR_EVENT);
    w.varuint(runtime_id as u64);
    w.u8(event);
    w.varint(wire_i32(data)); // Varint32
    w.finish()
}

/// Animate actions (gophertunnel v1.43.0 p766
/// `packet/animate.go`): SwingArm 1, StopSleep 3,
/// CriticalHit 4, MagicCriticalHit 5 (2 is a skipped
/// blank), RowRight 128, RowLeft 129. No other
/// action exists in 766.
pub const ANIMATE_SWING_ARM: u64 = 1;
pub const ANIMATE_STOP_SLEEP: u64 = 3;
pub const ANIMATE_CRITICAL_HIT: u64 = 4;
pub const ANIMATE_MAGIC_CRITICAL_HIT: u64 = 5;
pub const ANIMATE_ROW_RIGHT: u64 = 128;
pub const ANIMATE_ROW_LEFT: u64 = 129;

pub fn animate_packet(runtime_id: i64, action: u64, data: f32) -> Vec<u8> {
    // Protocol 766: Varint32 action, Varuint64 runtime
    // id, and the float (boat rowing time) ONLY for the
    // rowing actions. Always writing it left 4 unread
    // bytes -> broken packet on swing; a phantom action
    // (2, 6, 133, huge) is a shape no 766 client
    // expects, so it falls back to SwingArm with no
    // float tail.
    let action = match action {
        ANIMATE_SWING_ARM | ANIMATE_STOP_SLEEP
        | ANIMATE_CRITICAL_HIT
        | ANIMATE_MAGIC_CRITICAL_HIT
        | ANIMATE_ROW_RIGHT | ANIMATE_ROW_LEFT => action,
        _ => ANIMATE_SWING_ARM,
    };
    let mut w = pkt(PK_ANIMATE);
    w.varint(action as i64); // Varint32, in range above
    w.varuint(runtime_id as u64);
    if matches!(action, ANIMATE_ROW_RIGHT | ANIMATE_ROW_LEFT) {
        w.lef32(data);
    }
    w.finish()
}
pub fn animate_swing_packet(player: &PlayerState) -> Vec<u8> {
    animate_packet(player.runtime_id, 1, 0.0)
}

pub fn player_action_packet(runtime_id: i64, action: i64, pos: BlockPos, face: i64) -> Vec<u8> {
    let mut w = pkt(PK_PLAYER_ACTION);
    w.varuint(runtime_id as u64);
    w.varint(wire_i32(action)); // Varint32
    w.block_pos(pos.0, pos.1, pos.2);
    w.block_pos(pos.0, pos.1, pos.2);
    w.varint(wire_i32(face)); // Varint32
    w.finish()
}

// ---------------------------------------------------------------------------
// Builders: item entities
// ---------------------------------------------------------------------------

pub fn item_entity_metadata_bytes() -> Vec<u8> {
    let mut w = Writer::new();
    w.varuint(4);
    w.varuint(0);
    w.varuint(7);
    w.varint((1i64 << 48) | (1i64 << 49)); // collision + gravity
    w.varuint(54);
    w.varuint(3);
    w.lef32(0.25);
    w.varuint(53);
    w.varuint(3);
    w.lef32(0.25);
    w.varuint(38);
    w.varuint(3);
    w.lef32(1.0);
    w.finish()
}

pub fn add_item_actor_packet(entity: &ItemEntityState) -> Vec<u8> {
    let mut w = pkt(PK_ADD_ITEM_ACTOR);
    w.varint(entity.runtime_id);
    w.varuint(entity.runtime_id as u64);
    write_item_wrapper(&mut w, entity.stack.as_ref());
    w.vec3(entity.position.0,
           entity.position.1 + entity_wire_y_offset("minecraft:item"),
           entity.position.2);
    w.vec3(entity.velocity.0, entity.velocity.1, entity.velocity.2);
    w.bytes(&item_entity_metadata_bytes());
    w.bool(false);
    w.finish()
}

pub fn take_item_actor_packet(item_runtime_id: i64, player_runtime_id: i64) -> Vec<u8> {
    let mut w = pkt(PK_TAKE_ITEM_ACTOR);
    w.varuint(item_runtime_id as u64);
    w.varuint(player_runtime_id as u64);
    w.finish()
}

pub fn move_item_actor_packet(entity: &ItemEntityState) -> Vec<u8> {
    let mut w = pkt(PK_MOVE_ACTOR_ABSOLUTE);
    w.varuint(entity.runtime_id as u64);
    w.u8(if entity.on_ground { 0x01 } else { 0x00 });
    w.vec3(entity.position.0,
           entity.position.1 + entity_wire_y_offset("minecraft:item"),
           entity.position.2);
    w.bytes(&[0, 0, 0]);
    w.finish()
}

// ---------------------------------------------------------------------------
// Builders: creative content
// ---------------------------------------------------------------------------

static CREATIVE_ITEMS: OnceLock<Vec<ItemStack>> = OnceLock::new();
/// Cached CreativeContent packet, keyed on
/// `ITEM_WIRE_REMAP_GEN` like CraftingData: a plain
/// `OnceLock` built before the Geyser hook was installed
/// would keep empty-forming any registry-unknown catalog
/// entry for the process lifetime, and an uninstall would
/// keep serving remapped bytes. Rebuild on generation
/// change instead; registered entries bypass the hook, so
/// the bytes only move when a pair actually applies.
static CREATIVE_PACKET: RwLock<Option<(u64, Vec<u8>)>> =
    RwLock::new(None);

/// Creative entry templates; entry_id = index + 1 (catalog order).
/// Templates carry stack_id 0 — clone with a fresh id when staging
/// a creative pick; meta/block form/NBT ride along on the clone.

/// LE-NBT display-name compound for a substituted item:
/// the wire item is the substitute, the shown name is the
/// ORIGINAL item name (EXBY 2026-12-18).
pub fn display_name_nbt(pretty: &str) -> Vec<u8> {
    fn named(out: &mut Vec<u8>, tag: u8, name: &str) {
        out.push(tag);
        out.extend_from_slice(&(name.len() as i16).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
    }
    let mut v = Vec::new();
    v.push(10u8); v.extend_from_slice(&0i16.to_le_bytes()); // root
    named(&mut v, 10, "display");
    named(&mut v, 8, "Name");
    v.extend_from_slice(&(pretty.len() as i16).to_le_bytes());
    v.extend_from_slice(pretty.as_bytes());
    v.push(0); v.push(0);
    v
}

/// NBT key carrying the ORIGINAL block/item id on a
/// substitute stack (multi-version lane): the wire item is
/// the substitute an older client knows (leaf litter shown
/// as brown carpet), `display.Name` is the original's real
/// name, and this key lets the server recover the original
/// identity when the stack is placed / picked / dropped
/// again instead of silently turning it into the substitute.
pub const SUBSTITUTE_ORIGINAL_KEY: &str = "velors_original";

/// LE-NBT for a substitute stack: display name = the
/// original's pretty name, plus the original id marker.
pub fn substitute_stack_nbt(original: &str) -> Vec<u8> {
    fn named(out: &mut Vec<u8>, tag: u8, name: &str) {
        out.push(tag);
        out.extend_from_slice(&(name.len() as i16).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
    }
    fn string_entry(out: &mut Vec<u8>, name: &str, value: &str) {
        named(out, 8, name);
        out.extend_from_slice(&(value.len() as i16).to_le_bytes());
        out.extend_from_slice(value.as_bytes());
    }
    let mut v = Vec::new();
    v.push(10u8);
    v.extend_from_slice(&0i16.to_le_bytes()); // root
    named(&mut v, 10, "display");
    string_entry(&mut v, "Name", &pretty_item_name(original));
    v.push(0); // end display
    string_entry(&mut v, SUBSTITUTE_ORIGINAL_KEY, original);
    v.push(0); // end root
    v
}

/// Original id carried by a substitute stack's NBT, if any.
/// Scans for the exact LE-NBT string entry written by
/// [`substitute_stack_nbt`]; a stack without the marker (a
/// genuine substitute item, e.g. real brown carpet) is
/// `None` and keeps its own identity everywhere.
pub fn substitute_original_from_nbt(
    nbt: Option<&[u8]>,
) -> Option<String> {
    let nbt = nbt?;
    let key = SUBSTITUTE_ORIGINAL_KEY.as_bytes();
    let mut needle = Vec::with_capacity(key.len() + 3);
    needle.push(8u8);
    needle.extend_from_slice(&(key.len() as i16).to_le_bytes());
    needle.extend_from_slice(key);
    let at = nbt
        .windows(needle.len())
        .position(|w| w == needle.as_slice())?;
    let rest = &nbt[at + needle.len()..];
    if rest.len() < 2 {
        return None;
    }
    let len = i16::from_le_bytes([rest[0], rest[1]]);
    if len <= 0 || rest.len() < 2 + len as usize {
        return None;
    }
    let value = std::str::from_utf8(&rest[2..2 + len as usize]).ok()?;
    // Only a namespaced id the substitute table could have
    // written; anything else is foreign NBT, not identity.
    if value.contains(':')
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_:./-".contains(c))
    {
        Some(value.to_string())
    } else {
        None
    }
}

pub fn pretty_item_name(id: &str) -> String {
    id.trim_start_matches("minecraft:").split('_')
        .map(|w| { let mut c = w.chars();
            match c.next() { Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                             None => String::new() } })
        .collect::<Vec<_>>().join(" ")
}

const SUBSTITUTE_NAMES_TSV: &str = include_str!(
    "../tools/bedrock-sidecar/substitutes/block-substitutes-1.26.70-to-1.21.50-names.tsv");

fn creative_items_with_substitutes() -> Vec<ItemStack> {
    let mut items = crate::inventory::creative_catalog_stacks();
    for line in SUBSTITUTE_NAMES_TSV.lines() {
        if line.starts_with('#') || line.starts_with("new_block") { continue; }
        let mut it = line.split('\t');
        let (Some(orig), Some(sub)) = (it.next(), it.next()) else { continue };
        let mut stack = ItemStack::new(sub.to_string(), 1, 0);
        // Real name in the menu + original identity marker,
        // so a creative pick places the original block.
        stack.nbt = Some(substitute_stack_nbt(orig));
        items.push(stack);
    }
    items
}

pub fn creative_items() -> &'static [ItemStack] {
    // Stable storage order. CreativeCreate echoes these ids even
    // when the presentation order is different.
    CREATIVE_ITEMS.get_or_init(creative_items_with_substitutes)
}

pub fn creative_item(entry_id: u64) -> Option<&'static ItemStack> {
    if entry_id == 0 {
        return None;
    }
    creative_items().get(usize::try_from(entry_id - 1).ok()?)
}

/// (Template index, vanilla tab index). Keep state-only blocks
/// addressable by existing ids, but out of the item picker.
pub(crate) fn creative_menu() -> &'static [(usize, usize)] {
    use crate::inventory::{creative_catalog, creative_catalog_index};
    static MENU: OnceLock<Vec<(usize, usize)>> = OnceLock::new();
    MENU.get_or_init(|| {
        let catalog = creative_catalog();
        let mut rows = Vec::with_capacity(creative_items().len());
        for (index, stack) in creative_items().iter().enumerate() {
            let anchor = if index < catalog.len() {
                index
            } else {
                let Some(original) =
                    substitute_original_from_nbt(stack.nbt.as_deref())
                else { continue };
                if original.ends_with("_double_slab")
                    || original.ends_with("_standing_sign")
                    || original.ends_with("_wall_sign")
                    || original.ends_with("_wall_hanging_sign")
                {
                    continue;
                }
                // Follow the closest vanilla item. A carpet is
                // only the visual fallback for leaf litter.
                let analogue = match original.as_str() {
                    "minecraft:leaf_litter" => "minecraft:pink_petals",
                    "minecraft:poplar_sign" => "minecraft:pale_oak_sign",
                    _ => stack.name.as_str(),
                };
                let Some(rank) = creative_catalog_index(analogue)
                else { continue };
                rank
            };
            rows.push((anchor, index));
        }
        rows.sort_unstable();
        rows.into_iter().map(|(anchor, index)| {
            (index, catalog[anchor].category as usize - 1)
        }).collect()
    })
}

/// CreativeContent (766): varuint count, each entry = entryId varuint +
/// plain stack (no stack id, no groups).
pub fn creative_content_packet() -> Vec<u8> {
    let gen = ITEM_WIRE_REMAP_GEN.load(Ordering::SeqCst);
    if let Some((g, packet)) = &*CREATIVE_PACKET.read().unwrap() {
        if *g == gen {
            return packet.clone();
        }
    }
    let built = {
        let items = creative_items();
        let mut w = Writer::with_capacity(64_000);
        w.packet(PK_CREATIVE_CONTENT);
        w.varuint(creative_menu().len() as u64);
        for &(i, _) in creative_menu() {
            let stack = &items[i];
            w.varuint(i as u64 + 1);
            // Menu entries are single items on the wire: the
            // template count is the max stack size (the staged
            // pick budget), and sending it made the client
            // render "64" (or 16) on every creative-menu entry.
            // Staging still clones the full template, so a pick
            // can still take a full stack.
            if stack.count == 1 {
                write_plain_stack(&mut w, Some(stack));
            } else {
                let mut single = stack.clone();
                single.count = 1;
                write_plain_stack(&mut w, Some(&single));
            }
        }
        w.finish()
    };
    // Stored under the generation captured before the
    // build: if the hook changed mid-build, the next call
    // sees a stale generation and rebuilds.
    *CREATIVE_PACKET.write().unwrap() =
        Some((gen, built.clone()));
    built
}

// ---------------------------------------------------------------------------
// Builders: AvailableCommands / CommandOutput
// ---------------------------------------------------------------------------

pub const ARG_VALID: u32 = 0x100000;
pub const ARG_ENUM: u32 = 0x200000;
/// gophertunnel v1.43.0 (p766) `CommandArgSuffixed` /
/// PocketMine `ARG_FLAG_POSTFIX`. A suffixed parameter's
/// type word is this flag ORed with its index into the
/// packet's suffix table — and, unlike every other kind,
/// WITHOUT `ARG_VALID` (PocketMine: VALID "is set on all
/// types EXCEPT the POSTFIX type"). No basic type id is
/// carried either; the suffix index replaces it, exactly
/// like an enum index replaces it for `ARG_ENUM`.
pub const ARG_SUFFIXED: u32 = 0x1000000;
pub const ARG_SOFT_ENUM: u32 = 0x4000000;
pub const ARG_INT: u32 = 1;
pub const ARG_FLOAT: u32 = 3;
pub const ARG_TARGET: u32 = 8;
pub const ARG_STRING: u32 = 56;
pub const ARG_INT_POSITION: u32 = 64;
pub const ARG_POSITION: u32 = 65;
/// gophertunnel v1.43.0 `CommandArgTypeMessage` (was 68,
/// which is no 766 command-argument type at all).
pub const ARG_MESSAGE: u32 = 67;

#[derive(Clone, Debug)]
pub enum CommandParamKind {
    /// Raw ARG_* type value.
    Type(u32),
    Enum(String),
    SoftEnum(String),
    /// Integer with a unit suffix (e.g. `/xp <amount>L`):
    /// the suffix text, interned into the packet's suffix
    /// table by `available_commands_packet`. This is the
    /// writer half the xp L-suffix overload was owed; the
    /// commands lane still has to advertise that overload
    /// with this kind before clients see it.
    Suffixed(String),
}

#[derive(Clone, Debug)]
pub struct CommandParam {
    pub name: String,
    pub kind: CommandParamKind,
    pub optional: bool,
}
impl CommandParam {
    pub fn new(name: impl Into<String>, kind: CommandParamKind, optional: bool) -> Self {
        Self { name: name.into(), kind, optional }
    }
}

#[derive(Clone, Debug)]
pub struct CommandDef {
    pub name: String,
    pub description: String,
    pub permission: u8,
    pub aliases: Vec<String>,
    pub overloads: Vec<Vec<CommandParam>>,
}

/// Caller-supplied command table (Python COMMAND_DEFS / COMMAND_ENUMS /
/// soft enums). Enums are emitted sorted by name, then one
/// "<name>Aliases" enum per aliased command, exactly like Python.
/// Command-name/alias normalisation and de-duplication are owned by
/// `velors_command::network::merge_advertised_commands` (reached via
/// `commands::available_commands_def_with`); this encoder writes the
/// merged table as supplied and carries no second merge policy.
#[derive(Clone, Debug, Default)]
pub struct AvailableCommandsDef {
    pub enums: Vec<(String, Vec<String>)>,
    pub soft_enums: Vec<(String, Vec<String>)>,
    pub commands: Vec<CommandDef>,
}

pub fn available_commands_packet(def: &AvailableCommandsDef) -> Vec<u8> {
    let mut enum_values: Vec<String> = Vec::new();
    let mut value_index: HashMap<String, usize> = HashMap::new();
    let mut intern = |v: &str, enum_values: &mut Vec<String>| -> usize {
        if let Some(i) = value_index.get(v) {
            return *i;
        }
        let i = enum_values.len();
        value_index.insert(v.to_string(), i);
        enum_values.push(v.to_string());
        i
    };
    let mut enums: Vec<(String, Vec<usize>)> = Vec::new();
    let mut enum_index: HashMap<String, usize> = HashMap::new();
    let mut sorted_enums: Vec<&(String, Vec<String>)> = def.enums.iter().collect();
    sorted_enums.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, values) in sorted_enums {
        enum_index.insert(name.clone(), enums.len());
        let indexes = values.iter().map(|v| intern(v, &mut enum_values)).collect();
        enums.push((name.clone(), indexes));
    }
    // The command table arrives merged/normalised by
    // velors_command::network::merge_advertised_commands
    // (see AvailableCommandsDef): encode it as supplied.
    let commands: Vec<&CommandDef> = def.commands.iter().collect();
    let mut alias_enum: HashMap<String, usize> = HashMap::new();
    for cmd in &commands {
        if !cmd.aliases.is_empty() {
            let ename = format!("{}Aliases", cmd.name);
            alias_enum.insert(cmd.name.clone(), enums.len());
            enum_index.insert(ename.clone(), enums.len());
            let indexes = cmd.aliases.iter().map(|v| intern(v, &mut enum_values)).collect();
            enums.push((ename, indexes));
        }
    }
    let soft_index: HashMap<&str, usize> = def
        .soft_enums
        .iter()
        .enumerate()
        .map(|(i, (name, _))| (name.as_str(), i))
        .collect();
    // Suffix table (gophertunnel p766 AvailableCommands
    // `Suffixes`, third table on the wire): interned in
    // first-use order from the merged command list.
    let mut suffixes: Vec<&str> = Vec::new();
    let mut suffix_index: HashMap<&str, usize> = HashMap::new();
    for cmd in &commands {
        for overload in &cmd.overloads {
            for param in overload {
                if let CommandParamKind::Suffixed(suffix) = &param.kind {
                    if !suffix_index.contains_key(suffix.as_str()) {
                        suffix_index.insert(suffix.as_str(), suffixes.len());
                        suffixes.push(suffix.as_str());
                    }
                }
            }
        }
    }

    let mut w = pkt(PK_AVAILABLE_COMMANDS);
    w.varuint(enum_values.len() as u64);
    for v in &enum_values {
        w.string(v);
    }
    w.varuint(0); // chained subcommand values
    w.varuint(suffixes.len() as u64);
    for suffix in &suffixes {
        w.string(suffix);
    }
    w.varuint(enums.len() as u64);
    for (name, indexes) in &enums {
        w.string(name);
        w.varuint(indexes.len() as u64);
        for idx in indexes {
            // BH-laneH: index width follows the enum-values
            // count (gophertunnel CommandEnumContext): u8 up
            // to 255 values, LE u16 up to 65535, LE u32 past
            // that. The old code truncated indexes to u16
            // once a plugin/item enum pushed the table past
            // 65535 values, desyncing the whole packet.
            if enum_values.len() <= 255 {
                w.u8(*idx as u8);
            } else if enum_values.len() <= 65535 {
                w.le16(*idx as u16);
            } else {
                w.le32(*idx as u32);
            }
        }
    }
    w.varuint(0); // chained subcommand data
    w.varuint(commands.len() as u64);
    for cmd in &commands {
        w.string(&cmd.name);
        w.string(&cmd.description);
        w.le16(0); // flags
        w.u8(cmd.permission);
        w.lei32(alias_enum.get(&cmd.name)
            .map(|i| *i as i32).unwrap_or(-1));
        w.varuint(0); // chained offsets
        w.varuint(cmd.overloads.len() as u64);
        for overload in &cmd.overloads {
            w.bool(false); // not chaining
            w.varuint(overload.len() as u64);
            for param in overload {
                let type_info = match &param.kind {
                    CommandParamKind::Enum(name) => {
                        ARG_VALID | ARG_ENUM | enum_index.get(name).copied().unwrap_or(0) as u32
                    }
                    CommandParamKind::SoftEnum(name) => {
                        ARG_VALID | ARG_SOFT_ENUM
                            | soft_index.get(name.as_str()).copied().unwrap_or(0) as u32
                    }
                    // No ARG_VALID here (see ARG_SUFFIXED):
                    // postfix is the one kind without it.
                    CommandParamKind::Suffixed(suffix) => {
                        ARG_SUFFIXED
                            | suffix_index.get(suffix.as_str()).copied().unwrap_or(0) as u32
                    }
                    CommandParamKind::Type(t) => ARG_VALID | t,
                };
                w.string(&param.name);
                w.le32(type_info);
                w.bool(param.optional);
                w.u8(0);
            }
        }
    }
    w.varuint(def.soft_enums.len() as u64);
    for (name, values) in &def.soft_enums {
        w.string(name);
        w.varuint(values.len() as u64);
        for v in values {
            w.string(v);
        }
    }
    w.varuint(0); // enum constraints
    w.finish()
}

/// messages: (success, text). The per-message bool on the
/// wire IS that message's success flag (gophertunnel
/// v1.43.0 `CommandOutputMessage.Marshal`: Success, Message,
/// Parameters; false renders the message red). The old form
/// always wrote false, so every command reply -- including
/// successful ones -- rendered as a failure.
pub fn command_output_packet(
    origin_raw: &[u8],
    messages: &[(bool, String)],
    success_count: u64,
) -> Vec<u8> {
    let mut w = pkt(PK_COMMAND_OUTPUT);
    w.bytes(origin_raw);
    w.u8(3); // output type: all output
    w.varuint(wire_u32(success_count)); // Varuint32
    w.varuint(messages.len() as u64);
    for (success, text) in messages {
        w.bool(*success);
        w.string(text);
        w.varuint(0);
    }
    w.finish()
}

// ---------------------------------------------------------------------------
// Builders: ItemStackResponse
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct StackResponseSlot {
    pub slot: u8,
    pub count: u8,
    pub stack_id: i64,
    pub custom_name: String,
    pub filtered_custom_name: String,
    pub damage: i64,
}

#[derive(Clone, Debug)]
pub struct StackResponseContainer {
    pub container_id: u8,
    pub slots: Vec<StackResponseSlot>,
}

#[derive(Clone, Debug)]
pub struct StackResponseEntry {
    pub request_id: i64,
    /// Result byte (0 = OK).
    pub result: u8,
    pub containers: Vec<StackResponseContainer>,
}

fn write_stack_response_slots(
    w: &mut Writer,
    slots: &[StackResponseSlot],
) {
    w.varuint(slots.len() as u64);
    for slot in slots {
        w.u8(slot.slot);
        w.u8(slot.slot);
        w.u8(slot.count);
        // Varint32 on the wire: see wire_stack_id.
        w.varint(wire_stack_id(slot.stack_id));
        w.string(&slot.custom_name);
        w.string(&slot.filtered_custom_name);
        w.varint(slot.damage.clamp(i32::MIN as i64, i32::MAX as i64));
    }
}

pub fn stack_response_entry_bytes(entry: &StackResponseEntry) -> Vec<u8> {
    let mut w = Writer::new();
    w.u8(entry.result);
    w.varint(wire_i32(entry.request_id)); // Varint32
    // Non-OK status carries NO container info on the wire
    // (gophertunnel protocol.ItemStackResponse.Marshal only
    // writes ContainerInfo when Status == OK). Writing even an
    // empty container count after a failure status leaves
    // trailing bytes: "decode packet *packet.ItemStackResponse:
    // 1 unread bytes" in gophertest, broken-packet disconnect
    // on the real client (recipe-book click the server rejects).
    if entry.result == 0 {
        w.varuint(entry.containers.len() as u64);
        for container in &entry.containers {
            w.bytes(&full_container_name(container.container_id));
            write_stack_response_slots(&mut w, &container.slots);
        }
    }
    w.finish()
}

/// ItemStackResponse entry with dynamic container ids (chest
/// family, container 63). `containers` is
/// (container_id, dynamic_id, slots); dynamic_id is written as
/// the FullContainerName optional LE u32 when present. Same
/// non-OK rule as above: failure entries are exactly
/// result byte + request id, nothing else.
///
/// server.rs must use this (or stack_response_entry_bytes) for
/// ALL three of its inline response builders
/// (apply_container_stack_request, stack_response_entry,
/// send_legacy_response): the inline copies write the container
/// list unconditionally and raw 46-bit stack ids, which is the
/// 0.7.1 crafting broken packet.
pub fn stack_response_entry_dynamic_bytes(
    request_id: i64,
    result: u8,
    containers: &[(u8, Option<u32>, Vec<StackResponseSlot>)],
) -> Vec<u8> {
    let mut w = Writer::new();
    w.u8(result);
    w.varint(wire_i32(request_id)); // Varint32
    if result == 0 {
        w.varuint(containers.len() as u64);
        for (container_id, dynamic_id, slots) in containers {
            w.bytes(&full_container_name_dynamic(
                *container_id, *dynamic_id));
            write_stack_response_slots(&mut w, slots);
        }
    }
    w.finish()
}

/// Whole ItemStackResponse packet from pre-built entry bytes
/// (stack_response_entry_bytes / _dynamic_bytes).
pub fn item_stack_response_packet_from_entries(
    entries: &[Vec<u8>],
) -> Vec<u8> {
    let mut w = pkt(PK_ITEM_STACK_RESPONSE);
    w.varuint(entries.len() as u64);
    for entry in entries {
        w.bytes(entry);
    }
    w.finish()
}

pub fn item_stack_response_packet(entries: &[StackResponseEntry]) -> Vec<u8> {
    let mut w = pkt(PK_ITEM_STACK_RESPONSE);
    w.varuint(entries.len() as u64);
    for entry in entries {
        w.bytes(&stack_response_entry_bytes(entry));
    }
    w.finish()
}

// ---------------------------------------------------------------------------
// Builders: effects / title / sound / particle / boss / scoreboard / link
// ---------------------------------------------------------------------------

pub fn effect_id(name: &str) -> Option<i64> {
    let name = match name {
        "jump" => "jump_boost",
        "fatigue" => "mining_fatigue",
        "healing" => "instant_health",
        "harming" => "instant_damage",
        "confusion" => "nausea",
        "regen" => "regeneration",
        "damage_resistance" => "resistance",
        "village_hero" => "hero_of_the_village",
        other => other,
    };
    Some(match name {
        "speed" => 1, "slowness" => 2, "haste" => 3, "mining_fatigue" => 4,
        "strength" => 5, "instant_health" => 6, "instant_damage" => 7,
        "jump_boost" => 8, "nausea" => 9, "regeneration" => 10,
        "resistance" => 11, "fire_resistance" => 12, "water_breathing" => 13,
        "invisibility" => 14, "blindness" => 15, "night_vision" => 16,
        "hunger" => 17, "weakness" => 18, "poison" => 19, "wither" => 20,
        "health_boost" => 21, "absorption" => 22, "saturation" => 23,
        // Bedrock ids (072-wiki W40): conduit 26, slow falling
        // 27, bad omen 28 ... infested 36. Java-shaped table was
        // off by one and missing 1.21 effects.
        "levitation" => 24, "fatal_poison" => 25,
        "conduit_power" => 26, "slow_falling" => 27,
        "bad_omen" => 28, "hero_of_the_village" => 29,
        "darkness" => 30, "trial_omen" => 31, "raid_omen" => 32,
        "wind_charged" => 33, "weaving" => 34, "oozing" => 35,
        "infested" => 36,
        _ => return None,
    })
}

/// event: 1 add, 2 modify, 3 remove. None if the effect name is unknown
/// (Python raises KeyError).
pub fn mob_effect_packet(
    player: &PlayerState,
    event: u8,
    effect_name: &str,
    amplifier: i64,
    particles: bool,
    duration: i64,
) -> Option<Vec<u8>> {
    Some(mob_effect_raw(
        player.runtime_id,
        event,
        effect_id(effect_name)?,
        amplifier,
        particles,
        duration,
        player.last_auth_tick,
    ))
}

pub fn mob_effect_raw(
    runtime_id: i64,
    event: u8,
    effect: i64,
    amplifier: i64,
    particles: bool,
    duration: i64,
    tick: u64,
) -> Vec<u8> {
    let mut w = pkt(PK_MOB_EFFECT);
    w.varuint(runtime_id as u64);
    w.u8(event);
    w.varint(wire_i32(effect)); // Varint32
    w.varint(wire_i32(amplifier)); // Varint32
    w.bool(particles);
    w.varint(wire_i32(duration)); // Varint32
    w.varuint(tick);
    // Protocol 766 MobEffect ends at Tick — there is no trailing
    // ambient bool. Writing one made every effect application
    // (witch splash potion, shulker levitation, /effect) a broken
    // packet: "decode packet *packet.MobEffect: 1 unread bytes".
    w.finish()
}

/// title_type: 0 clear, 1 reset, 2 title, 3 subtitle, 4 actionbar,
/// 5 animation times, 6/7/8 JSON variants.
pub fn set_title_packet(
    title_type: i64,
    text: &str,
    fade_in: i64,
    stay: i64,
    fade_out: i64,
) -> Vec<u8> {
    let mut w = pkt(PK_SET_TITLE);
    w.varint(wire_i32(title_type)); // Varint32
    w.string(text);
    w.varint(wire_i32(fade_in)); // Varint32
    w.varint(wire_i32(stay)); // Varint32
    w.varint(wire_i32(fade_out)); // Varint32
    w.string("");
    w.string("");
    w.string("");
    w.finish()
}

/// Canonical note-block instrument names: Velors's vendored
/// `NoteBlockInstrument` serialized names, in declaration
/// order (27 rows). This is the shared census other lanes
/// must spell against -- in particular the stone instrument
/// is `basedrum`, never the local `bass_drum` spelling that
/// redstone/server used, which matched nothing in this
/// table and silently fell back to harp on the Velors path.
pub const NOTE_INSTRUMENTS: [&str; 27] =
    velors_world::level::data::INSTRUMENTS;

/// Any accepted spelling of a note instrument -> its
/// canonical [`NOTE_INSTRUMENTS`] name. Accepts the bare
/// name, Velors's `minecraft:block.note_block.<name>`
/// (mob heads `...note_block.imitate.<name>`, dragon spelled
/// `ender_dragon`) and Bedrock's `note.<name>` PlaySound
/// form. Legacy/local aliases fold to canonical:
/// `bass_drum` / `base_drum` / `bd` -> `basedrum`,
/// `bassattack` -> `bass`. `None` for non-instruments.
pub fn canonical_note_instrument(name: &str) -> Option<&'static str> {
    let bare = name
        .strip_prefix("minecraft:block.note_block.imitate.")
        .or_else(|| name.strip_prefix("block.note_block.imitate."))
        .or_else(|| name.strip_prefix("minecraft:block.note_block."))
        .or_else(|| name.strip_prefix("block.note_block."))
        .or_else(|| name.strip_prefix("note."))
        .unwrap_or(name);
    let bare = match bare {
        "bass_drum" | "base_drum" | "bd" => "basedrum",
        "bassattack" => "bass",
        "ender_dragon" => "dragon",
        other => other,
    };
    NOTE_INSTRUMENTS
        .iter()
        .copied()
        .find(|n| n.eq_ignore_ascii_case(bare))
}

/// Canonical instrument (any accepted spelling, see
/// [`canonical_note_instrument`]) -> Bedrock PlaySound name.
/// Only the 16 block instruments have a `note.*` name in
/// this tree's Bedrock table (animations::note_instrument):
/// `basedrum` is `note.bd` and `bass` is `note.bassattack`,
/// the rest are `note.<canonical>`. Trumpet stages, mob
/// heads and `custom_head` return `None` -- no 766 Bedrock
/// PlaySound name is known for them here, do not invent one.
pub fn bedrock_note_sound(name: &str) -> Option<&'static str> {
    Some(match canonical_note_instrument(name)? {
        "harp" => "note.harp",
        "basedrum" => "note.bd",
        "snare" => "note.snare",
        "hat" => "note.hat",
        "bass" => "note.bassattack",
        "flute" => "note.flute",
        "bell" => "note.bell",
        "guitar" => "note.guitar",
        "chime" => "note.chime",
        "xylophone" => "note.xylophone",
        "iron_xylophone" => "note.iron_xylophone",
        "cow_bell" => "note.cow_bell",
        "didgeridoo" => "note.didgeridoo",
        "bit" => "note.bit",
        "banjo" => "note.banjo",
        "pling" => "note.pling",
        _ => return None,
    })
}

pub fn play_sound_packet(name: &str, pos: Vec3, volume: f32, pitch: f32) -> Vec<u8> {
    // Packet-boundary harmonization: a note instrument in
    // any spelling (`bass_drum`, `basedrum`,
    // `minecraft:block.note_block.basedrum`, `note.bd`)
    // goes on the wire as the one Bedrock name, so caller
    // spelling can no longer split the instrument. Every
    // other sound name passes through byte-identical.
    let name = bedrock_note_sound(name).unwrap_or(name);
    let mut w = pkt(PK_PLAY_SOUND);
    w.string(name);
    // SoundPos = UBlockPos of pos*8 (x/z varint, y VARUINT).
    // signed_block_pos zigzag-encoded y, so sounds played at
    // double height (e.g. mob.pig.say at y=130 instead of 65).
    w.block_pos((pos.0 * 8.0) as i32, (pos.1 * 8.0) as i32, (pos.2 * 8.0) as i32);
    w.lef32(volume);
    w.lef32(pitch);
    w.finish()
}

pub fn stop_sound_packet(name: &str, stop_all: bool) -> Vec<u8> {
    // Same note-instrument harmonization as play_sound_packet,
    // so a stop names the sound the play actually sent.
    let name = bedrock_note_sound(name).unwrap_or(name);
    let mut w = pkt(PK_STOP_SOUND);
    w.string(name);
    w.bool(stop_all);
    w.bool(false);
    w.finish()
}

/// SpawnParticleEffect in the overworld;
/// [`spawn_particle_effect_packet_in_dim`] is the
/// dimension-carrying form. Kept byte-identical for
/// existing callers (dim 0).
pub fn spawn_particle_effect_packet(name: &str, pos: Vec3) -> Vec<u8> {
    spawn_particle_effect_packet_in_dim(name, pos, 0)
}

/// SpawnParticleEffect 0x76 in `dim` (0 overworld /
/// 1 nether / 2 end): u8 dimension, varint actor
/// unique id (-1 = unattached), vec3, string name,
/// bool false (no Molang variables). The dimension
/// byte is the caller's real dim instead of the
/// hard-coded 0 this builder used to stamp, so a
/// nether/end particle is not formed as an
/// overworld one — server.rs broadcast sites
/// already filter the audience by `Some(dim)` while
/// the packet itself said 0. Same signature and
/// fail-closed rule as
/// `animations::spawn_particle_effect_packet_in_dim`
/// (the duplicate there can now delegate here):
/// a dim outside 0..=2 forms no packet (empty),
/// never a clamped/wrong dimension byte.
pub fn spawn_particle_effect_packet_in_dim(
    name: &str, pos: Vec3, dim: i32,
) -> Vec<u8> {
    if !(0..=2).contains(&dim) {
        return Vec::new();
    }
    let mut w = pkt(PK_SPAWN_PARTICLE_EFFECT);
    w.u8(dim as u8); // dimension
    w.varint(-1); // actor unique id
    w.vec3(pos.0, pos.1, pos.2);
    w.string(name);
    w.bool(false);
    w.finish()
}

/// BossEvent (0x4A) event types, gophertunnel v1.43.0
/// (protocol 766) `BossEvent*` constants.
pub const BOSS_EVENT_SHOW: u8 = 0;
pub const BOSS_EVENT_REGISTER_PLAYER: u8 = 1;
pub const BOSS_EVENT_HIDE: u8 = 2;
pub const BOSS_EVENT_UNREGISTER_PLAYER: u8 = 3;
pub const BOSS_EVENT_HEALTH_PERCENTAGE: u8 = 4;
pub const BOSS_EVENT_TITLE: u8 = 5;
pub const BOSS_EVENT_APPEARANCE: u8 = 6;
pub const BOSS_EVENT_TEXTURE: u8 = 7;
pub const BOSS_EVENT_REQUEST: u8 = 8;

/// BossEvent per gophertunnel v1.43.0 (protocol 766)
/// `BossEvent.Marshal`: varint64 boss unique id, varuint32
/// event, then ONLY the payload that event carries — show:
/// title, health %, screen-darkening u16 (0), colour,
/// overlay; register/unregister/request: player unique id;
/// hide: nothing; health: %; title: title; appearance:
/// darkening u16 (0), colour, overlay; texture: colour,
/// overlay. The old form always sent player id + u8 event
/// + duplicated title + u8 colour/overlay, which a 766
/// client reads as a different event with trailing bytes
/// (broken packet); server.rs had to build its own inline
/// copy (`boss_event_packet766`) to work around it. An
/// event above 8 has no 766 payload defined, so only the
/// header is written — callers must pass 0..=8.
pub fn boss_event_packet(
    boss_id: i64,
    event: u8,
    title: &str,
    percent: f32,
    color: u8,
    overlay: u8,
    player_id: i64,
) -> Vec<u8> {
    let mut w = pkt(PK_BOSS_EVENT);
    w.varint(boss_id);
    w.varuint(event as u64);
    match event {
        BOSS_EVENT_SHOW => {
            w.string(title);
            w.lef32(percent);
            w.le16(0); // screen darkening
            w.varuint(color as u64);
            w.varuint(overlay as u64);
        }
        BOSS_EVENT_REGISTER_PLAYER
        | BOSS_EVENT_UNREGISTER_PLAYER
        | BOSS_EVENT_REQUEST => {
            w.varint(player_id);
        }
        BOSS_EVENT_HEALTH_PERCENTAGE => {
            w.lef32(percent);
        }
        BOSS_EVENT_TITLE => {
            w.string(title);
        }
        BOSS_EVENT_APPEARANCE => {
            w.le16(0); // screen darkening
            w.varuint(color as u64);
            w.varuint(overlay as u64);
        }
        BOSS_EVENT_TEXTURE => {
            w.varuint(color as u64);
            w.varuint(overlay as u64);
        }
        _ => {} // hide (2) and undefined events: no payload
    }
    w.finish()
}

pub fn set_display_objective_packet(
    slot: &str,
    name: &str,
    display: &str,
    criteria: &str,
    sort_order: i64,
) -> Vec<u8> {
    let mut w = pkt(PK_SET_DISPLAY_OBJECTIVE);
    w.string(slot);
    w.string(name);
    w.string(display);
    w.string(criteria);
    w.varint(wire_i32(sort_order)); // Varint32
    w.finish()
}

pub fn remove_objective_packet(name: &str) -> Vec<u8> {
    let mut w = pkt(PK_REMOVE_OBJECTIVE);
    w.string(name);
    w.finish()
}

#[derive(Clone, Debug)]
pub enum ScoreValue {
    /// entry_type 1 (player) / 2 (entity): runtime id
    Id(i64),
    /// entry_type 3 (fake player): name
    Name(String),
}

#[derive(Clone, Debug)]
pub struct ScoreEntry {
    pub scoreboard_id: i64,
    pub objective: String,
    pub score: i32,
    pub entry_type: u8,
    pub value: ScoreValue,
}

pub fn set_score_packet(entries: &[ScoreEntry], remove: bool) -> Vec<u8> {
    let mut w = pkt(PK_SET_SCORE);
    w.u8(if remove { 1 } else { 0 });
    w.varuint(wire_u32(entries.len() as u64)); // Varuint32 slice count
    for e in entries {
        w.varint(e.scoreboard_id);
        w.string(&e.objective);
        w.lei32(e.score);
        if !remove {
            // The identity-type byte defines the tail shape
            // the client reads (3 = name string, 1/2 =
            // runtime-id varint), but `entry_type` and
            // `value` are separate fields: a mismatched pair
            // (type 3 with an Id, type 1 with a Name) or a
            // phantom type (0, 4+) shipped a tail the byte
            // did not describe, desyncing every following
            // entry. Derive the byte from the value,
            // preserving the player/entity distinction for
            // ids; valid pairs are byte-identical.
            let entry_type = match &e.value {
                ScoreValue::Name(_) => 3,
                ScoreValue::Id(_)
                    if matches!(e.entry_type, 1 | 2) =>
                {
                    e.entry_type
                }
                ScoreValue::Id(_) => 1,
            };
            w.u8(entry_type);
            match &e.value {
                ScoreValue::Name(name) => { w.string(name); }
                ScoreValue::Id(id) => { w.varint(*id); }
            }
        }
    }
    w.finish()
}

/// EntityLink types in 766 (gophertunnel v1.43.0 p766
/// `protocol/entity_link.go` iota block): Remove 0,
/// Rider 1, Passenger 2. No other type is defined;
/// callers must pass one of these (same contract as
/// boss_event_packet's event).
pub const ENTITY_LINK_REMOVE: u8 = 0;
pub const ENTITY_LINK_RIDER: u8 = 1;
pub const ENTITY_LINK_PASSENGER: u8 = 2;

/// SetActorLink (0x29): varint64 ridden (vehicle), then
/// varint64 rider, u8 link type, bool immediate, bool
/// rider-initiated, LE f32 vehicle angular velocity
/// (gophertunnel p766 protocol.EntityLink.Marshal).
pub fn set_actor_link_packet(rider_id: i64, vehicle_id: i64, link_type: u8) -> Vec<u8> {
    let mut w = pkt(PK_SET_ACTOR_LINK);
    w.varint(vehicle_id);
    w.varint(rider_id);
    w.u8(link_type);
    w.bool(true);
    w.bool(false);
    w.lef32(0.0);
    w.finish()
}


// ---------------------------------------------------------------------------
// BH-lane1 additions (PocketMine BedrockProtocol / gophertunnel, p766).
// Additive only: no existing builder changed, heavy-join stagger in
// server.rs / dimension_change_plan untouched. Coordinator wires these
// into server.rs; until then they are unit-tested but not phone-proven.
// ---------------------------------------------------------------------------

/// HurtArmor (BH-laneH fix): varint cause, varint damage,
/// varint64 armour-slot bitset (gophertunnel p766 HurtArmour;
/// PocketMine HurtArmorPacket cause/health/slot-flags). The
/// lane1 form sent only the cause — two fields short, so a
/// real client reads past the packet end (broken packet)
/// the moment this is wired in.
pub fn hurt_armor_packet(cause: i64, damage: i64, armor_slots: i64)
    -> Vec<u8>
{
    let mut w = pkt(PK_HURT_ARMOR);
    w.varint(wire_i32(cause)); // Varint32
    w.varint(wire_i32(damage)); // Varint32
    w.varint(armor_slots); // Varint64
    w.finish()
}

/// SetCommandsEnabled: bool.
pub fn set_commands_enabled_packet(enabled: bool) -> Vec<u8> {
    let mut w = pkt(PK_SET_COMMANDS_ENABLED);
    w.bool(enabled);
    w.finish()
}

/// SetDefaultGameType: varint gamemode (ID existed, builder did not).
pub fn set_default_game_type_packet(mode: i64) -> Vec<u8> {
    let mut w = pkt(PK_SET_DEFAULT_GAME_TYPE);
    w.varint(wire_i32(mode)); // Varint32
    w.finish()
}

/// SpawnExperienceOrb: vec3 position + varint amount.
pub fn spawn_experience_orb_packet(pos: Vec3, amount: i64) -> Vec<u8> {
    let mut w = pkt(PK_SPAWN_EXPERIENCE_ORB);
    w.vec3(pos.0, pos.1, pos.2);
    w.varint(wire_i32(amount)); // Varint32
    w.finish()
}

/// LevelSoundEvent (0x7B; ID existed, builder did not): varuint sound
/// id, vec3 position, varint extra data, string entity type, bool
/// baby mob, bool disable-relative-volume (gophertunnel p766 layout).
pub fn level_sound_event_packet(
    sound: u64,
    pos: Vec3,
    extra_data: i64,
    entity_type: &str,
    baby_mob: bool,
    disable_relative_volume: bool,
) -> Vec<u8> {
    let mut w = pkt(PK_LEVEL_SOUND_EVENT);
    w.varuint(wire_u32(sound)); // Varuint32
    w.vec3(pos.0, pos.1, pos.2);
    w.varint(wire_i32(extra_data)); // Varint32
    w.string(entity_type);
    w.bool(baby_mob);
    w.bool(disable_relative_volume);
    w.finish()
}

/// PlayerArmorDamage per gophertunnel v1.43.0 (protocol
/// 766) `PlayerArmourDamage.Marshal`: u8 bitset (bit0
/// helmet, bit1 chestplate, bit2 leggings, bit3 boots;
/// bit4 body has no slot in this signature), then one
/// varint32 damage per set bit, in slot order. The old
/// varuint-count + (u8 slot, LE u16 damage) pair form is
/// not the 766 wire layout: a client reads the count as
/// the bitset and desyncs (broken packet).
pub fn player_armor_damage_packet(damages: [Option<i64>; 4]) -> Vec<u8> {
    let mut w = pkt(PK_PLAYER_ARMOR_DAMAGE);
    let mut bitset = 0u8;
    for (slot, d) in damages.iter().enumerate() {
        if d.is_some() {
            bitset |= 1 << slot;
        }
    }
    w.u8(bitset);
    for d in damages.iter().flatten() {
        w.varint((*d).clamp(i32::MIN as i64, i32::MAX as i64));
    }
    w.finish()
}

/// AnvilDamage (BH-laneH fix): u8 damage amount FIRST, then
/// UBlockPos (varint x, varuint y, varint z) — gophertunnel
/// p766 AnvilDamage / PocketMine AnvilDamagePacket. The
/// lane1 form reversed the fields and used a signed pos.
pub fn anvil_damage_packet(pos: BlockPos, damage: u8) -> Vec<u8> {
    let mut w = pkt(PK_ANVIL_DAMAGE);
    w.u8(damage);
    w.block_pos(pos.0, pos.1, pos.2);
    w.finish()
}

/// ToastRequest: title + message strings.
pub fn toast_request_packet(title: &str, message: &str) -> Vec<u8> {
    let mut w = pkt(PK_TOAST_REQUEST);
    w.string(title);
    w.string(message);
    w.finish()
}

/// DeathInfo: cause string + varuint-counted death message strings.
pub fn death_info_packet(cause: &str, messages: &[String]) -> Vec<u8> {
    let mut w = pkt(PK_DEATH_INFO);
    w.string(cause);
    w.varuint(wire_u32(messages.len() as u64)); // Varuint32 slice count
    for m in messages {
        w.string(m);
    }
    w.finish()
}

/// Emote (both directions, BH-laneH fix): varuint64 runtime
/// id, string emote id, varuint32 emote length ticks, string
/// xuid, string platform id, u8 flags (gophertunnel v1.43.0
/// p766 Emote.Marshal; flags bit0 = server-side, bit1 =
/// mute-chat, see EMOTE_FLAG_*). The lane1 form omitted
/// length/xuid/platform, so the flags byte landed in the
/// length field and the packet ended three fields early.
/// Length is truncated to the Varuint32 field width (a
/// wider value emitted a 6+-byte varuint the client
/// rejects) and undefined flag bits are masked off, the
/// builder mirror of parse_emote's strict flag check.
pub fn emote_packet(
    runtime_id: u64,
    emote_id: &str,
    length_ticks: u64,
    flags: u8,
) -> Vec<u8> {
    let mut w = pkt(PK_EMOTE);
    w.varuint(runtime_id);
    w.string(emote_id);
    w.varuint(wire_u32(length_ticks)); // Varuint32
    w.string("");
    w.string("");
    w.u8(flags & (EMOTE_FLAG_SERVER_SIDE
                  | EMOTE_FLAG_MUTE_CHAT));
    w.finish()
}

/// NetworkStackLatency: LE i64 timestamp + bool needs-response.
/// Client echoes it back with needs-response=false.
pub fn network_stack_latency_packet(timestamp: i64, needs_response: bool) -> Vec<u8> {
    let mut w = pkt(PK_NETWORK_STACK_LATENCY);
    w.lei64(timestamp);
    w.bool(needs_response);
    w.finish()
}

/// ShowCredits status ids in 766 (gophertunnel v1.43.0
/// p766 `packet/show_credits.go` iota block).
pub const SHOW_CREDITS_START: i64 = 0;
pub const SHOW_CREDITS_END: i64 = 1;

/// ShowCredits: varuint64 runtime id + varint32 status
/// (SHOW_CREDITS_START / SHOW_CREDITS_END).
pub fn show_credits_packet(runtime_id: u64, status: i64) -> Vec<u8> {
    let mut w = pkt(PK_SHOW_CREDITS);
    w.varuint(runtime_id);
    w.varint(wire_i32(status)); // Varint32
    w.finish()
}

/// SetLastHurtBy (0x60): varint32 ENTITY TYPE the player
/// was last hurt by (gophertunnel v1.43.0 p766
/// `SetLastHurtBy.EntityType`), not an attacker unique id.
pub fn set_last_hurt_by_packet(entity_type: i64) -> Vec<u8> {
    let mut w = pkt(PK_SET_LAST_HURT_BY);
    w.varint(wire_i32(entity_type)); // Varint32
    w.finish()
}

/// ClientStartItemCooldown (0xB0): string cooldown CATEGORY
/// + varint32 duration ticks (gophertunnel v1.43.0 p766
/// `ClientStartItemCooldown`), not a raw item id.
pub fn player_start_item_cooldown_packet(category: &str, cooldown_ticks: i64) -> Vec<u8> {
    let mut w = pkt(PK_PLAYER_START_ITEM_COOLDOWN);
    w.string(category);
    w.varint(wire_i32(cooldown_ticks)); // Varint32
    w.finish()
}

// ---------------------------------------------------------------------------
// Parsers: reader helpers
// ---------------------------------------------------------------------------

fn err<T>(msg: &str) -> ParseResult<T> {
    Err(msg.to_string())
}
fn rd_u8(r: &mut Reader) -> ParseResult<u8> {
    r.u8().ok_or_else(|| "truncated u8".to_string())
}
fn rd_bool(r: &mut Reader) -> ParseResult<bool> {
    // Strict: p766 bools are one byte, 0 or 1. Any other byte
    // means the parse is already misaligned; accepting it as
    // `true` hid that desync until a later field garbled.
    match rd_u8(r)? {
        0 => Ok(false),
        1 => Ok(true),
        b => Err(format!("invalid bool byte {}", b)),
    }
}
/// No trailing bytes may remain in a standalone packet payload.
fn rd_finish(r: &Reader, what: &str) -> ParseResult<()> {
    // `at_end`, not `remaining() == 0`: a cursor left past the
    // buffer end (public field) saturates `remaining()` to 0
    // and would pass as exact consumption; it is corrupt.
    if !r.at_end() {
        return Err(format!(
            "{} trailing bytes in {}", r.remaining(), what));
    }
    Ok(())
}
fn rd_varuint32(r: &mut Reader) -> ParseResult<u32> {
    r.varuint32().ok_or_else(|| "truncated varuint32".to_string())
}
fn rd_varint32(r: &mut Reader) -> ParseResult<i32> {
    r.varint32().ok_or_else(|| "truncated varint32".to_string())
}
fn rd_varuint(r: &mut Reader) -> ParseResult<u64> {
    r.varuint().ok_or_else(|| "truncated varuint".to_string())
}
fn rd_varint(r: &mut Reader) -> ParseResult<i64> {
    r.varint().ok_or_else(|| "truncated varint".to_string())
}

/// Per-field varint width classification for protocol 766
/// (1.21.50), sourced from the vendored gophertunnel v1.43.0
/// (protocol/info.go: CurrentProtocol = 766) under
/// tools/gopath — not from field-name guessing.
///
/// Narrowed to the 32-bit readers below (wire Varint32 /
/// Varuint32, widened so struct field types do not change;
/// a 6-to-10-byte encoding is malformed and now rejected):
/// CommandOrigin.Origin; CommandRequest.Version;
/// PlayerAction.ActionType/BlockFace;
/// RequestChunkRadius.ChunkRadius/MaxChunkRadius;
/// PlayerHotBar.SelectedHotBarSlot; RequestAbility.Ability;
/// InventoryAction.SourceType/WindowID/SourceFlags/
/// InventorySlot; UseItem ActionType/TriggerType/BlockFace/
/// HotBarSlot/BlockRuntimeID/ClientPrediction;
/// UseItemOnEntity ActionType/HotBarSlot; ReleaseItem
/// ActionType/HotBarSlot; InventoryTransaction
/// LegacyRequestID + transaction-data type;
/// StackRequestSlotInfo.StackNetworkID;
/// ItemDescriptorCount.Count; stack actions (creative entry,
/// mine-block, beacon, recipe ids, grindstone cost,
/// ItemStackRequest.RequestID); PlayerAuthInput
/// InputMode/PlayMode/InteractionModel, embedded
/// LegacyRequestID, PlayerBlockAction.Action/Face;
/// Emote.EmoteLength. Shared inventory fields are narrowed
/// for every TxStyle: canonical encodings of the small
/// values those fields hold are unchanged, only overlong
/// 6-to-10-byte forms are rejected.
///
/// Kept 64-bit (wire Varint64 / Varuint64), annotated at
/// each call site: CommandOrigin.PlayerUniqueID, entity
/// runtime ids (Interact, PlayerAction, MobEquipment,
/// UseItemOnEntity, Emote), PlayerAuthInput.Tick and
/// ClientPredictedVehicle, MapInfoRequest.MapID.
///
/// Not narrowed (no 766 source): the cereal/legacy-only
/// branch fields and the V766 craft-action extra read for
/// source 100/99999, which gophertunnel 766 does not have
/// (99999 is InventoryActionSourceTODO, window id only) —
/// left byte-for-byte as-is pending a source, not guessed.
fn rd_varuint32_wide(r: &mut Reader) -> ParseResult<u64> {
    r.varuint32_wide()
        .ok_or_else(|| "truncated varuint32".to_string())
}
fn rd_varint32_wide(r: &mut Reader) -> ParseResult<i64> {
    r.varint32_wide()
        .ok_or_else(|| "truncated varint32".to_string())
}
/// PlayerAuthInput.InputData is a 65-bit bitset in 766
/// (PlayerAuthInputBitsetSize = 65; highest flag
/// InputFlagSneakCurrentRaw = bit 64), LEB128 like a
/// varuint but one bit wider than u64: at most 10 bytes,
/// the 10th carrying only bits 63..=64 (low bits <= 0x03,
/// no continuation). The old `rd_varuint` rejected any
/// packet with bit 64 set — a vanilla client sneaking
/// could lose the whole movement packet. Bit 64 has no
/// consumer and does not fit the u64 `flags` field, so it
/// is accepted and dropped; bits 0..=63 are exact.
/// Failure is atomic (`pos` restored), like the codec
/// readers.
fn rd_auth_flags(r: &mut Reader) -> ParseResult<u64> {
    let start = r.pos;
    let mut result: u64 = 0;
    for i in 0..10u32 {
        let Some(b) = r.u8() else {
            r.pos = start;
            return err("truncated auth-input flags");
        };
        let low = (b & 0x7F) as u64;
        if i == 9 && low > 0x03 {
            r.pos = start;
            return err("auth-input flags overflow 65 bits");
        }
        if i < 9 {
            result |= low << (i * 7);
        } else {
            result |= (low & 1) << 63; // bit 64 dropped
        }
        if b & 0x80 == 0 {
            return Ok(result);
        }
    }
    r.pos = start;
    err("auth-input flags overflow 65 bits")
}
fn rd_bytes<'a>(r: &mut Reader<'a>, n: usize) -> ParseResult<&'a [u8]> {
    if r.remaining() < n {
        return err("truncated bytes");
    }
    r.bytes(n).ok_or_else(|| "truncated bytes".to_string())
}
fn rd_string(r: &mut Reader) -> ParseResult<String> {
    // Delegate to the codec reader: the 766 string length is a
    // Varuint32 (max 5 bytes) and the body must be UTF-8. The
    // hand-rolled copy read a 64-bit length, so a 6-to-10-byte
    // length prefix — malformed in 766 — was silently accepted
    // for chat/command/filter/login strings. Failure is atomic.
    r.string().ok_or_else(|| "bad string".to_string())
}
fn rd_byte_string<'a>(r: &mut Reader<'a>) -> ParseResult<&'a [u8]> {
    // Same Varuint32 length bound as `rd_string` (codec
    // `bytes32`); the old 64-bit prefix accepted 6-to-10-byte
    // length encodings for item extra data / the login blob.
    r.bytes32().ok_or_else(|| "bad byte string".to_string())
}
fn rd_le16(r: &mut Reader) -> ParseResult<u16> {
    r.le16().ok_or_else(|| "truncated le16".to_string())
}
fn rd_lei16(r: &mut Reader) -> ParseResult<i16> {
    r.lei16().ok_or_else(|| "truncated lei16".to_string())
}
fn rd_lei32(r: &mut Reader) -> ParseResult<i32> {
    r.lei32().ok_or_else(|| "truncated lei32".to_string())
}
fn rd_lef32(r: &mut Reader) -> ParseResult<f32> {
    r.lef32().ok_or_else(|| "truncated lef32".to_string())
}
fn rd_block_pos(r: &mut Reader) -> ParseResult<BlockPos> {
    // Delegate to codec::block_pos: Varint32/Varuint32/Varint32
    // components (max 5 bytes each), failure atomic, and the
    // y component keeps its u32 bit pattern so a negative y
    // round-trips. The hand-rolled copy range-checked the
    // values but read 64-bit varints, accepting 6-to-10-byte
    // component encodings that are malformed in 766.
    r.block_pos()
        .ok_or_else(|| "bad block pos".to_string())
}
fn rd_signed_block_pos(r: &mut Reader) -> ParseResult<BlockPos> {
    r.signed_block_pos()
        .ok_or_else(|| "bad signed block pos".to_string())
}
fn rd_vec3(r: &mut Reader) -> ParseResult<Vec3> {
    let v = (rd_lef32(r)?, rd_lef32(r)?, rd_lef32(r)?);
    if !v.0.is_finite() || !v.1.is_finite() || !v.2.is_finite() {
        return err("non-finite vec3");
    }
    Ok(v)
}

/// Strictly validate stack extra data (gophertunnel p766
/// Reader.Item/ItemInstance) and return its LE-NBT compound,
/// if any: lei16 length 0 = no NBT; -1 + version byte 1 +
/// LE-NBT compound; then can-place and can-destroy as
/// u32-LE-count StringUTF (lei16 length) lists; then the
/// shield blocking tick (lei64) for shields only. Exact
/// consumption is required — trailing or truncated extra
/// data is a malformed packet, not something to discard.
/// The can-place/can-destroy lists are merged into the
/// returned compound (`CanPlaceOn`/`CanDestroy`, via
/// velors-command's item module, the single owner of that
/// compound) instead of being dropped, so a client-echoed
/// stack keeps its adventure lists for the writer and gates.
/// A positive length (pre-1.16 form gophertunnel tolerates)
/// is rejected: this server never writes it and accepting
/// two NBT framings invites desync. Bundle contents are
/// still NOT extracted (key unverified, BUNDLE_WIRE §5.0);
/// the compound rides back opaque in `ItemStack.nbt`, so a
/// filled bundle's NBT at least survives a wire round-trip
/// once a verified key is merged into it.
fn parse_stack_extra(extra: &[u8], is_shield: bool)
    -> ParseResult<Option<Vec<u8>>>
{
    if extra.len() < 2 {
        return err("truncated stack extra data");
    }
    let length = i16::from_le_bytes([extra[0], extra[1]]);
    let (nbt, mut pos) = match length {
        0 => (None, 2),
        -1 => {
            if extra.get(2) != Some(&1) {
                return err("bad stack extra data NBT version");
            }
            let end = velors_core::nbt::bedrock_le_compound_end(
                extra, 3)
                .map_err(|e| e.to_string())?;
            (Some(extra[3..end].to_vec()), end)
        }
        _ => return err("bad stack extra data NBT length"),
    };
    let mut block_lists: [Vec<String>; 2] = [Vec::new(), Vec::new()];
    for list in &mut block_lists {
        // can-place-on, then can-destroy
        if extra.len().saturating_sub(pos) < 4 {
            return err("truncated stack extra data lists");
        }
        let count = u32::from_le_bytes(
            [extra[pos], extra[pos + 1], extra[pos + 2], extra[pos + 3]]);
        pos += 4;
        if count > MAX_STACK_EXTRA_LIST_ENTRIES as u32 {
            return err("too many stack extra data list entries");
        }
        for _ in 0..count {
            if extra.len().saturating_sub(pos) < 2 {
                return err("truncated stack extra data string");
            }
            let ln = i16::from_le_bytes([extra[pos], extra[pos + 1]]);
            pos += 2;
            if ln < 0
                || extra.len().saturating_sub(pos) < ln as usize
            {
                return err("bad stack extra data string length");
            }
            let id = std::str::from_utf8(&extra[pos..pos + ln as usize])
                .map_err(|_| "invalid UTF-8 in stack extra data"
                    .to_string())?;
            list.push(id.to_owned());
            pos += ln as usize;
        }
    }
    if is_shield {
        if extra.len().saturating_sub(pos) < 8 {
            return err("truncated shield blocking tick");
        }
        pos += 8;
    }
    if pos != extra.len() {
        return Err(format!(
            "{} trailing bytes in stack extra data",
            extra.len() - pos));
    }
    // Stamp the wire lists into the compound (single owner:
    // velors-command's item module) so they survive the
    // round-trip instead of being validated and dropped.
    velors_command::item::bedrock_merge_stack_block_lists(
        nbt.as_deref(), &block_lists[0], &block_lists[1])
}

/// Wire-decoded stack. The extra-data envelope is strictly
/// validated and its LE-NBT compound preserved as `nbt`
/// (BUNDLE_WIRE §5.2 prerequisite); `bundle` still always
/// comes back `None` — the bundle-contents key/layout is
/// unverified (§5.0), so never fabricate contents from the
/// opaque compound. `block_runtime_id` stays cleared (the
/// writer recomputes the catalog form). An unknown network
/// id is an error, not a silently-vanishing stack.
fn stack_from_id(nid: i64, count: i32, meta: u32, stack_id: i64,
                 extra: &[u8]) -> ParseResult<Option<ItemStack>> {
    if nid == 0 {
        // Air still has to carry well-formed extra data
        // (the empty descriptor form writes EMPTY_EXTRA_DATA).
        parse_stack_extra(extra, false)?;
        return Ok(None);
    }
    let nid16 = i16::try_from(nid)
        .map_err(|_| format!("item network id {} out of range", nid))?;
    let name = registry().item_by_id.get(&nid16).cloned()
        .ok_or_else(|| format!("unknown item network id {}", nid))?;
    let nbt = parse_stack_extra(extra, name == "minecraft:shield")?;
    if count <= 0 {
        return Ok(None);
    }
    let mut stack = ItemStack::with_id(
        name, count, meta,
        if stack_id != 0 { stack_id } else { new_stack_id() });
    stack.nbt = nbt;
    Ok(Some(stack))
}

/// Single reader sequencing for every `StackWireForm`
/// (see `write_stack`): the forms differ only in the
/// network-id/block-runtime-id encodings, the stack-id
/// field (absent on plain, variant-prefixed on
/// DescriptorVariant), and whether a 0 network id is the
/// whole empty form (wrapper/plain) or a full zero
/// descriptor whose extra data `stack_from_id` still
/// validates (descriptor forms). Field order and error
/// behaviour are otherwise identical by construction.
fn read_stack(r: &mut Reader, form: StackWireForm)
    -> ParseResult<Option<ItemStack>>
{
    let nid = match form {
        StackWireForm::Descriptor
        | StackWireForm::DescriptorVariant =>
            rd_lei16(r)? as i64,
        StackWireForm::Wrapper | StackWireForm::Plain =>
            rd_varint32(r)? as i64,
    };
    if nid == 0
        && matches!(form, StackWireForm::Wrapper
                          | StackWireForm::Plain)
    {
        return Ok(None);
    }
    let count = rd_le16(r)? as i32;
    let meta = rd_varuint32(r)?;
    let sid = match form {
        StackWireForm::Plain => 0,
        StackWireForm::DescriptorVariant => {
            if rd_bool(r)? {
                let _variant = rd_varuint32(r)?;
                rd_varint32(r)? as i64
            } else {
                0
            }
        }
        StackWireForm::Wrapper | StackWireForm::Descriptor => {
            if rd_bool(r)? { rd_varint32(r)? as i64 } else { 0 }
        }
    };
    let _block_rt = match form {
        StackWireForm::Descriptor
        | StackWireForm::DescriptorVariant =>
            rd_varuint32(r)? as i64,
        StackWireForm::Wrapper | StackWireForm::Plain =>
            rd_varint32(r)? as i64,
    };
    let extra = rd_byte_string(r)?.to_vec();
    stack_from_id(nid, count, meta, sid, &extra)
}

pub fn read_item_wrapper(r: &mut Reader) -> ParseResult<Option<ItemStack>> {
    read_stack(r, StackWireForm::Wrapper)
}

pub fn read_item_descriptor(r: &mut Reader) -> ParseResult<Option<ItemStack>> {
    read_stack(r, StackWireForm::Descriptor)
}

/// NetworkItemStackDescriptor with stack-id variant (newer layout).
fn read_descriptor_variant(r: &mut Reader) -> ParseResult<Option<ItemStack>> {
    read_stack(r, StackWireForm::DescriptorVariant)
}

fn read_plain_stack(r: &mut Reader) -> ParseResult<Option<ItemStack>> {
    read_stack(r, StackWireForm::Plain)
}

// ---------------------------------------------------------------------------
// Parsers: login (JWT claims, offline — signatures not verified)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct LoginInfo {
    pub protocol: u32,
    pub username: String,
    pub uuid: [u8; 16],
    /// Xbox id claim ("xid"), if present.
    pub identity: Option<String>,
    /// WaterdogPE login extras (use_login_extras=true):
    /// the proxy forwards the authenticated player's
    /// XUID and real IP in the client-data JWT as
    /// Waterdog_XUID / Waterdog_IP, because downstream
    /// sees only the proxy's address and an offline
    /// chain. Parsed tolerantly (string or number);
    /// absent on a direct connection.
    pub waterdog_xuid: Option<String>,
    pub waterdog_ip: Option<String>,
    pub skin: SkinClaims,
    pub build_platform: i32,
}

pub fn uuid_to_string(u: &[u8; 16]) -> String {
    // One 36-byte allocation, written digit by digit: the
    // old form allocated a String per byte (16 `format!`s),
    // a Vec for them, five `join` Strings and the final
    // `format!` result for the same fixed-width output.
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(36);
    for (i, &b) in u.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn parse_uuid_str(s: &str) -> Option<[u8; 16]> {
    // Byte-wise, never str slicing: the identity/leguuid claim
    // is attacker-controlled, and a 32-byte string containing a
    // multibyte char made `&hex[i * 2..i * 2 + 2]` slice inside
    // that char and panic the login path.
    let mut digits = [0u8; 32];
    let mut n = 0usize;
    for b in s.bytes() {
        if b == b'-' {
            continue;
        }
        if n >= 32 || !b.is_ascii_hexdigit() {
            return None;
        }
        digits[n] = b;
        n += 1;
    }
    if n != 32 {
        return None;
    }
    let mut out = [0u8; 16];
    for i in 0..16 {
        out[i] = u8::from_str_radix(
            std::str::from_utf8(&digits[i * 2..i * 2 + 2]).ok()?,
            16,
        )
        .ok()?;
    }
    Some(out)
}

/// uuid5(NAMESPACE_OID, name), like Python uuid.uuid5.
pub fn uuid5_oid(name: &str) -> [u8; 16] {
    const OID_NS: [u8; 16] = [
        0x6b, 0xa7, 0xb8, 0x12, 0x9d, 0xad, 0x11, 0xd1, 0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4,
        0x30, 0xc8,
    ];
    let mut data = OID_NS.to_vec();
    data.extend_from_slice(name.as_bytes());
    let hash = sha1(&data);
    let mut out = [0u8; 16];
    out.copy_from_slice(&hash[..16]);
    out[6] = (out[6] & 0x0f) | 0x50;
    out[8] = (out[8] & 0x3f) | 0x80;
    out
}

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let tmp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = tmp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

pub fn base64_decode(s: &str) -> Vec<u8> {
    fn val(c: u8) -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    }
    // Pre-size to the decoded upper bound (3 bytes per 4
    // input chars): skin claims decode to 16-64 KiB here,
    // and growing from empty copied the buffer at every
    // doubling. The bound is proportionate to the input
    // already in memory, never an amplification of it.
    let mut out = Vec::with_capacity(s.len() / 4 * 3 + 3);
    let mut acc: u32 = 0;
    let mut nbits = 0;
    for c in s.bytes() {
        if c == b'=' {
            break;
        }
        if let Some(v) = val(c) {
            acc = (acc << 6) | v;
            nbits += 6;
            if nbits >= 8 {
                nbits -= 8;
                out.push((acc >> nbits) as u8);
            }
        }
    }
    out
}

// Login/auth JSON is parsed by the Velors JSON owner
// (datafix::json::parse_bedrock: strict, exact consumption, 64-deep cap
// against hostile tokens); the local duplicate parser is deleted.
type Json = velors_world::datafix::json::Json;

fn parse_json(text: &str) -> Option<Json> {
    velors_world::datafix::json::parse_bedrock(text)
}

fn decode_jwt_claims(token: &str) -> Option<Json> {
    let seg = token.split('.').nth(1)?;
    let raw = base64_decode(seg);
    parse_json(&String::from_utf8_lossy(&raw))
}

fn skin_claims_from_json(claims: &Json) -> SkinClaims {
    let s = |k: &str| claims.get(k).and_then(|v| v.as_bedrock_str()).unwrap_or_default();
    let i = |k: &str| claims.get(k).and_then(|v| v.as_bedrock_i64()).unwrap_or(0) as i32;
    let b = |k: &str| matches!(claims.get(k), Some(Json::Bool(true)));
    let known = [
        "SkinId", "PlayFabId", "SkinResourcePatch", "SkinData", "SkinImageWidth",
        "SkinImageHeight", "CapeData", "CapeImageWidth", "CapeImageHeight",
        "SkinGeometryData", "SkinGeometryDataEngineVersion", "SkinAnimationData",
        "CapeId", "ArmSize", "SkinColor", "DeviceOS", "PremiumSkin",
        "PersonaSkin", "CapeOnClassicSkin", "TrustedSkin", "OverrideSkin",
        "AnimatedImageData", "PersonaPieces", "PieceTintColors",
    ];
    let obj_s = |v: &Json, k: &str| {
        v.get(k).and_then(|x| x.as_bedrock_str()).unwrap_or_default()
    };
    let obj_i = |v: &Json, k: &str| {
        v.get(k).and_then(|x| x.as_bedrock_i64()).unwrap_or(0) as i32
    };
    let animations = match claims.get("AnimatedImageData") {
        Some(Json::Arr(items)) => items
            .iter()
            .map(|anim| SkinAnimationClaim {
                image_width: obj_i(anim, "ImageWidth"),
                image_height: obj_i(anim, "ImageHeight"),
                image_b64: obj_s(anim, "Image"),
                animation_type: obj_i(anim, "Type"),
                frames: match anim.get("Frames") {
                    Some(Json::Num(n)) => n.parse().unwrap_or(0.0),
                    _ => 0.0,
                },
                expression_type: obj_i(anim, "AnimationExpression"),
            })
            .collect(),
        _ => Vec::new(),
    };
    let persona_pieces = match claims.get("PersonaPieces") {
        Some(Json::Arr(items)) => items
            .iter()
            .map(|piece| PersonaPieceClaim {
                piece_id: obj_s(piece, "PieceId"),
                piece_type: obj_s(piece, "PieceType"),
                pack_id: obj_s(piece, "PackId"),
                is_default: matches!(piece.get("IsDefault"), Some(Json::Bool(true))),
                product_id: obj_s(piece, "ProductId"),
            })
            .collect(),
        _ => Vec::new(),
    };
    let piece_tint_colors = match claims.get("PieceTintColors") {
        Some(Json::Arr(items)) => items
            .iter()
            .map(|tint| PersonaPieceTintClaim {
                piece_type: obj_s(tint, "PieceType"),
                colors: match tint.get("Colors") {
                    Some(Json::Arr(colors)) => colors
                        .iter()
                        .filter_map(|c| c.as_bedrock_str())
                        .collect(),
                    _ => Vec::new(),
                },
            })
            .collect(),
        _ => Vec::new(),
    };
    let mut extra = Vec::new();
    if let Json::Obj(pairs) = claims {
        for (k, v) in pairs {
            let k = String::from_utf16_lossy(k);
            if !known.contains(&k.as_str()) {
                if let Some(sv) = v.as_bedrock_string_lossy() {
                    extra.push((k, sv));
                }
            }
        }
    }
    SkinClaims {
        skin_id: s("SkinId"),
        play_fab_id: s("PlayFabId"),
        skin_resource_patch: s("SkinResourcePatch"),
        skin_data_b64: s("SkinData"),
        skin_image_width: i("SkinImageWidth"),
        skin_image_height: i("SkinImageHeight"),
        cape_data_b64: s("CapeData"),
        cape_image_width: i("CapeImageWidth"),
        cape_image_height: i("CapeImageHeight"),
        skin_geometry_data: s("SkinGeometryData"),
        skin_geometry_data_engine_version: s("SkinGeometryDataEngineVersion"),
        skin_animation_data: s("SkinAnimationData"),
        cape_id: s("CapeId"),
        arm_size: s("ArmSize"),
        skin_color: s("SkinColor"),
        device_os: i("DeviceOS"),
        premium_skin: b("PremiumSkin"),
        persona_skin: b("PersonaSkin"),
        cape_on_classic_skin: b("CapeOnClassicSkin"),
        animations,
        persona_pieces,
        piece_tint_colors,
        extra,
    }
}

/// Parse Login payload (after packet id). Never fails: like Python, any
/// malformation falls back to username "Player" + offline uuid5.
pub fn parse_login(payload: &[u8]) -> LoginInfo {
    let mut info = LoginInfo {
        protocol: 0,
        username: "Player".into(),
        uuid: [0; 16],
        identity: None,
        waterdog_xuid: None,
        waterdog_ip: None,
        skin: SkinClaims::default(),
        build_platform: 0,
    };
    let mut player_uuid: Option<[u8; 16]> = None;
    if payload.len() >= 4 {
        info.protocol = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
        let mut r = Reader::new(&payload[4..]);
        if let Ok(blob) = rd_byte_string(&mut r) {
            if blob.len() >= 4 {
                // Compare before adding: `4 + auth_len` overflowed
                // usize on 32-bit targets for a hostile length
                // near u32::MAX (panic in debug, wrap in release
                // into a short in-bounds slice).
                let auth_len =
                    u32::from_le_bytes([blob[0], blob[1], blob[2], blob[3]]) as usize;
                if auth_len <= blob.len() - 4 {
                    let auth_text = String::from_utf8_lossy(&blob[4..4 + auth_len]);
                    if let Some(auth) = parse_json(&auth_text) {
                        // Real 1.21.50 clients send {"Token": "<jwt>"};
                        // older/offline clients send {"chain": [...]}.
                        // Python parse_login reads Token — match it, or
                        // the username/uuid silently fall back to
                        // "Player" (seen on the real-client screenshot).
                        let token = match auth.get("Token").and_then(|t| t.as_bedrock_str()) {
                            Some(t) if !t.is_empty() => Some(t.to_string()),
                            _ => match auth.get("chain") {
                                Some(Json::Arr(chain)) => chain
                                    .last()
                                    .and_then(|t| t.as_bedrock_str()),
                                _ => None,
                            },
                        };
                        if let Some(token) = token {
                            if let Some(claims) = decode_jwt_claims(&token) {
                                if let Some(name) =
                                    claims.get("xname").and_then(|v| v.as_bedrock_str())
                                {
                                    if !name.is_empty() {
                                        info.username = name;
                                    }
                                }
                                // Offline/chain clients (gophertunnel)
                                // carry extraData{displayName,identity}.
                                if info.username == "Player" {
                                    if let Some(extra) = claims.get("extraData") {
                                        if let Some(name) = extra
                                            .get("displayName")
                                            .and_then(|v| v.as_bedrock_str())
                                        {
                                            if !name.is_empty() {
                                                info.username = name;
                                            }
                                        }
                                        if player_uuid.is_none() {
                                            if let Some(id) = extra
                                                .get("identity")
                                                .and_then(|v| v.as_bedrock_str())
                                            {
                                                player_uuid = parse_uuid_str(&id);
                                            }
                                        }
                                    }
                                }
                                if let Some(leg) =
                                    claims.get("leguuid").and_then(|v| v.as_bedrock_str())
                                {
                                    player_uuid = parse_uuid_str(&leg);
                                }
                                if player_uuid.is_none() {
                                    if let Some(xid) =
                                        claims.get("xid").and_then(|v| v.as_bedrock_string_lossy())
                                    {
                                        player_uuid = Some(uuid5_oid(&xid));
                                        info.identity = Some(xid);
                                    }
                                } else {
                                    info.identity =
                                        claims.get("xid").and_then(|v| v.as_bedrock_string_lossy());
                                }
                            }
                        }
                    }
                    let rest = &blob[4 + auth_len..];
                    if rest.len() >= 4 {
                        let cd_len =
                            u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
                        if cd_len <= rest.len() - 4 {
                            let cd_text = String::from_utf8_lossy(&rest[4..4 + cd_len]);
                            if let Some(claims) = decode_jwt_claims(&cd_text) {
                                info.skin = skin_claims_from_json(&claims);
                                info.build_platform = info.skin.device_os;
                                // WaterdogPE login extras.
                                let extra_str = |k: &str| {
                                    claims.get(k)
                                        .and_then(|v| v.as_bedrock_string_lossy())
                                        .filter(|v| !v.is_empty())
                                };
                                info.waterdog_xuid =
                                    extra_str("Waterdog_XUID");
                                info.waterdog_ip =
                                    extra_str("Waterdog_IP");
                            }
                        }
                    }
                }
            }
        }
    }
    // Behind WaterdogPE the offline chain carries no
    // xid; the forwarded XUID is the stable identity,
    // so the same Xbox account keeps one uuid/player
    // record across proxy transfers instead of an
    // offline name hash. (Offline logins are already
    // unverified; a direct client spoofing the field
    // gains no more than spoofing its username.)
    if info.identity.is_none() {
        if let Some(xuid) = &info.waterdog_xuid {
            info.identity = Some(xuid.clone());
            if player_uuid.is_none() {
                player_uuid = Some(uuid5_oid(xuid));
            }
        }
    }
    info.uuid = player_uuid.unwrap_or_else(|| uuid5_oid(&format!("offline:{}", info.username)));
    info
}

pub fn parse_request_network_settings(payload: &[u8]) -> ParseResult<u32> {
    if payload.len() != 4 {
        return err("bad RequestNetworkSettings length");
    }
    Ok(u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]))
}

// ---------------------------------------------------------------------------
// Parsers: text / command / small client packets
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct TextMessage {
    pub text_type: u8,
    pub needs_translation: bool,
    pub source: Option<String>,
    pub message: String,
    /// Translation/popup/jukebox/tip parameters (types
    /// 2/3/4/5, gophertunnel p766 Text.Parameters:
    /// varuint32 count + strings, between Message and the
    /// tail strings). Empty for every other type and for
    /// the short form.
    pub parameters: Vec<String>,
    pub xbox_user_id: String,
    pub platform_chat_id: String,
    pub filtered_message: String,
}

/// Text type ids (gophertunnel v1.43.0 p766 `packet/text.go`):
/// Raw 0, Chat 1, Translation 2, Popup 3, JukeboxPopup 4,
/// Tip 5, System 6, Whisper 7, Announcement 8,
/// ObjectWhisper 9, Object 10, ObjectAnnouncement 11.
pub const TEXT_TYPE_TIP: u8 = 5;
pub const TEXT_TYPE_MAX: u8 = 11;

pub fn parse_text(payload: &[u8]) -> ParseResult<TextMessage> {
    let mut r = Reader::new(payload);
    let text_type = rd_u8(&mut r)?;
    // Only 0..=11 exist in 766; any other byte has no
    // defined SourceName/Parameters layout, so reject it
    // instead of guessing a message-only shape for it
    // (same strictness as parse_interact's action check).
    if text_type > TEXT_TYPE_MAX {
        return Err(format!("bad text type {}", text_type));
    }
    let needs_translation = rd_bool(&mut r)?;
    let source = if matches!(text_type, 1 | 7 | 8) {
        Some(rd_string(&mut r)?)
    } else {
        None
    };
    let message = rd_string(&mut r)?;
    // Types 2/3/4/5 (Translation/Popup/JukeboxPopup/Tip)
    // carry a Parameters slice here in 766
    // (gophertunnel Text.Marshal writes it for exactly
    // those four; Tip was missing here, so a real Tip
    // packet's count was misread as the XUID length and
    // the packet garbled/rejected). Short form (nothing
    // after Message) stays tolerated like the optional
    // tails below; a present slice must be exact. Each
    // string costs >=1 byte, so a count past the
    // remaining bytes is truncated, never an allocation
    // size.
    let parameters = if matches!(text_type, 2 | 3 | 4 | 5)
        && r.remaining() > 0
    {
        let count = rd_varuint32(&mut r)? as usize;
        if count > r.remaining() {
            return err("truncated Text parameters");
        }
        let mut parameters = Vec::new();
        for _ in 0..count {
            parameters.push(rd_string(&mut r)?);
        }
        parameters
    } else {
        Vec::new()
    };
    // Optional tail strings: absent is fine (older layout),
    // present-but-malformed is an error, not an empty string.
    let tail = |r: &mut Reader| -> ParseResult<String> {
        if r.remaining() > 0 {
            rd_string(r)
        } else {
            Ok(String::new())
        }
    };
    let xbox_user_id = tail(&mut r)?;
    let platform_chat_id = tail(&mut r)?;
    let filtered_message = tail(&mut r)?;
    rd_finish(&r, "Text")?;
    Ok(TextMessage {
        text_type,
        needs_translation,
        source,
        message,
        parameters,
        xbox_user_id,
        platform_chat_id,
        filtered_message,
    })
}

#[derive(Clone, Debug)]
pub struct CommandOrigin {
    /// Verbatim bytes, echo back in CommandOutput.
    pub raw: Vec<u8>,
    pub origin: u64,
    pub uuid: [u8; 16],
    pub request_id: String,
    pub player_unique_id: Option<i64>,
}

/// CommandOrigin ids (gophertunnel v1.43.0 p766
/// `protocol/command.go`): the gapless iota block
/// Player 0, Block 1, MinecartBlock 2, DevConsole 3,
/// Test 4, AutomationPlayer 5, ClientAutomation 6,
/// DedicatedServer 7, Entity 8, Virtual 9,
/// GameArgument 10, EntityServer 11, Precompiled 12,
/// GameDirectorEntityServer 13, Script 14, Executor 15.
pub const COMMAND_ORIGIN_PLAYER: u64 = 0;
pub const COMMAND_ORIGIN_DEV_CONSOLE: u64 = 3;
pub const COMMAND_ORIGIN_TEST: u64 = 4;
/// Last CommandOrigin id in 766 (Executor).
pub const COMMAND_ORIGIN_EXECUTOR: u64 = 15;

/// Returns (origin, new_pos).
pub fn parse_command_origin(buf: &[u8], pos: usize) -> ParseResult<(CommandOrigin, usize)> {
    let mut r = Reader::new(buf);
    r.pos = pos;
    let origin = rd_varuint32_wide(&mut r)?;
    // Strict 766: only 0..=15 exist (see the const block
    // above). Reject a phantom origin up front instead of
    // guessing its layout — whether a PlayerUniqueID
    // follows is defined only for DevConsole/Test, so a
    // guessed shape could desync the CommandRequest tail
    // and echo a bogus origin back in CommandOutput (same
    // strictness as parse_text's type range and
    // parse_interact's action check).
    if origin > COMMAND_ORIGIN_EXECUTOR {
        return Err(format!("bad CommandOrigin origin {}", origin));
    }
    let uuid_bytes = rd_bytes(&mut r, 16)?;
    let mut uuid = [0u8; 16];
    uuid.copy_from_slice(uuid_bytes);
    let request_id = rd_string(&mut r)?;
    let player_unique_id = if origin == COMMAND_ORIGIN_DEV_CONSOLE
        || origin == COMMAND_ORIGIN_TEST
    {
        Some(rd_varint(&mut r)?) // Varint64 in 766 (CommandOrigin.PlayerUniqueID)
    } else {
        None
    };
    Ok((
        CommandOrigin { raw: buf[pos..r.pos].to_vec(), origin, uuid, request_id, player_unique_id },
        r.pos,
    ))
}

#[derive(Clone, Debug)]
pub struct CommandRequest {
    pub command: String,
    pub origin: CommandOrigin,
    /// 766 tail after CommandOrigin (gophertunnel
    /// CommandRequest.Internal / .Version): bool +
    /// varint32. A real client always sends both, so
    /// rejecting them as trailing bytes dropped every
    /// slash command sent as CommandRequest. The short
    /// form (origin is the last field) stays tolerated
    /// as `false` / 0; a partial tail is an error.
    pub internal: bool,
    pub version: i64,
}

pub fn parse_command_request(payload: &[u8]) -> ParseResult<CommandRequest> {
    let mut r = Reader::new(payload);
    let command = rd_string(&mut r)?;
    let (origin, pos) = parse_command_origin(payload, r.pos)?;
    r.pos = pos;
    let (internal, version) = if r.remaining() > 0 {
        let internal = rd_bool(&mut r)?;
        let version = rd_varint32_wide(&mut r)?;
        (internal, version)
    } else {
        (false, 0)
    };
    rd_finish(&r, "CommandRequest")?;
    Ok(CommandRequest { command, origin, internal, version })
}

#[derive(Clone, Debug)]
pub struct Interact {
    pub action: u8,
    pub target_runtime_id: u64,
    pub position: Option<Vec3>,
}

/// Interact action ids (gophertunnel v1.43.0 p766
/// `packet/interact.go`): LeaveVehicle 3, MouseOverEntity 4,
/// NPCOpen 5, OpenInventory 6.
pub const INTERACT_LEAVE_VEHICLE: u8 = 3;
pub const INTERACT_MOUSE_OVER_ENTITY: u8 = 4;
pub const INTERACT_NPC_OPEN: u8 = 5;
pub const INTERACT_OPEN_INVENTORY: u8 = 6;

pub fn parse_interact(payload: &[u8]) -> ParseResult<Interact> {
    let mut r = Reader::new(payload);
    let action = rd_u8(&mut r)?;
    // Only 3..=6 exist in 766 (gophertunnel's const block
    // skips 1 and 2 with blanks); any other byte is not a
    // position-less interact a real client sends, so reject
    // it instead of handing callers a phantom action.
    if !matches!(
        action,
        INTERACT_LEAVE_VEHICLE
            | INTERACT_MOUSE_OVER_ENTITY
            | INTERACT_NPC_OPEN
            | INTERACT_OPEN_INVENTORY
    ) {
        return Err(format!("bad interact action {}", action));
    }
    let target_runtime_id = rd_varuint(&mut r)?; // Varuint64 in 766 (Interact.TargetEntityRuntimeID)
    // Position is on the wire ONLY for LeaveVehicle /
    // MouseOverEntity (gophertunnel Interact.Marshal writes
    // the Vec3 under exactly that condition). The old
    // length-only check accepted a position-less leave /
    // mouse-over (desync hidden, dismount with no spawn
    // position) and a 12-byte tail on NPCOpen /
    // OpenInventory, which no 766 client sends.
    let position = if matches!(
        action,
        INTERACT_LEAVE_VEHICLE | INTERACT_MOUSE_OVER_ENTITY
    ) {
        Some(rd_vec3(&mut r)?)
    } else {
        None
    };
    rd_finish(&r, "Interact")?;
    Ok(Interact { action, target_runtime_id, position })
}

#[derive(Clone, Debug)]
pub struct PlayerAction {
    pub runtime_id: u64,
    pub action: i64,
    pub block_pos: BlockPos,
    pub result_pos: BlockPos,
    pub face: i64,
}

pub const ACTION_START_BREAK: i64 = 0;
pub const ACTION_ABORT_BREAK: i64 = 1;
pub const ACTION_STOP_BREAK: i64 = 2;
pub const ACTION_DIMENSION_CHANGE_ACK: i64 = 14;
pub const ACTION_CREATIVE_DESTROY_BLOCK: i64 = 13;
pub const ACTION_CRACK_BLOCK: i64 = 18;
/// 25 is PlayerActionStartBuildingBlock (gophertunnel player.go),
/// not an interact action; it carries no position in auth-input
/// block actions. Kept under the old name for compatibility.
pub const ACTION_START_BUILDING_BLOCK: i64 = 25;
pub const ACTION_INTERACT_BLOCK: i64 = ACTION_START_BUILDING_BLOCK;
pub const ACTION_PREDICT_DESTROY_BLOCK: i64 = 26;
pub const ACTION_CONTINUE_DESTROY_BLOCK: i64 = 27;
pub const ACTION_START_ITEM_USE_ON: i64 = 28;
pub const ACTION_STOP_ITEM_USE_ON: i64 = 29;
/// Last PlayerAction id in 766: gophertunnel v1.43.0
/// `protocol/player.go` iota block runs
/// PlayerActionStartBreak (0) ..=
/// PlayerActionStartUsingItem (37), 38 values, no gaps.
pub const ACTION_START_USING_ITEM: i64 = 37;
/// Block actions that carry block_pos + face in PlayerAuthInput
/// (gophertunnel protocol.PlayerBlockAction.Marshal); every other
/// action is a bare varint with no payload.
pub fn block_action_has_pos(action: i64) -> bool {
    matches!(action,
        ACTION_START_BREAK | ACTION_ABORT_BREAK | ACTION_CRACK_BLOCK
        | ACTION_PREDICT_DESTROY_BLOCK | ACTION_CONTINUE_DESTROY_BLOCK)
}

pub fn parse_player_action(payload: &[u8]) -> ParseResult<PlayerAction> {
    let mut r = Reader::new(payload);
    let out = PlayerAction {
        runtime_id: rd_varuint(&mut r)?, // Varuint64 in 766 (PlayerAction.EntityRuntimeID)
        action: rd_varint32_wide(&mut r)?,
        block_pos: rd_block_pos(&mut r)?,
        result_pos: rd_block_pos(&mut r)?,
        face: rd_varint32_wide(&mut r)?,
    };
    // Strict 766 (gophertunnel v1.43.0 protocol/player.go):
    // action ids are the gapless iota block 0..=37
    // (PlayerActionStartBreak..=PlayerActionStartUsingItem).
    // Accepting any other varint32 handed callers a phantom
    // action no 766 client sends (same strictness as
    // parse_text's type range, parse_interact's action
    // check and parse_request_ability's id range). Face is
    // deliberately NOT range-checked: the vendored source
    // defines no face enum for this packet, so no range is
    // invented here.
    if !(ACTION_START_BREAK..=ACTION_START_USING_ITEM)
        .contains(&out.action)
    {
        return Err(format!(
            "bad PlayerAction action {}", out.action));
    }
    rd_finish(&r, "PlayerAction")?;
    Ok(out)
}

#[derive(Clone, Debug)]
pub struct ContainerClose {
    pub window_id: u8,
    pub window_type: u8,
    pub server_initiated: Option<bool>,
}

/// Last ContainerType id in 766 (Crafter); Inventory is
/// -1, i.e. 255 as the wire byte (gophertunnel v1.43.0
/// p766 `protocol/container.go`: ContainerTypeInventory
/// = iota-1, then Container 0 ..= Crafter 36).
pub const WINDOW_TYPE_CRAFTER: u8 = 36;

pub fn parse_container_close(payload: &[u8]) -> ParseResult<ContainerClose> {
    let mut r = Reader::new(payload);
    let window_id = rd_u8(&mut r)?;
    let window_type = rd_u8(&mut r)?;
    // Strict 766: only Inventory (255) and 0..=36 exist
    // (see WINDOW_TYPE_CRAFTER). Accepting any other byte
    // handed the close handler a phantom container type
    // no 766 client sends (same strictness as
    // parse_interact's action check). WindowID itself is
    // NOT range-checked: the vendored source defines no
    // window-id enum for this packet, so no range is
    // invented here.
    if window_type != WINDOW_TYPE_INVENTORY as u8
        && window_type > WINDOW_TYPE_CRAFTER
    {
        return Err(format!(
            "bad ContainerClose window type {}", window_type));
    }
    let server_initiated = if r.remaining() > 0 { Some(rd_bool(&mut r)?) } else { None };
    rd_finish(&r, "ContainerClose")?;
    Ok(ContainerClose { window_id, window_type, server_initiated })
}

/// RequestChunkRadius (0x45) in 766 is TWO varint32s
/// (gophertunnel RequestChunkRadius.ChunkRadius +
/// .MaxChunkRadius). The old single-field parse rejected
/// the real client's MaxChunkRadius as trailing bytes,
/// so server.rs dropped the request and never answered
/// with chunks/PLAYER_SPAWN. `max_chunk_radius` is
/// `None` only for the short form (tests/integration
/// fixtures); a present field is width-validated and
/// trailing bytes still error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestChunkRadius {
    pub chunk_radius: i64,
    pub max_chunk_radius: Option<i64>,
}

pub fn parse_request_chunk_radius_full(
    payload: &[u8],
) -> ParseResult<RequestChunkRadius> {
    let mut r = Reader::new(payload);
    let chunk_radius = rd_varint32_wide(&mut r)?;
    let max_chunk_radius = if r.remaining() > 0 {
        Some(rd_varint32_wide(&mut r)?)
    } else {
        None
    };
    rd_finish(&r, "RequestChunkRadius")?;
    Ok(RequestChunkRadius { chunk_radius, max_chunk_radius })
}

/// Compatibility wrapper: existing callers (server.rs)
/// take the requested radius as `i64`; the signature is
/// unchanged so this fix stays inside packets.rs. The
/// integrator can switch to the `_full` form to clamp
/// against MaxChunkRadius as well.
pub fn parse_request_chunk_radius(payload: &[u8]) -> ParseResult<i64> {
    Ok(parse_request_chunk_radius_full(payload)?.chunk_radius)
}

#[derive(Clone, Debug)]
pub struct MobEquipment {
    pub runtime_id: u64,
    pub item: Option<ItemStack>,
    pub inv_slot: u8,
    pub hotbar_slot: u8,
    pub window_id: Option<u8>,
}

pub fn parse_mob_equipment(payload: &[u8]) -> ParseResult<MobEquipment> {
    let mut r = Reader::new(payload);
    let runtime_id = rd_varuint(&mut r)?; // Varuint64 in 766 (MobEquipment.EntityRuntimeID)
    let item = read_item_wrapper(&mut r)?;
    let inv_slot = rd_u8(&mut r)?;
    let hotbar_slot = rd_u8(&mut r)?;
    let window_id = if r.remaining() > 0 { Some(rd_u8(&mut r)?) } else { None };
    rd_finish(&r, "MobEquipment")?;
    Ok(MobEquipment { runtime_id, item, inv_slot, hotbar_slot, window_id })
}

#[derive(Clone, Debug)]
pub struct PlayerHotbar {
    pub selected_slot: u64,
    pub window_id: Option<u8>,
    pub select: Option<bool>,
}

pub fn parse_player_hotbar(payload: &[u8]) -> ParseResult<PlayerHotbar> {
    let mut r = Reader::new(payload);
    let selected_slot = rd_varuint32_wide(&mut r)?;
    let window_id = if r.remaining() > 0 { Some(rd_u8(&mut r)?) } else { None };
    let select = if r.remaining() > 0 { Some(rd_bool(&mut r)?) } else { None };
    rd_finish(&r, "PlayerHotbar")?;
    Ok(PlayerHotbar { selected_slot, window_id, select })
}

#[derive(Clone, Debug)]
pub struct RequestAbility {
    pub ability_id: i64,
    pub value_type: u8,
    pub bool_value: bool,
    pub float_value: f32,
}

pub fn parse_request_ability(payload: &[u8]) -> ParseResult<RequestAbility> {
    let mut r = Reader::new(payload);
    let out = RequestAbility {
        ability_id: rd_varint32_wide(&mut r)?,
        value_type: rd_u8(&mut r)?,
        bool_value: rd_bool(&mut r)?,
        float_value: rd_lef32(&mut r)?,
    };
    // Strict 766 (gophertunnel v1.43.0): AbilityValue's type
    // byte is 1 (bool) or 2 (float32) — reader.go
    // AbilityValue InvalidValues anything else — and
    // protocol/ability.go defines ability ids
    // 0..=AbilityPrivilegedBuilder (18) before AbilityCount.
    // Accepting a phantom type/id handed callers a request
    // no 766 client sends (same strictness as parse_text's
    // type range and parse_interact's action check).
    if !matches!(out.value_type, 1 | 2) {
        return Err(format!(
            "bad RequestAbility value type {}", out.value_type));
    }
    if !(0..=ABILITY_PRIVILEGED_BUILDER as i64)
        .contains(&out.ability_id)
    {
        return Err(format!(
            "bad RequestAbility ability id {}", out.ability_id));
    }
    if !out.float_value.is_finite() {
        return err("non-finite RequestAbility value");
    }
    rd_finish(&r, "RequestAbility")?;
    Ok(out)
}

#[derive(Clone, Debug)]
pub struct BlockPickRequest {
    pub block_pos: BlockPos,
    pub add_user_data: Option<bool>,
    pub hotbar_slot: Option<u8>,
}

pub fn parse_block_pick_request(payload: &[u8]) -> ParseResult<BlockPickRequest> {
    let mut r = Reader::new(payload);
    // Signed BlockPos (gophertunnel protocol.BlockPos): all
    // three components zigzag. The unsigned-y form is
    // BlockCoordinates/UBlockPos, used by the standalone
    // PlayerAction / InventoryTransaction packets only.
    let block_pos = rd_signed_block_pos(&mut r)?;
    let add_user_data = if r.remaining() > 0 { Some(rd_bool(&mut r)?) } else { None };
    let hotbar_slot = if r.remaining() > 0 { Some(rd_u8(&mut r)?) } else { None };
    rd_finish(&r, "BlockPickRequest")?;
    Ok(BlockPickRequest { block_pos, add_user_data, hotbar_slot })
}

// ---------------------------------------------------------------------------
// Parsers: InventoryTransaction (766 + cereal/legacy fallbacks)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum TxStyle {
    V766,
    Cereal,
    Legacy,
    Auth, // inside PlayerAuthInput: like 766, no craft-action field
}

/// InventoryTransaction data enum ids in 766
/// (gophertunnel v1.43.0 p766 `protocol/inventory.go`):
/// UseItemAction ClickBlock 0, ClickAir 1, BreakBlock 2;
/// TriggerType Unknown 0, PlayerInput 1,
/// SimulationTick 2; ClientPrediction Failure 0,
/// Success 1; UseItemOnEntityAction Interact 0,
/// Attack 1; ReleaseItemAction Release 0, Consume 1.
/// Each block is a gapless iota run with no further ids.
pub const USE_ITEM_ACTION_CLICK_BLOCK: i64 = 0;
pub const USE_ITEM_ACTION_BREAK_BLOCK: i64 = 2;
pub const TRIGGER_TYPE_SIMULATION_TICK: u64 = 2;
/// CompletedUsingItem.UseMethod (protocol 766).
pub const USE_METHOD_SHOOT: i32 = 5;
pub const CLIENT_PREDICTION_SUCCESS: u64 = 1;
pub const USE_ON_ENTITY_ACTION_ATTACK: u64 = 1;
pub const RELEASE_ITEM_ACTION_CONSUME: i64 = 1;

#[derive(Clone, Debug)]
pub struct InventoryAction {
    pub source: u64,
    pub window: Option<i64>,
    pub flags: Option<u64>,
    pub slot: u64,
    pub old_item: Option<ItemStack>,
    pub new_item: Option<ItemStack>,
}

#[derive(Clone, Debug)]
pub struct UseItemData {
    pub action: i64,
    pub trigger: u64,
    pub block_pos: BlockPos,
    pub face: i64,
    pub hotbar_slot: i64,
    pub held: Option<ItemStack>,
    pub player_pos: Vec3,
    pub click_pos: Vec3,
    pub block_runtime: u64,
    pub prediction: u64,
}

#[derive(Clone, Debug)]
pub struct ReleaseItemData {
    pub action: i64,
    pub hotbar_slot: i64,
    pub held: Option<ItemStack>,
    pub head_pos: Vec3,
}

#[derive(Clone, Debug)]
pub struct UseOnEntityData {
    pub runtime_id: u64,
    pub action: u64,
    pub hotbar_slot: i64,
    pub held: Option<ItemStack>,
    pub player_pos: Vec3,
    pub click_pos: Vec3,
}

#[derive(Clone, Debug)]
pub enum TransactionData {
    UseItem(UseItemData),
    UseOnEntity(UseOnEntityData),
    Release(ReleaseItemData),
}

#[derive(Clone, Debug)]
pub struct InventoryTransaction {
    pub request_id: i64,
    pub changed_slots: Vec<(u8, Vec<u8>)>,
    pub transaction_type: u64,
    pub actions: Vec<InventoryAction>,
    pub data: Option<TransactionData>,
    /// "766" | "cereal" | "legacy" — layout that matched.
    pub style: &'static str,
}

/// Legacy changed-slots are present only for request ids
/// below -1 that are even. A real client click sends
/// request_id = -1 with NO changed-slots block; reading one
/// anyway consumed the transaction type/actions as slots and
/// corrupted the packet (bow draw and flint-and-steel portal
/// lighting died on parse). Odd ids below -1 likewise carry
/// no block.
fn legacy_slots_present(request_id: i64) -> bool {
    request_id < -1 && request_id & 1 == 0
}

fn read_changed_slots(r: &mut Reader) -> ParseResult<Vec<(u8, Vec<u8>)>> {
    let count = rd_varuint32(r)?;
    if count > 64 {
        return err("too many changed-slot containers");
    }
    let mut changed = Vec::new();
    for _ in 0..count {
        let container = rd_u8(r)?;
        let slot_count = rd_varuint32(r)?;
        if slot_count > 256 {
            return err("too many changed slots");
        }
        let slots = rd_bytes(r, slot_count as usize)?.to_vec();
        changed.push((container, slots));
    }
    Ok(changed)
}

fn read_inventory_action(r: &mut Reader, style: TxStyle) -> ParseResult<InventoryAction> {
    let source = rd_varuint32_wide(r)?;
    if !matches!(source, 0 | 1 | 2 | 3 | 100 | 99999) {
        return Err(format!("bad inventory action source {}", source));
    }
    let mut window: Option<i64> = None;
    let mut flags: Option<u64> = None;
    match style {
        TxStyle::Cereal => {
            if rd_u8(r)? != 1 {
                return err("cereal window optional marker");
            }
            if rd_u8(r)? != 0 {
                window = Some(rd_u8(r)? as i8 as i64);
            }
            if rd_u8(r)? != 1 {
                return err("cereal flags optional marker");
            }
            if rd_u8(r)? != 0 {
                flags = Some(rd_varuint(r)?); // cereal-only: no 766 source, not narrowed
            }
        }
        TxStyle::Legacy => {
            if source == 0 || source == 99999 {
                window = Some(rd_u8(r)? as i8 as i64);
            } else if source == 2 {
                flags = Some(rd_varuint(r)?); // legacy-only: no 766 source, not narrowed
            }
        }
        TxStyle::V766 | TxStyle::Auth => {
            if source == 0 || source == 99999 {
                window = Some(rd_varint32_wide(r)?);
            } else if source == 2 {
                flags = Some(rd_varuint32_wide(r)?);
            }
            if style == TxStyle::V766 && (source == 100 || source == 99999) {
                let _craft_action = rd_varuint(r)?; // no 766 source (see classification note), not narrowed
            }
        }
    }
    let slot = rd_varuint32_wide(r)?;
    if slot > 1024 {
        return err("inventory action slot out of range");
    }
    let (old_item, new_item) = match style {
        TxStyle::Cereal => (read_descriptor_variant(r)?, read_descriptor_variant(r)?),
        TxStyle::Legacy => (read_item_descriptor(r)?, read_item_descriptor(r)?),
        _ => (read_item_wrapper(r)?, read_item_wrapper(r)?),
    };
    Ok(InventoryAction { source, window, flags, slot, old_item, new_item })
}

fn read_inventory_actions(r: &mut Reader, style: TxStyle) -> ParseResult<Vec<InventoryAction>> {
    let count = rd_varuint32(r)?;
    if count > 128 {
        return err("too many inventory actions");
    }
    let mut actions = Vec::new();
    for _ in 0..count {
        actions.push(read_inventory_action(r, style)?);
    }
    Ok(actions)
}

fn read_use_item_data(
    r: &mut Reader,
    style: TxStyle,
    signed_pos: bool,
) -> ParseResult<UseItemData> {
    let data = if style == TxStyle::Cereal {
        let action = rd_varint(r)?; // cereal-only: no 766 source, not narrowed
        let trigger = rd_u8(r)? as u64;
        let block_pos = rd_signed_block_pos(r)?;
        let face = rd_u8(r)? as i64;
        let hotbar_slot = rd_varint(r)?; // cereal-only: no 766 source, not narrowed
        let held = read_descriptor_variant(r)?;
        let player_pos = rd_vec3(r)?;
        let click_pos = rd_vec3(r)?;
        let block_runtime = rd_varuint(r)?; // cereal-only: no 766 source, not narrowed
        let prediction = rd_u8(r)? as u64;
        let _cooldown = rd_u8(r)?;
        UseItemData {
            action, trigger, block_pos, face, hotbar_slot, held, player_pos, click_pos,
            block_runtime, prediction,
        }
    } else {
        let action = rd_varuint32_wide(r)? as i64;
        let trigger = rd_varuint32_wide(r)?;
        // Inside PlayerAuthInput the position is a signed
        // BlockPos (gophertunnel PlayerInventoryAction);
        // the standalone InventoryTransaction packet uses
        // UBlockPos (unsigned y). Reading the auth form as
        // unsigned doubled y (64 -> 128, 3 -> 6): mining
        // and placing targeted air above the real block,
        // so no break events, sounds or drops ever fired.
        let block_pos = if signed_pos {
            rd_signed_block_pos(r)?
        } else {
            rd_block_pos(r)?
        };
        let face = rd_varint32_wide(r)?;
        let hotbar_slot = rd_varint32_wide(r)?;
        let held = if style == TxStyle::Legacy {
            read_item_descriptor(r)?
        } else {
            read_item_wrapper(r)?
        };
        let player_pos = rd_vec3(r)?;
        let click_pos = rd_vec3(r)?;
        let block_runtime = rd_varuint32_wide(r)?;
        let prediction = rd_varuint32_wide(r)?;
        UseItemData {
            action, trigger, block_pos, face, hotbar_slot, held, player_pos, click_pos,
            block_runtime, prediction,
        }
    };
    // Strict 766 (see the const block above): action
    // 0..=2, trigger 0..=2, prediction 0..=1. The old
    // action check also admitted 3, which no 766
    // client sends, and trigger/prediction were
    // unchecked phantoms (same strictness as
    // parse_interact's action check). The cereal
    // fallback keeps its previous wider action bound
    // (0..=3): it has no 766 source, so its enums are
    // not narrowed beyond what was already checked.
    if style == TxStyle::Cereal
        && !matches!(data.action, 0 | 1 | 2 | 3)
    {
        return Err(format!("bad use-item action {}", data.action));
    }
    if style != TxStyle::Cereal {
        if !(USE_ITEM_ACTION_CLICK_BLOCK
             ..=USE_ITEM_ACTION_BREAK_BLOCK)
            .contains(&data.action)
        {
            return Err(format!(
                "bad use-item action {}", data.action));
        }
        if data.trigger > TRIGGER_TYPE_SIMULATION_TICK {
            return Err(format!(
                "bad use-item trigger {}", data.trigger));
        }
        if data.prediction > CLIENT_PREDICTION_SUCCESS {
            return Err(format!(
                "bad use-item prediction {}",
                data.prediction));
        }
    }
    if !(-1..=5).contains(&data.face) {
        return Err(format!("bad use-item face {}", data.face));
    }
    if !(-1..=8).contains(&data.hotbar_slot) {
        return Err(format!("bad use-item hotbar slot {}", data.hotbar_slot));
    }
    Ok(data)
}

fn read_release_data(r: &mut Reader, style: TxStyle) -> ParseResult<ReleaseItemData> {
    let (action, hotbar_slot, held) = if style == TxStyle::Cereal {
        (rd_varint(r)?, rd_varint(r)?, read_descriptor_variant(r)?) // cereal-only: no 766 source, not narrowed
    } else {
        (rd_varuint32_wide(r)? as i64, rd_varint32_wide(r)?, read_item_wrapper(r)?)
    };
    let head_pos = rd_vec3(r)?;
    // Strict 766: only Release 0 / Consume 1 exist
    // (see the const block above); a phantom action
    // is rejected instead of handed to the handler.
    // Cereal keeps its wider read (no 766 source).
    if style != TxStyle::Cereal
        && !(0..=RELEASE_ITEM_ACTION_CONSUME)
            .contains(&action)
    {
        return Err(format!(
            "bad release-item action {}", action));
    }
    Ok(ReleaseItemData { action, hotbar_slot, held, head_pos })
}

fn read_use_on_entity_data(r: &mut Reader, style: TxStyle) -> ParseResult<UseOnEntityData> {
    let runtime_id = rd_varuint(r)?; // Varuint64 in 766 (UseItemOnEntity.TargetEntityRuntimeID)
    let action = rd_varuint32_wide(r)?;
    let hotbar_slot = rd_varint32_wide(r)?;
    let held = if style == TxStyle::Cereal {
        read_descriptor_variant(r)?
    } else {
        read_item_wrapper(r)?
    };
    let player_pos = rd_vec3(r)?;
    let click_pos = rd_vec3(r)?;
    // Strict 766: only Interact 0 / Attack 1 exist
    // (see the const block above); a phantom action
    // must not reach the handler as a real attack or
    // interact. Cereal keeps its wider read (no 766
    // source).
    if style != TxStyle::Cereal
        && action > USE_ON_ENTITY_ACTION_ATTACK
    {
        return Err(format!(
            "bad use-on-entity action {}", action));
    }
    Ok(UseOnEntityData { runtime_id, action, hotbar_slot, held, player_pos, click_pos })
}

/// Tries the 766 layout first, then cereal/legacy; a candidate must
/// consume the payload exactly (Python parse_inventory_transaction).
pub fn parse_inventory_transaction(payload: &[u8]) -> ParseResult<InventoryTransaction> {
    let mut errors = Vec::new();
    for (style, style_name) in [
        (TxStyle::V766, "766"),
        (TxStyle::Cereal, "cereal"),
        (TxStyle::Legacy, "legacy"),
    ] {
        match parse_inventory_transaction_style(payload, style, style_name) {
            Ok(tx) => return Ok(tx),
            Err(e) => errors.push(format!("{}: {}", style_name, e)),
        }
    }
    Err(errors.join("; "))
}

fn parse_inventory_transaction_style(
    payload: &[u8],
    style: TxStyle,
    style_name: &'static str,
) -> ParseResult<InventoryTransaction> {
    let mut r = Reader::new(payload);
    let request_id = rd_varint32_wide(&mut r)?;
    let mut changed_slots: Vec<(u8, Vec<u8>)> = Vec::new();
    let (transaction_type, actions) = match style {
        TxStyle::Cereal => {
            if rd_u8(&mut r)? != 0 {
                changed_slots = read_changed_slots(&mut r)?;
            }
            if rd_u8(&mut r)? != 1 {
                return err("cereal transaction-type marker");
            }
            let tr_type = rd_varuint(&mut r)?; // cereal-only: no 766 source, not narrowed
            if rd_u8(&mut r)? != 1 {
                return err("cereal transaction-data marker");
            }
            let actions = read_inventory_actions(&mut r, TxStyle::Cereal)?;
            (tr_type, actions)
        }
        TxStyle::Legacy => {
            if rd_u8(&mut r)? != 0 {
                let count = rd_varuint32(&mut r)?;
                if count > 64 {
                    return err("too many changed-slot containers");
                }
                for _ in 0..count {
                    let _window = rd_varuint(&mut r)?; // legacy-only: no 766 source, not narrowed
                    let slot_count = rd_varuint32(&mut r)?;
                    if slot_count > 256 {
                        return err("too many changed slots");
                    }
                    let _ = rd_bytes(&mut r, slot_count as usize)?;
                }
            }
            let tr_type = rd_varuint(&mut r)?; // legacy-only: no 766 source, not narrowed
            let actions = read_inventory_actions(&mut r, TxStyle::Legacy)?;
            (tr_type, actions)
        }
        _ => {
            if legacy_slots_present(request_id) {
                changed_slots = read_changed_slots(&mut r)?;
            }
            let tr_type = rd_varuint32_wide(&mut r)?;
            let actions = read_inventory_actions(&mut r, TxStyle::V766)?;
            (tr_type, actions)
        }
    };
    if transaction_type > 4 {
        return Err(format!("bad transaction type {}", transaction_type));
    }
    let data = match transaction_type {
        2 => Some(TransactionData::UseItem(read_use_item_data(
            &mut r, style, style == TxStyle::Cereal)?)),
        3 => Some(TransactionData::UseOnEntity(read_use_on_entity_data(&mut r, style)?)),
        4 => Some(TransactionData::Release(read_release_data(&mut r, style)?)),
        _ => None,
    };
    if r.remaining() != 0 {
        return Err(format!("{} trailing bytes ({})", r.remaining(), style_name));
    }
    Ok(InventoryTransaction {
        request_id,
        changed_slots,
        transaction_type,
        actions,
        data,
        style: style_name,
    })
}

// ---------------------------------------------------------------------------
// Parsers: ItemStackRequest actions
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlotInfo {
    pub container_id: u8,
    pub slot: u8,
    pub stack_id: i64,
    /// Raw dynamic container id bytes, when present (Python skips them).
    pub dynamic_id: Option<[u8; 4]>,
}

pub fn read_slot_info(r: &mut Reader) -> ParseResult<SlotInfo> {
    let container_id = rd_u8(r)?;
    let has_dynamic = rd_bool(r)?;
    let dynamic_id = if has_dynamic {
        let b = rd_bytes(r, 4)?;
        Some([b[0], b[1], b[2], b[3]])
    } else {
        None
    };
    let slot = rd_u8(r)?;
    let stack_id = rd_varint32_wide(r)?;
    Ok(SlotInfo { container_id, slot, stack_id, dynamic_id })
}

pub fn stack_action_name(raw_type: u8) -> &'static str {
    match raw_type {
        0 => "take", 1 => "place", 2 => "swap", 3 => "drop", 4 => "destroy",
        5 => "consume", 6 => "create_result", 7 => "place_in_container",
        8 => "take_from_container", 9 => "lab_combine", 10 => "beacon_payment",
        11 => "mine_block", 12 => "craft_recipe", 13 => "craft_recipe_auto",
        14 => "creative_create", 15 => "craft_recipe_optional", 16 => "grindstone",
        17 => "loom", 18 => "deprecated_crafting", 19 => "deprecated_results",
        _ => "unknown",
    }
}

#[derive(Clone, Debug)]
pub enum StackAction {
    /// take / place / place_in_container / take_from_container (0,1,7,8)
    Move { raw_type: u8, count: u8, src: SlotInfo, dst: SlotInfo },
    Swap { src: SlotInfo, dst: SlotInfo },
    Drop { count: u8, src: SlotInfo, randomly: bool },
    /// destroy (4) / consume (5)
    Destroy { raw_type: u8, count: u8, src: SlotInfo },
    CreativeCreate { entry_id: u64, repetitions: u8 },
    MineBlock { hotbar_slot: i64, durability: i64, stack_id: i64 },
    /// Actions Python parses only to skip (crafting/lab/beacon/...).
    Noop { raw_type: u8 },
}

impl StackAction {
    pub fn raw_type(&self) -> u8 {
        match self {
            StackAction::Move { raw_type, .. } => *raw_type,
            StackAction::Swap { .. } => 2,
            StackAction::Drop { .. } => 3,
            StackAction::Destroy { raw_type, .. } => *raw_type,
            StackAction::CreativeCreate { .. } => 14,
            StackAction::MineBlock { .. } => 11,
            StackAction::Noop { raw_type } => *raw_type,
        }
    }
}

/// One ingredient descriptor from a craft_recipe_auto action
/// (gophertunnel ItemDescriptorCount: descriptor + varint count).
#[derive(Clone, Debug, PartialEq)]
pub struct RecipeIngredient {
    /// Resolved item name for default/deferred descriptors.
    pub name: Option<String>,
    pub meta: i32,
    pub count: i64,
}

/// Station / recipe-book stack actions with their data preserved
/// (0.7.0). `StackAction` keeps collapsing these to Noop for the
/// existing inventory path (its shape is matched exhaustively in
/// inventory.rs); the data rides alongside in `StackRequestEx` /
/// `PlayerAuthInput::craft_actions` for the server station and
/// recipe-book handlers. Field order per gophertunnel
/// protocol/item_stack.go — note grindstone is
/// recipe, number-of-crafts byte, cost varint (the old parse had
/// cost/byte swapped, desyncing the packet), and the auto-craft
/// ingredient list is varuint-length (FuncSlice), not a byte.
#[derive(Clone, Debug, PartialEq)]
pub enum CraftStackAction {
    /// 6 create_result: results slot index.
    CreateResult { result_slot: u8 },
    /// 10 beacon_payment: selected primary/secondary effects.
    BeaconPayment { primary: i64, secondary: i64 },
    /// 12 craft_recipe: recipe-book click / enchanting option.
    CraftRecipe { recipe_network_id: u64, number_of_crafts: u8 },
    /// 13 craft_recipe_auto: shift-click recipe-book craft.
    CraftRecipeAuto {
        recipe_network_id: u64,
        number_of_crafts: u8,
        times_crafted: u8,
        ingredients: Vec<RecipeIngredient>,
    },
    /// 15 craft_recipe_optional: anvil / cartography rename;
    /// filter_string_index indexes StackRequest::filter_strings.
    CraftRecipeOptional {
        recipe_network_id: u64,
        filter_string_index: i32,
    },
    /// 16 grindstone.
    CraftGrindstone {
        recipe_network_id: u64,
        number_of_crafts: u8,
        cost: i64,
    },
    /// 17 loom: pattern identifier.
    CraftLoom { pattern: String, times_crafted: u8 },
}
impl CraftStackAction {
    pub fn raw_type(&self) -> u8 {
        match self {
            Self::CreateResult { .. } => 6,
            Self::BeaconPayment { .. } => 10,
            Self::CraftRecipe { .. } => 12,
            Self::CraftRecipeAuto { .. } => 13,
            Self::CraftRecipeOptional { .. } => 15,
            Self::CraftGrindstone { .. } => 16,
            Self::CraftLoom { .. } => 17,
        }
    }
    pub fn recipe_network_id(&self) -> Option<u64> {
        match self {
            Self::CraftRecipe { recipe_network_id, .. }
            | Self::CraftRecipeAuto { recipe_network_id, .. }
            | Self::CraftRecipeOptional { recipe_network_id, .. }
            | Self::CraftGrindstone { recipe_network_id, .. } =>
                Some(*recipe_network_id),
            _ => None,
        }
    }
}

fn read_recipe_ingredient(r: &mut Reader)
    -> ParseResult<RecipeIngredient>
{
    let dtype = rd_u8(r)?;
    let (name, meta) = match dtype {
        1 => {
            // DefaultItemDescriptor: lei16 network id, lei16 meta
            // (meta absent when id == 0).
            let nid = rd_lei16(r)?;
            let meta = if nid != 0 {
                rd_lei16(r)? as i32
            } else {
                0
            };
            (registry().item_by_id.get(&nid).cloned(), meta)
        }
        2 => {
            let expr = rd_string(r)?;
            let _version = rd_u8(r)?;
            (Some(expr), 0)
        }
        3 | 5 => (Some(rd_string(r)?), 0),
        4 => {
            let name = rd_string(r)?;
            let meta = rd_lei16(r)? as i32;
            (Some(name), meta)
        }
        0 => (None, 0), // invalid descriptor: no payload
        other => return Err(format!(
            "unknown item descriptor type {}", other)),
    };
    let count = rd_varint32_wide(r)?;
    Ok(RecipeIngredient { name, meta, count })
}

pub fn read_stack_action(r: &mut Reader) -> ParseResult<StackAction> {
    Ok(read_stack_action_ex(r)?.0)
}

/// Like `read_stack_action`, also returning the preserved
/// station/recipe-book data when the action carries any.
pub fn read_stack_action_ex(r: &mut Reader)
    -> ParseResult<(StackAction, Option<CraftStackAction>)>
{
    let action_type = rd_u8(r)?;
    let mut craft = None;
    let action = match action_type {
        0 | 1 | 7 | 8 => {
            let count = rd_u8(r)?;
            let src = read_slot_info(r)?;
            let dst = read_slot_info(r)?;
            StackAction::Move { raw_type: action_type, count, src, dst }
        }
        2 => {
            let src = read_slot_info(r)?;
            let dst = read_slot_info(r)?;
            StackAction::Swap { src, dst }
        }
        3 => {
            let count = rd_u8(r)?;
            let src = read_slot_info(r)?;
            let randomly = rd_bool(r)?;
            StackAction::Drop { count, src, randomly }
        }
        4 | 5 => {
            let count = rd_u8(r)?;
            let src = read_slot_info(r)?;
            StackAction::Destroy { raw_type: action_type, count, src }
        }
        14 => {
            let entry_id = rd_varuint32_wide(r)?;
            let repetitions = rd_u8(r)?;
            StackAction::CreativeCreate { entry_id, repetitions }
        }
        11 => StackAction::MineBlock {
            hotbar_slot: rd_varint32_wide(r)?,
            durability: rd_varint32_wide(r)?,
            stack_id: rd_varint32_wide(r)?,
        },
        9 | 18 => StackAction::Noop { raw_type: action_type },
        6 => {
            craft = Some(CraftStackAction::CreateResult {
                result_slot: rd_u8(r)? });
            StackAction::Noop { raw_type: action_type }
        }
        10 => {
            craft = Some(CraftStackAction::BeaconPayment {
                primary: rd_varint32_wide(r)?,
                secondary: rd_varint32_wide(r)?,
            });
            StackAction::Noop { raw_type: action_type }
        }
        12 => {
            craft = Some(CraftStackAction::CraftRecipe {
                recipe_network_id: rd_varuint32_wide(r)?,
                number_of_crafts: rd_u8(r)?,
            });
            StackAction::Noop { raw_type: action_type }
        }
        13 => {
            let recipe_network_id = rd_varuint32_wide(r)?;
            let number_of_crafts = rd_u8(r)?;
            let times_crafted = rd_u8(r)?;
            let count = rd_varuint32(r)?; // FuncSlice length
            if count > 64 {
                return err("too many auto-craft ingredients");
            }
            let mut ingredients = Vec::new();
            for _ in 0..count {
                ingredients.push(read_recipe_ingredient(r)?);
            }
            craft = Some(CraftStackAction::CraftRecipeAuto {
                recipe_network_id, number_of_crafts,
                times_crafted, ingredients,
            });
            StackAction::Noop { raw_type: action_type }
        }
        15 => {
            craft = Some(CraftStackAction::CraftRecipeOptional {
                recipe_network_id: rd_varuint32_wide(r)?,
                filter_string_index: rd_lei32(r)?,
            });
            StackAction::Noop { raw_type: action_type }
        }
        16 => {
            // gophertunnel order: recipe, crafts byte, cost varint.
            let recipe_network_id = rd_varuint32_wide(r)?;
            let number_of_crafts = rd_u8(r)?;
            let cost = rd_varint32_wide(r)?;
            craft = Some(CraftStackAction::CraftGrindstone {
                recipe_network_id, number_of_crafts, cost });
            StackAction::Noop { raw_type: action_type }
        }
        17 => {
            craft = Some(CraftStackAction::CraftLoom {
                pattern: rd_string(r)?,
                times_crafted: rd_u8(r)?,
            });
            StackAction::Noop { raw_type: action_type }
        }
        19 => {
            let results = rd_varuint32(r)?;
            if results > 128 {
                return err("too many deprecated results");
            }
            for _ in 0..results {
                let _ = read_plain_stack(r)?;
            }
            let _iterations = rd_u8(r)?;
            StackAction::Noop { raw_type: action_type }
        }
        _ => return Err(format!("unsupported stack action {}", action_type)),
    };
    Ok((action, craft))
}

#[derive(Clone, Debug)]
pub struct StackRequest {
    pub request_id: i64,
    pub actions: Vec<StackAction>,
    pub filter_strings: Vec<String>,
    pub filter_cause: i32,
}

/// A stack request plus its preserved station/recipe-book actions.
#[derive(Clone, Debug)]
pub struct StackRequestEx {
    pub request: StackRequest,
    pub craft_actions: Vec<CraftStackAction>,
}

pub fn read_stack_request(r: &mut Reader) -> ParseResult<StackRequest> {
    Ok(read_stack_request_ex(r)?.request)
}
pub fn read_stack_request_ex(r: &mut Reader)
    -> ParseResult<StackRequestEx>
{
    let request_id = rd_varint32_wide(r)?;
    let action_count = rd_varuint32(r)?;
    if action_count > 128 {
        return err("too many stack actions");
    }
    let mut actions = Vec::new();
    let mut craft_actions = Vec::new();
    for _ in 0..action_count {
        let (action, craft) = read_stack_action_ex(r)?;
        actions.push(action);
        if let Some(craft) = craft {
            craft_actions.push(craft);
        }
    }
    let filter_count = rd_varuint32(r)?;
    if filter_count > 64 {
        return err("too many filter strings");
    }
    let mut filter_strings = Vec::new();
    for _ in 0..filter_count {
        filter_strings.push(rd_string(r)?);
    }
    let filter_cause = rd_lei32(r)?;
    Ok(StackRequestEx {
        request: StackRequest {
            request_id, actions, filter_strings, filter_cause },
        craft_actions,
    })
}

/// Standalone ItemStackRequest packet payload: varuint count + requests.
pub fn parse_item_stack_request(payload: &[u8]) -> ParseResult<Vec<StackRequest>> {
    Ok(parse_item_stack_request_ex(payload)?
        .into_iter().map(|r| r.request).collect())
}
/// Like `parse_item_stack_request`, preserving craft/station data.
pub fn parse_item_stack_request_ex(payload: &[u8])
    -> ParseResult<Vec<StackRequestEx>>
{
    let mut r = Reader::new(payload);
    let count = rd_varuint32(&mut r)?;
    if count > 128 {
        return err("too many item stack requests");
    }
    let mut requests = Vec::new();
    for _ in 0..count {
        requests.push(read_stack_request_ex(&mut r)?);
    }
    rd_finish(&r, "ItemStackRequest")?;
    Ok(requests)
}

// ---------------------------------------------------------------------------
// Parsers: PlayerAuthInput
// ---------------------------------------------------------------------------

pub const FLAG_ASCEND: u32 = 0;
pub const FLAG_DESCEND: u32 = 1;
pub const FLAG_JUMP_DOWN: u32 = 3;
pub const FLAG_SPRINT_DOWN: u32 = 4;
pub const FLAG_JUMPING: u32 = 6;
pub const FLAG_SNEAKING: u32 = 8;
pub const FLAG_SNEAK_DOWN: u32 = 9;
pub const FLAG_UP: u32 = 10;
pub const FLAG_DOWN: u32 = 11;
pub const FLAG_LEFT: u32 = 12;
pub const FLAG_RIGHT: u32 = 13;
pub const FLAG_UP_LEFT: u32 = 14;
pub const FLAG_UP_RIGHT: u32 = 15;
pub const FLAG_WANT_UP: u32 = 16;
pub const FLAG_WANT_DOWN: u32 = 17;
pub const FLAG_START_SPRINTING: u32 = 25;
pub const FLAG_STOP_SPRINTING: u32 = 26;
pub const FLAG_START_SNEAKING: u32 = 27;
pub const FLAG_STOP_SNEAKING: u32 = 28;
pub const FLAG_START_JUMPING: u32 = 31;
pub const FLAG_PERFORM_ITEM_INTERACTION: u32 = 34;
pub const FLAG_PERFORM_BLOCK_ACTIONS: u32 = 35;
pub const FLAG_PERFORM_ITEM_STACK_REQUEST: u32 = 36;
pub const FLAG_HANDLED_TELEPORT: u32 = 37;
pub const FLAG_START_FLYING: u32 = 42;
pub const FLAG_STOP_FLYING: u32 = 43;
pub const FLAG_IN_CLIENT_PREDICTED_VEHICLE: u32 = 45;
pub const FLAG_DOWN_LEFT: u32 = 51;
pub const FLAG_DOWN_RIGHT: u32 = 52;

/// PlayerAuthInput mode ids (gophertunnel v1.43.0 p766
/// `packet/player_auth_input.go`): InputMode is the
/// iota+1 block Mouse 1, Touch 2, GamePad 3,
/// MotionController 4 (no 0); PlayMode is Normal 0
/// ..= ExitLevelLivingRoom 8, with NumModes 9 a count
/// sentinel, not a mode; InteractionModel is Touch 0,
/// Crosshair 1, Classic 2.
pub const INPUT_MODE_MOUSE: u64 = 1;
pub const INPUT_MODE_MOTION_CONTROLLER: u64 = 4;
pub const PLAY_MODE_NORMAL: u64 = 0;
pub const PLAY_MODE_EXIT_LEVEL_LIVING_ROOM: u64 = 8;
pub const INTERACTION_MODEL_TOUCH: u64 = 0;
pub const INTERACTION_MODEL_CLASSIC: u64 = 2;

pub fn auth_flag(flags: u64, bit: u32) -> bool {
    // `1u64 << bit` panics for bit >= 64; an out-of-range bit
    // is simply never set.
    bit < 64 && flags & (1u64 << bit) != 0
}

#[derive(Clone, Debug)]
pub struct ItemInteraction {
    pub request_id: i64,
    pub changed_slots: Vec<(u8, Vec<u8>)>,
    pub actions: Vec<InventoryAction>,
    pub data: UseItemData,
}

#[derive(Clone, Copy, Debug)]
pub struct BlockAction {
    pub action: i64,
    pub block_pos: BlockPos,
    pub face: i64,
}

#[derive(Clone, Debug)]
pub struct PlayerAuthInput {
    pub pitch: f32,
    pub yaw: f32,
    pub head_yaw: f32,
    /// Eye position.
    pub position: Vec3,
    pub move_vec: (f32, f32),
    pub flags: u64,
    pub input_mode: u64,
    pub play_mode: u64,
    pub interaction_mode: u64,
    pub interact_rotation: (f32, f32),
    pub tick: u64,
    pub delta: Vec3,
    pub item_interaction: Option<ItemInteraction>,
    pub item_stack_request: Option<StackRequest>,
    /// Station/recipe-book data from the embedded stack request
    /// (craft_recipe id, loom pattern, ...), preserved 0.7.0 so
    /// auth-input station actions are no longer lost as Noop.
    pub craft_actions: Vec<CraftStackAction>,
    pub block_actions: Vec<BlockAction>,
    /// Set when the optional tail failed to parse; movement fields are
    /// still valid (Python behaviour).
    pub tail_error: Option<String>,
}

struct AuthTail {
    item_interaction: Option<ItemInteraction>,
    item_stack_request: Option<StackRequest>,
    craft_actions: Vec<CraftStackAction>,
    block_actions: Vec<BlockAction>,
}

fn parse_auth_tail(
    payload: &[u8],
    start: usize,
    flags: u64,
    style: TxStyle,
) -> ParseResult<AuthTail> {
    let mut r = Reader::new(payload);
    r.pos = start;
    let mut out = AuthTail {
        item_interaction: None,
        item_stack_request: None,
        craft_actions: Vec::new(),
        block_actions: Vec::new(),
    };
    if auth_flag(flags, FLAG_PERFORM_ITEM_INTERACTION) {
        let request_id = rd_varint32_wide(&mut r)?;
        let changed_slots = if legacy_slots_present(request_id) {
            read_changed_slots(&mut r)?
        } else {
            Vec::new()
        };
        let actions = read_inventory_actions(&mut r, TxStyle::Auth)?;
        let data = read_use_item_data(&mut r, style, true)?;
        out.item_interaction = Some(ItemInteraction { request_id, changed_slots, actions, data });
    }
    if auth_flag(flags, FLAG_PERFORM_ITEM_STACK_REQUEST) {
        let ex = read_stack_request_ex(&mut r)?;
        out.craft_actions = ex.craft_actions;
        out.item_stack_request = Some(ex.request);
    }
    if auth_flag(flags, FLAG_PERFORM_BLOCK_ACTIONS) {
        let count = rd_varint32(&mut r)?;
        if !(0..=64).contains(&count) {
            return err("bad block action count");
        }
        for _ in 0..count {
            let action = rd_varint32_wide(&mut r)?;
            // Strict 766 (gophertunnel v1.43.0
            // protocol/player.go): PlayerBlockAction.Action
            // is one of the gapless PlayerAction iota block
            // 0..=37, same range parse_player_action
            // enforces. A phantom id fails the tail only
            // (tail_error; movement fields stay valid),
            // never reaching the block-action handler as a
            // bare no-payload action.
            if !(ACTION_START_BREAK..=ACTION_START_USING_ITEM)
                .contains(&action)
            {
                return Err(format!(
                    "bad auth-input block action {}", action));
            }
            // Every PlayerBlockAction on the wire carries
            // Action + BlockPos + Face (gophertunnel
            // protocol.PlayerBlockAction marshals all three
            // unconditionally), whatever the action id.
            // Skipping pos/face for non-break actions
            // desynced the tail: the next action id was read
            // from a position coordinate and the face from
            // garbage ("bad block action face 27/33/55" in
            // EXBY's phone log 2026-12-19), discarding the
            // whole tail including item interactions.
            // BlockPos is signed on all three components
            // (PocketMine CommonTypes::getBlockPosition
            // reads three signed varints); the unsigned-y
            // UBlockPos belongs to the standalone
            // PlayerAction packet. Reading auth actions as
            // unsigned doubled y, so attack_block always
            // hit air: no crack/break LevelEvents, no
            // digging sound, no drop.
            let block_pos = rd_signed_block_pos(&mut r)?;
            let face = rd_varint32_wide(&mut r)?;
            if block_action_has_pos(action)
                && !(0..=5).contains(&face)
            {
                return Err(format!("bad block action face {}", face));
            }
            out.block_actions.push(BlockAction { action, block_pos, face });
        }
    }
    if auth_flag(flags, FLAG_IN_CLIENT_PREDICTED_VEHICLE) {
        let _ = rd_bytes(&mut r, 8)?; // vehicle rotation vec2
        let _vehicle_id = rd_varint(&mut r)?; // Varint64 in 766 (ClientPredictedVehicle)
    }
    // analog move (2f) + camera orientation (3f) + raw move
    // (2f): exactly 28 bytes in p766, or absent in the short
    // form. Anything else is a desync, not a longer tail.
    if !matches!(r.remaining(), 0 | 28) {
        return err("bad auth-input tail length");
    }
    if r.remaining() == 28 {
        for _ in 0..7 {
            if !rd_lef32(&mut r)?.is_finite() {
                return err("non-finite auth-input tail float");
            }
        }
    }
    Ok(out)
}

/// PlayerAuthInput (766). A tail that fails to parse never loses the
/// movement fields; see tail_error.
pub fn parse_player_auth_input(payload: &[u8]) -> ParseResult<PlayerAuthInput> {
    let mut r = Reader::new(payload);
    let pitch = rd_lef32(&mut r)?;
    let yaw = rd_lef32(&mut r)?;
    let position = (rd_lef32(&mut r)?, rd_lef32(&mut r)?, rd_lef32(&mut r)?);
    let move_vec = (rd_lef32(&mut r)?, rd_lef32(&mut r)?);
    let head_yaw = rd_lef32(&mut r)?;
    let flags = rd_auth_flags(&mut r)?;
    let input_mode = rd_varuint32_wide(&mut r)?;
    let play_mode = rd_varuint32_wide(&mut r)?;
    let interaction_mode = rd_varuint32_wide(&mut r)?;
    let interact_rotation = (rd_lef32(&mut r)?, rd_lef32(&mut r)?);
    let tick = rd_varuint(&mut r)?; // Varuint64 in 766 (PlayerAuthInput.Tick)
    let delta = (rd_lef32(&mut r)?, rd_lef32(&mut r)?, rd_lef32(&mut r)?);
    // Strict 766 (see the mode consts above): InputMode
    // 1..=4 (0 does not exist), PlayMode 0..=8 (9 is the
    // NumModes sentinel), InteractionModel 0..=2.
    // Accepting a phantom mode handed callers an input
    // shape no 766 client sends (same strictness as
    // parse_text's type range and parse_interact's
    // action check).
    if !(INPUT_MODE_MOUSE..=INPUT_MODE_MOTION_CONTROLLER)
        .contains(&input_mode)
    {
        return Err(format!(
            "bad PlayerAuthInput input mode {}", input_mode));
    }
    if play_mode > PLAY_MODE_EXIT_LEVEL_LIVING_ROOM {
        return Err(format!(
            "bad PlayerAuthInput play mode {}", play_mode));
    }
    if interaction_mode > INTERACTION_MODEL_CLASSIC {
        return Err(format!(
            "bad PlayerAuthInput interaction model {}",
            interaction_mode));
    }
    if ![pitch, yaw, head_yaw, position.0, position.1, position.2,
         move_vec.0, move_vec.1, interact_rotation.0,
         interact_rotation.1, delta.0, delta.1, delta.2]
        .iter().all(|v| v.is_finite())
    {
        return err("non-finite PlayerAuthInput float");
    }
    let mut result = PlayerAuthInput {
        pitch,
        yaw,
        head_yaw,
        position,
        move_vec,
        flags,
        input_mode,
        play_mode,
        interaction_mode,
        interact_rotation,
        tick,
        delta,
        item_interaction: None,
        item_stack_request: None,
        craft_actions: Vec::new(),
        block_actions: Vec::new(),
        tail_error: None,
    };
    let tail_flags = (1u64 << FLAG_PERFORM_ITEM_INTERACTION)
        | (1u64 << FLAG_PERFORM_BLOCK_ACTIONS)
        | (1u64 << FLAG_PERFORM_ITEM_STACK_REQUEST)
        | (1u64 << FLAG_IN_CLIENT_PREDICTED_VEHICLE);
    if r.remaining() > 0 || flags & tail_flags != 0 {
        let mut errors = Vec::new();
        let mut parsed = false;
        for (style, name) in [(TxStyle::V766, "766"), (TxStyle::Cereal, "cereal")] {
            match parse_auth_tail(payload, r.pos, flags, style) {
                Ok(tail) => {
                    result.item_interaction = tail.item_interaction;
                    result.item_stack_request = tail.item_stack_request;
                    result.craft_actions = tail.craft_actions;
                    result.block_actions = tail.block_actions;
                    result.tail_error = None;
                    parsed = true;
                    break;
                }
                Err(e) => errors.push(format!("{}: {}", name, e)),
            }
        }
        if !parsed {
            result.tail_error = Some(errors.join("; "));
        }
    }
    Ok(result)
}


// ---------------------------------------------------------------------------
// BH-lane1 parsers for clientbound packets the client already sends
// (previously fell through server.rs dispatch unhandled).
// ---------------------------------------------------------------------------

/// ClientCacheStatus (0x81): sent once at login, bool enabled.
pub fn parse_client_cache_status(payload: &[u8]) -> ParseResult<bool> {
    let mut r = Reader::new(payload);
    let enabled = rd_bool(&mut r)?;
    rd_finish(&r, "ClientCacheStatus")?;
    Ok(enabled)
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActorPickRequest {
    pub actor_unique_id: i64,
    pub hotbar_slot: u8,
    pub with_data: bool,
}

/// ActorPickRequest (0x23, middle-click pick entity,
/// BH-laneH fix): LE i64 unique id (NOT varint) + u8 hotbar
/// slot + bool with-data (gophertunnel p766
/// ActorPickRequest). The lane1 varint read garbled every
/// real pick request.
pub fn parse_actor_pick_request(payload: &[u8]) -> ParseResult<ActorPickRequest> {
    let mut r = Reader::new(payload);
    let out = ActorPickRequest {
        actor_unique_id: r.lei64()
            .ok_or_else(|| "truncated actor pick id".to_string())?,
        hotbar_slot: rd_u8(&mut r)?,
        // Optional in the short form; present-but-invalid
        // (non-0/1) is an error, not silently `false`.
        with_data: if r.remaining() > 0 {
            rd_bool(&mut r)?
        } else {
            false
        },
    };
    rd_finish(&r, "ActorPickRequest")?;
    Ok(out)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Emote {
    pub runtime_id: u64,
    pub emote_id: String,
    pub length_ticks: u64,
    pub xuid: String,
    pub platform_id: String,
    pub flags: u8,
}

/// Emote flag bits in 766 (gophertunnel v1.43.0 p766
/// `packet/emote.go`): ServerSide 1<<0, MuteChat 1<<1.
/// No other bit is defined.
pub const EMOTE_FLAG_SERVER_SIDE: u8 = 1;
pub const EMOTE_FLAG_MUTE_CHAT: u8 = 2;

pub fn parse_emote(payload: &[u8]) -> ParseResult<Emote> {
    let mut r = Reader::new(payload);
    let out = Emote {
        runtime_id: rd_varuint(&mut r)?, // Varuint64 in 766 (Emote.EntityRuntimeID)
        emote_id: rd_string(&mut r)?,
        length_ticks: rd_varuint32_wide(&mut r)?,
        xuid: rd_string(&mut r)?,
        platform_id: rd_string(&mut r)?,
        flags: if r.remaining() > 0 { rd_u8(&mut r)? } else { 0 },
    };
    // Strict 766: a present flags byte may only carry
    // the two defined bits (see the consts above).
    // Accepting an undefined bit would relay a phantom
    // flag to every other player (same strictness as
    // parse_interact's action check). The short form
    // (no flags byte) stays tolerated as 0.
    if out.flags & !(EMOTE_FLAG_SERVER_SIDE
                     | EMOTE_FLAG_MUTE_CHAT) != 0
    {
        return Err(format!("bad Emote flags {}", out.flags));
    }
    rd_finish(&r, "Emote")?;
    Ok(out)
}

/// One MapInfoRequest.ClientPixels entry (gophertunnel
/// protocol.PixelRequest): LE u32 packed RGBA
/// (R | G<<8 | B<<16 | A<<24) + LE u16 index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapPixelRequest {
    pub colour_rgba: u32,
    pub index: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapInfoRequest {
    pub map_id: i64,
    pub client_pixels: Vec<MapPixelRequest>,
}

/// MapInfoRequest (0x44) in 766: varint64 map id + a
/// u32-LE-count ClientPixels slice (SliceUint32Length).
/// The old id-only parse rejected any request carrying
/// pixels as trailing bytes. Short form (id only) stays
/// tolerated; a present slice must be exact — the count
/// is checked against the remaining bytes (6 per pixel)
/// before anything is collected.
pub fn parse_map_info_request_full(
    payload: &[u8],
) -> ParseResult<MapInfoRequest> {
    let mut r = Reader::new(payload);
    let map_id = rd_varint(&mut r)?; // Varint64 in 766 (MapInfoRequest.MapID)
    let mut client_pixels = Vec::new();
    if r.remaining() > 0 {
        let count = r.le32()
            .ok_or_else(|| "truncated MapInfoRequest pixels".to_string())?
            as usize;
        if count > r.remaining() / 6 {
            return err("truncated MapInfoRequest pixels");
        }
        for _ in 0..count {
            let colour_rgba = r.le32().ok_or_else(
                || "truncated MapInfoRequest pixel".to_string())?;
            let index = rd_le16(&mut r)?;
            client_pixels.push(MapPixelRequest { colour_rgba, index });
        }
    }
    rd_finish(&r, "MapInfoRequest")?;
    Ok(MapInfoRequest { map_id, client_pixels })
}

/// Compatibility wrapper, signature unchanged for
/// server.rs; use the `_full` form for the pixels.
pub fn parse_map_info_request(payload: &[u8]) -> ParseResult<i64> {
    Ok(parse_map_info_request_full(payload)?.map_id)
}

#[derive(Clone, Debug, PartialEq)]
pub struct RequestPermissions {
    pub actor_unique_id: i64,
    pub permission_level: u8,
    pub requested_permissions: u16,
}

/// Last PermissionLevel id in 766 (Custom); the block
/// is Visitor 0, Member 1, Operator 2, Custom 3
/// (gophertunnel v1.43.0 p766
/// `packet/adventure_settings.go`, the constants
/// `packet/request_permissions.go` points at).
pub const PERMISSION_LEVEL_CUSTOM: u8 = 3;

/// RequestPermissions (0xB9, BH-laneH fix): LE i64 unique
/// id (NOT varint), u8 level, LE u16 mask (gophertunnel
/// p766 RequestPermissions).
pub fn parse_request_permissions(payload: &[u8]) -> ParseResult<RequestPermissions> {
    let mut r = Reader::new(payload);
    let out = RequestPermissions {
        actor_unique_id: r.lei64()
            .ok_or_else(|| "truncated permissions id".to_string())?,
        permission_level: rd_u8(&mut r)?,
        requested_permissions: rd_le16(&mut r)?,
    };
    // Strict 766: only levels 0..=3 exist (see
    // PERMISSION_LEVEL_CUSTOM). Accepting a phantom
    // level handed the handler a request no 766 client
    // sends (same strictness as parse_interact's action
    // check). The requested-permissions mask is
    // deliberately NOT bit-checked: the vendored
    // source calls it "requested permission flags"
    // without tying it to a flag enum, so no mask is
    // invented here.
    if out.permission_level > PERMISSION_LEVEL_CUSTOM {
        return Err(format!(
            "bad RequestPermissions permission level {}",
            out.permission_level));
    }
    rd_finish(&r, "RequestPermissions")?;
    Ok(out)
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToggleCrafterSlotRequest {
    pub pos: BlockPos,
    pub slot: u8,
    pub disabled: bool,
}

/// PlayerToggleCrafterSlotRequest (0x132, 1.21.50 crafter,
/// BH-laneH fix): three LE i32 coordinates (NOT a varint
/// block pos), u8 slot, bool disabled (gophertunnel p766
/// PlayerToggleCrafterSlotRequest).
pub fn parse_toggle_crafter_slot_request(
    payload: &[u8],
) -> ParseResult<ToggleCrafterSlotRequest> {
    let mut r = Reader::new(payload);
    let out = ToggleCrafterSlotRequest {
        pos: (rd_lei32(&mut r)?, rd_lei32(&mut r)?,
              rd_lei32(&mut r)?),
        slot: rd_u8(&mut r)?,
        disabled: rd_bool(&mut r)?,
    };
    // Strict 766: the slot "should be a value between
    // 0 and 8" (gophertunnel v1.43.0 p766
    // `packet/player_toggle_crafter_slot_request.go`
    // Slot doc; the crafter grid is 3x3). Accepting a
    // slot past the grid handed the handler a toggle
    // no 766 client sends (same strictness as
    // parse_interact's action check).
    if out.slot > 8 {
        return Err(format!(
            "bad PlayerToggleCrafterSlotRequest slot {}",
            out.slot));
    }
    rd_finish(&r, "PlayerToggleCrafterSlotRequest")?;
    Ok(out)
}

/// NetworkStackLatency echo (0x73): LE i64 timestamp + bool.
pub fn parse_network_stack_latency(payload: &[u8]) -> ParseResult<(i64, bool)> {
    let mut r = Reader::new(payload);
    let ts = r.lei64().ok_or_else(|| "truncated latency".to_string())?;
    let needs_response = rd_bool(&mut r)?;
    rd_finish(&r, "NetworkStackLatency")?;
    Ok((ts, needs_response))
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;

    fn first_id(packet: &[u8]) -> u64 {
        let mut r = Reader::new(packet);
        r.varuint().expect("packet id")
    }

    fn sample_player() -> PlayerState {
        let mut p = PlayerState::default();
        p.username = "Steve".into();
        p.runtime_id = 42;
        p.position = (8.5, 64.0, 8.5);
        p.inventory[0] = Some(ItemStack::with_id("minecraft:diamond_sword", 1, 0, 7));
        p.inventory[9] = Some(ItemStack::with_id("minecraft:stone", 64, 0, 8));
        p
    }

    /// Decode (AIR, MAX_AIR) shorts from entity metadata
    /// bytes, asserting keys 7/42 appear exactly once each
    /// as type 1 and the whole entry list parses cleanly.
    fn decoded_air_metadata(bytes: &[u8]) -> (i16, i16) {
        let mut r = Reader::new(bytes);
        let count = r.varuint().expect("metadata count");
        let (mut air, mut max_air) = (None, None);
        for _ in 0..count {
            let key = r.varuint().expect("metadata key");
            let typ = r.varuint().expect("metadata type");
            match typ {
                0 => { r.u8().expect("byte value"); }
                1 => {
                    let v = r.lei16().expect("short value");
                    if key == META_KEY_AIR {
                        assert!(air.replace(v).is_none(),
                                "duplicate AIR key");
                    } else if key == META_KEY_MAX_AIR {
                        assert!(max_air.replace(v).is_none(),
                                "duplicate MAX_AIR key");
                    }
                }
                2 | 7 => { r.varint().expect("varint value"); }
                3 => { r.lef32().expect("float value"); }
                4 => { r.string().expect("string value"); }
                other => panic!("unexpected metadata type {other}"),
            }
            if key == META_KEY_AIR || key == META_KEY_MAX_AIR {
                assert_eq!(typ, 1, "air keys are type 1 short");
            }
        }
        assert!(r.at_end(), "trailing metadata bytes");
        (air.expect("AIR key 7 present"),
         max_air.expect("MAX_AIR key 42 present"))
    }

    #[test]
    fn air_metadata_keys_encode_player_pair_on_300_scale() {
        // Default/full supply is 300/300, never the old
        // 400/400 hardcode, in BOTH metadata forms (the
        // movement form is the air_changed resend path).
        let mut p = sample_player();
        for full in [true, false] {
            assert_eq!(
                decoded_air_metadata(
                    &entity_metadata_bytes(&p, full)),
                (300, 300), "full={full}");
        }
        // The encoded pair tracks the mirrored
        // `Player::air_metadata()` value as it drains,
        // empties, and runs the negative drown cadence.
        for pair in [(150, 300), (0, 300), (-20, 300)] {
            p.air_metadata = pair;
            for full in [true, false] {
                assert_eq!(
                    decoded_air_metadata(
                        &entity_metadata_bytes(&p, full)),
                    pair, "full={full}");
            }
        }
        // A corrupt/restored pair cannot reach the wire
        // raw: 400-scale values clamp to the 300 model,
        // air clamps to [-20, max], max to [1, 300].
        for (pair, want) in [
            ((400, 400), (300, 300)),
            ((i16::MAX, i16::MAX), (300, 300)),
            ((-100, 300), (-20, 300)),
            ((300, 0), (1, 1)),
        ] {
            p.air_metadata = pair;
            assert_eq!(
                decoded_air_metadata(
                    &entity_metadata_bytes(&p, true)),
                want, "pair={pair:?}");
        }
    }

    #[test]
    fn builder_packet_ids() {
        let p = sample_player();
        let world = WorldState::default();
        let item_entity = ItemEntityState {
            runtime_id: 99,
            stack: Some(ItemStack::with_id("minecraft:apple", 3, 0, 5)),
            position: (1.0, 2.0, 3.0),
            velocity: (0.0, 0.1, 0.0),
            on_ground: false,
        };
        let cases: Vec<(u64, Vec<u8>)> = vec![
            (PK_PLAY_STATUS, play_status_packet(3)),
            (PK_DISCONNECT, disconnect_packet("bye")),
            (PK_RESOURCE_PACKS_INFO, resource_packs_info_packet()),
            (PK_RESOURCE_PACK_STACK, resource_pack_stack_packet()),
            (PK_TEXT, text_packet("hi", None)),
            (PK_TEXT, text_packet("hi", Some("Steve"))),
            (PK_SET_TIME, set_time_packet(6000)),
            (PK_START_GAME, start_game_packet(&p, &world)),
            (PK_NETWORK_SETTINGS, network_settings_packet()),
            (PK_BIOME_DEFINITION_LIST, biome_definition_list_packet()),
            (PK_AVAILABLE_ACTOR_IDENTIFIERS, available_actor_identifiers_packet()),
            (PK_CREATIVE_CONTENT, creative_content_packet()),
            (PK_CRAFTING_DATA, crafting_data_empty_packet()),
            (PK_CRAFTING_DATA, crafting_data_packet()),
            (PK_INVENTORY_CONTENT, inventory_content_packet(0, &p.inventory, 0)),
            (PK_INVENTORY_SLOT, inventory_slot_packet(0, 0, p.held_item(), 0)),
            (PK_PLAYER_HOTBAR, player_hotbar_packet(&p)),
            (PK_MOB_EQUIPMENT, mob_equipment_packet(&p)),
            (PK_CONTAINER_OPEN, container_open_packet(1, WINDOW_TYPE_INVENTORY, p.runtime_id)),
            (PK_CONTAINER_CLOSE, container_close_packet(1, WINDOW_TYPE_INVENTORY, true)),
            (PK_UPDATE_ABILITIES, update_abilities_packet(&p)),
            (PK_UPDATE_ADVENTURE_SETTINGS, update_adventure_settings_packet(&AdventureSettings::default())),
            (PK_UPDATE_ATTRIBUTES, update_attributes_packet(&p)),
            (PK_SET_ACTOR_DATA, set_actor_data_packet(&p)),
            (PK_PLAYER_LIST, player_list_packet(&p)),
            (PK_PLAYER_LIST, player_list_remove_packet(&p.uuid)),
            (PK_ADD_PLAYER, add_player_packet(&p)),
            (PK_REMOVE_ACTOR, remove_actor_packet(p.runtime_id)),
            (PK_MOVE_PLAYER, move_player_packet(&p, 1, 10)),
            (PK_MOVE_ACTOR_ABSOLUTE, move_actor_absolute_packet(&p)),
            (PK_CORRECT_PLAYER_MOVE_PREDICTION, correct_player_move_prediction_packet(&p, 10)),
            (PK_UPDATE_BLOCK, update_block_packet(1, 64, 2, -2144268767)),
            (PK_LEVEL_EVENT, level_event_packet(2001, (0.0, 0.0, 0.0), 123)),
            (PK_SET_HEALTH, set_health_packet(20.0)),
            (PK_RESPAWN, respawn_packet(&p, 2)),
            (PK_CHANGE_DIMENSION, change_dimension_packet(1, (0.0, 64.0, 0.0), false, Some(7))),
            (PK_SET_PLAYER_GAME_TYPE, set_player_game_type_packet(1)),
            (PK_UPDATE_PLAYER_GAME_TYPE, update_player_game_type_packet(&p)),
            (PK_SET_DIFFICULTY, set_difficulty_packet(1)),
            (PK_GAME_RULES_CHANGED, game_rules_changed_packet(&world.gamerules)),
            (PK_CHUNK_RADIUS_UPDATED, chunk_radius_updated_packet(6)),
            (PK_NETWORK_CHUNK_PUBLISHER_UPDATE, network_chunk_publisher_update_packet(p.position, 6)),
            (PK_COMMAND_OUTPUT, command_output_packet(&[0, 1, 2], &[(true, "ok".into())], 1)),
            (PK_ITEM_STACK_RESPONSE, item_stack_response_packet(&[StackResponseEntry {
                request_id: -3, result: 0, containers: vec![],
            }])),
            (PK_ADD_ITEM_ACTOR, add_item_actor_packet(&item_entity)),
            (PK_TAKE_ITEM_ACTOR, take_item_actor_packet(99, 42)),
            (PK_ANIMATE, animate_swing_packet(&p)),
            (PK_ACTOR_EVENT, actor_event_packet(42, 1, 0)),
            (PK_MOB_EFFECT, mob_effect_packet(&p, 1, "speed", 0, true, 200).unwrap()),
            (PK_SET_TITLE, set_title_packet(2, "Title", 10, 70, 20)),
            (PK_PLAY_SOUND, play_sound_packet("random.pop", (1.0, 2.0, 3.0), 1.0, 1.0)),
            (PK_STOP_SOUND, stop_sound_packet("", true)),
            (PK_SPAWN_PARTICLE_EFFECT, spawn_particle_effect_packet("minecraft:heart_particle", (0.0, 0.0, 0.0))),
            (PK_BOSS_EVENT, boss_event_packet(7, 0, "Boss", 1.0, 5, 0, 0)),
            (PK_SET_DISPLAY_OBJECTIVE, set_display_objective_packet("sidebar", "obj", "Obj", "dummy", 0)),
            (PK_REMOVE_OBJECTIVE, remove_objective_packet("obj")),
            (PK_SET_SCORE, set_score_packet(&[ScoreEntry {
                scoreboard_id: 1, objective: "obj".into(), score: 5,
                entry_type: 3, value: ScoreValue::Name("Steve".into()),
            }], false)),
            (PK_SET_ACTOR_LINK, set_actor_link_packet(42, 7, 1)),
            (PK_TRANSFER, transfer_packet("example.com", 19132)),
        ];
        assert!(cases.len() >= 55);
        for (expected, packet) in &cases {
            assert_eq!(first_id(packet), *expected, "packet {:#x}", expected);
        }
        // AvailableCommands with a small def table.
        let def = AvailableCommandsDef {
            enums: vec![("GameMode".into(), vec!["survival".into(), "creative".into()])],
            soft_enums: vec![("Player".into(), vec!["Steve".into()])],
            commands: vec![CommandDef {
                name: "gamemode".into(),
                description: "Sets a player's game mode".into(),
                permission: 1,
                aliases: vec!["gm".into()],
                overloads: vec![vec![
                    CommandParam::new("gameMode", CommandParamKind::Enum("GameMode".into()), false),
                    CommandParam::new("player", CommandParamKind::Type(ARG_TARGET), true),
                ]],
            }],
        };
        assert_eq!(first_id(&available_commands_packet(&def)), PK_AVAILABLE_COMMANDS);
    }

    #[test]
    fn add_player_ability_data_matches_update_abilities() {
        // Regression: AddPlayer embedded a hardcoded visitor
        // AbilityData (perms 0/0, all values false, speeds 0)
        // for every player. The embedded 29-byte body must be
        // byte-identical to UpdateAbilities' body for the same
        // player, and decode to the real derived values.
        let mut p = sample_player();
        p.gamemode = 1; // creative
        p.op = true;
        p.flying = true;
        let add = add_player_packet(&p);
        // Tail: AbilityData(29) + links varuint(0) +
        // device-id string("") + build-platform lei32.
        assert_eq!(&add[add.len() - 6..], &[0, 0, 0, 0, 0, 0]);
        let embedded = &add[add.len() - 35..add.len() - 6];
        let update = update_abilities_packet(&p);
        let mut r = Reader::new(&update);
        assert_eq!(r.varuint(), Some(PK_UPDATE_ABILITIES));
        assert_eq!(embedded, &update[r.pos..]);
        // Strict decode of the embedded body.
        let mut r = Reader::new(embedded);
        assert_eq!(r.lei64(), Some(p.runtime_id));
        assert_eq!(r.u8(), Some(2)); // operator player perm
        assert_eq!(r.u8(), Some(1)); // operator command perm
        assert_eq!(r.u8(), Some(1)); // one layer
        assert_eq!(r.le16(), Some(1)); // base layer
        let set = r.le32().expect("set abilities");
        let values = r.le32().expect("ability values");
        assert_eq!(set & values, values);
        for ability in [ABILITY_BUILD, ABILITY_OPERATOR,
                        ABILITY_FLYING, ABILITY_ALLOW_FLIGHT,
                        ABILITY_INVULNERABLE,
                        ABILITY_INFINITE_RESOURCES] {
            assert_ne!(values & (1 << ability), 0,
                       "ability {} must be set", ability);
        }
        assert_eq!(r.lef32(), Some(FLIGHT_SPEED_MULTIPLIER));
        assert_eq!(r.lef32(), Some(MOVEMENT_ATTRIBUTE));
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn mob_effect_has_no_trailing_ambient_byte() {
        // Witch splash potion regression: protocol 766 MobEffect is
        // id, runtime, event, effect, amplifier, particles,
        // duration, tick — and nothing after tick.
        let pkt = mob_effect_raw(42, 1, 19, 0, true, 400, 7);
        let mut r = Reader::new(&pkt);
        assert_eq!(r.varuint(), Some(PK_MOB_EFFECT));
        assert_eq!(r.varuint(), Some(42));
        assert_eq!(r.u8(), Some(1));
        assert_eq!(r.varint(), Some(19)); // poison
        assert_eq!(r.varint(), Some(0));
        assert_eq!(r.bool(), Some(true));
        assert_eq!(r.varint(), Some(400));
        assert_eq!(r.varuint(), Some(7));
        assert_eq!(r.remaining(), 0, "trailing bytes break the client");
    }

    #[test]
    fn animate_float_only_for_boat_rowing() {
        let swing = animate_packet(42, 1, 0.0);
        let mut r = Reader::new(&swing);
        assert_eq!(r.varuint(), Some(PK_ANIMATE));
        assert_eq!(r.varint(), Some(1));
        assert_eq!(r.varuint(), Some(42));
        assert_eq!(r.remaining(), 0, "swing must not carry a float");
        let row = animate_packet(42, ANIMATE_ROW_RIGHT, 0.5);
        let mut r = Reader::new(&row);
        assert_eq!(r.varuint(), Some(PK_ANIMATE));
        assert_eq!(r.varint(), Some(ANIMATE_ROW_RIGHT as i64));
        assert_eq!(r.varuint(), Some(42));
        assert_eq!(r.lef32(), Some(0.5));
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn play_sound_y_is_varuint_not_zigzag() {
        // SoundPos: x/z varint, y varuint, all of pos*8.
        let pkt = play_sound_packet("mob.pig.say", (1.0, 65.0, 2.0), 0.7, 1.0);
        let mut r = Reader::new(&pkt);
        assert_eq!(r.varuint(), Some(PK_PLAY_SOUND));
        assert_eq!(r.string().as_deref(), Some("mob.pig.say"));
        assert_eq!(r.varint(), Some(8));
        assert_eq!(r.varuint(), Some(520), "y*8 unsigned, not zigzag 1040");
        assert_eq!(r.varint(), Some(16));
        assert_eq!(r.remaining(), 8); // volume + pitch f32s
    }

    #[test]
    fn bh_note_instrument_census_27_basedrum_canonical() {
        // Shared census: exactly Velors's 27 instruments,
        // unique, `basedrum` canonical and no `bass_drum`
        // row for callers to split against.
        assert_eq!(NOTE_INSTRUMENTS.len(), 27);
        assert_eq!(NOTE_INSTRUMENTS,
                   velors_world::level::data::INSTRUMENTS);
        let mut sorted = NOTE_INSTRUMENTS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 27, "instrument names unique");
        assert!(NOTE_INSTRUMENTS.contains(&"basedrum"));
        assert!(!NOTE_INSTRUMENTS.contains(&"bass_drum"));
        // Every row round-trips bare and in Velors sound-id
        // form; the first 16 (block instruments) have a
        // Bedrock note.* name, trumpet/mob-head/custom rows
        // honestly have none yet.
        for (i, name) in NOTE_INSTRUMENTS.iter().enumerate() {
            assert_eq!(canonical_note_instrument(name), Some(*name));
            let sound = format!("minecraft:block.note_block.{name}");
            assert_eq!(canonical_note_instrument(&sound),
                       Some(*name), "{sound}");
            assert_eq!(bedrock_note_sound(name).is_some(), i < 16,
                       "{name}");
        }
        // The mismatch itself: every spelling of the stone
        // instrument is one canonical name / one wire sound.
        for alias in ["basedrum", "bass_drum", "base_drum", "bd",
                      "note.bd", "note.bass_drum",
                      "minecraft:block.note_block.basedrum",
                      "minecraft:block.note_block.bass_drum"] {
            assert_eq!(canonical_note_instrument(alias),
                       Some("basedrum"), "{alias}");
            assert_eq!(bedrock_note_sound(alias),
                       Some("note.bd"), "{alias}");
            let pkt = play_sound_packet(alias, (0.0, 64.0, 0.0),
                                        1.0, 1.0);
            let mut r = Reader::new(&pkt);
            assert_eq!(r.varuint(), Some(PK_PLAY_SOUND));
            assert_eq!(r.string().as_deref(), Some("note.bd"),
                       "{alias} on the wire");
        }
        assert_eq!(bedrock_note_sound("bass"),
                   Some("note.bassattack"));
        assert_eq!(canonical_note_instrument(
            "minecraft:block.note_block.imitate.ender_dragon"),
            Some("dragon"));
        assert_eq!(canonical_note_instrument("mob.pig.say"), None);
        assert_eq!(bedrock_note_sound("random.pop"), None);
    }

    #[test]
    fn rotation_byte_wraps_top_half_step_to_zero() {
        // Nearest-step rounding: the top half-step below
        // 360 rounds to step 256, which must wrap to 0,
        // not saturate to 255 on the u8 cast.
        assert_eq!(rotation_byte(0.0), 0);
        assert_eq!(rotation_byte(180.0), 128);
        assert_eq!(rotation_byte(359.0), 255);
        assert_eq!(rotation_byte(359.9), 0);
        assert_eq!(rotation_byte(-0.1), 0);
        assert_eq!(rotation_byte(-1.0), 255);
        assert_eq!(rotation_byte(f32::NAN), 0);
        assert_eq!(rotation_byte(f32::INFINITY), 0);
        // On the wire: MoveActorAbsolute pitch/yaw/head
        // bytes for near-360 angles are 0, not 255.
        let pkt = move_actor_absolute_raw(
            42, (0.0, 64.0, 0.0), true, 359.9, -0.1, 720.0);
        let mut r = Reader::new(&pkt);
        assert_eq!(r.varuint(), Some(PK_MOVE_ACTOR_ABSOLUTE));
        assert_eq!(r.varuint(), Some(42));
        let _flags = r.u8();
        assert_eq!(r.vec3(), Some((0.0, 64.0, 0.0)));
        assert_eq!(r.u8(), Some(0), "pitch wraps");
        assert_eq!(r.u8(), Some(0), "yaw wraps");
        assert_eq!(r.u8(), Some(0), "head yaw wraps");
    }

    #[test]
    fn actor_positions_are_feet_based() {
        // Split rule: a *player* broadcast to other players is
        // eye-based (bare feet sank the model 1.621 into the
        // ground on every other client), while mob/item actors
        // stay feet-based (feet+1.621 made mobs float).
        let p = sample_player(); // feet y = 64
        let pkt = move_actor_absolute_packet(&p);
        let mut r = Reader::new(&pkt);
        assert_eq!(r.varuint(), Some(PK_MOVE_ACTOR_ABSOLUTE));
        assert_eq!(r.varuint(), Some(42));
        let _flags = r.u8();
        assert_eq!(
            r.vec3(),
            Some((8.5, 64.0 + 1.621, 8.5)),
            "player movement broadcast is eye-based"
        );
        // AddActor: mobs/projectiles offset 0, tnt/falling_block 0.49.
        assert_eq!(entity_wire_y_offset("minecraft:witch"), 0.0);
        assert_eq!(entity_wire_y_offset("minecraft:splash_potion"), 0.0);
        assert_eq!(entity_wire_y_offset("minecraft:xp_orb"), 0.0);
        assert_eq!(entity_wire_y_offset("minecraft:tnt"), 0.49);
        assert_eq!(entity_wire_y_offset("minecraft:falling_block"), 0.49);
        assert_eq!(entity_wire_y_offset("minecraft:item"), 0.125);
        let actor = ActorState {
            runtime_id: 7,
            kind: "minecraft:tnt".into(),
            position: (1.0, 64.0, 2.0),
            velocity: (0.0, 0.0, 0.0),
            pitch: Some(0.0), yaw: Some(0.0), head_yaw: Some(0.0),
            attributes: Vec::new(), metadata: Vec::new(),
        };
        let pkt = add_actor_packet(&actor);
        let mut r = Reader::new(&pkt);
        assert_eq!(r.varuint(), Some(PK_ADD_ACTOR));
        assert_eq!(r.varint(), Some(7));
        assert_eq!(r.varuint(), Some(7));
        assert_eq!(r.string().as_deref(), Some("minecraft:tnt"));
        let pos = r.vec3().unwrap();
        assert!((pos.1 - 64.49).abs() < 1e-4, "tnt wire y {}", pos.1);
    }

    #[test]
    fn start_game_contains_item_table() {
        let p = sample_player();
        let packet = start_game_packet(&p, &WorldState::default());
        let table = registry().item_table_bytes();
        // Item table count varuint (1789) is the table's first field.
        let mut r = Reader::new(&table);
        assert_eq!(r.varuint(), Some(1789));
        assert!(
            packet.windows(table.len()).any(|w| w == table.as_slice()),
            "StartGame must embed the full item table verbatim"
        );
    }

    /// Decode the config-mapped LevelSettings fields in wire
    /// order (gophertunnel p766 StartGame marshal), returning
    /// (lan_broadcast, texture_packs_required,
    /// player_permissions, server_chunk_tick_radius,
    /// chat_restriction_level, disable_player_interactions).
    /// Also asserts the whole blob is consumed exactly.
    fn decode_level_settings_config_fields(
        bytes: &[u8],
    ) -> (bool, bool, i64, i32, u8, bool) {
        let mut r = Reader::new(bytes);
        r.le64().unwrap(); // seed
        r.lei16().unwrap(); // spawn biome type
        r.string().unwrap(); // user-defined biome name
        r.varint().unwrap(); // dimension
        r.varint().unwrap(); // generator
        r.varint().unwrap(); // world gamemode
        r.bool().unwrap(); // hardcore
        r.varint().unwrap(); // difficulty
        r.block_pos().unwrap(); // world spawn
        r.bool().unwrap(); // achievements disabled
        r.varint().unwrap(); // editor world type
        r.bool().unwrap(); // created in editor
        r.bool().unwrap(); // exported from editor
        r.varint().unwrap(); // day cycle lock time
        r.varint().unwrap(); // education edition offer
        r.bool().unwrap(); // education features enabled
        r.string().unwrap(); // education product id
        r.lef32().unwrap(); // rain level
        r.lef32().unwrap(); // lightning level
        r.bool().unwrap(); // confirmed platform locked content
        assert_eq!(r.bool(), Some(true), "multiplayer game");
        let lan = r.bool().unwrap();
        r.varint().unwrap(); // xbl broadcast mode
        r.varint().unwrap(); // platform broadcast mode
        assert_eq!(r.bool(), Some(true), "commands enabled");
        let texture = r.bool().unwrap();
        let rules = r.varuint().unwrap();
        for _ in 0..rules {
            r.string().unwrap();
            r.bool().unwrap(); // player-modifiable
            match r.varuint().unwrap() {
                1 => { r.bool().unwrap(); }
                2 => { r.varuint().unwrap(); }
                t => panic!("gamerule type {t}"),
            }
        }
        assert_eq!(r.le32(), Some(0), "experiments count");
        r.bool().unwrap(); // experiments previously toggled
        r.bool().unwrap(); // bonus chest
        r.bool().unwrap(); // start with map
        let permissions = r.varint().unwrap();
        let tick_radius = r.lei32().unwrap();
        for _ in 0..10 {
            r.bool().unwrap(); // locked packs .. emote chat muted
        }
        r.string().unwrap(); // base game version
        r.lei32().unwrap(); // limited world width
        r.lei32().unwrap(); // limited world depth
        r.bool().unwrap(); // new nether
        r.string().unwrap(); // edu shared uri button name
        r.string().unwrap(); // edu shared uri link
        r.bool().unwrap(); // force experimental gameplay absent
        let chat = r.u8().unwrap();
        let disable_interactions = r.bool().unwrap();
        r.string().unwrap(); // server id
        r.string().unwrap(); // world id
        r.string().unwrap(); // scenario id
        assert_eq!(r.remaining(), 0, "level settings trailing bytes");
        (lan, texture, permissions, tick_radius, chat,
            disable_interactions)
    }

    #[test]
    fn start_game_config_defaults_are_config_defaults() {
        // Pinned against Config::default() / BdsSettings::default
        // values: if a config default moves, this test (not a
        // silent wire change) is what should be updated.
        let cfg = StartGameConfig::default();
        assert!(!cfg.texture_packs_required,
            "texturepack-required default false");
        assert!(cfg.client_side_chunk_generation,
            "client-side-chunk-generation-enabled default true");
        assert!(cfg.enable_lan_visibility);
        assert_eq!(cfg.player_permissions, 1,
            "secure public default: member (op only via ops.txt)");
        assert_eq!(cfg.server_chunk_tick_radius, 4,
            "simulation-distance default");
        assert_eq!(cfg.chat_restriction,
            config::ChatRestriction::None);
        assert!(!cfg.disable_player_interactions);
        assert_eq!(cfg.server_authoritative_movement,
            config::ServerAuthoritativeMovement::ServerAuth);
        assert_eq!(cfg.rewind_history_size, 0);
        assert!(!cfg.server_authoritative_block_breaking);
        assert!(cfg.block_network_ids_are_hashes);
        // Default is defined as the config-default snapshot.
        assert_eq!(cfg, StartGameConfig::from_config(
            &config::Config::default()));
    }

    #[test]
    fn start_game_config_from_config_overrides() {
        let mut live = config::Config::default();
        live.texturepack_required = true;
        live.client_side_chunk_generation_enabled = false;
        live.enable_lan_visibility = false;
        live.op_all_players = true;
        live.simulation_distance = 7;
        live.chat_restriction = "disabled".into();
        live.disable_player_interaction = true;
        live.server_authoritative_movement =
            "server-auth-with-rewind".into();
        live.server_authoritative_block_breaking = true;
        live.block_network_ids_are_hashes = false;
        let cfg = StartGameConfig::from_config(&live);
        assert!(cfg.texture_packs_required);
        assert!(!cfg.client_side_chunk_generation);
        assert!(!cfg.enable_lan_visibility);
        assert_eq!(cfg.player_permissions, 2, "explicit op-all opt-in -> operator");
        assert_eq!(cfg.server_chunk_tick_radius, 7);
        assert_eq!(cfg.chat_restriction,
            config::ChatRestriction::Disabled);
        assert!(cfg.disable_player_interactions);
        assert_eq!(cfg.server_authoritative_movement,
            config::ServerAuthoritativeMovement::
                ServerAuthWithRewind);
        assert!(cfg.server_authoritative_block_breaking);
        assert!(!cfg.block_network_ids_are_hashes);
    }

    #[test]
    fn start_game_level_settings_encode_config() {
        let world = WorldState::default();
        // Wrapper = config defaults on the wire. The two BH
        // config contradictions are pinned here: texture packs
        // NOT required, (chunk gen is in the StartGame tail,
        // pinned below).
        assert_eq!(
            decode_level_settings_config_fields(
                &level_settings_bytes(&world)),
            (true, false, 2, 4, 0, false));
        // Every mapped LevelSettings field follows the snapshot.
        let cfg = StartGameConfig {
            texture_packs_required: true,
            enable_lan_visibility: false,
            player_permissions: 1,
            server_chunk_tick_radius: 9,
            chat_restriction: config::ChatRestriction::Dropped,
            disable_player_interactions: true,
            ..StartGameConfig::default()
        };
        assert_eq!(
            decode_level_settings_config_fields(
                &level_settings_bytes_with(&world, &cfg)),
            (false, true, 1, 9, 1, true));
    }

    #[test]
    fn start_game_tail_and_movement_encode_config() {
        let p = sample_player();
        let world = WorldState::default();
        // Expected tail after the item table, built field by
        // field: correlation id, server-auth inventory, game
        // version, property NBT, block checksum, template UUID,
        // then the three config-mapped bools.
        let tail = |chunk_gen: bool, hashes: bool| {
            let mut w = Writer::new();
            w.string("");
            w.bool(true);
            w.string(config::MINECRAFT_VERSION);
            w.bytes(EMPTY_NBT);
            w.le64(0);
            w.bytes(&[0u8; 16]);
            w.bool(chunk_gen);
            w.bool(hashes);
            w.bool(false); // server authoritative sound
            w.finish()
        };
        let default_pkt = start_game_packet(&p, &world);
        assert!(default_pkt.ends_with(&tail(true, true)),
            "default tail: client-side chunk gen ON (config), hashes ON");
        let cfg = StartGameConfig {
            client_side_chunk_generation: false,
            block_network_ids_are_hashes: false,
            ..StartGameConfig::default()
        };
        let override_pkt =
            start_game_packet_with(&p, &world, &cfg);
        assert!(override_pkt.ends_with(&tail(false, false)),
            "override tail must encode the snapshot");
        // Movement settings sit mid-packet (after Trial, before
        // Time/item table): flipping one mapped field at a time
        // must change exactly its own single wire byte
        // (zigzag varints 0/1/2 and bools are all 1 byte here).
        let one_byte_diff = |a: &[u8], b: &[u8]| {
            assert_eq!(a.len(), b.len());
            a.iter().zip(b).filter(|(x, y)| x != y).count()
        };
        for cfg in [
            StartGameConfig {
                server_authoritative_movement:
                    config::ServerAuthoritativeMovement::
                        ClientAuth,
                ..StartGameConfig::default()
            },
            StartGameConfig {
                server_authoritative_movement:
                    config::ServerAuthoritativeMovement::
                        ServerAuthWithRewind,
                ..StartGameConfig::default()
            },
            StartGameConfig {
                server_authoritative_block_breaking: true,
                ..StartGameConfig::default()
            },
            StartGameConfig {
                rewind_history_size: 20,
                ..StartGameConfig::default()
            },
        ] {
            let pkt = start_game_packet_with(&p, &world, &cfg);
            assert_eq!(one_byte_diff(&default_pkt, &pkt), 1,
                "single movement-field flip = one wire byte: {cfg:?}");
        }
    }

    #[test]
    fn item_wrapper_descriptor_roundtrip() {
        let stack = ItemStack::with_id("minecraft:stone", 64, 0, 123);
        let bytes = item_wrapper_bytes(Some(&stack));
        let mut r = Reader::new(&bytes);
        let back = read_item_wrapper(&mut r).unwrap().unwrap();
        assert_eq!(back.name, "minecraft:stone");
        assert_eq!(back.count, 64);
        assert_eq!(back.stack_id, 123);
        assert_eq!(r.remaining(), 0);

        let bytes = item_descriptor_bytes(Some(&stack));
        let mut r = Reader::new(&bytes);
        let back = read_item_descriptor(&mut r).unwrap().unwrap();
        assert_eq!(back.name, "minecraft:stone");
        assert_eq!(r.remaining(), 0);

        // Empty forms.
        assert_eq!(item_wrapper_bytes(None), vec![0]);
        let empty_desc = item_descriptor_bytes(None);
        let mut r = Reader::new(&empty_desc);
        assert!(read_item_descriptor(&mut r).unwrap().is_none());
    }

    #[test]
    fn bh_unknown_item_name_encodes_empty_not_desync() {
        // Unknown name -> numeric id 0 = air. All three stack
        // forms must emit exactly the empty form; writing
        // count/meta/extra after the 0 desyncs the rest of
        // the packet (CreativeContent/InventoryContent) and
        // the client disconnects as a broken packet.
        let unknown = ItemStack::with_id(
            "minecraft:no_such_item_xyz", 64, 3, 123);
        assert_eq!(unknown.numeric_id(), 0);
        assert_eq!(item_wrapper_bytes(Some(&unknown)), vec![0]);
        assert_eq!(item_descriptor_bytes(Some(&unknown)),
                   item_descriptor_bytes(None));
        let mut w = Writer::new();
        write_plain_stack(&mut w, Some(&unknown));
        assert_eq!(w.finish(), vec![0]);
        // Air itself, and a following real stack stays aligned.
        let air = ItemStack::with_id("minecraft:air", 1, 0, 7);
        assert_eq!(item_wrapper_bytes(Some(&air)), vec![0]);
        let mut bytes = item_wrapper_bytes(Some(&unknown));
        bytes.extend(item_wrapper_bytes(Some(
            &ItemStack::with_id("minecraft:stone", 5, 0, 9))));
        let mut r = Reader::new(&bytes);
        assert!(read_item_wrapper(&mut r).unwrap().is_none());
        let back = read_item_wrapper(&mut r).unwrap().unwrap();
        assert_eq!((back.name.as_str(), back.count),
                   ("minecraft:stone", 5));
        assert_eq!(r.remaining(), 0);
    }

    fn geyser_probe_remap(name: &str, _meta: u32)
        -> Option<(String, u32)>
    {
        // Probe name no other test uses, so installing the
        // global hook cannot perturb parallel tests: known
        // names bypass it, other unknown names empty-form
        // exactly as without a hook.
        (name == "minecraft:velors_geyser_probe")
            .then(|| ("minecraft:stone".to_string(), 3))
    }

    #[test]
    fn item_wire_remap_hook_covers_inventory_content() {
        // A registry-unknown (Java-spelling) stack in an
        // InventoryContent send remaps through the shared
        // hook: count/stack-id preserved, meta from the
        // pair, stale block_runtime_id cleared. Without
        // the hook the same stack empty-forms (pinned by
        // bh_unknown_item_name_encodes_empty_not_desync).
        let mut probe = ItemStack::with_id(
            "minecraft:velors_geyser_probe", 5, 0, 9);
        probe.block_runtime_id = 999;
        assert_eq!(probe.numeric_id(), 0);
        install_item_wire_remap(Some(geyser_probe_remap));
        let content = inventory_content_packet(
            0, &[Some(probe.clone()), None], CONTAINER_COMBINED);
        let slot = inventory_slot_packet(
            0, 0, Some(&probe), CONTAINER_COMBINED);
        let wrapper = item_wrapper_bytes(Some(&probe));
        install_item_wire_remap(None);
        let mut expected = ItemStack::with_id(
            "minecraft:stone", 5, 3, 9);
        expected.block_runtime_id = 0;
        assert_eq!(content, inventory_content_packet(
            0, &[Some(expected.clone()), None],
            CONTAINER_COMBINED));
        assert_eq!(slot, inventory_slot_packet(
            0, 0, Some(&expected), CONTAINER_COMBINED));
        assert_eq!(wrapper,
                   item_wrapper_bytes(Some(&expected)));
        // Uninstalled again: the probe empty-forms.
        assert_eq!(item_wrapper_bytes(Some(&probe)), vec![0]);
    }

    fn geyser_probe2_remap(name: &str, _meta: u32)
        -> Option<(String, u32)>
    {
        (name == "minecraft:velors_geyser_probe2")
            .then(|| ("minecraft:stone".to_string(), 3))
    }

    #[test]
    fn item_wire_remap_hook_covers_recipe_and_block_entity_nbt() {
        use crate::containers::{
            BlockEntity, BlockPos, ContainerKind, Stack};
        // The two sends that bypass `write_stack`:
        // CraftingData descriptors/furnace inputs/gate via
        // `recipe_item_id`, and block-entity item NBT via
        // `nbt_item_body`. Distinct probe name: the parallel
        // inventory-content probe test installs its own hook
        // and neither probe maps under the other's hook.
        let probe = "minecraft:velors_geyser_probe2";
        let mut chest = BlockEntity::new(ContainerKind::Chest,
            BlockPos::new(0, 0, 64, 0));
        chest.slots[0] = Some(Stack::new(probe, 2));
        let has = |nbt: &[u8], needle: &[u8]| {
            nbt.windows(needle.len()).any(|w| w == needle)
        };
        // No hook for this probe: registry-only, verbatim.
        assert_eq!(recipe_item_id(probe), None);
        let nbt = block_entity_nbt_bytes(&chest).unwrap();
        assert!(has(&nbt, probe.as_bytes()));
        let crafting_before = crafting_data_packet();
        install_item_wire_remap(Some(geyser_probe2_remap));
        let stone_id = recipe_item_id("minecraft:stone");
        let probe_id = recipe_item_id(probe);
        let mut desc = Writer::new();
        write_recipe_descriptor(&mut desc, Some(probe), 1);
        let desc = desc.finish();
        let nbt = block_entity_nbt_bytes(&chest).unwrap();
        // Generation-keyed cache rebuilds under the hook;
        // no recipe names the probe, so bytes are unchanged
        // and the network-id index stays in step.
        let crafting_during = crafting_data_packet();
        let stats_during = crafting_data_stats();
        install_item_wire_remap(None);
        assert_eq!(probe_id, stone_id);
        assert!(stone_id.is_some());
        // Descriptor: kind 1 + lei16 stone id + wildcard meta.
        assert_eq!(desc[0], 1);
        assert_eq!(i16::from_le_bytes([desc[1], desc[2]]),
            stone_id.unwrap());
        assert_eq!(i16::from_le_bytes([desc[3], desc[4]]), 32767);
        // BE NBT carries the Bedrock pair, not the probe.
        assert!(has(&nbt, b"minecraft:stone"));
        assert!(!has(&nbt, probe.as_bytes()));
        assert!(has(&nbt, b"Damage\x03\x00"));
        assert_eq!(crafting_during, crafting_before);
        assert_eq!(crafting_data_packet(), crafting_before);
        assert_eq!(crafting_data_stats(), stats_during);
        // Uninstalled again: registry-only.
        assert_eq!(recipe_item_id(probe), None);
    }

    fn geyser_probe3_remap(name: &str, meta: u32)
        -> Option<(String, u32)>
    {
        // Fail-closed probes, names no other test uses:
        // an unresolvable target, an identity pair and
        // air (numeric id 0) must all empty-form, never
        // emit id 0 plus trailing fields. The stone arm
        // must never be consulted: a registered name
        // bypasses the hook on every send path, so even
        // a hook that would remap it changes nothing
        // (parallel tests sending stone stay exact).
        match name {
            "minecraft:velors_geyser_probe3" => Some((
                "minecraft:no_such_target_xyz".to_string(), 0)),
            "minecraft:velors_geyser_probe3_id" =>
                Some((name.to_string(), meta)),
            "minecraft:velors_geyser_probe3_air" =>
                Some(("minecraft:air".to_string(), 0)),
            "minecraft:stone" =>
                Some(("minecraft:diamond".to_string(), 0)),
            _ => None,
        }
    }

    #[test]
    fn item_wire_remap_hook_fails_closed_and_creative_cache_rebuilds() {
        // Populate the CreativeContent cache and note its
        // generation; installing the hook must rebuild it
        // under a newer generation (a OnceLock cache kept
        // pre-install bytes for the process lifetime),
        // while the bytes stay identical: catalog entries
        // are registered and bypass the hook, stone arm
        // included. Generation only ever increases, and
        // the parallel probe tests toggling their own
        // hooks can only push it further, so the strict
        // increase is deterministic.
        let creative_before = creative_content_packet();
        let gen_before = CREATIVE_PACKET.read().unwrap()
            .as_ref().map(|(g, _)| *g).unwrap();
        let stone = ItemStack::with_id("minecraft:stone", 5, 0, 9);
        let stone_before = item_wrapper_bytes(Some(&stone));
        install_item_wire_remap(Some(geyser_probe3_remap));
        let creative_during = creative_content_packet();
        let gen_during = CREATIVE_PACKET.read().unwrap()
            .as_ref().map(|(g, _)| *g).unwrap();
        let mut empties = Vec::new();
        for probe in [
            "minecraft:velors_geyser_probe3",
            "minecraft:velors_geyser_probe3_id",
            "minecraft:velors_geyser_probe3_air",
        ] {
            let stack = ItemStack::with_id(probe, 5, 0, 9);
            empties.push(item_wrapper_bytes(Some(&stack)));
            empties.push(item_descriptor_bytes(Some(&stack)));
            assert_eq!(recipe_item_id(probe), None, "{probe}");
        }
        let stone_during = item_wrapper_bytes(Some(&stone));
        install_item_wire_remap(None);
        assert!(gen_during > gen_before);
        assert_eq!(creative_during, creative_before);
        assert_eq!(creative_content_packet(), creative_before);
        for bytes in &empties {
            assert!(
                *bytes == vec![0]
                    || *bytes == item_descriptor_bytes(None),
                "fail-closed empty form, got {bytes:?}");
        }
        assert_eq!(stone_during, stone_before);
    }

    fn write_slot_info(w: &mut Writer, container: u8, slot: u8, stack_id: i64) {
        w.u8(container);
        w.bool(false);
        w.u8(slot);
        w.varint(stack_id);
    }

    fn sample_stack_request_bytes() -> Vec<u8> {
        // One request: take 5 from hotbar/0#7 to cursor/0#0, then
        // creative-create entry 3.
        let mut w = Writer::new();
        w.varint(-11); // request id
        w.varuint(2); // actions
        w.u8(0); // take
        w.u8(5);
        write_slot_info(&mut w, CONTAINER_HOTBAR, 0, 7);
        write_slot_info(&mut w, CONTAINER_CURSOR, 0, 0);
        w.u8(14); // creative create
        w.varuint(3);
        w.u8(1);
        w.varuint(0); // filter strings
        w.lei32(0); // filter cause
        w.finish()
    }

    #[test]
    fn stack_request_roundtrip() {
        let req_bytes = sample_stack_request_bytes();
        let mut w = Writer::new();
        w.varuint(1);
        w.bytes(&req_bytes);
        let payload = w.finish();
        let requests = parse_item_stack_request(&payload).unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].request_id, -11);
        assert_eq!(requests[0].actions.len(), 2);
        match &requests[0].actions[0] {
            StackAction::Move { raw_type, count, src, dst } => {
                assert_eq!(*raw_type, 0);
                assert_eq!(*count, 5);
                assert_eq!(src.container_id, CONTAINER_HOTBAR);
                assert_eq!(src.stack_id, 7);
                assert_eq!(dst.container_id, CONTAINER_CURSOR);
            }
            other => panic!("unexpected action {:?}", other),
        }
        match &requests[0].actions[1] {
            StackAction::CreativeCreate { entry_id, repetitions } => {
                assert_eq!(*entry_id, 3);
                assert_eq!(*repetitions, 1);
            }
            other => panic!("unexpected action {:?}", other),
        }
    }

    #[test]
    fn auth_input_roundtrip_with_tail() {
        let flags = (1u64 << FLAG_UP)
            | (1u64 << FLAG_PERFORM_BLOCK_ACTIONS)
            | (1u64 << FLAG_PERFORM_ITEM_STACK_REQUEST);
        let mut w = Writer::new();
        w.lef32(10.0); // pitch
        w.lef32(90.0); // yaw
        w.vec3(8.5, 65.62, 8.5); // eye position
        w.lef32(0.0);
        w.lef32(1.0); // move vec
        w.lef32(90.0); // head yaw
        w.varuint(flags);
        w.varuint(1); // input mode
        w.varuint(0); // play mode
        w.varuint(0); // interaction mode
        w.lef32(10.0);
        w.lef32(90.0); // interact rotation
        w.varuint(1234); // tick
        w.vec3(0.0, 0.0, 0.2); // delta
        // Tail order: item interaction, stack request, block actions.
        w.bytes(&sample_stack_request_bytes());
        w.varint(1); // block action count
        w.varint(ACTION_START_BREAK);
        w.signed_block_pos(8, 64, 9);
        w.varint(1); // face
        for _ in 0..7 {
            w.lef32(0.0); // analog + camera + raw move (28 bytes)
        }
        let payload = w.finish();
        let inp = parse_player_auth_input(&payload).unwrap();
        assert_eq!(inp.pitch, 10.0);
        assert_eq!(inp.yaw, 90.0);
        assert_eq!(inp.position, (8.5, 65.62, 8.5));
        assert_eq!(inp.move_vec, (0.0, 1.0));
        assert_eq!(inp.tick, 1234);
        assert!(auth_flag(inp.flags, FLAG_UP));
        assert!(inp.tail_error.is_none(), "{:?}", inp.tail_error);
        assert_eq!(inp.block_actions.len(), 1);
        assert_eq!(inp.block_actions[0].action, ACTION_START_BREAK);
        assert_eq!(inp.block_actions[0].block_pos, (8, 64, 9));
        assert_eq!(inp.block_actions[0].face, 1);
        let req = inp.item_stack_request.expect("stack request in tail");
        assert_eq!(req.request_id, -11);
        assert_eq!(req.actions.len(), 2);
    }

    #[test]
    fn auth_input_block_actions_all_carry_pos_face() {
        // Regression (EXBY phone log 2026-12-19): every
        // PlayerBlockAction carries pos+face on the wire,
        // including non-break actions. Skipping them desynced
        // the tail ("bad block action face 27/33/55").
        let flags = 1u64 << FLAG_PERFORM_BLOCK_ACTIONS;
        let mut w = Writer::new();
        w.lef32(0.0); w.lef32(0.0);
        w.vec3(8.5, 65.62, 8.5);
        w.lef32(0.0); w.lef32(0.0);
        w.lef32(0.0);
        w.varuint(flags);
        w.varuint(2); w.varuint(0); w.varuint(0);
        w.lef32(0.0); w.lef32(0.0);
        w.varuint(7);
        w.vec3(0.0, 0.0, 0.0);
        w.varint(2); // block action count
        w.varint(ACTION_START_BUILDING_BLOCK);
        w.signed_block_pos(-40, 69, -5);
        w.varint(1);
        w.varint(ACTION_START_BREAK);
        w.signed_block_pos(-41, 68, -5);
        w.varint(4);
        for _ in 0..7 { w.lef32(0.0); }
        let inp = parse_player_auth_input(&w.finish()).unwrap();
        assert!(inp.tail_error.is_none(), "{:?}", inp.tail_error);
        assert_eq!(inp.block_actions.len(), 2);
        assert_eq!(inp.block_actions[0].action, ACTION_START_BUILDING_BLOCK);
        assert_eq!(inp.block_actions[0].block_pos, (-40, 69, -5));
        assert_eq!(inp.block_actions[1].action, ACTION_START_BREAK);
        assert_eq!(inp.block_actions[1].face, 4);
    }

    #[test]
    fn auth_block_pos_is_signed_standalone_is_unsigned() {
        // Regression (no digging sound / no drop): a real
        // 766 client sends PlayerBlockAction and the
        // auth-embedded item interaction with a signed
        // BlockPos (y=64 on the wire as zigzag 128, y=-64
        // as 127). Reading y unsigned targeted y=128 (air),
        // so mining never started server-side. The
        // standalone PlayerAction / InventoryTransaction
        // packets keep UBlockPos (unsigned y).
        let flags = 1u64 << FLAG_PERFORM_BLOCK_ACTIONS;
        let mut w = Writer::new();
        w.lef32(0.0); w.lef32(0.0);
        w.vec3(8.5, 65.62, 8.5);
        w.lef32(0.0); w.lef32(0.0);
        w.lef32(0.0);
        w.varuint(flags);
        w.varuint(1); w.varuint(0); w.varuint(0);
        w.lef32(0.0); w.lef32(0.0);
        w.varuint(7);
        w.vec3(0.0, 0.0, 0.0);
        w.varint(2);
        w.varint(ACTION_START_BREAK);
        w.signed_block_pos(8, 64, 9);
        w.varint(1);
        w.varint(ACTION_CRACK_BLOCK);
        w.signed_block_pos(8, -64, 9);
        w.varint(1);
        for _ in 0..7 { w.lef32(0.0); }
        let inp = parse_player_auth_input(&w.finish()).unwrap();
        assert!(inp.tail_error.is_none(), "{:?}", inp.tail_error);
        assert_eq!(inp.block_actions[0].block_pos, (8, 64, 9));
        assert_eq!(inp.block_actions[1].block_pos, (8, -64, 9));

        // Standalone PlayerAction: unsigned y stays.
        let mut w = Writer::new();
        w.varuint(42);
        w.varint(ACTION_START_BREAK);
        w.block_pos(8, 64, 9);
        w.block_pos(8, 64, 9);
        w.varint(1);
        let action = parse_player_action(&w.finish()).unwrap();
        assert_eq!(action.block_pos, (8, 64, 9));

        // BlockPickRequest: signed.
        let mut w = Writer::new();
        w.signed_block_pos(5, -60, 6);
        w.bool(true);
        let pick = parse_block_pick_request(&w.finish()).unwrap();
        assert_eq!(pick.block_pos, (5, -60, 6));
    }

    #[test]
    fn inventory_transaction_use_item_roundtrip() {
        // 766 layout, type 2 (use item), one action + use-item data.
        let held = ItemStack::with_id("minecraft:stone", 64, 0, 7);
        let mut w = Writer::new();
        w.varint(0); // request id (no changed slots)
        w.varuint(2); // transaction type: use item
        w.varuint(1); // actions
        w.varuint(0); // source: container
        w.varint(0); // window id
        w.varuint(0); // slot
        w.bytes(&item_wrapper_bytes(Some(&held))); // old
        w.bytes(&item_wrapper_bytes(Some(&held.clone_count(63)))); // new
        // UseItemTransactionData
        w.varuint(0); // action: place
        w.varuint(0); // trigger
        w.block_pos(8, 64, 9);
        w.varint(1); // face
        w.varint(0); // hotbar slot
        w.bytes(&item_wrapper_bytes(Some(&held)));
        w.vec3(8.5, 65.62, 8.5); // player pos
        w.vec3(0.5, 1.0, 0.5); // click pos
        w.varuint(12345); // block runtime
        w.varuint(0); // prediction
        let payload = w.finish();
        let tx = parse_inventory_transaction(&payload).unwrap();
        assert_eq!(tx.style, "766");
        assert_eq!(tx.transaction_type, 2);
        assert_eq!(tx.actions.len(), 1);
        assert_eq!(tx.actions[0].window, Some(0));
        match tx.data {
            Some(TransactionData::UseItem(data)) => {
                assert_eq!(data.block_pos, (8, 64, 9));
                assert_eq!(data.face, 1);
                assert_eq!(data.held.unwrap().name, "minecraft:stone");
            }
            other => panic!("unexpected data {:?}", other),
        }
    }

    #[test]
    fn inventory_transaction_click_request_minus_one_has_no_legacy_slots() {
        // Regression: a real client click sends request_id
        // -1 with NO legacy changed-slots block. The parser
        // used to read one for any nonzero id, corrupting
        // bow draw / flint-and-steel clicks. Only even ids
        // below -1 carry the block.
        let build = |request_id: i64, with_slots: bool| {
            let held = ItemStack::with_id("minecraft:stone", 64, 0, 7);
            let mut w = Writer::new();
            w.varint(request_id);
            if with_slots {
                w.varuint(1); // one container
                w.u8(0); // container id
                w.varuint(1); // one slot
                w.u8(5);
            }
            w.varuint(2); // use item
            w.varuint(0); // no actions
            w.varuint(0); // action: place
            w.varuint(0); // trigger
            w.block_pos(8, 64, 9);
            w.varint(1);
            w.varint(0);
            w.bytes(&item_wrapper_bytes(Some(&held)));
            w.vec3(8.5, 65.62, 8.5);
            w.vec3(0.5, 1.0, 0.5);
            w.varuint(12345);
            w.varuint(0);
            w.finish()
        };
        for request_id in [-1, -3, 0] {
            let tx = parse_inventory_transaction(
                &build(request_id, false),
            )
            .unwrap_or_else(|e| panic!("req {request_id}: {e}"));
            assert_eq!(tx.request_id, request_id);
            assert!(tx.changed_slots.is_empty());
            assert_eq!(tx.transaction_type, 2);
        }
        let tx = parse_inventory_transaction(&build(-2, true))
            .expect("even id below -1 carries legacy slots");
        assert_eq!(tx.changed_slots, vec![(0u8, vec![5u8])]);
    }

    fn b64url(data: &[u8]) -> String {
        const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut out = String::new();
        for chunk in data.chunks(3) {
            let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
            let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
            out.push(TABLE[(n >> 18) as usize & 63] as char);
            out.push(TABLE[(n >> 12) as usize & 63] as char);
            if chunk.len() > 1 {
                out.push(TABLE[(n >> 6) as usize & 63] as char);
            }
            if chunk.len() > 2 {
                out.push(TABLE[n as usize & 63] as char);
            }
        }
        out
    }

    #[test]
    fn login_jwt_claims() {
        let auth_claims = r#"{"xname":"Steve","xid":"123456789","leguuid":"12345678-1234-5678-1234-567812345678"}"#;
        let auth_jwt = format!("{}.{}.sig", b64url(b"{\"alg\":\"none\"}"), b64url(auth_claims.as_bytes()));
        let auth_json = format!("{{\"chain\":[\"{}\"]}}", auth_jwt);
        let client_claims = r#"{"DeviceOS":7,"SkinId":"Standard_Custom","ArmSize":"slim"}"#;
        let client_jwt = format!("{}.{}.sig", b64url(b"{\"alg\":\"none\"}"), b64url(client_claims.as_bytes()));
        let mut blob = Vec::new();
        blob.extend_from_slice(&(auth_json.len() as u32).to_le_bytes());
        blob.extend_from_slice(auth_json.as_bytes());
        blob.extend_from_slice(&(client_jwt.len() as u32).to_le_bytes());
        blob.extend_from_slice(client_jwt.as_bytes());
        let mut w = Writer::new();
        w.be32(766);
        write_byte_string(&mut w, &blob);
        let payload = w.finish();
        let info = parse_login(&payload);
        assert_eq!(info.protocol, 766);
        assert_eq!(info.username, "Steve");
        assert_eq!(info.identity.as_deref(), Some("123456789"));
        assert_eq!(uuid_to_string(&info.uuid), "12345678-1234-5678-1234-567812345678");
        assert_eq!(info.build_platform, 7);
        assert_eq!(info.skin.arm_size, "slim");
        // Fallback on garbage.
        let info = parse_login(&[0, 1]);
        assert_eq!(info.username, "Player");
        assert_eq!(info.uuid, uuid5_oid("offline:Player"));
        // Python: uuid.uuid5(uuid.NAMESPACE_OID, "offline:Player")
        assert_eq!(uuid_to_string(&info.uuid), "6746009b-ea8a-57ee-b197-f56c747e8a76");
    }

    #[test]
    fn waterdog_login_extras_forward_identity_and_ip() {
        // WaterdogPE downstream login: offline chain (no
        // xid/leguuid), client data carries the proxy's
        // Waterdog_XUID (number form) and Waterdog_IP.
        let auth_claims = r#"{"extraData":{"displayName":"Proxied","identity":""}}"#;
        let auth_jwt = format!("{}.{}.sig", b64url(b"{\"alg\":\"none\"}"), b64url(auth_claims.as_bytes()));
        let auth_json = format!("{{\"chain\":[\"{}\"]}}", auth_jwt);
        let client_claims = r#"{"DeviceOS":7,"Waterdog_XUID":2533274790395904,"Waterdog_IP":"203.0.113.7"}"#;
        let client_jwt = format!("{}.{}.sig", b64url(b"{\"alg\":\"none\"}"), b64url(client_claims.as_bytes()));
        let mut blob = Vec::new();
        blob.extend_from_slice(&(auth_json.len() as u32).to_le_bytes());
        blob.extend_from_slice(auth_json.as_bytes());
        blob.extend_from_slice(&(client_jwt.len() as u32).to_le_bytes());
        blob.extend_from_slice(client_jwt.as_bytes());
        let mut w = Writer::new();
        w.be32(766);
        write_byte_string(&mut w, &blob);
        let info = parse_login(&w.finish());
        assert_eq!(info.username, "Proxied");
        assert_eq!(info.waterdog_xuid.as_deref(), Some("2533274790395904"));
        assert_eq!(info.waterdog_ip.as_deref(), Some("203.0.113.7"));
        assert_eq!(info.identity.as_deref(), Some("2533274790395904"));
        assert_eq!(info.uuid, uuid5_oid("2533274790395904"));
        assert_ne!(info.uuid, uuid5_oid("offline:Proxied"));
    }

    #[test]
    fn skin_login_claims_decode_to_serialized_skin() {
        // Regression: login ClientData carries SkinResourcePatch /
        // SkinGeometryData / engine version / animation data as
        // base64, but PlayerList SerializedSkin carries raw bytes.
        // Forwarding the base64 text made the client reject the
        // geometry (default skin until the pause menu). Decode the
        // produced packet in exact gophertunnel v1.43
        // protocol.Skin / packet.PlayerList field order.
        let patch = br#"{"geometry":{"default":"geometry.persona_test"}}"#;
        let geometry = br#"{"format_version":"1.12.0","minecraft:geometry":[]}"#;
        let skin_pixels: Vec<u8> = (0..64 * 64 * 4).map(|i| (i % 251) as u8).collect();
        let anim_pixels = vec![7u8; 32 * 32 * 4];
        let client_claims = format!(
            concat!(
                r#"{{"DeviceOS":7,"SkinId":"persona-test","PlayFabId":"abc123","#,
                r#""SkinResourcePatch":"{}","SkinData":"{}","#,
                r#""SkinImageWidth":64,"SkinImageHeight":64,"#,
                r#""CapeData":"","CapeImageWidth":0,"CapeImageHeight":0,"#,
                r#""SkinGeometryData":"{}","SkinGeometryDataEngineVersion":"{}","#,
                r#""SkinAnimationData":"{}","CapeId":"cape-1","ArmSize":"slim","#,
                r##""SkinColor":"#b37b62","PremiumSkin":true,"PersonaSkin":true,"##,
                r#""CapeOnClassicSkin":false,"TrustedSkin":true,"#,
                r#""AnimatedImageData":[{{"ImageWidth":32,"ImageHeight":32,"#,
                r#""Image":"{}","Type":1,"Frames":2,"AnimationExpression":1}}],"#,
                r#""PersonaPieces":[{{"PieceId":"piece-1","PieceType":"persona_body","#,
                r#""PackId":"pack-1","IsDefault":true,"ProductId":""}}],"#,
                r#""PieceTintColors":[{{"PieceType":"persona_eyes","#,
                r##""Colors":["#ffa12722","#0","#0","#0"]}}]}}"##
            ),
            b64url(patch),
            b64url(&skin_pixels),
            b64url(geometry),
            b64url(b"1.12.0"),
            b64url(b""),
            b64url(&anim_pixels),
        );
        let claims = parse_json(&client_claims).unwrap();
        let skin = skin_claims_from_json(&claims);
        assert!(skin.premium_skin && skin.persona_skin);
        assert_eq!(skin.persona_pieces.len(), 1);
        assert_eq!(skin.piece_tint_colors[0].colors.len(), 4);
        assert_eq!(skin.animations.len(), 1);

        let bytes = skin_bytes(&skin);
        let mut r = Reader::new(&bytes);
        let byte_string = |r: &mut Reader| {
            let len = r.varuint().unwrap() as usize;
            r.bytes(len).unwrap().to_vec()
        };
        assert_eq!(r.string().unwrap(), "persona-test"); // SkinID
        assert_eq!(r.string().unwrap(), ""); // PlayFabID (blanked, PMMP)
        assert_eq!(byte_string(&mut r), patch); // raw JSON, not base64
        assert_eq!(r.lei32().unwrap(), 64);
        assert_eq!(r.lei32().unwrap(), 64);
        assert_eq!(byte_string(&mut r), skin_pixels);
        assert_eq!(r.lei32().unwrap(), 1); // animations
        assert_eq!(r.lei32().unwrap(), 32);
        assert_eq!(r.lei32().unwrap(), 32);
        assert_eq!(byte_string(&mut r), anim_pixels);
        assert_eq!(r.lei32().unwrap(), 1); // animation type
        assert_eq!(r.lef32().unwrap(), 2.0); // frames
        assert_eq!(r.lei32().unwrap(), 1); // expression type
        assert_eq!(r.lei32().unwrap(), 0); // cape width
        assert_eq!(r.lei32().unwrap(), 0); // cape height
        assert!(byte_string(&mut r).is_empty()); // cape data
        assert_eq!(byte_string(&mut r), geometry); // raw JSON, not base64
        assert_eq!(byte_string(&mut r), b"1.12.0"); // engine version
        assert!(byte_string(&mut r).is_empty()); // animation data
        assert_eq!(r.string().unwrap(), ""); // CapeId dropped: no valid cape pixels (072-skin)
        let full_id = r.string().unwrap(); // FullID: present + unique (PMMP uuid4)
        assert_eq!(full_id.len(), 36, "FullID must be a UUID, got {full_id:?}");
        assert!(parse_uuid_str(&full_id).is_some());
        assert_eq!(r.string().unwrap(), "slim");
        assert_eq!(r.string().unwrap(), "#b37b62");
        assert_eq!(r.lei32().unwrap(), 1); // persona pieces
        assert_eq!(r.string().unwrap(), "piece-1");
        assert_eq!(r.string().unwrap(), "persona_body");
        assert_eq!(r.string().unwrap(), "pack-1");
        assert!(r.bool().unwrap());
        assert_eq!(r.string().unwrap(), "");
        assert_eq!(r.lei32().unwrap(), 1); // piece tint colours
        assert_eq!(r.string().unwrap(), "persona_eyes");
        assert_eq!(r.lei32().unwrap(), 4);
        assert_eq!(r.string().unwrap(), "#ffa12722");
        assert_eq!(r.string().unwrap(), "#0");
        assert_eq!(r.string().unwrap(), "#0");
        assert_eq!(r.string().unwrap(), "#0");
        assert!(r.bool().unwrap()); // PremiumSkin
        assert!(r.bool().unwrap()); // PersonaSkin
        assert!(!r.bool().unwrap()); // PersonaCapeOnClassicSkin
        assert!(r.bool().unwrap()); // PrimaryUser
        assert!(r.bool().unwrap()); // OverrideAppearance
        assert_eq!(r.remaining(), 0, "no trailing bytes in SerializedSkin");

        // PlayerList wrapper: trusted-skin trailer after the entry.
        let mut player = sample_player();
        player.skin = skin;
        let packet = player_list_packet(&player);
        let mut r = Reader::new(&packet);
        assert_eq!(r.varuint().unwrap(), PK_PLAYER_LIST);
        assert_eq!(r.u8().unwrap(), 0); // ADD
        assert_eq!(r.varuint().unwrap(), 1); // entries
        assert!(r.bytes(16).is_some()); // uuid
        assert_eq!(r.varint().unwrap(), player.runtime_id);
        assert_eq!(r.string().unwrap(), player.username);
        assert_eq!(r.string().unwrap(), ""); // xuid
        assert_eq!(r.string().unwrap(), ""); // platform chat id
        assert_eq!(r.lei32().unwrap(), player.build_platform);
        // Skip the SerializedSkin (same bytes as above).
        assert!(r.bytes(bytes.len()).is_some());
        assert!(!r.bool().unwrap()); // teacher
        assert!(!r.bool().unwrap()); // host
        assert!(!r.bool().unwrap()); // sub-client
        assert!(r.bool().unwrap()); // Skin.Trusted trailer
        assert_eq!(r.remaining(), 0, "no trailing bytes in PlayerList");
    }

    #[test]
    fn skin_072_steve_fallback_and_full_id() {
        // 072-skin: missing/invalid login skin -> valid Steve, never
        // the old all-transparent blank; FullID present, stable for
        // the same skin, different for a different skin.
        let decode = |bytes: &[u8]| {
            let mut r = Reader::new(bytes);
            let byte_string = |r: &mut Reader| {
                let len = r.varuint().unwrap() as usize;
                r.bytes(len).unwrap().to_vec()
            };
            let skin_id = r.string().unwrap();
            assert_eq!(r.string().unwrap(), ""); // PlayFabID blanked
            let patch = byte_string(&mut r);
            let (w, h) = (r.lei32().unwrap(), r.lei32().unwrap());
            let pixels = byte_string(&mut r);
            assert_eq!(r.lei32().unwrap(), 0); // animations
            let (cw, ch) = (r.lei32().unwrap(), r.lei32().unwrap());
            let cape = byte_string(&mut r);
            let geom = byte_string(&mut r);
            let version = byte_string(&mut r);
            let _anim_doc = byte_string(&mut r);
            let cape_id = r.string().unwrap();
            let full_id = r.string().unwrap();
            let arm = r.string().unwrap();
            let _color = r.string().unwrap();
            assert_eq!(r.lei32().unwrap(), 0); // persona pieces
            assert_eq!(r.lei32().unwrap(), 0); // piece tints
            let premium = r.bool().unwrap();
            let persona = r.bool().unwrap();
            let _cape_classic = r.bool().unwrap();
            assert!(r.bool().unwrap()); // PrimaryUser
            let override_appearance = r.bool().unwrap();
            assert_eq!(r.remaining(), 0, "no trailing SerializedSkin bytes");
            (skin_id, patch, w, h, pixels, cw, ch, cape, geom, version,
             cape_id, full_id, arm, premium, persona,
             override_appearance)
        };

        // No skin at all (default claims): Steve.
        let empty = SkinClaims::default();
        assert!(!skin_is_usable(&empty));
        let (id, patch, w, h, pixels, cw, ch, cape, geom, version,
             cape_id, full_id, arm, premium, persona,
             override_appearance) =
            decode(&skin_bytes(&empty));
        assert!(!override_appearance,
            "server-made Steve must not override the client's own skin");
        assert_eq!(id, "Standard_Custom");
        assert_eq!(patch, br#"{"geometry":{"default":"geometry.humanoid.custom"}}"#);
        assert_eq!((w, h), (64, 64));
        assert_eq!(pixels, default_steve_skin_data());
        assert!(pixels.chunks_exact(4).any(|px| px[3] == 255),
            "Steve fallback must be opaque, not the old blank");
        // Face/shirt/trousers spot checks in classic UV layout.
        let px = |x: usize, y: usize| &pixels[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4];
        assert_eq!(px(10, 12), [82, 61, 137, 255]); // eye iris
        assert_eq!(px(24, 26), [0, 168, 168, 255]); // torso front shirt
        assert_eq!(px(6, 24), [62, 62, 176, 255]); // right leg front trousers
        assert_eq!((cw, ch), (0, 0));
        assert!(cape.is_empty() && geom.is_empty() && cape_id.is_empty());
        assert_eq!(version, b"1.21.50");
        assert_eq!(arm, "wide");
        assert!(!premium && !persona);
        assert!(parse_uuid_str(&full_id).is_some(), "FullID {full_id:?}");
        // Stable across resends, different for a different skin.
        assert_eq!(decode(&skin_bytes(&empty)).11, full_id);
        let mut other = SkinClaims::default();
        other.skin_data_b64 = b64url(&vec![9u8; 64 * 64 * 4]);
        other.skin_image_width = 64;
        other.skin_image_height = 64;
        assert!(skin_is_usable(&other));
        assert_ne!(decode(&skin_bytes(&other)).11, full_id);

        // Invalid sizes / all-transparent pixels also fall back.
        for bad in [
            vec![1u8; 100],
            vec![0u8; 64 * 64 * 4],
        ] {
            let mut claims = SkinClaims::default();
            claims.skin_data_b64 = b64url(&bad);
            claims.skin_image_width = 64;
            claims.skin_image_height = 64;
            claims.premium_skin = true;
            claims.persona_skin = true;
            claims.cape_id = "orphan-cape".into();
            let out = decode(&skin_bytes(&claims));
            assert_eq!(out.4, default_steve_skin_data());
            assert_eq!(out.10, "", "orphan CapeId dropped with fallback");
            assert!(!out.13 && !out.14, "no premium/persona on Steve");
        }

        // Valid skin + invalid cape: cape and CapeId dropped together.
        let mut claims = SkinClaims::default();
        claims.skin_id = "custom-1".into();
        claims.skin_data_b64 = b64url(&vec![7u8; 64 * 32 * 4]);
        claims.skin_image_width = 64;
        claims.skin_image_height = 32;
        claims.cape_data_b64 = b64url(&vec![3u8; 10]);
        claims.cape_image_width = 64;
        claims.cape_image_height = 32;
        claims.cape_id = "cape-x".into();
        let out = decode(&skin_bytes(&claims));
        assert!(out.15,
            "relayed client skin must override (it is the client's own)");
        assert_eq!(out.0, "custom-1");
        assert_eq!((out.2, out.3), (64, 32));
        assert_eq!((out.5, out.6), (0, 0));
        assert!(out.7.is_empty());
        assert_eq!(out.10, "");

        // Patch naming a non-built-in (persona) geometry with
        // no geometry data: repaired to built-in humanoid,
        // client pixels kept -- relaying the patch alone
        // leaves the client modelless/default.
        let mut claims = SkinClaims::default();
        claims.skin_data_b64 = b64url(&vec![7u8; 64 * 64 * 4]);
        claims.skin_image_width = 64;
        claims.skin_image_height = 64;
        claims.skin_resource_patch = b64url(
            br#"{"geometry":{"default":"geometry.humanoid.persona_x"}}"#);
        let out = decode(&skin_bytes(&claims));
        assert_eq!(out.1,
            br#"{"geometry":{"default":"geometry.humanoid.custom"}}"#);
        assert_eq!(out.4, vec![7u8; 64 * 64 * 4]);

        // PlayerSkin update packet: uuid + skin + names + trusted.
        let mut player = sample_player();
        player.skin = SkinClaims::default();
        let packet = player_skin_packet(&player);
        let mut r = Reader::new(&packet);
        assert_eq!(r.varuint().unwrap(), PK_PLAYER_SKIN);
        assert!(r.bytes(16).is_some()); // uuid
        let skin = skin_bytes(&player.skin);
        assert!(r.bytes(skin.len()).is_some());
        assert_eq!(r.string().unwrap(), ""); // new skin name
        assert_eq!(r.string().unwrap(), ""); // old skin name
        assert!(r.bool().unwrap()); // trusted trailer
        assert_eq!(r.remaining(), 0, "no trailing PlayerSkin bytes");
    }

    #[test]
    fn bh_skin_full_id_covers_all_relayed_material() {
        // FullID is the client's cache key: changing only
        // geometry / cape / arm size / persona pieces (same
        // id, pixels and patch) must still change it, or a
        // client holding the old FullID keeps the old model.
        fn full_id_of(claims: &SkinClaims) -> String {
            let bytes = skin_bytes(claims);
            let mut r = Reader::new(&bytes);
            let skip_bytes = |r: &mut Reader| {
                let len = r.varuint().unwrap() as usize;
                assert!(r.bytes(len).is_some());
            };
            r.string().unwrap(); // SkinID
            r.string().unwrap(); // PlayFabID
            skip_bytes(&mut r); // resource patch
            r.lei32().unwrap();
            r.lei32().unwrap();
            skip_bytes(&mut r); // skin pixels
            for _ in 0..r.lei32().unwrap() {
                r.lei32().unwrap();
                r.lei32().unwrap();
                skip_bytes(&mut r);
                r.lei32().unwrap();
                r.lef32().unwrap();
                r.lei32().unwrap();
            }
            r.lei32().unwrap();
            r.lei32().unwrap();
            skip_bytes(&mut r); // cape pixels
            skip_bytes(&mut r); // geometry
            skip_bytes(&mut r); // engine version
            skip_bytes(&mut r); // animation data
            r.string().unwrap(); // CapeID
            r.string().unwrap() // FullID
        }
        let base = || {
            let mut c = SkinClaims::default();
            c.skin_id = "custom-1".into();
            c.skin_data_b64 = b64url(&vec![7u8; 64 * 64 * 4]);
            c.skin_image_width = 64;
            c.skin_image_height = 64;
            c.skin_resource_patch = b64url(
                br#"{"geometry":{"default":"geometry.custom"}}"#);
            c
        };
        let base_id = full_id_of(&base());
        assert_eq!(full_id_of(&base()), base_id, "stable resend");

        let mut geom = base();
        geom.skin_geometry_data =
            b64url(br#"{"format_version":"1.12.0"}"#);
        assert_ne!(full_id_of(&geom), base_id, "geometry-only");

        let mut cape = base();
        cape.cape_data_b64 = b64url(&vec![3u8; 64 * 32 * 4]);
        cape.cape_image_width = 64;
        cape.cape_image_height = 32;
        cape.cape_id = "cape-1".into();
        assert_ne!(full_id_of(&cape), base_id, "cape-only");

        let mut slim = base();
        slim.arm_size = "slim".into();
        assert_ne!(full_id_of(&slim), base_id, "arm-size-only");

        let mut piece = base();
        piece.persona_skin = true;
        piece.persona_pieces.push(PersonaPieceClaim {
            piece_id: "piece-1".into(),
            piece_type: "persona_body".into(),
            pack_id: "pack-1".into(),
            is_default: true,
            product_id: String::new(),
        });
        assert_ne!(full_id_of(&piece), base_id, "persona-only");
    }

    #[test]
    fn bh_skin_relay_bounds() {
        // Oversized login-skin material must not inflate the
        // PlayerList/PlayerSkin broadcast: documents over the
        // cap fall back / drop, animations are count- and
        // byte-capped, overlong ids are replaced/dropped.
        let mut claims = SkinClaims::default();
        claims.skin_data_b64 = b64url(&vec![7u8; 64 * 64 * 4]);
        claims.skin_image_width = 64;
        claims.skin_image_height = 64;
        claims.skin_id = "x".repeat(MAX_SKIN_ID_BYTES + 1);
        claims.skin_color = "c".repeat(65);
        // Patch/geometry/animation docs over the cap.
        let big_doc = format!(
            "{{\"geometry\":{{\"default\":\"g\"}},\"pad\":\"{}\"}}",
            "p".repeat(MAX_SKIN_DOCUMENT_BYTES));
        claims.skin_resource_patch = big_doc.clone();
        claims.skin_geometry_data = big_doc;
        // 40 valid 32x32 animations: capped at 16.
        claims.animations = (0..40)
            .map(|_| SkinAnimationClaim {
                image_width: 32,
                image_height: 32,
                image_b64: b64url(&vec![3u8; 32 * 32 * 4]),
                animation_type: 1,
                frames: 2.0,
                expression_type: 0,
            })
            .collect();
        // One overlong persona piece + one valid piece.
        claims.persona_pieces = vec![
            PersonaPieceClaim {
                piece_id: "y".repeat(MAX_SKIN_ID_BYTES + 1),
                ..Default::default()
            },
            PersonaPieceClaim {
                piece_id: "piece-ok".into(),
                ..Default::default()
            },
        ];
        let bytes = skin_bytes(&claims);
        assert!(bytes.len() < 128 * 1024,
                "bounded skin {}B", bytes.len());
        let mut r = Reader::new(&bytes);
        let byte_string = |r: &mut Reader| {
            let len = r.varuint().unwrap() as usize;
            r.bytes(len).unwrap().to_vec()
        };
        assert_eq!(r.string().unwrap(), "Standard_Custom");
        assert_eq!(r.string().unwrap(), "");
        // Over-cap patch replaced by the built-in humanoid.
        assert_eq!(byte_string(&mut r),
                   br#"{"geometry":{"default":"geometry.humanoid.custom"}}"#);
        assert_eq!(r.lei32().unwrap(), 64);
        assert_eq!(r.lei32().unwrap(), 64);
        assert_eq!(byte_string(&mut r).len(), 64 * 64 * 4);
        assert_eq!(r.lei32().unwrap(),
                   MAX_SKIN_ANIMATIONS as i32);
        for _ in 0..MAX_SKIN_ANIMATIONS {
            assert_eq!(r.lei32().unwrap(), 32);
            assert_eq!(r.lei32().unwrap(), 32);
            assert_eq!(byte_string(&mut r).len(), 32 * 32 * 4);
            assert_eq!(r.lei32().unwrap(), 1);
            assert_eq!(r.lef32().unwrap(), 2.0);
            assert_eq!(r.lei32().unwrap(), 0);
        }
        assert_eq!(r.lei32().unwrap(), 0); // cape w
        assert_eq!(r.lei32().unwrap(), 0); // cape h
        assert!(byte_string(&mut r).is_empty()); // cape data
        assert!(byte_string(&mut r).is_empty()); // geometry dropped
        assert_eq!(byte_string(&mut r), b"1.21.50");
        assert!(byte_string(&mut r).is_empty()); // anim doc
        assert_eq!(r.string().unwrap(), ""); // cape id
        assert_eq!(r.string().unwrap().len(), 36); // FullID
        assert_eq!(r.string().unwrap(), "wide");
        assert_eq!(r.string().unwrap(), "#0"); // colour capped
        assert_eq!(r.lei32().unwrap(), 1); // only valid piece
        assert_eq!(r.string().unwrap(), "piece-ok");
        assert_eq!(r.string().unwrap(), "");
        assert_eq!(r.string().unwrap(), "");
        assert!(!r.bool().unwrap());
        assert_eq!(r.string().unwrap(), "");
        assert_eq!(r.lei32().unwrap(), 0); // tints
        assert!(!r.bool().unwrap()); // premium
        assert!(!r.bool().unwrap()); // persona
        assert!(!r.bool().unwrap()); // cape on classic
        assert!(r.bool().unwrap()); // PrimaryUser
        assert!(r.bool().unwrap()); // OverrideAppearance
        assert_eq!(r.remaining(), 0);
        // Oversized skin pixels: not usable, Steve fallback.
        let mut huge = SkinClaims::default();
        huge.skin_data_b64 =
            "A".repeat(((128 * 128 * 4 + 2) / 3) * 4 + 8);
        assert!(!skin_is_usable(&huge));
    }

    #[test]
    fn small_parsers() {
        assert_eq!(parse_request_network_settings(&766u32.to_be_bytes()).unwrap(), 766);
        let text = text_packet("hello", Some("Steve"));
        let msg = parse_text(&text[1..]).unwrap();
        assert_eq!(msg.source.as_deref(), Some("Steve"));
        assert_eq!(msg.message, "hello");

        // CommandRequest with origin echo.
        let mut w = Writer::new();
        w.string("/gamemode creative");
        w.varuint(0); // origin: player
        w.bytes(&[9u8; 16]);
        w.string("req-1");
        let payload = w.finish();
        let req = parse_command_request(&payload).unwrap();
        assert_eq!(req.command, "/gamemode creative");
        assert_eq!(req.origin.request_id, "req-1");
        assert_eq!(req.origin.raw.len(), payload.len() - (1 + "/gamemode creative".len()));

        let mut w = Writer::new();
        w.u8(6);
        w.varuint(42);
        let interact = parse_interact(&w.finish()).unwrap();
        assert_eq!(interact.action, 6);
        assert_eq!(interact.target_runtime_id, 42);

        let mut w = Writer::new();
        w.varuint(42);
        w.varint(ACTION_START_BREAK);
        w.block_pos(1, 64, 2);
        w.block_pos(1, 64, 2);
        w.varint(1);
        let action = parse_player_action(&w.finish()).unwrap();
        assert_eq!(action.block_pos, (1, 64, 2));

        assert_eq!(parse_container_close(&[3, 255, 1]).unwrap().window_id, 3);
        let mut w = Writer::new();
        w.varint(6);
        assert_eq!(parse_request_chunk_radius(&w.finish()).unwrap(), 6);
        let hotbar = parse_player_hotbar(&player_hotbar_raw(4)[1..]).unwrap();
        assert_eq!(hotbar.selected_slot, 4);
        let mut w = Writer::new();
        w.varint(9);
        w.u8(1);
        w.bool(true);
        w.lef32(0.0);
        let ability = parse_request_ability(&w.finish()).unwrap();
        assert_eq!(ability.ability_id, 9);
        assert!(ability.bool_value);
        let mut w = Writer::new();
        w.signed_block_pos(5, 70, 6);
        w.bool(true);
        let pick = parse_block_pick_request(&w.finish()).unwrap();
        assert_eq!(pick.block_pos, (5, 70, 6));
        assert_eq!(pick.add_user_data, Some(true));
    }

    #[test]
    fn creative_entries_sane() {
        let items = creative_items();
        assert!(items.len() > 1000);
        assert!(items.iter().all(|s| s.name != "minecraft:air"));
        assert!(creative_item(1).is_some());
        assert!(creative_item(0).is_none());
        let packet = creative_content_packet();
        let mut r = Reader::new(&packet);
        assert_eq!(r.varuint(), Some(PK_CREATIVE_CONTENT));
        assert_eq!(r.varuint(), Some(creative_menu().len() as u64));
    }

    #[test]
    fn creative_sorted_by_gameplay_key() {
        let items = creative_items();
        let catalog = crate::inventory::creative_catalog();
        assert_eq!(catalog.len(), 1713);
        assert!(items.len() > catalog.len());
        assert_eq!(items[0].name, "minecraft:oak_planks");
        assert!(items.iter().zip(catalog.iter()).all(|(a, b)| {
            a.name == b.name && a.meta == b.meta
                && a.block_runtime_id == b.block_runtime_id()
                && a.nbt.is_some() == b.nbt_b64.is_some()
        }));
        let sorted = crate::inventory::creative_content_list_sorted();
        assert_eq!(sorted.len(), creative_menu().len());
        for (stack, &(i, _)) in sorted.iter().zip(creative_menu()) {
            assert_eq!(stack.name, items[i].name);
            assert_eq!(stack.meta, items[i].meta);
            assert_eq!(stack.nbt, items[i].nbt);
        }
    }



    // --- CraftingData decoding, mirroring gophertunnel v1.43.0 ---
    fn skip_descriptor(r: &mut Reader) {
        match r.u8().expect("descriptor kind") {
            0 => {} // invalid: no payload
            1 => {
                let id = r.lei16().expect("descriptor network id");
                if id != 0 {
                    r.lei16().expect("descriptor metadata");
                }
            }
            other => panic!("unexpected descriptor kind {other}"),
        }
        r.varint().expect("descriptor count");
    }

    fn skip_plain_item(r: &mut Reader) {
        let id = r.varint().expect("item network id");
        assert_ne!(id, 0, "recipe output must not be air");
        r.le16().expect("item count");
        r.varuint().expect("item metadata");
        r.varint().expect("item block runtime id");
        let extra_len = r.varuint().expect("item extra len") as usize;
        r.bytes(extra_len).expect("item extra data");
    }

    /// Decode the whole packet; returns (type, recipe id, station)
    /// per recipe (furnace recipes have no id -> empty string).
    fn decode_crafting_data(packet: &[u8]) -> Vec<(i64, String, String)> {
        let mut r = Reader::new(packet);
        assert_eq!(r.varuint(), Some(PK_CRAFTING_DATA));
        let count = r.varuint().expect("recipe count") as usize;
        let mut out = Vec::with_capacity(count);
        let mut network_ids = std::collections::HashSet::new();
        for _ in 0..count {
            let ty = r.varint().expect("recipe type");
            match ty {
                0 => {
                    // shapeless / stonecutting
                    let id = r.string().expect("recipe id");
                    let inputs = r.varuint().expect("input count");
                    assert!((1..=9).contains(&inputs), "{id}: {inputs} inputs");
                    for _ in 0..inputs {
                        skip_descriptor(&mut r);
                    }
                    let outputs = r.varuint().expect("output count");
                    for _ in 0..outputs {
                        skip_plain_item(&mut r);
                    }
                    r.bytes(16).expect("uuid");
                    let block = r.string().expect("station block");
                    r.varint().expect("priority");
                    assert_eq!(r.u8(), Some(1), "{id}: unlock context");
                    let nid = r.varuint().expect("network id");
                    assert!(nid != 0 && network_ids.insert(nid), "{id}: network id {nid}");
                    out.push((ty, id, block));
                }
                1 => {
                    // shaped
                    let id = r.string().expect("recipe id");
                    let width = r.varint().expect("width");
                    let height = r.varint().expect("height");
                    assert!((1..=3).contains(&width) && (1..=3).contains(&height), "{id}");
                    for _ in 0..(width * height) {
                        skip_descriptor(&mut r);
                    }
                    let outputs = r.varuint().expect("output count");
                    for _ in 0..outputs {
                        skip_plain_item(&mut r);
                    }
                    r.bytes(16).expect("uuid");
                    let block = r.string().expect("station block");
                    r.varint().expect("priority");
                    r.bool().expect("assume symmetry");
                    assert_eq!(r.u8(), Some(1), "{id}: unlock context");
                    let nid = r.varuint().expect("network id");
                    assert!(nid != 0 && network_ids.insert(nid), "{id}: network id {nid}");
                    out.push((ty, id, block));
                }
                2 => {
                    // furnace family
                    let input = r.varint().expect("furnace input id");
                    assert_ne!(input, 0);
                    skip_plain_item(&mut r);
                    let block = r.string().expect("station block");
                    out.push((ty, String::new(), block));
                }
                8 => {
                    // smithing transform
                    let id = r.string().expect("recipe id");
                    for _ in 0..3 {
                        skip_descriptor(&mut r);
                    }
                    skip_plain_item(&mut r);
                    let block = r.string().expect("station block");
                    let nid = r.varuint().expect("network id");
                    assert!(nid != 0 && network_ids.insert(nid), "{id}: network id {nid}");
                    out.push((ty, id, block));
                }
                other => panic!("unexpected recipe type {other}"),
            }
        }
        assert_eq!(r.varuint(), Some(0), "potion recipes");
        assert_eq!(r.varuint(), Some(0), "potion container change recipes");
        assert_eq!(r.varuint(), Some(0), "material reducers");
        assert_eq!(r.bool(), Some(true), "clear recipes");
        assert_eq!(r.remaining(), 0, "trailing bytes after CraftingData");
        out
    }

    #[test]
    fn crafting_data_packet_decodes_fully() {
        let (encoded, skipped) = crafting_data_stats();
        let total = crate::crafting::recipes().len();
        assert_eq!(encoded + skipped, total);
        assert!(encoded > 800, "only {encoded}/{total} recipes encoded ({skipped} skipped)");

        let recipes = decode_crafting_data(&crafting_data_packet());
        assert_eq!(recipes.len(), encoded);

        // Unique recipe ids on the wire (furnace recipes have none).
        let mut ids = std::collections::HashSet::new();
        for (_, id, _) in &recipes {
            if !id.is_empty() {
                assert!(ids.insert(id.clone()), "duplicate recipe id {id}");
            }
        }
        let has = |ty: i64, block: &str| {
            recipes.iter().any(|(t, _, b)| *t == ty && b == block)
        };
        assert!(has(1, "crafting_table"), "shaped recipes present");
        assert!(has(0, "crafting_table"), "shapeless recipes present");
        assert!(has(0, "stonecutter"), "stonecutting recipes present");
        assert!(has(2, "furnace"), "smelting recipes present");
        assert!(has(2, "blast_furnace"), "blasting recipes present");
        assert!(has(2, "smoker"), "smoking recipes present");
        assert!(has(2, "campfire"), "campfire recipes present");
        assert!(has(8, "smithing_table"), "smithing recipes present");
        assert!(ids.contains("minecraft:stick"), "stick recipe present");
        assert!(ids.contains("minecraft:crafting_table"), "crafting table recipe present");
    }

    #[test]
    fn recipe_encodable_rejects_bad_stonecutting_and_shapeless_counts() {
        // Regression: Stonecutting shared the furnace
        // guard (one named input, count unchecked) but
        // encodes through the shapeless arm, which
        // expands the count into ingredient descriptors
        // -- count 0 sent an ingredient-less recipe and
        // a negative count cast to a huge varuint
        // descriptor count. Shapeless summed counts in
        // i32, so two i32::MAX counts overflowed before
        // the range check.
        use crate::crafting::{Recipe, RecipeKind, Stack};
        let recipe = |kind, inputs: Vec<(&str, i32)>| Recipe {
            id: "minecraft:test".into(),
            kind,
            inputs: inputs
                .into_iter()
                .map(|(n, c)| (n.to_string(), c))
                .collect(),
            pattern: None,
            output: Stack {
                name: "minecraft:stone".into(),
                count: 1,
                meta: 0,
                bundle: None,
                nbt: None,
            },
            xp: 0.0,
            cook_ticks: 0,
        };
        let stone = "minecraft:stone";
        assert!(recipe_encodable(&recipe(
            RecipeKind::Stonecutting, vec![(stone, 1)])));
        for bad in [0, -1, 2, i32::MAX] {
            assert!(!recipe_encodable(&recipe(
                RecipeKind::Stonecutting, vec![(stone, bad)])),
                "stonecutting count {bad} must be skipped");
        }
        assert!(recipe_encodable(&recipe(
            RecipeKind::Shapeless, vec![(stone, 9)])));
        assert!(!recipe_encodable(&recipe(
            RecipeKind::Shapeless,
            vec![(stone, i32::MAX), (stone, i32::MAX)])));
        assert!(!recipe_encodable(&recipe(
            RecipeKind::Shapeless, vec![(stone, 0)])));
        // Furnace family keeps its previous guard: the
        // count never reaches the wire there.
        assert!(recipe_encodable(&recipe(
            RecipeKind::Smelting, vec![(stone, 1)])));
    }

    #[test]
    fn container_open_block_actor_id_minus_one() {
        // 0.7.1 chest root cause: a BLOCK container open must
        // carry target actor id -1 (PocketMine blockInv), not
        // the clicking player's runtime id — the real client
        // otherwise treats it as an entity container and the
        // chest silently never opens.
        // window 1, type 0 (container), pos (1,64,-2), id -1:
        // UBlockPos = varint(1)=02, varuint(64)=40,
        // varint(-2)=03; varint(-1)=01.
        assert_eq!(
            container_open_block_packet(1, 0, (1, 64, -2)),
            vec![PK_CONTAINER_OPEN as u8, 1, 0, 0x02, 0x40, 0x03, 0x01]);
        // Entity form keeps the real id (player inventory).
        let pkt = container_open_packet(1, WINDOW_TYPE_INVENTORY, 12345);
        assert_eq!(pkt[1], 1);
        assert_eq!(pkt[2], 0xFF); // type -1 as byte
        assert!(pkt.len() > 7);
        // Window types pinned to gophertunnel ContainerType*.
        use crate::containers::ContainerKind::*;
        assert_eq!(Chest.window_type(), 0);
        assert_eq!(TrappedChest.window_type(), 0);
        assert_eq!(EnderChest.window_type(), 0);
        assert_eq!(Barrel.window_type(), 0);
        assert_eq!(CraftingTable.window_type(), 1);
        assert_eq!(Furnace.window_type(), 2);
        assert_eq!(Hopper.window_type(), 8);
        assert_eq!(ChestMinecart.window_type(), 10);
        assert_eq!(SmithingTable.window_type(), 33);
        assert_eq!(Crafter.window_type(), 36);
    }

    #[test]
    fn container_open_block_sequence_order() {
        use crate::containers::{
            dynamic_container_id, BlockEntity, BlockPos,
            ContainerKind};
        // Single chest: BlockActorData, ContainerOpen(-1),
        // InventoryContent(27, dynamic 63 + storage item).
        let e = BlockEntity::new(ContainerKind::Chest,
            BlockPos::new(0, 1, 64, -2));
        let view: Vec<Option<ItemStack>> = vec![None; 27];
        let dyn_id = dynamic_container_id(e.pos);
        let seq = container_open_block_sequence(
            &e, None, 5, &view, Some(dyn_id));
        assert_eq!(seq.len(), 3);
        assert_eq!(seq[0][0], PK_BLOCK_ACTOR_DATA as u8);
        assert_eq!(seq[1],
            container_open_block_packet(5, 0, (1, 64, -2)));
        assert_eq!(seq[2][0], PK_INVENTORY_CONTENT as u8);
        assert_eq!(seq[2][1], 5); // window id
        assert_eq!(seq[2][2], 27); // slot count
        // Dynamic id + storage item tail present.
        let tail = &seq[2][3 + 27..];
        assert_eq!(tail[0], 63);
        assert_eq!(tail[1], 1);
        assert_eq!(&tail[2..6], &dyn_id.to_le_bytes());
        assert!(tail.len() > 7, "storage item: {tail:?}");
        // Double chest: both BEs first, one 54-slot content.
        let mut a = BlockEntity::new(ContainerKind::Chest,
            BlockPos::new(0, 0, 64, 0));
        let mut b = BlockEntity::new(ContainerKind::Chest,
            BlockPos::new(0, 1, 64, 0));
        a.paired_with = Some(b.pos);
        b.paired_with = Some(a.pos);
        let view54: Vec<Option<ItemStack>> = vec![None; 54];
        let seq = container_open_block_sequence(
            &a, Some(&b), 6, &view54,
            Some(dynamic_container_id(a.pos)));
        assert_eq!(seq.len(), 4);
        assert_eq!(seq[0][0], PK_BLOCK_ACTOR_DATA as u8);
        assert_eq!(seq[1][0], PK_BLOCK_ACTOR_DATA as u8);
        assert_eq!(seq[2][0], PK_CONTAINER_OPEN as u8);
        assert_eq!(seq[3][0], PK_INVENTORY_CONTENT as u8);
        assert_eq!(seq[3][2], 54);
        // Non-BE station (crafting table): no BlockActorData,
        // open still carries actor id -1.
        let t = BlockEntity::new(ContainerKind::CraftingTable,
            BlockPos::new(0, 0, 64, 0));
        let view9: Vec<Option<ItemStack>> = vec![None; 9];
        let seq = container_open_block_sequence(
            &t, None, 7, &view9, None);
        assert_eq!(seq.len(), 2);
        assert_eq!(seq[0],
            container_open_block_packet(7, 1, (0, 64, 0)));
    }

    #[test]
    fn update_block_flags_exact_bytes() {
        // pos (1,64,-2), runtime 123: flags byte differs only.
        let base = update_block_packet(1, 64, -2, 123);
        assert_eq!(base, vec![
            PK_UPDATE_BLOCK as u8, 0x02, 0x40, 0x03, 123,
            UPDATE_BLOCK_FLAGS_ALL as u8, 0]);
        let prio = update_block_priority_packet(1, 64, -2, 123);
        assert_eq!(prio, vec![
            PK_UPDATE_BLOCK as u8, 0x02, 0x40, 0x03, 123,
            UPDATE_BLOCK_FLAGS_ALL_PRIORITY as u8, 0]);
        assert_eq!(UPDATE_BLOCK_FLAGS_ALL, 3);
        assert_eq!(UPDATE_BLOCK_FLAGS_ALL_PRIORITY, 11);
    }

    #[test]
    fn block_actor_data_chest_exact_bytes() {
        use crate::containers::{BlockEntity, BlockPos, ContainerKind};
        let e = BlockEntity::new(ContainerKind::Chest,
            BlockPos::new(0, 1, 64, -2));
        let pkt = block_actor_data_packet(&e).unwrap();
        // 0x38 | UBlockPos(1,64,-2) | network NBT compound:
        // id="Chest", x=1, y=64, z=-2, isMovable=1, Items=[]
        // (int = zigzag varint, string len = varuint).
        let mut want = vec![0x38, 0x02, 0x40, 0x03, 0x0A, 0x00];
        want.extend_from_slice(b"\x08\x02id\x05Chest");
        want.extend_from_slice(b"\x03\x01x\x02");
        want.extend_from_slice(b"\x03\x01y\x80\x01");
        want.extend_from_slice(b"\x03\x01z\x03");
        want.extend_from_slice(b"\x01\x09isMovable\x01");
        want.extend_from_slice(b"\x09\x05Items\x0A\x00");
        want.push(0x00);
        assert_eq!(pkt, want);
        // Non-BE stations send nothing.
        let anvil = BlockEntity::new(ContainerKind::Anvil,
            BlockPos::new(0, 0, 64, 0));
        assert!(block_actor_data_packet(&anvil).is_none());
        assert!(block_entity_nbt_bytes(&anvil).is_none());
    }

    #[test]
    fn block_entity_nbt_kinds() {
        use crate::containers::{
            BlockEntity, BlockPos, ContainerKind, Stack};
        let has = |e: &BlockEntity, needle: &[u8]| {
            block_entity_nbt_bytes(e).unwrap()
                .windows(needle.len()).any(|w| w == needle)
        };
        // Double chest pair fields + item entry.
        let mut chest = BlockEntity::new(ContainerKind::Chest,
            BlockPos::new(0, 0, 64, 0));
        chest.paired_with = Some(BlockPos::new(0, 1, 64, 0));
        chest.slots[3] = Some(Stack::new("minecraft:diamond", 5));
        chest.custom_name = Some("Loot".into());
        assert!(has(&chest, b"pairx"));
        assert!(has(&chest, b"pairlead"));
        assert!(has(&chest, b"minecraft:diamond"));
        assert!(has(&chest, b"CustomName"));
        // Furnace burn/cook shorts, brewing fuel, beacon levels.
        let mut furnace = BlockEntity::new(ContainerKind::Furnace,
            BlockPos::new(0, 0, 64, 0));
        furnace.burn_ticks_left = 100;
        assert!(has(&furnace, b"BurnTime"));
        assert!(has(&furnace, b"CookTime"));
        let mut brew = BlockEntity::new(ContainerKind::BrewingStand,
            BlockPos::new(0, 0, 64, 0));
        brew.brew_fuel = 17;
        assert!(has(&brew, b"BrewTime"));
        assert!(has(&brew, b"FuelAmount"));
        let mut beacon = BlockEntity::new(ContainerKind::Beacon,
            BlockPos::new(0, 0, 64, 0));
        beacon.beacon_levels = 4;
        assert!(has(&beacon, b"Levels"));
        assert!(!has(&beacon, b"Items"));
        // Ender chest: BE exists, no Items (per-player contents).
        let ender = BlockEntity::new(ContainerKind::EnderChest,
            BlockPos::new(0, 0, 64, 0));
        assert!(has(&ender, b"EnderChest"));
        assert!(!has(&ender, b"Items"));
        // Sign front/back text, shulker facing, crafter disabled.
        let mut sign = BlockEntity::new(ContainerKind::Sign,
            BlockPos::new(0, 0, 64, 0));
        sign.sign_lines[0] = "hello".into();
        assert!(has(&sign, b"FrontText"));
        assert!(has(&sign, b"hello"));
        let shulker = BlockEntity::new(ContainerKind::ShulkerBox,
            BlockPos::new(0, 0, 64, 0));
        assert!(has(&shulker, b"facing"));
        let mut crafter = BlockEntity::new(ContainerKind::Crafter,
            BlockPos::new(0, 0, 64, 0));
        crafter.disabled_slots = 0b101;
        assert!(has(&crafter, b"disabled_slots"));
        // Chunk tail concatenates compounds, skips non-BE kinds.
        let anvil = BlockEntity::new(ContainerKind::Anvil,
            BlockPos::new(0, 2, 64, 0));
        let tail = chunk_block_entity_tail(&[&chest, &anvil, &ender]);
        assert_eq!(tail.len(),
            block_entity_nbt_bytes(&chest).unwrap().len()
            + block_entity_nbt_bytes(&ender).unwrap().len());
        assert_eq!(tail[0], 0x0A);
    }

    #[test]
    fn campfire_item_time_reads_per_slot_timers() {
        use crate::containers::{
            BlockEntity, BlockPos, ContainerKind, Stack};
        // Decode the zigzag-varint int following an NBT field
        // name (network NBT: tag, varuint name len, name, value).
        let item_time = |nbt: &[u8], slot: usize| -> Option<i64> {
            let needle = format!("ItemTime{}", slot + 1);
            let at = nbt.windows(needle.len())
                .position(|w| w == needle.as_bytes())?;
            let mut pos = at + needle.len();
            let (mut raw, mut shift) = (0u64, 0u32);
            loop {
                let byte = *nbt.get(pos)?;
                pos += 1;
                raw |= u64::from(byte & 0x7F) << shift;
                if byte & 0x80 == 0 { break; }
                shift += 7;
            }
            Some(((raw >> 1) as i64) ^ -((raw & 1) as i64))
        };
        let mut fire = BlockEntity::new(ContainerKind::Campfire,
            BlockPos::new(0, 0, 64, 0));
        for i in 0..4 {
            fire.slots[i] =
                Some(Stack::new("minecraft:beef", 1));
        }
        // Distinct per-slot timers; the furnace field carries a
        // sentinel that must never leak into ItemTime1..4, and
        // an out-of-range timer clamps instead of wrapping.
        fire.campfire_timers = [10, 599, 0, u32::MAX];
        fire.cook_progress = 12_345;
        let nbt = block_entity_nbt_bytes(&fire).unwrap();
        assert_eq!(item_time(&nbt, 0), Some(10));
        assert_eq!(item_time(&nbt, 1), Some(599));
        assert_eq!(item_time(&nbt, 2), Some(0));
        assert_eq!(item_time(&nbt, 3), Some(i64::from(i32::MAX)));
        // An empty slot emits neither Item nor ItemTime, and a
        // filled neighbour still reports its own timer.
        let mut sparse = BlockEntity::new(ContainerKind::Campfire,
            BlockPos::new(0, 0, 64, 0));
        sparse.slots[1] = Some(Stack::new("minecraft:porkchop", 1));
        sparse.campfire_timers = [111, 222, 333, 444];
        sparse.cook_progress = 12_345;
        let nbt = block_entity_nbt_bytes(&sparse).unwrap();
        assert_eq!(item_time(&nbt, 0), None);
        assert_eq!(item_time(&nbt, 1), Some(222));
        assert_eq!(item_time(&nbt, 2), None);
        assert_eq!(item_time(&nbt, 3), None);
    }

    #[test]
    fn container_sync_sub_containers_and_storage() {
        use crate::containers::ContainerKind;
        // Furnace: 3 packets, one per named sub-container.
        let view: Vec<Option<ItemStack>> = vec![None; 3];
        let packets = container_sync_packets(
            7, ContainerKind::Furnace, &view, None);
        assert_eq!(packets.len(), 3);
        for (pkt, container_id) in
            packets.iter().zip([25u8, 24, 26]) {
            assert_eq!(pkt, &vec![
                PK_INVENTORY_CONTENT as u8, 7, 1, 0,
                container_id, 0, 0]);
        }
        // Brewing: bottles(3) + ingredient + fuel.
        let view: Vec<Option<ItemStack>> = vec![None; 5];
        let packets = container_sync_packets(
            7, ContainerKind::BrewingStand, &view, None);
        assert_eq!(packets.len(), 3);
        assert_eq!(packets[0][2], 3); // 3 bottle slots
        assert_eq!(packets[0][6], 10); // brewing_result
        // Double chest: one dynamic packet, 54 slots, dynamic id
        // present, StorageItem = chest (non-empty tail).
        let view: Vec<Option<ItemStack>> = vec![None; 54];
        let packets = container_sync_packets(
            7, ContainerKind::Chest, &view, Some(0x11223344));
        assert_eq!(packets.len(), 1);
        let pkt = &packets[0];
        assert_eq!(&pkt[..3], &[PK_INVENTORY_CONTENT as u8, 7, 54]);
        let tail = &pkt[3 + 54..];
        assert_eq!(&tail[..6],
            &[63, 1, 0x44, 0x33, 0x22, 0x11]);
        assert!(tail.len() > 7, "storage item present: {tail:?}");
        // Player sync container ids.
        let packets = player_inventory_packets(
            &vec![None; 36], &vec![None; 4], &vec![None; 1]);
        assert_eq!(packets.len(), 3);
        // UI packets: cursor 59, crafting_input 13.
        let ui = ui_inventory_packets(&PlayerState::default());
        assert!(ui[0].windows(2).any(|w| w == [59, 0]));
        assert!(ui[1].windows(2).any(|w| w == [13, 0]));
    }

    #[test]
    fn craft_stack_actions_preserved() {
        // craft_recipe(12) + grindstone(16) + loom(17) +
        // beacon_payment(10) in one request.
        let mut w = Writer::new();
        w.varuint(1); // request count
        w.varint(-5); // request id
        w.varuint(4); // action count
        w.u8(12); w.varuint(42); w.u8(1);
        w.u8(16); w.varuint(7); w.u8(1); w.varint(3); // grindstone
        w.u8(17); w.string("creeper"); w.u8(1);
        w.u8(10); w.varint(1); w.varint(0);
        w.varuint(0); // filter strings
        w.lei32(0);
        let payload = w.finish();
        let reqs = parse_item_stack_request_ex(&payload).unwrap();
        assert_eq!(reqs[0].craft_actions, vec![
            CraftStackAction::CraftRecipe {
                recipe_network_id: 42, number_of_crafts: 1 },
            CraftStackAction::CraftGrindstone {
                recipe_network_id: 7, number_of_crafts: 1, cost: 3 },
            CraftStackAction::CraftLoom {
                pattern: "creeper".into(), times_crafted: 1 },
            CraftStackAction::BeaconPayment {
                primary: 1, secondary: 0 },
        ]);
        // Legacy parse still works and sees Noops.
        let legacy = parse_item_stack_request(&payload).unwrap();
        assert_eq!(legacy[0].actions.len(), 4);
        // Auto-craft with one ingredient descriptor.
        let mut w = Writer::new();
        w.varuint(1);
        w.varint(-6);
        w.varuint(1);
        w.u8(13); w.varuint(9); w.u8(2); w.u8(2);
        w.varuint(1); // ingredient count (FuncSlice)
        w.u8(4); // deferred descriptor
        w.string("minecraft:oak_log");
        w.lei16(0);
        w.varint(2);
        w.varuint(0);
        w.lei32(0);
        let reqs = parse_item_stack_request_ex(&w.finish()).unwrap();
        match &reqs[0].craft_actions[0] {
            CraftStackAction::CraftRecipeAuto {
                recipe_network_id, times_crafted, ingredients, ..
            } => {
                assert_eq!(*recipe_network_id, 9);
                assert_eq!(*times_crafted, 2);
                assert_eq!(ingredients[0].name.as_deref(),
                    Some("minecraft:oak_log"));
                assert_eq!(ingredients[0].count, 2);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn recipe_network_id_mapping() {
        let stick = crate::crafting::recipes().iter().find(|r|
            r.id == "minecraft:stick").unwrap();
        let id = recipe_network_id(stick).expect("stick has id");
        assert!(id > 0);
        let back = recipe_by_network_id(id).unwrap();
        assert!(std::ptr::eq(back, stick));
        assert!(recipe_by_network_id(0).is_none());
        assert!(recipe_by_network_id(u64::MAX).is_none());
        // Furnace recipes carry no network id on the wire.
        let smelt = crate::crafting::recipes().iter().find(|r|
            r.kind == crate::crafting::RecipeKind::Smelting).unwrap();
        assert!(recipe_network_id(smelt).is_none());
    }

    #[test]
    fn crafting_caches_are_shared_not_recloned() {
        // Regression: `crafting_data_stats` cloned the whole
        // ~256KB CraftingData packet just to return two
        // counts, and every `recipe_by_network_id` (one per
        // client craft action) cloned the whole >800-entry
        // recipe index to read one entry. Both caches are
        // `Arc`-shared now: back-to-back hits hand out the
        // same allocation. Parallel Geyser-probe tests
        // toggle the hook (bumping the cache generation),
        // so a pair straddling a toggle legitimately
        // rebuilds — retry until a pair lands inside one
        // generation; the probes map no recipe name, so
        // contents and ids are stable throughout.
        let mut packet_shared = false;
        let mut index_shared = false;
        for _ in 0..64 {
            if !packet_shared {
                let a = crafting_data_cached().0;
                let b = crafting_data_cached().0;
                packet_shared = Arc::ptr_eq(&a, &b);
            }
            if !index_shared {
                let a = recipe_network_index();
                let b = recipe_network_index();
                index_shared = Arc::ptr_eq(&a, &b);
            }
            if packet_shared && index_shared {
                break;
            }
        }
        assert!(packet_shared,
            "CraftingData cache hits must share one packet");
        assert!(index_shared,
            "recipe index hits must share one index");
        // Sharing changed no semantics: stats still account
        // for every recipe, and every network id in the
        // shared index round-trips to its exact recipe.
        let (encoded, skipped) = crafting_data_stats();
        assert_eq!(encoded + skipped,
            crate::crafting::recipes().len());
        let index = recipe_network_index();
        assert!(!index.is_empty());
        for (i, recipe) in index.iter().enumerate() {
            let id = i as u64 + 1;
            assert_eq!(recipe_network_id(recipe), Some(id));
            assert!(std::ptr::eq(
                recipe_by_network_id(id).unwrap(), *recipe));
        }
        assert!(recipe_by_network_id(
            index.len() as u64 + 1).is_none());
    }

    #[test]
    fn auth_tail_accepts_interact_actions() {
        // Block actions 25/28/29 (no payload) must not discard
        // the tail; a craft_recipe in the embedded stack request
        // must survive with its recipe id.
        let flags = (1u64 << FLAG_PERFORM_BLOCK_ACTIONS)
            | (1u64 << FLAG_PERFORM_ITEM_STACK_REQUEST);
        let mut w = Writer::new();
        w.lef32(0.0); w.lef32(0.0);
        w.vec3(0.5, 65.62, 0.5);
        w.lef32(0.0); w.lef32(0.0);
        w.lef32(0.0);
        w.varuint(flags);
        w.varuint(1); w.varuint(0); w.varuint(0);
        w.lef32(0.0); w.lef32(0.0);
        w.varuint(99);
        w.vec3(0.0, 0.0, 0.0);
        // Embedded stack request: craft_recipe 42.
        w.varint(-7);
        w.varuint(1);
        w.u8(12); w.varuint(42); w.u8(1);
        w.varuint(0);
        w.lei32(0);
        // Block actions: 25, 28, 29, then start-break with pos.
        w.varint(4);
        w.varint(ACTION_START_BUILDING_BLOCK);
        w.varint(ACTION_START_ITEM_USE_ON);
        w.varint(ACTION_STOP_ITEM_USE_ON);
        w.varint(ACTION_START_BREAK);
        w.signed_block_pos(1, 64, 2);
        w.varint(1);
        for _ in 0..7 { w.lef32(0.0); }
        let inp = parse_player_auth_input(&w.finish()).unwrap();
        assert!(inp.tail_error.is_none(), "{:?}", inp.tail_error);
        assert_eq!(inp.block_actions.len(), 4);
        assert_eq!(inp.block_actions[3].block_pos, (1, 64, 2));
        assert_eq!(inp.craft_actions, vec![
            CraftStackAction::CraftRecipe {
                recipe_network_id: 42, number_of_crafts: 1 }]);
        assert!(inp.item_stack_request.is_some());
    }



    #[test]
    fn crafting_data_empty_unchanged() {
        // Compat packet: id + 4 empty lists + clear=true.
        assert_eq!(
            crafting_data_empty_packet(),
            vec![PK_CRAFTING_DATA as u8, 0, 0, 0, 0, 1]
        );
    }

    /// Strict Varint32 reader mirroring gophertunnel: at most
    /// 5 bytes; returns (value, bytes consumed). A 46-bit stack
    /// id encoded as zigzag64 leaves bytes unconsumed here,
    /// which is exactly the broken-packet misalignment.
    fn read_varint32_strict(bytes: &[u8]) -> (i32, usize) {
        let mut ux: u32 = 0;
        for i in 0..5 {
            let b = bytes[i];
            ux |= ((b & 0x7f) as u32) << (i * 7);
            if b & 0x80 == 0 {
                let v = (ux >> 1) as i32;
                return (if ux & 1 != 0 { !v } else { v }, i + 1);
            }
        }
        panic!("varint32 longer than 5 bytes: {bytes:02x?}");
    }

    #[test]
    fn wire_stack_id_always_varint32() {
        assert_eq!(wire_stack_id(0), 0);
        assert_eq!(wire_stack_id(1), 1);
        assert_eq!(wire_stack_id(12345), 12345);
        assert_eq!(wire_stack_id(i32::MAX as i64), i32::MAX as i64);
        // server.rs container_stack_id range (46-bit mask).
        for huge in [0x3fff_ffff_ffffi64, 0x1234_5678_9abci64,
                     i64::MAX, -42] {
            let id = wire_stack_id(huge);
            assert!((1..=i32::MAX as i64).contains(&id),
                "huge {huge} -> {id} out of wire range");
            assert_eq!(id, wire_stack_id(huge), "deterministic");
        }
    }

    #[test]
    fn new_stack_id_counter_wraps_inside_wire_range() {
        // The generator itself must stay in the Varint32
        // range wire_stack_id accepts unchanged, or the
        // writer remaps the id and the client's echoed id
        // stops matching the server record.
        assert_eq!(stack_id_after(1), 2);
        assert_eq!(stack_id_after(i32::MAX as i64 - 1),
                   i32::MAX as i64);
        assert_eq!(stack_id_after(i32::MAX as i64), 1);
        // A counter already past the line heals: this call
        // hands out 1, the next stored value is 2.
        assert_eq!(stack_id_after(i32::MAX as i64 + 1), 2);
        assert_eq!(stack_id_after(i64::MAX), 2);
        assert_eq!(stack_id_after(0), 2);
        assert_eq!(stack_id_after(-42), 2);
        let id = new_stack_id();
        assert!((1..=i32::MAX as i64).contains(&id));
        assert_eq!(wire_stack_id(id), id,
                   "generated id must not be remapped on the wire");
    }

    #[test]
    fn huge_stack_id_item_wrapper_decodes_strictly() {
        // Crafting-table grid contents: container stack id in
        // the 46-bit range server.rs generates today.
        let stack = ItemStack::with_id(
            "minecraft:oak_planks", 8, 0, 0x2abc_def0_1234);
        let bytes = item_wrapper_bytes(Some(&stack));
        let mut r = Reader::new(&bytes);
        let back = read_item_wrapper(&mut r).unwrap().unwrap();
        assert_eq!(r.remaining(), 0, "trailing bytes: {bytes:02x?}");
        assert_eq!(back.stack_id,
            wire_stack_id(0x2abc_def0_1234));
        // The stack-id field itself fits Varint32 (<=5 bytes):
        // re-encode just the id and strict-read it.
        let mut w = Writer::new();
        w.varint(wire_stack_id(0x2abc_def0_1234));
        let enc = w.finish();
        assert!(enc.len() <= 5);
        let (v, used) = read_varint32_strict(&enc);
        assert_eq!(used, enc.len());
        assert_eq!(v as i64, wire_stack_id(0x2abc_def0_1234));
        // Descriptor form too (InventoryTransaction actions).
        let bytes = item_descriptor_bytes(Some(&stack));
        let mut r = Reader::new(&bytes);
        assert!(read_item_descriptor(&mut r).unwrap().is_some());
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn stack_response_failure_has_no_trailing_bytes() {
        // Recipe-book click the server rejects: result=1 entry
        // is exactly [1, varint(request_id)] — no container
        // count, even when containers were touched. The inline
        // server.rs builder wrote the count and gophertunnel
        // reported "1 unread bytes" (real client: disconnect).
        let slot = StackResponseSlot {
            slot: 0, count: 4, stack_id: 0x2abc_def0_1234,
            ..Default::default()
        };
        let entry = stack_response_entry_dynamic_bytes(
            -1004, 1,
            &[(59, None, vec![slot.clone()]),
              (63, Some(0xdead_beef), vec![slot.clone()])]);
        let mut expect = vec![1u8];
        let mut w = Writer::new();
        w.varint(-1004);
        expect.extend(w.finish());
        assert_eq!(entry, expect);
        // Same through the non-dynamic builder.
        let entry2 = stack_response_entry_bytes(&StackResponseEntry {
            request_id: -1004,
            result: 1,
            containers: vec![StackResponseContainer {
                container_id: 59,
                slots: vec![slot],
            }],
        });
        assert_eq!(entry2, expect);
    }

    #[test]
    fn stack_response_ok_dynamic_and_huge_id() {
        let slot = StackResponseSlot {
            slot: 32, count: 8, stack_id: 0x3fff_ffff_ffff,
            ..Default::default()
        };
        let pkt = item_stack_response_packet_from_entries(&[
            stack_response_entry_dynamic_bytes(
                -7, 0, &[(63, Some(0x0102_0304), vec![slot])]),
        ]);
        // id, 1 entry, result 0, varint(-7)=0x0d, 1 container,
        // container 63, has-dynamic 1, LE id, 1 slot,
        // slot/hotbar/count, varint32 stack id, "", "", damage 0.
        // Header varuint 0x94 = [0x94, 0x01].
        assert_eq!(&pkt[0..2], &[0x94, 0x01]);
        assert_eq!(&pkt[2..7], &[1, 0, 0x0d, 1, 63]);
        assert_eq!(pkt[7], 1);
        assert_eq!(&pkt[8..12], &[4, 3, 2, 1]);
        assert_eq!(&pkt[12..16], &[1, 32, 32, 8]);
        let (id, used) = read_varint32_strict(&pkt[16..]);
        assert_eq!(id as i64, wire_stack_id(0x3fff_ffff_ffff));
        assert_eq!(&pkt[16 + used..], &[0, 0, 0],
            "custom name, filtered name, damage");
    }

    #[test]
    fn dimension_change_stagger_plan() {
        use DimensionChangeStep::*;
        let plan = dimension_change_plan();
        assert_eq!(plan, [Initial, FirstChunks, OwnPlayerList,
                          WorldActors]);
        // Monotonic delays; heavy steps >=5s apart (HeavyGate
        // HEAVY_STAGGER parity) and never in the
        // ChangeDimension tick.
        assert_eq!(DIMENSION_HEAVY_STAGGER_SECS, 5);
        assert_eq!(Initial.delay_ms(), 0);
        assert_eq!(FirstChunks.delay_ms(), 1000);
        assert_eq!(OwnPlayerList.delay_ms(), 5000);
        assert_eq!(WorldActors.delay_ms(), 10000);
        assert!(!Initial.is_heavy() && !FirstChunks.is_heavy());
        assert!(OwnPlayerList.is_heavy());
        assert!(WorldActors.is_heavy());
        assert_eq!(Initial.next(), Some(FirstChunks));
        assert_eq!(WorldActors.next(), None);
        assert_eq!(DIMENSION_FIRST_CHUNK_BUDGET, 9);
    }

    #[test]
    fn dimension_change_initial_and_spawn_batches() {
        let initial = dimension_change_initial_packets(
            vec![vec![PK_REMOVE_ACTOR as u8, 1]],
            2, (100.5, 49.0, 0.5), false, 7);
        // removals, ChangeDimension, StopSound — nothing heavy.
        assert_eq!(initial.len(), 3);
        assert_eq!(initial[1][0], PK_CHANGE_DIMENSION as u8);
        assert_eq!(initial[2][0], PK_STOP_SOUND as u8);
        for pkt in &initial {
            assert_ne!(pkt[0], PK_PLAYER_LIST as u8);
            assert_ne!(pkt[0], PK_LEVEL_CHUNK as u8);
            assert_ne!(pkt[0], PK_CRAFTING_DATA as u8);
        }
        // ChangeDimension exact tail: respawn bool, optional
        // loading id present + LE u32.
        let cd = &initial[1];
        assert_eq!(&cd[cd.len() - 6..], &[0, 1, 7, 0, 0, 0]);

        let player = PlayerState::default();
        let spawn = dimension_change_spawn_packets(
            &player, (100.5, 49.0, 0.5), 6000, 42);
        let ids: Vec<u8> = spawn.iter().map(|p| p[0]).collect();
        assert_eq!(ids, vec![
            PK_PLAYER_ACTION as u8,
            PK_PLAY_STATUS as u8,
            PK_MOVE_PLAYER as u8,
            PK_SET_ACTOR_MOTION as u8,
            PK_SET_TIME as u8,
        ]);
        assert!(!ids.contains(&(PK_PLAYER_LIST as u8)),
            "skin PlayerList is a staggered heavy step");

        // The supplied arrival position wins over a stale
        // pre-change `player.position`, and its block pos is
        // floored, not truncated toward zero.
        let mut stale = PlayerState::default();
        stale.runtime_id = 9;
        stale.position = (500.0, 80.0, 500.0);
        let spawn = dimension_change_spawn_packets(
            &stale, (-0.5, 49.0, -2.5), 6000, 42);
        assert_eq!(spawn[0], player_action_packet(
            9, ACTION_DIMENSION_CHANGE_DONE, (-1, 49, -3), 0));
        let mut arrived = stale.clone();
        arrived.position = (-0.5, 49.0, -2.5);
        assert_eq!(spawn[2], move_player_packet(&arrived, 2, 42));
        assert_ne!(spawn[2], move_player_packet(&stale, 2, 42));
        // Spawn-boundary block positions floor on negatives.
        assert_eq!(block_pos_of((-0.5, 49.9, -2.5)), (-1, 49, -3));
        assert_eq!(block_pos_of((0.5, 64.0, 0.5)), (0, 64, 0));
    }

    #[test]
    fn loading_screen_event_parse() {
        // type=1 (start, zigzag 0x02), has id, LE 7.
        let ev = parse_server_bound_loading_screen(
            &[0x02, 1, 7, 0, 0, 0]).unwrap();
        assert_eq!(ev.kind, LOADING_SCREEN_START);
        assert_eq!(ev.loading_screen_id, Some(7));
        // type=2 (end, zigzag 0x04), no id.
        let ev = parse_server_bound_loading_screen(&[0x04, 0])
            .unwrap();
        assert_eq!(ev.kind, LOADING_SCREEN_END);
        assert_eq!(ev.loading_screen_id, None);
        assert!(parse_server_bound_loading_screen(&[]).is_err());
        assert_eq!(PK_SERVERBOUND_LOADING_SCREEN, 0x138);
    }

    #[test]
    fn villager_biome_mark_variant_order() {
        // Exact Bedrock MARK_VARIANT order (PocketMine VillagerV2).
        let expected = [
            (VillagerBiome::Plains, 0, "plains"),
            (VillagerBiome::Desert, 1, "desert"),
            (VillagerBiome::Jungle, 2, "jungle"),
            (VillagerBiome::Savanna, 3, "savanna"),
            (VillagerBiome::Snow, 4, "snow"),
            (VillagerBiome::Swamp, 5, "swamp"),
            (VillagerBiome::Taiga, 6, "taiga"),
        ];
        for (biome, mark, name) in expected {
            assert_eq!(biome.mark_variant(), mark);
            assert_eq!(biome.name(), name);
            assert_eq!(VillagerBiome::from_mark_variant(mark), biome);
            assert_eq!(VillagerBiome::from_name(name), biome);
        }
        // structures.rs village type + biome-name aliases.
        assert_eq!(VillagerBiome::from_name("snowy"),
                   VillagerBiome::Snow);
        assert_eq!(VillagerBiome::from_name("minecraft:snowy_plains"),
                   VillagerBiome::Snow);
        assert_eq!(VillagerBiome::from_name("mangrove_swamp"),
                   VillagerBiome::Swamp);
        assert_eq!(VillagerBiome::from_name("bamboo_jungle"),
                   VillagerBiome::Jungle);
        assert_eq!(VillagerBiome::from_name("windswept_savanna"),
                   VillagerBiome::Savanna);
        assert_eq!(VillagerBiome::from_name("old_growth_pine_taiga"),
                   VillagerBiome::Taiga);
        assert_eq!(VillagerBiome::from_name("nether_wastes"),
                   VillagerBiome::Plains);
        // Bedrock biome ids.
        assert_eq!(VillagerBiome::from_biome_id(1),
                   VillagerBiome::Plains);
        assert_eq!(VillagerBiome::from_biome_id(2),
                   VillagerBiome::Desert);
        assert_eq!(VillagerBiome::from_biome_id(21),
                   VillagerBiome::Jungle);
        assert_eq!(VillagerBiome::from_biome_id(35),
                   VillagerBiome::Savanna);
        assert_eq!(VillagerBiome::from_biome_id(12),
                   VillagerBiome::Snow);
        assert_eq!(VillagerBiome::from_biome_id(6),
                   VillagerBiome::Swamp);
        assert_eq!(VillagerBiome::from_biome_id(5),
                   VillagerBiome::Taiga);
        assert_eq!(VillagerBiome::from_biome_id(191),
                   VillagerBiome::Swamp);
        assert_eq!(VillagerBiome::from_biome_id(8),
                   VillagerBiome::Plains);
    }

    #[test]
    fn villager_profession_variant_table() {
        // Must match entities::PROFESSIONS bedrock_variant.
        let table = [
            ("none", 0), ("farmer", 1), ("fisherman", 2),
            ("shepherd", 3), ("fletcher", 4), ("librarian", 5),
            ("cartographer", 6), ("cleric", 7), ("armorer", 8),
            ("weaponsmith", 9), ("toolsmith", 10), ("butcher", 11),
            ("leatherworker", 12), ("mason", 13), ("nitwit", 14),
        ];
        for (id, variant) in table {
            assert_eq!(villager_profession_variant(id), Some(variant),
                       "{id}");
        }
        assert_eq!(villager_profession_variant("unemployed"), Some(0));
        assert_eq!(villager_profession_variant("wandering_trader"),
                   None);
    }

    fn decode_int_entries(
        entries: &[(u64, u64, Vec<u8>)],
    ) -> Vec<(u64, u64, i64)> {
        entries.iter().map(|(key, typ, value)| {
            let mut r = Reader::new(value);
            let v = r.varint().expect("varint value");
            assert_eq!(r.remaining(), 0, "key {key} trailing bytes");
            (*key, *typ, v)
        }).collect()
    }

    #[test]
    fn villager_skin_entries_desert_master_farmer() {
        let skin = VillagerSkin {
            trade_level: 5,
            trade_xp: 250,
            skin_id: 3,
            ..VillagerSkin::new("farmer", VillagerBiome::Desert)
        };
        assert_eq!(decode_int_entries(
                       &villager_skin_metadata_entries(&skin)),
                   vec![
                       (META_KEY_VARIANT, META_TYPE_INT, 1),
                       (META_KEY_MARK_VARIANT, META_TYPE_INT, 1),
                       (META_KEY_TRADE_TIER, META_TYPE_INT, 4),
                       (META_KEY_MAX_TRADE_TIER, META_TYPE_INT, 4),
                       (META_KEY_TRADE_XP, META_TYPE_INT, 250),
                       (META_KEY_SKIN_ID, META_TYPE_INT, 3),
                   ]);
        // Every biome x profession combination stays in range.
        for biome in VillagerBiome::ALL {
            for variant in 0..=14 {
                let s = VillagerSkin {
                    profession_variant: variant,
                    biome,
                    ..Default::default()
                };
                let entries = decode_int_entries(
                    &villager_skin_metadata_entries(&s));
                assert_eq!(entries[0].2, variant as i64);
                assert_eq!(entries[1].2, biome.mark_variant() as i64);
            }
        }
    }

    #[test]
    fn villager_skin_baby_zombie_and_clamps() {
        let base: i64 = (1 << 14) | (1 << 35) | (1i64 << 48)
            | (1i64 << 49) | (1 << META_FLAG_BABY);
        let baby = VillagerSkin {
            baby: true, skin_id: 99, trade_level: 0,
            ..VillagerSkin::new("none", VillagerBiome::Taiga)
        };
        assert_eq!(baby.flags(base) & (1 << META_FLAG_BABY),
                   1 << META_FLAG_BABY);
        assert_eq!(baby.clamped_skin_id(), 5);
        assert_eq!(baby.trade_tier(), 0);
        let grown = VillagerSkin { baby: false, ..baby };
        assert_eq!(grown.flags(base) & (1 << META_FLAG_BABY), 0,
                   "growth clears BABY, keeps other flags");
        assert_eq!(grown.flags(base) & (1i64 << 48), 1i64 << 48);
        // Zombie villager keeps profession + biome clothing,
        // wider skin clamp, converting bit while curing.
        let zombie = VillagerSkin {
            zombie: true, converting: true, skin_id: 99,
            trade_level: 3,
            ..VillagerSkin::new("librarian", VillagerBiome::Swamp)
        };
        assert_eq!(zombie.clamped_skin_id(), 6);
        assert_eq!(zombie.trade_tier(), 2);
        assert_ne!(zombie.flags(0) & (1 << META_FLAG_CONVERTING), 0);
        let entries = decode_int_entries(
            &villager_skin_metadata_entries(&zombie));
        assert_eq!(entries[0], (META_KEY_VARIANT, META_TYPE_INT, 5));
        assert_eq!(entries[1],
                   (META_KEY_MARK_VARIANT, META_TYPE_INT, 5));
        // Seed roll: stable, in range, actually varied.
        let rolls: std::collections::HashSet<i32> = (0..64u64)
            .map(|s| villager_skin_id_for_seed(s, false)).collect();
        assert!(rolls.iter().all(|v| (0..=5).contains(v)));
        assert!(rolls.len() > 1, "village faces must vary");
        assert_eq!(villager_skin_id_for_seed(42, false),
                   villager_skin_id_for_seed(42, false));
        assert!((0..=6).contains(&villager_skin_id_for_seed(42, true)));
    }

    #[test]
    fn villager_skin_apply_dedups_and_packet_decodes() {
        // Existing entities.rs list already carries a stale
        // VARIANT entry; apply must replace, never duplicate.
        let mut stale = Writer::new();
        stale.varint(0);
        let mut entries: Vec<(u64, u64, Vec<u8>)> = vec![
            (0, META_TYPE_LONG, vec![0]),
            (META_KEY_VARIANT, META_TYPE_INT, stale.finish()),
        ];
        let skin = VillagerSkin::new("mason", VillagerBiome::Snow);
        apply_villager_skin_entries(&mut entries, &skin);
        let keys: Vec<u64> = entries.iter().map(|e| e.0).collect();
        let mut unique = keys.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(keys.len(), unique.len(), "duplicate metadata key");
        assert_eq!(decode_int_entries(&entries[1..])[0].2, 13);

        // SetActorData packet: id, runtime, count, entries, tail.
        let pkt = set_actor_data_villager_packet(77, &skin, 1 << 14);
        let mut r = Reader::new(&pkt);
        assert_eq!(r.varuint(), Some(PK_SET_ACTOR_DATA));
        assert_eq!(r.varuint(), Some(77));
        assert_eq!(r.varuint(), Some(7)); // FLAGS + 6 skin entries
        let mut seen = Vec::new();
        for _ in 0..7 {
            let key = r.varuint().unwrap();
            let typ = r.varuint().unwrap();
            let value = r.varint().unwrap();
            seen.push((key, typ, value));
        }
        assert_eq!(seen[0], (META_KEY_FLAGS, META_TYPE_LONG, 1 << 14));
        assert_eq!(seen[2],
                   (META_KEY_MARK_VARIANT, META_TYPE_INT, 4));
        assert_eq!(r.varuint(), Some(0));
        assert_eq!(r.varuint(), Some(0));
        assert_eq!(r.varuint(), Some(0));
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn bh_actor_eid_keys_guardian_target_not_lead_holder() {
        // Canonical p766 mapping (animations::meta_key): the
        // guardian beam target is key 6, never 37 (lead holder)
        // and the leash holder is never 5 (owner). Pin the
        // numbers themselves so a renumber cannot pass silently.
        assert_eq!(META_KEY_OWNER_EID, 5);
        assert_eq!(META_KEY_TARGET_EID, 6);
        assert_eq!(META_KEY_LEAD_HOLDER_EID, 37);
        // Guardian beaming at runtime 42, unleashed, unowned.
        assert_eq!(
            decode_int_entries(
                &actor_eid_metadata_entries(-1, 42, -1)),
            vec![
                (META_KEY_OWNER_EID, META_TYPE_LONG, -1),
                (META_KEY_TARGET_EID, META_TYPE_LONG, 42),
                (META_KEY_LEAD_HOLDER_EID, META_TYPE_LONG, -1),
            ]);
        // Apply replaces the rotated legacy entries entities.rs
        // writes today (37=target, 5=lead, 6=-1) instead of
        // duplicating keys, and leaves other entries alone.
        let legacy = |key: u64, v: i64| {
            let mut w = Writer::new();
            w.varint(v);
            (key, META_TYPE_LONG, w.finish())
        };
        let mut entries = vec![
            (META_KEY_FLAGS, META_TYPE_LONG, vec![0]),
            legacy(37, 42), // old: target under lead-holder key
            legacy(5, 99), // old: lead holder under owner key
            legacy(6, -1), // old: target permanently cleared
        ];
        apply_actor_eid_entries(&mut entries, -1, 42, 99);
        let keys: Vec<u64> = entries.iter().map(|e| e.0).collect();
        let mut unique = keys.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(keys.len(), unique.len(),
                   "duplicate metadata key");
        assert_eq!(decode_int_entries(&entries[1..]), vec![
            (META_KEY_OWNER_EID, META_TYPE_LONG, -1),
            (META_KEY_TARGET_EID, META_TYPE_LONG, 42),
            (META_KEY_LEAD_HOLDER_EID, META_TYPE_LONG, 99),
        ]);
        // Clearing the beam (target lost / charge reset) is the
        // same call with -1: no stale target survives.
        apply_actor_eid_entries(&mut entries, 7, -1, -1);
        assert_eq!(decode_int_entries(&entries[1..]), vec![
            (META_KEY_OWNER_EID, META_TYPE_LONG, 7),
            (META_KEY_TARGET_EID, META_TYPE_LONG, -1),
            (META_KEY_LEAD_HOLDER_EID, META_TYPE_LONG, -1),
        ]);
    }

    #[test]
    fn bh_lane1_builders_and_parsers() {
        // IDs match PocketMine ProtocolInfo (p766 values).
        assert_eq!(PK_ADD_PAINTING, 0x16);
        assert_eq!(PK_MODAL_FORM_REQUEST, 0x64);
        assert_eq!(PK_PLAYER_ENCHANT_OPTIONS, 0x92);
        assert_eq!(PK_CLIENT_CACHE_STATUS, 0x81);
        assert_eq!(PK_EMOTE, 0x8A);
        let cases: Vec<(u64, Vec<u8>)> = vec![
            (PK_HURT_ARMOR, hurt_armor_packet(2, 5, 0b1111)),
            (PK_SET_COMMANDS_ENABLED, set_commands_enabled_packet(true)),
            (PK_SET_DEFAULT_GAME_TYPE, set_default_game_type_packet(1)),
            (PK_SPAWN_EXPERIENCE_ORB, spawn_experience_orb_packet((1.0, 64.0, 2.0), 7)),
            (PK_LEVEL_SOUND_EVENT, level_sound_event_packet(42, (0.0, 64.0, 0.0), -1, "minecraft:pig", false, false)),
            (PK_PLAYER_ARMOR_DAMAGE, player_armor_damage_packet([Some(1), None, Some(3), None])),
            (PK_ANVIL_DAMAGE, anvil_damage_packet((1, 64, 2), 1)),
            (PK_TOAST_REQUEST, toast_request_packet("t", "m")),
            (PK_DEATH_INFO, death_info_packet("fall", &["died".into()])),
            (PK_EMOTE, emote_packet(9, "emote-id", 40, 1)),
            (PK_NETWORK_STACK_LATENCY, network_stack_latency_packet(123, true)),
            (PK_SHOW_CREDITS, show_credits_packet(9, 0)),
            (PK_SET_LAST_HURT_BY, set_last_hurt_by_packet(-5)),
            (PK_PLAYER_START_ITEM_COOLDOWN, player_start_item_cooldown_packet("minecraft:ender_pearl", 20)),
        ];
        for (expected, packet) in &cases {
            assert_eq!(first_id(packet), *expected, "packet {:#x}", expected);
        }
        // Exact wire layouts (gophertunnel v1.43.0 p766):
        // PlayerArmorDamage = u8 bitset + varint32 damage
        // per set bit; id varuint is 2 bytes.
        let pkt = player_armor_damage_packet([Some(1), None, Some(3), None]);
        assert_eq!(&pkt[2..], &[0b0101, 2, 6]);
        // HurtArmor = varint cause, varint damage, varint slots.
        let pkt = hurt_armor_packet(2, 5, 0b1111);
        assert_eq!(&pkt[1..], &[4, 10, 30]); // zigzag 2/5/15
        // AnvilDamage = u8 damage, then UBlockPos.
        let pkt = anvil_damage_packet((1, 64, -2), 1);
        assert_eq!(&pkt[2..], &[1, 0x02, 0x40, 0x03]);
        // Parser round-trips (payload = packet minus id varuint).
        let pkt = emote_packet(9, "wave", 40, 1);
        assert_eq!(parse_emote(&pkt[2..]).unwrap(),
                   Emote { runtime_id: 9, emote_id: "wave".into(),
                           length_ticks: 40, xuid: String::new(),
                           platform_id: String::new(), flags: 1 });
        assert_eq!(parse_client_cache_status(&[1]).unwrap(), true);
        assert_eq!(parse_client_cache_status(&[]).is_err(), true);
        let mut w = Writer::new();
        w.lei64(-77); w.u8(4); w.bool(true);
        assert_eq!(parse_actor_pick_request(&w.finish()).unwrap(),
                   ActorPickRequest { actor_unique_id: -77,
                                      hotbar_slot: 4, with_data: true });
        let mut w = Writer::new();
        w.lei64(-9); w.u8(2); w.le16(0x1234);
        assert_eq!(parse_request_permissions(&w.finish()).unwrap(),
                   RequestPermissions { actor_unique_id: -9,
                       permission_level: 2,
                       requested_permissions: 0x1234 });
        let pkt = network_stack_latency_packet(-42, false);
        assert_eq!(parse_network_stack_latency(&pkt[1..]).unwrap(), (-42, false));
        let mut w = Writer::new();
        w.lei32(3); w.lei32(64); w.lei32(-2); w.u8(5); w.bool(true);
        assert_eq!(parse_toggle_crafter_slot_request(&w.finish()).unwrap(),
                   ToggleCrafterSlotRequest { pos: (3, 64, -2), slot: 5, disabled: true });
    }

    #[test]
    fn bh_lane_h_heavy_packet_sizes_and_commands_wire() {
        // Heavy join packets: exact ids, sane sizes (the
        // stagger in server.rs assumes tens of KB, not MBs;
        // a catalog/recipe blow-up would re-create the
        // black-screen burst inside a single packet).
        let creative = creative_content_packet();
        let crafting = crafting_data_packet();
        assert_eq!(first_id(&creative), PK_CREATIVE_CONTENT);
        assert_eq!(first_id(&crafting), PK_CRAFTING_DATA);
        assert!(creative.len() > 10_000 && creative.len() < 500_000,
                "creative {}B", creative.len());
        assert!(crafting.len() > 10_000 && crafting.len() < 1_000_000,
                "crafting {}B", crafting.len());
        let def = crate::commands::available_commands_def(
            &["Zuri".to_string()]);
        let commands = available_commands_packet(&def);
        assert_eq!(first_id(&commands), PK_AVAILABLE_COMMANDS);
        assert!(commands.len() > 10_000 && commands.len() < 1_000_000,
                "commands {}B", commands.len());
        eprintln!("[bh-laneH] heavy sizes: commands={}B \
                   creative={}B crafting={}B",
                  commands.len(), creative.len(), crafting.len());
        // Name/alias normalisation + dedup are owned by
        // velors_command::network::merge_advertised_commands
        // (its tests pin MyCmd/MC -> mycmd/mc, first wins);
        // the encoder writes that merged table as supplied,
        // alias enum included.
        let def = AvailableCommandsDef {
            enums: vec![],
            soft_enums: vec![],
            commands: vec![
                CommandDef { name: "mycmd".into(),
                    description: "x".into(), permission: 0,
                    aliases: vec!["mc".into()],
                    overloads: vec![vec![]] },
            ],
        };
        let pkt = available_commands_packet(&def);
        let text = String::from_utf8_lossy(&pkt);
        assert!(text.contains("mycmd") && !text.contains("MyCmd"));
        assert!(text.contains("mycmdAliases") && !text.contains("MC"),
                "merged alias enum not encoded as supplied");
    }

    #[test]
    fn bh_net_heavy_gate_wire_contract() {
        // server.rs HeavyKind classifies by the varuint id at
        // offset 0 (76/145/52 = big, 63 + action byte 0 =
        // PlayerList-add, 93 = PlayerSkin). Pin the exact
        // leading bytes and size class each builder here emits,
        // so a builder or id change cannot silently bypass the
        // HeavyGate.
        assert_eq!(PK_AVAILABLE_COMMANDS, 76);
        assert_eq!(PK_CREATIVE_CONTENT, 145);
        assert_eq!(PK_CRAFTING_DATA, 52);
        assert_eq!(PK_PLAYER_LIST, 63);
        assert_eq!(PK_PLAYER_SKIN, 93);
        let def = crate::commands::available_commands_def(
            &["Zuri".to_string()]);
        let commands = available_commands_packet(&def);
        assert_eq!(commands[0], 76); // 1-byte varuint id
        assert!(commands.len() > 10_000, "commands {}B", commands.len());
        let creative = creative_content_packet();
        // 145 needs a 2-byte varuint: 0x91 0x01.
        assert_eq!(&creative[..2], &[0x91, 0x01]);
        assert!(creative.len() > 10_000, "creative {}B", creative.len());
        let crafting = crafting_data_packet();
        assert_eq!(crafting[0], 52);
        assert!(crafting.len() > 10_000, "crafting {}B", crafting.len());
        // Empty CraftingData is 6 bytes but id 52 alone makes
        // the gate treat it as big: conservative, delay only.
        assert_eq!(crafting_data_empty_packet(),
                   vec![52, 0, 0, 0, 0, 1]);
        let p = sample_player();
        let add = player_list_packet(&p);
        assert_eq!(&add[..2], &[63, 0]); // id + TYPE_ADD action
        assert!(add.len() > 16_000, "playerlist {}B", add.len());
        let remove = player_list_remove_packet(&p.uuid);
        assert_eq!(&remove[..2], &[63, 1]); // TYPE_REMOVE: not heavy
        assert_eq!(remove.len(), 19);
        // PlayerSkin (93) carries the same skin and IS in
        // HeavyKind (skin-bearing), gated like PlayerList-add.
        let skin = player_skin_packet(&p);
        assert_eq!(skin[0], 0x5D);
        assert!(skin.len() > 16_000, "playerskin {}B", skin.len());
    }

    #[test]
    fn bh_heavy_packet_classifier() {
        use HeavyPacket::*;
        assert_eq!(heavy_packet_kind(&[76, 0]), Some(Big));
        assert_eq!(heavy_packet_kind(&[0x91, 0x01, 0]), Some(Big));
        assert_eq!(heavy_packet_kind(&[52, 0, 0, 0, 0, 1]),
                   Some(Big));
        assert_eq!(heavy_packet_kind(&[63, 0]), Some(PlayerListAdd));
        assert_eq!(heavy_packet_kind(&[63, 1]), None); // REMOVE
        // Missing/unknown action: fail closed as TYPE_ADD, so a
        // truncated skin packet can never bypass the gate.
        assert_eq!(heavy_packet_kind(&[63]),
                   Some(PlayerListAdd));
        assert_eq!(heavy_packet_kind(&[63, 2]),
                   Some(PlayerListAdd));
        assert_eq!(heavy_packet_kind(&[93, 0]), Some(PlayerSkin));
        // Decimal 93 (0x5D PlayerSkin) is heavy; hex 0x93 is
        // ItemStackRequest (147), a small client packet that
        // must never be gated as a skin.
        assert_eq!(PK_ITEM_STACK_REQUEST, 0x93);
        assert_eq!(heavy_packet_kind(&[0x93, 0x01, 0]), None);
        // Padded varuint ids classify by value, and the
        // PlayerList action byte is read after the padded id.
        assert_eq!(heavy_packet_kind(&[0xdd, 0x00]),
                   Some(PlayerSkin));
        assert_eq!(heavy_packet_kind(&[0xbf, 0x00, 0]),
                   Some(PlayerListAdd));
        assert_eq!(heavy_packet_kind(&[0xbf, 0x00, 1]), None);
        assert_eq!(heavy_packet_kind(&[0xbf, 0x00]),
                   Some(PlayerListAdd)); // padded, no action
        assert_eq!(heavy_packet_kind(&[0x3a, 0]), None); // chunk
        // UpdateAbilities (187 = 0xBB, varuint [0xBB, 0x01])
        // is a small pre-spawn packet, never HeavyGate-gated:
        // gating it would delay spectator flight/no-clip
        // seconds past spawn (ABILITIES_JOIN_FIX_PLAN §4.3).
        assert_eq!(PK_UPDATE_ABILITIES, 187);
        assert_eq!(heavy_packet_kind(&[0xBB, 0x01]), None);
        assert!(!is_heavy_packet(&[0xBB, 0x01]));
        assert_eq!(heavy_packet_kind(&[]), None);
        // Overlong varuint id: not classifiable (gate parity).
        assert_eq!(heavy_packet_kind(&[0xcc, 0x80, 0x80, 0x80,
                                       0x80, 0x00]), None);
        // Padded (non-canonical) varuint still classifies.
        assert_eq!(heavy_packet_kind(&[0xcc, 0x00]), Some(Big));
        assert!(is_heavy_packet(&[76]) && !is_heavy_packet(&[63, 1]));
        // Sub-client header bits (sender <<10, target <<12,
        // codec::Writer::packet_header) are not part of the
        // id: a heavy built for a sub-client must not bypass
        // the gate, and a light packet must not become heavy.
        assert_eq!(heavy_packet_kind(&[0xcc, 0x08]),
                   Some(Big)); // 76 | sender 1
        assert_eq!(heavy_packet_kind(&[0x91, 0x11]),
                   Some(Big)); // 145 | sender 2
        assert_eq!(heavy_packet_kind(&[0xb4, 0x60]),
                   Some(Big)); // 52 | target 3
        assert_eq!(heavy_packet_kind(&[0xbf, 0x20, 0]),
                   Some(PlayerListAdd)); // 63 | target 1, ADD
        assert_eq!(heavy_packet_kind(&[0xbf, 0x20, 1]),
                   None); // 63 | target 1, REMOVE stays light
        assert_eq!(heavy_packet_kind(&[0xdd, 0x08]),
                   Some(PlayerSkin)); // 93 | sender 1
        assert_eq!(heavy_packet_kind(&[0xba, 0x08]),
                   None); // 58 chunk | sender 1
        assert_eq!(heavy_packet_kind(&[0xbb, 0x09]),
                   None); // 187 abilities | sender 1
    }

    #[test]
    fn bh_start_game_bonus_chest_level_settings() {
        // Evidence: config.rs module docs prescribe exactly
        // this wiring (bonus_chest bool in StartGameConfig ->
        // first bool after experiments_bytes(); second bool
        // start-with-map stays false). Default off must be
        // byte-identical to the old hardcoded false.
        let world = WorldState::default();
        let off = StartGameConfig::default();
        assert!(!off.bonus_chest);
        let mut on = off;
        on.bonus_chest = true;
        let a = level_settings_bytes_with(&world, &off);
        let b = level_settings_bytes_with(&world, &on);
        assert_eq!(a.len(), b.len());
        let diff: Vec<usize> = (0..a.len())
            .filter(|&i| a[i] != b[i]).collect();
        assert_eq!(diff.len(), 1, "diff at {diff:?}");
        assert_eq!((a[diff[0]], b[diff[0]]), (0, 1));
        // Start-with-map byte right after stays false.
        assert_eq!((a[diff[0] + 1], b[diff[0] + 1]), (0, 0));
        // from_config maps the typed getter, both ways.
        let mut cfg = config::Config::default();
        assert!(!StartGameConfig::from_config(&cfg).bonus_chest);
        cfg.bonus_chest = true;
        assert!(StartGameConfig::from_config(&cfg).bonus_chest);
        // StartGame itself is pre-spawn, never HeavyGate-gated
        // (heavies must not jump it, but it is not a heavy).
        let pkt = start_game_packet_with(
            &PlayerState::default(), &world, &on);
        assert_eq!(pkt[0], PK_START_GAME as u8);
        assert_eq!(heavy_packet_kind(&pkt), None);
    }

    #[test]
    fn bh_bundle_data_equality_and_identity() {
        assert!(is_bundle_name("minecraft:bundle"));
        assert!(is_bundle_name("minecraft:red_bundle"));
        assert!(is_bundle_name("bundle"));
        assert!(!is_bundle_name("minecraft:_bundle"));
        assert!(!is_bundle_name("minecraft:bundle_of_sticks"));
        assert!(!is_bundle_name("other:bundle"));
        assert!(!is_bundle_name("minecraft:Bundle"));
        let empty = ItemStack::with_id("minecraft:bundle", 1, 0, 7);
        let mut some_empty = empty.clone();
        some_empty.bundle_data_mut().selected = 3;
        assert!(empty.bundle_is_empty() && some_empty.bundle_is_empty());
        assert_eq!(empty, some_empty); // None == Some(empty)
        assert!(empty.same_item(&some_empty));
        let mut filled = empty.clone();
        filled.bundle_data_mut().items =
            vec![ItemStack::with_id("minecraft:emerald", 3, 0, 8)];
        filled.bundle_data_mut().selected = 0;
        assert!(!filled.bundle_is_empty());
        assert_ne!(empty, filled);
        assert!(!empty.same_item(&filled));
        // `selected` is UI state, not identity.
        let mut reselected = filled.clone();
        reselected.bundle_data_mut().selected = -1;
        assert_eq!(filled, reselected);
        assert!(filled.same_item(&reselected));
        // Local round-trips preserve contents verbatim.
        assert_eq!(filled.clone().bundle_items().len(), 1);
        let recounted = filled.clone_count(1);
        assert_eq!(recounted.bundle_items()[0].name,
                   "minecraft:emerald");
        assert_eq!(recounted.bundle.as_ref().unwrap().selected, 0);
    }

    #[test]
    fn bh_bundle_identity_ignores_inner_stack_ids() {
        // Identical contents built independently: fresh inner
        // ids and a different selection are not identity.
        let bundle = |outer_id: i64, inner_id: i64,
                      selected: i32| {
            let mut s = ItemStack::with_id(
                "minecraft:bundle", 1, 0, outer_id);
            s.bundle_data_mut().items = vec![
                ItemStack::with_id("minecraft:emerald", 3, 0,
                                   inner_id),
                ItemStack::with_id("minecraft:stone", 64, 0,
                                   inner_id + 1),
            ];
            s.bundle_data_mut().selected = selected;
            s
        };
        let a = bundle(7, 100, 0);
        let b = bundle(7, 900, -1);
        assert_eq!(a.bundle, b.bundle); // BundleData: PartialEq
        assert_eq!(a, b);
        assert!(a.same_item(&b));
        // Outer id: still part of `PartialEq`, not `same_item`.
        let c = bundle(8, 900, -1);
        assert_ne!(a, c);
        assert!(a.same_item(&c));
        // Order, count, meta, NBT and block form DO matter.
        let mut reordered = b.clone();
        reordered.bundle_data_mut().items.reverse();
        assert!(!a.same_item(&reordered));
        for mutate in [
            |s: &mut ItemStack| s.count = 4,
            |s: &mut ItemStack| s.meta = 1,
            |s: &mut ItemStack| s.nbt = Some(vec![1]),
            |s: &mut ItemStack| s.block_runtime_id = 5,
            |s: &mut ItemStack| {
                s.name = "minecraft:diamond".into()
            },
        ] {
            let mut changed = b.clone();
            mutate(&mut changed.bundle_data_mut().items[0]);
            assert_ne!(a, changed);
            assert!(!a.same_item(&changed));
        }
        // Empty inner stacks are ignored, and empty contents
        // normalise against `None` at every level.
        let mut padded = b.clone();
        padded.bundle_data_mut().items.insert(
            0, ItemStack::with_id("minecraft:stone", 0, 0, 1));
        padded.bundle_data_mut().items.push(
            ItemStack::with_id("minecraft:dirt", -2, 0, 2));
        assert_eq!(a, padded);
        assert!(a.same_item(&padded));
        let empty = ItemStack::with_id("minecraft:bundle", 1, 0, 7);
        let mut only_empty = empty.clone();
        only_empty.bundle_data_mut().items =
            vec![ItemStack::with_id("minecraft:stone", 0, 0, 3)];
        assert_eq!(empty, only_empty);
        assert!(empty.same_item(&only_empty));
        // Nested bundle: identity recurses, ignoring ids and
        // selection at depth, empty-normalised at depth.
        let nested = |ids: i64, inner_empty: bool| {
            let mut inner = ItemStack::with_id(
                "minecraft:red_bundle", 1, 0, ids);
            if inner_empty {
                inner.bundle_data_mut().selected = 2;
            } else {
                inner.bundle_data_mut().items = vec![
                    ItemStack::with_id("minecraft:apple", 2, 0,
                                       ids + 1)];
                inner.bundle_data_mut().selected = 0;
            }
            let mut outer = ItemStack::with_id(
                "minecraft:bundle", 1, 0, 7);
            outer.bundle_data_mut().items = vec![inner];
            outer
        };
        assert_eq!(nested(10, false), nested(500, false));
        assert!(nested(10, false).same_item(&nested(500, false)));
        assert!(!nested(10, false).same_item(&nested(10, true)));
        // Depth cap (single owner here, 32): 32 nested bundle
        // layers still compare by contents; past the cap
        // identity is unequal rather than recursing forever.
        fn layers(n: u32, id: i64) -> ItemStack {
            let mut s = ItemStack::with_id(
                "minecraft:bundle", 1, 0, id);
            s.bundle_data_mut().items = vec![if n <= 1 {
                ItemStack::with_id("minecraft:emerald", 1, 0,
                                   id + 1)
            } else {
                layers(n - 1, id + 1)
            }];
            s
        }
        assert!(layers(8, 0).same_item(&layers(8, 10_000)));
        assert!(layers(32, 0).same_item(&layers(32, 10_000)));
        assert!(!layers(33, 0).same_item(&layers(33, 10_000)));
        assert_ne!(layers(33, 0).bundle, layers(33, 0).bundle);
    }

    #[test]
    fn bh_bundle_wire_gap_is_pinned_not_invented() {
        // Contents do NOT ride the wire yet (BundleData doc):
        // filled and empty bundles encode identically in all
        // three stack forms, and decoding yields bundle None.
        // When a verified p766 bundle NBT layout lands, this
        // test must be replaced, not silently loosened.
        let empty = ItemStack::with_id("minecraft:bundle", 1, 0, 7);
        let mut filled = empty.clone();
        filled.bundle_data_mut().items =
            vec![ItemStack::with_id("minecraft:emerald", 3, 0, 8)];
        assert_eq!(item_wrapper_bytes(Some(&filled)),
                   item_wrapper_bytes(Some(&empty)));
        assert_eq!(item_descriptor_bytes(Some(&filled)),
                   item_descriptor_bytes(Some(&empty)));
        let plain = |s: &ItemStack| {
            let mut w = Writer::new();
            write_plain_stack(&mut w, Some(s));
            w.finish()
        };
        assert_eq!(plain(&filled), plain(&empty));
        for bytes in [item_wrapper_bytes(Some(&filled))] {
            let mut r = Reader::new(&bytes);
            let back = read_item_wrapper(&mut r).unwrap().unwrap();
            assert_eq!(back.name, "minecraft:bundle");
            assert_eq!(back.count, 1);
            assert!(back.bundle.is_none());
            assert_eq!(r.remaining(), 0);
        }
        let bytes = item_descriptor_bytes(Some(&filled));
        let mut r = Reader::new(&bytes);
        let back = read_item_descriptor(&mut r).unwrap().unwrap();
        assert!(back.bundle.is_none());
        assert_eq!(r.remaining(), 0);
        let bytes = plain(&filled);
        let mut r = Reader::new(&bytes);
        let back = read_plain_stack(&mut r).unwrap().unwrap();
        assert!(back.bundle.is_none());
        assert_eq!(r.remaining(), 0);
        // Dyed bundles take the same gap (no colour exception),
        // and `selected` alone never changes the wire bytes.
        let dyed_empty = ItemStack::with_id(
            "minecraft:red_bundle", 1, 0, 7);
        let mut dyed = dyed_empty.clone();
        dyed.bundle_data_mut().items =
            vec![ItemStack::with_id("minecraft:emerald", 3, 0, 8)];
        dyed.bundle_data_mut().selected = 0;
        assert_ne!(dyed.numeric_id(), 0,
                   "dyed bundle must resolve, not encode as air");
        assert_eq!(item_wrapper_bytes(Some(&dyed)),
                   item_wrapper_bytes(Some(&dyed_empty)));
        // Descriptor-variant reader (transaction cereal form)
        // also returns bundle None. Hand-build its layout:
        // lei16 id, le16 count, varuint meta, bool+variant+id,
        // varuint block runtime, extra byte-string.
        let mut w = Writer::new();
        w.lei16(filled.numeric_id());
        w.le16(1);
        w.varuint(0);
        w.bool(true);
        w.varuint(0); // variant
        w.varint(7); // stack id
        w.varuint(0); // block runtime id
        write_stack_extra(&mut w, &filled);
        let bytes = w.finish();
        let mut r = Reader::new(&bytes);
        let back = read_descriptor_variant(&mut r).unwrap().unwrap();
        assert_eq!(back.name, "minecraft:bundle");
        assert!(back.bundle.is_none());
        assert_eq!(r.remaining(), 0);
        // Filled + named: the opaque NBT survives, contents do
        // not — the two must not be conflated when the verified
        // key lands (merge, never overwrite the name).
        let nbt: Vec<u8> = vec![
            0x0A, 0, 0,
            0x0A, 7, 0, b'd', b'i', b's', b'p', b'l', b'a', b'y',
            0x08, 4, 0, b'N', b'a', b'm', b'e',
            2, 0, b'H', b'i',
            0, 0,
        ];
        let mut named_filled = filled.clone();
        named_filled.nbt = Some(nbt.clone());
        let mut named_empty = empty.clone();
        named_empty.nbt = Some(nbt.clone());
        assert_eq!(item_wrapper_bytes(Some(&named_filled)),
                   item_wrapper_bytes(Some(&named_empty)));
        let bytes = item_wrapper_bytes(Some(&named_filled));
        let mut r = Reader::new(&bytes);
        let back = read_item_wrapper(&mut r).unwrap().unwrap();
        assert_eq!(back.nbt.as_deref(), Some(nbt.as_slice()));
        assert!(back.bundle.is_none());
        // Bundle data parked on a non-bundle stack is dropped
        // just as silently (writer never checks is_bundle_name).
        let mut stray = ItemStack::with_id(
            "minecraft:emerald", 1, 0, 7);
        stray.bundle_data_mut().items =
            vec![ItemStack::with_id("minecraft:diamond", 1, 0, 8)];
        assert_eq!(item_wrapper_bytes(Some(&stray)),
                   item_wrapper_bytes(Some(
                       &ItemStack::with_id(
                           "minecraft:emerald", 1, 0, 7))));
    }

    #[test]
    fn bh_max_stack_delegates_to_registry() {
        for name in ["minecraft:stone", "minecraft:egg",
                     "minecraft:diamond_sword", "minecraft:oak_sign",
                     "minecraft:standing_sign", "minecraft:banner",
                     "minecraft:wall_banner", "minecraft:bundle",
                     "minecraft:fake_sign", "minecraft:fake_banner",
                     "oak_sign", ""] {
            assert_eq!(max_stack_size(name),
                       registry().max_stack_size(name), "{name}");
        }
        // The old local rule gave 16 by suffix alone.
        assert_eq!(max_stack_size("minecraft:fake_sign"), 64);
        assert_eq!(max_stack_size("minecraft:fake_banner"), 64);
        assert_eq!(max_stack_size("minecraft:egg"), 16);
        assert_eq!(max_stack_size("minecraft:diamond_sword"), 1);
    }

    #[test]
    fn bh_item_to_block_name_owner() {
        assert_eq!(item_to_block_name(""), None);
        assert_eq!(item_to_block_name("minecraft:wheat_seeds")
                       .as_deref(), Some("minecraft:wheat"));
        assert_eq!(item_to_block_name("minecraft:oak_sign")
                       .as_deref(), Some("minecraft:standing_sign"));
        assert_eq!(item_to_block_name("minecraft:stone").as_deref(),
                   Some("minecraft:stone"));
        assert_eq!(item_to_block_name("minecraft:diamond_sword"),
                   None);
        assert_eq!(item_to_block_name("minecraft:air"), None);
    }

    #[test]
    fn bh_block_runtime_id_for_item_single_resolution() {
        // Block items resolve to their block's runtime id,
        // including a synthesised sign candidate.
        for (item, block) in [
            ("minecraft:stone", "minecraft:stone"),
            ("minecraft:oak_sign", "minecraft:standing_sign"),
            ("minecraft:dark_oak_sign",
             "minecraft:darkoak_standing_sign"),
        ] {
            assert!(is_block_item(item), "{item}");
            assert_eq!(block_runtime_id_for_item(item),
                       registry().runtime_id(block, &[]),
                       "{item}");
        }
        // Placeable non-block items place a block but carry
        // no block runtime id; non-placeable/unknown/empty
        // names are 0 too. None may leak a resolved id.
        for item in [
            "minecraft:redstone", "minecraft:wheat_seeds",
            "minecraft:water_bucket", "minecraft:string",
            "minecraft:sugar_cane", "minecraft:diamond_sword",
            "minecraft:air", "minecraft:no_such_item_xyz", "",
        ] {
            assert!(!is_block_item(item), "{item}");
            assert_eq!(block_runtime_id_for_item(item), 0,
                       "{item}");
        }
        // The two predicates stay consistent: a non-block
        // item never yields a runtime id.
        for item in ["minecraft:stone", "minecraft:dirt",
                     "minecraft:carrot", "minecraft:banner"] {
            if !is_block_item(item) {
                assert_eq!(block_runtime_id_for_item(item), 0,
                           "{item}");
            }
        }
    }

    #[test]
    fn bh_default_gamerules_complete_bedrock_set() {
        use GameRuleValue::{Bool, Int};
        let rules = default_gamerules();
        // 26 original + 8 Bedrock extras + dolimitedcrafting.
        assert_eq!(rules.len(), 35, "{rules:?}");
        let mut names: Vec<&str> =
            rules.iter().map(|(n, _)| n.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 35, "duplicate gamerule names");
        let get = |name: &str| {
            rules.iter().find(|(n, _)| n == name)
                .map(|(_, v)| v.clone())
        };
        // Coordinates on by default (deliberate, see fn doc).
        assert_eq!(get("showcoordinates"), Some(Bool(true)));
        // The eight Bedrock extras, vanilla defaults/types.
        assert_eq!(get("commandblocksenabled"), Some(Bool(true)));
        assert_eq!(get("functioncommandlimit"), Some(Int(10000)));
        assert_eq!(get("playerssleepingpercentage"), Some(Int(100)));
        assert_eq!(get("recipesunlock"), Some(Bool(true)));
        assert_eq!(get("showbordereffect"), Some(Bool(true)));
        assert_eq!(get("showdaysplayed"), Some(Bool(false)));
        assert_eq!(get("showrecipemessages"), Some(Bool(true)));
        assert_eq!(get("showtags"), Some(Bool(true)));
        // Plus dolimitedcrafting (vanilla default off).
        assert_eq!(get("dolimitedcrafting"), Some(Bool(false)));
        // Pre-existing defaults unchanged.
        assert_eq!(get("keepinventory"), Some(Bool(false)));
        assert_eq!(get("doimmediaterespawn"), Some(Bool(false)));
        assert_eq!(get("pvp"), Some(Bool(true)));
        assert_eq!(get("randomtickspeed"), Some(Int(1)));
        assert_eq!(get("spawnradius"), Some(Int(5)));
        assert_eq!(get("maxcommandchainlength"), Some(Int(65536)));
        // WorldState default carries the same full set, so
        // StartGame syncs it without any /gamerule set first.
        assert_eq!(WorldState::default().gamerules, rules);
    }

    #[test]
    fn bh_gamerules_bytes_roundtrip_full_set() {
        let rules = default_gamerules();
        let mut sorted = rules.clone();
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        for start_game in [true, false] {
            let bytes = gamerules_bytes(&rules, start_game);
            let mut r = Reader::new(&bytes);
            assert_eq!(r.varuint(), Some(35));
            for (name, value) in &sorted {
                assert_eq!(r.string().as_deref(), Some(name.as_str()));
                assert_eq!(r.bool(), Some(true),
                           "{name} player-modifiable");
                match value {
                    GameRuleValue::Bool(b) => {
                        assert_eq!(r.varuint(), Some(1), "{name} type");
                        assert_eq!(r.bool(), Some(*b), "{name}");
                    }
                    GameRuleValue::Int(i) => {
                        assert_eq!(r.varuint(), Some(2), "{name} type");
                        assert_eq!(r.varuint(), Some(*i as u64),
                                   "{name}");
                    }
                }
            }
            assert_eq!(r.remaining(), 0,
                       "trailing bytes break the client");
        }
        // GameRulesChanged is exactly the id + the same list.
        let pkt = game_rules_changed_packet(&rules);
        assert_eq!(first_id(&pkt), PK_GAME_RULES_CHANGED);
        assert_eq!(&pkt[1..],
                   gamerules_bytes(&rules, false).as_slice());
        // The new rules really ride the wire, not just the table.
        let wire = gamerules_bytes(&rules, true);
        for name in ["showcoordinates", "dolimitedcrafting",
                     "commandblocksenabled", "functioncommandlimit",
                     "playerssleepingpercentage", "recipesunlock",
                     "showbordereffect", "showdaysplayed",
                     "showrecipemessages", "showtags"] {
            assert!(wire.windows(name.len())
                        .any(|w| w == name.as_bytes()),
                    "{name} missing from gamerules wire bytes");
        }
    }

    #[test]
    fn bh_stack_extra_nbt_preserved_and_strict() {
        // LE-NBT root compound: display.Name = "Hi" (server.rs
        // stack_nbt_bytes shape). It must survive all three
        // stack forms now (BUNDLE_WIRE \u00a75.2 prerequisite);
        // bundle contents still do not (pinned test above).
        let nbt: Vec<u8> = vec![
            0x0A, 0, 0, // root compound, name ""
            0x0A, 7, 0, b'd', b'i', b's', b'p', b'l', b'a', b'y',
            0x08, 4, 0, b'N', b'a', b'm', b'e',
            2, 0, b'H', b'i',
            0, 0,
        ];
        let mut stack = ItemStack::with_id(
            "minecraft:diamond_sword", 1, 0, 9);
        stack.nbt = Some(nbt.clone());
        for bytes in [item_wrapper_bytes(Some(&stack)),
                      item_descriptor_bytes(Some(&stack))] {
            let mut r = Reader::new(&bytes);
            let back = if bytes == item_wrapper_bytes(Some(&stack)) {
                read_item_wrapper(&mut r)
            } else {
                read_item_descriptor(&mut r)
            }.unwrap().unwrap();
            assert_eq!(back.nbt.as_deref(), Some(nbt.as_slice()));
            assert_eq!(r.remaining(), 0);
        }
        let mut w = Writer::new();
        write_plain_stack(&mut w, Some(&stack));
        let bytes = w.finish();
        let mut r = Reader::new(&bytes);
        assert_eq!(read_plain_stack(&mut r).unwrap().unwrap().nbt,
                   Some(nbt.clone()));
        // Shield: blocking tick present in writer output and
        // required by the reader.
        let shield = ItemStack::with_id("minecraft:shield", 1, 0, 3);
        let bytes = item_wrapper_bytes(Some(&shield));
        let mut r = Reader::new(&bytes);
        assert!(read_item_wrapper(&mut r).unwrap().is_some());
        let truncated = &bytes[..bytes.len() - 1];
        // Re-frame the shortened extra data: last varuint-
        // prefixed field shrinks by one byte.
        let mut bad = truncated.to_vec();
        // Extra data is 18 bytes (2 + 8 + 8 tick) behind a
        // 1-byte length prefix; after truncation the field
        // is prefix + 17 bytes.
        let extra_len_pos = bad.len() - 18;
        assert_eq!(bad[extra_len_pos], 18);
        bad[extra_len_pos] -= 1;
        let mut r = Reader::new(&bad);
        assert!(read_item_wrapper(&mut r).is_err(),
                "shield without full blocking tick must error");
        // Malformed extra data errors, never fabricates.
        for extra in [
            vec![0xFF, 0xFF, 0x02, 0x0A, 0, 0, 0, // bad version
                 0, 0, 0, 0, 0, 0, 0, 0],
            vec![0xFF, 0xFF, 0x01, 0x0A, 0, 0, // truncated NBT
                 0, 0, 0, 0, 0, 0, 0, 0],
            vec![0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xAA], // trailing
            vec![5, 0, 0, 0, 0, 0, 0, 0, 0, 0], // legacy length
            vec![0, 0, 1, 0, 0, 0, 2, 0, 0xFF, 0xFE, // bad UTF-8
                 0, 0, 0, 0],
            vec![0], // truncated envelope
        ] {
            assert!(parse_stack_extra(&extra, false).is_err(),
                    "extra {extra:02x?} must error");
        }
        assert_eq!(parse_stack_extra(&EMPTY_EXTRA_DATA, false)
                       .unwrap(), None);
        // Unknown network id is an error, not a vanished stack.
        let mut w = Writer::new();
        w.varint(32000); w.le16(1); w.varuint(0); w.bool(false);
        w.varint(0); write_byte_string(&mut w, &EMPTY_EXTRA_DATA);
        let bytes = w.finish();
        let mut r = Reader::new(&bytes);
        assert!(read_item_wrapper(&mut r).is_err());
    }

    #[test]
    fn bh_le_nbt_merge_entry_and_writer_fail_closed() {
        // BH77 prerequisite only: no bundle key is merged
        // anywhere yet (unverified, see BundleData doc). The
        // merge must preserve unknown entries byte-for-byte.
        fn entry(tag: u8, name: &[u8], payload: &[u8]) -> Vec<u8> {
            let mut v = vec![tag];
            v.extend_from_slice(&(name.len() as i16).to_le_bytes());
            v.extend_from_slice(name);
            v.extend_from_slice(payload);
            v
        }
        let damage = entry(3, b"Damage", &5i32.to_le_bytes());
        let name = entry(8, b"Name", &[2, 0, b'H', b'i']);
        // Unknown entry with a non-UTF-8 name.
        let unknown = entry(1, &[0xFF], &[7]);
        let mut compound = vec![10, 0, 0];
        compound.extend_from_slice(&damage);
        compound.extend_from_slice(&name);
        compound.extend_from_slice(&unknown);
        compound.push(0);
        // Replace keeps position; neighbours verbatim.
        let damage9 = entry(3, b"Damage", &9i32.to_le_bytes());
        let mut expected = vec![10, 0, 0];
        expected.extend_from_slice(&damage9);
        expected.extend_from_slice(&name);
        expected.extend_from_slice(&unknown);
        expected.push(0);
        assert_eq!(
            velors_core::nbt::bedrock_le_compound_merge_entry(
                Some(&compound), "Damage", Some(&damage9))
                .unwrap(),
            Some(expected));
        // New key appends; removal drops only that key.
        let ench = entry(9, b"ench", &[10, 0, 0, 0, 0]);
        let merged = velors_core::nbt::bedrock_le_compound_merge_entry(
            Some(&compound), "ench", Some(&ench))
            .unwrap().unwrap();
        assert!(merged.ends_with(&[ench.as_slice(), &[0]].concat()));
        let removed = velors_core::nbt::bedrock_le_compound_merge_entry(
            Some(&merged), "Name", None).unwrap().unwrap();
        assert!(!removed.windows(4).any(|w| w == b"Name"));
        assert!(removed.windows(6).any(|w| w == b"Damage"));
        // Empty results canonicalise to None (no NBT).
        assert_eq!(velors_core::nbt::bedrock_le_compound_merge_entry(None, "ench", None)
                       .unwrap(), None);
        let only = velors_core::nbt::bedrock_le_compound_merge_entry(
            None, "ench", Some(&ench)).unwrap().unwrap();
        assert_eq!(velors_core::nbt::bedrock_le_compound_merge_entry(
                       Some(&only), "ench", None).unwrap(), None);
        // Malformed inputs error, never partial compounds.
        for (c, k, e) in [
            (Some(&compound[..compound.len() - 1]), "ench",
             Some(ench.as_slice())), // truncated compound
            (Some(&[compound.as_slice(), &[0xAA]].concat()[..]),
             "ench", Some(ench.as_slice())), // trailing bytes
            (Some(&compound[..]), "Damage",
             Some(name.as_slice())), // entry name != key
            (Some(&compound[..]), "",
             Some(ench.as_slice())), // empty key
            (Some(&compound[..]), "ench",
             Some(&[ench.as_slice(), &[0xAA]].concat()[..])),
            (Some(&compound[..]), "ench",
             Some(&[0u8][..])), // End tag is not an entry
        ] {
            assert!(velors_core::nbt::bedrock_le_compound_merge_entry(c, k, e).is_err(),
                    "merge {k:?} must error");
        }
        // Writer fails closed: malformed, trailing, or empty
        // NBT encodes exactly like no NBT, in the shared
        // extra-data writer (all three stack forms).
        let plain = ItemStack::with_id(
            "minecraft:diamond_sword", 1, 0, 9);
        for bad in [vec![1, 2, 3], vec![10, 0, 0, 0],
                    [compound.as_slice(), &[0xAA]].concat()] {
            let mut stack = plain.clone();
            stack.nbt = Some(bad);
            assert_eq!(item_wrapper_bytes(Some(&stack)),
                       item_wrapper_bytes(Some(&plain)));
            assert_eq!(item_descriptor_bytes(Some(&stack)),
                       item_descriptor_bytes(Some(&plain)));
        }
        let mut stack = plain.clone();
        stack.nbt = Some(compound);
        assert_ne!(item_wrapper_bytes(Some(&stack)),
                   item_wrapper_bytes(Some(&plain)));
    }

    #[test]
    fn bh_stack_extra_block_list_writer_bounds_match_reader() {
        // Writer/reader bound parity for CanPlaceOn/
        // CanDestroy: an overlong id (> i16::MAX bytes)
        // used to truncate to a negative lei16 length and
        // a list past the cap was emitted whole — both
        // forms `parse_stack_extra` rejects. The writer
        // now drops/caps to exactly what the reader
        // accepts; in-bounds lists pass through unchanged.
        let long = "x".repeat(i16::MAX as usize + 1);
        let mut list = vec![long, "minecraft:stone".to_string()];
        list.extend((0..MAX_STACK_EXTRA_LIST_ENTRIES)
            .map(|i| format!("minecraft:b{}", i)));
        let ids: Vec<&String> =
            wire_stack_block_ids(&list).collect();
        assert_eq!(ids.len(), MAX_STACK_EXTRA_LIST_ENTRIES);
        assert_eq!(ids[0], "minecraft:stone");
        assert!(ids.iter()
            .all(|id| id.len() <= i16::MAX as usize));
        // Boundary (exactly i16::MAX) and ordinary lists
        // are kept verbatim, in order.
        let valid = vec![
            "y".repeat(i16::MAX as usize),
            "minecraft:dirt".to_string(),
        ];
        let kept: Vec<&String> =
            wire_stack_block_ids(&valid).collect();
        assert_eq!(kept, valid.iter().collect::<Vec<_>>());
    }

    #[test]
    fn bh_update_abilities_consumes_player_abilities() {
        // Tail layout: le32 set, le32 values, lef32 fly,
        // lef32 walk. Decode from the end (packet-id varuint
        // length is not part of what is pinned here).
        fn tail(pkt: &[u8]) -> (u32, u32, f32, f32) {
            let n = pkt.len();
            let le32 = |at: usize| u32::from_le_bytes(
                pkt[at..at + 4].try_into().unwrap());
            let lef32 = |at: usize| f32::from_le_bytes(
                pkt[at..at + 4].try_into().unwrap());
            (le32(n - 16), le32(n - 12),
             lef32(n - 8), lef32(n - 4))
        }
        let bit = |ability: u32| 1u32 << ability;
        let all_set = [
            ABILITY_BUILD, ABILITY_MINE, ABILITY_DOORS,
            ABILITY_CONTAINERS, ABILITY_ATTACK_PLAYERS,
            ABILITY_ATTACK_MOBS, ABILITY_OPERATOR,
            ABILITY_TELEPORT, ABILITY_INVULNERABLE,
            ABILITY_FLYING, ABILITY_ALLOW_FLIGHT,
            ABILITY_INFINITE_RESOURCES, ABILITY_LIGHTNING,
            ABILITY_FLY_SPEED, ABILITY_WALK_SPEED,
            ABILITY_MUTED, ABILITY_WORLD_BUILDER,
            ABILITY_NO_CLIP, ABILITY_PRIVILEGED_BUILDER,
        ].iter().fold(0, |acc, a| acc | bit(*a));
        let interact = bit(ABILITY_DOORS) | bit(ABILITY_CONTAINERS)
            | bit(ABILITY_ATTACK_PLAYERS)
            | bit(ABILITY_ATTACK_MOBS);
        // Wrapper derivation pinned per gamemode.
        let cases: [(i32, bool, bool, u32); 8] = [
            (0, false, false,
             bit(ABILITY_BUILD) | bit(ABILITY_MINE) | interact),
            (1, true, true,
             bit(ABILITY_BUILD) | bit(ABILITY_MINE) | interact
                 | bit(ABILITY_OPERATOR) | bit(ABILITY_TELEPORT)
                 | bit(ABILITY_INVULNERABLE) | bit(ABILITY_FLYING)
                 | bit(ABILITY_ALLOW_FLIGHT)
                 | bit(ABILITY_INFINITE_RESOURCES)),
            (2, false, true, interact),
            (3, false, true,
             bit(ABILITY_INVULNERABLE) | bit(ABILITY_FLYING)
                 | bit(ABILITY_ALLOW_FLIGHT) | bit(ABILITY_NO_CLIP)),
            // Spectator with the stored toggle off: flight
            // is forced on, exactly as the live
            // `Player::abilities()` derivation encodes it.
            (3, false, false,
             bit(ABILITY_INVULNERABLE) | bit(ABILITY_FLYING)
                 | bit(ABILITY_ALLOW_FLIGHT)
                 | bit(ABILITY_NO_CLIP)),
            // Out-of-range ids clamp like `Player::abilities`
            // (`> 3` spectator, `< 0` survival with the stored
            // toggle cleared); operator/teleport follow `op`.
            (4, false, false,
             bit(ABILITY_INVULNERABLE) | bit(ABILITY_FLYING)
                 | bit(ABILITY_ALLOW_FLIGHT)
                 | bit(ABILITY_NO_CLIP)),
            (99, true, true,
             bit(ABILITY_INVULNERABLE) | bit(ABILITY_FLYING)
                 | bit(ABILITY_ALLOW_FLIGHT)
                 | bit(ABILITY_NO_CLIP)
                 | bit(ABILITY_OPERATOR)
                 | bit(ABILITY_TELEPORT)),
            (-1, false, true,
             bit(ABILITY_BUILD) | bit(ABILITY_MINE) | interact),
        ];
        for (gamemode, op, flying, values) in cases {
            let mut player = PlayerState::default();
            player.gamemode = gamemode;
            player.op = op;
            player.flying = flying;
            let (set, got, fly, walk) =
                tail(&update_abilities_packet(&player));
            assert_eq!(set, all_set, "mode {gamemode}");
            assert_eq!(got, values, "mode {gamemode}");
            assert_eq!(fly, FLIGHT_SPEED_MULTIPLIER);
            assert_eq!(walk, MOVEMENT_ATTRIBUTE);
        }
        // The struct encoder honours fields the wrapper never
        // sets (muted, custom speeds) and operator perms.
        let abilities = crate::player::PlayerAbilities {
            mode: velors_core::game_mode::GameMode::Survival,
            build: false, mine: false, doors: false,
            containers: false, attack_players: false,
            attack_mobs: false, operator: true,
            teleport: false, invulnerable: false,
            flying: false, allow_flight: false,
            infinite_resources: false, lightning: false,
            muted: true, world_builder: false, no_clip: false,
            privileged_builder: false,
            fly_speed: 0.5, walk_speed: 0.2,
        };
        let pkt = update_abilities_packet_with(42, &abilities);
        // Exact prefix: varuint id 187 (0xBB 0x01), LE i64
        // runtime id, player perm 2 / command perm 1 for an
        // operator, layer count 1, LE u16 base-layer type 1.
        assert_eq!(PK_UPDATE_ABILITIES, 187);
        assert_eq!(&pkt[..15], &[
            0xBB, 0x01, 42, 0, 0, 0, 0, 0, 0, 0, 2, 1, 1, 1, 0,
        ]);
        assert_eq!(pkt.len(), 15 + 16);
        // Non-operator perms are 1 / 0 (the member case
        // pinned here; PlayerState::default is a member).
        let mut member = PlayerState::default();
        member.runtime_id = 7;
        member.op = false;
        let pkt_member = update_abilities_packet(&member);
        assert_eq!(&pkt_member[10..15], &[1, 0, 1, 1, 0]);
        let (_, member_values, _, _) = tail(&pkt_member);
        assert_eq!(member_values & bit(ABILITY_OPERATOR), 0);
        assert_eq!(member_values & bit(ABILITY_TELEPORT), 0);
        let (set, values, fly, walk) = tail(&pkt);
        assert_eq!(set, all_set);
        assert_eq!(values,
                   bit(ABILITY_OPERATOR) | bit(ABILITY_MUTED));
        assert_eq!((fly, walk), (0.5, 0.2));
    }

    // Join-expression fixture (ABILITIES_JOIN_FIX_PLAN §4):
    // a fresh player (runtime id 1, not op, `state.flying`
    // explicitly false as at join) encoded exactly as
    // `send_pre_spawn` encodes it —
    // `update_abilities_packet_with(p.runtime_id(),
    // &p.abilities())` — never the legacy PlayerState
    // wrapper derivation.
    fn bh_join_player(mode: i32) -> crate::player::Player {
        let (tx, _rx) = flume::bounded(16);
        let mut p = crate::player::Player::new(
            "127.0.0.1:19132".parse().unwrap(), 1,
            (0.5, 64.0, 0.5), mode, false, 8, tx);
        p.state.flying = false;
        p
    }

    fn bh_join_abilities_bytes(mode: i32) -> Vec<u8> {
        let p = bh_join_player(mode);
        update_abilities_packet_with(
            p.runtime_id(), &p.abilities())
    }

    #[test]
    fn bh_join_abilities_spectator_forced_fly() {
        // Headline regression: spectator joins with
        // `state.flying == false`, but the live derivation
        // forces flight, so the join packet must already say
        // flying/allow-flight/no-clip/invulnerable with no
        // interact bits — no pause-menu resync needed.
        let p = bh_join_player(3);
        assert!(!p.state.flying);
        let pkt = update_abilities_packet_with(
            p.runtime_id(), &p.abilities());
        // Values bitmask is the le32 at len-12 (tail layout
        // pinned by bh_update_abilities_consumes_player_abilities).
        let values = u32::from_le_bytes(
            pkt[pkt.len() - 12..pkt.len() - 8]
                .try_into().unwrap());
        let bit = |ability: u32| 1u32 << ability;
        let forced = bit(ABILITY_FLYING)
            | bit(ABILITY_ALLOW_FLIGHT)
            | bit(ABILITY_NO_CLIP)
            | bit(ABILITY_INVULNERABLE);
        assert_eq!(values & forced, forced);
        let interact = bit(ABILITY_BUILD) | bit(ABILITY_MINE)
            | bit(ABILITY_DOORS) | bit(ABILITY_CONTAINERS)
            | bit(ABILITY_ATTACK_PLAYERS)
            | bit(ABILITY_ATTACK_MOBS);
        assert_eq!(values & interact, 0);
        // Exact bytes of the existing encoder for this input:
        // id 187, runtime 1, perms 1/0, layer 1, set mask
        // bits 0..=18, values 0x0002_0700, fly 0.05, walk 0.10.
        assert_eq!(pkt, vec![
            0xBB, 0x01, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 1, 0,
            0xFF, 0xFF, 0x07, 0x00, 0x00, 0x07, 0x02, 0x00,
            0xCD, 0xCC, 0x4C, 0x3D, 0xCD, 0xCC, 0xCC, 0x3D,
        ]);
        // The PlayerState wrapper now derives through the
        // same owner normalization, so it agrees byte for
        // byte with the live join derivation.
        assert_eq!(pkt, update_abilities_packet(&p.state));
        assert_eq!(heavy_packet_kind(&pkt), None);
    }

    #[test]
    fn bh_join_abilities_gamemode_normalization() {
        // Gamemode matrix at join (flying=false, not op,
        // runtime 1): exact encoder bytes per in-range mode.
        // Only the values le32 (bytes 19..23) differs:
        // survival 0x3F, creative 0xD3F (invulnerable +
        // allow-flight + infinite, flying still off until
        // toggled), adventure 0x3C, spectator 0x0002_0700.
        let cases: [(i32, [u8; 4]); 4] = [
            (0, [0x3F, 0x00, 0x00, 0x00]),
            (1, [0x3F, 0x0D, 0x00, 0x00]),
            (2, [0x3C, 0x00, 0x00, 0x00]),
            (3, [0x00, 0x07, 0x02, 0x00]),
        ];
        for (mode, values) in cases {
            let mut expected = vec![
                0xBB, 0x01, 1, 0, 0, 0, 0, 0, 0, 0,
                1, 0, 1, 1, 0, 0xFF, 0xFF, 0x07, 0x00,
            ];
            expected.extend_from_slice(&values);
            expected.extend_from_slice(&[
                0xCD, 0xCC, 0x4C, 0x3D,
                0xCD, 0xCC, 0xCC, 0x3D,
            ]);
            assert_eq!(bh_join_abilities_bytes(mode), expected,
                       "mode {mode}");
        }
        // Out-of-range ids encode as their normalized mode,
        // byte-identical to the in-range join packet:
        // 4/99 -> spectator, -1 -> survival.
        assert_eq!(bh_join_abilities_bytes(4),
                   bh_join_abilities_bytes(3));
        assert_eq!(bh_join_abilities_bytes(99),
                   bh_join_abilities_bytes(3));
        assert_eq!(bh_join_abilities_bytes(-1),
                   bh_join_abilities_bytes(0));
        for mode in [4, -1] {
            let p = bh_join_player(mode);
            assert_eq!(
                update_abilities_packet_with(
                    p.runtime_id(), &p.abilities()),
                update_abilities_packet(&p.state),
                "mode {mode}");
        }
    }

    // ---------------------------------------------------------------
    // send_pre_spawn join-order harness.
    //
    // Two halves, because this lane owns packets.rs only:
    //
    // 1. A packets-side fixture (`bh_pre_spawn_fixture`) that
    //    rebuilds the exact pre-spawn burst with the same
    //    builder expressions, in the same order, as
    //    `server.rs::Game::send_pre_spawn`, plus a contract
    //    validator (`bh_pre_spawn_contract`) that is also fed
    //    deliberate mutations (swap / insert-heavy / legacy
    //    abilities / move-PlayerList) and must reject every
    //    one — so the harness is proven to bite, not just to
    //    describe the happy path.
    // 2. A source pin (`bh_send_pre_spawn_source_pin`) that
    //    reads server.rs at compile time (`include_str!`, the
    //    lib.rs re-export-audit precedent) and requires the
    //    exact join expressions in exact order inside
    //    `send_pre_spawn` / `tick_join_packets`. A server-side
    //    revert to the legacy abilities wrapper, a reorder of
    //    the burst, or a HeavyGate heavy (AvailableCommands /
    //    CreativeContent / CraftingData / PlayerSkin) moved
    //    into the pre-spawn burst therefore FAILS a packets
    //    test, even though this lane cannot edit server.rs.
    //
    // Contract pinned (072-skin + black-screen stagger):
    // 20 packets; UpdateAbilities (id 187) is the 5th packet
    // (index 4), encoded as
    // `update_abilities_packet_with(player.runtime_id(),
    // &player.abilities())`, and is NOT heavy. The ONLY
    // heavy packet allowed pre-spawn is the own-skin
    // PlayerList TYPE_ADD, last (index 19); Big heavies
    // (76/145/52) and PlayerSkin (93) never appear pre-spawn
    // (they are tick_join_packets steps after PLAYER_SPAWN,
    // HeavyGate-paced), and no PlayStatus/PLAYER_SPAWN is in
    // the burst. Send grouping: [StartGame],
    // [identifiers, biomes], [tail .. spawn-pos],
    // [PlayerList], FIFO.
    //
    // SERVER-SIDE OWED (documented, not done here — server.rs
    // is another lane): replace the source pin with an
    // execution proof. Either extract burst construction
    // into a packets-owned `pre_spawn_packets(...)` that
    // send_pre_spawn calls verbatim (then this fixture calls
    // the real function and the source pin shrinks to that
    // one call), or add a server.rs test that drives
    // `Game::send_pre_spawn` and captures the Outbound
    // batches off the player's channel, asserting the same
    // 20-id sequence / slot-4 bytes / batch grouping. Until
    // one of those lands, the source pin is the guard: it
    // proves the expressions/order as written, not runtime
    // delivery, HeavyGate timing, or phone behaviour.
    // ---------------------------------------------------------------

    /// Exact id sequence of the pre-spawn burst.
    fn bh_pre_spawn_expected_ids() -> Vec<u64> {
        vec![
            PK_START_GAME,
            PK_AVAILABLE_ACTOR_IDENTIFIERS,
            PK_BIOME_DEFINITION_LIST,
            PK_UPDATE_ATTRIBUTES,
            PK_UPDATE_ABILITIES, // 5th packet, index 4
            PK_UPDATE_ADVENTURE_SETTINGS,
            PK_SET_ACTOR_DATA,
            PK_INVENTORY_CONTENT, // combined
            PK_INVENTORY_CONTENT, // armor
            PK_INVENTORY_CONTENT, // offhand
            PK_INVENTORY_SLOT,    // UI cursor
            PK_INVENTORY_SLOT,    // crafting 28
            PK_INVENTORY_SLOT,    // crafting 29
            PK_INVENTORY_SLOT,    // crafting 30
            PK_INVENTORY_SLOT,    // crafting 31
            PK_MOB_EQUIPMENT,
            PK_PLAYER_HOTBAR,
            PK_SET_TIME,
            PK_SET_SPAWN_POSITION,
            PK_PLAYER_LIST, // own skin, last, only heavy
        ]
    }

    /// Contract validator shared by the positive fixture test
    /// and the mutation tests. `expected_abilities` is the
    /// exact slot-4 bytes from the live join expression.
    fn bh_pre_spawn_contract(
        packets: &[Vec<u8>],
        expected_abilities: &[u8],
    ) -> Result<(), String> {
        let ids: Vec<u64> =
            packets.iter().map(|p| first_id(p)).collect();
        if ids != bh_pre_spawn_expected_ids() {
            return Err(format!(
                "pre-spawn id order {ids:?} != contract {:?}",
                bh_pre_spawn_expected_ids()));
        }
        // Abilities: same 5th slot, id 187, exact live bytes,
        // never HeavyGate-gated.
        if PK_UPDATE_ABILITIES != 187 || ids[4] != 187 {
            return Err("slot 4 is not UpdateAbilities/187".into());
        }
        if packets[4].as_slice() != expected_abilities {
            return Err(
                "slot 4 bytes != update_abilities_packet_with(\
                 runtime_id(), &abilities())".into());
        }
        if heavy_packet_kind(&packets[4]).is_some() {
            return Err("UpdateAbilities classified heavy".into());
        }
        // Heavies: Big (76/145/52) and PlayerSkin (93) never
        // pre-spawn; the sole heavy is PlayerListAdd, last.
        for (i, pkt) in packets.iter().enumerate() {
            match heavy_packet_kind(pkt) {
                None => {}
                Some(HeavyPacket::PlayerListAdd)
                    if i == packets.len() - 1 => {}
                Some(kind) => {
                    return Err(format!(
                        "heavy {kind:?} at pre-spawn index {i}"));
                }
            }
        }
        for forbidden in [
            PK_AVAILABLE_COMMANDS,
            PK_CREATIVE_CONTENT,
            PK_CRAFTING_DATA,
            PK_PLAYER_SKIN,
            PK_PLAY_STATUS, // PLAYER_SPAWN is post-burst
        ] {
            if ids.contains(&forbidden) {
                return Err(format!(
                    "forbidden pre-spawn packet id {forbidden}"));
            }
        }
        Ok(())
    }

    /// Mirror of `Game::send_pre_spawn` burst construction:
    /// same snapshot inputs available to packets (config
    /// defaults for StartGameConfig, default world), same
    /// expressions, same order, same batch split. Returns
    /// (packets, expected slot-4 abilities bytes).
    fn bh_pre_spawn_fixture(
        mode: i32,
    ) -> (Vec<Vec<u8>>, Vec<u8>) {
        let world = WorldState::default();
        let start_cfg = StartGameConfig::default();
        let mut player = bh_join_player(mode);
        player.sync_state();
        let abilities_packet = update_abilities_packet_with(
            player.runtime_id(), &player.abilities());
        let expected_abilities = abilities_packet.clone();
        let state = &player.state;
        let mut packets = vec![
            start_game_packet_with(state, &world, &start_cfg),
            available_actor_identifiers_packet(),
            biome_definition_list_packet(),
            update_attributes_packet(state),
            abilities_packet,
            update_adventure_settings_packet(
                &AdventureSettings::default()),
            set_actor_data_packet(state),
        ];
        packets.extend(player_inventory_packets(
            &state.inventory, &state.armor, &state.offhand));
        packets.extend(ui_inventory_packets(state));
        packets.push(mob_equipment_packet(state));
        packets.push(player_hotbar_packet(state));
        packets.push(set_time_packet(world.time_of_day));
        packets.push(set_spawn_position_packet(world.spawn));
        packets.push(player_list_packet(state));
        (packets, expected_abilities)
    }

    /// Mirror of the send grouping in send_pre_spawn:
    /// StartGame alone, next two as one batch, tail batch,
    /// PlayerList alone — order unchanged, FIFO.
    fn bh_pre_spawn_batches(
        packets: Vec<Vec<u8>>,
    ) -> Vec<Vec<Vec<u8>>> {
        let mut batches: Vec<Vec<Vec<u8>>> = Vec::new();
        let mut rest = packets.into_iter();
        if let Some(start_game) = rest.next() {
            batches.push(vec![start_game]);
        }
        let identifiers: Vec<Vec<u8>> =
            rest.by_ref().take(2).collect();
        batches.push(identifiers);
        let mut tail: Vec<Vec<u8>> = rest.collect();
        if let Some(player_list) = tail.pop() {
            batches.push(tail);
            batches.push(vec![player_list]);
        } else {
            batches.push(tail);
        }
        batches
    }

    #[test]
    fn bh_send_pre_spawn_fixture_order_and_heavies() {
        // Spectator is the headline join (forced fly); the
        // order/heavy contract must hold for every mode.
        for mode in [0, 1, 2, 3] {
            let (packets, expected) = bh_pre_spawn_fixture(mode);
            assert_eq!(packets.len(), 20, "mode {mode}");
            bh_pre_spawn_contract(&packets, &expected)
                .unwrap_or_else(|e| {
                    panic!("mode {mode}: {e}")
                });
            // Slot 4 is byte-identical to the standalone
            // join-expression fixture for this mode.
            assert_eq!(packets[4],
                       bh_join_abilities_bytes(mode),
                       "mode {mode}");
            assert_eq!(&packets[4][..2], &[0xBB, 0x01],
                       "mode {mode}: varuint id 187");
        }
        // Batch grouping + flattening preserves the burst.
        let (packets, expected) = bh_pre_spawn_fixture(3);
        let batches = bh_pre_spawn_batches(packets.clone());
        let group_ids: Vec<Vec<u64>> = batches.iter()
            .map(|b| b.iter().map(|p| first_id(p)).collect())
            .collect();
        let ids = bh_pre_spawn_expected_ids();
        assert_eq!(group_ids, vec![
            ids[0..1].to_vec(),
            ids[1..3].to_vec(),
            ids[3..19].to_vec(),
            ids[19..20].to_vec(),
        ]);
        let flat: Vec<Vec<u8>> =
            batches.into_iter().flatten().collect();
        assert_eq!(flat, packets);
        bh_pre_spawn_contract(&flat, &expected).unwrap();
    }

    #[test]
    fn bh_send_pre_spawn_contract_rejects_mutations() {
        // The harness must bite: every plausible revert /
        // reorder / heavy-leak mutation is rejected.
        let (packets, expected) = bh_pre_spawn_fixture(3);
        bh_pre_spawn_contract(&packets, &expected).unwrap();

        // Abilities/adventure swap (slot 4 moves).
        let mut m = packets.clone();
        m.swap(4, 5);
        assert!(bh_pre_spawn_contract(&m, &expected).is_err(),
                "swap abilities out of 5th slot accepted");

        // Wrong-mode abilities in the same slot: survival
        // bytes lack forced fly/no-clip, so exact-bytes
        // check fails even though id/order still look right.
        let wrong_mode = bh_join_player(0);
        let mut m = packets.clone();
        m[4] = update_abilities_packet(&wrong_mode.state);
        assert_ne!(m[4], expected);
        assert!(bh_pre_spawn_contract(&m, &expected).is_err(),
                "wrong-mode abilities accepted");

        // Each Big heavy / PlayerSkin leaked pre-spawn.
        for heavy in [
            creative_content_packet(),
            crafting_data_packet(),
            crafting_data_empty_packet(),
            player_skin_packet(&sample_player()),
        ] {
            let mut m = packets.clone();
            m.insert(5, heavy);
            assert!(bh_pre_spawn_contract(&m, &expected).is_err(),
                    "heavy leaked into pre-spawn accepted");
        }

        // PlayerList pulled forward / duplicated / dropped:
        // the own-skin entry is last and singular.
        let mut m = packets.clone();
        let player_list = m.pop().unwrap();
        m.insert(4, player_list);
        assert!(bh_pre_spawn_contract(&m, &expected).is_err(),
                "PlayerList not last accepted");
        let mut m = packets.clone();
        let dup = m.last().unwrap().clone();
        m.push(dup);
        assert!(bh_pre_spawn_contract(&m, &expected).is_err(),
                "duplicate PlayerList accepted");
        let mut m = packets.clone();
        m.pop();
        assert!(bh_pre_spawn_contract(&m, &expected).is_err(),
                "missing PlayerList accepted");

        // PLAYER_SPAWN inside the burst.
        let mut m = packets.clone();
        m.insert(19, play_status_packet(3));
        assert!(bh_pre_spawn_contract(&m, &expected).is_err(),
                "PLAYER_SPAWN pre-spawn accepted");
    }

    /// Whitespace-stripped body of one server.rs function,
    /// from `start` marker to the next function marker.
    /// Whitespace-only reformatting cannot break the pin;
    /// any expression/order change can.
    fn bh_server_fn_normalized(
        start: &str,
        end: &str,
    ) -> String {
        const SERVER: &str = include_str!("server.rs");
        let from = SERVER.find(start).unwrap_or_else(|| {
            panic!("server.rs: {start} not found — join path \
                    moved/renamed; update this pin and the \
                    fixture together (server-side owed: \
                    execution proof, see harness doc)")
        });
        let to = SERVER[from..].find(end).map(|i| from + i)
            .unwrap_or_else(|| {
                panic!("server.rs: {end} after {start} not found")
            });
        SERVER[from..to].chars()
            .filter(|c| !c.is_whitespace()).collect()
    }

    #[test]
    fn bh_send_pre_spawn_source_pin() {
        let body = bh_server_fn_normalized(
            "fn send_pre_spawn(&mut self, addr: SocketAddr) {",
            "\n    fn send_chunks");
        // Exact expressions, exact order. The vec! needle
        // alone pins abilities as the 5th element; the let
        // needle pins the live-derivation expression.
        let needles = [
            "letworld=self.world_state();",
            "letstart_cfg=StartGameConfig::from_config(\
             &self.config());",
            "player.sync_state();",
            "letabilities_packet=\
             update_abilities_packet_with(\
             player.runtime_id(),&player.abilities());",
            "letstate=&player.state;",
            "letmutpackets=vec![\
             start_game_packet_with(state,&world,&start_cfg),\
             available_actor_identifiers_packet(),\
             biome_definition_list_packet(),\
             update_attributes_packet(state),\
             abilities_packet,\
             update_adventure_settings_packet(\
             &AdventureSettings::default()),\
             set_actor_data_packet(state),];",
            "packets.extend(player_inventory_packets(\
             &state.inventory,&state.armor,&state.offhand));",
            "packets.extend(ui_inventory_packets(state));",
            "packets.push(mob_equipment_packet(state));",
            "packets.push(player_hotbar_packet(state));",
            "packets.push(set_time_packet(world.time_of_day));",
            "packets.push(set_spawn_position_packet(world.spawn));",
            "packets.push(player_list_packet(state));",
            "letmutrest=packets.into_iter();",
            "ifletSome(start_game)=rest.next(){\
             player.send_packet(start_game);}",
            "letidentifiers:Vec<Vec<u8>>=\
             rest.by_ref().take(2).collect();",
            "player.send_batch(identifiers);",
            "letmuttail:Vec<Vec<u8>>=rest.collect();",
            "ifletSome(player_list)=tail.pop(){\
             player.send_batch(tail);\
             player.send_packet(player_list);\
             }else{player.send_batch(tail);}",
            "player.phase=PlayerStateKind::Spawn;",
        ];
        let mut cursor = 0usize;
        for needle in needles {
            let rel = body[cursor..].find(needle)
                .unwrap_or_else(|| {
                    panic!("send_pre_spawn join contract broken: \
                            missing/out-of-order `{needle}` — \
                            if intentional, update fixture + \
                            contract + this pin together")
                });
            cursor += rel + needle.len();
        }
        // Singular slot / singular own-skin entry.
        assert_eq!(body.matches(",abilities_packet,").count(), 1,
                   "abilities_packet must occupy exactly one \
                    (the 5th) pre-spawn slot");
        assert_eq!(
            body.matches("player_list_packet(state)").count(), 1,
            "exactly one pre-spawn PlayerList (own skin, last)");
        // HeavyGate heavies never pre-spawn, no legacy
        // abilities revert, no PLAYER_SPAWN in the burst.
        for forbidden in [
            "available_commands_packet",
            "available_commands_def",
            "creative_content_packet",
            "crafting_data_packet",
            "crafting_data_empty_packet",
            "player_skin_packet",
            "update_abilities_packet(state)",
            "update_abilities_packet(&player.state)",
            "play_status_packet",
        ] {
            assert!(!body.contains(forbidden),
                    "send_pre_spawn must not contain {forbidden}: \
                     heavies are post-PLAYER_SPAWN HeavyGate \
                     steps; abilities use the live derivation");
        }

        // Post-spawn heavy steps stay post-spawn, in order:
        // commands, creative, crafting — and no PlayerList /
        // PlayerSkin step sneaks back into tick_join_packets.
        let tick = bh_server_fn_normalized(
            "fn tick_join_packets(&mut self) {",
            "\n    fn tick_sessions");
        let tick_needles = [
            "0=>available_commands_packet(\
             &commands::available_commands_def_with(\
             &names,self.plugins.command_defs())),",
            "1=>creative_content_packet(),",
            "_=>crafting_data_packet(),",
        ];
        let mut cursor = 0usize;
        for needle in tick_needles {
            let rel = tick[cursor..].find(needle)
                .unwrap_or_else(|| {
                    panic!("tick_join_packets heavy order broken: \
                            missing/out-of-order `{needle}`")
                });
            cursor += rel + needle.len();
        }
        for forbidden in [
            "player_list_packet",
            "player_skin_packet",
            "update_abilities_packet",
        ] {
            assert!(!tick.contains(forbidden),
                    "tick_join_packets must not contain \
                     {forbidden} (PlayerList is pre-spawn-last; \
                     abilities are pre-spawn slot 5)");
        }
    }

    #[test]
    fn bh_strict_decode_small_parsers() {
        // Bool bytes other than 0/1, invalid UTF-8, trailing
        // bytes and over-cap counts are all rejected.
        assert!(parse_client_cache_status(&[2]).is_err());
        assert!(parse_client_cache_status(&[1, 0]).is_err());
        assert!(parse_request_network_settings(&[0, 0, 2, 0xFE, 0])
                    .is_err());
        assert!(parse_map_info_request(&[2, 0]).is_err());
        assert!(parse_container_close(&[3, 255, 1, 9]).is_err());
        assert!(parse_interact(&[6, 42, 1, 2, 3]).is_err());
        let mut w = Writer::new();
        w.varuint(129); // over the stack-request cap
        assert!(parse_item_stack_request(&w.finish()).is_err());
        let mut w = Writer::new();
        w.string("/say hi");
        w.varuint(0); w.bytes(&[9u8; 16]); w.string("r");
        w.u8(0); // trailing
        assert!(parse_command_request(&w.finish()).is_err());
        // Invalid UTF-8 chat string.
        let mut w = Writer::new();
        w.u8(1); w.bool(false);
        w.varuint(1); w.bytes(&[0xFF]);
        w.string("hello");
        assert!(parse_text(&w.finish()).is_err());
        // Out-of-range block position does not wrap.
        let mut w = Writer::new();
        w.varuint(42); w.varint(0);
        w.varint((1i64 << 32) + 5); w.varuint(64); w.varint(0);
        w.block_pos(0, 64, 0); w.varint(1);
        assert!(parse_player_action(&w.finish()).is_err());
        // Unknown recipe-ingredient descriptor type.
        let mut w = Writer::new();
        w.u8(9); w.varint(1);
        let bytes = w.finish();
        let mut r = Reader::new(&bytes);
        assert!(read_recipe_ingredient(&mut r).is_err());
    }

    #[test]
    fn bh_interact_position_only_for_leave_and_mouse_over() {
        // gophertunnel v1.43.0 p766 Interact.Marshal: the
        // Vec3 position is written only for LeaveVehicle (3)
        // and MouseOverEntity (4); NPCOpen (5) and
        // OpenInventory (6) end after the runtime id.
        for action in [INTERACT_LEAVE_VEHICLE,
                       INTERACT_MOUSE_OVER_ENTITY] {
            let mut w = Writer::new();
            w.u8(action);
            w.varuint(42);
            w.vec3(1.5, 64.0, -2.5);
            let parsed = parse_interact(&w.finish()).unwrap();
            assert_eq!(parsed.action, action);
            assert_eq!(parsed.target_runtime_id, 42);
            assert_eq!(parsed.position, Some((1.5, 64.0, -2.5)));
            // Position-less leave/mouse-over is truncated,
            // not a valid short form.
            assert!(parse_interact(&[action, 42]).is_err());
            // Partial / non-finite position is rejected.
            let mut w = Writer::new();
            w.u8(action);
            w.varuint(42);
            w.bytes(&[0u8; 11]);
            assert!(parse_interact(&w.finish()).is_err());
            let mut w = Writer::new();
            w.u8(action);
            w.varuint(42);
            w.vec3(f32::NAN, 0.0, 0.0);
            assert!(parse_interact(&w.finish()).is_err());
        }
        for action in [INTERACT_NPC_OPEN,
                       INTERACT_OPEN_INVENTORY] {
            let parsed = parse_interact(&[action, 42]).unwrap();
            assert_eq!(parsed.action, action);
            assert_eq!(parsed.position, None);
            // A 12-byte position tail on these actions is
            // trailing garbage in 766, not a position.
            let mut w = Writer::new();
            w.u8(action);
            w.varuint(42);
            w.vec3(1.5, 64.0, -2.5);
            assert!(parse_interact(&w.finish()).is_err());
        }
        // No other action id exists in 766 (1 and 2 are
        // skipped blanks in gophertunnel's const block):
        // unknown bytes are rejected with or without a
        // position tail, never parsed as position-less.
        assert_eq!(INTERACT_LEAVE_VEHICLE, 3);
        assert_eq!(INTERACT_MOUSE_OVER_ENTITY, 4);
        assert_eq!(INTERACT_NPC_OPEN, 5);
        assert_eq!(INTERACT_OPEN_INVENTORY, 6);
        for action in [0u8, 1, 2, 7, 255] {
            assert!(parse_interact(&[action, 42]).is_err(),
                    "action {action}");
            let mut w = Writer::new();
            w.u8(action);
            w.varuint(42);
            w.vec3(1.5, 64.0, -2.5);
            assert!(parse_interact(&w.finish()).is_err(),
                    "action {action} with position");
        }
    }

    #[test]
    fn bh_text_tip_parameters_and_type_range_766() {
        // gophertunnel v1.43.0 p766 Text.Marshal: the
        // Parameters slice is written for Translation (2),
        // Popup (3), JukeboxPopup (4) AND Tip (5), between
        // Message and the XUID/platform/filtered tails.
        // Tip used to fall through to the tail reader, so
        // its parameter count was misread as a string
        // length.
        assert_eq!(TEXT_TYPE_TIP, 5);
        assert_eq!(TEXT_TYPE_MAX, 11);
        for text_type in [2u8, 3, 4, TEXT_TYPE_TIP] {
            let mut w = Writer::new();
            w.u8(text_type); w.bool(true);
            w.string("tip.key");
            w.varuint(2); w.string("Steve"); w.string("hi");
            w.string("xuid-1"); w.string(""); w.string("");
            let msg = parse_text(&w.finish()).unwrap();
            assert_eq!(msg.text_type, text_type);
            assert_eq!(msg.source, None);
            assert_eq!(msg.message, "tip.key");
            assert_eq!(msg.parameters, vec!["Steve", "hi"]);
            assert_eq!(msg.xbox_user_id, "xuid-1");
            // Over-count parameters are truncated, not a
            // tail string.
            let mut w = Writer::new();
            w.u8(text_type); w.bool(true); w.string("x");
            w.varuint(99); w.string("only");
            assert!(parse_text(&w.finish()).is_err(),
                    "type {text_type} over-count");
        }
        // Boundary types still parse in their 766 shape:
        // Raw (0, message only) and ObjectAnnouncement
        // (11, message only), each with the three tails.
        for text_type in [0u8, TEXT_TYPE_MAX] {
            let mut w = Writer::new();
            w.u8(text_type); w.bool(false); w.string("hello");
            w.string(""); w.string(""); w.string("");
            let msg = parse_text(&w.finish()).unwrap();
            assert_eq!(msg.message, "hello");
            assert!(msg.parameters.is_empty());
        }
        // No type above 11 exists in 766: rejected even
        // with an otherwise well-formed message-only body,
        // never guessed as a phantom layout.
        for text_type in [12u8, 100, 255] {
            let mut w = Writer::new();
            w.u8(text_type); w.bool(false); w.string("hello");
            w.string(""); w.string(""); w.string("");
            assert!(parse_text(&w.finish()).is_err(),
                    "text type {text_type}");
        }
    }

    #[test]
    fn bh_request_ability_value_type_and_id_range_766() {
        // gophertunnel v1.43.0 p766: AbilityValue type byte
        // is 1 (bool) or 2 (float32) only (reader.go
        // AbilityValue), and protocol/ability.go ids run
        // 0..=18 (AbilityPrivilegedBuilder) before
        // AbilityCount. Phantom types/ids are rejected,
        // never handed to the handler as a real request.
        let build = |ability: i64, value_type: u8| {
            let mut w = Writer::new();
            w.varint(ability);
            w.u8(value_type);
            w.bool(true);
            w.lef32(0.5);
            w.finish()
        };
        // Boundary ids and both value types still parse.
        for ability in [0i64, ABILITY_FLYING as i64,
                        ABILITY_PRIVILEGED_BUILDER as i64] {
            for value_type in [1u8, 2] {
                let parsed =
                    parse_request_ability(&build(ability, value_type))
                        .unwrap();
                assert_eq!(parsed.ability_id, ability);
                assert_eq!(parsed.value_type, value_type);
                assert!(parsed.bool_value);
                assert_eq!(parsed.float_value, 0.5);
            }
        }
        // No other value type exists in 766.
        for value_type in [0u8, 3, 255] {
            assert!(parse_request_ability(
                        &build(ABILITY_FLYING as i64, value_type))
                    .is_err(),
                    "value type {value_type}");
        }
        // No ability id outside 0..=18 exists in 766.
        for ability in [-1i64, 19, 100] {
            assert!(parse_request_ability(&build(ability, 1))
                    .is_err(),
                    "ability id {ability}");
        }
    }

    #[test]
    fn bh_player_action_id_range_766() {
        // gophertunnel v1.43.0 p766 protocol/player.go:
        // PlayerAction ids are the gapless iota block
        // 0 (StartBreak) ..= 37 (StartUsingItem). Exact
        // wire form: varuint64 runtime, varint32 action
        // (zigzag), two UBlockPos, varint32 face — the
        // same encoding the player_action_packet exact-byte
        // test pins (action 1 -> 2, pos (1,64,-2) ->
        // [2,64,3]).
        assert_eq!(ACTION_START_BREAK, 0);
        assert_eq!(ACTION_START_USING_ITEM, 37);
        // Boundary ids still parse, exact bytes.
        let parsed = parse_player_action(
            &[42, 0, 0, 64, 0, 0, 64, 0, 0]).unwrap();
        assert_eq!(parsed.runtime_id, 42);
        assert_eq!(parsed.action, ACTION_START_BREAK);
        assert_eq!(parsed.block_pos, (0, 64, 0));
        assert_eq!(parsed.result_pos, (0, 64, 0));
        assert_eq!(parsed.face, 0);
        // 37 zigzag-encodes to 74.
        let parsed = parse_player_action(
            &[42, 74, 0, 64, 0, 0, 64, 0, 0]).unwrap();
        assert_eq!(parsed.action, ACTION_START_USING_ITEM);
        // Dimension-change ack (14 -> 28) and respawn
        // (7 -> 14), the ids server.rs acts on, still parse.
        for (wire, action) in [(28u8, 14i64), (14, 7)] {
            let parsed = parse_player_action(
                &[42, wire, 0, 64, 0, 0, 64, 0, 0]).unwrap();
            assert_eq!(parsed.action, action);
        }
        // No id outside 0..=37 exists in 766: -1 (zigzag
        // 1), 38 (zigzag 76) and 100 (zigzag 200,1) are
        // rejected with an otherwise well-formed body,
        // never handed to the handler as a phantom action.
        for payload in [
            vec![42, 1, 0, 64, 0, 0, 64, 0, 0],
            vec![42, 76, 0, 64, 0, 0, 64, 0, 0],
            vec![42, 200, 1, 0, 64, 0, 0, 64, 0, 0],
        ] {
            assert!(parse_player_action(&payload).is_err(),
                    "payload {payload:?}");
        }
        // Trailing byte after a boundary-valid action is
        // still trailing garbage.
        assert!(parse_player_action(
            &[42, 74, 0, 64, 0, 0, 64, 0, 0, 0]).is_err());
    }

    #[test]
    fn bh_command_origin_id_range_766() {
        // gophertunnel v1.43.0 p766 protocol/command.go:
        // CommandOrigin ids are the gapless iota block
        // 0 (Player) ..= 15 (Executor); PlayerUniqueID
        // (varint64) is on the wire only for DevConsole
        // (3) and Test (4). Exact form: varuint32 origin,
        // 16-byte UUID, request-id string.
        assert_eq!(COMMAND_ORIGIN_PLAYER, 0);
        assert_eq!(COMMAND_ORIGIN_DEV_CONSOLE, 3);
        assert_eq!(COMMAND_ORIGIN_TEST, 4);
        assert_eq!(COMMAND_ORIGIN_EXECUTOR, 15);
        let build = |origin: u64, unique: Option<i64>| {
            let mut w = Writer::new();
            w.varuint(origin);
            w.bytes(&[9u8; 16]);
            w.string("req-1");
            if let Some(id) = unique {
                w.varint(id);
            }
            w.finish()
        };
        // Boundary ids still parse, exact consumption:
        // 1 (origin) + 16 (uuid) + 1+5 (request id).
        for origin in [COMMAND_ORIGIN_PLAYER,
                       COMMAND_ORIGIN_EXECUTOR] {
            let payload = build(origin, None);
            assert_eq!(payload.len(), 23);
            let (parsed, pos) =
                parse_command_origin(&payload, 0).unwrap();
            assert_eq!(parsed.origin, origin);
            assert_eq!(parsed.uuid, [9u8; 16]);
            assert_eq!(parsed.request_id, "req-1");
            assert_eq!(parsed.player_unique_id, None);
            assert_eq!(pos, payload.len());
            assert_eq!(parsed.raw, payload);
        }
        // DevConsole/Test carry the varint64 unique id;
        // without it the origin is truncated, not a
        // valid short form.
        for origin in [COMMAND_ORIGIN_DEV_CONSOLE,
                       COMMAND_ORIGIN_TEST] {
            let payload = build(origin, Some(-5));
            let (parsed, pos) =
                parse_command_origin(&payload, 0).unwrap();
            assert_eq!(parsed.player_unique_id, Some(-5));
            assert_eq!(pos, payload.len());
            assert!(parse_command_origin(
                        &build(origin, None), 0).is_err(),
                    "origin {origin} without unique id");
        }
        // No id above 15 exists in 766: 16, 100 and the
        // varuint32 maximum are rejected with an otherwise
        // well-formed body, with or without a unique-id
        // tail, never echoed back as a phantom origin.
        for origin in [16u64, 100, u32::MAX as u64] {
            for unique in [None, Some(7)] {
                assert!(parse_command_origin(
                            &build(origin, unique), 0).is_err(),
                        "origin {origin} unique {unique:?}");
            }
        }
        // The same phantom origin inside a full
        // CommandRequest (with the 766 Internal/Version
        // tail) is rejected, while Executor parses.
        let request = |origin: u64| {
            let mut w = Writer::new();
            w.string("/say hi");
            w.bytes(&build(origin, None));
            w.bool(false);
            w.varint(7);
            w.finish()
        };
        let req = parse_command_request(
            &request(COMMAND_ORIGIN_EXECUTOR)).unwrap();
        assert_eq!(req.origin.origin, COMMAND_ORIGIN_EXECUTOR);
        assert_eq!(req.version, 7);
        assert!(parse_command_request(&request(16)).is_err());
    }

    #[test]
    fn bh_small_parser_enum_ranges_766() {
        // gophertunnel v1.43.0 p766, exact bytes:
        // ContainerClose ContainerType is Inventory -1
        // (wire 255) or Container 0 ..= Crafter 36
        // (protocol/container.go); Emote Flags defines
        // only ServerSide 1 and MuteChat 2
        // (packet/emote.go); RequestPermissions level
        // is Visitor 0 ..= Custom 3
        // (packet/adventure_settings.go, pointed at by
        // packet/request_permissions.go);
        // PlayerToggleCrafterSlotRequest Slot is 0..=8
        // (packet/player_toggle_crafter_slot_request.go).
        assert_eq!(WINDOW_TYPE_INVENTORY, -1);
        assert_eq!(WINDOW_TYPE_CRAFTER, 36);
        assert_eq!(EMOTE_FLAG_SERVER_SIDE, 1);
        assert_eq!(EMOTE_FLAG_MUTE_CHAT, 2);
        assert_eq!(PERMISSION_LEVEL_CUSTOM, 3);
        // ContainerClose: window id, type, optional bool.
        for (payload, window_type, server) in [
            (vec![3u8, 255, 1], 255u8, Some(true)),
            (vec![3, 0], 0, None),
            (vec![3, 36, 0], 36, Some(false)),
        ] {
            let parsed = parse_container_close(&payload)
                .unwrap();
            assert_eq!(parsed.window_id, 3);
            assert_eq!(parsed.window_type, window_type);
            assert_eq!(parsed.server_initiated, server);
        }
        for window_type in [37u8, 100, 254] {
            assert!(parse_container_close(
                        &[3, window_type]).is_err(),
                    "window type {window_type}");
            assert!(parse_container_close(
                        &[3, window_type, 1]).is_err(),
                    "window type {window_type} with bool");
        }
        // Emote: varuint64 runtime, string id, varuint32
        // length, string xuid, string platform, u8 flags.
        let emote = |flags: Option<u8>| {
            let mut payload = vec![9u8, 4];
            payload.extend_from_slice(b"wave");
            payload.extend_from_slice(&[40, 0, 0]);
            if let Some(flags) = flags {
                payload.push(flags);
            }
            payload
        };
        for flags in [None, Some(0), Some(1), Some(2),
                      Some(3)] {
            let parsed = parse_emote(&emote(flags)).unwrap();
            assert_eq!(parsed.runtime_id, 9);
            assert_eq!(parsed.emote_id, "wave");
            assert_eq!(parsed.length_ticks, 40);
            assert_eq!(parsed.flags, flags.unwrap_or(0));
        }
        for flags in [4u8, 0x80, 255] {
            assert!(parse_emote(&emote(Some(flags))).is_err(),
                    "emote flags {flags}");
        }
        // RequestPermissions: LE i64 id, u8 level,
        // LE u16 mask. The mask is not bit-checked (no
        // flag enum is sourced for it), so 0xFFFF with a
        // valid level still parses.
        let permissions = |level: u8, mask: [u8; 2]| {
            let mut payload = vec![247u8];
            payload.extend_from_slice(&[255; 7]);
            payload.push(level);
            payload.extend_from_slice(&mask);
            payload
        };
        for level in [0u8, PERMISSION_LEVEL_CUSTOM] {
            let parsed = parse_request_permissions(
                &permissions(level, [0x34, 0x12])).unwrap();
            assert_eq!(parsed.actor_unique_id, -9);
            assert_eq!(parsed.permission_level, level);
            assert_eq!(parsed.requested_permissions, 0x1234);
        }
        assert_eq!(parse_request_permissions(
                       &permissions(2, [255, 255])).unwrap()
                   .requested_permissions, 0xFFFF);
        for level in [4u8, 100, 255] {
            assert!(parse_request_permissions(
                        &permissions(level, [0x34, 0x12]))
                    .is_err(),
                    "permission level {level}");
        }
        // ToggleCrafter: three LE i32, u8 slot, bool.
        let crafter = |slot: u8| {
            let mut payload = vec![3u8, 0, 0, 0, 64, 0, 0, 0,
                                   254, 255, 255, 255];
            payload.push(slot);
            payload.push(1);
            payload
        };
        for slot in [0u8, 8] {
            let parsed = parse_toggle_crafter_slot_request(
                &crafter(slot)).unwrap();
            assert_eq!(parsed.pos, (3, 64, -2));
            assert_eq!(parsed.slot, slot);
            assert!(parsed.disabled);
        }
        for slot in [9u8, 100, 255] {
            assert!(parse_toggle_crafter_slot_request(
                        &crafter(slot)).is_err(),
                    "crafter slot {slot}");
        }
    }

    #[test]
    fn bh_tx_and_loading_screen_enum_ranges_766() {
        // gophertunnel v1.43.0 p766, exact bytes:
        // LoadingScreenType Unknown 0 / Start 1 / End 2
        // (packet/server_bound_loading_screen.go,
        // varint32 zigzag + optional LE u32 id);
        // protocol/inventory.go UseItemAction 0..=2,
        // TriggerType 0..=2, ClientPrediction 0..=1,
        // UseItemOnEntityAction 0..=1,
        // ReleaseItemAction 0..=1.
        assert_eq!(LOADING_SCREEN_UNKNOWN, 0);
        assert_eq!(LOADING_SCREEN_END, 2);
        assert_eq!(USE_ITEM_ACTION_BREAK_BLOCK, 2);
        assert_eq!(TRIGGER_TYPE_SIMULATION_TICK, 2);
        assert_eq!(CLIENT_PREDICTION_SUCCESS, 1);
        assert_eq!(USE_ON_ENTITY_ACTION_ATTACK, 1);
        assert_eq!(RELEASE_ITEM_ACTION_CONSUME, 1);
        // Boundary kinds still parse, exact bytes.
        let ev = parse_server_bound_loading_screen(&[0, 0])
            .unwrap();
        assert_eq!(ev.kind, LOADING_SCREEN_UNKNOWN);
        assert_eq!(ev.loading_screen_id, None);
        let ev = parse_server_bound_loading_screen(&[4, 0])
            .unwrap();
        assert_eq!(ev.kind, LOADING_SCREEN_END);
        let ev = parse_server_bound_loading_screen(
            &[2, 1, 7, 0, 0, 0]).unwrap();
        assert_eq!(ev.kind, LOADING_SCREEN_START);
        assert_eq!(ev.loading_screen_id, Some(7));
        // No kind outside 0..=2 exists in 766: 3
        // (zigzag 6), -1 (zigzag 1) and 100 (zigzag
        // 200,1) are rejected with or without an id.
        for payload in [vec![6u8, 0], vec![1, 0],
                        vec![200, 1, 0],
                        vec![6, 1, 7, 0, 0, 0]] {
            assert!(parse_server_bound_loading_screen(
                        &payload).is_err(),
                    "payload {payload:?}");
        }
        // UseItem data exact form: varuint32 action,
        // varuint32 trigger, UBlockPos (8,64,9) =
        // [16,64,18], varint32 face 1 = [2], varint32
        // hotbar 0, empty item [0], two Vec3 zeros,
        // varuint32 block runtime, varuint32 prediction.
        let use_item = |action: u8, trigger: u8,
                        prediction: u8| {
            let mut payload = vec![
                action, trigger, 16, 64, 18, 2, 0, 0];
            payload.extend_from_slice(&[0u8; 24]);
            payload.extend_from_slice(&[0, prediction]);
            payload
        };
        // Boundary enums still parse (full transaction:
        // request 0, type 2, zero actions, then data).
        let mut payload = vec![0u8, 2, 0];
        payload.extend_from_slice(&use_item(2, 2, 1));
        let tx = parse_inventory_transaction(&payload)
            .unwrap();
        assert_eq!(tx.style, "766");
        match tx.data {
            Some(TransactionData::UseItem(data)) => {
                assert_eq!(data.action,
                           USE_ITEM_ACTION_BREAK_BLOCK);
                assert_eq!(data.trigger,
                           TRIGGER_TYPE_SIMULATION_TICK);
                assert_eq!(data.prediction,
                           CLIENT_PREDICTION_SUCCESS);
                assert_eq!(data.block_pos, (8, 64, 9));
                assert_eq!(data.face, 1);
            }
            other => panic!("unexpected data {:?}", other),
        }
        // Phantom action 3 (previously admitted),
        // trigger 3 and prediction 2 are rejected by
        // the 766 reader, never handed to the handler.
        for payload in [use_item(3, 0, 0), use_item(100, 0, 0),
                        use_item(0, 3, 0), use_item(0, 0, 2)] {
            let mut r = Reader::new(&payload);
            assert!(read_use_item_data(
                        &mut r, TxStyle::V766, false).is_err(),
                    "payload {payload:?}");
        }
        // UseOnEntity data: varuint64 runtime 42,
        // varuint32 action, varint32 hotbar 0, empty
        // item, two Vec3 zeros. Attack (1) parses in a
        // full type-3 transaction; 2/100 are phantom.
        let on_entity = |action: u8| {
            let mut payload = vec![42u8, action, 0, 0];
            payload.extend_from_slice(&[0u8; 24]);
            payload
        };
        let mut payload = vec![0u8, 3, 0];
        payload.extend_from_slice(&on_entity(1));
        let tx = parse_inventory_transaction(&payload)
            .unwrap();
        match tx.data {
            Some(TransactionData::UseOnEntity(data)) => {
                assert_eq!(data.runtime_id, 42);
                assert_eq!(data.action,
                           USE_ON_ENTITY_ACTION_ATTACK);
            }
            other => panic!("unexpected data {:?}", other),
        }
        for action in [2u8, 100] {
            let payload = on_entity(action);
            let mut r = Reader::new(&payload);
            assert!(read_use_on_entity_data(
                        &mut r, TxStyle::V766).is_err(),
                    "action {action}");
        }
        // Release data: varuint32 action, varint32
        // hotbar 0, empty item, Vec3 zeros. Consume
        // (1) parses in a full type-4 transaction;
        // 2/100 are phantom.
        let release = |action: u8| {
            let mut payload = vec![action, 0, 0];
            payload.extend_from_slice(&[0u8; 12]);
            payload
        };
        let mut payload = vec![0u8, 4, 0];
        payload.extend_from_slice(&release(1));
        let tx = parse_inventory_transaction(&payload)
            .unwrap();
        match tx.data {
            Some(TransactionData::Release(data)) => {
                assert_eq!(data.action,
                           RELEASE_ITEM_ACTION_CONSUME);
            }
            other => panic!("unexpected data {:?}", other),
        }
        for action in [2u8, 100] {
            let payload = release(action);
            let mut r = Reader::new(&payload);
            assert!(read_release_data(
                        &mut r, TxStyle::V766).is_err(),
                    "action {action}");
        }
    }

    #[test]
    fn bh_strict_decode_bounds_no_panic() {
        // 6-byte (64-bit) encodings of 32-bit fields are
        // malformed in 766: string/byte-string length prefixes,
        // block-pos components, element counts and the
        // loading-screen kind must all reject them, while the
        // canonical forms still parse.
        let six_byte_one: [u8; 6] =
            [0x81, 0x80, 0x80, 0x80, 0x80, 0x00];
        let mut payload = six_byte_one.to_vec();
        payload.push(b'a');
        let mut r = Reader::new(&payload);
        assert!(rd_string(&mut r).is_err());
        let mut r = Reader::new(&payload);
        assert!(rd_byte_string(&mut r).is_err());
        let mut r = Reader::new(&[1, b'a']);
        assert_eq!(rd_string(&mut r).unwrap(), "a");
        // Block pos: 6-byte x rejected; negative y (u32 bit
        // pattern) still round-trips.
        let mut payload =
            vec![0x80, 0x80, 0x80, 0x80, 0x80, 0x00, 64, 0];
        let mut r = Reader::new(&payload);
        assert!(rd_block_pos(&mut r).is_err());
        payload.clear();
        let mut w = Writer::new();
        w.block_pos(1, -64, 2);
        let bytes = w.finish();
        let mut r = Reader::new(&bytes);
        assert_eq!(rd_block_pos(&mut r).unwrap(), (1, -64, 2));
        // Element count with a 6-byte prefix.
        assert!(parse_item_stack_request(&six_byte_one).is_err());
        // Loading-screen kind is varint32 (zigzag 1 == 2).
        let mut payload =
            vec![0x82, 0x80, 0x80, 0x80, 0x80, 0x00, 0];
        assert!(parse_server_bound_loading_screen(&payload)
                    .is_err());
        payload = vec![2, 0];
        assert_eq!(parse_server_bound_loading_screen(&payload)
                       .unwrap().kind, 1);
        // Cursor past the buffer end is not exact consumption.
        let mut r = Reader::new(&[1, 2]);
        r.pos = 5;
        assert!(rd_finish(&r, "test").is_err());
        // Multibyte identity claim: 32 bytes, must not panic
        // slicing inside the char.
        let claim = format!("\u{e9}{}", "a".repeat(30));
        assert_eq!(claim.len(), 32);
        assert_eq!(parse_uuid_str(&claim), None);
        assert!(parse_uuid_str(
            "12345678-1234-5678-1234-567812345678").is_some());
        assert!(parse_uuid_str(&"ab".repeat(16)).is_some());
        assert_eq!(parse_uuid_str(&"ab".repeat(17)), None);
        // Deeply nested login JSON errors instead of overflowing
        // the stack; trailing garbage is rejected.
        let deep = format!("{}{}", "[".repeat(500), "]".repeat(500));
        assert!(parse_json(&deep).is_none());
        assert!(parse_json("[[[[1]]]]").is_some());
        assert!(parse_json("{} garbage").is_none());
        assert!(parse_json("{}  ").is_some());
        // Hostile login sub-lengths near u32::MAX fall back,
        // never overflow/panic.
        let mut w = Writer::new();
        w.be32(766);
        w.bytes32(&[0xFF, 0xFF, 0xFF, 0xFF]);
        let info = parse_login(&w.finish());
        assert_eq!(info.username, "Player");
        assert_eq!(info.protocol, 766);
        let mut blob = Vec::new();
        blob.extend_from_slice(&2u32.to_le_bytes());
        blob.extend_from_slice(b"{}");
        blob.extend_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
        let mut w = Writer::new();
        w.be32(766);
        w.bytes32(&blob);
        assert_eq!(parse_login(&w.finish()).username, "Player");
        // Out-of-range flag bit is never set, not a shift panic.
        assert!(!auth_flag(u64::MAX, 64));
        assert!(auth_flag(u64::MAX, 63));
        // Over-cap skin claim is not decoded for the log line.
        let mut skin = SkinClaims::default();
        skin.skin_data_b64 = "A".repeat(200_000);
        let summary = skin_summary(&skin);
        assert!(summary.contains("usable=false"), "{summary}");
        assert!(summary.contains("data=0B"), "{summary}");
    }

    #[test]
    fn bh_varint_width_classification_766() {
        // Per-field widths sourced from gophertunnel v1.43.0
        // (protocol 766): a 6-byte encoding of a 32-bit field
        // is malformed and rejected; a genuine 64-bit field
        // still accepts it. Canonical forms parse as before.
        let six_one: [u8; 6] = [0x81, 0x80, 0x80, 0x80, 0x80, 0x00];
        let six_zigzag_one: [u8; 6] =
            [0x82, 0x80, 0x80, 0x80, 0x80, 0x00];
        // Narrowed: chunk radius / hotbar slot / ability /
        // command origin / player-action action.
        assert!(parse_request_chunk_radius(&six_zigzag_one).is_err());
        assert_eq!(parse_request_chunk_radius(&[2]).unwrap(), 1);
        assert!(parse_player_hotbar(&six_one).is_err());
        assert_eq!(parse_player_hotbar(&[4]).unwrap().selected_slot, 4);
        let mut payload = six_zigzag_one.to_vec();
        payload.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        assert!(parse_request_ability(&payload).is_err());
        let mut w = Writer::new();
        w.string("/say hi");
        w.bytes(&six_one); w.bytes(&[9u8; 16]); w.string("r");
        assert!(parse_command_request(&w.finish()).is_err());
        let mut w = Writer::new();
        w.varuint(42); w.bytes(&six_zigzag_one);
        w.block_pos(0, 64, 0); w.block_pos(0, 64, 0); w.varint(1);
        assert!(parse_player_action(&w.finish()).is_err());
        // Narrowed: inventory-transaction request id and
        // transaction type; canonical normal transaction ok.
        let mut payload = six_zigzag_one.to_vec();
        payload.extend_from_slice(&[0, 0]);
        assert!(parse_inventory_transaction(&payload).is_err());
        let mut payload = vec![0u8];
        payload.extend_from_slice(&six_one);
        payload.push(0);
        assert!(parse_inventory_transaction(&payload).is_err());
        assert!(parse_inventory_transaction(&[0, 0, 0]).is_ok());
        // Narrowed: stack-request id (count, then request).
        let mut payload = vec![1u8];
        payload.extend_from_slice(&six_zigzag_one);
        payload.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        assert!(parse_item_stack_request(&payload).is_err());
        // Narrowed: emote length (runtime id stays 64-bit).
        let mut w = Writer::new();
        w.varuint(7); w.string("e"); w.bytes(&six_one);
        w.string("x"); w.string("p");
        assert!(parse_emote(&w.finish()).is_err());
        // Kept 64-bit: map id and interact target accept the
        // 6-byte form and decode the same value.
        assert_eq!(parse_map_info_request(&six_zigzag_one).unwrap(), 1);
        let mut payload = vec![6u8];
        payload.extend_from_slice(&six_one);
        assert_eq!(parse_interact(&payload).unwrap()
                       .target_runtime_id, 1);
        // Auth-input flags are a 65-bit bitset: bit 64
        // (SneakCurrentRaw) is accepted and dropped, bits
        // 0..=63 exact; a 10th byte past 0x03 or an 11th
        // byte overflows. InputMode is Varuint32.
        let auth = |flags: &[u8], mode: &[u8]| -> Vec<u8> {
            let mut w = Writer::new();
            for _ in 0..8 { w.lef32(0.0); }
            w.bytes(flags); w.bytes(mode);
            w.varuint(0); w.varuint(0);
            w.lef32(0.0); w.lef32(0.0);
            w.varuint(9);
            for _ in 0..3 { w.lef32(0.0); }
            w.finish()
        };
        let mut bit64 = vec![0x81u8];
        bit64.extend_from_slice(&[0x80; 8]);
        bit64.push(0x02);
        let parsed = parse_player_auth_input(&auth(&bit64, &[1]))
            .unwrap();
        assert_eq!(parsed.flags, 1);
        assert_eq!(parsed.tick, 9);
        let mut overflow = vec![0x80u8; 9];
        overflow.push(0x04);
        assert!(parse_player_auth_input(&auth(&overflow, &[1]))
                    .is_err());
        let mut eleven = vec![0x80u8; 10];
        eleven.push(0x00);
        assert!(parse_player_auth_input(&auth(&eleven, &[1]))
                    .is_err());
        assert!(parse_player_auth_input(&auth(&[0], &six_one))
                    .is_err());
        assert!(parse_player_auth_input(&auth(&[0], &[1])).is_ok());
    }

    #[test]
    fn bh_trailing_fields_766() {
        // Real 766 tails the old parsers rejected as
        // trailing bytes (gophertunnel v1.43.0): each full
        // form parses exact, the short form stays tolerated,
        // partial/overlong/trailing forms still error, and
        // the i64 wrappers keep their signatures.
        let six_zigzag_one: [u8; 6] =
            [0x82, 0x80, 0x80, 0x80, 0x80, 0x00];
        // RequestChunkRadius: ChunkRadius + MaxChunkRadius.
        let mut w = Writer::new();
        w.varint(6); w.varint(12);
        let payload = w.finish();
        assert_eq!(parse_request_chunk_radius_full(&payload).unwrap(),
            RequestChunkRadius {
                chunk_radius: 6, max_chunk_radius: Some(12) });
        assert_eq!(parse_request_chunk_radius(&payload).unwrap(), 6);
        assert_eq!(parse_request_chunk_radius_full(&[2]).unwrap(),
            RequestChunkRadius {
                chunk_radius: 1, max_chunk_radius: None });
        let mut payload = vec![2u8];
        payload.extend_from_slice(&six_zigzag_one);
        assert!(parse_request_chunk_radius(&payload).is_err());
        assert!(parse_request_chunk_radius(&[2, 4, 0]).is_err());
        // CommandRequest: Internal + Version after origin;
        // origin.raw must not swallow the tail.
        let mut w = Writer::new();
        w.string("/say hi");
        w.varuint(0); w.bytes(&[9u8; 16]); w.string("req-1");
        let origin_len = w.finish().len() - (1 + "/say hi".len());
        let mut w = Writer::new();
        w.string("/say hi");
        w.varuint(0); w.bytes(&[9u8; 16]); w.string("req-1");
        w.bool(false); w.varint(7);
        let req = parse_command_request(&w.finish()).unwrap();
        assert_eq!(req.command, "/say hi");
        assert!(!req.internal);
        assert_eq!(req.version, 7);
        assert_eq!(req.origin.raw.len(), origin_len);
        let mut w = Writer::new();
        w.string("/say hi");
        w.varuint(0); w.bytes(&[9u8; 16]); w.string("req-1");
        w.bool(true);
        assert!(parse_command_request(&w.finish()).is_err());
        let mut w = Writer::new();
        w.string("/say hi");
        w.varuint(0); w.bytes(&[9u8; 16]); w.string("req-1");
        w.bool(false); w.bytes(&six_zigzag_one);
        assert!(parse_command_request(&w.finish()).is_err());
        // Text type 2: Parameters between Message and tails.
        let mut w = Writer::new();
        w.u8(2); w.bool(true); w.string("chat.type.text");
        w.varuint(2); w.string("Steve"); w.string("hi");
        w.string(""); w.string(""); w.string("");
        let msg = parse_text(&w.finish()).unwrap();
        assert_eq!(msg.message, "chat.type.text");
        assert_eq!(msg.parameters, vec!["Steve", "hi"]);
        assert_eq!(msg.xbox_user_id, "");
        let mut w = Writer::new();
        w.u8(2); w.bool(true); w.string("x");
        w.varuint(99); w.string("only");
        assert!(parse_text(&w.finish()).is_err());
        let chat = text_packet("hello", Some("Steve"));
        assert!(parse_text(&chat[1..]).unwrap()
                    .parameters.is_empty());
        // MapInfoRequest: u32-LE-count ClientPixels.
        let mut w = Writer::new();
        w.varint(5); w.le32(1);
        w.le32(0xAABB_CCDD); w.le16(9);
        let payload = w.finish();
        let full = parse_map_info_request_full(&payload).unwrap();
        assert_eq!(full.map_id, 5);
        assert_eq!(full.client_pixels, vec![MapPixelRequest {
            colour_rgba: 0xAABB_CCDD, index: 9 }]);
        assert_eq!(parse_map_info_request(&payload).unwrap(), 5);
        let mut w = Writer::new();
        w.varint(5); w.le32(2);
        w.le32(0xAABB_CCDD); w.le16(9);
        assert!(parse_map_info_request(&w.finish()).is_err());
        let mut payload = payload.clone();
        payload.push(0);
        assert!(parse_map_info_request(&payload).is_err());
        assert!(parse_map_info_request_full(&[10]).unwrap()
                    .client_pixels.is_empty());
    }

    #[test]
    fn spawn_particle_effect_carries_dimension_byte() {
        // Written, not run (no-cargo lane). 0x76's
        // first field is the dimension byte; the
        // builder used to hard-code 0, so nether/end
        // particles formed as overworld packets even
        // where server.rs filtered the audience by
        // the real dim.
        let pos = (0.5, 64.0, -1.5);
        let overworld = spawn_particle_effect_packet(
            "minecraft:basic_flame_particle", pos);
        assert_eq!(overworld[0] as u64,
                   PK_SPAWN_PARTICLE_EFFECT);
        // Legacy form stays byte-identical to dim 0.
        assert_eq!(overworld,
            spawn_particle_effect_packet_in_dim(
                "minecraft:basic_flame_particle", pos, 0));
        assert_eq!(overworld[1], 0);
        for dim in 1..=2 {
            let p = spawn_particle_effect_packet_in_dim(
                "minecraft:basic_flame_particle", pos, dim);
            assert_eq!(p[0], overworld[0]);
            assert_eq!(p[1], dim as u8);
            // Only the dimension byte differs; actor
            // id, position, name and tail unchanged.
            assert_eq!(&p[2..], &overworld[2..]);
        }
        // No such dimension: form nothing, never a
        // clamped/wrong byte (animations parity).
        for dim in [-1, 3] {
            assert!(spawn_particle_effect_packet_in_dim(
                "minecraft:basic_flame_particle", pos, dim)
                .is_empty());
        }
    }

    #[test]
    fn bh_boss_event_adventure_settings_766() {
        // gophertunnel v1.43.0 (protocol 766) exact bytes.
        // UpdateAdventureSettings 0xBC: NoPvM, NoMvP,
        // ImmutableWorld, ShowNameTags, AutoJump.
        assert_eq!(
            update_adventure_settings_packet(
                &AdventureSettings::default()),
            vec![0xBC, 0x01, 0, 0, 0, 1, 1]);
        let only = |f: fn(&mut AdventureSettings)| {
            let mut s = AdventureSettings {
                no_pvm: false, no_mvp: false,
                immutable_world: false,
                show_name_tags: false, auto_jump: false,
            };
            f(&mut s);
            update_adventure_settings_packet(&s)
        };
        assert_eq!(only(|s| s.no_pvm = true),
                   vec![0xBC, 0x01, 1, 0, 0, 0, 0]);
        assert_eq!(only(|s| s.no_mvp = true),
                   vec![0xBC, 0x01, 0, 1, 0, 0, 0]);
        // The slot the old no_mvp field landed in.
        assert_eq!(only(|s| s.immutable_world = true),
                   vec![0xBC, 0x01, 0, 0, 1, 0, 0]);
        // BossEvent 0x4A: varint64 boss (7 -> 14), varuint
        // event, per-event payload only, no trailing bytes.
        let boss = |event: u8| boss_event_packet(
            7, event, "Boss", 0.5, 5, 1, 42);
        assert_eq!(boss(BOSS_EVENT_SHOW), vec![
            0x4A, 14, 0, 4, b'B', b'o', b's', b's',
            0x00, 0x00, 0x00, 0x3F, // 0.5f32 LE
            0, 0, 5, 1]);
        // Register/unregister/request: player id 42 -> 84.
        for event in [BOSS_EVENT_REGISTER_PLAYER,
                      BOSS_EVENT_UNREGISTER_PLAYER,
                      BOSS_EVENT_REQUEST] {
            assert_eq!(boss(event), vec![0x4A, 14, event, 84]);
        }
        assert_eq!(boss(BOSS_EVENT_HIDE),
                   vec![0x4A, 14, 2]);
        assert_eq!(boss(BOSS_EVENT_HEALTH_PERCENTAGE), vec![
            0x4A, 14, 4, 0x00, 0x00, 0x00, 0x3F]);
        assert_eq!(boss(BOSS_EVENT_TITLE), vec![
            0x4A, 14, 5, 4, b'B', b'o', b's', b's']);
        assert_eq!(boss(BOSS_EVENT_APPEARANCE),
                   vec![0x4A, 14, 6, 0, 0, 5, 1]);
        assert_eq!(boss(BOSS_EVENT_TEXTURE),
                   vec![0x4A, 14, 7, 5, 1]);
        // SetLastHurtBy 0x60 carries an entity TYPE (10 -> 20
        // zigzag), ClientStartItemCooldown 0xB0 a category.
        assert_eq!(set_last_hurt_by_packet(10),
                   vec![0x60, 20]);
        assert_eq!(
            player_start_item_cooldown_packet(
                "ender_pearl", 20),
            [vec![0xB0, 0x01, 11],
             b"ender_pearl".to_vec(), vec![40]].concat());
    }

    #[test]
    fn bh_scoreboard_misc_builders_766() {
        // gophertunnel v1.43.0 (protocol 766) exact bytes
        // for the scoreboard + small-builder batch. IDs
        // verified against packet/id.go iota order.
        // SetDisplayObjective 0x6B: 4 strings, varint32 sort.
        assert_eq!(
            set_display_objective_packet(
                "sidebar", "obj", "Title", "dummy", 1),
            [vec![0x6B, 7], b"sidebar".to_vec(),
             vec![3], b"obj".to_vec(),
             vec![5], b"Title".to_vec(),
             vec![5], b"dummy".to_vec(),
             vec![2]].concat());
        // RemoveObjective 0x6A: one string.
        assert_eq!(remove_objective_packet("obj"),
                   [vec![0x6A, 3], b"obj".to_vec()].concat());
        // SetScore 0x6C modify: u8 action 0, varuint count,
        // per entry varint64 id, objective, LE i32 score,
        // u8 identity type, then name (type 3) or varint64
        // entity id (types 1/2).
        let entries = vec![
            ScoreEntry {
                scoreboard_id: 7, objective: "obj".into(),
                score: 42, entry_type: 3,
                value: ScoreValue::Name("Steve".into()),
            },
            ScoreEntry {
                scoreboard_id: 8, objective: "obj".into(),
                score: -1, entry_type: 1,
                value: ScoreValue::Id(9),
            },
        ];
        assert_eq!(set_score_packet(&entries, false), vec![
            0x6C, 0, 2,
            14, 3, b'o', b'b', b'j', 42, 0, 0, 0,
            3, 5, b'S', b't', b'e', b'v', b'e',
            16, 3, b'o', b'b', b'j',
            0xFF, 0xFF, 0xFF, 0xFF, 1, 18]);
        // Remove form carries no identity tail.
        assert_eq!(set_score_packet(&entries[..1], true), vec![
            0x6C, 1, 1, 14, 3, b'o', b'b', b'j', 42, 0, 0, 0]);
        // Mismatched/phantom identity types normalise to
        // the tail actually written (Name -> 3, Id -> 1
        // unless the player/entity distinction 1/2 was
        // given), never a type byte describing a
        // different tail shape than the bytes after it.
        let one = |entry_type: u8, value: ScoreValue| {
            set_score_packet(&[ScoreEntry {
                scoreboard_id: 7, objective: "obj".into(),
                score: 42, entry_type, value,
            }], false)
        };
        for phantom in [0u8, 1, 2, 255] {
            assert_eq!(
                one(phantom,
                    ScoreValue::Name("Steve".into())),
                vec![0x6C, 0, 1,
                     14, 3, b'o', b'b', b'j', 42, 0, 0, 0,
                     3, 5, b'S', b't', b'e', b'v', b'e'],
                "name entry_type {phantom}");
        }
        for phantom in [0u8, 3, 4, 255] {
            assert_eq!(
                one(phantom, ScoreValue::Id(9)),
                vec![0x6C, 0, 1,
                     14, 3, b'o', b'b', b'j', 42, 0, 0, 0,
                     1, 18],
                "id entry_type {phantom}");
        }
        assert_eq!(
            one(2, ScoreValue::Id(9)),
            vec![0x6C, 0, 1,
                 14, 3, b'o', b'b', b'j', 42, 0, 0, 0,
                 2, 18]);
        // SetActorLink 0x29: varint64 ridden (vehicle 7),
        // varint64 rider (9), u8 type, bool immediate,
        // bool rider-initiated, LE f32 angular velocity.
        assert_eq!(set_actor_link_packet(9, 7, 1),
                   vec![0x29, 14, 18, 1, 1, 0, 0, 0, 0, 0]);
        // HurtArmor 0x26 / commands / default game type.
        assert_eq!(hurt_armor_packet(2, 5, 0b1111),
                   vec![0x26, 4, 10, 30]);
        assert_eq!(set_commands_enabled_packet(true),
                   vec![0x3B, 1]);
        assert_eq!(set_commands_enabled_packet(false),
                   vec![0x3B, 0]);
        assert_eq!(set_default_game_type_packet(1),
                   vec![0x69, 2]);
        // SpawnExperienceOrb 0x42: vec3 + varint32 amount.
        assert_eq!(
            spawn_experience_orb_packet((1.0, 64.0, 2.0), 7),
            vec![0x42,
                 0x00, 0x00, 0x80, 0x3F,
                 0x00, 0x00, 0x80, 0x42,
                 0x00, 0x00, 0x00, 0x40, 14]);
        // LevelSoundEvent 0x7B: varuint32 sound, vec3,
        // varint32 extra, entity-type string, 2 bools.
        assert_eq!(
            level_sound_event_packet(
                42, (0.0, 64.0, 0.0), -1,
                "minecraft:pig", true, false),
            [vec![0x7B, 42,
                  0, 0, 0, 0,
                  0x00, 0x00, 0x80, 0x42,
                  0, 0, 0, 0, 1, 13],
             b"minecraft:pig".to_vec(), vec![1, 0]].concat());
        // PlayerArmorDamage 0x95: u8 bitset + varint32 per
        // set bit (helmet/leggings here); empty = bitset 0.
        assert_eq!(
            player_armor_damage_packet(
                [Some(1), None, Some(3), None]),
            vec![0x95, 0x01, 0b0101, 2, 6]);
        assert_eq!(
            player_armor_damage_packet([None, None, None, None]),
            vec![0x95, 0x01, 0]);
        assert_eq!(
            player_armor_damage_packet(
                [Some(1), Some(2), Some(3), Some(4)]),
            vec![0x95, 0x01, 0b1111, 2, 4, 6, 8]);
        // AnvilDamage 0x8D: u8 damage, then UBlockPos.
        assert_eq!(anvil_damage_packet((1, 64, -2), 1),
                   vec![0x8D, 0x01, 1, 2, 64, 3]);
        // ToastRequest 0xBA / DeathInfo 0xBD.
        assert_eq!(toast_request_packet("t", "m"),
                   vec![0xBA, 0x01, 1, b't', 1, b'm']);
        assert_eq!(
            death_info_packet("fall", &["died".into()]),
            [vec![0xBD, 0x01, 4], b"fall".to_vec(),
             vec![1, 4], b"died".to_vec()].concat());
        // Emote 0x8A: varuint64 runtime, id string,
        // varuint32 length, xuid, platform, u8 flags.
        assert_eq!(emote_packet(9, "wave", 40, 1),
                   [vec![0x8A, 0x01, 9, 4], b"wave".to_vec(),
                    vec![40, 0, 0, 1]].concat());
        // NetworkStackLatency 0x73: LE i64 + bool.
        assert_eq!(network_stack_latency_packet(123, true),
                   vec![0x73, 123, 0, 0, 0, 0, 0, 0, 0, 1]);
        // ShowCredits 0x4B: varuint64 runtime, varint32.
        assert_eq!(show_credits_packet(9, 1),
                   vec![0x4B, 9, 2]);
    }
    #[test]
    fn bh_next_builders_766() {
        // gophertunnel v1.43.0 (protocol 766) exact bytes for
        // the builder batch after the scoreboard/misc audit:
        // login/spawn small packets, text/time/world state,
        // container/mob/movement small packets, effects/
        // title/sound/particle, AvailableCommands message
        // type and CommandOutput success flags. Written, not
        // run (no-cargo lane); not phone-proven.
        // PlayStatus 0x02: BE i32. Disconnect 0x05: varint32
        // reason, hide-screen bool, message + filtered.
        assert_eq!(play_status_packet(3), vec![0x02, 0, 0, 0, 3]);
        assert_eq!(disconnect_packet("bye"),
                   vec![0x05, 0, 0, 3, b'b', b'y', b'e', 0]);
        // ResourcePacksInfo 0x06: 3 bools, nil UUID, version
        // string, LE u16 pack count.
        assert_eq!(resource_packs_info_packet(),
                   [vec![0x06, 0, 0, 0], vec![0u8; 16],
                    vec![0, 0, 0]].concat());
        // ResourcePackStack 0x07: bool, behaviour/texture
        // counts, base version, experiments (LE u32 count +
        // previously-toggled bool), include-editor bool.
        let version = config::MINECRAFT_VERSION;
        assert_eq!(resource_pack_stack_packet(),
                   [vec![0x07, 0, 0, 0, version.len() as u8],
                    version.as_bytes().to_vec(),
                    vec![0, 0, 0, 0, 0, 0]].concat());
        // NetworkSettings 0x8F: LE u16 threshold/algorithm,
        // throttle bool, u8 threshold, LE f32 scalar.
        assert_eq!(network_settings_packet(),
                   vec![0x8F, 0x01, 1, 0, 0, 0, 0, 0,
                        0, 0, 0, 0]);
        // CraftingData empty 0x34: 4 slice counts + clear.
        assert_eq!(crafting_data_empty_packet(),
                   vec![0x34, 0, 0, 0, 0, 1]);
        // Text 0x09 system (6) / chat (1 + source), then
        // XUID/platform/filtered strings.
        assert_eq!(text_packet("hi", None),
                   vec![0x09, 6, 0, 2, b'h', b'i', 0, 0, 0]);
        assert_eq!(text_packet("hi", Some("Steve")),
                   [vec![0x09, 1, 0, 5], b"Steve".to_vec(),
                    vec![2, b'h', b'i', 0, 0, 0]].concat());
        // SetTime 0x0A varint32 (6000 -> zigzag 12000);
        // out-of-range clamps to i32::MAX, never 6+ bytes.
        assert_eq!(set_time_packet(6000), vec![0x0A, 0xE0, 0x5D]);
        assert_eq!(set_time_packet(i64::MAX),
                   vec![0x0A, 0xFE, 0xFF, 0xFF, 0xFF, 0x0F]);
        // SetDifficulty 0x3C varuint32 (truncates to width).
        assert_eq!(set_difficulty_packet(2), vec![0x3C, 2]);
        assert_eq!(set_difficulty_packet(u64::MAX),
                   vec![0x3C, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F]);
        // GameRulesChanged 0x48: sorted, name, modifiable
        // bool, type varuint32, bool / varuint32 value. A
        // negative int rule truncates to the u32 field
        // instead of a 10-byte varuint.
        let rules = vec![
            ("b".to_string(), GameRuleValue::Bool(true)),
            ("a".to_string(), GameRuleValue::Int(-1)),
        ];
        assert_eq!(game_rules_changed_packet(&rules), vec![
            0x48, 2,
            1, b'a', 1, 2, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F,
            1, b'b', 1, 1, 1]);
        // Game type / chunk radius / spawn position.
        assert_eq!(set_player_game_type_packet(1), vec![0x3E, 2]);
        assert_eq!(update_player_game_type_raw(1, 42),
                   vec![0x97, 0x01, 2, 84, 0]);
        assert_eq!(chunk_radius_updated_packet(6), vec![0x46, 12]);
        assert_eq!(set_spawn_position_packet((1.5, 64.0, -1.5)),
                   vec![0x2B, 2, 2, 64, 3, 0, 2, 64, 3]);
        // NetworkChunkPublisherUpdate 0x79: signed BlockPos
        // (3 varint32), varuint32 radius blocks, LE u32
        // saved-chunk count. Negative radius clamps to 0.
        assert_eq!(
            network_chunk_publisher_update_packet(
                (1.0, 64.0, -2.0), 4),
            vec![0x79, 2, 0x80, 0x01, 3, 64, 0, 0, 0, 0]);
        assert_eq!(
            network_chunk_publisher_update_packet(
                (1.0, 64.0, -2.0), -1)[5], 0);
        // LevelEvent 0x19 / UpdateBlock 0x15 / SetHealth 0x2A.
        assert_eq!(level_event_packet(2001, (0.0, 64.0, 0.0), 5),
                   vec![0x19, 0xA2, 0x1F,
                        0, 0, 0, 0, 0x00, 0x00, 0x80, 0x42,
                        0, 0, 0, 0, 10]);
        assert_eq!(update_block_packet(1, 64, -2, 100),
                   vec![0x15, 2, 64, 3, 100, 3, 0]);
        assert_eq!(set_health_packet(20.0), vec![0x2A, 40]);
        // Respawn 0x2D / ChangeDimension 0x3D (optional LE
        // u32 loading-screen id) / Transfer 0x55.
        assert_eq!(respawn_raw((0.0, 64.0, 0.0), 2, 42),
                   vec![0x2D, 0, 0, 0, 0,
                        0x00, 0x00, 0x80, 0x42,
                        0, 0, 0, 0, 2, 42]);
        assert_eq!(
            change_dimension_packet(
                1, (0.0, 64.0, 0.0), true, Some(7)),
            vec![0x3D, 2, 0, 0, 0, 0,
                 0x00, 0x00, 0x80, 0x42, 0, 0, 0, 0,
                 1, 1, 7, 0, 0, 0]);
        assert_eq!(
            change_dimension_packet(
                1, (0.0, 64.0, 0.0), true, None)
                .last().copied(), Some(0));
        assert_eq!(transfer_packet("example.com", 19132),
                   [vec![0x55, 11], b"example.com".to_vec(),
                    vec![0xBC, 0x4A, 0]].concat());
        // UpdateSoftEnum 0x72: name, options, action u8.
        assert_eq!(
            update_soft_enum_packet(
                "x", &["a".to_string(), "b".to_string()]),
            vec![0x72, 1, b'x', 2, 1, b'a', 1, b'b', 2]);
        // Container small packets + empty inventory forms
        // (FullContainerName byte + optional-dynamic bool,
        // empty ItemInstance = lone varint 0).
        assert_eq!(container_open_block_packet(7, 0, (1, 64, -2)),
                   vec![0x2E, 7, 0, 2, 64, 3, 1]);
        assert_eq!(container_close_packet(7, 0, true),
                   vec![0x2F, 7, 0, 1]);
        assert_eq!(player_hotbar_raw(4), vec![0x30, 4, 0, 1]);
        assert_eq!(inventory_content_packet(0, &[], 12),
                   vec![0x31, 0, 0, 12, 0, 0]);
        assert_eq!(inventory_slot_packet(0, 4, None, 29),
                   vec![0x32, 0, 4, 29, 0, 0, 0]);
        assert_eq!(block_event_packet((1, 64, -2), 1, 1),
                   vec![0x1A, 2, 64, 3, 2, 2]);
        assert_eq!(container_set_data_packet(7, 0, 10),
                   vec![0x33, 7, 0, 20]);
        assert_eq!(completed_using_item_packet(5, 1),
                   vec![0x8E, 0x01, 5, 0, 1, 0, 0, 0]);
        // Mob equipment/armour with empty items, movement
        // absolute (rotation bytes), remove/actor-event/
        // player-action/take-item.
        assert_eq!(mob_equipment_raw(42, None, 1, 1, 0),
                   vec![0x1F, 42, 0, 1, 1, 0]);
        assert_eq!(
            mob_armor_equipment_packet(
                42, &[None, None, None, None]),
            vec![0x20, 42, 0, 0, 0, 0, 0]);
        assert_eq!(
            move_actor_absolute_raw(
                42, (0.0, 64.0, 0.0), true, 0.0, 90.0, 0.0),
            vec![0x12, 42, 1, 0, 0, 0, 0,
                 0x00, 0x00, 0x80, 0x42, 0, 0, 0, 0,
                 0, 64, 0]);
        assert_eq!(remove_actor_packet(42), vec![0x0E, 84]);
        assert_eq!(actor_event_packet(42, 3, -1),
                   vec![0x1B, 42, 3, 1]);
        assert_eq!(player_action_packet(42, 1, (1, 64, -2), 0),
                   vec![0x24, 42, 2, 2, 64, 3, 2, 64, 3, 0]);
        assert_eq!(take_item_actor_packet(9, 42),
                   vec![0x11, 9, 42]);
        // CommandOutput 0x4F: origin bytes verbatim, type,
        // varuint32 success count, per-message SUCCESS bool
        // (the old always-false form rendered successes as
        // failures), message, parameter count.
        assert_eq!(
            command_output_packet(
                &[0],
                &[(true, "ok".into()), (false, "bad".into())],
                1),
            [vec![0x4F, 0, 3, 1, 2, 1, 2], b"ok".to_vec(),
             vec![0, 0, 3], b"bad".to_vec(), vec![0]].concat());
        // AvailableCommands 0x4C message argument type is
        // 67 (CommandArgTypeMessage), not 68.
        assert_eq!(ARG_MESSAGE, 67);
        let def = AvailableCommandsDef {
            enums: vec![],
            soft_enums: vec![],
            commands: vec![CommandDef {
                name: "say".into(),
                description: String::new(),
                permission: 0,
                aliases: vec![],
                overloads: vec![vec![CommandParam::new(
                    "msg",
                    CommandParamKind::Type(ARG_MESSAGE),
                    false)]],
            }],
        };
        assert_eq!(available_commands_packet(&def),
                   [vec![0x4C, 0, 0, 0, 0, 0, 1, 3],
                    b"say".to_vec(),
                    vec![0, 0, 0, 0,
                         0xFF, 0xFF, 0xFF, 0xFF, 0, 1, 0, 1, 3],
                    b"msg".to_vec(),
                    vec![0x43, 0x00, 0x10, 0x00, 0, 0, 0, 0]]
                   .concat());
        // Suffixed (xp L-suffix writer): suffix table is
        // the third table (enum values, chained values,
        // suffixes — gophertunnel p766 order), interned
        // first-use ("L"=0, "M"=1, repeat "L" reuses 0).
        // (A duplicate XP def never reaches here: the
        // network merge drops it before encoding.)
        // Type word = ARG_SUFFIXED | index
        // with NO ARG_VALID and no int type id (PocketMine
        // ARG_FLAG_POSTFIX; VALID on all types except
        // postfix), so amount/L is 0x01000000 on the wire,
        // not 0x01100001.
        assert_eq!(ARG_SUFFIXED, 0x1000000);
        let def = AvailableCommandsDef {
            enums: vec![],
            soft_enums: vec![],
            commands: vec![
                CommandDef {
                    name: "xp".into(),
                    description: String::new(),
                    permission: 0,
                    aliases: vec![],
                    overloads: vec![
                        vec![
                            CommandParam::new(
                                "amount",
                                CommandParamKind::Suffixed("L".into()),
                                false),
                            CommandParam::new(
                                "player",
                                CommandParamKind::Type(ARG_TARGET),
                                true),
                        ],
                        vec![
                            CommandParam::new(
                                "amount",
                                CommandParamKind::Suffixed("M".into()),
                                false),
                            CommandParam::new(
                                "again",
                                CommandParamKind::Suffixed("L".into()),
                                true),
                        ],
                    ],
                },
            ],
        };
        assert_eq!(available_commands_packet(&def),
                   [vec![0x4C, 0, 0, 2, 1, b'L', 1, b'M',
                         0, 0, 1, 2],
                    b"xp".to_vec(),
                    vec![0, 0, 0, 0,
                         0xFF, 0xFF, 0xFF, 0xFF, 0, 2,
                         0, 2, 6],
                    b"amount".to_vec(),
                    vec![0x00, 0x00, 0x00, 0x01, 0, 0, 6],
                    b"player".to_vec(),
                    vec![0x08, 0x00, 0x10, 0x00, 1, 0,
                         0, 2, 6],
                    b"amount".to_vec(),
                    vec![0x01, 0x00, 0x00, 0x01, 0, 0, 5],
                    b"again".to_vec(),
                    vec![0x00, 0x00, 0x00, 0x01, 1, 0,
                         0, 0]]
                   .concat());
        // ItemStackResponse failure entry: status + varint32
        // request id only, clamped to width.
        assert_eq!(
            stack_response_entry_bytes(&StackResponseEntry {
                request_id: i64::MAX, result: 1,
                containers: vec![],
            }),
            vec![1, 0xFE, 0xFF, 0xFF, 0xFF, 0x0F]);
        // MobEffect 0x1C / SetTitle 0x58 / PlaySound 0x56
        // (SoundPos = UBlockPos of pos*8) / StopSound 0x57 /
        // SpawnParticleEffect 0x76 exact form.
        assert_eq!(mob_effect_raw(42, 1, 1, 0, true, 100, 9),
                   vec![0x1C, 42, 1, 2, 0, 1, 0xC8, 0x01, 9]);
        assert_eq!(set_title_packet(2, "hi", 10, 70, 20),
                   vec![0x58, 4, 2, b'h', b'i', 20,
                        0x8C, 0x01, 40, 0, 0, 0]);
        assert_eq!(play_sound_packet(
                       "note.bd", (0.0, 64.0, 0.0), 1.0, 1.0),
                   [vec![0x56, 7], b"note.bd".to_vec(),
                    vec![0, 0x80, 0x04, 0,
                         0x00, 0x00, 0x80, 0x3F,
                         0x00, 0x00, 0x80, 0x3F]].concat());
        assert_eq!(stop_sound_packet("", true),
                   vec![0x57, 0, 1, 0]);
        assert_eq!(
            spawn_particle_effect_packet_in_dim(
                "p", (0.0, 64.0, 0.0), 1),
            vec![0x76, 1, 1, 0, 0, 0, 0,
                 0x00, 0x00, 0x80, 0x42, 0, 0, 0, 0,
                 1, b'p', 0]);
        // HurtArmor varint32 cause/damage clamp; armour-slot
        // bitset stays varint64.
        assert_eq!(hurt_armor_packet(i64::MAX, i64::MIN, 15),
                   vec![0x26, 0xFE, 0xFF, 0xFF, 0xFF, 0x0F,
                        0xFF, 0xFF, 0xFF, 0xFF, 0x0F, 30]);
    }

    #[test]
    fn bh_auth_input_mode_and_block_action_ranges_766() {
        // gophertunnel v1.43.0 p766, exact bytes:
        // packet/player_auth_input.go InputMode Mouse 1
        // ..= MotionController 4 (iota+1, no 0), PlayMode
        // Normal 0 ..= ExitLevelLivingRoom 8 (NumModes 9
        // is a sentinel), InteractionModel Touch 0 ..=
        // Classic 2; protocol/player.go PlayerBlockAction
        // action is the PlayerAction iota block 0..=37.
        // Written, not run (no-cargo lane).
        assert_eq!(INPUT_MODE_MOUSE, 1);
        assert_eq!(INPUT_MODE_MOTION_CONTROLLER, 4);
        assert_eq!(PLAY_MODE_EXIT_LEVEL_LIVING_ROOM, 8);
        assert_eq!(INTERACTION_MODEL_CLASSIC, 2);
        // Exact form: 8 LE f32 zeros (pitch, yaw, pos,
        // move vec, head yaw), flags bitset, the three
        // varuint32 modes, interact rotation, tick
        // varuint64, delta Vec3.
        let auth = |input: u8, play: u8, model: u8| {
            let mut payload = vec![0u8; 32];
            payload.extend_from_slice(
                &[0, input, play, model]);
            payload.extend_from_slice(&[0u8; 8]);
            payload.push(9);
            payload.extend_from_slice(&[0u8; 12]);
            payload
        };
        assert_eq!(auth(4, 8, 2),
                   [vec![0u8; 32],
                    vec![0, 4, 8, 2],
                    vec![0u8; 8],
                    vec![9],
                    vec![0u8; 12]].concat());
        for (input, play, model) in
            [(1u8, 0u8, 0u8), (2, 0, 1), (4, 8, 2)]
        {
            let parsed = parse_player_auth_input(
                &auth(input, play, model)).unwrap();
            assert_eq!(parsed.input_mode, input as u64);
            assert_eq!(parsed.play_mode, play as u64);
            assert_eq!(parsed.interaction_mode,
                       model as u64);
            assert_eq!(parsed.tick, 9);
            assert!(parsed.tail_error.is_none());
        }
        // Phantom modes are rejected outright: input 0
        // (below the iota+1 block) / 5 / 100, play 9
        // (NumModes sentinel) / 100, model 3 / 100.
        for (input, play, model) in
            [(0u8, 0u8, 0u8), (5, 0, 0), (100, 0, 0),
             (1, 9, 0), (1, 100, 0),
             (1, 0, 3), (1, 0, 100)]
        {
            assert!(parse_player_auth_input(
                        &auth(input, play, model)).is_err(),
                    "modes {input}/{play}/{model}");
        }
        // Block actions: flags bit 35
        // (PerformBlockActions) encodes as the 6-byte
        // bitset below; then modes 1/0/0, rotation,
        // tick, delta, varint32 count 1 (zigzag 2),
        // varint32 action. Short form (no 28-byte
        // analog/camera/raw tail) stays tolerated.
        let with_action = |action: &[u8]| {
            let mut payload = vec![0u8; 32];
            payload.extend_from_slice(
                &[0x80, 0x80, 0x80, 0x80, 0x80, 0x01]);
            payload.extend_from_slice(&[1, 0, 0]);
            payload.extend_from_slice(&[0u8; 8]);
            payload.push(9);
            payload.extend_from_slice(&[0u8; 12]);
            payload.push(2);
            payload.extend_from_slice(action);
            payload
        };
        // Boundary defined no-payload actions parse:
        // 25 (zigzag 50) and 37 StartUsingItem (74).
        for (bytes, action) in [(&[50u8][..], 25i64),
                                (&[74][..],
                                 ACTION_START_USING_ITEM)]
        {
            let parsed = parse_player_auth_input(
                &with_action(bytes)).unwrap();
            assert!(parsed.tail_error.is_none(),
                    "{:?}", parsed.tail_error);
            assert_eq!(parsed.block_actions.len(), 1);
            assert_eq!(parsed.block_actions[0].action,
                       action);
        }
        // Phantom actions 38 (zigzag 76), -1 (1) and
        // 100 (200,1) fail the tail only: movement
        // fields survive, no block action is handed on.
        for bytes in [&[76u8][..], &[1][..],
                      &[200, 1][..]]
        {
            let parsed = parse_player_auth_input(
                &with_action(bytes)).unwrap();
            assert_eq!(parsed.tick, 9);
            assert!(parsed.tail_error.is_some(),
                    "action bytes {bytes:?}");
            assert!(parsed.block_actions.is_empty());
        }
    }

    #[test]
    fn bh_small_builder_widths_766() {
        // gophertunnel v1.43.0 p766, exact bytes: the
        // scoreboard/misc small-builder batch at field
        // width. In-range forms are pinned by
        // bh_scoreboard_misc_builders_766; here every
        // Varint32/Varuint32 field is driven past its
        // width so no builder can emit a 6+-byte varint
        // a 766 client rejects as a broken packet.
        // Written, not run (no-cargo lane); not
        // phone-proven.
        // Emote 0x8A: EmoteLength is Varuint32 (was
        // written varuint64: u64::MAX emitted 10 bytes),
        // flags keep only ServerSide|MuteChat bits.
        assert_eq!(EMOTE_FLAG_SERVER_SIDE, 1);
        assert_eq!(EMOTE_FLAG_MUTE_CHAT, 2);
        assert_eq!(
            emote_packet(9, "wave", u64::MAX, 0xFF),
            [vec![0x8A, 0x01, 9, 4], b"wave".to_vec(),
             vec![0xFF, 0xFF, 0xFF, 0xFF, 0x0F, 0, 0, 3]]
            .concat());
        assert_eq!(
            emote_packet(9, "wave", 1 << 32, 0xFC),
            [vec![0x8A, 0x01, 9, 4], b"wave".to_vec(),
             vec![0, 0, 0, 0]].concat());
        // EntityLink type ids (protocol/entity_link.go).
        assert_eq!(ENTITY_LINK_REMOVE, 0);
        assert_eq!(ENTITY_LINK_RIDER, 1);
        assert_eq!(ENTITY_LINK_PASSENGER, 2);
        assert_eq!(
            set_actor_link_packet(9, 7, ENTITY_LINK_PASSENGER),
            vec![0x29, 14, 18, 2, 1, 0, 0, 0, 0, 0]);
        // Varint32 fields clamp to i32 range (zigzag
        // 0xFE.. / 0xFF..), Varuint32 truncate.
        assert_eq!(set_default_game_type_packet(i64::MAX),
                   vec![0x69, 0xFE, 0xFF, 0xFF, 0xFF, 0x0F]);
        assert_eq!(
            spawn_experience_orb_packet(
                (0.0, 0.0, 0.0), i64::MIN),
            vec![0x42, 0, 0, 0, 0, 0, 0, 0, 0,
                 0, 0, 0, 0,
                 0xFF, 0xFF, 0xFF, 0xFF, 0x0F]);
        assert_eq!(
            level_sound_event_packet(
                u64::MAX, (0.0, 0.0, 0.0), i64::MAX,
                "", false, true),
            vec![0x7B, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F,
                 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                 0xFE, 0xFF, 0xFF, 0xFF, 0x0F, 0, 0, 1]);
        assert_eq!(
            player_armor_damage_packet(
                [Some(i64::MAX), None, None,
                 Some(i64::MIN)]),
            vec![0x95, 0x01, 0b1001,
                 0xFE, 0xFF, 0xFF, 0xFF, 0x0F,
                 0xFF, 0xFF, 0xFF, 0xFF, 0x0F]);
        // ShowCredits status ids + Varint32 clamp.
        assert_eq!(SHOW_CREDITS_START, 0);
        assert_eq!(SHOW_CREDITS_END, 1);
        assert_eq!(show_credits_packet(9, SHOW_CREDITS_END),
                   vec![0x4B, 9, 2]);
        assert_eq!(show_credits_packet(9, i64::MAX),
                   vec![0x4B, 9,
                        0xFE, 0xFF, 0xFF, 0xFF, 0x0F]);
        assert_eq!(set_last_hurt_by_packet(i64::MIN),
                   vec![0x60,
                        0xFF, 0xFF, 0xFF, 0xFF, 0x0F]);
        assert_eq!(
            player_start_item_cooldown_packet(
                "x", i64::MAX),
            vec![0xB0, 0x01, 1, b'x',
                 0xFE, 0xFF, 0xFF, 0xFF, 0x0F]);
        // AnvilDamage UBlockPos: y is Varuint32, so a
        // negative y wraps to the u32 field exactly as
        // the Go BlockPos conversion does.
        assert_eq!(anvil_damage_packet((1, -1, -2), 1),
                   vec![0x8D, 0x01, 1, 2,
                        0xFF, 0xFF, 0xFF, 0xFF, 0x0F, 3]);
        // DeathInfo/SetScore slice counts are Varuint32
        // (FuncSlice/Slice); empty forms stay exact.
        assert_eq!(death_info_packet("fall", &[]),
                   [vec![0xBD, 0x01, 4], b"fall".to_vec(),
                    vec![0]].concat());
        assert_eq!(set_score_packet(&[], false),
                   vec![0x6C, 0, 0]);
        assert_eq!(set_score_packet(&[], true),
                   vec![0x6C, 1, 0]);
    }

    #[test]
    fn bh_entity_builder_enum_ranges_766() {
        // gophertunnel v1.43.0 p766, exact bytes: the
        // entity/movement/container-open builder batch.
        // MoveMode Normal 0..=Rotation 3 (move_player.go,
        // teleport tail only for Teleport 2),
        // RespawnState 0..=2 (respawn.go), Animate
        // 1/3/4/5/128/129 (animate.go, 2 skipped, float
        // only for rowing), ContainerType -1/0..=36
        // (protocol/container.go). Phantom values fall
        // back instead of shipping a shape no 766
        // client expects. Written, not run (no-cargo
        // lane); not phone-proven.
        assert_eq!(MOVE_MODE_ROTATION, 3);
        assert_eq!(RESPAWN_STATE_CLIENT_READY, 2);
        assert_eq!(ANIMATE_ROW_LEFT, 129);
        let player = sample_player();
        let normal = move_player_packet(
            &player, MOVE_MODE_NORMAL, 10);
        for phantom in [4u8, 100, 255] {
            assert_eq!(
                move_player_packet(&player, phantom, 10),
                normal, "move mode {phantom}");
        }
        assert_eq!(
            move_player_packet(
                &player, MOVE_MODE_TELEPORT, 10).len(),
            normal.len() + 8);
        assert_eq!(
            move_player_packet(
                &player, MOVE_MODE_ROTATION, 10).len(),
            normal.len());
        // Respawn 0x2D: phantom states read as Searching.
        for phantom in [3u8, 255] {
            assert_eq!(
                respawn_raw((0.0, 64.0, 0.0), phantom, 42),
                vec![0x2D, 0, 0, 0, 0,
                     0x00, 0x00, 0x80, 0x42,
                     0, 0, 0, 0, 0, 42],
                "respawn state {phantom}");
        }
        // Animate 0x2C: phantom actions (incl. the
        // skipped 2 and old 0x80|5 form) read as
        // SwingArm with no float tail.
        for phantom in [0u64, 2, 6, 133, u64::MAX] {
            assert_eq!(animate_packet(42, phantom, 0.5),
                       vec![0x2C, 2, 42],
                       "animate {phantom}");
        }
        assert_eq!(
            animate_packet(42, ANIMATE_ROW_LEFT, 0.5),
            vec![0x2C, 0x82, 0x02, 42,
                 0, 0, 0, 0x3F]);
        assert_eq!(
            animate_packet(42, ANIMATE_MAGIC_CRITICAL_HIT, 0.5),
            vec![0x2C, 10, 42]);
        // ContainerOpen 0x2E / Close 0x2F: out-of-range
        // types read as Inventory (255), never wrap
        // 256 -> chest or -2 -> 254.
        for phantom in [37i32, 256, -2, i32::MAX] {
            assert_eq!(
                container_open_block_packet(
                    7, phantom, (1, 64, -2)),
                vec![0x2E, 7, 255, 2, 64, 3, 1],
                "open type {phantom}");
            assert_eq!(
                container_close_packet(7, phantom, true),
                vec![0x2F, 7, 255, 1],
                "close type {phantom}");
        }
        assert_eq!(
            container_close_packet(
                7, WINDOW_TYPE_CRAFTER as i32, true),
            vec![0x2F, 7, 36, 1]);
        // MoveActorAbsolute 0x12 rotation ByteFloats
        // wrap (90 -> 64, -90 -> 192, 450 -> 64) and
        // non-finite angles read as 0.
        assert_eq!(
            move_actor_absolute_raw(
                42, (0.0, 64.0, 0.0), true,
                90.0, -90.0, f32::NAN),
            vec![0x12, 42, 1, 0, 0, 0, 0,
                 0x00, 0x00, 0x80, 0x42,
                 0, 0, 0, 0, 64, 192, 0]);
        assert_eq!(
            move_actor_absolute_raw(
                42, (0.0, 64.0, 0.0), true,
                450.0, f32::INFINITY, 0.0)
                [15..].to_vec(),
            vec![64, 0, 0]);
    }

    #[test]
    fn bh_base64_decode_presized_lenient_semantics_kept() {
        // Exact vectors, padded and unpadded, standard and
        // URL-safe alphabets.
        assert_eq!(base64_decode(""), Vec::<u8>::new());
        assert_eq!(base64_decode("Zg=="), b"f");
        assert_eq!(base64_decode("Zm8="), b"fo");
        assert_eq!(base64_decode("Zm9v"), b"foo");
        assert_eq!(base64_decode("Zm9vYg=="), b"foob");
        assert_eq!(base64_decode("-_8="), vec![0xfb, 0xff]);
        assert_eq!(base64_decode("+/8="), vec![0xfb, 0xff]);
        // Pre-existing lenient semantics are unchanged:
        // whitespace/invalid bytes are skipped and padding
        // ends the input.
        assert_eq!(base64_decode(" Zm\n9v! "), b"foo");
        assert_eq!(base64_decode("Zm9v=Zm9v"), b"foo");
        // Skin-sized input is decoded into a buffer sized
        // up front, not grown by doubling from empty: the
        // old form ended with capacity 16384 for this
        // 12285-byte output, the pre-sized form stays
        // within a small allocator-rounding margin of it.
        let big = base64_decode(&"QUJD".repeat(4095));
        assert_eq!(big.len(), 12285);
        assert!(big.chunks_exact(3).all(|c| c == b"ABC"));
        assert!(
            big.capacity() <= big.len() + 64,
            "capacity {} for len {}",
            big.capacity(),
            big.len()
        );
    }

    #[test]
    fn bh_xp_curve_exact_and_constant_time_at_extremes() {
        // Region boundaries of the vanilla curve
        // (cumulative 352 @16, 394 @17, 1628 @32).
        assert_eq!(xp_level_and_progress(-5), (0, 0.0));
        assert_eq!(xp_level_and_progress(0), (0, 0.0));
        assert_eq!(xp_level_and_progress(6), (0, 6.0 / 7.0));
        assert_eq!(xp_level_and_progress(7), (1, 0.0));
        assert_eq!(
            xp_level_and_progress(351), (15, 36.0 / 37.0));
        assert_eq!(xp_level_and_progress(352), (16, 0.0));
        assert_eq!(
            xp_level_and_progress(393), (16, 41.0 / 42.0));
        assert_eq!(xp_level_and_progress(394), (17, 0.0));
        assert_eq!(
            xp_level_and_progress(1627), (31, 120.0 / 121.0));
        assert_eq!(xp_level_and_progress(1628), (32, 0.0));
        for level in [0, 1, 15, 16, 17, 30, 31, 32, 100,
                      24791] {
            assert_eq!(
                xp_level_and_progress(
                    xp_total_for_level(level)),
                (level, 0.0),
                "level {level}");
        }
        assert_eq!(xp_total_for_level(-1), 0);
        assert_eq!(xp_total_for_level(16), 352);
        assert_eq!(xp_total_for_level(30), 1395);
        assert_eq!(xp_total_for_level(24791), 2_761_645_247);
        // Exact beyond f64 integer precision: the old
        // f64 formula returned 8 less here.
        assert_eq!(
            xp_total_for_level(123_456_789),
            68_587_084_314_131_352);
        assert_eq!(xp_total_for_level(i64::MAX), i64::MAX);
        // Huge total must not walk ~1.43e9 levels.
        let (level, progress) =
            xp_level_and_progress(i64::MAX);
        assert_eq!(level, 1_431_655_783);
        assert!(
            (progress - 0.388_888_83).abs() < 1e-6,
            "{progress}");
    }

    #[test]
    fn bh_uuid_to_string_single_alloc_exact_form() {
        // Exact canonical form: lowercase, zero-padded,
        // hyphens after bytes 4/6/8/10, always 36 bytes.
        assert_eq!(
            uuid_to_string(&[0; 16]),
            "00000000-0000-0000-0000-000000000000");
        assert_eq!(
            uuid_to_string(&[0xff; 16]),
            "ffffffff-ffff-ffff-ffff-ffffffffffff");
        assert_eq!(
            uuid_to_string(&[
                0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde,
                0xf0, 0x0f, 0x1e, 0x2d, 0x3c, 0x4b, 0x5a,
                0x69, 0x78,
            ]),
            "12345678-9abc-def0-0f1e-2d3c4b5a6978");
        // Every byte value in every position round-trips
        // through the parser and keeps the fixed shape, so
        // the digit-by-digit writer cannot drift from the
        // old format!/join output for any input.
        for pos in 0..16 {
            for v in 0..=255u8 {
                let mut u = [0u8; 16];
                u[pos] = v;
                let s = uuid_to_string(&u);
                assert_eq!(s.len(), 36, "{s}");
                assert_eq!(
                    s.as_bytes()
                        .iter()
                        .filter(|&&c| c == b'-')
                        .count(),
                    4,
                    "{s}");
                for at in [8, 13, 18, 23] {
                    assert_eq!(s.as_bytes()[at], b'-', "{s}");
                }
                assert!(
                    s.bytes().all(|c| c == b'-'
                        || c.is_ascii_digit()
                        || (b'a'..=b'f').contains(&c)),
                    "{s}");
                assert_eq!(parse_uuid_str(&s), Some(u), "{s}");
            }
        }
    }

    #[test]
    fn bh_entity_metadata_single_writer_entry_sequence() {
        // entity_metadata_bytes writes through one
        // pre-sized Writer with the entry count computed
        // up front (no per-value Vec). The risk that
        // introduces is count/order drift, so pin the
        // exact (key, type) sequence and spot values for
        // every form: movement, full, sleeping with a
        // bed (+1 entry), sleeping without one (no bed
        // entry), and blocking (using byte + ext flag).
        fn decode(bytes: &[u8])
            -> Vec<(u64, u64, String)>
        {
            let mut r = Reader::new(bytes);
            let count = r.varuint().expect("count");
            let mut out = Vec::new();
            for _ in 0..count {
                let key = r.varuint().expect("key");
                let typ = r.varuint().expect("type");
                let value = match typ {
                    0 => format!("{}", r.u8().expect("byte")),
                    1 => format!("{}", r.lei16().expect("short")),
                    2 | 7 => format!(
                        "{}", r.varint().expect("varint")),
                    3 => format!("{}", r.lef32().expect("float")),
                    4 => r.string().expect("string"),
                    6 => format!(
                        "{:?}", r.block_pos().expect("bed pos")),
                    other => panic!("metadata type {other}"),
                };
                out.push((key, typ, value));
            }
            assert!(r.at_end(), "trailing metadata bytes");
            out
        }
        fn keys(entries: &[(u64, u64, String)])
            -> Vec<(u64, u64)>
        {
            entries.iter().map(|(k, t, _)| (*k, *t)).collect()
        }
        let base: Vec<(u64, u64)> = vec![
            (0, 7), (92, 7), (25, 0), (7, 1), (42, 1)];
        let full_tail: Vec<(u64, u64)> = vec![
            (81, 0), (54, 3), (53, 3), (38, 3), (37, 7),
            (5, 7), (6, 7), (4, 4), (84, 4), (3, 0), (26, 0)];
        let mut p = sample_player();
        // Movement form: base entries only.
        let entries = decode(&entity_metadata_bytes(&p, false));
        assert_eq!(keys(&entries), base);
        assert_eq!(entries[2].2, "0"); // not using/blocking
        assert_eq!(entries[3].2, "300"); // AIR
        assert_eq!(entries[4].2, "300"); // MAX_AIR
        // Full form: base + 11, nametag/score/dims exact.
        let entries = decode(&entity_metadata_bytes(&p, true));
        let mut want = base.clone();
        want.extend(full_tail.iter().copied());
        assert_eq!(keys(&entries), want);
        assert_eq!(entries[6].2, "1.8"); // HEIGHT
        assert_eq!(entries[7].2, "0.6"); // WIDTH
        assert_eq!(entries[8].2, "1"); // SCALE
        assert_eq!(entries[9].2, "-1"); // LEAD_HOLDER_EID
        assert_eq!(entries[10].2, "-1"); // OWNER_EID
        assert_eq!(entries[11].2, "0"); // TARGET_EID
        assert_eq!(entries[12].2, "Steve"); // NAMETAG
        assert_eq!(entries[13].2, ""); // SCORE_TAG
        // Sleeping with a bed: (28, 6) right after the
        // using entry, count grows by exactly one.
        p.sleeping = true;
        p.bed_position = Some((-3, 64, 120));
        let entries = decode(&entity_metadata_bytes(&p, true));
        assert_eq!(entries.len(), want.len() + 1);
        assert_eq!((entries[3].0, entries[3].1), (28, 6));
        assert_eq!(entries[3].2, "(-3, 64, 120)");
        let mut want_bed = want.clone();
        want_bed.insert(3, (28, 6));
        assert_eq!(keys(&entries), want_bed);
        // Sleeping without a bed: no bed entry, and the
        // sleeping ext flag (bit 76-64) is still set.
        p.bed_position = None;
        let entries = decode(&entity_metadata_bytes(&p, false));
        assert_eq!(keys(&entries), base);
        let flags_ext: i64 = entries[1].2.parse().unwrap();
        assert_ne!(flags_ext & (1 << (76 - 64)), 0);
        // Blocking: using byte 1, ext flag bit 72-64.
        p.sleeping = false;
        p.blocking = true;
        let entries = decode(&entity_metadata_bytes(&p, false));
        assert_eq!(keys(&entries), base);
        assert_eq!(entries[2].2, "1");
        let flags_ext: i64 = entries[1].2.parse().unwrap();
        assert_ne!(flags_ext & (1 << (72 - 64)), 0);
        assert_eq!(flags_ext & (1 << (76 - 64)), 0);
    }
}


#[cfg(test)]
mod creative_menu_tests {
    use super::*;

    #[test]
    fn menu_preserves_vanilla_ids_and_groups_substitutes() {
        let menu = creative_menu();
        assert!(menu.windows(2).all(|pair| pair[0].1 <= pair[1].1));
        let base = crate::inventory::creative_catalog().len();
        let ids: Vec<_> = menu.iter().map(|row| row.0).collect();
        assert_eq!(ids.iter().copied().filter(|&i| i < base)
            .collect::<Vec<_>>(), (0..base).collect::<Vec<_>>());
        let shown: std::collections::HashSet<_> = ids.iter().copied().collect();
        assert_eq!(shown.len(), ids.len());
        for (i, stack) in creative_items().iter().enumerate().skip(base) {
            let name = substitute_original_from_nbt(stack.nbt.as_deref()).unwrap();
            let internal = ["_double_slab", "_standing_sign", "_wall_sign",
                "_wall_hanging_sign"].iter().any(|suffix| name.ends_with(suffix));
            assert_eq!(shown.contains(&i), !internal, "{name}");
            if name == "minecraft:leaf_litter" {
                assert!(menu.contains(&(i, 1)));
            }
        }
        assert!(creative_item(u64::MAX).is_none());
    }

    #[test]
    fn bh_creative_content_full_wire_decode() {
        // Decode EVERY entry in wire order: stable entry
        // ids (the ids CreativeCreate echoes back), a real
        // (non-air) numeric id, count/meta/block-runtime
        // matching the catalog template, and a well-formed
        // extra-data envelope. A single unknown item name
        // would encode as air (id 0, no following fields) and
        // desync the rest of the menu; header-only checks
        // cannot see that.
        let items = creative_items();
        let packet = creative_content_packet();
        assert_eq!(heavy_packet_kind(&packet),
                   Some(HeavyPacket::Big));
        let mut r = Reader::new(&packet);
        assert_eq!(r.varuint(), Some(PK_CREATIVE_CONTENT));
        assert_eq!(r.varuint(), Some(creative_menu().len() as u64));
        for &(i, _) in creative_menu() {
            let stack = &items[i];
            assert_eq!(r.varuint(), Some(i as u64 + 1),
                       "entry id at index {i}");
            let nid = r.varint().expect("numeric id");
            assert_ne!(nid, 0,
                       "{} encodes as air", stack.name);
            assert_eq!(nid, stack.numeric_id() as i64,
                       "{}", stack.name);
            assert!(stack.count > 0, "{}", stack.name);
            // Wire count is always 1 (menu entry), whatever
            // the template's staged stack size is.
            assert_eq!(r.le16(), Some(1),
                       "{}", stack.name);
            assert_eq!(r.varuint(), Some(stack.meta as u64),
                       "{}", stack.name);
            assert_eq!(r.varint(),
                       Some(stack_block_runtime_id(stack) as i64),
                       "{}", stack.name);
            let extra_len = r.varuint().expect("extra len") as usize;
            let extra = r.bytes(extra_len).expect("extra data");
            // Envelope: [00 00 | FF FF 01 + LE-NBT] + 8B
            // can-place/can-destroy (+ 8B shield tick).
            let shield = stack.name == "minecraft:shield";
            if extra.starts_with(&[0xFF, 0xFF, 0x01]) {
                assert!(extra.len() > 3 + 8, "{}", stack.name);
            } else {
                assert_eq!(extra.len(),
                           if shield { 18 } else { 10 },
                           "{}", stack.name);
                assert!(extra.iter().all(|b| *b == 0),
                        "{}", stack.name);
            }
            // Entry id resolves back to this exact template.
            assert_eq!(creative_item(i as u64 + 1)
                           .map(|t| t.name.as_str()),
                       Some(stack.name.as_str()));
        }
        assert_eq!(r.remaining(), 0,
                   "trailing bytes after CreativeContent");
        assert!(creative_item(items.len() as u64 + 1).is_none());
    }
}
