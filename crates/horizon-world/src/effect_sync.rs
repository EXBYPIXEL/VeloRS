//! Living effect particle, invisibility and glowing synchronization.
//!
//! Copied Horizon dirty-sync (shared-flags bits 5/6, particle list,
//! ambient) plus the Bedrock adapter at the bottom of this file.
//! Production output today is narrow: `bedrock_presence` is called by
//! mob metadata (`src/entities.rs`) and player metadata
//! (`src/packets.rs`), and both read only `.invisible` to set Bedrock
//! actor flag 5. Glowing/ambient/particle-count are computed by the
//! copied logic and retained in the result, but have no Bedrock wire
//! form and no production reader; per-effect particles come from the
//! registered factory owner (`effect_particles::vanilla_particle`),
//! with a constant fallback only for Bedrock-only effects that have
//! no Horizon factory (see adapter note).
//! The copied sync primitives below are crate-internal: no caller
//! outside this module uses them directly.
use std::sync::Arc;
use {
    crate::{active_effects::ActiveEffects, effect_particles::Particle},
    horizon_core::java_hash_map::JavaKey,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Presence {
    Invisibility,
    Glowing,
}

pub(crate) trait EffectSyncWorld<H: JavaKey + Clone> {
    type Error;
    type Data: Copy;
    type Level: Copy;
    /// Direct entityData field access, retaining the selected object.
    fn data(&self) -> Self::Data;
    fn store_particles(
        &mut self,
        effects: &mut ActiveEffects<H>,
        data: Self::Data,
        particles: Arc<[Particle]>,
    ) -> Result<(), Self::Error>;
    fn store_ambient(
        &mut self,
        effects: &mut ActiveEffects<H>,
        data: Self::Data,
        ambient: bool,
    ) -> Result<(), Self::Error>;
    /// Actual registered factories are pure and cannot mutate the active map.
    fn particle(&self, effect: &H, ambient: bool) -> Result<Particle, Self::Error>;
    fn has_effect(
        &mut self,
        effects: &mut ActiveEffects<H>,
        kind: Presence,
    ) -> Result<bool, Self::Error>;
    fn level(&mut self, effects: &mut ActiveEffects<H>) -> Result<Self::Level, Self::Error>;
    fn is_client(
        &mut self,
        effects: &mut ActiveEffects<H>,
        level: Self::Level,
    ) -> Result<bool, Self::Error>;
    fn glowing_tag(&self) -> bool;
    fn write_glowing_tag(&mut self, value: bool);
    fn read_flags(&self, data: Self::Data) -> Result<u8, Self::Error>;
    fn write_flags(
        &mut self,
        effects: &mut ActiveEffects<H>,
        data: Self::Data,
        flags: u8,
    ) -> Result<(), Self::Error>;
    fn get_flag(&mut self, _: &mut ActiveEffects<H>, bit: i32) -> Result<bool, Self::Error>
    where
        Self: Sized,
    {
        shared_flag(self, bit)
    }
    fn set_flag(
        &mut self,
        effects: &mut ActiveEffects<H>,
        bit: i32,
        value: bool,
    ) -> Result<(), Self::Error>
    where
        Self: Sized,
    {
        set_shared_flag(effects, self, bit, value)
    }
    fn set_invisible(
        &mut self,
        effects: &mut ActiveEffects<H>,
        value: bool,
    ) -> Result<(), Self::Error>
    where
        Self: Sized,
    {
        self.set_flag(effects, 5, value)
    }
    fn currently_glowing(&mut self, effects: &mut ActiveEffects<H>) -> Result<bool, Self::Error>
    where
        Self: Sized,
    {
        currently_glowing(effects, self)
    }
    fn remove_particles(&mut self, effects: &mut ActiveEffects<H>) -> Result<(), Self::Error>
    where
        Self: Sized,
    {
        remove_particles(effects, self)
    }
    fn update_invisibility(&mut self, effects: &mut ActiveEffects<H>) -> Result<(), Self::Error>
    where
        Self: Sized,
    {
        update_invisibility(effects, self)
    }
}
pub(crate) fn all_ambient<H: JavaKey + Clone>(effects: &ActiveEffects<H>) -> bool {
    effects.entries.entries().all(|(_, e)| {
        let e = e.read();
        !e.details.visible || e.details.ambient
    })
}
pub(crate) fn synchronize_particles<H: JavaKey + Clone, W: EffectSyncWorld<H>>(
    effects: &mut ActiveEffects<H>,
    world: &mut W,
) -> Result<(), W::Error> {
    // Registered factories have no world/map access. Their native stream pass
    // therefore preserves this order without a structural mutation callback.
    // Collect into a Vec sized to the entry count (the visible
    // upper bound) instead of `collect::<Arc<[_]>>()`: the filter
    // iterator's lower size hint is 0, so collect grows its Vec by
    // doubling (reallocating once the visible count passes 4, 8, …)
    // and allocates even when no effect is visible. Reserving
    // lazily on the first visible effect keeps the all-invisible
    // case allocation-free. The manual loop keeps the same
    // iteration order and stops at the first factory error, exactly
    // as the `Result` collect did.
    let capacity = effects.entries.len();
    let mut particles = Vec::new();
    for (_, e) in effects.entries.entries() {
        let e = e.read();
        if e.details.visible {
            let particle = world.particle(&e.effect, e.details.ambient)?;
            if particles.is_empty() {
                particles.reserve(capacity);
            }
            particles.push(particle);
        }
    }
    // Allocation-free empty slice; see `remove_particles`.
    let particles: Arc<[Particle]> = if particles.is_empty() {
        Arc::default()
    } else {
        Arc::from(particles)
    };
    let data = world.data();
    world.store_particles(effects, data, particles)?;
    let data = world.data();
    let ambient = all_ambient(effects);
    world.store_ambient(effects, data, ambient)
}
pub(crate) fn remove_particles<H: JavaKey + Clone, W: EffectSyncWorld<H>>(
    effects: &mut ActiveEffects<H>,
    world: &mut W,
) -> Result<(), W::Error> {
    let data = world.data();
    // `Arc::default()` is std's allocation-free empty slice;
    // `Arc::from([])` heap-allocates an empty `Arc` (measured with
    // a counting allocator), and this runs on every metadata build
    // for an entity with no active effects.
    world.store_particles(effects, data, Arc::default())
}
pub(crate) fn update_invisibility<H: JavaKey + Clone, W: EffectSyncWorld<H>>(
    effects: &mut ActiveEffects<H>,
    world: &mut W,
) -> Result<(), W::Error> {
    if effects.entries.is_empty() {
        world.remove_particles(effects)?;
        // The empty branch bypasses `synchronize_particles`, the
        // only other ambient writer, so without this store a
        // previously ambient set left `ambient` true after its
        // last effect was removed (no particles, ambient on),
        // unlike the empty presence `bedrock_presence` reports.
        let data = world.data();
        world.store_ambient(effects, data, false)?;
        return world.set_invisible(effects, false);
    }
    let invisible = world.has_effect(effects, Presence::Invisibility)?;
    world.set_invisible(effects, invisible)?;
    synchronize_particles(effects, world)
}
pub(crate) fn shared_flag<H: JavaKey + Clone, W: EffectSyncWorld<H>>(
    world: &W,
    bit: i32,
) -> Result<bool, W::Error> {
    let flags = i32::from(world.read_flags(world.data())? as i8);
    Ok(flags & 1i32.wrapping_shl(bit as u32) != 0)
}
pub(crate) fn set_shared_flag<H: JavaKey + Clone, W: EffectSyncWorld<H>>(
    effects: &mut ActiveEffects<H>,
    world: &mut W,
    bit: i32,
    value: bool,
) -> Result<(), W::Error> {
    let flags = i32::from(world.read_flags(world.data())? as i8);
    let mask = 1i32.wrapping_shl(bit as u32);
    let value = if value { flags | mask } else { flags & !mask } as u8;
    let data = world.data();
    world.write_flags(effects, data, value)
}
pub(crate) fn currently_glowing<H: JavaKey + Clone, W: EffectSyncWorld<H>>(
    effects: &mut ActiveEffects<H>,
    world: &mut W,
) -> Result<bool, W::Error> {
    let level = world.level(effects)?;
    if !world.is_client(effects, level)? && world.has_effect(effects, Presence::Glowing)? {
        return Ok(true);
    }
    // Entity's base body repeats the virtual level/client lookups.
    let level = world.level(effects)?;
    if world.is_client(effects, level)? {
        world.get_flag(effects, 6)
    } else {
        Ok(world.glowing_tag())
    }
}
// No caller yet: production has no glowing-tag setter; retained as
// the copied Horizon entry point for that wiring.
#[allow(dead_code)]
pub(crate) fn set_glowing_tag<H: JavaKey + Clone, W: EffectSyncWorld<H>>(
    effects: &mut ActiveEffects<H>,
    world: &mut W,
    value: bool,
) -> Result<(), W::Error> {
    world.write_glowing_tag(value);
    let glowing = world.currently_glowing(effects)?;
    world.set_flag(effects, 6, glowing)
}
pub(crate) fn update_glowing<H: JavaKey + Clone, W: EffectSyncWorld<H>>(
    effects: &mut ActiveEffects<H>,
    world: &mut W,
) -> Result<(), W::Error> {
    let glowing = world.currently_glowing(effects)?;
    if world.get_flag(effects, 6)? != glowing {
        world.set_flag(effects, 6, glowing)?;
    }
    Ok(())
}
pub(crate) fn update_dirty<H: JavaKey + Clone, W: EffectSyncWorld<H>>(
    effects: &mut ActiveEffects<H>,
    world: &mut W,
) -> Result<(), W::Error> {
    if effects.dirty {
        // Horizon `updateDirtyEffects` clears `effectsDirty` before
        // syncing: the sync callbacks receive `&mut ActiveEffects`,
        // so an effect added reentrantly during the sync re-marks
        // dirty, and clearing afterwards would swallow that mark
        // and leave the new effect's presence unsynced until some
        // unrelated change. Only the server recomputes
        // invisibility/glowing into the synced flags and particle
        // list. A client leaves the server-synced values untouched
        // and merely clears the dirty bit; running the sync there
        // overwrote them from the client's local effect map.
        effects.dirty = false;
        let result = (|| -> Result<(), W::Error> {
            let level = world.level(effects)?;
            if !world.is_client(effects, level)? {
                world.update_invisibility(effects)?;
                update_glowing(effects, world)?;
            }
            Ok(())
        })();
        if result.is_err() {
            // A failed sync must not swallow the dirty mark the
            // way clearing first would on its own: the presence
            // change is still unsynced, so restore the mark for
            // the next update to retry (the sync steps are
            // idempotent over the same map). A reentrant re-mark
            // during a failed sync is preserved either way.
            effects.dirty = true;
        }
        return result;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Bedrock harmonization (velors production adapter).
//
// Horizon (Java) syncs living-effect presentation through the shared-flags
// byte (bit 5 invisible, bit 6 glowing), a synced particle list and an
// ambient flag. Bedrock 1.21.50 has no synced particle list or ambient
// value on the wire: the client renders effect particles from the
// MobEffect packet itself, and there is no glowing effect id or actor
// flag. What does reach the Bedrock wire is actor flag 5 (INVISIBLE) in
// SetActorData / AddActor metadata. This adapter therefore runs the
// copied Horizon dirty-sync above unchanged and exposes its result for
// the Bedrock metadata builders; glowing/ambient/particle-count are
// computed by the same copied logic and retained for callers, but only
// invisibility is serialized (glowing has no Bedrock wire form).
//
// Particle identity/colors come from the single factory owner,
// `effect_particles::vanilla_particle` (registered Horizon colours and
// constant overrides, ambient alpha included). Only Bedrock-only
// effects with no Horizon factory (`fatal_poison`) fall back to one
// constant `minecraft:entity_effect` option, matching the Bedrock
// client rendering its own particles for them. Count, visibility
// filtering and ambient computation are Horizon's; the particle
// identity itself never reaches the wire.
// ---------------------------------------------------------------------------

use {
    crate::{
        effect_particles::Catalog,
        status_effect::{Details, EffectInstance},
    },
    std::sync::OnceLock,
};

/// Result of one Horizon effect dirty-sync, harmonized for Bedrock
/// actor-metadata builders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BedrockPresence {
    /// Shared-flag bit 5; Bedrock actor flag INVISIBLE (also 5).
    pub invisible: bool,
    /// Shared-flag bit 6. No Bedrock wire form; retained state only.
    pub glowing: bool,
    /// Horizon's all-ambient value; no Bedrock wire form.
    pub ambient: bool,
    /// Visible-effect particle count from `synchronize_particles`.
    pub particles: usize,
}

/// Constant fallback for Bedrock-only effects with no Horizon
/// particle factory; vanilla effects never reach this (see
/// `BedrockSyncWorld::particle`).
fn fallback_catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        Catalog::from_json(&serde_json::json!({
            "data_version": crate::DATA_VERSION,
            "ambient_alpha": crate::effect_particles::AMBIENT_ALPHA,
            "effects": [{
                "id": "minecraft:entity_effect",
                "factory": "constant",
                "particle": { "type": "minecraft:entity_effect", "color": null },
            }],
        }))
        .expect("static fallback effect-particle catalog")
    })
}

