//! Outer living damage dispatch, cooldown writes and post-hit service ordering.
//!
//! Bedrock harmonization: the copied dispatch below is unchanged. The
//! production Bedrock server keeps its own post-hit services (knockback,
//! sounds, death, criteria) in its damage path, so the slice wired live
//! there is the cooldown decision itself, through [`bedrock_hurt_frame`]
//! (its only production caller is the player hurt-frame filter in the
//! server damage path), which drives the copied `hurt_until_helmet` +
//! `select_equipment_hurt` rather than reimplementing the i-frame rule.
//! The rest of the dispatch below is crate-internal composition surface
//! (`player_hurt` / `server_player_combat`): it has no production caller
//! in the server yet and is not live, so its entry points are
//! `pub(crate)`. The shared types stay `pub` only because those crate
//! modules name them in their own public signatures.
use crate::living_damage::{DamageContainer, Reduction, STAT_LIMIT, stat_amount};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HurtTag {
    Fire,
    Freezing,
    DamagesHelmet,
    BypassesCooldown,
    NoImpact,
    NoKnockback,
}
#[derive(Clone, Debug)]
pub struct HurtState<S> {
    pub no_action_time: i32,
    pub cooldown: i32,
    pub last_hurt: f32,
    pub hurt_duration: i32,
    pub hurt_time: i32,
    pub last_source: Option<S>,
    pub last_stamp: i64,
}
/// One invocation retains the same incoming source and server level. Services
/// receive live state so reentrant callbacks preserve native write ordering.
pub trait HurtWorld {
    type Error;
    type Source: Copy;
    type UseItem: Copy;
    type Blocking: Copy;
    type Sound: Copy;
    fn source(&self) -> Self::Source;
    fn is_server_player(&self) -> bool;
    fn invulnerable(&mut self, s: &mut HurtState<Self::Source>) -> Result<bool, Self::Error>;
    fn dead_or_dying(&mut self, s: &mut HurtState<Self::Source>) -> Result<bool, Self::Error>;
    fn tag(&mut self, s: &mut HurtState<Self::Source>, tag: HurtTag) -> Result<bool, Self::Error>;
    fn fire_resistance(&mut self, s: &mut HurtState<Self::Source>) -> Result<bool, Self::Error>;
    /// The hit once the guards above passed (`LivingIncomingDamageEvent`): it may change the
    /// container's new damage and post-attack invulnerability ticks, and true refuses the
    /// hit. The default does nothing.
    fn hurt_start(
        &mut self,
        _s: &mut HurtState<Self::Source>,
        _container: &mut DamageContainer,
    ) -> Result<bool, Self::Error> {
        Ok(false)
    }
    fn sleeping(&mut self, s: &mut HurtState<Self::Source>) -> Result<bool, Self::Error>;
    fn stop_sleeping(&mut self, s: &mut HurtState<Self::Source>) -> Result<(), Self::Error>;
    fn use_item(&mut self, s: &mut HurtState<Self::Source>) -> Result<Self::UseItem, Self::Error>;
    fn apply_blocking(
        &mut self,
        s: &mut HurtState<Self::Source>,
        damage: f32,
    ) -> Result<f32, Self::Error>;
    fn freeze_hurts_extra(&mut self, s: &mut HurtState<Self::Source>) -> Result<bool, Self::Error>;
    fn helmet_empty(&mut self, s: &mut HurtState<Self::Source>) -> Result<bool, Self::Error>;
    fn hurt_helmet(
        &mut self,
        s: &mut HurtState<Self::Source>,
        damage: f32,
    ) -> Result<(), Self::Error>;
    /// `actuallyHurt` of `damage`, the hit's sequence in `container`.
    fn actually_hurt(
        &mut self,
        s: &mut HurtState<Self::Source>,
        container: &mut DamageContainer,
        damage: f32,
    ) -> Result<(), Self::Error>;
    fn resolve_mob(&mut self, s: &mut HurtState<Self::Source>) -> Result<(), Self::Error>;
    fn resolve_player(&mut self, s: &mut HurtState<Self::Source>) -> Result<(), Self::Error>;
    fn blocking_component(&mut self, item: Self::UseItem) -> Option<Self::Blocking>;
    fn on_blocked(
        &mut self,
        s: &mut HurtState<Self::Source>,
        block: Self::Blocking,
    ) -> Result<(), Self::Error>;
    fn broadcast_damage(&mut self, s: &mut HurtState<Self::Source>) -> Result<(), Self::Error>;
    fn mark_hurt(&mut self, s: &mut HurtState<Self::Source>) -> Result<(), Self::Error>;
    fn knockback(
        &mut self,
        s: &mut HurtState<Self::Source>,
        damage: f32,
        blocked: bool,
    ) -> Result<(), Self::Error>;
    fn death_protection(&mut self, s: &mut HurtState<Self::Source>) -> Result<bool, Self::Error>;
    fn death_sound(&mut self, s: &mut HurtState<Self::Source>) -> Result<Self::Sound, Self::Error>;
    fn make_sound(
        &mut self,
        s: &mut HurtState<Self::Source>,
        sound: Self::Sound,
    ) -> Result<(), Self::Error>;
    fn secondary_sound(&mut self, s: &mut HurtState<Self::Source>) -> Result<(), Self::Error>;
    fn die(&mut self, s: &mut HurtState<Self::Source>) -> Result<(), Self::Error>;
    fn hurt_sound(&mut self, s: &mut HurtState<Self::Source>) -> Result<(), Self::Error>;
    fn game_time(&mut self, s: &mut HurtState<Self::Source>) -> Result<i64, Self::Error>;
    fn effects_on_hurt(
        &mut self,
        s: &mut HurtState<Self::Source>,
        damage: f32,
    ) -> Result<(), Self::Error>;
    fn player_hurt_criterion(
        &mut self,
        s: &mut HurtState<Self::Source>,
        original: f32,
        damage: f32,
        blocked: bool,
    ) -> Result<(), Self::Error>;
    fn award_blocked(
        &mut self,
        s: &mut HurtState<Self::Source>,
        amount: i32,
    ) -> Result<(), Self::Error>;
    /// Looks up the attacker, then dispatches its criterion if a server player.
    fn attacker_criterion(
        &mut self,
        s: &mut HurtState<Self::Source>,
        original: f32,
        damage: f32,
        blocked: bool,
    ) -> Result<(), Self::Error>;
    /// `LivingDamageEvent.Post`, the last thing `hurtServer` does for a hit that passed the
    /// incoming-damage check and the cooldown: after `die`, the hurt sounds and the criteria.
    /// `container` carries the final values; its health damage is 0 when none was taken. The
    /// default does nothing.
    fn damage_post(
        &mut self,
        _s: &mut HurtState<Self::Source>,
        _container: &DamageContainer,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
}
/// What `LivingDamageEvent.Pre` changed, back in the cooldown: `lastHurt` takes the damage
/// Pre left (vanilla's `lastHurt` plus what Pre added) and the cooldown takes what Pre set,
/// which was `cooldown`. A hit Pre left alone writes nothing more, so a
/// write `actuallyHurt` made itself stands as in vanilla.
fn after_pre<S>(s: &mut HurtState<S>, container: &DamageContainer, cooldown: i32) {
    let change = container.pre_change();
    if change != 0.0 {
        s.last_hurt += change;
    }
    let ticks = container.post_attack_invulnerability_ticks();
    if ticks != cooldown {
        s.cooldown = ticks;
    }
}
/// A hit stopped where `hurtServer` calls `hurtHelmet`: what its guards, the incoming damage
/// and the block left. It owns no borrow, so a caller can wear the helmet on a world
/// `hurt_until_helmet` could not reach, then resume with `hurt_after_helmet`, which runs
/// none of that again.
#[derive(Clone, Debug)]
pub struct PendingHurt<U> {
    pub(crate) container: DamageContainer,
    damage: f32,
    original: f32,
    item: U,
    blocked_amount: f32,
    helmet: bool,
}
impl<U> PendingHurt<U> {
    /// What `hurtHelmet` is given, if the source damages a helmet and one is worn.
    pub(crate) fn helmet_damage(&self) -> Option<f32> {
        self.helmet.then_some(self.damage)
    }
}
#[allow(dead_code)] // copied dispatch entry; no caller yet (see module doc)
pub(crate) fn hurt_server<W: HurtWorld>(
    s: &mut HurtState<W::Source>,
    w: &mut W,
    damage: f32,
) -> Result<bool, W::Error> {
    let hit = hurt_until_helmet(s, w, damage)?;
    hurt_from_helmet(s, w, hit)
}
/// The rest of a hit `hurt_until_helmet` left, with `w` wearing the helmet; false for one it
/// refused.
pub(crate) fn hurt_from_helmet<W: HurtWorld>(
    s: &mut HurtState<W::Source>,
    w: &mut W,
    hit: Option<PendingHurt<W::UseItem>>,
) -> Result<bool, W::Error> {
    let Some(hit) = hit else {
        return Ok(false);
    };
    if let Some(damage) = hit.helmet_damage() {
        w.hurt_helmet(s, damage)?;
    }
    hurt_after_helmet(s, w, hit)
}
/// `hurtServer` up to `hurtHelmet`; none for a hit refused on the way.
pub(crate) fn hurt_until_helmet<W: HurtWorld>(
    s: &mut HurtState<W::Source>,
    w: &mut W,
    mut damage: f32,
) -> Result<Option<PendingHurt<W::UseItem>>, W::Error> {
    if w.invulnerable(s)? || w.dead_or_dying(s)? {
        return Ok(None);
    }
    if w.tag(s, HurtTag::Fire)? && w.fire_resistance(s)? {
        return Ok(None);
    }
    let mut container = DamageContainer::new(damage);
    if w.hurt_start(s, &mut container)? {
        return Ok(None);
    }
    damage = container.new_damage();
    if w.sleeping(s)? {
        w.stop_sleeping(s)?;
    }
    s.no_action_time = 0;
    // NaN is not a hit (`bedrock_hurt_frame` refuses it outright);
    // left standing it reached the non-finite clamp in
    // `select_equipment_hurt` and dealt `f32::MAX`. +inf stays:
    // that clamp is Horizon's, for a hit past f32 range.
    if !(damage >= 0.0) {
        damage = 0.0;
    }
    let original = damage;
    let item = w.use_item(s)?;
    let mut blocked_amount = w.apply_blocking(s, damage)?;
    // Blocking can only stop part of a hit, never add to it: a
    // negative return amplified the hit past `original` (and -inf
    // made it +inf, which `select_equipment_hurt` then clamped to
    // `f32::MAX`), while `blocked_amount > 0.0` below still read
    // as not blocked. Nor can it stop more than the whole hit:
    // NaN/+inf/over-block left the raw amount in the container
    // and the blocked stat, and NaN read as not blocked in
    // `finish_equipment_hurt`, so cap it at `original` (`min`
    // maps a NaN return to `original`: fully blocked).
    if blocked_amount < 0.0 {
        blocked_amount = 0.0;
    }
    blocked_amount = blocked_amount.min(original);
    damage -= blocked_amount;
    container.record_block(blocked_amount);
    if w.tag(s, HurtTag::Freezing)? && w.freeze_hurts_extra(s)? {
        damage *= 5.0;
    }
    // An infinite hit fully blocked above leaves NaN damage
    // (inf - inf): fully blocked, not the `f32::MAX` the
    // non-finite clamp in `select_equipment_hurt` would make of
    // it, and the helmet is not worn by a NaN amount either.
    if !(damage >= 0.0) {
        damage = 0.0;
    }
    let helmet = w.tag(s, HurtTag::DamagesHelmet)? && !w.helmet_empty(s)?;
    Ok(Some(PendingHurt {
        container,
        damage,
        original,
        item,
        blocked_amount,
        helmet,
    }))
}
/// `hurtServer` from just after `hurtHelmet`, on the live state.
pub(crate) fn hurt_after_helmet<W: HurtWorld>(
    s: &mut HurtState<W::Source>,
    w: &mut W,
    hit: PendingHurt<W::UseItem>,
) -> Result<bool, W::Error> {
    let Some(mut selected) = select_equipment_hurt(s, w, hit)? else {
        return Ok(false);
    };
    w.actually_hurt(s, &mut selected.hit.container, selected.damage)?;
    finish_equipment_hurt(s, w, selected)
}
/// A cooldown decision retained while the owner wears ordinary equipment.
#[derive(Debug)]
pub struct SelectedHurt<U> {
    pub hit: PendingHurt<U>,
    pub damage: f32,
    fresh: bool,
    cooldown: i32,
}
pub(crate) fn select_equipment_hurt<W: HurtWorld>(
    s: &mut HurtState<W::Source>,
    w: &mut W,
    mut hit: PendingHurt<W::UseItem>,
) -> Result<Option<SelectedHurt<W::UseItem>>, W::Error> {
    if hit.helmet {
        hit.damage *= 0.75;
    }
    // Only +inf reaches here non-finite: `hurt_until_helmet`
    // zeroed NaN and negative damage before the helmet.
    if !hit.damage.is_finite() {
        hit.damage = f32::MAX;
    }
    let fresh = !(s.cooldown as f32 > 10.0 && !w.tag(s, HurtTag::BypassesCooldown)?);
    hit.container.record_should_cause_side_effects(fresh);
    let (damage, cooldown) = if fresh {
        let cooldown = hit.container.post_attack_invulnerability_ticks();
        s.last_hurt = hit.damage;
        s.cooldown = cooldown;
        (hit.damage, cooldown)
    } else {
        if hit.damage <= s.last_hurt {
            return Ok(None);
        }
        let dealt = hit.container.reduce(
            Reduction::Invulnerability,
            hit.damage,
            s.last_hurt,
            hit.damage - s.last_hurt,
            true,
        );
        let cooldown = s.cooldown;
        hit.container
            .set_post_attack_invulnerability_ticks(cooldown);
        (dealt, cooldown)
    };
    Ok(Some(SelectedHurt {
        hit,
        damage,
        fresh,
        cooldown,
    }))
}
pub(crate) fn finish_equipment_hurt<W: HurtWorld>(
    s: &mut HurtState<W::Source>,
    w: &mut W,
    selected: SelectedHurt<W::UseItem>,
) -> Result<bool, W::Error> {
    let SelectedHurt {
        hit,
        fresh,
        cooldown,
        ..
    } = selected;
    let PendingHurt {
        container,
        damage,
        original,
        item,
        blocked_amount,
        ..
    } = hit;
    let blocked = blocked_amount > 0.0;
    // `damage` is the full post-block hit, as in Horizon's
    // `hurtServer`: only `actually_hurt` was given the cooldown
    // excess (`selected.damage`); the mark/knockback gates, the
    // accepted verdict, `effects_on_hurt` and both hurt criteria
    // below all run on the full hit, excess window or not.
    if !fresh {
        s.last_hurt = damage;
    }
    after_pre(s, &container, cooldown);
    if fresh {
        s.hurt_duration = 10;
        s.hurt_time = s.hurt_duration;
    }
    w.resolve_mob(s)?;
    w.resolve_player(s)?;
    if fresh {
        let component = w.blocking_component(item);
        if let Some(component) = component.filter(|_| blocked) {
            w.on_blocked(s, component)?;
        } else {
            w.broadcast_damage(s)?;
        }
        if !w.tag(s, HurtTag::NoImpact)? && (!blocked || damage > 0.0) {
            w.mark_hurt(s)?;
        }
        let fully_blocked = blocked && damage <= 0.0;
        if !w.tag(s, HurtTag::NoKnockback)? && !fully_blocked {
            w.knockback(s, damage, blocked)?;
        }
    }
    if w.dead_or_dying(s)? {
        if !w.death_protection(s)? {
            if fresh {
                let sound = w.death_sound(s)?;
                w.make_sound(s, sound)?;
                w.secondary_sound(s)?;
            }
            w.die(s)?;
        }
    } else if fresh {
        w.hurt_sound(s)?;
        w.secondary_sound(s)?;
    }
    let accepted = !blocked || damage > 0.0;
    if accepted {
        s.last_source = Some(w.source());
        s.last_stamp = w.game_time(s)?;
        w.effects_on_hurt(s, damage)?;
    }
    if w.is_server_player() {
        w.player_hurt_criterion(s, original, damage, blocked)?;
        if blocked_amount > 0.0 && blocked_amount < STAT_LIMIT {
            w.award_blocked(s, stat_amount(blocked_amount))?;
        }
    }
    w.attacker_criterion(s, original, damage, blocked)?;
    w.damage_post(s, &container)?;
    Ok(accepted)
}

/// Bedrock i-frame window: a fresh hit opens 10 ticks in which only the
/// excess of a strictly bigger hit lands. That is Horizon's cooldown
/// (`invulnerableTime` 20, fresh once it falls to 10) shifted by 10, so
/// the stored Bedrock ticks are `cooldown - 10` while the window is open.
/// An excess hit does not refresh the window, as in vanilla; the caller
/// decrements `cooldown_ticks` once per tick and clears `last_hurt` when
/// it reaches 0. Causes that bypass hurt frames entirely (void, starve)
/// are gated by the caller and never reach here, so no window opens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BedrockHurtFrame {
    /// Raw amount to feed into armor reduction; 0 = absorbed by i-frames.
    pub dealt: f32,
    pub cooldown_ticks: i32,
    pub last_hurt: f32,
    pub fresh: bool,
}

