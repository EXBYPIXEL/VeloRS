//! Living entity status storage and add/replace/remove lifecycle ordering.
//!
//! Horizon `LivingEntity` effect-map body, harmonized for Bedrock: the key
//! `H` is the effect holder (a Bedrock effect-name `String` implements
//! `JavaKey`, matching the names the Bedrock `MobEffect` packet carries),
//! and every Java virtual dispatch (`canBeAffected`, `onEffectAdded`,
//! `onEffectUpdated`, `onEffectsRemoved`, `MobEffect.onEffectAdded`,
//! `MobEffect.onEffectStarted`, `level().isClientSide`) is an
//! [`EffectHooks`] callback the production caller supplies. This module is
//! the sole owner of add/merge/force-replace/remove ordering; callers must
//! not keep a parallel effect map.
use {
    crate::status_effect::EffectInstance,
    horizon_core::java_hash_map::{JavaHashMap, JavaKey},
};

pub struct ActiveEffects<H> {
    /// LivingEntity schedules effect synchronization from construction.
    pub dirty: bool,
    /// Native activeEffects is exposed by getActiveEffectsMap. Direct mutations
    /// bypass lifecycle notifications, but retain the map's iterator semantics.
    pub entries: JavaHashMap<H, EffectInstance<H>>,
}
impl<H: JavaKey> Default for ActiveEffects<H> {
    fn default() -> Self {
        Self {
            entries: JavaHashMap::default(),
            dirty: true,
        }
    }
}
pub trait EffectHooks<H: JavaKey + Clone> {
    type Error;
    type Source: Clone;
    type Level: Copy;
    fn can_be_affected(
        &mut self,
        storage: &mut ActiveEffects<H>,
        incoming: EffectInstance<H>,
    ) -> Result<bool, Self::Error>;
    fn on_added(
        &mut self,
        storage: &mut ActiveEffects<H>,
        incoming: EffectInstance<H>,
        source: Option<Self::Source>,
    ) -> Result<(), Self::Error>;
    fn on_updated(
        &mut self,
        storage: &mut ActiveEffects<H>,
        existing: EffectInstance<H>,
        reapply: bool,
        source: Option<Self::Source>,
    ) -> Result<(), Self::Error>;
    /// Concrete MobEffect.onEffectAdded dispatch, after the actor callback.
    fn effect_added(
        &mut self,
        storage: &mut ActiveEffects<H>,
        effect: H,
        amplifier: i32,
    ) -> Result<(), Self::Error>;
    fn effect_started(
        &mut self,
        storage: &mut ActiveEffects<H>,
        effect: H,
        amplifier: i32,
    ) -> Result<(), Self::Error>;
    fn level(&mut self, storage: &mut ActiveEffects<H>) -> Result<Self::Level, Self::Error>;
    fn is_client(
        &mut self,
        storage: &mut ActiveEffects<H>,
        level: Self::Level,
    ) -> Result<bool, Self::Error>;
    fn on_removed(
        &mut self,
        storage: &mut ActiveEffects<H>,
        effects: Vec<EffectInstance<H>>,
    ) -> Result<(), Self::Error>;
    fn get_effect(
        &mut self,
        storage: &mut ActiveEffects<H>,
        effect: H,
    ) -> Result<Option<EffectInstance<H>>, Self::Error> {
        Ok(storage.get(&effect))
    }
    /// Entity.isRemoved is a final field-based query.
    fn actor_removed(&self) -> bool;
}
impl<H: JavaKey + Clone> ActiveEffects<H> {
    pub fn get(&self, effect: &H) -> Option<EffectInstance<H>> {
        self.entries.get(effect).cloned()
    }
    pub fn has(&self, effect: &H) -> bool {
        self.entries.get(effect).is_some()
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    /// `getActiveEffects`: the live instances (shared identity, not copies)
    /// in Java map iteration order — the order effect sync packets
    /// observe. (`removeAllEffects` notifies from a fresh
    /// `new HashMap(source)` copy, whose bucket order can differ.)
    pub(crate) fn values(&self) -> Vec<EffectInstance<H>> {
        self.entries
            .entries()
            .map(|(_, instance)| instance.clone())
            .collect()
    }
    /// `addEffect(instance)` overload: no source entity.
    pub fn add_without_source<W: EffectHooks<H>>(
        &mut self,
        incoming: EffectInstance<H>,
        world: &mut W,
    ) -> Result<bool, W::Error> {
        self.add(incoming, None, world)
    }
    pub fn add<W: EffectHooks<H>>(
        &mut self,
        incoming: EffectInstance<H>,
        source: Option<W::Source>,
        world: &mut W,
    ) -> Result<bool, W::Error> {
        if !world.can_be_affected(self, incoming.clone())? {
            return Ok(false);
        }
        let key = incoming.read().effect.clone();
        let existing = self.get(&key);
        let mut changed = false;
        if let Some(existing) = existing {
            if existing.update(&incoming) {
                world.on_updated(self, existing, true, source)?;
                changed = true;
            }
        } else {
            self.entries.put(key, incoming.clone());
            world.on_added(self, incoming.clone(), source)?;
            changed = true;
            let data = incoming.read();
            let effect = data.effect.clone();
            let amplifier = data.details.amplifier;
            drop(data);
            world.effect_added(self, effect, amplifier)?;
        }
        let data = incoming.read();
        let effect = data.effect.clone();
        let amplifier = data.details.amplifier;
        drop(data);
        world.effect_started(self, effect, amplifier)?;
        Ok(changed)
    }
    pub(crate) fn force_add<W: EffectHooks<H>>(
        &mut self,
        incoming: EffectInstance<H>,
        source: Option<W::Source>,
        world: &mut W,
    ) -> Result<(), W::Error> {
        if !world.can_be_affected(self, incoming.clone())? {
            return Ok(());
        }
        let key = incoming.read().effect.clone();
        let previous = self.entries.put(key, incoming.clone());
        if let Some(previous) = previous {
            incoming.copy_blend_from(&previous);
            world.on_updated(self, incoming, true, source)?;
        } else {
            world.on_added(self, incoming, source)?;
        }
        Ok(())
    }
    pub(crate) fn remove_no_update(&mut self, effect: &H) -> Option<EffectInstance<H>> {
        self.entries.remove(effect)
    }
    pub fn remove<W: EffectHooks<H>>(
        &mut self,
        effect: &H,
        world: &mut W,
    ) -> Result<bool, W::Error> {
        if let Some(instance) = self.remove_no_update(effect) {
            world.on_removed(self, vec![instance])?;
            Ok(true)
        } else {
            Ok(false)
        }
    }
    pub fn remove_all<W: EffectHooks<H>>(&mut self, world: &mut W) -> Result<bool, W::Error> {
        let level = world.level(self)?;
        if world.is_client(self, level)? || self.entries.is_empty() {
            return Ok(false);
        }
        let previous = self.entries.copied();
        self.entries.clear();
        let values = previous.entries().map(|(_, v)| v.clone()).collect();
        world.on_removed(self, values)?;
        Ok(true)
    }
    pub(crate) fn blend_factor<W: EffectHooks<H>>(
        &mut self,
        effect: H,
        partial: f32,
        world: &mut W,
    ) -> Result<f32, W::Error> {
        let effect = world.get_effect(self, effect)?;
        Ok(effect.map_or(0.0, |e| e.blend_factor(partial, world.actor_removed())))
    }
}

// ---------------------------------------------------------------------------
// Bedrock harmonization (velors production adapter).
//
// Horizon's `LivingEntity` add/remove/remove-all lifecycle above is the
// sole owner of effect merge and removal ordering for Bedrock players.
// The Bedrock side keeps only its storage shape (`name -> (amplifier,
// ticks)` plus a single hidden slot, as persisted/synced by the Bedrock
// server) and the output side effects (absorption pool, max-health
// attribute refresh, MobEffect packets), which stay with the caller.
// The former duplicates are deleted: `src/player.rs` merged/removed/
// cleared by hand (via `status_effect::bedrock_merge` plus manual
// promotion), and `src/server.rs::apply_effect_player_visible` inserted
// straight into the map, bypassing the merge entirely (a weaker grant
// overwrote a stronger active effect, hidden state and amplifier
// clamping were skipped, instant effects were stored), while its
// `ClearEffects` arm drained the active map and left hidden effects,
// the absorption pool and health-boost behind.
//
// Harmonization notes (Java -> Bedrock):
// * Effect identity is the Bedrock name string; `String` is a `JavaKey`,
//   so `bedrock_clear_effects` notifies in the Java iteration order of
//   `removeAllEffects`' fresh `new HashMap(source)` copy of the rebuilt
//   storage (the Bedrock `HashMap` input has already lost application
//   order), the order MobEffect-remove packets go out in. The storage
//   is rebuilt in sorted-name order, as in the tick adapter: building
//   it by iterating the Bedrock `HashMap` made the within-bucket order
//   of same-bucket effects follow std `HashMap`'s randomized iteration
//   order, so the remove-packet order changed from run to run.
// * Durations are Bedrock `i64` ticks (`-1` infinite); Horizon
//   instances hold `i32`. The durations in play are rank-mapped to
//   small positive `i32`s (order-preserving, `-1` stays `-1`) so every
//   comparison `update` makes is exact at any magnitude, and surviving
//   entries map back to their original `i64` values.
// * The incoming amplifier is clamped to the Bedrock `0..=255` range.
//   Stored amplifiers are compared raw (restored state can bypass the
//   clamp), except a replaced effect pushed into the hidden slot and a
//   promoted hidden effect, which are clamped on store/promotion so a
//   corrupt amplifier cannot come back.
// * Bedrock storage has a single hidden slot, not Horizon's hidden
//   chain: reading back the active entry plus the first hidden entry
//   gives exactly the single-slot semantics (a weaker effect Horizon
//   would park deeper is dropped instead of evicting the stronger
//   hidden effect; likewise a stronger pre-existing hidden effect
//   is kept over the weaker replaced effect a stronger-but-shorter
//   grant pushes hidden). The one exception is a stronger hidden
//   effect that cannot outlive the active slot: hidden durations
//   decay behind the active effect and a hidden effect that runs
//   out there is dropped, never promoted, so keeping it over a
//   weaker fallback that does outlive the active slot loses both
//   on natural expiry (the tick adapter drops the dead hidden
//   effect, and the fallback was already refused). The surviving
//   fallback takes the slot instead; a stronger hidden effect
//   that outlives the active slot is still kept. A hidden-only entry (restore/direct-write state
//   Horizon cannot represent) is dropped by `bedrock_remove_effect`
//   so it cannot promote later as if never cleared; an expired
//   hidden-only entry drops silently (`None`), since it was never
//   active or visible and must not trigger a remove packet or an
//   absorption-pool wipe.
// * An expired restored entry (`0` / corrupt `< -1`) is not a merge
//   partner: `bedrock_add_effect` removes it first, promoting any
//   valid hidden effect exactly as tick expiry would. That promotion
//   changes the active slot inside the call, so when the grant itself
//   would otherwise report `StoredHidden` / `KeptExisting` (the
//   outcomes the caller sends no MobEffect packet for) the outcome
//   is upgraded to `Applied` with `refresh_absorption`, or the
//   client — which only ever saw the expired entry count down —
//   never learns the promoted effect is now active. The same
//   seating applies to a stronger hidden-only entry that cannot
//   outlive a fresh weaker grant: preserved behind the grant it
//   would decay there and never apply at all, so it is seated
//   first (amplifier clamped, as on promotion) and the grant
//   merges against it, parking hidden when longer. A stronger
//   hidden-only entry that does outlive the grant stays waiting
//   behind it and promotes afterwards, as before.
// * `refresh_absorption` mirrors the former caller behaviour: an
//   application that lands in (or reaffirms) the active slot refreshes
//   the absorption pool; one parked hidden or refused does not. The
//   caller applies it only for `absorption`, granting from
//   `active_amplifier` (the slot after the call), never the incoming
//   amplifier: an expiry promotion re-grants for the promoted slot,
//   which can be stronger than a grant that landed hidden/refused.
// * `ticks` is `-1` (infinite) or positive for a grant. The `0` /
//   corrupt `< -1` form is the Bedrock removal contract: it is
//   never stored as a live (already-expired) effect here — the
//   entry is removed through `bedrock_remove_effect` (promoting
//   any valid hidden effect) and reported `KeptExisting`, since
//   the incoming grant itself was not applied. Production callers
//   still guard that form first so they can emit the remove /
//   promoted-add packets and absorption side effects, and the
//   instant health/damage arms stay in the caller
//   (`Player::apply_effect`), as they need player fields.
// ---------------------------------------------------------------------------

use {crate::status_effect::Details, std::collections::HashMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedrockEffectOutcome {
    Applied,
    ReplacedStronger,
    Extended,
    StoredHidden,
    KeptExisting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BedrockEffectAdd {
    pub outcome: BedrockEffectOutcome,
    pub refresh_absorption: bool,
    /// Amplifier of the active slot after the call, clamped to the
    /// Bedrock `0..=255` range (the incoming amplifier when no
    /// active slot remains). The absorption pool must be granted
    /// from this value, not the incoming amplifier: when an
    /// expired active entry promotes a stronger hidden effect and
    /// the grant itself lands hidden or is refused, the promoted
    /// slot is what `refresh_absorption` re-grants for, and
    /// granting from the weaker incoming amplifier under-fills
    /// the pool.
    pub active_amplifier: i32,
}

/// Infallible Bedrock hooks: the lifecycle callbacks have no Bedrock
/// dispatch counterpart beyond the packets/attribute refreshes the
/// caller emits from the returned outcome; removals are recorded so
/// the caller can promote/notify in Horizon's order.
#[derive(Default)]
struct BedrockEffectHooks {
    removed: Vec<EffectInstance<String>>,
}
impl EffectHooks<String> for BedrockEffectHooks {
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
        _: EffectInstance<String>,
        _: bool,
        _: Option<()>,
    ) -> Result<(), Self::Error> {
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
        self.removed.extend(effects);
        Ok(())
    }
    fn actor_removed(&self) -> bool {
        false
    }
}

fn bedrock_instance(
    name: &str,
    amplifier: i32,
    duration: i32,
    hidden: Option<EffectInstance<String>>,
) -> EffectInstance<String> {
    let instance = EffectInstance::new(
        name.to_string(),
        Details {
            duration,
            amplifier,
            ambient: false,
            visible: true,
            show_icon: true,
        },
        hidden,
    );
    // `new` clamps the amplifier; stored values compare raw.
    instance.write().details.amplifier = amplifier;
    instance
}

/// Write one Bedrock slot back. The caller already fetched both
/// slots for the merge, so it knows whether the name is present:
/// a present slot updates in place (`HashMap::insert` with a fresh
/// owned key would allocate a `String` only to drop it), and an
/// absent slot inserts directly instead of paying a `get_mut`
/// miss probe first, which was the fresh-application path.
fn bedrock_write_slot(
    map: &mut HashMap<String, (i32, i64)>,
    name: &str,
    value: (i32, i64),
    present: bool,
) {
    if present {
        if let Some(slot) = map.get_mut(name) {
            *slot = value;
            return;
        }
    }
    map.insert(name.to_string(), value);
}

/// Add one timed Bedrock effect through Horizon's `addEffect` merge.
/// Storage is written back into the Bedrock maps; the caller performs
/// the absorption grant (when `refresh_absorption`) and sends the
/// MobEffect packet for outcomes that changed the active slot.
pub fn bedrock_add_effect(
    effects: &mut HashMap<String, (i32, i64)>,
    hidden_effects: &mut HashMap<String, (i32, i64)>,
    name: &str,
    amplifier: i32,
    ticks: i64,
) -> BedrockEffectAdd {
    let amplifier = amplifier.clamp(0, 255);
    // Removal contract: a `0` / corrupt `< -1` duration is a clear,
    // never a grant. Rank-mapping it would store an already-expired
    // effect as the active slot (and a corrupt negative duration
    // verbatim); remove through the lifecycle instead, promoting
    // any valid hidden effect exactly as `bedrock_remove_effect`
    // does. Callers that need the removed/promoted pair for
    // packets guard this form before calling (see notes above).
    if ticks == 0 || ticks < -1 {
        // The only active slot a removal can leave behind is the
        // promoted hidden effect (already clamped on promotion);
        // derive `active_amplifier` from that instead of probing
        // the map again for a slot whose state is already known.
        let active_amplifier = match bedrock_remove_effect(effects, hidden_effects, name) {
            Some((_, Some((amp, _)))) => amp.clamp(0, 255),
            _ => amplifier,
        };
        return BedrockEffectAdd {
            outcome: BedrockEffectOutcome::KeptExisting,
            refresh_absorption: false,
            active_amplifier,
        };
    }
    // An expired restored entry is not a merge partner: removing it
    // first promotes any valid hidden effect, exactly as the tick
    // expiry would, then the merge runs against live state only.
    let mut promoted_before_merge = false;
    if matches!(effects.get(name), Some((_, t)) if *t == 0 || *t < -1) {
        promoted_before_merge = matches!(
            bedrock_remove_effect(effects, hidden_effects, name),
            Some((_, Some(_)))
        );
    } else if matches!(hidden_effects.get(name), Some((_, t)) if *t == 0 || *t < -1) {
        hidden_effects.remove(name);
    }
    // A stronger hidden-only effect that cannot outlive the fresh
    // grant would decay behind it and never apply: seat it first
    // (amplifier clamped, as on promotion), then merge the grant
    // against it — a weaker longer grant parks hidden behind it,
    // an equal-duration one is refused. A stronger hidden effect
    // that outlives the grant stays waiting behind it instead.
    // Fetch both slots once and reuse the pair for the seating
    // check below: probing `contains_key` and then `get` again
    // for the same name hashed it up to two extra times on every
    // grant. The seating branch updates the fetched pair to
    // exactly the post-seating state the old re-fetch observed.
    let mut current = effects.get(name).copied();
    let mut hidden = hidden_effects.get(name).copied();
    if current.is_none() {
        if let Some((hidden_amp, hidden_ticks)) = hidden {
            let grant_covers_hidden =
                ticks == -1 || (hidden_ticks != -1 && ticks >= hidden_ticks);
            if hidden_amp > amplifier && grant_covers_hidden {
                hidden_effects.remove(name);
                let seated = (hidden_amp.clamp(0, 255), hidden_ticks);
                effects.insert(name.to_string(), seated);
                current = Some(seated);
                hidden = None;
                promoted_before_merge = true;
            }
        }
    }
    // Rank-map finite durations order-preservingly; -1 stays -1.
    // At most three durations take part (grant, active, hidden), so
    // the sorted/deduped rank table lives on the stack instead of
    // allocating a `Vec` on every grant.
    let mut finite = [0i64; 3];
    let mut finite_len = 0;
    for duration in [Some(ticks), current.map(|(_, t)| t), hidden.map(|(_, t)| t)]
        .into_iter()
        .flatten()
    {
        if duration != -1 {
            finite[finite_len] = duration;
            finite_len += 1;
        }
    }
    finite[..finite_len].sort_unstable();
    let mut unique = 0;
    for i in 0..finite_len {
        if unique == 0 || finite[i] != finite[unique - 1] {
            finite[unique] = finite[i];
            unique += 1;
        }
    }
    let finite = &finite[..unique];
    let rank = |t: i64| -> i32 {
        if t == -1 {
            -1
        } else {
            finite.iter().position(|v| *v == t).unwrap() as i32 + 1
        }
    };
    let unrank = |r: i32| -> i64 {
        if r == -1 {
            -1
        } else {
            finite[(r - 1) as usize]
        }
    };
    let mut storage = ActiveEffects::<String>::default();
    if let Some((cur_amp, cur_ticks)) = current {
        let hidden_instance =
            hidden.map(|(amp, t)| bedrock_instance(name, amp, rank(t), None));
        storage.entries.put(
            name.to_string(),
            bedrock_instance(name, cur_amp, rank(cur_ticks), hidden_instance),
        );
    }
    let incoming = bedrock_instance(name, amplifier, rank(ticks), None);
    let mut hooks = BedrockEffectHooks::default();
    let _ = storage.add_without_source(incoming, &mut hooks);
    // The rebuilt storage holds exactly this one effect, so read it
    // back through the iterator instead of allocating an owned key
    // and hash-probing for it on every grant. Borrow the instance
    // for the readback: the extracted slots are `Copy` tuples, so
    // cloning the instance handle only to read through it paid a
    // refcount round-trip on every grant.
    let stored = storage
        .entries
        .entries()
        .next()
        .map(|(_, instance)| instance)
        .expect("addEffect always leaves the effect stored");
    let (active, mut new_hidden) = {
        let data = stored.read();
        (
            (data.details.amplifier, unrank(data.details.duration)),
            data.hidden.as_ref().map(|h| {
                let h = h.read();
                (h.details.amplifier, unrank(h.details.duration))
            }),
        )
    };
    if current.is_none() {
        // No active slot was merged against: a waiting hidden effect
        // is preserved untouched behind the fresh application.
        new_hidden = hidden;
    }
    let longer = |a: i64, b: i64| (a == -1 && b != -1) || (a != -1 && b != -1 && a > b);
    // A stronger hidden effect whose remaining duration does not
    // outlive the active slot decays to nothing behind it and is
    // dropped by the tick, never promoted; Horizon's chain would
    // still promote this weaker, longer grant after it. Refusing
    // the grant here (it parks deeper in the chain, which the
    // single slot drops) lost both effects on natural expiry, so
    // the surviving grant takes the hidden slot. A stronger
    // hidden effect that outlives the active slot is kept, as
    // before, and a grant that does not outlive the active slot
    // itself gains nothing by evicting it. An infinite active
    // slot is the same shape: a finite stronger hidden effect
    // dies behind it and never promotes, and only an infinite
    // weaker grant survives there to take the slot — a finite
    // grant dies behind it too and does not evict.
    if let (Some((cur_amp, cur_ticks)), Some(prev)) = (current, hidden) {
        if amplifier < cur_amp
            && new_hidden == hidden
            && prev.0 > amplifier
            && prev.1 > 0
            && (cur_ticks == -1 || prev.1 <= cur_ticks)
            && (ticks == -1 || longer(ticks, cur_ticks))
        {
            new_hidden = Some((amplifier, ticks));
        }
    }
    let (mut outcome, mut refresh_absorption) = match current {
        None => (BedrockEffectOutcome::Applied, true),
        Some((cur_amp, cur_ticks)) if amplifier > cur_amp => {
            if longer(cur_ticks, ticks) {
                // The replaced effect is pushed hidden, clamped on
                // store — unless the pre-existing hidden effect is
                // the better fallback (stronger, or equal amplifier
                // and longer) and outlives the incoming grant:
                // Horizon's chain keeps it behind the replaced
                // effect, but the single Bedrock slot must not let
                // the weaker replaced effect evict it. A stronger
                // hidden effect that runs out behind the incoming
                // grant is dropped by the tick, never promoted, so
                // keeping it over the replaced effect (which does
                // outlive the grant) lost both on natural expiry.
                let replaced_amp = cur_amp.clamp(0, 255);
                match hidden {
                    Some(prev)
                        if (prev.0 > replaced_amp
                            || (prev.0 == replaced_amp && longer(prev.1, cur_ticks)))
                            && longer(prev.1, ticks) =>
                    {
                        new_hidden = Some(prev);
                    }
                    _ => {
                        if let Some(h) = &mut new_hidden {
                            h.0 = h.0.clamp(0, 255);
                        }
                    }
                }
            }
            (BedrockEffectOutcome::ReplacedStronger, true)
        }
        Some((cur_amp, cur_ticks)) if amplifier == cur_amp => {
            if longer(ticks, cur_ticks) {
                (BedrockEffectOutcome::Extended, true)
            } else {
                (BedrockEffectOutcome::KeptExisting, true)
            }
        }
        Some(_) if new_hidden != hidden => (BedrockEffectOutcome::StoredHidden, false),
        Some(_) => (BedrockEffectOutcome::KeptExisting, false),
    };
    if promoted_before_merge
        && matches!(
            outcome,
            BedrockEffectOutcome::StoredHidden | BedrockEffectOutcome::KeptExisting
        )
    {
        // The pre-merge promotion already changed the active slot; the
        // grant landing hidden / refused must not suppress the
        // caller's MobEffect-add packet for the promoted values
        // (it reads them back from the stored active slot), nor the
        // absorption re-grant for the promoted slot.
        outcome = BedrockEffectOutcome::Applied;
        refresh_absorption = true;
    }
    // Slot presence is exactly what the fetched pair says: the
    // expired-entry removal and the stronger-hidden-only seating
    // above both update the pair to the post-step map state, and
    // the merge itself runs on the rebuilt storage, never on
    // these maps. So write back without re-probing for presence,
    // and skip the hidden removal probe when no hidden slot
    // exists to remove (the common grant).
    bedrock_write_slot(effects, name, active, current.is_some());
    match new_hidden {
        Some(h) => bedrock_write_slot(hidden_effects, name, h, hidden.is_some()),
        None => {
            if hidden.is_some() {
                hidden_effects.remove(name);
            }
        }
    }
    BedrockEffectAdd {
        outcome,
        refresh_absorption,
        active_amplifier: active.0.clamp(0, 255),
    }
}

/// Remove one Bedrock effect through Horizon's `removeEffect`,
/// promoting any valid hidden effect into the active slot. Returns
/// `(removed, promoted)`; the caller performs the absorption /
/// max-health side effects and sends remove (+ promoted add) packets.
pub fn bedrock_remove_effect(
    effects: &mut HashMap<String, (i32, i64)>,
    hidden_effects: &mut HashMap<String, (i32, i64)>,
    name: &str,
) -> Option<((i32, i64), Option<(i32, i64)>)> {
    let active = effects.get(name).copied();
    let hidden = hidden_effects.get(name).copied();
    if active.is_none() {
        // No active slot means the rebuilt storage below would be
        // empty and `remove` could only report `false`, falling
        // through to the hidden-only handling. Take that path
        // directly instead of building the Java map, two instances
        // and an owned key on every absent/hidden-only removal
        // (the common `/effect clear <absent>` probe). Semantics
        // are the hidden-only branch's, unchanged: a valid hidden
        // entry counts as removed, an expired one drops silently,
        // and no entry at all is `None` without a second probe.
        let hidden = hidden?;
        hidden_effects.remove(name);
        return (hidden.1 == -1 || hidden.1 > 0).then_some((hidden, None));
    }
    // Only validity (-1 infinite / positive / expired) needs to reach
    // the instance; exact `i64` durations stay in the Bedrock maps.
    let validity = |t: i64| if t == -1 { -1 } else if t > 0 { 1 } else { 0 };
    let mut storage = ActiveEffects::<String>::default();
    if let Some((amp, ticks)) = active {
        let hidden_instance =
            hidden.map(|(h_amp, h_ticks)| bedrock_instance(name, h_amp, validity(h_ticks), None));
        storage.entries.put(
            name.to_string(),
            bedrock_instance(name, amp, validity(ticks), hidden_instance),
        );
    }
    let mut hooks = BedrockEffectHooks::default();
    let removed = storage
        .remove(&name.to_string(), &mut hooks)
        .unwrap_or(false);
    if !removed {
        // Hidden-only state (restored, or the active slot was cleared
        // by a direct write): still drop it, or it promotes later as
        // if never cleared. An already-expired hidden entry is dead
        // state the add/tick paths drop silently; reporting it as a
        // removal made the caller zero the absorption pool and send
        // a MobEffect-remove packet for an effect the client never
        // had, so only a valid hidden entry counts as removed.
        let hidden = hidden_effects.remove(name)?;
        return (hidden.1 == -1 || hidden.1 > 0).then_some((hidden, None));
    }
    let instance = hooks.removed.into_iter().next()?;
    // An expired hidden effect (0 / corrupt < -1) never promotes;
    // -1 is infinite and does. Promoted amplifier is clamped like
    // the incoming one: restored state bypassed that clamp.
    let promoted = instance.read().hidden.as_ref().and_then(|h| {
        let h = h.read();
        (h.details.duration == -1 || h.details.duration > 0)
            .then(|| (h.details.amplifier.clamp(0, 255), hidden.map(|(_, t)| t).unwrap_or(0)))
    });
    // Presence is already known from the fetched pair: the hidden
    // slot needs removing only when it exists, and a promoted
    // effect takes over the active slot that is still in the map,
    // so update it in place instead of remove + insert (a second
    // hash probe plus an owned key allocated only to replace the
    // identical key just removed).
    if hidden.is_some() {
        hidden_effects.remove(name);
    }
    match promoted {
        Some(promoted) => match effects.get_mut(name) {
            Some(slot) => *slot = promoted,
            None => {
                effects.insert(name.to_string(), promoted);
            }
        },
        None => {
            effects.remove(name);
        }
    }
    Some((active?, promoted))
}

/// Clear every Bedrock effect (milk / respawn) through Horizon's
/// `removeAllEffects`. Returns the removed active names in the
/// Java iteration order of that method's `new HashMap(source)` copy
/// of the rebuilt storage, so the caller can
/// send MobEffect-remove packets; the Bedrock input is a `HashMap`,
/// so no original application order survives to preserve. Hidden
/// state is cleared too, never left to promote afterwards.
pub fn bedrock_clear_effects(
    effects: &mut HashMap<String, (i32, i64)>,
    hidden_effects: &mut HashMap<String, (i32, i64)>,
) -> Vec<String> {
    if effects.is_empty() {
        // `removeAllEffects` on an empty store notifies nobody;
        // hidden state still drops so it cannot promote later.
        // Skip building the storage/hooks and the sorted name
        // table for this no-op clear (milk/respawn with nothing
        // active is the common case).
        hidden_effects.clear();
        return Vec::new();
    }
    let mut storage = ActiveEffects::<String>::default();
    // Insert in sorted-name order: the Bedrock map has already lost
    // Horizon's insertion history, and iterating it directly made
    // the Java map's within-bucket (bin) order — hence the
    // MobEffect-remove packet order for same-bucket effects —
    // follow std HashMap's randomized iteration order, changing
    // from run to run. Sorted insertion keeps the documented Java
    // bucket order deterministic (as the tick adapter does).
    // Collect name/value pairs and sort those: collecting only
    // the names and indexing `effects[name]` per entry hashed
    // every name a second time to recover a value iteration
    // already had. Keys are unique, so the sorted order (hence
    // the Java bin order) is unchanged.
    let mut entries: Vec<(&String, &(i32, i64))> = effects.iter().collect();
    entries.sort_unstable_by(|a, b| a.0.cmp(b.0));
    for (name, &(amp, ticks)) in entries {
        let duration = ticks.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        storage
            .entries
            .put(name.clone(), bedrock_instance(name, amp, duration, None));
    }
    let mut hooks = BedrockEffectHooks::default();
    let _ = storage.remove_all(&mut hooks);
    effects.clear();
    hidden_effects.clear();
    hooks
        .removed
        .iter()
        .map(|e| e.read().effect.clone())
        .collect()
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
    fn bedrock_add_merges_through_horizon_lifecycle() {
        let (mut e, mut h) = maps(&[], &[]);
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 1, 100);
        assert_eq!(add.outcome, BedrockEffectOutcome::Applied);
        assert!(add.refresh_absorption);
        // Weaker but longer parks hidden; the stronger active slot and
        // its packet values are never overwritten by the weaker grant.
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 0, 500);
        assert_eq!(add.outcome, BedrockEffectOutcome::StoredHidden);
        assert!(!add.refresh_absorption);
        assert_eq!(e["speed"], (1, 100));
        assert_eq!(h["speed"], (0, 500));
        // Equal amplifier extends only when longer.
        assert_eq!(
            bedrock_add_effect(&mut e, &mut h, "speed", 1, 50).outcome,
            BedrockEffectOutcome::KeptExisting
        );
        assert_eq!(
            bedrock_add_effect(&mut e, &mut h, "speed", 1, 999).outcome,
            BedrockEffectOutcome::Extended
        );
        assert_eq!(e["speed"], (1, 999));
        // Stronger but shorter replaces and pushes the replaced
        // effect hidden, clamped, evicting the weaker hidden slot.
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 300, 10);
        assert_eq!(add.outcome, BedrockEffectOutcome::ReplacedStronger);
        assert_eq!(e["speed"], (255, 10));
        assert_eq!(h["speed"], (1, 999));
        // Infinite and past-i32 durations compare exactly.
        let big = i64::from(i32::MAX) + 10;
        let (mut e, mut h) = maps(&[("speed", 0, -1)], &[]);
        assert_eq!(
            bedrock_add_effect(&mut e, &mut h, "speed", 0, big).outcome,
            BedrockEffectOutcome::KeptExisting
        );
        assert_eq!(e["speed"], (0, -1));
        assert_eq!(
            bedrock_add_effect(&mut e, &mut h, "speed", 1, big).outcome,
            BedrockEffectOutcome::ReplacedStronger
        );
        assert_eq!(e["speed"], (1, big));
        assert_eq!(h["speed"], (0, -1));
        // Expired restored active entry promotes hidden first, then
        // the fresh grant merges against the promoted effect. The
        // promotion changed the active slot inside the call, so the
        // outcome is `Applied` (caller sends the MobEffect-add for
        // the promoted values), not the packet-less `KeptExisting`
        // the equal-amplifier shorter grant alone would report.
        let (mut e, mut h) = maps(&[("speed", 2, 0)], &[("speed", 0, 50)]);
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 0, 10);
        assert_eq!(add.outcome, BedrockEffectOutcome::Applied);
        assert!(add.refresh_absorption);
        assert_eq!(e["speed"], (0, 50));
        assert!(h.is_empty());
        // Same promotion, weaker grant: parked hidden behind the
        // promoted effect or refused outright, the promoted active
        // slot still has to reach the client.
        let (mut e, mut h) = maps(&[("speed", 2, 0)], &[("speed", 1, 50)]);
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 0, 500);
        assert_eq!(add.outcome, BedrockEffectOutcome::Applied);
        assert!(add.refresh_absorption);
        assert_eq!(e["speed"], (1, 50));
        assert_eq!(h["speed"], (0, 500));
        let (mut e, mut h) = maps(&[("speed", 2, -5)], &[("speed", 1, 50)]);
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 0, 10);
        assert_eq!(add.outcome, BedrockEffectOutcome::Applied);
        assert!(add.refresh_absorption);
        assert_eq!(e["speed"], (1, 50));
        assert!(h.is_empty());
        // Removal contract: `0` / corrupt `< -1` ticks never store
        // an already-expired effect; they remove the active entry
        // and promote the hidden one, and store nothing when there
        // is no entry to remove.
        let (mut e, mut h) = maps(&[("speed", 1, 100)], &[("speed", 0, 500)]);
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 2, 0);
        assert_eq!(add.outcome, BedrockEffectOutcome::KeptExisting);
        assert!(!add.refresh_absorption);
        assert_eq!(e["speed"], (0, 500));
        assert!(h.is_empty());
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 2, -5);
        assert_eq!(add.outcome, BedrockEffectOutcome::KeptExisting);
        assert!(e.is_empty() && h.is_empty());
        let (mut e, mut h) = maps(&[], &[("speed", 0, 500)]);
        bedrock_add_effect(&mut e, &mut h, "speed", 2, 0);
        assert!(e.is_empty() && h.is_empty());
        // A stronger pre-existing hidden effect (preserved behind a
        // weaker fresh application) is not evicted by the weaker
        // replaced effect a stronger-but-shorter grant pushes
        // hidden: the single slot keeps the better fallback, and
        // it is the one that promotes on removal.
        let (mut e, mut h) = maps(&[], &[("speed", 5, 500)]);
        assert_eq!(
            bedrock_add_effect(&mut e, &mut h, "speed", 0, 100).outcome,
            BedrockEffectOutcome::Applied
        );
        assert_eq!(h["speed"], (5, 500));
        assert_eq!(
            bedrock_add_effect(&mut e, &mut h, "speed", 2, 10).outcome,
            BedrockEffectOutcome::ReplacedStronger
        );
        assert_eq!(e["speed"], (2, 10));
        assert_eq!(h["speed"], (5, 500));
        assert_eq!(
            bedrock_remove_effect(&mut e, &mut h, "speed"),
            Some(((2, 10), Some((5, 500))))
        );
        // Equal amplifier: the longer hidden fallback wins too.
        let (mut e, mut h) = maps(&[("speed", 1, 100)], &[("speed", 1, 500)]);
        bedrock_add_effect(&mut e, &mut h, "speed", 2, 10);
        assert_eq!(e["speed"], (2, 10));
        assert_eq!(h["speed"], (1, 500));
    }

    #[test]
    fn bedrock_add_rank_mapping_round_trips_exact_durations() {
        // The rank table is a stack array of at most the grant,
        // active and hidden durations; every shape (distinct,
        // duplicated, all-equal, infinite-mixed, and no finite
        // duration at all) must map back to the exact `i64`
        // values, including past-`i32` magnitudes.
        let big = (i64::from(i32::MAX) + 1) * 2;
        // Three distinct finite durations, unsorted on input:
        // the stronger shorter grant pushes the big active
        // duration hidden verbatim.
        let (mut e, mut h) = maps(&[("speed", 1, big)], &[("speed", 0, 50)]);
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 2, 100);
        assert_eq!(add.outcome, BedrockEffectOutcome::ReplacedStronger);
        assert_eq!(e["speed"], (2, 100));
        assert_eq!(h["speed"], (1, big));
        // Duplicated finite durations dedup to one rank.
        let (mut e, mut h) = maps(&[("speed", 1, 100)], &[("speed", 0, 100)]);
        bedrock_add_effect(&mut e, &mut h, "speed", 2, 50);
        assert_eq!(e["speed"], (2, 50));
        assert_eq!(h["speed"], (1, 100));
        // All three finite durations equal: single-entry table,
        // stronger grant replaces and the hidden slot survives.
        let (mut e, mut h) = maps(&[("speed", 1, 100)], &[("speed", 0, 100)]);
        bedrock_add_effect(&mut e, &mut h, "speed", 2, 100);
        assert_eq!(e["speed"], (2, 100));
        assert_eq!(h["speed"], (0, 100));
        // Infinite active duration is excluded from the table
        // and round-trips as `-1` through the hidden slot.
        let (mut e, mut h) = maps(&[("speed", 1, -1)], &[("speed", 0, 100)]);
        bedrock_add_effect(&mut e, &mut h, "speed", 2, 50);
        assert_eq!(e["speed"], (2, 50));
        assert_eq!(h["speed"], (1, -1));
        // Infinite grant against two finite durations.
        let (mut e, mut h) = maps(&[("speed", 2, 100)], &[("speed", 1, 50)]);
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 0, -1);
        assert_eq!(add.outcome, BedrockEffectOutcome::StoredHidden);
        assert_eq!(e["speed"], (2, 100));
        assert_eq!(h["speed"], (0, -1));
        // No finite duration at all: the empty table must not
        // be indexed, and the weaker infinite grant is refused.
        let (mut e, mut h) = maps(&[("speed", 2, -1)], &[("speed", 1, -1)]);
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 0, -1);
        assert_eq!(add.outcome, BedrockEffectOutcome::KeptExisting);
        assert_eq!(e["speed"], (2, -1));
        assert_eq!(h["speed"], (1, -1));
        // Only the grant's finite duration is in the table.
        let (mut e, mut h) = maps(&[], &[]);
        bedrock_add_effect(&mut e, &mut h, "speed", 0, big);
        assert_eq!(e["speed"], (0, big));
        assert!(h.is_empty());
    }

    #[test]
    fn bedrock_add_dead_stronger_hidden_does_not_lose_surviving_fallback() {
        // Hidden durations decay behind the active effect and a
        // hidden effect that runs out there is dropped, never
        // promoted. A stronger hidden effect that cannot outlive
        // the active slot must not refuse a weaker grant that
        // does: keeping it lost both on natural expiry.
        let (mut e, mut h) = maps(&[("speed", 2, 100)], &[("speed", 1, 50)]);
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 0, 500);
        assert_eq!(add.outcome, BedrockEffectOutcome::StoredHidden);
        assert!(!add.refresh_absorption);
        assert_eq!(e["speed"], (2, 100));
        assert_eq!(h["speed"], (0, 500));
        // Boundary: hidden running out exactly with the active
        // slot, and an infinite weaker grant, behave the same.
        let (mut e, mut h) = maps(&[("speed", 2, 100)], &[("speed", 1, 100)]);
        assert_eq!(
            bedrock_add_effect(&mut e, &mut h, "speed", 0, -1).outcome,
            BedrockEffectOutcome::StoredHidden
        );
        assert_eq!(h["speed"], (0, -1));
        // A stronger hidden effect that outlives the active slot
        // is still kept over the weaker longer grant.
        let (mut e, mut h) = maps(&[("speed", 2, 100)], &[("speed", 1, 500)]);
        assert_eq!(
            bedrock_add_effect(&mut e, &mut h, "speed", 0, 600).outcome,
            BedrockEffectOutcome::KeptExisting
        );
        assert_eq!(h["speed"], (1, 500));
        // A weaker grant that does not outlive the active slot
        // gains nothing by evicting the stronger hidden effect.
        let (mut e, mut h) = maps(&[("speed", 2, 100)], &[("speed", 1, 50)]);
        assert_eq!(
            bedrock_add_effect(&mut e, &mut h, "speed", 0, 90).outcome,
            BedrockEffectOutcome::KeptExisting
        );
        assert_eq!(h["speed"], (1, 50));
        // Stronger-but-shorter grant: a stronger pre-existing
        // hidden effect that runs out behind the incoming grant
        // must not evict the replaced effect, which outlives it.
        let (mut e, mut h) = maps(&[("speed", 1, 1000)], &[("speed", 5, 5)]);
        assert_eq!(
            bedrock_add_effect(&mut e, &mut h, "speed", 2, 10).outcome,
            BedrockEffectOutcome::ReplacedStronger
        );
        assert_eq!(e["speed"], (2, 10));
        assert_eq!(h["speed"], (1, 1000));
        // Boundary: hidden running out exactly with the grant.
        let (mut e, mut h) = maps(&[("speed", 1, 1000)], &[("speed", 5, 10)]);
        bedrock_add_effect(&mut e, &mut h, "speed", 2, 10);
        assert_eq!(h["speed"], (1, 1000));
        // Infinite active slot: a finite stronger hidden effect
        // dies behind it and never promotes, so a weaker infinite
        // grant — the only fallback that survives there — takes
        // the slot instead of being refused.
        let (mut e, mut h) = maps(&[("speed", 2, -1)], &[("speed", 1, 50)]);
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 0, -1);
        assert_eq!(add.outcome, BedrockEffectOutcome::StoredHidden);
        assert!(!add.refresh_absorption);
        assert_eq!(e["speed"], (2, -1));
        assert_eq!(h["speed"], (0, -1));
        // A finite weaker grant dies behind the infinite active
        // slot too, so the stronger finite hidden effect (which
        // promotes on a prompt removal) is kept over it; an
        // infinite stronger hidden effect survives there as well
        // and is kept over the weaker infinite grant.
        let (mut e, mut h) = maps(&[("speed", 2, -1)], &[("speed", 1, 50)]);
        assert_eq!(
            bedrock_add_effect(&mut e, &mut h, "speed", 0, 500).outcome,
            BedrockEffectOutcome::KeptExisting
        );
        assert_eq!(h["speed"], (1, 50));
        let (mut e, mut h) = maps(&[("speed", 2, -1)], &[("speed", 1, -1)]);
        assert_eq!(
            bedrock_add_effect(&mut e, &mut h, "speed", 0, -1).outcome,
            BedrockEffectOutcome::KeptExisting
        );
        assert_eq!(h["speed"], (1, -1));
    }

    #[test]
    fn bedrock_add_seats_stronger_hidden_only_that_cannot_outlive_grant() {
        // Hidden-only state (restore/direct-write) has no active
        // entry to promote over. Preserving a stronger waiting
        // effect behind a fresh weaker grant that covers its whole
        // remaining duration let it decay there and never apply;
        // it is seated first and the grant parks hidden behind it,
        // exactly as over an expired entry's promotion. The
        // outcome is `Applied` so the caller packetizes the seated
        // values it reads back from the active slot.
        let (mut e, mut h) = maps(&[], &[("speed", 5, 50)]);
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 0, 500);
        assert_eq!(add.outcome, BedrockEffectOutcome::Applied);
        assert!(add.refresh_absorption);
        assert_eq!(add.active_amplifier, 5);
        assert_eq!(e["speed"], (5, 50));
        assert_eq!(h["speed"], (0, 500));
        // Equal duration: the stronger waiting effect applies for
        // the whole span and the weaker grant is refused, instead
        // of the weaker grant applying while the stronger effect
        // runs out behind it on the same tick.
        let (mut e, mut h) = maps(&[], &[("speed", 5, 100)]);
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 0, 100);
        assert_eq!(add.outcome, BedrockEffectOutcome::Applied);
        assert_eq!(e["speed"], (5, 100));
        assert!(h.is_empty());
        // Infinite grant seats the finite stronger effect and
        // parks behind it; an infinite stronger waiting effect
        // seats over an infinite weaker grant.
        let (mut e, mut h) = maps(&[], &[("speed", 5, 50)]);
        bedrock_add_effect(&mut e, &mut h, "speed", 0, -1);
        assert_eq!(e["speed"], (5, 50));
        assert_eq!(h["speed"], (0, -1));
        let (mut e, mut h) = maps(&[], &[("speed", 5, -1)]);
        bedrock_add_effect(&mut e, &mut h, "speed", 0, -1);
        assert_eq!(e["speed"], (5, -1));
        assert!(h.is_empty());
        // A corrupt waiting amplifier is clamped on seating, as
        // on promotion.
        let (mut e, mut h) = maps(&[], &[("speed", 300, 50)]);
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 0, 500);
        assert_eq!(add.active_amplifier, 255);
        assert_eq!(e["speed"], (255, 50));
        assert_eq!(h["speed"], (0, 500));
        // A stronger waiting effect that outlives the grant stays
        // behind it and promotes afterwards, as before; so does
        // an infinite one behind a finite grant.
        let (mut e, mut h) = maps(&[], &[("speed", 5, 500)]);
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 0, 100);
        assert_eq!(add.outcome, BedrockEffectOutcome::Applied);
        assert_eq!(e["speed"], (0, 100));
        assert_eq!(h["speed"], (5, 500));
        let (mut e, mut h) = maps(&[], &[("speed", 5, -1)]);
        bedrock_add_effect(&mut e, &mut h, "speed", 0, 100);
        assert_eq!(e["speed"], (0, 100));
        assert_eq!(h["speed"], (5, -1));
    }

    #[test]
    fn bedrock_add_reports_active_amplifier_for_absorption_grant() {
        // Expiry promotion + weaker grant parked hidden: the
        // absorption re-grant is for the promoted slot (amp 1),
        // so `active_amplifier` must not be the incoming amp 0 —
        // granting the pool from the incoming value under-fills it.
        let (mut e, mut h) = maps(&[("absorption", 2, 0)], &[("absorption", 1, 50)]);
        let add = bedrock_add_effect(&mut e, &mut h, "absorption", 0, 500);
        assert_eq!(add.outcome, BedrockEffectOutcome::Applied);
        assert!(add.refresh_absorption);
        assert_eq!(add.active_amplifier, 1);
        assert_eq!(e["absorption"], (1, 50));
        assert_eq!(h["absorption"], (0, 500));
        // Same promotion, weaker grant refused outright.
        let (mut e, mut h) = maps(&[("absorption", 2, 0)], &[("absorption", 1, 50)]);
        let add = bedrock_add_effect(&mut e, &mut h, "absorption", 0, 10);
        assert_eq!(add.outcome, BedrockEffectOutcome::Applied);
        assert!(add.refresh_absorption);
        assert_eq!(add.active_amplifier, 1);
        // Ordinary applications report the slot they landed in,
        // clamped; the removal contract reports the promoted slot.
        let (mut e, mut h) = maps(&[], &[]);
        let add = bedrock_add_effect(&mut e, &mut h, "absorption", 300, 100);
        assert_eq!(add.active_amplifier, 255);
        let (mut e, mut h) = maps(&[("absorption", 2, 100)], &[("absorption", 1, 500)]);
        let add = bedrock_add_effect(&mut e, &mut h, "absorption", 0, 0);
        assert!(!add.refresh_absorption);
        assert_eq!(add.active_amplifier, 1);
        assert_eq!(e["absorption"], (1, 500));
    }

    #[test]
    fn bedrock_remove_promotes_and_clear_drops_hidden() {
        let (mut e, mut h) = maps(&[("speed", 1, 100)], &[("speed", 0, 500)]);
        assert_eq!(
            bedrock_remove_effect(&mut e, &mut h, "speed"),
            Some(((1, 100), Some((0, 500))))
        );
        assert_eq!(e["speed"], (0, 500));
        assert!(h.is_empty());
        // Expired hidden never promotes; hidden-only state is dropped.
        let (mut e, mut h) = maps(&[("speed", 1, 100)], &[("speed", 0, 0)]);
        assert_eq!(
            bedrock_remove_effect(&mut e, &mut h, "speed"),
            Some(((1, 100), None))
        );
        let (mut e, mut h) = maps(&[], &[("speed", 0, 500)]);
        assert_eq!(
            bedrock_remove_effect(&mut e, &mut h, "speed"),
            Some(((0, 500), None))
        );
        assert!(h.is_empty());
        assert_eq!(bedrock_remove_effect(&mut e, &mut h, "speed"), None);
        // Expired hidden-only state is dropped silently, not
        // reported as a removal: it was never active or visible,
        // so no remove packet / absorption wipe may follow it.
        for ticks in [0, -5] {
            let (mut e, mut h) = maps(&[], &[("absorption", 0, ticks)]);
            assert_eq!(bedrock_remove_effect(&mut e, &mut h, "absorption"), None);
            assert!(e.is_empty() && h.is_empty());
        }
        // Clear returns every active name and drops hidden state.
        let (mut e, mut h) = maps(
            &[("speed", 0, 100), ("jump_boost", 0, 100)],
            &[("speed", 0, 500), ("poison", 0, 500)],
        );
        let mut names = bedrock_clear_effects(&mut e, &mut h);
        names.sort();
        assert_eq!(names, ["jump_boost", "speed"]);
        assert!(e.is_empty() && h.is_empty());
    }

    #[test]
    fn bedrock_clear_remove_order_is_deterministic_not_std_hash_order() {
        // health_boost, levitation, resistance and speed all spread
        // to bucket 14 of the Java map's initial 16-bucket table, so
        // their notify order is the bin (insertion) order.
        // Rebuilding the storage by iterating the Bedrock HashMap
        // made the MobEffect-remove packet order follow std
        // HashMap's randomized iteration order, changing run to
        // run; sorted insertion fixes it to the sorted bin order
        // below on every run (the `new HashMap(source)` copy in
        // `removeAllEffects` preserves that bin order).
        for _ in 0..8 {
            let (mut e, mut h) = maps(
                &[
                    ("speed", 0, 100),
                    ("resistance", 0, 100),
                    ("levitation", 0, 100),
                    ("health_boost", 0, 100),
                ],
                &[("speed", 0, 500)],
            );
            assert_eq!(
                bedrock_clear_effects(&mut e, &mut h),
                ["health_boost", "levitation", "resistance", "speed"]
            );
            assert!(e.is_empty() && h.is_empty());
        }
    }

    #[test]
    fn bedrock_add_write_back_updates_existing_slots() {
        // Regression for the allocation-free write-back: merging
        // into pre-existing active/hidden slots updates them in
        // place (no owned key allocated for `insert` to drop), a
        // fresh name still inserts, and the single-entry readback
        // returns the merged instance. Values must be exactly the
        // pre-refactor merge results at every step.
        let (mut e, mut h) = maps(&[("speed", 1, 100)], &[("speed", 0, 500)]);
        // Weaker longer grant extends the existing hidden slot;
        // the active slot is written back unchanged.
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 0, 900);
        assert_eq!(add.outcome, BedrockEffectOutcome::StoredHidden);
        assert_eq!(e["speed"], (1, 100));
        assert_eq!(h["speed"], (0, 900));
        assert_eq!(e.len(), 1);
        assert_eq!(h.len(), 1);
        // Stronger shorter grant replaces the active slot and
        // pushes the replaced effect into the existing hidden slot.
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 2, 10);
        assert_eq!(add.outcome, BedrockEffectOutcome::ReplacedStronger);
        assert_eq!(e["speed"], (2, 10));
        assert_eq!(h["speed"], (1, 100));
        // A name with no slot yet inserts; other slots untouched.
        let add = bedrock_add_effect(&mut e, &mut h, "haste", 0, 60);
        assert_eq!(add.outcome, BedrockEffectOutcome::Applied);
        assert_eq!(e["haste"], (0, 60));
        assert_eq!(e["speed"], (2, 10));
        assert_eq!(h["speed"], (1, 100));
        assert_eq!(e.len(), 2);
        // Promotion after removal still reads the written-back
        // hidden slot.
        assert_eq!(
            bedrock_remove_effect(&mut e, &mut h, "speed"),
            Some(((2, 10), Some((1, 100))))
        );
        assert_eq!(e["speed"], (1, 100));
        assert!(!h.contains_key("speed"));
    }

    #[test]
    fn bedrock_add_reused_slot_fetch_keeps_seating_semantics() {
        // Regression for fetching the active/hidden pair once and
        // reusing it for the stronger-hidden-only seating check
        // (no extra `contains_key`/`get` probes): seating fires
        // only with no active slot, and the reused pair must
        // reflect the post-seating state exactly.
        // Active slot present: a stronger hidden effect is never
        // seated over it; the weaker longer grant ends up in the
        // hidden slot the dead stronger effect would vacate.
        let (mut e, mut h) = maps(&[("speed", 2, 100)], &[("speed", 5, 50)]);
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 0, 500);
        assert_eq!(add.outcome, BedrockEffectOutcome::StoredHidden);
        assert_eq!(e["speed"], (2, 100));
        assert_eq!(h["speed"], (0, 500));
        // Hidden-only stronger effect that cannot outlive the
        // grant seats, and the grant parks behind it.
        let (mut e, mut h) = maps(&[], &[("speed", 5, 50)]);
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 0, 500);
        assert_eq!(add.outcome, BedrockEffectOutcome::Applied);
        assert_eq!(add.active_amplifier, 5);
        assert_eq!(e["speed"], (5, 50));
        assert_eq!(h["speed"], (0, 500));
        // Hidden-only weaker effect does not seat and is
        // preserved untouched behind the fresh application.
        let (mut e, mut h) = maps(&[], &[("speed", 0, 500)]);
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 1, 100);
        assert_eq!(add.outcome, BedrockEffectOutcome::Applied);
        assert_eq!(e["speed"], (1, 100));
        assert_eq!(h["speed"], (0, 500));
    }

    #[test]
    fn bedrock_remove_absent_and_clear_empty_fast_paths_keep_semantics() {
        // Absent removal: `None`, and unrelated active/hidden
        // slots are untouched (no storage is rebuilt for it).
        let (mut e, mut h) = maps(&[("speed", 1, 100)], &[("speed", 0, 500)]);
        assert_eq!(bedrock_remove_effect(&mut e, &mut h, "haste"), None);
        assert_eq!(e["speed"], (1, 100));
        assert_eq!(h["speed"], (0, 500));
        // Hidden-only removal still reports a valid entry and
        // drops an expired one silently, via the fast path.
        let (mut e, mut h) = maps(&[], &[("speed", 0, -1)]);
        assert_eq!(
            bedrock_remove_effect(&mut e, &mut h, "speed"),
            Some(((0, -1), None))
        );
        assert!(e.is_empty() && h.is_empty());
        let (mut e, mut h) = maps(&[], &[("speed", 0, 0)]);
        assert_eq!(bedrock_remove_effect(&mut e, &mut h, "speed"), None);
        assert!(e.is_empty() && h.is_empty());
        // Clear with no active effects notifies nobody but still
        // drops hidden state; clearing twice stays a no-op.
        let (mut e, mut h) = maps(&[], &[("speed", 0, 500), ("poison", 1, -1)]);
        assert!(bedrock_clear_effects(&mut e, &mut h).is_empty());
        assert!(e.is_empty() && h.is_empty());
        assert!(bedrock_clear_effects(&mut e, &mut h).is_empty());
    }

    #[test]
    fn bedrock_known_slot_presence_write_back_keeps_semantics() {
        // Regression for writing back from the already-fetched
        // slot pair instead of re-probing presence: fresh slots
        // insert, present slots update in place, absent hidden
        // slots are not probed for removal, promotion reuses the
        // active slot, and the removal contract derives
        // `active_amplifier` from the promoted slot. Every map
        // state below is the pre-refactor result.
        // Fresh application: both slots absent, unrelated entry
        // untouched, no hidden entry created.
        let (mut e, mut h) = maps(&[("haste", 0, 60)], &[]);
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 1, 100);
        assert_eq!(add.outcome, BedrockEffectOutcome::Applied);
        assert_eq!(e["speed"], (1, 100));
        assert_eq!(e["haste"], (0, 60));
        assert_eq!(e.len(), 2);
        assert!(h.is_empty());
        // Weaker longer grant with no hidden slot yet inserts it;
        // the present active slot is written back unchanged.
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 0, 500);
        assert_eq!(add.outcome, BedrockEffectOutcome::StoredHidden);
        assert_eq!(e["speed"], (1, 100));
        assert_eq!(h["speed"], (0, 500));
        assert_eq!(h.len(), 1);
        // Present hidden slot updates in place on the next grant.
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 0, 900);
        assert_eq!(add.outcome, BedrockEffectOutcome::StoredHidden);
        assert_eq!(h["speed"], (0, 900));
        assert_eq!(h.len(), 1);
        // Promotion reuses the active slot: same entry count,
        // promoted values in place, hidden slot gone.
        assert_eq!(
            bedrock_remove_effect(&mut e, &mut h, "speed"),
            Some(((1, 100), Some((0, 900))))
        );
        assert_eq!(e["speed"], (0, 900));
        assert_eq!(e.len(), 2);
        assert!(h.is_empty());
        // Removal with no hidden slot at all, and with an expired
        // one: no promotion either way, active slot removed.
        assert_eq!(
            bedrock_remove_effect(&mut e, &mut h, "speed"),
            Some(((0, 900), None))
        );
        assert!(!e.contains_key("speed"));
        let (mut e, mut h) = maps(&[("speed", 1, 100)], &[("speed", 0, 0)]);
        assert_eq!(
            bedrock_remove_effect(&mut e, &mut h, "speed"),
            Some(((1, 100), None))
        );
        assert!(e.is_empty() && h.is_empty());
        // Removal contract `active_amplifier`: the promoted slot
        // when one promotes, otherwise the clamped incoming
        // amplifier (no promotion, hidden-only, and absent).
        let (mut e, mut h) = maps(&[("absorption", 2, 100)], &[("absorption", 1, 500)]);
        let add = bedrock_add_effect(&mut e, &mut h, "absorption", 0, 0);
        assert_eq!(add.active_amplifier, 1);
        assert_eq!(e["absorption"], (1, 500));
        let (mut e, mut h) = maps(&[("absorption", 2, 100)], &[]);
        let add = bedrock_add_effect(&mut e, &mut h, "absorption", 300, 0);
        assert_eq!(add.active_amplifier, 255);
        assert!(e.is_empty() && h.is_empty());
        let (mut e, mut h) = maps(&[], &[("absorption", 1, 500)]);
        let add = bedrock_add_effect(&mut e, &mut h, "absorption", 3, -5);
        assert_eq!(add.active_amplifier, 3);
        assert!(e.is_empty() && h.is_empty());
        let (mut e, mut h) = maps(&[], &[]);
        let add = bedrock_add_effect(&mut e, &mut h, "absorption", 3, 0);
        assert_eq!(add.active_amplifier, 3);
        assert!(e.is_empty() && h.is_empty());
        // Clear over several entries returns every active name
        // (sorted-pair rebuild) and drops all state.
        let (mut e, mut h) = maps(
            &[("speed", 0, 100), ("haste", 1, -1), ("poison", 0, 50)],
            &[("speed", 0, 500)],
        );
        let mut names = bedrock_clear_effects(&mut e, &mut h);
        names.sort();
        assert_eq!(names, ["haste", "poison", "speed"]);
        assert!(e.is_empty() && h.is_empty());
    }

    #[test]
    fn bedrock_add_borrowed_readback_preserves_raw_active_and_hidden_slots() {
        // Regression for borrowing the single stored instance for
        // the merge readback instead of cloning its handle: the
        // extracted active/hidden tuples must be exactly the
        // pre-refactor values, including a corrupt raw active
        // amplifier (compared raw, reported clamped) and the
        // weaker longer grant parked hidden behind it.
        let (mut e, mut h) = maps(&[("speed", 300, 100)], &[]);
        let add = bedrock_add_effect(&mut e, &mut h, "speed", 0, 500);
        assert_eq!(add.outcome, BedrockEffectOutcome::StoredHidden);
        assert!(!add.refresh_absorption);
        assert_eq!(add.active_amplifier, 255);
        assert_eq!(e["speed"], (300, 100));
        assert_eq!(h["speed"], (0, 500));
        // The parked grant is the one that promotes on removal;
        // the corrupt active slot is reported raw.
        assert_eq!(
            bedrock_remove_effect(&mut e, &mut h, "speed"),
            Some(((300, 100), Some((0, 500))))
        );
        assert_eq!(e["speed"], (0, 500));
        assert!(h.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use {
        super::*,
        crate::status_effect::{BlendState, Details},
    };

    #[derive(Default)]
    struct Hooks {
        events: Vec<String>,
        reject: bool,
        client: bool,
        removed: bool,
        /// Whether each `on_updated` instance is the stored instance
        /// itself (shared identity), as vanilla dispatch observes.
        updated_is_stored: Vec<bool>,
    }
    impl EffectHooks<String> for Hooks {
        type Error = std::convert::Infallible;
        type Source = &'static str;
        type Level = ();
        fn can_be_affected(
            &mut self,
            _: &mut ActiveEffects<String>,
            incoming: EffectInstance<String>,
        ) -> Result<bool, Self::Error> {
            self.events
                .push(format!("can:{}", incoming.read().effect));
            Ok(!self.reject)
        }
        fn on_added(
            &mut self,
            _: &mut ActiveEffects<String>,
            incoming: EffectInstance<String>,
            source: Option<Self::Source>,
        ) -> Result<(), Self::Error> {
            let d = incoming.read();
            self.events.push(format!(
                "added:{}:{}:{:?}",
                d.effect, d.details.amplifier, source
            ));
            Ok(())
        }
        fn on_updated(
            &mut self,
            storage: &mut ActiveEffects<String>,
            existing: EffectInstance<String>,
            reapply: bool,
            source: Option<Self::Source>,
        ) -> Result<(), Self::Error> {
            self.updated_is_stored.push(
                storage
                    .get(&existing.read().effect)
                    .is_some_and(|stored| stored.same_reference(&existing)),
            );
            let d = existing.read();
            self.events.push(format!(
                "updated:{}:{}:{reapply}:{source:?}",
                d.effect, d.details.amplifier
            ));
            Ok(())
        }
        fn effect_added(
            &mut self,
            _: &mut ActiveEffects<String>,
            effect: String,
            amplifier: i32,
        ) -> Result<(), Self::Error> {
            self.events.push(format!("effect_added:{effect}:{amplifier}"));
            Ok(())
        }
        fn effect_started(
            &mut self,
            _: &mut ActiveEffects<String>,
            effect: String,
            amplifier: i32,
        ) -> Result<(), Self::Error> {
            self.events
                .push(format!("effect_started:{effect}:{amplifier}"));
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
            Ok(self.client)
        }
        fn on_removed(
            &mut self,
            _: &mut ActiveEffects<String>,
            effects: Vec<EffectInstance<String>>,
        ) -> Result<(), Self::Error> {
            let names: Vec<_> = effects.iter().map(|e| e.read().effect.clone()).collect();
            self.events.push(format!("removed:{}", names.join(",")));
            Ok(())
        }
        fn actor_removed(&self) -> bool {
            self.removed
        }
    }

    fn instance(effect: &str, amplifier: i32, duration: i32) -> EffectInstance<String> {
        EffectInstance::new(
            effect.to_owned(),
            Details {
                duration,
                amplifier,
                ambient: false,
                visible: true,
                show_icon: true,
            },
            None,
        )
    }

    #[test]
    fn add_new_then_merge_then_noop_keeps_vanilla_dispatch_order() {
        let mut storage = ActiveEffects::<String>::default();
        assert!(storage.dirty && storage.is_empty());
        let mut hooks = Hooks::default();
        assert!(storage
            .add(instance("speed", 0, 100), Some("potion"), &mut hooks)
            .unwrap());
        assert_eq!(
            hooks.events,
            [
                "can:speed",
                "added:speed:0:Some(\"potion\")",
                "effect_added:speed:0",
                "effect_started:speed:0"
            ]
        );
        // Stronger but shorter: merge keeps the old instance as hidden.
        hooks.events.clear();
        assert!(storage
            .add(instance("speed", 1, 50), None, &mut hooks)
            .unwrap());
        assert_eq!(
            hooks.events,
            ["can:speed", "updated:speed:1:true:None", "effect_started:speed:1"]
        );
        let stored = storage.get(&"speed".to_owned()).unwrap();
        assert_eq!(stored.read().details.duration, 50);
        assert_eq!(
            stored.read().hidden.as_ref().unwrap().read().details.amplifier,
            0
        );
        // Weaker and shorter changes nothing, yet onEffectStarted still fires.
        hooks.events.clear();
        assert!(!storage
            .add_without_source(instance("speed", 0, 10), &mut hooks)
            .unwrap());
        assert_eq!(
            hooks.events,
            ["can:speed", "effect_started:speed:0"]
        );
        assert_eq!(storage.len(), 1);
        assert_eq!(storage.values()[0].read().effect, "speed");
        assert!(storage.has(&"speed".to_owned()));
    }

    #[test]
    fn rejected_add_and_force_replace_blend_and_remove_paths() {
        let mut storage = ActiveEffects::<String>::default();
        let mut hooks = Hooks {
            reject: true,
            ..Hooks::default()
        };
        assert!(!storage
            .add(instance("poison", 0, 100), None, &mut hooks)
            .unwrap());
        storage
            .force_add(instance("poison", 0, 100), None, &mut hooks)
            .unwrap();
        assert!(storage.is_empty());
        assert_eq!(hooks.events, ["can:poison", "can:poison"]);

        hooks.reject = false;
        hooks.events.clear();
        storage
            .force_add(instance("poison", 0, 100), None, &mut hooks)
            .unwrap();
        storage.get(&"poison".to_owned()).unwrap().write().blend = BlendState {
            factor: 0.8,
            previous: 0.2,
        };
        let replacement = instance("poison", 2, 20);
        storage
            .force_add(replacement.clone(), Some("witch"), &mut hooks)
            .unwrap();
        assert_eq!(replacement.read().blend.factor, 0.8);
        assert_eq!(
            hooks.events,
            [
                "can:poison",
                "added:poison:0:None",
                "can:poison",
                "updated:poison:2:true:Some(\"witch\")"
            ]
        );
        // Blend factor: absent is 0, present interpolates, removed snaps.
        assert_eq!(
            storage
                .blend_factor("speed".to_owned(), 0.5, &mut hooks)
                .unwrap(),
            0.0
        );
        assert_eq!(
            storage
                .blend_factor("poison".to_owned(), 0.5, &mut hooks)
                .unwrap(),
            0.5
        );
        hooks.removed = true;
        assert_eq!(
            storage
                .blend_factor("poison".to_owned(), 0.5, &mut hooks)
                .unwrap(),
            0.8
        );
        // remove_no_update is silent; remove notifies exactly once.
        hooks.events.clear();
        assert!(storage.remove_no_update(&"speed".to_owned()).is_none());
        assert!(storage.remove(&"poison".to_owned(), &mut hooks).unwrap());
        assert!(!storage.remove(&"poison".to_owned(), &mut hooks).unwrap());
        assert_eq!(hooks.events, ["removed:poison"]);
    }

    #[test]
    fn remove_all_is_server_only_and_notifies_copied_values() {
        let mut storage = ActiveEffects::<String>::default();
        let mut hooks = Hooks::default();
        assert!(!storage.remove_all(&mut hooks).unwrap());
        storage
            .add(instance("speed", 0, 100), None, &mut hooks)
            .unwrap();
        storage
            .add(instance("jump_boost", 0, 100), None, &mut hooks)
            .unwrap();
        hooks.client = true;
        hooks.events.clear();
        assert!(!storage.remove_all(&mut hooks).unwrap());
        assert_eq!(storage.len(), 2);
        hooks.client = false;
        assert!(storage.remove_all(&mut hooks).unwrap());
        assert!(storage.is_empty());
        assert_eq!(hooks.events.len(), 1);
        assert!(hooks.events[0].starts_with("removed:"));
        assert!(hooks.events[0].contains("speed"));
        assert!(hooks.events[0].contains("jump_boost"));
    }

    #[test]
    fn update_dispatch_shares_identity_and_remove_all_keeps_map_order() {
        // Vanilla `onEffectUpdated` receives the stored instance
        // itself on both the merge and force-replace paths, never a
        // copy; attribute/packet hooks key off that identity.
        let mut storage = ActiveEffects::<String>::default();
        let mut hooks = Hooks::default();
        for name in ["speed", "jump_boost", "regeneration", "poison"] {
            storage
                .add(instance(name, 0, 100), None, &mut hooks)
                .unwrap();
        }
        storage
            .add(instance("speed", 1, 50), None, &mut hooks)
            .unwrap();
        storage
            .force_add(instance("poison", 2, 20), None, &mut hooks)
            .unwrap();
        assert_eq!(hooks.updated_is_stored, [true, true]);

        // `getActiveEffects` order is the Java map order. For this
        // map `removeAllEffects`' `new HashMap(source)` copy happens
        // to iterate in that same order (in general the copy's bucket
        // order can differ), and its order is the one Bedrock
        // MobEffect-remove packets are emitted in.
        let order: Vec<_> = storage
            .values()
            .iter()
            .map(|e| e.read().effect.clone())
            .collect();
        assert_eq!(order.len(), 4);
        hooks.events.clear();
        assert!(storage.remove_all(&mut hooks).unwrap());
        assert_eq!(hooks.events, [format!("removed:{}", order.join(","))]);
        // A second clear on the empty server store is a silent no-op.
        hooks.events.clear();
        assert!(!storage.remove_all(&mut hooks).unwrap());
        assert!(hooks.events.is_empty());
    }
}
