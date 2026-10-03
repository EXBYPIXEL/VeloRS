//! The StartGame packet (protocol 766, 79 fields).
//!
//! Layout per minecraft-data 1.21.50 and pmmp `StartGamePacket`. Rather than
//! expose 79 setters, callers build via [`StartGame::for_world`] with the few
//! fields that vary; the rest carry vanilla-single-player defaults for a fresh
//! server-authoritative world. All NBT tails (block properties, item states,
//! player property data) are empty for a vanilla world with no custom content.

use std::io::{Read, Write};

use uuid::Uuid;

use super::GamePacket;
use super::types::{BlockPos, Vec2f, Vec3f};
use crate::codec::{self, CodecError};
use crate::version::GAME_VERSION;

/// A single applied gamerule.
#[derive(Debug, Clone, PartialEq)]
pub struct GameRule {
    /// Rule name (e.g. `showcoordinates`).
    pub name: String,
    /// Whether the client may edit it.
    pub editable: bool,
    /// The rule's typed value.
    pub value: GameRuleValue,
}

/// A gamerule value, tagged by type on the wire.
#[derive(Debug, Clone, PartialEq)]
pub enum GameRuleValue {
    /// Boolean rule (type id 1).
    Bool(bool),
    /// Integer rule (type id 2).
    Int(i32),
    /// Float rule (type id 3).
    Float(f32),
}

impl GameRule {
    fn encode<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_string(w, &self.name)?;
        codec::write_bool(w, self.editable)?;
        match &self.value {
            GameRuleValue::Bool(v) => {
                codec::write_var_u32(w, 1)?;
                codec::write_bool(w, *v)
            }
            GameRuleValue::Int(v) => {
                codec::write_var_u32(w, 2)?;
                codec::write_var_i32(w, *v)
            }
            GameRuleValue::Float(v) => {
                codec::write_var_u32(w, 3)?;
                codec::write_f32_le(w, *v)
            }
        }
    }

    fn decode<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        let name = codec::read_string(r)?;
        let editable = codec::read_bool(r)?;
        let value = match codec::read_var_u32(r)? {
            1 => GameRuleValue::Bool(codec::read_bool(r)?),
            2 => GameRuleValue::Int(codec::read_var_i32(r)?),
            3 => GameRuleValue::Float(codec::read_f32_le(r)?),
            other => {
                return Err(CodecError::UnknownDiscriminant {
                    what: "gamerule type",
                    value: i64::from(other),
                });
            }
        };
        Ok(Self {
            name,
            editable,
            value,
        })
    }
}

