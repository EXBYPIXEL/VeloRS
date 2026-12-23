//! Server-player outer hurt composed with registered attributes and player storage.
use crate::{
    attribute_health::HealthAttributes,
    attributes::entity::EntityAttributes,
    combat_rules::ArmorWorld,
    damage_immunity::{self, ImmunityWorld},
    food::{Difficulty, FoodData},
    living_damage::DamageContainer,
    living_hurt::{self, HurtState, HurtTag, HurtWorld, PendingHurt},
    player_health::PlayerFloatIds,
    player_hurt::{
        CausingEntity, PlayerHurtWorld, ServerPlayerHurtWorld, server_player_hurt_server,
        server_player_hurt_until_helmet,
    },
    server_player_damage::{ServerDamageEnvironment, ServerDamageError, ServerPlayerDamage},
    synced_floats::{DataError, SyncedFloats},
};
use std::io;
type Error<E> = <E as ArmorWorld>::Error;
pub trait CombatEnvironment<A: HealthAttributes = EntityAttributes>:
    ServerDamageEnvironment<A>
    + ServerPlayerHurtWorld<Error = <Self as ArmorWorld>::Error>
    + ImmunityWorld<Error = <Self as ArmorWorld>::Error>
{
    /// Direct death flag. Horizon `isDeadOrDying` is
    /// `dead || getHealth() <= 0`: the flag is read first and
    /// short-circuits the health read (see `dead_or_dying_verdict`).
    fn dead_flag(&self) -> bool;
    /// `HurtWorld::hurt_start` with live read-only player attributes, health and absorption.
    fn hurt_start_with_body(
        &mut self,
        state: &mut HurtState<Self::Source>,
        _attributes: &A,
        _health: f32,
        _absorption: f32,
        container: &mut DamageContainer,
    ) -> Result<bool, Error<Self>> {
        HurtWorld::hurt_start(self, state, container)
    }
    /// `HurtWorld::damage_post` with live read-only player attributes, health and absorption.
    fn damage_post_with_body(
        &mut self,
        state: &mut HurtState<Self::Source>,
        _attributes: &A,
        _health: f32,
        _absorption: f32,
        container: &DamageContainer,
    ) -> Result<(), Error<Self>> {
        HurtWorld::damage_post(self, state, container)
    }
}
pub struct ServerPlayerCombat<'a, E, A: HealthAttributes = EntityAttributes> {
    attributes: &'a mut A,
    data: &'a mut SyncedFloats,
    food: &'a mut FoodData,
    ids: PlayerFloatIds,
    environment: &'a mut E,
}
impl<'a, A: HealthAttributes, E: CombatEnvironment<A>> ServerPlayerCombat<'a, E, A> {
    pub fn new(
        attributes: &'a mut A,
        data: &'a mut SyncedFloats,
        food: &'a mut FoodData,
        ids: PlayerFloatIds,
        environment: &'a mut E,
    ) -> io::Result<Self> {
        ServerPlayerDamage::new(attributes, data, food, ids, environment)?;
        Ok(Self {
            attributes,
            data,
            food,
            ids,
            environment,
        })
    }
    pub fn hurt(
        &mut self,
        state: &mut HurtState<E::Source>,
        damage: f32,
    ) -> Result<bool, ServerDamageError<Error<E>, A::Error>> {
        server_player_hurt_server(state, self, damage)
    }
    /// [`Self::hurt`] up to `hurtHelmet`; none for a hit refused on the way.
    pub fn hurt_until_helmet(
        &mut self,
        state: &mut HurtState<E::Source>,
        damage: f32,
    ) -> Result<Option<PendingHurt<E::UseItem>>, ServerDamageError<Error<E>, A::Error>> {
        server_player_hurt_until_helmet(state, self, damage)
    }
    /// The rest of a hit whose helmet the caller has worn.
    pub fn hurt_after_helmet(
        &mut self,
        state: &mut HurtState<E::Source>,
        hit: PendingHurt<E::UseItem>,
    ) -> Result<bool, ServerDamageError<Error<E>, A::Error>> {
        living_hurt::hurt_after_helmet(state, self, hit)
    }
    pub fn finish_selected_equipment(
        &mut self,
        state: &mut HurtState<E::Source>,
        mut selected: living_hurt::SelectedHurt<E::UseItem>,
        inner: Option<bool>,
    ) -> Result<bool, ServerDamageError<Error<E>, A::Error>> {
        if let Some(bypass) = inner {
            self.apply_equipment_inner(&mut selected.hit.container, selected.damage, bypass)?;
        }
        living_hurt::finish_equipment_hurt(state, self, selected)
    }
    /// The inner immunity and armor-bypass gates precede ordinary equipment wear.
    pub fn prepare_equipment_inner(
        &mut self,
    ) -> Result<Option<bool>, ServerDamageError<Error<E>, A::Error>> {
        if damage_immunity::server_player_immunity(self.environment)
            .map_err(ServerDamageError::Environment)?
        {
            return Ok(None);
        }
        self.environment
            .bypasses(crate::damage_reduction::Bypass::Armor)
            .map(Some)
            .map_err(ServerDamageError::Environment)
    }
    pub fn apply_equipment_inner(
        &mut self,
        container: &mut DamageContainer,
        damage: f32,
        bypass_armor: bool,
    ) -> Result<(), ServerDamageError<Error<E>, A::Error>> {
        damage_schema(ServerPlayerDamage::new(
            self.attributes,
            self.data,
            self.food,
            self.ids,
            self.environment,
        ))?
        .apply_after_equipment(container, damage, bypass_armor)
    }
}
impl<A: HealthAttributes, E: CombatEnvironment<A>> HurtWorld for ServerPlayerCombat<'_, E, A> {
    type Error = ServerDamageError<Error<E>, A::Error>;
    type Source = E::Source;
    type UseItem = E::UseItem;
    type Blocking = E::Blocking;
    type Sound = E::Sound;
    fn source(&self) -> Self::Source {
        self.environment.source()
    }
    fn is_server_player(&self) -> bool {
        true
    }
    fn dead_or_dying(&mut self, _: &mut HurtState<Self::Source>) -> Result<bool, Self::Error> {
        dead_or_dying_verdict(self.environment.dead_flag(), || {
            self.data
                .get(self.ids.health)
                .map_err(|id| ServerDamageError::Data(DataError::UnknownId(id)))
        })
    }
    fn actually_hurt(
        &mut self,
        _: &mut HurtState<Self::Source>,
        container: &mut DamageContainer,
        damage: f32,
    ) -> Result<(), Self::Error> {
        if damage_immunity::server_player_immunity(self.environment)
            .map_err(ServerDamageError::Environment)?
        {
            return Ok(());
        }
        damage_schema(ServerPlayerDamage::new(
            self.attributes,
            self.data,
            self.food,
            self.ids,
            self.environment,
        ))?
        .apply_after_immunity_check(container, damage)
    }
    fn blocking_component(&mut self, item: Self::UseItem) -> Option<Self::Blocking> {
        self.environment.blocking_component(item)
    }
    fn invulnerable(&mut self, _: &mut HurtState<Self::Source>) -> Result<bool, Self::Error> {
        damage_immunity::server_player_immunity(self.environment)
            .map_err(ServerDamageError::Environment)
    }
    fn tag(
        &mut self,
        state: &mut HurtState<Self::Source>,
        tag: HurtTag,
    ) -> Result<bool, Self::Error> {
        HurtWorld::tag(self.environment, state, tag).map_err(ServerDamageError::Environment)
    }
    fn fire_resistance(
        &mut self,
        state: &mut HurtState<Self::Source>,
    ) -> Result<bool, Self::Error> {
        HurtWorld::fire_resistance(self.environment, state).map_err(ServerDamageError::Environment)
    }
    fn hurt_start(
        &mut self,
        state: &mut HurtState<Self::Source>,
        container: &mut DamageContainer,
    ) -> Result<bool, Self::Error> {
        let health = self
            .data
            .get(self.ids.health)
            .map_err(|id| ServerDamageError::Data(DataError::UnknownId(id)))?;
        let absorption = self
            .data
            .get(self.ids.absorption)
            .map_err(|id| ServerDamageError::Data(DataError::UnknownId(id)))?;
        self.environment
            .hurt_start_with_body(state, self.attributes, health, absorption, container)
            .map_err(ServerDamageError::Environment)
    }
    fn sleeping(&mut self, state: &mut HurtState<Self::Source>) -> Result<bool, Self::Error> {
        HurtWorld::sleeping(self.environment, state).map_err(ServerDamageError::Environment)
    }
    fn stop_sleeping(&mut self, state: &mut HurtState<Self::Source>) -> Result<(), Self::Error> {
        HurtWorld::stop_sleeping(self.environment, state).map_err(ServerDamageError::Environment)
    }
    fn use_item(
        &mut self,
        state: &mut HurtState<Self::Source>,
    ) -> Result<Self::UseItem, Self::Error> {
        HurtWorld::use_item(self.environment, state).map_err(ServerDamageError::Environment)
    }
    fn apply_blocking(
        &mut self,
        state: &mut HurtState<Self::Source>,
        damage: f32,
    ) -> Result<f32, Self::Error> {
        HurtWorld::apply_blocking(self.environment, state, damage)
            .map_err(ServerDamageError::Environment)
    }
    fn freeze_hurts_extra(
        &mut self,
        state: &mut HurtState<Self::Source>,
    ) -> Result<bool, Self::Error> {
        HurtWorld::freeze_hurts_extra(self.environment, state)
            .map_err(ServerDamageError::Environment)
    }
    fn helmet_empty(&mut self, state: &mut HurtState<Self::Source>) -> Result<bool, Self::Error> {
        HurtWorld::helmet_empty(self.environment, state).map_err(ServerDamageError::Environment)
    }
    fn hurt_helmet(
        &mut self,
        state: &mut HurtState<Self::Source>,
        damage: f32,
    ) -> Result<(), Self::Error> {
        HurtWorld::hurt_helmet(self.environment, state, damage)
            .map_err(ServerDamageError::Environment)
    }
    fn resolve_mob(&mut self, state: &mut HurtState<Self::Source>) -> Result<(), Self::Error> {
        HurtWorld::resolve_mob(self.environment, state).map_err(ServerDamageError::Environment)
    }
    fn resolve_player(&mut self, state: &mut HurtState<Self::Source>) -> Result<(), Self::Error> {
        HurtWorld::resolve_player(self.environment, state).map_err(ServerDamageError::Environment)
    }
    fn on_blocked(
        &mut self,
        state: &mut HurtState<Self::Source>,
        block: Self::Blocking,
    ) -> Result<(), Self::Error> {
        HurtWorld::on_blocked(self.environment, state, block)
            .map_err(ServerDamageError::Environment)
    }
    fn broadcast_damage(&mut self, state: &mut HurtState<Self::Source>) -> Result<(), Self::Error> {
        HurtWorld::broadcast_damage(self.environment, state).map_err(ServerDamageError::Environment)
    }
    fn mark_hurt(&mut self, state: &mut HurtState<Self::Source>) -> Result<(), Self::Error> {
        HurtWorld::mark_hurt(self.environment, state).map_err(ServerDamageError::Environment)
    }
    fn knockback(
        &mut self,
        state: &mut HurtState<Self::Source>,
        damage: f32,
        blocked: bool,
    ) -> Result<(), Self::Error> {
        HurtWorld::knockback(self.environment, state, damage, blocked)
            .map_err(ServerDamageError::Environment)
    }
    fn death_protection(
        &mut self,
        state: &mut HurtState<Self::Source>,
    ) -> Result<bool, Self::Error> {
        HurtWorld::death_protection(self.environment, state).map_err(ServerDamageError::Environment)
    }
    fn death_sound(
        &mut self,
        state: &mut HurtState<Self::Source>,
    ) -> Result<Self::Sound, Self::Error> {
        HurtWorld::death_sound(self.environment, state).map_err(ServerDamageError::Environment)
    }
    fn make_sound(
        &mut self,
        state: &mut HurtState<Self::Source>,
        sound: Self::Sound,
    ) -> Result<(), Self::Error> {
        HurtWorld::make_sound(self.environment, state, sound)
            .map_err(ServerDamageError::Environment)
    }
    fn secondary_sound(&mut self, state: &mut HurtState<Self::Source>) -> Result<(), Self::Error> {
        HurtWorld::secondary_sound(self.environment, state).map_err(ServerDamageError::Environment)
    }
    fn die(&mut self, state: &mut HurtState<Self::Source>) -> Result<(), Self::Error> {
        HurtWorld::die(self.environment, state).map_err(ServerDamageError::Environment)
    }
    fn hurt_sound(&mut self, state: &mut HurtState<Self::Source>) -> Result<(), Self::Error> {
        HurtWorld::hurt_sound(self.environment, state).map_err(ServerDamageError::Environment)
    }
    fn game_time(&mut self, state: &mut HurtState<Self::Source>) -> Result<i64, Self::Error> {
        HurtWorld::game_time(self.environment, state).map_err(ServerDamageError::Environment)
    }
    fn effects_on_hurt(
        &mut self,
        state: &mut HurtState<Self::Source>,
        damage: f32,
    ) -> Result<(), Self::Error> {
        HurtWorld::effects_on_hurt(self.environment, state, damage)
            .map_err(ServerDamageError::Environment)
    }
    fn player_hurt_criterion(
        &mut self,
        state: &mut HurtState<Self::Source>,
        original: f32,
        damage: f32,
        blocked: bool,
    ) -> Result<(), Self::Error> {
        HurtWorld::player_hurt_criterion(self.environment, state, original, damage, blocked)
            .map_err(ServerDamageError::Environment)
    }
    fn award_blocked(
        &mut self,
        state: &mut HurtState<Self::Source>,
        amount: i32,
    ) -> Result<(), Self::Error> {
        HurtWorld::award_blocked(self.environment, state, amount)
            .map_err(ServerDamageError::Environment)
    }
    fn attacker_criterion(
        &mut self,
        state: &mut HurtState<Self::Source>,
        original: f32,
        damage: f32,
        blocked: bool,
    ) -> Result<(), Self::Error> {
        HurtWorld::attacker_criterion(self.environment, state, original, damage, blocked)
            .map_err(ServerDamageError::Environment)
    }
    fn damage_post(
        &mut self,
        state: &mut HurtState<Self::Source>,
        container: &DamageContainer,
    ) -> Result<(), Self::Error> {
        let health = self
            .data
            .get(self.ids.health)
            .map_err(|id| ServerDamageError::Data(DataError::UnknownId(id)))?;
        let absorption = self
            .data
            .get(self.ids.absorption)
            .map_err(|id| ServerDamageError::Data(DataError::UnknownId(id)))?;
        self.environment
            .damage_post_with_body(state, self.attributes, health, absorption, container)
            .map_err(ServerDamageError::Environment)
    }
}
impl<A: HealthAttributes, E: CombatEnvironment<A>> PlayerHurtWorld
    for ServerPlayerCombat<'_, E, A>
{
    fn ability_invulnerable(&self) -> bool {
        ServerDamageEnvironment::ability_invulnerable(self.environment)
    }
    fn bypasses_invulnerability(
        &mut self,
        state: &mut HurtState<Self::Source>,
    ) -> Result<bool, Self::Error> {
        PlayerHurtWorld::bypasses_invulnerability(self.environment, state)
            .map_err(ServerDamageError::Environment)
    }
    fn remove_shoulders(&mut self, state: &mut HurtState<Self::Source>) -> Result<(), Self::Error> {
        PlayerHurtWorld::remove_shoulders(self.environment, state)
            .map_err(ServerDamageError::Environment)
    }
    fn scales_with_difficulty(
        &mut self,
        state: &mut HurtState<Self::Source>,
    ) -> Result<bool, Self::Error> {
        PlayerHurtWorld::scales_with_difficulty(self.environment, state)
            .map_err(ServerDamageError::Environment)
    }
    fn difficulty(
        &mut self,
        state: &mut HurtState<Self::Source>,
    ) -> Result<Difficulty, Self::Error> {
        PlayerHurtWorld::difficulty(self.environment, state).map_err(ServerDamageError::Environment)
    }
    fn weapon_knocks_back_even_with_zero_damage(
        &mut self,
        state: &mut HurtState<Self::Source>,
    ) -> Result<bool, Self::Error> {
        // Forward explicitly: the trait default is `Ok(false)`, so
        // omitting this override (the old shape here) silently
        // dropped the environment's zero-damage knockback-weapon
        // verdict and `player_hurt_until_helmet` refused a hit
        // Horizon lets through for its knockback.
        weapon_knockback_verdict(
            PlayerHurtWorld::weapon_knocks_back_even_with_zero_damage(
                self.environment,
                state,
            ),
        )
    }
}
impl<A: HealthAttributes, E: CombatEnvironment<A>> ServerPlayerHurtWorld
    for ServerPlayerCombat<'_, E, A>
{
    type Player = E::Player;
    type Arrow = E::Arrow;
    fn causing_entity(
        &mut self,
        state: &mut HurtState<Self::Source>,
    ) -> Result<CausingEntity<Self::Player, Self::Arrow>, Self::Error> {
        self.environment
            .causing_entity(state)
            .map_err(ServerDamageError::Environment)
    }
    fn arrow_player_owner(
        &mut self,
        state: &mut HurtState<Self::Source>,
        arrow: Self::Arrow,
    ) -> Result<Option<Self::Player>, Self::Error> {
        self.environment
            .arrow_player_owner(state, arrow)
            .map_err(ServerDamageError::Environment)
    }
    fn can_harm_player(
        &mut self,
        state: &mut HurtState<Self::Source>,
        player: Self::Player,
    ) -> Result<bool, Self::Error> {
        self.environment
            .can_harm_player(state, player)
            .map_err(ServerDamageError::Environment)
    }
}

