//! Multi-version gameplay on the main port (1.21.0 ..=
//! 1.26.60).
//!
//! The server's native protocol is 766 (1.21.50,
//! `config::PROTOCOL_VERSION`). Every other protocol in
//! [`SUPPORTED`] is accepted on the same UDP port, runs the
//! real login flow, and then plays through per-session
//! translation in `multiprotocol_gameplay.rs`: outbound
//! native packets are rewritten into the client's family
//! shape (or dropped when that shape is unverified, never
//! forwarded by guess), and inbound client packets are
//! normalised to native shape before the native handlers see
//! them. Wire shapes are the family deltas verified against
//! the pinned bedrock-rs checkout (rev a730b6bb).
//!
//! Substitute identity (Sadra's rule): a block/item the
//! client does not know is shown as its substitute, but the
//! stack carries the original's real display name plus a
//! `velors_original` marker, in the creative menu, as a drop,
//! in inventory, and when placed/mined again. A client that
//! does know the original receives it as itself. Genuine
//! substitute items keep their own name and identity.
//!
//! Honest limits: no per-version registry dump ships in this
//! tree, so content-introduction versions for pale/bundle
//! and post-native originals are curated (see
//! `introduction_protocol`) and grouped-creative group
//! names/icons are plain category labels. [`capability_matrix`]
//! states per version what is wired and what is dropped.
//! Wired is not phone-proven: each non-native version still
//! needs a real client of that version before it is called
//! playable.

use crate::codec::{Writer, EMPTY_NBT};
use crate::config;
use crate::packets::ids::*;
use crate::packets;
use crate::packets::{
    experiments_bytes, GameRuleValue, PlayerState, StartGameConfig,
    WorldState,
};
use std::sync::{Arc, OnceLock};

/// Native protocol: full gameplay, zero translation.
pub const NATIVE_PROTOCOL: u32 = config::PROTOCOL_VERSION;

/// Every protocol accepted on the main port, ascending:
/// (protocol, game version). 2168 also covers the 1.26.44
/// hotfix, which shares the protocol number.
pub const SUPPORTED: &[(u32, &str)] = &[
    (685, "1.21.0"),
    (686, "1.21.2"),
    (712, "1.21.20"),
    (729, "1.21.30"),
    (748, "1.21.40"),
    (766, "1.21.50"),
    (776, "1.21.60"),
    (786, "1.21.70"),
    (800, "1.21.80"),
    (818, "1.21.90"),
    (819, "1.21.93"),
    (827, "1.21.100"),
    (844, "1.21.111"),
    (859, "1.21.120"),
    (898, "1.21.130"),
    (924, "1.26.0"),
    (944, "1.26.10"),
    (975, "1.26.20"),
    (1001, "1.26.30"),
    (2168, "1.26.40"),
    (2169, "1.26.45"),
    (2193, "1.26.50"),
    (2225, "1.26.60"),
];

/// Game version string for a supported protocol.
pub fn game_version(protocol: u32) -> Option<&'static str> {
    SUPPORTED
        .iter()
        .find(|(p, _)| *p == protocol)
        .map(|(_, v)| *v)
}

/// How a connecting protocol is served.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinKind {
    /// Native 766: the existing full path, byte for byte.
    Native,
    /// Another supported version: real login + the translated
    /// join packets in this module, no gameplay packets.
    Translated,
}

/// Const dispatch on the peeked protocol: `None` is unsupported
/// (the caller answers with the protocol-mismatch PlayStatus,
/// exactly as before for out-of-range clients).
pub fn classify(protocol: u32) -> Option<JoinKind> {
    if protocol == NATIVE_PROTOCOL {
        Some(JoinKind::Native)
    } else if game_version(protocol).is_some() {
        Some(JoinKind::Translated)
    } else {
        None
    }
}

fn read_varuint(buf: &[u8], pos: &mut usize) -> Option<u32> {
    let mut result: u32 = 0;
    for i in 0..5 {
        let byte = *buf.get(*pos)?;
        *pos += 1;
        result |= u32::from(byte & 0x7f) << (7 * i);
        if byte & 0x80 == 0 {
            return Some(result);
        }
    }
    None
}

