//! Compose ordinary server-player inner damage with registered attributes,
//! synchronized health/absorption and stored hunger. Outer hurt gates stay with
//! the caller; equipment, effect, statistic and combat services stay explicit.
//!
//! Wiring (live tree, honestly): the only production entry is
//! [`bedrock_apply_player_damage`], called from the root crate's player
//! damage path in `src/server.rs` after armor/Resistance/EPF reduction;
//! its `absorption_pool`/`to_health`/`health`/`dead` outputs are written
//! back to the player and drive the absorbed/dealt/death outcomes. The
//! generic [`ServerPlayerDamage`] composition above it is reached only
//! from `server_player_combat`, and no production
//! `ServerDamageEnvironment`/`CombatEnvironment` impl exists anywhere,
//! so that generic surface is not live gameplay today; it stays
//! crate-private (the environment trait and error type remain `pub`
//! only because `server_player_combat`'s public surface names them).
use crate::{
    attribute_health::HealthAttributes,
    attributes::entity::{EntityAttributes, LookupError},
    combat_rules::ArmorWorld,
    compression::invalid,
    damage_reduction::{self, Bypass, DamageReductionWorld},
    food::FoodData,
    living_damage::{self, DamageContainer, DamageStat, DamageWorld, MagicAbsorb},
    player_health::{PlayerAttributeHealth, PlayerFloatIds, PlayerHealthError},
    synced_floats::{DataError, Observer, SyncedFloats},
};
use std::{fmt, io};
type EnvError<E> = <E as ArmorWorld>::Error;
#[derive(Debug)]
pub enum ServerDamageError<E, A = LookupError> {
    Attribute(A),
    Data(DataError<E>),
    Environment(E),
    /// The player float schema / max-health/max-absorption
    /// definitions validated at construction no longer resolve
    /// when a hit writes health or absorption back.
    Schema(io::Error),
}
impl<E: fmt::Display, A: fmt::Debug> fmt::Display for ServerDamageError<E, A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Attribute(e) => write!(f, "damage attribute lookup: {e:?}"),
            Self::Data(e) => e.fmt(f),
            Self::Environment(e) => e.fmt(f),
            Self::Schema(e) => write!(f, "damage player schema: {e}"),
        }
    }
}
impl<E: std::error::Error + 'static, A: fmt::Debug> std::error::Error for ServerDamageError<E, A> {}
/// The sane-damage rule shared by both inner entries (and by
/// `damage_reduction::after_armor` / `combat_rules::after_armor`):
/// a non-finite or non-positive hit is no damage.
fn sane_damage(damage: f32) -> f32 {
    if damage.is_finite() && damage > 0.0 {
        damage
    } else {
        0.0
    }
}
fn health_error<E, A>(e: PlayerHealthError<E, A>) -> ServerDamageError<E, A> {
    match e {
        PlayerHealthError::Attribute(e) => ServerDamageError::Attribute(e),
        PlayerHealthError::Data(e) => ServerDamageError::Data(e),
    }
}
pub trait ServerDamageEnvironment<A: HealthAttributes = EntityAttributes>:
    ArmorWorld + Observer<Error = <Self as ArmorWorld>::Error>
{
    type Attacker: Copy;
    fn invulnerable(&mut self) -> Result<bool, EnvError<Self>>;
    fn bypasses(&mut self, kind: Bypass) -> Result<bool, EnvError<Self>>;
    /// Equipment breakage may update the live attribute map before armor and
    /// toughness are queried by the rest of this hit.
    fn hurt_armor(&mut self, attributes: &mut A, damage: f32) -> Result<(), EnvError<Self>>;
    fn has_resistance(&mut self) -> Result<bool, EnvError<Self>>;
    fn resistance_amplifier(&mut self) -> Result<i32, EnvError<Self>>;
    fn award_resisted(&mut self, amount: i32) -> Result<(), EnvError<Self>>;
    fn attacker(&mut self) -> Result<Option<Self::Attacker>, EnvError<Self>>;
    fn award_dealt_resisted(&mut self, amount: i32) -> Result<(), EnvError<Self>>;
    fn damage_protection(&mut self, level: Self::ServerLevel) -> Result<f32, EnvError<Self>>;
    fn award_self(&mut self, stat: DamageStat, amount: i32) -> Result<(), EnvError<Self>>;
    fn award_attacker(
        &mut self,
        attacker: Self::Attacker,
        stat: DamageStat,
        amount: i32,
    ) -> Result<(), EnvError<Self>>;
    fn source_food_exhaustion(&mut self) -> Result<f32, EnvError<Self>>;
    fn ability_invulnerable(&self) -> bool;
    fn level_is_client(&mut self) -> Result<bool, EnvError<Self>>;
    fn record_damage(&mut self, amount: f32) -> Result<(), EnvError<Self>>;
    fn damage_event(&mut self) -> Result<(), EnvError<Self>>;
    /// `DamageWorld::damage_pre`. The default does nothing.
    fn damage_pre(&mut self, _container: &mut DamageContainer) -> Result<(), EnvError<Self>> {
        Ok(())
    }
    /// `DamageWorld::damage_pre` with live read-only player attributes, health and absorption.
    fn damage_pre_with_body(
        &mut self,
        _attributes: &A,
        _health: f32,
        _absorption: f32,
        container: &mut DamageContainer,
    ) -> Result<(), EnvError<Self>> {
        self.damage_pre(container)
    }
}
pub(crate) struct ServerPlayerDamage<'a, E, A: HealthAttributes = EntityAttributes> {
    attributes: &'a mut A,
    data: &'a mut SyncedFloats,
    food: &'a mut FoodData,
    ids: PlayerFloatIds,
    armor: A::Key,
    toughness: A::Key,
    environment: &'a mut E,
}
impl<'a, A: HealthAttributes, E: ServerDamageEnvironment<A>> ServerPlayerDamage<'a, E, A> {
    pub(crate) fn new(
        attributes: &'a mut A,
        data: &'a mut SyncedFloats,
        food: &'a mut FoodData,
        ids: PlayerFloatIds,
        environment: &'a mut E,
    ) -> io::Result<Self> {
        let armor = attributes
            .health_attribute_key("minecraft:armor")
            .ok_or_else(|| invalid("missing ARMOR definition"))?;
        let toughness = attributes
            .health_attribute_key("minecraft:armor_toughness")
            .ok_or_else(|| invalid("missing ARMOR_TOUGHNESS definition"))?;
        PlayerAttributeHealth::new(attributes, data, ids, false, environment)?;
        Ok(Self {
            attributes,
            data,
            food,
            ids,
            armor,
            toughness,
            environment,
        })
    }
    fn health_binding(
        &mut self,
    ) -> Result<PlayerAttributeHealth<'_, E, A>, ServerDamageError<EnvError<E>, A::Error>> {
        // Construction validated the schema, but the binding
        // re-resolves the max-health/max-absorption definitions
        // by name on every write; if they no longer resolve,
        // surface that as an error instead of panicking mid-hit
        // (the same failure the absorption read already avoids
        // by reading the synced float directly).
        PlayerAttributeHealth::new(
            self.attributes,
            self.data,
            self.ids,
            false,
            self.environment,
        )
        .map_err(ServerDamageError::Schema)
    }
    fn sanitize_stored_health(
        &mut self,
    ) -> Result<(), ServerDamageError<EnvError<E>, A::Error>> {
        // The sequence sanitizes the health it reads, but only
        // writes health back when damage remains after
        // absorption; a hit the pool eats whole (or a zero hit)
        // returned early and left a corrupt non-finite stored
        // health in place, so `dead` checks (`health <= 0`)
        // stayed false forever. The Bedrock entry below reports
        // that state as 0 even when absorption eats the hit;
        // store the same 0 here. Finite stored health (including
        // an overkill remainder) is untouched, and the write
        // only happens for the corrupt state.
        let health = self
            .data
            .get(self.ids.health)
            .map_err(|id| ServerDamageError::Data(DataError::UnknownId(id)))?;
        if health.is_finite() {
            Ok(())
        } else {
            self.health_binding()?
                .set_health(0.0)
                .map_err(health_error)
        }
    }
    pub(crate) fn apply_after_immunity_check(
        &mut self,
        container: &mut DamageContainer,
        damage: f32,
    ) -> Result<(), ServerDamageError<EnvError<E>, A::Error>> {
        // Sanitize at this entry too, as `apply_after_equipment`
        // does: `damage_reduction::after_armor` already reads a
        // non-finite or non-positive hit as 0, but the sequence
        // records the Armor reduction from the raw value it was
        // handed (`damage - after_armor`), so a corrupt hit
        // recorded a NaN/infinite (or negative) Armor reduction
        // for stats/plugins to read, and an Armor reduction
        // modifier was handed that corrupt amount/limit.
        living_damage::actually_hurt_after_immunity_check(
            self,
            container,
            sane_damage(damage),
            true,
        )?;
        self.sanitize_stored_health()
    }
    pub(crate) fn apply_after_equipment(
        &mut self,
        container: &mut DamageContainer,
        damage: f32,
        bypass_armor: bool,
    ) -> Result<(), ServerDamageError<EnvError<E>, A::Error>> {
        use crate::damage_reduction::DamageReductionWorld;
        // This entry used the raw value as the container's
        // `before`, so a corrupt hit recorded a NaN/infinite (or,
        // for a negative hit, negative) Armor reduction -- and the
        // bypass arm passed it raw into the rest of the sequence,
        // poisoning the magic reductions recorded from it -- even
        // though downstream steps kept it off health. Sanitize
        // once, before either arm.
        let damage = sane_damage(damage);
        let before = damage;
        let damage = if bypass_armor {
            damage
        } else {
            let armor = self.armor_value()? as f32;
            let toughness = self.toughness_attribute()? as f32;
            crate::combat_rules::after_armor(self, damage, armor, toughness)?
        };
        let damage = container.reduce(
            crate::living_damage::Reduction::Armor,
            before,
            before - damage,
            damage,
            !bypass_armor,
        );
        living_damage::actually_hurt_after_armor(self, container, damage, true)?;
        self.sanitize_stored_health()
    }
}
impl<A: HealthAttributes, E: ServerDamageEnvironment<A>> ArmorWorld
    for ServerPlayerDamage<'_, E, A>
{
    type Error = ServerDamageError<EnvError<E>, A::Error>;
    type Weapon = E::Weapon;
    type ServerLevel = E::ServerLevel;
    fn weapon(&mut self) -> Result<Option<Self::Weapon>, Self::Error> {
        self.environment
            .weapon()
            .map_err(ServerDamageError::Environment)
    }
    fn server_level(&mut self) -> Result<Option<Self::ServerLevel>, Self::Error> {
        self.environment
            .server_level()
            .map_err(ServerDamageError::Environment)
    }
    fn modify_armor_effectiveness(
        &mut self,
        l: Self::ServerLevel,
        w: Self::Weapon,
        v: f32,
    ) -> Result<f32, Self::Error> {
        self.environment
            .modify_armor_effectiveness(l, w, v)
            .map_err(ServerDamageError::Environment)
    }
}
impl<A: HealthAttributes, E: ServerDamageEnvironment<A>> DamageReductionWorld
    for ServerPlayerDamage<'_, E, A>
{
    fn bypasses(&mut self, b: Bypass) -> Result<bool, Self::Error> {
        self.environment
            .bypasses(b)
            .map_err(ServerDamageError::Environment)
    }
    fn hurt_armor(&mut self, v: f32) -> Result<(), Self::Error> {
        self.environment
            .hurt_armor(self.attributes, v)
            .map_err(ServerDamageError::Environment)
    }
    fn armor_value(&mut self) -> Result<i32, Self::Error> {
        self.attributes
            .health_attribute_value(self.armor.clone())
            .map(damage_reduction::armor_from_attribute)
            .map_err(ServerDamageError::Attribute)
    }
    fn toughness_attribute(&mut self) -> Result<f64, Self::Error> {
        self.attributes
            .health_attribute_value(self.toughness.clone())
            .map_err(ServerDamageError::Attribute)
    }
    fn has_resistance(&mut self) -> Result<bool, Self::Error> {
        self.environment
            .has_resistance()
            .map_err(ServerDamageError::Environment)
    }
    fn resistance_amplifier(&mut self) -> Result<i32, Self::Error> {
        self.environment
            .resistance_amplifier()
            .map_err(ServerDamageError::Environment)
    }
    fn victim_is_server_player(&self) -> bool {
        true
    }
    fn award_resisted(&mut self, v: i32) -> Result<(), Self::Error> {
        self.environment
            .award_resisted(v)
            .map_err(ServerDamageError::Environment)
    }
    fn attacker_is_server_player(&mut self) -> Result<bool, Self::Error> {
        self.environment
            .attacker()
            .map(|v| v.is_some())
            .map_err(ServerDamageError::Environment)
    }
    fn award_dealt_resisted(&mut self, v: i32) -> Result<(), Self::Error> {
        self.environment
            .award_dealt_resisted(v)
            .map_err(ServerDamageError::Environment)
    }
    fn damage_protection(&mut self, l: Self::ServerLevel) -> Result<f32, Self::Error> {
        self.environment
            .damage_protection(l)
            .map_err(ServerDamageError::Environment)
    }
}
impl<A: HealthAttributes, E: ServerDamageEnvironment<A>> DamageWorld
    for ServerPlayerDamage<'_, E, A>
{
    type Error = ServerDamageError<EnvError<E>, A::Error>;
    type Attacker = E::Attacker;
    fn invulnerable(&mut self) -> Result<bool, Self::Error> {
        self.environment
            .invulnerable()
            .map_err(ServerDamageError::Environment)
    }
    fn after_armor(&mut self, v: f32) -> Result<f32, Self::Error> {
        damage_reduction::after_armor(self, v)
    }
    fn bypasses_armor(&mut self) -> Result<bool, Self::Error> {
        self.bypasses(Bypass::Armor)
    }
    fn after_magic(&mut self, v: f32) -> Result<MagicAbsorb, Self::Error> {
        damage_reduction::after_magic(self, v)
    }
    fn absorption(&mut self) -> Result<f32, Self::Error> {
        // Read the synced float directly, as `health` and
        // `damage_pre` already do: building the health binding
        // revalidated the schema `new` already checked and
        // re-resolved the max-health/max-absorption attribute keys
        // by name on every hit, though a pool read needs neither
        // maximum -- and the binding's `expect` panicked mid-hit
        // if that registry lookup ever failed, instead of
        // returning the pool (or the unknown-id error below).
        self.data
            .get(self.ids.absorption)
            .map_err(|id| ServerDamageError::Data(DataError::UnknownId(id)))
    }
    fn set_absorption(&mut self, v: f32) -> Result<(), Self::Error> {
        self.health_binding()?
            .set_absorption(v)
            .map_err(health_error)
    }
    fn server_player_attacker(&mut self) -> Result<Option<Self::Attacker>, Self::Error> {
        self.environment
            .attacker()
            .map_err(ServerDamageError::Environment)
    }
    fn award_attacker(
        &mut self,
        a: Self::Attacker,
        s: DamageStat,
        v: i32,
    ) -> Result<(), Self::Error> {
        self.environment
            .award_attacker(a, s, v)
            .map_err(ServerDamageError::Environment)
    }
    fn award_self(&mut self, s: DamageStat, v: i32) -> Result<(), Self::Error> {
        self.environment
            .award_self(s, v)
            .map_err(ServerDamageError::Environment)
    }
    fn source_food_exhaustion(&mut self) -> Result<f32, Self::Error> {
        self.environment
            .source_food_exhaustion()
            .map_err(ServerDamageError::Environment)
    }
    fn cause_food_exhaustion(&mut self, v: f32) -> Result<(), Self::Error> {
        if !self.environment.ability_invulnerable()
            && !self
                .environment
                .level_is_client()
                .map_err(ServerDamageError::Environment)?
        {
            self.food.add_exhaustion(v);
        }
        Ok(())
    }
    fn record_damage(&mut self, v: f32) -> Result<(), Self::Error> {
        self.environment
            .record_damage(v)
            .map_err(ServerDamageError::Environment)
    }
    fn health(&mut self) -> Result<f32, Self::Error> {
        self.data
            .get(self.ids.health)
            .map_err(|id| ServerDamageError::Data(DataError::UnknownId(id)))
    }
    fn set_health(&mut self, v: f32) -> Result<(), Self::Error> {
        self.health_binding()?.set_health(v).map_err(health_error)
    }
    fn damage_event(&mut self) -> Result<(), Self::Error> {
        self.environment
            .damage_event()
            .map_err(ServerDamageError::Environment)
    }
    fn damage_pre(&mut self, container: &mut DamageContainer) -> Result<(), Self::Error> {
        let health = self
            .data
            .get(self.ids.health)
            .map_err(|id| ServerDamageError::Data(DataError::UnknownId(id)))?;
        let absorption = self
            .data
            .get(self.ids.absorption)
            .map_err(|id| ServerDamageError::Data(DataError::UnknownId(id)))?;
        self.environment
            .damage_pre_with_body(self.attributes, health, absorption, container)
            .map_err(ServerDamageError::Environment)
    }
}