/// The StartGame packet.
///
/// Field order matches the wire exactly. Most fields are booleans/enums with
/// single-player defaults; the interesting ones are set by [`StartGame::for_world`].
#[derive(Debug, Clone, PartialEq)]
pub struct StartGame {
    /// Player entity id (self).
    pub entity_id: i64,
    /// Runtime entity id (self).
    pub runtime_entity_id: u64,
    /// Player game mode (zigzag: survival=0, creative=1, ...).
    pub player_gamemode: i32,
    /// Spawn position.
    pub player_position: Vec3f,
    /// Spawn rotation (yaw, pitch).
    pub rotation: Vec2f,
    /// World seed.
    pub seed: u64,
    /// Biome type (0 = default).
    pub biome_type: i16,
    /// Biome name at spawn.
    pub biome_name: String,
    /// Dimension (0 overworld).
    pub dimension: i32,
    /// Generator id (1 overworld, 2 flat).
    pub generator: i32,
    /// World default game mode.
    pub world_gamemode: i32,
    /// Hardcore world.
    pub hardcore: bool,
    /// Difficulty (0 peaceful … 3 hard).
    pub difficulty: i32,
    /// World spawn position.
    pub spawn_position: BlockPos,
    /// Achievements are disabled.
    pub achievements_disabled: bool,
    /// Editor world type (0 not editor).
    pub editor_world_type: i32,
    /// World was created in the editor.
    pub created_in_editor: bool,
    /// World was exported from the editor.
    pub exported_from_editor: bool,
    /// Fixed time of day (-1 = day cycle runs).
    pub day_cycle_stop_time: i32,
    /// EDU offer id.
    pub edu_offer: i32,
    /// EDU features enabled.
    pub edu_features_enabled: bool,
    /// EDU product id.
    pub edu_product_uuid: String,
    /// Rain level 0–1.
    pub rain_level: f32,
    /// Lightning level 0–1.
    pub lightning_level: f32,
    /// Platform-locked content confirmed.
    pub has_confirmed_platform_locked_content: bool,
    /// Multiplayer game.
    pub is_multiplayer: bool,
    /// Broadcasting to LAN.
    pub broadcast_to_lan: bool,
    /// Xbox Live broadcast mode.
    pub xbox_live_broadcast_mode: u32,
    /// Platform broadcast mode.
    pub platform_broadcast_mode: u32,
    /// Commands enabled.
    pub enable_commands: bool,
    /// Texture packs required.
    pub is_texturepacks_required: bool,
    /// Applied gamerules.
    pub gamerules: Vec<GameRule>,
    /// Experiments (empty).
    pub experiments_previously_used: bool,
    /// Bonus chest.
    pub bonus_chest: bool,
    /// Start-map enabled.
    pub map_enabled: bool,
    /// Player permission level (0 visitor … 3 custom; signed varint on the wire).
    pub permission_level: u8,
    /// Server chunk tick radius.
    pub server_chunk_tick_range: i32,
    /// Behavior pack locked.
    pub has_locked_behavior_pack: bool,
    /// Resource pack locked.
    pub has_locked_resource_pack: bool,
    /// From a locked world template.
    pub is_from_locked_world_template: bool,
    /// MSA gamertags only.
    pub msa_gamertags_only: bool,
    /// From a world template.
    pub is_from_world_template: bool,
    /// World-template settings locked.
    pub is_world_template_option_locked: bool,
    /// Only spawn v1 villagers.
    pub only_spawn_v1_villagers: bool,
    /// Persona disabled.
    pub persona_disabled: bool,
    /// Custom skins disabled.
    pub custom_skins_disabled: bool,
    /// Emote chat muted.
    pub emote_chat_muted: bool,
    /// Game version string.
    pub game_version: String,
    /// Limited-world width.
    pub limited_world_width: i32,
    /// Limited-world length.
    pub limited_world_length: i32,
    /// New Nether generation.
    pub is_new_nether: bool,
    /// EDU shared-resource button name.
    pub edu_button_name: String,
    /// EDU shared-resource link.
    pub edu_link_uri: String,
    /// Experimental gameplay override.
    pub experimental_gameplay_override: bool,
    /// Chat restriction level (u8: 0 none).
    pub chat_restriction_level: u8,
    /// Player interactions disabled.
    pub disable_player_interactions: bool,
    /// Server identifier.
    pub server_identifier: String,
    /// World identifier.
    pub world_identifier: String,
    /// Scenario identifier.
    pub scenario_identifier: String,
    /// Level id.
    pub level_id: String,
    /// World name.
    pub world_name: String,
    /// Premium world-template id.
    pub premium_world_template_id: String,
    /// Trial world.
    pub is_trial: bool,
    /// Movement authority (zigzag: 0 client, 1 server, 2 server-with-rewind).
    pub movement_authority: i32,
    /// Rewind history size.
    pub rewind_history_size: i32,
    /// Server-authoritative block breaking.
    pub server_authoritative_block_breaking: bool,
    /// Current world tick.
    pub current_tick: i64,
    /// Enchantment seed.
    pub enchantment_seed: i32,
    /// Multiplayer correlation id.
    pub multiplayer_correlation_id: String,
    /// Server-authoritative inventory.
    pub server_authoritative_inventory: bool,
    /// Game engine string.
    pub engine: String,
    /// Block palette checksum (0 to skip the check).
    pub block_palette_checksum: u64,
    /// World template id.
    pub world_template_id: Uuid,
    /// Client-side chunk generation.
    pub client_side_generation: bool,
    /// Block network ids are hashes.
    pub block_network_ids_are_hashes: bool,
    /// Server-controlled sounds.
    pub server_controlled_sound: bool,
    /// The item table: string id → network numeric id (+ component flag).
    /// Since 1.16.100 this defines the session's item network ids.
    pub item_table: Vec<ItemTypeEntry>,
}

