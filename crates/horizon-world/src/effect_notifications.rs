//! Base LivingEntity effect eligibility, attribute refresh and passenger updates.
//!
//! Wiring status (live tree): only `bedrock_effect_id` has a production
//! caller, via `effect_sync::bedrock_presence` (mob/player metadata
//! invisibility in `src/entities.rs` / `src/packets.rs`). The generic
//! Horizon callbacks above the Bedrock section and the Bedrock plan
//! builders below it have no production caller yet; they are kept `pub`
//! for the integrator, not because they are live. The duplicate table
//! and hand-built sends in `src/packets.rs` (`effect_id`,
//! `mob_effect_packet`) remain the wire owner until the integrator
//! wires these plans in and deletes that duplicate.
use {
    crate::{
        active_effects::{ActiveEffects, EffectHooks},
        object_open_set::{CursorError, ObjectKey, ObjectOpenSet},
        status_effect::EffectInstance,
    },
    horizon_core::java_hash_map::JavaKey,
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImmunityTag {
    Infested,
    Oozing,
    PoisonAndRegeneration,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RestrictedEffect {
    Infested,
    Oozing,
    Regeneration,
    Poison,
}
pub trait EligibilityWorld<H> {
    type Error;
    fn has_immunity_tag(
        &mut self,
        storage: &mut ActiveEffects<H>,
        tag: ImmunityTag,
    ) -> Result<bool, Self::Error>;
    fn is_restricted_effect(&self, effect: &H, kind: RestrictedEffect) -> bool;
}
pub fn can_be_affected<H, W: EligibilityWorld<H>>(
    storage: &mut ActiveEffects<H>,
    instance: &EffectInstance<H>,
    world: &mut W,
) -> Result<bool, W::Error> {
    // These branches are exclusive, even when the actor belongs to several tags.
    if world.has_immunity_tag(storage, ImmunityTag::Infested)? {
        Ok(!world.is_restricted_effect(&instance.read().effect, RestrictedEffect::Infested))
    } else if world.has_immunity_tag(storage, ImmunityTag::Oozing)? {
        Ok(!world.is_restricted_effect(&instance.read().effect, RestrictedEffect::Oozing))
    } else if world.has_immunity_tag(storage, ImmunityTag::PoisonAndRegeneration)? {
        let data = instance.read();
        Ok(
            !world.is_restricted_effect(&data.effect, RestrictedEffect::Regeneration)
                && !world.is_restricted_effect(&data.effect, RestrictedEffect::Poison),
        )
    } else {
        Ok(true)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EffectPacket<H> {
    Update {
        entity: i32,
        effect: H,
        amplifier: i32,
        duration: i32,
        flags: u8,
    },
    Remove {
        entity: i32,
        effect: H,
    },
}
impl<H: Clone> EffectPacket<H> {
    pub fn update(entity: i32, instance: &EffectInstance<H>, blend: bool) -> Self {
        let data = instance.read();
        Self::Update {
            entity,
            effect: data.effect.clone(),
            amplifier: data.details.amplifier,
            duration: data.details.duration,
            flags: u8::from(data.details.ambient)
                | (u8::from(data.details.visible) << 1)
                | (u8::from(data.details.show_icon) << 2)
                | (u8::from(blend) << 3),
        }
    }
}
/// Attribute maps, pending-update sets and connections are stable handles. A
/// callback may switch the actor's current handle without changing a captured one.
pub trait NotificationWorld<H: JavaKey + Clone>: EffectHooks<H> {
    type Attributes: Copy;
    type UpdateSet: Copy;
    type AttributeInstance: ObjectKey + Clone;
    type Attribute;
    type Passenger: Copy;
    type Connection: Copy;
    fn attributes(
        &mut self,
        storage: &mut ActiveEffects<H>,
    ) -> Result<Self::Attributes, Self::Error>;
    fn add_modifiers(
        &mut self,
        storage: &mut ActiveEffects<H>,
        effect: H,
        attributes: Self::Attributes,
        amplifier: i32,
    ) -> Result<(), Self::Error>;
    fn remove_modifiers(
        &mut self,
        storage: &mut ActiveEffects<H>,
        effect: H,
        attributes: Self::Attributes,
    ) -> Result<(), Self::Error>;
    fn pending_updates(
        &mut self,
        storage: &mut ActiveEffects<H>,
        attributes: Self::Attributes,
    ) -> Result<Self::UpdateSet, Self::Error>;
    fn update_set(&self, set: Self::UpdateSet) -> &ObjectOpenSet<Self::AttributeInstance>;
    fn update_set_mut(
        &mut self,
        set: Self::UpdateSet,
    ) -> &mut ObjectOpenSet<Self::AttributeInstance>;
    fn iterator_error(error: CursorError) -> Self::Error;
    /// None preserves a native null member's failure at getAttribute.
    fn attribute_of(
        &mut self,
        storage: &mut ActiveEffects<H>,
        instance: Option<Self::AttributeInstance>,
    ) -> Result<Self::Attribute, Self::Error>;
    fn attribute_updated(
        &mut self,
        storage: &mut ActiveEffects<H>,
        attribute: Self::Attribute,
    ) -> Result<(), Self::Error>;
    /// Entity.getPassengers is final and returns its current immutable list.
    fn passengers(&self) -> Vec<Self::Passenger>;
    fn is_server_player(&self, passenger: Self::Passenger) -> bool;
    /// Direct ServerPlayer.connection field access before the virtual getId call.
    fn connection(&self, passenger: Self::Passenger) -> Self::Connection;
    fn entity_id(&mut self, storage: &mut ActiveEffects<H>) -> Result<i32, Self::Error>;
    fn send_packet(
        &mut self,
        storage: &mut ActiveEffects<H>,
        connection: Self::Connection,
        packet: EffectPacket<H>,
    ) -> Result<(), Self::Error>;
    fn send_effect_to_passengers(
        &mut self,
        storage: &mut ActiveEffects<H>,
        instance: &EffectInstance<H>,
    ) -> Result<(), Self::Error>
    where
        Self: Sized,
    {
        send_to_passengers(storage, instance, self)
    }
}
pub fn send_to_passengers<H: JavaKey + Clone, W: NotificationWorld<H>>(
    storage: &mut ActiveEffects<H>,
    instance: &EffectInstance<H>,
    world: &mut W,
) -> Result<(), W::Error> {
    for passenger in world.passengers() {
        if world.is_server_player(passenger) {
            let connection = world.connection(passenger);
            let entity = world.entity_id(storage)?;
            let packet = EffectPacket::update(entity, instance, false);
            world.send_packet(storage, connection, packet)?;
        }
    }
    Ok(())
}
pub fn refresh_attributes<H: JavaKey + Clone, W: NotificationWorld<H>>(
    storage: &mut ActiveEffects<H>,
    world: &mut W,
) -> Result<(), W::Error> {
    let attributes = world.attributes(storage)?;
    let updates = world.pending_updates(storage, attributes)?;
    let mut cursor = world.update_set(updates).cursor();
    while cursor.has_next() {
        let instance = world
            .update_set(updates)
            .next(&mut cursor)
            .map_err(W::iterator_error)?;
        let attribute = world.attribute_of(storage, instance)?;
        world.attribute_updated(storage, attribute)?;
    }
    world.update_set_mut(updates).clear();
    Ok(())
}
pub fn on_added<H: JavaKey + Clone, W: NotificationWorld<H>>(
    storage: &mut ActiveEffects<H>,
    instance: &EffectInstance<H>,
    world: &mut W,
) -> Result<(), W::Error> {
    let level = world.level(storage)?;
    if !world.is_client(storage, level)? {
        storage.dirty = true;
        let effect = instance.read().effect.clone();
        let attributes = world.attributes(storage)?;
        let amplifier = instance.read().details.amplifier;
        world.add_modifiers(storage, effect, attributes, amplifier)?;
        world.send_effect_to_passengers(storage, instance)?;
    }
    Ok(())
}
pub fn on_updated<H: JavaKey + Clone, W: NotificationWorld<H>>(
    storage: &mut ActiveEffects<H>,
    instance: &EffectInstance<H>,
    reapply: bool,
    world: &mut W,
) -> Result<(), W::Error> {
    let level = world.level(storage)?;
    if world.is_client(storage, level)? {
        return Ok(());
    }
    storage.dirty = true;
    if reapply {
        let effect = instance.read().effect.clone();
        let attributes = world.attributes(storage)?;
        world.remove_modifiers(storage, effect.clone(), attributes)?;
        let attributes = world.attributes(storage)?;
        let amplifier = instance.read().details.amplifier;
        world.add_modifiers(storage, effect, attributes, amplifier)?;
        refresh_attributes(storage, world)?;
    }
    world.send_effect_to_passengers(storage, instance)
}
pub fn on_removed<H: JavaKey + Clone, W: NotificationWorld<H>>(
    storage: &mut ActiveEffects<H>,
    instances: &[EffectInstance<H>],
    world: &mut W,
) -> Result<(), W::Error> {
    let level = world.level(storage)?;
    if world.is_client(storage, level)? {
        return Ok(());
    }
    storage.dirty = true;
    // Horizon removes every effect's modifiers first, then notifies
    // passenger-major (each ServerPlayer passenger gets every removal
    // before the next passenger); interleaving removal and sends per
    // effect left later modifiers in place if an early send failed.
    for instance in instances {
        let effect = instance.read().effect.clone();
        let attributes = world.attributes(storage)?;
        world.remove_modifiers(storage, effect, attributes)?;
    }
    for passenger in world.passengers() {
        if world.is_server_player(passenger) {
            for instance in instances {
                let connection = world.connection(passenger);
                let entity = world.entity_id(storage)?;
                let effect = instance.read().effect.clone();
                world.send_packet(storage, connection, EffectPacket::Remove { entity, effect })?;
            }
        }
    }
    refresh_attributes(storage, world)
}

// ---------------------------------------------------------------------------
// Bedrock boundary (protocol 766 / 1.21.50 harmonization of the Horizon
// LivingEntity + ServerPlayer effect-notification logic above).
//
// Java sends ClientboundUpdateMobEffectPacket /
// ClientboundRemoveMobEffectPacket to every ServerPlayer passenger (base
// LivingEntity, copied above as `send_to_passengers` / `on_removed`) and
// only then to the ServerPlayer itself: each ServerPlayer override calls
// `super` first and sends its own packet afterwards. Bedrock has the single
// MobEffect packet: event 1 = add, 2 = modify, 3 = remove, carrying
// runtime id, Bedrock effect id, amplifier, a particles bool and duration
// in ticks. There is no ambient / show-icon / blend byte on the 766 wire,
// so only `visible` survives, as `particles`. This section is the
// intended single owner of that translation plus the `canBeAffected`
// immunity-tag rule, but only `bedrock_effect_id` is wired today (see
// module doc); the plan builders and eligibility rule below have no
// production caller, and `packets::effect_id` / the hand-built
// MobEffect sends in `server.rs` are still the live duplicate.

/// Bedrock MobEffect event ids (766).
pub const BEDROCK_EFFECT_ADD: u8 = 1;
pub const BEDROCK_EFFECT_MODIFY: u8 = 2;
pub const BEDROCK_EFFECT_REMOVE: u8 = 3;

/// Normalize a production effect spelling to the bare name: mob brain
/// memories store `effect_<name>` (shortened `effect_hero` for
/// hero_of_the_village), player state stores the bare or
/// `minecraft:`-prefixed name. `effect_sync` normalizes before calling
/// today, but this table must not return `None` (or miss a restricted
/// effect) for the spellings production actually stores. Restored/
/// external spellings are not canonicalized upstream (saved records
/// restore names verbatim), so — exactly as `effect_sync` /
/// `effect_particles` normalize them — case and prefix order must not
/// matter: `Minecraft:Poison` and `effect_minecraft:poison` denote the
/// same effect as `poison`. At most one namespace and one mob-store
/// prefix are stripped, so repeated prefixes and foreign namespaces
/// do not silently alias a vanilla effect.
fn bare_effect_name(name: &str) -> std::borrow::Cow<'_, str> {
    fn strip_prefix_ci<'a>(name: &'a str, prefix: &str) -> Option<&'a str> {
        let head = name.get(..prefix.len())?;
        head.eq_ignore_ascii_case(prefix)
            .then(|| &name[prefix.len()..])
    }
    fn strip_prefixes(mut name: &str) -> &str {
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
    // Strip prefixes case-insensitively first: when only a prefix (or
    // the shortened `hero` key) carries uppercase, the bare suffix is
    // already canonical and borrows instead of allocating a lowercased
    // copy of the whole spelling. Only a suffix that itself contains
    // uppercase allocates, and then only for the suffix.
    let bare = strip_prefixes(name);
    if bare.eq_ignore_ascii_case("hero") {
        std::borrow::Cow::Borrowed("hero_of_the_village")
    } else if bare.bytes().any(|b| b.is_ascii_uppercase()) {
        std::borrow::Cow::Owned(bare.to_ascii_lowercase())
    } else {
        std::borrow::Cow::Borrowed(bare)
    }
}

/// Bedrock effect id for a vanilla effect name (aliases included), or
/// `None` for an unknown name. Ids are the Bedrock 1.21.50 numbering
/// (conduit_power 26 .. infested 36), not the Java registry order.
pub fn bedrock_effect_id(name: &str) -> Option<i64> {
    // Fast path for the production caller, which already passes a
    // normalized bare name: a canonical/alias name is lowercase with
    // no prefix, so `bare_effect_name` would return it unchanged and
    // the direct table hit is the same id, without the uppercase
    // scan and prefix checks. Every canonical/alias name starts with
    // a lowercase letter, so spellings that do not (uppercase, junk)
    // skip the doomed direct match; a lowercase spelling that misses
    // the table (prefixed, `hero`, foreign namespace) falls through
    // to the normalization path below exactly as before.
    if name
        .as_bytes()
        .first()
        .is_some_and(|byte| byte.is_ascii_lowercase())
    {
        if let Some(id) = bedrock_effect_id_for_bare(name) {
            return Some(id);
        }
    }
    bedrock_effect_id_for_bare(&bare_effect_name(name))
}

/// Id for an already-normalized bare name (see `bare_effect_name`), so
/// callers that also need the bare name itself (removal dedupe) do not
/// normalize — and, for restored uppercase spellings, allocate — twice.
fn bedrock_effect_id_for_bare(bare: &str) -> Option<i64> {
    // Aliases share their canonical effect's arm, so a bare name is
    // matched once instead of an alias match followed by the table.
    Some(match bare {
        "speed" => 1,
        "slowness" => 2,
        "haste" => 3,
        "fatigue" | "mining_fatigue" => 4,
        "strength" => 5,
        "healing" | "instant_health" => 6,
        "harming" | "instant_damage" => 7,
        "jump" | "jump_boost" => 8,
        "confusion" | "nausea" => 9,
        "regen" | "regeneration" => 10,
        "damage_resistance" | "resistance" => 11,
        "fire_resistance" => 12,
        "water_breathing" => 13,
        "invisibility" => 14,
        "blindness" => 15,
        "night_vision" => 16,
        "hunger" => 17,
        "weakness" => 18,
        "poison" => 19,
        "wither" => 20,
        "health_boost" => 21,
        "absorption" => 22,
        "saturation" => 23,
        "levitation" => 24,
        "fatal_poison" => 25,
        "conduit_power" => 26,
        "slow_falling" => 27,
        "bad_omen" => 28,
        "village_hero" | "hero_of_the_village" => 29,
        "darkness" => 30,
        "trial_omen" => 31,
        "raid_omen" => 32,
        "wind_charged" => 33,
        "weaving" => 34,
        "oozing" => 35,
        "infested" => 36,
        _ => return None,
    })
}

/// The restricted effect a vanilla name denotes, if any (the
/// `MobEffects.INFESTED` / `OOZING` / `REGENERATION` / `POISON`
/// comparisons in Horizon's `canBeAffected`).
pub fn restricted_effect(name: &str) -> Option<RestrictedEffect> {
    let bare = bare_effect_name(name);
    Some(match &*bare {
        "infested" => RestrictedEffect::Infested,
        "oozing" => RestrictedEffect::Oozing,
        "regeneration" | "regen" => RestrictedEffect::Regeneration,
        "poison" => RestrictedEffect::Poison,
        _ => return None,
    })
}

/// Immunity-tag membership of the affected entity, resolved by the caller
/// from its entity type (`IMMUNE_TO_INFESTED`, `IMMUNE_TO_OOZING`,
/// `IMMUNE_TO_POISON_AND_REGENERATION` — e.g. undead for the last one).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImmunityTags {
    pub infested: bool,
    pub oozing: bool,
    pub poison_and_regeneration: bool,
}

/// Horizon `LivingEntity.canBeAffected`, Bedrock names: the tag branches
/// are exclusive and tested in this order, even when the entity belongs
/// to several tags.
pub fn can_be_affected_bedrock(tags: ImmunityTags, effect_name: &str) -> bool {
    if !tags.infested && !tags.oozing && !tags.poison_and_regeneration {
        // No immunity branch can block the effect; skip normalizing
        // the name (an allocation for restored uppercase spellings).
        return true;
    }
    let restricted = restricted_effect(effect_name);
    if tags.infested {
        restricted != Some(RestrictedEffect::Infested)
    } else if tags.oozing {
        restricted != Some(RestrictedEffect::Oozing)
    } else if tags.poison_and_regeneration {
        restricted != Some(RestrictedEffect::Regeneration)
            && restricted != Some(RestrictedEffect::Poison)
    } else {
        true
    }
}

/// One Bedrock MobEffect packet's fields, in wire order. `tick` is the
/// recipient-facing auth tick the packet layer stamps last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BedrockMobEffect {
    pub runtime_id: i64,
    pub event: u8,
    pub effect_id: i64,
    pub amplifier: i64,
    pub particles: bool,
    pub duration: i64,
    pub tick: u64,
}
impl BedrockMobEffect {
    /// `None` for an unknown effect name or an event other than
    /// add/modify/remove — the only MobEffect events on the 766 wire.
    pub fn new(
        runtime_id: i64,
        event: u8,
        effect_name: &str,
        amplifier: i64,
        particles: bool,
        duration: i64,
        tick: u64,
    ) -> Option<Self> {
        match event {
            BEDROCK_EFFECT_ADD | BEDROCK_EFFECT_MODIFY | BEDROCK_EFFECT_REMOVE => {}
            _ => return None,
        }
        Some(Self {
            runtime_id,
            event,
            effect_id: bedrock_effect_id(effect_name)?,
            amplifier,
            particles,
            duration,
            tick,
        })
    }
}

