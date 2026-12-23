//! Player absorption uses virtual synchronized-data access, unlike base living
//! absorption field storage. Health keeps its direct synchronized-data access.
//!
//! Live wiring (grep-verified, no re-exports): `bedrock_max_health`,
//! `bedrock_snapshot_health` and `bedrock_heal` are called from
//! `src/player.rs` (`max_health`/`snapshot_health`/`heal`);
//! `PlayerAttributeHealth`/`PlayerFloatIds`/`PlayerHealthError` are
//! called from `server_player_damage` (itself called from
//! `src/server.rs`), and `PlayerFloatIds` from `server_player_combat`.
//! `BedrockPlayerHealth` and the `PlayerHealthWorld` dispatch helpers
//! are crate-internal adapters behind `bedrock_heal`, not a public
//! entry point.
use crate::{
    attribute_health::HealthAttributes,
    attributes::entity::{EntityAttributes, LookupError},
    compression::invalid,
    living_health::{self, HealthWorld},
    synced_floats::{DataError, Observer, SyncedFloats},
};
use std::{fmt, io};
pub(crate) trait PlayerHealthWorld: HealthWorld {
    fn entity_data(&mut self) -> Result<Self::Data, Self::Error>;
    fn read_absorption(&mut self, data: Self::Data) -> Result<f32, Self::Error>;
    fn write_absorption(&mut self, data: Self::Data, value: f32) -> Result<(), Self::Error>;
}
pub(crate) fn absorption<W: PlayerHealthWorld>(world: &mut W) -> Result<f32, W::Error> {
    let data = world.entity_data()?;
    world.read_absorption(data)
}
pub(crate) fn internal_set_absorption<W: PlayerHealthWorld>(
    world: &mut W,
    value: f32,
) -> Result<(), W::Error> {
    let data = world.entity_data()?;
    world.write_absorption(data, value)
}
#[derive(Clone, Copy, Debug)]
pub struct PlayerFloatIds {
    pub health: u8,
    pub absorption: u8,
}
#[derive(Debug)]
pub enum PlayerHealthError<E, A = LookupError> {
    Attribute(A),
    Data(DataError<E>),
}
impl<E: fmt::Display, A: fmt::Debug> fmt::Display for PlayerHealthError<E, A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Attribute(e) => write!(f, "player health attribute lookup: {e:?}"),
            Self::Data(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static, A: fmt::Debug> std::error::Error for PlayerHealthError<E, A> {}
/// Ordinary registered-player state, borrowing its actual float table. IDs come
/// from the pinned entity-data schema; construction does not invent spawn state.
pub struct PlayerAttributeHealth<'a, O, A: HealthAttributes = EntityAttributes> {
    attributes: &'a mut A,
    data: &'a mut SyncedFloats,
    ids: PlayerFloatIds,
    max_health: A::Key,
    max_absorption: A::Key,
    dead: bool,
    observer: &'a mut O,
}
impl<'a, O: Observer, A: HealthAttributes> PlayerAttributeHealth<'a, O, A> {
    pub fn new(
        attributes: &'a mut A,
        data: &'a mut SyncedFloats,
        ids: PlayerFloatIds,
        dead: bool,
        observer: &'a mut O,
    ) -> io::Result<Self> {
        if ids.health == ids.absorption
            || data.get(ids.health).is_err()
            || data.get(ids.absorption).is_err()
        {
            return Err(invalid("missing or aliased player float fields"));
        }
        let max_health = attributes
            .health_attribute_key("minecraft:max_health")
            .ok_or_else(|| invalid("missing MAX_HEALTH definition"))?;
        let max_absorption = attributes
            .health_attribute_key("minecraft:max_absorption")
            .ok_or_else(|| invalid("missing MAX_ABSORPTION definition"))?;
        Ok(Self {
            attributes,
            data,
            ids,
            max_health,
            max_absorption,
            dead,
            observer,
        })
    }
    pub(crate) fn heal(&mut self, amount: f32) -> Result<(), PlayerHealthError<O::Error, A::Error>> {
        // Horizon `LivingEntity#heal` gates on `amount > 0` before
        // the health check (same gate as `AttributeHealth::heal`);
        // without it a negative heal damages and a NaN heal stores
        // NaN health through the dispatch clamp.
        if amount > 0.0 {
            living_health::heal(self, amount)
        } else {
            Ok(())
        }
    }
    pub fn set_health(&mut self, value: f32) -> Result<(), PlayerHealthError<O::Error, A::Error>> {
        living_health::set_health(self, value)
    }
    pub(crate) fn set_absorption(
        &mut self,
        value: f32,
    ) -> Result<(), PlayerHealthError<O::Error, A::Error>> {
        living_health::set_absorption(self, value)
    }
    pub fn absorption(&mut self) -> Result<f32, PlayerHealthError<O::Error, A::Error>> {
        absorption(self)
    }
    pub(crate) fn is_hurt(&mut self) -> Result<bool, PlayerHealthError<O::Error, A::Error>> {
        living_health::is_hurt(self)
    }
    pub(crate) fn is_dead_or_dying(&mut self) -> Result<bool, PlayerHealthError<O::Error, A::Error>> {
        living_health::is_dead_or_dying(self)
    }
}
impl<O: Observer, A: HealthAttributes> HealthWorld for PlayerAttributeHealth<'_, O, A> {
    type Error = PlayerHealthError<O::Error, A::Error>;
    type Data = ();
    fn health(&mut self) -> Result<f32, Self::Error> {
        self.data
            .get(self.ids.health)
            .map_err(|id| PlayerHealthError::Data(DataError::UnknownId(id)))
    }
    fn health_data(&self) {}
    fn max_health_attribute(&mut self) -> Result<f64, Self::Error> {
        self.attributes
            .health_attribute_value(self.max_health.clone())
            .map_err(PlayerHealthError::Attribute)
    }
    fn max_absorption_attribute(&mut self) -> Result<f64, Self::Error> {
        self.attributes
            .health_attribute_value(self.max_absorption.clone())
            .map_err(PlayerHealthError::Attribute)
    }
    fn store_health(&mut self, _: (), value: f32) -> Result<(), Self::Error> {
        self.data
            .set(self.ids.health, value, false, self.observer)
            .map_err(PlayerHealthError::Data)
    }
    fn store_absorption(&mut self, value: f32) -> Result<(), Self::Error> {
        internal_set_absorption(self, value)
    }
    fn dead_flag(&self) -> bool {
        self.dead
    }
    fn dispatch_set_health(&mut self, value: f32) -> Result<(), Self::Error> {
        living_health::set_health(self, value)
    }
}
impl<O: Observer, A: HealthAttributes> PlayerHealthWorld for PlayerAttributeHealth<'_, O, A> {
    fn entity_data(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
    fn read_absorption(&mut self, _: ()) -> Result<f32, Self::Error> {
        self.data
            .get(self.ids.absorption)
            .map_err(|id| PlayerHealthError::Data(DataError::UnknownId(id)))
    }
    fn write_absorption(&mut self, _: (), value: f32) -> Result<(), Self::Error> {
        self.data
            .set(self.ids.absorption, value, false, self.observer)
            .map_err(PlayerHealthError::Data)
    }
}

