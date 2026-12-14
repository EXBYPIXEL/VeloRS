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
//!   StartGame, +1.62 in MovePlayer / CorrectPlayerMovePrediction).
//!   AddPlayer / AddActor / AddItemActor / MoveActorAbsolute are
//!   feet-based (plus the per-type offset in [`entity_wire_y_offset`]);
//!   sending feet+1.621 there made mobs float ~1.6 blocks.

use crate::codec::{Reader, Writer, EMPTY_NBT};
use crate::config;
use crate::registry::{actor_identifiers_nbt, biome_definitions_nbt, registry};
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::OnceLock;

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
    pub const PK_CRAFTING_DATA: u64 = 0x34;
    pub const PK_LEVEL_CHUNK: u64 = 0x3A;
    pub const PK_SET_DIFFICULTY: u64 = 0x3C;
    pub const PK_CHANGE_DIMENSION: u64 = 0x3D;
    pub const PK_SET_PLAYER_GAME_TYPE: u64 = 0x3E;
    pub const PK_PLAYER_LIST: u64 = 0x3F;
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
    // ActorEvent is defined out of order in Python (after AddActor).
    pub const PK_ACTOR_EVENT: u64 = 0x1B;
}
pub use ids::*;

// ---------------------------------------------------------------------------
// Plain data structs (no server/session dependency)
// ---------------------------------------------------------------------------

pub type Vec3 = (f32, f32, f32);
pub type BlockPos = (i32, i32, i32);
pub type ParseResult<T> = Result<T, String>;

#[derive(Clone, Debug, PartialEq)]
pub struct ItemStack {
    pub name: String,
    pub count: i32,
    pub meta: u32,
    pub stack_id: i64,
}

impl ItemStack {
    /// Like Python make_stack: fresh stack id from the global counter.
    pub fn new(name: impl Into<String>, count: i32, meta: u32) -> Self {
        Self { name: name.into(), count, meta, stack_id: new_stack_id() }
    }
    pub fn with_id(name: impl Into<String>, count: i32, meta: u32, stack_id: i64) -> Self {
        Self { name: name.into(), count, meta, stack_id }
    }
    pub fn clone_count(&self, count: i32) -> Self {
        let mut s = self.clone();
        s.count = count;
        s
    }
    pub fn same_item(&self, other: &ItemStack) -> bool {
        self.name == other.name && self.meta == other.meta
    }
    pub fn numeric_id(&self) -> i16 {
        registry().item_by_name.get(&self.name).copied().unwrap_or(0)
    }
}

static NEXT_STACK_ID: AtomicI64 = AtomicI64::new(1);
pub fn new_stack_id() -> i64 {
    NEXT_STACK_ID.fetch_add(1, Ordering::Relaxed)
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
    pub hunger: f32,
    pub saturation: f32,
    pub exhaustion: f32,
    pub xp_total: i64,
    /// effect name -> amplifier (Python session.effects values[0]).
    pub effects: HashMap<String, i32>,
    /// attribute overrides by short name ("movement_speed", "max_health", ...)
    pub attr_overrides: HashMap<String, f32>,
    pub build_platform: i32,
    pub skin: SkinClaims,
    pub last_auth_tick: u64,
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
            op: true,
            selected_slot: 0,
            inventory: vec![None; 36],
            armor: vec![None; 4],
            offhand: vec![None; 1],
            cursor: None,
            crafting: vec![None; 4],
            health: 20.0,
            hunger: 20.0,
            saturation: 5.0,
            exhaustion: 0.0,
            xp_total: 0,
            effects: HashMap::new(),
            attr_overrides: HashMap::new(),
            build_platform: 0,
            skin: SkinClaims::default(),
            last_auth_tick: 0,
        }
    }
}

impl PlayerState {
    pub fn held_item(&self) -> Option<&ItemStack> {
        self.inventory.get(self.selected_slot % 9).and_then(|s| s.as_ref())
    }
    pub fn effect_level(&self, name: &str) -> i32 {
        self.effects.get(name).map(|a| a + 1).unwrap_or(0)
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

/// Python DEFAULT_GAMERULES.
pub fn default_gamerules() -> Vec<(String, GameRuleValue)> {
    use GameRuleValue::*;
    [
        ("commandblockoutput", Bool(true)), ("dodaylightcycle", Bool(true)),
        ("doentitydrops", Bool(true)), ("dofiretick", Bool(true)),
        ("doimmediaterespawn", Bool(false)), ("doinsomnia", Bool(true)),
        ("domobloot", Bool(true)), ("domobspawning", Bool(true)),
        ("dotiledrops", Bool(true)), ("doweathercycle", Bool(true)),
        ("drowningdamage", Bool(true)), ("falldamage", Bool(true)),
        ("firedamage", Bool(true)), ("freezedamage", Bool(true)),
        ("keepinventory", Bool(false)), ("mobgriefing", Bool(true)),
        ("naturalregeneration", Bool(true)), ("pvp", Bool(true)),
        ("respawnblocksexplode", Bool(true)), ("sendcommandfeedback", Bool(true)),
        ("showcoordinates", Bool(false)), ("showdeathmessages", Bool(true)),
        ("tntexplodes", Bool(true)), ("randomtickspeed", Int(1)),
        ("spawnradius", Int(5)), ("maxcommandchainlength", Int(65536)),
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
    pub software_version: String,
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
            software_version: "velors".into(),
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

pub fn max_stack_size(name: &str) -> i32 {
    let short = name.rsplit(':').next().unwrap_or(name);
    if let Some(s) = registry().item_stack_sizes.get(short) {
        return *s;
    }
    if name.ends_with("_sign") || name.ends_with("_banner") {
        return 16;
    }
    64
}

fn item_to_block_name(item_name: &str) -> Option<String> {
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
        return Some(b.to_string());
    }
    let short = item_name.rsplit(':').next().unwrap_or(item_name);
    if let Some(rest) = short.strip_prefix("item.") {
        let cand = format!("minecraft:{}", rest);
        return if registry().blocks.contains_key(&cand) { Some(cand) } else { None };
    }
    if short.ends_with("_sign") && !short.contains("hanging")
        && !short.ends_with("_standing_sign") && !short.ends_with("_wall_sign")
    {
        let cand = format!("minecraft:{}_standing_sign", &short[..short.len() - 5]);
        return if registry().blocks.contains_key(&cand) { Some(cand) } else { None };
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
        return Some(item_name.to_string());
    }
    None
}

pub fn is_placeable_item(item_name: &str) -> bool {
    item_to_block_name(item_name).is_some()
}

pub fn is_block_item(name: &str) -> bool {
    if item_to_block_name(name).is_none() {
        return false;
    }
    !matches!(
        name,
        "minecraft:redstone" | "minecraft:wheat_seeds" | "minecraft:beetroot_seeds"
            | "minecraft:carrot" | "minecraft:potato" | "minecraft:melon_seeds"
            | "minecraft:pumpkin_seeds" | "minecraft:string"
            | "minecraft:water_bucket" | "minecraft:lava_bucket"
            | "minecraft:powder_snow_bucket" | "minecraft:cocoa_beans"
            | "minecraft:sweet_berries" | "minecraft:glow_berries"
            | "minecraft:sugar_cane" | "minecraft:torchflower_seeds"
            | "minecraft:pitcher_pod"
    )
}

pub fn block_runtime_id_for_item(name: &str) -> i32 {
    if !is_block_item(name) {
        return 0;
    }
    match item_to_block_name(name) {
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
fn write_stack_extra(w: &mut Writer, stack: &ItemStack) {
    if stack.name == "minecraft:shield" {
        let mut extra = EMPTY_EXTRA_DATA.to_vec();
        extra.extend_from_slice(&0i64.to_le_bytes());
        write_byte_string(w, &extra);
    } else {
        write_byte_string(w, &EMPTY_EXTRA_DATA);
    }
}

fn write_item_wrapper(w: &mut Writer, stack: Option<&ItemStack>) {
    let s = match stack {
        Some(s) if s.count > 0 => s,
        _ => {
            w.varint(0);
            return;
        }
    };
    w.varint(s.numeric_id() as i64);
    w.le16(s.count.min(0xFFFF) as u16);
    w.varuint(s.meta as u64);
    w.bool(s.stack_id != 0);
    if s.stack_id != 0 {
        w.varint(s.stack_id);
    }
    w.varint(block_runtime_id_for_item(&s.name) as i64);
    write_stack_extra(w, s);
}

/// ItemStackWrapper bytes (InventoryContent/Slot, MobEquipment, ...).
pub fn item_wrapper_bytes(stack: Option<&ItemStack>) -> Vec<u8> {
    let mut w = Writer::new();
    write_item_wrapper(&mut w, stack);
    w.finish()
}

fn write_item_descriptor(w: &mut Writer, stack: Option<&ItemStack>) {
    let s = match stack {
        Some(s) if s.count > 0 => s,
        _ => {
            w.lei16(0);
            w.le16(0);
            w.varuint(0);
            w.bool(false);
            w.varuint(0);
            write_byte_string(w, &EMPTY_EXTRA_DATA);
            return;
        }
    };
    w.lei16(s.numeric_id());
    w.le16(s.count.min(0xFFFF) as u16);
    w.varuint(s.meta as u64);
    w.bool(s.stack_id != 0);
    if s.stack_id != 0 {
        w.varint(s.stack_id);
    }
    w.varuint(block_runtime_id_for_item(&s.name) as u32 as u64);
    write_stack_extra(w, s);
}

/// NetworkItemStackDescriptor bytes (InventoryTransaction actions).
pub fn item_descriptor_bytes(stack: Option<&ItemStack>) -> Vec<u8> {
    let mut w = Writer::new();
    write_item_descriptor(&mut w, stack);
    w.finish()
}

/// Plain stack without stack id (creative entries / results).
fn write_plain_stack(w: &mut Writer, stack: Option<&ItemStack>) {
    let s = match stack {
        Some(s) if s.count > 0 => s,
        _ => {
            w.varint(0);
            return;
        }
    };
    w.varint(s.numeric_id() as i64);
    w.le16(s.count.min(0xFFFF) as u16);
    w.varuint(s.meta as u64);
    w.varint(block_runtime_id_for_item(&s.name) as i64);
    write_stack_extra(w, s);
}

// ---------------------------------------------------------------------------
// Builders: login / spawn sequence
// ---------------------------------------------------------------------------

fn pkt(pid: u64) -> Writer {
    let mut w = Writer::new();
    w.packet(pid);
    w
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
                w.varuint(*i as u64);
            }
        }
    }
    w.finish()
}

pub fn level_settings_bytes(world: &WorldState) -> Vec<u8> {
    let mut w = Writer::new();
    w.le64(world.seed as u64);
    w.le16(0);
    w.string("");
    w.varint(0); // spawn settings
    w.varint(if world.flat { 2 } else { 1 }); // generator
    w.varint(world.gamemode as i64);
    w.bool(world.hardcore); // hardcore
    w.varint(world.difficulty as i64);
    w.block_pos(world.spawn.0 as i32, world.spawn.1 as i32, world.spawn.2 as i32);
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
    w.bool(true);
    w.bool(true); // multiplayer / LAN broadcast
    w.varint(4);
    w.varint(4); // broadcast modes: public
    w.bool(true); // commands enabled
    w.bool(true); // texture packs required
    w.bytes(&gamerules_bytes(&world.gamerules, true));
    w.bytes(&experiments_bytes());
    w.bool(false);
    w.bool(false); // bonus chest / start with map
    w.varint(1); // default permission: member
    w.lei32(4); // server chunk tick radius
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
    w.u8(0); // chat restriction level
    w.bool(false); // disable player interactions
    w.string("");
    w.string("");
    w.string(""); // server/world/scenario identifiers
    w.finish()
}

pub fn start_game_packet(player: &PlayerState, world: &WorldState) -> Vec<u8> {
    let mut w = Writer::with_capacity(48_000);
    w.packet(PK_START_GAME);
    w.varint(player.runtime_id);
    w.varuint(player.runtime_id as u64);
    w.varint(player.gamemode as i64);
    let (x, y, z) = player.position;
    w.vec3(x, y + 1.621, z); // eye position
    w.lef32(0.0);
    w.lef32(0.0); // pitch, yaw
    w.bytes(&level_settings_bytes(world));
    w.string(""); // level id
    w.string(&world.world_name);
    w.string(""); // premium template id
    w.bool(false); // trial
    w.varint(0);
    w.varint(0);
    w.bool(true); // movement: legacy client-auth, rewind 0, auth block breaking
    w.le64(0); // current tick
    w.varint(0); // enchantment seed
    w.varuint(0); // block palette (vanilla)
    w.bytes(&registry().item_table_bytes());
    w.string(""); // multiplayer correlation id
    w.bool(true); // new inventory system
    w.string(&world.software_version);
    w.bytes(EMPTY_NBT); // player actor properties
    w.le64(0); // block palette checksum
    w.bytes(&[0u8; 16]); // world template id (NIL_UUID)
    w.bool(false); // client-side chunk gen
    w.bool(true); // block network ids are hashes
    w.bool(false); // network permissions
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
// - Ingredient metadata is sent as exact 0, not the 32767 wildcard
//   vanilla uses for meta-variant ingredients; our recipe model is
//   name-based, so meta-variant ingredients would not match client
//   side. Outputs keep crafting::Stack.meta (0 today, so e.g. dyed
//   bed/banner recipes show the meta-0 variant in the recipe book).
// - assume-symmetry = true for every shaped recipe (vanilla recipe
//   JSON default; also matches match_grid's horizontal mirroring).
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
        _ => None,
    }
}

/// One ItemDescriptorCount. None = invalid/empty descriptor.
fn write_recipe_descriptor(w: &mut Writer, name: Option<&str>, count: i32) {
    match name.and_then(recipe_item_id) {
        Some(id) => {
            w.u8(1); // ItemDescriptorDefault
            w.lei16(id);
            w.lei16(0); // metadata (exact; see risk note above)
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
            let cells: i32 = r.inputs.iter().map(|(_, c)| *c).sum();
            (1..=9).contains(&cells)
                && r.inputs
                    .iter()
                    .all(|(n, c)| *c > 0 && recipe_item_id(n).is_some())
        }
        Stonecutting | Smelting | Blasting | Smoking | Campfire => {
            r.inputs.len() == 1 && recipe_item_id(&r.inputs[0].0).is_some()
        }
        Smithing => {
            r.inputs.len() == 3
                && r.inputs.iter().all(|(n, _)| recipe_item_id(n).is_some())
        }
    }
}

static CRAFTING_PACKET: OnceLock<(Vec<u8>, usize, usize)> = OnceLock::new();

fn crafting_data_cached() -> &'static (Vec<u8>, usize, usize) {
    use crate::crafting::RecipeKind::*;
    CRAFTING_PACKET.get_or_init(|| {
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
        (w.finish(), encodable.len(), skipped)
    })
}