/// What one Horizon effect-lifecycle callback must do on Bedrock, in
/// order: mark the effect store dirty, apply/remove attribute modifiers,
/// send these MobEffect packets to these recipients, then refresh
/// attributes. `R` is the caller's recipient handle (a player session).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BedrockEffectNotification<'a, R> {
    pub dirty: bool,
    /// Effects whose attribute modifiers are removed, in order.
    pub remove_modifiers: Vec<&'a str>,
    /// Effects whose attribute modifiers are added, in order.
    pub add_modifiers: Vec<&'a str>,
    pub packets: Vec<(R, BedrockMobEffect)>,
    pub refresh_attributes: bool,
}
impl<R> Default for BedrockEffectNotification<'_, R> {
    fn default() -> Self {
        Self {
            dirty: false,
            remove_modifiers: Vec::new(),
            add_modifiers: Vec::new(),
            packets: Vec::new(),
            refresh_attributes: false,
        }
    }
}

/// Recipients in Horizon order: each player passenger first (base
/// LivingEntity), then the entity itself when it is a player (the
/// ServerPlayer override calls `super` before sending its own packet).
/// A passenger equal to the entity is not sent twice.
fn recipients<R: Copy + PartialEq>(
    self_player: Option<R>,
    passenger_players: &[R],
) -> Vec<R> {
    let mut out: Vec<R> = Vec::with_capacity(passenger_players.len() + 1);
    for &passenger in passenger_players {
        if Some(passenger) != self_player && !out.contains(&passenger) {
            out.push(passenger);
        }
    }
    if let Some(me) = self_player {
        out.push(me);
    }
    out
}

