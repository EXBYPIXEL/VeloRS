//! Environment attributes (`net.minecraft.world.attribute`): the registry of attributes with
//! their types, defaults and ranges (`EnvironmentAttributes`, `AttributeTypes`,
//! `AttributeRange`), and one map entry, a value or a `{modifier, argument}` object, parsed as
//! `EnvironmentAttributeMap.Entry`'s codec does and applied as `AttributeModifier.apply`.
//! Colors are float vectors as in 26.3 (`Vector3fc`, `Vector4fc` with alpha last), and all math
//! is `f32` in Java's order of operations.
use serde_json::Value as Json;

/// `AttributeTypes`. The types without a ported codec are `Other`: their values are kept as
/// JSON with their registered defaults and established outer shapes checked, and can only be
/// overridden -- except `visual/ambient_particles` (`append`) and
/// `gameplay/natural_mob_spawns` (`overlay`); their inner codecs stay unported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Boolean,
    TriState,
    Float,
    AngleDegrees,
    RgbColor,
    ArgbColor,
    Other,
}

/// `net.minecraft.util.TriState`, whose codec is a bool or its serialized name
/// (`"true"`/`"false"`/`"default"`), the bool reading as `TRUE`/`FALSE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriState {
    True,
    False,
    Default,
}

impl TriState {
    /// `TriState.from(boolean)`.
    pub fn from_bool(value: bool) -> Self {
        if value { Self::True } else { Self::False }
    }

    /// `StringRepresentable.getSerializedName`.
    pub fn serialized_name(self) -> &'static str {
        match self {
            Self::True => "true",
            Self::False => "false",
            Self::Default => "default",
        }
    }

    /// The `toBoolean` answer as an `Option`: `TRUE`/`FALSE` answer themselves,
    /// `DEFAULT` leaves the caller's state as it is (`None`).
    pub fn as_bool(self) -> Option<bool> {
        match self {
            Self::True => Some(true),
            Self::False => Some(false),
            Self::Default => None,
        }
    }

    /// `TriState.CODEC`: a JSON bool, or the serialized name.
    fn parse(json: &Json) -> Result<Self, String> {
        if let Some(value) = json.as_bool() {
            return Ok(Self::from_bool(value));
        }
        match json.as_str() {
            Some("true") => Ok(Self::True),
            Some("false") => Ok(Self::False),
            Some("default") => Ok(Self::Default),
            _ => Err(format!("not a tri-state: {json}")),
        }
    }
}

/// An attribute's value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    TriState(TriState),
    Float(f32),
    Rgb([f32; 3]),
    Argb([f32; 4]),
    Other(Json),
}

enum Default {
    Bool(bool),
    TriState(TriState),
    Float(f32),
    Rgb(i32),
    Argb(i32),
    /// An `Other` type's serialized default name (`MoonPhase.FULL_MOON`, or an
    /// activity's identifier, `minecraft:idle`).
    Other(&'static str),
    /// An `Other` type's empty-object default (`AmbientSounds.EMPTY` and the
    /// background-music default, kept as their JSON).
    Object,
    /// An `Other` type's default kept as its JSON text (a list type's empty list, a
    /// `BedRule`'s fields): without it `default_value` is `None` and the attribute
    /// system drops the attribute's sampler, losing every layer that sets it.
    Json(&'static str),
}

/// `AttributeRange`: `ofFloat(min, max)` or `any()`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Range {
    Any,
    Float(f32, f32),
}

const UNIT: Range = Range::Float(0.0, 1.0);
const NON_NEGATIVE: Range = Range::Float(0.0, f32::INFINITY);

/// One registered attribute (`EnvironmentAttribute`).
pub struct Attribute {
    /// The id without its `minecraft:` namespace.
    pub id: &'static str,
    pub kind: Kind,
    pub range: Range,
    default: Default,
    /// The parsed `Default::Json` text, filled on first use: parsing the
    /// same registered text on every `default_value` call (the bed-rule
    /// objects especially) repeated the lexer's work only to build the
    /// identical value; callers still get their own clone of it.
    json_default: std::sync::OnceLock<Value>,
}

const fn a(id: &'static str, kind: Kind, default: Default, range: Range) -> Attribute {
    Attribute {
        id,
        kind,
        range,
        default,
        json_default: std::sync::OnceLock::new(),
    }
}

/// `EnvironmentAttributes`, in registration order.
pub static ATTRIBUTES: [Attribute; 51] = {
    use Default as D;
    use Kind::*;
    [
        a("visual/fog_color", RgbColor, D::Rgb(0), Range::Any),
        a(
            "visual/fog_start_distance",
            Float,
            D::Float(0.0),
            Range::Any,
        ),
        a(
            "visual/fog_end_distance",
            Float,
            D::Float(1024.0),
            NON_NEGATIVE,
        ),
        a(
            "visual/sky_fog_end_distance",
            Float,
            D::Float(512.0),
            NON_NEGATIVE,
        ),
        a(
            "visual/cloud_fog_end_distance",
            Float,
            D::Float(2048.0),
            NON_NEGATIVE,
        ),
        a(
            "visual/water_fog_color",
            RgbColor,
            D::Rgb(-16_448_205),
            Range::Any,
        ),
        a(
            "visual/water_fog_start_distance",
            Float,
            D::Float(-8.0),
            Range::Any,
        ),
        a(
            "visual/water_fog_end_distance",
            Float,
            D::Float(96.0),
            NON_NEGATIVE,
        ),
        a("visual/sky_color", RgbColor, D::Rgb(0), Range::Any),
        a(
            "visual/sunrise_sunset_color",
            ArgbColor,
            D::Argb(0),
            Range::Any,
        ),
        a("visual/cloud_color", ArgbColor, D::Argb(0), Range::Any),
        a("visual/cloud_height", Float, D::Float(192.33), Range::Any),
        a("visual/sun_angle", AngleDegrees, D::Float(0.0), Range::Any),
        a("visual/moon_angle", AngleDegrees, D::Float(0.0), Range::Any),
        a("visual/star_angle", AngleDegrees, D::Float(0.0), Range::Any),
        a(
            "visual/moon_phase",
            Other,
            D::Other("full_moon"),
            Range::Any,
        ),
        a("visual/star_brightness", Float, D::Float(0.0), UNIT),
        a(
            "visual/block_light_tint",
            RgbColor,
            D::Rgb(-10_100),
            Range::Any,
        ),
        a("visual/sky_light_color", RgbColor, D::Rgb(-1), Range::Any),
        a("visual/sky_light_factor", Float, D::Float(1.0), UNIT),
        a(
            "visual/night_vision_color",
            RgbColor,
            D::Rgb(-6_710_887),
            Range::Any,
        ),
        a(
            "visual/ambient_light_color",
            RgbColor,
            D::Rgb(-16_777_216),
            Range::Any,
        ),
        a(
            "visual/default_dripstone_particle",
            Other,
            // The default particle, `minecraft:dripping_dripstone_water`.
            D::Json(r#"{"type":"minecraft:dripping_dripstone_water"}"#),
            Range::Any,
        ),
        a("visual/ambient_particles", Other, D::Json("[]"), Range::Any),
        a("audio/background_music", Other, D::Object, Range::Any),
        a("audio/music_volume", Float, D::Float(1.0), UNIT),
        a("audio/ambient_sounds", Other, D::Object, Range::Any),
        a(
            "audio/firefly_bush_sounds",
            Boolean,
            D::Bool(false),
            Range::Any,
        ),
        a(
            "gameplay/sky_light_level",
            Float,
            D::Float(15.0),
            Range::Float(0.0, 15.0),
        ),
        a(
            "gameplay/can_start_raid",
            Boolean,
            D::Bool(true),
            Range::Any,
        ),
        a(
            "gameplay/water_evaporates",
            Boolean,
            D::Bool(false),
            Range::Any,
        ),
        a(
            "gameplay/bed_rule",
            Other,
            // `BedRule.CAN_SLEEP_WHEN_DARK`, the shape `DimensionFacts` reads.
            D::Json(
                r#"{"can_sleep":"when_dark","can_set_spawn":"always","destroy_on_use":false,"destroy_on_leave":false}"#,
            ),
            Range::Any,
        ),
        a(
            "gameplay/straw_bed_rule",
            Other,
            // `BedRule.DESTROY_ON_LEAVE`.
            D::Json(
                r#"{"can_sleep":"when_dark","can_set_spawn":"never","destroy_on_use":false,"destroy_on_leave":true}"#,
            ),
            Range::Any,
        ),
        a(
            "gameplay/respawn_anchor_works",
            Boolean,
            D::Bool(false),
            Range::Any,
        ),
        a(
            "gameplay/nether_portal_spawns_piglin",
            Boolean,
            D::Bool(false),
            Range::Any,
        ),
        a("gameplay/fast_lava", Boolean, D::Bool(false), Range::Any),
        a(
            "gameplay/increased_fire_burnout",
            Boolean,
            D::Bool(false),
            Range::Any,
        ),
        a(
            "gameplay/eyeblossom_open",
            TriState,
            D::TriState(crate::environment_attributes::TriState::Default),
            Range::Any,
        ),
        a(
            "gameplay/turtle_egg_hatch_chance",
            Float,
            D::Float(0.002),
            UNIT,
        ),
        a(
            "gameplay/piglins_zombify",
            Boolean,
            D::Bool(true),
            Range::Any,
        ),
        a(
            "gameplay/snow_golem_melts",
            Boolean,
            D::Bool(false),
            Range::Any,
        ),
        a(
            "gameplay/creaking_active",
            Boolean,
            D::Bool(false),
            Range::Any,
        ),
        a(
            "gameplay/surface_slime_spawn_chance",
            Float,
            D::Float(0.0),
            UNIT,
        ),
        a(
            "gameplay/cat_waking_up_gift_chance",
            Float,
            D::Float(0.0),
            UNIT,
        ),
        a(
            "gameplay/bees_stay_in_hive",
            Boolean,
            D::Bool(false),
            Range::Any,
        ),
        a(
            "gameplay/monsters_burn",
            Boolean,
            D::Bool(false),
            Range::Any,
        ),
        a(
            "gameplay/can_pillager_patrol_spawn",
            Boolean,
            D::Bool(true),
            Range::Any,
        ),
        a(
            "gameplay/natural_mob_spawns",
            Other,
            // `MobSpawnSettings.EMPTY`.
            D::Object,
            Range::Any,
        ),
        a(
            "gameplay/creature_world_gen_spawn_probability",
            Float,
            D::Float(0.1),
            Range::Float(0.0, 0.999_999_9),
        ),
        a(
            "gameplay/villager_activity",
            Other,
            D::Other("minecraft:idle"),
            Range::Any,
        ),
        a(
            "gameplay/baby_villager_activity",
            Other,
            D::Other("minecraft:idle"),
            Range::Any,
        ),
    ]
};

/// The attribute an id names, with or without its `minecraft:` namespace (`Identifier.parse`,
/// which also defaults an empty namespace -- `:visual/fog_color` -- to `minecraft`).
pub fn attribute(id: &str) -> Option<&'static Attribute> {
    let path = match id.split_once(':') {
        Some(("" | "minecraft", path)) => path,
        Some(_) => return None,
        None => id,
    };
    ATTRIBUTES.iter().find(|a| a.id == path)
}

/// `ARGB.from8BitChannel` of each byte: `vector3fFromRGB24` / `vector4fFromARGB32`.
fn channels(color: i32) -> [f32; 4] {
    let c = color as u32;
    let byte = |shift: u32| (c >> shift & 255) as f32 / 255.0;
    [byte(16), byte(8), byte(0), byte(24)]
}

/// The attributes clients are not sent (the ones registered without `syncable()`).
const NOT_SYNCED: [&str; 18] = [
    "gameplay/can_start_raid",
    "gameplay/bed_rule",
    "gameplay/straw_bed_rule",
    "gameplay/respawn_anchor_works",
    "gameplay/nether_portal_spawns_piglin",
    "gameplay/increased_fire_burnout",
    "gameplay/eyeblossom_open",
    "gameplay/turtle_egg_hatch_chance",
    "gameplay/snow_golem_melts",
    "gameplay/surface_slime_spawn_chance",
    "gameplay/cat_waking_up_gift_chance",
    "gameplay/bees_stay_in_hive",
    "gameplay/monsters_burn",
    "gameplay/can_pillager_patrol_spawn",
    "gameplay/natural_mob_spawns",
    "gameplay/creature_world_gen_spawn_probability",
    "gameplay/villager_activity",
    "gameplay/baby_villager_activity",
];

impl Attribute {
    /// `EnvironmentAttribute.isSyncable`: whether clients are sent it
    /// (`EnvironmentAttributeMap.NETWORK_CODEC`).
    pub fn synced(&self) -> bool {
        !NOT_SYNCED.contains(&self.id)
    }
    /// `EnvironmentAttribute.defaultValue`: every registered attribute has one, so a
    /// layer setting it is never dropped for want of a default. (The `Option` stays
    /// for the callers that already handle it.)
    pub fn default_value(&self) -> Option<Value> {
        Some(match self.default {
            Default::Bool(b) => Value::Bool(b),
            Default::TriState(t) => Value::TriState(t),
            Default::Float(f) => Value::Float(f),
            Default::Rgb(c) => {
                let [r, g, b, _] = channels(c);
                Value::Rgb([r, g, b])
            }
            Default::Argb(c) => Value::Argb(channels(c)),
            Default::Other(name) => Value::Other(Json::String(name.to_owned())),
            Default::Object => Value::Other(Json::Object(serde_json::Map::new())),
            Default::Json(text) => self
                .json_default
                .get_or_init(|| {
                    Value::Other(serde_json::from_str(text).expect("registered default is JSON"))
                })
                .clone(),
        })
    }