/// Normalize a production effect name to the bare Horizon effect name:
/// mob brain memories store `effect_<name>`, player state stores
/// `<name>` (optionally `minecraft:`-prefixed). The mob store's one
/// shortened key, `effect_hero`, denotes `hero_of_the_village`.
/// Restored/external spellings are not canonicalized upstream (saved
/// player records restore effect names verbatim), so case and prefix
/// order must not matter here: `Minecraft:Invisibility` and
/// `effect_minecraft:invisibility` denote the same effect as
/// `invisibility`, and dropping them lost the INVISIBLE wire bit.
fn bare_effect_name(name: &str) -> std::borrow::Cow<'_, str> {
    fn strip_prefix_ci<'a>(name: &'a str, prefix: &str) -> Option<&'a str> {
        let head = name.get(..prefix.len())?;
        head.eq_ignore_ascii_case(prefix)
            .then(|| &name[prefix.len()..])
    }
    fn strip_prefixes(mut name: &str) -> &str {
        // At most one namespace and one mob-store prefix, in either
        // order, exactly as the sibling owners
        // (`effect_notifications::bare_effect_name`,
        // `effect_particles::canonical_effect_id`) resolve them:
        // repeated prefixes (`effect_effect_invisibility`,
        // `minecraft:minecraft:invisibility`) are not production
        // spellings and must not resolve to the vanilla effect.
        let mut stripped_namespace = false;
        let mut stripped_effect = false;
        loop {
            if !stripped_namespace {
                if let Some(rest) = strip_prefix_ci(name, "minecraft:") {
                    name = rest;
                    stripped_namespace = true;
                    continue;
                }
            }
            if !stripped_effect {
                if let Some(rest) = strip_prefix_ci(name, "effect_") {
                    name = rest;
                    stripped_effect = true;
                    continue;
                }
            }
            return name;
        }
    }
    // Strip prefixes case-insensitively first, as the sibling
    // owner does: when only a prefix (or the shortened `hero`
    // key) carries uppercase, the bare suffix is already
    // canonical and borrows. Lowercasing the whole spelling
    // first allocated twice on this metadata path (the lowered
    // copy, then the bare suffix copied out of it) even for
    // `Effect_invisibility`; now only a suffix that itself
    // contains uppercase allocates, and only for the suffix.
    // A repeated prefix still survives in the suffix
    // (`EFFECT_EFFECT_…` -> `effect_…`), so the caller's
    // residual-prefix rejection is unchanged.
    let bare = strip_prefixes(name);
    if bare.eq_ignore_ascii_case("hero") {
        std::borrow::Cow::Borrowed("hero_of_the_village")
    } else if bare.bytes().any(|b| b.is_ascii_uppercase()) {
        std::borrow::Cow::Owned(bare.to_ascii_lowercase())
    } else {
        std::borrow::Cow::Borrowed(bare)
    }
}

