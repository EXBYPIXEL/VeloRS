//! Pinned registered MobEffect particle factories and native option identity.
//!
//! Live output: `bedrock_show_particles` is the sole owner of the
//! Bedrock MobEffect packet's particles bool for every add/update
//! packet the server emits (player-effect apply, consume-effect
//! add/update/promotion, plugin/command remove promotion, survival
//! grant/expiry promotion in `src/server.rs`); no caller hardcodes
//! that bool. `vanilla_particle` is called by `effect_sync`'s
//! Bedrock adapter for per-effect particle identity/colour (with a
//! constant fallback only for Bedrock-only effects); that identity
//! has no Bedrock wire form, so only the count/visibility it feeds
//! and actor flag 5 reach the wire. `EffectValue` has no caller
//! anywhere and is parked `pub(crate)`.
use crate::{DATA_VERSION, compression::invalid, synced_values::SyncedValue};
use serde_json::Value;
use std::{borrow::Cow, collections::BTreeMap, io, sync::Arc};

pub const AMBIENT_ALPHA: u8 = 38;

#[derive(Debug)]
pub struct ParticleData {
    // Every vanilla kind is a `'static` literal (the colour factory's
    // `minecraft:entity_effect` and the registered simple constants),
    // so borrowing it avoids a heap `String` copy on every fresh
    // colour option `Catalog::create` mints; only a runtime catalog
    // (`Catalog::from_json`) owns its kind. Fresh-object identity is
    // unaffected: it lives in the enclosing `Arc`, not the kind.
    pub kind: Cow<'static, str>,
    pub color: Option<u32>,
}
/// ColorParticleOption and SimpleParticleType use object equality. Cloning an
/// option retains that object; constructing a color option creates a new one.
#[derive(Clone, Debug)]
pub struct Particle(Arc<ParticleData>);
impl Particle {
    pub fn data(&self) -> &ParticleData {
        &self.0
    }
    pub fn same_reference(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl PartialEq for Particle {
    fn eq(&self, other: &Self) -> bool {
        self.same_reference(other)
    }
}
impl Eq for Particle {}

enum Factory {
    Color(u32),
    Constant(Particle),
}
pub struct Catalog {
    effects: BTreeMap<String, Factory>,
}
impl Catalog {
    /// The native exporter verifies inherited factories, captured arguments,
    /// option classes and identity. No recovered game assets are embedded here.
    pub fn from_json(value: &Value) -> io::Result<Self> {
        if value["data_version"].as_i64() != Some(i64::from(DATA_VERSION))
            || value["ambient_alpha"].as_u64() != Some(u64::from(AMBIENT_ALPHA))
        {
            return Err(invalid("effect particle catalog version mismatch"));
        }
        // Unknown keys are exporter data this catalog cannot express
        // (e.g. a dust particle's scale): dropping them silently
        // would register a different factory than the one captured,
        // the same silent loss the contradictory-field checks below
        // already reject.
        reject_unknown_keys(value, &["data_version", "ambient_alpha", "effects"])?;
        let mut effects = BTreeMap::new();
        let mut simple = BTreeMap::<String, Particle>::new();
        for item in value["effects"]
            .as_array()
            .ok_or_else(|| invalid("missing effects"))?
        {
            reject_unknown_keys(item, &["id", "factory", "color", "particle"])?;
            let id = identifier(&item["id"])?;
            let factory = match item["factory"].as_str() {
                Some("color") => {
                    // A colour factory creates a fresh entity_effect
                    // option from its colour alone; a carried particle
                    // option contradicts that and must not be silently
                    // dropped (as the constant branch already rejects a
                    // carried colour).
                    if !item["particle"].is_null() {
                        return Err(invalid("color factory must not carry a particle"));
                    }
                    Factory::Color(color(&item["color"])?)
                }
                Some("constant") => {
                    if !item["color"].is_null() {
                        return Err(invalid("constant factory must not carry a color"));
                    }
                    let p = &item["particle"];
                    reject_unknown_keys(p, &["type", "color"])?;
                    let kind = identifier(&p["type"])?;
                    if !p["color"].is_null() {
                        return Err(invalid("expected registered simple constant particle"));
                    }
                    let particle = simple
                        .entry(kind.clone())
                        .or_insert_with(|| {
                            Particle(Arc::new(ParticleData {
                                kind: Cow::Owned(kind),
                                color: None,
                            }))
                        })
                        .clone();
                    Factory::Constant(particle)
                }
                _ => return Err(invalid("unknown registered particle factory")),
            };
            if effects.insert(id, factory).is_some() {
                return Err(invalid("duplicate effect particle definition"));
            }
        }
        Ok(Self { effects })
    }
    pub fn contains(&self, effect: &str) -> bool {
        self.effects.contains_key(effect)
    }
    /// Actual registered factories are pure: only the ambient flag changes a
    /// colored option. Constant options retain their registry object identity.
    pub fn create(&self, effect: &str, ambient: bool) -> Option<Particle> {
        Some(match self.effects.get(effect)? {
            Factory::Color(color) => Particle(Arc::new(ParticleData {
                kind: Cow::Borrowed("minecraft:entity_effect"),
                color: Some(
                    (u32::from(if ambient { AMBIENT_ALPHA } else { 255 }) << 24)
                        | (color & 0xffffff),
                ),
            })),
            Factory::Constant(particle) => particle.clone(),
        })
    }
}
fn reject_unknown_keys(value: &Value, allowed: &[&str]) -> io::Result<()> {
    if let Some(object) = value.as_object() {
        if object.keys().any(|key| !allowed.contains(&key.as_str())) {
            return Err(invalid("unknown effect particle catalog field"));
        }
    }
    Ok(())
}
fn identifier(value: &Value) -> io::Result<String> {
    let name = value
        .as_str()
        .ok_or_else(|| invalid("expected particle identifier"))?;
    let canonical =
        horizon_core::identifier::Identifier::parse(name).map_err(|e| invalid(format!("{e:?}")))?;
    if canonical.to_string() != name {
        return Err(invalid("noncanonical particle identifier"));
    }
    Ok(name.into())
}
fn color(value: &Value) -> io::Result<u32> {
    // The captured argument is the registered `MobEffect` colour: an
    // RGB value (every vanilla factory colour above fits 24 bits),
    // with alpha supplied only by the ambient flag at creation. A
    // colour carrying alpha/high bits is a different captured
    // argument (e.g. an ARGB spelling); `create` masks to 24 bits,
    // so accepting it would silently truncate it and register a
    // different factory than the one captured, the same silent loss
    // the unknown/contradictory-field checks above reject.
    value
        .as_u64()
        .and_then(|v| u32::try_from(v).ok())
        .filter(|v| *v <= 0x00ff_ffff)
        .ok_or_else(|| invalid("invalid particle color"))
}

/// Pinned vanilla `MobEffects` particle factories, in Horizon
/// registration order: `(effect, factory)`. Colours are Horizon's
/// registered `MobEffect` colours (the same table
/// `horizon-client-core::potions::EFFECTS` carries for the client; this
/// crate cannot depend on it without a cycle, so the server-side factory
/// table lives here, with the factory logic). Most effects use the
/// inherited colour factory (`ColorParticleOption` over
/// `minecraft:entity_effect`); the six trial/raid-omen and
/// trial-chamber effects (trial omen, raid omen, wind charged,
/// weaving, oozing, infested) override it with a registered simple
/// particle constant (`small_gust`, `item_cobweb` and `item_slime`
/// for wind charged / weaving / oozing, not a coloured swirl). Bedrock-only effects
/// (e.g. `fatal_poison`) have no Horizon factory and are absent.
enum VanillaFactory {
    Color(u32),
    Constant(&'static str),
}
const VANILLA_FACTORIES: &[(&str, VanillaFactory)] = &[
    ("minecraft:speed", VanillaFactory::Color(3402751)),
    ("minecraft:slowness", VanillaFactory::Color(9154528)),
    ("minecraft:haste", VanillaFactory::Color(14270531)),
    ("minecraft:mining_fatigue", VanillaFactory::Color(4866583)),
    ("minecraft:strength", VanillaFactory::Color(16762624)),
    ("minecraft:instant_health", VanillaFactory::Color(16262179)),
    ("minecraft:instant_damage", VanillaFactory::Color(11101546)),
    ("minecraft:jump_boost", VanillaFactory::Color(16646020)),
    ("minecraft:nausea", VanillaFactory::Color(5578058)),
    ("minecraft:regeneration", VanillaFactory::Color(13458603)),
    ("minecraft:resistance", VanillaFactory::Color(9520880)),
    ("minecraft:fire_resistance", VanillaFactory::Color(16750848)),
    ("minecraft:water_breathing", VanillaFactory::Color(10017472)),
    ("minecraft:invisibility", VanillaFactory::Color(16185078)),
    ("minecraft:blindness", VanillaFactory::Color(2039587)),
    ("minecraft:night_vision", VanillaFactory::Color(12779366)),
    ("minecraft:hunger", VanillaFactory::Color(5797459)),
    ("minecraft:weakness", VanillaFactory::Color(4738376)),
    ("minecraft:poison", VanillaFactory::Color(8889187)),
    ("minecraft:wither", VanillaFactory::Color(7561558)),
    ("minecraft:health_boost", VanillaFactory::Color(16284963)),
    ("minecraft:absorption", VanillaFactory::Color(2445989)),
    ("minecraft:saturation", VanillaFactory::Color(16262179)),
    ("minecraft:glowing", VanillaFactory::Color(9740385)),
    ("minecraft:levitation", VanillaFactory::Color(13565951)),
    ("minecraft:luck", VanillaFactory::Color(5882118)),
    ("minecraft:unluck", VanillaFactory::Color(12624973)),
    ("minecraft:slow_falling", VanillaFactory::Color(15978425)),
    ("minecraft:conduit_power", VanillaFactory::Color(1950417)),
    ("minecraft:dolphins_grace", VanillaFactory::Color(8954814)),
    ("minecraft:bad_omen", VanillaFactory::Color(745784)),
    ("minecraft:hero_of_the_village", VanillaFactory::Color(4521796)),
    ("minecraft:darkness", VanillaFactory::Color(2696993)),
    (
        "minecraft:trial_omen",
        VanillaFactory::Constant("minecraft:trial_omen"),
    ),
    (
        "minecraft:raid_omen",
        VanillaFactory::Constant("minecraft:raid_omen"),
    ),
    (
        "minecraft:wind_charged",
        VanillaFactory::Constant("minecraft:small_gust"),
    ),
    (
        "minecraft:weaving",
        VanillaFactory::Constant("minecraft:item_cobweb"),
    ),
    (
        "minecraft:oozing",
        VanillaFactory::Constant("minecraft:item_slime"),
    ),
    (
        "minecraft:infested",
        VanillaFactory::Constant("minecraft:infested"),
    ),
    ("minecraft:breath_of_the_nautilus", VanillaFactory::Color(65518)),
];

fn vanilla_catalog() -> &'static Catalog {
    static CATALOG: std::sync::OnceLock<Catalog> = std::sync::OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut effects = BTreeMap::new();
        // One shared registry object per simple particle type, exactly
        // as in `Catalog::from_json`.
        let mut simple = BTreeMap::<&str, Particle>::new();
        for (id, factory) in VANILLA_FACTORIES {
            let factory = match factory {
                VanillaFactory::Color(color) => Factory::Color(*color),
                VanillaFactory::Constant(kind) => Factory::Constant(
                    simple
                        .entry(*kind)
                        .or_insert_with(|| {
                            Particle(Arc::new(ParticleData {
                                kind: Cow::Borrowed(*kind),
                                color: None,
                            }))
                        })
                        .clone(),
                ),
            };
            let previous = effects.insert((*id).to_string(), factory);
            debug_assert!(previous.is_none(), "duplicate vanilla factory {id}");
        }
        Catalog { effects }
    })
}