/// Horizon `onEffectAdded` (server side only): dirty, add modifiers,
/// notify player passengers, then self, with an add packet. No attribute
/// refresh — Horizon refreshes only on update/remove.
#[allow(clippy::too_many_arguments)]
pub fn on_added_bedrock<'a, R: Copy + PartialEq>(
    is_client: bool,
    runtime_id: i64,
    effect_name: &'a str,
    amplifier: i64,
    visible: bool,
    duration: i64,
    tick: u64,
    self_player: Option<R>,
    passenger_players: &[R],
) -> BedrockEffectNotification<'a, R> {
    let mut plan = BedrockEffectNotification::default();
    if is_client {
        return plan;
    }
    plan.dirty = true;
    plan.add_modifiers.push(effect_name);
    if let Some(packet) = BedrockMobEffect::new(
        runtime_id,
        BEDROCK_EFFECT_ADD,
        effect_name,
        amplifier,
        visible,
        duration,
        tick,
    ) {
        plan.packets = recipients(self_player, passenger_players)
            .into_iter()
            .map(|recipient| (recipient, packet))
            .collect();
    }
    plan
}

/// Horizon `onEffectUpdated`: dirty; when reapplying, remove then re-add
/// modifiers and refresh attributes; notify with a modify packet
/// (Bedrock event 2, where Java resends the update packet).
#[allow(clippy::too_many_arguments)]
pub fn on_updated_bedrock<'a, R: Copy + PartialEq>(
    is_client: bool,
    reapply: bool,
    runtime_id: i64,
    effect_name: &'a str,
    amplifier: i64,
    visible: bool,
    duration: i64,
    tick: u64,
    self_player: Option<R>,
    passenger_players: &[R],
) -> BedrockEffectNotification<'a, R> {
    let mut plan = BedrockEffectNotification::default();
    if is_client {
        return plan;
    }
    plan.dirty = true;
    if reapply {
        plan.remove_modifiers.push(effect_name);
        plan.add_modifiers.push(effect_name);
        plan.refresh_attributes = true;
    }
    if let Some(packet) = BedrockMobEffect::new(
        runtime_id,
        BEDROCK_EFFECT_MODIFY,
        effect_name,
        amplifier,
        visible,
        duration,
        tick,
    ) {
        plan.packets = recipients(self_player, passenger_players)
            .into_iter()
            .map(|recipient| (recipient, packet))
            .collect();
    }
    plan
}