/// Inert services for the cooldown slice: every guard passes, nothing
/// blocks, no helmet. The real post-hit services stay with the caller.
struct BedrockFrameWorld;
impl HurtWorld for BedrockFrameWorld {
    type Error = ();
    type Source = ();
    type UseItem = ();
    type Blocking = ();
    type Sound = ();
    fn source(&self) -> Self::Source {}
    fn is_server_player(&self) -> bool {
        true
    }
    fn invulnerable(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
        Ok(false)
    }
    fn dead_or_dying(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
        Ok(false)
    }
    fn tag(&mut self, _s: &mut HurtState<()>, _tag: HurtTag) -> Result<bool, ()> {
        Ok(false)
    }
    fn fire_resistance(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
        Ok(false)
    }
    fn sleeping(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
        Ok(false)
    }
    fn stop_sleeping(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
        Ok(())
    }
    fn use_item(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
        Ok(())
    }
    fn apply_blocking(&mut self, _s: &mut HurtState<()>, _damage: f32) -> Result<f32, ()> {
        Ok(0.0)
    }
    fn freeze_hurts_extra(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
        Ok(false)
    }
    fn helmet_empty(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
        Ok(true)
    }
    fn hurt_helmet(&mut self, _s: &mut HurtState<()>, _damage: f32) -> Result<(), ()> {
        Ok(())
    }
    fn actually_hurt(
        &mut self,
        _s: &mut HurtState<()>,
        _container: &mut DamageContainer,
        _damage: f32,
    ) -> Result<(), ()> {
        Ok(())
    }
    fn resolve_mob(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
        Ok(())
    }
    fn resolve_player(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
        Ok(())
    }
    fn blocking_component(&mut self, _item: ()) -> Option<()> {
        None
    }
    fn on_blocked(&mut self, _s: &mut HurtState<()>, _block: ()) -> Result<(), ()> {
        Ok(())
    }
    fn broadcast_damage(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
        Ok(())
    }
    fn mark_hurt(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
        Ok(())
    }
    fn knockback(&mut self, _s: &mut HurtState<()>, _damage: f32, _blocked: bool) -> Result<(), ()> {
        Ok(())
    }
    fn death_protection(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
        Ok(false)
    }
    fn death_sound(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
        Ok(())
    }
    fn make_sound(&mut self, _s: &mut HurtState<()>, _sound: ()) -> Result<(), ()> {
        Ok(())
    }
    fn secondary_sound(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
        Ok(())
    }
    fn die(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
        Ok(())
    }
    fn hurt_sound(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
        Ok(())
    }
    fn game_time(&mut self, _s: &mut HurtState<()>) -> Result<i64, ()> {
        Ok(0)
    }
    fn effects_on_hurt(&mut self, _s: &mut HurtState<()>, _damage: f32) -> Result<(), ()> {
        Ok(())
    }
    fn player_hurt_criterion(
        &mut self,
        _s: &mut HurtState<()>,
        _original: f32,
        _damage: f32,
        _blocked: bool,
    ) -> Result<(), ()> {
        Ok(())
    }
    fn award_blocked(&mut self, _s: &mut HurtState<()>, _amount: i32) -> Result<(), ()> {
        Ok(())
    }
    fn attacker_criterion(
        &mut self,
        _s: &mut HurtState<()>,
        _original: f32,
        _damage: f32,
        _blocked: bool,
    ) -> Result<(), ()> {
        Ok(())
    }
}

