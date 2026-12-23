//! Consume effects bound to an entity's shared active-effect storage.
//!
//! Production path: `apply_bedrock_stored_consume` is called by the
//! live server's `run_consume_effect` (`src/server.rs`), which
//! packetizes the returned events (MobEffect, health, absorption,
//! sound). The generic `ConsumeHooks`/`StoredConsume` kernel below
//! is crate-internal: its only implementor/caller is the Bedrock
//! plain-map adapter in this file, so it is `pub(crate)`, not a
//! public API. Non-consume effect grants/removals (commands etc.)
//! go through `active_effects`' Bedrock adapters instead; this
//! module owns only the consumable-effect ordering.
use horizon_core::{position::BlockPos, random::RandomSource};
use {
    crate::{
        active_effects::{ActiveEffects, EffectHooks},
        consume_effect::EffectWorld,
        status_effect::EffectInstance,
    },
    horizon_core::java_hash_map::JavaKey,
};

/// Actor and level services used alongside concrete status storage. Callbacks
/// receive the live storage so reentrant mutations remain visible to the next
/// operation. Random handles identify streams independently of actor changes.
pub(crate) trait ConsumeHooks<H: JavaKey + Clone, S, Set>: EffectHooks<H> {
    type Random: Copy;
    type Rng: RandomSource;
    type SoundCategory;
    fn get_random(&mut self, storage: &mut ActiveEffects<H>) -> Result<Self::Random, Self::Error>;
    fn random_source(&mut self, random: Self::Random) -> &mut Self::Rng;
    fn effect_set(&self, set: &Set) -> Vec<H>;
    fn block_position(&mut self, storage: &mut ActiveEffects<H>) -> Result<BlockPos, Self::Error>;
    fn sound_category(
        &mut self,
        storage: &mut ActiveEffects<H>,
    ) -> Result<Self::SoundCategory, Self::Error>;
    /// The native call excludes no entity and uses unit volume and pitch.
    fn play_sound(
        &mut self,
        storage: &mut ActiveEffects<H>,
        level: Self::Level,
        position: BlockPos,
        sound: S,
        category: Self::SoundCategory,
    ) -> Result<(), Self::Error>;
}

pub(crate) struct StoredConsume<'a, H, W> {
    pub(crate) effects: &'a mut ActiveEffects<H>,
    pub(crate) world: &'a mut W,
}
impl<H: JavaKey + Clone, S, Set, W: ConsumeHooks<H, S, Set>> EffectWorld<H, S, Set>
    for StoredConsume<'_, H, W>
{
    type Error = W::Error;
    type Level = W::Level;
    type Random = W::Random;
    type Source = W::Rng;
    type SoundCategory = W::SoundCategory;

    fn get_random(&mut self) -> Result<Self::Random, Self::Error> {
        self.world.get_random(self.effects)
    }
    fn random_source(&mut self, random: Self::Random) -> &mut Self::Source {
        self.world.random_source(random)
    }
    fn add_effect(&mut self, effect: EffectInstance<H>) -> Result<bool, Self::Error> {
        self.effects.add(effect, None, self.world)
    }
    fn effect_set(&self, set: &Set) -> Vec<H> {
        self.world.effect_set(set)
    }
    fn remove_effect(&mut self, effect: H) -> Result<bool, Self::Error> {
        self.effects.remove(&effect, self.world)
    }
    fn remove_all_effects(&mut self) -> Result<bool, Self::Error> {
        self.effects.remove_all(self.world)
    }
    fn block_position(&mut self) -> Result<BlockPos, Self::Error> {
        self.world.block_position(self.effects)
    }
    fn sound_category(&mut self) -> Result<Self::SoundCategory, Self::Error> {
        self.world.sound_category(self.effects)
    }
    fn play_sound(
        &mut self,
        level: Self::Level,
        position: BlockPos,
        sound: S,
        category: Self::SoundCategory,
    ) -> Result<(), Self::Error> {
        self.world
            .play_sound(self.effects, level, position, sound, category)
    }
}

// ---------------------------------------------------------------------------
// Bedrock harmonization: the live Bedrock server keeps player effects as
// plain `name -> (amplifier, ticks)` maps plus one hidden slot per name,
// not as an `ActiveEffects<String>` (that storage migration is the
// integrator's, shared with `active_effects`). This adapter projects the
// plain maps into Horizon's storage, runs the consume effect through
// `StoredConsume` above -- so merge, hidden-chain, remove and clear
// ordering have exactly one owner -- and writes the maps back, reporting
// the output events the caller packetizes. It mirrors the projection
// `active_effect_tick::tick_bedrock_effects` already uses per tick.
//
// Bedrock contracts preserved at this boundary (they are the live
// server's, from `Player::apply_effect`/`remove_effect`/`clear_effects`):
// * amplifier clamps to `0..=255`; durations are `i64` ticks, clamped
//   into the Horizon `i32` instance and restored exactly on write-back
//   when unchanged; `-1` is infinite on both sides.
// * an incoming duration of `0` or corrupt `< -1` is the removal form,
//   never a grant -- including for instant effects.
// * instant health/damage are never stored; they are reported as
//   `Instant` events for the caller's heal/damage routing.
// * removing an effect promotes a valid hidden effect (Java
//   `removeEffect` drops the chain; Bedrock promotes), and a
//   hidden-only restored entry can be removed/cleared; an expired
//   hidden-only entry drops silently, as in
//   `active_effects::bedrock_remove_effect` -- it was never active
//   or visible, so no remove packet or absorption wipe follows it.
// * absorption hearts are granted on add/extend/replace (and on an
//   equal-amplifier reapply), zeroed when absorption leaves without a
//   promoted replacement; losing health boost (or any clear) asks the
//   caller to re-clamp max health.
// ---------------------------------------------------------------------------

use std::collections::{HashMap, HashSet};

use crate::{
    consume_effect::{BedrockConsumeEffect, ConsumeEffect, FloatDraw},
    status_effect::Details,
};