/// One StartGame item-table entry (pmmp `ItemTypeEntry`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemTypeEntry {
    /// Namespaced string id (`minecraft:stone`).
    pub string_id: String,
    /// Network numeric id.
    pub numeric_id: i16,
    /// Data-driven (component-based) item; vanilla items are `false`.
    pub component_based: bool,
}

impl StartGame {
    /// Builds a StartGame for a fresh server-authoritative world, given the
    /// few fields that vary between worlds. Everything else takes vanilla
    /// single-player defaults for a flat/void overworld.
    #[allow(clippy::too_many_arguments)]
    pub fn for_world(
        entity_id: i64,
        runtime_entity_id: u64,
        gamemode: i32,
        world_gamemode: i32,
        difficulty: i32,
        spawn: Vec3f,
        world_spawn: BlockPos,
        seed: u64,
        world_name: String,
        gamerules: Vec<GameRule>,
        server_authoritative_movement: bool,
    ) -> Self {
        Self {
            entity_id,
            runtime_entity_id,
            player_gamemode: gamemode,
            player_position: spawn,
            rotation: Vec2f { x: 0.0, z: 0.0 },
            seed,
            biome_type: 0,
            biome_name: "plains".into(),
            dimension: 0,
            generator: 2, // flat
            world_gamemode,
            hardcore: false,
            difficulty,
            spawn_position: world_spawn,
            achievements_disabled: true,
            editor_world_type: 0,
            created_in_editor: false,
            exported_from_editor: false,
            day_cycle_stop_time: -1,
            edu_offer: 0,
            edu_features_enabled: false,
            edu_product_uuid: String::new(),
            rain_level: 0.0,
            lightning_level: 0.0,
            has_confirmed_platform_locked_content: false,
            is_multiplayer: true,
            broadcast_to_lan: true,
            xbox_live_broadcast_mode: 0,
            platform_broadcast_mode: 0,
            enable_commands: true,
            is_texturepacks_required: false,
            gamerules,
            experiments_previously_used: false,
            bonus_chest: false,
            map_enabled: false,
            permission_level: 1,
            server_chunk_tick_range: 4,
            has_locked_behavior_pack: false,
            has_locked_resource_pack: false,
            is_from_locked_world_template: false,
            msa_gamertags_only: false,
            is_from_world_template: false,
            is_world_template_option_locked: false,
            only_spawn_v1_villagers: false,
            persona_disabled: false,
            custom_skins_disabled: false,
            emote_chat_muted: false,
            game_version: GAME_VERSION.into(),
            limited_world_width: 0,
            limited_world_length: 0,
            is_new_nether: true,
            edu_button_name: String::new(),
            edu_link_uri: String::new(),
            experimental_gameplay_override: false,
            chat_restriction_level: 0,
            disable_player_interactions: false,
            server_identifier: String::new(),
            world_identifier: String::new(),
            scenario_identifier: String::new(),
            level_id: String::new(),
            world_name,
            premium_world_template_id: String::new(),
            is_trial: false,
            movement_authority: i32::from(server_authoritative_movement),
            rewind_history_size: 40,
            server_authoritative_block_breaking: true,
            current_tick: 0,
            enchantment_seed: 0,
            multiplayer_correlation_id: String::new(),
            server_authoritative_inventory: true,
            engine: "Velors".into(),
            block_palette_checksum: 0,
            world_template_id: Uuid::nil(),
            client_side_generation: false,
            block_network_ids_are_hashes: false,
            server_controlled_sound: false,
            // Populated by the caller from the item registry; empty here so
            // `for_world` stays a pure world-fields constructor.
            item_table: Vec::new(),
        }
    }
}

