//! Bind health calculations to registered entity attributes and mutable data.
//!
//! Production output owner for live mob health is the `bedrock_*`
//! free functions below (called from the server/entities tick paths);
//! they run the copied Horizon `living_health` clamp/heal dispatch
//! over Bedrock `f64` fields. The generic `AttributeHealth` binding
//! has no production caller yet (tests only) and must not be read as
//! live; only its `HealthAttributes` trait is referenced by the
//! player-health/combat/damage bindings in this crate.
use crate::{
    attribute_map::ValueKind,
    attributes::{
        entity::{AttributeId, EntityAttributes, LookupError},
        live::{self, Key, LiveAttributes},
    },
    living_health::{self, HealthWorld, SyncedFloat},
};
use std::fmt;

#[derive(Debug)]
pub(crate) enum HealthError<E, A = LookupError> {
    Attribute(A),
    Observer(E),
}
impl<E: fmt::Display, A: fmt::Debug> fmt::Display for HealthError<E, A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Attribute(e) => write!(f, "health attribute lookup: {e:?}"),
            Self::Observer(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static, A: fmt::Debug> std::error::Error for HealthError<E, A> {}
/// Computed registered limits for a borrowed base LivingEntity health binding.
/// The borrow keeps the attribute map fixed. Virtual dispatch that can replace
/// the selected map belongs in a full HealthWorld implementation.
pub trait HealthAttributes {
    type Key: Clone;
    type Error;
    fn health_attribute_key(&self, name: &str) -> Option<Self::Key>;
    fn health_attribute_value(&mut self, key: Self::Key) -> Result<f64, Self::Error>;
}
impl HealthAttributes for EntityAttributes {
    type Key = AttributeId;
    type Error = LookupError;
    fn health_attribute_key(&self, name: &str) -> Option<AttributeId> {
        self.catalog().id(name)
    }
    fn health_attribute_value(&mut self, key: AttributeId) -> Result<f64, LookupError> {
        self.value(key)
    }
}
impl<G: FnMut() -> i32> HealthAttributes for LiveAttributes<G> {
    type Key = Key;
    type Error = live::Error;
    fn health_attribute_key(&self, name: &str) -> Option<Key> {
        self.key(name)
    }
    fn health_attribute_value(&mut self, key: Key) -> Result<f64, live::Error> {
        self.value(Some(key), ValueKind::Computed)
    }
}
pub(crate) trait HealthObserver {
    type Error;
    fn updated(&mut self, health: &mut SyncedFloat) -> Result<(), Self::Error>;
}
/// A borrow of living state, without inventing spawn or save initialization.
/// Absorption here uses base LivingEntity field storage. Player-specific
/// synchronized absorption requires a different storage binding.
pub(crate) struct AttributeHealth<'a, O, A: HealthAttributes = EntityAttributes> {
    attributes: &'a mut A,
    health: &'a mut SyncedFloat,
    absorption: &'a mut f32,
    dead: bool,
    observer: &'a mut O,
    max_health: A::Key,
    max_absorption: A::Key,
}
impl<'a, O: HealthObserver, A: HealthAttributes> AttributeHealth<'a, O, A> {
    pub fn new(
        attributes: &'a mut A,
        health: &'a mut SyncedFloat,
        absorption: &'a mut f32,
        dead: bool,
        observer: &'a mut O,
    ) -> Option<Self> {
        let max_health = attributes.health_attribute_key("minecraft:max_health")?;
        let max_absorption = attributes.health_attribute_key("minecraft:max_absorption")?;
        Some(Self {
            attributes,
            health,
            absorption,
            dead,
            observer,
            max_health,
            max_absorption,
        })
    }
    pub fn heal(&mut self, amount: f32) -> Result<(), HealthError<O::Error, A::Error>> {
        // Horizon `LivingEntity#heal` gates on `amount > 0` before
        // the health check; without it a negative heal damages.
        if amount > 0.0 {
            living_health::heal(self, amount)
        } else {
            Ok(())
        }
    }
    pub fn set_health(&mut self, value: f32) -> Result<(), HealthError<O::Error, A::Error>> {
        living_health::set_health(self, value)
    }
    pub fn set_absorption(&mut self, value: f32) -> Result<(), HealthError<O::Error, A::Error>> {
        living_health::set_absorption(self, value)
    }
    pub fn is_hurt(&mut self) -> Result<bool, HealthError<O::Error, A::Error>> {
        living_health::is_hurt(self)
    }
    pub fn is_dead_or_dying(&mut self) -> Result<bool, HealthError<O::Error, A::Error>> {
        living_health::is_dead_or_dying(self)
    }
    /// Horizon `LivingEntity#getHealth`: the synchronized health value.
    pub fn health(&self) -> f32 {
        self.health.value()
    }
    /// Horizon `LivingEntity#getMaxHealth`, narrowed to the bound
    /// the `living_health` dispatch actually clamps against (see
    /// `attribute_maximum_f32`): a plain `(float)` cast reported
    /// `0.0` for a tiny positive maximum while `set_health` stored
    /// the smallest subnormal above it, and infinity for a finite
    /// above-range maximum the dispatch caps at `f32::MAX` -- and
    /// this value is what a Bedrock output owner would send as
    /// the `minecraft:health` attribute max.
    pub fn max_health(&mut self) -> Result<f32, HealthError<O::Error, A::Error>> {
        Ok(attribute_maximum_f32(self.max_health_attribute()?))
    }
    /// Horizon `LivingEntity#getAbsorptionAmount` (base field storage).
    pub fn absorption(&self) -> f32 {
        *self.absorption
    }
    /// Horizon `LivingEntity#getMaxAbsorption` attribute value,
    /// narrowed to the dispatch clamp bound like `max_health`.
    pub fn max_absorption(&mut self) -> Result<f32, HealthError<O::Error, A::Error>> {
        Ok(attribute_maximum_f32(self.max_absorption_attribute()?))
    }
    /// Refresh the borrowed `dead` snapshot (Horizon reads the live flag in
    /// `isDeadOrDying`); callers rebind or update it each tick.
    pub fn set_dead_flag(&mut self, dead: bool) {
        self.dead = dead;
    }
}
impl<O: HealthObserver, A: HealthAttributes> HealthWorld for AttributeHealth<'_, O, A> {
    type Error = HealthError<O::Error, A::Error>;
    type Data = ();
    fn health(&mut self) -> Result<f32, Self::Error> {
        Ok(self.health.value())
    }
    fn health_data(&self) {}
    fn max_health_attribute(&mut self) -> Result<f64, Self::Error> {
        self.attributes
            .health_attribute_value(self.max_health.clone())
            .map_err(HealthError::Attribute)
    }
    fn max_absorption_attribute(&mut self) -> Result<f64, Self::Error> {
        self.attributes
            .health_attribute_value(self.max_absorption.clone())
            .map_err(HealthError::Attribute)
    }
    fn store_health(&mut self, _: (), value: f32) -> Result<(), Self::Error> {
        self.health
            .set(value, false, |health| self.observer.updated(health))
            .map_err(HealthError::Observer)
    }
    fn store_absorption(&mut self, value: f32) -> Result<(), Self::Error> {
        *self.absorption = value;
        Ok(())
    }
    fn dead_flag(&self) -> bool {
        self.dead
    }
    fn dispatch_set_health(&mut self, value: f32) -> Result<(), Self::Error> {
        living_health::set_health(self, value)
    }
}