pub fn bedrock_hurt_frame(cooldown_ticks: i32, last_hurt: f32, amount: f32) -> BedrockHurtFrame {
    // Corrupt stored amount (NaN/inf/negative from a restore or direct
    // write) counts as no recorded hit, as the old local filter had it.
    let last_hurt = if last_hurt.is_finite() && last_hurt >= 0.0 {
        last_hurt
    } else {
        0.0
    };
    // Same for the stored cooldown: the window this opens is 10 ticks
    // and the caller only ever writes that back and decrements it, so
    // a longer (or negative) stored value is corrupt; left alone it
    // kept absorbing/excessing for far past the window (an i32::MAX
    // restore effectively never expired), and the absorbed write-back
    // preserved it. Clamp to the window the caller actually runs.
    // A window with no recorded hit is no window: the caller only
    // writes a positive `last_hurt` back with the ticks it opens, so
    // ticks left beside a zero (or sanitized-away corrupt) record are
    // a partial restore. Left standing, the first real hit landed as
    // a non-fresh excess and never opened its own 10-tick window.
    let cooldown_ticks = if last_hurt == 0.0 {
        0
    } else {
        cooldown_ticks.clamp(0, 10)
    };
    let unchanged = BedrockHurtFrame {
        dealt: 0.0,
        cooldown_ticks,
        last_hurt,
        fresh: false,
    };
    // NaN and non-positive hits deal nothing. +inf is a real hit: the
    // production caller casts an f64 amount to f32, so a finite hit past
    // f32::MAX arrives here as inf, and the copied select_equipment_hurt
    // clamps a non-finite hit to f32::MAX exactly as Horizon does.
    // Refusing it here ate the whole hit instead.
    if amount.is_nan() || amount <= 0.0 {
        return unchanged;
    }
    let mut state = HurtState {
        no_action_time: 0,
        cooldown: if cooldown_ticks > 0 {
            cooldown_ticks.saturating_add(10)
        } else {
            0
        },
        last_hurt,
        hurt_duration: 0,
        hurt_time: 0,
        last_source: None,
        last_stamp: 0,
    };
    let mut world = BedrockFrameWorld;
    let Ok(Some(hit)) = hurt_until_helmet(&mut state, &mut world, amount) else {
        return unchanged;
    };
    let Ok(selected) = select_equipment_hurt(&mut state, &mut world, hit) else {
        return unchanged;
    };
    match selected {
        // Weaker-or-equal hit inside the window: absorbed, state stands.
        None => unchanged,
        Some(selected) => BedrockHurtFrame {
            dealt: selected.damage,
            cooldown_ticks: (state.cooldown - 10).max(0),
            // Fresh writes last_hurt in select; an excess hit writes the
            // full hit amount in finish_equipment_hurt, which the caller
            // replaces with its own services, so write it here.
            // The clamped hit amount, not the raw input: an inf excess
            // hit stored inf as last_hurt, which the next call then read
            // back as a corrupt/no-hit record and let a weaker hit
            // through the still-open window.
            last_hurt: if selected.fresh {
                state.last_hurt
            } else {
                selected.hit.damage
            },
            fresh: selected.fresh,
        },
    }
}

