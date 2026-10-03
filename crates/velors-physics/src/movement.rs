//! Per-entity motion integration: gravity, drag, and friction.
//!
//! Formula per PocketMine `Entity::tryChangeMovement`: vertical motion has
//! gravity subtracted and drag applied (living entities apply drag *after*
//! gravity), horizontal motion is multiplied by friction (`1 - drag`), and a
//! grounded entity additionally multiplies horizontal motion by the block's
//! friction factor. Per-entity gravity/drag constants are pmmp's
//! `getInitialGravity`/`getInitialDragMultiplier`.

use velors_entity::Velocity;

/// The gravity and drag profile of an entity kind.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionProfile {
    /// Blocks/tick² subtracted from vertical motion each tick.
    pub gravity: f64,
    /// Drag multiplier (`friction = 1 - drag`).
    pub drag: f64,
    /// Whether drag applies before gravity (projectiles) or after (living).
    pub drag_before_gravity: bool,
}

impl MotionProfile {
    /// Living entities (players, mobs): gravity 0.08, drag 0.02, drag after gravity.
    pub const LIVING: Self = Self {
        gravity: 0.08,
        drag: 0.02,
        drag_before_gravity: false,
    };
    /// Dropped items / falling blocks: gravity 0.04, drag 0.02.
    pub const ITEM: Self = Self {
        gravity: 0.04,
        drag: 0.02,
        drag_before_gravity: false,
    };
    /// Arrows / thrown projectiles: gravity 0.05, drag 0.01, drag before gravity.
    pub const PROJECTILE: Self = Self {
        gravity: 0.05,
        drag: 0.01,
        drag_before_gravity: true,
    };
}

/// The default friction factor of a normal block top (vanilla 0.6).
pub const DEFAULT_GROUND_FRICTION: f64 = 0.6;

/// Applies one tick of gravity + drag + friction to `velocity`.
///
/// `on_ground` and `ground_friction` govern the horizontal slowdown: airborne
/// entities use only their drag friction, grounded ones additionally multiply
/// by the block friction (so ice is slippery, soul sand sticky).
pub fn apply_motion(
    velocity: &mut Velocity,
    profile: &MotionProfile,
    gravity_enabled: bool,
    on_ground: bool,
    ground_friction: f64,
) {
    let mut friction = 1.0 - profile.drag;

    let mut vy = velocity.y;
    if profile.drag_before_gravity {
        vy *= friction;
    }
    if gravity_enabled {
        vy -= profile.gravity;
    }
    if !profile.drag_before_gravity {
        vy *= friction;
    }

    if on_ground {
        friction *= ground_friction;
    }

    velocity.x *= friction;
    velocity.y = vy;
    velocity.z *= friction;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gravity_pulls_a_resting_living_entity_down() {
        let mut v = Velocity::default();
        apply_motion(
            &mut v,
            &MotionProfile::LIVING,
            true,
            false,
            DEFAULT_GROUND_FRICTION,
        );
        // vy = (0 - 0.08) * (1 - 0.02) = -0.0784
        assert!((v.y + 0.0784).abs() < 1e-9, "vy = {}", v.y);
    }

    #[test]
    fn disabled_gravity_leaves_vertical_motion_to_drag_only() {
        let mut v = Velocity {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        };
        apply_motion(
            &mut v,
            &MotionProfile::LIVING,
            false,
            false,
            DEFAULT_GROUND_FRICTION,
        );
        assert!((v.y - 0.98).abs() < 1e-9, "only drag: {}", v.y);
    }

    #[test]
    fn ground_friction_slows_horizontal_motion_more_than_air() {
        let mut air = Velocity {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        };
        let mut ground = air;
        apply_motion(
            &mut air,
            &MotionProfile::LIVING,
            true,
            false,
            DEFAULT_GROUND_FRICTION,
        );
        apply_motion(
            &mut ground,
            &MotionProfile::LIVING,
            true,
            true,
            DEFAULT_GROUND_FRICTION,
        );
        assert!(ground.x < air.x, "ground friction is stronger");
        // air: 1 * 0.98 = 0.98 ; ground: 1 * 0.98 * 0.6 = 0.588
        assert!((air.x - 0.98).abs() < 1e-9);
        assert!((ground.x - 0.588).abs() < 1e-9);
    }

    #[test]
    fn projectiles_apply_drag_before_gravity() {
        let mut v = Velocity {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        apply_motion(
            &mut v,
            &MotionProfile::PROJECTILE,
            true,
            false,
            DEFAULT_GROUND_FRICTION,
        );
        // drag-before: vy = (0 * 0.99) - 0.05 = -0.05
        assert!((v.y + 0.05).abs() < 1e-9, "vy = {}", v.y);
    }
}