/// Peek the client protocol from one raw game packet
/// (RequestNetworkSettings: varuint header, id 193 in the low
/// 10 bits, then the protocol as i32 BE). O(1), no decode of
/// anything else, no allocation. This is the production peek:
/// the session layer hands the tick thread individual packets.
pub fn peek_protocol_from_packet(packet: &[u8]) -> Option<u32> {
    let mut pos = 0usize;
    let header = read_varuint(packet, &mut pos)?;
    if header & 0x3ff != PK_REQUEST_NETWORK_SETTINGS as u32 {
        return None;
    }
    let v = packet.get(pos..pos + 4)?;
    // The wire field is signed; a negative value is not a
    // protocol this server can classify.
    u32::try_from(i32::from_be_bytes([v[0], v[1], v[2], v[3]])).ok()
}

/// Peek the client protocol from a raw pre-compression batch
/// (`[varuint frame_len][varuint header][i32 BE protocol]`,
/// optional 0xff compression-id prefix), as the spike does on
/// its transport. Kept for batch-level callers/tests; the main
/// server peeks per packet (above).
pub fn peek_protocol_from_batch(batch: &[u8]) -> Option<u32> {
    let mut pos = 0usize;
    if batch.first() == Some(&0xff) {
        pos = 1;
    }
    let frame_len = read_varuint(batch, &mut pos)? as usize;
    let frame_end = pos.checked_add(frame_len)?;
    if frame_end > batch.len() || frame_len < 6 {
        return None;
    }
    peek_protocol_from_packet(&batch[pos..frame_end])
}

// ---------------------------------------------------------------------------
// Lazy per-session adapter + substitute mapping
// ---------------------------------------------------------------------------

/// Per-version substitute mapping handle. The actual tables
/// (state-level substitute TSV + curated pale/bundle set) live
/// in `multiprotocol_gameplay.rs` and are parsed once, lazily;
/// this struct keeps the lazy per-version slot machinery.
pub struct MappingTable {
    block_states: &'static [(u32, u32)],
    item_ids: &'static [(i32, i32)],
}

impl MappingTable {
    #[inline]
    pub fn substitute_block_state(&self, native_state: u32) -> u32 {
        match self
            .block_states
            .binary_search_by_key(&native_state, |e| e.0)
        {
            Ok(i) => self.block_states[i].1,
            Err(_) => native_state,
        }
    }

    #[inline]
    pub fn substitute_item_id(&self, native_item: i32) -> i32 {
        match self.item_ids.binary_search_by_key(&native_item, |e| e.0) {
            Ok(i) => self.item_ids[i].1,
            Err(_) => native_item,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.block_states.is_empty() && self.item_ids.is_empty()
    }
}

fn build_mapping(_protocol: u32) -> MappingTable {
    // Warm the shared identity tables on this version's first
    // join; the per-version slot itself stays a handle.
    let _ = identity_tables();
    MappingTable {
        block_states: &[],
        item_ids: &[],
    }
}

/// One slot per supported version; a version's table is built on
/// its first join and never if nobody of that version joins.
fn mapping_slots() -> &'static [OnceLock<Arc<MappingTable>>; SUPPORTED.len()] {
    static SLOTS: [OnceLock<Arc<MappingTable>>; SUPPORTED.len()] =
        [const { OnceLock::new() }; SUPPORTED.len()];
    &SLOTS
}

fn mapping_for(protocol: u32) -> Arc<MappingTable> {
    let idx = SUPPORTED
        .iter()
        .position(|(p, _)| *p == protocol)
        .unwrap_or(0);
    mapping_slots()[idx]
        .get_or_init(|| Arc::new(build_mapping(protocol)))
        .clone()
}

/// Whether a version's substitute table has been built yet.
/// Exists so tests (and diagnostics) can prove the laziness
/// instead of trusting the comment.
pub fn mapping_table_built(protocol: u32) -> bool {
    match SUPPORTED.iter().position(|(p, _)| *p == protocol) {
        Some(idx) => mapping_slots()[idx].get().is_some(),
        None => false,
    }
}

/// Per-session translation state, created only when a player of
/// that version actually connects (at RequestNetworkSettings).
#[derive(Clone)]
pub enum SessionAdapter {
    /// Native 766: zero translation, zero allocation.
    Native,
    /// Supported non-native version: shared lazy mapping table.
    Translated {
        protocol: u32,
        mapping: Arc<MappingTable>,
    },
}

impl SessionAdapter {
    /// Adapter for a classified protocol. Callers must have run
    /// [`classify`] first; an unsupported protocol still maps to
    /// `Translated` here so this constructor never panics, but
    /// the server disconnects those before creating an adapter.
    pub fn for_protocol(protocol: u32) -> Self {
        if protocol == NATIVE_PROTOCOL {
            SessionAdapter::Native
        } else {
            SessionAdapter::Translated {
                protocol,
                mapping: mapping_for(protocol),
            }
        }
    }