#[cfg(test)]
mod bedrock_frame_tests {
    use super::bedrock_hurt_frame;

    #[test]
    fn fresh_hit_opens_ten_tick_window() {
        let frame = bedrock_hurt_frame(0, 0.0, 5.0);
        assert_eq!(frame.dealt, 5.0);
        assert_eq!(frame.cooldown_ticks, 10);
        assert_eq!(frame.last_hurt, 5.0);
        assert!(frame.fresh);
    }

    #[test]
    fn weaker_hit_absorbed_and_excess_does_not_refresh() {
        let absorbed = bedrock_hurt_frame(7, 5.0, 3.0);
        assert_eq!(absorbed.dealt, 0.0);
        assert_eq!(absorbed.cooldown_ticks, 7);
        assert_eq!(absorbed.last_hurt, 5.0);
        let excess = bedrock_hurt_frame(7, 5.0, 8.0);
        assert_eq!(excess.dealt, 3.0);
        assert_eq!(excess.cooldown_ticks, 7);
        assert_eq!(excess.last_hurt, 8.0);
        assert!(!excess.fresh);
    }

    #[test]
    fn expired_window_is_fresh_and_corrupt_last_hurt_is_no_hit() {
        let frame = bedrock_hurt_frame(0, 5.0, 2.0);
        assert_eq!(frame.dealt, 2.0);
        assert!(frame.fresh);
        for corrupt in [f32::NAN, f32::INFINITY, -1.0] {
            let frame = bedrock_hurt_frame(5, corrupt, 3.0);
            assert_eq!(frame.dealt, 3.0);
            assert_eq!(frame.last_hurt, 3.0);
            // No recorded hit means no open window: this hit is fresh
            // and opens its own window instead of landing as excess
            // inside the leftover ticks.
            assert!(frame.fresh);
            assert_eq!(frame.cooldown_ticks, 10);
        }
        // Same for ticks stored beside a zero record, and a refused
        // hit writes the cleaned-up pair back, not the stale window.
        let frame = bedrock_hurt_frame(10, 0.0, 3.0);
        assert_eq!(frame.dealt, 3.0);
        assert!(frame.fresh);
        assert_eq!(frame.cooldown_ticks, 10);
        let refused = bedrock_hurt_frame(10, 0.0, 0.0);
        assert_eq!(refused.dealt, 0.0);
        assert_eq!(refused.cooldown_ticks, 0);
        assert_eq!(refused.last_hurt, 0.0);
        assert_eq!(bedrock_hurt_frame(5, 5.0, f32::NAN).dealt, 0.0);
    }