/// Canonical Horizon effect id for a production spelling. Production
/// stores bare names, `minecraft:`-prefixed names, mob brain-memory
/// `effect_<name>` names (including the shortened mob-store key
/// `effect_hero` for `hero_of_the_village`, as `effect_sync` maps it),
/// and the Bedrock command aliases (`jump`, `fatigue`, `healing`, ...);
/// every one of those must resolve to the same registered factory, not
/// silently miss it. A foreign namespace
/// is left untouched: it is not a vanilla effect.
fn canonical_effect_id(effect: &str) -> Cow<'_, str> {
    // Fast path for the already-canonical spelling production stores
    // most often: stripping the one `minecraft:` namespace below and
    // re-adding it is the identity when the bare name has no further
    // namespace/mob-store prefix, no ASCII uppercase for the lowering
    // to change, and is not a Bedrock alias. Borrowing it avoids the
    // lowercased copy and the reformatted `String` on every
    // particle/visibility resolution; every other spelling takes the
    // allocating path below unchanged.
    if let Some(bare) = effect.strip_prefix("minecraft:") {
        // One scan rejects both a further namespace and any ASCII
        // uppercase the lowering would change.
        if !bare.starts_with("effect_")
            && !bare
                .bytes()
                .any(|byte| byte == b':' || byte.is_ascii_uppercase())
            && !matches!(
                bare,
                "jump"
                    | "fatigue"
                    | "healing"
                    | "harming"
                    | "confusion"
                    | "regen"
                    | "damage_resistance"
                    | "village_hero"
                    | "hero"
            )
        {
            return Cow::Borrowed(effect);
        }
    }
    // Restored/external spellings are not canonicalized upstream
    // (saved records restore names verbatim, as `effect_sync`
    // notes), so case and prefix order must not matter:
    // `Minecraft:Speed`, `SPEED` and `effect_minecraft:speed`
    // denote the same registered effect. A foreign namespace is
    // left untouched: it is not a vanilla effect.
    // Lowercasing only allocates when there is an ASCII uppercase
    // byte to change; the common bare/alias spellings (`speed`,
    // `jump`, `effect_speed`) are already lowercase and borrow.
    let lowered: Cow<'_, str> =
        if effect.bytes().any(|byte| byte.is_ascii_uppercase()) {
            Cow::Owned(effect.to_ascii_lowercase())
        } else {
            Cow::Borrowed(effect)
        };
    let mut bare: &str = &lowered;
    // At most one namespace and one mob-store prefix, in either
    // order: repeated prefixes (`minecraft:minecraft:speed`,
    // `effect_effect_speed`) are not production spellings and must
    // not silently resolve to the vanilla factory.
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
    if bare.contains(':') {
        // Foreign/repeated namespace: returned untouched, so the
        // original spelling is borrowed rather than copied.
        return Cow::Borrowed(effect);
    }
    let bare = match bare {
        "jump" => "jump_boost",
        "fatigue" => "mining_fatigue",
        "healing" => "instant_health",
        "harming" => "instant_damage",
        "confusion" => "nausea",
        "regen" => "regeneration",
        "damage_resistance" => "resistance",
        "village_hero" | "hero" => "hero_of_the_village",
        other => other,
    };
    Cow::Owned(format!("minecraft:{bare}"))
}

