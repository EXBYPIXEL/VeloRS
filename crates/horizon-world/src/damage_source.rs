//! Version-checked damage definitions/tags and ordinary source identity queries.
//! Catalogs are immutable snapshots; runtime registry reload and wire IDs remain
//! separate from these local definition indices.
//!
//! Live today: `Catalog` (loaded by loot, enchantment and ingredient
//! binds, whose tag/definition output those binds consume),
//! `resource_files` (condition-file loads) and the free
//! `bedrock_profile` cause classification (the server inventory
//! layer's `damage_profile`, feeding armor/EPF/shield/exhaustion
//! verdicts). Not wired to a production caller yet: the
//! `DamageSource`/`SourceWorld` identity queries and
//! `Catalog::bedrock_profile`'s tag-derived profile; they are kept
//! crate-visible until an integrator connects them, and no output
//! currently depends on them.
use crate::{
    DATA_VERSION,
    compression::invalid,
    worldgen::tags::{TagDefinitions, identifier},
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};
mod resources;
pub use resources::resource_files;
#[allow(unused_imports)]
pub(crate) use resources::resource_tags;
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DamageTypeId(usize);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scaling {
    Never,
    LivingNonPlayer,
    Always,
}
impl Scaling {
    pub fn name(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::LivingNonPlayer => "when_caused_by_living_non_player",
            Self::Always => "always",
        }
    }
}
#[derive(Clone, Debug)]
pub struct Definition {
    pub name: String,
    pub message_id: String,
    pub exhaustion: f32,
    pub scaling: Scaling,
    pub effects: String,
    pub death_message_type: String,
}
#[derive(Clone, Debug)]
pub struct Catalog {
    definitions: Vec<Definition>,
    ids: BTreeMap<String, DamageTypeId>,
    tags: BTreeMap<String, BTreeSet<DamageTypeId>>,
}
fn string(v: &Value) -> io::Result<&str> {
    v.as_str()
        .ok_or_else(|| invalid("expected damage catalog string"))
}
impl Catalog {
    /// Imports native decoded definitions and resolves raw tag resources with
    /// the shared tag implementation. No data-pack or network IDs are invented.
    pub fn from_json(v: &Value, resources: &Value) -> io::Result<Self> {
        if v["data_version"].as_i64() != Some(i64::from(DATA_VERSION)) {
            return Err(invalid("damage catalog data version mismatch"));
        }
        let mut definitions = Vec::new();
        let mut ids = BTreeMap::new();
        for d in v["types"]
            .as_array()
            .ok_or_else(|| invalid("missing damage definitions"))?
        {
            let name = string(&d["id"])?;
            if identifier(name).map_err(|e| invalid(e.to_string()))? != name
                || ids
                    .insert(name.into(), DamageTypeId(definitions.len()))
                    .is_some()
            {
                return Err(invalid("noncanonical or duplicate damage type"));
            }
            let bits = string(&d["exhaustion"])?;
            // Exactly eight hex digits: `from_str_radix` alone also
            // accepts a leading '+', which no export writes.
            if bits.len() != 8 || !bits.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(invalid("expected damage exhaustion float bits"));
            }
            let exhaustion =
                f32::from_bits(u32::from_str_radix(bits, 16).map_err(|e| invalid(e.to_string()))?);
            // A NaN/infinite exhaustion in the version-checked export
            // is corruption, not a definition: it would poison every
            // hunger charge and profile derived from this catalog.
            // Negative is corruption too: exhaustion is a hunger
            // charge (>= 0 in every vanilla type), so a negative
            // value would refund food on every hit of this type.
            // The sign check also rejects -0.0 (`80000000`), which
            // `< 0.0` let through and no export writes for zero.
            if !exhaustion.is_finite() || exhaustion.is_sign_negative() {
                return Err(invalid("non-finite or negative damage exhaustion"));
            }
            let scaling = match string(&d["scaling"])? {
                "never" => Scaling::Never,
                "when_caused_by_living_non_player" => Scaling::LivingNonPlayer,
                "always" => Scaling::Always,
                _ => return Err(invalid("unknown damage scaling")),
            };
            let effects = string(&d["effects"])?;
            if ![
                "hurt", "thorns", "drowning", "burning", "poking", "freezing",
            ]
            .contains(&effects)
            {
                return Err(invalid("unknown damage effects"));
            }
            let death = string(&d["death_message_type"])?;
            if !["default", "fall_variants", "intentional_game_design"].contains(&death) {
                return Err(invalid("unknown death message type"));
            }
            definitions.push(Definition {
                name: name.into(),
                message_id: string(&d["message_id"])?.into(),
                exhaustion,
                scaling,
                effects: effects.into(),
                death_message_type: death.into(),
            });
        }
        let mut tags = TagDefinitions::default();
        for (id, json) in resources
            .as_object()
            .ok_or_else(|| invalid("expected damage tag resources"))?
        {
            tags.apply_json(id, "vanilla", string(json)?)
                .map_err(|e| invalid(e.to_string()))?;
        }
        let tags = tags
            .build(|id, _| ids.get(id).copied())
            .map_err(|e| invalid(e.to_string()))?;
        if !tags.missing.is_empty() {
            return Err(invalid("unresolved required damage tag references"));
        }
        Ok(Self {
            definitions,
            ids,
            tags: tags
                .tags
                .into_iter()
                .map(|(id, v)| (id, v.into_iter().collect()))
                .collect(),
        })
    }
    pub fn id(&self, name: &str) -> Option<DamageTypeId> {
        self.ids.get(name).copied()
    }
    pub fn definition(&self, id: DamageTypeId) -> Option<&Definition> {
        let definition = self.definitions.get(id.0)?;
        (self.ids.get(&definition.name) == Some(&id)).then_some(definition)
    }
    pub fn entries(&self) -> impl Iterator<Item = (DamageTypeId, &Definition)> {
        self.definitions.iter().enumerate().filter_map(|(i, d)| {
            let id = DamageTypeId(i);
            (self.ids.get(&d.name) == Some(&id)).then_some((id, d))
        })
    }
    pub fn tags(&self) -> impl Iterator<Item = &str> {
        self.tags.keys().map(String::as_str)
    }
    pub fn in_tag(&self, id: DamageTypeId, tag: &str) -> bool {
        self.tags.get(tag).is_some_and(|v| v.contains(&id))
    }
    #[allow(dead_code)]
    pub(crate) fn source<E: Copy + Eq>(
        &self,
        id: DamageTypeId,
        direct: Option<E>,
        causing: Option<E>,
        position: Option<[f64; 3]>,
    ) -> Option<DamageSource<'_, E>> {
        self.definition(id)?;
        Some(DamageSource {
            catalog: self,
            id,
            direct,
            causing,
            position,
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum EntityKind {
    Other,
    Living,
    Player,
}
#[allow(dead_code)]
pub(crate) trait SourceWorld {
    type Error;
    type Entity: Copy + Eq;
    type Weapon;
    fn kind(&self, entity: Self::Entity) -> EntityKind;
    fn weapon(&mut self, entity: Self::Entity) -> Result<Option<Self::Weapon>, Self::Error>;
    fn position(&mut self, entity: Self::Entity) -> Result<[f64; 3], Self::Error>;
    /// Virtual getEntity dispatch is used by the creative-source predicate;
    /// difficulty scaling deliberately reads the stored causing entity instead.
    fn causing_entity(
        &mut self,
        stored: Option<Self::Entity>,
    ) -> Result<Option<Self::Entity>, Self::Error>;
    fn instabuild(&mut self, player: Self::Entity) -> Result<bool, Self::Error>;
}
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub(crate) struct DamageSource<'a, E> {
    catalog: &'a Catalog,
    id: DamageTypeId,
    direct: Option<E>,
    causing: Option<E>,
    position: Option<[f64; 3]>,
}
#[allow(dead_code)]
impl<E: Copy + Eq> DamageSource<'_, E> {
    pub fn definition(&self) -> &Definition {
        &self.catalog.definitions[self.id.0]
    }
    pub fn type_id(&self) -> DamageTypeId {
        self.id
    }
    pub fn is_type(&self, name: &str) -> bool {
        self.definition().name == name
    }
    pub fn in_tag(&self, tag: &str) -> bool {
        self.catalog.in_tag(self.id, tag)
    }
    pub fn bypasses(&self, kind: crate::damage_reduction::Bypass) -> bool {
        use crate::damage_reduction::Bypass;
        self.in_tag(match kind {
            Bypass::Armor => "minecraft:bypasses_armor",
            Bypass::Effects => "minecraft:bypasses_effects",
            Bypass::Resistance => "minecraft:bypasses_resistance",
            Bypass::Enchantments => "minecraft:bypasses_enchantments",
        })
    }
    pub fn hurt_tag(&self, tag: crate::living_hurt::HurtTag) -> bool {
        use crate::living_hurt::HurtTag;
        self.in_tag(match tag {
            HurtTag::Fire => "minecraft:is_fire",
            HurtTag::Freezing => "minecraft:is_freezing",
            HurtTag::DamagesHelmet => "minecraft:damages_helmet",
            HurtTag::BypassesCooldown => "minecraft:bypasses_cooldown",
            HurtTag::NoImpact => "minecraft:no_impact",
            HurtTag::NoKnockback => "minecraft:no_knockback",
        })
    }
    pub fn immunity_tag(&self, tag: crate::damage_immunity::ImmunityTag) -> bool {
        use crate::damage_immunity::ImmunityTag;
        self.in_tag(match tag {
            ImmunityTag::BypassesInvulnerability => "minecraft:bypasses_invulnerability",
            ImmunityTag::Fire => "minecraft:is_fire",
            ImmunityTag::Fall => "minecraft:is_fall",
            ImmunityTag::Drowning => "minecraft:is_drowning",
            ImmunityTag::Freezing => "minecraft:is_freezing",
        })
    }
    pub fn direct_entity(&self) -> Option<E> {
        self.direct
    }
    pub fn causing_entity(&self) -> Option<E> {
        self.causing
    }
    pub fn is_direct(&self) -> bool {
        self.direct == self.causing
    }
    pub fn position_raw(&self) -> Option<[f64; 3]> {
        self.position
    }
    pub fn food_exhaustion(&self) -> f32 {
        self.definition().exhaustion
    }
    pub fn scales_with_difficulty<W: SourceWorld<Entity = E>>(&self, w: &W) -> bool {
        match self.definition().scaling {
            Scaling::Never => false,
            Scaling::Always => true,
            Scaling::LivingNonPlayer => self
                .causing
                .is_some_and(|e| w.kind(e) == EntityKind::Living),
        }
    }
    pub fn weapon<W: SourceWorld<Entity = E>>(
        &self,
        w: &mut W,
    ) -> Result<Option<W::Weapon>, W::Error> {
        match self.direct {
            Some(e) => w.weapon(e),
            None => Ok(None),
        }
    }
    pub fn position<W: SourceWorld<Entity = E>>(
        &self,
        w: &mut W,
    ) -> Result<Option<[f64; 3]>, W::Error> {
        if let Some(p) = self.position {
            return Ok(Some(p));
        }
        match self.direct {
            Some(e) => w.position(e).map(Some),
            None => Ok(None),
        }
    }
    pub fn creative_player<W: SourceWorld<Entity = E>>(&self, w: &mut W) -> Result<bool, W::Error> {
        match w.causing_entity(self.causing)? {
            Some(e) if w.kind(e) == EntityKind::Player => w.instabuild(e),
            _ => Ok(false),
        }
    }
}