/// One output the caller must perform after
/// [`apply_bedrock_stored_consume`]: MobEffect add/remove packets,
/// instant-effect routing, and the absorption / max-health side
/// effects that live outside effect storage on Bedrock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BedrockStoredConsumeEvent {
    Added {
        name: String,
        amplifier: i32,
        duration: i64,
        visible: bool,
    },
    Updated {
        name: String,
        amplifier: i32,
        duration: i64,
        visible: bool,
    },
    /// Weaker incoming stored behind the active effect; no packet,
    /// but the stored state changed.
    StoredHidden { name: String },
    Removed {
        name: String,
        promoted: Option<(i32, i64)>,
    },
    /// Milk-style clear; `names` are the previously active effects
    /// (hidden-only entries are dropped silently, as before).
    Cleared { names: Vec<String> },
    Instant { name: String, amplifier: i32 },
    GrantAbsorption { amplifier: i32 },
    ZeroAbsorption,
    /// Health boost left (or everything was cleared): re-clamp
    /// max health.
    HealthBoostRemoved,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BedrockStoredConsumeOutcome {
    pub changed: bool,
    pub events: Vec<BedrockStoredConsumeEvent>,
}

fn clamp_duration(ticks: i64) -> i32 {
    // Clamp both ends: a corrupt duration below `i32::MIN` must stay
    // in the `< -1` removal/expired range, not wrap through the cast
    // into a live positive duration.
    ticks.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// Restore a stored pair's exact Bedrock values only when the kernel
/// left both fields at their clamped projection. Restoring field by
/// field resurrects the old value when a replacement coincidentally
/// lands on the clamped old one (e.g. a stronger grant of
/// `i32::MAX` ticks over a stored `5_000_000_000`).
fn restored_pair(
    amplifier: i32,
    duration: i32,
    original: (i32, i64),
) -> (i32, i64) {
    if (amplifier == original.0
        || amplifier == original.0.clamp(0, 255))
        && duration == clamp_duration(original.1)
    {
        original
    } else {
        (amplifier, i64::from(duration))
    }
}

/// A promoted hidden effect enters the active slot with its
/// amplifier clamped (as in `active_effects::bedrock_remove_effect`)
/// and its exact duration.
fn restored_promoted_pair(
    amplifier: i32,
    duration: i32,
    original: (i32, i64),
) -> (i32, i64) {
    let (amplifier, duration) = restored_pair(amplifier, duration, original);
    (amplifier.clamp(0, 255), duration)
}

/// Project a stored pair keeping its amplifier raw: restored state
/// can bypass the `0..=255` clamp, and merge comparisons must see
/// the raw value (as in `active_effects::bedrock_add_effect`), or a
/// stored `300` reads as equal to an incoming `255` and extends
/// instead of parking the weaker grant hidden. `EffectInstance::new`
/// clamps, so the raw value is written back after construction;
/// write-back restores/clamps per slot as before.
fn projected_instance(
    name: &str,
    amplifier: i32,
    ticks: i64,
    hidden: Option<EffectInstance<String>>,
) -> EffectInstance<String> {
    let instance = EffectInstance::new(
        name.to_string(),
        details(amplifier, ticks),
        hidden,
    );
    instance.write().details.amplifier = amplifier;
    instance
}

fn details(amplifier: i32, ticks: i64) -> Details {
    Details {
        duration: clamp_duration(ticks),
        amplifier,
        ambient: false,
        visible: true,
        show_icon: true,
    }
}

struct PendingAdd {
    name: String,
    amplifier: i32,
    before_active: Option<(i32, i64)>,
    before_hidden: Option<(i32, i64)>,
    /// Hidden effect promoted over an expired active entry before
    /// the merge. The client only ever saw the expired entry count
    /// down, so if the grant itself lands hidden or is refused the
    /// promoted slot must still be packetized (and absorption
    /// re-granted for it), exactly as `bedrock_add_effect` upgrades
    /// its outcome in this case.
    promoted: Option<(i32, i64)>,
    resolved: bool,
}

struct BedrockStoredHooks<'a> {
    next_float: &'a mut dyn FnMut() -> f32,
    block_position: &'a mut dyn FnMut() -> BlockPos,
    play_sound: &'a mut dyn FnMut(BlockPos, &str),
    draw: FloatDraw,
    /// RemoveStatus promotes the hidden effect; ClearStatus does not.
    promote_on_removed: bool,
    original_active: HashSet<String>,
    original_active_pairs: HashMap<String, (i32, i64)>,
    /// Names already granted in this call; their active slot no
    /// longer holds the projected original pair.
    granted_names: HashSet<String>,
    original_hidden: HashMap<String, (i32, i64)>,
    /// Hidden-only entries kept outside storage during ApplyStatus
    /// (a grant must not merge against them); write-back re-slots them.
    hidden_aside: HashMap<String, (i32, i64)>,
    events: Vec<BedrockStoredConsumeEvent>,
    pending: Option<PendingAdd>,
}

impl BedrockStoredHooks<'_> {
    /// Packetize a hidden effect promoted over an expired entry
    /// when the grant that triggered the promotion did not itself
    /// change the active slot.
    fn push_promoted(&mut self, name: &str, pair: (i32, i64), visible: bool) {
        self.events.push(BedrockStoredConsumeEvent::Updated {
            name: name.to_string(),
            amplifier: pair.0,
            duration: pair.1,
            visible,
        });
        if name == "absorption" {
            self.events
                .push(BedrockStoredConsumeEvent::GrantAbsorption {
                    amplifier: pair.0,
                });
        }
    }

    fn side_effects_for_removal(
        &mut self,
        name: &str,
        promoted: Option<(i32, i64)>,
    ) {
        if name == "absorption" {
            match promoted {
                Some((amplifier, _)) => self
                    .events
                    .push(BedrockStoredConsumeEvent::GrantAbsorption {
                        amplifier,
                    }),
                None => self
                    .events
                    .push(BedrockStoredConsumeEvent::ZeroAbsorption),
            }
        }
        if name == "health_boost" {
            self.events
                .push(BedrockStoredConsumeEvent::HealthBoostRemoved);
        }
    }

    /// The Bedrock removal form (incoming duration `0` / corrupt):
    /// drop the active entry, promote a valid hidden one, or drop a
    /// hidden-only entry.
    fn remove_by_contract(
        &mut self,
        storage: &mut ActiveEffects<String>,
        name: &str,
    ) {
        if let Some(instance) = storage.entries.remove(&name.to_owned()) {
            let promoted = instance
                .read()
                .hidden
                .clone()
                .filter(|hidden| {
                    let ticks = hidden.read().details.duration;
                    ticks == -1 || ticks > 0
                })
                .map(|hidden| {
                    let data = hidden.read();
                    let pair = match self.original_hidden.get(name) {
                        Some(&original) => restored_promoted_pair(
                            data.details.amplifier,
                            data.details.duration,
                            original,
                        ),
                        None => (
                            data.details.amplifier.clamp(0, 255),
                            i64::from(data.details.duration),
                        ),
                    };
                    drop(data);
                    storage.entries.put(name.to_string(), hidden);
                    pair
                });
            self.events.push(BedrockStoredConsumeEvent::Removed {
                name: name.to_string(),
                promoted,
            });
            self.side_effects_for_removal(name, promoted);
        } else if let Some((_, ticks)) = self.hidden_aside.remove(name) {
            // Expired hidden-only state was never active or
            // visible: drop it silently instead of packetizing a
            // removal (and zeroing absorption) for an effect the
            // client never had.
            if ticks == -1 || ticks > 0 {
                self.events.push(BedrockStoredConsumeEvent::Removed {
                    name: name.to_string(),
                    promoted: None,
                });
                self.side_effects_for_removal(name, None);
            }
        }
    }
}