/// Re-binding the inner damage composition at hit time re-resolves
/// the armor/toughness and max-health/max-absorption definitions
/// (and the synced health/absorption fields) that construction
/// validated. Nothing in the `HealthAttributes` contract makes
/// that resolution immutable -- `health_attribute_key` takes
/// `&self`, so an interior-mutable attribute map (or equipment
/// breakage updating the live map mid-hit) can stop resolving a
/// definition between construction and the hit. The old
/// `.expect("validated immutable player schema")` panicked
/// mid-hit then; surface it as the `Schema` error that exists for
/// exactly this, as `ServerPlayerDamage::health_binding` already
/// does for its own re-resolution.
fn damage_schema<T, E, A>(binding: io::Result<T>) -> Result<T, ServerDamageError<E, A>> {
    binding.map_err(ServerDamageError::Schema)
}

/// The environment's zero-damage knockback-weapon verdict, carried
/// through verbatim (see the `PlayerHurtWorld` impl above): `true`
/// lets the zero hit reach living hurt, `false` refuses it, and a
/// failed lookup surfaces as an environment error like every
/// sibling forward -- never as the trait default `false`.
fn weapon_knockback_verdict<E, A>(
    verdict: Result<bool, E>,
) -> Result<bool, ServerDamageError<E, A>> {
    verdict.map_err(ServerDamageError::Environment)
}