/// Bedrock harmonization of Horizon's `DamageSource` tag queries
/// (`is(DamageTypeTags.BYPASSES_ARMOR)` and friends) for the live
/// server, whose damage events carry a Bedrock cause string instead
/// of a registry `Holder<DamageType>`. One owner: the cause taxonomy
/// that used to be duplicated in the Bedrock inventory layer lives
/// here, expressed in Horizon's tag terms; [`Catalog::bedrock_profile`]
/// derives the same shape from a loaded catalog's real tags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BedrockDamageProfile {
    /// Armor points + toughness reduce it (not `bypasses_armor`).
    pub armor_applies: bool,
    /// Enchantment-protection kind (`is_fire` / `is_explosion` /
    /// `is_projectile` / `is_fall`; `""` = `bypasses_enchantments`).
    pub epf_kind: &'static str,
    /// Resistance reduces it (not `bypasses_resistance`).
    pub resistance_applies: bool,
    /// Absorption hearts eat it first (not `bypasses_invulnerability`).
    pub absorption_applies: bool,
    /// A raised shield negates it (not `bypasses_shield`, direct hit).
    pub shield_blockable: bool,
    /// Subject to hurt i-frames (not `bypasses_cooldown`).
    pub hurt_frames_apply: bool,
    /// Taking it adds food exhaustion (the type's `exhaustion`).
    pub exhaustion_applies: bool,
}