/// The Horizon particle option a production effect spelling creates,
/// or `None` when the effect has no Horizon factory (Bedrock-only or
/// foreign-namespace effects).
pub fn vanilla_particle(effect: &str, ambient: bool) -> Option<Particle> {
    vanilla_catalog().create(&canonical_effect_id(effect), ambient)
}

/// Bedrock harmonization of Horizon's effect-particle sync.
///
/// Java syncs the created particle option itself (kind, ARGB colour with
/// ambient alpha, object identity). Bedrock's `MobEffect` packet has no
/// particle-option field at all: it carries only the effect id and a
/// `particles` bool, and the client renders that effect's particles
/// itself. The harmonized output is therefore exactly the instance's
/// `visible` flag (`show_particles`): a visible instance shows
/// particles and a hidden instance (`hideParticles`) never does,
/// whatever the factory. Ambient only changes the Java option's
/// alpha, which Bedrock cannot express, so it does not change the
/// bool. Effects with no Horizon factory (Bedrock-only, e.g.
/// `fatal_poison`) keep the caller's visibility too: the Bedrock
/// client owns their rendering. Factory presence cannot change this
/// bool for any spelling, so resolving it here would be dead work
/// (canonicalization allocations plus a catalog lookup per packet,
/// with the result discarded); `vanilla_particle` remains the owner
/// of factory identity where that identity is actually consumed.
pub fn bedrock_show_particles(_effect: &str, visible: bool, _ambient: bool) -> bool {
    visible
}