/// Index of a bare name in the Java-only effects Horizon syncs
/// but Bedrock has no id for, so its invisibility/glowing/particle
/// presence is not dropped; `None` for any other name. Every other
/// registered effect (plus its aliases) is covered by the Bedrock
/// id table in `effect_notifications`, the single owner of that
/// mapping. The index doubles as the caller's dedupe bit, so
/// duplicate spellings of one Java-only effect are skipped before
/// allocating, exactly as Bedrock-id effects dedupe on their id.
fn java_only_effect_index(bare: &str) -> Option<u32> {
    Some(match bare {
        "glowing" => 0,
        "luck" => 1,
        "unluck" => 2,
        "dolphins_grace" => 3,
        "breath_of_the_nautilus" => 4,
        _ => return None,
    })
}

/// Bedrock ids of the presence-critical effects, resolved once
/// through their single-owner table (`effect_notifications`)
/// instead of duplicating wire numbers here: invisibility, whose
/// shared-flag bit is read back by exact stored name in
/// `BedrockSyncWorld::has_effect`, and the two instantaneous
/// effects, which must never enter the active map. Dedupe in
/// `bedrock_presence` already treats alias spellings as one
/// effect by id, so these checks must key on id too: an alias
/// spelling of invisibility stored verbatim counted a particle
/// but never set the INVISIBLE bit (and deduped the canonical
/// spelling away), and an instant alias beyond the spellings
/// listed in `bedrock_presence` entered the sync as a visible
/// timed effect.
fn presence_critical_ids() -> (Option<i64>, Option<i64>, Option<i64>) {
    static IDS: OnceLock<(Option<i64>, Option<i64>, Option<i64>)> = OnceLock::new();
    *IDS.get_or_init(|| {
        (
            crate::effect_notifications::bedrock_effect_id("invisibility"),
            crate::effect_notifications::bedrock_effect_id("instant_health"),
            crate::effect_notifications::bedrock_effect_id("instant_damage"),
        )
    })
}

