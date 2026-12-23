//! The parts of vanilla's `DimensionType` Horizon reads, and the attributes keyed on the level today.
//!
//! Live production path: `Level::dimension_type` (`level/mod.rs`) answers
//! `DimensionFacts::of_level`, read by buckets/hooks/fluids/tick/creaking/
//! timeline/speleothem for `water_evaporates`, `fast_lava`, `infiniburn`,
//! `nether_portal_spawns_piglin` and `has_timeline`; the root crate's
//! `src/dimensions.rs` adapter (a local duplicate struct, not deleted here)
//! reads `vanilla`, `Skybox`/`CardinalLight`, `bed_rule` tests/names,
//! `moon_phase`/`moon_brightness` and `teleportation_scale`.
//! Honest gap: nothing in production calls `set_levels`/`add_level`/
//! `remove_level` yet, and `worldgen::overrides::level_facts` (the
//! `base_for_type` + `patched` producer) is test-only, so `LEVELS` stays
//! empty at runtime and `of_level` always answers the built-in type: a
//! data pack's dimension type does not reach gameplay until an integrator
//! wires that chain. `from_json` likewise has no production caller (the
//! prepared-files test only); packs go through `patched`. The whole
//! `attributes` map is validated against the vanilla registry (an unknown
//! `minecraft:` attribute or a refused entry for one this file does not
//! store refuses the type, as the codec does), but only the subset above
//! is stored; an entry in another namespace is left unvalidated and
//! unread, since a mod may have registered it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, RwLock};

use horizon_core::{identifier::Identifier, level_key::LevelKey};
use serde_json::Value;

use crate::environment_attributes::{Entry, Value as AttributeValue, attribute};
use crate::worldgen::overrides::LevelHeight;
use crate::worldgen::value_provider::IntProvider;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skybox {
    None,
    Overworld,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardinalLight {
    Default,
    Nether,
}

/// `BedRule.Rule`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedRuleTest {
    Always,
    WhenDark,
    Never,
}

impl BedRuleTest {
    /// `BedRule.Rule.test`.
    pub fn test(self, dark_outside: bool) -> bool {
        match self {
            Self::Always => true,
            Self::WhenDark => dark_outside,
            Self::Never => false,
        }
    }