    /// `AttributeRange.sanitize`: a float outside the range goes through `Mth.clamp`
    /// (`v < min ? min : Math.min(v, max)`, so NaN stays NaN).
    pub fn sanitize(&self, value: Value) -> Value {
        match (self.range, value) {
            (Range::Float(min, max), Value::Float(v)) if !(v >= min && v <= max) => {
                Value::Float(if v < min { min } else { java_min(v, max) })
            }
            (_, value) => value,
        }
    }

    /// `EnvironmentAttribute.valueCodec`: the type's codec, then `AttributeRange.validate`.
    fn value(&self, json: &Json) -> Result<Value, String> {
        let value = match self.kind {
            Kind::Boolean => Value::Bool(boolean(json)?),
            Kind::TriState => Value::TriState(TriState::parse(json)?),
            Kind::Float | Kind::AngleDegrees => Value::Float(float(json)?),
            Kind::RgbColor => Value::Rgb(rgb(json)?),
            Kind::ArgbColor => Value::Argb(argb(json)?),
            // These types' modifiers (`append`, `overlay`) aren't ported yet.
            Kind::Other if json.get("modifier").is_some() => {
                return Err("a modifier entry, not a plain value".into());
            }
            Kind::Other => {
                // The types whose shape this file already establishes --
                // a list default with `append`, an object default (and
                // `overlay` for mob spawns), `MoonPhase`'s serialized
                // names -- refuse a plain value of the wrong shape:
                // storing e.g. `42` for `visual/ambient_particles`
                // would hand readers a non-list and let a later
                // `append` silently drop it, and `42`/`"banana"` for
                // `visual/moon_phase` would replace its `full_moon`
                // default with a phase no reader can name.
                // The remaining `Other` codecs stay unported, any JSON.
                let shape_ok = match self.id {
                    "visual/moon_phase" => matches!(
                        json.as_str(),
                        Some(
                            "full_moon"
                                | "waning_gibbous"
                                | "third_quarter"
                                | "waning_crescent"
                                | "new_moon"
                                | "waxing_crescent"
                                | "first_quarter"
                                | "waxing_gibbous"
                        )
                    ),
                    "visual/ambient_particles" => json.is_array(),
                    // An activity is an identifier string; names outside
                    // the villager set are allowed (the villager then
                    // does nothing), so only the shape is checked.
                    "gameplay/villager_activity" | "gameplay/baby_villager_activity" => {
                        json.is_string()
                    }
                    "audio/ambient_sounds"
                    | "audio/background_music"
                    | "visual/default_dripstone_particle"
                    | "gameplay/bed_rule"
                    | "gameplay/straw_bed_rule"
                    | "gameplay/natural_mob_spawns" => json.is_object(),
                    _ => true,
                };
                if !shape_ok {
                    return Err(format!("not a value for {}: {json}", self.id));
                }
                Value::Other(json.clone())
            }
        };
        if let (Range::Float(min, max), Value::Float(v)) = (self.range, &value)
            && !(*v >= min && *v <= max)
        {
            return Err(format!("{v} is not in range [{min}; {max}]"));
        }
        Ok(value)
    }
}

/// `Codec.BOOL` through `JsonOps.getBooleanValue`: only a JSON boolean.
fn boolean(json: &Json) -> Result<bool, String> {
    json.as_bool()
        .ok_or_else(|| format!("not a boolean: {json}"))
}

/// `Codec.FLOAT` through `JsonOps.getNumberValue`: any JSON number, as a float. (Gson rounds the
/// decimal text to a float once; this rounds through a double, which differs only for decimals
/// a hair from a float midpoint.)
fn float(json: &Json) -> Result<f32, String> {
    let value = json
        .as_f64()
        .map(|f| f as f32)
        .ok_or_else(|| format!("not a number: {json}"))?;
    // A server's or a pack's `1e300` would be an infinite attribute for `Range::Any` ones.
    if !value.is_finite() {
        return Err(format!("{json} is not a finite float"));
    }
    Ok(value)
}

/// `Codec.INT` of a JSON number (`Number.intValue`: truncated). Gson's
/// `LazilyParsedNumber.intValue` casts an integer literal's long by
/// wrapping, but a decimal/exponent literal goes through
/// `(int) Double.parseDouble`, which saturates -- so `3000000000` wraps
/// while `3000000000.0` and `1e300` give `Integer.MAX_VALUE`. Rust's
/// float-to-int `as` saturates the same way; routing through `i64`
/// wrapped the double path instead. An integer literal past
/// `i64::MAX` is kept by serde_json as `u64`; Gson falls through
/// `Long.parseLong` to `BigDecimal.intValue`, which likewise keeps
/// only the low 32 bits, so it wraps too rather than saturating
/// through the double path.
fn int(json: &Json) -> Option<i32> {
    let n = json.as_number()?;
    n.as_i64()
        .map(|i| i as i32)
        .or_else(|| n.as_u64().map(|i| i as i32))
        .or_else(|| n.as_f64().map(|f| f as i32))
}

/// `ExtraCodecs.hexColor`: `#`, exactly `digits` UTF-16 units
/// (Java `String.length`, not bytes), then
/// `Integer.parseUnsignedInt(rest, 16)` -- single owner in
/// `horizon_core::text`, so the `+`-signed and fullwidth
/// spellings Java accepts parse instead of refusing the entry.
fn hex(json: &Json, digits: usize) -> Option<i32> {
    let hex = json.as_str()?.strip_prefix('#')?;
    if hex.encode_utf16().count() != digits {
        return None;
    }
    horizon_core::text::parse_java_unsigned_integer_radix(hex, 16).map(|v| v as i32)
}

/// `Codec.FLOAT.listOf()` of exactly `N` numbers (`VECTOR3F`, `VECTOR4F`).
fn vector<const N: usize>(json: &Json) -> Option<[f32; N]> {
    let list = json.as_array().filter(|l| l.len() == N)?;
    let mut out = [0.0; N];
    for (slot, item) in out.iter_mut().zip(list) {
        *slot = float(item).ok()?;
    }
    Some(out)
}

/// `ExtraCodecs.STRING_RGB_VEC3_COLOR`: `#rrggbb`, else `[r, g, b]`, else an int.
fn rgb(json: &Json) -> Result<[f32; 3], String> {
    let from_int = |c: i32| {
        let [r, g, b, _] = channels(c);
        [r, g, b]
    };
    hex(json, 6)
        .map(from_int)
        .or_else(|| vector(json))
        .or_else(|| int(json).map(from_int))
        .ok_or_else(|| format!("not an RGB color: {json}"))
}

/// `ExtraCodecs.STRING_ARGB_VEC4_COLOR`: `#aarrggbb`, else `[r, g, b, a]`, else an int.
fn argb(json: &Json) -> Result<[f32; 4], String> {
    hex(json, 8)
        .map(channels)
        .or_else(|| vector(json))
        .or_else(|| int(json).map(channels))
        .ok_or_else(|| format!("not an ARGB color: {json}"))
}

/// `AttributeModifier.OperationId`, with the argument each operation reads.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// `override`: the argument replaces the value.
    Override(Value),
    /// `FloatModifier.ALPHA_BLEND`: `Mth.lerp(alpha, subject, value)`.
    AlphaBlendFloat {
        value: f32,
        alpha: f32,
    },
    Add(Value),
    Subtract(Value),
    Multiply(Value),
    Minimum(f32),
    Maximum(f32),
    /// `ColorModifier.ALPHA_BLEND_RGB` / `_ARGB`, by an ARGB color.
    AlphaBlendColor([f32; 4]),
    /// `ColorModifier.BLEND_TO_GRAY_RGB` / `_ARGB`.
    BlendToGray {
        brightness: f32,
        factor: f32,
    },
    Boolean(BoolOp, bool),
    /// `ListModifier.append` (`visual/ambient_particles`): the argument list's
    /// entries after the subject list's.
    Append(Json),
    /// `MobSpawnSettingsModifier.overlay` (`gameplay/natural_mob_spawns`): the
    /// argument's fields over the subject's, nested maps (`spawners`,
    /// `spawn_costs`) merged field by field as the record overlay does.
    Overlay(Json),
    /// An entry computed when it applies, from the value so far (not vanilla: a resource pack's
    /// expression). `None` leaves the value as it was.
    Dynamic(Dynamic),
}