struct BedrockSyncWorld {
    shared_flags: u8,
    glowing_tag: bool,
    particles: Arc<[Particle]>,
    ambient: bool,
}

impl EffectSyncWorld<String> for BedrockSyncWorld {
    type Error = std::convert::Infallible;
    type Data = ();
    type Level = ();

    fn data(&self) -> Self::Data {}
    fn store_particles(
        &mut self,
        _effects: &mut ActiveEffects<String>,
        _data: Self::Data,
        particles: Arc<[Particle]>,
    ) -> Result<(), Self::Error> {
        self.particles = particles;
        Ok(())
    }
    fn store_ambient(
        &mut self,
        _effects: &mut ActiveEffects<String>,
        _data: Self::Data,
        ambient: bool,
    ) -> Result<(), Self::Error> {
        self.ambient = ambient;
        Ok(())
    }
    fn particle(
        &self,
        effect: &String,
        ambient: bool,
    ) -> Result<Particle, Self::Error> {
        // Registered Horizon factory owner first (real colour /
        // constant identity, ambient alpha); the constant fallback
        // is only for Bedrock-only effects it has no factory for
        // (`fatal_poison`). Stored keys may be alias spellings;
        // the owner canonicalizes them.
        Ok(crate::effect_particles::vanilla_particle(effect, ambient)
            .unwrap_or_else(|| {
                fallback_catalog()
                    .create("minecraft:entity_effect", ambient)
                    .expect("fallback catalog entry")
            }))
    }
    fn has_effect(
        &mut self,
        effects: &mut ActiveEffects<String>,
        kind: Presence,
    ) -> Result<bool, Self::Error> {
        let wanted = match kind {
            Presence::Invisibility => "invisibility",
            Presence::Glowing => "glowing",
        };
        // Borrowed scan instead of `effects.has(&wanted.to_owned())`:
        // this runs on every mob/player metadata build, the active
        // set is small, and the owned probe allocated a `String`
        // (twice per sync: invisibility + glowing) only to hash it.
        // (`JavaHashMap::get_str` is `#[cfg(test)]` for `String`
        // keys, so it is not available on this production path.)
        // Map keys are unique, so key equality here is exactly the
        // `has` result.
        Ok(effects
            .entries
            .entries()
            .any(|(name, _)| name.as_str() == wanted))
    }
    fn level(
        &mut self,
        _effects: &mut ActiveEffects<String>,
    ) -> Result<Self::Level, Self::Error> {
        Ok(())
    }
    fn is_client(
        &mut self,
        _effects: &mut ActiveEffects<String>,
        _level: Self::Level,
    ) -> Result<bool, Self::Error> {
        // Server side: currently_glowing consults the effect map and
        // the glowing tag, exactly Horizon's server branch.
        Ok(false)
    }
    fn glowing_tag(&self) -> bool {
        self.glowing_tag
    }
    fn write_glowing_tag(&mut self, value: bool) {
        self.glowing_tag = value;
    }
    fn read_flags(&self, _data: Self::Data) -> Result<u8, Self::Error> {
        Ok(self.shared_flags)
    }
    fn write_flags(
        &mut self,
        _effects: &mut ActiveEffects<String>,
        _data: Self::Data,
        flags: u8,
    ) -> Result<(), Self::Error> {
        self.shared_flags = flags;
        Ok(())
    }
}