    /// The name a dimension type's JSON gives it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Always => "always",
            Self::WhenDark => "when_dark",
            Self::Never => "never",
        }
    }

    fn parse(name: &str) -> Result<Self, String> {
        match name {
            "always" => Ok(Self::Always),
            "when_dark" => Ok(Self::WhenDark),
            "never" => Ok(Self::Never),
            _ => Err(format!("unknown bed rule {name:?}")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BedRule {
    pub can_sleep: BedRuleTest,
    pub can_set_spawn: BedRuleTest,
    pub destroy_on_use: bool,
    pub destroy_on_leave: bool,
}

impl BedRule {
    pub const CAN_SLEEP_WHEN_DARK: Self = Self {
        can_sleep: BedRuleTest::WhenDark,
        can_set_spawn: BedRuleTest::Always,
        destroy_on_use: false,
        destroy_on_leave: false,
    };
    pub const DESTROY_ON_USE: Self = Self {
        can_sleep: BedRuleTest::Never,
        can_set_spawn: BedRuleTest::Never,
        destroy_on_use: true,
        destroy_on_leave: false,
    };
    pub const DESTROY_ON_LEAVE: Self = Self {
        can_sleep: BedRuleTest::WhenDark,
        can_set_spawn: BedRuleTest::Never,
        destroy_on_use: false,
        destroy_on_leave: true,
    };

    fn destroy_flag(v: &Value, k: &str) -> Result<bool, String> {
        match v.get(k) {
            None => Ok(false),
            Some(flag) => flag
                .as_bool()
                .ok_or_else(|| format!("bed rule {k} is not a boolean")),
        }
    }

    fn from_json(v: &Value) -> Result<Self, String> {
        let rule = |k: &str| {
            BedRuleTest::parse(v[k].as_str().ok_or_else(|| format!("bed rule needs {k}"))?)
        };
        Ok(Self {
            can_sleep: rule("can_sleep")?,
            can_set_spawn: rule("can_set_spawn")?,
            destroy_on_use: Self::destroy_flag(v, "destroy_on_use")?,
            destroy_on_leave: Self::destroy_flag(v, "destroy_on_leave")?,
        })
    }
}

/// `DimensionType.MOON_BRIGHTNESS_PER_PHASE`, by `MoonPhase.index()`.
const MOON_BRIGHTNESS_PER_PHASE: [f32; 8] = [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75];

/// A dimension type, with the gameplay attributes `EnvironmentAttributes` defaults fill in.
#[derive(Clone, Debug)]
pub struct DimensionFacts {
    pub id: String,
    pub has_fixed_time: bool,
    pub has_ender_dragon_fight: bool,
    pub coordinate_scale: f64,
    pub height: LevelHeight,
    pub infiniburn: String,
    pub ambient_light: f32,
    pub monster_spawn_light_level: IntProvider,
    pub monster_spawn_block_light_limit: i32,
    pub skybox: Skybox,
    pub cardinal_light: CardinalLight,
    pub default_clock: Option<String>,
    pub timelines: Vec<String>,
    pub water_evaporates: bool,
    pub fast_lava: bool,
    pub respawn_anchor_works: bool,
    pub nether_portal_spawns_piglin: bool,
    pub piglins_zombify: bool,
    pub snow_golem_melts: bool,
    pub can_start_raid: bool,
    pub sky_light_level: f32,
    /// `EnvironmentAttributes.CLOUD_HEIGHT`: where the dimension's clouds start
    /// (its 192.33 default where the dimension type doesn't set one).
    pub cloud_height: f32,
    /// `EnvironmentAttributes.CLOUD_COLOR`'s alpha: 0 where the dimension has
    /// no clouds at all (`Entity.isInClouds`), 0.8 in the overworld.
    pub cloud_color_alpha: f32,
    pub bed_rule: BedRule,
    pub straw_bed_rule: BedRule,
}

const VANILLA_TYPES: [&str; 4] = [
    "minecraft:overworld",
    "minecraft:overworld_caves",
    "minecraft:the_nether",
    "minecraft:the_end",
];

static VANILLA: LazyLock<[DimensionFacts; 4]> = LazyLock::new(|| {
    let overworld = |id: &str, has_ceiling: bool| DimensionFacts {
        id: id.to_owned(),
        has_fixed_time: false,
        has_ender_dragon_fight: false,
        coordinate_scale: 1.0,
        height: LevelHeight {
            min_y: -64,
            height: 384,
            logical_height: 384,
            has_skylight: true,
            has_ceiling,
        },
        infiniburn: "#minecraft:infiniburn_overworld".to_owned(),
        ambient_light: 0.0,
        monster_spawn_light_level: IntProvider::Uniform { min: 0, max: 7 },
        monster_spawn_block_light_limit: 0,
        skybox: Skybox::Overworld,
        cardinal_light: CardinalLight::Default,
        default_clock: Some("minecraft:overworld".to_owned()),
        timelines: [
            "minecraft:villager_schedule",
            "minecraft:day",
            "minecraft:moon",
            "minecraft:early_game",
        ]
        .map(str::to_owned)
        .to_vec(),
        water_evaporates: false,
        fast_lava: false,
        respawn_anchor_works: false,
        nether_portal_spawns_piglin: true,
        piglins_zombify: true,
        snow_golem_melts: false,
        can_start_raid: true,
        sky_light_level: 15.0,
        // `ARGB.vector4fFromARGB32(ARGB.white(0.8F))` and 192.33.
        cloud_height: 192.33,
        cloud_color_alpha: 0.8,
        bed_rule: BedRule::CAN_SLEEP_WHEN_DARK,
        straw_bed_rule: BedRule::DESTROY_ON_LEAVE,
    };
    let overworld_type = overworld("minecraft:overworld", false);
    let caves = overworld("minecraft:overworld_caves", true);
    let nether = DimensionFacts {
        id: "minecraft:the_nether".to_owned(),
        has_fixed_time: true,
        coordinate_scale: 8.0,
        height: LevelHeight {
            min_y: 0,
            height: 256,
            logical_height: 128,
            has_skylight: false,
            has_ceiling: true,
        },
        infiniburn: "#minecraft:infiniburn_nether".to_owned(),
        ambient_light: 0.1,
        monster_spawn_light_level: IntProvider::Constant(7),
        monster_spawn_block_light_limit: 15,
        skybox: Skybox::None,
        cardinal_light: CardinalLight::Nether,
        default_clock: None,
        timelines: vec!["minecraft:villager_schedule".to_owned()],
        water_evaporates: true,
        fast_lava: true,
        respawn_anchor_works: true,
        nether_portal_spawns_piglin: false,
        piglins_zombify: false,
        snow_golem_melts: true,
        can_start_raid: false,
        sky_light_level: 4.0,
        // No cloud colour: no clouds to stand in, though 192.33 stays the height.
        cloud_color_alpha: 0.0,
        bed_rule: BedRule::DESTROY_ON_USE,
        straw_bed_rule: BedRule::DESTROY_ON_USE,
        ..overworld_type.clone()
    };
    let end = DimensionFacts {
        id: "minecraft:the_end".to_owned(),
        has_fixed_time: true,
        has_ender_dragon_fight: true,
        height: LevelHeight {
            min_y: 0,
            height: 256,
            logical_height: 256,
            has_skylight: true,
            has_ceiling: false,
        },
        infiniburn: "#minecraft:infiniburn_end".to_owned(),
        ambient_light: 0.25,
        monster_spawn_light_level: IntProvider::Constant(15),
        skybox: Skybox::End,
        default_clock: Some("minecraft:the_end".to_owned()),
        timelines: vec!["minecraft:villager_schedule".to_owned()],
        nether_portal_spawns_piglin: false,
        cloud_color_alpha: 0.0,
        bed_rule: BedRule::DESTROY_ON_USE,
        straw_bed_rule: BedRule::DESTROY_ON_USE,
        ..overworld_type.clone()
    };
    [overworld_type, caves, nether, end]
});

/// The levels whose dimension type a data pack or a mod changed or added, by level key: set at each
/// world load, so a pack-less world reads none.
static LEVELS: LazyLock<RwLock<HashMap<LevelKey, &'static DimensionFacts>>> =
    LazyLock::new(Default::default);

/// Whether `LEVELS` holds any entry, published by each writer under the
/// write lock after it changes the table. `of_level` is read on hot paths
/// (buckets/fluids/hooks/tick) while the table stays empty in a pack-less
/// world, so the common case answers the built-in type from this one
/// atomic load instead of a contended `RwLock` read (an atomic RMW on a
/// shared cache line) plus a `HashMap` hash of the level key. A reader
/// that sees `false` while an add is still in flight linearises before
/// that add; once a writer has returned, its `Release` store is what an
/// `Acquire` load here observes.
static LEVELS_NONEMPTY: AtomicBool = AtomicBool::new(false);

impl DimensionFacts {
    /// A level's dimension type: the one a data pack or a mod gave it (`set_levels`), else a
    /// built-in level's own, else the Overworld's.
    pub fn of_level(level: LevelKey) -> &'static Self {
        if !LEVELS_NONEMPTY.load(Ordering::Acquire) {
            return Self::of_builtin_level(level);
        }
        let levels = LEVELS.read().unwrap_or_else(|e| e.into_inner());
        levels
            .get(&level)
            .copied()
            .unwrap_or_else(|| Self::of_builtin_level(level))
    }

    /// The vanilla type `id` names, or the Overworld's for any other id: what a pack's type for `id`
    /// changes.
    pub fn base_for_type(id: &str) -> &'static Self {
        Self::vanilla(id).unwrap_or_else(Self::overworld)
    }

    /// Adds the dimension type of one level opened while the world runs (`set_levels` made the
    /// table at its load). The caller leaks `facts` once and hands the same copy to every open of
    /// the level, so opening and closing it again and again keeps one copy.
    pub fn add_level(level: LevelKey, facts: &'static Self) {
        let mut levels = LEVELS.write().unwrap_or_else(|e| e.into_inner());
        levels.insert(level, facts);
        LEVELS_NONEMPTY.store(true, Ordering::Release);
    }

    /// Drops the type of a level opened while the world runs, when it closes.
    pub fn remove_level(level: LevelKey) {
        let mut levels = LEVELS.write().unwrap_or_else(|e| e.into_inner());
        levels.remove(&level);
        LEVELS_NONEMPTY.store(!levels.is_empty(), Ordering::Release);
    }

    /// Replaces the levels' own dimension types, at a world's load. The table is leaked, as
    /// `LevelKey`s are: one small entry per level and world load.
    pub fn set_levels(levels: Vec<(LevelKey, Self)>) {
        let table = levels
            .into_iter()
            .map(|(key, facts)| (key, &*Box::leak(Box::new(facts))))
            .collect();
        let mut levels = LEVELS.write().unwrap_or_else(|e| e.into_inner());
        *levels = table;
        LEVELS_NONEMPTY.store(!levels.is_empty(), Ordering::Release);
    }

    /// A vanilla dimension type by id.
    pub fn vanilla(type_id: &str) -> Option<&'static Self> {
        VANILLA_TYPES
            .iter()
            .position(|id| *id == type_id)
            .map(|i| &VANILLA[i])
    }

    /// The type of a built-in level; any other key gets the Overworld's.
    pub fn of_builtin_level(level: LevelKey) -> &'static Self {
        match level {
            LevelKey::NETHER => &VANILLA[2],
            LevelKey::END => &VANILLA[3],
            _ => Self::overworld(),
        }
    }

    pub fn overworld() -> &'static Self {
        &VANILLA[0]
    }

    /// `EnvironmentAttributeMap.Entry.createCodec`: a dimension layer entry
    /// (a plain value, or `{"modifier": op, "argument": ...}`) applied to the
    /// value inherited from the layer below it -- the attribute default for a
    /// fresh type, the base type's fact for a patched one. An omitted entry
    /// leaves the inherited fact untouched; a refused entry is an error, as
    /// the codec refuses the whole dimension type. A present-but-null entry
    /// is not an omitted one: it is refused like any wrong-typed value,
    /// not silently read as the inherited fact.
    /// The entry `attributes` names for `id`: `minecraft:`-namespaced, bare,
    /// or with the empty namespace (`:gameplay/fast_lava`), which
    /// `Identifier.parse` also defaults to `minecraft`. Two spellings at
    /// once are one attribute named twice, which `EnvironmentAttributeMap`'s
    /// codec refuses as a duplicate; picking one here would silently drop
    /// the other, invalid or not.
    fn attribute_lookup<'a>(attributes: &'a Value, id: &str) -> Result<Option<&'a Value>, String> {
        let bare = id.strip_prefix("minecraft:").unwrap_or(id);
        let colon = format!(":{bare}");
        let mut found = None;
        for spelling in [id, bare, &colon] {
            if let Some(entry) = attributes.get(spelling) {
                if found.is_some() {
                    return Err(format!("duplicate attribute {id}"));
                }
                found = Some(entry);
            }
        }
        Ok(found)
    }

    /// `Identifier.parse`: a bare or empty-namespace id (`day`, `:day`)
    /// names the `minecraft:` one. The codec canonicalises timelines, the
    /// default clock and the infiniburn tag this way; stored verbatim, a
    /// pack's `"timelines": ["day", "moon"]` never matched the production
    /// readers' `has_timeline("minecraft:day")` / `moon_phase`, and
    /// `"#in_nether"` was not the tag `patched` expands. Validation is
    /// horizon-core's `Identifier` owner (the local split-only copy is
    /// deleted): text that is no identifier at all (`Day`, `a b`,
    /// `a:b:c`, `..:x`) is refused as the codec refuses it, instead of
    /// being stored where no reader can ever match it. An empty path
    /// names no timeline/clock/tag either, so it is refused with them
    /// rather than stored as a dead `minecraft:`.
    fn identifier(id: &str) -> Result<String, String> {
        let parsed =
            Identifier::parse(id).map_err(|_| format!("invalid identifier {id:?}"))?;
        if parsed.path().is_empty() {
            return Err(format!("invalid identifier {id:?}"));
        }
        Ok(parsed.to_string())
    }

    /// A timeline tag id, `#` kept, its identifier canonicalised; a
    /// bare id names a single timeline, so it stays untagged.
    fn tag_identifier(id: &str) -> Result<String, String> {
        match id.strip_prefix('#') {
            Some(tag) => Ok(format!("#{}", Self::identifier(tag)?)),
            None => Self::identifier(id),
        }
    }

    /// The infiniburn tag: always a tag, so a spelling without `#`
    /// (`infiniburn_nether`, `minecraft:infiniburn_nether`) names the
    /// same tag as `#minecraft:infiniburn_nether`, the form the
    /// vanilla types store and the fire tick looks up. Stored
    /// untagged, it matched no tag lookup and the dimension silently
    /// had no infiniburn blocks.
    fn infiniburn_tag(id: &str) -> Result<String, String> {
        let tag = id.strip_prefix('#').unwrap_or(id);
        Ok(format!("#{}", Self::identifier(tag)?))
    }

    /// `EnvironmentAttributeMap.CODEC` over the whole map, not only the
    /// entries this file stores: an unknown attribute in the `minecraft`
    /// namespace (bare and `:`-prefixed names default to it) or a refused
    /// entry for a registered one -- `visual/fog_color: "yes"` -- refuses
    /// the dimension type instead of being silently dropped while the
    /// stored facts apply. An entry in another namespace is left alone:
    /// a mod may have registered it, and this registry cannot judge it.
    fn validate_attributes(attributes: &Value) -> Result<(), String> {
        let Some(map) = attributes.as_object() else {
            return Ok(());
        };
        let mut seen: Vec<&str> = Vec::with_capacity(map.len());
        for (id, entry) in map {
            // A key that is no identifier at all (`Example:Custom`,
            // `a:b:c`) is refused in any namespace: left to the
            // namespace split below, it read as a mod's own entry and
            // was silently dropped, where the codec's identifier key
            // refuses the map.
            if Identifier::parse(id).is_err() {
                return Err(format!("invalid attribute {id}"));
            }
            let Some(registered) = attribute(id) else {
                match id.split_once(':') {
                    None | Some(("" | "minecraft", _)) => {
                        return Err(format!("unknown attribute {id}"));
                    }
                    Some(_) => continue,
                }
            };
            if seen.contains(&registered.id) {
                return Err(format!("duplicate attribute {id}"));
            }
            seen.push(registered.id);
            Entry::parse(registered, entry).map_err(|e| format!("{id}: {e}"))?;
        }
        Ok(())
    }

    fn attribute_entry(
        attributes: &Value,
        id: &str,
        inherited: AttributeValue,
    ) -> Result<AttributeValue, String> {
        let Some(entry) = Self::attribute_lookup(attributes, id)? else {
            return Ok(inherited);
        };
        let attribute = attribute(id).ok_or_else(|| format!("{id} is not registered"))?;
        Ok(attribute.sanitize(
            Entry::parse(attribute, entry)
                .map_err(|e| format!("{id}: {e}"))?
                .apply(&inherited),
        ))
    }

    fn bool_attribute(
        attributes: &Value,
        key: &str,
        inherited: bool,
    ) -> Result<bool, String> {
        match Self::attribute_entry(
            attributes,
            &format!("minecraft:gameplay/{key}"),
            AttributeValue::Bool(inherited),
        )? {
            AttributeValue::Bool(v) => Ok(v),
            _ => unreachable!("{key} is a boolean attribute"),
        }
    }

    fn bed_attribute(
        attributes: &Value,
        key: &str,
        inherited: BedRule,
    ) -> Result<BedRule, String> {
        let id = format!("minecraft:gameplay/{key}");
        // Present-but-null is refused below, not read as omitted.
        let Some(entry) = Self::attribute_lookup(attributes, &id)? else {
            return Ok(inherited);
        };
        // `BedRule`'s codec is the entry's value; an `override` modifier
        // names that value as its argument. No other modifier applies.
        let value = match entry.get("modifier") {
            None => entry,
            Some(Value::String(op)) if op == "override" => entry
                .get("argument")
                .ok_or_else(|| format!("{id}: override needs an argument"))?,
            Some(Value::String(op)) => {
                return Err(format!("{id}: modifier {op} is not allowed"))
            }
            Some(_) => return Err(format!("{id}: modifier is not a string")),
        };
        BedRule::from_json(value).map_err(|e| format!("{id}: {e}"))
    }

    fn cloud_attributes(attributes: &Value, height: f32, alpha: f32) -> Result<(f32, f32), String> {
        let AttributeValue::Float(height) = Self::attribute_entry(
            attributes,
            "minecraft:visual/cloud_height",
            AttributeValue::Float(height),
        )?
        else {
            unreachable!("cloud height is a float")
        };
        let AttributeValue::Argb(color) = Self::attribute_entry(
            attributes,
            "minecraft:visual/cloud_color",
            AttributeValue::Argb([0.0, 0.0, 0.0, alpha]),
        )?
        else {
            unreachable!("cloud color is ARGB")
        };
        Ok((height, color[3]))
    }

    /// Reads a dimension type's JSON; `timeline_tag` expands a timeline tag id to its timelines.
    pub fn from_json(
        id: &str,
        json: &Value,
        timeline_tag: &dyn Fn(&str) -> Vec<String>,
    ) -> Result<Self, String> {
        if !json.is_object() {
            return Err(format!("{id} dimension type is not an object"));
        }
        let height = LevelHeight::of_json(json).ok_or("invalid level height")?;
        // As in `patched`, a field named with the wrong type is refused,
        // not silently read as its default.
        let flag = |k: &str, default: bool| -> Result<bool, String> {
            match json.get(k) {
                None => Ok(default),
                Some(v) => v
                    .as_bool()
                    .ok_or_else(|| format!("{id} {k} is not a boolean")),
            }
        };
        let name = |k: &str| json[k].as_str();
        let number = |k: &str| json[k].as_f64().ok_or_else(|| format!("{id} needs {k}"));
        let attributes = &json["attributes"];
        // Present-but-null is not omitted (as for an attribute entry):
        // a named field of the wrong type refuses the type.
        if json.get("attributes").is_some_and(|a| !a.is_object()) {
            return Err(format!("{id} attributes is not an object"));
        }
        Self::validate_attributes(attributes)?;
        let bool_attr = |k: &str, default: bool| Self::bool_attribute(attributes, k, default);
        let (cloud_height, cloud_color_alpha) = Self::cloud_attributes(attributes, 192.33, 0.0)?;
        let AttributeValue::Float(sky_light_level) = Self::attribute_entry(
            attributes,
            "minecraft:gameplay/sky_light_level",
            AttributeValue::Float(15.0),
        )?
        else {
            unreachable!("sky light level is a float")
        };
        // Only an omitted field defaults: a present-but-null
        // `timelines`/`default_clock` is a wrong-typed named field,
        // refused like a null `skybox` above, not read as empty/none.
        let timelines = match json.get("timelines") {
            None => Vec::new(),
            Some(Value::String(s)) => match s.strip_prefix('#') {
                // The expansion is canonicalised like every other stored
                // timeline: a tag file's bare `day`/`moon` values stored
                // verbatim never matched `has_timeline("minecraft:day")`
                // or carried a moon, and a malformed value was stored
                // dead instead of refusing the type.
                Some(tag) => timeline_tag(&Self::identifier(tag)?)
                    .iter()
                    .map(|timeline| Self::identifier(timeline))
                    .collect::<Result<Vec<_>, _>>()?,
                None => vec![Self::identifier(s)?],
            },
            Some(Value::Array(items)) => items
                .iter()
                .map(|v| {
                    v.as_str()
                        .ok_or_else(|| format!("{id} timelines holds a non-string"))
                        .and_then(Self::identifier)
                })
                .collect::<Result<Vec<_>, _>>()?,
            Some(_) => return Err(format!("{id} has invalid timelines")),
        };
        let default_clock = match json.get("default_clock") {
            None => None,
            Some(Value::String(s)) => Some(Self::identifier(s)?),
            Some(Value::Object(o)) => Some(Self::identifier(
                o.get("id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("{id} default_clock needs an id"))?,
            )?),
            Some(_) => return Err(format!("{id} has invalid default_clock")),
        };
        Ok(Self {
            id: id.to_owned(),
            has_fixed_time: flag("has_fixed_time", false)?,
            has_ender_dragon_fight: flag("has_ender_dragon_fight", false)?,
            coordinate_scale: Some(number("coordinate_scale")?)
                .filter(|scale| Self::valid_coordinate_scale(*scale))
                .ok_or_else(|| format!("{id} coordinate_scale is outside 1.0E-5 to 3.0E7"))?,
            height,
            infiniburn: Self::infiniburn_tag(
                name("infiniburn").ok_or_else(|| format!("{id} needs infiniburn"))?,
            )?,
            ambient_light: Some(number("ambient_light")?)
                .filter(|light| (0.0..=1.0).contains(light))
                .ok_or_else(|| format!("{id} ambient_light is outside 0.0 to 1.0"))?
                as f32,
            monster_spawn_light_level: IntProvider::from_json(
                &json["monster_spawn_light_level"].to_string(),
            )
            .map_err(|e| format!("{id} monster_spawn_light_level: {e:?}"))?,
            // `Codec.intRange(0, 15)`: outside it the codec refuses the type,
            // as it does `ambient_light` above.
            monster_spawn_block_light_limit: match json["monster_spawn_block_light_limit"]
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
            {
                Some(n) if (0..=15).contains(&n) => n,
                Some(_) => {
                    return Err(format!(
                        "{id} monster_spawn_block_light_limit is outside 0 to 15"
                    ))
                }
                None => {
                    return Err(format!("{id} needs monster_spawn_block_light_limit"))
                }
            },
            skybox: match match json.get("skybox") {
                None => "overworld",
                Some(v) => v
                    .as_str()
                    .ok_or_else(|| format!("{id} skybox is not a string"))?,
            } {
                "none" => Skybox::None,
                "overworld" => Skybox::Overworld,
                "end" => Skybox::End,
                other => return Err(format!("unknown skybox {other:?}")),
            },
            cardinal_light: match match json.get("cardinal_light") {
                None => "default",
                Some(v) => v
                    .as_str()
                    .ok_or_else(|| format!("{id} cardinal_light is not a string"))?,
            } {
                "default" => CardinalLight::Default,
                "nether" => CardinalLight::Nether,
                other => return Err(format!("unknown cardinal light {other:?}")),
            },
            default_clock,
            timelines,
            water_evaporates: bool_attr("water_evaporates", false)?,
            fast_lava: bool_attr("fast_lava", false)?,
            respawn_anchor_works: bool_attr("respawn_anchor_works", false)?,
            nether_portal_spawns_piglin: bool_attr("nether_portal_spawns_piglin", false)?,
            piglins_zombify: bool_attr("piglins_zombify", true)?,
            snow_golem_melts: bool_attr("snow_golem_melts", false)?,
            can_start_raid: bool_attr("can_start_raid", true)?,
            sky_light_level,
            cloud_height,
            cloud_color_alpha,
            bed_rule: Self::bed_attribute(attributes, "bed_rule", BedRule::CAN_SLEEP_WHEN_DARK)?,
            straw_bed_rule: Self::bed_attribute(
                attributes,
                "straw_bed_rule",
                BedRule::DESTROY_ON_LEAVE,
            )?
        })
    }

    /// `base` with the fields `json` names over it: a mod's dimension type names only what it
    /// changes, and a data pack's names them all. Timelines and the clock change when `json` names
    /// `timelines` as a vanilla tag (`#minecraft:in_overworld`, `in_nether`, `in_end` or
    /// `universal`), a timeline id or a list of ids (any other tag stays `base`'s), and a field
    /// the codec refuses is an error.
    pub fn patched(base: &Self, id: &str, json: &Value) -> Result<Self, String> {
        if !json.is_object() {
            return Err(format!("{id} dimension type is not an object"));
        }
        let mut out = base.clone();
        out.id = id.to_owned();
        // Height fields merge over `base` like every other field: naming only
        // `coordinate_scale` (or only `min_y`) must not reset the Nether's
        // ceiling/skylight/logical height to the codec's open-sky defaults.
        // A named `height` without `logical_height` takes the codec default
        // (the new height); otherwise the base's logical height stays. The
        // merged value goes through `LevelHeight::of_json`, the one range
        // check, so no second validation lives here.
        {
            let h = base.height;
            let mut merged = serde_json::json!({
                "min_y": h.min_y, "height": h.height,
                "logical_height": h.logical_height,
                "has_skylight": h.has_skylight, "has_ceiling": h.has_ceiling,
            });
            for k in ["min_y", "height", "logical_height"] {
                if let Some(v) = json.get(k) {
                    if v.as_i64().and_then(|n| i32::try_from(n).ok()).is_none() {
                        return Err(format!("{id} {k} is not an integer"));
                    }
                    merged[k] = v.clone();
                }
            }
            if json.get("height").is_some() && json.get("logical_height").is_none() {
                merged["logical_height"] = merged["height"].clone();
            }
            for k in ["has_skylight", "has_ceiling"] {
                if let Some(v) = json.get(k) {
                    if !v.is_boolean() {
                        return Err(format!("{id} {k} is not a boolean"));
                    }
                    merged[k] = v.clone();
                }
            }
            out.height = LevelHeight::of_json(&merged).ok_or("invalid level height")?;
        }
        // A field `json` names with the wrong type is refused, not silently
        // left at the base's value.
        let flag = |k: &str| -> Result<Option<bool>, String> {
            match json.get(k) {
                None => Ok(None),
                Some(v) => v
                    .as_bool()
                    .map(Some)
                    .ok_or_else(|| format!("{id} {k} is not a boolean")),
            }
        };
        let attributes = &json["attributes"];
        // Present-but-null is not omitted (as for an attribute entry):
        // a named field of the wrong type refuses the type.
        if json.get("attributes").is_some_and(|a| !a.is_object()) {
            return Err(format!("{id} attributes is not an object"));
        }
        Self::validate_attributes(attributes)?;
        if let Some(v) = flag("has_fixed_time")? {
            out.has_fixed_time = v;
        }
        if let Some(v) = flag("has_ender_dragon_fight")? {
            out.has_ender_dragon_fight = v;
        }
        if let Some(v) = json.get("coordinate_scale") {
            let v = v
                .as_f64()
                .ok_or_else(|| format!("{id} coordinate_scale is not a number"))?;
            if !Self::valid_coordinate_scale(v) {
                return Err(format!("{id} coordinate_scale is outside 1.0E-5 to 3.0E7"));
            }
            out.coordinate_scale = v;
        }
        if let Some(v) = json.get("infiniburn") {
            out.infiniburn = Self::infiniburn_tag(
                v.as_str()
                    .ok_or_else(|| format!("{id} infiniburn is not a string"))?,
            )?;
        }
        if let Some(v) = json.get("ambient_light") {
            let v = v
                .as_f64()
                .ok_or_else(|| format!("{id} ambient_light is not a number"))?;
            // `Codec.floatRange(0.0F, 1.0F)`, as `coordinate_scale` is ranged
            // above: outside it (or past `f32`, where the cast made `inf`)
            // the codec refuses the type, not lightens the dimension.
            if !(0.0..=1.0).contains(&v) {
                return Err(format!("{id} ambient_light is outside 0.0 to 1.0"));
            }
            out.ambient_light = v as f32;
        }
        if let Some(v) = json.get("monster_spawn_light_level") {
            out.monster_spawn_light_level = IntProvider::from_json(&v.to_string())
                .map_err(|e| format!("{id} monster_spawn_light_level: {e:?}"))?;
        }
        if let Some(v) = json.get("monster_spawn_block_light_limit") {
            // `Codec.intRange(0, 15)`, as in `from_json`.
            out.monster_spawn_block_light_limit = match v
                .as_i64()
                .and_then(|n| i32::try_from(n).ok())
            {
                Some(n) if (0..=15).contains(&n) => n,
                Some(_) => {
                    return Err(format!(
                        "{id} monster_spawn_block_light_limit is outside 0 to 15"
                    ))
                }
                None => {
                    return Err(format!(
                        "{id} monster_spawn_block_light_limit is not an integer"
                    ))
                }
            };
        }
        if json.get("skybox").is_some_and(|v| !v.is_string()) {
            return Err(format!("{id} skybox is not a string"));
        }
        if let Some(name) = json["skybox"].as_str() {
            out.skybox = match name {
                "none" => Skybox::None,
                "overworld" => Skybox::Overworld,
                "end" => Skybox::End,
                other => return Err(format!("unknown skybox {other:?}")),
            };
        }
        if json.get("cardinal_light").is_some_and(|v| !v.is_string()) {
            return Err(format!("{id} cardinal_light is not a string"));
        }
        if let Some(name) = json["cardinal_light"].as_str() {
            out.cardinal_light = match name {
                "default" => CardinalLight::Default,
                "nether" => CardinalLight::Nether,
                other => return Err(format!("unknown cardinal light {other:?}")),
            };
        }
        let timelines = match json.get("timelines") {
            None => None,
            Some(Value::String(tag)) => match Self::tag_identifier(tag)?.as_str() {
                "#minecraft:in_overworld" => Some(VANILLA[0].timelines.clone()),
                "#minecraft:in_nether" => Some(VANILLA[2].timelines.clone()),
                "#minecraft:in_end" => Some(VANILLA[3].timelines.clone()),
                // The tag `in_nether`/`in_end` hold: only the villager
                // schedule. Falling into the unknown-tag arm below kept
                // the base's day/moon timelines and clock instead.
                "#minecraft:universal" => {
                    Some(vec!["minecraft:villager_schedule".to_owned()])
                }
                tag if tag.starts_with('#') => None,
                id => Some(vec![id.to_owned()]),
            },
            Some(Value::Array(ids)) => Some(
                ids.iter()
                    .map(|v| {
                        v.as_str()
                            .ok_or_else(|| format!("{id} timelines holds a non-string"))
                            .and_then(Self::identifier)
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            Some(_) => return Err(format!("{id} has invalid timelines")),
        };
        // The clock `json` names, validated; `None` inside `Some` is an
        // explicit clear, the outer `None` leaves the base's clock alone.
        let named_clock = match json.get("default_clock") {
            None => None,
            Some(Value::Null) => Some(None),
            Some(Value::String(s)) => Some(Some(Self::identifier(s)?)),
            Some(Value::Object(o)) => Some(Some(Self::identifier(
                o.get("id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("{id} default_clock needs an id"))?,
            )?)),
            Some(_) => return Err(format!("{id} has invalid default_clock")),
        };
        if let Some(timelines) = timelines {
            out.timelines = timelines;
            // A type with its own timelines has the clock it names, or none.
            out.default_clock = named_clock.flatten();
        } else if let Some(clock) = named_clock {
            // Naming only the clock changes only the clock.
            out.default_clock = clock;
        }
        out.water_evaporates =
            Self::bool_attribute(attributes, "water_evaporates", base.water_evaporates)?;
        out.fast_lava = Self::bool_attribute(attributes, "fast_lava", base.fast_lava)?;
        out.respawn_anchor_works = Self::bool_attribute(
            attributes,
            "respawn_anchor_works",
            base.respawn_anchor_works,
        )?;
        out.nether_portal_spawns_piglin = Self::bool_attribute(
            attributes,
            "nether_portal_spawns_piglin",
            base.nether_portal_spawns_piglin,
        )?;
        out.piglins_zombify =
            Self::bool_attribute(attributes, "piglins_zombify", base.piglins_zombify)?;
        out.snow_golem_melts =
            Self::bool_attribute(attributes, "snow_golem_melts", base.snow_golem_melts)?;
        out.can_start_raid =
            Self::bool_attribute(attributes, "can_start_raid", base.can_start_raid)?;
        let AttributeValue::Float(sky_light_level) = Self::attribute_entry(
            attributes,
            "minecraft:gameplay/sky_light_level",
            AttributeValue::Float(base.sky_light_level),
        )?
        else {
            unreachable!("sky light level is a float")
        };
        out.sky_light_level = sky_light_level;
        (out.cloud_height, out.cloud_color_alpha) =
            Self::cloud_attributes(attributes, base.cloud_height, base.cloud_color_alpha)?;
        out.bed_rule = Self::bed_attribute(attributes, "bed_rule", base.bed_rule)?;
        out.straw_bed_rule =
            Self::bed_attribute(attributes, "straw_bed_rule", base.straw_bed_rule)?;
        Ok(out)
    }

    pub fn has_timeline(&self, id: &str) -> bool {
        // Exact first (the production spelling), then the bare /
        // empty-namespace spelling against the borrowed parse parts:
        // no canonical string is allocated, and text that is no
        // identifier matches nothing.
        if self.timelines.iter().any(|t| t == id) {
            return true;
        }
        // A spelling with a non-empty namespace canonicalises to
        // itself when it is a valid identifier (the borrowed parts
        // are slices of `id`, defaulted only when the namespace is
        // missing or empty) and is refused when it is not, so the
        // parse branch below could only re-find the exact match just
        // missed. Skip its parse and second scan on that miss -- the
        // Nether/End `moon_phase` query -- and let only the bare /
        // empty-namespace spellings, whose canonical form differs
        // from the text, reach it.
        if matches!(id.find(':'), Some(index) if index > 0) {
            return false;
        }
        Identifier::borrowed_parse_parts(id).is_some_and(|(namespace, path)| {
            !path.is_empty()
                && self.timelines.iter().any(|t| {
                    t.strip_prefix(namespace)
                        .and_then(|rest| rest.strip_prefix(':'))
                        == Some(path)
                })
        })
    }

    /// Whether `scale` is a coordinate scale the codec takes: `Codec.doubleRange(1.0E-5F, 3.0E7)`
    /// (`DimensionType.java:89`, the float widened). Inside it the ratio of two scales is finite.
    fn valid_coordinate_scale(scale: f64) -> bool {
        (f64::from(1.0e-5_f32)..=3.0e7).contains(&scale)
    }

    /// `EnvironmentAttributes.MOON_PHASE`'s index at the overworld clock's `total`
    /// ticks: the `minecraft:moon` timeline's keyframes (`MoonPhase.startTick`), or
    /// `FULL_MOON` where the dimension's timelines do not have it, as in the Nether
    /// and the End, where the attribute keeps its default.
    pub fn moon_phase(&self, total: i64) -> usize {
        if !self.has_timeline("minecraft:moon") {
            return 0;
        }
        total.div_euclid(24_000).rem_euclid(8) as usize
    }

    /// `ServerLevel.getMoonBrightness`.
    pub fn moon_brightness(&self, total: i64) -> f32 {
        MOON_BRIGHTNESS_PER_PHASE[self.moon_phase(total)]
    }

    /// `DimensionType.getTeleportationScale`.
    pub fn teleportation_scale(from: &Self, to: &Self) -> f64 {
        from.coordinate_scale / to.coordinate_scale
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn resources() -> Option<PathBuf> {
        let root = std::env::var_os("HORIZON_RESOURCES")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.local/horizon-client/26.3")
            });
        root.join("data/minecraft/dimension_type")
            .is_dir()
            .then_some(root)
    }

    fn read(path: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(path).expect("file")).expect("json")
    }

    fn bounds(p: &IntProvider) -> (i32, i32) {
        match p {
            IntProvider::Constant(n) => (*n, *n),
            IntProvider::Uniform { min, max } => (*min, *max),
            other => panic!("unexpected provider {other:?}"),
        }
    }

    #[test]
    fn vanilla_facts_match_the_prepared_files() {
        let Some(root) = resources() else {
            eprintln!("skipping: no prepared data");
            return;
        };
        let tags = root.join("data/minecraft/tags/timeline");
        fn expand(dir: &Path, tag: &str, out: &mut Vec<String>) {
            let name = tag.strip_prefix("minecraft:").unwrap_or(tag);
            let json = read(&dir.join(format!("{name}.json")));
            for value in json["values"].as_array().expect("values") {
                let value = value.as_str().expect("id");
                match value.strip_prefix('#') {
                    Some(inner) => expand(dir, inner, out),
                    None => out.push(value.to_owned()),
                }
            }
        }
        let timeline_tag = |tag: &str| {
            let mut out = Vec::new();
            expand(&tags, tag, &mut out);
            out
        };
        for id in VANILLA_TYPES {
            let file = id.strip_prefix("minecraft:").unwrap();
            let json = read(&root.join(format!("data/minecraft/dimension_type/{file}.json")));
            let parsed = DimensionFacts::from_json(id, &json, &timeline_tag).expect(id);
            let built = DimensionFacts::vanilla(id).expect(id);
            let (mut a, mut b) = (parsed.clone(), built.clone());
            assert_eq!(
                bounds(&a.monster_spawn_light_level),
                bounds(&b.monster_spawn_light_level),
                "{id}"
            );
            a.monster_spawn_light_level = IntProvider::Constant(0);
            b.monster_spawn_light_level = IntProvider::Constant(0);
            assert_eq!(format!("{a:?}"), format!("{b:?}"), "{id}");
        }
    }

    #[test]
    fn built_in_levels_use_their_own_type() {
        let ty = |k| DimensionFacts::of_builtin_level(k).id.as_str();
        assert_eq!(ty(LevelKey::OVERWORLD), "minecraft:overworld");
        assert_eq!(ty(LevelKey::NETHER), "minecraft:the_nether");
        assert_eq!(ty(LevelKey::END), "minecraft:the_end");
        assert_eq!(
            ty(LevelKey::parse("example:sky").unwrap()),
            "minecraft:overworld"
        );
        assert!(DimensionFacts::vanilla("example:sky").is_none());
    }

    #[test]
    fn only_the_overworld_timelines_carry_a_moon() {
        let facts = |id: &str| DimensionFacts::vanilla(id).expect(id);
        // The `minecraft:moon` timeline's keyframes: `MoonPhase.startTick`, every
        // 24000 ticks of the overworld clock, over a period of eight phases.
        let overworld = facts("minecraft:overworld");
        assert_eq!(overworld.moon_phase(0), 0);
        assert_eq!(overworld.moon_phase(24_000), 1);
        assert_eq!(overworld.moon_phase(102_000), 4);
        assert_eq!(overworld.moon_phase(191_999), 7);
        assert_eq!(overworld.moon_phase(192_000), 0);
        assert_eq!(overworld.moon_brightness(102_000), 0.0);
        // `#minecraft:in_nether` and `#minecraft:in_end` hold only
        // `#minecraft:universal`: `visual/moon_phase` keeps its `FULL_MOON` default.
        for id in ["minecraft:the_nether", "minecraft:the_end"] {
            for total in [0, 102_000, 4 * 24_000 + 1] {
                assert_eq!(facts(id).moon_phase(total), 0, "{id} at {total}");
                assert_eq!(facts(id).moon_brightness(total), 1.0, "{id} at {total}");
            }
        }
    }

    #[test]
    fn portals_scale_by_the_coordinate_scales() {
        let (over, nether) = (
            DimensionFacts::of_builtin_level(LevelKey::OVERWORLD),
            DimensionFacts::of_builtin_level(LevelKey::NETHER),
        );
        assert_eq!(DimensionFacts::teleportation_scale(nether, over), 8.0);
        assert_eq!(DimensionFacts::teleportation_scale(over, nether), 0.125);
    }

    #[test]
    fn bed_rules_test_the_light() {
        assert!(BedRuleTest::WhenDark.test(true));
        assert!(!BedRuleTest::WhenDark.test(false));
        assert!(BedRuleTest::Always.test(false));
        assert!(!BedRuleTest::Never.test(true));
    }

    #[test]
    fn timelines_come_from_the_type() {
        assert!(DimensionFacts::overworld().has_timeline("minecraft:day"));
        let end = DimensionFacts::of_builtin_level(LevelKey::END);
        assert!(!end.has_timeline("minecraft:day"));
        assert!(end.has_timeline("minecraft:villager_schedule"));
    }

    /// `has_timeline` answers the namespaced spelling from the exact
    /// scan alone (it canonicalises to itself, or is no identifier):
    /// the bare and empty-namespace spellings still name the
    /// `minecraft:` timeline, a foreign namespace is not defaulted,
    /// and malformed text matches nothing in either spelling.
    #[test]
    fn has_timeline_spellings_agree() {
        let overworld = DimensionFacts::overworld();
        for id in ["minecraft:day", "day", ":day"] {
            assert!(overworld.has_timeline(id), "{id}");
        }
        let end = DimensionFacts::of_builtin_level(LevelKey::END);
        for id in ["minecraft:day", "day", ":day", "minecraft:moon"] {
            assert!(!end.has_timeline(id), "{id}");
        }
        assert!(end.has_timeline("villager_schedule"));
        let mut foreign = overworld.clone();
        foreign.timelines = vec!["test:cycle".to_owned()];
        assert!(foreign.has_timeline("test:cycle"));
        for id in ["cycle", ":cycle", "test:day", "minecraft:cycle"] {
            assert!(!foreign.has_timeline(id), "{id}");
        }
        for id in ["", ":", "minecraft:", "a:b:c", "..:day", "Day", "minecraft:Day"] {
            assert!(!overworld.has_timeline(id), "{id}");
        }
    }
}

#[cfg(test)]
mod level_type_tests {
    use super::*;

    #[test]
    fn a_partial_type_changes_only_the_fields_it_names() {
        let json = serde_json::json!({
            "min_y": -32, "height": 128, "logical_height": 128,
            "coordinate_scale": 8.0,
            "has_fixed_time": true,
            "monster_spawn_light_level": {"type": "minecraft:uniform", "min_inclusive": 0, "max_inclusive": 15},
            "attributes": {"minecraft:gameplay/fast_lava": true, "minecraft:gameplay/sky_light_level": 4.0},
        });
        let facts =
            DimensionFacts::patched(DimensionFacts::overworld(), "test:pocket", &json).unwrap();
        assert_eq!(facts.id, "test:pocket");
        assert_eq!((facts.height.min_y, facts.height.height), (-32, 128));
        assert_eq!(facts.coordinate_scale, 8.0);
        assert!(facts.has_fixed_time && facts.fast_lava);
        assert_eq!(facts.sky_light_level, 4.0);
        assert!(matches!(
            facts.monster_spawn_light_level,
            IntProvider::Uniform { min: 0, max: 15 }
        ));
        // untouched fields stay the Overworld's
        assert_eq!(facts.infiniburn, "#minecraft:infiniburn_overworld");
        assert!(facts.piglins_zombify && facts.can_start_raid && !facts.respawn_anchor_works);
    }

    /// A type that names `timelines` takes them and its clock; one that does not keeps the base's.
    #[test]
    fn named_timelines_and_a_clock_replace_the_bases() {
        let with = |extra: serde_json::Value| {
            let mut json = serde_json::json!({"min_y": 0, "height": 64});
            json.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            DimensionFacts::patched(DimensionFacts::overworld(), "test:x", &json).unwrap()
        };
        let base = DimensionFacts::overworld();
        let kept = with(serde_json::json!({}));
        assert_eq!(
            (&kept.timelines, &kept.default_clock),
            (&base.timelines, &base.default_clock)
        );
        let nether = with(serde_json::json!({"timelines": "#minecraft:in_nether"}));
        assert!(!nether.has_timeline("minecraft:day"));
        assert!(nether.has_timeline("minecraft:villager_schedule"));
        assert_eq!(nether.default_clock, None);
        // `#minecraft:universal` is the tag `in_nether`/`in_end` hold:
        // only the villager schedule, no day/moon and no clock. It used
        // to fall into the unknown-tag arm and silently keep the base's
        // timelines and clock.
        for tag in ["#minecraft:universal", "#universal"] {
            let universal = with(serde_json::json!({"timelines": tag}));
            assert_eq!(
                universal.timelines,
                ["minecraft:villager_schedule"],
                "{tag}"
            );
            assert_eq!(universal.default_clock, None, "{tag}");
            assert!(!universal.has_timeline("minecraft:day"), "{tag}");
            assert_eq!(universal.moon_phase(24_000), 0, "{tag}");
        }
        let none = with(serde_json::json!({"timelines": []}));
        assert!(none.timelines.is_empty() && none.default_clock.is_none());
        let own = with(serde_json::json!({
            "timelines": ["test:cycle"], "default_clock": "test:clock",
        }));
        assert_eq!(own.timelines, ["test:cycle"]);
        assert_eq!(own.default_clock.as_deref(), Some("test:clock"));
        // a tag this table cannot expand leaves the base's
        let unknown = with(serde_json::json!({"timelines": "#test:cycles"}));
        assert_eq!(unknown.timelines, base.timelines);
    }

    #[test]
    fn a_refused_field_is_an_error_not_a_default() {
        let bad = |extra: serde_json::Value| {
            let mut json = serde_json::json!({"min_y": 0, "height": 64});
            json.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            DimensionFacts::patched(DimensionFacts::overworld(), "test:x", &json).is_err()
        };
        assert!(bad(serde_json::json!({"skybox": "moon"})));
        assert!(bad(serde_json::json!({"cardinal_light": "up"})));
        // a scale outside the codec's range would make a portal's ratio infinite or NaN
        for scale in [0.0, f64::from_bits(1), 1.0e-6, 3.1e7, -1.0] {
            assert!(
                bad(serde_json::json!({"coordinate_scale": scale})),
                "{scale}"
            );
        }
        assert!(!bad(
            serde_json::json!({"coordinate_scale": f64::from(1.0e-5_f32)})
        ));
        assert!(!bad(serde_json::json!({"coordinate_scale": 3.0e7})));
        assert!(
            DimensionFacts::patched(
                DimensionFacts::overworld(),
                "test:x",
                &serde_json::json!({"min_y": 7, "height": 64}),
            )
            .is_err()
        );
    }


    /// Attribute entries are `EnvironmentAttributeMap.Entry`s: a modifier
    /// applies to the inherited fact (the base type's, not the attribute
    /// default), an un-namespaced id names the `minecraft:` attribute, and a
    /// refused entry refuses the type instead of silently keeping the base.
    #[test]
    fn attribute_modifiers_apply_to_the_inherited_fact() {
        let nether = DimensionFacts::vanilla("minecraft:the_nether").unwrap();
        let json = serde_json::json!({
            "min_y": 0, "height": 256, "logical_height": 128,
            "attributes": {
                // nether fast_lava=true, water_evaporates=true, sky 4, no clouds
                "minecraft:gameplay/fast_lava": {"modifier": "and", "argument": false},
                "gameplay/water_evaporates": {"modifier": "xor", "argument": true},
                "minecraft:gameplay/sky_light_level": {"modifier": "add", "argument": 2.5},
                "minecraft:visual/cloud_height": {"modifier": "add", "argument": 8},
                "minecraft:visual/cloud_color": {"modifier": "override", "argument": "#ccffffff"},
                "minecraft:gameplay/bed_rule": {"modifier": "override", "argument": {
                    "can_sleep": "when_dark", "can_set_spawn": "always",
                    "destroy_on_use": false, "destroy_on_leave": false}},
            },
        });
        let facts = DimensionFacts::patched(nether, "test:modded_nether", &json).unwrap();
        assert!(!facts.fast_lava && !facts.water_evaporates);
        assert_eq!(facts.sky_light_level, 6.5);
        assert_eq!(facts.cloud_height, nether.cloud_height + 8.0);
        assert_eq!(facts.cloud_color_alpha, 0.8);
        assert_eq!(facts.bed_rule, BedRule::CAN_SLEEP_WHEN_DARK);
        // untouched facts stay the base's
        assert!(facts.respawn_anchor_works && !facts.piglins_zombify);

        let bad = |attributes: serde_json::Value| {
            DimensionFacts::patched(
                nether,
                "test:x",
                &serde_json::json!({"min_y": 0, "height": 64, "attributes": attributes}),
            )
            .is_err()
        };
        assert!(bad(serde_json::json!({"minecraft:gameplay/fast_lava": "yes"})));
        assert!(bad(serde_json::json!({"minecraft:gameplay/sky_light_level": 99.0})));
        assert!(bad(serde_json::json!({
            "minecraft:gameplay/bed_rule": {"modifier": "add", "argument": {}}
        })));
    }

    /// Unnamed height fields stay the base's: a patch naming only
    /// `coordinate_scale` over the Nether keeps its ceiling, no skylight and
    /// logical height 128 (not the codec's open-sky defaults), and naming
    /// only `height` defaults the logical height to it.
    #[test]
    fn unnamed_height_fields_stay_the_bases() {
        let nether = DimensionFacts::vanilla("minecraft:the_nether").unwrap();
        let facts = DimensionFacts::patched(
            nether,
            "test:nether",
            &serde_json::json!({"coordinate_scale": 4.0}),
        )
        .unwrap();
        assert_eq!(facts.height, nether.height);
        let raised = DimensionFacts::patched(
            nether,
            "test:nether",
            &serde_json::json!({"min_y": -16}),
        )
        .unwrap();
        assert_eq!(
            (
                raised.height.min_y,
                raised.height.logical_height,
                raised.height.has_skylight,
                raised.height.has_ceiling
            ),
            (-16, 128, false, true)
        );
        let resized = DimensionFacts::patched(
            DimensionFacts::overworld(),
            "test:x",
            &serde_json::json!({"height": 64}),
        )
        .unwrap();
        assert_eq!(
            (resized.height.height, resized.height.logical_height),
            (64, 64)
        );
        // a lone clock changes only the clock; wrong-typed fields refuse
        let clocked = DimensionFacts::patched(
            DimensionFacts::overworld(),
            "test:x",
            &serde_json::json!({"default_clock": "test:clock"}),
        )
        .unwrap();
        assert_eq!(clocked.default_clock.as_deref(), Some("test:clock"));
        assert_eq!(clocked.timelines, DimensionFacts::overworld().timelines);
        for bad in [
            serde_json::json!({"has_fixed_time": "yes"}),
            serde_json::json!({"coordinate_scale": "8"}),
            serde_json::json!({"min_y": "0"}),
            serde_json::json!({"has_ceiling": 1}),
            serde_json::json!({"timelines": [1]}),
            serde_json::json!({"default_clock": 1}),
            serde_json::json!({"attributes": []}),
        ] {
            assert!(
                DimensionFacts::patched(nether, "test:x", &bad).is_err(),
                "{bad}"
            );
        }
    }

    /// `from_json` refuses a wrong-typed named field like `patched` does,
    /// instead of silently reading its default (a pack's `"skybox": 1` or
    /// `"timelines": [1]` used to parse as the overworld's).
    #[test]
    fn from_json_refuses_wrong_typed_fields() {
        let base = serde_json::json!({
            "min_y": 0, "height": 64, "coordinate_scale": 1.0,
            "infiniburn": "#minecraft:infiniburn_overworld",
            "ambient_light": 0.0, "monster_spawn_light_level": 7,
            "monster_spawn_block_light_limit": 0,
        });
        let parse = |extra: serde_json::Value| {
            let mut json = base.clone();
            json.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            DimensionFacts::from_json("test:x", &json, &|_| Vec::new())
        };
        assert!(parse(serde_json::json!({})).is_ok());
        for bad in [
            serde_json::json!({"has_fixed_time": "yes"}),
            serde_json::json!({"skybox": 1}),
            serde_json::json!({"cardinal_light": 1}),
            serde_json::json!({"timelines": [1]}),
            serde_json::json!({"default_clock": 1}),
            serde_json::json!({"default_clock": {}}),
            serde_json::json!({"attributes": []}),
            serde_json::json!({"attributes": {"minecraft:gameplay/bed_rule": {
                "can_sleep": "never", "can_set_spawn": "never",
                "destroy_on_use": "yes"}}}),
        ] {
            assert!(parse(bad.clone()).is_err(), "{bad}");
        }
    }

    /// A dimension type that is not an object at all (a pack file holding
    /// `[]` or `"x"`) is refused, not read as the base renamed: every
    /// `json.get(..)` on it answers `None`, so without the guard `patched`
    /// silently returned the base. A bed rule's non-string `modifier` was
    /// likewise ignored and the entry read as a plain rule.
    #[test]
    fn a_non_object_type_and_a_non_string_modifier_are_refused() {
        let base = DimensionFacts::overworld();
        for json in [
            serde_json::json!([]),
            serde_json::json!("minecraft:overworld"),
            serde_json::json!(42),
            serde_json::Value::Null,
        ] {
            assert!(
                DimensionFacts::patched(base, "test:x", &json).is_err(),
                "{json}"
            );
            assert!(
                DimensionFacts::from_json("test:x", &json, &|_| Vec::new()).is_err(),
                "{json}"
            );
        }
        let bad_modifier = serde_json::json!({"attributes": {
            "minecraft:gameplay/bed_rule": {
                "modifier": 1, "can_sleep": "always", "can_set_spawn": "always"}}});
        assert!(DimensionFacts::patched(base, "test:x", &bad_modifier).is_err());
    }

    /// A present-but-null attribute entry used to be filtered out and read
    /// as omitted, silently keeping the inherited fact, while every other
    /// wrong-typed named field is refused. It is refused now, on both the
    /// generic entry path and the bed-rule path, namespaced or not; an
    /// actually omitted entry still inherits.
    #[test]
    fn a_null_attribute_entry_is_refused_not_read_as_omitted() {
        let base = DimensionFacts::overworld();
        for attributes in [
            serde_json::json!({"minecraft:gameplay/fast_lava": null}),
            serde_json::json!({"gameplay/fast_lava": null}),
            serde_json::json!({"minecraft:gameplay/sky_light_level": null}),
            serde_json::json!({"minecraft:visual/cloud_color": null}),
            serde_json::json!({"minecraft:gameplay/bed_rule": null}),
            serde_json::json!({"minecraft:gameplay/straw_bed_rule": null}),
        ] {
            assert!(
                DimensionFacts::patched(
                    base,
                    "test:x",
                    &serde_json::json!({"attributes": attributes}),
                )
                .is_err(),
                "{attributes}"
            );
        }
        let omitted = DimensionFacts::patched(base, "test:x", &serde_json::json!({})).unwrap();
        assert_eq!(omitted.fast_lava, base.fast_lava);
        assert_eq!(omitted.bed_rule, base.bed_rule);

        let mut json = serde_json::json!({
            "min_y": 0, "height": 64, "coordinate_scale": 1.0,
            "infiniburn": "#minecraft:infiniburn_overworld",
            "ambient_light": 0.0, "monster_spawn_light_level": 7,
            "monster_spawn_block_light_limit": 0,
        });
        assert!(DimensionFacts::from_json("test:x", &json, &|_| Vec::new()).is_ok());
        json["attributes"] = serde_json::json!({"minecraft:gameplay/fast_lava": null});
        assert!(DimensionFacts::from_json("test:x", &json, &|_| Vec::new()).is_err());
    }

    /// The bare and `minecraft:`-namespaced spellings are one attribute:
    /// naming both used to pick the namespaced entry and silently drop the
    /// bare one, where `EnvironmentAttributeMap`'s codec refuses the map as
    /// a duplicate. Refused now on the generic and the bed-rule paths; one
    /// spelling alone still applies.
    #[test]
    fn both_spellings_of_one_attribute_are_refused() {
        let base = DimensionFacts::overworld();
        for attributes in [
            serde_json::json!({
                "minecraft:gameplay/fast_lava": true,
                "gameplay/fast_lava": false,
            }),
            serde_json::json!({
                "minecraft:gameplay/bed_rule": {
                    "can_sleep": "always", "can_set_spawn": "always"},
                "gameplay/bed_rule": {
                    "can_sleep": "never", "can_set_spawn": "never"},
            }),
        ] {
            assert!(
                DimensionFacts::patched(
                    base,
                    "test:x",
                    &serde_json::json!({"attributes": attributes}),
                )
                .is_err(),
                "{attributes}"
            );
        }
        let bare_only = DimensionFacts::patched(
            base,
            "test:x",
            &serde_json::json!({"attributes": {"gameplay/fast_lava": true}}),
        )
        .unwrap();
        assert!(bare_only.fast_lava);
    }

    /// The empty namespace defaults to `minecraft` (`Identifier.parse`), so
    /// `:gameplay/fast_lava` is that attribute: it used to be silently
    /// ignored, and naming it beside another spelling was not the
    /// duplicate the codec refuses. The map as a whole is the codec's
    /// too: an unknown `minecraft:` attribute or a refused entry for a
    /// registered one this file does not store (`visual/fog_color`)
    /// refuses the type instead of dropping silently, while another
    /// namespace's entry -- a mod may have registered it -- is left.
    #[test]
    fn the_whole_attributes_map_is_validated() {
        let base = DimensionFacts::overworld();
        let patched = |attributes: serde_json::Value| {
            DimensionFacts::patched(
                base,
                "test:x",
                &serde_json::json!({"attributes": attributes}),
            )
        };
        assert!(patched(serde_json::json!({":gameplay/fast_lava": true}))
            .unwrap()
            .fast_lava);
        for attributes in [
            serde_json::json!({
                ":gameplay/fast_lava": true,
                "minecraft:gameplay/fast_lava": false,
            }),
            serde_json::json!({"minecraft:gameplay/fast_lavaa": true}),
            serde_json::json!({"gameplay/fast_lavaa": true}),
            serde_json::json!({":gameplay/fast_lavaa": true}),
            serde_json::json!({"minecraft:visual/fog_color": "yes"}),
            serde_json::json!({"minecraft:visual/fog_color": null}),
            serde_json::json!({"minecraft:gameplay/monsters_burn": "yes"}),
        ] {
            assert!(patched(attributes.clone()).is_err(), "{attributes}");
        }
        // a registered entry this file does not store, and a mod's own
        // namespace, both leave the stored facts applying
        let facts = patched(serde_json::json!({
            "minecraft:visual/fog_color": "#112233",
            "example:custom": {"anything": true},
            "minecraft:gameplay/fast_lava": true,
        }))
        .unwrap();
        assert!(facts.fast_lava);
        let json = serde_json::json!({
            "min_y": 0, "height": 64, "coordinate_scale": 1.0,
            "infiniburn": "#minecraft:infiniburn_overworld",
            "ambient_light": 0.0, "monster_spawn_light_level": 7,
            "monster_spawn_block_light_limit": 0,
            "attributes": {"minecraft:gameplay/fast_lavaa": true},
        });
        assert!(DimensionFacts::from_json("test:x", &json, &|_| Vec::new()).is_err());
    }

    /// `ambient_light` is `Codec.floatRange(0.0F, 1.0F)`: a value outside it
    /// used to parse (past `f32`'s range, as `inf`) on both the `patched`
    /// and `from_json` paths, where the codec refuses the type.
    #[test]
    fn ambient_light_outside_zero_to_one_is_refused() {
        let base = DimensionFacts::overworld();
        for light in [-1.0, -0.1, 1.1, 2.0, 1.0e40] {
            assert!(
                DimensionFacts::patched(
                    base,
                    "test:x",
                    &serde_json::json!({"ambient_light": light}),
                )
                .is_err(),
                "patched {light}"
            );
            let json = serde_json::json!({
                "min_y": 0, "height": 64, "coordinate_scale": 1.0,
                "infiniburn": "#minecraft:infiniburn_overworld",
                "ambient_light": light, "monster_spawn_light_level": 7,
                "monster_spawn_block_light_limit": 0,
            });
            assert!(
                DimensionFacts::from_json("test:x", &json, &|_| Vec::new()).is_err(),
                "from_json {light}"
            );
        }
        for light in [0.0, 0.25, 1.0] {
            let facts = DimensionFacts::patched(
                base,
                "test:x",
                &serde_json::json!({"ambient_light": light}),
            )
            .unwrap();
            assert_eq!(facts.ambient_light, light as f32);
        }
    }

    /// `monster_spawn_block_light_limit` is `Codec.intRange(0, 15)`: a value
    /// outside it used to parse on both the `patched` and `from_json` paths
    /// (a limit of 16 lets monsters spawn in full block light, -1 in none),
    /// where the codec refuses the type. The ends of the range still parse.
    #[test]
    fn monster_spawn_block_light_limit_outside_zero_to_fifteen_is_refused() {
        let base = DimensionFacts::overworld();
        for limit in [-1, 16, 100] {
            assert!(
                DimensionFacts::patched(
                    base,
                    "test:x",
                    &serde_json::json!({"monster_spawn_block_light_limit": limit}),
                )
                .is_err(),
                "patched {limit}"
            );
            let json = serde_json::json!({
                "min_y": 0, "height": 64, "coordinate_scale": 1.0,
                "infiniburn": "#minecraft:infiniburn_overworld",
                "ambient_light": 0.0, "monster_spawn_light_level": 7,
                "monster_spawn_block_light_limit": limit,
            });
            assert!(
                DimensionFacts::from_json("test:x", &json, &|_| Vec::new()).is_err(),
                "from_json {limit}"
            );
        }
        for limit in [0, 15] {
            let facts = DimensionFacts::patched(
                base,
                "test:x",
                &serde_json::json!({"monster_spawn_block_light_limit": limit}),
            )
            .unwrap();
            assert_eq!(facts.monster_spawn_block_light_limit, limit);
        }
    }

    /// Timelines, the default clock and infiniburn are identifier/tag
    /// codecs: a bare or empty-namespace spelling names the `minecraft:`
    /// id (`Identifier.parse`), as attribute ids already did here. Stored
    /// verbatim, `"timelines": ["day", "moon"]` never matched
    /// `has_timeline("minecraft:day")` or carried a moon, `"#in_nether"`
    /// left the base's timelines in place, and `"#infiniburn_nether"`
    /// missed the fire tick's tag lookup. Foreign namespaces stay.
    #[test]
    fn bare_identifiers_name_the_minecraft_ones() {
        let base = DimensionFacts::overworld();
        let facts = DimensionFacts::patched(
            base,
            "test:x",
            &serde_json::json!({
                "timelines": ["day", ":moon", "test:cycle"],
                "default_clock": "overworld",
                "infiniburn": "#infiniburn_nether",
            }),
        )
        .unwrap();
        assert_eq!(
            facts.timelines,
            ["minecraft:day", "minecraft:moon", "test:cycle"]
        );
        assert!(facts.has_timeline("minecraft:day") && facts.has_timeline("day"));
        assert_eq!(facts.moon_phase(24_000), 1);
        assert_eq!(facts.default_clock.as_deref(), Some("minecraft:overworld"));
        assert_eq!(facts.infiniburn, "#minecraft:infiniburn_nether");

        let nether = DimensionFacts::patched(
            base,
            "test:x",
            &serde_json::json!({"timelines": "#in_nether"}),
        )
        .unwrap();
        assert!(!nether.has_timeline("minecraft:day"));
        assert!(nether.has_timeline("minecraft:villager_schedule"));

        let json = serde_json::json!({
            "min_y": 0, "height": 64, "coordinate_scale": 1.0,
            "infiniburn": "#:infiniburn_end",
            "ambient_light": 0.0, "monster_spawn_light_level": 7,
            "monster_spawn_block_light_limit": 0,
            "timelines": "day", "default_clock": {"id": ":overworld"},
        });
        let parsed = DimensionFacts::from_json("test:x", &json, &|_| Vec::new()).unwrap();
        assert_eq!(parsed.timelines, ["minecraft:day"]);
        assert_eq!(parsed.default_clock.as_deref(), Some("minecraft:overworld"));
        assert_eq!(parsed.infiniburn, "#minecraft:infiniburn_end");

        // Infiniburn is always a tag: a spelling without `#` names the
        // same tag the vanilla types store. Stored untagged, it matched
        // no tag lookup and the dimension had no infiniburn blocks.
        for spelling in [
            "infiniburn_nether",
            ":infiniburn_nether",
            "minecraft:infiniburn_nether",
            "#infiniburn_nether",
            "#minecraft:infiniburn_nether",
        ] {
            let facts = DimensionFacts::patched(
                base,
                "test:x",
                &serde_json::json!({"infiniburn": spelling}),
            )
            .unwrap();
            assert_eq!(facts.infiniburn, "#minecraft:infiniburn_nether", "{spelling}");
        }
        let mut json = json;
        json["infiniburn"] = serde_json::json!("infiniburn_end");
        let parsed = DimensionFacts::from_json("test:x", &json, &|_| Vec::new()).unwrap();
        assert_eq!(parsed.infiniburn, "#minecraft:infiniburn_end");
        for spelling in ["", "#"] {
            assert!(
                DimensionFacts::patched(
                    base,
                    "test:x",
                    &serde_json::json!({"infiniburn": spelling}),
                )
                .is_err(),
                "{spelling:?}"
            );
        }
    }

    /// Timelines, the default clock, infiniburn and attribute keys are
    /// identifier codecs: text that is no identifier (`Day`, `a b`,
    /// `a:b:c`, `..:x`, an empty path) used to be stored verbatim (or,
    /// for a foreign-looking attribute key, dropped as a mod's), where
    /// no reader could ever match it and the codec refuses the type.
    /// Refused now on both paths; bare/empty-namespace and foreign
    /// spellings still parse, and a malformed `has_timeline` query
    /// matches nothing.
    #[test]
    fn malformed_identifiers_are_refused_not_stored_dead() {
        let base = DimensionFacts::overworld();
        for bad in [
            serde_json::json!({"timelines": ["Day"]}),
            serde_json::json!({"timelines": ["minecraft:day", "a b"]}),
            serde_json::json!({"timelines": "a:b:c"}),
            serde_json::json!({"timelines": "#..:in_nether"}),
            serde_json::json!({"timelines": [""]}),
            serde_json::json!({"default_clock": "Overworld"}),
            serde_json::json!({"default_clock": {"id": "minecraft:"}}),
            serde_json::json!({"infiniburn": "#minecraft:infiniburn nether"}),
            serde_json::json!({"infiniburn": "#"}),
            serde_json::json!({"attributes": {"Example:Custom": true}}),
            serde_json::json!({"attributes": {"example:a:b": true}}),
        ] {
            assert!(
                DimensionFacts::patched(base, "test:x", &bad).is_err(),
                "patched {bad}"
            );
        }
        let mut json = serde_json::json!({
            "min_y": 0, "height": 64, "coordinate_scale": 1.0,
            "infiniburn": "#minecraft:infiniburn_overworld",
            "ambient_light": 0.0, "monster_spawn_light_level": 7,
            "monster_spawn_block_light_limit": 0,
        });
        for (field, value) in [
            ("timelines", serde_json::json!(["Day"])),
            ("default_clock", serde_json::json!("a b")),
            ("infiniburn", serde_json::json!("#..:infiniburn_end")),
            (
                "attributes",
                serde_json::json!({"Example:Custom": true}),
            ),
        ] {
            let mut bad = json.clone();
            bad[field] = value;
            assert!(
                DimensionFacts::from_json("test:x", &bad, &|_| Vec::new()).is_err(),
                "from_json {field}"
            );
        }
        // the spellings that parsed before still parse
        json["timelines"] = serde_json::json!(["day", ":moon", "test:cycle"]);
        json["default_clock"] = serde_json::json!("overworld");
        let parsed = DimensionFacts::from_json("test:x", &json, &|_| Vec::new()).unwrap();
        assert!(parsed.has_timeline("day") && parsed.has_timeline(":moon"));
        assert!(!parsed.has_timeline("Day") && !parsed.has_timeline(""));
        assert_eq!(parsed.default_clock.as_deref(), Some("minecraft:overworld"));
    }

    #[test]
    fn levels_answer_their_own_type_until_the_table_is_replaced() {
        let key = LevelKey::parse("test:facts_pocket").unwrap();
        // The empty-table fast path in `of_level` keys off this flag, so
        // every writer must publish it with the table it leaves behind:
        // a stale `false` would hide a level's own type, a stale `true`
        // would only cost the lock the fast path exists to skip.
        assert!(!LEVELS_NONEMPTY.load(Ordering::Acquire));
        assert_eq!(DimensionFacts::of_level(key).id, "minecraft:overworld");
        let mut own = DimensionFacts::overworld().clone();
        own.id = "test:facts_pocket".into();
        own.coordinate_scale = 4.0;
        DimensionFacts::set_levels(vec![(key, own)]);
        assert!(LEVELS_NONEMPTY.load(Ordering::Acquire));
        assert_eq!(DimensionFacts::of_level(key).coordinate_scale, 4.0);
        // a built-in level without its own entry still answers its vanilla type
        assert_eq!(
            DimensionFacts::of_level(LevelKey::NETHER).coordinate_scale,
            8.0
        );
        DimensionFacts::set_levels(Vec::new());
        assert!(!LEVELS_NONEMPTY.load(Ordering::Acquire));
        assert_eq!(DimensionFacts::of_level(key).id, "minecraft:overworld");
        // `add_level`/`remove_level` publish the same flag.
        let mut added = DimensionFacts::overworld().clone();
        added.id = "test:facts_pocket".into();
        added.coordinate_scale = 2.0;
        DimensionFacts::add_level(key, Box::leak(Box::new(added)));
        assert!(LEVELS_NONEMPTY.load(Ordering::Acquire));
        assert_eq!(DimensionFacts::of_level(key).coordinate_scale, 2.0);
        DimensionFacts::remove_level(key);
        assert!(!LEVELS_NONEMPTY.load(Ordering::Acquire));
        assert_eq!(DimensionFacts::of_level(key).id, "minecraft:overworld");
    }

    /// A present-but-null `attributes`/`timelines`/`default_clock`
    /// used to be read as omitted (the `Value::Null` an absent field
    /// indexes to), while every other wrong-typed named field -- and
    /// a null attribute entry -- refuses the type. Refused now on
    /// both paths; an actually omitted field still defaults, and
    /// `patched`'s explicit `default_clock: null` clear is unchanged.
    #[test]
    fn a_null_field_is_refused_not_read_as_omitted() {
        let base = DimensionFacts::overworld();
        assert!(
            DimensionFacts::patched(
                base,
                "test:x",
                &serde_json::json!({"attributes": null}),
            )
            .is_err()
        );
        let cleared = DimensionFacts::patched(
            base,
            "test:x",
            &serde_json::json!({"default_clock": null}),
        )
        .unwrap();
        assert_eq!(cleared.default_clock, None);
        assert_eq!(cleared.timelines, base.timelines);

        let json = serde_json::json!({
            "min_y": 0, "height": 64, "coordinate_scale": 1.0,
            "infiniburn": "#minecraft:infiniburn_overworld",
            "ambient_light": 0.0, "monster_spawn_light_level": 7,
            "monster_spawn_block_light_limit": 0,
        });
        let omitted = DimensionFacts::from_json("test:x", &json, &|_| Vec::new()).unwrap();
        assert!(omitted.timelines.is_empty() && omitted.default_clock.is_none());
        for field in ["attributes", "timelines", "default_clock"] {
            let mut bad = json.clone();
            bad[field] = serde_json::Value::Null;
            assert!(
                DimensionFacts::from_json("test:x", &bad, &|_| Vec::new()).is_err(),
                "from_json {field}: null"
            );
        }
    }

    /// A timeline tag's expansion is stored canonicalised, like a
    /// timeline list's ids: bare and empty-namespace values from a tag
    /// file name the `minecraft:` timelines (and carry a moon), a
    /// foreign id stays, and a malformed value refuses the type
    /// instead of being stored where no reader can match it.
    #[test]
    fn timeline_tag_expansion_is_canonicalised() {
        let mut json = serde_json::json!({
            "min_y": 0, "height": 64, "coordinate_scale": 1.0,
            "infiniburn": "#minecraft:infiniburn_overworld",
            "ambient_light": 0.0, "monster_spawn_light_level": 7,
            "monster_spawn_block_light_limit": 0,
            "timelines": "#in_overworld",
        });
        let parsed = DimensionFacts::from_json("test:x", &json, &|tag| {
            assert_eq!(tag, "minecraft:in_overworld");
            vec!["day".to_owned(), ":moon".to_owned(), "test:cycle".to_owned()]
        })
        .unwrap();
        assert_eq!(
            parsed.timelines,
            ["minecraft:day", "minecraft:moon", "test:cycle"]
        );
        assert!(parsed.has_timeline("minecraft:day"));
        assert_eq!(parsed.moon_phase(24_000), 1);
        for bad in ["Day", "", "a:b:c"] {
            json["timelines"] = serde_json::json!("#minecraft:in_overworld");
            assert!(
                DimensionFacts::from_json("test:x", &json, &|_| vec![bad.to_owned()]).is_err(),
                "{bad}"
            );
        }
    }
}