/// Horizon `onEffectsRemoved`: dirty; remove every effect's modifiers,
/// then notify recipient-major (each player passenger gets every
/// removal, then self) with remove packets (amplifier/particles/
/// duration zeroed, as the local Bedrock sends do); refresh attributes
/// once at the end.
pub fn on_removed_bedrock<'a, R: Copy + PartialEq>(
    is_client: bool,
    runtime_id: i64,
    effect_names: &[&'a str],
    tick: u64,
    self_player: Option<R>,
    passenger_players: &[R],
) -> BedrockEffectNotification<'a, R> {
    let mut plan = BedrockEffectNotification::default();
    if is_client {
        return plan;
    }
    plan.dirty = true;
    // Horizon's collection is the effect map's values: one instance
    // per effect holder, so each effect's modifiers are removed and
    // each recipient is sent one remove packet per effect. A Bedrock
    // caller's name list can carry several spellings of one effect
    // (bare, `minecraft:`-prefixed, mob-store `effect_<name>`, aliases
    // such as `regen`/`regeneration` — the coexistence
    // `effect_sync::bedrock_presence` already dedupes on this table's
    // id); passing them through removed the same modifiers repeatedly
    // and sent duplicate remove packets for one effect. Keep the
    // first spelling of each effect, in order; effects with no
    // Bedrock id (Java-only/unknown) dedupe on their bare name, so a
    // foreign namespace still never aliases a vanilla effect.
    // Bedrock ids are exactly 1..=36 (see the table test), so dedupe
    // on a bitmask instead of a linear Vec scan. Each effect's remove
    // packet is built once here and copied per recipient below,
    // rather than re-normalizing the name and re-resolving its id
    // (with a lowercase allocation for restored uppercase spellings)
    // once per recipient.
    let mut seen_id_mask: u64 = 0;
    let mut seen_bare: Vec<std::borrow::Cow<'a, str>> = Vec::new();
    let mut effects: Vec<(&'a str, Option<BedrockMobEffect>)> =
        Vec::with_capacity(effect_names.len());
    for &effect_name in effect_names {
        // Normalize once: the bare name resolves the id and, for
        // unknown effects, is the dedupe key — borrowed rather than
        // copied for the usual lowercase spellings.
        let bare = bare_effect_name(effect_name);
        let packet = match bedrock_effect_id_for_bare(&bare) {
            Some(id) => {
                let bit = 1u64 << (id - 1);
                if seen_id_mask & bit != 0 {
                    continue;
                }
                seen_id_mask |= bit;
                Some(BedrockMobEffect {
                    runtime_id,
                    event: BEDROCK_EFFECT_REMOVE,
                    effect_id: id,
                    amplifier: 0,
                    particles: false,
                    duration: 0,
                    tick,
                })
            }
            None => {
                if seen_bare.iter().any(|seen| seen == &bare) {
                    continue;
                }
                seen_bare.push(bare);
                None
            }
        };
        effects.push((effect_name, packet));
    }
    plan.remove_modifiers
        .extend(effects.iter().map(|&(effect_name, _)| effect_name));
    let recipients = recipients(self_player, passenger_players);
    let known = effects.iter().filter(|(_, packet)| packet.is_some()).count();
    plan.packets
        .reserve(recipients.len().saturating_mul(known));
    for recipient in recipients {
        for &(_, packet) in &effects {
            if let Some(packet) = packet {
                plan.packets.push((recipient, packet));
            }
        }
    }
    plan.refresh_attributes = true;
    plan
}