/// Run Horizon's `update_dirty` over a production effect-name set and
/// return the harmonized presence for Bedrock metadata. Production
/// stores no ambient/visible bits (the MobEffect packet carries the
/// particles bool), so every stored effect is visible and non-ambient,
/// matching a plain potion/command application. `glowing_tag` is
/// Horizon's entity glowing tag (spectator outline source); Bedrock
/// callers without one pass `false`. Names that are not registered
/// effects are ignored: the mob caller passes every brain-memory key
/// (`home`, `flee_target`, `play_dead`, …), and only its `effect_*`
/// memories are effects — counting the rest inflated the particle
/// list and forced the ambient value off. Instantaneous effects
/// (`instant_health`/`instant_damage`, aliases `healing`/`harming`)
/// are likewise not active effects: Horizon's `addEffect` applies
/// them immediately and never stores them in the active map (the
/// production player/mob apply arms do the same), so a stale or
/// restored instant key must not enter the sync as a visible
/// particle effect. (`saturation` is instantaneous in Java but a
/// stored timed effect on Bedrock, so it stays.)
pub fn bedrock_presence<'a>(
    effect_names: impl IntoIterator<Item = &'a str>,
    glowing_tag: bool,
) -> BedrockPresence {
    let mut effects = ActiveEffects::<String>::default();
    // Dedupe state without a heap allocation on this metadata hot
    // path: Bedrock effect ids are small positives (1..=36 in the
    // `effect_notifications` table), so a bitmask covers them; the
    // overflow list stays empty (unallocated) unless a future table
    // grows past the mask, keeping dedupe exact for any id.
    let mut seen_mask: u64 = 0;
    let mut seen_overflow: Vec<i64> = Vec::new();
    // Same idea for the Java-only effects, which have no Bedrock
    // id to dedupe on: one bit per `java_only_effect_index`.
    // Without it, duplicate spellings (`glowing`/`effect_glowing`)
    // each allocated two `String`s and overwrote the same map key
    // with an identical instance.
    let mut seen_java_mask: u32 = 0;
    // Presence-critical ids, resolved lazily on the first
    // Bedrock-id effect so a metadata build with none (the
    // common mob case: brain memories only) pays no lookup.
    let mut critical_ids = None;
    for name in effect_names {
        let bare = bare_effect_name(name);
        let bare: &str = &bare;
        // A residual prefix means the spelling repeated one
        // (`effect_effect_…`, `minecraft:minecraft:…`): not a
        // production spelling. Reject here, because
        // `bedrock_effect_id` strips prefixes again and would
        // otherwise resolve the repeated spelling anyway.
        if bare.starts_with("minecraft:") || bare.starts_with("effect_") {
            continue;
        }
        if matches!(
            bare,
            "instant_health" | "instant_damage" | "healing" | "harming"
        ) {
            continue;
        }
        // Alias spellings (`jump`/`jump_boost`,
        // `fatigue`/`mining_fatigue`, mob `hero`/`village_hero`)
        // denote one effect: dedupe on the Bedrock id from its
        // single-owner table so the particle count is not
        // inflated. Java-only effects have no id and dedupe on
        // their `java_only_effect_index` bit below.
        let mut canonical_invisibility = false;
        match crate::effect_notifications::bedrock_effect_id(bare) {
            Some(id) => {
                let (invisibility_id, instant_health_id, instant_damage_id) =
                    *critical_ids.get_or_insert_with(presence_critical_ids);
                // Instantaneous by id, not only by the spellings
                // rejected above: any other alias the owner table
                // resolves to an instant id is still not an
                // active effect.
                if Some(id) == instant_health_id || Some(id) == instant_damage_id {
                    continue;
                }
                canonical_invisibility = Some(id) == invisibility_id;
                if (0..64).contains(&id) {
                    let bit = 1u64 << id;
                    if seen_mask & bit != 0 {
                        continue;
                    }
                    seen_mask |= bit;
                } else if seen_overflow.contains(&id) {
                    continue;
                } else {
                    seen_overflow.push(id);
                }
            }
            None => {
                let Some(index) = java_only_effect_index(bare) else {
                    continue;
                };
                let bit = 1u32 << index;
                if seen_java_mask & bit != 0 {
                    continue;
                }
                seen_java_mask |= bit;
            }
        }
        // Store invisibility under its canonical name even when
        // it arrived under an alias spelling: `has_effect` reads
        // the shared-flag bit back by exact stored name, so an
        // alias key counted a particle without setting INVISIBLE.
        let bare = if canonical_invisibility {
            "invisibility".to_owned()
        } else {
            bare.to_owned()
        };
        effects.entries.put(
            bare.clone(),
            EffectInstance::new(
                bare,
                Details {
                    duration: 1,
                    amplifier: 0,
                    ambient: false,
                    visible: true,
                    show_icon: true,
                },
                None,
            ),
        );
    }
    let mut world = BedrockSyncWorld {
        shared_flags: 0,
        glowing_tag,
        // Allocation-free empty slice; see `remove_particles`.
        particles: Arc::default(),
        ambient: false,
    };
    // Infallible adapter; dirty starts true (LivingEntity construction).
    let _ = update_dirty(&mut effects, &mut world);
    BedrockPresence {
        invisible: world.shared_flags & (1 << 5) != 0,
        glowing: world.shared_flags & (1 << 6) != 0,
        ambient: world.ambient,
        particles: world.particles.len(),
    }
}

#[cfg(test)]
mod bedrock_presence_tests {
    use super::{bedrock_presence, BedrockSyncWorld, EffectSyncWorld};

    #[test]
    fn empty_effects_clear_presence() {
        let p = bedrock_presence([], false);
        assert!(!p.invisible && !p.glowing && !p.ambient && p.particles == 0);
    }

    #[test]
    fn invisibility_sets_bedrock_flag_bit() {
        // Player-state spelling and mob brain-memory spelling agree.
        for name in ["invisibility", "effect_invisibility", "minecraft:invisibility"] {
            let p = bedrock_presence([name], false);
            assert!(p.invisible, "{name}");
            assert!(!p.glowing);
            assert_eq!(p.particles, 1);
            assert!(!p.ambient);
        }
    }

    #[test]
    fn noncanonical_spellings_still_set_invisible() {
        // Restored/external names are not canonicalized upstream:
        // case and `effect_`/`minecraft:` prefix order must not
        // drop the effect (and with it the INVISIBLE wire bit).
        for name in [
            "Minecraft:Invisibility",
            "INVISIBILITY",
            "effect_minecraft:invisibility",
            "Effect_Invisibility",
        ] {
            let p = bedrock_presence([name], false);
            assert!(p.invisible, "{name}");
            assert_eq!(p.particles, 1, "{name}");
        }
        // A foreign namespace is still not a vanilla effect.
        let p = bedrock_presence(["custom:invisibility"], false);
        assert!(!p.invisible);
        assert_eq!(p.particles, 0);
    }

    #[test]
    fn prefix_case_only_spellings_resolve_like_lowercase() {
        // Regression for case-insensitive prefix stripping in
        // `bare_effect_name`: uppercase confined to a prefix (or
        // to the shortened `hero` key) resolves exactly as the
        // lowercase spelling, while a repeated prefix in any
        // case still leaves a residual prefix and is rejected,
        // and a foreign namespace stays foreign.
        for name in [
            "Effect_invisibility",
            "EFFECT_invisibility",
            "Minecraft:invisibility",
            "MINECRAFT:effect_invisibility",
            "effect_MINECRAFT:invisibility",
        ] {
            let p = bedrock_presence([name], false);
            assert!(p.invisible, "{name}");
            assert_eq!(p.particles, 1, "{name}");
        }
        for name in ["Effect_Hero", "EFFECT_HERO", "HERO"] {
            let p = bedrock_presence([name], false);
            assert_eq!(p.particles, 1, "{name}");
            assert!(!p.invisible && !p.glowing, "{name}");
        }
        for name in [
            "EFFECT_EFFECT_INVISIBILITY",
            "Minecraft:Minecraft:Invisibility",
            "Custom:Invisibility",
        ] {
            let p = bedrock_presence([name], false);
            assert!(!p.invisible, "{name}");
            assert_eq!(p.particles, 0, "{name}");
        }
    }