impl EffectHooks<String> for BedrockStoredHooks<'_> {
    type Error = std::convert::Infallible;
    type Source = ();
    type Level = ();

    fn can_be_affected(
        &mut self,
        storage: &mut ActiveEffects<String>,
        incoming: EffectInstance<String>,
    ) -> Result<bool, Self::Error> {
        let (name, incoming_details) = {
            let data = incoming.read();
            (data.effect.clone(), data.details)
        };
        // Any earlier entry for this name (grant, removal form or
        // instant) means the slot no longer holds the original.
        let first_entry = self.granted_names.insert(name.clone());
        if incoming_details.duration == 0 || incoming_details.duration < -1 {
            self.remove_by_contract(storage, &name);
            self.pending = None;
            return Ok(false);
        }
        if name == "instant_health" || name == "instant_damage" {
            self.events.push(BedrockStoredConsumeEvent::Instant {
                name,
                amplifier: incoming_details.amplifier,
            });
            self.pending = None;
            return Ok(false);
        }
        // An expired restored entry is not a merge partner: promote
        // its valid hidden effect first, exactly as the tick expiry
        // would, then merge against live state only.
        let mut promoted = None;
        if let Some(existing) = storage.get(&name) {
            let ticks = existing.read().details.duration;
            if ticks == 0 || ticks < -1 {
                storage.entries.remove(&name);
                if let Some(hidden) = existing.read().hidden.clone() {
                    let hidden_ticks = hidden.read().details.duration;
                    if hidden_ticks == -1 || hidden_ticks > 0 {
                        let data = hidden.read();
                        promoted = Some(match self.original_hidden.get(&name) {
                            Some(&original) => restored_promoted_pair(
                                data.details.amplifier,
                                data.details.duration,
                                original,
                            ),
                            None => (
                                data.details.amplifier.clamp(0, 255),
                                i64::from(data.details.duration),
                            ),
                        });
                        drop(data);
                        storage.entries.put(name.clone(), hidden);
                    }
                }
            } else if let Some(hidden) = existing.read().hidden.clone() {
                let hidden_ticks = hidden.read().details.duration;
                if hidden_ticks == 0 || hidden_ticks < -1 {
                    existing.write().hidden = None;
                }
            }
        }
        // Boundary the `i32` projection cannot order: a stored
        // duration past `i32::MAX` clamps to `i32::MAX`, so a
        // stronger incoming grant of exactly `i32::MAX` ticks does
        // not read as shorter and Horizon's `update` would drop
        // the replaced effect instead of parking it hidden. Seed
        // the hidden slot with the replaced copy exactly as
        // `update` would; write-back restores its exact duration.
        if first_entry {
            if let (Some(existing), Some(&(orig_amp, orig_ticks))) = (
                storage.get(&name),
                self.original_active_pairs.get(&name),
            ) {
                let current = existing.read().details;
                if orig_ticks > i64::from(i32::MAX)
                    && current.amplifier == orig_amp
                    && current.duration == i32::MAX
                    && incoming_details.amplifier > current.amplifier
                    && incoming_details.duration == i32::MAX
                {
                    let old_hidden = existing.read().hidden.clone();
                    let replaced = existing.copy_instance();
                    replaced.write().hidden = old_hidden;
                    existing.write().hidden = Some(replaced);
                }
            }
        }
        let before_hidden = storage.get(&name).and_then(|instance| {
            instance.read().hidden.as_ref().map(|hidden| {
                let data = hidden.read();
                (data.details.amplifier, i64::from(data.details.duration))
            })
        });
        let before_active = storage.get(&name).map(|instance| {
            let data = instance.read();
            (data.details.amplifier, i64::from(data.details.duration))
        });
        self.pending = Some(PendingAdd {
            name,
            amplifier: incoming_details.amplifier,
            before_active,
            before_hidden,
            promoted,
            resolved: false,
        });
        Ok(true)
    }

    fn on_added(
        &mut self,
        _: &mut ActiveEffects<String>,
        incoming: EffectInstance<String>,
        _: Option<()>,
    ) -> Result<(), Self::Error> {
        let data = incoming.read();
        self.events.push(BedrockStoredConsumeEvent::Added {
            name: data.effect.clone(),
            amplifier: data.details.amplifier,
            duration: i64::from(data.details.duration),
            visible: data.details.visible,
        });
        if data.effect == "absorption" {
            self.events
                .push(BedrockStoredConsumeEvent::GrantAbsorption {
                    amplifier: data.details.amplifier,
                });
        }
        if let Some(pending) = &mut self.pending {
            pending.resolved = true;
        }
        Ok(())
    }

    fn on_updated(
        &mut self,
        _: &mut ActiveEffects<String>,
        existing: EffectInstance<String>,
        _: bool,
        _: Option<()>,
    ) -> Result<(), Self::Error> {
        let data = existing.read();
        // Horizon's `update` also reports true when only the hidden
        // chain changed (weaker incoming stored behind the active
        // effect); Bedrock packetizes that as StoredHidden, not as
        // an active-effect update, and grants no absorption hearts.
        let hidden_only = self.pending.as_ref().is_some_and(|pending| {
            pending.amplifier < data.details.amplifier
                && pending.before_active
                    == Some((
                        data.details.amplifier,
                        i64::from(data.details.duration),
                    ))
        });
        if hidden_only {
            // The active slot is the promoted hidden effect, not
            // the expired entry the client last saw: packetize it
            // (and re-grant absorption for it) before reporting
            // the grant stored behind it.
            let (name, visible) = (data.effect.clone(), data.details.visible);
            drop(data);
            if let Some(pair) = self.pending.as_ref().and_then(|p| p.promoted) {
                self.push_promoted(&name, pair, visible);
            }
            self.events
                .push(BedrockStoredConsumeEvent::StoredHidden { name });
        } else {
            self.events.push(BedrockStoredConsumeEvent::Updated {
                name: data.effect.clone(),
                // A raw restored amplifier never reaches the packet.
                amplifier: data.details.amplifier.clamp(0, 255),
                duration: i64::from(data.details.duration),
                visible: data.details.visible,
            });
            if data.effect == "absorption" {
                self.events
                    .push(BedrockStoredConsumeEvent::GrantAbsorption {
                        amplifier: data.details.amplifier.clamp(0, 255),
                    });
            }
        }
        if let Some(pending) = &mut self.pending {
            pending.resolved = true;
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
        storage: &mut ActiveEffects<String>,
        effect: String,
        _: i32,
    ) -> Result<(), Self::Error> {
        // `on_added`/`on_updated` resolve a visible change; anything
        // else either stored behind the active effect or kept it.
        if let Some(pending) = self.pending.take() {
            if !pending.resolved {
                // A refused grant still promoted the hidden effect
                // over the expired entry: packetize that slot (and
                // re-grant absorption for it) or the client keeps
                // the expired entry it last saw.
                if let Some(pair) = pending.promoted {
                    let visible = storage
                        .get(&effect)
                        .map(|instance| instance.read().details.visible)
                        .unwrap_or(true);
                    self.push_promoted(&effect, pair, visible);
                }
                let after_hidden =
                    storage.get(&effect).and_then(|instance| {
                        instance.read().hidden.as_ref().map(|hidden| {
                            let data = hidden.read();
                            (
                                data.details.amplifier,
                                i64::from(data.details.duration),
                            )
                        })
                    });
                if after_hidden != pending.before_hidden
                    && after_hidden.is_some()
                {
                    self.events.push(
                        BedrockStoredConsumeEvent::StoredHidden {
                            name: effect.clone(),
                        },
                    );
                } else if effect == "absorption" && pending.promoted.is_none() {
                    // Equal-amplifier reapply that kept the longer
                    // duration still re-grants the hearts (a
                    // promotion above already re-granted for the
                    // promoted slot).
                    let active_amplifier = storage
                        .get(&effect)
                        .map(|instance| instance.read().details.amplifier);
                    if active_amplifier == Some(pending.amplifier) {
                        self.events.push(
                            BedrockStoredConsumeEvent::GrantAbsorption {
                                amplifier: pending.amplifier,
                            },
                        );
                    }
                }
            }
        }
        Ok(())
    }

    fn level(
        &mut self,
        _: &mut ActiveEffects<String>,
    ) -> Result<(), Self::Error> {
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
        storage: &mut ActiveEffects<String>,
        effects: Vec<EffectInstance<String>>,
    ) -> Result<(), Self::Error> {
        if self.promote_on_removed {
            for instance in effects {
                let (name, ticks, hidden) = {
                    let data = instance.read();
                    (
                        data.effect.clone(),
                        data.details.duration,
                        data.hidden.clone(),
                    )
                };
                // Hidden-only entries join storage as if active so
                // they can be dropped through the kernel, but an
                // expired one was never active or visible: drop it
                // silently, with no remove packet or absorption
                // wipe, exactly as `bedrock_remove_effect` does.
                if !self.original_active.contains(&name)
                    && ticks != -1
                    && ticks <= 0
                {
                    continue;
                }
                let promoted = hidden
                    .filter(|hidden| {
                        let ticks = hidden.read().details.duration;
                        ticks == -1 || ticks > 0
                    })
                    .map(|hidden| {
                        let data = hidden.read();
                        let pair = match self.original_hidden.get(&name) {
                            Some(&original) => restored_promoted_pair(
                                data.details.amplifier,
                                data.details.duration,
                                original,
                            ),
                            None => (
                                data.details.amplifier.clamp(0, 255),
                                i64::from(data.details.duration),
                            ),
                        };
                        drop(data);
                        storage.entries.put(name.clone(), hidden);
                        pair
                    });
                self.events.push(BedrockStoredConsumeEvent::Removed {
                    name: name.clone(),
                    promoted,
                });
                self.side_effects_for_removal(&name, promoted);
            }
        } else {
            // Clear: only previously active names are packetized;
            // hidden-only entries drop silently.
            let names: Vec<String> = effects
                .iter()
                .map(|instance| instance.read().effect.clone())
                .filter(|name| self.original_active.contains(name))
                .collect();
            self.events
                .push(BedrockStoredConsumeEvent::Cleared { names });
            self.events
                .push(BedrockStoredConsumeEvent::ZeroAbsorption);
            self.events
                .push(BedrockStoredConsumeEvent::HealthBoostRemoved);
        }
        Ok(())
    }

    fn actor_removed(&self) -> bool {
        false
    }
}