/// The function behind [`Entry::Dynamic`]; two are equal when they are the same function.
#[derive(Clone)]
pub struct Dynamic(pub std::sync::Arc<dyn Fn(&Value) -> Option<Entry> + Send + Sync>);

impl std::fmt::Debug for Dynamic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Dynamic")
    }
}

impl PartialEq for Dynamic {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

/// `BooleanModifier`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoolOp {
    And,
    Nand,
    Or,
    Nor,
    Xor,
    Xnor,
}

/// `Codec.floatRange(0, 1)`.
fn unit(json: &Json, name: &str) -> Result<f32, String> {
    let v = float(json)?;
    if (0.0..=1.0).contains(&v) {
        Ok(v)
    } else {
        Err(format!("{name} {v} is outside [0, 1]"))
    }
}

impl Entry {
    /// `EnvironmentAttributeMap.Entry.createCodec`: the attribute's value (an override), else
    /// `{"modifier": op, "argument": ...}` with an operation the attribute's type allows.
    pub fn parse(attribute: &Attribute, json: &Json) -> Result<Self, String> {
        let value_error = match attribute.value(json) {
            Ok(value) => return Ok(Self::Override(value)),
            Err(e) => e,
        };
        let Some(object) = json.as_object() else {
            return Err(value_error);
        };
        let op = object
            .get("modifier")
            .and_then(Json::as_str)
            .ok_or_else(|| format!("{value_error}; and no modifier"))?;
        let argument = object.get("argument").ok_or("no argument")?;
        Self::with_modifier(attribute, op, argument)
    }

