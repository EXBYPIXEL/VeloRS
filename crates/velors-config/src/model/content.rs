//! `[resource-packs]`, `[behavior-packs]`, `[plugins]`, `[protocol]`.

use serde::{Deserialize, Serialize};

use super::{check, check_range};
use crate::error::ValidationError;

/// `[resource-packs]` — resource pack serving.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct ResourcePacksConfig {
    /// Serve resource packs to clients.
    pub enabled: bool,
    /// Refuse clients that decline the packs.
    pub force_accept: bool,
    /// Directory scanned for .mcpack/.zip/folder packs.
    pub directory: String,
    /// Pack download chunk size, KiB.
    pub max_chunk_size_kb: u32,
}

impl Default for ResourcePacksConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            force_accept: false,
            directory: "resource_packs".into(),
            max_chunk_size_kb: 100,
        }
    }
}

impl ResourcePacksConfig {
    pub(crate) fn validate(&self, errors: &mut Vec<ValidationError>) {
        check_range(
            errors,
            "resource-packs.max-chunk-size-kb",
            self.max_chunk_size_kb,
            1,
            1024,
        );
        check(
            errors,
            "resource-packs.directory",
            !self.directory.is_empty(),
            "must not be empty",
        );
    }
}

/// Embedded JavaScript engine for the Script API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ScriptEngine {
    /// QuickJS — small footprint, the default.
    Quickjs,
    /// V8 — faster for heavy scripts, larger footprint.
    V8,
}

/// `[behavior-packs.scripting]` — experimental `@minecraft/server` Script API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct ScriptingConfig {
    /// Run behavior pack scripts.
    pub enabled: bool,
    /// JavaScript engine.
    pub engine: ScriptEngine,
    /// Kill a script tick handler exceeding this many milliseconds.
    pub watchdog_ms: u64,
}

impl Default for ScriptingConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            engine: ScriptEngine::Quickjs,
            watchdog_ms: 50,
        }
    }
}

/// `[behavior-packs]` — data-driven addons.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct BehaviorPacksConfig {
    /// Load data-driven addons (custom entities/items/blocks/recipes/loot/spawn rules).
    pub enabled: bool,
    /// Directory scanned for behavior packs.
    pub directory: String,
    /// Apply world_behavior_packs.json / world_resource_packs.json like BDS.
    pub honor_world_pack_json: bool,
    /// Script API settings.
    pub scripting: ScriptingConfig,
}

impl Default for BehaviorPacksConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            directory: "behavior_packs".into(),
            honor_world_pack_json: true,
            scripting: ScriptingConfig::default(),
        }
    }
}

/// `[plugins.pocketmine-compat]` — experimental PocketMine plugin shim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct PocketmineCompatConfig {
    /// Load PocketMine-MP plugins via the embedded PHP shim.
    pub enabled: bool,
    /// Directory scanned for .phar/folder plugins.
    pub directory: String,
    /// true = refuse to load plugins that use unsupported APIs.
    pub strict: bool,
}

impl Default for PocketmineCompatConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            directory: "plugins/pocketmine".into(),
            strict: false,
        }
    }
}

/// `[plugins]` — native plugin loading.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct PluginsConfig {
    /// Load native plugins.
    pub enabled: bool,
    /// Directory scanned for plugins.
    pub directory: String,
    /// PocketMine compatibility layer.
    pub pocketmine_compat: PocketmineCompatConfig,
}

impl Default for PluginsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            directory: "plugins".into(),
            pocketmine_compat: PocketmineCompatConfig::default(),
        }
    }
}

/// `[protocol]` — protocol versions served.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct ProtocolConfig {
    /// Game versions accepted; versions beyond the native one require an adapter plugin.
    pub versions: Vec<String>,
}

impl Default for ProtocolConfig {
    fn default() -> Self {
        Self {
            versions: vec![velors_protocol::version::GAME_VERSION.into()],
        }
    }
}

impl ProtocolConfig {
    pub(crate) fn validate(&self, errors: &mut Vec<ValidationError>) {
        check(
            errors,
            "protocol.versions",
            !self.versions.is_empty(),
            "must list at least one version",
        );
    }
}