    #[test]
    fn repeated_prefixes_are_not_effects() {
        // One namespace and one mob-store prefix, in either order,
        // resolve; repeating either is not a production spelling
        // (the sibling owners reject it), so it must not set the
        // INVISIBLE/glowing bits or count a particle.
        for name in [
            "minecraft:effect_invisibility",
            "effect_minecraft:invisibility",
        ] {
            let p = bedrock_presence([name], false);
            assert!(p.invisible, "{name}");
            assert_eq!(p.particles, 1, "{name}");
        }
        for name in [
            "effect_effect_invisibility",
            "minecraft:minecraft:invisibility",
            "effect_minecraft:effect_invisibility",
            "minecraft:effect_minecraft:invisibility",
            "effect_effect_glowing",
        ] {
            let p = bedrock_presence([name], false);
            assert!(!p.invisible, "{name}");
            assert!(!p.glowing, "{name}");
            assert_eq!(p.particles, 0, "{name}");
        }
    }

    #[test]
    fn invisibility_alias_cannot_count_without_flag() {
        // Dedupe keys on the Bedrock id while `has_effect` reads
        // the INVISIBLE bit back by exact stored name, so an
        // alias spelling of invisibility stored verbatim counted
        // a particle without setting the bit — and, arriving
        // first, deduped the canonical spelling away. The alias
        // is now stored canonically by id. This pins the
        // invariant without assuming the owner table registers
        // the alias: if it resolves, flag and particle agree;
        // if it does not, it counts nothing. Alias plus
        // canonical together must set the flag either way.
        for name in [
            "invisible",
            "effect_invisible",
            "minecraft:invisible",
            "INVISIBLE",
        ] {
            let p = bedrock_presence([name], false);
            assert_eq!(p.invisible, p.particles == 1, "{name}");
            assert!(p.particles <= 1, "{name}");
        }
        for names in [
            ["invisible", "invisibility"],
            ["invisibility", "invisible"],
            ["effect_invisible", "minecraft:invisibility"],
        ] {
            let p = bedrock_presence(names, false);
            assert!(p.invisible, "{names:?}");
            assert_eq!(p.particles, 1, "{names:?}");
        }
    }

    #[test]
    fn glowing_and_tag_drive_glowing_bit() {
        assert!(bedrock_presence(["effect_glowing"], false).glowing);
        assert!(bedrock_presence(["speed"], true).glowing);
        assert!(!bedrock_presence(["speed"], false).glowing);
    }

    #[test]
    fn particles_count_visible_effects() {
        let p = bedrock_presence(["speed", "effect_poison", "invisibility"], false);
        assert_eq!(p.particles, 3);
        assert!(p.invisible);
    }

    #[test]
    fn non_effect_brain_memories_are_not_effects() {
        // The mob caller passes every brain-memory key; only the
        // `effect_*` ones may enter Horizon's active-effect map.
        let p = bedrock_presence(
            ["home", "flee_target", "play_dead", "job_site"],
            false,
        );
        assert!(!p.invisible && !p.glowing);
        assert_eq!(p.particles, 0);
        let p = bedrock_presence(
            ["home", "effect_invisibility", "rolled"],
            false,
        );
        assert!(p.invisible);
        assert_eq!(p.particles, 1);
    }

    #[test]
    fn shortened_and_java_only_effects_still_count() {
        // Mob store spelling `effect_hero`, and Java-only effects
        // with no Bedrock id (glowing drives the glowing bit).
        let p = bedrock_presence(
            ["effect_hero", "effect_glowing", "effect_luck"],
            false,
        );
        assert!(p.glowing);
        assert_eq!(p.particles, 3);
    }

    #[test]
    fn duplicate_java_only_spellings_count_once() {
        // Java-only effects have no Bedrock id to dedupe on, so
        // they dedupe on their own index: every spelling of one
        // such effect counts once, and distinct Java-only effects
        // still count separately.
        let p = bedrock_presence(
            [
                "glowing",
                "effect_glowing",
                "minecraft:glowing",
                "GLOWING",
                "luck",
                "effect_luck",
                "unluck",
                "dolphins_grace",
                "breath_of_the_nautilus",
                "effect_breath_of_the_nautilus",
            ],
            false,
        );
        assert!(p.glowing);
        assert!(!p.invisible);
        assert_eq!(p.particles, 5);
    }

    #[test]
    fn alias_spellings_count_as_one_effect() {
        // `jump`/`jump_boost`, `fatigue`/`mining_fatigue` and mob
        // `hero`/`village_hero` are single effects under alias
        // spellings; the particle count must not double-count.
        let p = bedrock_presence(
            [
                "effect_jump",
                "jump_boost",
                "fatigue",
                "mining_fatigue",
                "effect_hero",
                "village_hero",
            ],
            false,
        );
        assert_eq!(p.particles, 3);
    }

    #[test]
    fn full_effect_table_dedupes_by_id_and_presence_scan_finds_late_effects() {
        // Regression for the allocation-free dedupe/presence path:
        // every Bedrock id in the table (1..=36, minus the two
        // instantaneous effects) plus the Java-only glowing/luck
        // count once each, alias spellings of already-seen ids do
        // not inflate the count, and invisibility/glowing placed
        // after many other effects are still found.
        let p = bedrock_presence(
            [
                "speed",
                "slowness",
                "haste",
                "mining_fatigue",
                "strength",
                "jump_boost",
                "nausea",
                "regeneration",
                "resistance",
                "fire_resistance",
                "water_breathing",
                "blindness",
                "night_vision",
                "hunger",
                "weakness",
                "poison",
                "wither",
                "health_boost",
                "absorption",
                "saturation",
                "levitation",
                "fatal_poison",
                "conduit_power",
                "slow_falling",
                "bad_omen",
                "hero_of_the_village",
                "darkness",
                "trial_omen",
                "raid_omen",
                "wind_charged",
                "weaving",
                "oozing",
                "infested",
                // Aliases of ids already seen above.
                "jump",
                "fatigue",
                "confusion",
                "regen",
                "damage_resistance",
                "village_hero",
                "effect_hero",
                // Instantaneous: never active effects.
                "instant_health",
                "harming",
                // Java-only, then invisibility last.
                "effect_luck",
                "effect_glowing",
                "effect_invisibility",
            ],
            false,
        );
        assert_eq!(p.particles, 36);
        assert!(p.invisible);
        assert!(p.glowing);
        assert!(!p.ambient);
    }