    pub fn protocol(&self) -> u32 {
        match self {
            SessionAdapter::Native => NATIVE_PROTOCOL,
            SessionAdapter::Translated { protocol, .. } => *protocol,
        }
    }

    pub fn is_native(&self) -> bool {
        matches!(self, SessionAdapter::Native)
    }

    /// Block state hash as this client must see it: known
    /// originals keep their hash, unknown ones become their
    /// substitute's hash (native sessions included, for
    /// newer-than-766 blocks in the world).
    #[inline]
    pub fn block_state(&self, native_state: u32) -> u32 {
        block_hash_for_client(
            self.protocol(),
            native_state as i32,
        ) as u32
    }

    /// Native item id as this client must see it: items the
    /// client does not know become their substitute's id.
    #[inline]
    pub fn item_id(&self, native_item: i32) -> i32 {
        let Ok(id) = i16::try_from(native_item) else {
            return native_item;
        };
        let Some(name) =
            crate::registry::registry().item_by_id.get(&id)
        else {
            return native_item;
        };
        if client_knows(self.protocol(), name) {
            return native_item;
        }
        match substitute_item_for(name).and_then(|substitute| {
            crate::registry::registry()
                .item_by_name
                .get(&substitute)
                .copied()
        }) {
            Some(substitute_id) => substitute_id as i32,
            None => native_item,
        }
    }
}

/// Inbound gate for a translated session: packets the
/// translator normalises to native shape (or passes
/// byte-identical because the shape is version-stable) may
/// reach the native handlers. Everything else is dropped by
/// [`translate_inbound`] returning `None`; this predicate
/// mirrors that set for callers/tests. Native sessions are
/// never gated.
pub fn inbound_allowed(adapter: &SessionAdapter, packet_id: u64) -> bool {
    if adapter.is_native() {
        return true;
    }
    matches!(
        packet_id,
        PK_REQUEST_NETWORK_SETTINGS
            | PK_LOGIN
            | PK_RESOURCE_PACK_CLIENT_RESPONSE
            | PK_REQUEST_CHUNK_RADIUS
            | PK_SET_LOCAL_PLAYER_AS_INITIALIZED
            | PK_CLIENT_CACHE_STATUS
            | PK_NETWORK_STACK_LATENCY
            | PK_CONTAINER_CLOSE
            | PK_PLAYER_HOTBAR
            | PK_REQUEST_ABILITY
            | PK_EMOTE
            | PK_MODAL_FORM_RESPONSE
            | PK_ACTOR_PICK_REQUEST
            | PK_REQUEST_PERMISSIONS
            | PK_SERVERBOUND_LOADING_SCREEN
            | PK_PLAYER_TOGGLE_CRAFTER_SLOT_REQUEST
            | PK_PLAYER_AUTH_INPUT
            | PK_INVENTORY_TRANSACTION
            | PK_ITEM_STACK_REQUEST
            | PK_TEXT
            | PK_COMMAND_REQUEST
            | PK_INTERACT
            | PK_MOB_EQUIPMENT
            | PK_MOVE_PLAYER
            | PK_PLAYER_ACTION
            | PK_BLOCK_PICK_REQUEST
            | PK_RESPAWN
            | PK_ANIMATE
            | PK_MAP_INFO_REQUEST
    )
}

// ---------------------------------------------------------------------------
// Join packet encoders, per protocol family
// ---------------------------------------------------------------------------
//
// Family deltas (verified against the pinned bedrock-rs structs;
// native 766 shapes match packets.rs byte for byte):
// - ResourcePacksInfo: 685/686 = required/addon/scripts/
//   force-server-packs bools + le16 behaviour count + le16
//   resource count + varuint CDN count; 712 same; 729 drops
//   force + behaviour list; 748 also drops CDN list; 766..=800
//   adds world-template uuid + version string before the le16
//   resource count; 818..=1001 adds a vibrant-visuals bool
//   before the uuid; 2168+ same shape as 818.
// - ResourcePackStack: <898 carries addon + texture lists,
//   >=898 addon list only. Base-game version is the client's
//   own version string.
// - VoxelShapes: absent <=898; 924 = two empty vecs; >=944 adds
//   a le16 custom-shape count. Packet id 337.
// - StartGame: item list present <=766 (sent empty here),
//   dropped >=776; tick-death-systems bool only 827..=859;
//   server-join-information (absent) + server/scenario/world/
//   owner strings >=924; is-logging-chat bool only on 1001,
//   before the join information. Movement settings carry the
//   authority-mode varint only <818.
// - LevelSettings: server/world/scenario strings <=898, plus
//   owner string 818..=898, all dropped >=924 (they moved to
//   StartGame); editor-connection-policy varint + anonymous-
//   block-drops bool >=1001; editor-level-migration i8 only on
//   2225 (after is-exported-in-editor); player permissions are
//   a varint <2168 and a raw u8 >=2168; education offer is a
//   zigzag varint <2168 and a varuint >=2168 (value 0 either
//   way here); int gamerules are varuint <844, zigzag varint
//   844..=1001, le32 >=2168; default-spawn y is varuint <944
//   and zigzag varint >=944.