/// `exhaustion_applies` is the Horizon type's own `exhaustion`
/// field (nonzero), NOT `armor_applies`: campfire/thorns bypass
/// armor yet exhaust 0.1, while cramming/fly_into_wall/stalagmite
/// bypass armor (`bypasses_armor`) with exhaustion 0.0. Deriving
/// it from armor made this profile disagree with
/// [`Catalog::bedrock_profile`], which reads the definition.
const fn bedrock(
    armor_applies: bool,
    epf_kind: &'static str,
    shield_blockable: bool,
    exhaustion_applies: bool,
) -> BedrockDamageProfile {
    BedrockDamageProfile {
        armor_applies,
        epf_kind,
        resistance_applies: true,
        absorption_applies: true,
        shield_blockable,
        hurt_frames_apply: true,
        exhaustion_applies,
    }
}

/// The bare Bedrock cause: only the `minecraft:` namespace is
/// stripped. Stripping any `prefix:` let a foreign-namespaced
/// cause (`custom:fall`) classify as the vanilla type, bypassing
/// armor/shield it never earned; unknown causes must stay on the
/// entity-attack arm instead.
fn bedrock_cause(cause: &str) -> &str {
    cause.strip_prefix("minecraft:").unwrap_or(cause)
}

/// The Horizon damage type a Bedrock cause string harmonizes to, when
/// the cause names a type rather than an attacking mob. Mob short
/// names (and other unknown causes) are `mob_attack`-shaped direct
/// entity hits, so they return `None` here and classify by the
/// entity-attack arm of [`bedrock_profile`].
pub(crate) fn bedrock_type_name(cause: &str) -> Option<&'static str> {
    Some(match bedrock_cause(cause) {
        // Sourceless generic damage: Bedrock `/damage`'s default
        // cause `none` and the plugin API's `plugin` cause.
        "none" | "plugin" | "generic" => "minecraft:generic",
        "void" | "out_of_world" => "minecraft:out_of_world",
        // Bedrock's `suicide` is its `/kill` cause, the
        // `generic_kill` shape, not an entity attack.
        "kill" | "suicide" | "generic_kill" => "minecraft:generic_kill",
        "starve" | "starvation" => "minecraft:starve",
        "fall" => "minecraft:fall",
        "ender_pearl" => "minecraft:ender_pearl",
        "drown" | "drowning" => "minecraft:drown",
        "suffocation" | "in_wall" => "minecraft:in_wall",
        "freeze" | "freezing" => "minecraft:freeze",
        "magic" | "poison" | "fatal_poison" => "minecraft:magic",
        // A wither rose deals no direct contact damage: it applies
        // the Wither effect, whose tick damage is the `wither`
        // type. `minecraft:wither_rose` is the block's id, not a
        // damage type, so naming it here left the catalog lookup
        // permanently unresolved (the `evoker_fangs` shape below).
        "wither" | "wither_rose" => "minecraft:wither",
        "worldborder" | "outside_border" => "minecraft:outside_border",
        "dragon_breath" => "minecraft:dragon_breath",
        "sonic_boom" | "warden_sonic" => "minecraft:sonic_boom",
        "thorns" => "minecraft:thorns",
        "campfire" | "soul_campfire" => "minecraft:campfire",
        "fire" | "in_fire" => "minecraft:in_fire",
        // Bedrock `temperature` is the snow golem melting in a hot
        // biome; Horizon/Java deals `on_fire` damage there.
        "on_fire" | "fire_tick" | "temperature" => "minecraft:on_fire",
        "lava" => "minecraft:lava",
        "magma" | "hot_floor" => "minecraft:hot_floor",
        "explosion" | "blast" | "entity_explosion" | "block_explosion"
        | "self_destruct" => "minecraft:explosion",
        "fireworks" => "minecraft:fireworks",
        "arrow" | "projectile" | "shulker" | "llama" | "llama_spit"
        | "snowball" | "egg" => "minecraft:arrow",
        "trident" => "minecraft:trident",
        "wind_charge" => "minecraft:wind_charge",
        "fireball" | "small_fireball" => "minecraft:fireball",
        "wither_skull" => "minecraft:wither_skull",
        "cactus" => "minecraft:cactus",
        "sweet_berry_bush" => "minecraft:sweet_berry_bush",
        "lightning" | "lightning_bolt" => "minecraft:lightning_bolt",
        "cramming" => "minecraft:cramming",
        "fly_into_wall" | "kinetic" => "minecraft:fly_into_wall",
        "stalagmite" => "minecraft:stalagmite",
        "stalactite" | "falling_stalactite" => "minecraft:falling_stalactite",
        "falling_block" => "minecraft:falling_block",
        "anvil" | "falling_anvil" => "minecraft:falling_anvil",
        "player" | "player_attack" => "minecraft:player_attack",
        "mace_smash" => "minecraft:mace_smash",
        "melee" | "entity_attack" | "charging" | "ram_attack" | "mob_attack" => {
            "minecraft:mob_attack"
        }
        "guardian" | "elder_guardian" => "minecraft:mob_attack",
        // Evoker fangs deal `indirect_magic` (the evoker is the
        // causing entity); `evoker_fangs` is the fang entity's id,
        // not a damage type, so naming it here left the catalog
        // lookup permanently unresolved.
        "evocation_illager" | "evoker_fangs" | "indirect_magic" => {
            "minecraft:indirect_magic"
        }
        _ => return None,
    })
}