/// The three synchronized value kinds used for living effect presentation.
/// Lists compare element object identity, including repeated fresh colors.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)] // Parked: no caller anywhere yet (see module header).
pub(crate) enum EffectValue {
    Flags(u8),
    Ambient(bool),
    Particles(Arc<[Particle]>),
}
impl SyncedValue for EffectValue {
    fn native_equal(&self, other: &Self) -> bool {
        self == other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_factory_fresh_identity_and_ambient_alpha() {
        let catalog = vanilla_catalog();
        let a = catalog.create("minecraft:speed", false).unwrap();
        let b = catalog.create("minecraft:speed", false).unwrap();
        // ColorParticleOption: fresh object per creation, clone retains it.
        assert_ne!(a, b);
        assert_eq!(a, a.clone());
        assert_eq!(a.data().kind, "minecraft:entity_effect");
        // The fixed colour-factory kind is borrowed, not a fresh heap
        // `String` per option; identity above still differs per mint.
        assert!(matches!(
            a.data().kind,
            Cow::Borrowed("minecraft:entity_effect")
        ));
        assert_eq!(a.data().color, Some(0xff00_0000 | 3402751));
        let ambient = catalog.create("minecraft:speed", true).unwrap();
        assert_eq!(
            ambient.data().color,
            Some((u32::from(AMBIENT_ALPHA) << 24) | 3402751)
        );
    }

    #[test]
    fn constant_factory_retains_registry_identity() {
        let catalog = vanilla_catalog();
        let a = catalog.create("minecraft:trial_omen", false).unwrap();
        let b = catalog.create("minecraft:trial_omen", true).unwrap();
        assert!(a.same_reference(&b));
        assert_eq!(a.data().kind, "minecraft:trial_omen");
        // Registered simple constants borrow their `'static` kind too.
        assert!(matches!(
            a.data().kind,
            Cow::Borrowed("minecraft:trial_omen")
        ));
        assert_eq!(a.data().color, None);
        // All six registered constant overrides, not coloured swirls:
        // wind charged / weaving / oozing emit their item/gust
        // particles in vanilla, with the shared registry identity
        // and no colour for ambient to tint.
        for (effect, kind) in [
            ("minecraft:raid_omen", "minecraft:raid_omen"),
            ("minecraft:wind_charged", "minecraft:small_gust"),
            ("minecraft:weaving", "minecraft:item_cobweb"),
            ("minecraft:oozing", "minecraft:item_slime"),
            ("minecraft:infested", "minecraft:infested"),
        ] {
            let plain = catalog.create(effect, false).unwrap();
            let ambient = catalog.create(effect, true).unwrap();
            assert!(plain.same_reference(&ambient), "{effect}");
            assert_eq!(plain.data().kind, kind, "{effect}");
            assert_eq!(plain.data().color, None, "{effect}");
        }
    }

    #[test]
    fn production_spellings_resolve_to_the_registered_factory() {
        // Bare, namespaced, brain-memory and Bedrock-alias spellings of
        // one effect create that effect's Horizon particle option; a
        // spelling that missed the catalog would silently drop it.
        for spelling in [
            "jump_boost",
            "minecraft:jump_boost",
            "jump",
            "minecraft:jump",
            "effect_jump_boost",
            "effect_jump",
        ] {
            let particle = vanilla_particle(spelling, false)
                .unwrap_or_else(|| panic!("{spelling} has no factory"));
            assert_eq!(particle.data().kind, "minecraft:entity_effect");
            assert_eq!(particle.data().color, Some(0xff00_0000 | 16646020));
        }
        for (alias, color) in [
            ("fatigue", 4866583),
            ("healing", 16262179),
            ("harming", 11101546),
            ("confusion", 5578058),
            ("regen", 13458603),
            ("damage_resistance", 9520880),
            ("village_hero", 4521796),
            // Shortened mob-store key: `effect_hero`, not `minecraft:hero`.
            ("effect_hero", 4521796),
            ("minecraft:effect_hero", 4521796),
        ] {
            assert_eq!(
                vanilla_particle(alias, false).unwrap().data().color,
                Some(0xff00_0000 | color),
                "{alias}"
            );
        }
        // Constant factories resolve under production spellings too and
        // keep the one shared registry object.
        let a = vanilla_particle("effect_trial_omen", false).unwrap();
        let b = vanilla_particle("minecraft:trial_omen", true).unwrap();
        assert!(a.same_reference(&b));
        // Restored/external spellings: case and prefix order do not
        // matter, exactly as `effect_sync` normalizes them.
        for spelling in [
            "SPEED",
            "Minecraft:Speed",
            "effect_minecraft:speed",
            "EFFECT_SPEED",
            "Minecraft:Jump",
        ] {
            assert!(
                vanilla_particle(spelling, false).is_some(),
                "{spelling} has no factory"
            );
        }
        assert_eq!(
            vanilla_particle("Minecraft:Jump", false)
                .unwrap()
                .data()
                .color,
            Some(0xff00_0000 | 16646020)
        );
        // Bedrock-only and foreign-namespace effects have no Horizon
        // factory; they are not silently mapped onto a vanilla one.
        assert!(vanilla_particle("fatal_poison", false).is_none());
        assert!(vanilla_particle("minecraft:fatal_poison", false).is_none());
        assert!(vanilla_particle("custom:speed", false).is_none());
        // Repeated prefixes are not production spellings: only one
        // namespace and one mob-store prefix may be stripped.
        assert!(vanilla_particle("minecraft:minecraft:speed", false).is_none());
        assert!(vanilla_particle("effect_effect_speed", false).is_none());
        assert!(vanilla_particle("minecraft:effect_minecraft:speed", false).is_none());
        // All forty registered Horizon effects carry a factory.
        assert_eq!(vanilla_catalog().effects.len(), 40);
    }

    #[test]
    fn bedrock_bool_is_instance_visibility() {
        assert!(bedrock_show_particles("speed", true, false));
        assert!(bedrock_show_particles("minecraft:speed", true, true));
        assert!(bedrock_show_particles("jump", true, false));
        assert!(!bedrock_show_particles("effect_jump", false, false));
        assert!(!bedrock_show_particles("speed", false, false));
        assert!(!bedrock_show_particles("trial_omen", false, true));
        // Bedrock-only effect: no Horizon factory, caller visibility kept.
        assert!(bedrock_show_particles("fatal_poison", true, false));
        assert!(!bedrock_show_particles("fatal_poison", false, false));
        // Factory presence never changes the bool, so spellings with
        // no registered factory at all (foreign namespace, empty)
        // keep visibility exactly as registered ones do; this pins
        // the equivalence that lets the function skip resolving the
        // factory on the packet path.
        assert!(bedrock_show_particles("custom:speed", true, true));
        assert!(!bedrock_show_particles("custom:speed", false, true));
        assert!(bedrock_show_particles("", true, false));
        assert!(!bedrock_show_particles("", false, false));
    }

    #[test]
    fn catalog_rejects_contradictory_factory_fields() {
        // Each factory kind has exactly one captured argument: a colour
        // factory carrying a particle option, or a constant factory
        // carrying a colour, is contradictory exporter data and must
        // error instead of silently dropping one side.
        let catalog = |effect: serde_json::Value| {
            Catalog::from_json(&serde_json::json!({
                "data_version": crate::DATA_VERSION,
                "ambient_alpha": AMBIENT_ALPHA,
                "effects": [effect],
            }))
        };
        assert!(catalog(serde_json::json!({
            "id": "minecraft:speed",
            "factory": "color",
            "color": 3402751,
            "particle": { "type": "minecraft:trial_omen", "color": null },
        }))
        .is_err());
        assert!(catalog(serde_json::json!({
            "id": "minecraft:trial_omen",
            "factory": "constant",
            "color": 1484454,
            "particle": { "type": "minecraft:trial_omen", "color": null },
        }))
        .is_err());
        // The uncontradictory forms still load and create their option.
        let color = catalog(serde_json::json!({
            "id": "minecraft:speed",
            "factory": "color",
            "color": 3402751,
        }))
        .unwrap();
        assert_eq!(
            color.create("minecraft:speed", false).unwrap().data().color,
            Some(0xff00_0000 | 3402751)
        );
        let constant = catalog(serde_json::json!({
            "id": "minecraft:trial_omen",
            "factory": "constant",
            "particle": { "type": "minecraft:trial_omen", "color": null },
        }))
        .unwrap();
        let constant_particle = constant.create("minecraft:trial_omen", false).unwrap();
        assert_eq!(constant_particle.data().kind, "minecraft:trial_omen");
        // A runtime catalog's kind is not `'static`, so it stays owned
        // (and still compares equal to the plain spelling above).
        assert!(matches!(constant_particle.data().kind, Cow::Owned(_)));
        // Unknown fields are captured exporter data this catalog
        // cannot express (a dust scale, a per-effect alpha): they
        // must error instead of being silently dropped and
        // registering a different factory than the one captured.
        assert!(catalog(serde_json::json!({
            "id": "minecraft:trial_omen",
            "factory": "constant",
            "particle": { "type": "minecraft:dust", "color": null, "scale": 2.0 },
        }))
        .is_err());
        assert!(catalog(serde_json::json!({
            "id": "minecraft:speed",
            "factory": "color",
            "color": 3402751,
            "ambient_alpha": 128,
        }))
        .is_err());
        assert!(Catalog::from_json(&serde_json::json!({
            "data_version": crate::DATA_VERSION,
            "ambient_alpha": AMBIENT_ALPHA,
            "effects": [],
            "extra": true,
        }))
        .is_err());
        // A colour with alpha/high bits is not the registered RGB
        // argument: creation masks to 24 bits, so loading it would
        // silently truncate the captured colour instead of erroring.
        assert!(catalog(serde_json::json!({
            "id": "minecraft:speed",
            "factory": "color",
            "color": 0xff00_0000u32 | 3402751,
        }))
        .is_err());
        // The full 24-bit RGB range still loads.
        let white = catalog(serde_json::json!({
            "id": "minecraft:speed",
            "factory": "color",
            "color": 0x00ff_ffff,
        }))
        .unwrap();
        assert_eq!(
            white.create("minecraft:speed", false).unwrap().data().color,
            Some(0xffff_ffff)
        );
    }

    #[test]
    fn canonical_spelling_fast_path_borrows_and_matches_allocating_path() {
        // Already-canonical ids are borrowed, not copied: this is the
        // allocation the fast path exists to avoid, so assert the
        // borrowing itself rather than a timing number.
        assert!(matches!(
            canonical_effect_id("minecraft:speed"),
            Cow::Borrowed("minecraft:speed")
        ));
        assert!(matches!(
            canonical_effect_id("minecraft:hero_of_the_village"),
            Cow::Borrowed("minecraft:hero_of_the_village")
        ));
        // Every non-canonical spelling still resolves exactly as the
        // allocating path always has, including the spellings the
        // fast path must not borrow: aliases under the namespace,
        // mob-store prefixes, and uppercase.
        for (spelling, canonical) in [
            ("speed", "minecraft:speed"),
            ("jump", "minecraft:jump_boost"),
            ("effect_speed", "minecraft:speed"),
            ("minecraft:jump", "minecraft:jump_boost"),
            ("minecraft:hero", "minecraft:hero_of_the_village"),
            ("minecraft:effect_hero", "minecraft:hero_of_the_village"),
            ("effect_minecraft:speed", "minecraft:speed"),
            ("minecraft:effect_speed", "minecraft:speed"),
            ("minecraft:SPEED", "minecraft:speed"),
            ("Minecraft:Speed", "minecraft:speed"),
            ("SPEED", "minecraft:speed"),
            ("effect_effect_speed", "minecraft:effect_speed"),
        ] {
            assert_eq!(canonical_effect_id(spelling), canonical, "{spelling}");
            assert!(
                matches!(canonical_effect_id(spelling), Cow::Owned(_)),
                "{spelling} must take the allocating path"
            );
        }
        // Foreign/repeated namespaces are returned untouched and now
        // borrowed instead of copied; the value is unchanged, so
        // they still miss the catalog exactly as before.
        for spelling in [
            "custom:speed",
            "minecraft:minecraft:speed",
            "minecraft:speed:extra",
        ] {
            assert!(matches!(
                canonical_effect_id(spelling),
                Cow::Borrowed(returned) if returned == spelling
            ));
            assert!(vanilla_particle(spelling, false).is_none(), "{spelling}");
        }
    }
}