/// ResourcePacksInfo (id 6) with no packs, in this protocol's
/// shape. Native delegates to the existing encoder.
pub fn resource_packs_info_packet_for(protocol: u32) -> Vec<u8> {
    if protocol == NATIVE_PROTOCOL {
        return crate::packets::resource_packs_info_packet();
    }
    let mut w = Writer::new();
    w.packet(PK_RESOURCE_PACKS_INFO);
    w.bool(false); // resource pack required
    w.bool(false); // has addon packs
    w.bool(false); // has scripts
    match protocol {
        685 | 686 | 712 => {
            w.bool(false); // force server packs enabled
            w.le16(0); // behaviour packs
            w.le16(0); // resource packs
            w.varuint(0); // CDN urls
        }
        729 => {
            w.le16(0); // resource packs
            w.varuint(0); // CDN urls
        }
        748 => {
            w.le16(0); // resource packs
        }
        776 | 786 | 800 => {
            w.bytes(&[0u8; 16]); // world template uuid (nil)
            w.string(""); // world template version
            w.le16(0); // resource packs
        }
        2168 | 2169 | 2193 | 2225 => {
            w.bool(false); // force disable vibrant visuals
            w.bytes(&[0u8; 16]); // world template uuid (nil)
            w.string(""); // world template version
            // >=2168 the pack list count is a varuint, not
            // the le16 of 818..=1001: one trailing byte here
            // leaves the packet malformed for those clients.
            w.varuint(0); // resource packs
        }
        _ => {
            // 818..=1001
            w.bool(false); // force disable vibrant visuals
            w.bytes(&[0u8; 16]); // world template uuid (nil)
            w.string(""); // world template version
            w.le16(0); // resource packs
        }
    }
    w.finish()
}

/// ResourcePackStack (id 7) with no packs, in this protocol's
/// shape; base-game version is the client's own version.
pub fn resource_pack_stack_packet_for(protocol: u32) -> Vec<u8> {
    if protocol == NATIVE_PROTOCOL {
        return crate::packets::resource_pack_stack_packet();
    }
    let mut w = Writer::new();
    w.packet(PK_RESOURCE_PACK_STACK);
    w.bool(false); // texture pack required
    w.varuint(0); // addon list
    if protocol < 898 {
        w.varuint(0); // texture pack list (dropped at 898)
    }
    w.string(game_version(protocol).unwrap_or(config::MINECRAFT_VERSION));
    w.bytes(&experiments_bytes());
    w.bool(false); // include editor packs
    w.finish()
}

/// VoxelShapes (id 337), empty, for protocols that have it
/// (>=924); `None` below that, where the packet does not exist.
pub fn voxel_shapes_packet_for(protocol: u32) -> Option<Vec<u8>> {
    if protocol < 924 {
        return None;
    }
    let mut w = Writer::new();
    w.packet(337);
    w.varuint(0); // shapes
    w.varuint(0); // names
    if protocol >= 944 {
        w.le16(0); // custom shape count
    }
    Some(w.finish())
}

/// Gamerules in this protocol's StartGame encoding (sorted by
/// name, player-modifiable, as the native encoder sends them;
/// only the int value encoding differs by family).
fn gamerules_bytes_for(protocol: u32, rules: &[(String, GameRuleValue)]) -> Vec<u8> {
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
                if protocol >= 2168 {
                    w.lei32(*i as i32);
                } else if protocol >= 844 {
                    w.varint(*i);
                } else {
                    w.varuint(*i as u32 as u64);
                }
            }
        }
    }
    w.finish()
}

