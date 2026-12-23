//! Living health/absorption limits and healing/query dispatch order.
//!
//! Production reach (live tree): `src/entities.rs`/`src/server.rs`
//! mob heal/set-health and `src/player.rs` player heal/attribute
//! refresh enter through the `attribute_health`, `player_health`
//! and `attribute_updates` Bedrock adapters, which dispatch here;
//! no caller outside this crate names this module, so the dispatch
//! functions and the `SyncedFloat` re-export are `pub(crate)`.
//! `HealthWorld` itself stays `pub` only because the public
//! `attribute_updates::UpdateWorld` trait has it as a supertrait.
pub trait HealthWorld {
    type Error;
    type Data: Copy;
    fn health(&mut self) -> Result<f32, Self::Error>;
    /// Captures the current synchronized-data object before attribute lookup.
    fn health_data(&self) -> Self::Data;
    fn max_health_attribute(&mut self) -> Result<f64, Self::Error>;
    fn max_absorption_attribute(&mut self) -> Result<f64, Self::Error>;
    fn store_health(&mut self, data: Self::Data, value: f32) -> Result<(), Self::Error>;
    fn store_absorption(&mut self, value: f32) -> Result<(), Self::Error>;
    fn dead_flag(&self) -> bool;
    fn dispatch_set_health(&mut self, value: f32) -> Result<(), Self::Error>;
}
/// Horizon `Mth.clamp(value, 0, max)` via its one owner,
/// `horizon_core::jmath::clamp_f32` (`value < min ? min :
/// Math.min(value, max)`), so signed zero matches Java
/// (`Math.min(+0, -0)` is `-0`). The single deliberate deviation
/// is a NaN maximum: vanilla `Math.min` would poison stored
/// health/absorption with NaN, but the unguarded Bedrock
/// player/attribute adapters pass resolved maxima straight
/// through, so a NaN maximum leaves a non-negative `value`
/// untouched (the lower bound still applies), except that an
/// infinite `value` saturates to `f32::MAX` instead of storing
/// infinite health/absorption -- the same corrupt-bound outcome
/// `maximum_f32` refuses for a finite above-range maximum, and
/// reachable here when a heal sum overflows under a NaN maximum.
/// A NaN value stays NaN, as in Java.
fn clamp(value: f32, max: f32) -> f32 {
    // No local `value < 0.0` pre-check: `clamp_f32` already
    // applies the lower bound (`value < min ? min : ...`), so
    // repeating it here only added a comparison/branch to every
    // set-health/set-absorption. Substituting `f32::MAX` for a
    // NaN maximum first keeps the outcomes identical: a negative
    // value under a NaN or a negative maximum still stores 0
    // (the lower bound wins), exactly as before.
    // One shared call site for both set-health/set-absorption.
    // `f32::min` returns the non-NaN operand, so a NaN maximum
    // becomes `f32::MAX` in one branchless min instead of an
    // `is_nan` test/select, and signed zero is preserved
    // (`min(-0.0, f32::MAX) == -0.0`). `maximum_f32` never
    // yields an infinite bound; this also caps a hypothetical
    // one, so infinite health/absorption is never stored. The
    // trailing `max` is the symmetric half: `min` alone let a
    // hypothetical `-inf` bound through, storing `-inf`
    // health/absorption; it now saturates to `-f32::MAX`, and
    // signed zero survives it too (`max(-0.0, -f32::MAX)` is
    // `-0.0`).
    let max = max.min(f32::MAX).max(-f32::MAX);
    horizon_core::jmath::clamp_f32(value, 0.0, max)
}
/// Narrow an `f64` attribute maximum to Horizon's float bound
/// without losing its sign/finiteness: the Bedrock adapters hand
/// over resolved `f64` maxima (the `attribute_updates` route
/// unguarded), so a plain `as f32` turns a tiny positive maximum
/// into `0.0` -- clamping a living entity to death / wiping the
/// absorption pool, the corrupt-maximum outcome the sibling
/// Bedrock adapters refuse -- and a finite maximum above
/// `f32::MAX` into an infinite bound that can store infinite
/// health/absorption. Saturate to the nearest representable
/// bound instead (smallest subnormal / `f32::MAX`, sign
/// preserved, so a nonzero maximum never narrows to a zero
/// bound -- a tiny negative maximum saturates to the negative
/// subnormal, not `-0.0`); a truly infinite maximum
/// saturates the same way, since the unguarded
/// `attribute_updates` route passes resolved maxima straight
/// through and an infinite bound would store infinite
/// health/absorption (and read a `f32::MAX`
/// health as hurt) exactly as the finite above-range bound
/// above would. NaN and signed zero narrow exactly as Horizon's
/// `(float)` cast does.
fn maximum_f32(maximum: f64) -> f32 {
    let narrowed = maximum as f32;
    if narrowed == 0.0 && maximum != 0.0 {
        // A nonzero maximum underflowed to a signed zero (NaN
        // cannot reach here: its narrowing is NaN, not zero, and
        // a signed-zero maximum compares equal to 0.0, so it
        // still narrows exactly as Horizon's cast does).
        f32::from_bits(1).copysign(narrowed)
    } else if narrowed.is_infinite() {
        f32::MAX.copysign(narrowed)
    } else {
        narrowed
    }
}
pub(crate) fn set_health<W: HealthWorld>(world: &mut W, value: f32) -> Result<(), W::Error> {
    let data = world.health_data();
    let maximum = maximum_f32(world.max_health_attribute()?);
    world.store_health(data, clamp(value, maximum))
}
pub(crate) fn set_absorption<W: HealthWorld>(world: &mut W, value: f32) -> Result<(), W::Error> {
    let maximum = maximum_f32(world.max_absorption_attribute()?);
    world.store_absorption(clamp(value, maximum))
}
pub(crate) fn heal<W: HealthWorld>(world: &mut W, amount: f32) -> Result<(), W::Error> {
    // Horizon gates on `amount > 0` before the health check (the
    // gate `attribute_health` had to duplicate locally): without
    // it here, the unguarded routes into this dispatch
    // (`PlayerAttributeHealth::heal`) let a negative amount damage
    // or kill and a NaN amount poison stored health to NaN.
    // Gating first also keeps a non-positive amount from touching
    // the fallible health read at all.
    if amount > 0.0 {
        let health = world.health()?;
        if health > 0.0 {
            world.dispatch_set_health(health + amount)?;
        }
    }
    Ok(())
}
pub(crate) fn is_hurt<W: HealthWorld>(world: &mut W) -> Result<bool, W::Error> {
    // One health read for both comparisons: unlike Horizon's pure
    // `getHealth()`, the harmonized read is fallible and `&mut`, so
    // a second read could fail or observe a different value than
    // the `> 0` gate saw. The `&&` still short-circuits the
    // max-health lookup at/below zero and for NaN.
    let health = world.health()?;
    Ok(health > 0.0 && health < maximum_f32(world.max_health_attribute()?))
}
pub(crate) fn is_dead_or_dying<W: HealthWorld>(world: &mut W) -> Result<bool, W::Error> {
    // Horizon order is `dead || getHealth() <= 0`: the dead flag
    // short-circuits first, so a dead entity still reports dying
    // even when the fallible health read would fail (the Bedrock
    // adapters' `unwrap_or(false)` would otherwise revive it).
    Ok(world.dead_flag() || world.health()? <= 0.0)
}
/// One synchronized Float data item: single owner in
/// `synced_floats` over the copied Horizon table; re-exported here
/// for the health bindings that borrow it.
pub(crate) use crate::synced_floats::SyncedFloat;

