//! Physics, movement, and combat for Velors.
//!
//! Phase 7 delivers the server-authoritative motion and combat math: AABB
//! collision with slide-along-surface resolution ([`aabb`]), per-entity
//! gravity/drag/friction integration ([`movement`]), knockback + armor +
//! attack-cooldown combat ([`combat`]), and movement/reach validation for
//! anti-cheat ([`anticheat`]). These are pure functions over entity
//! components; the tick loop (Phase 8+) drives them each tick.

#![deny(missing_docs)]

pub mod aabb;
pub mod anticheat;
pub mod combat;
pub mod movement;

pub use aabb::{Aabb, MoveResult, move_box};
pub use anticheat::{MovementLimits, MovementVerdict, validate_move, within_reach};
pub use combat::{
    AttackCooldown, DEFAULT_ATTACK_COOLDOWN, DEFAULT_KNOCKBACK_FORCE,
    DEFAULT_KNOCKBACK_VERTICAL_LIMIT, apply_armor, apply_enchantment_protection, apply_knockback,
};
pub use movement::{DEFAULT_GROUND_FRICTION, MotionProfile, apply_motion};
pub use velors_entity::Position;