#[cfg(test)]
mod bedrock_tests {
    use super::*;

    #[test]
    fn bedrock_ids_and_aliases() {
        assert_eq!(bedrock_effect_id("speed"), Some(1));
        assert_eq!(bedrock_effect_id("regeneration"), Some(10));
        assert_eq!(bedrock_effect_id("poison"), Some(19));
        assert_eq!(bedrock_effect_id("conduit_power"), Some(26));
        assert_eq!(bedrock_effect_id("oozing"), Some(35));
        assert_eq!(bedrock_effect_id("infested"), Some(36));
        assert_eq!(bedrock_effect_id("regen"), Some(10));
        assert_eq!(bedrock_effect_id("healing"), Some(6));
        // Every alias shares its canonical effect's id in the merged
        // table; a dropped alias arm would silently lose the effect.
        assert_eq!(bedrock_effect_id("jump"), Some(8));
        assert_eq!(bedrock_effect_id("fatigue"), Some(4));
        assert_eq!(bedrock_effect_id("harming"), Some(7));
        assert_eq!(bedrock_effect_id("confusion"), Some(9));
        assert_eq!(bedrock_effect_id("damage_resistance"), Some(11));
        assert_eq!(bedrock_effect_id("village_hero"), Some(29));
        assert_eq!(bedrock_effect_id("minecraft:speed"), Some(1));
        assert_eq!(bedrock_effect_id("glowing"), None);
        assert_eq!(bedrock_effect_id("nope"), None);
    }