    #[test]
    fn window_boundaries_and_equal_hit() {
        // Last tick of the window still absorbs; equal is not bigger.
        for ticks in [1, 10] {
            let absorbed = bedrock_hurt_frame(ticks, 5.0, 5.0);
            assert_eq!(absorbed.dealt, 0.0);
            assert_eq!(absorbed.cooldown_ticks, ticks);
            assert_eq!(absorbed.last_hurt, 5.0);
            assert!(!absorbed.fresh);
            let excess = bedrock_hurt_frame(ticks, 5.0, 6.0);
            assert_eq!(excess.dealt, 1.0);
            assert_eq!(excess.cooldown_ticks, ticks);
            assert_eq!(excess.last_hurt, 6.0);
        }
        // Non-positive hits neither open nor refresh nor clear state.
        for amount in [0.0, -3.0, f32::NEG_INFINITY] {
            let frame = bedrock_hurt_frame(4, 5.0, amount);
            assert_eq!(frame.dealt, 0.0);
            assert_eq!(frame.cooldown_ticks, 4);
            assert_eq!(frame.last_hurt, 5.0);
            assert!(!frame.fresh);
        }
    }

    #[test]
    fn corrupt_cooldown_clamps_to_the_ten_tick_window() {
        for ticks in [11, 100, i32::MAX] {
            let absorbed = bedrock_hurt_frame(ticks, 5.0, 3.0);
            assert_eq!(absorbed.dealt, 0.0);
            assert_eq!(absorbed.cooldown_ticks, 10);
            let excess = bedrock_hurt_frame(ticks, 5.0, 8.0);
            assert_eq!(excess.dealt, 3.0);
            assert_eq!(excess.cooldown_ticks, 10);
            assert_eq!(excess.last_hurt, 8.0);
        }
        // Negative stored ticks are an expired window: fresh hit.
        let frame = bedrock_hurt_frame(-7, 5.0, 2.0);
        assert_eq!(frame.dealt, 2.0);
        assert_eq!(frame.cooldown_ticks, 10);
        assert!(frame.fresh);
    }

