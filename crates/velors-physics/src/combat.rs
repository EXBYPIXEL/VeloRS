//! Combat: knockback, armor damage reduction, and the attack cooldown.
//!
//! Formulas per PocketMine `Living::knockBack` and
//! `Living::applyDamageModifiers`: knockback normalizes the horizontal push
//! vector, halves existing motion, adds `force` along the push direction plus
//! `force` upward (clamped to the vertical limit); armor reduces final damage
//! by `armorPoints * 0.04` (the pre-1.9 PC system Bedrock still uses). The
//! attack cooldown gates re-hits and applies the "greater damage overrides"
//! rule during the cooldown window.

use velors_entity::Velocity;

/// Default knockback force (pmmp `DEFAULT_KNOCKBACK_FORCE`).
pub const DEFAULT_KNOCKBACK_FORCE: f64 = 0.4;
/// Default vertical knockback clamp (pmmp `DEFAULT_KNOCKBACK_VERTICAL_LIMIT`).
pub const DEFAULT_KNOCKBACK_VERTICAL_LIMIT: f64 = 0.4;
/// Default post-hit invulnerability window in ticks (pmmp `attackCooldown`).
pub const DEFAULT_ATTACK_COOLDOWN: u32 = 10;
/// Each armor point reduces incoming damage by 4%.
pub const ARMOR_REDUCTION_PER_POINT: f32 = 0.04;

/// Applies knockback to `motion` from a hit whose horizontal push is
/// `(dx, dz)` (attacker → victim), with the given force and vertical limit.
///
/// `resistance` is the victim's knockback-resistance attribute (0 = none,
/// 1 = immune); vanilla rolls against it, but the server-authoritative form
/// treats it as a probability the caller has already resolved — here a
/// resistance ≥ 1 cancels the push entirely and values in between scale it.
pub fn apply_knockback(
    motion: &mut Velocity,
    dx: f64,
    dz: f64,
    force: f64,
    vertical_limit: f64,
    resistance: f64,
) {
    let magnitude = (dx * dx + dz * dz).sqrt();
    if magnitude <= 0.0 || resistance >= 1.0 {
        return;
    }
    let scale = (1.0 - resistance).clamp(0.0, 1.0);
    let inv = 1.0 / magnitude;

    let mut vx = motion.x / 2.0;
    let mut vy = motion.y / 2.0;
    let mut vz = motion.z / 2.0;
    vx += dx * inv * force * scale;
    vy += force * scale;
    vz += dz * inv * force * scale;

    if vy > vertical_limit {
        vy = vertical_limit;
    }
    motion.x = vx;
    motion.y = vy;
    motion.z = vz;
}

/// Reduces `base_damage` by armor: the vanilla-Bedrock `points * 4%` model,
/// clamped so armor never heals. `armor_points` is the total on the victim
/// (0–20 for full vanilla armor).
pub fn apply_armor(base_damage: f32, armor_points: f32) -> f32 {
    let reduction = base_damage * armor_points.max(0.0) * ARMOR_REDUCTION_PER_POINT;
    (base_damage - reduction).max(0.0)
}

/// Reduces damage further by an enchantment protection factor (EPF), capped at
/// 20 EPF → 80% reduction, applied after armor (pmmp
/// `MODIFIER_ARMOR_ENCHANTMENTS`, deterministic upper bound without the RNG
/// roll — server-authoritative worst case for the attacker).
pub fn apply_enchantment_protection(damage: f32, epf: f32) -> f32 {
    let capped = epf.clamp(0.0, 20.0);
    (damage - damage * capped * ARMOR_REDUCTION_PER_POINT).max(0.0)
}

/// The attack cooldown state on a damageable entity.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AttackCooldown {
    /// Ticks remaining in the invulnerability window.
    ticks: u32,
    /// The base damage of the hit that started the current window.
    last_base_damage: f32,
}