/// Full CraftingData packet with every encodable recipe from
/// `crate::crafting` (shaped/shapeless/stonecutting/furnace-family/
/// smithing). Cached; see the encoding/risk notes above.
/// NOTE: server.rs still sends `crafting_data_empty_packet()` in the
/// spawn burst — the integrator should switch it to this packet.
pub fn crafting_data_packet() -> Vec<u8> {
    crafting_data_cached().0.clone()
}

/// (recipes encoded in `crafting_data_packet`, recipes skipped because
/// a name is missing from the registry or the shape cannot be sent).
pub fn crafting_data_stats() -> (usize, usize) {
    let (_, encoded, skipped) = crafting_data_cached();
    (*encoded, *skipped)
}

/// UpdateAdventureSettings as sent in the pre-spawn burst.
#[derive(Clone, Copy, Debug)]
pub struct AdventureSettings {
    pub no_pvp: bool,
    pub no_pvm: bool,
    pub no_mvp: bool,
    pub show_name_tags: bool,
    pub auto_jump: bool,
}
impl Default for AdventureSettings {
    fn default() -> Self {
        Self { no_pvp: false, no_pvm: false, no_mvp: false, show_name_tags: true, auto_jump: true }
    }
}
pub fn update_adventure_settings_packet(s: &AdventureSettings) -> Vec<u8> {
    let mut w = pkt(PK_UPDATE_ADVENTURE_SETTINGS);
    w.bool(s.no_pvp);
    w.bool(s.no_pvm);
    w.bool(s.no_mvp);
    w.bool(s.show_name_tags);
    w.bool(s.auto_jump);
    w.finish()
}

pub fn set_spawn_position_packet(spawn: Vec3) -> Vec<u8> {
    let mut w = pkt(PK_SET_SPAWN_POSITION);
    w.varint(1);
    w.block_pos(spawn.0 as i32, spawn.1 as i32, spawn.2 as i32);
    w.varint(0);
    w.block_pos(spawn.0 as i32, spawn.1 as i32, spawn.2 as i32);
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
    w.varint(time_of_day);
    w.finish()
}

pub fn set_difficulty_packet(difficulty: u64) -> Vec<u8> {
    let mut w = pkt(PK_SET_DIFFICULTY);
    w.varuint(difficulty);
    w.finish()
}

pub fn game_rules_changed_packet(rules: &[(String, GameRuleValue)]) -> Vec<u8> {
    let mut w = pkt(PK_GAME_RULES_CHANGED);
    w.bytes(&gamerules_bytes(rules, false));
    w.finish()
}

pub fn set_player_game_type_packet(mode: i64) -> Vec<u8> {
    let mut w = pkt(PK_SET_PLAYER_GAME_TYPE);
    w.varint(mode);
    w.finish()
}

pub fn update_player_game_type_packet(player: &PlayerState) -> Vec<u8> {
    update_player_game_type_raw(player.gamemode as i64, player.runtime_id)
}
pub fn update_player_game_type_raw(mode: i64, runtime_id: i64) -> Vec<u8> {
    let mut w = pkt(PK_UPDATE_PLAYER_GAME_TYPE);
    w.varint(mode);
    w.varint(runtime_id);
    w.varuint(0);
    w.finish()
}

pub fn chunk_radius_updated_packet(radius: i64) -> Vec<u8> {
    let mut w = pkt(PK_CHUNK_RADIUS_UPDATED);
    w.varint(radius);
    w.finish()
}

pub fn network_chunk_publisher_update_packet(position: Vec3, radius_chunks: i64) -> Vec<u8> {
    let mut w = pkt(PK_NETWORK_CHUNK_PUBLISHER_UPDATE);
    w.signed_block_pos(position.0 as i32, position.1 as i32, position.2 as i32);
    w.varuint((radius_chunks * 16) as u64);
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
    w.varint(event);
    w.vec3(pos.0, pos.1, pos.2);
    w.varint(data);
    w.finish()
}

pub fn update_block_packet(x: i32, y: i32, z: i32, runtime_id: i32) -> Vec<u8> {
    let mut w = pkt(PK_UPDATE_BLOCK);
    w.block_pos(x, y, z);
    w.varuint(runtime_id as u32 as u64);
    w.varuint(3); // flags: neighbors | network
    w.varuint(0); // data layer
    w.finish()
}

pub fn set_health_packet(health: f32) -> Vec<u8> {
    let mut w = pkt(PK_SET_HEALTH);
    w.varint(health as i64);
    w.finish()
}