/// Classify a Bedrock `damage_player` cause string. Entity events
/// carry the mob short name as the cause, so known environment /
/// bypass causes are listed (Horizon's tag membership for their
/// types) and every other cause is a direct entity attack.
pub fn bedrock_profile(cause: &str) -> BedrockDamageProfile {
    let cause = bedrock_cause(cause);
    match cause {
        // `bypasses_invulnerability` + `bypasses_resistance` +
        // `bypasses_enchantments` + `bypasses_cooldown`: no reduction
        // of any kind; absorption is bypassed except for starve.
        "void" | "out_of_world" | "kill" | "suicide" | "generic_kill"
        | "starve" | "starvation" => BedrockDamageProfile {
            armor_applies: false,
            epf_kind: "",
            resistance_applies: false,
            absorption_applies: !matches!(
                cause,
                "void" | "out_of_world" | "kill" | "suicide" | "generic_kill"
            ),
            shield_blockable: false,
            hurt_frames_apply: false,
            exhaustion_applies: false,
        },
        // `bypasses_armor`, `is_fall`: Feather Falling EPF applies.
        // `ender_pearl` is in `is_fall` too (pearl landing damage is
        // fall-shaped), so it takes the fall EPF kind, not generic
        // Protection only -- the catalog-derived profile already
        // derives "fall" from the tag for this cause.
        "fall" | "ender_pearl" => bedrock(false, "fall", false, false),
        // `bypasses_armor`: Protection EPF still applies.
        "drown" | "drowning" | "suffocation" | "in_wall" | "freeze"
        | "freezing" | "magic" | "wither" | "wither_rose" | "poison"
        | "fatal_poison" | "worldborder" | "outside_border"
        | "dragon_breath" => {
            bedrock(false, "generic", false, false)
        }
        // Sonic boom is `bypasses_armor` + `bypasses_shield` +
        // `bypasses_enchantments`: Protection EPF does not reduce
        // it (only Resistance/absorption do), so its epf kind is
        // empty like the catalog-derived profile's, not "generic".
        "sonic_boom" | "warden_sonic" => bedrock(false, "", false, false),
        // Thorns bypasses armor but its type exhausts 0.1.
        "thorns" => bedrock(false, "generic", false, true),
        // Campfire is `bypasses_armor` + `is_fire`.
        "campfire" | "soul_campfire" => bedrock(false, "fire", false, true),
        // Burning (`on_fire`) is `bypasses_armor` + `is_fire`:
        // armor points do not reduce the burn tick, only Fire
        // Protection EPF does. Bedrock `temperature` (snow golem
        // in a hot biome) harmonizes to the same type.
        "on_fire" | "fire_tick" | "temperature" => {
            bedrock(false, "fire", false, true)
        }
        // The rest of `is_fire` is armor-reducible in vanilla.
        "fire" | "in_fire" | "lava" | "magma" | "hot_floor" => {
            bedrock(true, "fire", false, true)
        }
        // Fireworks is `is_explosion` too: Blast Protection EPF
        // applies, not just generic Protection. The live rocket
        // paths pass cause "fireworks", which used to fall into
        // the entity-attack arm below and lose the blast kind.
        "explosion" | "blast" | "entity_explosion"
        | "block_explosion" | "fireworks" | "self_destruct" => {
            bedrock(true, "blast", true, true)
        }
        "arrow" | "trident" | "projectile" | "shulker" | "llama"
        | "llama_spit" | "snowball" | "egg" | "wind_charge" => {
            bedrock(true, "projectile", true, true)
        }
        // Fireballs are both `is_fire` and `is_projectile` for EPF.
        "fireball" | "small_fireball" | "wither_skull" => {
            bedrock(true, "fireball", true, true)
        }
        // Contact / environment that armor reduces, shield does not.
        // Bedrock's own `contact` (cactus / sweet-berry style hits)
        // and `stalactite` (falling pointed dripstone) are in the
        // live `/damage` cause enum; both used to fall through to
        // the entity-attack arm and become shield-blockable.
        "cactus" | "sweet_berry_bush" | "lightning"
        | "lightning_bolt" | "stalactite" | "falling_stalactite"
        | "falling_block" | "anvil" | "falling_anvil" | "contact" => {
            bedrock(true, "generic", false, true)
        }
        // `bypasses_armor` with exhaustion 0.0 in their types:
        // cramming and elytra kinetic damage ignore armor points
        // (only Protection EPF / Resistance reduce them), as does
        // falling on a stalagmite, which is also `is_fall`, so
        // Feather Falling EPF applies to it, not just Protection.
        "cramming" | "fly_into_wall" | "kinetic" => {
            bedrock(false, "generic", false, false)
        }
        "stalagmite" => bedrock(false, "fall", false, false),
        // Non-physical entity attacks a shield cannot stop; plain
        // "warden" stays its melee in the entity-attack arm below.
        "guardian" | "elder_guardian" => bedrock(true, "generic", false, true),
        // Evoker fangs are `indirect_magic`: `bypasses_armor` with
        // exhaustion 0.0, so armor points do not reduce the 6-damage
        // bite (Protection EPF / Resistance still do) and taking it
        // charges no hunger exhaustion. Grouping them with the
        // guardian beam above made armor reduce fangs and charged
        // exhaustion, disagreeing with the catalog-derived profile.
        "evocation_illager" | "evoker_fangs" | "indirect_magic" => {
            bedrock(false, "generic", false, false)
        }
        // Sourceless generic damage (`minecraft:generic`:
        // `bypasses_armor` + `no_impact`, exhaustion 0): the
        // `/damage` default cause `none` and plugin-API damage
        // have no attacker, so they must not fall into the
        // entity-attack arm below, where a raised shield (the
        // player path treats a missing attacker position as
        // frontal) negated them and armor reduced them.
        // Protection EPF, Resistance, absorption and hurt
        // i-frames still apply, as for the generic type.
        "none" | "plugin" | "generic" => bedrock(false, "generic", false, false),
        // Bedrock `/damage` causes with no Horizon type and no
        // direct entity hit: `override` (script health override)
        // and `piston` (block-caused). A raised shield must not
        // negate them (the player path treats a missing attacker
        // position as frontal); their remaining fields keep the
        // entity-attack defaults until BDS behaviour is proven.
        "override" | "piston" => bedrock(true, "generic", false, true),
        // Everything else: mob melee (cause = mob short name),
        // player melee, generic entity damage.
        _ => bedrock(true, "generic", true, true),
    }
}