    #[test]
    fn instantaneous_effects_are_not_active_effects() {
        // Horizon applies instant health/damage immediately and
        // never stores them in the active map (production player
        // and mob apply arms do the same), so a stale/restored
        // instant key — under any spelling — contributes no
        // particle and does not force the ambient value off.
        // Bedrock's timed `saturation` still counts.
        for name in [
            "instant_health",
            "healing",
            "effect_instant_damage",
            "minecraft:harming",
            "Instant_Health",
            // Further alias spellings: rejected by instant id
            // when the owner table resolves them, and not
            // effects at all when it does not; either way they
            // must never count as a timed visible effect.
            "heal",
            "harm",
            "effect_heal",
            "minecraft:harm",
            "instant_healing",
            "instant_harming",
        ] {
            let p = bedrock_presence([name], false);
            assert_eq!(p.particles, 0, "{name}");
            assert!(!p.invisible && !p.glowing, "{name}");
        }
        let p = bedrock_presence(["instant_health", "invisibility"], false);
        assert!(p.invisible);
        assert_eq!(p.particles, 1);
        let p = bedrock_presence(["heal", "invisibility"], false);
        assert!(p.invisible);
        assert_eq!(p.particles, 1);
        assert_eq!(bedrock_presence(["harm", "speed"], false).particles, 1);
        assert_eq!(bedrock_presence(["saturation"], false).particles, 1);
    }

    #[test]
    fn particles_use_registered_factory_not_placeholder() {
        // Per-effect identity must come from the factory owner:
        // invisibility's registered colour (ambient alpha when
        // ambient), trial_omen's constant override, and the
        // constant fallback only for Bedrock-only fatal_poison.
        let world = BedrockSyncWorld {
            shared_flags: 0,
            glowing_tag: false,
            particles: std::sync::Arc::from([]),
            ambient: false,
        };
        let p = world
            .particle(&"invisibility".to_owned(), false)
            .unwrap();
        assert_eq!(p.data().kind, "minecraft:entity_effect");
        assert_eq!(p.data().color, Some(0xff00_0000 | 16185078));
        let p = world
            .particle(&"invisibility".to_owned(), true)
            .unwrap();
        assert_eq!(
            p.data().color,
            Some((u32::from(crate::effect_particles::AMBIENT_ALPHA) << 24) | 16185078)
        );
        let p = world.particle(&"trial_omen".to_owned(), false).unwrap();
        assert_eq!(p.data().kind, "minecraft:trial_omen");
        assert_eq!(p.data().color, None);
        let p = world.particle(&"fatal_poison".to_owned(), false).unwrap();
        assert_eq!(p.data().kind, "minecraft:entity_effect");
        assert_eq!(p.data().color, None);
    }

    /// Client-side world whose synced values must survive
    /// `update_dirty` untouched (Horizon `updateDirtyEffects`
    /// recomputes them only on the server).
    struct ClientWorld {
        flags: u8,
        particles: usize,
        ambient: bool,
        client: bool,
        /// Simulate an effect added reentrantly by a sync callback:
        /// writing the shared flags re-marks the map dirty.
        remark_dirty: bool,
        /// Simulate a failing sync step (`level` lookup errors).
        fail_level: bool,
    }

    impl EffectSyncWorld<String> for ClientWorld {
        type Error = &'static str;
        type Data = ();
        type Level = ();

        fn data(&self) -> Self::Data {}
        fn store_particles(
            &mut self,
            _effects: &mut crate::active_effects::ActiveEffects<String>,
            _data: Self::Data,
            particles: std::sync::Arc<[crate::effect_particles::Particle]>,
        ) -> Result<(), Self::Error> {
            self.particles = particles.len();
            Ok(())
        }
        fn store_ambient(
            &mut self,
            _effects: &mut crate::active_effects::ActiveEffects<String>,
            _data: Self::Data,
            ambient: bool,
        ) -> Result<(), Self::Error> {
            self.ambient = ambient;
            Ok(())
        }
        fn particle(
            &self,
            effect: &String,
            ambient: bool,
        ) -> Result<crate::effect_particles::Particle, Self::Error> {
            Ok(crate::effect_particles::vanilla_particle(effect, ambient)
                .expect("registered effect"))
        }
        fn has_effect(
            &mut self,
            effects: &mut crate::active_effects::ActiveEffects<String>,
            kind: super::Presence,
        ) -> Result<bool, Self::Error> {
            let wanted = match kind {
                super::Presence::Invisibility => "invisibility",
                super::Presence::Glowing => "glowing",
            };
            Ok(effects.has(&wanted.to_owned()))
        }
        fn level(
            &mut self,
            _effects: &mut crate::active_effects::ActiveEffects<String>,
        ) -> Result<Self::Level, Self::Error> {
            if self.fail_level {
                Err("level lookup failed")
            } else {
                Ok(())
            }
        }
        fn is_client(
            &mut self,
            _effects: &mut crate::active_effects::ActiveEffects<String>,
            _level: Self::Level,
        ) -> Result<bool, Self::Error> {
            Ok(self.client)
        }
        fn glowing_tag(&self) -> bool {
            true
        }
        fn write_glowing_tag(&mut self, _value: bool) {}
        fn read_flags(&self, _data: Self::Data) -> Result<u8, Self::Error> {
            Ok(self.flags)
        }
        fn write_flags(
            &mut self,
            effects: &mut crate::active_effects::ActiveEffects<String>,
            _data: Self::Data,
            flags: u8,
        ) -> Result<(), Self::Error> {
            self.flags = flags;
            if self.remark_dirty {
                effects.dirty = true;
            }
            Ok(())
        }
    }