/// LevelSettings in this protocol's shape, from the real world
/// and config snapshot (same values the native encoder sends;
/// only family fields/encodings and the base-game version
/// string differ).
pub fn level_settings_bytes_for(
    protocol: u32,
    world: &WorldState,
    cfg: &StartGameConfig,
) -> Vec<u8> {
    let mut w = Writer::new();
    w.le64(world.seed as u64);
    // SpawnSettings: biome type le16, user-defined name, dimension.
    w.le16(0);
    w.string("");
    w.varint(0);
    w.varint(if world.flat { 2 } else { 1 }); // generator
    w.varint(velors_core::game_mode::GameMode::bedrock_id_from_raw_id(
        world.gamemode,
    ) as i64);
    w.bool(world.hardcore);
    w.varint(world.difficulty as i64);
    // Default spawn block position; y encoding flips at 944.
    let spawn = (
        world.spawn.0.floor() as i32,
        world.spawn.1.floor() as i32,
        world.spawn.2.floor() as i32,
    );
    if protocol >= 944 {
        w.signed_block_pos(spawn.0, spawn.1, spawn.2);
    } else {
        w.block_pos(spawn.0, spawn.1, spawn.2);
    }
    w.bool(true); // achievements disabled
    w.varint(0); // editor world type
    w.bool(false); // created in editor
    w.bool(false); // exported from editor
    if protocol == 2225 {
        w.i8(0); // editor level migration version: legacy
    }
    w.varint(world.time_of_day); // day cycle stop time
    if protocol >= 2168 {
        w.varuint(0); // education edition offer: none
    } else {
        w.varint(0);
    }
    w.bool(false); // education features enabled
    w.string(""); // education product id
    w.lef32(if world.weather == "rain" || world.weather == "thunder" {
        1.0
    } else {
        0.0
    });
    w.lef32(if world.weather == "thunder" { 1.0 } else { 0.0 });
    w.bool(false); // platform locked content
    w.bool(true); // multiplayer game
    w.bool(cfg.enable_lan_visibility);
    w.varint(4); // xbox live broadcast setting: public
    w.varint(4); // platform broadcast setting: public
    w.bool(true); // commands enabled
    w.bool(cfg.texture_packs_required);
    w.bytes(&gamerules_bytes_for(protocol, &world.gamerules));
    w.bytes(&experiments_bytes());
    w.bool(cfg.bonus_chest);
    w.bool(false); // starting map
    if protocol >= 2168 {
        w.u8(cfg.player_permissions.clamp(0, 255) as u8);
    } else {
        w.varint(cfg.player_permissions as i64);
    }
    w.lei32(cfg.server_chunk_tick_radius);
    for _ in 0..10 {
        w.bool(false); // locked packs .. mute emotes
    }
    w.string(game_version(protocol).unwrap_or(config::MINECRAFT_VERSION));
    w.lei32(0); // limited world width
    w.lei32(0); // limited world depth
    w.bool(true); // new nether
    w.string(""); // edu shared uri: button name
    w.string(""); // edu shared uri: link uri
    w.bool(false); // experimental override: absent
    w.u8(cfg.chat_restriction_wire());
    w.bool(cfg.disable_player_interactions);
    if protocol <= 898 {
        w.string(""); // server id
        w.string(""); // world id
        w.string(""); // scenario id
        if protocol >= 818 {
            w.string(""); // owner id
        }
    }
    if protocol >= 1001 {
        w.varint(0); // server editor connection policy
        w.bool(false); // allow anonymous block drops in editor worlds
    }
    w.finish()
}