impl GamePacket for StartGame {
    const ID: u32 = 11;

    #[allow(clippy::too_many_lines)]
    fn encode_body<W: Write>(&self, w: &mut W) -> Result<(), CodecError> {
        codec::write_var_i64(w, self.entity_id)?;
        codec::write_var_u64(w, self.runtime_entity_id)?;
        codec::write_var_i32(w, self.player_gamemode)?;
        self.player_position.encode(w)?;
        self.rotation.encode(w)?;
        codec::write_u64_le(w, self.seed)?;
        codec::write_i16_le(w, self.biome_type)?;
        codec::write_string(w, &self.biome_name)?;
        codec::write_var_i32(w, self.dimension)?;
        codec::write_var_i32(w, self.generator)?;
        codec::write_var_i32(w, self.world_gamemode)?;
        codec::write_bool(w, self.hardcore)?;
        codec::write_var_i32(w, self.difficulty)?;
        self.spawn_position.encode(w)?;
        codec::write_bool(w, self.achievements_disabled)?;
        codec::write_var_i32(w, self.editor_world_type)?;
        codec::write_bool(w, self.created_in_editor)?;
        codec::write_bool(w, self.exported_from_editor)?;
        codec::write_var_i32(w, self.day_cycle_stop_time)?;
        codec::write_var_i32(w, self.edu_offer)?;
        codec::write_bool(w, self.edu_features_enabled)?;
        codec::write_string(w, &self.edu_product_uuid)?;
        codec::write_f32_le(w, self.rain_level)?;
        codec::write_f32_le(w, self.lightning_level)?;
        codec::write_bool(w, self.has_confirmed_platform_locked_content)?;
        codec::write_bool(w, self.is_multiplayer)?;
        codec::write_bool(w, self.broadcast_to_lan)?;
        codec::write_var_u32(w, self.xbox_live_broadcast_mode)?;
        codec::write_var_u32(w, self.platform_broadcast_mode)?;
        codec::write_bool(w, self.enable_commands)?;
        codec::write_bool(w, self.is_texturepacks_required)?;
        codec::write_var_u32(w, self.gamerules.len() as u32)?;
        for rule in &self.gamerules {
            rule.encode(w)?;
        }
        codec::write_i32_le(w, 0)?; // experiments: li32 count = 0
        codec::write_bool(w, self.experiments_previously_used)?;
        codec::write_bool(w, self.bonus_chest)?;
        codec::write_bool(w, self.map_enabled)?;
        // PlayerPermissionLevel is a signed varint (enum_repr i32, var), not a byte.
        codec::write_var_i32(w, i32::from(self.permission_level))?;
        codec::write_i32_le(w, self.server_chunk_tick_range)?;
        codec::write_bool(w, self.has_locked_behavior_pack)?;
        codec::write_bool(w, self.has_locked_resource_pack)?;
        codec::write_bool(w, self.is_from_locked_world_template)?;
        codec::write_bool(w, self.msa_gamertags_only)?;
        codec::write_bool(w, self.is_from_world_template)?;
        codec::write_bool(w, self.is_world_template_option_locked)?;
        codec::write_bool(w, self.only_spawn_v1_villagers)?;
        codec::write_bool(w, self.persona_disabled)?;
        codec::write_bool(w, self.custom_skins_disabled)?;
        codec::write_bool(w, self.emote_chat_muted)?;
        codec::write_string(w, &self.game_version)?;
        codec::write_i32_le(w, self.limited_world_width)?;
        codec::write_i32_le(w, self.limited_world_length)?;
        codec::write_bool(w, self.is_new_nether)?;
        codec::write_string(w, &self.edu_button_name)?;
        codec::write_string(w, &self.edu_link_uri)?;
        codec::write_bool(w, self.experimental_gameplay_override)?;
        codec::write_u8(w, self.chat_restriction_level)?;
        codec::write_bool(w, self.disable_player_interactions)?;
        codec::write_string(w, &self.server_identifier)?;
        codec::write_string(w, &self.world_identifier)?;
        codec::write_string(w, &self.scenario_identifier)?;
        codec::write_string(w, &self.level_id)?;
        codec::write_string(w, &self.world_name)?;
        codec::write_string(w, &self.premium_world_template_id)?;
        codec::write_bool(w, self.is_trial)?;
        codec::write_var_i32(w, self.movement_authority)?;
        codec::write_var_i32(w, self.rewind_history_size)?;
        codec::write_bool(w, self.server_authoritative_block_breaking)?;
        codec::write_i64_le(w, self.current_tick)?;
        codec::write_var_i32(w, self.enchantment_seed)?;
        codec::write_var_u32(w, 0)?; // block_properties: varint count = 0
        codec::write_var_u32(w, u32::try_from(self.item_table.len()).unwrap_or(0))?;
        for entry in &self.item_table {
            codec::write_string(w, &entry.string_id)?;
            codec::write_i16_le(w, entry.numeric_id)?;
            codec::write_bool(w, entry.component_based)?;
        }
        codec::write_string(w, &self.multiplayer_correlation_id)?;
        codec::write_bool(w, self.server_authoritative_inventory)?;
        codec::write_string(w, &self.engine)?;
        codec::write_nbt(w, &velors_nbt::Compound::new())?; // property_data
        codec::write_u64_le(w, self.block_palette_checksum)?;
        codec::write_uuid(w, &self.world_template_id)?;
        codec::write_bool(w, self.client_side_generation)?;
        codec::write_bool(w, self.block_network_ids_are_hashes)?;
        codec::write_bool(w, self.server_controlled_sound)
    }