/// state: 0 searching, 1 ready (client->server), 2 ready (server).
pub fn respawn_packet(player: &PlayerState, state: u8) -> Vec<u8> {
    respawn_raw(player.position, state, player.runtime_id)
}
pub fn respawn_raw(position: Vec3, state: u8, runtime_id: i64) -> Vec<u8> {
    let mut w = pkt(PK_RESPAWN);
    w.vec3(position.0, position.1, position.2);
    w.u8(state);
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
    w.varint(dimension);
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
pub fn xp_level_and_progress(total: i64) -> (i64, f32) {
    let mut total = total.max(0);
    let mut level: i64 = 0;
    loop {
        let need = if level < 16 {
            2 * level + 7
        } else if level < 31 {
            5 * level - 38
        } else {
            9 * level - 158
        };
        if total < need {
            return (level, if need != 0 { total as f32 / need as f32 } else { 0.0 });
        }
        total -= need;
        level += 1;
    }
}

pub fn xp_total_for_level(level: i64) -> i64 {
    let level = level.max(0);
    if level <= 16 {
        level * level + 6 * level
    } else if level <= 31 {
        (2.5 * level as f64 * level as f64 - 40.5 * level as f64 + 360.0) as i64
    } else {
        (4.5 * level as f64 * level as f64 - 162.5 * level as f64 + 2220.0) as i64
    }
}

pub fn movement_attribute_value(player: &PlayerState) -> f32 {
    let base = player.attr_overrides.get("movement_speed").copied().unwrap_or(MOVEMENT_ATTRIBUTE);
    let mut value = base * if player.sprinting { SPRINT_MULTIPLIER } else { 1.0 };
    value *= 1.0 + 0.20 * player.effect_level("speed") as f32;
    value *= (1.0 - 0.15 * player.effect_level("slowness") as f32).max(0.0);
    value
}

pub fn max_health_value(player: &PlayerState) -> f32 {
    player.attr_overrides.get("max_health").copied().unwrap_or(20.0)
        + 4.0 * player.effect_level("health_boost") as f32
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
            ov("attack_damage", 1.0) + 3.0 * player.effect_level("strength") as f32
                - 4.0 * player.effect_level("weakness") as f32,
        ),
        ("minecraft:absorption", 0.0, 3.4e38, 4.0 * player.effect_level("absorption") as f32),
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

pub fn update_abilities_packet(player: &PlayerState) -> Vec<u8> {
    let mode = player.gamemode;
    let creative = mode == 1;
    let spectator = mode == 3;
    let can_interact = !spectator;
    let bool_abilities: [(u32, bool); 17] = [
        (ABILITY_BUILD, mode == 0 || mode == 1),
        (ABILITY_MINE, mode == 0 || mode == 1),
        (ABILITY_DOORS, can_interact),
        (ABILITY_CONTAINERS, can_interact),
        (ABILITY_ATTACK_PLAYERS, can_interact),
        (ABILITY_ATTACK_MOBS, can_interact),
        (ABILITY_OPERATOR, player.op),
        (ABILITY_TELEPORT, player.op),
        (ABILITY_INVULNERABLE, creative || spectator),
        (ABILITY_FLYING, player.flying && (creative || spectator)),
        (ABILITY_ALLOW_FLIGHT, creative || spectator),
        (ABILITY_INFINITE_RESOURCES, creative),
        (ABILITY_LIGHTNING, false),
        (ABILITY_MUTED, false),
        (ABILITY_WORLD_BUILDER, false),
        (ABILITY_NO_CLIP, spectator),
        (ABILITY_PRIVILEGED_BUILDER, false),
    ];
    let player_perm: u8 = if player.op { 2 } else { 1 };
    let command_perm: u8 = if player.op { 1 } else { 0 };
    let mut w = pkt(PK_UPDATE_ABILITIES);
    w.lei64(player.runtime_id);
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
    w.lef32(FLIGHT_SPEED_MULTIPLIER);
    w.lef32(MOVEMENT_ATTRIBUTE);
    w.finish()
}

/// Entity metadata entries (incl. count) for a player. full=true is the
/// PocketMine syncNetworkData set used for the local player.
pub fn entity_metadata_bytes(player: &PlayerState, full: bool) -> Vec<u8> {
    // FLAGS: CAN_SHOW_NAMETAG=14, BREATHING=35, HAS_COLLISION=48,
    // AFFECTED_BY_GRAVITY=49; SNEAKING=1, SPRINTING=3, CAN_FLY=21,
    // INVISIBLE=5 (spectator).
    let mut flags: i64 = (1 << 14) | (1 << 35) | (1i64 << 48) | (1i64 << 49);
    if player.sneaking {
        flags |= 1 << 1;
    }
    if player.sprinting {
        flags |= 1 << 3;
    }
    if player.gamemode == 1 || player.gamemode == 3 {
        flags |= 1 << 21;
    }
    if player.gamemode == 3 {
        flags |= 1 << 5;
    }
    let mut entries: Vec<(u64, u64, Vec<u8>)> = Vec::new();
    let push_varint = |entries: &mut Vec<(u64, u64, Vec<u8>)>, k: u64, t: u64, v: i64| {
        let mut w = Writer::new();
        w.varint(v);
        entries.push((k, t, w.finish()));
    };
    push_varint(&mut entries, 0, 7, flags);
    push_varint(&mut entries, 92, 7, 0);
    if full {
        let f32e = |v: f32| v.to_le_bytes().to_vec();
        let stre = |s: &str| {
            let mut w = Writer::new();
            w.string(s);
            w.finish()
        };
        entries.push((81, 0, vec![0])); // ALWAYS_SHOW_NAMETAG
        entries.push((54, 3, f32e(PLAYER_HEIGHT)));
        entries.push((53, 3, f32e(PLAYER_WIDTH)));
        entries.push((38, 3, f32e(1.0))); // SCALE
        push_varint(&mut entries, 37, 7, -1); // LEAD_HOLDER_EID
        push_varint(&mut entries, 5, 7, -1); // OWNER_EID
        push_varint(&mut entries, 6, 7, 0); // TARGET_EID
        entries.push((4, 4, stre(&player.username))); // NAMETAG
        entries.push((84, 4, stre(""))); // SCORE_TAG
        entries.push((3, 0, vec![0])); // COLOR
        entries.push((7, 1, 400i16.to_le_bytes().to_vec())); // AIR
        entries.push((42, 1, 400i16.to_le_bytes().to_vec())); // MAX_AIR
        entries.push((26, 0, vec![0])); // PLAYER_FLAGS
    }
    let mut w = Writer::new();
    w.varuint(entries.len() as u64);
    for (key, typ, value) in entries {
        w.varuint(key);
        w.varuint(typ);
        w.bytes(&value);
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
fn skin_document(raw: &str) -> Vec<u8> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return trimmed.as_bytes().to_vec();
    }
    let decoded = base64_decode(trimmed);
    if decoded.is_empty() {
        // Not base64 either (e.g. a bare version string): send as-is
        // rather than dropping the field.
        return trimmed.as_bytes().to_vec();
    }
    decoded
}

/// SerializedSkin encoding from login claims, field order matching
/// gophertunnel v1.43 protocol.Skin.Marshal (protocol 766) and
/// PocketMine ClientDataToSkinDataHelper::fromClientData.
/// Fallback skin image: blank 64x64 classic.
pub fn skin_bytes(skin: &SkinClaims) -> Vec<u8> {
    let mut skin_data = base64_decode(&skin.skin_data_b64);
    let (mut skin_w, mut skin_h) = (
        if skin.skin_image_width != 0 { skin.skin_image_width } else { 64 },
        if skin.skin_image_height != 0 { skin.skin_image_height } else { 64 },
    );
    if skin_data.len() as i64 != skin_w as i64 * skin_h as i64 * 4 {
        // Dimensions missing/wrong but pixels present: infer a known
        // skin size instead of blanking the whole texture.
        let inferred = [(64, 64), (64, 32), (128, 128), (128, 64)]
            .into_iter()
            .find(|(w, h)| skin_data.len() == (w * h * 4) as usize);
        match inferred {
            Some((w, h)) => {
                skin_w = w;
                skin_h = h;
            }
            None => {
                skin_w = 64;
                skin_h = 64;
                skin_data = vec![0u8; 64 * 64 * 4];
            }
        }
    }
    let mut cape_data = base64_decode(&skin.cape_data_b64);
    let (mut cape_w, mut cape_h) = (skin.cape_image_width, skin.cape_image_height);
    if cape_data.len() as i64 != cape_w as i64 * cape_h as i64 * 4 {
        cape_w = 0;
        cape_h = 0;
        cape_data = Vec::new();
    }
    fn or<'a>(s: &'a str, d: &'a str) -> &'a str { if s.is_empty() { d } else { s } }
    // Resource patch must be raw JSON naming the geometry; without a
    // usable one the client cannot build the model at all.
    let mut resource_patch = skin_document(&skin.skin_resource_patch);
    if !resource_patch.starts_with(b"{") {
        let geometry = if skin.arm_size == "slim" {
            "geometry.humanoid.customSlim"
        } else {
            "geometry.humanoid.custom"
        };
        resource_patch =
            format!("{{\"geometry\":{{\"default\":\"{}\"}}}}", geometry).into_bytes();
    }
    let animations: Vec<(i32, i32, Vec<u8>, &SkinAnimationClaim)> = skin
        .animations
        .iter()
        .filter_map(|anim| {
            let data = base64_decode(&anim.image_b64);
            if anim.image_width > 0
                && anim.image_height > 0
                && data.len() as i64
                    == anim.image_width as i64 * anim.image_height as i64 * 4
            {
                Some((anim.image_width, anim.image_height, data, anim))
            } else {
                None
            }
        })
        .collect();
    let mut w = Writer::new();
    w.string(or(&skin.skin_id, "Standard_Custom"));
    // PocketMine blanks PlayFabId and FullID when relaying a login
    // skin; echoing the client's values back can make the client
    // treat the entry as a marketplace skin it must re-fetch.
    w.string("");
    write_byte_string(&mut w, &resource_patch);
    skin_image(&mut w, skin_w, skin_h, &skin_data);
    w.lei32(animations.len() as i32);
    for (anim_w, anim_h, data, anim) in &animations {
        skin_image(&mut w, *anim_w, *anim_h, data);
        w.lei32(anim.animation_type);
        w.lef32(anim.frames);
        w.lei32(anim.expression_type);
    }
    skin_image(&mut w, cape_w, cape_h, &cape_data);
    write_byte_string(&mut w, &skin_document(&skin.skin_geometry_data));
    write_byte_string(
        &mut w,
        &skin_document(&skin.skin_geometry_data_engine_version),
    );
    write_byte_string(&mut w, &skin_document(&skin.skin_animation_data));
    w.string(&skin.cape_id);
    w.string(""); // FullID (see PlayFabId note above)
    w.string(or(&skin.arm_size, "wide"));
    w.string(or(&skin.skin_color, "#0"));
    w.lei32(skin.persona_pieces.len() as i32);
    for piece in &skin.persona_pieces {
        w.string(&piece.piece_id);
        w.string(&piece.piece_type);
        w.string(&piece.pack_id);
        w.bool(piece.is_default);
        w.string(&piece.product_id);
    }
    w.lei32(skin.piece_tint_colors.len() as i32);
    for tint in &skin.piece_tint_colors {
        w.string(&tint.piece_type);
        w.lei32(tint.colors.len() as i32);
        for color in &tint.colors {
            w.string(color);
        }
    }
    w.bool(skin.premium_skin);
    w.bool(skin.persona_skin);
    w.bool(skin.cape_on_classic_skin);
    w.bool(true); // PrimaryUser (PocketMine relays login skins as such)
    // OverrideAppearance: always true for a relayed login skin.
    // With false the client rejects the PlayerList skin and keeps
    // its locally equipped one (gophertunnel protocol.Skin), which
    // is exactly the "skin appears after pause" symptom; some
    // clients also send OverrideSkin=false in login claims.
    w.bool(true);
    w.finish()
}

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

/// stacks: window 0 = main inventory, 120 = armor, 119 = offhand.
pub fn inventory_content_packet(
    window_id: u64,
    stacks: &[Option<ItemStack>],
    container_id: u8,
) -> Vec<u8> {
    let mut w = pkt(PK_INVENTORY_CONTENT);
    w.varuint(window_id);
    w.varuint(stacks.len() as u64);
    for stack in stacks {
        write_item_wrapper(&mut w, stack.as_ref());
    }
    w.bytes(&full_container_name(container_id));
    write_item_wrapper(&mut w, None); // storage item (empty)
    w.finish()
}

pub fn inventory_slot_packet(
    window_id: u64,
    slot: u64,
    stack: Option<&ItemStack>,
    container_id: u8,
) -> Vec<u8> {
    let mut w = pkt(PK_INVENTORY_SLOT);
    w.varuint(window_id);
    w.varuint(slot);
    w.bytes(&full_container_name(container_id));
    write_item_wrapper(&mut w, None); // storage item (empty)
    write_item_wrapper(&mut w, stack);
    w.finish()
}

pub fn player_hotbar_packet(player: &PlayerState) -> Vec<u8> {
    player_hotbar_raw(player.selected_slot as u64)
}
pub fn player_hotbar_raw(selected_slot: u64) -> Vec<u8> {
    let mut w = pkt(PK_PLAYER_HOTBAR);
    w.varuint(selected_slot);
    w.u8(0); // window id
    w.bool(true); // select hotbar slot
    w.finish()
}

pub fn container_open_packet(window_id: u8, window_type: i32, runtime_id: i64) -> Vec<u8> {
    let mut w = pkt(PK_CONTAINER_OPEN);
    w.u8(window_id);
    w.u8(window_type as u8);
    w.block_pos(0, 0, 0);
    w.varint(runtime_id);
    w.finish()
}

pub fn container_close_packet(window_id: u8, window_type: i32, server_initiated: bool) -> Vec<u8> {
    let mut w = pkt(PK_CONTAINER_CLOSE);
    w.u8(window_id);
    w.u8(window_type as u8);
    w.bool(server_initiated);
    w.finish()
}

/// Cursor (UI slot 0) + 2x2 crafting grid (UI slots 28-31).
pub fn ui_inventory_packets(player: &PlayerState) -> Vec<Vec<u8>> {
    let mut packets = vec![inventory_slot_packet(WINDOW_ID_UI, 0, player.cursor.as_ref(), 0)];
    for i in 0..4 {
        let stack = player.crafting.get(i).and_then(|s| s.as_ref());
        packets.push(inventory_slot_packet(WINDOW_ID_UI, 28 + i as u64, stack, 0));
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
    (degrees / 360.0 * 256.0).round() as i64 as u8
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

/// Broadcast to other players. MoveActorAbsolute is feet-based
/// (like AddPlayer); the eye offset belongs only to MovePlayer.
pub fn move_actor_absolute_packet(player: &PlayerState) -> Vec<u8> {
    let (x, y, z) = player.position;
    move_actor_absolute_raw(
        player.runtime_id,
        (x, y, z),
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

/// Self correction/teleport. mode: 0 normal, 1 reset, 2 teleport.
pub fn move_player_packet(player: &PlayerState, mode: u8, tick: u64) -> Vec<u8> {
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
    if mode == 2 {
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
    w.varint(player.gamemode as i64);
    w.bytes(&entity_metadata_bytes(player, false));
    w.varuint(0);
    w.varuint(0); // PropertySyncData
    // embedded AbilitiesData: visitor, all false, zero speeds
    w.lei64(player.runtime_id);
    w.u8(0);
    w.u8(0);
    w.u8(1);
    w.le16(1);
    w.le32((1 << 19) - 1);
    w.le32(0);
    w.lef32(0.0);
    w.lef32(0.0);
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
    w.varint(data);
    w.finish()
}

pub fn animate_packet(runtime_id: i64, action: u64, data: f32) -> Vec<u8> {
    // Protocol 766: varint action, varuint runtime id, and the
    // float (boat rowing time) ONLY when action & 0x80. Always
    // writing it left 4 unread bytes -> broken packet on swing.
    let mut w = pkt(PK_ANIMATE);
    w.varint(action as i64);
    w.varuint(runtime_id as u64);
    if action & 0x80 != 0 {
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
    w.varint(action);
    w.block_pos(pos.0, pos.1, pos.2);
    w.block_pos(pos.0, pos.1, pos.2);
    w.varint(face);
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

fn in_creative(name: &str) -> bool {
    const EXCLUDE: &[&str] = &[
        "minecraft:air", "minecraft:fire", "minecraft:soul_fire",
        "minecraft:portal", "minecraft:end_portal", "minecraft:end_gateway",
        "minecraft:piston_head", "minecraft:moving_piston",
        "minecraft:moving_block", "minecraft:flowing_water",
        "minecraft:flowing_lava", "minecraft:water", "minecraft:lava",
        "minecraft:bubble_column", "minecraft:structure_void",
        "minecraft:light_block", "minecraft:lit_furnace",
        "minecraft:lit_blast_furnace", "minecraft:lit_smoker",
        "minecraft:lit_redstone_lamp", "minecraft:lit_redstone_ore",
        "minecraft:unlit_redstone_torch", "minecraft:powered_repeater",
        "minecraft:powered_comparator", "minecraft:frosted_ice",
        "minecraft:standing_banner", "minecraft:wall_banner",
        "minecraft:piston_arm_collision", "minecraft:sticky_piston_arm_collision",
        "minecraft:cave_vines_body_with_berries", "minecraft:cave_vines_head_with_berries",
        "minecraft:client_request_placeholder_block", "minecraft:invisible_bedrock",
        "minecraft:reserved6",
    ];
    if EXCLUDE.contains(&name) {
        return false;
    }
    let short = name.rsplit(':').next().unwrap_or(name);
    if short.starts_with("item.") || short.starts_with("light_block_") {
        return false;
    }
    if name.ends_with("_double_slab") || name.ends_with("_wall_sign")
        || name.ends_with("_standing_sign") || name.ends_with("_candle_cake")
    {
        return false;
    }
    true
}

static CREATIVE_ITEMS: OnceLock<Vec<ItemStack>> = OnceLock::new();
static CREATIVE_PACKET: OnceLock<Vec<u8>> = OnceLock::new();

/// Creative entry templates; entry_id = index + 1. Templates carry
/// stack_id 0 — clone with a fresh id when staging a creative pick.
///
/// Sorted by `inventory::gameplay::creative_sort_key` (vanilla tab
/// order: construction / nature / equipment / items, families grouped)
/// so the entry ids sent in CreativeContent — and therefore the order
/// the client menu shows — follow tab order, not registry order.
/// `inventory::creative_content_list_sorted` re-sorts with the same key
/// (stable), so both views agree.
pub fn creative_items() -> &'static [ItemStack] {
    CREATIVE_ITEMS.get_or_init(|| {
        let mut items: Vec<ItemStack> = registry()
            .items
            .iter()
            .filter(|(name, _, _)| in_creative(name))
            .map(|(name, _, _)| {
                ItemStack::with_id(name.clone(), max_stack_size(name), 0, 0)
            })
            .collect();
        items.sort_by_cached_key(|s| crate::inventory::gameplay::creative_sort_key(&s.name));
        items
    })
}

pub fn creative_item(entry_id: u64) -> Option<&'static ItemStack> {
    if entry_id == 0 {
        return None;
    }
    creative_items().get((entry_id - 1) as usize)
}

/// CreativeContent (766): varuint count, each entry = entryId varuint +
/// plain stack (no stack id, no groups).
pub fn creative_content_packet() -> Vec<u8> {
    CREATIVE_PACKET
        .get_or_init(|| {
            let items = creative_items();
            let mut w = Writer::with_capacity(64_000);
            w.packet(PK_CREATIVE_CONTENT);
            w.varuint(items.len() as u64);
            for (i, stack) in items.iter().enumerate() {
                w.varuint(i as u64 + 1);
                write_plain_stack(&mut w, Some(stack));
            }
            w.finish()
        })
        .clone()
}

// ---------------------------------------------------------------------------
// Builders: AvailableCommands / CommandOutput
// ---------------------------------------------------------------------------

pub const ARG_VALID: u32 = 0x100000;
pub const ARG_ENUM: u32 = 0x200000;
pub const ARG_SOFT_ENUM: u32 = 0x4000000;
pub const ARG_INT: u32 = 1;
pub const ARG_FLOAT: u32 = 3;
pub const ARG_TARGET: u32 = 8;
pub const ARG_STRING: u32 = 56;
pub const ARG_INT_POSITION: u32 = 64;
pub const ARG_POSITION: u32 = 65;
pub const ARG_MESSAGE: u32 = 68;

#[derive(Clone, Debug)]
pub enum CommandParamKind {
    /// Raw ARG_* type value.
    Type(u32),
    Enum(String),
    SoftEnum(String),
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
    let mut alias_enum: HashMap<String, usize> = HashMap::new();
    for cmd in &def.commands {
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

    let mut w = pkt(PK_AVAILABLE_COMMANDS);
    w.varuint(enum_values.len() as u64);
    for v in &enum_values {
        w.string(v);
    }
    w.varuint(0);
    w.varuint(0); // chained values, postfixes
    w.varuint(enums.len() as u64);
    for (name, indexes) in &enums {
        w.string(name);
        w.varuint(indexes.len() as u64);
        for idx in indexes {
            if enum_values.len() < 256 {
                w.u8(*idx as u8);
            } else {
                w.le16(*idx as u16);
            }
        }
    }
    w.varuint(0); // chained subcommand data
    w.varuint(def.commands.len() as u64);
    for cmd in &def.commands {
        w.string(&cmd.name);
        w.string(&cmd.description);
        w.le16(0); // flags
        w.u8(cmd.permission);
        w.lei32(alias_enum.get(&cmd.name).map(|i| *i as i32).unwrap_or(-1));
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

/// messages: (success, text). The per-message bool on the wire is
/// isInternal (always false, like Python); success is success_count.
pub fn command_output_packet(
    origin_raw: &[u8],
    messages: &[(bool, String)],
    success_count: u64,
) -> Vec<u8> {
    let mut w = pkt(PK_COMMAND_OUTPUT);
    w.bytes(origin_raw);
    w.u8(3); // output type: all output
    w.varuint(success_count);
    w.varuint(messages.len() as u64);
    for (_success, text) in messages {
        w.bool(false);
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

pub fn stack_response_entry_bytes(entry: &StackResponseEntry) -> Vec<u8> {
    let mut w = Writer::new();
    w.u8(entry.result);
    w.varint(entry.request_id);
    if entry.result == 0 {
        w.varuint(entry.containers.len() as u64);
        for container in &entry.containers {
            w.bytes(&full_container_name(container.container_id));
            w.varuint(container.slots.len() as u64);
            for slot in &container.slots {
                w.u8(slot.slot);
                w.u8(slot.slot);
                w.u8(slot.count);
                w.varint(slot.stack_id);
                w.string(&slot.custom_name);
                w.string(&slot.filtered_custom_name);
                w.varint(slot.damage);
            }
        }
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
        "levitation" => 24, "fatal_poison" => 25, "slow_falling" => 27,
        "conduit_power" => 28, "bad_omen" => 29, "hero_of_the_village" => 30,
        "darkness" => 31,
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
    w.varint(effect);
    w.varint(amplifier);
    w.bool(particles);
    w.varint(duration);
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
    w.varint(title_type);
    w.string(text);
    w.varint(fade_in);
    w.varint(stay);
    w.varint(fade_out);
    w.string("");
    w.string("");
    w.string("");
    w.finish()
}

pub fn play_sound_packet(name: &str, pos: Vec3, volume: f32, pitch: f32) -> Vec<u8> {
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
    let mut w = pkt(PK_STOP_SOUND);
    w.string(name);
    w.bool(stop_all);
    w.bool(false);
    w.finish()
}

pub fn spawn_particle_effect_packet(name: &str, pos: Vec3) -> Vec<u8> {
    let mut w = pkt(PK_SPAWN_PARTICLE_EFFECT);
    w.u8(0); // dimension
    w.varint(-1); // actor unique id
    w.vec3(pos.0, pos.1, pos.2);
    w.string(name);
    w.bool(false);
    w.finish()
}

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
    w.varint(player_id);
    w.u8(event);
    w.string(title);
    w.string(title);
    w.lef32(percent);
    w.u8(color);
    w.u8(overlay);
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
    w.varint(sort_order);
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
    w.varuint(entries.len() as u64);
    for e in entries {
        w.varint(e.scoreboard_id);
        w.string(&e.objective);
        w.lei32(e.score);
        if !remove {
            w.u8(e.entry_type);
            match &e.value {
                ScoreValue::Name(name) => { w.string(name); }
                ScoreValue::Id(id) => { w.varint(*id); }
            }
        }
    }
    w.finish()
}

/// link_type: 1 riding. Wire order is vehicle, then rider (Python).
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
// Parsers: reader helpers
// ---------------------------------------------------------------------------

fn err<T>(msg: &str) -> ParseResult<T> {
    Err(msg.to_string())
}
fn rd_u8(r: &mut Reader) -> ParseResult<u8> {
    r.u8().ok_or_else(|| "truncated u8".to_string())
}
fn rd_bool(r: &mut Reader) -> ParseResult<bool> {
    Ok(rd_u8(r)? != 0)
}
fn rd_varuint(r: &mut Reader) -> ParseResult<u64> {
    r.varuint().ok_or_else(|| "truncated varuint".to_string())
}
fn rd_varint(r: &mut Reader) -> ParseResult<i64> {
    r.varint().ok_or_else(|| "truncated varint".to_string())
}
fn rd_bytes<'a>(r: &mut Reader<'a>, n: usize) -> ParseResult<&'a [u8]> {
    if r.remaining() < n {
        return err("truncated bytes");
    }
    r.bytes(n).ok_or_else(|| "truncated bytes".to_string())
}
fn rd_string(r: &mut Reader) -> ParseResult<String> {
    let ln = rd_varuint(r)? as usize;
    let b = rd_bytes(r, ln)?;
    Ok(String::from_utf8_lossy(b).into_owned())
}
fn rd_byte_string<'a>(r: &mut Reader<'a>) -> ParseResult<&'a [u8]> {
    let ln = rd_varuint(r)? as usize;
    rd_bytes(r, ln)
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
    let x = rd_varint(r)? as i32;
    let y = rd_varuint(r)? as u32 as i32;
    let z = rd_varint(r)? as i32;
    Ok((x, y, z))
}
fn rd_signed_block_pos(r: &mut Reader) -> ParseResult<BlockPos> {
    Ok((rd_varint(r)? as i32, rd_varint(r)? as i32, rd_varint(r)? as i32))
}
fn rd_vec3(r: &mut Reader) -> ParseResult<Vec3> {
    let v = (rd_lef32(r)?, rd_lef32(r)?, rd_lef32(r)?);
    if !v.0.is_finite() || !v.1.is_finite() || !v.2.is_finite() {
        return err("non-finite vec3");
    }
    Ok(v)
}

fn stack_from_id(nid: i64, count: i32, meta: u32, stack_id: i64) -> Option<ItemStack> {
    if nid == 0 || count <= 0 {
        return None;
    }
    let name = registry().item_by_id.get(&(nid as i16))?.clone();
    Some(ItemStack {
        name,
        count,
        meta,
        stack_id: if stack_id != 0 { stack_id } else { new_stack_id() },
    })
}

pub fn read_item_wrapper(r: &mut Reader) -> ParseResult<Option<ItemStack>> {
    let nid = rd_varint(r)?;
    if nid == 0 {
        return Ok(None);
    }
    let count = rd_le16(r)? as i32;
    let meta = rd_varuint(r)? as u32;
    let sid = if rd_bool(r)? { rd_varint(r)? } else { 0 };
    let _block_rt = rd_varint(r)?;
    let _extra = rd_byte_string(r)?;
    Ok(stack_from_id(nid, count, meta, sid))
}

pub fn read_item_descriptor(r: &mut Reader) -> ParseResult<Option<ItemStack>> {
    let nid = rd_lei16(r)? as i64;
    let count = rd_le16(r)? as i32;
    let meta = rd_varuint(r)? as u32;
    let sid = if rd_bool(r)? { rd_varint(r)? } else { 0 };
    let _block_rt = rd_varuint(r)?;
    let _extra = rd_byte_string(r)?;
    Ok(stack_from_id(nid, count, meta, sid))
}

/// NetworkItemStackDescriptor with stack-id variant (newer layout).
fn read_descriptor_variant(r: &mut Reader) -> ParseResult<Option<ItemStack>> {
    let nid = rd_lei16(r)? as i64;
    let count = rd_le16(r)? as i32;
    let meta = rd_varuint(r)? as u32;
    let mut sid = 0;
    if rd_bool(r)? {
        let _variant = rd_varuint(r)?;
        sid = rd_varint(r)?;
    }
    let _block_rt = rd_varuint(r)?;
    let _extra = rd_byte_string(r)?;
    Ok(stack_from_id(nid, count, meta, sid))
}

fn read_plain_stack(r: &mut Reader) -> ParseResult<Option<ItemStack>> {
    let nid = rd_varint(r)?;
    if nid == 0 {
        return Ok(None);
    }
    let count = rd_le16(r)? as i32;
    let meta = rd_varuint(r)? as u32;
    let _block_rt = rd_varint(r)?;
    let _extra = rd_byte_string(r)?;
    Ok(stack_from_id(nid, count, meta, 0))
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
    pub skin: SkinClaims,
    pub build_platform: i32,
}

pub fn uuid_to_string(u: &[u8; 16]) -> String {
    let h: Vec<String> = u.iter().map(|b| format!("{:02x}", b)).collect();
    format!(
        "{}-{}-{}-{}-{}",
        h[0..4].join(""),
        h[4..6].join(""),
        h[6..8].join(""),
        h[8..10].join(""),
        h[10..16].join("")
    )
}

pub fn parse_uuid_str(s: &str) -> Option<[u8; 16]> {
    let hex: String = s.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 {
        return None;
    }
    let mut out = [0u8; 16];
    for i in 0..16 {
        out[i] = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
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
    let mut out = Vec::new();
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

// Minimal JSON parser, enough for JWT claims (no serde dependency).
#[derive(Clone, Debug, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}
impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    fn as_i64(&self) -> Option<i64> {
        match self {
            Json::Num(n) => Some(*n as i64),
            Json::Str(s) => s.parse().ok(),
            _ => None,
        }
    }
    fn as_string_lossy(&self) -> Option<String> {
        match self {
            Json::Str(s) => Some(s.clone()),
            Json::Num(n) => Some(if n.fract() == 0.0 {
                format!("{}", *n as i64)
            } else {
                format!("{}", n)
            }),
            Json::Bool(b) => Some(b.to_string()),
            _ => None,
        }
    }
}

fn parse_json(text: &str) -> Option<Json> {
    let chars: Vec<char> = text.chars().collect();
    let mut pos = 0usize;
    let v = json_value(&chars, &mut pos)?;
    Some(v)
}
fn json_ws(chars: &[char], pos: &mut usize) {
    while *pos < chars.len() && chars[*pos].is_whitespace() {
        *pos += 1;
    }
}
fn json_value(chars: &[char], pos: &mut usize) -> Option<Json> {
    json_ws(chars, pos);
    match *chars.get(*pos)? {
        '{' => {
            *pos += 1;
            let mut pairs = Vec::new();
            json_ws(chars, pos);
            if chars.get(*pos) == Some(&'}') {
                *pos += 1;
                return Some(Json::Obj(pairs));
            }
            loop {
                let key = match json_value(chars, pos)? {
                    Json::Str(s) => s,
                    _ => return None,
                };
                json_ws(chars, pos);
                if chars.get(*pos) != Some(&':') {
                    return None;
                }
                *pos += 1;
                let value = json_value(chars, pos)?;
                pairs.push((key, value));
                json_ws(chars, pos);
                match chars.get(*pos) {
                    Some(',') => *pos += 1,
                    Some('}') => {
                        *pos += 1;
                        return Some(Json::Obj(pairs));
                    }
                    _ => return None,
                }
            }
        }
        '[' => {
            *pos += 1;
            let mut items = Vec::new();
            json_ws(chars, pos);
            if chars.get(*pos) == Some(&']') {
                *pos += 1;
                return Some(Json::Arr(items));
            }
            loop {
                items.push(json_value(chars, pos)?);
                json_ws(chars, pos);
                match chars.get(*pos) {
                    Some(',') => *pos += 1,
                    Some(']') => {
                        *pos += 1;
                        return Some(Json::Arr(items));
                    }
                    _ => return None,
                }
            }
        }
        '"' => Some(Json::Str(json_string(chars, pos)?)),
        't' => json_lit(chars, pos, "true", Json::Bool(true)),
        'f' => json_lit(chars, pos, "false", Json::Bool(false)),
        'n' => json_lit(chars, pos, "null", Json::Null),
        _ => {
            let start = *pos;
            while *pos < chars.len()
                && matches!(chars[*pos], '-' | '+' | '.' | 'e' | 'E' | '0'..='9')
            {
                *pos += 1;
            }
            let s: String = chars[start..*pos].iter().collect();
            s.parse::<f64>().ok().map(Json::Num)
        }
    }
}
fn json_lit(chars: &[char], pos: &mut usize, lit: &str, value: Json) -> Option<Json> {
    for c in lit.chars() {
        if chars.get(*pos) != Some(&c) {
            return None;
        }
        *pos += 1;
    }
    Some(value)
}
fn json_string(chars: &[char], pos: &mut usize) -> Option<String> {
    if chars.get(*pos) != Some(&'"') {
        return None;
    }
    *pos += 1;
    let mut out = String::new();
    loop {
        let c = *chars.get(*pos)?;
        *pos += 1;
        match c {
            '"' => return Some(out),
            '\\' => {
                let e = *chars.get(*pos)?;
                *pos += 1;
                match e {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    '/' => out.push('/'),
                    'b' => out.push('\u{0008}'),
                    'f' => out.push('\u{000C}'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'u' => {
                        let hex: String = chars.get(*pos..*pos + 4)?.iter().collect();
                        *pos += 4;
                        let mut code = u32::from_str_radix(&hex, 16).ok()?;
                        if (0xD800..0xDC00).contains(&code)
                            && chars.get(*pos) == Some(&'\\')
                            && chars.get(*pos + 1) == Some(&'u')
                        {
                            let hex2: String = chars.get(*pos + 2..*pos + 6)?.iter().collect();
                            if let Ok(low) = u32::from_str_radix(&hex2, 16) {
                                if (0xDC00..0xE000).contains(&low) {
                                    code = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                                    *pos += 6;
                                }
                            }
                        }
                        out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                    }
                    _ => return None,
                }
            }
            _ => out.push(c),
        }
    }
}

fn decode_jwt_claims(token: &str) -> Option<Json> {
    let seg = token.split('.').nth(1)?;
    let raw = base64_decode(seg);
    parse_json(&String::from_utf8_lossy(&raw))
}

fn skin_claims_from_json(claims: &Json) -> SkinClaims {
    let s = |k: &str| claims.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let i = |k: &str| claims.get(k).and_then(|v| v.as_i64()).unwrap_or(0) as i32;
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
        v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
    };
    let obj_i = |v: &Json, k: &str| {
        v.get(k).and_then(|x| x.as_i64()).unwrap_or(0) as i32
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
                    Some(Json::Num(n)) => *n as f32,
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
                        .filter_map(|c| c.as_str().map(|s| s.to_string()))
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
            if !known.contains(&k.as_str()) {
                if let Some(sv) = v.as_string_lossy() {
                    extra.push((k.clone(), sv));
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
        skin: SkinClaims::default(),
        build_platform: 0,
    };
    let mut player_uuid: Option<[u8; 16]> = None;
    if payload.len() >= 4 {
        info.protocol = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
        let mut r = Reader::new(&payload[4..]);
        if let Ok(blob) = rd_byte_string(&mut r) {
            if blob.len() >= 4 {
                let auth_len =
                    u32::from_le_bytes([blob[0], blob[1], blob[2], blob[3]]) as usize;
                if blob.len() >= 4 + auth_len {
                    let auth_text = String::from_utf8_lossy(&blob[4..4 + auth_len]);
                    if let Some(auth) = parse_json(&auth_text) {
                        // Real 1.21.50 clients send {"Token": "<jwt>"};
                        // older/offline clients send {"chain": [...]}.
                        // Python parse_login reads Token — match it, or
                        // the username/uuid silently fall back to
                        // "Player" (seen on the real-client screenshot).
                        let token = match auth.get("Token").and_then(|t| t.as_str()) {
                            Some(t) if !t.is_empty() => Some(t.to_string()),
                            _ => match auth.get("chain") {
                                Some(Json::Arr(chain)) => chain
                                    .last()
                                    .and_then(|t| t.as_str())
                                    .map(|s| s.to_string()),
                                _ => None,
                            },
                        };
                        if let Some(token) = token {
                            if let Some(claims) = decode_jwt_claims(&token) {
                                if let Some(name) =
                                    claims.get("xname").and_then(|v| v.as_str())
                                {
                                    if !name.is_empty() {
                                        info.username = name.to_string();
                                    }
                                }
                                // Offline/chain clients (gophertunnel)
                                // carry extraData{displayName,identity}.
                                if info.username == "Player" {
                                    if let Some(extra) = claims.get("extraData") {
                                        if let Some(name) = extra
                                            .get("displayName")
                                            .and_then(|v| v.as_str())
                                        {
                                            if !name.is_empty() {
                                                info.username = name.to_string();
                                            }
                                        }
                                        if player_uuid.is_none() {
                                            if let Some(id) = extra
                                                .get("identity")
                                                .and_then(|v| v.as_str())
                                            {
                                                player_uuid = parse_uuid_str(id);
                                            }
                                        }
                                    }
                                }
                                if let Some(leg) =
                                    claims.get("leguuid").and_then(|v| v.as_str())
                                {
                                    player_uuid = parse_uuid_str(leg);
                                }
                                if player_uuid.is_none() {
                                    if let Some(xid) =
                                        claims.get("xid").and_then(|v| v.as_string_lossy())
                                    {
                                        player_uuid = Some(uuid5_oid(&xid));
                                        info.identity = Some(xid);
                                    }
                                } else {
                                    info.identity =
                                        claims.get("xid").and_then(|v| v.as_string_lossy());
                                }
                            }
                        }
                    }
                    let rest = &blob[4 + auth_len..];
                    if rest.len() >= 4 {
                        let cd_len =
                            u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
                        if rest.len() >= 4 + cd_len {
                            let cd_text = String::from_utf8_lossy(&rest[4..4 + cd_len]);
                            if let Some(claims) = decode_jwt_claims(&cd_text) {
                                info.skin = skin_claims_from_json(&claims);
                                info.build_platform = info.skin.device_os;
                            }
                        }
                    }
                }
            }
        }
    }
    info.uuid = player_uuid.unwrap_or_else(|| uuid5_oid(&format!("offline:{}", info.username)));
    info
}

pub fn parse_request_network_settings(payload: &[u8]) -> ParseResult<u32> {
    if payload.len() < 4 {
        return err("truncated RequestNetworkSettings");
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
    pub xbox_user_id: String,
    pub platform_chat_id: String,
    pub filtered_message: String,
}

pub fn parse_text(payload: &[u8]) -> ParseResult<TextMessage> {
    let mut r = Reader::new(payload);
    let text_type = rd_u8(&mut r)?;
    let needs_translation = rd_bool(&mut r)?;
    let source = if matches!(text_type, 1 | 7 | 8) {
        Some(rd_string(&mut r)?)
    } else {
        None
    };
    let message = rd_string(&mut r)?;
    let tail = |r: &mut Reader| -> String {
        if r.remaining() > 0 {
            rd_string(r).unwrap_or_default()
        } else {
            String::new()
        }
    };
    Ok(TextMessage {
        text_type,
        needs_translation,
        source,
        message,
        xbox_user_id: tail(&mut r),
        platform_chat_id: tail(&mut r),
        filtered_message: tail(&mut r),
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

/// Returns (origin, new_pos).
pub fn parse_command_origin(buf: &[u8], pos: usize) -> ParseResult<(CommandOrigin, usize)> {
    let mut r = Reader::new(buf);
    r.pos = pos;
    let origin = rd_varuint(&mut r)?;
    let uuid_bytes = rd_bytes(&mut r, 16)?;
    let mut uuid = [0u8; 16];
    uuid.copy_from_slice(uuid_bytes);
    let request_id = rd_string(&mut r)?;
    let player_unique_id = if origin == 3 || origin == 4 {
        Some(rd_varint(&mut r)?)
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
}

pub fn parse_command_request(payload: &[u8]) -> ParseResult<CommandRequest> {
    let mut r = Reader::new(payload);
    let command = rd_string(&mut r)?;
    let (origin, _pos) = parse_command_origin(payload, r.pos)?;
    Ok(CommandRequest { command, origin })
}

#[derive(Clone, Debug)]
pub struct Interact {
    pub action: u8,
    pub target_runtime_id: u64,
    pub position: Option<Vec3>,
}

pub fn parse_interact(payload: &[u8]) -> ParseResult<Interact> {
    let mut r = Reader::new(payload);
    let action = rd_u8(&mut r)?;
    let target_runtime_id = rd_varuint(&mut r)?;
    let position = if r.remaining() >= 12 {
        Some((rd_lef32(&mut r)?, rd_lef32(&mut r)?, rd_lef32(&mut r)?))
    } else {
        None
    };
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
pub const ACTION_INTERACT_BLOCK: i64 = 25;
pub const ACTION_PREDICT_DESTROY_BLOCK: i64 = 26;
pub const ACTION_CONTINUE_DESTROY_BLOCK: i64 = 27;
pub const ACTION_START_ITEM_USE_ON: i64 = 28;
pub const ACTION_STOP_ITEM_USE_ON: i64 = 29;

pub fn parse_player_action(payload: &[u8]) -> ParseResult<PlayerAction> {
    let mut r = Reader::new(payload);
    Ok(PlayerAction {
        runtime_id: rd_varuint(&mut r)?,
        action: rd_varint(&mut r)?,
        block_pos: rd_block_pos(&mut r)?,
        result_pos: rd_block_pos(&mut r)?,
        face: rd_varint(&mut r)?,
    })
}

#[derive(Clone, Debug)]
pub struct ContainerClose {
    pub window_id: u8,
    pub window_type: u8,
    pub server_initiated: Option<bool>,
}

pub fn parse_container_close(payload: &[u8]) -> ParseResult<ContainerClose> {
    let mut r = Reader::new(payload);
    let window_id = rd_u8(&mut r)?;
    let window_type = rd_u8(&mut r)?;
    let server_initiated = if r.remaining() > 0 { Some(rd_bool(&mut r)?) } else { None };
    Ok(ContainerClose { window_id, window_type, server_initiated })
}

pub fn parse_request_chunk_radius(payload: &[u8]) -> ParseResult<i64> {
    let mut r = Reader::new(payload);
    rd_varint(&mut r)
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
    let runtime_id = rd_varuint(&mut r)?;
    let item = read_item_wrapper(&mut r)?;
    let inv_slot = rd_u8(&mut r)?;
    let hotbar_slot = rd_u8(&mut r)?;
    let window_id = if r.remaining() > 0 { Some(rd_u8(&mut r)?) } else { None };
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
    let selected_slot = rd_varuint(&mut r)?;
    let window_id = if r.remaining() > 0 { Some(rd_u8(&mut r)?) } else { None };
    let select = if r.remaining() > 0 { Some(rd_bool(&mut r)?) } else { None };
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
    Ok(RequestAbility {
        ability_id: rd_varint(&mut r)?,
        value_type: rd_u8(&mut r)?,
        bool_value: rd_bool(&mut r)?,
        float_value: rd_lef32(&mut r)?,
    })
}

#[derive(Clone, Debug)]
pub struct BlockPickRequest {
    pub block_pos: BlockPos,
    pub add_user_data: Option<bool>,
    pub hotbar_slot: Option<u8>,
}

pub fn parse_block_pick_request(payload: &[u8]) -> ParseResult<BlockPickRequest> {
    let mut r = Reader::new(payload);
    let block_pos = rd_block_pos(&mut r)?;
    let add_user_data = if r.remaining() > 0 { Some(rd_bool(&mut r)?) } else { None };
    let hotbar_slot = if r.remaining() > 0 { Some(rd_u8(&mut r)?) } else { None };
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

fn read_changed_slots(r: &mut Reader) -> ParseResult<Vec<(u8, Vec<u8>)>> {
    let count = rd_varuint(r)?;
    if count > 64 {
        return err("too many changed-slot containers");
    }
    let mut changed = Vec::new();
    for _ in 0..count {
        let container = rd_u8(r)?;
        let slot_count = rd_varuint(r)? as usize;
        if slot_count > 256 {
            return err("too many changed slots");
        }
        let slots = rd_bytes(r, slot_count)?.to_vec();
        changed.push((container, slots));
    }
    Ok(changed)
}

fn read_inventory_action(r: &mut Reader, style: TxStyle) -> ParseResult<InventoryAction> {
    let source = rd_varuint(r)?;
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
                flags = Some(rd_varuint(r)?);
            }
        }
        TxStyle::Legacy => {
            if source == 0 || source == 99999 {
                window = Some(rd_u8(r)? as i8 as i64);
            } else if source == 2 {
                flags = Some(rd_varuint(r)?);
            }
        }
        TxStyle::V766 | TxStyle::Auth => {
            if source == 0 || source == 99999 {
                window = Some(rd_varint(r)?);
            } else if source == 2 {
                flags = Some(rd_varuint(r)?);
            }
            if style == TxStyle::V766 && (source == 100 || source == 99999) {
                let _craft_action = rd_varuint(r)?;
            }
        }
    }
    let slot = rd_varuint(r)?;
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
    let count = rd_varuint(r)?;
    if count > 128 {
        return err("too many inventory actions");
    }
    let mut actions = Vec::new();
    for _ in 0..count {
        actions.push(read_inventory_action(r, style)?);
    }
    Ok(actions)
}

fn read_use_item_data(r: &mut Reader, style: TxStyle) -> ParseResult<UseItemData> {
    let data = if style == TxStyle::Cereal {
        let action = rd_varint(r)?;
        let trigger = rd_u8(r)? as u64;
        let block_pos = rd_signed_block_pos(r)?;
        let face = rd_u8(r)? as i64;
        let hotbar_slot = rd_varint(r)?;
        let held = read_descriptor_variant(r)?;
        let player_pos = rd_vec3(r)?;
        let click_pos = rd_vec3(r)?;
        let block_runtime = rd_varuint(r)?;
        let prediction = rd_u8(r)? as u64;
        let _cooldown = rd_u8(r)?;
        UseItemData {
            action, trigger, block_pos, face, hotbar_slot, held, player_pos, click_pos,
            block_runtime, prediction,
        }
    } else {
        let action = rd_varuint(r)? as i64;
        let trigger = rd_varuint(r)?;
        let block_pos = rd_block_pos(r)?;
        let face = rd_varint(r)?;
        let hotbar_slot = rd_varint(r)?;
        let held = if style == TxStyle::Legacy {
            read_item_descriptor(r)?
        } else {
            read_item_wrapper(r)?
        };
        let player_pos = rd_vec3(r)?;
        let click_pos = rd_vec3(r)?;
        let block_runtime = rd_varuint(r)?;
        let prediction = rd_varuint(r)?;
        UseItemData {
            action, trigger, block_pos, face, hotbar_slot, held, player_pos, click_pos,
            block_runtime, prediction,
        }
    };
    if !matches!(data.action, 0 | 1 | 2 | 3) {
        return Err(format!("bad use-item action {}", data.action));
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
        (rd_varint(r)?, rd_varint(r)?, read_descriptor_variant(r)?)
    } else {
        (rd_varuint(r)? as i64, rd_varint(r)?, read_item_wrapper(r)?)
    };
    let head_pos = rd_vec3(r)?;
    Ok(ReleaseItemData { action, hotbar_slot, held, head_pos })
}

fn read_use_on_entity_data(r: &mut Reader, style: TxStyle) -> ParseResult<UseOnEntityData> {
    let runtime_id = rd_varuint(r)?;
    let action = rd_varuint(r)?;
    let hotbar_slot = rd_varint(r)?;
    let held = if style == TxStyle::Cereal {
        read_descriptor_variant(r)?
    } else {
        read_item_wrapper(r)?
    };
    let player_pos = rd_vec3(r)?;
    let click_pos = rd_vec3(r)?;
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
    let request_id = rd_varint(&mut r)?;
    let mut changed_slots: Vec<(u8, Vec<u8>)> = Vec::new();
    let (transaction_type, actions) = match style {
        TxStyle::Cereal => {
            if rd_u8(&mut r)? != 0 {
                changed_slots = read_changed_slots(&mut r)?;
            }
            if rd_u8(&mut r)? != 1 {
                return err("cereal transaction-type marker");
            }
            let tr_type = rd_varuint(&mut r)?;
            if rd_u8(&mut r)? != 1 {
                return err("cereal transaction-data marker");
            }
            let actions = read_inventory_actions(&mut r, TxStyle::Cereal)?;
            (tr_type, actions)
        }
        TxStyle::Legacy => {
            if rd_u8(&mut r)? != 0 {
                let count = rd_varuint(&mut r)?;
                for _ in 0..count {
                    let _window = rd_varuint(&mut r)?;
                    let slot_count = rd_varuint(&mut r)? as usize;
                    let _ = rd_bytes(&mut r, slot_count)?;
                }
            }
            let tr_type = rd_varuint(&mut r)?;
            let actions = read_inventory_actions(&mut r, TxStyle::Legacy)?;
            (tr_type, actions)
        }
        _ => {
            if request_id != 0 {
                changed_slots = read_changed_slots(&mut r)?;
            }
            let tr_type = rd_varuint(&mut r)?;
            let actions = read_inventory_actions(&mut r, TxStyle::V766)?;
            (tr_type, actions)
        }
    };
    if transaction_type > 4 {
        return Err(format!("bad transaction type {}", transaction_type));
    }
    let data = match transaction_type {
        2 => Some(TransactionData::UseItem(read_use_item_data(&mut r, style)?)),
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
    let stack_id = rd_varint(r)?;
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

fn skip_recipe_ingredient(r: &mut Reader) -> ParseResult<()> {
    let dtype = rd_u8(r)?;
    match dtype {
        1 => {
            let nid = rd_lei16(r)?;
            if nid != 0 {
                let _meta = rd_bytes(r, 2)?;
            }
        }
        2 => {
            let _s = rd_string(r)?;
            let _version = rd_u8(r)?;
        }
        3 | 5 => {
            let _s = rd_string(r)?;
        }
        4 => {
            let _s = rd_string(r)?;
            let _meta = rd_bytes(r, 2)?;
        }
        _ => {}
    }
    let _count = rd_varint(r)?;
    Ok(())
}

pub fn read_stack_action(r: &mut Reader) -> ParseResult<StackAction> {
    let action_type = rd_u8(r)?;
    Ok(match action_type {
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
            let entry_id = rd_varuint(r)?;
            let repetitions = rd_u8(r)?;
            StackAction::CreativeCreate { entry_id, repetitions }
        }
        11 => StackAction::MineBlock {
            hotbar_slot: rd_varint(r)?,
            durability: rd_varint(r)?,
            stack_id: rd_varint(r)?,
        },
        9 | 18 => StackAction::Noop { raw_type: action_type },
        6 => {
            let _result_index = rd_u8(r)?;
            StackAction::Noop { raw_type: action_type }
        }
        10 => {
            let _a = rd_varint(r)?;
            let _b = rd_varint(r)?;
            StackAction::Noop { raw_type: action_type }
        }
        12 => {
            let _recipe = rd_varuint(r)?;
            let _repetitions = rd_u8(r)?;
            StackAction::Noop { raw_type: action_type }
        }
        13 => {
            let _recipe = rd_varuint(r)?;
            let _ = rd_bytes(r, 2)?; // repetitions, sent twice
            let ingredients = rd_u8(r)?;
            for _ in 0..ingredients {
                skip_recipe_ingredient(r)?;
            }
            StackAction::Noop { raw_type: action_type }
        }
        15 => {
            let _recipe = rd_varuint(r)?;
            let _ = rd_bytes(r, 4)?; // filtered string index i32
            StackAction::Noop { raw_type: action_type }
        }
        16 => {
            let _recipe = rd_varuint(r)?;
            let _cost = rd_varint(r)?;
            let _ = rd_u8(r)?;
            StackAction::Noop { raw_type: action_type }
        }
        17 => {
            let _pattern = rd_string(r)?;
            let _ = rd_u8(r)?;
            StackAction::Noop { raw_type: action_type }
        }
        19 => {
            let results = rd_varuint(r)?;
            for _ in 0..results {
                let _ = read_plain_stack(r)?;
            }
            let _iterations = rd_u8(r)?;
            StackAction::Noop { raw_type: action_type }
        }
        _ => return Err(format!("unsupported stack action {}", action_type)),
    })
}

#[derive(Clone, Debug)]
pub struct StackRequest {
    pub request_id: i64,
    pub actions: Vec<StackAction>,
    pub filter_strings: Vec<String>,
    pub filter_cause: i32,
}

pub fn read_stack_request(r: &mut Reader) -> ParseResult<StackRequest> {
    let request_id = rd_varint(r)?;
    let action_count = rd_varuint(r)?;
    if action_count > 128 {
        return err("too many stack actions");
    }
    let mut actions = Vec::new();
    for _ in 0..action_count {
        actions.push(read_stack_action(r)?);
    }
    let filter_count = rd_varuint(r)?;
    if filter_count > 64 {
        return err("too many filter strings");
    }
    let mut filter_strings = Vec::new();
    for _ in 0..filter_count {
        filter_strings.push(rd_string(r)?);
    }
    let filter_cause = rd_lei32(r)?;
    Ok(StackRequest { request_id, actions, filter_strings, filter_cause })
}

/// Standalone ItemStackRequest packet payload: varuint count + requests.
pub fn parse_item_stack_request(payload: &[u8]) -> ParseResult<Vec<StackRequest>> {
    let mut r = Reader::new(payload);
    let count = rd_varuint(&mut r)?;
    let mut requests = Vec::new();
    for _ in 0..count {
        requests.push(read_stack_request(&mut r)?);
    }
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

pub fn auth_flag(flags: u64, bit: u32) -> bool {
    flags & (1u64 << bit) != 0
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
    pub block_actions: Vec<BlockAction>,
    /// Set when the optional tail failed to parse; movement fields are
    /// still valid (Python behaviour).
    pub tail_error: Option<String>,
}

struct AuthTail {
    item_interaction: Option<ItemInteraction>,
    item_stack_request: Option<StackRequest>,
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
        block_actions: Vec::new(),
    };
    if auth_flag(flags, FLAG_PERFORM_ITEM_INTERACTION) {
        let request_id = rd_varint(&mut r)?;
        let changed_slots = if request_id != 0 {
            read_changed_slots(&mut r)?
        } else {
            Vec::new()
        };
        let actions = read_inventory_actions(&mut r, TxStyle::Auth)?;
        let data = read_use_item_data(&mut r, style)?;
        out.item_interaction = Some(ItemInteraction { request_id, changed_slots, actions, data });
    }
    if auth_flag(flags, FLAG_PERFORM_ITEM_STACK_REQUEST) {
        out.item_stack_request = Some(read_stack_request(&mut r)?);
    }
    if auth_flag(flags, FLAG_PERFORM_BLOCK_ACTIONS) {
        let count = rd_varint(&mut r)?;
        if !(0..=64).contains(&count) {
            return err("bad block action count");
        }
        for _ in 0..count {
            let action = rd_varint(&mut r)?;
            if matches!(
                action,
                ACTION_START_BREAK | ACTION_ABORT_BREAK | ACTION_CRACK_BLOCK
                    | ACTION_PREDICT_DESTROY_BLOCK | ACTION_CONTINUE_DESTROY_BLOCK
            ) {
                let block_pos = rd_block_pos(&mut r)?;
                let face = rd_varint(&mut r)?;
                if !(0..=5).contains(&face) {
                    return Err(format!("bad block action face {}", face));
                }
                out.block_actions.push(BlockAction { action, block_pos, face });
            } else if action == ACTION_STOP_BREAK {
                out.block_actions.push(BlockAction { action, block_pos: (0, 0, 0), face: 0 });
            } else {
                return Err(format!("unexpected block action {}", action));
            }
        }
    }
    if auth_flag(flags, FLAG_IN_CLIENT_PREDICTED_VEHICLE) {
        let _ = rd_bytes(&mut r, 8)?; // vehicle rotation vec2
        let _vehicle_id = rd_varint(&mut r)?;
    }
    // analog move (2f) + camera orientation (3f) + raw move (2f)
    if r.remaining() > 0 && r.remaining() < 28 {
        return err("truncated auth-input tail");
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
    let flags = rd_varuint(&mut r)?;
    let input_mode = rd_varuint(&mut r)?;
    let play_mode = rd_varuint(&mut r)?;
    let interaction_mode = rd_varuint(&mut r)?;
    let interact_rotation = (rd_lef32(&mut r)?, rd_lef32(&mut r)?);
    let tick = rd_varuint(&mut r)?;
    let delta = (rd_lef32(&mut r)?, rd_lef32(&mut r)?, rd_lef32(&mut r)?);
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
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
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
        let row = animate_packet(42, 0x80 | 5, 0.5);
        let mut r = Reader::new(&row);
        assert_eq!(r.varuint(), Some(PK_ANIMATE));
        assert_eq!(r.varint(), Some(0x80 | 5));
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
    fn actor_positions_are_feet_based() {
        // Mobs floated +1.621 because MoveActorAbsolute added the
        // player eye offset to feet positions.
        let p = sample_player(); // feet y = 64
        let pkt = move_actor_absolute_packet(&p);
        let mut r = Reader::new(&pkt);
        assert_eq!(r.varuint(), Some(PK_MOVE_ACTOR_ABSOLUTE));
        assert_eq!(r.varuint(), Some(42));
        let _flags = r.u8();
        assert_eq!(r.vec3(), Some((8.5, 64.0, 8.5)), "feet, not eye");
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
        w.block_pos(8, 64, 9);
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
        assert_eq!(r.string().unwrap(), "cape-1");
        assert_eq!(r.string().unwrap(), ""); // FullID (blanked, PMMP)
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
        w.block_pos(5, 70, 6);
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
        assert_eq!(r.varuint(), Some(items.len() as u64));
    }

    #[test]
    fn creative_sorted_by_gameplay_key() {
        let items = creative_items();
        let keys: Vec<_> = items
            .iter()
            .map(|s| crate::inventory::gameplay::creative_sort_key(&s.name))
            .collect();
        assert!(
            keys.windows(2).all(|w| w[0] <= w[1]),
            "creative entry ids must follow gameplay::creative_sort_key order"
        );
        // Same set as the inventory-side sorted view.
        let sorted = crate::inventory::creative_content_list_sorted();
        assert_eq!(sorted.len(), items.len());
        assert!(sorted
            .iter()
            .zip(items.iter())
            .all(|(a, b)| a.name == b.name));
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
    fn crafting_data_empty_unchanged() {
        // Compat packet: id + 4 empty lists + clear=true.
        assert_eq!(
            crafting_data_empty_packet(),
            vec![PK_CRAFTING_DATA as u8, 0, 0, 0, 0, 1]
        );
    }
}