    #[test]
    fn client_update_dirty_keeps_server_synced_values() {
        // Local map says invisible + glowing, but on a client
        // Horizon's dirty update must not recompute the synced
        // flags/particles/ambient from it; it only clears dirty.
        let mut effects = crate::active_effects::ActiveEffects::<String>::default();
        for name in ["invisibility", "glowing"] {
            effects.entries.put(
                name.to_owned(),
                crate::status_effect::EffectInstance::new(
                    name.to_owned(),
                    crate::status_effect::Details {
                        duration: 1,
                        amplifier: 0,
                        ambient: false,
                        visible: true,
                        show_icon: true,
                    },
                    None,
                ),
            );
        }
        assert!(effects.dirty);
        let mut world = ClientWorld {
            flags: 1 << 7,
            particles: 7,
            ambient: true,
            client: true,
            remark_dirty: false,
            fail_level: false,
        };
        super::update_dirty(&mut effects, &mut world).unwrap();
        assert!(!effects.dirty);
        assert_eq!(world.flags, 1 << 7);
        assert_eq!(world.particles, 7);
        assert!(world.ambient);
    }

    #[test]
    fn update_dirty_keeps_dirty_remarked_during_sync() {
        // Horizon clears `effectsDirty` before syncing, so an
        // effect added reentrantly by a sync callback (which
        // re-marks dirty) is picked up by the next update instead
        // of having its mark swallowed by this one.
        let mut effects = crate::active_effects::ActiveEffects::<String>::default();
        effects.entries.put(
            "invisibility".to_owned(),
            crate::status_effect::EffectInstance::new(
                "invisibility".to_owned(),
                crate::status_effect::Details {
                    duration: 1,
                    amplifier: 0,
                    ambient: false,
                    visible: true,
                    show_icon: true,
                },
                None,
            ),
        );
        assert!(effects.dirty);
        let mut world = ClientWorld {
            flags: 0,
            particles: 0,
            ambient: false,
            client: false,
            remark_dirty: true,
            fail_level: false,
        };
        super::update_dirty(&mut effects, &mut world).unwrap();
        assert_eq!(world.flags & (1 << 5), 1 << 5);
        assert!(effects.dirty);
    }

    #[test]
    fn update_dirty_keeps_dirty_when_sync_fails() {
        // Clearing dirty before the sync (for reentrant re-marks)
        // must not swallow the mark when a sync step errors: the
        // presence change is still unsynced, so the next update
        // has to retry it instead of seeing a clean map.
        let mut effects = crate::active_effects::ActiveEffects::<String>::default();
        effects.entries.put(
            "invisibility".to_owned(),
            crate::status_effect::EffectInstance::new(
                "invisibility".to_owned(),
                crate::status_effect::Details {
                    duration: 1,
                    amplifier: 0,
                    ambient: false,
                    visible: true,
                    show_icon: true,
                },
                None,
            ),
        );
        assert!(effects.dirty);
        let mut world = ClientWorld {
            flags: 0,
            particles: 0,
            ambient: false,
            client: false,
            remark_dirty: false,
            fail_level: true,
        };
        assert!(super::update_dirty(&mut effects, &mut world).is_err());
        assert!(effects.dirty);
        assert_eq!(world.flags & (1 << 5), 0);
        // Retry with the failure gone syncs and clears dirty.
        world.fail_level = false;
        super::update_dirty(&mut effects, &mut world).unwrap();
        assert!(!effects.dirty);
        assert_eq!(world.flags & (1 << 5), 1 << 5);
        assert_eq!(world.particles, 1);
    }

    #[test]
    fn synchronize_particles_skips_invisible_and_stores_ambient() {
        // Pins the pre-sized collect in `synchronize_particles`:
        // invisible effects contribute no particle, one visible
        // non-ambient effect forces the stored ambient value off,
        // and an all-invisible set stores the empty list with
        // ambient on (Horizon's all-match over `!visible || ambient`).
        fn effects_with(
            specs: &[(&str, bool, bool)],
        ) -> crate::active_effects::ActiveEffects<String> {
            let mut effects = crate::active_effects::ActiveEffects::<String>::default();
            for &(name, visible, ambient) in specs {
                effects.entries.put(
                    name.to_owned(),
                    crate::status_effect::EffectInstance::new(
                        name.to_owned(),
                        crate::status_effect::Details {
                            duration: 1,
                            amplifier: 0,
                            ambient,
                            visible,
                            show_icon: true,
                        },
                        None,
                    ),
                );
            }
            effects
        }
        let mut world = ClientWorld {
            flags: 0,
            particles: 7,
            ambient: true,
            client: false,
            remark_dirty: false,
            fail_level: false,
        };
        let mut effects = effects_with(&[("speed", true, false), ("poison", false, false)]);
        super::synchronize_particles(&mut effects, &mut world).unwrap();
        assert_eq!(world.particles, 1);
        assert!(!world.ambient);

        world.particles = 7;
        world.ambient = false;
        let mut effects = effects_with(&[("speed", true, true), ("poison", false, false)]);
        super::synchronize_particles(&mut effects, &mut world).unwrap();
        assert_eq!(world.particles, 1);
        assert!(world.ambient);

        world.particles = 7;
        world.ambient = false;
        let mut effects = effects_with(&[("poison", false, false), ("wither", false, false)]);
        super::synchronize_particles(&mut effects, &mut world).unwrap();
        assert_eq!(world.particles, 0);
        assert!(world.ambient);
    }

    #[test]
    fn update_invisibility_empty_clears_stale_ambient() {
        // Regression: the empty branch bypasses
        // `synchronize_particles`, so it must clear the ambient
        // value itself; otherwise removing the last (ambient)
        // effect left ambient on with no particles, while the
        // glowing bit is not this function's to clear.
        let mut effects = crate::active_effects::ActiveEffects::<String>::default();
        let mut world = ClientWorld {
            flags: (1 << 5) | (1 << 6),
            particles: 7,
            ambient: true,
            client: false,
            remark_dirty: false,
            fail_level: false,
        };
        super::update_invisibility(&mut effects, &mut world).unwrap();
        assert_eq!(world.particles, 0);
        assert!(!world.ambient);
        assert_eq!(world.flags, 1 << 6);
    }
}
