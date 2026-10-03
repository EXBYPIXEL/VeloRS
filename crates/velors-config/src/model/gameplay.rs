//! `[entities]`, `[spawn-limits]`, `[physics]`, `[anticheat]`.
//!
//! Knockback/movement knob shapes follow PocketMine-MP and its PvP forks.

use serde::{Deserialize, Serialize};

use super::{check, check_range};
use crate::error::ValidationError;

/// `[entities]` — entity systems.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct EntitiesConfig {
    /// Master switch for all non-player entities.
    pub enabled: bool,
    /// Natural mob spawning.
    pub mob_spawning: bool,
    /// false = mobs exist but don't think (PvP arenas).
    pub mob_ai: bool,
    /// Cap on entities per chunk before spawns are refused.
    pub max_entities_per_chunk: u32,
    /// Ticks before a dropped item despawns (6000 = 5 minutes).
    pub item_despawn_ticks: u32,
    /// Radius in blocks within which dropped item stacks merge.
    pub item_merge_radius: f64,
}

impl Default for EntitiesConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            mob_spawning: true,
            mob_ai: true,
            max_entities_per_chunk: 64,
            item_despawn_ticks: 6000,
            item_merge_radius: 1.5,
        }
    }
}

impl EntitiesConfig {
    pub(crate) fn validate(&self, errors: &mut Vec<ValidationError>) {
        check(
            errors,
            "entities.item-merge-radius",
            self.item_merge_radius >= 0.0,
            "must not be negative",
        );
    }
}

/// `[spawn-limits]` — per-category mob caps, like pocketmine.yml's spawn-limits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct SpawnLimits {
    /// Hostile mob cap.
    pub monsters: u32,
    /// Passive animal cap.
    pub animals: u32,
    /// Water creature cap.
    pub water: u32,
    /// Ambient creature (bat) cap.
    pub ambient: u32,
}

impl Default for SpawnLimits {
    fn default() -> Self {
        Self {
            monsters: 70,
            animals: 10,
            water: 5,
            ambient: 15,
        }
    }
}

/// Who is authoritative over player movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MovementAuthority {
    /// Server validates and rewinds illegal movement (recommended).
    ServerAuthWithRewind,
    /// Server validates and corrects without rewind support.
    ServerAuth,
    /// Trust the client (fastest, unsafe on public servers).
    ClientAuth,
}

/// Knockback impulse applied on melee hits, in blocks/tick.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct KnockbackConfig {
    /// Horizontal knockback strength.
    pub horizontal: f64,
    /// Vertical knockback strength.
    pub vertical: f64,
}

impl Default for KnockbackConfig {
    fn default() -> Self {
        // Vanilla-equivalent base knockback per PocketMine Living::attack.
        Self {
            horizontal: 0.4,
            vertical: 0.4,
        }
    }
}

/// `[physics]` — movement and combat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct PhysicsConfig {
    /// Movement authority model.
    pub server_authoritative_movement: MovementAuthority,
    /// PvP knockback tuning.
    pub knockback: KnockbackConfig,
    /// Java-style 1.9 attack cooldown; false = Bedrock-style PvP.
    pub attack_cooldown: bool,
}

impl Default for PhysicsConfig {
    fn default() -> Self {
        Self {
            server_authoritative_movement: MovementAuthority::ServerAuthWithRewind,
            knockback: KnockbackConfig::default(),
            attack_cooldown: false,
        }
    }
}

impl PhysicsConfig {
    pub(crate) fn validate(&self, errors: &mut Vec<ValidationError>) {
        check(
            errors,
            "physics.knockback.horizontal",
            self.knockback.horizontal >= 0.0,
            "must not be negative",
        );
        check(
            errors,
            "physics.knockback.vertical",
            self.knockback.vertical >= 0.0,
            "must not be negative",
        );
    }
}

/// Response to detected cheating.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AnticheatAction {
    /// Rewind/correct the player silently.
    Correct,
    /// Kick the player.
    Kick,
    /// Only log the violation.
    LogOnly,
}

/// `[anticheat]` — server-side movement/combat validation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
pub struct AnticheatConfig {
    /// Validate movement and combat server-side.
    pub enabled: bool,
    /// Multiplier over vanilla max speed tolerated before action.
    pub max_speed_tolerance: f64,
    /// Melee reach limit in blocks (creative gets a bonus).
    pub reach_limit: f64,
    /// Detect unauthorized flight.
    pub fly_check: bool,
    /// What to do on detection.
    pub action: AnticheatAction,
}

impl Default for AnticheatConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_speed_tolerance: 1.2,
            reach_limit: 3.1,
            fly_check: true,
            action: AnticheatAction::Correct,
        }
    }
}

impl AnticheatConfig {
    pub(crate) fn validate(&self, errors: &mut Vec<ValidationError>) {
        check(
            errors,
            "anticheat.max-speed-tolerance",
            self.max_speed_tolerance >= 1.0,
            "must be at least 1.0 (1.0 = exactly vanilla speed)",
        );
        check_range(errors, "anticheat.reach-limit", self.reach_limit, 1.0, 10.0);
    }
}