    #[test]
    fn canonical_fast_path_falls_through_for_other_spellings() {
        // The direct table hit in `bedrock_effect_id` is only for
        // already-bare canonical/alias names. Prefixed, uppercase and
        // shortened spellings must still reach normalization, and a
        // foreign namespace or junk spelling must not alias a vanilla
        // effect just because it starts with a lowercase letter.
        assert_eq!(bedrock_effect_id("effect_jump"), Some(8));
        assert_eq!(bedrock_effect_id("minecraft:fatigue"), Some(4));
        assert_eq!(bedrock_effect_id("FATIGUE"), Some(4));
        assert_eq!(bedrock_effect_id("Speed"), Some(1));
        assert_eq!(bedrock_effect_id("hero"), Some(29));
        assert_eq!(bedrock_effect_id("custom:jump"), None);
        assert_eq!(bedrock_effect_id("_speed"), None);
        assert_eq!(bedrock_effect_id(""), None);
    }

    #[test]
    fn bedrock_ids_are_exactly_1_through_36() {
        // The wired dedupe in effect_sync::bedrock_presence trusts this
        // table to give every Bedrock effect a distinct id; a gap or
        // collision would merge/drop distinct effects in metadata.
        let names = [
            "speed", "slowness", "haste", "mining_fatigue", "strength",
            "instant_health", "instant_damage", "jump_boost", "nausea",
            "regeneration", "resistance", "fire_resistance",
            "water_breathing", "invisibility", "blindness",
            "night_vision", "hunger", "weakness", "poison", "wither",
            "health_boost", "absorption", "saturation", "levitation",
            "fatal_poison", "conduit_power", "slow_falling", "bad_omen",
            "hero_of_the_village", "darkness", "trial_omen", "raid_omen",
            "wind_charged", "weaving", "oozing", "infested",
        ];
        let mut ids: Vec<i64> = names
            .iter()
            .map(|n| bedrock_effect_id(n).expect(n))
            .collect();
        ids.sort_unstable();
        assert_eq!(ids, (1..=36).collect::<Vec<_>>());
    }

    #[test]
    fn production_spellings_resolve_to_the_same_effect() {
        // Mob brain-memory keys and the shortened hero key denote the
        // same effects as the bare/player spellings; a foreign
        // namespace must not alias a vanilla effect.
        assert_eq!(bedrock_effect_id("effect_speed"), Some(1));
        assert_eq!(bedrock_effect_id("effect_hero"), Some(29));
        assert_eq!(bedrock_effect_id("hero"), Some(29));
        assert_eq!(bedrock_effect_id("minecraft:regen"), Some(10));
        assert_eq!(bedrock_effect_id("custom:speed"), None);
        assert_eq!(
            restricted_effect("effect_poison"),
            Some(RestrictedEffect::Poison)
        );
        assert!(!can_be_affected_bedrock(
            ImmunityTags {
                poison_and_regeneration: true,
                ..ImmunityTags::default()
            },
            "effect_regeneration",
        ));
    }

    #[test]
    fn restored_spellings_case_and_prefix_order_resolve() {
        // Restored/external names are not canonicalized upstream, so
        // case and `effect_`/`minecraft:` prefix order must not make
        // the id table miss the effect or the immunity rule miss a
        // restricted effect (as `effect_sync`/`effect_particles`
        // already normalize them).
        for spelling in [
            "effect_minecraft:poison",
            "Minecraft:Poison",
            "POISON",
            "Effect_Poison",
            "minecraft:effect_poison",
        ] {
            assert_eq!(bedrock_effect_id(spelling), Some(19), "{spelling}");
            assert_eq!(
                restricted_effect(spelling),
                Some(RestrictedEffect::Poison),
                "{spelling}"
            );
            assert!(
                !can_be_affected_bedrock(
                    ImmunityTags {
                        poison_and_regeneration: true,
                        ..ImmunityTags::default()
                    },
                    spelling,
                ),
                "{spelling}"
            );
        }
        assert_eq!(bedrock_effect_id("EFFECT_HERO"), Some(29));
        assert_eq!(bedrock_effect_id("Minecraft:Jump"), Some(8));
        // Repeated prefixes / foreign namespaces are not production
        // spellings and must not alias a vanilla effect.
        assert_eq!(bedrock_effect_id("minecraft:minecraft:speed"), None);
        assert_eq!(bedrock_effect_id("effect_effect_speed"), None);
        assert_eq!(bedrock_effect_id("minecraft:effect_minecraft:speed"), None);
        assert_eq!(restricted_effect("custom:poison"), None);
    }