impl ConsumeHooks<String, String, Vec<String>> for BedrockStoredHooks<'_> {
    type Random = f32;
    type Rng = FloatDraw;
    type SoundCategory = ();

    fn get_random(
        &mut self,
        _: &mut ActiveEffects<String>,
    ) -> Result<f32, Self::Error> {
        Ok((self.next_float)())
    }

    fn random_source(&mut self, random: f32) -> &mut FloatDraw {
        self.draw = FloatDraw(random);
        &mut self.draw
    }

    fn effect_set(&self, set: &Vec<String>) -> Vec<String> {
        // Horizon's `RemoveStatus` carries a `HolderSet`, so a name
        // can occur only once; the Bedrock list can repeat one
        // (e.g. two namespaces shorting to the same name in the
        // caller). A repeated name must not remove twice: the
        // first removal promotes the hidden effect into the active
        // slot, and a second removal would delete that promoted
        // effect and packetize a second removal for it.
        let mut seen = HashSet::new();
        set.iter()
            .filter(|name| seen.insert(name.as_str()))
            .cloned()
            .collect()
    }

    fn block_position(
        &mut self,
        _: &mut ActiveEffects<String>,
    ) -> Result<BlockPos, Self::Error> {
        Ok((self.block_position)())
    }

    fn sound_category(
        &mut self,
        _: &mut ActiveEffects<String>,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    fn play_sound(
        &mut self,
        _: &mut ActiveEffects<String>,
        _: (),
        position: BlockPos,
        sound: String,
        _: (),
    ) -> Result<(), Self::Error> {
        (self.play_sound)(position, &sound);
        Ok(())
    }
}