impl Catalog {
    /// The same profile derived from this catalog's resolved Horizon
    /// tags for the cause's type; `None` when the cause names no
    /// type in the catalog (mob melee), leaving [`bedrock_profile`]
    /// as the Bedrock-boundary classification. No production caller
    /// yet (the free `bedrock_profile` is the live classification),
    /// so this stays crate-visible until an integrator wires it.
    #[allow(dead_code)]
    pub(crate) fn bedrock_profile(&self, cause: &str) -> Option<BedrockDamageProfile> {
        let type_name = bedrock_type_name(cause)?;
        let id = self.id(type_name)?;
        let tag = |name: &str| self.in_tag(id, name);
        let epf_kind = if tag("minecraft:bypasses_enchantments") {
            ""
        } else if tag("minecraft:is_fall") {
            "fall"
        } else if tag("minecraft:is_fire") && tag("minecraft:is_projectile") {
            "fireball"
        } else if tag("minecraft:is_fire") {
            "fire"
        } else if tag("minecraft:is_explosion") {
            "blast"
        } else if tag("minecraft:is_projectile") {
            "projectile"
        } else {
            "generic"
        };
        // Shield blocking needs a direct hit / source position,
        // which tags alone do not confer: environmental types
        // (lava, cactus, lightning, ...) are in neither
        // `bypasses_shield` nor `no_impact`, so deriving
        // `shield_blockable` from those tags alone made them
        // shield-blockable here while the free profile above
        // (the live classification) says a shield cannot stop
        // them. Only the direct-hit types the free profile marks
        // blockable qualify, and the tags still veto. The
        // guardian beam harmonizes to `mob_attack` but is not a
        // direct hit a shield stops, so its cause is excluded
        // even though plain mob melee qualifies.
        let direct_hit = matches!(
            type_name,
            "minecraft:explosion"
                | "minecraft:fireworks"
                | "minecraft:arrow"
                | "minecraft:trident"
                | "minecraft:wind_charge"
                | "minecraft:fireball"
                | "minecraft:wither_skull"
                | "minecraft:mob_attack"
                | "minecraft:player_attack"
                | "minecraft:mace_smash"
        ) && !matches!(bedrock_cause(cause), "guardian" | "elder_guardian");
        Some(BedrockDamageProfile {
            armor_applies: !tag("minecraft:bypasses_armor"),
            epf_kind,
            resistance_applies: !tag("minecraft:bypasses_resistance"),
            absorption_applies: !tag("minecraft:bypasses_invulnerability"),
            shield_blockable: direct_hit
                && !tag("minecraft:bypasses_shield")
                && !tag("minecraft:no_impact"),
            hurt_frames_apply: !tag("minecraft:bypasses_cooldown"),
            exhaustion_applies: self
                .definition(id)
                .is_some_and(|d| d.exhaustion != 0.0),
        })
    }
}