    #[test]
    fn eligibility_branches_are_exclusive_and_ordered() {
        let none = ImmunityTags::default();
        assert!(can_be_affected_bedrock(none, "poison"));
        let undead = ImmunityTags {
            poison_and_regeneration: true,
            ..none
        };
        assert!(!can_be_affected_bedrock(undead, "minecraft:poison"));
        assert!(!can_be_affected_bedrock(undead, "regeneration"));
        assert!(can_be_affected_bedrock(undead, "wither"));
        // Infested branch wins over the poison/regen branch: only
        // infested is blocked, poison still applies.
        let both = ImmunityTags {
            infested: true,
            poison_and_regeneration: true,
            ..none
        };
        assert!(!can_be_affected_bedrock(both, "infested"));
        assert!(can_be_affected_bedrock(both, "poison"));
        let oozing = ImmunityTags {
            oozing: true,
            ..none
        };
        assert!(!can_be_affected_bedrock(oozing, "oozing"));
        assert!(can_be_affected_bedrock(oozing, "infested"));
    }

    #[test]
    fn added_notifies_passengers_then_self_without_refresh() {
        let plan = on_added_bedrock(
            false,
            42,
            "speed",
            1,
            true,
            200,
            7,
            Some("me"),
            &["me", "rider", "rider"],
        );
        assert!(plan.dirty);
        assert_eq!(plan.add_modifiers, ["speed"]);
        assert!(plan.remove_modifiers.is_empty());
        assert!(!plan.refresh_attributes);
        let targets: Vec<_> = plan.packets.iter().map(|(r, _)| *r).collect();
        assert_eq!(targets, ["rider", "me"]);
        let packet = plan.packets[0].1;
        assert_eq!(packet.event, BEDROCK_EFFECT_ADD);
        assert_eq!(packet.effect_id, 1);
        assert_eq!(packet.amplifier, 1);
        assert!(packet.particles);
        assert_eq!(packet.duration, 200);
        assert_eq!(packet.tick, 7);
        // Client side and unknown effects send nothing.
        let client = on_added_bedrock(
            true,
            42,
            "speed",
            0,
            true,
            200,
            7,
            Some("me"),
            &[],
        );
        assert_eq!(client, BedrockEffectNotification::default());
        let unknown = on_added_bedrock(
            false,
            42,
            "glowing",
            0,
            true,
            200,
            7,
            Some("me"),
            &[],
        );
        assert!(unknown.dirty && unknown.packets.is_empty());
    }

    #[test]
    fn mob_effect_packet_rejects_unknown_event() {
        // Only add/modify/remove exist on the 766 wire; any other event
        // byte must not produce a packet the client would misread.
        for event in [
            BEDROCK_EFFECT_ADD,
            BEDROCK_EFFECT_MODIFY,
            BEDROCK_EFFECT_REMOVE,
        ] {
            let packet =
                BedrockMobEffect::new(42, event, "speed", 0, true, 20, 1)
                    .expect("known event");
            assert_eq!(packet.event, event);
        }
        assert_eq!(BedrockMobEffect::new(42, 0, "speed", 0, true, 20, 1), None);
        assert_eq!(BedrockMobEffect::new(42, 4, "speed", 0, true, 20, 1), None);
    }

    #[test]
    fn dynamic_effect_names_are_borrowed_not_static() {
        let name = String::from("minecraft:haste");
        let plan = on_added_bedrock(false, 42, &name, 0, true, 20, 1, Some("me"), &[]);
        assert_eq!(plan.add_modifiers, [name.as_str()]);
        assert_eq!(plan.packets[0].1.effect_id, 3);
    }

    #[test]
    fn updated_reapply_swaps_modifiers_and_refreshes() {
        let plan = on_updated_bedrock(
            false,
            true,
            42,
            "haste",
            2,
            false,
            100,
            9,
            None::<&str>,
            &["rider"],
        );
        assert!(plan.dirty && plan.refresh_attributes);
        assert_eq!(plan.remove_modifiers, ["haste"]);
        assert_eq!(plan.add_modifiers, ["haste"]);
        assert_eq!(plan.packets.len(), 1);
        assert_eq!(plan.packets[0].1.event, BEDROCK_EFFECT_MODIFY);
        assert!(!plan.packets[0].1.particles);
        let plain = on_updated_bedrock(
            false,
            false,
            42,
            "haste",
            2,
            true,
            100,
            9,
            Some("me"),
            &[],
        );
        assert!(plain.remove_modifiers.is_empty());
        assert!(!plain.refresh_attributes);
        assert_eq!(plain.packets.len(), 1);
    }