// ---------------------------------------------------------------------------
// Bedrock harmonization: the plain-data form of the copied inner
// server-player damage composition above. The Bedrock server holds
// health as an f32 field and the absorption pool as f64 -- no
// EntityAttributes registry, SyncedFloats or FoodData object -- so
// this entry runs the same tail the generic composition runs
// (already-reduced damage eats absorption, the remainder subtracts
// from health, death is health at or below zero) through the single
// owners: reduction stays with `damage_reduction::plain_after_reduction`
// (the caller supplies its result), absorption with
// `living_damage::bedrock_damage_through_absorption`. Outer gates
// (gamemode/cause immunity, hurt i-frames, shield arc, gamerules,
// plugin events, armor durability, totem) stay with the Bedrock
// caller, exactly as the generic form leaves them to its caller.
// Food exhaustion is not applied here: the Bedrock damage path has
// no per-source exhaustion input, so inventing one would change
// hunger behavior; that step remains owed to the integrator.
// ---------------------------------------------------------------------------

/// Outcome of one Bedrock inner player-damage application.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BedrockPlayerDamage {
    /// Damage after armor/Resistance/EPF reduction, before absorption.
    pub dealt: f64,
    /// Part of `dealt` eaten by the absorption pool.
    pub absorbed: f64,
    /// Part of `dealt` that reached health.
    pub to_health: f64,
    /// Absorption pool after the hit.
    pub absorption_pool: f64,
    /// Health after the hit (unchanged when absorption ate it all).
    pub health: f32,
    /// Health at or below zero after the hit.
    pub dead: bool,
}

