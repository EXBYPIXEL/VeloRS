//! `[chat]`, `[player-data]`, `[commands]`, `[permissions]`, `[chunks]`.

use serde::{Deserialize, Serialize};

use super::{check, check_range};
use crate::error::ValidationError;

/// `[chat]` — chat handling.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct ChatConfig {
    /// Relay player chat.
    pub enabled: bool,
    /// Message template; `{name}` and `{message}` are substituted.
    pub format: String,
    /// Maximum accepted message length in characters.
    pub max_length: u32,
    /// Messages allowed per player per 10 seconds (spam protection).
    #[serde(rename = "rate-limit-msgs-per-10s")]
    pub rate_limit_msgs_per_10s: u32,
    /// File persisting muted players.
    pub mute_file: String,
}

impl Default for ChatConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            format: "<{name}> {message}".into(),
            max_length: 512,
            rate_limit_msgs_per_10s: 10,
            mute_file: "mutes.json".into(),
        }
    }
}

impl ChatConfig {
    pub(crate) fn validate(&self, errors: &mut Vec<ValidationError>) {
        check_range(errors, "chat.max-length", self.max_length, 1, 1024);
        check(
            errors,
            "chat.format",
            self.format.contains("{message}"),
            "must contain the `{message}` placeholder",
        );
    }
}

/// On-disk format for player data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerDataFormat {
    /// Bedrock NBT (compact, the default).
    Nbt,
    /// JSON (human-readable, for debugging).
    Json,
}

/// `[player-data]` — player data persistence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct PlayerDataConfig {
    /// Persist position, inventory, health, etc.
    pub enabled: bool,
    /// Directory player files are stored in.
    pub directory: String,
    /// Serialization format.
    pub format: PlayerDataFormat,
}

impl Default for PlayerDataConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            directory: "players".into(),
            format: PlayerDataFormat::Nbt,
        }
    }
}

/// `[commands]` — command engine toggles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct CommandsConfig {
    /// Enable the command engine.
    pub enabled: bool,
    /// Register the vanilla command set.
    pub vanilla_commands: bool,
    /// Reply with usage text on malformed commands.
    pub send_usage_on_error: bool,
}

impl Default for CommandsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            vanilla_commands: true,
            send_usage_on_error: true,
        }
    }
}

/// `[permissions]` — operators, whitelist, and bans.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct PermissionsConfig {
    /// Permission level for non-operator players (0–4, like BDS op levels).
    pub default_op_level: u8,
    /// Operator list file.
    pub ops_file: String,
    /// Only whitelisted players may join.
    pub whitelist: bool,
    /// Whitelist file.
    pub whitelist_file: String,
    /// Player ban file.
    pub bans_file: String,
    /// IP ban file.
    pub ip_bans_file: String,
}

impl Default for PermissionsConfig {
    fn default() -> Self {
        Self {
            default_op_level: 0,
            ops_file: "ops.json".into(),
            whitelist: false,
            whitelist_file: "whitelist.json".into(),
            bans_file: "bans.json".into(),
            ip_bans_file: "ip-bans.json".into(),
        }
    }
}

impl PermissionsConfig {
    pub(crate) fn validate(&self, errors: &mut Vec<ValidationError>) {
        check_range(
            errors,
            "permissions.default-op-level",
            self.default_op_level,
            0,
            4,
        );
    }
}

/// `[chunks]` — chunk streaming and caching.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct ChunksConfig {
    /// Chunk packets sent per player per tick.
    pub send_per_tick: u32,
    /// Radius in chunks around players where blocks/entities tick.
    pub ticking_radius: u32,
    /// Serialize chunks off-thread.
    pub async_serialization: bool,
    /// Cap on chunks kept loaded per player; 0 = unlimited.
    pub max_loaded_per_player: u32,
    /// Cache encoded chunk packets for reuse across players.
    pub compression_cache: bool,
}

impl Default for ChunksConfig {
    fn default() -> Self {
        Self {
            send_per_tick: 4,
            ticking_radius: 4,
            async_serialization: true,
            max_loaded_per_player: 0,
            compression_cache: true,
        }
    }
}

impl ChunksConfig {
    pub(crate) fn validate(&self, errors: &mut Vec<ValidationError>) {
        check_range(errors, "chunks.send-per-tick", self.send_per_tick, 1, 64);
        check(
            errors,
            "chunks.ticking-radius",
            self.ticking_radius >= 1,
            "must be at least 1",
        );
    }
}