/// f64 -> f32 conversion for values crossing into Horizon's float
/// dispatch/storage (and the Bedrock wire): a nonzero magnitude too
/// small for f32 saturates to the smallest subnormal of the same
/// sign instead of underflowing to zero. Without it a plugin
/// `entity.set_health(1e-320)` stores 0 and kills a living mob, a
/// tiny positive heal fails Horizon's `amount > 0` gate, and a tiny
/// absorption write wipes the pool -- none of which vanilla's float
/// storage can express (its smallest positive health is that same
/// subnormal). Corrupt maxima keep refusing writes instead; see
/// `BedrockLivingHealth::valid_max_health`. A `-0.0` (hand-edited
/// restore, plugin JSON) normalizes to `+0.0`, as vanilla's clamp
/// does: `f64::clamp(-0.0, 0.0, max)` returns `-0.0` itself, so
/// without this the health sync put `-0.0f32` on the wire and a
/// `set_health(-0.0)` fed `-0.0` into the dispatch, unlike the
/// tiny-negative writes that already clamp to `+0.0`.
/// Narrow an `f64` attribute maximum to the `f32` bound the
/// `living_health` dispatch clamps against (`maximum_f32` there,
/// private to that module): a nonzero magnitude too small for
/// `f32` saturates to the smallest subnormal of the same sign
/// instead of underflowing to a zero bound, and an above-range
/// magnitude saturates to `f32::MAX` of the same sign instead of
/// an infinite bound. NaN and signed zero narrow exactly as
/// Horizon's `(float)` cast does. Used by the `AttributeHealth`
/// maximum getters so the reported maximum is the bound writes
/// actually clamp to; the Bedrock adapters below refuse corrupt
/// maxima outright instead of reporting a saturated bound.
fn attribute_maximum_f32(value: f64) -> f32 {
    let cast = value as f32;
    if cast == 0.0 && value != 0.0 {
        // `cast` is +-0 here, so its sign is the value's sign.
        f32::from_bits(1).copysign(cast)
    } else if cast.is_infinite() {
        f32::MAX.copysign(cast)
    } else {
        cast
    }
}
fn f32_saturating(value: f64) -> f32 {
    if value == 0.0 {
        return 0.0;
    }
    let cast = value as f32;
    if cast == 0.0 && value != 0.0 {
        // `cast` is +-0 here, so its sign is the value's sign.
        f32::from_bits(1).copysign(cast)
    } else {
        cast
    }
}
/// Bedrock harmonization of base `LivingEntity` health for the live
/// server's non-player entities: health/absorption are `f64` fields
/// and the maxima are the already-resolved attribute values
/// (`minecraft:health` max / max-absorption pool cap), rather than
/// Java synchronized-data items behind a registered attribute map.
/// All clamp/heal/query ordering still runs through the copied
/// Horizon `living_health` dispatch above, so this adapter is the
/// single owner for mob health writes; resolving attribute
/// overrides/effects stays with the caller, as in Horizon's split
/// between attribute lookup and health storage. Corrupt maxima
/// (non-finite or non-positive, only reachable via a hand-edited
/// restore) refuse writes instead of poisoning health with NaN or
/// clamping a living mob to death.
pub struct BedrockLivingHealth<'a> {
    pub health: &'a mut f64,
    pub absorption: &'a mut f64,
    pub max_health: f64,
    pub max_absorption: f64,
    pub dead: bool,
}
impl BedrockLivingHealth<'_> {
    fn valid_max_health(&self) -> bool {
        // Also f32-representable: health/max cross to the Bedrock
        // wire (and Horizon's float storage) as f32, so a finite
        // f64 maximum above f32::MAX would sync as infinity, and a
        // positive maximum small enough to underflow to 0.0f32
        // would clamp a living mob to death in the f32 dispatch
        // instead of refusing the write like other corrupt maxima.
        self.max_health.is_finite()
            && self.max_health > 0.0
            && self.max_health <= f32::MAX as f64
            && (self.max_health as f32) > 0.0
    }
    /// Horizon `LivingEntity#heal`: only above zero, clamped to the
    /// max-health attribute. Returns the amount actually healed
    /// (negative only when an over-max health is clamped down, as
    /// Horizon's `setHealth` does).
    pub fn heal(&mut self, amount: f64) -> f64 {
        if self.dead
            || amount <= 0.0
            || !amount.is_finite()
            || !self.health.is_finite()
            || *self.health > f32::MAX as f64
            || !self.valid_max_health()
        {
            // Corrupt health refuses the write and reports no
            // heal; without this the delta below is NaN (NaN
            // health), -inf (infinite health clamped down to
            // the maximum), or a huge negative for finite health
            // above the f32 storage range, which reads back as
            // infinity through `health()`.
            return 0.0;
        }
        let before = *self.health;
        let _ = living_health::heal(self, f32_saturating(amount));
        if before > 0.0
            && before + amount >= self.max_health
            && *self.health != self.max_health
        {
            // The dispatch clamps against `f32(max_health)`, which
            // rounds a non-`f32`-representable maximum (e.g. 20.3)
            // down or up: a heal that reaches the maximum stored
            // that rounded bound instead of the maximum itself --
            // below it, so `health < max_health` callers (regen)
            // healed forever without ever topping up (the restore
            // below even kept a health already above the rounded
            // bound), or above it, leaving health over-max. The
            // live field is `f64` and can express the exact
            // maximum, so land on it; the wire sync casts it to
            // the same `f32` either way.
            *self.health = self.max_health;
        } else if before <= self.max_health && *self.health < before {
            // The live field is `f64` but the dispatch stores
            // `f32`: a health value between two `f32`s (reachable
            // from `f64` damage) rounds down in the dispatch, so
            // a heal smaller than that rounding error stored
            // less health than it started with -- a heal that
            // damages, contradicting the return contract above
            // (negative only for the over-max clamp). Keep the
            // exact field instead; the `f32` storage cannot
            // express the increment.
            *self.health = before;
        } else if before > 0.0
            && before <= self.max_health
            && *self.health > before + amount
        {
            // Symmetric rounding-up case: a health value (or a
            // heal amount) just below an `f32` rounds up in the
            // dispatch, so the stored health overshoots
            // `before + amount` -- a tiny heal of a health like
            // 0.99999999 (which reads as 1.0f32) created ~1e-8
            // health, more than the amount healed, breaking the
            // return contract above. Cap at the exact `f64`
            // sum; the exact-maximum branch above already owns
            // sums that reach the maximum.
            *self.health = before + amount;
        }
        *self.health - before
    }
    pub fn set_health(&mut self, value: f64) {
        if self.valid_max_health() && value.is_finite() {
            let _ = living_health::set_health(self, f32_saturating(value));
            if value >= self.max_health || *self.health > self.max_health {
                // Same exact-maximum landing as `heal`: the
                // dispatch clamps against `f32(max_health)`, so
                // an absolute set at/above a maximum `f32`
                // cannot express (e.g. 20.3 casts down, 20.1
                // casts up) stored the rounded bound -- below
                // the maximum, so `health < max_health` callers
                // (regen) treated a full mob as hurt, or above
                // it, leaving health over-max (a value just
                // below the maximum can also round up past it
                // in the dispatch, as in `set_absorption`). The
                // live field is `f64` and expresses the exact
                // maximum; the wire sync casts it to the same
                // `f32`.
                *self.health = self.max_health;
            }
        }
    }
    pub fn set_absorption(&mut self, value: f64) {
        // A corrupt maximum (non-finite, negative, or above the
        // f32 storage range, where it would clamp against
        // infinity and store an infinite pool) refuses the write
        // instead of clamping the pool to 0; a maximum of exactly
        // 0 is a real attribute value and still clamps. A positive
        // maximum small enough to underflow to 0.0f32 is likewise
        // corrupt for the f32 dispatch (same rule as
        // `valid_max_health`): it would wipe the pool to 0 exactly
        // like a real zero maximum, so refuse instead.
        if value.is_finite()
            && self.max_absorption.is_finite()
            && self.max_absorption >= 0.0
            && self.max_absorption <= f32::MAX as f64
            && (self.max_absorption == 0.0 || (self.max_absorption as f32) > 0.0)
        {
            let _ = living_health::set_absorption(self, f32_saturating(value));
            if value >= self.max_absorption || *self.absorption > self.max_absorption {
                // Same exact-maximum landing as `set_health`:
                // the dispatch clamps against
                // `f32(max_absorption)`, so a set at/above a
                // maximum `f32` cannot express (e.g. 4.1 casts
                // down, 4.3 casts up) stored the rounded bound
                // -- below the maximum, so a full pool read as
                // not full, or above it, leaving the pool
                // over-max (a value just below the maximum can
                // also round up past it in the dispatch). The
                // live field is `f64` and expresses the exact
                // maximum; the wire sync casts it to the same
                // `f32` either way.
                *self.absorption = self.max_absorption;
            }
        }
    }
    pub fn is_hurt(&mut self) -> bool {
        // Exact `f64` comparison, not the `f32` dispatch: a
        // health just below a maximum `f32` cannot express
        // (20.09999999 under 20.1, or a tiny positive health
        // under the smallest subnormal maximum) reads equal to
        // the maximum in `f32`, so the dispatch reported a mob
        // the exact-maximum heal/set landings above treat as
        // `health < max_health` (regen) as not hurt -- it would
        // never top up. A corrupt maximum still reads not hurt,
        // as the dispatch's empty-range maximum did.
        self.valid_max_health() && *self.health > 0.0 && *self.health < self.max_health
    }
    pub fn is_dead_or_dying(&mut self) -> bool {
        // NaN health (corrupt restore) syncs as dead 0, refuses
        // heal, and reads not hurt, but the f32 dispatch compares
        // `NaN <= 0` as false and reported it alive -- a mob no
        // caller could heal or bury. +inf stays alive (over-max,
        // syncs at the maximum).
        self.health.is_nan()
            || living_health::is_dead_or_dying(self).unwrap_or(false)
    }
    /// Bedrock `minecraft:health` attribute triple (min, current,
    /// max) for UpdateAttributes/AddActor: current clamped to
    /// `[0, max]`; NaN/-infinite health reads as 0, +infinite
    /// health is over-max and clamps to the maximum (the sibling
    /// `player_health::bedrock_snapshot_health` rule), and a
    /// corrupt maximum reads as an empty range, never NaN on the
    /// wire. A tiny positive
    /// current saturates to the smallest f32 subnormal instead of
    /// syncing as dead 0 (see `f32_saturating`), unless the maximum
    /// itself underflows to that empty range.
    pub fn health_sync(&self) -> (f32, f32, f32) {
        bedrock_health_sync(*self.health, self.max_health)
    }
}
impl HealthWorld for BedrockLivingHealth<'_> {
    type Error = std::convert::Infallible;
    type Data = ();
    fn health(&mut self) -> Result<f32, Self::Error> {
        // Saturating, so a restored tiny positive health still
        // reads alive/hurt and healable instead of 0.
        Ok(f32_saturating(*self.health))
    }
    fn health_data(&self) {}
    fn max_health_attribute(&mut self) -> Result<f64, Self::Error> {
        Ok(if self.valid_max_health() {
            self.max_health
        } else {
            0.0
        })
    }
    fn max_absorption_attribute(&mut self) -> Result<f64, Self::Error> {
        // Same f32-representability rule as `valid_max_health`:
        // a finite maximum above f32::MAX would clamp against
        // infinity in the f32 dispatch and store an infinite pool,
        // and a positive maximum underflowing to 0.0f32 must read
        // as the empty range explicitly, not via the cast.
        Ok(if self.max_absorption.is_finite()
            && self.max_absorption > 0.0
            && self.max_absorption <= f32::MAX as f64
            && (self.max_absorption as f32) > 0.0
        {
            self.max_absorption
        } else {
            0.0
        })
    }
    fn store_health(&mut self, _: (), value: f32) -> Result<(), Self::Error> {
        *self.health = value as f64;
        Ok(())
    }
    fn store_absorption(&mut self, value: f32) -> Result<(), Self::Error> {
        *self.absorption = value as f64;
        Ok(())
    }
    fn dead_flag(&self) -> bool {
        self.dead
    }
    fn dispatch_set_health(&mut self, value: f32) -> Result<(), Self::Error> {
        living_health::set_health(self, value)
    }
}
/// Production heal entry for a live Bedrock mob's fields; see
/// [`BedrockLivingHealth::heal`]. The absorption pool is untouched
/// (base living absorption is field storage, as above).
pub fn bedrock_living_heal(
    health: &mut f64,
    absorption: &mut f64,
    max_health: f64,
    dead: bool,
    amount: f64,
) -> f64 {
    BedrockLivingHealth {
        health,
        absorption,
        max_health,
        max_absorption: 0.0,
        dead,
    }
    .heal(amount)
}
/// Production `LivingEntity#setHealth` entry for a live Bedrock
/// mob's fields; see [`BedrockLivingHealth::set_health`]. This is
/// the single owner for absolute mob-health writes (plugin
/// `entity.set_health` included): clamped to `[0, max_health]`,
/// and a non-finite value or corrupt maximum refuses the write
/// instead of poisoning health or panicking a local
/// `f64::clamp(0.0, negative_max)`.
pub fn bedrock_living_set_health(
    health: &mut f64,
    absorption: &mut f64,
    max_health: f64,
    dead: bool,
    value: f64,
) {
    BedrockLivingHealth {
        health,
        absorption,
        max_health,
        max_absorption: 0.0,
        dead,
    }
    .set_health(value)
}
/// Production `minecraft:health` triple; see
/// [`BedrockLivingHealth::health_sync`].
pub fn bedrock_health_sync(health: f64, max_health: f64) -> (f32, f32, f32) {
    let max = if max_health.is_finite() && max_health > 0.0 {
        // Never infinity on the wire, even for a finite f64
        // maximum above the f32 range.
        max_health.min(f32::MAX as f64)
    } else {
        0.0
    };
    // Only NaN has no place in `[0, max]`; +inf clamps down to
    // the maximum like a finite over-max value (it previously
    // synced as 0, i.e. dead, while `is_dead_or_dying` on the
    // same field is false) and -inf clamps up to 0.
    let current = if health.is_nan() {
        0.0
    } else {
        health.clamp(0.0, max)
    };
    let max = max as f32;
    let current = if max > 0.0 {
        f32_saturating(current)
    } else {
        0.0
    };
    (0.0, current, max)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// (max_health, max_absorption) attribute values.
    struct FakeAttrs(f64, f64);
    impl HealthAttributes for FakeAttrs {
        type Key = &'static str;
        type Error = std::convert::Infallible;
        fn health_attribute_key(&self, name: &str) -> Option<&'static str> {
            match name {
                "minecraft:max_health" => Some("max_health"),
                "minecraft:max_absorption" => Some("max_absorption"),
                _ => None,
            }
        }
        fn health_attribute_value(&mut self, key: &'static str) -> Result<f64, Self::Error> {
            Ok(if key == "max_health" { self.0 } else { self.1 })
        }
    }
    struct Count(u32);
    impl HealthObserver for Count {
        type Error = std::convert::Infallible;
        fn updated(&mut self, _: &mut SyncedFloat) -> Result<(), Self::Error> {
            self.0 += 1;
            Ok(())
        }
    }
    #[test]
    fn horizon_clamps_and_observer_dirty() {
        let (mut attrs, mut hp, mut abs, mut obs) =
            (FakeAttrs(20.0, 4.0), SyncedFloat::new(10.0), 0.0f32, Count(0));
        let mut h = AttributeHealth::new(&mut attrs, &mut hp, &mut abs, false, &mut obs).unwrap();
        h.heal(100.0).unwrap();
        assert_eq!(h.health(), 20.0);
        assert_eq!(h.max_health().unwrap(), 20.0);
        assert!(!h.is_hurt().unwrap());
        // Horizon amount gate: a negative heal never damages.
        h.heal(-5.0).unwrap();
        assert_eq!(h.health(), 20.0);
        h.set_health(-5.0).unwrap();
        assert_eq!(h.health(), 0.0);
        assert!(h.is_dead_or_dying().unwrap());
        h.set_absorption(99.0).unwrap();
        assert_eq!(h.absorption(), 4.0);
        assert_eq!(h.max_absorption().unwrap(), 4.0);
        drop(h);
        assert_eq!(obs.0, 2); // heal + set_health, absorption is field-only
        assert!(hp.is_dirty());
        assert_eq!(hp.take_dirty(), Some(0.0));
    }
    #[test]
    fn attribute_maximum_getters_match_dispatch_clamp_bound() {
        // The getters must report the bound the dispatch clamps
        // writes to: a plain `as f32` cast reported 0.0 for a
        // tiny positive maximum while `set_health` stored the
        // smallest subnormal above the reported max, and
        // infinity for a finite above-range maximum the dispatch
        // caps at `f32::MAX`.
        let (mut attrs, mut hp, mut abs, mut obs) =
            (FakeAttrs(1.0e-320, 1.0e-320), SyncedFloat::new(0.0), 0.0f32, Count(0));
        let mut h = AttributeHealth::new(&mut attrs, &mut hp, &mut abs, false, &mut obs).unwrap();
        h.set_health(1.0).unwrap();
        h.set_absorption(1.0).unwrap();
        assert_eq!(h.health(), f32::from_bits(1));
        assert_eq!(h.max_health().unwrap(), f32::from_bits(1));
        assert_eq!(h.absorption(), f32::from_bits(1));
        assert_eq!(h.max_absorption().unwrap(), f32::from_bits(1));
        drop(h);
        let (mut attrs, mut hp, mut abs, mut obs) =
            (FakeAttrs(1.0e300, 1.0e300), SyncedFloat::new(0.0), 0.0f32, Count(0));
        let mut h = AttributeHealth::new(&mut attrs, &mut hp, &mut abs, false, &mut obs).unwrap();
        h.set_health(f32::MAX).unwrap();
        h.set_absorption(f32::MAX).unwrap();
        assert_eq!(h.health(), f32::MAX);
        assert_eq!(h.max_health().unwrap(), f32::MAX);
        assert_eq!(h.absorption(), f32::MAX);
        assert_eq!(h.max_absorption().unwrap(), f32::MAX);
        drop(h);
        // NaN and signed zero narrow exactly as Horizon's cast.
        let (mut attrs, mut hp, mut abs, mut obs) =
            (FakeAttrs(f64::NAN, -0.0), SyncedFloat::new(0.0), 0.0f32, Count(0));
        let mut h = AttributeHealth::new(&mut attrs, &mut hp, &mut abs, false, &mut obs).unwrap();
        assert!(h.max_health().unwrap().is_nan());
        assert_eq!(h.max_absorption().unwrap().to_bits(), (-0.0f32).to_bits());
    }
    #[test]
    fn bedrock_living_heal_clamps_and_refuses_corrupt() {
        let (mut hp, mut abs) = (18.0f64, 4.0f64);
        assert_eq!(bedrock_living_heal(&mut hp, &mut abs, 20.0, false, 5.0), 2.0);
        assert_eq!((hp, abs), (20.0, 4.0));
        // Horizon gate: no heal at/below zero, and a dead mob stays dead.
        hp = 0.0;
        assert_eq!(bedrock_living_heal(&mut hp, &mut abs, 20.0, false, 5.0), 0.0);
        hp = 10.0;
        assert_eq!(bedrock_living_heal(&mut hp, &mut abs, 20.0, true, 5.0), 0.0);
        // Horizon amount gate: zero/negative heal never damages.
        assert_eq!(bedrock_living_heal(&mut hp, &mut abs, 20.0, false, -5.0), 0.0);
        assert_eq!(bedrock_living_heal(&mut hp, &mut abs, 20.0, false, 0.0), 0.0);
        assert_eq!(hp, 10.0);
        // Corrupt health/max/amount never propagates NaN or kills.
        hp = f64::NAN;
        assert_eq!(bedrock_living_heal(&mut hp, &mut abs, 20.0, false, 5.0), 0.0);
        hp = 10.0;
        assert_eq!(bedrock_living_heal(&mut hp, &mut abs, f64::NAN, false, 5.0), 0.0);
        assert_eq!(bedrock_living_heal(&mut hp, &mut abs, 20.0, false, f64::INFINITY), 0.0);
        assert_eq!(hp, 10.0);
        // Infinite health: no -inf delta, no write.
        hp = f64::INFINITY;
        assert_eq!(bedrock_living_heal(&mut hp, &mut abs, 20.0, false, 5.0), 0.0);
        assert_eq!(hp, f64::INFINITY);
        // Finite health above the f32 storage range reads back as
        // infinity; refuse instead of clamping to max and
        // reporting a huge negative "heal".
        hp = 1.0e300;
        assert_eq!(bedrock_living_heal(&mut hp, &mut abs, 20.0, false, 5.0), 0.0);
        assert_eq!(hp, 1.0e300);
        // A positive maximum that underflows to 0.0f32 is corrupt
        // for the f32 dispatch: heal/set-health refuse instead of
        // clamping a living mob to 0.
        hp = 10.0;
        assert_eq!(bedrock_living_heal(&mut hp, &mut abs, 1.0e-320, false, 5.0), 0.0);
        bedrock_living_set_health(&mut hp, &mut abs, 1.0e-320, false, 5.0);
        assert_eq!(hp, 10.0);
        // A tiny positive heal amount saturates to the smallest
        // f32 subnormal instead of underflowing to 0 and failing
        // Horizon's `amount > 0` gate: over-max health still
        // clamps down through the dispatch, as vanilla's float
        // heal of that subnormal would.
        hp = 25.0;
        assert_eq!(
            bedrock_living_heal(&mut hp, &mut abs, 20.0, false, 1.0e-320),
            -5.0
        );
        assert_eq!(hp, 20.0);
        // A heal smaller than the f32 rounding error of a
        // non-f32-representable health (1.00000001 rounds to
        // 1.0f32 in the dispatch) must not damage: the exact
        // f64 field is kept and no heal is reported.
        hp = 1.00000001;
        assert_eq!(
            bedrock_living_heal(&mut hp, &mut abs, 20.0, false, 1.0e-320),
            0.0
        );
        assert_eq!(hp, 1.00000001);
        // Symmetric rounding-up case: a health just below an
        // `f32` (0.99999999 reads as 1.0f32 in the dispatch)
        // must not gain more than the heal amount -- a tiny
        // heal previously stored 1.0, creating ~1e-8 health.
        // The exact `f64` sum is kept (here unchanged, as the
        // amount is below one `f64` ulp of the health), and an
        // amount that itself rounds up in `f32` is likewise
        // capped at the exact sum instead of overshooting it.
        hp = 0.99999999;
        assert_eq!(
            bedrock_living_heal(&mut hp, &mut abs, 20.0, false, 1.0e-320),
            0.0
        );
        assert_eq!(hp, 0.99999999);
        hp = 1.0;
        assert_eq!(
            bedrock_living_heal(&mut hp, &mut abs, 20.0, false, 0.99999999),
            1.99999999 - 1.0
        );
        assert_eq!(hp, 1.99999999);
        // A heal that reaches a maximum `f32` cannot express
        // (20.3 casts down to 20.299999237..., 20.1 casts up to
        // 20.100000381...) lands on the exact `f64` maximum, not
        // the rounded dispatch bound: below it regen callers
        // (`health < max_health`) never topped up, above it
        // health sat over-max.
        hp = 10.0;
        assert_eq!(
            bedrock_living_heal(&mut hp, &mut abs, 20.3, false, 100.0),
            20.3 - 10.0
        );
        assert_eq!(hp, 20.3);
        hp = 10.0;
        assert_eq!(
            bedrock_living_heal(&mut hp, &mut abs, 20.1, false, 100.0),
            20.1 - 10.0
        );
        assert_eq!(hp, 20.1);
        // Already above the rounded bound but below the maximum:
        // the rounding-restore must not keep the mob below max
        // when the heal amount reaches it.
        hp = 20.2999995;
        assert_eq!(
            bedrock_living_heal(&mut hp, &mut abs, 20.3, false, 1.0),
            20.3 - 20.2999995
        );
        assert_eq!(hp, 20.3);
    }
    #[test]
    fn bedrock_living_set_health_clamps_and_refuses_corrupt() {
        let (mut hp, mut abs) = (10.0f64, 4.0f64);
        bedrock_living_set_health(&mut hp, &mut abs, 20.0, false, 25.0);
        assert_eq!((hp, abs), (20.0, 4.0));
        bedrock_living_set_health(&mut hp, &mut abs, 20.0, false, -3.0);
        assert_eq!(hp, 0.0);
        // Non-finite value / corrupt maximum refuse the write (a
        // local clamp(0.0, negative) would panic here).
        hp = 10.0;
        bedrock_living_set_health(&mut hp, &mut abs, 20.0, false, f64::NAN);
        bedrock_living_set_health(&mut hp, &mut abs, -20.0, false, 5.0);
        bedrock_living_set_health(&mut hp, &mut abs, f64::NAN, false, 5.0);
        assert_eq!(hp, 10.0);
        // A tiny positive value (reachable via plugin JSON)
        // saturates to the smallest f32 subnormal instead of
        // underflowing to 0 and killing a living mob; a tiny
        // negative value clamps to +0 like vanilla's float clamp,
        // not -0.
        bedrock_living_set_health(&mut hp, &mut abs, 20.0, false, 1.0e-320);
        assert_eq!(hp, f32::from_bits(1) as f64);
        bedrock_living_set_health(&mut hp, &mut abs, 20.0, false, -1.0e-320);
        assert_eq!(hp.to_bits(), 0.0f64.to_bits());
        // `-0.0` itself likewise stores `+0.0`, not a signed zero.
        bedrock_living_set_health(&mut hp, &mut abs, 20.0, false, -0.0);
        assert_eq!(hp.to_bits(), 0.0f64.to_bits());
        // An absolute set at/above a maximum `f32` cannot
        // express lands on the exact `f64` maximum (the `heal`
        // rule), not the rounded dispatch bound: 20.3 casts
        // down (full mob would read hurt to `health <
        // max_health` callers), 20.1 casts up (health would
        // sit over-max).
        bedrock_living_set_health(&mut hp, &mut abs, 20.3, false, 25.0);
        assert_eq!(hp, 20.3);
        bedrock_living_set_health(&mut hp, &mut abs, 20.1, false, 20.1);
        assert_eq!(hp, 20.1);
        // A value just below such a maximum rounds up past it
        // in the `f32` dispatch (20.09999999 casts to the same
        // 20.100000381...f32 as 20.1); it must land on the exact
        // maximum, not sit over-max (the `set_absorption` rule).
        bedrock_living_set_health(&mut hp, &mut abs, 20.1, false, 20.09999999);
        assert_eq!(hp, 20.1);
        // Sync never puts infinity on the wire.
        let (_, cur, max) = bedrock_health_sync(1.0e300, 1.0e300);
        assert!(cur.is_finite() && max.is_finite());
    }
    #[test]
    fn bedrock_living_sync_absorption_and_queries() {
        assert_eq!(bedrock_health_sync(25.0, 20.0), (0.0, 20.0, 20.0));
        assert_eq!(bedrock_health_sync(-3.0, 20.0), (0.0, 0.0, 20.0));
        // A restored `-0.0` health syncs as `+0.0f32`, never the
        // signed zero `f64::clamp(-0.0, 0.0, max)` would pass
        // through (`assert_eq!` cannot see the sign, so compare
        // bits).
        assert_eq!(bedrock_health_sync(-0.0, 20.0).1.to_bits(), 0);
        assert_eq!(bedrock_health_sync(f64::NAN, 20.0), (0.0, 0.0, 20.0));
        // +inf health is over-max, not dead: it clamps to the
        // maximum like a finite over-max value (sibling
        // `bedrock_snapshot_health` rule); -inf clamps to 0.
        assert_eq!(
            bedrock_health_sync(f64::INFINITY, 20.0),
            (0.0, 20.0, 20.0)
        );
        assert_eq!(
            bedrock_health_sync(f64::NEG_INFINITY, 20.0),
            (0.0, 0.0, 20.0)
        );
        assert_eq!(bedrock_health_sync(10.0, f64::NAN), (0.0, 0.0, 0.0));
        let (mut hp, mut abs) = (10.0f64, 0.0f64);
        let mut world = BedrockLivingHealth {
            health: &mut hp,
            absorption: &mut abs,
            max_health: 20.0,
            max_absorption: 4.0,
            dead: false,
        };
        world.set_absorption(99.0);
        assert_eq!(*world.absorption, 4.0);
        // Corrupt maximum preserves the pool instead of wiping it.
        world.max_absorption = f64::NAN;
        world.set_absorption(1.0);
        assert_eq!(*world.absorption, 4.0);
        // A finite maximum above the f32 range would clamp
        // against infinity and store an infinite pool; refuse.
        world.max_absorption = 1.0e300;
        world.set_absorption(1.0e300);
        assert_eq!(*world.absorption, 4.0);
        // A positive maximum that underflows to 0.0f32 is corrupt
        // for the f32 dispatch: refuse instead of wiping the pool
        // to 0 as a real zero maximum would.
        world.max_absorption = 1.0e-320;
        world.set_absorption(1.0);
        assert_eq!(*world.absorption, 4.0);
        // A maximum of exactly 0 is a real attribute value and
        // still clamps the pool to 0.
        world.max_absorption = 0.0;
        world.set_absorption(1.0);
        assert_eq!(*world.absorption, 0.0);
        world.max_absorption = 4.0;
        world.set_absorption(4.0);
        assert_eq!(*world.absorption, 4.0);
        // A tiny positive absorption value saturates to the
        // smallest f32 subnormal instead of wiping the pool to 0.
        world.set_absorption(1.0e-320);
        assert_eq!(*world.absorption, f32::from_bits(1) as f64);
        // A set at/above a maximum `f32` cannot express lands
        // on the exact `f64` maximum (the `set_health` rule),
        // not the rounded dispatch bound: 4.1 casts down (full
        // pool would read below max), 4.3 casts up (pool would
        // sit over-max), and a value just below 4.3 rounds up
        // past it in the `f32` dispatch.
        world.max_absorption = 4.1;
        world.set_absorption(99.0);
        assert_eq!(*world.absorption, 4.1);
        world.max_absorption = 4.3;
        world.set_absorption(4.3);
        assert_eq!(*world.absorption, 4.3);
        world.set_absorption(4.29999999);
        assert_eq!(*world.absorption, 4.3);
        world.max_absorption = 4.0;
        world.set_absorption(4.0);
        assert!(world.is_hurt());
        assert!(!world.is_dead_or_dying());
        // A restored tiny positive health reads alive and hurt,
        // and syncs as the smallest subnormal, not dead 0; with a
        // maximum that itself underflows, sync stays the empty
        // range.
        *world.health = 1.0e-320;
        assert!(!world.is_dead_or_dying());
        assert!(world.is_hurt());
        assert_eq!(
            bedrock_health_sync(1.0e-320, 20.0),
            (0.0, f32::from_bits(1), 20.0)
        );
        assert_eq!(bedrock_health_sync(1.0e-320, 1.0e-320), (0.0, 0.0, 0.0));
        world.set_health(0.0);
        assert!(world.is_dead_or_dying());
        // `is_hurt` compares the exact `f64` fields: a health
        // just below a maximum `f32` cannot express reads equal
        // to it in `f32` (20.09999999 and 20.1 share one `f32`;
        // a tiny positive health saturates to the smallest
        // subnormal maximum), so the `f32` dispatch reported
        // such a mob not hurt while `health < max_health`
        // regen callers still saw it below max.
        *world.health = 20.09999999;
        world.max_health = 20.1;
        assert!(world.is_hurt());
        *world.health = 20.1;
        assert!(!world.is_hurt());
        *world.health = 1.0e-320;
        world.max_health = f32::from_bits(1) as f64;
        assert!(world.is_hurt());
        // A corrupt maximum still reads not hurt.
        *world.health = 10.0;
        world.max_health = f64::NAN;
        assert!(!world.is_hurt());
        // NaN health syncs as dead 0 (above) and refuses heal;
        // it must also read dead, not alive via `NaN <= 0` being
        // false in the f32 dispatch. +inf stays alive over-max.
        *world.health = f64::NAN;
        world.max_health = 20.0;
        assert!(world.is_dead_or_dying());
        assert!(!world.is_hurt());
        *world.health = f64::INFINITY;
        assert!(!world.is_dead_or_dying());
        *world.health = 0.0;
        drop(world);
        assert_eq!((hp, abs), (0.0, 4.0));
    }
}