    #[test]
    fn removed_per_effect_then_one_refresh() {
        let plan = on_removed_bedrock(
            false,
            42,
            &["speed", "poison"],
            11,
            Some("me"),
            &["rider"],
        );
        assert!(plan.dirty && plan.refresh_attributes);
        assert_eq!(plan.remove_modifiers, ["speed", "poison"]);
        assert_eq!(plan.packets.len(), 4);
        assert!(plan
            .packets
            .iter()
            .all(|(_, p)| p.event == BEDROCK_EFFECT_REMOVE
                && p.amplifier == 0
                && !p.particles
                && p.duration == 0));
        // Recipient-major, passengers before self: the rider gets both
        // removals before the entity's own player gets either.
        let order: Vec<_> = plan
            .packets
            .iter()
            .map(|(r, p)| (*r, p.effect_id))
            .collect();
        assert_eq!(
            order,
            [("rider", 1), ("rider", 19), ("me", 1), ("me", 19)]
        );
        let client =
            on_removed_bedrock(true, 42, &["speed"], 11, Some("me"), &[]);
        assert_eq!(client, BedrockEffectNotification::default());
    }

    #[test]
    fn removed_alias_spellings_of_one_effect_notify_once() {
        // Horizon's removal collection holds one instance per effect;
        // alias/prefixed spellings of the same Bedrock effect must not
        // remove its modifiers repeatedly or send duplicate remove
        // packets, and a Java-only effect dedupes on its bare name
        // while a foreign namespace stays a distinct entry.
        let plan = on_removed_bedrock(
            false,
            42,
            &[
                "regen",
                "minecraft:regeneration",
                "effect_regeneration",
                "glowing",
                "minecraft:glowing",
                "custom:glowing",
                "speed",
            ],
            11,
            Some("me"),
            &[],
        );
        assert_eq!(
            plan.remove_modifiers,
            ["regen", "glowing", "custom:glowing", "speed"]
        );
        let ids: Vec<_> = plan.packets.iter().map(|(_, p)| p.effect_id).collect();
        assert_eq!(ids, [10, 1]);
    }

    #[test]
    fn removed_uppercase_duplicates_notify_each_recipient_once() {
        // Restored uppercase spellings dedupe on the same id/bare name
        // as lowercase ones, and the prebuilt per-effect packet is
        // copied recipient-major without duplicating or reordering.
        let plan = on_removed_bedrock(
            false,
            42,
            &[
                "POISON",
                "Minecraft:Poison",
                "effect_poison",
                "GLOWING",
                "minecraft:Glowing",
                "Speed",
            ],
            11,
            Some("me"),
            &["rider"],
        );
        assert_eq!(plan.remove_modifiers, ["POISON", "GLOWING", "Speed"]);
        let order: Vec<_> = plan
            .packets
            .iter()
            .map(|(r, p)| (*r, p.effect_id, p.runtime_id, p.tick))
            .collect();
        assert_eq!(
            order,
            [
                ("rider", 19, 42, 11),
                ("rider", 1, 42, 11),
                ("me", 19, 42, 11),
                ("me", 1, 42, 11),
            ]
        );
    }

    #[test]
    fn no_immunity_tags_allow_every_spelling() {
        // Semantics lock for the no-tag fast path: with no immunity
        // tag, even restricted, unknown and uppercase spellings apply.
        for spelling in [
            "poison",
            "POISON",
            "Minecraft:Regeneration",
            "glowing",
            "custom:poison",
        ] {
            assert!(
                can_be_affected_bedrock(ImmunityTags::default(), spelling),
                "{spelling}"
            );
        }
    }

    #[test]
    fn removed_unknown_spellings_dedupe_on_bare_name() {
        // Unknown effects dedupe on the single normalized bare name:
        // prefixed/uppercase spellings of one unknown effect collapse,
        // while a foreign namespace stays a distinct entry.
        let plan = on_removed_bedrock(
            false,
            42,
            &[
                "glowing",
                "MINECRAFT:GLOWING",
                "effect_glowing",
                "custom:glowing",
                "CUSTOM:GLOWING",
            ],
            11,
            Some("me"),
            &[],
        );
        assert_eq!(plan.remove_modifiers, ["glowing", "custom:glowing"]);
        assert!(plan.packets.is_empty());
    }

    #[test]
    fn bare_name_borrows_when_only_the_prefix_is_uppercase() {
        // Case-insensitive prefix stripping must keep the exact
        // normalization semantics while borrowing a suffix that is
        // already lowercase; only an uppercase suffix allocates.
        assert!(matches!(
            bare_effect_name("Minecraft:poison"),
            std::borrow::Cow::Borrowed("poison")
        ));
        assert!(matches!(
            bare_effect_name("EFFECT_minecraft:regen"),
            std::borrow::Cow::Borrowed("regen")
        ));
        assert!(matches!(
            bare_effect_name("EFFECT_HERO"),
            std::borrow::Cow::Borrowed("hero_of_the_village")
        ));
        assert!(matches!(
            bare_effect_name("Minecraft:Poison"),
            std::borrow::Cow::Owned(ref bare) if bare == "poison"
        ));
        // Repeated prefixes still do not alias a vanilla effect.
        assert_eq!(bedrock_effect_id("MINECRAFT:Minecraft:speed"), None);
        assert_eq!(bedrock_effect_id("Effect_EFFECT_speed"), None);
    }
}