    /// `EnvironmentAttributeMap.Entry.createFullCodec`: the entry `op` makes of `argument` on
    /// this attribute, with the modifier's argument codec (also a timeline keyframe's value,
    /// under its track's modifier).
    pub fn with_modifier(attribute: &Attribute, op: &str, argument: &Json) -> Result<Self, String> {
        let kind = attribute.kind;
        let color = matches!(kind, Kind::RgbColor | Kind::ArgbColor);
        let simple = |argument: &Json| -> Result<Value, String> {
            Ok(match kind {
                Kind::Float | Kind::AngleDegrees => Value::Float(float(argument)?),
                // `RgbModifier`s read an RGB argument, also on ARGB attributes; `MULTIPLY_ARGB`
                // reads ARGB (handled below).
                Kind::RgbColor | Kind::ArgbColor => Value::Rgb(rgb(argument)?),
                _ => return Err(format!("{op} is not allowed on this attribute")),
            })
        };
        let bool_op = |op: BoolOp| -> Result<Self, String> {
            match kind {
                Kind::Boolean => Ok(Self::Boolean(op, boolean(argument)?)),
                _ => Err("boolean modifiers need a boolean attribute".into()),
            }
        };
        Ok(match op {
            "override" => Self::Override(attribute.value(argument)?),
            "add" => Self::Add(simple(argument)?),
            "subtract" => Self::Subtract(simple(argument)?),
            "multiply" if kind == Kind::ArgbColor => Self::Multiply(Value::Argb(argb(argument)?)),
            "multiply" => Self::Multiply(simple(argument)?),
            "minimum" | "maximum" if matches!(kind, Kind::Float | Kind::AngleDegrees) => {
                let v = float(argument)?;
                if op == "minimum" {
                    Self::Minimum(v)
                } else {
                    Self::Maximum(v)
                }
            }
            "alpha_blend" if color => Self::AlphaBlendColor(argb(argument)?),
            "alpha_blend" if matches!(kind, Kind::Float | Kind::AngleDegrees) => match argument {
                // `FloatWithAlpha.CODEC`: a float, or `{value, alpha = 1}`.
                Json::Object(o) => Self::AlphaBlendFloat {
                    value: float(o.get("value").ok_or("no value")?)?,
                    alpha: o.get("alpha").map_or(Ok(1.0), |a| unit(a, "alpha"))?,
                },
                _ => Self::AlphaBlendFloat {
                    value: float(argument)?,
                    alpha: 1.0,
                },
            },
            "blend_to_gray" if color => Self::BlendToGray {
                brightness: unit(
                    argument.get("brightness").ok_or("no brightness")?,
                    "brightness",
                )?,
                factor: unit(argument.get("factor").ok_or("no factor")?, "factor")?,
            },
            "and" => bool_op(BoolOp::And)?,
            "nand" => bool_op(BoolOp::Nand)?,
            "or" => bool_op(BoolOp::Or)?,
            "nor" => bool_op(BoolOp::Nor)?,
            "xor" => bool_op(BoolOp::Xor)?,
            "xnor" => bool_op(BoolOp::Xnor)?,
            // `append` belongs to the list type (`visual/ambient_particles`)
            // and `overlay` to `MobSpawnSettings`
            // (`gameplay/natural_mob_spawns`); the other `Other` types
            // (bed rules, moon phase, music, activities) are override-only,
            // so accepting these there would silently rewrite their values
            // into lists / merged objects the live readers then misread.
            "append" if attribute.id == "visual/ambient_particles" => {
                if !argument.is_array() {
                    return Err("append needs a list argument".into());
                }
                Self::Append(argument.clone())
            }
            "overlay" if attribute.id == "gameplay/natural_mob_spawns" => {
                if !argument.is_object() {
                    return Err("overlay needs an object argument".into());
                }
                Self::Overlay(argument.clone())
            }
            _ => return Err(format!("modifier {op} is not allowed on this attribute")),
        })
    }

    /// `AttributeTrack.bakeSampler`'s argument lerp: two keyframes of one track (same
    /// modifier) blended at `alpha`. Overrides use the type's keyframe lerp; float arguments
    /// `Mth.lerp`; color arguments `ARGB.srgbLerp`; `FloatWithAlpha` and
    /// `ColorModifier.BlendToGray.lerp` each field; boolean arguments step at 1
    /// (as `AttributeType.ofNotInterpolated` keyframes do); an `append` argument
    /// cross-fades its particle probabilities, as the ambient-particles type does.
    pub fn keyframe_lerp(attribute: &Attribute, alpha: f32, from: &Self, to: &Self) -> Self {
        let float = |a: f32, b: f32| a + alpha * (b - a);
        let value = |a: &Value, b: &Value| match (a, b) {
            (Value::Float(a), Value::Float(b)) => Value::Float(float(*a, *b)),
            (Value::Rgb(a), Value::Rgb(b)) => {
                Value::Rgb(std::array::from_fn(|i| (b[i] - a[i]) * alpha + a[i]))
            }
            (Value::Argb(a), Value::Argb(b)) => {
                Value::Argb(std::array::from_fn(|i| (b[i] - a[i]) * alpha + a[i]))
            }
            _ => {
                if alpha >= 1.0 {
                    b.clone()
                } else {
                    a.clone()
                }
            }
        };
        match (from, to) {
            (Self::Override(a), Self::Override(b)) => {
                Self::Override(attribute.lerp(Lerp::Keyframe, alpha, a, b))
            }
            (
                Self::AlphaBlendFloat {
                    value: v1,
                    alpha: a1,
                },
                Self::AlphaBlendFloat {
                    value: v2,
                    alpha: a2,
                },
            ) => Self::AlphaBlendFloat {
                value: float(*v1, *v2),
                alpha: float(*a1, *a2),
            },
            (Self::Add(a), Self::Add(b)) => Self::Add(value(a, b)),
            (Self::Subtract(a), Self::Subtract(b)) => Self::Subtract(value(a, b)),
            (Self::Multiply(a), Self::Multiply(b)) => Self::Multiply(value(a, b)),
            (Self::Minimum(a), Self::Minimum(b)) => Self::Minimum(float(*a, *b)),
            (Self::Maximum(a), Self::Maximum(b)) => Self::Maximum(float(*a, *b)),
            (Self::AlphaBlendColor(a), Self::AlphaBlendColor(b)) => {
                Self::AlphaBlendColor(std::array::from_fn(|i| (b[i] - a[i]) * alpha + a[i]))
            }
            (
                Self::BlendToGray {
                    brightness: b1,
                    factor: f1,
                },
                Self::BlendToGray {
                    brightness: b2,
                    factor: f2,
                },
            ) => Self::BlendToGray {
                brightness: float(*b1, *b2),
                factor: float(*f1, *f2),
            },
            (Self::Append(a), Self::Append(b)) => Self::Append(
                crossfade_particles(alpha, a, b).unwrap_or_else(|| {
                    if alpha >= 1.0 { b.clone() } else { a.clone() }
                }),
            ),
            _ => {
                if alpha >= 1.0 {
                    to.clone()
                } else {
                    from.clone()
                }
            }
        }
    }

    /// `AttributeModifier.apply(subject, argument)`.
    pub fn apply(&self, subject: &Value) -> Value {
        use Value::{Argb, Float, Rgb};
        let rgb_lerp = |s: [f32; 3], t: [f32; 3], f: f32| -> [f32; 3] {
            std::array::from_fn(|i| (t[i] - s[i]) * f + s[i])
        };
        match (self, subject) {
            (Self::Override(v), _) => v.clone(),
            (Self::Dynamic(f), subject) => match (f.0)(subject) {
                Some(entry) => entry.apply(subject),
                None => subject.clone(),
            },
            (Self::AlphaBlendFloat { value, alpha }, Float(s)) => Float(s + alpha * (value - s)),
            (Self::Add(Float(b)), Float(a)) => Float(a + b),
            (Self::Subtract(Float(b)), Float(a)) => Float(a - b),
            (Self::Multiply(Float(b)), Float(a)) => Float(a * b),
            (Self::Minimum(b), Float(a)) => Float(java_min(*a, *b)),
            (Self::Maximum(b), Float(a)) => Float(java_max(*a, *b)),
            // `ARGB.addRgb` / `subtractRgb`: clamped channels; alpha kept.
            (Self::Add(Rgb(b)), Rgb(a)) => Rgb(std::array::from_fn(|i| java_min(a[i] + b[i], 1.0))),
            (Self::Add(Rgb(b)), Argb(a)) => Argb(std::array::from_fn(|i| {
                if i == 3 {
                    a[3]
                } else {
                    java_min(a[i] + b[i], 1.0)
                }
            })),
            (Self::Subtract(Rgb(b)), Rgb(a)) => {
                Rgb(std::array::from_fn(|i| java_max(a[i] - b[i], 0.0)))
            }
            (Self::Subtract(Rgb(b)), Argb(a)) => Argb(std::array::from_fn(|i| {
                if i == 3 {
                    a[3]
                } else {
                    java_max(a[i] - b[i], 0.0)
                }
            })),
            // `ARGB.multiply`: component-wise; an RGB argument keeps the alpha.
            (Self::Multiply(Rgb(b)), Rgb(a)) => Rgb(std::array::from_fn(|i| a[i] * b[i])),
            (Self::Multiply(Rgb(b)), Argb(a)) => Argb(std::array::from_fn(|i| {
                if i == 3 { a[3] } else { a[i] * b[i] }
            })),
            (Self::Multiply(Argb(b)), Argb(a)) => Argb(std::array::from_fn(|i| a[i] * b[i])),
            // `ARGB.alphaBlend(Vector3fc, Vector4fc)`: lerp toward the source by its alpha.
            (Self::AlphaBlendColor(src), Rgb(dst)) => {
                if src[3] == 0.0 {
                    Rgb(*dst)
                } else {
                    Rgb(rgb_lerp(*dst, [src[0], src[1], src[2]], src[3]))
                }
            }
            // `ARGB.alphaBlend(Vector4fc, Vector4fc)`.
            (Self::AlphaBlendColor(src), Argb(dst)) => {
                let (sa, da) = (src[3], dst[3]);
                if sa == 1.0 {
                    Argb(*src)
                } else if sa == 0.0 {
                    Argb(*dst)
                } else {
                    let out = sa + da * (1.0 - sa);
                    let channel = |i: usize| (src[i] * sa + dst[i] * (out - sa)) / out;
                    Argb([channel(0), channel(1), channel(2), out])
                }
            }
            // `scaleRGB(greyscale(subject), brightness)`, then `srgbLerp(factor, subject, grey)`.
            (Self::BlendToGray { brightness, factor }, Rgb(s)) => {
                Rgb(blend_to_gray(*s, *brightness, *factor))
            }
            (Self::BlendToGray { brightness, factor }, Argb(s)) => {
                let [r, g, b] = blend_to_gray([s[0], s[1], s[2]], *brightness, *factor);
                // The grey keeps the subject's alpha, then lerps with it: equal unless infinite.
                let grey_alpha = s[3];
                Argb([r, g, b, (grey_alpha - s[3]) * factor + s[3]])
            }
            (Self::Boolean(op, arg), Value::Bool(s)) => Value::Bool(match op {
                BoolOp::And => *arg && *s,
                BoolOp::Nand => !*arg || !*s,
                BoolOp::Or => *arg || *s,
                BoolOp::Nor => !*arg && !*s,
                BoolOp::Xor => arg ^ s,
                BoolOp::Xnor => arg == s,
            }),
            (Self::Append(argument), Value::Other(subject)) => {
                let mut list = subject.as_array().cloned().unwrap_or_default();
                if let Some(items) = argument.as_array() {
                    list.extend(items.iter().cloned());
                }
                Value::Other(Json::Array(list))
            }
            (Self::Overlay(argument), Value::Other(subject)) => {
                Value::Other(overlay_json(subject, argument))
            }
            // A parsed entry always matches its attribute's type.
            (_, subject) => subject.clone(),
        }
    }
}