#[cfg(test)]
mod tests {
    use super::*;

    /// Stored-fields world mirroring the Bedrock adapters
    /// (`player_health::BedrockPlayerHealth`,
    /// `attribute_updates::BedrockAttributeUpdate`) that drive this
    /// module in production.
    struct Stored {
        health: f32,
        absorption: f32,
        max_health: f64,
        max_absorption: f64,
        dead: bool,
    }
    impl HealthWorld for Stored {
        type Error = std::convert::Infallible;
        type Data = ();
        fn health(&mut self) -> Result<f32, Self::Error> {
            Ok(self.health)
        }
        fn health_data(&self) -> Self::Data {}
        fn max_health_attribute(&mut self) -> Result<f64, Self::Error> {
            Ok(self.max_health)
        }
        fn max_absorption_attribute(&mut self) -> Result<f64, Self::Error> {
            Ok(self.max_absorption)
        }
        fn store_health(&mut self, _data: Self::Data, value: f32) -> Result<(), Self::Error> {
            self.health = value;
            Ok(())
        }
        fn store_absorption(&mut self, value: f32) -> Result<(), Self::Error> {
            self.absorption = value;
            Ok(())
        }
        fn dead_flag(&self) -> bool {
            self.dead
        }
        fn dispatch_set_health(&mut self, value: f32) -> Result<(), Self::Error> {
            set_health(self, value)
        }
    }
    fn stored(health: f32) -> Stored {
        Stored {
            health,
            absorption: 0.0,
            max_health: 20.0,
            max_absorption: 4.0,
            dead: false,
        }
    }

