//! LivingEntity effect tick loop, including native iterator failure handling.
//!
//! The generic Horizon loop (`TickHooks`, `TickError`,
//! `ActiveEffects::tick`) is crate-private: no caller or
//! re-export exists outside this file in the live tree
//! (`src/`, `crates/`, `examples/`, `tests/`, `sdk/`,
//! `plugins/`, `tools/`). The sole public production surface
//! is the Bedrock adapter below (`tick_bedrock_effects` and
//! its outcome types), called by `Player::tick_effects_survival`
//! in `src/player.rs` (via `tick_survival`, driven from
//! `src/server.rs`), which executes the output effects and
//! the expiry/resync notifications this loop returns.
use horizon_core::random::RandomSource;
use {
    crate::{
        active_effects::{ActiveEffects, EffectHooks},
        status_effect::{BlendWorld, EffectInstance, TickWorld},
    },
    horizon_core::java_hash_map::{CursorError, JavaKey},
};

pub(crate) trait TickHooks<H: JavaKey + Clone>: EffectHooks<H> {
    type Rng: RandomSource;
    type Particle: Clone;
    /// Runtime ServerLevel class test, distinct from Level.isClientSide.
    fn is_server_level(&self, level: Self::Level) -> bool;
    fn is_concurrent_modification(&self, error: &Self::Error) -> bool;
    fn actor_tick_count(&self) -> i32;
    fn should_apply(
        &mut self,
        storage: &mut ActiveEffects<H>,
        effect: H,
        time: i32,
        amplifier: i32,
    ) -> Result<bool, Self::Error>;
    fn apply_tick(
        &mut self,
        storage: &mut ActiveEffects<H>,
        effect: H,
        level: Self::Level,
        amplifier: i32,
    ) -> Result<bool, Self::Error>;
    fn advance_ticks(
        &mut self,
        storage: &mut ActiveEffects<H>,
        effect: H,
    ) -> Result<i32, Self::Error>;
    fn duration_ticks(
        &mut self,
        storage: &mut ActiveEffects<H>,
        effect: H,
        blending_in: bool,
    ) -> Result<i32, Self::Error>;
    /// Synced-data reads are direct and retain the selected particle list.
    fn particles(&self) -> Vec<Self::Particle>;
    fn ambient(&self) -> bool;
    fn invisible(&mut self, storage: &mut ActiveEffects<H>) -> Result<bool, Self::Error>;
    /// Direct actor random field access, without calling getRandom.
    fn random_source(&mut self) -> &mut Self::Rng;
    fn random_x(&mut self, storage: &mut ActiveEffects<H>, scale: f64) -> Result<f64, Self::Error>;
    fn random_y(&mut self, storage: &mut ActiveEffects<H>) -> Result<f64, Self::Error>;
    fn random_z(&mut self, storage: &mut ActiveEffects<H>, scale: f64) -> Result<f64, Self::Error>;
    /// Native particle velocity is (1, 1, 1).
    fn add_particle(
        &mut self,
        storage: &mut ActiveEffects<H>,
        level: Self::Level,
        particle: Self::Particle,
        position: [f64; 3],
    ) -> Result<(), Self::Error>;
}

#[derive(Debug)]
pub(crate) enum TickError<E> {
    Iterator(CursorError),
    Callback(E),
}
struct InstanceTick<'a, H, W> {
    storage: &'a mut ActiveEffects<H>,
    world: &'a mut W,
}
impl<H: JavaKey + Clone, W: TickHooks<H>> TickWorld<H> for InstanceTick<'_, H, W> {
    type Error = W::Error;
    type Level = W::Level;
    fn actor_tick_count(&self) -> i32 {
        self.world.actor_tick_count()
    }
    fn should_apply(
        &mut self,
        effect: H,
        time: i32,
        amplifier: i32,
        _: &EffectInstance<H>,
    ) -> Result<bool, Self::Error> {
        self.world
            .should_apply(self.storage, effect, time, amplifier)
    }
    fn apply_tick(
        &mut self,
        effect: H,
        level: Self::Level,
        amplifier: i32,
        _: &EffectInstance<H>,
    ) -> Result<bool, Self::Error> {
        self.world
            .apply_tick(self.storage, effect, level, amplifier)
    }
    fn downgraded(&mut self, instance: &EffectInstance<H>) -> Result<(), Self::Error> {
        self.world
            .on_updated(self.storage, instance.clone(), true, None)
    }
}
impl<H: JavaKey + Clone, W: TickHooks<H>> BlendWorld<H> for InstanceTick<'_, H, W> {
    type Error = W::Error;
    fn advance_ticks(&mut self, effect: H, _: &EffectInstance<H>) -> Result<i32, Self::Error> {
        self.world.advance_ticks(self.storage, effect)
    }
    fn duration_ticks(
        &mut self,
        effect: H,
        blending_in: bool,
        _: &EffectInstance<H>,
    ) -> Result<i32, Self::Error> {
        self.world.duration_ticks(self.storage, effect, blending_in)
    }
}

impl<H: JavaKey + Clone> ActiveEffects<H> {
    pub(crate) fn tick<W: TickHooks<H>>(
        &mut self,
        world: &mut W,
    ) -> Result<(), TickError<W::Error>> {
        let level = world.level(self).map_err(TickError::Callback)?;
        if world.is_server_level(level) {
            // The catch begins after the level query and iterator creation.
            match self.tick_server(world, level) {
                Err(TickError::Iterator(CursorError::ConcurrentModification)) => Ok(()),
                Err(TickError::Callback(error)) if world.is_concurrent_modification(&error) => {
                    Ok(())
                }
                result => result,
            }
        } else {
            self.tick_client(world)
        }
    }
    fn tick_server<W: TickHooks<H>>(
        &mut self,
        world: &mut W,
        level: W::Level,
    ) -> Result<(), TickError<W::Error>> {
        let mut cursor = self.entries.cursor();
        while cursor.has_next() {
            let (key, _) = self
                .entries
                .next_entry(&mut cursor)
                .map_err(TickError::Iterator)?
                .unwrap();
            let instance = self.get(key).unwrap();
            let active = instance
                .tick_server(
                    &mut InstanceTick {
                        storage: self,
                        world,
                    },
                    level,
                )
                .map_err(TickError::Callback)?;
            if !active {
                self.entries
                    .remove_current(&mut cursor)
                    .map_err(TickError::Iterator)?;
                world
                    .on_removed(self, vec![instance])
                    .map_err(TickError::Callback)?;
            } else if instance.read().details.duration % 600 == 0 {
                world
                    .on_updated(self, instance, false, None)
                    .map_err(TickError::Callback)?;
            }
        }
        Ok(())
    }
    fn tick_client<W: TickHooks<H>>(&mut self, world: &mut W) -> Result<(), TickError<W::Error>> {
        let mut cursor = self.entries.cursor();
        while cursor.has_next() {
            let (_, instance) = self
                .entries
                .next_entry(&mut cursor)
                .map_err(TickError::Iterator)?
                .unwrap();
            let instance = instance.clone();
            instance
                .tick_client(&mut InstanceTick {
                    storage: self,
                    world,
                })
                .map_err(TickError::Callback)?;
        }
        let particles = world.particles();
        if particles.is_empty() {
            return Ok(());
        }
        let ambient = world.ambient();
        let invisible = world.invisible(self).map_err(TickError::Callback)?;
        let interval = (if invisible { 15 } else { 4 }) * (if ambient { 5 } else { 1 });
        if world.random_source().next_int_bound(interval).unwrap() != 0 {
            return Ok(());
        }
        let level = world.level(self).map_err(TickError::Callback)?;
        let index = world
            .random_source()
            .next_int_bound(particles.len() as i32)
            .unwrap() as usize;
        let particle = particles[index].clone();
        let x = world.random_x(self, 0.5).map_err(TickError::Callback)?;
        let y = world.random_y(self).map_err(TickError::Callback)?;
        let z = world.random_z(self, 0.5).map_err(TickError::Callback)?;
        world
            .add_particle(self, level, particle, [x, y, z])
            .map_err(TickError::Callback)
    }
}