/// Apply one decoded consume effect to the plain Bedrock effect maps
/// through Horizon's stored-consume kernel. `next_float` is drawn
/// once per `ApplyStatus` entry (the probability gate), `play_sound`
/// receives the Java sound id at the actor's block position with
/// unit volume/pitch; the caller maps it to a Bedrock sound name.
pub fn apply_bedrock_stored_consume(
    effects: &mut HashMap<String, (i32, i64)>,
    hidden_effects: &mut HashMap<String, (i32, i64)>,
    effect: &BedrockConsumeEffect,
    next_float: &mut dyn FnMut() -> f32,
    block_position: &mut dyn FnMut() -> BlockPos,
    play_sound: &mut dyn FnMut(BlockPos, &str),
) -> BedrockStoredConsumeOutcome {
    // `PlaySound` never reads or writes effect storage and draws
    // no probability float: the kernel only asks for the block
    // position, then plays the sound, and reports `changed`. Run
    // that directly instead of projecting both plain maps into
    // `ActiveEffects` (several full map clones plus an instance
    // per entry) and writing them back unchanged on every burp.
    if let ConsumeEffect::PlaySound(sound) = effect {
        let position = block_position();
        play_sound(position, sound.as_str());
        return BedrockStoredConsumeOutcome {
            changed: true,
            events: Vec::new(),
        };
    }
    let applying = matches!(effect, ConsumeEffect::ApplyStatus { .. });
    let original_active: HashSet<String> = effects.keys().cloned().collect();
    let original_hidden = hidden_effects.clone();

    // Original instances by identity, so write-back can tell an
    // untouched/promoted entry from a replacement that merely
    // coincides with the clamped original values.
    let mut originals: HashMap<
        String,
        (
            EffectInstance<String>,
            (i32, i64),
            Option<(EffectInstance<String>, (i32, i64))>,
        ),
    > = HashMap::new();
    let mut storage = ActiveEffects::<String>::default();
    for (name, &(amplifier, ticks)) in effects.iter() {
        let hidden = hidden_effects.get(name).map(|&(amp, hidden_ticks)| {
            projected_instance(name, amp, hidden_ticks, None)
        });
        let instance =
            projected_instance(name, amplifier, ticks, hidden.clone());
        originals.insert(
            name.clone(),
            (
                instance.clone(),
                (amplifier, ticks),
                hidden.map(|hidden| {
                    (hidden, hidden_effects[name])
                }),
            ),
        );
        storage.entries.put(name.clone(), instance);
    }
    // Hidden-only entries join storage for remove/clear (so they can
    // be dropped through the kernel); write-back returns survivors
    // to the hidden map. During apply they stay aside: a grant must
    // not merge against a hidden-only entry.
    let mut hidden_aside = HashMap::new();
    for (name, &(amplifier, ticks)) in hidden_effects.iter() {
        if effects.contains_key(name) {
            continue;
        }
        if applying {
            hidden_aside.insert(name.clone(), (amplifier, ticks));
        } else {
            let instance = projected_instance(name, amplifier, ticks, None);
            originals.insert(
                name.clone(),
                (instance.clone(), (amplifier, ticks), None),
            );
            storage.entries.put(name.clone(), instance);
        }
    }

    let mut hooks = BedrockStoredHooks {
        next_float,
        block_position,
        play_sound,
        draw: FloatDraw(0.0),
        promote_on_removed: matches!(effect, ConsumeEffect::RemoveStatus(_)),
        original_active: original_active.clone(),
        original_active_pairs: effects.clone(),
        granted_names: HashSet::new(),
        original_hidden: original_hidden.clone(),
        hidden_aside,
        events: Vec::new(),
        pending: None,
    };
    let kernel_changed = effect
        .apply(
            &mut StoredConsume {
                effects: &mut storage,
                world: &mut hooks,
            },
            (),
        )
        .unwrap_or_else(|never| match never {});

    // Write the plain maps back, restoring exact `i64` durations and
    // unclamped amplifiers for entries the kernel did not change.
    let mut final_effects: HashMap<String, (i32, i64)> = HashMap::new();
    let mut final_hidden: HashMap<String, (i32, i64)> = HashMap::new();
    for (name, instance) in storage.entries.entries() {
        let data = instance.read();
        let original = originals.get(name);
        // The active slot is the untouched original, a promoted
        // original hidden instance, or a replacement (no restore).
        let (amplifier, ticks) = match original {
            Some((active, pair, _)) if instance.same_reference(active) => {
                restored_pair(data.details.amplifier, data.details.duration, *pair)
            }
            Some((_, _, Some((hidden, pair))))
                if instance.same_reference(hidden) =>
            {
                restored_promoted_pair(
                    data.details.amplifier,
                    data.details.duration,
                    *pair,
                )
            }
            _ => (data.details.amplifier, i64::from(data.details.duration)),
        };
        if original_active.contains(name)
            || applying
            || !original_hidden.contains_key(name)
        {
            final_effects.insert(name.clone(), (amplifier, ticks));
        } else {
            // Surviving hidden-only entry returns to the hidden map.
            final_hidden.insert(name.clone(), (amplifier, ticks));
        }
        if let Some(hidden_instance) = &data.hidden {
            let hidden = hidden_instance.read();
            let pair = match original {
                // Untouched original hidden slot: exact restore,
                // amplifier included.
                Some((_, _, Some((original_hidden_instance, pair))))
                    if hidden_instance
                        .same_reference(original_hidden_instance) =>
                {
                    restored_pair(
                        hidden.details.amplifier,
                        hidden.details.duration,
                        *pair,
                    )
                }
                // A stronger grant pushed the old active effect
                // behind it as a copy: its amplifier stays clamped
                // on store, its exact duration is preserved. A
                // weaker incoming stored hidden cannot coincide
                // with the active pair (its amplifier is lower).
                Some((_, pair, _))
                    if (hidden.details.amplifier == pair.0
                        || hidden.details.amplifier
                            == pair.0.clamp(0, 255))
                        && hidden.details.duration
                            == clamp_duration(pair.1) =>
                {
                    (hidden.details.amplifier.clamp(0, 255), pair.1)
                }
                _ => (
                    hidden.details.amplifier,
                    i64::from(hidden.details.duration),
                ),
            };
            final_hidden.insert(name.clone(), pair);
        }
    }
    // Re-slot hidden-only entries kept aside during apply: an
    // existing hidden slot wins unless the aside entry is stronger,
    // or equal-amplifier and longer (the live slot rule). Validity
    // ranks first: an expired/corrupt aside entry must never
    // displace a valid hidden effect the grant just stored (its
    // amplifier alone would win), and a valid aside entry always
    // displaces an expired slot.
    for (name, aside) in hooks.hidden_aside.iter() {
        match final_hidden.get(name) {
            None => {
                final_hidden.insert(name.clone(), *aside);
            }
            Some(&(amp, ticks)) => {
                let aside_valid = aside.1 == -1 || aside.1 > 0;
                let slot_valid = ticks == -1 || ticks > 0;
                let longer = (aside.1 == -1 && ticks != -1)
                    || (aside.1 != -1 && ticks != -1 && aside.1 > ticks);
                if aside_valid
                    && (!slot_valid
                        || aside.0 > amp
                        || (aside.0 == amp && longer))
                {
                    final_hidden.insert(name.clone(), *aside);
                }
            }
        }
    }

    // `changed` must cover every output the caller gates packets
    // on: a silent map mutation (expired-entry promotion/cleanup
    // during a kept grant) and an absorption-only re-grant (the
    // pool changed, so the attribute packet must go out) included.
    let changed = kernel_changed
        || !hooks.events.is_empty()
        || final_effects != *effects
        || final_hidden != *hidden_effects;
    *effects = final_effects;
    *hidden_effects = final_hidden;
    BedrockStoredConsumeOutcome {
        changed,
        events: hooks.events,
    }
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    type Maps = (
        HashMap<String, (i32, i64)>,
        HashMap<String, (i32, i64)>,
    );

    fn maps(active: &[(&str, i32, i64)], hidden: &[(&str, i32, i64)]) -> Maps {
        (
            active.iter().map(|&(n, a, t)| (n.into(), (a, t))).collect(),
            hidden.iter().map(|&(n, a, t)| (n.into(), (a, t))).collect(),
        )
    }

    fn apply(
        effects: &mut HashMap<String, (i32, i64)>,
        hidden: &mut HashMap<String, (i32, i64)>,
        effect: &BedrockConsumeEffect,
        draw: f32,
    ) -> BedrockStoredConsumeOutcome {
        apply_bedrock_stored_consume(
            effects,
            hidden,
            effect,
            &mut || draw,
            &mut || BlockPos::new(1, 64, -2),
            &mut |_, _| {},
        )
    }

    fn grant(name: &str, duration: i32, amplifier: i32) -> BedrockConsumeEffect {
        BedrockConsumeEffect::apply_status(
            [(name.to_string(), duration, amplifier, false, true, true)],
            1.0,
        )
    }

    #[test]
    fn merge_hidden_chain_and_probability_gate() {
        let (mut e, mut h) = maps(&[("speed", 0, 500)], &[]);
        // Stronger but shorter: replaced effect goes hidden.
        let out = apply(&mut e, &mut h, &grant("speed", 200, 1), 0.0);
        assert!(out.changed);
        assert_eq!(e["speed"], (1, 200));
        assert_eq!(h["speed"], (0, 500));
        assert!(matches!(
            out.events[0],
            BedrockStoredConsumeEvent::Updated { .. }
        ));
        // Weaker but longer than active: stored behind it, no packet
        // event beyond StoredHidden; hidden slot keeps the stronger
        // candidate when a still weaker one arrives.
        let out = apply(&mut e, &mut h, &grant("speed", 999, 0), 0.0);
        assert_eq!(h["speed"], (0, 999));
        assert!(matches!(
            out.events[0],
            BedrockStoredConsumeEvent::StoredHidden { .. }
        ));
        // Probability gate: draw >= probability refuses whole entry.
        let refused = BedrockConsumeEffect::apply_status(
            [("haste".to_string(), 100, 0, false, true, true)],
            0.5,
        );
        let out = apply(&mut e, &mut h, &refused, 0.5);
        assert!(!out.changed);
        assert!(!e.contains_key("haste"));
    }

    #[test]
    fn remove_promotes_clear_drops_and_instant_never_stores() {
        let (mut e, mut h) = maps(
            &[("speed", 1, 200), ("absorption", 0, 100)],
            &[("speed", 0, 500), ("regeneration", 0, 300)],
        );
        let out = apply(
            &mut e,
            &mut h,
            &BedrockConsumeEffect::remove_status(vec![
                "speed".into(),
                "regeneration".into(),
            ]),
            0.0,
        );
        assert_eq!(e["speed"], (0, 500));
        assert!(!h.contains_key("speed"));
        assert!(!h.contains_key("regeneration"));
        assert!(out.events.iter().any(|event| matches!(
            event,
            BedrockStoredConsumeEvent::Removed {
                promoted: Some((0, 500)),
                ..
            }
        )));
        // Instant effects report, never store; duration 0 is the
        // removal form even for them.
        let out = apply(&mut e, &mut h, &grant("instant_health", 1, 1), 0.0);
        assert!(!e.contains_key("instant_health"));
        assert!(matches!(
            out.events[0],
            BedrockStoredConsumeEvent::Instant { amplifier: 1, .. }
        ));
        let out = apply(&mut e, &mut h, &grant("absorption", 0, 0), 0.0);
        assert!(!e.contains_key("absorption"));
        assert!(out
            .events
            .contains(&BedrockStoredConsumeEvent::ZeroAbsorption));
        // Clear drops active and hidden; only active names packetize.
        let (mut e, mut h) = maps(&[("speed", 0, 100)], &[("haste", 0, 100)]);
        let out = apply(
            &mut e,
            &mut h,
            &BedrockConsumeEffect::ClearStatus,
            0.0,
        );
        assert!(e.is_empty() && h.is_empty());
        assert!(out.events.iter().any(|event| matches!(
            event,
            BedrockStoredConsumeEvent::Cleared { names }
                if names == &vec!["speed".to_string()]
        )));
    }

    #[test]
    fn duplicate_remove_status_name_removes_once_and_keeps_promoted() {
        // `RemoveStatus` is a set in Horizon: a repeated name
        // removes once. Removing twice would delete the hidden
        // effect the first removal promoted (and, for absorption,
        // zero the pool it just re-granted).
        let (mut e, mut h) = maps(
            &[("speed", 1, 200), ("absorption", 1, 200)],
            &[("speed", 0, 500), ("absorption", 0, 500)],
        );
        let out = apply(
            &mut e,
            &mut h,
            &BedrockConsumeEffect::remove_status(vec![
                "speed".into(),
                "speed".into(),
                "absorption".into(),
                "absorption".into(),
            ]),
            0.0,
        );
        assert_eq!(e["speed"], (0, 500));
        assert_eq!(e["absorption"], (0, 500));
        assert!(h.is_empty());
        assert_eq!(
            out.events,
            [
                BedrockStoredConsumeEvent::Removed {
                    name: "speed".into(),
                    promoted: Some((0, 500)),
                },
                BedrockStoredConsumeEvent::Removed {
                    name: "absorption".into(),
                    promoted: Some((0, 500)),
                },
                BedrockStoredConsumeEvent::GrantAbsorption {
                    amplifier: 0
                },
            ]
        );
    }

    #[test]
    fn expired_hidden_only_entry_drops_silently_on_remove() {
        // Never active or visible: removing it must not packetize
        // a removal or zero the absorption pool, matching
        // `bedrock_remove_effect`; the dead entry still drops.
        for ticks in [0, -5] {
            let (mut e, mut h) = maps(&[], &[("absorption", 0, ticks)]);
            let out = apply(
                &mut e,
                &mut h,
                &BedrockConsumeEffect::remove_status(vec![
                    "absorption".into(),
                ]),
                0.0,
            );
            assert!(e.is_empty() && h.is_empty());
            assert_eq!(out.events, []);
            // Same through the ApplyStatus removal form (duration
            // `0`), where the hidden-only entry is held aside.
            let (mut e, mut h) = maps(&[], &[("absorption", 0, ticks)]);
            let out =
                apply(&mut e, &mut h, &grant("absorption", 0, 0), 0.0);
            assert!(e.is_empty() && h.is_empty());
            assert_eq!(out.events, []);
        }
        // A valid hidden-only entry is still a real removal.
        let (mut e, mut h) = maps(&[], &[("absorption", 0, 500)]);
        let out = apply(
            &mut e,
            &mut h,
            &BedrockConsumeEffect::remove_status(vec!["absorption".into()]),
            0.0,
        );
        assert!(e.is_empty() && h.is_empty());
        assert_eq!(
            out.events,
            [
                BedrockStoredConsumeEvent::Removed {
                    name: "absorption".into(),
                    promoted: None,
                },
                BedrockStoredConsumeEvent::ZeroAbsorption,
            ]
        );
    }

    #[test]
    fn replacement_at_clamped_values_does_not_resurrect_original() {
        // Stronger grant of i32::MAX ticks over a stored duration
        // above i32::MAX: the active slot is the grant, not the old
        // 5e9 ticks; the pushed-hidden old effect keeps its exact
        // duration behind it.
        let (mut e, mut h) = maps(&[("speed", 0, 5_000_000_000)], &[]);
        let out = apply(&mut e, &mut h, &grant("speed", i32::MAX, 1), 0.0);
        assert!(out.changed);
        assert_eq!(e["speed"], (1, i64::from(i32::MAX)));
        assert_eq!(h["speed"], (0, 5_000_000_000));
        // Removing it promotes the exact hidden pair.
        let out = apply(
            &mut e,
            &mut h,
            &BedrockConsumeEffect::remove_status(vec!["speed".into()]),
            0.0,
        );
        assert_eq!(e["speed"], (0, 5_000_000_000));
        assert!(out.events.iter().any(|event| matches!(
            event,
            BedrockStoredConsumeEvent::Removed {
                promoted: Some((0, 5_000_000_000)),
                ..
            }
        )));
    }

    #[test]
    fn untouched_and_promoted_hidden_pairs_restore_exactly() {
        // Unrelated grant: hidden raw amplifier/duration survive.
        let (mut e, mut h) = maps(
            &[("speed", 1, 200)],
            &[("speed", 300, 5_000_000_000)],
        );
        apply(&mut e, &mut h, &grant("haste", 100, 0), 0.0);
        assert_eq!(h["speed"], (300, 5_000_000_000));
        // Promotion restores the hidden duration, not the removed
        // active pair, in both storage and the event; the promoted
        // amplifier clamps like every active-slot entry.
        let out = apply(
            &mut e,
            &mut h,
            &BedrockConsumeEffect::remove_status(vec!["speed".into()]),
            0.0,
        );
        assert_eq!(e["speed"], (255, 5_000_000_000));
        assert!(out.events.iter().any(|event| matches!(
            event,
            BedrockStoredConsumeEvent::Removed {
                promoted: Some((255, 5_000_000_000)),
                ..
            }
        )));
    }

    #[test]
    fn corrupt_duration_below_i32_min_is_not_a_live_effect() {
        // -2^32 + 100 wrapped to +100 through the old cast and
        // blocked the grant as a live equal-amplifier effect.
        let (mut e, mut h) = maps(&[("speed", 0, -4_294_967_196)], &[]);
        let out = apply(&mut e, &mut h, &grant("speed", 50, 0), 0.0);
        assert!(out.changed);
        assert_eq!(e["speed"], (0, 50));
    }

    #[test]
    fn raw_stored_amplifier_compares_raw_in_merge() {
        // A restored amplifier past the clamp is stronger than any
        // incoming grant: the grant parks hidden, never extends.
        let (mut e, mut h) = maps(&[("speed", 300, 100)], &[]);
        let out = apply(&mut e, &mut h, &grant("speed", 999, 255), 0.0);
        assert_eq!(e["speed"], (300, 100));
        assert_eq!(h["speed"], (255, 999));
        assert!(matches!(
            out.events[0],
            BedrockStoredConsumeEvent::StoredHidden { .. }
        ));
        // A negative restored amplifier is weaker than a clamped
        // incoming `0`: it is replaced and parked hidden clamped.
        let (mut e, mut h) = maps(&[("speed", -4, 100)], &[]);
        apply(&mut e, &mut h, &grant("speed", 50, 0), 0.0);
        assert_eq!(e["speed"], (0, 50));
        assert_eq!(h["speed"], (0, 100));
    }

    #[test]
    fn silent_expired_promotion_and_absorption_regrant_report_changed() {
        // Kept grant over an expired entry: the hidden effect is
        // promoted and the maps changed.
        let (mut e, mut h) = maps(&[("speed", 1, 0)], &[("speed", 0, 500)]);
        let out = apply(&mut e, &mut h, &grant("speed", 50, 0), 0.0);
        assert_eq!(e["speed"], (0, 500));
        assert!(h.is_empty());
        assert!(out.changed);
        // Equal-amplifier absorption reapply that keeps the longer
        // duration re-grants the pool; that alone is a change the
        // caller must packetize.
        let (mut e, mut h) = maps(&[("absorption", 0, 500)], &[]);
        let out = apply(&mut e, &mut h, &grant("absorption", 100, 0), 0.0);
        assert_eq!(e["absorption"], (0, 500));
        assert!(out.events.contains(
            &BedrockStoredConsumeEvent::GrantAbsorption { amplifier: 0 }
        ));
        assert!(out.changed);
    }

    #[test]
    fn expired_promotion_packetized_when_grant_hidden_or_refused() {
        // Weaker-but-longer grant parks behind the promoted slot:
        // the client last saw the expired entry, so the promoted
        // absorption must be packetized and its pool re-granted,
        // not just reported StoredHidden.
        let (mut e, mut h) =
            maps(&[("absorption", 2, 0)], &[("absorption", 1, 50)]);
        let out = apply(&mut e, &mut h, &grant("absorption", 500, 0), 0.0);
        assert_eq!(e["absorption"], (1, 50));
        assert_eq!(h["absorption"], (0, 500));
        assert!(out.events.contains(&BedrockStoredConsumeEvent::Updated {
            name: "absorption".into(),
            amplifier: 1,
            duration: 50,
            visible: true,
        }));
        assert!(out
            .events
            .contains(&BedrockStoredConsumeEvent::GrantAbsorption {
                amplifier: 1
            }));
        assert!(out.events.iter().any(|event| matches!(
            event,
            BedrockStoredConsumeEvent::StoredHidden { .. }
        )));
        // Equal-amplifier shorter grant is refused outright; the
        // promoted slot is still the one the client must learn.
        let (mut e, mut h) = maps(&[("speed", 1, 0)], &[("speed", 0, 500)]);
        let out = apply(&mut e, &mut h, &grant("speed", 50, 0), 0.0);
        assert_eq!(e["speed"], (0, 500));
        assert!(h.is_empty());
        assert_eq!(
            out.events,
            [BedrockStoredConsumeEvent::Updated {
                name: "speed".into(),
                amplifier: 0,
                duration: 500,
                visible: true,
            }]
        );
    }

    #[test]
    fn expired_hidden_aside_does_not_displace_valid_grant_hidden() {
        // Duplicate ApplyStatus entries for one name (two
        // namespaces shorting to the same name in the caller, as
        // RemoveStatus already guards): the second, weaker grant
        // parks hidden. The expired hidden-only entry held aside
        // during apply is stronger on amplifier alone and must not
        // overwrite that valid hidden effect on write-back.
        let effect = BedrockConsumeEffect::apply_status(
            [
                ("speed".to_string(), 200, 1, false, true, true),
                ("speed".to_string(), 500, 0, false, true, true),
            ],
            1.0,
        );
        let (mut e, mut h) = maps(&[], &[("speed", 2, 0)]);
        let out = apply(&mut e, &mut h, &effect, 0.0);
        assert!(out.changed);
        assert_eq!(e["speed"], (1, 200));
        assert_eq!(h["speed"], (0, 500));
        assert!(out.events.contains(
            &BedrockStoredConsumeEvent::StoredHidden {
                name: "speed".into()
            }
        ));
        // A valid stronger aside entry still wins the slot.
        let (mut e, mut h) = maps(&[], &[("speed", 2, 999)]);
        apply(&mut e, &mut h, &effect, 0.0);
        assert_eq!(e["speed"], (1, 200));
        assert_eq!(h["speed"], (2, 999));
    }

    #[test]
    fn sound_plays_at_block_position() {
        // Raw/corrupt and hidden-only entries included: a sound
        // must leave both maps byte-for-byte as stored (no
        // projection round-trip normalizing them), draw no
        // probability float, and ask for the position exactly
        // once, before playing.
        let (mut e, mut h) = maps(
            &[("speed", 300, 5_000_000_000), ("absorption", -4, -5)],
            &[("speed", 300, 5_000_000_000), ("haste", 0, 100)],
        );
        let (before_e, before_h) = (e.clone(), h.clone());
        let mut draws = 0;
        let order = std::cell::RefCell::new(Vec::new());
        let mut heard = Vec::new();
        let out = apply_bedrock_stored_consume(
            &mut e,
            &mut h,
            &BedrockConsumeEffect::PlaySound(
                "minecraft:entity.player.burp".into(),
            ),
            &mut || {
                draws += 1;
                0.0
            },
            &mut || {
                order.borrow_mut().push("position");
                BlockPos::new(1, 64, -2)
            },
            &mut |position, sound| {
                order.borrow_mut().push("sound");
                heard.push((position, sound.to_string()));
            },
        );
        assert!(out.changed);
        assert_eq!(out.events, []);
        assert_eq!(draws, 0);
        assert_eq!(e, before_e);
        assert_eq!(h, before_h);
        assert_eq!(*order.borrow(), ["position", "sound"]);
        assert_eq!(
            heard,
            [(BlockPos::new(1, 64, -2), "minecraft:entity.player.burp".into())]
        );
    }
}