    #[test]
    fn set_health_and_absorption_clamp_to_attributes() {
        let mut world = stored(10.0);
        set_health(&mut world, 25.0).unwrap();
        assert_eq!(world.health, 20.0);
        set_health(&mut world, -3.0).unwrap();
        assert_eq!(world.health, 0.0);
        assert!(is_dead_or_dying(&mut world).unwrap());
        set_health(&mut world, 10.0).unwrap();
        assert!(is_hurt(&mut world).unwrap());
        set_absorption(&mut world, 9.0).unwrap();
        assert_eq!(world.absorption, 4.0);
        set_absorption(&mut world, -1.0).unwrap();
        assert_eq!(world.absorption, 0.0);
    }

    #[test]
    fn clamp_matches_mth_clamp_nan_and_signed_zero() {
        // NaN maximum: value passes through, health is not poisoned.
        let mut world = stored(10.0);
        world.max_health = f64::NAN;
        set_health(&mut world, 15.0).unwrap();
        assert_eq!(world.health, 15.0);
        world.max_absorption = f64::NAN;
        set_absorption(&mut world, 2.0).unwrap();
        assert_eq!(world.absorption, 2.0);
        // NaN value still stores NaN, as Java does.
        let mut world = stored(10.0);
        set_health(&mut world, f32::NAN).unwrap();
        assert!(world.health.is_nan());
        // The NaN-maximum guard still applies the lower bound.
        let mut world = stored(10.0);
        world.max_health = f64::NAN;
        set_health(&mut world, -3.0).unwrap();
        assert_eq!(world.health, 0.0);
        // Signed zero matches Java `Math.min(+0, -0) == -0` through
        // the shared `jmath::clamp_f32` owner, for both call sites.
        let mut world = stored(10.0);
        world.max_health = -0.0;
        set_health(&mut world, 0.0).unwrap();
        assert_eq!(world.health.to_bits(), (-0.0f32).to_bits());
        set_health(&mut world, -0.0).unwrap();
        assert_eq!(world.health.to_bits(), (-0.0f32).to_bits());
        world.max_absorption = -0.0;
        set_absorption(&mut world, 0.0).unwrap();
        assert_eq!(world.absorption.to_bits(), (-0.0f32).to_bits());
        // Negative maximum still caps positive values to it.
        let mut world = stored(10.0);
        world.max_health = -5.0;
        set_health(&mut world, 10.0).unwrap();
        assert_eq!(world.health, -5.0);
    }

    #[test]
    fn maximum_narrowing_never_kills_wipes_or_stores_infinity() {
        // Tiny positive f64 maxima underflow to 0.0f32 under a
        // plain cast; the bound saturates to the smallest
        // positive subnormal, so set_health does not kill and
        // set_absorption does not wipe the pool.
        let mut world = stored(10.0);
        world.max_health = 1.0e-320;
        set_health(&mut world, 10.0).unwrap();
        assert_eq!(world.health, f32::from_bits(1));
        assert!(!is_dead_or_dying(&mut world).unwrap());
        assert!(!is_hurt(&mut world).unwrap());
        world.max_absorption = 1.0e-320;
        set_absorption(&mut world, 2.0).unwrap();
        assert_eq!(world.absorption, f32::from_bits(1));
        // A finite maximum above f32::MAX saturates to f32::MAX
        // instead of an infinite bound storing infinite health.
        let mut world = stored(10.0);
        world.max_health = 1.0e300;
        set_health(&mut world, f32::INFINITY).unwrap();
        assert_eq!(world.health, f32::MAX);
        assert!(!is_hurt(&mut world).unwrap());
        world.max_absorption = 1.0e300;
        set_absorption(&mut world, f32::INFINITY).unwrap();
        assert_eq!(world.absorption, f32::MAX);
    }

