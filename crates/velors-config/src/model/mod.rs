//! The typed configuration model.
//!
//! Every section of `velors.toml` is a struct here, with `deny_unknown_fields` so
//! typos fail loudly, `#[serde(default)]` so partial files work, and a `validate`
//! pass that collects *all* range/consistency errors instead of stopping at the
//! first. Knob surface studied from PocketMine-MP (`pocketmine.yml`,
//! `server.properties`), BDS `server.properties`, and Pumpkin's config crate.

mod content;
mod gameplay;
mod network;
mod runtime;
mod server;
mod service;
mod world;

pub use content::{
    BehaviorPacksConfig, PluginsConfig, PocketmineCompatConfig, ProtocolConfig,
    ResourcePacksConfig, ScriptEngine, ScriptingConfig,
};
pub use gameplay::{
    AnticheatAction, AnticheatConfig, EntitiesConfig, KnockbackConfig, MovementAuthority,
    PhysicsConfig, SpawnLimits,
};
pub use network::{Compression, NetworkConfig, ProxyConfig, QueryConfig, RconConfig};
pub use runtime::{
    DebugConfig, LogLevel, LoggingConfig, MemoryConfig, MetricsConfig, PerformanceConfig,
    WatchdogConfig,
};
pub use server::ServerConfig;
pub use service::{
    ChatConfig, ChunksConfig, CommandsConfig, PermissionsConfig, PlayerDataConfig, PlayerDataFormat,
};
pub use world::{
    AutosaveConfig, BackupsConfig, Difficulty, GameMode, Gamerules, GenerationConfig,
    LightingConfig, TickingConfig, WorldConfig,
};

use serde::{Deserialize, Serialize};

use crate::error::ValidationError;
use crate::migration::CURRENT_CONFIG_VERSION;
use crate::preset::Preset;

/// The complete, validated Velors configuration.
///
/// Obtained via [`crate::load`]; construction by hand is only useful in tests.
/// This struct is plain data — cheap to clone, safe to send across threads —
/// and subsystems receive either a clone or the specific section they need.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct VelorsConfig {
    /// Config format version; migrated automatically on upgrade.
    pub config_version: u32,
    /// Named bundle of defaults applied before user keys.
    pub preset: Preset,
    /// Core server identity and limits.
    pub server: ServerConfig,
    /// Transport, compression, encryption, and rate limiting.
    pub network: NetworkConfig,
    /// Log output configuration.
    pub logging: LoggingConfig,
    /// Thread pools and per-tick budgets.
    pub performance: PerformanceConfig,
    /// Stalled-tick detection.
    pub watchdog: WatchdogConfig,
    /// Default world settings (per-world overridable).
    pub world: WorldConfig,
    /// Vanilla gamerules (per-world overridable).
    pub gamerules: Gamerules,
    /// Lighting engine (per-world overridable).
    pub lighting: LightingConfig,
    /// Entity systems (per-world overridable).
    pub entities: EntitiesConfig,
    /// Per-category mob caps (per-world overridable).
    pub spawn_limits: SpawnLimits,
    /// Movement and combat.
    pub physics: PhysicsConfig,
    /// Server-side movement/combat validation.
    pub anticheat: AnticheatConfig,
    /// Chat handling.
    pub chat: ChatConfig,
    /// Player data persistence.
    pub player_data: PlayerDataConfig,
    /// Command engine toggles.
    pub commands: CommandsConfig,
    /// Operators, whitelist, and bans.
    pub permissions: PermissionsConfig,
    /// Resource pack serving.
    pub resource_packs: ResourcePacksConfig,
    /// Data-driven behavior packs and scripting.
    pub behavior_packs: BehaviorPacksConfig,
    /// Native plugin loading.
    pub plugins: PluginsConfig,
    /// Protocol versions served.
    pub protocol: ProtocolConfig,
    /// Chunk streaming and caching.
    pub chunks: ChunksConfig,
    /// Memory ceilings and unload policy.
    pub memory: MemoryConfig,
    /// Timings and Prometheus exporter.
    pub metrics: MetricsConfig,
    /// Developer diagnostics.
    pub debug: DebugConfig,
}

impl Default for VelorsConfig {
    fn default() -> Self {
        Self {
            config_version: CURRENT_CONFIG_VERSION,
            preset: Preset::default(),
            server: ServerConfig::default(),
            network: NetworkConfig::default(),
            logging: LoggingConfig::default(),
            performance: PerformanceConfig::default(),
            watchdog: WatchdogConfig::default(),
            world: WorldConfig::default(),
            gamerules: Gamerules::default(),
            lighting: LightingConfig::default(),
            entities: EntitiesConfig::default(),
            spawn_limits: SpawnLimits::default(),
            physics: PhysicsConfig::default(),
            anticheat: AnticheatConfig::default(),
            chat: ChatConfig::default(),
            player_data: PlayerDataConfig::default(),
            commands: CommandsConfig::default(),
            permissions: PermissionsConfig::default(),
            resource_packs: ResourcePacksConfig::default(),
            behavior_packs: BehaviorPacksConfig::default(),
            plugins: PluginsConfig::default(),
            protocol: ProtocolConfig::default(),
            chunks: ChunksConfig::default(),
            memory: MemoryConfig::default(),
            metrics: MetricsConfig::default(),
            debug: DebugConfig::default(),
        }
    }
}

impl VelorsConfig {
    /// Checks every value constraint, collecting all violations.
    pub fn validate(&self) -> Result<(), Vec<ValidationError>> {
        let mut errors = Vec::new();
        self.server.validate(&mut errors);
        self.network.validate(&mut errors);
        self.logging.validate(&mut errors);
        self.world.validate(&mut errors);
        self.entities.validate(&mut errors);
        self.physics.validate(&mut errors);
        self.anticheat.validate(&mut errors);
        self.chat.validate(&mut errors);
        self.permissions.validate(&mut errors);
        self.resource_packs.validate(&mut errors);
        self.protocol.validate(&mut errors);
        self.chunks.validate(&mut errors);
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

/// Records `key must be min–max, got value` when `value` falls outside the range.
pub(crate) fn check_range<T>(errors: &mut Vec<ValidationError>, key: &str, value: T, min: T, max: T)
where
    T: PartialOrd + Copy + std::fmt::Display,
{
    if value < min || value > max {
        errors.push(ValidationError {
            key: key.to_string(),
            message: format!("must be {min}\u{2013}{max}, got {value}"),
        });
    }
}

pub(crate) fn check(errors: &mut Vec<ValidationError>, key: &str, ok: bool, message: &str) {
    if !ok {
        errors.push(ValidationError {
            key: key.to_string(),
            message: message.to_string(),
        });
    }
}