/// The ambient-particles type's lerp (`LerpFunction.ofListCrossFade` with
/// `AmbientParticle`'s probability scaler): the `from` entries scaled by
/// `1 - alpha`, then the `to` entries scaled by `alpha`. Vanilla does not
/// merge entries for the same particle -- both scaled entries stay in the
/// list, and `AmbientParticle.canSpawn` draws once per entry, so merging
/// them into one summed probability would change the spawn draw count.
/// `None` when either list is not `{particle, probability}` entries, so the
/// caller keeps the step lerp for a malformed value instead of inventing
/// probabilities for it.
fn crossfade_particles(alpha: f32, from: &Json, to: &Json) -> Option<Json> {
    if alpha == 0.0 {
        return Some(from.clone());
    }
    if alpha == 1.0 {
        return Some(to.clone());
    }
    let (from, to) = (from.as_array()?, to.as_array()?);
    // The output holds every entry of both lists, so size it once
    // instead of growing it entry by entry.
    let mut out = Vec::with_capacity(from.len() + to.len());
    for (list, scale) in [(from, 1.0 - alpha), (to, alpha)] {
        for entry in list {
            let entry = entry.as_object()?;
            entry.get("particle")?;
            let probability = entry.get("probability")?.as_f64()? as f32;
            if !probability.is_finite() {
                return None;
            }
            let scaled = serde_json::Number::from_f64(f64::from(probability * scale))?;
            let mut entry = entry.clone();
            // The probability key is present (checked above), so replace
            // it in place instead of allocating a fresh key for `insert`.
            *entry.get_mut("probability").expect("probability checked") = Json::Number(scaled);
            out.push(Json::Object(entry));
        }
    }
    Some(Json::Array(out))
}

/// `MobSpawnSettings.overlay` at the JSON level the value is kept in: objects
/// merge field by field (the argument wins), anything else is replaced.
/// Each surviving leaf is cloned once: cloning the whole subject first and
/// then overwriting the shared fields (the nested `spawners`/`spawn_costs`
/// maps are the large ones) deep-cloned every shared subtree only to drop
/// the first copy. Key order is unchanged -- the subject's fields in their
/// order, replaced in place, then the argument-only fields in theirs.
fn overlay_json(subject: &Json, argument: &Json) -> Json {
    match (subject, argument) {
        (Json::Object(base), Json::Object(over)) => {
            if over.is_empty() {
                return subject.clone();
            }
            if base.is_empty() {
                return argument.clone();
            }
            let mut merged = serde_json::Map::new();
            for (key, value) in base {
                let value = match over.get(key) {
                    Some(over_value) => overlay_json(value, over_value),
                    None => value.clone(),
                };
                merged.insert(key.clone(), value);
            }
            for (key, value) in over {
                if !base.contains_key(key) {
                    merged.insert(key.clone(), value.clone());
                }
            }
            Json::Object(merged)
        }
        _ => argument.clone(),
    }
}

fn blend_to_gray(s: [f32; 3], brightness: f32, factor: f32) -> [f32; 3] {
    let grey = s[0] * 0.3 + s[1] * 0.59 + s[2] * 0.11;
    // Java's `Math.clamp(v, 0, 1)`: `Math.min(1, Math.max(v, 0))`, so -0.0 becomes 0.0.
    let scaled = java_min(1.0, java_max(grey * brightness, 0.0));
    std::array::from_fn(|i| (scaled - s[i]) * factor + s[i])
}

/// Java's `Math.min(float, float)`: NaN wins, and -0.0 is below 0.0.
fn java_min(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a == b && a == 0.0 {
        if a.is_sign_negative() { a } else { b }
    } else if a < b {
        a
    } else {
        b
    }
}

/// Java's `Math.max(float, float)`.
fn java_max(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a == b && a == 0.0 {
        if a.is_sign_negative() { b } else { a }
    } else if a > b {
        a
    } else {
        b
    }
}

/// `EnvironmentAttributeMap`: at most one entry per attribute.
#[derive(Clone, Default)]
pub struct AttributeMap(Vec<(&'static Attribute, Entry)>);

impl std::fmt::Debug for AttributeMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(|(a, _)| a.id))
            .finish()
    }
}

/// Whether two references name the same registered attribute, by
/// identity as in vanilla (the map is keyed by the registry singleton).
/// Every `Attribute` in circulation is a slot of [`ATTRIBUTES`] -- its
/// `default` field is private, so none can be built elsewhere -- hence
/// a pointer compare, not an id-string compare per entry: these scans
/// run per layer per sampled attribute.
fn same_attribute(a: &Attribute, b: &Attribute) -> bool {
    std::ptr::eq(a, b)
}