    #[test]
    fn infinite_value_or_maximum_never_stores_infinity() {
        // A NaN maximum passes a non-negative value through, but an
        // infinite value (directly, or a heal sum overflowing
        // under that maximum) saturates to f32::MAX instead of
        // storing infinite health/absorption.
        let mut world = stored(10.0);
        world.max_health = f64::NAN;
        world.max_absorption = f64::NAN;
        set_health(&mut world, f32::INFINITY).unwrap();
        assert_eq!(world.health, f32::MAX);
        set_absorption(&mut world, f32::INFINITY).unwrap();
        assert_eq!(world.absorption, f32::MAX);
        heal(&mut world, f32::MAX).unwrap();
        assert_eq!(world.health, f32::MAX);
        // A truly infinite maximum saturates like a finite
        // above-range one: no infinite store, and a f32::MAX
        // health reads full rather than hurt.
        let mut world = stored(10.0);
        world.max_health = f64::INFINITY;
        world.max_absorption = f64::INFINITY;
        set_health(&mut world, f32::INFINITY).unwrap();
        assert_eq!(world.health, f32::MAX);
        assert!(!is_hurt(&mut world).unwrap());
        set_absorption(&mut world, f32::INFINITY).unwrap();
        assert_eq!(world.absorption, f32::MAX);
        // The negative side saturates with its sign, as a finite
        // below-range maximum already did, never -infinity.
        let mut world = stored(10.0);
        world.max_health = f64::NEG_INFINITY;
        set_health(&mut world, 10.0).unwrap();
        assert_eq!(world.health, -f32::MAX);
    }

    #[test]
    fn tiny_negative_maximum_narrows_to_negative_subnormal_not_zero() {
        // Regression: the underflow saturation used to apply only
        // to tiny positive maxima, so a tiny negative maximum
        // narrowed to a `-0.0` bound and stored `-0.0`
        // health/absorption -- a nonzero maximum collapsing to a
        // zero bound. It now saturates symmetrically to the
        // negative smallest subnormal (still dead / no pool, as a
        // negative maximum requires).
        let mut world = stored(10.0);
        world.max_health = -1.0e-320;
        set_health(&mut world, 10.0).unwrap();
        assert_eq!(world.health, -f32::from_bits(1));
        assert!(is_dead_or_dying(&mut world).unwrap());
        world.max_absorption = -1.0e-320;
        set_absorption(&mut world, 2.0).unwrap();
        assert_eq!(world.absorption, -f32::from_bits(1));
        // A signed-zero maximum is not an underflow: it still
        // narrows exactly as Horizon's cast does.
        let mut world = stored(10.0);
        world.max_health = -0.0;
        set_health(&mut world, 10.0).unwrap();
        assert_eq!(world.health.to_bits(), (-0.0f32).to_bits());
    }

    #[test]
    fn clamp_lower_bound_wins_under_negative_or_nan_maximum() {
        // Regression for dropping the local `value < 0.0`
        // pre-check in `clamp` (the shared `clamp_f32` owner
        // applies the lower bound): a negative value still stores
        // 0 even when the maximum is negative or NaN, for both
        // call sites, instead of storing the negative maximum.
        let mut world = stored(10.0);
        world.max_health = -5.0;
        world.max_absorption = -5.0;
        set_health(&mut world, -3.0).unwrap();
        assert_eq!(world.health, 0.0);
        set_absorption(&mut world, -3.0).unwrap();
        assert_eq!(world.absorption, 0.0);
        let mut world = stored(10.0);
        world.max_health = f64::NAN;
        world.max_absorption = f64::NAN;
        set_health(&mut world, f32::NEG_INFINITY).unwrap();
        assert_eq!(world.health, 0.0);
        set_absorption(&mut world, f32::NEG_INFINITY).unwrap();
        assert_eq!(world.absorption, 0.0);
    }

    #[test]
    fn clamp_nan_maximum_substitution_preserves_zero_sign_and_nan() {
        // Regression for substituting `f32::MAX` for a NaN maximum
        // before the single shared `clamp_f32` call: a NaN value
        // still stores NaN (as Java does), and signed zero passes
        // through with its sign instead of collapsing to `+0.0`,
        // at both call sites.
        let mut world = stored(10.0);
        world.max_health = f64::NAN;
        world.max_absorption = f64::NAN;
        set_health(&mut world, f32::NAN).unwrap();
        assert!(world.health.is_nan());
        set_absorption(&mut world, f32::NAN).unwrap();
        assert!(world.absorption.is_nan());
        set_health(&mut world, -0.0).unwrap();
        assert_eq!(world.health.to_bits(), (-0.0f32).to_bits());
        set_health(&mut world, 0.0).unwrap();
        assert_eq!(world.health.to_bits(), 0.0f32.to_bits());
        set_absorption(&mut world, -0.0).unwrap();
        assert_eq!(world.absorption.to_bits(), (-0.0f32).to_bits());
        set_absorption(&mut world, 0.0).unwrap();
        assert_eq!(world.absorption.to_bits(), 0.0f32.to_bits());
    }

