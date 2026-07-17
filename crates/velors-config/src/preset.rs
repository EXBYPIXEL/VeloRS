//! Presets: named bundles of defaults applied *before* user keys.
//!
//! A preset is just another config layer — users see every resulting value in
//! `--print-config` (attributed to the preset) and can override any of it.

use serde::{Deserialize, Serialize};
use toml::Table;

/// Named bundle of defaults applied before user keys.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Preset {
    /// Full vanilla-like server (the built-in defaults).
    #[default]
    Vanilla,
    /// Stripped-down lobby core: no generation, no mobs, no lighting recompute.
    Lobby,
    /// PvP arena: tuned knockback, no mob AI or spawning.
    Pvp,
    /// Creative building server.
    Creative,
    /// No preset overlay; every value comes from defaults or user layers.
    Custom,
}

impl Preset {
    /// The preset's kebab-case name as written in config files.
    pub fn name(self) -> &'static str {
        match self {
            Self::Vanilla => "vanilla",
            Self::Lobby => "lobby",
            Self::Pvp => "pvp",
            Self::Creative => "creative",
            Self::Custom => "custom",
        }
    }

    /// Parses a preset name as written in config files.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "vanilla" => Some(Self::Vanilla),
            "lobby" => Some(Self::Lobby),
            "pvp" => Some(Self::Pvp),
            "creative" => Some(Self::Creative),
            "custom" => Some(Self::Custom),
            _ => None,
        }
    }

    /// The key/value overlay this preset applies on top of the built-in defaults.
    ///
    /// `vanilla` and `custom` are empty: the defaults *are* the vanilla behavior,
    /// and `custom` promises to touch nothing.
    pub fn overlay(self) -> Table {
        match self {
            Self::Vanilla | Self::Custom => Table::new(),
            Self::Lobby => toml::toml! {
                [world.generation]
                enabled = false

                [world.ticking]
                random-tick-speed = 0
                liquids = false
                fire-spread = false

                [gamerules]
                do-daylight-cycle = false
                do-weather-cycle = false

                [lighting]
                enabled = false

                [entities]
                mob-spawning = false
                mob-ai = false

                [spawn-limits]
                monsters = 0
                animals = 0
                water = 0
                ambient = 0

                [memory]
                unload-unused-chunks-after-secs = 120
            },
            Self::Pvp => toml::toml! {
                [entities]
                mob-spawning = false
                mob-ai = false

                [gamerules]
                pvp = true
                keep-inventory = false
                do-daylight-cycle = false

                [physics]
                attack-cooldown = false

                [physics.knockback]
                horizontal = 0.4
                vertical = 0.4

                [anticheat]
                enabled = true
            },
            Self::Creative => toml::toml! {
                [world]
                default-gamemode = "creative"
                difficulty = "peaceful"

                [gamerules]
                keep-inventory = true
                pvp = false

                [entities]
                mob-spawning = false
            },
        }
    }
}

impl std::fmt::Display for Preset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}