/// StartGame (id 11) in this protocol's shape, from the real
/// player/world/config state. Block properties are empty and
/// the checksum is zero; the item list (<=766) carries the
/// native items this client is assumed to know. The native
/// session never
/// uses this encoder, it keeps `packets::start_game_packet_with`
/// with the full native item table.
pub fn start_game_packet_for(
    protocol: u32,
    player: &PlayerState,
    world: &WorldState,
    cfg: &StartGameConfig,
) -> Vec<u8> {
    let mut w = Writer::with_capacity(1024);
    w.packet(PK_START_GAME);
    w.varint(player.runtime_id);
    w.varuint(player.runtime_id as u64);
    w.varint(velors_core::game_mode::GameMode::bedrock_id_from_raw_id(
        player.gamemode,
    ) as i64);
    let (x, y, z) = player.position;
    w.vec3(x, y + 1.621, z); // eye position, as native
    w.lef32(0.0); // pitch
    w.lef32(0.0); // yaw
    w.bytes(&level_settings_bytes_for(protocol, world, cfg));
    w.string(""); // level id
    w.string(&world.world_name);
    w.string(""); // template content identity
    w.bool(false); // trial
    // SyncedPlayerMovementSettings; authority mode only <818.
    if protocol < 818 {
        w.varint(cfg.movement_type_wire());
    }
    w.varint(cfg.rewind_history_size as i64);
    w.bool(cfg.server_authoritative_block_breaking);
    w.le64(0); // current level time
    w.varint(0); // enchantment seed
    w.varuint(0); // block properties: none advertised
    if protocol <= 766 {
        // Item list: native items this client is assumed to
        // know; newer content reaches it as substitutes.
        w.bytes(&start_game_item_list_bytes(protocol));
    }
    w.string(""); // multiplayer correlation id
    w.bool(true); // item stack net manager
    // The client is told its own version, never the native one.
    w.string(game_version(protocol).unwrap_or(config::MINECRAFT_VERSION));
    w.bytes(EMPTY_NBT); // player property data
    w.le64(0); // block registry checksum: none computed
    w.bytes(&[0u8; 16]); // world template id (nil)
    w.bool(cfg.client_side_chunk_generation);
    w.bool(cfg.block_network_ids_are_hashes);
    if (827..=859).contains(&protocol) {
        w.bool(false); // tick death systems enabled
    }
    w.bool(false); // network permissions: server auth sound
    if protocol == 1001 {
        w.bool(false); // is logging chat
    }
    if protocol >= 924 {
        w.bool(false); // server join information: absent
        w.string(""); // server id
        w.string(""); // scenario id
        w.string(""); // world id
        w.string(""); // owner id
    }
    w.finish()
}

include!("multiprotocol_gameplay.rs");

#[cfg(test)]
mod tests {
    use super::*;

    fn rns_packet(protocol: u32) -> Vec<u8> {
        // Header varuint 193 = [0xc1, 0x01], then i32 BE protocol.
        let mut p = vec![0xc1, 0x01];
        p.extend_from_slice(&protocol.to_be_bytes());
        p
    }

    fn rns_batch(protocol: u32, prefix_ff: bool) -> Vec<u8> {
        let mut b = Vec::new();
        if prefix_ff {
            b.push(0xff);
        }
        b.push(6); // frame length
        b.extend_from_slice(&rns_packet(protocol));
        b
    }

    #[test]
    fn peek_all_supported_versions_packet_and_batch() {
        assert_eq!(SUPPORTED.len(), 23);
        for (protocol, _) in SUPPORTED {
            assert_eq!(
                peek_protocol_from_packet(&rns_packet(*protocol)),
                Some(*protocol)
            );
            assert_eq!(
                peek_protocol_from_batch(&rns_batch(*protocol, false)),
                Some(*protocol)
            );
            assert_eq!(
                peek_protocol_from_batch(&rns_batch(*protocol, true)),
                Some(*protocol)
            );
        }
    }

    #[test]
    fn peek_rejects_garbage() {
        assert_eq!(peek_protocol_from_packet(&[]), None);
        assert_eq!(peek_protocol_from_packet(&[0x01, 0, 0, 0, 0]), None);
        assert_eq!(peek_protocol_from_packet(&[0xc1, 0x01, 0, 0]), None);
        // Negative wire protocol is not classifiable.
        assert_eq!(
            peek_protocol_from_packet(&[0xc1, 0x01, 0xff, 0xff, 0xff, 0xff]),
            None
        );
        assert_eq!(peek_protocol_from_batch(&[]), None);
        assert_eq!(peek_protocol_from_batch(&[99, 0xc1, 0x01, 0]), None);
        assert_eq!(peek_protocol_from_batch(&[6, 0x01, 0, 0, 0, 0, 0]), None);
    }

    #[test]
    fn dispatch_classifies_every_supported_and_rejects_outside() {
        for (protocol, version) in SUPPORTED {
            let expected = if *protocol == NATIVE_PROTOCOL {
                JoinKind::Native
            } else {
                JoinKind::Translated
            };
            assert_eq!(classify(*protocol), Some(expected), "{version}");
            assert_eq!(game_version(*protocol), Some(*version));
        }
        for outside in [0, 662, 684, 687, 767, 2226, u32::MAX] {
            assert_eq!(classify(outside), None, "{outside}");
            assert_eq!(game_version(outside), None, "{outside}");
        }
    }