/// Apply already-reduced `dealt` damage to a Bedrock player's
/// absorption pool and health. `bypass_absorption` is the void
/// case. A non-finite or non-positive `dealt` reaches health as 0
/// and reports `dealt` as 0, matching the caller's early-out.
///
/// Corrupt state sanitizes at this boundary, as in the other
/// Bedrock owners: the absorption step (single owner,
/// `living_damage::bedrock_damage_through_absorption`) reads a
/// non-finite or negative pool as empty even when `dealt` itself
/// is corrupt, and non-finite health reads as 0 (the
/// `player_health` snapshot convention) instead of surviving
/// every hit as NaN/infinity with `dead` stuck false. Finite
/// health is untouched apart from the subtraction, so an
/// overkill still reports the negative remainder, saturated at
/// `f32::MIN` rather than overflowing to `-inf` when `dealt`
/// exceeds the f32 range.
pub fn bedrock_apply_player_damage(
    health: f32,
    absorption_pool: f64,
    dealt: f64,
    bypass_absorption: bool,
) -> BedrockPlayerDamage {
    let through = living_damage::bedrock_damage_through_absorption(
        absorption_pool,
        dealt,
        bypass_absorption,
    );
    let health = if health.is_finite() { health } else { 0.0 };
    // Subtract in f64 and clamp: casting a finite `to_health` above
    // `f32::MAX` straight to f32 gave infinity and wrote `-inf`
    // health back to the player; the overkill remainder is still
    // reported, saturated at the f32 floor instead.
    let health = (f64::from(health) - through.to_health)
        .clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32;
    BedrockPlayerDamage {
        dealt: if dealt.is_finite() && dealt > 0.0 {
            dealt
        } else {
            0.0
        },
        absorbed: through.absorbed,
        to_health: through.to_health,
        absorption_pool: through.pool,
        health,
        dead: health <= 0.0,
    }
}