#[cfg(test)]
mod bedrock_profile_tests {
    use super::{bedrock_profile, bedrock_type_name};

    #[test]
    fn bedrock_causes_classify_by_horizon_tags() {
        assert_eq!(bedrock_type_name("minecraft:lava"), Some("minecraft:lava"));
        assert_eq!(bedrock_type_name("zombie"), None);
        assert!(bedrock_profile("zombie").armor_applies);
        assert!(bedrock_profile("zombie").shield_blockable);
        assert!(!bedrock_profile("fall").armor_applies);
        assert_eq!(bedrock_profile("fall").epf_kind, "fall");
        assert_eq!(bedrock_profile("campfire").epf_kind, "fire");
        // Exhaustion is the type's own field, not armor_applies:
        // campfire/thorns bypass armor yet exhaust; cramming /
        // fly_into_wall / stalagmite are armor-reducible at 0.0.
        for cause in ["campfire", "soul_campfire", "thorns"] {
            let p = bedrock_profile(cause);
            assert!(!p.armor_applies, "{cause}");
            assert!(p.exhaustion_applies, "{cause}");
        }
        // `bypasses_armor`, exhaustion 0.0: armor points do not
        // reduce cramming, elytra kinetic or stalagmite damage.
        for cause in ["cramming", "fly_into_wall", "kinetic", "stalagmite"] {
            let p = bedrock_profile(cause);
            assert!(!p.armor_applies, "{cause}");
            assert!(!p.shield_blockable, "{cause}");
            assert!(!p.exhaustion_applies, "{cause}");
            assert!(p.resistance_applies, "{cause}");
        }
        // Stalagmite is `is_fall`: Feather Falling EPF kind.
        assert_eq!(bedrock_profile("stalagmite").epf_kind, "fall");
        // Ender-pearl landing is `is_fall` too: bypasses armor,
        // Feather Falling EPF kind, no shield block, no exhaustion.
        assert_eq!(
            bedrock_type_name("ender_pearl"),
            Some("minecraft:ender_pearl")
        );
        let p = bedrock_profile("ender_pearl");
        assert!(!p.armor_applies);
        assert_eq!(p.epf_kind, "fall");
        assert!(!p.shield_blockable);
        assert!(!p.exhaustion_applies);
        assert!(p.resistance_applies);
        assert!(p.absorption_applies);
        assert!(p.hurt_frames_apply);
        assert_eq!(bedrock_profile("cramming").epf_kind, "generic");
        // Burning bypasses armor points (Fire Protection EPF
        // only); standing in fire/lava/magma does not. Bedrock
        // `temperature` is the snow-golem `on_fire` shape.
        for cause in ["on_fire", "fire_tick", "temperature"] {
            let p = bedrock_profile(cause);
            assert!(!p.armor_applies, "{cause}");
            assert_eq!(p.epf_kind, "fire", "{cause}");
            assert!(!p.shield_blockable, "{cause}");
            assert!(p.exhaustion_applies, "{cause}");
        }
        assert_eq!(
            bedrock_type_name("temperature"),
            Some("minecraft:on_fire")
        );
        for cause in ["fire", "in_fire", "lava", "magma", "hot_floor"] {
            assert!(bedrock_profile(cause).armor_applies, "{cause}");
        }
        // `override`/`piston` have no direct entity hit: a raised
        // shield cannot negate them.
        for cause in ["override", "piston"] {
            assert!(!bedrock_profile(cause).shield_blockable, "{cause}");
            assert_eq!(bedrock_type_name(cause), None, "{cause}");
        }
        assert!(bedrock_profile("stalactite").exhaustion_applies);
        assert!(bedrock_profile("zombie").exhaustion_applies);
        assert!(bedrock_profile("lava").armor_applies);
        assert!(!bedrock_profile("void").absorption_applies);
        // Bedrock `suicide` (its `/kill` cause) is `generic_kill`:
        // no armor, EPF, Resistance, absorption, shield block,
        // hurt i-frames or exhaustion, not an entity attack.
        for cause in ["suicide", "minecraft:suicide"] {
            assert_eq!(
                bedrock_type_name(cause),
                Some("minecraft:generic_kill"),
                "{cause}"
            );
            let p = bedrock_profile(cause);
            assert!(!p.armor_applies, "{cause}");
            assert_eq!(p.epf_kind, "", "{cause}");
            assert!(!p.resistance_applies, "{cause}");
            assert!(!p.absorption_applies, "{cause}");
            assert!(!p.shield_blockable, "{cause}");
            assert!(!p.hurt_frames_apply, "{cause}");
            assert!(!p.exhaustion_applies, "{cause}");
        }
        assert!(bedrock_profile("starve").absorption_applies);
        assert!(!bedrock_profile("starve").resistance_applies);
        assert_eq!(bedrock_profile("fireball").epf_kind, "fireball");
        // Sonic boom bypasses enchantments too: no EPF kind, no
        // armor/shield/exhaustion, but Resistance and absorption
        // still apply.
        for cause in ["sonic_boom", "warden_sonic", "minecraft:sonic_boom"] {
            assert_eq!(
                bedrock_type_name(cause),
                Some("minecraft:sonic_boom"),
                "{cause}"
            );
            let p = bedrock_profile(cause);
            assert_eq!(p.epf_kind, "", "{cause}");
            assert!(!p.armor_applies, "{cause}");
            assert!(!p.shield_blockable, "{cause}");
            assert!(!p.exhaustion_applies, "{cause}");
            assert!(p.resistance_applies, "{cause}");
            assert!(p.absorption_applies, "{cause}");
            assert!(p.hurt_frames_apply, "{cause}");
        }
        // Evoker fangs are `indirect_magic`, not a damage type
        // named after the fang entity: armor points do not reduce
        // them and they charge no exhaustion, while Protection
        // EPF, Resistance, absorption and hurt i-frames apply and
        // a shield cannot stop them.
        for cause in [
            "evocation_illager",
            "evoker_fangs",
            "minecraft:evocation_illager",
        ] {
            assert_eq!(
                bedrock_type_name(cause),
                Some("minecraft:indirect_magic"),
                "{cause}"
            );
            let p = bedrock_profile(cause);
            assert!(!p.armor_applies, "{cause}");
            assert_eq!(p.epf_kind, "generic", "{cause}");
            assert!(!p.shield_blockable, "{cause}");
            assert!(!p.exhaustion_applies, "{cause}");
            assert!(p.resistance_applies, "{cause}");
            assert!(p.absorption_applies, "{cause}");
            assert!(p.hurt_frames_apply, "{cause}");
        }
        // The guardian beam stays armor-reducible and exhausting.
        assert!(bedrock_profile("guardian").armor_applies);
        assert!(bedrock_profile("guardian").exhaustion_applies);
        // A wither rose is not a damage type and deals no direct
        // contact damage: it applies the Wither effect, so its
        // cause harmonizes to the `wither` type (bypasses armor,
        // exhaustion 0.0), not to an armor-reducible contact hit
        // named after the block.
        for cause in ["wither_rose", "minecraft:wither_rose"] {
            assert_eq!(
                bedrock_type_name(cause),
                Some("minecraft:wither"),
                "{cause}"
            );
            let p = bedrock_profile(cause);
            assert!(!p.armor_applies, "{cause}");
            assert_eq!(p.epf_kind, "generic", "{cause}");
            assert!(!p.shield_blockable, "{cause}");
            assert!(!p.exhaustion_applies, "{cause}");
            assert!(p.resistance_applies, "{cause}");
            assert!(p.absorption_applies, "{cause}");
            assert!(p.hurt_frames_apply, "{cause}");
        }
        assert_eq!(
            bedrock_type_name("fireworks"),
            Some("minecraft:fireworks")
        );
        assert_eq!(bedrock_profile("fireworks").epf_kind, "blast");
        assert!(bedrock_profile("fireworks").armor_applies);
        assert!(bedrock_profile("fireworks").shield_blockable);
        // Bedrock `/damage` enum causes: environment hits a shield
        // cannot stop, and a self-destruct is an explosion.
        for cause in ["contact", "stalactite"] {
            assert!(bedrock_profile(cause).armor_applies, "{cause}");
            assert!(!bedrock_profile(cause).shield_blockable, "{cause}");
        }
        assert_eq!(
            bedrock_type_name("stalactite"),
            Some("minecraft:falling_stalactite")
        );
        assert_eq!(bedrock_profile("self_destruct").epf_kind, "blast");
        assert!(bedrock_profile("self_destruct").shield_blockable);
        assert_eq!(
            bedrock_type_name("entity_attack"),
            Some("minecraft:mob_attack")
        );
        assert_eq!(
            bedrock_type_name("mace_smash"),
            Some("minecraft:mace_smash")
        );
        // Sourceless generic causes (`/damage` default `none`,
        // plugin-API `plugin`) are not entity attacks: no armor,
        // no shield block, no exhaustion; Resistance, absorption
        // and hurt i-frames still apply.
        for cause in ["none", "plugin", "generic", "minecraft:none"] {
            assert_eq!(
                bedrock_type_name(cause),
                Some("minecraft:generic"),
                "{cause}"
            );
            let p = bedrock_profile(cause);
            assert!(!p.armor_applies, "{cause}");
            assert!(!p.shield_blockable, "{cause}");
            assert!(!p.exhaustion_applies, "{cause}");
            assert_eq!(p.epf_kind, "generic", "{cause}");
            assert!(p.resistance_applies, "{cause}");
            assert!(p.absorption_applies, "{cause}");
            assert!(p.hurt_frames_apply, "{cause}");
        }
    }