// ---------------------------------------------------------------------------
// Bedrock harmonization (velors production adapter).
//
// Horizon's `LivingEntity.tickEffects` loop above is the sole owner of
// effect countdown, hidden-effect tick-down/downgrade, expiry removal and
// the 600-tick resync cadence for Bedrock players. The Bedrock side keeps
// only its storage shape (`name -> (amplifier, ticks)` plus a single
// hidden slot, as persisted/synced by the Bedrock server) and the output
// effects themselves (heal/damage/exhaustion/...), which arrive through
// the `apply` callback. The former duplicate loop in `src/player.rs`
// (`tick_effects_survival` countdown + cadence + expiry) is deleted; it
// now calls `tick_bedrock_effects` and executes outputs only.
//
// Harmonization notes (Java -> Bedrock):
// * Effect identity is the canonical Bedrock name: a `minecraft:`
//   prefix, letter case and the legacy aliases the packet layer
//   accepts (`regen`, `jump`, ...) resolve to the canonical bare
//   name before ticking, so a restored/aliased entry applies,
//   expires and resyncs under the same identity the caller and the
//   MobEffect packet use. Foreign namespaces are preserved as-is
//   and never match a vanilla cadence. Duplicate entries that
//   canonicalize to one effect merge through
//   `active_effects::bedrock_add_effect`, the single merge owner.
//   `String` is a `JavaKey`
//   (Java `String.hashCode`/`compareTo`), so iteration order is the Java
//   HashMap bucket order Horizon uses, not std HashMap random order.
// * Durations are Bedrock `i64` ticks; Horizon instances hold `i32`.
//   Values above `i32::MAX` are clamped into the instance and the exact
//   decrement is subtracted back out on write-back, so no duration is
//   truncated; cadence and the 600-tick resync likewise key off the
//   true `i64` duration, not the clamped instance value. `-1` is
//   infinite in both.
// * A restored active duration of `0` (or corrupt `< -1`) never applies:
//   with a hidden effect behind it, it is normalized to `1` with apply
//   suppressed so Horizon's tick-down + downgrade promotes the hidden
//   effect with its decayed duration (Bedrock restore behaviour);
//   without one it expires through the normal removal path.
// * An expired duplicate beside a valid duplicate still promotes a
//   hidden effect that outranks every valid duplicate (stronger, or
//   equal amplifier and longer), exactly as `bedrock_add_effect`
//   promotes before merging a grant: dropping the expired entry and
//   leaving the stronger hidden effect behind the weaker valid
//   duplicate applied the wrong amplifier and reported no expiry,
//   so the caller never sent the remove + promoted-add packets.
//   The promoted effect does not apply on the promotion tick (as
//   in the single expired-entry case above) and the expiry is
//   reported with the final active slot as `promoted`. The
//   survivor rule below applies per hidden duplicate here too:
//   one that outranks the valid duplicate need only outlive the
//   promotion tick, one that does not must outlive the valid
//   slot, and a hidden-only duplicate must outlive the tick
//   that drops it at `0` — a stronger 1-tick alias in any of
//   those seats expires without applying and must not discard
//   a weaker longer duplicate.
// * Hidden duplicates that canonicalize to one effect keep the
//   fallback that survives until promotion, not merely the
//   stronger alias: a stronger hidden duplicate that runs out
//   behind the active slot (or on an expired slot's promotion
//   tick) is dropped by the tick, so selecting it discarded the
//   weaker longer/infinite duplicate with it and both effects
//   were lost at expiry. This is the survivor rule
//   `bedrock_add_effect` already applies to grants, applied to
//   the duplicate selection that runs before that merge owner.
// * Hidden-only entries (restore/direct-write state Horizon cannot
//   represent) tick down and drop at `0`, as before.
// * `shouldApplyEffectTickThisTick` cadence: regeneration `50 >> amp`,
//   poison/fatal-poison `25 >> amp`, wither `40 >> amp` (amplifier shift
//   capped at 6, interval floored at 1), keyed off remaining duration
//   (actor tick count for infinite effects, per `tick_server`);
//   hunger/levitation/saturation apply every tick while their time
//   (duration, or actor tick count when infinite) is >= 1 — the
//   base `MobEffect.shouldApplyEffectTickThisTick` gate none of the
//   three overrides; all other effects are attribute/state effects
//   with no per-tick apply on Bedrock.
// * The 600-tick `on_updated` resync is reported in `resync`; Bedrock
//   clients count durations down themselves, so the caller turns it
//   into an attribute/vitals resync rather than a MobEffect packet.
// * Client-side particle ticking (`tick_client`) has no Bedrock server
//   counterpart; the hooks below report a server level and no particles.

use std::collections::HashMap;

use crate::status_effect::Details;
use horizon_core::random::LegacyRandom;

/// One effect that expired this tick. `promoted` is the hidden effect
/// that downgraded into the active slot, if it survived its own
/// tick-down; the caller sends MobEffect remove (+ add) packets for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BedrockEffectExpiry {
    pub name: String,
    pub promoted: Option<(i32, i64)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BedrockEffectTickOutcome {
    pub expired: Vec<BedrockEffectExpiry>,
    /// Effects whose remaining duration hit a 600-tick boundary.
    pub resync: Vec<String>,
}

fn bedrock_cadence_due(name: &str, time: i64, amplifier: i32) -> bool {
    let shift = amplifier.clamp(0, 255).min(6);
    let interval = match name {
        "regeneration" => (50i64 >> shift).max(1),
        "poison" | "fatal_poison" => (25i64 >> shift).max(1),
        "wither" => (40i64 >> shift).max(1),
        // Horizon/vanilla base gate (`MobEffect`
        // `shouldApplyEffectTickThisTick` is `duration >= 1`;
        // hunger, levitation and saturation inherit it, unlike the
        // interval overrides above): an infinite one does not
        // apply on actor tick 0 (finite durations reaching here
        // are always >= 1).
        "hunger" | "levitation" | "saturation" => return time >= 1,
        _ => return false,
    };
    time % interval == 0
}

struct BedrockTickHooks<'a> {
    actor_tick_count: i32,
    /// Restored-expired effects whose apply is suppressed (see above).
    suppress_apply: Vec<String>,
    /// Expiry/promotion notifications in tick order (downgrade via
    /// `on_updated(reapply)`, removal via `on_removed`).
    expiry_order: Vec<String>,
    /// True Bedrock durations, for cadence of effects clamped into
    /// the Horizon instance at `i32::MAX` (see header).
    original_durations: HashMap<String, i64>,
    rng: LegacyRandom,
    apply: &'a mut dyn FnMut(&str, i32),
}