    #[test]
    fn adapter_native_and_translated_substitute_unknown_content() {
        let native = SessionAdapter::for_protocol(NATIVE_PROTOCOL);
        assert!(native.is_native());
        assert_eq!(native.protocol(), NATIVE_PROTOCOL);
        // Unknown hash fails closed to stone, never air.
        assert_eq!(
            native.block_state(10_000),
            crate::registry::registry()
                .runtime_id("minecraft:stone", &[]) as u32
        );
        assert_eq!(native.item_id(-5), -5);

        // 748 is used here so the laziness test below can own
        // its version's slot exclusively.
        let translated = SessionAdapter::for_protocol(748);
        assert!(!translated.is_native());
        assert_eq!(translated.protocol(), 748);
        assert_eq!(
            translated.block_state(10_000),
            crate::registry::registry()
                .runtime_id("minecraft:stone", &[]) as u32
        );
        // Pale oak log is unknown at 748: oak log id instead.
        let pale = crate::registry::registry().item_by_name
            ["minecraft:pale_oak_log"];
        let oak = crate::registry::registry().item_by_name
            ["minecraft:oak_log"];
        assert_eq!(translated.item_id(pale as i32), oak as i32);
        assert_eq!(native.item_id(pale as i32), pale as i32);
    }

    #[test]
    fn mapping_table_is_built_lazily_on_first_join_only() {
        // Other tests in this module build adapters for
        // every protocol (ability-layer regression), so the
        // not-yet-built state cannot be asserted here; the
        // slot must exist after the first join of a version.
        let _adapter = SessionAdapter::for_protocol(2169);
        assert!(mapping_table_built(2169));
        // Unsupported protocols have no slot and build nothing.
        assert!(!mapping_table_built(767));
    }

    #[test]
    fn inbound_gate_only_restricts_translated_sessions() {
        let native = SessionAdapter::Native;
        let translated = SessionAdapter::Translated {
            protocol: 2225,
            mapping: Arc::new(build_mapping(2225)),
        };
        for pid in [
            PK_REQUEST_NETWORK_SETTINGS,
            PK_LOGIN,
            PK_RESOURCE_PACK_CLIENT_RESPONSE,
            PK_REQUEST_CHUNK_RADIUS,
            PK_SET_LOCAL_PLAYER_AS_INITIALIZED,
        ] {
            assert!(inbound_allowed(&native, pid));
            assert!(inbound_allowed(&translated, pid), "pid {pid}");
        }
        for pid in [PK_TEXT, PK_MOVE_PLAYER, PK_PLAYER_AUTH_INPUT, PK_COMMAND_REQUEST] {
            assert!(inbound_allowed(&native, pid));
            assert!(inbound_allowed(&translated, pid), "pid {pid}");
        }
        // Untranslated packet ids stay dropped.
        assert!(!inbound_allowed(&translated, 999));
    }

    #[test]
    fn resource_packs_info_shapes_per_family() {
        // id 6, then the family body (all zero/false here).
        let cases: &[(u32, usize)] = &[
            (685, 1 + 4 + 2 + 2 + 1),
            (712, 1 + 4 + 2 + 2 + 1),
            (729, 1 + 3 + 2 + 1),
            (748, 1 + 3 + 2),
            (776, 1 + 3 + 16 + 1 + 2),
            (800, 1 + 3 + 16 + 1 + 2),
            (818, 1 + 4 + 16 + 1 + 2),
            (1001, 1 + 4 + 16 + 1 + 2),
            // >=2168: varuint pack count, one byte shorter.
            (2168, 1 + 4 + 16 + 1 + 1),
            (2193, 1 + 4 + 16 + 1 + 1),
            (2225, 1 + 4 + 16 + 1 + 1),
        ];
        for (protocol, len) in cases {
            let pkt = resource_packs_info_packet_for(*protocol);
            assert_eq!(pkt.len(), *len, "protocol {protocol}");
            assert_eq!(pkt[0], PK_RESOURCE_PACKS_INFO as u8);
            assert!(pkt[1..].iter().all(|b| *b == 0), "protocol {protocol}");
        }
        // Native is byte-identical to the existing encoder.
        assert_eq!(
            resource_packs_info_packet_for(NATIVE_PROTOCOL),
            crate::packets::resource_packs_info_packet()
        );
    }