    #[test]
    fn clamp_min_substitution_preserves_nan_zero_and_caps_infinity() {
        // Regression for replacing the `is_nan` test/select with
        // `max.min(f32::MAX)`: NaN maximum still passes values
        // (with zero sign intact), a `-0.0` maximum still wins
        // over `+0.0`, and an infinite maximum caps at `±f32::MAX`.
        assert_eq!(clamp(10.0, f32::NAN), 10.0);
        assert_eq!(clamp(-0.0, f32::NAN).to_bits(), (-0.0f32).to_bits());
        assert_eq!(clamp(0.0, -0.0).to_bits(), (-0.0f32).to_bits());
        assert_eq!(clamp(f32::INFINITY, f32::INFINITY), f32::MAX);
        assert_eq!(clamp(-3.0, f32::NAN), 0.0);
        // Symmetric cap: a hypothetical `-inf` bound saturates
        // to `-f32::MAX` instead of storing `-inf` (the `min`
        // alone let it through), while the lower bound still
        // wins for a negative value and a NaN value stays NaN.
        assert_eq!(clamp(10.0, f32::NEG_INFINITY), -f32::MAX);
        assert_eq!(clamp(-3.0, f32::NEG_INFINITY).to_bits(), 0.0f32.to_bits());
        assert!(clamp(f32::NAN, f32::NEG_INFINITY).is_nan());
    }

    #[test]
    fn heal_dispatches_only_above_zero_and_clamps() {
        let mut world = stored(19.5);
        heal(&mut world, 1.0).unwrap();
        assert_eq!(world.health, 20.0);
        // Horizon gate: no heal dispatch at health <= 0 (the Bedrock
        // corrupt-restore heal-from-0 lives in `player_health`).
        let mut world = stored(0.0);
        heal(&mut world, 5.0).unwrap();
        assert_eq!(world.health, 0.0);
        let mut world = stored(20.0);
        assert!(!is_hurt(&mut world).unwrap());
        world.dead = true;
        assert!(is_dead_or_dying(&mut world).unwrap());
    }

    #[test]
    fn heal_non_positive_or_nan_amount_never_damages_or_poisons() {
        // The amount gate lives in this dispatch, so every route
        // (not just the locally gated `attribute_health` one) is
        // safe: negative amounts do not damage/kill, zero does not
        // clamp an over-max health down, and NaN does not poison
        // stored health.
        for amount in [-5.0, -0.0, 0.0, f32::NAN] {
            let mut world = stored(10.0);
            heal(&mut world, amount).unwrap();
            assert_eq!(world.health, 10.0);
        }
        let mut world = stored(25.0);
        heal(&mut world, 0.0).unwrap();
        assert_eq!(world.health, 25.0);
        // Gated before the health check: no health read, max
        // lookup, or store, so even a failing health read cannot
        // turn a non-positive heal into an error.
        let mut world = probe(10.0);
        world.fail_health = true;
        heal(&mut world, -1.0).unwrap();
        assert_eq!((world.health_reads, world.max_lookups, world.stores), (0, 0, 0));
    }

    #[test]
    fn synced_float_dirty_and_boxed_equality() {
        let mut synced = SyncedFloat::new(20.0);
        assert!(synced.is_default());
        assert_eq!(synced.take_dirty(), None);
        // Equal set without force: no dirty.
        synced.set(20.0, false, |_| Ok::<(), ()>(())).unwrap();
        assert_eq!(synced.take_dirty(), None);
        synced.set(18.0, false, |_| Ok::<(), ()>(())).unwrap();
        assert!(synced.is_dirty() && synced.item_dirty());
        assert_eq!(synced.take_dirty(), Some(18.0));
        assert_eq!(synced.take_dirty(), None);
        // Java boxed-float equality: NaN equals NaN, -0.0 != 0.0.
        let mut nan = SyncedFloat::new(f32::NAN);
        nan.set(f32::NAN, false, |_| Ok::<(), ()>(())).unwrap();
        assert_eq!(nan.take_dirty(), None);
        let mut zero = SyncedFloat::new(0.0);
        zero.set(-0.0, false, |_| Ok::<(), ()>(())).unwrap();
        assert_eq!(zero.take_dirty(), Some(-0.0));
    }