#[cfg(test)]
mod bedrock_tests {
    use super::bedrock_apply_player_damage;

    #[test]
    fn absorption_eats_before_health_and_void_bypasses() {
        // Pool covers part: remainder subtracts from health.
        let hit = bedrock_apply_player_damage(20.0, 4.0, 6.0, false);
        assert_eq!(hit.dealt, 6.0);
        assert_eq!(hit.absorbed, 4.0);
        assert_eq!(hit.to_health, 2.0);
        assert_eq!(hit.absorption_pool, 0.0);
        assert_eq!(hit.health, 18.0);
        assert!(!hit.dead);
        // Pool covers all: health untouched, not dead.
        let hit = bedrock_apply_player_damage(20.0, 4.0, 3.0, false);
        assert_eq!(hit.to_health, 0.0);
        assert_eq!(hit.absorption_pool, 1.0);
        assert_eq!(hit.health, 20.0);
        assert!(!hit.dead);
        // Void bypasses the pool entirely and can kill.
        let hit = bedrock_apply_player_damage(5.0, 4.0, 6.0, true);
        assert_eq!(hit.absorbed, 0.0);
        assert_eq!(hit.absorption_pool, 4.0);
        assert_eq!(hit.health, -1.0);
        assert!(hit.dead);
        // Non-positive / corrupt damage changes nothing.
        for dealt in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let hit = bedrock_apply_player_damage(20.0, 4.0, dealt, false);
            assert_eq!(hit.dealt, 0.0);
            assert_eq!(hit.absorption_pool, 4.0);
            assert_eq!(hit.health, 20.0);
            assert!(!hit.dead);
        }
    }

    #[test]
    fn overkill_beyond_f32_range_saturates_health_finite() {
        // The production caller passes plugin-mutable f64 damage;
        // a finite dealt above f32::MAX must not write -inf health.
        let hit = bedrock_apply_player_damage(20.0, 0.0, 1.0e300, false);
        assert_eq!(hit.to_health, 1.0e300);
        assert_eq!(hit.health, f32::MIN);
        assert!(hit.health.is_finite());
        assert!(hit.dead);
        // Void bypass takes the same saturated path, pool untouched.
        let hit = bedrock_apply_player_damage(20.0, 4.0, 1.0e300, true);
        assert_eq!(hit.absorption_pool, 4.0);
        assert_eq!(hit.health, f32::MIN);
        assert!(hit.dead);
        // Ordinary overkill still reports the exact remainder.
        let hit = bedrock_apply_player_damage(20.0, 0.0, 25.5, false);
        assert_eq!(hit.health, -5.5);
        assert!(hit.dead);
    }

    #[test]
    fn corrupt_health_and_pool_do_not_survive_the_hit() {
        // Non-finite health reads as 0: the hit lands and kills
        // instead of leaving NaN/infinity health with dead=false.
        for health in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let hit = bedrock_apply_player_damage(health, 0.0, 6.0, false);
            assert_eq!(hit.to_health, 6.0);
            assert_eq!(hit.health, -6.0);
            assert!(hit.dead);
        }
        // Absorption eating the whole hit still reports the
        // sanitized health, not the corrupt restore.
        let hit = bedrock_apply_player_damage(f32::NAN, 4.0, 3.0, false);
        assert_eq!(hit.to_health, 0.0);
        assert_eq!(hit.absorption_pool, 1.0);
        assert_eq!(hit.health, 0.0);
        assert!(hit.dead);
        // A corrupt pool reads as empty through the absorption
        // owner even when dealt itself is corrupt, so the caller
        // never writes the corrupt pool back.
        for pool in [f64::NAN, f64::INFINITY, -4.0] {
            let hit = bedrock_apply_player_damage(20.0, pool, f64::NAN, false);
            assert_eq!(hit.dealt, 0.0);
            assert_eq!(hit.absorption_pool, 0.0);
            assert_eq!(hit.health, 20.0);
            assert!(!hit.dead);
            let hit = bedrock_apply_player_damage(20.0, pool, 6.0, false);
            assert_eq!(hit.absorbed, 0.0);
            assert_eq!(hit.to_health, 6.0);
            assert_eq!(hit.health, 14.0);
        }
    }
}

