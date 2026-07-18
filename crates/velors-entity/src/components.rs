//! Core entity components: the data an entity carries in the ECS.
//!
//! Component layout follows Dragonfly's entity model (position/velocity/
//! rotation as plain data, behavior in systems) rather than an inheritance
//! tree, which suits Rust's ownership and hecs's archetype storage.

/// A 3D position or vector (double precision, as Bedrock entity positions are).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    /// World X.
    pub x: f64,
    /// World Y.
    pub y: f64,
    /// World Z.
    pub z: f64,
}

impl Position {
    /// A position at the given coordinates.
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    /// Squared distance to another position (cheap; no sqrt).
    pub fn distance_sq(&self, other: &Self) -> f64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        let dz = self.z - other.z;
        dx * dx + dy * dy + dz * dz
    }
}

/// Linear velocity in blocks/tick.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Velocity {
    /// X component.
    pub x: f64,
    /// Y component.
    pub y: f64,
    /// Z component.
    pub z: f64,
}

/// Head/body rotation in degrees.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rotation {
    /// Yaw (body facing).
    pub yaw: f32,
    /// Pitch (head tilt).
    pub pitch: f32,
    /// Head yaw (independent head turn).
    pub head_yaw: f32,
}

/// Health with a maximum.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Health {
    /// Current health points.
    pub current: f32,
    /// Maximum health points.
    pub max: f32,
}

impl Health {
    /// Full health at `max` points.
    pub fn full(max: f32) -> Self {
        Self { current: max, max }
    }

    /// Applies `amount` of damage, clamped at 0; returns true if now dead.
    pub fn damage(&mut self, amount: f32) -> bool {
        self.current = (self.current - amount).max(0.0);
        self.is_dead()
    }

    /// Heals `amount`, clamped at `max`.
    pub fn heal(&mut self, amount: f32) {
        self.current = (self.current + amount).min(self.max);
    }

    /// True at zero health.
    pub fn is_dead(&self) -> bool {
        self.current <= 0.0
    }
}

/// The entity's type identifier (Bedrock actor identifier, e.g. `minecraft:zombie`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntityKind(pub String);

impl EntityKind {
    /// A kind from a namespaced identifier.
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }
}

/// The network runtime + unique ids assigned to a spawned entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetworkId {
    /// Unique entity id (stable, signed).
    pub unique: i64,
    /// Runtime entity id (unsigned, used in most packets).
    pub runtime: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_is_symmetric_and_zero_at_self() {
        let a = Position::new(0.0, 64.0, 0.0);
        let b = Position::new(3.0, 64.0, 4.0);
        assert!((a.distance_sq(&b) - 25.0).abs() < 1e-9);
        assert!((b.distance_sq(&a) - 25.0).abs() < 1e-9);
        assert!(a.distance_sq(&a).abs() < 1e-9);
    }

    #[test]
    fn health_clamps_at_bounds() {
        let mut hp = Health::full(20.0);
        assert!(!hp.damage(5.0));
        assert!((hp.current - 15.0).abs() < 1e-6);
        hp.heal(100.0);
        assert!((hp.current - 20.0).abs() < 1e-6, "clamped to max");
        assert!(hp.damage(999.0));
        assert!(hp.current.abs() < 1e-6);
        assert!(hp.is_dead());
    }
}