/// Horizon `LivingEntity.isDeadOrDying`: `dead || getHealth() <= 0`,
/// the same order `living_health::is_dead_or_dying` owns. The dead
/// flag short-circuits first, so a dead player still reports dying
/// even when the fallible synchronized-health read would fail;
/// reading health first (the old order here) turned that hit into
/// an error instead of a refusal, and a caller mapping the error
/// to "not dying" would revive the dead player. NaN health alone
/// is not dying, as in Horizon (`NaN <= 0` is false).
fn dead_or_dying_verdict<E>(
    dead: bool,
    health: impl FnOnce() -> Result<f32, E>,
) -> Result<bool, E> {
    if dead {
        Ok(true)
    } else {
        Ok(health()? <= 0.0)
    }
}

// ---------------------------------------------------------------------------
// Bedrock harmonization: the live Bedrock server player has no registered
// attribute map, synchronized-float store or combat environment object --
// it holds plain fields (spawned/dead/gamemode immunity verdict, cause
// string, inventory armor). The one composition decision that transfers
// without inventing that environment is `prepare_equipment_inner` above:
// the inner immunity gate refuses the hit outright (`None`), otherwise
// the armor-bypass verdict is carried into ordinary equipment wear and
// armor reduction (`Some(bypasses_armor)`). This plain form is that exact
// decision; the Bedrock caller supplies its immunity verdict (spawned /
// dead / ability, via `can_take_damage`) and the cause's
// `bypasses_armor` tag verdict, then wears armor through the inventory
// owner only on `Some(false)`, before armor value is queried -- the same
// order `damage_reduction::after_armor` runs `hurt_armor` in. The full
// generic composition above stays unwired until a real attribute /
// synced-float environment exists on the Bedrock player; no synthetic
// environment is fabricated here.
//
// The amount is part of the gate, as in Horizon `Player.hurtServer`
// (`damage == 0` refuses before `LivingEntity.hurtServer` stops the
// sleeper): the Bedrock caller wakes the player immediately after this
// gate and only then runs its hurt-frame filter, which refuses every
// non-finite or non-positive amount -- so without the amount here a
// zero/negative/NaN/infinite hit (e.g. a plugin-set amount) cleared
// sleeping and the bed position, then dealt nothing and sent no wake
// cue. Refusing it here keeps the refusal ahead of every side effect,
// with the same predicate the downstream filter applies. One edge is
// spelled in the caller's `f64`, not Horizon's float domain: the
// hurt-frame filter casts the amount to `f32`, so a positive `f64`
// below the smallest `f32` subnormal underflows to a zero hit there
// (same silent wake, dealt nothing) and is refused here too. The
// overflow edge is the opposite: a finite `f64` above the `f32`
// range is a real, enormous hit -- the filter accepts finite amounts
// and Horizon's cooldown selection clamps the resulting infinite
// `f32` to `f32::MAX` (`living_hurt::bedrock_hurt_frame`), while
// frame-bypassing causes carry the finite amount through to the
// saturating health subtraction. Casting first and refusing
// non-finite `f32` ate that whole hit at this gate instead, so only
// a genuinely non-finite `f64` (which the filter refuses) is refused
// for non-finiteness here.
pub fn bedrock_prepare_equipment_inner(
    immune: bool,
    bypasses_armor: bool,
    amount: f64,
) -> Option<bool> {
    // One comparison fewer than spelling every refusal out
    // (`!is_finite || amount <= 0.0 || amount as f32 == 0.0`), with
    // the same verdict on every amount: NaN, zero, negatives and
    // the underflow-to-zero positives above all cast to an `f32`
    // that is not `> 0.0`, a finite overflow casts to `+inf` and
    // passes as the enormous hit it is, and only a genuinely
    // infinite amount -- whose cast would also pass `> 0.0` --
    // needs its own refusal.
    if immune || amount == f64::INFINITY || !(amount as f32 > 0.0) {
        None
    } else {
        Some(bypasses_armor)
    }
}