#[cfg(test)]
mod equipment_tests {
    use super::*;
    use crate::living_damage::Reduction;
    use crate::synced_floats::FloatValue;
    use std::convert::Infallible;

    #[derive(Debug)]
    struct MockAttrError;
    #[derive(Default)]
    struct MockAttrs {
        // Shared so a test can flip/count registry lookups while
        // the damage entry holds `&mut MockAttrs`.
        lookups: std::rc::Rc<std::cell::Cell<usize>>,
        missing: std::rc::Rc<std::cell::Cell<bool>>,
    }
    impl HealthAttributes for MockAttrs {
        type Key = ();
        type Error = MockAttrError;
        fn health_attribute_key(&self, _name: &str) -> Option<()> {
            self.lookups.set(self.lookups.get() + 1);
            if self.missing.get() {
                None
            } else {
                Some(())
            }
        }
        fn health_attribute_value(&mut self, _key: ()) -> Result<f64, MockAttrError> {
            Ok(20.0)
        }
    }

    struct MockEnv;
    impl ArmorWorld for MockEnv {
        type Error = Infallible;
        type Weapon = ();
        type ServerLevel = ();
        fn weapon(&mut self) -> Result<Option<()>, Infallible> {
            Ok(None)
        }
        fn server_level(&mut self) -> Result<Option<()>, Infallible> {
            Ok(None)
        }
        fn modify_armor_effectiveness(
            &mut self,
            _l: (),
            _w: (),
            v: f32,
        ) -> Result<f32, Infallible> {
            Ok(v)
        }
    }
    impl Observer for MockEnv {
        type Error = Infallible;
        fn updated(&mut self, _data: &mut SyncedFloats, _id: u8) -> Result<(), Infallible> {
            Ok(())
        }
    }
    impl ServerDamageEnvironment<MockAttrs> for MockEnv {
        type Attacker = ();
        fn invulnerable(&mut self) -> Result<bool, Infallible> {
            Ok(false)
        }
        fn bypasses(&mut self, _kind: Bypass) -> Result<bool, Infallible> {
            Ok(false)
        }
        fn hurt_armor(&mut self, _a: &mut MockAttrs, _d: f32) -> Result<(), Infallible> {
            Ok(())
        }
        fn has_resistance(&mut self) -> Result<bool, Infallible> {
            Ok(false)
        }
        fn resistance_amplifier(&mut self) -> Result<i32, Infallible> {
            Ok(0)
        }
        fn award_resisted(&mut self, _v: i32) -> Result<(), Infallible> {
            Ok(())
        }
        fn attacker(&mut self) -> Result<Option<()>, Infallible> {
            Ok(None)
        }
        fn award_dealt_resisted(&mut self, _v: i32) -> Result<(), Infallible> {
            Ok(())
        }
        fn damage_protection(&mut self, _l: ()) -> Result<f32, Infallible> {
            Ok(0.0)
        }
        fn award_self(&mut self, _s: DamageStat, _v: i32) -> Result<(), Infallible> {
            Ok(())
        }
        fn award_attacker(
            &mut self,
            _a: (),
            _s: DamageStat,
            _v: i32,
        ) -> Result<(), Infallible> {
            Ok(())
        }
        fn source_food_exhaustion(&mut self) -> Result<f32, Infallible> {
            Ok(0.0)
        }
        fn ability_invulnerable(&self) -> bool {
            false
        }
        fn level_is_client(&mut self) -> Result<bool, Infallible> {
            Ok(false)
        }
        fn record_damage(&mut self, _v: f32) -> Result<(), Infallible> {
            Ok(())
        }
        fn damage_event(&mut self) -> Result<(), Infallible> {
            Ok(())
        }
    }