impl EffectHooks<String> for BedrockTickHooks<'_> {
    type Error = std::convert::Infallible;
    type Source = ();
    type Level = ();
    fn can_be_affected(
        &mut self,
        _: &mut ActiveEffects<String>,
        _: EffectInstance<String>,
    ) -> Result<bool, Self::Error> {
        Ok(true)
    }
    fn on_added(
        &mut self,
        _: &mut ActiveEffects<String>,
        _: EffectInstance<String>,
        _: Option<()>,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
    fn on_updated(
        &mut self,
        _: &mut ActiveEffects<String>,
        existing: EffectInstance<String>,
        reapply: bool,
        _: Option<()>,
    ) -> Result<(), Self::Error> {
        // `reapply` is the downgrade notification; record it so
        // promoted expiries keep tick order. The other call is the
        // 600-tick resync from `tick_server`, which reads the clamped
        // instance duration and so misses boundaries for durations
        // above `i32::MAX`; resync is therefore derived from the true
        // remaining duration at write-back, same 600-tick rule.
        if reapply {
            self.expiry_order.push(existing.read().effect.clone());
        }
        Ok(())
    }
    fn effect_added(
        &mut self,
        _: &mut ActiveEffects<String>,
        _: String,
        _: i32,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
    fn effect_started(
        &mut self,
        _: &mut ActiveEffects<String>,
        _: String,
        _: i32,
    ) -> Result<(), Self::Error> {
        Ok(())
    }
    fn level(&mut self, _: &mut ActiveEffects<String>) -> Result<(), Self::Error> {
        Ok(())
    }
    fn is_client(
        &mut self,
        _: &mut ActiveEffects<String>,
        _: (),
    ) -> Result<bool, Self::Error> {
        Ok(false)
    }
    fn on_removed(
        &mut self,
        _: &mut ActiveEffects<String>,
        effects: Vec<EffectInstance<String>>,
    ) -> Result<(), Self::Error> {
        self.expiry_order
            .extend(effects.iter().map(|e| e.read().effect.clone()));
        Ok(())
    }
    fn actor_removed(&self) -> bool {
        false
    }
}

impl TickHooks<String> for BedrockTickHooks<'_> {
    type Rng = LegacyRandom;
    type Particle = ();
    fn is_server_level(&self, _: ()) -> bool {
        true
    }
    fn is_concurrent_modification(&self, _: &std::convert::Infallible) -> bool {
        false
    }
    fn actor_tick_count(&self) -> i32 {
        self.actor_tick_count
    }
    fn should_apply(
        &mut self,
        _: &mut ActiveEffects<String>,
        effect: String,
        time: i32,
        amplifier: i32,
    ) -> Result<bool, Self::Error> {
        // `time` is the clamped instance duration; a Bedrock duration
        // above `i32::MAX` must key cadence off its true value, or
        // regeneration/poison/wither apply on the wrong ticks.
        let time = match self.original_durations.get(&effect) {
            Some(&original) if original > i64::from(i32::MAX) => original,
            _ => i64::from(time),
        };
        Ok(!self.suppress_apply.contains(&effect)
            && bedrock_cadence_due(&effect, time, amplifier))
    }
    fn apply_tick(
        &mut self,
        _: &mut ActiveEffects<String>,
        effect: String,
        _: (),
        amplifier: i32,
    ) -> Result<bool, Self::Error> {
        (self.apply)(&effect, amplifier);
        Ok(true)
    }
    fn advance_ticks(
        &mut self,
        _: &mut ActiveEffects<String>,
        _: String,
    ) -> Result<i32, Self::Error> {
        Ok(0)
    }
    fn duration_ticks(
        &mut self,
        _: &mut ActiveEffects<String>,
        _: String,
        _: bool,
    ) -> Result<i32, Self::Error> {
        Ok(0)
    }
    fn particles(&self) -> Vec<()> {
        Vec::new()
    }
    fn ambient(&self) -> bool {
        false
    }
    fn invisible(
        &mut self,
        _: &mut ActiveEffects<String>,
    ) -> Result<bool, Self::Error> {
        Ok(false)
    }
    fn random_source(&mut self) -> &mut LegacyRandom {
        &mut self.rng
    }
    fn random_x(
        &mut self,
        _: &mut ActiveEffects<String>,
        _: f64,
    ) -> Result<f64, Self::Error> {
        Ok(0.0)
    }
    fn random_y(
        &mut self,
        _: &mut ActiveEffects<String>,
    ) -> Result<f64, Self::Error> {
        Ok(0.0)
    }
    fn random_z(
        &mut self,
        _: &mut ActiveEffects<String>,
        _: f64,
    ) -> Result<f64, Self::Error> {
        Ok(0.0)
    }
    fn add_particle(
        &mut self,
        _: &mut ActiveEffects<String>,
        _: (),
        _: (),
        _: [f64; 3],
    ) -> Result<(), Self::Error> {
        Ok(())
    }
}

fn details(amplifier: i32, duration: i64) -> Details {
    Details {
        duration: duration.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        amplifier,
        ambient: false,
        visible: true,
        show_icon: true,
    }
}

/// Reconstruct a Bedrock `i64` duration from the ticked Horizon `i32`,
/// preserving any amount above `i32::MAX` exactly (see header).
fn restore_duration(original: i64, ticked: i32) -> i64 {
    if ticked == -1 {
        -1
    } else if original > i64::from(i32::MAX) {
        original - i64::from(i32::MAX - ticked)
    } else {
        i64::from(ticked)
    }
}

/// Canonical Bedrock effect identity (see header). Foreign
/// namespaces keep their exact spelling and never alias vanilla.
/// The mob-store `effect_<name>` spelling (shortened `effect_hero`
/// for hero_of_the_village) and the bare `hero` alias resolve too,
/// exactly as `effect_sync` / `effect_particles` /
/// `effect_notifications` normalize them: without this an
/// `effect_regeneration` entry never matched a cadence and an
/// `effect_hero` expiry reached the packet layer under a name
/// `effect_id` does not know, so no MobEffect-remove was sent.
/// Prefix order must not matter either, as in `effect_sync` /
/// `effect_particles`: restored spellings such as
/// `effect_minecraft:regeneration` denote the same effect, but
/// splitting on the first `:` first misread `effect_minecraft` as
/// a foreign namespace, so it never applied on cadence and its
/// expiry kept the unresolvable spelling. At most one namespace
/// and one mob-store prefix, in either order, exactly as those
/// sibling owners (and `effect_notifications`) resolve them:
/// repeated prefixes (`minecraft:minecraft:speed`,
/// `effect_effect_regeneration`) are not production spellings
/// and must not resolve to the vanilla effect — stripping them
/// all let such an entry apply on cadence, write back under the
/// vanilla name, and send a MobEffect-remove for the real effect
/// on expiry, while sync/particles/notifications rejected it.
/// A remaining `:` after stripping means a genuinely foreign
/// namespace, and a residual prefix means a repeated one: keep
/// both exact (the residual check also stops `effect_effect_…`
/// laundering into the vanilla name over two ticks). A prefix
/// with nothing after it (`minecraft:`, `effect_`,
/// `effect_minecraft:`) is likewise not a production spelling:
/// stripping it to the empty name merged distinct corrupt
/// entries into one identity (the merge owner then parked or
/// dropped all but one) and reported expiry under `""`, so
/// keep those exact too.
///
/// Borrowed whenever the identity needs no new string — an
/// already-canonical name, an exact-spelling foreign/repeated/
/// bare-prefix name, or a static alias target — so the common
/// per-tick canonicalization allocates nothing; only a stripped
/// or lowercased non-alias name allocates its owned identity.
fn canonical_bedrock_effect_name(name: &str) -> std::borrow::Cow<'_, str> {
    // Fast path: production names are already lowercase, so borrow
    // instead of allocating a lowercased copy every tick.
    let lower: std::borrow::Cow<'_, str> =
        if name.bytes().any(|byte| byte.is_ascii_uppercase()) {
            std::borrow::Cow::Owned(name.to_ascii_lowercase())
        } else {
            std::borrow::Cow::Borrowed(name)
        };
    let mut bare = &*lower;
    let mut stripped_namespace = false;
    let mut stripped_effect = false;
    loop {
        if !stripped_namespace {
            if let Some(rest) = bare.strip_prefix("minecraft:") {
                bare = rest;
                stripped_namespace = true;
                continue;
            }
        }
        if !stripped_effect {
            if let Some(rest) = bare.strip_prefix("effect_") {
                bare = rest;
                stripped_effect = true;
                continue;
            }
        }
        break;
    }
    if bare.is_empty()
        || bare.contains(':')
        || bare.starts_with("minecraft:")
        || bare.starts_with("effect_")
    {
        return std::borrow::Cow::Borrowed(name);
    }
    match bare {
        "jump" => std::borrow::Cow::Borrowed("jump_boost"),
        "fatigue" => std::borrow::Cow::Borrowed("mining_fatigue"),
        "healing" => std::borrow::Cow::Borrowed("instant_health"),
        "harming" => std::borrow::Cow::Borrowed("instant_damage"),
        "confusion" => std::borrow::Cow::Borrowed("nausea"),
        "regen" => std::borrow::Cow::Borrowed("regeneration"),
        "damage_resistance" => std::borrow::Cow::Borrowed("resistance"),
        "village_hero" | "hero" => {
            std::borrow::Cow::Borrowed("hero_of_the_village")
        }
        bare if bare == name => std::borrow::Cow::Borrowed(name),
        bare => std::borrow::Cow::Owned(bare.to_string()),
    }
}

