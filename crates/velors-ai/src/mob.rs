//! Mob definitions and the [`MobState`] goals read and mutate.
//!
//! The first mob set (zombie, skeleton, cow, pig, creeper) is defined by a
//! small [`MobDef`] table — health, movement speed, hostility, and box size —
//! and its goal composition is assembled in [`crate::behavior`]. `MobState` is
//! the per-mob scratch the goal selector drives: current position, chosen
//! target, and the movement/look intents a goal writes for the tick loop to
//! apply through `velors-physics`.

use velors_entity::{NetworkId, Position};

/// The first-set mob kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MobKind {
    /// Hostile melee mob.
    Zombie,
    /// Hostile ranged mob.
    Skeleton,
    /// Hostile mob that explodes.
    Creeper,
    /// Passive farm mob.
    Cow,
    /// Passive farm mob.
    Pig,
}

/// Whether a mob is hostile, passive, or neutral (affects spawning + targeting).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Temperament {
    /// Attacks players on sight.
    Hostile,
    /// Never attacks.
    Passive,
}

/// A mob type's static parameters.
#[derive(Debug, Clone, Copy)]
pub struct MobDef {
    /// The kind.
    pub kind: MobKind,
    /// Bedrock actor identifier.
    pub identifier: &'static str,
    /// Maximum health.
    pub max_health: f32,
    /// Movement speed in blocks/tick.
    pub speed: f64,
    /// Bounding-box width.
    pub width: f64,
    /// Bounding-box height.
    pub height: f64,
    /// Hostile or passive.
    pub temperament: Temperament,
    /// Follow/target range in blocks (hostile mobs).
    pub follow_range: f64,
    /// Melee attack damage (0 for non-melee).
    pub attack_damage: f32,
}

impl MobKind {
    /// This kind's static definition.
    pub fn def(self) -> MobDef {
        match self {
            MobKind::Zombie => MobDef {
                kind: self,
                identifier: "minecraft:zombie",
                max_health: 20.0,
                speed: 0.23,
                width: 0.6,
                height: 1.95,
                temperament: Temperament::Hostile,
                follow_range: 35.0,
                attack_damage: 3.0,
            },
            MobKind::Skeleton => MobDef {
                kind: self,
                identifier: "minecraft:skeleton",
                max_health: 20.0,
                speed: 0.25,
                width: 0.6,
                height: 1.99,
                temperament: Temperament::Hostile,
                follow_range: 16.0,
                attack_damage: 2.0,
            },
            MobKind::Creeper => MobDef {
                kind: self,
                identifier: "minecraft:creeper",
                max_health: 20.0,
                speed: 0.25,
                width: 0.6,
                height: 1.7,
                temperament: Temperament::Hostile,
                follow_range: 16.0,
                attack_damage: 0.0, // damage comes from the explosion
            },
            MobKind::Cow => MobDef {
                kind: self,
                identifier: "minecraft:cow",
                max_health: 10.0,
                speed: 0.2,
                width: 0.9,
                height: 1.4,
                temperament: Temperament::Passive,
                follow_range: 0.0,
                attack_damage: 0.0,
            },
            MobKind::Pig => MobDef {
                kind: self,
                identifier: "minecraft:pig",
                max_health: 10.0,
                speed: 0.2,
                width: 0.9,
                height: 0.9,
                temperament: Temperament::Passive,
                follow_range: 0.0,
                attack_damage: 0.0,
            },
        }
    }

    /// True for hostile kinds.
    pub fn is_hostile(self) -> bool {
        self.def().temperament == Temperament::Hostile
    }
}

/// A movement intent a goal writes: walk toward a world position at some speed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoveIntent {
    /// Destination.
    pub target: Position,
    /// Speed multiplier applied to the mob's base speed.
    pub speed_multiplier: f64,
}

/// The per-mob AI scratch state the goal selector drives.
///
/// The tick loop reads `move_intent`/`look_at`/`attack` after ticking the
/// selector and applies them through the physics/entity layers, then clears
/// them for the next tick.
pub struct MobState {
    /// The mob's kind.
    pub kind: MobKind,
    /// Current position.
    pub position: Position,
    /// Current health.
    pub health: f32,
    /// The chosen target's id and position, if any.
    pub target: Option<(NetworkId, Position)>,
    /// A candidate target the tick loop offers (nearest player), if any.
    pub visible_player: Option<(NetworkId, Position)>,
    /// Movement intent for this tick (consumed by the tick loop).
    pub move_intent: Option<MoveIntent>,
    /// Look-at intent for this tick.
    pub look_at: Option<Position>,
    /// Attack intent for this tick (target id).
    pub attack: Option<NetworkId>,
    /// Deterministic per-mob RNG state (for wander direction, etc.).
    rng: u64,
}

impl MobState {
    /// A fresh state for a mob of `kind` at `position`.
    pub fn new(kind: MobKind, position: Position) -> Self {
        Self {
            kind,
            position,
            health: kind.def().max_health,
            target: None,
            visible_player: None,
            move_intent: None,
            look_at: None,
            attack: None,
            // Seed from the position so two mobs don't wander identically.
            rng: (position.x.to_bits() ^ position.z.to_bits().rotate_left(17)) | 1,
        }
    }

    /// The mob's static definition.
    pub fn def(&self) -> MobDef {
        self.kind.def()
    }

    /// Clears the per-tick intents (called by the tick loop after applying them).
    pub fn clear_intents(&mut self) {
        self.move_intent = None;
        self.look_at = None;
        self.attack = None;
    }

    /// A deterministic pseudo-random `f64` in `[0, 1)` (xorshift; AI wander
    /// only, never gameplay-critical randomness).
    #[allow(clippy::cast_precision_loss)] // >>11 leaves 53 bits, exact in f64
    pub fn next_random(&mut self) -> f64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definitions_are_consistent() {
        assert!(MobKind::Zombie.is_hostile());
        assert!(!MobKind::Cow.is_hostile());
        assert_eq!(MobKind::Zombie.def().identifier, "minecraft:zombie");
        assert!(MobKind::Zombie.def().attack_damage > 0.0);
        assert!(
            MobKind::Creeper.def().attack_damage.abs() < 1e-6,
            "creeper explodes"
        );
    }

    #[test]
    fn state_starts_at_full_health_with_no_target() {
        let state = MobState::new(MobKind::Pig, Position::new(0.0, 64.0, 0.0));
        assert!((state.health - 10.0).abs() < 1e-6);
        assert!(state.target.is_none());
        assert!(state.move_intent.is_none());
    }

    #[test]
    fn random_is_deterministic_and_in_range() {
        let mut a = MobState::new(MobKind::Cow, Position::new(1.0, 64.0, 2.0));
        let mut b = MobState::new(MobKind::Cow, Position::new(1.0, 64.0, 2.0));
        for _ in 0..100 {
            let v = a.next_random();
            assert!((0.0..1.0).contains(&v));
            assert!(
                (v - b.next_random()).abs() < 1e-12,
                "same seed, same stream"
            );
        }
        // Different positions -> different streams.
        let mut c = MobState::new(MobKind::Cow, Position::new(9.0, 64.0, 9.0));
        assert!((a.next_random() - c.next_random()).abs() > 1e-12);
    }
}