#[cfg(test)]
mod bedrock_equipment_inner_tests {
    use super::bedrock_prepare_equipment_inner;

    #[test]
    fn immunity_refuses_before_the_armor_verdict() {
        // Immune: refused whatever the armor verdict would be.
        assert_eq!(bedrock_prepare_equipment_inner(true, false, 5.0), None);
        assert_eq!(bedrock_prepare_equipment_inner(true, true, 5.0), None);
        // Not immune: the bypass verdict is carried through verbatim --
        // Some(false) wears armor, Some(true) skips wear and reduction.
        assert_eq!(
            bedrock_prepare_equipment_inner(false, false, 5.0),
            Some(false)
        );
        assert_eq!(
            bedrock_prepare_equipment_inner(false, true, 5.0),
            Some(true)
        );
        // A hit the hurt-frame filter would refuse anyway is refused
        // here, before the caller wakes a sleeping player for it.
        for amount in [
            0.0,
            -0.0,
            -1.0,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            assert_eq!(
                bedrock_prepare_equipment_inner(false, false, amount),
                None,
                "amount {amount}"
            );
        }
        // The zero hit spelled in f64: below the smallest f32
        // subnormal the downstream f32 cast underflows to zero, so
        // it is refused here, before the wake.
        for amount in [1e-50, f64::MIN_POSITIVE, -1e-50] {
            assert_eq!(
                bedrock_prepare_equipment_inner(false, false, amount),
                None,
                "amount {amount}"
            );
        }
        // The exact underflow boundary: half the smallest f32
        // subnormal ties to even and casts to zero, so it is
        // refused; one f64 ulp above the tie casts up to that
        // subnormal and is a real (if negligible) float hit.
        let half_subnormal = f32::from_bits(1) as f64 / 2.0;
        assert_eq!(
            bedrock_prepare_equipment_inner(false, false, half_subnormal),
            None
        );
        assert_eq!(
            bedrock_prepare_equipment_inner(
                false,
                false,
                half_subnormal * (1.0 + f64::EPSILON)
            ),
            Some(false)
        );
        // The f32 boundaries themselves are real float hits and pass:
        // the smallest subnormal and the largest finite float. A
        // finite f64 past the f32 range passes too: it is an enormous
        // real hit the downstream filter accepts and Horizon's
        // cooldown selection clamps to f32::MAX, not the non-finite
        // hit refused above -- refusing it here ate the whole hit.
        for amount in [
            f32::from_bits(1) as f64,
            f32::MAX as f64,
            f32::MAX as f64 * 2.0,
            1e300,
            f64::MAX,
        ] {
            assert_eq!(
                bedrock_prepare_equipment_inner(false, false, amount),
                Some(false),
                "amount {amount}"
            );
            // Immunity still refuses even an overflowing hit.
            assert_eq!(
                bedrock_prepare_equipment_inner(true, false, amount),
                None,
                "amount {amount}"
            );
        }
    }
}