/// Order durations with infinite (`-1`) strictly above every
/// finite duration. Ranking infinite as `i64::MAX` tied it with
/// a finite `i64::MAX` duration: an equal-amplifier infinite
/// hidden effect then failed the "longer" promotion test over
/// a finite-`MAX` valid duplicate, and duplicate selection
/// between the two fell to HashMap iteration order, so the
/// infinite fallback could be discarded for the finite one.
fn duration_rank(ticks: i64) -> (bool, i64) {
    (ticks == -1, ticks)
}

/// Rename both maps to canonical identities, merging duplicates
/// that canonicalize to one effect through the merge owner. A
/// valid duplicate wins over an expired one, unless a hidden
/// effect outranks every valid duplicate: then the expired entry
/// promotes it first (see header) and its name is returned third
/// so the tick suppresses its apply and reports the expiry. An
/// expired entry with no valid duplicate is kept so tick
/// expiry/promotion still runs. Among hidden duplicates, one
/// that survives until the active slot's natural expiry (or the
/// expired slot's promotion tick) wins over a stronger one that
/// decays to nothing behind it, the same survivor rule the merge
/// owner applies to grants: picking the stronger short alias
/// dropped both, as the weaker longer/infinite duplicate was
/// discarded before the merge ever saw it.
fn canonicalize_bedrock_effects(
    effects: &HashMap<String, (i32, i64)>,
    hidden_effects: &HashMap<String, (i32, i64)>,
) -> (
    HashMap<String, (i32, i64)>,
    HashMap<String, (i32, i64)>,
    Vec<String>,
) {
    let mut valid: Vec<(std::borrow::Cow<'_, str>, i32, i64)> = Vec::new();
    let mut expired: HashMap<String, (i32, i64)> = HashMap::new();
    for (name, &(amp, ticks)) in effects {
        let name = canonical_bedrock_effect_name(name);
        if ticks == -1 || ticks > 0 {
            valid.push((name, amp, ticks));
        } else {
            let entry = expired.entry(name.into_owned()).or_insert((amp, ticks));
            if amp > entry.0 {
                *entry = (amp, ticks);
            }
        }
    }
    // Per canonical name, the strongest valid duplicate (the slot
    // the merge seats active), for the survivor test below. Only
    // the hidden-duplicate selection and the expired-promotion
    // check read it, so skip building it (a map insert per valid
    // effect, every tick) when there are no hidden effects to
    // select among.
    let mut strongest_valid: HashMap<std::borrow::Cow<'_, str>, (i32, i64)> =
        HashMap::new();
    if !hidden_effects.is_empty() {
        for (name, amp, ticks) in &valid {
            let candidate = ((*amp).clamp(0, 255), *ticks);
            let entry = strongest_valid.entry(name.clone()).or_insert(candidate);
            if (candidate.0, duration_rank(candidate.1))
                > (entry.0, duration_rank(entry.1))
            {
                *entry = candidate;
            }
        }
    }
    let mut hidden: HashMap<String, (i32, i64)> = HashMap::new();
    for (name, &(amp, ticks)) in hidden_effects {
        let candidate = (amp.clamp(0, 255), ticks);
        let name = canonical_bedrock_effect_name(name);
        // Whether this duplicate is still there when it could
        // first apply. Behind a valid active slot it must outlive
        // that slot. With an expired duplicate beside the valid
        // one, a candidate that outranks the valid slot promotes
        // immediately instead, so it need only outlive the one
        // promotion tick (on which its apply is suppressed); one
        // that does not outrank it stays behind the valid slot as
        // usual. With no valid slot — an expired-only promotion
        // or hidden-only restore state, which this same tick
        // drops at `0` — it must likewise outlive that one tick.
        // Giving the mixed and hidden-only cases no survivor
        // preference let a stronger 1-tick alias, which expires
        // on that tick without ever applying, discard a weaker
        // longer duplicate that would have survived.
        let survivor = |(amp, ticks): (i32, i64)| match strongest_valid.get(&*name) {
            Some(&(valid_amp, valid_ticks))
                if !(expired.contains_key(&*name)
                    && (amp > valid_amp
                        || (amp == valid_amp
                            && duration_rank(ticks) > duration_rank(valid_ticks)))) =>
            {
                duration_rank(ticks) > duration_rank(valid_ticks)
            }
            _ => ticks == -1 || ticks > 1,
        };
        // A valid duplicate wins over an expired/corrupt one
        // regardless of amplifier: comparing amplifier first let a
        // stronger expired alias (e.g. `effect_speed` at 0 ticks)
        // shadow a valid hidden effect, which was then dropped
        // instead of promoting on expiry. A surviving duplicate
        // likewise wins over a stronger one that runs out behind
        // the active slot (see above); among survivors, and among
        // non-survivors, the stronger/longer one wins as before.
        let key = |(amp, ticks): (i32, i64)| {
            (
                ticks == -1 || ticks > 0,
                survivor((amp, ticks)),
                amp,
                duration_rank(ticks),
            )
        };
        let replace = match hidden.get(&*name) {
            Some(entry) => key(candidate) > key(*entry),
            None => true,
        };
        if replace {
            hidden.insert(name.into_owned(), candidate);
        }
    }
    // An expired duplicate promotes a hidden effect that
    // outranks every valid duplicate before the merge (see
    // header): move it into the valid list so the merge owner
    // seats it in the active slot and parks weaker/longer
    // duplicates behind it, and record the name for the tick.
    let mut promoted_expired: Vec<String> = Vec::new();
    for name in expired.keys() {
        let Some(&(hidden_amp, hidden_ticks)) = hidden.get(name) else {
            continue;
        };
        if hidden_ticks != -1 && hidden_ticks <= 0 {
            continue;
        }
        // `strongest_valid` already holds this exact maximum
        // (clamped amplifier, then duration rank) per name.
        let best_valid = strongest_valid
            .get(name.as_str())
            .map(|&(amp, ticks)| (amp, duration_rank(ticks)));
        if let Some((valid_amp, valid_rank)) = best_valid {
            if hidden_amp > valid_amp
                || (hidden_amp == valid_amp
                    && duration_rank(hidden_ticks) > valid_rank)
            {
                promoted_expired.push(name.clone());
            }
        }
    }
    promoted_expired.sort();
    for name in &promoted_expired {
        let (amp, ticks) = hidden.remove(name).unwrap();
        valid.push((std::borrow::Cow::Owned(name.clone()), amp, ticks));
        expired.remove(name);
    }
    // Strongest first, so the merge owner sees the same order
    // regardless of the input maps' iteration order.
    valid.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(b.1.clamp(0, 255).cmp(&a.1.clamp(0, 255)))
            .then(duration_rank(b.2).cmp(&duration_rank(a.2)))
    });
    let mut canonical: HashMap<String, (i32, i64)> = HashMap::new();
    for (name, amp, ticks) in valid {
        crate::active_effects::bedrock_add_effect(
            &mut canonical,
            &mut hidden,
            &name,
            amp,
            ticks,
        );
    }
    for (name, entry) in expired {
        canonical.entry(name).or_insert(entry);
    }
    (canonical, hidden, promoted_expired)
}

