//! Copied verbatim from Horizon `horizon-client/src/entity_rules.rs`.
//! PURPOSE: `Entity`'s gravity and fluid-push rules, decided once for every kind.
//! WHY: each kind used to check its own `NoGravity` flag and pick its own
//! number, so a kind that forgot the check ignored the flag (#6481).
//! REFS: vanilla `Entity.isNoGravity`, `getDefaultGravity`, `getGravity`,
//! `applyGravity`, `isPushedByFluid`, `getAirDrag`; issue #6509, slice #6544.
//! LOGS: none. READS-BY: the kinds' ticks in this crate and in `game/`.
//! ENDS-WHEN: kinds share one stored `Entity` state and this folds into it.
use horizon_core::geometry::Vec3;

/// `Entity.scale(getAirDrag())`: 0.98F, widened before it scales double motion.
pub fn scale_air_drag(velocity: Vec3) -> Vec3 {
    let drag = f64::from(0.98_f32);
    Vec3::new(velocity.x * drag, velocity.y * drag, velocity.z * drag)
}

/// The rules vanilla's `Entity` answers for every kind. A kind overrides one
/// only where its vanilla class does; the defaults are `Entity`'s.
pub trait EntityRules {
    /// `Entity.isNoGravity` (`NoGravity` in the save).
    fn is_no_gravity(&self) -> bool {
        false
    }
    /// `Entity.getDefaultGravity`.
    fn get_default_gravity(&self) -> f64 {
        0.0
    }
    /// `Entity.getGravity`: none with `NoGravity`, else the kind's default.
    /// `applyGravity` subtracts this from the vertical velocity.
    fn get_gravity(&self) -> f64 {
        if self.is_no_gravity() {
            return 0.0;
        }
        let gravity = self.get_default_gravity();
        // A kind's default can be data-derived (attribute/save), and a
        // non-finite value would poison the velocity permanently:
        // `velocity.y -= NaN` (or inf) never recovers on later ticks.
        // Gravity is decided once here, so a corrupt default rests at
        // no gravity instead. Finite values pass through unchanged,
        // including negative (upward) gravity.
        if gravity.is_finite() {
            gravity
        } else {
            0.0
        }
    }
    /// `Entity.isPushedByFluid`.
    fn is_pushed_by_fluid(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_ticks_of_air_drag_match_vanilla_0_98f() {
        // Issue #6814: 0.1 × 0.98F⁴ is 0.09223682318…, not 0.1 × 0.98⁴ as f64.
        let mut v = Vec3::new(0.1, 0.0, 0.0);
        for _ in 0..4 {
            v = scale_air_drag(v);
        }
        assert_eq!(v.x.to_bits(), 0x3fb7_9cd5_1b0c_538e);
        assert_eq!(v.y.to_bits(), 0);
        assert_eq!(v.z.to_bits(), 0);
    }

    struct Kind {
        no_gravity: bool,
        default_gravity: f64,
    }

    impl EntityRules for Kind {
        fn is_no_gravity(&self) -> bool {
            self.no_gravity
        }
        fn get_default_gravity(&self) -> f64 {
            self.default_gravity
        }
    }

    #[test]
    fn non_finite_default_gravity_rests_at_zero_instead_of_poisoning_velocity() {
        for default_gravity in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let kind = Kind {
                no_gravity: false,
                default_gravity,
            };
            assert_eq!(kind.get_gravity().to_bits(), 0.0_f64.to_bits());
        }
        // Finite defaults pass through unchanged, negative included,
        // and `NoGravity` still wins over any default.
        let falling = Kind {
            no_gravity: false,
            default_gravity: 0.04,
        };
        assert_eq!(falling.get_gravity().to_bits(), 0.04_f64.to_bits());
        let rising = Kind {
            no_gravity: false,
            default_gravity: -0.08,
        };
        assert_eq!(rising.get_gravity().to_bits(), (-0.08_f64).to_bits());
        let exempt = Kind {
            no_gravity: true,
            default_gravity: f64::NAN,
        };
        assert_eq!(exempt.get_gravity().to_bits(), 0.0_f64.to_bits());
    }
}