    #[test]
    fn caller_writeback_chain_expires_after_ten_ticks() {
        // Mirror the production caller: write cooldown/last_hurt back,
        // decrement once per tick, clear last_hurt at 0.
        let mut frame = bedrock_hurt_frame(0, 0.0, 5.0);
        assert!(frame.fresh);
        for _ in 0..10 {
            assert_eq!(
                bedrock_hurt_frame(frame.cooldown_ticks, frame.last_hurt, 5.0).dealt,
                0.0
            );
            frame.cooldown_ticks -= 1;
            if frame.cooldown_ticks == 0 {
                frame.last_hurt = 0.0;
            }
        }
        let next = bedrock_hurt_frame(frame.cooldown_ticks, frame.last_hurt, 5.0);
        assert_eq!(next.dealt, 5.0);
        assert!(next.fresh);
    }

    #[test]
    fn infinite_hit_clamps_to_max_instead_of_being_eaten() {
        // The production caller casts f64 to f32, so a finite hit past
        // f32::MAX arrives as inf; Horizon clamps it, not refuses it.
        let fresh = bedrock_hurt_frame(0, 0.0, f32::INFINITY);
        assert_eq!(fresh.dealt, f32::MAX);
        assert_eq!(fresh.last_hurt, f32::MAX);
        assert_eq!(fresh.cooldown_ticks, 10);
        assert!(fresh.fresh);
        let excess = bedrock_hurt_frame(7, 5.0, f32::INFINITY);
        assert_eq!(excess.dealt, f32::MAX - 5.0);
        assert_eq!(excess.last_hurt, f32::MAX);
        assert_eq!(excess.cooldown_ticks, 7);
        assert!(!excess.fresh);
        // The stored record must keep absorbing weaker hits in-window.
        let weaker = bedrock_hurt_frame(
            excess.cooldown_ticks,
            excess.last_hurt,
            100.0,
        );
        assert_eq!(weaker.dealt, 0.0);
        assert_eq!(weaker.last_hurt, f32::MAX);
    }
}