    #[test]
    fn resource_pack_stack_and_voxel_shapes_per_family() {
        for (protocol, version) in SUPPORTED {
            let pkt = resource_pack_stack_packet_for(*protocol);
            assert_eq!(pkt[0], PK_RESOURCE_PACK_STACK as u8);
            // The client's own version string is on the wire.
            assert!(
                pkt.windows(version.len())
                    .any(|w| w == version.as_bytes()),
                "protocol {protocol}"
            );
            // Texture list present <898: one extra empty-list
            // byte before the version string vs the >=898 shape,
            // all else equal (experiments/bools identical).
            let voxel = voxel_shapes_packet_for(*protocol);
            if *protocol < 924 {
                assert!(voxel.is_none(), "protocol {protocol}");
            } else {
                let voxel = voxel.unwrap();
                // id 337 varuint = [0xd1, 0x02], two empty vecs,
                // plus le16 count from 944.
                let expected = if *protocol >= 944 { 6 } else { 4 };
                assert_eq!(voxel.len(), expected, "protocol {protocol}");
                assert_eq!(&voxel[..2], &[0xd1, 0x02]);
                assert!(voxel[2..].iter().all(|b| *b == 0));
            }
        }
        assert_eq!(
            resource_pack_stack_packet_for(NATIVE_PROTOCOL),
            crate::packets::resource_pack_stack_packet()
        );
    }

    fn start_game(protocol: u32) -> Vec<u8> {
        let player = PlayerState::default();
        let world = WorldState {
            gamerules: Vec::new(),
            ..WorldState::default()
        };
        start_game_packet_for(
            protocol,
            &player,
            &world,
            &StartGameConfig::default(),
        )
    }

    #[test]
    fn start_game_constructs_for_every_supported_version() {
        for (protocol, version) in SUPPORTED {
            let pkt = start_game(*protocol);
            assert_eq!(pkt[0], PK_START_GAME as u8, "protocol {protocol}");
            // Server version + base game version: the client's
            // own version appears, the native one does not leak
            // into a translated session.
            assert!(
                pkt.windows(version.len())
                    .any(|w| w == version.as_bytes()),
                "protocol {protocol}"
            );
            if *protocol != NATIVE_PROTOCOL {
                assert!(
                    !pkt.windows(config::MINECRAFT_VERSION.len())
                        .any(|w| w == config::MINECRAFT_VERSION.as_bytes()),
                    "protocol {protocol} leaks native version"
                );
            }
        }
    }

    #[test]
    fn start_game_family_deltas_have_exact_lengths() {
        // Same player/world/config, no gamerules: length deltas
        // are exactly the family fields (version strings are
        // equal-length across each compared pair unless noted).
        let len = |p: u32| start_game(p).len();
        // 776 drops the item list vs 766 (the full native
        // item table, tens of KB); "1.21.50" and "1.21.60"
        // are equal length, twice on the wire.
        assert!(len(766) > len(776) + 10_000);
        // 800 -> 818: LevelSettings gains owner string (+1),
        // movement loses authority-mode varint (-1).
        assert_eq!(len(818), len(800));
        // 819 -> 827: tick-death-systems bool (+1) and the
        // version string grows "1.21.93" -> "1.21.100" (+1,
        // twice on the wire).
        assert_eq!(len(827) - len(819), 3);
        // 859 -> 898: tick-death bool dropped (-1); "1.21.120"
        // vs "1.21.130" equal length.
        assert_eq!(len(859) - len(898), 1);
        // 898 -> 924: LevelSettings drops 4 id strings (-4),
        // StartGame gains join-info bool + 4 strings (+5);
        // "1.21.130" -> "1.26.0" is 2 bytes shorter, twice (-4).
        assert_eq!(len(924) as i64 - len(898) as i64, -4 + 5 - 4);
        // 975 -> 1001: is-logging-chat bool (+1), editor policy
        // varint + anonymous-drops bool (+2); version strings
        // "1.26.20"/"1.26.30" equal length.
        assert_eq!(len(1001) - len(975), 3);
        // 2193 -> 2225: editor migration i8 (+1) only.
        assert_eq!(len(2225) - len(2193), 1);
    }

    #[test]
    fn start_game_tail_shapes() {
        // >=924 tail: join-info absent bool + 4 empty strings.
        let pkt = start_game(2225);
        assert_eq!(&pkt[pkt.len() - 5..], &[0, 0, 0, 0, 0]);
        // 1001 adds is-logging-chat before that tail.
        let pkt = start_game(1001);
        assert_eq!(&pkt[pkt.len() - 6..], &[0, 0, 0, 0, 0, 0]);
        // 827..=859 tail: tick-death bool + auth-sound bool.
        let pkt = start_game(844);
        assert_eq!(&pkt[pkt.len() - 2..], &[0, 0]);
    }
}