impl AttributeMap {
    /// `EnvironmentAttributeMap.CODEC`: a JSON object from attribute id to entry.
    pub fn parse(json: &Json) -> Result<Self, String> {
        let map = json.as_object().ok_or("attributes are not an object")?;
        let mut entries: Vec<(&'static Attribute, Entry)> = Vec::with_capacity(map.len());
        for (id, entry) in map {
            let attribute = attribute(id).ok_or_else(|| format!("unknown attribute {id}"))?;
            // `visual/fog_color` and `minecraft:visual/fog_color` are the
            // same map key once parsed; keeping both would make
            // `attributes()` yield it twice and the environment system
            // apply the first entry as two layers (an `add` twice).
            if entries.iter().any(|(a, _)| same_attribute(a, attribute)) {
                return Err(format!("duplicate attribute {id}"));
            }
            let entry = Entry::parse(attribute, entry).map_err(|e| format!("{id}: {e}"))?;
            entries.push((attribute, entry));
        }
        Ok(Self(entries))
    }

    /// A map built in code (`EnvironmentAttributeMap.Builder`); a later entry for the same
    /// attribute replaces the earlier one.
    pub fn from_entries(entries: impl IntoIterator<Item = (&'static Attribute, Entry)>) -> Self {
        let entries = entries.into_iter();
        let mut map = Self(Vec::with_capacity(entries.size_hint().0));
        for (attribute, entry) in entries {
            map.set(attribute, entry);
        }
        map
    }

    /// Sets the attribute's entry, replacing the one it had in place:
    /// `attributes()` keeps the order attributes were first set in, as a
    /// map's does, instead of the replaced attribute moving to the end.
    pub fn set(&mut self, attribute: &'static Attribute, entry: Entry) {
        match self.0.iter_mut().find(|(a, _)| same_attribute(a, attribute)) {
            Some(slot) => *slot = (attribute, entry),
            None => self.0.push((attribute, entry)),
        }
    }

    /// Drops the attribute's entry.
    pub fn remove(&mut self, attribute: &Attribute) {
        if let Some(index) = self.0.iter().position(|(a, _)| same_attribute(a, attribute)) {
            self.0.remove(index);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn get(&self, attribute: &Attribute) -> Option<&Entry> {
        self.0
            .iter()
            .find(|(a, _)| same_attribute(a, attribute))
            .map(|(_, e)| e)
    }

    /// The attributes it has an entry for.
    pub fn attributes(&self) -> impl Iterator<Item = &'static Attribute> + '_ {
        self.0.iter().map(|(a, _)| *a)
    }

    /// `EnvironmentAttributeMap.applyModifier`: the entry applied to `base`, or `base`.
    pub fn apply(&self, attribute: &Attribute, base: &Value) -> Value {
        self.get(attribute)
            .map_or_else(|| base.clone(), |e| e.apply(base))
    }
}

/// What an `AttributeType` lerps for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lerp {
    /// Between a timeline's keyframes (`keyframeLerp`).
    Keyframe,
    /// Into rain or thunder (`stateChangeLerp`).
    StateChange,
    /// Across biomes (`spatialLerp`).
    Spatial,
}

impl Attribute {
    /// `EnvironmentAttribute.isSpatiallyInterpolated`: mixed across nearby biomes.
    pub fn spatially_interpolated(&self) -> bool {
        self.id.starts_with("visual/")
            && !matches!(
                self.id,
                "visual/moon_phase"
                    | "visual/default_dripstone_particle"
                    | "visual/ambient_particles"
            )
    }

    /// `EnvironmentAttribute.isFullResolutionBiomes`: read from the block's biome, not the
    /// noise biome.
    pub fn full_resolution_biomes(&self) -> bool {
        self.id == "gameplay/natural_mob_spawns"
    }

    /// `AttributeType`'s lerps. Floats and angles use `Mth.lerp`, colors `ARGB.srgbLerp`
    /// (`(to - from) * alpha + from` per channel), ambient particles cross-fade their
    /// probabilities; the types `ofNotInterpolated` step to `to`
    /// once alpha reaches 1 (keyframes), exceeds 0 (state changes -- alpha 0
    /// is the identity, as for the interpolated types) or reaches 0.5 (biomes).
    pub fn lerp(&self, purpose: Lerp, alpha: f32, from: &Value, to: &Value) -> Value {
        if self.id == "visual/ambient_particles"
            && let (Value::Other(a), Value::Other(b)) = (from, to)
            && let Some(blended) = crossfade_particles(alpha, a, b)
        {
            return Value::Other(blended);
        }
        match (from, to) {
            (Value::Float(a), Value::Float(b)) => Value::Float(a + alpha * (b - a)),
            (Value::Rgb(a), Value::Rgb(b)) => {
                Value::Rgb(std::array::from_fn(|i| (b[i] - a[i]) * alpha + a[i]))
            }
            (Value::Argb(a), Value::Argb(b)) => {
                Value::Argb(std::array::from_fn(|i| (b[i] - a[i]) * alpha + a[i]))
            }
            _ => {
                let stepped = match purpose {
                    Lerp::Keyframe => alpha >= 1.0,
                    Lerp::StateChange => alpha > 0.0,
                    Lerp::Spatial => alpha >= 0.5,
                };
                if stepped {
                    to.clone()
                } else {
                    from.clone()
                }
            }
        }
    }
}

#[cfg(test)]
mod finite_tests {
    use super::{AttributeMap, Lerp, TriState, Value, attribute};
    use serde_json::json;

    #[test]
    fn a_float_that_overflows_is_refused() {
        let refused = AttributeMap::parse(&json!({"minecraft:visual/cloud_height": 1e300}));
        assert!(refused.unwrap_err().contains("not a finite float"));
        assert!(AttributeMap::parse(&json!({"minecraft:visual/cloud_height": 192.5})).is_ok());
    }

    #[test]
    fn an_int_color_saturates_only_on_the_double_path() {
        // Gson `LazilyParsedNumber.intValue`: an integer literal casts its
        // long by wrapping, a decimal/exponent literal saturates through
        // `(int) double`. `Integer.MAX_VALUE` is 0x7fffffff.
        let fog = attribute("minecraft:visual/fog_color").expect("registered");
        let applied = |json: serde_json::Value| {
            AttributeMap::parse(&json!({"minecraft:visual/fog_color": json}))
                .expect("entry")
                .apply(fog, &Value::Rgb([0.0, 0.0, 0.0]))
        };
        let max = Value::Rgb([127.0 / 255.0, 1.0, 1.0]);
        assert_eq!(applied(json!(1e300)), max);
        assert_eq!(applied(json!(3_000_000_000.0)), max);
        assert_eq!(
            applied(json!(-3_000_000_000.0)),
            Value::Rgb([0.0, 0.0, 0.0]),
            "Integer.MIN_VALUE is 0x80000000"
        );
        // The integer literal 3000000000 wraps to 0xb2d05e00 instead.
        assert_eq!(
            applied(json!(3_000_000_000_i64)),
            Value::Rgb([0xb2 as f32 / 255.0, 0xd0 as f32 / 255.0, 0.0])
        );
        // Past `i64::MAX` serde_json keeps a `u64`; Gson reaches
        // `BigDecimal.intValue`, keeping the low 32 bits (2^63 -> 0,
        // `u64::MAX` -> -1), not the double path saturation above.
        assert_eq!(
            applied(json!(9_223_372_036_854_775_808_u64)),
            Value::Rgb([0.0, 0.0, 0.0])
        );
        assert_eq!(applied(json!(u64::MAX)), Value::Rgb([1.0, 1.0, 1.0]));
    }

    #[test]
    fn other_values_of_the_wrong_shape_are_refused() {
        for (id, bad) in [
            ("minecraft:visual/ambient_particles", json!(42)),
            ("minecraft:gameplay/natural_mob_spawns", json!([])),
            ("minecraft:audio/ambient_sounds", json!("nether")),
            ("minecraft:gameplay/bed_rule", json!(true)),
            ("minecraft:gameplay/straw_bed_rule", json!(null)),
            ("minecraft:visual/moon_phase", json!(42)),
            ("minecraft:visual/moon_phase", json!("banana")),
        ] {
            assert!(
                AttributeMap::parse(&json!({id: bad})).is_err(),
                "{id} must refuse a wrong-shaped plain value"
            );
        }
        // The established shapes still parse, override modifier included.
        assert!(
            AttributeMap::parse(&json!({"minecraft:visual/ambient_particles": []})).is_ok()
        );
        assert!(
            AttributeMap::parse(&json!({
                "minecraft:gameplay/natural_mob_spawns":
                    {"modifier": "override", "argument": {}}
            }))
            .is_ok()
        );
        // Every `MoonPhase` name parses, plain and as an override
        // argument; a non-name override argument is refused too.
        for phase in [
            "full_moon",
            "waning_gibbous",
            "third_quarter",
            "waning_crescent",
            "new_moon",
            "waxing_crescent",
            "first_quarter",
            "waxing_gibbous",
        ] {
            assert!(
                AttributeMap::parse(&json!({"minecraft:visual/moon_phase": phase})).is_ok(),
                "{phase} is a moon phase"
            );
        }
        assert!(
            AttributeMap::parse(&json!({
                "minecraft:visual/moon_phase":
                    {"modifier": "override", "argument": "new_moon"}
            }))
            .is_ok()
        );
        assert!(
            AttributeMap::parse(&json!({
                "minecraft:visual/moon_phase":
                    {"modifier": "override", "argument": "banana"}
            }))
            .is_err()
        );
    }

    #[test]
    fn a_state_change_lerp_at_zero_is_the_identity() {
        let bees = attribute("minecraft:gameplay/bees_stay_in_hive").expect("registered");
        let (from, to) = (Value::Bool(false), Value::Bool(true));
        assert_eq!(bees.lerp(Lerp::StateChange, 0.0, &from, &to), from);
        assert_eq!(bees.lerp(Lerp::StateChange, -0.5, &from, &to), from);
        assert_eq!(bees.lerp(Lerp::StateChange, 0.001, &from, &to), to);
        assert_eq!(bees.lerp(Lerp::Spatial, 0.49, &from, &to), from);
        assert_eq!(bees.lerp(Lerp::Spatial, 0.5, &from, &to), to);
        assert_eq!(bees.lerp(Lerp::Keyframe, 0.99, &from, &to), from);
        assert_eq!(bees.lerp(Lerp::Keyframe, 1.0, &from, &to), to);
    }

    #[test]
    fn eyeblossom_open_is_a_tri_state_defaulting_to_default() {
        // `EnvironmentAttributes.EYEBLOSSOM_OPEN`: the `tri_state` type, `TriState.DEFAULT`
        // default, `TriState.CODEC` (a bool or "true"/"false"/"default"), override only.
        let eyeblossom = attribute("minecraft:gameplay/eyeblossom_open").expect("registered");
        assert_eq!(
            eyeblossom.default_value(),
            Some(Value::TriState(TriState::Default))
        );
        let entry = |json: serde_json::Value| {
            AttributeMap::parse(&json!({"minecraft:gameplay/eyeblossom_open": json}))
        };
        let applied = |json: serde_json::Value| {
            entry(json)
                .expect("entry")
                .apply(eyeblossom, &Value::TriState(TriState::Default))
        };
        assert_eq!(applied(json!(true)), Value::TriState(TriState::True));
        assert_eq!(applied(json!(false)), Value::TriState(TriState::False));
        assert_eq!(applied(json!("true")), Value::TriState(TriState::True));
        assert_eq!(
            applied(json!("default")),
            Value::TriState(TriState::Default)
        );
        assert!(entry(json!("yes")).is_err(), "not a tri-state name");
        assert!(
            entry(json!({"modifier": "and", "argument": true})).is_err(),
            "the tri_state type allows no boolean modifier"
        );
        assert_eq!(
            applied(json!({"modifier": "override", "argument": false})),
            Value::TriState(TriState::False)
        );
    }

    #[test]
    fn other_types_have_defaults_and_live_modifiers() {
        // `visual/ambient_particles`: empty-list default, `append` concatenates.
        let particles = attribute("minecraft:visual/ambient_particles").expect("registered");
        let base = particles.default_value().expect("empty list default");
        assert_eq!(base, Value::Other(json!([])));
        let biome = AttributeMap::parse(&json!({
            "minecraft:visual/ambient_particles": {
                "modifier": "append",
                "argument": [{"particle": "minecraft:ash", "probability": 0.5}]
            }
        }))
        .expect("append entry");
        assert_eq!(
            biome.apply(particles, &base),
            Value::Other(json!([{"particle": "minecraft:ash", "probability": 0.5}]))
        );
        // A timeline track's `append` goes through `with_modifier` the same way.
        let track = super::Entry::with_modifier(
            particles,
            "append",
            &json!([{"particle": "minecraft:spore", "probability": 0.1}]),
        )
        .expect("track append");
        assert_eq!(
            track.apply(&biome.apply(particles, &base)),
            Value::Other(json!([
                {"particle": "minecraft:ash", "probability": 0.5},
                {"particle": "minecraft:spore", "probability": 0.1}
            ]))
        );
        assert!(super::Entry::with_modifier(particles, "append", &json!({})).is_err());

        // `gameplay/natural_mob_spawns`: `MobSpawnSettings.EMPTY` default,
        // `overlay` merges nested maps, the argument winning per field.
        let spawns = attribute("minecraft:gameplay/natural_mob_spawns").expect("registered");
        assert_eq!(spawns.default_value(), Some(Value::Other(json!({}))));
        let dimension = AttributeMap::parse(&json!({
            "minecraft:gameplay/natural_mob_spawns": {
                "creature_spawn_probability": 0.1,
                "spawners": {"monster": [{"type": "minecraft:zombie", "weight": 95}]}
            }
        }))
        .expect("spawns override");
        let biome = AttributeMap::parse(&json!({
            "minecraft:gameplay/natural_mob_spawns": {
                "modifier": "overlay",
                "argument": {"spawners": {"creature": [{"type": "minecraft:pig", "weight": 10}]}}
            }
        }))
        .expect("overlay entry");
        let base = dimension.apply(spawns, &spawns.default_value().unwrap());
        assert_eq!(
            biome.apply(spawns, &base),
            Value::Other(json!({
                "creature_spawn_probability": 0.1,
                "spawners": {
                    "monster": [{"type": "minecraft:zombie", "weight": 95}],
                    "creature": [{"type": "minecraft:pig", "weight": 10}]
                }
            }))
        );

        // Bed rules default to the dimension facts' rules, so a layer that
        // overrides one is not dropped for want of a default.
        let bed = attribute("minecraft:gameplay/bed_rule").expect("registered");
        assert_eq!(
            bed.default_value(),
            Some(Value::Other(json!({
                "can_sleep": "when_dark", "can_set_spawn": "always",
                "destroy_on_use": false, "destroy_on_leave": false
            })))
        );
        let straw = attribute("minecraft:gameplay/straw_bed_rule").expect("registered");
        assert_eq!(
            straw.default_value(),
            Some(Value::Other(json!({
                "can_sleep": "when_dark", "can_set_spawn": "never",
                "destroy_on_use": false, "destroy_on_leave": true
            })))
        );

        // `append`/`overlay` belong to their one list / mob-spawn type:
        // on an override-only `Other` type they are refused, not applied
        // as a list conversion or a partial-object merge.
        assert!(
            AttributeMap::parse(&json!({
                "minecraft:gameplay/bed_rule": {"modifier": "append", "argument": []}
            }))
            .is_err()
        );
        assert!(
            AttributeMap::parse(&json!({
                "minecraft:gameplay/bed_rule": {
                    "modifier": "overlay", "argument": {"destroy_on_use": true}
                }
            }))
            .is_err()
        );
        assert!(
            super::Entry::with_modifier(bed, "overlay", &json!({"destroy_on_use": true}))
                .is_err()
        );

        // The bare and namespaced spellings are one attribute: a map
        // naming both is refused instead of applying one entry twice.
        assert!(
            AttributeMap::parse(&json!({
                "visual/cloud_height": {"modifier": "add", "argument": 8},
                "minecraft:visual/cloud_height": {"modifier": "add", "argument": 8}
            }))
            .is_err()
        );
    }

    #[test]
    fn overlay_replaces_arrays_and_keeps_subject_only_fields() {
        // `MobSpawnSettings.overlay`: nested maps merge field by field,
        // but a spawner list is replaced whole, never concatenated, and
        // fields only the subject has survive untouched.
        let spawns = attribute("minecraft:gameplay/natural_mob_spawns").expect("registered");
        let base = Value::Other(json!({
            "creature_spawn_probability": 0.1,
            "spawners": {
                "monster": [{"type": "minecraft:zombie", "weight": 95}],
                "creature": [{"type": "minecraft:pig", "weight": 10}]
            },
            "spawn_costs": {
                "minecraft:zombie": {"energy_budget": 0.12, "charge": 1.0}
            }
        }));
        let overlay = |argument: serde_json::Value| {
            super::Entry::with_modifier(spawns, "overlay", &argument).expect("overlay entry")
        };
        assert_eq!(
            overlay(json!({
                "creature_spawn_probability": 0.2,
                "spawners": {
                    "monster": [{"type": "minecraft:skeleton", "weight": 50}]
                },
                "spawn_costs": {"minecraft:zombie": {"charge": 2.0}}
            }))
            .apply(&base),
            Value::Other(json!({
                "creature_spawn_probability": 0.2,
                "spawners": {
                    "monster": [{"type": "minecraft:skeleton", "weight": 50}],
                    "creature": [{"type": "minecraft:pig", "weight": 10}]
                },
                "spawn_costs": {
                    "minecraft:zombie": {"energy_budget": 0.12, "charge": 2.0}
                }
            }))
        );
        // An empty overlay is the identity, and overlaying onto the
        // empty default is the argument itself.
        assert_eq!(overlay(json!({})).apply(&base), base);
        let argument = json!({"spawners": {"monster": []}});
        assert_eq!(
            overlay(argument.clone()).apply(&Value::Other(json!({}))),
            Value::Other(argument)
        );
    }

    #[test]
    fn ambient_particles_crossfade_between_keyframes() {
        // 26.3: `visual/ambient_particles` interpolates between timeline
        // keyframes (`LerpFunction.ofListCrossFade`): the earlier list's
        // probabilities scale by `1 - alpha`, the later list's by `alpha`,
        // concatenated -- a particle in both keyframes keeps both scaled
        // entries (vanilla draws once per entry), instead of the whole
        // list snapping at alpha 1 or merging into one summed probability.
        let particles = attribute("minecraft:visual/ambient_particles").expect("registered");
        let from = Value::Other(json!([
            {"particle": "minecraft:ash", "probability": 0.5},
            {"particle": "minecraft:spore", "probability": 0.25}
        ]));
        let to = Value::Other(json!([
            {"particle": "minecraft:ash", "probability": 1.0},
            {"particle": "minecraft:ember", "probability": 0.5}
        ]));
        assert_eq!(
            particles.lerp(Lerp::Keyframe, 0.5, &from, &to),
            Value::Other(json!([
                {"particle": "minecraft:ash", "probability": 0.25},
                {"particle": "minecraft:spore", "probability": 0.125},
                {"particle": "minecraft:ash", "probability": 0.5},
                {"particle": "minecraft:ember", "probability": 0.25}
            ]))
        );
        assert_eq!(particles.lerp(Lerp::Keyframe, 0.0, &from, &to), from);
        assert_eq!(particles.lerp(Lerp::Keyframe, 1.0, &from, &to), to);

        // An `append` track's argument cross-fades the same way before it
        // is appended to the value below it.
        let append = |list: serde_json::Value| {
            super::Entry::with_modifier(particles, "append", &list).expect("append entry")
        };
        let blended = super::Entry::keyframe_lerp(
            particles,
            0.5,
            &append(json!([{"particle": "minecraft:ash", "probability": 0.5}])),
            &append(json!([{"particle": "minecraft:ember", "probability": 0.5}])),
        );
        assert_eq!(
            blended.apply(&Value::Other(json!([]))),
            Value::Other(json!([
                {"particle": "minecraft:ash", "probability": 0.25},
                {"particle": "minecraft:ember", "probability": 0.25}
            ]))
        );

        // Scaling replaces the probability in place: other fields of an
        // entry survive, and an integer probability scales like a float.
        let from = Value::Other(json!([
            {"particle": "minecraft:ash", "probability": 1, "note": "kept"}
        ]));
        assert_eq!(
            particles.lerp(Lerp::Keyframe, 0.25, &from, &Value::Other(json!([]))),
            Value::Other(json!([
                {"particle": "minecraft:ash", "probability": 0.75, "note": "kept"}
            ]))
        );
        // A malformed entry keeps the step lerp instead of a partial blend.
        let malformed = Value::Other(json!([{"particle": "minecraft:ash"}]));
        assert_eq!(
            particles.lerp(Lerp::Keyframe, 0.5, &malformed, &to),
            malformed
        );
    }

    #[test]
    fn an_empty_namespace_defaults_to_minecraft() {
        // `Identifier.parse(":visual/cloud_height")` is
        // `minecraft:visual/cloud_height`: the entry parses, and naming
        // it beside the bare spelling is the same duplicate as above,
        // not an unknown attribute.
        let cloud_height = attribute(":visual/cloud_height").expect("empty namespace");
        assert_eq!(cloud_height.id, "visual/cloud_height");
        assert!(
            AttributeMap::parse(&json!({":visual/cloud_height": 192.5})).is_ok()
        );
        assert!(
            AttributeMap::parse(&json!({
                ":visual/cloud_height": {"modifier": "add", "argument": 8},
                "visual/cloud_height": {"modifier": "add", "argument": 8}
            }))
            .is_err()
        );
        // A foreign namespace still names no registered attribute.
        assert!(attribute("mod:visual/cloud_height").is_none());
    }

    #[test]
    fn every_other_attribute_has_its_vanilla_default() {
        // The four `Other` attributes that had no default: without one the
        // attribute system drops the sampler and every dimension / biome /
        // timeline layer setting them. Vanilla defaults: background music
        // and ambient sounds are empty objects, the dripstone particle is
        // `minecraft:dripping_dripstone_water`, both villager activities
        // are `minecraft:idle`.
        for (id, default) in [
            ("minecraft:audio/background_music", json!({})),
            (
                "minecraft:visual/default_dripstone_particle",
                json!({"type": "minecraft:dripping_dripstone_water"}),
            ),
            ("minecraft:gameplay/villager_activity", json!("minecraft:idle")),
            (
                "minecraft:gameplay/baby_villager_activity",
                json!("minecraft:idle"),
            ),
        ] {
            let attribute = attribute(id).expect("registered");
            assert_eq!(
                attribute.default_value(),
                Some(Value::Other(default)),
                "{id} default"
            );
        }
        // No registered attribute is left without a default.
        for attribute in super::ATTRIBUTES.iter() {
            assert!(
                attribute.default_value().is_some(),
                "{} has a default",
                attribute.id
            );
        }
        // Their established shapes parse; wrong shapes are refused instead
        // of replacing the default with a value no reader can use.
        assert!(
            AttributeMap::parse(&json!({"minecraft:audio/background_music": {}})).is_ok()
        );
        assert!(
            AttributeMap::parse(&json!({
                "minecraft:visual/default_dripstone_particle":
                    {"type": "minecraft:dripping_dripstone_lava"}
            }))
            .is_ok()
        );
        assert!(
            AttributeMap::parse(&json!({"minecraft:gameplay/villager_activity": "minecraft:work"}))
                .is_ok()
        );
        for (id, bad) in [
            ("minecraft:audio/background_music", json!("nether")),
            ("minecraft:visual/default_dripstone_particle", json!(42)),
            ("minecraft:gameplay/villager_activity", json!(42)),
            ("minecraft:gameplay/baby_villager_activity", json!({})),
        ] {
            assert!(
                AttributeMap::parse(&json!({id: bad})).is_err(),
                "{id} must refuse a wrong-shaped plain value"
            );
        }
    }

    #[test]
    fn replacing_an_entry_keeps_its_place_and_value() {
        // `set`/`from_entries` replace in place: the replaced attribute
        // keeps the position it was first set at (a map's order), its
        // new entry is the one `get`/`apply` see, and no duplicate is
        // left behind. The old retain-then-push moved it to the end, so
        // `attributes()` order depended on which entry was last touched.
        let cloud = attribute("minecraft:visual/cloud_height").expect("registered");
        let fog_end = attribute("minecraft:visual/fog_end_distance").expect("registered");
        let sky = attribute("minecraft:visual/sky_light_factor").expect("registered");
        let entry = |v: f32| super::Entry::Override(Value::Float(v));
        let ids = |map: &AttributeMap| map.attributes().map(|a| a.id).collect::<Vec<_>>();

        let mut map = AttributeMap::from_entries([
            (cloud, entry(192.0)),
            (fog_end, entry(1024.0)),
            (sky, entry(1.0)),
            // A later entry for the same attribute replaces, in place.
            (fog_end, entry(512.0)),
        ]);
        assert_eq!(
            ids(&map),
            [
                "visual/cloud_height",
                "visual/fog_end_distance",
                "visual/sky_light_factor"
            ]
        );
        assert_eq!(map.apply(fog_end, &Value::Float(0.0)), Value::Float(512.0));

        map.set(cloud, entry(64.0));
        assert_eq!(
            ids(&map),
            [
                "visual/cloud_height",
                "visual/fog_end_distance",
                "visual/sky_light_factor"
            ],
            "replacing the first entry does not move it to the end"
        );
        assert_eq!(map.apply(cloud, &Value::Float(0.0)), Value::Float(64.0));
        assert!(map.get(sky).is_some());

        // Removing an absent attribute changes nothing; removing a
        // present one keeps the rest in order.
        let star = attribute("minecraft:visual/star_brightness").expect("registered");
        map.remove(star);
        assert_eq!(ids(&map).len(), 3);
        map.remove(fog_end);
        assert_eq!(ids(&map), ["visual/cloud_height", "visual/sky_light_factor"]);
        assert!(map.get(fog_end).is_none());
    }

    #[test]
    fn a_json_default_is_parsed_once_and_handed_out_as_a_clone() {
        // The registered JSON text is parsed once and cached on the
        // attribute; each caller still owns its copy, so mutating a
        // handed-out default (an object field, a list entry) must not
        // poison the next caller's default.
        let bed = attribute("minecraft:gameplay/bed_rule").expect("registered");
        let mut handed_out = bed.default_value().expect("bed rule default");
        if let Value::Other(json) = &mut handed_out {
            json["destroy_on_use"] = json!(true);
        }
        assert_eq!(
            bed.default_value(),
            Some(Value::Other(json!({
                "can_sleep": "when_dark", "can_set_spawn": "always",
                "destroy_on_use": false, "destroy_on_leave": false
            }))),
            "mutating a handed-out default does not change the cached one"
        );

        let particles = attribute("minecraft:visual/ambient_particles").expect("registered");
        let mut handed_out = particles.default_value().expect("empty list default");
        if let Value::Other(json) = &mut handed_out
            && let Some(list) = json.as_array_mut()
        {
            list.push(json!({"particle": "minecraft:ash", "probability": 0.5}));
        }
        assert_eq!(particles.default_value(), Some(Value::Other(json!([]))));
    }
}