    #[test]
    fn foreign_namespace_cause_is_not_the_vanilla_type() {
        // Only `minecraft:` is stripped: a foreign-namespaced
        // cause must not inherit the vanilla type profile
        // (fall/void bypass armor, shield and absorption).
        for cause in ["custom:fall", "minecraft:minecraft:fall", "x:void"] {
            assert_eq!(bedrock_type_name(cause), None, "{cause}");
            let p = bedrock_profile(cause);
            assert!(p.armor_applies, "{cause}");
            assert!(p.shield_blockable, "{cause}");
            assert!(p.absorption_applies, "{cause}");
            assert!(p.resistance_applies, "{cause}");
        }
        // The real namespaced form still classifies as vanilla.
        assert_eq!(
            bedrock_type_name("minecraft:fall"),
            Some("minecraft:fall")
        );
        assert!(!bedrock_profile("minecraft:fall").armor_applies);
        assert!(!bedrock_profile("minecraft:void").absorption_applies);
        assert!(bedrock_profile("minecraft:starve").absorption_applies);
    }

    #[test]
    fn exact_horizon_type_names_round_trip() {
        // Every type name `bedrock_type_name` can return must also
        // resolve when it comes back as the cause itself; these six
        // used to return `None`, and `generic_kill`/`indirect_magic`
        // then fell into the entity-attack arm (armor, shield block
        // and exhaustion they must not have).
        for cause in [
            "generic_kill",
            "falling_stalactite",
            "falling_anvil",
            "player_attack",
            "mob_attack",
            "indirect_magic",
        ] {
            let expected = match cause {
                "generic_kill" => "minecraft:generic_kill",
                "falling_stalactite" => "minecraft:falling_stalactite",
                "falling_anvil" => "minecraft:falling_anvil",
                "player_attack" => "minecraft:player_attack",
                "mob_attack" => "minecraft:mob_attack",
                _ => "minecraft:indirect_magic",
            };
            assert_eq!(bedrock_type_name(cause), Some(expected), "{cause}");
            assert_eq!(
                bedrock_type_name(&format!("minecraft:{cause}")),
                Some(expected),
                "{cause}"
            );
        }
        let p = bedrock_profile("minecraft:generic_kill");
        assert!(!p.armor_applies);
        assert_eq!(p.epf_kind, "");
        assert!(!p.resistance_applies);
        assert!(!p.absorption_applies);
        assert!(!p.shield_blockable);
        assert!(!p.hurt_frames_apply);
        assert!(!p.exhaustion_applies);
        let p = bedrock_profile("indirect_magic");
        assert!(!p.armor_applies);
        assert_eq!(p.epf_kind, "generic");
        assert!(!p.shield_blockable);
        assert!(!p.exhaustion_applies);
        assert!(p.resistance_applies);
        assert!(p.absorption_applies);
        assert!(p.hurt_frames_apply);
        for cause in ["falling_stalactite", "falling_anvil"] {
            let p = bedrock_profile(cause);
            assert!(p.armor_applies, "{cause}");
            assert_eq!(p.epf_kind, "generic", "{cause}");
            assert!(!p.shield_blockable, "{cause}");
            assert!(p.exhaustion_applies, "{cause}");
        }
        for cause in ["mob_attack", "player_attack"] {
            let p = bedrock_profile(cause);
            assert!(p.armor_applies, "{cause}");
            assert_eq!(p.epf_kind, "generic", "{cause}");
            assert!(p.shield_blockable, "{cause}");
            assert!(p.exhaustion_applies, "{cause}");
        }
    }