#[cfg(test)]
mod finish_hurt_tests {
    use super::*;

    /// Inert world that records the amount each post-hit service is given.
    #[derive(Default)]
    struct RecordingWorld {
        seen: Vec<f32>,
        awarded: Vec<i32>,
        blocked_amount: f32,
        helmet: bool,
    }
    impl HurtWorld for RecordingWorld {
        type Error = ();
        type Source = ();
        type UseItem = ();
        type Blocking = ();
        type Sound = ();
        fn source(&self) -> Self::Source {}
        fn is_server_player(&self) -> bool {
            true
        }
        fn invulnerable(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
            Ok(false)
        }
        fn dead_or_dying(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
            Ok(false)
        }
        fn tag(&mut self, _s: &mut HurtState<()>, tag: HurtTag) -> Result<bool, ()> {
            Ok(self.helmet && matches!(tag, HurtTag::DamagesHelmet))
        }
        fn fire_resistance(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
            Ok(false)
        }
        fn sleeping(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
            Ok(false)
        }
        fn stop_sleeping(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            Ok(())
        }
        fn use_item(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            Ok(())
        }
        fn apply_blocking(&mut self, _s: &mut HurtState<()>, _damage: f32) -> Result<f32, ()> {
            Ok(self.blocked_amount)
        }
        fn freeze_hurts_extra(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
            Ok(false)
        }
        fn helmet_empty(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
            Ok(!self.helmet)
        }
        fn hurt_helmet(&mut self, _s: &mut HurtState<()>, _damage: f32) -> Result<(), ()> {
            Ok(())
        }
        fn actually_hurt(
            &mut self,
            _s: &mut HurtState<()>,
            _container: &mut DamageContainer,
            _damage: f32,
        ) -> Result<(), ()> {
            Ok(())
        }
        fn resolve_mob(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            Ok(())
        }
        fn resolve_player(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            Ok(())
        }
        fn blocking_component(&mut self, _item: ()) -> Option<()> {
            None
        }
        fn on_blocked(&mut self, _s: &mut HurtState<()>, _block: ()) -> Result<(), ()> {
            Ok(())
        }
        fn broadcast_damage(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            Ok(())
        }
        fn mark_hurt(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            Ok(())
        }
        fn knockback(
            &mut self,
            _s: &mut HurtState<()>,
            _damage: f32,
            _blocked: bool,
        ) -> Result<(), ()> {
            Ok(())
        }
        fn death_protection(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
            Ok(false)
        }
        fn death_sound(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            Ok(())
        }
        fn make_sound(&mut self, _s: &mut HurtState<()>, _sound: ()) -> Result<(), ()> {
            Ok(())
        }
        fn secondary_sound(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            Ok(())
        }
        fn die(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            Ok(())
        }
        fn hurt_sound(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            Ok(())
        }
        fn game_time(&mut self, _s: &mut HurtState<()>) -> Result<i64, ()> {
            Ok(0)
        }
        fn effects_on_hurt(&mut self, _s: &mut HurtState<()>, damage: f32) -> Result<(), ()> {
            self.seen.push(damage);
            Ok(())
        }
        fn player_hurt_criterion(
            &mut self,
            _s: &mut HurtState<()>,
            _original: f32,
            damage: f32,
            _blocked: bool,
        ) -> Result<(), ()> {
            self.seen.push(damage);
            Ok(())
        }
        fn award_blocked(&mut self, _s: &mut HurtState<()>, amount: i32) -> Result<(), ()> {
            self.awarded.push(amount);
            Ok(())
        }
        fn attacker_criterion(
            &mut self,
            _s: &mut HurtState<()>,
            _original: f32,
            damage: f32,
            _blocked: bool,
        ) -> Result<(), ()> {
            self.seen.push(damage);
            Ok(())
        }
    }

    #[test]
    fn excess_hit_services_get_full_hit_not_excess() {
        // Inside the cooldown (15 > 10) a hit of 8 over a recorded 5
        // deals only the 3 excess to `actually_hurt`, but Horizon's
        // `hurtServer` never reassigns its damage variable to the
        // excess: the effects and both hurt criteria are told the
        // full 8, and the cooldown record keeps the full 8.
        let mut state = HurtState {
            no_action_time: 0,
            cooldown: 15,
            last_hurt: 5.0,
            hurt_duration: 0,
            hurt_time: 0,
            last_source: None,
            last_stamp: 0,
        };
        let mut world = RecordingWorld::default();
        let hit = hurt_until_helmet(&mut state, &mut world, 8.0)
            .unwrap()
            .unwrap();
        let selected = select_equipment_hurt(&mut state, &mut world, hit)
            .unwrap()
            .unwrap();
        assert_eq!(selected.damage, 3.0);
        assert!(finish_equipment_hurt(&mut state, &mut world, selected).unwrap());
        assert_eq!(world.seen, vec![8.0, 8.0, 8.0]);
        assert_eq!(state.last_hurt, 8.0);
    }