    fn run(damage: f32, bypass_armor: bool) -> (DamageContainer, f32) {
        run_entry(damage, Some(bypass_armor))
    }

    fn run_immunity(damage: f32) -> (DamageContainer, f32) {
        run_entry(damage, None)
    }

    /// `Some(bypass_armor)` runs the equipment entry; `None` runs
    /// the immunity-check entry.
    fn run_entry(damage: f32, bypass_armor: Option<bool>) -> (DamageContainer, f32) {
        let (container, health, _) = run_entry_state(damage, bypass_armor, 20.0, 0.0);
        (container, health)
    }

    fn run_entry_state(
        damage: f32,
        bypass_armor: Option<bool>,
        health: f32,
        absorption: f32,
    ) -> (DamageContainer, f32, f32) {
        let mut attrs = MockAttrs::default();
        let mut data = SyncedFloats::new(&[
            FloatValue {
                id: 1,
                value: health,
            },
            FloatValue {
                id: 2,
                value: absorption,
            },
        ])
        .unwrap();
        let mut food = FoodData::default();
        let mut env = MockEnv;
        let mut container = DamageContainer::new(damage);
        let mut entry = ServerPlayerDamage::new(
            &mut attrs,
            &mut data,
            &mut food,
            PlayerFloatIds {
                health: 1,
                absorption: 2,
            },
            &mut env,
        )
        .unwrap();
        match bypass_armor {
            Some(bypass_armor) => {
                entry.apply_after_equipment(&mut container, damage, bypass_armor)
            }
            None => entry.apply_after_immunity_check(&mut container, damage),
        }
        .unwrap();
        (container, data.get(1).unwrap(), data.get(2).unwrap())
    }