/// Bedrock harmonization: the live server stores player health as an
/// `f32` field and the absorption pool as an `f64` field rather than
/// Java synchronized-data items. This adapter binds those exact fields
/// to the copied Horizon `PlayerHealthWorld`/`living_health` dispatch,
/// so clamping and heal/is-hurt/is-dead ordering have one owner. The
/// attribute maxima are the already-resolved Bedrock values
/// (`minecraft:health` max and the max-absorption override); resolving
/// overrides/effects stays with the caller, as in Horizon's split
/// between attribute lookup and health storage.
pub(crate) struct BedrockPlayerHealth<'a> {
    pub(crate) health: &'a mut f32,
    pub(crate) absorption: &'a mut f64,
    pub(crate) max_health: f64,
    pub(crate) max_absorption: f64,
    pub(crate) dead: bool,
}
impl BedrockPlayerHealth<'_> {
    /// A maximum the f32 dispatch can clamp against, mirroring
    /// `attribute_health::BedrockLivingHealth`: Horizon's
    /// `max_health`/`max_absorption` attributes are sanitized to
    /// their ranges (`[1, 1024]`/`[0, 2048]`) before any clamp, so
    /// a negative/NaN/infinite resolved maximum here is corrupt
    /// Bedrock override state, not a real cap. Unguarded, the
    /// dispatch stored negative health/absorption under a negative
    /// maximum, passed values through uncapped under a NaN
    /// maximum, and stored over-cap pools under an infinite one.
    fn valid_max_health(&self) -> bool {
        self.max_health.is_finite()
            && self.max_health > 0.0
            && self.max_health <= f32::MAX as f64
            && (self.max_health as f32) > 0.0
    }
    fn valid_max_absorption(&self) -> bool {
        // Exactly 0 is a real maximum (the vanilla default) and
        // still clamps; a positive maximum underflowing to
        // `0.0f32` would wipe the pool like a real zero, so it is
        // corrupt for the f32 dispatch, as in the sibling adapter.
        self.max_absorption.is_finite()
            && self.max_absorption >= 0.0
            && self.max_absorption <= f32::MAX as f64
            && (self.max_absorption == 0.0 || (self.max_absorption as f32) > 0.0)
    }
    pub(crate) fn heal(&mut self, amount: f32) -> f32 {
        // Same Horizon `amount > 0` gate as above, plus the
        // live-field guards `bedrock_heal` and the sibling
        // `BedrockLivingHealth::heal` apply: `bedrock_heal` already
        // refuses dead/non-finite/corrupt inputs, but this adapter
        // must not damage, NaN-poison, or report a NaN heal (NaN
        // health previously returned `NaN - NaN`) if reached
        // directly.
        if self.dead
            || !amount.is_finite()
            || amount <= 0.0
            || !self.health.is_finite()
            || !self.valid_max_health()
        {
            return 0.0;
        }
        let before = *self.health;
        let _ = living_health::heal(self, amount);
        *self.health - before
    }
    pub(crate) fn set_health(&mut self, value: f32) {
        // Refuse a non-finite value or corrupt maximum instead of
        // storing NaN/negative health, as the sibling adapter does;
        // valid writes still clamp through `living_health`.
        if self.valid_max_health() && value.is_finite() {
            let _ = living_health::set_health(self, value);
        }
    }
    pub(crate) fn set_absorption(&mut self, value: f32) {
        if value.is_finite() && self.valid_max_absorption() {
            let _ = living_health::set_absorption(self, value);
            if value as f64 >= self.max_absorption {
                // Exact-maximum landing, as in the sibling
                // `BedrockLivingHealth::set_absorption`: the
                // dispatch clamps against `f32(max_absorption)`,
                // so a set at/above a maximum `f32` cannot
                // express (4.1 casts down, 4.3 casts up) stored
                // the rounded bound in the `f64` pool -- below
                // the maximum, so the pool never read full, or
                // above it, leaving an over-cap pool. The live
                // field is `f64` and expresses the exact maximum.
                *self.absorption = self.max_absorption;
            }
        }
    }
    pub(crate) fn absorption_amount(&mut self) -> f32 {
        absorption(self).unwrap_or(0.0)
    }
    pub(crate) fn is_hurt(&mut self) -> bool {
        living_health::is_hurt(self).unwrap_or(false)
    }
    pub(crate) fn is_dead_or_dying(&mut self) -> bool {
        living_health::is_dead_or_dying(self).unwrap_or(false)
    }
}
impl HealthWorld for BedrockPlayerHealth<'_> {
    type Error = std::convert::Infallible;
    type Data = ();
    fn health(&mut self) -> Result<f32, Self::Error> {
        Ok(*self.health)
    }
    fn health_data(&self) {}
    fn max_health_attribute(&mut self) -> Result<f64, Self::Error> {
        // Corrupt maximum reads as the empty range, never as a
        // negative/NaN/infinite clamp bound (sibling adapter rule).
        Ok(if self.valid_max_health() {
            self.max_health
        } else {
            0.0
        })
    }
    fn max_absorption_attribute(&mut self) -> Result<f64, Self::Error> {
        Ok(if self.valid_max_absorption() {
            self.max_absorption
        } else {
            0.0
        })
    }
    fn store_health(&mut self, _: (), value: f32) -> Result<(), Self::Error> {
        *self.health = value;
        Ok(())
    }
    fn store_absorption(&mut self, value: f32) -> Result<(), Self::Error> {
        internal_set_absorption(self, value)
    }
    fn dead_flag(&self) -> bool {
        self.dead
    }
    fn dispatch_set_health(&mut self, value: f32) -> Result<(), Self::Error> {
        living_health::set_health(self, value)
    }
}
impl PlayerHealthWorld for BedrockPlayerHealth<'_> {
    fn entity_data(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
    fn read_absorption(&mut self, _: ()) -> Result<f32, Self::Error> {
        // The write path stores a clamped finite `f32`, but the
        // live field is `f64`: a corrupt restore (NaN, negative,
        // infinite, or finite above the f32 range) read through a
        // raw `as f32` cast reported a NaN/infinite/negative pool
        // from `absorption_amount`, unlike every other Bedrock
        // read in this file. Sanitize like
        // `bedrock_snapshot_health` (NaN/negative reads 0,
        // over-range saturates instead of infinity) without
        // clamping to `max_absorption`: Horizon
        // `getAbsorptionAmount` returns the stored pool even
        // above a lowered maximum until the attribute update
        // clamps it. A tiny positive pool saturates to the
        // smallest f32 subnormal instead of reading as empty.
        let pool = *self.absorption;
        Ok(if pool.is_nan() || pool <= 0.0 {
            0.0
        } else if pool >= f32::MAX as f64 {
            f32::MAX
        } else {
            let narrowed = pool as f32;
            if narrowed == 0.0 {
                f32::from_bits(1)
            } else {
                narrowed
            }
        })
    }
    fn write_absorption(&mut self, _: (), value: f32) -> Result<(), Self::Error> {
        *self.absorption = value as f64;
        Ok(())
    }
}
/// Bedrock `minecraft:health` maximum: attribute-override base
/// (vanilla 20 when absent or NaN, the corrupt-restore fallback)
/// plus 4 per health-boost level, clamped to the attribute range
/// 1..=1024. An infinite base clamps to the range end its sign
/// names, as Horizon's ranged-attribute sanitize does and as a
/// finite extreme already did here (2000 -> 1024, -5 -> 1);
/// resetting it to 20 silently un-buffed a +inf override and
/// raised a -inf one, the same discontinuity the snapshot/heal
/// infinities in this file avoid by clamping by sign.
pub fn bedrock_max_health(base_override: Option<f32>, health_boost_level: i32) -> f32 {
    let base = match base_override {
        Some(value) if !value.is_nan() => value,
        _ => 20.0,
    };
    (base + 4.0 * health_boost_level.max(0) as f32).clamp(1.0, 1024.0)
}
/// Health as Bedrock snapshots report it: finite, inside
/// `[0, max_health]`; NaN reads as 0, +inf clamps to the maximum.
pub fn bedrock_snapshot_health(health: f32, max_health: f32) -> f32 {
    // A corrupt maximum (NaN or <= 0) must not reach `clamp`, which
    // panics on NaN/inverted bounds; no positive health is inside
    // such a range, so the snapshot reads 0 like corrupt health.
    if !health.is_nan() && max_health > 0.0 {
        // +inf health is over-max and clamps to the maximum like a
        // finite over-max value (it previously read 0, i.e. dead);
        // -inf clamps to 0. The `min` keeps an infinite maximum
        // from reporting a non-finite snapshot.
        health.clamp(0.0, max_health).min(f32::MAX)
    } else {
        0.0
    }
}
/// Production heal entry: preserves the live server's guards (finite
/// positive amount, not dead, spawned; corrupt health heals from 0;
/// already at/over the cap never lowers health or reports a negative
/// heal), then runs Horizon's heal dispatch for the actual write.
/// Returns the amount actually healed.
pub fn bedrock_heal(
    health: &mut f32,
    absorption: &mut f64,
    max_health: f32,
    dead: bool,
    spawned: bool,
    amount: f32,
) -> f32 {
    if !amount.is_finite() || amount <= 0.0 || dead || !spawned {
        return 0.0;
    }
    // A corrupt maximum (NaN/non-positive/infinite) has no cap to
    // heal toward: `living_health`'s ordered clamp would pass
    // `health + amount` through uncapped under a NaN maximum, so
    // refuse without touching the stored health. The production
    // caller passes `bedrock_max_health` (always 1..=1024).
    if !max_health.is_finite() || max_health <= 0.0 {
        return 0.0;
    }
    // Corrupt restore (negative, -inf, or NaN) heals from 0; a
    // genuine 0 keeps Horizon's heal gate and does not heal.
    // +inf is not corrupt-from-0: like `bedrock_snapshot_health`
    // it is over-max, so the at/over-cap guard below returns 0
    // untouched instead of lowering it to the heal amount.
    let corrupt = health.is_nan() || *health < 0.0;
    let before = if corrupt { 0.0 } else { *health };
    if before >= max_health {
        return 0.0;
    }
    *health = before;
    let mut world = BedrockPlayerHealth {
        health,
        absorption,
        max_health: max_health as f64,
        max_absorption: 0.0,
        dead,
    };
    if corrupt {
        // Horizon's heal dispatch only fires above 0, so routing the
        // normalized 0 through it silently healed nothing (and left
        // the corrupt value rewritten to 0). Dispatch set-health
        // instead: the clamp to max_health stays owned by
        // `living_health`, and the healed amount is what landed.
        world.set_health(amount);
        *world.health - before
    } else {
        world.heal(amount)
    }
}
#[cfg(test)]
mod bedrock_tests {
    use super::*;
    struct FakeAttrs;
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
            Ok(if key == "max_health" { 20.0 } else { 4.0 })
        }
    }
    struct InertObserver;
    impl Observer for InertObserver {
        type Error = std::convert::Infallible;
        fn updated(&mut self, _data: &mut SyncedFloats, _id: u8) -> Result<(), Self::Error> {
            Ok(())
        }
    }
    #[test]
    fn heal_amount_gate_never_damages_or_poisons() {
        // Horizon `LivingEntity#heal` amount gate on the player
        // binding: negative/zero/NaN amounts are no-ops, not damage
        // or NaN health; a positive amount still heals.
        let mut attrs = FakeAttrs;
        let mut data = SyncedFloats::new(&[
            crate::synced_floats::FloatValue { id: 1, value: 10.0 },
            crate::synced_floats::FloatValue { id: 2, value: 0.0 },
        ])
        .unwrap();
        let mut observer = InertObserver;
        {
            let mut binding = PlayerAttributeHealth::new(
                &mut attrs,
                &mut data,
                PlayerFloatIds { health: 1, absorption: 2 },
                false,
                &mut observer,
            )
            .unwrap();
            binding.heal(-5.0).unwrap();
            binding.heal(0.0).unwrap();
            binding.heal(f32::NAN).unwrap();
            binding.heal(3.0).unwrap();
        }
        assert_eq!(data.get(1).unwrap(), 13.0);
        // Same gate on the Bedrock adapter.
        let (mut hp, mut abs) = (10.0f32, 0.0f64);
        let mut world = BedrockPlayerHealth {
            health: &mut hp,
            absorption: &mut abs,
            max_health: 20.0,
            max_absorption: 4.0,
            dead: false,
        };
        assert_eq!(world.heal(-5.0), 0.0);
        assert_eq!(world.heal(f32::NAN), 0.0);
        assert_eq!(world.heal(3.0), 3.0);
        drop(world);
        assert_eq!(hp, 13.0);
    }
    #[test]
    fn max_and_snapshot_health() {
        assert_eq!(bedrock_max_health(None, 0), 20.0);
        assert_eq!(bedrock_max_health(Some(f32::NAN), 0), 20.0);
        assert_eq!(bedrock_max_health(Some(-5.0), 0), 1.0);
        assert_eq!(bedrock_max_health(Some(20.0), 2), 28.0);
        assert_eq!(bedrock_max_health(Some(2000.0), 0), 1024.0);
        // Regression: an infinite base clamps to the attribute
        // range end its sign names, like the finite extremes
        // above; it previously fell back to the vanilla 20 with
        // the NaN/absent corrupt case, so +inf read weaker than
        // a finite 2000 and -inf stronger than a finite -5.
        // Health boost cannot pull either infinity back inside.
        assert_eq!(bedrock_max_health(Some(f32::INFINITY), 0), 1024.0);
        assert_eq!(bedrock_max_health(Some(f32::INFINITY), 2), 1024.0);
        assert_eq!(bedrock_max_health(Some(f32::NEG_INFINITY), 0), 1.0);
        assert_eq!(bedrock_max_health(Some(f32::NEG_INFINITY), 2), 1.0);
        assert_eq!(bedrock_snapshot_health(25.0, 20.0), 20.0);
        assert_eq!(bedrock_snapshot_health(-3.0, 20.0), 0.0);
        assert_eq!(bedrock_snapshot_health(f32::NAN, 20.0), 0.0);
        // Corrupt maximum reads 0 instead of panicking in clamp.
        assert_eq!(bedrock_snapshot_health(10.0, f32::NAN), 0.0);
        assert_eq!(bedrock_snapshot_health(10.0, -5.0), 0.0);
        // +inf health clamps to max, -inf to 0.
        assert_eq!(bedrock_snapshot_health(f32::INFINITY, 20.0), 20.0);
        assert_eq!(bedrock_snapshot_health(f32::NEG_INFINITY, 20.0), 0.0);
    }
    #[test]
    fn heal_guards_and_horizon_clamp() {
        let (mut hp, mut abs) = (18.0f32, 4.0f64);
        assert_eq!(bedrock_heal(&mut hp, &mut abs, 20.0, false, true, 5.0), 2.0);
        assert_eq!(hp, 20.0);
        assert_eq!(bedrock_heal(&mut hp, &mut abs, 20.0, false, true, 5.0), 0.0);
        hp = -5.0;
        assert_eq!(bedrock_heal(&mut hp, &mut abs, 20.0, false, true, 1.0), 1.0);
        assert_eq!(hp, 1.0);
        // Corrupt non-finite restore also heals from 0, capped.
        hp = f32::NAN;
        assert_eq!(bedrock_heal(&mut hp, &mut abs, 20.0, false, true, 99.0), 20.0);
        assert_eq!(hp, 20.0);
        // +inf is over-max (snapshot clamps it to the maximum),
        // not corrupt-from-0: heal neither lowers it to the heal
        // amount nor reports a heal, like finite over-max health.
        // -inf still heals from 0 like other corrupt restores.
        hp = f32::INFINITY;
        assert_eq!(bedrock_heal(&mut hp, &mut abs, 20.0, false, true, 5.0), 0.0);
        assert_eq!(hp, f32::INFINITY);
        hp = f32::NEG_INFINITY;
        assert_eq!(bedrock_heal(&mut hp, &mut abs, 20.0, false, true, 5.0), 5.0);
        assert_eq!(hp, 5.0);
        // Genuine 0 keeps the Horizon heal gate: no heal.
        hp = 0.0;
        assert_eq!(bedrock_heal(&mut hp, &mut abs, 20.0, false, true, 5.0), 0.0);
        assert_eq!(hp, 0.0);
        hp = 1.0;
        assert_eq!(bedrock_heal(&mut hp, &mut abs, 20.0, true, true, 1.0), 0.0);
        assert_eq!(bedrock_heal(&mut hp, &mut abs, 20.0, false, false, 1.0), 0.0);
        assert_eq!(bedrock_heal(&mut hp, &mut abs, 20.0, false, true, f32::NAN), 0.0);
        assert_eq!(hp, 1.0);
        // Corrupt maximum: no uncapped write, health untouched.
        for bad_max in [f32::NAN, 0.0, -5.0, f32::INFINITY] {
            assert_eq!(bedrock_heal(&mut hp, &mut abs, bad_max, false, true, 99.0), 0.0);
            assert_eq!(hp, 1.0);
        }
    }
    #[test]
    fn absorption_uses_player_storage_and_clamp() {
        let (mut hp, mut abs) = (10.0f32, 0.0f64);
        let mut world = BedrockPlayerHealth {
            health: &mut hp,
            absorption: &mut abs,
            max_health: 20.0,
            max_absorption: 4.0,
            dead: false,
        };
        world.set_absorption(99.0);
        assert_eq!(world.absorption_amount(), 4.0);
        assert!(world.is_hurt());
        world.set_health(0.0);
        assert!(world.is_dead_or_dying());
        drop(world);
        assert_eq!(abs, 4.0);
    }
    #[test]
    fn bedrock_absorption_set_lands_on_exact_f64_maximum() {
        // Regression: the dispatch clamps against
        // `f32(max_absorption)`, so a set at/above a maximum
        // `f32` cannot express stored the rounded bound in the
        // `f64` pool -- 4.1 cast down (pool never full) and
        // 4.3 cast up (pool over its cap) -- unlike the sibling
        // `BedrockLivingHealth::set_absorption`, which lands on
        // the exact `f64` maximum.
        for max in [4.1, 4.3] {
            let (mut hp, mut abs) = (10.0f32, 0.0f64);
            let mut world = BedrockPlayerHealth {
                health: &mut hp,
                absorption: &mut abs,
                max_health: 20.0,
                max_absorption: max,
                dead: false,
            };
            world.set_absorption(99.0);
            drop(world);
            assert_eq!(abs, max, "max {max}");
        }
        // Below-maximum and negative sets keep the dispatch
        // result: no landing, negative still clamps to 0.
        let (mut hp, mut abs) = (10.0f32, 0.0f64);
        let mut world = BedrockPlayerHealth {
            health: &mut hp,
            absorption: &mut abs,
            max_health: 20.0,
            max_absorption: 4.3,
            dead: false,
        };
        world.set_absorption(2.5);
        assert_eq!(world.absorption_amount(), 2.5);
        world.set_absorption(-1.0);
        drop(world);
        assert_eq!(abs, 0.0);
    }
    #[test]
    fn bedrock_absorption_read_sanitizes_corrupt_pool() {
        // The Bedrock pool field is `f64` while writes store a
        // clamped finite `f32`: a corrupt restored pool must not
        // read back as NaN/infinite/negative absorption, and a
        // finite pool above the f32 range saturates instead of
        // casting to infinity. A stored pool above the maximum
        // still reads back unclamped (Horizon
        // `getAbsorptionAmount`); only the attribute update
        // clamps it down.
        for (pool, expected) in [
            (f64::NAN, 0.0),
            (-5.0, 0.0),
            (f64::NEG_INFINITY, 0.0),
            (f64::INFINITY, f32::MAX),
            (1.0e300, f32::MAX),
            (1.0e-320, f32::from_bits(1)),
            (2.5, 2.5),
            (99.0, 99.0),
        ] {
            let (mut hp, mut abs) = (10.0f32, pool);
            let mut world = BedrockPlayerHealth {
                health: &mut hp,
                absorption: &mut abs,
                max_health: 20.0,
                max_absorption: 4.0,
                dead: false,
            };
            assert_eq!(world.absorption_amount(), expected, "pool {pool}");
        }
    }
    #[test]
    fn bedrock_adapter_refuses_corrupt_maxima_and_values() {
        // Horizon sanitizes max_health/max_absorption to their
        // attribute ranges before clamping, so a corrupt resolved
        // maximum must refuse the write (pool/health untouched)
        // instead of storing negative health/absorption (negative
        // maximum), passing values through uncapped (NaN maximum),
        // or storing an over-cap pool (infinite maximum) -- the
        // sibling `BedrockLivingHealth` rule.
        for bad in [-5.0, f64::NAN, f64::INFINITY] {
            let (mut hp, mut abs) = (10.0f32, 2.0f64);
            let mut world = BedrockPlayerHealth {
                health: &mut hp,
                absorption: &mut abs,
                max_health: bad,
                max_absorption: bad,
                dead: false,
            };
            assert_eq!(world.heal(5.0), 0.0);
            world.set_health(15.0);
            world.set_absorption(99.0);
            drop(world);
            assert_eq!((hp, abs), (10.0, 2.0), "bad maximum {bad}");
        }
        // Valid maxima: non-finite values refuse instead of
        // NaN-poisoning the stored fields, NaN health reports a
        // 0 heal (not NaN), and a dead player does not heal --
        // while ordinary valid writes still clamp and heal.
        let (mut hp, mut abs) = (10.0f32, 2.0f64);
        let mut world = BedrockPlayerHealth {
            health: &mut hp,
            absorption: &mut abs,
            max_health: 20.0,
            max_absorption: 4.0,
            dead: false,
        };
        world.set_health(f32::NAN);
        world.set_absorption(f32::NAN);
        assert_eq!(world.heal(f32::INFINITY), 0.0);
        assert_eq!(world.heal(3.0), 3.0);
        drop(world);
        assert_eq!((hp, abs), (13.0, 2.0));
        hp = f32::NAN;
        let mut world = BedrockPlayerHealth {
            health: &mut hp,
            absorption: &mut abs,
            max_health: 20.0,
            max_absorption: 4.0,
            dead: false,
        };
        assert_eq!(world.heal(5.0), 0.0);
        drop(world);
        assert!(hp.is_nan());
        hp = 10.0;
        let mut world = BedrockPlayerHealth {
            health: &mut hp,
            absorption: &mut abs,
            max_health: 20.0,
            max_absorption: 4.0,
            dead: true,
        };
        assert_eq!(world.heal(5.0), 0.0);
        drop(world);
        assert_eq!(hp, 10.0);
    }
}