    #[test]
    fn nan_and_overblocked_hits_deal_zero_not_max() {
        // A NaN hit, or blocking that returns NaN/inf/more than the
        // hit, used to reach `select_equipment_hurt` as NaN/-inf/
        // negative and its non-finite clamp turned that into
        // `f32::MAX` damage (with NaN helmet wear on the way). Only
        // a genuine +inf hit clamps to MAX, as `bedrock_hurt_frame`
        // already has it.
        for (damage, blocked_amount) in [
            (f32::NAN, 0.0),
            (5.0, f32::NAN),
            (5.0, f32::INFINITY),
            (5.0, 8.0),
        ] {
            let mut state = HurtState {
                no_action_time: 0,
                cooldown: 0,
                last_hurt: 0.0,
                hurt_duration: 0,
                hurt_time: 0,
                last_source: None,
                last_stamp: 0,
            };
            let mut world = RecordingWorld {
                blocked_amount,
                helmet: true,
                ..Default::default()
            };
            let hit = hurt_until_helmet(&mut state, &mut world, damage)
                .unwrap()
                .unwrap();
            assert_eq!(hit.helmet_damage(), Some(0.0));
            let selected = select_equipment_hurt(&mut state, &mut world, hit)
                .unwrap()
                .unwrap();
            assert_eq!(selected.damage, 0.0);
            assert_eq!(state.last_hurt, 0.0);
        }
    }

    #[test]
    fn negative_blocking_never_amplifies_the_hit() {
        // Blocking that returns a negative amount used to be
        // subtracted, so a 5 hit landed as 8 (past its original,
        // yet not counted as blocked), and -inf blocking made it
        // +inf, which the non-finite clamp turned into `f32::MAX`.
        // It now blocks nothing: the hit lands exactly as it came.
        for blocked_amount in [-3.0, f32::NEG_INFINITY] {
            let mut state = HurtState {
                no_action_time: 0,
                cooldown: 0,
                last_hurt: 0.0,
                hurt_duration: 0,
                hurt_time: 0,
                last_source: None,
                last_stamp: 0,
            };
            let mut world = RecordingWorld {
                blocked_amount,
                helmet: true,
                ..Default::default()
            };
            let hit = hurt_until_helmet(&mut state, &mut world, 5.0)
                .unwrap()
                .unwrap();
            assert_eq!(hit.helmet_damage(), Some(5.0));
            assert_eq!(hit.container.blocked(), 0.0);
            let selected = select_equipment_hurt(&mut state, &mut world, hit)
                .unwrap()
                .unwrap();
            // Helmet wear takes its 0.75 in select, as for any hit.
            assert_eq!(selected.damage, 3.75);
            assert_eq!(state.last_hurt, 3.75);
            assert!(finish_equipment_hurt(&mut state, &mut world, selected).unwrap());
            assert_eq!(world.seen, vec![3.75, 3.75, 3.75]);
        }
    }

    #[test]
    fn overblocking_caps_at_the_hit_and_counts_fully_blocked() {
        // Blocking that returns NaN, inf or more than the hit already
        // zeroed the damage, but the raw amount still reached the
        // container and the blocked stat (8 blocked on a 5 hit awarded
        // 80, inf awarded nothing), and NaN read as not blocked at
        // all in `finish_equipment_hurt`, so the zeroed hit was
        // accepted. Blocking can stop at most the whole hit: all
        // three are a fully blocked 5.
        for blocked_amount in [f32::NAN, f32::INFINITY, 8.0] {
            let mut state = HurtState {
                no_action_time: 0,
                cooldown: 0,
                last_hurt: 0.0,
                hurt_duration: 0,
                hurt_time: 0,
                last_source: None,
                last_stamp: 0,
            };
            let mut world = RecordingWorld {
                blocked_amount,
                ..Default::default()
            };
            let hit = hurt_until_helmet(&mut state, &mut world, 5.0)
                .unwrap()
                .unwrap();
            assert_eq!(hit.container.blocked(), 5.0);
            let selected = select_equipment_hurt(&mut state, &mut world, hit)
                .unwrap()
                .unwrap();
            assert_eq!(selected.damage, 0.0);
            assert!(!finish_equipment_hurt(&mut state, &mut world, selected).unwrap());
            assert_eq!(state.last_source, None);
            assert_eq!(world.awarded, vec![50]);
            // Both criteria see the zeroed hit; no effects run.
            assert_eq!(world.seen, vec![0.0, 0.0]);
        }
    }
}