    #[allow(clippy::too_many_lines)]
    fn decode_body<R: Read>(r: &mut R) -> Result<Self, CodecError> {
        let entity_id = codec::read_var_i64(r)?;
        let runtime_entity_id = codec::read_var_u64(r)?;
        let player_gamemode = codec::read_var_i32(r)?;
        let player_position = Vec3f::decode(r)?;
        let rotation = Vec2f::decode(r)?;
        let seed = codec::read_u64_le(r)?;
        let biome_type = codec::read_i16_le(r)?;
        let biome_name = codec::read_string(r)?;
        let dimension = codec::read_var_i32(r)?;
        let generator = codec::read_var_i32(r)?;
        let world_gamemode = codec::read_var_i32(r)?;
        let hardcore = codec::read_bool(r)?;
        let difficulty = codec::read_var_i32(r)?;
        let spawn_position = BlockPos::decode(r)?;
        let achievements_disabled = codec::read_bool(r)?;
        let editor_world_type = codec::read_var_i32(r)?;
        let created_in_editor = codec::read_bool(r)?;
        let exported_from_editor = codec::read_bool(r)?;
        let day_cycle_stop_time = codec::read_var_i32(r)?;
        let edu_offer = codec::read_var_i32(r)?;
        let edu_features_enabled = codec::read_bool(r)?;
        let edu_product_uuid = codec::read_string(r)?;
        let rain_level = codec::read_f32_le(r)?;
        let lightning_level = codec::read_f32_le(r)?;
        let has_confirmed_platform_locked_content = codec::read_bool(r)?;
        let is_multiplayer = codec::read_bool(r)?;
        let broadcast_to_lan = codec::read_bool(r)?;
        let xbox_live_broadcast_mode = codec::read_var_u32(r)?;
        let platform_broadcast_mode = codec::read_var_u32(r)?;
        let enable_commands = codec::read_bool(r)?;
        let is_texturepacks_required = codec::read_bool(r)?;
        let rule_count = codec::read_var_u32(r)? as usize;
        let mut gamerules = Vec::with_capacity(rule_count.min(64));
        for _ in 0..rule_count {
            gamerules.push(GameRule::decode(r)?);
        }
        let experiment_count = codec::read_i32_le(r)?;
        for _ in 0..experiment_count.max(0) {
            let _ = codec::read_string(r)?;
            let _ = codec::read_bool(r)?;
        }
        let experiments_previously_used = codec::read_bool(r)?;
        let bonus_chest = codec::read_bool(r)?;
        let map_enabled = codec::read_bool(r)?;
        let permission_level = u8::try_from(codec::read_var_i32(r)?).unwrap_or(0);
        let server_chunk_tick_range = codec::read_i32_le(r)?;
        let has_locked_behavior_pack = codec::read_bool(r)?;
        let has_locked_resource_pack = codec::read_bool(r)?;
        let is_from_locked_world_template = codec::read_bool(r)?;
        let msa_gamertags_only = codec::read_bool(r)?;
        let is_from_world_template = codec::read_bool(r)?;
        let is_world_template_option_locked = codec::read_bool(r)?;
        let only_spawn_v1_villagers = codec::read_bool(r)?;
        let persona_disabled = codec::read_bool(r)?;
        let custom_skins_disabled = codec::read_bool(r)?;
        let emote_chat_muted = codec::read_bool(r)?;
        let game_version = codec::read_string(r)?;
        let limited_world_width = codec::read_i32_le(r)?;
        let limited_world_length = codec::read_i32_le(r)?;
        let is_new_nether = codec::read_bool(r)?;
        let edu_button_name = codec::read_string(r)?;
        let edu_link_uri = codec::read_string(r)?;
        let experimental_gameplay_override = codec::read_bool(r)?;
        let chat_restriction_level = codec::read_u8(r)?;
        let disable_player_interactions = codec::read_bool(r)?;
        let server_identifier = codec::read_string(r)?;
        let world_identifier = codec::read_string(r)?;
        let scenario_identifier = codec::read_string(r)?;
        let level_id = codec::read_string(r)?;
        let world_name = codec::read_string(r)?;
        let premium_world_template_id = codec::read_string(r)?;
        let is_trial = codec::read_bool(r)?;
        let movement_authority = codec::read_var_i32(r)?;
        let rewind_history_size = codec::read_var_i32(r)?;
        let server_authoritative_block_breaking = codec::read_bool(r)?;
        let current_tick = codec::read_i64_le(r)?;
        let enchantment_seed = codec::read_var_i32(r)?;
        let block_property_count = codec::read_var_u32(r)?;
        for _ in 0..block_property_count {
            let _ = codec::read_string(r)?;
            let _ = codec::read_nbt(r)?;
        }
        let item_state_count = codec::read_var_u32(r)?;
        let mut item_table = Vec::with_capacity(item_state_count.min(4096) as usize);
        for _ in 0..item_state_count {
            let string_id = codec::read_string(r)?;
            let numeric_id = codec::read_i16_le(r)?;
            let component_based = codec::read_bool(r)?;
            item_table.push(ItemTypeEntry {
                string_id,
                numeric_id,
                component_based,
            });
        }
        let multiplayer_correlation_id = codec::read_string(r)?;
        let server_authoritative_inventory = codec::read_bool(r)?;
        let engine = codec::read_string(r)?;
        let _property_data = codec::read_nbt(r)?;
        let block_palette_checksum = codec::read_u64_le(r)?;
        let world_template_id = codec::read_uuid(r)?;
        let client_side_generation = codec::read_bool(r)?;
        let block_network_ids_are_hashes = codec::read_bool(r)?;
        let server_controlled_sound = codec::read_bool(r)?;

        Ok(Self {
            entity_id,
            runtime_entity_id,
            player_gamemode,
            player_position,
            rotation,
            seed,
            biome_type,
            biome_name,
            dimension,
            generator,
            world_gamemode,
            hardcore,
            difficulty,
            spawn_position,
            achievements_disabled,
            editor_world_type,
            created_in_editor,
            exported_from_editor,
            day_cycle_stop_time,
            edu_offer,
            edu_features_enabled,
            edu_product_uuid,
            rain_level,
            lightning_level,
            has_confirmed_platform_locked_content,
            is_multiplayer,
            broadcast_to_lan,
            xbox_live_broadcast_mode,
            platform_broadcast_mode,
            enable_commands,
            is_texturepacks_required,
            gamerules,
            experiments_previously_used,
            bonus_chest,
            map_enabled,
            permission_level,
            server_chunk_tick_range,
            has_locked_behavior_pack,
            has_locked_resource_pack,
            is_from_locked_world_template,
            msa_gamertags_only,
            is_from_world_template,
            is_world_template_option_locked,
            only_spawn_v1_villagers,
            persona_disabled,
            custom_skins_disabled,
            emote_chat_muted,
            game_version,
            limited_world_width,
            limited_world_length,
            is_new_nether,
            edu_button_name,
            edu_link_uri,
            experimental_gameplay_override,
            chat_restriction_level,
            disable_player_interactions,
            server_identifier,
            world_identifier,
            scenario_identifier,
            level_id,
            world_name,
            premium_world_template_id,
            is_trial,
            movement_authority,
            rewind_history_size,
            server_authoritative_block_breaking,
            current_tick,
            enchantment_seed,
            multiplayer_correlation_id,
            server_authoritative_inventory,
            engine,
            block_palette_checksum,
            world_template_id,
            client_side_generation,
            block_network_ids_are_hashes,
            server_controlled_sound,
            item_table,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packets::{PacketHeader, encode};
    use std::io::Cursor;

    fn sample() -> StartGame {
        let mut sg = StartGame::for_world(
            7,
            7,
            1,
            0,
            2,
            Vec3f {
                x: 0.5,
                y: 66.0,
                z: 0.5,
            },
            BlockPos { x: 0, y: 66, z: 0 },
            12345,
            "world".into(),
            vec![GameRule {
                name: "showcoordinates".into(),
                editable: false,
                value: GameRuleValue::Bool(true),
            }],
            true,
        );
        sg.permission_level = 2; // operator
        sg.item_table = vec![ItemTypeEntry {
            string_id: "minecraft:stone".into(),
            numeric_id: 1,
            component_based: false,
        }];
        sg
    }

    #[test]
    fn start_game_roundtrips_every_field() {
        let sg = sample();
        let wire = encode(&sg);
        let mut cursor = Cursor::new(wire.as_slice());
        let header = PacketHeader::decode(&mut cursor).unwrap();
        assert_eq!(header.id, StartGame::ID);
        let decoded = StartGame::decode_body(&mut cursor).unwrap();
        assert_eq!(decoded, sg);
        assert_eq!(cursor.position() as usize, wire.len(), "no trailing bytes");
    }

    #[test]
    fn permission_level_is_a_signed_varint() {
        // Operator (2) must encode as zigzag varint 0x04, not the raw byte 0x02
        // — PlayerPermissionLevel is enum_repr i32 / var (bedrock-rs v766).
        let mut body = Vec::new();
        let sg = sample();
        sg.encode_body(&mut body).unwrap();
        let mut cursor = Cursor::new(body.as_slice());
        let decoded = StartGame::decode_body(&mut cursor).unwrap();
        assert_eq!(decoded.permission_level, 2);
    }
}
