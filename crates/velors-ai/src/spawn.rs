//! Mob spawning rules: the pure decision of whether a mob may spawn at a
//! candidate position, and per-category population caps.
//!
//! Rules follow vanilla Bedrock spawning (as documented on wiki.bedrock.dev and
//! implemented in pmmp): hostile mobs need a block light level ≤ 7 and a solid
//! opaque floor; passive (animal) mobs need light ≥ 7 on a grass floor. The
//! per-category caps mirror `[spawn-limits]` (monsters/animals/water/ambient).
//! This module decides; the tick loop supplies the world queries and counts.

use crate::mob::{MobKind, Temperament};

/// The spawn categories that share population caps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpawnCategory {
    /// Hostile monsters.
    Monster,
    /// Passive animals.
    Animal,
}

impl SpawnCategory {
    /// The category a mob kind spawns under.
    pub fn of(kind: MobKind) -> Self {
        match kind.def().temperament {
            Temperament::Hostile => SpawnCategory::Monster,
            Temperament::Passive => SpawnCategory::Animal,
        }
    }
}

/// The per-category population caps (from `[spawn-limits]`).
#[derive(Debug, Clone, Copy)]
pub struct SpawnCaps {
    /// Max monsters.
    pub monsters: u32,
    /// Max animals.
    pub animals: u32,
}

impl Default for SpawnCaps {
    fn default() -> Self {
        // pmmp/BDS defaults.
        Self {
            monsters: 70,
            animals: 10,
        }
    }
}

impl SpawnCaps {
    /// The cap for a category.
    pub fn cap(&self, category: SpawnCategory) -> u32 {
        match category {
            SpawnCategory::Monster => self.monsters,
            SpawnCategory::Animal => self.animals,
        }
    }
}

/// The world conditions at a candidate spawn position.
#[derive(Debug, Clone, Copy)]
pub struct SpawnConditions {
    /// Block light level at the spawn block (0–15).
    pub block_light: u8,
    /// Whether the floor below is a solid opaque block (mobs can stand).
    pub solid_floor: bool,
    /// Whether the floor below is grass (needed for animals).
    pub grass_floor: bool,
    /// Whether the two blocks at the position are passable (mob fits).
    pub space_clear: bool,
}

/// Max block light at which hostile mobs may spawn (vanilla Bedrock).
pub const MONSTER_MAX_LIGHT: u8 = 7;
/// Min block light at which animals may spawn (grass, daylight).
pub const ANIMAL_MIN_LIGHT: u8 = 7;

/// Whether a mob of `kind` may spawn given the conditions, the caps, and the
/// current live count in its category. Combines the light/floor rules with the
/// population cap — the single gate the tick loop calls per candidate.
pub fn can_spawn(
    kind: MobKind,
    conditions: &SpawnConditions,
    caps: &SpawnCaps,
    current_count: u32,
) -> bool {
    if !conditions.space_clear || !conditions.solid_floor {
        return false;
    }
    let category = SpawnCategory::of(kind);
    if current_count >= caps.cap(category) {
        return false;
    }
    match category {
        SpawnCategory::Monster => conditions.block_light <= MONSTER_MAX_LIGHT,
        SpawnCategory::Animal => {
            conditions.grass_floor && conditions.block_light >= ANIMAL_MIN_LIGHT
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dark_cave() -> SpawnConditions {
        SpawnConditions {
            block_light: 0,
            solid_floor: true,
            grass_floor: false,
            space_clear: true,
        }
    }

    fn sunny_meadow() -> SpawnConditions {
        SpawnConditions {
            block_light: 15,
            solid_floor: true,
            grass_floor: true,
            space_clear: true,
        }
    }

    #[test]
    fn monsters_spawn_in_the_dark_not_the_light() {
        let caps = SpawnCaps::default();
        assert!(can_spawn(MobKind::Zombie, &dark_cave(), &caps, 0));
        assert!(!can_spawn(MobKind::Zombie, &sunny_meadow(), &caps, 0));
    }

    #[test]
    fn animals_need_grass_and_light() {
        let caps = SpawnCaps::default();
        assert!(can_spawn(MobKind::Cow, &sunny_meadow(), &caps, 0));
        // No grass -> no animal spawn.
        let mut no_grass = sunny_meadow();
        no_grass.grass_floor = false;
        assert!(!can_spawn(MobKind::Cow, &no_grass, &caps, 0));
        // Dark -> no animal spawn.
        assert!(!can_spawn(MobKind::Cow, &dark_cave(), &caps, 0));
    }

    #[test]
    fn caps_block_over_population() {
        let caps = SpawnCaps {
            monsters: 5,
            animals: 3,
        };
        assert!(can_spawn(MobKind::Zombie, &dark_cave(), &caps, 4));
        assert!(
            !can_spawn(MobKind::Zombie, &dark_cave(), &caps, 5),
            "at cap"
        );
        assert!(
            !can_spawn(MobKind::Cow, &sunny_meadow(), &caps, 3),
            "at cap"
        );
    }

    #[test]
    fn no_floor_or_no_space_never_spawns() {
        let caps = SpawnCaps::default();
        let mut floating = dark_cave();
        floating.solid_floor = false;
        assert!(!can_spawn(MobKind::Zombie, &floating, &caps, 0));
        let mut cramped = dark_cave();
        cramped.space_clear = false;
        assert!(!can_spawn(MobKind::Zombie, &cramped, &caps, 0));
    }

    #[test]
    fn categories_map_correctly() {
        assert_eq!(SpawnCategory::of(MobKind::Creeper), SpawnCategory::Monster);
        assert_eq!(SpawnCategory::of(MobKind::Pig), SpawnCategory::Animal);
    }
}