impl AttackCooldown {
    /// Whether a new hit of `base_damage` lands right now.
    ///
    /// During the cooldown, vanilla only lets a *stronger* hit through, and
    /// only for the difference over the previous hit. Returns the damage that
    /// should actually apply (0 = the hit is fully absorbed).
    pub fn accept(&mut self, base_damage: f32) -> f32 {
        let base = base_damage.max(0.0);
        if self.ticks > 0 {
            let previous = self.last_base_damage;
            if base <= previous {
                return 0.0;
            }
            // Only the excess over the previous hit applies.
            let applied = base - previous;
            self.last_base_damage = base;
            self.ticks = DEFAULT_ATTACK_COOLDOWN;
            return applied;
        }
        self.last_base_damage = base;
        self.ticks = DEFAULT_ATTACK_COOLDOWN;
        base
    }

    /// Advances the cooldown one tick.
    pub fn tick(&mut self) {
        self.ticks = self.ticks.saturating_sub(1);
    }

    /// Whether the entity is currently in its post-hit invulnerability window.
    pub fn is_active(&self) -> bool {
        self.ticks > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knockback_pushes_away_and_up() {
        let mut motion = Velocity::default();
        // Attacker to the west (−x), so victim is pushed +x.
        apply_knockback(
            &mut motion,
            1.0,
            0.0,
            DEFAULT_KNOCKBACK_FORCE,
            DEFAULT_KNOCKBACK_VERTICAL_LIMIT,
            0.0,
        );
        assert!((motion.x - 0.4).abs() < 1e-9, "pushed +x: {}", motion.x);
        assert!((motion.y - 0.4).abs() < 1e-9, "pushed up: {}", motion.y);
        assert!(motion.z.abs() < 1e-9);
    }

    #[test]
    fn vertical_knockback_is_clamped() {
        let mut motion = Velocity {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        };
        apply_knockback(&mut motion, 1.0, 0.0, 0.4, 0.4, 0.0);
        // existing 1.0/2 = 0.5 + 0.4 = 0.9, clamped to 0.4.
        assert!((motion.y - 0.4).abs() < 1e-9);
    }

    #[test]
    fn full_resistance_cancels_knockback() {
        let mut motion = Velocity::default();
        apply_knockback(&mut motion, 1.0, 1.0, 0.4, 0.4, 1.0);
        assert_eq!(motion, Velocity::default());
    }

    #[test]
    fn zero_direction_does_nothing() {
        let mut motion = Velocity {
            x: 0.5,
            y: 0.0,
            z: 0.0,
        };
        apply_knockback(&mut motion, 0.0, 0.0, 0.4, 0.4, 0.0);
        assert!((motion.x - 0.5).abs() < 1e-9);
    }

    #[test]
    fn armor_reduces_damage_by_four_percent_per_point() {
        // 10 damage, 20 armor points -> 10 * (1 - 20*0.04) = 10 * 0.2 = 2.
        assert!((apply_armor(10.0, 20.0) - 2.0).abs() < 1e-6);
        // No armor -> unchanged.
        assert!((apply_armor(10.0, 0.0) - 10.0).abs() < 1e-6);
    }

    #[test]
    fn enchantment_protection_caps_at_eighty_percent() {
        assert!((apply_enchantment_protection(10.0, 20.0) - 2.0).abs() < 1e-6);
        // Over the cap still 80%.
        assert!((apply_enchantment_protection(10.0, 100.0) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn cooldown_blocks_weaker_rehits_and_lets_stronger_through() {
        let mut cd = AttackCooldown::default();
        assert!((cd.accept(4.0) - 4.0).abs() < 1e-6, "first hit lands fully");
        assert!(cd.is_active());
        // A weaker/equal hit during the window is absorbed.
        assert!(cd.accept(3.0).abs() < 1e-6);
        assert!(cd.accept(4.0).abs() < 1e-6);
        // A stronger hit lands for the difference only.
        assert!((cd.accept(7.0) - 3.0).abs() < 1e-6);
    }

    #[test]
    fn cooldown_expires_after_the_window() {
        let mut cd = AttackCooldown::default();
        cd.accept(5.0);
        for _ in 0..DEFAULT_ATTACK_COOLDOWN {
            cd.tick();
        }
        assert!(!cd.is_active());
        assert!(
            (cd.accept(2.0) - 2.0).abs() < 1e-6,
            "new hit lands after cooldown"
        );
    }
}