/// Tick every active Bedrock effect once through Horizon's loop.
/// `apply(name, amplifier)` runs the Bedrock output effect on cadence
/// ticks, in Java-map iteration order, before that effect's countdown.
/// Final active/hidden state is written back into the Bedrock maps.
pub fn tick_bedrock_effects(
    effects: &mut HashMap<String, (i32, i64)>,
    hidden_effects: &mut HashMap<String, (i32, i64)>,
    actor_tick_count: i32,
    apply: &mut dyn FnMut(&str, i32),
) -> BedrockEffectTickOutcome {
    let (canonical_effects, canonical_hidden, promoted_expired) =
        canonicalize_bedrock_effects(effects, hidden_effects);
    // Hidden-only restore state: tick down, drop at 0 / corrupt.
    let mut final_hidden: HashMap<String, (i32, i64)> = canonical_hidden
        .iter()
        .filter(|(name, _)| !canonical_effects.contains_key(*name))
        .filter_map(|(name, &(amp, ticks))| {
            let ticks = if ticks > 0 { ticks - 1 } else { ticks };
            (ticks == -1 || ticks > 0).then(|| (name.clone(), (amp.clamp(0, 255), ticks)))
        })
        .collect();

    let mut storage = ActiveEffects::<String>::default();
    // Promoted-over-duplicate effects do not apply on the
    // promotion tick (see header).
    let mut suppress_apply = promoted_expired.clone();
    // name -> (original active duration, original hidden duration)
    let mut originals: HashMap<String, (i64, Option<i64>)> = HashMap::new();
    // Insert in sorted-name order: the Bedrock map has already lost
    // Horizon's insertion history, and iterating it directly made
    // the Java map's within-bucket (bin) order — hence apply and
    // expiry order for same-bucket effects — follow std HashMap's
    // randomized iteration order, changing from tick to tick.
    // Sorted insertion keeps the documented Java bucket order
    // deterministic.
    let mut names: Vec<&String> = canonical_effects.keys().collect();
    names.sort();
    for name in names {
        let &(amplifier, duration) = &canonical_effects[name];
        let hidden = canonical_hidden
            .get(name)
            .copied()
            .filter(|&(_, ticks)| ticks == -1 || ticks > 0);
        let mut duration = duration;
        if duration == 0 || duration < -1 {
            suppress_apply.push(name.clone());
            if hidden.is_some() {
                duration = 1;
            }
        }
        originals.insert(name.clone(), (duration, hidden.map(|(_, t)| t)));
        let hidden_instance = hidden.map(|(amp, ticks)| {
            EffectInstance::new(name.clone(), details(amp, ticks), None)
        });
        storage.entries.put(
            name.clone(),
            EffectInstance::new(name.clone(), details(amplifier, duration), hidden_instance),
        );
    }

    let mut hooks = BedrockTickHooks {
        actor_tick_count,
        suppress_apply,
        expiry_order: Vec::new(),
        // Only durations above `i32::MAX` are ever read back (see
        // `should_apply`); cloning every name into a second map
        // each tick is wasted work in the common case.
        original_durations: originals
            .iter()
            .filter(|(_, (active, _))| *active > i64::from(i32::MAX))
            .map(|(name, (active, _))| (name.clone(), *active))
            .collect(),
        rng: LegacyRandom::new(0),
        apply,
    };
    // Infallible hooks: the only error channel is iterator misuse,
    // which the server loop already absorbs for concurrent modification.
    let _ = storage.tick(&mut hooks);

    let mut final_effects: HashMap<String, (i32, i64)> = HashMap::new();
    let mut promoted: HashMap<String, (i32, i64)> = HashMap::new();
    let mut resync: Vec<String> = Vec::new();
    for (name, instance) in storage.entries.entries() {
        let (orig_active, orig_hidden) = originals[name];
        let data = instance.read();
        let downgraded = data.hidden.is_none()
            && orig_hidden.is_some()
            && (orig_active == 1 || hooks.suppress_apply.contains(name));
        let original = if downgraded {
            orig_hidden.unwrap()
        } else {
            orig_active
        };
        let remaining = restore_duration(original, data.details.duration);
        if downgraded {
            promoted.insert(name.clone(), (data.details.amplifier, remaining));
        }
        // Horizon's 600-tick resync, on the true remaining duration
        // (the clamped instance duration misses it above i32::MAX).
        if remaining > 0 && remaining % 600 == 0 {
            resync.push(name.clone());
        }
        final_effects.insert(name.clone(), (data.details.amplifier, remaining));
        if let Some(hidden) = &data.hidden {
            let hidden = hidden.read();
            let ticks = restore_duration(orig_hidden.unwrap_or(0), hidden.details.duration);
            // A hidden effect that ran out behind the active one is
            // dropped, never promoted later.
            if ticks == -1 || ticks > 0 {
                final_hidden.insert(name.clone(), (hidden.details.amplifier, ticks));
            }
        }
    }

    // Expiries in tick order: a downgrade whose hidden effect also
    // ran out notifies twice (downgrade, then removal) and must
    // surface once, with no promotion.
    let mut expired: Vec<BedrockEffectExpiry> = Vec::new();
    for name in &hooks.expiry_order {
        if expired.iter().any(|e| &e.name == name) {
            continue;
        }
        expired.push(BedrockEffectExpiry {
            name: name.clone(),
            promoted: promoted.get(name).copied(),
        });
    }
    for (name, promoted) in promoted {
        if !expired.iter().any(|e| e.name == name) {
            expired.push(BedrockEffectExpiry {
                name,
                promoted: Some(promoted),
            });
        }
    }
    // Promotion over a weaker valid duplicate happened before
    // the tick, so its expiry leads the tick expiries; when the
    // promoted effect itself expired/downgraded this tick, the
    // tick entry above already reports it once with the final
    // promoted slot (or none).
    let mut pre_tick_expired: Vec<BedrockEffectExpiry> = promoted_expired
        .iter()
        .filter(|name| !expired.iter().any(|e| &e.name == *name))
        .map(|name| BedrockEffectExpiry {
            name: name.clone(),
            promoted: final_effects.get(name).copied(),
        })
        .collect();
    pre_tick_expired.append(&mut expired);
    let expired = pre_tick_expired;
    *effects = final_effects;
    *hidden_effects = final_hidden;
    BedrockEffectTickOutcome { expired, resync }
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    fn maps(
        active: &[(&str, i32, i64)],
        hidden: &[(&str, i32, i64)],
    ) -> (HashMap<String, (i32, i64)>, HashMap<String, (i32, i64)>) {
        (
            active.iter().map(|&(n, a, t)| (n.into(), (a, t))).collect(),
            hidden.iter().map(|&(n, a, t)| (n.into(), (a, t))).collect(),
        )
    }

    #[test]
    fn countdown_cadence_expiry_and_promotion() {
        // Regeneration I at 100t applies (100 % 50 == 0), counts to 99.
        let (mut e, mut h) = maps(&[("regeneration", 0, 100)], &[]);
        let mut applied = Vec::new();
        let out = tick_bedrock_effects(&mut e, &mut h, 7, &mut |n, a| {
            applied.push((n.to_string(), a))
        });
        assert_eq!(applied, [("regeneration".into(), 0)]);
        assert_eq!(e["regeneration"], (0, 99));
        assert!(out.expired.is_empty());

        // Hidden decays with the active effect and promotes decayed.
        let (mut e, mut h) = maps(&[("speed", 1, 1)], &[("speed", 0, 500)]);
        let out = tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| {});
        assert_eq!(e["speed"], (0, 499));
        assert!(h.is_empty());
        assert_eq!(
            out.expired,
            [BedrockEffectExpiry {
                name: "speed".into(),
                promoted: Some((0, 499))
            }]
        );

        // Restored 0 expires without applying, promoting hidden at 49.
        let (mut e, mut h) = maps(&[("regeneration", 1, 0)], &[("regeneration", 0, 50)]);
        let mut applied = 0;
        let out =
            tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| applied += 1);
        assert_eq!(applied, 0);
        assert_eq!(e["regeneration"], (0, 49));
        assert_eq!(out.expired[0].promoted, Some((0, 49)));

        // Infinite never expires; cadence keys off actor tick count.
        let (mut e, mut h) = maps(&[("poison", 0, -1)], &[]);
        let mut applied = 0;
        tick_bedrock_effects(&mut e, &mut h, 25, &mut |_, _| applied += 1);
        assert_eq!(applied, 1);
        assert_eq!(e["poison"], (0, -1));

        // Saturation gate: infinite saturation does not apply on
        // actor tick 0, applies from tick 1; finite saturation
        // applies on its last tick regardless of actor tick.
        let (mut e, mut h) = maps(&[("saturation", 0, -1)], &[]);
        let mut applied = 0;
        tick_bedrock_effects(&mut e, &mut h, 0, &mut |_, _| applied += 1);
        assert_eq!(applied, 0);
        tick_bedrock_effects(&mut e, &mut h, 1, &mut |_, _| applied += 1);
        assert_eq!(applied, 1);
        let (mut e, mut h) = maps(&[("saturation", 0, 1)], &[]);
        tick_bedrock_effects(&mut e, &mut h, 0, &mut |_, _| applied += 1);
        assert_eq!(applied, 2);
        assert!(e.is_empty());

        // Hunger/levitation inherit the same base gate: infinite
        // ones do not apply on actor tick 0, apply from tick 1,
        // and a finite one applies on its last tick regardless.
        for name in ["hunger", "levitation"] {
            let (mut e, mut h) = maps(&[(name, 0, -1)], &[]);
            let mut applied = 0;
            tick_bedrock_effects(&mut e, &mut h, 0, &mut |_, _| applied += 1);
            assert_eq!(applied, 0, "{name} at actor tick 0");
            tick_bedrock_effects(&mut e, &mut h, 1, &mut |_, _| applied += 1);
            assert_eq!(applied, 1, "{name} at actor tick 1");
            let (mut e, mut h) = maps(&[(name, 0, 1)], &[]);
            tick_bedrock_effects(&mut e, &mut h, 0, &mut |_, _| applied += 1);
            assert_eq!(applied, 2, "finite {name} last tick");
            assert!(e.is_empty());
        }

        // 600-tick resync boundary; hidden-only state decays/drops.
        let (mut e, mut h) = maps(&[("speed", 0, 601)], &[("jump_boost", 0, 1)]);
        let out = tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| {});
        assert_eq!(out.resync, ["speed"]);
        assert!(h.is_empty());
    }

    #[test]
    fn namespaced_and_aliased_effects_tick_under_canonical_identity() {
        // `minecraft:` spelling applies and writes back bare.
        let (mut e, mut h) = maps(&[("minecraft:Regeneration", 0, 100)], &[]);
        let mut applied = Vec::new();
        tick_bedrock_effects(&mut e, &mut h, 7, &mut |n, a| {
            applied.push((n.to_string(), a))
        });
        assert_eq!(applied, [("regeneration".into(), 0)]);
        assert_eq!(e["regeneration"], (0, 99));
        assert_eq!(e.len(), 1);

        // Alias + canonical duplicates merge through the merge
        // owner: stronger active, weaker longer hidden, one apply.
        let (mut e, mut h) = maps(&[("regen", 0, 100), ("regeneration", 1, 50)], &[]);
        let mut applied = 0;
        tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| applied += 1);
        assert_eq!(applied, 1);
        assert_eq!(e["regeneration"], (1, 49));
        assert_eq!(h["regeneration"], (0, 99));

        // Foreign namespace never matches a vanilla cadence and
        // keeps its exact identity; aliased expiry reports the
        // canonical name the packet layer uses.
        let (mut e, mut h) = maps(
            &[("custom:regeneration", 0, 100), ("village_hero", 0, 1)],
            &[],
        );
        let mut applied = 0;
        let out =
            tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| applied += 1);
        assert_eq!(applied, 0);
        assert_eq!(e["custom:regeneration"], (0, 99));
        assert_eq!(out.expired[0].name, "hero_of_the_village");

        // Mob-store `effect_<name>` spelling applies on cadence
        // and writes back bare; shortened `effect_hero` expires
        // under the canonical name the packet layer knows, and
        // merges with a bare duplicate instead of double-ticking.
        let (mut e, mut h) = maps(
            &[("effect_regeneration", 0, 100), ("effect_hero", 0, 1)],
            &[],
        );
        let mut applied = Vec::new();
        let out = tick_bedrock_effects(&mut e, &mut h, 7, &mut |n, a| {
            applied.push((n.to_string(), a))
        });
        assert_eq!(applied, [("regeneration".into(), 0)]);
        assert_eq!(e["regeneration"], (0, 99));
        assert_eq!(e.len(), 1);
        assert_eq!(out.expired[0].name, "hero_of_the_village");

        let (mut e, mut h) =
            maps(&[("effect_speed", 1, 50), ("speed", 0, 500)], &[]);
        tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| {});
        assert_eq!(e.len(), 1);
        assert_eq!(e["speed"], (1, 49));
        assert_eq!(h["speed"], (0, 499));

        // Prefix order must not matter: `effect_minecraft:<name>`
        // is the same vanilla effect, not a foreign namespace, so
        // it applies on cadence and writes back bare; a genuinely
        // foreign namespace behind `effect_` keeps its exact
        // spelling and never applies.
        let (mut e, mut h) = maps(
            &[
                ("effect_minecraft:Regeneration", 0, 100),
                ("effect_custom:regeneration", 0, 100),
            ],
            &[],
        );
        let mut applied = Vec::new();
        tick_bedrock_effects(&mut e, &mut h, 7, &mut |n, a| {
            applied.push((n.to_string(), a))
        });
        assert_eq!(applied, [("regeneration".into(), 0)]);
        assert_eq!(e["regeneration"], (0, 99));
        assert_eq!(e["effect_custom:regeneration"], (0, 99));
        assert_eq!(e.len(), 2);
    }

    #[test]
    fn repeated_prefixes_never_resolve_to_vanilla() {
        // At most one namespace and one `effect_` prefix, as in
        // `effect_sync` / `effect_particles` /
        // `effect_notifications`: repeated spellings are not
        // production names, so they never apply on cadence, keep
        // their exact identity (no two-tick laundering of
        // `effect_effect_…` into the vanilla name), do not merge
        // with the real effect, and expire under a name the
        // packet layer does not resolve to the vanilla id.
        let (mut e, mut h) = maps(
            &[
                ("minecraft:minecraft:speed", 0, 50),
                ("effect_effect_regeneration", 0, 100),
                ("effect_minecraft:effect_hero", 0, 1),
                ("speed", 0, 50),
            ],
            &[],
        );
        let mut applied = 0;
        let out =
            tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| applied += 1);
        assert_eq!(applied, 0);
        assert_eq!(e["minecraft:minecraft:speed"], (0, 49));
        assert_eq!(e["effect_effect_regeneration"], (0, 99));
        assert_eq!(e["speed"], (0, 49));
        assert_eq!(e.len(), 3);
        assert_eq!(out.expired[0].name, "effect_minecraft:effect_hero");

        // Second tick: still exact, still no cadence apply at
        // the regeneration interval boundary it crosses.
        let (mut e, mut h) = maps(&[("effect_effect_regeneration", 0, 51)], &[]);
        let mut applied = 0;
        tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| applied += 1);
        tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| applied += 1);
        assert_eq!(applied, 0);
        assert_eq!(e["effect_effect_regeneration"], (0, 49));
        assert_eq!(e.len(), 1);
    }

    #[test]
    fn bare_prefixes_never_merge_into_empty_identity() {
        // A prefix with nothing after it is not a production
        // spelling: canonicalizing `minecraft:`, `effect_` and
        // `effect_minecraft:` all to `""` merged three distinct
        // corrupt entries into one identity, so the merge owner
        // parked/dropped all but one. Each keeps its exact
        // spelling, ticks down independently, and never applies.
        let (mut e, mut h) = maps(
            &[
                ("minecraft:", 0, 100),
                ("effect_", 1, 50),
                ("effect_minecraft:", 0, 10),
                ("", 0, 5),
            ],
            &[],
        );
        let mut applied = 0;
        let out =
            tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| applied += 1);
        assert_eq!(applied, 0);
        assert!(out.expired.is_empty());
        assert_eq!(e.len(), 4);
        assert_eq!(e["minecraft:"], (0, 99));
        assert_eq!(e["effect_"], (1, 49));
        assert_eq!(e["effect_minecraft:"], (0, 9));
        assert_eq!(e[""], (0, 4));
        assert!(h.is_empty());

        // Expiry likewise reports each exact spelling, not one
        // merged `""` entry.
        let (mut e, mut h) =
            maps(&[("minecraft:", 0, 1), ("effect_", 0, 1)], &[]);
        let out = tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| {});
        let mut expired: Vec<&str> =
            out.expired.iter().map(|expiry| expiry.name.as_str()).collect();
        expired.sort_unstable();
        assert_eq!(expired, ["effect_", "minecraft:"]);
        assert!(e.is_empty());
    }

    #[test]
    fn huge_durations_keep_exact_cadence_and_resync() {
        // Above i32::MAX the instance duration clamps; cadence must
        // still key off the true duration: MAX+3 is a multiple of 50
        // (regeneration I interval), MAX itself is not.
        let huge = i64::from(i32::MAX) + 3;
        assert_eq!(huge % 50, 0);
        let (mut e, mut h) = maps(&[("regeneration", 0, huge)], &[]);
        let mut applied = 0;
        tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| applied += 1);
        assert_eq!(applied, 1);
        assert_eq!(e["regeneration"], (0, huge - 1));

        // And the 600-tick resync fires on the true remaining
        // duration, which the clamped instance value never reaches.
        let huge = i64::from(i32::MAX) + 354;
        assert_eq!((huge - 1) % 600, 0);
        let (mut e, mut h) = maps(&[("speed", 0, huge)], &[]);
        let out = tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| {});
        assert_eq!(out.resync, ["speed"]);
        assert_eq!(e["speed"], (0, huge - 1));
    }

    #[test]
    fn valid_hidden_duplicate_wins_over_stronger_expired_alias() {
        // The expired `effect_speed` alias has the higher
        // amplifier, but the valid hidden `speed` must survive
        // canonicalization and promote (decayed) on expiry.
        let (mut e, mut h) = maps(
            &[("speed", 1, 1)],
            &[("effect_speed", 5, 0), ("speed", 0, 500)],
        );
        let out = tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| {});
        assert_eq!(e["speed"], (0, 499));
        assert!(h.is_empty());
        assert_eq!(
            out.expired,
            [BedrockEffectExpiry {
                name: "speed".into(),
                promoted: Some((0, 499))
            }]
        );

        // Same rule for hidden-only restore state: the valid
        // entry decays and stays instead of the corrupt stronger
        // alias shadowing it into a silent drop.
        let (mut e, mut h) = maps(
            &[],
            &[("minecraft:speed", 5, -2), ("speed", 0, 500)],
        );
        tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| {});
        assert!(e.is_empty());
        assert_eq!(h["speed"], (0, 499));
        assert_eq!(h.len(), 1);
    }

    #[test]
    fn same_bucket_order_is_deterministic_not_std_hash_order() {
        // health_boost, levitation, resistance and speed all
        // spread to bucket 14 of the Java map's initial 16-bucket
        // table, so their tick order is the bin (insertion)
        // order. Building that map by iterating the Bedrock
        // HashMap made apply/expiry/resync order follow std
        // HashMap's randomized iteration order, changing tick to
        // tick; sorted insertion fixes it to the sorted bin
        // order below on every run.
        for _ in 0..8 {
            let (mut e, mut h) = maps(
                &[
                    ("speed", 0, 1),
                    ("resistance", 0, 1),
                    ("levitation", 0, 1),
                    ("health_boost", 0, 1),
                ],
                &[],
            );
            let mut applied = Vec::new();
            let out = tick_bedrock_effects(&mut e, &mut h, 7, &mut |n, a| {
                applied.push((n.to_string(), a))
            });
            assert_eq!(applied, [("levitation".into(), 0)]);
            assert_eq!(
                out.expired
                    .iter()
                    .map(|expiry| expiry.name.as_str())
                    .collect::<Vec<_>>(),
                ["health_boost", "levitation", "resistance", "speed"]
            );
            assert!(e.is_empty());
        }

        // Same bin order for the 600-tick resync list.
        let (mut e, mut h) = maps(
            &[
                ("speed", 0, 601),
                ("resistance", 0, 601),
                ("levitation", 0, 601),
                ("health_boost", 0, 601),
            ],
            &[],
        );
        let out = tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| {});
        assert_eq!(
            out.resync,
            ["health_boost", "levitation", "resistance", "speed"]
        );
        assert_eq!(e.len(), 4);
    }

    #[test]
    fn expired_duplicate_promotes_hidden_over_weaker_valid_duplicate() {
        // `effect_regeneration` restored expired beside a weaker
        // valid duplicate, with a stronger hidden effect behind
        // it: the expired entry promotes the hidden effect (as
        // `bedrock_add_effect` does before merging a grant)
        // instead of dropping silently and leaving the stronger
        // hidden effect behind the weaker duplicate. The
        // promoted effect does not apply on the promotion tick
        // (500 % 25 == 0 would apply at amplifier 1), the weaker
        // longer duplicate parks hidden and decays, and the
        // expiry reports the promoted slot for the caller's
        // remove + add packets.
        let (mut e, mut h) = maps(
            &[("effect_regeneration", 5, 0), ("regeneration", 0, 1000)],
            &[("regeneration", 1, 500)],
        );
        let mut applied = Vec::new();
        let out = tick_bedrock_effects(&mut e, &mut h, 7, &mut |n, a| {
            applied.push((n.to_string(), a))
        });
        assert!(applied.is_empty());
        assert_eq!(e["regeneration"], (1, 499));
        assert_eq!(h["regeneration"], (0, 999));
        assert_eq!(
            out.expired,
            [BedrockEffectExpiry {
                name: "regeneration".into(),
                promoted: Some((1, 499))
            }]
        );

        // Equal amplifier but longer hidden effect also
        // promotes: leaving it behind the shorter duplicate
        // applied on the duplicate's cadence phase and reported
        // a spurious expiry when the duplicate ran out.
        let (mut e, mut h) = maps(
            &[("effect_regeneration", 5, 0), ("regeneration", 1, 100)],
            &[("regeneration", 1, 500)],
        );
        let mut applied = 0;
        let out =
            tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| applied += 1);
        assert_eq!(applied, 0);
        assert_eq!(e["regeneration"], (1, 499));
        assert!(h.is_empty());
        assert_eq!(out.expired[0].promoted, Some((1, 499)));

        // Promoted effect with one tick left expires on the
        // promotion tick and downgrades to the weaker duplicate:
        // one expiry entry, promoted is the duplicate's decayed
        // slot, and neither applies this tick.
        let (mut e, mut h) = maps(
            &[("effect_regeneration", 5, 0), ("regeneration", 0, 100)],
            &[("regeneration", 1, 1)],
        );
        let mut applied = 0;
        let out =
            tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| applied += 1);
        assert_eq!(applied, 0);
        assert_eq!(e["regeneration"], (0, 99));
        assert!(h.is_empty());
        assert_eq!(
            out.expired,
            [BedrockEffectExpiry {
                name: "regeneration".into(),
                promoted: Some((0, 99))
            }]
        );

        // A valid duplicate stronger than the hidden effect
        // keeps the active slot and its cadence apply; the
        // expired duplicate changes nothing observable.
        let (mut e, mut h) = maps(
            &[("effect_regeneration", 5, 0), ("regeneration", 2, 96)],
            &[("regeneration", 1, 500)],
        );
        let mut applied = Vec::new();
        let out = tick_bedrock_effects(&mut e, &mut h, 7, &mut |n, a| {
            applied.push((n.to_string(), a))
        });
        assert_eq!(applied, [("regeneration".into(), 2)]);
        assert_eq!(e["regeneration"], (2, 95));
        assert_eq!(h["regeneration"], (1, 499));
        assert!(out.expired.is_empty());
    }

    #[test]
    fn surviving_hidden_duplicate_wins_over_stronger_short_alias() {
        // The stronger hidden alias runs out behind the long
        // active slot and is dropped by the tick, so selecting
        // it discarded the weaker infinite duplicate with it:
        // both fallbacks were lost and nothing promoted at
        // expiry. The surviving duplicate takes the hidden slot.
        let (mut e, mut h) = maps(
            &[("speed", 2, 1000)],
            &[("effect_speed", 1, 10), ("speed", 0, -1)],
        );
        let out = tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| {});
        assert_eq!(e["speed"], (2, 999));
        assert_eq!(h["speed"], (0, -1));
        assert!(out.expired.is_empty());

        // End to end: a stronger hidden duplicate with exactly
        // the active slot's remaining duration decays to `0` on
        // the expiry tick and cannot promote, so the weaker
        // longer duplicate is the fallback that promotes.
        let (mut e, mut h) = maps(
            &[("speed", 2, 2)],
            &[("effect_speed", 1, 2), ("speed", 0, 500)],
        );
        tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| {});
        assert_eq!(e["speed"], (2, 1));
        assert_eq!(h["speed"], (0, 499));
        let out = tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| {});
        assert_eq!(e["speed"], (0, 498));
        assert!(h.is_empty());
        assert_eq!(
            out.expired,
            [BedrockEffectExpiry {
                name: "speed".into(),
                promoted: Some((0, 498))
            }]
        );

        // Expired slot: promotion spends one decay tick, so a
        // stronger 1-tick hidden duplicate decays to `0` and
        // the whole effect was removed instead of promoting
        // the weaker longer duplicate behind it. The promoted
        // effect still does not apply on the promotion tick.
        let (mut e, mut h) = maps(
            &[("regeneration", 5, 0)],
            &[("effect_regeneration", 1, 1), ("regeneration", 0, 500)],
        );
        let mut applied = 0;
        let out =
            tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| applied += 1);
        assert_eq!(applied, 0);
        assert_eq!(e["regeneration"], (0, 499));
        assert!(h.is_empty());
        assert_eq!(
            out.expired,
            [BedrockEffectExpiry {
                name: "regeneration".into(),
                promoted: Some((0, 499))
            }]
        );

        // A stronger duplicate that does survive to promotion
        // still wins over a weaker infinite one: it is the
        // fallback Horizon's chain promotes first.
        let (mut e, mut h) = maps(
            &[("speed", 2, 1000)],
            &[("effect_speed", 1, 2000), ("speed", 0, -1)],
        );
        tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| {});
        assert_eq!(e["speed"], (2, 999));
        assert_eq!(h["speed"], (1, 1999));

        // Expired + valid duplicates: the stronger hidden alias
        // outranks the valid duplicate, so it promotes at once —
        // but with one tick left it spends that tick suppressed
        // and expires, discarding the weaker longer duplicate
        // that also outranks the valid slot. The surviving
        // duplicate promotes instead; the valid duplicate parks
        // hidden and decays, and nothing applies this tick.
        let (mut e, mut h) = maps(
            &[("effect_regeneration", 5, 0), ("regeneration", 0, 100)],
            &[("effect_regeneration", 2, 1), ("regeneration", 1, 500)],
        );
        let mut applied = 0;
        let out =
            tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| applied += 1);
        assert_eq!(applied, 0);
        assert_eq!(e["regeneration"], (1, 499));
        assert_eq!(h["regeneration"], (0, 99));
        assert_eq!(
            out.expired,
            [BedrockEffectExpiry {
                name: "regeneration".into(),
                promoted: Some((1, 499))
            }]
        );

        // Same mixed seat, but neither hidden duplicate outranks
        // the valid slot: the stronger short one runs out behind
        // it, so the weaker longer survivor takes the hidden
        // slot and no expiry is reported for the expired alias.
        let (mut e, mut h) = maps(
            &[("effect_speed", 5, 0), ("speed", 3, 100)],
            &[("effect_speed", 2, 10), ("speed", 1, 500)],
        );
        let out = tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| {});
        assert_eq!(e["speed"], (3, 99));
        assert_eq!(h["speed"], (1, 499));
        assert!(out.expired.is_empty());

        // Hidden-only restore state: the stronger 1-tick alias
        // drops on this very tick, so the weaker longer
        // duplicate is the one that stays waiting.
        let (mut e, mut h) = maps(
            &[],
            &[("effect_speed", 2, 1), ("speed", 0, 500)],
        );
        tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| {});
        assert!(e.is_empty());
        assert_eq!(h["speed"], (0, 499));
        assert_eq!(h.len(), 1);
    }

    #[test]
    fn canonical_name_lowercase_fast_path_matches_slow_path() {
        // Already-lowercase (borrowed) and uppercase (owned) spellings
        // must resolve identically; foreign names keep exact spelling.
        assert_eq!(
            &*canonical_bedrock_effect_name("regeneration"),
            "regeneration"
        );
        assert_eq!(
            &*canonical_bedrock_effect_name("Regeneration"),
            "regeneration"
        );
        assert_eq!(
            &*canonical_bedrock_effect_name("minecraft:regen"),
            "regeneration"
        );
        assert_eq!(
            &*canonical_bedrock_effect_name("MINECRAFT:REGEN"),
            "regeneration"
        );
        assert_eq!(
            &*canonical_bedrock_effect_name("Custom:Speed"),
            "Custom:Speed"
        );
        assert_eq!(
            &*canonical_bedrock_effect_name("custom:speed"),
            "custom:speed"
        );
        // No-allocation contract: an already-canonical name, an
        // exact-spelling foreign name and a static alias target
        // borrow; only a stripped/lowercased non-alias identity
        // allocates. Returning an owned `String` unconditionally
        // allocated once per effect on every tick.
        assert!(matches!(
            canonical_bedrock_effect_name("regeneration"),
            std::borrow::Cow::Borrowed("regeneration")
        ));
        assert!(matches!(
            canonical_bedrock_effect_name("Custom:Speed"),
            std::borrow::Cow::Borrowed("Custom:Speed")
        ));
        assert!(matches!(
            canonical_bedrock_effect_name("minecraft:regen"),
            std::borrow::Cow::Borrowed("regeneration")
        ));
        assert!(matches!(
            canonical_bedrock_effect_name("effect_effect_regeneration"),
            std::borrow::Cow::Borrowed("effect_effect_regeneration")
        ));
        assert!(matches!(
            canonical_bedrock_effect_name("minecraft:speed"),
            std::borrow::Cow::Owned(ref name) if name == "speed"
        ));
        assert!(matches!(
            canonical_bedrock_effect_name("Speed"),
            std::borrow::Cow::Owned(ref name) if name == "speed"
        ));
    }

    #[test]
    fn infinite_duration_outranks_finite_i64_max() {
        // Ranking infinite as `i64::MAX` tied it with a finite
        // `i64::MAX` duration, so the equal-amplifier infinite
        // hidden effect was not "longer" than the valid
        // duplicate and never promoted over it, and no expiry
        // was reported for the expired duplicate.
        let (mut e, mut h) = maps(
            &[
                ("effect_regeneration", 5, 0),
                ("regeneration", 1, i64::MAX),
            ],
            &[("regeneration", 1, -1)],
        );
        let mut applied = 0;
        let out =
            tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| applied += 1);
        assert_eq!(applied, 0);
        assert_eq!(e["regeneration"], (1, -1));
        assert!(h.is_empty());
        assert_eq!(
            out.expired,
            [BedrockEffectExpiry {
                name: "regeneration".into(),
                promoted: Some((1, -1))
            }]
        );

        // Same tie in hidden-duplicate selection: the infinite
        // fallback must win deterministically, not whichever
        // duplicate HashMap iteration happened to visit first.
        let (mut e, mut h) = maps(
            &[("speed", 2, 1000)],
            &[("effect_speed", 1, i64::MAX), ("speed", 1, -1)],
        );
        tick_bedrock_effects(&mut e, &mut h, 7, &mut |_, _| {});
        assert_eq!(e["speed"], (2, 999));
        assert_eq!(h["speed"], (1, -1));
    }
}