    #[test]
    fn catalog_rejects_non_hex_non_finite_and_negative_exhaustion() {
        let catalog = |exhaustion: &str| {
            super::Catalog::from_json(
                &serde_json::json!({
                    "data_version": crate::DATA_VERSION,
                    "types": [{
                        "id": "minecraft:lava",
                        "exhaustion": exhaustion,
                        "scaling": "always",
                        "effects": "burning",
                        "death_message_type": "default",
                        "message_id": "lava"
                    }]
                }),
                &serde_json::json!({}),
            )
        };
        assert!(catalog("3dcccccd").is_ok());
        // '+'-prefixed and NaN/infinite bit patterns are not exports.
        assert!(catalog("+3dccccc").is_err());
        assert!(catalog("7fc00000").is_err());
        assert!(catalog("7f800000").is_err());
        // -1.0: finite, but a negative hunger charge is corruption.
        assert!(catalog("bf800000").is_err());
        // -0.0: `< 0.0` is false for it, but its sign bit is not
        // something an export writes for a zero exhaustion.
        assert!(catalog("80000000").is_err());
        // 0.0 stays valid (several vanilla types exhaust nothing).
        assert!(catalog("00000000").is_ok());
    }

    #[test]
    fn catalog_profile_shield_needs_a_direct_hit() {
        // No tag resources at all: environmental types are then
        // in neither `bypasses_shield` nor `no_impact`, which the
        // old tag-only derivation read as shield-blockable.
        let types: Vec<_> = [
            "minecraft:lava",
            "minecraft:cactus",
            "minecraft:arrow",
            "minecraft:explosion",
            "minecraft:mob_attack",
        ]
        .into_iter()
        .map(|id| {
            serde_json::json!({
                "id": id,
                "exhaustion": "3dcccccd",
                "scaling": "always",
                "effects": "hurt",
                "death_message_type": "default",
                "message_id": "test"
            })
        })
        .collect();
        let catalog = super::Catalog::from_json(
            &serde_json::json!({
                "data_version": crate::DATA_VERSION,
                "types": types
            }),
            &serde_json::json!({}),
        )
        .expect("test catalog");
        // A shield cannot stop environmental damage; the
        // catalog-derived profile must agree with the free one.
        for cause in ["lava", "cactus"] {
            assert!(!bedrock_profile(cause).shield_blockable, "{cause}");
            assert!(
                !catalog
                    .bedrock_profile(cause)
                    .expect(cause)
                    .shield_blockable,
                "{cause}"
            );
        }
        // Direct hits stay blockable in both profiles.
        for cause in ["arrow", "explosion", "mob_attack", "melee"] {
            assert!(bedrock_profile(cause).shield_blockable, "{cause}");
            assert!(
                catalog
                    .bedrock_profile(cause)
                    .expect(cause)
                    .shield_blockable,
                "{cause}"
            );
        }
        // The guardian beam harmonizes to `mob_attack` but is
        // not a direct hit a shield stops.
        for cause in ["guardian", "elder_guardian", "minecraft:guardian"] {
            assert!(!bedrock_profile(cause).shield_blockable, "{cause}");
            assert!(
                !catalog
                    .bedrock_profile(cause)
                    .expect(cause)
                    .shield_blockable,
                "{cause}"
            );
        }
    }
}
