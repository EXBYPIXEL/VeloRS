//! `[world]` (with autosave/backups/generation/ticking), `[gamerules]`, `[lighting]`.

use serde::{Deserialize, Serialize};

use super::check;
use crate::error::ValidationError;

/// Default player game mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GameMode {
    /// Health, hunger, and resource gathering.
    Survival,
    /// Free building and flight.
    Creative,
    /// Exploration without block changes.
    Adventure,
    /// Free-flying observer.
    Spectator,
}

/// World difficulty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Difficulty {
    /// No hostile mobs, health regenerates.
    Peaceful,
    /// Reduced mob damage.
    Easy,
    /// Vanilla default.
    Normal,
    /// Increased mob damage and effects.
    Hard,
}

/// `[world]` — default world settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct WorldConfig {
    /// Directory name of the default world.
    pub name: String,
    /// World seed; empty = random.
    pub seed: String,
    /// Game mode for new players.
    pub default_gamemode: GameMode,
    /// World difficulty.
    pub difficulty: Difficulty,
    /// Radius in blocks around spawn where only operators may build; 0 disables.
    pub spawn_protection: u32,
    /// Force every player into the default game mode on join.
    pub force_gamemode: bool,
    /// Extra worlds loaded at startup (multi-world).
    pub load_worlds: Vec<String>,
    /// Periodic asynchronous saving.
    pub autosave: AutosaveConfig,
    /// Scheduled world backups.
    pub backups: BackupsConfig,
    /// Terrain generation.
    pub generation: GenerationConfig,
    /// Block/liquid ticking.
    pub ticking: TickingConfig,
}

impl Default for WorldConfig {
    fn default() -> Self {
        Self {
            name: "world".into(),
            seed: String::new(),
            default_gamemode: GameMode::Survival,
            difficulty: Difficulty::Normal,
            spawn_protection: 16,
            force_gamemode: false,
            load_worlds: Vec::new(),
            autosave: AutosaveConfig::default(),
            backups: BackupsConfig::default(),
            generation: GenerationConfig::default(),
            ticking: TickingConfig::default(),
        }
    }
}

impl WorldConfig {
    pub(crate) fn validate(&self, errors: &mut Vec<ValidationError>) {
        check(
            errors,
            "world.name",
            is_safe_dir_name(&self.name),
            "must be a plain directory name (no path separators or `..`)",
        );
        for name in &self.load_worlds {
            check(
                errors,
                "world.load-worlds",
                is_safe_dir_name(name),
                "entries must be plain directory names (no path separators or `..`)",
            );
        }
        self.autosave.validate(errors);
        self.backups.validate(errors);
        self.generation.validate(errors);
    }
}

fn is_safe_dir_name(name: &str) -> bool {
    !name.is_empty()
        && name != ".."
        && name != "."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
}

/// `[world.autosave]` — periodic asynchronous saving.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct AutosaveConfig {
    /// Save periodically while running.
    pub enabled: bool,
    /// Seconds between autosaves.
    pub interval_secs: u64,
    /// Save off-thread so the tick loop never stalls.
    #[serde(rename = "async")]
    pub run_async: bool,
    /// Always save on shutdown.
    pub on_shutdown: bool,
}

impl Default for AutosaveConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            interval_secs: 300,
            run_async: true,
            on_shutdown: true,
        }
    }
}

impl AutosaveConfig {
    fn validate(&self, errors: &mut Vec<ValidationError>) {
        if self.enabled {
            check(
                errors,
                "world.autosave.interval-secs",
                self.interval_secs >= 10,
                "must be at least 10",
            );
        }
    }
}

/// `[world.backups]` — scheduled world backups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct BackupsConfig {
    /// Take scheduled backups.
    pub enabled: bool,
    /// Minutes between backups.
    pub interval_mins: u64,
    /// Backups kept before the oldest is deleted.
    pub keep: u32,
    /// Directory backups are written to.
    pub directory: String,
    /// Compress backup archives.
    pub compress: bool,
}

impl Default for BackupsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_mins: 60,
            keep: 24,
            directory: "backups".into(),
            compress: true,
        }
    }
}

impl BackupsConfig {
    fn validate(&self, errors: &mut Vec<ValidationError>) {
        if self.enabled {
            check(
                errors,
                "world.backups.interval-mins",
                self.interval_mins >= 1,
                "must be at least 1",
            );
            check(
                errors,
                "world.backups.keep",
                self.keep >= 1,
                "must be at least 1",
            );
            check(
                errors,
                "world.backups.directory",
                !self.directory.is_empty(),
                "must not be empty",
            );
        }
    }
}

/// `[world.generation]` — terrain generation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct GenerationConfig {
    /// false = no generation at all; only pre-existing chunks load (lobby servers).
    pub enabled: bool,
    /// Generator id: `vanilla`, `flat`, `void`, or a plugin-provided id.
    pub generator: String,
    /// Generate structures (villages, mineshafts, ...).
    pub structures: bool,
    /// Carve caves and ravines.
    pub caves: bool,
    /// Place ore veins.
    pub ores: bool,
}

impl Default for GenerationConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            generator: "vanilla".into(),
            structures: true,
            caves: true,
            ores: true,
        }
    }
}

impl GenerationConfig {
    fn validate(&self, errors: &mut Vec<ValidationError>) {
        check(
            errors,
            "world.generation.generator",
            !self.generator.is_empty(),
            "must not be empty",
        );
    }
}

/// `[world.ticking]` — block/liquid ticking.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct TickingConfig {
    /// Random ticks per subchunk per tick (crop growth etc.); 0 disables.
    pub random_tick_speed: u32,
    /// Process scheduled block updates.
    pub block_updates: bool,
    /// Fluid flow; false freezes all liquids.
    pub liquids: bool,
    /// Fire spreading and burning.
    pub fire_spread: bool,
}

impl Default for TickingConfig {
    fn default() -> Self {
        Self {
            random_tick_speed: 3,
            block_updates: true,
            liquids: true,
            fire_spread: true,
        }
    }
}

/// `[gamerules]` — vanilla gamerules applied at world load.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct Gamerules {
    /// Day/night cycle advances.
    pub do_daylight_cycle: bool,
    /// Weather changes over time.
    pub do_weather_cycle: bool,
    /// Mobs drop loot.
    pub do_mob_loot: bool,
    /// Blocks drop items when broken.
    pub do_tile_drops: bool,
    /// Players keep inventory on death.
    pub keep_inventory: bool,
    /// Players can damage each other.
    pub pvp: bool,
    /// Show coordinates on clients.
    pub show_coordinates: bool,
}

impl Default for Gamerules {
    fn default() -> Self {
        Self {
            do_daylight_cycle: true,
            do_weather_cycle: true,
            do_mob_loot: true,
            do_tile_drops: true,
            keep_inventory: false,
            pvp: true,
            show_coordinates: false,
        }
    }
}

/// `[lighting]` — the lighting engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct LightingConfig {
    /// false skips server-side light recomputation entirely (big win for lobbies).
    pub enabled: bool,
    /// Propagate light asynchronously off the tick thread.
    #[serde(rename = "async")]
    pub run_async: bool,
}

impl Default for LightingConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            run_async: true,
        }
    }
}