    #[test]
    fn corrupt_equipment_damage_records_no_reduction_and_takes_no_health() {
        // Before the entry sanitize, a NaN/infinite hit recorded a
        // NaN/infinite Armor reduction (and the bypass arm poisoned
        // the magic reductions), and a negative hit recorded a
        // negative Armor reduction.
        for damage in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -5.0, 0.0] {
            for bypass_armor in [false, true] {
                let (container, health) = run(damage, bypass_armor);
                for reduction in [
                    Reduction::Invulnerability,
                    Reduction::Armor,
                    Reduction::Enchantments,
                    Reduction::MobEffects,
                    Reduction::Absorption,
                    Reduction::InnateResistance,
                ] {
                    assert_eq!(
                        container.reduction(reduction),
                        0.0,
                        "damage={damage} bypass={bypass_armor} reduction={reduction:?}"
                    );
                }
                assert_eq!(container.inflicted(), 0.0);
                assert_eq!(container.health_damage(), 0.0);
                assert_eq!(health, 20.0);
            }
        }
        // Valid hits are unchanged: bypass takes the full amount,
        // armor (mock attribute 20) takes a finite share.
        let (container, health) = run(10.0, true);
        assert_eq!(container.reduction(Reduction::Armor), 0.0);
        assert_eq!(container.inflicted(), 10.0);
        assert_eq!(health, 10.0);
        let (container, health) = run(10.0, false);
        let armor = container.reduction(Reduction::Armor);
        assert!(armor.is_finite() && armor > 0.0 && armor < 10.0);
        assert!(health < 20.0 && health > 10.0);
    }

    #[test]
    fn corrupt_immunity_damage_records_no_reduction_and_takes_no_health() {
        // The immunity-check entry handed the raw hit to the
        // sequence: `after_armor` read it as 0, so the recorded
        // Armor reduction was the raw NaN/infinite/negative value
        // itself, even though health was spared downstream.
        for damage in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -5.0, 0.0] {
            let (container, health) = run_immunity(damage);
            for reduction in [
                Reduction::Invulnerability,
                Reduction::Armor,
                Reduction::Enchantments,
                Reduction::MobEffects,
                Reduction::Absorption,
                Reduction::InnateResistance,
            ] {
                assert_eq!(
                    container.reduction(reduction),
                    0.0,
                    "damage={damage} reduction={reduction:?}"
                );
            }
            assert_eq!(container.inflicted(), 0.0);
            assert_eq!(container.health_damage(), 0.0);
            assert_eq!(health, 20.0);
        }
        // A valid hit is unchanged: armor (mock attribute 20)
        // takes a finite share and the rest reaches health.
        let (container, health) = run_immunity(10.0);
        let armor = container.reduction(Reduction::Armor);
        assert!(armor.is_finite() && armor > 0.0 && armor < 10.0);
        assert!(health < 20.0 && health > 10.0);
    }

    #[test]
    fn corrupt_stored_health_sanitized_when_absorption_eats_the_hit() {
        // The sequence sanitizes the health it reads but writes
        // health back only when damage remains; a pool-covered
        // hit returned early and left non-finite stored health
        // in place (never `<= 0`, so never dead), unlike the
        // Bedrock entry, which reports that state as 0.
        for health in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            // Equipment entry, armor bypassed: pool eats all 3.
            let (container, stored, pool) =
                run_entry_state(3.0, Some(true), health, 4.0);
            assert_eq!(container.reduction(Reduction::Absorption), 3.0);
            assert_eq!(container.health_damage(), 0.0);
            assert_eq!(stored, 0.0, "health={health}");
            assert_eq!(pool, 1.0);
            // Immunity-check entry: armor (mock attribute 20)
            // cuts the hit and the pool eats the rest.
            let (container, stored, pool) = run_entry_state(3.0, None, health, 4.0);
            assert_eq!(container.health_damage(), 0.0);
            assert_eq!(stored, 0.0, "health={health}");
            assert!(pool < 4.0 && pool > 1.0);
            // Damage reaching health already sanitized the read
            // and clamps the write at 0; unchanged.
            let (_, stored, pool) = run_entry_state(6.0, Some(true), health, 0.0);
            assert_eq!(stored, 0.0, "health={health}");
            assert_eq!(pool, 0.0);
        }
        // Finite stored health is untouched by a pool-covered hit.
        let (_, stored, pool) = run_entry_state(3.0, Some(true), 20.0, 4.0);
        assert_eq!(stored, 20.0);
        assert_eq!(pool, 1.0);
    }

    #[test]
    fn absorption_read_needs_no_attribute_registry_lookup() {
        // The pool read used to build the health binding, which
        // re-resolved the max-health/max-absorption keys by name
        // and `expect`-panicked if that lookup failed mid-hit,
        // though reading the synced float needs no maximum.
        let mut attrs = MockAttrs::default();
        let lookups = attrs.lookups.clone();
        let missing = attrs.missing.clone();
        let mut data = SyncedFloats::new(&[
            FloatValue {
                id: 1,
                value: 20.0,
            },
            FloatValue { id: 2, value: 4.0 },
        ])
        .unwrap();
        let mut food = FoodData::default();
        let mut env = MockEnv;
        let mut entry = ServerPlayerDamage::new(
            &mut attrs,
            &mut data,
            &mut food,
            PlayerFloatIds {
                health: 1,
                absorption: 2,
            },
            &mut env,
        )
        .unwrap();
        let resolved_at_construction = lookups.get();
        assert!(resolved_at_construction > 0);
        // Registry definitions vanish after construction: the
        // read still returns the stored pool, with no new lookup
        // (before the fix this panicked in the binding `expect`).
        missing.set(true);
        let pool = <ServerPlayerDamage<'_, MockEnv, MockAttrs> as DamageWorld>::absorption(
            &mut entry,
        )
        .unwrap();
        assert_eq!(pool, 4.0);
        assert_eq!(lookups.get(), resolved_at_construction);
    }

    #[test]
    fn health_writes_error_instead_of_panicking_when_registry_vanishes() {
        // The write path rebuilt the health binding with an
        // `expect`, so max-health/max-absorption definitions
        // vanishing after construction panicked mid-hit instead
        // of returning an error the caller can handle.
        let mut attrs = MockAttrs::default();
        let missing = attrs.missing.clone();
        let mut data = SyncedFloats::new(&[
            FloatValue {
                id: 1,
                value: 20.0,
            },
            FloatValue { id: 2, value: 4.0 },
        ])
        .unwrap();
        let mut food = FoodData::default();
        let mut env = MockEnv;
        let mut entry = ServerPlayerDamage::new(
            &mut attrs,
            &mut data,
            &mut food,
            PlayerFloatIds {
                health: 1,
                absorption: 2,
            },
            &mut env,
        )
        .unwrap();
        type World<'a> = ServerPlayerDamage<'a, MockEnv, MockAttrs>;
        // Valid writes are unchanged while the registry resolves.
        <World<'_> as DamageWorld>::set_health(&mut entry, 15.0).unwrap();
        <World<'_> as DamageWorld>::set_absorption(&mut entry, 2.0).unwrap();
        assert_eq!(<World<'_> as DamageWorld>::health(&mut entry).unwrap(), 15.0);
        assert_eq!(
            <World<'_> as DamageWorld>::absorption(&mut entry).unwrap(),
            2.0
        );
        // Definitions vanish: both writes error as Schema (before
        // the fix this panicked in the binding `expect`) and the
        // stored values keep their last valid state.
        missing.set(true);
        assert!(matches!(
            <World<'_> as DamageWorld>::set_health(&mut entry, 10.0),
            Err(ServerDamageError::Schema(_))
        ));
        assert!(matches!(
            <World<'_> as DamageWorld>::set_absorption(&mut entry, 1.0),
            Err(ServerDamageError::Schema(_))
        ));
        assert_eq!(<World<'_> as DamageWorld>::health(&mut entry).unwrap(), 15.0);
        assert_eq!(
            <World<'_> as DamageWorld>::absorption(&mut entry).unwrap(),
            2.0
        );
    }
}