#[cfg(test)]
mod dead_or_dying_tests {
    use super::dead_or_dying_verdict;

    #[test]
    fn dead_flag_short_circuits_before_health_read() {
        // Horizon order `dead || health <= 0`: a dead player is
        // dying without the fallible health read running at all,
        // so a broken health field cannot error/revive them.
        assert_eq!(
            dead_or_dying_verdict::<&str>(true, || panic!("health read")),
            Ok(true)
        );
        // Not dead: the health test decides, NaN included.
        assert_eq!(dead_or_dying_verdict::<&str>(false, || Ok(0.0)), Ok(true));
        assert_eq!(dead_or_dying_verdict::<&str>(false, || Ok(-1.0)), Ok(true));
        assert_eq!(
            dead_or_dying_verdict::<&str>(false, || Ok(20.0)),
            Ok(false)
        );
        assert_eq!(
            dead_or_dying_verdict::<&str>(false, || Ok(f32::NAN)),
            Ok(false)
        );
        // A failed health read still surfaces when not dead.
        assert_eq!(
            dead_or_dying_verdict::<&str>(false, || Err("health")),
            Err("health")
        );
    }
}

#[cfg(test)]
mod weapon_knockback_tests {
    use super::{weapon_knockback_verdict, ServerDamageError};

    #[test]
    fn environment_verdict_is_carried_not_defaulted() {
        // A knockback weapon verdict from the environment lets the
        // zero-damage hit through; it must not collapse to the
        // trait default `false` the wrapper used to report.
        assert!(weapon_knockback_verdict::<&str, ()>(Ok(true)).unwrap());
        assert!(!weapon_knockback_verdict::<&str, ()>(Ok(false)).unwrap());
        // A failed weapon lookup is an environment error, not a
        // silent `false` refusal.
        assert!(matches!(
            weapon_knockback_verdict::<&str, ()>(Err("weapon")),
            Err(ServerDamageError::Environment("weapon"))
        ));
    }
}

#[cfg(test)]
mod damage_schema_tests {
    use super::{damage_schema, ServerDamageError};
    use std::io;

    #[test]
    fn unresolvable_schema_is_an_error_not_a_panic() {
        // A binding that still resolves passes through untouched.
        assert_eq!(damage_schema::<_, &str, ()>(Ok(7)).unwrap(), 7);
        // A definition that stopped resolving between construction
        // and the hit surfaces as `Schema`; the old `expect`
        // panicked mid-hit on exactly this failure.
        let failed = damage_schema::<(), &str, ()>(Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "missing ARMOR definition",
        )));
        assert!(matches!(failed, Err(ServerDamageError::Schema(_))));
    }
}