    /// Error/order probe: records whether the max-health lookup or
    /// a store was reached, and can fail each stage. Mirrors the
    /// fallible attribute-backed worlds (`AttributeHealth`,
    /// `PlayerAttributeHealth`) whose errors must propagate without
    /// a partial store.
    struct Probe {
        health: f32,
        dead: bool,
        fail_health: bool,
        fail_max: bool,
        fail_dispatch: bool,
        health_reads: usize,
        max_lookups: usize,
        stores: usize,
    }
    impl HealthWorld for Probe {
        type Error = &'static str;
        type Data = ();
        fn health(&mut self) -> Result<f32, Self::Error> {
            self.health_reads += 1;
            if self.fail_health {
                Err("health")
            } else {
                Ok(self.health)
            }
        }
        fn health_data(&self) -> Self::Data {}
        fn max_health_attribute(&mut self) -> Result<f64, Self::Error> {
            self.max_lookups += 1;
            if self.fail_max {
                Err("max")
            } else {
                Ok(20.0)
            }
        }
        fn max_absorption_attribute(&mut self) -> Result<f64, Self::Error> {
            Ok(4.0)
        }
        fn store_health(&mut self, _data: Self::Data, value: f32) -> Result<(), Self::Error> {
            self.stores += 1;
            self.health = value;
            Ok(())
        }
        fn store_absorption(&mut self, _value: f32) -> Result<(), Self::Error> {
            Ok(())
        }
        fn dead_flag(&self) -> bool {
            self.dead
        }
        fn dispatch_set_health(&mut self, value: f32) -> Result<(), Self::Error> {
            if self.fail_dispatch {
                Err("dispatch")
            } else {
                set_health(self, value)
            }
        }
    }
    fn probe(health: f32) -> Probe {
        Probe {
            health,
            dead: false,
            fail_health: false,
            fail_max: false,
            fail_dispatch: false,
            health_reads: 0,
            max_lookups: 0,
            stores: 0,
        }
    }

    #[test]
    fn errors_propagate_without_partial_store() {
        // A failing max-health lookup aborts set_health before any
        // store, leaving the previous health untouched.
        let mut world = probe(10.0);
        world.fail_max = true;
        assert_eq!(set_health(&mut world, 5.0), Err("max"));
        assert_eq!(world.health, 10.0);
        assert_eq!(world.stores, 0);
        // Heal dispatch failure propagates; no silent success.
        let mut world = probe(10.0);
        world.fail_dispatch = true;
        assert_eq!(heal(&mut world, 1.0), Err("dispatch"));
        assert_eq!(world.health, 10.0);
        // NaN health fails Horizon's `health > 0` heal gate, so no
        // dispatch (and no max lookup) happens at all.
        let mut world = probe(f32::NAN);
        heal(&mut world, 1.0).unwrap();
        assert!(world.health.is_nan());
        assert_eq!((world.max_lookups, world.stores), (0, 0));
    }

    #[test]
    fn is_hurt_short_circuits_before_max_lookup() {
        // At/below zero (and NaN) the max-health attribute is never
        // read, matching Java's `&&` order; a live hurt entity does
        // read it exactly for the comparison.
        for health in [0.0, -1.0, f32::NAN] {
            let mut world = probe(health);
            world.fail_max = true;
            assert!(!is_hurt(&mut world).unwrap());
            assert_eq!(world.max_lookups, 0);
        }
        let mut world = probe(10.0);
        assert!(is_hurt(&mut world).unwrap());
        assert_eq!(world.max_lookups, 1);
        // Both comparisons use that single health read.
        assert_eq!(world.health_reads, 1);
        // Dead-or-dying: NaN health alone is not dying in Horizon
        // (`NaN <= 0` is false) unless the dead flag is set.
        let mut world = probe(f32::NAN);
        assert!(!is_dead_or_dying(&mut world).unwrap());
    }

    #[test]
    fn dead_flag_short_circuits_before_health_read() {
        // Horizon `dead || getHealth() <= 0`: a dead entity reports
        // dying without touching the fallible health read, so a
        // missing/corrupt health value cannot turn it back alive
        // through the adapters' `unwrap_or(false)`.
        let mut world = probe(20.0);
        world.dead = true;
        world.fail_health = true;
        assert!(is_dead_or_dying(&mut world).unwrap());
        assert_eq!(world.health_reads, 0);
        // Not dead: the health read decides and its error propagates.
        let mut world = probe(20.0);
        world.fail_health = true;
        assert_eq!(is_dead_or_dying(&mut world), Err("health"));
        assert_eq!(world.health_reads, 1);
    }
}
